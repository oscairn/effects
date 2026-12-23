// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Bit Crusher type (Amp parameter set 12): the neutral [`OscairnBitCrusher`] and the measured
//! [`YamahaBitCrusher`].
//!
//! Each side is sampled at a lower rate and rounded to a word length. With Mid/Side on, the sum and the difference
//! are crushed instead, the difference at its own rate and word length, which two links pull along with the sum's.
use crate::eq::DESIGN_RATE;
use crate::hall::{interp, Ramp};
use crate::insert::{Insert, Inserted};
use crate::math;
use crate::mono_amp::step;

/// Parameter indices within Amp parameter set 12.
pub mod params {
    pub const SAMPLE_RATE: usize = 0;
    pub const BITS: usize = 1;
    pub const CRUSH: usize = 2;
    pub const INPUT: usize = 3;
    pub const MID_SIDE: usize = 4;
    pub const SIDE_RATE: usize = 5;
    pub const SIDE_BITS: usize = 6;
    pub const RATE_LINK: usize = 7;
    pub const BIT_LINK: usize = 8;
    pub const OUTPUT: usize = 9;
    pub const MIX: usize = 10;
    pub const COUNT: usize = 11;
}
use params as P;

pub type OscairnBitCrusher = Inserted<BitCrusher<true>>;
pub type YamahaBitCrusher = Inserted<BitCrusher<false>>;

/// The measured knob, in 128ths of its way, and the rate it samples at; the links work on the knob.
#[rustfmt::skip]
const KNOB: [f64; 31] = [
    0.0, 500.0, 1000.0, 2382.0, 3200.0, 4096.0, 5000.0, 6000.0, 7080.0, 8192.0, 9000.0, 9700.0, 10117.0, 10700.0, 11200.0, 11800.0, 12288.0, 12800.0,
    13300.0, 13762.0, 14300.0, 14700.0, 15000.0, 15300.0, 15677.0, 16000.0, 16100.0, 16200.0, 16250.0, 16300.0, 16383.0,
];
#[rustfmt::skip]
const RATE: [f64; 31] = [
    758.3, 835.0, 917.6, 1191.8, 1387.0, 1638.1, 1933.9, 2325.0, 2844.2, 3535.2, 4182.9, 4886.1, 5393.4, 6243.7, 7146.4, 8524.9, 9966.3, 11915.3,
    14405.9, 17408.7, 21868.1, 26289.5, 29989.8, 33982.1, 38905.9, 42230.9, 42948.7, 43412.2, 43551.7, 43701.3, 44100.0,
];
/// The knob's middle, where the links leave the side alone.
const MIDDLE: f64 = 8192.0;
/// The measured rounding step at one bit.
const STEP: f64 = 0.110525;
/// The gain that goes with each word length, up to 6 bits: rounded towards 0, and to between the steps.
const SOFT: [f64; 6] = [0.6515, 0.7441, 0.8322, 0.906, 0.9611, 0.9951];
const HARD: [f64; 6] = [0.5865, 0.703, 0.8105, 0.903, 0.9675, 0.9935];
/// How much of its own output the hard rounding hears, and for how long it remembers.
const BACK: f64 = 0.0608;
const KEEP: f64 = 0.514;
const DC_POLE: f64 = 0.998;

#[derive(Clone, Copy, Default)]
struct Lane {
    /// Input frames a value is held for.
    hold: f64,
    phase: f64,
    was: f64,
    held: f64,
    step: f64,
    bits: usize,
    memory: f64,
}

pub struct BitCrusher<const NEUTRAL: bool> {
    rate: f64,
    lanes: [Lane; 2],
    hard: bool,
    mid_side: bool,
    input: Ramp,
    output: Ramp,
    wet: Ramp,
    dc: [[f64; 2]; 2],
    dc_pole: f64,
}

impl Lane {
    fn set(&mut self, hold: f64, bits: f64, neutral: bool) {
        self.hold = hold.max(1.0);
        self.bits = (bits as usize).clamp(1, 16);
        self.step = if neutral { 2.0 } else { STEP } * math::powf(2.0, 1.0 - self.bits as f64);
    }

    fn sample(&mut self, x: f64) -> f64 {
        self.phase += 1.0;
        if self.phase >= self.hold {
            self.phase -= self.hold;
            // Where between the last two frames the clock fell.
            let back = self.phase.min(1.0);
            self.held = x + back * (self.was - x);
        }
        self.was = x;
        self.held
    }

    fn yamaha(&mut self, x: f64, hard: bool) -> f64 {
        let at = self.bits.min(6) - 1;
        if !hard {
            return SOFT[at] * math::floor(x.abs() / self.step) * self.step.copysign(x);
        }
        let y = HARD[at] * (math::floor((x + self.memory) / self.step) + 0.5) * self.step;
        self.memory = KEEP * self.memory + BACK * y;
        y
    }

    /// Hard rounds; soft joins the steps with slopes as wide as they are.
    fn oscairn(&self, x: f64, hard: bool) -> f64 {
        let v = x / self.step;
        let near = math::floor(v + 0.5);
        let d = v - near;
        let slope = if hard { 0.0 } else { (2.0 * d.abs() - 0.5).max(0.0).copysign(d) };
        (near + slope) * self.step
    }
}

impl<const NEUTRAL: bool> Insert for BitCrusher<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        BitCrusher {
            rate,
            lanes: [Lane::default(); 2],
            hard: false,
            mid_side: false,
            input: Ramp::default(),
            output: Ramp::default(),
            wet: Ramp::default(),
            dc: [[0.0; 2]; 2],
            dc_pole: math::powf(DC_POLE, DESIGN_RATE / rate),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let hz = [P::SAMPLE_RATE, P::SIDE_RATE].map(|i| get(i, RATE[0], DESIGN_RATE));
        let bits = [P::BITS, P::SIDE_BITS].map(|i| math::floor(get(i, 1.0, 16.0)));
        self.hard = step(p, P::CRUSH, 1) == 1;
        self.mid_side = step(p, P::MID_SIDE, 1) == 1;
        let (side_hz, side_bits) = if self.mid_side {
            let [mid, side] = hz.map(|hz| interp(&RATE, &KNOB, hz));
            let knob = side + get(P::RATE_LINK, -1.0, 1.0) * (mid - MIDDLE);
            (interp(&KNOB, &RATE, knob), math::floor(bits[1] + get(P::BIT_LINK, -1.0, 1.0) * (bits[0] - 8.0)).clamp(1.0, 16.0))
        } else {
            (hz[0], bits[0])
        };
        // Relative to the running rate, so the top setting holds nothing at any of them.
        let hold = |hz: f64| if hz >= DESIGN_RATE { 1.0 } else { self.rate / hz };
        self.lanes[0].set(hold(hz[0]), bits[0], NEUTRAL);
        self.lanes[1].set(hold(side_hz), side_bits, NEUTRAL);
        let gain = |db: f64| math::powf(10.0, db / 20.0);
        self.input.to(gain(get(P::INPUT, -19.5, 12.0)), n, now);
        self.output.to(gain(get(P::OUTPUT, -19.5, 12.0)), n, now);
        self.wet.to((get(P::MIX, -63.0, 63.0) + 63.0) / 126.0, n, now);
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        let input = self.input.next();
        let mut v = x.map(|x| input * x);
        if self.mid_side {
            v = [v[0] + v[1], v[0] - v[1]];
        }
        for (v, lane) in v.iter_mut().zip(&mut self.lanes) {
            let held = lane.sample(*v);
            *v = if NEUTRAL { lane.oscairn(held, self.hard) } else { lane.yamaha(held, self.hard) };
        }
        if self.mid_side {
            v = [0.5 * (v[0] + v[1]), 0.5 * (v[0] - v[1])];
        }
        let (output, wet) = (self.output.next(), self.wet.next());
        for ((v, dc), x) in v.iter_mut().zip(&mut self.dc).zip(x) {
            // Rounding to between the steps leaves half a step in silence.
            dc[1] = *v - dc[0] + self.dc_pole * dc[1];
            dc[0] = *v;
            *v = x + wet * (output * dc[1] - x);
        }
        v
    }

    fn still(&self) -> bool {
        self.dc.iter().all(|dc| dc[1].abs() < 1e-7)
    }
}
