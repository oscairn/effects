// SPDX-License-Identifier: AGPL-3.0-or-later
//! Three choruses of the bucket-brigade kind, each a short delay swept by a triangle and heard beside the dry sound:
//! the synth chorus (one line fed with both sides, a tap per side), the pedal chorus (a line per side, the taps in
//! opposite phase and leaning on the level) and the dimension chorus (the same pair of lines, each side also hearing
//! the other's turned over). Every kernel is shared by a neutral `Oscairn` voice and a Roland one.
//!
//! The Roland voices' laws are in `data/measurements/bbd-chorus/README.md`.
use crate::eq::highpass1;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::sections::{bilinear, second_order, taken, Cascade, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod synth_params {
    pub const MODE: usize = 0;
    pub const NOISE: usize = 1;
    pub const BALANCE: usize = 2;
    pub const LEVEL: usize = 3;
    pub const COUNT: usize = 4;
}
pub mod pedal_params {
    pub const INTENSITY: usize = 0;
    pub const LOW: usize = 1;
    pub const HIGH: usize = 2;
    pub const LEVEL: usize = 3;
    pub const COUNT: usize = 4;
}
pub mod dimension_params {
    pub const MODE: usize = 0;
    pub const LOW: usize = 1;
    pub const HIGH: usize = 2;
    pub const EFFECT: usize = 3;
    pub const LEVEL: usize = 4;
    pub const COUNT: usize = 5;
}

/// The longest a tap reaches back (s), past every voice's delay and depth.
const MAX_DELAY: f64 = 0.02;
/// How fast a changed control gets to its new value (s).
const GLIDE: f64 = 0.02;
/// The tone shelves' corners (Hz).
const LOW_HZ: f64 = 400.0;
const HIGH_HZ: f64 = 2000.0;

fn line(rate: f64) -> usize {
    math::ceil(MAX_DELAY * rate) as usize + 4
}
fn glide(rate: f64) -> i32 {
    (math::lround(GLIDE * rate) as i32).max(1)
}
/// A level control's gain: 0 to 1, a little over -7.5 dB in the middle.
fn level(p: f32) -> f64 {
    math::powf(2.0, value(p, 0.0, 127.0, 127.0) / 127.0) - 1.0
}
pub(crate) fn shelves(low: f32, high: f32, rate: f64) -> [Section; 2] {
    // The set frequency is the zero's corner when boosting and the pole's when cutting; in `(1 - 1/z) / (1 + 1/z)`.
    let gain = |db| math::powf(10.0, value(db, -15.0, 15.0, 0.0) / 20.0);
    let (low, high) = (gain(low), gain(high));
    let (l, h) = (math::tan(PI * LOW_HZ / rate), math::tan(PI * HIGH_HZ / rate));
    let top = h * high.max(1.0);
    [bilinear([l * low.min(1.0), 1.0, 0.0], [l / low.max(1.0), 1.0, 0.0]), bilinear([top, high, 0.0], [top, 1.0, 0.0])]
}

/// A phase from -1 to 1; its magnitude is the triangle.
pub(crate) fn wrapped(x: f64) -> f64 {
    x - 2.0 * math::floor((x + 1.0) * 0.5)
}

/// A first-order high-pass: what is left of the sound without its running mean.
#[derive(Clone, Copy, Default)]
pub(crate) struct LowCut {
    pub(crate) g: f64,
    pub(crate) mean: f64,
}
impl LowCut {
    pub(crate) fn new(hz: f64, rate: f64) -> Self {
        let t = math::tan(PI * hz / rate);
        LowCut { g: 2.0 * t / (1.0 + t), mean: 0.0 }
    }
    #[inline]
    pub(crate) fn run(&mut self, x: f64) -> f64 {
        let y = x - self.mean;
        self.mean += self.g * y;
        y
    }
}

/// White noise, even between -1 and 1.
fn noise(seed: &mut u32) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as i32 as f64 / 2_147_483_648.0
}
const SEEDS: [u32; 2] = [0x2545_f491, 0x9e37_79b9];

/// A switch position of the synth chorus: the sweep's rate (Hz), depth and shortest delay (s), and how far the right
/// tap runs ahead of the left (half turns).
#[derive(Clone, Copy)]
pub struct SynthMode(f64, f64, f64, f64);

pub trait SynthVoice {
    const MODES: [SynthMode; 5];
    /// The two low-passes in front of the line and their Q.
    const INPUT: (f64, f64);
    /// The low-pass behind it (Hz, Q).
    const OUTPUT: (f64, f64);
    /// The sweep runs this much (Hz) faster on one half of the triangle and slower on the other.
    const LEAN: f64;
}

pub struct Oscairn;
pub struct Roland;

impl SynthVoice for Oscairn {
    const MODES: [SynthMode; 5] = [
        SynthMode(0.5, 0.0035, 0.002, 1.0),
        SynthMode(0.9, 0.0035, 0.002, 1.0),
        SynthMode(8.0, 0.0003, 0.0035, 0.5),
        SynthMode(0.7, 0.005, 0.002, 0.5),
        SynthMode(1.2, 0.005, 0.002, 0.5),
    ];
    const INPUT: (f64, f64) = (14000.0, core::f64::consts::FRAC_1_SQRT_2);
    const OUTPUT: (f64, f64) = (9000.0, core::f64::consts::FRAC_1_SQRT_2);
    const LEAN: f64 = 0.0;
}
impl SynthVoice for Roland {
    const MODES: [SynthMode; 5] = [
        SynthMode(0.48, 0.004, 0.0015, 1.0),
        SynthMode(0.82, 0.004, 0.0015, 1.0),
        SynthMode(9.2, 0.0003, 0.0033, 0.0),
        SynthMode(0.72, 0.0045, 0.0011, 1.0),
        SynthMode(1.1, 0.0045, 0.0011, 1.0),
    ];
    const INPUT: (f64, f64) = (10000.0, 1.0);
    const OUTPUT: (f64, f64) = (3855.21, 0.65);
    const LEAN: f64 = 0.024;
}

/// The low-pass behind the synth chorus's line, on the mean of two samples. It passes more than 1 at DC.
#[derive(Clone, Copy, Default)]
struct StateLowPass {
    last: f64,
    band: f64,
    low: f64,
}
impl StateLowPass {
    #[inline]
    fn run(&mut self, f: f64, q: f64, x: f64) -> f64 {
        let mean = 0.5 * (x + self.last);
        self.last = x;
        self.band += f * ((mean - self.band) * q - self.low);
        self.low += f * self.band;
        self.low
    }
}

pub struct SynthChorus<V: SynthVoice> {
    rate: f64,
    write: usize,
    last: [f32; synth_params::COUNT],
    phase: f64,
    seeds: [u32; 2],
    speed: Ramp,
    depth: Ramp,
    delay: Ramp,
    apart: Ramp,
    hiss: Ramp,
    dry: Ramp,
    wet: Ramp,
    front: Cascade<3>,
    back: [StateLowPass; 2],
    f: f64,
    q: f64,
    hiss_band: Cascade<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type OscairnSynthChorus = SynthChorus<Oscairn>;
pub type RolandJuno106Chorus = SynthChorus<Roland>;

impl<V: SynthVoice> SynthChorus<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use synth_params as P;
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let (rate, n) = (self.rate, glide(self.rate));
        let SynthMode(speed, depth, delay, apart) = V::MODES[stepped(p[P::MODE], 0, 4, 0) as usize];
        self.speed.to(speed, n, now);
        self.depth.to(depth * rate, n, now);
        self.delay.to(math::round(delay * rate), n, now);
        self.apart.to(apart, n, now);
        // The hiss keeps its loudness across rates.
        let hiss = value(p[P::NOISE], 0.0, 127.0, 0.0) / 20320.0;
        self.hiss.to(40.384 * math::sqrt(rate / 48000.0) * hiss, n, now);
        let balance = value(p[P::BALANCE], 0.0, 100.0, 50.0);
        let out = level(p[P::LEVEL]);
        self.dry.to(out * (2.0 - balance / 50.0).min(1.0), n, now);
        self.wet.to(out * (balance / 50.0).min(1.0), n, now);
        if now {
            let front = second_order(V::INPUT.0, V::INPUT.1, false, rate);
            self.front.set([front, front, taken(|b| highpass1(b, rate, 30.0))], false, true);
            let hiss = [taken(|b| highpass1(b, rate, 5000.0)), second_order(7600.0, 1.0, false, rate)];
            self.hiss_band.set(hiss, false, true);
            let w = PI * V::OUTPUT.0.min(0.45 * rate) / rate;
            let (s, c) = (math::sin(w), math::cos(w));
            let d = math::sqrt(1.0 + s * c / V::OUTPUT.1);
            self.f = 2.0 * s / d;
            self.q = c / (V::OUTPUT.1 * d);
        }
    }
}

impl<V: SynthVoice> Kernel for SynthChorus<V> {
    const PARAMS: usize = synth_params::COUNT;
    fn memory(rate: f64) -> usize {
        line(safe_rate(rate))
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        SynthChorus {
            rate,
            write: 0,
            last: [f32::NAN; synth_params::COUNT],
            phase: 0.0,
            seeds: SEEDS,
            speed: Ramp::default(),
            depth: Ramp::default(),
            delay: Ramp::default(),
            apart: Ramp::default(),
            hiss: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            front: Cascade::new(rate),
            back: Default::default(),
            f: 0.0,
            q: 0.0,
            hiss_band: Cascade::new(rate),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [input(*l), input(*r)];
            memory[self.write] = self.front.run(0, 0.5 * (x[0] + x[1])) as f32;
            let sweep = [self.phase.abs(), wrapped(self.phase + self.apart.next()).abs()];
            let lean = if self.phase > 0.0 { V::LEAN } else { -V::LEAN };
            self.phase = wrapped(self.phase + 2.0 * (self.speed.next() + lean) / self.rate);
            let (depth, delay, hiss) = (self.depth.next(), self.delay.next(), self.hiss.next());
            let (dry, wet) = (self.dry.next(), self.wet.next());
            for (ch, side) in [l, r].into_iter().enumerate() {
                let tap = read_linear(memory, self.write, delay + depth * sweep[ch]);
                let mut y = self.back[ch].run(self.f, self.q, tap);
                peak = peak.max(x[ch].abs()).max(tap.abs()).max(y.abs());
                if hiss > 0.0 {
                    y += hiss * (sweep[ch] + 0.3) * self.hiss_band.run(ch, noise(&mut self.seeds[ch]));
                    peak = 1.0;
                }
                *side = (dry * x[ch] + wet * y) as f32;
            }
            self.write = if self.write + 1 == memory.len() { 0 } else { self.write + 1 };
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + MAX_DELAY
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}

pub trait PedalVoice {
    /// The sweep's rate in Hz at the bottom and the top of Intensity.
    const SPEED: [f64; 2];
    /// The corner that rounds the triangle (Hz).
    const ROUND: f64;
    /// The sweep's depth and shortest delay (s).
    const DEPTH: f64;
    const DELAY: f64;
    /// The low-pass behind the line (Hz, Q).
    const OUTPUT: (f64, f64);
    /// Two mixes of the sound with itself above a corner, one behind the other: the corner (Hz), the sound's part and
    /// the part above it.
    const TOP: (f64, f64, f64);
    const BODY: (f64, f64, f64);
    /// The taps' gain, and what the sweep adds to it on its way to the long end.
    const GAIN: f64;
    const SWELL: f64;
}
impl PedalVoice for Oscairn {
    const SPEED: [f64; 2] = [0.2, 3.0];
    const ROUND: f64 = 20.0;
    const DEPTH: f64 = 0.0025;
    const DELAY: f64 = 0.002;
    const OUTPUT: (f64, f64) = (7000.0, core::f64::consts::FRAC_1_SQRT_2);
    const TOP: (f64, f64, f64) = (1000.0, 1.0, 0.0);
    const BODY: (f64, f64, f64) = (40.0, 1.0, 0.0);
    const GAIN: f64 = 1.0;
    const SWELL: f64 = 0.0;
}
impl PedalVoice for Roland {
    const SPEED: [f64; 2] = [1.0 / 3.0, 2.3];
    const ROUND: f64 = 27.47;
    const DEPTH: f64 = 132.0 / 44100.0;
    const DELAY: f64 = 72.0 / 44100.0;
    const OUTPUT: (f64, f64) = (4976.2, 0.57);
    const TOP: (f64, f64, f64) = (1186.8, 0.9375, 0.28125);
    const BODY: (f64, f64, f64) = (34.35, 0.5625, 0.4375);
    const GAIN: f64 = 1.99805;
    const SWELL: f64 = 0.31235;
}

/// One side of the pedal chorus: its rounded sweep and what is behind its line.
#[derive(Clone, Copy, Default)]
struct PedalSide {
    /// The triangle's last value, rounded and as it is.
    sweep: f64,
    last: f64,
    body: LowCut,
    cuts: [LowCut; 2],
    y: f64,
}

pub struct PedalChorus<V: PedalVoice> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; pedal_params::COUNT],
    phase: f64,
    speed: Ramp,
    out: Ramp,
    round: f64,
    side: [PedalSide; 2],
    behind: Cascade<2>,
    tone: Cascade<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type OscairnPedalChorus = PedalChorus<Oscairn>;
pub type RolandCe1 = PedalChorus<Roland>;

impl<V: PedalVoice> PedalChorus<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use pedal_params as P;
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let (rate, n) = (self.rate, glide(self.rate));
        let speed = V::SPEED[0] + (V::SPEED[1] - V::SPEED[0]) * value(p[P::INTENSITY], 0.0, 127.0, 64.0) / 127.0;
        self.speed.to(2.0 * speed / rate, n, now);
        self.out.to(level(p[P::LEVEL]), n, now);
        self.tone.set(shelves(p[P::LOW], p[P::HIGH], rate), false, now);
        if now {
            let t = math::tan(PI * V::ROUND / rate);
            self.round = t / (1.0 + t);
            let (hz, all, above) = V::TOP;
            let t = math::tan(PI * hz / rate);
            let top = bilinear([all * t, all + above, 0.0], [t, 1.0, 0.0]);
            self.behind.set([second_order(V::OUTPUT.0, V::OUTPUT.1, false, rate), top], false, true);
            let side = PedalSide { body: LowCut::new(V::BODY.0, rate), cuts: [3.43, 13.72].map(|hz| LowCut::new(hz, rate)), ..PedalSide::default() };
            self.side = [side; 2];
        }
    }
}

impl<V: PedalVoice> Kernel for PedalChorus<V> {
    const PARAMS: usize = pedal_params::COUNT;
    fn memory(rate: f64) -> usize {
        2 * line(safe_rate(rate))
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        PedalChorus {
            rate,
            len: line(rate),
            write: 0,
            last: [f32::NAN; pedal_params::COUNT],
            phase: 0.0,
            speed: Ramp::default(),
            out: Ramp::default(),
            round: 0.0,
            side: Default::default(),
            behind: Cascade::new(rate),
            tone: Cascade::new(rate),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [input(*l), input(*r)];
            line_l[self.write] = x[0] as f32;
            line_r[self.write] = x[1] as f32;
            // Each side hears the other's line.
            let lines = [&*line_r, &*line_l];
            self.phase = wrapped(self.phase + self.speed.next());
            let triangle = [wrapped(self.phase + 1.0).abs(), self.phase.abs()];
            let out = self.out.next();
            self.tone.step();
            for (ch, side) in [l, r].into_iter().enumerate() {
                let s = &mut self.side[ch];
                let tap = read_linear(lines[ch], self.write, (V::DELAY + V::DEPTH * s.sweep) * self.rate);
                s.sweep += self.round * (triangle[ch] + s.last - 2.0 * s.sweep);
                s.last = triangle[ch];
                let y = self.behind.run(ch, tap);
                let y = V::BODY.1 * y + V::BODY.2 * s.body.run(y);
                let y = s.cuts.iter_mut().fold(y, |y, cut| cut.run(y));
                let mean = 0.5 * (y + s.y);
                s.y = y;
                peak = peak.max(x[ch].abs()).max(tap.abs()).max(y.abs());
                let near = 1.0 - s.sweep;
                *side = (out * self.tone.run(ch, x[ch] + mean * (V::GAIN + V::SWELL * (1.0 - near * near)))) as f32;
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + MAX_DELAY
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}

/// A button of the dimension chorus: the sweep's rate (Hz), shortest delay and depth (s), and how much of the other
/// tap each side hears turned over.
#[derive(Clone, Copy)]
pub struct DimensionMode(f64, f64, f64, f64);

pub trait DimensionVoice {
    const MODES: [DimensionMode; 7];
    /// The two low-passes behind each line (Hz, Q).
    const OUTPUT: [(f64, f64); 2];
    /// How much sooner the left line's tap is (s).
    const AHEAD: f64;
    /// The low cuts of a tap where the other side hears it, and where its own does (Hz).
    const OTHER_CUTS: [f64; 2];
    const OWN_CUT: f64;
    const GAIN: f64;
}
impl DimensionVoice for Oscairn {
    const MODES: [DimensionMode; 7] = [
        DimensionMode(0.25, 0.007, 0.003, 0.3),
        DimensionMode(0.35, 0.006, 0.004, 0.3),
        DimensionMode(0.5, 0.005, 0.005, 0.3),
        DimensionMode(0.6, 0.005, 0.005, 0.9),
        DimensionMode(0.25, 0.007, 0.003, 0.9),
        DimensionMode(0.35, 0.006, 0.004, 0.9),
        DimensionMode(0.5, 0.005, 0.005, 0.9),
    ];
    const OUTPUT: [(f64, f64); 2] = [(10000.0, 0.541), (10000.0, 1.307)];
    const AHEAD: f64 = 0.0;
    const OTHER_CUTS: [f64; 2] = [300.0, 300.0];
    const OWN_CUT: f64 = 100.0;
    const GAIN: f64 = 1.0;
}
impl DimensionVoice for Roland {
    // The fourth button brings the other side up; with one of the first three it keeps that one's sweep.
    const MODES: [DimensionMode; 7] = [
        DimensionMode(0.25, 0.007, 0.0039909, 0.31640625),
        DimensionMode(0.25, 0.004, 0.0050113, 0.31640625),
        DimensionMode(0.5, 0.005, 0.0050113, 0.31640625),
        DimensionMode(0.5, 0.005, 0.0050113, 0.9995117),
        DimensionMode(0.25, 0.007, 0.0039909, 0.9995117),
        DimensionMode(0.25, 0.004, 0.0050113, 0.9995117),
        DimensionMode(0.5, 0.005, 0.0050113, 0.9995117),
    ];
    const OUTPUT: [(f64, f64); 2] = [(8755.5, 0.6), (8755.1, 1.3)];
    const AHEAD: f64 = 16.0 / 44100.0;
    const OTHER_CUTS: [f64; 2] = [481.9, 585.15];
    const OWN_CUT: f64 = 159.43;
    const GAIN: f64 = 0.94921875;
}

#[derive(Clone, Copy, Default)]
struct DimensionSide {
    cuts: [LowCut; 2],
    other: [LowCut; 2],
    own: LowCut,
}

pub struct DimensionChorus<V: DimensionVoice> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; dimension_params::COUNT],
    phase: f64,
    speed: Ramp,
    delay: Ramp,
    depth: Ramp,
    cross: Ramp,
    effect: Ramp,
    out: Ramp,
    side: [DimensionSide; 2],
    low_pass: Cascade<2>,
    tone: Cascade<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type OscairnDimensionChorus = DimensionChorus<Oscairn>;
pub type RolandSdd320 = DimensionChorus<Roland>;

impl<V: DimensionVoice> DimensionChorus<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use dimension_params as P;
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let (rate, n) = (self.rate, glide(self.rate));
        let DimensionMode(speed, delay, depth, cross) = V::MODES[stepped(p[P::MODE], 0, 6, 0) as usize];
        self.speed.to(2.0 * speed / rate, n, now);
        // The line itself holds 38 samples at 44.1 kHz.
        self.delay.to(math::floor(38.0 * rate / 44100.0 + 1e-6) + delay * rate, n, now);
        self.depth.to(depth * rate, n, now);
        self.cross.to(cross, n, now);
        self.effect.to(V::GAIN * level(p[P::EFFECT]), n, now);
        self.out.to(level(p[P::LEVEL]), n, now);
        self.tone.set(shelves(p[P::LOW], p[P::HIGH], rate), false, now);
        if now {
            self.low_pass.set(V::OUTPUT.map(|(hz, q)| second_order(hz, q, false, rate)), false, true);
            let cut = |hz| LowCut::new(hz, rate);
            self.side = [DimensionSide { cuts: [3.43, 34.35].map(cut), other: V::OTHER_CUTS.map(cut), own: cut(V::OWN_CUT) }; 2];
        }
    }
}

impl<V: DimensionVoice> Kernel for DimensionChorus<V> {
    const PARAMS: usize = dimension_params::COUNT;
    fn memory(rate: f64) -> usize {
        2 * line(safe_rate(rate))
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        DimensionChorus {
            rate,
            len: line(rate),
            write: 0,
            last: [f32::NAN; dimension_params::COUNT],
            phase: 0.0,
            speed: Ramp::default(),
            delay: Ramp::default(),
            depth: Ramp::default(),
            cross: Ramp::default(),
            effect: Ramp::default(),
            out: Ramp::default(),
            side: Default::default(),
            low_pass: Cascade::new(rate),
            tone: Cascade::new(rate),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        let lines = [&mut line_l[..self.len], &mut line_r[..self.len]];
        let ahead = [V::AHEAD * self.rate, 0.0];
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [input(*l), input(*r)];
            let sweep = [wrapped(self.phase + 1.0).abs(), self.phase.abs()];
            self.phase = wrapped(self.phase + self.speed.next());
            let (delay, depth) = (self.delay.next(), self.depth.next());
            let taps: [[f64; 2]; 2] = core::array::from_fn(|ch| {
                lines[ch][self.write] = x[ch] as f32;
                let tap = read_linear(lines[ch], self.write, delay + depth * sweep[ch] - ahead[ch]);
                let s = &mut self.side[ch];
                let y = self.low_pass.run(ch, tap);
                let y = s.cuts.iter_mut().fold(y, |y, cut| cut.run(y));
                peak = peak.max(x[ch].abs()).max(tap.abs()).max(y.abs());
                [s.own.run(y), s.other.iter_mut().fold(y, |y, cut| cut.run(y))]
            });
            let (cross, effect, out) = (self.cross.next(), self.effect.next(), self.out.next());
            self.tone.step();
            // Each side hears mostly the other's line, and its own turned over.
            for (ch, side) in [l, r].into_iter().enumerate() {
                let wet = taps[1 - ch][0] - cross * taps[ch][1];
                *side = (out * self.tone.run(ch, x[ch] + effect * wet)) as f32;
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + MAX_DELAY
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
