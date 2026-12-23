// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Modulated Drive type (Amp parameter set 14): the neutral [`OscairnModulatedDrive`] and the
//! measured [`YamahaNoisy`].
//!
//! Each side goes through a peak and a drive that rounds to coarse levels, a resonant low-pass and a very short delay
//! swept by a rising ramp that can run at audio rates, and is mixed with its dry sound.
use crate::amp_simulator_2::printed;
use crate::comp_distortion::peak;
use crate::eq;
use crate::hall::Ramp;
use crate::insert::{Insert, Inserted};
use crate::lofi::equal_power;
use crate::math::{self, PI};
use crate::sections::{bilinear, moved, pair, second_order, taken, Cascade};

/// Parameter indices within Amp parameter set 14.
pub mod params {
    pub const DRIVE: usize = 0;
    pub const EQ_HZ: usize = 1;
    pub const EQ_GAIN: usize = 2;
    pub const EQ_Q: usize = 3;
    pub const LOW_PASS: usize = 4;
    pub const RESONANCE: usize = 5;
    pub const MOD_SPEED: usize = 6;
    pub const MOD_DEPTH: usize = 7;
    pub const FEEDBACK: usize = 8;
    pub const MOD_MIX: usize = 9;
    pub const AM_SPEED: usize = 10;
    pub const AM_DEPTH: usize = 11;
    pub const MIX: usize = 12;
    pub const COUNT: usize = 13;
}
use params as P;

pub type OscairnModulatedDrive = Inserted<ModulatedDrive<true>>;
pub type YamahaNoisy = Inserted<ModulatedDrive<false>>;

/// Enough for the longest delay at 192 kHz.
const LINE: usize = 128;
/// The corner of the low-pass in the delay's feedback.
const LOOP_HZ: f64 = 1000.0;

#[derive(Clone, Copy)]
struct Line {
    x: [f64; LINE],
    lp: f64,
    fed: f64,
}

pub struct ModulatedDrive<const NEUTRAL: bool> {
    rate: f64,
    before: Cascade<1>,
    after: Cascade<1>,
    gain: Ramp,
    /// The curve's level, and how much its steps shrink towards the top.
    level: Ramp,
    droop: f64,
    lines: [Line; 2],
    at: usize,
    phase: f64,
    turn: f64,
    depth: f64,
    feedback: Ramp,
    straight: Ramp,
    delayed: Ramp,
    am_phase: f64,
    am_turn: f64,
    am_depth: Ramp,
    dry: Ramp,
    wet: Ramp,
}

/// The measured rounding, in levels: down to the level below with an edge 1/32 wide, but straight through between
/// -1/2 and 1/2, held at 1/2 up to 1.
fn levels(v: f64) -> f64 {
    const EDGE: f64 = 1.0 / 32.0;
    let floor = math::floor(v);
    let down = floor - 1.0 + ((v - floor) / EDGE).min(1.0);
    if v < -0.5 {
        down
    } else if v < EDGE - 0.5 {
        -0.5 + 0.5 * (v + 0.5 - EDGE) / EDGE
    } else if v < 1.0 {
        (v - v.abs().min(EDGE)).min(0.5)
    } else if v < 1.0 + EDGE {
        0.5 + 0.5 * (v - 1.0) / EDGE
    } else {
        down
    }
}

impl<const NEUTRAL: bool> ModulatedDrive<NEUTRAL> {
    fn drive(&self, v: f64, level: f64) -> f64 {
        if NEUTRAL {
            // A soft clip, then rounded to within 1/12 of its top.
            let y = v / math::sqrt(1.0 + v * v);
            let near = math::floor(12.0 * y + 0.5);
            let d = 12.0 * y - near;
            return level * (near + 4.0 * d * d * d) / 12.0;
        }
        let q = levels(v);
        let q = q.clamp(-0.5 / self.droop, 0.5 / self.droop);
        level * q * (1.0 - self.droop * q.abs())
    }
}

impl<const NEUTRAL: bool> Insert for ModulatedDrive<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        ModulatedDrive {
            rate,
            before: Cascade::new(rate),
            after: Cascade::new(rate),
            gain: Ramp::default(),
            level: Ramp::default(),
            droop: 0.0195,
            lines: [Line { x: [0.0; LINE], lp: 0.0, fed: 0.0 }; 2],
            at: 0,
            phase: 0.0,
            turn: 0.0,
            depth: 0.0,
            feedback: Ramp::default(),
            straight: Ramp::default(),
            delayed: Ramp::default(),
            am_phase: 0.0,
            am_turn: 0.0,
            am_depth: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let rate = self.rate;
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let drive = 1.27 * get(P::DRIVE, 0.0, 100.0);
        let (hz, db, q) = (get(P::EQ_HZ, 100.0, 10000.0), get(P::EQ_GAIN, -12.0, 12.0), get(P::EQ_Q, 1.0, 12.0));
        let (low, resonance) = (get(P::LOW_PASS, 1000.0, 20000.0), get(P::RESONANCE, 1.0, 12.0));
        if NEUTRAL {
            let gain = math::powf(10.0, 0.3 * drive / 20.0);
            self.before.set([taken(|b| eq::peaking(b, rate, hz, db, q, false))], false, now);
            self.after.set([second_order(low, resonance, false, rate)], false, now);
            self.gain.to(gain, n, now);
            self.level.to(math::powf(gain, -0.6), n, now);
        } else {
            self.before.set([moved(peak(hz, db, q, 1), rate)], false, now);
            self.after.set([moved(bilinear([1.0, 0.0, 0.0], pair(printed(low), resonance)), rate)], false, now);
            let gain = 115.7321 - 0.81 * drive;
            self.gain.to(gain, n, now);
            self.level.to(0.0180254 + 0.000818 * drive, n, now);
            self.droop = 0.0195 - 0.005 / gain;
        }
        self.turn = get(P::MOD_SPEED, 0.0, 317.62) / rate;
        self.depth = get(P::MOD_DEPTH, 0.0, 10.0);
        self.feedback.to(get(P::FEEDBACK, -63.0, 63.0) / 126.0, n, now);
        let (straight, delayed) = equal_power(get(P::MOD_MIX, -63.0, 63.0));
        self.straight.to(straight, n, now);
        self.delayed.to(delayed, n, now);
        self.am_turn = get(P::AM_SPEED, 0.0, 39.7025) / rate;
        self.am_depth.to(get(P::AM_DEPTH, 0.0, 100.0) / 100.0, n, now);
        let (dry, wet) = equal_power(get(P::MIX, -63.0, 63.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet, n, now);
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.before.step();
        self.after.step();
        let (gain, level, feedback) = (self.gain.next(), self.level.next(), self.feedback.next());
        let (straight, delayed, dry, wet) = (self.straight.next(), self.delayed.next(), self.dry.next(), self.wet.next());
        // The slow modulation only pulls the delayed sound down.
        let am = 1.0 - self.am_depth.next() * 0.5 * (1.0 - math::sin(2.0 * PI * self.am_phase));
        self.at = (self.at + LINE - 1) % LINE;
        let scale = self.rate / eq::DESIGN_RATE;
        let swept = self.depth * self.phase;
        self.phase += self.turn;
        self.phase -= math::floor(self.phase);
        self.am_phase += self.am_turn;
        self.am_phase -= math::floor(self.am_phase);
        let loop_k = math::tan(PI * LOOP_HZ / self.rate);
        let mut out = x;
        for (ch, out) in out.iter_mut().enumerate() {
            let v = gain * self.before.run(ch, *out);
            let y = self.after.run(ch, self.drive(v, level));
            let line = &mut self.lines[ch];
            let read = |frames: f64| {
                let whole = math::floor(frames);
                let f = frames - whole;
                let at = |k: usize| line.x[(self.at + whole as usize + k) % LINE];
                at(0) + f * (at(1) - at(0))
            };
            let tap = if NEUTRAL {
                read((2.0 + swept) * scale)
            } else {
                // Between two frames that are two apart.
                let whole = math::floor(swept);
                let f = swept - whole;
                (1.0 - f) * read((2.0 + whole) * scale) + f * read((4.0 + whole) * scale)
            };
            let lp = (loop_k * (tap + line.fed) + (1.0 - loop_k) * line.lp) / (1.0 + loop_k);
            line.fed = tap;
            line.lp = lp;
            line.x[self.at] = y + feedback * lp;
            *out = dry * *out + wet * (straight * y + delayed * am * tap);
        }
        out
    }
}
