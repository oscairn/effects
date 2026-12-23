// SPDX-License-Identifier: AGPL-3.0-or-later
//! Slice: a tempo-locked gate, a stepped fade over it and a pan pattern in 16ths, on beats counted from the reset.
//! [`YamahaSlice`] follows the laws in `data/measurements/beat-repeat-slice-vinyl/README.md`; [`OscairnSlice`] is the same
//! pattern at unity with rounded fades and a soft drive.
use crate::cross::{tempo_balance, Balance, NOTE_BEATS};
use crate::dynamic_sweep::shelves;
use crate::eq::DESIGN_RATE;
use crate::flanger::fade_len;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value, RampedEq};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const DIVIDE: usize = 0;
    pub const GATE_TIME: usize = 1;
    pub const DIVIDE_MIN: usize = 2;
    pub const FADE_TYPE: usize = 3;
    pub const FADE_MIN: usize = 4;
    pub const FADE_PHASE: usize = 5;
    pub const PAN_TYPE: usize = 6;
    pub const PAN_DEPTH: usize = 7;
    pub const DRIVE: usize = 8;
    pub const LOW_FREQ: usize = 9;
    pub const LOW_GAIN: usize = 10;
    pub const HIGH_FREQ: usize = 11;
    pub const HIGH_GAIN: usize = 12;
    pub const MIX: usize = 13;
    pub const COUNT: usize = 14;
}
use params::*;

/// Every step, fade and pan pattern comes round in this many beats.
const ROUND: f64 = 12.0;
/// How long the gate, the fade's jumps and the pan take from end to end, at 44.1 kHz.
const FADE: f64 = 172.0;
/// The measured effect's level.
const LEVEL: f64 = 1.1107;
/// Where each 16th of a bar lies: bit n is the nth, 1 to the right (for a positive depth).
const PANS: [u16; 10] = [0xF0F0, 0xCCCC, 0xAAAA, 0xD2D2, 0xAD4A, 0xD6D6, 0xDADA, 0xA4A4, 0x2B54, 0x2D4A];

/// The measured fade runs this far behind the gate, at 44.1 kHz.
const FADE_LAG: f64 = 152.0;

/// The fade's level `beats` in: down over one, two or four beats, or two beats up and down, or down and up. It runs `lag`
/// beats late, but jumps in time.
fn fade(kind: i64, beats: f64, lag: f64) -> f64 {
    let at = |beats: f64, period: f64| beats / period - math::floor(beats / period);
    match kind {
        0..=2 => {
            let period = [1.0, 2.0, 4.0][kind as usize];
            (1.0 + lag / period - at(beats, period)).min(1.0)
        }
        _ => {
            let rising = 1.0 - (2.0 * at(beats - lag, 4.0) - 1.0).abs();
            if kind == 3 {
                rising
            } else {
                1.0 - rising
            }
        }
    }
}

pub struct Slice<const MEASURED: bool> {
    rate: f64,
    eq: RampedEq,
    last: [f32; COUNT],
    /// Beats since the reset, within [`ROUND`].
    beats: f64,
    /// How far the gate is open, the fade's level and whether the pan points right.
    gate: f64,
    level: f64,
    right: bool,
    pan: [Ramp; 2],
    floor: Ramp,
    fade_floor: Ramp,
    ceiling: Ramp,
    dry: Ramp,
    wet: Ramp,
}
pub type YamahaSlice = Slice<true>;
pub type OscairnSlice = Slice<false>;

impl<const MEASURED: bool> Slice<MEASURED> {
    fn fade_samples(&self) -> f64 {
        (FADE * self.rate / DESIGN_RATE).max(1.0)
    }

    fn aim_pan(&mut self, depth: f32, right: bool, now: bool) {
        self.right = right;
        let depth = value(depth, -63.0, 63.0, 0.0) / 63.0;
        let angle = PI / 4.0 * (1.0 + if right { depth } else { -depth });
        let n = self.fade_samples() as i32;
        self.pan[0].to(core::f64::consts::SQRT_2 * math::cos(angle), n, now);
        self.pan[1].to(core::f64::consts::SQRT_2 * math::sin(angle), n, now);
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        self.eq.update(p, now);
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        let turned = p[PAN_DEPTH].to_bits() != self.last[PAN_DEPTH].to_bits();
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        if now || turned {
            self.aim_pan(p[PAN_DEPTH], self.right, now);
        }
        self.floor.to(math::sin(PI / 2.0 * (value(p[DIVIDE_MIN], 0.0, 127.0, 0.0) / 126.0).min(1.0)), n, now);
        self.fade_floor.to(value(p[FADE_MIN], 0.0, 127.0, 0.0) / 127.0, n, now);
        let drive = 0.5449 + 0.06302 * value(p[DRIVE], 0.0, 127.0, 0.0);
        self.ceiling.to(1.0 / (drive * drive), n, now);
        let Balance { dry, wet } = tempo_balance(value(p[MIX], -63.0, 63.0, 63.0));
        self.dry.to(dry, n, now);
        self.wet.to(if MEASURED { LEVEL * wet } else { wet }, n, now);
    }
}

impl<const MEASURED: bool> Kernel for Slice<MEASURED> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Slice {
            rate,
            eq: RampedEq::new(rate, shelves(LOW_FREQ, COUNT)),
            last: [f32::NAN; COUNT],
            beats: 0.0,
            gate: 0.0,
            level: 0.0,
            right: false,
            pan: [Ramp::default(); 2],
            floor: Ramp::default(),
            fade_floor: Ramp::default(),
            ceiling: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let p = params;
        let beat = tempo.clamp(20.0, 999.0) / 60.0 / self.rate;
        let step = NOTE_BEATS[stepped(p[DIVIDE], 5, 11, 8) as usize];
        let open = value(p[GATE_TIME], 0.0, 100.0, 50.0) / 100.0;
        let kind = stepped(p[FADE_TYPE], 0, 4, 0);
        let phase = 0.5 * stepped(p[FADE_PHASE], 0, 15, 0) as f64;
        let pans = PANS[stepped(p[PAN_TYPE], 0, 9, 0) as usize];
        let slew = 1.0 / self.fade_samples();
        let lag = if MEASURED { FADE_LAG * beat * self.rate / DESIGN_RATE } else { 0.0 };
        // At 50 % exactly the reference's gate moves twice as fast, and closes as late.
        let (gate_slew, open) = if MEASURED && open == 0.5 { (2.0 * slew, 0.5 + 0.5 * beat / slew / step) } else { (slew, open) };
        for i in 0..BLOCK {
            let at = self.beats / step;
            let target = if at - math::floor(at) < open { 1.0 } else { 0.0 };
            self.gate += (target - self.gate).clamp(-gate_slew, gate_slew);
            self.level += (fade(kind, self.beats - phase + ROUND, lag) - self.level).clamp(-slew, slew);
            // The pan is there when its 16th starts.
            let sixteenth = ((self.beats + beat / slew) * 4.0) as u32 % 16;
            if (pans >> sixteenth & 1 != 0) != self.right {
                self.aim_pan(p[PAN_DEPTH], !self.right, false);
            }
            self.beats += beat;
            if self.beats >= ROUND {
                self.beats -= ROUND;
            }

            let (floor, fade_floor) = (self.floor.next(), self.fade_floor.next());
            let shape = |x: f64| if MEASURED { x } else { x * x * (3.0 - 2.0 * x) };
            let gain = (shape(self.gate) + floor).min(1.0) * (fade_floor + (1.0 - fade_floor) * self.level) * self.wet.next();
            let (dry, ceiling) = (self.dry.next(), self.ceiling.next());
            let mut out = [left[i], right[i]].map(input);
            for (x, pan) in out.iter_mut().zip(&mut self.pan) {
                let driven = if MEASURED {
                    x.clamp(-ceiling, ceiling)
                } else {
                    let u = *x / ceiling;
                    *x / math::sqrt(1.0 + u * u)
                };
                *x = dry * *x + gain * pan.next() * driven;
            }
            (left[i], right[i]) = self.eq.run(out[0] as f32, out[1] as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    const OPEN: [f32; COUNT] = [8.0, 100.0, 127.0, 0.0, 127.0, 0.0, 0.0, 0.0, 0.0, 250.0, 0.0, 4000.0, 0.0, 63.0];

    #[test]
    fn stable_at_every_corner() {
        let corners = [
            (5.0, 11.0),
            (0.0, 100.0),
            (0.0, 127.0),
            (0.0, 4.0),
            (0.0, 127.0),
            (0.0, 15.0),
            (0.0, 9.0),
            (-63.0, 63.0),
            (0.0, 127.0),
            (32.0, 2000.0),
            (-12.0, 12.0),
            (500.0, 16000.0),
            (-12.0, 12.0),
            (-63.0, 63.0),
        ];
        survives::<YamahaSlice>(&corners);
        survives::<OscairnSlice>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let changes = [(1, 30.0), (2, 0.0), (3, 2.0), (4, 0.0), (6, 3.0), (7, 63.0), (10, 12.0), (13, 0.0), (8, 10.0)];
        smooth::<OscairnSlice>(&OPEN, &changes);
        // The measured drive clips.
        smooth::<YamahaSlice>(&OPEN, &changes[..8]);
    }

    /// The level of a steady input at these beats (120 BPM).
    fn levels(p: [f32; COUNT], beats: &[f64]) -> Vec<[f32; 2]> {
        let out = run::<YamahaSlice>(44100.0, 6 * 44100, |_| full(&p), |_| 0.01);
        beats.iter().map(|b| out[(b * 22050.0) as usize].map(|y| y / 0.011107)).collect()
    }

    #[test]
    fn steps_fades_and_pans_are_the_measured_ones() {
        let near = |a: &[[f32; 2]], b: &[[f32; 2]]| assert!(a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 0.01), "{a:?} {b:?}");
        // Gate Time 50 % of 8ths, over a fade down each beat.
        let mut p = OPEN;
        (p[GATE_TIME], p[DIVIDE_MIN], p[FADE_MIN]) = (50.0, 0.0, 0.0);
        near(&levels(p, &[2.125, 2.375, 2.625, 2.875]), &[[0.875; 2], [0.0; 2], [0.375; 2], [0.0; 2]]);
        // The closed gate's level is a quarter sine; the fade's is linear.
        p[DIVIDE_MIN] = 32.0;
        near(&levels(p, &[2.375]), &[[0.625 * 0.3885; 2]]);
        p[FADE_MIN] = 64.0;
        near(&levels(p, &[2.625]), &[[0.504 + 0.496 * 0.375; 2]]);
        // A step of Phase is half a beat.
        let mut p = OPEN;
        (p[FADE_MIN], p[FADE_TYPE], p[FADE_PHASE]) = (0.0, 2.0, 1.0);
        near(&levels(p, &[2.125]), &[[0.59375; 2]]);
        // Type E in 16ths, from the third beat: right, left, right, right.
        let mut p = OPEN;
        (p[PAN_TYPE], p[PAN_DEPTH]) = (4.0, 63.0);
        let side = core::f32::consts::SQRT_2;
        let (l, r) = ([side, 0.0], [0.0, side]);
        near(&levels(p, &[2.1, 2.35, 2.6, 2.85, 3.1]), &[r, l, r, r, l]);
    }
}
