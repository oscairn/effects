// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's Parallel Compressor type (Dynamics parameter set 6): a fixed compressor of one of five
//! characters, blended with the sound it came from.
//!
//! The compressor's gain is a curve over a detector's level, per character and Texture. The measured model's curves and
//! times were fitted to sample-exact gains of a decaying and a stepped sine, to about 0.1 dB; noise comes out within
//! about 0.3 dB, and within 0.5 dB at the top of Rich's Texture. The neutral model's curves follow from a threshold, a
//! slope and a knee.
use crate::hall::Ramp;
use crate::level_comp::{gain_of, over_knee, ramp_samples, shelf, Blocker, Follower, Steps, INSERTION_LEVEL, RAMP_SECONDS};
use crate::math;
use crate::sections::{response_db, scaled, Cascade, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter set 6.
pub mod params {
    pub const TYPE: usize = 0;
    pub const COMPRESSION: usize = 1;
    pub const TEXTURE: usize = 2;
    pub const OUTPUT: usize = 3;
    pub const INPUT: usize = 4;
    pub const COUNT: usize = 5;
}

/// A curve's levels: from [`LOWEST_DB`] in steps of [`STEP_DB`] at the insertion level.
const LEVELS: usize = 13;
const LOWEST_DB: f64 = -44.0;
const STEP_DB: f64 = 4.0;

/// The compressor at one Texture: its times and its gain in decibels over the levels.
#[derive(Clone, Copy)]
struct Curve {
    attack_ms: f64,
    release_ms: f64,
    gain_db: [f64; LEVELS],
}
const fn curve(attack_ms: f64, release_ms: f64, gain_db: [f64; LEVELS]) -> Curve {
    Curve { attack_ms, release_ms, gain_db }
}

/// The Textures the measured curves are at; between them they are interpolated.
const TEXTURE_AT: [f64; 5] = [0.0, 20.0, 50.0, 80.0, 100.0];
#[rustfmt::skip]
const MEASURED: [[Curve; 5]; 5] = [
    // Natural.
    [
        curve(2.01, 341.8, [10.58, 10.59, 10.10, 10.09, 9.60, 9.23, 8.80, 8.52, 8.19, 7.93, 7.67, 7.40, 7.14]),
        curve(1.33, 225.9, [9.52, 9.48, 9.38, 9.31, 9.10, 8.85, 8.63, 8.40, 8.20, 8.21, 8.22, 8.22, 8.23]),
        curve(1.47, 177.8, [8.14, 8.15, 8.16, 8.17, 8.16, 8.10, 7.94, 7.76, 7.63, 7.49, 7.27, 7.09, 6.56]),
        curve(0.40, 122.6, [8.70, 8.59, 8.64, 8.57, 8.40, 8.43, 8.37, 8.35, 8.56, 8.36, 8.13, 7.89, 7.65]),
        curve(0.19, 196.3, [9.17, 9.10, 9.05, 9.07, 9.07, 9.14, 9.28, 9.53, 9.66, 9.55, 9.42, 9.30, 9.17]),
    ],
    // Rich.
    [
        curve(0.08, 152.1, [11.91, 11.88, 11.59, 11.30, 10.76, 10.50, 10.02, 9.64, 9.17, 9.07, 8.96, 8.85, 8.75]),
        curve(0.02, 149.5, [11.60, 11.64, 11.55, 11.63, 11.36, 10.80, 10.58, 10.25, 9.96, 9.44, 8.90, 8.36, 7.83]),
        curve(0.14, 125.5, [11.31, 11.32, 11.33, 11.32, 11.38, 11.24, 10.96, 10.58, 10.21, 9.78, 9.34, 8.77, 8.19]),
        curve(0.16, 176.0, [11.19, 11.18, 11.07, 10.94, 10.76, 10.60, 10.41, 10.23, 10.05, 9.99, 9.68, 9.36, 9.05]),
        curve(0.13, 135.2, [11.12, 11.05, 11.00, 11.13, 10.98, 10.99, 10.89, 11.16, 10.69, 10.81, 9.58, 10.57, 11.56]),
    ],
    // Punchy.
    [
        curve(5.09, 214.0, [13.19, 13.23, 13.15, 13.14, 13.07, 12.84, 12.56, 12.17, 11.69, 11.11, 10.53, 9.94, 9.35]),
        curve(1.87, 202.8, [12.73, 12.74, 12.74, 12.76, 12.56, 12.48, 12.28, 11.84, 11.36, 10.78, 10.21, 9.62, 9.04]),
        curve(1.97, 129.2, [12.18, 12.20, 12.30, 12.10, 11.98, 11.64, 11.29, 10.91, 10.57, 10.20, 9.83, 9.46, 9.09]),
        curve(2.99, 200.0, [12.74, 12.79, 12.86, 12.95, 12.79, 12.72, 12.59, 12.29, 11.81, 11.28, 10.73, 10.19, 9.65]),
        curve(2.14, 245.3, [13.10, 13.17, 13.29, 13.56, 13.33, 13.62, 13.25, 13.01, 12.60, 12.01, 11.04, 10.07, 9.10]),
    ],
    // Electronic.
    [
        curve(2.73, 239.7, [15.47, 15.47, 15.48, 15.45, 15.51, 15.22, 14.78, 14.34, 13.78, 13.21, 12.56, 11.91, 11.26]),
        curve(3.17, 215.2, [14.23, 14.24, 14.24, 14.25, 14.29, 14.22, 13.99, 13.81, 13.25, 12.71, 12.11, 11.50, 10.89]),
        curve(2.54, 203.6, [12.62, 12.65, 12.72, 12.66, 12.94, 12.55, 12.94, 12.85, 12.60, 11.94, 11.29, 10.48, 9.82]),
        curve(7.00, 209.4, [13.11, 13.11, 13.13, 13.13, 13.20, 13.17, 13.34, 13.06, 12.68, 12.26, 11.71, 11.15, 10.60]),
        curve(5.11, 256.3, [13.46, 13.46, 13.45, 13.51, 13.54, 13.61, 13.63, 13.30, 12.85, 12.35, 12.08, 12.13, 12.19]),
    ],
    // Loud.
    [
        curve(0.21, 165.6, [15.27, 15.30, 15.32, 15.05, 14.67, 13.76, 12.87, 12.08, 11.29, 10.57, 9.85, 9.12, 8.39]),
        curve(0.08, 161.4, [14.67, 14.69, 14.71, 14.63, 14.19, 13.47, 12.89, 11.54, 11.31, 10.44, 9.56, 8.68, 7.80]),
        curve(0.27, 123.2, [13.83, 13.85, 13.88, 13.92, 13.92, 13.78, 13.24, 12.34, 11.40, 10.51, 8.87, 7.22, 5.57]),
        curve(0.13, 164.1, [13.82, 13.84, 13.86, 13.89, 13.77, 13.67, 13.45, 12.97, 12.37, 11.66, 10.93, 10.20, 9.47]),
        curve(0.13, 179.5, [14.19, 14.19, 14.12, 14.13, 14.01, 13.98, 13.67, 13.44, 12.99, 12.48, 12.26, 12.04, 11.81]),
    ],
];
/// What the measured detector hears, against 880 Hz, at a Texture of 0, 50 and 100: a low and a high shelf, each its
/// frequency and its gain in decibels.
const HEARD_AT: [f64; 3] = [0.0, 50.0, 100.0];
const HEARD: [[[f64; 4]; 3]; 5] = [
    [[297.8, -12.2, 2239.4, -4.4], [281.4, 22.4, 2396.3, 23.2], [112.2, -1.7, 3008.8, 7.7]],
    [[20.1, 21.1, 721.0, 10.9], [312.3, 18.2, 2719.5, 20.0], [592.2, 22.6, 2217.9, 11.8]],
    [[90.5, 9.0, 2730.6, 11.0], [416.2, 7.2, 4587.4, 5.0], [615.4, 12.4, 9440.9, 12.2]],
    [[142.6, 12.5, 1767.9, 14.8], [399.4, 27.7, 2405.6, 26.6], [138.6, 14.1, 8213.6, 12.6]],
    [[392.7, -8.8, 16482.9, -7.5], [52.9, 12.1, 1276.4, 14.3], [123.7, 11.5, 3581.9, 9.4]],
];
const REFERENCE_HZ: f64 = 880.0;
/// The measured wet part's own high-passes, under 1 at 44.1 kHz.
const WET_K: [f64; 2] = [16.27 / 32768.0, 21.9 / 32768.0];
/// The measured wet part clips here, at the insertion level.
const WET_CEILING: f64 = 0.9617;
/// The measured wet part's share at a Compression of 0, 10, .. 50; from there it runs straight to 1/2 at 75 and to 1 at 100.
const WET_AT: [f64; 6] = [0.0, 0.055_26, 0.116_64, 0.183_4, 0.255_54, 1.0 / 3.0];

fn mixed(a: f64, b: f64, x: f64) -> f64 {
    a + x * (b - a)
}

fn measured(kind: usize, texture: f64) -> Curve {
    let i = TEXTURE_AT.iter().rposition(|&t| texture >= t).unwrap_or(0).min(3);
    let x = ((texture - TEXTURE_AT[i]) / (TEXTURE_AT[i + 1] - TEXTURE_AT[i])).clamp(0.0, 1.0);
    let (a, b) = (&MEASURED[kind][i], &MEASURED[kind][i + 1]);
    curve(
        a.attack_ms * math::powf(b.attack_ms / a.attack_ms, x),
        a.release_ms * math::powf(b.release_ms / a.release_ms, x),
        core::array::from_fn(|k| mixed(a.gain_db[k], b.gain_db[k], x)),
    )
}

/// The filter in front of the measured detector.
fn heard(kind: usize, texture: f64, rate: f64) -> [Section; 2] {
    let i = (texture >= HEARD_AT[1]) as usize;
    let x = (texture - HEARD_AT[i]) / (HEARD_AT[i + 1] - HEARD_AT[i]);
    let (a, b) = (&HEARD[kind][i], &HEARD[kind][i + 1]);
    let hz = |k: usize| a[k] * math::powf(b[k] / a[k], x);
    let low = shelf(hz(0), 0.5, mixed(a[1], b[1], x), false, rate);
    let high = shelf(hz(2), 0.5, mixed(a[3], b[3], x), true, rate);
    let trim = gain_of(-response_db(&[low, high], REFERENCE_HZ, rate));
    [scaled(low, trim), high]
}

/// The neutral characters: threshold (at the insertion level), slope, attack and release, from gentle to heavy.
const NEUTRAL: [[f64; 4]; 5] =
    [[-32.0, 0.35, 8.0, 260.0], [-36.0, 0.5, 4.0, 200.0], [-30.0, 0.65, 14.0, 90.0], [-34.0, 0.75, 1.0, 70.0], [-40.0, 0.85, 0.5, 140.0]];

/// Texture turns the neutral compressor from a wide knee with slow times to a hard one with fast times.
fn neutral(kind: usize, texture: f64) -> Curve {
    let [threshold, slope, attack, release] = NEUTRAL[kind];
    let x = texture / 100.0;
    let (knee, speed) = (mixed(24.0, 1.0, x), math::powf(4.0, 0.5 - x));
    let reduction = |level: f64| slope * over_knee(level - threshold, knee);
    // Made up for half of what it takes from a sine at full scale.
    let makeup = 0.5 * reduction(-7.9);
    curve(attack * speed, release * speed, core::array::from_fn(|k| makeup - reduction(LOWEST_DB + k as f64 * STEP_DB)))
}

/// Dry and wet shares at a Compression.
fn shares(compression: f64, is_measured: bool) -> [f64; 2] {
    let c = compression.clamp(0.0, 100.0);
    if !is_measured {
        return [1.0 - c / 100.0, c / 100.0];
    }
    let wet = if c < 50.0 {
        let i = (c / 10.0) as usize;
        mixed(WET_AT[i], WET_AT[i + 1], c / 10.0 - i as f64)
    } else if c < 75.0 {
        mixed(1.0 / 3.0, 0.5, (c - 50.0) / 25.0)
    } else {
        mixed(0.5, 1.0, (c - 75.0) / 25.0)
    };
    [(1.0 - c / 75.0).max(0.0), wet]
}

/// Both parallel compressors; [`OscairnParallel`] and [`YamahaParallel`] are its tunings.
pub struct Parallel<const MEASURED_LAW: bool> {
    rate: f64,
    pole: [f64; 2],
    blockers: [[Blocker; 2]; 2],
    heard: Cascade<2>,
    follower: Follower,
    steps: Steps,
    gain_db: [f64; LEVELS],
    target_db: [f64; LEVELS],
    input: Ramp,
    output: Ramp,
    dry: Ramp,
    wet: Ramp,
    last: [f32; params::COUNT],
}
/// The neutral parallel compressor.
pub type OscairnParallel = Parallel<false>;
/// The measured model of the instrument's parallel compressor.
pub type YamahaParallel = Parallel<true>;

impl<const MEASURED_LAW: bool> Parallel<MEASURED_LAW> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == p[..params::COUNT] {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let n = ramp_samples(self.rate);
        let (kind, texture) = ((p[params::TYPE] as f64).clamp(0.0, 4.0) as usize, (p[params::TEXTURE] as f64).clamp(0.0, 100.0));
        let c = if MEASURED_LAW { measured(kind, texture) } else { neutral(kind, texture) };
        self.steps = Steps::new(c.attack_ms, c.release_ms, self.rate);
        self.target_db = c.gain_db;
        if MEASURED_LAW {
            self.heard.set(heard(kind, texture, self.rate), false, now);
        }
        if now {
            self.gain_db = c.gain_db;
        }
        let [dry, wet] = shares(p[params::COMPRESSION] as f64, MEASURED_LAW);
        self.dry.to(dry, n, now);
        self.wet.to(wet, n, now);
        self.input.to(gain_of(p[params::INPUT] as f64), n, now);
        self.output.to(gain_of(p[params::OUTPUT] as f64), n, now);
    }

    fn gain_at(&self, level: f64) -> f64 {
        let at = ((level - LOWEST_DB) / STEP_DB).max(0.0);
        // Past the last level the curve goes on as it was.
        let i = (at as usize).min(LEVELS - 2);
        gain_of(mixed(self.gain_db[i], self.gain_db[i + 1], at - i as f64))
    }
}

impl<const MEASURED_LAW: bool> Kernel for Parallel<MEASURED_LAW> {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        Parallel {
            rate,
            pole: WET_K.map(|k| Blocker::pole(k, rate)),
            blockers: Default::default(),
            heard: Cascade::new(rate),
            follower: Follower::NEW,
            steps: Steps::default(),
            gain_db: [0.0; LEVELS],
            target_db: [0.0; LEVELS],
            input: Ramp::default(),
            output: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        let glide = 1.0 / (RAMP_SECONDS * self.rate);
        let moving = self.gain_db.iter().zip(self.target_db).any(|(v, t)| (v - t).abs() > 1e-4);
        let ceiling = if MEASURED_LAW { WET_CEILING / INSERTION_LEVEL } else { f64::INFINITY };
        for i in 0..BLOCK {
            if moving {
                for (v, t) in self.gain_db.iter_mut().zip(self.target_db) {
                    *v += glide * (t - *v);
                }
            }
            let input = self.input.next();
            let x = [left[i] as f64 * input, right[i] as f64 * input];
            let mut h = x;
            for (v, blockers) in h.iter_mut().zip(self.blockers.iter_mut()) {
                let [first, second] = blockers;
                *v = second.run(first.run(*v, self.pole[0]), self.pole[1]);
            }
            self.heard.step();
            let peak = self.heard.run(0, h[0]).abs().max(self.heard.run(1, h[1]).abs());
            let (dry, wet, output) = (self.dry.next(), self.wet.next(), self.output.next());
            // The measured compressor is driven at half level until its share of the output is more.
            let drive = if MEASURED_LAW { wet.max(0.5) } else { 1.0 };
            let level = self.follower.next(drive * peak * INSERTION_LEVEL, &self.steps);
            let gain = self.gain_at(level);
            let y = |ch: usize| (output * (dry * x[ch] + wet / drive * (drive * gain * h[ch]).clamp(-ceiling, ceiling))) as f32;
            left[i] = y(0);
            right[i] = y(1);
        }
    }

    fn at_rest(&self) -> bool {
        self.follower.at_rest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_comp::testing::*;

    fn parameters(kind: f32, compression: f32, texture: f32) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[params::TYPE] = kind;
        p[params::COMPRESSION] = compression;
        p[params::TEXTURE] = texture;
        p
    }

    #[test]
    fn no_compression_is_the_input() {
        for rate in RATES {
            let mut p = parameters(4.0, 0.0, 30.0);
            p[params::INPUT] = 6.0;
            p[params::OUTPUT] = -6.0;
            assert!(gain::<OscairnParallel>(rate, 0.3, p).abs() < 1e-3);
            assert!(gain::<YamahaParallel>(rate, 0.3, p).abs() < 1e-3);
        }
    }

    #[test]
    fn every_character_raises_quiet_sound_more_than_loud() {
        for rate in RATES {
            for kind in 0..5 {
                let p = parameters(kind as f32, 100.0, 0.0);
                let quiet = gain::<YamahaParallel>(rate, 0.001, p);
                assert!((quiet - MEASURED[kind][0].gain_db[0]).abs() < 0.1, "{kind}: {quiet}");
                assert!(gain::<YamahaParallel>(rate, 0.5, p) < quiet - 1.0);
                assert!(gain::<OscairnParallel>(rate, 0.5, p) < gain::<OscairnParallel>(rate, 0.001, p) - 3.0);
            }
        }
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        let mut all = [parameters(0.0, 100.0, 0.0), parameters(4.0, 100.0, 100.0), parameters(2.0, 60.0, 35.0)];
        for p in &mut all {
            p[params::INPUT] = 18.0;
            p[params::OUTPUT] = 18.0;
        }
        settles::<OscairnParallel>(&all, 12.0);
        settles::<YamahaParallel>(&all, 12.0);
    }

    #[test]
    fn parameters_move_without_clicks() {
        let p = parameters(0.0, 100.0, 0.0);
        for (index, a, b) in [(params::TYPE, 0.0, 4.0), (params::COMPRESSION, 0.0, 100.0), (params::TEXTURE, 0.0, 100.0), (params::INPUT, -18.0, 0.0)] {
            let s = [steps::<OscairnParallel>(p, index, a, b), steps::<YamahaParallel>(p, index, a, b)];
            assert!(s.iter().all(|&s| s < 0.01), "parameter {index}: {s:?}");
        }
    }
}
