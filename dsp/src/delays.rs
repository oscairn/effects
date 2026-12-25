// SPDX-License-Identifier: AGPL-3.0-or-later
//! The remaining delay modes sharing the cross delay family's primitives ([`crate::cross`]):
//! - [`LrDelay`] (C++: effects/LRDelay.h, Delay mode 4): two independent lines, one per channel, each with an output
//!   tap and a separate feedback loop tap.
//! - [`LcrDelay`] (C++: effects/LcrDelay.h, Delay mode 5): one recirculating mono-summed line with L, R and centre
//!   output taps.
//! - [`TempoMonoDelay`] (C++: effects/TempoMonoDelay.h, Delay mode 6): one recirculating mono-summed tempo-synced line
//!   with L/R diffusion taps and twice the stereo halving limit.
use crate::cross::{
    damping_coefficient, feedback_gain, halved_note, ms_balance, ms_line_seconds, note_tenths, stereo_line_samples, tempo_balance, Damping, Line, OutputEq,
    Tap, DESIGN_RATE, LINE_LIMIT, MAX_K, MAX_LINE_MS,
};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

fn ms_buffer_samples(rate: f64) -> usize {
    math::ceil(MAX_LINE_MS / 1000.0 * rate) as usize + 2 * MAX_K + 8
}

/// The tempo mono delay's line holds twice the stereo type's limit at 44.1 kHz.
pub const MONO_LIMIT: i64 = 2 * LINE_LIMIT;

pub fn mono_note(note: i64, tempo: f64, longest_offset_ms: f64) -> i64 {
    halved_note(note_tenths(note, tempo), math::lround(longest_offset_ms * 10.0), MONO_LIMIT)
}

pub fn mono_line_seconds(note: i64, offset_ms: f64) -> f64 {
    stereo_line_samples(note, offset_ms) as f64 / DESIGN_RATE
}

pub mod lr {
    pub const TIME_L: usize = 0;
    pub const TIME_R: usize = 1;
    pub const FB_TIME_1: usize = 2;
    pub const FB_TIME_2: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const DAMPING: usize = 5;
    pub const MIX: usize = 6;
    pub const EQ_LOW_FREQ: usize = 7;
    pub const PARAMS: usize = 11;
}

/// L/R Delay (C++: effects/LRDelay.h, Delay mode 4).
pub struct LrDelay {
    rate: f64,
    line_l: Line,
    line_r: Line,
    out_l: Tap,
    out_r: Tap,
    damp_l: Damping,
    damp_r: Damping,
    eq_out: OutputEq,
    designed: bool,
    last: [f32; MAX_PARAMS],
    fb: f64,
    dry: f64,
    wet: f64,
}

impl LrDelay {
    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..lr::PARAMS {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        let rate = self.rate;
        let last = &self.last;
        self.fb = feedback_gain(last[lr::FEEDBACK] as f64);
        let bal = ms_balance(math::lround(last[lr::MIX] as f64) as f64);
        self.dry = bal.dry;
        self.wet = bal.wet;
        let e = lr::EQ_LOW_FREQ;
        self.eq_out.set(last[e] as f64, last[e + 1] as f64, last[e + 2] as f64, last[e + 3] as f64, rate);
        let g = damping_coefficient(last[lr::DAMPING] as f64);
        if !self.designed || g != self.damp_l.g {
            self.designed = true;
            self.damp_l.design(g, rate);
            self.damp_r.copy_design(&self.damp_l);
        }
        self.out_l.set_length(ms_line_seconds(last[lr::TIME_L] as f64) * rate);
        self.line_l.tap.set_length(ms_line_seconds(last[lr::FB_TIME_1] as f64) * rate - self.damp_l.k as f64);
        self.out_r.set_length(ms_line_seconds(last[lr::TIME_R] as f64) * rate);
        self.line_r.tap.set_length(ms_line_seconds(last[lr::FB_TIME_2] as f64) * rate - self.damp_r.k as f64);
    }
}

impl Kernel for LrDelay {
    const PARAMS: usize = lr::PARAMS;
    fn memory(rate: f64) -> usize {
        2 * ms_buffer_samples(rate)
    }
    fn new(rate: f64) -> Self {
        let n = ms_buffer_samples(rate);
        let mut s = LrDelay {
            rate,
            line_l: Line { off: 0, len: n, ..Line::default() },
            line_r: Line { off: n, len: n, ..Line::default() },
            out_l: Tap::default(),
            out_r: Tap::default(),
            damp_l: Damping::default(),
            damp_r: Damping::default(),
            eq_out: OutputEq::default(),
            designed: false,
            last: [f32::NAN; MAX_PARAMS],
            fb: 0.0,
            dry: 1.0,
            wet: 0.0,
        };
        s.eq_out.prepare(rate);
        s
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.line_l.clear(memory);
        self.line_l.w = 0;
        self.line_r.clear(memory);
        self.line_r.w = 0;
        self.out_l.clear();
        self.out_r.clear();
        self.damp_l.clear();
        self.damp_r.clear();
        self.eq_out.reset();
        self.last = [f32::NAN; MAX_PARAMS];
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        for i in 0..BLOCK {
            let (l, r) = (left[i] as f64, right[i] as f64);
            let o_l = self.line_l.out_with(memory, &mut self.out_l);
            let o_r = self.line_r.out_with(memory, &mut self.out_r);
            let x_l = l + self.fb * self.damp_l.run(self.line_l.out(memory));
            let x_r = r + self.fb * self.damp_r.run(self.line_r.out(memory));
            self.line_l.write(memory, x_l as f32);
            self.line_r.write(memory, x_r as f32);
            left[i] = (self.dry * l + self.wet * o_l) as f32;
            right[i] = (self.dry * r + self.wet * o_r) as f32;
        }
        self.eq_out.process(left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        let m = self.last[lr::TIME_L].max(self.last[lr::TIME_R]).max(self.last[lr::FB_TIME_1]).max(self.last[lr::FB_TIME_2]);
        m as f64 / 1000.0 + 0.1
    }
    fn at_rest(&self) -> bool {
        self.eq_out.settled()
    }
}

pub mod lcr {
    pub const TIME_L: usize = 0;
    pub const TIME_R: usize = 1;
    pub const TIME_C: usize = 2;
    pub const FB_TIME: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const LEVEL_C: usize = 5;
    pub const DAMPING: usize = 6;
    pub const MIX: usize = 7;
    pub const EQ_LOW_FREQ: usize = 8;
    pub const PARAMS: usize = 12;
}

/// L/C/R Delay (C++: effects/LcrDelay.h, Delay mode 5).
pub struct LcrDelay {
    rate: f64,
    line: Line,
    tap_l: Tap,
    tap_r: Tap,
    tap_c: Tap,
    damp: Damping,
    eq_out: OutputEq,
    designed: bool,
    last: [f32; MAX_PARAMS],
    fb: f64,
    gain_c: f64,
    dry: f64,
    wet: f64,
}

impl LcrDelay {
    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..lcr::PARAMS {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        let rate = self.rate;
        let last = &self.last;
        self.fb = feedback_gain(last[lcr::FEEDBACK] as f64);
        let lc = math::lround(last[lcr::LEVEL_C] as f64) as f64 / 127.0;
        self.gain_c = lc * lc;
        let bal = ms_balance(math::lround(last[lcr::MIX] as f64) as f64);
        self.dry = bal.dry;
        self.wet = bal.wet;
        let e = lcr::EQ_LOW_FREQ;
        self.eq_out.set(last[e] as f64, last[e + 1] as f64, last[e + 2] as f64, last[e + 3] as f64, rate);
        let g = damping_coefficient(last[lcr::DAMPING] as f64);
        if !self.designed || g != self.damp.g {
            self.designed = true;
            self.damp.design(g, rate);
        }
        self.tap_l.set_length(ms_line_seconds(last[lcr::TIME_L] as f64) * rate);
        self.tap_r.set_length(ms_line_seconds(last[lcr::TIME_R] as f64) * rate);
        self.tap_c.set_length(ms_line_seconds(last[lcr::TIME_C] as f64) * rate);
        self.line.tap.set_length(ms_line_seconds(last[lcr::FB_TIME] as f64) * rate - self.damp.k as f64);
    }
}

impl Kernel for LcrDelay {
    const PARAMS: usize = lcr::PARAMS;
    fn memory(rate: f64) -> usize {
        ms_buffer_samples(rate)
    }
    fn new(rate: f64) -> Self {
        let n = ms_buffer_samples(rate);
        let mut s = LcrDelay {
            rate,
            line: Line { off: 0, len: n, ..Line::default() },
            tap_l: Tap::default(),
            tap_r: Tap::default(),
            tap_c: Tap::default(),
            damp: Damping::default(),
            eq_out: OutputEq::default(),
            designed: false,
            last: [f32::NAN; MAX_PARAMS],
            fb: 0.0,
            gain_c: 0.0,
            dry: 1.0,
            wet: 0.0,
        };
        s.eq_out.prepare(rate);
        s
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.line.clear(memory);
        self.line.w = 0;
        self.tap_l.clear();
        self.tap_r.clear();
        self.tap_c.clear();
        self.damp.clear();
        self.eq_out.reset();
        self.last = [f32::NAN; MAX_PARAMS];
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        for i in 0..BLOCK {
            let (l, r) = (left[i] as f64, right[i] as f64);
            let o_l = self.line.out_with(memory, &mut self.tap_l);
            let o_r = self.line.out_with(memory, &mut self.tap_r);
            let o_c = self.line.out_with(memory, &mut self.tap_c);
            let x = 0.5 * (l + r) + self.fb * self.damp.run(self.line.out(memory));
            self.line.write(memory, x as f32);
            let c = self.gain_c * o_c;
            left[i] = (self.dry * l + self.wet * (o_l + c)) as f32;
            right[i] = (self.dry * r + self.wet * (o_r + c)) as f32;
        }
        self.eq_out.process(left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        let m = self.last[lcr::TIME_L].max(self.last[lcr::TIME_R]).max(self.last[lcr::TIME_C]).max(self.last[lcr::FB_TIME]);
        m as f64 / 1000.0 + 0.1
    }
    fn at_rest(&self) -> bool {
        self.eq_out.settled()
    }
}

pub mod tempo_mono {
    pub const DELAY_TIME: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const DAMPING: usize = 2;
    pub const DIFFUSION: usize = 3;
    pub const LAG: usize = 4;
    pub const MIX: usize = 5;
    pub const EQ_LOW_FREQ: usize = 6;
    pub const PARAMS: usize = 10;
}

/// Tempo Mono Delay (C++: effects/TempoMonoDelay.h, Delay mode 6).
pub struct TempoMonoDelay {
    rate: f64,
    line: Line,
    tap_l: Tap,
    tap_r: Tap,
    damp: Damping,
    eq_out: OutputEq,
    designed: bool,
    last: [f32; MAX_PARAMS],
    last_tempo: f64,
    fb: f64,
    dry: f64,
    wet: f64,
    sec_l: f64,
    sec_r: f64,
}

impl TempoMonoDelay {
    fn buffer_samples(rate: f64) -> usize {
        math::ceil(MONO_LIMIT as f64 / DESIGN_RATE * rate) as usize + 2 * MAX_K + 8
    }
    fn update(&mut self, params: &[f32; MAX_PARAMS], tempo: f64) {
        let mut changed = tempo != self.last_tempo;
        for i in 0..tempo_mono::PARAMS {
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
        self.fb = feedback_gain(last[tempo_mono::FEEDBACK] as f64);
        let bal = tempo_balance(math::lround(last[tempo_mono::MIX] as f64) as f64);
        self.dry = bal.dry;
        self.wet = bal.wet;
        let e = tempo_mono::EQ_LOW_FREQ;
        self.eq_out.set(last[e] as f64, last[e + 1] as f64, last[e + 2] as f64, last[e + 3] as f64, rate);
        let g = damping_coefficient(last[tempo_mono::DAMPING] as f64);
        if !self.designed || g != self.damp.g {
            self.designed = true;
            self.damp.design(g, rate);
        }
        let lag = last[tempo_mono::LAG];
        let diff = last[tempo_mono::DIFFUSION];
        let note = mono_note(math::lround(last[tempo_mono::DELAY_TIME] as f64), self.last_tempo, (lag + diff.abs()) as f64);
        self.sec_l = mono_line_seconds(note, (lag + diff) as f64);
        self.sec_r = mono_line_seconds(note, (lag - diff) as f64);
        self.tap_l.set_length(self.sec_l * rate);
        self.tap_r.set_length(self.sec_r * rate);
        self.line.tap.set_length(mono_line_seconds(note, lag as f64) * rate - self.damp.k as f64);
    }
}

impl Kernel for TempoMonoDelay {
    const PARAMS: usize = tempo_mono::PARAMS;
    fn memory(rate: f64) -> usize {
        Self::buffer_samples(rate)
    }
    fn new(rate: f64) -> Self {
        let n = Self::buffer_samples(rate);
        let mut s = TempoMonoDelay {
            rate,
            line: Line { off: 0, len: n, ..Line::default() },
            tap_l: Tap::default(),
            tap_r: Tap::default(),
            damp: Damping::default(),
            eq_out: OutputEq::default(),
            designed: false,
            last: [f32::NAN; MAX_PARAMS],
            last_tempo: f64::NAN,
            fb: 0.0,
            dry: 1.0,
            wet: 0.0,
            sec_l: 0.0,
            sec_r: 0.0,
        };
        s.eq_out.prepare(rate);
        s
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.line.clear(memory);
        self.line.w = 0;
        self.tap_l.clear();
        self.tap_r.clear();
        self.damp.clear();
        self.eq_out.reset();
        self.last = [f32::NAN; MAX_PARAMS];
        self.last_tempo = f64::NAN;
        self.update(params, 120.0);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, tempo);
        for i in 0..BLOCK {
            let (l, r) = (left[i] as f64, right[i] as f64);
            let o_l = self.line.out_with(memory, &mut self.tap_l);
            let o_r = self.line.out_with(memory, &mut self.tap_r);
            let x = 0.5 * (l + r) + self.fb * self.damp.run(self.line.out(memory));
            self.line.write(memory, x as f32);
            left[i] = (self.dry * l + self.wet * o_l) as f32;
            right[i] = (self.dry * r + self.wet * o_r) as f32;
        }
        self.eq_out.process(left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        self.sec_l.max(self.sec_r) + 0.1
    }
    fn at_rest(&self) -> bool {
        self.eq_out.settled()
    }
}
