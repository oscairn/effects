// SPDX-License-Identifier: AGPL-3.0-or-later
//! Ring modulators: the sound times a sine. [`RingModulator`]'s sine has a frequency and an LFO, and
//! [`DynamicRingModulator`]'s follows the level of the sound. The Yamaha models and the neutral `Oscairn` ones are the
//! same kernels with a [`Voice`] each; the Yamaha models' laws are in `data/measurements/ring-spiral/README.md`.
use crate::cross::tempo_balance;
use crate::dynamic_sweep::{dynamic_params, fourth, shelves, Dynamics, Line, STEP};
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, triangle};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value, RampedEq};
use crate::sections::{bilinear, high_pass1, scaled, Cascade, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// In semitones from 440 Hz.
    pub const FREQUENCY: usize = 0;
    pub const WAVE: usize = 1;
    pub const DEPTH: usize = 2;
    pub const SPEED: usize = 3;
    pub const LOW_CUT: usize = 4;
    pub const HIGH_CUT: usize = 5;
    pub const LOW_FREQ: usize = 6;
    pub const LOW_GAIN: usize = 7;
    pub const HIGH_FREQ: usize = 8;
    pub const HIGH_GAIN: usize = 9;
    pub const MIX: usize = 10;
    pub const COUNT: usize = 11;
}
pub mod dynamic_ring_params {
    pub const SENSITIVITY: usize = 0;
    pub const LEVEL_OFFSET: usize = 1;
    pub const LOW_CUT: usize = 2;
    pub const HIGH_CUT: usize = 3;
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

/// The steps of the reference's oscillator and of its LFO.
const UNIT_HZ: f64 = DESIGN_RATE / 65536.0;
const LFO_UNIT_HZ: f64 = UNIT_HZ / 16.0;

/// What the two models differ in.
pub trait Voice {
    /// The level behind the filters: of the ring modulator, and of the dynamic one.
    const LEVEL: [f64; 2];
    /// The high cut's quality.
    const Q: f64;
    /// The sine's frequency for the one asked for.
    fn hz(hz: f64) -> f64;
    /// The same for the LFO.
    fn lfo_hz(hz: f64) -> f64;
    /// What the LFO, at `wave` (0 to 1) and a depth of 0 to 1, does to a sine at `hz`: the factor on its frequency, and
    /// how many turns it is pushed ahead.
    fn sway(hz: f64, depth: f64, wave: f64) -> (f64, f64);
    /// How far a level moves the dynamic sine, upward and downward, and what it stays behind.
    const REACH: [f64; 2];
    const LAG: [f64; 2];
    /// The dynamic sine's frequency at a Level Offset (0 to 1) and the level's pushes up and down, for a direction from
    /// 0 (up) to 1 (down).
    fn sweep(offset: f64, push: [f64; 2], direction: f64) -> f64;
}

pub struct Yamaha;
/// Clean levels; the LFO bends the pitch by up to an octave either way, and the dynamic sine moves in even octaves from
/// 10 Hz to 10 kHz.
pub struct Oscairn;

impl Voice for Yamaha {
    const LEVEL: [f64; 2] = [1.1214, 1.994];
    const Q: f64 = 0.7;
    fn hz(hz: f64) -> f64 {
        UNIT_HZ * math::round(hz / UNIT_HZ)
    }
    fn lfo_hz(hz: f64) -> f64 {
        LFO_UNIT_HZ * math::round(hz / LFO_UNIT_HZ)
    }
    fn sway(hz: f64, depth: f64, wave: f64) -> (f64, f64) {
        // The LFO moves the point in time the sine is read at, by up to 32 samples a step: a triangle, whose slope is
        // constant, gives two pitches in turn, further apart the faster it runs.
        (1.0, hz * depth * wave * 32.0 * 127.0 / DESIGN_RATE)
    }
    const REACH: [f64; 2] = [0.5574, 1.8512];
    const LAG: [f64; 2] = [0.00101, 0.00098];
    fn sweep(offset: f64, [up, down]: [f64; 2], direction: f64) -> f64 {
        const UP: f64 = 0.5 - 1.0 / 16384.0;
        // From nothing to a quarter of the reference's rate, or down from half of it.
        let up = UP * offset + up;
        let down = 1.0 - 3.0 / 32768.0 - UP * offset - down;
        0.5 * DESIGN_RATE * (up + direction * (down - up)).clamp(0.0, 1.0)
    }
}
impl Voice for Oscairn {
    const LEVEL: [f64; 2] = [1.0; 2];
    const Q: f64 = 0.5 * math::SQRT_2;
    fn hz(hz: f64) -> f64 {
        hz
    }
    fn lfo_hz(hz: f64) -> f64 {
        hz
    }
    fn sway(_hz: f64, depth: f64, wave: f64) -> (f64, f64) {
        (if depth == 0.0 { 1.0 } else { math::powf(2.0, depth * (2.0 * wave - 1.0)) }, 0.0)
    }
    const REACH: [f64; 2] = [1.0; 2];
    const LAG: [f64; 2] = [0.0; 2];
    fn sweep(offset: f64, [up, down]: [f64; 2], direction: f64) -> f64 {
        10.0 * math::powf(1000.0, (offset + up - direction * (up + down)).clamp(0.0, 1.0))
    }
}

/// The low cut and the high cut in front of the multiplication.
fn filters<V: Voice>(low_cut: f32, high_cut: f32, level: f64, rate: f64) -> [Section; 2] {
    let k = math::tan(PI * value(high_cut, 1000.0, 20000.0, 20000.0).min(0.49 * rate) / rate);
    [high_pass1(value(low_cut, 20.0, 8000.0, 20.0), rate), scaled(bilinear([k * k, 0.0, 0.0], [k * k, k / V::Q, 1.0]), level)]
}

pub struct RingModulator<V: Voice> {
    rate: f64,
    eq: RampedEq,
    last: [f32; params::COUNT],
    filter: Cascade<2>,
    /// In octaves, so that a turned knob glides evenly.
    octave: Ramp,
    /// Both in turns.
    phase: f64,
    lfo: f64,
    speed: f64,
    depth: Ramp,
    /// 0 triangle, 1 sine.
    wave: Ramp,
    dry: Ramp,
    wet: Ramp,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaRingModulator = RingModulator<Yamaha>;
pub type OscairnRingModulator = RingModulator<Oscairn>;

impl<V: Voice> RingModulator<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use params::*;
        self.eq.update(p, now);
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        self.filter.set(filters::<V>(p[LOW_CUT], p[HIGH_CUT], V::LEVEL[0], self.rate), false, now);
        let hz = V::hz(440.0 * math::powf(2.0, value(p[FREQUENCY], -118.0, 58.0, 0.0) / 12.0));
        self.octave.to(math::ln(hz), n, now);
        self.depth.to(value(p[DEPTH], 0.0, 127.0, 0.0) / 127.0, n, now);
        self.wave.to(stepped(p[WAVE], 0, 1, 0) as f64, n, now);
        self.speed = V::lfo_hz(value(p[SPEED], 0.0, 39.7, 0.0)) / self.rate;
        let mix = tempo_balance(value(p[MIX], -63.0, 63.0, 63.0));
        self.dry.to(mix.dry, n, now);
        self.wet.to(mix.wet, n, now);
    }
}
impl<V: Voice> Kernel for RingModulator<V> {
    const PARAMS: usize = params::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        RingModulator {
            rate,
            eq: RampedEq::new(rate, shelves(params::LOW_FREQ, params::COUNT)),
            last: [f32::NAN; params::COUNT],
            filter: Cascade::new(rate),
            octave: Ramp::default(),
            phase: 0.0,
            lfo: 0.0,
            speed: 0.0,
            depth: Ramp::default(),
            wave: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.filter.step();
            let (hz, depth, sine) = (math::exp(self.octave.next()), self.depth.next(), self.wave.next());
            let round = 0.5 - 0.5 * math::cos(2.0 * PI * self.lfo);
            let (bend, push) = V::sway(hz, depth, triangle(self.lfo) * (1.0 - sine) + round * sine);
            let ring = math::sin(2.0 * PI * (self.phase + push));
            self.phase += bend * hz / self.rate;
            self.phase -= math::floor(self.phase);
            self.lfo += self.speed;
            self.lfo -= math::floor(self.lfo);
            let (dry, wet) = (self.dry.next(), ring * self.wet.next());
            // The equalizer is in front of both the dry sound and the ring.
            let (x, y) = self.eq.run(input(*l) as f32, input(*r) as f32);
            let [x, y] = [x as f64, y as f64];
            *l = (dry * x + wet * self.filter.run(0, x)) as f32;
            *r = (dry * y + wet * self.filter.run(1, y)) as f32;
        }
    }
}

pub struct DynamicRingModulator<V: Voice> {
    d: Dynamics,
    filter: Cascade<2>,
    cuts: [f32; 2],
    phase: f64,
    hz: Line,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaDynamicRingModulator = DynamicRingModulator<Yamaha>;
pub type OscairnDynamicRingModulator = DynamicRingModulator<Oscairn>;

impl<V: Voice> DynamicRingModulator<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use dynamic_ring_params as R;
        let mut q = [0.0; MAX_PARAMS];
        for (to, from) in [
            (dynamic_params::SENSITIVITY, R::SENSITIVITY),
            (dynamic_params::LEVEL_OFFSET, R::LEVEL_OFFSET),
            (dynamic_params::ATTACK, R::ATTACK),
            (dynamic_params::RELEASE, R::RELEASE),
            (dynamic_params::CURVE, R::CURVE),
            (dynamic_params::DIRECTION, R::DIRECTION),
            (dynamic_params::THRESHOLD, R::THRESHOLD),
            (dynamic_params::LOW_FREQ, R::LOW_FREQ),
            (dynamic_params::LOW_GAIN, R::LOW_GAIN),
            (dynamic_params::HIGH_FREQ, R::HIGH_FREQ),
            (dynamic_params::HIGH_GAIN, R::HIGH_GAIN),
            (dynamic_params::MIX, R::MIX),
        ] {
            q[to] = p[from];
        }
        if self.d.update(&q, |s| 6.737 * fourth(s), 1.0, now) {
            self.d.threshold = 7.12 * fourth(p[R::THRESHOLD]);
        }
        let cuts = [p[R::LOW_CUT], p[R::HIGH_CUT]];
        if now || cuts.map(f32::to_bits) != self.cuts.map(f32::to_bits) {
            self.cuts = cuts;
            self.filter.set(filters::<V>(cuts[0], cuts[1], V::LEVEL[1], self.d.rate), false, now);
        }
    }
    fn aim(&mut self, position: f64, now: bool) {
        let push = core::array::from_fn(|i| (V::REACH[i] * position - V::LAG[i]).max(0.0));
        self.hz.aim(V::sweep(self.d.offset.v, push, self.d.direction.v), now);
    }
}
impl<V: Voice> Kernel for DynamicRingModulator<V> {
    const PARAMS: usize = dynamic_ring_params::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        DynamicRingModulator {
            d: Dynamics::new(rate),
            filter: Cascade::new(rate),
            cuts: [f32::NAN; 2],
            phase: 0.0,
            hz: Line::default(),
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
        for i in 0..BLOCK {
            if i % STEP == 0 {
                let position = self.d.follow(&mut left[i..i + STEP], &mut right[i..i + STEP]);
                self.aim(position, false);
            }
            self.filter.step();
            let (dry, wet) = (self.d.dry.next(), self.d.wet.next() * math::sin(2.0 * PI * self.phase));
            self.phase += self.hz.next() / self.d.rate;
            self.phase -= math::floor(self.phase);
            for (ch, side) in [&mut left[i], &mut right[i]].into_iter().enumerate() {
                let x = input(*side);
                *side = (dry * x + wet * self.filter.run(ch, x)) as f32;
            }
        }
    }
    fn at_rest(&self) -> bool {
        self.d.at_rest()
    }
}
