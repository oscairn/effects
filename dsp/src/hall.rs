// SPDX-License-Identifier: AGPL-3.0-or-later
//! Building blocks the reverbs and several other kernels share: interpolation, delay lines, ramps and first-order
//! sections. (Hall A, which they were written for, is `rev_x_hall` now.)
use crate::math::{self, PI};

pub(crate) fn interp(x: &[f64], y: &[f64], v: f64) -> f64 {
    if v <= x[0] {
        return y[0];
    }
    for i in 1..x.len() {
        if v <= x[i] {
            return y[i - 1] + (y[i] - y[i - 1]) * (v - x[i - 1]) / (x[i] - x[i - 1]);
        }
    }
    y[x.len() - 1]
}

/// Fused multiply-add when the target has a hardware FMA instruction (matching C++ `-ffp-contract=fast`),
/// avoiding slow `libm::fma` calls on targets without it.
#[inline(always)]
pub(crate) fn madd(a: f64, b: f64, c: f64) -> f64 {
    #[cfg(all(feature = "std", any(target_arch = "aarch64", target_feature = "fma")))]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(all(feature = "std", any(target_arch = "aarch64", target_feature = "fma"))))]
    {
        a * b + c
    }
}
/// A delay line in the kernel's memory; lines are laid out contiguously from offset 0 in `Core::new`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Line {
    pub(crate) len: usize,
    pub(crate) w: usize,
}
impl Line {
    /// The longest delay it holds.
    pub(crate) fn cap(&self) -> usize {
        self.len - 1
    }
}

/// A delay line bound to its own backing slice for a block (`w < buf.len()` is maintained as an invariant).
pub(crate) struct LineBuf<'a> {
    pub(crate) buf: &'a mut [f32],
    pub(crate) w: usize,
}
impl<'a> LineBuf<'a> {
    #[inline(always)]
    pub(crate) fn take(line: Line, rest: &mut &'a mut [f32]) -> Self {
        assert!(line.w < line.len);
        let full = core::mem::take(rest);
        let (buf, tail) = full.split_at_mut(line.len);
        *rest = tail;
        LineBuf { buf, w: line.w }
    }
    /// Reads the sample pushed `d` pushes ago.
    ///
    /// # Safety
    /// Caller must ensure `1 <= d && d <= self.buf.len()`.
    #[inline(always)]
    pub(crate) unsafe fn read_unchecked(&self, d: usize) -> f64 {
        let len = self.buf.len();
        let r = if self.w >= d { self.w - d } else { self.w + len - d };
        unsafe { *self.buf.get_unchecked(r) as f64 }
    }
    #[inline(always)]
    pub(crate) fn push(&mut self, x: f64) {
        let len = self.buf.len();
        // SAFETY: `take` asserts `w < len` (so `len >= 1`), and the wrap below preserves `w < len`.
        unsafe {
            *self.buf.get_unchecked_mut(self.w) = x as f32;
        }
        let next = self.w + 1;
        self.w = if next == len { 0 } else { next };
    }
    /// A Schroeder all-pass whose delayed sample z the caller read.
    #[inline(always)]
    pub(crate) fn allpass(&mut self, g: f64, x: f64, z: f64) -> f64 {
        let v = madd(g, z, x);
        self.push(v);
        madd(-g, v, z)
    }
}

/// A gain or coefficient that ramps linearly to a new target over a fixed number of samples.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ramp {
    pub(crate) v: f64,
    target: f64,
    step: f64,
    left: i32,
}
impl Ramp {
    pub(crate) fn to(&mut self, t: f64, n: i32, now: bool) {
        self.target = t;
        if now {
            self.v = t;
            self.left = 0;
        } else {
            self.step = (t - self.v) / n as f64;
            self.left = n;
        }
    }
    #[inline]
    pub(crate) fn next(&mut self) -> f64 {
        if self.left > 0 {
            self.left -= 1;
            // The steps' rounding adds up: the last one is the target itself.
            self.v = if self.left == 0 { self.target } else { self.v + self.step };
        }
        self.v
    }
    /// The next value while a change ramps, the value as it stands otherwise.
    #[inline(always)]
    pub(crate) fn at<const RAMP: bool>(&mut self) -> f64 {
        if RAMP {
            self.next()
        } else {
            self.v
        }
    }
    /// `n` samples on at once.
    pub(crate) fn advance(&mut self, n: i32) {
        if self.left > 0 {
            let n = n.min(self.left);
            self.left -= n;
            self.v = if self.left == 0 { self.target } else { self.v + self.step * n as f64 };
        }
    }
}

/// First-order sections (bilinear at the running rate); coefficients ramp, states persist.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FirstOrder {
    b0: Ramp,
    b1: Ramp,
    a1: Ramp,
    x1: f64,
    y1: f64,
}
impl FirstOrder {
    #[inline(always)]
    pub(crate) fn run<const RAMP: bool>(&mut self, x: f64) -> f64 {
        let (b0, b1, a1) = if RAMP { (self.b0.next(), self.b1.next(), self.a1.next()) } else { (self.b0.v, self.b1.v, self.a1.v) };
        let y = madd(-a1, self.y1, madd(b1, self.x1, b0 * x));
        self.x1 = x;
        self.y1 = y;
        y
    }
    fn set(&mut self, c0: f64, c1: f64, d1: f64, n: i32, now: bool) {
        self.b0.to(c0, n, now);
        self.b1.to(c1, n, now);
        self.a1.to(d1, n, now);
    }
    // At other rates the low-pass keeps the 44.1 kHz design's response at 6.5 kHz: its bilinear warping there is
    // part of the reference's high-band decay and level.
    pub(crate) fn low_pass(&mut self, hz: f64, rate: f64, n: i32, now: bool) {
        if hz <= 0.0 || hz >= 0.49 * 44100.0 {
            return self.set(1.0, 0.0, 0.0, n, now);
        }
        let f0 = 6500.0f64.min(0.45 * rate);
        let k = math::tan(PI * hz / 44100.0) * math::tan(PI * f0 / rate) / math::tan(PI * f0 / 44100.0);
        self.set(k / (1.0 + k), k / (1.0 + k), (k - 1.0) / (k + 1.0), n, now);
    }
    pub(crate) fn high_pass(&mut self, hz: f64, rate: f64, n: i32, now: bool) {
        let k = math::tan(PI * hz.min(0.45 * rate) / rate);
        self.set(1.0 / (1.0 + k), -1.0 / (1.0 + k), (k - 1.0) / (k + 1.0), n, now);
    }
    // Low shelf: gain g (dB) at DC, 1 at high frequencies, centred (geometrically) at hz.
    pub(crate) fn low_shelf(&mut self, hz: f64, g_db: f64, rate: f64, n: i32, now: bool) {
        let k = math::tan(PI * hz.min(0.45 * rate) / rate);
        let s = math::powf(10.0, g_db / 40.0);
        let d = k / s + 1.0;
        self.set((k * s + 1.0) / d, (k * s - 1.0) / d, (k / s - 1.0) / d, n, now);
    }
    // High shelf: 1 at DC, gain g at high frequencies, the poles' corner at hz.
    pub(crate) fn high_shelf(&mut self, hz: f64, g: f64, rate: f64, n: i32, now: bool) {
        let k = math::tan(PI * hz.min(0.45 * rate) / rate);
        self.set((k + g) / (k + 1.0), (k - g) / (k + 1.0), (k - 1.0) / (k + 1.0), n, now);
    }
    pub(crate) fn clear(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// C's roundf: halves away from zero.
pub(crate) fn round_f32(x: f32) -> f32 {
    math::round(x as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some kernels swap what they play when a ramp reads exactly 0.
    #[test]
    fn a_ramp_ends_on_its_target() {
        for n in 1..=960 {
            for (from, to) in [(1.0, 0.0), (0.0, 1.0), (0.3, 0.7)] {
                let mut ramp = Ramp::default();
                ramp.to(from, n, true);
                ramp.to(to, n, false);
                let mut at_once = ramp;
                (0..n).for_each(|_| _ = ramp.next());
                at_once.advance(n / 2);
                at_once.advance(n);
                assert_eq!((ramp.v, at_once.v), (to, to), "{n} frames from {from}");
            }
        }
    }
}
