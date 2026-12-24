// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's full measured Multi FX (Amp parameter set 19): the whole pedal board of which
//! `amp_chain.rs` has the parts its first presets needed. A compressor, a wah pedal, a phaser, one of seven
//! distortions with a pre-EQ, a speaker, and a delay, echo or chorus, all on the sum of the two sides.
//!
//! The stages the two share, and the distortions, pre-EQs and speakers of `stereo_preamp.rs`, are the same code.
use crate::amp_chain::{self as chain, clip, cos_level, soft, volume, Detector, State, INSERTION_LEVEL, NUM_WORDS};
use crate::eq::DESIGN_RATE;
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::mono_amp::{ramp_frames, step};
use crate::sections::{bilinear, first_order, joined, moved, scaled, Cascade, Section, UNITY};
use crate::stereo_preamp::{DIST, DISTORTIONS, PRE_EQ, PRE_EQS, SPEAKER, SPEAKERS};
use crate::{Kernel, BLOCK, MAX_PARAMS};
use core::f64::consts::FRAC_1_SQRT_2;

/// Parameter indices within Amp parameter set 19.
pub mod params {
    pub const SUSTAIN: usize = 0;
    pub const WAH: usize = 1;
    pub const PEDAL: usize = 2;
    pub const PHASER: usize = 3;
    pub const PHASER_SPEED: usize = 4;
    pub const DISTORTION: usize = 5;
    pub const DRIVE: usize = 6;
    pub const PRE_EQ: usize = 7;
    pub const TONE: usize = 8;
    pub const PRESENCE: usize = 9;
    pub const SPEAKER: usize = 10;
    pub const DELAY: usize = 11;
    pub const DELAY_CONTROL: usize = 12;
    pub const DELAY_TIME: usize = 13;
    pub const OUTPUT: usize = 14;
    pub const COUNT: usize = 15;
}
use params as P;

/// The wah pedal: its place, the resonance (Hz, Q) and the gain.
const PEDAL: [f64; 7] = [0.0, 15.748, 31.496, 47.244, 62.992, 81.102, 100.0];
const WAH_HZ: [f64; 7] = [411.03, 534.50, 683.44, 868.12, 1143.21, 1549.17, 2133.55];
const WAH_Q: [f64; 7] = [10.704, 8.990, 7.415, 6.035, 4.692, 3.515, 2.574];
const WAH_GAIN: [f64; 7] = [0.01180, 0.01991, 0.03245, 0.05208, 0.08945, 0.16118, 0.29481];

/// The two phasers: the sweep's ends (Hz) and how far apart the corners of the four all-passes are. The corner goes
/// down for the first part of the cycle; to this power it moves evenly.
const PHASERS: [[f64; 3]; 2] = [[211.0, 3100.0, 1.0], [125.0, 2060.0, 2.24]];
const PHASER_LEVEL: f64 = 0.6;
const PHASER_FALL: f64 = 0.44;
const PHASER_BEND: f64 = 0.35;

/// What the Delay switch picks.
#[derive(Clone, Copy, PartialEq)]
enum Echo {
    Off,
    Delay,
    Echo1,
    Echo2,
    Chorus,
    DelayChorus,
}
const ECHOES: [Echo; 6] = [Echo::Off, Echo::Delay, Echo::Echo1, Echo::Echo2, Echo::Chorus, Echo::DelayChorus];

/// The chorus's sweep (seconds) and the delay chorus's, over its delay, and that one's speed.
const CHORUS: [f64; 2] = [0.005, 0.015];
const DELAY_CHORUS: [f64; 2] = [0.0, 0.01];
const DELAY_CHORUS_HZ: f64 = 0.3522;
const DELAY_SECONDS: [f64; 2] = [0.075, 0.675];
const LONGEST: f64 = 0.7;

/// The Multi FX as an insertion.
pub type YamahaMultiFx = MultiFx<false>;
/// The Multi FX on the Variation bus. Measured: the reference works at 0.4398 of the insertion's level there (the Classic
/// Compressor's 0.62194, and a further 3 dB into the summed sides); its output is the insertion's.
pub type YamahaMultiFxVariation = MultiFx<true>;

/// The Multi FX; `VARIATION` picks the level it works at.
pub struct MultiFx<const VARIATION: bool> {
    rate: f64,
    line_len: usize,
    s: State,
    detector: Detector,
    cur: [f64; NUM_WORDS],
    tgt: [f64; NUM_WORDS],
    settled: bool,
    first: bool,
    still: bool,
    wah: Cascade<2>,
    phaser: usize,
    phaser_dry: Ramp,
    phaser_wet: Ramp,
    phase: f64,
    turn: f64,
    all_pass: [f64; 4],
    echo: Echo,
    at: usize,
    /// Seconds, and where they are going.
    delay: f64,
    delay_to: f64,
    sweep_phase: f64,
    sweep_turn: f64,
    feedback: f64,
    dry: [Ramp; 2],
    wet: [Ramp; 2],
    loop_low: [f64; 2],
    loop_high: f64,
    out: Ramp,
    last: [f32; P::COUNT],
}

fn wah(pedal: f64, rate: f64) -> [Section; 2] {
    let at = |table: &[f64; 7]| math::exp(interp(&PEDAL, &table.map(math::ln), pedal));
    let (hz, q) = (at(&WAH_HZ), at(&WAH_Q));
    let w = DESIGN_RATE / PI / hz;
    // The resonance, and what the circuit around it takes from the lows.
    let [.., a1, a2] = bilinear([1.0, 0.0, 0.0], [1.0, w / q, w * w]);
    let peak = [at(&WAH_GAIN), 0.0, 0.0, a1, a2];
    let low = first_order(7.93, 159.219);
    let zero = zero_at(299.915);
    [moved(joined(scaled(low, 1.0 / low[0]), zero), rate), moved(peak, rate)]
}

/// One zero, and a first coefficient of 1.
fn zero_at(hz: f64) -> Section {
    let k = math::tan(PI * hz / DESIGN_RATE);
    [1.0, -(1.0 - k) / (1.0 + k), 0.0, 0.0, 0.0]
}

/// 0 up to 1 and back, `up` being the part of the cycle it rises for.
fn triangle(phase: f64, up: f64) -> f64 {
    if phase < up {
        phase / up
    } else {
        (1.0 - phase) / (1.0 - up)
    }
}

impl<const VARIATION: bool> MultiFx<VARIATION> {
    const LEVEL: f64 = if VARIATION { INSERTION_LEVEL * 0.621_94 * FRAC_1_SQRT_2 } else { INSERTION_LEVEL };

    fn line_len(rate: f64) -> usize {
        (math::ceil(LONGEST * rate) as usize + 4).next_power_of_two()
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        if self.last[..] == params[..P::COUNT] {
            return;
        }
        self.last.copy_from_slice(&params[..P::COUNT]);
        let p = self.last;
        let (rate, n, now) = (self.rate, ramp_frames(self.rate), self.first);
        let get = |i: usize, lo: f64, hi: f64| (p[i] as f64).clamp(lo, hi);
        let tenths = |i: usize| math::lround(10.0 * get(i, 0.0, 10.0)) as i32;

        let mut w = [0i32; NUM_WORDS];
        chain::comp_words(&mut w, tenths(P::SUSTAIN), 0.0001_f32 as f64, 1.487_f32 as f64, rate);
        if let Some(k) = step(&p, P::DISTORTION, DISTORTIONS).checked_sub(1) {
            chain::dist_words(&mut w, DIST[k], tenths(P::DRIVE), tenths(P::PRESENCE), rate);
        }
        chain::eq_words(&mut w, PRE_EQ[step(&p, P::PRE_EQ, PRE_EQS - 1)], tenths(P::TONE), rate);
        chain::speaker_words(&mut w, step(&p, P::SPEAKER, SPEAKERS).checked_sub(1).map(|i| &SPEAKER[i]), rate);
        self.tgt = w.map(|w| w as f64 / 32768.0);

        let on = step(&p, P::WAH, 1) == 1;
        self.wah.set(if on { wah(get(P::PEDAL, 0.0, 100.0), rate) } else { [UNITY; 2] }, false, now);

        let phaser = step(&p, P::PHASER, 2);
        self.phaser = phaser.max(1) - 1;
        self.phaser_dry.to(if phaser == 0 { 1.0 } else { PHASER_LEVEL }, n, now);
        self.phaser_wet.to(if phaser == 0 { 0.0 } else { PHASER_LEVEL }, n, now);
        self.turn = get(P::PHASER_SPEED, 0.05, 20.0) / rate;

        let at = step(&p, P::DELAY, 2 * (ECHOES.len() - 1));
        let (echo, stereo) = if at < ECHOES.len() { (ECHOES[at], false) } else { (ECHOES[at + 1 - ECHOES.len()], true) };
        let control = get(P::DELAY_CONTROL, 0.0, 127.0) / 127.0;
        let seconds = DELAY_SECONDS[0] + get(P::DELAY_TIME, 0.0, 127.0) / 127.0 * (DELAY_SECONDS[1] - DELAY_SECONDS[0]);
        let (mut dry, mut wet) = ([cos_level(0.5 * control); 2], [cos_level(1.0 - 0.5 * control); 2]);
        self.feedback = 0.0;
        self.sweep_turn = 0.0;
        self.delay_to = seconds;
        match echo {
            Echo::Off => (dry, wet) = ([1.0; 2], [0.0; 2]),
            Echo::Delay => {}
            Echo::Echo1 => self.feedback = 0.5 * math::powf(10.0, -seconds / 0.8),
            Echo::Echo2 => self.feedback = 0.5 * math::powf(10.0, -seconds / 2.4),
            Echo::Chorus => {
                (dry, wet) = if stereo { ([0.8165, 0.5774], [0.5774, 0.8165]) } else { ([FRAC_1_SQRT_2; 2], [FRAC_1_SQRT_2; 2]) };
                self.delay_to = 0.0;
                self.sweep_turn = (0.05 + 0.26 * control + 0.394 * control * control) / rate;
            }
            Echo::DelayChorus => self.sweep_turn = DELAY_CHORUS_HZ / rate,
        }
        if stereo {
            wet[1] = -wet[1];
        }
        if now || (self.echo == Echo::Off) != (echo == Echo::Off) || self.delay_to == 0.0 {
            self.delay = self.delay_to;
        }
        self.echo = echo;
        for ch in 0..2 {
            self.dry[ch].to(dry[ch], n, now);
            self.wet[ch].to(0.5 * wet[ch], n, now);
        }
        self.out.to(volume(get(P::OUTPUT, 0.0, 127.0) / 127.0), n, now);
        if self.first {
            self.cur = self.tgt;
            self.first = false;
        }
        self.settled = false;
    }

    fn glide(&mut self) {
        let per = DESIGN_RATE / self.rate;
        let (common, fast) = ((chain::P_NEG_9 * per).min(1.0), (0.21875 * per).min(1.0));
        self.settled = true;
        for k in 0..NUM_WORDS {
            for _ in 0..BLOCK {
                let d = self.tgt[k] - self.cur[k];
                if d.abs() <= 1e-8 {
                    self.cur[k] = self.tgt[k];
                    break;
                }
                self.cur[k] += d * if chain::speaker_rate(k) { fast } else { common };
            }
            self.settled &= self.cur[k] == self.tgt[k];
        }
    }

    fn phased(&mut self, x: f64) -> f64 {
        let [low, high, apart] = PHASERS[self.phaser];
        let sweep = 1.0 - triangle(self.phase, PHASER_FALL);
        self.phase += self.turn;
        self.phase -= math::floor(self.phase);
        let (dry, wet) = (self.phaser_dry.next(), self.phaser_wet.next());
        if wet == 0.0 {
            return dry * x;
        }
        let [low, high] = [low, high].map(|hz| math::powf(hz, PHASER_BEND));
        let mut hz = math::powf(low + (high - low) * sweep, 1.0 / PHASER_BEND) * math::powf(apart, -1.5);
        let mut y = x;
        for z in &mut self.all_pass {
            let k = math::tan(PI * hz / self.rate);
            let a = (k - 1.0) / (k + 1.0);
            let v = a * y + *z;
            *z = y - a * v;
            y = v;
            hz *= apart;
        }
        dry * x + wet * y
    }

    fn echoed(&mut self, x: f64, line: &mut [f32]) -> f64 {
        let mask = self.line_len - 1;
        self.at = (self.at + mask) & mask;
        self.delay += (self.delay_to - self.delay) * (10.0 / self.rate);
        if (self.delay_to - self.delay).abs() * self.rate < 0.01 {
            self.delay = self.delay_to;
        }
        let [from, to] = match self.echo {
            Echo::Chorus => CHORUS,
            Echo::DelayChorus => DELAY_CHORUS,
            _ => [0.0; 2],
        };
        let seconds = self.delay + from + (to - from) * triangle(self.sweep_phase, 0.5);
        self.sweep_phase += self.sweep_turn;
        self.sweep_phase -= math::floor(self.sweep_phase);
        let frames = seconds * self.rate;
        let read = |k: usize| line[(self.at + k) & mask] as f64;
        if self.sweep_turn > 0.0 {
            // A swept delay reads the mean of two places a frame apart, and leaves the loop out.
            let frames = frames + 0.6;
            let k = frames as usize;
            let f = frames - k as f64;
            let tap = (1.0 - f) * read(k) + read(k + 1) + f * read(k + 2);
            line[self.at] = soft(2.0 * x) as f32;
            return 0.25 * tap;
        }
        let tap = read(math::ceil(frames + 0.499) as usize);
        // Every turn of the loop loses some lows and highs.
        let k = math::tan(PI * 5000.0 / self.rate);
        let low = (k * (self.loop_low[0] + tap) + (1.0 - k) * self.loop_low[1]) / (1.0 + k);
        self.loop_low = [tap, low];
        let high = self.loop_high + 2.0 * math::sin(PI * 100.0 / self.rate) * (low - self.loop_high);
        let back = clip(0.5 * (low - 0.5 * (self.loop_high + high)));
        self.loop_high = high;
        line[self.at] = soft(2.0 * (x + self.feedback * back)) as f32;
        0.5 * low
    }
}

impl<const VARIATION: bool> Kernel for MultiFx<VARIATION> {
    const PARAMS: usize = P::COUNT;

    fn memory(rate: f64) -> usize {
        Self::line_len(rate)
    }

    fn new(rate: f64) -> Self {
        MultiFx {
            rate,
            line_len: Self::line_len(rate),
            s: State::default(),
            detector: Detector::new(),
            cur: [0.0; NUM_WORDS],
            tgt: [0.0; NUM_WORDS],
            settled: false,
            first: true,
            still: false,
            wah: Cascade::new(rate),
            phaser: 0,
            phaser_dry: Ramp::default(),
            phaser_wet: Ramp::default(),
            phase: 0.0,
            turn: 0.0,
            all_pass: [0.0; 4],
            echo: Echo::Off,
            at: 0,
            delay: 0.0,
            delay_to: 0.0,
            sweep_phase: 0.0,
            sweep_turn: 0.0,
            feedback: 0.0,
            dry: [Ramp::default(); 2],
            wet: [Ramp::default(); 2],
            loop_low: [0.0; 2],
            loop_high: 0.0,
            out: Ramp::default(),
            last: [f32::NAN; P::COUNT],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..self.line_len].fill(0.0);
        *self = Self::new(self.rate);
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        let was_off = self.echo == Echo::Off;
        self.update(params);
        if was_off && self.echo != Echo::Off {
            // The line still holds what it did when the delay was switched off.
            memory[..self.line_len].fill(0.0);
            self.loop_low = [0.0; 2];
            self.loop_high = 0.0;
        }
        if !self.settled {
            self.glide();
        }
        self.detector.prepare(&self.cur);
        let silent = left.iter().chain(right.iter()).all(|&x| x == 0.0);
        let was = self.s;
        let mix = self.cur[chain::CMP_MIX];
        let mut a = [0.0f64; BLOCK];
        let mut b = [0.0f64; BLOCK];
        for i in 0..BLOCK {
            let x = clip(0.25 * Self::LEVEL * (left[i] as f64 + right[i] as f64));
            let mut y = 0.5 * x;
            if mix != 0.0 {
                y += mix * (x - self.detector.detect(&self.cur, &mut self.s, x));
            }
            self.wah.step();
            let y = self.wah.run(0, clip(0.25 * y));
            a[i] = clip(self.phased(y));
        }
        chain::distort(&self.cur, &mut self.s, &a, &mut b);
        for i in 0..BLOCK {
            let wet = if self.echo == Echo::Off { 0.0 } else { self.echoed(b[i], memory) };
            // The chain's level at Output 127, and back up to the plugin's.
            let gain = 16.0 * 0.7937005 * self.out.next();
            let mut side = |ch: usize| (clip(gain * (self.dry[ch].next() * b[i] + self.wet[ch].next() * wet)) / Self::LEVEL).clamp(-1.0, 1.0) as f32;
            left[i] = side(0);
            right[i] = side(1);
        }
        self.still = silent && self.detector.still_after(&self.s, &was);
    }

    fn quiet_seconds(&self) -> f64 {
        LONGEST + 0.1
    }

    fn at_rest(&self) -> bool {
        self.settled && self.still
    }
}
