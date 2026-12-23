// SPDX-License-Identifier: AGPL-3.0-or-later
//! Ensemble and Tremolo: three taps of one bucket-brigade line, swept by a slow and a fast LFO at three phases and
//! spread across the stereo field, then a tremolo. [`YamahaGs1Ensemble`] follows laws fitted to renders of the
//! reference at 44.1 kHz (`data/measurements/tempo-dynamic-control/README.md`); [`OscairnEnsemble`] is the neutral voice.
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len, Glider};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::sections::{bilinear, first_order, moved, pair, scaled, second_order, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const DEPTH: usize = 0;
    pub const SPEED: usize = 1;
    pub const PAN: usize = 2;
    pub const DRIVE: usize = 3;
    pub const MIX: usize = 4;
    pub const TREMOLO: usize = 5;
    pub const PHASE: usize = 6;
    pub const TREMOLO_DEPTH: usize = 7;
    pub const TREMOLO_SPEED: usize = 8;
    pub const COUNT: usize = 9;
}
use params::*;

/// The fast LFO runs ten times the slow one's speed, this much of a cycle ahead.
const LEAD: f64 = 0.0843;
/// The longest tap in 44.1 kHz samples.
const LONGEST: f64 = 260.0;

pub trait Voice {
    /// How far the other taps' LFOs are from the first's, in cycles.
    const APART: f64;
    /// A tap's delay in 44.1 kHz samples from the depth (0 to 1.5) and the two LFOs.
    fn delay(depth: f64, slow: f64, fast: f64) -> f64;
    /// The level of the three taps together.
    fn level(depth: f64) -> f64;
    /// The fully driven line's output; Drive mixes it in.
    fn driven(x: f64) -> f64;
    /// In front of the line, and the four behind it.
    fn filters(rate: f64) -> (Section, [Section; 4]);
    /// The tremolo's gain at a phase in cycles.
    fn tremolo(depth: f64, phase: f64) -> f64;
}

pub struct Oscairn;
pub struct Yamaha;

impl Voice for Oscairn {
    const APART: f64 = 1.0 / 3.0;
    fn delay(depth: f64, slow: f64, fast: f64) -> f64 {
        90.0 + depth * (40.0 * slow + 11.0 * fast)
    }
    fn level(_depth: f64) -> f64 {
        1.0
    }
    fn driven(x: f64) -> f64 {
        math::tanh(3.0 * x) / 3.0
    }
    fn filters(rate: f64) -> (Section, [Section; 4]) {
        (UNITY, [second_order(9000.0, core::f64::consts::FRAC_1_SQRT_2, false, rate), UNITY, UNITY, UNITY])
    }
    fn tremolo(depth: f64, phase: f64) -> f64 {
        1.0 - depth * (0.5 - 0.5 * math::cos(2.0 * PI * phase))
    }
}

/// The driven line at levels an eighth apart from -1 to 1: it squeezes the upper half and stretches the lower.
const DRIVEN: [f64; 17] =
    [-1.0355, -1.0338, -0.9707, -0.8820, -0.7504, -0.5521, -0.3197, -0.1361, 0.0, 0.1022, 0.1819, 0.2440, 0.2965, 0.3421, 0.3825, 0.4197, 0.4523];

impl Voice for Yamaha {
    const APART: f64 = 5.0 / 16.0;
    /// The depth and the LFOs move the line's clock; the delay is its inverse.
    fn delay(depth: f64, slow: f64, fast: f64) -> f64 {
        1.0 / (0.012581 + depth * (0.0029265 - 0.0061515 * slow - 0.0017319 * fast)) - 0.054
    }
    fn level(depth: f64) -> f64 {
        // The printed depth counts half above 100.
        math::powf(2.0, (if depth > 1.0 { 2.0 * depth - 1.0 } else { depth }) / 3.0)
    }
    fn driven(x: f64) -> f64 {
        let at = (x.clamp(-1.0, 1.0) + 1.0) * 8.0;
        let k = (at as usize).min(15);
        let (b, c) = (DRIVEN[k], DRIVEN[k + 1]);
        let a = if k == 0 { 2.0 * b - c } else { DRIVEN[k - 1] };
        let d = if k == 15 { 2.0 * c - b } else { DRIVEN[k + 2] };
        let f = at - k as f64;
        b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
    }
    fn filters(rate: f64) -> (Section, [Section; 4]) {
        let low = |hz, q| moved(bilinear([1.0, 0.0, 0.0], pair(hz, q)), rate);
        let high = |hz| moved(first_order(0.0, hz), rate);
        (high(25.62), [scaled(high(70.79), 1.2713), low(5775.8, 0.819), low(8238.5, 1.681), low(39879.7, 0.375)])
    }
    /// A parabola: full in the middle of the cycle, least where it wraps.
    fn tremolo(depth: f64, phase: f64) -> f64 {
        let saw = depth * (2.0 * phase - 1.0);
        1.0 - saw * saw
    }
}

pub struct Ensemble<V: Voice> {
    rate: f64,
    write: usize,
    last: [f32; COUNT],
    slow: f64,
    fast: f64,
    phase: f64,
    depth: Ramp,
    pan: Ramp,
    drive: Ramp,
    dry: Ramp,
    wet: Ramp,
    tremolo: Ramp,
    apart: Ramp,
    taps: [Glider; 3],
    gain: [Glider; 2],
    level: f64,
    front: Cascade<1>,
    back: Cascade<4>,
    peak: f64,
    voice: core::marker::PhantomData<V>,
}
pub type OscairnEnsemble = Ensemble<Oscairn>;
pub type YamahaGs1Ensemble = Ensemble<Yamaha>;

fn wrap(x: f64) -> f64 {
    x - math::floor(x)
}

impl<V: Voice> Ensemble<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        let depth = value(p[DEPTH], 0.0, 200.0, 100.0) / 100.0;
        self.depth.to(if depth > 1.0 { 0.5 + 0.5 * depth } else { depth }, n, now);
        self.pan.to(value(p[PAN], 0.0, 100.0, 100.0) / 100.0, n, now);
        self.drive.to(value(p[DRIVE], 0.0, 100.0, 15.0) / 100.0, n, now);
        let mix = value(p[MIX], 0.0, 100.0, 100.0) / 100.0;
        self.dry.to(1.0 - mix, n, now);
        self.wet.to(mix, n, now);
        let on = stepped(p[TREMOLO], 0, 1, 0) as f64;
        self.tremolo.to(on * value(p[TREMOLO_DEPTH], 0.0, 100.0, 0.0) / 100.0, n, now);
        self.apart.to(0.5 * stepped(p[PHASE], 0, 1, 0) as f64, n, now);
        if now {
            let (front, back) = V::filters(self.rate);
            self.front.set([front], false, true);
            self.back.set(back, false, true);
        }
    }
    fn aim(&mut self, now: bool) {
        for r in [&mut self.depth, &mut self.tremolo, &mut self.apart] {
            r.advance(BLOCK as i32);
        }
        for (k, tap) in self.taps.iter_mut().enumerate() {
            // Left, middle, right.
            let turn = [0.0, V::APART, -V::APART][k];
            let sine = |phase: f64| math::sin(2.0 * PI * (phase + turn));
            tap.aim(V::delay(self.depth.v, sine(self.slow), sine(self.fast)).min(LONGEST) * self.rate / DESIGN_RATE, now);
        }
        self.level = V::level(self.depth.v) / 3.0;
        for (ch, gain) in self.gain.iter_mut().enumerate() {
            gain.aim(V::tremolo(self.tremolo.v, wrap(self.phase + ch as f64 * self.apart.v)), now);
        }
    }
}

impl<V: Voice> Kernel for Ensemble<V> {
    const PARAMS: usize = COUNT;
    fn memory(rate: f64) -> usize {
        line_len(LONGEST, rate)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        Ensemble {
            rate,
            write: 0,
            last: [f32::NAN; COUNT],
            slow: 0.0,
            fast: LEAD,
            phase: 0.0,
            depth: Ramp::default(),
            pan: Ramp::default(),
            drive: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            tremolo: Ramp::default(),
            apart: Ramp::default(),
            taps: Default::default(),
            gain: Default::default(),
            level: 0.0,
            front: Cascade::new(rate),
            back: Cascade::new(rate),
            peak: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
        self.aim(true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let turn = BLOCK as f64 / self.rate;
        let speed = value(self.last[SPEED], 0.1, 20.0, 6.4) * turn;
        self.fast = wrap(self.fast + speed);
        self.slow = wrap(self.slow + 0.1 * speed);
        self.phase = wrap(self.phase + value(self.last[TREMOLO_SPEED], 0.1, 20.0, 1.6) * turn);
        self.aim(false);
        self.peak = 0.0;
        for i in 0..BLOCK {
            let x = [left[i], right[i]].map(input);
            let (drive, pan) = (self.drive.next(), self.pan.next());
            let sent = self.front.run(0, 0.5 * (x[0] + x[1]));
            memory[self.write] = (sent + drive * (V::driven(sent) - sent)) as f32;
            let [l, c, r] = [0, 1, 2].map(|k| read_linear(memory, self.write, self.taps[k].next()));
            self.write = if self.write + 1 == memory.len() { 0 } else { self.write + 1 };
            let middle = (1.0 - 0.24 * pan) * c;
            let (near, far) = (1.0 + 0.664 * pan, 1.0 - pan);
            let (dry, wet) = (self.dry.next(), self.wet.next() * self.level);
            let y = [near * l + middle + far * r, far * l + middle + near * r];
            for (ch, side) in [&mut left[i], &mut right[i]].into_iter().enumerate() {
                let tone = self.back.run(ch, y[ch]);
                self.peak = self.peak.max(x[ch].abs()).max(tone.abs());
                *side = (self.gain[ch].next() * (dry * x[ch] + wet * tone)) as f32;
            }
        }
    }
    fn at_rest(&self) -> bool {
        self.peak < 1e-7
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    #[test]
    fn stable_at_every_corner() {
        let corners = [(0.0, 200.0), (0.1, 20.0), (0.0, 100.0), (0.0, 100.0), (0.0, 100.0), (0.0, 1.0), (0.0, 1.0), (0.0, 100.0), (0.1, 20.0)];
        survives::<OscairnEnsemble>(&corners);
        survives::<YamahaGs1Ensemble>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let from = [60.0, 2.0, 50.0, 10.0, 60.0, 1.0, 0.0, 50.0, 2.0];
        let changes = [(0, 120.0), (2, 100.0), (3, 60.0), (4, 100.0), (5, 0.0), (6, 1.0), (7, 90.0)];
        smooth::<OscairnEnsemble>(&from, &changes);
        smooth::<YamahaGs1Ensemble>(&from, &changes);
    }

    /// The taps' range over a slow sweep at the measured depths, in 44.1 kHz samples: the clock's middle and swing.
    #[test]
    fn the_sweep_is_the_measured_one() {
        for (depth, middle, swing) in [(0.25, 75.1, 0.1155), (0.5, 71.27, 0.2188), (0.75, 67.71, 0.3121), (1.0, 64.5, 0.3966), (1.5, 58.96, 0.5436)] {
            let (rest, short) = (Yamaha::delay(depth, 0.0, 0.0), Yamaha::delay(depth, -1.0, 0.0));
            assert!((rest - middle).abs() < 0.3 && (short / rest * (1.0 + swing) - 1.0).abs() < 0.005, "{depth}: {rest} {short}");
        }
    }

    /// Inverted, the right side is turned down half a cycle after the left; the depth works by its square.
    #[test]
    fn the_tremolo_is_the_measured_parabola() {
        assert_eq!((Yamaha::tremolo(1.0, 0.0), Yamaha::tremolo(0.5, 0.0), Yamaha::tremolo(1.0, 0.5)), (0.0, 0.75, 1.0));
        let out = run::<YamahaGs1Ensemble>(44100.0, 44100, |_| full(&[0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 100.0, 1.0]), |_| 0.5);
        for n in (0..44100).step_by(2205) {
            let late = out[(n + 22050) % 44100][1];
            assert!((out[n][0] - late).abs() < 2e-3, "{n}: {} {late}", out[n][0]);
        }
    }
}
