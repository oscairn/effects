// SPDX-License-Identifier: AGPL-3.0-or-later
//! Comb-tank rooms and plates: the Yamaha SPX Room, R3 Room, R3 Plate and Space Simulator models and the neutral
//! `Oscairn` Space Simulator, one kernel with a [`Design`] each. Per side:
//!  - the input passes a first-order HPF into a line that holds the initial delay and an undamped feedback around it;
//!  - a handful of its taps are the early reflections; later ones, after the reverb delay, feed a bank of parallel
//!    combs whose loops are damped by a first-order low-pass or shelf (High Damp);
//!  - diffusion only delays each reflection on one of the two outputs, up to 3 ms, so it decorrelates the sides;
//!  - density turns on up to four all-passes: the first two on the outputs, the next two in front of the combs;
//!  - the balance fades the early reflections against the combs, and a first-order LPF ends the chain.
//!
//! The Space Simulator's combs are the room itself: one pair per dimension, as long as a round trip between the walls.
//! Delays, gains and corners were read off the reference's own responses. Gains and coefficients ramp over 2 ms after a
//! change; delay times move at once.
// Measured values that happen to lie near a constant.
#![allow(clippy::approx_constant)]

use crate::cross::ms_balance;
use crate::hall::{madd, round_f32, FirstOrder, Line, LineBuf, Ramp};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const MAX_COMBS: usize = 10;
const MAX_REFLECTIONS: usize = 6;
const MAX_INITIAL_S: f64 = 0.2;
const MAX_REVERB_DELAY_S: f64 = 0.2;
/// The feedback loop is this much longer than the initial delay (samples at 44.1 kHz).
const LOOP_EXTRA: f64 = 4.0;
/// How far diffusion delays a reflection on its later side (samples at 44.1 kHz).
pub(crate) const SPREAD: [f64; 11] = [0.0, 1.0, 3.0, 7.0, 10.0, 14.0, 19.0, 29.0, 40.0, 79.0, 127.0];
/// Feedback, balance and mix run -63..63; full scale of the feedback gain.
const FEEDBACK_UNIT: f64 = 1.0 / 32768.0;

/// Which output a reflection reaches later when diffusion is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Later {
    Left,
    Right,
    Both,
    Neither,
}
use Later::{Both, Left, Neither, Right};
impl Later {
    fn on(self, side: usize) -> bool {
        self == Both || self == if side == 0 { Left } else { Right }
    }
}

/// One early reflection: its delay per side (samples at 44.1 kHz) and gain per side.
#[derive(Clone, Copy, Debug)]
pub struct Reflection {
    at: [f64; 2],
    gain: [f64; 2],
    later: Later,
}
const fn er(at: f64, gain: f64, later: Later) -> Reflection {
    Reflection { at: [at, at], gain: [gain, gain], later }
}

/// One comb: when it starts, its loop, the length its decay is reckoned from (samples at 44.1 kHz) and the input side.
#[derive(Clone, Copy, Debug)]
pub struct Comb {
    at: f64,
    len: f64,
    decay_len: f64,
    from: usize,
    later: Later,
}
const fn comb(at: f64, len: f64, from: usize, later: Later) -> Comb {
    Comb { at, len, decay_len: len, from, later }
}
const fn plate_comb(at: f64, len: f64, decay_len: f64, from: usize, later: Later) -> Comb {
    Comb { at, len, decay_len, from, later }
}

/// An all-pass: its delay and gain per side. The two on the outputs change the right delay once diffusion is up.
#[derive(Clone, Copy, Debug)]
pub struct Pass {
    at: [f64; 2],
    right_diffused: f64,
    gain: [f64; 2],
}
const fn pass(l: f64, r: f64, right_diffused: f64, gl: f64, gr: f64) -> Pass {
    Pass { at: [l, r], right_diffused, gain: [gl, gr] }
}

/// What High Damp does to a comb's loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Damping {
    LowPass,
    /// The loop's gain falls to its `10 / damp` th power above the corner, so the highs' decay time is `damp` x the lows'.
    Shelf,
}

/// The combs of a room given by its width, height and depth.
#[derive(Clone, Copy, Debug)]
pub struct Walls {
    /// A comb's length (samples at 44.1 kHz) by metres and by Wall Vary, which is 0 for the first of a dimension's two.
    len: fn(f64, f64) -> f64,
    /// Early reflections, their time after the combs' zero, and the low shelf (dB at 500 Hz) in front of the combs, by
    /// Space Type.
    reflections: [&'static [Reflection]; 2],
    reflect_at: [f64; 2],
    low_db: [f64; 2],
    /// A factor on the reverb time, by the time, for each comb: `[type][comb]` picks a row of `decay` and scales it.
    decay_at: &'static [f64],
    decay: &'static [&'static [f64]],
    decay_row: [[(usize, f64); 6]; 2],
}

/// What makes one of these reverbs.
pub struct Design {
    reflections: &'static [Reflection],
    combs: &'static [Comb],
    /// From the first reflection to the combs' zero.
    comb_at: f64,
    comb_gain: f64,
    /// The combs hear half the sum of both sides instead of a side each.
    mono_tank: bool,
    passes: [Pass; 4],
    /// The all-pass gains shrink at short times: the least time at which they are whole, and by how much per second.
    pass_whole_s: f64,
    pass_per_s: f64,
    damping: Damping,
    /// Corner by High Damp 0.1..1.0; 0 is no damping.
    damp_hz: [f64; 10],
    feedback: f64,
    walls: Option<Walls>,
}

const COMB_DAMP_HZ: [f64; 10] = [4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 9000.0, 10000.0, 11000.0, 16000.0, 20000.0];
const SHELF_DAMP_HZ: [f64; 10] = [4000.0, 4000.0, 5000.0, 5000.0, 6300.0, 7900.0, 9000.0, 10000.0, 11000.0, 0.0];
const SPX_PASSES: [Pass; 4] = [
    pass(328.0, 328.0, 322.0, 0.6268, 0.6317),
    pass(213.0, 213.0, 225.0, 0.6212, 0.6032),
    pass(604.0, 604.0, 604.0, 0.5595, 0.5595),
    pass(486.0, 486.0, 486.0, 0.6075, 0.6075),
];

pub static SPX_ROOM: Design = Design {
    reflections: &[er(0.0, 0.5399, Right), er(562.0, 0.4795, Left), er(805.0, 0.2692, Right), er(1260.0, 0.4675, Left)],
    combs: &[
        comb(0.0, 1657.0, 0, Right),
        comb(122.0, 1440.0, 0, Left),
        comb(591.0, 1909.0, 0, Left),
        comb(886.0, 2233.0, 0, Right),
        comb(1284.0, 2645.0, 0, Left),
        comb(1554.0, 2970.0, 0, Right),
    ],
    comb_at: 391.0,
    comb_gain: 0.8165,
    mono_tank: true,
    passes: SPX_PASSES,
    pass_whole_s: 0.0,
    pass_per_s: 0.0,
    damping: Damping::LowPass,
    damp_hz: COMB_DAMP_HZ,
    feedback: 500.0,
    walls: None,
};

pub static R3_ROOM: Design = Design {
    reflections: &[
        er(0.0, 0.5398, Right),
        er(661.0, 0.4797, Left),
        er(1223.0, 0.2697, Right),
        er(1466.0, 0.4674, Left),
        er(1921.0, 0.2214, Right),
        er(2548.0, 0.1437, Left),
    ],
    combs: &[
        comb(0.0, 1657.0, 0, Right),
        comb(122.0, 1440.0, 0, Left),
        comb(591.0, 1909.0, 0, Left),
        comb(886.0, 2233.0, 0, Right),
        comb(1284.0, 2645.0, 0, Left),
        comb(154.0, 1828.0, 1, Right),
        comb(294.0, 1595.0, 1, Left),
        comb(832.0, 2100.0, 1, Left),
        comb(1169.0, 2558.0, 1, Right),
        comb(1625.0, 3032.0, 1, Left),
    ],
    comb_at: 1053.0,
    comb_gain: 0.6128,
    mono_tank: false,
    passes: [
        pass(1185.0, 1185.0, 1251.0, 0.6358, 0.6121),
        pass(896.0, 896.0, 864.0, 0.6578, 0.6467),
        pass(785.0, 774.0, 774.0, 0.5988, 0.5988),
        pass(580.0, 565.0, 565.0, 0.611, 0.6227),
    ],
    pass_whole_s: 1.0,
    pass_per_s: 0.5,
    damping: Damping::Shelf,
    damp_hz: SHELF_DAMP_HZ,
    feedback: 516.0,
    walls: None,
};

pub static R3_PLATE: Design = Design {
    reflections: &[
        er(0.0, 0.48, Right),
        er(50.0, 0.5867, Left),
        Reflection { at: [160.0, 154.0], gain: [0.3818, 0.3818], later: Both },
        er(199.0, 0.417, Right),
        er(332.0, 0.2971, Left),
    ],
    combs: &[
        plate_comb(80.0, 862.0, 1072.0, 0, Right),
        plate_comb(297.0, 781.0, 1116.0, 0, Left),
        plate_comb(330.0, 983.0, 1208.0, 0, Left),
        plate_comb(753.0, 1186.0, 1669.0, 0, Right),
        plate_comb(803.0, 1486.0, 2127.0, 0, Left),
        plate_comb(0.0, 1117.0, 776.0, 1, Left),
        plate_comb(149.0, 1279.0, 876.0, 1, Right),
        plate_comb(435.0, 1554.0, 987.0, 1, Left),
        plate_comb(920.0, 1647.0, 1209.0, 1, Right),
        plate_comb(976.0, 2147.0, 1479.0, 1, Left),
    ],
    comb_at: 388.0,
    comb_gain: 0.6107,
    mono_tank: false,
    passes: [
        pass(381.0, 381.0, 386.0, 0.5478, 0.5478),
        pass(255.0, 255.0, 250.0, 0.4927, 0.5738),
        pass(590.0, 586.0, 586.0, 0.5077, 0.5077),
        pass(860.0, 866.0, 866.0, 0.4357, 0.4354),
    ],
    pass_whole_s: 0.5,
    pass_per_s: 1.0,
    damping: Damping::Shelf,
    damp_hz: SHELF_DAMP_HZ,
    feedback: 516.0,
    walls: None,
};

/// The Space Simulator's comb lengths (samples at 44.1 kHz), one step of the reference's dimension parameters each. The
/// parameters end at 30.2 m, the 105th; Wall Vary counts on from there.
const WALLS: [u16; 135] = [
    63, 102, 127, 167, 192, 230, 256, 294, 332, 358, 397, 422, 461, 499, 525, 564, 589, 627, 666, 691, 730, 756, 794, 833, 858, 896, 923, 961, 999, 1025, 1063,
    1102, 1128, 1166, 1204, 1230, 1268, 1307, 1333, 1371, 1409, 1435, 1474, 1512, 1550, 1576, 1614, 1653, 1679, 1717, 1756, 1794, 1819, 1858, 1897, 1935, 1973,
    1999, 2038, 2076, 2115, 2153, 2191, 2217, 2256, 2294, 2332, 2371, 2410, 2448, 2486, 2525, 2563, 2589, 2627, 2666, 2704, 2742, 2781, 2820, 2871, 2909, 2948,
    2986, 3025, 3063, 3101, 3140, 3191, 3230, 3268, 3307, 3345, 3396, 3435, 3473, 3525, 3563, 3602, 3653, 3692, 3743, 3781, 3832, 3871, 3922, 3973, 4012, 4063,
    4114, 4153, 4204, 4256, 4307, 4358, 4396, 4448, 4499, 4550, 4602, 4666, 4717, 4768, 4820, 4871, 4935, 4986, 5050, 5101, 5165, 5217, 5281, 5332, 5396, 5448,
];
/// A comb first sounds after half its length plus one, except these: exactly half.
const EVEN_HALF: [u16; 14] = [256, 564, 666, 756, 1166, 1474, 1794, 2410, 2820, 3230, 4256, 4358, 4448, 4666];
/// The comb for a dimension; Wall Vary moves the second one that many steps up the table.
fn space_wall(m: f64, vary: f64) -> f64 {
    let at = |i: usize| WALLS[i.min(WALLS.len() - 1)] as f64;
    let len = m * WALL_M;
    let mut i = 0;
    while i + 2 < WALLS.len() && at(i + 1) <= len {
        i += 1;
    }
    // the parameter is printed to a tenth of a metre, so the nearest step is the one meant
    if at(i + 1) - len < len - at(i) {
        i += 1;
    }
    at(i + math::lround(vary) as usize)
}
/// Samples at 44.1 kHz of a round trip per metre.
const WALL_M: f64 = 128.15;

const DECAY_AT: [f64; 15] = [0.3, 0.5, 0.8, 1.3, 1.5, 1.7, 2.3, 3.3, 4.1, 5.0, 7.5, 10.0, 13.0, 17.0, 30.0];
pub static SPACE: Design = Design {
    reflections: &[],
    combs: &[],
    comb_at: 0.0,
    comb_gain: 0.816,
    mono_tank: true,
    passes: SPX_PASSES,
    pass_whole_s: 0.0,
    pass_per_s: 0.0,
    damping: Damping::LowPass,
    damp_hz: COMB_DAMP_HZ,
    feedback: 500.0,
    walls: Some(Walls {
        len: space_wall,
        reflections: [
            &[
                Reflection { at: [0.0, 0.0], gain: [0.1272, 0.1272], later: Right },
                Reflection { at: [176.0, 176.0], gain: [0.058, 0.1246], later: Neither },
                Reflection { at: [970.0, 970.0], gain: [0.141, 0.0515], later: Neither },
                Reflection { at: [1367.0, 1367.0], gain: [0.0575, 0.1576], later: Neither },
            ],
            &[
                Reflection { at: [0.0, 0.0], gain: [0.3816, 0.3816], later: Right },
                Reflection { at: [838.0, 265.0], gain: [0.4498, 0.4194], later: Neither },
                Reflection { at: [0.0, 1103.0], gain: [0.0, 0.5098], later: Neither },
            ],
        ],
        reflect_at: [2401.0, 769.0],
        low_db: [12.0, 0.0],
        decay_at: &DECAY_AT,
        decay: &[
            &[0.318, 0.395, 0.601, 0.736, 0.781, 0.81, 0.827, 0.863, 0.885, 0.925, 0.785, 0.81, 0.736, 0.81, 0.612],
            &[0.327, 0.61, 0.758, 0.928, 0.955, 0.98, 1.043, 1.089, 1.117, 0.993, 0.991, 0.945, 1.007, 0.982, 0.651],
            &[0.318, 0.592, 0.736, 0.9, 0.956, 0.952, 1.013, 1.056, 1.082, 0.962, 0.96, 0.92, 0.977, 0.955, 0.639],
        ],
        decay_row: [[(2, 1.0), (2, 1.023), (0, 1.0), (0, 1.0), (0, 1.03), (0, 1.01)], [(0, 1.0), (0, 1.023), (0, 1.0), (0, 1.0), (1, 1.0), (1, 0.98)]],
    }),
};

/// The neutral space: round trips at the speed of sound (343 m/s), walls that all decay as the Reverb Time says, and
/// first reflections spaced by the golden ratio.
pub static OSCAIRN_SPACE: Design = Design {
    reflections: &[],
    combs: &[],
    comb_at: 0.0,
    comb_gain: 0.816,
    mono_tank: true,
    passes: [
        pass(317.0, 331.0, 337.0, 0.6, 0.6),
        pass(211.0, 199.0, 193.0, 0.6, 0.6),
        pass(577.0, 577.0, 577.0, 0.55, 0.55),
        pass(467.0, 467.0, 467.0, 0.55, 0.55),
    ],
    pass_whole_s: 0.0,
    pass_per_s: 0.0,
    damping: Damping::Shelf,
    damp_hz: [3500.0, 4000.0, 4500.0, 5000.0, 6000.0, 7000.0, 8000.0, 9500.0, 11000.0, 0.0],
    feedback: 512.0,
    walls: Some(Walls {
        len: |m, vary| math::round((m + 0.3 * vary) * 128.571),
        reflections: [
            &[
                Reflection { at: [0.0, 0.0], gain: [0.15, 0.15], later: Right },
                Reflection { at: [547.0, 338.0], gain: [0.13, 0.13], later: Left },
                Reflection { at: [885.0, 1432.0], gain: [0.11, 0.11], later: Right },
            ],
            &[
                Reflection { at: [0.0, 0.0], gain: [0.4, 0.4], later: Right },
                Reflection { at: [547.0, 338.0], gain: [0.36, 0.36], later: Left },
                Reflection { at: [885.0, 1432.0], gain: [0.32, 0.32], later: Right },
            ],
        ],
        reflect_at: [2000.0, 700.0],
        low_db: [6.0, 0.0],
        decay_at: &[0.3],
        decay: &[&[1.0]],
        decay_row: [[(0, 1.0); 6]; 2],
    }),
};

/// Every setting, the Space Simulator's included; the others leave those at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub time: f64,
    pub diffusion: f64,
    pub initial_delay_ms: f64,
    pub hpf: f64,
    pub lpf: f64,
    pub reverb_delay_ms: f64,
    pub density: f64,
    pub balance: f64,
    pub high_damp: f64,
    pub feedback: f64,
    pub mix: f64,
    /// Width, height and depth in metres.
    pub walls_m: [f64; 3],
    pub wall_vary: f64,
    pub space_type: usize,
}

/// The largest settings the lines are laid out for.
const MAX_WALL_M: f64 = 30.2;
const MAX_WALL_VARY: f64 = 30.0;
/// Space Simulator combs start this late (samples at 44.1 kHz), so that none is asked for before its input.
const SPACE_LEAD: f64 = 128.0;

fn cap(samples_44: f64, rate: f64) -> usize {
    math::ceil(samples_44 / 44100.0 * rate) as usize + 2
}

/// One [`Design`] running.
pub struct Core {
    d: &'static Design,
    rate: f64,
    fade_len: i32,
    ramping: i32,
    have: bool,
    combs: usize,
    refl: usize,
    // lines, in the memory's order
    input: [Line; 2],
    pre: [[Line; 2]; 2],
    comb: [Line; MAX_COMBS],
    post: [[Line; 2]; 2],
    // delays in samples
    d_loop: usize,
    d_refl: [[usize; MAX_REFLECTIONS]; 2],
    d_tank: usize,
    d_comb: [usize; MAX_COMBS],
    d_out: [[usize; MAX_COMBS]; 2],
    d_pre: [[usize; 2]; 2],
    d_post: [[usize; 2]; 2],
    from: [usize; MAX_COMBS],
    // gains
    g_loop: Ramp,
    g_refl: [[Ramp; MAX_REFLECTIONS]; 2],
    g_comb: [Ramp; MAX_COMBS],
    g_out: [Ramp; MAX_COMBS],
    g_pre: [[Ramp; 2]; 2],
    g_post: [[Ramp; 2]; 2],
    on: [Ramp; 4],
    dry: Ramp,
    wet: Ramp,
    hp: [FirstOrder; 2],
    lp: [FirstOrder; 2],
    low: [FirstOrder; 2],
    damp: [FirstOrder; MAX_COMBS],
    quiet: f64,
}

/// Every line's length (samples), in the memory's order: inputs, pre-tank all-passes, combs, output all-passes.
type Lengths = ([usize; 2], [[usize; 2]; 2], [usize; MAX_COMBS], [[usize; 2]; 2]);

impl Core {
    fn lengths(d: &Design, rate: f64) -> Lengths {
        let spread = SPREAD[10];
        let after = match &d.walls {
            None => (d.comb_at + MAX_REVERB_DELAY_S * 44100.0).max(d.reflections.iter().fold(0.0f64, |m, r| m.max(r.at[0]).max(r.at[1])) + spread),
            Some(w) => {
                (0..2).fold(MAX_REVERB_DELAY_S * 44100.0, |m, t| w.reflections[t].iter().fold(m, |m, r| m.max(w.reflect_at[t] + r.at[0].max(r.at[1]) + spread)))
                    + SPACE_LEAD
            }
        };
        let input = cap(MAX_INITIAL_S * 44100.0 + after + LOOP_EXTRA, rate) + 4;
        let pre = core::array::from_fn(|s| core::array::from_fn(|k| cap(d.passes[2 + k].at[s], rate)));
        let post = core::array::from_fn(|s| core::array::from_fn(|k| cap(d.passes[k].at[s].max(d.passes[k].right_diffused), rate)));
        let comb = core::array::from_fn(|i| match &d.walls {
            None => d.combs.get(i).map_or(2, |c| cap(c.len.max(c.at + spread), rate)),
            Some(w) if i < 6 => cap((w.len)(MAX_WALL_M, MAX_WALL_VARY) + spread, rate),
            Some(_) => 2,
        });
        ([input; 2], pre, comb, post)
    }
    pub fn memory(d: &Design, rate: f64) -> usize {
        let (i, p, c, o) = Self::lengths(d, rate);
        i.iter().chain(p.iter().flatten()).chain(&c).chain(o.iter().flatten()).sum()
    }
    pub fn new(d: &'static Design, rate: f64) -> Core {
        let (i, p, c, o) = Self::lengths(d, rate);
        let line = |len: usize| Line { len, w: 0 };
        Core {
            d,
            rate,
            fade_len: (math::lround(0.002 * rate) as i32).max(1),
            ramping: 0,
            have: false,
            combs: if d.walls.is_some() { 6 } else { d.combs.len() },
            refl: 0,
            input: i.map(line),
            pre: p.map(|q| q.map(line)),
            comb: c.map(line),
            post: o.map(|q| q.map(line)),
            d_loop: 1,
            d_refl: [[1; MAX_REFLECTIONS]; 2],
            d_tank: 1,
            d_comb: [1; MAX_COMBS],
            d_out: [[1; MAX_COMBS]; 2],
            d_pre: [[1; 2]; 2],
            d_post: [[1; 2]; 2],
            from: [0; MAX_COMBS],
            g_loop: Ramp::default(),
            g_refl: Default::default(),
            g_comb: Default::default(),
            g_out: Default::default(),
            g_pre: Default::default(),
            g_post: Default::default(),
            on: Default::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            hp: Default::default(),
            lp: Default::default(),
            low: Default::default(),
            damp: Default::default(),
            quiet: 0.1,
        }
    }
    pub fn clear(&mut self, m: &mut [f32]) {
        m[..Core::memory(self.d, self.rate)].fill(0.0);
        for l in self.input.iter_mut().chain(self.pre.iter_mut().flatten()).chain(&mut self.comb).chain(self.post.iter_mut().flatten()) {
            l.w = 0;
        }
        for f in self.hp.iter_mut().chain(&mut self.lp).chain(&mut self.low).chain(&mut self.damp) {
            f.clear();
        }
        self.have = false;
    }

    pub fn set(&mut self, q: &Settings) {
        let d = self.d;
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let rate = self.rate;
        // delays keep their 44.1 kHz length in seconds at other rates
        let at = |s: f64, line: Line| math::lround(s / 44100.0 * rate).clamp(1, line.cap() as i64) as usize;
        let ms = |v: f64| math::floor(v * 44.1 + 1e-6);
        let time = q.time.max(0.1);
        let spread = SPREAD[math::lround(q.diffusion).clamp(0, 10) as usize];
        let diffused = spread > 0.0;
        let initial = ms(q.initial_delay_ms);
        let reverb_delay = ms(q.reverb_delay_ms);
        self.d_loop = at(initial + LOOP_EXTRA, self.input[0]);
        self.g_loop.to(math::round(q.feedback).clamp(-63.0, 63.0) * d.feedback * FEEDBACK_UNIT, n, now);
        let half = |v: f64| math::powf(v.clamp(0.0, 1.0), 2.04);
        // the balance runs -63..63: the early reflections whole below 0, the combs whole above it
        let balance = math::round(q.balance).clamp(-63.0, 63.0);
        let (early, tank) = (half((64.0 - balance) / 64.0), half((64.0 + balance) / 64.0));

        // the early reflections and where the combs' zero lies
        let kind = q.space_type.min(1);
        let (reflections, reflect_at, tank_at) = match &d.walls {
            None => (d.reflections, 1.0, d.comb_at + reverb_delay),
            // the reference's shortest reverb delay is 4 samples
            Some(w) => (w.reflections[kind], SPACE_LEAD + w.reflect_at[kind], SPACE_LEAD + reverb_delay - 4.0),
        };
        self.refl = reflections.len();
        for s in 0..2 {
            for (k, r) in reflections.iter().enumerate() {
                let late = if r.later.on(s) { spread } else { 0.0 };
                self.d_refl[s][k] = at(initial + reflect_at + r.at[s] + late, self.input[s]);
                self.g_refl[s][k].to(early * r.gain[s], n, now);
            }
            self.low[s].low_shelf(500.0, d.walls.as_ref().map_or(0.0, |w| w.low_db[kind]), rate, n, now);
        }
        self.d_tank = at(initial + tank_at - spread, self.input[0]);

        let damp = (math::lround(q.high_damp * 10.0).clamp(1, 10) - 1) as usize;
        for i in 0..self.combs {
            let (start, len, decay_len, factor, from, later) = match &d.walls {
                None => {
                    let c = &d.combs[i];
                    (c.at + 1.0, c.len, c.decay_len, 1.0, c.from, c.later)
                }
                Some(w) => {
                    let m = q.walls_m[i / 2].clamp(0.5, MAX_WALL_M);
                    let len = (w.len)(m, if i % 2 == 1 { q.wall_vary.clamp(0.0, MAX_WALL_VARY) } else { 0.0 });
                    let (row, scale) = w.decay_row[kind][i];
                    (
                        math::floor(len / 2.0) + if EVEN_HALF.contains(&(len as u16)) { 0.0 } else { 1.0 },
                        len,
                        len,
                        scale * interp_n(w.decay_at, w.decay[row], time),
                        0,
                        if i % 2 == 0 { Right } else { Left },
                    )
                }
            };
            let line = self.comb[i];
            let g = math::powf(10.0, -3.0 * decay_len / (44100.0 * time * factor)).min(0.9999);
            self.from[i] = from;
            self.d_comb[i] = at(len, line);
            for s in 0..2 {
                self.d_out[s][i] = at(start + if later.on(s) { spread } else { 0.0 }, line);
            }
            self.g_comb[i].to(g, n, now);
            self.g_out[i].to(tank * d.comb_gain * math::sqrt(1.0 - g * g), n, now);
            match d.damping {
                Damping::LowPass => self.damp[i].low_pass(d.damp_hz[damp], rate, n, now),
                Damping::Shelf if damp == 9 => self.damp[i].low_pass(0.0, rate, n, now),
                Damping::Shelf => self.damp[i].high_shelf(d.damp_hz[damp], math::powf(g, 10.0 / (damp + 1) as f64 - 1.0), rate, n, now),
            }
        }

        let whole = if time < d.pass_whole_s { 1.0 - (d.pass_whole_s - time) * d.pass_per_s } else { 1.0 };
        let density = math::lround(q.density).clamp(0, 4) as usize;
        for k in 0..4 {
            self.on[k].to(if k < density { 1.0 } else { 0.0 }, n, now);
        }
        for s in 0..2 {
            for k in 0..2 {
                let (a, b) = (&d.passes[k], &d.passes[2 + k]);
                self.d_post[s][k] = at(if s == 1 && diffused { a.right_diffused } else { a.at[s] }, self.post[s][k]);
                self.d_pre[s][k] = at(b.at[s], self.pre[s][k]);
                self.g_post[s][k].to(a.gain[s] * whole, n, now);
                self.g_pre[s][k].to(b.gain[s] * whole, n, now);
            }
            self.hp[s].high_pass(q.hpf, rate, n, now);
            self.lp[s].low_pass(q.lpf, rate, n, now);
        }
        let mix = math::round(q.mix).clamp(-63.0, 63.0);
        let balance = ms_balance(mix);
        self.dry.to(balance.dry, n, now);
        self.wet.to(balance.wet, n, now);
        // the longest silence between two sounds: up to the combs' first, or a comb's round trip
        let longest = self.d_comb[..self.combs].iter().fold(self.d_loop, |m, &v| m.max(v));
        self.quiet = 0.1 + (self.d_tank + longest * 2) as f64 / rate;
    }

    pub fn process(&mut self, m: &mut [f32], l: &mut [f32], r: &mut [f32]) {
        let k = (self.ramping.max(0) as usize).min(l.len());
        let (l0, l1) = l.split_at_mut(k);
        let (r0, r1) = r.split_at_mut(k);
        if k > 0 {
            self.run::<true>(m, l0, r0);
        }
        if !l1.is_empty() {
            self.run::<false>(m, l1, r1);
        }
        self.ramping -= k as i32;
    }

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let mut input = self.input.map(|l| LineBuf::take(l, &mut m));
        let mut pre = self.pre.map(|q| q.map(|l| LineBuf::take(l, &mut m)));
        let mut comb = self.comb.map(|l| LineBuf::take(l, &mut m));
        let mut post = self.post.map(|q| q.map(|l| LineBuf::take(l, &mut m)));
        let (combs, refl) = (self.combs, self.refl);
        for s in 0..2 {
            assert!(self.d_loop < input[s].buf.len() && self.d_tank < input[s].buf.len() && self.d_loop >= 1 && self.d_tank >= 1);
            assert!(self.d_refl[s][..refl].iter().all(|&d| d >= 1 && d < input[s].buf.len()));
            for k in 0..2 {
                assert!(self.d_pre[s][k] >= 1 && self.d_pre[s][k] < pre[s][k].buf.len());
                assert!(self.d_post[s][k] >= 1 && self.d_post[s][k] < post[s][k].buf.len());
            }
            assert!((0..combs).all(|i| self.d_out[s][i] >= 1 && self.d_out[s][i] < comb[i].buf.len()));
        }
        assert!((0..combs).all(|i| self.d_comb[i] >= 1 && self.d_comb[i] < comb[i].buf.len()));
        let mono = self.d.mono_tank;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let back = self.g_loop.at::<RAMP>();
            let on: [f64; 4] = core::array::from_fn(|k| self.on[k].at::<RAMP>());
            let mut feed = [0.0; 2];
            let mut early = [0.0; 2];
            // SAFETY: every delay read below was asserted to lie inside its line.
            unsafe {
                for s in 0..2 {
                    let v = madd(back, input[s].read_unchecked(self.d_loop), self.hp[s].run::<RAMP>(x[s]));
                    for k in 0..refl {
                        early[s] = madd(self.g_refl[s][k].at::<RAMP>(), input[s].read_unchecked(self.d_refl[s][k]), early[s]);
                    }
                    feed[s] = self.low[s].run::<RAMP>(input[s].read_unchecked(self.d_tank));
                    input[s].push(v);
                }
                if mono {
                    feed = [0.5 * (feed[0] + feed[1]); 2];
                }
                for s in 0..if mono { 1 } else { 2 } {
                    for k in 0..2 {
                        let z = pre[s][k].read_unchecked(self.d_pre[s][k]);
                        let y = pre[s][k].allpass(self.g_pre[s][k].at::<RAMP>(), feed[s], z);
                        feed[s] = madd(on[2 + k], y - feed[s], feed[s]);
                    }
                }
                let mut y = early;
                for i in 0..combs {
                    let c = &mut comb[i];
                    let looped = self.damp[i].run::<RAMP>(c.read_unchecked(self.d_comb[i]));
                    let g = self.g_out[i].at::<RAMP>();
                    y[0] = madd(g, c.read_unchecked(self.d_out[0][i]), y[0]);
                    y[1] = madd(g, c.read_unchecked(self.d_out[1][i]), y[1]);
                    c.push(madd(self.g_comb[i].at::<RAMP>(), looped, feed[self.from[i]]));
                }
                let (dry, wet) = (self.dry.at::<RAMP>(), self.wet.at::<RAMP>());
                for (s, slot) in [(0, &mut *l), (1, &mut *r)] {
                    let mut u = y[s];
                    for k in 0..2 {
                        let z = post[s][k].read_unchecked(self.d_post[s][k]);
                        let v = post[s][k].allpass(self.g_post[s][k].at::<RAMP>(), u, z);
                        u = madd(on[k], v - u, u);
                    }
                    *slot = madd(dry, x[s], wet * self.lp[s].run::<RAMP>(u)) as f32;
                }
            }
        }
        for s in 0..2 {
            self.input[s].w = input[s].w;
            for k in 0..2 {
                self.pre[s][k].w = pre[s][k].w;
                self.post[s][k].w = post[s][k].w;
            }
        }
        for i in 0..MAX_COMBS {
            self.comb[i].w = comb[i].w;
        }
    }
}

/// `interp` for slices.
pub(crate) fn interp_n(x: &[f64], y: &[f64], v: f64) -> f64 {
    let n = x.len().min(y.len());
    let mut i = 1;
    while i + 1 < n && v > x[i] {
        i += 1;
    }
    if n < 2 || v <= x[0] {
        return y[0];
    }
    let f = ((v - x[i - 1]) / (x[i] - x[i - 1])).min(1.0);
    madd(f, y[i] - y[i - 1], y[i - 1])
}

/// The parameters of the rooms and the plate, in order.
pub mod params {
    pub const TIME: usize = 0;
    pub const DIFFUSION: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const HPF: usize = 3;
    pub const LPF: usize = 4;
    pub const REVERB_DELAY: usize = 5;
    pub const DENSITY: usize = 6;
    pub const BALANCE: usize = 7;
    pub const HIGH_DAMP: usize = 8;
    pub const FEEDBACK: usize = 9;
    pub const MIX: usize = 10;
    pub const COUNT: usize = 11;
}
/// The Space Simulator's own parameters, after the shared ones.
pub mod space_params {
    pub const WIDTH: usize = 11;
    pub const HEIGHT: usize = 12;
    pub const DEPTH: usize = 13;
    pub const WALL_VARY: usize = 14;
    pub const SPACE_TYPE: usize = 15;
    pub const COUNT: usize = 16;
}

/// A design as a kernel.
pub struct Room<const DESIGN: usize> {
    core: Core,
    last: Option<Settings>,
}
static DESIGNS: [&Design; 5] = [&SPX_ROOM, &R3_ROOM, &R3_PLATE, &SPACE, &OSCAIRN_SPACE];
/// Yamaha SPX Room.
pub type SpxRoom = Room<0>;
/// Yamaha R3 Room.
pub type R3Room = Room<1>;
/// Yamaha R3 Plate.
pub type R3Plate = Room<2>;
/// Yamaha Space Simulator.
pub type SpaceSimulator = Room<3>;
/// The neutral Space Simulator.
pub type OscairnSpace = Room<4>;

impl<const DESIGN: usize> Room<DESIGN> {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let v = |i: usize| p[i] as f64;
        let space = DESIGNS[DESIGN].walls.is_some();
        let w = |i: usize| if space { p[i] as f64 } else { 0.0 };
        let q = Settings {
            time: v(TIME),
            diffusion: round_f32(p[DIFFUSION]) as f64,
            initial_delay_ms: v(INITIAL_DELAY),
            hpf: v(HPF),
            lpf: v(LPF),
            reverb_delay_ms: v(REVERB_DELAY),
            density: round_f32(p[DENSITY]) as f64,
            balance: round_f32(p[BALANCE]) as f64,
            high_damp: v(HIGH_DAMP),
            feedback: round_f32(p[FEEDBACK]) as f64,
            mix: round_f32(p[MIX]) as f64,
            walls_m: [w(space_params::WIDTH), w(space_params::HEIGHT), w(space_params::DEPTH)],
            wall_vary: math::round(w(space_params::WALL_VARY)),
            space_type: math::round(w(space_params::SPACE_TYPE)).max(0.0) as usize,
        };
        if self.last != Some(q) {
            self.last = Some(q);
            self.core.set(&q);
        }
    }
}
impl<const DESIGN: usize> Kernel for Room<DESIGN> {
    const PARAMS: usize = if DESIGNS[DESIGN].walls.is_some() { space_params::COUNT } else { params::COUNT };
    fn memory(rate: f64) -> usize {
        Core::memory(DESIGNS[DESIGN], rate)
    }
    fn new(rate: f64) -> Self {
        Room { core: Core::new(DESIGNS[DESIGN], rate), last: None }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        self.core.process(memory, left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        self.core.quiet
    }
}
