// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Booster type (Amp parameter set 16): the neutral [`OscairnBooster`] and the measured
//! [`YamahaMiniBooster`].
//!
//! Each side is itself plus an amount of its own lows or highs, taken out by a resonant four-pole filter.
use crate::eq::DESIGN_RATE;
use crate::hall::{interp, Ramp};
use crate::insert::{Insert, Inserted};
use crate::math::{self, PI};
use crate::mono_amp::step;
use crate::sections::{first_order, high_pass1, joined, moved, Cascade, Section, UNITY};

/// Parameter indices within Amp parameter set 16.
pub mod params {
    pub const HZ: usize = 0;
    pub const RESONANCE: usize = 1;
    pub const GAIN: usize = 2;
    pub const BAND: usize = 3;
    pub const TEXTURE: usize = 4;
    pub const INPUT: usize = 5;
    pub const OUTPUT: usize = 6;
    pub const COUNT: usize = 7;
}
use params as P;

pub type OscairnBooster = Inserted<Booster<true>>;
pub type YamahaMiniBooster = Inserted<Booster<false>>;

/// The measured feedback over Resonance, in percent. From 71% the reference sounds on its own; this model only rings.
const RESONANCE: [f64; 11] = [0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 65.0, 69.0, 70.0, 100.0];
const FEEDBACK: [f64; 11] = [0.18, 0.2, 0.261, 0.366, 0.613, 1.213, 2.266, 3.358, 3.821, 3.956, 3.97];

/// How the filter follows the printed frequency (Hz): its corner over that one's, its level, and for the highs the
/// corner of a high-pass on the way.
const AT: [f64; 7] = [56.4, 158.9, 447.7, 632.5, 1261.9, 3556.6, 10023.7];
const LOWS: ([f64; 7], [f64; 7]) = ([1.1, 1.0896, 1.0591, 1.0599, 1.0538, 1.0635, 1.1161], [0.7, 1.003, 1.202, 1.236, 1.297, 1.33, 1.336]);
const HIGHS: ([f64; 7], [f64; 7]) = ([0.97, 1.0165, 1.0158, 1.0074, 1.024, 1.0527, 1.08], [1.286, 1.295, 1.291, 1.277, 1.275, 1.287, 1.287]);
const HIGHS_CUT: [f64; 7] = [20.0, 38.0, 60.0, 83.0, 101.0, 158.0, 200.0];
/// Each Texture's corner and level over the middle one's and what it adds to the feedback, for the lows and the
/// highs.
const TEXTURE: [[[f64; 3]; 2]; 3] = [[[1.063, 0.998, 0.0315], [1.067, 0.9535, -0.0103]], [[1.0, 1.0, 0.0]; 2], [[0.933, 1.067, 0.0696], [0.923, 1.008, 0.013]]];

/// Four first-order filters around one feedback, trapezoidal.
#[derive(Clone, Copy, Default)]
struct Ladder {
    s: [f64; 4],
}

impl Ladder {
    #[inline]
    fn run(&mut self, x: f64, g: f64, k: f64, highs: bool) -> f64 {
        // Each stage is `through * input + from its state`.
        let through = if highs { 1.0 / (1.0 + g) } else { g / (1.0 + g) };
        let own = if highs { -1.0 } else { 1.0 } / (1.0 + g);
        let mut free = 0.0;
        for s in self.s {
            free = through * free + own * s;
        }
        let whole = through * through * through * through;
        let mut v = x - k * (whole * x + free) / (1.0 + k * whole);
        for s in &mut self.s {
            let low = (g * v + *s) / (1.0 + g);
            *s = 2.0 * low - *s;
            v = if highs { v - low } else { low };
        }
        v
    }
}

pub struct Booster<const NEUTRAL: bool> {
    rate: f64,
    ladders: [Ladder; 2],
    highs: bool,
    /// The band fades out before the other takes its place.
    want: bool,
    there: Ramp,
    frames: i32,
    corner: Ramp,
    feedback: Ramp,
    amount: Ramp,
    cut: Cascade<1>,
    design: Section,
    input: Ramp,
    output: Ramp,
}

impl<const NEUTRAL: bool> Insert for Booster<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        Booster {
            rate,
            ladders: [Ladder::default(); 2],
            highs: false,
            want: false,
            there: Ramp::default(),
            frames: 1,
            corner: Ramp::default(),
            feedback: Ramp::default(),
            amount: Ramp::default(),
            cut: Cascade::new(rate),
            design: UNITY,
            input: Ramp::default(),
            output: Ramp::default(),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let db = |v: f64| math::powf(10.0, v / 20.0);
        let (hz, resonance) = (get(P::HZ, 20.0, 20000.0), get(P::RESONANCE, 0.0, 100.0));
        let amount = db(get(P::GAIN, 0.0, 20.0)) - 1.0;
        self.want = step(p, P::BAND, 1) == 1;
        self.frames = n;
        if now {
            self.highs = self.want;
        }
        self.there.to(if self.highs == self.want { 1.0 } else { 0.0 }, n, now);
        let texture = step(p, P::TEXTURE, 2);
        let nyquist = 0.49 * self.rate;
        let (over, level, feedback, cut) = if NEUTRAL {
            // The textures: wide, plain, and with a bump at the corner.
            let feedback = [0.0, 0.3, 0.9][texture] + 2.9 * resonance * resonance / 1e4;
            // The band keeps its level at every feedback.
            (1.0, 1.0 + feedback, feedback, high_pass1(10.0, self.rate))
        } else {
            let (table, low_cut) = if self.want {
                (&HIGHS, first_order(0.0, interp(&AT, &HIGHS_CUT, hz)))
            } else {
                (&LOWS, joined(first_order(0.0, 11.7), first_order(0.0, 18.1)))
            };
            let [corner, level, more] = TEXTURE[texture][self.want as usize];
            let feedback = (interp(&RESONANCE, &FEEDBACK, resonance) + more).min(3.97);
            (corner * interp(&AT, &table.0, hz), level * interp(&AT, &table.1, hz), feedback, moved(low_cut, self.rate))
        };
        // The measured corners are over the printed ones on the axis the bilinear transform bends, at 44.1 kHz.
        let bent = math::tan(PI * hz.min(0.49 * DESIGN_RATE) / DESIGN_RATE) * DESIGN_RATE / self.rate;
        let corner = if NEUTRAL { math::tan(PI * hz.min(nyquist) / self.rate) } else { over * bent };
        self.corner.to(corner, n, now);
        self.feedback.to(feedback, n, now);
        self.amount.to(amount * level, n, now);
        self.design = cut;
        if self.highs == self.want {
            self.cut.set([cut], false, now);
        }
        self.input.to(db(get(P::INPUT, -36.0, 24.0)), n, now);
        self.output.to(db(get(P::OUTPUT, -40.0, 20.0)), n, now);
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.cut.step();
        let (g, k, amount) = (self.corner.next(), self.feedback.next(), self.amount.next());
        let (input, output) = (self.input.next(), self.output.next());
        let there = self.there.next();
        if there == 0.0 && self.highs != self.want {
            self.highs = self.want;
            self.ladders = [Ladder::default(); 2];
            self.cut.set([self.design], true, true);
            self.there.to(1.0, self.frames, false);
        }
        let mut out = x;
        for (ch, (x, ladder)) in out.iter_mut().zip(&mut self.ladders).enumerate() {
            let v = input * *x;
            let band = self.cut.run(ch, ladder.run(v, g, k, self.highs));
            *x = output * (v + there * amount * band);
        }
        out
    }

    fn still(&self) -> bool {
        self.ladders.iter().flat_map(|l| l.s).all(|s| s.abs() < 1e-7)
    }
}
