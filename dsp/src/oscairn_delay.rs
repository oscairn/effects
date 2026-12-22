// SPDX-License-Identifier: AGPL-3.0-or-later
//! Neutral Oscairn delay kernels for the four Delay Types.
//!
//! The time, feedback, damping and balance laws are the delay family's laws in
//! `cross.rs` (C++ `effects/TempoCrossDelay.h`). Delay reads are linearly
//! interpolated and their lengths glide as in `delay.rs`. Output shelves use the
//! ramped RBJ sections from `plate.rs`/`monotank::Shelf`; all state lives in the
//! caller-provided memory or in the kernel value.
use crate::cross as family;
use crate::delays;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

#[cfg(test)]
extern crate alloc;

pub mod cross {
    pub const TIME_LR: usize = 0;
    pub const TIME_RL: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const INPUT: usize = 3;
    pub const DAMPING: usize = 4;
    pub const MIX: usize = 5;
    pub const EQ_LOW_FREQ: usize = 6;
    pub const EQ_HIGH_FREQ: usize = EQ_LOW_FREQ + 2;
    pub const COUNT: usize = 10;
}
pub mod stereo {
    pub const TIME_L: usize = 0;
    pub const TIME_R: usize = 1;
    pub const FB_TIME_1: usize = 2;
    pub const FB_TIME_2: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const DAMPING: usize = 5;
    pub const MIX: usize = 6;
    pub const EQ_LOW_FREQ: usize = 7;
    pub const EQ_HIGH_FREQ: usize = EQ_LOW_FREQ + 2;
    pub const COUNT: usize = 11;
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
    pub const EQ_HIGH_FREQ: usize = EQ_LOW_FREQ + 2;
    pub const COUNT: usize = 12;
}
pub mod mono {
    pub const DELAY_TIME: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const DAMPING: usize = 2;
    pub const DIFFUSION: usize = 3;
    pub const LAG: usize = 4;
    pub const MIX: usize = 5;
    pub const EQ_LOW_FREQ: usize = 6;
    pub const EQ_HIGH_FREQ: usize = EQ_LOW_FREQ + 2;
    pub const COUNT: usize = 10;
}

const CROSS: u8 = 0;
const STEREO: u8 = 1;
const LCR: u8 = 2;
const MONO: u8 = 3;
const LINES: usize = 4;
const TAPS_PER_LINE: usize = 4;
const TAP_COUNT: usize = LINES * TAPS_PER_LINE;

/// A ring line in the host-provided f32 memory. `w` is the next write slot.
#[derive(Clone, Copy, Debug, Default)]
struct Line {
    off: usize,
    len: usize,
    w: usize,
}

/// A fractional read with the same 50 ms glide and half-sample slew limit as
/// `delay.rs`'s tempo delay. `current` is never allowed to leave the line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tap {
    pub(crate) current: f64,
    pub(crate) target: f64,
    pub(crate) glide: f64,
}
impl Default for Tap {
    fn default() -> Self {
        Tap { current: 1.0, target: 1.0, glide: 0.0 }
    }
}
impl Tap {
    fn clear(&mut self) {
        self.current = 1.0;
        self.target = 1.0;
    }
    pub(crate) fn set(&mut self, samples: f64, now: bool) {
        let samples = if samples.is_finite() { samples } else { 1.0 };
        self.target = samples;
        if now {
            self.current = samples;
        }
    }
    #[inline]
    pub(crate) fn advance(&mut self) {
        let delta = ((self.target - self.current) * self.glide).clamp(-0.5, 0.5);
        self.current += delta;
        if (self.target - self.current).abs() < 1e-3 {
            self.current = self.target;
        }
    }
}

/// The family's two-tap high-damping filter, with its coefficient ramped.
/// At ratio 1 it is unity; at ratio 0.1 its Nyquist zero is the reference law.
#[derive(Clone, Copy, Debug, Default)]
struct Damping {
    g: Ramp,
    x1: f64,
}
impl Damping {
    fn clear(&mut self) {
        self.x1 = 0.0;
        self.g = Ramp::default();
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let g = self.g.next();
        let y = (1.0 - g) * x + g * self.x1;
        self.x1 = x;
        y
    }
}

/// Second-order RBJ shelf with linearly ramped coefficients and per-channel state.
/// The equations and operation order are from `plate.rs`/`monotank::Shelf`.
#[derive(Clone, Copy, Debug, Default)]
struct Shelf {
    b0: Ramp,
    b1: Ramp,
    b2: Ramp,
    a1: Ramp,
    a2: Ramp,
    x1: [f64; 2],
    x2: [f64; 2],
    y1: [f64; 2],
    y2: [f64; 2],
}
impl Shelf {
    fn set(&mut self, high: bool, hz: f64, g_db: f64, rate: f64, n: i32, now: bool) {
        let a = math::powf(10.0, g_db / 40.0);
        let w0 = 2.0 * PI * hz.min(0.45 * rate) / rate;
        let c = math::cos(w0);
        let s_a = 2.0 * math::sqrt(a) * math::sin(w0) / 2.0 * math::sqrt(2.0);
        let s = if high { -1.0 } else { 1.0 };
        let c0 = a * ((a + 1.0) - s * (a - 1.0) * c + s_a);
        let c1 = s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * c);
        let c2 = a * ((a + 1.0) - s * (a - 1.0) * c - s_a);
        let d0 = (a + 1.0) + s * (a - 1.0) * c + s_a;
        let d1 = -s * 2.0 * ((a - 1.0) + s * (a + 1.0) * c);
        let d2 = (a + 1.0) + s * (a - 1.0) * c - s_a;
        self.b0.to(c0 / d0, n, now);
        self.b1.to(c1 / d0, n, now);
        self.b2.to(c2 / d0, n, now);
        self.a1.to(d1 / d0, n, now);
        self.a2.to(d2 / d0, n, now);
    }
    #[inline]
    fn step(&mut self) {
        self.b0.next();
        self.b1.next();
        self.b2.next();
        self.a1.next();
        self.a2.next();
    }
    #[inline]
    fn run(&mut self, channel: usize, x: f64) -> f64 {
        let y = self.b0.v * x + self.b1.v * self.x1[channel] + self.b2.v * self.x2[channel] - self.a1.v * self.y1[channel] - self.a2.v * self.y2[channel];
        self.x2[channel] = self.x1[channel];
        self.x1[channel] = x;
        self.y2[channel] = self.y1[channel];
        self.y1[channel] = y;
        y
    }
}

struct Core {
    rate: f64,
    fade_len: i32,
    lines: [Line; LINES],
    taps: [Tap; TAP_COUNT],
    damping: [Damping; LINES],
    lo: Shelf,
    hi: Shelf,
    dry: Ramp,
    wet: Ramp,
    fb: Ramp,
    center: Ramp,
    last: [f32; MAX_PARAMS],
    last_tempo: f64,
    have: bool,
    quiet: f64,
}

fn line_count(kind: u8) -> usize {
    if kind == CROSS || kind == STEREO {
        2
    } else {
        1
    }
}

fn max_seconds(kind: u8) -> f64 {
    if kind == MONO {
        // TempoMonoDelay.h: the mono line holds twice the stereo line limit.
        delays::MONO_LIMIT as f64 / family::DESIGN_RATE
    } else {
        // CrossDelay.h/LRDelay.h/LcrDelay.h: the 1638.3 ms parameter maximum.
        family::MAX_LINE_MS / 1000.0
    }
}

fn make_lines(kind: u8, rate: f64) -> ([Line; LINES], usize) {
    // The existing delay buffers use ceil(max seconds * rate) + 2*MAX_K + 8.
    let n = (math::ceil(max_seconds(kind) * rate) as usize + 2 * family::MAX_K + 8).max(2 * family::MAX_K + 8);
    let mut lines = [Line::default(); LINES];
    let mut off = 0;
    for line in lines.iter_mut().take(line_count(kind)) {
        line.off = off;
        line.len = n;
        off += n;
    }
    (lines, off)
}

impl Core {
    fn new(rate: f64, kind: u8) -> Core {
        let rate = if rate.is_finite() && rate > 0.0 { rate } else { family::DESIGN_RATE };
        let (lines, _) = make_lines(kind, rate);
        let mut taps = [Tap::default(); TAP_COUNT];
        let glide = 1.0 - math::exp(-1.0 / (0.05 * rate));
        for tap in &mut taps {
            tap.glide = glide;
        }
        Core {
            rate,
            // MonoTankReverb.h/plate.rs: gains and coefficients ramp over 5 ms.
            fade_len: (math::lround(0.005 * rate) as i32).max(1),
            lines,
            taps,
            damping: [Damping::default(); LINES],
            lo: Shelf::default(),
            hi: Shelf::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            fb: Ramp::default(),
            center: Ramp::default(),
            last: [f32::NAN; MAX_PARAMS],
            last_tempo: f64::NAN,
            have: false,
            quiet: 0.1,
        }
    }

    fn clear(&mut self, memory: &mut [f32]) {
        for x in memory.iter_mut() {
            *x = 0.0;
        }
        for line in &mut self.lines {
            line.w = 0;
        }
        for tap in &mut self.taps {
            tap.clear();
        }
        for damping in &mut self.damping {
            damping.clear();
        }
        self.lo = Shelf::default();
        self.hi = Shelf::default();
        self.dry = Ramp::default();
        self.wet = Ramp::default();
        self.fb = Ramp::default();
        self.center = Ramp::default();
        self.last = [f32::NAN; MAX_PARAMS];
        self.last_tempo = f64::NAN;
        self.have = false;
        self.quiet = 0.1;
    }
}

fn value(params: &[f32; MAX_PARAMS], index: usize) -> f64 {
    let v = params[index] as f64;
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn ms_value(v: f64) -> f64 {
    family::ms_line_seconds(v)
}

fn feedback_value(v: f64) -> f64 {
    // Task text: signed feedback is clamped below 0.98 in magnitude.
    family::feedback_gain(v).clamp(-0.98, 0.98)
}

fn balance_value(v: f64) -> family::Balance {
    // The family's equal-power law gives dry at -63, wet at +63, and an
    // equal-power 50/50 point at zero (TempoCrossDelay.h, tempoBalance).
    family::tempo_balance(math::lround(v.clamp(-63.0, 63.0)) as f64)
}

impl Core {
    fn set_tap(&mut self, line: usize, tap: usize, seconds: f64, now: bool) {
        let len = self.lines[line].len;
        if len < 3 {
            return;
        }
        let samples = (seconds * self.rate).clamp(1.0, (len - 2) as f64);
        self.taps[line * TAPS_PER_LINE + tap].set(samples, now);
    }

    fn set(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, kind: u8) {
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.last_tempo = tempo;
        let rate = self.rate;
        let fb_index = match kind {
            CROSS => cross::FEEDBACK,
            STEREO => stereo::FEEDBACK,
            LCR => lcr::FEEDBACK,
            _ => mono::FEEDBACK,
        };
        self.fb.to(feedback_value(value(params, fb_index)), n, now);
        let mix_index = match kind {
            CROSS => cross::MIX,
            STEREO => stereo::MIX,
            LCR => lcr::MIX,
            _ => mono::MIX,
        };
        let balance = balance_value(value(params, mix_index));
        self.dry.to(balance.dry, n, now);
        self.wet.to(balance.wet, n, now);
        let damping_index = match kind {
            CROSS => cross::DAMPING,
            STEREO => stereo::DAMPING,
            LCR => lcr::DAMPING,
            _ => mono::DAMPING,
        };
        let g = family::damping_coefficient(value(params, damping_index));
        for damping in self.damping.iter_mut().take(line_count(kind)) {
            damping.g.to(g, n, now);
        }
        let eq = match kind {
            CROSS => cross::EQ_LOW_FREQ,
            STEREO => stereo::EQ_LOW_FREQ,
            LCR => lcr::EQ_LOW_FREQ,
            _ => mono::EQ_LOW_FREQ,
        };
        // Ranges are the exact DELAY contracts in plugin/src/tables.rs.
        let low_hz = value(params, eq).clamp(32.0, 2000.0);
        let low_db = value(params, eq + 1).clamp(-12.0, 12.0);
        let high_hz = value(params, eq + 2).clamp(500.0, 16000.0);
        let high_db = value(params, eq + 3).clamp(-12.0, 12.0);
        self.lo.set(false, low_hz, low_db, rate, n, now);
        self.hi.set(true, high_hz, high_db, rate, n, now);
        if kind == LCR {
            // LcrDelay.h: centre gain is (rounded Level C / 127)^2.
            let level = math::lround(value(params, lcr::LEVEL_C).clamp(0.0, 127.0)) as f64 / 127.0;
            self.center.to(level * level, n, now);
        } else {
            self.center.to(0.0, n, now);
        }

        match kind {
            CROSS => {
                let lr = ms_value(value(params, cross::TIME_LR));
                let rl = ms_value(value(params, cross::TIME_RL));
                self.set_tap(0, 0, lr, now);
                self.set_tap(1, 0, rl, now);
                self.quiet = lr.max(rl) + 0.1;
            }
            STEREO => {
                let times = [
                    ms_value(value(params, stereo::TIME_L)),
                    ms_value(value(params, stereo::TIME_R)),
                    ms_value(value(params, stereo::FB_TIME_1)),
                    ms_value(value(params, stereo::FB_TIME_2)),
                ];
                self.set_tap(0, 0, times[0], now);
                self.set_tap(1, 0, times[1], now);
                self.set_tap(0, 1, times[2], now);
                self.set_tap(1, 1, times[3], now);
                self.quiet = times.into_iter().fold(0.0, f64::max) + 0.1;
            }
            LCR => {
                let times = [
                    ms_value(value(params, lcr::TIME_L)),
                    ms_value(value(params, lcr::TIME_R)),
                    ms_value(value(params, lcr::TIME_C)),
                    ms_value(value(params, lcr::FB_TIME)),
                ];
                for tap in 0..4 {
                    self.set_tap(0, tap, times[tap], now);
                }
                self.quiet = times.into_iter().fold(0.0, f64::max) + 0.1;
            }
            _ => {
                let tempo = if tempo.is_finite() && tempo > 0.0 { tempo } else { 120.0 };
                let note_index = math::lround(value(params, mono::DELAY_TIME)).clamp(0, 19);
                // Task text: Lag and Diffusion are -63..63 ms.
                let lag = value(params, mono::LAG).clamp(-63.0, 63.0);
                let diffusion = value(params, mono::DIFFUSION).clamp(-63.0, 63.0);
                // TempoMonoDelay.h: halve the note while the longest tap would
                // reach monoLimit, then apply Lag and Diffusion in ms.
                let note = family::halved_note(family::note_tenths(note_index, tempo), math::lround((lag + diffusion.abs()) * 10.0), delays::MONO_LIMIT);
                let left = delays::mono_line_seconds(note, lag + diffusion);
                let right = delays::mono_line_seconds(note, lag - diffusion);
                let feedback = delays::mono_line_seconds(note, lag);
                self.set_tap(0, 0, left, now);
                self.set_tap(0, 1, right, now);
                self.set_tap(0, 2, feedback, now);
                self.quiet = left.max(right) + 0.1;
            }
        }
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, kind: u8) {
        let count = match kind {
            CROSS => cross::COUNT,
            STEREO => stereo::COUNT,
            LCR => lcr::COUNT,
            _ => mono::COUNT,
        };
        let tempo = if tempo.is_finite() && tempo > 0.0 { tempo } else { 120.0 };
        let mut changed = kind == MONO && tempo != self.last_tempo;
        for i in 0..count {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if changed {
            self.set(params, tempo, kind);
        }
    }
}

impl Core {
    #[inline]
    fn read(line: &Line, tap: &Tap, memory: &[f32]) -> f64 {
        if line.len < 3 || line.off + line.len > memory.len() {
            return 0.0;
        }
        let d = tap.current.clamp(1.0, (line.len - 2) as f64);
        let whole = math::floor(d) as usize;
        let frac = d - whole as f64;
        let len = line.len;
        let at = (line.w + len - whole) % len;
        let older = if at == 0 { len - 1 } else { at - 1 };
        let a = memory[line.off + at] as f64;
        let b = memory[line.off + older] as f64;
        a + frac * (b - a)
    }

    #[inline]
    fn write(line: &mut Line, memory: &mut [f32], value: f64) {
        if line.len == 0 || line.off + line.len > memory.len() || line.w >= line.len {
            return;
        }
        // delay.rs's denormal bound; non-finite state is reset rather than
        // allowed to contaminate every later sample.
        let value = if value.is_finite() && value.abs() >= 1e-12 { value } else { 0.0 };
        memory[line.off + line.w] = value as f32;
        line.w += 1;
        if line.w == line.len {
            line.w = 0;
        }
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK], kind: u8) {
        let input_mode = if kind == CROSS { math::lround(value(params, cross::INPUT)).clamp(0, 4) } else { 0 };
        for i in 0..BLOCK {
            for tap in &mut self.taps {
                tap.advance();
            }
            let dry = self.dry.next();
            let wet = self.wet.next();
            let fb = self.fb.next();
            let center = self.center.next();
            let l = left[i] as f64;
            let r = right[i] as f64;
            let line0 = self.lines[0];
            let line1 = self.lines[1];
            let tap00 = self.taps[0];
            let tap01 = self.taps[1];
            let tap02 = self.taps[2];
            let tap03 = self.taps[3];
            let tap10 = self.taps[TAPS_PER_LINE];
            let tap11 = self.taps[TAPS_PER_LINE + 1];
            let (mix_l, mix_r) = match kind {
                CROSS => {
                    let a = Self::read(&line0, &tap00, memory);
                    let b = Self::read(&line1, &tap10, memory);
                    // Task text's Input labels: L/R select a feed, L+R sums both,
                    // L&R feeds the lines independently, Stereo runs them in parallel.
                    let (input_a, input_b) = match input_mode {
                        0 => (l, 0.0),
                        1 => (0.0, r),
                        2 => (l + r, l + r),
                        _ => (l, r),
                    };
                    let parallel = input_mode == 4;
                    let (feed_a, feed_b) =
                        if parallel { (self.damping[0].run(a), self.damping[1].run(b)) } else { (self.damping[1].run(b), self.damping[0].run(a)) };
                    Self::write(&mut self.lines[0], memory, input_a + fb * feed_a);
                    Self::write(&mut self.lines[1], memory, input_b + fb * feed_b);
                    if parallel {
                        (dry * l + wet * a, dry * r + wet * b)
                    } else {
                        (dry * l + wet * b, dry * r + wet * a)
                    }
                }
                STEREO => {
                    let out_l = Self::read(&line0, &tap00, memory);
                    let out_r = Self::read(&line1, &tap10, memory);
                    let loop_l = Self::read(&line0, &tap01, memory);
                    let loop_r = Self::read(&line1, &tap11, memory);
                    let feed_l = self.damping[0].run(loop_l);
                    let feed_r = self.damping[1].run(loop_r);
                    Self::write(&mut self.lines[0], memory, l + fb * feed_l);
                    Self::write(&mut self.lines[1], memory, r + fb * feed_r);
                    (dry * l + wet * out_l, dry * r + wet * out_r)
                }
                LCR => {
                    let out_l = Self::read(&line0, &tap00, memory);
                    let out_r = Self::read(&line0, &tap01, memory);
                    let out_c = Self::read(&line0, &tap02, memory);
                    let looped = Self::read(&line0, &tap03, memory);
                    let feed = self.damping[0].run(looped);
                    Self::write(&mut self.lines[0], memory, 0.5 * (l + r) + fb * feed);
                    let c = center * out_c;
                    (dry * l + wet * (out_l + c), dry * r + wet * (out_r + c))
                }
                _ => {
                    let out_l = Self::read(&line0, &tap00, memory);
                    let out_r = Self::read(&line0, &tap01, memory);
                    let looped = Self::read(&line0, &tap02, memory);
                    let feed = self.damping[0].run(looped);
                    Self::write(&mut self.lines[0], memory, 0.5 * (l + r) + fb * feed);
                    (dry * l + wet * out_l, dry * r + wet * out_r)
                }
            };
            self.lo.step();
            self.hi.step();
            left[i] = self.hi.run(0, self.lo.run(0, mix_l)) as f32;
            right[i] = self.hi.run(1, self.lo.run(1, mix_r)) as f32;
        }
    }
}

/// Shared implementation; the const kind selects the Delay Type's signal path.
pub struct OscairnDelay<const KIND: u8> {
    core: Core,
}

pub type OscairnCrossDelay = OscairnDelay<CROSS>;
pub type OscairnStereoDelay = OscairnDelay<STEREO>;
pub type OscairnLcrDelay = OscairnDelay<LCR>;
pub type OscairnMonoDelay = OscairnDelay<MONO>;

impl<const KIND: u8> Kernel for OscairnDelay<KIND> {
    const PARAMS: usize = match KIND {
        CROSS => cross::COUNT,
        STEREO => stereo::COUNT,
        LCR => lcr::COUNT,
        _ => mono::COUNT,
    };

    fn memory(rate: f64) -> usize {
        let rate = if rate.is_finite() && rate > 0.0 { rate } else { family::DESIGN_RATE };
        make_lines(KIND, rate).1
    }

    fn new(rate: f64) -> Self {
        OscairnDelay { core: Core::new(rate, KIND) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.update(params, 120.0, KIND);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.core.update(params, tempo, KIND);
        self.core.process(params, memory, left, right, KIND);
    }

    fn quiet_seconds(&self) -> f64 {
        self.core.quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 16384;
    const MEMORY: usize = 600_000;

    fn params(kind: u8) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        match kind {
            CROSS => {
                p[cross::TIME_LR] = 250.0;
                p[cross::TIME_RL] = 250.0;
                p[cross::FEEDBACK] = 16.0;
                p[cross::DAMPING] = 0.5;
                p[cross::EQ_LOW_FREQ] = 250.0;
                p[cross::EQ_HIGH_FREQ] = 4000.0;
            }
            STEREO => {
                p[stereo::TIME_L] = 400.0;
                p[stereo::TIME_R] = 400.0;
                p[stereo::FB_TIME_1] = 400.0;
                p[stereo::FB_TIME_2] = 400.0;
                p[stereo::FEEDBACK] = 18.0;
                p[stereo::DAMPING] = 0.3;
                p[stereo::MIX] = -22.0;
                p[stereo::EQ_LOW_FREQ] = 250.0;
                p[stereo::EQ_HIGH_FREQ] = 4000.0;
            }
            LCR => {
                p[lcr::TIME_L] = 333.3;
                p[lcr::TIME_R] = 166.7;
                p[lcr::TIME_C] = 500.0;
                p[lcr::FB_TIME] = 500.0;
                p[lcr::FEEDBACK] = 10.0;
                p[lcr::LEVEL_C] = 100.0;
                p[lcr::DAMPING] = 1.0;
                p[lcr::MIX] = -32.0;
                p[lcr::EQ_LOW_FREQ] = 250.0;
                p[lcr::EQ_HIGH_FREQ] = 4000.0;
            }
            _ => {
                p[mono::DELAY_TIME] = 11.0;
                p[mono::FEEDBACK] = 16.0;
                p[mono::DAMPING] = 1.0;
                p[mono::DIFFUSION] = 8.0;
                p[mono::EQ_LOW_FREQ] = 250.0;
                p[mono::EQ_HIGH_FREQ] = 4000.0;
            }
        }
        p
    }

    fn render<K: Kernel>(p: &[f32; MAX_PARAMS], rate: f64, blocks: usize, impulse: bool) -> ([f32; FRAMES], [f32; FRAMES]) {
        assert!(blocks * BLOCK <= FRAMES);
        let n = K::memory(rate);
        assert!(n <= MEMORY, "memory {n} exceeds test arena");
        let mut kernel = K::new(rate);
        let mut memory = alloc::vec![0.0f32; n];
        kernel.initialize(p, &mut memory[..n]);
        let (mut out_l, mut out_r) = ([0.0; FRAMES], [0.0; FRAMES]);
        for block in 0..blocks {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            if impulse && block == 0 {
                l[0] = 1.0;
            }
            kernel.process(p, 120.0, &mut memory[..n], &mut l, &mut r);
            out_l[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&l);
            out_r[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&r);
        }
        (out_l, out_r)
    }

    fn check_echo(x: &[f32], seconds: f64, rate: f64) {
        let at = (seconds * rate).round() as usize;
        let from = at.saturating_sub(4);
        let to = (at + 5).min(x.len());
        let peak = x[from..to].iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(peak > 1.0e-5, "missing echo at {at}, peak {peak}");
        let before = at.saturating_sub(8);
        assert!(x[..before].iter().all(|&v| v.abs() < 1.0e-6), "signal before first echo at {at}");
    }

    fn basics<K: Kernel>(kind: u8) {
        let mut p = params(kind);
        match kind {
            CROSS => {
                p[cross::TIME_LR] = 10.0;
                p[cross::TIME_RL] = 10.0;
            }
            STEREO => {
                for i in stereo::TIME_L..=stereo::FB_TIME_2 {
                    p[i] = 10.0;
                }
            }
            LCR => {
                for i in lcr::TIME_L..=lcr::FB_TIME {
                    p[i] = 10.0;
                }
            }
            _ => {
                p[mono::DELAY_TIME] = 0.0;
                p[mono::DIFFUSION] = 0.0;
                p[mono::LAG] = 0.0;
            }
        }
        for rate in [44100.0, 48000.0, 96000.0] {
            let (l, r) = render::<K>(&p, rate, 256, true);
            assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()), "non-finite output at {rate}");
            let (sl, sr) = render::<K>(&p, rate, 256, false);
            assert!(sl.iter().chain(sr.iter()).all(|&x| x == 0.0), "silent input produced sound at {rate}");
        }
    }

    #[test]
    fn all_kernels_are_finite_and_silent_input_stays_silent() {
        basics::<OscairnCrossDelay>(CROSS);
        basics::<OscairnStereoDelay>(STEREO);
        basics::<OscairnLcrDelay>(LCR);
        basics::<OscairnMonoDelay>(MONO);
    }

    #[test]
    fn impulses_produce_the_expected_echoes_at_all_rates() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut p = params(CROSS);
            p[cross::TIME_LR] = 20.0;
            p[cross::TIME_RL] = 30.0;
            p[cross::FEEDBACK] = 0.0;
            p[cross::MIX] = 63.0;
            let (l, r) = render::<OscairnCrossDelay>(&p, rate, 512, true);
            check_echo(&r, family::ms_line_seconds(20.0), rate);
            assert!(l.iter().chain(&r).all(|x| x.is_finite()));

            let mut p = params(STEREO);
            p[stereo::TIME_L] = 20.0;
            p[stereo::TIME_R] = 30.0;
            p[stereo::FB_TIME_1] = 40.0;
            p[stereo::FB_TIME_2] = 50.0;
            p[stereo::FEEDBACK] = 0.0;
            p[stereo::MIX] = 63.0;
            let (l, r) = render::<OscairnStereoDelay>(&p, rate, 512, true);
            check_echo(&l, family::ms_line_seconds(20.0), rate);
            assert!(r.iter().all(|&x| x == 0.0));

            let mut p = params(LCR);
            p[lcr::TIME_L] = 20.0;
            p[lcr::TIME_R] = 30.0;
            p[lcr::TIME_C] = 60.0;
            p[lcr::FB_TIME] = 70.0;
            p[lcr::FEEDBACK] = 0.0;
            p[lcr::MIX] = 63.0;
            let (l, r) = render::<OscairnLcrDelay>(&p, rate, 512, true);
            check_echo(&l, family::ms_line_seconds(20.0), rate);
            check_echo(&r, family::ms_line_seconds(30.0), rate);

            let mut p = params(MONO);
            p[mono::DELAY_TIME] = 2.0;
            p[mono::FEEDBACK] = 0.0;
            p[mono::DIFFUSION] = 8.0;
            p[mono::LAG] = 0.0;
            p[mono::MIX] = 63.0;
            let note = family::halved_note(family::note_tenths(2, 120.0), 80, delays::MONO_LIMIT);
            let (l, r) = render::<OscairnMonoDelay>(&p, rate, 512, true);
            check_echo(&l, delays::mono_line_seconds(note, 8.0), rate);
            check_echo(&r, delays::mono_line_seconds(note, -8.0), rate);
        }
    }

    #[test]
    fn parameter_extremes_stay_finite_and_do_not_panic() {
        fn check<K: Kernel>(kind: u8) {
            for rate in [44100.0, 96000.0] {
                for &v in &[f32::MIN, f32::MAX, f32::NAN, f32::INFINITY] {
                    let mut p = params(kind);
                    for i in 0..K::PARAMS {
                        p[i] = v;
                    }
                    let (l, r) = render::<K>(&p, rate, 16, true);
                    assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()), "kind {kind}, rate {rate}, value {v}");
                }
            }
        }
        check::<OscairnCrossDelay>(CROSS);
        check::<OscairnStereoDelay>(STEREO);
        check::<OscairnLcrDelay>(LCR);
        check::<OscairnMonoDelay>(MONO);
    }

    fn energy(x: &[f32]) -> f64 {
        x.iter().fold(0.0, |sum, &v| sum + v as f64 * v as f64)
    }

    fn band_energy(x: &[f32], hz: f64, rate: f64) -> f64 {
        let c = 2.0 * math::cos(2.0 * PI * hz / rate);
        let (mut s1, mut s2) = (0.0, 0.0);
        for &v in x {
            let s0 = v as f64 + c * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        s1 * s1 + s2 * s2 - c * s1 * s2
    }

    fn feedback_decays<K: Kernel>(kind: u8) {
        let mut p = params(kind);
        match kind {
            CROSS => {
                p[cross::TIME_LR] = 10.0;
                p[cross::TIME_RL] = 10.0;
                p[cross::FEEDBACK] = 32.0;
                p[cross::MIX] = 63.0;
                p[cross::DAMPING] = 0.5;
            }
            STEREO => {
                for i in stereo::TIME_L..=stereo::FB_TIME_2 {
                    p[i] = 10.0;
                }
                p[stereo::FEEDBACK] = 32.0;
                p[stereo::MIX] = 63.0;
                p[stereo::DAMPING] = 0.5;
            }
            LCR => {
                for i in lcr::TIME_L..=lcr::FB_TIME {
                    p[i] = 10.0;
                }
                p[lcr::FEEDBACK] = 32.0;
                p[lcr::MIX] = 63.0;
                p[lcr::DAMPING] = 0.5;
            }
            _ => {
                p[mono::DELAY_TIME] = 0.0;
                p[mono::FEEDBACK] = 32.0;
                p[mono::MIX] = 63.0;
                p[mono::DAMPING] = 0.5;
            }
        }
        let (l, r) = render::<K>(&p, 48000.0, FRAMES / BLOCK, true);
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
        let early = energy(&l[..2048]) + energy(&r[..2048]);
        let late = energy(&l[FRAMES - 4096..]) + energy(&r[FRAMES - 4096..]);
        assert!(early > 0.0 && late > 0.0 && late < early * 0.1, "feedback did not decay: early={early}, late={late}");
    }

    #[test]
    fn feedback_decays_without_blowing_up_for_every_type() {
        feedback_decays::<OscairnCrossDelay>(CROSS);
        feedback_decays::<OscairnStereoDelay>(STEREO);
        feedback_decays::<OscairnLcrDelay>(LCR);
        feedback_decays::<OscairnMonoDelay>(MONO);
    }

    #[test]
    fn high_damping_attenuates_highs_in_feedback_repeats() {
        let rate = 48000.0;
        let render_with = |damping: f32| {
            let mut p = params(CROSS);
            p[cross::TIME_LR] = 20.0;
            p[cross::TIME_RL] = 20.0;
            p[cross::FEEDBACK] = 63.0;
            p[cross::DAMPING] = damping;
            p[cross::MIX] = 63.0;
            render::<OscairnCrossDelay>(&p, rate, 512, true)
        };
        let (damped_l, damped_r) = render_with(0.1);
        let (bright_l, bright_r) = render_with(1.0);
        assert!(damped_l.iter().chain(bright_l.iter()).all(|x| x.is_finite()));
        let seconds = family::ms_line_seconds(20.0);
        let first = (seconds * rate).round() as usize;
        let second = (3.0 * seconds * rate).round() as usize;
        let window = 32;
        let damped_first = band_energy(&damped_r[first..first + window], 16000.0, rate);
        let damped_second = band_energy(&damped_r[second..second + window], 16000.0, rate);
        let bright_first = band_energy(&bright_r[first..first + window], 16000.0, rate);
        let bright_second = band_energy(&bright_r[second..second + window], 16000.0, rate);
        assert!(damped_first > 0.0 && bright_first > 0.0);
        let damped_ratio = damped_second / damped_first;
        let bright_ratio = bright_second / bright_first;
        assert!(damped_ratio < bright_ratio * 0.8, "damped={damped_ratio}, bright={bright_ratio}");
    }

    fn render_shelf_step(high: bool, switch: bool) -> ([f32; FRAMES], [f32; FRAMES]) {
        let rate = 48000.0;
        let mut p = params(CROSS);
        p[cross::FEEDBACK] = 0.0;
        p[cross::MIX] = -63.0;
        p[cross::EQ_LOW_FREQ] = 500.0;
        p[cross::EQ_HIGH_FREQ] = 500.0;
        p[cross::EQ_LOW_FREQ + 1] = -12.0;
        p[cross::EQ_HIGH_FREQ + 1] = -12.0;
        let gain_slot = if high { cross::EQ_HIGH_FREQ + 1 } else { cross::EQ_LOW_FREQ + 1 };
        let n = OscairnCrossDelay::memory(rate);
        let mut kernel = OscairnCrossDelay::new(rate);
        let mut memory = alloc::vec![0.0f32; n];
        kernel.initialize(&p, &mut memory);
        let warmup = 128;
        let total = warmup + 32;
        let (mut out_l, mut out_r) = ([0.0f32; FRAMES], [0.0f32; FRAMES]);
        for block in 0..total {
            if switch && block == warmup {
                p[gain_slot] = 12.0;
            }
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            for i in 0..BLOCK {
                let frame = block * BLOCK + i;
                // DC exercises the low shelf; Nyquist exercises the high shelf.
                let s = if high && frame % 2 == 1 { -1.0 } else { 1.0 };
                l[i] = s;
                r[i] = s;
            }
            kernel.process(&p, 120.0, &mut memory, &mut l, &mut r);
            out_l[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&l);
            out_r[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&r);
        }
        (out_l, out_r)
    }

    #[test]
    fn shelf_gain_jumps_ramp_smoothly_without_step_discontinuities() {
        for high in [false, true] {
            let (l, r) = render_shelf_step(high, true);
            let (control_l, control_r) = render_shelf_step(high, false);
            let split = 128 * BLOCK;
            let frames = 160 * BLOCK;
            assert!(l[..frames].iter().chain(&r[..frames]).all(|x| x.is_finite()));
            let before = (l[split - 1] - control_l[split - 1]).abs().max((r[split - 1] - control_r[split - 1]).abs());
            let at_switch = (l[split] - control_l[split]).abs().max((r[split] - control_r[split]).abs());
            assert!(before < 1.0e-6, "high={high}: control diverged before switch");
            assert!(at_switch < 0.1, "high={high}: shelf step was not ramped: {at_switch}");
            let settled = (l[frames - 1] - control_l[frames - 1]).abs().max((r[frames - 1] - control_r[frames - 1]).abs());
            assert!(settled > 1.0, "high={high}: shelf gain did not settle: {settled}");
        }
    }
}
