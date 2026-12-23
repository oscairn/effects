// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Amp Simulator type (Amp parameter set 17): the measured [`YamahaAmpSimulator2`]. The type's
//! neutral model is `amp_simulator.rs`'s.
//!
//! The two inputs summed go through a voice's band limits into one curve with a slowly moving bias, the voice's tone,
//! a low-pass and the output level; both sides mix that with their own dry sound.
use crate::hall::{interp, Ramp};
use crate::insert::{Insert, Inserted};
use crate::lofi::equal_power;
use crate::math::{self, PI};
use crate::mono_amp::{cubic, roots, step};
use crate::sections::{bilinear, first_order, moved, pair, scaled, Cascade, Section, UNITY};

/// Parameter indices within Amp parameter set 17.
pub mod params {
    pub const OVERDRIVE: usize = 0;
    pub const VOICE: usize = 1;
    pub const LOW_PASS: usize = 2;
    pub const OUTPUT: usize = 3;
    pub const MIX: usize = 4;
    pub const COUNT: usize = 5;
}
use params as P;

pub const VOICES: usize = 7;
pub type YamahaAmpSimulator2 = Inserted<AmpSimulator2>;

/// The Overdrive settings measured, in 127ths, each with the curve's gain, its even part and its level.
#[rustfmt::skip]
const OVERDRIVE: [f64; 26] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 7.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 34.0, 40.0, 48.0, 56.0, 64.0, 76.0, 90.0, 108.0, 126.0, 127.0];
#[rustfmt::skip]
const GAIN: [f64; 26] = [
    1.13363, 1.24407, 1.28102, 1.50701, 1.78166, 1.78164, 2.40828, 2.8788, 3.36306, 4.49756, 5.94179, 6.74227, 8.64636, 9.75539, 13.53776, 20.29845,
    29.36379, 44.81741, 71.33676, 117.16165, 173.83776, 301.23988, 558.7606, 1205.25919, 2342.0, 2432.10229,
];
#[rustfmt::skip]
const EVEN: [f64; 26] = [
    0.11699, 0.10661, 0.11662, 0.15477, 0.17797, 0.17797, 0.20129, 0.20915, 0.21392, 0.21955, 0.22248, 0.22329, 0.22421, 0.22428, 0.22439, 0.22464,
    0.22461, 0.22404, 0.22372, 0.2231, 0.22326, 0.22249, 0.22259, 0.22164, 0.2207, 0.2207,
];
#[rustfmt::skip]
const LEVEL: [f64; 26] = [
    2.09709, 1.55214, 1.16757, 1.15933, 1.04532, 0.84513, 0.89465, 0.92908, 0.94994, 0.9746, 0.98774, 0.99165, 0.99662, 0.99761, 0.99895, 0.99943,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];
/// Where the even part stops growing.
const EVEN_TOP: f64 = 1.48;
/// The corner of the bias that takes the even part's average back out.
const BIAS_HZ: f64 = 27.35;

/// The band limits before the curve, the level, and the tone after it.
fn voice(v: usize) -> ([f64; 2], f64, [Section; 3]) {
    let peak = |f: f64, q: f64, at: f64, width: f64| bilinear(pair(f, q), pair(at, width));
    match v {
        0 => ([0.0, 0.0], 0.2731, [UNITY; 3]),
        1 => ([355.006, 5213.804], 0.432808, [roots([800.318, 800.334], [356.777, 1795.62]), UNITY, UNITY]),
        2 => ([279.667, 7638.445], 0.48526, [first_order(705.433, 399.799), peak(1004.746, 1.92027, 1000.622, 0.95754), UNITY]),
        3 => ([399.646, 2230.479], 1.088299, [first_order(436.959, 109.825), peak(2848.381, 0.50397, 2838.714, 1.99559), UNITY]),
        4 => (
            [69.773, 4645.777],
            0.27174,
            [peak(1107.136, 1.13056, 1104.541, 2.00428), peak(94.365, 1.21577, 94.726, 1.94207), peak(2213.147, 0.633, 2215.97, 2.00135)],
        ),
        5 => {
            ([100.145, 4655.084], 0.272136, [first_order(810.811, 1611.761), peak(1000.677, 4.97369, 1000.153, 3.51431), peak(94.59, 1.07584, 94.88, 1.92805)])
        }
        _ => ([69.777, 4654.157], 0.48324, [first_order(132.92, 105.933), peak(1207.869, 5.99468, 1206.867, 1.50689), peak(220.128, 5.84452, 220.27, 2.3092)]),
    }
}

pub struct AmpSimulator2 {
    rate: f64,
    before: Cascade<1>,
    gain: Ramp,
    even: Ramp,
    bias: f64,
    slew: f64,
    after: Cascade<3>,
    low_pass: Cascade<1>,
    dry: Ramp,
    wet: Ramp,
}

impl Insert for AmpSimulator2 {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        AmpSimulator2 {
            rate,
            before: Cascade::new(rate),
            gain: Ramp::default(),
            even: Ramp::default(),
            bias: 0.0,
            slew: 1.0 - math::exp(-2.0 * PI * BIAS_HZ / rate),
            after: Cascade::new(rate),
            low_pass: Cascade::new(rate),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let drive = 1.27 * (p[P::OVERDRIVE] as f64).clamp(0.0, 100.0);
        self.gain.to(math::exp(interp(&OVERDRIVE, &GAIN.map(math::ln), drive)), n, now);
        self.even.to(interp(&OVERDRIVE, &EVEN, drive), n, now);
        let ([low, high], level, tone) = voice(step(p, P::VOICE, VOICES - 1));
        let limits = if low > 0.0 { roots([0.0, f64::INFINITY], [low, high]) } else { UNITY };
        self.before.set([moved(limits, self.rate)], false, now);
        let level = level * interp(&OVERDRIVE, &LEVEL, drive);
        let hz = (p[P::LOW_PASS] as f64).clamp(1000.0, 20000.0);
        let [a, b, c] = tone;
        self.after.set([scaled(a, level), b, c].map(|s| moved(s, self.rate)), false, now);
        self.low_pass.set([moved(printed_low_pass(hz), self.rate)], false, now);
        let output = (p[P::OUTPUT] as f64 / 100.0).clamp(0.0, 1.0);
        let (dry, wet) = equal_power((p[P::MIX] as f64).clamp(-63.0, 63.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet * output * output, n, now);
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.before.step();
        self.after.step();
        self.low_pass.step();
        let w = self.gain.next() * self.before.run(0, 0.5 * (x[0] + x[1]));
        let q = self.even.next() * if w.abs() < EVEN_TOP { w * w } else { EVEN_TOP * EVEN_TOP * w.signum() };
        let y = self.after.run(0, cubic(w + q - self.bias)).clamp(-1.0, 1.0);
        let y = self.low_pass.run(0, y);
        self.bias += self.slew * (q - self.bias);
        let (dry, wet) = (self.dry.next(), self.wet.next());
        x.map(|x| dry * x + wet * y)
    }

    fn still(&self) -> bool {
        self.bias.abs() < 1e-7
    }
}

/// A corner as the reference prints it, on the axis `sections.rs` designs at 44.1 kHz use.
pub(crate) fn printed(hz: f64) -> f64 {
    const RATE: f64 = crate::eq::DESIGN_RATE;
    RATE / PI * math::tan(PI * hz / RATE)
}

pub(crate) fn printed_low_pass(hz: f64) -> Section {
    first_order(f64::INFINITY, printed(hz))
}
