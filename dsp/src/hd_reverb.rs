// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hall D, Room A and Plate A, built on a 9-line modulated feedback delay network and measured data tables
//! (oscairn/effects#27).
//!
//! The reference runs at 44.1 kHz; every base delay in `hd_reverb_data.rs` is in samples at 44.1 kHz and every
//! fixed coefficient is its value there. Signal flow:
//!  - Input: stereo-to-mono sum (0.6 L + 0.6 R) through four cascaded first-order sections: EQ Low shelf, EQ High
//!    shelf, and two fixed voicing sections, into a pre-delay line set by Initial Delay.
//!  - Excitation: the pre-delay tap passes a softly dithered half-wave clamp into the tank.
//!  - Tank: nine parallel delay lines. Each sample, nine modulated taps (three unipolar LFOs, three lines per LFO)
//!    are summed with per-size weights, filtered by a common first-order section and scaled by a common feedback
//!    gain, then reflected into each line (`fb + 0.5 * tap_k`). Each line passes three cascaded first-order filters
//!    (low-frequency decay tilt, high-ratio shelf, and high-damp one-pole low-pass), is scaled by its per-line loop
//!    gain `g_k(T, size)`, and is summed with the pre-delay excitation scaled by `h_k(T, size) = h_scale * sqrt(1 - g_k^2)`.
//!  - Output: each side sums nine fixed taps across the nine tank lines, passes four cascaded lattice all-passes and
//!    a DC-blocking high-pass, and applies an output gate (muting after ~4 s below -123 dB) and wet output gain.
//!
//! Coefficients ramp over 2 ms after a parameter change; delays move at once. At sample rates other than 44.1 kHz,
//! delays and LFO excursions scale with the rate ratio, the input EQ shelves and high-damp low-pass are computed
//! directly at the host rate, and the fixed first-order sections are frequency-warped to preserve their analog
//! response.
use crate::hall::round_f32;
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

include!("hd_reverb_data.rs");

const RATE: f64 = 44100.0;
const RAMP_S: f64 = 0.002;
const TANK_LINES: usize = 9;
const AP_STAGES: usize = 4;

const GATE_LEVEL: f64 = 32762.0 / 32768.0;
const GATE_RISE: f64 = 12173.0 / 2147483648.0;
const GATE_RELEASE: f64 = 32766.0 / 32768.0;
const AP_FEED: f64 = 32767.0 / 32768.0;

/// Fixed per-type voicing (Hall D, Room A, or Plate A).
pub struct TypeData {
    pub in_gain: [f64; 2],
    pub rnd: [f64; 4], // [a, b, c, d]
    pub lfo_rate_hz: [f64; 3],
    pub lfo_depth: [f64; 3],
    pub lfo_sine: bool,
    pub fb_gain: f64,
    pub ap_k: [[f64; AP_STAGES]; 2],
    pub d_ap: [[u32; AP_STAGES]; 2],
    pub dc_a: [f64; 2],
    pub dc_b: [f64; 2],
    pub wet_gain: [f64; 2],
    pub sizes: &'static [SizeData],
}

/// Per-Room-Size (or Plate-Type) voicing tables.
pub struct SizeData {
    pub in_sec_fixed: [[f64; 3]; 2], // stages 2 and 3 (scale 16)
    pub common: [f64; 3],            // scale 4
    pub d_tank: [u32; TANK_LINES],
    pub d_out: [[u32; TANK_LINES]; 2],
    pub mix: [f64; TANK_LINES],
    pub out_gain: [[f64; TANK_LINES]; 2],
    pub g_at_1s: [f64; TANK_LINES],
    pub h_scale: [f64; TANK_LINES],
    pub sec_a_fc: f64,
    pub sec_a_exp: f64,
    pub sec_b_a1: [f64; TANK_LINES],
}

/// Plugin parameters in the reverb's order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub time: f64,
    pub size: usize,
    pub initial_delay_ms: f64,
    pub damp_hz: f64,
    pub high_ratio: f64,
    pub eq_low_hz: f64,
    pub eq_low_db: f64,
    pub eq_high_hz: f64,
    pub eq_high_db: f64,
}

/// First-order bilinear low shelf `y = scale * (b0 x + b1 x1 + a1 y1)` with Nyquist gain 1 and DC gain `dc_gain`.
fn low_shelf(scale: f64, fc: f64, dc_gain: f64, rate: f64) -> [f64; 3] {
    let k = math::tan(PI * fc.clamp(1.0, 0.48 * rate) / rate);
    let sv = math::sqrt(dc_gain.max(1e-6));
    let p = (sv - k) / (sv + k);
    let z = (1.0 - sv * k) / (1.0 + sv * k);
    let b0 = (1.0 + p) / (scale * (1.0 + z));
    [b0, -z * b0, p / scale]
}

/// First-order bilinear low-frequency decay tilt shelf `y = 2 * (b0 x + b1 x1 + a1 y1)`:
/// fixed pole at `fc` for cut (`dc_gain <= 1`), fixed zero at `fc` for boost (`dc_gain > 1`), Nyquist gain 1.
fn tilt_low_shelf(fc: f64, dc_gain: f64, rate: f64) -> [f64; 3] {
    let k = math::tan(PI * fc.clamp(1.0, 0.48 * rate) / rate);
    let dc = dc_gain.max(1e-6);
    let (p, z) = if dc <= 1.0 { ((1.0 - k) / (1.0 + k), (1.0 - dc * k) / (1.0 + dc * k)) } else { ((dc - k) / (dc + k), (1.0 - k) / (1.0 + k)) };
    let b0 = (1.0 + p) / (2.0 * (1.0 + z));
    [b0, -z * b0, p * 0.5]
}

/// First-order bilinear high shelf `y = scale * (b0 x + b1 x1 + a1 y1)` with DC gain 1 and Nyquist gain `nyq_gain`.
fn high_shelf(scale: f64, fc: f64, nyq_gain: f64, rate: f64) -> [f64; 3] {
    let k = math::tan(PI * fc.clamp(1.0, 0.48 * rate) / rate);
    let sv = math::sqrt(nyq_gain.max(1e-6));
    let p = (1.0 - sv * k) / (1.0 + sv * k);
    let z = (sv - k) / (sv + k);
    let b0 = (1.0 - p) / (scale * (1.0 - z));
    [b0, -z * b0, p / scale]
}

/// Moves a first-order section `y = scale * (b0 x + b1 x1 + a1 y1)` designed at 44.1 kHz to `ratio * 44.1 kHz`
/// using bilinear frequency warping for real roots in `(-1, 1)`.
fn retime(scale: f64, s: [f64; 3], ratio: f64) -> [f64; 3] {
    if (ratio - 1.0).abs() < 1e-12 {
        return s;
    }
    let [b0, b1, a1] = s;
    let p = scale * a1;
    let warp = |r: f64| -> f64 {
        if r > -0.999_999 && r < 0.999_999 {
            let w = (1.0 - r) / (1.0 + r);
            let w2 = math::tan(math::atan(w) / ratio);
            (1.0 - w2) / (1.0 + w2)
        } else {
            r
        }
    };
    if b1 == 0.0 {
        let p2 = if p > 0.0 && p < 1.0 { math::powf(p, 1.0 / ratio) } else { p };
        let g = scale * b0 / (1.0 - p);
        return [g * (1.0 - p2) / scale, 0.0, p2 / scale];
    }
    let p2 = warp(p);
    if b0 == 0.0 {
        let g = scale * b1 / (1.0 - p);
        return [0.0, g * (1.0 - p2) / scale, p2 / scale];
    }
    let z = -b1 / b0;
    let z2 = if (z + 1.0).abs() < 1e-4 { -1.0 } else { warp(z) };
    let at = if (1.0 - z).abs() < 1e-6 { -1.0 } else { 1.0 };
    let h = scale * (b0 + b1 * at) / (1.0 - p * at);
    let n0 = scale * (1.0 - z2 * at) / (1.0 - p2 * at);
    let b0n = h / n0;
    [b0n, -z2 * b0n, p2 / scale]
}

fn retime_dc(a: f64, b: f64, ratio: f64) -> (f64, f64) {
    if (ratio - 1.0).abs() < 1e-12 {
        return (a, b);
    }
    let p = (1.0 - a).clamp(1e-6, 0.999_999);
    let p2 = math::powf(p, 1.0 / ratio);
    (1.0 - p2, b * (1.0 + p2) / (1.0 + p))
}

/// Ramped parameter block for `Core` (all coefficients that can change on parameter moves).
#[derive(Clone, Copy)]
struct Coefs {
    in_sec: [[f64; 3]; 4],
    common: [f64; 3],
    mix: [f64; TANK_LINES],
    out_gain: [[f64; TANK_LINES]; 2],
    sec_a: [[f64; 3]; TANK_LINES],
    sec_b: [[f64; 3]; TANK_LINES],
    sec_c: [f64; 2], // [b0, a1], shared across all 9 tank lines
    g: [f64; TANK_LINES],
    h: [f64; TANK_LINES],
}

impl Default for Coefs {
    fn default() -> Self {
        Coefs {
            in_sec: [[0.0; 3]; 4],
            common: [0.0; 3],
            mix: [0.0; TANK_LINES],
            out_gain: [[0.0; TANK_LINES]; 2],
            sec_a: [[0.0; 3]; TANK_LINES],
            sec_b: [[0.0; 3]; TANK_LINES],
            sec_c: [0.0; 2],
            g: [0.0; TANK_LINES],
            h: [0.0; TANK_LINES],
        }
    }
}

impl Coefs {
    fn ramp_step(from: &Self, to: &Self, n: f64) -> Self {
        let mut s = Coefs::default();
        for j in 0..4 {
            for i in 0..3 {
                s.in_sec[j][i] = (to.in_sec[j][i] - from.in_sec[j][i]) / n;
            }
        }
        for i in 0..3 {
            s.common[i] = (to.common[i] - from.common[i]) / n;
        }
        for k in 0..TANK_LINES {
            s.mix[k] = (to.mix[k] - from.mix[k]) / n;
            s.out_gain[0][k] = (to.out_gain[0][k] - from.out_gain[0][k]) / n;
            s.out_gain[1][k] = (to.out_gain[1][k] - from.out_gain[1][k]) / n;
            for i in 0..3 {
                s.sec_a[k][i] = (to.sec_a[k][i] - from.sec_a[k][i]) / n;
                s.sec_b[k][i] = (to.sec_b[k][i] - from.sec_b[k][i]) / n;
            }
            s.g[k] = (to.g[k] - from.g[k]) / n;
            s.h[k] = (to.h[k] - from.h[k]) / n;
        }
        s.sec_c[0] = (to.sec_c[0] - from.sec_c[0]) / n;
        s.sec_c[1] = (to.sec_c[1] - from.sec_c[1]) / n;
        s
    }

    #[inline(always)]
    fn advance(&mut self, s: &Self) {
        for j in 0..4 {
            for i in 0..3 {
                self.in_sec[j][i] += s.in_sec[j][i];
            }
        }
        for i in 0..3 {
            self.common[i] += s.common[i];
        }
        for k in 0..TANK_LINES {
            self.mix[k] += s.mix[k];
            self.out_gain[0][k] += s.out_gain[0][k];
            self.out_gain[1][k] += s.out_gain[1][k];
            for i in 0..3 {
                self.sec_a[k][i] += s.sec_a[k][i];
                self.sec_b[k][i] += s.sec_b[k][i];
            }
            self.g[k] += s.g[k];
            self.h[k] += s.h[k];
        }
        self.sec_c[0] += s.sec_c[0];
        self.sec_c[1] += s.sec_c[1];
    }
}

/// Computes pre-delay in samples at 44.1 kHz from `initial_delay_ms`, interpolating the measured 128-step table.
fn pre_delay_samples(ms: f64) -> f64 {
    let pos = ((ms.clamp(0.1, 200.0) - 0.1) * 127.0 / 199.9).clamp(0.0, 127.0);
    let i = math::floor(pos) as usize;
    let frac = pos - i as f64;
    if i >= 127 {
        PRE_DELAY[127] as f64
    } else {
        PRE_DELAY[i] as f64 + frac * (PRE_DELAY[i + 1] as f64 - PRE_DELAY[i] as f64)
    }
}

pub struct Core {
    ty: &'static TypeData,
    rate: f64,
    ratio: f64,
    mask: usize,
    pos: usize,
    pre_base: usize,
    tank_base: [usize; TANK_LINES],
    ap_base: [[usize; AP_STAGES]; 2],
    d_pre: usize,
    d_tank: [usize; TANK_LINES],
    d_out: [[usize; TANK_LINES]; 2],
    d_ap: [[usize; AP_STAGES]; 2],
    dc_a: [f64; 2],
    dc_b: [f64; 2],
    lfo_inc: [f64; 3],
    lfo_scale: [f64; 3],
    lfo_ph: [f64; 3],
    cur: Coefs,
    step: Coefs,
    ramp_left: i32,
    ramp_n: i32,
    in_x: [f64; 5],
    com_x: f64,
    com_y: f64,
    t_st: [[f64; 4]; TANK_LINES],
    dc_st: [f64; 2],
    hold: f64,
    gate: f64,
    rng: u64,
    have: bool,
}

impl Core {
    fn layout(ty: &'static TypeData, rate: f64) -> (usize, [usize; TANK_LINES], [[usize; AP_STAGES]; 2], usize) {
        let ratio = rate / RATE;
        let mut at = 0usize;
        let pre_base = at;
        let pre_cap = math::ceil(PRE_DELAY[127] as f64 * ratio) as usize + 4;
        at += pre_cap;

        let max_excursion = math::ceil(ty.lfo_depth.iter().copied().fold(0.0f64, f64::max) * 512.0 * ratio) as usize + 4;
        let mut tank_base = [0usize; TANK_LINES];
        for k in 0..TANK_LINES {
            tank_base[k] = at;
            let mut top = 1u32;
            for sz in ty.sizes {
                top = top.max(sz.d_tank[k]).max(sz.d_out[0][k]).max(sz.d_out[1][k]);
            }
            at += math::ceil(top as f64 * ratio) as usize + max_excursion + 4;
        }

        let mut ap_base = [[0usize; AP_STAGES]; 2];
        for s in 0..2 {
            for j in 0..AP_STAGES {
                ap_base[s][j] = at;
                at += math::ceil(ty.d_ap[s][j] as f64 * ratio) as usize + 4;
            }
        }
        (pre_base, tank_base, ap_base, at.next_power_of_two())
    }

    pub fn memory(ty: &'static TypeData, rate: f64) -> usize {
        Self::layout(ty, rate).3
    }

    pub fn new(ty: &'static TypeData, rate: f64) -> Self {
        let ratio = rate / RATE;
        let (pre_base, tank_base, ap_base, len) = Self::layout(ty, rate);
        let mut d_ap = [[1usize; AP_STAGES]; 2];
        for s in 0..2 {
            for j in 0..AP_STAGES {
                d_ap[s][j] = (math::round(ty.d_ap[s][j] as f64 * ratio) as usize).max(1);
            }
        }
        let (dc_a0, dc_b0) = retime_dc(ty.dc_a[0], ty.dc_b[0], ratio);
        let (dc_a1, dc_b1) = retime_dc(ty.dc_a[1], ty.dc_b[1], ratio);
        Core {
            ty,
            rate,
            ratio,
            mask: len - 1,
            pos: 0,
            pre_base,
            tank_base,
            ap_base,
            d_pre: 1,
            d_tank: [1; TANK_LINES],
            d_out: [[1; TANK_LINES]; 2],
            d_ap,
            dc_a: [dc_a0, dc_a1],
            dc_b: [dc_b0, dc_b1],
            lfo_inc: [ty.lfo_rate_hz[0] / rate, ty.lfo_rate_hz[1] / rate, ty.lfo_rate_hz[2] / rate],
            lfo_scale: [ty.lfo_depth[0] * 512.0 * ratio, ty.lfo_depth[1] * 512.0 * ratio, ty.lfo_depth[2] * 512.0 * ratio],
            lfo_ph: [0.0; 3],
            cur: Coefs::default(),
            step: Coefs::default(),
            ramp_left: 0,
            ramp_n: (math::ceil(RAMP_S * rate) as i32).max(1),
            in_x: [0.0; 5],
            com_x: 0.0,
            com_y: 0.0,
            t_st: [[0.0; 4]; TANK_LINES],
            dc_st: [0.0; 2],
            hold: 0.0,
            gate: 0.0,
            rng: 0x853c_49e6_748f_ea9b,
            have: false,
        }
    }

    pub fn clear(&mut self, m: &mut [f32]) {
        m.fill(0.0);
        self.pos = 0;
        self.lfo_ph = [0.0; 3];
        self.in_x = [0.0; 5];
        self.com_x = 0.0;
        self.com_y = 0.0;
        self.t_st = [[0.0; 4]; TANK_LINES];
        self.dc_st = [0.0; 2];
        self.hold = 0.0;
        self.gate = 0.0;
        self.rng = 0x853c_49e6_748f_ea9b;
        self.have = false;
    }

    pub fn set(&mut self, q: &Settings) {
        let ty = self.ty;
        let sz_idx = q.size.min(ty.sizes.len() - 1);
        let sz = &ty.sizes[sz_idx];
        let time = q.time.clamp(0.3, 30.0);
        let ratio = self.ratio;
        let rate = self.rate;

        self.d_pre = (math::round(pre_delay_samples(q.initial_delay_ms) * ratio) as usize).max(1);
        for k in 0..TANK_LINES {
            self.d_tank[k] = (math::round(sz.d_tank[k] as f64 * ratio) as usize).max(1);
            self.d_out[0][k] = (math::round(sz.d_out[0][k] as f64 * ratio) as usize).max(1);
            self.d_out[1][k] = (math::round(sz.d_out[1][k] as f64 * ratio) as usize).max(1);
        }

        let mut target = Coefs::default();
        // Input EQ Low (stage 0) & EQ High (stage 1) computed directly at host rate,
        // plus fixed voicing stages 2 & 3 retimed from 44.1 kHz.
        let lo_gain = math::powf(10.0, q.eq_low_db.clamp(-12.0, 12.0) / 20.0);
        let hi_gain = math::powf(10.0, q.eq_high_db.clamp(-12.0, 12.0) / 20.0);
        target.in_sec[0] = low_shelf(4.0, q.eq_low_hz.clamp(22.0, 1000.0), lo_gain, rate);
        target.in_sec[1] = high_shelf(4.0, q.eq_high_hz.clamp(500.0, 18000.0), hi_gain, rate);
        target.in_sec[2] = retime(16.0, sz.in_sec_fixed[0], ratio);
        target.in_sec[3] = retime(16.0, sz.in_sec_fixed[1], ratio);
        target.common = retime(4.0, sz.common, ratio);

        target.mix = sz.mix;
        target.out_gain = sz.out_gain;

        // Tank Section C: shared one-pole low-pass for High Damp Freq (bypass at 20 kHz).
        let damp_hz = q.damp_hz.clamp(1000.0, 20000.0);
        let p_c = if damp_hz >= 19999.0 { 0.0 } else { math::exp(-2.0 * PI * damp_hz / rate) };
        target.sec_c = [(1.0 - p_c) * 0.25, p_c * 0.25];

        // Per-line loop gain g_k(T, size), excitation gain h_k = h_scale * sqrt(1 - g_k^2),
        // Section A (low-frequency decay tilt), and Section B (High Ratio shelf).
        let hr = q.high_ratio.clamp(0.0, 1.0);
        for k in 0..TANK_LINES {
            let g = math::powf(sz.g_at_1s[k], 1.0 / time).clamp(0.0, 0.9999);
            let h = sz.h_scale[k] * math::sqrt((1.0 - g * g).max(0.0));
            target.g[k] = g;
            target.h[k] = h;

            let dc_a = math::powf(g.max(1e-6), sz.sec_a_exp);
            target.sec_a[k] = tilt_low_shelf(sz.sec_a_fc, dc_a, rate);

            let p_b = 4.0 * sz.sec_b_a1[k];
            let nyq_b = if hr <= 1e-6 {
                0.0
            } else if hr >= 1.0 - 1e-6 {
                1.0
            } else {
                math::powf(g.max(1e-6), 1.0 / hr - 1.0)
            };
            let b0_b = ((1.0 - p_b) + nyq_b * (1.0 + p_b)) * 0.125;
            let b1_b = ((1.0 - p_b) - nyq_b * (1.0 + p_b)) * 0.125;
            target.sec_b[k] = retime(4.0, [b0_b, b1_b, sz.sec_b_a1[k]], ratio);
        }

        if !self.have {
            self.cur = target;
            self.ramp_left = 0;
            self.have = true;
            return;
        }
        self.step = Coefs::ramp_step(&self.cur, &target, self.ramp_n as f64);
        self.ramp_left = self.ramp_n;
    }

    pub fn process(&mut self, m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        assert!(m.len() > self.mask);
        for i in 0..left.len() {
            if self.ramp_left > 0 {
                self.cur.advance(&self.step);
                self.ramp_left -= 1;
            }
            let (l, r) = self.tick(m, left[i] as f64, right[i] as f64);
            left[i] = l as f32;
            right[i] = r as f32;
        }
    }

    #[inline(always)]
    fn at(&self, m: &[f32], i: usize) -> f64 {
        // SAFETY: `process` asserts `m.len() > self.mask`, and `i & self.mask <= self.mask`.
        unsafe { *m.get_unchecked(i & self.mask) as f64 }
    }

    #[inline(always)]
    fn put(&self, m: &mut [f32], i: usize, x: f64) {
        // SAFETY: as in `at`.
        unsafe { *m.get_unchecked_mut(i & self.mask) = x as f32 }
    }

    #[inline(always)]
    fn next_rnd(&mut self) -> f64 {
        let old = self.rng;
        self.rng = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let x = ((old >> 18) ^ old) >> 27;
        let rot = (old >> 59) as u32;
        let o = (x as u32).rotate_right(rot);
        (o as i32) as f64 * (1.0 / 2_147_483_648.0)
    }

    fn tick(&mut self, m: &mut [f32], in_l: f64, in_r: f64) -> (f64, f64) {
        let ty = self.ty;
        let r = self.next_rnd();
        let c = &self.cur;

        // 1. Input mono sum + 4 cascaded first-order sections -> pre-delay write
        let mut x = ty.in_gain[0] * in_l + ty.in_gain[1] * in_r;
        let mut x_prev = self.in_x[0];
        self.in_x[0] = x;
        for (j, &sc) in [4.0, 4.0, 16.0, 16.0].iter().enumerate() {
            let s = c.in_sec[j];
            let y = sc * (s[0] * x + s[1] * x_prev + s[2] * self.in_x[j + 1]);
            x_prev = self.in_x[j + 1];
            self.in_x[j + 1] = y;
            x = y;
        }
        let pre_w = x;

        // 2. Advance 3 unipolar LFOs and read 9 modulated tank taps
        let mut offs = [0usize; 3];
        for i in 0..3 {
            let mut p = self.lfo_ph[i] + self.lfo_inc[i];
            if p >= 1.0 {
                p -= 1.0;
            }
            self.lfo_ph[i] = p;
            let v = if ty.lfo_sine {
                0.5 * (1.0 + math::sin(2.0 * PI * p))
            } else {
                let q = if p + 0.25 >= 1.0 { p - 0.75 } else { p + 0.25 };
                if q < 0.5 {
                    2.0 * q
                } else {
                    2.0 * (1.0 - q)
                }
            };
            offs[i] = math::floor(self.lfo_scale[i] * v).max(0.0) as usize;
        }

        let mut taps = [0.0f64; TANK_LINES];
        let mut s_sum = 0.0;
        for k in 0..TANK_LINES {
            let lfo_i = (k + 1) % 3;
            let t = self.at(m, self.pos + self.tank_base[k] + self.d_tank[k] + offs[lfo_i]);
            taps[k] = t;
            s_sum += c.mix[k] * t;
        }
        let sf = 4.0 * (c.common[0] * s_sum + c.common[1] * self.com_x + c.common[2] * self.com_y);
        self.com_x = s_sum;
        self.com_y = sf;
        let fb = ty.fb_gain * sf;

        // 3. Pre-delay tap + dithered half-wave excitation clamp
        let pd = self.at(m, self.pos + self.pre_base + self.d_pre);
        let pos_part = (2.0 * (ty.rnd[0] + ty.rnd[1] * r) * pd).clamp(0.0, 1.0);
        let neg_part = (2.0 * (ty.rnd[2] + ty.rnd[3] * r) * pd).clamp(-1.0, 0.0);
        let e = pos_part + neg_part;

        // 4. Per-line feedback filters and tank writes
        let mut tw = [0.0f64; TANK_LINES];
        let sc_b0 = c.sec_c[0];
        let sc_a1 = c.sec_c[1];
        for k in 0..TANK_LINES {
            let st = &mut self.t_st[k];
            let u = fb + 0.5 * taps[k];
            let sa = c.sec_a[k];
            let sb = c.sec_b[k];
            let v1 = 2.0 * (sa[0] * u + sa[1] * st[0] + sa[2] * st[1]);
            let v2 = 4.0 * (sb[0] * v1 + sb[1] * st[1] + sb[2] * st[2]);
            let v3 = 4.0 * (sc_b0 * v2 + sc_a1 * st[3]);
            *st = [u, v1, v2, v3];
            tw[k] = 2.0 * (c.g[k] * v3 + c.h[k] * e);
        }

        // 5. Stereo output tap sums + 4-stage lattice all-passes + DC blockers
        let mut dc_out = [0.0f64; 2];
        let mut ap_w = [[0.0f64; AP_STAGES]; 2];
        for side in 0..2 {
            let mut sum = 0.0;
            for k in 0..TANK_LINES {
                sum += c.out_gain[side][k] * self.at(m, self.pos + self.tank_base[k] + self.d_out[side][k]);
            }
            let d0 = self.at(m, self.pos + self.ap_base[side][0] + self.d_ap[side][0]);
            let k0 = ty.ap_k[side][0];
            let mut y = d0 + k0 * sum;
            ap_w[side][0] = sum - k0 * y;
            for j in 1..AP_STAGES {
                let dj = self.at(m, self.pos + self.ap_base[side][j] + self.d_ap[side][j]);
                let kj = ty.ap_k[side][j];
                let yn = -kj * y + AP_FEED * dj;
                ap_w[side][j] = y + kj * yn;
                y = yn;
            }
            let dc = self.dc_b[side] * y - self.dc_st[side];
            self.dc_st[side] += self.dc_a[side] * dc;
            dc_out[side] = dc;
        }

        // 6. Output gate
        let level = 256.0 * dc_out[0].abs().max(dc_out[1].abs()).min(1.0);
        let t = GATE_LEVEL + level + 1.0;
        let loud = t - 2.0 * math::floor(t * 0.5) < 1.0;
        self.hold = (self.hold + GATE_RISE - if loud { 1.0 } else { 0.0 }).clamp(-1.0, 0.0);
        self.gate = if self.hold < 0.0 { -1.0 } else { GATE_RELEASE * self.gate };

        let out_l = (-ty.wet_gain[0] * dc_out[0] * self.gate).clamp(-1.0, 1.0);
        let out_r = (-ty.wet_gain[1] * dc_out[1] * self.gate).clamp(-1.0, 1.0);

        // 7. Commit all delay-line writes and step ring pointer
        self.put(m, self.pos + self.pre_base, pre_w);
        for k in 0..TANK_LINES {
            self.put(m, self.pos + self.tank_base[k], tw[k]);
        }
        for side in 0..2 {
            for j in 0..AP_STAGES {
                self.put(m, self.pos + self.ap_base[side][j], ap_w[side][j]);
            }
        }
        self.pos = self.pos.wrapping_sub(1) & self.mask;
        (out_l, out_r)
    }
}

pub mod params {
    pub const TIME: usize = 0;
    pub const SIZE: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const DAMP_FREQ: usize = 3;
    pub const HIGH_RATIO: usize = 4;
    pub const EQ_LOW_FREQ: usize = 5;
    pub const EQ_LOW_GAIN: usize = 6;
    pub const EQ_HIGH_FREQ: usize = 7;
    pub const EQ_HIGH_GAIN: usize = 8;
    pub const COUNT: usize = 9;
}

pub trait HdMode {
    const DATA: &'static TypeData;
}

pub struct HdReverb<M: HdMode> {
    core: Core,
    last: Option<Settings>,
    quiet: f64,
    _mode: core::marker::PhantomData<M>,
}

impl<M: HdMode> HdReverb<M> {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let sz_max = (M::DATA.sizes.len() - 1) as f32;
        let q = Settings {
            time: (p[TIME] as f64).clamp(0.3, 30.0),
            size: round_f32(p[SIZE]).clamp(0.0, sz_max) as usize,
            initial_delay_ms: (p[INITIAL_DELAY] as f64).clamp(0.1, 200.0),
            damp_hz: (p[DAMP_FREQ] as f64).clamp(1000.0, 20000.0),
            high_ratio: (p[HIGH_RATIO] as f64).clamp(0.0, 1.0),
            eq_low_hz: (p[EQ_LOW_FREQ] as f64).clamp(22.0, 1000.0),
            eq_low_db: (p[EQ_LOW_GAIN] as f64).clamp(-12.0, 12.0),
            eq_high_hz: (p[EQ_HIGH_FREQ] as f64).clamp(500.0, 18000.0),
            eq_high_db: (p[EQ_HIGH_GAIN] as f64).clamp(-12.0, 12.0),
        };
        if self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        self.core.set(&q);
        self.quiet = 0.1 + q.initial_delay_ms * 1e-3 + q.time;
    }
}

impl<M: HdMode> Kernel for HdReverb<M> {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        Core::memory(M::DATA, rate)
    }
    fn new(rate: f64) -> Self {
        HdReverb { core: Core::new(M::DATA, rate), last: None, quiet: 0.1, _mode: core::marker::PhantomData }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        self.core.process(memory, left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        self.quiet
    }
}

pub struct HallDMode;
impl HdMode for HallDMode {
    const DATA: &'static TypeData = &HALL_D_DATA;
}
pub struct RoomAMode;
impl HdMode for RoomAMode {
    const DATA: &'static TypeData = &ROOM_A_DATA;
}
pub struct PlateAMode;
impl HdMode for PlateAMode {
    const DATA: &'static TypeData = &PLATE_A_DATA;
}

pub type HallD = HdReverb<HallDMode>;
pub type RoomA = HdReverb<RoomAMode>;
pub type PlateA = HdReverb<PlateAMode>;
