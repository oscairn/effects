// SPDX-License-Identifier: AGPL-3.0-or-later
//! The neutral Oscairn stereo feed-forward compressor (Mode/Model Slice 10).
//!
//! The parameter slots are Dynamics parameter set 2, the existing Yamaha Classic
//! compressor set (`plugin/src/tables.rs:704-708`): Attack, Release, Threshold,
//! Ratio, Output Level. The built-in model has no legacy Mode of its own.
//! The detector and soft-knee law are the Slice 10 task's peak-linked,
//! one-pole, 6 dB-knee design. Times use the table's millisecond units.
//! The one-pole coefficient follows `AmpChain.h:648-654` (`1 - exp(-1 / attack / rate)`).
//! Decibel conversions follow `CompressorA.h:218-219` and the reference
//! `Compressor.h:176-183`.
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter set 2.
pub mod params {
    pub const ATTACK: usize = 0;
    pub const RELEASE: usize = 1;
    pub const THRESHOLD: usize = 2;
    pub const RATIO: usize = 3;
    pub const OUTPUT: usize = 4;
    pub const COUNT: usize = 5;
}

/// Soft-knee width specified by the Slice 10 task.
const SOFT_KNEE_DB: f64 = 6.0;
/// Milliseconds to seconds, matching the table's `ms` formatting.
const MS_TO_SECONDS: f64 = 0.001;
/// The existing Dynamics follower rest threshold (`dsp/src/dynamics.rs:294-296`).
const REST_LEVEL: f64 = 1e-7;

/// A stereo-linked peak detector, one-pole envelope follower and soft-knee gain computer.
pub struct OscairnCompressor {
    rate: f64,
    envelope: f64,
}

impl OscairnCompressor {
    /// One-pole coefficient for a time constant in milliseconds. A zero or
    /// invalid time constant takes the immediate edge rather than producing NaN.
    fn coefficient(&self, milliseconds: f64) -> f64 {
        if !milliseconds.is_finite() || milliseconds <= 0.0 || !self.rate.is_finite() || self.rate <= 0.0 {
            return 1.0;
        }
        1.0 - math::exp(-1.0 / (milliseconds * MS_TO_SECONDS) / self.rate)
    }

    /// Gain reduction in dB for a detector level and threshold. The quadratic
    /// middle branch follows the soft-knee structure in `CircuitCompressor.h:207-218`;
    /// its width and ratio law are specified by the Slice 10 task.
    fn reduction_db(level_db: f64, threshold_db: f64, ratio: f64) -> f64 {
        if !level_db.is_finite() || !threshold_db.is_finite() {
            return 0.0;
        }
        let ratio = if ratio.is_finite() { ratio.max(1.0) } else { 1.0 };
        let slope = 1.0 - 1.0 / ratio;
        let over = level_db - threshold_db;
        let half_knee = SOFT_KNEE_DB * 0.5;
        if over <= -half_knee {
            0.0
        } else if over < half_knee {
            let x = over + half_knee;
            slope * x * x / (2.0 * SOFT_KNEE_DB)
        } else {
            slope * over
        }
    }

    /// Output/makeup gain in linear scale, using the reference's dB law.
    fn output_gain(db: f64) -> f64 {
        if db.is_finite() {
            math::powf(10.0, db / 20.0)
        } else {
            1.0
        }
    }
}

impl Kernel for OscairnCompressor {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        OscairnCompressor { rate, envelope: 0.0 }
    }

    fn initialize(&mut self, _params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.envelope = 0.0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let attack = self.coefficient(params[params::ATTACK] as f64);
        let release = self.coefficient(params[params::RELEASE] as f64);
        let threshold = params[params::THRESHOLD] as f64;
        let ratio = params[params::RATIO] as f64;
        let output = Self::output_gain(params[params::OUTPUT] as f64);
        for i in 0..BLOCK {
            let l = left[i];
            let r = right[i];
            let peak = (l.abs() as f64).max(r.abs() as f64);
            let coefficient = if peak > self.envelope { attack } else { release };
            self.envelope += coefficient * (peak - self.envelope);
            let level_db = if self.envelope > 0.0 { 20.0 * math::log10(self.envelope) } else { f64::NEG_INFINITY };
            let reduction = Self::reduction_db(level_db, threshold, ratio);
            let gain = output * math::powf(10.0, -reduction / 20.0);
            left[i] = (l as f64 * gain) as f32;
            right[i] = (r as f64 * gain) as f32;
        }
    }

    fn at_rest(&self) -> bool {
        self.envelope < REST_LEVEL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters(attack: f32, release: f32, threshold: f32, ratio: f32, output: f32) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[params::ATTACK] = attack;
        p[params::RELEASE] = release;
        p[params::THRESHOLD] = threshold;
        p[params::RATIO] = ratio;
        p[params::OUTPUT] = output;
        p
    }

    fn run(rate: f64, p: &[f32; MAX_PARAMS], l: f32, r: f32, blocks: usize) -> (OscairnCompressor, [f32; BLOCK], [f32; BLOCK]) {
        let mut compressor = OscairnCompressor::new(rate);
        let mut memory = [];
        compressor.initialize(p, &mut memory);
        let (mut left, mut right) = ([l; BLOCK], [r; BLOCK]);
        for _ in 0..blocks {
            left = [l; BLOCK];
            right = [r; BLOCK];
            compressor.process(p, 120.0, &mut memory, &mut left, &mut right);
        }
        (compressor, left, right)
    }

    fn assert_finite(left: &[f32; BLOCK], right: &[f32; BLOCK]) {
        assert!(left.iter().chain(right.iter()).all(|x| x.is_finite()));
    }

    #[test]
    fn below_threshold_and_silence_are_transparent_at_every_rate() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let p = parameters(1.0, 10.0, -6.0, 4.0, 0.0);
            let (_, left, right) = run(rate, &p, 0.01, -0.01, 256);
            assert_finite(&left, &right);
            for i in 0..BLOCK {
                assert!((left[i] - 0.01).abs() < 1e-6);
                assert!((right[i] + 0.01).abs() < 1e-6);
            }
            let (compressor, left, right) = run(rate, &p, 0.0, 0.0, 4);
            assert!(compressor.at_rest());
            assert_finite(&left, &right);
            assert!(left.iter().chain(right.iter()).all(|&x| x == 0.0));
        }
        assert_eq!(OscairnCompressor::memory(48000.0), 0);
    }

    #[test]
    fn hot_signal_has_ratio_proportional_gain_reduction() {
        let p2 = parameters(1.0, 10.0, -12.0, 2.0, 0.0);
        let p8 = parameters(1.0, 10.0, -12.0, 8.0, 0.0);
        let (c2, left2, _) = run(48000.0, &p2, 0.5, 0.5, 512);
        let (_, left8, _) = run(48000.0, &p8, 0.5, 0.5, 512);
        assert_finite(&left2, &left8);
        assert!(left2[0] < 0.45, "ratio 2 did not compress: {}", left2[0]);
        assert!(left8[0] < left2[0] * 0.8, "ratio 8 did not compress more: {} versus {}", left8[0], left2[0]);
        let reduction2 = OscairnCompressor::reduction_db(20.0 * math::log10(c2.envelope), -12.0, 2.0);
        let expected = (0.5 * math::powf(10.0, -reduction2 / 20.0)) as f32;
        assert!((left2[0] - expected).abs() < 0.002, "got {}, expected {} (envelope {})", left2[0], expected, c2.envelope);
        assert!((OscairnCompressor::reduction_db(-6.0, -12.0, 2.0) - 3.0).abs() < 1e-9);
        assert!((OscairnCompressor::reduction_db(-6.0, -12.0, 8.0) - 5.25).abs() < 1e-9);
    }

    #[test]
    fn stereo_link_preserves_balance_and_swapping_channels() {
        let p = parameters(1.0, 10.0, -12.0, 4.0, 0.0);
        let (_, left, right) = run(48000.0, &p, 0.25, -0.5, 512);
        let (_, swapped_left, swapped_right) = run(48000.0, &p, -0.5, 0.25, 512);
        for i in 0..BLOCK {
            assert_eq!(left[i], swapped_right[i]);
            assert_eq!(right[i], swapped_left[i]);
        }
        let gain_l = left[0] as f64 / 0.25;
        let gain_r = right[0] as f64 / -0.5;
        assert!((gain_l - gain_r).abs() < 1e-5);
    }

    #[test]
    fn output_level_is_linear_makeup_gain() {
        let p = parameters(1.0, 10.0, -6.0, 4.0, -6.0);
        let (_, left, right) = run(48000.0, &p, 0.01, -0.01, 256);
        let gain = math::powf(10.0, -6.0 / 20.0) as f32;
        for i in 0..BLOCK {
            assert!((left[i] - 0.01 * gain).abs() < 1e-6, "left {} expected {} gain {}", left[i], 0.01 * gain, gain);
            assert!((right[i] + 0.01 * gain).abs() < 1e-6, "right {} expected {}", right[i], -0.01 * gain);
        }
    }

    #[test]
    fn attack_and_release_move_the_envelope_without_nonfinite_output() {
        let p = parameters(1.0, 10.0, -6.0, 4.0, 0.0);
        let mut compressor = OscairnCompressor::new(48000.0);
        let mut memory = [];
        compressor.initialize(&p, &mut memory);
        let (mut left, mut right) = ([0.5; BLOCK], [-0.5; BLOCK]);
        compressor.process(&p, 120.0, &mut memory, &mut left, &mut right);
        assert_finite(&left, &right);
        assert!(compressor.envelope > 0.0 && compressor.envelope < 0.5);
        let mut previous = compressor.envelope;
        for _ in 0..1024 {
            left = [0.0; BLOCK];
            right = [0.0; BLOCK];
            compressor.process(&p, 120.0, &mut memory, &mut left, &mut right);
            assert_finite(&left, &right);
            assert!(compressor.envelope.is_finite() && compressor.envelope <= previous);
            previous = compressor.envelope;
        }
        assert!(compressor.at_rest());
        for rate in [44100.0, 96000.0] {
            let compressor = OscairnCompressor::new(rate);
            let coefficient = compressor.coefficient(1.0);
            assert!(coefficient > 0.0 && coefficient < 1.0);
            assert_eq!(compressor.coefficient(0.0), 1.0);
        }
    }

    #[test]
    fn parameter_extremes_zero_times_and_knee_edges_stay_finite() {
        // Endpoint values are the existing parameter-set-2 ranges in `plugin/src/tables.rs:704-708`.
        let endpoints = [
            (params::ATTACK, [0.0, 1.0, 1.0, 40.0]),
            (params::RELEASE, [0.0, 1.0, 10.0, 680.0]),
            (params::THRESHOLD, [0.0, 1.0, -48.0, -6.0]),
            (params::RATIO, [0.0, 1.0, 1.0, 20.0]),
            (params::OUTPUT, [0.0, 1.0, -90.0, 0.0]),
        ];
        for rate in [44100.0, 96000.0] {
            for (index, values) in endpoints {
                for value in values {
                    let mut p = parameters(8.0, 85.0, -30.0, 3.0, -8.0);
                    p[index] = value;
                    let (compressor, left, right) = run(rate, &p, 1.0, -1.0, 32);
                    assert_finite(&left, &right);
                    assert!(compressor.envelope.is_finite());
                    let (_, left, right) = run(rate, &p, 0.0, 0.0, 4);
                    assert_finite(&left, &right);
                    assert!(left.iter().chain(right.iter()).all(|&x| x == 0.0));
                }
            }
        }
        assert_eq!(OscairnCompressor::reduction_db(-15.0, -12.0, 4.0), 0.0);
        let middle = OscairnCompressor::reduction_db(-12.0, -12.0, 4.0);
        assert!(middle > 0.0 && middle < 2.25);
        assert!((OscairnCompressor::reduction_db(-9.0, -12.0, 4.0) - 2.25).abs() < 1e-9);
        assert_eq!(OscairnCompressor::reduction_db(0.0, -12.0, 1.0), 0.0);
    }
}
