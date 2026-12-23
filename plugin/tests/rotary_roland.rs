// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Roland VK Rotary item against its reference, and what an enclosure's motors must do.
use oscairn_effects::rotary_model;
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use std::path::Path;

const RATE: f64 = 48000.0;

fn vk(rate: f64) -> (Rotary, Vec<f32>, [f32; MAX_PARAMS]) {
    let item =
        rotary_model::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Roland/Roland VK Rotary.orotary-model/model.json").canonicalize().unwrap())
            .unwrap();
    let mut p = [0.0; MAX_PARAMS];
    for (i, v) in item.defaults.into_iter().enumerate() {
        p[HORN_SLOW + i] = v as f32;
    }
    // The item's own settings: Spread 10 and full levels, the depths at the panel's defaults.
    for (i, v) in [(HORN_LEVEL, 1.0), (DRUM_LEVEL, 1.0), (DOPPLER, 0.7), (AM, 0.7), (MIC_DISTANCE, 0.42), (MIC_ANGLE, 180.0), (TONE, 0.5), (MIX, 1.0)] {
        p[i] = v;
    }
    let mut r = Rotary::new(rate);
    r.set_model(item.model);
    (r, vec![0.0; Rotary::memory(rate)], p)
}

/// `(sample, left, right)` of the reference with its default settings, switched to Fast from a standstill, for a click
/// on the left input at sample 100 and every 4800 after it.
#[rustfmt::skip]
const REFERENCE: [(usize, f32, f32); 24] = [
    (103, 0.08714, 0.08714), (109, -0.09352, -0.09352), (160, 0.01108, 0.01108), (185, 0.00662, 0.00662), (200, 0.07808, 0.07806),
    (230, 0.00094, 0.00094), (14503, 0.11106, 0.06322), (14509, -0.11922, -0.06783), (14560, 0.00706, 0.00847), (14585, 0.00347, -0.04492),
    (14600, 0.00498, 0.02401), (14630, -0.00865, -0.00675), (28903, 0.06898, 0.10531), (28909, -0.07398, -0.11306), (28960, 0.00642, 0.00534),
    (28985, 0.06194, 0.00593), (29000, 0.02321, 0.00372), (29030, -0.00574, 0.02373), (43303, 0.10440, 0.06988), (43309, -0.11199, -0.07506),
    (43360, 0.01355, 0.01452), (43385, 0.00708, 0.07094), (43400, 0.00196, 0.01561), (43430, 0.02377, -0.00976),
];

#[test]
fn it_answers_a_click_as_the_reference_does() {
    let (mut r, mut memory, mut p) = vk(RATE);
    p[SPEED] = 2.0;
    let mut left: Vec<f32> = (0..48000).map(|i| if i % 4800 == 100 { 1.0 } else { 0.0 }).collect();
    let mut right = vec![0.0; left.len()];
    for (l, r_) in left.chunks_mut(64).zip(right.chunks_mut(64)) {
        r.run(&p, &mut memory, l, r_);
    }
    for (i, l, r) in REFERENCE {
        assert!((left[i] - l).abs() < 5e-4 && (right[i] - r).abs() < 5e-4, "sample {i}: {}, {}; measured {l}, {r}", left[i], right[i]);
    }
}

#[test]
fn its_motors_ramp_at_a_constant_rate() {
    for rate in [44100.0, 96000.0] {
        let (mut r, mut memory, mut p) = vk(rate);
        let mut go = |r: &mut Rotary, p: &[f32; MAX_PARAMS], seconds: f64| {
            for _ in 0..(seconds * rate / 64.0) as usize {
                r.run(p, &mut memory, &mut [0.0; 64], &mut [0.0; 64]);
            }
        };
        p[SPEED] = 1.0;
        go(&mut r, &p, 3.0);
        assert!((r.horn_speed() - 0.7).abs() < 1e-6 && (r.drum_speed() - 0.6).abs() < 1e-6);
        // Halfway up in half the time, there when it is over.
        p[SPEED] = 2.0;
        go(&mut r, &p, p[HORN_ACCEL] as f64 / 2.0);
        assert!((r.horn_speed() - 3.85).abs() < 0.03, "{}", r.horn_speed());
        go(&mut r, &p, p[DRUM_ACCEL] as f64);
        assert_eq!((r.horn_speed(), r.drum_speed()), (7.0, 6.0));
        p[SPEED] = 0.0;
        go(&mut r, &p, 3.0);
        assert_eq!((r.horn_speed(), r.drum_speed()), (0.0, 0.0));
    }
}

#[test]
fn it_stays_finite_at_every_extreme_and_falls_silent() {
    const TOPS: [(usize, f32, f32); 9] = [
        (DOPPLER, 0.0, 1.0),
        (AM, 0.0, 1.0),
        (MIC_ANGLE, 0.0, 180.0),
        (TONE, 0.0, 1.0),
        (CROSSOVER, 200.0, 2000.0),
        (HORN_FAST, 2.0, 14.0),
        (HORN_ACCEL, 0.05, 40.0),
        (DRIVE, 0.0, 1.0),
        (OUTPUT, -60.0, 12.0),
    ];
    for rate in [22050.0, 44100.0, 192000.0] {
        for (i, low, high) in TOPS {
            for v in [low, high] {
                let (mut r, mut memory, mut p) = vk(rate);
                (p[SPEED], p[i]) = (2.0, v);
                let mut last = 0.0f32;
                for b in 0..(rate / 64.0) as usize {
                    let x = if b > (0.3 * rate / 64.0) as usize { 0.0 } else { [1.0, -1.0][b / 3 % 2] };
                    let (mut l, mut ri) = ([x; 64], [x; 64]);
                    r.run(&p, &mut memory, &mut l, &mut ri);
                    last = l.iter().chain(&ri).fold(0.0, |a, y| a.max(y.abs()));
                    assert!(last < 40.0, "parameter {i} at {v}, {rate} Hz: {last}");
                }
                assert!(last < 1e-5 && r.quiet(), "parameter {i} at {v}, {rate} Hz still sounds: {last}");
            }
        }
    }
}
