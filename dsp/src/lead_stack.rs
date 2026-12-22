// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Lead Stack type (Amp parameter set 7): the neutral [`OscairnLeadStack`] and the measured
//! [`YamahaBritishLead`].
//!
//! A high-gain amplifier: a preamp of one of three characters, bass, middle and treble with a tone shift, a master
//! volume, and a power stage with a presence control.
use crate::cabinet::{Measured, Neutral};
use crate::eq;
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::mono_amp::{cubic, knob, roots, step, taper, MonoAmp, Places, Tube, TubeState, Voice};
use crate::oversample::Drive;
use crate::sections::{first_order, high_pass1, joined, moved, scaled, taken, tone_circuit, Cascade};

/// Parameter indices within Amp parameter set 7.
pub mod params {
    pub const CHARACTER: usize = 0;
    pub const PREAMP: usize = 1;
    pub const TONE_SHIFT: usize = 2;
    pub const BASS: usize = 3;
    pub const MIDDLE: usize = 4;
    pub const TREBLE: usize = 5;
    pub const PRESENCE: usize = 6;
    pub const MASTER: usize = 7;
    pub const SPEAKER: usize = 8;
    pub const SPEAKER_AIR: usize = 9;
    pub const MIC_POSITION: usize = 10;
    pub const OUTPUT: usize = 11;
    pub const COUNT: usize = 12;
}
use params as P;
const PLACES: Places = Places { speaker: P::SPEAKER, output: P::OUTPUT, count: P::COUNT };

pub type OscairnLeadStack = MonoAmp<Oscairn>;
pub type YamahaBritishLead = MonoAmp<Yamaha>;

pub struct Oscairn {
    rate: f64,
    before: Cascade<2>,
    preamp: Drive,
    tone: Cascade<4>,
    power: Drive,
}
impl Voice for Oscairn {
    type Speakers = Neutral;
    const PLACES: Places = PLACES;
    const OUTPUT: f64 = 0.5;
    fn new(rate: f64) -> Self {
        Oscairn { rate, before: Cascade::new(rate), preamp: Drive::new(), tone: Cascade::new(rate), power: Drive::new() }
    }
    fn set(&mut self, p: &[f32], _n: i32, now: bool) {
        let rate = self.rate;
        // Each character has 14 dB more gain than the last.
        let gain = 10.0 * math::powf(5.0, step(p, P::CHARACTER, 2) as f64) * knob(p, P::PREAMP) * knob(p, P::PREAMP);
        // Loose lets the lows into the clipper, Tight keeps them out.
        let low = [120.0, 40.0, 350.0][step(p, P::TONE_SHIFT, 2)];
        self.before.set([scaled(high_pass1(low, rate), gain), taken(|b| eq::first_order_shelf_at(b, 1500.0, 6.0, true, rate))], false, now);
        let db = |i: usize| 12.0 * (2.0 * knob(p, i) - 1.0);
        let master = knob(p, P::MASTER);
        let tone = [
            scaled(taken(|b| eq::first_order_shelf_at(b, 200.0, db(P::BASS), false, rate)), 4.0 * master * master),
            taken(|b| eq::peaking(b, rate, 650.0, db(P::MIDDLE), 0.8, false)),
            taken(|b| eq::first_order_shelf_at(b, 2200.0, db(P::TREBLE), true, rate)),
            taken(|b| eq::first_order_shelf_at(b, 3500.0, 9.0 * knob(p, P::PRESENCE), true, rate)),
        ];
        self.tone.set(tone, false, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.before.step();
        self.tone.step();
        let round = |x: f32| x / math::sqrtf(1.0 + x * x);
        let y = self.preamp.run(self.before.run(0, x) as f32, round);
        self.power.run(self.tone.run(0, y as f64) as f32, round) as f64
    }
}

/// Positions of the Preamp knob.
const AT: [f64; 11] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
/// The first character's Preamp pot: how far its gain is from the taper, then two zeros and two poles.
const CRUNCH: [[f64; 11]; 5] = [
    [1.0085, 1.0085, 1.0044, 1.0, 0.9975, 0.996, 0.9976, 1.0004, 1.0013, 0.9919, 0.9872],
    [169.19, 169.19, 175.98, 170.0, 172.45, 177.51, 187.77, 207.8, 245.47, 321.02, 334.13],
    [6073.9, 6073.9, 6076.7, 6080.0, 6081.0, 6078.4, 6083.3, 6095.4, 6110.1, 6082.1, 6068.2],
    [176.03, 176.03, 180.92, 170.0, 164.64, 157.98, 151.53, 147.92, 149.82, 164.78, 168.26],
    [10232.0, 10232.0, 8352.0, 6080.0, 4245.6, 3022.0, 2260.8, 1794.4, 1514.3, 1345.8, 1047.4],
];
/// The other two's: the zero, then the gain next to the taper and the pole.
const HOT_ZERO: [f64; 2] = [3783.0, 3200.0];
const HOT: [[[f64; 11]; 2]; 2] = [
    [
        [1.039, 1.039, 1.029, 1.0, 0.957, 0.912, 0.87, 0.831, 0.815, 0.849, 0.911],
        [6961.0, 6961.0, 5436.0, 3783.0, 2515.0, 1687.0, 1170.0, 838.0, 601.0, 415.0, 318.0],
    ],
    [
        [1.034, 1.034, 1.021, 1.0, 0.965, 0.945, 0.925, 0.9, 0.88, 0.87, 0.85],
        [4664.0, 4664.0, 4025.0, 3200.0, 2329.0, 1800.0, 1350.0, 1050.0, 760.0, 520.0, 384.0],
    ],
];

/// A character's stages: into its first tube (the hotter two only) and into the second, the gains, and the master's.
struct Character {
    gain: [f64; 2],
    before: [([f64; 2], [f64; 2]); 2],
    first: Option<Tube>,
    between: [([f64; 2], [f64; 2]); 2],
    second: Tube,
    master: f64,
}
const NONE: f64 = f64::INFINITY;
const CHARACTERS: [Character; 3] = [
    Character {
        gain: [1.0, 1.2396],
        before: [([0.0, NONE], [17.277, NONE]), ([NONE, NONE], [NONE, NONE])],
        first: None,
        between: [([0.0, 127.28], [17.59, 331.89]), ([708.72, 20509.6], [7206.27, 6952.0])],
        second: Tube { bias: 0.0229, threshold: -0.28583, charge: 0.00342, leak: 0.00407, limit: 11.6 },
        master: 5.4819,
    },
    Character {
        gain: [0.50389, 2.4604],
        before: [([0.0, 82.267], [38.951, 4168.2]), ([18711.6, NONE], [4171.4, NONE])],
        first: Some(Tube { bias: 0.029263, threshold: -0.05035, charge: 0.00049819, leak: 0.00066969, limit: 26.81 }),
        between: [([0.0, 21.558], [0.49286, 44.011]), ([18711.6, NONE], [6121.7, NONE])],
        second: Tube { bias: 0.085636, threshold: -0.073462, charge: 0.0086845, leak: 0.018005, limit: 20.77 },
        master: 5.646,
    },
    Character {
        gain: [51.176, 3.9313],
        before: [([0.0, 742.44], [2983.7, 508.5]), ([9000.0, NONE], [3459.9, 3445.7])],
        first: Some(Tube { bias: 0.50588, threshold: 0.021657, charge: 0.3, leak: 0.24997, limit: 97.23 }),
        between: [([0.0, 7.4271], [0.051179, 22.891]), ([9000.0, NONE], [24599.0, 821.58])],
        second: Tube { bias: 0.14514, threshold: 0.36463, charge: 0.3, leak: 0.14296, limit: 6.307 },
        master: 5.7035,
    },
];

/// The tone network in ohms and farads. Tone Shift (Normal, Loose, Tight) changes the slope resistor and the
/// capacitors, so it also changes what the three controls do. Then the bass pot's resistance over its knob.
const R_TREBLE: f64 = 1.0186e9;
const R_MIDDLE: f64 = 21422.0;
const R_MIDDLE_END: [f64; 3] = [509.0, 559.0, 121.7];
const R_SLOPE: [f64; 3] = [32997.0, 110_517.0, 74199.0];
const C: [[f64; 3]; 3] = [[1.02633e-13, 15.0299e-9, 21.9667e-9], [1.15868e-13, 147.637e-9, 19.9514e-9], [2.34711e-13, 171.446e-9, 91.4176e-9]];
const BASS_AT: [f64; 8] = [0.0, 0.05, 0.12, 0.2, 0.3, 0.5, 0.75, 1.0];
const R_BASS: [f64; 8] = [20815.0, 13487.0, 18765.0, 33229.0, 66633.0, 199_425.0, 556_290.0, 1_220_417.0];
const TONE_LEVEL: f64 = 0.7013;

/// The presence control, a shelf in the power stage's feedback.
const PRESENCE_AT: [f64; 9] = [0.0, 0.12, 0.25, 0.37, 0.5, 0.62, 0.75, 0.87, 1.0];
const PRESENCE_ZERO: [f64; 9] = [65.0, 81.0, 110.5, 147.1, 201.5, 259.2, 318.6, 354.8, 368.0];
const PRESENCE_POLE: [f64; 9] = [75.0, 97.3, 141.8, 207.9, 328.0, 507.5, 785.2, 1039.5, 1157.3];

/// The power stage's bias, and its output when saturated, at Output Level 80.
const BIAS: f64 = 0.01415;
const SATURATED: f64 = -0.3892;

/// The measured stack. The first character's residual on noise is 27 to 36 dB down in ordinary use and 15 to 27 with
/// full-scale noise. The other two are likenesses: 14 to 25 dB down on quiet noise, 4 to 12 with full-scale noise.
pub struct Yamaha {
    rate: f64,
    pot: Cascade<3>,
    first: Option<TubeState>,
    between: Cascade<2>,
    second: TubeState,
    character: Option<usize>,
    /// The tubes fade over when the character changes.
    fade: Ramp,
    was: (Option<TubeState>, TubeState),
    tone: Cascade<4>,
    feedback: Ramp,
    pole: Ramp,
    fed: f64,
    after: Cascade<1>,
}

impl Voice for Yamaha {
    type Speakers = Measured;
    const PLACES: Places = PLACES;
    const OUTPUT: f64 = SATURATED * (127.0 * 127.0) / (80.0 * 80.0);
    fn new(rate: f64) -> Self {
        let second = TubeState::new(CHARACTERS[0].second, rate);
        let mut after = Cascade::new(rate);
        after.set([moved(first_order(0.0, 2.5076), rate)], false, true);
        Yamaha {
            rate,
            pot: Cascade::new(rate),
            first: None,
            between: Cascade::new(rate),
            second,
            character: None,
            fade: Ramp::default(),
            was: (None, second),
            tone: Cascade::new(rate),
            feedback: Ramp::default(),
            pole: Ramp::default(),
            fed: 0.0,
            after,
        }
    }
    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let which = step(p, P::CHARACTER, 2);
        let c = &CHARACTERS[which];
        // Another character's filters are others: theirs start from silence.
        let fresh = self.character != Some(which);
        if fresh {
            self.was = (self.first, self.second);
            self.first = c.first.map(|t| TubeState::new(t, self.rate));
            self.second = TubeState::new(c.second, self.rate);
            self.fade.to(1.0, n, true);
            self.fade.to(0.0, n, now);
            self.character = Some(which);
        }
        let v = knob(p, P::PREAMP);
        let pot = if which == 0 {
            let [g, z1, z2, p1, p2] = CRUNCH.map(|row| interp(&AT, &row, v));
            scaled(roots([z1, z2], [p1, p2]), g)
        } else {
            let [g, pole] = HOT[which - 1].map(|row| interp(&AT, &row, v));
            scaled(first_order(HOT_ZERO[which - 1], pole), g)
        };
        let section = |&(zeros, poles): &([f64; 2], [f64; 2])| roots(zeros, poles);
        let before = [scaled(pot, c.gain[0] * taper(v) / taper(0.3)), section(&c.before[0]), section(&c.before[1])];
        self.pot.set(before.map(|s| moved(s, self.rate)), fresh, now);
        let between = [scaled(section(&c.between[0]), c.gain[1]), section(&c.between[1])];
        self.between.set(between.map(|s| moved(s, self.rate)), fresh, now);

        let shift = step(p, P::TONE_SHIFT, 2);
        let middle = R_MIDDLE * math::powf(knob(p, P::MIDDLE), 0.9692) + R_MIDDLE_END[shift];
        let bass = math::exp(interp(&BASS_AT, &R_BASS.map(math::ln), knob(p, P::BASS)));
        let [t1, t2] = tone_circuit([R_TREBLE, bass, middle, R_SLOPE[shift]], C[shift], knob(p, P::TREBLE));
        let master = c.master * taper(knob(p, P::MASTER)) / taper(0.5);
        // At 0 the presence loop still lifts the highs a little; that is in what the preamp was measured with.
        let fixed = joined(first_order(47.552, 72.254), first_order(PRESENCE_POLE[0], PRESENCE_ZERO[0]));
        let tone = [scaled(t1, master * TONE_LEVEL), t2, fixed, first_order(0.0, 10.45)];
        self.tone.set(tone.map(|s| moved(s, self.rate)), false, now);

        let v = knob(p, P::PRESENCE);
        let (zero, pole) = (interp(&PRESENCE_AT, &PRESENCE_ZERO, v), interp(&PRESENCE_AT, &PRESENCE_POLE, v));
        self.feedback.to(pole / zero - 1.0, n, now);
        self.pole.to(1.0 - math::exp(-2.0 * PI * zero / self.rate), n, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.pot.step();
        self.between.step();
        self.tone.step();
        let u = self.pot.run(0, x);
        let fade = self.fade.next();
        let tubes = |tube: &mut Option<TubeState>| tube.as_mut().map_or(u, |t| t.run(u));
        let mut y = tubes(&mut self.first);
        if fade > 0.0 {
            y += fade * (tubes(&mut self.was.0) - y);
        }
        let u = self.between.run(0, y);
        let mut y = self.second.run(u);
        if fade > 0.0 {
            y += fade * (self.was.1.run(u) - y);
        }
        let (feedback, pole) = (self.feedback.next(), self.pole.next());
        let e = self.tone.run(0, y) * (1.0 + feedback) - feedback * self.fed;
        let y = cubic(e + BIAS) - cubic(BIAS);
        // Two thirds: the clipper's slope at rest is 1.5.
        self.fed += pole * (y / 1.5 - self.fed);
        self.after.step();
        self.after.run(0, y)
    }
    fn still(&self) -> bool {
        self.first.is_none_or(|t| t.still()) && self.second.still()
    }
}
