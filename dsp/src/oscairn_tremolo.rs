// SPDX-License-Identifier: AGPL-3.0-or-later
//! Neutral Oscairn Auto Pan and Tremolo kernels (Mode/Model Slice 10).
//!
//! The modulation equations are ported from the read-only reference
//! `src/oscairn-clap/effects/AutoPan.h` and `Tremolo.h`; the existing Yamaha
//! bridge kernels in `tremolo_rotary.rs` are deliberately not changed. The
//! neutral models use their own output EQ. Its coefficients follow the
//! first-order shelf and peaking designs in `dsp/src/eq.rs`, and ramp over
//! 5 ms (the Slice 10 task's click-free automation requirement). All state,
//! including the modulation delay lines, is inline: `memory()` is zero and
//! processing needs no heap, locks, or standard library.
use crate::eq::{first_order_shelf_at, peaking, Biquad, DESIGN_RATE};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const PAN_LINE_SIZE: usize = 1024; // AutoPan.h:50-51
const FR_FULL_SECONDS: f64 = 124.0 / 44100.0; // AutoPan.h:52-53
const TRI_SCALE: f64 = 2.0 * (32767.0 / 32768.0) * (16383.0 / 32768.0); // AutoPan.h:54-57
const LR_SCALE: f64 = 0.46875 * 32767.0 / 32768.0; // AutoPan.h:57
const LR_OFFSET: f64 = 0.4375; // AutoPan.h:57
const LR_STEPS: [i32; 11] = [45, 50, 65, 80, 95, 110, 130, 150, 170, 200, 755]; // AutoPan.h:58
const TREMOLO_GAIN: f64 = 1.2589254117941673; // Tremolo.h:25-26 (+2 dB)
const FADE_SECONDS: f64 = 0.005; // Slice 10 task: 5 ms EQ ramps
const P_NEG_14: f64 = 1.0 / 16384.0; // AutoPan.h:106-111

pub mod auto_pan_params {
    pub const LFO_SPEED: usize = 0;
    pub const LR_DEPTH: usize = 1;
    pub const FR_DEPTH: usize = 2;
    pub const DIRECTION: usize = 3;
    pub const WAVE: usize = 4;
    pub const LOW_FREQ: usize = 5;
    pub const LOW_GAIN: usize = 6;
    pub const HIGH_FREQ: usize = 7;
    pub const HIGH_GAIN: usize = 8;
    pub const MID_FREQ: usize = 9;
    pub const MID_GAIN: usize = 10;
    pub const MID_WIDTH: usize = 11;
    pub const INPUT_MODE: usize = 12;
    pub const COUNT: usize = 13;
}

pub mod tremolo_params {
    pub const LFO_SPEED: usize = 0;
    pub const AM_DEPTH: usize = 1;
    pub const PM_DEPTH: usize = 2;
    pub const LOW_FREQ: usize = 3;
    pub const LOW_GAIN: usize = 4;
    pub const HIGH_FREQ: usize = 5;
    pub const HIGH_GAIN: usize = 6;
    pub const MID_FREQ: usize = 7;
    pub const MID_GAIN: usize = 8;
    pub const MID_WIDTH: usize = 9;
    pub const PHASE_DIFF: usize = 10;
    pub const INPUT_MODE: usize = 11;
    pub const COUNT: usize = 12;
}

#[derive(Clone, Copy)]
struct EqLayout {
    low_freq: usize,
    low_gain: usize,
    high_freq: usize,
    high_gain: usize,
    mid_freq: usize,
    mid_gain: usize,
    mid_width: usize,
}
const AUTO_PAN_EQ: EqLayout = EqLayout { low_freq: 5, low_gain: 6, high_freq: 7, high_gain: 8, mid_freq: 9, mid_gain: 10, mid_width: 11 };
const TREMOLO_EQ: EqLayout = EqLayout { low_freq: 3, low_gain: 4, high_freq: 5, high_gain: 6, mid_freq: 7, mid_gain: 8, mid_width: 9 };

fn value(p: f32, lo: f32, hi: f32, fallback: f32) -> f64 {
    let v = if p.is_finite() { p } else { fallback };
    (v as f64).clamp(lo as f64, hi as f64)
}
fn stepped(p: f32, lo: i64, hi: i64, fallback: i64) -> i64 {
    let v = if p.is_finite() { p } else { fallback as f32 };
    (math::lround(v as f64)).clamp(lo, hi)
}
fn rate_or_design(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        DESIGN_RATE
    }
}

/// One biquad whose five coefficients move linearly to a new design.
#[derive(Clone, Copy)]
struct RampedBand {
    b: Biquad,
    step: [f64; 5],
    left: usize,
}
impl Default for RampedBand {
    fn default() -> Self {
        Self { b: Biquad::default(), step: [0.0; 5], left: 0 }
    }
}
impl RampedBand {
    fn set(&mut self, d: &Biquad, n: usize, now: bool) {
        let target = [d.b0, d.b1, d.b2, d.a1, d.a2];
        let current = [self.b.b0, self.b.b1, self.b.b2, self.b.a1, self.b.a2];
        if now {
            self.b.b0 = target[0];
            self.b.b1 = target[1];
            self.b.b2 = target[2];
            self.b.a1 = target[3];
            self.b.a2 = target[4];
            self.step = [0.0; 5];
            self.left = 0;
            return;
        }
        let n = n.max(1);
        for i in 0..5 {
            self.step[i] = (target[i] - current[i]) / n as f64;
        }
        self.left = n;
    }
    fn advance(&mut self) {
        if self.left == 0 {
            return;
        }
        self.b.b0 += self.step[0];
        self.b.b1 += self.step[1];
        self.b.b2 += self.step[2];
        self.b.a1 += self.step[3];
        self.b.a2 += self.step[4];
        self.left -= 1;
    }
}

struct RampedEq {
    rate: f64,
    fade_len: usize,
    bands: [RampedBand; 3],
    last: [f32; MAX_PARAMS],
    count: usize,
}
impl RampedEq {
    fn new(rate: f64, count: usize) -> Self {
        let rate = rate_or_design(rate);
        Self { rate, fade_len: (math::lround(FADE_SECONDS * rate).max(1)) as usize, bands: [RampedBand::default(); 3], last: [0.0; MAX_PARAMS], count }
    }
    fn initialize(&mut self, p: &[f32; MAX_PARAMS], layout: EqLayout) {
        for b in &mut self.bands {
            b.b.reset();
        }
        self.last = [f32::NAN; MAX_PARAMS];
        self.update(p, layout, true);
    }
    fn update(&mut self, p: &[f32; MAX_PARAMS], layout: EqLayout, now: bool) {
        let mut changed = now;
        for i in 0..self.count {
            changed |= p[i].to_bits() != self.last[i].to_bits();
            self.last[i] = p[i];
        }
        if !changed {
            return;
        }
        let rate = self.rate;
        let mut d = Biquad::default();
        first_order_shelf_at(&mut d, value(p[layout.low_freq], 32.0, 2000.0, 250.0), value(p[layout.low_gain], -12.0, 12.0, 0.0), false, rate);
        self.bands[0].set(&d, self.fade_len, now);
        peaking(
            &mut d,
            rate,
            value(p[layout.mid_freq], 100.0, 10000.0, 1600.0),
            value(p[layout.mid_gain], -12.0, 12.0, 0.0),
            value(p[layout.mid_width], 0.1, 12.0, 0.7),
            false,
        );
        self.bands[1].set(&d, self.fade_len, now);
        first_order_shelf_at(&mut d, value(p[layout.high_freq], 500.0, 16000.0, 5000.0), value(p[layout.high_gain], -12.0, 12.0, 0.0), true, rate);
        self.bands[2].set(&d, self.fade_len, now);
    }
    fn run(&mut self, left: &mut f32, right: &mut f32) {
        for b in &mut self.bands {
            b.advance();
            *left = b.b.run(0, *left);
            *right = b.b.run(1, *right);
        }
    }
}

fn make_sine_table() -> [f64; 129] {
    let mut v = [0.0; 129];
    for i in 0..=128 {
        v[i] = math::sin(2.0 * math::PI * i as f64 / 128.0);
    }
    v
}
fn rotation(table: &[f64; 129], turns: f64) -> f64 {
    let c = ((turns * 16777216.0) as u32) & 0x00ff_ffff;
    let i = (c >> 17) as usize;
    let f = ((c >> 9) & 255) as f64;
    let s = table[i] + (table[i + 1] - table[i]) * f / 256.0;
    (math::floor(s * 32767.0 + 0.5) + 32768.0) / 65536.0
}
fn linear_read(line: &[f32], w: usize, d: f64) -> f64 {
    let d = d.clamp(1.0, (line.len() - 2) as f64);
    let n = d as usize;
    let f = d - n as f64;
    let mask = line.len() - 1;
    let x0 = line[w.wrapping_sub(n) & mask] as f64;
    x0 + f * (line[w.wrapping_sub(n + 1) & mask] as f64 - x0)
}
fn slew(x: &mut f64, target: f64, per: f64) {
    let d = target - *x;
    if d.abs() <= 1e-8 {
        return;
    }
    let (_, e) = math::frexp(d);
    *x += 0.25_f64.min(P_NEG_14 * math::ldexp(1.0, 2 - e) * per) * d;
}
fn lr_slope(wave: i32) -> f64 {
    let n = if wave <= 17 { 2 * wave + 1 } else { LR_STEPS[(wave - 18) as usize] };
    (2730 + 32 * n) as f64 / 2048.0
}
fn pm_peak_samples(q: i32) -> f64 {
    math::floor(8192.0 * q as f64 / 127.0) / 32.0 * 0.9959 // Tremolo.h:22-24
}

/// Neutral six-direction Auto Pan with an output three-band EQ.
pub struct OscairnAutoPan {
    rate: f64,
    eq: RampedEq,
    sine_table: [f64; 129],
    lines: [[f32; PAN_LINE_SIZE]; 2],
    w: usize,
    phase: f64,
    lfo_hz: f64,
    depth: f64,
    depth_now: f64,
    offset: [f64; 2],
    slope2: f64,
    fr_seconds: f64,
    lr: bool,
    mono: bool,
}
impl OscairnAutoPan {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use auto_pan_params as q;
        self.lfo_hz = value(p[q::LFO_SPEED], 0.0, 39.7, 1.304).max(0.0);
        self.depth = value(p[q::LR_DEPTH], 0.0, 100.0, 0.0) / 100.0;
        let d = stepped(p[q::DIRECTION], 0, 5, 5) as usize;
        let wave = stepped(p[q::WAVE], 0, 28, 20) as i32;
        const OFFSETS: [[f64; 2]; 6] = [[0.0, 0.5], [1.0 / 6.0, 0.0], [0.0, 1.0 / 6.0], [0.25, 0.0], [0.0, 0.25], [0.0, 0.5]]; // AutoPan.h:183-185
        self.offset = OFFSETS[d];
        self.lr = d == 5;
        let f = if self.lr { lr_slope(wave) } else { 1.0 + wave as f64 / 128.0 }; // AutoPan.h:188-189
        self.slope2 = f * f;
        self.fr_seconds = if d == 3 || d == 4 { FR_FULL_SECONDS * value(p[q::FR_DEPTH], 0.0, 100.0, 0.0) / 100.0 } else { 0.0 };
        self.mono = stepped(p[q::INPUT_MODE], 0, 1, 1) == 0;
    }
}

impl Kernel for OscairnAutoPan {
    const PARAMS: usize = auto_pan_params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = rate_or_design(rate);
        Self {
            rate,
            eq: RampedEq::new(rate, auto_pan_params::COUNT),
            sine_table: make_sine_table(),
            lines: [[0.0; PAN_LINE_SIZE]; 2],
            w: 0,
            phase: 0.0,
            lfo_hz: 0.0,
            depth: 0.0,
            depth_now: f64::NAN,
            offset: [0.0; 2],
            slope2: 1.0,
            fr_seconds: 0.0,
            lr: false,
            mono: false,
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.eq.initialize(params, AUTO_PAN_EQ);
        self.depth_now = f64::NAN;
        self.update(params);
        if self.depth_now.is_nan() || self.depth_now < 0.0 {
            self.depth_now = self.depth;
        }
        self.phase = 0.25 + 2.0 * self.lfo_hz / DESIGN_RATE; // AutoPan.h:91-94
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.w = 0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.eq.update(params, AUTO_PAN_EQ, false);
        self.update(params);
        let inc = self.lfo_hz / self.rate;
        let swing = self.fr_seconds * self.rate;
        let per = DESIGN_RATE / self.rate;
        for i in 0..BLOCK {
            slew(&mut self.depth_now, self.depth, per); // AutoPan.h:106-111
            let input = if self.mono {
                let m = 0.5 * (left[i] + right[i]);
                [m, m]
            } else {
                [left[i], right[i]]
            };
            let mut out = [0.0f32; 2];
            for c in 0..2 {
                let mut x = self.phase + self.offset[c];
                x -= math::floor(x);
                let shape = if self.lr { LR_SCALE * 2.0 * rotation(&self.sine_table, x + 0.75) - LR_OFFSET } else { TRI_SCALE * 2.0 * x.min(1.0 - x) }; // AutoPan.h:117-120
                let u = (self.slope2 * shape).clamp(0.0, 1.0);
                self.lines[c][self.w] = input[c];
                let y = linear_read(&self.lines[c], self.w, 1.0 + swing * u);
                out[c] = ((1.0 - self.depth_now * u) * y) as f32;
            }
            let (out_l, out_r) = out.split_at_mut(1);
            self.eq.run(&mut out_l[0], &mut out_r[0]);
            left[i] = out[0];
            right[i] = out[1];
            self.w = (self.w + 1) & (PAN_LINE_SIZE - 1);
            self.phase += inc;
            self.phase -= math::floor(self.phase);
        }
    }
}

/// Neutral stereo tremolo with AM, vibrato PM, phase offset, and output EQ.
pub struct OscairnTremolo {
    rate: f64,
    eq: RampedEq,
    lines: [[f32; PAN_LINE_SIZE]; 2],
    w: usize,
    phase: f64,
    lfo_hz: f64,
    am: f64,
    am_now: f64,
    pm_seconds: f64,
    pm_now: f64,
    diff: f64,
    diff_now: f64,
    mono: bool,
}
impl OscairnTremolo {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use tremolo_params as q;
        self.lfo_hz = value(p[q::LFO_SPEED], 0.0, 39.7, 4.88).max(0.0);
        self.am = value(p[q::AM_DEPTH], 0.0, 100.0, 0.0) / 100.0;
        let pm = value(p[q::PM_DEPTH], 0.0, 100.0, 0.0);
        let q = (math::lround(pm * 0.31) as i32).clamp(0, 31); // Tremolo.h:129: 31 steps over 0..100%
        self.pm_seconds = pm_peak_samples(q) / DESIGN_RATE;
        self.diff = value(p[q::PHASE_DIFF], -180.0, 180.0, 0.0) / 360.0; // Tremolo.h:130
        self.mono = stepped(p[q::INPUT_MODE], 0, 1, 1) == 0;
    }
}

impl Kernel for OscairnTremolo {
    const PARAMS: usize = tremolo_params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = rate_or_design(rate);
        Self {
            rate,
            eq: RampedEq::new(rate, tremolo_params::COUNT),
            lines: [[0.0; PAN_LINE_SIZE]; 2],
            w: 0,
            phase: 0.0,
            lfo_hz: 0.0,
            am: 0.0,
            am_now: 0.0,
            pm_seconds: 0.0,
            pm_now: 0.0,
            diff: 0.0,
            diff_now: 0.0,
            mono: false,
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.eq.initialize(params, TREMOLO_EQ);
        self.update(params);
        self.phase = 0.0; // Tremolo.h:53-59
        self.am_now = self.am;
        self.pm_now = self.pm_seconds;
        self.diff_now = self.diff;
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.w = 0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.eq.update(params, TREMOLO_EQ, false);
        self.update(params);
        let inc = self.lfo_hz / self.rate;
        let per = DESIGN_RATE / self.rate;
        for i in 0..BLOCK {
            slew(&mut self.am_now, self.am, per);
            slew(&mut self.pm_now, self.pm_seconds, per);
            slew(&mut self.diff_now, self.diff, per);
            let swing = self.pm_now * self.rate;
            let input = if self.mono {
                let m = 0.5 * (left[i] + right[i]);
                [m, m]
            } else {
                [left[i], right[i]]
            };
            let mut out = [0.0f32; 2];
            for c in 0..2 {
                let co = math::cos(2.0 * math::PI * (self.phase + if c != 0 { self.diff_now } else { 0.0 })); // Tremolo.h:72
                self.lines[c][self.w] = input[c];
                let y = if swing > 0.0 { linear_read(&self.lines[c], self.w, 1.0 + swing * (1.0 - co)) } else { input[c] as f64 }; // Tremolo.h:73-75
                out[c] = ((1.0 - self.am_now * (1.0 - co) / 2.0) * y * TREMOLO_GAIN) as f32;
            }
            let (out_l, out_r) = out.split_at_mut(1);
            self.eq.run(&mut out_l[0], &mut out_r[0]);
            left[i] = out[0];
            right[i] = out[1];
            self.w = (self.w + 1) & (PAN_LINE_SIZE - 1);
            self.phase += inc;
            self.phase -= math::floor(self.phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto_params() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        use auto_pan_params as q;
        p[q::LFO_SPEED] = 1.304;
        p[q::DIRECTION] = 5.0;
        p[q::WAVE] = 20.0;
        p[q::LOW_FREQ] = 250.0;
        p[q::HIGH_FREQ] = 5000.0;
        p[q::MID_FREQ] = 1600.0;
        p[q::MID_WIDTH] = 0.7;
        p[q::INPUT_MODE] = 1.0;
        p
    }

    fn tremolo_params() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        use tremolo_params as q;
        p[q::LFO_SPEED] = 4.88;
        p[q::LOW_FREQ] = 250.0;
        p[q::HIGH_FREQ] = 5000.0;
        p[q::MID_FREQ] = 1600.0;
        p[q::MID_WIDTH] = 0.7;
        p[q::INPUT_MODE] = 1.0;
        p
    }

    fn render<K: Kernel, const N: usize>(kernel: &mut K, p: &[f32; MAX_PARAMS], mut input: impl FnMut(usize) -> (f32, f32)) -> ([f32; N], [f32; N]) {
        let mut memory = [];
        kernel.initialize(p, &mut memory);
        let (mut out_l, mut out_r) = ([0.0; N], [0.0; N]);
        for at in (0..N).step_by(BLOCK) {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            for i in 0..BLOCK {
                let (x, y) = input(at + i);
                l[i] = x;
                r[i] = y;
            }
            kernel.process(p, 120.0, &mut memory, &mut l, &mut r);
            out_l[at..at + BLOCK].copy_from_slice(&l);
            out_r[at..at + BLOCK].copy_from_slice(&r);
        }
        (out_l, out_r)
    }

    fn rms(x: &[f32]) -> f64 {
        let mut sum = 0.0;
        for &v in x {
            sum += v as f64 * v as f64;
        }
        math::sqrt(sum / x.len() as f64)
    }

    fn assert_finite(l: &[f32], r: &[f32]) {
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
    }

    #[test]
    fn silent_input_and_zero_memory_at_all_rates() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut pan = OscairnAutoPan::new(rate);
            let (l, r) = render::<_, 512>(&mut pan, &auto_params(), |_| (0.0, 0.0));
            assert!(l.iter().chain(r.iter()).all(|&x| x == 0.0));
            assert_eq!(OscairnAutoPan::memory(rate), 0);
            let mut trem = OscairnTremolo::new(rate);
            let (l, r) = render::<_, 512>(&mut trem, &tremolo_params(), |_| (0.0, 0.0));
            assert!(l.iter().chain(r.iter()).all(|&x| x == 0.0));
            assert_eq!(OscairnTremolo::memory(rate), 0);
        }
    }

    #[test]
    fn auto_pan_modulates_balance_and_honors_input_mode() {
        let mut p = auto_params();
        use auto_pan_params as q;
        p[q::LFO_SPEED] = 4.0;
        p[q::LR_DEPTH] = 100.0;
        p[q::DIRECTION] = 0.0;
        p[q::WAVE] = 0.0;
        let mut pan = OscairnAutoPan::new(48000.0);
        let (l, r) = render::<_, 2048>(&mut pan, &p, |_| (0.5, 0.5));
        assert_finite(&l, &r);
        let early = rms(&l[128..512]) - rms(&r[128..512]);
        let late = rms(&l[1024..1536]) - rms(&r[1024..1536]);
        assert!(early.abs() > 1e-3 && late.abs() > 1e-3, "L/R depth did not modulate: {early} {late}");
        assert!((early - late).abs() > 1e-3, "L/R balance did not change over time: {early} {late}");

        p[q::LR_DEPTH] = 0.0;
        p[q::FR_DEPTH] = 0.0;
        p[q::LFO_SPEED] = 0.0;
        let (sl, sr) = render::<_, 64>(&mut OscairnAutoPan::new(48000.0), &p, |_| (0.25, -0.5));
        // Stereo is the delayed, independent input; Mono sums both inputs.
        for i in 1..64 {
            assert_eq!(sl[i], 0.25);
            assert_eq!(sr[i], -0.5);
        }
        let mut mono = p;
        mono[q::INPUT_MODE] = 0.0;
        let (ml, mr) = render::<_, 64>(&mut OscairnAutoPan::new(48000.0), &mono, |_| (0.25, -0.5));
        for i in 1..64 {
            assert_eq!(ml[i], -0.125);
            assert_eq!(mr[i], -0.125);
        }
    }

    #[test]
    fn tremolo_am_and_phase_difference_modulate_both_channels() {
        let mut p = tremolo_params();
        use tremolo_params as q;
        p[q::LFO_SPEED] = 20.0;
        p[q::AM_DEPTH] = 100.0;
        let mut trem = OscairnTremolo::new(48000.0);
        let (l, r) = render::<_, 2048>(&mut trem, &p, |_| (0.25, 0.25));
        assert_finite(&l, &r);
        assert!(l[0].abs() > 0.1);
        assert!(l[600].abs() < l[0].abs() * 0.6, "AM did not reduce the quarter-cycle gain");
        assert!(l[1200].abs() < 1e-4, "AM did not reach its trough");

        p[q::PHASE_DIFF] = 180.0;
        let (l, r) = render::<_, 2048>(&mut OscairnTremolo::new(48000.0), &p, |_| (0.25, 0.25));
        assert!(l[0].abs() > 0.1 && r[0].abs() < 1e-6, "180 degree offset is not out of phase");
        assert!(l[1200].abs() < 1e-4 && r[1200].abs() > 0.1, "channels did not exchange phase");
    }

    #[test]
    fn three_band_eq_shapes_low_mid_and_high_spectrum() {
        let rate = 48000.0;
        let tone = |p: &[f32; MAX_PARAMS], hz: f64| {
            let mut pan = OscairnAutoPan::new(rate);
            render::<_, 4096>(&mut pan, p, move |i| {
                let x = math::sin(2.0 * math::PI * hz * i as f64 / rate) as f32;
                (x, x)
            })
        };
        use auto_pan_params as q;
        let mut boost = auto_params();
        let mut cut = auto_params();
        boost[q::LOW_GAIN] = 12.0;
        cut[q::LOW_GAIN] = -12.0;
        let (lb, _) = tone(&boost, 100.0);
        let (lc, _) = tone(&cut, 100.0);
        assert!(rms(&lb[512..]) > rms(&lc[512..]) * 4.0, "low shelf did not shape the low band");

        boost = auto_params();
        cut = auto_params();
        boost[q::HIGH_GAIN] = 12.0;
        cut[q::HIGH_GAIN] = -12.0;
        let (hb, _) = tone(&boost, 10000.0);
        let (hc, _) = tone(&cut, 10000.0);
        assert!(rms(&hb[512..]) > rms(&hc[512..]) * 1.5, "high shelf did not shape the high band");

        boost = auto_params();
        cut = auto_params();
        boost[q::MID_GAIN] = 12.0;
        cut[q::MID_GAIN] = -12.0;
        let (mb, _) = tone(&boost, 1600.0);
        let (mc, _) = tone(&cut, 1600.0);
        assert!(rms(&mb[512..]) > rms(&mc[512..]) * 2.0, "mid peak did not shape its band");
    }

    #[test]
    fn parameter_extremes_and_delay_edges_stay_finite() {
        use auto_pan_params as a;
        let auto_ranges = [
            (a::LFO_SPEED, 0.0, 39.7),
            (a::LR_DEPTH, 0.0, 100.0),
            (a::FR_DEPTH, 0.0, 100.0),
            (a::DIRECTION, 0.0, 5.0),
            (a::WAVE, 0.0, 28.0),
            (a::LOW_FREQ, 32.0, 2000.0),
            (a::LOW_GAIN, -12.0, 12.0),
            (a::HIGH_FREQ, 500.0, 16000.0),
            (a::HIGH_GAIN, -12.0, 12.0),
            (a::MID_FREQ, 100.0, 10000.0),
            (a::MID_GAIN, -12.0, 12.0),
            (a::MID_WIDTH, 0.1, 12.0),
            (a::INPUT_MODE, 0.0, 1.0),
        ];
        for rate in [44100.0, 96000.0] {
            for &(index, lo, hi) in &auto_ranges {
                for v in [lo, hi, f32::NAN, f32::INFINITY] {
                    let mut p = auto_params();
                    p[index] = v;
                    let (l, r) = render::<_, 128>(&mut OscairnAutoPan::new(rate), &p, |i| if i < BLOCK { (0.5, -0.5) } else { (0.0, 0.0) });
                    assert_finite(&l, &r);
                }
            }
        }
        use tremolo_params as t;
        let trem_ranges = [
            (t::LFO_SPEED, 0.0, 39.7),
            (t::AM_DEPTH, 0.0, 100.0),
            (t::PM_DEPTH, 0.0, 100.0),
            (t::LOW_FREQ, 32.0, 2000.0),
            (t::LOW_GAIN, -12.0, 12.0),
            (t::HIGH_FREQ, 500.0, 16000.0),
            (t::HIGH_GAIN, -12.0, 12.0),
            (t::MID_FREQ, 100.0, 10000.0),
            (t::MID_GAIN, -12.0, 12.0),
            (t::MID_WIDTH, 0.1, 12.0),
            (t::PHASE_DIFF, -180.0, 180.0),
            (t::INPUT_MODE, 0.0, 1.0),
        ];
        for rate in [44100.0, 96000.0] {
            for &(index, lo, hi) in &trem_ranges {
                for v in [lo, hi, f32::NAN, f32::INFINITY] {
                    let mut p = tremolo_params();
                    p[index] = v;
                    let (l, r) = render::<_, 128>(&mut OscairnTremolo::new(rate), &p, |i| if i < BLOCK { (0.5, -0.5) } else { (0.0, 0.0) });
                    assert_finite(&l, &r);
                }
            }
        }
        let line = [0.0f32; PAN_LINE_SIZE];
        assert!(linear_read(&line, 0, 1.0e30).is_finite(), "delay past the line was not clamped");
    }
}
