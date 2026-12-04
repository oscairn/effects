// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sample-rate matching for the fitted EQs (C++: effects/RateMatch.h, ported line for line). At any sample rate a
//! fitted EQ must sound as its 44.1 kHz design does. A bilinear section designed at another rate cannot follow the
//! 44.1 kHz design's warping near 20 kHz, so each 44.1 kHz section is replaced, at the running rate, by a cascade of
//! one to three biquads fitted to its magnitude response:
//!
//!  - grid: 48 log-spaced points from 20 Hz to 20 kHz, 12 more from 14 to 20 kHz, and 17 around each resonance of the
//!    section; above 20 kHz, 12 points up to Nyquist hold the 44.1 kHz response's continuation (up to 22.05 kHz,
//!    then its value there) loosely, and must not exceed it by more than 1 dB;
//!  - tolerance per point: 0.01 dB where the whole EQ is within 20 dB of its peak, 0.1 dB below;
//!  - starts, tried in order until one meets the tolerance (else the best is kept): the section's own roots moved to
//!    keep their frequencies in Hz; a Sanathanan-Koerner least-squares fit of |H|^2 as a ratio of polynomials of
//!    degree 2 in x = sin^2(pi f / rate), spectrally factored; the first with one more resonant pair near 22.05 kHz;
//!    Sanathanan-Koerner fits of degree 4 and 6;
//!  - each start is polished by Levenberg-Marquardt on the dB error, parametrised as analog quadratics at the running
//!    rate (log natural frequency and damping), which always give a stable, real biquad cascade by the bilinear
//!    transform. Poles above 20 kHz keep a damping of at least 0.05, and no pole is sharper than half the section's
//!    sharpest.
//!
//! Fixed-size arrays only; nothing allocates. The complex arithmetic follows libc++'s std::complex as Apple clang
//! builds it (the C++ build's) operation for operation, so the same libm gives the same fit.
// Indexed loops and negated comparisons (NaN-aware) on purpose: the C++ line for line, to check the port against it.
#![allow(clippy::needless_range_loop, clippy::manual_memcpy, clippy::neg_cmp_op_on_partial_ord)]
use crate::math;
use core::ops::{Add, Div, Mul, Neg, Sub};

const PI: f64 = math::PI;
pub const DESIGN_RATE: f64 = 44100.0;

/// A complex number, with libc++'s std::complex<double> arithmetic.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct C {
    pub re: f64,
    pub im: f64,
}

impl C {
    pub const fn new(re: f64, im: f64) -> C {
        C { re, im }
    }
    pub const fn real(re: f64) -> C {
        C { re, im: 0.0 }
    }
    pub fn abs(self) -> f64 {
        math::hypot(self.re, self.im)
    }
    pub fn norm(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    pub fn arg(self) -> f64 {
        math::atan2(self.im, self.re)
    }
    pub fn conj(self) -> C {
        C::new(self.re, -self.im)
    }
    /// std::polar for a finite, non-negative magnitude and a finite angle.
    pub fn polar(rho: f64, theta: f64) -> C {
        let x = rho * math::cos(theta);
        let y = rho * math::sin(theta);
        C::new(if x.is_nan() { 0.0 } else { x }, if y.is_nan() { 0.0 } else { y })
    }
    /// libc++'s sqrt: polar(sqrt(|x|), arg(x) / 2).
    pub fn sqrt(self) -> C {
        C::polar(math::sqrt(self.abs()), self.arg() / 2.0)
    }
}

impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
}
impl Add<f64> for C {
    type Output = C;
    fn add(self, o: f64) -> C {
        C::new(self.re + o, self.im)
    }
}
impl Add<C> for f64 {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(o.re + self, o.im)
    }
}
impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
}
impl Sub<f64> for C {
    type Output = C;
    fn sub(self, o: f64) -> C {
        C::new(self.re - o, self.im)
    }
}
impl Sub<C> for f64 {
    type Output = C;
    fn sub(self, o: C) -> C {
        // libc++: complex t(-y); t += x
        C::new(-o.re + self, -o.im)
    }
}
impl Neg for C {
    type Output = C;
    fn neg(self) -> C {
        C::new(-self.re, -self.im)
    }
}
impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        let (ac, bd, ad, bc) = (self.re * o.re, self.im * o.im, self.re * o.im, self.im * o.re);
        // shortcut: no C99 Annex G NaN/infinity recovery (libc++ has it); every operand here is finite.
        C::new(ac - bd, ad + bc)
    }
}
impl Mul<f64> for C {
    type Output = C;
    fn mul(self, o: f64) -> C {
        C::new(self.re * o, self.im * o)
    }
}
impl Mul<C> for f64 {
    type Output = C;
    fn mul(self, o: C) -> C {
        C::new(self * o.re, self * o.im)
    }
}
impl Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        // libc++ divides as _Complex double, which clang hands to compiler-rt's __divdc3: Apple's fuses these
        // multiply-adds (checked bit for bit), and its power-of-two scaling of the divisor is exact, so it is left out.
        let (a, b, c, d) = (self.re, self.im, o.re, o.im);
        let denom = math::fma(c, c, d * d);
        C::new(math::fma(a, c, b * d) / denom, math::fma(b, c, -(a * d)) / denom)
    }
}
impl Div<f64> for C {
    type Output = C;
    fn div(self, o: f64) -> C {
        C::new(self.re / o, self.im / o)
    }
}
impl Div<C> for f64 {
    type Output = C;
    fn div(self, o: C) -> C {
        C::real(self) / o
    }
}

/// A second-order section b0 + b1 z^-1 + b2 z^-2 over 1 + a1 z^-1 + a2 z^-2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub b: [f64; 3],
    pub a: [f64; 3],
}

impl Default for Section {
    fn default() -> Self {
        SECTION_ONE
    }
}
const SECTION_ONE: Section = Section { b: [1.0, 0.0, 0.0], a: [1.0, 0.0, 0.0] };
const C0: C = C::new(0.0, 0.0);

pub fn response(s: &Section, f: f64, rate: f64) -> C {
    let z1 = C::polar(1.0, -2.0 * PI * f / rate);
    let z2 = z1 * z1;
    (s.b[0] + s.b[1] * z1 + s.b[2] * z2) / (s.a[0] + s.a[1] * z1 + s.a[2] * z2)
}

pub fn response_db(s: &[Section], f: f64, rate: f64) -> f64 {
    let mut h = C::real(1.0);
    for x in s {
        h = h * response(x, f, rate);
    }
    20.0 * math::log10(h.abs() + 1e-300)
}

/// The same at z^-1 = z1 (precomputed).
pub fn response_db_z(s: &[Section], z1: C) -> f64 {
    let z2 = z1 * z1;
    let (mut num, mut den) = (C::real(1.0), C::real(1.0));
    for x in s {
        num = num * (x.b[0] + x.b[1] * z1 + x.b[2] * z2);
        den = den * (x.a[0] + x.a[1] * z1 + x.a[2] * z2);
    }
    10.0 * math::log10(num.norm() / den.norm() + 1e-300)
}

/// std::max(a, b): b only when a < b.
fn fmax(a: f64, b: f64) -> f64 {
    if a < b {
        b
    } else {
        a
    }
}
/// std::min(a, b): b only when b < a.
fn fmin(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}
fn sort(v: &mut [f64]) {
    v.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
}

// ---- polynomials ----

/// Roots of c[0] x^n + c[1] x^(n-1) + ... + c[n] (n <= 8), by the Aberth-Ehrlich iteration.
pub fn roots(c: &[f64], n: usize, out: &mut [C]) -> usize {
    let (mut c, mut n) = (c, n as isize);
    while n > 0 && c[0] == 0.0 {
        c = &c[1..];
        n -= 1;
    }
    if n <= 0 {
        return 0;
    }
    let n = n as usize;
    if n == 1 {
        out[0] = C::real(-c[1] / c[0]);
        return 1;
    }
    if n == 2 {
        let d = C::real(c[1] * c[1] - 4.0 * c[0] * c[2]).sqrt();
        // the numerically stable pair
        let q = -0.5 * (c[1] + if c[1] >= 0.0 { d } else { -d });
        out[0] = q / c[0];
        out[1] = if q.abs() > 0.0 { c[2] / q } else { C::real(0.0) };
        return 2;
    }
    let (mut a, mut da) = ([0.0; 9], [0.0; 9]);
    for i in 0..=n {
        a[i] = c[i] / c[0];
    }
    for i in 0..n {
        da[i] = a[i] * (n - i) as f64;
    }
    // initial guesses on a circle of the roots' geometric mean radius
    let r0 = math::powf(fmax(a[n].abs(), 1e-300), 1.0 / n as f64);
    for i in 0..n {
        out[i] = C::polar(r0 * (1.0 + 0.1 * i as f64 / n as f64), 2.0 * PI * (i as f64 + 0.25) / n as f64 + 0.4);
    }
    let mut done = [false; 8];
    for _ in 0..200 {
        let mut all = true;
        for i in 0..n {
            if done[i] {
                continue;
            }
            let (mut p, mut dp) = (C::real(1.0), C::real(da[0]));
            for k in 1..=n {
                p = p * out[i] + a[k];
            }
            for k in 1..n {
                dp = dp * out[i] + da[k];
            }
            if p.abs() == 0.0 {
                done[i] = true;
                continue;
            }
            let ratio = p / dp;
            let mut sum = C::real(0.0);
            for j in 0..n {
                if j != i {
                    sum = sum + 1.0 / (out[i] - out[j]);
                }
            }
            let w = ratio / (1.0 - ratio * sum);
            out[i] = out[i] - w;
            done[i] = w.abs() <= 1e-13 * fmax(out[i].abs(), 1e-300);
            all = all && done[i];
        }
        if all {
            break;
        }
    }
    // conjugate symmetry: snap nearly real roots
    for r in out.iter_mut().take(n) {
        if r.im.abs() < 1e-12 * fmax(1.0, r.abs()) {
            *r = C::real(r.re);
        }
    }
    n
}

// ---- analog quadratics at the running rate: s^2 + 2 zeta w0 s + w0^2 ----

#[derive(Clone, Copy, Debug, Default)]
pub struct Quad {
    pub w0: f64,
    /// < 0 marks s (s + w0): a zero at DC (first-order high-pass)
    pub ze: f64,
}
pub const MAX_QUADS: usize = 3;
/// Room for every quadratic a start can produce (C++: maxQuads + 1, which six roots at DC could overrun).
const START_QUADS: usize = 8;

/// Analog roots (one per entry, conjugates both present) into quadratics; a lone real root is paired with s = -2 rate.
pub fn roots_to_quads(s: &[C], n: usize, rate: f64, q: &mut [Quad]) -> usize {
    let mut nq = 0;
    let mut real = [0.0; 8];
    let (mut nr, mut at_dc) = (0usize, 0i32);
    for x in &s[..n] {
        if !x.re.is_finite() || !x.im.is_finite() {
            continue;
        }
        if x.abs() < 1e-9 * rate {
            at_dc += 1;
            continue;
        }
        if x.im > 1e-9 * fmax(1.0, x.abs()) {
            q[nq] = Quad { w0: x.abs(), ze: -x.re / x.abs() };
            nq += 1;
        } else if x.im.abs() <= 1e-9 * fmax(1.0, x.abs()) {
            real[nr] = x.re;
            nr += 1;
        }
    }
    sort(&mut real[..nr]);
    while at_dc > 0 {
        // s (s - u) with the nearest real root, else s (s + 2 rate)
        let u = if nr > 0 {
            nr -= 1;
            -real[nr]
        } else if at_dc > 1 {
            at_dc -= 1;
            1.0
        } else {
            2.0 * rate
        };
        q[nq] = Quad { w0: fmax(u, 1.0), ze: -1.0 };
        nq += 1;
        at_dc -= 1;
    }
    while nr >= 2 {
        nr -= 1;
        let u = real[nr];
        nr -= 1;
        let v = real[nr];
        let w0 = math::sqrt((u * v).abs());
        q[nq] = Quad { w0, ze: -(u + v) / (2.0 * w0) };
        nq += 1;
    }
    if nr == 1 {
        let (u, v) = (real[0], -2.0 * rate);
        let w0 = math::sqrt((u * v).abs());
        q[nq] = Quad { w0, ze: -(u + v) / (2.0 * w0) };
        nq += 1;
    }
    nq
}

pub fn quad_db(w0: f64, ze: f64, w: f64) -> f64 {
    let d = w0 * w0 - w * w;
    let e = 2.0 * ze * w0 * w;
    10.0 * math::log10(d * d + e * e + 1e-300)
}

/// s (s + c): a zero at DC and one at -c.
pub fn dc_db(c: f64, w: f64) -> f64 {
    10.0 * math::log10(w * w * (w * w + c * c) + 1e-300)
}

/// The bilinear transform of the quadratics at rate: one biquad per zero/pole pair, the gain (dB) on the first.
pub fn to_sections(p: &[f64], nq: usize, rate: f64, out: &mut [Section], dc: &[bool]) {
    let k = 2.0 * rate;
    for i in 0..nq {
        // zeros s^2 + c1 s + c0: c1 = 2 zeta w0, c0 = w0^2, or for a zero at DC c1 = w0, c0 = 0
        let (wz, zz) = (math::exp(p[1 + 2 * i]), p[2 + 2 * i]);
        let c1 = if dc[i] { wz } else { 2.0 * zz * wz };
        let c0 = if dc[i] { 0.0 } else { wz * wz };
        let (wp, zp) = (math::exp(p[1 + 2 * (nq + i)]), p[2 + 2 * (nq + i)]);
        let d0 = k * k + 2.0 * zp * wp * k + wp * wp;
        out[i].b[0] = (k * k + c1 * k + c0) / d0;
        out[i].b[1] = (2.0 * c0 - 2.0 * k * k) / d0;
        out[i].b[2] = (k * k - c1 * k + c0) / d0;
        out[i].a[0] = 1.0;
        out[i].a[1] = (2.0 * wp * wp - 2.0 * k * k) / d0;
        out[i].a[2] = (k * k - 2.0 * zp * wp * k + wp * wp) / d0;
    }
    let g = math::powf(10.0, p[0] / 20.0);
    for b in out[0].b.iter_mut() {
        *b *= g;
    }
}

// ---- the matcher ----

const MAX_GRID: usize = 48 + 12 + 4 * 17;
const MAX_HOLD: usize = 12;
const MAX_ROWS: usize = MAX_GRID + 2 * MAX_HOLD + MAX_QUADS;
const MAX_PARAMS: usize = 1 + 4 * MAX_QUADS;
const DENSE: usize = 256;
const TOL_MAIN: f64 = 0.01;
const TOL_DEEP: f64 = 0.1;
const TOL_HOLD: f64 = 6.0;
const ULTRA: usize = 64; // the check above 20 kHz
/// The sections one match may hold (an EQ's slots).
pub const MAX_SECTIONS: usize = 5;
const GH: usize = MAX_GRID + MAX_HOLD;

/// The previous fit of each section, as a start for the next (parameter changes are mostly small steps).
#[derive(Clone, Copy)]
struct Previous {
    p: [f64; MAX_PARAMS],
    dc: [bool; MAX_QUADS],
    nq: usize,
    tier: i32,
    rate: f64,
    design: Section,
}

impl Previous {
    const NEW: Previous = Previous { p: [0.0; MAX_PARAMS], dc: [false; MAX_QUADS], nq: 0, tier: 2, rate: 0.0, design: SECTION_ONE };
}

/// Fits 44.1 kHz sections at another rate. About 58 KB of scratch: keep it off a small stack.
pub struct Matcher {
    /// Last fit's score (the worst error over tolerance, <= 1 met) per section, for the tests.
    pub last_worst_score: f64,
    all: [Section; MAX_SECTIONS],
    n_all: usize,
    peak: f64,
    f: [f64; GH],
    t: [f64; GH],
    w: [f64; GH],
    ww: [f64; GH], // the C++ W: prewarped analog frequencies
    ng: usize,
    nh: usize,
    cap: f64,
    cap_loose: f64,
    w20: f64,
    zmin: f64,
    fd: [f64; DENSE],
    td: [f64; DENSE],
    told: [f64; DENSE],
    zd44: [C; DENSE],
    zd_r: [C; DENSE],
    zg44: [C; MAX_GRID],
    zg_r: [C; MAX_GRID],
    zu_r: [C; ULTRA],
    sec_top: f64,
    nu: usize,
    a: [[f64; 13]; GH],               // least-squares scratch
    j: [[f64; MAX_PARAMS]; MAX_ROWS], // Jacobian scratch
    dcq: [bool; MAX_QUADS],           // the zero quadratics of the current fit that are s (s + c)
    prev: [Previous; MAX_SECTIONS],
}

impl Default for Matcher {
    fn default() -> Self {
        Matcher::new()
    }
}

impl Matcher {
    pub const fn new() -> Matcher {
        Matcher {
            last_worst_score: 0.0,
            all: [SECTION_ONE; MAX_SECTIONS],
            n_all: 0,
            peak: 0.0,
            f: [0.0; GH],
            t: [0.0; GH],
            w: [0.0; GH],
            ww: [0.0; GH],
            ng: 0,
            nh: 0,
            cap: 0.0,
            cap_loose: 0.0,
            w20: 0.0,
            zmin: 0.0,
            fd: [0.0; DENSE],
            td: [0.0; DENSE],
            told: [0.0; DENSE],
            zd44: [C0; DENSE],
            zd_r: [C0; DENSE],
            zg44: [C0; MAX_GRID],
            zg_r: [C0; MAX_GRID],
            zu_r: [C0; ULTRA],
            sec_top: 0.0,
            nu: 0,
            a: [[0.0; 13]; GH],
            j: [[0.0; MAX_PARAMS]; MAX_ROWS],
            dcq: [false; MAX_QUADS],
            prev: [Previous::NEW; MAX_SECTIONS],
        }
    }

    /// Fits every 44.1 kHz section of an EQ (all of `secs`, at most [`MAX_SECTIONS`]) at `rate`. `out` receives up to
    /// 3 sections per input section; returns their count. `slots` (optional) names each input section's place in the
    /// EQ, which keys the previous fit used as the next start (default: its index); `counts` (optional) receives the
    /// number of output sections of each input section.
    pub fn match_sections(&mut self, secs: &[Section], rate: f64, out: &mut [Section], slots: Option<&[usize]>, mut counts: Option<&mut [usize]>) -> usize {
        let n = secs.len();
        self.all[..n].copy_from_slice(secs);
        self.n_all = n;
        self.last_worst_score = 0.0;
        // the dense check grid, and the whole EQ's peak on it for the 20 dB rule
        let top = fmin(20000.0, 0.45 * rate);
        self.peak = -1e300;
        let mut tot = [0.0; DENSE];
        for k in 0..DENSE {
            self.fd[k] = 20.0 * math::powf(top / 20.0, k as f64 / (DENSE as f64 - 1.0));
            self.zd44[k] = C::polar(1.0, -2.0 * PI * self.fd[k] / DESIGN_RATE);
            self.zd_r[k] = C::polar(1.0, -2.0 * PI * self.fd[k] / rate);
            tot[k] = response_db_z(secs, self.zd44[k]);
            self.peak = fmax(self.peak, tot[k]);
        }
        for k in 0..DENSE {
            self.told[k] = if tot[k] > self.peak - 20.0 { TOL_MAIN } else { TOL_DEEP };
        }
        let mut count = 0;
        let mut used = [false; MAX_SECTIONS];
        for i in 0..n {
            let slot = slots.map_or(i, |s| s[i]);
            let c = self.fit_section(&secs[i], slot, rate, &mut out[count..]);
            if slot < MAX_SECTIONS {
                used[slot] = true;
            }
            if let Some(counts) = counts.as_deref_mut() {
                counts[i] = c;
            }
            count += c;
        }
        for i in 0..MAX_SECTIONS {
            if !used[i] {
                self.prev[i].nq = 0;
            }
        }
        count
    }

    fn is_main(&self, z44: C) -> bool {
        response_db_z(&self.all[..self.n_all], z44) > self.peak - 20.0
    }

    /// Complex roots of a section's numerator or denominator (in z).
    fn section_roots(p: &[f64; 3], r: &mut [C]) -> usize {
        let mut n = 2;
        while n > 0 && p[n] == 0.0 {
            // trailing zeros: roots at z = 0 dropped
            n -= 1;
        }
        roots(p, n, r)
    }

    fn fit_section(&mut self, s: &Section, index: usize, rate: f64, out: &mut [Section]) -> usize {
        self.build_grid(s, rate);
        // unchanged: the previous result, if it still meets the (whole EQ's) tolerance
        if index < MAX_SECTIONS && self.prev[index].nq > 0 && self.prev[index].rate == rate && self.prev[index].design == *s {
            let pv = self.prev[index];
            let mut trial = [SECTION_ONE; MAX_QUADS];
            to_sections(&pv.p, pv.nq, rate, &mut trial, &pv.dc);
            let (sc, tier) = self.score(&trial[..pv.nq]);
            if sc <= 1.0 && tier <= pv.tier {
                self.last_worst_score = fmax(self.last_worst_score, sc);
                out[..pv.nq].copy_from_slice(&trial[..pv.nq]);
                return pv.nq;
            }
        }
        // Candidates rank by: meeting the in-band tolerance, then their tier above 20 kHz, then the in-band score.
        let mut best_score = 1e300;
        let mut p = [0.0; MAX_PARAMS];
        let mut best_p = [0.0; MAX_PARAMS];
        let mut best_dc = [false; MAX_QUADS];
        let (mut best_nq, mut best_tier, mut extra) = (0usize, 3i32, 0);
        let mut consider = |m: &Matcher, p: &[f64; MAX_PARAMS], nq: usize| {
            let mut trial = [SECTION_ONE; MAX_QUADS];
            to_sections(p, nq, rate, &mut trial, &m.dcq);
            let (sc, tier) = m.score(&trial[..nq]);
            let (meets, best_meets) = (sc <= 1.0, best_score <= 1.0);
            if (meets && !best_meets)
                || (meets == best_meets && if meets { tier < best_tier || (tier == best_tier && sc < best_score) } else { sc < best_score })
            {
                best_score = sc;
                best_tier = tier;
                best_nq = nq;
                best_p[..1 + 4 * nq].copy_from_slice(&p[..1 + 4 * nq]);
                best_dc = m.dcq;
            }
            // done when the tolerance and the tight bound above 20 kHz are met, or two more starts after the
            // tolerance alone was
            best_score <= 1.0
                && (best_tier == 0 || {
                    extra += 1;
                    extra > 2
                })
        };
        let mut done = false;
        let near = |a: &Section, b: &Section| {
            let mut d: f64 = 0.0;
            for i in 0..3 {
                for v in [(a.b[i] - b.b[i]).abs() / fmax(1.0, a.b[i].abs()), (a.a[i] - b.a[i]).abs()] {
                    d = fmax(d, v);
                }
            }
            d < 0.02
        };
        if index < MAX_SECTIONS && self.prev[index].nq > 0 && self.prev[index].rate == rate && near(&self.prev[index].design, s) {
            let nq = self.prev[index].nq;
            p[..1 + 4 * nq].copy_from_slice(&self.prev[index].p[..1 + 4 * nq]);
            self.dcq = self.prev[index].dc;
            for i in nq..2 * nq {
                p[2 + 2 * i] = fmax(p[2 + 2 * i], self.zmin);
            }
            self.lm(&mut p, nq, 10);
            done = consider(self, &p, nq);
        }
        let mut zq = [Quad::default(); START_QUADS];
        let mut pq = [Quad::default(); START_QUADS];
        let mut start = 0;
        while start < 5 && !done {
            let (mut nz, mut np) = (0usize, 0usize);
            match start {
                0 => Self::warped_start(s, rate, &mut zq, &mut nz, &mut pq, &mut np),
                1 => self.sk_start(2, rate, &mut zq, &mut nz, &mut pq, &mut np),
                2 => {
                    Self::warped_start(s, rate, &mut zq, &mut nz, &mut pq, &mut np);
                    if nz < MAX_QUADS && np < MAX_QUADS {
                        let wn = 2.0 * rate * math::tan(PI * fmin(22050.0, 0.45 * rate) / rate);
                        zq[nz] = Quad { w0: wn, ze: 1.0 };
                        nz += 1;
                        pq[np] = Quad { w0: wn, ze: 0.3 };
                        np += 1;
                    }
                }
                3 => self.sk_start(4, rate, &mut zq, &mut nz, &mut pq, &mut np),
                _ => self.sk_start(6, rate, &mut zq, &mut nz, &mut pq, &mut np),
            }
            start += 1;
            if nz == 0 && np == 0 {
                continue;
            }
            let nq = self.init_params(&mut zq, nz, &mut pq, np, rate, &mut p);
            if consider(self, &p, nq) {
                // the start alone may already do
                break;
            }
            self.lm(&mut p, nq, 100);
            done = consider(self, &p, nq);
        }
        self.last_worst_score = fmax(self.last_worst_score, best_score);
        if index < MAX_SECTIONS {
            let pv = &mut self.prev[index];
            pv.nq = best_nq;
            pv.rate = rate;
            pv.design = *s;
            pv.p[..1 + 4 * best_nq].copy_from_slice(&best_p[..1 + 4 * best_nq]);
            pv.dc = best_dc;
            pv.tier = best_tier;
        }
        to_sections(&best_p, best_nq, rate, out, &best_dc);
        best_nq
    }

    fn build_grid(&mut self, s: &Section, rate: f64) {
        let top = fmin(20000.0, 0.45 * rate);
        self.ng = 0;
        for k in 0..48 {
            self.f[self.ng] = 20.0 * math::powf(top / 20.0, k as f64 / 47.0);
            self.ng += 1;
        }
        for k in 0..12 {
            self.f[self.ng] = top * (0.7 + 0.3 * k as f64 / 12.0);
            self.ng += 1;
        }
        let mut r = [C0; 2];
        for p in [&s.b, &s.a] {
            let n = Self::section_roots(p, &mut r);
            for x in &r[..n] {
                if x.im > 1e-9 {
                    let th = x.arg();
                    let f0 = th * DESIGN_RATE / (2.0 * PI);
                    let bw = (-math::ln(x.abs()) / th).clamp(1e-3, 2.0);
                    for u in 0..17 {
                        let v = f0 * math::exp((-4.0 + 0.5 * u as f64) * bw);
                        if (20.0..=top).contains(&v) && self.ng < MAX_GRID {
                            self.f[self.ng] = v;
                            self.ng += 1;
                        }
                    }
                }
            }
        }
        self.sec_top = -1e300;
        let one = core::slice::from_ref(s);
        for k in 0..self.ng {
            self.zg44[k] = C::polar(1.0, -2.0 * PI * self.f[k] / DESIGN_RATE);
            self.zg_r[k] = C::polar(1.0, -2.0 * PI * self.f[k] / rate);
            self.t[k] = response_db_z(one, self.zg44[k]);
            self.sec_top = fmax(self.sec_top, self.t[k]);
            self.w[k] = 1.0 / if self.is_main(self.zg44[k]) { TOL_MAIN } else { TOL_DEEP };
        }
        self.nh = 0;
        let mut hold_top = -1e300;
        let ng = self.ng;
        if 0.5 * rate > top * 1.0001 {
            for k in 1..=MAX_HOLD {
                let hz = top * math::powf(0.5 * rate / top, k as f64 / MAX_HOLD as f64);
                let at = ng + self.nh;
                self.f[at] = hz;
                self.t[at] = fmax(response_db(one, fmin(hz, 0.5 * DESIGN_RATE), DESIGN_RATE), self.sec_top - 60.0);
                self.w[at] = 1.0 / TOL_HOLD;
                hold_top = fmax(hold_top, self.t[at]);
                self.nh += 1;
            }
        }
        // above 20 kHz at most 1 dB over the 44.1 kHz design between 20 and 22.05 kHz (so that sections whose
        // continuations cancel in the product stay cancelled)
        self.cap = (if self.nh > 0 { hold_top } else { self.sec_top }) + 1.0;
        self.cap_loose = fmax(self.sec_top, hold_top) + 1.0;
        for k in 0..ng + self.nh {
            self.ww[k] = 2.0 * rate * math::tan(PI * fmin(self.f[k], 0.4999 * rate) / rate);
        }
        self.w20 = 2.0 * rate * math::tan(PI * top / rate);
        // no pole sharper than half the section's sharpest (at most 0.03)
        self.zmin = 0.03;
        let n = Self::section_roots(&s.a, &mut r);
        for x in &r[..n] {
            if x.im > 1e-9 && x.abs() > 1e-9 {
                let lr = math::ln(x.abs());
                self.zmin = fmin(self.zmin, 0.5 * -lr / math::hypot(lr, x.arg()));
            }
        }
        for k in 0..DENSE {
            self.td[k] = response_db_z(one, self.zd44[k]);
        }
        self.nu = 0;
        if 0.5 * rate > top * 1.0001 {
            for k in 1..=ULTRA {
                let hz = top * math::powf(0.4999 * rate / top, k as f64 / ULTRA as f64);
                self.zu_r[self.nu] = C::polar(1.0, -2.0 * PI * hz / rate);
                self.nu += 1;
            }
        }
    }

    /// The worst in-band error over its tolerance (<= 1 meets it), and the tier: 0 when above 20 kHz the response
    /// stays within 1 dB of the design's 20-22.05 kHz level (cap), 1 within 1 dB of the section's peak (cap_loose), 2
    /// otherwise.
    fn score(&self, secs: &[Section]) -> (f64, i32) {
        for s in secs {
            for j in 0..3 {
                if !s.b[j].is_finite() || !s.a[j].is_finite() {
                    return (f64::INFINITY, 2);
                }
            }
        }
        let mut sc: f64 = 0.0;
        for k in 0..self.ng {
            sc = fmax(sc, (response_db_z(secs, self.zg_r[k]) - self.t[k]).abs() * self.w[k]);
        }
        for k in 0..DENSE {
            sc = fmax(sc, (response_db_z(secs, self.zd_r[k]) - self.td[k]).abs() / self.told[k]);
        }
        let mut over = f64::NEG_INFINITY;
        for k in 0..self.nu {
            over = fmax(over, response_db_z(secs, self.zu_r[k]));
        }
        let tier = if !(over > self.cap) {
            0
        } else if !(over > self.cap_loose) {
            1
        } else {
            2
        };
        (sc, tier)
    }

    /// The section's analog roots at 44.1 kHz, each moved to keep its frequency in Hz.
    fn warped_start(s: &Section, rate: f64, zq: &mut [Quad], nz: &mut usize, pq: &mut [Quad], np: &mut usize) {
        let warp_mag = |m: f64| 2.0 * rate * math::tan(math::atan(m / (2.0 * DESIGN_RATE)) * DESIGN_RATE / rate);
        let conv = |p: &[f64; 3], q: &mut [Quad]| -> usize {
            let mut r = [C0; 2];
            let mut sr = [C0; 2];
            let n = Self::section_roots(p, &mut r);
            let mut nyq = false;
            for x in &r[..n] {
                nyq = nyq || (*x + 1.0).abs() < 1e-9;
            }
            let zero = p[2] == 0.0;
            if nyq && (n == 1 || zero) {
                // a root at Nyquist (first-order low-pass): a notch at 22.05 kHz
                let mut rest = [C0; 2];
                let mut nr = 0;
                for x in &r[..n] {
                    if !((*x + 1.0).abs() < 1e-9) && x.abs() > 1e-12 {
                        rest[nr] = 2.0 * DESIGN_RATE * (*x - 1.0) / (*x + 1.0);
                        nr += 1;
                    }
                }
                for x in &mut rest[..nr] {
                    *x = *x / x.abs() * warp_mag(x.abs());
                }
                let mut nq = roots_to_quads(&rest, nr, rate, q);
                q[nq] = Quad { w0: warp_mag(1e15), ze: 0.0 };
                nq += 1;
                return nq;
            }
            let mut m = 0;
            for x in &r[..n] {
                if (*x + 1.0).abs() < 1e-9 {
                    sr[m] = C::real(-warp_mag(1e15));
                    m += 1;
                    continue;
                }
                let sa = 2.0 * DESIGN_RATE * (*x - 1.0) / (*x + 1.0);
                let mag = sa.abs();
                sr[m] = if mag > 0.0 { sa / mag * warp_mag(mag) } else { C::real(0.0) };
                m += 1;
            }
            roots_to_quads(&sr, m, rate, q)
        };
        *nz = conv(&s.b, zq);
        *np = conv(&s.a, pq);
    }

    /// Sanathanan-Koerner fit of |H|^2 = N(x) / D(x), degree m, then spectral factorisation.
    fn sk_start(&mut self, m: usize, rate: f64, zq: &mut [Quad], nz: &mut usize, pq: &mut [Quad], np: &mut usize) {
        let rows = self.ng + self.nh;
        let cols = 2 * m + 1;
        let (mut x, mut tt, mut dp) = ([0.0; GH], [0.0; GH], [0.0; GH]);
        for k in 0..rows {
            let sn = math::sin(PI * fmin(self.f[k], 0.5 * rate) / rate);
            x[k] = sn * sn;
            tt[k] = math::powf(10.0, self.t[k] / 10.0);
            dp[k] = 1.0;
        }
        let (mut n, mut d) = ([0.0; 7], [0.0; 7]);
        for _ in 0..6 {
            // rows: s (sum n_j x^j - T sum_{j>=1} d_j x^j) = s T, s = w / (T Dp)
            let mut b = [0.0; GH];
            for k in 0..rows {
                let s = self.w[k] / (tt[k] * dp[k]);
                let mut xp = 1.0;
                for j in 0..=m {
                    self.a[k][j] = s * xp;
                    if j >= 1 {
                        self.a[k][m + j] = -s * tt[k] * xp;
                    }
                    xp *= x[k];
                }
                b[k] = s * tt[k];
            }
            let mut sol = [0.0; 13];
            if !least_squares(&mut self.a, &mut b, rows, cols, &mut sol) {
                break;
            }
            n[..=m].copy_from_slice(&sol[..=m]);
            d[0] = 1.0;
            for j in 1..=m {
                d[j] = sol[m + j];
            }
            for k in 0..rows {
                let (mut v, mut xp) = (0.0, 1.0);
                for j in 0..=m {
                    v += d[j] * xp;
                    xp *= x[k];
                }
                dp[k] = f64::abs(v);
            }
        }
        *nz = factor(&n, m, rate, zq);
        *np = factor(&d, m, rate, pq);
    }

    /// Residuals and, with `jac`, their Jacobian (into self.j) for the parameters p (nq zero and nq pole quadratics).
    fn residuals(&mut self, p: &[f64; MAX_PARAMS], nq: usize, r: &mut [f64; MAX_ROWS], jac: bool) -> usize {
        const C10: f64 = 10.0 / core::f64::consts::LN_10;
        let np = 1 + 4 * nq;
        let mut row = 0;
        let mut w0s = [0.0; 2 * MAX_QUADS];
        for i in 0..2 * nq {
            w0s[i] = math::exp(p[1 + 2 * i]);
        }
        for k in 0..self.ng + self.nh {
            let mut m = p[0];
            let mut g = [0.0; MAX_PARAMS];
            if jac {
                g[0] = 1.0;
            }
            for i in 0..2 * nq {
                let wk = self.ww[k];
                if i < nq && self.dcq[i] {
                    let c = w0s[i];
                    let q = wk * wk * (wk * wk + c * c) + 1e-300;
                    m += C10 * math::ln(q);
                    if jac {
                        g[1 + 2 * i] = C10 * 2.0 * c * c / (wk * wk + c * c);
                        g[2 + 2 * i] = 0.0;
                    }
                    continue;
                }
                let (w0, ze) = (w0s[i], p[2 + 2 * i]);
                let d = w0 * w0 - wk * wk;
                let e = 2.0 * ze * w0 * wk;
                let q = d * d + e * e + 1e-300;
                let sg = if i < nq { 1.0 } else { -1.0 };
                m += sg * C10 * math::ln(q);
                if jac {
                    g[1 + 2 * i] = sg * C10 * (4.0 * w0 * w0 * d + 8.0 * ze * ze * w0 * w0 * wk * wk) / q;
                    g[2 + 2 * i] = sg * C10 * (8.0 * ze * w0 * w0 * wk * wk) / q;
                }
            }
            r[row] = (m - self.t[k]) * self.w[k];
            if jac {
                for j in 0..np {
                    self.j[row][j] = g[j] * self.w[k];
                }
            }
            row += 1;
            if k >= self.ng {
                // above 20 kHz: at most 1 dB over the hold
                let over = m > self.cap_loose;
                r[row] = if over { (m - self.cap_loose) * 10.0 } else { 0.0 };
                if jac {
                    for j in 0..np {
                        self.j[row][j] = if over { g[j] * 10.0 } else { 0.0 };
                    }
                }
                row += 1;
            }
        }
        for i in nq..2 * nq {
            // poles above 20 kHz stay damped
            let act = math::exp(p[1 + 2 * i]) > self.w20 && p[2 + 2 * i] < 0.05;
            r[row] = if act { (0.05 - p[2 + 2 * i]) * 100.0 } else { 0.0 };
            if jac {
                for j in 0..np {
                    self.j[row][j] = 0.0;
                }
                if act {
                    self.j[row][2 + 2 * i] = -100.0;
                }
            }
            row += 1;
        }
        row
    }

    fn init_params(&mut self, zq: &mut [Quad], mut nz: usize, pq: &mut [Quad], mut np: usize, rate: f64, p: &mut [f64; MAX_PARAMS]) -> usize {
        while nz < np && nz < MAX_QUADS {
            zq[nz] = Quad { w0: 4.0 * rate, ze: 1.0 };
            nz += 1;
        }
        while np < nz && np < MAX_QUADS {
            pq[np] = Quad { w0: 4.0 * rate, ze: 1.0 };
            np += 1;
        }
        let nq = nz.min(np).min(MAX_QUADS);
        for i in 0..2 * nq {
            let q = if i < nq { zq[i] } else { pq[i - nq] };
            if i < nq {
                self.dcq[i] = q.ze < 0.0;
            }
            p[1 + 2 * i] = math::ln(fmax(q.w0, 1e-9));
            p[2 + 2 * i] = if i < nq && self.dcq[i] { 0.0 } else { fmax(q.ze, if i < nq { 0.0 } else { self.zmin }) };
        }
        // gain: the median offset
        let rows = self.ng + self.nh;
        let mut off = [0.0; GH];
        for k in 0..rows {
            let mut m = 0.0;
            for i in 0..2 * nq {
                m += (if i < nq { 1.0 } else { -1.0 })
                    * if i < nq && self.dcq[i] {
                        dc_db(math::exp(p[1 + 2 * i]), self.ww[k])
                    } else {
                        quad_db(math::exp(p[1 + 2 * i]), p[2 + 2 * i], self.ww[k])
                    };
            }
            off[k] = self.t[k] - m;
        }
        // std::nth_element's element: the (rows / 2)-th smallest, whatever the algorithm
        sort(&mut off[..rows]);
        p[0] = off[rows / 2];
        nq
    }

    /// Levenberg-Marquardt from p, at most max_iter iterations.
    fn lm(&mut self, p: &mut [f64; MAX_PARAMS], nq: usize, max_iter: usize) {
        let npar = 1 + 4 * nq;
        let mut lo = [0.0; MAX_PARAMS];
        lo[0] = -1e300;
        for i in 0..2 * nq {
            lo[1 + 2 * i] = -1e300;
            lo[2 + 2 * i] = if i < nq { 0.0 } else { self.zmin };
        }
        let (mut r, mut rt) = ([0.0; MAX_ROWS], [0.0; MAX_ROWS]);
        let mut q = [0.0; MAX_PARAMS];
        let mut rows = self.residuals(p, nq, &mut r, true);
        let mut e = 0.0;
        for k in 0..rows {
            e += r[k] * r[k];
        }
        let mut lambda: f64 = 1e-3;
        let mut it = 0;
        while it < max_iter && e > 1e-6 {
            it += 1;
            let e0 = e;
            let mut h = [[0.0; MAX_PARAMS]; MAX_PARAMS];
            let mut g = [0.0; MAX_PARAMS];
            for i in 0..npar {
                g[i] = 0.0;
                for k in 0..rows {
                    g[i] += self.j[k][i] * r[k];
                }
                for jj in 0..=i {
                    let mut s = 0.0;
                    for k in 0..rows {
                        s += self.j[k][i] * self.j[k][jj];
                    }
                    h[i][jj] = s;
                    h[jj][i] = s;
                }
            }
            let mut improved = false;
            let mut tries = 0;
            while tries < 8 && !improved {
                tries += 1;
                let mut mm = [[0.0; MAX_PARAMS + 1]; MAX_PARAMS];
                for i in 0..npar {
                    for jj in 0..npar {
                        mm[i][jj] = h[i][jj] + if i == jj { lambda * (h[i][i] + 1e-12) } else { 0.0 };
                    }
                    mm[i][npar] = -g[i];
                }
                let mut step = [0.0; MAX_PARAMS];
                if !solve(&mut mm, npar, &mut step) {
                    lambda *= 10.0;
                    continue;
                }
                for i in 0..npar {
                    q[i] = fmax(p[i] + step[i], lo[i]);
                }
                self.residuals(&q, nq, &mut rt, false);
                let mut eq = 0.0;
                for k in 0..rows {
                    eq += rt[k] * rt[k];
                }
                if eq < e && f64::is_finite(eq) {
                    p[..npar].copy_from_slice(&q[..npar]);
                    e = eq;
                    lambda = fmax(lambda / 3.0, 1e-9);
                    improved = true;
                } else {
                    lambda *= 10.0;
                }
            }
            if !improved {
                break;
            }
            let before = e0;
            rows = self.residuals(p, nq, &mut r, true);
            // converged: in-band errors within a third of their tolerance and no constraint active, or less than 0.1%
            // progress
            let (mut worst_band, mut worst_rest): (f64, f64) = (0.0, 0.0);
            let mut row = 0;
            for k in 0..self.ng + self.nh {
                if k < self.ng {
                    worst_band = fmax(worst_band, r[row].abs());
                } else {
                    worst_rest = fmax(worst_rest, 0.0);
                }
                row += if k < self.ng { 1 } else { 2 };
                if k >= self.ng {
                    worst_rest = fmax(worst_rest, r[row - 1].abs());
                }
            }
            for i in 0..nq {
                worst_rest = fmax(worst_rest, r[rows - nq + i].abs());
            }
            if (worst_band < 0.7 && worst_rest == 0.0) || e > 0.999 * before {
                break;
            }
        }
    }
}

/// Roots in x of a polynomial (increasing powers) moved off (0, 1) where they change the sign (adjacent pairs to a
/// double root at their midpoint, a lone one to 1), then each mapped to its left-half-plane analog root at rate.
fn factor(c: &[f64; 7], m: usize, rate: f64, q: &mut [Quad]) -> usize {
    let mut desc = [0.0; 7];
    for j in 0..=m {
        desc[j] = c[m - j];
    }
    let mut r = [C0; 6];
    let n = roots(&desc, m, &mut r);
    let mut kept = [C0; 6];
    let mut inside = [0.0; 6];
    let (mut nk, mut ni) = (0, 0);
    for x in &r[..n] {
        if x.im == 0.0 && x.re > 0.0 && x.re < 1.0 {
            inside[ni] = x.re;
            ni += 1;
        } else {
            kept[nk] = *x;
            nk += 1;
        }
    }
    sort(&mut inside[..ni]);
    let mut i = 0;
    while i + 1 < ni {
        kept[nk] = C::real(0.5 * (inside[i] + inside[i + 1]));
        kept[nk + 1] = C::real(0.5 * (inside[i] + inside[i + 1]));
        nk += 2;
        i += 2;
    }
    if i < ni {
        kept[nk] = C::real(1.0);
        nk += 1;
    }
    let mut s = [C0; 6];
    let mut flip = false;
    for j in 0..nk {
        let cc = 1.0 - 2.0 * kept[j];
        let dsc = (cc * cc - 1.0).sqrt();
        let (z1, z2) = (cc + dsc, cc - dsc);
        let z = if (z1.abs() - z2.abs()).abs() < 1e-12 {
            let z = if flip { z2 } else { z1 };
            flip = !flip;
            z
        } else if z1.abs() < z2.abs() {
            z1
        } else {
            z2
        };
        // at infinity: left out
        s[j] = if (z + 1.0).abs() > 1e-12 { 2.0 * rate * (z - 1.0) / (z + 1.0) } else { C::real(f64::INFINITY) };
    }
    roots_to_quads(&s, nk, rate, q).min(MAX_QUADS)
}

/// Householder QR least squares with column scaling; false if rank-deficient.
fn least_squares(a: &mut [[f64; 13]; GH], b: &mut [f64; GH], rows: usize, cols: usize, sol: &mut [f64; 13]) -> bool {
    let mut scale = [0.0; 13];
    for j in 0..cols {
        let mut s = 0.0;
        for k in 0..rows {
            s += a[k][j] * a[k][j];
        }
        scale[j] = if s > 0.0 { 1.0 / math::sqrt(s) } else { 1.0 };
        for k in 0..rows {
            a[k][j] *= scale[j];
        }
    }
    for j in 0..cols {
        let mut norm = 0.0;
        for k in j..rows {
            norm += a[k][j] * a[k][j];
        }
        norm = math::sqrt(norm);
        if norm < 1e-300 {
            return false;
        }
        let alpha = if a[j][j] > 0.0 { -norm } else { norm };
        let v0 = a[j][j] - alpha;
        // v = (v0, A[j+1..][j]); H = I - 2 v v^T / (v^T v)
        let mut vtv = v0 * v0;
        for k in j + 1..rows {
            vtv += a[k][j] * a[k][j];
        }
        if vtv < 1e-300 {
            continue;
        }
        for c in j + 1..cols {
            let mut dot = v0 * a[j][c];
            for k in j + 1..rows {
                dot += a[k][j] * a[k][c];
            }
            let fct = 2.0 * dot / vtv;
            a[j][c] -= fct * v0;
            for k in j + 1..rows {
                a[k][c] -= fct * a[k][j];
            }
        }
        let mut dot = v0 * b[j];
        for k in j + 1..rows {
            dot += a[k][j] * b[k];
        }
        let fct = 2.0 * dot / vtv;
        b[j] -= fct * v0;
        for k in j + 1..rows {
            b[k] -= fct * a[k][j];
        }
        a[j][j] = alpha;
    }
    for j in (0..cols).rev() {
        let mut v = b[j];
        for c in j + 1..cols {
            v -= a[j][c] * sol[c];
        }
        if a[j][j].abs() < 1e-300 {
            return false;
        }
        sol[j] = v / a[j][j];
    }
    for j in 0..cols {
        sol[j] *= scale[j];
    }
    true
}

/// Gaussian elimination with partial pivoting on an n x (n + 1) system.
fn solve(m: &mut [[f64; MAX_PARAMS + 1]; MAX_PARAMS], n: usize, x: &mut [f64; MAX_PARAMS]) -> bool {
    for i in 0..n {
        let mut piv = i;
        for k in i + 1..n {
            if m[k][i].abs() > m[piv][i].abs() {
                piv = k;
            }
        }
        if m[piv][i].abs() < 1e-300 {
            return false;
        }
        if piv != i {
            m.swap(i, piv);
        }
        for k in i + 1..n {
            let fct = m[k][i] / m[i][i];
            for j in i..=n {
                m[k][j] -= fct * m[i][j];
            }
        }
    }
    for i in (0..n).rev() {
        let mut v = m[i][n];
        for j in i + 1..n {
            v -= m[i][j] * x[j];
        }
        x[i] = v / m[i][i];
    }
    true
}

// ---- the five-band network as biquads ----

/// Polynomials in z^-1: c = a b, returns the degree.
fn mul(a: &[f64], na: usize, b: &[f64], nb: usize, c: &mut [f64]) -> usize {
    for x in c.iter_mut().take(na + nb + 1) {
        *x = 0.0;
    }
    for i in 0..=na {
        for j in 0..=nb {
            c[i + j] += a[i] * b[j];
        }
    }
    na + nb
}

/// bp: the three band-passes at 44.1 kHz; weight: G - 1 for a boost, 1/G - 1 for a cut, role +1, -1 or 0. Writes up to
/// three sections (their product is the network) and returns the count.
pub fn network_sections(bp: &[Section; 3], weight: &[f64; 3], role: &[i32; 3], out: &mut [Section]) -> usize {
    // polynomials in z^-1, up to degree 6
    let part = |side: i32, num: &mut [f64; 7], den: &mut [f64; 7]| -> (usize, usize) {
        num[0] = 1.0;
        den[0] = 1.0;
        let mut dd = 0;
        for i in 0..3 {
            if role[i] == side {
                let mut tmp = [0.0; 7];
                dd = mul(den, dd, &bp[i].a, 2, &mut tmp);
                den[..=dd].copy_from_slice(&tmp[..=dd]);
            }
        }
        num[..=dd].copy_from_slice(&den[..=dd]);
        for i in 0..3 {
            if role[i] == side {
                let mut term = [weight[i] * bp[i].b[0], weight[i] * bp[i].b[1], weight[i] * bp[i].b[2], 0.0, 0.0, 0.0, 0.0];
                let mut dt = 2;
                for j in 0..3 {
                    if j != i && role[j] == side {
                        let mut tmp = [0.0; 7];
                        dt = mul(&term, dt, &bp[j].a, 2, &mut tmp);
                        term[..=dt].copy_from_slice(&tmp[..=dt]);
                    }
                }
                for k in 0..=dt {
                    num[k] += term[k];
                }
            }
        }
        (dd, dd)
    };
    let (mut pb, mut db, mut pc, mut dc) = ([0.0; 7], [0.0; 7], [0.0; 7], [0.0; 7]);
    let (mut num, mut den) = ([0.0; 13], [0.0; 13]);
    let (n_pb, n_db) = part(1, &mut pb, &mut db);
    let (n_pc, n_dc) = part(-1, &mut pc, &mut dc);
    let nn = mul(&pb, n_pb, &dc, n_dc, &mut num);
    let nd = mul(&db, n_db, &pc, n_pc, &mut den);
    if nd == 0 {
        out[0] = Section::default();
        out[0].b[0] = num[0];
        return 1;
    }
    let (mut zr, mut pr) = ([C0; 6], [C0; 6]);
    let nzr = roots(&num, nn, &mut zr);
    let npr = roots(&den, nd, &mut pr);
    // Sections: each takes two poles and two zeros. Conjugate pairs stay together; real roots (zeros padded with
    // roots at z = 0 up to the pole count) may go to any section. The grouping with the least root distance between
    // each section's zeros and poles wins.
    let mut st = Assign {
        pc: [C0; 3],
        zc: [C0; 3],
        prl: [0.0; 6],
        zrl: [0.0; 6],
        npc: 0,
        nprl: 0,
        nzc: 0,
        nzrl: 0,
        npq: 0,
        zq: [[C0; 2]; 3],
        pq: [[C0; 2]; 3],
        best_z: [[C0; 2]; 3],
        best_p: [[C0; 2]; 3],
        best_cost: 1e300,
        used_pc: [false; 3],
        used_pr: [false; 6],
        used_c: [false; 3],
        used_r: [false; 6],
    };
    for x in &pr[..npr] {
        if x.im > 0.0 {
            st.pc[st.npc] = *x;
            st.npc += 1;
        } else if x.im == 0.0 {
            st.prl[st.nprl] = x.re;
            st.nprl += 1;
        }
    }
    for x in &zr[..nzr] {
        if x.im > 0.0 {
            st.zc[st.nzc] = *x;
            st.nzc += 1;
        } else if x.im == 0.0 {
            st.zrl[st.nzrl] = x.re;
            st.nzrl += 1;
        }
    }
    if st.nprl % 2 == 1 {
        st.prl[st.nprl] = 0.0;
        st.nprl += 1;
    }
    st.npq = st.npc + st.nprl / 2;
    while 2 * st.nzc + st.nzrl < 2 * st.npq && st.nzrl < 6 {
        st.zrl[st.nzrl] = 0.0;
        st.nzrl += 1;
    }
    st.assign(0, 0.0);
    for k in 0..st.npq {
        let (z, p) = (st.best_z[k], st.best_p[k]);
        out[k].b[0] = 1.0;
        out[k].b[1] = -(z[0] + z[1]).re;
        out[k].b[2] = (z[0] * z[1]).re;
        out[k].a[0] = 1.0;
        out[k].a[1] = -(p[0] + p[1]).re;
        out[k].a[2] = (p[0] * p[1]).re;
    }
    let g = num[0] / den[0];
    for b in out[0].b.iter_mut() {
        *b *= g;
    }
    st.npq
}

/// network_sections' search over groupings (the C++ recursive lambda's captures).
struct Assign {
    pc: [C; 3],
    zc: [C; 3],
    prl: [f64; 6],
    zrl: [f64; 6],
    npc: usize,
    nprl: usize,
    nzc: usize,
    nzrl: usize,
    npq: usize,
    zq: [[C; 2]; 3],
    pq: [[C; 2]; 3],
    best_z: [[C; 2]; 3],
    best_p: [[C; 2]; 3],
    best_cost: f64,
    used_pc: [bool; 3],
    used_pr: [bool; 6],
    used_c: [bool; 3],
    used_r: [bool; 6],
}

impl Assign {
    fn cost(a: C, b: C, p: &[C; 2]) -> f64 {
        fmin((a - p[0]).abs() + (b - p[1]).abs(), (a - p[1]).abs() + (b - p[0]).abs())
    }
    fn assign(&mut self, k: usize, acc: f64) {
        if acc >= self.best_cost {
            return;
        }
        if k == self.npq {
            self.best_cost = acc;
            self.best_z = self.zq;
            self.best_p = self.pq;
            return;
        }
        // the next pole group, in a canonical order: the first unused conjugate pair, else the first unused real root
        // with any other
        for i in 0..self.npc {
            if !self.used_pc[i] {
                self.used_pc[i] = true;
                self.pq[k] = [self.pc[i], self.pc[i].conj()];
                self.zeros(k, acc);
                self.used_pc[i] = false;
                return;
            }
        }
        let mut first = 0;
        while first < self.nprl && self.used_pr[first] {
            first += 1;
        }
        if first >= self.nprl {
            return;
        }
        self.used_pr[first] = true;
        for j in first + 1..self.nprl {
            if !self.used_pr[j] {
                self.used_pr[j] = true;
                self.pq[k] = [C::real(self.prl[first]), C::real(self.prl[j])];
                self.zeros(k, acc);
                self.used_pr[j] = false;
            }
        }
        self.used_pr[first] = false;
    }
    fn zeros(&mut self, k: usize, acc_p: f64) {
        for i in 0..self.nzc {
            if !self.used_c[i] {
                self.used_c[i] = true;
                self.zq[k] = [self.zc[i], self.zc[i].conj()];
                let c = Self::cost(self.zq[k][0], self.zq[k][1], &self.pq[k]);
                self.assign(k + 1, acc_p + c);
                self.used_c[i] = false;
            }
        }
        for i in 0..self.nzrl {
            for j in i + 1..self.nzrl {
                if !self.used_r[i] && !self.used_r[j] {
                    self.used_r[i] = true;
                    self.used_r[j] = true;
                    self.zq[k] = [C::real(self.zrl[i]), C::real(self.zrl[j])];
                    let c = Self::cost(self.zq[k][0], self.zq[k][1], &self.pq[k]);
                    self.assign(k + 1, acc_p + c);
                    self.used_r[i] = false;
                    self.used_r[j] = false;
                }
            }
        }
    }
}
