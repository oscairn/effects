// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hall A's decay and the tank modes' Mix against values measured on the reference (oscairn/effects#23, #22).
use oscairn_effects_dsp::rev_x_hall::RevXHall;
use oscairn_effects_dsp::tank::{HallB, StageA};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};
use std::f64::consts::PI;

const RATE: f64 = 44100.0;

/// The response to a unit impulse in both inputs, left and right.
fn impulse<K: Kernel>(settings: &[f32], seconds: f64) -> [Vec<f32>; 2] {
    impulse_at::<K>(RATE, settings, seconds)
}

fn impulse_at<K: Kernel>(rate: f64, settings: &[f32], seconds: f64) -> [Vec<f32>; 2] {
    let mut p = [0.0; MAX_PARAMS];
    p[..settings.len()].copy_from_slice(settings);
    let mut k = K::new(rate);
    let mut m = vec![0.0; K::memory(rate)];
    k.initialize(&p, &mut m);
    let mut out = [vec![], vec![]];
    for b in 0..(seconds * rate) as usize / BLOCK {
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        if b == 0 {
            (l[0], r[0]) = (1.0, 1.0);
        }
        k.process(&p, 120.0, &mut m, &mut l, &mut r);
        out[0].extend(l);
        out[1].extend(r);
    }
    out
}

/// The decay time (s) in the octave at `hz`: the backward-integrated energy's slope from -5 to -35 dB.
fn decay(x: &[Vec<f32>; 2], hz: f64) -> f64 {
    decay_at(RATE, x, hz)
}

fn decay_at(rate: f64, x: &[Vec<f32>; 2], hz: f64) -> f64 {
    let w = 2.0 * PI * hz / rate;
    let al = w.sin() / (2.0 * 1.4);
    let (b0, a1, a2) = (al / (1.0 + al), -2.0 * w.cos() / (1.0 + al), (1.0 - al) / (1.0 + al));
    let mut z = [[0.0; 4]; 2];
    let mut e: Vec<f64> = (0..x[0].len())
        .map(|i| {
            let mut v = 0.5 * (x[0][i] as f64 + x[1][i] as f64);
            for z in &mut z {
                let y = b0 * (v - z[1]) - a1 * z[2] - a2 * z[3];
                *z = [v, z[0], y, z[2]];
                v = y;
            }
            v * v
        })
        .collect();
    for i in (0..e.len() - 1).rev() {
        e[i] += e[i + 1];
    }
    let db: Vec<f64> = e.iter().map(|v| 10.0 * (v / e[0]).log10()).collect();
    let (from, to) = (db.iter().position(|&v| v <= -5.0).unwrap(), db.iter().position(|&v| v <= -35.0).unwrap());
    let n = (to - from) as f64;
    let (mt, md) = (n / 2.0, db[from..to].iter().sum::<f64>() / n);
    let (mut st, mut sd) = (0.0, 0.0);
    for (i, v) in db[from..to].iter().enumerate() {
        let t = i as f64 - mt;
        st += t * t;
        sd += t * (v - md);
    }
    -60.0 / (sd / st * rate)
}

/// Reverb time (s), room size, and the reference's decay times at 250 Hz, 1 and 4 kHz (s) at the default of the rest.
const REFERENCE: [(f32, f32, [f64; 3]); 8] = [
    (1.1, 8.0, [0.41, 0.41, 0.39]),
    (1.9, 29.0, [1.69, 1.75, 1.51]),
    (3.5, 29.0, [2.90, 2.91, 2.41]),
    (4.3, 0.0, [1.29, 1.43, 1.26]),
    (4.3, 31.0, [3.65, 3.68, 2.96]),
    (5.5, 8.0, [2.05, 2.14, 1.77]),
    (9.5, 0.0, [1.82, 2.00, 1.74]),
    (9.5, 29.0, [4.71, 4.92, 3.63]),
];

/// Hall A's settings: time, diffusion, initial delay, HPF, LPF, size, high ratio, low ratio, decay.
fn hall(time: f32, size: f32) -> [f32; 9] {
    [time, 10.0, 67.8, 90.0, 5600.0, size, 0.8, 0.7, 55.0]
}

#[test]
fn hall_a_decays_as_the_reference_over_time_and_size() {
    let bands = [250.0, 1000.0, 4000.0];
    for (time, size, want) in REFERENCE {
        let x = impulse::<RevXHall>(&hall(time, size), 2.5 * want[0] + 0.5);
        for (hz, want) in bands.iter().zip(want) {
            let got = decay(&x, *hz);
            assert!((got / want - 1.0).abs() < 0.08, "time {time} s, size {size}, {hz} Hz: {got:.2} s against {want:.2} s");
        }
    }
}

#[test]
fn hall_a_decays_the_same_at_other_rates() {
    for (time, size) in [(1.9, 29.0), (9.5, 0.0)] {
        let q = hall(time, size);
        let at = |rate: f64| impulse_at::<RevXHall>(rate, &q, 2.5 * time as f64 + 0.5);
        let base = at(RATE);
        for rate in [48000.0, 96000.0] {
            let x = at(rate);
            for hz in [250.0, 1000.0, 4000.0] {
                let (want, got) = (decay(&base, hz), decay_at(rate, &x, hz));
                assert!((got / want - 1.0).abs() < 0.03, "{rate} Hz, time {time} s, size {size}, {hz} Hz: {got:.2} s against {want:.2} s");
            }
        }
    }
}

#[test]
fn hall_a_dies_away_at_its_longest_settings() {
    for size in [0.0, 8.0, 31.0] {
        let mut q = hall(18.0, size);
        (q[6], q[7]) = (1.0, 1.4); // no high damping, the most low boost in the loop
        let x = impulse::<RevXHall>(&q, 30.0);
        let energy = |from: usize| x[0][from * 44100..(from + 5) * 44100].iter().map(|&v| v as f64 * v as f64).sum::<f64>();
        assert!(energy(20) < 0.5 * energy(5), "size {size}: {} then {}", energy(5), energy(20));
    }
}

#[test]
fn tank_mix_follows_the_reference() {
    fn check<K: Kernel>() {
        let at = |mix: f32| impulse::<K>(&[2.1, 10.0, 12.7, 90.0, 5600.0, 0.1, 4.0, -14.0, 0.8, mix], 1.0);
        let wet_only = at(63.0);
        // Mix, and the dry and wet gains measured on the reference's insertion (the same on the hall and the stage)
        for (mix, dry, wet) in [
            (-63.0, 1.0, 0.0),
            (-48.0, 1.0, 0.056),
            (-32.0, 1.0, 0.242),
            (-16.0, 1.0, 0.556),
            (0.0, 1.0, 1.0),
            (16.0, 0.556, 1.0),
            (32.0, 0.242, 1.0),
            (48.0, 0.057, 1.0),
            (63.0, 0.0, 1.0),
        ] {
            let x = at(mix);
            assert!((x[0][0] - dry).abs() < 0.002, "Mix {mix}: dry {}", x[0][0]);
            let (dot, own) = x[0][1..].iter().zip(&wet_only[0][1..]).fold((0.0, 0.0), |(d, o), (a, b)| (d + a * b, o + b * b));
            assert!((dot / own - wet).abs() < 0.002, "Mix {mix}: wet {}", dot / own);
        }
    }
    check::<HallB>();
    check::<StageA>();
}
