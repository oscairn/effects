// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the Amp Chain plugin's tube amplifier types share: the two inputs summed, an amplifier ([`Voice`]), the output
//! level, and the cabinet (`cabinet.rs`), the same on both sides.
use crate::cabinet::{Cabinet, Speakers, CABINETS};
use crate::eq::DESIGN_RATE;
use crate::hall::{interp, Ramp};
use crate::math;
use crate::sections::{bilinear, first_order, joined, pair, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Gains and levels ramp over this long.
pub(crate) const RAMP_SECONDS: f64 = 0.005;
const REST_LEVEL: f64 = 1e-7;

/// Where a type's cabinet and level are in its parameter set; Speaker Air and Mic Position follow Speaker.
pub struct Places {
    pub speaker: usize,
    pub output: usize,
    pub count: usize,
}

pub trait Voice {
    type Speakers: Speakers;
    const PLACES: Places;
    /// The gain of Output Level 127; below it the gain goes with the square.
    const OUTPUT: f64;
    fn new(rate: f64) -> Self;
    /// Takes the parameters; `now` at once, else over `n` frames.
    fn set(&mut self, p: &[f32], n: i32, now: bool);
    fn run(&mut self, x: f64) -> f64;
    /// Its slow states have come to rest.
    fn still(&self) -> bool {
        true
    }
}

pub struct MonoAmp<V: Voice> {
    rate: f64,
    voice: V,
    output: Ramp,
    cabinet: Cabinet,
    level: f64,
    last: [f32; MAX_PARAMS],
}

impl<V: Voice> MonoAmp<V> {
    fn update(&mut self, params: &[f32; MAX_PARAMS], now: bool) {
        let count = V::PLACES.count;
        if self.last[..count] == params[..count] {
            return;
        }
        let was = self.last;
        self.last[..count].copy_from_slice(&params[..count]);
        let p = &params[..count];
        let (speaker, output) = (V::PLACES.speaker, V::PLACES.output);
        let n = ramp_frames(self.rate);
        if (0..count).any(|i| was[i] != p[i] && i != output && !(speaker..speaker + 3).contains(&i)) {
            self.voice.set(p, n, now);
        }
        let level = (p[output] as f64 / 127.0).clamp(0.0, 1.0);
        self.output.to(level * level * V::OUTPUT, n, now);
        if was[speaker..speaker + 3] != p[speaker..speaker + 3] {
            self.cabinet.set::<V::Speakers>(step(p, speaker, CABINETS), step(p, speaker + 1, 2), step(p, speaker + 2, 1) == 1, n, now);
        }
    }
}

pub(crate) fn ramp_frames(rate: f64) -> i32 {
    (math::lround(RAMP_SECONDS * rate) as i32).max(1)
}

/// A knob's position, 0 to 1.
pub(crate) fn knob(p: &[f32], i: usize) -> f64 {
    (p[i] as f64 / 10.0).clamp(0.0, 1.0)
}

pub(crate) fn step(p: &[f32], i: usize, top: usize) -> usize {
    math::lround(p[i] as f64).clamp(0, top as i64) as usize
}

impl<V: Voice> Kernel for MonoAmp<V> {
    const PARAMS: usize = V::PLACES.count;

    fn memory(rate: f64) -> usize {
        Cabinet::frames(rate)
    }

    fn new(rate: f64) -> Self {
        MonoAmp { rate, voice: V::new(rate), output: Ramp::default(), cabinet: Cabinet::new::<V::Speakers>(rate), level: 0.0, last: [f32::NAN; MAX_PARAMS] }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.cabinet.prepare::<V::Speakers>(ramp_frames(self.rate));
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = 0.5 * (*l as f64 + *r as f64);
            let y = self.voice.run(x);
            let out = self.cabinet.run(y * self.output.next(), memory);
            peak = peak.max(x.abs()).max(y.abs()).max(out.abs());
            *l = out as f32;
            *r = out as f32;
        }
        self.level = peak;
    }

    fn at_rest(&self) -> bool {
        self.level < REST_LEVEL && self.voice.still()
    }
}

/// The measured amplifiers' volume pots: a common audio taper.
pub(crate) fn taper(v: f64) -> f64 {
    v * (0.008 + v * (0.274 + v * 0.718))
}

/// The measured amplifiers' soft clipper: a cubic, flat from 1 on.
#[inline]
pub(crate) fn cubic(x: f64) -> f64 {
    let x = x.clamp(-1.0, 1.0);
    1.5 * x - 0.5 * x * x * x
}

/// A tube stage: the cubic on a bias that charges while the grid is driven past a threshold on its conducting
/// side, and leaks away. The rates are per frame at 44.1 kHz.
#[derive(Clone, Copy)]
pub(crate) struct Tube {
    pub(crate) bias: f64,
    pub(crate) threshold: f64,
    pub(crate) charge: f64,
    pub(crate) leak: f64,
    pub(crate) limit: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct TubeState {
    t: Tube,
    rest: f64,
    held: f64,
    moved: f64,
}
impl TubeState {
    pub(crate) fn new(t: Tube, rate: f64) -> Self {
        let per = DESIGN_RATE / rate;
        let t = Tube { charge: t.charge * per, leak: t.leak * per, ..t };
        // The bias it settles at in silence.
        let held = (t.charge * (-t.bias - t.threshold).min(t.limit) / (t.charge + t.leak)).max(0.0);
        TubeState { t, rest: cubic(t.bias + held), held, moved: 0.0 }
    }
    #[inline]
    pub(crate) fn run(&mut self, x: f64) -> f64 {
        let w = x + self.t.bias + self.held;
        let over = (-w - self.t.threshold).min(self.t.limit).max(0.0);
        self.moved = self.t.charge * over - self.t.leak * self.held;
        self.held += self.moved;
        cubic(w) - self.rest
    }
    pub(crate) fn still(&self) -> bool {
        self.moved.abs() < 1e-9
    }
}

/// A first-order section between measured zeros and poles at the knob's position.
pub(crate) fn swept(at: &[f64], zeros: &[f64], poles: &[f64], v: f64) -> Section {
    first_order(interp(at, zeros, v), interp(at, poles, v))
}

/// Two zeros and two poles as one section at 44.1 kHz (`sections::first_order`'s conventions).
pub(crate) fn roots(zeros: [f64; 2], poles: [f64; 2]) -> Section {
    joined(first_order(zeros[0], poles[0]), first_order(zeros[1], poles[1]))
}

/// A band taken out: 1 less `depth` of a band-pass at `hz` whose corners are `width` either side of it.
pub(crate) fn notch(hz: f64, width: f64, depth: f64) -> Section {
    let [one, w, square] = pair(hz, 1.0 / (width + 1.0 / width));
    bilinear([one, w * (1.0 - depth), square], [one, w, square])
}
