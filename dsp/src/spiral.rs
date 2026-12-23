// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spirals: a flanger and a phaser whose sweep climbs or falls for ever. The flanger is two combs an octave apart that
//! take turns, the phaser a bank of band-passes an octave apart that fade in at one end and out at the other; behind
//! either, the level is brought back to the input's. The pitch they stand on moves evenly or in steps of a scale.
//!
//! The Yamaha models and the neutral `Oscairn` ones are one kernel with a [`Voice`] each; the Yamaha models' laws are
//! in `data/measurements/ring-spiral/README.md`.
use crate::cross::NOTE_BEATS;
use crate::dynamic_sweep::{Line, STEP};
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// Octaves (or steps) a second, down below 0; in the models that follow the tempo, the note one lasts.
    pub const SPEED: usize = 0;
    /// The note the effect stands on, as a MIDI key.
    pub const OFFSET: usize = 1;
    pub const FEEDBACK: usize = 2;
    pub const MODE: usize = 3;
    pub const SEMITONES: usize = 4;
    pub const SCALE: usize = 5;
    pub const SYNC: usize = 6;
    pub const OFFSET_GLIDE: usize = 7;
    pub const STEP_GLIDE: usize = 8;
    pub const MIX: usize = 9;
    /// Only the models that follow the tempo have it.
    pub const DIRECTION: usize = 10;
    pub const COUNT: usize = 11;
}
use params as P;

/// What the two models differ in.
pub trait Voice {
    /// The combs' feedback at a Feedback of 0 to 1.
    fn feedback(v: f64) -> f64;
    /// The band-passes' damping there.
    fn damping(v: f64) -> f64;
    /// Where the lowest band-pass fades in, in Hz.
    const FLOOR: f64;
    /// A band-pass's level, `at` octaves above the floor.
    fn weight(at: f64) -> f64;
    /// What the reference's filters stay below their frequency by, in radians a sample at its rate.
    const SHORT: f64;
}

pub struct Yamaha;
/// Rings evenly longer with the feedback, and its bands swell and fade over the whole range.
pub struct Oscairn;

impl Voice for Yamaha {
    fn feedback(v: f64) -> f64 {
        (1.0 - 1.0 / 8192.0) * v * (2.0 - v)
    }
    fn damping(v: f64) -> f64 {
        1.0 - 127.0 / 128.0 * v * (2.0 - v)
    }
    const FLOOR: f64 = DESIGN_RATE / 686.0;
    fn weight(at: f64) -> f64 {
        let edge = at.min(BANDS as f64 - at).clamp(0.0, 1.0);
        edge * edge
    }
    const SHORT: f64 = 1.0 / 16384.0;
}
impl Voice for Oscairn {
    fn feedback(v: f64) -> f64 {
        0.98 * v
    }
    fn damping(v: f64) -> f64 {
        math::powf(0.01, v)
    }
    const FLOOR: f64 = 60.0;
    fn weight(at: f64) -> f64 {
        let s = math::sin(PI * at / BANDS as f64);
        s * s
    }
    const SHORT: f64 = 0.0;
}

/// Also the octaves the phaser's bank covers.
const BANDS: usize = 8;
/// The flanger's combs at the lowest offset reach two octaves down in delay; in 44.1 kHz samples.
const LONGEST: f64 = 2.0 * DESIGN_RATE / 8.0;
/// Scales as the semitones of an octave they hold, lowest bit first: major, natural minor, harmonic minor.
const SCALES: [u32; 3] = [0b1010_1011_0101, 0b0101_1010_1101, 0b1001_1010_1101];

fn note_to_hz(note: f64) -> f64 {
    440.0 * math::powf(2.0, (note - 69.0) / 12.0)
}

/// Where the sweep is, in octaves above the offset.
#[derive(Default)]
struct Motion {
    at: f64,
    /// The semitone the steps have reached, and how far the next one is off (0 to 1).
    semitone: i64,
    phase: f64,
}
impl Motion {
    /// `octaves` at a time without a jump: both effects repeat after that many.
    const ROUND: i64 = 12 * BANDS as i64;

    fn advance(&mut self, p: &[f32; MAX_PARAMS], speed: f64, seconds: f64) {
        let mode = stepped(p[P::MODE], 0, 2, 0);
        if mode == 0 {
            self.at += speed * seconds;
            self.semitone = math::lround(12.0 * self.at);
            self.phase = 0.0;
        } else {
            let semitones = stepped(p[P::SEMITONES], 1, 12, 1);
            // An octave a cycle, or a step.
            let steps = match (stepped(p[P::SYNC], 0, 1, 0), mode) {
                (0, _) => 1.0,
                (_, 1) => 12.0 / semitones as f64,
                _ => 7.0,
            };
            let rate = speed.abs() * steps;
            self.phase += rate * seconds;
            if self.phase >= 1.0 {
                self.phase -= math::floor(self.phase);
                let way = if speed < 0.0 { -1 } else { 1 };
                if mode == 1 {
                    self.semitone += way * semitones;
                } else {
                    let scale = SCALES[stepped(p[P::SCALE], 0, 2, 0) as usize];
                    self.semitone += way;
                    while scale >> self.semitone.rem_euclid(12) & 1 == 0 {
                        self.semitone += way;
                    }
                }
            }
            // The glide takes the listed share of a step, in whole parts of the reference's.
            const PARTS: [f64; 15] = [35.0, 31.0, 23.0, 17.0, 15.0, 11.0, 8.0, 7.0, 5.0, 4.0, 3.0, 2.0, 2.0, 1.0, 1.0];
            let parts = PARTS[stepped(p[P::STEP_GLIDE], 0, 14, 0) as usize];
            self.at += (1.0 - math::exp(-parts * rate * seconds / 0.75)) * (self.semitone as f64 / 12.0 - self.at);
        }
        let over = self.semitone.div_euclid(Self::ROUND);
        self.semitone -= over * Self::ROUND;
        self.at -= over as f64 * BANDS as f64;
    }
}

/// One of the sweep's voices: a comb, or a band-pass.
#[derive(Clone, Copy, Default)]
struct Part {
    /// How far up its range it is, in octaves.
    at: f64,
    /// The comb's delay in samples, or the band-pass's coefficient.
    pitch: Line,
    level: Line,
    /// The comb's input filter: what it takes of a new sample.
    smooth: f64,
    /// Per side: the filter's memory (the input's low-pass and last value, or the two integrators).
    z: [[f64; 2]; 2],
}

/// Brings a level back to the one it came from.
#[derive(Default)]
struct Leveller {
    /// How fast it listens, per sample.
    pace: f64,
    settle: f64,
    /// What silence counts as, a mean square.
    slack: f64,
    before: f64,
    after: f64,
    gain: f64,
}
impl Leveller {
    /// From this mean square on it levels all the way; quieter sound less and less, so that no tail is pulled up.
    const FULL: f64 = 2e-4;
    #[inline]
    fn next(&mut self, x: [f64; 2], y: [f64; 2]) -> f64 {
        let loud = |v: [f64; 2]| 0.5 * (v[0] * v[0] + v[1] * v[1]);
        self.before += self.pace * (loud(x) - self.before);
        self.after += self.pace * (loud(y) - self.after);
        let slack = 1e-12 + self.slack * (1.0 - self.before / Self::FULL).max(0.0);
        let gain = math::sqrt((self.before + slack) / (self.after + slack));
        self.gain += self.settle * (gain - self.gain);
        self.gain
    }
}

/// `PHASER` is the bank of band-passes, or else the combs; `TEMPO` takes the speed as a note.
pub struct Spiral<V: Voice, const PHASER: bool, const TEMPO: bool> {
    rate: f64,
    len: usize,
    write: usize,
    motion: Motion,
    /// The offset, on its way.
    note: f64,
    feedback: Ramp,
    /// The combs' feedback, or the band-passes' damping, this step.
    ring: Line,
    mix: Ramp,
    parts: [Part; BANDS],
    leveller: Leveller,
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaSpiralFlanger = Spiral<Yamaha, false, false>;
pub type YamahaTempoSpiralFlanger = Spiral<Yamaha, false, true>;
pub type YamahaSpiralPhaser = Spiral<Yamaha, true, false>;
pub type YamahaTempoSpiralPhaser = Spiral<Yamaha, true, true>;
pub type OscairnSpiralFlanger = Spiral<Oscairn, false, false>;
pub type OscairnSpiralPhaser = Spiral<Oscairn, true, false>;

impl<V: Voice, const PHASER: bool, const TEMPO: bool> Spiral<V, PHASER, TEMPO> {
    const PARTS: usize = if PHASER { BANDS } else { 2 };

    fn speed(p: &[f32; MAX_PARAMS], tempo: f64) -> f64 {
        if TEMPO {
            let beats = NOTE_BEATS[stepped(p[P::SPEED], 0, 19, 11) as usize];
            let hz = tempo.clamp(20.0, 999.0) / 60.0 / beats;
            if stepped(p[P::DIRECTION], 0, 1, 0) == 1 {
                -hz
            } else {
                hz
            }
        } else {
            value(p[P::SPEED], -39.7, 39.7, 0.0)
        }
    }

    fn step(&mut self, p: &[f32; MAX_PARAMS], tempo: f64, now: bool) {
        let seconds = STEP as f64 / self.rate;
        let note = value(p[P::OFFSET], 0.0, 127.0, 60.0);
        if now {
            self.note = note;
        } else {
            // Twice as long every four settings, up to four seconds; the phaser's stops at three quarters of one.
            let glide = 0.0465 * math::powf(2.0, (value(p[P::OFFSET_GLIDE], 1.0, 62.0, 12.0) - 36.0) / 4.0);
            let glide = glide.min(if PHASER { 0.744 } else { 3.963 });
            if PHASER {
                // An octave on, the bank sounds the same: it goes no further than that.
                let octaves = math::ceil((note - self.note).abs() / 12.0 - 1.0).max(0.0);
                let octaves = if note < self.note { -octaves } else { octaves };
                self.note += 12.0 * octaves;
                self.motion.at -= octaves;
                self.motion.semitone -= 12 * octaves as i64;
            }
            self.note += (1.0 - math::exp(-seconds / glide)) * (note - self.note);
            self.motion.advance(p, Self::speed(p, tempo), seconds);
        }
        self.feedback.advance(STEP as i32);
        self.ring.aim(if PHASER { V::damping(self.feedback.v) } else { V::feedback(self.feedback.v) }, now);
        let ratio = DESIGN_RATE / self.rate;
        let base = note_to_hz(self.note);
        let above = if PHASER { math::ln(base / V::FLOOR) / core::f64::consts::LN_2 } else { 0.0 };
        for (i, part) in self.parts[..Self::PARTS].iter_mut().enumerate() {
            let round = Self::PARTS as f64;
            let at = above + self.motion.at + i as f64;
            let at = at - round * math::floor(at / round);
            // Back at the other end, where it is silent.
            let turned = now || (at - part.at).abs() > 0.5 * round;
            part.at = at;
            if PHASER {
                let hz = (V::FLOOR * math::powf(2.0, at)).min(0.45 * self.rate);
                part.pitch.aim(2.0 * math::sin(PI * hz / self.rate) - V::SHORT * ratio, turned);
                part.level.aim(V::weight(at), turned);
            } else {
                let hz = base * math::powf(2.0, at - 1.0);
                part.pitch.aim((self.rate / hz).max(1.0), turned);
                part.level.aim(1.0 - (at - 1.0).abs(), turned);
                part.smooth = 1.0 - math::exp(-PI * hz / self.rate);
            }
        }
    }
}

impl<V: Voice, const PHASER: bool, const TEMPO: bool> Kernel for Spiral<V, PHASER, TEMPO> {
    const PARAMS: usize = if TEMPO { P::COUNT } else { P::COUNT - 1 };
    fn memory(rate: f64) -> usize {
        if PHASER {
            0
        } else {
            4 * line_len(LONGEST, rate)
        }
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let ratio = DESIGN_RATE / rate;
        Spiral {
            rate,
            len: line_len(LONGEST, rate),
            write: 0,
            motion: Motion::default(),
            note: 60.0,
            feedback: Ramp::default(),
            ring: Line::default(),
            mix: Ramp::default(),
            parts: [Part::default(); BANDS],
            // It listens over 20 ms.
            leveller: Leveller {
                pace: 1.0 - math::exp(-0.00113 * ratio),
                settle: 1.0 - math::powf(0.6, ratio),
                slack: if PHASER { 3e-6 } else { 1e-4 },
                gain: 1.0,
                ..Default::default()
            },
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.feedback.to(value(params[P::FEEDBACK], 0.0, 127.0, 0.0) / 127.0, 1, true);
        self.mix.to((value(params[P::MIX], -63.0, 63.0, 0.0) + 63.0) / 126.0, 1, true);
        self.step(params, 120.0, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let n = fade_len(self.rate);
        self.feedback.to(value(params[P::FEEDBACK], 0.0, 127.0, 0.0) / 127.0, n, false);
        self.mix.to((value(params[P::MIX], -63.0, 63.0, 0.0) + 63.0) / 126.0, n, false);
        self.level = 0.0;
        for i in 0..BLOCK {
            if i % STEP == 0 {
                self.step(params, tempo, false);
            }
            let x = [input(left[i]), input(right[i])];
            let ring = self.ring.next();
            let mut y = [0.0; 2];
            for (k, part) in self.parts[..Self::PARTS].iter_mut().enumerate() {
                let (pitch, level) = (part.pitch.next(), part.level.next());
                for ch in 0..2 {
                    let [a, b] = &mut part.z[ch];
                    if PHASER {
                        // A state variable filter that takes its band after half a step of its damping.
                        let f = pitch * (1.0 - 0.25 * ring * pitch);
                        let last = *b;
                        *a += f * last;
                        *b += f * (x[ch] - *a - ring * last);
                        // At the same level whatever the damping.
                        y[ch] += level * ring * (*b + 0.5 * ring * (last - *b));
                    } else {
                        // The low-pass takes the comb's lowest tooth away.
                        *a += part.smooth * (*b - *a);
                        *b = x[ch];
                        let line = &mut memory[(2 * k + ch) * self.len..][..self.len];
                        let w = x[ch] + ring * (read_linear(line, self.write, pitch) - *a);
                        line[self.write] = w as f32;
                        y[ch] += level * w;
                    }
                }
            }
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            let gain = self.leveller.next(x, y);
            let mix = self.mix.next();
            for (ch, side) in [&mut left[i], &mut right[i]].into_iter().enumerate() {
                self.level = self.level.max(x[ch].abs()).max(y[ch].abs());
                *side = (x[ch] + mix * (gain * y[ch] - x[ch])) as f32;
            }
        }
    }
    fn quiet_seconds(&self) -> f64 {
        self.len as f64 / self.rate + 0.1
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
