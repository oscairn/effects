// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mini Filter: the ladder of a small analog synthesizer, four equal stages with a loop around them that sings by
//! itself near the top of the resonance. The stages are solved together, without a sample of delay in the loop. The
//! two models are one kernel with a [`Voice`] each; the measured one's laws are in
//! `data/measurements/filters-wahs/README.md`.
use crate::eq::DESIGN_RATE;
use crate::flanger::fade_len;
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, safe_rate, stepped, value};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const CUTOFF: usize = 0;
    pub const RESONANCE: usize = 1;
    pub const TYPE: usize = 2;
    pub const TEXTURE: usize = 3;
    pub const INPUT: usize = 4;
    pub const OUTPUT: usize = 5;
    pub const MIX: usize = 6;
    pub const COUNT: usize = 7;
}
use params::*;

/// How a texture is tuned and how it bends.
pub struct Texture {
    /// The cutoff at each of [`KNOB`], in Hz.
    cutoff: [f64; 7],
    /// How far each stage of the low-pass leaks: its corner in Hz with the cutoff at nothing.
    leak: f64,
    /// Of the low-pass and of the high-pass.
    gain: [f64; 2],
    /// How much quieter the resonance makes it.
    sag: f64,
    /// The loop's gain with the resonance down, and how far the resonance adds to it.
    loop_gain: [f64; 2],
    /// The high-pass's own low-pass in the loop comes down as the loop's gain goes up: by this much.
    loop_lag: f64,
    /// The low cuts at the end, in Hz: of the low-pass, and of the high-pass.
    cuts: [[f64; 2]; 2],
    /// Whether the curves bend late and then sharply.
    hard: bool,
    /// The gain into the loop's curve and its bias, then the output curve's.
    drive: [f64; 2],
    output: [f64; 2],
}
const KNOB: [f64; 7] = [0.0, 10.0, 25.0, 50.0, 75.0, 90.0, 100.0];

/// What the two models differ in.
pub trait Voice {
    const TEXTURES: [Texture; 3];
    /// How much loop gain the resonance adds, 0 to 1.
    fn resonance(r: f64) -> f64;
}
/// The reference's tuning and curves.
pub struct Yamaha;
/// Three even decades from 20 Hz; the textures are three amounts of one soft curve.
pub struct Oscairn;

impl Voice for Yamaha {
    const TEXTURES: [Texture; 3] = [
        Texture {
            cutoff: [23.1, 45.0, 126.5, 714.0, 4034.0, 11480.0, 22045.0],
            leak: 10.2,
            gain: [1.543, 1.477],
            sag: 0.03,
            loop_gain: [0.19, 0.9],
            loop_lag: 0.22,
            cuts: [[4.8, 21.1], [16.1, 16.1]],
            hard: false,
            drive: [1.343, 0.1355],
            output: [0.75, -0.03],
        },
        Texture {
            cutoff: [21.7, 42.3, 118.0, 671.0, 3798.0, 10819.0, 21660.0],
            leak: 9.9,
            gain: [1.549, 1.549],
            sag: 0.03,
            loop_gain: [0.19, 0.84],
            loop_lag: 0.22,
            cuts: [[5.0, 20.6], [12.6, 14.5]],
            hard: true,
            drive: [1.422, 0.108],
            output: [1.2, 0.051],
        },
        Texture {
            cutoff: [19.5, 39.0, 110.0, 626.7, 3585.0, 10243.0, 20637.0],
            leak: 3.4,
            gain: [1.575, 1.584],
            sag: 0.03,
            loop_gain: [0.248, 1.0],
            loop_lag: 0.3,
            cuts: [[4.1, 18.5], [2.8, 20.3]],
            hard: true,
            drive: [1.471, 0.034],
            output: [1.182, 0.092],
        },
    ];
    fn resonance(r: f64) -> f64 {
        const AT: [f64; 10] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 1.0];
        const GAIN: [f64; 10] = [0.0, 0.03, 0.108, 0.241, 0.553, 1.32, 2.64, 4.75, 6.2, 6.9];
        interp(&AT, &GAIN, r)
    }
}
impl Voice for Oscairn {
    const TEXTURES: [Texture; 3] = {
        const CUTOFF: [f64; 7] = [20.0, 39.905, 112.47, 632.46, 3556.6, 10023.7, 20000.0];
        const fn texture(drive: f64) -> Texture {
            Texture {
                cutoff: CUTOFF,
                leak: 0.0,
                gain: [1.0, 1.0],
                sag: 0.0,
                loop_gain: [0.0, 1.0],
                loop_lag: 0.0,
                cuts: [[5.0, 5.0]; 2],
                hard: false,
                drive: [drive, 0.0],
                output: [0.0, 0.0],
            }
        }
        [texture(2.0), texture(1.0), texture(0.3)]
    };
    fn resonance(r: f64) -> f64 {
        4.4 * r
    }
}

/// `x / (1 + |x|^n)^(1 / n)` and its slope: n is 4 when `hard`, else 2.
#[inline]
fn bend(x: f64, hard: bool) -> (f64, f64) {
    let square = x * x;
    if hard {
        let r = 1.0 / math::sqrt(math::sqrt(1.0 + square * square));
        let r4 = r * r * r * r;
        (x * r, r4 * r)
    } else {
        let r = 1.0 / math::sqrt(1.0 + square);
        (x * r, r * r * r)
    }
}
/// A bend at a drive and a bias, moved through 0 and with slope 1 there.
#[derive(Clone, Copy, Default)]
struct Curve {
    drive: f64,
    bias: f64,
    /// The bend at the bias.
    rest: f64,
    scale: f64,
    hard: bool,
}
impl Curve {
    fn new([drive, bias]: [f64; 2], hard: bool) -> Self {
        let (rest, slope) = bend(bias, hard);
        Curve { drive, bias, rest, scale: 1.0 / (drive * slope), hard }
    }
    #[inline]
    fn at(&self, x: f64) -> f64 {
        if self.drive == 0.0 {
            x
        } else {
            (bend(self.drive * x + self.bias, self.hard).0 - self.rest) * self.scale
        }
    }
    /// `at(v)` for the `v` with `v + a at(v) = c`: what the loop's curve gives once the loop has come round. Newton's
    /// method from the small signal's answer.
    #[inline]
    fn closed(&self, c: f64, a: f64) -> f64 {
        let a = a * self.scale * self.drive;
        let target = self.drive * c + self.bias + a * self.rest;
        let mut w = target / (1.0 + a);
        let mut y = 0.0;
        for _ in 0..12 {
            let (bent, slope) = bend(w, self.hard);
            y = bent;
            let step = (target - w - a * y) / (1.0 + a * slope);
            w += step;
            if step.abs() < 1e-9 {
                y += slope * step;
                break;
            }
        }
        (y - self.rest) * self.scale
    }
}

/// One side's four stages and its two low cuts.
#[derive(Clone, Copy, Default)]
struct Side {
    stage: [f64; 4],
    top: f64,
    cut: [[f64; 2]; 2],
}

pub struct MiniFilter<V: Voice> {
    rate: f64,
    sides: [Side; 2],
    /// `ln tan(pi f / rate)`, so a turned knob glides evenly in pitch.
    cutoff: Ramp,
    loop_gain: Ramp,
    gain: Ramp,
    /// What the leak leaves of a stage's input, and the low cuts' poles.
    kept: Ramp,
    cuts: [f64; 2],
    loop_curve: Curve,
    output_curve: Curve,
    input: Ramp,
    dry: Ramp,
    wet: Ramp,
    /// The type and texture that sound, those asked for, and the fade between them.
    now: [usize; 2],
    want: [usize; 2],
    fade: Ramp,
    last: [f32; COUNT],
    level: f64,
    voice: core::marker::PhantomData<V>,
}
pub type YamahaMiniFilter = MiniFilter<Yamaha>;
pub type OscairnMiniFilter = MiniFilter<Oscairn>;

impl<V: Voice> MiniFilter<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        let want = [stepped(p[TYPE], 0, 1, 0) as usize, stepped(p[TEXTURE], 0, 2, 0) as usize];
        if now {
            self.now = want;
            self.fade.to(1.0, 1, true);
        } else if want != self.want {
            self.fade.to(if want == self.now { 1.0 } else { 0.0 }, n, false);
        }
        self.want = want;
        self.tune(p, now);
        let decibels = |p: f32, lo: f64, hi: f64| math::powf(10.0, value(p, lo, hi, 0.0) / 20.0);
        self.input.to(decibels(p[INPUT], -36.0, 24.0), n, now);
        let mix = (value(p[MIX], -63.0, 63.0, 63.0) + 63.0) / 126.0;
        self.dry.to(1.0 - mix, n, now);
        self.wet.to(mix * decibels(p[OUTPUT], -40.0, 20.0), n, now);
    }
    fn tune(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let n = fade_len(self.rate);
        let texture = &V::TEXTURES[self.now[1]];
        let hz = math::exp(interp(&KNOB, &texture.cutoff.map(math::ln), value(p[CUTOFF], 0.0, 100.0, 50.0)));
        self.cutoff.to(math::ln(math::tan(PI * hz.min(0.4999 * self.rate) / self.rate)), n, now);
        let high = self.now[0];
        // The high-pass's stages do not leak.
        self.kept.to(if high == 1 { 1.0 } else { 1.0 - texture.leak / hz }, n, now);
        self.cuts = texture.cuts[high].map(|hz| math::exp(-2.0 * PI * hz / self.rate));
        self.loop_curve = Curve::new(texture.drive, texture.hard);
        self.output_curve = Curve::new(texture.output, texture.hard);
        let [least, most] = texture.loop_gain;
        let resonance = V::resonance(value(p[RESONANCE], 0.0, 1.0, 0.0));
        self.loop_gain.to(least + most * resonance, n, now);
        self.gain.to(texture.gain[high] * (1.0 - texture.sag * resonance.min(1.0)), n, now);
    }
}

impl<V: Voice> Kernel for MiniFilter<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        MiniFilter {
            rate: safe_rate(rate),
            sides: [Side::default(); 2],
            cutoff: Ramp::default(),
            loop_gain: Ramp::default(),
            gain: Ramp::default(),
            kept: Ramp::default(),
            cuts: [0.0; 2],
            loop_curve: Curve::default(),
            output_curve: Curve::default(),
            input: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            now: [0; 2],
            want: [0; 2],
            fade: Ramp::default(),
            last: [f32::NAN; COUNT],
            level: 0.0,
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.level = 0.0;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let fade = self.fade.next();
            if fade <= 1e-9 && self.now != self.want {
                // The old filter has faded out: the new one starts from silence.
                self.now = self.want;
                self.sides = [Side::default(); 2];
                self.tune(params, true);
                self.fade.to(1.0, fade_len(self.rate), false);
            }
            let texture = &V::TEXTURES[self.now[1]];
            let high = self.now[0] == 1;
            let g = math::exp(self.cutoff.next());
            let (pass, hold) = (g / (1.0 + g) * self.kept.next(), 1.0 / (1.0 + g));
            let k = self.loop_gain.next();
            // The loop's low-pass, which only the high-pass has.
            let lag = if high { texture.loop_lag * k * self.rate / DESIGN_RATE } else { 0.0 };
            let (top, top_hold) = (1.0 / (1.0 + lag), lag / (1.0 + lag));
            let made_up = self.gain.next();
            let (gain, dry, wet) = (self.input.next(), self.dry.next(), self.wet.next() * fade);
            for (side, s) in [l, r].into_iter().zip(&mut self.sides) {
                let x = input(*side);
                // What the loop brings back for an input u to the stages: whole * u + held.
                let through = if high { 1.0 - pass } else { pass };
                let held = s.stage.iter().fold(0.0, |y, z| through * y + if high { -hold * z } else { hold * z });
                let whole = top * through * through * through * through;
                let mut y = self.loop_curve.closed(gain * x - k * (top * held + top_hold * s.top), k * whole);
                for z in &mut s.stage {
                    let low = pass * y + hold * *z;
                    *z = 2.0 * low - *z;
                    y = if high { y - low } else { low };
                }
                if high {
                    s.top = 2.0 * (top * y + top_hold * s.top) - s.top;
                }
                y = made_up * self.output_curve.at(y);
                for (cut, [last_x, last_y]) in self.cuts.iter().zip(&mut s.cut) {
                    let out = y - *last_x + cut * *last_y;
                    (*last_x, *last_y) = (y, out);
                    y = out;
                }
                self.level = self.level.max(x.abs()).max(y.abs());
                *side = (dry * x + wet * y) as f32;
            }
        }
    }
    /// A high resonance sings on after the input has stopped.
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
