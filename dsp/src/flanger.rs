// SPDX-License-Identifier: AGPL-3.0-or-later
//! Flangers: a short swept delay with feedback, mixed with the dry signal.
//!
//! [`VcmFlanger`], [`ClassicFlanger`] and [`TempoFlanger`] follow laws fitted to renders of the reference at 44.1 kHz
//! (see `data/measurements/phaser-flanger/README.md`); [`OscairnFlanger`] is the neutral design on the Classic
//! model's parameters. Delays are in 44.1 kHz samples until they are read.
use crate::cross::{feedback_gain, tempo_balance, Balance, NOTE_BEATS};
use crate::eq::{Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{depth_word, input, read_linear, safe_rate, stepped, tenths_to_samples, value, EqLayout, RampedEq, FADE_SECONDS, WORD};
use crate::sections::moved;
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// How far a one-pole smoother with constant `seconds` moves in one block.
pub(crate) fn glide(seconds: f64, rate: f64) -> f64 {
    1.0 - math::exp(-(BLOCK as f64) / (seconds * rate))
}

/// An LFO's speed as a note value at the tempo.
pub(crate) fn note_hz(note: f32, tempo: f64) -> f64 {
    // The note list goes on in whole quarter notes after "4th x 4".
    let note = stepped(note, 5, 29, 11) as usize;
    let beats = if note < 17 { NOTE_BEATS[note] } else { (note - 13) as f64 };
    tempo.clamp(20.0, 999.0) / 60.0 / beats
}

/// 0 at phase 0, 1 half a cycle later.
pub(crate) fn triangle(phase: f64) -> f64 {
    let t = phase - math::floor(phase);
    1.0 - (2.0 * t - 1.0).abs()
}

fn matched_pole(hz: f64, rate: f64) -> f64 {
    math::exp(-2.0 * PI * hz / rate)
}

/// Linear interpolation in a table of rising x.
fn lookup(table: &[(f64, f64)], x: f64) -> f64 {
    let k = table[1..table.len() - 1].iter().take_while(|p| p.0 <= x).count();
    let ((x0, y0), (x1, y1)) = (table[k], table[k + 1]);
    y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)
}

/// `gain * (1 - zero/z) / (1 - pole/z)`.
#[derive(Clone, Copy, Default)]
struct OnePole {
    gain: f64,
    zero: f64,
    pole: f64,
    x: f64,
    y: f64,
}
impl OnePole {
    fn at(zero_hz: f64, pole_hz: f64, rate: f64) -> Self {
        OnePole { gain: 1.0, zero: matched_pole(zero_hz, rate), pole: matched_pole(pole_hz, rate), x: 0.0, y: 0.0 }
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.y = self.gain * (x - self.zero * self.x) + self.pole * self.y;
        self.x = x;
        self.y
    }
}

/// A read delay that moves in a straight line through each block.
#[derive(Clone, Copy, Default)]
pub(crate) struct Glider {
    v: f64,
    step: f64,
}
impl Glider {
    pub(crate) fn aim(&mut self, target: f64, now: bool) {
        if now {
            self.v = target;
        }
        self.step = (target - self.v) / BLOCK as f64;
    }
    #[inline]
    pub(crate) fn next(&mut self) -> f64 {
        self.v += self.step;
        self.v
    }
}

pub(crate) fn fade_len(rate: f64) -> i32 {
    (math::lround(FADE_SECONDS * rate) as i32).max(1)
}

pub(crate) fn line_len(longest: f64, rate: f64) -> usize {
    math::ceil(longest * safe_rate(rate) / DESIGN_RATE) as usize + 4
}

// ---- VCM Flanger ----

pub mod vcm_params {
    pub const SPEED: usize = 0;
    pub const MANUAL: usize = 1;
    pub const DEPTH: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const TYPE: usize = 4;
    pub const SPREAD: usize = 5;
    pub const MIX: usize = 6;
    pub const COUNT: usize = 7;
}

/// The delay at position 0: 0.5 ms; it is 40 times that at 127.
const VCM_SHORTEST: f64 = 22.047;
const VCM_PER_STEP: f64 = 0.029048;
/// Spread moves the channels' positions apart by up to this many steps each, by Type.
const VCM_SPREAD: [f64; 3] = [2.97, 0.0, 1.485];
/// Type 2's channels run a third of an octave of delay apart.
const VCM_TYPE2: [f64; 2] = [0.8910, 1.1222];

/// What each side's line takes from (its own, the other) side's delay: Type 1 keeps the sides apart, the others cross
/// them, and Spread (0..1) tilts the crossing.
fn vcm_loops(style: i64, spread: f64) -> [(f64, f64); 2] {
    match style {
        1 => [(1.0, 0.0); 2],
        2 => [-0.633, 0.633].map(|t| (0.0975 + t * spread, 0.9025 + t * spread)),
        _ => [0.6, -0.6].map(|t| (t * spread, 1.0 - t * spread)),
    }
}

const VCM_LONGEST: f64 = VCM_SHORTEST * 40.0 * 1.0911 * VCM_TYPE2[1];
/// Wet level against the delay's position.
const VCM_LEVEL: [(f64, f64); 7] = [(0.0, 0.89), (16.0, 0.887), (32.0, 0.890), (48.0, 0.922), (64.0, 0.967), (80.0, 0.9865), (127.0, 0.979)];
/// The loop loses its lows below this corner.
const VCM_LOOP_LOW_CUT_HZ: f64 = 188.0;

#[derive(Clone, Copy, Default)]
struct VcmChannel {
    delay: Glider,
    level: Glider,
    tone: Biquad,
    lows: [OnePole; 2],
    loop_cut: OnePole,
}

pub struct VcmFlanger {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; vcm_params::COUNT],
    style: i64,
    wanted: i64,
    gate: Ramp,
    cycles: f64,
    lfo: f64,
    glide: f64,
    sweep: Ramp,
    floor: Ramp,
    spread: Ramp,
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
    ch: [VcmChannel; 2],
}

impl VcmFlanger {
    fn wire(&mut self) {
        self.style = self.wanted;
        // The delay's low end is not a plain cut: it falls short of zero at DC, and Type 3 turns its phase as well.
        let lows = if self.style == 3 { [(-18.3, 113.5), (-122.9, 62.9)] } else { [(-27.8, 106.1), (147.8, 106.1)] };
        let [b0, b1, b2, a1, a2] = moved([0.223825, 0.44765, 0.223825, -0.154, 0.0493], self.rate);
        for ch in &mut self.ch {
            ch.tone = Biquad { b0, b1, b2, a1, a2, ..ch.tone };
            for (cut, (zero, pole)) in ch.lows.iter_mut().zip(lows) {
                *cut = OnePole { x: cut.x, y: cut.y, ..OnePole::at(zero, pole, self.rate) };
            }
            let t = math::tan(PI * VCM_LOOP_LOW_CUT_HZ / self.rate);
            ch.loop_cut = OnePole { gain: 1.0 / (1.0 + t), zero: 1.0, pole: (1.0 - t) / (1.0 + t), ..ch.loop_cut };
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        use vcm_params::*;
        let changed = now || (0..COUNT).any(|i| p[i].to_bits() != self.last[i].to_bits());
        let n = fade_len(self.rate);
        if changed {
            self.last.copy_from_slice(&p[..COUNT]);
            let sweep = 0.8 * value(p[DEPTH], 0.0, 127.0, 74.0);
            self.sweep.to(sweep, n, now);
            self.floor.to(value(p[MANUAL], 0.0, 127.0, 65.0) * (127.0 - sweep) / 127.0, n, now);
            self.spread.to(value(p[SPREAD], 0.0, 127.0, 90.0) / 127.0, n, now);
            let fb = value(p[FEEDBACK], 0.0, 127.0, 50.0);
            self.feedback.to((0.01531 - 5.741e-5 * fb) * fb, n, now);
            let turn = PI / 2.0 * value(p[MIX], 0.0, 127.0, 0.0) / 127.0;
            self.dry.to(math::cos(turn), n, now);
            self.wet.to(math::sin(turn), n, now);
            let wanted = stepped(p[TYPE], 1, 3, 2);
            if wanted != self.wanted {
                self.gate.to(if wanted == self.style { 1.0 } else { 0.0 }, n, now);
            }
            self.wanted = wanted;
        }
        // A new Type rewires the loop: the wet path and the feedback fade out, then back in.
        if now || (self.wanted != self.style && self.gate.v.abs() < 1e-9) {
            self.wire();
            self.gate.to(1.0, n, now);
        }
    }

    fn aim(&mut self, now: bool) {
        for r in [&mut self.sweep, &mut self.floor, &mut self.spread] {
            r.advance(BLOCK as i32);
        }
        let wave = triangle(self.cycles);
        self.lfo = if now { wave } else { self.lfo + self.glide * (wave - self.lfo) };
        for (i, ch) in self.ch.iter_mut().enumerate() {
            let side = if i == 0 { -1.0 } else { 1.0 };
            let position = self.floor.v + self.sweep.v * self.lfo + side * VCM_SPREAD[self.style as usize - 1] * self.spread.v;
            let scale = if self.style == 2 { VCM_TYPE2[i] } else { 1.0 };
            ch.delay.aim(VCM_SHORTEST * scale * math::exp(VCM_PER_STEP * position) * self.rate / DESIGN_RATE, now);
            ch.level.aim(lookup(&VCM_LEVEL, position), now);
        }
    }
}

impl Kernel for VcmFlanger {
    const PARAMS: usize = vcm_params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * line_len(VCM_LONGEST, rate)
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Self {
            rate,
            len: line_len(VCM_LONGEST, rate),
            write: 0,
            last: [f32::NAN; vcm_params::COUNT],
            style: 0,
            wanted: 0,
            gate: Ramp::default(),
            cycles: 0.0,
            lfo: 0.0,
            glide: glide(0.093, rate),
            sweep: Ramp::default(),
            floor: Ramp::default(),
            spread: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            ch: [VcmChannel::default(); 2],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
        self.aim(true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.cycles += value(self.last[vcm_params::SPEED], 0.0, 10.0, 0.4) * BLOCK as f64 / self.rate;
        self.cycles -= math::floor(self.cycles);
        self.aim(false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        // Type 3 takes its wet signal upside down.
        let sign = if self.style == 3 { -0.984 } else { 1.0 };
        let loops = vcm_loops(self.style, self.spread.v);
        for i in 0..BLOCK {
            let x = [input(left[i]), input(right[i])];
            let mut wet = [0.0; 2];
            for (c, line) in [&*line_l, &*line_r].into_iter().enumerate() {
                let ch = &mut self.ch[c];
                let read = read_linear(line, self.write, ch.delay.next());
                let y = sign * ch.level.next() * ch.tone.run(0, read as f32) as f64;
                let y = ch.lows[0].run(y);
                wet[c] = ch.lows[1].run(y);
            }
            let gate = self.gate.next();
            let fb = self.feedback.next() * gate;
            // shortcut: the reference's loop was measured up to position 64; past it the cap keeps the loop from ringing on
            // for ever, measure full Feedback at a high Manual if a patch is ever found to need it.
            let back = self.ch.each_mut().map(|ch| 0.985f64.min(fb * ch.level.v) / ch.level.v);
            let back = [back[0] * self.ch[0].loop_cut.run(wet[0]), back[1] * self.ch[1].loop_cut.run(wet[1])];
            line_l[self.write] = (x[0] + loops[0].0 * back[0] + loops[0].1 * back[1]) as f32;
            line_r[self.write] = (x[1] + loops[1].0 * back[1] + loops[1].1 * back[0]) as f32;
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            let (dry, gain) = (self.dry.next(), self.wet.next() * gate);
            left[i] = (dry * x[0] + gain * wet[0]) as f32;
            right[i] = (dry * x[1] + gain * wet[1]) as f32;
        }
    }
}

// ---- Classic, Tempo and the neutral flanger ----

pub mod classic_params {
    pub const SPEED: usize = 0;
    pub const DEPTH: usize = 1;
    pub const WAVE: usize = 2;
    pub const PHASE: usize = 3;
    pub const OFFSET: usize = 4;
    pub const FEEDBACK: usize = 5;
    pub const HIGH_DAMP: usize = 6;
    pub const ANALOG: usize = 7;
    pub const LOW_FREQ: usize = 8;
    pub const LOW_GAIN: usize = 9;
    pub const HIGH_FREQ: usize = 10;
    pub const HIGH_GAIN: usize = 11;
    pub const MID_FREQ: usize = 12;
    pub const MID_GAIN: usize = 13;
    pub const MID_WIDTH: usize = 14;
    pub const MIX: usize = 15;
    pub const COUNT: usize = 16;
}

pub mod tempo_params {
    pub const SPEED: usize = 0;
    pub const DEPTH: usize = 1;
    pub const PHASE: usize = 2;
    pub const OFFSET: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const LOW_FREQ: usize = 5;
    pub const LOW_GAIN: usize = 6;
    pub const HIGH_FREQ: usize = 7;
    pub const HIGH_GAIN: usize = 8;
    pub const MID_FREQ: usize = 9;
    pub const MID_GAIN: usize = 10;
    pub const MID_WIDTH: usize = 11;
    pub const MIX: usize = 12;
    pub const COUNT: usize = 13;
}

const CLASSIC_EQ: EqLayout = EqLayout {
    low_freq: classic_params::LOW_FREQ,
    low_gain: classic_params::LOW_GAIN,
    high_freq: classic_params::HIGH_FREQ,
    high_gain: classic_params::HIGH_GAIN,
    mid_freq: classic_params::MID_FREQ,
    mid_gain: classic_params::MID_GAIN,
    mid_width: classic_params::MID_WIDTH,
    count: classic_params::COUNT,
    mid: true,
};
const TEMPO_EQ: EqLayout = EqLayout {
    low_freq: tempo_params::LOW_FREQ,
    low_gain: tempo_params::LOW_GAIN,
    high_freq: tempo_params::HIGH_FREQ,
    high_gain: tempo_params::HIGH_GAIN,
    mid_freq: tempo_params::MID_FREQ,
    mid_gain: tempo_params::MID_GAIN,
    mid_width: tempo_params::MID_WIDTH,
    count: tempo_params::COUNT,
    mid: true,
};

/// Classic's delay scale in samples against the step it is set or swept to: straight up to 16 samples, exponential to
/// 396, and straight again from there, however far the LFO goes.
const CLASSIC_BENDS: (f64, f64) = (12.0, 77.0);
fn classic_samples(step: f64) -> f64 {
    if step < CLASSIC_BENDS.0 {
        4.0 + step
    } else if step < CLASSIC_BENDS.1 {
        math::exp(2.17906 + 0.0493808 * step)
    } else {
        19.372 * step - 1095.7
    }
}
fn classic_step(samples: f64) -> f64 {
    if samples < classic_samples(CLASSIC_BENDS.0) {
        samples - 4.0
    } else if samples < classic_samples(CLASSIC_BENDS.1) {
        (math::ln(samples) - 2.17906) / 0.0493808
    } else {
        (samples + 1095.7) / 19.372
    }
}

/// The reference's LFO speed settings: (steps of 0.042057 Hz, setting), straight between the points.
const CLASSIC_SPEEDS: [(f64, f64); 8] = [(0.0, 0.0), (64.0, 64.0), (88.0, 76.0), (136.0, 88.0), (240.0, 101.0), (433.0, 113.0), (816.0, 125.0), (944.0, 127.0)];
/// The constant in seconds of the smoother that makes the sine out of a triangle. The reference moves by a whole number
/// of 32768ths per 44.1 kHz sample, and the sweep's depth depends on that number, so it cannot be interpolated.
fn classic_rounding(hz: f64) -> f64 {
    let setting = math::lround(lookup(&CLASSIC_SPEEDS, hz / 0.042057)) as f64;
    32768.0 / (DESIGN_RATE * math::floor(5.2776 + 0.18 * math::exp(0.05142 * setting)))
}
/// The loop filter's corner in Hz against High Damp.
const CLASSIC_DAMP_HZ: [(f64, f64); 6] = [(0.1, 3142.0), (0.3, 4109.0), (0.5, 5493.0), (0.7, 7768.0), (0.9, 12640.0), (1.0, 20268.0)];
/// ln of the all-pass corner in Hz against Analog Feel.
const CLASSIC_FEEL: [(f64, f64); 5] = [(0.0, 9.3079), (1.0, 8.4155), (3.0, 7.2130), (5.0, 6.1151), (10.0, 3.4853)];

/// Tempo's LFOs only come these many degrees apart: each step (the second number) holds below the first.
const TEMPO_PHASES: [(f64, f64); 16] = [
    (-166.5, -180.0),
    (-145.5, -150.0),
    (-130.5, -135.0),
    (-109.5, -120.0),
    (-73.5, -90.0),
    (-52.5, -60.0),
    (-37.5, -45.0),
    (-13.5, -30.0),
    (16.5, 0.0),
    (37.5, 30.0),
    (52.5, 45.0),
    (76.5, 60.0),
    (103.5, 90.0),
    (127.5, 120.0),
    (142.5, 135.0),
    (163.5, 150.0),
];

const CLASSIC: u8 = 0;
const TEMPO: u8 = 1;
const NEUTRAL: u8 = 2;

#[derive(Clone, Copy, Default)]
struct SweptChannel {
    delay: Glider,
    damp: f64,
    feel: f64,
    cut: OnePole,
    back: f64,
    lfo: f64,
}

pub struct SweptFlanger<const KIND: u8> {
    rate: f64,
    len: usize,
    write: usize,
    eq: RampedEq,
    last: [f32; classic_params::COUNT],
    /// The LFO's position in cycles, up to `CYCLES`, so that random steps do not repeat every cycle.
    cycles: f64,
    turn: Ramp,
    offset: Ramp,
    depth: Ramp,
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
    damp: Ramp,
    feel: Ramp,
    ch: [SweptChannel; 2],
}

pub type ClassicFlanger = SweptFlanger<CLASSIC>;
pub type TempoFlanger = SweptFlanger<TEMPO>;
/// Neutral flanger: an even sweep in pitch from the Delay Offset up, a full-range wet path in phase with the dry one
/// whatever the feedback's sign, and Analog Feel as soft saturation in the loop.
pub type OscairnFlanger = SweptFlanger<NEUTRAL>;

const CYCLES: f64 = 65536.0;

/// A repeatable value in 0..1 for each step of the random wave.
fn random_step(k: u32) -> f64 {
    let mut h = k.wrapping_add(1).wrapping_mul(0x9E37_79B9);
    h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    (h ^ (h >> 16)) as f64 / u32::MAX as f64
}

/// Straight lines between random points, eight a cycle, over the part of the range the reference's reach.
fn random_wave(phase: f64) -> f64 {
    let x = 8.0 * phase;
    let k = math::floor(x);
    let (a, b) = (random_step(k as u32), random_step(k as u32 + 1));
    0.14 + 0.7 * (a + (b - a) * (x - k))
}

impl<const KIND: u8> SweptFlanger<KIND> {
    const COUNT: usize = if KIND == TEMPO { tempo_params::COUNT } else { classic_params::COUNT };
    /// The longest delay in 44.1 kHz samples: the largest offset under the deepest sweep.
    const LONGEST: f64 = if KIND == TEMPO { 2205.0 + 512.0 } else { 19.372 * (139.0 + 127.0) - 1095.7 + 1.0 };

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        self.eq.update(p, now);
        if !now && (0..Self::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last[..Self::COUNT].copy_from_slice(&p[..Self::COUNT]);
        let n = fade_len(self.rate);
        if KIND == TEMPO {
            use tempo_params::*;
            let depth = stepped(p[DEPTH], 0, 127, 77) as i32;
            self.depth.to(depth_word(depth) as f64 * WORD * 2048.0, n, now);
            self.offset.to(tenths_to_samples(value(p[OFFSET], 0.0, 50.0, 4.7)) as f64 + 1.0, n, now);
            self.feedback.to(feedback_gain(value(p[FEEDBACK], -63.0, 63.0, 0.0)), n, now);
            let phase = value(p[PHASE], -180.0, 180.0, 0.0);
            let turn = TEMPO_PHASES.iter().find(|(below, _)| phase < *below).map_or(180.0, |(_, turn)| *turn);
            self.turn.to(turn / 360.0, n, now);
            let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 0.0));
            self.dry.to(dry, n, now);
            self.wet.to(wet, n, now);
            return;
        }
        use classic_params::*;
        self.depth.to(value(p[DEPTH], 0.0, 127.0, 34.0), n, now);
        let offset = classic_step(value(p[OFFSET], 0.09, 36.21, 0.65) * 44.1);
        // Classic only has whole steps, and holds each to an eighth of a sample; the printed ms are cut to two places.
        let snapped = || classic_step(math::lround(8.0 * classic_samples(math::lround(offset + 0.2) as f64)) as f64 / 8.0);
        self.offset.to(if KIND == CLASSIC { snapped() } else { offset }, n, now);
        self.turn.to(value(p[PHASE], -180.0, 180.0, 180.0) / 360.0, n, now);
        let feedback = value(p[FEEDBACK], -100.0, 100.0, 51.0) / 100.0;
        self.feedback.to(if KIND == CLASSIC { 0.979 * feedback } else { 0.95 * feedback }, n, now);
        let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 0.0));
        self.dry.to(dry, n, now);
        // Classic turns its wet signal over with the feedback's sign.
        self.wet.to(if KIND == NEUTRAL { wet } else { wet * if feedback < 0.0 { -0.7893 } else { 0.7893 } }, n, now);
        self.damp.to(matched_pole(lookup(&CLASSIC_DAMP_HZ, value(p[HIGH_DAMP], 0.1, 1.0, 0.9)), self.rate), n, now);
        let feel = value(p[ANALOG], 0.0, 10.0, 0.0);
        let feel = if KIND == NEUTRAL {
            feel / 10.0
        } else {
            let t = math::tan(PI * math::exp(lookup(&CLASSIC_FEEL, feel)) / self.rate);
            (t - 1.0) / (t + 1.0)
        };
        self.feel.to(feel, n, now);
    }

    fn hz(&self, tempo: f64) -> f64 {
        if KIND == TEMPO {
            note_hz(self.last[tempo_params::SPEED], tempo)
        } else {
            value(self.last[classic_params::SPEED], 0.0, 39.71, 1.09)
        }
    }

    fn aim(&mut self, hz: f64, now: bool) {
        for r in [&mut self.turn, &mut self.offset, &mut self.depth] {
            r.advance(BLOCK as i32);
        }
        let shape = if KIND == TEMPO { 0 } else { stepped(self.last[classic_params::WAVE], 0, 2, 0) };
        let rounded = glide(classic_rounding(hz), self.rate);
        for (i, ch) in self.ch.iter_mut().enumerate() {
            let phase = self.cycles + i as f64 * (1.0 + self.turn.v);
            let wave = match shape {
                0 => triangle(phase),
                1 if KIND == NEUTRAL => 0.5 - 0.5 * math::cos(2.0 * PI * phase),
                1 => triangle(phase),
                _ => random_wave(phase),
            };
            // Classic's sine is always the smoothed triangle; the other waves are followed exactly, and a change of wave
            // glides over at the same pace.
            let follows = !(KIND == CLASSIC && shape == 1) && (wave - ch.lfo).abs() < 0.1;
            let step = if now || follows { 1.0 } else { rounded };
            ch.lfo += step * (wave - ch.lfo);
            let samples = match KIND {
                TEMPO => self.offset.v + self.depth.v * ch.lfo,
                CLASSIC => classic_samples(self.offset.v + self.depth.v * ch.lfo),
                _ => classic_samples(self.offset.v) * math::exp(0.025 * self.depth.v * ch.lfo),
            };
            ch.delay.aim(samples.min(Self::LONGEST) * self.rate / DESIGN_RATE, now);
        }
    }
}

impl<const KIND: u8> Kernel for SweptFlanger<KIND> {
    const PARAMS: usize = Self::COUNT;

    fn memory(rate: f64) -> usize {
        2 * line_len(Self::LONGEST, rate)
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let cut = OnePole { gain: 1.0, zero: 1.0, pole: matched_pole(62.8, rate), x: 0.0, y: 0.0 };
        Self {
            rate,
            len: line_len(Self::LONGEST, rate),
            write: 0,
            eq: RampedEq::new(rate, if KIND == TEMPO { TEMPO_EQ } else { CLASSIC_EQ }),
            last: [f32::NAN; classic_params::COUNT],
            cycles: 0.0,
            turn: Ramp::default(),
            offset: Ramp::default(),
            depth: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            damp: Ramp::default(),
            feel: Ramp::default(),
            ch: [SweptChannel { cut, ..SweptChannel::default() }; 2],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
        self.aim(1.0, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let hz = self.hz(tempo);
        self.cycles += hz * BLOCK as f64 / self.rate;
        if self.cycles >= CYCLES {
            self.cycles -= CYCLES;
        }
        self.aim(hz, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            let (damp, feel) = (self.damp.next(), self.feel.next());
            let mut out = [input(left[i]), input(right[i])];
            for (c, line) in [&mut *line_l, &mut *line_r].into_iter().enumerate() {
                let ch = &mut self.ch[c];
                let mut y = read_linear(line, self.write, ch.delay.next());
                let mut back = y;
                if KIND != TEMPO {
                    ch.damp += (1.0 - damp) * (y - ch.damp);
                    y = ch.damp;
                    back = ch.back;
                }
                if KIND == CLASSIC {
                    // At no Analog Feel the all-pass is a plain one-sample delay.
                    let x = ch.cut.run(y);
                    y = feel * x + ch.feel;
                    ch.feel = x - feel * y;
                } else if KIND == NEUTRAL {
                    back = ch.cut.run(y);
                    back += feel * (math::tanh(back) - back);
                }
                ch.back = y;
                line[self.write] = (out[c] + fb * back) as f32;
                out[c] = dry * out[c] + wet * y;
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            (left[i], right[i]) = self.eq.run(out[0] as f32, out[1] as f32);
        }
    }

    fn quiet_seconds(&self) -> f64 {
        self.len as f64 / self.rate + 0.1
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn full(values: &[f32]) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[..values.len()].copy_from_slice(values);
        p
    }

    /// Runs `input(n)` through a kernel whose parameters are `params(n)` at the start of each block.
    pub(crate) fn run<K: Kernel>(rate: f64, n: usize, params: impl Fn(usize) -> [f32; MAX_PARAMS], input: impl Fn(usize) -> f32) -> Vec<[f32; 2]> {
        let mut memory = vec![0.0; K::memory(rate)];
        let mut kernel = K::new(rate);
        kernel.initialize(&params(0), &mut memory);
        let mut out = Vec::new();
        for at in (0..n).step_by(BLOCK) {
            let mut l: [f32; BLOCK] = core::array::from_fn(|i| input(at + i));
            let mut r = l;
            kernel.process(&params(at), 120.0, &mut memory, &mut l, &mut r);
            out.extend((0..BLOCK).map(|i| [l[i], r[i]]));
        }
        out
    }

    fn noise(n: usize) -> f32 {
        random_step(n as u32) as f32 - 0.5
    }

    /// Loud noise under every corner of the parameters, then silence: finite, bounded, and it dies away.
    pub(crate) fn survives<K: Kernel>(corners: &[(f32, f32)]) {
        for rate in [44100.0, 96000.0] {
            let (on, all) = (rate as usize / 4, 3 * rate as usize);
            for k in 0..12u32 {
                let p = full(&corners.iter().enumerate().map(|(i, c)| if random_step(97 * k + i as u32) < 0.5 { c.0 } else { c.1 }).collect::<Vec<_>>());
                let out = run::<K>(rate, all, |_| p, |n| if n < on { noise(n) } else { 0.0 });
                assert!(out.iter().flatten().all(|y| y.is_finite() && y.abs() < 40.0), "{rate} {p:?}");
                let peak = |s: &[[f32; 2]]| s.iter().flatten().fold(0.0f32, |a, y| a.max(y.abs()));
                assert!(peak(&out[all - on..]) < 0.7 * peak(&out[..2 * on]), "{rate} {p:?} rings on");
            }
        }
    }

    /// A 100 Hz sine stays smooth when every parameter in `changes` jumps in turn.
    pub(crate) fn smooth<K: Kernel>(from: &[f32], changes: &[(usize, f32)]) {
        let rate = 48000.0;
        let sine = |n: usize| 0.5 * math::sin(2.0 * PI * 100.0 * n as f64 / rate) as f32;
        for &(i, v) in changes {
            let params = |n: usize| {
                let mut p = full(from);
                if n >= 24000 {
                    p[i] = v;
                }
                p
            };
            let out = run::<K>(rate, 48000, params, sine);
            let bend = |s: &[[f32; 2]]| s.windows(3).fold(0.0f32, |a, w| (0..2).fold(a, |a, c| a.max((w[2][c] - 2.0 * w[1][c] + w[0][c]).abs())));
            let (before, after) = (bend(&out[12000..23990]), bend(&out[23990..]));
            assert!(after < 0.01 + 2.0 * before, "parameter {i} to {v} clicks: {after} against {before}");
        }
    }

    const EQ: [(f32, f32); 8] = [(32.0, 2000.0), (-12.0, 12.0), (500.0, 16000.0), (-12.0, 12.0), (100.0, 10000.0), (-12.0, 12.0), (0.1, 12.0), (-63.0, 63.0)];
    const FLAT: [f32; 8] = [250.0, 0.0, 5000.0, 0.0, 1600.0, 0.0, 0.7, 0.0];

    #[test]
    fn stable_at_every_corner() {
        survives::<VcmFlanger>(&[(0.04, 10.0), (0.0, 127.0), (0.0, 127.0), (127.0, 127.0), (1.0, 3.0), (0.0, 127.0), (0.0, 127.0)]);
        survives::<VcmFlanger>(&[(0.04, 10.0), (0.0, 127.0), (0.0, 127.0), (127.0, 127.0), (2.0, 2.0), (0.0, 127.0), (0.0, 127.0)]);
        let classic = [&[(0.0, 39.7), (0.0, 127.0), (0.0, 2.0), (-180.0, 180.0), (0.09, 36.21), (-100.0, 100.0), (0.1, 1.0), (0.0, 10.0)], &EQ[..]].concat();
        survives::<ClassicFlanger>(&classic);
        survives::<OscairnFlanger>(&classic);
        survives::<TempoFlanger>(&[&[(5.0, 29.0), (0.0, 127.0), (-180.0, 180.0), (0.0, 50.0), (-63.0, 63.0)], &EQ[..]].concat());
    }

    #[test]
    fn changes_do_not_click() {
        smooth::<VcmFlanger>(&[0.4, 64.0, 60.0, 60.0, 2.0, 90.0, 64.0], &[(3, 0.0), (4, 1.0), (4, 3.0), (5, 0.0), (6, 127.0)]);
        let classic = [&[1.0, 34.0, 0.0, 180.0, 0.65, 51.0, 0.9, 0.0], &FLAT[..]].concat();
        let changes = [(2, 1.0), (2, 2.0), (5, -51.0), (6, 0.1), (7, 10.0), (9, 12.0), (11, -12.0), (13, 12.0), (15, 63.0)];
        smooth::<ClassicFlanger>(&classic, &changes);
        smooth::<OscairnFlanger>(&classic, &changes);
        smooth::<TempoFlanger>(&[&[17.0, 60.0, 129.0, 4.7, 20.0], &FLAT[..]].concat(), &[(4, -20.0), (6, 12.0), (12, 63.0)]);
    }

    /// The smoother's step at the measured LFO speeds (in 0.042057 Hz), as `data/measurements/phaser-flanger` has them.
    #[test]
    fn the_classic_sine_is_smoothed_as_measured() {
        let measured = [
            (4, 5),
            (10, 5),
            (26, 5),
            (28, 6),
            (41, 6),
            (45, 7),
            (52, 7),
            (56, 8),
            (60, 9),
            (64, 10),
            (70, 10),
            (76, 11),
            (82, 12),
            (88, 14),
            (112, 17),
            (128, 20),
            (152, 23),
            (192, 29),
            (232, 36),
            (304, 45),
            (385, 56),
            (561, 79),
            (944, 128),
        ];
        for (n, k) in measured {
            assert_eq!(math::lround(32768.0 / (DESIGN_RATE * classic_rounding(n as f64 * 0.042057))), k, "speed {n}");
        }
    }

    /// The first echo of a click arrives when the measured law says, at any rate.
    #[test]
    fn echoes_come_at_the_measured_delays() {
        let echo = |out: Vec<[f32; 2]>, rate: f64| {
            let from = (rate / 4000.0) as usize;
            let k = (from..out.len()).max_by(|&a, &b| out[a][0].abs().total_cmp(&out[b][0].abs())).unwrap();
            k as f64 * DESIGN_RATE / rate
        };
        let click = |n: usize| (n == 0) as u8 as f32;
        for rate in [44100.0, 96000.0] {
            let vcm = |manual: f32| echo(run::<VcmFlanger>(rate, 8192, |_| full(&[0.04, manual, 0.0, 0.0, 1.0, 0.0, 127.0]), click), rate);
            assert!((vcm(64.0) - 142.0).abs() < 1.6 && (vcm(127.0) - 882.0).abs() < 1.6);
            let mut p = [&[0.0, 0.0, 0.0, 0.0, 3.87, 0.0, 1.0, 0.0], &FLAT[..]].concat();
            p[15] = 63.0;
            assert!((echo(run::<ClassicFlanger>(rate, 8192, |_| full(&p), click), rate) - 172.0).abs() < 1.1);
            let mut p = [&[17.0, 0.0, 0.0, 4.7, 0.0], &FLAT[..]].concat();
            p[12] = 63.0;
            assert!((echo(run::<TempoFlanger>(rate, 8192, |_| full(&p), click), rate) - 208.0).abs() < 1.1);
        }
    }
}
