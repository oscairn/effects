// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tech modulation: the sound ring-modulated by a saw that runs from a crawl up into the audible, the saw's own phase
//! pushed along by the sound, then an echo, beside the unmodulated sound. The Yamaha Tech Modulation model and the
//! neutral `Oscairn` one are one kernel with a [`Voice`] each.
//!
//! The Yamaha model's laws were read off the reference's own responses
//! (`data/measurements/filter-mod-distortion/README.md`).
//! Its saw is a table of four cycles read at the running phase plus the input; a loud input reads past the table's ends,
//! which the model does too.
use crate::cross::{damping_coefficient, feedback_gain, ms_line_seconds, tempo_balance};
use crate::eq::{highpass1, DESIGN_RATE};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, value, FADE_SECONDS};
use crate::oscairn_delay::Tap;
use crate::sections::{moved, taken, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The parameters, in order.
pub mod params {
    pub const SPEED: usize = 0;
    pub const DEPTH: usize = 1;
    pub const GAIN: usize = 2;
    pub const BALANCE: usize = 3;
    pub const LOW_CUT: usize = 4;
    pub const HIGH_CUT: usize = 5;
    pub const RESONANCE: usize = 6;
    pub const DELAY: usize = 7;
    pub const OFFSET: usize = 8;
    pub const FEEDBACK: usize = 9;
    pub const FEEDBACK_OFFSET: usize = 10;
    pub const DAMPING: usize = 11;
    pub const DAMPING_OFFSET: usize = 12;
    pub const MIX: usize = 13;
    pub const COUNT: usize = 14;
}
use params as P;

const MAX_DELAY_MS: f64 = 740.0;
/// How fast a changed delay time slides to its new value (s).
const GLIDE_S: f64 = 0.05;

/// What the two models differ in.
pub trait Voice {
    /// The level behind the low cut.
    const LEVEL: f64;
    /// How far a full-scale input pushes the saw, in turns of the four-cycle table.
    const PUSH: f64;
    /// The saw's filter holds its output, and what it feeds back of it, within this.
    const CEILING: f64;
    /// The saw's frequency in Hz for Mod Speed.
    fn speed(v: f64) -> f64;
    /// The saw's gain for Mod Gain in dB.
    fn gain(db: f64) -> f64;
    /// The saw at a place in the four cycles; `step` is how far it moves in a frame.
    fn wave(turn: f64, step: f64) -> f64;
}

pub struct Yamaha;
pub struct Oscairn;

/// Mod Speed settings and the speed there, in steps of 5.3833 Hz; straight between them.
pub(crate) const SPEED_AT: [f64; 8] = [0.0, 64.0, 76.0, 88.0, 101.0, 113.0, 125.0, 127.0];
pub(crate) const SPEED: [f64; 8] = [0.0, 16.0, 22.0, 34.0, 60.0, 108.0, 204.0, 236.0];
const TABLE: i32 = 4096;

/// An entry of the saw's table. Past its end it reads as silence; in front of it lies something like noise, for which
/// a hash of the place stands here.
fn entry(i: i32) -> f64 {
    if i >= TABLE {
        0.0
    } else if i >= 0 {
        ((4 * i + TABLE / 2) % TABLE) as f64 * 2.0 / TABLE as f64 - 1.0
    } else {
        let mut h = (i as u32).wrapping_mul(0x9E37_79B9);
        h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
        1.5 * ((h ^ (h >> 13)) as f64 / u32::MAX as f64) - 1.0
    }
}

impl Voice for Yamaha {
    const LEVEL: f64 = 1.49934;
    const PUSH: f64 = 0.40205;
    const CEILING: f64 = 1.0;
    fn speed(v: f64) -> f64 {
        5.3833 * interp(&SPEED_AT, &SPEED, v)
    }
    fn gain(db: f64) -> f64 {
        // Above 1 dB the reference falls short of the printed gain by whole steps.
        let short = match db {
            d if d < 1.5 => 0.0,
            d if d < 7.5 => 1.0,
            d if d < 10.5 => 3.0,
            _ => 4.0,
        };
        math::powf(10.0, db / 20.0) - 1.168 * short
    }
    fn wave(turn: f64, _step: f64) -> f64 {
        let at = turn * TABLE as f64;
        let i = math::floor(at);
        let (a, b) = (entry(i as i32), entry(i as i32 + 1));
        a + (b - a) * (at - i)
    }
}

impl Voice for Oscairn {
    const LEVEL: f64 = 1.0;
    const PUSH: f64 = 0.25;
    const CEILING: f64 = f64::INFINITY;
    fn speed(v: f64) -> f64 {
        // Even steps in pitch from 0.1 Hz to 1 kHz, standing still at 0.
        if v < 1.0 {
            0.1 * v
        } else {
            0.1 * math::powf(1e4, (v - 1.0) / 126.0)
        }
    }
    fn gain(db: f64) -> f64 {
        math::powf(10.0, db / 20.0)
    }
    fn wave(turn: f64, step: f64) -> f64 {
        let x = 4.0 * turn + 0.5;
        let x = x - math::floor(x);
        // The jump is rounded over a sample to either side, so a fast saw does not alias as harshly.
        let d = (4.0 * step.abs()).clamp(1e-6, 0.5);
        let corner = |t: f64| t + t - t * t - 1.0;
        let blep = if x < d {
            corner(x / d)
        } else if x > 1.0 - d {
            let t = (x - 1.0) / d;
            t * t + t + t + 1.0
        } else {
            0.0
        };
        2.0 * x - 1.0 - blep
    }
}

/// The saw's low-pass, a channel's last two inputs and outputs in `z`.
#[derive(Default)]
struct Shaper {
    b: Ramp,
    a1: Ramp,
    a2: Ramp,
    z: [[f64; 4]; 2],
}
impl Shaper {
    fn set(&mut self, hz: f64, q: f64, rate: f64, n: i32, now: bool) {
        let k = math::tan(PI * hz.min(0.46 * rate) / rate);
        let d = 1.0 / (1.0 + k / q + k * k);
        self.b.to(k * k * d, n, now);
        self.a1.to(2.0 * (k * k - 1.0) * d, n, now);
        self.a2.to((1.0 - k / q + k * k) * d, n, now);
    }
    #[inline]
    fn run(&mut self, x: [f64; 2], ceiling: f64) -> [f64; 2] {
        let (b, a1, a2) = (self.b.next(), self.a1.next(), self.a2.next());
        core::array::from_fn(|ch| {
            let [x1, x2, y1, y2] = self.z[ch];
            let y = (b * (x[ch] + 2.0 * x1 + x2) - a1 * y1 - a2 * y2).clamp(-ceiling, ceiling);
            self.z[ch] = [x[ch], x1, y, y1];
            y
        })
    }
}

pub struct TechModulation<V: Voice> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; P::COUNT],
    phase: f64,
    step: Ramp,
    depth: Ramp,
    gain: Ramp,
    plain: Ramp,
    modulated: Ramp,
    feedback: [Ramp; 2],
    dry: Ramp,
    wet: Ramp,
    tap: [Tap; 2],
    low_cut: Cascade<1>,
    high_cut: Shaper,
    damping: [Cascade<1>; 2],
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaTechModulation = TechModulation<Yamaha>;
pub type OscairnTechModulation = TechModulation<Oscairn>;

impl<V: Voice> TechModulation<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..P::COUNT]);
        let rate = self.rate;
        let n = (math::lround(FADE_SECONDS * rate) as i32).max(1);
        self.step.to(V::speed(value(p[P::SPEED], 0.0, 127.0, 64.0)) / 4.0 / rate, n, now);
        self.depth.to(value(p[P::DEPTH], 0.0, 127.0, 64.0) / 127.0, n, now);
        self.gain.to(V::gain(value(p[P::GAIN], -12.0, 12.0, 0.0)), n, now);
        let balance = tempo_balance(value(p[P::BALANCE], -63.0, 63.0, 0.0));
        self.plain.to(0.5 * balance.dry, n, now);
        self.modulated.to(balance.wet, n, now);
        let mix = tempo_balance(value(p[P::MIX], -63.0, 63.0, 0.0));
        self.dry.to(mix.dry, n, now);
        self.wet.to(mix.wet, n, now);

        let mut low_cut: Section = taken(|b| highpass1(b, rate, value(p[P::LOW_CUT], 20.0, 8000.0, 20.0)));
        low_cut[..3].iter_mut().for_each(|b| *b *= V::LEVEL);
        self.low_cut.set([low_cut], false, now);
        let high_cut = value(p[P::HIGH_CUT], 1000.0, 20000.0, 20000.0);
        self.high_cut.set(high_cut, value(p[P::RESONANCE], 1.0, 12.0, 1.0), rate, n, now);

        // The offset is in 44.1 kHz samples and shortens the right side.
        let samples = ms_line_seconds(value(p[P::DELAY], 0.1, MAX_DELAY_MS, 1.0)) * DESIGN_RATE;
        let offset = value(p[P::OFFSET], 0.0, 884.0, 0.0);
        let feedback = value(p[P::FEEDBACK], -63.0, 63.0, 0.0);
        let damping = value(p[P::DAMPING], 0.1, 1.0, 1.0);
        let sides = [(0.0, 0.0, 0.0), (offset, value(p[P::FEEDBACK_OFFSET], -63.0, 63.0, 0.0), value(p[P::DAMPING_OFFSET], -0.9, 0.9, 0.0))];
        for (side, (offset, level, damp)) in sides.into_iter().enumerate() {
            // Whole samples, so that repeats keep their highs.
            self.tap[side].set(math::round((samples - offset).max(1.0) * rate / DESIGN_RATE).max(1.0), now);
            self.feedback[side].to(feedback_gain((feedback + level).clamp(-63.0, 63.0)), n, now);
            let g = damping_coefficient(damping + damp);
            self.damping[side].set([if g == 0.0 { UNITY } else { moved([1.0 - g, g, 0.0, 0.0, 0.0], rate) }], false, now);
        }
    }
}

impl<V: Voice> Kernel for TechModulation<V> {
    const PARAMS: usize = P::COUNT;
    fn memory(rate: f64) -> usize {
        2 * (math::ceil(MAX_DELAY_MS / 1000.0 * safe_rate(rate)) as usize + 4)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let glide = 1.0 - math::exp(-1.0 / (GLIDE_S * rate));
        TechModulation {
            rate,
            len: Self::memory(rate) / 2,
            write: 0,
            last: [f32::NAN; P::COUNT],
            phase: 0.0,
            step: Ramp::default(),
            depth: Ramp::default(),
            gain: Ramp::default(),
            plain: Ramp::default(),
            modulated: Ramp::default(),
            feedback: Default::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            tap: [Tap { glide, ..Tap::default() }; 2],
            low_cut: Cascade::new(rate),
            high_cut: Shaper::default(),
            damping: [Cascade::new(rate), Cascade::new(rate)],
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        let lines = [&mut line_l[..self.len], &mut line_r[..self.len]];
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.low_cut.step();
            let step = self.step.next();
            let (depth, gain) = (self.depth.next(), self.gain.next());
            let (plain, modulated) = (self.plain.next(), self.modulated.next());
            let (dry, wet) = (self.dry.next(), self.wet.next());
            let x = [input(*l), input(*r)];
            let saw = self.high_cut.run(x.map(|x| V::wave(self.phase + V::PUSH * x, step)), V::CEILING);
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = x[ch];
                let ring = 1.0 - depth + depth * (gain * saw[ch]).clamp(-1.0, 1.0);
                let y = self.low_cut.run(ch, x);
                self.tap[ch].advance();
                let echo = read_linear(lines[ch], self.write, self.tap[ch].current);
                self.damping[ch].step();
                let back = self.feedback[ch].next() * self.damping[ch].run(0, echo);
                lines[ch][self.write] = (modulated * ring * y + back) as f32;
                peak = peak.max(x.abs()).max(echo.abs()).max(y.abs());
                // The unmodulated part has no echo.
                *side = (dry * x + wet * (plain * y + echo)) as f32;
            }
            self.phase += step;
            self.phase -= math::floor(self.phase);
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + self.len as f64 / self.rate
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
