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
//! The kernel's speed control is stepped (0 Stop, 1 Slow, 2 Fast); the plugin makes it from its two-state Speed and
//! its Stop switch. A rotor's speed approaches the target as a first-order lag whose time constant is `accel` when
//! it speeds up and `brake` when it slows down: after one time constant it has gone 63% of the way. A model with a
//! measured [`Cabinet`] aims the lag past the target by its `aim` offsets and stops it at the target, as the
//! reference it was measured from does, so a rotor arrives in a finite time; its horn speeds up through two lags in
//! cascade aimed at a multiple of the target, so its rate rises slowly at first.
//!
//! A model with a [`Cabinet`] (the Yamaha VCM models) replaces the setBfree-style signal path's band split, cabinet
//! and tone with its measured ones: each band's crossover filter (scaled by the Crossover control), its drive (a gain
//! into a curve and one out of it from Drive, always in the path) and its speaker's filters, a gain per band, an AM
//! scale per rotor, the horn heard from two mouths, the drum heard alike by both microphones, a background noise, and
//! its tone law (Studio's or Classic's).
use crate::eq::{first_order_shelf_at, Biquad};
use crate::math;
use crate::oversample::{shape, Drive, DRIVE_SLOPE};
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
/// The background noise level in dB (a measured cabinet's only; -120 and under is off). Past the table the plugin's
/// Speed and Stop sit at 23 and 24, so it is entry 25.
pub const NOISE: usize = 25;
/// At or under this Noise level the noise is off.
pub const NOISE_OFF_DB: f32 = -120.0;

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
/// the Q of the cabinet's low-pass, and a measured cabinet that replaces the band split, cabinet, tone and drive
/// laws (None: the setBfree-style ones).
pub struct Model {
    pub horn_radius: f64,
    pub drum_radius: f64,
    pub horn_squarings: u32,
    pub drum_squarings: u32,
    pub cabinet_q: f64,
    pub cabinet: Option<Cabinet>,
}

/// A cabinet measured from a reference: each band's filters and gain, the AM scale per rotor, how far past its
/// target each rotor's lag aims, and whether the drum reaches both microphones alike. Frequencies marked "x
/// Crossover" scale with the Crossover control; the rest are fixed. Gains in dB.
pub struct Cabinet {
    /// The drum band's second-order low-pass: its corner (x Crossover) and Q.
    pub drum_lp: f64,
    pub drum_lp_q: f64,
    /// The drum band's first-order low-pass after it (x Crossover).
    pub drum_lp1: f64,
    /// The horn band's high-pass, two second-order sections alike: corner (x Crossover) and Q.
    pub horn_hp: f64,
    pub horn_hp_q: f64,
    /// The horn's peak (Hz, Q, dB) and its second-order low-pass (Hz, Q).
    pub horn_peak_hz: f64,
    pub horn_peak_q: f64,
    pub horn_peak_db: f64,
    pub horn_lp_hz: f64,
    pub horn_lp_q: f64,
    /// Each band's gain into the mix, before its level control.
    pub drum_gain_db: f64,
    pub horn_gain_db: f64,
    /// The AM control's scale for each rotor.
    pub horn_am: f64,
    pub drum_am: f64,
    /// Speeding up, the horn runs two lags in cascade, each with the Horn Accel time constant, the first aimed at this
    /// times the target; it stops at the target.
    pub horn_up_ratio: f64,
    /// How far past the target each rotor's lag aims, in Hz: the horn's when it slows down, the drum's when it speeds
    /// up and when it slows down.
    pub horn_aim_down: f64,
    pub drum_aim_up: f64,
    pub drum_aim_down: f64,
    /// The drum reaches both microphones from the first's position: Mic Angle moves the horn alone.
    pub drum_mono: bool,
    /// The horn's second mouth: its gain against the first's, how much later it is heard (ms) and how far round the
    /// horn it points (degrees); its Doppler and amplitude pattern are the first's at its own angle. Gain 0: one mouth.
    pub horn_second_gain: f64,
    pub horn_second_delay_ms: f64,
    pub horn_second_angle: f64,
    /// Each band's drive curve, between its crossover and speaker filters: `u / sqrt(1 + (u / ceiling)^2)`, its slope
    /// 1 at rest, levelling out at the band's ceiling above and at `drive_asymmetry` times it below (input full scale 1).
    pub drum_drive_ceiling: f64,
    pub horn_drive_ceiling: f64,
    pub drive_asymmetry: f64,
    /// The background noise: white noise through a second-order low-pass (Hz, Q), added to each band after its drive
    /// (so through its crossover filter and its speaker's) and turned by the rotors; its rms into each band at Noise
    /// 0 dB.
    pub noise_lp_hz: f64,
    pub noise_lp_q: f64,
    pub noise_drum_rms: f64,
    pub noise_horn_rms: f64,
    /// The tone law ([`VcmTone`]).
    pub tone: VcmTone,
    /// A fixed drive before the band filters (Overdrive's): the drum's curve with this gain into it (dB) and its
    /// inverse out; 0: none.
    pub pre_drive_db: f64,
}

/// A measured cabinet's tone law. Studio: above the middle a first-order high shelf at `VCM_TONE_HIGH_HZ` rising
/// `VCM_TONE_HIGH_DB` a step and a low shelf at `VCM_TONE_LOW_HZ` falling `VCM_TONE_LOW_DB` a step, below it the drum's
/// band rising (`VCM_TONE_DRUM_DB`, `VCM_TONE_DRUM_POWER`). Classic: both shelves across the whole range, the high
/// one `VCM_TONE_HIGH_DB` and the low one `VCM_TONE_CLASSIC_LOW_DB` a step (falling above the middle, rising below).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VcmTone {
    Studio,
    Classic,
}

/// The stock models, each named in the panel after its source. Model 0 is setBfree's default geometry
/// (`plugins/legacy/setBfree/b_whirl/whirl.c`, `initValues`: `hornRadiusCm = 19.2` and `drumRadiusCm = 22.0`
/// at lines 94-95; `micDistCm = 42.0` at line 91 is the Mic Distance default). Model 1, Custom, is the neutral
/// voicing the panel starts from, not a sourced one; the panel controls are live in every model.
/// setBfree's `cfg/whirl-mellow.cfg` and `cfg/whirl-sharp.cfg` (and `whirl-x100.cfg`, which reads mellow and adds
/// comb delays) set only the horn's directivity filter -- `type`, `hz`, `q`, `gain` -- none of which this model
/// has, so they source no model here and models 1 and 2 are gone.
/// Model 2, Yamaha VCM, is Yamaha's VCM Rotary Speaker (type Studio, the MONTAGE M and MODX M Rotary Speaker block)
/// as renders of Yamaha's Expanded Softsynth Plugin measure it (data/measurements/vcm-rotary in this repository):
/// at Doppler 0.7 and AM 0.7, the panel defaults, the depths are the measured ones.
pub const MODELS: [Model; 5] = [
    Model { horn_radius: 0.192, drum_radius: 0.22, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7, cabinet: None },
    Model { horn_radius: 0.20, drum_radius: 0.15, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7, cabinet: None },
    Model { horn_radius: 0.131, drum_radius: 0.1829, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(VCM) },
    Model { horn_radius: 0.01, drum_radius: 0.0568, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(VCM_CLASSIC) },
    Model { horn_radius: 0.0095, drum_radius: 0.0193, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(VCM_OVERDRIVE) },
];

/// The Yamaha VCM model's cabinet (data/measurements/vcm-rotary/README.md has each number's take and fit).
pub const VCM: Cabinet = Cabinet {
    drum_lp: 0.588,
    drum_lp_q: 0.651,
    drum_lp1: 0.887,
    horn_hp: 1.42,
    horn_hp_q: 1.0,
    horn_peak_hz: 1727.0,
    horn_peak_q: 0.829,
    horn_peak_db: 12.6,
    horn_lp_hz: 3595.0,
    horn_lp_q: 1.205,
    drum_gain_db: 18.1,
    horn_gain_db: 7.5,
    horn_am: 1.25,
    drum_am: 0.366,
    horn_up_ratio: 2.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    horn_second_gain: 0.96,
    horn_second_delay_ms: 1.5,
    horn_second_angle: 211.6,
    drum_drive_ceiling: 0.427,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.0902,
    noise_horn_rms: 0.0356,
    tone: VcmTone::Studio,
    pre_drive_db: 0.0,
};

/// Type Classic (data/measurements/vcm-rotary-gaps/README.md): its own band filters, depths and noise; Studio's
/// speeds, times, drive law and horn mouths; the tone law the plugin's code gives (shelves across the whole range).
pub const VCM_CLASSIC: Cabinet = Cabinet {
    drum_lp: 0.5022,
    drum_lp_q: 0.8389,
    drum_lp1: 1.7585,
    horn_hp: 1.65,
    horn_hp_q: 1.0571,
    horn_peak_hz: 1526.0,
    horn_peak_q: 5.93,
    horn_peak_db: 13.87,
    horn_lp_hz: 3215.0,
    horn_lp_q: 1.807,
    drum_gain_db: 13.6,
    horn_gain_db: 9.5,
    horn_am: 1.1,
    drum_am: 0.047,
    horn_up_ratio: 2.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    horn_second_gain: 0.982,
    horn_second_delay_ms: 0.078,
    horn_second_angle: 188.9,
    drum_drive_ceiling: 0.467,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.0902,
    noise_horn_rms: 0.0356,
    tone: VcmTone::Classic,
    pre_drive_db: 0.0,
};

/// Type Overdrive: Classic's laws with its own band filters, depths and noise, and a fixed drive before the band
/// filters (the plugin's code adds a preamp stage for this type alone).
pub const VCM_OVERDRIVE: Cabinet = Cabinet {
    drum_lp: 0.537,
    drum_lp_q: 1.1112,
    drum_lp1: 2.4363,
    horn_hp: 1.0573,
    horn_hp_q: 0.9845,
    horn_peak_hz: 1797.5,
    horn_peak_q: 0.2795,
    horn_peak_db: 22.81,
    horn_lp_hz: 4637.6,
    horn_lp_q: 1.7544,
    drum_gain_db: 12.6,
    horn_gain_db: -0.3,
    horn_am: 1.1,
    drum_am: 0.204,
    horn_up_ratio: 2.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    horn_second_gain: 0.888,
    horn_second_delay_ms: 0.078,
    horn_second_angle: 186.0,
    drum_drive_ceiling: 0.467,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.1164,
    noise_horn_rms: 0.0459,
    tone: VcmTone::Classic,
    pre_drive_db: 11.0,
};

/// The VCM tone law: above the middle (Tone 0.5 is the reference's 64 of 127) a first-order high shelf at
/// `VCM_TONE_HIGH_HZ` rising `VCM_TONE_HIGH_DB` dB a step and a first-order low shelf at `VCM_TONE_LOW_HZ` falling
/// `VCM_TONE_LOW_DB` a step; below it the drum's band rises by `VCM_TONE_DRUM_DB` x ((64 - step) / 64) ^
/// `VCM_TONE_DRUM_POWER` dB. A step is 1/127 of the control.
pub const VCM_TONE_HIGH_HZ: f64 = 2023.0;
pub const VCM_TONE_HIGH_DB: f64 = 0.16;
pub const VCM_TONE_LOW_HZ: f64 = 213.0;
pub const VCM_TONE_LOW_DB: f64 = 0.04;
pub const VCM_TONE_DRUM_DB: f64 = 10.7;
pub const VCM_TONE_DRUM_POWER: f64 = 1.7;
/// The Classic tone law's low shelf, dB a step.
pub const VCM_TONE_CLASSIC_LOW_DB: f64 = 0.1;
/// The VCM drive law: the gain into the curve and the gain out of it, in dB, at Drive 0, 0.1 ... 1.0 (the
/// reference's Drive 0-127 in tenths), linear between.
pub const VCM_DRIVE_IN_DB: [f64; 11] = [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0];
pub const VCM_DRIVE_OUT_DB: [f64; 11] = [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0];

/// The background noise generator's seed (xorshift32).
const NOISE_SEED: u32 = 0x2545_f491;

/// A rotor: a unit vector (its angle) and its speed in revolutions per second.
struct Rotor {
    c: f64,
    s: f64,
    speed: f64,
    /// The first lag of a cascaded speed-up (the speed follows it); the speed itself otherwise.
    pull: f64,
}

impl Rotor {
    fn new() -> Rotor {
        Rotor { c: 1.0, s: 0.0, speed: 0.0, pull: 0.0 }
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
    /// A measured cabinet's band filters on the mono input (drum: low-pass, first-order low-pass; horn: two
    /// high-pass sections, the peak, the low-pass) and its tone shelves on the wet output (high, low).
    drum_bq: [Biquad; 2],
    horn_bq: [Biquad; 4],
    tone_bq: [Biquad; 2],
    /// The model the coefficients were last built for.
    coeff_model: usize,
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
    /// A measured cabinet's drum band drive (2x, before its filters; the horn's is `horn_drive`).
    drum_drive: Drive,
    /// The background noise's generator state and its low-pass (it then runs through the band filters' second channel).
    noise_seed: u32,
    noise_bq: Biquad,
    /// A measured cabinet's fixed drive before the band filters (Overdrive's), 2x.
    pre_drive: Drive,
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
            drum_bq: [Biquad::default(); 2],
            horn_bq: [Biquad::default(); 4],
            tone_bq: [Biquad::default(); 2],
            coeff_model: usize::MAX,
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
            drum_drive: Drive::new(),
            noise_seed: NOISE_SEED,
            noise_bq: Biquad::default(),
            pre_drive: Drive::new(),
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
        for b in self.drum_bq.iter_mut().chain(self.horn_bq.iter_mut()).chain(self.tone_bq.iter_mut()) {
            b.reset();
        }
        self.coeff_model = usize::MAX;
        self.coeff_crossover = -1.0;
        self.coeff_cabinet = -1.0;
        self.started = false;
        self.silent = 0;
        self.horn_drive = Drive::new();
        self.drum_delay = Delay15 { buf: [0.0; 15], pos: 0 };
        self.drum_drive = Drive::new();
        self.noise_seed = NOISE_SEED;
        self.noise_bq.reset();
        self.pre_drive = Drive::new();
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
        // An index past the end takes the last model, as the plugin's parameter clamp does to a stored value.
        let index = (math::round(p[MODEL] as f64).max(0.0) as usize).min(MODELS.len() - 1);
        let model = &MODELS[index];
        let cabinet = model.cabinet.as_ref();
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
        if index != self.coeff_model {
            self.coeff_model = index;
            self.coeff_crossover = -1.0;
            self.coeff_cabinet = -1.0;
        }
        if (self.cur[CROSSOVER] - self.coeff_crossover).abs() > 1e-3 {
            match cabinet {
                Some(c) => self.set_bands(c, self.cur[CROSSOVER]),
                None => self.set_crossover(self.cur[CROSSOVER]),
            }
            self.coeff_crossover = self.cur[CROSSOVER];
        }
        if (self.cur[TONE] - self.coeff_cabinet).abs() > 1e-3 {
            match cabinet {
                Some(c) => self.set_vcm_tone(self.cur[TONE], c.tone),
                None => self.set_cabinet(self.cur[TONE], model.cabinet_q),
            }
            self.coeff_cabinet = self.cur[TONE];
        }
        let glide = 1.0 / (GLIDE * self.rate);
        // A rotor approaches its target speed as a first-order lag, its time constant the accel time when it
        // speeds up and the brake time when it slows down (setBfree's b_whirl/whirl.c models the motor and
        // belt the same way).
        let lag = |up: bool, accel: f32, brake: f32| 1.0 - math::exp(-1.0 / ((if up { accel } else { brake }) as f64).max(1e-3) / self.rate);
        let (horn_up, drum_up) = (horn_target > self.horn.speed, drum_target > self.drum.speed);
        let horn_k = lag(horn_up, p[HORN_ACCEL], p[HORN_BRAKE]);
        let drum_k = lag(drum_up, p[DRUM_ACCEL], p[DRUM_BRAKE]);
        // A measured cabinet's lag aims past the target (and stops at it); otherwise it aims at the target.
        let aim = |target: f64, up: bool, offsets: (f64, f64)| if up { target + offsets.0 } else { (target - offsets.1).min(target) };
        let (horn_aim, drum_aim) = match cabinet {
            Some(c) => (aim(horn_target, horn_up, (0.0, c.horn_aim_down)), aim(drum_target, drum_up, (c.drum_aim_up, c.drum_aim_down))),
            None => (horn_target, drum_target),
        };
        // A measured cabinet's horn speeds up through two lags in cascade, the first aimed at a multiple of the target.
        let horn_pull = match cabinet {
            Some(c) if horn_up && c.horn_up_ratio > 0.0 => Some(horn_target * c.horn_up_ratio),
            _ => None,
        };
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
        // The VCM drive law: the curve always in the path, before the band filters, Drive (times its trim) setting
        // the gain into it and the gain out of it from the measured tables; a quiet signal comes out at their product.
        let vcm_law = |d: f32| {
            let x = (d as f64).clamp(0.0, 1.0) * 10.0;
            let i = (x as usize).min(9);
            let f = x - i as f64;
            let db = |t: &[f64; 11]| t[i] + f * (t[i + 1] - t[i]);
            (math::powf(10.0, db(&VCM_DRIVE_IN_DB) / 20.0) as f32, math::powf(10.0, db(&VCM_DRIVE_OUT_DB) / 20.0) as f32)
        };
        let (vcm_horn, vcm_drum) = (vcm_law(horn_drive), vcm_law(drum_drive));
        // The reciprocals of each band's ceilings, above and below.
        let ceiling = |c: Option<&Cabinet>, horn: bool| {
            c.map_or((1.0, 1.0), |c| {
                let top = if horn { c.horn_drive_ceiling } else { c.drum_drive_ceiling };
                ((1.0 / top) as f32, (1.0 / (top * c.drive_asymmetry)) as f32)
            })
        };
        let (drum_ceiling, horn_ceiling) = (ceiling(cabinet, false), ceiling(cabinet, true));
        // A fixed drive before the band filters: its gain into the curve, or none.
        let pre = cabinet.map_or(0.0, |c| if c.pre_drive_db > 0.0 { math::powf(10.0, c.pre_drive_db / 20.0) as f32 } else { 0.0 });
        // The background noise's peak (a uniform source: its rms times sqrt 3) and each band's share, or none.
        let (noise, noise_drum, noise_horn) = match cabinet {
            Some(c) if p[NOISE] > NOISE_OFF_DB => {
                let peak = math::sqrt(3.0) * math::powf(10.0, p[NOISE] as f64 / 20.0);
                (peak as f32, (c.noise_drum_rms / c.noise_horn_rms) as f32, (c.noise_horn_rms * peak) as f32)
            }
            _ => (0.0, 0.0, 0.0),
        };
        if noise > 0.0 {
            // The noise plays with nothing coming in, so the rotary is never quiet while it is on.
            self.silent = 0;
        }
        // Radians per sample for a speed in revolutions per second.
        let turn = 2.0 * math::PI / self.rate;
        // Each band's fixed gain and AM scale: a measured cabinet's (with the VCM tone's drum boost below the middle
        // of Tone), or none.
        let gains = match cabinet {
            Some(c) => {
                let step = self.cur[TONE].clamp(0.0, 1.0) * 127.0;
                let boost =
                    if step < 64.0 && c.tone == VcmTone::Studio { VCM_TONE_DRUM_DB * math::powf((64.0 - step) / 64.0, VCM_TONE_DRUM_POWER) } else { 0.0 };
                Gains {
                    horn: math::powf(10.0, c.horn_gain_db / 20.0),
                    drum: math::powf(10.0, (c.drum_gain_db + boost) / 20.0),
                    horn_am: c.horn_am,
                    drum_am: c.drum_am,
                    drum_mono: c.drum_mono,
                    tone: true,
                    second: c.horn_second_gain,
                    second_cos: math::cos(c.horn_second_angle * math::PI / 180.0),
                    second_sin: math::sin(c.horn_second_angle * math::PI / 180.0),
                    second_delay: c.horn_second_delay_ms * 1e-3 * self.rate,
                }
            }
            None => Gains {
                horn: 1.0,
                drum: 1.0,
                horn_am: 1.0,
                drum_am: 1.0,
                drum_mono: false,
                tone: false,
                second: 0.0,
                second_cos: 1.0,
                second_sin: 0.0,
                second_delay: 0.0,
            },
        };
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
            match horn_pull {
                Some(pull) => {
                    self.horn.pull += horn_k * (pull - self.horn.pull);
                    self.horn.speed = (self.horn.speed + horn_k * (self.horn.pull - self.horn.speed)).min(horn_target);
                }
                None => {
                    self.horn.speed = approach(self.horn.speed, horn_target, horn_aim, horn_k);
                    self.horn.pull = self.horn.speed;
                }
            }
            self.drum.speed = approach(self.drum.speed, drum_target, drum_aim, drum_k);
            self.horn.turn(self.horn.speed * turn);
            self.drum.turn(self.drum.speed * turn);
            let l = left[i] as f64;
            let r = right[i] as f64;
            let mono = 0.5 * (l + r);
            let (low, high) = match cabinet {
                Some(_) => {
                    // Each band's drive between its crossover filter (the drum's low-pass, the horn's high-pass) and
                    // its speaker's (the drum's first-order low-pass, the horn's peak and low-pass), which shape
                    // what the drive adds.
                    let soft = |u: f32, c: (f32, f32)| {
                        let v = u * if u > 0.0 { c.0 } else { c.1 };
                        u / math::sqrtf(1.0 + v * v)
                    };
                    let mono = if pre > 0.0 { self.pre_drive.run(mono as f32, |z| soft(pre * z, drum_ceiling) / pre) as f64 } else { mono };
                    let d = self.drum_bq[0].run(0, mono as f32);
                    let mut d = self.drum_drive.run(d, |z| soft(vcm_drum.0 * z, drum_ceiling) * vcm_drum.1);
                    let h = self.horn_bq[0].run(0, mono as f32);
                    let h = self.horn_bq[1].run(0, h);
                    let mut h = self.horn_drive.run(h, |z| soft(vcm_horn.0 * z, horn_ceiling) * vcm_horn.1);
                    if noise > 0.0 {
                        // The noise joins after the drive, through the crossover filters' second channel.
                        self.noise_seed ^= self.noise_seed << 13;
                        self.noise_seed ^= self.noise_seed >> 17;
                        self.noise_seed ^= self.noise_seed << 5;
                        let n = self.noise_bq.run(0, noise_horn * (self.noise_seed as i32 as f32 * (1.0 / 2_147_483_648.0)));
                        d += self.drum_bq[0].run(1, noise_drum * n);
                        let nh = self.horn_bq[0].run(1, n);
                        h += self.horn_bq[1].run(1, nh);
                    }
                    let d = self.drum_bq[1].run(0, d);
                    let h = self.horn_bq[2].run(0, h);
                    let h = self.horn_bq[3].run(0, h);
                    (d as f64, h as f64)
                }
                None => {
                    let (low, high) = (self.lp.run(0, mono as f32) as f64, self.hp.run(0, mono as f32) as f64);
                    // The cabinet amplifier overdrives each rotor after the crossover.
                    // The horn's 2x path and the drum's delay run on every sample, so their history is current when
                    // the drive comes on; with Drive at 0 both rotors keep their input.
                    let driven_high = self.horn_drive.run(high as f32, |z| shape(z, horn_drive, horn_gain, horn_norm)) as f64;
                    let delayed_low = self.drum_delay.run(low as f32);
                    let high = if drive_on { driven_high } else { high };
                    let low = if drive_on { shape(delayed_low, drum_drive, drum_gain, drum_norm) as f64 } else { low };
                    (low, high)
                }
            };
            horn_line[self.write] = high as f32;
            drum_line[self.write] = low as f32;
            let dry_l = l;
            let dry_r = r;
            let out_l = self.mic(0, dry_l, horn_line, drum_line, size, model, gains);
            let out_r = self.mic(1, dry_r, horn_line, drum_line, size, model, gains);
            left[i] = out_l as f32;
            right[i] = out_r as f32;
            self.write = if self.write + 1 == size { 0 } else { self.write + 1 };
        }
        self.horn.renorm();
        self.drum.renorm();
    }

    /// One microphone's sample: the rotor's delay and pattern at this microphone, the cabinet, and the dry/wet mix.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn mic(&mut self, ch: usize, dry: f64, horn_line: &[f32], drum_line: &[f32], size: usize, model: &Model, g: Gains) -> f64 {
        let (cc, ss) = if ch == 0 { (self.cos_mic, -self.sin_mic) } else { (self.cos_mic, self.sin_mic) };
        let cos_h = self.horn.c * cc + self.horn.s * ss;
        // The drum heard alike by both microphones takes the first's position.
        let cos_d = if g.drum_mono { self.drum.c * self.cos_mic - self.drum.s * self.sin_mic } else { self.drum.c * cc + self.drum.s * ss };
        let dh = ((self.cur[MIC_DISTANCE] + self.r_h * cos_h) * self.per_metre).clamp(1.0, (size - 2) as f64);
        let dd = ((self.cur[MIC_DISTANCE] + self.r_d * cos_d) * self.per_metre).clamp(1.0, (size - 2) as f64);
        let h = read(horn_line, size, self.write, dh);
        let d = read(drum_line, size, self.write, dd);
        let am = self.cur[AM];
        // The horn's sound with its amplitude pattern (and its second mouth's, if it has one).
        let mut h = (1.0 - am * g.horn_am * (1.0 - pattern(0.5 + 0.5 * cos_h, model.horn_squarings))) * h;
        if g.second > 0.0 {
            // The second mouth: the horn's vector turned by its angle, heard `second_delay` samples later.
            let (c2, s2) = (self.horn.c * g.second_cos - self.horn.s * g.second_sin, self.horn.s * g.second_cos + self.horn.c * g.second_sin);
            let cos_2 = c2 * cc + s2 * ss;
            let d2 = ((self.cur[MIC_DISTANCE] + self.r_h * cos_2) * self.per_metre + g.second_delay).clamp(1.0, (size - 2) as f64);
            let g2 = 1.0 - am * g.horn_am * (1.0 - pattern(0.5 + 0.5 * cos_2, model.horn_squarings));
            h += g.second * g2 * read(horn_line, size, self.write, d2);
        }
        let gd = 1.0 - am * g.drum_am * (1.0 - pattern(0.5 + 0.5 * cos_d, model.drum_squarings));
        let wet = if g.tone {
            g.horn * self.cur[HORN_LEVEL] * h + g.drum * self.cur[DRUM_LEVEL] * gd * d
        } else {
            self.cur[HORN_LEVEL] * h + self.cur[DRUM_LEVEL] * gd * d
        };
        let cab = if g.tone {
            let x = self.cab_hp.run(ch, wet as f32);
            let x = self.tone_bq[0].run(ch, x);
            self.tone_bq[1].run(ch, x) as f64
        } else {
            self.cab_lp.run(ch, self.cab_hp.run(ch, wet as f32)) as f64
        };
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

    /// A measured cabinet's band filters, the drum's and the horn's corners at their ratios to `hz` (the Crossover).
    fn set_bands(&mut self, c: &Cabinet, hz: f64) {
        let top = 0.45 * self.rate;
        let lp1 = (c.drum_lp1 * hz).min(top);
        let k = math::tan(math::PI * lp1 / self.rate);
        set_rbj(&mut self.drum_bq[0], Shape::LowPass, (c.drum_lp * hz).min(top), c.drum_lp_q, 0.0, self.rate);
        self.drum_bq[1].set(k, k, 0.0, 1.0 + k, k - 1.0, 0.0);
        set_rbj(&mut self.horn_bq[0], Shape::HighPass, (c.horn_hp * hz).min(top), c.horn_hp_q, 0.0, self.rate);
        set_rbj(&mut self.horn_bq[1], Shape::HighPass, (c.horn_hp * hz).min(top), c.horn_hp_q, 0.0, self.rate);
        set_rbj(&mut self.horn_bq[2], Shape::Peak, c.horn_peak_hz.min(top), c.horn_peak_q, c.horn_peak_db, self.rate);
        set_rbj(&mut self.horn_bq[3], Shape::LowPass, c.horn_lp_hz.min(top), c.horn_lp_q, 0.0, self.rate);
        set_rbj(&mut self.noise_bq, Shape::LowPass, c.noise_lp_hz.min(top), c.noise_lp_q, 0.0, self.rate);
    }

    /// The VCM tone's shelves (its drum boost below the middle is a gain, in `run`); the cabinet's fixed
    /// high-pass as `set_cabinet` builds it.
    fn set_vcm_tone(&mut self, tone: f64, law: VcmTone) {
        let t = tone.clamp(0.0, 1.0) * 127.0 - 64.0;
        let (high, low) = match law {
            VcmTone::Studio => (VCM_TONE_HIGH_DB * t.max(0.0), -VCM_TONE_LOW_DB * t.max(0.0)),
            VcmTone::Classic => (VCM_TONE_HIGH_DB * t, -VCM_TONE_CLASSIC_LOW_DB * t),
        };
        first_order_shelf_at(&mut self.tone_bq[0], VCM_TONE_HIGH_HZ, high, true, self.rate);
        first_order_shelf_at(&mut self.tone_bq[1], VCM_TONE_LOW_HZ, low, false, self.rate);
        self.set_cabinet(tone, 0.7);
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

/// One sample of a rotor's speed moving `k` of the way to `aim`, never past `target`. Within `AT_TARGET` of the
/// target the rotor is there, so a stopped rotor holds still instead of creeping forever. With the aim at the target
/// this is a first-order lag to it.
#[inline]
fn approach(speed: f64, target: f64, aim: f64, k: f64) -> f64 {
    let d = target - speed;
    if d.abs() < AT_TARGET {
        target
    } else {
        let v = speed + k * (aim - speed);
        if (d > 0.0 && v > target) || (d < 0.0 && v < target) {
            target
        } else {
            v
        }
    }
}

/// A measured cabinet's per-block values for the microphones.
#[derive(Clone, Copy)]
struct Gains {
    horn: f64,
    drum: f64,
    horn_am: f64,
    drum_am: f64,
    drum_mono: bool,
    /// The measured cabinet's path: its gains and its tone shelves in place of the cabinet low-pass.
    tone: bool,
    /// The horn's second mouth: its gain (0: none), its angle round the horn (cosine, sine) and its extra delay in
    /// samples.
    second: f64,
    second_cos: f64,
    second_sin: f64,
    second_delay: f64,
}

#[derive(Clone, Copy)]
enum Shape {
    LowPass,
    HighPass,
    Peak,
}

/// A second-order low-pass, high-pass or peak (the RBJ cookbook's) at `rate`.
fn set_rbj(b: &mut Biquad, shape: Shape, hz: f64, q: f64, db: f64, rate: f64) {
    let w0 = 2.0 * math::PI * hz / rate;
    let (cw, sw) = (math::cos(w0), math::sin(w0));
    let al = sw / (2.0 * q);
    match shape {
        Shape::LowPass => b.set(0.5 * (1.0 - cw), 1.0 - cw, 0.5 * (1.0 - cw), 1.0 + al, -2.0 * cw, 1.0 - al),
        Shape::HighPass => b.set(0.5 * (1.0 + cw), -(1.0 + cw), 0.5 * (1.0 + cw), 1.0 + al, -2.0 * cw, 1.0 - al),
        Shape::Peak => {
            let a = math::powf(10.0, db / 40.0);
            b.set(1.0 + al * a, -2.0 * cw, 1.0 - al * a, 1.0 + al / a, -2.0 * cw, 1.0 - al / a)
        }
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
