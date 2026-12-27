// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reverb 1 (C++: effects/Reverb1.h), ported statement by statement.
//! The four presets, damping, filter coefficients and block interpolators keep the
//! reference's float/double precision and operation order.
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

// Reverb1.h:122-125: revbits, max_rev_dly, rev_tap_bits and rev_taps.
const MAX_REV_DLY: usize = 1 << 15;
const REV_TAP_BITS: usize = 4;
const REV_TAPS: usize = 1 << REV_TAP_BITS;
const DELAY_LEN: usize = REV_TAPS * MAX_REV_DLY;
/// The Pre-Delay's longest time, in seconds (its parameter's top, 2^5). Its line is its own: the reference shares the
/// taps' length, which wraps a Pre-Delay over 0.68 s at 48 kHz to a shorter one.
const MAX_PREDELAY: f64 = 32.0;
fn pre_len(rate: f64) -> usize {
    (MAX_PREDELAY * rate) as usize + 2
}

/// Reverb1.h:336-429, loadpreset's four delay_time tables.
const PRESETS: [[i32; REV_TAPS]; 4] = [
    [1339934, 962710, 1004427, 1103966, 1198575, 1743348, 1033425, 933313, 949407, 1402754, 1379894, 1225304, 1135598, 1402107, 956152, 1137737],
    [1265607, 844703, 856159, 1406425, 786608, 1163557, 1091206, 1129434, 1270379, 896997, 1415393, 782808, 868582, 1234463, 1000336, 968299],
    [1293101, 1334867, 1178781, 1850949, 1663760, 1982922, 1211021, 1824481, 1520266, 1351822, 1102711, 1513696, 1057618, 1671799, 1406360, 1170468],
    [1833435, 2462309, 2711583, 2219764, 1664194, 2109157, 1626137, 1434473, 2271242, 1621375, 1831218, 2640903, 1577737, 1871624, 2439164, 1427343],
];

/// lipol_sse<16, false> from BlockInterpolators.h:82-323.
#[derive(Clone, Copy)]
struct Lipol {
    target: f32,
    current: f32,
    line: [f32; BLOCK],
}
impl Default for Lipol {
    fn default() -> Self {
        Lipol { target: 0.0, current: 0.0, line: [0.0; BLOCK] }
    }
}
impl Lipol {
    fn set_target(&mut self, f: f32) {
        self.current = self.target;
        self.target = f;
        self.update_line();
    }
    fn set_target_smoothed(&mut self, f: f32) {
        self.current = self.target;
        let p1 = 0.25f32 * f;
        let p2 = 0.75f32 * self.target;
        self.target = p1 + p2;
        self.update_line();
    }
    fn instantize(&mut self) {
        let t = self.target;
        self.set_target_instant(t);
    }
    fn set_target_instant(&mut self, f: f32) {
        self.target = f;
        self.current = f;
        self.update_line();
    }
    fn update_line(&mut self) {
        // BlockInterpolators.h:311-322, including the four-lane quarter steps.
        let dy0 = (self.target - self.current) * 0.25f32;
        let quarters = [0.25f32, 0.5, 0.75, 1.0];
        let mut dy = [dy0 * quarters[0], dy0 * quarters[1], dy0 * quarters[2], dy0 * quarters[3]];
        for group in 0..4 {
            for lane in 0..4 {
                self.line[group * 4 + lane] = self.current + dy[lane];
            }
            for lane in 0..4 {
                dy[lane] += dy0;
            }
        }
        self.current = self.target;
    }
}

#[derive(Clone, Copy, Default)]
struct Lag {
    v: f64,
    target: f64,
}
impl Lag {
    // BiquadFilter.h:63: v = v * (1 - .004) + target * .004.
    fn process(&mut self) {
        self.v = self.v * 0.996 + self.target * 0.004;
    }
    fn new_value(&mut self, f: f64) {
        self.target = f;
    }
    fn start_value(&mut self, f: f64) {
        self.target = f;
        self.v = f;
    }
    fn instantize(&mut self) {
        self.v = self.target;
    }
    fn clear(&mut self) {
        self.v = 0.0;
        self.target = 0.0;
    }
}

/// BiquadFilter.h's double-precision transposed filter and per-sample coefficient lag.
#[derive(Clone, Copy)]
struct Biquad {
    a1: Lag,
    a2: Lag,
    b0: Lag,
    b1: Lag,
    b2: Lag,
    reg0: [f64; 2],
    reg1: [f64; 2],
    first_run: bool,
}
impl Default for Biquad {
    fn default() -> Self {
        Biquad {
            a1: Lag::default(),
            a2: Lag::default(),
            b0: Lag::default(),
            b1: Lag::default(),
            b2: Lag::default(),
            reg0: [0.0; 2],
            reg1: [0.0; 2],
            first_run: true,
        }
    }
}
impl Biquad {
    // BiquadFilter.h:479-503, set_coef.
    fn set_coef(&mut self, a0: f64, a1: f64, a2: f64, b0: f64, b1: f64, b2: f64) {
        let a0inv = 1.0 / a0;
        let b0 = b0 * a0inv;
        let b1 = b1 * a0inv;
        let b2 = b2 * a0inv;
        let a1 = a1 * a0inv;
        let a2 = a2 * a0inv;
        if self.first_run {
            self.a1.start_value(a1);
            self.a2.start_value(a2);
            self.b0.start_value(b0);
            self.b1.start_value(b1);
            self.b2.start_value(b2);
            self.first_run = false;
        }
        self.a1.new_value(a1);
        self.a2.new_value(a2);
        self.b0.new_value(b0);
        self.b1.new_value(b1);
        self.b2.new_value(b2);
    }
    fn coeff_instantize(&mut self) {
        self.a1.instantize();
        self.a2.instantize();
        self.b0.instantize();
        self.b1.instantize();
        self.b2.instantize();
    }
    // BiquadFilter.h:219-231, suspend.
    fn suspend(&mut self) {
        self.reg0 = [0.0; 2];
        self.reg1 = [0.0; 2];
        self.first_run = true;
        self.a1.clear();
        self.a2.clear();
        self.b0.clear();
        self.b1.clear();
        self.b2.clear();
    }
    // BiquadFilter.h:599-632, process_block(float *, float *).
    fn process_block(&mut self, left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        for k in 0..BLOCK {
            self.a1.process();
            self.a2.process();
            self.b0.process();
            self.b1.process();
            self.b2.process();
            let input = left[k] as f64;
            let op = input * self.b0.v + self.reg0[0];
            self.reg0[0] = input * self.b1.v - self.a1.v * op + self.reg1[0];
            self.reg1[0] = input * self.b2.v - self.a2.v * op;
            left[k] = op as f32;
            let input = right[k] as f64;
            let op = input * self.b0.v + self.reg0[1];
            self.reg0[1] = input * self.b1.v - self.a1.v * op + self.reg1[1];
            self.reg1[1] = input * self.b2.v - self.a2.v * op;
            right[k] = op as f32;
        }
        flush_denormal(&mut self.reg0[0]);
        flush_denormal(&mut self.reg1[0]);
        flush_denormal(&mut self.reg0[1]);
        flush_denormal(&mut self.reg1[1]);
    }
    // BiquadFilter.h:298-311, coeff_HP.
    fn coeff_hp(&mut self, omega: f64, q: f64) {
        if omega > math::PI {
            self.set_coef(1.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        } else {
            let cosi = math::cos(omega);
            let sinu = math::sin(omega);
            let alpha = sinu / (2.0 * q);
            let b0 = (1.0 + cosi) * 0.5;
            let b1 = -(1.0 + cosi);
            let b2 = (1.0 + cosi) * 0.5;
            let a0 = 1.0 + alpha;
            let a1 = -2.0 * cosi;
            let a2 = 1.0 - alpha;
            self.set_coef(a0, a1, a2, b0, b1, b2);
        }
    }
    // BiquadFilter.h:275-296, coeff_LP2B.
    fn coeff_lp2b(&mut self, omega: f64, q: f64) {
        if omega > math::PI {
            self.set_coef(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        } else {
            let w_sq = omega * omega;
            let den = (w_sq * w_sq) + (math::PI * math::PI * math::PI * math::PI) + w_sq * (math::PI * math::PI) * (1.0 / q - 2.0);
            let g1 = 1.0f64.min(math::sqrt((w_sq * w_sq) / den) * 0.5);
            let cosi = math::cos(omega);
            let sinu = math::sin(omega);
            let alpha = sinu / (2.0 * q);
            let a = 2.0 * math::sqrt(g1) * math::sqrt(2.0 - g1);
            let b0 = (1.0 - cosi + g1 * (1.0 + cosi) + a * sinu) * 0.5;
            let b1 = 1.0 - cosi - g1 * (1.0 + cosi);
            let b2 = (1.0 - cosi + g1 * (1.0 + cosi) - a * sinu) * 0.5;
            let a0 = 1.0 + alpha;
            let a1 = -2.0 * cosi;
            let a2 = 1.0 - alpha;
            self.set_coef(a0, a1, a2, b0, b1, b2);
        }
    }
}

fn flush_denormal(d: &mut f64) {
    // BiquadFilter.h:76-82.
    if d.abs() < 1e-30 {
        *d = 0.0;
    }
}

// OscairnConfig.h:85-88, noteToPitchIgnoringTuning.
fn note_to_pitch(p: f32) -> f32 {
    math::powf(2.0, (p / 12.0f32) as f64) as f32
}

// OscairnConfig.h:95, dbToLinear.
fn db_to_linear(f: f32) -> f32 {
    math::powff(10.0, f / 20.0f32)
}

// BiquadFilter.h:204-209, calc_omega, with OscairnConfig's adapter.
fn calc_omega(rate: f64, scfreq: f64) -> f64 {
    let p = (12.0f32 as f64 * scfreq) as f32;
    let pitch = note_to_pitch(p);
    (2.0 * math::PI) * 440.0 * pitch as f64 * (1.0 / rate)
}

// Reverb1.h processBlock passes floatValue(...) * (1.f / 12.f) to calc_omega.
fn param_omega(rate: f64, value: f32) -> f64 {
    calc_omega(rate, (value * (1.0f32 / 12.0f32)) as f64)
}

fn square(x: f64) -> f64 {
    x * x
}

impl Biquad {
    // BiquadFilter.h:397-460, coeff_peakEQ and coeff_orfanidisEQ.
    fn coeff_peak_eq(&mut self, omega: f64, bw: f64, gain: f64) {
        let g = db_to_linear(gain as f32) as f64;
        let gb = db_to_linear((gain * 0.5) as f32) as f64;
        self.coeff_orfanidis_eq(omega, bw, g, gb, 1.0);
    }
    fn coeff_orfanidis_eq(&mut self, omega: f64, mut bw: f64, mut g: f64, gb: f64, g0: f64) {
        if !(omega.is_finite() && bw.is_finite() && g.is_finite() && gb.is_finite() && g0.is_finite()) {
            self.set_coef(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        let mut w0 = omega.max(1e-6);
        bw = 0.0001f64.max(bw);
        let dww = 2.0 * w0 * math::sinh((math::ln(2.0) / 2.0) * bw);
        if (g - g0).abs() > 0.00001 {
            const FLOOR: f64 = 1e-18;
            let f = (g * g - gb * gb).abs().max(FLOOR);
            let mut g00 = (g * g - g0 * g0).abs().max(FLOOR);
            let mut f00 = (gb * gb - g0 * g0).abs();
            let num = g0 * g0 * square(w0 * w0 - (math::PI * math::PI)) + g * g * f00 * (math::PI * math::PI) * dww * dww / f;
            let den = (square(w0 * w0 - math::PI * math::PI) + f00 * math::PI * math::PI * dww * dww / f).max(FLOOR);
            let g1 = math::sqrt((num / den).max(0.0));
            if omega >= math::PI {
                g = g1 * 0.9999;
                w0 = math::PI - 0.00001;
                g00 = (g * g - g0 * g0).abs().max(FLOOR);
                f00 = (gb * gb - g0 * g0).abs();
            }
            let g01 = (g * g - g0 * g1).abs();
            let g11 = (g * g - g1 * g1).abs();
            let f01 = (gb * gb - g0 * g1).abs();
            let f11 = (gb * gb - g1 * g1).abs().max(FLOOR);
            let w2 = math::sqrt(g11 / g00) * square(math::tan(w0 / 2.0));
            // The reference calls powf here, so its exponent is rounded to float first.
            let w_lower = (w0 * math::powff(2.0, (-0.5 * bw) as f32) as f64).clamp(1e-6, math::PI - 1e-5);
            let w_upper = 2.0 * math::atan(math::sqrt(f00 / f11) * math::sqrt(g11 / g00) * square(math::tan(w0 / 2.0)) / math::tan(w_lower / 2.0).max(FLOOR));
            let dw = (w_upper - w_lower).abs().min(math::PI - 1e-5);
            let dw_big = (1.0 + math::sqrt(f00 / f11) * w2) * math::tan(dw / 2.0);
            let c = f11 * dw_big * dw_big - 2.0 * w2 * (f01 - math::sqrt(f00 * f11));
            let d = 2.0 * w2 * (g01 - math::sqrt(g00 * g11));
            let a = math::sqrt(((c + d) / f).max(0.0));
            let b = math::sqrt(((g * g * c + gb * gb * d) / f).max(0.0));
            let a0 = 1.0 + w2 + a;
            let a1 = -2.0 * (1.0 - w2);
            let a2 = 1.0 + w2 - a;
            let b0 = g1 + g0 * w2 + b;
            let b1 = -2.0 * (g1 - g0 * w2);
            let b2 = g1 - b + g0 * w2;
            if a0.is_finite() && a1.is_finite() && a2.is_finite() && b0.is_finite() && b1.is_finite() && b2.is_finite() && a0.abs() > FLOOR {
                self.set_coef(a0, a1, a2, b0, b1, b2);
            } else {
                self.set_coef(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            }
        } else {
            self.set_coef(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        }
    }
}

pub mod params {
    pub const PREDELAY: usize = 0;
    pub const SHAPE: usize = 1;
    pub const ROOM_SIZE: usize = 2;
    pub const DECAY_TIME: usize = 3;
    pub const DAMPING: usize = 4;
    pub const LOW_CUT: usize = 5;
    pub const PEAK_FREQ: usize = 6;
    pub const PEAK_GAIN: usize = 7;
    pub const HIGH_CUT: usize = 8;
    pub const MIX: usize = 9;
    pub const WIDTH: usize = 10;
    pub const COUNT: usize = 11;
}

/// Reverb 1's state; the two large arrays (the taps' lines, then the Pre-Delay's) live in the host-provided memory slice.
pub struct Reverb1 {
    rate: f64,
    delay_time: [i32; REV_TAPS],
    delay_fb: [f32; REV_TAPS],
    out_tap: [f32; REV_TAPS],
    delay_pan_l: [f32; REV_TAPS],
    delay_pan_r: [f32; REV_TAPS],
    delay_pos: i32,
    pre_len: usize,
    /// The Pre-Delay line's newest sample, and how many it holds: older ones read as silence, so clearing the line
    /// costs nothing.
    pre_pos: usize,
    pre_held: usize,
    pre_delay: usize,
    shape: i32,
    last_room: f32,
    last_decay: f32,
    band1: Biquad,
    locut: Biquad,
    hicut: Biquad,
    mix: Lipol,
    width_s: Lipol,
    b: i32,
    // Reverb1.h:156, db60 = powf(10.f, 0.05f * -60.f).
    db60: f32,
}

impl Reverb1 {
    fn clear_buffers(&mut self, memory: &mut [f32]) {
        memory[..DELAY_LEN].fill(0.0);
        self.pre_held = 0;
    }
    fn update_filters(&mut self, p: &[f32; MAX_PARAMS]) {
        // Reverb1.h:178-181 and 232-235.
        self.band1.coeff_peak_eq(param_omega(self.rate, p[params::PEAK_FREQ]), 2.0, p[params::PEAK_GAIN] as f64);
        self.locut.coeff_hp(param_omega(self.rate, p[params::LOW_CUT]), 0.5);
        self.hicut.coeff_lp2b(param_omega(self.rate, p[params::HIGH_CUT]), 0.5);
    }
    fn loadpreset(&mut self, id: i32, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        if self.shape != id {
            self.clear_buffers(memory);
        }
        self.shape = id;
        // Reverb1.h:343-417, the selected loadpreset case.
        let preset = match id {
            0 => Some(&PRESETS[0]),
            1 => Some(&PRESETS[1]),
            2 => Some(&PRESETS[2]),
            3 => Some(&PRESETS[3]),
            _ => None,
        };
        if let Some(preset) = preset {
            self.delay_time[..REV_TAPS].copy_from_slice(&preset[..REV_TAPS]);
        }
        // Reverb1.h:419-427, including the float multiply and truncation to int.
        for t in 0..REV_TAPS {
            self.delay_time[t] = (2.0f32 * p[params::ROOM_SIZE] * self.delay_time[t] as f32) as i32;
        }
        self.last_room = p[params::ROOM_SIZE];
        self.update_rtime(p);
    }
    fn update_rtime(&mut self, p: &[f32; MAX_PARAMS]) {
        // Reverb1.h:431-440. ringout_time is host metadata, not a signal-path value;
        // OscairnEffects.cpp uses the wrapped-line bound for quietSeconds instead.
        for t in 0..REV_TAPS {
            let decay = math::powff(2.0, p[params::DECAY_TIME]);
            let denominator = 256.0f32 as f64 * self.rate * decay as f64;
            let exponent = self.delay_time[t] as f64 / denominator;
            self.delay_fb[t] = math::powff(self.db60, exponent as f32);
        }
        self.last_decay = p[params::DECAY_TIME];
    }
}

impl Kernel for Reverb1 {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        DELAY_LEN + pre_len(rate)
    }
    fn new(rate: f64) -> Self {
        Reverb1 {
            rate,
            delay_time: [0; REV_TAPS],
            delay_fb: [0.0; REV_TAPS],
            out_tap: [0.0; REV_TAPS],
            delay_pan_l: [0.0; REV_TAPS],
            delay_pan_r: [0.0; REV_TAPS],
            delay_pos: 0,
            pre_len: pre_len(rate),
            pre_pos: 0,
            pre_held: 0,
            pre_delay: 0,
            shape: 0,
            last_room: 0.0,
            last_decay: 0.0,
            band1: Biquad::default(),
            locut: Biquad::default(),
            hicut: Biquad::default(),
            mix: Lipol::default(),
            width_s: Lipol::default(),
            b: 0,
            db60: math::powff(10.0, 0.05f32 * -60.0f32),
        }
    }
    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.update_filters(p);
        self.band1.coeff_instantize();
        self.locut.coeff_instantize();
        self.hicut.coeff_instantize();
        self.band1.suspend();
        self.locut.suspend();
        self.hicut.suspend();
        self.b = 0;
        self.loadpreset(0, p, memory);
        // Reverb1.h:192-194 calls loadpreset(0), then update_rsize()->loadpreset(shape).
        let shape = self.shape;
        self.loadpreset(shape, p, memory);
        self.mix.set_target(1.0);
        self.mix.instantize();
        self.width_s.set_target(1.0);
        self.width_s.instantize();
        for t in 0..REV_TAPS {
            let x = t as f32 / (REV_TAPS - 1) as f32;
            let xbp = -1.0f32 + 2.0f32 * x;
            self.out_tap[t] = 0.0;
            // The unsuffixed C++ literals make these square roots double precision.
            self.delay_pan_l[t] = math::sqrt(0.5 - 0.495 * xbp as f64) as f32;
            self.delay_pan_r[t] = math::sqrt(0.5 + 0.495 * xbp as f64) as f32;
        }
        self.delay_pos = 0;
        self.clear_buffers(memory);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        // Reverb1.h:221-237.
        let shape = crate::hall::round_f32(p[params::SHAPE]) as i32;
        if shape != self.shape {
            self.loadpreset(shape, p, memory);
        }
        if self.b == 0 && (p[params::ROOM_SIZE] - self.last_room).abs() > 0.001f32 {
            let shape = self.shape;
            self.loadpreset(shape, p, memory);
        }
        if (p[params::DECAY_TIME] - self.last_decay).abs() > 0.001f32 {
            self.update_rtime(p);
        }
        if self.b == 0 {
            self.update_filters(p);
        }
        self.b = (self.b + 1) & 31;
        self.mix.set_target_smoothed(p[params::MIX]);
        // WidthProvider.h:70-83 with Config::useLinearWidth() == false.
        self.width_s.set_target_smoothed(db_to_linear(p[params::WIDTH]));
        // Reverb1.h:242-244; Config's tempo ratio is one.
        let pitch = note_to_pitch(12.0f32 * p[params::PREDELAY]);
        self.pre_delay = ((self.rate as f32 * pitch * 1.0f32) as usize).min(self.pre_len - 1);
        let dv = p[params::DAMPING].clamp(0.01f32, 0.99f32);
        let damp1 = 1.0f32 - dv;
        let ca = -(2.0f32) / REV_TAPS as f32;
        let (delay, pre) = memory.split_at_mut(DELAY_LEN);
        let pre = &mut pre[..self.pre_len];
        let mut wet_l = [0.0f32; BLOCK];
        let mut wet_r = [0.0f32; BLOCK];
        for k in 0..BLOCK {
            for t in (0..REV_TAPS).step_by(4) {
                let mut new = [0.0f32; 4];
                for j in 0..4 {
                    let dp = self.delay_pos - (self.delay_time[t + j] >> 8);
                    let at = t + j + (((dp & (MAX_REV_DLY as i32 - 1)) as usize) << REV_TAP_BITS);
                    new[j] = delay[at];
                }
                for j in 0..4 {
                    let a = self.out_tap[t + j] * dv;
                    let b = new[j] * damp1;
                    self.out_tap[t + j] = a + b;
                }
            }
            // simd-ops.h:34-39 and Reverb1.h:282-294: pairwise SIMD sums.
            let mut v = [0.0f32; 4];
            for j in 0..4 {
                let a = self.out_tap[j] + self.out_tap[4 + j];
                let b = self.out_tap[8 + j] + self.out_tap[12 + j];
                v[j] = a + b;
            }
            let sum = (v[0] + v[2]) + (v[1] + v[3]);
            let pre_at = if self.pre_pos >= self.pre_delay { self.pre_pos } else { self.pre_pos + self.pre_len } - self.pre_delay;
            let fb = ca * sum + if self.pre_delay < self.pre_held { pre[pre_at] } else { 0.0 };
            self.delay_pos = (self.delay_pos + 1) & (MAX_REV_DLY as i32 - 1);
            self.pre_pos = if self.pre_pos + 1 == self.pre_len { 0 } else { self.pre_pos + 1 };
            self.pre_held = (self.pre_held + 1).min(self.pre_len);
            pre[self.pre_pos] = 0.5f32 * (left[k] + right[k]);
            let mut l_acc = [0.0f32; 4];
            let mut r_acc = [0.0f32; 4];
            for t in (0..REV_TAPS).step_by(4) {
                for j in 0..4 {
                    let ot = self.out_tap[t + j];
                    let a = self.delay_fb[t + j] * (fb + ot);
                    delay[((self.delay_pos as usize) << REV_TAP_BITS) + t + j] = a;
                    l_acc[j] += ot * self.delay_pan_l[t + j];
                    r_acc[j] += ot * self.delay_pan_r[t + j];
                }
            }
            wet_l[k] = (l_acc[0] + l_acc[2]) + (l_acc[1] + l_acc[3]);
            wet_r[k] = (r_acc[0] + r_acc[2]) + (r_acc[1] + r_acc[3]);
        }
        // Reverb1.h:318-327; OscairnConfig never deactivates these parameters.
        self.locut.process_block(&mut wet_l, &mut wet_r);
        self.band1.process_block(&mut wet_l, &mut wet_r);
        self.hicut.process_block(&mut wet_l, &mut wet_r);
        // WidthProvider.h:32-43, encodeMS/multiply_block/decodeMS.
        for k in 0..BLOCK {
            let m = 0.5f32 * (wet_l[k] + wet_r[k]);
            let mut s = 0.5f32 * (wet_l[k] - wet_r[k]);
            s *= self.width_s.line[k];
            wet_l[k] = m + s;
            wet_r[k] = m - s;
        }
        // BlockInterpolators.h:241-260, fade_2_blocks_inplace.
        for k in 0..BLOCK {
            let line = self.mix.line[k];
            let a = left[k] * (1.0f32 - line);
            let b = wet_l[k] * line;
            left[k] = a + b;
            let a = right[k] * (1.0f32 - line);
            let b = wet_r[k] * line;
            right[k] = a + b;
        }
    }
    // OscairnEffects.cpp:121-131, Reverb 1's line-length quiet bound, longer with a Pre-Delay past the taps' line.
    fn quiet_seconds(&self) -> f64 {
        0.1 + (MAX_REV_DLY + self.pre_delay.max(MAX_REV_DLY)) as f64 / self.rate
    }
}
