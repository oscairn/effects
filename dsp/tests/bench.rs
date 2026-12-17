// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rotary kernel's and the overdrive kernel's cost: 128-frame blocks at 48 kHz, in microseconds per block,
//! with the drive off and on, and each Yamaha VCM model with its background noise off and on.
//! Run with `cargo test --release --offline -p oscairn-effects-dsp --test bench -- --nocapture`.
use oscairn_effects_dsp::overdrive::Overdrive;
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;

const RATE: f64 = 48000.0;
const BLOCK: usize = 128;

fn table(drive: f32) -> [f32; MAX_PARAMS] {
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
    p[DRIVE] = drive;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    p
}

mod common;
fn bench(drive: f32) -> f64 {
    bench_table(table(drive))
}

fn bench_table(p: [f32; MAX_PARAMS]) -> f64 {
    let mut rotary = Rotary::new(RATE);
    rotary.set_model(common::shipped(p[MODEL].round().max(0.0) as usize));
    let mut memory = vec![0.0f32; Rotary::memory(RATE)];
    rotary.clear(&mut memory);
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
    best
}

#[test]
fn bench_rotary() {
    let off = bench(0.0);
    let on = bench(1.0);
    println!("rotary, 128-frame blocks at 48 kHz: drive off {off:.3} us/block, drive on {on:.3} us/block");
    // The Yamaha VCM models (Studio, Classic, Overdrive) at Drive 0.5, with the background noise off and on.
    for model in [2.0f32, 3.0, 4.0] {
        let mut p = table(0.5);
        p[MODEL] = model;
        p[CROSSOVER] = 400.0;
        p[NOISE] = NOISE_OFF_DB;
        let quiet = bench_table(p);
        p[NOISE] = -40.0;
        let noisy = bench_table(p);
        println!("rotary model {model}: noise off {quiet:.3} us/block, noise on {noisy:.3} us/block");
    }
}

fn bench_overdrive(drive: f32) -> f64 {
    let mut p = [0.0f32; MAX_PARAMS];
    p[oscairn_effects_dsp::overdrive::DRIVE] = drive;
    p[oscairn_effects_dsp::overdrive::OUTPUT] = 0.0;
    p[oscairn_effects_dsp::overdrive::MIX] = 1.0;
    let mut overdrive = Overdrive::new(RATE);
    let mut left = vec![0.0f32; BLOCK];
    let mut right = vec![0.0f32; BLOCK];
    // Warm up: the path's history current, the controls settled.
    for _ in 0..(RATE / BLOCK as f64) as usize {
        overdrive.run(&p, &mut left, &mut right);
    }
    let mut best = f64::MAX;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..4000 {
            overdrive.run(&p, &mut left, &mut right);
        }
        let us = start.elapsed().as_secs_f64() * 1e6 / 4000.0;
        best = best.min(us);
    }
    best
}

#[test]
fn bench_overdrive_kernel() {
    let off = bench_overdrive(0.0);
    let on = bench_overdrive(1.0);
    println!("overdrive, 128-frame blocks at 48 kHz: drive off {off:.3} us/block, drive on {on:.3} us/block (A53 not measured)");
}
