// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Tremolo & Rotary plugin's three kernels (C++: effects/RotarySpeaker.h, AutoPan.h, Tremolo.h):
//! - [`RotarySpeaker`] (mode 1): two-rotor speaker with crossover, quantized shelves and four-tap Doppler lines.
//! - [`AutoPan`] (mode 2): three-band EQ followed by a six-direction LFO panner with optional Doppler swing.
//! - [`Tremolo`] (mode 3): three-band EQ followed by +2 dB gain and a stereo sine AM/PM modulator.
use crate::eq::{first_order_shelf, is_identity, peaking, round_to_steps, Biquad, MatchedCascade, DESIGN_RATE};
use crate::eqs::{set_active, SeriesEq};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const LINE_SIZE: usize = 4096;
const PAN_LINE_SIZE: usize = 1024;
const FR_FULL_SECONDS: f64 = 124.0 / 44100.0;
const TRI_SCALE: f64 = 2.0 * (32767.0 / 32768.0) * (16383.0 / 32768.0);
const LR_SCALE: f64 = 0.46875 * 32767.0 / 32768.0;
const LR_OFFSET: f64 = 0.4375;
const LR_STEPS: [i32; 11] = [45, 50, 65, 80, 95, 110, 130, 150, 170, 200, 755];
const TREMOLO_GAIN: f64 = 1.2589254117941673;

const P_NEG_14: f64 = 1.0 / 16384.0;
const P_NEG_12: f64 = 1.0 / 4096.0;
const P_NEG_9: f64 = 1.0 / 512.0;

fn speed_step(i: i32) -> i32 {
    let i = i.clamp(0, 127);
    if i <= 63 {
        return 16 * i;
    }
    const RUNS: [(i32, i32, i32); 6] = [(126, 14080, 1024), (114, 7424, 512), (102, 4096, 256), (89, 2304, 128), (77, 1472, 64), (64, 1024, 32)];
    for &(from, base, step) in &RUNS {
        if i >= from {
            return base + step * (i - from);
        }
    }
    0
}

#[inline]
fn speed_hz(i: i32) -> f64 {
    speed_step(i) as f64 * DESIGN_RATE / 16777216.0
}

#[inline]
fn ramp_hz(i: i32) -> f32 {
    let f = speed_hz(i);
    let s = if f < 10.0 { 1000.0 } else { 100.0 };
    (math::floor(f * s + 0.5) / s) as f32
}

fn nearest_speed(hz: f64) -> i32 {
    let mut best = 0;
    for i in 1..128 {
        if (speed_hz(i) - hz).abs() < (speed_hz(best) - hz).abs() {
            best = i;
        }
    }
    best
}

fn phase_turns(v: i32) -> f64 {
    let v = v.clamp(4, 124);
    let a = if v >= 64 { 3.0 * (v - 64) as f64 } else { 180.0 * (v as f64 - 62.5) / 58.5 };
    let mut best = 0.0f64;
    for q in -2..=2 {
        for &o in &[0.0, 30.0, 45.0, 60.0] {
            let p = 90.0 * q as f64 + o;
            if !(-180.0..=180.0).contains(&p) {
                continue;
            }
            let e = (p - a).abs();
            let eb = (best - a).abs();
            if e < eb - 1e-9 || ((e - eb).abs() <= 1e-9 && p.abs() < best.abs()) {
                best = p;
            }
        }
    }
    (if best < 0.0 { best + 360.0 } else { best }) / 360.0
}

fn make_sine_table() -> [f64; 129] {
    let mut v = [0.0f64; 129];
    for i in 0..=128 {
        v[i] = math::sin(2.0 * math::PI * i as f64 / 128.0);
    }
    v
}

#[inline]
fn rotation(sine_table: &[f64; 129], turns: f64) -> f64 {
    let c = ((turns * 16777216.0) as u32) & 0x00ff_ffff;
    let i = (c >> 17) as usize;
    let f = ((c >> 9) & 255) as f64;
    let s = sine_table[i] + (sine_table[i + 1] - sine_table[i]) * f / 256.0;
    (math::floor(s * 32767.0 + 0.5) + 32768.0) / 65536.0
}

#[inline]
pub(crate) fn line_word(x: f64) -> f32 {
    f64::from_bits(x.to_bits() & 0xffff_fe00_0000_0000) as f32
}

#[inline]
fn linear_read(line: &[f32], mask: usize, w: usize, d: f64) -> f64 {
    let n = d as usize;
    let f = d - n as f64;
    let x0 = line[w.wrapping_sub(n) & mask] as f64;
    x0 + f * (line[w.wrapping_sub(n + 1) & mask] as f64 - x0)
}

#[inline]
fn slew(x: &mut f64, target: f64, per: f64) {
    let d = target - *x;
    if d.abs() <= 1e-8 {
        return;
    }
    let (_, e) = math::frexp(d);
    *x += (0.25_f64).min(P_NEG_14 * math::ldexp(1.0, 2 - e) * per) * d;
}

struct DepthLaw {
    swing_steps: i32,
    am: i32,
    am_channel: i32,
}

fn depth_law(band: usize, fast: bool, v: i32) -> DepthLaw {
    let (d, a, ac) = if band == 0 {
        let d = if fast { v } else { 5 * v / 4 };
        let a = if fast {
            if v < 34 {
                15 * v / 4
            } else {
                127
            }
        } else if v < 18 {
            57 * v / 8
        } else {
            127
        };
        let ac = if fast { 13 * a / 20 } else { 25 * a / 38 };
        (d, a, ac)
    } else {
        let d = if fast { v } else { 7 * v / 6 };
        let a = if fast {
            if v <= 51 {
                15 * v / 12
            } else {
                64
            }
        } else if v <= 22 {
            19 * v / 6
        } else {
            70
        };
        let ac = if fast { 26 * a / 15 } else { 15 * a / 19 };
        (d, a, ac)
    };
    DepthLaw { swing_steps: 16384 * d / 127, am: a, am_channel: ac }
}

#[inline]
fn am_coefficient(a: i32) -> f64 {
    math::trunc(-(a as f64) * 32768.0 / 127.0) / 32768.0
}

#[inline]
fn lr_slope(wave: i32) -> f64 {
    let n = if wave <= 17 { 2 * wave + 1 } else { LR_STEPS[(wave - 18) as usize] };
    (2730 + 32 * n) as f64 / 2048.0
}

#[inline]
fn pm_peak_samples(q: i32) -> f64 {
    math::floor(8192.0 * q as f64 / 127.0) / 32.0 * 0.9959
}

pub(crate) struct InsertEqParams {
    pub low_freq: usize,
    pub low_gain: usize,
    pub high_freq: usize,
    pub high_gain: usize,
    pub mid_freq: usize,
    pub mid_gain: usize,
    pub mid_width: usize,
}

pub(crate) fn insert_eq(bands: &mut [Biquad; 3], l: &[f32], p: &InsertEqParams) {
    first_order_shelf(&mut bands[0], l[p.low_freq] as f64, l[p.low_gain] as f64, false);
    peaking(&mut bands[1], DESIGN_RATE, l[p.mid_freq] as f64, l[p.mid_gain] as f64, l[p.mid_width] as f64, false);
    first_order_shelf(&mut bands[2], l[p.high_freq] as f64, l[p.high_gain] as f64, true);
    round_to_steps(&mut bands[0], 1, false);
    round_to_steps(&mut bands[1], 2, true);
    round_to_steps(&mut bands[2], 4, false);
}

// ---- RotarySpeaker ----

const BAND_GAIN: f64 = 8211.0 / 16384.0;
const OUT_GAIN: f64 = 11571.0 / 4096.0;
const CENTRE_TURNS: [f64; 2] = [0.25, 0.0];

#[derive(Clone, Copy, Default)]
struct Rotor {
    w: usize,
    phase: f64,
    index: i32,
    state: f32,
    swing: f64,
    swing_target: f64,
    am: f64,
    am_target: f64,
    am_ch: f64,
    am_ch_target: f64,
}

/// Two-rotor speaker (C++: `RotarySpeaker`, Tremolo & Rotary mode 1).
pub struct RotarySpeaker {
    rate: f64,
    sine_table: [f64; 129],
    rot: [Rotor; 2],
    xover: [Biquad; 2],
    shelves: [Biquad; 2],
    shelf_match: [MatchedCascade<1>; 2],
    matched: bool,
    weight: [f64; 6],
    weight_target: [f64; 6],
    ch_turns: [[f64; 2]; 2],
    fast_now: usize,
    speed_index: [[i32; 2]; 2],
    ramped_to: [i32; 2],
    timer_count: i32,
    timer_samples: f64,
    timer_on: bool,
    still: bool,
    last: [f32; 15],
}

impl RotarySpeaker {
    #[inline]
    fn target_index(&self, k: usize) -> i32 {
        self.speed_index[k][self.fast_now]
    }

    fn ramp_step(&mut self) -> bool {
        let mut going = false;
        for k in 0..2 {
            let t = self.target_index(k);
            let target_hz = ramp_hz(t);
            let tenths = self.last[if k == 0 { 5 } else { 6 }].max(0.0) * 10.0;
            let r = &mut self.rot[k];
            if target_hz != r.state {
                if tenths <= 0.0 {
                    r.state = target_hz;
                } else if k == 0 {
                    let d = (ramp_hz(self.speed_index[0][1]) - ramp_hz(self.speed_index[0][0])) / tenths;
                    r.state = if target_hz > r.state { target_hz.min(r.state + d) } else { target_hz.max(r.state - d) };
                } else {
                    let div = tenths / if target_hz > r.state { 2.4 } else { -2.4 };
                    let x = if target_hz > r.state { r.state + (target_hz - r.state) / div } else { r.state + (r.state - target_hz) / div };
                    let y = (x as f64 + if target_hz > r.state { 1e-4 } else { -1e-4 }) as f32;
                    r.state = if target_hz > r.state { target_hz.min(y) } else { target_hz.max(y) };
                }
            }
            let i = if r.state <= target_hz {
                let mut i = 0;
                while i < 127 && r.state > ramp_hz(i) {
                    i += 1;
                }
                i.min(t)
            } else {
                let mut i = 127;
                while i > 0 && r.state < ramp_hz(i) {
                    i -= 1;
                }
                i.max(t)
            };
            r.index = i;
            self.ramped_to[k] = t;
            going = going || i != t;
        }
        going
    }

    #[inline]
    fn corner(&self, hz: f64) -> f64 {
        math::tan(math::PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE) * DESIGN_RATE / self.rate
    }

    fn design(&mut self) {
        let q = 0.7;
        let k0 = self.corner(619.5);
        let k1 = self.corner(999.35);
        self.xover[0].set(-k0 * k0, -2.0 * k0 * k0, -k0 * k0, 1.0 + k0 / q + k0 * k0, 2.0 * (k0 * k0 - 1.0), 1.0 - k0 / q + k0 * k0);
        self.xover[1].set(1.0, -2.0, 1.0, 1.0 + k1 / q + k1 * k1, 2.0 * (k1 * k1 - 1.0), 1.0 - k1 / q + k1 * k1);
        first_order_shelf(&mut self.shelves[0], self.last[10] as f64, self.last[11] as f64, false);
        first_order_shelf(&mut self.shelves[1], self.last[12] as f64, self.last[13] as f64, true);
        for s in &mut self.shelves {
            round_to_steps(s, 4, false);
        }
        self.matched = self.rate != DESIGN_RATE;
        if !self.matched {
            for x in &mut self.xover {
                round_to_steps(x, 1, true);
            }
        } else {
            for k in 0..2 {
                let d = [if is_identity(&self.shelves[k]) { None } else { Some(&self.shelves[k]) }];
                self.shelf_match[k].set(d);
            }
        }
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..15 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        self.fast_now = usize::from(self.last[0] > 0.5);
        self.speed_index[0][0] = nearest_speed(self.last[1] as f64);
        self.speed_index[1][0] = nearest_speed(self.last[2] as f64);
        self.speed_index[0][1] = nearest_speed(self.last[3] as f64);
        self.speed_index[1][1] = nearest_speed(self.last[4] as f64);
        let depth = [math::lround((self.last[7].clamp(0.0, 100.0) * 1.27) as f64) as i32, math::lround((self.last[8].clamp(0.0, 100.0) * 1.27) as f64) as i32];
        for k in 0..2 {
            let law = depth_law(k, self.fast_now != 0, depth[k]);
            self.rot[k].swing_target = law.swing_steps as f64 / 32768.0;
            self.rot[k].am_target = am_coefficient(law.am);
            self.rot[k].am_ch_target = am_coefficient(law.am_channel);
        }
        let b = math::lround((64.0 + self.last[9].clamp(-100.0, 100.0) * 0.63) as f64).clamp(1, 127) as i32;
        let sine = |v: i32| -> i32 {
            if v <= 1 {
                0
            } else {
                math::lround(32767.0 * math::sin(math::PI * (v - 1) as f64 / 252.0)) as i32
            }
        };
        let t1 = sine(128 - b);
        let t2 = sine(b);
        let w = [3 * (t1 / 4), -(t1 / 8), t1, 9 * (t2 / 20), 9 * (-t2 / 80), 9 * (t2 / 10)];
        for i in 0..6 {
            self.weight_target[i] = w[i] as f64 / 32768.0;
        }
        let v = (math::lround((self.last[14].clamp(0.0, 180.0) / 3.0) as f64) / 2) as i32;
        self.ch_turns[0][0] = phase_turns(94 - v);
        self.ch_turns[0][1] = phase_turns(94 + v);
        self.ch_turns[1][0] = phase_turns(64 - v);
        self.ch_turns[1][1] = phase_turns(64 + v);
        self.design();
    }
}

impl Kernel for RotarySpeaker {
    const PARAMS: usize = 15;

    fn memory(_rate: f64) -> usize {
        2 * LINE_SIZE
    }

    fn new(rate: f64) -> Self {
        let mut shelf_match = [MatchedCascade::default(), MatchedCascade::default()];
        for c in &mut shelf_match {
            c.prepare(rate);
        }
        RotarySpeaker {
            rate,
            sine_table: make_sine_table(),
            rot: [Rotor::default(); 2],
            xover: [Biquad::default(); 2],
            shelves: [Biquad::default(); 2],
            shelf_match,
            matched: false,
            weight: [0.0; 6],
            weight_target: [0.0; 6],
            ch_turns: [[0.0; 2]; 2],
            fast_now: 0,
            speed_index: [[0; 2]; 2],
            ramped_to: [-1, -1],
            timer_count: 0,
            timer_samples: 0.0,
            timer_on: false,
            still: false,
            last: [0.0; 15],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..2 * LINE_SIZE].fill(0.0);
        self.rot = [Rotor::default(); 2];
        for b in &mut self.xover {
            b.reset();
        }
        for b in &mut self.shelves {
            b.reset();
        }
        for c in &mut self.shelf_match {
            c.reset();
        }
        self.last = [f32::NAN; 15];
        self.timer_samples = 0.0;
        self.timer_on = false;
        self.still = false;
        self.ramped_to = [-1, -1];
        self.timer_count = 0;
        self.update(params);
        for k in 0..2 {
            let idx = self.target_index(k);
            let r = &mut self.rot[k];
            r.index = idx;
            r.state = ramp_hz(idx);
            r.swing = r.swing_target;
            r.am = r.am_target;
            r.am_ch = r.am_ch_target;
            self.ramped_to[k] = idx;
        }
        self.weight = self.weight_target;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let fs = self.rate;
        let per = DESIGN_RATE / fs;
        if self.ramped_to[0] != self.target_index(0) || self.ramped_to[1] != self.target_index(1) {
            self.timer_on = self.ramp_step();
            self.timer_count = 0;
        }
        self.timer_samples += BLOCK as f64 * per;
        while self.timer_samples >= 88.2 {
            self.timer_samples -= 88.2;
            if self.timer_on {
                self.timer_count += 1;
                if self.timer_count == 50 {
                    self.timer_count = 0;
                    self.timer_on = self.ramp_step();
                }
            }
        }
        let mut bands = [[0.0f32; BLOCK]; 2];
        let mut spare = [0.0f32; BLOCK];
        for i in 0..BLOCK {
            let u = 1.25 * (left[i] + right[i]);
            bands[0][i] = (BAND_GAIN * self.xover[0].run(0, u) as f64) as f32;
            bands[1][i] = (BAND_GAIN * self.xover[1].run(0, u) as f64) as f32;
        }
        for k in 0..2 {
            if self.matched {
                self.shelf_match[k].process(&mut bands[k], &mut spare, BLOCK, 1.0);
            } else {
                for i in 0..BLOCK {
                    bands[k][i] = self.shelves[k].run(0, bands[k][i]);
                }
            }
        }
        let swing_pole = 1.0 - math::powf(1.0 - P_NEG_12, per);
        let weight_pole = 1.0 - math::powf(1.0 - P_NEG_9, per);
        let was = [
            self.weight[0],
            self.weight[1],
            self.weight[2],
            self.weight[3],
            self.weight[4],
            self.weight[5],
            self.rot[0].swing,
            self.rot[0].am,
            self.rot[0].am_ch,
            self.rot[1].swing,
            self.rot[1].am,
            self.rot[1].am_ch,
        ];
        let step = [speed_step(self.rot[0].index) as f64 / 16777216.0 * per, speed_step(self.rot[1].index) as f64 / 16777216.0 * per];
        let (line0, line1) = memory[..2 * LINE_SIZE].split_at_mut(LINE_SIZE);
        let mask = LINE_SIZE - 1;
        for i in 0..BLOCK {
            let mut out = [0.0f64; 2];
            for j in 0..6 {
                self.weight[j] += weight_pole * (self.weight_target[j] - self.weight[j]);
            }
            for k in 0..2 {
                let line: &mut [f32] = if k == 0 { line0 } else { line1 };
                let r = &mut self.rot[k];
                r.swing += swing_pole * (r.swing_target - r.swing);
                slew(&mut r.am, r.am_target, per);
                slew(&mut r.am_ch, r.am_ch_target, per);
                line[r.w] = line_word(0.5 * bands[k][i] as f64);
                r.phase += step[k];
                r.phase -= math::floor(r.phase);
                let full = 256.0 * r.swing * fs / DESIGN_RATE;
                let w = r.w;
                let tap = |m: f64, am: f64| -> f64 {
                    let x = am * m * 32768.0;
                    let q = if x < 0.0 { math::trunc(x - 1.0) } else { math::trunc(x) };
                    linear_read(line, mask, w, 1.0 + full * m) * (1.0 + q / 32768.0)
                };
                let mc = rotation(&self.sine_table, r.phase + CENTRE_TURNS[k]);
                let centre = tap(mc, r.am);
                let second = tap(32767.0 / 32768.0 - mc, r.am);
                let ch_l = tap(rotation(&self.sine_table, r.phase + self.ch_turns[k][0]), r.am_ch);
                let ch_r = tap(rotation(&self.sine_table, r.phase + self.ch_turns[k][1]), r.am_ch);
                let common = self.weight[3 * k] * centre + self.weight[3 * k + 1] * second;
                out[0] += common + self.weight[3 * k + 2] * ch_l;
                out[1] += common + self.weight[3 * k + 2] * ch_r;
                r.w = (r.w + 1) & mask;
            }
            left[i] = (OUT_GAIN * out[0]) as f32;
            right[i] = (OUT_GAIN * out[1]) as f32;
        }
        let now = [
            self.weight[0],
            self.weight[1],
            self.weight[2],
            self.weight[3],
            self.weight[4],
            self.weight[5],
            self.rot[0].swing,
            self.rot[0].am,
            self.rot[0].am_ch,
            self.rot[1].swing,
            self.rot[1].am,
            self.rot[1].am_ch,
        ];
        self.still = was == now;
    }

    fn at_rest(&self) -> bool {
        !self.timer_on && self.still && self.shelf_match.iter().all(MatchedCascade::settled)
    }
}

// ---- AutoPan ----

/// Auto Pan (C++: `AutoPan`, Tremolo & Rotary mode 2).
pub struct AutoPan {
    rate: f64,
    sine_table: [f64; 129],
    eq: SeriesEq<3, 13>,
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

#[derive(Clone, Copy)]
struct AutoPanState {
    lfo_hz: f64,
    depth: f64,
    depth_now: f64,
    offset: [f64; 2],
    slope2: f64,
    fr_seconds: f64,
    lr: bool,
    mono: bool,
}

impl AutoPan {
    fn state(&self) -> AutoPanState {
        AutoPanState {
            lfo_hz: self.lfo_hz,
            depth: self.depth,
            depth_now: self.depth_now,
            offset: self.offset,
            slope2: self.slope2,
            fr_seconds: self.fr_seconds,
            lr: self.lr,
            mono: self.mono,
        }
    }

    fn apply_state(&mut self, s: AutoPanState) {
        self.lfo_hz = s.lfo_hz;
        self.depth = s.depth;
        self.depth_now = s.depth_now;
        self.offset = s.offset;
        self.slope2 = s.slope2;
        self.fr_seconds = s.fr_seconds;
        self.lr = s.lr;
        self.mono = s.mono;
    }
}

fn design_auto_pan(st: &mut AutoPanState, bands: &mut [Biquad; 3], active: &mut [bool; 3], gain: &mut f32, l: &[f32; 13]) {
    set_active(bands, active, 0, l[6] != 0.0);
    set_active(bands, active, 1, l[10] != 0.0);
    set_active(bands, active, 2, l[8] != 0.0);
    insert_eq(bands, l, &InsertEqParams { low_freq: 5, low_gain: 6, high_freq: 7, high_gain: 8, mid_freq: 9, mid_gain: 10, mid_width: 11 });
    *gain = 1.0;
    st.lfo_hz = l[0].max(0.0) as f64;
    st.depth = (l[1].clamp(0.0, 100.0) / 100.0) as f64;
    if st.depth_now.is_nan() || st.depth_now < 0.0 {
        st.depth_now = st.depth;
    }
    let d = math::lround(l[3] as f64).clamp(0, 5) as usize;
    let wv = math::lround(l[4] as f64).clamp(0, 28) as i32;
    const OFFSETS: [[f64; 2]; 6] = [[0.0, 0.5], [1.0 / 6.0, 0.0], [0.0, 1.0 / 6.0], [0.25, 0.0], [0.0, 0.25], [0.0, 0.5]];
    st.offset = OFFSETS[d];
    st.lr = d == 5;
    let f = if st.lr { lr_slope(wv) } else { 1.0 + wv as f64 / 128.0 };
    st.slope2 = f * f;
    st.fr_seconds = if d == 3 || d == 4 { FR_FULL_SECONDS * l[2].clamp(0.0, 100.0) as f64 / 100.0 } else { 0.0 };
    st.mono = math::lround(l[12] as f64) == 0;
}

impl Kernel for AutoPan {
    const PARAMS: usize = 13;

    fn memory(_rate: f64) -> usize {
        2 * PAN_LINE_SIZE
    }

    fn new(rate: f64) -> Self {
        AutoPan {
            rate,
            sine_table: make_sine_table(),
            eq: SeriesEq::new(rate),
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

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.depth_now = f64::NAN;
        let mut st = self.state();
        self.eq.initialize(params, |bands, active, gain, l, _| design_auto_pan(&mut st, bands, active, gain, l));
        self.apply_state(st);
        self.phase = 0.25 + 2.0 * self.lfo_hz / DESIGN_RATE;
        memory[..2 * PAN_LINE_SIZE].fill(0.0);
        self.w = 0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let mut st = self.state();
        self.eq.process(params, left, right, |bands, active, gain, l, _| design_auto_pan(&mut st, bands, active, gain, l));
        self.apply_state(st);
        let inc = self.lfo_hz / self.rate;
        let swing = self.fr_seconds * self.rate;
        let per = DESIGN_RATE / self.rate;
        let (line0, line1) = memory[..2 * PAN_LINE_SIZE].split_at_mut(PAN_LINE_SIZE);
        let mask = PAN_LINE_SIZE - 1;
        for i in 0..BLOCK {
            slew(&mut self.depth_now, self.depth, per);
            let input = if self.mono {
                let m = 0.5 * (left[i] + right[i]);
                [m, m]
            } else {
                [left[i], right[i]]
            };
            let mut out = [0.0f64; 2];
            for c in 0..2 {
                let line: &mut [f32] = if c == 0 { line0 } else { line1 };
                let mut x = self.phase + self.offset[c];
                x -= math::floor(x);
                let shape = if self.lr { LR_SCALE * 2.0 * rotation(&self.sine_table, x + 0.75) - LR_OFFSET } else { TRI_SCALE * 2.0 * x.min(1.0 - x) };
                let u = (self.slope2 * shape).clamp(0.0, 1.0);
                line[self.w] = input[c];
                let y = linear_read(line, mask, self.w, 1.0 + swing * u);
                out[c] = (1.0 - self.depth_now * u) * y;
            }
            left[i] = out[0] as f32;
            right[i] = out[1] as f32;
            self.w = (self.w + 1) & mask;
            self.phase += inc;
            self.phase -= math::floor(self.phase);
        }
    }

    fn at_rest(&self) -> bool {
        self.eq.settled()
    }
}

// ---- Tremolo ----

/// Stereo tremolo (C++: `Tremolo`, Tremolo & Rotary mode 3).
pub struct Tremolo {
    rate: f64,
    eq: SeriesEq<3, 12>,
    w: usize,
    phase: f64,
    lfo_hz: f64,
    am: f64,
    pm_seconds: f64,
    diff: f64,
    mono: bool,
}

#[derive(Clone, Copy)]
struct TremoloState {
    lfo_hz: f64,
    am: f64,
    pm_seconds: f64,
    diff: f64,
    mono: bool,
}

impl Tremolo {
    fn state(&self) -> TremoloState {
        TremoloState { lfo_hz: self.lfo_hz, am: self.am, pm_seconds: self.pm_seconds, diff: self.diff, mono: self.mono }
    }

    fn apply_state(&mut self, s: TremoloState) {
        self.lfo_hz = s.lfo_hz;
        self.am = s.am;
        self.pm_seconds = s.pm_seconds;
        self.diff = s.diff;
        self.mono = s.mono;
    }
}

fn design_tremolo(st: &mut TremoloState, bands: &mut [Biquad; 3], active: &mut [bool; 3], gain: &mut f32, l: &[f32; 12]) {
    set_active(bands, active, 0, l[4] != 0.0);
    set_active(bands, active, 1, l[8] != 0.0);
    set_active(bands, active, 2, l[6] != 0.0);
    insert_eq(bands, l, &InsertEqParams { low_freq: 3, low_gain: 4, high_freq: 5, high_gain: 6, mid_freq: 7, mid_gain: 8, mid_width: 9 });
    *gain = TREMOLO_GAIN as f32;
    st.lfo_hz = l[0].max(0.0) as f64;
    st.am = (l[1].clamp(0.0, 100.0) / 100.0) as f64;
    st.pm_seconds = pm_peak_samples(math::lround((l[2].clamp(0.0, 100.0) * 0.31) as f64) as i32) / DESIGN_RATE;
    st.diff = l[10].clamp(-180.0, 180.0) as f64 / 360.0;
    st.mono = math::lround(l[11] as f64) == 0;
}

impl Kernel for Tremolo {
    const PARAMS: usize = 12;

    fn memory(_rate: f64) -> usize {
        2 * PAN_LINE_SIZE
    }

    fn new(rate: f64) -> Self {
        Tremolo { rate, eq: SeriesEq::new(rate), w: 0, phase: 0.0, lfo_hz: 0.0, am: 0.0, pm_seconds: 0.0, diff: 0.0, mono: false }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        let mut st = self.state();
        self.eq.initialize(params, |bands, active, gain, l, _| design_tremolo(&mut st, bands, active, gain, l));
        self.apply_state(st);
        self.phase = 0.0;
        memory[..2 * PAN_LINE_SIZE].fill(0.0);
        self.w = 0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let mut st = self.state();
        self.eq.process(params, left, right, |bands, active, gain, l, _| design_tremolo(&mut st, bands, active, gain, l));
        self.apply_state(st);
        let inc = self.lfo_hz / self.rate;
        let swing = self.pm_seconds * self.rate;
        let (line0, line1) = memory[..2 * PAN_LINE_SIZE].split_at_mut(PAN_LINE_SIZE);
        let mask = PAN_LINE_SIZE - 1;
        for i in 0..BLOCK {
            let input = if self.mono {
                let m = 0.5 * (left[i] + right[i]);
                [m, m]
            } else {
                [left[i], right[i]]
            };
            let mut out = [0.0f64; 2];
            for c in 0..2 {
                let line: &mut [f32] = if c == 0 { line0 } else { line1 };
                let co = math::cos(2.0 * math::PI * (self.phase + if c != 0 { self.diff } else { 0.0 }));
                line[self.w] = input[c];
                let y = if swing > 0.0 { linear_read(line, mask, self.w, 1.0 + swing * (1.0 - co)) } else { input[c] as f64 };
                out[c] = (1.0 - self.am * (1.0 - co) / 2.0) * y;
            }
            left[i] = out[0] as f32;
            right[i] = out[1] as f32;
            self.w = (self.w + 1) & mask;
            self.phase += inc;
            self.phase -= math::floor(self.phase);
        }
    }

    fn at_rest(&self) -> bool {
        self.eq.settled()
    }
}
