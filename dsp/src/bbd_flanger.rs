// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven stereo BBD flanger kernel on Chorus parameter set 7 (`Flanger`).
//!
//! All model voicings (BBD delay bounds, LFO scaling, stereo phase offset, cross-feedback,
//! BBD anti-aliasing filter corners, and bucket warmth) are supplied as plain numeric
//! [`BbdFlangerVoicing`] data loaded from `model.json`.
use crate::cross;
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Chorus parameter set 7 (`Flanger`).
pub mod params {
    pub const LFO_SPEED: usize = 0;
    pub const LFO_DEPTH: usize = 1;
    pub const LFO_WAVE: usize = 2;
    pub const MOD_PHASE: usize = 3;
    pub const DELAY_OFFSET: usize = 4;
    pub const FEEDBACK: usize = 5;
    pub const HIGH_DAMP: usize = 6;
    pub const ANALOG_FEEL: usize = 7;
    pub const LOW_FREQ: usize = 8;
    pub const LOW_GAIN: usize = 9;
    pub const HIGH_FREQ: usize = 10;
    pub const HIGH_GAIN: usize = 11;
    pub const MID_FREQ: usize = 12;
    pub const MID_GAIN: usize = 13;
    pub const MID_WIDTH: usize = 14;
    pub const MIX: usize = 15;
    pub const COUNT: usize = 16;
}

const MAX_DELAY_MS: f64 = 45.0;
const RAMP_SECONDS: f64 = 0.005;

/// Plain numeric voicing table for [`BbdFlanger`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BbdFlangerVoicing {
    /// Minimum BBD delay in ms (`0.1..=5.0`).
    pub min_delay_ms: f64,
    /// Maximum BBD delay in ms (`5.0..=40.0`).
    pub max_delay_ms: f64,
    /// Minimum LFO rate in Hz (`0.01..=1.0`).
    pub lfo_min_hz: f64,
    /// Maximum LFO rate in Hz (`1.0..=40.0`).
    pub lfo_max_hz: f64,
    /// Default stereo LFO phase offset in degrees (`-180.0..=180.0`).
    pub stereo_phase_deg: f64,
    /// Stereo cross-feedback ratio (`-0.5..=0.5`).
    pub cross_feedback: f64,
    /// Maximum absolute feedback gain (`0.0..=0.95`).
    pub feedback_limit: f64,
    /// BBD input/loop high-pass corner in Hz (`20.0..=500.0`).
    pub bbd_low_cut_hz: f64,
    /// BBD reconstruction low-pass corner in Hz (`1500.0..=16000.0`).
    pub bbd_high_cut_hz: f64,
    /// Subtle BBD compander saturation drive (`0.5..=4.0`).
    pub saturation_drive: f64,
}

impl Default for BbdFlangerVoicing {
    fn default() -> Self {
        Self {
            min_delay_ms: 0.4,
            max_delay_ms: 16.0,
            lfo_min_hz: 0.05,
            lfo_max_hz: 12.0,
            stereo_phase_deg: 180.0,
            cross_feedback: 0.0,
            feedback_limit: 0.90,
            bbd_low_cut_hz: 55.0,
            bbd_high_cut_hz: 6800.0,
            saturation_drive: 1.25,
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

fn lfo_wave(phase: f64, wave: usize) -> f64 {
    let p = phase - math::floor(phase);
    match wave {
        1 => 1.0 - (2.0 * p - 1.0).abs(),         // triangle 0..1
        2 => 0.5 + 0.5 * math::sin(2.0 * PI * p), // sine 0..1
        _ => {
            // Smooth exponential-like BBD sweep
            let tri = 1.0 - (2.0 * p - 1.0).abs();
            tri * tri
        }
    }
}

pub struct BbdFlanger {
    rate: f64,
    voicing: BbdFlangerVoicing,
    len: usize,
    write: usize,
    phase: f64,
    hp: Biquad,
    lp: Biquad,
    damp_state: [f64; 2],
    fb_state: [f64; 2],
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
}

impl BbdFlanger {
    fn update_filters(&mut self) {
        let nyq = 0.45 * self.rate;
        let hp_hz = self.voicing.bbd_low_cut_hz.clamp(20.0, nyq.min(500.0));
        let lp_hz = self.voicing.bbd_high_cut_hz.clamp(hp_hz.max(500.0), nyq);
        eq::highpass1(&mut self.hp, self.rate, hp_hz);
        eq::lowpass1(&mut self.lp, self.rate, lp_hz);
    }

    #[inline]
    fn read_linear(&self, buf: &[f32], delay: f64) -> f64 {
        let d = delay.clamp(1.0, (self.len - 2) as f64);
        let i0 = d as usize;
        let frac = d - i0 as f64;
        let idx0 = (self.write + self.len - i0) % self.len;
        let idx1 = if idx0 == 0 { self.len - 1 } else { idx0 - 1 };
        let s0 = buf[idx0] as f64;
        let s1 = buf[idx1] as f64;
        s0 + (s1 - s0) * frac
    }
}

impl Kernel for BbdFlanger {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        let len = math::ceil(MAX_DELAY_MS * 1e-3 * safe_rate(rate)) as usize + 16;
        2 * len
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let len = math::ceil(MAX_DELAY_MS * 1e-3 * rate) as usize + 16;
        let mut f = BbdFlanger {
            rate,
            voicing: BbdFlangerVoicing::default(),
            len,
            write: 0,
            phase: 0.0,
            hp: Biquad::default(),
            lp: Biquad::default(),
            damp_state: [0.0; 2],
            fb_state: [0.0; 2],
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
        };
        f.update_filters();
        f
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::BbdFlanger(v) = voicing {
            self.voicing = v;
            self.update_filters();
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory.fill(0.0);
        self.write = 0;
        self.phase = 0.0;
        self.damp_state = [0.0; 2];
        self.fb_state = [0.0; 2];
        self.update_filters();
        self.hp.reset();
        self.lp.reset();
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let fb = (finite(params[params::FEEDBACK]).clamp(-100.0, 100.0) / 100.0) * self.voicing.feedback_limit.clamp(0.0, 0.95);
        self.feedback.to(fb, ramp_n, true);
        let bal = cross::tempo_balance(finite(params[params::MIX]).clamp(-63.0, 63.0));
        self.dry.to(bal.dry, ramp_n, true);
        self.wet.to(bal.wet, ramp_n, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        if memory.len() < 2 * self.len {
            return;
        }
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let fb = (finite(params[params::FEEDBACK]).clamp(-100.0, 100.0) / 100.0) * self.voicing.feedback_limit.clamp(0.0, 0.95);
        self.feedback.to(fb, ramp_n, false);
        let bal = cross::tempo_balance(finite(params[params::MIX]).clamp(-63.0, 63.0));
        self.dry.to(bal.dry, ramp_n, false);
        self.wet.to(bal.wet, ramp_n, false);

        let speed = finite(params[params::LFO_SPEED]).clamp(self.voicing.lfo_min_hz.max(0.0), self.voicing.lfo_max_hz.max(0.1));
        let depth = finite(params[params::LFO_DEPTH]).clamp(0.0, 127.0) / 127.0;
        let wave = (math::lround(finite(params[params::LFO_WAVE])) as usize).min(2);
        let phase_offset = (finite(params[params::MOD_PHASE]).clamp(-180.0, 180.0) + self.voicing.stereo_phase_deg) / 360.0;
        let manual_ms = finite(params[params::DELAY_OFFSET]).clamp(self.voicing.min_delay_ms, self.voicing.max_delay_ms);
        let damp = finite(params[params::HIGH_DAMP]).clamp(0.1, 1.0);
        let analog = finite(params[params::ANALOG_FEEL]).clamp(0.0, 10.0) / 10.0;

        let span_ms = (self.voicing.max_delay_ms - manual_ms).max(0.5);
        let sweep_ms = depth * span_ms;
        let phase_inc = speed / self.rate;
        let cross_fb = self.voicing.cross_feedback.clamp(-0.5, 0.5);
        let drive = (self.voicing.saturation_drive + 0.5 * analog).clamp(0.5, 4.5);
        let inv_tanh = 1.0 / math::tanh(drive);

        let (buf_l, buf_r) = memory.split_at_mut(self.len);
        let buf_r = &mut buf_r[..self.len];

        for i in 0..BLOCK {
            let in_l = finite(left[i]);
            let in_r = finite(right[i]);

            let lfo_l = lfo_wave(self.phase, wave);
            let lfo_r = lfo_wave(self.phase + phase_offset, wave);
            self.phase += phase_inc;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }

            let d_l = (manual_ms + sweep_ms * lfo_l).clamp(self.voicing.min_delay_ms, MAX_DELAY_MS - 1.0) * 1e-3 * self.rate;
            let d_r = (manual_ms + sweep_ms * lfo_r).clamp(self.voicing.min_delay_ms, MAX_DELAY_MS - 1.0) * 1e-3 * self.rate;

            let tap_l = self.read_linear(buf_l, d_l);
            let tap_r = self.read_linear(buf_r, d_r);

            let wet_l = self.lp.run(0, tap_l as f32) as f64;
            let wet_r = self.lp.run(1, tap_r as f32) as f64;

            // One-pole high-frequency damping in feedback loop.
            self.damp_state[0] = damp * wet_l + (1.0 - damp) * self.damp_state[0];
            self.damp_state[1] = damp * wet_r + (1.0 - damp) * self.damp_state[1];

            let g_fb = self.feedback.next();
            let g_dry = self.dry.next();
            let g_wet = self.wet.next();

            let fb_l = (1.0 - cross_fb.abs()) * self.damp_state[0] + cross_fb * self.damp_state[1];
            let fb_r = (1.0 - cross_fb.abs()) * self.damp_state[1] + cross_fb * self.damp_state[0];

            let write_l = self.hp.run(0, (in_l + g_fb * fb_l) as f32) as f64;
            let write_r = self.hp.run(1, (in_r + g_fb * fb_r) as f32) as f64;

            buf_l[self.write] = (math::tanh(write_l * drive) * inv_tanh) as f32;
            buf_r[self.write] = (math::tanh(write_r * drive) * inv_tanh) as f32;

            self.write += 1;
            if self.write >= self.len {
                self.write = 0;
            }

            self.fb_state = [wet_l, wet_r];
            left[i] = (in_l * g_dry + wet_l * g_wet) as f32;
            right[i] = (in_r * g_dry + wet_r * g_wet) as f32;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        0.15
    }
}
