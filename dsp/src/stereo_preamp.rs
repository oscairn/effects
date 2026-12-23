// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Stereo Preamp type (Amp parameter set 8): the neutral [`OscairnStereoPreamp`] and the
//! measured [`YamahaSmallStereo`].
//!
//! Each side has its own chain: a compressor, a pre-EQ, one of seven distortions, a speaker filter and the output
//! level. The measured model runs the Multi FX chain's stages (`amp_chain.rs`), which its renders match.
use crate::amp_chain::{self as chain, Detector, Dist, Eq, Speaker, State, CLEAN, CRUNCH, EQ_A, EQ_B, NUM_WORDS, SPEAKER_A, SPEAKER_B};
use crate::eq;
use crate::hall::Ramp;
use crate::math;
use crate::mono_amp::{knob, ramp_frames, step};
use crate::oversample::Drive;
use crate::sections::{high_pass1, scaled, second_order, taken, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp parameter set 8.
pub mod params {
    pub const COMPRESSOR: usize = 0;
    pub const SUSTAIN: usize = 1;
    pub const COMP_LEVEL: usize = 2;
    pub const DISTORTION: usize = 3;
    pub const DRIVE: usize = 4;
    pub const PRE_EQ: usize = 5;
    pub const TONE: usize = 6;
    pub const PRESENCE: usize = 7;
    pub const SPEAKER: usize = 8;
    pub const OUTPUT: usize = 9;
    pub const COUNT: usize = 10;
}
use params as P;

pub const DISTORTIONS: usize = 7;
pub const PRE_EQS: usize = 9;
pub const SPEAKERS: usize = 12;

/// The measured distortions, fitted to renders with residuals 72 dB down or better at low level; at every drive the
/// first six stay 80 dB down. The seventh's filters are as close, but its saturator is a likeness: driven hard, the
/// residual is only 10 to 30 dB down.
pub(crate) const DIST: [&Dist; DISTORTIONS] = [
    &Dist {
        a: 100.0,
        b: 1.1,
        c: 10.0,
        d: 1.5,
        rise: 7.5,
        fall: 10.0,
        f1: [200.0, 10.0, 10.0],
        f2: [7000.0, 500.0, 500.0],
        g: [-12.0, 0.0, -6.0],
        f3: [2000.0, 12000.0, 18000.0],
        lower_fixed: true,
    },
    &Dist {
        a: 150.0,
        b: 0.932,
        c: 150.0,
        d: 0.8,
        rise: 16.5,
        fall: 10.0,
        f1: [400.0, 1.5, 1.5],
        f2: [12000.0, 500.0, 500.0],
        g: [-12.0, 0.0, -20.0],
        f3: [1000.0, 8000.0, 15000.0],
        lower_fixed: true,
    },
    &Dist {
        a: 180.0,
        b: 1.0,
        c: 90.0,
        d: 0.8,
        rise: 10.0,
        fall: 10.0,
        f1: [1.0, 1.0, 1.0],
        f2: [500.0, 500.0, 500.0],
        g: [0.0, 0.0, -20.0],
        f3: [250.0, 1800.0, 5000.0],
        lower_fixed: true,
    },
    &CLEAN,
    &CRUNCH,
    &Dist {
        a: 250.0,
        b: 1.123,
        c: 100.0,
        d: 1.15,
        rise: 10.0,
        fall: 7.0,
        f1: [236.0, 100.0, 20.0],
        f2: [1690.0, 1540.0, 1000.0],
        g: [-20.0, -5.0, -7.0],
        f3: [12000.0, 16000.0, 20000.0],
        lower_fixed: false,
    },
    &Dist {
        a: 256.0,
        b: 1.0,
        c: 130.0,
        d: 1.1,
        rise: 27.0,
        fall: 18.0,
        f1: [140.0, 110.0, 80.0],
        f2: [9000.0, 10000.0, 5000.0],
        g: [-17.0, -13.0, -10.0],
        f3: [1000.0, 3000.0, 5500.0],
        lower_fixed: false,
    },
];

const OFF: [f64; 5] = [-60.0; 5];
pub(crate) const PRE_EQ: [&Eq; PRE_EQS] = [
    &EQ_A,
    &Eq {
        fl: [500.0, 1500.0, 1700.0, 3600.0, 7500.0],
        fh: [500.0, 1500.0, 1700.0, 3600.0, 7500.0],
        gl: [0.0, 0.0, 0.0, 0.0, -1.5],
        gd: [-38.0, -30.0, -24.0, -18.0, -14.0],
        gh: OFF,
        fd: [200.0, 200.0, 620.0, 880.0, 1250.0],
    },
    &Eq {
        fl: [44.0, 43.0, 43.0, 183.0, 800.0],
        fh: [2300.0, 2350.0, 2750.0, 2750.0, 2750.0],
        gl: [-1.21, -1.47, -2.85, -15.18, -28.4],
        gd: [-43.0, -46.0, -60.0, -60.0, -60.0],
        gh: [-29.5, -12.4, 0.0, 0.0, 0.0],
        fd: [5.0, 5.0, 5.0, 7.3, 8.0],
    },
    &Eq {
        fl: [78.0, 100.0, 102.0, 238.0, 450.0],
        fh: [2100.0, 2300.0, 2380.0, 2380.0, 2470.0],
        gl: [-0.6, -0.79, -3.24, -11.07, -20.72],
        gd: [-23.48, -21.21, -12.96, -24.44, -26.02],
        gh: [-26.94, -12.77, -2.21, -0.537, -0.446],
        fd: [6.0, 6.0, 6.0, 7.0, 7.5],
    },
    &Eq {
        fl: [66.0, 72.0, 72.0, 164.0, 330.0],
        fh: [1000.0, 1600.0, 2700.0, 3000.0, 1850.0],
        gl: [-6.97, -7.54, -7.96, -7.55, -4.73],
        gd: [-27.96, -24.44, -21.94, -26.02, -60.0],
        gh: [-0.355, -0.537, -0.724, -0.446, 0.0],
        fd: [10.0, 10.0, 10.0, 27.0, 70.0],
    },
    &EQ_B,
    &Eq {
        fl: [600.0, 600.0, 1800.0, 2650.0, 2750.0],
        fh: [600.0, 600.0, 1800.0, 2650.0, 2750.0],
        gl: [-33.0, -17.0, -3.0, -17.0, -32.0],
        gd: OFF,
        gh: [0.0; 5],
        fd: [7.5; 5],
    },
    &Eq {
        fl: [100.0, 700.0, 5000.0, 700.0, 100.0],
        fh: [100.0, 700.0, 5000.0, 700.0, 100.0],
        gl: [0.0; 5],
        gd: OFF,
        gh: [-46.0, -29.1, -11.7, -12.04, -13.98],
        fd: [10.0; 5],
    },
    &Eq {
        fl: [600.0, 1000.0, 1000.0, 1000.0, 1500.0],
        fh: [600.0, 1000.0, 1000.0, 1000.0, 1500.0],
        gl: [0.0, -3.0, -6.0, -12.0, -20.0],
        gd: OFF,
        gh: [-20.0, -13.0, -6.0, -2.0, 0.0],
        fd: [5.0; 5],
    },
];

const fn speaker(low: (f64, f64), pole: (f64, f64), zero: (f64, f64), gain: f64, high: (f64, f64), top: f64) -> Speaker {
    Speaker { low, pole, zero, gain, high, top }
}
pub(crate) const SPEAKER: [Speaker; SPEAKERS] = [
    SPEAKER_B,
    SPEAKER_A,
    speaker((4949.9, 1.67), (1319.37, 0.84973), (1238.78, 1.6077), 1.17, (69.959, 0.89997), 3799.7),
    speaker((4799.9, 1.3), (1198.33, 0.41874), (952.885, 0.89995), 2.0002, (69.962, 0.50003), 2499.6),
    speaker((5200.4, 1.5999), (1227.58, 0.43773), (947.565, 1.1994), 1.6465, (107.92, 2.5998), 2954.0),
    speaker((3800.1, 1.1201), (1290.53, 0.84036), (1244.0, 1.0699), 1.1501, (74.937, 1.2), 5098.8),
    speaker((3699.7, 0.86974), (1349.51, 1.0194), (1378.74, 1.905), 0.80505, (84.903, 1.4999), 11997.0),
    speaker((2945.8, 0.46339), (3500.3, 1.2501), (3701.82, 0.27433), 0.62285, (169.97, 2.0), 20992.0),
    speaker((4799.7, 1.0998), (750.305, 0.37959), (750.286, 1.1994), 1.2001, (19.949, 0.80003), 10001.0),
    speaker((4799.8, 1.0998), (1048.53, 0.33087), (1048.62, 0.69906), 1.1998, (19.949, 0.80003), 10003.0),
    speaker((4799.8, 1.8001), (1179.71, 0.15909), (1050.45, 0.50018), 1.6414, (82.953, 2.4999), 6084.5),
    speaker((4799.7, 1.0999), (773.327, 0.24294), (501.37, 0.46155), 1.4992, (19.95, 0.8001), 10007.0),
];

/// The input to the chain and what its output is raised by at Output Level 100, both next to the Multi FX chain's.
const INPUT: f64 = 0.89125;
const OUTPUT: f64 = 10.99295;

/// The compressor: what its input is raised by, its times (seconds), the level into its clipper, and the level after
/// it at Comp Level 10. At Sustain 4 its residual is 50 dB down, at 7 it is 30; at 10 the first 10 ms after silence
/// come out quieter than the instrument's.
const COMP_INPUT: f64 = 1.0605;
const COMP_ATTACK: f64 = 0.000038;
const COMP_RELEASE: f64 = 0.866;
const COMP_MAKE: f64 = 0.285;
const COMP_LEVEL: f64 = 1.407;

struct Knobs {
    compressor: bool,
    /// 1 to 100.
    sustain: i32,
    comp_level: f64,
    /// 1 to 7.
    distortion: usize,
    /// Tenths, 0 to 100.
    drive: i32,
    pre_eq: usize,
    tone: i32,
    presence: i32,
    speaker: usize,
    /// 0 to 1.
    output: f64,
}
fn knobs(p: &[f32; P::COUNT]) -> Knobs {
    let tenths = |i: usize| math::lround((p[i].clamp(0.0, 10.0) * 10.0) as f64) as i32;
    let step = |i: usize, low: usize, high: usize| (math::lround(p[i] as f64).max(0) as usize).clamp(low, high);
    Knobs {
        compressor: step(P::COMPRESSOR, 0, 1) == 1,
        sustain: tenths(P::SUSTAIN).max(1),
        comp_level: tenths(P::COMP_LEVEL) as f64 / 100.0,
        distortion: step(P::DISTORTION, 1, DISTORTIONS),
        drive: tenths(P::DRIVE),
        pre_eq: step(P::PRE_EQ, 0, PRE_EQS - 1),
        tone: tenths(P::TONE),
        presence: tenths(P::PRESENCE),
        speaker: step(P::SPEAKER, 0, SPEAKERS),
        output: step(P::OUTPUT, 0, 127) as f64 / 127.0,
    }
}

pub struct YamahaSmallStereo {
    rate: f64,
    s: [State; 2],
    detector: Detector,
    cur: [f64; NUM_WORDS],
    tgt: [f64; NUM_WORDS],
    comp_level: Ramp,
    out: Ramp,
    settled: bool,
    first: bool,
    quiet: bool,
    still: bool,
    last: [f32; P::COUNT],
}

impl YamahaSmallStereo {
    fn ramp(&self) -> i32 {
        (math::lround(0.005 * self.rate) as i32).max(1)
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        if self.last[..] == params[..P::COUNT] {
            return;
        }
        self.last.copy_from_slice(&params[..P::COUNT]);
        let k = knobs(&self.last);
        let mut w = [0i32; NUM_WORDS];
        chain::comp_words(&mut w, if k.compressor { k.sustain } else { 0 }, COMP_ATTACK, COMP_RELEASE, self.rate);
        if k.compressor {
            w[chain::CMP_LVL] = (COMP_MAKE * 32768.0) as i32;
        }
        let x = k.comp_level;
        self.comp_level.to(COMP_LEVEL * x * (1.0 + 2.0 * x * x) / 3.0, self.ramp(), self.first);
        chain::dist_words(&mut w, DIST[k.distortion - 1], k.drive, k.presence, self.rate);
        chain::eq_words(&mut w, PRE_EQ[k.pre_eq], k.tone, self.rate);
        chain::speaker_words(&mut w, k.speaker.checked_sub(1).map(|i| &SPEAKER[i]), self.rate);
        self.tgt = w.map(|w| w as f64 / 32768.0);
        // Output Level 100 is where the chain's gain was taken; the level goes with the square.
        let level = k.output * k.output * (1.27 * 1.27) * OUTPUT;
        self.out.to(level, self.ramp(), self.first);
        if self.first {
            self.cur = self.tgt;
            self.first = false;
        }
        self.settled = false;
    }

    fn glide(&mut self) {
        let per = 44100.0 / self.rate;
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
}

impl Kernel for YamahaSmallStereo {
    const PARAMS: usize = P::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        YamahaSmallStereo {
            rate,
            s: [State::default(); 2],
            detector: Detector::new(),
            cur: [0.0; NUM_WORDS],
            tgt: [0.0; NUM_WORDS],
            comp_level: Ramp::default(),
            out: Ramp::default(),
            settled: false,
            first: true,
            quiet: false,
            still: false,
            last: [f32::NAN; P::COUNT],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.s = [State::default(); 2];
        self.comp_level = Ramp::default();
        self.out = Ramp::default();
        self.last = [f32::NAN; P::COUNT];
        self.settled = false;
        self.first = true;
        self.quiet = false;
        self.still = false;
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        if !self.settled {
            self.glide();
        }
        self.detector.prepare(&self.cur);
        let silent = left.iter().chain(right.iter()).all(|&x| x == 0.0);
        let was = self.s;
        let c = &self.cur;
        if silent && self.quiet {
            for s in &mut self.s {
                chain::rest(c, s, &self.detector);
            }
        } else {
            let gain: [f64; BLOCK] = core::array::from_fn(|_| self.out.next());
            let comp_level: [f64; BLOCK] = core::array::from_fn(|_| self.comp_level.next());
            let mix = c[chain::CMP_MIX];
            let mut zero = true;
            for (s, side) in self.s.iter_mut().zip([left, right]) {
                let mut a = [0.0f64; BLOCK];
                let mut b = [0.0f64; BLOCK];
                for i in 0..BLOCK {
                    let x = 0.5 * chain::INSERTION_LEVEL * side[i] as f64;
                    let mut y = chain::clip(INPUT * x);
                    if mix != 0.0 {
                        // The mix glides from 0, off, to -0.5, all compressed.
                        let compressed = comp_level[i] * self.detector.detect(c, s, chain::clip(COMP_INPUT * x));
                        y -= 2.0 * mix * (compressed - y);
                    }
                    a[i] = 0.125 * y;
                }
                chain::distort(c, s, &a, &mut b);
                for i in 0..BLOCK {
                    side[i] = (gain[i] * b[i]).clamp(-1.0, 1.0) as f32;
                }
                zero &= s.zero();
            }
            self.quiet = silent && zero;
        }
        self.still = silent && self.s.iter().zip(&was).all(|(s, was)| self.detector.still_after(s, was));
    }

    fn quiet_seconds(&self) -> f64 {
        0.1
    }

    fn at_rest(&self) -> bool {
        self.settled && self.still
    }
}

/// The neutral distortions: the gain at Drive 0 and what the knob adds (dB), the corners of the high-pass before and
/// the low-pass after (Hz), and how lopsided the curve is.
const NEUTRAL_DIST: [(f64, f64, f64, f64, f32); DISTORTIONS] = [
    (6.0, 30.0, 150.0, 6000.0, 0.2),
    (14.0, 32.0, 120.0, 6500.0, 0.0),
    (20.0, 34.0, 80.0, 5000.0, 0.3),
    (0.0, 18.0, 30.0, 14000.0, 0.0),
    (4.0, 28.0, 60.0, 9000.0, 0.1),
    (18.0, 38.0, 140.0, 8000.0, 0.0),
    (22.0, 40.0, 200.0, 7000.0, 0.1),
];
/// The neutral pre-EQs, two bands each: the corner with Tone at 0 and at 10 (Hz), the gain (dB) and the shape.
#[derive(Clone, Copy)]
enum Band {
    Low,
    Bell,
    High,
}
#[rustfmt::skip]
const NEUTRAL_EQ: [[(f64, f64, f64, Band); 2]; PRE_EQS] = [
    [(700.0, 6000.0, 9.0, Band::High), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(300.0, 4000.0, 10.0, Band::Bell), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(200.0, 2000.0, -9.0, Band::Bell), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(300.0, 3000.0, -12.0, Band::Bell), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(400.0, 1500.0, -15.0, Band::Bell), (4000.0, 4000.0, 3.0, Band::High)],
    [(60.0, 500.0, -9.0, Band::Low), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(150.0, 1500.0, -15.0, Band::Low), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(800.0, 9000.0, -12.0, Band::High), (1000.0, 1000.0, 0.0, Band::Bell)],
    [(80.0, 300.0, 6.0, Band::Low), (1500.0, 6000.0, 6.0, Band::High)],
];
/// The neutral speakers: high-pass (Hz, Q), peak (Hz, dB) and low-pass (Hz, Q).
const NEUTRAL_SPEAKER: [[(f64, f64); 3]; SPEAKERS] = [
    [(75.0, 1.0), (2600.0, 4.0), (4600.0, 0.9)],
    [(90.0, 0.8), (2300.0, 3.0), (5400.0, 0.9)],
    [(100.0, 0.8), (1700.0, 3.0), (4900.0, 0.8)],
    [(110.0, 0.7), (1300.0, 4.0), (3600.0, 0.8)],
    [(70.0, 1.2), (3100.0, 5.0), (5600.0, 1.0)],
    [(95.0, 1.2), (2000.0, 7.0), (4400.0, 1.0)],
    [(80.0, 0.7), (1200.0, 2.0), (3200.0, 0.7)],
    [(180.0, 0.9), (1500.0, 4.0), (4000.0, 0.9)],
    [(70.0, 0.8), (700.0, -6.0), (5200.0, 0.9)],
    [(70.0, 0.8), (1100.0, -8.0), (5200.0, 0.9)],
    [(120.0, 1.0), (3800.0, 8.0), (7000.0, 1.2)],
    [(130.0, 0.7), (2500.0, 2.0), (8000.0, 0.8)],
];

/// The neutral preamp: one compressor for both sides, two-band pre-EQ, a driven stage and a speaker.
pub struct OscairnStereoPreamp {
    rate: f64,
    envelope: f64,
    /// Times a frame, from how far above it the input is and how far below.
    rates: [f64; 2],
    threshold: f64,
    make: Ramp,
    /// How much of the compressor is heard.
    amount: Ramp,
    before: Cascade<3>,
    drive: [Drive; 2],
    lean: f32,
    after: Cascade<6>,
    out: Ramp,
    level: f64,
    last: [f32; P::COUNT],
}

impl OscairnStereoPreamp {
    fn update(&mut self, params: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == params[..P::COUNT] {
            return;
        }
        self.last.copy_from_slice(&params[..P::COUNT]);
        let p = &self.last;
        let (rate, n) = (self.rate, ramp_frames(self.rate));
        // Sustain lowers the threshold by 40 dB and gives back half of what a full-scale input loses.
        let sustain = knob(p, P::SUSTAIN);
        self.threshold = math::powf(10.0, -2.0 * sustain);
        let level = knob(p, P::COMP_LEVEL);
        self.make.to(4.0 * level * level * math::powf(self.threshold, -0.375), n, now);
        self.amount.to(step(p, P::COMPRESSOR, 1) as f64, n, now);

        let (low, range, high_pass, low_pass, lean) = NEUTRAL_DIST[step(p, P::DISTORTION, DISTORTIONS).max(1) - 1];
        let gain = math::powf(10.0, (low + range * knob(p, P::DRIVE)) / 20.0);
        self.lean = lean;
        let tone = knob(p, P::TONE);
        let [first, second] = NEUTRAL_EQ[step(p, P::PRE_EQ, PRE_EQS - 1)].map(|(from, to, db, band)| {
            let hz = from * math::powf(to / from, tone);
            taken(|b| match band {
                Band::Low => eq::first_order_shelf_at(b, hz, db, false, rate),
                Band::Bell => eq::peaking(b, rate, hz, db, 0.7, false),
                Band::High => eq::first_order_shelf_at(b, hz, db, true, rate),
            })
        });
        self.before.set([first, second, scaled(high_pass1(high_pass, rate), gain)], false, now);

        let speaker = match step(p, P::SPEAKER, SPEAKERS).checked_sub(1) {
            None => [UNITY; 3],
            Some(k) => {
                let [(high, high_q), (peak, db), (low, low_q)] = NEUTRAL_SPEAKER[k];
                [second_order(high, high_q, true, rate), taken(|b| eq::peaking(b, rate, peak, db, 1.0, false)), second_order(low, low_q, false, rate)]
            }
        };
        let after: [Section; 6] = [
            // Most of the drive is taken back; the lopsided curve's offset goes too.
            scaled(high_pass1(15.0, rate), math::powf(gain, -0.7)),
            taken(|b| eq::lowpass1(b, rate, low_pass)),
            taken(|b| eq::first_order_shelf_at(b, 3000.0, 18.0 * knob(p, P::PRESENCE) - 9.0, true, rate)),
            speaker[0],
            speaker[1],
            speaker[2],
        ];
        self.after.set(after, false, now);
        // Unity at 100.
        let output = (p[P::OUTPUT] as f64 / 100.0).clamp(0.0, 1.27);
        self.out.to(output * output, n, now);
    }
}

impl Kernel for OscairnStereoPreamp {
    const PARAMS: usize = P::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        OscairnStereoPreamp {
            rate,
            envelope: 0.0,
            rates: [0.003, 0.2].map(|seconds| 1.0 - math::exp(-1.0 / (seconds * rate))),
            threshold: 1.0,
            make: Ramp::default(),
            amount: Ramp::default(),
            before: Cascade::new(rate),
            drive: [Drive::new(), Drive::new()],
            lean: 0.0,
            after: Cascade::new(rate),
            out: Ramp::default(),
            level: 0.0,
            last: [f32::NAN; P::COUNT],
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let lean = self.lean;
        let curve = |x: f32| {
            let y = x / math::sqrtf(1.0 + x * x);
            y * (1.0 - lean * y)
        };
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let input = l.abs().max(r.abs()) as f64;
            self.envelope += self.rates[(input < self.envelope) as usize] * (input - self.envelope);
            // Four to one above the threshold.
            let squeeze = if self.envelope > self.threshold { math::powf(self.threshold / self.envelope, 0.75) } else { 1.0 };
            let gain = 1.0 + self.amount.next() * (squeeze * self.make.next() - 1.0);
            self.before.step();
            self.after.step();
            let out = self.out.next();
            for (ch, side) in [l, r].into_iter().enumerate() {
                let y = self.drive[ch].run(self.before.run(ch, gain * *side as f64) as f32, curve);
                let y = self.after.run(ch, y as f64);
                peak = peak.max(y.abs());
                *side = (out * y) as f32;
            }
            peak = peak.max(input);
        }
        self.level = peak.max(self.envelope);
    }

    fn at_rest(&self) -> bool {
        self.level < 1e-7
    }
}
