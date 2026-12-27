// SPDX-License-Identifier: AGPL-3.0-or-later
//! The EQ building blocks every fitted effect shares (C++: effects/FiveBandEq.h): the biquad, the 44.1 kHz design
//! rate, the first-order shelf, and the rate-matched cascade that replaces a 44.1 kHz design at other rates.
use crate::{math, ratematch};

/// The rate the fitted laws are designed at.
pub const DESIGN_RATE: f64 = 44100.0;

/// One second-order section in transposed direct form II, double precision, two channels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
    pub z1: [f64; 2],
    pub z2: [f64; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: [0.0; 2], z2: [0.0; 2] }
    }
}

impl Biquad {
    #[inline]
    pub fn run(&mut self, ch: usize, x: f32) -> f32 {
        let x = x as f64;
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y as f32
    }
    pub fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }
    pub fn set(&mut self, c0: f64, c1: f64, c2: f64, d0: f64, d1: f64, d2: f64) {
        self.b0 = c0 / d0;
        self.b1 = c1 / d0;
        self.b2 = c2 / d0;
        self.a1 = d1 / d0;
        self.a2 = d2 / d0;
    }
}

/// A first-order shelf, bilinear at 44.1 kHz with K = tan(pi f / 44100) at the set frequency: low (gain at DC) or
/// high (gain at Nyquist).
pub fn first_order_shelf(b: &mut Biquad, hz: f64, db: f64, high: bool) {
    first_order_shelf_at(b, hz, db, high, DESIGN_RATE);
}

/// [`first_order_shelf`] bilinear at `rate` instead of 44.1 kHz.
pub fn first_order_shelf_at(b: &mut Biquad, hz: f64, db: f64, high: bool, rate: f64) {
    let k = math::tan(math::PI * hz.min(0.49 * rate) / rate);
    let a = math::powf(10.0, db.abs() / 20.0);
    // As (c1 s + c0) / (d1 s + d0), s = (1 - 1/z) / (1 + 1/z).
    let (mut c1, mut c0, mut d1, mut d0) = (1.0, k, 1.0, k);
    if !high {
        if db >= 0.0 {
            c0 = k * a
        } else {
            d0 = k * a
        }
    } else if db >= 0.0 {
        c1 = a
    } else {
        d1 = a
    }
    b.set(c1 + c0, c0 - c1, 0.0, d1 + d0, d0 - d1, 0.0);
}

/// True when `b` is the exact identity section.
#[inline]
pub fn is_identity(b: &Biquad) -> bool {
    b.b0 == 1.0 && b.b1 == b.a1 && b.b2 == b.a2
}

/// The three band-passes, weights and roles of the five-band boost/cut network at 44.1 kHz as up to three biquads.
pub fn network_biquads(bp: &[Biquad; 3], weight: &[f64; 3], role: &[i32; 3], out: &mut [Biquad; 3]) -> usize {
    let mut input = [ratematch::Section::default(); 3];
    let mut sec = [ratematch::Section::default(); 3];
    for i in 0..3 {
        input[i].b = [bp[i].b0, bp[i].b1, bp[i].b2];
        input[i].a[1] = bp[i].a1;
        input[i].a[2] = bp[i].a2;
    }
    let n = ratematch::network_sections(&input, weight, role, &mut sec);
    for i in 0..n {
        out[i].set(sec[i].b[0], sec[i].b[1], sec[i].b[2], 1.0, sec[i].a[1], sec[i].a[2]);
    }
    n
}

/// Q at `rate` for a peaking section whose 44.1 kHz design has centre `hz` and Q `q`.
pub fn peaking_q_at(rate: f64, hz: f64, q: f64) -> f64 {
    if rate == DESIGN_RATE {
        return q;
    }
    if !rate.is_finite() || rate <= 0.0 || !hz.is_finite() || hz <= 0.0 || !q.is_finite() || q <= 0.0 {
        return if q.is_finite() { q.max(1e-6) } else { 1.0 };
    }
    let u = 1.0 / q;
    let k1 = math::tan(math::PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE);
    let root = math::sqrt(u * u + 4.0);
    let hi = (DESIGN_RATE / math::PI * math::atan(k1 * (root + u) / 2.0)).min(0.499 * rate);
    let lo = (DESIGN_RATE / math::PI * math::atan(k1 * (root - u) / 2.0)).clamp(1e-6, hi * 0.999999);
    let ratio = (math::tan(math::PI * hi / rate) / math::tan(math::PI * lo / rate)).max(1.0 + 1e-12);
    1.0 / (2.0 * math::sinh(math::ln(ratio) / 2.0))
}

/// Peaking section; `widen` enables the five-band EQ's widening of high, narrow bands.
pub fn peaking(f: &mut Biquad, rate: f64, hz: f64, gain_db: f64, q: f64, widen: bool) {
    let rate = if rate.is_finite() && rate > 0.0 { rate } else { DESIGN_RATE };
    let a = math::powf(10.0, gain_db / 40.0);
    let hz = hz.min(0.49 * DESIGN_RATE.min(rate));
    let r = if widen { (1.25517 - 4.8172e-5 * hz - 0.1 * math::log10(q)).clamp(0.05, 1.0) } else { 1.0 };
    let qe = peaking_q_at(rate, hz, q * math::powf(10.0, -gain_db.abs() / 40.0) * r);
    let w0 = 2.0 * math::PI * hz / rate;
    let al = math::sin(w0) / (2.0 * qe);
    let c = math::cos(w0);
    f.set(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a);
}

/// Second-order shelf (slope 0.5) with the set frequency as the corner on the flat side.
pub fn shelf(f: &mut Biquad, rate: f64, hz: f64, gain_db: f64, high: bool) {
    let a = math::powf(10.0, gain_db.abs() / 40.0);
    let g = math::powf(10.0, gain_db / 40.0);
    let w = math::tan(math::PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE) * if high { 1.0 / a } else { a };
    let half_gain_hz = math::atan(w) * DESIGN_RATE / math::PI;
    let w0 = 2.0 * math::PI * half_gain_hz.min(0.49 * rate) / rate;
    let slope = 0.5;
    let q = 1.0 / math::sqrt((g + 1.0 / g) * (1.0 / slope - 1.0) + 2.0);
    let c = math::cos(w0);
    let s2 = 2.0 * math::sqrt(g) * math::sin(w0) / (2.0 * q);
    if high {
        f.set(
            g * ((g + 1.0) + (g - 1.0) * c + s2),
            -2.0 * g * ((g - 1.0) + (g + 1.0) * c),
            g * ((g + 1.0) + (g - 1.0) * c - s2),
            (g + 1.0) - (g - 1.0) * c + s2,
            2.0 * ((g - 1.0) - (g + 1.0) * c),
            (g + 1.0) - (g - 1.0) * c - s2,
        );
    } else {
        f.set(
            g * ((g + 1.0) - (g - 1.0) * c + s2),
            2.0 * g * ((g - 1.0) - (g + 1.0) * c),
            g * ((g + 1.0) - (g - 1.0) * c - s2),
            (g + 1.0) + (g - 1.0) * c + s2,
            -2.0 * ((g - 1.0) + (g + 1.0) * c),
            (g + 1.0) + (g - 1.0) * c - s2,
        );
    }
}

/// Rounds biquad coefficients to 16-bit words with `shift` integer bits (steps of `2^(shift - 15)`), correcting the
/// numerator and denominator sums when their rounding error exceeds half a step.
pub fn round_to_steps(b: &mut Biquad, shift: i32, second_order: bool) {
    let step = math::ldexp(1.0, shift - 15);
    let group = |c: &mut [&mut f64]| {
        let n = c.len();
        let mut e = [0.0f64; 3];
        for i in 0..n {
            let x = (*c[i] as f32 as f64) / step;
            let w = if x < 0.0 { math::ceil(x - 0.5) } else { math::floor(x + 0.5) };
            e[i] = w - x;
            *c[i] = w;
        }
        let s = if n > 1 { e[0] + e[1] + if n > 2 { e[2] } else { 0.0 } } else { 0.0 };
        if !(-0.5..=0.5).contains(&s) {
            let mut k = 0;
            for i in 1..n {
                if if s < 0.0 { e[i] < e[k] } else { e[i] > e[k] } {
                    k = i;
                }
            }
            *c[k] += if s < 0.0 { 1.0 } else { -1.0 };
        }
        for i in 0..n {
            *c[i] *= step;
        }
    };
    if second_order {
        group(&mut [&mut b.b0, &mut b.b1, &mut b.b2]);
        group(&mut [&mut b.a1, &mut b.a2]);
    } else {
        group(&mut [&mut b.b0, &mut b.b1]);
        group(&mut [&mut b.a1]);
    }
}

/// Unity-peak band-pass at `hz` with Q `q`, for the five-band network.
pub fn bandpass(f: &mut Biquad, rate: f64, hz: f64, q: f64) {
    let hz = hz.min(0.49 * DESIGN_RATE);
    let r = (1.25517 - 4.8172e-5 * hz - 0.1 * math::log10(q)).clamp(0.05, 1.0);
    let qe = peaking_q_at(rate, hz, q * r);
    let w0 = 2.0 * math::PI * hz / rate;
    let al = math::sin(w0) / (2.0 * qe);
    f.set(al, 0.0, -al, 1.0 + al, -2.0 * math::cos(w0), 1.0 - al);
}

/// First-order bilinear low-pass section at `hz` (prewarped).
pub fn lowpass1(f: &mut Biquad, rate: f64, hz: f64) {
    let k = math::tan(math::PI * hz.min(0.49 * rate) / rate);
    f.set(k, k, 0.0, 1.0 + k, k - 1.0, 0.0);
}

/// First-order bilinear high-pass section at `hz` (prewarped).
pub fn highpass1(f: &mut Biquad, rate: f64, hz: f64) {
    let k = math::tan(math::PI * hz.min(0.49 * rate) / rate);
    f.set(1.0, -1.0, 0.0, 1.0 + k, k - 1.0, 0.0);
}

/// Bandwidth-preserving factor on effective Q `qc` near Nyquist for the three-band EQ's peak.
pub fn mid_widening(hz: f64, qc: f64) -> f64 {
    let w0 = 2.0 * math::PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE;
    let bw = 2.0 / math::ln(2.0) * math::asinh(1.0 / (2.0 * qc));
    let qd = 1.0 / (2.0 * math::sinh(math::ln(2.0) / 2.0 * bw * w0 / math::sin(w0)));
    qd / qc
}

/// High shelf with Q 0.5 at the set frequency divided by sqrt(2) in the prewarped domain (Master EQ).
pub fn master_high_shelf(f: &mut Biquad, rate: f64, hz: f64, gain_db: f64) {
    let g = math::powf(10.0, gain_db / 40.0);
    let centre = math::atan(math::tan(math::PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE) / math::sqrt(2.0)) * DESIGN_RATE / math::PI;
    let w0 = 2.0 * math::PI * centre.min(0.49 * rate) / rate;
    let q = 0.5;
    let c = math::cos(w0);
    let s2 = 2.0 * math::sqrt(g) * math::sin(w0) / (2.0 * q);
    f.set(
        g * ((g + 1.0) + (g - 1.0) * c + s2),
        -2.0 * g * ((g - 1.0) + (g + 1.0) * c),
        g * ((g + 1.0) + (g - 1.0) * c - s2),
        (g + 1.0) - (g - 1.0) * c + s2,
        2.0 * ((g - 1.0) - (g + 1.0) * c),
        (g + 1.0) - (g - 1.0) * c - s2,
    );
}

/// The 44.1 kHz design's replacement at any other rate (C++: MatchedCascade in effects/FiveBandEq.h): up to three
/// biquads per section ([`crate::ratematch`]). Section i of the design keeps slot i, so its biquads keep their states
/// when other sections come and go. The first design is fitted and applied at once: set it where a millisecond does not
/// matter. A later one costs `set` nothing: each `process` does a small, bounded part of its fit, and the cascade
/// before it plays on until the fit is done, then crossfades to it in 2 ms. A design set during a fit waits for its
/// end, and only the newest waits.
pub struct MatchedCascade<const N: usize> {
    st: Option<CascadeState<N>>,
}

/// One section of each slot as the matcher takes it, and the newest request.
#[derive(Clone, Copy)]
struct Request<const N: usize> {
    s: [ratematch::Section; N],
    slot: [usize; N],
    count: usize,
    gen: u64,
}

#[derive(Clone, Copy)]
struct MatchResult<const N: usize> {
    s: [[ratematch::Section; 3]; N],
    cnt: [usize; N],
}

#[derive(Clone, Copy)]
struct Cascade<const N: usize> {
    sec: [[Biquad; 3]; N],
    cnt: [usize; N],
}

impl<const N: usize> Cascade<N> {
    fn empty(&self) -> bool {
        self.cnt.iter().all(|&c| c == 0)
    }
    #[inline]
    fn run(&mut self, ch: usize, mut x: f32) -> f32 {
        for s in 0..N {
            for k in 0..self.cnt[s] {
                x = self.sec[s][k].run(ch, x);
            }
        }
        x
    }
    fn reset(&mut self) {
        for s in self.sec.iter_mut() {
            for b in s.iter_mut() {
                b.reset();
            }
        }
    }
}

struct CascadeState<const N: usize> {
    matcher: ratematch::Matcher,
    rate: f64,
    want: Request<N>,
    job: Request<N>, // the request in the matcher, or the last one it finished
    busy: bool,      // the matcher is at work on it
    have: bool,
    result: MatchResult<N>,
    fresh: bool, // a result not yet taken
    cur: Cascade<N>,
    old: Cascade<N>,
    fade: usize,
    fade_len: usize,
}

impl<const N: usize> Default for MatchedCascade<N> {
    fn default() -> Self {
        MatchedCascade { st: None }
    }
}

impl<const N: usize> MatchedCascade<N> {
    pub const FADE_SECONDS: f64 = 0.002;
    /// How much of a fit one `process` does ([`ratematch::Matcher::run`]): about 4 us on an Apple M5.
    pub const FIT_BUDGET: u32 = 40;

    /// For `rate`; at 44.1 kHz it holds nothing and must not be used (the design runs as it is).
    pub fn prepare(&mut self, rate: f64) {
        assert!(N <= ratematch::MAX_SECTIONS);
        if rate == DESIGN_RATE {
            self.st = None;
            return;
        }
        let none = ratematch::Section::default();
        let request = Request { s: [none; N], slot: [0; N], count: 0, gen: 0 };
        self.st = Some(CascadeState {
            matcher: ratematch::Matcher::new(),
            rate,
            want: request,
            job: request,
            busy: false,
            have: false,
            result: MatchResult { s: [[none; 3]; N], cnt: [0; N] },
            fresh: false,
            cur: Cascade { sec: [[Biquad::default(); 3]; N], cnt: [0; N] },
            old: Cascade { sec: [[Biquad::default(); 3]; N], cnt: [0; N] },
            fade: 0,
            fade_len: (math::lround(Self::FADE_SECONDS * rate)).max(1) as usize,
        });
    }

    /// Clears the filters' states; the coefficients stay, but a result not yet applied is applied now, without a
    /// crossfade (nothing is heard yet after a reset). A fit in progress goes on.
    pub fn reset(&mut self) {
        let Some(s) = self.st.as_mut() else { return };
        s.cur.reset();
        s.old.reset();
        s.fade = 0;
        if s.fresh {
            s.apply(false);
        }
    }

    /// The 44.1 kHz design, one entry per slot, None for a section left out (identity).
    pub fn set(&mut self, design: [Option<&Biquad>; N]) {
        let Some(s) = self.st.as_mut() else { return };
        let mut req = Request { s: [ratematch::Section::default(); N], slot: [0; N], count: 0, gen: 0 };
        for (i, d) in design.iter().enumerate() {
            if let Some(d) = d {
                let x = &mut req.s[req.count];
                x.b = [d.b0, d.b1, d.b2];
                x.a[1] = d.a1;
                x.a[2] = d.a2;
                req.slot[req.count] = i;
                req.count += 1;
            }
        }
        if s.have && same_design(&req, &s.want) {
            return;
        }
        req.gen = s.want.gen + 1;
        s.want = req;
        if !s.have {
            // The first design: applied without a crossfade.
            s.have = true;
            while !s.fresh {
                s.advance(u32::MAX);
            }
            s.apply(false);
        }
    }

    /// Whether the last design set is what plays: no fit, no result and no crossfade is left.
    pub fn settled(&self) -> bool {
        self.st.as_ref().is_none_or(|s| s.job.gen == s.want.gen && !s.busy && !s.fresh && s.fade == 0)
    }

    /// Runs `n` frames through the cascade in place, scaled by `gain`, after the next part of a fit in progress.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], n: usize, gain: f64) {
        let Some(s) = self.st.as_mut() else { return };
        s.advance(Self::FIT_BUDGET);
        if s.fade == 0 && s.fresh {
            s.apply(true);
        }
        if s.fade == 0 && s.cur.empty() {
            // No sections: each sample passes unchanged, times the gain.
            if gain != 1.0 {
                for i in 0..n {
                    left[i] = (left[i] as f64 * gain) as f32;
                    right[i] = (right[i] as f64 * gain) as f32;
                }
            }
            return;
        }
        for i in 0..n {
            let l = s.cur.run(0, left[i]) as f64;
            let r = s.cur.run(1, right[i]) as f64;
            if s.fade == 0 {
                left[i] = (l * gain) as f32;
                right[i] = (r * gain) as f32;
                continue;
            }
            let w = s.fade as f64 / s.fade_len as f64;
            let ol = s.old.run(0, left[i]) as f64;
            let or = s.old.run(1, right[i]) as f64;
            left[i] = ((l + w * (ol - l)) * gain) as f32;
            right[i] = ((r + w * (or - r)) * gain) as f32;
            s.fade -= 1;
        }
    }
}

fn same_design<const N: usize>(a: &Request<N>, b: &Request<N>) -> bool {
    a.count == b.count && (0..a.count).all(|i| a.slot[i] == b.slot[i] && a.s[i] == b.s[i])
}

impl<const N: usize> CascadeState<N> {
    /// The next part of the fit in progress, or of the newest request's.
    fn advance(&mut self, budget: u32) {
        if !self.busy {
            if self.job.gen == self.want.gen {
                return;
            }
            self.job = self.want;
            let n = self.job.count;
            if n > 0 {
                self.matcher.begin(&self.job.s[..n], self.rate, Some(&self.job.slot[..n]));
            }
            self.busy = n > 0;
        }
        if self.busy && self.matcher.run(budget) {
            return;
        }
        self.busy = false;
        self.result.cnt = [0; N];
        for i in 0..self.job.count {
            let (slot, fitted) = (self.job.slot[i], self.matcher.fitted(i));
            self.result.cnt[slot] = fitted.len();
            self.result.s[slot][..fitted.len()].copy_from_slice(fitted);
        }
        self.fresh = true;
    }

    /// Takes the result. A slot's biquads keep their states where they remain; new ones start from silence.
    fn apply(&mut self, crossfade: bool) {
        self.fresh = false;
        let r = &self.result;
        if crossfade {
            self.old = self.cur;
            self.fade = self.fade_len;
        }
        for s in 0..N {
            for k in 0..r.cnt[s] {
                let b = &mut self.cur.sec[s][k];
                if k >= self.cur.cnt[s] {
                    b.reset();
                }
                b.b0 = r.s[s][k].b[0];
                b.b1 = r.s[s][k].b[1];
                b.b2 = r.s[s][k].b[2];
                b.a1 = r.s[s][k].a[1];
                b.a2 = r.s[s][k].a[2];
            }
            self.cur.cnt[s] = r.cnt[s];
        }
    }
}
