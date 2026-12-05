// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rotary kernel's behaviour: the rotors follow their acceleration and braking times, the Doppler and the
//! amplitude pattern are there, the crossover sends each band to its own rotor, and Stop holds the rotors.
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
    p[HORN_ACCEL] = 2.0;
    p[HORN_BRAKE] = 1.0;
    p[DRUM_FAST] = 1.0;
    p[DRUM_ACCEL] = 4.0;
    p[DRUM_BRAKE] = 4.0;
    let mut left = vec![0.0f32; 128];
    let mut right = vec![0.0f32; 128];
    let second = (RATE / 128.0) as usize;
    for _ in 0..second {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    // Half of the way to fast after half of the acceleration time.
    assert!((rotary.horn_speed() - 2.0).abs() < 1e-3, "horn after 1 s of a 2 s spin-up: {}", rotary.horn_speed());
    assert!((rotary.drum_speed() - 0.25).abs() < 1e-3, "drum after 1 s of a 4 s spin-up: {}", rotary.drum_speed());
    for _ in 0..second {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    assert!((rotary.horn_speed() - 4.0).abs() < 1e-3, "horn at full speed: {}", rotary.horn_speed());
    assert!((rotary.drum_speed() - 0.5).abs() < 1e-3, "drum at half speed: {}", rotary.drum_speed());
    p[SPEED] = 0.0;
    for _ in 0..second {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    // A brake of 1 s from fast: the horn is at rest, the drum (4 s) at a quarter.
    assert!(rotary.horn_speed().abs() < 1e-6, "horn braked in 1 s: {}", rotary.horn_speed());
    assert!((rotary.drum_speed() - 0.25).abs() < 1e-3, "drum after 1 s of a 4 s brake: {}", rotary.drum_speed());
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
