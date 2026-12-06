// SPDX-License-Identifier: AGPL-3.0-or-later
//! The 2x oversampling the organ chain's two driven stages share: the half-band's taps, the dot product they use,
//! and the 2x path itself (up, the curve on both 2x samples, down). The taps are
//! `data/measurements/rotary-drive/measure.py`'s `halfband`, whose response table is in `results.txt`; the curve
//! the path applies is the caller's; the rotary and the overdrive both pass the measured pade (`shape`). The path
//! holds one channel's history, so a stereo stage runs one per channel.

/// The 2x half-band's nonzero side taps h[1], h[3], .., h[15] (h[0] is 0.5, the even taps are 0): a
/// Hamming-windowed sinc at a quarter of the 2x rate, 31 taps (`data/measurements/rotary-drive/measure.py`,
/// `halfband`, whose response table is in `results.txt`).
#[allow(clippy::excessive_precision)] // the values as results.txt prints them
pub(crate) const HALFBAND: [f32; 8] =
    [3.15110202e-01, -9.67818893e-02, 4.90197225e-02, -2.67418089e-02, 1.40711426e-02, -6.71923004e-03, 2.93259117e-03, -1.69765273e-03];

/// The half-band as the up path's taps over the last 16 inputs, newest first, for the 2x sample between inputs
/// 8 and 7 back (times 2, the zero-stuffing's gain).
pub(crate) const UP: [f32; 16] = {
    let mut t = [0.0f32; 16];
    let mut j = 0;
    while j < 8 {
        t[8 + j] = 2.0 * HALFBAND[j];
        t[7 - j] = 2.0 * HALFBAND[j];
        j += 1;
    }
    t
};

/// The half-band as the down path's taps over the last 32 2x samples, newest first, centred on the 16th.
pub(crate) const DOWN: [f32; 32] = {
    let mut t = [0.0f32; 32];
    t[15] = 0.5;
    let mut j = 0;
    while j < 8 {
        t[14 - 2 * j] = HALFBAND[j];
        t[16 + 2 * j] = HALFBAND[j];
        j += 1;
    }
    t
};

/// A dot product in four lanes. LLVM keeps a float sum in order and so does not vectorize it, so on aarch64 it is
/// written with NEON; elsewhere four scalar lanes.
#[inline(always)]
pub(crate) fn dot<const N: usize>(a: &[f32; N], b: &[f32; N]) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::aarch64::*;
        // SAFETY: NEON is part of the aarch64 base; N is a multiple of 4 (16 or 32), so every load is in bounds.
        // Four accumulators, so the in-order Cortex-A53 is not waiting on one multiply-add chain.
        unsafe {
            let (pa, pb) = (a.as_ptr(), b.as_ptr());
            let mut acc = [vdupq_n_f32(0.0); 4];
            let mut k = 0;
            while k < N {
                acc[k / 4 % 4] = vfmaq_f32(acc[k / 4 % 4], vld1q_f32(pa.add(k)), vld1q_f32(pb.add(k)));
                k += 4;
            }
            vaddvq_f32(vaddq_f32(vaddq_f32(acc[0], acc[1]), vaddq_f32(acc[2], acc[3])))
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut acc = [0.0f32; 4];
        for (x, y) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            for l in 0..4 {
                acc[l] += x[l] * y[l];
            }
        }
        (acc[0] + acc[1]) + (acc[2] + acc[3])
    }
}

/// One stage's drive at 2x: the half-band up, the curve on both 2x samples, the half-band down, with no
/// allocation. The path runs on every sample so its history is current when the drive comes on; at curve 0
/// the caller keeps the input, so the output is the input exactly.
pub(crate) struct Drive {
    /// The base-rate inputs, written twice (at `xp` and `xp + 16`) so the last 16, newest first, are the slice at
    /// `xp`: a ring without a copy or a wrap per read.
    x: [f32; 32],
    xp: usize,
    /// The curved 2x samples the same way: the last 32, newest first, at `wp`.
    w: [f32; 64],
    wp: usize,
}

impl Drive {
    pub(crate) fn new() -> Drive {
        Drive { x: [0.0; 32], xp: 0, w: [0.0; 64], wp: 0 }
    }
    /// One base-rate sample in; the driven sample 15 samples back out (the two half-bands' delay), `curve` on the
    /// 2x signal.
    #[inline]
    pub(crate) fn run<F: Fn(f32) -> f32>(&mut self, input: f32, curve: F) -> f32 {
        self.xp = if self.xp == 0 { 15 } else { self.xp - 1 };
        self.x[self.xp] = input;
        self.x[self.xp + 16] = input;
        let x: &[f32; 16] = self.x[self.xp..self.xp + 16].try_into().unwrap();
        // The 2x sample on the input sample 8 back, and the one halfway to the next: a straight dot product
        // over the whole history, so it runs in vector lanes.
        let even = x[8];
        let odd = dot(&UP, x);
        self.wp = if self.wp < 2 { 30 } else { self.wp - 2 };
        let (e, o) = (curve(even), curve(odd));
        self.w[self.wp + 1] = e;
        self.w[self.wp + 33] = e;
        self.w[self.wp] = o;
        self.w[self.wp + 32] = o;
        let w: &[f32; 32] = self.w[self.wp..self.wp + 32].try_into().unwrap();
        dot(&DOWN, w)
    }
}

/// The curve's slope at rest: the derivative of `u (27 + u^2) / (27 + 9 u^2)` at `u = 0.5`, 689.0625 / 855.5625.
pub(crate) const DRIVE_SLOPE: f32 = 0.805_391_5;

/// The asymmetric tube-like curve (`data/measurements/rotary-drive/README.md`): `u (27 + u^2) / (27 + 9 u^2)`
/// with `u = x + 0.5`, which reaches 1 at `u = 3` with zero slope and is held at +-1 past it, minus its value at
/// `x = 0` (`13.625 / 29.25`) so silence stays silent. The measurement found it within 0.5 dB of
/// `tanh(x + 0.5) - tanh(0.5)` (0.387 dB), and it is a divide, not a libm call.
#[inline]
pub(crate) fn drive_curve(x: f32) -> f32 {
    let u = (x + 0.5).clamp(-3.0, 3.0);
    let v = u * u;
    u * (27.0 + v) / (27.0 + 9.0 * v) - 0.465_811_97
}

/// `amount` of the curve on `z`: `gain` into it and `norm` (`1 / (gain DRIVE_SLOPE)`) back out, the curve faded in
/// up to amount 1; the input itself at amount 0.
#[inline(always)]
pub(crate) fn shape(z: f32, amount: f32, gain: f32, norm: f32) -> f32 {
    if amount > 0.0 {
        z + amount.min(1.0) * (drive_curve(gain * z) * norm - z)
    } else {
        z
    }
}
