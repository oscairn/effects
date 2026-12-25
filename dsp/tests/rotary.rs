//! The rotary kernel's behaviour: the rotors follow their acceleration and braking times, the Doppler and the
//! amplitude pattern are there, the crossover sends each band to its own rotor, Stop holds the rotors, and the
//! cabinet amplifier's drive is off at 0, raises both odd and even harmonics, and stays in its own rotor's band.
mod common;
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;

const RATE: f64 = 48000.0;

fn setup() -> (Rotary, Vec<f32>) {
    let mut rotary = Rotary::new(RATE);
    let mut memory = vec![0.0f32; Rotary::memory(RATE)];
    rotary.clear(&mut memory);
    (rotary, memory)
}

/// The default table: every control at zero, the speed Stop.
fn params() -> [f32; MAX_PARAMS] {
    [0.0; MAX_PARAMS]
}

/// A table with the rotary at full speed, the horn alone, no modulation and the cabinet open.
fn horn_only() -> [f32; MAX_PARAMS] {
    let mut p = params();
    p[SPEED] = 2.0;
    p[HORN_FAST] = 6.0;
    p[HORN_ACCEL] = 0.1;
    p[HORN_BRAKE] = 0.1;
    p[HORN_LEVEL] = 1.0;
    p[DRUM_LEVEL] = 0.0;
    p[MIX] = 1.0;
    p[TONE] = 1.0;
    p[CROSSOVER] = 800.0;
    p[MIC_DISTANCE] = 1.0;
    p
}

/// A table with the rotary at full speed, the drum alone, no modulation and the cabinet open.
fn drum_only() -> [f32; MAX_PARAMS] {
    let mut p = horn_only();
    p[HORN_LEVEL] = 0.0;
    p[DRUM_LEVEL] = 1.0;
    p[DRUM_FAST] = 1.0;
    p[DRUM_ACCEL] = 0.1;
    p[DRUM_BRAKE] = 0.1;
    p[CROSSOVER] = 800.0;
    p
}

/// Runs `seconds` of `input` (a sine at `hz`, or silence when `hz` is 0) and returns the output.
fn render(rotary: &mut Rotary, memory: &mut [f32], p: &[f32; MAX_PARAMS], hz: f64, seconds: f64) -> Vec<f32> {
    let n = (RATE * seconds) as usize;
    let mut out = Vec::with_capacity(n);
    let mut left = vec![0.0f32; 128];
    let mut right = vec![0.0f32; 128];
    for block in 0..(n / 128) {
        for i in 0..128 {
            let t = (block * 128 + i) as f64 / RATE;
            left[i] = (2.0 * std::f64::consts::PI * hz * t).sin() as f32 * 0.5;
            right[i] = left[i];
        }
        rotary.run(p, memory, &mut left, &mut right);
        out.extend_from_slice(&left);
    }
    out
}

/// The largest and smallest per-`window` RMS of the output.
fn envelope(out: &[f32], window: usize) -> (f64, f64) {
    let mut lo = f64::MAX;
    let mut hi = 0.0f64;
    for chunk in out.chunks(window) {
        let rms = (chunk.iter().map(|x| *x as f64 * *x as f64).sum::<f64>() / chunk.len() as f64).sqrt();
        lo = lo.min(rms);
        hi = hi.max(rms);
    }
    (lo, hi)
}

/// The coefficient of variation of the intervals between zero crossings.
fn crossing_variation(out: &[f32]) -> f64 {
    let mut crossings = Vec::new();
    for i in 1..out.len() {
        if (out[i - 1] <= 0.0 && out[i] > 0.0) || (out[i - 1] >= 0.0 && out[i] < 0.0) {
            crossings.push(i as f64);
        }
    }
    let intervals: Vec<f64> = crossings.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = intervals.iter().sum::<f64>() / intervals.len() as f64;
    let var = intervals.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / intervals.len() as f64;
    var.sqrt() / mean
}

#[test]
fn the_rotors_follow_the_acceleration_and_braking_times() {
    let (mut rotary, mut memory) = setup();
    let mut p = params();
    p[MIC_ANGLE] = 90.0;
    p[SPEED] = 2.0;
    p[HORN_FAST] = 4.0;
    p[HORN_ACCEL] = 0.5;
    p[HORN_BRAKE] = 0.25;
    p[DRUM_FAST] = 1.0;
    p[DRUM_ACCEL] = 2.0;
    p[DRUM_BRAKE] = 1.0;
    let mut left = vec![0.0f32; 96];
    let mut right = vec![0.0f32; 96];
    let mut run = |rotary: &mut Rotary, p: &[f32; MAX_PARAMS], seconds: f64| {
        for _ in 0..(seconds * RATE / 96.0) as usize {
            rotary.run(p, &mut memory, &mut left, &mut right);
        }
    };
    // A first-order lag: after one time constant 1 - 1/e of the way to the target.
    let e = std::f64::consts::E;
    run(&mut rotary, &p, 0.5);
    assert!((rotary.horn_speed() - 4.0 * (1.0 - 1.0 / e)).abs() < 1e-3, "horn after one 0.5 s time constant: {}", rotary.horn_speed());
    assert!((rotary.drum_speed() - (1.0 - e.powf(-0.25))).abs() < 1e-3, "drum after 0.5 s of a 2 s lag: {}", rotary.drum_speed());
    run(&mut rotary, &p, 2.5);
    let (horn, drum) = (rotary.horn_speed(), rotary.drum_speed());
    assert!((horn - 4.0 * (1.0 - e.powf(-6.0))).abs() < 1e-3, "horn after six time constants: {horn}");
    assert!((drum - (1.0 - e.powf(-1.5))).abs() < 1e-3, "drum after 3 s of a 2 s lag: {drum}");
    // Stop: each rotor slows with its brake time constant.
    p[SPEED] = 0.0;
    run(&mut rotary, &p, 0.25);
    assert!((rotary.horn_speed() - horn / e).abs() < 1e-3, "horn after one 0.25 s brake time constant: {}", rotary.horn_speed());
    assert!((rotary.drum_speed() - drum * e.powf(-0.25)).abs() < 1e-3, "drum after 0.25 s of a 1 s brake: {}", rotary.drum_speed());
}

#[test]
fn the_amplitude_pattern_is_there() {
    let (mut rotary, mut memory) = setup();
    let mut p = horn_only();
    p[AM] = 1.0;
    let out = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    let tail = &out[2 * RATE as usize..];
    let (lo, hi) = envelope(tail, 480);
    let db = 20.0 * (hi / lo.max(1e-9)).log10();
    assert!(db > 6.0, "the horn's pattern swings {db:.1} dB peak to peak");
    p[AM] = 0.0;
    let (mut rotary, mut memory) = setup();
    let out = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    let (lo, hi) = envelope(&out[2 * RATE as usize..], 480);
    let db = 20.0 * (hi / lo.max(1e-9)).log10();
    assert!(db < 0.5, "without AM the envelope is flat: {db:.3} dB");
}

#[test]
fn the_doppler_is_there() {
    let (mut rotary, mut memory) = setup();
    let mut p = horn_only();
    p[DOPPLER] = 1.0;
    let out = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    let varied = crossing_variation(&out[RATE as usize..]);
    let (mut rotary, mut memory) = setup();
    p[DOPPLER] = 0.0;
    let out = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    let flat = crossing_variation(&out[RATE as usize..]);
    assert!(varied > 0.005, "the Doppler bends the crossings by {varied:.4}");
    assert!(flat < 0.001, "without Doppler the crossings are even: {flat:.5}");
}

#[test]
fn the_crossover_sends_each_band_to_its_own_rotor() {
    // The low band through the drum path, and through the horn path.
    let (mut rotary, mut memory) = setup();
    let drum_low = envelope(&render(&mut rotary, &mut memory, &drum_only(), 100.0, 3.0)[RATE as usize..], 480).1;
    let (mut rotary, mut memory) = setup();
    let horn_low = envelope(&render(&mut rotary, &mut memory, &horn_only(), 100.0, 3.0)[RATE as usize..], 480).1;
    assert!(drum_low > 0.1, "the drum path passes 100 Hz: {drum_low:.3}");
    assert!(horn_low < drum_low * 0.1, "the horn path is {:.1}x down at 100 Hz", drum_low / horn_low);
    // The high band through the horn path, and through the drum path.
    let (mut rotary, mut memory) = setup();
    let horn_high = envelope(&render(&mut rotary, &mut memory, &horn_only(), 5000.0, 3.0)[RATE as usize..], 480).1;
    let (mut rotary, mut memory) = setup();
    let drum_high = envelope(&render(&mut rotary, &mut memory, &drum_only(), 5000.0, 3.0)[RATE as usize..], 480).1;
    assert!(horn_high > 0.1, "the horn path passes 5 kHz: {horn_high:.3}");
    assert!(drum_high < horn_high * 0.1, "the drum path is {:.1}x down at 5 kHz", horn_high / drum_high);
}

#[test]
fn stop_holds_the_rotors() {
    let (mut rotary, mut memory) = setup();
    let mut p = horn_only();
    p[SPEED] = 2.0;
    let mut left = vec![0.0f32; 128];
    let mut right = vec![0.0f32; 128];
    for _ in 0..(RATE / 128.0) as usize {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    assert!(rotary.horn_speed() > 5.9, "the horn is at speed");
    p[SPEED] = 0.0;
    for _ in 0..(3.0 * RATE / 128.0) as usize {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    assert!(rotary.horn_speed().abs() < 1e-6, "the brake stops the horn");
    assert!(rotary.drum_speed().abs() < 1e-6, "the brake stops the drum");
    let horn = rotary.horn_angle();
    let drum = rotary.drum_angle();
    for _ in 0..(RATE / 128.0) as usize {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    assert!((rotary.horn_angle() - horn).abs() < 1e-9, "the horn holds its angle");
    assert!((rotary.drum_angle() - drum).abs() < 1e-9, "the drum holds its angle");
}

/// The level of `hz` in `out`, by a direct DFT at that one frequency.
fn level(out: &[f32], hz: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * hz / RATE;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in out.iter().enumerate() {
        re += x as f64 * (w * i as f64).cos();
        im -= x as f64 * (w * i as f64).sin();
    }
    (re * re + im * im).sqrt() / out.len() as f64
}

/// The FNV-1a digest of the first 4800 samples the kernel wrote before the drive existed (commit 60224b3,
/// `dsp/src/rotary.rs` at that commit, the same table and the same 1 kHz input as below).
const BEFORE_THE_DRIVE: u64 = 0x7b06_0d22_d86e_5f0c;

fn digest(out: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in out {
        h ^= x.to_bits() as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[test]
fn drive_zero_is_bit_identical() {
    // The drive at 0 is the output the kernel had before it: the same table, the same input, the same bits
    // (the digest of the pre-drive build), whatever the trims are.
    let mut p = horn_only();
    p[DRIVE] = 0.0;
    for trim in [0.0, 1.0, 2.0] {
        p[DRIVE_HORN] = trim;
        p[DRIVE_ROTOR] = trim;
        let (mut rotary, mut memory) = setup();
        let out = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
        assert_eq!(digest(&out[..4736]), BEFORE_THE_DRIVE, "drive 0 with the trims at {trim}");
    }
    // A table that never mentions the drive at all (all zero) renders the same as one that names it at 0.
    let (mut rotary, mut memory) = setup();
    let bare = render(&mut rotary, &mut memory, &params(), 1000.0, 3.0);
    let (mut rotary, mut memory) = setup();
    let mut zero = params();
    zero[DRIVE] = 0.0;
    zero[DRIVE_HORN] = 0.0;
    zero[DRIVE_ROTOR] = 0.0;
    let explicit = render(&mut rotary, &mut memory, &zero, 1000.0, 3.0);
    assert_eq!(bare, explicit);
    assert_eq!(digest(&explicit[..4736]), digest(&bare[..4736]));
}

#[test]
fn drive_raises_odd_and_even_harmonics() {
    // The window is the last 1000 samples before the end, and the tone is 1000 Hz (1000 periods in
    // 48000 samples) or 100 Hz (100 periods), so the DFT bins are exact and the tone's own leakage is
    // zero. The samples are the block the kernel last wrote, not a slice that starts mid-block.
    let measure = |out: &[f32], hz: f64| {
        let tail = &out[out.len() - 12000..];
        (level(tail, hz), level(tail, 2.0 * hz), level(tail, 3.0 * hz))
    };
    let mut p = horn_only();
    p[DRIVE] = 0.0;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    let (mut rotary, mut memory) = setup();
    let flat = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    p[DRIVE] = 1.0;
    let (mut rotary, mut memory) = setup();
    let driven = render(&mut rotary, &mut memory, &p, 1000.0, 3.0);
    let (f1, f2, f3) = measure(&flat, 1000.0);
    let (g1, g2, g3) = measure(&driven, 1000.0);
    println!("flat: 1 kHz {f1:.6}, 2 kHz {f2:.6}, 3 kHz {f3:.6}");
    println!("drive: 1 kHz {g1:.6}, 2 kHz {g2:.6}, 3 kHz {g3:.6}");
    // The fundamental is still there, and both the second (even) and the third (odd) harmonic are up.
    assert!(g1 > 0.05, "the fundamental is still there: {g1:.6}");
    assert!(g2 > f2 * 10.0 && g2 > 1e-4, "the even harmonic is up: {f2:.6} -> {g2:.6}");
    assert!(g3 > f3 * 10.0 && g3 > 1e-4, "the odd harmonic is up: {f3:.6} -> {g3:.6}");
    // The low band's rotor is driven too: its 2nd and 3rd harmonics are up as well.
    let mut q = drum_only();
    q[DRIVE] = 0.0;
    q[DRIVE_HORN] = 1.0;
    q[DRIVE_ROTOR] = 1.0;
    let (mut rotary, mut memory) = setup();
    let flat = render(&mut rotary, &mut memory, &q, 100.0, 3.0);
    q[DRIVE] = 1.0;
    let (mut rotary, mut memory) = setup();
    let driven = render(&mut rotary, &mut memory, &q, 100.0, 3.0);
    let (f1, f2, f3) = measure(&flat, 100.0);
    let (g1, g2, g3) = measure(&driven, 100.0);
    println!("low flat: 100 Hz {f1:.6}, 200 Hz {f2:.6}, 300 Hz {f3:.6}");
    println!("low drive: 100 Hz {g1:.6}, 200 Hz {g2:.6}, 300 Hz {g3:.6}");
    assert!(g1 > 0.01, "the low fundamental is still there: {g1:.6}");
    assert!(g2 > f2 * 10.0 && g2 > 1e-5, "the low even harmonic is up: {f2:.6} -> {g2:.6}");
    assert!(g3 > f3 * 10.0 && g3 > 1e-5, "the low odd harmonic is up: {f3:.6} -> {g3:.6}");
}

#[test]
fn the_drive_trims_stay_in_their_own_band() {
    // The horn trim at 0 and at 1, and the rotor trim at 0 and at 1, each measured in both bands.
    let render_band = |p: &[f32; MAX_PARAMS], hz: f64| {
        let (mut rotary, mut memory) = setup();
        let out = render(&mut rotary, &mut memory, p, hz, 3.0);
        level(&out[out.len() - 12000..], hz)
    };
    // The drum rotor alone: the horn level is 0, so what the horn trim does to the low band is measured
    // without the horn's own (crossover-leaked) low band in the way.
    let mut off = drum_only();
    off[DRIVE] = 1.0;
    off[DRIVE_HORN] = 0.0;
    off[DRIVE_ROTOR] = 0.0;
    let mut rotor = off;
    rotor[DRIVE_ROTOR] = 1.0;
    // The horn band is measured with the horn level up and the drum level down, the low band the other way
    // round, so each measurement sees the band it is about.
    let mut horn_band = off;
    horn_band[HORN_LEVEL] = 1.0;
    horn_band[DRUM_LEVEL] = 0.0;
    let (a, b) = (
        render_band(&horn_band, 5000.0),
        render_band(
            &{
                let mut q = horn_band;
                q[DRIVE_HORN] = 1.0;
                q
            },
            5000.0,
        ),
    );
    let (c, d) = (render_band(&off, 100.0), render_band(&rotor, 100.0));
    let (cross_h, cross_r) = (
        render_band(
            &{
                let mut q = off;
                q[DRIVE_HORN] = 1.0;
                q
            },
            100.0,
        ),
        render_band(
            &{
                let mut q = horn_band;
                q[DRIVE_ROTOR] = 1.0;
                q
            },
            5000.0,
        ),
    );
    println!("horn band: off {a:.6}, horn trim {b:.6}; low band: off {c:.6}, rotor trim {d:.6}");
    println!("horn trim on the low band: {cross_h:.6}; rotor trim on the horn band: {cross_r:.6}");
    // The curve compresses a loud tone's fundamental, so a driven band's level moves (down).
    assert!((b - a).abs() > a * 0.05, "the horn trim drives the horn band: {a:.6} -> {b:.6}");
    assert!((d - c).abs() > c * 0.05, "the rotor trim drives the low band: {c:.6} -> {d:.6}");
    // Each trim leaves the other band alone (within 1% of the change its own band saw).
    let cross_h = (cross_h - c).abs() / (b - a).abs().max(1e-9);
    let cross_r = (cross_r - a).abs() / (d - c).abs().max(1e-9);
    println!("horn trim's change in the low band: {cross_h:.5}; rotor trim's change in the horn band: {cross_r:.5}");
    assert!(cross_h < 0.01, "the horn trim stays out of the low band: {cross_h:.5}");
    assert!(cross_r < 0.01, "the rotor trim stays out of the horn band: {cross_r:.5}");
}

#[test]
fn the_drive_works_at_other_rates_and_at_the_control_limits() {
    // 44.1 kHz and 96 kHz, and the trims and the drive at both ends of their ranges.
    for rate in [44100.0, 96000.0] {
        for drive in [0.0, 1.0] {
            for trim in [0.0, 2.0] {
                let mut rotary = Rotary::new(rate);
                let mut memory = vec![0.0f32; Rotary::memory(rate)];
                rotary.clear(&mut memory);
                let mut p = horn_only();
                p[DRIVE] = drive;
                p[DRIVE_HORN] = trim;
                p[DRIVE_ROTOR] = trim;
                let mut left = vec![0.0f32; 128];
                let mut right = vec![0.0f32; 128];
                for i in 0..128 {
                    left[i] = 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate).sin() as f32;
                    right[i] = left[i];
                }
                for _ in 0..64 {
                    rotary.run(&p, &mut memory, &mut left, &mut right);
                }
                assert!(left.iter().all(|x| x.is_finite()), "{rate} Hz, drive {drive}, trim {trim}");
            }
        }
    }
    // Empty input is fine.
    let (mut rotary, mut memory) = setup();
    let mut p = horn_only();
    p[DRIVE] = 1.0;
    rotary.run(&p, &mut memory, &mut [], &mut []);
}

#[test]
fn the_drive_does_not_alias_audibly_at_48k() {
    // 7 kHz, near the organ's top wheel, driven hard through the horn: its 6th and 7th harmonics (42 and 49 kHz)
    // fold to 6 kHz and 1 kHz at 48 kHz unless the curve runs oversampled. 7000 periods in 48000 samples, so the
    // DFT bins are exact.
    let mut p = horn_only();
    p[DRIVE] = 1.0;
    p[DRIVE_HORN] = 2.0;
    let (mut rotary, mut memory) = setup();
    let out = render(&mut rotary, &mut memory, &p, 7000.0, 2.0);
    let tail = &out[out.len() - 48000..];
    let f = level(tail, 7000.0);
    let worst = [6000.0, 1000.0].iter().map(|&hz| level(tail, hz)).fold(0.0f64, f64::max);
    let db = 20.0 * (worst / f).log10();
    println!("7 kHz driven: the worst alias is {db:.1} dB under the tone");
    assert!(db < -60.0, "the drive aliases: {db:.1} dB");
    // The drum's curve runs at the base rate: 700 Hz driven hard, its 60th and 69th harmonics (42 and 48.3 kHz)
    // would fold to 6 kHz and 300 Hz.
    let mut q = drum_only();
    q[DRIVE] = 1.0;
    q[DRIVE_ROTOR] = 2.0;
    let (mut rotary, mut memory) = setup();
    let out = render(&mut rotary, &mut memory, &q, 700.0, 2.0);
    let tail = &out[out.len() - 48000..];
    let f = level(tail, 700.0);
    let worst = [6000.0, 300.0].iter().map(|&hz| level(tail, hz)).fold(0.0f64, f64::max);
    let db = 20.0 * (worst / f).log10();
    println!("700 Hz driven through the drum: the worst alias is {db:.1} dB under the tone");
    assert!(db < -60.0, "the drum's drive aliases: {db:.1} dB");
}

#[test]
fn the_rotary_goes_quiet_after_its_tail() {
    // A tone, then silence: not quiet while the tone plays or just after, quiet once the lines and the cabinet
    // have died away, and the output then is silence; a new tone wakes it.
    let p = horn_only();
    let (mut rotary, mut memory) = setup();
    let _ = render(&mut rotary, &mut memory, &p, 1000.0, 0.5);
    assert!(!rotary.quiet(), "quiet while a tone plays");
    let after = render(&mut rotary, &mut memory, &p, 0.0, 0.05);
    assert!(!rotary.quiet(), "quiet 50 ms after the tone");
    assert!(after.iter().any(|&x| x != 0.0), "the tail is there");
    let tail = render(&mut rotary, &mut memory, &p, 0.0, 0.2);
    assert!(rotary.quiet(), "not quiet 250 ms after the tone");
    let last = &tail[tail.len() - 128..];
    assert!(last.iter().all(|&x| x.abs() < 1e-6), "the output has not died away: {:?}", &last[..4]);
    let _ = render(&mut rotary, &mut memory, &p, 1000.0, 0.01);
    assert!(!rotary.quiet(), "a tone does not wake it");
}

#[test]
fn the_drive_delays_both_rotors_alike() {
    // With the drive engaged but next to nothing of the curve, the output is the undriven output 15 samples later,
    // the horn's 2x path and the drum's delay alike, so the crossover still sums flat (checked at the crossover
    // frequency, where both rotors carry the tone, and either side of it).
    for hz in [300.0, 800.0, 3000.0] {
        let mut p = horn_only();
        p[DRUM_LEVEL] = 1.0;
        p[DRIVE_HORN] = 1.0;
        p[DRIVE_ROTOR] = 1.0;
        let (mut rotary, mut memory) = setup();
        let off = render(&mut rotary, &mut memory, &p, hz, 0.5);
        p[DRIVE] = 1e-6;
        let (mut rotary, mut memory) = setup();
        let on = render(&mut rotary, &mut memory, &p, hz, 0.5);
        let worst = (12000..on.len()).map(|i| (on[i] - off[i - 15]).abs()).fold(0.0f32, f32::max);
        // The two half-bands' passband ripple is a few hundredths of a dB: 3e-3 of a 0.5 tone is 0.05 dB.
        assert!(worst < 3e-3, "{hz} Hz: the driven output is not the dry one 15 samples later (worst {worst})");
    }
}

#[test]
fn the_models_are_the_cited_numbers() {
    // Model 0 is setBfree's default geometry (b_whirl/whirl.c, initValues: hornRadiusCm 19.2 and drumRadiusCm 22.0,
    // lines 94-95). Model 1, Custom, is the neutral voicing the panel starts from, not a sourced one. Models 2-4,
    // Yamaha VCM Studio, Classic and Overdrive, are measured (tests/rotary_vcm.rs compares them with the reference);
    // setBfree and Custom have no measured cabinet.
    let models = common::shipped_all();
    assert_eq!(models.len(), 7, "the model list is setBfree, Custom, the three Yamaha VCM types, and Rotary Speaker 1 and 2");
    assert!(models[0].cabinet.is_none() && models[1].cabinet.is_none() && models[2..].iter().all(|m| m.cabinet.is_some()));
    assert_eq!(models[0].horn_radius, 0.192, "model 0 horn radius is setBfree's 19.2 cm");
    assert_eq!(models[0].drum_radius, 0.22, "model 0 drum radius is setBfree's 22 cm");
    assert_eq!(models[0], Model::DEFAULT, "built-in default matches setBfree");
    assert_eq!(models[1].horn_radius, 0.20, "Custom's horn radius is unchanged");
    assert_eq!(models[1].drum_radius, 0.15, "Custom's drum radius is unchanged");
}

#[test]
fn set_model_switches_the_active_voicing() {
    let models = common::shipped_all();
    let mut p = horn_only();
    p[DOPPLER] = 1.0;
    p[AM] = 1.0;
    let (mut rotary, mut memory) = setup();
    rotary.set_model(models[4]);
    let last = render(&mut rotary, &mut memory, &p, 700.0, 0.5);
    let (mut rotary, mut memory) = setup();
    rotary.set_model(models[0]);
    assert_ne!(render(&mut rotary, &mut memory, &p, 700.0, 0.5), last, "the two models render alike");
}

#[test]
fn the_crossover_glides_as_fast_as_the_other_controls() {
    // The horn alone, so a 1.5 kHz tone (between the two crossovers) falls in level when the crossover passes it.
    // Its period is 32 frames, so each render goes on where the last one stopped.
    let level = |out: &[f32]| (out.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
    let mut p = horn_only();
    let settled = |hz: f32| {
        let (mut rotary, mut memory) = setup();
        let mut p = horn_only();
        p[CROSSOVER] = hz;
        level(&render(&mut rotary, &mut memory, &p, 1500.0, 0.5)[12000..])
    };
    let (low, high) = (settled(800.0), settled(2000.0));
    assert!(high < 0.6 * low, "{high} against {low}");
    let (mut rotary, mut memory) = setup();
    render(&mut rotary, &mut memory, &p, 1500.0, 0.5);
    p[CROSSOVER] = 2000.0;
    // 30 ms: the 20 ms glide and the filters' settling.
    let glide = render(&mut rotary, &mut memory, &p, 1500.0, 0.03);
    let after = level(&render(&mut rotary, &mut memory, &p, 1500.0, 0.1));
    assert!((after / high - 1.0).abs() < 0.02, "30 ms after the change: {after}, settled {high}");
    // No click: no step larger than the tone's own at its full level.
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (mut rotary, mut memory) = setup();
    let steady = step(&render(&mut rotary, &mut memory, &horn_only(), 1500.0, 0.5)[12000..]);
    assert!(step(&glide) <= 1.05 * steady, "a step of {} in the glide, {steady} before it", step(&glide));
}
