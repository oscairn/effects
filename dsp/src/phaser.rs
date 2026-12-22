// SPDX-License-Identifier: AGPL-3.0-or-later
//! Phasers: a chain of first-order all-pass sections whose corner an LFO sweeps, mixed with the dry signal.
//!
//! [`VcmPhaserStereo`] and [`VcmPhaserMono`] follow laws fitted to renders of the reference at 44.1 kHz (see
//! `data/measurements/phaser-flanger/README.md`); [`OscairnPhaser`] is the neutral design on the stereo parameters.
//!
//! Each channel runs `dry * x + wet * chain`. Feedback is taken after part of the chain and solved within the sample:
//! the loop's response to its own states is known before the input is, so only the instantaneous part is iterated.
//! The reference stops after two (stereo) or three (mono) passes, which is audible at the top of the spectrum with
//! high feedback, so its kernels do too; the neutral one solves the loop exactly.
use crate::eq::{Biquad, DESIGN_RATE};
use crate::flanger::glide;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value, RampedBand, FADE_SECONDS};
use crate::sections::moved;
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const SPEED: usize = 0;
    pub const MANUAL: usize = 1;
    pub const DEPTH: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const STAGE: usize = 4;
    pub const MODE: usize = 5;
    pub const COLOR: usize = 6;
    /// The stereo models' only; the mono model has no spread.
    pub const SPREAD: usize = 7;
}

const MAX_STAGES: usize = 16;
const NOMINAL_DRY: f64 = 0.72863;
const NOMINAL_WET: f64 = 0.68480;
const DRY_LOW_CUT_HZ: f64 = 19.94;
/// Loop gain per step of Feedback, above the loop's own shelf.
const LOOP_PER_STEP: f64 = 0.007147;
/// The loop's shelf (zero, pole): 0.34 dB more below it.
const LOOP_SHELF_HZ: (f64, f64) = (2842.0, 2709.0);

/// The corner of every swept section against the Manual position, a point every 8 steps (the last at 127).
const MANUAL_HZ: [f64; 17] =
    [95.94, 141.46, 207.88, 302.97, 437.52, 624.00, 875.61, 1205.37, 1623.98, 2137.31, 2747.73, 3451.94, 4244.42, 5117.04, 6062.00, 7069.96, 7999.21];

fn manual_hz(position: f64) -> f64 {
    let p = position.clamp(0.0, 127.0);
    let k = (p / 8.0) as usize;
    let span = if k == 15 { 7.0 } else { 8.0 };
    MANUAL_HZ[k] * math::powf(MANUAL_HZ[k + 1] / MANUAL_HZ[k], (p - 8.0 * k as f64) / span)
}

/// A first-order all-pass's coefficient: +1 at DC, 90 degrees at `hz`, -1 at Nyquist.
fn allpass(hz: f64, rate: f64) -> f64 {
    let t = math::tan(PI * hz.min(0.45 * rate) / rate);
    (t - 1.0) / (t + 1.0)
}

/// What a Stage and Mode choice wires up.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    /// Sections at the swept corner and at the fixed Color corner.
    stages: [usize; 2],
    /// Of those, the ones inside the feedback loop.
    looped: [usize; 2],
    /// The loop's sign: a loop round the whole chain feeds back in phase.
    sign: f64,
    /// How fast Feedback turns the mix from dry to wet.
    tilt: f64,
    /// The loop's low shelf (zero, pole) in Hz.
    low: (f64, f64),
    /// The wet path's low cuts in Hz (0: none).
    cut: [f64; 2],
}

const fn shape(stages: [usize; 2], looped: [usize; 2], sign: f64, tilt: f64, low: (f64, f64), cut: [f64; 2]) -> Shape {
    Shape { stages, looped, sign, tilt, low, cut }
}

const WHOLE: f64 = 0.0065;
/// `[stage][mode]`.
const STEREO: [[Shape; 2]; 4] = [
    [shape([4, 0], [2, 0], 1.0, 0.0, (20.0, 40.0), [40.0, 0.0]), shape([4, 0], [4, 0], -1.0, WHOLE, (26.0, 129.0), [123.0, 0.0])],
    [shape([6, 0], [6, 0], -1.0, WHOLE, (9.0, 146.0), [133.0, 24.0]), shape([4, 2], [4, 2], -1.0, WHOLE, (43.0, 140.0), [115.0, 0.0])],
    [shape([8, 0], [4, 0], 1.0, 0.0, (20.0, 40.0), [40.0, 0.0]), shape([6, 2], [5, 1], 1.0, 0.0032, (27.0, 40.0), [31.0, 0.0])],
    [shape([6, 4], [5, 1], 1.0, 0.00147, (26.0, 40.0), [32.0, 0.0]), shape([10, 0], [5, 0], -1.0, 0.0, (0.0, 120.0), [120.0, 20.0])],
];
const MONO: [[Shape; 2]; 6] = [
    [shape([4, 0], [2, 0], 1.0, 0.0, (20.0, 40.0), [40.0, 0.0]), shape([4, 0], [4, 0], -1.0, WHOLE, (5.0, 211.0), [43.0, 18.0])],
    [shape([6, 0], [6, 0], -1.0, WHOLE, (9.0, 146.0), [133.0, 24.0]), shape([4, 2], [4, 2], -1.0, WHOLE, (39.0, 177.0), [30.0, 30.0])],
    [shape([8, 0], [8, 0], -1.0, WHOLE, (2.0, 140.0), [136.0, 21.0]), shape([5, 3], [5, 3], -1.0, WHOLE, (41.0, 179.0), [30.0, 30.0])],
    [shape([6, 4], [5, 1], 1.0, 0.00147, (26.0, 40.0), [32.0, 0.0]), shape([10, 0], [8, 0], 1.0, 0.00147, (25.0, 38.0), [32.0, 0.0])],
    [shape([12, 0], [6, 0], 1.0, 0.0, (20.0, 40.0), [40.0, 0.0]), shape([8, 4], [7, 1], 1.0, 0.00147, (25.0, 40.0), [33.0, 0.0])],
    [shape([16, 0], [8, 0], 1.0, 0.0, (20.0, 40.0), [40.0, 0.0]), shape([8, 8], [7, 1], 1.0, 0.00147, (23.0, 41.0), [35.0, 0.0])],
];
/// The mono model's Mode 3 is one of the other two modes (the first number) through a fixed tone filter at
/// 44.1 kHz: b0, b1, b2, a1, a2.
const MONO_TONE: [(usize, [f64; 5]); 6] = [
    (1, [0.550177, -0.458860, -0.034565, -0.956421, -0.011704]),
    (0, [0.880547, -0.574108, -0.028215, -0.602905, -0.176067]),
    (1, [0.781958, -0.842266, 0.122187, -0.957886, 0.001751]),
    (0, [1.039101, -1.400119, 0.406916, -1.183838, 0.211204]),
    (0, [1.182109, -1.685791, 0.541414, -1.269531, 0.287351]),
    (0, [1.080923, -1.603432, 0.566309, -1.351563, 0.384427]),
];
const STAGES: [usize; 4] = [4, 6, 8, 10];

/// `(1 - zero/z) / (1 - pole/z)`, split so that a loop can ask for its output before its input is known.
#[derive(Clone, Copy, Default)]
struct Section {
    zero: f64,
    pole: f64,
    s: f64,
}
impl Section {
    fn at(zero_hz: f64, pole_hz: f64, rate: f64) -> Self {
        Section { zero: math::exp(-2.0 * PI * zero_hz / rate), pole: math::exp(-2.0 * PI * pole_hz / rate), s: 0.0 }
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = x + self.s;
        self.s = self.pole * y - self.zero * x;
        y
    }
}

/// First-order bilinear high-pass; 0 Hz passes everything.
#[derive(Clone, Copy, Default)]
struct LowCut {
    gain: f64,
    pole: f64,
    x: f64,
    y: f64,
}
impl LowCut {
    fn at(hz: f64, rate: f64) -> Self {
        let t = math::tan(PI * hz / rate);
        LowCut { gain: 1.0 / (1.0 + t), pole: (1.0 - t) / (1.0 + t), x: 0.0, y: 0.0 }
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.y = self.gain * (x - self.x) + self.pole * self.y;
        self.x = x;
        self.y
    }
}

#[derive(Clone, Copy, Default)]
struct Channel {
    /// All-pass coefficients (swept, Color) and their steps through the block.
    c: [f64; 2],
    step: [f64; 2],
    stage: [f64; MAX_STAGES],
    low: Section,
    shelf: Section,
    fed: f64,
    previous: f64,
    cut: [LowCut; 2],
    dry_cut: LowCut,
}

const STEREO_MODEL: u8 = 0;
const MONO_MODEL: u8 = 1;
const NEUTRAL: u8 = 2;

pub struct Phaser<const KIND: u8> {
    rate: f64,
    fade_len: i32,
    last: [f32; 8],
    shape: Shape,
    /// The mono model's tone filter over the whole output, flat outside Mode 3.
    tone: RampedBand,
    /// The Stage and Mode in use; a change fades the wet path out, rewires, and fades it back in.
    wired: (usize, usize),
    leaving: bool,
    gate: Ramp,
    cycles: f64,
    lfo: f64,
    glide: f64,
    sweep: Ramp,
    floor: Ramp,
    color_hz: Ramp,
    spread: Ramp,
    k: Ramp,
    smear: Ramp,
    dry: Ramp,
    wet: Ramp,
    ch: [Channel; 2],
}

pub type VcmPhaserStereo = Phaser<STEREO_MODEL>;
pub type VcmPhaserMono = Phaser<MONO_MODEL>;
/// Neutral phaser: equal sections and a sine sweep; Mode 2 parks half of the sections at the Color corner, Feedback
/// sharpens every peak alike, and Spread turns the right channel's LFO by up to half a cycle.
pub type OscairnPhaser = Phaser<NEUTRAL>;

impl<const KIND: u8> Phaser<KIND> {
    const COUNT: usize = if KIND == MONO_MODEL { 7 } else { 8 };
    const PASSES: usize = if KIND == MONO_MODEL { 3 } else { 2 };

    fn choice(&self) -> (usize, usize) {
        let (stages, modes) = if KIND == MONO_MODEL { (5, 3) } else { (3, 2) };
        (stepped(self.last[params::STAGE], 0, stages, 0) as usize, stepped(self.last[params::MODE], 1, modes, 1) as usize - 1)
    }

    fn wire(&mut self, now: bool) {
        let (stage, mode) = self.choice();
        self.wired = (stage, mode);
        let mut tone = Biquad::default();
        self.shape = match KIND {
            MONO_MODEL if mode == 2 => {
                let (base, at_design_rate) = MONO_TONE[stage];
                let [b0, b1, b2, a1, a2] = moved(at_design_rate, self.rate);
                tone = Biquad { b0, b1, b2, a1, a2, ..Biquad::default() };
                MONO[stage][base]
            }
            MONO_MODEL => MONO[stage][mode],
            STEREO_MODEL => STEREO[stage][mode],
            _ => {
                let n = STAGES[stage];
                let parked = if mode == 1 { n / 2 } else { 0 };
                shape([n - parked, parked], [n - parked, parked], -1.0, 0.0, (0.0, 0.0), [0.0, 0.0])
            }
        };
        self.tone.set(&tone, self.fade_len, now);
        let s = &self.shape;
        for ch in &mut self.ch {
            ch.low = Section { s: ch.low.s, ..Section::at(s.low.0, s.low.1, self.rate) };
            ch.shelf = Section { s: ch.shelf.s, ..Section::at(LOOP_SHELF_HZ.0, LOOP_SHELF_HZ.1, self.rate) };
            for (cut, hz) in ch.cut.iter_mut().zip(s.cut) {
                *cut = LowCut { x: cut.x, y: cut.y, ..LowCut::at(hz, self.rate) };
            }
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let changed = now || (0..Self::COUNT).any(|i| p[i].to_bits() != self.last[i].to_bits());
        self.last[..Self::COUNT].copy_from_slice(&p[..Self::COUNT]);
        let moved = self.choice() != self.wired;
        if moved != self.leaving {
            self.leaving = moved;
            self.gate.to(if moved { 0.0 } else { 1.0 }, self.fade_len, false);
        }
        let rewire = now || (moved && self.gate.v.abs() < 1e-9);
        if rewire {
            self.wire(now);
            self.leaving = false;
            self.gate.to(1.0, self.fade_len, now);
        }
        if !changed && !rewire {
            return;
        }
        let n = self.fade_len;
        let p = &self.last;
        let depth = value(p[params::DEPTH], 0.0, 127.0, 64.0);
        let sweep = 0.8 * depth;
        self.sweep.to(sweep, n, now);
        self.floor.to(value(p[params::MANUAL], 0.0, 127.0, 64.0) * (127.0 - sweep) / 127.0, n, now);
        self.color_hz.to(300.0 * math::powf(10.0, value(p[params::COLOR], 0.0, 127.0, 64.0) / 127.0), n, now);
        let spread = if KIND == MONO_MODEL { 0.0 } else { value(p[params::SPREAD], 0.0, 127.0, 0.0) / 127.0 };
        self.spread.to(spread, n, now);
        let feedback = value(p[params::FEEDBACK], 0.0, 127.0, 0.0);
        let s = &self.shape;
        if KIND == NEUTRAL {
            // The wet path keeps its power as the peaks sharpen; 0.9 leaves the loop a margin.
            let k = 0.9 * feedback / 127.0;
            self.k.to(s.sign * k, n, now);
            self.dry.to(math::sqrt(0.5), n, now);
            self.wet.to(math::sqrt(0.5 * (1.0 - k * k)), n, now);
            self.smear.to(0.0, n, now);
            return;
        }
        self.k.to(s.sign * LOOP_PER_STEP * feedback, n, now);
        let ratio = NOMINAL_WET / NOMINAL_DRY * (1.0 + s.tilt * feedback);
        let dry = math::hypot(NOMINAL_WET, NOMINAL_DRY) / math::sqrt(1.0 + ratio * ratio);
        self.dry.to(dry, n, now);
        self.wet.to(dry * ratio, n, now);
        // The stereo model softens a partial loop's input with a two-tap average that Feedback deepens.
        let smear = if KIND == STEREO_MODEL && s.looped != s.stages { smear_at(feedback, self.rate) } else { 0.0 };
        self.smear.to(smear, n, now);
    }

    /// The sweep position 0..1 of a phase: the reference's rises and falls like a capacitor charging.
    fn wave(phase: f64) -> f64 {
        let t = phase - math::floor(phase);
        if KIND == NEUTRAL {
            return 0.5 - 0.5 * math::cos(2.0 * PI * t);
        }
        const BEND: f64 = 0.522;
        let charge = |u: f64| (1.0 - math::exp(-BEND * u)) / (1.0 - math::exp(-BEND));
        if t < 0.5 {
            charge(2.0 * t)
        } else {
            1.0 - charge(2.0 * t - 1.0)
        }
    }

    /// Moves the LFO to the end of the block and points every all-pass there.
    fn aim(&mut self, now: bool) {
        for r in [&mut self.sweep, &mut self.floor, &mut self.color_hz, &mut self.spread] {
            r.advance(BLOCK as i32);
        }
        let wave = Self::wave(self.cycles);
        self.lfo = if now || KIND == NEUTRAL { wave } else { self.lfo + self.glide * (wave - self.lfo) };
        for (i, ch) in self.ch.iter_mut().enumerate() {
            let turned = if i == 1 && KIND == NEUTRAL { Self::wave(self.cycles + 0.5 * self.spread.v) } else { self.lfo };
            let mut hz = [manual_hz(self.floor.v + self.sweep.v * turned), self.color_hz.v];
            if i == 1 && KIND == STEREO_MODEL {
                // Spread raises the right channel's corners by about a fifth at most, the swept one by less where some
                // sections are parked at Color.
                let (s, khz) = (self.spread.v, 0.001 * hz[0]);
                let parked = self.shape.stages[1] > 0;
                hz[0] *= math::exp(s * if parked { 0.118 + 0.0063 * khz } else { 0.175 + (0.0118 - 0.00053 * khz) * khz });
                hz[1] *= math::exp(s * (0.096 + 0.079 * s));
            }
            for k in 0..2 {
                let c = allpass(hz[k], self.rate);
                ch.step[k] = if now { 0.0 } else { (c - ch.c[k]) / BLOCK as f64 };
                if now {
                    ch.c[k] = c;
                }
            }
        }
    }
}

/// The two-tap average's second weight (of `1 : r`): the top falls to sqrt(1 - fb/134.5) at 22.05 kHz. At other rates
/// the pair is matched at 10 kHz.
/// shortcut: two taps cannot reach the full cut above 48 kHz (0.6 dB short at 10 kHz at full Feedback at 96 kHz or
/// more), use a longer filter if that is ever heard.
fn smear_at(feedback: f64, rate: f64) -> f64 {
    let top = math::sqrt((1.0 - 0.0074375 * feedback).max(0.0));
    let r = (1.0 - top) / (1.0 + top);
    if rate == DESIGN_RATE || r == 0.0 {
        return r;
    }
    let drop = |rate: f64| 1.0 - math::cos(2.0 * PI * 10000.0 / rate);
    let e = (r / ((1.0 + r) * (1.0 + r)) * drop(DESIGN_RATE) / drop(rate)).min(0.25);
    (1.0 - 2.0 * e - math::sqrt(1.0 - 4.0 * e)) / (2.0 * e)
}

impl Channel {
    /// One sample of the wet path.
    #[inline]
    fn run<const KIND: u8>(&mut self, x: f64, k: f64, smear: f64, passes: usize, s: &Shape) -> f64 {
        for i in 0..2 {
            self.c[i] += self.step[i];
        }
        let x = {
            let y = (x + smear * self.previous) / (1.0 + smear);
            self.previous = x;
            y
        };
        // Sections run swept ones first; the loop's order does not change what it does.
        let looped = s.looped[0] + s.looped[1];
        let coefficient = |i: usize| self.c[(i >= s.looped[0]) as usize];
        let (mut known, mut instant) = (0.0, 1.0);
        for i in 0..looped {
            let c = coefficient(i);
            known = c * known + self.stage[i];
            instant *= c;
        }
        if KIND != NEUTRAL {
            known += self.low.s + self.shelf.s;
        }
        known *= k;
        instant *= k;
        let fed = if KIND == NEUTRAL {
            (known + instant * x) / (1.0 + instant)
        } else {
            let mut fed = self.fed;
            for _ in 0..passes {
                fed = known + instant * (x - fed);
            }
            fed
        };
        let mut v = x - fed;
        for i in 0..looped {
            let c = coefficient(i);
            let y = c * v + self.stage[i];
            self.stage[i] = v - c * y;
            v = y;
        }
        if KIND != NEUTRAL {
            self.fed = k * self.shelf.run(self.low.run(v));
        }
        for i in looped..s.stages[0] + s.stages[1] {
            let c = self.c[(i >= s.stages[0] + s.looped[1]) as usize];
            let y = c * v + self.stage[i];
            self.stage[i] = v - c * y;
            v = y;
        }
        if KIND == NEUTRAL {
            v
        } else {
            let v = self.cut[0].run(v);
            self.cut[1].run(v)
        }
    }
}

impl<const KIND: u8> Kernel for Phaser<KIND> {
    const PARAMS: usize = Self::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Self {
            rate,
            fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1),
            last: [f32::NAN; 8],
            shape: STEREO[0][0],
            tone: RampedBand::default(),
            wired: (0, 0),
            leaving: false,
            gate: Ramp::default(),
            cycles: 0.0,
            lfo: 0.0,
            glide: glide(0.0285, rate),
            sweep: Ramp::default(),
            floor: Ramp::default(),
            color_hz: Ramp::default(),
            spread: Ramp::default(),
            k: Ramp::default(),
            smear: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            ch: [Channel::default(); 2],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        for ch in &mut self.ch {
            ch.dry_cut = LowCut::at(DRY_LOW_CUT_HZ, self.rate);
        }
        self.update(params, true);
        self.aim(true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let hz = value(self.last[params::SPEED], 0.0, 10.0, 0.5);
        self.cycles += hz * BLOCK as f64 / self.rate;
        self.cycles -= math::floor(self.cycles);
        self.aim(false);
        let s = self.shape;
        for i in 0..BLOCK {
            let mut x = [input(left[i]), input(right[i])];
            if KIND == MONO_MODEL {
                x = [0.5 * (x[0] + x[1]); 2];
            }
            let (k, smear) = (self.k.next(), self.smear.next());
            let (dry, wet) = (self.dry.next(), self.wet.next() * self.gate.next());
            let mut y = [0.0; 2];
            for c in 0..if KIND == MONO_MODEL { 1 } else { 2 } {
                let ch = &mut self.ch[c];
                let straight = if KIND == NEUTRAL { x[c] } else { ch.dry_cut.run(x[c]) };
                let mixed = dry * straight + wet * ch.run::<KIND>(x[c], k, smear, Self::PASSES, &s);
                y[c] = mixed;
            }
            if KIND == MONO_MODEL {
                y = [self.tone.run(0, y[0] as f32) as f64; 2];
            }
            left[i] = y[0] as f32;
            right[i] = y[1] as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    #[test]
    fn stable_at_every_corner() {
        for (stage, mode) in (0..4).flat_map(|s| [(s as f32, 1.0), (s as f32, 2.0)]) {
            let stereo = [(0.1, 10.0), (0.0, 127.0), (0.0, 127.0), (127.0, 127.0), (stage, stage), (mode, mode), (0.0, 127.0), (0.0, 127.0)];
            survives::<VcmPhaserStereo>(&stereo);
            survives::<OscairnPhaser>(&stereo);
        }
        survives::<VcmPhaserMono>(&[(0.1, 10.0), (0.0, 127.0), (0.0, 127.0), (127.0, 127.0), (0.0, 5.0), (1.0, 3.0), (0.0, 127.0)]);
        survives::<VcmPhaserMono>(&[(0.1, 10.0), (0.0, 127.0), (0.0, 127.0), (127.0, 127.0), (2.0, 4.0), (2.0, 3.0), (0.0, 127.0)]);
    }

    #[test]
    fn changes_do_not_click() {
        let changes = [(1, 100.0), (2, 0.0), (3, 0.0), (4, 0.0), (5, 2.0), (6, 127.0)];
        smooth::<VcmPhaserStereo>(&[0.2, 55.0, 60.0, 100.0, 3.0, 1.0, 52.0, 127.0], &changes);
        smooth::<OscairnPhaser>(&[0.2, 55.0, 60.0, 100.0, 3.0, 1.0, 52.0, 127.0], &changes);
        smooth::<VcmPhaserMono>(&[0.2, 55.0, 60.0, 100.0, 3.0, 1.0, 52.0], &[(4, 5.0), (5, 3.0), (3, 0.0)]);
    }

    /// With four sections the first notch is where each section turns 45 degrees: tan(pi/8) times the corner.
    #[test]
    fn the_notch_sits_under_the_measured_corner_at_any_rate() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let level = |hz: f64| {
                let sine = |n: usize| math::sin(2.0 * PI * hz * n as f64 / rate) as f32;
                let out = run::<VcmPhaserStereo>(rate, 48000, |_| full(&[0.1, 64.0, 0.0, 0.0, 0.0, 1.0, 64.0, 0.0]), sine);
                out[24000..].iter().fold(0.0f32, |a, y| a.max(y[0].abs()))
            };
            let notch = 1623.98 * 0.41421;
            assert!(level(notch) < 0.06 && level(notch / 4.0) > 1.0 && level(1623.98) > 1.2, "{rate}");
        }
    }
}
