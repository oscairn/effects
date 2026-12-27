// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven analog all-pass phaser kernel on Chorus parameter set 9 (`Phaser`).
//!
//! All model voicings (stage count, all-pass sweep frequency bounds, LFO range, feedback ceiling,
//! wet/dry mix balance, analog warmth low-pass, stereo spread, and FET asymmetry) are supplied as
//! plain numeric [`AnalogPhaserVoicing`] data loaded from `model.json`.
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Chorus parameter set 9 (`Phaser`).
pub mod params {
    pub const SPEED: usize = 0;
    pub const MANUAL: usize = 1;
    pub const DEPTH: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const STAGE: usize = 4;
    pub const MODE: usize = 5;
    pub const COLOR: usize = 6;
    pub const SPREAD: usize = 7;
    pub const COUNT: usize = 8;
}

const MAX_STAGES: usize = 12;
const RAMP_SECONDS: f64 = 0.005;

/// Plain numeric voicing table for [`AnalogPhaser`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalogPhaserVoicing {
    /// Base number of first-order all-pass stages (`2..=12`, e.g. 4 for a classic 4-stage pedal).
    pub stages: u32,
    /// Lowest swept all-pass corner frequency in Hz (`30.0..=1000.0`).
    pub min_hz: f64,
    /// Highest swept all-pass corner frequency in Hz (`500.0..=12000.0`).
    pub max_hz: f64,
    /// Minimum LFO speed in Hz (`0.02..=1.0`).
    pub lfo_min_hz: f64,
    /// Maximum LFO speed in Hz (`1.0..=20.0`).
    pub lfo_max_hz: f64,
    /// Maximum feedback loop gain (`0.0..=0.90`).
    pub feedback_limit: f64,
    /// Dry path level (`0.0..=1.0`).
    pub dry_mix: f64,
    /// Wet all-pass path level (`0.0..=1.0`).
    pub wet_mix: f64,
    /// Analog warmth low-pass corner on the wet path in Hz (`1500.0..=18000.0`).
    pub warmth_lp_hz: f64,
    /// Maximum stereo LFO phase spread in degrees (`0.0..=180.0`).
    pub stereo_phase_deg: f64,
    /// Subtle FET stage asymmetry (`0.0..=0.15`).
    pub asymmetry: f64,
}

impl Default for AnalogPhaserVoicing {
    fn default() -> Self {
        Self {
            stages: 4,
            min_hz: 120.0,
            max_hz: 3600.0,
            lfo_min_hz: 0.08,
            lfo_max_hz: 10.0,
            feedback_limit: 0.80,
            dry_mix: 0.707,
            wet_mix: 0.707,
            warmth_lp_hz: 8500.0,
            stereo_phase_deg: 90.0,
            asymmetry: 0.015,
        }
    }
}

fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        DESIGN_RATE
    }
}

fn finite(x: f32) -> f64 {
    if x.is_finite() {
        x as f64
    } else {
        0.0
    }
}

#[inline]
fn allpass_coeff(hz: f64, rate: f64) -> f64 {
    let f = hz.clamp(10.0, 0.44 * rate);
    let t = math::tan(PI * f / rate);
    (t - 1.0) / (t + 1.0)
}

#[derive(Clone, Copy, Default)]
struct Ap1 {
    z: f64,
}

impl Ap1 {
    #[inline]
    fn run(&mut self, x: f64, a: f64) -> f64 {
        let y = a * x + self.z;
        self.z = x - a * y;
        y
    }
}

pub struct AnalogPhaser {
    rate: f64,
    voicing: AnalogPhaserVoicing,
    phase: f64,
    ap: [[Ap1; MAX_STAGES]; 2],
    fb_state: [f64; 2],
    warmth: Biquad,
    feedback: Ramp,
}

impl AnalogPhaser {
    fn update_filters(&mut self) {
        let lp_hz = self.voicing.warmth_lp_hz.clamp(1000.0, 0.45 * self.rate);
        eq::lowpass1(&mut self.warmth, self.rate, lp_hz);
    }
}

impl Kernel for AnalogPhaser {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let mut p = AnalogPhaser {
            rate,
            voicing: AnalogPhaserVoicing::default(),
            phase: 0.0,
            ap: [[Ap1::default(); MAX_STAGES]; 2],
            fb_state: [0.0; 2],
            warmth: Biquad::default(),
            feedback: Ramp::default(),
        };
        p.update_filters();
        p
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::AnalogPhaser(v) = voicing {
            self.voicing = v;
            self.update_filters();
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.phase = 0.0;
        self.ap = [[Ap1::default(); MAX_STAGES]; 2];
        self.fb_state = [0.0; 2];
        self.update_filters();
        self.warmth.reset();
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let fb = (finite(params[params::FEEDBACK]).clamp(0.0, 127.0) / 127.0) * self.voicing.feedback_limit.clamp(0.0, 0.90);
        self.feedback.to(fb, ramp_n, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let fb = (finite(params[params::FEEDBACK]).clamp(0.0, 127.0) / 127.0) * self.voicing.feedback_limit.clamp(0.0, 0.90);
        self.feedback.to(fb, ramp_n, false);

        let speed = finite(params[params::SPEED]).clamp(self.voicing.lfo_min_hz.max(0.01), self.voicing.lfo_max_hz.max(0.1));
        let manual = finite(params[params::MANUAL]).clamp(0.0, 127.0) / 127.0;
        let depth = finite(params[params::DEPTH]).clamp(0.0, 127.0) / 127.0;
        let mode = math::lround(finite(params[params::MODE])).clamp(1, 2);
        let spread = finite(params[params::SPREAD]).clamp(0.0, 127.0) / 127.0;

        let stages = (self.voicing.stages as usize).clamp(2, MAX_STAGES);
        let min_hz = self.voicing.min_hz.clamp(30.0, 1000.0);
        let max_hz = self.voicing.max_hz.clamp(min_hz * 1.5, 0.44 * self.rate);
        let log_span = math::ln(max_hz / min_hz);

        let phase_inc = speed / self.rate;
        let stereo_off = spread * (self.voicing.stereo_phase_deg.clamp(0.0, 180.0) / 360.0);
        let fb_sign = if mode == 2 { -1.0 } else { 1.0 };
        let dry_mix = self.voicing.dry_mix.clamp(0.0, 1.0);
        let wet_mix = self.voicing.wet_mix.clamp(0.0, 1.0);
        let asym = self.voicing.asymmetry.clamp(0.0, 0.15);

        for i in 0..BLOCK {
            let in_l = finite(left[i]);
            let in_r = finite(right[i]);

            let tri_l = 1.0 - (2.0 * self.phase - 1.0).abs();
            let pr = self.phase + stereo_off;
            let pr = pr - math::floor(pr);
            let tri_r = 1.0 - (2.0 * pr - 1.0).abs();

            self.phase += phase_inc;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }

            let pos_l = (manual + (tri_l - 0.5) * depth).clamp(0.0, 1.0);
            let pos_r = (manual + (tri_r - 0.5) * depth).clamp(0.0, 1.0);
            let a_l = allpass_coeff(min_hz * math::exp(pos_l * log_span), self.rate);
            let a_r = allpass_coeff(min_hz * math::exp(pos_r * log_span), self.rate);

            let g_fb = self.feedback.next() * fb_sign;

            let mut xl = in_l + g_fb * self.fb_state[0];
            let mut xr = in_r + g_fb * self.fb_state[1];
            // Soft clamp inside feedback loop to guarantee stability.
            xl = math::tanh(xl + asym * xl * xl);
            xr = math::tanh(xr + asym * xr * xr);

            for s in 0..stages {
                xl = self.ap[0][s].run(xl, a_l);
                xr = self.ap[1][s].run(xr, a_r);
            }

            let wet_l = self.warmth.run(0, xl as f32) as f64;
            let wet_r = self.warmth.run(1, xr as f32) as f64;
            self.fb_state = [wet_l, wet_r];

            left[i] = (in_l * dry_mix + wet_l * wet_mix) as f32;
            right[i] = (in_r * dry_mix + wet_r * wet_mix) as f32;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        0.1
    }
}
