// SPDX-License-Identifier: AGPL-3.0-or-later
//! The neutral Oscairn Amp: compressor, pre-EQ, driven stage, tone/presence,
//! cabinet and delay. The parameter contract is `plugin/src/tables.rs:1045-1074`.
//!
//! This is a new neutral kernel, not the Yamaha `AmpChain`. Its filter and
//! delay constants are the existing Rust AmpChain setting laws
//! (`dsp/src/amp_chain.rs`); the driven stage uses the measured 2x
//! curve and gain law in `dsp/src/overdrive.rs` and `dsp/src/oversample.rs`.
//! All state is inline or in the host-provided `memory` slice.
use crate::eq::{self, Biquad};
use crate::math;
use crate::oversample::{shape, Drive, DRIVE_SLOPE};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp parameter set 1.
pub mod params {
    pub const COMPRESSOR_SUSTAIN: usize = 0;
    pub const DISTORTION: usize = 1;
    pub const DRIVE: usize = 2;
    pub const PRE_EQ: usize = 3;
    pub const TONE: usize = 4;
    pub const PRESENCE: usize = 5;
    pub const SPEAKER: usize = 6;
    pub const DELAY: usize = 7;
    pub const DELAY_CONTROL: usize = 8;
    pub const DELAY_TIME: usize = 9;
    pub const OUTPUT: usize = 10;
    pub const COUNT: usize = 11;
}

const PI32: f64 = math::PI as f32 as f64;
// AmpChain's compressor time constants (`amp_chain.rs`, `compute_words`).
const ATTACK_SECONDS: f64 = 0.0001;
const RELEASE_SECONDS: f64 = 1.487;
// AmpChain's maximum delay allocation and delay-time law (`amp_chain.rs`, `compute_words` and `buffer_samples`).
const MAX_DELAY_SECONDS: f64 = 0.675;
// AmpChain's EQ_A high-frequency table (`amp_chain.rs`).
const TONE_A: [f64; 5] = [1250.0, 500.0, 1500.0, 2300.0, 7000.0];
// AmpChain's EQ_B high-frequency table (`amp_chain.rs`).
const TONE_B: [f64; 5] = [470.0, 470.0, 470.0, 3150.0, 2000.0];
// AmpChain CLEAN's presence law (`amp_chain.rs`, `dist_words`).
const PRESENCE_F2: [f64; 3] = [8500.0, 8500.0, 5000.0];
const PRESENCE_G: [f64; 3] = [-5.5, -7.0, -12.0];

#[derive(Clone, Copy)]
struct Settings {
    sustain: f64,
    distortion: u32,
    drive: f64,
    pre_eq: u32,
    tone: f64,
    presence: f64,
    speaker: u32,
    delay: u32,
    control: f64,
    time: f64,
    level: f64,
}

fn bounded(x: f32, lo: f64, hi: f64) -> f64 {
    if x.is_finite() {
        (x as f64).clamp(lo, hi)
    } else {
        lo
    }
}

fn mode(x: f32, hi: u32) -> u32 {
    math::lround(bounded(x, 0.0, hi as f64)).clamp(0, hi as i64) as u32
}

impl Settings {
    fn from_params(p: &[f32; MAX_PARAMS]) -> Settings {
        Settings {
            sustain: bounded(p[params::COMPRESSOR_SUSTAIN], 0.0, 10.0),
            distortion: mode(p[params::DISTORTION], 2),
            drive: bounded(p[params::DRIVE], 0.0, 10.0),
            pre_eq: mode(p[params::PRE_EQ], 1),
            tone: bounded(p[params::TONE], 0.0, 10.0),
            presence: bounded(p[params::PRESENCE], 0.0, 10.0),
            speaker: mode(p[params::SPEAKER], 2),
            delay: mode(p[params::DELAY], 2),
            control: bounded(p[params::DELAY_CONTROL], 0.0, 127.0),
            time: bounded(p[params::DELAY_TIME], 0.0, 127.0),
            level: bounded(p[params::OUTPUT], 0.0, 127.0),
        }
    }
}

fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        eq::DESIGN_RATE
    }
}

fn buffer_samples(rate: f64) -> usize {
    let rate = safe_rate(rate);
    let need = math::ceil(MAX_DELAY_SECONDS * rate) as usize + 4;
    let mut n = 1usize;
    while n < need {
        n <<= 1;
    }
    n
}

fn tan_k(hz: f64, rate: f64) -> f64 {
    math::tan(PI32 * hz / rate)
}

// The unquantized form of AmpChain's `section` (`amp_chain.rs`).
fn section(fz: f64, qz: f64, g: f64, fp: f64, qp: f64, rate: f64) -> [f64; 5] {
    let kp = tan_k(fp, rate);
    let d = 1.0 + kp / qp + kp * kp;
    let a1 = 2.0 * (kp * kp - 1.0) / d;
    let a2 = (1.0 - kp / qp + kp * kp) / d;
    if fz == 0.0 {
        let k2 = kp * kp / d;
        [k2, 2.0 * k2, k2, a1, a2]
    } else {
        let kz = tan_k(fz, rate);
        [g * (1.0 + kz / qz + kz * kz) / d, g * 2.0 * (kz * kz - 1.0) / d, g * (1.0 - kz / qz + kz * kz) / d, a1, a2]
    }
}

fn set_section(b: &mut Biquad, s: [f64; 5]) {
    b.set(s[0], s[1], s[2], 1.0, s[3], s[4]);
}

fn identity(b: &mut Biquad) {
    b.set(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
}

// AmpChain's output-level polynomial (`amp_chain.rs`, `volume`). Zero is
// handled explicitly by the neutral kernel so Output Level 0 is silent.
fn volume(x: f64) -> f64 {
    let mut v = x * f64::from_bits(0x3ffc_3fc9_3aee_4001) + f64::from_bits(0xbff6_fe98_f123_edfe);
    v = v * x + f64::from_bits(0x3fe4_c527_4a60_2e00);
    v = v * x + f64::from_bits(0xbf55_5735_141b_c800);
    v = v * x + f64::from_bits(0x3f98_6477_92aa_f4f7);
    v *= x;
    v.clamp(0.0, 1.0)
}

// AmpChain's constant-power dry/wet polynomial (`amp_chain.rs`, `cos_level`).
fn cos_level(x: f64) -> f64 {
    let mut v = x * f64::from_bits(0x3fc6_604f_78a5_2480) + f64::from_bits(0x3fb6_fceb_667e_4980);
    v = v * x + f64::from_bits(0xbff4_4e04_40fe_6e71);
    v = v * x + f64::from_bits(0x3f72_2b9b_81e5_4c03);
    v = v * x + 1.0;
    v.clamp(0.0, 1.0)
}

fn tone_hz(tone: f64, pre_eq: u32) -> f64 {
    let v = if pre_eq == 1 { &TONE_B } else { &TONE_A };
    let t = (tone / 10.0).clamp(0.0, 1.0);
    let n = ((t * 4.0) as usize).min(4);
    let m = if n < 4 { n + 1 } else { n };
    let fraction = t * 4.0 - n as f64;
    v[n] * math::powf(v[m] / v[n], fraction)
}

fn presence_law(presence: f64) -> (f64, f64) {
    let p = (presence / 10.0).clamp(0.0, 1.0);
    let x = p + p;
    let i = if x >= 1.0 { 1 } else { 0 };
    let j = i + 1;
    let fraction = x - if x >= 1.0 { 1.0 } else { 0.0 };
    let hz = if x >= 1.0 { PRESENCE_F2[i] * math::powf(PRESENCE_F2[j] / PRESENCE_F2[i], fraction) } else { PRESENCE_F2[i] };
    let gain = (1.0 - fraction) * PRESENCE_G[i] + fraction * PRESENCE_G[j];
    // The reference law is a cut; its magnitude is the neutral presence boost.
    (hz, -gain)
}

fn set_cabinet(cab: &mut [Biquad; 4], speaker: u32, rate: f64) {
    match speaker {
        1 => {
            // Speaker A, AmpChain `amp_chain.rs` `SPEAKER_A`.
            set_section(&mut cab[0], section(0.0, 0.0, 1.0, 5800.0, 0.92, rate));
            set_section(&mut cab[1], section(1430.945, 1.734767, 1.645954, 1770.302, 1.400885, rate));
            eq::highpass1(&mut cab[2], rate, 60.0);
            eq::lowpass1(&mut cab[3], rate, 3350.0);
        }
        2 => {
            // Speaker B, AmpChain `amp_chain.rs` `SPEAKER_B`.
            set_section(&mut cab[0], section(0.0, 0.0, 1.0, 4300.0, 1.1, rate));
            set_section(&mut cab[1], section(828.3597, 0.912838, 1.300046, 876.0021, 0.420153, rate));
            eq::highpass1(&mut cab[2], rate, 105.0);
            eq::lowpass1(&mut cab[3], rate, 7600.0);
        }
        _ => {
            for b in cab {
                identity(b);
            }
        }
    }
}

pub struct OscairnAmp {
    rate: f64,
    envelope: f64,
    drive: [Drive; 2],
    pre_eq: Biquad,
    tone: Biquad,
    presence: Biquad,
    cab: [Biquad; 4],
    line_len: usize,
    write: usize,
    line_sound: isize,
    delay_mode: u32,
    delay_seconds: f64,
    last: [f32; params::COUNT],
}

impl OscairnAmp {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        if (0..params::COUNT).all(|i| p[i] == self.last[i]) {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let s = Settings::from_params(p);
        if s.pre_eq == 0 {
            // Pre-EQ A's bright end is EQ_A's 7000 Hz entry.
            eq::lowpass1(&mut self.pre_eq, self.rate, TONE_A[4]);
        } else {
            // Pre-EQ B reuses AmpChain's mid-band section (`amp_chain.rs`, `SPEAKER_A`).
            set_section(&mut self.pre_eq, section(1430.945, 1.734767, 1.645954, 1770.302, 1.400885, self.rate));
        }
        eq::lowpass1(&mut self.tone, self.rate, tone_hz(s.tone, s.pre_eq));
        let (hz, db) = presence_law(s.presence);
        eq::first_order_shelf_at(&mut self.presence, hz, db, true, self.rate);
        set_cabinet(&mut self.cab, s.speaker, self.rate);
        self.delay_seconds = if s.delay == 0 { 0.0 } else { 0.075 + (s.time / 127.0) * 0.6 };
    }
}

impl OscairnAmp {
    fn store(slot: &mut f32, value: f64, nonzero: &mut isize) {
        *nonzero -= (*slot != 0.0) as isize;
        // The same denormal floor as the existing delay building block.
        *slot = if value.is_finite() && value.abs() >= 1e-12 { value as f32 } else { 0.0 };
        if !slot.is_finite() {
            *slot = 0.0;
        }
        *nonzero += (*slot != 0.0) as isize;
    }

    fn delay(&mut self, s: Settings, input_l: [f32; BLOCK], input_r: [f32; BLOCK], memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let size = self.line_len.min(memory.len() / 2);
        let output_gain = if s.level <= 0.0 { 0.0 } else { volume(s.level / 127.0) };
        if s.delay != self.delay_mode {
            memory.fill(0.0);
            self.write = 0;
            self.line_sound = 0;
            self.delay_mode = s.delay;
        }
        if s.delay == 0 || size < 2 {
            for i in 0..BLOCK {
                left[i] = output_sample(input_l[i] as f64, output_gain);
                right[i] = output_sample(input_r[i] as f64, output_gain);
            }
            return;
        }

        let (lines_l, rest) = memory.split_at_mut(size);
        let lines_r = &mut rest[..size];
        let seconds = 0.075 + (s.time / 127.0) * 0.6;
        let delay_samples = (seconds * self.rate).max(1.0).min((size - 1) as f64);
        let whole = math::floor(delay_samples) as usize;
        let fraction = (delay_samples - whole as f64) as f32;
        let control = s.control / 127.0;
        let dry = cos_level(control * 0.5);
        let wet = cos_level(1.0 - control * 0.5);
        // AmpChain's feedback law (`amp_chain.rs`, `compute_words`), used for both
        // neutral delay modes so Mono Delay also has audible repeats.
        let feedback = math::powf(10.0, -seconds / 0.8);
        let mut write = self.write % size;
        let mut nonzero = self.line_sound;
        for i in 0..BLOCK {
            let read = (write + size - whole) % size;
            let older = (read + size - 1) % size;
            let echo_l = if fraction == 0.0 { lines_l[read] } else { lines_l[read] + fraction * (lines_l[older] - lines_l[read]) };
            let echo_r = if fraction == 0.0 { lines_r[read] } else { lines_r[read] + fraction * (lines_r[older] - lines_r[read]) };
            if s.delay == 2 {
                let input = 0.5 * (input_l[i] as f64 + input_r[i] as f64);
                let echo = 0.5 * (echo_l as f64 + echo_r as f64);
                let value = input + feedback * echo;
                Self::store(&mut lines_l[write], value, &mut nonzero);
                Self::store(&mut lines_r[write], value, &mut nonzero);
            } else {
                Self::store(&mut lines_l[write], input_l[i] as f64 + feedback * echo_r as f64, &mut nonzero);
                Self::store(&mut lines_r[write], input_r[i] as f64 + feedback * echo_l as f64, &mut nonzero);
            }
            write = (write + 1) % size;
            left[i] = output_sample(dry * input_l[i] as f64 + wet * echo_l as f64, output_gain);
            right[i] = output_sample(dry * input_r[i] as f64 + wet * echo_r as f64, output_gain);
        }
        self.write = write;
        self.line_sound = nonzero;
    }

    fn process_samples(&mut self, s: Settings, left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) -> ([f32; BLOCK], [f32; BLOCK]) {
        let attack = 1.0 - math::exp(-1.0 / (ATTACK_SECONDS * self.rate));
        let release = 1.0 - math::exp(-1.0 / (RELEASE_SECONDS * self.rate));
        // The task permits a simple one-pole envelope compressor; sustain is
        // normalized directly over its documented 0..10 range.
        let compression = s.sustain / 10.0;
        let amount = (s.drive / 10.0) as f32;
        // CLEAN.b and CRUNCH.b are the mode gains in AmpChain (`amp_chain.rs`);
        // the 1 + 4 x amount law and normalization are `overdrive.rs:102-107`.
        let mode_gain = match s.distortion {
            1 => 1.45_f32,
            2 => 1.84_f32,
            _ => 1.0_f32,
        };
        let drive_gain = (1.0 + 4.0 * amount) * mode_gain;
        let drive_norm = 1.0 / (drive_gain * DRIVE_SLOPE);
        let mut out_l = [0.0; BLOCK];
        let mut out_r = [0.0; BLOCK];
        for i in 0..BLOCK {
            let l = if left[i].is_finite() { left[i] } else { 0.0 };
            let r = if right[i].is_finite() { right[i] } else { 0.0 };
            let peak = (l.abs() as f64).max(r.abs() as f64);
            let coefficient = if peak > self.envelope { attack } else { release };
            self.envelope += coefficient * (peak - self.envelope);
            let gain = if s.sustain <= 0.0 { 1.0 } else { (1.0 - compression * self.envelope).max(0.0) };
            let mut l = (l as f64 * gain) as f32;
            let mut r = (r as f64 * gain) as f32;
            l = self.pre_eq.run(0, l);
            r = self.pre_eq.run(1, r);
            let driven_l = self.drive[0].run(l, |z| shape(z, amount, drive_gain, drive_norm));
            let driven_r = self.drive[1].run(r, |z| shape(z, amount, drive_gain, drive_norm));
            if s.distortion != 0 && s.drive > 0.0 {
                l = driven_l;
                r = driven_r;
            }
            l = self.tone.run(0, l);
            r = self.tone.run(1, r);
            l = self.presence.run(0, l);
            r = self.presence.run(1, r);
            for ch in 0..2 {
                let x = if ch == 0 { l } else { r };
                let mut y = self.cab[0].run(ch, x);
                y = self.cab[1].run(ch, y);
                y = self.cab[2].run(ch, y);
                y = self.cab[3].run(ch, y);
                if ch == 0 {
                    out_l[i] = y;
                } else {
                    out_r[i] = y;
                }
            }
        }
        (out_l, out_r)
    }
}

fn output_sample(x: f64, gain: f64) -> f32 {
    if gain == 0.0 {
        return 0.0;
    }
    let y = x * gain;
    if !y.is_finite() {
        return 0.0;
    }
    // AmpChain clips its final output to this range (`amp_chain.rs`).
    y.clamp(-1.0, 1.0) as f32
}

impl Kernel for OscairnAmp {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * buffer_samples(rate)
    }

    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        OscairnAmp {
            rate,
            envelope: 0.0,
            drive: [Drive::new(), Drive::new()],
            pre_eq: Biquad::default(),
            tone: Biquad::default(),
            presence: Biquad::default(),
            cab: [Biquad::default(); 4],
            line_len: buffer_samples(rate),
            write: 0,
            line_sound: 0,
            delay_mode: 0,
            delay_seconds: 0.0,
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory.fill(0.0);
        self.envelope = 0.0;
        self.drive = [Drive::new(), Drive::new()];
        self.pre_eq.reset();
        self.tone.reset();
        self.presence.reset();
        for b in &mut self.cab {
            b.reset();
        }
        self.write = 0;
        self.line_sound = 0;
        self.delay_mode = 0;
        self.delay_seconds = 0.0;
        self.last = [f32::NAN; params::COUNT];
        self.update(p);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let s = Settings::from_params(p);
        self.update(p);
        let (processed_l, processed_r) = self.process_samples(s, left, right);
        self.delay(s, processed_l, processed_r, memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.delay_seconds + 0.1
    }

    fn at_rest(&self) -> bool {
        // The envelope rest floor is the existing compressor's REST_LEVEL (`comp.rs:30`).
        self.line_sound == 0 && self.envelope < 1e-7
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[params::COMPRESSOR_SUSTAIN] = 1.8;
        p[params::DISTORTION] = 1.0;
        p[params::DRIVE] = 1.8;
        p[params::PRE_EQ] = 0.0;
        p[params::TONE] = 1.5;
        p[params::PRESENCE] = 5.0;
        p[params::SPEAKER] = 1.0;
        p[params::DELAY] = 1.0;
        p[params::DELAY_CONTROL] = 40.0;
        p[params::DELAY_TIME] = 48.0;
        p[params::OUTPUT] = 109.0;
        p
    }

    fn isolated() -> [f32; MAX_PARAMS] {
        let mut p = defaults();
        p[params::COMPRESSOR_SUSTAIN] = 0.0;
        p[params::DRIVE] = 0.0;
        p[params::PRE_EQ] = 0.0;
        p[params::TONE] = 10.0;
        p[params::PRESENCE] = 0.0;
        p[params::SPEAKER] = 0.0;
        p[params::DELAY] = 0.0;
        p[params::OUTPUT] = 127.0;
        p
    }

    fn zero(_: usize) -> f32 {
        0.0
    }

    fn sine(i: usize) -> f32 {
        0.25 * (i as f32 * 0.013).sin()
    }

    fn high_sine(i: usize) -> f32 {
        0.25 * (i as f32).sin()
    }

    fn impulse(i: usize) -> f32 {
        if i == 0 {
            1.0
        } else {
            0.0
        }
    }

    fn render_with(rate: f64, p: &[f32; MAX_PARAMS], frames: usize, signal: fn(usize) -> f32) -> (Vec<f32>, Vec<f32>) {
        let mut kernel = OscairnAmp::new(rate);
        let mut memory = vec![0.0; OscairnAmp::memory(rate)];
        kernel.initialize(p, &mut memory);
        let (mut out_l, mut out_r) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        for at in (0..frames).step_by(BLOCK) {
            let n = (frames - at).min(BLOCK);
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            for j in 0..n {
                l[j] = signal(at + j);
                r[j] = 0.5 * signal(at + j);
            }
            kernel.process(p, 120.0, &mut memory, &mut l, &mut r);
            out_l.extend_from_slice(&l[..n]);
            out_r.extend_from_slice(&r[..n]);
        }
        (out_l, out_r)
    }

    fn render(rate: f64, p: &[f32; MAX_PARAMS], frames: usize) -> (Vec<f32>, Vec<f32>) {
        render_with(rate, p, frames, sine)
    }

    fn assert_finite(l: &[f32], r: &[f32]) {
        assert!(l.iter().chain(r).all(|x| x.is_finite()));
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64) * v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }

    fn different(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).any(|(&x, &y)| (x - y).abs() > 1e-4)
    }

    #[test]
    fn finite_and_silent_at_44100_48000_and_96000() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let p = defaults();
            let (l, r) = render(rate, &p, 256);
            assert_finite(&l, &r);
            let (l, r) = render_with(rate, &p, 256, zero);
            assert!(l.iter().chain(&r).all(|&x| x == 0.0), "silent input was not silent at {rate}");
            let (l, r) = render_with(rate, &p, 0, zero);
            assert!(l.is_empty() && r.is_empty());
        }
    }

    #[test]
    fn distortion_off_clean_and_crunch_have_different_waveshape_and_gain() {
        let mut p = isolated();
        p[params::DRIVE] = 5.0;
        let mut off = p;
        off[params::DISTORTION] = 0.0;
        let mut clean = p;
        clean[params::DISTORTION] = 1.0;
        let mut crunch = p;
        crunch[params::DISTORTION] = 2.0;
        let (off_l, _) = render(48000.0, &off, 512);
        let (clean_l, _) = render(48000.0, &clean, 512);
        let (crunch_l, _) = render(48000.0, &crunch, 512);
        assert!(different(&off_l, &clean_l), "Clean did not drive the signal");
        assert!(different(&off_l, &crunch_l), "Crunch did not drive the signal");
        assert!(different(&clean_l, &crunch_l), "Clean and Crunch are identical");
        assert!((rms(&clean_l) - rms(&crunch_l)).abs() > 1e-5, "Clean and Crunch have the same gain");
    }

    #[test]
    fn speaker_modes_roll_off_high_frequencies() {
        let mut p = isolated();
        let mut levels = [0.0; 3];
        for speaker in 0..=2 {
            p[params::SPEAKER] = speaker as f32;
            let (l, r) = render_with(48000.0, &p, 2048, high_sine);
            assert_finite(&l, &r);
            levels[speaker as usize] = rms(&l);
        }
        assert!(levels[1] < levels[0] * 0.95, "Speaker A did not roll off HF: {:?}", levels);
        assert!(levels[2] < levels[0] * 0.95, "Speaker B did not roll off HF: {:?}", levels);
        assert!((levels[1] - levels[2]).abs() > 1e-5, "Speaker A and B are identical: {:?}", levels);
    }

    #[test]
    fn stereo_and_mono_delays_have_repeats_after_the_release() {
        let mut p = isolated();
        p[params::DELAY_CONTROL] = 127.0;
        p[params::DELAY_TIME] = 0.0;
        let mut echo_energy = [0.0; 3];
        for delay in 0..=2 {
            p[params::DELAY] = delay as f32;
            let (l, r) = render_with(48000.0, &p, 12000, impulse);
            assert_finite(&l, &r);
            let start = (0.075 * 48000.0) as usize + 100;
            echo_energy[delay as usize] = l[start..].iter().map(|&x| (x as f64) * x as f64).sum();
        }
        assert!(echo_energy[0] < 1e-10, "Delay Off left an echo: {:?}", echo_energy);
        assert!(echo_energy[1] > 1e-6, "Stereo Echo A has no delayed repeat: {:?}", echo_energy);
        assert!(echo_energy[2] > 1e-6, "Mono Delay A has no delayed repeat: {:?}", echo_energy);
    }

    #[test]
    fn output_level_zero_is_silent() {
        let mut p = isolated();
        p[params::OUTPUT] = 0.0;
        let (l, r) = render(48000.0, &p, 256);
        assert!(l.iter().chain(&r).all(|&x| x == 0.0));
    }

    #[test]
    fn parameter_extremes_and_short_memory_stay_finite() {
        let endpoints = [
            (params::COMPRESSOR_SUSTAIN, 0.0, 10.0),
            (params::DISTORTION, 0.0, 2.0),
            (params::DRIVE, 0.0, 10.0),
            (params::PRE_EQ, 0.0, 1.0),
            (params::TONE, 0.0, 10.0),
            (params::PRESENCE, 0.0, 10.0),
            (params::SPEAKER, 0.0, 2.0),
            (params::DELAY, 0.0, 2.0),
            (params::DELAY_CONTROL, 0.0, 127.0),
            (params::DELAY_TIME, 0.0, 127.0),
            (params::OUTPUT, 0.0, 127.0),
        ];
        for rate in [44100.0, 48000.0, 96000.0] {
            for (index, lo, hi) in endpoints {
                for value in [lo, hi, lo - 100.0, hi + 100.0] {
                    let mut p = defaults();
                    p[index] = value as f32;
                    let (l, r) = render(rate, &p, 64);
                    assert_finite(&l, &r);
                }
            }
        }
        let p = defaults();
        let mut kernel = OscairnAmp::new(48000.0);
        let mut memory = [];
        kernel.initialize(&p, &mut memory);
        let (mut l, mut r) = ([0.5; BLOCK], [-0.5; BLOCK]);
        kernel.process(&p, 120.0, &mut memory, &mut l, &mut r);
        assert_finite(&l, &r);
    }
}
