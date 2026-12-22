// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lo-fi: a resonant low-pass, a sample hold and a coarse converter, then a coloured output filter and a dry/wet mix.
//!
//! [`YamahaLoFi`] follows laws fitted to renders of the reference at 44.1 kHz (see
//! `data/measurements/lofi-pitch-enhancer/README.md`): its Word Length does not round the signal but limits how far
//! the output may move per sample. [`OscairnLoFi`] is the neutral design on the same parameters: it rounds to a word
//! length and has plain filter shapes of its own.
use crate::eq::{first_order_shelf_at, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value, FADE_SECONDS};
use crate::sections::{bilinear, high_pass1, moved, scaled, second_order, taken, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const SAMPLE_RATE: usize = 0;
    pub const WORD_LENGTH: usize = 1;
    pub const OUTPUT_LEVEL: usize = 2;
    pub const CUTOFF: usize = 3;
    pub const FILTER_TYPE: usize = 4;
    pub const RESONANCE: usize = 5;
    pub const BIT_ASSIGN: usize = 6;
    pub const EMPHASIS: usize = 7;
    pub const MIX: usize = 8;
    pub const INPUT_MODE: usize = 9;
    pub const COUNT: usize = 10;
}

/// The slew limit's unit at 44.1 kHz, in full scale per sample.
const SLEW_UNIT: f64 = 7.59125e-5;
const WET_GAIN: f64 = 0.99785;
/// The dry signal's own gain, in every reference effect with an equal-power Mix here.
pub(crate) const DRY_GAIN: f64 = 0.99988;
/// The small gain that goes with each Bit Assign.
const BIT_GAIN: [f64; 7] = [1.0, 1.000214, 1.000275, 1.000214, 1.0, 0.995608, 0.992684];
/// Where the amplified signal clips ahead of the DC cut.
const CLIP: f64 = 1.05;
/// The pre-emphasis at 44.1 kHz, unity at DC.
const EMPHASIS: Section = [3.420293, -3.043753, 0.0, -0.62346, 0.0];
/// The output filters at 44.1 kHz, and the pole of the DC cut that follows each.
const FILTERS: [([Section; 2], f64); 6] = [
    ([UNITY, UNITY], 0.997131),
    ([[1.326585459, -0.870886108, 0.0, -0.546875, 0.0], [1.0, -1.984948, 0.985069379, -1.996094, 0.99621608]], 0.997131),
    ([[0.055122313, 0.110484298, 0.055122322, -1.679322, 0.791748476], UNITY], 0.965027),
    ([[0.016245829, 0.032491657, 0.016245829, -1.932128, 0.944701276], [1.0, -1.0, 0.0, -0.89209, 0.0]], 0.931213),
    ([[1.095722103, -0.91074668, 0.107691107, -1.140748, 0.507325152], [1.0, -0.930675, 0.0, -0.94458, 0.0]], 0.99292),
    ([[0.661803477, -0.557337137, 0.0, -0.885619, 0.0], [1.0, -1.862566, 0.867325566, -1.912232, 0.914185106]], 0.994873),
];

/// Equal-power gains (dry, wet) of a Mix from -63 (dry) to 63 (wet).
pub(crate) fn equal_power(mix: f64) -> (f64, f64) {
    let angle = 0.5 * PI * (mix + 63.0) / 126.0;
    (math::cos(angle), math::sin(angle))
}

/// The largest move per sample at 44.1 kHz for a Word Length, in [`SLEW_UNIT`]s: the unit steps get coarser towards
/// the top, and 127 is as good as none.
fn slew_steps(word: i64) -> f64 {
    const KNEES: [(i64, i64); 6] = [(47, 1), (63, 2), (79, 4), (95, 8), (111, 16), (126, 32)];
    if word >= 127 {
        return 32767.0;
    }
    let (mut n, mut from) = (15, 0);
    for (to, step) in KNEES {
        n += step * (word.min(to) - from).max(0);
        from = to;
    }
    n as f64
}

fn inverse(s: Section) -> Section {
    [1.0 / s[0], s[3] / s[0], s[4] / s[0], s[1] / s[0], s[2] / s[0]]
}

pub struct LoFi<const NEUTRAL: bool> {
    rate: f64,
    fade_len: i32,
    last: [f32; params::COUNT],
    low_pass: Cascade<1>,
    pre: Cascade<1>,
    de: Cascade<1>,
    colour: Cascade<2>,
    cut: Cascade<1>,
    /// Samples a held value lasts, and those left of the running one.
    hold: f64,
    left: f64,
    /// The slew limit per sample, or the neutral model's rounding step.
    grain: f64,
    held: [f64; 2],
    out: [f64; 2],
    mono: Ramp,
    gain: Ramp,
    dry: Ramp,
    wet: Ramp,
}

pub type YamahaLoFi = LoFi<false>;
pub type OscairnLoFi = LoFi<true>;

impl<const NEUTRAL: bool> LoFi<NEUTRAL> {
    /// A Filter Type's sections and the DC cut after them.
    fn colour(&self, kind: usize) -> ([Section; 2], Section) {
        let rate = self.rate;
        if !NEUTRAL {
            let (sections, pole) = FILTERS[kind];
            return (sections.map(|s| moved(s, rate)), moved([1.0, -1.0, 0.0, -pole, 0.0], rate));
        }
        let shelf = |hz, db, high| taken(|b| first_order_shelf_at(b, hz, db, high, rate));
        // The band-limited ones are raised to about the level of the rest.
        let sections = match kind {
            1 => [shelf(150.0, 6.0, false), UNITY],
            2 => [scaled(second_order(300.0, 0.7, true, rate), 2.0), second_order(3500.0, 0.9, false, rate)],
            3 => [scaled(second_order(450.0, 1.2, true, rate), 1.7), second_order(2800.0, 1.6, false, rate)],
            4 => [high_pass1(120.0, rate), shelf(4000.0, 4.0, true)],
            5 => [scaled(second_order(1800.0, 0.6, false, rate), 1.7), UNITY],
            _ => [UNITY, UNITY],
        };
        (sections, high_pass1(20.0, rate))
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..params::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let p = &self.last;
        // 44.1 kHz is every sample of the reference, so it holds nothing at any host rate.
        let hz = value(p[params::SAMPLE_RATE], 344.5, DESIGN_RATE, DESIGN_RATE);
        self.hold = if hz > DESIGN_RATE - 1.0 { 1.0 } else { (self.rate / hz).max(1.0) };
        // A whole number of samples stays whole through the parameter's rounding.
        let whole = math::floor(self.hold + 0.5);
        if (self.hold - whole).abs() < 1e-3 * whole {
            self.hold = whole;
        }
        let word = stepped(p[params::WORD_LENGTH], 1, 127, 100);
        let bit = stepped(p[params::BIT_ASSIGN], 0, 6, 0);
        self.grain = if !NEUTRAL {
            SLEW_UNIT * slew_steps(word) * (1i64 << bit) as f64 * DESIGN_RATE / self.rate
        } else if word >= 127 {
            0.0
        } else {
            // 3 to 16 bits, and one more per Bit Assign.
            math::powf(2.0, 1.0 - (3.0 + 13.0 * (word - 1) as f64 / 126.0 + bit as f64))
        };
        let k = math::tan(PI * value(p[params::CUTOFF], 63.0, 20000.0, 14000.0).min(0.49 * self.rate) / self.rate);
        let q = value(p[params::RESONANCE], 1.0, 12.0, 1.0);
        self.low_pass.set([bilinear([k * k, 0.0, 0.0], [k * k, k / q, 1.0])], false, now);
        let pre = if p[params::EMPHASIS] < 0.5 {
            UNITY
        } else if NEUTRAL {
            taken(|b| first_order_shelf_at(b, 2500.0, 10.0, true, self.rate))
        } else {
            moved(EMPHASIS, self.rate)
        };
        self.pre.set([pre], false, now);
        self.de.set([inverse(pre)], false, now);
        let (colour, cut) = self.colour(stepped(p[params::FILTER_TYPE], 0, 5, 0) as usize);
        let mut gain = math::powf(10.0, value(p[params::OUTPUT_LEVEL], -6.0, 36.0, 0.0) / 20.0);
        if !NEUTRAL {
            // The reference's gain is a whole number of 1/128.
            gain = math::floor(128.0 * gain) / 128.0 * WET_GAIN * BIT_GAIN[bit as usize];
        }
        self.colour.set(colour, false, now);
        self.cut.set([cut], false, now);
        let (dry, wet) = equal_power(value(p[params::MIX], -63.0, 63.0, 0.0));
        let n = self.fade_len;
        self.dry.to(if NEUTRAL { dry } else { DRY_GAIN * dry }, n, now);
        self.wet.to(wet, n, now);
        self.gain.to(gain, n, now);
        self.mono.to(if p[params::INPUT_MODE] < 0.5 { 1.0 } else { 0.0 }, n, now);
    }
}

impl<const NEUTRAL: bool> Kernel for LoFi<NEUTRAL> {
    const PARAMS: usize = params::COUNT;

    fn memory(_: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        LoFi {
            rate,
            fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1),
            last: [f32::NAN; params::COUNT],
            low_pass: Cascade::new(rate),
            pre: Cascade::new(rate),
            de: Cascade::new(rate),
            colour: Cascade::new(rate),
            cut: Cascade::new(rate),
            hold: 1.0,
            left: 0.0,
            grain: 0.0,
            held: [0.0; 2],
            out: [0.0; 2],
            mono: Ramp::default(),
            gain: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _: &mut [f32]) {
        self.left = 0.0;
        self.held = [0.0; 2];
        self.out = [0.0; 2];
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _: f64, _: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [input(*l), input(*r)];
            let (mono, gain, dry, wet) = (self.mono.next(), self.gain.next(), self.dry.next(), self.wet.next());
            for c in [&mut self.low_pass, &mut self.pre, &mut self.de, &mut self.cut] {
                c.step();
            }
            self.colour.step();
            self.left -= 1.0;
            let take = self.left <= 0.0;
            if take {
                self.left += self.hold;
            }
            let half = 0.5 * mono * (x[1] - x[0]);
            let fed = [x[0] + half, x[1] - half];
            for (c, y) in [l, r].into_iter().enumerate() {
                let v = self.low_pass.run(c, fed[c]);
                let v = self.pre.run(c, v);
                if take {
                    self.held[c] = v;
                }
                self.out[c] = if NEUTRAL {
                    // The converter has 6 dB of headroom.
                    let v = self.held[c].clamp(-2.0, 2.0);
                    if self.grain > 0.0 {
                        self.grain * math::floor(v / self.grain + 0.5)
                    } else {
                        v
                    }
                } else {
                    self.out[c] + (self.held[c] - self.out[c]).clamp(-self.grain, self.grain)
                };
                let v = self.de.run(c, self.out[c]);
                let mut v = gain * self.colour.run(c, v);
                if !NEUTRAL {
                    v = v.clamp(-CLIP, CLIP);
                }
                let sum = dry * x[c] + wet * self.cut.run(c, v);
                // The reference's output is full scale at most.
                *y = if NEUTRAL { sum } else { sum.clamp(-1.0, 1.0) } as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    /// Clean but for what a test sets: no hold, no limit, no resonance peak to speak of, all wet.
    const CLEAN: [f32; 10] = [44100.0, 127.0, 0.0, 20000.0, 0.0, 1.0, 0.0, 0.0, 63.0, 1.0];

    fn with(changes: &[(usize, f32)]) -> [f32; 10] {
        let mut p = CLEAN;
        for &(i, v) in changes {
            p[i] = v;
        }
        p
    }

    #[test]
    fn stable_at_every_corner() {
        let corners =
            [(344.5, 44100.0), (1.0, 127.0), (-6.0, 18.0), (63.0, 20000.0), (0.0, 5.0), (1.0, 12.0), (0.0, 6.0), (0.0, 1.0), (-63.0, 63.0), (0.0, 1.0)];
        survives::<YamahaLoFi>(&corners);
        survives::<OscairnLoFi>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let changes = [
            (params::OUTPUT_LEVEL, 6.0),
            (params::CUTOFF, 300.0),
            (params::FILTER_TYPE, 1.0),
            (params::FILTER_TYPE, 3.0),
            (params::RESONANCE, 12.0),
            (params::EMPHASIS, 1.0),
            (params::MIX, -63.0),
        ];
        smooth::<YamahaLoFi>(&CLEAN, &changes);
        smooth::<OscairnLoFi>(&CLEAN, &changes);
    }

    #[test]
    fn the_hold_keeps_its_rate_at_every_host_rate() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let out = run::<YamahaLoFi>(rate, rate as usize, |_| full(&with(&[(0, 4410.0)])), |n| math::sin(2.0 * PI * 300.0 * n as f64 / rate) as f32);
            let smoothest = out.windows(2).filter(|w| (w[1][0] - w[0][0]).abs() > 0.012).count();
            // A few steps near the sine's crests are too small to count.
            assert!((3500..=4420).contains(&smoothest), "{rate}: {smoothest} steps");
        }
    }

    /// The largest move per sample, in 7.59e-5 of full scale at 44.1 kHz, at a point in each part of the scale.
    #[test]
    fn the_word_length_limits_the_slew_as_measured() {
        for (word, steps) in [(1, 16.0), (47, 62.0), (63, 94.0), (79, 158.0), (95, 286.0), (100, 366.0), (111, 542.0), (126, 1022.0)] {
            assert_eq!(slew_steps(word), steps);
        }
        for rate in [44100.0, 96000.0] {
            let p = with(&[(1, 95.0), (6, 1.0)]);
            let out = run::<YamahaLoFi>(rate, 512, |_| full(&p), |n| if n < 16 { 0.0 } else { 0.9 });
            let slope = (out[30][0] - out[20][0]) as f64 / 10.0 * rate / 44100.0;
            assert!((slope / (2.0 * 286.0 * SLEW_UNIT) - 1.0).abs() < 0.05, "{rate}: {slope}");
        }
    }

    #[test]
    fn mono_feeds_both_sides_the_mean() {
        for mode in [0.0, 1.0] {
            let mut kernel = YamahaLoFi::new(48000.0);
            let p = full(&with(&[(9, mode)]));
            kernel.initialize(&p, &mut []);
            let (mut l, mut r) = ([0.5; BLOCK], [0.0; BLOCK]);
            kernel.process(&p, 120.0, &mut [], &mut l, &mut r);
            assert_eq!(l == r, mode == 0.0);
        }
    }

    #[test]
    fn emphasis_undoes_itself() {
        for s in [moved(EMPHASIS, 96000.0), EMPHASIS] {
            let (mut a, mut b) = (Cascade::<1>::new(96000.0), Cascade::<1>::new(96000.0));
            a.set([s], false, true);
            b.set([inverse(s)], false, true);
            for n in 0..500 {
                let x = math::sin((n * n) as f64);
                assert!((b.run(0, a.run(0, x)) - x).abs() < 1e-9);
            }
        }
    }
}
