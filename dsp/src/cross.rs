// SPDX-License-Identifier: AGPL-3.0-or-later
//! The cross delay family (C++: effects/TempoCrossDelay.h). Laws fitted to reference renders at 44.1 kHz:
//!  - two lines: A takes the left input and plays on the right after its time (L>R), B takes the right input and
//!    plays on the left (R>L); each line's output feeds the other back through the feedback gain v x 516 / 32768;
//!  - input L feeds A only, R feeds B only, L&R both; L Mode 2 feeds A only and sends A's output into B at unity
//!    and B's into A at fb |v| / 63 (R Mode 2 the mirror);
//!  - a line's length is the family's time law ([`tenths_samples`]) of its time, kept in seconds at other rates (an
//!    all-pass interpolator for the fraction, so repeats keep their level);
//!  - high damping is a two-tap filter in the feedback paths only, at other rates a 65-tap linear-phase filter
//!    fitted to its magnitude, its delay taken off the lines;
//!  - after the dry/wet sum, a first-order low and high shelf on the whole output ([`OutputEq`]).
//!
//! [`CrossCore`] is that signal path; a [`CrossMode`] supplies its parameter indices, line times and buffer length.
use crate::eq::{self, Biquad, MatchedCascade};
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub const DESIGN_RATE: f64 = 44100.0;
/// The longest line any delay mode reaches: the cross delay's 1638.3 ms.
pub const MAX_LINE_MS: f64 = 1638.3;

/// The note values of the time parameters, in quarter notes.
pub const NOTE_BEATS: [f64; 20] =
    [1. / 12., 3. / 32., 1. / 8., 1. / 6., 3. / 16., 1. / 4., 1. / 3., 3. / 8., 1. / 2., 2. / 3., 3. / 4., 1., 4. / 3., 3. / 2., 2., 8. / 3., 3., 4., 5., 6.];

/// The family's time law: a time in tenths of a millisecond is floor(t x 18063 / 4096) samples at 44.1 kHz, at
/// least one.
pub fn tenths_samples(tenths: i64) -> i64 {
    if tenths < 1 {
        1
    } else {
        tenths * 18063 / 4096
    }
}

/// A line's length in seconds from a time in ms (0.1 to 1638.3, steps of 0.1).
pub fn ms_line_seconds(ms: f64) -> f64 {
    tenths_samples(math::lround(ms.clamp(0.1, MAX_LINE_MS) * 10.0)) as f64 / DESIGN_RATE
}

/// A note value at the tempo in tenths of a millisecond, cut to 0.1 ms.
pub fn note_tenths(note: i64, tempo: f64) -> i64 {
    math::floor(NOTE_BEATS[note.clamp(0, 19) as usize] * 600000.0 / tempo.clamp(20.0, 999.0) + 1e-6) as i64
}

/// Each line of the cross and stereo types holds less than this many samples (at 44.1 kHz).
pub const LINE_LIMIT: i64 = 131072;

/// While a line (the note plus its offset, in tenths of a ms) would reach `limit` samples, the note halves.
pub fn halved_note(mut note: i64, offset_tenths: i64, limit: i64) -> i64 {
    while note > 0 && tenths_samples(note + offset_tenths) >= limit {
        note /= 2;
    }
    note
}

/// Feedback v (-63..63) per crossing: v x 516 / 32768.
pub fn feedback_gain(v: f64) -> f64 {
    math::lround(v) as f64 * 516.0 / 32768.0
}
/// Mode 2's squared leg: the feedback times |v| / 63 on the same grid, cut toward zero.
pub fn mode2_gain(v: f64) -> f64 {
    let n = math::lround(v);
    (n.abs() * n * 516 / 63) as f64 / 32768.0
}
pub const MODE2_UNITY: f64 = 32767.0 / 32768.0;

/// High damping ratio (0.1 to 1.0) to the two-tap coefficient: g = 5 (1 - r) / 9.
pub fn damping_coefficient(ratio: f64) -> f64 {
    5.0 * (1.0 - ratio.clamp(0.1, 1.0)) / 9.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    pub dry: f64,
    pub wet: f64,
}
/// The ms types' dry/wet: the side being turned down falls with the square of its distance to the end, and the
/// other stays at unity.
pub fn ms_balance(v: f64) -> Balance {
    let d = if v > 0.0 { (63.0 - v) / 63.0 } else { 1.0 };
    let w = if v < 0.0 { (63.0 + v) / 63.0 } else { 1.0 };
    Balance { dry: d * d, wet: w * w }
}

/// The tempo types' dry/wet: cosine and sine of (pi / 2)(v + 63) / 126, an equal-power pair.
pub fn tempo_balance(v: f64) -> Balance {
    let x = ((v + 63.0) / 126.0).clamp(0.0, 1.0);
    Balance { dry: math::cos(PI / 2.0 * x), wet: math::sin(PI / 2.0 * x) }
}

/// A stereo/mono tempo line's length in 44.1 kHz samples.
pub fn stereo_line_samples(note_tenths: i64, offset_ms: f64) -> i64 {
    tenths_samples(note_tenths + math::lround(offset_ms * 10.0))
}

/// A tempo stereo note in tenths of a millisecond, halved while the longest offset would reach [`LINE_LIMIT`].
pub fn stereo_note(note: i64, tempo: f64, longest_offset_ms: f64) -> i64 {
    halved_note(note_tenths(note, tempo), math::lround(longest_offset_ms * 10.0), LINE_LIMIT)
}

/// A tempo cross line's length in seconds: the note at the tempo, halved while the line would reach
/// [`LINE_LIMIT`], plus the lag, by the family's time law.
pub fn line_seconds(note: i64, tempo: f64, lag_ms: f64) -> f64 {
    let lag = math::lround(lag_ms * 10.0);
    tenths_samples(halved_note(note_tenths(note, tempo), lag, LINE_LIMIT) + lag) as f64 / DESIGN_RATE
}

/// A reader of a delay line at a fractional length: the whole part from the buffer, the fraction (kept in [0.5, 1.5)
/// samples) by a first-order all-pass, which leaves every repeat's level unchanged.
#[derive(Clone, Copy, Debug)]
pub struct Tap {
    whole: usize,
    eta: f64,
    x1: f64,
    y1: f64,
    frac: bool,
}
impl Default for Tap {
    fn default() -> Self {
        Tap { whole: 1, eta: 0.0, x1: 0.0, y1: 0.0, frac: false }
    }
}
impl Tap {
    pub fn clear(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
    pub fn set_length(&mut self, samples: f64) {
        let mut samples = samples.max(1.0); // below a sample the all-pass's pole would leave the unit circle
        if (samples - math::round(samples)).abs() < 1e-6 {
            samples = math::round(samples); // whole samples (44.1 kHz) stay exact
        }
        self.frac = samples != math::floor(samples);
        if !self.frac {
            self.whole = (samples as i64).max(1) as usize;
            return;
        }
        self.whole = (math::floor(samples - 0.5) as i64).max(1) as usize;
        let d = samples - self.whole as f64;
        self.eta = (1.0 - d) / (1.0 + d);
    }
}

/// A delay line in the kernel's memory (from `off`, `len` frames), with its own reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct Line {
    pub(crate) off: usize,
    pub(crate) len: usize,
    pub(crate) w: usize,
    pub tap: Tap,
}
impl Line {
    pub(crate) fn clear(&mut self, memory: &mut [f32]) {
        memory[self.off..self.off + self.len].fill(0.0);
        self.tap.clear();
    }
    #[inline]
    fn read(&self, memory: &[f32], t: &Tap) -> f32 {
        let r = if self.w >= t.whole { self.w - t.whole } else { self.w + self.len - t.whole };
        memory[self.off + r]
    }
    #[inline]
    pub(crate) fn out_with(&self, memory: &[f32], t: &mut Tap) -> f64 {
        let x = self.read(memory, t) as f64;
        if !t.frac {
            return x;
        }
        let y = t.eta * (x - t.y1) + t.x1;
        t.x1 = x;
        t.y1 = y;
        y
    }
    #[inline]
    pub(crate) fn out(&mut self, memory: &[f32]) -> f64 {
        let mut t = self.tap;
        let y = self.out_with(memory, &mut t);
        self.tap = t;
        y
    }
    #[inline]
    pub(crate) fn write(&mut self, memory: &mut [f32], v: f32) {
        memory[self.off + self.w] = v;
        self.w += 1;
        if self.w == self.len {
            self.w = 0;
        }
    }
}

/// The feedback damping: at 44.1 kHz the fitted two-tap filter; elsewhere a linear-phase filter of 65 taps fitted
/// (least squares on the relative error, 0-20 kHz) to its magnitude, delay 32.
#[derive(Clone, Copy, Debug)]
pub struct Damping {
    h: [f64; MAX_K + 1],
    // Mirrored ring buffer of length DAMP_LEN so the symmetric FIR reads a contiguous slice without modulo.
    hist: [f64; 2 * DAMP_LEN],
    pub(crate) k: usize,
    at: usize,
    pub(crate) g: f64,
    two_tap: bool,
}
pub const MAX_K: usize = 32;
const DAMP_LEN: usize = 2 * MAX_K + 1;
impl Default for Damping {
    fn default() -> Self {
        Damping { h: [0.0; MAX_K + 1], hist: [0.0; 2 * DAMP_LEN], k: 0, at: 0, g: 0.0, two_tap: true }
    }
}
impl Damping {
    pub(crate) fn clear(&mut self) {
        self.hist = [0.0; 2 * DAMP_LEN];
        self.at = 0;
    }
    /// `other`'s design, without solving for it again.
    pub(crate) fn copy_design(&mut self, other: &Damping) {
        (self.h, self.k, self.g, self.two_tap) = (other.h, other.k, other.g, other.two_tap);
    }
    pub(crate) fn design(&mut self, coefficient: f64, rate: f64) {
        self.g = coefficient;
        self.two_tap = rate == DESIGN_RATE;
        if self.two_tap {
            self.k = 0;
            return;
        }
        let k_n = MAX_K;
        self.k = k_n;
        let g = self.g;
        const N_IN: usize = 160;
        const N_OUT: usize = 24;
        let target = |f: f64| {
            let w44 = 2.0 * PI * f.min(20000.0) / DESIGN_RATE;
            math::hypot(1.0 - g + g * math::cos(w44), g * math::sin(w44))
        };
        let edge = target(20000.0);
        let mut m = [[0.0f64; MAX_K + 2]; MAX_K + 1];
        for i in 0..N_IN + N_OUT {
            let f = if i < N_IN { 20000.0 * i as f64 / (N_IN - 1) as f64 } else { 20000.0 + (rate / 2.0 - 20000.0) * (i - N_IN + 1) as f64 / N_OUT as f64 };
            let t = target(f);
            let wt = if i < N_IN { 1.0 / t.max(1e-3) } else { 0.02 / edge };
            let mut row = [0.0f64; MAX_K + 1];
            row[0] = 1.0;
            for (k, x) in row.iter_mut().enumerate().skip(1) {
                *x = 2.0 * math::cos((k * 2) as f64 * PI * f / rate);
            }
            for r in 0..=k_n {
                for c in 0..=k_n {
                    m[r][c] += wt * wt * row[r] * row[c];
                }
                m[r][k_n + 1] += wt * wt * row[r] * t;
            }
        }
        for c in 0..=k_n {
            // Gaussian elimination, partial pivoting
            let mut p = c;
            for r in c + 1..=k_n {
                if m[r][c].abs() > m[p][c].abs() {
                    p = r;
                }
            }
            m.swap(c, p);
            for r in 0..=k_n {
                if r != c {
                    let q = m[r][c] / m[c][c];
                    for k in c..=k_n + 1 {
                        m[r][k] -= q * m[c][k];
                    }
                }
            }
        }
        for k in 0..=k_n {
            self.h[k] = m[k][k_n + 1] / m[k][k];
        }
    }
    #[inline]
    pub(crate) fn run(&mut self, x: f64) -> f64 {
        if self.two_tap {
            let y = (1.0 - self.g) * x + self.g * self.hist[0];
            self.hist[0] = x;
            return y;
        }
        let at = self.at;
        assert!(at < DAMP_LEN);
        self.hist[at] = x;
        self.hist[at + DAMP_LEN] = x;
        let center = at + DAMP_LEN - MAX_K;
        let lo = &self.hist[center - MAX_K..center];
        let hi = &self.hist[center + 1..center + 1 + MAX_K];
        let mut y = self.h[0] * self.hist[center];
        for ((&hk, &a), &b) in self.h[1..].iter().zip(lo.iter().rev()).zip(hi.iter()) {
            y += hk * (a + b);
        }
        self.at = if at + 1 == DAMP_LEN { 0 } else { at + 1 };
        y
    }
}

/// The output EQ of every delay mode: a first-order low shelf and a first-order high shelf, designed at 44.1 kHz,
/// in series on the whole output, dry and wet alike. At other rates they run their rate-matched replacement.
#[derive(Default)]
pub struct OutputEq {
    bands: [Biquad; 2],
    on: [bool; 2],
    matched: bool,
    cascade: MatchedCascade<2>,
}
impl OutputEq {
    pub(crate) fn prepare(&mut self, rate: f64) {
        self.cascade.prepare(rate);
    }
    pub(crate) fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset();
        }
        self.cascade.reset();
    }
    pub(crate) fn set(&mut self, low_hz: f64, low_db: f64, high_hz: f64, high_db: f64, rate: f64) {
        eq::first_order_shelf(&mut self.bands[0], low_hz, low_db, false);
        eq::first_order_shelf(&mut self.bands[1], high_hz, high_db, true);
        for k in 0..2 {
            let now = (if k == 1 { high_db } else { low_db }) != 0.0;
            if now && !self.on[k] {
                self.bands[k].reset();
            }
            self.on[k] = now;
        }
        self.matched = rate != eq::DESIGN_RATE;
        if self.matched {
            let [b0, b1] = &self.bands;
            self.cascade.set([self.on[0].then_some(b0), self.on[1].then_some(b1)]);
        }
    }
    /// No change of the EQ is still being worked on.
    pub(crate) fn settled(&self) -> bool {
        self.cascade.settled()
    }
    pub(crate) fn process(&mut self, l: &mut [f32; BLOCK], r: &mut [f32; BLOCK]) {
        if self.matched {
            return self.cascade.process(l, r, BLOCK, 1.0);
        }
        for k in 0..2 {
            if self.on[k] {
                for i in 0..BLOCK {
                    l[i] = self.bands[k].run(0, l[i]);
                    r[i] = self.bands[k].run(1, r[i]);
                }
            }
        }
    }
}

/// The input select parameter's choices.
pub const IN_L: i64 = 0;
pub const IN_R: i64 = 1;
pub const IN_LR: i64 = 2;
pub const IN_L_MODE2: i64 = 3;
pub const IN_R_MODE2: i64 = 4;

/// The loop and optional separate output tap lengths in seconds returned by [`CrossMode::lines`].
#[derive(Clone, Copy, Debug, Default)]
pub struct LineTimes {
    pub a: f64,
    pub b: f64,
    pub out_a: f64,
    pub out_b: f64,
}

/// What a mode of the cross delay family supplies.
pub trait CrossMode {
    const PARAMS: usize;
    const FEEDBACK: usize;
    const MIX: usize;
    const DAMPING: usize;
    /// The first of the four EQ parameters (low frequency and gain, high frequency and gain).
    const EQ: usize;
    /// The input-select parameter, or the fixed feed (`Err`) of a mode without one.
    const INPUT: Result<usize, i64>;
    /// When true, the two lines run side by side (A loops into itself and plays left, B right).
    const PARALLEL: bool = false;
    /// When true, each line is read for the output at its own tap (`out_a`, `out_b`).
    const OUTPUT_TAPS: bool = false;
    fn buffer_samples(rate: f64) -> usize;
    /// The two lines' lengths in seconds (and optional output tap lengths when `OUTPUT_TAPS` is true).
    fn lines(last: &[f32; MAX_PARAMS], tempo: f64, rate: f64) -> LineTimes;
    fn balance(v: f64) -> Balance;
}

/// The cross delay's signal path, shared by every mode.
pub struct CrossCore<M: CrossMode> {
    rate: f64,
    a: Line,
    b: Line,
    tap_a: Tap,
    tap_b: Tap,
    damp_a: Damping, // filters A's output on its way back into B (or A when parallel)
    damp_b: Damping,
    eq_out: OutputEq,
    in_delay: [[f64; 2]; MAX_K + 1],
    in_at: usize,
    designed: bool,
    last: [f32; MAX_PARAMS],
    last_tempo: f64,
    fb: f64,
    fb2: f64,
    dry: f64,
    wet: f64,
    sec_a: f64,
    sec_b: f64,
    out_sec_a: f64,
    out_sec_b: f64,
    _mode: core::marker::PhantomData<M>,
}

impl<M: CrossMode> CrossCore<M> {
    fn input_mode(&self) -> i64 {
        match M::INPUT {
            Ok(i) => math::lround(self.last[i] as f64),
            Err(feed) => feed,
        }
    }
    fn update(&mut self, params: &[f32; MAX_PARAMS], tempo: f64) {
        let mut changed = tempo != self.last_tempo;
        for i in 0..M::PARAMS {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        self.last_tempo = tempo;
        let rate = self.rate;
        let last = &self.last;
        self.fb = feedback_gain(last[M::FEEDBACK] as f64);
        self.fb2 = mode2_gain(last[M::FEEDBACK] as f64);
        let bal = M::balance(math::lround(last[M::MIX] as f64) as f64);
        self.dry = bal.dry;
        self.wet = bal.wet;
        let g = damping_coefficient(last[M::DAMPING] as f64);
        if !self.designed || g != self.damp_a.g {
            self.designed = true;
            self.damp_a.design(g, rate);
            self.damp_b.copy_design(&self.damp_a);
        }
        let e = M::EQ;
        self.eq_out.set(last[e] as f64, last[e + 1] as f64, last[e + 2] as f64, last[e + 3] as f64, rate);
        let times = M::lines(&self.last, tempo, rate);
        self.sec_a = times.a;
        self.sec_b = times.b;
        self.out_sec_a = times.out_a;
        self.out_sec_b = times.out_b;
        let k = self.damp_a.k as f64;
        self.a.tap.set_length(self.sec_a * rate - k);
        self.b.tap.set_length(self.sec_b * rate - k);
        if M::OUTPUT_TAPS {
            self.tap_a.set_length(self.out_sec_a * rate - k);
            self.tap_b.set_length(self.out_sec_b * rate - k);
        }
    }
}

impl<M: CrossMode> Kernel for CrossCore<M> {
    const PARAMS: usize = M::PARAMS;
    fn memory(rate: f64) -> usize {
        2 * M::buffer_samples(rate)
    }
    fn new(rate: f64) -> Self {
        let n = M::buffer_samples(rate);
        let mut s = CrossCore {
            rate,
            a: Line { off: 0, len: n, ..Line::default() },
            b: Line { off: n, len: n, ..Line::default() },
            tap_a: Tap::default(),
            tap_b: Tap::default(),
            damp_a: Damping::default(),
            damp_b: Damping::default(),
            eq_out: OutputEq::default(),
            in_delay: [[0.0; 2]; MAX_K + 1],
            in_at: 0,
            designed: false,
            last: [f32::NAN; MAX_PARAMS],
            last_tempo: f64::NAN,
            fb: 0.0,
            fb2: 0.0,
            dry: 1.0,
            wet: 0.0,
            sec_a: 0.0,
            sec_b: 0.0,
            out_sec_a: 0.0,
            out_sec_b: 0.0,
            _mode: core::marker::PhantomData,
        };
        s.eq_out.prepare(rate);
        s
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.a.clear(memory);
        self.a.w = 0;
        self.b.clear(memory);
        self.b.w = 0;
        self.tap_a.clear();
        self.tap_b.clear();
        self.damp_a.clear();
        self.damp_b.clear();
        self.eq_out.reset();
        self.in_delay = [[0.0; 2]; MAX_K + 1];
        self.in_at = 0;
        self.last = [f32::NAN; MAX_PARAMS];
        self.last_tempo = f64::NAN;
        self.update(params, 120.0);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, tempo);
        let mode = self.input_mode();
        let delay_in = self.damp_a.k != 0;
        let left_in = mode != IN_R && mode != IN_R_MODE2;
        let right_in = mode == IN_R || mode == IN_LR || mode == IN_R_MODE2;
        let (mut g_a, mut g_b) = (self.fb, self.fb);
        if mode == IN_L_MODE2 {
            (g_a, g_b) = (self.fb2, MODE2_UNITY);
        } else if mode == IN_R_MODE2 {
            (g_a, g_b) = (MODE2_UNITY, self.fb2);
        }
        for i in 0..BLOCK {
            let (l, r) = (left[i] as f64, right[i] as f64);
            let o_a = self.a.out(memory); // A plays right (or left when parallel), B left (or right)
            let o_b = self.b.out(memory);
            let (p_a, p_b) = if M::OUTPUT_TAPS { (self.a.out_with(memory, &mut self.tap_a), self.b.out_with(memory, &mut self.tap_b)) } else { (o_a, o_b) };
            let (f_a, f_b) = if M::PARALLEL { (self.damp_a.run(o_a), self.damp_b.run(o_b)) } else { (self.damp_b.run(o_b), self.damp_a.run(o_a)) };
            let mut x_a = if left_in { l } else { 0.0 };
            let mut x_b = if right_in { r } else { 0.0 };
            if delay_in {
                // the damping filter delays the feedback by K samples and the lines are K shorter; the input is
                // delayed by K too, so the first echo keeps its time
                let at = self.in_at;
                self.in_delay[at] = [x_a, x_b];
                let next = if at == MAX_K { 0 } else { at + 1 };
                let old = self.in_delay[next];
                (x_a, x_b) = (old[0], old[1]);
                self.in_at = next;
            }
            self.a.write(memory, (x_a + g_a * f_a) as f32);
            self.b.write(memory, (x_b + g_b * f_b) as f32);
            left[i] = (self.dry * l + self.wet * if M::PARALLEL { p_a } else { p_b }) as f32;
            right[i] = (self.dry * r + self.wet * if M::PARALLEL { p_b } else { p_a }) as f32;
        }
        self.eq_out.process(left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        self.sec_a.max(self.sec_b).max(self.out_sec_a).max(self.out_sec_b) + 0.1
    }
    fn at_rest(&self) -> bool {
        self.eq_out.settled()
    }
}

/// The tempo cross delay (C++ TempoCrossDelay, Delay mode 1).
pub struct TempoCross;
pub mod tempo_cross {
    pub const TIME_LR: usize = 0;
    pub const TIME_RL: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const INPUT: usize = 3;
    pub const DAMPING: usize = 4;
    pub const LAG: usize = 5;
    pub const MIX: usize = 6;
    pub const EQ_LOW_FREQ: usize = 7;
    pub const PARAMS: usize = 11;
}
impl CrossMode for TempoCross {
    const PARAMS: usize = tempo_cross::PARAMS;
    const FEEDBACK: usize = tempo_cross::FEEDBACK;
    const MIX: usize = tempo_cross::MIX;
    const DAMPING: usize = tempo_cross::DAMPING;
    const EQ: usize = tempo_cross::EQ_LOW_FREQ;
    const INPUT: Result<usize, i64> = Ok(tempo_cross::INPUT);
    fn buffer_samples(rate: f64) -> usize {
        math::ceil(LINE_LIMIT as f64 / DESIGN_RATE * rate) as usize + 2 * MAX_K + 8
    }
    fn lines(last: &[f32; MAX_PARAMS], tempo: f64, _rate: f64) -> LineTimes {
        let lag = last[tempo_cross::LAG] as f64;
        LineTimes {
            a: line_seconds(math::lround(last[tempo_cross::TIME_LR] as f64), tempo, lag),
            b: line_seconds(math::lround(last[tempo_cross::TIME_RL] as f64), tempo, lag),
            out_a: 0.0,
            out_b: 0.0,
        }
    }
    fn balance(v: f64) -> Balance {
        tempo_balance(v)
    }
}

pub type TempoCrossDelay = CrossCore<TempoCross>;

/// The cross delay without tempo sync (C++ CrossDelay, Delay mode 2).
pub struct Cross;
pub mod cross_delay {
    pub const TIME_LR: usize = 0;
    pub const TIME_RL: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const INPUT: usize = 3;
    pub const DAMPING: usize = 4;
    pub const MIX: usize = 5;
    pub const EQ_LOW_FREQ: usize = 6;
    pub const PARAMS: usize = 10;
}
impl CrossMode for Cross {
    const PARAMS: usize = cross_delay::PARAMS;
    const FEEDBACK: usize = cross_delay::FEEDBACK;
    const MIX: usize = cross_delay::MIX;
    const DAMPING: usize = cross_delay::DAMPING;
    const EQ: usize = cross_delay::EQ_LOW_FREQ;
    const INPUT: Result<usize, i64> = Ok(cross_delay::INPUT);
    fn buffer_samples(rate: f64) -> usize {
        math::ceil(MAX_LINE_MS / 1000.0 * rate) as usize + 2 * MAX_K + 8
    }
    fn lines(last: &[f32; MAX_PARAMS], _tempo: f64, _rate: f64) -> LineTimes {
        LineTimes { a: ms_line_seconds(last[cross_delay::TIME_LR] as f64), b: ms_line_seconds(last[cross_delay::TIME_RL] as f64), out_a: 0.0, out_b: 0.0 }
    }
    fn balance(v: f64) -> Balance {
        ms_balance(v)
    }
}

pub type CrossDelay = CrossCore<Cross>;

/// The tempo-synced stereo delay (C++ TempoStereoDelay, Delay mode 3).
pub struct TempoStereo;
pub mod tempo_stereo {
    pub const DELAY_TIME: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const DAMPING: usize = 2;
    pub const DIFFUSION: usize = 3;
    pub const LAG: usize = 4;
    pub const MIX: usize = 5;
    pub const EQ_LOW_FREQ: usize = 6;
    pub const PARAMS: usize = 10;
}
impl CrossMode for TempoStereo {
    const PARAMS: usize = tempo_stereo::PARAMS;
    const FEEDBACK: usize = tempo_stereo::FEEDBACK;
    const MIX: usize = tempo_stereo::MIX;
    const DAMPING: usize = tempo_stereo::DAMPING;
    const EQ: usize = tempo_stereo::EQ_LOW_FREQ;
    const INPUT: Result<usize, i64> = Err(IN_LR);
    const PARALLEL: bool = true;
    const OUTPUT_TAPS: bool = true;
    fn buffer_samples(rate: f64) -> usize {
        math::ceil(LINE_LIMIT as f64 / DESIGN_RATE * rate) as usize + 2 * MAX_K + 8
    }
    fn lines(last: &[f32; MAX_PARAMS], tempo: f64, _rate: f64) -> LineTimes {
        let lag_ms = last[tempo_stereo::LAG] as f64;
        let diff_ms = last[tempo_stereo::DIFFUSION] as f64;
        let note = stereo_note(math::lround(last[tempo_stereo::DELAY_TIME] as f64), tempo, lag_ms + diff_ms.abs());
        let sec = stereo_line_samples(note, lag_ms) as f64 / DESIGN_RATE;
        LineTimes {
            a: sec,
            b: sec,
            out_a: stereo_line_samples(note, lag_ms + diff_ms) as f64 / DESIGN_RATE,
            out_b: stereo_line_samples(note, lag_ms - diff_ms) as f64 / DESIGN_RATE,
        }
    }
    fn balance(v: f64) -> Balance {
        tempo_balance(v)
    }
}

pub type TempoStereoDelay = CrossCore<TempoStereo>;
