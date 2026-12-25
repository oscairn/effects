// SPDX-License-Identifier: AGPL-3.0-or-later
//! Auto synth: the sound read back from a line whose length a fast, deep oscillator moves, so that it runs forwards at
//! many times its speed and backwards again and turns into chimes and robot voices; then an echo, and an oscillator on
//! the level of it all. The Yamaha Auto Synth model and the neutral `Oscairn` one are one kernel with a [`Voice`] each.
//!
//! The Yamaha model's laws were read off the reference's own responses (`data/measurements/ring-spiral/README.md`).
use crate::cross::{feedback_gain, ms_line_seconds};
use crate::eq::{highpass1, lowpass1, DESIGN_RATE};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value, FADE_SECONDS};
use crate::oscairn_delay::Tap;
use crate::sections::{moved, taken, Cascade};
use crate::tech_modulation::{SPEED, SPEED_AT};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The parameters, in order.
pub mod params {
    pub const SPEED: usize = 0;
    pub const WAVE: usize = 1;
    pub const DEPTH: usize = 2;
    pub const DEPTH_OFFSET: usize = 3;
    pub const LOW_CUT: usize = 4;
    pub const HIGH_CUT: usize = 5;
    pub const DELAY: usize = 6;
    pub const OFFSET: usize = 7;
    pub const DELAY_LEVEL: usize = 8;
    pub const DRY_LEVEL: usize = 9;
    pub const FEEDBACK: usize = 10;
    pub const FEEDBACK_OFFSET: usize = 11;
    pub const AM_SPEED: usize = 12;
    pub const AM_WAVE: usize = 13;
    pub const AM_DEPTH: usize = 14;
    pub const AM_INVERSE: usize = 15;
    pub const COUNT: usize = 16;
}
use params as P;

const MAX_DELAY_MS: f64 = 370.0;
const GLIDE_S: f64 = 0.05;

/// What the two models differ in.
pub trait Voice {
    /// How far the line's length swings at full depth (s).
    const REACH: f64;
    /// How much the oscillator's wave lies below its range.
    const EARLY: f64;
    /// The points that the sine is drawn through, 0 for a smooth one.
    const POINTS: f64;
    /// How long the sound takes to fade out and in around a saw's jump (s).
    const FADE: f64;
    /// The time constant that rounds the level oscillator (s).
    const EASE: f64;
    /// Both oscillators' frequency in Hz for a speed from 0 to 127.
    fn speed(v: f64) -> f64;
}

pub struct Yamaha;
pub struct Oscairn;

impl Voice for Yamaha {
    const REACH: f64 = 16381.0 / DESIGN_RATE;
    const EARLY: f64 = 1.0 / 131072.0;
    const POINTS: f64 = 128.0;
    const FADE: f64 = 0.0;
    const EASE: f64 = 0.0;
    fn speed(v: f64) -> f64 {
        // Tech Modulation's steps, whose saw holds four cycles where this holds one.
        DESIGN_RATE / 32768.0 * interp(&SPEED_AT, &SPEED, v)
    }
}
impl Voice for Oscairn {
    const REACH: f64 = 0.25;
    const EARLY: f64 = 0.0;
    const POINTS: f64 = 0.0;
    const FADE: f64 = 0.002;
    const EASE: f64 = 0.0005;
    fn speed(v: f64) -> f64 {
        // Even steps in pitch from 0.05 Hz to 100 Hz, standing still at 0.
        if v < 1.0 {
            0.05 * v
        } else {
            0.05 * math::powf(2000.0, (v - 1.0) / 126.0)
        }
    }
}

/// The oscillators' waves from 0 to 1: triangle, sine, rising saw, falling saw. The sine is made of straight lines
/// between `points` of it, or smooth at 0.
fn wave(shape: i64, phase: f64, points: f64) -> f64 {
    match shape {
        0 => 1.0 - (2.0 * phase - 1.0).abs(),
        1 if points > 0.0 => {
            let i = math::floor(phase * points);
            let at = |i: f64| 0.5 - 0.5 * math::cos(2.0 * PI * i / points);
            at(i) + (at(i + 1.0) - at(i)) * (phase * points - i)
        }
        1 => 0.5 - 0.5 * math::cos(2.0 * PI * phase),
        2 => phase,
        _ => 1.0 - phase,
    }
}

#[derive(Default)]
struct Oscillator {
    /// The wave, and the one before it, whose share fades out.
    shape: i64,
    from: i64,
    share: Ramp,
    phase: f64,
    step: Ramp,
}
impl Oscillator {
    /// A new wave takes `n` samples to come in; one set in the meantime waits.
    fn set(&mut self, shape: i64, n: i32, now: bool) {
        if now {
            self.shape = shape;
        } else if shape != self.shape && self.share.v < 1e-9 {
            self.from = self.shape;
            self.shape = shape;
            self.share = Ramp::default();
            self.share.to(1.0, 1, true);
            self.share.to(0.0, n, false);
        }
    }
    /// Either wave jumps.
    fn saw(&self) -> bool {
        self.shape >= 2 || (self.share.v > 1e-9 && self.from >= 2)
    }
    fn next(&mut self, points: f64) -> f64 {
        let mut v = wave(self.shape, self.phase, points);
        let share = self.share.next();
        if share > 1e-9 {
            v += share * (wave(self.from, self.phase, points) - v);
        }
        self.phase += self.step.next();
        self.phase -= math::floor(self.phase);
        v
    }
}

pub struct AutoSynth<V: Voice> {
    rate: f64,
    /// The lengths of the two lines a channel has: the swinging one and the echo's.
    len: [usize; 2],
    write: [usize; 2],
    last: [f32; P::COUNT],
    swing: Oscillator,
    pulse: Oscillator,
    pulse_level: f64,
    ease: f64,
    inverse: Ramp,
    pulse_depth: Ramp,
    depth: [Ramp; 2],
    feedback: [Ramp; 2],
    dry: Ramp,
    delay_level: Ramp,
    tap: [Tap; 2],
    cuts: Cascade<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaAutoSynth = AutoSynth<Yamaha>;
pub type OscairnAutoSynth = AutoSynth<Oscairn>;

impl<V: Voice> AutoSynth<V> {
    fn lengths(rate: f64) -> [usize; 2] {
        [V::REACH, MAX_DELAY_MS / 1000.0].map(|s| math::ceil(s * safe_rate(rate)) as usize + 4)
    }
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let n = (math::lround(FADE_SECONDS * self.rate) as i32).max(1);
        // The depth's change slides like the delay's: a jump of the line's length clicks. So does the wave's.
        let slide = (math::lround(GLIDE_S * self.rate) as i32).max(1);
        self.swing.set(stepped(p[P::WAVE], 0, 3, 0), slide, now);
        self.pulse.set(stepped(p[P::AM_WAVE], 0, 3, 0), n, now);
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let rate = self.rate;
        let amount = |i: usize, fallback: f64| value(p[i], 0.0, 127.0, fallback);
        let offset = |i: usize| value(p[i], -63.0, 63.0, 0.0);
        self.swing.step.to(V::speed(amount(P::SPEED, 64.0)) / rate, n, now);
        self.pulse.step.to(V::speed(amount(P::AM_SPEED, 0.0)) / rate, n, now);
        self.pulse_depth.to(amount(P::AM_DEPTH, 0.0) / 127.0, n, now);
        self.inverse.to(stepped(p[P::AM_INVERSE], 0, 1, 0) as f64, n, now);
        self.dry.to(amount(P::DRY_LEVEL, 0.0) / 127.0, n, now);
        let echo = amount(P::DELAY_LEVEL, 0.0) / 127.0;
        self.delay_level.to(echo * echo, n, now);
        self.cuts.set(
            [
                taken(|b| highpass1(b, rate, value(p[P::LOW_CUT], 20.0, 8000.0, 20.0))),
                moved(taken(|b| lowpass1(b, DESIGN_RATE, value(p[P::HIGH_CUT], 1000.0, 20000.0, 20000.0))), rate),
            ],
            false,
            now,
        );
        // The offset is in 44.1 kHz samples and shortens the right side; the left is a sample longer.
        let samples = ms_line_seconds(value(p[P::DELAY], 0.1, MAX_DELAY_MS, 0.1)) * DESIGN_RATE;
        let shorter = [-1.0, value(p[P::OFFSET], 0.0, 884.0, 0.0)];
        for ch in 0..2 {
            let right = |i: usize| if ch == 1 { offset(i) } else { 0.0 };
            self.depth[ch].to((amount(P::DEPTH, 64.0) + right(P::DEPTH_OFFSET)).clamp(0.0, 127.0) / 127.0 * V::REACH * rate, slide, now);
            self.feedback[ch].to(feedback_gain((offset(P::FEEDBACK) + right(P::FEEDBACK_OFFSET)).clamp(-63.0, 63.0)), n, now);
            // Whole samples, so that repeats keep their highs.
            self.tap[ch].set(math::round((samples - shorter[ch]).max(1.0) * rate / DESIGN_RATE).max(1.0), now);
        }
    }
}

impl<V: Voice> Kernel for AutoSynth<V> {
    const PARAMS: usize = P::COUNT;
    fn memory(rate: f64) -> usize {
        2 * Self::lengths(rate).iter().sum::<usize>()
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let glide = 1.0 - math::exp(-1.0 / (GLIDE_S * rate));
        AutoSynth {
            rate,
            len: Self::lengths(rate),
            write: [0; 2],
            last: [f32::NAN; P::COUNT],
            swing: Oscillator::default(),
            pulse: Oscillator::default(),
            pulse_level: 0.0,
            ease: if V::EASE > 0.0 { 1.0 - math::exp(-1.0 / (V::EASE * rate)) } else { 1.0 },
            inverse: Ramp::default(),
            pulse_depth: Ramp::default(),
            depth: Default::default(),
            feedback: Default::default(),
            dry: Ramp::default(),
            delay_level: Ramp::default(),
            tap: [Tap { glide, ..Tap::default() }; 2],
            cuts: Cascade::new(rate),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let [swing_len, echo_len] = self.len;
        let (swings, echoes) = memory.split_at_mut(2 * swing_len);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.cuts.step();
            let (phase, step) = (self.swing.phase, self.swing.step.v);
            let length = self.swing.next(V::POINTS);
            // How far the saw is from its jump, against the fade; one that stands still never jumps.
            let near = if V::FADE > 0.0 && step > 0.0 && self.swing.saw() {
                (phase.min(1.0 - phase) / (step * V::FADE * self.rate).clamp(1e-9, 0.1)).min(1.0)
            } else {
                1.0
            };
            let pulse = self.pulse.next(V::POINTS);
            self.pulse_level += self.ease * (pulse - self.pulse_level);
            let (inverse, pulse_depth) = (self.inverse.next(), self.pulse_depth.next());
            let (dry, delay_level) = (self.dry.next(), self.delay_level.next());
            let levels = [self.pulse_level, self.pulse_level + inverse * (1.0 - 2.0 * self.pulse_level)];
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = input(*side);
                let swing = &mut swings[ch * swing_len..][..swing_len];
                let y = dry * x + near * read_linear(swing, self.write[0], 1.0 + self.depth[ch].next() * (length - V::EARLY));
                swing[self.write[0]] = self.cuts.run(ch, x) as f32;
                let line = &mut echoes[ch * echo_len..][..echo_len];
                self.tap[ch].advance();
                let echo = read_linear(line, self.write[1], self.tap[ch].current);
                line[self.write[1]] = (y + self.feedback[ch].next() * echo) as f32;
                peak = peak.max(x.abs()).max(y.abs()).max(echo.abs());
                *side = ((1.0 - pulse_depth * (1.0 - levels[ch])) * (y + delay_level * echo)) as f32;
            }
            for (w, len) in self.write.iter_mut().zip(self.len) {
                *w = if *w + 1 == len { 0 } else { *w + 1 };
            }
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + (self.len[0] + self.len[1]) as f64 / self.rate
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
