// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's kernel (C++: effects/AmpChain.h):
//! - [`AmpChain`] (mode 1): compressor, distortion with pre-EQ, presence all-passes, DC tracker, two saturators
//!   with memory, speaker filter (two biquads, resonant high-pass SVF, one-pole low-pass), and stereo/mono delay.
use crate::chorus::TOP;
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const NUM_WORDS: usize = 0x60;
const PI32: f64 = math::PI as f32 as f64;
const INSERTION_LEVEL: f64 = 0.40201;
const P_NEG_9: f64 = 1.0 / 512.0;
const P_NEG_15: f64 = 1.0 / 32768.0;
const RATE_TIME_BASE: f64 = f64::from_bits(0x3f44_0000_0000_0000); // 0x1.4p-11

const EQ_LOW_B: usize = 0x00;
const EQ_LOW_A: usize = 0x01;
const EQ_HIGH_K: usize = 0x02;
const EQ_LOW_G: usize = 0x04;
const EQ_DIR_G: usize = 0x05;
const EQ_HIGH_G: usize = 0x06;
const EQ_DC_K: usize = 0x08;
const CMP_SUS: usize = 0x09;
const CMP_FB: usize = 0x0a;
const DRIVE: usize = 0x0b;
const CMP_REL: usize = 0x0c;
const CMP_LVL: usize = 0x0e;
const DST_FLOOR: usize = 0x0f;
const CMP_ATK: usize = 0x10;
const SAT1_AM1: usize = 0x12;
const SAT1_A: usize = 0x13;
const SAT1_OUT: usize = 0x16;
const PRS_AP1: usize = 0x19;
const PRS_AP2: usize = 0x1a;
const CMP_MIX: usize = 0x20;
const PRS_MIX: usize = 0x21;
const PRS_LP: usize = 0x23;
const DC_FALL: usize = 0x25;
const DC_RISE: usize = 0x27;
const SAT2_AM1: usize = 0x2b;
const SAT2_A: usize = 0x2c;
const WAH_DRY: usize = 0x34;
const PHS_IN: usize = 0x3a;
const SAT2_OUT: usize = 0x40;
const DLY_TIME: usize = 0x41;
const SPK1_B1: usize = 0x44;
const SPK1_B0: usize = 0x45;
const SPK1_A1: usize = 0x46;
const SPK1_A2: usize = 0x47;
const SPK2_B1: usize = 0x48;
const SPK2_B2: usize = 0x49;
const SPK2_B0: usize = 0x4a;
const SPK2_A1: usize = 0x4b;
const SPK2_A2: usize = 0x4c;
const LOOP_B: usize = 0x4e;
const LOOP_A: usize = 0x4f;
const SPK_DAMP: usize = 0x50;
const LOOP_HP: usize = 0x52;
const WET_L: usize = 0x54;
const DRY_L: usize = 0x55;
const WET_R: usize = 0x56;
const DRY_R: usize = 0x57;
const FB: usize = 0x58;
const OUT_L: usize = 0x59;
const OUT_R: usize = 0x5a;
const SPK_LP: usize = 0x5c;
const SPK_HP_F: usize = 0x5d;
const DST_ON: usize = 0x5e;

#[inline]
fn speaker_rate(w: usize) -> bool {
    (SPK1_B1..=SPK2_A2).contains(&w)
}

#[inline]
#[allow(clippy::manual_clamp)] // not clamp: fmin(fmax()) is one instruction each on aarch64, and drops a NaN as the C++ does
fn clip(x: f64) -> f64 {
    x.max(-1.0).min(TOP)
}

#[inline]
#[allow(clippy::manual_clamp)]
fn clip_up(x: f64) -> f64 {
    x.max(0.0).min(TOP)
}

#[inline]
fn q16(x: f64) -> i32 {
    let s = (x * 32768.0) as f32;
    let r = s + if s < 0.0 { -0.5 } else { 0.5 };
    r.clamp(-32768.0, 32767.0) as i32
}

#[inline]
fn one_pole(hz: f64, rate: f64) -> f64 {
    1.0 - math::exp(-2.0 * PI32 * hz / rate)
}

#[inline]
fn exp_gain(w: i32) -> f64 {
    if w < 0 {
        return 0.0;
    }
    let m = 0x4000 | ((w & 0x7ff) << 3);
    let e = 15 & !(w >> 11);
    m as f64 / 32768.0 / (1 << e) as f64
}

fn exp_word(mut x: f64) -> i32 {
    if x >= 1.0 {
        return 0x7fff;
    }
    if x <= 0.0 {
        return 0;
    }
    let mut e = 15;
    while x < 0.5 && e > 0 {
        x += x;
        e -= 1;
    }
    x -= 0.5;
    if x < 0.0 {
        return e << 11;
    }
    let mut m = (x * 4096.0 + 0.5) as i32;
    if m >= 0x800 {
        if e <= 14 {
            m = 0;
            e += 1;
        } else {
            m -= 1;
        }
    }
    m + (e << 11)
}

#[inline]
fn fix_word(x: f64) -> i32 {
    math::trunc(x * 32768.0).clamp(-2147483648.0, 2147483647.0) as i32
}

#[inline]
fn soft(mut u: f64) -> f64 {
    u = clip(u);
    clip(2.0 * (u - 0.5 * u * u.abs()))
}

fn make_curve_table() -> [f64; 1025] {
    let mut v = [0.0f64; 1025];
    for k in 0..=1024 {
        let mut g = 1.0 / (1.0 + 999.0 * k as f64 / 1024.0);
        let w = if g >= 1.0 {
            32767
        } else {
            let mut e = 15;
            while g < 0.5 && e > 0 {
                g *= 2.0;
                e -= 1;
            }
            let mut m = math::floor((g - 0.5) * 4096.0 + 0.5) as i32;
            if m >= 2048 {
                m -= 2048;
                e += 1;
            }
            (e << 11) + m
        };
        v[k] = w as f64 / 32768.0;
    }
    v
}

// ---- Setting laws ----

fn level05(mut n: i32) -> f64 {
    let mut d = 1.0;
    if n < 0 {
        while n < 0 {
            d *= 0.1;
            n += 40;
        }
    } else {
        while n >= 40 {
            d *= 10.0;
            n -= 40;
        }
    }
    d * (math::powf(10.0, n as f64 / 40.0) as f32 as f64)
}

fn volume(x: f64) -> f64 {
    let mut v = x * f64::from_bits(0x3ffc_3fc9_3aee_4001) + f64::from_bits(0xbff6_fe98_f123_edfe);
    v = v * x + f64::from_bits(0x3fe4_c527_4a60_2e00);
    v = v * x + f64::from_bits(0xbf55_5735_141b_c800);
    v = v * x + f64::from_bits(0x3f98_6477_92aa_f4f7);
    v *= x;
    v.clamp(0.0, 1.0)
}

fn cos_level(x: f64) -> f64 {
    let mut v = x * f64::from_bits(0x3fc6_604f_78a5_2480) + f64::from_bits(0x3fb6_fceb_667e_4980);
    v = v * x + f64::from_bits(0xbff4_4e04_40fe_6e71);
    v = v * x + f64::from_bits(0x3f72_2b9b_81e5_4c03);
    v = v * x + 1.0;
    v.clamp(0.0, 1.0)
}

#[inline]
fn tan_k(hz: f64, rate: f64) -> f64 {
    math::tan(PI32 * hz / rate)
}

fn biquad_words(b: &[f64; 3], a: &[f64; 3]) -> [i32; 5] {
    let mut out = [0i32; 5];
    let mut err = 0.0;
    for k in 0..3 {
        out[k] = q16(b[k] / 4.0);
        err += out[k] as f64 - b[k] / 4.0 * 32768.0;
    }
    if err > 0.5 {
        out[1] -= 1;
    } else if err < -0.5 {
        out[1] += 1;
    }
    out[3] = q16(-a[1] / 4.0);
    out[4] = q16(-a[2] / 4.0);
    out
}

fn section(fz: f64, qz: f64, g: f64, fp: f64, qp: f64, rate: f64) -> [i32; 5] {
    let kp = tan_k(fp, rate);
    let d = 1.0 + kp / qp + kp * kp;
    let a = [1.0, 2.0 * (kp * kp - 1.0) / d, (1.0 - kp / qp + kp * kp) / d];
    let b = if fz == 0.0 {
        let k2 = kp * kp / d;
        [k2, 2.0 * kp * kp / d, k2]
    } else {
        let kz = tan_k(fz, rate);
        [g * (1.0 + kz / qz + kz * kz) / d, g * 2.0 * (kz * kz - 1.0) / d, g * (1.0 - kz / qz + kz * kz) / d]
    };
    biquad_words(&b, &a)
}

struct Setting {
    sus: i32,
    dist: i32,
    drive: i32,
    eq: i32,
    tone: i32,
    presence: i32,
    speaker: i32,
    delay: i32,
    control: i32,
    time: i32,
    level: i32,
}

fn compute_words(p: &Setting, rate: f64) -> [i32; NUM_WORDS] {
    let mut w = [0i32; NUM_WORDS];
    let fs_int = (rate + 0.5) as i32 as f64;
    w[WAH_DRY] = 16384;
    w[PHS_IN] = 32767;
    {
        let k = tan_k(5000.0, fs_int);
        w[LOOP_B] = q16(k / (1.0 + k));
        w[LOOP_A] = q16((1.0 - k) / (1.0 + k));
        w[LOOP_HP] = q16(one_pole(100.0, rate));
    }
    if p.sus == 0 {
        w[CMP_SUS] = 32767;
        w[CMP_LVL] = 16384;
        w[CMP_FB] = -16384;
        w[CMP_REL] = 16384;
        w[CMP_ATK] = 16384;
        w[CMP_MIX] = 0;
    } else {
        let x = p.sus as f64 / 100.0;
        let n = (x * 10.0) as i32;
        let t = ((n as f64 - x * 10.0 + 2.0) * -16384.0) as i32;
        w[CMP_SUS] = 0x7fff_i32.min((-(t >> n)) & 0xffff);
        w[CMP_LVL] = ((w[CMP_SUS] as f64 * 0.29 / 32767.0 + 0.71) * 16384.0) as i32;
        let attack = 0.0001_f32 as f64;
        let release = 1.487_f32 as f64;
        let ratio = math::ln((1.487_f32 / 0.0001_f32) as f64) / core::f64::consts::LN_10 * core::f64::consts::LOG2_10;
        let f = ratio - 13.0;
        let norm = math::fma(1.0 - f, 0.998_f32 as f64, f * 0.999_f32 as f64);
        w[CMP_FB] = q16(-norm);
        w[CMP_ATK] = exp_word(4.0 * (1.0 - math::exp(-1.0 / attack / rate)) / norm);
        w[CMP_REL] = exp_word(4.0 * (1.0 - math::exp(-1.0 / release / rate)) / norm);
        w[CMP_MIX] = -16384;
    }
    if p.dist == 1 || p.dist == 2 {
        struct Dist {
            a: f64,
            b: f64,
            c: f64,
            d: f64,
            rise: f64,
            fall: f64,
            f1: [f64; 3],
            f2: [f64; 3],
            g: [f64; 3],
            f3: [f64; 3],
            lower_fixed: bool,
        }
        const CLEAN: Dist = Dist {
            a: 33.0,
            b: 1.45_f32 as f64,
            c: 9.0,
            d: 1.6_f32 as f64,
            rise: 30.0,
            fall: 20.0,
            f1: [10.0, 10.0, 7.0],
            f2: [8500.0, 8500.0, 5000.0],
            g: [-5.5, -7.0, -12.0],
            f3: [1250.0, 5000.0, 30000.0],
            lower_fixed: true,
        };
        const CRUNCH: Dist = Dist {
            a: 60.0,
            b: 1.84_f32 as f64,
            c: 50.0,
            d: 1.69_f32 as f64,
            rise: 12.0,
            fall: 8.5,
            f1: [180.0, 150.0, 10.0],
            f2: [2000.0, 500.0, 320.0],
            g: [-13.5, -7.0, -3.0],
            f3: [15000.0, 15000.0, 15000.0],
            lower_fixed: false,
        };
        let d = if p.dist == 1 { &CLEAN } else { &CRUNCH };
        let (e0, e1, e2, e3) = (d.a, d.b, d.c, d.d);
        w[SAT1_A] = q16(1.0 / e0 / e1);
        w[SAT1_AM1] = q16(1.0 / e0 / e1 - 1.0);
        w[SAT1_OUT] = q16(-e0 / 256.0);
        w[SAT2_A] = q16(1.0 / e2 / e3);
        w[SAT2_AM1] = q16(1.0 / e2 / e3 - 1.0);
        w[SAT2_OUT] = q16(-e2 / 256.0);
        w[DST_FLOOR] = -32768;
        w[DC_RISE] = q16(one_pole(d.rise, rate));
        w[DC_FALL] = q16(one_pole(d.fall, rate));
        w[DST_ON] = -32768;
        let pr = p.presence as f64 / 100.0;
        let xx = pr + pr;
        let i = if xx >= 1.0 { 1 } else { 0 };
        let j = i + 1;
        let fr = xx - if xx >= 1.0 { 1.0 } else { 0.0 };
        let mut f1 = d.f1[i];
        let mut f2 = d.f2[i];
        if xx >= 1.0 || !d.lower_fixed {
            f1 *= math::powf(d.f1[j] / d.f1[i], fr);
            f2 *= math::powf(d.f2[j] / d.f2[i], fr);
        }
        let k1 = math::tan(PI32 * f1 / rate);
        let k2 = math::tan(PI32 * f2 / rate);
        w[PRS_AP1] = q16((1.0 - k1) / (k1 + 1.0));
        w[PRS_AP2] = q16((1.0 - k2) / (k2 + 1.0));
        w[PRS_MIX] = q16((1.0 - math::powf(10.0, ((1.0 - fr) * d.g[i] + fr * d.g[j]) / 20.0)) * 0.5);
        w[PRS_LP] = q16(one_pole(d.f3[i] * math::powf(d.f3[j] / d.f3[i], fr), rate));
        w[DRIVE] = (level05(p.drive - 100) * 16403.0 - 19.0) as i32;
    }
    {
        struct Eq {
            fl: [f64; 5],
            fh: [f64; 5],
            gl: [f64; 5],
            gd: [f64; 5],
            gh: [f64; 5],
            fd: [f64; 5],
        }
        const EQ_A: Eq = Eq {
            fl: [200.0, 500.0, 1500.0, 2300.0, 7000.0],
            fh: [1250.0, 500.0, 1500.0, 2300.0, 7000.0],
            gl: [-32.0, -20.1_f32 as f64, -10.0, -20.0, -30.5_f32 as f64],
            gd: [-60.0, -60.0, -60.0, -60.0, -60.0],
            gh: [0.0, -2.0, -4.0, 0.0, 0.0],
            fd: [5.0, 7.0, 10.0, 10.0, 10.0],
        };
        const EQ_B: Eq = Eq {
            fl: [470.0, 470.0, 470.0, 76.0, 45.0],
            fh: [470.0, 470.0, 470.0, 3150.0, 2000.0],
            gl: [0.0, 0.0, 0.0, -2.0, -0.915_f32 as f64],
            gd: [-60.0, -60.0, -60.0, -23.1_f32 as f64, -20.0],
            gh: [0.0, 0.0, 0.0, -0.63_f32 as f64, -0.915_f32 as f64],
            fd: [2000.0, 500.0, 100.0, 500.0, 1000.0],
        };
        let e = if p.eq == 1 { &EQ_B } else { &EQ_A };
        let tn = p.tone as f64 / 100.0;
        let n = (tn * 4.0) as usize;
        let m = if n < 4 { n + 1 } else { n };
        let fr = tn * 4.0 - n as f64;
        let geo = |v: &[f64; 5]| math::powf(v[m] / v[n], fr) * v[n];
        let db = |v: &[f64; 5]| {
            let g = (1.0 - fr) * v[n] + fr * v[m];
            if g > -59.99 {
                math::powf(10.0, g / 20.0)
            } else {
                0.0
            }
        };
        let kl = tan_k(geo(&e.fl), fs_int);
        w[EQ_LOW_B] = q16(kl / (1.0 + kl));
        w[EQ_LOW_A] = q16((1.0 - kl) / (1.0 + kl));
        let kh = math::tan(PI32 * geo(&e.fh) / rate);
        w[EQ_HIGH_K] = q16((kh + kh) / (kh + 1.0));
        let kd = math::tan(PI32 * geo(&e.fd) / rate);
        w[EQ_DC_K] = q16((kd + kd) / (kd + 1.0));
        let scale = w[EQ_DC_K] as f64 * -0.5 * P_NEG_15 + 1.0;
        w[EQ_LOW_G] = q16(scale * db(&e.gl));
        w[EQ_DIR_G] = q16(scale * db(&e.gd));
        w[EQ_HIGH_G] = q16(scale * db(&e.gh));
    }
    if p.speaker == 1 {
        let s1 = section(0.0, 0.0, 1.0, 5800.0, 0.92_f32 as f64, fs_int);
        let s2 = section(1430.945, 1.734767, 1.645954, 1770.302, 1.400885, fs_int);
        w[SPK1_B0] = s1[0];
        w[SPK1_B1] = s1[1];
        w[SPK1_A1] = s1[3];
        w[SPK1_A2] = s1[4];
        w[SPK2_B0] = s2[0];
        w[SPK2_B1] = s2[1];
        w[SPK2_B2] = s2[2];
        w[SPK2_A1] = s2[3];
        w[SPK2_A2] = s2[4];
        w[SPK_DAMP] = q16(0.5 / (0.8_f32 as f64));
        w[SPK_HP_F] = q16(one_pole(60.0, rate));
        w[SPK_LP] = q16(one_pole(3350.0, rate));
    } else if p.speaker == 2 {
        let s1 = section(0.0, 0.0, 1.0, 4300.0, 1.1_f32 as f64, fs_int);
        let s2 = section(828.3597, 0.912838, 1.300046, 876.0021, 0.420153, fs_int);
        w[SPK1_B0] = s1[0];
        w[SPK1_B1] = s1[1];
        w[SPK1_A1] = s1[3];
        w[SPK1_A2] = s1[4];
        w[SPK2_B0] = s2[0];
        w[SPK2_B1] = s2[1];
        w[SPK2_B2] = s2[2];
        w[SPK2_A1] = s2[3];
        w[SPK2_A2] = s2[4];
        w[SPK_DAMP] = q16(0.5 / 2.0);
        w[SPK_HP_F] = q16(one_pole(105.0, rate));
        w[SPK_LP] = q16(one_pole(7600.0, rate));
    } else {
        w[SPK1_B1] = 8192;
        w[SPK2_B0] = 8192;
        w[SPK_DAMP] = q16(0.5 / (0.7_f32 as f64));
        w[SPK_HP_F] = q16(one_pole(2.0, rate));
        w[SPK_LP] = 32767;
    }
    w[DLY_TIME] = -32767;
    w[DRY_L] = 16384;
    w[DRY_R] = 16384;
    if p.delay == 1 || p.delay == 2 {
        let sec = 0.075 + (p.time as f64 / 127.0) * 0.6;
        w[DLY_TIME] = (rate * sec + -32768.0 + 0.5) as i32;
        w[FB] = if p.delay == 1 { (math::powf(10.0, -sec / (0.8_f32 as f64)) * 16384.0) as i32 } else { 0 };
        let cv = p.control as f64 / 127.0;
        let dry = cos_level(cv * 0.5);
        let wet = cos_level(1.0 + cv * -0.5);
        w[DRY_L] = (dry * 16384.0) as i32;
        w[DRY_R] = (dry * 16384.0) as i32;
        w[WET_L] = (wet * 16384.0) as i32;
        w[WET_R] = ((if p.delay == 1 { -wet } else { wet }) * 16384.0) as i32;
    }
    w[OUT_L] = q16(2.0 * (0.7937005_f32 as f64) * volume(p.level as f64 / 127.0) - 1.0);
    w[OUT_R] = w[OUT_L];
    w
}

#[derive(Clone, Copy, Default)]
struct State {
    phs_out: f64,
    x1: f64,
    eq_lp: f64,
    eq_hp: f64,
    eq_dc: f64,
    ap1: f64,
    ap1x: f64,
    ap2: f64,
    prs_out: f64,
    dc: f64,
    s1x1: f64,
    s1x2: f64,
    s1y1: f64,
    s1y2: f64,
    s2y1: f64,
    s2y2: f64,
    bp: f64,
    lp: f64,
    spk_out: f64,
    dst_out: f64,
    tap1: f64,
    loop_lp: f64,
    loop_hp: f64,
    env: f64,
    lvl: f64,
    gain1: f64,
    gain2: f64,
}

impl State {
    #[inline]
    fn zero(&self) -> bool {
        self.phs_out == 0.0
            && self.x1 == 0.0
            && self.eq_lp == 0.0
            && self.eq_hp == 0.0
            && self.eq_dc == 0.0
            && self.ap1 == 0.0
            && self.ap1x == 0.0
            && self.ap2 == 0.0
            && self.prs_out == 0.0
            && self.dc == 0.0
            && self.s1x1 == 0.0
            && self.s1x2 == 0.0
            && self.s1y1 == 0.0
            && self.s1y2 == 0.0
            && self.s2y1 == 0.0
            && self.s2y2 == 0.0
            && self.bp == 0.0
            && self.lp == 0.0
            && self.spk_out == 0.0
            && self.dst_out == 0.0
            && self.tap1 == 0.0
            && self.loop_lp == 0.0
            && self.loop_hp == 0.0
    }
}

pub struct AmpChain {
    rate: f64,
    line_len: usize,
    s: State,
    ptr: usize,
    line_sound: isize,
    g_atk: f64,
    g_rel: f64,
    d_frac: f64,
    d_int: i32,
    cur: [f64; NUM_WORDS],
    tgt: [f64; NUM_WORDS],
    rate_common: f64,
    rate_speaker: f64,
    rate_time: f64,
    delay_seconds: f64,
    settled: bool,
    first: bool,
    quiet: bool,
    delay_on: bool,
    still: bool,
    last: [f32; 11],
    curve: [f64; 1025],
}

impl AmpChain {
    fn buffer_samples(rate: f64) -> usize {
        let mut n = 1usize;
        let need = math::ceil(0.675 * rate) as usize + 4;
        while n < need {
            n <<= 1;
        }
        n
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..11 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        let tenths = |i: usize| math::lround((self.last[i].clamp(0.0, 10.0) * 10.0) as f64) as i32;
        let pick = |i: usize, hi: i32| (math::lround(self.last[i] as f64) as i32).clamp(0, hi);
        let p = Setting {
            sus: tenths(0),
            dist: pick(1, 2),
            drive: tenths(2),
            eq: pick(3, 1),
            tone: tenths(4),
            presence: tenths(5),
            speaker: pick(6, 2),
            delay: pick(7, 2),
            control: pick(8, 127),
            time: pick(9, 127),
            level: pick(10, 127),
        };
        let w = compute_words(&p, self.rate);
        for k in 0..NUM_WORDS {
            self.tgt[k] = w[k] as f64 / 32768.0;
        }
        if self.first {
            self.cur = self.tgt;
        }
        self.first = false;
        self.settled = false;
        let per = 44100.0 / self.rate;
        self.rate_common = 1.0_f64.min(P_NEG_9 * per);
        self.rate_speaker = 1.0_f64.min(0.21875 * per);
        self.rate_time = RATE_TIME_BASE * per;
        self.delay_seconds = if p.delay != 0 { 0.075 + 0.6 * (p.time as f64 / 127.0) } else { 0.0 };
    }

    fn glide(&mut self, n: usize) {
        let mut done = true;
        for k in 0..NUM_WORDS {
            if self.cur[k] == self.tgt[k] {
                continue;
            }
            for _ in 0..n {
                let d = self.tgt[k] - self.cur[k];
                if (-1e-8..=1e-8).contains(&d) {
                    self.cur[k] = self.tgt[k];
                    break;
                }
                if k == DLY_TIME {
                    let (_, e) = math::frexp(d);
                    self.cur[k] += 0.25_f64.min(self.rate_time * math::ldexp(1.0, 2 - e)) * d;
                } else {
                    self.cur[k] += d * if speaker_rate(k) { self.rate_speaker } else { self.rate_common };
                }
            }
            done = done && self.cur[k] == self.tgt[k];
        }
        self.settled = done;
    }

    fn prepare(&mut self) {
        self.g_atk = exp_gain(fix_word(self.cur[CMP_ATK]));
        self.g_rel = exp_gain(fix_word(self.cur[CMP_REL]));
        let pos = 131072.0 * clip(self.cur[DLY_TIME] * 0.25);
        let fl = math::floor(pos);
        self.d_int = fl as i32;
        self.d_frac = pos - fl;
    }

    #[inline]
    fn follow(&mut self, x: f64) {
        let c = &self.cur;
        let e = clip_up(2.0 * (x.abs() + c[CMP_SUS] * -0.5));
        let d = e + c[CMP_FB] * self.s.env;
        self.s.env = clip(self.s.env + clip(d * 0.25) * if d < 0.0 { self.g_rel } else { self.g_atk });
        self.s.lvl = 32.0 / 32768.0 - (c[CMP_SUS] * self.s.lvl - self.s.lvl);
    }

    #[inline]
    fn gain_word(&self, env: f64) -> i32 {
        let h = 2.0 * (-0.5 + self.s.lvl * env);
        let idx = if h < -1.0 { -512.0 } else { h.min(TOP) * 512.0 };
        let fl = math::floor(idx);
        let k = (512 + fl as i32) as usize;
        let curve = self.curve[k] + (idx - fl) * (self.curve[k + 1] - self.curve[k]);
        fix_word(curve)
    }

    #[inline]
    fn detect(&mut self, x: f64) -> f64 {
        self.follow(x);
        let make = clip(2.0 * (self.s.lvl * self.cur[CMP_LVL]));
        let gw = self.gain_word(self.s.env);
        soft(256.0 * (make * clip((x + x) * exp_gain(gw))))
    }

    #[inline]
    fn still_after(&self, was: &State) -> bool {
        self.gain_word(self.s.env) >= self.gain_word(0.0) - 1
            && (self.s.lvl - was.lvl).abs() <= 1e-12
            && (self.s.gain1 - was.gain1).abs() <= 1e-12
            && (self.s.gain2 - was.gain2).abs() <= 1e-12
    }

    fn front(&mut self, left: &[f32; BLOCK], right: &[f32; BLOCK], a: &mut [f64; BLOCK]) {
        let k = 16.0 * (512.0 / 32768.0) * INSERTION_LEVEL;
        let mix = self.cur[CMP_MIX];
        let w = self.cur[WAH_DRY] * 0.5 * 4.0;
        let ph = self.cur[PHS_IN];
        if mix == 0.0 {
            for i in 0..BLOCK {
                a[i] = ph * clip(w * clip(0.5 * clip(k * (left[i] as f64 + right[i] as f64)) * 0.25));
            }
        } else {
            for i in 0..BLOCK {
                let x = clip(k * (left[i] as f64 + right[i] as f64));
                let det = self.detect(x);
                a[i] = ph * clip(w * clip((0.5 * x + mix * (x - det)) * 0.25));
            }
        }
    }

    fn distort(&mut self, a: &[f64; BLOCK], b: &mut [f64; BLOCK]) {
        let c = &self.cur;
        if c[DST_ON] == 0.0 {
            b[0] = self.s.phs_out;
            b[1..BLOCK].copy_from_slice(&a[..(BLOCK - 1)]);
            self.s.x1 = a[BLOCK - 2];
            self.s.phs_out = a[BLOCK - 1];
            return;
        }
        let mut t = self.s;
        let on = c[DST_ON];
        let fall = c[DC_FALL];
        let rise = c[DC_RISE];
        for i in 0..BLOCK {
            let x = if i != 0 { a[i - 1] } else { t.phs_out };
            let lo = c[EQ_LOW_B] * (t.x1 + x) + c[EQ_LOW_A] * t.eq_lp;
            let hs = t.eq_hp + c[EQ_HIGH_K] * (x - t.eq_hp);
            let t12 = c[EQ_LOW_G] * lo - t.eq_dc + c[EQ_DIR_G] * x + c[EQ_HIGH_G] * (x - 0.5 * (t.eq_hp + hs));
            t.eq_lp = lo;
            t.eq_hp = hs;
            t.x1 = x;
            t.eq_dc += c[EQ_DC_K] * t12;
            let v = soft(8.0 * (t12 * c[DRIVE]));
            t.gain1 = c[SAT1_A] + (t.gain1 * (c[SAT1_AM1] + (c[SAT1_AM1] * v).abs())).abs();
            let u = clip(256.0 * (c[SAT1_OUT] * (v * t.gain1).max(c[DST_FLOOR])));
            let y = clip((u - 0.5 * u * u.abs()) * 0.5);
            let a1 = t.ap1x + c[PRS_AP1] * (t.ap1 - y);
            let a2 = t.ap1 + c[PRS_AP2] * (t.ap2 - a1);
            t.ap1x = y;
            t.ap1 = a1;
            t.ap2 = a2;
            t.prs_out += c[PRS_LP] * (clip(2.0 * (y + c[PRS_MIX] * (a2 - y))) - t.prs_out);
            let t94 = t.prs_out - t.dc;
            t.dc += if t94 < 0.0 { fall } else { rise } * t94;
            t.gain2 = c[SAT2_A] + (t.gain2 * (c[SAT2_AM1] + (c[SAT2_AM1] * t94).abs())).abs();
            let x2 = soft(256.0 * (c[SAT2_OUT] * (t94 * t.gain2)));
            let y1 = clip(4.0 * ((t.s1x1 * c[SPK1_B1] + c[SPK1_B0] * (t.s1x2 + x2)) * 0.0625 + c[SPK1_A1] * t.s1y1 + c[SPK1_A2] * t.s1y2));
            let z = clip(4.0 * (t.s1y1 * c[SPK2_B1] + c[SPK2_B2] * t.s1y2 + c[SPK2_B0] * y1 + c[SPK2_A1] * t.s2y1 + c[SPK2_A2] * t.s2y2));
            t.s1x2 = t.s1x1;
            t.s1x1 = x2;
            t.s1y2 = t.s1y1;
            t.s1y1 = y1;
            t.s2y2 = t.s2y1;
            t.s2y1 = z;
            let hp = z - (t.lp + 2.0 * c[SPK_DAMP] * t.bp);
            t.bp += c[SPK_HP_F] * hp;
            t.lp += c[SPK_HP_F] * t.bp;
            t.spk_out += c[SPK_LP] * (hp - t.spk_out);
            b[i] = x + on * (x - t.spk_out);
        }
        t.phs_out = a[BLOCK - 1];
        self.s = t;
    }

    fn echo(&mut self, b: &[f64; BLOCK], line: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let c = &self.cur;
        let on = c[WET_L] != 0.0 || c[WET_R] != 0.0 || c[FB] != 0.0;
        if on != self.delay_on {
            self.delay_on = on;
            line[..self.line_len].fill(0.0);
            self.line_sound = 0;
            self.s.tap1 = 0.0;
            self.s.loop_lp = 0.0;
            self.s.loop_hp = 0.0;
        }
        let mut din = [0.0f64; BLOCK];
        let mut wet = [0.0f64; BLOCK];
        din[0] = self.s.dst_out;
        din[1..BLOCK].copy_from_slice(&b[..(BLOCK - 1)]);
        self.s.dst_out = b[BLOCK - 1];
        if on {
            let mask = (self.line_len - 1) as isize;
            let mut tap1 = self.s.tap1;
            let mut lp = self.s.loop_lp;
            let mut hp_s = self.s.loop_hp;
            for i in 0..BLOCK {
                self.ptr = ((self.ptr as isize - 1) & mask) as usize;
                let base = self.ptr as isize + 32768 + self.d_int as isize;
                let p = line[(base & mask) as usize] as f64;
                let q = line[((base + 1) & mask) as usize] as f64;
                let tap = p + self.d_frac * (q - p);
                let w = c[LOOP_B] * (tap1 + tap) + c[LOOP_A] * lp;
                tap1 = tap;
                lp = w;
                let hs = hp_s + c[LOOP_HP] * (w - hp_s);
                let back = clip((w - 0.5 * (hp_s + hs)) * 0.5);
                hp_s = hs;
                let inp = soft(2.0 * (din[i] + c[FB] * back)) as f32;
                self.line_sound += (inp != 0.0) as isize - (line[self.ptr] != 0.0) as isize;
                line[self.ptr] = inp;
                wet[i] = 0.25 * w;
            }
            self.s.tap1 = tap1;
            self.s.loop_lp = lp;
            self.s.loop_hp = hp_s;
        }
        let g_l = 16.0 * (1.0 + c[OUT_L]);
        let g_r = 16.0 * (1.0 + c[OUT_R]);
        let up = 1.0 / INSERTION_LEVEL;
        for i in 0..BLOCK {
            left[i] = (clip(g_l * (c[WET_L] * wet[i] + c[DRY_L] * din[i])) * up).clamp(-1.0, 1.0) as f32;
            right[i] = (clip(g_r * (c[WET_R] * wet[i] + c[DRY_R] * din[i])) * up).clamp(-1.0, 1.0) as f32;
        }
    }
}

impl Kernel for AmpChain {
    const PARAMS: usize = 11;

    fn memory(rate: f64) -> usize {
        Self::buffer_samples(rate)
    }

    fn new(rate: f64) -> Self {
        AmpChain {
            rate,
            line_len: Self::buffer_samples(rate),
            s: State::default(),
            ptr: 0,
            line_sound: 0,
            g_atk: 0.0,
            g_rel: 0.0,
            d_frac: 0.0,
            d_int: 0,
            cur: [0.0; NUM_WORDS],
            tgt: [0.0; NUM_WORDS],
            rate_common: 0.0,
            rate_speaker: 0.0,
            rate_time: 0.0,
            delay_seconds: 0.0,
            settled: false,
            first: true,
            quiet: false,
            delay_on: false,
            still: false,
            last: [0.0; 11],
            curve: make_curve_table(),
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..self.line_len].fill(0.0);
        self.ptr = 0;
        self.line_sound = 0;
        self.s = State::default();
        self.last = [f32::NAN; 11];
        self.settled = false;
        self.first = true;
        self.quiet = false;
        self.delay_on = false;
        self.still = false;
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let mut silent = true;
        for i in 0..BLOCK {
            silent = silent && left[i] == 0.0 && right[i] == 0.0;
        }
        if !self.settled {
            self.glide(BLOCK);
        }
        self.prepare();
        let was = self.s;
        if silent && self.quiet {
            for _ in 0..BLOCK {
                if self.cur[CMP_MIX] != 0.0 {
                    self.follow(0.0);
                }
                if self.cur[DST_ON] != 0.0 {
                    self.s.gain1 = self.cur[SAT1_A] + (self.s.gain1 * self.cur[SAT1_AM1]).abs();
                    self.s.gain2 = self.cur[SAT2_A] + (self.s.gain2 * self.cur[SAT2_AM1]).abs();
                }
            }
            self.still = self.still_after(&was);
            return;
        }
        let mut a = [0.0f64; BLOCK];
        let mut b = [0.0f64; BLOCK];
        self.front(left, right, &mut a);
        self.distort(&a, &mut b);
        self.echo(&b, memory, left, right);
        self.quiet = silent && self.s.zero() && self.line_sound == 0;
        self.still = silent && self.still_after(&was);
    }

    fn quiet_seconds(&self) -> f64 {
        self.delay_seconds + 0.1
    }

    fn at_rest(&self) -> bool {
        self.settled && self.still
    }
}
