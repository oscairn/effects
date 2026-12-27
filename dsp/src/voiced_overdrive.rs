// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven overdrive/distortion pedal kernel on Amp Chain parameter set 11 (`Comp Distortion`).
//!
//! All model voicings (pre-clip high-pass & mid-hump/scoop, drive range, diode clipping hardness
//! and asymmetry, post-clip tone rolloff, and output trim) are supplied as plain numeric
//! [`OverdriveVoicing`] data loaded from `model.json`. Two distinct classic pedals (asymmetric
//! soft overdrive vs. hard-clipping scooped distortion) run through this same generic kernel.
use crate::cross;
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math;
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp Chain parameter set 11 (`Comp Distortion`).
pub mod params {
    pub const OVERDRIVE: usize = 0;
    pub const EDGE: usize = 1;
    pub const THRESHOLD: usize = 2;
    pub const RATIO: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const LOW_HZ: usize = 6;
    pub const LOW_GAIN: usize = 7;
    pub const MID_HZ: usize = 8;
    pub const MID_GAIN: usize = 9;
    pub const MID_Q: usize = 10;
    pub const LOW_PASS: usize = 11;
    pub const OUTPUT: usize = 12;
    pub const MIX: usize = 13;
    pub const COUNT: usize = 14;
}

const RAMP_SECONDS: f64 = 0.005;

/// Plain numeric voicing table for [`VoicedOverdrive`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverdriveVoicing {
    /// Pre-clipping high-pass corner in Hz (`30.0..=1500.0`).
    pub pre_hp_hz: f64,
    /// Pre-clipping mid-shaping peaking frequency in Hz (`200.0..=3000.0`).
    pub pre_mid_hz: f64,
    /// Pre-clipping mid-shaping gain in dB (`-12.0..=12.0`).
    pub pre_mid_db: f64,
    /// Pre-clipping mid-shaping Q (`0.3..=4.0`).
    pub pre_mid_q: f64,
    /// Drive gain at Overdrive = 0 in dB (`0.0..=30.0`).
    pub drive_min_db: f64,
    /// Drive gain at Overdrive = 100 in dB (`12.0..=60.0`).
    pub drive_max_db: f64,
    /// Diode clipping asymmetry (`0.0..=0.50`; >0 adds even harmonics).
    pub clip_asymmetry: f64,
    /// Clipping knee hardness (`0.8..=6.0`; ~1.2 soft overdrive, ~3.5+ hard silicon clip).
    pub clip_hardness: f64,
    /// Post-clipping low-pass ceiling in Hz (`1500.0..=14000.0`).
    pub post_lp_hz: f64,
    /// Post-clipping low-shelf corner in Hz (`60.0..=500.0`).
    pub post_low_shelf_hz: f64,
    /// Post-clipping low-shelf gain in dB (`-9.0..=9.0`).
    pub post_low_shelf_db: f64,
    /// Output level trim in dB (`-12.0..=12.0`).
    pub output_trim_db: f64,
}

impl Default for OverdriveVoicing {
    fn default() -> Self {
        Self {
            pre_hp_hz: 320.0,
            pre_mid_hz: 800.0,
            pre_mid_db: 3.0,
            pre_mid_q: 0.8,
            drive_min_db: 8.0,
            drive_max_db: 36.0,
            clip_asymmetry: 0.12,
            clip_hardness: 1.8,
            post_lp_hz: 4800.0,
            post_low_shelf_hz: 180.0,
            post_low_shelf_db: 0.0,
            output_trim_db: 0.0,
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

fn db_to_lin(db: f64) -> f64 {
    math::powf(10.0, db / 20.0)
}

/// Asymmetric diode clipper with configurable hardness.
#[inline]
fn diode_clip(x: f64, hardness: f64, asym: f64) -> f64 {
    let h = hardness.clamp(0.8, 6.0);
    let a = asym.clamp(0.0, 0.50);
    let pos_scale = 1.0 + a;
    let neg_scale = 1.0 - 0.5 * a;
    let y = if x >= 0.0 { math::tanh(x * h * pos_scale) / pos_scale } else { math::tanh(x * h * neg_scale) / neg_scale };
    y.clamp(-1.0, 1.0)
}

pub struct VoicedOverdrive {
    rate: f64,
    voicing: OverdriveVoicing,
    pre_hp: Biquad,
    pre_mid: Biquad,
    dc_block: Biquad,
    post_shelf: Biquad,
    post_lp: Biquad,
    user_low: Biquad,
    user_mid: Biquad,
    user_lp: Biquad,
    drive_gain: Ramp,
    out_gain: Ramp,
    dry: Ramp,
    wet: Ramp,
    last_eq: [f32; 6],
}

impl VoicedOverdrive {
    fn update_voicing_filters(&mut self) {
        let nyq = 0.45 * self.rate;
        eq::highpass1(&mut self.pre_hp, self.rate, self.voicing.pre_hp_hz.clamp(25.0, nyq.min(1500.0)));
        eq::peaking(
            &mut self.pre_mid,
            self.rate,
            self.voicing.pre_mid_hz.clamp(150.0, nyq),
            self.voicing.pre_mid_db.clamp(-12.0, 12.0),
            self.voicing.pre_mid_q.clamp(0.3, 4.0),
            false,
        );
        eq::highpass1(&mut self.dc_block, self.rate, 20.0);
        eq::first_order_shelf_at(
            &mut self.post_shelf,
            self.voicing.post_low_shelf_hz.clamp(50.0, nyq),
            self.voicing.post_low_shelf_db.clamp(-9.0, 9.0),
            false,
            self.rate,
        );
        eq::lowpass1(&mut self.post_lp, self.rate, self.voicing.post_lp_hz.clamp(1200.0, nyq));
    }

    fn update_user_eq(&mut self, p: &[f32; MAX_PARAMS], force: bool) {
        let cur = [p[params::LOW_HZ], p[params::LOW_GAIN], p[params::MID_HZ], p[params::MID_GAIN], p[params::MID_Q], p[params::LOW_PASS]];
        if !force && cur == self.last_eq {
            return;
        }
        self.last_eq = cur;
        let nyq = 0.45 * self.rate;
        eq::first_order_shelf_at(
            &mut self.user_low,
            finite(p[params::LOW_HZ]).clamp(32.0, nyq.min(2000.0)),
            finite(p[params::LOW_GAIN]).clamp(-12.0, 12.0),
            false,
            self.rate,
        );
        eq::peaking(
            &mut self.user_mid,
            self.rate,
            finite(p[params::MID_HZ]).clamp(100.0, nyq.min(10000.0)),
            finite(p[params::MID_GAIN]).clamp(-12.0, 12.0),
            finite(p[params::MID_Q]).clamp(0.1, 12.0),
            false,
        );
        eq::lowpass1(&mut self.user_lp, self.rate, finite(p[params::LOW_PASS]).clamp(1000.0, nyq));
    }
}

impl Kernel for VoicedOverdrive {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let mut od = VoicedOverdrive {
            rate,
            voicing: OverdriveVoicing::default(),
            pre_hp: Biquad::default(),
            pre_mid: Biquad::default(),
            dc_block: Biquad::default(),
            post_shelf: Biquad::default(),
            post_lp: Biquad::default(),
            user_low: Biquad::default(),
            user_mid: Biquad::default(),
            user_lp: Biquad::default(),
            drive_gain: Ramp::default(),
            out_gain: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            last_eq: [f32::NAN; 6],
        };
        od.update_voicing_filters();
        od
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::Overdrive(v) = voicing {
            self.voicing = v;
            self.update_voicing_filters();
            self.last_eq = [f32::NAN; 6];
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.update_voicing_filters();
        self.update_user_eq(params, true);
        for b in [
            &mut self.pre_hp,
            &mut self.pre_mid,
            &mut self.dc_block,
            &mut self.post_shelf,
            &mut self.post_lp,
            &mut self.user_low,
            &mut self.user_mid,
            &mut self.user_lp,
        ] {
            b.reset();
        }
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let od_norm = finite(params[params::OVERDRIVE]).clamp(0.0, 100.0) / 100.0;
        let drive_db = self.voicing.drive_min_db + od_norm * (self.voicing.drive_max_db - self.voicing.drive_min_db);
        self.drive_gain.to(db_to_lin(drive_db.clamp(0.0, 60.0)), ramp_n, true);
        let out_norm = finite(params[params::OUTPUT]).clamp(0.0, 100.0) / 100.0;
        let trim = db_to_lin(self.voicing.output_trim_db.clamp(-12.0, 12.0));
        self.out_gain.to(0.65 * out_norm * out_norm * trim, ramp_n, true);
        let bal = cross::tempo_balance(finite(params[params::MIX]).clamp(-63.0, 63.0));
        self.dry.to(bal.dry, ramp_n, true);
        self.wet.to(bal.wet, ramp_n, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update_user_eq(params, false);
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let od_norm = finite(params[params::OVERDRIVE]).clamp(0.0, 100.0) / 100.0;
        let drive_db = self.voicing.drive_min_db + od_norm * (self.voicing.drive_max_db - self.voicing.drive_min_db);
        self.drive_gain.to(db_to_lin(drive_db.clamp(0.0, 60.0)), ramp_n, false);
        let out_norm = finite(params[params::OUTPUT]).clamp(0.0, 100.0) / 100.0;
        let trim = db_to_lin(self.voicing.output_trim_db.clamp(-12.0, 12.0));
        self.out_gain.to(0.65 * out_norm * out_norm * trim, ramp_n, false);
        let bal = cross::tempo_balance(finite(params[params::MIX]).clamp(-63.0, 63.0));
        self.dry.to(bal.dry, ramp_n, false);
        self.wet.to(bal.wet, ramp_n, false);

        let edge_norm = finite(params[params::EDGE]).clamp(0.0, 127.0) / 127.0;
        let hardness = self.voicing.clip_hardness * (0.65 + 0.70 * edge_norm);
        let asym = self.voicing.clip_asymmetry;

        for i in 0..BLOCK {
            let in_l = finite(left[i]);
            let in_r = finite(right[i]);
            let mono = 0.5 * (in_l + in_r);

            let g_drive = self.drive_gain.next();
            let g_out = self.out_gain.next();
            let g_dry = self.dry.next();
            let g_wet = self.wet.next();

            let shaped = self.pre_mid.run(0, self.pre_hp.run(0, mono as f32)) as f64;
            let clipped = diode_clip(shaped * g_drive, hardness, asym);
            let toned = self
                .user_lp
                .run(0, self.user_mid.run(0, self.user_low.run(0, self.post_lp.run(0, self.post_shelf.run(0, self.dc_block.run(0, clipped as f32))))))
                as f64;
            let wet = toned * g_out;

            left[i] = (in_l * g_dry + wet * g_wet) as f32;
            right[i] = (in_r * g_dry + wet * g_wet) as f32;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        0.02
    }
}
