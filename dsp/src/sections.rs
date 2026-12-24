// SPDX-License-Identifier: AGPL-3.0-or-later
//! Second-order sections for the analog-style models (`analog_delay.rs`, `clean_combo.rs`): their designs, and a
//! stereo cascade that crossfades from one design to the next, so a switched cabinet or a turned knob does not click.
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::math::{self, PI};

/// `b0, b1, b2, a1, a2` with `a0` = 1.
pub(crate) type Section = [f64; 5];
pub(crate) const UNITY: Section = [1.0, 0.0, 0.0, 0.0, 0.0];

const FADE_SECONDS: f64 = 0.005;

pub(crate) fn scaled(mut s: Section, gain: f64) -> Section {
    for b in &mut s[..3] {
        *b *= gain;
    }
    s
}

/// The section an `eq.rs` design sets.
pub(crate) fn taken(design: impl FnOnce(&mut Biquad)) -> Section {
    let mut b = Biquad::default();
    design(&mut b);
    [b.b0, b.b1, b.b2, b.a1, b.a2]
}

pub(crate) fn high_pass1(hz: f64, rate: f64) -> Section {
    taken(|b| eq::highpass1(b, rate, hz))
}

/// A second-order low-pass (or high-pass) at `hz` (prewarped) with quality `q`.
pub(crate) fn second_order(hz: f64, q: f64, high: bool, rate: f64) -> Section {
    let k = math::tan(PI * hz.min(0.45 * rate) / rate);
    let d = 1.0 / (1.0 + k / q + k * k);
    let (b, sign) = if high { (d, -2.0) } else { (k * k * d, 2.0) };
    [b, sign * b, b, 2.0 * (k * k - 1.0) * d, (1.0 - k / q + k * k) * d]
}

/// The bilinear section of `(c0 + c1 s + c2 s^2) / (d0 + d1 s + d2 s^2)` with s standing for `(1 - 1/z) / (1 + 1/z)`.
pub(crate) fn bilinear(c: [f64; 3], d: [f64; 3]) -> Section {
    let z = |p: [f64; 3]| [p[0] + p[1] + p[2], 2.0 * (p[0] - p[2]), p[0] - p[1] + p[2]];
    let (b, a) = (z(c), z(d));
    [b[0] / a[0], b[1] / a[0], b[2] / a[0], a[1] / a[0], a[2] / a[0]]
}

/// A section fitted at 44.1 kHz, moved to `rate`: exact at 44.1 kHz, elsewhere the same analog filter, matched at
/// 4 kHz.
pub(crate) fn moved(s: Section, rate: f64) -> Section {
    if rate == DESIGN_RATE {
        return s;
    }
    let k = math::tan(PI * 4000.0 / DESIGN_RATE) / math::tan(PI * 4000.0 / rate);
    let analog = |p0: f64, p1: f64, p2: f64| [p0 + p1 + p2, 2.0 * (p0 - p2) * k, (p0 - p1 + p2) * k * k];
    bilinear(analog(s[0], s[1], s[2]), analog(1.0, s[3], s[4]))
}

/// A section at 44.1 kHz moved to `rate`, matched at its own poles' frequency, so a resonance stays in tune.
pub(crate) fn tuned(s: Section, rate: f64) -> Section {
    if rate == DESIGN_RATE {
        return s;
    }
    let t = math::sqrt((1.0 + s[3] + s[4]) / (1.0 - s[3] + s[4]));
    // Below 44.1 kHz the poles can lie past half the rate, where the tangent turns negative and the section unstable.
    let k = t / math::tan((math::atan(t) * DESIGN_RATE / rate).min(0.49 * PI));
    let analog = |p0: f64, p1: f64, p2: f64| [p0 + p1 + p2, 2.0 * (p0 - p2) * k, (p0 - p1 + p2) * k * k];
    bilinear(analog(s[0], s[1], s[2]), analog(1.0, s[3], s[4]))
}

/// `(1 + s / zero) / (1 + s / pole)` at 44.1 kHz, both in Hz on the bilinear transform's own axis; an infinite corner
/// is none, and a zero at 0 leaves `(s / pole) / (1 + s / pole)`, a high-pass.
pub(crate) fn first_order(zero: f64, pole: f64) -> Section {
    let k = DESIGN_RATE / PI;
    let (c0, c1) = if zero == 0.0 { (0.0, k / pole) } else { (1.0, k / zero) };
    let a = 1.0 + k / pole;
    [(c0 + c1) / a, (c0 - c1) / a, 0.0, (1.0 - k / pole) / a, 0.0]
}

/// Two first-order sections as one.
pub(crate) fn joined(a: Section, b: Section) -> Section {
    [a[0] * b[0], a[0] * b[1] + a[1] * b[0], a[1] * b[1], a[3] + b[3], a[3] * b[3]]
}

/// A pair of roots at `hz` (on that same axis) with quality `q`, as the coefficients of 1, s and s^2.
pub(crate) fn pair(hz: f64, q: f64) -> [f64; 3] {
    let w = DESIGN_RATE / PI / hz;
    [1.0, w / q, w * w]
}

/// The common three-knob tone network as two bilinear sections at 44.1 kHz: the resistances of the treble pot, the
/// bass pot's and the middle pot's settings and the slope resistor, the three capacitors (ohms and farads), and the
/// treble pot's position.
pub(crate) fn tone_circuit([r1, r2, r3, r4]: [f64; 4], [c1, c2, c3]: [f64; 3], t: f64) -> [Section; 2] {
    // The network's transfer function, s (b1 + b2 s + b3 s^2) / (1 + a1 s + a2 s^2 + a3 s^3).
    let ccc = c1 * c2 * c3;
    let b1 = t * c1 * r1 + (c1 + c2 + c3) * r3 + (c1 + c2) * r2;
    let b2 = t * c1 * (c2 + c3) * r1 * r4 + c1 * (c2 + c3) * r3 * (r1 + r4) + r2 * (c1 * c2 * r1 + (c1 * c2 + c1 * c3) * r4 + (c1 + c2) * c3 * r3);
    let b3 = ccc * r2 * (r1 * r3 + r3 * r4 + t * r1 * r4);
    let a1 = c1 * r1 + (c1 + c2 + c3) * r3 + (c2 + c3) * r4 + (c1 + c2) * r2;
    let a2 = c1 * (c2 + c3) * (r1 * r3 + r1 * r4 + r3 * r4) + r2 * ((c1 * c2 + c1 * c3 + c2 * c3) * r4 + c1 * c2 * r1 + (c1 + c2) * c3 * r3);
    let a3 = ccc * r2 * (r1 * r3 + r3 * r4 + r1 * r4);
    // With s in units of the bilinear's 2 / T. The poles are real: take out the fastest, 1 + s / p, by Newton's
    // method on q^3 - a1 q^2 + a2 q - a3 (q = 1 / p) from below its smallest root.
    let k = 2.0 * DESIGN_RATE;
    let (b1, b2, b3) = (b1 * k, b2 * k * k, b3 * k * k * k);
    let (a1, a2, a3) = (a1 * k, a2 * k * k, a3 * k * k * k);
    let mut q = 0.0;
    for _ in 0..24 {
        q -= (((q - a1) * q + a2) * q - a3) / ((3.0 * q - 2.0 * a1) * q + a2);
    }
    // 1 + a1 s + a2 s^2 + a3 s^3 = (1 + q s) (1 + d1 s + d2 s^2).
    let d1 = a1 - q;
    let d2 = a2 - q * d1;
    [bilinear([0.0, 1.0, 0.0], [1.0, q, 0.0]), bilinear([b1, b2, b3], [1.0, d1, d2])]
}

/// The gain of a cascade at `hz`, in decibels.
pub(crate) fn response_db(s: &[Section], hz: f64, rate: f64) -> f64 {
    let w = 2.0 * PI * hz / rate;
    let square = |a: f64, b: f64, c: f64| {
        let (re, im) = (a + b * math::cos(w) + c * math::cos(2.0 * w), b * math::sin(w) + c * math::sin(2.0 * w));
        re * re + im * im
    };
    s.iter().map(|s| 10.0 * math::log10(square(s[0], s[1], s[2]) / square(1.0, s[3], s[4]))).sum()
}

/// One design with its two channels' states (transposed direct form II).
#[derive(Clone, Copy)]
pub(crate) struct Bank<const N: usize> {
    pub(crate) s: [Section; N],
    z: [[[f64; 2]; N]; 2],
}
impl<const N: usize> Bank<N> {
    pub(crate) fn new(s: [Section; N]) -> Self {
        Bank { s, z: [[[0.0; 2]; N]; 2] }
    }
    #[inline]
    pub(crate) fn run(&mut self, ch: usize, mut x: f64) -> f64 {
        for (s, z) in self.s.iter().zip(self.z[ch].iter_mut()) {
            let y = s[0] * x + z[0];
            z[0] = s[1] * x - s[3] * y + z[1];
            z[1] = s[2] * x - s[4] * y;
            x = y;
        }
        x
    }
}

/// A bank on its way from one design to the next in straight lines, for a filter that never stands still. Every design
/// on the way is stable, as the two ends are.
pub(crate) struct Moving<const N: usize> {
    bank: Bank<N>,
    step: [Section; N],
}
impl<const N: usize> Moving<N> {
    pub(crate) fn new() -> Self {
        Moving { bank: Bank::new([UNITY; N]), step: [[0.0; 5]; N] }
    }
    /// Reaches the design after `steps` calls of [`Self::step`], or `now`.
    pub(crate) fn aim(&mut self, to: [Section; N], steps: usize, now: bool) {
        if now {
            self.bank.s = to;
        }
        for ((step, to), s) in self.step.iter_mut().flatten().zip(to.iter().flatten()).zip(self.bank.s.iter().flatten()) {
            *step = (to - s) / steps as f64;
        }
    }
    /// Called before every frame.
    #[inline]
    pub(crate) fn step(&mut self) {
        for (s, step) in self.bank.s.iter_mut().flatten().zip(self.step.iter().flatten()) {
            *s += step;
        }
    }
    #[inline]
    pub(crate) fn run(&mut self, ch: usize, x: f64) -> f64 {
        self.bank.run(ch, x)
    }
}

pub(crate) struct Cascade<const N: usize> {
    now: Bank<N>,
    old: Bank<N>,
    /// The design asked for; taken up when the running crossfade is over.
    want: [Section; N],
    fresh: bool,
    fade: i32,
    fade_len: i32,
}
impl<const N: usize> Cascade<N> {
    pub(crate) fn new(rate: f64) -> Self {
        let bank = Bank::new([UNITY; N]);
        Cascade { now: bank, old: bank, want: [UNITY; N], fresh: false, fade: 0, fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1) }
    }

    /// Asks for a design. `fresh` starts it from silence instead of the running design's states: for one whose
    /// sections do not correspond to the running ones'. `now` takes it at once, with cleared states.
    pub(crate) fn set(&mut self, design: [Section; N], fresh: bool, now: bool) {
        self.want = design;
        self.fresh |= fresh;
        if now {
            self.now = Bank::new(design);
            self.fade = 0;
            self.fresh = false;
        }
    }

    /// Called before every frame.
    #[inline]
    pub(crate) fn step(&mut self) {
        if self.fade > 0 {
            self.fade -= 1;
        } else if self.want != self.now.s {
            self.old = self.now;
            self.now.s = self.want;
            if self.fresh {
                self.now.z = [[[0.0; 2]; N]; 2];
            }
            self.fresh = false;
            self.fade = self.fade_len;
        }
    }

    #[inline]
    pub(crate) fn run(&mut self, ch: usize, x: f64) -> f64 {
        let y = self.now.run(ch, x);
        if self.fade == 0 {
            return y;
        }
        let old = self.old.run(ch, x);
        y + (old - y) * self.fade as f64 / self.fade_len as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designs_have_their_corners_at_every_rate() {
        for rate in [44100.0, 48000.0, 96000.0] {
            for hz in [100.0, 1000.0, 8000.0] {
                for high in [false, true] {
                    let s = second_order(hz, 0.5f64.sqrt(), high, rate);
                    assert!((response_db(&[s], hz, rate) + 3.01).abs() < 0.01);
                }
                assert!((response_db(&[high_pass1(hz, rate)], hz, rate) + 3.01).abs() < 0.01);
            }
        }
    }

    #[test]
    fn joined_sections_are_both() {
        let (a, b) = (first_order(300.0, 90.0), first_order(0.0, 20.0));
        for hz in [30.0, 500.0, 9000.0] {
            assert!((response_db(&[joined(a, b)], hz, DESIGN_RATE) - response_db(&[a, b], hz, DESIGN_RATE)).abs() < 1e-6);
        }
        assert!((response_db(&[a], 5000.0, DESIGN_RATE) - 20.0 * math::log10(90.0 / 300.0)).abs() < 0.1);
        let peak = bilinear([0.0, pair(500.0, 4.0)[1], 0.0], pair(500.0, 4.0));
        assert!(response_db(&[peak], 500.0, DESIGN_RATE).abs() < 0.01);
    }

    #[test]
    fn a_moved_section_keeps_its_response() {
        let s = [second_order(2500.0, 2.0, false, DESIGN_RATE), second_order(90.0, 0.7, true, DESIGN_RATE)];
        for rate in [48000.0, 96000.0] {
            for hz in [50.0, 400.0, 2500.0, 6000.0] {
                let d = response_db(&s.map(|s| moved(s, rate)), hz, rate) - response_db(&s, hz, DESIGN_RATE);
                assert!(d.abs() < 0.7, "{rate} {hz}: {d}");
            }
        }
    }

    #[test]
    fn a_new_design_fades_in() {
        for fresh in [false, true] {
            let mut c = Cascade::<1>::new(48000.0);
            c.set([scaled(second_order(20000.0, 0.7, false, 48000.0), 1.0)], false, true);
            let (mut last, mut step) = (1.0, 0.0f64);
            for i in 0..2000 {
                if i == 1000 {
                    c.set([scaled(UNITY, 0.1)], fresh, false);
                }
                c.step();
                let y = c.run(0, 1.0);
                if i > 100 {
                    step = step.max((y - last).abs());
                }
                last = y;
            }
            assert!((last - 0.1).abs() < 1e-9 && step < 0.05, "{last} {step}");
        }
    }

    #[test]
    fn a_tuned_section_is_stable_at_low_rates() {
        for rate in [32000.0, 40000.0, 22050.0, 8000.0] {
            for hz in [1000.0, 12000.0, 16000.0, 19000.0] {
                let s = tuned(second_order(hz, 2.0, false, DESIGN_RATE), rate);
                assert!(s[4].abs() < 1.0 && s[3].abs() < 1.0 + s[4], "{rate} {hz}: {s:?}");
            }
        }
    }
}
