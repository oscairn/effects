// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vinyl Break: the sound slows down to a stop, as a record does when its motor goes, and is live again as soon as Break
//! goes off. [`YamahaVinylBreak`] slows and fades by curves measured on the reference
//! (`data/measurements/beat-repeat-slice-vinyl/README.md`); [`OscairnVinylBreak`] brakes evenly, its level with its speed.
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len};
use crate::hall::Ramp;
use crate::math;
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const BREAK: usize = 0;
    pub const SPEED: usize = 1;
    pub const SPEED_ADJUST: usize = 2;
    pub const MIX: usize = 3;
    pub const OUTPUT_LEVEL: usize = 4;
    pub const COUNT: usize = 5;
}
use params::*;

/// The furthest a stop falls behind, in 44.1 kHz samples (Power Off at -30 %), with a little room.
const LONGEST: f64 = 205_000.0;
/// The time constant of the way between live and slowed, at 44.1 kHz.
const SWITCH: f64 = 166.0;

/// A stop: a slowing over `time` samples at 44.1 kHz, then the last of it over [`TAIL`].
struct Stop {
    time: f64,
    /// Speed falls by `slow[k] u^(k + 1)` at `u` of the time.
    slow: [f64; 5],
    /// The speed at the end of the tail, where the level is 0.
    last: f64,
    /// Level at every eighth of the time, and the power of what is left of the tail that it falls by there.
    level: [f64; 9],
    bow: f64,
}
const TAIL: f64 = 22050.0;
const MEASURED_STOPS: [Stop; 5] = [
    Stop {
        time: 26430.0,
        slow: [4.5219, -11.4073, 16.9524, -13.2257, 4.136],
        last: 0.0,
        level: [1.0, 0.71, 0.53, 0.4, 0.32, 0.262, 0.207, 0.165, 0.132],
        bow: 1.4,
    },
    Stop {
        time: 49085.0,
        slow: [0.4239, 0.2538, -0.0091, 0.1132, 0.0],
        last: 0.0643,
        level: [1.0, 0.982, 0.95, 0.905, 0.822, 0.74, 0.66, 0.618, 0.595],
        bow: 0.7,
    },
    Stop { time: 161_900.0, slow: [0.815, 0.032, 0.018, 0.0, 0.0], last: 0.0346, level: [1.0, 0.943, 0.885, 0.828, 0.77, 0.713, 0.655, 0.598, 0.54], bow: 1.0 },
    Stop { time: 245_190.0, slow: [0.8732, 0.0, 0.0, 0.0, 0.0], last: 0.05, level: [1.0, 0.938, 0.875, 0.813, 0.75, 0.688, 0.625, 0.563, 0.5], bow: 1.0 },
    Stop {
        time: 332_000.0,
        slow: [0.6657, 0.1298, 0.0338, 0.0119, 0.0],
        last: 0.0415,
        level: [1.0, 0.947, 0.894, 0.841, 0.788, 0.734, 0.681, 0.628, 0.575],
        bow: 1.0,
    },
];
/// The neutral stops' times in seconds.
const EVEN_STOPS: [f64; 5] = [0.8, 1.6, 4.0, 5.5, 7.0];

pub struct VinylBreak<const MEASURED: bool> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; COUNT],
    on: bool,
    /// The stop that runs: which, and how much longer than at Speed Adjust 0 it takes.
    stop: usize,
    stretch: f64,
    /// Samples at 44.1 kHz since the break, and how far behind the slowed sound is, in the running rate's.
    time: f64,
    lag: f64,
    moving: bool,
    /// 0 live, 1 slowed.
    blend: f64,
    dry: Ramp,
    wet: Ramp,
}
pub type YamahaVinylBreak = VinylBreak<true>;
pub type OscairnVinylBreak = VinylBreak<false>;

impl<const MEASURED: bool> VinylBreak<MEASURED> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let on = value(p[BREAK], 0.0, 1.0, 0.0) >= 0.5;
        if on && !self.on {
            self.stop = stepped(p[SPEED], 0, 4, 0) as usize;
            self.stretch = 1.0 - value(p[SPEED_ADJUST], -30.0, 30.0, 0.0) / 100.0;
            (self.time, self.lag) = (0.0, 0.0);
            // As in the reference, a record that starts with Break on is at rest.
            self.moving = !now;
        }
        self.on = on;
        if now {
            self.blend = on as u8 as f64;
        }
        let n = fade_len(self.rate);
        let mix = (value(p[MIX], -63.0, 63.0, 63.0) + 63.0) / 126.0;
        let level = math::powf(10.0, value(p[OUTPUT_LEVEL], -19.5, 12.0, 0.0) / 20.0);
        self.dry.to(level * (1.0 - mix), n, now);
        self.wet.to(level * mix, n, now);
    }

    /// The speed and level now, and whether the record still turns.
    fn turn(&self) -> (f64, f64, bool) {
        if !MEASURED {
            let v = 1.0 - self.time / (EVEN_STOPS[self.stop] * DESIGN_RATE * self.stretch);
            return (v, v, v > 0.0);
        }
        let s = &MEASURED_STOPS[self.stop];
        let time = s.time * self.stretch;
        let u = (self.time / time).min(1.0);
        let speed = 1.0 - u * s.slow.iter().rev().fold(0.0, |a, c| a * u + c);
        let k = ((u * 8.0) as usize).min(7);
        let level = s.level[k] + (u * 8.0 - k as f64) * (s.level[k + 1] - s.level[k]);
        let tail = ((self.time - time) / TAIL).max(0.0);
        (speed + tail * (s.last - speed), level * math::powf((1.0 - tail).max(0.0), s.bow), tail < 1.0)
    }
}

impl<const MEASURED: bool> Kernel for VinylBreak<MEASURED> {
    const PARAMS: usize = COUNT;
    fn memory(rate: f64) -> usize {
        2 * line_len(LONGEST, rate)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        VinylBreak {
            rate,
            len: line_len(LONGEST, rate),
            write: 0,
            last: [f32::NAN; COUNT],
            on: false,
            stop: 0,
            stretch: 1.0,
            time: 0.0,
            lag: 0.0,
            moving: false,
            blend: 0.0,
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let design = DESIGN_RATE / self.rate;
        let switch = 1.0 - math::exp(-design / SWITCH);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            let x = [left[i], right[i]].map(input);
            (line_l[self.write], line_r[self.write]) = (x[0] as f32, x[1] as f32);
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            let mut level = 0.0;
            if self.moving {
                let (speed, l, turning) = self.turn();
                level = l.max(0.0);
                self.lag += 1.0 - speed;
                self.time += design;
                self.moving = turning;
            }
            self.blend += switch * (self.on as u8 as f64 - self.blend);
            if self.blend < 1e-6 && !self.on {
                (self.blend, self.moving) = (0.0, false);
            }
            let (dry, wet) = (self.dry.next(), self.wet.next());
            if self.blend == 0.0 {
                continue;
            }
            for (y, (x, line)) in [&mut left[i], &mut right[i]].into_iter().zip(x.into_iter().zip([&*line_l, &*line_r])) {
                let slowed = if level > 0.0 { level * read_linear(line, self.write, self.lag + 1.0) } else { 0.0 };
                *y = (x + self.blend * (dry * x + wet * slowed - x)) as f32;
            }
        }
    }
    fn quiet_seconds(&self) -> f64 {
        LONGEST / DESIGN_RATE + 0.1
    }
    fn at_rest(&self) -> bool {
        !self.moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    #[test]
    fn stable_at_every_corner() {
        let corners = [(0.0, 0.0), (0.0, 4.0), (-30.0, 30.0), (-63.0, 63.0), (-19.5, 12.0)];
        survives::<YamahaVinylBreak>(&corners);
        survives::<OscairnVinylBreak>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        smooth::<OscairnVinylBreak>(&[0.0, 1.0, 0.0, 63.0, 0.0], &[(0, 1.0), (1, 2.0), (3, 0.0), (4, 6.0)]);
        smooth::<YamahaVinylBreak>(&[0.0, 1.0, 0.0, 63.0, 0.0], &[(0, 1.0), (1, 2.0), (3, 0.0), (4, 6.0)]);
    }

    /// How far each stop is behind after `time` samples, against the takes, and that it stays within the line.
    #[test]
    fn stops_are_the_measured_ones() {
        let lag = |stop: f32, adjust: f32, blocks: usize| {
            let mut k = YamahaVinylBreak::new(44100.0);
            let mut memory = vec![0.0; YamahaVinylBreak::memory(44100.0)];
            let mut p = full(&[0.0, stop, adjust, 63.0, 0.0]);
            k.initialize(&p, &mut memory);
            p[BREAK] = 1.0;
            for _ in 0..blocks {
                k.process(&p, 120.0, &mut memory, &mut [0.0; BLOCK], &mut [0.0; BLOCK]);
            }
            (k.lag, k.moving)
        };
        for (stop, samples, behind) in [(0.0, 14_250, 8349.7), (1.0, 48_030, 14_730.6), (3.0, 102_400, 18_671.0), (4.0, 156_130, 26_200.7)] {
            let got = lag(stop, 0.0, samples / BLOCK).0;
            assert!((got - behind).abs() < 0.03 * behind, "{stop}: {got} for {behind}");
        }
        let (far, moving) = lag(4.0, -30.0, 30_000);
        assert!(!moving && far < LONGEST, "{far}");
    }

    #[test]
    fn live_until_the_break_and_after_it() {
        let x = |n: usize| math::sin(n as f64 * 0.05) as f32;
        let out = run::<YamahaVinylBreak>(44100.0, 70_000, |n| full(&[(16_000..60_000).contains(&n) as u8 as f32, 0.0, 30.0, 63.0, 12.0]), x);
        assert!((0..16_000).chain(64_000..70_000).all(|n| out[n][0] == x(n)));
        assert!(out[57_000..60_000].iter().all(|y| y[0].abs() < 1e-3));
    }
}
