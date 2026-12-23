// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stereo Optimizer: five bands, each with a gain per side and a balance between its middle and its sides. The bands
//! are what one low-pass after another takes out of the sound, so they add up to it exactly. The two models are one
//! kernel with different corners; the measured ones are in `data/measurements/filters-wahs/README.md`.
use crate::flanger::fade_len;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{safe_rate, value};
use crate::sections::{second_order, tuned, Bank, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

const BANDS: usize = 5;
pub mod params {
    /// Left and right, in dB, of each band from the lowest up.
    pub const GAIN: usize = 0;
    /// Of each band: 0 is the sides alone, 0.5 the sound as it is, 1 the middle alone.
    pub const CENTER: usize = 10;
    pub const COUNT: usize = 15;
}
use params::*;

/// What takes each band out of what the ones below left.
pub trait Voice {
    fn low_passes(rate: f64) -> [Section; BANDS - 1];
}
/// The reference's: 353, 800, 1220 and 2000 Hz.
pub struct Yamaha;
/// 200 Hz, 800 Hz, 2.5 kHz and 8 kHz.
pub struct Oscairn;

impl Voice for Yamaha {
    fn low_passes(rate: f64) -> [Section; BANDS - 1] {
        [
            [20.0, 40.0, 20.0, -63194.0, 30506.0],
            [98.0, 198.0, 98.0, -60264.0, 27890.0],
            [220.0, 440.0, 220.0, -57514.0, 25626.0],
            [552.0, 1102.0, 550.0, -52464.0, 21900.0],
        ]
        .map(|s| tuned(s.map(|c| c / 32768.0), rate))
    }
}
impl Voice for Oscairn {
    fn low_passes(rate: f64) -> [Section; BANDS - 1] {
        [200.0, 800.0, 2500.0, 8000.0].map(|hz| second_order(hz, 0.5 * math::SQRT_2, false, rate))
    }
}

/// A band's gains: the left and right level, and how much of the middle and of the sides.
type Gains = [Ramp; 4];

pub struct StereoOptimizer<V: Voice> {
    rate: f64,
    low_passes: [Bank<1>; BANDS - 1],
    gains: [Gains; BANDS],
    last: [f32; COUNT],
    voice: core::marker::PhantomData<V>,
}
pub type YamahaStereoOptimizer = StereoOptimizer<Yamaha>;
pub type OscairnStereoOptimizer = StereoOptimizer<Oscairn>;

impl<V: Voice> StereoOptimizer<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        for (band, gains) in self.gains.iter_mut().enumerate() {
            let level = |side: usize| math::powf(10.0, value(p[GAIN + 2 * band + side], -14.0, 6.0, 0.0) / 20.0);
            let turn = 0.5 * PI * value(p[CENTER + band], 0.0, 1.0, 0.5);
            let to = [level(0), level(1), math::SQRT_2 * math::sin(turn), math::SQRT_2 * math::cos(turn)];
            for (gain, to) in gains.iter_mut().zip(to) {
                gain.to(to, fade_len(self.rate), now);
            }
        }
    }
}

impl<V: Voice> Kernel for StereoOptimizer<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        StereoOptimizer {
            rate,
            low_passes: V::low_passes(rate).map(|s| Bank::new([s])),
            gains: [[Ramp::default(); 4]; BANDS],
            last: [f32::NAN; COUNT],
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
            let mut rest = [*l as f64, *r as f64];
            let mut out = [0.0; 2];
            for (i, gains) in self.gains.iter_mut().enumerate() {
                let band = match self.low_passes.get_mut(i) {
                    Some(low) => [low.run(0, rest[0]), low.run(1, rest[1])],
                    None => rest,
                };
                rest = [rest[0] - band[0], rest[1] - band[1]];
                let [left, right, middle, sides] = gains.each_mut().map(Ramp::next);
                let (m, s) = (middle * 0.5 * (band[0] + band[1]), sides * 0.5 * (band[0] - band[1]));
                out[0] += left * (m + s);
                out[1] += right * (m - s);
            }
            (*l, *r) = (out[0] as f32, out[1] as f32);
        }
    }
}
