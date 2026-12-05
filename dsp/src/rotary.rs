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
//! can drive it too. A rotor's speed moves toward the target at `fast / accel` revolutions per second squared when it
//! speeds up and `fast / brake` when it slows down, so a spin-up from rest to fast takes `accel` seconds and a
//! spin-down from fast to rest takes `brake` seconds.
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
const GLIDING: [usize; 13] =
    [HORN_LEVEL, DRUM_LEVEL, CROSSOVER, DOPPLER, AM, MIC_DISTANCE, MIC_ANGLE, TONE, MIX, OUTPUT, DRIVE, DRIVE_HORN, DRIVE_ROTOR];

/// A model's fixed voicing: the rotors' radii (which set how deep each rotor's Doppler is), the shape of each
/// rotor's amplitude pattern (the number of squarings of the cosine, so 0 is a cardioid and 4 a narrow opening),
/// and the Q of the cabinet's low-pass.
struct Model {
    horn_radius: f64,
    drum_radius: f64,
    horn_squarings: u32,
    drum_squarings: u32,
    cabinet_q: f64,
}

/// The stock models. Model 3, Custom, is the neutral voicing; the panel controls are live in every model.
const MODELS: [Model; 4] = [
    Model { horn_radius: 0.20, drum_radius: 0.15, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7 },
    Model { horn_radius: 0.25, drum_radius: 0.18, horn_squarings: 1, drum_squarings: 3, cabinet_q: 0.9 },
    Model { horn_radius: 0.18, drum_radius: 0.12, horn_squarings: 2, drum_squarings: 4, cabinet_q: 0.6 },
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

/// The 2x half-band's even taps, then its odd ones (`data/measurements/rotary-drive/measure.py`:
/// a Hamming-windowed sinc at 0.25 of the 2x rate, 16 taps, the shortest length whose in-band
/// error is at or below -40 dB, measured at -44.1 dB).
const DRIVE_EVEN: [f32; 8] =
    [-3.39530545e-03, -1.34384601e-02, -5.34836178e-02, -1.93563779e-01, 6.30220404e-01, 9.80394449e-02, 2.81422851e-02, 5.86518234e-03];
const DRIVE_ODD: [f32; 8] =
    [5.86518234e-03, 2.81422851e-02, 9.80394449e-02, 6.30220404e-01, -1.93563779e-01, -5.34836178e-02, -1.34384601e-02, -3.39530545e-03];

/// The asymmetric tube-like curve (`data/measurements/rotary-drive/README.md`): `u (27 + u^2) / (27 + 9 u^2)`
/// with `u = x + 0.5`, clamped to `[-1, 1]`, minus its value at `x = 0` (`13.625 / 29.25`) so silence
/// stays silent. It is the only candidate the measurement found within 0.5 dB of `tanh(x + 0.5) - tanh(0.5)`
/// (0.387 dB), and it is a divide, not a libm call.
#[inline]
fn drive_curve(x: f32) -> f32 {
    let u = x + 0.5;
    let v = u * u;
    let p = if u > 1.0 {
        1.0
    } else if u < -1.0 {
        -1.0
    } else {
        u * (27.0 + v) / (27.0 + 9.0 * v)
    };
    p - 0.465_811_97
}

/// One rotor's drive: the 2x oversampled curve (linear interpolation up, the 16-tap half-band
/// down), with no allocation. `amount` is 0 for the linear path, which the caller skips.
struct Drive {
    /// The last 16 samples at 2x, newest first.
    hist: [f32; 16],
    /// The last base-rate sample, for the interpolation.
    prev: f32,
}

impl Drive {
    fn new() -> Drive {
        Drive { hist: [0.0; 16], prev: 0.0 }
    }
    /// One base-rate sample through the curve, `amount` of it.
    #[inline]
    fn run(&mut self, x: f32, amount: f32) -> f32 {
        let mid = 0.5 * (self.prev + x);
        self.prev = x;
        self.hist.copy_within(0..14, 2);
        self.hist[0] = x;
        self.hist[1] = mid;
        let mut y = 0.0;
        for k in 0..8 {
            y += DRIVE_EVEN[k] * self.hist[2 * k] + DRIVE_ODD[k] * self.hist[2 * k + 1];
        }
        x + amount * (drive_curve(y) - y)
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
    /// The cabinet amplifier's drive, per rotor after the crossover.
    horn_drive: Drive,
    drum_drive: Drive,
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
            horn_drive: Drive::new(),
            drum_drive: Drive::new(),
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
        self.horn_drive = Drive::new();
        self.drum_drive = Drive::new();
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

    /// A run of frames in place, the parameter table constant through it.
    pub fn run(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        let size = self.size;
        let (horn_line, rest) = memory.split_at_mut(size);
        let drum_line = &mut rest[..size];
        let model = &MODELS[(math::round(p[MODEL] as f64).max(0.0) as usize).min(MODELS.len() - 1)];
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
        let _ = &target;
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
        let horn_step =
            p[HORN_FAST] as f64 / if horn_target > self.horn.speed { (p[HORN_ACCEL] as f64).max(1e-6) } else { (p[HORN_BRAKE] as f64).max(1e-6) } / self.rate;
        let drum_step =
            p[DRUM_FAST] as f64 / if drum_target > self.drum.speed { (p[DRUM_ACCEL] as f64).max(1e-6) } else { (p[DRUM_BRAKE] as f64).max(1e-6) } / self.rate;
        self.r_h = model.horn_radius * self.cur[DOPPLER];
        self.r_d = model.drum_radius * self.cur[DOPPLER];
        // The drive is off at 0, and the whole 2x path is skipped then, so the output is the same as it was.
        // The amounts are read here, before the glide below moves them, so a block is one value.
        let horn_drive = if self.cur[DRIVE] > 0.0 { (self.cur[DRIVE] * self.cur[DRIVE_HORN]) as f32 } else { 0.0 };
        let drum_drive = if self.cur[DRIVE] > 0.0 { (self.cur[DRIVE] * self.cur[DRIVE_ROTOR]) as f32 } else { 0.0 };
        let _ = (horn_drive, drum_drive);
        for i in 0..n {
            for &k in GLIDING.iter() {
                let d = target[k] - self.cur[k];
                self.cur[k] += if d > glide {
                    glide
                } else if d < -glide {
                    -glide
                } else {
                    d
                };
            }
            let dh = (horn_target - self.horn.speed).clamp(-horn_step, horn_step);
            let dd = (drum_target - self.drum.speed).clamp(-drum_step, drum_step);
            self.horn.speed += dh;
            self.drum.speed += dd;
            self.horn.turn(2.0 * math::PI * self.horn.speed / self.rate);
            self.drum.turn(2.0 * math::PI * self.drum.speed / self.rate);
            let l = left[i] as f64;
            let r = right[i] as f64;
            let mono = 0.5 * (l + r);
            let low = self.lp.run(0, mono as f32) as f64;
            let high = self.hp.run(0, mono as f32) as f64;
            // The cabinet amplifier overdrives each rotor after the crossover.
            let high = if horn_drive > 0.0 { self.horn_drive.run(high as f32, horn_drive) as f64 } else { high };
            let low = if drum_drive > 0.0 { self.drum_drive.run(low as f32, drum_drive) as f64 } else { low };
            let _ = (high, low);
            let _ = horn_drive;
            horn_line[self.write] = high as f32;
            drum_line[self.write] = low as f32;
            let dry_l = l;
            let dry_r = r;
            let out_l = self.mic(0, dry_l, horn_line, drum_line, size, model);
            let out_r = self.mic(1, dry_r, horn_line, drum_line, size, model);
            left[i] = out_l as f32;
            right[i] = out_r as f32;
            self.write = (self.write + 1) % size;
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
        let dh = ((self.cur[MIC_DISTANCE] + self.r_h * cos_h) * self.rate / SOUND).clamp(1.0, (size - 2) as f64);
        let dd = ((self.cur[MIC_DISTANCE] + self.r_d * cos_d) * self.rate / SOUND).clamp(1.0, (size - 2) as f64);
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
    let r0 = (write + size - whole as usize) % size;
    let r1 = (r0 + size - 1) % size;
    let a = line[r0] as f64;
    a + frac * (line[r1] as f64 - a)
}

/// The number of f32 the two lines hold at `rate`.
fn line(rate: f64) -> usize {
    (MAX_DELAY * rate) as usize + 4
}
