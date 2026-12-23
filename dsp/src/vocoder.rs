// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vocoder: the carrier (the main input) speaks what the modulator (the side input) says. The modulator goes through a
//! bank of band-passes, an envelope follower on each; the carrier goes through a second bank, each band as loud as the
//! modulator's. Formant Shift and Offset move the second bank against the first. The modulator's highs pass beside the
//! bands, so consonants stay clear. The two models are one kernel with a [`Voice`] each; the measured one's laws and
//! what is left of it are in `data/measurements/vocoder/README.md`.
use crate::eq::DESIGN_RATE;
use crate::flanger::fade_len;
use crate::hall::Ramp;
use crate::lofi::equal_power;
use crate::math::{self, PI};
use crate::oscairn_chorus::{safe_rate, stepped, value};
use crate::sections::{bilinear, second_order, Cascade, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// Whole bands, -2 to 2.
    pub const SHIFT: usize = 0;
    pub const OFFSET: usize = 1;
    /// Milliseconds, as is Release.
    pub const ATTACK: usize = 2;
    pub const RELEASE: usize = 3;
    /// The highs pass only while the carrier sounds.
    pub const GATE: usize = 4;
    /// Hz; below [`super::THRU`] the whole modulator passes.
    pub const HPF: usize = 5;
    pub const HPF_LEVEL: usize = 6;
    pub const MIX: usize = 7;
    /// Decibels; below [`super::MUTE`] nothing.
    pub const MODULATOR: usize = 8;
    pub const CARRIER: usize = 9;
    pub const NOISE: usize = 10;
    pub const OUTPUT: usize = 11;
    /// The first of ten band gains, in decibels.
    pub const GAIN: usize = 12;
    pub const COUNT: usize = 22;
}
use params::*;

/// The lowest cutoff of the highs.
pub const THRU: f64 = 500.0;
/// The lowest modulator level.
pub const MUTE: f64 = -62.0;

/// The most bands a voice has.
const BANDS: usize = 16;
type Bands = [f64; BANDS];
const KNOBS: usize = 10;

/// From one measured band to the next.
const STEP: f64 = 1.475;
/// Attack and Release name the time to fall to 1e-7 of the way.
const TIMES: f64 = 16.118;
/// The modulator's envelope times the carrier's band, to the output.
const GAIN_YAMAHA: f64 = 1024.0;
const NOISE_RMS: f64 = 0.035;
const HPF_Q: f64 = 0.7;
/// The gate opens above this carrier level.
const GATE_LEVEL: f64 = 0.03;
const GATE_ATTACK: f64 = 0.059e-3;
const GATE_RELEASE: f64 = 6.9e-3;
const GATE_FADE: f64 = 4096.0 / DESIGN_RATE;
/// The output clips 12 dB over full scale.
const CLIP: f64 = 4.0;
/// Envelopes below this are over: no carrier makes them heard.
const REST: f64 = 1e-12;

/// What the two models differ in.
pub trait Voice {
    const COUNT: usize;
    const Q: f64;
    const GAIN: f64;
    /// Noise Level's noise only where the modulator hisses, instead of all the time.
    const UNVOICED: bool;
    /// The frequencies of band `k`'s two sections.
    fn band(k: usize) -> [f64; 2];
}
pub struct Yamaha;
/// Sixteen bands from 120 Hz to 7.5 kHz.
pub struct Oscairn;

impl Voice for Yamaha {
    const COUNT: usize = 10;
    const Q: f64 = 6.0;
    const GAIN: f64 = GAIN_YAMAHA;
    const UNVOICED: bool = false;
    fn band(k: usize) -> [f64; 2] {
        // As measured: 148.8 Hz times STEP^k and 1.222 times that, but for the reference's rounding in the lows.
        const HZ: [[f64; 2]; 10] = [
            [145.2, 182.1],
            [219.6, 269.1],
            [325.1, 396.4],
            [476.4, 582.4],
            [703.3, 859.6],
            [1037.5, 1268.7],
            [1532.3, 1873.1],
            [2260.1, 2762.1],
            [3334.1, 4074.0],
            [4917.0, 6010.2],
        ];
        HZ[k]
    }
}
impl Voice for Oscairn {
    const COUNT: usize = 16;
    const Q: f64 = 8.5;
    /// Narrower bands let less through: about as loud as the measured voice on noise.
    const GAIN: f64 = 1.05 * GAIN_YAMAHA;
    const UNVOICED: bool = true;
    fn band(k: usize) -> [f64; 2] {
        let hz = 120.0 * math::powf(7500.0 / 120.0, k as f64 / 15.0);
        [hz / 1.075, hz * 1.075]
    }
}

/// Every band's two band-passes, unity at their centres. A section is `b (1 - z^-2) / (1 + a1 z^-1 + a2 z^-2)`.
#[derive(Clone, Copy)]
struct Design {
    b: [Bands; 2],
    a1: [Bands; 2],
    a2: [Bands; 2],
}
struct Filters {
    now: Design,
    step: Design,
    z: [[Bands; 2]; 2],
}

impl Filters {
    const ZERO: Design = Design { b: [[0.0; BANDS]; 2], a1: [[0.0; BANDS]; 2], a2: [[0.0; BANDS]; 2] };
    fn new() -> Self {
        Filters { now: Self::ZERO, step: Self::ZERO, z: [[[0.0; BANDS]; 2]; 2] }
    }
    /// Reaches the design after `n` calls of [`Self::step`], or `now`.
    fn aim(&mut self, to: &Design, n: usize, now: bool) {
        if now {
            self.now = *to;
        }
        let Filters { now, step, .. } = self;
        for (step, now, to) in [(&mut step.b, &now.b, &to.b), (&mut step.a1, &now.a1, &to.a1), (&mut step.a2, &now.a2, &to.a2)] {
            for s in 0..2 {
                for k in 0..BANDS {
                    step[s][k] = (to[s][k] - now[s][k]) / n as f64;
                }
            }
        }
    }
    #[inline]
    fn step(&mut self) {
        let Filters { now, step, .. } = self;
        for (now, step) in [(&mut now.b, &step.b), (&mut now.a1, &step.a1), (&mut now.a2, &step.a2)] {
            for s in 0..2 {
                for k in 0..BANDS {
                    now[s][k] += step[s][k];
                }
            }
        }
    }
    #[inline]
    fn run(&mut self, x: f64) -> Bands {
        let mut x = [x; BANDS];
        for s in 0..2 {
            let (b, a1, a2) = (&self.now.b[s], &self.now.a1[s], &self.now.a2[s]);
            let [z1, z2] = &mut self.z[s];
            for k in 0..BANDS {
                let y = b[k] * x[k] + z1[k];
                z1[k] = z2[k] - a1[k] * y;
                z2[k] = -b[k] * x[k] - a2[k] * y;
                x[k] = y;
            }
        }
        x
    }
}

fn design<V: Voice>(ratio: f64, rate: f64) -> Design {
    let mut d = Filters::ZERO;
    for k in 0..V::COUNT {
        for (s, hz) in V::band(k).into_iter().enumerate() {
            // The highest band at the top of Formant Offset is 20 kHz.
            let hz = (hz * ratio).min(0.47 * rate.min(DESIGN_RATE));
            // The bilinear transform narrows a band towards the top; at any rate as much as at 44.1 kHz.
            let narrow = |rate: f64| math::sin(2.0 * PI * hz / rate) * rate;
            let q = V::Q * narrow(rate) / narrow(DESIGN_RATE);
            let w = 1.0 / math::tan(PI * hz / rate);
            let c = bilinear([0.0, w / q, 0.0], [1.0, w / q, w * w]);
            (d.b[s][k], d.a1[s][k], d.a2[s][k]) = (c[0], c[3], c[4]);
        }
    }
    d
}

fn decibels(db: f64) -> f64 {
    math::powf(10.0, db / 20.0)
}

/// How far an envelope goes in one frame.
fn pace(seconds: f64, rate: f64) -> f64 {
    1.0 - math::exp(-1.0 / (seconds * rate))
}

/// Band `k`'s gain: the knob at its frequency, or between the two nearest.
fn gain<V: Voice>(p: &[f32; MAX_PARAMS], k: usize) -> f64 {
    let knob = |i: usize| value(p[GAIN + i], -18.0, 18.0, 0.0);
    if V::COUNT == KNOBS {
        return decibels(knob(k));
    }
    let [a, b] = V::band(k);
    let [first, second] = Yamaha::band(0);
    let at = (0.5 * math::ln(a * b / (first * second)) / math::ln(STEP)).clamp(0.0, (KNOBS - 1) as f64);
    let i = (at as usize).min(KNOBS - 2);
    decibels(knob(i) + (at - i as f64) * (knob(i + 1) - knob(i)))
}

/// Tells a hiss from a voice: the modulator's highs against its lows.
struct Hiss {
    bank: [crate::sections::Bank<1>; 2],
    level: [f64; 2],
    pace: f64,
    now: f64,
}
impl Hiss {
    fn new(rate: f64) -> Self {
        let bank = [(3000.0, true), (1200.0, false)].map(|(hz, high)| crate::sections::Bank::new([second_order(hz, 0.7, high, rate)]));
        Hiss { bank, level: [0.0; 2], pace: pace(0.005, rate), now: 0.0 }
    }
    /// 0 for a voice, 1 for a hiss.
    #[inline]
    fn next(&mut self, x: f64) -> f64 {
        for (bank, level) in self.bank.iter_mut().zip(&mut self.level) {
            *level += self.pace * (bank.run(0, x).abs() - *level);
        }
        let [high, low] = self.level;
        // Full where the highs are twice the lows; the floor keeps silence a voice.
        let target = ((high - low) / (low + 1e-5)).clamp(0.0, 1.0);
        self.now += self.pace * (target - self.now);
        self.now
    }
}

pub struct Vocoder<V: Voice> {
    rate: f64,
    side: [f64; BLOCK],
    analysis: Filters,
    synthesis: Filters,
    envelope: Bands,
    attack: f64,
    release: f64,
    /// Each band's gain, and where it is going.
    gains: Bands,
    gains_to: Bands,
    smooth: f64,
    /// Where the formants are and where they are going.
    ratio: f64,
    ratio_to: f64,
    ratio_pace: f64,
    highs: Cascade<2>,
    highs_level: Ramp,
    gated: bool,
    carrier_level: f64,
    gate: f64,
    hiss: Hiss,
    seed: u32,
    modulator: Ramp,
    carrier: Ramp,
    noise: Ramp,
    dry: Ramp,
    wet: Ramp,
    last: [f32; COUNT],
    voice: core::marker::PhantomData<V>,
}
pub type YamahaVocoder = Vocoder<Yamaha>;
pub type OscairnVocoder = Vocoder<Oscairn>;

impl<V: Voice> Vocoder<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        let part = |i: usize, fallback: f64| value(p[i], 0.0, 127.0, fallback) / 127.0;
        let square = |x: f64| x * x;

        let shift = stepped(p[SHIFT], -2, 2, 0) as f64;
        self.ratio_to = (math::powf(STEP, shift) + 0.01828 * value(p[OFFSET], -63.0, 63.0, 0.0)).max(0.4845);
        self.attack = pace(value(p[ATTACK], 1.0, 200.0, 40.0) / 1000.0 / TIMES, self.rate);
        self.release = pace(value(p[RELEASE], 10.0, 3000.0, 340.0) / 1000.0 / TIMES, self.rate);
        let output = V::GAIN * square(part(OUTPUT, 96.0));
        for k in 0..V::COUNT {
            self.gains_to[k] = output * gain::<V>(p, k);
        }

        let hz = value(p[HPF], 0.0, 16000.0, 11000.0);
        let highs = if hz < THRU { UNITY } else { second_order(hz, HPF_Q, true, self.rate) };
        self.highs.set([highs; 2], false, now);
        self.highs_level.to(square(part(HPF_LEVEL, 64.0)), n, now);
        self.gated = stepped(p[GATE], 0, 1, 1) == 1;

        let db = value(p[MODULATOR], -120.0, 24.0, 0.0);
        self.modulator.to(if db < MUTE { 0.0 } else { decibels(db) }, n, now);
        self.carrier.to(part(CARRIER, 127.0), n, now);
        // As dense at any rate; the random numbers are even, so their peak is the square root of 3 over their level.
        self.noise.to(NOISE_RMS * math::sqrt(3.0 * self.rate / DESIGN_RATE) * part(NOISE, 0.0), n, now);
        let (dry, wet) = equal_power(value(p[MIX], -63.0, 63.0, 63.0));
        self.dry.to(dry, n, now);
        self.wet.to(wet, n, now);
        if now {
            self.gains = self.gains_to;
            self.ratio = self.ratio_to;
            self.gate = if self.gated { 0.0 } else { 1.0 };
        }
    }
    /// White noise, from -1 to 1.
    #[inline]
    fn random(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        self.seed as i32 as f64 / 2147483648.0
    }
    /// Whether the gate has reached where it is going in silence.
    fn gate_rests(&self) -> bool {
        (self.gate - if self.gated { 0.0 } else { 1.0 }).abs() < 1e-6
    }
}

/// The middle of the two sides, and nothing for what is not a number: it would never leave the filters.
fn mono(l: f32, r: f32) -> f64 {
    let x = 0.5 * (l as f64 + r as f64);
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

impl<V: Voice> Kernel for Vocoder<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Vocoder {
            rate,
            side: [0.0; BLOCK],
            analysis: Filters::new(),
            synthesis: Filters::new(),
            envelope: [0.0; BANDS],
            attack: 0.0,
            release: 0.0,
            gains: [0.0; BANDS],
            gains_to: [0.0; BANDS],
            smooth: pace(0.002, rate),
            ratio: 1.0,
            ratio_to: 1.0,
            ratio_pace: pace(0.01, rate / BLOCK as f64),
            highs: Cascade::new(rate),
            highs_level: Ramp::default(),
            gated: true,
            carrier_level: 0.0,
            gate: 0.0,
            hiss: Hiss::new(rate),
            seed: 0x5EED_1E55,
            modulator: Ramp::default(),
            carrier: Ramp::default(),
            noise: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            last: [f32::NAN; COUNT],
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
        self.analysis.aim(&design::<V>(1.0, self.rate), BLOCK, true);
        self.synthesis.aim(&design::<V>(self.ratio, self.rate), BLOCK, true);
    }
    fn side(&mut self, left: &[f32; BLOCK], right: &[f32; BLOCK]) {
        self.side = core::array::from_fn(|i| mono(left[i], right[i]));
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let moving = self.ratio != self.ratio_to;
        if moving {
            self.ratio += self.ratio_pace * (self.ratio_to - self.ratio);
            if (self.ratio - self.ratio_to).abs() < 1e-6 {
                self.ratio = self.ratio_to;
            }
            self.synthesis.aim(&design::<V>(self.ratio, self.rate), BLOCK, false);
        }
        let (gate_up, gate_down, gate_pace) = (pace(GATE_ATTACK, self.rate), pace(GATE_RELEASE, self.rate), pace(GATE_FADE, self.rate));
        for i in 0..BLOCK {
            let modulator = self.modulator.next() * self.side[i];
            let carrier = mono(left[i], right[i]);

            let level = carrier.abs();
            self.carrier_level += (level - self.carrier_level) * if level > self.carrier_level { gate_up } else { gate_down };
            let open = !self.gated || self.carrier_level > GATE_LEVEL;
            self.gate += gate_pace * (if open { 1.0 } else { 0.0 } - self.gate);
            self.highs.step();
            let highs = self.highs_level.next() * self.gate * self.highs.run(0, modulator);

            let hiss = if V::UNVOICED { self.hiss.next(modulator) } else { 1.0 };
            let spoken = self.carrier.next() * carrier + self.noise.next() * hiss * self.random();
            if moving {
                self.synthesis.step();
            }
            let (heard, bands) = (self.analysis.run(modulator), self.synthesis.run(spoken));
            let mut voice = 0.0;
            for k in 0..BANDS {
                let x = heard[k].abs();
                let e = &mut self.envelope[k];
                *e += (x - *e) * if x > *e { self.attack } else { self.release };
                self.gains[k] += self.smooth * (self.gains_to[k] - self.gains[k]);
                voice += self.gains[k] * *e * bands[k];
            }

            let (dry, wet) = (self.dry.next(), self.wet.next() * (voice + highs));
            for x in [&mut left[i], &mut right[i]] {
                *x = (dry * *x as f64 + wet).clamp(-CLIP, CLIP) as f32;
            }
        }
    }
    fn at_rest(&self) -> bool {
        self.envelope.iter().all(|e| *e < REST) && self.gate_rests()
    }
}
