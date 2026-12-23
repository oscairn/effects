// SPDX-License-Identifier: AGPL-3.0-or-later
//! The wahs: one pedal circuit, a sharp moving peak and a soft clipping after it, played by an LFO ([`Lfo`]), by the
//! level of the sound ([`Touch`]) or by a knob ([`Pedal`]). Each comes as a measured model and a neutral one, which
//! differ in their [`Voice`]; the measured laws are in `data/measurements/filters-wahs/README.md`.
use crate::flanger::{fade_len, triangle};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value};
use crate::sections::{moved, second_order, tuned, Moving, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The three share all but the first, `DIRECTION` (the Auto Wah has `WAVE` there) and the Touch Wah's `ATTACK`.
pub mod params {
    /// The LFO's speed in Hz, the sensitivity, or the pedal, 0 to 127.
    pub const DRIVER: usize = 0;
    pub const LOWER: usize = 1;
    pub const UPPER: usize = 2;
    pub const RESONANCE: usize = 3;
    pub const DIRECTION: usize = 4;
    pub const WAVE: usize = 4;
    pub const VOICING: usize = 5;
    /// In dB, as is `OUTPUT`.
    pub const OVERDRIVE: usize = 6;
    pub const OUTPUT: usize = 7;
    pub const ATTACK: usize = 8;
}
use params as P;

const VOICINGS: usize = 4;
type Filter = [Section; 3];

/// What the two models differ in.
pub trait Voice {
    /// The parts of a voicing's filter that stand still.
    fn still(voicing: usize, rate: f64) -> [Section; 2];
    /// The part the pedal (0 to 127) moves, at a resonance offset of -12 to 12.
    fn peak(voicing: usize, pedal: f64, resonance: f64, rate: f64) -> Section;
    /// The soft clipping at an overdrive in dB: the input its output stops growing at, and its gain for a quiet sound.
    fn clip(voicing: usize, overdrive: f64) -> [f64; 2];
    /// How many of the pedal's 127 steps a level of 1 is worth at a sensitivity.
    fn reach(sensitivity: f64) -> f64;
    /// What a level must first be worth to move the pedal at all.
    const SLACK: f64;
    /// The Touch Wah in each voicing: how much its attack is scaled, and its release in seconds. The level goes
    /// through both twice.
    const FOLLOW: [[f64; 2]; VOICINGS];
    /// The gain of an output level in dB.
    fn level(db: f64) -> f64;
}
/// The reference's circuit.
pub struct Yamaha;
/// Band-passes over two octaves and a half, and a low-pass for bass.
pub struct Oscairn;

/// A voicing of the reference's circuit, fitted at 44.1 kHz.
struct Circuit {
    /// The peak section's gain with the pedal down, and how much it grows with every step, in e-folds.
    gain: f64,
    growth: f64,
    /// The section's response at 0 Hz under that gain: a constant, and a part that falls with the resonance.
    floor: [f64; 2],
    /// `1 - a2`: a constant, and a part that grows with the gain and falls with the resonance.
    damping: [f64; 2],
    /// Zeros and poles that stand still, in z.
    zeros: [f64; 5],
    poles: [f64; 3],
    /// How much less than elsewhere the clipping takes with much overdrive.
    sag: f64,
}
const CIRCUITS: [Circuit; VOICINGS] = [
    Circuit {
        gain: 0.019339,
        growth: 0.02553,
        floor: [0.19356, 0.00022],
        damping: [0.00113, 0.22179],
        zeros: [0.0163, 0.296, 0.9505, 0.99988, 0.0],
        poles: [0.1748, 0.97184, 0.0],
        sag: 0.048,
    },
    Circuit {
        gain: 0.024941,
        growth: 0.023997,
        floor: [0.16308, 0.00059],
        damping: [0.00259, 0.24271],
        zeros: [0.0458, 0.2789, 0.94706, 0.9971, 0.9999],
        poles: [0.168, 0.97455, 0.9986],
        sag: 0.215,
    },
    Circuit {
        gain: 0.015237,
        growth: 0.02793,
        floor: [0.14716, 0.00023],
        damping: [0.0011, 0.23584],
        zeros: [0.0209, 0.2797, 0.9505, 0.9999, 0.0],
        poles: [0.19, 0.97183, 0.0],
        sag: 0.19,
    },
    Circuit {
        gain: 0.008343,
        growth: 0.030553,
        floor: [0.18229, 0.00369],
        damping: [0.017, 0.2139],
        zeros: [0.0152, 0.2728, 0.9036, 0.98297, 1.0],
        poles: [0.177, 0.97187, 0.99899],
        sag: 0.25,
    },
];

impl Voice for Yamaha {
    fn still(voicing: usize, rate: f64) -> [Section; 2] {
        let Circuit { zeros: z, poles: p, .. } = &CIRCUITS[voicing];
        [[1.0, -z[2] - z[3], z[2] * z[3], -p[0] - p[1], p[0] * p[1]], [1.0, -z[4], 0.0, -p[2], 0.0]].map(|s| moved(s, rate))
    }
    fn peak(voicing: usize, pedal: f64, resonance: f64, rate: f64) -> Section {
        let c = &CIRCUITS[voicing];
        let loose = math::powf(2.0, -resonance / 6.0);
        let b0 = c.gain * math::exp(c.growth * pedal);
        let a2 = 1.0 - c.damping[0] - c.damping[1] * b0 * loose;
        let a1 = b0 * (c.floor[0] + c.floor[1] * loose) - 1.0 - a2;
        let z = &c.zeros;
        tuned([b0, -b0 * (z[0] + z[1]), b0 * z[0] * z[1], a1, a2], rate)
    }
    fn clip(voicing: usize, overdrive: f64) -> [f64; 2] {
        let gain = math::powf(10.0, overdrive / 20.0);
        let sag = CIRCUITS[voicing].sag * interp(&[0.0, 5.0, 10.0, 20.0], &[0.0, 0.32, 0.73, 1.0], overdrive);
        let corner = (11.37 - sag) / gain;
        // Twice what it holds at, over the corner.
        [corner, 2.0 * (0.1108 + 5.579 / gain) / corner]
    }
    fn reach(sensitivity: f64) -> f64 {
        const AT: [f64; 11] = [0.0, 16.0, 32.0, 39.0, 48.0, 60.0, 64.0, 80.0, 96.0, 110.0, 127.0];
        const PER_STEP: [f64; 11] = [41.0, 44.2, 54.5, 60.4, 69.6, 84.6, 90.5, 119.8, 160.6, 209.5, 292.4];
        sensitivity * interp(&AT, &PER_STEP, sensitivity)
    }
    const SLACK: f64 = 6.05;
    const FOLLOW: [[f64; 2]; VOICINGS] = [[1.0, 0.03966], [1.0, 0.03966], [1.0, 0.03966], [0.916, 0.02566]];
    fn level(db: f64) -> f64 {
        // The output pot never closes: a fiftieth of the sound gets past it.
        1.0 + 0.9808 * (math::powf(10.0, db / 20.0) - 1.0)
    }
}
impl Voice for Oscairn {
    fn still(_voicing: usize, _rate: f64) -> [Section; 2] {
        [UNITY; 2]
    }
    fn peak(voicing: usize, pedal: f64, resonance: f64, rate: f64) -> Section {
        let hz = [480.0, 400.0, 300.0, 110.0][voicing] * math::powf(2.0, 2.5 * pedal / 127.0);
        let q = 4.0 * math::powf(2.0, resonance / 6.0);
        let low = second_order(hz, q, false, rate);
        if voicing == 3 {
            return low;
        }
        let k = math::tan(PI * hz / rate);
        let edge = 2.0 * k / (1.0 + k / q + k * k);
        // Twice as loud at the peak as the sound itself.
        [edge / q, 0.0, -edge / q, low[3], low[4]]
    }
    fn clip(_voicing: usize, overdrive: f64) -> [f64; 2] {
        // From 0 dBFS up it is louder by half of what the overdrive adds.
        let gain = math::powf(10.0, overdrive / 20.0);
        [4.0 / gain, math::sqrt(gain)]
    }
    fn reach(sensitivity: f64) -> f64 {
        // 0 dBFS takes it half way at 0, and -50 dBFS does at 127.
        64.0 * math::powf(10.0, 2.5 * sensitivity / 127.0)
    }
    const SLACK: f64 = 0.0;
    const FOLLOW: [[f64; 2]; VOICINGS] = [[1.0, 0.04]; VOICINGS];
    fn level(db: f64) -> f64 {
        math::powf(10.0, db / 20.0)
    }
}

/// Who moves the pedal.
#[derive(Clone, Copy, PartialEq)]
pub enum By {
    Lfo,
    Level,
    Knob,
}
pub trait Player {
    const BY: By;
}
pub struct Lfo;
pub struct Touch;
pub struct Pedal;
impl Player for Lfo {
    const BY: By = By::Lfo;
}
impl Player for Touch {
    const BY: By = By::Level;
}
impl Player for Pedal {
    const BY: By = By::Knob;
}

/// The peak moves in straight lines between points this many samples apart.
const STEP: usize = 8;

pub struct Wah<V: Voice, B: Player> {
    rate: f64,
    still: [[Section; 2]; VOICINGS],
    /// How much of each voicing is heard; more than one only while it changes.
    voicing: [Ramp; VOICINGS],
    chosen: usize,
    filter: Moving<3>,
    /// The knob where a hand plays, the reach of the level where that does.
    driver: Ramp,
    lower: Ramp,
    upper: Ramp,
    resonance: Ramp,
    /// 0 up, 1 down; the Auto Wah's wave.
    direction: Ramp,
    clip: [Ramp; 2],
    output: Ramp,
    phase: f64,
    attack: f64,
    release: f64,
    followed: [f64; 2],
    ringing: f64,
    last: [f32; P::ATTACK + 1],
    voice: core::marker::PhantomData<(V, B)>,
}
pub type YamahaAutoWah = Wah<Yamaha, Lfo>;
pub type OscairnAutoWah = Wah<Oscairn, Lfo>;
pub type YamahaTouchWah = Wah<Yamaha, Touch>;
pub type OscairnTouchWah = Wah<Oscairn, Touch>;
pub type YamahaPedalWah = Wah<Yamaha, Pedal>;
pub type OscairnPedalWah = Wah<Oscairn, Pedal>;

impl<V: Voice, B: Player> Wah<V, B> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..<Self as Kernel>::PARAMS).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::ATTACK + 1]);
        let n = fade_len(self.rate);
        match B::BY {
            By::Lfo => {}
            By::Level => self.driver.to(V::reach(value(p[P::DRIVER], 0.0, 127.0, 64.0)), n, now),
            By::Knob => self.driver.to(value(p[P::DRIVER], 0.0, 127.0, 64.0) / 127.0, n, now),
        }
        let lower = value(p[P::LOWER], 0.0, 127.0, 0.0);
        self.lower.to(lower, n, now);
        self.upper.to(value(p[P::UPPER], 0.0, 127.0, 127.0).max(lower), n, now);
        self.resonance.to(value(p[P::RESONANCE], -12.0, 12.0, 0.0), n, now);
        self.direction.to(stepped(p[P::DIRECTION], 0, 1, 0) as f64, n, now);
        self.chosen = stepped(p[P::VOICING], 0, VOICINGS as i64 - 1, 1) as usize;
        for (i, share) in self.voicing.iter_mut().enumerate() {
            share.to((i == self.chosen) as u8 as f64, n, now);
        }
        for (ramp, to) in self.clip.iter_mut().zip(V::clip(self.chosen, value(p[P::OVERDRIVE], 0.0, 40.0, 0.0))) {
            ramp.to(to, n, now);
        }
        self.output.to(V::level(value(p[P::OUTPUT], -20.0, 10.0, 0.0)), n, now);
        if B::BY == By::Level {
            let attack = interp(&[-5.0, -2.0, 0.0, 2.0, 5.0], &[0.00083, 0.00365, 0.00655, 0.0082, 0.0131], value(p[P::ATTACK], -5.0, 5.0, 0.0));
            let [scale, release] = V::FOLLOW[self.chosen];
            [self.attack, self.release] = [scale * attack, release].map(|seconds| 1.0 - math::exp(-1.0 / (seconds * self.rate)));
        }
    }
    /// Follows a level: a peak follower after another.
    fn follow(&mut self, mut level: f64) {
        for v in &mut self.followed {
            *v += if level > *v { self.attack } else { self.release } * (level - *v);
            level = *v;
        }
    }
    /// The filter `STEP` samples on.
    fn aim(&mut self, now: bool) {
        for r in [&mut self.driver, &mut self.lower, &mut self.upper, &mut self.resonance, &mut self.direction].into_iter().chain(&mut self.voicing) {
            r.advance(STEP as i32);
        }
        let played = match B::BY {
            By::Lfo => {
                let sine = 0.5 + 0.5 * math::sin(2.0 * PI * self.phase);
                // A triangle twice too tall, cut off at both ends.
                let trapezoid = (2.0 * triangle(self.phase + 0.25) - 0.5).clamp(0.0, 1.0);
                sine + self.direction.v * (trapezoid - sine)
            }
            by => {
                let up = if by == By::Knob { self.driver.v } else { ((self.driver.v * self.followed[1] - V::SLACK) / 127.0).clamp(0.0, 1.0) };
                up + self.direction.v * (1.0 - 2.0 * up)
            }
        };
        let pedal = self.lower.v + played * (self.upper.v - self.lower.v);
        let mut to: Filter = [[0.0; 5]; 3];
        for (i, share) in self.voicing.iter().enumerate().filter(|(_, share)| share.v.abs() > 1e-9) {
            let [a, b] = self.still[i];
            for (to, s) in to.iter_mut().flatten().zip([V::peak(i, pedal, self.resonance.v, self.rate), a, b].iter().flatten()) {
                *to += share.v * s;
            }
        }
        self.filter.aim(to, STEP, now);
    }
}

impl<V: Voice, B: Player> Kernel for Wah<V, B> {
    const PARAMS: usize = match B::BY {
        By::Level => P::ATTACK + 1,
        _ => P::ATTACK,
    };
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let ramp = Ramp::default();
        Wah {
            rate,
            still: core::array::from_fn(|i| V::still(i, rate)),
            voicing: [ramp; VOICINGS],
            chosen: 1,
            filter: Moving::new(),
            driver: ramp,
            lower: ramp,
            upper: ramp,
            resonance: ramp,
            direction: ramp,
            clip: [ramp; 2],
            output: ramp,
            phase: 0.0,
            attack: 0.0,
            release: 0.0,
            followed: [0.0; 2],
            ringing: 0.0,
            last: [f32::NAN; P::ATTACK + 1],
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
        self.aim(true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let turn = value(self.last[P::DRIVER], 0.1, 20.0, 1.0) / self.rate;
        self.ringing = 0.0;
        for i in 0..BLOCK {
            let x = [input(left[i]), input(right[i])];
            if B::BY == By::Level {
                self.follow(x[0].abs().max(x[1].abs()));
            }
            if i % STEP == 0 {
                self.phase += turn * STEP as f64;
                self.phase -= math::floor(self.phase);
                self.aim(false);
            }
            self.filter.step();
            let ([corner, gain], output) = (self.clip.each_mut().map(Ramp::next), self.output.next());
            let y: [f64; 2] = core::array::from_fn(|ch| {
                let y = self.filter.run(ch, x[ch]);
                self.ringing = self.ringing.max(y.abs());
                let y = y.clamp(-corner, corner);
                output * gain * y * (1.0 - 0.5 * y.abs() / corner)
            });
            (left[i], right[i]) = (y[0] as f32, y[1] as f32);
        }
    }
    /// The peak rings on, and the pedal comes back, after the input has stopped.
    fn at_rest(&self) -> bool {
        self.ringing < 1e-7 && self.followed[1] < 1e-6
    }
}
