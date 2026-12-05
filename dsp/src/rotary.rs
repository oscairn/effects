// SPDX-License-Identifier: AGPL-3.0-or-later
//! A rotary speaker, the organ chain's last stage (organ -> drive -> rotary): a horn rotor and a drum rotor, a
//! crossover that sends the high band to the horn and the low band to the drum, a Doppler delay and an amplitude
//! pattern for each rotor at each of the two microphones, a cabinet tone, and a dry/wet mix.
//!
//! The rotors are unit vectors turned by the magic-circle recurrence (`c -= e*s; s += e*c`), so a sample costs a few
//! multiplies and no trigonometry; the amplitude patterns are fixed polynomials; the two delay lines are the kernel's
//! memory, handed in by the host on every call. The model is the fixed voicing (the rotor radii, the shape of each
//! rotor's pattern and the cabinet's resonance); the panel controls are live in every model.
//!
//! The speed control is stepped (0 Stop, 1 Slow, 2 Fast), as the organ's half-moon switch has it, and a part control
//! can drive it too. A rotor's speed approaches the target as a first-order lag whose time constant is `accel` when
//! it speeds up and `brake` when it slows down: after one time constant it has gone 63% of the way.
use crate::eq::Biquad;
use crate::math;
use crate::MAX_PARAMS;

// The parameter table's indices.
pub const MODEL: usize = 0;
pub const SPEED: usize = 1;
pub const HORN_LEVEL: usize = 2;
pub const DRUM_LEVEL: usize = 3;
pub const HORN_SLOW: usize = 4;
pub const HORN_FAST: usize = 5;
pub const HORN_ACCEL: usize = 6;
pub const HORN_BRAKE: usize = 7;
pub const DRUM_SLOW: usize = 8;
pub const DRUM_FAST: usize = 9;
pub const DRUM_ACCEL: usize = 10;
pub const DRUM_BRAKE: usize = 11;
pub const CROSSOVER: usize = 12;
pub const DOPPLER: usize = 13;
pub const AM: usize = 14;
pub const MIC_DISTANCE: usize = 15;
pub const MIC_ANGLE: usize = 16;
pub const TONE: usize = 17;
pub const MIX: usize = 18;
pub const OUTPUT: usize = 19;
pub const DRIVE: usize = 20;
pub const DRIVE_HORN: usize = 21;
pub const DRIVE_ROTOR: usize = 22;
pub const PARAMS: usize = 23;

/// The speed of sound in air, in metres per second.
const SOUND: f64 = 343.0;
/// A rotor this close to its target speed, in revolutions per second, is at it: a quarter turn at this speed takes
/// over 40 minutes, so the snap is inaudible.
const AT_TARGET: f64 = 1e-4;
/// After the lines have emptied, the cabinet's 40 Hz high-pass (its slowest filter, a time constant of about 5.6 ms)
/// is 120 dB down within this long, in seconds; the output is then silence and the rotary may sleep.
const QUIET_TAIL: f64 = 0.1;
/// The continuous controls glide to a new value over this long, in seconds.
const GLIDE: f64 = 0.02;
/// The longest delay the lines hold, in seconds: the farthest microphone plus a rotor's radius.
const MAX_DELAY: f64 = 0.012;
/// The cabinet's fixed high-pass, in hertz.
const CABINET_HP: f64 = 40.0;
/// The cabinet's low-pass at tone 0 and at tone 1, in hertz.
const CABINET_LP: [f64; 2] = [1500.0, 8000.0];
/// The Q of the crossover's two sections (Butterworth, so the low and high bands sum flat).
const CROSSOVER_Q: f64 = core::f64::consts::FRAC_1_SQRT_2;
/// The continuous controls, glided; the output entry is a linear gain, not the decibel parameter.
const GLIDING: [usize; 13] = [HORN_LEVEL, DRUM_LEVEL, CROSSOVER, DOPPLER, AM, MIC_DISTANCE, MIC_ANGLE, TONE, MIX, OUTPUT, DRIVE, DRIVE_HORN, DRIVE_ROTOR];

/// A model's fixed voicing: the rotors' radii (which set how deep each rotor's Doppler is), the shape of each
/// rotor's amplitude pattern (the number of squarings of the cosine, so 0 is a cardioid and 4 a narrow opening),
/// and the Q of the cabinet's low-pass.
pub struct Model {
    pub horn_radius: f64,
    pub drum_radius: f64,
    pub horn_squarings: u32,
    pub drum_squarings: u32,
    pub cabinet_q: f64,
}

/// The stock models, each named in the panel after its source. Model 0 is setBfree's default geometry
/// (`plugins/legacy/setBfree/b_whirl/whirl.c`, `initValues`: `hornRadiusCm = 19.2` and `drumRadiusCm = 22.0`
/// at lines 94-95; `micDistCm = 42.0` at line 91 is the Mic Distance default). Model 1, Custom, is the neutral
/// voicing the panel starts from, not a sourced one; the panel controls are live in every model.
/// setBfree's `cfg/whirl-mellow.cfg` and `cfg/whirl-sharp.cfg` (and `whirl-x100.cfg`, which reads mellow and adds
/// comb delays) set only the horn's directivity filter -- `type`, `hz`, `q`, `gain` -- none of which this model
/// has, so they source no model here and models 1 and 2 are gone.
pub const MODELS: [Model; 2] = [
    Model { horn_radius: 0.192, drum_radius: 0.22, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7 },
    Model { horn_radius: 0.20, drum_radius: 0.15, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7 },
];

/// A rotor: a unit vector (its angle) and its speed in revolutions per second.
struct Rotor {
    c: f64,
    s: f64,
    speed: f64,
}

impl Rotor {
    fn new() -> Rotor {
        Rotor { c: 1.0, s: 0.0, speed: 0.0 }
    }
    /// Turns the rotor by `e` radians: the magic circle, two multiplies and two adds.
    #[inline]
    fn turn(&mut self, e: f64) {
        let c = self.c - e * self.s;
        let s = self.s + e * self.c;
        self.c = c;
        self.s = s;
    }
    /// Puts the vector back on the unit circle (once a block; the recurrence's amplitude drift is tiny).
    fn renorm(&mut self) {
        let n = 1.0 / math::sqrt(self.c * self.c + self.s * self.s);
        self.c *= n;
        self.s *= n;
    }
    /// The rotor's angle, in radians.
    pub fn angle(&self) -> f64 {
        math::atan2(self.s, self.c)
    }
}

/// The 2x half-band's nonzero side taps h[1], h[3], .., h[15] (h[0] is 0.5, the even taps are 0): a
/// Hamming-windowed sinc at a quarter of the 2x rate, 31 taps (`data/measurements/rotary-drive/measure.py`,
/// `halfband`, whose response table is in `results.txt`).
#[allow(clippy::excessive_precision)] // the values as results.txt prints them
const HALFBAND: [f32; 8] = [3.15110202e-01, -9.67818893e-02, 4.90197225e-02, -2.67418089e-02, 1.40711426e-02, -6.71923004e-03, 2.93259117e-03, -1.69765273e-03];

/// The asymmetric tube-like curve (`data/measurements/rotary-drive/README.md`): `u (27 + u^2) / (27 + 9 u^2)`
/// with `u = x + 0.5`, which reaches 1 at `u = 3` with zero slope and is held at +-1 past it, minus its value at
/// `x = 0` (`13.625 / 29.25`) so silence stays silent. The measurement found it within 0.5 dB of
/// `tanh(x + 0.5) - tanh(0.5)` (0.387 dB), and it is a divide, not a libm call.
#[inline]
fn drive_curve(x: f32) -> f32 {
    let u = (x + 0.5).clamp(-3.0, 3.0);
    let v = u * u;
    u * (27.0 + v) / (27.0 + 9.0 * v) - 0.465_811_97
}

/// The half-band as the up path's taps over the last 16 inputs, newest first, for the 2x sample between inputs
/// 8 and 7 back (times 2, the zero-stuffing's gain).
const UP: [f32; 16] = {
    let mut t = [0.0f32; 16];
    let mut j = 0;
    while j < 8 {
        t[8 + j] = 2.0 * HALFBAND[j];
        t[7 - j] = 2.0 * HALFBAND[j];
        j += 1;
    }
    t
};

/// The half-band as the down path's taps over the last 32 2x samples, newest first, centred on the 16th.
const DOWN: [f32; 32] = {
    let mut t = [0.0f32; 32];
    t[15] = 0.5;
    let mut j = 0;
    while j < 8 {
        t[14 - 2 * j] = HALFBAND[j];
        t[16 + 2 * j] = HALFBAND[j];
        j += 1;
    }
    t
};

/// `amount` of the curve on `z`: `gain` into it and `norm` (`1 / (gain DRIVE_SLOPE)`) back out, the curve faded in
/// up to amount 1; the input itself at amount 0.
#[inline(always)]
fn shape(z: f32, amount: f32, gain: f32, norm: f32) -> f32 {
    if amount > 0.0 {
        z + amount.min(1.0) * (drive_curve(gain * z) * norm - z)
    } else {
        z
    }
}

/// The drum's drive delay: the low band 15 samples back, so it lines up with the horn's 2x path at the crossover.
/// The drum's band is below the crossover (at most 2 kHz), so its curve runs at the base rate: what it makes
/// above 24 kHz is far down (`the_drive_does_not_alias_audibly_at_48k` checks a driven 700 Hz).
struct Delay15 {
    buf: [f32; 15],
    pos: usize,
}

impl Delay15 {
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.buf[self.pos];
        self.buf[self.pos] = x;
        self.pos = if self.pos == 14 { 0 } else { self.pos + 1 };
        y
    }
}

/// A dot product in four lanes. LLVM keeps a float sum in order and so does not vectorize it, so on aarch64 it is
/// written with NEON; elsewhere four scalar lanes.
#[inline(always)]
fn dot<const N: usize>(a: &[f32; N], b: &[f32; N]) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::aarch64::*;
        // SAFETY: NEON is part of the aarch64 base; N is a multiple of 4 (16 or 32), so every load is in bounds.
        // Four accumulators, so the in-order Cortex-A53 is not waiting on one multiply-add chain.
        unsafe {
            let (pa, pb) = (a.as_ptr(), b.as_ptr());
            let mut acc = [vdupq_n_f32(0.0); 4];
            let mut k = 0;
            while k < N {
                acc[k / 4 % 4] = vfmaq_f32(acc[k / 4 % 4], vld1q_f32(pa.add(k)), vld1q_f32(pb.add(k)));
                k += 4;
            }
            vaddvq_f32(vaddq_f32(vaddq_f32(acc[0], acc[1]), vaddq_f32(acc[2], acc[3])))
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut acc = [0.0f32; 4];
        for (x, y) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            for l in 0..4 {
                acc[l] += x[l] * y[l];
            }
        }
        (acc[0] + acc[1]) + (acc[2] + acc[3])
    }
}

/// The curve's slope at rest: the derivative of `u (27 + u^2) / (27 + 9 u^2)` at `u = 0.5`, 689.0625 / 855.5625.
const DRIVE_SLOPE: f32 = 0.805_391_5;

/// One rotor's drive at 2x: the half-band up, the curve on both 2x samples, the half-band down, with no
/// allocation. The path runs on every sample so its history is current when the drive comes on; at amount 0
/// the caller keeps the input, so the output is the input exactly.
struct Drive {
    /// The base-rate inputs, written twice (at `xp` and `xp + 16`) so the last 16, newest first, are the slice at
    /// `xp`: a ring without a copy or a wrap per read.
    x: [f32; 32],
    xp: usize,
    /// The curved 2x samples the same way: the last 32, newest first, at `wp`.
    w: [f32; 64],
    wp: usize,
}

impl Drive {
    fn new() -> Drive {
        Drive { x: [0.0; 32], xp: 0, w: [0.0; 64], wp: 0 }
    }
    /// One base-rate sample in; the driven sample 15 samples back out (the two half-bands' delay), `amount` of
    /// the curve on the 2x signal.
    #[inline]
    fn run(&mut self, input: f32, amount: f32, gain: f32, norm: f32) -> f32 {
        self.xp = if self.xp == 0 { 15 } else { self.xp - 1 };
        self.x[self.xp] = input;
        self.x[self.xp + 16] = input;
        let x: &[f32; 16] = self.x[self.xp..self.xp + 16].try_into().unwrap();
        // The 2x sample on the input sample 8 back, and the one halfway to the next: a straight dot product
        // over the whole history, so it runs in vector lanes.
        let even = x[8];
        let odd = dot(&UP, x);
        let shape = |z: f32| shape(z, amount, gain, norm);
        self.wp = if self.wp < 2 { 30 } else { self.wp - 2 };
        let (e, o) = (shape(even), shape(odd));
        self.w[self.wp + 1] = e;
        self.w[self.wp + 33] = e;
        self.w[self.wp] = o;
        self.w[self.wp + 32] = o;
        let w: &[f32; 32] = self.w[self.wp..self.wp + 32].try_into().unwrap();
        dot(&DOWN, w)
    }
}

/// The rotary speaker kernel: the signal path and the rotors' state, with no allocation. The two delay lines are its
/// memory; the host hands them in on every call.
pub struct Rotary {
    rate: f64,
    horn: Rotor,
    drum: Rotor,
    size: usize,
    write: usize,
    /// The crossover's low-pass and high-pass, on the mono input.
    lp: Biquad,
    hp: Biquad,
    /// The cabinet's high-pass and low-pass, on the wet output.
    cab_hp: Biquad,
    cab_lp: Biquad,
    /// The gliding controls; the output entry is a linear gain.
    cur: [f64; PARAMS],
    /// The values the coefficients were last built for; -1 when they are not built.
    coeff_crossover: f64,
    coeff_cabinet: f64,
    /// The microphones' unit vector and the rotors' Doppler radii, read once a block.
    cos_mic: f64,
    sin_mic: f64,
    r_h: f64,
    r_d: f64,
    /// False until the first block, which takes the controls at once instead of gliding up from zero.
    started: bool,
    /// Samples of delay per metre of path: the rate over the speed of sound.
    per_metre: f64,
    /// Input samples in a row that were silent, counted up to `tail`.
    silent: usize,
    /// Silent input samples after which the output has died away: the lines' length plus `QUIET_TAIL`.
    tail: usize,
    /// The cabinet amplifier's drive, per rotor after the crossover.
    horn_drive: Drive,
    drum_delay: Delay15,
}

impl Rotary {
    /// f32 of memory at `rate`: the two delay lines.
    pub fn memory(rate: f64) -> usize {
        2 * line(rate)
    }
    pub fn new(rate: f64) -> Rotary {
        Rotary {
            rate,
            horn: Rotor::new(),
            drum: Rotor::new(),
            size: line(rate),
            write: 0,
            lp: Biquad::default(),
            hp: Biquad::default(),
            cab_hp: Biquad::default(),
            cab_lp: Biquad::default(),
            cur: [0.0; PARAMS],
            coeff_crossover: -1.0,
            coeff_cabinet: -1.0,
            cos_mic: 1.0,
            sin_mic: 0.0,
            r_h: 0.0,
            r_d: 0.0,
            started: false,
            per_metre: rate / SOUND,
            silent: 0,
            tail: line(rate) + (QUIET_TAIL * rate) as usize,
            horn_drive: Drive::new(),
            drum_delay: Delay15 { buf: [0.0; 15], pos: 0 },
        }
    }
    /// As constructed: the lines cleared, the rotors at rest, the filters empty, the controls to be taken at once.
    pub fn clear(&mut self, memory: &mut [f32]) {
        memory[..2 * self.size].fill(0.0);
        self.write = 0;
        self.horn = Rotor::new();
        self.drum = Rotor::new();
        self.lp.reset();
        self.hp.reset();
        self.cab_hp.reset();
        self.cab_lp.reset();
        self.coeff_crossover = -1.0;
        self.coeff_cabinet = -1.0;
        self.started = false;
        self.silent = 0;
        self.horn_drive = Drive::new();
        self.drum_delay = Delay15 { buf: [0.0; 15], pos: 0 };
    }
    /// The horn rotor's angle, in radians (tests).
    pub fn horn_angle(&self) -> f64 {
        self.horn.angle()
    }
    /// The drum rotor's angle, in radians (tests).
    pub fn drum_angle(&self) -> f64 {
        self.drum.angle()
    }
    /// The horn rotor's speed, in revolutions per second (tests).
    pub fn horn_speed(&self) -> f64 {
        self.horn.speed
    }
    /// The drum rotor's speed, in revolutions per second (tests).
    pub fn drum_speed(&self) -> f64 {
        self.drum.speed
    }

    /// True once the input has been silent long enough for the output to have died away.
    pub fn quiet(&self) -> bool {
        self.silent >= self.tail
    }

    /// A run of frames in place, the parameter table constant through it.
    pub fn run(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        if left[..n].iter().chain(right[..n].iter()).all(|&x| x == 0.0) {
            self.silent = (self.silent + n).min(self.tail);
        } else {
            self.silent = 0;
        }
        let size = self.size;
        let (horn_line, rest) = memory.split_at_mut(size);
        let drum_line = &mut rest[..size];
        // A stored model index past the end (a state saved when there were more models) loads as model 0.
        let index = math::round(p[MODEL] as f64).max(0.0) as usize;
        let model = &MODELS[if index >= MODELS.len() { 0 } else { index }];
        let (horn_target, drum_target) = match math::round(p[SPEED] as f64) as i32 {
            0 => (0.0, 0.0),
            1 => (p[HORN_SLOW] as f64, p[DRUM_SLOW] as f64),
            _ => (p[HORN_FAST] as f64, p[DRUM_FAST] as f64),
        };
        let phi = p[MIC_ANGLE] as f64 * math::PI / 360.0;
        self.cos_mic = math::cos(phi);
        self.sin_mic = math::sin(phi);
        let mut target = [0.0f64; PARAMS];
        for &i in GLIDING.iter() {
            target[i] = p[i] as f64;
        }
        target[OUTPUT] = math::powf(10.0, p[OUTPUT] as f64 / 20.0);
        if !self.started {
            self.cur = target;
            self.started = true;
        }
        if (self.cur[CROSSOVER] - self.coeff_crossover).abs() > 1e-3 {
            self.set_crossover(self.cur[CROSSOVER]);
            self.coeff_crossover = self.cur[CROSSOVER];
        }
        if (self.cur[TONE] - self.coeff_cabinet).abs() > 1e-3 {
            self.set_cabinet(self.cur[TONE], model.cabinet_q);
            self.coeff_cabinet = self.cur[TONE];
        }
        let glide = 1.0 / (GLIDE * self.rate);
        // A rotor approaches its target speed as a first-order lag, its time constant the accel time when it
        // speeds up and the brake time when it slows down (setBfree's b_whirl/whirl.c models the motor and
        // belt the same way).
        let lag = |up: bool, accel: f32, brake: f32| 1.0 - math::exp(-1.0 / ((if up { accel } else { brake }) as f64).max(1e-3) / self.rate);
        let horn_k = lag(horn_target > self.horn.speed, p[HORN_ACCEL], p[HORN_BRAKE]);
        let drum_k = lag(drum_target > self.drum.speed, p[DRUM_ACCEL], p[DRUM_BRAKE]);
        self.r_h = model.horn_radius * self.cur[DOPPLER];
        self.r_d = model.drum_radius * self.cur[DOPPLER];
        // The amounts are read here, before the glide below moves them, so a block is one value. At 0 the rotor
        // keeps its input, so the output is the same as without the drive.
        let horn_drive = (self.cur[DRIVE] * self.cur[DRIVE_HORN]) as f32;
        let drum_drive = (self.cur[DRIVE] * self.cur[DRIVE_ROTOR]) as f32;
        let drive_on = self.cur[DRIVE] > 0.0;
        // The amount is the gain into the curve, 1 + 4 x amount (+14 dB at Drive 1 with its trim at 1: a choice for
        // the ear, not a measured value), with the curve's gain at rest (DRIVE_SLOPE) divided back out so a quiet
        // signal keeps its level; up to amount 1 the curve fades in, so the drive starts from the input.
        let (horn_gain, drum_gain) = (1.0 + 4.0 * horn_drive, 1.0 + 4.0 * drum_drive);
        let (horn_norm, drum_norm) = (1.0 / (horn_gain * DRIVE_SLOPE), 1.0 / (drum_gain * DRIVE_SLOPE));
        // Radians per sample for a speed in revolutions per second.
        let turn = 2.0 * math::PI / self.rate;
        // Once every control has reached its target the glide costs nothing.
        let mut gliding = GLIDING.iter().any(|&k| self.cur[k] != target[k]);
        for i in 0..n {
            if gliding {
                gliding = false;
                for &k in GLIDING.iter() {
                    let d = target[k] - self.cur[k];
                    self.cur[k] += if d > glide {
                        glide
                    } else if d < -glide {
                        -glide
                    } else {
                        d
                    };
                    gliding |= self.cur[k] != target[k];
                }
            }
            self.horn.speed = approach(self.horn.speed, horn_target, horn_k);
            self.drum.speed = approach(self.drum.speed, drum_target, drum_k);
            self.horn.turn(self.horn.speed * turn);
            self.drum.turn(self.drum.speed * turn);
            let l = left[i] as f64;
            let r = right[i] as f64;
            let mono = 0.5 * (l + r);
            let low = self.lp.run(0, mono as f32) as f64;
            let high = self.hp.run(0, mono as f32) as f64;
            // The cabinet amplifier overdrives each rotor after the crossover.
            // The horn's 2x path and the drum's delay run on every sample, so their history is current when the
            // drive comes on; with Drive at 0 both rotors keep their input.
            let driven_high = self.horn_drive.run(high as f32, horn_drive, horn_gain, horn_norm) as f64;
            let delayed_low = self.drum_delay.run(low as f32);
            let high = if drive_on { driven_high } else { high };
            let low = if drive_on { shape(delayed_low, drum_drive, drum_gain, drum_norm) as f64 } else { low };
            horn_line[self.write] = high as f32;
            drum_line[self.write] = low as f32;
            let dry_l = l;
            let dry_r = r;
            let out_l = self.mic(0, dry_l, horn_line, drum_line, size, model);
            let out_r = self.mic(1, dry_r, horn_line, drum_line, size, model);
            left[i] = out_l as f32;
            right[i] = out_r as f32;
            self.write = if self.write + 1 == size { 0 } else { self.write + 1 };
        }
        self.horn.renorm();
        self.drum.renorm();
    }

    /// One microphone's sample: the rotor's delay and pattern at this microphone, the cabinet, and the dry/wet mix.
    #[inline]
    fn mic(&mut self, ch: usize, dry: f64, horn_line: &[f32], drum_line: &[f32], size: usize, model: &Model) -> f64 {
        let (cc, ss) = if ch == 0 { (self.cos_mic, -self.sin_mic) } else { (self.cos_mic, self.sin_mic) };
        let cos_h = self.horn.c * cc + self.horn.s * ss;
        let cos_d = self.drum.c * cc + self.drum.s * ss;
        let dh = ((self.cur[MIC_DISTANCE] + self.r_h * cos_h) * self.per_metre).clamp(1.0, (size - 2) as f64);
        let dd = ((self.cur[MIC_DISTANCE] + self.r_d * cos_d) * self.per_metre).clamp(1.0, (size - 2) as f64);
        let h = read(horn_line, size, self.write, dh);
        let d = read(drum_line, size, self.write, dd);
        let am = self.cur[AM];
        let gh = 1.0 - am * (1.0 - pattern(0.5 + 0.5 * cos_h, model.horn_squarings));
        let gd = 1.0 - am * (1.0 - pattern(0.5 + 0.5 * cos_d, model.drum_squarings));
        let wet = self.cur[HORN_LEVEL] * gh * h + self.cur[DRUM_LEVEL] * gd * d;
        let cab = self.cab_lp.run(ch, self.cab_hp.run(ch, wet as f32)) as f64;
        dry * (1.0 - self.cur[MIX]) + cab * self.cur[MIX] * self.cur[OUTPUT]
    }

    /// The crossover: a low-pass and a high-pass at `hz`, in parallel (their sum is flat).
    fn set_crossover(&mut self, hz: f64) {
        let w0 = 2.0 * math::PI * hz.clamp(20.0, 0.49 * self.rate) / self.rate;
        let (cw, sw) = (math::cos(w0), math::sin(w0));
        let a0 = 1.0 + sw / (2.0 * CROSSOVER_Q);
        let a1 = -2.0 * cw;
        let a2 = 1.0 - sw / (2.0 * CROSSOVER_Q);
        self.lp.set(0.5 * (1.0 - cw), 1.0 - cw, 0.5 * (1.0 - cw), a0, a1, a2);
        self.hp.set(0.5 * (1.0 + cw), -(1.0 + cw), 0.5 * (1.0 + cw), a0, a1, a2);
    }

    /// The cabinet: a fixed high-pass and a low-pass from 1.5 kHz to 8 kHz with the model's Q.
    fn set_cabinet(&mut self, tone: f64, q: f64) {
        let hz = CABINET_LP[0] + (CABINET_LP[1] - CABINET_LP[0]) * tone.clamp(0.0, 1.0);
        let w0 = 2.0 * math::PI * hz / self.rate;
        let (cw, sw) = (math::cos(w0), math::sin(w0));
        let a0 = 1.0 + sw / (2.0 * q);
        self.cab_lp.set(0.5 * (1.0 - cw), 1.0 - cw, 0.5 * (1.0 - cw), a0, -2.0 * cw, 1.0 - sw / (2.0 * q));
        let w0 = 2.0 * math::PI * CABINET_HP / self.rate;
        let (cw, sw) = (math::cos(w0), math::sin(w0));
        let a0 = 1.0 + sw / (2.0 * CROSSOVER_Q);
        self.cab_hp.set(0.5 * (1.0 + cw), -(1.0 + cw), 0.5 * (1.0 + cw), a0, -2.0 * cw, 1.0 - sw / (2.0 * CROSSOVER_Q));
    }
}

/// One sample of a rotor's speed moving `k` of the way to `target`. Within `AT_TARGET` of it the rotor is there,
/// so a stopped rotor holds still instead of creeping forever.
#[inline]
fn approach(speed: f64, target: f64, k: f64) -> f64 {
    let d = target - speed;
    if d.abs() < AT_TARGET {
        target
    } else {
        speed + k * d
    }
}

/// The amplitude pattern: the cosine raised to `2^squarings`, by repeated squaring.
#[inline]
fn pattern(x: f64, squarings: u32) -> f64 {
    match squarings {
        0 => x,
        1 => x * x,
        2 => {
            let y = x * x;
            y * y
        }
        3 => {
            let y = x * x;
            let z = y * y;
            z * z
        }
        _ => {
            let y = x * x;
            let z = y * y;
            let w = z * z;
            w * w
        }
    }
}

/// A fractional read of a line, `delay` samples behind the sample at `write`.
#[inline]
fn read(line: &[f32], size: usize, write: usize, delay: f64) -> f64 {
    let whole = math::floor(delay);
    let frac = delay - whole;
    // `delay` is at least 1 and below `size`, so one wrap each, without a divide.
    let w = whole as usize;
    let r0 = if write >= w { write - w } else { write + size - w };
    let r1 = if r0 == 0 { size - 1 } else { r0 - 1 };
    let a = line[r0] as f64;
    a + frac * (line[r1] as f64 - a)
}

/// The number of f32 the two lines hold at `rate`.
fn line(rate: f64) -> usize {
    (MAX_DELAY * rate) as usize + 4
}
