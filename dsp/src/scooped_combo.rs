// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Scooped Combo type (Amp parameter set 5): the neutral [`OscairnScoopedCombo`] and the
//! measured [`YamahaUsCombo`].
//!
//! A clean combo whose tone controls only take away: a gain boost, the volume, a low cut, a mid cut of variable
//! depth, width and frequency, a high cut and a balance between lows and highs, into a power stage with a presence
//! control.
use crate::cabinet::{Measured, Neutral};
use crate::eq::{self, DESIGN_RATE};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::mono_amp::{knob, notch, roots, step, swept, taper, MonoAmp, Places, Voice};
use crate::oversample::Drive;
use crate::sections::{first_order, high_pass1, joined, moved, scaled, taken, Cascade, Section, UNITY};

/// Parameter indices within Amp parameter set 5.
pub mod params {
    pub const BOOST: usize = 0;
    pub const VOLUME: usize = 1;
    pub const LOW_CUT: usize = 2;
    pub const MID_CUT: usize = 3;
    pub const MID_WIDTH: usize = 4;
    pub const MID_SWEEP: usize = 5;
    pub const HIGH_CUT: usize = 6;
    pub const BALANCE: usize = 7;
    pub const PRESENCE: usize = 8;
    pub const SPEAKER: usize = 9;
    pub const SPEAKER_AIR: usize = 10;
    pub const MIC_POSITION: usize = 11;
    pub const OUTPUT: usize = 12;
    pub const COUNT: usize = 13;
}
use params as P;
const PLACES: Places = Places { speaker: P::SPEAKER, output: P::OUTPUT, count: P::COUNT };

pub type OscairnScoopedCombo = MonoAmp<Oscairn>;
pub type YamahaUsCombo = MonoAmp<Yamaha>;

pub struct Oscairn {
    rate: f64,
    tone: Cascade<6>,
    drive: Drive,
}
impl Voice for Oscairn {
    type Speakers = Neutral;
    const PLACES: Places = PLACES;
    /// Unity with Volume at 5, the cuts at 0 and Output Level at 100.
    const OUTPUT: f64 = 1.6129;
    fn new(rate: f64) -> Self {
        Oscairn { rate, tone: Cascade::new(rate), drive: Drive::new() }
    }
    fn set(&mut self, p: &[f32], _n: i32, now: bool) {
        let rate = self.rate;
        let volume = 4.0 * knob(p, P::VOLUME) * knob(p, P::VOLUME) * if step(p, P::BOOST, 1) == 1 { 4.0 } else { 1.0 };
        let balance = 12.0 * (2.0 * knob(p, P::BALANCE) - 1.0);
        let hz = 200.0 * math::powf(8.0, knob(p, P::MID_SWEEP));
        let q = 2.0 * math::powf(0.15, knob(p, P::MID_WIDTH));
        let sections = [
            scaled(high_pass1(10.0 * math::powf(50.0, knob(p, P::LOW_CUT)), rate), volume),
            taken(|b| eq::peaking(b, rate, hz, -24.0 * knob(p, P::MID_CUT), q, false)),
            taken(|b| eq::first_order_shelf_at(b, 3000.0, -18.0 * knob(p, P::HIGH_CUT), true, rate)),
            taken(|b| eq::first_order_shelf_at(b, 300.0, -balance, false, rate)),
            taken(|b| eq::first_order_shelf_at(b, 1200.0, balance, true, rate)),
            taken(|b| eq::first_order_shelf_at(b, 2500.0, 9.0 * knob(p, P::PRESENCE), true, rate)),
        ];
        self.tone.set(sections, false, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.tone.step();
        // Clean to near full scale, then round.
        self.drive.run(self.tone.run(0, x) as f32, |x| x / math::sqrtf(1.0 + x * x)) as f64
    }
}

/// The measured combo's power stage and presence loop, and its fixed level.
struct Power {
    /// What the driving signal is raised by at Volume 5.
    gain: f64,
    bias: f64,
    /// Where a half starts to charge, by what share of the excess squared a frame, and how much leaks away.
    threshold: f64,
    charge: f64,
    leak: f64,
    /// The second half's charging next to the first's.
    uneven: f64,
    limit: f64,
}
const POWER: Power = Power { gain: 6.697, bias: -0.000136, threshold: -0.0084, charge: 0.000886, leak: 0.0021018, uneven: 0.07526, limit: 18.963 };
/// One half's transfer: its output at these inputs.
const HALF_AT: [f64; 17] = [-0.5, -0.3, -0.2, -0.15, -0.1, -0.05, 0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.7, 1.0];
const HALF: [f64; 17] =
    [0.0, 0.04014, 0.04027, 0.04036, 0.04819, 0.06549, 0.09061, 0.12297, 0.16028, 0.20175, 0.24134, 0.26016, 0.27871, 0.29756, 0.30487, 0.30617, 0.30623];

/// Knob positions the shelves below were measured at.
const AT: [f64; 9] = [0.0, 0.12, 0.25, 0.37, 0.5, 0.62, 0.75, 0.87, 1.0];
const HIGH_ZERO: f64 = 17504.0;
const HIGH_POLE: [f64; 9] = [17504.0, 14960.0, 12619.0, 9789.0, 6599.0, 4312.0, 2642.0, 1661.0, 1001.0];
const MID_AT: [f64; 9] = [200.8, 273.6, 352.4, 425.5, 504.9, 749.6, 1014.6, 1259.6, 1524.8];
/// Two zeros and two poles; they meet at the middle, where the control does nothing. Below it the lows keep their
/// level, above it the highs.
const BALANCE: [[f64; 9]; 4] = [
    [793.5, 566.0, 358.2, 270.0, 200.0, 55.13, 31.84, 16.885, 7.933],
    [17823.0, 7806.0, 3149.0, 2611.0, 2000.0, 481.7, 358.05, 369.7, 372.9],
    [99.9, 138.1, 179.3, 188.25, 200.0, 119.07, 159.26, 217.4, 369.4],
    [999.6, 1122.0, 1252.7, 1616.5, 2000.0, 747.8, 901.5, 1778.5, 2738.8],
];
const PRESENCE_ZERO: [f64; 9] = [61.39, 79.86, 108.99, 145.72, 198.1, 253.8, 310.36, 344.95, 357.13];
const PRESENCE_POLE: [f64; 9] = [69.40, 93.61, 135.19, 195.16, 299.1, 443.65, 644.85, 809.55, 879.53];

/// The measured combo. On quiet noise the residual is 25 to 45 dB down whatever the controls. The power stage driven
/// hard is a likeness: 24 dB down at Volume 6 with full-scale noise, 6 dB down at Volume 10, less with Gain Boost, and
/// a loud low note (55 Hz) is at most 12 dB down.
pub struct Yamaha {
    rate: f64,
    tone: Cascade<7>,
    /// The loop: how much of the stage's low-passed output is fed back, and the low-pass.
    feedback: Ramp,
    pole: Ramp,
    fed: f64,
    charged: [f64; 2],
    changed: f64,
    /// What the stage puts out in silence, taken off.
    rest: f64,
    after: Cascade<1>,
}

fn half(x: f64) -> f64 {
    let (mut i, last) = (0, HALF_AT.len() - 1);
    if x <= HALF_AT[0] {
        return HALF[0];
    }
    if x >= HALF_AT[last] {
        return HALF[last];
    }
    while x >= HALF_AT[i + 1] {
        i += 1;
    }
    HALF[i] + (HALF[i + 1] - HALF[i]) * (x - HALF_AT[i]) / (HALF_AT[i + 1] - HALF_AT[i])
}

impl Yamaha {
    fn sections(p: &[f32]) -> [Section; 7] {
        let boost = step(p, P::BOOST, 1) == 1;
        let low = knob(p, P::LOW_CUT);
        let low_pole = if low < 0.5 { 5.0 + 490.0 * low } else { 250.0 + 1500.0 * (low - 0.5) };
        let mid = knob(p, P::MID_CUT);
        let width = knob(p, P::MID_WIDTH);
        let [z1, z2, p1, p2] = BALANCE.map(|row| interp(&AT, &row, knob(p, P::BALANCE)));
        let balance = if knob(p, P::BALANCE) > 0.5 { z1 * z2 / (p1 * p2) } else { 1.0 };
        [
            // The gain is negative: the combo inverts.
            scaled(roots([0.0, 0.0], [17.4545, 17.4545]), -POWER.gain * taper(knob(p, P::VOLUME)) / taper(0.5)),
            if boost { scaled(roots([17.23, 88.048], [12.039, 186.61]), 7.1177) } else { UNITY },
            // Boosted, the high cut also darkens what is before it; measured with the cut at 0 and 5.
            joined(first_order(16920.0, 11959.0), if boost { swept(&[0.0, 0.5], &[15913.0; 2], &[15913.0, 7203.8], knob(p, P::HIGH_CUT)) } else { UNITY }),
            scaled(first_order(5.0, low_pole), 5.0 / low_pole),
            swept(&AT, &[HIGH_ZERO; 9], &HIGH_POLE, knob(p, P::HIGH_CUT)),
            notch(
                interp(&AT, &MID_AT, knob(p, P::MID_SWEEP)),
                interp(&[0.0, 0.5, 1.0], &[1.0, 5.05, 12.18], width),
                interp(&[0.0, 0.5, 1.0], &[0.0, 0.684, 0.9746], mid),
            ),
            scaled(roots([z1, z2], [p1, p2]), balance),
        ]
    }
}

impl Voice for Yamaha {
    type Speakers = Measured;
    const PLACES: Places = PLACES;
    /// Taken at Output Level 80.
    const OUTPUT: f64 = (127.0 * 127.0) / (80.0 * 80.0);
    fn new(rate: f64) -> Self {
        let mut after = Cascade::new(rate);
        after.set([moved(first_order(0.0, 11.641), rate)], false, true);
        // The halves' charge in silence, small next to the threshold.
        let charge = |bias: f64, share: f64| POWER.charge * share / POWER.leak * (bias - POWER.threshold) * (bias - POWER.threshold);
        let charged = [charge(POWER.bias, 1.0), charge(-POWER.bias, POWER.uneven)];
        let rest = half(POWER.bias - charged[0]) - half(-POWER.bias - charged[1]);
        Yamaha { rate, tone: Cascade::new(rate), feedback: Ramp::default(), pole: Ramp::default(), fed: 0.0, charged, changed: 0.0, rest, after }
    }
    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        self.tone.set(Self::sections(p).map(|s| moved(s, self.rate)), false, now);
        let v = knob(p, P::PRESENCE);
        let (zero, pole) = (interp(&AT, &PRESENCE_ZERO, v), interp(&AT, &PRESENCE_POLE, v));
        self.feedback.to(pole / zero - 1.0, n, now);
        self.pole.to(1.0 - math::exp(-2.0 * PI * zero / self.rate), n, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.tone.step();
        let u = self.tone.run(0, x);
        let (feedback, pole) = (self.feedback.next(), self.pole.next());
        let e = (u * (1.0 + feedback) - feedback * self.fed + POWER.bias).clamp(-POWER.limit, POWER.limit);
        let per = DESIGN_RATE / self.rate;
        let grids = [e - self.charged[0], -e - self.charged[1]];
        self.changed = 0.0;
        for (i, share) in [(0, 1.0), (1, POWER.uneven)] {
            let over = (grids[i] - POWER.threshold).max(0.0);
            let d = per * (POWER.charge * share * over * over - POWER.leak * self.charged[i]);
            self.charged[i] += d;
            self.changed = self.changed.max(d.abs());
        }
        let y = half(grids[0]) - half(grids[1]) - self.rest;
        self.fed += pole * (y - self.fed);
        self.after.step();
        self.after.run(0, y)
    }
    fn still(&self) -> bool {
        self.changed < 1e-10
    }
}
