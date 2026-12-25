// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ring modulators, Auto Synth, the spirals and the control sweeps: each neutral and measured model, on one table of
//! settings.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::auto_synth::{self, OscairnAutoSynth, YamahaAutoSynth};
use oscairn_effects_dsp::control_sweep::{YamahaControlFlanger, YamahaControlPhaser};
use oscairn_effects_dsp::envelope_ring::{self, OscairnEnvelopeRing, YamahaEnvelopeRing};
use oscairn_effects_dsp::flanger::VcmFlanger;
use oscairn_effects_dsp::phaser::VcmPhaserStereo;
use oscairn_effects_dsp::ring_modulator::{self, OscairnDynamicRingModulator, OscairnRingModulator, YamahaDynamicRingModulator, YamahaRingModulator};
use oscairn_effects_dsp::spiral::{
    self, OscairnSpiralFlanger, OscairnSpiralPhaser, YamahaSpiralFlanger, YamahaSpiralPhaser, YamahaTempoSpiralFlanger, YamahaTempoSpiralPhaser,
};
use oscairn_effects_dsp::Kernel;
use std::f64::consts::PI;

/// Ordinary settings of each type, and each parameter's top.
const RING: &[f32] = &[0.0, 0.0, 20.0, 1.0, 20.0, 20000.0, 250.0, 0.0, 4000.0, 0.0, 0.0];
/// The depth short of its top: the measured LFO shifts the time, so a jump of the whole depth is a chirp.
const RING_TOP: &[f32] = &[58.0, 1.0, 40.0, 39.7, 8000.0, 20000.0, 2000.0, 12.0, 16000.0, 12.0, 63.0];
const DYNAMIC: &[f32] = &[62.0, 33.0, 20.0, 20000.0, 0.3, 282.0, 0.0, 0.0, 0.0, 250.0, 0.0, 4000.0, 0.0, 0.0];
/// The longest release takes half a minute to die away.
const DYNAMIC_TOP: &[f32] = &[127.0, 127.0, 8000.0, 20000.0, 227.0, 1500.0, 127.0, 1.0, 127.0, 2000.0, 12.0, 16000.0, 12.0, 63.0];
const ENVELOPE: &[f32] = &[43.0, 43.0, 56.0, 40.0, 100.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
/// The decay at half: with Restart off a longer one outlasts the check.
const ENVELOPE_TOP: &[f32] = &[100.0, 50.0, 100.0, 2000.0, 100.0, 100.0, 100.0, 100.0, 6.0, 1.0, 1.0, 1.0];
const SYNTH: &[f32] = &[40.0, 0.0, 64.0, 0.0, 20.0, 20000.0, 180.0, 10.0, 64.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// The feedback at half: with more of it the echoes outlast the check.
const SYNTH_TOP: &[f32] = &[127.0, 3.0, 127.0, 63.0, 8000.0, 20000.0, 370.0, 884.0, 127.0, 127.0, 31.0, 0.0, 127.0, 3.0, 127.0, 1.0];
const SPIRAL: &[f32] = &[0.5, 60.0, 96.0, 0.0, 1.0, 0.0, 0.0, 12.0, 0.0, 0.0];
/// The feedback short of its top, where the lowest combs ring for minutes.
const SPIRAL_TOP: &[f32] = &[39.7, 127.0, 64.0, 2.0, 12.0, 2.0, 1.0, 62.0, 14.0, 63.0];
const TEMPO: &[f32] = &[11.0, 60.0, 96.0, 0.0, 1.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0];
const TEMPO_TOP: &[f32] = &[19.0, 127.0, 64.0, 2.0, 12.0, 2.0, 1.0, 62.0, 14.0, 63.0, 1.0];
const FLANGER: &[f32] = &[64.0, 0.0, 127.0, 72.0, 1.0, 0.0, 64.0];
const FLANGER_TOP: &[f32] = &[127.0, 127.0, 127.0, 127.0, 3.0, 127.0, 127.0];
const PHASER: &[f32] = &[64.0, 0.0, 127.0, 78.0, 1.0, 1.0, 0.0, 64.0];
const PHASER_TOP: &[f32] = &[127.0, 127.0, 127.0, 127.0, 3.0, 2.0, 127.0, 127.0];

/// Runs a check on every model with its settings.
macro_rules! each {
    ($check:ident($($which:ident),+)) => {
        each!(@ $check, OscairnRingModulator, YamahaRingModulator, RING, RING_TOP, $($which),+);
        each!(@ $check, OscairnDynamicRingModulator, YamahaDynamicRingModulator, DYNAMIC, DYNAMIC_TOP, $($which),+);
        each!(@ $check, OscairnEnvelopeRing, YamahaEnvelopeRing, ENVELOPE, ENVELOPE_TOP, $($which),+);
        each!(@ $check, OscairnAutoSynth, YamahaAutoSynth, SYNTH, SYNTH_TOP, $($which),+);
        each!(@ $check, OscairnSpiralFlanger, YamahaSpiralFlanger, SPIRAL, SPIRAL_TOP, $($which),+);
        each!(@ $check, OscairnSpiralPhaser, YamahaSpiralPhaser, SPIRAL, SPIRAL_TOP, $($which),+);
        each!(@ $check, YamahaTempoSpiralFlanger, YamahaTempoSpiralPhaser, TEMPO, TEMPO_TOP, $($which),+);
        each!(@ $check, YamahaControlFlanger, YamahaControlFlanger, FLANGER, FLANGER_TOP, $($which),+);
        each!(@ $check, YamahaControlPhaser, YamahaControlPhaser, PHASER, PHASER_TOP, $($which),+);
    };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, top) => { $check::<$a>($top); $check::<$b>($top); };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, usual, top) => { $check::<$a>($p, $top); $check::<$b>($p, $top); };
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    each!(extremes(top));
    let deep = with(RING_TOP, &[(2, 127.0)]);
    extremes::<OscairnRingModulator>(&deep[..RING_TOP.len()]);
    extremes::<YamahaRingModulator>(&deep[..RING_TOP.len()]);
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
    assert_eq!(ring_modulator::params::COUNT, RING_TOP.len());
    assert_eq!(ring_modulator::dynamic_ring_params::COUNT, DYNAMIC_TOP.len());
    assert_eq!(envelope_ring::params::COUNT, ENVELOPE_TOP.len());
    assert_eq!(auto_synth::params::COUNT, SYNTH_TOP.len());
    assert_eq!(YamahaSpiralFlanger::PARAMS, SPIRAL_TOP.len());
    assert_eq!(spiral::params::COUNT, TEMPO_TOP.len());
    assert_eq!(YamahaControlFlanger::PARAMS, FLANGER_TOP.len());
    assert_eq!(YamahaControlPhaser::PARAMS, PHASER_TOP.len());
}

/// How strong `hz` is in `x`, at 48 kHz.
fn line(x: &[f32], hz: f64) -> f64 {
    let (mut c, mut s, n) = (0.0, 0.0, x.len() as f64);
    for (i, &v) in x.iter().enumerate() {
        let w = 2.0 * PI * hz * i as f64 / 48000.0;
        let window = 1.0 - (2.0 * PI * i as f64 / n).cos();
        c += window * v as f64 * w.cos();
        s += window * v as f64 * w.sin();
    }
    2.0 * c.hypot(s) / n
}

/// The strongest line between `from` and `to`, to 5 Hz.
fn peak(x: &[f32], from: usize, to: usize) -> f64 {
    (from..to).step_by(5).map(|hz| (line(x, hz as f64), hz as f64)).fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a }).1
}

fn a_ring_leaves_only_sum_and_difference<K: Kernel>(p: &[f32], carrier: f64) {
    let out = run::<K>(48000.0, 1.0, 3000.0, 0.1, |_| params(p));
    let tail = &out[24000..];
    let [low, own, high] = [3000.0 - carrier, 3000.0, 3000.0 + carrier].map(|hz| line(tail, hz));
    assert!(low > 0.02 && high > 0.02 && own < 0.05 * low, "{}: {low} {own} {high}", std::any::type_name::<K>());
}

#[test]
fn the_ring_modulators_multiply() {
    let ring = with(RING, &[(2, 0.0), (10, 63.0)]);
    a_ring_leaves_only_sum_and_difference::<OscairnRingModulator>(&ring[..RING.len()], 440.0);
    a_ring_leaves_only_sum_and_difference::<YamahaRingModulator>(&ring[..RING.len()], 440.0);
    let envelope = with(ENVELOPE, &[(2, 0.0), (3, 500.0)]);
    a_ring_leaves_only_sum_and_difference::<OscairnEnvelopeRing>(&envelope[..ENVELOPE.len()], 500.0);
    a_ring_leaves_only_sum_and_difference::<YamahaEnvelopeRing>(&envelope[..ENVELOPE.len()], 500.0);
}

/// The upper line of the envelope ring modulator climbs with a riser, and falls with its depth turned over.
#[test]
fn the_envelope_bends_the_speed() {
    fn check<K: Kernel>() {
        for (depth, up) in [(100.0, true), (-100.0, false)] {
            let out = run::<K>(48000.0, 2.0, 5000.0, 0.1, |_| with(ENVELOPE, &[(0, 50.0), (2, depth), (3, 500.0), (9, 1.0)]));
            let [early, late] = [4800, 48000].map(|at| peak(&out[at..at + 4800], 5020, 9000));
            assert!(if up { late > early + 50.0 } else { late < early - 50.0 }, "{} {depth}: {early} Hz, then {late}", std::any::type_name::<K>());
        }
    }
    check::<OscairnEnvelopeRing>();
    check::<YamahaEnvelopeRing>();
}

/// With nothing moving the line, Auto Synth hands the sound on.
#[test]
fn auto_synth_stands_still_without_depth() {
    let still = with(SYNTH, &[(2, 0.0), (8, 0.0)]);
    assert!(gain_db::<YamahaAutoSynth>(44100.0, 1000.0, still).abs() < 0.1);
    assert!(gain_db::<OscairnAutoSynth>(44100.0, 1000.0, still).abs() < 0.1);
}

/// At Speed 0 a saw stands where it jumps, and is heard all the same.
#[test]
fn auto_synth_sounds_at_speed_0() {
    for wave in 0..4 {
        let p = with(SYNTH, &[(0, 0.0), (1, wave as f32), (2, 0.0), (8, 0.0)]);
        assert!(gain_db::<YamahaAutoSynth>(44100.0, 1000.0, p).abs() < 0.1, "{wave}");
        assert!(gain_db::<OscairnAutoSynth>(44100.0, 1000.0, p).abs() < 0.1, "{wave}");
    }
}

/// An octave on, a spiral is where it was: the level of a sine goes round once a second at 1 Hz.
#[test]
fn a_spiral_returns_every_octave() {
    fn check<K: Kernel>(up: &[f32], down: &[f32]) {
        for p in [up, down] {
            let out = run::<K>(48000.0, 6.0, 700.0, 0.1, |_| params(p));
            let level: Vec<f64> = out.chunks(2400).map(|c| c.iter().map(|v| (v * v) as f64).sum::<f64>().sqrt()).collect();
            let (mut most, mut moved) = (0.0f64, 0.0f64);
            for i in 60..100 {
                most = most.max((level[i] / level[i + 20] - 1.0).abs());
                moved = moved.max((level[i] / level[i + 7] - 1.0).abs());
            }
            assert!(most < 0.03 && moved > 0.05, "{}: {most} off after a turn, {moved} within one", std::any::type_name::<K>());
        }
    }
    let [up, down] = [1.0, -1.0].map(|hz| with(SPIRAL, &[(0, hz)]));
    check::<OscairnSpiralFlanger>(&up, &down);
    check::<YamahaSpiralFlanger>(&up, &down);
    check::<OscairnSpiralPhaser>(&up, &down);
    check::<YamahaSpiralPhaser>(&up, &down);
    // Half a second a quarter note at 120 BPM: a half note is one.
    let [up, down] = [0.0, 1.0].map(|way| with(TEMPO, &[(0, 14.0), (10, way)]));
    check::<YamahaTempoSpiralFlanger>(&up, &down);
    check::<YamahaTempoSpiralPhaser>(&up, &down);
}

/// Full feedback at the lowest and the highest offset stays in bounds, moving or not.
#[test]
fn full_feedback_is_stable() {
    fn check<K: Kernel>() {
        for (offset, speed) in [(0.0, 0.0), (0.0, 39.7), (127.0, 0.0), (127.0, -39.7)] {
            let out = run::<K>(44100.0, 10.0, 80.0, 1.0, |_| with(SPIRAL, &[(0, speed), (1, offset), (2, 127.0), (9, 63.0)]));
            assert!(out.iter().all(|x| x.abs() < 20.0), "{} {offset} {speed}", std::any::type_name::<K>());
        }
    }
    check::<OscairnSpiralFlanger>();
    check::<YamahaSpiralFlanger>();
    check::<OscairnSpiralPhaser>();
    check::<YamahaSpiralPhaser>();
}

/// A new wave of Auto Synth's fades in, also the second one after a while.
#[test]
fn auto_synth_takes_every_new_wave() {
    fn check<K: Kernel>() {
        let settled = |x: &[f32]| x[x.len() - 4800..].iter().map(|v| (v * v) as f64).sum::<f64>();
        // A saw at one speed bends a sine to one pitch, a triangle to two: the same run with and without the way there.
        let direct = run::<K>(48000.0, 2.0, 100.0, 0.1, |_| with(SYNTH, &[(1, 2.0)]));
        let after = run::<K>(48000.0, 2.0, 100.0, 0.1, |t| {
            with(
                SYNTH,
                &[(
                    1,
                    if t < 0.3 {
                        3.0
                    } else if t < 0.6 {
                        0.0
                    } else {
                        2.0
                    },
                )],
            )
        });
        let off: Vec<f32> = direct.iter().zip(&after).map(|(a, b)| a - b).collect();
        assert!(settled(&off) < 1e-6 * settled(&direct), "{}", std::any::type_name::<K>());
    }
    check::<OscairnAutoSynth>();
    check::<YamahaAutoSynth>();
}

/// The control moves the VCM models' standing sweep between the two ends.
#[test]
fn a_control_is_a_place_between_its_ends() {
    let vcm = |manual: f32| run::<VcmFlanger>(48000.0, 0.5, 330.0, 0.1, |_| params(&[0.0, manual, 0.0, 72.0, 1.0, 0.0, 64.0]));
    let phaser = |manual: f32| run::<VcmPhaserStereo>(48000.0, 0.5, 330.0, 0.1, |_| params(&[0.0, manual, 0.0, 78.0, 1.0, 1.0, 0.0, 64.0]));
    for (range, manual) in [([0.0, 32.0, 96.0], 32.0), ([127.0, 32.0, 96.0], 96.0), ([127.0, 96.0, 32.0], 96.0)] {
        let set = [(0, range[0]), (1, range[1]), (2, range[2])];
        assert_eq!(run::<YamahaControlFlanger>(48000.0, 0.5, 330.0, 0.1, |_| with(FLANGER, &set)), vcm(manual));
        assert_eq!(run::<YamahaControlPhaser>(48000.0, 0.5, 330.0, 0.1, |_| with(PHASER, &set)), phaser(manual));
    }
}
