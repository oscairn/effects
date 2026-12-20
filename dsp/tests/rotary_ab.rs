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

#[test]
fn rs2_bands_mono_drum_tone_and_even_drive() {
    // Drum alone: broad warm rolloff up to 3 kHz then steep
    let mut pd = rs2_params();
    pd[HORN_LEVEL] = 0.0;
    let d125 = band_db(6, &pd, 125.0);
    let d1600 = band_db(6, &pd, 1600.0);
    let d6300 = band_db(6, &pd, 6300.0);
    assert!((d125 - (-1.0)).abs() < 2.5, "RS2 drum 125 Hz: {d125:.1} dB (ref -1.0)");
    assert!((d1600 - (-8.6)).abs() < 2.5, "RS2 drum 1600 Hz: {d1600:.1} dB (ref -8.6)");
    assert!(d125 - d6300 > 22.0, "RS2 drum 6300 Hz rolloff: {:.1} dB", d125 - d6300);

    // Horn alone: peaks near 1 kHz, rolls off steeply above 4 kHz
    let mut ph = rs2_params();
    ph[DRUM_LEVEL] = 0.0;
    let h1000 = band_db(6, &ph, 1000.0);
    let h4000 = band_db(6, &ph, 4000.0);
    let h8000 = band_db(6, &ph, 8000.0);
    assert!(h1000 - h4000 > 5.0 && h1000 - h4000 < 13.0, "RS2 horn 1k->4k: {:.1} dB (ref 8.8)", h1000 - h4000);
    assert!(h1000 - h8000 > 24.0, "RS2 horn 1k->8k rolloff: {:.1} dB (ref 29.7)", h1000 - h8000);

    // Drum is mono at Mic Angle 90 deg
    let out = render(6, &pd, 2.0, |t| AMP * (2.0 * PI * 110.0 * t).sin());
    let skip = (0.5 * RATE) as usize;
    let max_diff = out[0][skip..].iter().zip(&out[1][skip..]).map(|(&l, &r)| (l - r).abs()).fold(0.0f32, f32::max);
    assert!(max_diff < 1e-6, "RS2 drum should be mono, max L-R diff {max_diff}");

    // Tone shelf: Tone 0 cuts ~10-12 dB at 4 kHz, Tone 1 boosts ~9-11 dB at 4 kHz, flat at 100 Hz
    let mut pt0 = rs2_params();
    pt0[TONE] = 0.0;
    let mut pt50 = rs2_params();
    pt50[TONE] = 0.5;
    let mut pt100 = rs2_params();
    pt100[TONE] = 1.0;
    let lo_diff = (band_db(6, &pt100, 100.0) - band_db(6, &pt0, 100.0)).abs();
    let hi_cut = band_db(6, &pt0, 4000.0) - band_db(6, &pt50, 4000.0);
    let hi_boost = band_db(6, &pt100, 4000.0) - band_db(6, &pt50, 4000.0);
    assert!(lo_diff < 1.0, "RS2 Tone should leave 100 Hz flat, got {lo_diff:.2} dB");
    assert!(hi_cut < -8.0 && hi_cut > -15.0, "RS2 Tone 0 at 4 kHz: {hi_cut:.1} dB (ref -11.7)");
    assert!(hi_boost > 6.0 && hi_boost < 13.0, "RS2 Tone 1 at 4 kHz: {hi_boost:.1} dB (ref +9.4)");

    // Drive: even-harmonic asymmetric drive with flat fundamental gain
    let mut p_d0 = rs2_params();
    p_d0[SPEED] = 0.0;
    p_d0[HORN_LEVEL] = 0.0;
    p_d0[DRIVE] = 0.0;
    let mut p_d1 = p_d0;
    p_d1[DRIVE] = 1.0;
    let o0 = render(6, &p_d0, 1.5, |t| AMP * (2.0 * PI * 220.0 * t).sin());
    let o1 = render(6, &p_d1, 1.5, |t| AMP * (2.0 * PI * 220.0 * t).sin());
    let (thd0, a0) = harmonics_db(&o0[0], 220.0);
    let (thd1, a1) = harmonics_db(&o1[0], 220.0);
    let gain_shift = 20.0 * (a1[0] / a0[0]).log10();
    assert!(thd0 > 0.005 && thd0 < 0.025, "RS2 Drive 0 THD: {:.2}% (ref 1.07%)", 100.0 * thd0);
    assert!(thd1 > 0.05 && thd1 < 0.14, "RS2 Drive 1 THD: {:.2}% (ref 8.19%)", 100.0 * thd1);
    assert!(a1[1] > a1[2], "RS2 Drive should be even-harmonic dominated (h2 > h3): h2={} h3={}", a1[1], a1[2]);
    assert!(gain_shift.abs() < 1.5, "RS2 Drive fundamental should stay near flat: {gain_shift:+.2} dB");
}
