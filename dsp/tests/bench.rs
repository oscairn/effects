// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rotary kernel's cost: 128-frame blocks at 48 kHz, in microseconds per block. Run with
//! `cargo test --release --offline -p oscairn-effects-dsp --test bench -- --nocapture`.
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;

const RATE: f64 = 48000.0;
const BLOCK: usize = 128;

#[test]
fn bench_rotary() {
    let mut rotary = Rotary::new(RATE);
    let mut memory = vec![0.0f32; Rotary::memory(RATE)];
    rotary.clear(&mut memory);
    let mut p = [0.0f32; MAX_PARAMS];
    p[SPEED] = 2.0;
    p[HORN_FAST] = 6.0;
    p[HORN_ACCEL] = 0.5;
    p[HORN_BRAKE] = 0.5;
    p[DRUM_FAST] = 1.0;
    p[DRUM_ACCEL] = 0.5;
    p[DRUM_BRAKE] = 0.5;
    p[HORN_LEVEL] = 0.8;
    p[DRUM_LEVEL] = 0.8;
    p[CROSSOVER] = 800.0;
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 1.0;
    p[MIC_ANGLE] = 90.0;
    p[TONE] = 0.5;
    p[MIX] = 1.0;
    let mut left = vec![0.0f32; BLOCK];
    let mut right = vec![0.0f32; BLOCK];
    // Warm up: the rotors at speed, the filters settled.
    for _ in 0..(RATE / BLOCK as f64) as usize {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    let mut best = f64::MAX;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..4000 {
            rotary.run(&p, &mut memory, &mut left, &mut right);
        }
        let us = start.elapsed().as_secs_f64() * 1e6 / 4000.0;
        best = best.min(us);
    }
    println!("rotary, 128-frame blocks at 48 kHz: {best:.3} us/block");
}
