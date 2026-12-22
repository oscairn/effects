// SPDX-License-Identifier: AGPL-3.0-or-later
//! Harmonic enhancer: the treble above a corner is driven into harmonics and added back to the untouched signal.
//!
//! [`YamahaHarmonicEnhancer`] follows laws fitted to renders of the reference at 44.1 kHz (see
//! `data/measurements/lofi-pitch-enhancer/README.md`); [`OscairnEnhancer`] is the neutral design on the same
//! parameters.
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::math;
use crate::oscairn_chorus::{input, safe_rate, value, FADE_SECONDS};
use crate::sections::{high_pass1, second_order, Cascade};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const FREQUENCY: usize = 0;
    pub const DRIVE: usize = 1;
    pub const MIX: usize = 2;
    pub const COUNT: usize = 3;
}

/// Gain per step of Drive.
const DRIVE_GAIN: f64 = 0.251951;
/// The even term's largest weight, and the weight times the square root of the envelope above that.
const EVEN: (f64, f64) = (1.0 / 16.0, 0.02106);
/// How far the envelope moves per 44.1 kHz sample when rising and falling, and the weight's own smoothing.
const RISE: f64 = 0.73;
const FALL: f64 = 0.00018;
const SMOOTH: f64 = 0.03;

pub struct Enhancer<const NEUTRAL: bool> {
    fade_len: i32,
    rate: f64,
    last: [f32; params::COUNT],
    split: Cascade<1>,
    after: Cascade<1>,
    drive: Ramp,
    mix: Ramp,
    /// Per-sample coefficients of rise, fall and smoothing at the running rate.
    follow: [f64; 3],
    envelope: [f64; 2],
    even: [f64; 2],
}

pub type YamahaHarmonicEnhancer = Enhancer<false>;
pub type OscairnEnhancer = Enhancer<true>;

impl<const NEUTRAL: bool> Enhancer<NEUTRAL> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..params::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let hz = value(p[params::FREQUENCY], 500.0, 16000.0, 3200.0);
        self.split.set([second_order(hz, 0.7, true, self.rate)], false, now);
        self.after.set([high_pass1(hz, self.rate)], false, now);
        self.drive.to(DRIVE_GAIN * value(p[params::DRIVE], 0.0, 127.0, 0.0), self.fade_len, now);
        self.mix.to(value(p[params::MIX], 0.0, 127.0, 0.0) / 127.0, self.fade_len, now);
    }

    #[inline]
    fn harmonics(&mut self, c: usize, u: f64) -> f64 {
        if NEUTRAL {
            // Soft limiting for the odd harmonics, and a third of its square for the even ones.
            let odd = u / math::sqrt(1.0 + u * u);
            return odd + odd * odd / 3.0;
        }
        let size = u.abs();
        let e = &mut self.envelope[c];
        *e += self.follow[if size > *e { 0 } else { 1 }] * (size - *e);
        let weight = EVEN.0.min(EVEN.1 / math::sqrt(*e));
        self.even[c] += self.follow[2] * (weight - self.even[c]);
        u + self.even[c] * u * u
    }
}

impl<const NEUTRAL: bool> Kernel for Enhancer<NEUTRAL> {
    const PARAMS: usize = params::COUNT;

    fn memory(_: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Enhancer {
            fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1),
            rate,
            last: [f32::NAN; params::COUNT],
            split: Cascade::new(rate),
            after: Cascade::new(rate),
            drive: Ramp::default(),
            mix: Ramp::default(),
            follow: [RISE, FALL, SMOOTH].map(|k| 1.0 - math::powf(1.0 - k, DESIGN_RATE / rate)),
            envelope: [0.0; 2],
            even: [EVEN.0; 2],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _: &mut [f32]) {
        self.envelope = [0.0; 2];
        self.even = [EVEN.0; 2];
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _: f64, _: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (drive, mix) = (self.drive.next(), self.mix.next());
            self.split.step();
            self.after.step();
            for (c, y) in [l, r].into_iter().enumerate() {
                let x = input(*y);
                let u = drive * self.split.run(c, x);
                let u = self.harmonics(c, u);
                let sum = x + mix * self.after.run(c, u);
                // The reference's output is full scale at most.
                *y = if NEUTRAL { sum } else { sum.clamp(-1.0, 1.0) } as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};
    use crate::math::PI;

    #[test]
    fn stable_at_every_corner() {
        let corners = [(500.0, 16000.0), (0.0, 127.0), (0.0, 127.0)];
        survives::<YamahaHarmonicEnhancer>(&corners);
        survives::<OscairnEnhancer>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let changes = [(params::FREQUENCY, 500.0), (params::DRIVE, 60.0), (params::MIX, 0.0), (params::MIX, 127.0)];
        smooth::<YamahaHarmonicEnhancer>(&[3200.0, 10.0, 64.0], &changes);
        smooth::<OscairnEnhancer>(&[3200.0, 10.0, 64.0], &changes);
    }

    fn sine(n: usize) -> f32 {
        (0.2 * math::sin(2.0 * PI * 5000.0 * n as f64 / 48000.0)) as f32
    }

    #[test]
    fn no_mix_or_no_drive_leaves_the_signal_alone() {
        for p in [[3200.0, 90.0, 0.0], [3200.0, 0.0, 127.0]] {
            for out in [run::<YamahaHarmonicEnhancer>(48000.0, 4800, |_| full(&p), sine), run::<OscairnEnhancer>(48000.0, 4800, |_| full(&p), sine)] {
                assert!(out.iter().enumerate().all(|(n, y)| y[0] == sine(n)));
            }
        }
    }

    /// The second harmonic of a driven tone, against the measured weight of the even term.
    #[test]
    fn the_even_harmonic_follows_the_envelope_law() {
        let out = run::<YamahaHarmonicEnhancer>(48000.0, 48000, |_| full(&[500.0, 10.0, 127.0]), sine);
        let part = |hz: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, y) in out.iter().enumerate().skip(24000) {
                let w = 2.0 * PI * hz * n as f64 / 48000.0;
                re += y[0] as f64 * math::cos(w) / 12000.0;
                im += y[0] as f64 * math::sin(w) / 12000.0;
            }
            math::hypot(re, im)
        };
        let u = 0.2 * 10.0 * DRIVE_GAIN;
        let expected = 0.5 * u * u * EVEN.1 / math::sqrt(u);
        assert!((part(10000.0) / expected - 1.0).abs() < 0.05, "{} against {expected}", part(10000.0));
    }
}
