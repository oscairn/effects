// SPDX-License-Identifier: AGPL-3.0-or-later
//! Envelope ring modulator: the sound times an oscillator whose speed an envelope bends away from its setting and back
//! each time a sound starts; Luster takes the oscillator from its square (an octave up) over the plain wave to one that
//! rides on a constant (a tremolo). The Yamaha CS Ring Modulator model and the neutral `Oscairn` one are one kernel
//! with a [`Voice`] each.
//!
//! The Yamaha model's laws were read off the reference's own responses (`data/measurements/ring-spiral/README.md`).
//! There a key starts the envelope. An effect sees no keys, so here a sound that starts out of silence does.
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value, FADE_SECONDS};
use crate::sections::{moved, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The parameters, in order.
pub mod params {
    pub const ATTACK: usize = 0;
    pub const DECAY: usize = 1;
    pub const DEPTH: usize = 2;
    pub const SPEED: usize = 3;
    pub const RING: usize = 4;
    pub const SPREAD: usize = 5;
    pub const LUSTER: usize = 6;
    pub const DRIVE: usize = 7;
    pub const LEVEL: usize = 8;
    pub const RISER: usize = 9;
    pub const DEEP: usize = 10;
    pub const RESTART: usize = 11;
    pub const COUNT: usize = 12;
}
use params as P;

/// A sound starts when it passes this after `REST` seconds below it.
const START: f64 = 1e-3;
const REST: f64 = 0.03;
/// The points of the oscillator's table.
const TABLE: usize = 256;

/// What the two models differ in.
pub trait Voice {
    /// The oscillator's partials as (level, phase in degrees), from the first.
    const PARTIALS: &'static [(f64, f64)];
    /// The filter in front of the ring, at 44.1 kHz.
    const TONE: [Section; 2];
    /// The ring's level with a plain oscillator.
    const LEVEL: f64;
    /// The input through the drive's curve for a drive from 0 to 100.
    fn drive(x: f64, gain: f64, reach: f64) -> f64;
}

pub struct Yamaha;
pub struct Oscairn;

impl Voice for Yamaha {
    const PARTIALS: &'static [(f64, f64)] =
        &[(1.0, 0.0), (0.0308, 14.8), (0.0131, 1.7), (0.0093, -11.2), (0.0128, 179.0), (0.0029, 170.0), (0.0029, -10.5), (0.0021, 155.5)];
    const TONE: [Section; 2] = [[0.17061, 0.99024, 0.75014, 0.79636, 0.1743], [1.0, 0.0365, 0.0, 0.0, 0.0]];
    const LEVEL: f64 = 1.4696;
    fn drive(x: f64, gain: f64, reach: f64) -> f64 {
        // Read up to 0.116 at full drive, where the curve has bent by a tenth; it is held where it would turn back.
        let u = (x * reach).clamp(-1.1, 1.1);
        let q = u * u;
        gain * u / reach / (1.0 + q * (0.0265 + q * (0.016 + q * 0.0805)))
    }
}
impl Voice for Oscairn {
    const PARTIALS: &'static [(f64, f64)] = &[(1.0, 0.0)];
    const TONE: [Section; 2] = [UNITY; 2];
    const LEVEL: f64 = 1.0;
    fn drive(x: f64, gain: f64, reach: f64) -> f64 {
        let u = x * reach;
        gain * u / reach / math::sqrt(1.0 + 0.25 * u * u)
    }
}

/// The seconds that a time setting from 0 to 100 stands for: `middle` at 50, growing by `rate`; under 20 the times
/// shrink much faster, to a millisecond at 0.
fn seconds(v: f64, middle: f64, rate: f64) -> f64 {
    let at = |v: f64| middle * math::exp(rate * (v - 50.0));
    if v < 20.0 {
        0.001 * math::powf(1000.0 * at(20.0), v / 20.0)
    } else {
        at(v)
    }
}

/// How far the full envelope takes `hz`, in decades: up or down, in the normal or the deep mode.
fn reach(hz: f64, up: bool, deep: bool) -> f64 {
    match (up, deep) {
        (true, false) => 1.0253,
        (true, true) => math::log10(21845.0 / hz),
        (false, false) => -3.0759,
        (false, true) => -math::log10(hz / 0.2),
    }
}

/// Where Luster (-1 to 1) puts the ring: a constant, the oscillator's share and its square's.
fn luster(v: f64) -> [f64; 3] {
    if v < 0.0 {
        let m = -v;
        let g = (1.0 + m) * (1.0 + m) * (1.0 + m);
        [0.0, g * (1.0 - m), -0.14372 * g * m]
    } else {
        [-v / (0.7179 + v * (0.4232 + v * 0.1154)), 1.0 / (1.0 + v * (0.52 + v * 0.1116)), 0.0]
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Stage {
    #[default]
    Off,
    Attack,
    Decay,
}

pub struct EnvelopeRing<V: Voice> {
    rate: f64,
    last: [f32; P::COUNT],
    table: [f32; TABLE + 1],
    stage: Stage,
    /// The envelope from 0 to 1, and how long the input has been silent (s).
    height: f64,
    silent: f64,
    phase: [f64; 2],
    step: [Ramp; 2],
    shape: [Ramp; 3],
    dry: Ramp,
    gain: Ramp,
    reach: Ramp,
    /// How much of the right side's wave is its own oscillator's; the rest is the left's.
    own: Ramp,
    tone: Cascade<2>,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaEnvelopeRing = EnvelopeRing<Yamaha>;
pub type OscairnEnvelopeRing = EnvelopeRing<Oscairn>;

impl<V: Voice> EnvelopeRing<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let n = (math::lround(FADE_SECONDS * self.rate) as i32).max(1);
        let ring = value(p[P::RING], 0.0, 100.0, 100.0) / 100.0;
        let level = math::powf(10.0, value(p[P::LEVEL], -24.0, 6.0, 0.0) / 20.0);
        self.dry.to(level * (1.0 - ring), n, now);
        let shape = luster(value(p[P::LUSTER], -100.0, 100.0, 0.0) / 100.0);
        for (ramp, v) in self.shape.iter_mut().zip(shape) {
            ramp.to(level * ring * V::LEVEL * v, n, now);
        }
        self.own.to(value(p[P::SPREAD], -100.0, 100.0, 0.0).abs() / 100.0, n, now);
        let drive = value(p[P::DRIVE], 0.0, 100.0, 0.0);
        self.gain.to(math::powf(10.0, 0.09 * drive / 20.0), n, now);
        self.reach.to(math::powf(10.0, 0.21 * (drive - 100.0) / 20.0) / 0.1163, n, now);
    }
    /// Moves the envelope on by a block and aims both oscillators.
    fn aim(&mut self, p: &[f32; MAX_PARAMS], peak: f64, now: bool) {
        let dt = BLOCK as f64 / self.rate;
        let riser = stepped(p[P::RISER], 0, 1, 0) == 1;
        if peak > START {
            if self.silent >= REST {
                self.stage = Stage::Attack;
                if stepped(p[P::RESTART], 0, 1, 1) == 1 {
                    self.height = 0.0;
                }
            }
            self.silent = 0.0;
        } else {
            self.silent += dt;
            if self.silent >= REST && self.stage == Stage::Attack {
                self.stage = Stage::Decay;
            }
        }
        let attack = seconds(value(p[P::ATTACK], 0.0, 100.0, 0.0), 2.316, 0.0288);
        let decay = seconds(value(p[P::DECAY], 0.0, 100.0, 0.0), 2.586, 0.0281);
        match self.stage {
            Stage::Attack if riser => self.height += (1.0 - self.height) * (1.0 - math::exp(-dt / (0.825 * attack))),
            Stage::Attack => {
                // It heads for 2.98 and turns at 1.
                self.height += (2.98 - self.height) * (1.0 - math::exp(-dt * 0.409 / attack));
                if self.height >= 1.0 {
                    self.height = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            // Even down to a half, then ever slower.
            Stage::Decay if self.height > 0.5 => self.height = (self.height - dt / decay).max(0.0),
            Stage::Decay => self.height *= math::exp(-dt / (0.91 * decay)),
            Stage::Off => {}
        }
        let depth = value(p[P::DEPTH], -100.0, 100.0, 0.0) / 100.0;
        let base = value(p[P::SPEED], 0.2, 2000.0, 20.0);
        let bend = reach(base, depth > 0.0, stepped(p[P::DEEP], 0, 1, 0) == 1) * depth.abs() * self.height;
        let hz = base * math::powf(10.0, bend);
        let spread = 0.5 * value(p[P::SPREAD], -100.0, 100.0, 0.0) / 100.0;
        for (step, side) in self.step.iter_mut().zip([1.0 + spread, 1.0 - spread]) {
            step.to((hz * side).min(0.49 * self.rate) / self.rate, BLOCK as i32, now);
        }
    }
}

impl<V: Voice> Kernel for EnvelopeRing<V> {
    const PARAMS: usize = P::COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let mut table = [0.0; TABLE + 1];
        for (i, v) in table.iter_mut().enumerate() {
            let turn = 2.0 * PI * i as f64 / TABLE as f64;
            *v = V::PARTIALS.iter().enumerate().map(|(k, (a, deg))| a * math::cos((k + 1) as f64 * turn + deg * PI / 180.0)).sum::<f64>() as f32;
        }
        EnvelopeRing {
            rate,
            last: [f32::NAN; P::COUNT],
            table,
            stage: Stage::Off,
            height: 0.0,
            silent: REST,
            phase: [0.0; 2],
            step: Default::default(),
            shape: Default::default(),
            dry: Ramp::default(),
            gain: Ramp::default(),
            reach: Ramp::default(),
            own: Ramp::default(),
            tone: Cascade::new(rate),
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.tone.set(V::TONE.map(|s| if self.rate == DESIGN_RATE { s } else { moved(s, self.rate) }), false, true);
        self.update(params, true);
        self.aim(params, 0.0, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let peak = left.iter().chain(right.iter()).fold(0.0f64, |m, &x| m.max(input(x).abs()));
        self.aim(params, peak, false);
        self.level = peak;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (dry, gain, reach) = (self.dry.next(), self.gain.next(), self.reach.next());
            let [constant, plain, square] = [self.shape[0].next(), self.shape[1].next(), self.shape[2].next()];
            let own = self.own.next();
            let mut wave = [0.0; 2];
            for ch in 0..2 {
                let at = self.phase[ch] * TABLE as f64;
                let i = (at as usize).min(TABLE - 1);
                let (a, b) = (self.table[i] as f64, self.table[i + 1] as f64);
                wave[ch] = a + (b - a) * (at - i as f64);
                self.phase[ch] += self.step[ch].next();
                self.phase[ch] -= math::floor(self.phase[ch]);
            }
            wave[1] = wave[0] + own * (wave[1] - wave[0]);
            for (ch, side) in [l, r].into_iter().enumerate() {
                let (x, c) = (input(*side), wave[ch]);
                *side = (dry * x + (constant + c * (plain + c * square)) * self.tone.run(ch, V::drive(x, gain, reach))) as f32;
            }
        }
    }
    fn at_rest(&self) -> bool {
        // The filter's tail is over within a block; the envelope's fall goes on being felt only with Restart off.
        self.level < 1e-7 && (self.height < 1e-3 || stepped(self.last[P::RESTART], 0, 1, 1) == 1)
    }
}
