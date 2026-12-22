// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checks every effect kernel can be put through: its gains, and what must hold at any setting.
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};
use std::f64::consts::PI;

pub type Params = [f32; MAX_PARAMS];

pub fn params(p: &[f32]) -> Params {
    let mut all = [0.0; MAX_PARAMS];
    all[..p.len()].copy_from_slice(p);
    all
}

pub fn with(p: &[f32], set: &[(usize, f32)]) -> Params {
    let mut p = params(p);
    for &(i, v) in set {
        p[i] = v;
    }
    p
}

/// The left output for `level` times a sine at `hz` on both inputs.
pub fn run<K: Kernel>(rate: f64, seconds: f64, hz: f64, level: f64, p: impl Fn(f64) -> Params) -> Vec<f32> {
    let mut k = K::new(rate);
    let mut memory = vec![0.0; K::memory(rate)];
    k.initialize(&p(0.0), &mut memory);
    let mut out = Vec::new();
    for b in 0..(seconds * rate) as usize / BLOCK {
        let mut l: [f32; BLOCK] = std::array::from_fn(|i| (level * (2.0 * PI * hz * (b * BLOCK + i) as f64 / rate).sin()) as f32);
        let mut r = l;
        k.process(&p((b * BLOCK) as f64 / rate), 120.0, &mut memory, &mut l, &mut r);
        out.extend(l);
    }
    out
}

/// The gain at `hz` for a quiet sine, its harmonics and hum left out.
pub fn gain_db<K: Kernel>(rate: f64, hz: f64, p: Params) -> f64 {
    let out = run::<K>(rate, 0.6, hz, 0.0005, |_| p);
    // Whole periods.
    let n = ((0.3 * hz).floor() * rate / hz).round() as usize;
    let tail = &out[out.len() - n..];
    let (mut c, mut s) = (0.0, 0.0);
    for (i, &x) in tail.iter().enumerate() {
        let w = 2.0 * PI * hz * i as f64 / rate;
        c += x as f64 * w.cos();
        s += x as f64 * w.sin();
    }
    20.0 * (2.0 * c.hypot(s) / n as f64 / 0.0005).log10()
}

/// Gains read from the instrument's renders at 100 Hz, 1 kHz and 5 kHz.
pub fn matches<K: Kernel>(p: &[f32], want: [f64; 3], within: f64) {
    for (hz, want) in [100.0, 1000.0, 5000.0].into_iter().zip(want) {
        let db = gain_db::<K>(44100.0, hz, params(p));
        // The reading from noise is less sure in the lows.
        let within = if hz < 200.0 { 2.0 * within } else { within };
        assert!((db - want).abs() < within, "{} {p:?} {hz} Hz: {db}, measured {want}", std::any::type_name::<K>());
    }
}

pub fn holds_across_rates<K: Kernel>(p: &[f32]) {
    for hz in [100.0, 1000.0, 5000.0] {
        let db = gain_db::<K>(44100.0, hz, params(p));
        for rate in [48000.0, 96000.0] {
            let there = gain_db::<K>(rate, hz, params(p));
            assert!((there - db).abs() < 1.0, "{} {rate} {hz}: {there}, {db} at 44.1 kHz", std::any::type_name::<K>());
        }
    }
}

/// Every parameter at its top or at 0, one by one flipped, hit with a loud square wave, then left alone.
pub fn extremes<K: Kernel>(top: &[f32]) {
    let zero = vec![0.0; top.len()];
    for rate in [44100.0, 96000.0] {
        for (base, other) in [(top, &zero[..]), (&zero[..], top)] {
            for i in 0..=top.len() {
                let flipped = [(i, *other.get(i).unwrap_or(&0.0))];
                let p = with(base, if i < top.len() { &flipped } else { &[] });
                let mut k = K::new(rate);
                let mut memory = vec![0.0; K::memory(rate)];
                k.initialize(&p, &mut memory);
                let mut rested = false;
                for b in 0..(30.0 * rate) as usize / BLOCK {
                    let loud = ((b * BLOCK) as f64) < 0.2 * rate;
                    let mut l = [if !loud {
                        0.0
                    } else if b % 6 < 3 {
                        2.0
                    } else {
                        -2.0
                    }; BLOCK];
                    let mut r = l;
                    k.process(&p, 120.0, &mut memory, &mut l, &mut r);
                    assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 100.0), "{} {p:?}", std::any::type_name::<K>());
                    rested = !loud && k.at_rest();
                    if rested {
                        break;
                    }
                }
                assert!(rested, "{} at {rate} never rests: {:?}", std::any::type_name::<K>(), &p[..top.len()]);
            }
        }
    }
}

/// Silence in is silence out, from the first frame, and after each switch.
pub fn silent<K: Kernel>(p: &[f32], top: &[f32]) {
    for (i, &top) in top.iter().enumerate() {
        let out = run::<K>(48000.0, 0.5, 100.0, 0.0, |t| with(p, &[(i, if t < 0.2 { p[i] } else { top })]));
        let most = out.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        assert!(most < 1e-6, "{} parameter {i}: {most}", std::any::type_name::<K>());
    }
}

/// Each parameter jumping between its ordinary setting and its top, against the larger step of the two held still.
pub fn clicks<K: Kernel>(p: &[f32], top: &[f32]) {
    let largest = |x: &[f32]| x[9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    for (i, &top) in top.iter().enumerate() {
        let (a, b) = (params(p), with(p, &[(i, top)]));
        let still = [a, b].map(|p| largest(&run::<K>(48000.0, 0.6, 100.0, 0.01, |_| p))).into_iter().fold(0.0, f32::max);
        let moving = largest(&run::<K>(48000.0, 1.4, 100.0, 0.01, |t| if (t * 5.0) as i32 % 2 == 0 { a } else { b }));
        assert!(moving < 4.0 * still + 0.003, "{} parameter {i}: {moving}, {still} when still", std::any::type_name::<K>());
    }
}
