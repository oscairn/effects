// SPDX-License-Identifier: AGPL-3.0-or-later
//! Talking Modulator: four formants in a row that make any sound say a vowel, and glide from one vowel to the next.
//! Drive brings the highs up before them. The two models are one kernel with a [`Voice`] each; the measured one's
//! formants are in `data/measurements/filters-wahs/README.md`.
use crate::flanger::fade_len;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{safe_rate, stepped, value};
use crate::sections::{bilinear, high_pass1, scaled, second_order, Bank, Moving, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// A, I, U, E and O.
    pub const VOWEL: usize = 0;
    /// The larger, the slower.
    pub const SPEED: usize = 1;
    pub const DRIVE: usize = 2;
    pub const OUTPUT: usize = 3;
    pub const COUNT: usize = 4;
}
use params::*;

/// A formant: the frequency and quality of its poles, then of its zeros. It is unity at 0 Hz.
type Formant = [f64; 4];
type Vowels = [[Formant; 4]; 5];

/// What the two models differ in.
pub trait Voice {
    const VOWELS: Vowels;
    /// Whether both sides say the sum of the two.
    const MONO: bool;
}
/// The reference's formants.
pub struct Yamaha;
/// Formants at a tenor's frequencies, each a bell of 9 to 21 dB over a flat floor.
pub struct Oscairn;

impl Voice for Yamaha {
    const MONO: bool = true;
    const VOWELS: Vowels = [
        [[830.777, 6.958, 811.018, 1.483], [1142.675, 6.937, 1103.853, 1.405], [2864.82, 3.819, 2543.752, 1.054], [3544.15, 3.755, 3040.548, 0.989]],
        [[300.216, 9.989, 297.249, 1.205], [2604.178, 5.807, 2377.003, 1.193], [3476.454, 4.731, 3045.755, 1.106], [4638.035, 1.745, 3660.102, 0.967]],
        [[379.526, 8.985, 374.254, 1.081], [1466.581, 3.927, 1378.323, 1.049], [2440.7, 2.379, 2196.214, 1.178], [3672.73, 1.811, 3043.902, 0.988]],
        [[436.635, 9.982, 430.271, 1.183], [1952.926, 4.884, 1815.977, 1.16], [2651.859, 4.329, 2385.254, 1.078], [3603.325, 1.816, 2998.417, 0.993]],
        [[493.831, 9.979, 485.645, 1.173], [745.646, 7.964, 726.171, 1.143], [2959.567, 3.811, 2598.663, 0.979], [3621.941, 2.297, 3081.755, 1.099]],
    ];
}
impl Voice for Oscairn {
    const MONO: bool = false;
    const VOWELS: Vowels = [
        [[650.0, 9.0, 650.0, 1.2], [1080.0, 9.0, 1080.0, 1.4], [2650.0, 8.0, 2650.0, 2.0], [3250.0, 6.0, 3250.0, 2.0]],
        [[290.0, 9.0, 290.0, 0.9], [1870.0, 9.0, 1870.0, 1.4], [2800.0, 8.0, 2800.0, 2.0], [3250.0, 6.0, 3250.0, 2.0]],
        [[350.0, 9.0, 350.0, 0.9], [600.0, 9.0, 600.0, 1.8], [2700.0, 6.0, 2700.0, 3.0], [3300.0, 5.0, 3300.0, 2.5]],
        [[400.0, 9.0, 400.0, 1.0], [1700.0, 9.0, 1700.0, 1.4], [2600.0, 8.0, 2600.0, 2.0], [3200.0, 6.0, 3200.0, 2.0]],
        [[400.0, 9.0, 400.0, 1.0], [800.0, 9.0, 800.0, 1.4], [2600.0, 7.0, 2600.0, 2.5], [2800.0, 6.0, 2800.0, 2.5]],
    ];
}

/// Two roots at `hz` with quality `q`, in the bilinear transform's variable at `rate`.
fn roots(hz: f64, q: f64, rate: f64) -> [f64; 3] {
    let w = 1.0 / math::tan(PI * hz.min(0.45 * rate) / rate);
    [1.0, w / q, w * w]
}

fn design(vowel: &[Formant; 4], rate: f64) -> [Section; 4] {
    vowel.map(|[hz, q, zero_hz, zero_q]| bilinear(roots(zero_hz, zero_q, rate), roots(hz, q, rate)))
}

/// The highs Drive adds: a third-order high-pass at 3.2 kHz, twice as loud.
fn highs(rate: f64) -> [Section; 2] {
    const HZ: f64 = 3200.0;
    [scaled(second_order(HZ, 0.7, true, rate), 2.0), high_pass1(HZ, rate)]
}

/// The time constant of the way from one vowel to the next: twice as long every four steps of Move Speed.
fn glide_seconds(speed: f64) -> f64 {
    0.18 * math::exp((speed - 43.0) / 4.0 * core::f64::consts::LN_2)
}

pub struct TalkingModulator<V: Voice> {
    rate: f64,
    highs: Bank<2>,
    formants: Moving<4>,
    /// The vowel being left and the one being reached, and how far along that is.
    from: [Section; 4],
    to: [Section; 4],
    along: f64,
    speed: f64,
    drive: Ramp,
    output: Ramp,
    last: [f32; COUNT],
    voice: core::marker::PhantomData<V>,
}
pub type YamahaTalkingModulator = TalkingModulator<Yamaha>;
pub type OscairnTalkingModulator = TalkingModulator<Oscairn>;

impl<V: Voice> TalkingModulator<V> {
    /// Where the glide is now.
    fn at(&self) -> [Section; 4] {
        core::array::from_fn(|i| core::array::from_fn(|c| self.from[i][c] + self.along * (self.to[i][c] - self.from[i][c])))
    }
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let vowel = design(&V::VOWELS[stepped(p[VOWEL], 0, 4, 0) as usize], self.rate);
        if now || vowel != self.to {
            self.from = self.at();
            self.to = vowel;
            self.along = if now { 1.0 } else { 0.0 };
        }
        self.speed = 1.0 - math::exp(-(BLOCK as f64) / (glide_seconds(value(p[SPEED], 1.0, 62.0, 42.0)) * self.rate));
        let n = fade_len(self.rate);
        self.drive.to(value(p[DRIVE], 0.0, 127.0, 0.0) / 127.0, n, now);
        self.output.to(value(p[OUTPUT], 0.0, 127.0, 64.0) / 127.0, n, now);
    }
}

impl<V: Voice> Kernel for TalkingModulator<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        TalkingModulator {
            rate,
            highs: Bank::new(highs(rate)),
            formants: Moving::new(),
            from: [UNITY; 4],
            to: [UNITY; 4],
            along: 1.0,
            speed: 0.0,
            drive: Ramp::default(),
            output: Ramp::default(),
            last: [f32::NAN; COUNT],
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
        self.formants.aim(self.to, BLOCK, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.along += self.speed * (1.0 - self.along);
        self.formants.aim(self.at(), BLOCK, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.formants.step();
            let (drive, output) = (self.drive.next(), self.output.next());
            let mut say = |ch: usize, x: f64| (output * self.formants.run(ch, x + drive * self.highs.run(ch, x))) as f32;
            (*l, *r) = if V::MONO {
                let y = say(0, 0.5 * (*l as f64 + *r as f64));
                (y, y)
            } else {
                (say(0, *l as f64), say(1, *r as f64))
            };
        }
    }
}
