// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Synth Chorus, Pedal Chorus and Dimension types: each one's neutral and measured model, on one table of settings.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::bbd_chorus::*;
use oscairn_effects_dsp::{Kernel, BLOCK};

/// Ordinary settings of the three types, and each parameter's top (the noise stays off: it never rests).
const SYNTH: &[f32] = &[0.0, 0.0, 50.0, 127.0];
const SYNTH_TOP: &[f32] = &[4.0, 0.0, 100.0, 127.0];
const PEDAL: &[f32] = &[64.0, 0.0, 0.0, 127.0];
const PEDAL_TOP: &[f32] = &[127.0, 15.0, 15.0, 127.0];
const DIMENSION: &[f32] = &[0.0, 0.0, 0.0, 127.0, 127.0];
const DIMENSION_TOP: &[f32] = &[6.0, 15.0, 15.0, 127.0, 127.0];

/// Both sides for `seconds` of clicks on the left input, at sample 100 and every 4800 after it.
fn clicked<K: Kernel>(p: &[f32], samples: usize) -> [Vec<f32>; 2] {
    let p = params(p);
    let mut k = K::new(48000.0);
    let mut memory = vec![0.0; K::memory(48000.0)];
    k.initialize(&p, &mut memory);
    let mut out = [Vec::new(), Vec::new()];
    for b in 0..samples / BLOCK {
        let mut l: [f32; BLOCK] = std::array::from_fn(|i| if (b * BLOCK + i) % 4800 == 100 { 1.0 } else { 0.0 });
        let mut r = [0.0; BLOCK];
        k.process(&p, 120.0, &mut memory, &mut l, &mut r);
        out[0].extend(l);
        out[1].extend(r);
    }
    out
}

/// `(sample, left, right)` of the reference at the dry click and the largest of what follows it.
fn answers<K: Kernel>(p: &[f32], reference: &[(usize, f32, f32)]) {
    let [left, right] = clicked::<K>(p, 24000);
    for &(i, l, r) in reference {
        let near = (left[i] - l).abs() < 3e-3 && (right[i] - r).abs() < 3e-3;
        assert!(near, "{} {p:?} sample {i}: {}, {}; measured {l}, {r}", std::any::type_name::<K>(), left[i], right[i]);
    }
}

#[test]
#[rustfmt::skip]
fn the_measured_models_answer_a_click_as_the_references_do() {
    answers::<RolandJuno106Chorus>(&[0.0, 0.0, 50.0, 127.0], &[(100, 0.9998, 0.0), (177, 0.1542, 0.0), (366, -0.0012, 0.1511), (9815, 0.1512, 0.0), (9928, -0.0016, 0.1627), (19454, 0.1544, 0.0), (19489, -0.0022, 0.1535)]);
    answers::<RolandJuno106Chorus>(&[2.0, 0.0, 50.0, 127.0], &[(263, 0.1542, 0.1542), (9865, 0.16, 0.16), (19470, 0.153, 0.153)]);
    answers::<RolandJuno106Chorus>(&[3.0, 0.0, 50.0, 127.0], &[(158, 0.1637, 0.0), (370, -0.0011, 0.1507), (9823, 0.1566, 0.0), (9907, -0.0018, 0.1514), (19443, 0.0, 0.1567), (19487, 0.1537, -0.0021)]);
    answers::<RolandCe1>(&[64.0, 6.0, -9.0, 127.0], &[(100, 0.4354, 0.0), (103, 0.0954, 0.0), (182, 0.0033, 0.347), (195, 0.0023, 0.0237), (9858, 0.0004, 0.3812), (19516, 0.0001, 0.3894)]);
    answers::<RolandCe1>(&[127.0, 0.0, 0.0, 127.0], &[(100, 0.9999, 0.0), (181, 0.0, 0.5368), (194, 0.0, -0.023), (9913, 0.0, 0.6339), (19405, 0.0, 0.5453)]);
    answers::<RolandSdd320>(&[0.0, 0.0, 0.0, 127.0, 127.0], &[(100, 0.9999, 0.0), (652, -0.1048, 0.3604), (667, 0.0078, -0.0196), (10233, -0.1037, 0.3615), (19814, -0.1026, 0.3627)]);
    answers::<RolandSdd320>(&[2.0, -6.0, 8.0, 64.0, 90.0], &[(100, 1.3374, 0.0), (103, -0.1068, 0.0), (603, -0.0472, 0.1603), (10155, -0.0443, 0.1501), (19708, -0.0386, 0.1457)]);
    answers::<RolandSdd320>(&[6.0, 0.0, 0.0, 127.0, 127.0], &[(604, -0.3087, 0.3665), (617, 0.0267, -0.0176), (10156, -0.3125, 0.3652), (19708, -0.3163, 0.3639)]);
}

#[test]
fn the_sweep_moves_the_echo() {
    // Where the wet click lands after each dry one, over a second.
    fn sweeps<K: Kernel>(p: &[f32], least: usize) {
        let [l, r] = clicked::<K>(p, 48000);
        let largest = |from: usize| (from + 20..from + 1500).max_by(|&a, &b| (l[a].abs() + r[a].abs()).total_cmp(&(l[b].abs() + r[b].abs()))).unwrap() - from;
        let at: Vec<usize> = (0..9).map(|k| largest(100 + 4800 * k)).collect();
        let span = at.iter().max().unwrap() - at.iter().min().unwrap();
        assert!(span > least, "{} {p:?}: {at:?}", std::any::type_name::<K>());
    }
    for mode in [0.0, 1.0, 3.0, 4.0] {
        sweeps::<OscairnSynthChorus>(&with(SYNTH, &[(0, mode)])[..4], 40);
    }
    sweeps::<OscairnPedalChorus>(PEDAL, 40);
    sweeps::<RolandCe1>(PEDAL, 40);
    for mode in 0..7 {
        sweeps::<OscairnDimensionChorus>(&with(DIMENSION, &[(0, mode as f32)])[..5], 20);
        sweeps::<RolandSdd320>(&with(DIMENSION, &[(0, mode as f32)])[..5], 20);
    }
}

#[test]
fn the_noise_is_the_references_and_keeps_the_kernel_awake() {
    let rms = |rate: f64| {
        let p = with(SYNTH, &[(synth_params::NOISE, 127.0), (synth_params::BALANCE, 100.0)]);
        let out = run::<RolandJuno106Chorus>(rate, 1.05, 100.0, 0.0, |_| p);
        10.0 * (out.iter().map(|x| (x * x) as f64).sum::<f64>() / out.len() as f64).log10()
    };
    // The left side over the same time from the start, as the reference measured it at 44.1 and 48 kHz.
    let (a, b) = (rms(44100.0), rms(48000.0));
    assert!((a + 24.84).abs() < 0.3 && (b + 24.80).abs() < 0.3, "{a}, {b} dB");
    let mut k = RolandJuno106Chorus::new(48000.0);
    let (p, mut memory) = (with(SYNTH, &[(synth_params::NOISE, 1.0)]), vec![0.0; RolandJuno106Chorus::memory(48000.0)]);
    k.initialize(&p, &mut memory);
    k.process(&p, 120.0, &mut memory, &mut [0.0; BLOCK], &mut [0.0; BLOCK]);
    assert!(!k.at_rest());
}

macro_rules! every {
    ($check:ident, $($ordinary:ident)?) => {
        every!(@ $check, $($ordinary)?, OscairnSynthChorus RolandJuno106Chorus: SYNTH SYNTH_TOP);
        every!(@ $check, $($ordinary)?, OscairnPedalChorus RolandCe1: PEDAL PEDAL_TOP);
        every!(@ $check, $($ordinary)?, OscairnDimensionChorus RolandSdd320: DIMENSION DIMENSION_TOP);
    };
    (@ $check:ident, , $a:ident $b:ident: $p:ident $top:ident) => { $check::<$a>($top); $check::<$b>($top); };
    (@ $check:ident, $o:ident, $a:ident $b:ident: $p:ident $top:ident) => { $check::<$a>($p, $top); $check::<$b>($p, $top); };
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    every!(extremes,);
}

#[test]
fn silence_stays_silent() {
    every!(silent, ordinary);
}

#[test]
fn parameters_move_without_clicks() {
    every!(clicks, ordinary);
}

#[test]
fn the_tables_have_every_parameter() {
    assert_eq!((synth_params::COUNT, pedal_params::COUNT, dimension_params::COUNT), (SYNTH_TOP.len(), PEDAL_TOP.len(), DIMENSION_TOP.len()));
}
