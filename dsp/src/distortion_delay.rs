// SPDX-License-Identifier: AGPL-3.0-or-later
//! Compressor, distortion and delay in one: both inputs summed go through a limiter, one of five drives, a speaker and
//! a presence control, then into one echo line that each side hears at its own time. The Yamaha Comp Distortion Delay
//! model and the neutral `Oscairn` one are one kernel with a [`Voice`] each; the neutral one's drive is the Amp
//! Simulator type's.
//!
//! The Yamaha model's laws were read off the reference's own responses
//! (`data/measurements/filter-mod-distortion/README.md`).
use crate::amp_simulator::{flat_presence, Oscairn, Simulator, DEVICES, SPEAKERS};
use crate::cross::{damping_coefficient, feedback_gain, ms_line_seconds, tempo_balance, MAX_LINE_MS};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::mono_amp::ramp_frames;
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::oscairn_delay::Tap;
use crate::sections::{moved, scaled, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// The parameters, in order.
pub mod params {
    pub const OVERDRIVE: usize = 0;
    pub const DEVICE: usize = 1;
    pub const SPEAKER: usize = 2;
    pub const PRESENCE: usize = 3;
    pub const OUTPUT: usize = 4;
    pub const COMPRESS: usize = 5;
    pub const DELAY_L: usize = 6;
    pub const DELAY_R: usize = 7;
    pub const FEEDBACK_TIME: usize = 8;
    pub const FEEDBACK: usize = 9;
    pub const DAMPING: usize = 10;
    pub const DELAY_MIX: usize = 11;
    pub const MIX: usize = 12;
    pub const COUNT: usize = 13;
}
use params as P;

/// How fast a changed delay time slides to its new value (s).
const GLIDE_S: f64 = 0.05;

/// The compressor in front of the drive.
pub struct Comp {
    /// What Compress is short of the level it acts at (dB).
    offset: f64,
    /// How much of what lies over the threshold is taken off, in dB per dB.
    slope: f64,
    /// The level's smoothing (s), rising and falling, and how often it is done.
    attack: f64,
    release: f64,
    stages: usize,
}

/// What the two models differ in: the drive and the compressor.
pub trait Voice: Simulator {
    const COMP: Comp;
}
impl Voice for Oscairn {
    const COMP: Comp = Comp { offset: 0.0, slope: 0.75, attack: 0.005, release: 0.12, stages: 1 };
}
impl Voice for Yamaha {
    const COMP: Comp = Comp { offset: 7.81, slope: 1.0, attack: 0.04104, release: 0.09456, stages: 2 };
}

/// The Overdrive settings measured, in percent, and the drives' gains there for a quiet sound.
const OVERDRIVE: [f64; 30] =
    [0., 1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 12., 15., 20., 25., 30., 35., 40., 45., 50., 55., 60., 65., 70., 75., 80., 85., 90., 95., 100.];
#[rustfmt::skip]
const GAIN: [[f64; 30]; 4] = [
    [0.79483, 0.77805, 0.76529, 0.77645, 0.79056, 0.78678, 0.79013, 0.89419, 1.04322, 1.20467, 1.37854, 1.76354, 2.48387, 4.09839, 6.35872, 9.45114, 13.6116, 19.1258, 26.3166, 35.5938, 47.4416, 62.4064, 81.1958, 104.579, 133.511, 169.095, 212.581, 265.489, 329.529, 406.676],
    [0.35054, 0.32003, 0.34267, 0.3496, 0.34609, 0.33878, 0.39436, 0.47105, 0.55868, 0.64632, 0.75587, 0.98591, 1.43505, 2.45378, 3.96537, 6.09041, 9.04762, 13.0778, 18.4772, 25.627, 34.9668, 47.0573, 62.5748, 82.3086, 107.212, 138.427, 177.287, 225.354, 284.432, 356.557],
    [0.07875, 0.07873, 0.07862, 0.07869, 0.07875, 0.09843, 0.11812, 0.14765, 0.17718, 0.21656, 0.25593, 0.35437, 0.55124, 1.02374, 1.78169, 2.92355, 4.61664, 7.05781, 10.5226, 15.3456, 21.9691, 30.9531, 42.9933, 58.988, 80.0123, 107.415, 142.791, 188.076, 245.404, 317.076],
    [0.3739, 0.34136, 0.3655, 0.3729, 0.36915, 0.36135, 0.42063, 0.50242, 0.5959, 0.68937, 0.80621, 1.05156, 1.53057, 2.62499, 4.24177, 6.51411, 9.708, 14.0295, 19.8154, 27.6924, 37.7647, 50.7948, 67.4863, 88.6735, 115.35, 148.697, 190.077, 241.077, 303.506, 379.393],
];
const TRANSISTOR: usize = 0;
const TUBE: usize = 1;
const FUZZ: usize = 4;
/// Distortion 2 has Distortion 1's gains, this many times.
const DISTORTION_2: f64 = 21.878;
/// The lowest settings hold the level into the curve back and make it up behind it: by how much, at 0, 1, 2.. percent.
const HELD: [[f64; 8]; DEVICES] = [
    [6.0, 3.292, 2.396, 1.864, 1.501, 1.235, 1.04, 1.0],
    [4.0, 3.24, 2.23, 1.677, 1.314, 1.065, 1.0, 1.0],
    [1.41, 1.357, 1.26, 1.163, 1.085, 1.008, 1.0, 1.0],
    [2.185, 1.904, 1.586, 1.27, 1.0, 1.0, 1.0, 1.0],
    [4.0, 3.24, 2.23, 1.677, 1.314, 1.065, 1.0, 1.0],
];
/// The curves' knee, and how far the square of the sound is added to it and up to what level: the unevenness.
const KNEE: [f64; DEVICES] = [1.5235, 0.6055, 0.48254, 1.205, 1.197];
const SQUARE: [f64; DEVICES] = [0.0, 0.3735, 0.04302, 0.01723, 10.45];
const LIMIT: [(f64, f64); DEVICES] = [(0.75, 0.75), (0.894, 0.894), (3.321, 3.321), (8.291, 8.291), (0.4763, 0.42795)];
/// The pole of the high-pass that takes the square's DC out, at 44.1 kHz.
const DC_POLE: f64 = 0.99609;

/// Roots in z at 44.1 kHz as a section's coefficients: two real ones, or a pair.
const fn real(a: f64, b: f64) -> [f64; 2] {
    [-(a + b), a * b]
}
const fn pair(re: f64, im: f64) -> [f64; 2] {
    [-2.0 * re, re * re + im * im]
}
const fn section(zeros: [f64; 2], poles: [f64; 2]) -> Section {
    [1.0, zeros[0], zeros[1], poles[0], poles[1]]
}

/// Each drive's filters in front of its curve and behind it.
const BEFORE: [[Section; 2]; DEVICES] = [
    [section(real(1.0, -1.0), pair(-0.0811, 0.406)), section(real(-1.0, 0.0), real(0.97749, 0.0))],
    [section(real(1.0, 1.0), real(0.97415, 0.97795)), section(real(-1.0, -1.0), pair(0.0853, 0.4057))],
    [section(real(1.0, 1.0), pair(0.93445, 0.08894)), section(real(-1.0, 0.0), real(0.98444, 0.0))],
    [section(real(1.0, -1.0), real(0.91402, 0.98367)), section(real(0.43441, 0.99204), real(0.0731, 0.6788))],
    [section(real(1.0, -1.0), real(0.98444, 0.0018)), UNITY],
];
const BEHIND: [[Section; 2]; DEVICES] = [
    [section(real(0.97781, 0.4467), real(0.98228, 0.35)), UNITY],
    [section(real(-1.0, 0.97976), real(0.99486, 0.0731)), UNITY],
    [section(real(0.972, 0.2822), real(0.98584, 0.5634)), section(real(0.3076, 0.0), real(0.5789, 0.0))],
    [section(pair(0.93455, 0.08862), real(0.98587, 0.98587)), section(real(0.95185, 0.0), real(0.72655, 0.0))],
    [section(pair(0.94513, 0.12761), real(0.81935, 0.9027)), UNITY],
];

/// Vintage Tube's low-mid peak and Fuzz's low shelf grow with the drive, a step every 8 or 16 percent and the last one
/// a percent after the one before it.
fn grown(device: usize, overdrive: f64) -> Section {
    let percent = math::lround(overdrive);
    match device {
        TUBE => {
            let db = if percent > 56 { 8.0 } else { (percent / 8) as f64 };
            let (g, k) = (math::powf(10.0, db / 20.0), math::tan(PI * 246.2 / 44100.0));
            let (w, a0) = (k / 2.925, 1.0 + k / 2.925 + k * k);
            let turn = 2.0 * (k * k - 1.0) / a0;
            [(1.0 + g * w + k * k) / a0, turn, (1.0 - g * w + k * k) / a0, turn, (1.0 - w + k * k) / a0]
        }
        FUZZ => {
            let zero = match percent {
                ..=15 => 0.95065,
                16..=31 => 0.94475,
                32..=47 => 0.9385,
                48 => 0.9306,
                _ => 0.9229,
            };
            section(real(zero, 0.0), real(0.95065, 0.0))
        }
        _ => UNITY,
    }
}

/// Presence settings, and what they make of each speaker: gain, a zero, a real pole and a pair of poles (real and
/// imaginary part).
const PRESENCE: [f64; 7] = [-10.0, -8.0, -4.0, 0.0, 4.0, 8.0, 10.0];
#[rustfmt::skip]
const SPEAKER: [[[f64; 5]; 7]; SPEAKERS] = [
    [
        [0.0316441, 0.81777, 0.88220, 0.70813, 0.33355],
        [0.0394314, 0.81713, 0.85362, 0.71060, 0.33674],
        [0.0608818, 0.81659, 0.77600, 0.71994, 0.34824],
        [0.0936628, 0.81470, 0.66109, 0.73801, 0.36892],
        [0.1451424, 0.87950, 0.66131, 0.74362, 0.37493],
        [0.2257433, 0.92236, 0.66156, 0.74609, 0.37749],
        [0.2824152, 0.93790, 0.66168, 0.74655, 0.37800],
    ],
    [
        [0.0451530, 0.62938, 0.76461, 0.58431, 0.34184],
        [0.0560224, 0.62828, 0.71025, 0.59066, 0.35384],
        [0.0858615, 0.62324, 0.56605, 0.61224, 0.39133],
        [0.1318216, 0.60810, 0.34543, 0.64755, 0.44361],
        [0.2008453, 0.73710, 0.34581, 0.66235, 0.46296],
        [0.3073004, 0.82658, 0.34623, 0.66907, 0.47129],
        [0.3813717, 0.86001, 0.34641, 0.67075, 0.47337],
    ],
    [
        [0.0298406, 0.85363, 0.85638, 0.75230, 0.25871],
        [0.0372019, 0.85169, 0.82011, 0.75791, 0.26571],
        [0.0576058, 0.85077, 0.72659, 0.77613, 0.28671],
        [0.0886365, 0.84885, 0.58862, 0.80432, 0.31437],
        [0.1378789, 0.90223, 0.58888, 0.80930, 0.31870],
        [0.2152014, 0.93719, 0.58916, 0.81140, 0.32057],
        [0.2694323, 0.94979, 0.58932, 0.81192, 0.32097],
    ],
    [
        [0.0088351, 0.69986, 0.89472, 0.77786, 0.23431],
        [0.0110428, 0.69899, 0.86899, 0.78162, 0.23890],
        [0.0171898, 0.69714, 0.79902, 0.79483, 0.25380],
        [0.0266570, 0.69199, 0.69156, 0.81732, 0.27591],
        [0.0411806, 0.79824, 0.69509, 0.83716, 0.29274],
        [0.0637392, 0.86809, 0.69531, 0.84683, 0.30001],
        [0.0794161, 0.89390, 0.69543, 0.84933, 0.30188],
    ],
    [
        [0.0427183, 0.40090, 0.77406, 0.48236, 0.48685],
        [0.0526554, 0.39987, 0.72201, 0.48473, 0.49190],
        [0.0796260, 0.39370, 0.58350, 0.49371, 0.51056],
        [0.1202410, 0.37452, 0.37410, 0.51160, 0.54522],
        [0.1807898, 0.56975, 0.37399, 0.52894, 0.57629],
        [0.2716427, 0.70952, 0.37472, 0.53721, 0.59028],
        [0.3344618, 0.76334, 0.37496, 0.53929, 0.59377],
    ],
];
/// The rest of each speaker: a pole, and two sections.
const CABINET: [(f64, [Section; 2]); SPEAKERS] = [
    (0.98584, [section(pair(0.975583, 0.095889), pair(0.985229, 0.098334)), UNITY]),
    (0.99292, [section(pair(0.970185, 0.137946), pair(0.951355, 0.131015)), section(real(0.930673, 0.0), real(0.94458, 0.0))]),
    (0.99292, [section(pair(0.968922, 0.166556), pair(0.922913, 0.146292)), section(real(0.975194, 0.0), real(0.9823, 0.0))]),
    (0.0, [section(real(1.0, 0.0), pair(0.974609, 0.024)), UNITY]),
    (0.914062, [section(real(1.0, 1.0), pair(0.936035, 0.058965)), UNITY]),
];

/// The speaker with its presence.
fn speaker(speaker: usize, presence: f64) -> [Section; 4] {
    let Some(k) = speaker.checked_sub(1) else {
        return [flat_presence(presence), UNITY, UNITY, UNITY];
    };
    let [gain, zero, pole, re, im] = core::array::from_fn(|i| interp(&PRESENCE, &SPEAKER[k].map(|row| row[i]), presence));
    let (fixed, [a, b]) = CABINET[k];
    [scaled(section(real(-3.0, zero), pair(re, im)), gain), section(real(1.0, 0.0), real(pole, fixed)), a, b]
}

/// The reference's drive, presence and speakers.
pub struct Yamaha {
    rate: f64,
    before: Cascade<2>,
    behind: Cascade<7>,
    gain: Ramp,
    held: Ramp,
    device: usize,
    was: usize,
    /// How much of the last device is left.
    fade: Ramp,
    /// The high-pass's last input and output, for the device and the one before it.
    dc: [[f64; 2]; 2],
    dc_pole: f64,
}

fn curve(device: usize, u: f64, dc: &mut [f64; 2], pole: f64) -> f64 {
    let t = KNEE[device];
    let held = u.clamp(-LIMIT[device].0, LIMIT[device].1);
    if device == TRANSISTOR {
        return held - held * held * held / (3.0 * t * t);
    }
    let square = SQUARE[device] * held * held;
    let v = if device == FUZZ {
        let x = held + square;
        *dc = [x, x - dc[0] + pole * dc[1]];
        dc[1]
    } else {
        *dc = [square, pole * (square - dc[0] + dc[1])];
        u + dc[1]
    };
    let c = (v / t).clamp(-1.0, 1.0);
    t * (c - c * c * c / 3.0)
}

impl Simulator for Yamaha {
    fn new(rate: f64) -> Self {
        Yamaha {
            rate,
            before: Cascade::new(rate),
            behind: Cascade::new(rate),
            gain: Ramp::default(),
            held: Ramp::default(),
            device: 0,
            was: 0,
            fade: Ramp::default(),
            dc: [[0.0; 2]; 2],
            dc_pole: math::powf(DC_POLE, 44100.0 / rate),
        }
    }
    fn set(&mut self, overdrive: f64, device: usize, cabinet: usize, presence: f64, n: i32, now: bool) {
        let percent = 100.0 * overdrive;
        let (table, by) = match device {
            3 => (2, DISTORTION_2),
            FUZZ => (3, 1.0),
            d => (d, 1.0),
        };
        let held = interp(&OVERDRIVE[..8], &HELD[device], percent);
        self.gain.to(by * math::exp(interp(&OVERDRIVE, &GAIN[table].map(math::ln), percent)) / held, n, now);
        self.held.to(held, n, now);
        if device != self.device {
            self.was = self.device;
            self.device = device;
            self.dc[1] = self.dc[0];
            self.fade.to(1.0, n, true);
        }
        self.fade.to(0.0, n, now);
        let at = |s: Section| moved(s, self.rate);
        self.before.set(BEFORE[device].map(at), false, now);
        let ([a, b], [c, d, e, f]) = (BEHIND[device], speaker(cabinet, presence));
        self.behind.set([a, b, grown(device, percent), c, d, e, f].map(at), false, now);
    }
    fn step(&mut self) {
        self.before.step();
        self.behind.step();
    }
    fn run(&mut self, x: f64) -> f64 {
        let u = self.gain.next() * self.before.run(0, x);
        let fade = self.fade.next();
        let mut y = curve(self.device, u, &mut self.dc[0], self.dc_pole);
        if fade > 0.0 {
            y += fade * (curve(self.was, u, &mut self.dc[1], self.dc_pole) - y);
        }
        self.behind.run(0, self.held.next() * y)
    }
}

pub struct CompDistortionDelay<V: Voice> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; P::COUNT],
    voice: V,
    threshold: Ramp,
    envelope: [f64; 2],
    attack: f64,
    release: f64,
    output: Ramp,
    /// Left, right and the feedback's.
    tap: [Tap; 3],
    feedback: Ramp,
    damping: Cascade<1>,
    echo: Ramp,
    dry: Ramp,
    wet: Ramp,
    level: f64,
}
pub type YamahaCompDistortionDelay = CompDistortionDelay<Yamaha>;
pub type OscairnCompDistortionDelay = CompDistortionDelay<Oscairn>;

impl<V: Voice> CompDistortionDelay<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..P::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        let same = !now && (0..P::OUTPUT).all(|i| p[i].to_bits() == self.last[i].to_bits());
        self.last.copy_from_slice(&p[..P::COUNT]);
        let n = ramp_frames(self.rate);
        if !same {
            let device = stepped(p[P::DEVICE], 0, DEVICES as i64 - 1, 0) as usize;
            let speaker = stepped(p[P::SPEAKER], 0, SPEAKERS as i64, 0) as usize;
            self.voice.set(value(p[P::OVERDRIVE], 0.0, 100.0, 0.0) / 100.0, device, speaker, value(p[P::PRESENCE], -10.0, 10.0, 0.0), n, now);
        }
        let output = value(p[P::OUTPUT], 0.0, 100.0, 50.0) / 100.0;
        self.output.to(output * output, n, now);
        self.threshold.to(math::powf(10.0, (value(p[P::COMPRESS], -48.0, -6.0, -6.0) + V::COMP.offset) / 20.0), n, now);
        for (tap, at) in self.tap.iter_mut().zip([P::DELAY_L, P::DELAY_R, P::FEEDBACK_TIME]) {
            // Whole samples, so that repeats keep their highs.
            tap.set(math::round(ms_line_seconds(value(p[at], 0.1, MAX_LINE_MS, 100.0)) * self.rate).max(1.0), now);
        }
        self.feedback.to(feedback_gain(value(p[P::FEEDBACK], -63.0, 63.0, 0.0)), n, now);
        let g = damping_coefficient(value(p[P::DAMPING], 0.1, 1.0, 1.0));
        self.damping.set([if g == 0.0 { UNITY } else { moved([1.0 - g, g, 0.0, 0.0, 0.0], self.rate) }], false, now);
        let echo = (value(p[P::DELAY_MIX], 0.0, 127.0, 64.0) - 1.0).max(0.0) / 126.0;
        self.echo.to(math::sin(PI / 2.0 * echo), n, now);
        let mix = tempo_balance(value(p[P::MIX], -63.0, 63.0, 0.0));
        self.dry.to(mix.dry, n, now);
        self.wet.to(mix.wet, n, now);
    }

    /// The compressor's gain for the next sample.
    #[inline]
    fn compress(&mut self, x: f64) -> f64 {
        let mut level = x.abs();
        for e in &mut self.envelope[..V::COMP.stages] {
            *e += (level - *e) * if level > *e { self.attack } else { self.release };
            level = *e;
        }
        let threshold = self.threshold.next();
        if level <= threshold {
            1.0
        } else {
            let over = threshold / level;
            if V::COMP.slope == 1.0 {
                over
            } else {
                math::powf(over, V::COMP.slope)
            }
        }
    }
}

impl<V: Voice> Kernel for CompDistortionDelay<V> {
    const PARAMS: usize = P::COUNT;
    fn memory(rate: f64) -> usize {
        math::ceil(MAX_LINE_MS / 1000.0 * safe_rate(rate)) as usize + 4
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        let step = |seconds: f64| 1.0 - math::exp(-1.0 / (seconds * rate));
        CompDistortionDelay {
            rate,
            len: Self::memory(rate),
            write: 0,
            last: [f32::NAN; P::COUNT],
            voice: V::new(rate),
            threshold: Ramp::default(),
            envelope: [0.0; 2],
            attack: step(V::COMP.attack),
            release: step(V::COMP.release),
            output: Ramp::default(),
            tap: [Tap { glide: step(GLIDE_S), ..Tap::default() }; 3],
            feedback: Ramp::default(),
            damping: Cascade::new(rate),
            echo: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            level: 0.0,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let line = &mut memory[..self.len];
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.voice.step();
            self.damping.step();
            let x = [input(*l), input(*r)];
            let mono = 0.5 * (x[0] + x[1]);
            let gain = self.compress(mono);
            let y = self.voice.run(gain * mono) * self.output.next();
            let [a, b, back] = self.tap.each_mut().map(|tap| {
                tap.advance();
                read_linear(line, self.write, tap.current)
            });
            line[self.write] = (y + self.feedback.next() * self.damping.run(0, back)) as f32;
            self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
            let (echo, dry, wet) = (self.echo.next(), self.dry.next(), self.wet.next());
            peak = [x[0], x[1], y, a, b, back].iter().fold(peak, |p, v| p.max(v.abs()));
            *l = (dry * self.voice.dry(0, x[0]) + wet * (y + echo * a)) as f32;
            *r = (dry * self.voice.dry(1, x[1]) + wet * (y + echo * b)) as f32;
        }
        self.level = peak;
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + self.len as f64 / self.rate
    }
    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
