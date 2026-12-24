// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Classic Compressor on the Variation bus against the insertion: the same below the threshold, compressing later.
use oscairn_effects_dsp::dynamics::{CompressorA, CompressorAVariation};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};

/// Attack, release, threshold, ratio and output level as the plugin holds them.
fn params(threshold: f32) -> [f32; MAX_PARAMS] {
    let mut p = [0.0; MAX_PARAMS];
    p[..5].copy_from_slice(&[2.0, 85.0, threshold, 8.0, 0.0]);
    p
}

/// RMS of the last second of a 2 s, 440 Hz sine at `level` through the kernel.
fn rms<K: Kernel>(p: &[f32; MAX_PARAMS], level: f64) -> f64 {
    let rate = 44100.0;
    let mut k = K::new(rate);
    k.initialize(p, &mut []);
    let (mut sum, mut n) = (0.0, 0usize);
    for b in 0..2 * 44100 / BLOCK {
        let mut l: [f32; BLOCK] = std::array::from_fn(|i| (level * (2.0 * std::f64::consts::PI * 440.0 * (b * BLOCK + i) as f64 / rate).sin()) as f32);
        let mut r = l;
        k.process(p, 120.0, &mut [], &mut l, &mut r);
        if b * BLOCK >= 44100 {
            sum += l.iter().map(|&x| (x as f64).powi(2)).sum::<f64>();
            n += BLOCK;
        }
    }
    (sum / n as f64).sqrt()
}

#[test]
fn below_the_threshold_the_variation_is_the_insertion() {
    let p = params(-6.0);
    let ratio = rms::<CompressorAVariation>(&p, 0.001) / rms::<CompressorA>(&p, 0.001);
    assert!((ratio - 1.0).abs() < 1e-3, "{ratio}");
}

#[test]
fn the_variation_compresses_later() {
    let p = params(-30.0);
    let loud = 0.5;
    let ins = rms::<CompressorA>(&p, loud);
    let var = rms::<CompressorAVariation>(&p, loud);
    // 4.13 dB less input over the threshold at ratio 8 leaves about 3.6 dB more output.
    let db = 20.0 * (var / ins).log10();
    assert!((2.5..4.5).contains(&db), "{db}");
}
