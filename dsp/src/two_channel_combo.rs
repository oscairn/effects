// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Two-Channel Combo type (Amp parameter set 6): the neutral [`OscairnTwoChannelCombo`] and
//! the measured [`YamahaBritishCombo`].
//!
//! A combo with a normal and a brilliant channel, each with its volume and both always heard. In Top Boost mode the
//! brilliant channel gains a bass and a treble control; a cut control takes the highs off both.
use crate::cabinet::{Measured, Neutral};
use crate::eq::{self, DESIGN_RATE};
use crate::hall::interp;
use crate::math::{self, PI};
use crate::mono_amp::{cubic, knob, roots, step, taper, MonoAmp, Places, Voice};
use crate::oversample::Drive;
use crate::sections::{bilinear, first_order, high_pass1, joined, moved, scaled, taken, tone_circuit, Cascade, Section, UNITY};

/// Parameter indices within Amp parameter set 6.
pub mod params {
    pub const MODE: usize = 0;
    pub const NORMAL: usize = 1;
    pub const BRILLIANT: usize = 2;
    pub const BASS: usize = 3;
    pub const TREBLE: usize = 4;
    pub const CUT: usize = 5;
    pub const SPEAKER: usize = 6;
    pub const SPEAKER_AIR: usize = 7;
    pub const MIC_POSITION: usize = 8;
    pub const OUTPUT: usize = 9;
    pub const COUNT: usize = 10;
}
use params as P;
const PLACES: Places = Places { speaker: P::SPEAKER, output: P::OUTPUT, count: P::COUNT };

pub type OscairnTwoChannelCombo = MonoAmp<Oscairn>;
pub type YamahaBritishCombo = MonoAmp<Yamaha>;

pub struct Oscairn {
    rate: f64,
    normal: Cascade<1>,
    brilliant: Cascade<3>,
    cut: Cascade<1>,
    drive: Drive,
}
impl Voice for Oscairn {
    type Speakers = Neutral;
    const PLACES: Places = PLACES;
    /// Unity in the mids with one volume at 5, the other at 0 and Output Level at 100.
    const OUTPUT: f64 = 1.6129;
    fn new(rate: f64) -> Self {
        Oscairn { rate, normal: Cascade::new(rate), brilliant: Cascade::new(rate), cut: Cascade::new(rate), drive: Drive::new() }
    }
    fn set(&mut self, p: &[f32], _n: i32, now: bool) {
        let rate = self.rate;
        let volume = |i: usize| 4.0 * knob(p, i) * knob(p, i);
        let boosted = step(p, P::MODE, 1) == 1;
        let db = |i: usize| if boosted { 12.0 * (2.0 * knob(p, i) - 1.0) } else { 0.0 };
        self.normal.set([scaled(UNITY, volume(P::NORMAL))], false, now);
        let brilliant = [
            scaled(high_pass1(300.0, rate), volume(P::BRILLIANT) * if boosted { 2.0 } else { 1.0 }),
            taken(|b| eq::first_order_shelf_at(b, 400.0, db(P::BASS), false, rate)),
            taken(|b| eq::first_order_shelf_at(b, 2000.0, db(P::TREBLE), true, rate)),
        ];
        self.brilliant.set(brilliant, false, now);
        self.cut.set([taken(|b| eq::lowpass1(b, rate, 18000.0 * math::powf(0.08, knob(p, P::CUT))))], false, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.normal.step();
        self.brilliant.step();
        self.cut.step();
        let y = self.normal.run(0, x) + self.brilliant.run(0, x);
        self.cut.run(0, self.drive.run(y as f32, |x| x / math::sqrtf(1.0 + x * x)) as f64)
    }
}

/// Bright mode: each volume pot behind a coupling capacitor (its corner with the pot, in Hz), the two wipers mixed
/// through equal resistors into a light load. So one volume at rest loads the other, and the highs of both ride on
/// where both stand. Pots and load are next to the mixing resistor.
const COUPLED: [f64; 2] = [6.246, 579.1];
const POT: f64 = 2.204;
const LOAD: f64 = 0.0584;
const MIXER: f64 = 66.92;
/// How far the pots are from the common taper.
const AT: [f64; 12] = [0.0, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
const TAPER: [f64; 12] = [0.983, 0.983, 1.02, 1.012, 1.009, 1.006, 1.0, 0.993, 0.984, 0.974, 0.964, 0.956];
/// The normal channel's gain at 5 in Top Boost mode.
const CHANNEL: f64 = 4.571;
/// The normal channel in Top Boost mode, next to that.
const NORMAL_BOOST: f64 = 1.635;

/// Top Boost: the brilliant pot's bright network, the tone network in ohms and farads, its bass pot's resistance and
/// its fixed resistance over the Bass knob (the last tenth of the knob lifts the latter off), and its filters.
const BRIGHT_HZ: f64 = 3187.0;
const BRIGHT_LOAD: f64 = 0.232;
const R_TREBLE: f64 = 7.0217e6;
const R_SLOPE: f64 = 682_050.0;
const C: [f64; 3] = [6.8062e-12, 4.0433e-9, 3.3827e-9];
const BASS_AT: [f64; 12] = [0.0, 0.05, 0.12, 0.25, 0.5, 0.75, 0.8, 0.85, 0.9, 0.95, 0.99, 1.0];
const R_BASS: [f64; 12] = [2568.0, 8665.0, 37884.0, 182_000.0, 981_620.0, 2.968e6, 3.522e6, 4.257e6, 5.138e6, 5.817e6, 6.603e6, 6.866e6];
const R_FIXED: [f64; 12] = [64188.0, 64188.0, 64188.0, 64188.0, 64188.0, 64188.0, 64188.0, 64188.0, 64188.0, 60819.0, 48153.0, 1799.5];
/// Its gain into the clipper; the boost inverts.
const BOOST: f64 = -20.98;

/// The clipper's bias, and its output when saturated, at Output Level 80.
const BIAS: f64 = -0.01656;
const SATURATED: f64 = 0.173907;

/// The Cut control's zero and pole; a little resistance is left at the end of the pot.
fn cut(v: f64) -> (f64, f64) {
    let zero = 0.007377 * taper(1.0 - v);
    (1.0 / (zero + 0.0000504 * math::powf(v, 8.0)), 1.0 / (zero + 0.001998))
}

/// Bright mode's mixer: from the input through each channel, at 44.1 kHz.
fn mixer(volumes: [f64; 2]) -> [Section; 2] {
    let pots = volumes.map(|v| taper(v) * interp(&AT, &TAPER, v));
    // Each wiper's conductance into the mix is (s + its corner) / its polynomial here.
    let d = [0, 1].map(|i| [(1.0 + POT * pots[i]) * COUPLED[i], 1.0 + POT * pots[i] * (1.0 - pots[i])]);
    let times = |a: [f64; 2], b: [f64; 2]| [a[0] * b[0], a[0] * b[1] + a[1] * b[0], a[1] * b[1]];
    let (one, two, both) = (times([COUPLED[0], 1.0], d[1]), times([COUPLED[1], 1.0], d[0]), times(d[0], d[1]));
    let k = DESIGN_RATE / PI;
    let under = [0, 1, 2].map(|i| one[i] + two[i] + LOAD * both[i]);
    let under = [under[0], k * under[1], k * k * under[2]];
    [0, 1].map(|i| {
        let through = k * MIXER * pots[i];
        bilinear([0.0, through * d[1 - i][0], k * through * d[1 - i][1]], under)
    })
}

/// The measured combo. On noise the residual is 27 to 45 dB down in Bright mode, up to full scale. In Top Boost it is
/// 20 to 48 dB down on quiet noise, and a likeness with the brilliant channel driven hard: 24 dB down at 3.6 with
/// full-scale noise, 7 at 10.
pub struct Yamaha {
    rate: f64,
    normal: Cascade<1>,
    brilliant: Cascade<6>,
    both: Cascade<2>,
}
impl Voice for Yamaha {
    type Speakers = Measured;
    const PLACES: Places = PLACES;
    const OUTPUT: f64 = SATURATED * (127.0 * 127.0) / (80.0 * 80.0);
    fn new(rate: f64) -> Self {
        Yamaha { rate, normal: Cascade::new(rate), brilliant: Cascade::new(rate), both: Cascade::new(rate) }
    }
    fn set(&mut self, p: &[f32], _n: i32, now: bool) {
        let boosted = step(p, P::MODE, 1) == 1;
        let (normal, brilliant) = (knob(p, P::NORMAL), knob(p, P::BRILLIANT));
        let [bright_normal, bright_brilliant] = mixer([normal, brilliant]);
        let first = if boosted { scaled(first_order(0.0, 6.54), NORMAL_BOOST * CHANNEL * taper(normal) / taper(0.5)) } else { bright_normal };
        self.normal.set([moved(first, self.rate)], false, now);
        let sections: [Section; 6] = if boosted {
            let a = taper(brilliant);
            let zero = BRIGHT_HZ / (1.0 - a).max(1e-6);
            let bass = knob(p, P::BASS);
            let resistances = [R_TREBLE, interp(&BASS_AT, &R_BASS, bass), interp(&BASS_AT, &R_FIXED, bass), R_SLOPE];
            let [t1, t2] = tone_circuit(resistances, C, taper(knob(p, P::TREBLE)));
            // This path was taken whole, with the filters both channels share and the cut at 5: those come out here.
            let (zero_5, pole_5) = cut(0.5);
            [
                scaled(first_order(zero, zero * (1.0 + BRIGHT_LOAD) / (a + BRIGHT_LOAD)), a * BOOST),
                t1,
                t2,
                roots([1023.1, 16747.0], [672.77, 9912.4]),
                roots([0.0, pole_5], [15.112, zero_5]),
                roots([10.43, 12701.0], [291.6, 17021.0]),
            ]
        } else {
            [bright_brilliant, UNITY, UNITY, UNITY, UNITY, UNITY]
        };
        self.brilliant.set(sections.map(|s| moved(s, self.rate)), false, now);
        let (zero, pole) = cut(knob(p, P::CUT));
        let both = [joined(first_order(0.0, 10.43), first_order(17021.0, 12701.0)), first_order(zero, pole)];
        self.both.set(both.map(|s| moved(s, self.rate)), false, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.normal.step();
        self.brilliant.step();
        self.both.step();
        let u = self.both.run(0, self.normal.run(0, x) + self.brilliant.run(0, x));
        cubic(u + BIAS) - cubic(BIAS)
    }
}
