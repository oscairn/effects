// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Turntable type (Amp parameter set 15): the neutral [`OscairnTurntable`] and the measured
//! [`YamahaDigitalTurntable`].
//!
//! A record's surface under the sound: hiss and crackle through one resonant low-pass, with the dry sound able to
//! feed the crackle, and single clicks at a chosen density. The dry sound has a low-pass of its own.
use crate::amp_simulator_2::{printed, printed_low_pass};
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::insert::{Insert, Inserted};
use crate::math::{self, PI};
use crate::mono_amp::step;
use crate::sections::{bilinear, first_order, joined, moved, pair, Cascade};

/// Parameter indices within Amp parameter set 15.
pub mod params {
    pub const CLICKS: usize = 0;
    pub const CLICK_LEVEL: usize = 1;
    pub const TONE: usize = 2;
    pub const MOD_SPEED: usize = 3;
    pub const MOD_DEPTH: usize = 4;
    pub const SEND: usize = 5;
    pub const LOW_PASS: usize = 6;
    pub const RESONANCE: usize = 7;
    pub const NOISE: usize = 8;
    pub const DRY: usize = 9;
    pub const DRY_LOW_PASS: usize = 10;
    pub const COUNT: usize = 11;
}
use params as P;

pub type OscairnTurntable = Inserted<Turntable<true>>;
pub type YamahaDigitalTurntable = Inserted<Turntable<false>>;

/// The crackle's level at each Tone; the hiss falls by a tenth a step.
const CRACKLE: [f64; 7] = [0.0402, 0.0713, 0.1259, 0.2195, 0.3755, 0.6253, 1.0];
/// The hiss's peak at Tone 0.
const HISS: f64 = 0.0055;
/// The noise crackles where it is below minus this, once in 32 frames, ever louder down to the most.
const EDGE: f64 = 1.0 - 1.0 / 16.0;
const MOST: f64 = 0.634;
/// What the dry sound at full Send adds to the noise.
const SENT: f64 = 12.0;
/// How far the modulation pulls the noise down.
const PULLED: f64 = 0.026;
/// The right side's noise is the left's this many frames late.
const LATE: usize = 10;

/// The clicks' two clocks for each Density, in seconds between clicks. The lowest has one, without every fourth click.
const BEAT: f64 = 32768.0 / 44100.0;
const CLOCKS: [[f64; 2]; 6] = [[1.0, 0.0], [4.0 / 3.0, 3.75], [1.0, 3.5], [0.8, 3.25], [2.0 / 3.0, 3.0], [4.0 / 7.0, 2.75]];
/// The quietest and the loudest click, and what is left of one a frame later at 44.1 kHz.
const QUIETEST: f64 = 0.31;
const LOUDEST: f64 = 2.5;
const FALL: f64 = 0.695;

pub struct Turntable<const NEUTRAL: bool> {
    rate: f64,
    seed: u32,
    /// The noise runs at 44.1 kHz and is held between its values.
    clock: f64,
    noise: [f64; LATE + 1],
    at: usize,
    phase: f64,
    turn: f64,
    depth: Ramp,
    send: Ramp,
    hiss: Ramp,
    crackle: Ramp,
    after: Cascade<1>,
    straight: Cascade<1>,
    level: Ramp,
    dry: Ramp,
    density: usize,
    ticks: [f64; 2],
    count: u32,
    clicks: [f64; 2],
    fall: f64,
    click_level: Ramp,
    sounding: bool,
}

impl<const NEUTRAL: bool> Turntable<NEUTRAL> {
    /// Even between 0 and 1.
    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f64 / 4294967296.0
    }

    fn crackled(v: f64) -> f64 {
        if NEUTRAL {
            // Both ways, bending in towards the noise's peaks.
            let over = (v.abs() - 0.95).clamp(0.0, 0.1) / 0.1;
            return 1.2 * over * (2.0 - over) * v.signum();
        }
        -MOST * ((-v - EDGE) / (1.0 - EDGE)).clamp(0.0, 1.0)
    }

    fn click(&mut self) {
        for ch in 0..2 {
            let size = QUIETEST + (LOUDEST - QUIETEST) * self.random();
            let up = NEUTRAL && self.random() < 0.5;
            self.clicks[ch] += if up { size } else { -size };
        }
    }
}

impl<const NEUTRAL: bool> Insert for Turntable<NEUTRAL> {
    const PARAMS: usize = P::COUNT;

    fn new(rate: f64) -> Self {
        Turntable {
            rate,
            seed: 0x5EED_1E55,
            clock: 0.0,
            noise: [0.0; LATE + 1],
            at: 0,
            phase: 0.0,
            turn: 0.0,
            depth: Ramp::default(),
            send: Ramp::default(),
            hiss: Ramp::default(),
            crackle: Ramp::default(),
            after: Cascade::new(rate),
            straight: Cascade::new(rate),
            level: Ramp::default(),
            dry: Ramp::default(),
            density: 0,
            ticks: [0.0; 2],
            count: 0,
            clicks: [0.0; 2],
            fall: math::powf(if NEUTRAL { 0.8 } else { FALL }, DESIGN_RATE / rate),
            click_level: Ramp::default(),
            sounding: false,
        }
    }

    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let rate = self.rate;
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let part = |i: usize| get(i, 0.0, 100.0) / 100.0;
        self.density = step(p, P::CLICKS, 5);
        let tone = step(p, P::TONE, 6);
        self.turn = get(P::MOD_SPEED, 0.0, 39.7025) / rate;
        self.depth.to(part(P::MOD_DEPTH), n, now);
        self.send.to(SENT * part(P::SEND), n, now);
        self.hiss.to(HISS * (1.0 - 0.1 * tone as f64), n, now);
        self.crackle.to(CRACKLE[tone], n, now);
        let (low, q) = (get(P::LOW_PASS, 1000.0, 20000.0), get(P::RESONANCE, 1.0, 12.0));
        self.after.set([moved(bilinear([1.0, 0.0, 0.0], pair(printed(low), q)), rate)], false, now);
        let dry_low = printed_low_pass(get(P::DRY_LOW_PASS, 1000.0, 20000.0));
        let straight = moved(joined(dry_low, first_order(0.0, if NEUTRAL { 10.0 } else { 25.0 })), rate);
        self.straight.set([straight], false, now);
        self.level.to(part(P::NOISE), n, now);
        self.dry.to(part(P::DRY), n, now);
        self.click_level.to(part(P::CLICK_LEVEL), n, now);
        self.sounding = p[P::NOISE] > 0.0 || p[P::CLICK_LEVEL] > 0.0;
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.after.step();
        self.straight.step();
        self.clock += DESIGN_RATE / self.rate;
        while self.clock >= 1.0 {
            self.clock -= 1.0;
            self.at = (self.at + 1) % (LATE + 1);
            self.noise[self.at] = 2.0 * self.random() - 1.0;
        }
        self.phase += self.turn;
        self.phase -= math::floor(self.phase);
        for (i, beats) in CLOCKS[self.density].into_iter().enumerate() {
            if beats == 0.0 {
                continue;
            }
            self.ticks[i] += 1.0 / (beats * BEAT * self.rate);
            if self.ticks[i] >= 1.0 {
                self.ticks[i] -= 1.0;
                self.count = (self.count + 1) % 4;
                if self.density > 0 || self.count > 0 {
                    self.click();
                }
            }
        }
        let pulled = 1.0 - PULLED * self.depth.next() * 0.5 * (1.0 - math::sin(2.0 * PI * self.phase));
        let (send, hiss, crackle) = (self.send.next(), self.hiss.next(), self.crackle.next());
        let (level, dry, click_level) = (self.level.next(), self.dry.next(), self.click_level.next());
        let noise = [self.noise[self.at], self.noise[(self.at + 1) % (LATE + 1)]];
        let mut out = [0.0; 2];
        for (ch, out) in out.iter_mut().enumerate() {
            let v = pulled * noise[ch] + send * x[ch];
            let surface = self.after.run(ch, hiss * v + crackle * Self::crackled(v));
            *out = dry * self.straight.run(ch, x[ch]) + level * surface + click_level * self.clicks[ch];
            self.clicks[ch] *= self.fall;
        }
        out
    }

    fn still(&self) -> bool {
        !self.sounding
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kernel, BLOCK, MAX_PARAMS};

    fn silence<K: Kernel>(rate: f64, set: &[(usize, f32)]) -> std::vec::Vec<f32> {
        let mut p = [0.0; MAX_PARAMS];
        p[..P::COUNT].copy_from_slice(&[0.0, 0.0, 0.0, 0.4, 0.0, 0.0, 20000.0, 1.0, 0.0, 100.0, 20000.0]);
        for (i, v) in set {
            p[*i] = *v;
        }
        let mut k = K::new(rate);
        k.initialize(&p, &mut []);
        let mut all = std::vec::Vec::new();
        for _ in 0..(4.0 * rate) as usize / BLOCK {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            k.process(&p, 120.0, &mut [], &mut l, &mut r);
            all.extend(l);
        }
        all
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn the_surface_has_the_measured_levels_at_every_rate() {
        for rate in [44100.0, 48000.0, 96000.0] {
            for (tone, level) in [(0.0, 0.0042), (3.0, 0.0145), (6.0, 0.0648)] {
                let got = rms(&silence::<YamahaDigitalTurntable>(rate, &[(P::NOISE, 100.0), (P::TONE, tone)]));
                assert!((20.0 * (got / level).log10()).abs() < 1.0, "{rate} {tone}: {got}");
            }
        }
    }

    #[test]
    fn clicks_come_at_the_measured_density_and_nothing_sounds_with_every_level_down() {
        for (density, clicks) in [(0.0, 3..=5), (5.0, 10..=12)] {
            let x = silence::<YamahaDigitalTurntable>(44100.0, &[(P::CLICK_LEVEL, 100.0), (P::CLICKS, density)]);
            let n = x.windows(2).filter(|w| w[0].abs() < 0.01 && w[1].abs() > 0.2).count();
            assert!(clicks.contains(&n), "{density}: {n}");
        }
        assert_eq!(rms(&silence::<YamahaDigitalTurntable>(44100.0, &[])), 0.0);
        assert_eq!(rms(&silence::<OscairnTurntable>(44100.0, &[])), 0.0);
    }
}
