// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven multi-head tape delay kernel on Delay parameter set 7 (`Analog Delay`).
//!
//! All model voicings (head spacing, head-mode gain matrix, tape saturation curve, loop
//! bandwidth, and capstan wow/flutter) are supplied as plain numeric [`TapeDelayVoicing`]
//! data loaded from `model.json`; the neutral default carries no maker's constants.
use crate::cross;
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_delay::Tap;
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Delay parameter set 7 (`Analog Delay`).
pub mod params {
    pub const TIME: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const INPUT: usize = 2;
    pub const VOICING: usize = 3;
    pub const MIX: usize = 4;
    pub const COUNT: usize = 5;
}

const HEADS: usize = 3;
const MODES: usize = 5;
const RAMP_SECONDS: f64 = 0.005;
const GLIDE_SECONDS: f64 = 0.05;
/// Maximum delay time the ring buffer reserves (seconds, including wow/flutter headroom).
const MAX_BUFFER_SECONDS: f64 = 1.25;

/// Plain numeric voicing table for [`TapeDelay`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapeDelayVoicing {
    /// Delay time range `[min_ms, max_ms]`.
    pub time_ms: [f64; 2],
    /// Maximum feedback loop gain at Feedback 127 (`0.0..=0.98`).
    pub loop_gain: f64,
    /// Relative delay positions of the 3 playback heads (`0.05..=1.0`).
    pub head_ratios: [f64; HEADS],
    /// Output mix gains `[head1, head2, head3]` for each of the 5 Voicing selector positions.
    pub head_modes: [[f64; HEADS]; MODES],
    /// Tape saturation drive (`0.5..=6.0`).
    pub saturation_drive: f64,
    /// Even-harmonic tape bias asymmetry (`0.0..=0.25`).
    pub saturation_asymmetry: f64,
    /// Feedback loop high-pass corner in Hz (`20.0..=1000.0`).
    pub low_cut_hz: f64,
    /// Feedback loop low-pass rolloff corner in Hz (`800.0..=16000.0`).
    pub high_cut_hz: f64,
    /// Capstan wow LFO rate in Hz (`0.05..=4.0`).
    pub wow_hz: f64,
    /// Capstan wow depth in ms (`0.0..=4.0`).
    pub wow_depth_ms: f64,
    /// Tape flutter LFO rate in Hz (`2.0..=25.0`).
    pub flutter_hz: f64,
    /// Tape flutter depth in ms (`0.0..=1.5`).
    pub flutter_depth_ms: f64,
}

impl Default for TapeDelayVoicing {
    fn default() -> Self {
        Self {
            time_ms: [40.0, 800.0],
            loop_gain: 0.92,
            head_ratios: [0.333, 0.667, 1.0],
            head_modes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.7, 0.7, 0.0], [0.58, 0.58, 0.58]],
            saturation_drive: 1.5,
            saturation_asymmetry: 0.02,
            low_cut_hz: 90.0,
            high_cut_hz: 4200.0,
            wow_hz: 0.55,
            wow_depth_ms: 0.35,
            flutter_hz: 6.5,
            flutter_depth_ms: 0.08,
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

fn tape_saturate(x: f64, drive: f64, asym: f64) -> f64 {
    let d = drive.clamp(0.5, 6.0);
    let a = asym.clamp(0.0, 0.25);
    let biased = x * d + a * x * x;
    let y = math::tanh(biased) / math::tanh(d);
    y.clamp(-1.5, 1.5)
}

pub struct TapeDelay {
    rate: f64,
    voicing: TapeDelayVoicing,
    len: usize,
    write: usize,
    tap: Tap,
    wow_phase: f64,
    flutter_phase: f64,
    hp: Biquad,
    lp: Biquad,
    input_gain: Ramp,
    feedback: Ramp,
    dry: Ramp,
    wet: Ramp,
    head_gains: [Ramp; HEADS],
    last_mode: usize,
}

impl TapeDelay {
    fn update_filters(&mut self) {
        let nyq = 0.45 * self.rate;
        let hp_hz = self.voicing.low_cut_hz.clamp(20.0, nyq.min(1000.0));
        let lp_hz = self.voicing.high_cut_hz.clamp(hp_hz.max(200.0), nyq);
        eq::highpass1(&mut self.hp, self.rate, hp_hz);
        eq::lowpass1(&mut self.lp, self.rate, lp_hz);
    }

    fn apply_params(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let t_min = self.voicing.time_ms[0].clamp(10.0, 1000.0);
        let t_max = self.voicing.time_ms[1].clamp(t_min, 1150.0);
        let raw_ms = finite(p[params::TIME]).clamp(25.0, 1000.0);
        // Map panel range 25..1000 ms smoothly into the voicing's tape speed range.
        let norm = (raw_ms - 25.0) / (1000.0 - 25.0);
        let target_ms = t_min + norm * (t_max - t_min);
        let max_samples = (self.len.saturating_sub(8)) as f64;
        let target_samples = (target_ms * 1e-3 * self.rate).clamp(1.0, max_samples);
        self.tap.set(target_samples, now);

        let fb_norm = finite(p[params::FEEDBACK]).clamp(0.0, 127.0) / 127.0;
        let fb = fb_norm * fb_norm * self.voicing.loop_gain.clamp(0.0, 0.98);
        self.feedback.to(fb, ramp_n, now);

        let inp = finite(p[params::INPUT]).clamp(0.0, 127.0) / 127.0;
        self.input_gain.to(inp * inp, ramp_n, now);

        let mode = (math::lround(finite(p[params::VOICING])) as usize).min(MODES - 1);
        self.last_mode = mode;
        let gains = self.voicing.head_modes[mode];
        for h in 0..HEADS {
            self.head_gains[h].to(gains[h].clamp(0.0, 1.5), ramp_n, now);
        }

        let bal = cross::tempo_balance(finite(p[params::MIX]).clamp(-63.0, 63.0));
        self.dry.to(bal.dry, ramp_n, now);
        self.wet.to(bal.wet, ramp_n, now);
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

impl Kernel for TapeDelay {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        let len = math::ceil(MAX_BUFFER_SECONDS * safe_rate(rate)) as usize + 16;
        2 * len
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let len = math::ceil(MAX_BUFFER_SECONDS * rate) as usize + 16;
        let tap = Tap { glide: 1.0 - math::exp(-1.0 / (GLIDE_SECONDS * rate)), ..Default::default() };
        let mut d = TapeDelay {
            rate,
            voicing: TapeDelayVoicing::default(),
            len,
            write: 0,
            tap,
            wow_phase: 0.0,
            flutter_phase: 0.0,
            hp: Biquad::default(),
            lp: Biquad::default(),
            input_gain: Ramp::default(),
            feedback: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            head_gains: [Ramp::default(); HEADS],
            last_mode: 0,
        };
        d.update_filters();
        d
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::TapeDelay(v) = voicing {
            self.voicing = v;
            self.update_filters();
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory.fill(0.0);
        self.write = 0;
        self.wow_phase = 0.0;
        self.flutter_phase = 0.0;
        self.update_filters();
        self.hp.reset();
        self.lp.reset();
        self.apply_params(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        if memory.len() < 2 * self.len {
            return;
        }
        self.apply_params(params, false);
        let (buf_l, buf_r) = memory.split_at_mut(self.len);
        let buf_r = &mut buf_r[..self.len];

        let wow_inc = self.voicing.wow_hz.clamp(0.05, 4.0) / self.rate;
        let flutter_inc = self.voicing.flutter_hz.clamp(2.0, 25.0) / self.rate;
        let wow_samp = self.voicing.wow_depth_ms.clamp(0.0, 4.0) * 1e-3 * self.rate;
        let flutter_samp = self.voicing.flutter_depth_ms.clamp(0.0, 1.5) * 1e-3 * self.rate;
        let ratios = self.voicing.head_ratios;
        let drive = self.voicing.saturation_drive;
        let asym = self.voicing.saturation_asymmetry;

        for i in 0..BLOCK {
            let in_l = finite(left[i]);
            let in_r = finite(right[i]);

            self.tap.advance();
            let base_delay = self.tap.current;
            let mod_l = wow_samp * math::sin(2.0 * PI * self.wow_phase) + flutter_samp * math::sin(2.0 * PI * self.flutter_phase);
            let mod_r = wow_samp * math::sin(2.0 * PI * (self.wow_phase + 0.13)) + flutter_samp * math::sin(2.0 * PI * (self.flutter_phase + 0.27));
            self.wow_phase += wow_inc;
            if self.wow_phase >= 1.0 {
                self.wow_phase -= 1.0;
            }
            self.flutter_phase += flutter_inc;
            if self.flutter_phase >= 1.0 {
                self.flutter_phase -= 1.0;
            }

            let g_in = self.input_gain.next();
            let g_fb = self.feedback.next();
            let g_dry = self.dry.next();
            let g_wet = self.wet.next();
            let hg = [self.head_gains[0].next(), self.head_gains[1].next(), self.head_gains[2].next()];

            let mut wet_l = 0.0;
            let mut wet_r = 0.0;
            let mut fb_tap_l = 0.0;
            let mut fb_tap_r = 0.0;
            for h in 0..HEADS {
                let r = ratios[h].clamp(0.05, 1.0);
                let rl = self.read_linear(buf_l, (base_delay * r + mod_l).max(1.0));
                let rr = self.read_linear(buf_r, (base_delay * r + mod_r).max(1.0));
                wet_l += hg[h] * rl;
                wet_r += hg[h] * rr;
                if h == HEADS - 1 {
                    fb_tap_l = rl;
                    fb_tap_r = rr;
                }
            }

            // Tape feedback path: band-limited and softly saturated.
            let loop_l = self.lp.run(0, self.hp.run(0, (in_l * g_in + fb_tap_l * g_fb) as f32)) as f64;
            let loop_r = self.lp.run(1, self.hp.run(1, (in_r * g_in + fb_tap_r * g_fb) as f32)) as f64;
            buf_l[self.write] = tape_saturate(loop_l, drive, asym) as f32;
            buf_r[self.write] = tape_saturate(loop_r, drive, asym) as f32;

            self.write += 1;
            if self.write >= self.len {
                self.write = 0;
            }

            left[i] = (in_l * g_dry + wet_l * g_wet) as f32;
            right[i] = (in_r * g_dry + wet_r * g_wet) as f32;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        (self.voicing.time_ms[1].clamp(10.0, 1150.0) * 1e-3) + 0.05
    }
}
