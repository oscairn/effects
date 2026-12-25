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
//! The fit is cut into steps ([`Matcher::run`]) of a few microseconds each, so that an audio thread can spread one over
//! many blocks; the steps do the same operations in the same order as the C++ function that does it all at once.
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

/// The Aberth-Ehrlich iteration for the roots of c[0] x^n + c[1] x^(n-1) + ... + c[n] (n <= 8), which can stop between
/// two sweeps.
struct Roots {
    a: [f64; 9],
    da: [f64; 9],
    z: [C; 8],
    done: [bool; 8],
    n: usize,
    left: usize, // sweeps to go at most
}

impl Roots {
    const NEW: Roots = Roots { a: [0.0; 9], da: [0.0; 9], z: [C0; 8], done: [false; 8], n: 0, left: 0 };

    fn new(c: &[f64], n: usize) -> Roots {
        let mut r = Roots::NEW;
        let (mut c, mut n) = (c, n);
        while n > 0 && c[0] == 0.0 {
            c = &c[1..];
            n -= 1;
        }
        r.n = n;
        if n == 1 {
            r.z[0] = C::real(-c[1] / c[0]);
        }
        if n == 2 {
            let d = C::real(c[1] * c[1] - 4.0 * c[0] * c[2]).sqrt();
            // the numerically stable pair
            let q = -0.5 * (c[1] + if c[1] >= 0.0 { d } else { -d });
            r.z[0] = q / c[0];
            r.z[1] = if q.abs() > 0.0 { c[2] / q } else { C::real(0.0) };
        }
        if n <= 2 {
            return r;
        }
        for i in 0..=n {
            r.a[i] = c[i] / c[0];
        }
        for i in 0..n {
            r.da[i] = r.a[i] * (n - i) as f64;
        }
        // initial guesses on a circle of the roots' geometric mean radius
        let r0 = math::powf(fmax(r.a[n].abs(), 1e-300), 1.0 / n as f64);
        for i in 0..n {
            r.z[i] = C::polar(r0 * (1.0 + 0.1 * i as f64 / n as f64), 2.0 * PI * (i as f64 + 0.25) / n as f64 + 0.4);
        }
        r.left = 200;
        r
    }

    /// At most `sweeps` more sweeps; false when the roots are found.
    fn run(&mut self, sweeps: usize) -> bool {
        if self.left == 0 {
            return false;
        }
        let (n, a, da, out, done) = (self.n, &self.a, &self.da, &mut self.z, &mut self.done);
        for _ in 0..sweeps.min(self.left) {
            self.left -= 1;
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
                self.left = 0;
            }
            if self.left == 0 {
                break;
            }
        }
        if self.left == 0 {
            // conjugate symmetry: snap nearly real roots
            for r in out.iter_mut().take(n) {
                if r.im.abs() < 1e-12 * fmax(1.0, r.abs()) {
                    *r = C::real(r.re);
                }
            }
        }
        self.left > 0
    }
}

/// Roots of c[0] x^n + c[1] x^(n-1) + ... + c[n] (n <= 8).
pub fn roots(c: &[f64], n: usize, out: &mut [C]) -> usize {
    let mut r = Roots::new(c, n);
    while r.run(200) {}
    out[..r.n].copy_from_slice(&r.z[..r.n]);
    r.n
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
const ROOT_SWEEPS: usize = 10;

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

/// What the next step does.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    /// The whole EQ's peak.
    Peak,
    /// The section's grid and its response there.
    Grid,
    /// The rest of the section's targets and limits.
    Limits,
    /// The previous fit, kept or taken as the first start.
    Previous,
    /// The next of the five starts.
    Start,
    /// One pass of the Sanathanan-Koerner fit.
    Reweight,
    /// The roots of its numerator or denominator.
    Roots,
    /// The spectral factorisation from them.
    Factor,
    /// The start's parameters.
    Place,
    /// The candidate against the best so far.
    Judge,
    /// Levenberg-Marquardt: the normal equations.
    Linearize,
    /// Levenberg-Marquardt: one trial step.
    Try,
}

/// The fit in progress, between two steps.
struct Fit {
    stage: Stage,
    debt: u32, // spent over the last calls' budgets
    rate: f64,
    slots: [usize; MAX_SECTIONS],
    at: usize, // the section
    out: [[Section; MAX_QUADS]; MAX_SECTIONS],
    counts: [usize; MAX_SECTIONS],
    best_score: f64,
    best_tier: i32,
    best_nq: usize,
    best_p: [f64; MAX_PARAMS],
    best_dc: [bool; MAX_QUADS],
    extra: i32,
    start: usize,
    polished: bool, // the candidate went through Levenberg-Marquardt
    p: [f64; MAX_PARAMS],
    nq: usize,
    zq: [Quad; START_QUADS],
    pq: [Quad; START_QUADS],
    nz: usize,
    np: usize,
    // Levenberg-Marquardt
    r: [f64; MAX_ROWS],
    h: [[f64; MAX_PARAMS]; MAX_PARAMS],
    g: [f64; MAX_PARAMS],
    e: f64,
    before: f64,
    lambda: f64,
    it: usize,
    max_iter: usize,
    tries: usize,
    // Sanathanan-Koerner
    m: usize,
    pass: usize,
    x: [f64; GH],
    tt: [f64; GH],
    dp: [f64; GH],
    n: [f64; 7],
    d: [f64; 7],
    denominator: bool, // roots is the denominator's
    roots: Roots,
}

impl Fit {
    const NEW: Fit = Fit {
        stage: Stage::Idle,
        debt: 0,
        rate: 0.0,
        slots: [0; MAX_SECTIONS],
        at: 0,
        out: [[SECTION_ONE; MAX_QUADS]; MAX_SECTIONS],
        counts: [0; MAX_SECTIONS],
        best_score: 0.0,
        best_tier: 0,
        best_nq: 0,
        best_p: [0.0; MAX_PARAMS],
        best_dc: [false; MAX_QUADS],
        extra: 0,
        start: 0,
        polished: false,
        p: [0.0; MAX_PARAMS],
        nq: 0,
        zq: [Quad { w0: 0.0, ze: 0.0 }; START_QUADS],
        pq: [Quad { w0: 0.0, ze: 0.0 }; START_QUADS],
        nz: 0,
        np: 0,
        r: [0.0; MAX_ROWS],
        h: [[0.0; MAX_PARAMS]; MAX_PARAMS],
        g: [0.0; MAX_PARAMS],
        e: 0.0,
        before: 0.0,
        lambda: 0.0,
        it: 0,
        max_iter: 0,
        tries: 0,
        m: 0,
        pass: 0,
        x: [0.0; GH],
        tt: [0.0; GH],
        dp: [0.0; GH],
        n: [0.0; 7],
        d: [0.0; 7],
        denominator: false,
        roots: Roots::NEW,
    };
}

impl Fit {
    fn begin_roots(&mut self, denominator: bool) {
        let c = if denominator { &self.d } else { &self.n };
        let mut desc = [0.0; 7];
        for j in 0..=self.m {
            desc[j] = c[self.m - j];
        }
        self.roots = Roots::new(&desc, self.m);
        self.denominator = denominator;
        self.stage = Stage::Roots;
    }
}

/// Fits 44.1 kHz sections at another rate. About 65 KB of scratch: keep it off a small stack.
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
    dense_rate: f64, // the rate fd, zd44 and zd_r are for
    fit: Fit,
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
            dense_rate: 0.0,
            fit: Fit::NEW,
        }
    }

    /// Fits every 44.1 kHz section of an EQ (all of `secs`, at most [`MAX_SECTIONS`]) at `rate`. `out` receives up to
    /// 3 sections per input section; returns their count. `slots` (optional) names each input section's place in the
    /// EQ, which keys the previous fit used as the next start (default: its index); `counts` (optional) receives the
    /// number of output sections of each input section.
    pub fn match_sections(&mut self, secs: &[Section], rate: f64, out: &mut [Section], slots: Option<&[usize]>, mut counts: Option<&mut [usize]>) -> usize {
        self.begin(secs, rate, slots);
        while self.run(u32::MAX) {}
        let mut count = 0;
        for i in 0..secs.len() {
            let c = self.fitted(i).len();
            out[count..count + c].copy_from_slice(self.fitted(i));
            if let Some(counts) = counts.as_deref_mut() {
                counts[i] = c;
            }
            count += c;
        }
        count
    }

    /// Starts [`Matcher::match_sections`]'s work without doing any; [`Matcher::run`] does it. A fit in progress is
    /// dropped.
    pub fn begin(&mut self, secs: &[Section], rate: f64, slots: Option<&[usize]>) {
        let n = secs.len();
        self.all[..n].copy_from_slice(secs);
        self.n_all = n;
        self.last_worst_score = 0.0;
        self.fit.rate = rate;
        for i in 0..n {
            self.fit.slots[i] = slots.map_or(i, |s| s[i]);
        }
        self.fit.at = 0;
        self.fit.debt = 0;
        self.fit.stage = Stage::Peak;
    }

    /// The next steps of the work, until they cost `budget`; what the last one costs over it, the next calls have
    /// less. False when the work is all done. The unit is about 0.1 us on an Apple M5.
    pub fn run(&mut self, budget: u32) -> bool {
        let mut spent = self.fit.debt;
        while self.fit.stage != Stage::Idle {
            if spent >= budget {
                self.fit.debt = spent - budget;
                return true;
            }
            spent += self.cost();
            self.step();
        }
        false
    }

    /// What the next step costs, in [`Matcher::run`]'s unit (measured).
    fn cost(&self) -> u32 {
        let (nq, m) = (self.fit.nq as u32, self.fit.m as u32);
        match self.fit.stage {
            Stage::Idle => 0,
            Stage::Peak => 28,
            Stage::Grid | Stage::Previous => 25,
            Stage::Limits => 21,
            Stage::Start | Stage::Factor => 2,
            Stage::Reweight => 8 + 2 * m * m,
            Stage::Roots => 5,
            Stage::Place => 13,
            Stage::Judge => 13 + 5 * nq,
            Stage::Linearize => 8 * nq,
            Stage::Try => 6 * nq,
        }
    }

    fn step(&mut self) {
        let rate = self.fit.rate;
        match self.fit.stage {
            Stage::Idle => {}
            Stage::Peak => {
                self.find_peak(rate);
                self.next_section(0);
            }
            Stage::Grid => {
                self.build_grid(&self.all[self.fit.at].clone(), rate);
                self.fit.stage = Stage::Limits;
            }
            Stage::Limits => {
                self.set_limits(&self.all[self.fit.at].clone(), rate);
                self.fit.stage = Stage::Previous;
            }
            Stage::Previous => self.take_previous(),
            Stage::Start => self.next_start(),
            Stage::Reweight => self.sk_pass(),
            Stage::Roots => {
                if !self.fit.roots.run(ROOT_SWEEPS) {
                    self.fit.stage = Stage::Factor;
                }
            }
            Stage::Factor => {
                let f = &mut self.fit;
                if !f.denominator {
                    f.nz = factor(&f.roots, rate, &mut f.zq);
                    f.begin_roots(true);
                } else {
                    f.np = factor(&f.roots, rate, &mut f.pq);
                    f.stage = if f.nz == 0 && f.np == 0 { Stage::Start } else { Stage::Place };
                }
            }
            Stage::Place => {
                let (mut zq, mut pq, mut p) = (self.fit.zq, self.fit.pq, self.fit.p);
                self.fit.nq = self.init_params(&mut zq, self.fit.nz, &mut pq, self.fit.np, rate, &mut p);
                self.fit.p = p;
                self.fit.polished = false;
                self.fit.stage = Stage::Judge;
            }
            Stage::Judge => {
                if self.consider() {
                    self.finish_section();
                } else if self.fit.polished {
                    self.fit.stage = Stage::Start;
                } else {
                    self.begin_lm(100);
                }
            }
            Stage::Linearize => self.linearize(),
            Stage::Try => self.try_step(),
        }
    }

    /// The finished fit's sections for input section `i`.
    pub fn fitted(&self, i: usize) -> &[Section] {
        &self.fit.out[i][..self.fit.counts[i]]
    }

    fn next_section(&mut self, at: usize) {
        self.fit.at = at;
        if at < self.n_all {
            self.fit.stage = Stage::Grid;
            return;
        }
        for i in 0..MAX_SECTIONS {
            if !self.fit.slots[..self.n_all].contains(&i) {
                self.prev[i].nq = 0;
            }
        }
        self.fit.stage = Stage::Idle;
    }

    /// The dense check grid, and the whole EQ's peak on it for the 20 dB rule.
    fn find_peak(&mut self, rate: f64) {
        let top = fmin(20000.0, 0.45 * rate);
        if self.dense_rate != rate {
            self.dense_rate = rate;
            for k in 0..DENSE {
                self.fd[k] = 20.0 * math::powf(top / 20.0, k as f64 / (DENSE as f64 - 1.0));
                self.zd44[k] = C::polar(1.0, -2.0 * PI * self.fd[k] / DESIGN_RATE);
                self.zd_r[k] = C::polar(1.0, -2.0 * PI * self.fd[k] / rate);
            }
        }
        self.peak = -1e300;
        let mut tot = [0.0; DENSE];
        for k in 0..DENSE {
            tot[k] = response_db_z(&self.all[..self.n_all], self.zd44[k]);
            self.peak = fmax(self.peak, tot[k]);
        }
        for k in 0..DENSE {
            self.told[k] = if tot[k] > self.peak - 20.0 { TOL_MAIN } else { TOL_DEEP };
        }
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

    /// The section unchanged: the previous result, if it still meets the (whole EQ's) tolerance. Nearly unchanged: the
    /// previous result as the first start.
    fn take_previous(&mut self) {
        let (s, index, rate) = (self.all[self.fit.at], self.fit.slots[self.fit.at], self.fit.rate);
        let pv = if index < MAX_SECTIONS { self.prev[index] } else { Previous::NEW };
        let usable = pv.nq > 0 && pv.rate == rate;
        if usable && pv.design == s {
            let mut trial = [SECTION_ONE; MAX_QUADS];
            to_sections(&pv.p, pv.nq, rate, &mut trial, &pv.dc);
            let (sc, tier) = self.score(&trial[..pv.nq]);
            if sc <= 1.0 && tier <= pv.tier {
                self.last_worst_score = fmax(self.last_worst_score, sc);
                self.fit.out[self.fit.at] = trial;
                self.fit.counts[self.fit.at] = pv.nq;
                self.next_section(self.fit.at + 1);
                return;
            }
        }
        // Candidates rank by: meeting the in-band tolerance, then their tier above 20 kHz, then the in-band score.
        self.fit.best_score = 1e300;
        self.fit.best_tier = 3;
        self.fit.best_nq = 0;
        self.fit.best_p = [0.0; MAX_PARAMS];
        self.fit.best_dc = [false; MAX_QUADS];
        self.fit.extra = 0;
        self.fit.start = 0;
        self.fit.stage = Stage::Start;
        let near = |a: &Section, b: &Section| {
            let mut d: f64 = 0.0;
            for i in 0..3 {
                for v in [(a.b[i] - b.b[i]).abs() / fmax(1.0, a.b[i].abs()), (a.a[i] - b.a[i]).abs()] {
                    d = fmax(d, v);
                }
            }
            d < 0.02
        };
        if usable && near(&pv.design, &s) {
            self.fit.nq = pv.nq;
            self.fit.p = pv.p;
            self.dcq = pv.dc;
            for i in pv.nq..2 * pv.nq {
                self.fit.p[2 + 2 * i] = fmax(self.fit.p[2 + 2 * i], self.zmin);
            }
            self.begin_lm(10);
        }
    }

    /// Takes the candidate if it is the best so far; true when no other start is needed.
    fn consider(&mut self) -> bool {
        let nq = self.fit.nq;
        let mut trial = [SECTION_ONE; MAX_QUADS];
        to_sections(&self.fit.p, nq, self.fit.rate, &mut trial, &self.dcq);
        let (sc, tier) = self.score(&trial[..nq]);
        let f = &mut self.fit;
        let (meets, best_meets) = (sc <= 1.0, f.best_score <= 1.0);
        if (meets && !best_meets)
            || (meets == best_meets && if meets { tier < f.best_tier || (tier == f.best_tier && sc < f.best_score) } else { sc < f.best_score })
        {
            f.best_score = sc;
            f.best_tier = tier;
            f.best_nq = nq;
            f.best_p[..1 + 4 * nq].copy_from_slice(&f.p[..1 + 4 * nq]);
            f.best_dc = self.dcq;
        }
        // done when the tolerance and the tight bound above 20 kHz are met, or two more starts after the
        // tolerance alone was
        f.best_score <= 1.0
            && (f.best_tier == 0 || {
                f.extra += 1;
                f.extra > 2
            })
    }

    fn next_start(&mut self) {
        let (s, rate) = (self.all[self.fit.at], self.fit.rate);
        let start = self.fit.start;
        self.fit.start += 1;
        let f = &mut self.fit;
        match start {
            0 | 2 => {
                Self::warped_start(&s, rate, &mut f.zq, &mut f.nz, &mut f.pq, &mut f.np);
                if start == 2 && f.nz < MAX_QUADS && f.np < MAX_QUADS {
                    let wn = 2.0 * rate * math::tan(PI * fmin(22050.0, 0.45 * rate) / rate);
                    f.zq[f.nz] = Quad { w0: wn, ze: 1.0 };
                    f.nz += 1;
                    f.pq[f.np] = Quad { w0: wn, ze: 0.3 };
                    f.np += 1;
                }
                if f.nz > 0 || f.np > 0 {
                    f.stage = Stage::Place;
                }
            }
            1 => self.begin_sk(2),
            3 => self.begin_sk(4),
            4 => self.begin_sk(6),
            _ => self.finish_section(),
        }
    }

    fn finish_section(&mut self) {
        let f = &mut self.fit;
        self.last_worst_score = fmax(self.last_worst_score, f.best_score);
        if f.slots[f.at] < MAX_SECTIONS {
            let pv = &mut self.prev[f.slots[f.at]];
            pv.nq = f.best_nq;
            pv.rate = f.rate;
            pv.design = self.all[f.at];
            pv.p[..1 + 4 * f.best_nq].copy_from_slice(&f.best_p[..1 + 4 * f.best_nq]);
            pv.dc = f.best_dc;
            pv.tier = f.best_tier;
        }
        to_sections(&f.best_p, f.best_nq, f.rate, &mut f.out[f.at], &f.best_dc);
        f.counts[f.at] = f.best_nq;
        let next = f.at + 1;
        self.next_section(next);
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
    }

    fn set_limits(&mut self, s: &Section, rate: f64) {
        let top = fmin(20000.0, 0.45 * rate);
        let mut r = [C0; 2];
        let one = core::slice::from_ref(s);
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
    fn begin_sk(&mut self, m: usize) {
        let rate = self.fit.rate;
        let f = &mut self.fit;
        for k in 0..self.ng + self.nh {
            let sn = math::sin(PI * fmin(self.f[k], 0.5 * rate) / rate);
            f.x[k] = sn * sn;
            f.tt[k] = math::powf(10.0, self.t[k] / 10.0);
            f.dp[k] = 1.0;
        }
        (f.n, f.d) = ([0.0; 7], [0.0; 7]);
        f.m = m;
        f.pass = 0;
        f.stage = Stage::Reweight;
    }

    fn sk_pass(&mut self) {
        let rows = self.ng + self.nh;
        let f = &mut self.fit;
        let m = f.m;
        let cols = 2 * m + 1;
        // rows: s (sum n_j x^j - T sum_{j>=1} d_j x^j) = s T, s = w / (T Dp)
        let mut b = [0.0; GH];
        for k in 0..rows {
            let s = self.w[k] / (f.tt[k] * f.dp[k]);
            let mut xp = 1.0;
            for j in 0..=m {
                self.a[k][j] = s * xp;
                if j >= 1 {
                    self.a[k][m + j] = -s * f.tt[k] * xp;
                }
                xp *= f.x[k];
            }
            b[k] = s * f.tt[k];
        }
        let mut sol = [0.0; 13];
        if !least_squares(&mut self.a, &mut b, rows, cols, &mut sol) {
            f.begin_roots(false);
            return;
        }
        f.n[..=m].copy_from_slice(&sol[..=m]);
        f.d[0] = 1.0;
        for j in 1..=m {
            f.d[j] = sol[m + j];
        }
        for k in 0..rows {
            let (mut v, mut xp) = (0.0, 1.0);
            for j in 0..=m {
                v += f.d[j] * xp;
                xp *= f.x[k];
            }
            f.dp[k] = f64::abs(v);
        }
        f.pass += 1;
        if f.pass == 6 {
            f.begin_roots(false);
        }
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

    /// Levenberg-Marquardt from the candidate, at most max_iter iterations; then it is judged.
    fn begin_lm(&mut self, max_iter: usize) {
        self.fit.max_iter = max_iter;
        self.fit.it = 0;
        self.fit.lambda = 1e-3;
        self.fit.polished = true;
        self.fit.stage = Stage::Linearize;
    }

    /// The residuals at the candidate; unless it is converged, the normal equations there.
    fn linearize(&mut self) {
        let (p, nq) = (self.fit.p, self.fit.nq);
        let mut r = self.fit.r;
        let rows = self.residuals(&p, nq, &mut r, true);
        let npar = 1 + 4 * nq;
        let f = &mut self.fit;
        f.r = r;
        if f.it == 0 {
            f.e = 0.0;
            for k in 0..rows {
                f.e += r[k] * r[k];
            }
        } else {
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
            if (worst_band < 0.7 && worst_rest == 0.0) || f.e > 0.999 * f.before {
                f.stage = Stage::Judge;
                return;
            }
        }
        if !(f.it < f.max_iter && f.e > 1e-6) {
            f.stage = Stage::Judge;
            return;
        }
        f.it += 1;
        f.before = f.e;
        f.h = [[0.0; MAX_PARAMS]; MAX_PARAMS];
        f.g = [0.0; MAX_PARAMS];
        // Row by row, so that the inner loop runs along memory; each sum still adds its rows in order.
        for k in 0..rows {
            let row = &self.j[k];
            for i in 0..npar {
                f.g[i] += row[i] * r[k];
                for jj in 0..=i {
                    f.h[i][jj] += row[i] * row[jj];
                }
            }
        }
        for i in 0..npar {
            for jj in 0..i {
                f.h[jj][i] = f.h[i][jj];
            }
        }
        f.tries = 0;
        f.stage = Stage::Try;
    }

    /// One damped step from the candidate, kept if it is better; at most eight per linearization.
    fn try_step(&mut self) {
        let nq = self.fit.nq;
        let npar = 1 + 4 * nq;
        let f = &mut self.fit;
        f.tries += 1;
        if f.tries == 8 {
            f.stage = Stage::Judge; // unless this one is better
        }
        let mut mm = [[0.0; MAX_PARAMS + 1]; MAX_PARAMS];
        for i in 0..npar {
            for jj in 0..npar {
                mm[i][jj] = f.h[i][jj] + if i == jj { f.lambda * (f.h[i][i] + 1e-12) } else { 0.0 };
            }
            mm[i][npar] = -f.g[i];
        }
        let mut step = [0.0; MAX_PARAMS];
        if !solve(&mut mm, npar, &mut step) {
            f.lambda *= 10.0;
            return;
        }
        let mut q = f.p;
        q[0] = fmax(f.p[0] + step[0], -1e300);
        for i in 0..2 * nq {
            q[1 + 2 * i] = fmax(f.p[1 + 2 * i] + step[1 + 2 * i], -1e300);
            q[2 + 2 * i] = fmax(f.p[2 + 2 * i] + step[2 + 2 * i], if i < nq { 0.0 } else { self.zmin });
        }
        let mut rt = [0.0; MAX_ROWS];
        let rows = self.residuals(&q, nq, &mut rt, false);
        let mut eq = 0.0;
        for k in 0..rows {
            eq += rt[k] * rt[k];
        }
        let f = &mut self.fit;
        if eq < f.e && f64::is_finite(eq) {
            f.p = q;
            f.e = eq;
            f.lambda = fmax(f.lambda / 3.0, 1e-9);
            f.stage = Stage::Linearize;
        } else {
            f.lambda *= 10.0;
        }
    }
}

/// Roots in x of a polynomial moved off (0, 1) where they change the sign (adjacent pairs to a
/// double root at their midpoint, a lone one to 1), then each mapped to its left-half-plane analog root at rate.
fn factor(r: &Roots, rate: f64, q: &mut [Quad]) -> usize {
    let mut kept = [C0; 6];
    let mut inside = [0.0; 6];
    let (mut nk, mut ni) = (0, 0);
    for x in &r.z[..r.n] {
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

/// The roots of a real polynomial as conjugate pairs (the upper one of each) and real roots; returns their counts.
/// Rounding can leave a root of a near-double real pair without its conjugate: the nearest to the axis is then real.
fn split_roots(r: &mut [C], pairs: &mut [C; 3], reals: &mut [f64; 6]) -> (usize, usize) {
    loop {
        let excess = r.iter().filter(|x| x.im > 0.0).count() as i32 - r.iter().filter(|x| x.im < 0.0).count() as i32;
        let side = excess.signum() as f64;
        let Some(x) = r.iter_mut().filter(|x| x.im * side > 0.0).min_by(|a, b| a.im.abs().total_cmp(&b.im.abs())) else { break };
        x.im = 0.0;
    }
    let (mut np, mut nr) = (0, 0);
    for x in r.iter() {
        if x.im > 0.0 {
            pairs[np] = *x;
            np += 1;
        } else if x.im == 0.0 {
            reals[nr] = x.re;
            nr += 1;
        }
    }
    (np, nr)
}

/// bp: the three band-passes at 44.1 kHz; weight: G - 1 for a boost, 1/G - 1 for a cut, role +1, -1 or 0. Writes up to
/// three sections (their product is the network) and returns the count.
pub fn network_sections(bp: &[Section; 3], weight: &[f64; 3], role: &[i32; 3], out: &mut [Section]) -> usize {
    // Polynomials in e = z - 1, up to degree 6, and only of what has no known factors. The C++ multiplies the whole
    // numerator and denominator out in z: low bands put all roots near z = 1, where the expansion's rounding moves them
    // by more than their distance from the unit circle, and bands alike give multiple roots, which `roots` can miss.
    let at_one = |c: &[f64; 3]| [c[0], 2.0 * c[0] + c[1], c[0] + c[1] + c[2]];
    let bp = bp.map(|s| Section { b: at_one(&s.b), a: at_one(&s.a) });
    // bands on the same side whose denominators agree to 1e-6 are one band
    let (mut weight, mut role) = (*weight, *role);
    for i in 1..3 {
        let alike = |j: &usize| role[*j] == role[i] && (1..3).all(|k| (bp[*j].a[k] - bp[i].a[k]).abs() <= 1e-6 * bp[i].a[k].abs());
        if let Some(j) = (0..i).find(alike) {
            weight[j] += weight[i];
            role[i] = 0;
        }
    }
    // 1 + the side's weighted band-passes, over the product of their denominators
    let part = |side: i32, num: &mut [f64; 7]| -> usize {
        num[0] = 1.0;
        let mut dd = 0;
        for i in 0..3 {
            if role[i] == side {
                let mut tmp = [0.0; 7];
                dd = mul(num, dd, &bp[i].a, 2, &mut tmp);
                *num = tmp;
            }
        }
        for i in 0..3 {
            if role[i] == side {
                let mut term = [weight[i] * bp[i].b[0], weight[i] * bp[i].b[1], weight[i] * bp[i].b[2], 0.0, 0.0, 0.0, 0.0];
                let mut dt = 2;
                for j in 0..3 {
                    if j != i && role[j] == side {
                        let mut tmp = [0.0; 7];
                        dt = mul(&term, dt, &bp[j].a, 2, &mut tmp);
                        term = tmp;
                    }
                }
                for k in 0..=dt {
                    num[k] += term[k];
                }
            }
        }
        dd
    };
    let (mut boost, mut cut) = ([0.0; 7], [0.0; 7]);
    let (n_boost, n_cut) = (part(1, &mut boost), part(-1, &mut cut));
    if n_boost + n_cut == 0 {
        out[0] = Section::default();
        return 1;
    }
    let (mut zr, mut pr) = ([C0; 6], [C0; 6]);
    let mut nzr = roots(&boost, n_boost, &mut zr);
    let mut npr = roots(&cut, n_cut, &mut pr);
    for i in 0..3 {
        if role[i] > 0 {
            npr += roots(&bp[i].a, 2, &mut pr[npr..]);
        } else if role[i] < 0 {
            nzr += roots(&bp[i].a, 2, &mut zr[nzr..]);
        }
    }
    // Sections: each takes two poles and two zeros. Conjugate pairs stay together; real roots may go to any
    // section. The grouping with the least root distance between each section's zeros and poles wins.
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
    (st.npc, st.nprl) = split_roots(&mut pr[..npr], &mut st.pc, &mut st.prl);
    (st.nzc, st.nzrl) = split_roots(&mut zr[..nzr], &mut st.zc, &mut st.zrl);
    st.npq = st.npc + st.nprl / 2;
    st.assign(0, 0.0);
    for k in 0..st.npq {
        let (z, p) = (st.best_z[k].map(|e| e + 1.0), st.best_p[k].map(|e| e + 1.0));
        out[k].b[0] = 1.0;
        out[k].b[1] = -(z[0] + z[1]).re;
        out[k].b[2] = (z[0] * z[1]).re;
        out[k].a[0] = 1.0;
        out[k].a[1] = -(p[0] + p[1]).re;
        out[k].a[2] = (p[0] * p[1]).re;
    }
    let g = boost[0] / cut[0];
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
