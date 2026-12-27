// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data-driven clean stereo combo amp kernel on Amp Chain parameter set 2 (`Clean Combo`).
//!
//! All model voicings (preamp headroom, bright-switch shelf, 4-band tone corners, speaker cabinet
//! resonance/rolloff, and built-in dimensional stereo chorus) are supplied as plain numeric
//! [`CleanComboVoicing`] data loaded from `model.json`.
use crate::eq::{self, Biquad, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp Chain parameter set 2 (`Clean Combo`).
pub mod params {
    pub const PANNING: usize = 0;
    pub const VOLUME: usize = 1;
    pub const DISTORTION: usize = 2;
    pub const BASS: usize = 3;
    pub const MIDDLE: usize = 4;
    pub const TREBLE: usize = 5;
    pub const HIGH_TREBLE: usize = 6;
    pub const SPEAKER: usize = 7;
    pub const SPEAKER_AIR: usize = 8;
    pub const MIC_POSITION: usize = 9;
    pub const CHORUS: usize = 10;
    pub const VIB_SPEED: usize = 11;
    pub const DEPTH: usize = 12;
    pub const OUTPUT: usize = 13;
    pub const COUNT: usize = 14;
}

const MAX_CHORUS_MS: f64 = 20.0;
const RAMP_SECONDS: f64 = 0.005;

/// Plain numeric voicing table for [`VoicedCleanCombo`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CleanComboVoicing {
    /// Preamp input trim in dB (`-12.0..=18.0`).
    pub preamp_gain_db: f64,
    /// Bright-network shelf frequency in Hz (`1000.0..=10000.0`).
    pub bright_hz: f64,
    /// Bright-network shelf boost in dB (`-6.0..=12.0`).
    pub bright_db: f64,
    /// Bass tone shelf frequency in Hz (`60.0..=400.0`).
    pub bass_hz: f64,
    /// Middle tone peaking frequency in Hz (`250.0..=2000.0`).
    pub mid_hz: f64,
    /// Treble tone shelf frequency in Hz (`1200.0..=6000.0`).
    pub treble_hz: f64,
    /// High-treble presence shelf frequency in Hz (`3000.0..=12000.0`).
    pub high_treble_hz: f64,
    /// Cabinet low-cut high-pass frequency in Hz (`40.0..=250.0`).
    pub cab_low_cut_hz: f64,
    /// Cabinet high-cut low-pass frequency in Hz (`2500.0..=14000.0`).
    pub cab_high_cut_hz: f64,
    /// Cabinet midrange resonance frequency in Hz (`80.0..=4000.0`).
    pub cab_resonance_hz: f64,
    /// Cabinet resonance boost/cut in dB (`-6.0..=8.0`).
    pub cab_resonance_db: f64,
    /// Built-in stereo chorus LFO rate in Hz (`0.1..=4.0`).
    pub chorus_rate_hz: f64,
    /// Built-in stereo chorus sweep depth in ms (`0.2..=6.0`).
    pub chorus_depth_ms: f64,
    /// Built-in stereo chorus center delay in ms (`2.0..=12.0`).
    pub chorus_center_ms: f64,
    /// Solid-state distortion stage drive multiplier (`0.5..=6.0`).
    pub clip_drive: f64,
    /// Subtle even-harmonic asymmetry (`0.0..=0.20`).
    pub clip_asymmetry: f64,
}

impl Default for CleanComboVoicing {
    fn default() -> Self {
        Self {
            preamp_gain_db: 0.0,
            bright_hz: 3200.0,
            bright_db: 2.5,
            bass_hz: 150.0,
            mid_hz: 550.0,
            treble_hz: 2400.0,
            high_treble_hz: 6800.0,
            cab_low_cut_hz: 75.0,
            cab_high_cut_hz: 6200.0,
            cab_resonance_hz: 120.0,
            cab_resonance_db: 1.5,
            chorus_rate_hz: 0.6,
            chorus_depth_ms: 2.5,
            chorus_center_ms: 7.0,
            clip_drive: 1.5,
            clip_asymmetry: 0.02,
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

pub struct VoicedCleanCombo {
    rate: f64,
    voicing: CleanComboVoicing,
    len: usize,
    write: usize,
    phase: f64,
    bright: Biquad,
    bass: Biquad,
    mid: Biquad,
    treble: Biquad,
    high_treble: Biquad,
    cab_hp: Biquad,
    cab_res: Biquad,
    cab_lp: Biquad,
    out_gain: Ramp,
    pan_l: Ramp,
    pan_r: Ramp,
    last_eq: [f32; 5],
}

impl VoicedCleanCombo {
    fn update_static_filters(&mut self) {
        let nyq = 0.45 * self.rate;
        eq::first_order_shelf_at(&mut self.bright, self.voicing.bright_hz.clamp(500.0, nyq), self.voicing.bright_db.clamp(-6.0, 12.0), true, self.rate);
        eq::highpass1(&mut self.cab_hp, self.rate, self.voicing.cab_low_cut_hz.clamp(30.0, nyq.min(400.0)));
        eq::peaking(&mut self.cab_res, self.rate, self.voicing.cab_resonance_hz.clamp(60.0, nyq), self.voicing.cab_resonance_db.clamp(-6.0, 8.0), 1.4, false);
        eq::lowpass1(&mut self.cab_lp, self.rate, self.voicing.cab_high_cut_hz.clamp(1200.0, nyq));
    }

    fn update_tone(&mut self, p: &[f32; MAX_PARAMS], force: bool) {
        let cur = [p[params::BASS], p[params::MIDDLE], p[params::TREBLE], p[params::HIGH_TREBLE], p[params::SPEAKER]];
        if !force && cur == self.last_eq {
            return;
        }
        self.last_eq = cur;
        let nyq = 0.45 * self.rate;
        let db = |v: f32, range: f64| ((finite(v).clamp(0.0, 10.0) / 5.0) - 1.0) * range;
        eq::first_order_shelf_at(&mut self.bass, self.voicing.bass_hz.clamp(50.0, nyq), db(p[params::BASS], 10.0), false, self.rate);
        eq::peaking(&mut self.mid, self.rate, self.voicing.mid_hz.clamp(150.0, nyq), db(p[params::MIDDLE], 9.0), 0.75, false);
        eq::first_order_shelf_at(&mut self.treble, self.voicing.treble_hz.clamp(800.0, nyq), db(p[params::TREBLE], 10.0), true, self.rate);
        eq::first_order_shelf_at(&mut self.high_treble, self.voicing.high_treble_hz.clamp(1500.0, nyq), db(p[params::HIGH_TREBLE], 8.0), true, self.rate);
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

impl Kernel for VoicedCleanCombo {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        math::ceil(MAX_CHORUS_MS * 1e-3 * safe_rate(rate)) as usize + 16
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let len = math::ceil(MAX_CHORUS_MS * 1e-3 * rate) as usize + 16;
        let mut amp = VoicedCleanCombo {
            rate,
            voicing: CleanComboVoicing::default(),
            len,
            write: 0,
            phase: 0.0,
            bright: Biquad::default(),
            bass: Biquad::default(),
            mid: Biquad::default(),
            treble: Biquad::default(),
            high_treble: Biquad::default(),
            cab_hp: Biquad::default(),
            cab_res: Biquad::default(),
            cab_lp: Biquad::default(),
            out_gain: Ramp::default(),
            pan_l: Ramp::default(),
            pan_r: Ramp::default(),
            last_eq: [f32::NAN; 5],
        };
        amp.update_static_filters();
        amp
    }

    fn set_voicing(&mut self, voicing: EffectVoicing) {
        if let EffectVoicing::CleanCombo(v) = voicing {
            self.voicing = v;
            self.update_static_filters();
            self.last_eq = [f32::NAN; 5];
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory.fill(0.0);
        self.write = 0;
        self.phase = 0.0;
        self.update_static_filters();
        self.update_tone(params, true);
        for b in
            [&mut self.bright, &mut self.bass, &mut self.mid, &mut self.treble, &mut self.high_treble, &mut self.cab_hp, &mut self.cab_res, &mut self.cab_lp]
        {
            b.reset();
        }
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let vol = finite(params[params::VOLUME]).clamp(0.0, 10.0) / 10.0;
        let out = finite(params[params::OUTPUT]).clamp(0.0, 127.0) / 127.0;
        let pan = finite(params[params::PANNING]).clamp(0.0, 10.0) / 10.0;
        self.out_gain.to(1.8 * vol * out * out, ramp_n, true);
        self.pan_l.to(math::cos(0.5 * PI * pan), ramp_n, true);
        self.pan_r.to(math::sin(0.5 * PI * pan), ramp_n, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        if memory.len() < self.len {
            return;
        }
        self.update_tone(params, false);
        let ramp_n = (math::lround(RAMP_SECONDS * self.rate) as i32).max(1);
        let vol = finite(params[params::VOLUME]).clamp(0.0, 10.0) / 10.0;
        let out = finite(params[params::OUTPUT]).clamp(0.0, 127.0) / 127.0;
        let pan = finite(params[params::PANNING]).clamp(0.0, 10.0) / 10.0;
        self.out_gain.to(1.8 * vol * out * out, ramp_n, false);
        self.pan_l.to(math::cos(0.5 * PI * pan), ramp_n, false);
        self.pan_r.to(math::sin(0.5 * PI * pan), ramp_n, false);

        let preamp = db_to_lin(self.voicing.preamp_gain_db.clamp(-12.0, 18.0));
        let dist_knob = finite(params[params::DISTORTION]).clamp(0.0, 10.0) / 10.0;
        let drive = 1.0 + dist_knob * dist_knob * 12.0 * self.voicing.clip_drive.clamp(0.5, 6.0);
        let drive_comp = 1.0 / math::powf(drive, 0.55);
        let asym = self.voicing.clip_asymmetry.clamp(0.0, 0.20);
        let speaker_on = math::lround(finite(params[params::SPEAKER])) > 0;

        let chorus_mode = math::lround(finite(params[params::CHORUS])).clamp(0, 2);
        let vib_speed = finite(params[params::VIB_SPEED]).clamp(0.0, 10.0) / 10.0;
        let depth_knob = finite(params[params::DEPTH]).clamp(0.0, 10.0) / 10.0;
        let (lfo_hz, depth_ms) = if chorus_mode == 2 {
            // Vibrato mode: faster sine pitch modulation.
            let hz = 2.0 + 6.0 * vib_speed;
            (hz, 2.2 * depth_knob / (hz * 0.5))
        } else {
            (self.voicing.chorus_rate_hz.clamp(0.1, 4.0), self.voicing.chorus_depth_ms.clamp(0.2, 6.0))
        };
        let center_ms = self.voicing.chorus_center_ms.clamp(2.0, 12.0);
        let phase_inc = lfo_hz / self.rate;

        for i in 0..BLOCK {
            let mono = 0.5 * (finite(left[i]) + finite(right[i])) * preamp;
            // Optional distortion stage with clean solid-state headroom at Distortion=0.
            let x = if dist_knob > 1e-4 {
                let driven = mono * drive + asym * mono * mono * drive;
                math::tanh(driven) * drive_comp
            } else {
                math::tanh(mono * 0.85) / 0.85
            };

            let mut xf = self.bright.run(0, x as f32);
            xf = self.bass.run(0, xf);
            xf = self.mid.run(0, xf);
            xf = self.treble.run(0, xf);
            xf = self.high_treble.run(0, xf);
            if speaker_on {
                xf = self.cab_lp.run(0, self.cab_res.run(0, self.cab_hp.run(0, xf)));
            }
            let x = xf as f64;

            memory[self.write] = x as f32;
            let lfo = if chorus_mode == 2 { math::sin(2.0 * PI * self.phase) } else { 1.0 - 2.0 * (2.0 * self.phase - 1.0).abs() };
            self.phase += phase_inc;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }

            let delay_samp = (center_ms + depth_ms * lfo).clamp(0.5, MAX_CHORUS_MS - 1.0) * 1e-3 * self.rate;
            let delayed = self.read_linear(memory, delay_samp);

            self.write += 1;
            if self.write >= self.len {
                self.write = 0;
            }

            let g = self.out_gain.next();
            let pl = self.pan_l.next();
            let pr = self.pan_r.next();

            let (sig_l, sig_r) = match chorus_mode {
                // Iconic JC-120 dimensional stereo: direct on left speaker, modulated on right speaker.
                1 => (x, delayed),
                // Vibrato: modulated signal on both speakers.
                2 => (delayed, delayed),
                // Bypass chorus: dual mono clean speakers.
                _ => (x, x),
            };
            left[i] = (sig_l * g * pl * math::SQRT_2) as f32;
            right[i] = (sig_r * g * pr * math::SQRT_2) as f32;
        }
    }

    fn quiet_seconds(&self) -> f64 {
        0.05
    }
}
