// SPDX-License-Identifier: AGPL-3.0-or-later
//! Isolator: three bands with a level and a mute each, to take the bass, the middle or the highs out of a sound while
//! it plays. The two models are one kernel with a [`Voice`] each; the measured one's filters and level scale are in
//! `data/measurements/filters-wahs/README.md`.
use crate::flanger::fade_len;
use crate::hall::{interp, Ramp};
use crate::math;
use crate::oscairn_chorus::{safe_rate, value};
use crate::sections::{second_order, tuned, Bank, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// Low, mid and high, -64 to 63 each.
    pub const LEVEL: usize = 0;
    /// Low, mid and high.
    pub const MUTE: usize = 3;
    pub const COUNT: usize = 6;
}
use params::*;

/// What the two models differ in.
pub trait Voice {
    /// The low, middle and high band, which add up to a flat response.
    fn bands(rate: f64) -> [[Section; 4]; 3];
    /// The gain at a level of 0 (silent) to 127, 64 being unity.
    fn gain(level: f64) -> f64;
}

/// The reference's bands, crossing at about 400 Hz and 3.5 kHz.
pub struct Yamaha;
/// Fourth-order Linkwitz-Riley crossovers at 300 Hz and 3 kHz, with gains that rise as the square of the level.
pub struct Oscairn;

impl Voice for Yamaha {
    fn bands(rate: f64) -> [[Section; 4]; 3] {
        [
            [
                [4.4747126e-4, -5.6640603e-4, 2.6463182e-3, -1.9187544, 0.92194486],
                [3.964647e-4, 6.0534536e-4, 1.1342239e-3, -1.919776, 0.9228132],
                [0.1868525, -1.0873332, 1.9094047, -0.5474217, 0.1117194],
                UNITY,
            ],
            [
                [0.9601851, -1.9200052, 0.9598214, -1.9186025, 0.9217084],
                [0.9598119, -1.9199938, 0.9601807, -1.9198648, 0.9229861],
                [0.10648834, 0.10648503, -4.5e-6, -1.2957416, 0.48683323],
                [0.1487787, 0.0141828, 0.0070846, -1.2899963, 0.4804718],
            ],
            [
                [0.6828724, -1.383823, 0.7012229, -1.3173278, 0.4995097],
                [0.690905, -1.3835698, 0.6932906, -1.2680344, 0.4683514],
                [0.9620463, -1.9659513, 1.0044958, -1.9114475, 0.9157369],
                UNITY,
            ],
        ]
        .map(|band| band.map(|s| tuned(s, rate)))
    }
    fn gain(level: f64) -> f64 {
        const AT: [f64; 9] = [1.0, 16.0, 32.0, 48.0, 64.0, 80.0, 96.0, 112.0, 127.0];
        // The square root of the gain, which is nearly two straight lines.
        const ROOT: [f64; 9] = [0.0, 0.2474, 0.4977, 0.7467, 1.0013, 1.288, 1.5798, 1.8713, 2.1448];
        let root = interp(&AT, &ROOT, level);
        root * root
    }
}

impl Voice for Oscairn {
    fn bands(rate: f64) -> [[Section; 4]; 3] {
        const LOW: f64 = 300.0;
        const HIGH: f64 = 3000.0;
        let pass = |hz: f64, high: bool| second_order(hz, 0.5 * math::SQRT_2, high, rate);
        let (l, h) = (pass(LOW, false), pass(LOW, true));
        let (below, above) = (pass(HIGH, false), pass(HIGH, true));
        // The upper crossover turns the phase of what it splits; the low band is turned the same way.
        let turned = [below[4], below[3], 1.0, below[3], below[4]];
        [[l, l, turned, UNITY], [h, h, below, below], [h, h, above, above]]
    }
    fn gain(level: f64) -> f64 {
        level * level / 4096.0
    }
}

pub struct Isolator<V: Voice> {
    rate: f64,
    bands: [Bank<4>; 3],
    gains: [Ramp; 3],
    last: [f32; COUNT],
    voice: core::marker::PhantomData<V>,
}
pub type YamahaIsolator = Isolator<Yamaha>;
pub type OscairnIsolator = Isolator<Oscairn>;

impl<V: Voice> Isolator<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        for (i, gain) in self.gains.iter_mut().enumerate() {
            let to = if p[MUTE + i] >= 0.5 { 0.0 } else { V::gain(value(p[LEVEL + i], -64.0, 63.0, 0.0) + 64.0) };
            gain.to(to, fade_len(self.rate), now);
        }
    }
}

impl<V: Voice> Kernel for Isolator<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Isolator { rate, bands: V::bands(rate).map(Bank::new), gains: [Ramp::default(); 3], last: [f32::NAN; COUNT], voice: core::marker::PhantomData }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gains: [f64; 3] = core::array::from_fn(|i| self.gains[i].next());
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = *side as f64;
                *side = self.bands.iter_mut().zip(gains).map(|(band, gain)| gain * band.run(ch, x)).sum::<f64>() as f32;
            }
        }
    }
}
