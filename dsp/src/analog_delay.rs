// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Delay plugin's Analog Delay type (Delay parameter set 7): the neutral [`OscairnAnalogDelay`] and the measured
//! [`YamahaAnalogDelayRetro`] and [`YamahaAnalogDelayModern`].
//!
//! One stereo line per channel. What goes in is the input and the fed-back repeat, softly saturated and band-limited
//! by the voicing's filters, so every repeat is duller and thinner than the one before; the line's reader glides to a
//! new time, which bends the pitch as a clocked line's does. The models differ in filters, saturation and time range.
use crate::cross;
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::math;
use crate::oscairn_delay::Tap;
use crate::sections::{bilinear, high_pass1, moved, scaled, second_order, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};
use core::marker::PhantomData;

/// Parameter indices within Delay parameter set 7.
pub mod params {
    pub const TIME: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const INPUT: usize = 2;
    pub const VOICING: usize = 3;
    pub const MIX: usize = 4;
    pub const COUNT: usize = 5;
}

pub const VOICINGS: usize = 5;
/// Gains ramp over this long.
const RAMP_SECONDS: f64 = 0.005;
/// The reader's time constant towards a new delay time.
const GLIDE_SECONDS: f64 = 0.05;

pub trait Model {
    /// The delay time's range, ms.
    const TIME_MS: (f64, f64);
    /// The loop's gain at Feedback 127; below it the gain goes with the square.
    const LOOP_GAIN: f64;
    fn saturate(x: f64) -> f64;
    /// The filters before the line.
    #[doc(hidden)]
    fn voicing(v: usize, rate: f64) -> [[f64; 5]; 5];
    /// The filters of the dry signal.
    #[doc(hidden)]
    fn dry(v: usize, rate: f64) -> [[f64; 5]; 2];
}

pub struct Oscairn;
/// The neutral voicings: a Butterworth high-pass (second order) and low-pass (fourth order), each at these Hz.
const NEUTRAL: [(f64, f64); VOICINGS] = [(60.0, 2800.0), (200.0, 3500.0), (300.0, 1800.0), (120.0, 2000.0), (50.0, 1200.0)];
impl Model for Oscairn {
    const TIME_MS: (f64, f64) = (25.0, 1000.0);
    const LOOP_GAIN: f64 = 0.98;
    /// A cubic soft clip: unity gain for small signals, 2/3 at most.
    fn saturate(x: f64) -> f64 {
        let x = x.clamp(-1.0, 1.0);
        x - x * x * x / 3.0
    }
    fn voicing(v: usize, rate: f64) -> [Section; 5] {
        let (high, low) = NEUTRAL[v];
        [second_order(high, 1.0 / math::SQRT_2, true, rate), second_order(low, 0.5412, false, rate), second_order(low, 1.3066, false, rate), UNITY, UNITY]
    }
    fn dry(_v: usize, _rate: f64) -> [Section; 2] {
        [UNITY; 2]
    }
}

/// A measured voicing: gain, a first-order high-pass (Hz), a second-order one (Hz, Q; Q 0 is first-order), and three
/// low-passes (Hz, Q). Fitted to the first repeat of noise, 0.05 to 0.7 dB RMS below 3 kHz.
type Fitted = (f64, f64, (f64, f64), [(f64, f64); 3]);

fn fitted(f: &Fitted, rate: f64) -> [Section; 5] {
    let (gain, hz, (hz2, q2), low) = f;
    let second = if *q2 == 0.0 { high_pass1(*hz2, rate) } else { second_order(*hz2, *q2, true, rate) };
    let low = low.map(|(hz, q)| second_order(hz, q, false, rate));
    [scaled(high_pass1(*hz, rate), *gain), second, low[0], low[1], low[2]]
}

/// The dry signal is coloured by the voicing too: a first-order high-pass (Hz), gain, and the zero and the pole (Hz)
/// of its high-frequency loss, as fitted at 44.1 kHz within 0.45 dB from 20 Hz to 20 kHz.
type FittedDry = (f64, f64, f64, f64);

fn fitted_dry((low_cut, gain, zero, pole): FittedDry, rate: f64) -> [Section; 2] {
    let k = |hz: f64| math::tan(math::PI * hz / DESIGN_RATE);
    let (kz, kp) = (k(zero), k(pole));
    let shelf = bilinear([kz * kp, kp, 0.0], [kz * kp, kz, 0.0]);
    [scaled(high_pass1(low_cut, rate), gain), moved(shelf, rate)]
}

/// The measured line saturates gently above this level and is asymmetric by this much (a second harmonic 46 dB down
/// at every level).
const KNEE: f64 = 0.06;
const BEND: f64 = 1.5;
const ASYMMETRY: f64 = 0.012;
fn line_saturation(x: f64) -> f64 {
    let a = x.abs();
    // Past the parabola's top the output stays there.
    let over = (a - KNEE).clamp(0.0, 0.5 / BEND);
    let y = a.min(KNEE) + over - BEND * over * over;
    if x < 0.0 {
        -y * (1.0 - ASYMMETRY)
    } else {
        y * (1.0 + ASYMMETRY)
    }
}

pub struct Retro;
const RETRO: [Fitted; VOICINGS] = [
    (1.408, 176.4, (18.5, 0.550), [(1014.4, 0.487), (1219.1, 0.698), (2347.6, 0.846)]),
    (2.414, 662.4, (28.7, 0.551), [(1720.6, 0.698), (1924.0, 0.306), (3165.2, 0.781)]),
    (1.393, 200.4, (31.2, 0.474), [(715.0, 0.581), (1323.4, 0.821), (2494.8, 0.937)]),
    (1.775, 96.2, (141.4, 0.311), [(1009.1, 0.597), (1937.6, 0.899), (3762.0, 0.941)]),
    (1.281, 148.4, (22.7, 0.0), [(938.8, 0.552), (1571.9, 0.706), (2579.5, 0.748)]),
];
const RETRO_DRY: [FittedDry; VOICINGS] = [
    (19.1, 1.018, 10947.0, 7487.0),
    (22.5, 0.976, 10723.0, 7391.0),
    (32.1, 0.984, 9515.0, 5475.0),
    (75.4, 1.013, 10980.0, 6109.0),
    (18.1, 1.029, 12814.0, 9677.0),
];
impl Model for Retro {
    const TIME_MS: (f64, f64) = (25.0, 800.0);
    const LOOP_GAIN: f64 = 1.0;
    fn saturate(x: f64) -> f64 {
        line_saturation(x)
    }
    fn voicing(v: usize, rate: f64) -> [Section; 5] {
        fitted(&RETRO[v], rate)
    }
    fn dry(v: usize, rate: f64) -> [Section; 2] {
        fitted_dry(RETRO_DRY[v], rate)
    }
}

pub struct Modern;
const MODERN: [Fitted; VOICINGS] = [
    (1.088, 154.9, (18.7, 0.539), [(1173.5, 0.591), (2336.3, 0.813), (4359.6, 0.827)]),
    (1.766, 419.2, (14.1, 0.465), [(1421.9, 0.566), (2645.4, 0.666), (3676.0, 0.620)]),
    (1.624, 258.3, (20.1, 0.499), [(1279.3, 0.555), (2304.9, 0.731), (4149.1, 0.641)]),
    (1.469, 68.6, (99.1, 0.212), [(1212.2, 0.607), (2307.9, 0.768), (4275.4, 0.736)]),
    (1.372, 224.0, (22.2, 0.0), [(1273.6, 0.577), (2022.4, 0.747), (3808.6, 0.881)]),
];
const MODERN_DRY: [FittedDry; VOICINGS] = [
    (17.5, 1.019, 14097.0, 12005.0),
    (10.5, 0.956, 11261.0, 8224.0),
    (19.3, 0.989, 9172.0, 5558.0),
    (52.2, 1.039, 10828.0, 6817.0),
    (16.3, 1.046, 10142.0, 5827.0),
];
impl Model for Modern {
    const TIME_MS: (f64, f64) = (50.0, 1000.0);
    const LOOP_GAIN: f64 = 1.0;
    fn saturate(x: f64) -> f64 {
        line_saturation(x)
    }
    fn voicing(v: usize, rate: f64) -> [Section; 5] {
        fitted(&MODERN[v], rate)
    }
    fn dry(v: usize, rate: f64) -> [Section; 2] {
        fitted_dry(MODERN_DRY[v], rate)
    }
}

pub struct AnalogDelay<M: Model> {
    rate: f64,
    /// Frames per channel; the channels' lines follow each other in the memory.
    len: usize,
    w: usize,
    tap: Tap,
    filter: Cascade<5>,
    dry_filter: Cascade<2>,
    input: Ramp,
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
    quiet: f64,
    last: [f32; params::COUNT],
    model: PhantomData<M>,
}

pub type OscairnAnalogDelay = AnalogDelay<Oscairn>;
pub type YamahaAnalogDelayRetro = AnalogDelay<Retro>;
pub type YamahaAnalogDelayModern = AnalogDelay<Modern>;

impl<M: Model> AnalogDelay<M> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let p = &p[..params::COUNT];
        if self.last[..] == *p {
            return;
        }
        self.last.copy_from_slice(p);
        let n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let ms = (p[params::TIME] as f64).clamp(M::TIME_MS.0, M::TIME_MS.1);
        self.quiet = ms / 1000.0 + 0.1;
        self.tap.set(ms / 1000.0 * self.rate, now);
        let square = |v: f32| {
            let x = (v as f64 / 127.0).clamp(0.0, 1.0);
            x * x
        };
        self.feedback.to(square(p[params::FEEDBACK]) * M::LOOP_GAIN, n, now);
        self.input.to(square(p[params::INPUT]), n, now);
        let voicing = math::lround(p[params::VOICING] as f64).clamp(0, VOICINGS as i64 - 1) as usize;
        self.filter.set(M::voicing(voicing, self.rate), false, now);
        self.dry_filter.set(M::dry(voicing, self.rate), false, now);
        let balance = cross::tempo_balance(p[params::MIX] as f64);
        self.dry.to(balance.dry, n, now);
        self.wet.to(balance.wet, n, now);
    }
}

impl<M: Model> Kernel for AnalogDelay<M> {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * (math::ceil(M::TIME_MS.1 / 1000.0 * rate) as usize + 4)
    }

    fn new(rate: f64) -> Self {
        AnalogDelay {
            rate,
            len: Self::memory(rate) / 2,
            w: 0,
            tap: Tap { glide: 1.0 - math::exp(-1.0 / (GLIDE_SECONDS * rate)), ..Tap::default() },
            filter: Cascade::new(rate),
            dry_filter: Cascade::new(rate),
            input: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            quiet: 0.1,
            last: [f32::NAN; params::COUNT],
            model: PhantomData,
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            self.tap.advance();
            self.filter.step();
            self.dry_filter.step();
            // Read before this frame's write: a delay of d samples is the frame d back from `w`.
            let whole = self.tap.current as usize;
            let part = self.tap.current - whole as f64;
            let at = |d: usize| if self.w >= d { self.w - d } else { self.w + self.len - d };
            let (a, b) = (at(whole), at(whole + 1));
            let (input, feedback, dry, wet) = (self.input.next(), self.feedback.next(), self.dry.next(), self.wet.next());
            for (ch, (x, line)) in [(&mut left[i], &mut *line_l), (&mut right[i], &mut *line_r)].into_iter().enumerate() {
                let echo = line[a] as f64 * (1.0 - part) + line[b] as f64 * part;
                let v = self.filter.run(ch, M::saturate(*x as f64 * input + echo * feedback));
                // Below this the line is empty: an endless tail of denormals costs time and is not heard.
                line[self.w] = if v.abs() < 1e-12 { 0.0 } else { v as f32 };
                *x = (self.dry_filter.run(ch, *x as f64) * dry + echo * wet) as f32;
            }
            self.w = if self.w + 1 == self.len { 0 } else { self.w + 1 };
        }
    }

    fn quiet_seconds(&self) -> f64 {
        self.quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::vec::Vec;

    const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

    fn parameters(ms: f32, feedback: f32, voicing: f32, mix: f32) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[..params::COUNT].copy_from_slice(&[ms, feedback, 127.0, voicing, mix]);
        p
    }

    /// The left output of `x` on the left (nothing on the right), the parameters taken anew every block.
    fn run<M: Model>(rate: f64, seconds: f64, x: impl Fn(f64) -> f64, p: impl Fn(f64) -> [f32; MAX_PARAMS]) -> Vec<f32> {
        let mut k = AnalogDelay::<M>::new(rate);
        let mut memory = alloc::vec![0.0; AnalogDelay::<M>::memory(rate)];
        k.initialize(&p(0.0), &mut memory);
        let mut out = Vec::new();
        for b in 0..(seconds * rate) as usize / BLOCK {
            let mut l: [f32; BLOCK] = core::array::from_fn(|i| x((b * BLOCK + i) as f64 / rate) as f32);
            let mut r = [0.0; BLOCK];
            k.process(&p((b * BLOCK) as f64 / rate), 120.0, &mut memory, &mut l, &mut r);
            assert_eq!(r, [0.0; BLOCK], "the channels are apart");
            assert!(l.iter().all(|x| x.is_finite()));
            out.extend(l);
        }
        out
    }

    /// A 20 ms burst of 700 Hz.
    fn burst(t: f64) -> f64 {
        if t < 0.02 {
            0.05 * math::sin(2.0 * math::PI * 700.0 * t)
        } else {
            0.0
        }
    }

    fn rms(x: &[f32]) -> f64 {
        math::sqrt(x.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / x.len() as f64)
    }

    fn repeats<M: Model>() {
        for rate in RATES {
            let out = run::<M>(rate, 0.95, burst, |_| parameters(200.0, 90.0, 0.0, 63.0));
            let at = |from: f64, to: f64| rms(&out[(from * rate) as usize..(to * rate) as usize]);
            assert!(at(0.0, 0.199) < 1e-9);
            let (first, second, third) = (at(0.2, 0.24), at(0.4, 0.44), at(0.6, 0.64));
            assert!(first > 0.02 && first < 0.05, "{rate}: {first}");
            // (90/127)^2 is -6 dB, and the voicing takes or gives a little.
            for ratio in [second / first, third / second] {
                assert!((0.38..0.6).contains(&ratio), "{rate}: {ratio}");
            }
        }
    }

    #[test]
    fn repeats_come_at_the_time_and_fall_with_the_feedback() {
        repeats::<Oscairn>();
        repeats::<Retro>();
        repeats::<Modern>();
    }

    fn full_feedback<M: Model>() {
        for rate in RATES {
            for voicing in 0..VOICINGS {
                let loud = |t: f64| if t < 0.5 { math::sin(2.0 * math::PI * 700.0 * t) * 4.0 } else { 0.0 };
                let out = run::<M>(rate, 3.0, loud, |_| parameters(25.0, 127.0, voicing as f32, 63.0));
                assert!(out.iter().all(|x| x.abs() < 1.5));
            }
        }
    }

    #[test]
    fn full_feedback_stays_bounded() {
        full_feedback::<Oscairn>();
        full_feedback::<Retro>();
        full_feedback::<Modern>();
    }

    #[test]
    fn mix_ends_are_dry_and_wet() {
        let tone = |t: f64| 0.1 * math::sin(2.0 * math::PI * 1000.0 * t);
        let dry = run::<Oscairn>(48000.0, 0.5, tone, |_| parameters(100.0, 100.0, 0.0, -63.0));
        for (i, x) in dry.iter().enumerate() {
            assert!((*x as f64 - tone(i as f64 / 48000.0)).abs() < 1e-6);
        }
        let dry = run::<Retro>(48000.0, 0.5, tone, |_| parameters(100.0, 100.0, 0.0, -63.0));
        assert!((20.0 * math::log10(rms(&dry[12000..]) / 0.070711)).abs() < 0.5);
    }

    fn smooth<M: Model>(a: [f32; MAX_PARAMS], b: [f32; MAX_PARAMS]) {
        let out = run::<M>(48000.0, 2.0, |t| 0.1 * math::sin(2.0 * math::PI * 100.0 * t), |t| if (t * 5.0) as i32 % 2 == 0 { a } else { b });
        // The sine alone steps by 0.0013, dry and wet together with their build-up by some times that.
        let step = out[4800..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.01, "{step}");
    }

    #[test]
    fn parameters_move_without_clicks() {
        for (a, b) in [
            (parameters(100.0, 60.0, 0.0, -63.0), parameters(100.0, 60.0, 0.0, 63.0)),
            (parameters(100.0, 60.0, 0.0, 20.0), parameters(100.0, 60.0, 4.0, 20.0)),
            (parameters(100.0, 0.0, 1.0, 20.0), parameters(100.0, 100.0, 3.0, 20.0)),
            (parameters(100.0, 60.0, 0.0, 20.0), parameters(300.0, 60.0, 0.0, 20.0)),
        ] {
            smooth::<Oscairn>(a, b);
            smooth::<Retro>(a, b);
            smooth::<Modern>(a, b);
        }
    }
}
