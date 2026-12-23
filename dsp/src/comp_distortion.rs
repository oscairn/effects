// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Comp Distortion type (Amp parameter set 11): the neutral [`OscairnCompDistortion`] and the
//! measured [`YamahaCompDistortion`].
//!
//! The two inputs summed go through a compressor into a distortion whose corners an Edge control rounds, then a low
//! shelf, a peak and a low-pass; both sides mix that with their own dry sound.
use crate::amp_simulator_2::printed;
use crate::dynamics::CompressorA;
use crate::eq::{self, Biquad};
use crate::hall::Ramp;
use crate::insert::{Insert, Inserted};
use crate::lofi::equal_power;
use crate::math;
use crate::oversample::Drive;
use crate::sections::{bilinear, first_order, moved, pair, scaled, second_order, taken, Cascade, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp parameter set 11.
pub mod params {
    pub const OVERDRIVE: usize = 0;
    pub const EDGE: usize = 1;
    pub const THRESHOLD: usize = 2;
    pub const RATIO: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const LOW_HZ: usize = 6;
    pub const LOW_GAIN: usize = 7;
    pub const MID_HZ: usize = 8;
    pub const MID_GAIN: usize = 9;
    pub const MID_Q: usize = 10;
    pub const LOW_PASS: usize = 11;
    pub const OUTPUT: usize = 12;
    pub const MIX: usize = 13;
    pub const COUNT: usize = 14;
}
use params as P;

pub type OscairnCompDistortion = Inserted<CompDistortion<true>>;
pub type YamahaCompDistortion = Inserted<CompDistortion<false>>;

/// Where the curve ends, at full Output.
const LIMIT: f64 = 0.11808;
/// The compressor's own output level (dB) at which it leaves a quiet sound's level alone.
const COMPRESSOR_DB: f32 = -11.952;
/// The gain into the curve at the lowest drives, whatever the knob says.
const LEAST_GAIN: f64 = 7.446;
/// The measured curve at every 16th of Edge: straight between these points (input, output, in [`LIMIT`]s), at a slope
/// of 1 up to the first and flat past the last.
#[rustfmt::skip]
const CURVE: [[(f64, f64); 5]; 9] = [
    [(0.3888, 0.3888), (0.7746, 0.5761), (1.5431, 0.7508), (3.074, 0.9004), (6.124, 1.0)],
    [(0.4117, 0.4117), (0.7687, 0.5952), (1.4353, 0.7645), (2.6799, 0.9072), (5.0041, 1.0)],
    [(0.4402, 0.4402), (0.767, 0.6185), (1.3362, 0.7807), (2.328, 0.9148), (4.0557, 1.0)],
    [(0.4767, 0.4767), (0.7709, 0.6475), (1.2467, 0.8002), (2.0162, 0.9237), (3.2603, 1.0)],
    [(0.5243, 0.5243), (0.7825, 0.6841), (1.1677, 0.8238), (1.7424, 0.9341), (2.5998, 1.0)],
    [(0.5888, 0.5888), (0.805, 0.7316), (1.1006, 0.8533), (1.5047, 0.9463), (2.0572, 1.0)],
    [(0.679, 0.679), (0.8434, 0.795), (1.0476, 0.8907), (1.3014, 0.9611), (1.6166, 1.0)],
    [(0.8111, 0.8111), (0.9062, 0.8827), (1.0124, 0.9393), (1.131, 0.9791), (1.2636, 1.0)],
    [(1.0, 1.0), (1.0, 1.0), (1.0, 1.0), (1.0, 1.0), (1.0, 1.0)],
];

pub struct CompDistortion<const NEUTRAL: bool> {
    rate: f64,
    compressor: CompressorA,
    fresh: bool,
    held: [f32; MAX_PARAMS],
    squeezed: [f32; BLOCK],
    at: usize,
    before: Cascade<1>,
    knots: [(f64, f64); 5],
    edge: f64,
    drive: Drive,
    after: Cascade<4>,
    late: [[f64; 15]; 2],
    late_at: usize,
    dry: Ramp,
    wet: Ramp,
}

/// A peak whose cut mirrors its boost, at 44.1 kHz, its coefficients with `shift` integer bits.
pub(crate) fn peak(hz: f64, db: f64, q: f64, shift: i32) -> Section {
    let a = math::powf(10.0, db.abs() / 20.0);
    let (narrow, wide) = (pair(printed(hz), q), pair(printed(hz), q / a));
    rounded(if db < 0.0 { bilinear(narrow, wide) } else { bilinear(wide, narrow) }, shift, true)
}

/// A section on the reference's grid of coefficients, which low corners notice.
fn rounded(s: Section, shift: i32, second_order: bool) -> Section {
    let mut b = Biquad { b0: s[0], b1: s[1], b2: s[2], a1: s[3], a2: s[4], ..Default::default() };
    eq::round_to_steps(&mut b, shift, second_order);
    [b.b0, b.b1, b.b2, b.a1, b.a2]
}

/// A first-order low shelf whose cut mirrors its boost, at 44.1 kHz.
fn low_shelf(hz: f64, db: f64) -> Section {
    let (a, hz) = (math::powf(10.0, db / 20.0), printed(hz));
    let (zero, pole) = if db < 0.0 { (hz, hz / a) } else { (a * hz, hz) };
    rounded(scaled(first_order(zero, pole), a), 3, false)
}

fn curve(knots: &[(f64, f64); 5], x: f64) -> f64 {
    let v = x.abs();
    let mut from = (0.0, 0.0);
    for &to in knots {
        if v < to.0 {
            return (from.1 + (v - from.0) * (to.1 - from.1) / (to.0 - from.0)).copysign(x);
        }
        from = to;
    }
    x.signum()
}

impl<const NEUTRAL: bool> Insert for CompDistortion<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        CompDistortion {
            rate,
            compressor: CompressorA::new(rate),
            fresh: true,
            held: [0.0; MAX_PARAMS],
            squeezed: [0.0; BLOCK],
            at: 0,
            before: Cascade::new(rate),
            knots: CURVE[8],
            edge: 0.0,
            drive: Drive::new(),
            after: Cascade::new(rate),
            late: [[0.0; 15]; 2],
            late_at: 0,
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let rate = self.rate;
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        self.held[0] = get(P::ATTACK, 1.0, 40.0) as f32;
        self.held[1] = get(P::RELEASE, 10.0, 680.0) as f32;
        self.held[2] = get(P::THRESHOLD, -48.0, -6.0) as f32;
        self.held[3] = get(P::RATIO, 1.0, 20.0) as f32;
        self.held[4] = COMPRESSOR_DB;
        let drive = 1.27 * get(P::OVERDRIVE, 0.0, 100.0);
        let edge = get(P::EDGE, 0.0, 127.0);
        let (low, low_db) = (get(P::LOW_HZ, 32.0, 2000.0), get(P::LOW_GAIN, -12.0, 12.0));
        let (mid, mid_db, q) = (get(P::MID_HZ, 100.0, 10000.0), get(P::MID_GAIN, -12.0, 12.0), get(P::MID_Q, 0.1, 12.0));
        let high = get(P::LOW_PASS, 1000.0, 20000.0);
        if NEUTRAL {
            let gain = math::powf(10.0, (6.0 + 0.4 * drive) / 20.0);
            self.edge = edge / 127.0;
            self.before.set([scaled(second_order(9000.0, 0.7, false, rate), gain)], false, now);
            self.after.set(
                [
                    // Most of the drive is taken back, so the knob adds dirt more than level.
                    taken(|b| eq::shelf(b, rate, low, low_db, false)),
                    taken(|b| eq::peaking(b, rate, mid, mid_db, q, false)),
                    second_order(high, 0.7, false, rate),
                    scaled(crate::sections::high_pass1(20.0, rate), 1.4 * math::powf(gain, -0.7)),
                ],
                false,
                now,
            );
        } else {
            let gain = (drive + 2.769) / 4.6756;
            let gain = gain * gain;
            let at = edge / 16.0;
            let i = (at as usize).min(7);
            // The last step is 15 wide.
            let f = if i == 7 { (edge - 112.0) / 15.0 } else { at - i as f64 };
            for (k, knot) in self.knots.iter_mut().enumerate() {
                let (a, b) = (CURVE[i][k], CURVE[i + 1][k]);
                *knot = (a.0 + f * (b.0 - a.0), a.1 + f * (b.1 - a.1));
            }
            let limits = scaled(first_order(f64::INFINITY, 12124.5), gain / LIMIT);
            self.before.set([moved(limits, rate)], false, now);
            let level = LIMIT * (LEAST_GAIN / gain).max(1.0);
            let sections =
                [scaled(low_shelf(low, low_db), level), peak(mid, mid_db, q, 2), bilinear([1.0, 0.0, 0.0], pair(printed(high), 0.7)), crate::sections::UNITY];
            self.after.set(sections.map(|s| moved(s, rate)), false, now);
        }
        let output = get(P::OUTPUT, 0.0, 100.0) / 100.0;
        let (dry, wet) = equal_power(get(P::MIX, -63.0, 63.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet * output * output, n, now);
    }

    fn block(&mut self, tempo: f64, left: &[f32; BLOCK], right: &[f32; BLOCK]) {
        if core::mem::take(&mut self.fresh) {
            self.compressor.initialize(&self.held, &mut []);
        }
        for ((to, l), r) in self.squeezed.iter_mut().zip(left).zip(right) {
            *to = 0.5 * (l + r);
        }
        let mut twin = self.squeezed;
        self.compressor.process(&self.held, tempo, &mut [], &mut self.squeezed, &mut twin);
        self.at = 0;
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.before.step();
        self.after.step();
        let v = self.before.run(0, self.squeezed[self.at] as f64);
        self.at += 1;
        let mut dry = x;
        let y = if NEUTRAL {
            let edge = self.edge as f32;
            self.late_at = (self.late_at + 1) % 15;
            for (d, late) in dry.iter_mut().zip(&mut self.late) {
                core::mem::swap(d, &mut late[self.late_at]);
            }
            // From round to square as Edge goes up.
            self.drive.run(v as f32, |x| {
                let round = x / math::sqrtf(1.0 + x * x);
                round + edge * (x.clamp(-1.0, 1.0) - round)
            }) as f64
        } else {
            curve(&self.knots, v)
        };
        let y = self.after.run(0, y);
        let (d, w) = (self.dry.next(), self.wet.next());
        dry.map(|x| d * x + w * y)
    }

    fn still(&self) -> bool {
        self.compressor.at_rest()
    }
}
