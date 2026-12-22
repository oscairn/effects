// SPDX-License-Identifier: AGPL-3.0-or-later
//! Damper resonance: the Yamaha Damper Resonance model and the neutral `Oscairn` one, one kernel with a [`Design`]
//! each. It stands for the strings of a piano whose dampers are up, which every note played makes ring:
//!  - both inputs, summed, pass a fixed tone filter into five feedback lines whose returns are mixed by a Householder
//!    matrix, its common part through a low-pass;
//!  - each line's return passes a shelf that decays the highs faster, times a gain the damper sets: the further the
//!    dampers are lifted, the longer the strings ring and the louder they are heard;
//!  - one line holds an all-pass whose gain a slow sine moves, so the resonance never stands still;
//!  - one tap of every line, through two all-passes, makes each output.
//!
//! The damper is a parameter rather than a pedal because these plugins take no MIDI: a host maps the sustain pedal to it.
//! The delays, gains and filters of the Yamaha model were read off the reference's own responses.
use crate::comb_room::interp_n;
use crate::cross::ms_balance;
use crate::eq::DESIGN_RATE;
use crate::hall::{madd, round_f32, FirstOrder, Line, LineBuf, Ramp};
use crate::math::{self, PI};
use crate::sections::{bilinear, high_pass1, moved, scaled, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

const LINES: usize = 5;
/// The damper parameter's top: the pedal all the way down.
const DAMPER_MAX: f64 = 127.0;
/// The outputs' level closes in on a new damper setting with this time constant (s); the loops follow within 2 ms.
const LEVEL_S: f64 = 0.032;

/// A model's constants. Delays are samples at 44.1 kHz.
pub struct Design {
    loops: [f64; LINES],
    /// Where each output hears each line, reckoned from the line's input.
    taps: [[f64; LINES]; 2],
    /// The lines' loop gains with the dampers down, and the factor on them with the dampers up; geometric between.
    gain: [f64; LINES],
    lift: f64,
    /// The loop's shelf: its poles' corner and its gain at the top.
    shelf: (f64, f64),
    /// The low-pass on the matrix's common part.
    common_hz: f64,
    /// The all-pass in front of a line: which line, its delay (a part of the line's), its gain's centre and swing, and
    /// the swing's period (s). The gain never falls below 0.
    moving: (usize, f64, f64, f64, f64),
    /// The outputs' level with the dampers down, and what the damper makes of it at `level_at`.
    level: f64,
    level_at: &'static [f64],
    level_by: &'static [f64],
    /// The tone filter: high-pass; low shelf (its poles' corner, its gain at DC); peak (Hz, Q, dB); high shelf (its poles'
    /// corner, its gain at the top).
    high_pass_hz: f64,
    low: (f64, f64),
    peak: (f64, f64, f64),
    high: (f64, f64),
    /// The outputs' all-passes, delay and gain.
    passes: [[(f64, f64); 2]; 2],
}

const YAMAHA: Design = Design {
    loops: [3079.0, 2753.0, 2988.0, 2801.0, 2657.0],
    // 64 samples more than the reference's first echo needs: its wet sound runs that much behind its dry one
    taps: [[1951.0, 2521.0, 3416.0, 3769.0, 4243.0], [2967.0, 2218.0, 1969.0, 4077.0, 3366.0]],
    gain: [0.714, 0.7217, 0.7215, 0.7204, 0.7227],
    lift: 4.0 / 3.0,
    shelf: (3610.0, 0.6884),
    common_hz: 8000.0,
    moving: (2, 355.0, 0.112, 0.4995, 4.7555),
    level: 0.0433,
    level_at: &[0.0, 8.0, 16.0, 24.0, 32.0, 40.0, 48.0, 56.0, 64.0, 72.0, 80.0, 88.0, 96.0, 104.0, 112.0, 120.0, 127.0],
    level_by: &[1.0, 1.007, 1.0228, 1.052, 1.1178, 1.2497, 1.4625, 1.8338, 2.2625, 2.6915, 3.0606, 3.2777, 3.4113, 3.4788, 3.5103, 3.5296, 3.54],
    high_pass_hz: 2.5,
    low: (177.0, 0.848),
    peak: (266.0, 1.15, -1.12),
    high: (7033.0, 0.546),
    passes: [[(825.0, 0.676), (1063.0, 0.6204)], [(847.0, 0.669), (1071.0, 0.6204)]],
};

const OSCAIRN: Design = Design {
    loops: [3307.0, 2539.0, 2843.0, 3121.0, 2281.0],
    taps: [[1409.0, 2027.0, 2683.0, 3559.0, 3191.0], [2333.0, 1583.0, 3463.0, 2099.0, 2897.0]],
    gain: [0.70; LINES],
    lift: 1.36,
    shelf: (4200.0, 0.62),
    common_hz: 9000.0,
    moving: (1, 401.0, 0.25, 0.25, 6.3),
    level: 0.05,
    level_at: &[0.0, 32.0, 64.0, 96.0, 127.0],
    level_by: &[1.0, 1.25, 2.0, 2.75, 3.0],
    high_pass_hz: 20.0,
    low: (200.0, 0.8),
    peak: (500.0, 0.8, 1.0),
    high: (6000.0, 0.5),
    passes: [[(613.0, 0.6), (977.0, 0.6)], [(661.0, 0.6), (941.0, 0.6)]],
};

/// The parameters, in order.
pub mod params {
    pub const DAMPER: usize = 0;
    pub const MIX: usize = 1;
    pub const COUNT: usize = 2;
}

/// A design as a kernel.
pub struct Damper<const DESIGN: usize> {
    rate: f64,
    lines: [Line; LINES],
    moving: Line,
    passes: [[Line; 2]; 2],
    d_loop: [usize; LINES],
    d_tap: [[usize; LINES]; 2],
    d_moving: usize,
    d_pass: [[usize; 2]; 2],
    gain: [Ramp; LINES],
    level: f64,
    level_to: f64,
    dry: Ramp,
    wet: Ramp,
    shelf: [FirstOrder; LINES],
    common: FirstOrder,
    tone: [Section; 4],
    tone_z: [[f64; 2]; 4],
    /// The sine's phase in turns; it runs on whatever plays.
    phase: f64,
    last: Option<(f32, f32)>,
}
static DESIGNS: [&Design; 2] = [&YAMAHA, &OSCAIRN];
/// Yamaha Damper Resonance.
pub type DamperResonance = Damper<0>;
/// The neutral damper resonance.
pub type OscairnDamper = Damper<1>;

impl<const DESIGN: usize> Damper<DESIGN> {
    const D: &'static Design = DESIGNS[DESIGN];

    /// The lines' lengths, one more than their longest delay: the feedback lines, the moving all-pass, the outputs'.
    fn lengths(rate: f64) -> ([usize; LINES], usize, [[usize; 2]; 2]) {
        let d = Self::D;
        let len = |samples: f64| math::ceil(samples / 44100.0 * rate) as usize + 2;
        (core::array::from_fn(|i| len(d.loops[i].max(d.taps[0][i]).max(d.taps[1][i]))), len(d.moving.1), d.passes.map(|side| side.map(|p| len(p.0))))
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let q = (p[params::DAMPER], round_f32(p[params::MIX]));
        if !now && self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        let d = Self::D;
        let n = (math::lround(0.002 * self.rate) as i32).max(1);
        let damper = (q.0 as f64).clamp(0.0, DAMPER_MAX);
        let lift = math::powf(d.lift, damper / DAMPER_MAX);
        for i in 0..LINES {
            self.gain[i].to(d.gain[i] * lift, n, now);
        }
        self.level_to = d.level * interp_n(d.level_at, d.level_by, damper);
        if now {
            self.level = self.level_to;
        }
        let mix = ms_balance((q.1 as f64).clamp(-63.0, 63.0));
        self.dry.to(mix.dry, n, now);
        self.wet.to(mix.wet, n, now);
    }

    /// The moving all-pass's gain at the phase.
    fn moved_gain(&self) -> f64 {
        let (_, _, centre, swing, _) = Self::D.moving;
        (centre + swing * math::sin(2.0 * PI * self.phase)).max(0.0)
    }
}

impl<const DESIGN: usize> Kernel for Damper<DESIGN> {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        let (lines, moving, passes) = Self::lengths(rate);
        lines.iter().sum::<usize>() + moving + passes.iter().flatten().sum::<usize>()
    }
    fn new(rate: f64) -> Self {
        let d = Self::D;
        let line = |len: usize| Line { len, w: 0 };
        let (lines, moving, passes) = Self::lengths(rate);
        // delays keep their 44.1 kHz length in seconds at other rates
        let at = |samples: f64| math::lround(samples / 44100.0 * rate).max(1) as usize;
        // the all-pass in front of its line is a part of the line's delay
        let short = |i: usize| if i == d.moving.0 { at(d.moving.1) } else { 0 };
        let first = |design: &dyn Fn(&mut FirstOrder)| {
            let mut f = FirstOrder::default();
            design(&mut f);
            f
        };
        // a low shelf is the high shelf of the inverse gain, scaled
        let shelf = |hz: f64, g: f64| {
            let k = math::tan(PI * hz / DESIGN_RATE);
            [(k + g) / (k + 1.0), (k - g) / (k + 1.0), 0.0, (k - 1.0) / (k + 1.0), 0.0]
        };
        let peak = |hz: f64, q: f64, db: f64| {
            let (k, a) = (math::tan(PI * hz / DESIGN_RATE), math::powf(10.0, db / 40.0));
            bilinear([k * k, k * a / q, 1.0], [k * k, k / (a * q), 1.0])
        };
        Damper {
            rate,
            lines: lines.map(line),
            moving: line(moving),
            passes: passes.map(|side| side.map(line)),
            d_loop: core::array::from_fn(|i| at(d.loops[i]) - short(i)),
            d_tap: core::array::from_fn(|s| core::array::from_fn(|i| at(d.taps[s][i]) - short(i))),
            d_moving: at(d.moving.1),
            d_pass: d.passes.map(|side| side.map(|p| at(p.0))),
            gain: Default::default(),
            level: 0.0,
            level_to: 0.0,
            dry: Ramp::default(),
            wet: Ramp::default(),
            shelf: [first(&|f| f.high_shelf(d.shelf.0, d.shelf.1, rate, 1, true)); LINES],
            common: first(&|f| f.low_pass(d.common_hz, rate, 1, true)),
            tone: [
                high_pass1(d.high_pass_hz, rate),
                moved(scaled(shelf(d.low.0, 1.0 / d.low.1), d.low.1), rate),
                moved(peak(d.peak.0, d.peak.1, d.peak.2), rate),
                moved(shelf(d.high.0, d.high.1), rate),
            ],
            tone_z: [[0.0; 2]; 4],
            phase: 0.0,
            last: None,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..Self::memory(self.rate)].fill(0.0);
        for l in self.lines.iter_mut().chain([&mut self.moving]).chain(self.passes.iter_mut().flatten()) {
            l.w = 0;
        }
        for f in self.shelf.iter_mut().chain([&mut self.common]) {
            f.clear();
        }
        self.tone_z = [[0.0; 2]; 4];
        self.phase = 0.0;
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let mut m = memory;
        let mut lines = self.lines.map(|l| LineBuf::take(l, &mut m));
        let mut moving = LineBuf::take(self.moving, &mut m);
        let mut passes = self.passes.map(|side| side.map(|l| LineBuf::take(l, &mut m)));
        for i in 0..LINES {
            assert!([self.d_loop[i], self.d_tap[0][i], self.d_tap[1][i]].iter().all(|&d| d >= 1 && d < lines[i].buf.len()));
        }
        assert!(self.d_moving >= 1 && self.d_moving < moving.buf.len());
        for (line, &d) in passes.iter().flatten().zip(self.d_pass.iter().flatten()) {
            assert!(d >= 1 && d < line.buf.len());
        }
        let mut turn = self.moved_gain();
        self.phase += BLOCK as f64 / (Self::D.moving.4 * self.rate);
        self.phase -= math::floor(self.phase);
        let turn_step = (self.moved_gain() - turn) / BLOCK as f64;
        let level_step = 1.0 - math::exp(-1.0 / (LEVEL_S * self.rate));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let mut u = 0.5 * (x[0] + x[1]);
            for (s, z) in self.tone.iter().zip(&mut self.tone_z) {
                let y = madd(s[0], u, z[0]);
                *z = [s[1] * u - s[3] * y + z[1], s[2] * u - s[4] * y];
                u = y;
            }
            turn += turn_step;
            // SAFETY: every delay read below was asserted to lie inside its line.
            unsafe {
                let back: [f64; LINES] = core::array::from_fn(|i| self.gain[i].next() * self.shelf[i].run::<false>(lines[i].read_unchecked(self.d_loop[i])));
                let common = 2.0 / LINES as f64 * self.common.run::<false>(back.iter().sum());
                let heard: [f64; 2] = core::array::from_fn(|s| (0..LINES).map(|i| lines[i].read_unchecked(self.d_tap[s][i])).sum());
                for i in 0..LINES {
                    let mut v = u + back[i] - common;
                    if i == Self::D.moving.0 {
                        let z = moving.read_unchecked(self.d_moving);
                        v = moving.allpass(-turn, v, z);
                    }
                    lines[i].push(v);
                }
                self.level += level_step * (self.level_to - self.level);
                let (dry, wet) = (self.dry.next(), self.wet.next());
                for (s, slot) in [(0, &mut *l), (1, &mut *r)] {
                    let mut y = heard[s];
                    for k in 0..2 {
                        let z = passes[s][k].read_unchecked(self.d_pass[s][k]);
                        y = passes[s][k].allpass(Self::D.passes[s][k].1, y, z);
                    }
                    *slot = madd(dry, x[s], wet * self.level * y) as f32;
                }
            }
        }
        for i in 0..LINES {
            self.lines[i].w = lines[i].w;
        }
        self.moving.w = moving.w;
        for (line, buf) in self.passes.iter_mut().flatten().zip(passes.iter().flatten()) {
            line.w = buf.w;
        }
    }
    /// Up to the first tap of a line, or once round the longest.
    fn quiet_seconds(&self) -> f64 {
        0.1 + 2.0 * self.lines.iter().map(|l| l.len).max().unwrap_or(0) as f64 / self.rate
    }
}
