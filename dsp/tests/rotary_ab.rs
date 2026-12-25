// SPDX-License-Identifier: AGPL-3.0-or-later
//! Measured models for Yamaha Rotary Speaker 1 (type 06 20, index 5) and Rotary Speaker 2 (type 06 30, index 6)
//! checked against their measured characteristics (oscairn/effects#14): bands, speeds, AM/Doppler depths,
//! drum stereo vs mono, RS2 tone shelf, and RS2 even-harmonic drive.
mod common;
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use std::f64::consts::PI;

const RATE: f64 = 44100.0;
const AMP: f64 = 0.109;

fn params_for(model_idx: usize, defaults: [f32; 9]) -> [f32; MAX_PARAMS] {
    let mut p = [0.0f32; MAX_PARAMS];
    p[MODEL] = model_idx as f32;
    p[SPEED] = 2.0;
    p[HORN_LEVEL] = 0.8;
    p[DRUM_LEVEL] = 0.8;
    p[HORN_SLOW..(HORN_SLOW + 9)].copy_from_slice(&defaults);
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 0.42;
    p[MIC_ANGLE] = 90.0;
    p[TONE] = 0.5;
    p[MIX] = 1.0;
    p[OUTPUT] = 0.0;
    p[DRIVE] = 0.0;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    p[NOISE] = NOISE_OFF_DB;
    p
}

fn rs1_params() -> [f32; MAX_PARAMS] {
    params_for(5, [1.09, 7.4, 0.0374 * 14.0, 0.0364 * 14.0, 0.8, 6.73, 2.901, 2.754, 800.0])
}

fn rs2_params() -> [f32; MAX_PARAMS] {
    params_for(6, [46.1 / 60.0, 413.8 / 60.0, 0.55, 0.65, 45.4 / 60.0, 373.5 / 60.0, 6.0, 3.8, 600.0])
}

fn render(model_idx: usize, p: &[f32; MAX_PARAMS], seconds: f64, input: impl Fn(f64) -> f64) -> [Vec<f32>; 2] {
    let mut r = Rotary::new(RATE);
    r.set_model(common::shipped(model_idx));
    let mut mem = vec![0.0f32; Rotary::memory(RATE)];
    r.clear(&mut mem);
    let blocks = (RATE * seconds) as usize / 64;
    let mut out = [Vec::with_capacity(blocks * 64), Vec::with_capacity(blocks * 64)];
    let (mut l, mut ri) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    for b in 0..blocks {
        for i in 0..64 {
            let s = input((b * 64 + i) as f64 / RATE) as f32;
            l[i] = s;
            ri[i] = s;
        }
        r.run(p, &mut mem, &mut l, &mut ri);
        out[0].extend_from_slice(&l);
        out[1].extend_from_slice(&ri);
    }
    out
}

fn band_db(model_idx: usize, p: &[f32; MAX_PARAMS], hz: f64) -> f64 {
    let out = render(model_idx, p, 2.5, |t| AMP * (2.0 * PI * hz * t).sin());
    let skip = (1.0 * RATE) as usize;
    let wet_p: f64 =
        out[0][skip..].iter().zip(&out[1][skip..]).map(|(&l, &r)| (l as f64).powi(2) + (r as f64).powi(2)).sum::<f64>() / (2 * (out[0].len() - skip)) as f64;
    let dry_p = 0.5 * AMP * AMP;
    10.0 * (wet_p / dry_p).max(1e-12).log10()
}

fn harmonics_db(x: &[f32], f0: f64) -> (f64, Vec<f64>) {
    let skip = (0.5 * RATE) as usize;
    let s = &x[skip..];
    let n = s.len();
    let mut amps = Vec::new();
    for k in 1..=6 {
        let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
        for (i, &v) in s.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
            let ph = 2.0 * PI * (k as f64) * f0 * i as f64 / RATE;
            re += (v as f64) * w * ph.cos();
            im -= (v as f64) * w * ph.sin();
            wsum += w;
        }
        amps.push(2.0 * (re * re + im * im).sqrt() / wsum);
    }
    let thd = amps[1..].iter().map(|a| a * a).sum::<f64>().sqrt() / amps[0].max(1e-12);
    (thd, amps)
}

#[test]
fn rs1_bands_stereo_and_modulation() {
    // Drum alone (balanced reference level is -3 dB below solo-bal=1)
    let mut pd = rs1_params();
    pd[HORN_LEVEL] = 0.0;
    let d125 = band_db(5, &pd, 125.0);
    let d800 = band_db(5, &pd, 800.0);
    let d2500 = band_db(5, &pd, 2500.0);
    assert!((d125 - 2.9).abs() < 2.0, "RS1 drum 125 Hz: {d125:.1} dB (ref ~+2.9 dB at balanced R=H)");
    assert!(d125 - d800 > 5.0 && d125 - d800 < 10.0, "RS1 drum 800 Hz drop: {:.1} dB", d125 - d800);
    assert!(d125 - d2500 > 22.0, "RS1 drum 2500 Hz rolloff: {:.1} dB", d125 - d2500);

    // Horn alone: flat top end from 2 kHz to 8 kHz
    let mut ph = rs1_params();
    ph[DRUM_LEVEL] = 0.0;
    let h315 = band_db(5, &ph, 315.0);
    let h2000 = band_db(5, &ph, 2000.0);
    let h8000 = band_db(5, &ph, 8000.0);
    assert!(h2000 - h315 > 13.0, "RS1 horn HP below crossover: {:.1} dB", h2000 - h315);
    assert!((h8000 - h2000).abs() < 2.5, "RS1 horn stays open at 8 kHz: 2k={h2000:.1}, 8k={h8000:.1}");

    // Drum is stereo at Mic Angle 90 deg (L and R differ audibly)
    let out = render(5, &pd, 2.0, |t| AMP * (2.0 * PI * 110.0 * t).sin());
    let skip = (0.5 * RATE) as usize;
    let l_rms: f64 = (out[0][skip..].iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / (out[0].len() - skip) as f64).sqrt();
    let diff_rms: f64 =
        (out[0][skip..].iter().zip(&out[1][skip..]).map(|(&l, &r)| ((l - r) as f64).powi(2)).sum::<f64>() / (out[0].len() - skip) as f64).sqrt();
    let diff_db = 20.0 * (diff_rms / l_rms.max(1e-12)).log10();
    assert!(diff_db > -20.0, "RS1 drum should be stereo at 90 deg, L-R diff {diff_db:.1} dB");
}

/// Rotary Speaker 2 against tones through the reference at Mic Angle 180 (its most used), Tone 0.5: each rotor alone, its level against
/// the dry tone (dB), the drum's amplitude swing, the tone control's steps, and what Drive adds.
#[test]
fn rs2_follows_the_reference() {
    let mut drum = rs2_params();
    drum[HORN_LEVEL] = 0.0;
    let mut horn = rs2_params();
    horn[DRUM_LEVEL] = 0.0;
    horn[MIC_ANGLE] = 180.0;
    for (rotor, p, hz, want, within) in [
        ("drum", &drum, 110.0, 1.2, 1.5),
        ("drum", &drum, 440.0, -2.5, 1.5),
        ("drum", &drum, 1761.0, -6.8, 1.5),
        ("drum", &drum, 3522.0, -10.7, 1.5),
        ("horn", &horn, 440.0, -12.9, 1.5),
        ("horn", &horn, 881.0, -1.2, 1.5),
        ("horn", &horn, 1761.0, -0.7, 1.5),
        ("horn", &horn, 3522.0, -5.3, 1.5),
        ("horn", &horn, 5283.0, -14.8, 2.5),
    ] {
        let got = band_db(6, p, hz);
        assert!((got - want).abs() < within, "RS2 {rotor} at {hz} Hz: {got:.1} dB (reference {want})");
    }

    // The drum is alike at both microphones and swings by 0.158 of its level at 110 Hz.
    let out = render(6, &drum, 6.0, |t| AMP * (2.0 * PI * 110.0 * t).sin());
    assert_eq!(out[0], out[1]);
    let window = (RATE * 2.0 / 110.0) as usize;
    let env: Vec<f64> = out[0][RATE as usize..].chunks_exact(window).map(|w| w.iter().map(|&x| (x as f64).powi(2)).sum::<f64>().sqrt()).collect();
    let (lo, hi) = env.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &x| (lo.min(x), hi.max(x)));
    let swing = (hi - lo) / (hi + lo);
    assert!((swing - 0.158).abs() < 0.03, "RS2 drum swing {swing:.3} (reference 0.158)");

    // Tone: the steps against Tone 0.5, on the drum.
    for (tone, hz, want) in [(0.0, 550.0, -4.7), (0.0, 1761.0, -10.2), (0.25, 1761.0, -6.4), (0.75, 1761.0, 3.4), (1.0, 1761.0, 4.0), (1.0, 4403.0, 9.8)] {
        let mut p = drum;
        p[TONE] = tone;
        let got = band_db(6, &p, hz) - band_db(6, &drum, hz);
        assert!((got - want).abs() < 0.8, "RS2 Tone {tone} at {hz} Hz: {got:.1} dB (reference {want})");
    }

    // Drive: the 2nd harmonic against the fundamental; the 3rd stays under -65 dB. Through the horn too, whose fundamental its
    // high-pass has taken down, so what is added goes in before the bands.
    for (drive, second) in [(0.0, -42.0), (0.25, -36.6), (0.5, -31.4), (0.75, -27.1), (1.0, -24.6)] {
        let mut p = drum;
        p[DRIVE] = drive;
        let (_, a) = harmonics_db(&render(6, &p, 3.0, |t| AMP * (2.0 * PI * 110.0 * t).sin())[0], 110.0);
        let dbc = |k: usize| 20.0 * (a[k] / a[0]).log10();
        assert!((dbc(1) - second).abs() < 1.0, "RS2 Drive {drive}: 2nd harmonic {:.1} dBc (reference {second})", dbc(1));
        assert!(dbc(2) < -65.0, "RS2 Drive {drive}: 3rd harmonic {:.1} dBc", dbc(2));
    }
    horn[MIC_ANGLE] = 90.0;
    horn[DRIVE] = 0.5;
    let out = render(6, &horn, 3.0, |t| AMP * (2.0 * PI * 440.0 * t).sin());
    // A turning horn spreads a tone over sidebands a rotation apart: their power together.
    let power = |hz: f64| (-8..=8).map(|n| harmonics_db(&out[0], hz + n as f64 * horn[HORN_FAST] as f64).1[0].powi(2)).sum::<f64>();
    let second = 10.0 * (power(880.0) / power(440.0)).log10();
    assert!((second - -16.9).abs() < 3.0, "RS2 horn, Drive 0.5: 2nd harmonic {second:.1} dBc (reference -16.9)");
}
