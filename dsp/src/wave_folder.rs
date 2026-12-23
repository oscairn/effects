// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Wave Folder type (Amp parameter set 13): the neutral [`OscairnWaveFolder`] and the measured
//! [`YamahaWaveFolder`].
//!
//! Each side goes through a curve that turns back where it would get too loud, again and again as Fold goes up. An
//! LFO with a bendable triangle and a 16-step sequencer on the host's tempo move the fold.
use crate::hall::{interp, Ramp};
use crate::insert::{Insert, Inserted};
use crate::math;
use crate::mono_amp::step;
use crate::sections::{first_order, moved, scaled, second_order, Cascade};
use crate::wave_folder_patterns::PATTERNS;
use crate::BLOCK;

/// Parameter indices within Amp parameter set 13.
pub mod params {
    pub const FOLD: usize = 0;
    pub const CURVE: usize = 1;
    pub const LFO_SPEED: usize = 2;
    pub const LFO_DEPTH: usize = 3;
    pub const LFO_SHAPE: usize = 4;
    pub const SEQ_DEPTH: usize = 5;
    pub const SEQ_CLOCK: usize = 6;
    pub const SEQ_PATTERN: usize = 7;
    pub const SEQ_VARIATION: usize = 8;
    pub const INPUT: usize = 9;
    pub const OUTPUT: usize = 10;
    pub const MIX: usize = 11;
    pub const COUNT: usize = 12;
}
use params as P;

pub type OscairnWaveFolder = Inserted<WaveFolder<true>>;
pub type YamahaWaveFolder = Inserted<WaveFolder<false>>;

/// Steps of the sequencer in a sixteenth note.
pub const CLOCKS: [f64; 16] = [0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 8.0 / 3.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
const STEPS: usize = 16;

/// Where a fold turns back.
const TOP: f64 = 0.585;
/// Half the width of the last limit's bend.
const LIMIT_BEND: f64 = 0.15;
/// The most that goes in.
const FULL: f64 = 1.1755;
/// Output level, the gains into three folds in a row, and half the width of their bends, at equal places of the
/// Fold knob.
type Setting = [f64; 5];
#[rustfmt::skip]
const SOFT: [Setting; 15] = [
    [1.0097, 0.9921, 1.0013, 0.9932, 0.1038],
    [0.8910, 1.0167, 1.4467, 0.9828, 0.2253],
    [0.8584, 1.0404, 2.2519, 1.0076, 0.2793],
    [0.8181, 1.0455, 3.0923, 1.0017, 0.2665],
    [0.6804, 1.4624, 4.1891, 1.0033, 0.3458],
    [0.5295, 1.6612, 6.3498, 1.0030, 0.2842],
    [0.3901, 1.7462, 7.7567, 1.0544, 0.2326],
    [0.2988, 1.9206, 8.7000, 1.1556, 0.1683],
    [0.2114, 2.1857, 9.7841, 1.1761, 0.2772],
    [0.1703, 2.7412, 9.9018, 1.2801, 0.2429],
    [0.1439, 3.2154, 10.5695, 1.2623, 0.2514],
    [0.0934, 3.5085, 10.1628, 1.6751, 0.2825],
    [0.0995, 3.6453, 10.7800, 1.6040, 0.2481],
    [0.0751, 4.6095, 10.1994, 1.8808, 0.2109],
    [0.0730, 5.7094, 10.1303, 2.0237, 0.2122],
];
#[rustfmt::skip]
const HARD: [Setting; 11] = [
    [1.0024, 0.9925, 1.0003, 1.0019, 0.1003],
    [0.4432, 3.6641, 1.0750, 1.0000, 0.1284],
    [0.4607, 4.7925, 1.2514, 1.0001, 0.1139],
    [0.4852, 6.1960, 1.3766, 1.0315, 0.1342],
    [0.4508, 9.1614, 1.7796, 1.1075, 0.1765],
    [0.3698, 8.0910, 3.6363, 1.2739, 0.1860],
    [0.4081, 7.5778, 5.0354, 1.3855, 0.2241],
    [0.4144, 6.8088, 5.6361, 1.2985, 0.2263],
    [0.3143, 6.5929, 5.1521, 1.9724, 0.2360],
    [0.2688, 6.7703, 4.4929, 3.0226, 0.2604],
    [0.0950, 7.7111, 4.5381, 5.7175, 0.2955],
];
/// Past the first of these places of the knob (soft, hard) the third fold turns back a second time, at `TURN`; the
/// second fold never gives more than `MOST`.
const TURNS_FROM: [f64; 2] = [88.0, 80.5];
const TURN: f64 = 18.1;
const MOST: [f64; 2] = [17.73, 16.99];

/// The modulation's depth, and how far it then pulls the folds down and pushes them up.
const DEPTH: [f64; 5] = [0.0, 25.2, 50.4, 75.1, 100.0];
const DOWN: [f64; 5] = [0.0, 0.0990, 0.2354, 0.3740, 0.6077];
const UP: [f64; 5] = [0.0, 0.0544, 0.1231, 0.1935, 0.3120];
/// How even the way between the two is.
const EVEN: f64 = 0.892;

/// The LFO's Shape knob, the part of the cycle it rises for, and the powers its rise and its fall are bent by.
#[rustfmt::skip]
const SHAPE: [f64; 13] = [-50.0, -40.0, -30.0, -25.0, -17.0, -10.0, 0.0, 10.0, 17.0, 25.0, 32.0, 42.0, 50.0];
const RISE: [f64; 13] = [0.11, 0.19, 0.29, 0.34, 0.41, 0.47, 0.5, 0.61, 0.665, 0.73, 0.78, 0.85, 0.97];
const RISE_BEND: [f64; 13] = [0.55, 0.55, 0.45, 0.51, 0.69, 0.81, 1.0, 1.4, 1.81, 2.0, 2.2, 1.9, 1.84];
const FALL_BEND: [f64; 13] = [1.09, 0.76, 0.535, 0.58, 0.69, 0.84, 1.0, 1.25, 1.36, 1.36, 1.1, 0.86, 1.0];

/// The neutral model's own patterns, in ninths.
const OWN: [&[u8; STEPS]; 10] = [
    b"9000900090009000",
    b"9050305090503050",
    b"0246897531024689",
    b"9753197531975319",
    b"9009009009009090",
    b"0909090909090909",
    b"9963009963009963",
    b"3060903060903090",
    b"9000003000600090",
    b"9182736455463728",
];

pub struct WaveFolder<const NEUTRAL: bool> {
    rate: f64,
    hard: bool,
    fold: Ramp,
    lfo_turn: f64,
    lfo_phase: f64,
    rise: f64,
    bends: [f64; 2],
    lfo_reach: [Ramp; 2],
    seq_reach: [Ramp; 2],
    seq_on: bool,
    clock: f64,
    pattern: usize,
    variation: f64,
    seq_phase: f64,
    seq_turn: f64,
    seq_level: f64,
    /// How fast the sequencer moves to its next level.
    slew: f64,
    input: Ramp,
    output: Ramp,
    wet: Ramp,
    /// What gets past the folder, and the two filters after it.
    past: Cascade<1>,
    after: Cascade<2>,
}

/// Up to `TOP` and back down, with a bend `2 w` wide.
fn turned(v: f64, w: f64) -> f64 {
    let a = v.abs();
    let d = a - TOP;
    let y = if d < -w {
        a
    } else if d > w {
        2.0 * TOP - a
    } else {
        TOP - 0.5 * w - d * d / (2.0 * w)
    };
    // Far past the top `y` is below 0.
    y * 1f64.copysign(v)
}

/// Up to `TOP` and no further, bent the same way.
fn limited(v: f64) -> f64 {
    let a = v.abs();
    let d = a - TOP;
    let y = if d < -LIMIT_BEND {
        a
    } else if d > LIMIT_BEND {
        TOP
    } else {
        TOP - (LIMIT_BEND - d) * (LIMIT_BEND - d) / (4.0 * LIMIT_BEND)
    };
    y.copysign(v)
}

fn setting(table: &[Setting], fold: f64) -> Setting {
    let at = fold / 100.0 * (table.len() - 1) as f64;
    let i = (at as usize).min(table.len() - 2);
    core::array::from_fn(|k| table[i][k] + (at - i as f64) * (table[i + 1][k] - table[i][k]))
}

/// Where the modulation stands between all the way down (0) and up (1), as how much of the folding is left or added.
fn pulled(level: f64, [down, up]: [f64; 2]) -> f64 {
    (up + down) * level * (EVEN + (1.0 - EVEN) * level) - down
}

impl<const NEUTRAL: bool> WaveFolder<NEUTRAL> {
    /// The sequencer's level at `phase` of its loop.
    fn sequence(&self) -> f64 {
        let at = self.seq_phase * STEPS as f64;
        if NEUTRAL {
            // The variation lets every step fall towards the next.
            let digits = OWN[self.pattern];
            let i = at as usize % STEPS;
            let level = (digits[i] - b'0') as f64 / 9.0;
            return level * (1.0 - self.variation / 4.0 * (at - math::floor(at)));
        }
        let quarter = 4.0 * at;
        let i = quarter as usize % (4 * STEPS);
        let k = (self.variation as usize).min(3);
        let f = self.variation - k as f64;
        let level = |i: usize| (1.0 - f) * PATTERNS[self.pattern][k][i] as f64 + f * PATTERNS[self.pattern][k + 1][i] as f64;
        let (a, b) = (level(i), level((i + 1) % (4 * STEPS)));
        // shortcut: small moves are slopes and large ones jumps, at a quarter of a step; sample the patterns more
        // finely if they need to follow the original's own envelopes.
        let slope = if (b - a).abs() < 48.0 { b - a } else { 0.0 };
        (a + (quarter - math::floor(quarter)) * slope) / 255.0
    }

    fn folded(&self, x: f64, set: &Setting, turns: bool) -> f64 {
        if NEUTRAL {
            // A triangle's corners, or a sine's bends.
            let v = set[1] * x;
            let t = 0.25 * v + 0.25;
            return set[0] * if self.hard { 1.0 - 4.0 * (t - math::floor(t) - 0.5).abs() } else { math::sin(v) };
        }
        let [level, first, second, third, bend] = *set;
        let v = turned(x.clamp(-FULL, FULL) * first, bend);
        let most = MOST[self.hard as usize];
        let v = turned(v * second, bend).clamp(-most, most);
        let mut v = turned(v * third, bend);
        if turns && v.abs() > TURN {
            v = (2.0 * TURN - v.abs()).max(0.0).copysign(v);
        }
        limited(level * v)
    }
}

impl<const NEUTRAL: bool> Insert for WaveFolder<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        WaveFolder {
            rate,
            hard: false,
            fold: Ramp::default(),
            lfo_turn: 0.0,
            lfo_phase: 0.0,
            rise: 0.5,
            bends: [1.0; 2],
            lfo_reach: [Ramp::default(); 2],
            seq_reach: [Ramp::default(); 2],
            seq_on: false,
            clock: 1.0,
            pattern: 0,
            variation: 0.0,
            seq_phase: 0.0,
            seq_turn: 0.0,
            seq_level: 0.0,
            slew: 1.0 - math::exp(-1.0 / (0.0015 * rate)),
            input: Ramp::default(),
            output: Ramp::default(),
            wet: Ramp::default(),
            past: Cascade::new(rate),
            after: Cascade::new(rate),
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let gain = |i: usize| math::powf(10.0, get(i, -40.0, 20.0) / 20.0);
        self.hard = step(p, P::CURVE, 1) == 1;
        self.fold.to(get(P::FOLD, 0.0, 100.0), n, now);
        self.lfo_turn = get(P::LFO_SPEED, 0.01, 1400.0) / self.rate;
        let shape = get(P::LFO_SHAPE, -50.0, 50.0);
        self.rise = interp(&SHAPE, &RISE, shape);
        self.bends = [interp(&SHAPE, &RISE_BEND, shape), interp(&SHAPE, &FALL_BEND, shape)];
        for (reach, i) in [(&mut self.lfo_reach, P::LFO_DEPTH), (&mut self.seq_reach, P::SEQ_DEPTH)] {
            let depth = get(i, 0.0, 100.0);
            for (reach, table) in reach.iter_mut().zip([&DOWN, &UP]) {
                reach.to(interp(&DEPTH, table, depth), n, now);
            }
        }
        self.seq_on = p[P::SEQ_DEPTH] > 0.0;
        self.clock = CLOCKS[step(p, P::SEQ_CLOCK, 15)];
        self.pattern = step(p, P::SEQ_PATTERN, 9);
        self.variation = get(P::SEQ_VARIATION, 0.0, 100.0) / 25.0;
        self.input.to(gain(P::INPUT), n, now);
        self.output.to(gain(P::OUTPUT), n, now);
        self.wet.to(get(P::MIX, 0.0, 100.0) / 100.0, n, now);
        if now {
            let block = [0.0; 5];
            let past = if NEUTRAL { block } else { scaled(second_order(1808.9, 6.044, true, self.rate), 0.10548) };
            let low = if NEUTRAL { [1.0, 0.0, 0.0, 0.0, 0.0] } else { moved([0.75943, 0.0, 0.0, -0.24057, 0.0], self.rate) };
            self.past.set([past], false, true);
            self.after.set([low, moved(first_order(0.0, 9.86), self.rate)], false, true);
        }
    }

    fn block(&mut self, tempo: f64, _left: &[f32; BLOCK], _right: &[f32; BLOCK]) {
        // A sixteenth is a quarter of a beat.
        self.seq_turn = tempo.max(1.0) / 60.0 * 4.0 * self.clock / self.rate / STEPS as f64;
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.past.step();
        self.after.step();
        let fold = self.fold.next();
        let (input, output, wet) = (self.input.next(), self.output.next(), self.wet.next());
        let lfo_reach = [self.lfo_reach[0].next(), self.lfo_reach[1].next()];
        let seq_reach = [self.seq_reach[0].next(), self.seq_reach[1].next()];
        let mut moved = 1.0;
        if lfo_reach[1] > 0.0 {
            let (part, bend) = if self.lfo_phase < self.rise {
                (self.lfo_phase / self.rise, self.bends[0])
            } else {
                ((1.0 - self.lfo_phase) / (1.0 - self.rise), self.bends[1])
            };
            let level = if bend == 1.0 { part } else { math::powf(part.max(1e-9), bend) };
            moved += pulled(level, lfo_reach);
        }
        self.lfo_phase += self.lfo_turn;
        self.lfo_phase -= math::floor(self.lfo_phase);
        if self.seq_on || seq_reach[1] > 0.0 {
            self.seq_level += self.slew * (self.sequence() - self.seq_level);
            moved += pulled(self.seq_level, seq_reach);
        }
        self.seq_phase += self.seq_turn;
        self.seq_phase -= math::floor(self.seq_phase);

        let set = if NEUTRAL {
            // Up to eight times into the folds, a little quieter as they fill up.
            let gain = 1.0 + 7.0 * fold / 100.0 * moved.max(0.0);
            [0.6 / math::sqrt(gain), gain / 0.6, 0.0, 0.0, 0.0]
        } else {
            let mut set = setting(if self.hard { &HARD } else { &SOFT }, fold);
            // Only what the folds have over 1 moves.
            for k in &mut set[1..4] {
                *k = 1.0 + (*k - 1.0) * moved;
            }
            set
        };
        let turns = fold > TURNS_FROM[self.hard as usize];
        let mut out = x;
        for (ch, out) in out.iter_mut().enumerate() {
            let v = input * *out;
            let y = self.after.run(ch, self.folded(v, &set, turns)) + self.past.run(ch, v);
            *out += wet * (output * y - *out);
        }
        out
    }
}
