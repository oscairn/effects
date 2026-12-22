// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Control Filter, Tech Modulation and Comp Distortion Delay types: each one's neutral and measured model, on one
//! table of settings.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::control_filter::{self, OscairnControlFilter, YamahaControlFilter};
use oscairn_effects_dsp::distortion_delay::{self, OscairnCompDistortionDelay, YamahaCompDistortionDelay};
use oscairn_effects_dsp::tech_modulation::{self, OscairnTechModulation, YamahaTechModulation};
use oscairn_effects_dsp::{Kernel, BLOCK};

/// Ordinary settings of the three types, and each parameter's range.
const FILTER: &[f32] = &[0.0, 81.0, 58.0, 0.0, 63.0];
const FILTER_TOP: &[f32] = &[4.0, 127.0, 127.0, 12.0, 63.0];
const TECH: &[f32] = &[64.0, 68.0, 4.0, -17.0, 63.0, 9000.0, 8.8, 20.0, 334.0, 36.0, 9.0, 0.1, 0.0, 0.0];
const TECH_TOP: &[f32] = &[127.0, 127.0, 12.0, 63.0, 8000.0, 20000.0, 12.0, 740.0, 884.0, 63.0, 63.0, 1.0, 0.9, 63.0];
const DISTORTION: &[f32] = &[9.0, 1.0, 3.0, 5.0, 35.0, -6.0, 68.4, 102.5, 102.5, 15.0, 0.8, 40.0, 63.0];
const DISTORTION_TOP: &[f32] = &[100.0, 4.0, 5.0, 10.0, 100.0, -48.0, 1638.3, 1638.3, 1638.3, 63.0, 1.0, 127.0, -63.0];

#[test]
fn the_measured_models_have_the_references_gains() {
    matches::<YamahaControlFilter>(&[0.0, 64.0, 0.0, 0.0, 63.0], [0.0, -0.43, -6.96], 0.1);
    matches::<YamahaControlFilter>(&[1.0, 48.0, 0.0, 0.0, 63.0], [-0.01, -1.56, -16.84], 0.1);
    matches::<YamahaControlFilter>(&[2.0, 96.0, 48.0, 0.0, 63.0], [0.0, 0.1, 2.89], 0.1);
    matches::<YamahaControlFilter>(&[3.0, 96.0, 0.0, 0.0, 63.0], [-70.86, -30.51, -3.93], 0.3);
    matches::<YamahaControlFilter>(&[4.0, 96.0, 0.0, 0.0, 63.0], [-29.43, -9.26, 3.54], 0.2);
    matches::<YamahaControlFilter>(&[0.0, 81.0, 58.0, 0.0, 2.0], [3.01, 3.13, 8.34], 0.1);
    let tech = |low_cut| [64.0, 0.0, 0.0, 63.0, low_cut, 20000.0, 1.0, 0.1, 0.0, 0.0, 0.0, 1.0, 0.0, 63.0];
    matches::<YamahaTechModulation>(&tech(20.0), [3.34, 3.52, 3.52], 0.1);
    matches::<YamahaTechModulation>(&tech(630.0), [-12.78, 2.08, 3.46], 0.1);
    let device = |overdrive, device, speaker, presence| [overdrive, device, speaker, presence, 100.0, -6.0, 100.0, 100.0, 100.0, 0.0, 1.0, 0.0, 63.0];
    matches::<YamahaCompDistortionDelay>(&device(0.0, 0.0, 0.0, 0.0), [1.9, 6.21, 7.02], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(10.0, 1.0, 0.0, 0.0), [8.81, 16.23, 15.5], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(10.0, 2.0, 0.0, 0.0), [4.47, 20.31, 0.25], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(10.0, 3.0, 0.0, 0.0), [23.14, 17.97, 21.99], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(10.0, 4.0, 0.0, 0.0), [0.97, -5.15, 3.86], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(0.0, 0.0, 1.0, 0.0), [-1.21, 8.69, 8.71], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(0.0, 0.0, 3.0, 10.0), [3.25, 9.75, 17.27], 0.2);
    matches::<YamahaCompDistortionDelay>(&device(0.0, 0.0, 2.0, -8.0), [2.78, 0.33, 2.99], 0.2);
}

#[test]
fn the_response_holds_across_rates() {
    for kind in 0..5 {
        // Where neither model's slope runs into the top of the band, which sample rates bend differently.
        let at = |cutoff| with(FILTER, &[(control_filter::params::TYPE, kind as f32), (control_filter::params::CUTOFF, cutoff)]);
        holds_across_rates::<OscairnControlFilter>(&at(96.0));
        holds_across_rates::<YamahaControlFilter>(&at(64.0));
    }
    let still = with(
        TECH,
        &[
            (tech_modulation::params::DEPTH, 0.0),
            (tech_modulation::params::MIX, 63.0),
            (tech_modulation::params::BALANCE, 63.0),
            (tech_modulation::params::FEEDBACK, 0.0),
            (tech_modulation::params::FEEDBACK_OFFSET, 0.0),
        ],
    );
    holds_across_rates::<OscairnTechModulation>(&still);
    holds_across_rates::<YamahaTechModulation>(&still);
    for device in 0..5 {
        for speaker in 0..6 {
            // Without the echoes, which lie apart by whole samples and so comb a little differently at each rate.
            let p = with(
                DISTORTION,
                &[
                    (distortion_delay::params::DEVICE, device as f32),
                    (distortion_delay::params::SPEAKER, speaker as f32),
                    (distortion_delay::params::DELAY_MIX, 0.0),
                ],
            );
            holds_across_rates::<OscairnCompDistortionDelay>(&p);
            holds_across_rates::<YamahaCompDistortionDelay>(&p);
        }
    }
}

#[test]
fn the_modulator_moves_the_sound() {
    // A slow saw at full depth takes a steady sine through every level, silence included.
    fn swing<K: Kernel>() {
        let p = with(TECH, &[(0, 32.0), (1, 127.0), (3, 63.0), (9, 0.0), (10, 0.0), (13, 63.0)]);
        let out = run::<K>(48000.0, 2.5, 1000.0, 0.01, |_| p);
        let peaks: Vec<f32> = out[9600..].chunks(96).map(|c| c.iter().fold(0.0, |a, x| x.abs().max(a))).collect();
        let (low, high) = peaks.iter().fold((f32::MAX, 0.0f32), |(l, h), &x| (l.min(x), h.max(x)));
        assert!(low < 0.2 * high && high > 0.005, "{}: {low} to {high}", std::any::type_name::<K>());
    }
    swing::<OscairnTechModulation>();
    swing::<YamahaTechModulation>();
}

#[test]
fn the_compressor_holds_a_loud_sound() {
    fn step<K: Kernel>() -> f64 {
        let p = with(DISTORTION, &[(0, 0.0), (1, 0.0), (2, 0.0), (5, -30.0), (11, 0.0)]);
        let peak = |level: f64| run::<K>(48000.0, 1.0, 1000.0, level, |_| p)[38400..].iter().fold(0.0f32, |a, x| a.max(x.abs())) as f64;
        20.0 * (peak(0.4) / peak(0.2)).log10()
    }
    // The measured one is a limiter; the neutral one gives a quarter of what goes over.
    let (yamaha, oscairn) = (step::<YamahaCompDistortionDelay>(), step::<OscairnCompDistortionDelay>());
    assert!(yamaha.abs() < 0.3, "{yamaha}");
    assert!((oscairn - 1.5).abs() < 0.5, "{oscairn}");
}

#[test]
fn each_side_hears_the_echo_at_its_time() {
    fn times<K: Kernel>() {
        let p = with(DISTORTION, &[(0, 0.0), (1, 0.0), (2, 0.0), (6, 50.0), (7, 80.0), (9, 0.0), (11, 127.0)]);
        let mut k = K::new(48000.0);
        let mut memory = vec![0.0; K::memory(48000.0)];
        k.initialize(&p, &mut memory);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for b in 0..300 {
            let mut l = [0.0; BLOCK];
            l[0] = if b == 0 { 0.5 } else { 0.0 };
            let mut r = l;
            k.process(&p, 120.0, &mut memory, &mut l, &mut r);
            left.extend(l);
            right.extend(r);
        }
        let largest = |x: &[f32], from: usize| from + x[from..].iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
        let direct = largest(&left[..1000], 0);
        assert!(largest(&left, 1000).abs_diff(direct + 2400) <= 1 && largest(&right, 1000).abs_diff(direct + 3840) <= 1, "{}", std::any::type_name::<K>());
    }
    times::<OscairnCompDistortionDelay>();
    times::<YamahaCompDistortionDelay>();
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    extremes::<OscairnControlFilter>(FILTER_TOP);
    extremes::<YamahaControlFilter>(FILTER_TOP);
    extremes::<OscairnTechModulation>(TECH_TOP);
    extremes::<YamahaTechModulation>(TECH_TOP);
    extremes::<OscairnCompDistortionDelay>(DISTORTION_TOP);
    extremes::<YamahaCompDistortionDelay>(DISTORTION_TOP);
}

#[test]
fn silence_stays_silent() {
    silent::<OscairnControlFilter>(FILTER, FILTER_TOP);
    silent::<YamahaControlFilter>(FILTER, FILTER_TOP);
    silent::<OscairnTechModulation>(TECH, TECH_TOP);
    silent::<YamahaTechModulation>(TECH, TECH_TOP);
    silent::<OscairnCompDistortionDelay>(DISTORTION, DISTORTION_TOP);
    silent::<YamahaCompDistortionDelay>(DISTORTION, DISTORTION_TOP);
}

#[test]
fn parameters_move_without_clicks() {
    clicks::<OscairnControlFilter>(FILTER, FILTER_TOP);
    clicks::<YamahaControlFilter>(FILTER, FILTER_TOP);
    clicks::<OscairnTechModulation>(TECH, TECH_TOP);
    clicks::<YamahaTechModulation>(TECH, TECH_TOP);
    clicks::<OscairnCompDistortionDelay>(DISTORTION, DISTORTION_TOP);
    clicks::<YamahaCompDistortionDelay>(DISTORTION, DISTORTION_TOP);
}

#[test]
fn the_parameter_counts_are_the_tables() {
    assert_eq!(control_filter::params::COUNT, FILTER_TOP.len());
    assert_eq!(tech_modulation::params::COUNT, TECH_TOP.len());
    assert_eq!(distortion_delay::params::COUNT, DISTORTION_TOP.len());
}
