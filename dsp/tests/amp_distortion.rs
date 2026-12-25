// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's distortion and lo-fi types and its later amplifiers: each neutral and measured model, on one
//! table of settings.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::amp_chain::AmpChain;
use oscairn_effects_dsp::amp_simulator_2::{self, YamahaAmpSimulator2};
use oscairn_effects_dsp::bit_crusher::{self, OscairnBitCrusher, YamahaBitCrusher};
use oscairn_effects_dsp::booster::{self, OscairnBooster, YamahaMiniBooster};
use oscairn_effects_dsp::comp_distortion::{self, OscairnCompDistortion, YamahaCompDistortion};
use oscairn_effects_dsp::high_gain_head::{self, YamahaBritishLegend, YamahaUsHighGain};
use oscairn_effects_dsp::modulated_drive::{self, OscairnModulatedDrive, YamahaNoisy};
use oscairn_effects_dsp::multi_fx::{self, YamahaMultiFx};
use oscairn_effects_dsp::turntable::{self, OscairnTurntable, YamahaDigitalTurntable};
use oscairn_effects_dsp::wave_folder::{self, OscairnWaveFolder, YamahaWaveFolder};
use oscairn_effects_dsp::{Kernel, BLOCK};

/// Ordinary settings of each type, and each parameter's top.
const SIMULATOR: &[f32] = &[9.0, 3.0, 14000.0, 100.0, 63.0];
const SIMULATOR_TOP: &[f32] = &[100.0, 6.0, 20000.0, 100.0, -63.0];
const COMP: &[f32] = &[24.0, 112.0, -34.0, 1.0, 8.0, 85.0, 160.0, 4.0, 2000.0, 0.0, 0.7, 5000.0, 63.0, 63.0];
const COMP_TOP: &[f32] = &[100.0, 127.0, -6.0, 20.0, 40.0, 680.0, 2000.0, 12.0, 10000.0, 12.0, 12.0, 20000.0, 100.0, -63.0];
const CRUSHER: &[f32] = &[38905.9, 14.0, 0.0, 0.0, 0.0, 3626.6, 7.0, 0.96, 0.96, 0.0, 63.0];
/// The hard rounding of silence is half a step, which the DC filter takes a while to settle: soft at the top here.
const CRUSHER_TOP: &[f32] = &[44100.0, 16.0, 0.0, 12.0, 1.0, 44100.0, 16.0, 1.0, 1.0, 12.0, -63.0];
const FOLDER: &[f32] = &[39.5, 1.0, 2.0, 0.0, 27.0, 0.0, 11.0, 9.0, 34.0, -0.5, 0.0, 100.0];
const FOLDER_TOP: &[f32] = &[100.0, 1.0, 1400.0, 100.0, 50.0, 100.0, 15.0, 9.0, 100.0, 20.0, 20.0, 100.0];
const DRIVE: &[f32] = &[15.0, 4000.0, 0.0, 1.0, 20000.0, 1.0, 0.08, 10.0, -10.0, 63.0, 0.63, 19.0, -50.0];
const DRIVE_TOP: &[f32] = &[100.0, 10000.0, 12.0, 12.0, 20000.0, 12.0, 317.62, 10.0, 63.0, 63.0, 39.7025, 100.0, 63.0];
/// Its noise and clicks down: they sound in silence too.
const TURNTABLE: &[f32] = &[0.0, 0.0, 3.0, 0.2, 57.0, 3.0, 8000.0, 1.5, 0.0, 100.0, 5600.0];
const TURNTABLE_TOP: &[f32] = &[5.0, 0.0, 6.0, 39.7025, 100.0, 100.0, 20000.0, 12.0, 0.0, 100.0, 20000.0];
const BOOSTER: &[f32] = &[1000.0, 16.0, 5.0, 0.0, 0.0, 4.5, -10.0];
/// The resonance stops short of where the reference sings by itself.
const BOOSTER_TOP: &[f32] = &[20000.0, 65.0, 20.0, 1.0, 2.0, 24.0, 20.0];
const HEAD: &[f32] = &[4.0, 1.9, 2.6, 5.2, 2.0, 0.6, 4.0, 7.0, 0.0, 0.0, 77.0];
const HEAD_TOP: &[f32] = &[5.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 2.0, 1.0, 127.0];
const LEGEND: &[f32] = &[2.0, 3.6, 0.0, 5.8, 2.0, 3.0, 3.0, 5.4, 6.0, 0.0, 0.0, 53.0];
const LEGEND_TOP: &[f32] = &[2.0, 10.0, 2.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 2.0, 1.0, 127.0];
const CHAIN: &[f32] = &[1.8, 0.0, 0.0, 0.0, 0.1, 5.0, 0.4, 0.0, 1.5, 5.0, 2.0, 7.0, 40.0, 48.0, 93.0];
const CHAIN_TOP: &[f32] = &[10.0, 1.0, 100.0, 2.0, 20.0, 7.0, 10.0, 8.0, 10.0, 10.0, 12.0, 10.0, 127.0, 127.0, 127.0];

/// Runs a check on every model with its settings.
macro_rules! each {
    ($check:ident($($which:ident),+)) => {
        each!(@ $check, YamahaAmpSimulator2, YamahaAmpSimulator2, SIMULATOR, SIMULATOR_TOP, $($which),+);
        each!(@ $check, OscairnCompDistortion, YamahaCompDistortion, COMP, COMP_TOP, $($which),+);
        each!(@ $check, OscairnBitCrusher, YamahaBitCrusher, CRUSHER, CRUSHER_TOP, $($which),+);
        each!(@ $check, OscairnWaveFolder, YamahaWaveFolder, FOLDER, FOLDER_TOP, $($which),+);
        each!(@ $check, OscairnModulatedDrive, YamahaNoisy, DRIVE, DRIVE_TOP, $($which),+);
        each!(@ $check, OscairnTurntable, YamahaDigitalTurntable, TURNTABLE, TURNTABLE_TOP, $($which),+);
        each!(@ $check, OscairnBooster, YamahaMiniBooster, BOOSTER, BOOSTER_TOP, $($which),+);
        each!(@ $check, YamahaUsHighGain, YamahaUsHighGain, HEAD, HEAD_TOP, $($which),+);
        each!(@ $check, YamahaBritishLegend, YamahaBritishLegend, LEGEND, LEGEND_TOP, $($which),+);
        each!(@ $check, YamahaMultiFx, YamahaMultiFx, CHAIN, CHAIN_TOP, $($which),+);
    };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, top) => { $check::<$a>($top); $check::<$b>($top); };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, usual, top) => { $check::<$a>($p, $top); $check::<$b>($p, $top); };
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    each!(extremes(top));
    let hard = with(CRUSHER_TOP, &[(2, 1.0)]);
    extremes::<OscairnBitCrusher>(&hard[..CRUSHER_TOP.len()]);
    extremes::<YamahaBitCrusher>(&hard[..CRUSHER_TOP.len()]);
}

#[test]
fn silence_stays_silent() {
    each!(silent(usual, top));
}

#[test]
fn parameters_move_without_clicks() {
    each!(clicks(usual, top));
}

#[test]
fn the_parameter_counts_are_the_tables() {
    assert_eq!(amp_simulator_2::params::COUNT, SIMULATOR_TOP.len());
    assert_eq!(comp_distortion::params::COUNT, COMP_TOP.len());
    assert_eq!(bit_crusher::params::COUNT, CRUSHER_TOP.len());
    assert_eq!(wave_folder::params::COUNT, FOLDER_TOP.len());
    assert_eq!(modulated_drive::params::COUNT, DRIVE_TOP.len());
    assert_eq!(turntable::params::COUNT, TURNTABLE_TOP.len());
    assert_eq!(booster::params::COUNT, BOOSTER_TOP.len());
    assert_eq!(high_gain_head::params::COUNT, HEAD_TOP.len());
    assert_eq!(YamahaBritishLegend::PARAMS, LEGEND_TOP.len());
    assert_eq!(multi_fx::params::COUNT, CHAIN_TOP.len());
}

#[test]
fn the_measured_models_have_the_references_gains() {
    matches::<YamahaAmpSimulator2>(&[0.0, 1.0, 20000.0, 100.0, 63.0], [-7.57, 0.58, 0.39], 0.3);
    matches::<YamahaAmpSimulator2>(&[6.3, 3.0, 20000.0, 100.0, 63.0], [-1.84, 1.99, -2.74], 0.3);
    matches::<YamahaAmpSimulator2>(&[0.0, 6.0, 20000.0, 100.0, 63.0], [1.81, -2.58, -0.92], 0.3);
    let comp = |low_hz, low, mid, cut| [0.0, 0.0, -6.0, 1.0, 8.0, 85.0, low_hz, low, 2000.0, mid, 1.0, cut, 100.0, 63.0];
    matches::<YamahaCompDistortion>(&comp(160.0, 0.0, 0.0, 20000.0), [17.24, 17.4, 16.69], 0.3);
    matches::<YamahaCompDistortion>(&comp(800.0, 12.0, 0.0, 20000.0), [29.17, 25.76, 17.96], 0.3);
    matches::<YamahaCompDistortion>(&comp(160.0, 0.0, 12.0, 20000.0), [17.43, 24.74, 22.16], 0.3);
    matches::<YamahaCompDistortion>(&comp(160.0, 0.0, 0.0, 2800.0), [17.24, 17.3, 5.67], 0.3);
    matches::<YamahaMiniBooster>(&[3556.559, 0.0, 12.0, 0.0, 1.0, 0.0, 0.0], [12.42, 11.82, -3.79], 0.5);
    matches::<YamahaMiniBooster>(&[1261.915, 0.0, 12.0, 1.0, 1.0, 0.0, 0.0], [0.08, -3.66, 11.63], 0.4);
    matches::<YamahaMultiFx>(&[0.0, 0.0, 0.0, 0.0, 0.1, 4.0, 0.0, 0.0, 5.0, 5.0, 3.0, 0.0, 40.0, 48.0, 127.0], [-23.38, -24.71, -16.85], 0.4);
    matches::<YamahaDigitalTurntable>(&[0.0, 0.0, 3.0, 0.2, 0.0, 0.0, 20000.0, 1.0, 0.0, 100.0, 1000.0], [-0.34, -2.98, -14.51], 0.2);
    matches::<YamahaUsHighGain>(&[0.0, 1.5, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 36.0], [-12.19, -13.8, -14.14], 0.5);
    matches::<YamahaUsHighGain>(&[5.0, 0.5, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 36.0], [-10.82, -4.17, -7.37], 0.5);
    matches::<YamahaUsHighGain>(&[4.0, 0.5, 5.0, 5.0, 10.0, 5.0, 5.0, 0.0, 0.0, 0.0, 127.0], [1.29, 6.81, 8.39], 1.1);
    matches::<YamahaBritishLegend>(&[2.0, 0.5, 0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 40.0], [-40.37, -25.79, -7.34], 0.6);
    matches::<YamahaBritishLegend>(&[0.0, 2.0, 0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 40.0], [-45.37, -36.68, -18.44], 0.6);
}

#[test]
fn the_response_holds_across_rates() {
    for voice in 0..7 {
        holds_across_rates::<YamahaAmpSimulator2>(&with(SIMULATOR, &[(1, voice as f32)]));
    }
    holds_across_rates::<OscairnCompDistortion>(COMP);
    holds_across_rates::<YamahaCompDistortion>(COMP);
    for band in [0.0, 1.0] {
        holds_across_rates::<OscairnBooster>(&with(BOOSTER, &[(3, band)]));
        holds_across_rates::<YamahaMiniBooster>(&with(BOOSTER, &[(3, band)]));
    }
    holds_across_rates::<OscairnTurntable>(TURNTABLE);
    holds_across_rates::<YamahaDigitalTurntable>(TURNTABLE);
    for channel in 0..6 {
        holds_across_rates::<YamahaUsHighGain>(&with(HEAD, &[(0, channel as f32)]));
    }
    for character in [0.0, 2.0] {
        holds_across_rates::<YamahaBritishLegend>(&with(LEGEND, &[(0, character)]));
    }
}

/// Where the two chains have the same settings they sound the same: no compressor, a clean stage and no delay.
#[test]
fn the_full_chain_agrees_with_the_first_one() {
    let first = run::<AmpChain>(44100.0, 0.5, 330.0, 0.1, |_| params(&[0.0, 1.0, 1.8, 0.0, 1.5, 5.0, 1.0, 0.0, 40.0, 48.0, 109.0]));
    let full = run::<YamahaMultiFx>(44100.0, 0.5, 330.0, 0.1, |_| params(&[0.0, 0.0, 0.0, 0.0, 0.1, 4.0, 1.8, 0.0, 1.5, 5.0, 2.0, 0.0, 40.0, 48.0, 109.0]));
    let power = |x: &mut dyn Iterator<Item = f32>| x.map(|v| v as f64 * v as f64).sum::<f64>();
    let off = power(&mut first.iter().zip(&full).skip(8000).map(|(a, b)| a - b)) / power(&mut first.iter().skip(8000).copied());
    assert!(10.0 * off.log10() < -20.0, "{:.1} dB apart", 10.0 * off.log10());
}

/// After `from` changes to `to`, the sound is what it is with `to` from the start.
fn arrives<K: Kernel>(from: Params, to: Params) {
    for rate in [44100.0, 48000.0, 88200.0, 96000.0, 192000.0] {
        let level = |x: Vec<f32>| x[(0.5 * rate) as usize..].iter().map(|v| (v * v) as f64).sum::<f64>().sqrt();
        let direct = level(run::<K>(rate, 0.6, 1000.0, 0.01, |_| to));
        let after = level(run::<K>(rate, 0.6, 1000.0, 0.01, |t| if t < 0.2 { from } else { to }));
        assert!((after / direct - 1.0).abs() < 0.02, "{} {rate}: {after}, {direct} from the start", std::any::type_name::<K>());
    }
}

#[test]
fn an_amplifier_sounds_after_its_channel_changes() {
    for channel in 0..6 {
        arrives::<YamahaUsHighGain>(with(HEAD, &[(0, channel as f32)]), with(HEAD, &[(0, ((channel + 1) % 6) as f32)]));
    }
    for (from, to) in [(0.0, 2.0), (2.0, 0.0)] {
        arrives::<YamahaBritishLegend>(with(LEGEND, &[(0, from)]), with(LEGEND, &[(0, to)]));
    }
}

#[test]
fn the_booster_boosts_after_its_band_changes() {
    for (from, to) in [(0.0, 1.0), (1.0, 0.0)] {
        arrives::<OscairnBooster>(with(BOOSTER, &[(3, from)]), with(BOOSTER, &[(3, to)]));
        arrives::<YamahaMiniBooster>(with(BOOSTER, &[(3, from)]), with(BOOSTER, &[(3, to)]));
    }
}

/// What the delay line held when Delay was switched off is gone when it comes back on.
#[test]
fn the_chains_delay_comes_back_empty() {
    let rate = 48000.0;
    for delay in 1..=10 {
        let [on, off] = [delay as f32, 0.0].map(|d| with(CHAIN, &[(0, 0.0), (5, 0.0), (11, d), (13, 127.0)]));
        let mut k = YamahaMultiFx::new(rate);
        let mut memory = vec![0.0; YamahaMultiFx::memory(rate)];
        k.initialize(&on, &mut memory);
        let mut most = 0.0f32;
        for b in 0..(2.5 * rate) as usize / BLOCK {
            let t = (b * BLOCK) as f64 / rate;
            // Sound for a second, off right after it, on again half a second later.
            let mut l: [f32; BLOCK] = std::array::from_fn(|i| if t < 1.0 { 0.1 * (0.05 * (b * BLOCK + i) as f32).sin() } else { 0.0 });
            let mut r = l;
            k.process(if (1.0..1.5).contains(&t) { &off } else { &on }, 120.0, &mut memory, &mut l, &mut r);
            if t >= 1.5 {
                most = l.iter().chain(&r).fold(most, |a, x| a.max(x.abs()));
            }
        }
        assert!(most < 1e-6, "Delay {delay}: {most}");
    }
}
