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

/// What a change of the five-band EQ costs at 48 kHz, where its design is fitted to the 44.1 kHz response over many
/// blocks: the dearest 128-frame block from the change to the end of its fit (each block's time the best of five
/// passes, so another program's work does not count), and how long until the new design plays.
#[test]
fn bench_rate_match_blocks() {
    use oscairn_effects_dsp::eqs::FiveBandEq;
    use oscairn_effects_dsp::Kernel;
    let table = |i: usize, bands: usize| {
        let mut p = [0.0f32; MAX_PARAMS];
        p[..14].copy_from_slice(&[100.0, 6.0, 1.0, 400.0, -6.0, 2.0, 2500.0, 4.0, 1.0, 6000.0, -8.0, 9000.0, 3.0, 0.0]);
        for k in 0..bands {
            // far from the setting before: frequency, gain and Q
            let at = i + 5 * k;
            let (f, g, q) = [(6, 7, 5), (3, 4, 2), (9, 10, 8), (0, 1, 1), (11, 12, 12)][k];
            p[f] = 100.0 * 160f32.powf((at * 7 % 16) as f32 / 15.0);
            if k < 3 {
                p[q] = [0.5, 1.0, 4.0, 16.0][at / 4 % 4];
            }
            p[g] = [-12.0, -6.0, 6.0, 12.0][at % 4];
        }
        p
    };
    let (mut left, mut right) = ([0.1f32; 16], [0.1f32; 16]);
    for bands in [1, 5] {
        let mut worst: Vec<Vec<f64>> = vec![Vec::new(); 64];
        let mut idle = f64::MAX;
        for _ in 0..5 {
            let mut eq = FiveBandEq::new(RATE);
            eq.initialize(&table(63, bands), &mut []);
            for (i, blocks) in worst.iter_mut().enumerate() {
                let p = table(i, bands);
                let mut n = 0;
                loop {
                    let start = std::time::Instant::now();
                    for _ in 0..BLOCK / 16 {
                        eq.process(&p, 120.0, &mut [], &mut left, &mut right);
                    }
                    let us = start.elapsed().as_secs_f64() * 1e6;
                    if blocks.len() == n {
                        blocks.push(us);
                    }
                    blocks[n] = blocks[n].min(us);
                    n += 1;
                    if eq.at_rest() && n > 2 {
                        break;
                    }
                }
                idle = idle.min(blocks[n - 1]);
            }
        }
        let mut peaks: Vec<f64> = worst.iter().map(|b| b.iter().copied().fold(0.0, f64::max)).collect();
        let mut lengths: Vec<usize> = worst.iter().map(Vec::len).collect();
        peaks.sort_by(f64::total_cmp);
        lengths.sort();
        let ms = |blocks: usize| (blocks * BLOCK) as f64 / RATE * 1e3;
        println!(
            "five-band EQ, {bands} of 5 bands jump, dearest 128-frame block: worst {:.1} us, median {:.1} us (without a change {idle:.1} us); the new design plays after {:.0} ms at worst, median {:.0} ms",
            peaks[63],
            peaks[32],
            ms(lengths[63]),
            ms(lengths[32])
        );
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
