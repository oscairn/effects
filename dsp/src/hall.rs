// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hall A (C++: effects/HallReverb.h, recalibrated since on the reference's whole decay curves), a hall reverb on the
//! reference's structure. Per side:
//!  - the input passes a first-order HPF, a first-order low shelf (corner 800 Hz, gain 10 x low ratio - 10 dB, held at
//!    +2 dB) and a first-order low-pass set by the high ratio, so both ratios filter every part of the reverb once;
//!  - three all-passes diffuse it, and diffusion only crossfades the diffused and the plain signal;
//!  - one long line holds the initial delay, four early-reflection taps and three taps that feed the tank;
//!  - the tank is a loop through both sides: an all-pass, a line, a nested all-pass, a line, then the other side
//!    through a low shelf (low ratio) and a first-order low-pass (high ratio), times the loop gain;
//!  - the output is the early reflections plus taps of the tank's lines, through the LPF, times a level.
//!
//! Room size sets the delays, reverb time and room size the loop gain, the decay setting the first reflection's time
//! and the levels of the later reflections and the tank's feed; nothing is modulated. Every gain and coefficient ramps over
//! 2 ms after a change. Its twenty delay lines are the kernel's memory.
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// What is fitted to reference renders; values in between the measured points are interpolated.
pub struct Fit {
    pub time_at: [f64; 10],
    /// By time, then size: the reference's decay time shrinks less with the room at long reverb times.
    pub loop_gain: [[f64; 6]; 10],
    pub level_db: [f64; 10],
    pub size_at: [f64; 6],
    pub size_scale: [f64; 6],
    pub high_hz: [f64; 10],
    /// A factor on `high_hz` by size.
    pub high_scale: [f64; 6],
    pub low_at: [f64; 5],
    pub loop_shelf_db: [f64; 5],
    pub ap_gain: [f64; 4],
    pub er_gain: [[f64; 4]; 2],
    pub er_fixed_ms: [[f64; 4]; 2],
    pub er_scaled_ms: [[f64; 4]; 2],
    pub decay_at: [f64; 5],
    pub decay_shift_ms: [f64; 5],
    pub decay_db: [f64; 5],
    pub er_level: f64,
    pub first_tap: [f64; 10],
    pub line_scale: [f64; 6],
    pub tank_ap_scale: [f64; 6],
    pub in_high_hz: [f64; 10],
    /// The tank's feed by the decay setting.
    pub tank_db: [f64; 5],
    /// Makes up what the diffusion crossfade loses halfway, where its two sides are partly uncorrelated.
    pub half_diffused_db: f64,
}

pub const FITTED: Fit = Fit {
    time_at: [0.3, 1.1, 1.9, 2.7, 3.5, 4.3, 5.5, 9.5, 13.5, 18.0],
    loop_gain: [
        [0.00019084, 0.0017402, 0.00019692, 0.00076414, 0.00099038, 0.00062073],
        [0.07263, 0.073129, 0.067299, 0.062613, 0.072181, 0.068895],
        [0.23148, 0.23649, 0.24102, 0.24522, 0.25657, 0.25972],
        [0.31383, 0.34633, 0.36395, 0.37692, 0.38157, 0.39272],
        [0.45843, 0.45377, 0.43528, 0.44802, 0.4671, 0.46406],
        [0.65583, 0.59274, 0.57201, 0.54749, 0.53831, 0.54996],
        [0.68324, 0.63145, 0.61292, 0.61466, 0.5947, 0.59252],
        [0.74215, 0.68921, 0.66764, 0.64613, 0.64938, 0.65227],
        [0.76503, 0.72674, 0.70821, 0.71326, 0.7118, 0.72069],
        [0.86424, 0.79563, 0.79003, 0.79968, 0.80469, 0.80295],
    ],
    level_db: [-7.6727, -6.402, -5.5836, -5.4146, -4.8264, -4.5433, -4.7214, -4.3061, -4.0737, -3.8416],
    size_at: [0.0, 8.0, 15.0, 22.0, 29.0, 31.0],
    size_scale: [0.2021, 0.408, 0.5778, 0.7879, 0.9687, 1.012],
    high_hz: [2014.2, 2603.3, 3045.4, 3846.2, 4694.9, 5082.4, 5614.3, 6344.3, 15510.0, 0.0],
    high_scale: [1.1539, 1.0179, 0.97121, 0.81289, 0.80429, 0.80661],
    low_at: [0.1, 0.4, 0.7, 1.0, 1.4],
    loop_shelf_db: [-1.2913, -1.076, -0.49638, 0.61053, 1.4367],
    ap_gain: [0.57987, 0.21067, 0.30457, 0.32766],
    er_gain: [[-0.11854, 0.42274, -0.077687, -0.63877], [-0.13615, 0.59893, -0.13746, 2.0373]],
    er_fixed_ms: [[17.33, 11.8, 23.5, 21.8], [19.96, 19.5, 16.7, 21.7]],
    er_scaled_ms: [[29.7, 68.0, 64.5, 93.9], [68.5, 78.5, 98.0, 104.9]],
    decay_at: [0.0, 16.0, 32.0, 55.0, 63.0],
    decay_shift_ms: [-56.72, -44.46, -32.41, 0.0, 34.33],
    decay_db: [0.021522, -0.3891, -0.27437, -10.344, -8.0463],
    er_level: 0.87969,
    first_tap: [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    line_scale: [0.2431, 0.41667, 0.60199, 0.78495, 0.92906, 0.97517],
    tank_ap_scale: [0.22654, 0.42159, 0.60655, 0.80917, 0.99909, 1.067],
    in_high_hz: [1000.0, 1402.0, 1803.0, 2201.0, 2806.0, 3208.0, 3611.0, 4013.0, 10088.0, 0.0],
    tank_db: [-2.4703, -1.2948, 0.025244, 2.7557, 2.7614],
    half_diffused_db: 2.356,
};

// This design's delays (s) at size scale 1, per side.
const DIFFUSER_S: [[f64; 3]; 2] = [[0.0033, 0.0051, 0.0079], [0.0037, 0.0057, 0.0089]];
const FEED_S: [[f64; 3]; 2] = [[0.021331, 0.030331, 0.0447], [0.024169, 0.039768, 0.04455]];
const FEED_SHAPE: [f64; 3] = [1.0414, -0.20672, 2.217];
const ER_AP_S: [f64; 2] = [0.0071, 0.0083];
const TANK_AP_S: [f64; 2] = [0.0311, 0.0373];
const TANK_LINE1_S: [f64; 2] = [0.14388, 0.14102];
const NEST_OUTER_S: [f64; 2] = [0.0527, 0.0479];
const NEST_INNER_S: [f64; 2] = [0.0131, 0.0157];
const TANK_LINE2_S: [f64; 2] = [0.12733, 0.13305];
// Output taps: fractions of the own side's first and second line, and of the other side's second.
const OUT_TAP: [f64; 3] = [0.2307, 0.38649, 0.90565];
const OUT_GAIN: [f64; 4] = [0.28094, -0.53395, 0.46869, -0.27174];
const OUT_FRAC_1B: f64 = 0.76315;
const MAX_INITIAL_S: f64 = 0.2;
const MAX_SHIFT_S: f64 = 0.0345;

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
fn max_of(v: &[f64]) -> f64 {
    v.iter().copied().fold(v[0], f64::max)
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
    step: f64,
    left: i32,
}
impl Ramp {
    pub(crate) fn to(&mut self, t: f64, n: i32, now: bool) {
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
            self.v += self.step;
            self.left -= 1;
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
        let n = n.min(self.left);
        self.v += self.step * n as f64;
        self.left -= n;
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

/// The parameters, as the reverb reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub time: f64,
    pub diffusion: f64,
    pub initial_delay_ms: f64,
    pub hpf: f64,
    pub lpf: f64,
    pub size: f64,
    pub high_ratio: f64,
    pub low_ratio: f64,
    pub decay: f64,
}

fn samples(s: f64, rate: f64) -> usize {
    math::ceil(s * rate) as usize + 1
}

/// The lines' capacities (samples) per side, in the order: input, three diffusers, early all-pass, tank all-pass,
/// tank line 1, nested outer, nested inner, tank line 2.
fn capacities(f: &Fit, rate: f64) -> [usize; 20] {
    let m = max_of(&f.size_scale);
    let ml = max_of(&f.line_scale);
    let ma = max_of(&f.tank_ap_scale);
    let mut er_max = 0.0f64;
    for s in 0..2 {
        for k in 0..4 {
            er_max = er_max.max((f.er_fixed_ms[s][k] + f.er_scaled_ms[s][k] * m) / 1000.0);
        }
    }
    let mut feed_max = 0.0f64;
    for s in 0..2 {
        for v in FEED_S[s] {
            feed_max = feed_max.max((f.er_fixed_ms[s][0] + f.er_scaled_ms[s][0] * m) / 1000.0 + v * m);
        }
    }
    let mut c = [0; 20];
    let mut i = 0;
    let mut put = |v: usize| {
        c[i] = v;
        i += 1;
    };
    for s in 0..2 {
        put(samples(MAX_INITIAL_S + MAX_SHIFT_S + er_max.max(feed_max), rate));
        for k in 0..3 {
            put(samples(DIFFUSER_S[s][k] * m, rate));
        }
        put(samples(ER_AP_S[s] * m, rate));
        put(samples(TANK_AP_S[s] * ma, rate));
        put(samples(TANK_LINE1_S[s] * ml, rate));
        put(samples(NEST_OUTER_S[s] * ma, rate));
        put(samples(NEST_INNER_S[s] * ma, rate));
        put(samples(TANK_LINE2_S[s] * ml, rate));
    }
    c
}

/// A side's lines.
#[derive(Clone, Copy, Debug, Default)]
struct Side {
    input: Line,
    diff: [Line; 3],
    er_ap: Line,
    tank_ap: Line,
    line1: Line,
    outer: Line,
    inner: Line,
    line2: Line,
}
impl Side {
    #[allow(clippy::type_complexity)]
    #[inline(always)]
    fn take<'a>(&self, m: &mut &'a mut [f32]) -> (LineBuf<'a>, [LineBuf<'a>; 3], LineBuf<'a>, LineBuf<'a>, LineBuf<'a>, LineBuf<'a>, LineBuf<'a>, LineBuf<'a>) {
        (
            LineBuf::take(self.input, m),
            [LineBuf::take(self.diff[0], m), LineBuf::take(self.diff[1], m), LineBuf::take(self.diff[2], m)],
            LineBuf::take(self.er_ap, m),
            LineBuf::take(self.tank_ap, m),
            LineBuf::take(self.line1, m),
            LineBuf::take(self.outer, m),
            LineBuf::take(self.inner, m),
            LineBuf::take(self.line2, m),
        )
    }
}

/// The reverb itself.
pub struct Core {
    rate: f64,
    fade_len: i32,
    side: [Side; 2],
    hp: [FirstOrder; 2],
    shelf: [FirstOrder; 2],
    pre: [FirstOrder; 2],
    lp1: [FirstOrder; 2],
    loop_shelf: [FirstOrder; 2],
    out_lp: [FirstOrder; 2],
    loop_gain: Ramp,
    level: Ramp,
    er_gain: [[Ramp; 4]; 2],
    mix: Ramp,
    d_diff: [[usize; 3]; 2],
    d_er: [[usize; 4]; 2],
    d_feed: [[usize; 3]; 2],
    d_er_ap: [usize; 2],
    d_tank_ap: [usize; 2],
    d_line1: [usize; 2],
    d_outer: [usize; 2],
    d_inner: [usize; 2],
    d_line2: [usize; 2],
    d_out: [[usize; 4]; 2],
    hp_on: bool,
    lp_on: bool,
    have: bool,
    onset: f64,
    feed: [Ramp; 3],
    ramping: i32,
}

impl Core {
    /// f32 of memory at a rate: every line, each one longer than its capacity.
    pub fn memory(rate: f64) -> usize {
        capacities(&FITTED, rate).iter().map(|&c| 2.max(c + 1)).sum()
    }
    pub fn new(rate: f64) -> Core {
        let c = capacities(&FITTED, rate);
        let next = |i: usize| Line { len: 2.max(c[i] + 1), w: 0 };
        let mut side = [Side::default(); 2];
        let mut i = 0;
        for s in &mut side {
            s.input = next(i);
            for k in 0..3 {
                s.diff[k] = next(i + 1 + k);
            }
            s.er_ap = next(i + 4);
            s.tank_ap = next(i + 5);
            s.line1 = next(i + 6);
            s.outer = next(i + 7);
            s.inner = next(i + 8);
            s.line2 = next(i + 9);
            i += 10;
        }
        Core {
            rate,
            fade_len: (math::lround(0.002 * rate) as i32).max(1),
            side,
            hp: Default::default(),
            shelf: Default::default(),
            pre: Default::default(),
            lp1: Default::default(),
            loop_shelf: Default::default(),
            out_lp: Default::default(),
            loop_gain: Ramp::default(),
            level: Ramp::default(),
            er_gain: Default::default(),
            mix: Ramp::default(),
            d_diff: [[1; 3]; 2],
            d_er: [[1; 4]; 2],
            d_feed: [[1; 3]; 2],
            d_er_ap: [1; 2],
            d_tank_ap: [1; 2],
            d_line1: [1; 2],
            d_outer: [1; 2],
            d_inner: [1; 2],
            d_line2: [1; 2],
            d_out: [[1; 4]; 2],
            hp_on: false,
            lp_on: false,
            have: false,
            onset: 0.0,
            feed: Default::default(),
            ramping: 0,
        }
    }
    pub fn clear(&mut self, m: &mut [f32]) {
        let total = Core::memory(self.rate);
        m[..total].fill(0.0);
        for s in &mut self.side {
            for l in [&mut s.input, &mut s.er_ap, &mut s.tank_ap, &mut s.line1, &mut s.outer, &mut s.inner, &mut s.line2] {
                l.w = 0;
            }
            for d in &mut s.diff {
                d.w = 0;
            }
        }
        for s in 0..2 {
            for f in [&mut self.hp[s], &mut self.shelf[s], &mut self.pre[s], &mut self.lp1[s], &mut self.loop_shelf[s], &mut self.out_lp[s]] {
                f.clear();
            }
        }
    }
    pub fn set(&mut self, q: &Settings) {
        let f = &FITTED;
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let size = q.size.clamp(0.0, 31.0);
        let s_er = interp(&f.size_at, &f.size_scale, size);
        let s_line = interp(&f.size_at, &f.line_scale, size);
        let s_ap = interp(&f.size_at, &f.tank_ap_scale, size);
        let rate = self.rate;
        // delays keep their 44.1 kHz length in seconds at other rates
        let d = |s: f64, cap: usize| math::lround(math::round(s * 44100.0) / 44100.0 * rate).clamp(1, cap as i64) as usize;
        let shift = interp(&f.decay_at, &f.decay_shift_ms, q.decay) / 1000.0;
        let base = q.initial_delay_ms / 1000.0 + shift;
        for s in 0..2 {
            let sd = &self.side[s];
            let cap = sd.input.cap();
            for k in 0..4 {
                self.d_er[s][k] = d(base + (f.er_fixed_ms[s][k] + f.er_scaled_ms[s][k] * s_er) / 1000.0, cap);
            }
            // the tank's feed starts after the first early reflection, so that reflection is the onset
            for k in 0..3 {
                self.d_diff[s][k] = d(DIFFUSER_S[s][k] * s_er, sd.diff[k].cap());
                self.d_feed[s][k] = d(base + (f.er_fixed_ms[s][0] + f.er_scaled_ms[s][0] * s_er) / 1000.0 + FEED_S[s][k] * s_er, cap);
            }
            self.d_er_ap[s] = d(ER_AP_S[s] * s_er, sd.er_ap.cap());
            self.d_tank_ap[s] = d(TANK_AP_S[s] * s_ap, sd.tank_ap.cap());
            self.d_line1[s] = d(TANK_LINE1_S[s] * s_line, sd.line1.cap());
            self.d_outer[s] = d(NEST_OUTER_S[s] * s_ap, sd.outer.cap());
            self.d_inner[s] = d(NEST_INNER_S[s] * s_ap, sd.inner.cap());
            self.d_line2[s] = d(TANK_LINE2_S[s] * s_line, sd.line2.cap());
        }
        for s in 0..2 {
            // after both sides' lines: the last tap reads the other side
            let tap = |x: f64| math::lround(x).max(1) as usize;
            self.d_out[s][0] = tap(OUT_TAP[0] * self.d_line1[s] as f64);
            self.d_out[s][1] = tap(OUT_FRAC_1B * self.d_line1[s] as f64);
            self.d_out[s][2] = tap(OUT_TAP[1] * self.d_line2[s] as f64);
            self.d_out[s][3] = tap(OUT_TAP[2] * self.d_line2[1 - s] as f64);
        }
        self.onset = self.d_er[0][0] as f64 / rate;
        let t = q.time;
        let loop_shelf_db = interp(&f.low_at, &f.loop_shelf_db, q.low_ratio);
        let by_time: [f64; 10] = core::array::from_fn(|i| interp(&f.size_at, &f.loop_gain[i], size));
        // the shelf's boost counts towards the loop's gain, which stays below 1
        let most = 0.97 * math::powf(10.0, -loop_shelf_db.max(0.0) / 20.0);
        self.loop_gain.to(interp(&f.time_at, &by_time, t).min(most), n, now);
        let mix = math::round(q.diffusion).clamp(0.0, 10.0) / 10.0;
        let level_db = interp(&f.time_at, &f.level_db, t) + 4.0 * mix * (1.0 - mix) * f.half_diffused_db;
        self.level.to(math::powf(10.0, level_db / 20.0), n, now);
        let feed = math::powf(10.0, interp(&f.decay_at, &f.tank_db, q.decay) / 20.0);
        for k in 0..3 {
            self.feed[k].to(FEED_SHAPE[k] * feed, n, now);
        }
        let dk = math::powf(10.0, interp(&f.decay_at, &f.decay_db, q.decay) / 20.0);
        let first = interp(&f.time_at, &f.first_tap, t);
        for s in 0..2 {
            for k in 0..4 {
                let g = f.er_level * f.er_gain[s][k] * (if k >= 2 { dk } else { 1.0 }) * (if k == 0 { first } else { 1.0 });
                self.er_gain[s][k].to(g, n, now);
            }
        }
        self.mix.to(mix, n, now);
        let h = (math::lround(q.high_ratio * 10.0).clamp(1, 10) - 1) as usize;
        let in_shelf = (10.0 * q.low_ratio - 10.0).min(2.0);
        let high_hz = f.high_hz[h] * interp(&f.size_at, &f.high_scale, size);
        self.hp_on = q.hpf > 20.5;
        self.lp_on = q.lpf < 19999.5;
        for s in 0..2 {
            self.hp[s].high_pass(q.hpf, rate, n, now);
            // 800 Hz is the shelf's corner nearer DC, for a cut and a boost alike
            self.shelf[s].low_shelf(800.0 * math::powf(10.0, in_shelf.abs() / 40.0), in_shelf, rate, n, now);
            self.pre[s].low_pass(f.in_high_hz[h], rate, n, now);
            self.lp1[s].low_pass(high_hz, rate, n, now);
            self.loop_shelf[s].low_shelf(800.0, loop_shelf_db, rate, n, now);
            self.out_lp[s].low_pass(q.lpf, rate, n, now);
        }
    }

    pub fn process(&mut self, m: &mut [f32], l: &mut [f32], r: &mut [f32]) {
        // while a change ramps every gain and coefficient steps per sample; after that they are read as they stand
        let frames = l.len() as i32;
        let k = self.ramping.min(frames);
        if k > 0 {
            self.run::<true>(m, l, r, 0, k as usize);
        }
        let from = k.max(0) as usize;
        if from < l.len() {
            self.run::<false>(m, l, r, from, frames as usize);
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

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32], from: usize, to: usize) {
        let ap = FITTED.ap_gain;
        let (in0, d0, era0, ta0, l10, o0, i0, l20) = self.side[0].take(&mut m);
        let (in1, d1, era1, ta1, l11, o1, i1, l21) = self.side[1].take(&mut m);
        let mut s_input = [in0, in1];
        let mut s_diff = [d0, d1];
        let mut s_er_ap = [era0, era1];
        let mut s_tank_ap = [ta0, ta1];
        let mut s_line1 = [l10, l11];
        let mut s_outer = [o0, o1];
        let mut s_inner = [i0, i1];
        let mut s_line2 = [l20, l21];
        let (d_diff, d_er, d_feed, d_er_ap, d_tank_ap, d_line1, d_outer, d_inner, d_line2, d_out) =
            (self.d_diff, self.d_er, self.d_feed, self.d_er_ap, self.d_tank_ap, self.d_line1, self.d_outer, self.d_inner, self.d_line2, self.d_out);
        for s in 0..2 {
            let in_len = s_input[s].buf.len();
            for k in 0..4 {
                assert!(d_er[s][k] >= 1 && d_er[s][k] < in_len);
            }
            for k in 0..3 {
                assert!(d_feed[s][k] >= 1 && d_feed[s][k] < in_len);
                assert!(d_diff[s][k] >= 1 && d_diff[s][k] < s_diff[s][k].buf.len());
            }
            assert!(d_er_ap[s] >= 1 && d_er_ap[s] < s_er_ap[s].buf.len());
            assert!(d_tank_ap[s] >= 1 && d_tank_ap[s] < s_tank_ap[s].buf.len());
            assert!(d_line1[s] >= 1 && d_line1[s] < s_line1[s].buf.len());
            assert!(d_outer[s] >= 1 && d_outer[s] < s_outer[s].buf.len());
            assert!(d_inner[s] >= 1 && d_inner[s] < s_inner[s].buf.len());
            assert!(d_line2[s] >= 1 && d_line2[s] < s_line2[s].buf.len());
            assert!(d_out[s][0] >= 1 && d_out[s][0] < s_line1[s].buf.len());
            assert!(d_out[s][1] >= 1 && d_out[s][1] < s_line1[s].buf.len());
            assert!(d_out[s][2] >= 1 && d_out[s][2] < s_line2[s].buf.len());
            assert!(d_out[s][3] >= 1 && d_out[s][3] < s_line2[1 - s].buf.len());
        }
        let (hp_on, lp_on) = (self.hp_on, self.lp_on);
        // SAFETY: Every delay `d` used below was just asserted to satisfy `1 <= d < buf.len()` for its line.
        unsafe {
            for (l_slot, r_slot) in left[from..to].iter_mut().zip(&mut right[from..to]) {
                let input = [*l_slot as f64, *r_slot as f64];
                let fb = Self::at::<RAMP>(&mut self.loop_gain);
                let lv = Self::at::<RAMP>(&mut self.level);
                let mx = Self::at::<RAMP>(&mut self.mix);
                let fd = [Self::at::<RAMP>(&mut self.feed[0]), Self::at::<RAMP>(&mut self.feed[1]), Self::at::<RAMP>(&mut self.feed[2])];
                let mut eg = [[0.0; 4]; 2];
                for s in 0..2 {
                    for k in 0..4 {
                        eg[s][k] = Self::at::<RAMP>(&mut self.er_gain[s][k]);
                    }
                }
                let back = [s_line2[0].read_unchecked(d_line2[0]), s_line2[1].read_unchecked(d_line2[1])];
                let mut out = [0.0; 2];
                for s in 0..2 {
                    let mut x = input[s];
                    x = self.hp[s].run::<RAMP>(x);
                    if !hp_on {
                        x = input[s];
                    }
                    let y = self.shelf[s].run::<RAMP>(x);
                    x = self.pre[s].run::<RAMP>(y);
                    let mut u = x;
                    for k in 0..3 {
                        let z = s_diff[s][k].read_unchecked(d_diff[s][k]);
                        u = s_diff[s][k].allpass(ap[0], u, z);
                    }
                    let v = madd(mx, u, (1.0 - mx) * x);
                    let mut er = 0.0;
                    let mut feed = 0.0;
                    for k in 0..4 {
                        er = madd(eg[s][k], s_input[s].read_unchecked(d_er[s][k]), er);
                    }
                    for k in 0..3 {
                        feed = madd(fd[k], s_input[s].read_unchecked(d_feed[s][k]), feed);
                    }
                    s_input[s].push(v);
                    let z = s_er_ap[s].read_unchecked(d_er_ap[s]);
                    er = s_er_ap[s].allpass(0.5, er, z);
                    // the tank: this side's half of the loop; its filters act on what recirculates only
                    let shelved = self.loop_shelf[s].run::<RAMP>(back[1 - s]);
                    let mut a = madd(fb, self.lp1[s].run::<RAMP>(shelved), feed);
                    let z = s_tank_ap[s].read_unchecked(d_tank_ap[s]);
                    a = s_tank_ap[s].allpass(ap[1], a, z);
                    let b = s_line1[s].read_unchecked(d_line1[s]);
                    s_line1[s].push(a);
                    let zi = s_inner[s].read_unchecked(d_inner[s]);
                    let xo = s_outer[s].read_unchecked(d_outer[s]);
                    let zo = s_inner[s].allpass(ap[3], xo, zi);
                    let c = s_outer[s].allpass(ap[2], b, zo);
                    s_line2[s].push(c);
                    out[s] = er
                        + OUT_GAIN[0] * s_line1[s].read_unchecked(d_out[s][0])
                        + OUT_GAIN[1] * s_line1[s].read_unchecked(d_out[s][1])
                        + OUT_GAIN[2] * s_line2[s].read_unchecked(d_out[s][2])
                        + OUT_GAIN[3] * s_line2[1 - s].read_unchecked(d_out[s][3]);
                }
                for (s, slot) in [(0, l_slot), (1, r_slot)] {
                    let mut y = out[s];
                    let lo = self.out_lp[s].run::<RAMP>(y);
                    if lp_on {
                        y = madd(0.4, y, 0.6 * lo);
                    }
                    *slot = (lv * y) as f32;
                }
            }
        }
        for s in 0..2 {
            let sd = &mut self.side[s];
            sd.input.w = s_input[s].w;
            for k in 0..3 {
                sd.diff[k].w = s_diff[s][k].w;
            }
            sd.er_ap.w = s_er_ap[s].w;
            sd.tank_ap.w = s_tank_ap[s].w;
            sd.line1.w = s_line1[s].w;
            sd.outer.w = s_outer[s].w;
            sd.inner.w = s_inner[s].w;
            sd.line2.w = s_line2[s].w;
        }
    }
}

/// Hall A as a kernel: its parameters, in the C++ effect's order.
pub struct HallReverb {
    core: Core,
    last: Option<Settings>,
}
pub mod params {
    pub const TIME: usize = 0;
    pub const DIFFUSION: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const HPF: usize = 3;
    pub const LPF: usize = 4;
    pub const ROOM_SIZE: usize = 5;
    pub const HIGH_RATIO: usize = 6;
    pub const LOW_RATIO: usize = 7;
    pub const DECAY: usize = 8;
    pub const COUNT: usize = 9;
}

impl HallReverb {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let q = Settings {
            time: p[TIME] as f64,
            diffusion: p[DIFFUSION] as f64,
            initial_delay_ms: p[INITIAL_DELAY] as f64,
            hpf: p[HPF] as f64,
            lpf: p[LPF] as f64,
            size: round_f32(p[ROOM_SIZE]) as f64,
            high_ratio: p[HIGH_RATIO] as f64,
            low_ratio: p[LOW_RATIO] as f64,
            decay: round_f32(p[DECAY]) as f64,
        };
        if self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        self.core.set(&q);
    }
}

/// C's roundf: halves away from zero.
pub(crate) fn round_f32(x: f32) -> f32 {
    math::round(x as f64) as f32
}

impl Kernel for HallReverb {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        Core::memory(rate)
    }
    fn new(rate: f64) -> Self {
        HallReverb { core: Core::new(rate), last: None }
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
        0.1 + self.core.onset
    }
}
