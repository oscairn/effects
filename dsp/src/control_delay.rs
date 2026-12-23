// SPDX-License-Identifier: AGPL-3.0-or-later
//! Control Delay: an echo per side whose time is meant to be turned while it plays. The length glides to a new time,
//! so the echoes bend in pitch. [`YamahaControlDelay`] moves in whole samples, as the reference does (laws in
//! `data/measurements/tempo-dynamic-control/README.md`); [`OscairnControlDelay`] is the same echo on a smoothly moving tap.
use crate::cross::{damping_coefficient, feedback_gain, tempo_balance, Balance};
use crate::dynamic_sweep::shelves;
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len};
use crate::hall::Ramp;
use crate::math;
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, tenths_to_samples, value, RampedEq};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const TIME: usize = 0;
    pub const TRANSITION: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const DAMPING: usize = 3;
    pub const MIX: usize = 4;
    pub const LOW_FREQ: usize = 5;
    pub const LOW_GAIN: usize = 6;
    pub const HIGH_FREQ: usize = 7;
    pub const HIGH_GAIN: usize = 8;
    pub const COUNT: usize = 9;
}
use params::*;

const MAX_MS: f64 = 1486.0;
/// The longest line at 44.1 kHz, with room for the damping's second tap.
const LONGEST: f64 = 65532.0;

/// How much of the way to its new length the line goes in a 44.1 kHz sample.
fn transition(rate: i64) -> f64 {
    let i = 50 - rate;
    ((4 + (i & 3)) << (3 + (i >> 2))) as f64 / 8_388_608.0
}

pub struct ControlDelay<const SMOOTH: bool> {
    rate: f64,
    len: usize,
    write: usize,
    eq: RampedEq,
    last: [f32; COUNT],
    length: f64,
    target: f64,
    glide: f64,
    feedback: Ramp,
    damping: Ramp,
    dry: Ramp,
    wet: Ramp,
}
pub type YamahaControlDelay = ControlDelay<false>;
pub type OscairnControlDelay = ControlDelay<true>;

impl<const SMOOTH: bool> ControlDelay<SMOOTH> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        self.eq.update(p, now);
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let (scale, n) = (self.rate / DESIGN_RATE, fade_len(self.rate));
        let ms = value(p[TIME], 0.1, MAX_MS, 100.0);
        // The reference's times are even numbers of samples.
        let samples = if SMOOTH { ms * 44.1 } else { (tenths_to_samples(ms) / 2 * 2) as f64 };
        self.target = (samples * scale).max(1.0);
        self.glide = (transition(stepped(p[TRANSITION], 1, 48, 20)) / scale).min(1.0);
        if now {
            self.length = self.target;
        }
        self.feedback.to(feedback_gain(value(p[FEEDBACK], -63.0, 63.0, 0.0)), n, now);
        self.damping.to(damping_coefficient(value(p[DAMPING], 0.1, 1.0, 1.0)), n, now);
        let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 0.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet, n, now);
    }
}

impl<const SMOOTH: bool> Kernel for ControlDelay<SMOOTH> {
    const PARAMS: usize = COUNT;
    fn memory(rate: f64) -> usize {
        2 * line_len(LONGEST, rate)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        ControlDelay {
            rate,
            len: line_len(LONGEST, rate),
            write: 0,
            eq: RampedEq::new(rate, shelves(LOW_FREQ, COUNT)),
            last: [f32::NAN; COUNT],
            length: 1.0,
            target: 1.0,
            glide: 1.0,
            feedback: Ramp::default(),
            damping: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        // The damping mixes in the sound one 44.1 kHz sample older.
        let older = self.rate / DESIGN_RATE;
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            self.length += self.glide * (self.target - self.length);
            if (self.target - self.length).abs() < 1e-3 {
                self.length = self.target;
            }
            let delay = if SMOOTH { self.length } else { math::floor(self.length + 1e-6) };
            let (dry, wet) = (self.dry.next(), self.wet.next());
            let (feedback, g) = (self.feedback.next(), self.damping.next());
            let mut out = [left[i], right[i]].map(input);
            for (ch, line) in [&mut *line_l, &mut *line_r].into_iter().enumerate() {
                let echo = read_linear(line, self.write, delay);
                let damped = if g > 0.0 { echo + g * (read_linear(line, self.write, delay + older) - echo) } else { echo };
                line[self.write] = (out[ch] + feedback * damped) as f32;
                out[ch] = dry * out[ch] + wet * echo;
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            (left[i], right[i]) = self.eq.run(out[0] as f32, out[1] as f32);
        }
    }
    fn quiet_seconds(&self) -> f64 {
        self.length.max(self.target) / self.rate + 0.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    const FLAT: [f32; COUNT] = [100.0, 20.0, 0.0, 1.0, 63.0, 250.0, 0.0, 5000.0, 0.0];

    #[test]
    fn stable_at_every_corner() {
        let corners = [(0.1, 200.0), (1.0, 48.0), (-50.0, 50.0), (0.1, 1.0), (-63.0, 63.0), (32.0, 2000.0), (-12.0, 12.0), (500.0, 16000.0), (-12.0, 12.0)];
        survives::<YamahaControlDelay>(&corners);
        survives::<OscairnControlDelay>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let from = [50.0, 45.0, 30.0, 0.8, 0.0, 250.0, 0.0, 5000.0, 0.0];
        smooth::<OscairnControlDelay>(&from, &[(0, 100.0), (2, -30.0), (3, 0.1), (4, 63.0), (6, 12.0)]);
        smooth::<YamahaControlDelay>(&from, &[(2, -30.0), (3, 0.1), (4, 63.0), (6, 12.0)]);
    }

    /// Where a click comes back.
    fn echo<K: Kernel>(rate: f64, ms: f32) -> usize {
        let mut p = FLAT;
        p[TIME] = ms;
        let out = run::<K>(rate, 9600, |_| full(&p), |n| (n == 0) as u8 as f32);
        (0..out.len()).max_by(|&a, &b| out[a][0].abs().total_cmp(&out[b][0].abs())).unwrap()
    }

    #[test]
    fn times_are_the_measured_ones() {
        for (ms, samples) in [(0.3, 12), (0.5, 22), (5.0, 220), (50.0, 2204), (100.0, 4408)] {
            assert_eq!(echo::<YamahaControlDelay>(44100.0, ms), samples, "{ms}");
        }
        assert_eq!(echo::<OscairnControlDelay>(96000.0, 50.0), 4800);
    }

    /// The glide's constants as measured, in 2^-23 a sample.
    #[test]
    fn the_glide_is_the_measured_one() {
        for (rate, k) in [(48, 48), (45, 80), (42, 128), (37, 320), (35, 448), (30, 1024)] {
            assert_eq!(math::lround(transition(rate) * 8_388_608.0), k, "{rate}");
        }
        let mut d = YamahaControlDelay::new(44100.0);
        let mut memory = vec![0.0; YamahaControlDelay::memory(44100.0)];
        let mut p = full(&FLAT);
        p[TRANSITION] = 30.0;
        d.initialize(&p, &mut memory);
        p[TIME] = 50.0;
        // One time constant, 8192 samples.
        for _ in 0..8192 / BLOCK {
            d.process(&p, 120.0, &mut memory, &mut [0.0; BLOCK], &mut [0.0; BLOCK]);
        }
        assert!((d.length - (2204.0 + 2204.0 * math::exp(-1.0))).abs() < 1.0, "{}", d.length);
    }
}
