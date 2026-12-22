// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rooms, the plate, the gated, reverse and shimmer reverbs, the space simulator, the damper resonance and the SPX
//! Hall's feedback: against values measured on the
//! reference, and what every kernel owes its host (finite over its whole range, silent on silence, no click, no
//! allocation).
use oscairn_effects_dsp::burst::{GatedReverb, OscairnGated, OscairnReverse, ReverseReverb};
use oscairn_effects_dsp::comb_room::{OscairnSpace, R3Plate, R3Room, SpaceSimulator, SpxRoom};
use oscairn_effects_dsp::damper::{DamperResonance, OscairnDamper};
use oscairn_effects_dsp::rev_x_room::RevXRoom;
use oscairn_effects_dsp::shimmer::{params as shimmer, OscairnShimmer, ShimmerReverb};
use oscairn_effects_dsp::tank::{HallB, HallC};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;

const RATE: f64 = 44100.0;

thread_local!(static ALLOCS: Cell<usize> = const { Cell::new(0) });

/// Counts per thread, so the tests that run beside the counting one do not disturb it.
struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.with(|n| n.set(n.get() + 1));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// A kernel with its parameters and memory. The memory starts dirty: `initialize` has to clear it.
struct Rig<K> {
    k: K,
    p: [f32; MAX_PARAMS],
    m: Vec<f32>,
}

impl<K: Kernel> Rig<K> {
    fn new(settings: &[f32], rate: f64) -> Rig<K> {
        assert_eq!(settings.len(), K::PARAMS);
        let mut p = [0.0; MAX_PARAMS];
        p[..settings.len()].copy_from_slice(settings);
        let mut rig = Rig { k: K::new(rate), p, m: vec![7.0; K::memory(rate)] };
        rig.k.initialize(&rig.p, &mut rig.m);
        rig
    }
    /// Runs `x` into both inputs.
    fn run(&mut self, x: &[f32]) -> [Vec<f32>; 2] {
        let mut out = [Vec::with_capacity(x.len()), Vec::with_capacity(x.len())];
        for x in x.chunks_exact(BLOCK) {
            let mut l: [f32; BLOCK] = x.try_into().unwrap();
            let mut r = l;
            self.k.process(&self.p, 120.0, &mut self.m, &mut l, &mut r);
            out[0].extend(l);
            out[1].extend(r);
        }
        out
    }
}

/// The response to a unit impulse in both inputs, from its onset (the first sample above 2 % of the peak).
fn impulse<K: Kernel>(settings: &[f32], seconds: f64) -> [Vec<f32>; 2] {
    let mut x = vec![0.0; (seconds * RATE) as usize / BLOCK * BLOCK];
    x[0] = 1.0;
    let mut y = Rig::<K>::new(settings, RATE).run(&x);
    let peak = y.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
    let onset = (0..x.len()).find(|&i| y[0][i].abs().max(y[1][i].abs()) > 0.02 * peak).unwrap();
    for y in &mut y {
        y.drain(..onset);
    }
    y
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&v| v as f64 * v as f64).sum()
}

fn noise(n: usize) -> Vec<f32> {
    let mut s = 1u32;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s as i32 as f32 / i32::MAX as f32 * 0.5
        })
        .collect()
}

/// The decay time (s) in the octave at `hz`: the backward-integrated energy's slope from -5 to -25 dB.
fn decay(x: &[Vec<f32>; 2], hz: f64) -> f64 {
    let w = 2.0 * PI * hz / RATE;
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
    let (from, to) = (db.iter().position(|&v| v <= -5.0).unwrap(), db.iter().position(|&v| v <= -25.0).unwrap());
    let n = (to - from) as f64;
    let (mt, md) = (n / 2.0, db[from..to].iter().sum::<f64>() / n);
    let (mut st, mut sd) = (0.0, 0.0);
    for (i, v) in db[from..to].iter().enumerate() {
        let t = i as f64 - mt;
        st += t * t;
        sd += t * (v - md);
    }
    -60.0 / (sd / st * RATE)
}

/// Settings, the reference's decay times at 250 Hz, 1 and 4 kHz (s), and the energy of the response's first 0.1 s in the
/// left and the right output (dB).
type Measured = (&'static [f32], [f64; 3], [f64; 2]);

fn against_the_reference<K: Kernel>(name: &str, measured: &[Measured]) {
    for (settings, times, levels) in measured {
        let x = impulse::<K>(settings, 4.0);
        for (hz, want) in [250.0, 1000.0, 4000.0].iter().zip(times) {
            let got = decay(&x, *hz);
            assert!((got / want - 1.0).abs() < 0.12, "{name} {settings:?}, {hz} Hz: {got:.2} s against {want:.2} s");
        }
        for (x, want) in x.iter().zip(levels) {
            let got = 10.0 * energy(&x[..4410]).log10();
            assert!((got - want).abs() < 0.3, "{name} {settings:?}: {got:.2} dB against {want:.2} dB");
        }
    }
}

#[test]
fn the_rooms_and_the_plate_decay_as_the_reference() {
    against_the_reference::<SpxRoom>(
        "SPX Room",
        &[
            (&[0.8, 10.0, 25.3, 32.0, 5600.0, 8.0, 3.0, 0.0, 0.8, 0.0, 63.0], [0.84, 0.79, 0.73], [-0.1, 0.0]),
            (&[2.3, 0.0, 0.1, 20.0, 20000.0, 0.1, 0.0, 63.0, 1.0, 0.0, 63.0], [2.47, 2.33, 2.36], [1.7, 1.7]),
        ],
    );
    against_the_reference::<R3Room>(
        "R3 Room",
        &[
            (&[0.8, 10.0, 1.7, 32.0, 5600.0, 3.2, 3.0, -8.0, 0.8, 0.0, 63.0], [0.91, 0.82, 0.79], [-4.2, -3.9]),
            (&[2.3, 0.0, 0.1, 20.0, 20000.0, 0.1, 0.0, 63.0, 1.0, 0.0, 63.0], [2.43, 2.36, 2.33], [1.7, 1.7]),
        ],
    );
    against_the_reference::<R3Plate>(
        "R3 Plate",
        &[
            (&[2.6, 10.0, 9.5, 50.0, 5600.0, 3.2, 4.0, 0.0, 0.5, 0.0, 63.0], [3.13, 3.46, 2.75], [-2.9, -3.0]),
            (&[2.3, 0.0, 0.1, 20.0, 20000.0, 0.1, 0.0, 63.0, 1.0, 0.0, 63.0], [2.88, 3.13, 3.16], [1.8, 1.8]),
        ],
    );
    against_the_reference::<RevXRoom>(
        "REV-X Room",
        &[
            (&[0.5, 10.0, 0.1, 50.0, 6300.0, 19.0, 0.7, 1.0, 26.0], [0.66, 0.70, 0.70], [-7.3, -7.2]),
            (&[1.0, 8.0, 0.1, 20.0, 8000.0, 23.0, 0.8, 0.9, 47.0], [1.00, 0.93, 0.91], [-9.1, -9.7]),
            (&[3.3, 0.0, 0.1, 20.0, 20000.0, 19.0, 1.0, 1.0, 26.0], [2.27, 2.17, 2.23], [0.7, 0.4]),
        ],
    );
    against_the_reference::<SpaceSimulator>(
        "Space Simulator",
        &[
            (&[5.5, 6.0, 30.0, 20.0, 3200.0, 31.6, 4.0, 0.0, 0.7, 0.0, 63.0, 9.1, 14.2, 19.4, 16.0, 1.0], [4.86, 4.40, 3.07], [-7.9, -6.9]),
            (&[12.0, 6.0, 99.3, 20.0, 3600.0, 39.5, 4.0, 0.0, 0.4, 0.0, 63.0, 9.4, 17.1, 25.8, 13.0, 0.0], [8.58, 7.58, 3.76], [-7.6, -7.6]),
        ],
    );
}

/// Settings, the times by which 10, 50 and 95 % of the reference's energy has sounded (ms from the onset), and that
/// energy (dB).
type Burst = ([f32; 11], [f64; 3], f64);

fn bursts<K: Kernel>(name: &str, measured: &[Burst]) {
    for (settings, times, level) in measured {
        let x = impulse::<K>(settings, 2.5);
        let mut sum: Vec<f64> = x[0].iter().zip(&x[1]).map(|(&l, &r)| l as f64 * l as f64 + r as f64 * r as f64).collect();
        for i in 1..sum.len() {
            sum[i] += sum[i - 1];
        }
        let all = sum[sum.len() - 1];
        for (part, want) in [0.1, 0.5, 0.95].iter().zip(times) {
            let got = sum.iter().position(|&e| e >= part * all).unwrap() as f64 / 44.1;
            assert!((got - want).abs() < 0.3 + 0.02 * want, "{name} {settings:?}: {part} of the energy at {got:.1} ms against {want} ms");
        }
        let got = 10.0 * all.log10();
        assert!((got - level).abs() < 0.1, "{name} {settings:?}: {got:.2} dB against {level} dB");
    }
}

#[test]
fn the_gated_and_reverse_reverbs_last_as_long_as_the_reference() {
    // Type, room size, diffusion, initial delay, feedback, HPF, LPF, liveness, density, high damp, mix
    bursts::<GatedReverb>(
        "Gated",
        &[
            ([0.0, 2.5, 6.0, 3.2, 0.0, 20.0, 3200.0, 4.0, 3.0, 1.0, 63.0], [55.3, 143.7, 287.6], -1.76),
            ([0.0, 2.5, 0.0, 0.1, 0.0, 20.0, 20000.0, 0.0, 0.0, 1.0, 63.0], [0.0, 26.3, 125.0], 0.33),
            ([1.0, 2.5, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 0.0, 1.0, 63.0], [26.3, 124.9, 234.5], 7.94),
            ([0.0, 12.6, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 0.0, 1.0, 63.0], [132.3, 629.7, 1181.7], 7.88),
            ([0.0, 0.1, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 2.0, 1.0, 63.0], [6.3, 30.8, 80.2], 7.88),
            ([0.0, 2.5, 0.0, 0.1, 32.0, 20.0, 20000.0, 4.0, 0.0, 1.0, 63.0], [0.1, 124.9, 495.5], 6.12),
        ],
    );
    bursts::<ReverseReverb>(
        "Reverse",
        &[
            ([1.0, 3.1, 8.0, 4.8, 0.0, 20.0, 4500.0, 6.0, 3.0, 1.0, 63.0], [171.5, 218.0, 258.4], -3.12),
            ([1.0, 2.5, 0.0, 0.1, 0.0, 20.0, 20000.0, 0.0, 0.0, 1.0, 63.0], [14.3, 31.2, 31.2], -6.95),
            ([0.0, 2.5, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 0.0, 1.0, 63.0], [19.9, 105.8, 197.2], 7.20),
            ([0.0, 12.6, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 0.0, 1.0, 63.0], [100.3, 532.9, 994.0], 7.20),
            ([1.0, 4.8, 0.0, 0.1, 0.0, 20.0, 20000.0, 10.0, 2.0, 1.0, 63.0], [92.2, 249.6, 344.5], 7.58),
            ([1.0, 2.5, 0.0, 0.1, 32.0, 20.0, 20000.0, 4.0, 0.0, 1.0, 63.0], [85.0, 107.7, 470.2], 1.02),
        ],
    );
}

/// The mean level around `hz` in `x`: windows of 4096 samples, wide enough to hold what the grains spread a pitch over.
fn tone(x: &[f32], hz: f64) -> f64 {
    let level = |x: &[f32]| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let w = v as f64 * (1.0 - (2.0 * PI * i as f64 / x.len() as f64).cos());
            let (s, c) = (2.0 * PI * hz * i as f64 / RATE).sin_cos();
            re += w * c;
            im += w * s;
        }
        (re * re + im * im) / (x.len() * x.len()) as f64
    };
    let windows = x.chunks_exact(4096);
    let n = windows.len() as f64;
    (windows.map(level).sum::<f64>() / n).sqrt()
}

fn the_shifters_play_their_pitches<K: Kernel>() {
    let sine: Vec<f32> = (0..4 * 44096).map(|i| (2.0 * PI * 440.0 * i as f64 / RATE).sin() as f32 * 0.25).collect();
    // No feedback, no modulation: shifter 1 an octave up, shifter 2 a fifth down.
    let play = |balance: f32, gain: f32| {
        let mut p = [0.0; shimmer::COUNT];
        (p[shimmer::PITCH_1], p[shimmer::PITCH_2]) = (12.0, -7.0);
        (p[shimmer::BALANCE], p[shimmer::PANNING], p[shimmer::MIX]) = (balance, 0.5, 63.0);
        (p[shimmer::LPF], p[shimmer::HPF], p[shimmer::TIME], p[shimmer::PRE_DELAY]) = (20000.0, 20.0, 1.0, 0.1);
        (p[shimmer::DIFFUSION], p[shimmer::SIZE], p[shimmer::COLOR]) = (0.5, 4.0, 0.5);
        (p[shimmer::AM_FREQUENCY], p[shimmer::GAIN]) = (1.0, gain);
        let y = Rig::<K>::new(&p, RATE).run(&sine);
        [440.0, 880.0, 440.0 * 2f64.powf(-7.0 / 12.0)].map(|hz| tone(&y[0][2 * 44096..], hz))
    };
    let (off, first, second) = (play(0.5, -60.5), play(0.0, 0.0), play(1.0, 0.0));
    assert!(off[0] > 0.01 && off[1].max(off[2]) < 1e-3 * off[0], "the least gain leaves the plain reverb: {off:?}");
    assert!(first[1] > 0.01 && first[2] < 1e-3 * first[1], "balance 0 is shifter 1: {first:?}");
    assert!(second[2] > 0.01 && second[1] < 1e-3 * second[2], "balance 1 is shifter 2: {second:?}");
}

#[test]
fn the_shimmer_s_shifters_play_their_pitches() {
    the_shifters_play_their_pitches::<ShimmerReverb>();
    the_shifters_play_their_pitches::<OscairnShimmer>();
}

#[test]
fn the_damper_resonance_rings_as_the_reference() {
    // the dry sound is whole at the centre, and the first echo of either side comes 64 samples late
    let mut x = vec![0.0; 4096];
    x[0] = 1.0;
    let y = Rig::<DamperResonance>::new(&[0.0, 0.0], RATE).run(&x);
    for (y, (at, gain)) in y.iter().zip([(1951, 0.0128), (1969, 0.0126)]) {
        assert!((y[0] - 1.0).abs() < 1e-3 && (y[at] - gain).abs() < 2e-4, "{} and {} at {at}", y[0], y[at]);
    }
    // the damper, and the level the reference gives a second of noise against the dry sound (dB): while it sounds, then
    // 0.1, 0.8 and 1.8 s after its end
    let measured =
        [(0.0, [-20.5, -26.1, -63.7, -109.2]), (64.0, [-12.4, -16.6, -39.8, -66.0]), (96.0, [-8.0, -11.3, -27.0, -43.4]), (127.0, [-6.6, -8.5, -16.6, -23.6])];
    for rate in [RATE, 48000.0, 96000.0] {
        let mut x = noise((3.2 * rate) as usize / BLOCK * BLOCK);
        x[rate as usize..].fill(0.0);
        let level = |y: &[f32], from: f64, to: f64| {
            let y = &y[(from * rate) as usize..(to * rate) as usize];
            10.0 * (energy(y) / y.len() as f64).log10()
        };
        for (damper, want) in &measured {
            let y = Rig::<DamperResonance>::new(&[*damper, 63.0], rate).run(&x);
            for ((from, to), want) in [(0.5, 1.0), (1.1, 1.3), (1.8, 2.0), (2.8, 3.0)].iter().zip(want) {
                let got = level(&y[0], *from, *to) - level(&x, 0.2, 0.9);
                // our noise is not the reference's, which costs up to 1 dB; at 96 kHz half of it lies above the reference's band
                let shift = if rate > 50000.0 { 10.0 * (rate / RATE).log10() } else { 0.0 };
                assert!((got + shift - want).abs() < 2.0, "damper {damper} at {rate} Hz, {from} s: {got:.1} dB against {want} dB");
            }
        }
    }
}

/// Feedback adds the plain response again, one loop later and as much weaker.
#[test]
fn the_spx_hall_feeds_back_as_the_reference() {
    // Time, diffusion, initial delay, HPF, LPF, reverb delay, density, balance, high damp, mix; the loop (samples)
    let measured: [([f32; 10], usize); 3] = [
        ([2.3, 10.0, 31.6, 32.0, 8000.0, 8.0, 3.0, 0.0, 0.8, 63.0], 1745),
        ([2.3, 10.0, 63.1, 32.0, 8000.0, 8.0, 3.0, 0.0, 0.8, 63.0], 3134),
        ([3.5, 10.0, 99.3, 280.0, 2800.0, 45.7, 4.0, 4.0, 0.9, 63.0], 6394),
    ];
    let mut x = vec![0.0; 22048];
    x[0] = 1.0;
    let play = |s: &[f32; 10], feedback: f32| {
        let mut p = s.to_vec();
        p.push(feedback);
        Rig::<HallB>::new(&p, RATE).run(&x)
    };
    for (settings, length) in &measured {
        let plain = play(settings, 0.0);
        for (step, gain) in [(32.0, 0.5039), (-32.0, -0.5039), (63.0, 0.9915)] {
            let fed = play(settings, step);
            for (fed, plain) in fed.iter().zip(&plain) {
                for i in 0..2 * length {
                    let want = plain[i] + if i < *length { 0.0 } else { gain * plain[i - length] };
                    assert!((fed[i] - want).abs() < 1e-4, "{settings:?}, feedback {step}, sample {i}: {} against {want}", fed[i]);
                }
            }
        }
    }
    assert_eq!((HallB::PARAMS, HallC::PARAMS), (11, 10), "only the SPX Hall has the parameter");
}

/// Least, greatest and default of every parameter, as the plugin publishes them.
type Range = (f32, f32, f32);
#[rustfmt::skip]
const REV_X: &[Range] = &[(0.3, 10.0, 0.5), (0.0, 10.0, 10.0), (0.1, 200.0, 0.1), (20.0, 8000.0, 50.0), (1000.0, 20000.0, 6300.0),
    (0.0, 31.0, 19.0), (0.1, 1.0, 0.7), (0.1, 1.4, 1.0), (0.0, 63.0, 26.0)];
#[rustfmt::skip]
const ROOM: &[Range] = &[(0.3, 30.0, 0.8), (0.0, 10.0, 10.0), (0.1, 200.0, 25.3), (20.0, 8000.0, 32.0), (1000.0, 20000.0, 5600.0),
    (0.1, 200.0, 8.0), (0.0, 4.0, 3.0), (-63.0, 63.0, 0.0), (0.1, 1.0, 0.8), (-63.0, 63.0, 0.0), (-63.0, 63.0, 63.0)];
#[rustfmt::skip]
const SPACE: &[Range] = &[(0.3, 30.0, 5.5), (0.0, 10.0, 6.0), (0.1, 200.0, 30.0), (20.0, 8000.0, 20.0), (1000.0, 20000.0, 3200.0),
    (0.1, 200.0, 31.6), (0.0, 4.0, 4.0), (-63.0, 63.0, 0.0), (0.1, 1.0, 0.7), (-63.0, 63.0, 0.0), (-63.0, 63.0, 63.0),
    (0.5, 30.2, 9.1), (0.5, 30.2, 14.2), (0.5, 30.2, 19.4), (0.0, 30.0, 16.0), (0.0, 1.0, 1.0)];
#[rustfmt::skip]
const BURST: &[Range] = &[(0.0, 1.0, 0.0), (0.1, 20.0, 2.5), (0.0, 10.0, 6.0), (0.1, 200.0, 3.2), (-63.0, 63.0, 0.0), (20.0, 8000.0, 20.0),
    (1000.0, 20000.0, 3200.0), (0.0, 10.0, 4.0), (0.0, 3.0, 3.0), (0.1, 1.0, 1.0), (-63.0, 63.0, 63.0)];
#[rustfmt::skip]
const SHIMMER: &[Range] = &[(-60.5, 0.0, -10.0), (0.0, 0.99, 0.569), (-24.0, 24.0, 12.0), (-100.0, 100.0, -9.0), (-24.0, 24.0, 12.0),
    (-100.0, 100.0, 17.0), (0.0, 1.0, 0.5), (0.0, 1.0, 0.0), (0.0, 1.0, 0.601), (-63.0, 63.0, 63.0), (500.0, 20000.0, 7720.0),
    (20.0, 2000.0, 95.0), (0.0, 500.0, 50.5), (0.1, 101.0, 8.4), (0.1, 500.0, 32.8), (0.0, 1.0, 0.976), (0.0, 10.0, 6.0),
    (0.0, 1.0, 0.628), (0.0, 1.0, 0.345), (0.0, 1.0, 0.301), (0.0, 1.0, 0.095), (0.01, 5470.0, 1.84), (0.0, 6.0, 1.0), (0.0, 1.0, 1.0)];

#[rustfmt::skip]
const HALL: &[Range] = &[(0.3, 30.0, 2.1), (0.0, 10.0, 10.0), (0.1, 200.0, 12.6), (20.0, 8000.0, 20.0), (1000.0, 20000.0, 8000.0),
    (0.1, 200.0, 0.1), (0.0, 4.0, 4.0), (-63.0, 63.0, -14.0), (0.1, 1.0, 0.8), (-63.0, 63.0, 63.0), (-63.0, 63.0, 0.0)];
const DAMPER: &[Range] = &[(0.0, 127.0, 0.0), (-63.0, 63.0, 63.0)];

/// `$check::<K>(name, ranges, the parameters that must not click)` for every kernel.
macro_rules! every_kernel {
    ($check:ident) => {
        $check::<RevXRoom>("REV-X Room", REV_X, &[3, 4, 6, 7]);
        $check::<SpxRoom>("SPX Room", ROOM, &[3, 4, 7, 8, 9, 10]);
        $check::<R3Room>("R3 Room", ROOM, &[3, 4, 7, 8, 9, 10]);
        $check::<R3Plate>("R3 Plate", ROOM, &[3, 4, 7, 8, 9, 10]);
        $check::<SpaceSimulator>("Space Simulator", SPACE, &[3, 4, 7, 8, 9, 10]);
        $check::<OscairnSpace>("Oscairn space", SPACE, &[3, 4, 7, 8, 9, 10]);
        $check::<GatedReverb>("Gated Reverb", BURST, &[4, 5, 6, 7, 9, 10]);
        $check::<OscairnGated>("Oscairn gated", BURST, &[4, 5, 6, 7, 9, 10]);
        $check::<ReverseReverb>("Reverse Reverb", BURST, &[4, 5, 6, 7, 9, 10]);
        $check::<OscairnReverse>("Oscairn reverse", BURST, &[4, 5, 6, 7, 9, 10]);
        $check::<ShimmerReverb>("Shimmer Reverb", SHIMMER, &[0, 1, 6, 7, 8, 9, 10, 11, 17]);
        $check::<OscairnShimmer>("Oscairn shimmer", SHIMMER, &[0, 1, 6, 7, 8, 9, 10, 11, 17]);
        $check::<HallB>("SPX Hall", HALL, &[9, 10]);
        $check::<DamperResonance>("Damper Resonance", DAMPER, &[0, 1]);
        $check::<OscairnDamper>("Oscairn damper", DAMPER, &[0, 1]);
    };
}

fn defaults(ranges: &[Range]) -> Vec<f32> {
    ranges.iter().map(|r| r.2).collect()
}

/// Every parameter at one end of its range, then ends picked at random, while the sound runs on.
fn stays_finite<K: Kernel>(name: &str, ranges: &[Range], _: &[usize]) {
    for rate in [8000.0, 44100.0, 48000.0, 96000.0, 192000.0] {
        let mut rig = Rig::<K>::new(&defaults(ranges), rate);
        let x = noise(rate as usize / 10 / BLOCK * BLOCK);
        let mut s = 7u32;
        for round in 0..40 {
            for (p, r) in rig.p.iter_mut().zip(ranges) {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                *p = match (round, s >> 30) {
                    (0, _) => r.0,
                    (1, _) => r.1,
                    (_, 0 | 1) => r.0,
                    (_, 2) => r.1,
                    _ => r.2,
                };
            }
            let peak = rig.run(&x).iter().flatten().fold(0f32, |a, v| if v.is_finite() { a.max(v.abs()) } else { f32::INFINITY });
            assert!(peak < 100.0, "{name} at {rate} Hz: peak {peak} at {:?}", &rig.p[..ranges.len()]);
        }
        assert!(rig.k.quiet_seconds().is_finite());
    }
}

#[test]
fn every_kernel_stays_finite_over_its_whole_range() {
    every_kernel!(stays_finite);
}

fn clears<K: Kernel>(name: &str, ranges: &[Range], _: &[usize]) {
    let mut rig = Rig::<K>::new(&defaults(ranges), RATE);
    let silence = rig.run(&vec![0.0; 44096]);
    assert!(silence.iter().flatten().all(|&v| v == 0.0), "{name} sounds on silence");
    rig.k.initialize(&rig.p, &mut rig.m);
    let x = noise(44096);
    let first = rig.run(&x);
    assert!(energy(&first[0]) > 0.0 && energy(&first[1]) > 0.0, "{name} is silent");
    rig.k.initialize(&rig.p, &mut rig.m);
    assert!(rig.run(&x) == first, "{name} remembers what it played before initialize");
}

#[test]
fn every_kernel_starts_clear() {
    every_kernel!(clears);
}

fn ramps<K: Kernel>(name: &str, ranges: &[Range], steady: &[usize]) {
    let sine: Vec<f32> = (0..44096).map(|i| (2.0 * PI * 60.0 * i as f64 / RATE).sin() as f32 * 0.25).collect();
    let step = |x: &[Vec<f32>; 2]| x.iter().flat_map(|x| x.windows(2)).fold(0f32, |a, w| a.max((w[1] - w[0]).abs()));
    for &i in steady {
        let mut rig = Rig::<K>::new(&defaults(ranges), RATE);
        rig.p[i] = ranges[i].0;
        rig.run(&sine);
        let low = step(&rig.run(&sine[..4416]));
        rig.p[i] = ranges[i].1;
        let change = step(&rig.run(&sine[4416..4416 + 4416]));
        rig.run(&sine);
        let high = step(&rig.run(&sine[..4416]));
        // An unramped gain change of this 0.25 sine would step by up to 0.25.
        let limit = 2.0 * low.max(high) + 0.01;
        assert!(change < limit, "{name}, parameter {i}: a step of {change} against {limit}");
    }
}

#[test]
fn filters_and_gains_change_without_a_click() {
    every_kernel!(ramps);
}

fn allocates_nothing<K: Kernel>(name: &str, ranges: &[Range], _: &[usize]) {
    let mut rig = Rig::<K>::new(&defaults(ranges), RATE);
    let (mut l, mut r) = ([0.1; BLOCK], [0.1; BLOCK]);
    let before = ALLOCS.with(|n| n.get());
    for round in 0..4 {
        for (p, r) in rig.p.iter_mut().zip(ranges) {
            *p = if round % 2 == 0 { r.0 } else { r.1 };
        }
        for _ in 0..200 {
            rig.k.process(&rig.p, 120.0, &mut rig.m, &mut l, &mut r);
        }
    }
    rig.k.initialize(&rig.p, &mut rig.m);
    let after = ALLOCS.with(|n| n.get());
    assert_eq!(after, before, "{name} allocated");
}

#[test]
fn no_kernel_allocates_while_it_plays() {
    let before = ALLOCS.with(|n| n.get());
    drop(std::hint::black_box(vec![0u8; 64]));
    assert!(ALLOCS.with(|n| n.get()) > before, "the counter counts");
    every_kernel!(allocates_nothing);
}
