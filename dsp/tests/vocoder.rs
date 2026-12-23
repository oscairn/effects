// SPDX-License-Identifier: AGPL-3.0-or-later
//! The vocoder: what a modulator on the side input does to a carrier, with the neutral and the measured voice.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::vocoder::{params as P, OscairnVocoder, YamahaVocoder};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};
use std::f64::consts::PI;

/// Level bands, no highs beside them, full output, vocoded sound only.
const FLAT: &[f32] = &[0., 0., 40., 340., 0., 0., 0., 63., 0., 127., 0., 127., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.];
const USUAL: &[f32] = &[0., 0., 40., 340., 1., 11000., 64., 0., 0., 127., 0., 96., -4., -4., -4., -4., 0., 0., 4., 8., 12., 12.];
const TOP: &[f32] = &[2., 63., 200., 3000., 0., 16000., 127., -63., 24., 0., 127., 127., 18., 18., 18., 18., 18., 18., 18., 18., 18., 18.];

type Signal<'a> = &'a dyn Fn(usize) -> f64;

fn vocode<K: Kernel>(rate: f64, seconds: f64, p: &Params, carrier: Signal, modulator: Signal) -> Vec<f32> {
    let mut k = K::new(rate);
    k.initialize(p, &mut []);
    let mut out = Vec::new();
    for b in 0..(seconds * rate) as usize / BLOCK {
        let [mut l, m]: [[f32; BLOCK]; 2] = [carrier, modulator].map(|f| std::array::from_fn(|i| f(b * BLOCK + i) as f32));
        let mut r = l;
        k.side(&m, &m);
        k.process(p, 120.0, &mut [], &mut l, &mut r);
        assert_eq!(l.map(f32::to_bits), r.map(f32::to_bits), "a carrier in the middle stays there");
        out.extend(l);
    }
    out
}

fn sine(hz: f64, rate: f64, level: f64) -> impl Fn(usize) -> f64 {
    move |i| level * (2.0 * PI * hz * i as f64 / rate).sin()
}

/// White noise, the same at every call.
fn noise(level: f64) -> impl Fn(usize) -> f64 {
    move |i| {
        let mut x = (i as u64).wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        level * ((x ^ (x >> 31)) as i64 as f64 / i64::MAX as f64)
    }
}

/// The level in the second half of `x` around `hz`, in decibels.
fn band_db(x: &[f32], hz: f64, rate: f64) -> f64 {
    let half = &x[x.len() / 2..];
    let (window, mut sum, mut count) = (2048, 0.0, 0.0);
    for part in half.chunks_exact(window) {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, &v) in part.iter().enumerate() {
            let hann = 0.5 - 0.5 * (2.0 * PI * i as f64 / window as f64).cos();
            let w = 2.0 * PI * hz * i as f64 / rate;
            c += hann * v as f64 * w.cos();
            s += hann * v as f64 * w.sin();
        }
        sum += c * c + s * s;
        count += 1.0;
    }
    10.0 * (sum / count + 1e-30).log10()
}

fn rms_db(x: &[f32]) -> f64 {
    let half = &x[x.len() / 2..];
    10.0 * (half.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / half.len() as f64 + 1e-30).log10()
}

/// Two vowels' formants on a noise carrier: each comes out where its modulator has it, and not where the other has.
fn speaks<K: Kernel>() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let vowels = [[400.0, 2500.0], [820.0, 5500.0]];
        let say = |[a, b]: [f64; 2]| {
            let (a, b) = (sine(a, rate, 0.2), sine(b, rate, 0.2));
            vocode::<K>(rate, 2.0, &params(FLAT), &noise(0.3), &|i| a(i) + b(i))
        };
        let [one, two] = vowels.map(say);
        for (at_one, at_two) in vowels[0].into_iter().zip(vowels[1]) {
            for (own, other, said) in [(at_one, at_two, &one), (at_two, at_one, &two)] {
                let over = band_db(said, own, rate) - band_db(said, other, rate);
                assert!(over > 20.0, "{} at {rate}: {own} Hz is {over} dB over {other} Hz", std::any::type_name::<K>());
            }
        }
    }
}

#[test]
fn the_carrier_takes_the_modulators_spectral_envelope() {
    speaks::<OscairnVocoder>();
    speaks::<YamahaVocoder>();
}

fn needs_both<K: Kernel>() {
    let (sound, nothing) = (noise(0.3), |_: usize| 0.0);
    assert!(rms_db(&vocode::<K>(48000.0, 1.0, &params(FLAT), &sound, &sound)) > -30.0);
    assert!(vocode::<K>(48000.0, 1.0, &params(FLAT), &sound, &nothing).iter().all(|x| x.abs() < 1e-9));
    assert!(vocode::<K>(48000.0, 1.0, &params(FLAT), &nothing, &sound).iter().all(|x| x.abs() < 1e-9));
}

#[test]
fn either_input_alone_is_silence() {
    needs_both::<OscairnVocoder>();
    needs_both::<YamahaVocoder>();
}

#[test]
fn default_mix_passes_dry_carrier_without_modulator() {
    let (sound, nothing) = (noise(0.3), |_: usize| 0.0);
    for out in
        [vocode::<OscairnVocoder>(48000.0, 0.5, &params(USUAL), &sound, &nothing), vocode::<YamahaVocoder>(48000.0, 0.5, &params(USUAL), &sound, &nothing)]
    {
        // Equal-power 50/50 (Mix = 0) passes the dry carrier at -3 dB even before a modulator is wired.
        assert!(rms_db(&out) > -25.0, "expected audible dry carrier, got {} dB", rms_db(&out));
    }
}

/// One band of Formant Shift, and Offset up to where one band lies.
#[test]
fn formants_move_by_the_measured_ratios() {
    for (p, ratio) in [(with(FLAT, &[(P::SHIFT, 1.0)]), 1.475), (with(FLAT, &[(P::SHIFT, -1.0)]), 1.0 / 1.475), (with(FLAT, &[(P::OFFSET, 26.0)]), 1.4753)] {
        let hz = 777.5;
        let out = vocode::<YamahaVocoder>(44100.0, 2.0, &p, &noise(0.3), &sine(hz, 44100.0, 0.2));
        let at = band_db(&out, hz * ratio, 44100.0);
        for off in [1.2, 1.0 / 1.2] {
            assert!(at > band_db(&out, hz * ratio * off, 44100.0) + 3.0, "ratio {ratio} against {off} times that");
        }
        assert!(at > band_db(&out, hz, 44100.0) + 10.0, "ratio {ratio}: the formant stayed");
    }
}

/// The highs of the modulator beside the bands: level squared, two 0.7 high-passes, and the gate the carrier opens.
#[test]
fn the_highs_pass_while_the_carrier_sounds() {
    let p = |gate: f32, hz: f32| with(FLAT, &[(P::GATE, gate), (P::HPF, hz), (P::HPF_LEVEL, 90.0), (P::OUTPUT, 0.0)]);
    let level = 40.0 * (90.0f64 / 127.0).log10();
    let run = |p: Params, carrier: f64| rms_db(&vocode::<YamahaVocoder>(44100.0, 3.0, &p, &sine(300.0, 44100.0, carrier), &sine(6000.0, 44100.0, 0.2)));
    let full = 20.0 * (0.2 / 2f64.sqrt()).log10();
    assert!((run(p(0.0, 0.0), 0.0) - full - level).abs() < 0.05, "through, no gate");
    assert!((run(p(0.0, 6000.0), 0.0) - full - level - 40.0 * 0.7f64.log10()).abs() < 0.05, "at the corner of both high-passes");
    assert!((run(p(1.0, 0.0), 0.2) - full - level).abs() < 0.05, "a loud carrier opens the gate");
    assert!(run(p(1.0, 0.0), 0.02) < -100.0, "a quiet one does not");
}

/// Noise Level: the measured voice whispers with any modulator, the neutral one only where the modulator hisses.
#[test]
fn noise_speaks_for_the_carrier() {
    let p = with(FLAT, &[(P::NOISE, 127.0)]);
    let nothing = |_: usize| 0.0;
    let (voiced, hiss) = (sine(500.0, 48000.0, 0.2), sine(5000.0, 48000.0, 0.2));
    assert!(rms_db(&vocode::<YamahaVocoder>(48000.0, 1.0, &p, &nothing, &voiced)) > -40.0);
    assert!(rms_db(&vocode::<OscairnVocoder>(48000.0, 1.0, &p, &nothing, &hiss)) > -40.0);
    assert!(rms_db(&vocode::<OscairnVocoder>(48000.0, 1.0, &p, &nothing, &voiced)) < -80.0);
}

/// Attack and Release: a burst's envelope is within 1 percent of its end after 4.6 of its time constants, the label
/// over 16.1.
#[test]
fn a_slower_release_rings_longer() {
    let rate = 48000.0;
    let burst = |i: usize| if (i as f64) < 0.5 * rate { noise(0.3)(i) } else { 0.0 };
    let after = |release: f32| {
        let out = vocode::<YamahaVocoder>(rate, 1.2, &with(FLAT, &[(P::RELEASE, release)]), &noise(0.3), &burst);
        out.iter().rposition(|x| x.abs() > 1e-3).unwrap() as f64 / rate - 0.5
    };
    let (short, long) = (after(340.0), after(1700.0));
    assert!(short > 0.02 && short < 0.2 && long > 3.0 * short && long < 0.7, "{short} s, {long} s");
}

#[test]
fn a_modulator_that_is_not_a_number_does_not_stay() {
    let sound = noise(0.3);
    let bad = |i: usize| {
        if i == 100 {
            f64::NAN
        } else if i == 200 {
            f64::INFINITY
        } else {
            sound(i)
        }
    };
    let out = vocode::<YamahaVocoder>(48000.0, 0.5, &params(FLAT), &sound, &bad);
    assert!(out.iter().all(|x| x.is_finite()) && rms_db(&out) > -30.0);
}

/// The common checks play one input; here it is the carrier and the modulator.
struct Both<K>(K);
impl<K: Kernel> Kernel for Both<K> {
    const PARAMS: usize = K::PARAMS;
    fn memory(rate: f64) -> usize {
        K::memory(rate)
    }
    fn new(rate: f64) -> Self {
        Both(K::new(rate))
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.0.initialize(params, memory);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.0.side(left, right);
        self.0.process(params, tempo, memory, left, right);
    }
    fn at_rest(&self) -> bool {
        self.0.at_rest()
    }
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    extremes::<Both<OscairnVocoder>>(TOP);
    extremes::<Both<YamahaVocoder>>(TOP);
}

#[test]
fn silence_stays_silent() {
    silent::<Both<OscairnVocoder>>(USUAL, TOP);
    silent::<Both<YamahaVocoder>>(USUAL, TOP);
}

#[test]
fn moved_parameters_do_not_click() {
    clicks::<Both<OscairnVocoder>>(USUAL, TOP);
    clicks::<Both<YamahaVocoder>>(USUAL, TOP);
}

#[test]
fn the_voice_is_the_same_at_every_rate() {
    for hz in [200.0, 777.5, 5000.0] {
        let level = |rate: f64| {
            let s = sine(hz, rate, 0.1);
            rms_db(&vocode::<YamahaVocoder>(rate, 1.0, &params(FLAT), &s, &s))
        };
        let there = level(44100.0);
        for rate in [48000.0, 96000.0] {
            assert!((level(rate) - there).abs() < 0.5, "{hz} Hz at {rate}: {}, {there} at 44.1 kHz", level(rate));
        }
    }
}
