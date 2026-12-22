// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bursts of taps: the Yamaha Gated Reverb and Reverse Reverb models and the neutral `Oscairn` ones, one kernel with a
//! [`Design`] each. Both sides are summed into one line; its taps are the reverb:
//!  - the input passes a first-order HPF and LPF, then the initial delay;
//!  - each output adds every tap of the line; room size stretches their times, Type picks one of two patterns, and
//!    Liveness flattens the gains' slope, which falls with time (gated) or rises (reverse);
//!  - diffusion only delays each tap on one of the two outputs, up to 3 ms;
//!  - density turns on up to three all-passes on each output;
//!  - the feedback returns the line a sample or two after its last tap, through a first-order low-pass (High Damp).
//!
//! Tap times and gains were read off the reference's own responses. Gains and coefficients ramp over 2 ms after a
//! change; delay times move at once.
// Measured values that happen to lie near a constant.
#![allow(clippy::approx_constant)]

use crate::cross::ms_balance;
use crate::hall::{madd, round_f32, FirstOrder, Line, LineBuf, Ramp};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const MAX_TAPS: usize = 18;
const MAX_INITIAL_S: f64 = 0.2;
const MAX_ROOM_M: f64 = 20.0;
/// How far diffusion delays a tap on its later side (samples at 44.1 kHz).
const SPREAD: [f64; 11] = [2.0, 4.0, 6.0, 9.0, 12.0, 17.0, 22.0, 32.0, 42.0, 82.0, 129.0];
/// The feedback loop is this much longer than the last tap (samples at 44.1 kHz).
const LOOP_EXTRA: f64 = 2.0;
const DAMP_HZ: [f64; 10] = [4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 9000.0, 10000.0, 11000.0, 16000.0, 20000.0];

/// One tap: its delay in the largest room (samples at 44.1 kHz) and its fall in level, a power of e by Liveness.
#[derive(Clone, Copy, Debug)]
pub struct Tap(f64, f64, bool);
/// A tap that adds, and one that subtracts.
const fn p(at: f64, fall: f64) -> Tap {
    Tap(at, fall, false)
}
const fn n(at: f64, fall: f64) -> Tap {
    Tap(at, fall, true)
}

/// What makes one of these reverbs.
pub struct Design {
    /// The two patterns of Type.
    taps: [&'static [Tap]; 2],
    /// The first tap's delay in the largest room, by pattern.
    first: [f64; 2],
    gain: f64,
    /// By Liveness 0..10, a factor on every tap's fall.
    slope: [f64; 11],
    /// The all-passes of the outputs: delay left and right, right with diffusion up, gain left and right.
    passes: [[f64; 5]; 3],
}

const SLOPE: [f64; 11] = [3.958, 2.641, 1.763, 1.275, 1.0, 0.7845, 0.5235, 0.349, 0.215, 0.127, 0.07];

/// Halves about every two steps.
const SLOPE_OSCAIRN: [f64; 11] = [4.0, 2.8, 2.0, 1.4, 1.0, 0.7, 0.5, 0.35, 0.25, 0.18, 0.125];

/// Yamaha Gated Reverb.
pub static GATED: Design = Design {
    taps: [
        &[
            p(0.0, 0.0),
            p(9260.0, 0.1002),
            p(14540.0, 0.2247),
            n(22480.0, 0.0848),
            p(26900.0, 0.3941),
            p(33060.0, 0.3103),
            n(38000.0, 0.5028),
            n(44080.0, 0.2641),
            n(49120.0, 0.6968),
            n(55120.0, 0.5465),
            n(64280.0, 0.395),
            p(70380.0, 0.5456),
            p(75040.0, 0.8187),
            p(78480.0, 0.9638),
            n(82720.0, 0.8171),
        ],
        &[
            p(0.0, 0.0),
            p(9260.0, 0.1002),
            p(14540.0, 0.2247),
            n(22480.0, 0.0848),
            p(26900.0, 0.3941),
            p(33060.0, 0.3103),
            n(38000.0, 0.5028),
            n(44080.0, 0.2641),
            n(49120.0, 0.6968),
            n(55120.0, 0.5465),
            n(64280.0, 0.395),
            p(70380.0, 0.3641),
            p(75040.0, 0.5925),
            p(78480.0, 0.177),
            n(82720.0, 0.4102),
        ],
    ],
    first: [0.0, 0.0],
    gain: 0.5,
    slope: SLOPE,
    passes: [[539.0, 539.0, 715.0, 0.6476, 0.6243], [772.0, 772.0, 772.0, 0.6123, 0.6123], [1257.0, 1257.0, 1257.0, 0.5617, 0.5617]],
};

/// Yamaha Reverse Reverb.
pub static REVERSE: Design = Design {
    taps: [
        &[
            p(0.0, 5.4834),
            n(1260.0, 5.2596),
            n(7020.0, 5.0576),
            n(8400.0, 4.6702),
            p(12960.0, 4.475),
            p(18320.0, 4.133),
            n(21720.0, 3.8075),
            n(23640.0, 3.5182),
            p(27880.0, 3.2377),
            p(34000.0, 2.9893),
            p(37300.0, 2.6481),
            n(40160.0, 2.3421),
            p(44520.0, 2.0755),
            p(48020.0, 1.7675),
            p(51640.0, 1.4438),
            n(55880.0, 1.1771),
            p(60740.0, 0.887),
            p(69580.0, 0.0),
        ],
        &[
            p(0.0, 5.0584),
            n(8200.0, 4.6646),
            n(14280.0, 4.4812),
            n(18260.0, 4.1336),
            p(23180.0, 3.6578),
            p(28120.0, 3.3758),
            n(30680.0, 3.109),
            n(33420.0, 2.8724),
            p(36340.0, 2.4392),
            p(39320.0, 2.1643),
            p(43220.0, 1.8402),
            n(45500.0, 1.4404),
            p(47100.0, 1.384),
            p(50180.0, 1.0874),
            p(53180.0, 0.8193),
            n(55200.0, 0.3482),
            p(57420.0, 0.3782),
            p(61180.0, 0.1333),
        ],
    ],
    first: [5240.0, 5242.0],
    gain: 0.5,
    slope: SLOPE,
    passes: [[381.0, 381.0, 386.0, 0.5484, 0.5484], [254.0, 254.0, 254.0, 0.4937, 0.4937], [865.0, 865.0, 865.0, 0.436, 0.436]],
};

/// The neutral gate: evenly spread taps, jittered by the golden ratio; Type B falls half as fast.
pub static OSCAIRN_GATED: Design = Design {
    taps: [
        &[
            p(0.0, 0.0),
            p(5729.0, 0.06),
            p(9606.0, 0.12),
            p(17188.0, 0.18),
            n(21065.0, 0.24),
            n(24942.0, 0.3),
            n(32523.0, 0.36),
            p(36400.0, 0.42),
            p(43982.0, 0.48),
            p(47859.0, 0.54),
            p(51736.0, 0.6),
            n(59317.0, 0.66),
            n(63194.0, 0.72),
            n(67071.0, 0.78),
            p(74653.0, 0.84),
            p(79380.0, 0.9),
        ],
        &[
            p(0.0, 0.0),
            n(6063.0, 0.03),
            n(9940.0, 0.06),
            n(17522.0, 0.09),
            p(21399.0, 0.12),
            p(25276.0, 0.15),
            p(32857.0, 0.18),
            p(36734.0, 0.21),
            n(40611.0, 0.24),
            n(48193.0, 0.27),
            n(52070.0, 0.3),
            p(59651.0, 0.33),
            p(63528.0, 0.36),
            p(67405.0, 0.39),
            p(74987.0, 0.42),
            n(79380.0, 0.45),
        ],
    ],
    first: [0.0, 0.0],
    gain: 0.48,
    slope: SLOPE_OSCAIRN,
    passes: [[523.0, 541.0, 547.0, 0.6, 0.6], [769.0, 787.0, 787.0, 0.6, 0.6], [1249.0, 1259.0, 1259.0, 0.55, 0.55]],
};

/// The neutral reverse: the same grid, rising evenly in dB (Type A) or faster towards the end (Type B).
pub static OSCAIRN_REVERSE: Design = Design {
    taps: [
        &[
            p(0.0, 5.5),
            p(5179.0, 5.18),
            p(8220.0, 4.85),
            n(11261.0, 4.53),
            n(17207.0, 4.21),
            n(20248.0, 3.88),
            p(26194.0, 3.56),
            p(29235.0, 3.24),
            p(32276.0, 2.91),
            p(38222.0, 2.59),
            n(41263.0, 2.26),
            n(44304.0, 1.94),
            n(50250.0, 1.62),
            p(53291.0, 1.29),
            p(59237.0, 0.97),
            p(62278.0, 0.65),
            p(65319.0, 0.32),
            n(70560.0, 0.0),
        ],
        &[
            p(0.0, 5.0),
            n(4761.0, 4.57),
            n(7422.0, 4.14),
            p(10083.0, 3.74),
            p(15286.0, 3.34),
            p(17946.0, 2.97),
            p(20607.0, 2.6),
            n(25810.0, 2.26),
            n(28471.0, 1.93),
            n(33674.0, 1.61),
            p(36334.0, 1.32),
            p(38995.0, 1.05),
            p(44198.0, 0.8),
            p(46859.0, 0.57),
            n(52062.0, 0.37),
            n(54722.0, 0.2),
            n(57383.0, 0.07),
            p(61740.0, 0.0),
        ],
    ],
    first: [4410.0, 4410.0],
    gain: 0.48,
    slope: SLOPE_OSCAIRN,
    passes: [[379.0, 383.0, 389.0, 0.55, 0.55], [251.0, 257.0, 257.0, 0.5, 0.5], [859.0, 863.0, 863.0, 0.45, 0.45]],
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    kind: usize,
    room_m: f64,
    diffusion: usize,
    initial_delay_ms: f64,
    feedback: f64,
    hpf: f64,
    lpf: f64,
    liveness: usize,
    density: usize,
    high_damp: usize,
    mix: f64,
}

/// The parameters, in order.
pub mod params {
    pub const TYPE: usize = 0;
    pub const ROOM_SIZE: usize = 1;
    pub const DIFFUSION: usize = 2;
    pub const INITIAL_DELAY: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const HPF: usize = 5;
    pub const LPF: usize = 6;
    pub const LIVENESS: usize = 7;
    pub const DENSITY: usize = 8;
    pub const HIGH_DAMP: usize = 9;
    pub const MIX: usize = 10;
    pub const COUNT: usize = 11;
}

/// A design as a kernel.
pub struct Burst<const DESIGN: usize> {
    rate: f64,
    fade_len: i32,
    ramping: i32,
    line: Line,
    pass: [[Line; 3]; 2],
    taps: usize,
    d_taps: [[usize; MAX_TAPS]; 2],
    d_loop: usize,
    d_pass: [[usize; 3]; 2],
    g_taps: [Ramp; MAX_TAPS],
    g_loop: Ramp,
    g_pass: [[Ramp; 3]; 2],
    on: [Ramp; 3],
    dry: Ramp,
    wet: Ramp,
    hp: FirstOrder,
    lp: FirstOrder,
    damp: FirstOrder,
    last: Option<Settings>,
}
static DESIGNS: [&Design; 4] = [&GATED, &REVERSE, &OSCAIRN_GATED, &OSCAIRN_REVERSE];
pub type GatedReverb = Burst<0>;
pub type ReverseReverb = Burst<1>;
pub type OscairnGated = Burst<2>;
pub type OscairnReverse = Burst<3>;

fn cap(samples_44: f64, rate: f64) -> usize {
    math::ceil(samples_44 / 44100.0 * rate) as usize + 3
}

impl<const DESIGN: usize> Burst<DESIGN> {
    fn lengths(rate: f64) -> (usize, [usize; 3]) {
        let d = DESIGNS[DESIGN];
        let last = (0..2).fold(0.0f64, |m, t| d.taps[t].iter().fold(m, |m, tap| m.max(d.first[t] + tap.0)));
        (cap(MAX_INITIAL_S * 44100.0 + last + SPREAD[10] + LOOP_EXTRA + 1.0, rate), d.passes.map(|p| cap(p[0].max(p[1]).max(p[2]), rate)))
    }

    fn set(&mut self, q: &Settings) {
        let d = DESIGNS[DESIGN];
        let now = self.last.is_none();
        self.last = Some(*q);
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let rate = self.rate;
        // delays keep their 44.1 kHz length in seconds at other rates
        let at = |s: f64, line: Line| math::lround(s / 44100.0 * rate).clamp(1, line.cap() as i64) as usize;
        let initial = math::floor(q.initial_delay_ms * 44.1 + 1e-6);
        let scale = q.room_m.clamp(0.0, MAX_ROOM_M) / MAX_ROOM_M;
        let spread = SPREAD[q.diffusion];
        let taps = d.taps[q.kind];
        self.taps = taps.len();
        let mut last = 0.0;
        for (k, tap) in taps.iter().enumerate() {
            last = initial + math::floor((d.first[q.kind] + tap.0) * scale + 1e-3);
            for s in 0..2 {
                // one more: the line is pushed before it is read
                self.d_taps[s][k] = at(last + if k % 2 != s { spread } else { 0.0 }, self.line) + 1;
            }
            let g = d.gain * math::powf(core::f64::consts::E, -tap.1 * d.slope[q.liveness]);
            self.g_taps[k].to(if tap.2 { -g } else { g }, n, now);
        }
        for g in &mut self.g_taps[taps.len()..] {
            g.to(0.0, 1, true);
        }
        self.d_loop = at(last + LOOP_EXTRA, self.line);
        self.g_loop.to(q.feedback * 516.0 / 32768.0, n, now);
        for k in 0..3 {
            let p = &d.passes[k];
            self.on[k].to(if k < q.density { 1.0 } else { 0.0 }, n, now);
            for s in 0..2 {
                self.d_pass[s][k] = at(if s == 1 && q.diffusion > 0 { p[2] } else { p[s] }, self.pass[s][k]);
                self.g_pass[s][k].to(p[3 + s], n, now);
            }
        }
        self.hp.high_pass(q.hpf, rate, n, now);
        self.lp.low_pass(q.lpf, rate, n, now);
        self.damp.low_pass(DAMP_HZ[q.high_damp], rate, n, now);
        let balance = ms_balance(q.mix);
        self.dry.to(balance.dry, n, now);
        self.wet.to(balance.wet, n, now);
    }

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let mut line = LineBuf::take(self.line, &mut m);
        let mut pass = self.pass.map(|q| q.map(|l| LineBuf::take(l, &mut m)));
        let taps = self.taps;
        assert!(self.d_taps.iter().all(|d| d[..taps].iter().all(|&d| d >= 1 && d <= line.buf.len())));
        assert!(self.d_loop >= 1 && self.d_loop <= line.buf.len());
        assert!((0..2).all(|s| (0..3).all(|k| self.d_pass[s][k] >= 1 && self.d_pass[s][k] <= pass[s][k].buf.len())));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let input = self.lp.run::<RAMP>(self.hp.run::<RAMP>(0.5 * (x[0] + x[1])));
            let on: [f64; 3] = core::array::from_fn(|k| self.on[k].at::<RAMP>());
            let (dry, wet) = (self.dry.at::<RAMP>(), self.wet.at::<RAMP>());
            // SAFETY: every delay read below was asserted to lie inside its line.
            unsafe {
                let back = self.damp.run::<RAMP>(line.read_unchecked(self.d_loop));
                line.push(madd(self.g_loop.at::<RAMP>(), back, input));
                let mut y = [0.0; 2];
                for k in 0..taps {
                    let g = self.g_taps[k].at::<RAMP>();
                    y[0] = madd(g, line.read_unchecked(self.d_taps[0][k]), y[0]);
                    y[1] = madd(g, line.read_unchecked(self.d_taps[1][k]), y[1]);
                }
                for (s, slot) in [(0, &mut *l), (1, &mut *r)] {
                    let mut u = y[s];
                    for k in 0..3 {
                        let z = pass[s][k].read_unchecked(self.d_pass[s][k]);
                        let v = pass[s][k].allpass(self.g_pass[s][k].at::<RAMP>(), u, z);
                        u = madd(on[k], v - u, u);
                    }
                    *slot = madd(dry, x[s], wet * u) as f32;
                }
            }
        }
        self.line.w = line.w;
        for s in 0..2 {
            for k in 0..3 {
                self.pass[s][k].w = pass[s][k].w;
            }
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let step = |i: usize, max: f32| round_f32(p[i]).clamp(0.0, max) as usize;
        let q = Settings {
            kind: step(TYPE, 1.0),
            room_m: p[ROOM_SIZE] as f64,
            diffusion: step(DIFFUSION, 10.0),
            initial_delay_ms: p[INITIAL_DELAY] as f64,
            feedback: (round_f32(p[FEEDBACK]) as f64).clamp(-63.0, 63.0),
            hpf: p[HPF] as f64,
            lpf: p[LPF] as f64,
            liveness: step(LIVENESS, 10.0),
            density: step(DENSITY, 3.0),
            high_damp: (math::lround(p[HIGH_DAMP] as f64 * 10.0).clamp(1, 10) - 1) as usize,
            mix: (round_f32(p[MIX]) as f64).clamp(-63.0, 63.0),
        };
        if self.last != Some(q) {
            self.set(&q);
        }
    }
}

impl<const DESIGN: usize> Kernel for Burst<DESIGN> {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        let (line, pass) = Self::lengths(rate);
        line + 2 * pass.iter().sum::<usize>()
    }
    fn new(rate: f64) -> Self {
        let (line, pass) = Self::lengths(rate);
        Burst {
            rate,
            fade_len: (math::lround(0.002 * rate) as i32).max(1),
            ramping: 0,
            line: Line { len: line, w: 0 },
            pass: [pass.map(|len| Line { len, w: 0 }); 2],
            taps: 0,
            d_taps: [[1; MAX_TAPS]; 2],
            d_loop: 1,
            d_pass: [[1; 3]; 2],
            g_taps: Default::default(),
            g_loop: Ramp::default(),
            g_pass: Default::default(),
            on: Default::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            hp: FirstOrder::default(),
            lp: FirstOrder::default(),
            damp: FirstOrder::default(),
            last: None,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..Self::memory(self.rate)].fill(0.0);
        self.line.w = 0;
        for l in self.pass.iter_mut().flatten() {
            l.w = 0;
        }
        for f in [&mut self.hp, &mut self.lp, &mut self.damp] {
            f.clear();
        }
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let k = (self.ramping.max(0) as usize).min(BLOCK);
        let (l0, l1) = left.split_at_mut(k);
        let (r0, r1) = right.split_at_mut(k);
        if k > 0 {
            self.run::<true>(memory, l0, r0);
        }
        if !l1.is_empty() {
            self.run::<false>(memory, l1, r1);
        }
        self.ramping -= k as i32;
    }
    /// A sound is over once it left the last tap and the loop.
    fn quiet_seconds(&self) -> f64 {
        0.1 + self.d_loop as f64 / self.rate
    }
}
