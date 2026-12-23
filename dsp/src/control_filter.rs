// SPDX-License-Identifier: AGPL-3.0-or-later
//! A resonant filter with one cutoff knob to play it by: three low-passes, a high-pass and a band-pass. The Yamaha
//! Control Filter model and the neutral `Oscairn` one are one kernel with a [`Voice`] each.
//!
//! The Yamaha model is a digital state-variable filter, its cutoff scale, resonance and extra poles read off the
//! reference's own responses (`data/measurements/filter-mod-distortion/README.md`).
use crate::cross::tempo_balance;
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_chorus::{safe_rate, stepped, value};
use crate::sections::{bilinear, scaled, second_order, tuned, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The parameters, in order.
pub mod params {
    pub const TYPE: usize = 0;
    pub const CUTOFF: usize = 1;
    pub const RESONANCE: usize = 2;
    pub const OUTPUT: usize = 3;
    pub const MIX: usize = 4;
    pub const COUNT: usize = 5;
}
use params as P;

const LOW_12: i64 = 0;
const LOW_18: i64 = 1;
const LOW_24: i64 = 2;
const HIGH: i64 = 3;
pub(crate) const BAND: i64 = 4;
/// The Dynamic Filter's alone.
pub(crate) const STOP: i64 = 5;

const FADE_SECONDS: f64 = 0.005;
const BUTTERWORTH: f64 = 0.5 * math::SQRT_2;

/// What the two models differ in.
pub trait Voice {
    /// The output is held within this.
    const CEILING: f64;
    /// The filter for a type (0 to 5) and its cutoff and resonance, 0 to 127 each.
    fn design(kind: i64, cutoff: f64, resonance: f64, rate: f64) -> [Section; 2];
}

/// The reference's scale.
pub struct Yamaha;
/// Ten even octaves from 20 Hz, and Butterworth slopes at resonance 0.
pub struct Oscairn;

/// The cutoff knob, the filter's frequency word in 32768ths there, and how much of it a resonance adds.
const CUTOFF: [f64; 37] = [
    0., 1., 2., 4., 8., 12., 16., 20., 24., 28., 32., 36., 40., 44., 48., 52., 56., 60., 64., 68., 72., 76., 80., 84., 88., 92., 96., 100., 104., 108., 112.,
    116., 120., 124., 126., 127., 128.,
];
const WORD: [f64; 37] = [
    94., 120., 156., 248., 526., 924., 1442., 2076., 2822., 3674., 4628., 5682., 6824., 8050., 9352., 10720., 12146., 13618., 15128., 16662., 18208., 19756.,
    21290., 22796., 24260., 25664., 26994., 28234., 29364., 30366., 31220., 31908., 32408., 32698., 32760., 32766., 32766.,
];
const RISE_AT: [f64; 14] = [0., 16., 32., 48., 64., 72., 80., 88., 96., 104., 112., 120., 124., 127.];
const RISE: [f64; 14] = [0.25, 0.2554, 0.2692, 0.294, 0.3326, 0.36, 0.3946, 0.4388, 0.4962, 0.5719, 0.6749, 0.8194, 0.9148, 1.0];
/// The steeper low-passes' extra poles against the filter's frequency: wide open from about 74 to 125.
const EXTRA_AT: [f64; 23] = [4., 8., 12., 16., 20., 24., 28., 32., 36., 40., 44., 48., 52., 56., 60., 64., 68., 72., 76., 125., 126., 127., 128.];
const EXTRA: [f64; 23] = [
    2.0156, 2.002, 1.9946, 1.99, 1.982, 1.976, 1.969, 1.96, 1.95, 1.938, 1.925, 1.911, 1.895, 1.877, 1.858, 1.8367, 1.8131, 1.7873, 1.66, 1.0, 0.9688, 0.93656,
    0.93656,
];

/// The cutoff knob that sets a frequency word.
pub(crate) fn knob_at(word: f64) -> f64 {
    interp(&WORD.map(math::sqrt)[..36], &CUTOFF[..36], math::sqrt(word))
}

impl Voice for Yamaha {
    const CEILING: f64 = 2.487;
    fn design(kind: i64, cutoff: f64, resonance: f64, rate: f64) -> [Section; 2] {
        let root = interp(&CUTOFF, &WORD.map(math::sqrt), cutoff);
        let f0 = root * root / 32768.0;
        let damping = math::powf(2.0, (16.0 - resonance) / 16.0);
        let widened = if kind == HIGH || kind == STOP {
            damping
        } else {
            let more = math::powf(0.012 + 0.003429 * cutoff, 2.0).max(0.0004);
            more + damping * (1.0 - 0.5 * more)
        };
        let q = widened.min(2.0 - f0);
        let f = f0 * (1.0 + f0 * interp(&RISE_AT, &RISE, cutoff) * (1.0 - q).max(0.0));
        // The state-variable filter's poles, under the zeros of the output taken from it.
        let core = |b: [f64; 3], gain: f64| [gain * b[0], gain * b[1], gain * b[2], f * f + q * f - 2.0, 1.0 - q * f];
        let unity = 0.99988;
        // The high-pass, the band-pass and the steepest low-pass lose some highs as the resonance rises.
        let dull = 0.5 * (1.0 - damping * damping).max(0.0);
        let pole = 1.0 - (f0 * interp(&EXTRA_AT, &EXTRA, cutoff)).min(1.0);
        let extra = 1.0 - pole;
        // Every output is a sample late, which the mix with the dry sound lets one hear.
        let low = core([0.0, 1.0, 0.0], unity * f * f);
        let pair = match kind {
            LOW_12 => [low, UNITY],
            LOW_18 => [low, [extra, 0.0, 0.0, -pole, 0.0]],
            LOW_24 => [low, [extra * extra * (1.0 - dull), extra * extra * dull, 0.0, -2.0 * pole, pole * pole]],
            HIGH => [core([1.0, -2.0, 1.0], unity), [0.0, 1.0 - dull, dull, 0.0, 0.0]],
            BAND => [core([0.0, 1.0, -1.0], 2.0 * f * unity), [1.0 - dull, dull, 0.0, 0.0, 0.0]],
            _ => [core([1.0, f * f - 2.0, 1.0], unity), [0.0, 1.0 - dull, dull, 0.0, 0.0]],
        };
        pair.map(|s| tuned(s, rate))
    }
}

impl Voice for Oscairn {
    const CEILING: f64 = f64::INFINITY;
    fn design(kind: i64, cutoff: f64, resonance: f64, rate: f64) -> [Section; 2] {
        let hz = (20.0 * math::powf(2.0, 10.0 * cutoff / 127.0)).min(0.45 * rate);
        // Up to 30 dB over Butterworth.
        let peak = math::powf(10.0, 1.5 * resonance / 127.0);
        let k = math::tan(PI * hz / rate);
        let low = |q: f64| second_order(hz, q, false, rate);
        match kind {
            LOW_12 => [low(BUTTERWORTH * peak), UNITY],
            LOW_18 => [low(peak), [k / (1.0 + k), k / (1.0 + k), 0.0, (k - 1.0) / (k + 1.0), 0.0]],
            LOW_24 => [low(1.3066 * peak), low(0.5412)],
            HIGH => [second_order(hz, BUTTERWORTH * peak, true, rate), UNITY],
            BAND => {
                let q = BUTTERWORTH * peak;
                // Unity at the centre at resonance 0, and louder by only half of what the resonance adds.
                [scaled(bilinear([0.0, k / q, 0.0], [k * k, k / q, 1.0]), math::sqrt(peak)), UNITY]
            }
            _ => {
                let q = BUTTERWORTH * peak;
                [bilinear([k * k, 0.0, 1.0], [k * k, k / q, 1.0]), UNITY]
            }
        }
    }
}

pub struct ControlFilter<V: Voice> {
    rate: f64,
    filter: Cascade<2>,
    dry: Ramp,
    wet: Ramp,
    last: [f32; P::COUNT],
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaControlFilter = ControlFilter<Yamaha>;
pub type OscairnControlFilter = ControlFilter<Oscairn>;

impl<V: Voice> ControlFilter<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        let kind = |p: f32| stepped(p, 0, 4, 0);
        let other = kind(p[P::TYPE]) != kind(self.last[P::TYPE]);
        self.last.copy_from_slice(&p[..P::COUNT]);
        let (cutoff, resonance) = (value(p[P::CUTOFF], 0.0, 127.0, 64.0), value(p[P::RESONANCE], 0.0, 127.0, 0.0));
        self.filter.set(V::design(kind(p[P::TYPE]), cutoff, resonance, self.rate), other, now);
        let n = (math::lround(FADE_SECONDS * self.rate) as i32).max(1);
        let mix = tempo_balance(value(p[P::MIX], -63.0, 63.0, 63.0));
        self.dry.to(mix.dry, n, now);
        self.wet.to(mix.wet * math::powf(10.0, value(p[P::OUTPUT], -12.0, 12.0, 0.0) / 20.0), n, now);
    }
}

impl<V: Voice> Kernel for ControlFilter<V> {
    const PARAMS: usize = P::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        ControlFilter {
            rate,
            filter: Cascade::new(rate),
            dry: Ramp::default(),
            wet: Ramp::default(),
            last: [f32::NAN; P::COUNT],
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.filter.step();
            let (dry, wet) = (self.dry.next(), self.wet.next());
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = *side as f64;
                let y = self.filter.run(ch, x);
                peak = peak.max(x.abs()).max(y.abs());
                *side = (dry * x + wet * y).clamp(-V::CEILING, V::CEILING) as f32;
            }
        }
        self.level = peak;
    }
    /// A high resonance rings on after the input has stopped.
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
