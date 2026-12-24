// SPDX-License-Identifier: AGPL-3.0-or-later
//! A non-finite input sample is silence to a kernel: the output stays finite, and afterwards it is what the same
//! input with zeros there gives.
use oscairn_effects_dsp::block::Framed;
use oscairn_effects_dsp::delays::LrDelay;
use oscairn_effects_dsp::reverb1::Reverb1;
use oscairn_effects_dsp::reverb2::Reverb2;
use oscairn_effects_dsp::rotary::{self, Rotary};
use oscairn_effects_dsp::vocoder::OscairnVocoder;
use oscairn_effects_dsp::{Kernel, MAX_PARAMS};

const RATE: f64 = 48000.0;
const N: usize = 4096;
const BAD: [f32; 3] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

/// Noise with three samples of each side replaced: by the non-finite ones, or by zeros.
fn input(bad: bool) -> [Vec<f32>; 2] {
    std::array::from_fn(|c| {
        let mut x: Vec<f32> = (0..N).map(|n| ((n * (c + 3)) as f32 * 0.37).sin() * 0.5).collect();
        for (i, v) in BAD.iter().enumerate() {
            x[700 + 37 * i + c] = if bad { *v } else { 0.0 };
        }
        x
    })
}

fn check(name: &str, mut render: impl FnMut([Vec<f32>; 2]) -> [Vec<f32>; 2]) {
    let (got, want) = (render(input(true)), render(input(false)));
    assert!(want.iter().flatten().any(|x| *x != 0.0), "{name}: silent");
    assert!(got.iter().flatten().all(|x| x.is_finite()), "{name}: non-finite output");
    assert_eq!(got, want, "{name}");
}

fn framed<K: Kernel>(params: &[(usize, f32)], side: bool, [mut l, mut r]: [Vec<f32>; 2]) -> [Vec<f32>; 2] {
    let mut table = [0.0; MAX_PARAMS];
    for &(i, v) in params {
        table[i] = v;
    }
    let mut memory = vec![0.0; K::memory(RATE)];
    let mut fx = Framed::<K>::new(RATE, table);
    fx.initialize(&mut memory);
    let (sl, sr) = (l.clone(), r.clone());
    for at in (0..N).step_by(37) {
        let to = (at + 37).min(N);
        fx.run(120.0, &mut memory, side.then_some([&sl[at..to], &sr[at..to]]), &mut l[at..to], &mut r[at..to]);
    }
    assert!(fx.tail(), "the kernel still sounds");
    [l, r]
}

#[test]
fn a_non_finite_input_sample_is_silence() {
    // Reverb 1: Pre-Delay, Size, Decay Time, High Cut, Mix. Reverb 2: Pre-Delay, Mix.
    check("Reverb 1", |x| framed::<Reverb1>(&[(0, -8.0), (2, 0.5), (3, 1.0), (8, 70.0), (9, 0.5)], false, x));
    check("Reverb 2", |x| framed::<Reverb2>(&[(0, -8.0), (2, 0.75), (9, 0.5)], false, x));
    let mut delay = Vec::from([(0usize, 0.0f32); 0]);
    delay.extend((0..LrDelay::PARAMS).map(|i| (i, 10.0)));
    check("Delay LR", |x| framed::<LrDelay>(&delay, false, x));
    let half: Vec<(usize, f32)> = (0..OscairnVocoder::PARAMS).map(|i| (i, 0.5)).collect();
    check("Vocoder, both inputs", |x| framed::<OscairnVocoder>(&half, true, x));
}

#[test]
fn a_non_finite_input_sample_is_silence_to_the_rotary() {
    let mut p = [0.0; MAX_PARAMS];
    for (i, v) in [
        (rotary::SPEED, 2.0),
        (rotary::HORN_LEVEL, 0.8),
        (rotary::DRUM_LEVEL, 0.8),
        (rotary::HORN_FAST, 6.0),
        (rotary::DRUM_FAST, 5.0),
        (rotary::CROSSOVER, 800.0),
        (rotary::MIC_DISTANCE, 0.42),
        (rotary::TONE, 0.5),
        (rotary::MIX, 0.5),
    ] {
        p[i] = v;
    }
    check("Rotary", |[mut l, mut r]| {
        let mut memory = vec![0.0; Rotary::memory(RATE)];
        let mut rotary = Rotary::new(RATE);
        rotary.clear(&mut memory);
        rotary.run(&p, &mut memory, &mut l, &mut r);
        [l, r]
    });
}
