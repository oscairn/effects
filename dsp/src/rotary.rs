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
//! reference it was measured from does, so a rotor arrives in a finite time; its horn speeds up as a lightly damped
//! second-order rise stopped at the target (the reference's own speed state), so its rate rises slowly at first.
//!
//! A model with a [`Cabinet`] (a measured model's file carries it) replaces the setBfree-style signal path's band split, cabinet
//! and tone with its measured ones: each band's crossover filter (scaled by the Crossover control), its drive (a gain
//! into a curve and one out of it from Drive, always in the path) and its speaker's filters, a gain per band, an AM
//! scale per rotor, the horn heard from two mouths, the drum heard alike by both microphones, a background noise, and
//! its tone, drive and horn speed-up laws ([`Laws`]).
//!
//! A model with an [`Enclosure`] replaces the whole wet path instead: motors that ramp at a constant rate, two horn
//! lines that feed each other, a triangle for each amplitude pattern, a fixed reflection beside each moving tap and a
//! mix that crosses the horn between the sides.
use crate::bbd_chorus::{shelves, wrapped, LowCut};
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
/// The continuous controls glide to a new value over this long, in seconds (a change of [`glide_span`]).
const GLIDE: f64 = 0.02;
/// While the crossover glides, its filters follow it in runs of this many frames.
const CROSSOVER_RUN: usize = 32;
/// The change a control makes in [`GLIDE`]: the whole range of the ones in hertz and degrees, 1 for the others.
#[inline]
fn glide_span(control: usize) -> f64 {
    match control {
        CROSSOVER => 1800.0,
        MIC_ANGLE => 180.0,
        _ => 1.0,
    }
}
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
/// laws (None: the setBfree-style ones). A model has a cabinet or an enclosure, not both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    pub horn_radius: f64,
    pub drum_radius: f64,
    pub horn_squarings: u32,
    pub drum_squarings: u32,
    pub cabinet_q: f64,
    pub cabinet: Option<Cabinet>,
    pub enclosure: Option<Enclosure>,
}

/// A rotary speaker measured as one enclosure. Its lines and sweeps are its own, so Mic Distance does nothing; Mic
/// Angle is how far apart the two horn mouths are heard (180 degrees: opposite). Horn and Drum Accel are the time from
/// Slow to Fast and Brake the time back, the speed changing at that constant rate wherever it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enclosure {
    /// The horn's low-pass, band-pass and high-pass (Hz, Q), in series after the crossover, and its low cut (Hz).
    pub horn_lp: (f64, f64),
    pub horn_bp: (f64, f64),
    pub horn_hp: (f64, f64),
    pub horn_cut_hz: f64,
    /// The drum's two peaks (Hz, Q, dB) and two low-passes (Hz, Q), in series after the crossover, and its low cut.
    pub drum_peaks: [(f64, f64, f64); 2],
    pub drum_lps: [(f64, f64); 2],
    pub drum_cut_hz: f64,
    /// Each rotor's moving tap: its middle delay and how far it swings from end to end at Doppler 1 (ms).
    pub horn_delay_ms: f64,
    pub horn_sweep_ms: f64,
    pub drum_delay_ms: f64,
    pub drum_sweep_ms: f64,
    /// How much of a moving tap goes back in: the horn's into the other mouth's line, the drum's into its own.
    pub horn_feedback: f64,
    pub drum_feedback: f64,
    /// The fixed reflections: delay (ms) and gain. The horn's turns with its mouth's pattern, the drum's does not.
    pub horn_reflection: (f64, f64),
    pub drum_reflection: (f64, f64),
    /// The drum's moving tap in the mix; the horn's is 1.
    pub drum_gain: f64,
    /// The amplitude patterns: the middle gain and how far it swings from end to end at AM 1.
    pub horn_am: (f64, f64),
    pub drum_am: (f64, f64),
    /// How much of a mouth crosses to the other side at Mic Angle 0; it falls to none at the last `spread` angle.
    pub cross: f64,
    /// The Mic Angles (degrees, rising from 0) at even steps of that fall.
    pub spread: [f64; 11],
    /// The tone shelves (400 Hz and 2 kHz, dB) at Tone 0.5; Tone tilts them by `tone_db` each way.
    pub low_db: f64,
    pub high_db: f64,
    pub tone_db: f64,
}

/// A cabinet measured from a reference: each band's filters and gain, the AM scale per rotor, how far past its
/// target each rotor's lag aims, and whether the drum reaches both microphones alike. Frequencies marked "x
/// Crossover" scale with the Crossover control; the rest are fixed. Gains in dB.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// How long the horn holds its speed after a switch upward before it starts to speed up, ms.
    pub horn_up_delay_ms: f64,
    /// How far past the target each rotor's lag aims, in Hz: the horn's when it slows down, the drum's when it speeds
    /// up and when it slows down.
    pub horn_aim_down: f64,
    pub drum_aim_up: f64,
    pub drum_aim_down: f64,
    /// The drum reaches both microphones from the first's position: Mic Angle moves the horn alone.
    pub drum_mono: bool,
    /// Dips in the speakers' responses, peak filters after each band's speaker filters: (Hz, Q, dB), two on the drum
    /// and one on the horn; 0 dB is none.
    pub drum_dips: [(f64, f64, f64); 2],
    pub horn_dip: (f64, f64, f64),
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
    /// The tone, drive and horn speed-up laws ([`Laws`]).
    pub laws: Laws,
    /// A preamp before the band filters (Overdrive's): the curve `u / sqrt(1 + u^2)` on the input over its peak
    /// envelope, its gain `pre_drive_db` at the level 0.1 and rising with the envelope to `pre_drive_power` (0: no
    /// preamp), its fundamental divided back out; out at `pre_drive_out_db`, rising with the envelope to
    /// `pre_drive_expand`.
    pub pre_drive_db: f64,
    pub pre_drive_power: f64,
    pub pre_drive_out_db: f64,
    pub pre_drive_expand: f64,
}

/// A measured cabinet's laws, all data from the model file. Tone: a first-order high shelf at `tone_high_hz`,
/// `tone_high_db` dB a step over 64, and a first-order low shelf at `tone_low_hz`, `-tone_low_db` dB a step; a step
/// is 1/127 of the control (Tone 0.5 is the reference's 64 of 127). `tone_table` gives, at Tone 0, 1/4, 1/2, 3/4 and
/// 1 (linear between), the drum's and the horn's gains as powers of ten and the high and low shelves' steps over 64;
/// the gains are taken against their value at step 64, where the cabinet's gains were measured, and the steps are
/// truncated to whole ones when `tone_whole_steps`. Drive: the gain into the curve and the gain out of it, in dB, at
/// Drive 0, 0.1 ... 1.0, linear between; `drive_even` at the same points is how much of the input's magnitude (to the
/// power 1.25) is added to it before the band filters, which makes even harmonics alone (not used with a preamp). The
/// horn speeding up: a second-order rise toward the target, stopped there, its natural frequency times the Horn Accel
/// time (rad) `horn_up_rate`, its damping (the speed's change lost per radian) `horn_up_damping`, and the speed's
/// change when it starts as a fraction of the rate times the speed it leaves (none from Stop) `horn_up_kick`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laws {
    pub tone_high_hz: f64,
    pub tone_high_db: f64,
    pub tone_low_hz: f64,
    pub tone_low_db: f64,
    pub tone_table: [[f64; 4]; 5],
    pub tone_whole_steps: bool,
    pub drive_in_db: [f64; 11],
    pub drive_out_db: [f64; 11],
    pub drive_even: [f64; 11],
    pub horn_up_rate: f64,
    pub horn_up_damping: f64,
    pub horn_up_kick: f64,
}

impl Laws {
    /// Laws that change nothing: flat shelves, a drive curve with no gain change and a plain horn speed-up. What a
    /// cabinet without `laws` in its file gets, and what a model without a cabinet runs on (they are not read then).
    pub const NEUTRAL: Laws = Laws {
        tone_high_hz: 2000.0,
        tone_high_db: 0.0,
        tone_low_hz: 200.0,
        tone_low_db: 0.0,
        tone_table: [[0.0; 4]; 5],
        tone_whole_steps: false,
        drive_in_db: [0.0; 11],
        drive_out_db: [0.0; 11],
        drive_even: [0.0; 11],
        horn_up_rate: 1.0,
        horn_up_damping: 0.0,
        horn_up_kick: 1.0,
    };
}

impl Model {
    /// The built-in fallback model used when no model file is loaded (setBfree's default geometry,
    /// `b_whirl/whirl.c` `initValues`: horn radius 19.2 cm, drum radius 22.0 cm).
    pub const DEFAULT: Model =
        Model { horn_radius: 0.192, drum_radius: 0.22, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7, cabinet: None, enclosure: None };
}

impl Default for Model {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The tone at `tone` (0-1) from a law's table: the drum's and the horn's gains (linear) and the high and low
/// shelves' steps over 64.
fn table_tone(laws: &Laws, tone: f64) -> (f64, f64, f64, f64) {
    let table = &laws.tone_table;
    let f = tone.clamp(0.0, 1.0) * 4.0;
    let i = (f as usize).min(4);
    let (a, b, x) = (table[i], table[i.min(3) + 1], f - i as f64);
    let gain = |n: usize| {
        let (p, q) = (math::powf(10.0, a[n]), math::powf(10.0, b[n]));
        p + x * (q - p)
    };
    let step = |n: usize| {
        let v = a[n] + x * (b[n] - a[n]);
        if laws.tone_whole_steps {
            math::floor(v + 64.0) - 64.0
        } else {
            v
        }
    };
    (gain(0), gain(1), step(2), step(3))
}

/// Overdrive's preamp: its envelope's release (s) and the level its gain `pre_drive_db` is at (input full scale 1).
const PRE_RELEASE: f64 = 0.1;
const PRE_LEVEL: f32 = 0.1;
/// The fundamental of `u / sqrt(1 + u^2)` over its gain for a unit sine at gain 0, 0.5 ... 64.
#[allow(clippy::excessive_precision)]
const PRE_FUNDAMENTAL: [f32; 129] = [
    1.000000, 0.918664, 0.762760, 0.623422, 0.517486, 0.438590, 0.378908, 0.332697, 0.296084, 0.266470, 0.242080, 0.221677, 0.204377, 0.189533, 0.176666,
    0.165410, 0.155485, 0.146669, 0.138788, 0.131703, 0.125300, 0.119485, 0.114182, 0.109326, 0.104864, 0.100749, 0.096943, 0.093413, 0.090129, 0.087067,
    0.084206, 0.081525, 0.079009, 0.076644, 0.074415, 0.072312, 0.070324, 0.068442, 0.066657, 0.064963, 0.063353, 0.061821, 0.060360, 0.058967, 0.057637,
    0.056365, 0.055148, 0.053982, 0.052865, 0.051792, 0.050762, 0.049773, 0.048821, 0.047904, 0.047022, 0.046171, 0.045351, 0.044559, 0.043794, 0.043055,
    0.042340, 0.041649, 0.040980, 0.040332, 0.039704, 0.039096, 0.038505, 0.037933, 0.037377, 0.036837, 0.036312, 0.035803, 0.035307, 0.034825, 0.034355,
    0.033899, 0.033454, 0.033021, 0.032598, 0.032187, 0.031785, 0.031394, 0.031012, 0.030639, 0.030276, 0.029920, 0.029573, 0.029234, 0.028902, 0.028578,
    0.028261, 0.027952, 0.027648, 0.027352, 0.027061, 0.026777, 0.026498, 0.026226, 0.025959, 0.025697, 0.025440, 0.025189, 0.024942, 0.024701, 0.024463,
    0.024231, 0.024003, 0.023779, 0.023559, 0.023343, 0.023131, 0.022923, 0.022719, 0.022518, 0.022321, 0.022127, 0.021936, 0.021749, 0.021565, 0.021384,
    0.021206, 0.021031, 0.020859, 0.020689, 0.020523, 0.020359, 0.020197, 0.020038, 0.019882,
];

/// `PRE_FUNDAMENTAL` at gain `g` (0-63.9), linear between.
#[inline]
fn pre_fundamental(g: f32) -> f32 {
    let x = g * 2.0;
    let i = x as usize;
    PRE_FUNDAMENTAL[i] + (x - i as f32) * (PRE_FUNDAMENTAL[i + 1] - PRE_FUNDAMENTAL[i])
}

/// The background noise generator's seed (xorshift32).
const NOISE_SEED: u32 = 0x2545_f491;

/// A rotor: a unit vector (its angle) and its speed in revolutions per second.
struct Rotor {
    c: f64,
    s: f64,
    speed: f64,
    /// A measured cabinet's horn speeding up: its speed's change per sample (while it waits, the speed it leaves).
    pull: f64,
    /// Samples left before a measured cabinet's horn starts to speed up.
    wait: usize,
}

impl Rotor {
    fn new() -> Rotor {
        Rotor { c: 1.0, s: 0.0, speed: 0.0, pull: 0.0, wait: 0 }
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

/// How often an enclosure's motors step their speed, in seconds.
const RAMP_STEP: f64 = 0.004;

/// An enclosure's filters and ramp clock. Its two horn lines share the horn line's memory.
#[derive(Default)]
struct EnclosureState {
    cross: LowCut,
    horn_cut: LowCut,
    drum_cut: LowCut,
    horn: [Biquad; 3],
    drum: [Biquad; 4],
    shelves: [Biquad; 2],
    clock: usize,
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
    /// A measured cabinet's dips (drum, drum, horn) and whether it has any.
    dip_bq: [Biquad; 3],
    dips: bool,
    /// The Studio tone's drum and horn gains against step 64, set with the tone's shelves.
    tone_gains: (f64, f64),
    tone_bq: [Biquad; 2],
    /// The active model and generation counters (so swapping to a new model rebuilds coefficients).
    model: Model,
    model_gen: u64,
    coeff_gen: u64,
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
    /// A measured cabinet's fixed drive before the band filters (Overdrive's), 2x, and the input's peak envelope.
    pre_drive: Drive,
    pre_env: f32,
    enclosure: EnclosureState,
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
            dip_bq: [Biquad::default(); 3],
            dips: false,
            tone_gains: (1.0, 1.0),
            tone_bq: [Biquad::default(); 2],
            model: Model::DEFAULT,
            model_gen: 0,
            coeff_gen: u64::MAX,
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
            pre_env: 0.0,
            enclosure: EnclosureState::default(),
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
        for b in self.drum_bq.iter_mut().chain(self.horn_bq.iter_mut()).chain(self.tone_bq.iter_mut()).chain(self.dip_bq.iter_mut()) {
            b.reset();
        }
        self.coeff_gen = u64::MAX;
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
        self.pre_env = 0.0;
        self.enclosure = EnclosureState::default();
    }
    /// Replaces the active voicing model. Filter coefficients rebuild on the next [`run`](Self::run).
    pub fn set_model(&mut self, model: Model) {
        self.model = model;
        self.model_gen = self.model_gen.wrapping_add(1);
        if self.model_gen == self.coeff_gen {
            self.model_gen = self.model_gen.wrapping_add(1);
        }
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
        if n > CROSSOVER_RUN && self.started && self.cur[CROSSOVER] != p[CROSSOVER] as f64 {
            for (l, r) in left[..n].chunks_mut(CROSSOVER_RUN).zip(right[..n].chunks_mut(CROSSOVER_RUN)) {
                self.run(p, memory, l, r);
            }
            return;
        }
        crate::block::zero_non_finite(&mut left[..n]);
        crate::block::zero_non_finite(&mut right[..n]);
        if left[..n].iter().chain(right[..n].iter()).all(|&x| x == 0.0) {
            self.silent = (self.silent + n).min(self.tail);
        } else {
            self.silent = 0;
        }
        let size = self.size;
        let (horn_line, rest) = memory.split_at_mut(size);
        let drum_line = &mut rest[..size];
        let model_copy = self.model;
        let model = &model_copy;
        let cabinet = model.cabinet.as_ref();
        let laws = cabinet.map_or(&Laws::NEUTRAL, |c| &c.laws);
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
        if self.model_gen != self.coeff_gen {
            self.coeff_gen = self.model_gen;
            self.coeff_crossover = -1.0;
            self.coeff_cabinet = -1.0;
        }
        if let Some(e) = &model.enclosure {
            return self.run_enclosure(e, p, &target, (horn_target, drum_target), horn_line, drum_line, &mut left[..n], &mut right[..n]);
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
                Some(c) => self.set_vcm_tone(self.cur[TONE], &c.laws),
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
        // A measured cabinet's horn speeds up as the reference's does (measured through a
        // render): a second-order rise whose natural frequency is the reciprocal of the Horn Accel time, lightly
        // damped, starting with the speed's change at the rate times the speed it leaves (none from Stop) and
        // stopped at the target. `horn_a` is that rate per sample.
        let horn_spring = cabinet.is_some() && horn_up;
        let horn_a = laws.horn_up_rate / ((p[HORN_ACCEL] as f64).max(1e-3) * self.rate);
        let horn_wait = cabinet.map_or(0, |c| (c.horn_up_delay_ms * 1e-3 * self.rate) as usize);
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
        let at_drive = |t: &[f64; 11], d: f32| {
            let x = (d as f64).clamp(0.0, 1.0) * 10.0;
            let i = (x as usize).min(9);
            t[i] + (x - i as f64) * (t[i + 1] - t[i])
        };
        let vcm_law = |d: f32| {
            let gain = |t: &[f64; 11]| math::powf(10.0, at_drive(t, d) / 20.0) as f32;
            (gain(&laws.drive_in_db), gain(&laws.drive_out_db))
        };
        // The even harmonics' share: none for a model without them, which leaves the preamp's path out.
        let has_even = laws.drive_even != [0.0; 11];
        let even = at_drive(&laws.drive_even, self.cur[DRIVE] as f32) as f32;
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
        let (pre, pre_power, pre_expand, pre_out) = match cabinet {
            Some(c) if c.pre_drive_power > 0.0 => (
                math::powf(10.0, c.pre_drive_db / 20.0) as f32,
                c.pre_drive_power as f32,
                c.pre_drive_expand as f32,
                math::powf(10.0, c.pre_drive_out_db / 20.0) as f32,
            ),
            _ => (0.0, 0.0, 0.0, 0.0),
        };
        let pre_release = math::exp(-1.0 / (PRE_RELEASE * self.rate)) as f32;
        // The background noise's peak (a uniform source: its rms times sqrt 3) and each band's share, or none.
        let (noise, noise_drum, noise_horn) = match cabinet {
            Some(c) if p[NOISE] > NOISE_OFF_DB && c.noise_horn_rms > 0.0 => {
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
        // Each band's fixed gain and AM scale: a measured cabinet's (times the Studio tone's gains against step 64),
        // or none.
        let gains = match cabinet {
            Some(c) => {
                let (drum_tone, horn_tone) = self.tone_gains;
                Gains {
                    horn: math::powf(10.0, c.horn_gain_db / 20.0) * horn_tone,
                    drum: math::powf(10.0, c.drum_gain_db / 20.0) * drum_tone,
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
                gliding = self.glide(&target, glide);
            }
            if horn_spring && self.horn.wait > 0 {
                // Waiting, `pull` holds the speed it leaves; when the wait ends it becomes the first change.
                self.horn.wait -= 1;
                if self.horn.wait == 0 {
                    self.horn.pull *= laws.horn_up_kick * horn_a;
                }
            } else if horn_spring {
                self.horn.pull += horn_a * (horn_a * (horn_target - self.horn.speed) - laws.horn_up_damping * self.horn.pull);
                self.horn.speed = (self.horn.speed + self.horn.pull).min(horn_target);
            } else {
                self.horn.speed = approach(self.horn.speed, horn_target, horn_aim, horn_k);
                self.horn.pull = self.horn.speed;
                self.horn.wait = horn_wait + 1;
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
                    let mono = if pre > 0.0 {
                        // The preamp's curve sees the input over its envelope and its fundamental is divided back out,
                        // so a tone keeps its level (times `pre_drive_out_db`, rising with the level to
                        // `pre_drive_expand`); its gain grows with the level (to `pre_drive_power`), so do the harmonics.
                        let x = mono as f32;
                        self.pre_env = x.abs().max(self.pre_env * pre_release);
                        let env = self.pre_env.max(1e-6);
                        let level = env * (1.0 / PRE_LEVEL);
                        let g = (pre * math::powff(level, pre_power)).min(63.9);
                        let out = pre_out * env * math::powff(level, pre_expand) / (g * pre_fundamental(g));
                        self.pre_drive.run(x, |z| soft(g * z / env, (1.0, 1.0)) * out) as f64
                    } else if has_even {
                        // (its constant part goes in the cabinet's high-pass)
                        let bend = |z: f32| z + even * z.abs() * math::sqrtf(math::sqrtf(z.abs()));
                        self.pre_drive.run(mono as f32, bend) as f64
                    } else {
                        mono
                    };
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
                    let (d, h) = if self.dips {
                        let d = self.dip_bq[0].run(0, d);
                        (self.dip_bq[1].run(0, d), self.dip_bq[2].run(0, h))
                    } else {
                        (d, h)
                    };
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

    /// Moves every gliding control up to `step` times its [`glide_span`] toward its target; true while one is still short of it.
    #[inline]
    fn glide(&mut self, target: &[f64; PARAMS], step: f64) -> bool {
        let mut gliding = false;
        for &k in GLIDING.iter() {
            let d = target[k] - self.cur[k];
            let step = step * glide_span(k);
            self.cur[k] += if d > step {
                step
            } else if d < -step {
                -step
            } else {
                d
            };
            gliding |= self.cur[k] != target[k];
        }
        gliding
    }

    /// A run of frames through a measured enclosure (`run` has read the targets and counted the silence).
    #[allow(clippy::too_many_arguments)]
    fn run_enclosure(
        &mut self,
        e: &Enclosure,
        p: &[f32; MAX_PARAMS],
        target: &[f64; PARAMS],
        (horn_target, drum_target): (f64, f64),
        horn_line: &mut [f32],
        drum_line: &mut [f32],
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let rate = self.rate;
        if (self.cur[CROSSOVER] - self.coeff_crossover).abs() > 1e-3 {
            self.set_enclosure(e, self.cur[CROSSOVER]);
            self.coeff_crossover = self.cur[CROSSOVER];
        }
        if (self.cur[TONE] - self.coeff_cabinet).abs() > 1e-3 {
            let tilt = e.tone_db * (2.0 * self.cur[TONE] - 1.0);
            for (b, s) in self.enclosure.shelves.iter_mut().zip(shelves((e.low_db - tilt) as f32, (e.high_db + tilt) as f32, rate)) {
                let [b0, b1, b2, a1, a2] = s;
                b.set(b0, b1, b2, 1.0, a1, a2);
            }
            self.coeff_cabinet = self.cur[TONE];
        }
        let every = (math::round(RAMP_STEP * rate) as usize).max(1);
        // A motor's speed change per step (Hz): from Slow to Fast in the Accel time, back in the Brake time.
        let ramp = |slow: usize, fast: usize, time: usize| (p[fast] as f64 - p[slow] as f64).abs().max(0.1) / (p[time] as f64).max(1e-3) * every as f64 / rate;
        let horn_ramp = (ramp(HORN_SLOW, HORN_FAST, HORN_ACCEL), ramp(HORN_SLOW, HORN_FAST, HORN_BRAKE));
        let drum_ramp = (ramp(DRUM_SLOW, DRUM_FAST, DRUM_ACCEL), ramp(DRUM_SLOW, DRUM_FAST, DRUM_BRAKE));
        let step = |speed: f64, target: f64, r: (f64, f64)| if speed < target { (speed + r.0).min(target) } else { (speed - r.1).max(target) };
        let samples = |ms: f64| ms * 1e-3 * rate;
        let (horn_mid, horn_sweep) = (samples(e.horn_delay_ms), samples(e.horn_sweep_ms));
        let (drum_mid, drum_sweep) = (samples(e.drum_delay_ms), samples(e.drum_sweep_ms));
        let (horn_back, drum_back) = (samples(e.horn_reflection.0), samples(e.drum_reflection.0));
        let horn_drive = (self.cur[DRIVE] * self.cur[DRIVE_HORN]) as f32;
        let drum_drive = (self.cur[DRIVE] * self.cur[DRIVE_ROTOR]) as f32;
        let drive_on = self.cur[DRIVE] > 0.0;
        let (horn_gain, drum_gain) = (1.0 + 4.0 * horn_drive, 1.0 + 4.0 * drum_drive);
        let (horn_norm, drum_norm) = (1.0 / (horn_gain * DRIVE_SLOPE), 1.0 / (drum_gain * DRIVE_SLOPE));
        let half = self.size / 2;
        let (line_a, line_b) = horn_line.split_at_mut(half);
        let line_b = &mut line_b[..half];
        self.write %= half;
        // The angles in half turns, -1 to 1: a triangle needs no sine. The rotors' vectors are set again at the end.
        let (mut horn, mut drum) = (self.horn.angle() / math::PI, self.drum.angle() / math::PI);
        // The farthest a tap reaches back.
        let far = (half - 2) as f64;
        let glide = 1.0 / (GLIDE * rate);
        let mut gliding = GLIDING.iter().any(|&k| self.cur[k] != target[k]);
        let crossed = |angle: f64| e.cross * (1.0 - spread_at(&e.spread, angle));
        let mut cross = crossed(self.cur[MIC_ANGLE]);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if gliding {
                gliding = self.glide(target, glide);
                cross = crossed(self.cur[MIC_ANGLE]);
            }
            self.enclosure.clock += 1;
            if self.enclosure.clock >= every {
                self.enclosure.clock = 0;
                self.horn.speed = step(self.horn.speed, horn_target, horn_ramp);
                self.drum.speed = step(self.drum.speed, drum_target, drum_ramp);
            }
            let s = &mut self.enclosure;
            let (dry_l, dry_r) = (*l as f64, *r as f64);
            let mut high = s.cross.run(0.5 * (dry_l + dry_r)) as f32;
            let mut low = s.cross.mean as f32;
            // Drive as the plain path's: each rotor's own, and nothing at 0.
            let driven = self.horn_drive.run(high, |z| shape(z, horn_drive, horn_gain, horn_norm));
            let delayed = self.drum_delay.run(low);
            if drive_on {
                (high, low) = (driven, shape(delayed, drum_drive, drum_gain, drum_norm));
            }
            for b in &mut s.horn {
                high = b.run(0, high);
            }
            for b in &mut s.drum {
                low = b.run(0, low);
            }
            let high = s.horn_cut.run(high as f64) * self.cur[HORN_LEVEL];
            let low = s.drum_cut.run(low as f64) * self.cur[DRUM_LEVEL];

            let (doppler, am) = (self.cur[DOPPLER], self.cur[AM]);
            // A tap's delay for a triangle `t` from 0 to 1: the sweep eases at both ends.
            let tap = |mid: f64, sweep: f64, t: f64| {
                let ease = t * t * (3.0 - 2.0 * t);
                (mid + sweep * doppler * (ease - 0.5)).clamp(1.0, far)
            };
            let pattern = |(mid, depth): (f64, f64), t: f64| (mid + depth * am * (t - 0.5)).max(0.0);
            let (a, b) = (wrapped(horn + 0.5).abs(), wrapped(horn + 0.5 + self.cur[MIC_ANGLE] / 180.0).abs());
            let (w, fixed) = (self.write, horn_back.clamp(1.0, far));
            // Both sides read before the lines take this sample.
            let (tap_a, tap_b) = (read(line_a, half, w, tap(horn_mid, horn_sweep, a)), read(line_b, half, w, tap(horn_mid, horn_sweep, b)));
            let mouth_a = (high + tap_a + e.horn_reflection.1 * read(line_a, half, w, fixed)) * pattern(e.horn_am, a);
            let mouth_b = (high + tap_b + e.horn_reflection.1 * read(line_b, half, w, fixed)) * pattern(e.horn_am, b);
            let tap_d = read(drum_line, half, w, tap(drum_mid, drum_sweep, wrapped(drum + 0.5).abs()));
            let drum_out = e.drum_gain * pattern(e.drum_am, drum.abs()) * tap_d + e.drum_reflection.1 * read(drum_line, half, w, drum_back.clamp(1.0, far));
            line_a[w] = (high + e.horn_feedback * tap_b) as f32;
            line_b[w] = (high + e.horn_feedback * tap_a) as f32;
            drum_line[w] = (low + e.drum_feedback * tap_d) as f32;
            self.write = if w + 1 == half { 0 } else { w + 1 };
            horn = wrapped(horn + 2.0 * self.horn.speed / rate);
            drum = wrapped(drum + 2.0 * self.drum.speed / rate);

            let (mix, out) = (self.cur[MIX], self.cur[OUTPUT]);
            for (ch, y, dry, near, other) in [(0, l, dry_l, mouth_a, mouth_b), (1, r, dry_r, mouth_b, mouth_a)] {
                let x = s.shelves[0].run(ch, ((2.0 - cross) * near + cross * other + drum_out) as f32);
                *y = (dry * (1.0 - mix) + s.shelves[1].run(ch, x) as f64 * mix * out) as f32;
            }
        }
        for (rotor, angle) in [(&mut self.horn, horn), (&mut self.drum, drum)] {
            rotor.c = math::cos(angle * math::PI);
            rotor.s = math::sin(angle * math::PI);
        }
    }

    /// An enclosure's filters, its crossover at `hz`.
    fn set_enclosure(&mut self, e: &Enclosure, hz: f64) {
        let (rate, top) = (self.rate, 0.45 * self.rate);
        let s = &mut self.enclosure;
        s.cross.g = LowCut::new(hz, rate).g;
        s.horn_cut.g = LowCut::new(e.horn_cut_hz, rate).g;
        s.drum_cut.g = LowCut::new(e.drum_cut_hz, rate).g;
        for (b, shape, (hz, q)) in
            s.horn.iter_mut().zip([Shape::LowPass, Shape::BandPass, Shape::HighPass]).zip([e.horn_lp, e.horn_bp, e.horn_hp]).map(|((b, s), f)| (b, s, f))
        {
            set_rbj(b, shape, hz.min(top), q, 0.0, rate);
        }
        let (peaks, lps) = s.drum.split_at_mut(2);
        for (b, (hz, q, db)) in peaks.iter_mut().zip(e.drum_peaks) {
            set_rbj(b, Shape::Peak, hz.min(top), q, db, rate);
        }
        for (b, (hz, q)) in lps.iter_mut().zip(e.drum_lps) {
            set_rbj(b, Shape::LowPass, hz.min(top), q, 0.0, rate);
        }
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
        for (b, &(f, q, db)) in self.dip_bq.iter_mut().zip(c.drum_dips.iter().chain([c.horn_dip].iter())) {
            set_rbj(b, Shape::Peak, f.clamp(20.0, top), q, db, self.rate);
        }
        self.dips = c.drum_dips.iter().chain([c.horn_dip].iter()).any(|d| d.2 != 0.0);
        set_rbj(&mut self.noise_bq, Shape::LowPass, c.noise_lp_hz.min(top), c.noise_lp_q, 0.0, self.rate);
    }

    /// The VCM tone's shelves (the Studio tone's gains are in `run`); the cabinet's fixed high-pass as
    /// `set_cabinet` builds it.
    fn set_vcm_tone(&mut self, tone: f64, laws: &Laws) {
        let (now, mid) = (table_tone(laws, tone), table_tone(laws, 64.0 / 127.0));
        self.tone_gains = (now.0 / mid.0, now.1 / mid.1);
        // Each shelf's step over 64.
        let (high, low) = (laws.tone_high_db * now.2, -laws.tone_low_db * now.3);
        first_order_shelf_at(&mut self.tone_bq[0], laws.tone_high_hz, high, true, self.rate);
        first_order_shelf_at(&mut self.tone_bq[1], laws.tone_low_hz, low, false, self.rate);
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
    BandPass,
    Peak,
}

/// A second-order low-pass, high-pass, band-pass (0 dB at its middle) or peak (the RBJ cookbook's) at `rate`.
fn set_rbj(b: &mut Biquad, shape: Shape, hz: f64, q: f64, db: f64, rate: f64) {
    let w0 = 2.0 * math::PI * hz / rate;
    let (cw, sw) = (math::cos(w0), math::sin(w0));
    let al = sw / (2.0 * q);
    match shape {
        Shape::LowPass => b.set(0.5 * (1.0 - cw), 1.0 - cw, 0.5 * (1.0 - cw), 1.0 + al, -2.0 * cw, 1.0 - al),
        Shape::HighPass => b.set(0.5 * (1.0 + cw), -(1.0 + cw), 0.5 * (1.0 + cw), 1.0 + al, -2.0 * cw, 1.0 - al),
        Shape::BandPass => b.set(al, 0.0, -al, 1.0 + al, -2.0 * cw, 1.0 - al),
        Shape::Peak => {
            let a = math::powf(10.0, db / 40.0);
            b.set(1.0 + al * a, -2.0 * cw, 1.0 - al * a, 1.0 + al / a, -2.0 * cw, 1.0 - al / a)
        }
    }
}

/// How far along `angles` (rising, from 0) the angle `x` is, 0 to 1.
fn spread_at(angles: &[f64; 11], x: f64) -> f64 {
    let i = angles[1..10].iter().take_while(|&&a| a <= x).count();
    ((i as f64 + (x - angles[i]) / (angles[i + 1] - angles[i])) * 0.1).clamp(0.0, 1.0)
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
