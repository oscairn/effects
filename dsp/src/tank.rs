// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tank reverbs: Hall B, Stage A and Hall C (C++: effects/TankReverb.h). One structure, with constants per mode
//! fitted to reference renders. Per side:
//! - the input passes a first-order HPF into a line holding the initial delay; on Hall B an undamped feedback runs
//!   around it, one initial delay and one reverb delay long;
//! - early reflections: six taps of the lines at the initial delay plus fixed offsets, through an all-pass that
//!   diffusion crossfades in;
//! - the tank is fed from the same lines at initial delay + reverb delay + a fixed offset, as mid plus a mode's
//!   share of side, through an all-pass whose gain follows density;
//! - the tank is a loop through both sides: an all-pass, a line, damping low-pass, low shelf, an all-pass, a line,
//!   then the other side times the loop gain;
//! - the output is the reflections and taps of the tank's lines, balanced by ER/Rev balance, mixed across the sides,
//!   through a first-order LPF, times a level, then dry/wet mixed by the ms delays' law (unity for both at the centre,
//!   the side being turned down falling as a square).
use crate::cross::ms_balance;
use crate::hall::{round_f32, FirstOrder, Line, LineBuf, Ramp};
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub const ER_TAPS: usize = 6;
pub const OUT_TAPS: usize = 4;
const MAX_DELAY_MS: f64 = 200.0;

/// A mode's constants. Times in ms, delays of the tank in ms at 44.1 kHz.
pub struct Fit {
    pub er_ms: [[f64; ER_TAPS]; 2],
    pub er_gain: [[f64; ER_TAPS]; 2],
    pub er_from: [[usize; ER_TAPS]; 2],
    pub er_ap_ms: [f64; 2],
    pub feed_ms: f64,
    pub spread: f64,
    pub in_ap_ms: [f64; 2],
    pub ap_a_ms: [f64; 2],
    pub line1_ms: [f64; 2],
    pub ap_b_ms: [f64; 2],
    pub line2_ms: [f64; 2],
    pub ap_a: f64,
    pub ap_b: f64,
    pub in_ap_at_4: f64,
    pub out_line: [[usize; OUT_TAPS]; 2],
    pub out_frac: [[f64; OUT_TAPS]; 2],
    pub out_gain: [[f64; OUT_TAPS]; 2],
    pub cross: f64,
    pub time_scale: f64,
    pub damp_a: f64,
    pub damp_b: f64,
    pub shelf_hz: f64,
    pub shelf_ratio: f64,
    pub er_level: f64,
    pub rev_level: f64,
    pub level_db: f64,
}

pub const HALL_B: Fit = Fit {
    er_ms: [[0.0, 7.3, 15.9, 23.1, 34.7, 46.2], [2.88, 10.18, 18.78, 25.98, 37.58, 49.08]],
    er_gain: [[0.8689, 0.0005601, 0.006744, 1.182, 0.8031, 1.151], [1.456, 0.0005601, 0.0005579, 0.7085, 1.999, 0.0005601]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 2.6,
    spread: 0.5,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [9.7, 12.9],
    line1_ms: [107.3, 101.1],
    ap_b_ms: [41.3, 57.9],
    line2_ms: [89.2, 76.4],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[0.6785, -1.666, -1.667, -1.062], [-0.06607, 0.5574, -1.355, -1.198]],
    cross: 0.1113,
    time_scale: 0.9262,
    damp_a: -0.07286,
    damp_b: 1.0,
    shelf_hz: 500.0,
    shelf_ratio: 1.235,
    er_level: 0.6589,
    rev_level: 1.46,
    level_db: -7.72,
};

pub const STAGE_A: Fit = Fit {
    er_ms: [[11.11, 18.41, 27.01, 34.21, 45.81, 57.31], [0.0, 7.3, 15.9, 23.1, 34.7, 46.2]],
    er_gain: [[0.9222, 0.1638, 0.06581, 0.09128, 0.4712, 1.247], [0.6224, 0.2847, 0.2879, 0.9279, 0.07658, 1.951]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 10.46,
    spread: 0.0,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [9.7, 12.9],
    line1_ms: [107.3, 101.1],
    ap_b_ms: [41.3, 57.9],
    line2_ms: [89.2, 76.4],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[-0.203, -0.417, -1.999, -0.7961], [-0.3704, 0.3449, -0.4488, 0.73]],
    cross: 0.1212,
    time_scale: 0.9312,
    damp_a: -0.0919,
    damp_b: 1.0,
    shelf_hz: 133.6,
    shelf_ratio: 0.7034,
    er_level: 0.3825,
    rev_level: 2.296,
    level_db: -6.0,
};

pub const HALL_C: Fit = Fit {
    er_ms: [[0.0, 7.3, 15.9, 23.1, 34.7, 46.2], [2.88, 10.18, 18.78, 25.98, 37.58, 49.08]],
    er_gain: [[0.5815, 0.2074, 0.5997, 0.02081, 0.0004767, 2.0], [0.5736, 0.1524, 0.4086, 0.864, 0.3024, 0.0003254]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 18.12,
    spread: 1.0,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [11.3, 14.9],
    line1_ms: [131.3, 123.7],
    ap_b_ms: [50.3, 67.1],
    line2_ms: [109.9, 94.1],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[-0.2726, 1.299, -0.7717, 1.191], [0.3799, 0.8679, -1.69, -0.2084]],
    cross: 0.1314,
    time_scale: 0.9953,
    damp_a: 0.1167,
    damp_b: 0.9,
    shelf_hz: 499.7,
    shelf_ratio: 1.098,
    er_level: 0.7768,
    rev_level: 1.922,
    level_db: -2.47,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub time: f64,
    pub diffusion: f64,
    pub initial_delay_ms: f64,
    pub hpf: f64,
    pub lpf: f64,
    pub reverb_delay_ms: f64,
    pub density: f64,
    pub balance: f64,
    pub high_damp: f64,
    pub mix: f64,
    /// The gain around the input's line.
    pub feedback: f64,
}

fn low_pass_mag(hz: f64, f: f64) -> f64 {
    let k = math::tan(PI * hz / 44100.0);
    let w = 2.0 * PI * f / 44100.0;
    let b = k / (1.0 + k);
    let a = (k - 1.0) / (k + 1.0);
    let nr = 1.0 + math::cos(w);
    let ni = -math::sin(w);
    let dr = 1.0 + a * math::cos(w);
    let di = -a * math::sin(w);
    b * math::sqrt((nr * nr + ni * ni) / (dr * dr + di * di))
}

fn low_shelf_mag(hz: f64, g_db: f64, f: f64) -> f64 {
    let k = math::tan(PI * hz / 44100.0);
    let s = math::powf(10.0, g_db / 40.0);
    let d = k / s + 1.0;
    let b0 = (k * s + 1.0) / d;
    let b1 = (k * s - 1.0) / d;
    let a1 = (k / s - 1.0) / d;
    let w = 2.0 * PI * f / 44100.0;
    let nr = b0 + b1 * math::cos(w);
    let ni = -b1 * math::sin(w);
    let dr = 1.0 + a1 * math::cos(w);
    let di = -a1 * math::sin(w);
    math::sqrt((nr * nr + ni * ni) / (dr * dr + di * di))
}

fn damp_hz(mut r: f64, lg1k: f64) -> f64 {
    if r >= 1.0 || lg1k >= 0.0 {
        return 0.0;
    }
    r = r.max(0.02);
    let want = lg1k * (1.0 / r - 1.0);
    let excess = |hz: f64| math::log10(low_pass_mag(hz, 8000.0) / low_pass_mag(hz, 1000.0));
    if excess(20000.0) <= want {
        return 0.0;
    }
    let mut lo = math::ln(50.0);
    let mut hi = math::ln(20000.0);
    for _ in 0..40 {
        let m = 0.5 * (lo + hi);
        if excess(math::exp(m)) < want {
            lo = m;
        } else {
            hi = m;
        }
    }
    math::exp(0.5 * (lo + hi))
}

fn samples(ms: f64, rate: f64) -> usize {
    math::ceil(ms / 1000.0 * rate) as usize + 1
}

fn max_er(f: &Fit) -> f64 {
    let mut m = 0.0f64;
    for s in 0..2 {
        for k in 0..ER_TAPS {
            m = m.max(f.er_ms[s][k]);
        }
    }
    m
}

fn capacities(f: &Fit, rate: f64) -> [usize; 14] {
    let mut c = [0; 14];
    let mut i = 0;
    let mut put = |v: usize| {
        c[i] = v;
        i += 1;
    };
    let pre_ms = 2.0 * MAX_DELAY_MS + max_er(f).max(f.feed_ms);
    for s in 0..2 {
        put(samples(pre_ms, rate));
        put(samples(f.er_ap_ms[s], rate));
        put(samples(f.in_ap_ms[s], rate));
        put(samples(f.ap_a_ms[s], rate));
        put(samples(f.line1_ms[s], rate));
        put(samples(f.ap_b_ms[s], rate));
        put(samples(f.line2_ms[s], rate));
    }
    c
}

pub(crate) struct Core {
    pub(crate) fit: &'static Fit,
    pub(crate) rate: f64,
    pub(crate) fade_len: i32,
    pre: [Line; 2],
    er_ap: [Line; 2],
    in_ap: [Line; 2],
    ap_a: [Line; 2],
    line1: [Line; 2],
    ap_b: [Line; 2],
    line2: [Line; 2],
    hp: [FirstOrder; 2],
    pub(crate) damp: [FirstOrder; 2],
    pub(crate) shelf: [FirstOrder; 2],
    out_lp: [FirstOrder; 2],
    pub(crate) loop_gain: Ramp,
    er_g: Ramp,
    rev_g: Ramp,
    mix: Ramp,
    in_g: Ramp,
    pub(crate) level: Ramp,
    cross_g: Ramp,
    dry_g: Ramp,
    wet_g: Ramp,
    feedback: Ramp,
    d_er: [[usize; ER_TAPS]; 2],
    d_er_ap: [usize; 2],
    d_feed: usize,
    d_loop: usize,
    d_in_ap: [usize; 2],
    pub(crate) d_ap_a: [usize; 2],
    pub(crate) d_line1: [usize; 2],
    pub(crate) d_ap_b: [usize; 2],
    pub(crate) d_line2: [usize; 2],
    d_out: [[usize; OUT_TAPS]; 2],
    out_src: [[usize; OUT_TAPS]; 2],
    feedback_on: bool,
    hp_on: bool,
    lp_on: bool,
    pub(crate) have: bool,
    pub(crate) quiet: f64,
    ramping: i32,
}

impl Core {
    pub(crate) fn memory(fit: &Fit, rate: f64) -> usize {
        capacities(fit, rate).iter().map(|&c| 2.max(c + 1)).sum()
    }
    pub(crate) fn new(fit: &'static Fit, rate: f64) -> Self {
        let c = capacities(fit, rate);
        let next = |i: usize| Line { len: 2.max(c[i] + 1), w: 0 };
        let mut pre = [Line::default(); 2];
        let mut er_ap = [Line::default(); 2];
        let mut in_ap = [Line::default(); 2];
        let mut ap_a = [Line::default(); 2];
        let mut line1 = [Line::default(); 2];
        let mut ap_b = [Line::default(); 2];
        let mut line2 = [Line::default(); 2];
        let mut i = 0;
        for s in 0..2 {
            pre[s] = next(i);
            er_ap[s] = next(i + 1);
            in_ap[s] = next(i + 2);
            ap_a[s] = next(i + 3);
            line1[s] = next(i + 4);
            ap_b[s] = next(i + 5);
            line2[s] = next(i + 6);
            i += 7;
        }
        Core {
            fit,
            rate,
            fade_len: (math::lround(0.005 * rate) as i32).max(1),
            pre,
            er_ap,
            in_ap,
            ap_a,
            line1,
            ap_b,
            line2,
            hp: Default::default(),
            damp: Default::default(),
            shelf: Default::default(),
            out_lp: Default::default(),
            loop_gain: Ramp::default(),
            er_g: Ramp::default(),
            rev_g: Ramp::default(),
            mix: Ramp::default(),
            in_g: Ramp::default(),
            level: Ramp::default(),
            cross_g: Ramp::default(),
            dry_g: Ramp::default(),
            wet_g: Ramp::default(),
            feedback: Ramp::default(),
            d_er: [[1; ER_TAPS]; 2],
            d_er_ap: [1; 2],
            d_feed: 1,
            d_loop: 1,
            d_in_ap: [1; 2],
            d_ap_a: [1; 2],
            d_line1: [1; 2],
            d_ap_b: [1; 2],
            d_line2: [1; 2],
            d_out: [[1; OUT_TAPS]; 2],
            out_src: [[0; OUT_TAPS]; 2],
            feedback_on: false,
            hp_on: false,
            lp_on: false,
            have: false,
            quiet: 0.0,
            ramping: 0,
        }
    }
    pub(crate) fn clear(&mut self, m: &mut [f32]) {
        let total = Core::memory(self.fit, self.rate);
        m[..total].fill(0.0);
        for s in 0..2 {
            self.pre[s].w = 0;
            self.er_ap[s].w = 0;
            self.in_ap[s].w = 0;
            self.ap_a[s].w = 0;
            self.line1[s].w = 0;
            self.ap_b[s].w = 0;
            self.line2[s].w = 0;
            self.hp[s].clear();
            self.damp[s].clear();
            self.shelf[s].clear();
            self.out_lp[s].clear();
        }
    }
    pub(crate) fn set(&mut self, q: &Settings) {
        let f = self.fit;
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let id = q.initial_delay_ms.clamp(0.1, MAX_DELAY_MS);
        let rd = q.reverb_delay_ms.clamp(0.1, MAX_DELAY_MS);
        let rate = self.rate;
        let d = |ms: f64, cap: usize| math::lround(math::round(ms / 1000.0 * 44100.0) / 44100.0 * rate).clamp(1, cap as i64) as usize;
        let pre_cap = self.pre[0].cap();
        let mut first = 1e9f64;
        for s in 0..2 {
            for k in 0..ER_TAPS {
                self.d_er[s][k] = d(id + f.er_ms[s][k], pre_cap);
                if f.er_gain[s][k] != 0.0 {
                    first = first.min(self.d_er[s][k] as f64 / rate);
                }
            }
            self.d_er_ap[s] = d(f.er_ap_ms[s], self.er_ap[s].cap());
            self.d_in_ap[s] = d(f.in_ap_ms[s], self.in_ap[s].cap());
            self.d_ap_a[s] = d(f.ap_a_ms[s], self.ap_a[s].cap());
            self.d_line1[s] = d(f.line1_ms[s], self.line1[s].cap());
            self.d_ap_b[s] = d(f.ap_b_ms[s], self.ap_b[s].cap());
            self.d_line2[s] = d(f.line2_ms[s], self.line2[s].cap());
        }
        self.d_feed = d(id + rd + f.feed_ms, pre_cap);
        // the reference's loop is each delay's whole samples at 44.1 kHz, to the sample at eight pairs of delays
        let whole = |ms: f64| math::floor(ms * 44.1 + 1e-6);
        self.d_loop = d((whole(id) + whole(rd)) / 44.1, pre_cap);
        self.feedback.to(q.feedback, n, now);
        self.feedback_on = q.feedback != 0.0 || self.feedback.v != 0.0;
        for s in 0..2 {
            for k in 0..OUT_TAPS {
                let w = f.out_line[s][k];
                let side = if w < 2 { s } else { 1 - s };
                let len = if w & 1 != 0 { self.d_line2[side] } else { self.d_line1[side] };
                self.d_out[s][k] = math::lround(f.out_frac[s][k] * len as f64).max(1) as usize;
                self.out_src[s][k] = 2 * side + (w & 1);
            }
        }
        self.quiet = first.max((self.d_feed + self.d_line1[0] + self.d_line1[1]) as f64 / rate);
        let pass = 0.5
            * (self.d_ap_a[0] + self.d_line1[0] + self.d_ap_b[0] + self.d_line2[0] + self.d_ap_a[1] + self.d_line1[1] + self.d_ap_b[1] + self.d_line2[1])
                as f64
            / rate;
        let t = q.time.clamp(0.3, 30.0) * f.time_scale;
        let lg = -3.0 * pass / t;
        let hz = damp_hz(f.damp_a + f.damp_b * q.high_damp.clamp(0.1, 1.0), lg);
        let shelf_db = 20.0 * lg * (1.0 / f.shelf_ratio - 1.0);
        let at1k = (if hz > 0.0 { low_pass_mag(hz, 1000.0) } else { 1.0 }) * low_shelf_mag(f.shelf_hz, shelf_db, 1000.0);
        let g = (math::powf(10.0, lg) / at1k).min(0.995 / math::powf(10.0, shelf_db / 20.0).max(1.0));
        self.loop_gain.to(g, n, now);
        let b = math::round(q.balance).clamp(-63.0, 63.0);
        self.er_g.to(f.er_level * ((63.0 - b) / 63.0).min(1.0), n, now);
        self.rev_g.to(f.rev_level * ((63.0 + b) / 63.0).min(1.0), n, now);
        self.mix.to(math::round(q.diffusion).clamp(0.0, 10.0) / 10.0, n, now);
        self.in_g.to(f.in_ap_at_4 * math::round(q.density).clamp(0.0, 4.0) / 4.0, n, now);
        self.level.to(math::powf(10.0, f.level_db / 20.0), n, now);
        self.cross_g.to(f.cross, n, now);
        // measured on the reference at 14 settings, on the hall and the stage: within 0.001 of this law
        let bal = ms_balance(math::round(q.mix).clamp(-63.0, 63.0));
        self.dry_g.to(bal.dry, n, now);
        self.wet_g.to(bal.wet, n, now);
        self.hp_on = q.hpf > 20.5;
        self.lp_on = q.lpf < 19999.5;
        for s in 0..2 {
            self.hp[s].high_pass(q.hpf, rate, n, now);
            self.damp[s].low_pass(hz, rate, n, now);
            self.shelf[s].low_shelf(f.shelf_hz, shelf_db, rate, n, now);
            self.out_lp[s].low_pass(q.lpf, rate, n, now);
        }
    }
    pub(crate) fn process(&mut self, m: &mut [f32], l: &mut [f32], r: &mut [f32]) {
        let frames = l.len() as i32;
        let k = self.ramping.min(frames);
        if k > 0 {
            self.run::<true, true>(m, l, r, 0, k as usize);
        }
        let from = k.max(0) as usize;
        if from < l.len() {
            if self.dry_g.v == 0.0 && self.wet_g.v == 1.0 {
                self.run::<false, false>(m, l, r, from, frames as usize);
            } else {
                self.run::<false, true>(m, l, r, from, frames as usize);
            }
        }
        self.ramping -= k;
    }
    #[inline]
    fn at<const RAMP: bool>(r: &mut Ramp) -> f64 {
        if RAMP {
            r.next()
        } else {
            r.v
        }
    }
    fn run<const RAMP: bool, const DRY: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32], from: usize, to: usize) {
        let f = self.fit;
        let mut take_side = |s: usize| {
            (
                LineBuf::take(self.pre[s], &mut m),
                LineBuf::take(self.er_ap[s], &mut m),
                LineBuf::take(self.in_ap[s], &mut m),
                LineBuf::take(self.ap_a[s], &mut m),
                LineBuf::take(self.line1[s], &mut m),
                LineBuf::take(self.ap_b[s], &mut m),
                LineBuf::take(self.line2[s], &mut m),
            )
        };
        let (p0, era0, ina0, apa0, l10, apb0, l20) = take_side(0);
        let (p1, era1, ina1, apa1, l11, apb1, l21) = take_side(1);
        let mut pre = [p0, p1];
        let mut er_ap = [era0, era1];
        let mut in_ap = [ina0, ina1];
        let mut ap_a = [apa0, apa1];
        let mut line1 = [l10, l11];
        let mut ap_b = [apb0, apb1];
        let mut line2 = [l20, l21];
        let d_loop = self.d_loop;
        let (d_er, d_er_ap, d_feed, d_in_ap, d_ap_a, d_line1, d_ap_b, d_line2, d_out, out_src) =
            (self.d_er, self.d_er_ap, self.d_feed, self.d_in_ap, self.d_ap_a, self.d_line1, self.d_ap_b, self.d_line2, self.d_out, self.out_src);
        for s in 0..2 {
            assert!(d_feed >= 1 && d_feed < pre[s].buf.len());
            assert!(d_loop >= 1 && d_loop < pre[s].buf.len());
            for k in 0..ER_TAPS {
                let src = f.er_from[s][k];
                assert!(src < 2 && d_er[s][k] >= 1 && d_er[s][k] < pre[src].buf.len());
            }
            assert!(d_er_ap[s] >= 1 && d_er_ap[s] < er_ap[s].buf.len());
            assert!(d_in_ap[s] >= 1 && d_in_ap[s] < in_ap[s].buf.len());
            assert!(d_ap_a[s] >= 1 && d_ap_a[s] < ap_a[s].buf.len());
            assert!(d_line1[s] >= 1 && d_line1[s] < line1[s].buf.len());
            assert!(d_ap_b[s] >= 1 && d_ap_b[s] < ap_b[s].buf.len());
            assert!(d_line2[s] >= 1 && d_line2[s] < line2[s].buf.len());
        }
        let tap_lens = [line1[0].buf.len(), line2[0].buf.len(), line1[1].buf.len(), line2[1].buf.len()];
        for s in 0..2 {
            for k in 0..OUT_TAPS {
                let src = out_src[s][k];
                assert!(src < 4 && d_out[s][k] >= 1 && d_out[s][k] < tap_lens[src]);
            }
        }
        let (hp_on, lp_on, feedback_on) = (self.hp_on, self.lp_on, self.feedback_on);
        // SAFETY: Every delay `d` and source index used below was just asserted to be in bounds.
        unsafe {
            for (l_slot, r_slot) in left[from..to].iter_mut().zip(&mut right[from..to]) {
                let gl = Self::at::<RAMP>(&mut self.loop_gain);
                let eg = Self::at::<RAMP>(&mut self.er_g);
                let rg = Self::at::<RAMP>(&mut self.rev_g);
                let mx = Self::at::<RAMP>(&mut self.mix);
                let ig = Self::at::<RAMP>(&mut self.in_g);
                let lv = Self::at::<RAMP>(&mut self.level);
                let cg = Self::at::<RAMP>(&mut self.cross_g);
                let (dg, wg) = if DRY { (Self::at::<RAMP>(&mut self.dry_g), Self::at::<RAMP>(&mut self.wet_g)) } else { (0.0, 1.0) };
                let wet_only = !DRY || (dg == 0.0 && wg == 1.0);
                let input = [*l_slot as f64, *r_slot as f64];
                let mut x = input;
                for s in 0..2 {
                    let h = self.hp[s].run::<RAMP>(x[s]);
                    if hp_on {
                        x[s] = h;
                    }
                }
                if feedback_on {
                    let back = Self::at::<RAMP>(&mut self.feedback);
                    for s in 0..2 {
                        x[s] += back * pre[s].read_unchecked(d_loop);
                    }
                }
                let fl = pre[0].read_unchecked(d_feed);
                let fr = pre[1].read_unchecked(d_feed);
                let mid = 0.5 * (fl + fr);
                let side = 0.5 * f.spread * (fl - fr);
                let mut feed = [mid + side, mid - side];
                let mut er = [0.0; 2];
                for s in 0..2 {
                    let mut e = 0.0;
                    for k in 0..ER_TAPS {
                        e += f.er_gain[s][k] * pre.get_unchecked(f.er_from[s][k]).read_unchecked(d_er[s][k]);
                    }
                    let z = er_ap[s].read_unchecked(d_er_ap[s]);
                    let u = er_ap[s].allpass(0.6, e, z);
                    er[s] = mx * u + (1.0 - mx) * e;
                    let z = in_ap[s].read_unchecked(d_in_ap[s]);
                    feed[s] = in_ap[s].allpass(ig, feed[s], z);
                }
                pre[0].push(x[0]);
                pre[1].push(x[1]);
                let back = [line2[0].read_unchecked(d_line2[0]), line2[1].read_unchecked(d_line2[1])];
                for s in 0..2 {
                    let mut a = feed[s] + gl * back[1 - s];
                    let z = ap_a[s].read_unchecked(d_ap_a[s]);
                    a = ap_a[s].allpass(f.ap_a, a, z);
                    let mut b = line1[s].read_unchecked(d_line1[s]);
                    line1[s].push(a);
                    let d = self.damp[s].run::<RAMP>(b);
                    b = self.shelf[s].run::<RAMP>(d);
                    let z = ap_b[s].read_unchecked(d_ap_b[s]);
                    let c = ap_b[s].allpass(f.ap_b, b, z);
                    line2[s].push(c);
                }
                let taps = [&line1[0], &line2[0], &line1[1], &line2[1]];
                let mut t = [0.0; 2];
                for s in 0..2 {
                    for k in 0..OUT_TAPS {
                        t[s] += f.out_gain[s][k] * taps.get_unchecked(out_src[s][k]).read_unchecked(d_out[s][k]);
                    }
                }
                for (s, slot) in [(0, l_slot), (1, r_slot)] {
                    let mut y = eg * er[s] + rg * (t[s] - cg * t[1 - s]);
                    let lo = self.out_lp[s].run::<RAMP>(y);
                    if lp_on {
                        y = lo;
                    }
                    *slot = (if wet_only { lv * y } else { wg * (lv * y) + dg * input[s] }) as f32;
                }
            }
        }
        for s in 0..2 {
            self.pre[s].w = pre[s].w;
            self.er_ap[s].w = er_ap[s].w;
            self.in_ap[s].w = in_ap[s].w;
            self.ap_a[s].w = ap_a[s].w;
            self.line1[s].w = line1[s].w;
            self.ap_b[s].w = ap_b[s].w;
            self.line2[s].w = line2[s].w;
        }
    }
}

pub mod params {
    pub const TIME: usize = 0;
    pub const DIFFUSION: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const HPF: usize = 3;
    pub const LPF: usize = 4;
    pub const REVERB_DELAY: usize = 5;
    pub const DENSITY: usize = 6;
    pub const BALANCE: usize = 7;
    pub const HIGH_DAMP: usize = 8;
    pub const MIX: usize = 9;
    pub const COUNT: usize = 10;
    /// Hall B's alone, after the shared ones.
    pub const FEEDBACK: usize = 10;
}

pub trait TankMode {
    const FIT: &'static Fit;
    /// The feedback's gain per step of its parameter; a mode without the parameter has none.
    const FEEDBACK_STEP: Option<f64> = None;
}

pub struct TankReverb<M: TankMode> {
    core: Core,
    last: Option<Settings>,
    _mode: core::marker::PhantomData<M>,
}

impl<M: TankMode> TankReverb<M> {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let q = Settings {
            time: p[TIME] as f64,
            diffusion: p[DIFFUSION] as f64,
            initial_delay_ms: p[INITIAL_DELAY] as f64,
            hpf: p[HPF] as f64,
            lpf: p[LPF] as f64,
            reverb_delay_ms: p[REVERB_DELAY] as f64,
            density: round_f32(p[DENSITY]) as f64,
            balance: round_f32(p[BALANCE]) as f64,
            high_damp: p[HIGH_DAMP] as f64,
            mix: round_f32(p[MIX]) as f64,
            feedback: M::FEEDBACK_STEP.map_or(0.0, |step| step * (round_f32(p[FEEDBACK]) as f64).clamp(-63.0, 63.0)),
        };
        if self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        self.core.set(&q);
    }
}

impl<M: TankMode> Kernel for TankReverb<M> {
    const PARAMS: usize = params::COUNT + M::FEEDBACK_STEP.is_some() as usize;
    fn memory(rate: f64) -> usize {
        Core::memory(M::FIT, rate)
    }
    fn new(rate: f64) -> Self {
        TankReverb { core: Core::new(M::FIT, rate), last: None, _mode: core::marker::PhantomData }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.have = false;
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        self.core.process(memory, left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + self.core.quiet
    }
}

pub struct HallBMode;
impl TankMode for HallBMode {
    const FIT: &'static Fit = &HALL_B;
    // measured at 7 settings of either sign
    const FEEDBACK_STEP: Option<f64> = Some(516.0 / 32768.0);
}
pub struct StageAMode;
impl TankMode for StageAMode {
    const FIT: &'static Fit = &STAGE_A;
}
pub struct HallCMode;
impl TankMode for HallCMode {
    const FIT: &'static Fit = &HALL_C;
}

pub type HallB = TankReverb<HallBMode>;
pub type StageA = TankReverb<StageAMode>;
pub type HallC = TankReverb<HallCMode>;
