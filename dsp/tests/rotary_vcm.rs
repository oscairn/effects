//! The Yamaha VCM model (model 2) against the reference it was measured from: Yamaha's VCM Rotary Speaker (type
//! Studio) as renders of its Expanded Softsynth Plugin measure it (data/measurements/vcm-rotary/README.md). Each test
//! renders the same probe as a reference take, analyses it the same way and compares within the stated tolerance:
//! the rotor speeds, the acceleration and braking, the crossover and each band's response, the AM and Doppler
//! depths, the drum alike at both microphones, the tone law, and the drive law.
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use std::f64::consts::PI;

/// The reference renders at 44.1 kHz.
const RATE: f64 = 44100.0;
/// The reference's tone: an AN-X sine at velocity 60, -19.3 dBFS RMS per channel.
const AMP: f64 = 0.153;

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
    p
}

struct Run {
    rotary: Rotary,
    memory: Vec<f32>,
}

impl Run {
    fn new() -> Run {
        let mut rotary = Rotary::new(RATE);
        let mut memory = vec![0.0f32; Rotary::memory(RATE)];
        rotary.clear(&mut memory);
        Run { rotary, memory }
    }
    /// `seconds` of `input(t)` through the rotary, stereo out; `each` sees the rotary after every 64-frame block.
    fn render(&mut self, p: &[f32; MAX_PARAMS], seconds: f64, t0: f64, input: impl Fn(f64) -> f64, mut each: impl FnMut(f64, &Rotary)) -> [Vec<f32>; 2] {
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
    // time-averaged level against the dry take in 1/3-octave bands. Within 3.5 dB (the horn's at 630 Hz is 3.3 dB
    // under; the reference's bands hold one or two of the saw's harmonics).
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
        assert!((got - want).abs() <= 3.5, "{band} at {hz} Hz: {got:.2} dB, the reference {want} dB");
    }
}

#[test]
fn the_crossover_is_the_reference_s() {
    // Where the drum's and the horn's levels meet: the reference's band tables cross at 451 Hz (drum -7.5 and horn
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
    // def_slow and def_fast: the AM fundamental's depth (% of the mean, L and R averaged) and the Doppler's peak
    // deviation at the rotation rate. Horn at 3520 Hz: AM 46.5%, slow deviation 4.08 Hz (0.7567 Hz); drum at 110 Hz:
    // AM 14.7%, fast deviation 1.62 Hz (6.225 Hz). AM within 15%, Doppler within 10% (relative).
    let depth = |speed: f32, hz: f64, rate: f64| {
        let mut p = fast("both");
        p[SPEED] = speed;
        let out = Run::new().render(&p, 12.0, 0.0, sine(hz), |_, _| {});
        let (a, b) = (modulation(&out[0], hz, rate, 2.0), modulation(&out[1], hz, rate, 2.0));
        ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0)
    };
    let (am, dev) = depth(1.0, 3520.0, 45.4 / 60.0);
    assert!((am / 46.5 - 1.0).abs() <= 0.15, "horn AM {am:.1}%, the reference 46.5%");
    assert!((dev / 4.08 - 1.0).abs() <= 0.10, "horn Doppler {dev:.2} Hz, the reference 4.08 Hz");
    let (am, dev) = depth(2.0, 110.0, 373.5 / 60.0);
    assert!((am / 14.7 - 1.0).abs() <= 0.15, "drum AM {am:.1}%, the reference 14.7%");
    assert!((dev / 1.62 - 1.0).abs() <= 0.10, "drum Doppler {dev:.2} Hz, the reference 1.62 Hz");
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
    // revolution, within 5%; the horn reaches fast about 3.0 s after the switch (within 0.4 s) and slows with a
    // 1.088 s time constant (within 5%).
    let track = speeds(1.0);
    for (t, want) in [(9.0, 3.115), (12.0, 4.336), (15.0, 5.147), (21.0, 2.501), (24.0, 1.350), (28.0, 0.756)] {
        let got = at(&track, t).1;
        assert!((got / want - 1.0).abs() <= 0.05, "drum at {t} s: {got:.3} Hz, the reference {want} Hz");
    }
    let arrive = track.iter().find(|s| s.1 >= (413.8f32 / 60.0) as f64).unwrap().0 - 5.0;
    assert!((arrive - 3.0).abs() <= 0.4, "the horn reaches fast {arrive:.2} s after the switch, the reference about 3.0 s");
    let (fast, slow) = (413.8 / 60.0, 45.4 / 60.0);
    let got = at(&track, 17.0 + 1.088).0;
    let want = slow + (fast - slow) / std::f64::consts::E;
    assert!((got / want - 1.0).abs() <= 0.05, "the horn one time constant into braking: {got:.3} Hz, the reference {want:.3} Hz");
    // acc_127 (x2.00): the drum reaches fast 8.5 s after the switch (13.5 s), within 0.5 s, and does not creep.
    let track = speeds(2.0);
    let arrive = track.iter().find(|s| s.2 >= (373.5f32 / 60.0) as f64).unwrap().0 - 5.0;
    assert!((arrive - 8.5).abs() <= 0.5, "the drum reaches fast {arrive:.2} s after the switch at x2, the reference 8.5 s");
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
    // tone_0 ... tone_127 (Stop) against tone_64: above the middle the highs rise (+9.2 dB at 4 kHz at 127, +4.5 at
    // 96), below it the drum's band rises (+10.1 dB at 125 Hz at 0, +3.3 at 32). Within 1.5 dB.
    let at_tone = |step: f32, hz: f64| {
        let mut p = fast("both");
        p[TONE] = step / 127.0;
        level(&p, hz, 3.0, 1.0)
    };
    for (step, hz, want) in [(127.0, 4000.0, 9.2), (96.0, 4000.0, 4.5), (0.0, 125.0, 10.1), (32.0, 125.0, 3.3)] {
        let got = at_tone(step, hz) - at_tone(64.0, hz);
        assert!((got - want).abs() <= 1.5, "tone {step} at {hz} Hz: {got:.2} dB over tone 64, the reference {want} dB");
    }
}

#[test]
fn the_drive_is_the_reference_s() {
    // drive_* (a 220 Hz sine at Stop): the THD at Drive 127 is 7.3% at velocity 60 and 21.6% at 127 (4.3 times the
    // level), within 40% (relative); at Drive 0 under 0.5% (the reference's 0.07%); Drive 64 raises a quiet tone
    // 3.4 dB over Drive 0, within 1.5 dB. Not matched: from Drive 96 up the reference compresses the tone more
    // (Drive 127 is 3.3 dB over Drive 0 there, 8.8 dB here).
    let measure = |drive: f32, amp: f64| {
        let mut p = vcm();
        p[SPEED] = 0.0;
        p[DRIVE] = drive;
        let out = Run::new().render(&p, 2.0, 0.0, |t| amp * sine(220.0)(t), |_, _| {});
        let x: Vec<f64> = out[0][(RATE as usize)..].iter().map(|v| *v as f64).collect();
        let h: Vec<f64> = (1..10).map(|k| line(&x, 220.0 * k as f64)).collect();
        (h[0], 100.0 * h[1..].iter().map(|v| v * v).sum::<f64>().sqrt() / h[0])
    };
    let (f0, thd0) = measure(0.0, 1.0);
    assert!(thd0 < 0.5, "THD at Drive 0: {thd0:.2}%");
    let (f64_, _) = measure(64.0 / 127.0, 1.0);
    assert!((db(f64_ / f0) - 3.4).abs() <= 1.5, "Drive 64 over Drive 0: {:.2} dB, the reference 3.4 dB", db(f64_ / f0));
    for (amp, want) in [(1.0, 7.3), (4.3, 21.6)] {
        let thd = measure(1.0, amp).1;
        assert!((thd / want - 1.0).abs() <= 0.4, "THD at Drive 127, {amp} x the tone: {thd:.2}%, the reference {want}%");
    }
}
