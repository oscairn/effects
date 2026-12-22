// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the Amp Chain plugin's amplifier types have in common: each type's neutral and measured model, on one table
//! of settings.
use oscairn_effects_dsp::amp_simulator::{self, OscairnAmpSimulator, YamahaAmpSimulator1};
use oscairn_effects_dsp::lead_stack::{self, OscairnLeadStack, YamahaBritishLead};
use oscairn_effects_dsp::scooped_combo::{self, OscairnScoopedCombo, YamahaUsCombo};
use oscairn_effects_dsp::stereo_preamp::{self, OscairnStereoPreamp, YamahaSmallStereo};
use oscairn_effects_dsp::two_channel_combo::{self, OscairnTwoChannelCombo, YamahaBritishCombo};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};
use std::f64::consts::PI;

type Params = [f32; MAX_PARAMS];

/// Ordinary settings of the five types, and each parameter's range.
const SCOOPED: &[f32] = &[0.0, 3.7, 3.0, 7.0, 4.2, 6.0, 2.5, 3.1, 8.5, 1.0, 2.0, 1.0, 80.0];
const SCOOPED_TOP: &[f32] = &[1.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 2.0, 1.0, 127.0];
const TWO_CHANNEL: &[f32] = &[0.0, 3.6, 5.4, 5.0, 6.2, 0.0, 3.0, 2.0, 0.0, 77.0];
const TWO_CHANNEL_TOP: &[f32] = &[1.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 2.0, 1.0, 127.0];
const LEAD: &[f32] = &[0.0, 2.4, 2.0, 2.0, 5.1, 0.9, 0.0, 8.0, 9.0, 2.0, 0.0, 48.0];
const LEAD_TOP: &[f32] = &[2.0, 10.0, 2.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 2.0, 1.0, 127.0];
const PREAMP: &[f32] = &[0.0, 4.0, 6.0, 4.0, 3.4, 1.0, 4.6, 7.3, 2.0, 92.0];
const PREAMP_TOP: &[f32] = &[1.0, 10.0, 10.0, 7.0, 10.0, 8.0, 10.0, 10.0, 12.0, 127.0];
const SIMULATOR: &[f32] = &[18.0, 2.0, 0.0, 10.0, 26.0, 26.0];
const SIMULATOR_TOP: &[f32] = &[100.0, 4.0, 5.0, 10.0, 100.0, 63.0];

fn params(p: &[f32]) -> Params {
    let mut all = [0.0; MAX_PARAMS];
    all[..p.len()].copy_from_slice(p);
    all
}

fn with(p: &[f32], set: &[(usize, f32)]) -> Params {
    let mut p = params(p);
    for &(i, v) in set {
        p[i] = v;
    }
    p
}

/// The left output for `level` times a sine at `hz` on both inputs.
fn run<K: Kernel>(rate: f64, seconds: f64, hz: f64, level: f64, p: impl Fn(f64) -> Params) -> Vec<f32> {
    let mut k = K::new(rate);
    let mut memory = vec![0.0; K::memory(rate)];
    k.initialize(&p(0.0), &mut memory);
    let mut out = Vec::new();
    for b in 0..(seconds * rate) as usize / BLOCK {
        let mut l: [f32; BLOCK] = std::array::from_fn(|i| (level * (2.0 * PI * hz * (b * BLOCK + i) as f64 / rate).sin()) as f32);
        let mut r = l;
        k.process(&p((b * BLOCK) as f64 / rate), 120.0, &mut memory, &mut l, &mut r);
        out.extend(l);
    }
    out
}

/// The gain at `hz` for a quiet sine, its harmonics and hum left out.
fn gain_db<K: Kernel>(rate: f64, hz: f64, p: Params) -> f64 {
    let out = run::<K>(rate, 0.6, hz, 0.0005, |_| p);
    // Whole periods.
    let n = ((0.3 * hz).floor() * rate / hz).round() as usize;
    let tail = &out[out.len() - n..];
    let (mut c, mut s) = (0.0, 0.0);
    for (i, &x) in tail.iter().enumerate() {
        let w = 2.0 * PI * hz * i as f64 / rate;
        c += x as f64 * w.cos();
        s += x as f64 * w.sin();
    }
    20.0 * (2.0 * c.hypot(s) / n as f64 / 0.0005).log10()
}

/// Gains read from the instrument's renders at 100 Hz, 1 kHz and 5 kHz.
fn matches<K: Kernel>(p: &[f32], want: [f64; 3], within: f64) {
    for (hz, want) in [100.0, 1000.0, 5000.0].into_iter().zip(want) {
        let db = gain_db::<K>(44100.0, hz, params(p));
        // The reading from noise is less sure in the lows.
        let within = if hz < 200.0 { 2.0 * within } else { within };
        assert!((db - want).abs() < within, "{} {p:?} {hz} Hz: {db}, measured {want}", std::any::type_name::<K>());
    }
}

#[test]
fn the_measured_models_have_the_instruments_gains() {
    matches::<YamahaUsCombo>(&[0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [6.72, 13.12, 18.46], 0.4);
    matches::<YamahaUsCombo>(&[0.0, 5.0, 10.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [-4.77, 10.36, 18.31], 0.4);
    matches::<YamahaUsCombo>(&[0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 10.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [6.71, 10.2, 6.08], 0.4);
    matches::<YamahaBritishCombo>(&[0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [2.79, 1.1, -0.09], 0.3);
    matches::<YamahaBritishCombo>(&[0.0, 3.0, 0.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [-8.93, -15.15, -17.21], 0.3);
    matches::<YamahaBritishCombo>(&[1.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 80.0], [9.12, 2.66, 12.94], 0.3);
    matches::<YamahaBritishCombo>(&[0.0, 0.0, 5.0, 5.0, 5.0, 7.5, 0.0, 0.0, 0.0, 80.0], [-14.39, -7.38, -16.33], 0.3);
    matches::<YamahaBritishLead>(&[0.0, 3.0, 0.0, 5.0, 5.0, 5.0, 0.0, 5.0, 0.0, 0.0, 0.0, 80.0], [14.38, 20.32, 34.02], 0.8);
    matches::<YamahaBritishLead>(&[0.0, 3.0, 1.0, 2.0, 5.0, 5.0, 0.0, 5.0, 0.0, 0.0, 0.0, 80.0], [5.3, 18.6, 32.86], 0.8);
    matches::<YamahaBritishLead>(&[0.0, 3.0, 2.0, 5.0, 10.0, 5.0, 0.0, 5.0, 0.0, 0.0, 0.0, 80.0], [6.08, 23.09, 34.08], 0.8);
    matches::<YamahaSmallStereo>(&[0.0, 4.0, 6.0, 4.0, 0.0, 0.0, 5.0, 5.0, 3.0, 100.0], [-32.96, -34.94, -26.87], 0.3);
    matches::<YamahaSmallStereo>(&[0.0, 4.0, 6.0, 4.0, 0.0, 6.0, 6.2, 5.0, 0.0, 100.0], [-33.59, -29.72, -24.57], 0.3);
    matches::<YamahaAmpSimulator1>(&[10.0, 2.0, 1.0, 0.0, 50.0, 63.0], [-13.32, 7.76, -13.12], 0.3);
    matches::<YamahaAmpSimulator1>(&[10.0, 2.0, 3.0, 4.0, 50.0, 63.0], [-9.19, 4.1, -10.55], 0.3);
    matches::<YamahaAmpSimulator1>(&[0.0, 1.0, 0.0, 0.0, 50.0, 63.0], [-12.76, -5.49, -6.22], 0.3);
}

#[test]
fn the_neutral_models_are_unity_where_they_say() {
    let flat = |db: f64| assert!(db.abs() < 0.3, "{db}");
    // All controls that shape at rest: Volume 5, output 100.
    flat(gain_db::<OscairnScoopedCombo>(48000.0, 600.0, params(&[0.0, 5.0, 0.0, 0.0, 5.0, 5.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0, 100.0])));
    flat(gain_db::<OscairnTwoChannelCombo>(48000.0, 600.0, params(&[0.0, 5.0, 0.0, 5.0, 5.0, 0.0, 0.0, 0.0, 0.0, 100.0])));
    flat(gain_db::<OscairnAmpSimulator>(48000.0, 1000.0, params(&[0.0, 0.0, 0.0, 0.0, 100.0, 63.0])));
}

fn holds_across_rates<K: Kernel>(p: &[f32]) {
    for hz in [100.0, 1000.0, 5000.0] {
        let db = gain_db::<K>(44100.0, hz, params(p));
        for rate in [48000.0, 96000.0] {
            let there = gain_db::<K>(rate, hz, params(p));
            assert!((there - db).abs() < 1.0, "{} {rate} {hz}: {there}, {db} at 44.1 kHz", std::any::type_name::<K>());
        }
    }
}

#[test]
fn the_response_holds_across_rates() {
    holds_across_rates::<OscairnScoopedCombo>(SCOOPED);
    holds_across_rates::<YamahaUsCombo>(SCOOPED);
    for mode in [0.0, 1.0] {
        let p = with(TWO_CHANNEL, &[(two_channel_combo::params::MODE, mode)]);
        holds_across_rates::<OscairnTwoChannelCombo>(&p);
        holds_across_rates::<YamahaBritishCombo>(&p);
    }
    for character in [0.0, 1.0, 2.0] {
        let p = with(LEAD, &[(lead_stack::params::CHARACTER, character)]);
        holds_across_rates::<OscairnLeadStack>(&p);
        holds_across_rates::<YamahaBritishLead>(&p);
    }
    holds_across_rates::<OscairnStereoPreamp>(PREAMP);
    holds_across_rates::<YamahaSmallStereo>(PREAMP);
    for device in 0..5 {
        for speaker in [0.0, 1.0] {
            // The wet sound alone: against the dry, the oversampled neutral one is as many frames late at any rate.
            let set = [(amp_simulator::params::DEVICE, device as f32), (amp_simulator::params::SPEAKER, speaker), (amp_simulator::params::MIX, 63.0)];
            let p = with(SIMULATOR, &set);
            holds_across_rates::<OscairnAmpSimulator>(&p);
            holds_across_rates::<YamahaAmpSimulator1>(&p);
        }
    }
}

/// Every parameter at its top or at 0, one by one flipped, hit with a loud square wave, then left alone.
fn extremes<K: Kernel>(top: &[f32]) {
    let zero = vec![0.0; top.len()];
    for rate in [44100.0, 96000.0] {
        for (base, other) in [(top, &zero[..]), (&zero[..], top)] {
            for i in 0..=top.len() {
                let flipped = [(i, *other.get(i).unwrap_or(&0.0))];
                let p = with(base, if i < top.len() { &flipped } else { &[] });
                let mut k = K::new(rate);
                let mut memory = vec![0.0; K::memory(rate)];
                k.initialize(&p, &mut memory);
                let mut rested = false;
                for b in 0..(30.0 * rate) as usize / BLOCK {
                    let loud = ((b * BLOCK) as f64) < 0.2 * rate;
                    let mut l = [if !loud {
                        0.0
                    } else if b % 6 < 3 {
                        2.0
                    } else {
                        -2.0
                    }; BLOCK];
                    let mut r = l;
                    k.process(&p, 120.0, &mut memory, &mut l, &mut r);
                    assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 100.0), "{} {p:?}", std::any::type_name::<K>());
                    rested = !loud && k.at_rest();
                    if rested {
                        break;
                    }
                }
                assert!(rested, "{} at {rate} never rests: {:?}", std::any::type_name::<K>(), &p[..top.len()]);
            }
        }
    }
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    extremes::<OscairnScoopedCombo>(SCOOPED_TOP);
    extremes::<YamahaUsCombo>(SCOOPED_TOP);
    extremes::<OscairnTwoChannelCombo>(TWO_CHANNEL_TOP);
    extremes::<YamahaBritishCombo>(TWO_CHANNEL_TOP);
    extremes::<OscairnLeadStack>(LEAD_TOP);
    extremes::<YamahaBritishLead>(LEAD_TOP);
    extremes::<OscairnStereoPreamp>(PREAMP_TOP);
    extremes::<YamahaSmallStereo>(PREAMP_TOP);
    extremes::<OscairnAmpSimulator>(SIMULATOR_TOP);
    extremes::<YamahaAmpSimulator1>(SIMULATOR_TOP);
}

/// Silence in is silence out, from the first frame, and after each switch.
fn silent<K: Kernel>(p: &[f32], top: &[f32]) {
    for (i, &top) in top.iter().enumerate() {
        let out = run::<K>(48000.0, 0.5, 100.0, 0.0, |t| with(p, &[(i, if t < 0.2 { p[i] } else { top })]));
        let most = out.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        assert!(most < 1e-6, "{} parameter {i}: {most}", std::any::type_name::<K>());
    }
}

#[test]
fn silence_stays_silent() {
    silent::<OscairnScoopedCombo>(SCOOPED, SCOOPED_TOP);
    silent::<YamahaUsCombo>(SCOOPED, SCOOPED_TOP);
    silent::<OscairnTwoChannelCombo>(TWO_CHANNEL, TWO_CHANNEL_TOP);
    silent::<YamahaBritishCombo>(TWO_CHANNEL, TWO_CHANNEL_TOP);
    silent::<OscairnLeadStack>(LEAD, LEAD_TOP);
    silent::<YamahaBritishLead>(LEAD, LEAD_TOP);
    silent::<OscairnStereoPreamp>(PREAMP, PREAMP_TOP);
    silent::<YamahaSmallStereo>(PREAMP, PREAMP_TOP);
    silent::<OscairnAmpSimulator>(SIMULATOR, SIMULATOR_TOP);
    silent::<YamahaAmpSimulator1>(SIMULATOR, SIMULATOR_TOP);
}

/// Each parameter jumping between its ordinary setting and its top, against the larger step of the two held still.
fn clicks<K: Kernel>(p: &[f32], top: &[f32]) {
    let largest = |x: &[f32]| x[9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    for (i, &top) in top.iter().enumerate() {
        let (a, b) = (params(p), with(p, &[(i, top)]));
        let still = [a, b].map(|p| largest(&run::<K>(48000.0, 0.6, 100.0, 0.01, |_| p))).into_iter().fold(0.0, f32::max);
        let moving = largest(&run::<K>(48000.0, 1.4, 100.0, 0.01, |t| if (t * 5.0) as i32 % 2 == 0 { a } else { b }));
        assert!(moving < 4.0 * still + 0.003, "{} parameter {i}: {moving}, {still} when still", std::any::type_name::<K>());
    }
}

#[test]
fn parameters_move_without_clicks() {
    clicks::<OscairnScoopedCombo>(SCOOPED, SCOOPED_TOP);
    clicks::<YamahaUsCombo>(SCOOPED, SCOOPED_TOP);
    clicks::<OscairnTwoChannelCombo>(TWO_CHANNEL, TWO_CHANNEL_TOP);
    clicks::<YamahaBritishCombo>(TWO_CHANNEL, TWO_CHANNEL_TOP);
    clicks::<OscairnLeadStack>(LEAD, LEAD_TOP);
    clicks::<YamahaBritishLead>(LEAD, LEAD_TOP);
    clicks::<OscairnStereoPreamp>(PREAMP, PREAMP_TOP);
    clicks::<YamahaSmallStereo>(PREAMP, PREAMP_TOP);
    clicks::<OscairnAmpSimulator>(SIMULATOR, SIMULATOR_TOP);
    clicks::<YamahaAmpSimulator1>(SIMULATOR, SIMULATOR_TOP);
}

#[test]
fn the_simulator_keeps_the_dry_sound_in_place() {
    // Fully dry, each side is its own input, the neutral one's as late as its wet sound.
    fn late<K: Kernel>() -> usize {
        let p = with(SIMULATOR, &[(amp_simulator::params::MIX, -63.0)]);
        let mut k = K::new(48000.0);
        k.initialize(&p, &mut []);
        let mut l = [0.0; BLOCK];
        l[0] = 0.5;
        let mut r = [0.0; BLOCK];
        k.process(&p, 120.0, &mut [], &mut l, &mut r);
        assert!(r.iter().all(|x| x.abs() < 1e-6));
        l.iter().position(|&x| x == 0.5).unwrap()
    }
    assert_eq!(late::<YamahaAmpSimulator1>(), 0);
    assert_eq!(late::<OscairnAmpSimulator>(), 15);
}

#[test]
fn the_parameter_counts_are_the_tables() {
    assert_eq!(scooped_combo::params::COUNT, SCOOPED_TOP.len());
    assert_eq!(two_channel_combo::params::COUNT, TWO_CHANNEL_TOP.len());
    assert_eq!(lead_stack::params::COUNT, LEAD_TOP.len());
    assert_eq!(stereo_preamp::params::COUNT, PREAMP_TOP.len());
    assert_eq!(amp_simulator::params::COUNT, SIMULATOR_TOP.len());
}
