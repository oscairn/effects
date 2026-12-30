// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven 3-phase 120° BBD ensemble chorus kernel on Chorus parameter set 18
//! (`Ensemble Tremolo`), built on `va-dsp`'s `#![no_std]`, zero-allocation
//! [`va_dsp::ensemble::EnsembleChorusCore`].
//!
//! All voicing parameters (center delay, slow/fast LFO rate ratio & depths, BBD bandwidth,
//! and maximum compander warmth drive) are plain numeric [`BbdEnsembleVoicing`] data.
use crate::ensemble::params::{COUNT, DEPTH, DRIVE, MIX, PAN, PHASE, SPEED, TREMOLO, TREMOLO_DEPTH, TREMOLO_SPEED};
use crate::eq::DESIGN_RATE;
use crate::math::{self, PI};
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};
use va_dsp::ensemble::{EnsembleChorusCore, EnsembleParams};

/// Maximum delay supported by the 3 BBD lines in milliseconds (covers center + dual-LFO excursion).
const MAX_DELAY_MS: f32 = 35.0;

/// Plain numeric voicing table for [`BbdEnsemble`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BbdEnsembleVoicing {
    /// Center delay of the three parallel BBD lines in ms (`2.0..=20.0`).
    pub delay_center_ms: f32,
    /// Ratio of fast vibrato LFO rate to slow chorus LFO rate (`2.0..=20.0`).
    pub fast_rate_ratio: f32,
    /// Slow chorus LFO peak excursion in ms at 100% Depth (`0.0..=6.0`).
    pub slow_depth_ms: f32,
    /// Fast vibrato LFO peak excursion in ms at 100% Depth (`0.0..=2.5`).
    pub fast_depth_ms: f32,
    /// BBD anti-aliasing / reconstruction LP cutoff in Hz (`1000.0..=16000.0`).
    pub bbd_bandwidth_hz: f32,
    /// Maximum BBD compander warmth drive at 100% Drive (`0.0..=4.0`).
    pub warmth_drive_max: f32,
}

impl Default for BbdEnsembleVoicing {
    fn default() -> Self {
        Self { delay_center_ms: 7.0, fast_rate_ratio: 10.0, slow_depth_ms: 1.8, fast_depth_ms: 0.35, bbd_bandwidth_hz: 4_800.0, warmth_drive_max: 2.5 }
    }
}

#[inline]
fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate.max(8_000.0)
    } else {
        DESIGN_RATE
    }
}

#[inline]
fn finite(x: f32, fallback: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        fallback
    }
}

/// 3-phase 120° BBD Ensemble Chorus + optional stereo tremolo kernel.
pub struct BbdEnsemble {
    rate: f64,
    voicing: BbdEnsembleVoicing,
    core: EnsembleChorusCore,
    trem_phase: f64,
}

impl BbdEnsemble {
    fn build_params(&self, params: &[f32; MAX_PARAMS]) -> (EnsembleParams, f32, bool, bool, f32, f64) {
        let depth_scale = (finite(params[DEPTH], 100.0) * 0.01).clamp(0.0, 2.0);
        let fast_hz = finite(params[SPEED], 6.4).clamp(0.1, 20.0);
        let ratio = self.voicing.fast_rate_ratio.clamp(2.0, 20.0);
        let slow_hz = fast_hz / ratio;
        let pan = (finite(params[PAN], 100.0) * 0.01).clamp(0.0, 1.0);
        let drive_norm = (finite(params[DRIVE], 15.0) * 0.01).clamp(0.0, 1.0);
        let mix = (finite(params[MIX], 100.0) * 0.01).clamp(0.0, 1.0);

        let ens = EnsembleParams {
            delay_center_ms: self.voicing.delay_center_ms.clamp(2.0, 20.0),
            slow_rate_hz: slow_hz,
            slow_depth_ms: (self.voicing.slow_depth_ms * depth_scale).clamp(0.0, 10.0),
            fast_rate_hz: fast_hz,
            fast_depth_ms: (self.voicing.fast_depth_ms * depth_scale).clamp(0.0, 5.0),
            bbd_bandwidth_hz: self.voicing.bbd_bandwidth_hz.clamp(1_000.0, 16_000.0),
            warmth_drive: (self.voicing.warmth_drive_max * drive_norm).clamp(0.0, 4.0),
            mix,
        };

        let trem_on = finite(params[TREMOLO], 0.0) >= 0.5;
        let trem_opp = finite(params[PHASE], 0.0) >= 0.5;
        let trem_depth = (finite(params[TREMOLO_DEPTH], 50.0) * 0.01).clamp(0.0, 1.0);
        let trem_hz = f64::from(finite(params[TREMOLO_SPEED], 4.6).clamp(0.1, 20.0));
        (ens, pan, trem_on, trem_opp, trem_depth, trem_hz)
    }
}

impl Kernel for BbdEnsemble {
    const PARAMS: usize = COUNT;

    fn memory(rate: f64) -> usize {
        EnsembleChorusCore::memory_len(safe_rate(rate) as f32, MAX_DELAY_MS)
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let voicing = BbdEnsembleVoicing::default();
        let mut core = EnsembleChorusCore::new(rate as f32);
        core.snap_delay_center(voicing.delay_center_ms);
        Self { rate, voicing, core, trem_phase: 0.0 }
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::BbdEnsemble(v) = voicing {
            self.voicing = v;
            self.core.snap_delay_center(v.delay_center_ms);
        }
    }

    fn initialize(&mut self, _params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory.fill(0.0);
        self.core.reset();
        self.core.snap_delay_center(self.voicing.delay_center_ms);
        self.trem_phase = 0.0;
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let (ens, pan, trem_on, trem_opp, trem_depth, trem_hz) = self.build_params(params);
        let trem_step = trem_hz / self.rate;

        for i in 0..BLOCK {
            let in_l = finite(left[i], 0.0);
            let in_r = finite(right[i], 0.0);

            let (mut out_l, mut out_r) = self.core.tick_with_buf(in_l, in_r, &ens, memory);

            // Stereo width control (PAN: 0 = mono sum, 1 = full 3-phase stereo).
            if pan < 0.9999 {
                let mid = 0.5 * (out_l + out_r);
                let side = 0.5 * (out_l - out_r) * pan;
                out_l = mid + side;
                out_r = mid - side;
            }

            if trem_on {
                let p_l = self.trem_phase;
                let p_r = if trem_opp { p_l + 0.5 } else { p_l };
                let g_l = 1.0 - f64::from(trem_depth) * (0.5 - 0.5 * math::cos(2.0 * PI * p_l));
                let g_r = 1.0 - f64::from(trem_depth) * (0.5 - 0.5 * math::cos(2.0 * PI * p_r));
                out_l *= g_l as f32;
                out_r *= g_r as f32;
                self.trem_phase += trem_step;
                if self.trem_phase >= 1.0 {
                    self.trem_phase -= math::floor(self.trem_phase);
                }
            }

            left[i] = out_l;
            right[i] = out_r;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        0.05
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_params() -> [f32; MAX_PARAMS] {
        let mut p = [0.0f32; MAX_PARAMS];
        p[DEPTH] = 100.0;
        p[SPEED] = 6.0;
        p[PAN] = 100.0;
        p[DRIVE] = 25.0;
        p[MIX] = 100.0;
        p[TREMOLO] = 0.0;
        p[PHASE] = 0.0;
        p[TREMOLO_DEPTH] = 50.0;
        p[TREMOLO_SPEED] = 4.6;
        p
    }

    #[test]
    fn bbd_ensemble_renders_stereo_and_survives_non_finite() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let mut k = BbdEnsemble::new(sr);
            let mut mem = vec![0.0f32; BbdEnsemble::memory(sr)];
            let p = default_params();
            k.initialize(&p, &mut mem);

            let mut diff_energy = 0.0f64;
            let mut l_energy = 0.0f64;
            let mut sample = 0usize;
            for _ in 0..1000 {
                let mut l = [0.0f32; BLOCK];
                let mut r = [0.0f32; BLOCK];
                for i in 0..BLOCK {
                    let x = math::sin(2.0 * PI * 330.0 * sample as f64 / sr) as f32 * 0.4;
                    l[i] = x;
                    r[i] = x;
                    sample += 1;
                }
                k.process(&p, 120.0, &mut mem, &mut l, &mut r);
                for i in 0..BLOCK {
                    assert!(l[i].is_finite() && r[i].is_finite());
                    l_energy += f64::from(l[i]) * f64::from(l[i]);
                    let d = f64::from(l[i] - r[i]);
                    diff_energy += d * d;
                }
            }
            assert!(l_energy > 1.0 && diff_energy > 0.1, "sr={sr}: l={l_energy}, diff={diff_energy}");

            // Non-finite input and params must not poison the kernel.
            let mut bad_p = p;
            bad_p[DEPTH] = f32::NAN;
            bad_p[SPEED] = f32::INFINITY;
            let mut l = [f32::NAN; BLOCK];
            let mut r = [f32::INFINITY; BLOCK];
            k.process(&bad_p, 120.0, &mut mem, &mut l, &mut r);
            for i in 0..BLOCK {
                assert!(l[i].is_finite() && r[i].is_finite());
            }
        }
    }
}
