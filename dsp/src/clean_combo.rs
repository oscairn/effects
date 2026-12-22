// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Clean Combo type (Amp parameter set 2): the neutral [`OscairnCleanCombo`] and the measured
//! [`YamahaJazzCombo`].
//!
//! The signal path is that of a clean two-speaker combo: the two inputs summed, an optional distortion stage, volume
//! with a bright network, tone controls, the output level, a cabinet with a choice of microphone position and early
//! reflections, and a chorus or vibrato whose direct and modulated sounds go to different sides. The models give each
//! block its laws.
use crate::cabinet::{back, Cabinet, Measured, Neutral, Speakers, CABINETS};
use crate::eq::{self, DESIGN_RATE};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_delay::Tap;
use crate::oversample::Drive;
use crate::sections::{bilinear, high_pass1, moved, scaled, second_order, taken, tone_circuit, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};
use core::marker::PhantomData;

/// Parameter indices within Amp parameter set 2.
pub mod params {
    pub const PANNING: usize = 0;
    pub const VOLUME: usize = 1;
    pub const DISTORTION: usize = 2;
    pub const BASS: usize = 3;
    pub const MIDDLE: usize = 4;
    pub const TREBLE: usize = 5;
    pub const HIGH_TREBLE: usize = 6;
    pub const SPEAKER: usize = 7;
    pub const SPEAKER_AIR: usize = 8;
    pub const MIC_POSITION: usize = 9;
    pub const CHORUS: usize = 10;
    pub const VIB_SPEED: usize = 11;
    pub const DEPTH: usize = 12;
    pub const OUTPUT: usize = 13;
    pub const COUNT: usize = 14;
}

/// Gains and levels ramp over this long.
const RAMP_SECONDS: f64 = 0.005;
/// The longest modulated delay.
const MOD_SECONDS: f64 = 0.016;
const REST_LEVEL: f64 = 1e-7;

/// The distortion stage at one setting: gain in, gain out, the high-pass before (Hz) and the low-pass after.
pub struct Stage {
    drive: f64,
    level: f64,
    high_pass: f64,
    low_pass: [f64; 5],
}

/// Knob positions, 0 to 1.
pub struct Knobs {
    volume: f64,
    bass: f64,
    middle: f64,
    treble: f64,
    high_treble: f64,
}

/// The modulated path's sweep: Hz, depth and centre in ms, and whether the wave is a triangle (else a sine).
pub struct Sweep {
    hz: f64,
    depth: f64,
    centre: f64,
    triangle: bool,
}

pub trait Model {
    type Speakers: Speakers;
    /// `d` is the Distortion knob, 0 to 1.
    fn stage(d: f64, rate: f64) -> Stage;
    fn curve(x: f32) -> f32;
    /// Volume, tone and the fixed filters around them.
    #[doc(hidden)]
    fn tone(k: &Knobs, rate: f64) -> [[f64; 5]; TONE];
    /// The most the level into Output Level can be.
    const CLIP: f64;
    /// The gain of Output Level 127; below it the gain goes with the square.
    const OUTPUT: f64;
    /// `speed` and `depth` are knobs, 0 to 1.
    fn sweep(vibrato: bool, speed: f64, depth: f64) -> Sweep;
}
const TONE: usize = 6;

pub struct Oscairn;
impl Model for Oscairn {
    type Speakers = Neutral;
    fn stage(d: f64, rate: f64) -> Stage {
        // 0 to 40 dB of drive, most of it taken back so the knob adds dirt more than level.
        let drive = math::powf(100.0, d);
        Stage { drive, level: math::powf(drive, -0.7), high_pass: 40.0, low_pass: taken(|b| eq::lowpass1(b, rate, 9000.0 - 4000.0 * d)) }
    }
    fn curve(x: f32) -> f32 {
        x / (1.0 + x.abs())
    }
    fn tone(k: &Knobs, rate: f64) -> [Section; TONE] {
        let db = |x: f64, range: f64| (2.0 * x - 1.0) * range;
        [
            taken(|b| eq::first_order_shelf_at(b, 150.0, db(k.bass, 12.0), false, rate)),
            taken(|b| eq::peaking(b, rate, 500.0, db(k.middle, 9.0), 0.7, false)),
            taken(|b| eq::first_order_shelf_at(b, 2500.0, db(k.treble, 12.0), true, rate)),
            taken(|b| eq::first_order_shelf_at(b, 7000.0, db(k.high_treble, 9.0), true, rate)),
            scaled(UNITY, 4.0 * k.volume * k.volume),
            UNITY,
        ]
    }
    const CLIP: f64 = f64::INFINITY;
    /// Unity with Volume at 5 and Output Level at 100.
    const OUTPUT: f64 = 1.6129;
    fn sweep(vibrato: bool, speed: f64, depth: f64) -> Sweep {
        if vibrato {
            // The same pitch bend at every speed.
            let hz = 2.0 * math::powf(5.0, speed);
            Sweep { hz, depth: 2.4 * depth / hz, centre: 6.0, triangle: false }
        } else {
            Sweep { hz: 0.6, depth: 2.5 * depth, centre: 7.0, triangle: true }
        }
    }
}

/// The measured combo. At 44.1 kHz the clean path and the cabinets differ from the instrument's by a residual 34 to
/// 44 dB down on noise. The distortion stage is a likeness: up to a quarter of its knob the harmonics that matter are
/// within 3 dB; above it the level is within 1.6 dB, but the third harmonic is 3 to 6 dB strong and the instrument's
/// even harmonics are missing.
pub struct Yamaha;

/// Volume and High Treble: a source resistance, the volume pot (with a fixed part above it, loaded at its wiper), and
/// across the pot's upper part a capacitor in series with the High Treble pot. Megohms and microfarads.
const POT: f64 = 0.9099;
const POT_TOP: f64 = 0.0901;
const POT_LOAD: f64 = 0.9158;
const POT_SOURCE: f64 = 0.04653;
const BRIGHT: f64 = 0.00052;

/// The tone stack: the common three-knob network (treble pot, bass pot, middle resistance, slope resistor and three
/// capacitors), in ohms and farads.
const R_TREBLE: f64 = 370_137.0;
const R_BASS: f64 = 231_263.0;
const R_MIDDLE: f64 = 8979.0;
const R_SLOPE: f64 = 100_000.0;
const C_TREBLE: f64 = 86.5e-12;
const C_BASS: f64 = 58.7143e-9;
const C_MIDDLE: f64 = 52.4359e-9;
/// The bass pot's taper, and the treble pot's reach.
const BASS_TAPER: f64 = 2.4;
const TREBLE_REACH: f64 = 1.0906;

/// The stage at these positions of the Distortion knob: gain in, gain out, the pole of the
/// one-pole low-pass after it at 44.1 kHz, and the high-pass before it (Hz).
const STAGE_AT: [f64; 6] = [0.01, 0.1, 0.25, 0.5, 0.75, 1.0];
const STAGE_DRIVE_DB: [f64; 6] = [3.677, 9.194, 14.361, 27.159, 40.828, 47.959];
const STAGE_LEVEL: [f64; 6] = [0.6985, 0.6497, 0.5441, 0.64, 0.60, 0.58];
const STAGE_POLE: [f64; 6] = [0.175, 0.232, 0.35, 0.55, 0.66, 0.70];
const STAGE_HIGH_PASS: [f64; 6] = [10.0, 35.0, 55.0, 95.0, 150.0, 200.0];

/// Vibrato speed and full depth (ms) at these positions of the Vib Speed knob.
const SPEED_AT: [f64; 9] = [0.0, 0.1, 0.25, 0.35, 0.5, 0.6, 0.75, 0.87, 1.0];
const SPEED_HZ: [f64; 9] = [2.019, 2.061, 2.376, 2.776, 3.680, 4.479, 6.161, 7.949, 10.619];
const SPEED_DEPTH: [f64; 9] = [1.653, 1.630, 1.526, 1.406, 1.204, 1.087, 0.880, 0.739, 0.606];

/// The gain of the measured chain at Output Level 84, where it was taken.
const CHAIN_GAIN: f64 = 28.17;

/// The volume pot with its bright network, as a bilinear section at 44.1 kHz.
fn volume_section(volume: f64, high_treble: f64) -> Section {
    if volume <= 0.0 {
        return scaled(UNITY, 0.0);
    }
    let above = POT_TOP + POT * (1.0 - volume);
    let bright = POT * (1.0 - high_treble);
    let below = 1.0 / (1.0 / (POT * volume) + 1.0 / POT_LOAD);
    let c = BRIGHT * 2.0 * DESIGN_RATE;
    let (whole, rest) = ((above + bright) * c, below + POT_SOURCE);
    bilinear([below, below * whole, 0.0], [rest + above, rest * whole + above * bright * c, 0.0])
}

/// The tone stack as two bilinear sections at 44.1 kHz.
fn tone_sections(bass: f64, middle: f64, treble: f64) -> [Section; 2] {
    let r2 = math::powf(bass, BASS_TAPER) * R_BASS + 1.0;
    tone_circuit([R_TREBLE, r2, middle * R_MIDDLE + 1.0, R_SLOPE], [C_TREBLE, C_BASS, C_MIDDLE], treble * TREBLE_REACH)
}

impl Model for Yamaha {
    type Speakers = Measured;
    fn stage(d: f64, rate: f64) -> Stage {
        let pole = interp(&STAGE_AT, &STAGE_POLE, d);
        Stage {
            drive: math::powf(10.0, interp(&STAGE_AT, &STAGE_DRIVE_DB, d) / 20.0),
            level: interp(&STAGE_AT, &STAGE_LEVEL, d),
            high_pass: interp(&STAGE_AT, &STAGE_HIGH_PASS, d),
            low_pass: moved([1.0 - pole, 0.0, 0.0, -pole, 0.0], rate),
        }
    }
    fn curve(x: f32) -> f32 {
        let x = x.clamp(-1.0, 1.0);
        x - 0.5 * x * x.abs()
    }
    fn tone(k: &Knobs, rate: f64) -> [Section; TONE] {
        let high_pass = |p: f64| [(1.0 + p) / 2.0, -(1.0 + p) / 2.0, 0.0, -p, 0.0];
        // Two of the three input high-passes as one section.
        let g = (1.0 + 0.9984) / 2.0;
        let double = [g * g, -2.0 * g * g, g * g, -2.0 * 0.9984, 0.9984 * 0.9984];
        let n = (1.0 - 0.5208) / (1.0 + 0.2205);
        let low_pass = [n, 0.2205 * n, 0.0, -0.5208, 0.0];
        let [t1, t2] = tone_sections(k.bass, k.middle, k.treble);
        [
            double,
            high_pass(0.9968),
            low_pass,
            volume_section(k.volume, k.high_treble),
            t1,
            scaled(t2, CHAIN_GAIN / Self::OUTPUT * (127.0 * 127.0) / (84.0 * 84.0)),
        ]
        .map(|s| moved(s, rate))
    }
    /// The clean path clips hard here, before Output Level.
    const CLIP: f64 = 0.683;
    const OUTPUT: f64 = 1.0;
    fn sweep(vibrato: bool, speed: f64, depth: f64) -> Sweep {
        // The Depth knob's taper.
        let depth = depth * (1.684 - 0.684 * depth);
        if vibrato {
            Sweep { hz: interp(&SPEED_AT, &SPEED_HZ, speed), depth: depth * interp(&SPEED_AT, &SPEED_DEPTH, speed), centre: 11.15, triangle: false }
        } else {
            Sweep { hz: 0.65, depth: 2.99 * depth, centre: 8.0, triangle: true }
        }
    }
}

pub struct CleanCombo<M: Model> {
    rate: f64,
    drive: Drive,
    stage_high: Cascade<1>,
    stage_low: Cascade<1>,
    /// How much of the stage is heard: 1 but for the first hundredth of the knob.
    stage: Ramp,
    stage_drive: Ramp,
    stage_level: Ramp,
    tone: Cascade<TONE>,
    output: Ramp,
    cabinet: Cabinet,
    mod_len: usize,
    mod_w: usize,
    mod_filter: Cascade<2>,
    tap: Tap,
    phase: f64,
    triangle: bool,
    speed: f64,
    depth: Ramp,
    centre: Ramp,
    /// How much of the chorus is heard, and the sides' shares of the direct and the modulated sound.
    chorus: Ramp,
    near: Ramp,
    far: Ramp,
    level: f64,
    last: [f32; params::COUNT],
    model: PhantomData<M>,
}

pub type OscairnCleanCombo = CleanCombo<Oscairn>;
pub type YamahaJazzCombo = CleanCombo<Yamaha>;

fn mod_frames(rate: f64) -> usize {
    math::ceil(MOD_SECONDS * rate) as usize + 4
}

impl<M: Model> CleanCombo<M> {
    fn ramp(&self) -> i32 {
        (math::lround(RAMP_SECONDS * self.rate) as i32).max(1)
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let p = &p[..params::COUNT];
        if self.last[..] == *p {
            return;
        }
        let was = self.last;
        self.last.copy_from_slice(p);
        let changed = |i: usize| was[i] != p[i];
        let n = self.ramp();
        let knob = |i: usize| (p[i] as f64 / 10.0).clamp(0.0, 1.0);
        let step = |i: usize, top: i64| math::lround(p[i] as f64).clamp(0, top) as usize;

        if changed(params::DISTORTION) {
            let d = knob(params::DISTORTION);
            let s = M::stage(d, self.rate);
            self.stage.to((d * 100.0).min(1.0), n, now);
            self.stage_drive.to(s.drive, n, now);
            self.stage_level.to(s.level, n, now);
            self.stage_high.set([high_pass1(s.high_pass, self.rate)], false, now);
            self.stage_low.set([s.low_pass], false, now);
        }
        if (params::VOLUME..=params::HIGH_TREBLE).any(changed) {
            let knobs = Knobs {
                volume: knob(params::VOLUME),
                bass: knob(params::BASS),
                middle: knob(params::MIDDLE),
                treble: knob(params::TREBLE),
                high_treble: knob(params::HIGH_TREBLE),
            };
            self.tone.set(M::tone(&knobs, self.rate), false, now);
        }
        let level = (p[params::OUTPUT] as f64 / 127.0).clamp(0.0, 1.0);
        self.output.to(level * level * M::OUTPUT, n, now);

        if (params::SPEAKER..=params::MIC_POSITION).any(changed) {
            let edge = step(params::MIC_POSITION, 1) == 1;
            self.cabinet.set::<M::Speakers>(step(params::SPEAKER, CABINETS as i64), step(params::SPEAKER_AIR, 2), edge, n, now);
        }

        let mode = step(params::CHORUS, 2);
        self.chorus.to((mode > 0) as i32 as f64, n, now);
        if mode > 0 || now {
            let s = M::sweep(mode == 2, knob(params::VIB_SPEED), knob(params::DEPTH));
            let samples = self.rate / 1000.0;
            self.triangle = s.triangle;
            self.speed = s.hz / self.rate;
            self.depth.to(s.depth * samples, n, now);
            self.centre.to(s.centre * samples, n, now);
        }
        // Panning 0 puts both sounds on both sides alike, 10 the direct sound left and the modulated one right.
        let angle = PI / 4.0 * (1.0 - knob(params::PANNING));
        self.near.to(math::cos(angle), n, now);
        self.far.to(math::sin(angle), n, now);
    }

    fn sweep_now(&self) -> f64 {
        if self.triangle {
            1.0 - 4.0 * (self.phase - 0.5).abs()
        } else {
            math::sin(2.0 * PI * self.phase)
        }
    }
}

impl<M: Model> Kernel for CleanCombo<M> {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        Cabinet::frames(rate) + mod_frames(rate)
    }

    fn new(rate: f64) -> Self {
        CleanCombo {
            rate,
            drive: Drive::new(),
            stage_high: Cascade::new(rate),
            stage_low: Cascade::new(rate),
            stage: Ramp::default(),
            stage_drive: Ramp::default(),
            stage_level: Ramp::default(),
            tone: Cascade::new(rate),
            output: Ramp::default(),
            cabinet: Cabinet::new::<M::Speakers>(rate),
            mod_len: mod_frames(rate),
            mod_w: 0,
            mod_filter: Cascade::new(rate),
            // No glide, only the reader's limit of half a sample a sample when the sweep's centre moves.
            tap: Tap { glide: 1.0, ..Tap::default() },
            phase: 0.0,
            triangle: false,
            speed: 0.0,
            depth: Ramp::default(),
            centre: Ramp::default(),
            chorus: Ramp::default(),
            near: Ramp::default(),
            far: Ramp::default(),
            level: 0.0,
            last: [f32::NAN; params::COUNT],
            model: PhantomData,
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.mod_filter.set([high_pass1(30.0, self.rate), second_order(7900.0, 0.9, false, self.rate)], false, true);
        self.update(p, true);
        self.tap.set(self.centre.v, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        self.cabinet.prepare::<M::Speakers>(self.ramp());
        let (air_line, mod_line) = memory.split_at_mut(Cabinet::frames(self.rate));
        let mut peak = 0.0f64;
        for i in 0..BLOCK {
            for c in [&mut self.stage_high, &mut self.stage_low] {
                c.step();
            }
            self.tone.step();
            let x = 0.5 * (left[i] as f64 + right[i] as f64);
            peak = peak.max(x.abs());

            let driven = self.stage_high.run(0, x * self.stage_drive.next());
            let driven = self.stage_low.run(0, self.drive.run(driven as f32, M::curve) as f64) * self.stage_level.next();
            let stage = self.stage.next();
            let x = x + stage * (driven - x);

            let x = self.tone.run(0, x).clamp(-M::CLIP, M::CLIP) * self.output.next();
            let x = self.cabinet.run(x, air_line);
            peak = peak.max(x.abs());

            let w = self.mod_w;
            mod_line[w] = self.mod_filter.run(0, x) as f32;
            let (depth, centre) = (self.depth.next(), self.centre.next());
            self.tap.set((centre + depth * self.sweep_now()).clamp(1.0, (self.mod_len - 2) as f64), false);
            self.tap.advance();
            self.phase += self.speed;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            let whole = self.tap.current as usize;
            let part = self.tap.current - whole as f64;
            let modulated = mod_line[back(w, whole, self.mod_len)] as f64 * (1.0 - part) + mod_line[back(w, whole + 1, self.mod_len)] as f64 * part;
            self.mod_w = if w + 1 == self.mod_len { 0 } else { w + 1 };

            let (chorus, near, far) = (self.chorus.next(), self.near.next(), self.far.next());
            left[i] = (x + chorus * (near * x + far * modulated - x)) as f32;
            right[i] = (x + chorus * (far * x + near * modulated - x)) as f32;
        }
        self.level = peak;
    }

    fn at_rest(&self) -> bool {
        self.level < REST_LEVEL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::vec::Vec;

    const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

    /// Volume 6, no distortion, tone in the middle, no cabinet, no chorus, output 84.
    fn plain() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[..params::COUNT].copy_from_slice(&[5.0, 6.0, 0.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 0.0, 5.0, 5.0, 84.0]);
        p
    }

    fn with(set: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
        let mut p = plain();
        for &(i, v) in set {
            p[i] = v;
        }
        p
    }

    /// Both channels of `level` times a sine at `hz` on both inputs.
    fn run<M: Model>(rate: f64, seconds: f64, hz: f64, level: f64, p: impl Fn(f64) -> [f32; MAX_PARAMS]) -> [Vec<f32>; 2] {
        let mut k = CleanCombo::<M>::new(rate);
        let mut memory = alloc::vec![0.0; CleanCombo::<M>::memory(rate)];
        k.initialize(&p(0.0), &mut memory);
        let mut out = [Vec::new(), Vec::new()];
        for b in 0..(seconds * rate) as usize / BLOCK {
            let mut l: [f32; BLOCK] = core::array::from_fn(|i| (level * math::sin(2.0 * PI * hz * (b * BLOCK + i) as f64 / rate)) as f32);
            let mut r = l;
            k.process(&p((b * BLOCK) as f64 / rate), 120.0, &mut memory, &mut l, &mut r);
            assert!(l.iter().chain(&r).all(|x| x.is_finite()));
            out[0].extend(l);
            out[1].extend(r);
        }
        out
    }

    fn gain_db<M: Model>(rate: f64, hz: f64, p: [f32; MAX_PARAMS]) -> f64 {
        let [l, _] = run::<M>(rate, 0.6, hz, 0.001, |_| p);
        let tail = &l[l.len() / 2..];
        10.0 * math::log10(2.0 * tail.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / tail.len() as f64) + 60.0
    }

    #[test]
    fn the_tone_stack_matches_its_circuit() {
        // The network solved node by node (bass, middle, treble knobs, Hz, dB).
        for (b, m, t, hz, want) in [
            (0.5, 0.5, 0.5, 80.0, -13.844),
            (0.5, 0.5, 0.5, 700.0, -22.912),
            (0.5, 0.5, 0.5, 6000.0, -6.941),
            (1.0, 0.0, 1.0, 80.0, -10.169),
            (1.0, 0.0, 1.0, 700.0, -19.212),
            (1.0, 0.0, 1.0, 6000.0, -1.339),
            (0.0, 1.0, 0.3, 80.0, -21.674),
            (0.0, 1.0, 0.3, 700.0, -20.004),
            (0.0, 1.0, 0.3, 6000.0, -9.917),
            (0.8, 0.2, 0.0, 80.0, -10.493),
            (0.8, 0.2, 0.0, 700.0, -26.403),
            (0.8, 0.2, 0.0, 6000.0, -33.124),
        ] {
            let w = 2.0 * PI * hz / DESIGN_RATE;
            let db: f64 = tone_sections(b, m, t)
                .iter()
                .map(|s| {
                    let square = |a: f64, b: f64, c: f64| {
                        let (re, im) = (a + b * math::cos(w) + c * math::cos(2.0 * w), b * math::sin(w) + c * math::sin(2.0 * w));
                        re * re + im * im
                    };
                    10.0 * math::log10(square(s[0], s[1], s[2]) / square(1.0, s[3], s[4]))
                })
                .sum();
            assert!((db - want).abs() < 0.02, "{b} {m} {t} {hz}: {db} dB, {want} dB");
        }
    }

    #[test]
    fn the_response_holds_across_rates() {
        for p in [plain(), with(&[(params::SPEAKER, 8.0)]), with(&[(params::SPEAKER, 2.0), (params::MIC_POSITION, 1.0), (params::SPEAKER_AIR, 2.0)])] {
            for hz in [100.0, 1000.0, 5000.0] {
                let (o, y) = (gain_db::<Oscairn>(44100.0, hz, p), gain_db::<Yamaha>(44100.0, hz, p));
                for rate in [48000.0, 96000.0] {
                    assert!((gain_db::<Oscairn>(rate, hz, p) - o).abs() < 1.0);
                    assert!((gain_db::<Yamaha>(rate, hz, p) - y).abs() < 1.0);
                }
            }
        }
    }

    #[test]
    fn volume_zero_is_silent_and_the_neutral_amp_is_flat() {
        for volume in [gain_db::<Oscairn>(48000.0, 500.0, with(&[(params::VOLUME, 0.0)])), gain_db::<Yamaha>(48000.0, 500.0, with(&[(params::VOLUME, 0.0)]))] {
            assert!(volume < -100.0);
        }
        for hz in [50.0, 500.0, 5000.0] {
            let db = gain_db::<Oscairn>(48000.0, hz, with(&[(params::VOLUME, 5.0), (params::OUTPUT, 100.0)]));
            assert!(db.abs() < 0.1, "{hz}: {db}");
        }
    }

    fn extremes<M: Model>() {
        for rate in RATES {
            for knobs in [0.0, 10.0] {
                for speaker in 0..=CABINETS {
                    let mut p = [knobs as f32; MAX_PARAMS];
                    p[params::SPEAKER] = speaker as f32;
                    p[params::SPEAKER_AIR] = 2.0;
                    p[params::MIC_POSITION] = (speaker % 2) as f32;
                    p[params::CHORUS] = (speaker % 3) as f32;
                    p[params::OUTPUT] = 127.0;
                    let mut k = CleanCombo::<M>::new(rate);
                    let mut memory = alloc::vec![0.0; CleanCombo::<M>::memory(rate)];
                    k.initialize(&p, &mut memory);
                    for b in 0..(3.0 * rate) as usize / BLOCK {
                        let level = if (b * BLOCK) as f64 > 0.2 * rate { 0.0 } else { 2.0 };
                        let mut l = [if b % 6 < 3 { level } else { -level }; BLOCK];
                        let mut r = l;
                        k.process(&p, 120.0, &mut memory, &mut l, &mut r);
                        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
                    }
                    assert!(k.at_rest(), "{rate} {knobs} {speaker}: {}", k.level);
                }
            }
        }
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        extremes::<Oscairn>();
        extremes::<Yamaha>();
    }

    #[test]
    fn the_chorus_moves_one_side() {
        // Panning 10: the direct sound alone on the left, the modulated one alone on the right.
        for mode in [1.0, 2.0] {
            let p = with(&[(params::PANNING, 10.0), (params::CHORUS, mode), (params::DEPTH, 10.0)]);
            let plain = run::<Yamaha>(48000.0, 1.0, 400.0, 0.01, |_| with(&[]));
            let out = run::<Yamaha>(48000.0, 1.0, 400.0, 0.01, |_| p);
            let differs = |ch: usize| out[ch][24000..].iter().zip(&plain[ch][24000..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(differs(0) < 1e-6 && differs(1) > 0.01, "{} {}", differs(0), differs(1));
        }
    }

    #[test]
    fn distortion_adds_harmonics() {
        // The mean square left when the sine's own frequency is taken out, against the whole.
        fn dirt<M: Model>(d: f32) -> f64 {
            let [l, _] = run::<M>(48000.0, 1.0, 400.0, 0.1, |_| with(&[(params::DISTORTION, d), (params::VOLUME, 2.0)]));
            let tail = &l[24000..];
            let (mut c, mut s, mut all) = (0.0, 0.0, 0.0);
            for (i, &x) in tail.iter().enumerate() {
                let w = 2.0 * PI * 400.0 * i as f64 / 48000.0;
                c += x as f64 * math::cos(w);
                s += x as f64 * math::sin(w);
                all += x as f64 * x as f64;
            }
            1.0 - 2.0 * (c * c + s * s) / tail.len() as f64 / all
        }
        assert!(dirt::<Oscairn>(0.0) < 1e-6 && dirt::<Yamaha>(0.0) < 1e-6);
        assert!(dirt::<Oscairn>(5.0) > 0.01 && dirt::<Yamaha>(5.0) > 0.01);
    }

    #[test]
    fn parameters_move_without_clicks() {
        fn step<M: Model>(a: [f32; MAX_PARAMS], b: [f32; MAX_PARAMS]) -> (f32, f32) {
            let largest = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            let still = |p| run::<M>(48000.0, 1.0, 100.0, 0.01, |_| p).iter().map(|x| largest(&x[9600..])).fold(0.0, f32::max);
            let moving = run::<M>(48000.0, 2.0, 100.0, 0.01, |t| if (t * 5.0) as i32 % 2 == 0 { a } else { b });
            (moving.iter().map(|x| largest(&x[9600..])).fold(0.0, f32::max), still(a).max(still(b)))
        }
        for (i, a, b) in [
            (params::VOLUME, 0.0, 10.0),
            (params::DISTORTION, 0.0, 3.0),
            (params::BASS, 0.0, 10.0),
            (params::SPEAKER, 1.0, 10.0),
            (params::SPEAKER_AIR, 0.0, 2.0),
            (params::CHORUS, 0.0, 1.0),
            (params::CHORUS, 1.0, 2.0),
            (params::PANNING, 0.0, 10.0),
            (params::OUTPUT, 0.0, 127.0),
        ] {
            let base = if i == params::SPEAKER_AIR { 3.0 } else { 0.0 };
            let (a, b) = (with(&[(params::SPEAKER, base), (i, a)]), with(&[(params::SPEAKER, base), (i, b)]));
            for (moving, still) in [step::<Oscairn>(a, b), step::<Yamaha>(a, b)] {
                assert!(moving < 4.0 * still + 0.002, "parameter {i}: {moving}, {still} when still");
            }
        }
    }
}
