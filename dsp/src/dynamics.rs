// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's two compressor kernels (C++: effects/CircuitCompressor.h, CompressorA.h):
//! - [`CircuitCompressor`] (mode 1): soft-knee circuit-style compressor with shelf pre-emphasis and saturation.
//! - [`CompressorA`] (mode 2): peak compressor with 513-point gain table and quantized 16-bit coefficients.
use crate::eq::DESIGN_RATE;
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

// ---- CircuitCompressor ----

const RATIOS: [f64; 5] = [2.0, 4.0, 8.0, 12.0, 20.0];
const CURVE_THRESHOLD_DB: [f64; 5] = [-48.708, -44.538, -43.352, -43.028, -42.790];
const CURVE_KNEE_DB: [f64; 5] = [6.266, 4.764, 4.513, 4.515, 4.352];
const CURVE_SLOPE: [f64; 5] = [0.49477, 0.74560, 0.87128, 0.91322, 0.94678];
const POST_GAIN_DB: f64 = 7.91;

#[inline]
fn attack_samples(ms: f64) -> f64 {
    1.0 + (ms.max(0.022) - 0.022) / 0.0226803
}

#[inline]
fn release_samples(ms: f64) -> f64 {
    480.0 + 44.1 * (ms.max(10.88) - 10.88)
}

fn makeup_gain(input_level: f64, ratio: usize, attack_ms: f64, release_ms: f64) -> f64 {
    let r = RATIOS[ratio];
    let s = 1.0 - 1.0 / r;
    let l16 = 16.0 * input_level.max(1e-9);
    let mut m = if l16 > 1.0 { math::powf(l16, -0.75 / r) } else { 1.0 / math::sqrt(l16.max(0.005)) };
    let na = attack_samples(attack_ms);
    let nr = release_samples(release_ms);
    if na > 44.1 {
        m *= math::powf(l16, -0.66 * s * (math::log10(na / 44.1) / 1.5).min(1.0));
    }
    if nr > 1378.1 {
        m *= math::powf(l16, 0.2 * s * math::log10(nr / 1791.6).min(1.0));
    }
    m *= 1.414;
    if m >= 16.0 {
        32767.0 / 2048.0
    } else {
        math::floor(m * 2048.0) / 2048.0
    }
}

#[inline]
fn saturate(u: f64) -> f64 {
    let a = u.abs();
    if a >= 0.6 {
        return if u < 0.0 { -1.0 } else { 1.0 };
    }
    let z = a * (4.0 + a * (-5.3411 + a * (26.7011 + a * (-66.0058 + a * 85.1824))));
    if u < 0.0 {
        -math::tanh(z)
    } else {
        math::tanh(z)
    }
}

#[derive(Clone, Copy, Default)]
struct CircuitChannel {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    dc: f64,
    xd: f64,
    yd: f64,
    l1: f64,
    l2: f64,
    m1: f64,
    m2: f64,
}

#[derive(Clone, Copy)]
struct FirstOrder {
    b0: f64,
    b1: f64,
    a1: f64,
}

impl Default for FirstOrder {
    fn default() -> Self {
        FirstOrder { b0: 1.0, b1: 0.0, a1: 0.0 }
    }
}

#[derive(Clone, Copy)]
struct SecondOrder {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Default for SecondOrder {
    fn default() -> Self {
        SecondOrder { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }
}

/// Circuit-style compressor (C++: `CircuitCompressor`, Dynamics mode 1).
pub struct CircuitCompressor {
    rate: f64,
    ch: [CircuitChannel; 2],
    sh1: FirstOrder,
    sh2: FirstOrder,
    hp: FirstOrder,
    lp: SecondOrder,
    dc_k: f64,
    e1: f64,
    e2: f64,
    gin: f64,
    gout: f64,
    makeup: f64,
    k_a: f64,
    k_r: f64,
    knee_env: f64,
    ratio_index: usize,
    last: [f32; 5],
}

impl CircuitCompressor {
    #[inline]
    fn corner(&self, hz: f64) -> f64 {
        math::tan(math::PI * hz / DESIGN_RATE) * DESIGN_RATE / self.rate
    }

    fn shelf(&self, hz: f64, db: f64) -> FirstOrder {
        let k = self.corner(hz);
        let v = math::powf(10.0, db.abs() / 20.0);
        let kz = if db >= 0.0 { k } else { v * k };
        let kp = if db >= 0.0 { v * k } else { k };
        let g = kp / kz;
        FirstOrder { b0: g * (1.0 + kz) / (1.0 + kp), b1: g * (kz - 1.0) / (1.0 + kp), a1: (kp - 1.0) / (1.0 + kp) }
    }

    fn design_filters(&mut self) {
        self.sh1 = self.shelf(2000.0, -3.0);
        self.sh2 = self.shelf(8000.0, 3.0);
        let kh = self.corner(180.0);
        self.hp = FirstOrder { b0: 1.0 / (1.0 + kh), b1: -1.0 / (1.0 + kh), a1: (kh - 1.0) / (1.0 + kh) };
        let k = self.corner(15000.0);
        let n = 1.0 / (1.0 + math::SQRT_2 * k + k * k);
        self.lp = SecondOrder { b0: k * k * n, b1: 2.0 * k * k * n, b2: k * k * n, a1: 2.0 * (k * k - 1.0) * n, a2: (1.0 - math::SQRT_2 * k + k * k) * n };
        self.dc_k = 1.0 - math::exp(-2.0 * math::PI * 0.43 / self.rate);
    }

    #[inline]
    fn curve_gain(&self, env: f64) -> f64 {
        if env < self.knee_env {
            return 0.5;
        }
        let d = 20.0 * math::log10(env.max(1e-12)) - CURVE_THRESHOLD_DB[self.ratio_index];
        let w = CURVE_KNEE_DB[self.ratio_index];
        let s = CURVE_SLOPE[self.ratio_index];
        let mut db = 0.0;
        if 2.0 * d > w {
            db = -s * d;
        } else if 2.0 * d > -w {
            db = -s * (d + w / 2.0) * (d + w / 2.0) / (2.0 * w);
        }
        0.5 * math::powf(10.0, db / 20.0)
    }

    #[inline]
    fn coefficient(&self, k44: f64) -> f64 {
        if k44 >= 1.0 {
            1.0
        } else {
            1.0 - math::powf(1.0 - k44, DESIGN_RATE / self.rate)
        }
    }

    #[inline]
    fn held_level(db: f32) -> f64 {
        if db < -138.5 {
            0.0
        } else {
            math::floor(16384.0 * math::powf(10.0, db as f64 / 20.0) + 1e-4) / 16384.0
        }
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..5 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        self.ratio_index = math::lround(self.last[2] as f64).clamp(0, 4) as usize;
        self.knee_env = math::powf(10.0, (CURVE_THRESHOLD_DB[self.ratio_index] - CURVE_KNEE_DB[self.ratio_index] / 2.0) / 20.0) * (1.0 - 1e-9);
        self.k_a = self.coefficient((2.0 / attack_samples(self.last[3] as f64)).min(1.0));
        self.k_r = self.coefficient((2.0 / release_samples(self.last[4] as f64)).min(1.0));
        self.gin = Self::held_level(self.last[0]);
        self.gout = 8.0 * Self::held_level(self.last[1]);
        let in_lin = if self.last[0] < -138.5 { 0.0 } else { math::powf(10.0, self.last[0] as f64 / 20.0) };
        self.makeup = makeup_gain(in_lin, self.ratio_index, self.last[3] as f64, self.last[4] as f64);
    }
}

impl Kernel for CircuitCompressor {
    const PARAMS: usize = 5;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        CircuitCompressor {
            rate,
            ch: [CircuitChannel::default(); 2],
            sh1: FirstOrder::default(),
            sh2: FirstOrder::default(),
            hp: FirstOrder::default(),
            lp: SecondOrder::default(),
            dc_k: 0.0,
            e1: 0.0,
            e2: 0.0,
            gin: 0.0,
            gout: 0.0,
            makeup: 1.0,
            k_a: 1.0,
            k_r: 1.0,
            knee_env: 0.0,
            ratio_index: 1,
            last: [0.0; 5],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.e1 = 0.0;
        self.e2 = 0.0;
        self.ch = [CircuitChannel::default(); 2];
        self.design_filters();
        self.last = [f32::NAN; 5];
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let down = math::powf(10.0, -POST_GAIN_DB / 20.0);
        let up = 1.0 / down;
        for i in 0..BLOCK {
            let mut h = [0.0f64; 2];
            let mut peak = 0.0f64;
            for c in 0..2 {
                let s = &mut self.ch[c];
                let sample = if c != 0 { right[i] } else { left[i] } as f64;
                let a = self.gin * down * sample;
                let u1 = self.sh1.b0 * a + self.sh1.b1 * s.x1 - self.sh1.a1 * s.y1;
                s.x1 = a;
                s.y1 = u1;
                let v = (self.sh2.b0 * u1 + self.sh2.b1 * s.x2).clamp(-1.0, 1.0);
                let u2 = v - self.sh2.a1 * s.y2;
                s.x2 = u1;
                s.y2 = u2;
                s.dc += self.dc_k * (u2 - s.dc);
                h[c] = (u2 - s.dc).clamp(-1.0, 1.0);
                let d = self.hp.b0 * h[c] + self.hp.b1 * s.xd - self.hp.a1 * s.yd;
                s.xd = h[c];
                s.yd = d;
                peak = peak.max(d.abs().min(1.0));
            }
            self.e1 += if peak > self.e1 { self.k_a } else { self.k_r } * (peak - self.e1);
            self.e2 += if self.e1 > self.e2 { self.k_a } else { self.k_r } * (self.e1 - self.e2);
            let c1 = self.curve_gain(self.e2);
            let g = math::sqrt(c1 / 2.0);
            for c in 0..2 {
                let s = &mut self.ch[c];
                let lo = self.lp.b0 * h[c] + self.lp.b1 * s.l1 + self.lp.b2 * s.l2 - self.lp.a1 * s.m1 - self.lp.a2 * s.m2;
                s.l2 = s.l1;
                s.l1 = h[c];
                s.m2 = s.m1;
                s.m1 = lo;
                let w = saturate(16.0 * c1 * (g * h[c] + (0.5 - g) * lo));
                let y = (self.makeup * (self.gout * w).clamp(-1.0, 1.0)).clamp(-1.0, 1.0);
                let out = (up * y).clamp(-1.0, 1.0) as f32;
                if c != 0 {
                    right[i] = out;
                } else {
                    left[i] = out;
                }
            }
        }
    }

    fn at_rest(&self) -> bool {
        self.e1 < 1e-7 && self.e2 < 1e-7
    }
}

// ---- CompressorA ----

const TABLE_SIZE: usize = 513;
const INSERTION_LEVEL: f64 = 0.4020535;
const VARIATION_LEVEL: f64 = 0.2500534;
const RELEASE_K: f64 = 2.1417;
const TOP: f64 = 1.0 - 1.0 / (1u32 << 24) as f64;
const LINK: f64 = 2896.0 / 32768.0;

#[inline]
fn clip_top(v: f64) -> f64 {
    v.clamp(-1.0, TOP)
}

#[derive(Clone, Copy, Default)]
struct CompHighPass {
    b0: f64,
    b1: f64,
    a1: f64,
}

#[derive(Clone, Copy, Default)]
struct CompChannel {
    x1: f64,
    y1: f64,
}

impl CompChannel {
    #[inline]
    fn step(&mut self, x: f64, h: &CompHighPass) -> f64 {
        let y = clip_top(2.0 * (self.x1 * h.b1 + h.a1 * self.y1 + h.b0 * x));
        self.x1 = x;
        self.y1 = y;
        y
    }

    #[inline]
    fn settle(&mut self) {
        if self.x1.abs() < 1e-30 && self.y1.abs() < 1e-15 {
            self.x1 = 0.0;
            self.y1 = 0.0;
        }
    }

    #[inline]
    fn zero(&self) -> bool {
        self.x1 == 0.0 && self.y1 == 0.0
    }
}

/// The gain smoother of an attack: `y = k (x + x1) + b y1`, from 16-bit coefficients at 44.1 kHz.
pub(crate) fn attack_smoother(ms: f64, rate: f64) -> [f64; 2] {
    const W: f64 = 32768.0;
    let wc = 1.0 / (2.0 * DESIGN_RATE * 1e-3 * ms);
    let k44 = math::round(W * wc / (1.0 + wc)) / W;
    let b44 = math::floor(W * (1.0 - wc) / (1.0 + wc)) / W;
    let b = math::powf(b44, DESIGN_RATE / rate);
    [k44 * (1.0 - b) / (1.0 - b44), b]
}

/// The level's decay per sample for a release, likewise.
pub(crate) fn release_decay(ms: f64, rate: f64) -> f64 {
    const W: f64 = 32768.0;
    math::powf(math::round(W * math::exp(-RELEASE_K / (44.1 * ms))) / W, DESIGN_RATE / rate)
}

/// Peak compressor (C++: `CompressorA`, Dynamics mode 2) as an insertion.
pub type CompressorA = ClassicCompressor<false>;
/// The same compressor on the Variation bus. Measured: the reference works at 0.2500534 of the bus signal (an
/// insertion at 0.4020535), so its threshold sits 4.13 dB higher; below it the two are the same.
pub type CompressorAVariation = ClassicCompressor<true>;

/// The peak compressor; `VARIATION` picks the level it works at.
pub struct ClassicCompressor<const VARIATION: bool> {
    rate: f64,
    ch: [CompChannel; 2],
    hp: CompHighPass,
    table: [f32; TABLE_SIZE + 1],
    e1: f64,
    e2: f64,
    g: f64,
    u1: f64,
    rest: bool,
    d: f64,
    k: f64,
    b: f64,
    out: f64,
    out_target: f64,
    thr: f64,
    thr_target: f64,
    glide_k: f64,
    last: [f32; 5],
    table_ratio: f32,
}

impl<const VARIATION: bool> ClassicCompressor<VARIATION> {
    /// The level the signal is held at inside, and the gain back out.
    const LEVEL: f64 = if VARIATION { VARIATION_LEVEL } else { INSERTION_LEVEL };
    const UP: f64 = 1.0 / Self::LEVEL;

    #[inline]
    fn gain_at(&self, env: f64) -> f64 {
        let v = self.thr * env;
        let idx = (v - 0.5 * v * v) * 1023.0;
        let i = (idx as usize).min(TABLE_SIZE - 1);
        let f = idx - i as f64;
        self.table[i] as f64 + f * (self.table[i + 1] as f64 - self.table[i] as f64)
    }

    #[inline]
    fn at_rate(&self, p44: f64) -> f64 {
        math::powf(p44, DESIGN_RATE / self.rate)
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..5 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        const W: f64 = 32768.0;
        let p44 = 2.0 * 16337.0 / W;
        let p = self.at_rate(p44);
        self.hp = CompHighPass { b0: 16361.0 / W * (1.0 + p) / (1.0 + p44), b1: -16361.0 / W * (1.0 + p) / (1.0 + p44), a1: p / 2.0 };
        [self.k, self.b] = attack_smoother(self.last[0] as f64, self.rate);
        self.d = release_decay(self.last[1] as f64, self.rate);
        self.thr_target = math::floor(W * math::powf(10.0, (-54.0 - self.last[2] as f64) / 20.0)) / W;
        self.out_target = if self.last[4] < -89.5 { 0.0 } else { math::floor(8192.0 * math::powf(10.0, self.last[4] as f64 / 20.0)) / W };
        self.glide_k = 1.0 - math::powf(1.0 - 1.0 / 512.0, BLOCK as f64 * DESIGN_RATE / self.rate);
        if self.last[3] != self.table_ratio {
            self.table_ratio = self.last[3];
            let e = 1.0 / (self.table_ratio as f64).max(1.0) - 1.0;
            let l0 = math::powf(10.0, -54.0 / 20.0);
            for i in 0..TABLE_SIZE - 1 {
                let lv = 1.0 - math::sqrt(1.0 - i as f64 / 512.0);
                self.table[i] = if lv <= 0.0 { (32767.0 / W) as f32 } else { (32767.0_f64.min(math::floor(W * math::powf(lv / l0, e))) / W) as f32 };
            }
            self.table[TABLE_SIZE - 1] = 0.0;
            self.table[TABLE_SIZE] = 0.0;
        }
        self.rest = false;
    }
}

impl<const VARIATION: bool> Kernel for ClassicCompressor<VARIATION> {
    const PARAMS: usize = 5;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        ClassicCompressor {
            rate,
            ch: [CompChannel::default(); 2],
            hp: CompHighPass::default(),
            table: [0.0; TABLE_SIZE + 1],
            e1: 0.0,
            e2: 0.0,
            g: 0.0,
            u1: 0.0,
            rest: false,
            d: 0.0,
            k: 0.0,
            b: 0.0,
            out: 0.0,
            out_target: 0.0,
            thr: 0.0,
            thr_target: 0.0,
            glide_k: 0.0,
            last: [0.0; 5],
            table_ratio: f32::NAN,
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.ch = [CompChannel::default(); 2];
        self.e1 = 0.0;
        self.e2 = 0.0;
        self.last = [f32::NAN; 5];
        self.table_ratio = f32::NAN;
        self.update(params);
        self.out = self.out_target;
        self.thr = self.thr_target;
        self.u1 = self.table[0] as f64;
        self.g = 2.0 * self.k * self.u1 / (1.0 - self.b);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let gk = self.glide_k;
        let glide = |v: &mut f64, t: f64| {
            *v = if (t - *v).abs() <= 1e-8 { t } else { *v + gk * (t - *v) };
        };
        glide(&mut self.out, self.out_target);
        glide(&mut self.thr, self.thr_target);
        let mut silent = true;
        for i in 0..BLOCK {
            silent = silent && left[i] == 0.0 && right[i] == 0.0;
        }
        let mut ee1 = self.e1;
        let mut ee2 = self.e2;
        let mut gg = self.g;
        let mut uu1 = self.u1;
        if silent && self.ch[0].zero() && self.ch[1].zero() {
            if !self.rest {
                let mut before = gg;
                for _ in 0..BLOCK {
                    ee1 *= self.d;
                    ee2 = (1.0 - self.d) * ee1 + self.d * ee2;
                    let u = self.gain_at(ee2);
                    before = gg;
                    gg = self.k * uu1 + self.b * gg + self.k * u;
                    uu1 = u;
                }
                if ee1 < 1e-12 && ee2 < 1e-12 {
                    ee1 = 0.0;
                    ee2 = 0.0;
                }
                self.rest = ee1 == 0.0 && ee2 == 0.0 && uu1 == self.table[0] as f64 && (gg - before).abs() <= 1e-12;
            }
            left.fill(0.0);
            right.fill(0.0);
        } else {
            let mut a = self.ch[0];
            let mut c = self.ch[1];
            let o = 4.0 * self.out;
            let up = Self::UP;
            let ins = Self::LEVEL as f32;
            for i in 0..BLOCK {
                let l = a.step(clip_top((left[i] * ins) as f64), &self.hp);
                let r = c.step(clip_top((right[i] * ins) as f64), &self.hp);
                left[i] = (clip_top(o * clip_top(4.0 * (gg * l))) * up) as f32;
                right[i] = (clip_top(o * clip_top(4.0 * (gg * r))) * up) as f32;
                let rect = (16.0 * (LINK * l + LINK * r)).abs().min(TOP);
                ee1 = rect.max(self.d * ee1);
                ee2 = rect.max((1.0 - self.d) * ee1 + self.d * ee2);
                let u = self.gain_at(ee2);
                gg = self.k * uu1 + self.b * gg + self.k * u;
                uu1 = u;
            }
            a.settle();
            c.settle();
            self.ch[0] = a;
            self.ch[1] = c;
            self.rest = false;
        }
        self.e1 = ee1;
        self.e2 = ee2;
        self.g = gg;
        self.u1 = uu1;
    }

    fn at_rest(&self) -> bool {
        self.rest && self.out == self.out_target && self.thr == self.thr_target
    }
}
