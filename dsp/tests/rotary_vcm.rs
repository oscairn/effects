//! The Yamaha VCM model (model 2) against the reference it was measured from: Yamaha's VCM Rotary Speaker (type
//! Studio) as renders of its Expanded Softsynth Plugin measure it (data/measurements/vcm-rotary/README.md). Each test
//! renders the same probe as a reference take, analyses it the same way and compares within the stated tolerance:
//! the rotor speeds, the acceleration and braking, the crossover and each band's response, the AM and Doppler
//! depths, the drum alike at both microphones, the tone law, and the drive law.
mod common;
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use std::f64::consts::PI;

/// The reference renders at 44.1 kHz.
const RATE: f64 = 44100.0;
/// The reference's tone: an AN-X sine at velocity 60, 0.109 peak (-22.2 dBFS RMS) per channel.
const AMP: f64 = 0.109;

/// The reference's Studio defaults as the plugin's Yamaha VCM model sets them, and the converter's levels for its
/// Rotor Level 79 and Horn Level 78 ((v / 127)^2 / sqrt 2 and (v / 127)^2).
fn vcm() -> [f32; MAX_PARAMS] {
    let mut p = [0.0f32; MAX_PARAMS];
    p[MODEL] = 2.0;
    p[SPEED] = 1.0;
    p[HORN_LEVEL] = (78.0f32 / 127.0).powi(2);
    p[DRUM_LEVEL] = std::f32::consts::FRAC_1_SQRT_2 * (79.0f32 / 127.0).powi(2);
    p[HORN_SLOW] = 45.4 / 60.0;
    p[HORN_FAST] = 413.8 / 60.0;
    p[HORN_ACCEL] = 1.0 / (0.56 * 1.3);
    p[HORN_BRAKE] = 1.0 / (0.919 * 1.3);
    p[DRUM_SLOW] = 44.8 / 60.0;
    p[DRUM_FAST] = 373.5 / 60.0;
    p[DRUM_ACCEL] = 1.0 / 0.12;
    p[DRUM_BRAKE] = 1.0 / 0.228;
    p[CROSSOVER] = 400.0;
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 0.42;
    p[MIC_ANGLE] = 90.0;
    p[TONE] = 64.0 / 127.0;
    p[MIX] = 1.0;
    p[OUTPUT] = 0.0;
    p[DRIVE] = 0.0;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    p[NOISE] = NOISE_OFF_DB;
    p
}

struct Run {
    rotary: Rotary,
    memory: Vec<f32>,
    model: Option<usize>,
}

impl Run {
    fn new() -> Run {
        let mut rotary = Rotary::new(RATE);
        let mut memory = vec![0.0f32; Rotary::memory(RATE)];
        rotary.clear(&mut memory);
        Run { rotary, memory, model: None }
    }
    /// `seconds` of `input(t)` through the rotary, stereo out; `each` sees the rotary after every 64-frame block.
    fn render(&mut self, p: &[f32; MAX_PARAMS], seconds: f64, t0: f64, input: impl Fn(f64) -> f64, mut each: impl FnMut(f64, &Rotary)) -> [Vec<f32>; 2] {
        let idx = (p[MODEL].round().max(0.0) as usize).min(4);
        if self.model != Some(idx) {
            self.rotary.set_model(common::shipped(idx));
            self.model = Some(idx);
        }
        let n = (RATE * seconds) as usize / 64;
        let mut out = [Vec::with_capacity(n * 64), Vec::with_capacity(n * 64)];
        let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        for b in 0..n {
            for i in 0..64 {
                l[i] = input(t0 + (b * 64 + i) as f64 / RATE) as f32;
                r[i] = l[i];
            }
            self.rotary.run(p, &mut self.memory, &mut l, &mut r);
            out[0].extend_from_slice(&l);
            out[1].extend_from_slice(&r);
            each(t0 + ((b + 1) * 64) as f64 / RATE, &self.rotary);
        }
        out
    }
}

fn sine(hz: f64) -> impl Fn(f64) -> f64 {
    move |t| AMP * (2.0 * PI * hz * t).sin()
}

/// The complex baseband of `x` at `hz` (four one-pole low-passes at 0.6 `hz`, at most 150 Hz): its magnitude is the
/// tone's envelope, the slope of its angle the tone's instantaneous frequency offset.
fn baseband(x: &[f32], hz: f64) -> Vec<(f64, f64)> {
    let a = 1.0 - (-2.0 * PI * (0.6 * hz).min(150.0) / RATE).exp();
    let mut s = [(0.0f64, 0.0f64); 4];
    x.iter()
        .enumerate()
        .map(|(n, &v)| {
            let w = 2.0 * PI * hz * n as f64 / RATE;
            let mut z = (2.0 * v as f64 * w.cos(), -2.0 * v as f64 * w.sin());
            for st in s.iter_mut() {
                st.0 += a * (z.0 - st.0);
                st.1 += a * (z.1 - st.1);
                z = *st;
            }
            z
        })
        .collect()
}

/// The amplitude of the component at `hz` of `x` (Hann window), over all of `x`.
fn line(x: &[f64], hz: f64) -> f64 {
    let n = x.len();
    let mean = x.iter().sum::<f64>() / n as f64;
    let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
        let ph = 2.0 * PI * hz * i as f64 / RATE;
        re += (v - mean) * w * ph.cos();
        im -= (v - mean) * w * ph.sin();
        wsum += w;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// A tone's mean envelope, its AM depth at `rate` (% of the mean) and its FM deviation at `rate` (Hz), over the
/// part of `x` after `skip` seconds.
fn modulation(x: &[f32], hz: f64, rate: f64, skip: f64) -> (f64, f64, f64) {
    let z = baseband(x, hz);
    let z = &z[(skip * RATE) as usize..];
    let env: Vec<f64> = z.iter().map(|(a, b)| (a * a + b * b).sqrt()).collect();
    let mut inst = Vec::with_capacity(z.len());
    for i in 1..z.len() {
        let (a, b) = z[i];
        let (c, d) = z[i - 1];
        inst.push((b * c - a * d).atan2(a * c + b * d) * RATE / (2.0 * PI));
    }
    let mean = env.iter().sum::<f64>() / env.len() as f64;
    (mean, 100.0 * line(&env, rate) / mean, line(&inst, rate))
}

fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

/// The time-averaged level of a sine at `hz` through `p` against the input, in dB (both channels), after `skip` s.
fn level(p: &[f32; MAX_PARAMS], hz: f64, seconds: f64, skip: f64) -> f64 {
    let out = Run::new().render(p, seconds, 0.0, sine(hz), |_, _| {});
    let k = (skip * RATE) as usize;
    let power = |x: &[f32]| x[k..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (x.len() - k) as f64;
    10.0 * ((power(&out[0]) + power(&out[1])) / 2.0 / (AMP * AMP / 2.0)).log10()
}

/// Steady at fast (the rotors reach their speed at once), one band alone or both.
fn fast(band: &str) -> [f32; MAX_PARAMS] {
    let mut p = vcm();
    p[SPEED] = 2.0;
    p[HORN_ACCEL] = 0.05;
    p[DRUM_ACCEL] = 0.05;
    match band {
        "drum" => p[HORN_LEVEL] = 0.0,
        "horn" => p[DRUM_LEVEL] = 0.0,
        _ => {}
    }
    p
}

#[test]
fn each_band_s_response_is_the_reference_s() {
    // The takes band_drum_fast and band_horn_fast (the other rotor's level 0, a 55 Hz saw, fast): each band's
    // time-averaged level against the dry take in 1/3-octave bands. Within 2.5 dB, the horn at 630 Hz within 2 dB
    // (the reference's bands hold one or two of the saw's harmonics).
    for (band, hz, want) in [
        ("drum", 125.0, 4.4),
        ("drum", 250.0, -0.8),
        ("drum", 400.0, -7.5),
        ("drum", 630.0, -18.3),
        ("horn", 400.0, -14.2),
        ("horn", 630.0, 1.6),
        ("horn", 1000.0, 2.8),
        ("horn", 2000.0, 10.9),
        ("horn", 4000.0, 0.8),
        ("horn", 6300.0, -11.1),
    ] {
        let got = level(&fast(band), hz, 4.0, 1.0);
        let tolerance = if band == "horn" && hz == 630.0 { 2.0 } else { 2.5 };
        assert!((got - want).abs() <= tolerance, "{band} at {hz} Hz: {got:.2} dB, the reference {want} dB");
    }
}

#[test]
fn the_crossover_is_the_reference_s() {
    // Where the drum's and the horn's levels meet: the reference's bands cross at 451 Hz (drum -7.5 and horn
    // -14.2 dB at 400 Hz, -11.8 and -5.4 at 500 Hz). Within 10%.
    let diff = |hz: f64| level(&fast("drum"), hz, 2.0, 1.0) - level(&fast("horn"), hz, 2.0, 1.0);
    let (mut lo, mut hi) = (250.0, 800.0);
    assert!(diff(lo) > 0.0 && diff(hi) < 0.0);
    for _ in 0..12 {
        let mid = (lo * hi).sqrt();
        if diff(mid) > 0.0 {
            lo = mid
        } else {
            hi = mid
        }
    }
    assert!((lo - 451.0).abs() <= 45.1, "the bands cross at {lo:.0} Hz, the reference's at 451 Hz");
}

#[test]
fn the_am_and_doppler_depths_are_the_reference_s() {
    // def_fast: the drum at 110 Hz, its Doppler's peak deviation at the rotation rate 1.62 Hz (6.225 Hz) within 10%
    // (relative), its AM fundamental 14.7% within 15% (L and R averaged). The horn's AM and Doppler are
    // `the_horn_s_modulation_is_as_rich_as_the_reference_s`.
    let depth = |speed: f32, hz: f64, rate: f64| {
        let mut p = fast("both");
        p[SPEED] = speed;
        let out = Run::new().render(&p, 12.0, 0.0, sine(hz), |_, _| {});
        let (a, b) = (modulation(&out[0], hz, rate, 2.0), modulation(&out[1], hz, rate, 2.0));
        ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0)
    };
    let (am, dev) = depth(2.0, 110.0, 373.5 / 60.0);
    assert!((am / 14.7 - 1.0).abs() <= 0.15, "drum AM {am:.1}%, the reference 14.7%");
    assert!((dev / 1.62 - 1.0).abs() <= 0.10, "drum Doppler {dev:.2} Hz, the reference 1.62 Hz");
}

/// The horn alone at slow (Mic Angle 90 degrees, a 55 Hz saw), model `model`: over twelve of the saw's harmonics from
/// 1.1 to 6.9 kHz, the envelope's AM fundamental and its 2nd-5th harmonics (% of the mean) and the Doppler's
/// deviation at the rotation rate as an effective radius (cm), averaged over the harmonics and L and R.
fn horn_figures(model: f32) -> (f64, f64, f64) {
    const HS: [usize; 12] = [20, 25, 30, 36, 44, 52, 60, 70, 80, 95, 110, 125];
    let saw = |t: f64| (1..182).map(|h| 0.05 / h as f64 * (2.0 * PI * 55.0 * h as f64 * t).sin()).sum::<f64>();
    let mut p = vcm();
    p[MODEL] = model;
    p[DRUM_LEVEL] = 0.0;
    p[HORN_ACCEL] = 0.05;
    let out = Run::new().render(&p, 18.0, 0.0, saw, |_, _| {});
    let rate = 45.4 / 60.0;
    let (mut fund, mut rich, mut radius) = (0.0, 0.0, 0.0);
    for ch in &out {
        for &h in HS.iter() {
            let f = 55.0 * h as f64;
            // The harmonic's baseband: four one-poles at 20 Hz, the saw's other harmonics 55 Hz away.
            let a = 1.0 - (-2.0 * PI * 20.0 / RATE).exp();
            let mut st = [(0.0f64, 0.0f64); 4];
            let z: Vec<(f64, f64)> = ch
                .iter()
                .enumerate()
                .map(|(n, &v)| {
                    let w = 2.0 * PI * f * n as f64 / RATE;
                    let mut z = (2.0 * v as f64 * w.cos(), -2.0 * v as f64 * w.sin());
                    for s in st.iter_mut() {
                        s.0 += a * (z.0 - s.0);
                        s.1 += a * (z.1 - s.1);
                        z = *s;
                    }
                    z
                })
                .skip((3.0 * RATE) as usize)
                .collect();
            let env: Vec<f64> = z.iter().map(|(a, b)| (a * a + b * b).sqrt()).collect();
            let inst: Vec<f64> =
                z.windows(2).map(|w| (w[1].1 * w[0].0 - w[1].0 * w[0].1).atan2(w[1].0 * w[0].0 + w[1].1 * w[0].1) * RATE / (2.0 * PI)).collect();
            let mean = env.iter().sum::<f64>() / env.len() as f64;
            fund += 100.0 * line(&env, rate) / mean;
            rich += (2..6).map(|k| 100.0 * line(&env, k as f64 * rate) / mean).sum::<f64>() / 4.0;
            radius += 100.0 * 343.0 * line(&inst, rate) / (2.0 * PI * f * rate);
        }
    }
    let n = 2.0 * HS.len() as f64;
    (fund / n, rich / n, radius / n)
}

#[test]
fn the_horn_s_modulation_is_as_rich_as_the_reference_s() {
    // hpat_saw_m30 in data/measurements/vcm-rotary-gaps (the same figures from the take): the horn's AM fundamental
    // 31.1% and 2nd-5th harmonics 22.9% (each within 25%), its Doppler radius 3.74 cm (within 15%). A horn heard from
    // one mouth with a cardioid pattern has a sinusoidal envelope (2nd to 5th under 1%).
    let (fund, rich, radius) = horn_figures(2.0);
    assert!((fund / 31.1 - 1.0).abs() <= 0.25, "the horn's AM fundamental {fund:.1}%, the reference 31.1%");
    assert!((rich / 22.9 - 1.0).abs() <= 0.25, "the horn's AM 2nd-5th harmonics {rich:.1}%, the reference 22.9%");
    assert!((radius / 3.74 - 1.0).abs() <= 0.15, "the horn's Doppler radius {radius:.2} cm, the reference 3.74 cm");
}

#[test]
fn the_classic_and_overdrive_types_are_the_reference_s() {
    // classic_* and overdrive_* in data/measurements/vcm-rotary-gaps. (model, name, horn bands [(Hz, dB)], drum bands,
    // horn AM fundamental %, its 2nd-5th %, Doppler radius cm, drum AM % and FM Hz at 110 Hz fast, noise at level 127
    // at slow dBFS (L)). Bands within 3 dB, the speakers' dips (both drums at 160 and 630 Hz, both horns at 1 kHz)
    // included; the horn's AM fundamental within 30%, its 2nd-5th within 40% (the
    // model's are a third under: the two mouths' sum does not reach the reference's), its Doppler radius within 15%;
    // the drum's AM within 0.5 points, its FM within 15%; the noise within 1.5 dB.
    type Bands = &'static [(f64, f64)];
    #[allow(clippy::type_complexity)] // one row per type, as the comment above reads them
    let types: [(f32, &str, Bands, Bands, f64, f64, f64, f64, f64, f64); 2] = [
        (
            3.0,
            "Classic",
            &[(500.0, -6.8), (630.0, 4.2), (800.0, 5.6), (1600.0, 11.8), (2000.0, 4.3), (2500.0, 5.1), (4000.0, 0.3), (6300.0, -11.7)],
            &[(125.0, 3.2), (250.0, -2.4), (400.0, -12.3), (500.0, -15.9), (800.0, -24.6), (1000.0, -29.0)],
            24.7,
            23.0,
            1.18,
            1.7,
            0.50,
            -37.7,
        ),
        (
            4.0,
            "Overdrive",
            &[(630.0, 6.6), (800.0, 6.8), (2500.0, 10.6), (4000.0, 4.7), (6300.0, -3.4)],
            &[(125.0, 2.3), (250.0, -2.7), (400.0, -12.2), (500.0, -17.4), (800.0, -26.2), (1000.0, -31.2)],
            23.0,
            23.4,
            1.11,
            7.5,
            0.17,
            -34.0,
        ),
    ];
    for (model, name, horn, drum, want_fund, want_rich, want_radius, want_am, want_fm, want_noise) in types {
        for (band, points) in [("horn", horn), ("drum", drum)] {
            for &(hz, want) in points.iter() {
                let mut p = fast(band);
                p[MODEL] = model;
                let got = level(&p, hz, 4.0, 1.0);
                assert!((got - want).abs() <= 3.0, "{name}: {band} at {hz} Hz {got:.2} dB, the reference {want} dB");
            }
        }
        let (fund, rich, radius) = horn_figures(model);
        assert!((fund / want_fund - 1.0).abs() <= 0.30, "{name}: the horn's AM fundamental {fund:.1}%, the reference {want_fund}%");
        assert!((rich / want_rich - 1.0).abs() <= 0.40, "{name}: the horn's AM 2nd-5th {rich:.1}%, the reference {want_rich}%");
        assert!((radius / want_radius - 1.0).abs() <= 0.15, "{name}: the horn's Doppler radius {radius:.2} cm, the reference {want_radius}");
        let mut p = fast("both");
        p[MODEL] = model;
        let out = Run::new().render(&p, 8.0, 0.0, sine(110.0), |_, _| {});
        let (a, b) = (modulation(&out[0], 110.0, 373.5 / 60.0, 2.0), modulation(&out[1], 110.0, 373.5 / 60.0, 2.0));
        let (am, fm) = ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0);
        assert!((am - want_am).abs() <= 0.5, "{name}: the drum's AM {am:.2}%, the reference {want_am}%");
        assert!((fm / want_fm - 1.0).abs() <= 0.15, "{name}: the drum's FM {fm:.2} Hz, the reference {want_fm} Hz");
        let mut p = vcm();
        p[MODEL] = model;
        p[NOISE] = 0.0;
        let out = Run::new().render(&p, 6.0, 0.0, |_| 0.0, |_, _| {});
        let k = RATE as usize;
        let l = db((out[0][k..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (out[0].len() - k) as f64).sqrt());
        assert!((l - want_noise).abs() <= 1.5, "{name}: the noise at level 127 {l:.1} dBFS, the reference {want_noise}");
    }
}

#[test]
fn the_classic_and_overdrive_tone_and_drive_are_the_reference_s() {
    // classic_tone_* and overdrive_tone_* (the saw at Stop) against the type at Tone 64: shelves across the whole
    // range, at 63 Hz +6.2 / -6.0 dB and at 8 kHz -10.0 / +9.9 at Tone 0 / 127, within 1 dB. classic_drv_*: the drive
    // law is Studio's (Drive 64, 96 and 127 over Drive 0 at velocity 60: +3.39, +5.21, +3.28 dB), within 0.75 dB.
    // Overdrive's preamp is `the_overdrive_preamp_is_the_reference_s`.
    for model in [3.0f32, 4.0] {
        for (step, hz, want) in [(0.0f32, 63.0, 6.2), (0.0, 8000.0, -10.0), (127.0, 63.0, -6.0), (127.0, 8000.0, 9.9)] {
            let at = |s: f32| {
                let mut p = vcm();
                p[MODEL] = model;
                p[SPEED] = 0.0;
                p[TONE] = s / 127.0;
                level(&p, hz, 3.0, 1.0)
            };
            let got = at(step) - at(64.0);
            assert!((got - want).abs() <= 1.0, "model {model}: tone {step} at {hz} Hz {got:.2} dB over 64, the reference {want}");
        }
    }
    let at = |model: f32, drive: f32| {
        let mut p = vcm();
        p[MODEL] = model;
        p[SPEED] = 0.0;
        p[DRIVE] = drive / 127.0;
        let out = Run::new().render(&p, 2.0, 0.0, |t| 0.1091 * (2.0 * PI * 220.0 * t).sin(), |_, _| {});
        let x: Vec<f64> = out[0][(RATE as usize)..].iter().map(|v| *v as f64).collect();
        let h: Vec<f64> = (1..10).map(|k| line(&x, 220.0 * k as f64)).collect();
        (h[0], 100.0 * h[1..].iter().map(|v| v * v).sum::<f64>().sqrt() / h[0])
    };
    let g0 = at(3.0, 0.0).0;
    for (drive, want) in [(64.0, 3.39), (96.0, 5.21), (127.0, 3.28)] {
        let got = db(at(3.0, drive).0 / g0);
        assert!((got - want).abs() <= 0.75, "Classic: Drive {drive} {got:.2} dB over Drive 0, the reference {want}");
    }
}

#[test]
fn the_overdrive_preamp_is_the_reference_s() {
    // overdrive_drv_<drive>_v{60,127} in data/measurements/vcm-rotary-gaps (a 220 Hz sine at Stop, 0.109 and 0.496
    // peak). At Drive 0 the preamp distorts (THD 21.8% and 49.4%, each within a factor of 1.25) but holds the tone's
    // level: 0.496 comes out +0.05 dB over 0.109 against the input's ratio, within 0.5 dB. The drive's level over Drive 0
    // within 0.75 dB and its THD within a factor of 2.1. (peak, [(Drive, dB over Drive 0, THD %)])
    let at = |amp: f64, drive: f32| {
        let mut p = vcm();
        p[MODEL] = 4.0;
        p[SPEED] = 0.0;
        p[DRIVE] = drive / 127.0;
        let out = Run::new().render(&p, 2.0, 0.0, |t| amp * (2.0 * PI * 220.0 * t).sin(), |_, _| {});
        let x: Vec<f64> = out[0][(RATE as usize)..].iter().map(|v| *v as f64).collect();
        let h: Vec<f64> = (1..10).map(|k| line(&x, 220.0 * k as f64)).collect();
        (h[0] / amp, 100.0 * h[1..].iter().map(|v| v * v).sum::<f64>().sqrt() / h[0])
    };
    let (quiet, loud) = (at(0.1091, 0.0), at(0.4962, 0.0));
    for ((_, thd), want) in [(quiet, 21.8), (loud, 49.4)] {
        assert!((thd / want).ln().abs() <= 1.25f64.ln(), "Overdrive at Drive 0: THD {thd:.1}%, the reference {want}%");
    }
    let held = db(loud.0 / quiet.0);
    assert!((held - 0.05).abs() <= 0.5, "Overdrive at Drive 0: the loud tone {held:.2} dB over the quiet one, the reference +0.05");
    for (amp, g0, points) in [
        (0.1091, quiet.0, [(64.0f32, 2.51, 16.5), (96.0, 3.40, 20.1), (127.0, -1.02, 71.7)]),
        (0.4962, loud.0, [(32.0, -1.86, 51.6), (64.0, -4.02, 89.7), (127.0, -13.81, 138.7)]),
    ] {
        for (drive, want, want_thd) in points {
            let (g, thd) = at(amp, drive);
            let got = db(g / g0);
            assert!((got - want).abs() <= 0.75, "Overdrive, {amp} peak, Drive {drive}: {got:.2} dB over Drive 0, the reference {want}");
            assert!((thd / want_thd).ln().abs() <= 2.1f64.ln(), "Overdrive, {amp} peak, Drive {drive}: THD {thd:.1}%, the reference {want_thd}%");
        }
    }
}

/// The rotors' speeds against time: slow until 5 s, fast until 17 s, slow after, every time constant at `times`.
fn speeds(times: f32) -> Vec<(f64, f64, f64)> {
    let mut p = vcm();
    p[HORN_ACCEL] = 1.0 / (0.56 * times);
    p[HORN_BRAKE] = 1.0 / (0.919 * times);
    p[DRUM_ACCEL] = 1.0 / (0.12 * times);
    p[DRUM_BRAKE] = 1.0 / (0.228 * times);
    let mut run = Run::new();
    let mut track = Vec::new();
    p[HORN_ACCEL] /= 100.0;
    p[DRUM_ACCEL] /= 100.0;
    run.render(&p, 5.0, 0.0, |_| 0.0, |_, _| {});
    p[HORN_ACCEL] *= 100.0;
    p[DRUM_ACCEL] *= 100.0;
    p[SPEED] = 2.0;
    run.render(&p, 12.0, 5.0, |_| 0.0, |t, r| track.push((t, r.horn_speed(), r.drum_speed())));
    p[SPEED] = 1.0;
    run.render(&p, 13.0, 17.0, |_| 0.0, |t, r| track.push((t, r.horn_speed(), r.drum_speed())));
    track
}

fn at(track: &[(f64, f64, f64)], t: f64) -> (f64, f64) {
    let s = track.iter().min_by(|a, b| (a.0 - t).abs().partial_cmp(&(b.0 - t).abs()).unwrap()).unwrap();
    (s.1, s.2)
}

#[test]
fn the_rotors_speed_up_and_slow_down_as_the_reference_s() {
    // acc_64 (every time x1.00; the wheel to fast at 5 s, back at 17 s): the drum's rate read revolution by
    // revolution, within 5%; the horn slows with a 1.088 s time constant (within 5%). The horn's speed-up is
    // `the_horn_speeds_up_as_the_reference_s`.
    let track = speeds(1.0);
    for (t, want) in [(9.0, 3.115), (12.0, 4.336), (15.0, 5.147), (21.0, 2.501), (24.0, 1.350), (28.0, 0.756)] {
        let got = at(&track, t).1;
        assert!((got / want - 1.0).abs() <= 0.05, "drum at {t} s: {got:.3} Hz, the reference {want} Hz");
    }
    let (fast, slow) = (413.8 / 60.0, 45.4 / 60.0);
    let got = at(&track, 17.0 + 1.088).0;
    let want = slow + (fast - slow) / std::f64::consts::E;
    assert!((got / want - 1.0).abs() <= 0.05, "the horn one time constant into braking: {got:.3} Hz, the reference {want:.3} Hz");
    // acc_127 (x2.00): the drum reaches fast 8.5 s after the switch (13.5 s), within 0.5 s, and does not creep.
    let track = speeds(2.0);
    let arrive = track.iter().find(|s| s.2 >= (373.5f32 / 60.0) as f64).unwrap().0 - 5.0;
    assert!((arrive - 8.5).abs() <= 0.5, "the drum reaches fast {arrive:.2} s after the switch at x2, the reference 8.5 s");
}

/// The horn's speed against time after a switch to `target` from `start` (0: from Stop), its Horn Acceleration
/// multiplier `m`: (seconds after the switch, Hz) every 64 frames for 20 s.
fn horn_rise(start: f64, target: f64, m: f64) -> Vec<(f64, f64)> {
    let mut p = vcm();
    p[HORN_LEVEL] = 0.0;
    p[DRUM_LEVEL] = 0.0;
    p[HORN_SLOW] = start.max(0.2) as f32;
    p[HORN_FAST] = target as f32;
    p[SPEED] = if start == 0.0 { 0.0 } else { 1.0 };
    p[HORN_ACCEL] = 0.05;
    let mut run = Run::new();
    run.render(&p, 3.0, 0.0, |_| 0.0, |_, _| {});
    p[HORN_ACCEL] = (1.0 / (0.56 * m)) as f32;
    p[SPEED] = 2.0;
    let mut track = Vec::new();
    run.render(&p, 20.0, 0.0, |_| 0.0, |t, r| track.push((t, r.horn_speed())));
    track
}

#[test]
fn the_horn_speeds_up_as_the_reference_s() {
    // The reference's own horn speed, measured through a render of the horn speeding up (data/measurements/
    // vcm-rotary-gaps, "The horn's speed-up, measured through a render"): its speed 0.5, 1, 1.5 and 2 s after the
    // rise starts within 0.06 Hz, and the time it gets to the target within 2%. The rise starts 70 ms after the switch
    // (the takes' tracked rate against the model's). (start Hz, target Hz, multiplier, arrival s or 0 when past the
    // capture, [(s after the rise starts, Hz)]); start 0 is Stop.
    const DELAY: f64 = 0.070;
    for (take, start, target, m, arrive, points) in [
        ("x0.21", 0.7563, 6.8967, 0.21, 0.0, [(0.5, 0.811), (1.0, 0.887), (1.5, 0.983), (2.0, 1.099)]),
        ("x0.62", 0.7563, 6.8967, 0.62, 0.0, [(0.5, 0.976), (1.0, 1.372), (1.5, 1.93), (2.0, 2.633)]),
        ("x1.00", 0.7563, 6.8967, 1.0, 0.0, [(0.5, 1.196), (1.0, 2.072), (1.5, 3.313), (2.0, 4.816)]),
        ("x1.30", 0.7563, 6.8967, 1.3, 2.029, [(0.5, 1.413), (1.0, 2.774), (1.5, 4.652), (2.0, 6.793)]),
        ("x2.00", 0.7563, 6.8967, 2.0, 1.324, [(0.5, 2.057), (1.0, 4.789), (1.5, 6.896), (2.0, 6.896)]),
        ("from Stop, x2.00", 0.0, 6.8967, 2.0, 1.431, [(0.5, 1.03), (1.0, 3.812), (1.5, 6.896), (2.0, 6.896)]),
        ("to 13.6 Hz, x1.30", 0.7563, 13.627, 1.3, 0.0, [(0.5, 1.845), (1.0, 4.452), (1.5, 8.217), (2.0, 12.625)]),
    ] {
        let track = horn_rise(start, target, m);
        if arrive > 0.0 {
            let got = track.iter().find(|s| s.1 >= target - 1e-3).unwrap().0 - DELAY;
            assert!((got / arrive - 1.0).abs() <= 0.02, "{take}: the horn reaches {target} Hz {got:.3} s into its rise, the reference {arrive} s");
        }
        for (u, want) in points {
            let got = at(&track.iter().map(|&(t, v)| (t, v, 0.0)).collect::<Vec<_>>(), u + DELAY).0;
            assert!((got - want).abs() <= 0.06, "{take}: {got:.3} Hz {u} s into the rise, the reference {want} Hz");
        }
    }
}

#[test]
fn the_drum_is_alike_at_both_microphones() {
    // mic_0 ... mic_60: whatever the Mic L-R Angle, the drum's AM is in phase at L and R (0.1-0.2 degrees); at 0
    // degrees the horn is the same at both.
    let mut p = fast("drum");
    p[MIC_ANGLE] = 135.0;
    let out = Run::new().render(&p, 4.0, 0.0, sine(110.0), |_, _| {});
    let (l, r) = (&out[0][(RATE as usize)..], &out[1][(RATE as usize)..]);
    assert!(l.iter().zip(r).all(|(a, b)| (a - b).abs() <= 1e-6 * (1.0 + a.abs())), "the drum differs between L and R");
    let mut p = fast("horn");
    p[MIC_ANGLE] = 0.0;
    let out = Run::new().render(&p, 2.0, 0.0, sine(1760.0), |_, _| {});
    assert_eq!(out[0], out[1], "at 0 degrees the horn differs between L and R");
}

#[test]
fn the_tone_is_the_reference_s() {
    // tone_<v>_fast against tone_64_fast (the saw at fast, data/measurements/vcm-rotary and vcm-rotary-gaps): the
    // tone's level in octaves 63 Hz-8 kHz at Tone 0, 32, 96 and 127 over Tone 64, within 0.5 dB.
    const HZ: [f64; 8] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
    let at_tone = |step: f32, hz: f64| {
        let mut p = fast("both");
        p[TONE] = step / 127.0;
        level(&p, hz, 3.0, 1.0)
    };
    let mid: Vec<f64> = HZ.iter().map(|&hz| at_tone(64.0, hz)).collect();
    for (step, want) in [
        (0.0f32, [10.7, 10.1, 8.4, 2.1, -1.1, -0.2, 0.8, 1.1]),
        (32.0, [3.3, 3.3, 3.3, -0.4, -1.9, -0.2, 0.6, 1.0]),
        (96.0, [-0.5, -0.3, 0.3, 2.0, 2.8, 3.9, 4.6, 4.7]),
        (127.0, [-2.4, -1.9, -0.3, 1.4, 4.2, 7.4, 9.2, 9.7]),
    ] {
        for ((&hz, m), w) in HZ.iter().zip(&mid).zip(want) {
            let got = at_tone(step, hz) - m;
            assert!((got - w).abs() <= 0.5, "tone {step} at {hz} Hz: {got:.2} dB over tone 64, the reference {w} dB");
        }
    }
}

/// A sine at `hz`, `amp` peak, through the model at Stop with Drive `drive` (0-127): its fundamental's gain (linear),
/// its THD (%) and its 2nd harmonic against the fundamental (dB), L channel.
fn driven(hz: f64, amp: f64, drive: f32) -> (f64, f64, f64) {
    let mut p = vcm();
    p[SPEED] = 0.0;
    p[DRIVE] = drive / 127.0;
    let out = Run::new().render(&p, 2.0, 0.0, |t| amp * (2.0 * PI * hz * t).sin(), |_, _| {});
    let x: Vec<f64> = out[0][(RATE as usize)..].iter().map(|v| *v as f64).collect();
    let h: Vec<f64> = (1..10).map(|k| line(&x, hz * k as f64)).collect();
    (h[0] / amp, 100.0 * h[1..].iter().map(|v| v * v).sum::<f64>().sqrt() / h[0], db(h[1] / h[0]))
}

#[test]
fn the_drive_is_the_reference_s() {
    // drv_<drive>_v<vel> and drvh_* in data/measurements/vcm-rotary-gaps (a 220 Hz and a 1760 Hz sine at Stop, 0.0273,
    // 0.109 and 0.248 peak: velocities 30, 60 and 90): the fundamental's level over Drive 0 within 0.75 dB, so the
    // compression from Drive 96 up is the reference's (at 127 and velocity 60: +3.3 dB); the THD within a factor of 2.1
    // where the reference's is 0.3% or more; the 2nd harmonic at Drive 127, velocity 60, within 3 dB (mostly odd).
    // (Hz, peak, [(Drive, dB over Drive 0, THD %)])
    type Points = &'static [(f32, f64, f64)];
    let grid: [(f64, f64, Points); 6] = [
        (220.0, 0.0273, &[(64.0, 3.98, 0.10), (96.0, 7.22, 0.31), (112.0, 7.34, 0.65), (127.0, 7.80, 1.32)]),
        (220.0, 0.1091, &[(48.0, 1.83, 0.35), (64.0, 3.39, 0.74), (80.0, 4.95, 1.57), (96.0, 5.21, 2.38), (112.0, 4.37, 3.34), (127.0, 3.28, 7.28)]),
        (
            220.0,
            0.2476,
            &[
                (24.0, -0.31, 0.46),
                (48.0, 1.06, 1.44),
                (64.0, 1.99, 2.33),
                (80.0, 3.01, 3.09),
                (96.0, 2.16, 6.92),
                (112.0, -0.63, 12.92),
                (127.0, -2.97, 17.30),
            ],
        ),
        (1760.0, 0.0273, &[(64.0, 3.97, 0.08), (96.0, 7.18, 0.18), (127.0, 7.68, 0.55)]),
        (1760.0, 0.1091, &[(64.0, 3.33, 0.33), (96.0, 5.07, 0.91), (127.0, 2.88, 3.04)]),
        (1760.0, 0.2476, &[(64.0, 1.86, 0.89), (96.0, 1.76, 2.91), (127.0, -3.47, 5.78)]),
    ];
    for (hz, amp, points) in grid {
        let (g0, thd0, _) = driven(hz, amp, 0.0);
        assert!(thd0 < 0.5, "THD at Drive 0, {hz} Hz, {amp}: {thd0:.2}%");
        for &(drive, want_db, want_thd) in points {
            let (g, thd, _) = driven(hz, amp, drive);
            let got = db(g / g0);
            assert!((got - want_db).abs() <= 0.75, "{hz} Hz, {amp} peak, Drive {drive}: {got:.2} dB over Drive 0, the reference {want_db} dB");
            if want_thd >= 0.3 {
                assert!((thd / want_thd).ln().abs() <= 2.1f64.ln(), "{hz} Hz, {amp} peak, Drive {drive}: THD {thd:.2}%, the reference {want_thd}%");
            }
        }
    }
    let h2 = driven(220.0, 0.1091, 127.0).2;
    assert!((h2 + 43.8).abs() <= 3.0, "the 2nd harmonic at Drive 127: {h2:.1} dB, the reference -43.8 dB");
}

/// The noise alone (nothing played) at Stop: the rms of L and of R (dBFS) and L+R's power in octaves 63 Hz-4 kHz
/// against its total (dB).
fn noise(level_db: f32, rotor: f32, horn: f32) -> (f64, f64, Vec<f64>) {
    let mut p = vcm();
    p[SPEED] = 0.0;
    p[NOISE] = level_db;
    p[DRUM_LEVEL] *= rotor;
    p[HORN_LEVEL] *= horn;
    let out = Run::new().render(&p, 6.0, 0.0, |_| 0.0, |_, _| {});
    let k = RATE as usize;
    let rms = |x: &[f32]| db((x[k..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (x.len() - k) as f64).sqrt());
    // Octave powers by a sweep of sines' worth of DFT bins: the periodogram summed over each octave.
    let x: Vec<f64> = out[0][k..].iter().zip(&out[1][k..]).map(|(a, b)| (*a + *b) as f64).collect();
    let n = 1 << 16;
    let mut octaves = Vec::new();
    let mut total = 0.0;
    let power = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x[..n].iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
            let ph = 2.0 * PI * f * i as f64 / RATE;
            re += v * w * ph.cos();
            im -= v * w * ph.sin();
        }
        re * re + im * im
    };
    for c in [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0] {
        // Sixteen bins spread over the octave, log-spaced, each weighted by its share of the octave.
        let e: f64 = (0..16).map(|j| power(c * 2f64.powf((j as f64 + 0.5) / 16.0 - 0.5)) * c).sum::<f64>() / 16.0;
        octaves.push(e);
        total += e;
    }
    (rms(&out[0]), rms(&out[1]), octaves.iter().map(|e| 10.0 * (e / total).log10()).collect())
}

#[test]
fn the_background_noise_is_the_reference_s() {
    // noise_127_stop, noise_48, noise_127_r0 and noise_127_h0 in data/measurements/vcm-rotary-gaps (nothing played,
    // Stop): at the reference's level 127 (Noise 0 dB) L -35.7 dBFS rms within 1.5 dB, and at 48 (20 log10(32 /
    // 30057), its level table) -95.1 dBFS; the drum alone -36.1 dBFS within 2 dB, the horn alone -44.6 (L and R
    // averaged) within 3 dB; the shape over octaves 63 Hz-4 kHz within 5 dB of the reference's (re 63-4k's total).
    let (l, _, oct) = noise(0.0, 1.0, 1.0);
    assert!((l + 35.7).abs() <= 1.5, "the noise at level 127: {l:.1} dBFS, the reference -35.7");
    let want = [-9.5, -4.4, -4.9, -10.4, -10.2, -19.7, -30.8];
    let total = 10.0 * want.iter().map(|v: &f64| 10f64.powf(v / 10.0)).sum::<f64>().log10();
    for (i, (g, w)) in oct.iter().zip(want).enumerate() {
        assert!((g - (w - total)).abs() <= 5.0, "the noise's octave {i} (63 Hz up): {g:.1} dB, the reference {:.1}", w - total);
    }
    let (l, _, _) = noise((20.0 * (32.0f64 / 30057.0).log10()) as f32, 1.0, 1.0);
    assert!((l + 95.1).abs() <= 1.5, "the noise at level 48: {l:.1} dBFS, the reference -95.1");
    let (l, _, _) = noise(0.0, 1.0, 0.0);
    assert!((l + 36.1).abs() <= 2.0, "the drum's noise: {l:.1} dBFS, the reference -36.1");
    let (l, r, _) = noise(0.0, 0.0, 1.0);
    assert!(((l + r) / 2.0 + 44.6).abs() <= 3.0, "the horn's noise: {l:.1} / {r:.1} dBFS, the reference -46.3 / -43.0");
    let (l, _, _) = noise(NOISE_OFF_DB, 1.0, 1.0);
    assert!(l < -300.0, "the noise off: {l:.1} dBFS");
}
