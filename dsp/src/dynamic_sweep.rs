// SPDX-License-Identifier: AGPL-3.0-or-later
//! [`TempoPhaser`], a phaser whose LFO runs in note values, and [`DynamicPhaser`], [`DynamicFlanger`] and
//! [`DynamicFilter`], whose sweep follows the level of the sound. The laws are fitted to renders of the reference at
//! 44.1 kHz, in `data/measurements/tempo-dynamic-control/README.md` and `data/measurements/filters-wahs/README.md`.
use crate::control_filter::{self, Voice};
use crate::cross::{feedback_gain, tempo_balance, Balance};
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len, note_hz, triangle};
use crate::hall::{interp, Ramp};
use crate::math;
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, tenths_to_samples, value, EqLayout, RampedEq};
use crate::sections::Moving;
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod tempo_phaser_params {
    pub const SPEED: usize = 0;
    pub const DEPTH: usize = 1;
    pub const OFFSET: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const STAGE: usize = 4;
    pub const DIFFUSION: usize = 5;
    pub const LOW_FREQ: usize = 6;
    pub const LOW_GAIN: usize = 7;
    pub const HIGH_FREQ: usize = 8;
    pub const HIGH_GAIN: usize = 9;
    pub const MIX: usize = 10;
    pub const COUNT: usize = 11;
}
/// Both dynamic effects read this one set: `STAGE` is the phaser's alone, `DELAY_OFFSET` the flanger's.
pub mod dynamic_params {
    pub const SENSITIVITY: usize = 0;
    pub const LEVEL_OFFSET: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const ATTACK: usize = 3;
    pub const RELEASE: usize = 4;
    pub const CURVE: usize = 5;
    pub const DIRECTION: usize = 6;
    pub const THRESHOLD: usize = 7;
    pub const STAGE: usize = 8;
    pub const DELAY_OFFSET: usize = 9;
    pub const LOW_FREQ: usize = 10;
    pub const LOW_GAIN: usize = 11;
    pub const HIGH_FREQ: usize = 12;
    pub const HIGH_GAIN: usize = 13;
    pub const MIX: usize = 14;
    pub const COUNT: usize = 15;
}

pub mod filter_params {
    pub const TYPE: usize = 0;
    pub const SENSITIVITY: usize = 1;
    pub const LEVEL_OFFSET: usize = 2;
    pub const RESONANCE: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const CURVE: usize = 6;
    pub const DIRECTION: usize = 7;
    pub const THRESHOLD: usize = 8;
    pub const LOW_FREQ: usize = 9;
    pub const LOW_GAIN: usize = 10;
    pub const HIGH_FREQ: usize = 11;
    pub const HIGH_GAIN: usize = 12;
    pub const MIX: usize = 13;
    pub const COUNT: usize = 14;
}

const TEMPO_EQ: EqLayout = {
    use tempo_phaser_params::*;
    shelves(LOW_FREQ, COUNT)
};
const DYNAMIC_EQ: EqLayout = {
    use dynamic_params::*;
    shelves(LOW_FREQ, COUNT)
};
/// Two shelves whose four parameters start at `at`, and no middle band.
pub(crate) const fn shelves(at: usize, count: usize) -> EqLayout {
    EqLayout { low_freq: at, low_gain: at + 1, high_freq: at + 2, high_gain: at + 3, mid_freq: at, mid_gain: at, mid_width: at, count, mid: false }
}

/// The sweeps move in straight lines between points this many samples apart.
pub(crate) const STEP: usize = 8;
#[derive(Clone, Copy, Default)]
pub(crate) struct Line {
    v: f64,
    step: f64,
}
impl Line {
    pub(crate) fn aim(&mut self, target: f64, now: bool) {
        if now {
            self.v = target;
        }
        self.step = (target - self.v) / STEP as f64;
    }
    #[inline]
    pub(crate) fn next(&mut self) -> f64 {
        self.v += self.step;
        self.v
    }
}

/// `samples` at 44.1 kHz in whole samples of the running rate.
fn latency(samples: f64, rate: f64) -> usize {
    math::lround(samples * rate / DESIGN_RATE).clamp(1, HISTORY as i64 - 1) as usize
}
const HISTORY: usize = 32;

/// A chain of equal first-order all-pass sections `(1/z - c) / (1 - c/z)`, and its last outputs.
const MAX_STAGES: usize = 22;
#[derive(Clone, Copy)]
struct Chain {
    state: [f64; MAX_STAGES],
    past: [[f64; 2]; HISTORY],
    at: usize,
}
impl Chain {
    fn new() -> Self {
        Chain { state: [0.0; MAX_STAGES], past: [[0.0; 2]; HISTORY], at: 0 }
    }
    /// The outputs `n` samples ago: of the section before the last, and of the last.
    #[inline]
    fn before(&self, n: usize) -> [f64; 2] {
        self.past[(self.at + HISTORY - n) % HISTORY]
    }
    #[inline]
    fn run(&mut self, c: f64, stages: usize, mut x: f64) {
        let mut last = x;
        for s in &mut self.state[..stages] {
            last = x;
            x = *s - c * last;
            *s = last + c * x;
        }
        self.past[self.at] = [last, x];
        self.at = (self.at + 1) % HISTORY;
    }
}
/// The all-pass coefficient that turns the phase at `rate` where `c` does at 44.1 kHz.
fn moved(c: f64, rate: f64) -> f64 {
    if rate == DESIGN_RATE {
        return c;
    }
    let t = math::tan(math::atan((1.0 - c) / (1.0 + c)) * DESIGN_RATE / rate);
    (1.0 - t) / (1.0 + t)
}

/// A number of stages (and a tap) that changes while the wet signal is down.
#[derive(Clone, Copy, Default)]
struct Shape {
    now: [i64; 2],
    want: [i64; 2],
    level: Ramp,
    fade: i32,
}
impl Shape {
    fn set(&mut self, want: [i64; 2], rate: f64, now: bool) {
        self.fade = 3 * fade_len(rate);
        if now {
            self.now = want;
            self.level.to(1.0, 1, true);
        } else if want != self.want {
            // Back to the old shape before the change was made: the wet signal comes back up.
            self.level.to(if want == self.now { 1.0 } else { 0.0 }, self.fade, false);
        }
        self.want = want;
    }
    #[inline]
    fn next(&mut self) -> f64 {
        let v = self.level.next();
        if v <= 1e-9 && self.now != self.want {
            self.now = self.want;
            self.level.to(1.0, self.fade, false);
        }
        v
    }
}

// ---- Tempo Phaser ----

pub struct TempoPhaser {
    rate: f64,
    eq: RampedEq,
    last: [f32; tempo_phaser_params::COUNT],
    phase: f64,
    delay: usize,
    depth: Ramp,
    offset: Ramp,
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
    shape: Shape,
    c: Line,
    chain: Chain,
}
impl TempoPhaser {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use tempo_phaser_params::*;
        self.eq.update(p, now);
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        self.depth.to(value(p[DEPTH], 0.0, 127.0, 111.0) / 127.0, n, now);
        self.offset.to(value(p[OFFSET], 0.0, 127.0, 74.0) / 127.0, n, now);
        self.feedback.to(feedback_gain(value(p[FEEDBACK], -63.0, 63.0, 0.0)), n, now);
        self.shape.set([stepped(p[STAGE], 4, 22, 6), stepped(p[DIFFUSION], 0, 1, 1)], self.rate, now);
        let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 0.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet, n, now);
    }
    fn aim(&mut self, now: bool) {
        self.depth.advance(STEP as i32);
        self.offset.advance(STEP as i32);
        let position = self.offset.v + (1.0 - self.offset.v) * self.depth.v * triangle(self.phase);
        let square = position * position;
        self.c.aim(moved(1.0 - (square * square + 8e-5).min(1.0), self.rate), now);
    }
}
impl Kernel for TempoPhaser {
    const PARAMS: usize = tempo_phaser_params::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        TempoPhaser {
            rate,
            eq: RampedEq::new(rate, TEMPO_EQ),
            last: [f32::NAN; tempo_phaser_params::COUNT],
            phase: 0.0,
            delay: latency(2.0, rate),
            depth: Ramp::default(),
            offset: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            shape: Shape::default(),
            c: Line::default(),
            chain: Chain::new(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
        self.aim(true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let turn = note_hz(self.last[tempo_phaser_params::SPEED], tempo) / self.rate;
        for i in 0..BLOCK {
            if i % STEP == 0 {
                self.phase += turn * STEP as f64;
                self.phase -= math::floor(self.phase);
                self.aim(false);
            }
            let x = [input(left[i]), input(right[i])];
            let [before, last] = self.chain.before(self.delay);
            let c = self.c.next();
            let (dry, wet) = (self.dry.next(), self.wet.next() * self.shape.next());
            let [stages, stereo] = self.shape.now;
            self.chain.run(c, stages as usize, 0.5 * (x[0] + x[1]) + self.feedback.next() * last);
            // Stereo hears the left before the last section and the right after it, turned over.
            let y = if stereo == 1 { [before, -last] } else { [last, last] };
            (left[i], right[i]) = self.eq.run((dry * x[0] + wet * y[0]) as f32, (dry * x[1] + wet * y[1]) as f32);
        }
    }
}

// ---- The level detector ----

/// The sweep stays this much behind the level: upward, and downward.
const LAG: [f64; 2] = [0.00096, 0.00045];

/// Follows the louder channel: attack and release in one pole, the release gathering speed.
#[derive(Clone, Copy, Default)]
struct Follower {
    attack: f64,
    release: f64,
    /// How fast the release's own rate grows, per sample, up to twice.
    growth: f64,
    speed: f64,
    level: f64,
    smooth: f64,
    smoothed: f64,
}
impl Follower {
    fn set(&mut self, p: &[f32; MAX_PARAMS], rate: f64) {
        use dynamic_params::*;
        let step = |seconds: f64| 1.0 - math::exp(-1.0 / (seconds * rate));
        self.attack = step(value(p[ATTACK], 0.37, 227.0, 0.37) * 1e-3);
        self.release = step(value(p[RELEASE], 2.6, 2171.0, 282.0) * 1e-3);
        self.growth = math::exp(value(p[CURVE], 0.0, 127.0, 0.0) / 32768.0 * DESIGN_RATE / rate);
        self.smooth = step(3.0 / DESIGN_RATE);
    }
    /// `x` is the level, `open` whether it is above the threshold.
    #[inline]
    fn run(&mut self, x: f64, open: bool) {
        let x = if open { x } else { 0.0 };
        if x > self.level {
            self.level += self.attack * (x - self.level);
            self.speed = 1.0;
        } else {
            self.level += (self.release * self.speed).min(1.0) * (x - self.level);
            self.speed = (self.speed * self.growth).min(2.0);
        }
        self.smoothed += self.smooth * (self.level - self.smoothed);
    }
}

/// The fourth power of a 0..127 control's position.
pub(crate) fn fourth(p: f32) -> f64 {
    let x = value(p, 0.0, 127.0, 0.0) / 127.0;
    x * x * x * x
}

/// What the two dynamic effects have in common; the sweep's position is the level times `gain`.
pub(crate) struct Dynamics {
    pub(crate) rate: f64,
    eq: RampedEq,
    last: [f32; dynamic_params::COUNT],
    follower: Follower,
    gain: Ramp,
    pub(crate) threshold: f64,
    pub(crate) offset: Ramp,
    /// 0 up, 1 down.
    pub(crate) direction: Ramp,
    feedback: Ramp,
    pub(crate) dry: Ramp,
    pub(crate) wet: Ramp,
}
impl Dynamics {
    pub(crate) fn new(rate: f64) -> Self {
        Dynamics {
            rate,
            eq: RampedEq::new(rate, DYNAMIC_EQ),
            last: [f32::NAN; dynamic_params::COUNT],
            follower: Follower::default(),
            gain: Ramp::default(),
            threshold: 0.0,
            offset: Ramp::default(),
            direction: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    /// False when nothing changed.
    pub(crate) fn update(&mut self, p: &[f32; MAX_PARAMS], gain: fn(f32) -> f64, level: f64, now: bool) -> bool {
        use dynamic_params::*;
        self.eq.update(p, now);
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return false;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        self.follower.set(p, self.rate);
        self.gain.to(gain(p[SENSITIVITY]), n, now);
        self.threshold = 3.97 * fourth(p[THRESHOLD]);
        self.offset.to(value(p[LEVEL_OFFSET], 0.0, 127.0, 0.0) / 127.0, n, now);
        self.direction.to(stepped(p[DIRECTION], 0, 1, 0) as f64, n, now);
        self.feedback.to(feedback_gain(value(p[FEEDBACK], -63.0, 63.0, 0.0)), n, now);
        let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 0.0));
        self.dry.to(dry, n, now);
        self.wet.to(level * wet, n, now);
        true
    }
    /// Runs the EQ, which comes first, over the next `STEP` samples and listens to them; the sweep's position after.
    pub(crate) fn follow(&mut self, left: &mut [f32], right: &mut [f32]) -> f64 {
        for r in [&mut self.gain, &mut self.offset, &mut self.direction] {
            r.advance(STEP as i32);
        }
        for (l, r) in left.iter_mut().zip(right) {
            (*l, *r) = self.eq.run(*l, *r);
            let x = input(*l).abs().max(input(*r).abs());
            self.follower.run(x, self.gain.v * x > self.threshold);
        }
        self.gain.v * self.follower.smoothed
    }
    /// The follower would otherwise wake up at a level from before the pause.
    pub(crate) fn at_rest(&self) -> bool {
        self.follower.level < 1e-6
    }
}

// ---- Dynamic Phaser ----

pub struct DynamicPhaser {
    d: Dynamics,
    delay: usize,
    shape: Shape,
    c: Line,
    chain: [Chain; 2],
}
impl DynamicPhaser {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.d.update(p, |s| 6.737 * fourth(s), 0.891113, now) {
            self.shape.set([stepped(p[dynamic_params::STAGE], 4, 6, 6), 0], self.d.rate, now);
        }
    }
    fn aim(&mut self, position: f64, now: bool) {
        let [up, down] = LAG.map(|lag| (position - lag).max(0.0));
        // At 1 the sections would hold a constant for ever; the reference stops this far below.
        let up = (1.0 - self.d.offset.v - up).clamp(0.0, 1.0 - 6e-5);
        let down = (0.997 * self.d.offset.v + 2.155 * down).min(0.997);
        self.c.aim(moved(up + self.d.direction.v * (down - up), self.d.rate), now);
    }
}
impl Kernel for DynamicPhaser {
    const PARAMS: usize = dynamic_params::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        DynamicPhaser { d: Dynamics::new(rate), delay: latency(1.0, rate), shape: Shape::default(), c: Line::default(), chain: [Chain::new(); 2] }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.d.rate);
        self.update(params, true);
        self.aim(0.0, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        for i in 0..BLOCK {
            if i % STEP == 0 {
                let position = self.d.follow(&mut left[i..i + STEP], &mut right[i..i + STEP]);
                self.aim(position, false);
            }
            let (c, feedback) = (self.c.next(), self.d.feedback.next());
            let (dry, wet) = (self.d.dry.next(), self.d.wet.next() * self.shape.next());
            let out = [left[i], right[i]].map(input);
            let y: [f64; 2] = core::array::from_fn(|ch| {
                let last = self.chain[ch].before(self.delay)[1];
                self.chain[ch].run(c, self.shape.now[0] as usize, out[ch] + feedback * last);
                dry * out[ch] + wet * last
            });
            (left[i], right[i]) = (y[0] as f32, y[1] as f32);
        }
    }
    fn at_rest(&self) -> bool {
        self.d.at_rest()
    }
}

// ---- Dynamic Flanger ----

/// The sweep's range and the longest delay, in 44.1 kHz samples.
const RANGE: f64 = 111.99;
const LONGEST: f64 = 2205.0 + 1.0 + RANGE + 1.0;

/// The sweep's gain in ranges against Sensitivity: a fourth power up to 110, a straight line above.
fn flanger_gain(p: f32) -> f64 {
    const BEND: f64 = 110.0;
    let top = 1338.0 * fourth(BEND as f32);
    let over = (value(p, 0.0, 127.0, 95.0) - BEND).max(0.0) / (127.0 - BEND);
    (1338.0 * fourth(p.min(BEND as f32)) + over * (977.9 - top)) / RANGE
}

pub struct DynamicFlanger {
    d: Dynamics,
    len: usize,
    write: usize,
    base: Ramp,
    delay: Line,
    back: [f64; 2],
}
impl DynamicFlanger {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.d.update(p, flanger_gain, 0.79405, now) {
            let offset = tenths_to_samples(value(p[dynamic_params::DELAY_OFFSET], 0.0, 50.0, 9.8));
            self.base.to(offset as f64 + 1.0, fade_len(self.d.rate), now);
        }
    }
    fn aim(&mut self, position: f64, now: bool) {
        self.base.advance(STEP as i32);
        let start = 0.5 * self.d.offset.v;
        let [up, down] = LAG.map(|lag| (position - lag).max(0.0));
        let (up, down) = ((1.0 - start - up).max(0.0), (start + down * 5.0 / 3.0).min(1.0));
        let delay = self.base.v + RANGE * (up + self.d.direction.v * (down - up));
        self.delay.aim(delay * self.d.rate / DESIGN_RATE, now);
    }
}
impl Kernel for DynamicFlanger {
    const PARAMS: usize = dynamic_params::COUNT;
    fn memory(rate: f64) -> usize {
        2 * line_len(LONGEST, rate)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        DynamicFlanger { d: Dynamics::new(rate), len: line_len(LONGEST, rate), write: 0, base: Ramp::default(), delay: Line::default(), back: [0.0; 2] }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.d.rate);
        memory.fill(0.0);
        self.update(params, true);
        self.aim(0.0, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            if i % STEP == 0 {
                let position = self.d.follow(&mut left[i..i + STEP], &mut right[i..i + STEP]);
                self.aim(position, false);
            }
            let (delay, feedback) = (self.delay.next(), self.d.feedback.next());
            let (dry, wet) = (self.d.dry.next(), self.d.wet.next());
            let mut out = [left[i], right[i]].map(input);
            for (ch, line) in [&mut *line_l, &mut *line_r].into_iter().enumerate() {
                line[self.write] = (out[ch] + feedback * self.back[ch]) as f32;
                self.back[ch] = read_linear(line, self.write, delay);
                out[ch] = dry * out[ch] + wet * self.back[ch];
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            (left[i], right[i]) = (out[0] as f32, out[1] as f32);
        }
    }
    fn quiet_seconds(&self) -> f64 {
        self.len as f64 / self.d.rate + 0.1
    }
    fn at_rest(&self) -> bool {
        self.d.at_rest()
    }
}

// ---- Dynamic Filter ----

/// How a model's sweep turns the Control Filter's cutoff knob.
pub trait Sweep: Voice {
    /// How far a level moves the sweep: upward, and downward.
    const REACH: [f64; 2];
    /// The knob, 0 to 127, at a position of the sweep from 0 to 1.
    fn knob(position: f64) -> f64;
}
impl Sweep for control_filter::Yamaha {
    const REACH: [f64; 2] = [0.9, 4.32];
    fn knob(position: f64) -> f64 {
        const AT: [f64; 17] = [0., 8., 16., 24., 32., 40., 48., 56., 64., 72., 80., 88., 96., 104., 112., 120., 127.];
        /// The filter's frequency word at those, on nearly a straight line.
        const WORD: [f64; 17] =
            [94., 2030.1, 3996.2, 5898.2, 7734.5, 9506.4, 11213., 12855.2, 14431., 15943.1, 17389.5, 18771., 20086.3, 21338.2, 22524.2, 23646.1, 24572.2];
        control_filter::knob_at(interp(&AT, &WORD, 127.0 * position))
    }
}
impl Sweep for control_filter::Oscairn {
    const REACH: [f64; 2] = [2.0; 2];
    fn knob(position: f64) -> f64 {
        127.0 * position
    }
}

pub struct DynamicFilter<V: Sweep> {
    d: Dynamics,
    shape: Shape,
    resonance: Ramp,
    resonance_to: f64,
    filter: Moving<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaDynamicFilter = DynamicFilter<control_filter::Yamaha>;
pub type OscairnDynamicFilter = DynamicFilter<control_filter::Oscairn>;

impl<V: Sweep> DynamicFilter<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use filter_params as F;
        let mut q = [0.0; MAX_PARAMS];
        for (to, from) in [
            (dynamic_params::SENSITIVITY, F::SENSITIVITY),
            (dynamic_params::LEVEL_OFFSET, F::LEVEL_OFFSET),
            (dynamic_params::ATTACK, F::ATTACK),
            (dynamic_params::RELEASE, F::RELEASE),
            (dynamic_params::CURVE, F::CURVE),
            (dynamic_params::DIRECTION, F::DIRECTION),
            (dynamic_params::THRESHOLD, F::THRESHOLD),
            (dynamic_params::LOW_FREQ, F::LOW_FREQ),
            (dynamic_params::LOW_GAIN, F::LOW_GAIN),
            (dynamic_params::HIGH_FREQ, F::HIGH_FREQ),
            (dynamic_params::HIGH_GAIN, F::HIGH_GAIN),
            (dynamic_params::MIX, F::MIX),
        ] {
            q[to] = p[from];
        }
        self.d.update(&q, |s| 6.737 * fourth(s), 0.89122, now);
        self.shape.set([stepped(p[F::TYPE], 0, control_filter::STOP, 0), 0], self.d.rate, now);
        let resonance = value(p[F::RESONANCE], 0.0, 127.0, 16.0);
        if now || self.resonance_to != resonance {
            self.resonance_to = resonance;
            self.resonance.to(resonance, fade_len(self.d.rate), now);
        }
    }
    fn aim(&mut self, position: f64, now: bool) {
        self.resonance.advance(STEP as i32);
        let [up, down]: [f64; 2] = core::array::from_fn(|i| V::REACH[i] * (position - LAG[i]).max(0.0));
        let position = self.d.offset.v + up - self.d.direction.v * (up + down);
        self.filter.aim(V::design(self.shape.now[0], V::knob(position.clamp(0.0, 1.0)), self.resonance.v, self.d.rate), STEP, now);
    }
}
impl<V: Sweep> Kernel for DynamicFilter<V> {
    const PARAMS: usize = filter_params::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        DynamicFilter {
            d: Dynamics::new(safe_rate(rate)),
            shape: Shape::default(),
            resonance: Ramp::default(),
            resonance_to: 0.0,
            filter: Moving::new(),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.d.rate);
        self.update(params, true);
        self.aim(0.0, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.level = 0.0;
        for i in 0..BLOCK {
            if i % STEP == 0 {
                let position = self.d.follow(&mut left[i..i + STEP], &mut right[i..i + STEP]);
                self.aim(position, false);
            }
            self.filter.step();
            let (dry, wet) = (self.d.dry.next(), self.d.wet.next() * self.shape.next());
            for (ch, side) in [&mut left[i], &mut right[i]].into_iter().enumerate() {
                let x = input(*side);
                let y = self.filter.run(ch, x);
                self.level = self.level.max(x.abs()).max(y.abs());
                *side = (dry * x + wet * y).clamp(-V::CEILING, V::CEILING) as f32;
            }
        }
    }
    /// A high resonance rings on after the input has stopped.
    fn at_rest(&self) -> bool {
        self.d.at_rest() && self.level < 1e-7
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    const EQ: [(f32, f32); 5] = [(32.0, 2000.0), (-12.0, 12.0), (500.0, 16000.0), (-12.0, 12.0), (-63.0, 63.0)];
    const TEMPO: [f32; 11] = [15.0, 100.0, 40.0, 40.0, 6.0, 1.0, 250.0, 0.0, 5000.0, 0.0, 0.0];
    const DYNAMIC: [f32; 15] = [95.0, 16.0, 32.0, 5.4, 282.0, 0.0, 0.0, 0.0, 6.0, 5.0, 250.0, 0.0, 5000.0, 0.0, 0.0];

    #[test]
    fn a_stage_change_taken_back_midway_keeps_the_wet_signal() {
        let mut shape = Shape::default();
        shape.set([6, 0], 44100.0, true);
        shape.set([4, 0], 44100.0, false);
        shape.next();
        shape.set([6, 0], 44100.0, false);
        let last = (0..44100).map(|_| shape.next()).last().unwrap();
        assert!(shape.now == [6, 0] && (last - 1.0).abs() < 1e-9, "{:?} {last}", shape.now);
    }

    #[test]
    fn stable_at_every_corner() {
        survives::<TempoPhaser>(&[&[(5.0, 29.0), (0.0, 127.0), (0.0, 127.0), (-63.0, 63.0), (4.0, 22.0), (0.0, 1.0)], &EQ[..]].concat());
        let dynamic = [(0.0, 127.0), (0.0, 127.0), (-63.0, 63.0), (0.3, 227.0), (2.6, 2171.0), (0.0, 127.0), (0.0, 1.0), (0.0, 127.0), (4.0, 6.0), (0.0, 50.0)];
        // Their EQ feeds the loop, which already lifts a resonance by 40 dB at full feedback: smaller boosts than `EQ`.
        let mut eq = EQ;
        (eq[1].1, eq[3].1) = (3.0, 3.0);
        survives::<DynamicPhaser>(&[&dynamic, &eq[..]].concat());
        survives::<DynamicFlanger>(&[&dynamic, &eq[..]].concat());
    }

    #[test]
    fn changes_do_not_click() {
        smooth::<TempoPhaser>(&TEMPO, &[(1, 0.0), (2, 90.0), (3, -40.0), (4, 11.0), (5, 0.0), (7, 12.0), (10, 63.0)]);
        let changes = [(0, 0.0), (1, 100.0), (2, -32.0), (6, 1.0), (8, 4.0), (11, 12.0), (14, 63.0)];
        smooth::<DynamicPhaser>(&DYNAMIC, &changes);
        smooth::<DynamicFlanger>(&DYNAMIC, &changes);
    }

    fn click(n: usize) -> f32 {
        (n == 0) as u8 as f32
    }

    /// The flanger's one echo rests at the measured delay, at either end of the sweep, at any rate.
    #[test]
    fn the_flanger_rests_where_measured() {
        for rate in [44100.0, 88200.0] {
            for (level_offset, direction, samples) in [(0.0, 0.0, 332.0), (127.0, 0.0, 276.0), (0.0, 1.0, 220.0 + 1.0), (127.0, 1.0, 277.0)] {
                let mut p = DYNAMIC;
                (p[0], p[1], p[2], p[6], p[9], p[14]) = (0.0, level_offset, 0.0, direction, 5.0, 63.0);
                let out = run::<DynamicFlanger>(rate, 2048, |_| full(&p), click);
                let k = (0..out.len()).max_by(|&a, &b| out[a][0].abs().total_cmp(&out[b][0].abs())).unwrap();
                assert!((k as f64 * DESIGN_RATE / rate - samples).abs() <= 1.0, "{rate} {level_offset} {direction}: {k}");
            }
        }
    }

    /// The release runs at its own rate at first and reaches twice that after ln 2 x 32768 / curve samples.
    #[test]
    fn the_release_gathers_speed() {
        let after = |curve: f32, n: usize| {
            let mut p = full(&DYNAMIC);
            p[dynamic_params::CURVE] = curve;
            let mut f = Follower::default();
            f.set(&p, DESIGN_RATE);
            (f.level, f.smoothed, f.speed) = (1.0, 1.0, 1.0);
            for _ in 0..n {
                f.run(0.0, true);
            }
            -math::ln(f.level) * 0.282 * DESIGN_RATE / n as f64
        };
        assert!((after(0.0, 4000) - 1.0).abs() < 1e-3);
        assert!((after(127.0, 40000) - 2.0).abs() < 0.01 && after(4.0, 1000) < 1.1);
    }

    /// The louder side moves both, and a sound under the threshold moves nothing.
    #[test]
    fn the_detector_is_linked_and_gated() {
        let mut d = Dynamics::new(DESIGN_RATE);
        let position = |d: &mut Dynamics, threshold: f32, l: f32, r: f32| {
            let mut p = full(&DYNAMIC);
            (p[dynamic_params::THRESHOLD], p[dynamic_params::ATTACK]) = (threshold, 0.3);
            *d = Dynamics::new(DESIGN_RATE);
            d.update(&p, |s| 6.737 * fourth(s), 1.0, true);
            (0..100).map(|_| d.follow(&mut [l; STEP], &mut [r; STEP])).last().unwrap()
        };
        let one = position(&mut d, 0.0, 0.1, 0.0);
        assert!((one - 0.1 * 6.737 * fourth(95.0)).abs() < 1e-3);
        assert_eq!(one, position(&mut d, 0.0, 0.0, 0.1));
        assert_eq!(position(&mut d, 100.0, 0.1, 0.1), 0.0);
    }
}
