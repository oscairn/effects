// SPDX-License-Identifier: AGPL-3.0-or-later
//! The overdrive before the rotary (the organ chain is organ -> drive -> rotary, and the drive is an optional
//! separate plugin): the rotary's reviewed cabinet drive on its own -- the shared 2x path
//! (`crate::oversample`), the measured curve and the rotary's amount law -- with an output level and a dry/wet
//! mix, and no allocation.
//!
//! The curve is the shared `drive_curve` (`data/measurements/rotary-drive/README.md`), and the amount law is the
//! rotary's (`dsp/src/rotary.rs`): the gain into the curve is `1 + 4 x amount` (+14 dB at Drive 1 with the trim
//! at 1: a choice for the ear, not a measured value), the curve's gain at rest (`DRIVE_SLOPE`) is divided back
//! out so a quiet signal keeps its level, and up to amount 1 the curve fades in, so the drive starts from the
//! input.
//!
//! The output level is setBfree's `gainout` law by its decibel value: `b_overdrive/overdrive.c:566-569` maps
//! the port's 0..1 to `0.1 + (10 - 0.1) x u`, whose ends are `20 log10` of -20..+20 dB.
//!
//! The controls glide per sample as the rotary's do (`dsp/src/rotary.rs`: `GLIDING`, `GLIDE`, the `cur` table
//! and the per-sample approach), the output entry a linear gain, not the decibel parameter. The kernel reports
//! `quiet` the way the rotary's kernel does (`silent` input samples against a tail, `dsp/src/rotary.rs`), the
//! tail the 2x path's delay (`crate::oversample::Drive::run`: the driven sample 15 samples back), after which
//! the path has nothing but silence in it.
use crate::math;
use crate::oversample::{shape, Drive, DRIVE_SLOPE};
use crate::MAX_PARAMS;

// The parameter table's indices.
pub const DRIVE: usize = 0;
pub const OUTPUT: usize = 1;
pub const MIX: usize = 2;
pub const PARAMS: usize = 3;

/// The continuous controls glide to a new value over this long, in seconds (the rotary's `GLIDE`,
/// `dsp/src/rotary.rs`).
const GLIDE: f64 = 0.02;
/// The controls that glide, the output entry a linear gain (the rotary's `GLIDING`, `dsp/src/rotary.rs`).
const GLIDING: [usize; 3] = [DRIVE, OUTPUT, MIX];
/// Input samples in a row that were silent before the output is silence: the 2x path's delay
/// (`crate::oversample::Drive::run`, the driven sample 15 samples back, so 16 inputs).
const PATH_TAIL: usize = 16;

/// The output level's linear gain for a value in decibels: `20 log10` of setBfree's `gainout`
/// (`b_overdrive/overdrive.c:568`).
#[inline]
fn output_gain(db: f64) -> f64 {
    math::powf(10.0, db / 20.0)
}

/// The overdrive kernel: the shared 2x path and the gliding controls, with no allocation. The path's memory is
/// its own; the host hands nothing in.
pub struct Overdrive {
    rate: f64,
    /// The gliding controls; the output entry is a linear gain, not the decibel parameter.
    cur: [f64; PARAMS],
    /// False until the first block, which takes the controls at once instead of gliding up from zero.
    started: bool,
    /// The shared 2x path, one per channel: each keeps its own channel's history.
    drive: [Drive; 2],
    /// Input samples in a row that were silent, counted up to `tail`.
    silent: usize,
    /// Silent input samples after which the output has died away: the path's delay.
    tail: usize,
}

impl Overdrive {
    pub fn new(rate: f64) -> Overdrive {
        Overdrive { rate, cur: [0.0; PARAMS], started: false, drive: [Drive::new(), Drive::new()], silent: 0, tail: PATH_TAIL }
    }

    /// As constructed: the path cleared, the controls to be taken at once.
    pub fn clear(&mut self) {
        self.started = false;
        self.silent = 0;
        self.drive = [Drive::new(), Drive::new()];
    }

    /// True once the input has been silent long enough for the output to have died away.
    pub fn quiet(&self) -> bool {
        self.silent >= self.tail
    }

    /// A run of frames in place, the parameter table constant through it. Drive 0 and Mix 0 leave the input bit
    /// for bit.
    pub fn run(&mut self, p: &[f32; MAX_PARAMS], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        if left[..n].iter().chain(right[..n].iter()).all(|&x| x == 0.0) {
            self.silent = (self.silent + n).min(self.tail);
        } else {
            self.silent = 0;
        }
        let mut target = [0.0f64; PARAMS];
        for &i in GLIDING.iter() {
            target[i] = p[i] as f64;
        }
        target[OUTPUT] = output_gain(p[OUTPUT] as f64);
        if !self.started {
            self.cur = target;
            self.started = true;
        }
        let glide = 1.0 / (GLIDE * self.rate);
        // The amount is the gain into the curve, 1 + 4 x amount (+14 dB at Drive 1: a choice for the ear, not a
        // measured value), with the curve's gain at rest (DRIVE_SLOPE) divided back out so a quiet signal keeps
        // its level; up to amount 1 the curve fades in, so the drive starts from the input.
        let mut amount = self.cur[DRIVE] as f32;
        let mut gain = 1.0 + 4.0 * amount;
        let mut norm = 1.0 / (gain * DRIVE_SLOPE);
        // Once every control has reached its target the glide costs nothing.
        let mut gliding = GLIDING.iter().any(|&k| self.cur[k] != target[k]);
        for i in 0..n {
            if gliding {
                gliding = false;
                for &k in GLIDING.iter() {
                    let d = target[k] - self.cur[k];
                    self.cur[k] += if d > glide {
                        glide
                    } else if d < -glide {
                        -glide
                    } else {
                        d
                    };
                    gliding |= self.cur[k] != target[k];
                }
                amount = self.cur[DRIVE] as f32;
                gain = 1.0 + 4.0 * amount;
                norm = 1.0 / (gain * DRIVE_SLOPE);
            }
            let (l, r) = (left[i], right[i]);
            // The path runs on every sample so its history is current when the drive comes on; at amount 0 the
            // caller keeps the input, so the output is the input exactly.
            let driven_l = self.drive[0].run(l, |z| shape(z, amount, gain, norm));
            let driven_r = self.drive[1].run(r, |z| shape(z, amount, gain, norm));
            let (wet_l, wet_r) = if amount > 0.0 { (driven_l, driven_r) } else { (l, r) };
            let (mix, output) = (self.cur[MIX] as f32, self.cur[OUTPUT] as f32);
            left[i] = l + mix * (wet_l * output - l);
            right[i] = r + mix * (wet_r * output - r);
        }
    }
}
