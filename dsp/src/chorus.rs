// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Chorus plugin's five kernels (C++: effects/ChorusFamily.h, PitchNetwork.h):
//! - [`ChorusA`] (mode 1): four-tap chorus (triangle B/A, sine C/D), feedback on both taps per line.
//! - [`ChorusB`] (mode 2): four sine-LFO taps, C/D 64 samples behind B/A, single-tap feedback per line, wet -1 dB.
//! - [`DualModulator`] (mode 3): two triangle-LFO taps (B left, A right) half a turn apart with AM and feedback, wet +3 dB.
//! - [`ChorusC`] (mode 4): three sine-LFO taps on one mono-summed line plus a folded 8x-speed saw triangle, wet -1 dB.
//! - [`DualDetune`] (mode 5): two-voice saw-ramped pitch detuner with first-order input shelves and equal-power spread.
use crate::eq::{first_order_shelf, round_to_steps, Biquad, DESIGN_RATE};
use crate::eqs::{set_active, SeriesEq};
use crate::math;
use crate::tremolo_rotary::{insert_eq, line_word, InsertEqParams};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub(crate) const WORD: f64 = 1.0 / 32768.0;
pub(crate) const TOP: f64 = 32767.0 / 32768.0;
const P_NEG_14: f64 = 1.0 / 16384.0;
const P_NEG_9: f64 = 1.0 / 512.0;
const P_NEG_32: f64 = 1.0 / 4294967296.0;

#[inline]
fn clip(x: f64) -> f64 {
    let a = if x > TOP { TOP } else { x };
    if a < -1.0 {
        -1.0
    } else {
        a
    }
}

/// A product held to 1/32768, matching the network's multipliers.
#[inline]
fn held(x: f64) -> f64 {
    math::trunc(x * 32768.0 - if x < 0.0 { 1.0 } else { 0.0 }) * WORD
}

/// Quarter-sine lookup table: floor(65535 * sin(k * pi / 64)) << 15, k = 0..=32.
fn make_quarter_sine() -> [i64; 33] {
    let mut v = [0i64; 33];
    for k in 0..=32 {
        v[k] = (math::floor(65535.0 * math::sin(k as f64 * math::PI / 64.0)) as i64) << 15;
    }
    v
}

#[derive(Clone, Copy, Default)]
enum Wave {
    #[default]
    Triangle,
    Sine,
    Saw,
}

#[derive(Clone, Copy, Default)]
struct Lfo {
    wave: Wave,
    bipolar: bool,
    phase: f64, // in 2^-24 turns
    step: f64,  // per sample at the running rate
}

impl Lfo {
    /// Phase codes 0..=15: multiples of 45 degrees plus 30 or 15 for odd codes.
    #[inline]
    fn degrees(code: i32) -> f64 {
        ((code >> 1) * 45
            + if code & 1 != 0 {
                if code & 2 != 0 {
                    15
                } else {
                    30
                }
            } else {
                0
            }) as f64
    }

    #[inline]
    fn start(&mut self, code: i32) {
        self.phase = math::floor(Self::degrees(code) / 360.0 * 16777216.0);
    }

    #[inline]
    fn word16(qs: &[i64; 33], w: Wave, p: u32) -> i32 {
        match w {
            Wave::Triangle => {
                let mut m = p & 0x3fffff;
                let q = (p >> 22) & 3;
                if q == 1 || q == 2 {
                    m ^= 0x3fffff;
                }
                let v = if p & 0x800000 != 0 { m as i32 - 0x400000 } else { m as i32 };
                v >> 7
            }
            Wave::Sine => {
                let mut m = p & 0x3fffff;
                if p & 0x400000 != 0 {
                    m ^= 0x3fffff;
                }
                let i = (m >> 17) as usize;
                let f = ((m >> 9) & 0xff) as i64;
                let mut v = (qs[i + 1] - qs[i]) * f + (qs[i] << 8);
                if p & 0x800000 != 0 {
                    v = 0xffffffffff_i64 & !v;
                }
                (((v as u64) >> 24) & 0xffff) as i16 as i32
            }
            Wave::Saw => {
                let s = (((p.wrapping_add(0x800000) & 0xffffff) << 8) as i32) >> 8;
                s >> 8
            }
        }
    }

    #[inline]
    fn skip(&mut self, n: usize) {
        self.phase += self.step * n as f64;
        self.phase -= 16777216.0 * math::floor(self.phase / 16777216.0);
    }

    #[inline]
    fn advance(&mut self) {
        self.phase += self.step;
        if self.phase >= 16777216.0 {
            self.phase -= 16777216.0;
        }
    }

    #[inline]
    fn read(&self, qs: &[i64; 33]) -> f64 {
        let v = Self::word16(qs, self.wave, self.phase as u32);
        if self.bipolar {
            v as f64 * WORD
        } else {
            ((v + 32768) & 0xffff) as f64 / 65536.0
        }
    }
}

/// Equal-power dry/wet curve: round-half-down of 32767 * sin(pi * (v - 1) / 252), 32767 from 127.
#[inline]
fn balance_word(v: i32) -> i32 {
    if v < 1 {
        return 0;
    }
    if v >= 127 {
        return 32767;
    }
    math::ceil(32767.0 * math::sin(math::PI * (v - 1) as f64 / 252.0) - 0.5) as i32
}

/// Balance word at a quarter of full scale, times a level in dB held as f32.
#[inline]
fn balance_gain(v: i32, db: f64) -> f64 {
    let g = math::powf(10.0, db / 20.0) as f32;
    math::trunc(((balance_word(v) >> 2) as f32 * g) as f64) * WORD
}

/// Tenths of a ms to samples at 44.1 kHz: floor(t * 18063 / 4096).
#[inline]
fn tenths_to_samples(ms: f64) -> i32 {
    math::floor(math::lround(ms * 10.0) as f64 * 18063.0 / 4096.0) as i32
}

/// Depth word: floor(8192 * v / 127).
#[inline]
fn depth_word(v: i32) -> i32 {
    math::floor(8192.0 * v as f64 / 127.0) as i32
}

#[derive(Clone, Copy)]
struct Tap {
    right: bool,
    age: i32,
    clamped: bool,
    pm: f64,
    am: f64,
    tri_gain: f64,
    tri_phase: f64,
}

impl Default for Tap {
    fn default() -> Self {
        Tap { right: false, age: 1, clamped: false, pm: 0.0, am: 0.0, tri_gain: 0.0, tri_phase: 0.0 }
    }
}

#[derive(Clone, Copy)]
struct Settings {
    wave: [Wave; 4],
    phase_code: [i32; 4],
    step: i32,
    fast_step_mul: i32,
    fast_phase_code: i32,
    tap: [Tap; 4],
    in_ll: f64,
    in_lr: f64,
    in_rr: f64,
    fb_lb: f64,
    fb_lc: f64,
    fb_ra: f64,
    fb_rd: f64,
    out_b: f64,
    out_c0: f64,
    out_a: f64,
    out_d: f64,
    out_c1: f64,
    wet: f64,
    dry: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            wave: [Wave::Triangle; 4],
            phase_code: [0; 4],
            step: 0,
            fast_step_mul: 0,
            fast_phase_code: 0,
            tap: [Tap::default(); 4],
            in_ll: TOP,
            in_lr: 0.0,
            in_rr: TOP,
            fb_lb: 0.0,
            fb_lc: 0.0,
            fb_ra: 0.0,
            fb_rd: 0.0,
            out_b: 0.0,
            out_c0: 0.0,
            out_a: 0.0,
            out_d: 0.0,
            out_c1: 0.0,
            wet: 0.0,
            dry: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct Glide {
    now: f64,
}

impl Default for Glide {
    fn default() -> Self {
        Glide { now: f64::NAN }
    }
}

impl Glide {
    #[inline]
    fn depth(&mut self, target: f64, per: f64) {
        if self.now.is_nan() {
            self.now = target;
        }
        let d = target - self.now;
        if d.abs() <= 1e-8 {
            self.now = target;
        } else {
            let (_, e) = math::frexp(d);
            self.now += 0.25_f64.min(P_NEG_14 * math::ldexp(1.0, 2 - e) * per) * d;
        }
    }

    #[inline]
    fn mix(&mut self, target: f64, per: f64) {
        if self.now.is_nan() {
            self.now = target;
        }
        let d = target - self.now;
        self.now = if d.abs() <= 1e-8 { target } else { self.now + 1.0_f64.min(P_NEG_9 * per) * d };
    }
}

#[allow(clippy::too_many_arguments)]
fn common_settings(
    set: &mut Settings,
    bands: &mut [Biquad; 3],
    active: &mut [bool; 3],
    l: &[f32],
    hz: f64,
    mix: f64,
    wet_db: f64,
    mono: bool,
    eqp: InsertEqParams,
) {
    set_active(bands, active, 0, l[eqp.low_gain] != 0.0);
    set_active(bands, active, 1, l[eqp.mid_gain] != 0.0);
    set_active(bands, active, 2, l[eqp.high_gain] != 0.0);
    insert_eq(bands, l, &eqp);
    set.step = math::lround(hz.max(0.0) * 16777216.0 / DESIGN_RATE) as i32;
    let v = (math::lround(mix) as i32 + 64).clamp(1, 127);
    set.wet = balance_gain(v, wet_db);
    set.dry = balance_gain(128 - v, 0.0);
    set.in_ll = if mono { 0.5 } else { TOP };
    set.in_lr = if mono { 0.5 } else { 0.0 };
    set.in_rr = TOP;
    set.tap[1].right = !mono;
    set.tap[3].right = !mono;
}

#[inline]
fn store(x: f64) -> f32 {
    if x.abs() < P_NEG_32 {
        0.0
    } else {
        line_word(clip(x))
    }
}

#[inline]
fn quiet(l: &[f32; BLOCK], r: &[f32; BLOCK]) -> bool {
    for i in 0..BLOCK {
        if l[i] != 0.0 || r[i] != 0.0 {
            return false;
        }
    }
    true
}

struct Network<const P: usize> {
    rate: f64,
    eq: SeriesEq<3, P>,
    set: Settings,
    line_len: usize,
    w: usize,
    zero_run: usize,
    qs: [i64; 33],
    lfo: [Lfo; 4],
    fast: Lfo,
    glides: [Glide; 14],
    started: bool,
    resting: bool,
}

impl<const P: usize> Network<P> {
    const LONGEST: i32 = 3600;

    fn buffer_samples(rate: f64) -> usize {
        let mut n = 1usize;
        let need = math::ceil(Self::LONGEST as f64 * rate / DESIGN_RATE) as usize + 4;
        while n < need {
            n <<= 1;
        }
        n
    }

    fn memory(rate: f64) -> usize {
        2 * Self::buffer_samples(rate)
    }

    fn new(rate: f64) -> Self {
        Network {
            rate,
            eq: SeriesEq::new(rate),
            set: Settings::default(),
            line_len: Self::buffer_samples(rate),
            w: 0,
            zero_run: 0,
            qs: make_quarter_sine(),
            lfo: [Lfo::default(); 4],
            fast: Lfo::default(),
            glides: [Glide::default(); 14],
            started: false,
            resting: false,
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32], design: impl FnOnce(&mut Settings, &mut [Biquad; 3], &mut [bool; 3], &[f32; P])) {
        memory[..2 * self.line_len].fill(0.0);
        self.w = 0;
        self.zero_run = 0;
        for g in &mut self.glides {
            g.now = f64::NAN;
        }
        self.started = false;
        self.resting = false;
        let set = &mut self.set;
        self.eq.initialize(params, |bands, active, _gain, l, _rate| design(set, bands, active, l));
    }

    fn settled(&self) -> bool {
        let s = &self.set;
        let target = [
            s.tap[0].pm,
            s.tap[0].am,
            s.tap[1].pm,
            s.tap[1].am,
            s.tap[2].pm,
            s.tap[2].am,
            s.tap[3].pm,
            s.tap[3].am,
            s.wet,
            s.dry,
            s.fb_lb,
            s.fb_lc,
            s.fb_ra,
            s.fb_rd,
        ];
        for k in 0..14 {
            if self.glides[k].now != target[k] {
                return false;
            }
        }
        true
    }

    fn process(
        &mut self,
        params: &[f32; MAX_PARAMS],
        memory: &mut [f32],
        left: &mut [f32; BLOCK],
        right: &mut [f32; BLOCK],
        design: impl FnOnce(&mut Settings, &mut [Biquad; 3], &mut [bool; 3], &[f32; P]),
    ) {
        {
            let set = &mut self.set;
            self.eq.process(params, left, right, |bands, active, _gain, l, _rate| design(set, bands, active, l));
        }
        let s = self.set;
        let rate = self.rate;
        let per = DESIGN_RATE / rate;
        if !self.started {
            for k in 0..4 {
                self.lfo[k].start(s.phase_code[k]);
            }
            self.fast.start(s.fast_phase_code);
            self.started = true;
        }
        for k in 0..4 {
            self.lfo[k].wave = s.wave[k];
            self.lfo[k].bipolar = false;
            self.lfo[k].step = s.step as f64 * per;
        }
        self.fast.wave = Wave::Saw;
        self.fast.bipolar = true;
        self.fast.step = (s.step * s.fast_step_mul) as f64 * per;
        let mask = self.line_len - 1;
        let is_settled = self.settled();
        self.resting = self.zero_run > mask && is_settled && quiet(left, right);
        if self.resting {
            for k in 0..4 {
                self.lfo[k].skip(BLOCK);
            }
            self.fast.skip(BLOCK);
            self.w = self.w.wrapping_sub(BLOCK) & mask;
            return;
        }
        let moving = !is_settled;
        let mix_target = [s.wet, s.dry, s.fb_lb, s.fb_lc, s.fb_ra, s.fb_rd];
        let weight = [[s.out_b, s.fb_lb, 0.0], [s.out_a, s.fb_ra, 0.0], [s.out_c0, s.out_c1, s.fb_lc], [s.out_d, s.fb_rd, 0.0]];
        let fb_glide = [10usize, 12, 11, 13];
        let mut used = [false; 4];
        let mut am = [false; 4];
        let mut folded = false;
        for t in 0..4 {
            used[t] = moving || weight[t][0] != 0.0 || weight[t][1] != 0.0 || weight[t][2] != 0.0 || self.glides[fb_glide[t]].now != 0.0;
            am[t] = moving || self.glides[2 * t + 1].now != 0.0;
            folded = folded || s.tap[t].tri_gain != 0.0;
        }
        let (line_l, rest) = memory.split_at_mut(self.line_len);
        let line_r = &mut rest[..self.line_len];
        for i in 0..BLOCK {
            self.w = self.w.wrapping_sub(1) & mask;
            if folded {
                self.fast.advance();
            }
            let f = if folded { self.fast.read(&self.qs) } else { 0.0 };
            let mut x = [0.0f64; 4];
            for t in 0..4 {
                self.lfo[t].advance();
                let tp = &s.tap[t];
                if moving {
                    self.glides[2 * t].depth(tp.pm, per);
                    self.glides[2 * t + 1].depth(tp.am, per);
                }
                if !used[t] {
                    x[t] = 0.0;
                    continue;
                }
                let l = self.lfo[t].read(&self.qs);
                let m = if tp.clamped { l.min(TOP) } else { l };
                let mut pos = self.glides[2 * t].now * m;
                if tp.tri_gain != 0.0 {
                    let mut u = tp.tri_phase + f + 1.0;
                    u -= 2.0 * math::floor(u / 2.0);
                    pos += TOP.min((tp.tri_gain * (u - 1.0)).abs());
                }
                let age = (tp.age as f64 + 2048.0 * pos) * rate / DESIGN_RATE;
                let n = age as usize;
                let line = if tp.right { &line_r[..] } else { &line_l[..] };
                let a = line[(self.w + n) & mask] as f64;
                let b = line[(self.w + n + 1) & mask] as f64;
                let y = a + (age - n as f64) * (b - a);
                x[t] = if am[t] { y + held(self.glides[2 * t + 1].now * m) * y } else { y };
            }
            let e_l = left[i] as f64;
            let e_r = right[i] as f64;
            if moving {
                for k in 8..14 {
                    self.glides[k].mix(mix_target[k - 8], per);
                }
            }
            let wet = self.glides[8].now;
            let dry = self.glides[9].now;
            line_l[self.w] = store(self.glides[10].now * x[0] + self.glides[11].now * x[2] + s.in_ll * e_l + s.in_lr * e_r);
            line_r[self.w] = store(self.glides[12].now * x[1] + self.glides[13].now * x[3] + s.in_rr * e_r);
            let sum0 = clip(s.out_b * x[0] + s.out_c0 * x[2]);
            let sum1 = clip(s.out_a * x[1] + s.out_d * x[3] + s.out_c1 * x[2]);
            left[i] = clip(4.0 * (wet * sum0 + dry * e_l)) as f32;
            right[i] = clip(4.0 * (wet * sum1 + dry * e_r)) as f32;
            self.zero_run = if line_l[self.w] == 0.0 && line_r[self.w] == 0.0 && left[i] == 0.0 && right[i] == 0.0 { self.zero_run + 1 } else { 0 };
        }
    }

    fn quiet_seconds(&self) -> f64 {
        Self::LONGEST as f64 / DESIGN_RATE + 0.1
    }

    fn at_rest(&self) -> bool {
        self.resting && self.eq.settled()
    }
}

// ---- ChorusA (mode 1) ----

/// Chorus A's B/A swing in samples for each PM Depth value: the reference's own table, up to 2 samples off a
/// straight line (C/D's is `floor(5.17473 v)`).
#[rustfmt::skip]
const CHORUS_A_SWING: [i32; 128] = [
    0, 8, 16, 23, 32, 39, 49, 56, 65, 72, 79, 88, 96, 105, 112, 121,
    128, 137, 145, 152, 161, 168, 177, 185, 194, 201, 210, 217, 224, 234, 241, 250,
    257, 266, 273, 283, 290, 297, 306, 315, 322, 330, 339, 346, 355, 362, 370, 379,
    386, 395, 402, 411, 419, 428, 435, 442, 451, 458, 468, 475, 484, 491, 498, 508,
    517, 524, 531, 540, 547, 557, 564, 573, 580, 587, 596, 604, 613, 620, 629, 636,
    645, 653, 662, 669, 676, 685, 693, 702, 709, 718, 725, 732, 742, 749, 758, 765,
    774, 781, 791, 798, 807, 814, 821, 830, 838, 847, 854, 863, 870, 878, 887, 894,
    903, 910, 919, 927, 936, 943, 952, 959, 966, 976, 983, 992, 999, 1008, 1016, 1025,
];

pub struct ChorusA {
    net: Network<13>,
}

fn design_chorus_a(s: &mut Settings, bands: &mut [Biquad; 3], active: &mut [bool; 3], l: &[f32; 13]) {
    common_settings(
        s,
        bands,
        active,
        l,
        l[0] as f64,
        l[11] as f64,
        0.0,
        math::lround(l[12] as f64) == 0,
        InsertEqParams { low_freq: 4, low_gain: 5, high_freq: 6, high_gain: 7, mid_freq: 8, mid_gain: 9, mid_width: 10 },
    );
    let v = (math::lround(l[1] as f64) as i32).clamp(0, 127);
    let ba = CHORUS_A_SWING[v as usize];
    let cd = math::floor(5.17473 * v as f64) as i32;
    let age = tenths_to_samples(l[3] as f64) + 1;
    let centre = (ba - cd) / 2;
    let waves = [Wave::Triangle, Wave::Triangle, Wave::Sine, Wave::Sine];
    let phases = [5, 11, 13, 3];
    for t in 0..4 {
        s.wave[t] = waves[t];
        s.phase_code[t] = phases[t];
        let tp = &mut s.tap[t];
        tp.clamped = t < 2;
        tp.am = 0.0;
        tp.pm = ((if t < 2 { ba } else { cd }) << 4) as f64 * WORD;
        tp.age = age + if t < 2 { 0 } else { centre };
    }
    let fb = (math::lround(l[2] as f64) as i32).clamp(-63, 63) as f64 * 250.0 * WORD;
    s.fb_lb = fb;
    s.fb_lc = fb;
    s.fb_ra = fb;
    s.fb_rd = fb;
    s.out_b = TOP;
    s.out_c0 = TOP;
    s.out_a = TOP;
    s.out_d = TOP;
    s.out_c1 = 0.0;
}

impl Kernel for ChorusA {
    const PARAMS: usize = 13;
    fn memory(rate: f64) -> usize {
        Network::<13>::memory(rate)
    }
    fn new(rate: f64) -> Self {
        ChorusA { net: Network::new(rate) }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.net.initialize(params, memory, design_chorus_a);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.net.process(params, memory, left, right, design_chorus_a);
    }
    fn quiet_seconds(&self) -> f64 {
        self.net.quiet_seconds()
    }
    fn at_rest(&self) -> bool {
        self.net.at_rest()
    }
}

// ---- ChorusB (mode 2) ----

pub struct ChorusB {
    net: Network<13>,
}

fn design_chorus_b(s: &mut Settings, bands: &mut [Biquad; 3], active: &mut [bool; 3], l: &[f32; 13]) {
    common_settings(
        s,
        bands,
        active,
        l,
        l[0] as f64,
        l[11] as f64,
        -1.0,
        math::lround(l[12] as f64) == 0,
        InsertEqParams { low_freq: 4, low_gain: 5, high_freq: 6, high_gain: 7, mid_freq: 8, mid_gain: 9, mid_width: 10 },
    );
    let pm = depth_word(2 * (math::lround(l[1] as f64) as i32).clamp(0, 127)) as f64 * WORD;
    let age = tenths_to_samples(l[3] as f64) + 1;
    let phases = [0, 5, 11, 11];
    for t in 0..4 {
        s.wave[t] = Wave::Sine;
        s.phase_code[t] = phases[t];
        let tp = &mut s.tap[t];
        tp.clamped = t < 2;
        tp.am = 0.0;
        tp.pm = pm;
        tp.age = age + if t < 2 { 0 } else { 64 };
    }
    let fb = (math::lround(l[2] as f64) as i32).clamp(-63, 63) as f64 * 376.0 * WORD;
    s.fb_lb = fb;
    s.fb_ra = fb;
    s.fb_lc = 0.0;
    s.fb_rd = 0.0;
    s.out_b = TOP;
    s.out_c0 = TOP;
    s.out_a = TOP;
    s.out_d = TOP;
    s.out_c1 = 0.0;
}

impl Kernel for ChorusB {
    const PARAMS: usize = 13;
    fn memory(rate: f64) -> usize {
        Network::<13>::memory(rate)
    }
    fn new(rate: f64) -> Self {
        ChorusB { net: Network::new(rate) }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.net.initialize(params, memory, design_chorus_b);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.net.process(params, memory, left, right, design_chorus_b);
    }
    fn quiet_seconds(&self) -> f64 {
        self.net.quiet_seconds()
    }
    fn at_rest(&self) -> bool {
        self.net.at_rest()
    }
}

// ---- DualModulator (mode 3) ----

pub struct DualModulator {
    net: Network<14>,
}

fn design_dual_modulator(s: &mut Settings, bands: &mut [Biquad; 3], active: &mut [bool; 3], l: &[f32; 14]) {
    common_settings(
        s,
        bands,
        active,
        l,
        l[0] as f64,
        l[12] as f64,
        3.0,
        math::lround(l[13] as f64) == 0,
        InsertEqParams { low_freq: 5, low_gain: 6, high_freq: 7, high_gain: 8, mid_freq: 9, mid_gain: 10, mid_width: 11 },
    );
    let pm = depth_word(2 * (math::lround(l[2] as f64) as i32).clamp(0, 127)) as f64 * WORD;
    let a = (math::lround(l[1] as f64) as i32).clamp(0, 127);
    let am = -math::trunc(32768.0 * a as f64 / 127.0) * WORD;
    let age = tenths_to_samples(l[4] as f64) + 1;
    let phases = [0, 8, 0, 0];
    for t in 0..4 {
        s.wave[t] = Wave::Triangle;
        s.phase_code[t] = phases[t];
        let tp = &mut s.tap[t];
        tp.clamped = t < 2;
        tp.am = am;
        tp.pm = pm;
        tp.age = age + if t < 2 { 0 } else { 64 };
    }
    let fb = (math::lround(l[3] as f64) as i32).clamp(-63, 63) as f64 * 376.0 * WORD;
    s.fb_lb = fb;
    s.fb_ra = fb;
    s.fb_lc = 0.0;
    s.fb_rd = 0.0;
    s.out_b = TOP;
    s.out_a = TOP;
    s.out_c0 = 0.0;
    s.out_d = 0.0;
    s.out_c1 = 0.0;
}

impl Kernel for DualModulator {
    const PARAMS: usize = 14;
    fn memory(rate: f64) -> usize {
        Network::<14>::memory(rate)
    }
    fn new(rate: f64) -> Self {
        DualModulator { net: Network::new(rate) }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.net.initialize(params, memory, design_dual_modulator);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.net.process(params, memory, left, right, design_dual_modulator);
    }
    fn quiet_seconds(&self) -> f64 {
        self.net.quiet_seconds()
    }
    fn at_rest(&self) -> bool {
        self.net.at_rest()
    }
}

// ---- ChorusC (mode 4) ----

pub struct ChorusC {
    net: Network<11>,
}

fn design_chorus_c(s: &mut Settings, bands: &mut [Biquad; 3], active: &mut [bool; 3], l: &[f32; 11]) {
    common_settings(
        s,
        bands,
        active,
        l,
        l[0] as f64,
        l[10] as f64,
        -1.0,
        true,
        InsertEqParams { low_freq: 3, low_gain: 4, high_freq: 5, high_gain: 6, mid_freq: 7, mid_gain: 8, mid_width: 9 },
    );
    let v = (math::lround(l[1] as f64) as i32).clamp(0, 127);
    let pm = depth_word((5 * v) >> 3) as f64 * WORD;
    let tri = depth_word((3 * v) >> 3) as f64 * WORD;
    let s0 = tenths_to_samples(l[2] as f64);
    let phases = [0, 5, 11, 0];
    let ages = [s0 + 2, s0 + 130, s0 + 66, 1];
    let tri_phase = [0.0, 21845.0 * WORD, -21846.0 * WORD, 0.0];
    for t in 0..4 {
        s.wave[t] = Wave::Sine;
        s.phase_code[t] = phases[t];
        let tp = &mut s.tap[t];
        tp.clamped = t < 2;
        tp.am = 0.0;
        tp.pm = if t < 3 { pm } else { 0.0 };
        tp.tri_gain = if t < 3 { tri } else { 0.0 };
        tp.tri_phase = tri_phase[t];
        tp.age = ages[t];
        tp.right = false;
    }
    s.fast_step_mul = 8;
    s.fast_phase_code = 12;
    s.fb_lb = 0.0;
    s.fb_lc = 0.0;
    s.fb_ra = 0.0;
    s.fb_rd = 0.0;
    s.out_b = TOP;
    s.out_c0 = TOP;
    s.out_a = TOP;
    s.out_c1 = TOP;
    s.out_d = 0.0;
}

impl Kernel for ChorusC {
    const PARAMS: usize = 11;
    fn memory(rate: f64) -> usize {
        Network::<11>::memory(rate)
    }
    fn new(rate: f64) -> Self {
        ChorusC { net: Network::new(rate) }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.net.initialize(params, memory, design_chorus_c);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.net.process(params, memory, left, right, design_chorus_c);
    }
    fn quiet_seconds(&self) -> f64 {
        self.net.quiet_seconds()
    }
    fn at_rest(&self) -> bool {
        self.net.at_rest()
    }
}

// ---- PitchNetwork / DualDetune (mode 5) ----

#[inline]
fn wrapped(x: f64) -> f64 {
    let t = x + 1.0;
    t - 2.0 * math::floor(t * 0.5) - 1.0
}

#[inline]
fn window(u: f64, offset: f64) -> f64 {
    let mut a = u.abs();
    if a == 1.0 {
        a = TOP;
    }
    let v = (offset + a) + (offset + a);
    v.clamp(0.0, TOP)
}

#[inline]
fn ramp_word(cents: i32) -> i32 {
    let r = math::powf(2.0, cents as f64 / 1200.0) as f32;
    (math::fmaf(-65536.0, r, 65536.0) + 0.5) as i32
}

#[derive(Clone, Copy)]
struct PitchSettings {
    depth: [f64; 2],
    bump_phase: [f64; 2],
    bump_gain: [f64; 2],
    age: [i32; 2],
    near: f64,
    far: f64,
    wet: f64,
    dry: f64,
    step: i32,
}

impl Default for PitchSettings {
    fn default() -> Self {
        PitchSettings { depth: [0.0; 2], bump_phase: [0.0; 2], bump_gain: [0.0; 2], age: [1, 1], near: 0.0, far: 0.0, wet: 0.0, dry: 0.0, step: 256 }
    }
}

pub struct DualDetune {
    rate: f64,
    eq: SeriesEq<2, 9>,
    set: PitchSettings,
    line_len: usize,
    w: usize,
    zero_run: usize,
    resting: bool,
    qs: [i64; 33],
    ramp: [Lfo; 2],
    glides: [Glide; 10],
}

impl DualDetune {
    const LONGEST: i32 = 1 + 2205 + 2880 + 2;

    fn buffer_samples(rate: f64) -> usize {
        let mut n = 1usize;
        let need = math::ceil(Self::LONGEST as f64 * rate / DESIGN_RATE) as usize + 4;
        while n < need {
            n <<= 1;
        }
        n
    }

    #[inline]
    fn tap(line: &[f32], base_age: i32, half: f64, rate: f64, w: usize, mask: usize) -> f64 {
        let age = (base_age as f64 + half) * rate / DESIGN_RATE;
        let n = age as usize;
        let a = line[(w + n) & mask] as f64;
        let b = line[(w + n + 1) & mask] as f64;
        a + (age - n as f64) * (b - a)
    }

    fn design(s: &mut PitchSettings, bands: &mut [Biquad; 2], active: &mut [bool; 2], l: &[f32; 9]) {
        set_active(bands, active, 0, l[5] != 0.0);
        set_active(bands, active, 1, l[7] != 0.0);
        first_order_shelf(&mut bands[0], l[4] as f64, l[5] as f64, false);
        first_order_shelf(&mut bands[1], l[6] as f64, l[7] as f64, true);
        round_to_steps(&mut bands[0], 2, false);
        round_to_steps(&mut bands[1], 4, false);
        let c = (math::lround(l[0] as f64) as i32).clamp(-50, 50);
        s.depth[0] = ramp_word(-c) as f64 * WORD;
        s.depth[1] = ramp_word(c) as f64 * WORD;
        for v in 0..2 {
            s.bump_phase[v] = if s.depth[v] > 0.0 {
                -0.5
            } else if s.depth[v] < 0.0 {
                0.5
            } else {
                0.0
            };
            s.bump_gain[v] = if c != 0 { 12288.0 * WORD } else { 0.0 };
        }
        s.age[0] = 1 + tenths_to_samples(l[1] as f64);
        s.age[1] = 1 + tenths_to_samples(l[2] as f64);
        let p = (math::lround(l[3] as f64) as i32).clamp(0, 63);
        s.near = (balance_word(64 + p) >> 1) as f64 * WORD;
        s.far = (balance_word(64 - p) >> 1) as f64 * WORD;
        let v = (math::lround(l[8] as f64) as i32 + 64).clamp(1, 127);
        s.wet = balance_gain(v, 0.0);
        s.dry = balance_gain(128 - v, 0.0);
    }
}

impl Kernel for DualDetune {
    const PARAMS: usize = 9;

    fn memory(rate: f64) -> usize {
        2 * Self::buffer_samples(rate)
    }

    fn new(rate: f64) -> Self {
        DualDetune {
            rate,
            eq: SeriesEq::new(rate),
            set: PitchSettings::default(),
            line_len: Self::buffer_samples(rate),
            w: 0,
            zero_run: 0,
            resting: false,
            qs: make_quarter_sine(),
            ramp: [Lfo::default(); 2],
            glides: [Glide::default(); 10],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..2 * self.line_len].fill(0.0);
        self.w = 0;
        self.zero_run = 0;
        self.resting = false;
        for g in &mut self.glides {
            g.now = f64::NAN;
        }
        for r in &mut self.ramp {
            r.wave = Wave::Saw;
            r.bipolar = true;
            r.start(0);
        }
        let set = &mut self.set;
        self.eq.initialize(params, |bands, active, _gain, l, _rate| Self::design(set, bands, active, l));
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        {
            let set = &mut self.set;
            self.eq.process(params, left, right, |bands, active, _gain, l, _rate| Self::design(set, bands, active, l));
        }
        let s = self.set;
        let rate = self.rate;
        let per = DESIGN_RATE / rate;
        for r in &mut self.ramp {
            r.step = s.step as f64 * per;
        }
        let mask = self.line_len - 1;
        let target = [s.depth[0], s.depth[1], s.bump_phase[0], s.bump_phase[1], s.bump_gain[0], s.bump_gain[1], s.near, s.far, s.wet, s.dry];
        let mut settled = true;
        for k in 0..10 {
            settled = settled && self.glides[k].now == target[k];
        }
        self.resting = self.zero_run > mask && settled && quiet(left, right);
        if self.resting {
            for r in &mut self.ramp {
                r.skip(BLOCK);
            }
            self.w = self.w.wrapping_sub(BLOCK) & mask;
            return;
        }
        let (line0, rest) = memory.split_at_mut(self.line_len);
        let line1 = &mut rest[..self.line_len];
        for i in 0..BLOCK {
            self.w = self.w.wrapping_sub(1) & mask;
            if !settled {
                for k in 0..10 {
                    self.glides[k].mix(target[k], per);
                }
            }
            let mut y = [0.0f64; 2];
            for v in 0..2 {
                self.ramp[v].advance();
                let saw = self.ramp[v].read(&self.qs);
                let d = self.glides[v].now;
                let bump = self.glides[4 + v].now;
                let b = window(wrapped(self.glides[2 + v].now + saw), -0.75);
                let cross = window(wrapped(-1.0 + saw), -0.25);
                let mut g1 = cross + bump * b;
                if v == 1 {
                    g1 = clip(g1);
                }
                let g2 = (TOP - cross) + bump * b;
                let line = if v == 0 { &line0[..] } else { &line1[..] };
                let x1 = Self::tap(line, s.age[v], (d.abs() + d * saw) * 0.5 * 32768.0, rate, self.w, mask);
                let x2 = Self::tap(line, s.age[v], ((2.0 * d).abs() + d * wrapped(-1.0 + saw)) * 0.5 * 32768.0, rate, self.w, mask);
                y[v] = clip(g1 * x1 + g2 * x2);
            }
            let e_l = left[i] as f64;
            let e_r = right[i] as f64;
            let wet = self.glides[8].now;
            let dry = self.glides[9].now;
            let near = self.glides[6].now;
            let far = self.glides[7].now;
            line0[self.w] = clip(e_l) as f32;
            line1[self.w] = clip(e_r) as f32;
            left[i] = clip(4.0 * (wet * clip(2.0 * (near * y[0] + far * y[1])) + dry * e_l)) as f32;
            right[i] = clip(4.0 * (wet * clip(2.0 * (near * y[1] + far * y[0])) + dry * e_r)) as f32;
            self.zero_run = if line0[self.w] == 0.0 && line1[self.w] == 0.0 && left[i] == 0.0 && right[i] == 0.0 { self.zero_run + 1 } else { 0 };
        }
    }

    fn quiet_seconds(&self) -> f64 {
        Self::LONGEST as f64 / DESIGN_RATE + 0.1
    }

    fn at_rest(&self) -> bool {
        self.resting && self.eq.settled()
    }
}

#[cfg(test)]
mod tests {
    use super::CHORUS_A_SWING;

    #[test]
    fn chorus_a_swing_stays_within_two_samples_of_a_line() {
        for (v, &s) in CHORUS_A_SWING.iter().enumerate() {
            assert!((s as f64 - 8.0637 * v as f64).abs() < 2.0, "{v}: {s}");
        }
    }
}
