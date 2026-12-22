// SPDX-License-Identifier: AGPL-3.0-or-later
//! Neutral Oscairn Chorus, Dual Modulator and Detune kernels (Mode/Model Slice 10).
//!
//! The Yamaha kernels in `chorus.rs` are intentionally untouched. These kernels use the
//! parameter-set layouts in `plugin/src/tables.rs`, a quadrature stereo LFO for the two
//! modulated-delay types, and a Hann-windowed dual-tap granular pitch shifter for Detune.
//! All delay storage is in the host-provided `memory` slice; processing allocates nothing.
use crate::eq::{first_order_shelf_at, peaking, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod chorus_params {
    pub const LFO_SPEED: usize = 0;
    pub const PM_DEPTH: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const DELAY_OFFSET: usize = 3;
    pub const LOW_FREQ: usize = 4;
    pub const LOW_GAIN: usize = 5;
    pub const HIGH_FREQ: usize = 6;
    pub const HIGH_GAIN: usize = 7;
    pub const MID_FREQ: usize = 8;
    pub const MID_GAIN: usize = 9;
    pub const MID_WIDTH: usize = 10;
    pub const MIX: usize = 11;
    pub const INPUT_MODE: usize = 12;
    pub const COUNT: usize = 13;
}

pub mod dual_params {
    pub const LFO_SPEED: usize = 0;
    pub const AM_DEPTH: usize = 1;
    pub const PM_DEPTH: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const DELAY_OFFSET: usize = 4;
    pub const LOW_FREQ: usize = 5;
    pub const LOW_GAIN: usize = 6;
    pub const HIGH_FREQ: usize = 7;
    pub const HIGH_GAIN: usize = 8;
    pub const MID_FREQ: usize = 9;
    pub const MID_GAIN: usize = 10;
    pub const MID_WIDTH: usize = 11;
    pub const MIX: usize = 12;
    pub const INPUT_MODE: usize = 13;
    pub const COUNT: usize = 14;
}

pub mod detune_params {
    pub const DETUNE: usize = 0;
    pub const DELAY_L: usize = 1;
    pub const DELAY_R: usize = 2;
    pub const SPREAD: usize = 3;
    pub const LOW_FREQ: usize = 4;
    pub const LOW_GAIN: usize = 5;
    pub const HIGH_FREQ: usize = 6;
    pub const HIGH_GAIN: usize = 7;
    pub const MIX: usize = 8;
    pub const COUNT: usize = 9;
}

pub(crate) const WORD: f64 = 1.0 / 32768.0; // ChorusFamily.h:31
const TOP: f64 = 32767.0 / 32768.0; // ChorusFamily.h:31
const P_NEG_32: f64 = 1.0 / 4294967296.0; // ChorusFamily.h:350-352
const MAX_DELAY_MS: f64 = 50.0; // plugin/src/tables.rs:820,847,868-870
const MAX_PM_DEPTH: i32 = 127; // plugin/src/tables.rs:818,843,846
pub(crate) const FADE_SECONDS: f64 = 0.002; // Hall A's output ramp, hall.rs:384
const PITCH_WINDOW_SAMPLES: f64 = 2048.0; // ChorusFamily.h:307 and PitchNetwork.h:125-126 use this depth scale
const FEEDBACK_CEILING: f64 = 0.90 * (1.0 - WORD); // Slice 10's strict <0.90 ceiling, one reference word below
const PITCH_NETWORK_LONGEST: f64 = 1.0 + 2205.0 + 2880.0 + 2.0; // PitchNetwork.h:56-58

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Chorus,
    Dual,
    Detune,
}

#[derive(Clone, Copy)]
pub(crate) struct EqLayout {
    pub(crate) low_freq: usize,
    pub(crate) low_gain: usize,
    pub(crate) high_freq: usize,
    pub(crate) high_gain: usize,
    pub(crate) mid_freq: usize,
    pub(crate) mid_gain: usize,
    pub(crate) mid_width: usize,
    pub(crate) count: usize,
    pub(crate) mid: bool,
}

const CHORUS_EQ: EqLayout = EqLayout {
    low_freq: chorus_params::LOW_FREQ,
    low_gain: chorus_params::LOW_GAIN,
    high_freq: chorus_params::HIGH_FREQ,
    high_gain: chorus_params::HIGH_GAIN,
    mid_freq: chorus_params::MID_FREQ,
    mid_gain: chorus_params::MID_GAIN,
    mid_width: chorus_params::MID_WIDTH,
    count: chorus_params::COUNT,
    mid: true,
};
const DUAL_EQ: EqLayout = EqLayout {
    low_freq: dual_params::LOW_FREQ,
    low_gain: dual_params::LOW_GAIN,
    high_freq: dual_params::HIGH_FREQ,
    high_gain: dual_params::HIGH_GAIN,
    mid_freq: dual_params::MID_FREQ,
    mid_gain: dual_params::MID_GAIN,
    mid_width: dual_params::MID_WIDTH,
    count: dual_params::COUNT,
    mid: true,
};
const DETUNE_EQ: EqLayout = EqLayout {
    low_freq: detune_params::LOW_FREQ,
    low_gain: detune_params::LOW_GAIN,
    high_freq: detune_params::HIGH_FREQ,
    high_gain: detune_params::HIGH_GAIN,
    mid_freq: detune_params::LOW_FREQ,
    mid_gain: detune_params::LOW_GAIN,
    mid_width: detune_params::LOW_FREQ,
    count: detune_params::COUNT,
    mid: false,
};

pub(crate) fn value(p: f32, lo: f64, hi: f64, fallback: f64) -> f64 {
    if p.is_finite() {
        (p as f64).clamp(lo, hi)
    } else {
        fallback
    }
}

pub(crate) fn stepped(p: f32, lo: i64, hi: i64, fallback: i64) -> i64 {
    let v = if p.is_finite() { p as f64 } else { fallback as f64 };
    math::lround(v).clamp(lo, hi)
}

pub(crate) fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        DESIGN_RATE
    }
}

pub(crate) fn depth_word(v: i32) -> i32 {
    // ChorusFamily.h:422-423: floor(8192 v / 127).
    math::floor(8192.0 * v as f64 / 127.0) as i32
}

pub(crate) fn tenths_to_samples(ms: f64) -> i32 {
    // ChorusFamily.h:140-141: tenths of a ms to samples at 44.1 kHz.
    math::floor(math::lround(ms * 10.0) as f64 * 18063.0 / 4096.0) as i32
}

fn balance_word(v: i32) -> i32 {
    // ChorusFamily.h:124-132: the reference's equal-power balance word.
    if v < 1 {
        return 0;
    }
    if v >= 127 {
        return 32767;
    }
    math::ceil(32767.0 * math::sin(math::PI * (v - 1) as f64 / 252.0) - 0.5) as i32
}

fn clip(x: f64) -> f64 {
    let a = if x > TOP { TOP } else { x };
    if a < -1.0 {
        -1.0
    } else {
        a
    }
}

fn store(x: f64) -> f32 {
    if !x.is_finite() || x.abs() < P_NEG_32 {
        0.0
    } else {
        clip(x) as f32
    }
}

pub(crate) fn input(x: f32) -> f64 {
    if x.is_finite() {
        x as f64
    } else {
        0.0
    }
}

fn mix_value(p: f32, fallback: f64) -> f64 {
    // The task contract: -63 is dry and +63 is wet.
    (value(p, -63.0, 63.0, fallback) + 63.0) / 126.0
}

fn feedback_value(p: f32, scale: f64, fallback: i64) -> f64 {
    // ChorusFamily.h:485,543,606: signed feedback in 1/32768 words, with
    // the Slice 10 strict ceiling applied below.
    (stepped(p, -63, 63, fallback) as f64 * scale * WORD).clamp(-FEEDBACK_CEILING, FEEDBACK_CEILING)
}

fn mod_line_len(rate: f64) -> usize {
    let rate = safe_rate(rate);
    // Maximum Delay Offset plus the full PM excursion, scaled from 44.1 kHz.
    let full_pm = depth_word(2 * MAX_PM_DEPTH) as f64 * WORD * PITCH_WINDOW_SAMPLES;
    let design = tenths_to_samples(MAX_DELAY_MS) as f64 + 1.0 + full_pm;
    (math::ceil(design * rate / DESIGN_RATE) as usize + 4).max(8)
}

fn detune_line_len(rate: f64) -> usize {
    let rate = safe_rate(rate);
    // PitchNetwork.h's longest age already covers the initial delay and taps.
    (math::ceil(PITCH_NETWORK_LONGEST * rate / DESIGN_RATE) as usize + 4).max(8)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct RampedBand {
    b: Biquad,
    c: [Ramp; 5],
}

impl RampedBand {
    pub(crate) fn set(&mut self, d: &Biquad, n: i32, now: bool) {
        let target = [d.b0, d.b1, d.b2, d.a1, d.a2];
        for i in 0..5 {
            self.c[i].to(target[i], n, now);
        }
        self.sync();
    }

    fn sync(&mut self) {
        self.b.b0 = self.c[0].v;
        self.b.b1 = self.c[1].v;
        self.b.b2 = self.c[2].v;
        self.b.a1 = self.c[3].v;
        self.b.a2 = self.c[4].v;
    }

    pub(crate) fn run(&mut self, ch: usize, x: f32) -> f32 {
        for c in &mut self.c {
            c.next();
        }
        self.sync();
        self.b.run(ch, x)
    }
}

pub(crate) struct RampedEq {
    rate: f64,
    fade_len: i32,
    bands: [RampedBand; 3],
    last: [f32; MAX_PARAMS],
    layout: EqLayout,
}

impl RampedEq {
    pub(crate) fn new(rate: f64, layout: EqLayout) -> Self {
        let rate = safe_rate(rate);
        Self { rate, fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1), bands: [RampedBand::default(); 3], last: [f32::NAN; MAX_PARAMS], layout }
    }

    pub(crate) fn reset(&mut self) {
        for b in &mut self.bands {
            b.b.reset();
            b.c = [Ramp::default(); 5];
        }
        self.last = [f32::NAN; MAX_PARAMS];
    }

    pub(crate) fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let mut changed = now;
        for i in 0..self.layout.count {
            changed |= p[i].to_bits() != self.last[i].to_bits();
            self.last[i] = p[i];
        }
        if !changed {
            return;
        }
        let q = self.layout;
        let mut d = Biquad::default();
        first_order_shelf_at(&mut d, value(p[q.low_freq], 32.0, 2000.0, 250.0), value(p[q.low_gain], -12.0, 12.0, 0.0), false, self.rate);
        self.bands[0].set(&d, self.fade_len, now);
        if q.mid {
            peaking(
                &mut d,
                self.rate,
                value(p[q.mid_freq], 100.0, 10000.0, 1600.0).min(0.45 * self.rate),
                value(p[q.mid_gain], -12.0, 12.0, 0.0),
                value(p[q.mid_width], 0.1, 12.0, 0.7),
                false,
            );
        } else {
            d = Biquad::default();
        }
        self.bands[1].set(&d, self.fade_len, now);
        first_order_shelf_at(&mut d, value(p[q.high_freq], 500.0, 16000.0, 5000.0), value(p[q.high_gain], -12.0, 12.0, 0.0), true, self.rate);
        self.bands[2].set(&d, self.fade_len, now);
    }

    pub(crate) fn run(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (mut l, mut r) = (left, right);
        for b in &mut self.bands {
            l = b.run(0, l);
            r = b.run(1, r);
        }
        (if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 })
    }
}

pub(crate) fn read_linear(line: &[f32], write: usize, delay: f64) -> f64 {
    let len = line.len();
    if len < 2 {
        return 0.0;
    }
    let d = if delay.is_finite() { delay.clamp(1.0, (len - 2) as f64) } else { (len - 2) as f64 };
    let whole = d as usize;
    let fraction = d - whole as f64;
    let a = line[(write + len - whole) % len] as f64;
    let b = line[(write + len - whole - 1) % len] as f64;
    a + fraction * (b - a)
}

fn quadrature(phase: f64) -> (f64, f64) {
    let angle = 2.0 * math::PI * phase;
    (math::sin(angle), math::cos(angle))
}

struct Core {
    kind: Kind,
    rate: f64,
    line_len: usize,
    fade_len: i32,
    eq: RampedEq,
    last: [f32; MAX_PARAMS],
    lfo_hz: f64,
    mono: bool,
    write: usize,
    phase: f64,
    pitch_phase: f64,
    pm: Ramp,
    offset: Ramp,
    feedback: Ramp,
    am: Ramp,
    mix: Ramp,
    ratio: [Ramp; 2],
    delay: [Ramp; 2],
    near: Ramp,
    far: Ramp,
}

impl Core {
    fn new(rate: f64, kind: Kind) -> Self {
        let rate = safe_rate(rate);
        let (line_len, layout) = match kind {
            Kind::Chorus => (mod_line_len(rate), CHORUS_EQ),
            Kind::Dual => (mod_line_len(rate), DUAL_EQ),
            Kind::Detune => (detune_line_len(rate), DETUNE_EQ),
        };
        let fade_len = (math::lround(FADE_SECONDS * rate) as i32).max(1);
        Self {
            kind,
            rate,
            line_len,
            fade_len,
            eq: RampedEq::new(rate, layout),
            last: [f32::NAN; MAX_PARAMS],
            lfo_hz: 0.0,
            mono: false,
            write: 0,
            phase: 0.0,
            pitch_phase: 0.0,
            pm: Ramp::default(),
            offset: Ramp::default(),
            feedback: Ramp::default(),
            am: Ramp::default(),
            mix: Ramp::default(),
            ratio: [Ramp::default(); 2],
            delay: [Ramp::default(); 2],
            near: Ramp::default(),
            far: Ramp::default(),
        }
    }

    fn clear(&mut self, memory: &mut [f32]) {
        memory.fill(0.0);
        self.eq.reset();
        self.last = [f32::NAN; MAX_PARAMS];
        self.lfo_hz = 0.0;
        self.mono = false;
        self.write = 0;
        self.phase = 0.0;
        self.pitch_phase = 0.0;
        self.pm = Ramp::default();
        self.offset = Ramp::default();
        self.feedback = Ramp::default();
        self.am = Ramp::default();
        self.mix = Ramp::default();
        self.ratio = [Ramp::default(); 2];
        self.delay = [Ramp::default(); 2];
        self.near = Ramp::default();
        self.far = Ramp::default();
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let mut changed = now;
        for i in 0..self.eq.layout.count {
            changed |= p[i].to_bits() != self.last[i].to_bits();
            self.last[i] = p[i];
        }
        if !changed {
            return;
        }
        let n = self.fade_len;
        let rate_scale = self.rate / DESIGN_RATE;
        match self.kind {
            Kind::Chorus => {
                self.lfo_hz = value(p[chorus_params::LFO_SPEED], 0.0, 39.71, 0.21028518676757812);
                let pm = stepped(p[chorus_params::PM_DEPTH], 0, 127, 54);
                self.pm.to(depth_word(2 * pm as i32) as f64 * WORD * PITCH_WINDOW_SAMPLES * rate_scale, n, now);
                self.feedback.to(feedback_value(p[chorus_params::FEEDBACK], 250.0, 9), n, now);
                let offset = value(p[chorus_params::DELAY_OFFSET], 0.0, MAX_DELAY_MS, 9.9);
                self.offset.to((tenths_to_samples(offset) as f64 + 1.0) * rate_scale, n, now);
                self.am.to(0.0, n, now);
                self.mix.to(mix_value(p[chorus_params::MIX], -63.0), n, now);
                self.mono = stepped(p[chorus_params::INPUT_MODE], 0, 1, 1) == 0;
            }
            Kind::Dual => {
                self.lfo_hz = value(p[dual_params::LFO_SPEED], 0.0, 39.71, 0.25234222412109375);
                let am = stepped(p[dual_params::AM_DEPTH], 0, 127, 0);
                self.am.to(am as f64 / 127.0, n, now);
                let pm = stepped(p[dual_params::PM_DEPTH], 0, 127, 54);
                self.pm.to(depth_word(2 * pm as i32) as f64 * WORD * PITCH_WINDOW_SAMPLES * rate_scale, n, now);
                self.feedback.to(feedback_value(p[dual_params::FEEDBACK], 376.0, 13), n, now);
                let offset = value(p[dual_params::DELAY_OFFSET], 0.0, MAX_DELAY_MS, 17.1);
                self.offset.to((tenths_to_samples(offset) as f64 + 1.0) * rate_scale, n, now);
                self.mix.to(mix_value(p[dual_params::MIX], -63.0), n, now);
                self.mono = stepped(p[dual_params::INPUT_MODE], 0, 1, 0) == 0;
            }
            Kind::Detune => {
                let cents = stepped(p[detune_params::DETUNE], -50, 50, 10) as f64;
                self.ratio[0].to(math::powf(2.0, cents / 1200.0), n, now);
                self.ratio[1].to(math::powf(2.0, -cents / 1200.0), n, now);
                for channel in 0..2 {
                    let slot = if channel == 0 { detune_params::DELAY_L } else { detune_params::DELAY_R };
                    let ms = value(p[slot], 0.0, MAX_DELAY_MS, 0.0);
                    self.delay[channel].to((tenths_to_samples(ms) as f64 + 1.0) * rate_scale, n, now);
                }
                let spread = stepped(p[detune_params::SPREAD], 0, 63, 32) as i32;
                self.near.to(balance_word(64 + spread) as f64, n, now);
                self.far.to(balance_word(64 - spread) as f64, n, now);
                self.mix.to(mix_value(p[detune_params::MIX], -63.0), n, now);
            }
        }
        self.eq.update(p, now);
    }
}

fn pitch_tap(phase: f64, ratio: f64, base: f64, window: f64) -> (f64, f64) {
    let q = phase - math::floor(phase);
    // The read pointer advances by `ratio`; at a grain boundary the zero-
    // weight tap is replaced, so the Hann crossfade has no discontinuity.
    let delay = base + q * window * (1.0 - ratio);
    let weight = 0.5 - 0.5 * math::cos(2.0 * math::PI * q);
    (delay, weight)
}

impl Core {
    fn run_dry(&mut self, left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        for i in 0..BLOCK {
            self.mix.next();
            let (l, r) = self.eq.run(left[i], right[i]);
            left[i] = l;
            right[i] = r;
        }
    }

    fn run_mod(&mut self, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let size = self.line_len.min(memory.len() / 2);
        if size < 4 {
            self.run_dry(left, right);
            return;
        }
        let (line_l, rest) = memory.split_at_mut(size);
        let line_r = &mut rest[..size];
        let mut write = self.write % size;
        let mut phase = self.phase;
        for i in 0..BLOCK {
            let (sin_l, cos_r) = quadrature(phase);
            let pm = self.pm.next();
            let offset = self.offset.next();
            let feedback = self.feedback.next();
            let am = self.am.next();
            let mix = self.mix.next();
            let delay_l = (offset + pm * (0.5 + 0.5 * sin_l)).clamp(1.0, (size - 2) as f64);
            let delay_r = (offset + pm * (0.5 + 0.5 * cos_r)).clamp(1.0, (size - 2) as f64);
            let wet_l = read_linear(line_l, write, delay_l);
            let wet_r = read_linear(line_r, write, delay_r);
            let (il, ir) = (input(left[i]), input(right[i]));
            let (in_l, in_r) = if self.mono {
                let m = 0.5 * (il + ir);
                (m, m)
            } else {
                (il, ir)
            };
            line_l[write] = store(in_l + feedback * wet_l);
            line_r[write] = store(in_r + feedback * wet_r);
            let out_l = (1.0 - mix) * in_l + mix * wet_l * (1.0 + am * sin_l);
            let out_r = (1.0 - mix) * in_r + mix * wet_r * (1.0 + am * cos_r);
            let (ol, or) = self.eq.run(out_l as f32, out_r as f32);
            left[i] = ol;
            right[i] = or;
            write = (write + 1) % size;
            phase += self.lfo_hz / self.rate;
            phase -= math::floor(phase);
        }
        self.write = write;
        self.phase = phase;
    }

    fn run_detune(&mut self, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let size = self.line_len.min(memory.len() / 2);
        if size < 4 {
            self.run_dry(left, right);
            return;
        }
        let (line_l, rest) = memory.split_at_mut(size);
        let line_r = &mut rest[..size];
        let mut write = self.write % size;
        let mut pitch_phase = self.pitch_phase;
        let window = PITCH_WINDOW_SAMPLES * self.rate / DESIGN_RATE;
        for i in 0..BLOCK {
            let ratio_l = self.ratio[0].next();
            let ratio_r = self.ratio[1].next();
            let base_l = self.delay[0].next() + window;
            let base_r = self.delay[1].next() + window;
            let (delay_l0, weight_l0) = pitch_tap(pitch_phase, ratio_l, base_l, window);
            let (delay_l1, weight_l1) = pitch_tap(pitch_phase + 0.5, ratio_l, base_l, window);
            let (delay_r0, weight_r0) = pitch_tap(pitch_phase, ratio_r, base_r, window);
            let (delay_r1, weight_r1) = pitch_tap(pitch_phase + 0.5, ratio_r, base_r, window);
            let voice_l = read_linear(line_l, write, delay_l0) * weight_l0 + read_linear(line_l, write, delay_l1) * weight_l1;
            let voice_r = read_linear(line_r, write, delay_r0) * weight_r0 + read_linear(line_r, write, delay_r1) * weight_r1;
            let near = self.near.next();
            let far = self.far.next();
            let sum = near + far;
            let (near, far) = if sum > 0.0 { (near / sum, far / sum) } else { (0.5, 0.5) };
            let wet_l = near * voice_l + far * voice_r;
            let wet_r = near * voice_r + far * voice_l;
            let il = input(left[i]);
            let ir = input(right[i]);
            line_l[write] = store(il);
            line_r[write] = store(ir);
            let mix = self.mix.next();
            let out_l = (1.0 - mix) * il + mix * wet_l;
            let out_r = (1.0 - mix) * ir + mix * wet_r;
            let (ol, or) = self.eq.run(out_l as f32, out_r as f32);
            left[i] = ol;
            right[i] = or;
            write = (write + 1) % size;
            pitch_phase += 1.0 / window;
            pitch_phase -= math::floor(pitch_phase);
        }
        self.write = write;
        self.pitch_phase = pitch_phase;
    }

    fn run(&mut self, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        match self.kind {
            Kind::Chorus | Kind::Dual => self.run_mod(memory, left, right),
            Kind::Detune => self.run_detune(memory, left, right),
        }
    }

    fn quiet_seconds(&self) -> f64 {
        self.line_len as f64 / self.rate + 0.1
    }
}

pub struct OscairnChorus {
    core: Core,
}

impl Kernel for OscairnChorus {
    const PARAMS: usize = chorus_params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * mod_line_len(rate)
    }

    fn new(rate: f64) -> Self {
        Self { core: Core::new(rate, Kind::Chorus) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.core.update(params, false);
        self.core.run(memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.core.quiet_seconds()
    }
}

pub struct OscairnDualModulator {
    core: Core,
}

impl Kernel for OscairnDualModulator {
    const PARAMS: usize = dual_params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * mod_line_len(rate)
    }

    fn new(rate: f64) -> Self {
        Self { core: Core::new(rate, Kind::Dual) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.core.update(params, false);
        self.core.run(memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.core.quiet_seconds()
    }
}

pub struct OscairnDetune {
    core: Core,
}

impl Kernel for OscairnDetune {
    const PARAMS: usize = detune_params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * detune_line_len(rate)
    }

    fn new(rate: f64) -> Self {
        Self { core: Core::new(rate, Kind::Detune) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.core.update(params, false);
        self.core.run(memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.core.quiet_seconds()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chorus_defaults() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[chorus_params::LFO_SPEED] = 4.0;
        p[chorus_params::PM_DEPTH] = 127.0;
        p[chorus_params::FEEDBACK] = 0.0;
        p[chorus_params::DELAY_OFFSET] = 10.0;
        p[chorus_params::LOW_FREQ] = 250.0;
        p[chorus_params::HIGH_FREQ] = 5000.0;
        p[chorus_params::MID_FREQ] = 1600.0;
        p[chorus_params::MID_WIDTH] = 0.7;
        p[chorus_params::MIX] = 63.0;
        p[chorus_params::INPUT_MODE] = 1.0;
        p
    }

    fn dual_defaults() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[dual_params::LFO_SPEED] = 4.0;
        p[dual_params::AM_DEPTH] = 0.0;
        p[dual_params::PM_DEPTH] = 127.0;
        p[dual_params::FEEDBACK] = 0.0;
        p[dual_params::DELAY_OFFSET] = 10.0;
        p[dual_params::LOW_FREQ] = 250.0;
        p[dual_params::HIGH_FREQ] = 5000.0;
        p[dual_params::MID_FREQ] = 1600.0;
        p[dual_params::MID_WIDTH] = 0.7;
        p[dual_params::MIX] = 63.0;
        p[dual_params::INPUT_MODE] = 1.0;
        p
    }

    fn detune_defaults() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[detune_params::DETUNE] = 25.0;
        p[detune_params::DELAY_L] = 0.0;
        p[detune_params::DELAY_R] = 0.0;
        p[detune_params::SPREAD] = 63.0;
        p[detune_params::LOW_FREQ] = 250.0;
        p[detune_params::HIGH_FREQ] = 5000.0;
        p[detune_params::MIX] = 63.0;
        p
    }

    fn render<K: Kernel, F: FnMut(usize) -> (f32, f32)>(rate: f64, p: &[f32; MAX_PARAMS], frames: usize, mut signal: F) -> (Vec<f32>, Vec<f32>) {
        assert_eq!(frames % BLOCK, 0);
        let mut kernel = K::new(rate);
        let mut memory = vec![0.0; K::memory(rate)];
        kernel.initialize(p, &mut memory);
        let (mut out_l, mut out_r) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        for at in (0..frames).step_by(BLOCK) {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            for i in 0..BLOCK {
                (l[i], r[i]) = signal(at + i);
            }
            kernel.process(p, 120.0, &mut memory, &mut l, &mut r);
            out_l.extend_from_slice(&l);
            out_r.extend_from_slice(&r);
        }
        (out_l, out_r)
    }

    fn assert_finite(l: &[f32], r: &[f32]) {
        assert!(l.iter().chain(r).all(|x| x.is_finite()));
    }

    fn different(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).any(|(&x, &y)| (x - y).abs() > 1.0e-4)
    }

    fn rms(x: &[f32]) -> f64 {
        let sum = x.iter().fold(0.0, |sum, &v| sum + v as f64 * v as f64);
        math::sqrt(sum / x.len().max(1) as f64)
    }

    #[test]
    fn finite_and_silent_at_44100_48000_and_96000() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let (l, r) = render::<OscairnChorus, _>(rate, &chorus_defaults(), 1024, |_| (0.25, -0.125));
            assert_finite(&l, &r);
            let (l, r) = render::<OscairnChorus, _>(rate, &chorus_defaults(), 1024, |_| (0.0, 0.0));
            assert!(l.iter().chain(&r).all(|&x| x == 0.0));
            let (l, r) = render::<OscairnDualModulator, _>(rate, &dual_defaults(), 1024, |_| (0.25, -0.125));
            assert_finite(&l, &r);
            let (l, r) = render::<OscairnDualModulator, _>(rate, &dual_defaults(), 1024, |_| (0.0, 0.0));
            assert!(l.iter().chain(&r).all(|&x| x == 0.0));
            let (l, r) = render::<OscairnDetune, _>(rate, &detune_defaults(), 1024, |_| (0.25, -0.125));
            assert_finite(&l, &r);
            let (l, r) = render::<OscairnDetune, _>(rate, &detune_defaults(), 1024, |_| (0.0, 0.0));
            assert!(l.iter().chain(&r).all(|&x| x == 0.0));
        }
    }

    #[test]
    fn chorus_quadrature_lfo_produces_stereo_modulation() {
        let rate = 48000.0;
        let tone = |i| {
            let x = 0.25 * (2.0 * math::PI * 440.0 * i as f64 / rate).sin() as f32;
            (x, x)
        };
        let (slow_l, slow_r) = render::<OscairnChorus, _>(rate, &chorus_defaults(), 4096, tone);
        let mut fast = chorus_defaults();
        fast[chorus_params::LFO_SPEED] = 12.0;
        let (fast_l, fast_r) = render::<OscairnChorus, _>(rate, &fast, 4096, tone);
        assert!(slow_l.iter().zip(&slow_r).any(|(&l, &r)| (l - r).abs() > 1.0e-5));
        assert!(different(&slow_l, &fast_l) || different(&slow_r, &fast_r));
        assert_finite(&fast_l, &fast_r);
    }

    #[test]
    fn dual_modulator_am_and_pm_both_change_output() {
        let rate = 48000.0;
        let mut am = dual_defaults();
        am[dual_params::PM_DEPTH] = 0.0;
        am[dual_params::AM_DEPTH] = 127.0;
        let (am_l, am_r) = render::<OscairnDualModulator, _>(rate, &am, 4096, |_| (0.25, 0.25));
        let mut no_am = am;
        no_am[dual_params::AM_DEPTH] = 0.0;
        let (dry_l, dry_r) = render::<OscairnDualModulator, _>(rate, &no_am, 4096, |_| (0.25, 0.25));
        assert!(different(&am_l, &dry_l) || different(&am_r, &dry_r), "AM depth did not modulate");
        let tone = |i| {
            let x = 0.25 * (2.0 * math::PI * 440.0 * i as f64 / rate).sin() as f32;
            (x, x)
        };
        let (pm_l, pm_r) = render::<OscairnDualModulator, _>(rate, &dual_defaults(), 4096, tone);
        let mut no_pm = dual_defaults();
        no_pm[dual_params::PM_DEPTH] = 0.0;
        let (fixed_l, fixed_r) = render::<OscairnDualModulator, _>(rate, &no_pm, 4096, tone);
        assert!(different(&pm_l, &fixed_l) || different(&pm_r, &fixed_r), "PM depth did not modulate");
        assert_finite(&am_l, &am_r);
        assert_finite(&pm_l, &pm_r);
    }

    fn crossings(x: &[f32]) -> usize {
        let mut count = 0;
        let mut previous = 0.0;
        for &v in x {
            if v == 0.0 {
                continue;
            }
            if previous != 0.0 && (previous < 0.0) != (v < 0.0) {
                count += 1;
            }
            previous = v;
        }
        count
    }

    #[test]
    fn detune_shifts_pitch_and_widens_stereo() {
        let rate = 48000.0;
        let tone = |i| {
            let x = 0.2 * (2.0 * math::PI * 1000.0 * i as f64 / rate).sin() as f32;
            (x, x)
        };
        let mut plain = detune_defaults();
        plain[detune_params::DETUNE] = 0.0;
        plain[detune_params::SPREAD] = 0.0;
        let (plain_l, _) = render::<OscairnDetune, _>(rate, &plain, 8192, tone);
        let mut shifted = detune_defaults();
        shifted[detune_params::DETUNE] = 50.0;
        let (shift_l, shift_r) = render::<OscairnDetune, _>(rate, &shifted, 8192, tone);
        let plain_crossings = crossings(&plain_l[2048..6144]);
        let shifted_crossings = crossings(&shift_l[2048..6144]);
        assert!(shifted_crossings.abs_diff(plain_crossings) >= 2, "detune did not shift pitch: plain={plain_crossings}, shifted={shifted_crossings}");
        assert!(shift_l.iter().zip(&shift_r).any(|(&l, &r)| (l - r).abs() > 1.0e-5), "detune did not widen stereo");
        assert_finite(&shift_l, &shift_r);
        assert!(rms(&shift_l[2048..]) > 0.0, "detune produced silence");
    }

    #[test]
    fn output_eq_gain_jumps_ramp_without_a_step() {
        let rate = 48000.0;
        for (band, gain_slot, freq_slot, hz) in [
            (0, chorus_params::LOW_GAIN, chorus_params::LOW_FREQ, 100.0),
            (1, chorus_params::MID_GAIN, chorus_params::MID_FREQ, 1600.0),
            (2, chorus_params::HIGH_GAIN, chorus_params::HIGH_FREQ, 10000.0),
        ] {
            let mut eq = RampedEq::new(rate, CHORUS_EQ);
            let mut p = chorus_defaults();
            p[chorus_params::LOW_GAIN] = 0.0;
            p[chorus_params::MID_GAIN] = 0.0;
            p[chorus_params::HIGH_GAIN] = 0.0;
            p[freq_slot] = hz as f32;
            eq.update(&p, true);
            for _ in 0..256 {
                eq.run(0.25, 0.25);
            }
            let coefficients = |b: &Biquad| [b.b0, b.b1, b.b2, b.a1, b.a2];
            let (before, _) = eq.run(0.25, 0.25);
            let initial = coefficients(&eq.bands[band].b);
            p[gain_slot] = 12.0;
            eq.update(&p, false);
            let mut previous = before;
            let mut first_delta = 0.0f32;
            let mut largest_delta = 0.0f32;
            let mut first = [0.0; 5];
            for i in 0..eq.fade_len as usize {
                let (l, _) = eq.run(0.25, 0.25);
                let delta = (l - previous).abs();
                if i == 0 {
                    first_delta = delta;
                    first = coefficients(&eq.bands[band].b);
                }
                largest_delta = largest_delta.max(delta);
                previous = l;
            }
            let final_coefficients = coefficients(&eq.bands[band].b);
            assert!(first_delta < 0.2, "slot {gain_slot}: step discontinuity {first_delta}");
            assert!(largest_delta < 0.2, "slot {gain_slot}: ramp delta {largest_delta}");
            assert_ne!(first, final_coefficients, "slot {gain_slot}: coefficients jumped to target");
            assert_ne!(initial, final_coefficients, "slot {gain_slot}: gain did not change");
        }
    }

    fn probe<K: Kernel>(rate: f64, mut p: [f32; MAX_PARAMS], index: usize, lo: f64, hi: f64) {
        for v in [0.0, 1.0, lo as f32, hi as f32, (lo - 100.0) as f32, (hi + 100.0) as f32, f32::NAN, f32::INFINITY] {
            p[index] = v;
            let (l, r) = render::<K, _>(rate, &p, 64, |i| if i < BLOCK { (0.5, -0.5) } else { (0.0, 0.0) });
            assert_finite(&l, &r);
        }
    }

    #[test]
    fn parameter_extremes_and_short_memory_stay_finite() {
        let chorus_ranges = [
            (chorus_params::LFO_SPEED, 0.0, 39.71),
            (chorus_params::PM_DEPTH, 0.0, 127.0),
            (chorus_params::FEEDBACK, -63.0, 63.0),
            (chorus_params::DELAY_OFFSET, 0.0, 50.0),
            (chorus_params::LOW_FREQ, 32.0, 2000.0),
            (chorus_params::LOW_GAIN, -12.0, 12.0),
            (chorus_params::HIGH_FREQ, 500.0, 16000.0),
            (chorus_params::HIGH_GAIN, -12.0, 12.0),
            (chorus_params::MID_FREQ, 100.0, 10000.0),
            (chorus_params::MID_GAIN, -12.0, 12.0),
            (chorus_params::MID_WIDTH, 0.1, 12.0),
            (chorus_params::MIX, -63.0, 63.0),
            (chorus_params::INPUT_MODE, 0.0, 1.0),
        ];
        let dual_ranges = [
            (dual_params::LFO_SPEED, 0.0, 39.71),
            (dual_params::AM_DEPTH, 0.0, 127.0),
            (dual_params::PM_DEPTH, 0.0, 127.0),
            (dual_params::FEEDBACK, -63.0, 63.0),
            (dual_params::DELAY_OFFSET, 0.0, 50.0),
            (dual_params::LOW_FREQ, 32.0, 2000.0),
            (dual_params::LOW_GAIN, -12.0, 12.0),
            (dual_params::HIGH_FREQ, 500.0, 16000.0),
            (dual_params::HIGH_GAIN, -12.0, 12.0),
            (dual_params::MID_FREQ, 100.0, 10000.0),
            (dual_params::MID_GAIN, -12.0, 12.0),
            (dual_params::MID_WIDTH, 0.1, 12.0),
            (dual_params::MIX, -63.0, 63.0),
            (dual_params::INPUT_MODE, 0.0, 1.0),
        ];
        let detune_ranges = [
            (detune_params::DETUNE, -50.0, 50.0),
            (detune_params::DELAY_L, 0.0, 50.0),
            (detune_params::DELAY_R, 0.0, 50.0),
            (detune_params::SPREAD, 0.0, 63.0),
            (detune_params::LOW_FREQ, 32.0, 2000.0),
            (detune_params::LOW_GAIN, -12.0, 12.0),
            (detune_params::HIGH_FREQ, 500.0, 16000.0),
            (detune_params::HIGH_GAIN, -12.0, 12.0),
            (detune_params::MIX, -63.0, 63.0),
        ];
        for rate in [44100.0, 96000.0] {
            for (index, lo, hi) in chorus_ranges {
                probe::<OscairnChorus>(rate, chorus_defaults(), index, lo, hi);
            }
            for (index, lo, hi) in dual_ranges {
                probe::<OscairnDualModulator>(rate, dual_defaults(), index, lo, hi);
            }
            for (index, lo, hi) in detune_ranges {
                probe::<OscairnDetune>(rate, detune_defaults(), index, lo, hi);
            }
        }
        let p = detune_defaults();
        let mut kernel = OscairnDetune::new(48000.0);
        let mut memory = [];
        kernel.initialize(&p, &mut memory);
        let (mut l, mut r) = ([0.5; BLOCK], [-0.5; BLOCK]);
        kernel.process(&p, 120.0, &mut memory, &mut l, &mut r);
        assert_finite(&l, &r);
        assert!(read_linear(&[0.0; 4], 0, 1.0e30).is_finite());
        assert!(read_linear(&[0.0; 4], 0, f64::NAN).is_finite());
    }
}
