// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's Downward Compressor and Upward Compressor types (parameter sets 4 and 5): one kernel, with a
//! neutral and a measured tuning of each.
//!
//! A stereo-linked detector follows the level in decibels, after an optional side-chain EQ only it hears. The downward
//! types reduce what is over the threshold, the upward types raise what is under it, up to a limit. The measured ones'
//! laws come from sample-exact gains between the dry and the processed output, and hold to about 0.01 dB; the
//! comments say what each constant is.
use crate::eq::{self, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::sections::{bilinear, scaled, taken, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter sets 4 and 5.
pub mod params {
    pub const THRESHOLD: usize = 0;
    pub const KNEE: usize = 1;
    pub const ATTACK: usize = 2;
    pub const RELEASE: usize = 3;
    pub const RATIO: usize = 4;
    pub const SIDE_EQ: usize = 5;
    pub const SIDE_Q: usize = 6;
    pub const SIDE_FREQUENCY: usize = 7;
    pub const SIDE_GAIN: usize = 8;
    pub const MIX: usize = 9;
    pub const OUTPUT: usize = 10;
    pub const MAKEUP: usize = 11;
    pub const HIGH_PASS: usize = 12;
    pub const CLIPPER: usize = 13;
    pub const CLIPPER_SOURCE: usize = 14;
    /// The most the upward types raise; the downward types have none.
    pub const LIMIT: usize = 15;
    pub const COUNT: usize = 16;
}

/// The level the measured effects work at, as `dynamics.rs`'s `CompressorA`.
pub(crate) const INSERTION_LEVEL: f64 = 0.402_053_5;
/// The measured detectors' floor, where they also start.
pub(crate) const FLOOR_DB: f64 = -70.0;
/// Gains and corners ramp over this long.
pub(crate) const RAMP_SECONDS: f64 = 0.005;

pub(crate) fn ramp_samples(rate: f64) -> i32 {
    (math::lround(RAMP_SECONDS * rate) as i32).max(1)
}

pub(crate) fn gain_of(db: f64) -> f64 {
    math::powf(10.0, db / 20.0)
}

pub(crate) fn level_db(x: f64) -> f64 {
    if x > 1e-9 {
        20.0 * math::log10(x)
    } else {
        -180.0
    }
}

/// The input high-pass of the measured effects, 4.3 Hz: this much under 1 at 44.1 kHz.
pub(crate) const INPUT_K: f64 = 20.0 / 32768.0;

/// A one-pole high-pass whose gain at the top is its pole, as the measured effects have them.
#[derive(Clone, Copy, Default)]
pub(crate) struct Blocker {
    x1: f64,
    y1: f64,
}
impl Blocker {
    /// The pole at `rate` for `k` under 1 at 44.1 kHz.
    pub(crate) fn pole(k: f64, rate: f64) -> f64 {
        math::powf(1.0 - k, DESIGN_RATE / rate)
    }
    #[inline]
    pub(crate) fn run(&mut self, x: f64, pole: f64) -> f64 {
        let y = pole * (x - self.x1 + self.y1);
        self.x1 = x;
        self.y1 = if y.abs() < 1e-20 { 0.0 } else { y };
        self.y1
    }
}

/// A detector that moves in decibels: fast far below the input's peaks and slowly near them, and down at no more than
/// a constant rate.
#[derive(Clone, Copy)]
pub(crate) struct Follower {
    pub(crate) db: f64,
}
/// A [`Follower`]'s steps per sample.
#[derive(Clone, Copy, Default)]
pub(crate) struct Steps {
    rise: f64,
    square: f64,
    fall: f64,
}
impl Steps {
    pub(crate) fn new(attack_ms: f64, release_ms: f64, rate: f64) -> Steps {
        let (attack, release, step) = (attack_ms.max(0.01) * 44.1, release_ms.max(1.0) * 44.1, DESIGN_RATE / rate);
        Steps { rise: (0.067 * math::sqrt(attack) - 0.0085) / attack * step, square: 0.3125 / attack * step, fall: 8.0 / release * step }
    }
}
impl Follower {
    pub(crate) const NEW: Follower = Follower { db: FLOOR_DB };
    pub(crate) fn at_rest(&self) -> bool {
        self.db < FLOOR_DB + 0.1
    }
    #[inline]
    pub(crate) fn next(&mut self, x: f64, s: &Steps) -> f64 {
        let d = level_db(x).max(FLOOR_DB) - self.db;
        self.db += if d > 0.0 {
            (d * (s.rise + d * s.square)).min(d)
        } else if d < -12.0 {
            (-s.fall).max(d)
        } else {
            // Near the peaks the fall follows the distance, up to its constant rate.
            (d * s.rise * (1.0 + 0.0415 * d)).max(-s.fall).max(d)
        };
        self.db
    }
}

/// Decibels over a threshold through a quadratic knee `width` wide.
#[inline]
pub(crate) fn over_knee(over: f64, width: f64) -> f64 {
    let half = 0.5 * width;
    if over >= half {
        over
    } else if over > -half {
        (over + half) * (over + half) / (2.0 * width)
    } else {
        0.0
    }
}

/// A bell of `db` at `hz`: its bandwidth between the points at half the gain in decibels is `q`'s.
pub(crate) fn bell(hz: f64, q: f64, db: f64, rate: f64) -> Section {
    let w = 2.0 * PI * hz.min(0.45 * rate) / rate;
    let (a, alpha, c) = (math::powf(10.0, db / 40.0), math::sin(w) / (2.0 * eq::peaking_q_at(rate, hz.min(0.45 * rate), q)), math::cos(w));
    taken(|b| b.set(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a))
}

/// What a peak that tells of ringing falls by in a block: 60 dB in half a second.
pub(crate) fn ringing_fall(rate: f64) -> f64 {
    math::exp(-13.8 * BLOCK as f64 / rate)
}

/// A shelf of `db` and quality `q` that has half its gain at `hz`.
pub(crate) fn shelf(hz: f64, q: f64, db: f64, high: bool, rate: f64) -> Section {
    let a = math::powf(10.0, db / 40.0);
    let w = math::tan(PI * hz.min(0.45 * rate) / rate);
    let (mid, square) = (math::sqrt(a) / (q * w), 1.0 / (w * w));
    let (near, far) = ([a, mid, square], [1.0, mid, a * square]);
    scaled(if high { bilinear(far, near) } else { bilinear(near, far) }, a)
}

/// Where the measured shelves have half their gain: a quarter of it further `up` or down from the corner `hz`.
pub(crate) fn half_gain_hz(hz: f64, db: f64, up: bool) -> f64 {
    let along = math::powf(10.0, if up { db.abs() } else { -db.abs() } / 80.0);
    math::atan(math::tan(PI * hz.min(0.45 * DESIGN_RATE) / DESIGN_RATE) * along) * DESIGN_RATE / PI
}

/// A section in the measured effects' 16-bit words, with `shift` integer bits.
pub(crate) fn in_words(s: Section, shift: i32) -> Section {
    taken(|b| {
        [b.b0, b.b1, b.b2, b.a1, b.a2] = s;
        eq::round_to_steps(b, shift, true);
    })
}

/// The knee's width in decibels for each step of Knee.
const KNEE_DB: f64 = 6.5;
/// A Ratio from here up is a limiter's.
const INFINITE_RATIO: f64 = 500.0;
/// The clipper's ceiling falls this much for each step, from full scale at the insertion level.
const CLIP_DB: f64 = 0.3139;
/// The measured clipper raises its output by this much (decibels), at these steps.
const CLIP_AT: [f64; 21] = [0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 85.0, 90.0, 95.0, 100.0];
const CLIP_GAIN_DB: [f64; 21] =
    [0.0, -0.021, -0.036, -0.006, -0.026, 0.058, 0.21, 0.489, 0.876, 1.374, 1.973, 2.676, 3.491, 4.413, 5.447, 6.584, 7.834, 9.187, 10.65, 12.216, 13.876];
/// The measured high-pass after the compressor: how far under 1 its pole is at 44.1 kHz (over 32768), at these printed
/// corners. Only the highest is where it is printed; the others lie lower.
const POST_AT: [f64; 20] = [1.04, 1.41, 2.00, 2.82, 3.24, 3.59, 4.73, 6.03, 7.94, 10.47, 13.34, 16.98, 22.39, 28.51, 36.31, 44.67, 54.95, 63.10, 72.44, 80.35];
const POST_K: [f64; 20] =
    [4.72, 5.19, 5.81, 6.63, 7.04, 7.39, 8.53, 9.88, 12.02, 15.13, 19.11, 24.95, 35.38, 50.09, 74.03, 107.21, 161.19, 215.81, 294.00, 375.12];

fn table(at: &[f64], v: &[f64], x: f64) -> f64 {
    let i = at.iter().position(|&a| x <= a).unwrap_or(at.len() - 1).max(1);
    let f = ((x - at[i - 1]) / (at[i] - at[i - 1])).clamp(0.0, 1.0);
    v[i - 1] + f * (v[i] - v[i - 1])
}

/// The one kernel of both types: [`OscairnDownward`], [`YamahaUniCompDown`], [`OscairnUpward`], [`YamahaUniCompUp`].
pub struct LevelCompressor<const UPWARD: bool, const MEASURED: bool> {
    rate: f64,
    input_pole: f64,
    input: [Blocker; 2],
    side: Cascade<1>,
    follower: Follower,
    steps: Steps,
    /// The neutral detector's level, linear.
    envelope: f64,
    threshold: Ramp,
    slope: Ramp,
    knee: Ramp,
    limit: Ramp,
    makeup: Ramp,
    output: Ramp,
    dry: Ramp,
    post: [Blocker; 2],
    post_pole: Ramp,
    post_on: Ramp,
    ceiling: Ramp,
    clip_gain: Ramp,
    clip_on: Ramp,
    /// 1 when the clipper hears the wet part alone.
    clip_wet: Ramp,
    last: [f32; params::COUNT],
}
/// The neutral downward compressor.
pub type OscairnDownward = LevelCompressor<false, false>;
/// The measured model of the instrument's universal compressor, reducing.
pub type YamahaUniCompDown = LevelCompressor<false, true>;
/// The neutral upward compressor.
pub type OscairnUpward = LevelCompressor<true, false>;
/// The measured model of the instrument's universal compressor, raising.
pub type YamahaUniCompUp = LevelCompressor<true, true>;

/// The gains the measured effects set in steps of 1/128.
fn stepped(db: f64) -> f64 {
    math::floor(gain_of(db) * 128.0 + 1e-6) / 128.0
}

impl<const UPWARD: bool, const MEASURED: bool> LevelCompressor<UPWARD, MEASURED> {
    /// What full scale is to the detector and the clipper.
    const LEVEL: f64 = if MEASURED { INSERTION_LEVEL } else { 1.0 };

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == p[..params::COUNT] {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let v = |i: usize| p[i] as f64;
        let n = ramp_samples(self.rate);
        let gain = if MEASURED { stepped } else { gain_of };
        self.threshold.to(v(params::THRESHOLD), n, now);
        let ratio = v(params::RATIO).max(1.0);
        self.slope.to(if ratio >= INFINITE_RATIO { 1.0 } else { 1.0 - 1.0 / ratio }, n, now);
        self.knee.to(KNEE_DB * v(params::KNEE).max(0.0), n, now);
        self.limit.to(v(params::LIMIT).max(0.0), n, now);
        self.makeup.to(gain(v(params::MAKEUP)), n, now);
        self.output.to(gain(v(params::OUTPUT)), n, now);
        self.dry.to(((63.0 - v(params::MIX)) / 126.0).clamp(0.0, 1.0), n, now);
        self.steps = if MEASURED {
            Steps::new(v(params::ATTACK), v(params::RELEASE), self.rate)
        } else {
            let k = |ms: f64| 1.0 - math::exp(-1000.0 / (ms.max(0.01) * self.rate));
            Steps { rise: k(v(params::ATTACK)), square: 0.0, fall: k(v(params::RELEASE)) }
        };
        let side =
            if v(params::SIDE_EQ) >= 0.5 { bell(v(params::SIDE_FREQUENCY), v(params::SIDE_Q).max(0.05), v(params::SIDE_GAIN), self.rate) } else { UNITY };
        self.side.set([side], false, now);
        let hz = v(params::HIGH_PASS);
        self.post_on.to((hz > 0.0) as u8 as f64, n, now);
        let hz = hz.max(1.0);
        let k = if MEASURED { table(&POST_AT, &POST_K, hz) / 32768.0 } else { 1.0 - math::exp(-2.0 * PI * hz / DESIGN_RATE) };
        self.post_pole.to(Blocker::pole(k, self.rate), n, now);
        let clip = v(params::CLIPPER).clamp(0.0, 100.0);
        self.clip_on.to((clip > 0.0) as u8 as f64, n, now);
        self.ceiling.to(gain_of(-CLIP_DB * clip) / Self::LEVEL, n, now);
        self.clip_gain.to(gain_of(if MEASURED { table(&CLIP_AT, &CLIP_GAIN_DB, clip) } else { 0.5 * CLIP_DB * clip }), n, now);
        self.clip_wet.to((v(params::CLIPPER_SOURCE) >= 0.5) as u8 as f64, n, now);
    }

    /// The level in decibels the gain follows.
    #[inline]
    fn level(&mut self, x: f64) -> f64 {
        if MEASURED {
            return self.follower.next(x * INSERTION_LEVEL, &self.steps);
        }
        let k = if x > self.envelope { self.steps.rise } else { self.steps.fall };
        self.envelope += k * (x - self.envelope);
        level_db(self.envelope)
    }
}

/// The measured clipper is hard; the neutral one bends into its ceiling.
#[inline]
fn clipped<const MEASURED: bool>(x: f64, ceiling: f64) -> f64 {
    if MEASURED {
        x.clamp(-ceiling, ceiling)
    } else {
        let u = (x / ceiling).clamp(-1.5, 1.5);
        ceiling * (u - 4.0 / 27.0 * u * u * u)
    }
}

impl<const UPWARD: bool, const MEASURED: bool> Kernel for LevelCompressor<UPWARD, MEASURED> {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        LevelCompressor {
            rate,
            input_pole: Blocker::pole(INPUT_K, rate),
            input: Default::default(),
            side: Cascade::new(rate),
            follower: Follower::NEW,
            steps: Steps::default(),
            envelope: 0.0,
            threshold: Ramp::default(),
            slope: Ramp::default(),
            knee: Ramp::default(),
            limit: Ramp::default(),
            makeup: Ramp::default(),
            output: Ramp::default(),
            dry: Ramp::default(),
            post: Default::default(),
            post_pole: Ramp::default(),
            post_on: Ramp::default(),
            ceiling: Ramp::default(),
            clip_gain: Ramp::default(),
            clip_on: Ramp::default(),
            clip_wet: Ramp::default(),
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        for i in 0..BLOCK {
            let x = [left[i] as f64, right[i] as f64];
            let h = if MEASURED { [self.input[0].run(x[0], self.input_pole), self.input[1].run(x[1], self.input_pole)] } else { x };
            self.side.step();
            let heard = self.side.run(0, h[0]).abs().max(self.side.run(1, h[1]).abs());
            let over = self.level(heard) - self.threshold.next();
            let (slope, knee, limit) = (self.slope.next(), self.knee.next(), self.limit.next());
            let change = if UPWARD { (slope * over_knee(-over, knee)).min(limit) } else { -slope * over_knee(over, knee) };
            let gain = self.makeup.next() * if change == 0.0 { 1.0 } else { gain_of(change) };
            let (dry, output) = (self.dry.next(), self.output.next());
            let (pole, post_on) = (self.post_pole.next(), self.post_on.next());
            let (ceiling, clip_gain, clip_on, clip_wet) = (self.ceiling.next(), self.clip_gain.next(), self.clip_on.next(), self.clip_wet.next());
            let clip = |x: f64| x + clip_on * (clip_gain * clipped::<MEASURED>(x, ceiling) - x);
            let mut y = |ch: usize| {
                let v = gain * h[ch];
                let passed = self.post[ch].run(v, pole);
                let v = v + post_on * (passed - v);
                let wet = v + clip_wet * (clip(v) - v);
                let sum = dry * x[ch] + (1.0 - dry) * wet;
                (output * (clip(sum) + clip_wet * (sum - clip(sum)))) as f32
            };
            left[i] = y(0);
            right[i] = y(1);
        }
    }

    fn at_rest(&self) -> bool {
        if MEASURED {
            self.follower.at_rest()
        } else {
            self.envelope < 1e-7
        }
    }
}

/// What the tests of the compressors here and in `parallel.rs`, `mid_side.rs` and `channel_strip.rs` share.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub(crate) const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

    /// The gain in decibels of the second half of `seconds` of a sine through a fresh kernel on both channels (`side`
    /// turns the right one over), and the largest step between two output samples.
    pub(crate) fn sine<K: Kernel>(rate: f64, hz: f64, level: f64, seconds: f64, side: bool, p: impl Fn(usize) -> [f32; MAX_PARAMS]) -> (f64, f64) {
        let mut k = K::new(rate);
        let mut memory = vec![0.0; K::memory(rate)];
        k.initialize(&p(0), &mut memory);
        let blocks = (seconds * rate) as usize / BLOCK;
        let (mut sum, mut input, mut step, mut last) = (0.0, 0.0, 0.0f64, 0.0);
        for b in 0..blocks {
            let x: [f32; BLOCK] = core::array::from_fn(|i| (level * math::sin(2.0 * PI * hz * (b * BLOCK + i) as f64 / rate)) as f32);
            let (mut l, mut r) = (x, x.map(|v| if side { -v } else { v }));
            k.process(&p(b), 120.0, &mut memory, &mut l, &mut r);
            for i in 0..BLOCK {
                assert!(l[i].is_finite() && r[i].is_finite());
                if b >= blocks / 2 {
                    sum += (l[i] as f64).powi(2);
                    input += (x[i] as f64).powi(2);
                    step = step.max((l[i] as f64 - last).abs());
                }
                last = l[i] as f64;
            }
        }
        (10.0 * math::log10(sum / input + 1e-30), step)
    }

    pub(crate) fn gain<K: Kernel>(rate: f64, level: f64, p: [f32; MAX_PARAMS]) -> f64 {
        sine::<K>(rate, 1000.0, level, 2.0, false, |_| p).0
    }

    /// Loud input at each of `settings`, then silence: everything finite, and at rest within `seconds`.
    pub(crate) fn settles<K: Kernel>(settings: &[[f32; MAX_PARAMS]], seconds: f64) {
        for rate in RATES {
            for p in settings {
                let mut k = K::new(rate);
                let mut memory = vec![0.0; K::memory(rate)];
                k.initialize(p, &mut memory);
                for b in 0..(rate * 0.2) as usize / BLOCK {
                    let mut l: [f32; BLOCK] = core::array::from_fn(|i| 4.0 * math::sin((b * BLOCK + i) as f64 * 0.1) as f32);
                    let mut r = l.map(|v| -0.5 * v);
                    k.process(p, 120.0, &mut memory, &mut l, &mut r);
                    assert!(l.iter().chain(&r).all(|v| v.is_finite()));
                }
                let mut loudest = 0.0f32;
                for _ in 0..(rate * seconds) as usize / BLOCK {
                    let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
                    k.process(p, 120.0, &mut memory, &mut l, &mut r);
                    loudest = l.iter().chain(&r).fold(0.0, |a, v| a.max(v.abs()));
                }
                assert!(k.at_rest() && loudest < 1e-4, "{rate}: {loudest}");
            }
        }
    }

    /// The largest step of a quiet 100 Hz sine while parameter `index` jumps between two values.
    pub(crate) fn steps<K: Kernel>(p: [f32; MAX_PARAMS], index: usize, a: f32, b: f32) -> f64 {
        sine::<K>(48000.0, 100.0, 0.05, 1.0, false, |block| {
            let mut p = p;
            p[index] = if block / 100 % 2 == 0 { a } else { b };
            p
        })
        .1
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn parameters(threshold: f32, ratio: f32) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[..params::COUNT].copy_from_slice(&[threshold, 0.0, 1.0, 100.0, ratio, 0.0, 0.6, 1000.0, 0.0, 63.0, 0.0, 0.0, 0.0, 0.0, 0.0, 12.0]);
        p
    }

    fn with(mut p: [f32; MAX_PARAMS], set: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
        for &(i, v) in set {
            p[i] = v;
        }
        p
    }

    fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() <= by, "{a} is not {b}");
    }

    #[test]
    fn downward_reduces_what_is_over_the_threshold() {
        for rate in RATES {
            let p = parameters(-40.0, 4.0);
            for g in [gain::<OscairnDownward>(rate, 0.005, p), gain::<YamahaUniCompDown>(rate, 0.01, p)] {
                near(g, 0.0, 0.02);
            }
            // 20 dB over at ratio 4: 15 dB less, where the measured model hears everything 7.9 dB lower.
            near(gain::<OscairnDownward>(rate, 0.1, p), -15.0, 0.7);
            near(gain::<YamahaUniCompDown>(rate, 0.1 / INSERTION_LEVEL, p), -15.0, 0.6);
            // A limiter takes all of it, and half of it is left at half the wet part.
            near(gain::<YamahaUniCompDown>(rate, 0.1 / INSERTION_LEVEL, with(p, &[(params::RATIO, 500.0)])), -20.0, 0.8);
            near(gain::<YamahaUniCompDown>(rate, 0.1 / INSERTION_LEVEL, with(p, &[(params::RATIO, 500.0), (params::MIX, 0.0)])), -5.2, 0.4);
        }
    }

    #[test]
    fn upward_raises_what_is_under_the_threshold_to_its_limit() {
        for rate in RATES {
            let p = parameters(-20.0, 2.0);
            near(gain::<OscairnUpward>(rate, 0.5, p), 0.0, 0.1);
            near(gain::<YamahaUniCompUp>(rate, 0.5, p), 0.0, 0.1);
            // 10 dB under at ratio 2: 5 dB more.
            near(gain::<OscairnUpward>(rate, gain_of(-30.0), p), 5.0, 0.7);
            near(gain::<YamahaUniCompUp>(rate, gain_of(-30.0) / INSERTION_LEVEL, p), 5.0, 0.6);
            for limit in [0.0, 6.0] {
                let p = with(p, &[(params::LIMIT, limit)]);
                near(gain::<OscairnUpward>(rate, 0.001, p), limit as f64, 0.02);
                near(gain::<YamahaUniCompUp>(rate, 0.001, p), limit as f64, 0.02);
            }
        }
    }

    #[test]
    fn the_side_chain_eq_moves_the_detector_alone() {
        let p = with(parameters(-40.0, 4.0), &[(params::SIDE_GAIN, 12.0)]);
        let on = with(p, &[(params::SIDE_EQ, 1.0)]);
        for rate in RATES {
            // The bell at the sine's own frequency: 12 dB more at ratio 4 is 9 dB less.
            near(gain::<YamahaUniCompDown>(rate, 0.1, on) - gain::<YamahaUniCompDown>(rate, 0.1, p), -9.0, 0.2);
            near(gain::<YamahaUniCompDown>(rate, 0.001, on), 0.0, 0.02);
        }
    }

    #[test]
    fn the_clipper_holds_the_output_down() {
        for clip in [30.0, 60.0, 100.0] {
            let p = with(parameters(0.0, 1.0), &[(params::CLIPPER, clip)]);
            // A sine clipped nearly square at the ceiling: its level is the ceiling's.
            let ceiling = -CLIP_DB * clip as f64 + table(&CLIP_AT, &CLIP_GAIN_DB, clip as f64) - level_db(INSERTION_LEVEL);
            near(gain::<YamahaUniCompDown>(44100.0, 100.0, p) + 40.0 - 3.01, ceiling, 0.1);
        }
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        let p = parameters(-60.0, 500.0);
        let all = [
            p,
            with(
                p,
                &[(params::KNEE, 8.0), (params::ATTACK, 0.01), (params::RELEASE, 6.25), (params::MAKEUP, 40.0), (params::OUTPUT, 40.0), (params::MIX, -63.0)],
            ),
            with(p, &[(params::SIDE_EQ, 1.0), (params::SIDE_Q, 10.0), (params::SIDE_FREQUENCY, 17780.0), (params::SIDE_GAIN, 30.0), (params::HIGH_PASS, 80.0)]),
            with(p, &[(params::RELEASE, 999.0), (params::ATTACK, 80.0), (params::CLIPPER, 100.0), (params::CLIPPER_SOURCE, 1.0), (params::HIGH_PASS, 20.0)]),
        ];
        settles::<OscairnDownward>(&all, 20.0);
        settles::<YamahaUniCompDown>(&all, 20.0);
        settles::<OscairnUpward>(&all, 20.0);
        settles::<YamahaUniCompUp>(&all, 20.0);
    }

    #[test]
    fn parameters_move_without_clicks() {
        // The sine itself moves 0.00066 a sample.
        let p = parameters(-40.0, 4.0);
        for (index, a, b) in [
            (params::MAKEUP, -20.0, 0.0),
            (params::THRESHOLD, -60.0, 0.0),
            (params::RATIO, 1.0, 500.0),
            (params::MIX, -63.0, 63.0),
            (params::CLIPPER, 0.0, 40.0),
            (params::HIGH_PASS, 0.0, 80.0),
        ] {
            let s = [
                steps::<OscairnDownward>(p, index, a, b),
                steps::<YamahaUniCompDown>(p, index, a, b),
                steps::<OscairnUpward>(p, index, a, b),
                steps::<YamahaUniCompUp>(p, index, a, b),
            ];
            assert!(s.iter().all(|&s| s < 0.006), "parameter {index}: {s:?}");
        }
    }
}
