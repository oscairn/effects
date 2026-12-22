// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's Amp Simulator type (Amp parameter set 9): the neutral [`OscairnAmpSimulator`] and the
//! measured [`YamahaAmpSimulator1`].
//!
//! The two inputs summed go through a drive into one of five devices, a presence control and a speaker; both sides mix
//! that with their own dry sound.
use crate::eq::{self, DESIGN_RATE};
use crate::hall::{interp, Ramp};
use crate::math::{self, PI};
use crate::mono_amp::{cubic, ramp_frames, roots, step};
use crate::oversample::Drive;
use crate::sections::{bilinear, first_order, high_pass1, moved, pair, scaled, second_order, taken, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Amp parameter set 9.
pub mod params {
    pub const OVERDRIVE: usize = 0;
    pub const DEVICE: usize = 1;
    pub const SPEAKER: usize = 2;
    pub const PRESENCE: usize = 3;
    pub const OUTPUT: usize = 4;
    pub const MIX: usize = 5;
    pub const COUNT: usize = 6;
}
use params as P;

pub const DEVICES: usize = 5;
/// Speakers besides Flat.
pub const SPEAKERS: usize = 5;
const REST_LEVEL: f64 = 1e-7;

pub trait Simulator {
    /// `overdrive` is 0 to 1, `presence` -10 to 10.
    fn new(rate: f64) -> Self;
    fn set(&mut self, overdrive: f64, device: usize, speaker: usize, presence: f64, n: i32, now: bool);
    /// Called before every frame.
    fn step(&mut self);
    fn run(&mut self, x: f64) -> f64;
    /// The dry sound, as late as the wet.
    fn dry(&mut self, _ch: usize, x: f64) -> f64 {
        x
    }
}

pub type OscairnAmpSimulator = AmpSimulator<Oscairn>;
pub type YamahaAmpSimulator1 = AmpSimulator<Yamaha>;

pub struct AmpSimulator<S: Simulator> {
    rate: f64,
    s: S,
    dry: Ramp,
    wet: Ramp,
    level: f64,
    last: [f32; P::COUNT],
}

impl<S: Simulator> AmpSimulator<S> {
    fn update(&mut self, params: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == params[..P::COUNT] {
            return;
        }
        let was = self.last;
        self.last.copy_from_slice(&params[..P::COUNT]);
        let p = &self.last;
        let n = ramp_frames(self.rate);
        if was[..P::OUTPUT] != p[..P::OUTPUT] {
            let overdrive = (p[P::OVERDRIVE] as f64 / 100.0).clamp(0.0, 1.0);
            let presence = (p[P::PRESENCE] as f64).clamp(-10.0, 10.0);
            self.s.set(overdrive, step(p, P::DEVICE, DEVICES - 1), step(p, P::SPEAKER, SPEAKERS), presence, n, now);
        }
        let output = (p[P::OUTPUT] as f64 / 100.0).clamp(0.0, 1.0);
        // Equal power, dry at one end and wet at the other.
        let mix = ((p[P::MIX] as f64 + 63.0) / 126.0).clamp(0.0, 1.0) * PI / 2.0;
        self.dry.to(math::cos(mix), n, now);
        self.wet.to(math::sin(mix) * output * output, n, now);
    }
}

impl<S: Simulator> Kernel for AmpSimulator<S> {
    const PARAMS: usize = P::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        AmpSimulator { rate, s: S::new(rate), dry: Ramp::default(), wet: Ramp::default(), level: 0.0, last: [f32::NAN; P::COUNT] }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.s.step();
            let (dry, wet) = (self.dry.next(), self.wet.next());
            let y = self.s.run(0.5 * (*l as f64 + *r as f64));
            peak = peak.max(y.abs());
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = *side as f64;
                peak = peak.max(x.abs());
                *side = (dry * self.s.dry(ch, x) + wet * y) as f32;
            }
        }
        self.level = peak;
    }

    fn at_rest(&self) -> bool {
        self.level < REST_LEVEL
    }
}

pub struct Oscairn {
    rate: f64,
    before: Cascade<1>,
    drive: Drive,
    after: Cascade<5>,
    device: usize,
    /// The input, as long as [`Drive`] delays it.
    late: [[f64; 15]; 2],
    at: usize,
}

/// The neutral devices: the gain at Overdrive 0 and what the knob adds (dB), and the corner of the high-pass before.
const NEUTRAL: [(f64, f64, f64); DEVICES] = [(0.0, 36.0, 60.0), (0.0, 34.0, 40.0), (6.0, 40.0, 120.0), (12.0, 44.0, 250.0), (18.0, 48.0, 80.0)];
/// The neutral speakers: high-pass (Hz, Q), peak (Hz, dB) and low-pass (Hz, Q).
const NEUTRAL_SPEAKER: [[(f64, f64); 3]; SPEAKERS] = [
    [(80.0, 1.0), (2500.0, 4.0), (4800.0, 0.9)],
    [(100.0, 0.8), (1800.0, 3.0), (5600.0, 0.8)],
    [(90.0, 0.7), (2800.0, 3.0), (6500.0, 0.9)],
    [(400.0, 0.9), (1500.0, 6.0), (3500.0, 1.0)],
    [(600.0, 1.4), (1200.0, 9.0), (2600.0, 1.4)],
];

fn neutral_curve(device: usize, x: f32) -> f32 {
    let round = |x: f32| x / math::sqrtf(1.0 + x * x);
    match device {
        // Hard at the edges.
        0 => x / math::sqrtf(math::sqrtf(1.0 + (x * x) * (x * x))),
        // Rounder on one side; at rest its value is 0 and its slope 1.
        1 => 1.137_99 * (round(x + 0.3) - 0.287_348),
        4 => {
            let y = round(x);
            y * (1.0 - 0.4 * y)
        }
        _ => round(x),
    }
}

impl Simulator for Oscairn {
    fn new(rate: f64) -> Self {
        Oscairn { rate, before: Cascade::new(rate), drive: Drive::new(), after: Cascade::new(rate), device: 0, late: [[0.0; 15]; 2], at: 0 }
    }
    fn set(&mut self, overdrive: f64, device: usize, speaker: usize, presence: f64, _n: i32, now: bool) {
        let rate = self.rate;
        let (low, range, corner) = NEUTRAL[device];
        let gain = math::powf(10.0, (low + range * overdrive) / 20.0);
        self.device = device;
        self.before.set([scaled(high_pass1(corner, rate), gain)], false, now);
        let cabinet = match speaker.checked_sub(1) {
            None => [UNITY; 3],
            Some(k) => {
                let [(high, high_q), (peak, db), (low, low_q)] = NEUTRAL_SPEAKER[k];
                [second_order(high, high_q, true, rate), taken(|b| eq::peaking(b, rate, peak, db, 1.0, false)), second_order(low, low_q, false, rate)]
            }
        };
        // Most of the drive is taken back, so the knob adds dirt more than level.
        let level = scaled(high_pass1(15.0, rate), math::powf(gain, -0.7));
        let presence = taken(|b| eq::first_order_shelf_at(b, 3000.0, 0.9 * presence, true, rate));
        self.after.set([level, presence, cabinet[0], cabinet[1], cabinet[2]], false, now);
    }
    fn step(&mut self) {
        self.before.step();
        self.after.step();
        self.at = (self.at + 1) % 15;
    }
    fn run(&mut self, x: f64) -> f64 {
        let device = self.device;
        let y = self.drive.run(self.before.run(0, x) as f32, |x| neutral_curve(device, x));
        self.after.run(0, y as f64)
    }
    fn dry(&mut self, ch: usize, x: f64) -> f64 {
        core::mem::replace(&mut self.late[ch][self.at], x)
    }
}

/// A measured device: its shaper's gain and bias over the Overdrive knob, and its level.
struct Device {
    gain: [f64; 15],
    bias: [f64; 15],
    level: f64,
}
/// The Overdrive settings measured, in percent.
const OVERDRIVE: [f64; 15] = [0.0, 2.0, 5.0, 8.0, 10.0, 14.0, 18.0, 24.0, 30.0, 40.0, 50.0, 60.0, 75.0, 88.0, 100.0];
const TRANSISTOR: usize = 0;
const TUBE: usize = 1;
const FUZZ: usize = 4;
#[rustfmt::skip]
const DEVICE: [Device; DEVICES] = [
    Device {
        gain: [1.4827, 1.4275, 1.4672, 1.9451, 2.5703, 4.1449, 6.2984, 10.8832, 17.6214, 35.6594, 66.3633, 116.3566, 248.944, 453.35, 758.7],
        bias: [0.0; 15],
        level: 0.766,
    },
    Device {
        gain: [2.3816, 2.3415, 2.3648, 3.9109, 5.2883, 8.872, 13.8536, 24.7635, 41.7066, 94.1989, 193.0794, 363.7817, 843.331, 1628.88, 2847.8],
        bias: [-0.0487, -0.0892, -0.1824, -0.1921, -0.1901, -0.1825, -0.1655, -0.111, -0.0776, -0.1888, -0.3198, -0.3992, -0.4567, -0.4798, -0.4905],
        level: 2.3516,
    },
    Device {
        gain: [3.4918, 3.4861, 4.3638, 7.8548, 11.3458, 20.946, 35.7818, 70.688, 129.6319, 313.4704, 688.3968, 1399.5455, 3610.71, 7797.2, 14926.28],
        bias: [-0.0194, -0.0193, -0.0191, -0.0191, -0.019, -0.0185, -0.0171, -0.0111, -0.0064, -0.0277, -0.1429, -0.4061, -0.7234, -0.8672, -0.9341],
        level: 1.21424,
    },
    Device {
        gain: [2.6398, 2.6323, 3.3023, 5.9441, 8.5858, 15.8506, 27.1092, 53.6929, 98.4012, 238.8879, 531.2987, 1071.07, 2783.04, 5895.81, 11245.08],
        bias: [-0.0133, -0.0139, -0.015, -0.0143, -0.0132, -0.0081, -0.0031, -0.0126, -0.0544, -0.3018, -0.6286, -0.8037, -0.9244, -0.9611, -0.9775],
        level: 6.1007,
    },
    Device {
        gain: [0.966, 0.952, 0.95, 1.5703, 2.1245, 3.5725, 5.6186, 10.173, 17.292, 37.952, 71.095, 98.48, 189.75, 341.7, 575.37],
        bias: [0.0408, 0.0409, 0.0, -0.0217, -0.0251, -0.0345, -0.0707, -0.2055, -0.4469, -1.0252, -1.2515, -0.6645, -0.3842, -0.2886, -0.24],
        level: 2.0891,
    },
];
/// Vintage Tube's low-mid peak after the shaper grows with the drive (dB).
const TUBE_PEAK_AT: [f64; 11] = [0.0, 5.0, 8.0, 14.0, 18.0, 24.0, 30.0, 40.0, 50.0, 60.0, 100.0];
const TUBE_PEAK: [f64; 11] = [0.0, 0.0, 1.0, 1.0, 2.0, 3.0, 3.0, 5.0, 6.0, 8.0, 8.0];

const NONE: f64 = f64::INFINITY;
/// The bilinear transform's scale in Hz.
const K: f64 = DESIGN_RATE / PI;

/// The filters before and after a device's shaper, at 44.1 kHz.
fn filters(device: usize, overdrive: f64) -> ([Section; 2], [Section; 2]) {
    let lift = |s: Section, corner: f64, by: f64| scaled(s, corner / by);
    match device {
        TRANSISTOR => {
            ([lift(first_order(0.0, 159.9), 159.9, 150.0), bilinear([1.0, 0.0, 0.0], pair(16137.0, 0.7))], [roots([159.9, 5364.0], [127.7, 6753.0]), UNITY])
        }
        TUBE => {
            let (high, peak) = (pair(169.388, 0.49808), pair(246.0, 2.941));
            let k = math::powf(10.0, interp(&TUBE_PEAK_AT, &TUBE_PEAK, overdrive) / 20.0);
            (
                [scaled(bilinear([0.0, 0.0, high[2]], high), (169.388 * 169.388) / (169.0 * 169.0)), bilinear([1.0, 0.0, 0.0], pair(12123.0, 0.70014))],
                [roots([144.52, NONE], [37.34, 12125.9]), bilinear([1.0, k * peak[1], peak[2]], peak)],
            )
        }
        2 => (
            [first_order(0.0, 110.0), scaled(bilinear([0.0, K, 0.0], pair(801.0, 0.8998)), 110.0 / 1e5)],
            [first_order(200.1, 100.75), roots([8016.0, 7252.0], [3822.0, 3822.0])],
        ),
        3 => (
            [lift(roots([0.0, 5534.41], [116.18, 12123.9]), 116.18, 600.0), roots([56.535, NONE], [2686.35, 630.03])],
            [first_order(346.31, 99.82), bilinear(pair(798.52, 0.8982), poles(99.82, 2223.02))],
        ),
        _ => (
            [lift(roots([0.0, NONE], [112.12, 13986.0]), 112.12, 150.0), UNITY],
            [lift(first_order(0.0, 26.68), 26.68, 100.0), bilinear(pair(995.3, 1.50018), poles(656.2, 1431.8))],
        ),
    }
}
/// Two real poles as the coefficients of 1, s and s^2.
fn poles(a: f64, b: f64) -> [f64; 3] {
    [1.0, K / a + K / b, K * K / (a * b)]
}

/// Presence with no speaker. Above 0, every second step: a shelf's zero and pole. Below 0: a low-pass, here from -10
/// up.
const PRESENCE_UP: [[f64; 5]; 2] = [[3782.0, 3407.6, 3073.1, 2784.6, 2533.7], [4767.5, 5402.1, 6137.5, 6997.9, 8017.1]];
const PRESENCE_DOWN: [f64; 5] = [3429.7, 4948.0, 7294.5, 11300.0, 19986.0];
pub(crate) fn flat_presence(v: f64) -> Section {
    let at = [2.0, 4.0, 6.0, 8.0, 10.0];
    if v < 0.0 {
        // The time constant is close to straight in the knob, and 0 at 0.
        let mut time = PRESENCE_DOWN.map(|hz| 1.0 / hz);
        time.reverse();
        let time = if v > -2.0 { time[0] * -v / 2.0 } else { interp(&at, &time, -v) };
        first_order(NONE, 1.0 / time)
    } else if v < 2.0 {
        let half = v / 2.0;
        // From where the shelf's two corners meet.
        let meet = math::sqrt(PRESENCE_UP[0][0] * PRESENCE_UP[1][0]);
        first_order(meet + half * (PRESENCE_UP[0][0] - meet), meet + half * (PRESENCE_UP[1][0] - meet))
    } else {
        first_order(interp(&at, &PRESENCE_UP[0], v), interp(&at, &PRESENCE_UP[1], v))
    }
}

/// Presence with a speaker, one dB of shelf a step: for each speaker, below 0 and above, two zeros' and two poles'
/// corner and Q at 0 (where they meet), 4 and 10 steps.
#[rustfmt::skip]
const PRESENCE: [[[[f64; 4]; 3]; 2]; SPEAKERS] = [
    [
        [[2617.0, 0.66, 2617.0, 0.66], [2920.1, 0.6756, 2328.6, 0.5865], [3242.1, 0.6468, 1838.6, 0.4295]],
        [[2540.0, 0.44, 2540.0, 0.44], [2222.7, 0.3723, 2794.0, 0.4473], [1704.1, 0.2556, 3021.2, 0.4174]],
    ],
    [
        [[3144.0, 0.7275, 3144.0, 0.7275], [3639.5, 0.7453, 2871.0, 0.6941], [4263.8, 0.7684, 2376.2, 0.5712]],
        [[3425.0, 0.627, 3425.0, 0.627], [3031.0, 0.5542, 3811.1, 0.6387], [2381.2, 0.4034, 4216.3, 0.6067]],
    ],
    [
        [[1994.0, 0.745, 1994.0, 0.745], [2230.3, 0.7791, 1783.6, 0.7106], [2565.8, 0.7862, 1461.3, 0.5725]],
        [[1950.0, 0.416, 1950.0, 0.416], [1740.4, 0.3793, 2186.3, 0.4538], [1336.4, 0.2615, 2364.9, 0.4238]],
    ],
    [
        [[1837.0, 0.69, 1837.0, 0.69], [2055.8, 0.7385, 1641.1, 0.6446], [2301.3, 0.7349, 1311.0, 0.4953]],
        [[1812.0, 0.709, 1812.0, 0.709], [1621.2, 0.6671, 2026.3, 0.752], [1292.5, 0.5187, 2260.9, 0.7329]],
    ],
    [
        [[4658.0, 0.64, 4658.0, 0.64], [5252.6, 0.6748, 4131.3, 0.6054], [5936.4, 0.6605, 3300.0, 0.4599]],
        [[4616.0, 0.65, 4616.0, 0.65], [4094.4, 0.6204, 5204.6, 0.6809], [3289.3, 0.481, 5912.6, 0.665]],
    ],
];
fn presence(speaker: Option<usize>, v: f64) -> Section {
    let Some(k) = speaker else { return flat_presence(v) };
    let table = &PRESENCE[k][(v > 0.0) as usize];
    let [zero, zero_q, pole, pole_q] = [0, 1, 2, 3].map(|i| interp(&[0.0, 4.0, 10.0], &table.map(|row| row[i]), v.abs()));
    bilinear(pair(zero, zero_q), pair(pole, pole_q))
}

/// The speakers at 44.1 kHz: gain, then four sections as b1, b2, a1, a2 with b0 and a0 at 1. They were measured with
/// the filters of [`FLAT`] in the way.
#[rustfmt::skip]
const SPEAKER: [(f64, [[f64; 4]; 4]); SPEAKERS] = [
    (0.28513456, [[-1.9511479, 0.9609331, -1.4759591, 0.681469], [-0.158857, 0.0169256, -1.9704494, 0.9803352], [2.2205976, -2.4365382, -1.9717367, 0.9719366], [-1.9721446, 0.9721445, -1.35706, 0.4697956]]),
    (0.402953, [[-1.9402657, 0.960128, -1.2958487, 0.6176096], [3.0045777, 0.0296284, -1.9025047, 0.9218631], [-1.2165313, 0.2547453, -1.5155943, 0.5319312], [-1.9784251, 0.9784254, -1.9803968, 0.980488]]),
    (0.2699167, [[-1.9377226, 0.966419, -1.6061816, 0.7443572], [-0.158273, 0.0154774, -1.8445492, 0.8717052], [2.1586681, -2.6059726, -1.3107384, 0.4324072], [-1.9658685, 0.965869, -1.9812075, 0.9812935]]),
    (0.079285664, [[-2.0000287, 1.0000289, -1.6373075, 0.7468781], [-0.1524034, 0.0578912, -1.9496096, 0.9508106], [2.2350293, -3.1220791, -1.6446898, 0.6494048], [0.0, 0.0, 0.0, 0.0]]),
    (0.36725678, [[-1.9991578, 0.9991587, -1.0231921, 0.5589813], [2.9993834, -0.0019876, -1.8721122, 0.8796773], [-0.5913119, 0.0867068, -1.1440716, 0.3273486], [-1.9727884, 0.9727675, -1.8999656, 0.9011776]]),
];
/// Distortion 1's response with no speaker, at the setting the speakers were measured at; its gain, and its inverse
/// is what this module applies.
const FLAT: f64 = 16.294;
fn unflat() -> [Section; 2] {
    [first_order(100.62, 200.0), scaled(bilinear(pair(3818.4, 0.50058), poles(7208.5, 8050.5)), 1.0 / FLAT)]
}

/// The measured simulator. With no speaker and Overdrive up to 30% the residual on one note of noise is 24 to 75 dB
/// down for the first four devices, on full-scale noise 16 to 74; the Transistor stays there at every setting. Above
/// that Distortion 1 and 2 are 30 and 10 dB down with a loud input, and likenesses with a quiet one. Fuzz is a
/// likeness: 26 to 40 dB down from 5 to 24%, poor above 30% and with full-scale noise. The speakers with their
/// presence add a residual 25 to 40 dB down.
pub struct Yamaha {
    rate: f64,
    before: Cascade<2>,
    gain: Ramp,
    bias: Ramp,
    device: usize,
    was: usize,
    /// How much of the last device is left.
    fade: Ramp,
    amount: [f64; 3],
    after: Cascade<9>,
}

fn shaper(device: usize, u: f64, gain: f64, bias: f64) -> f64 {
    let w = gain * u;
    match device {
        TRANSISTOR => cubic(w.clamp(-0.4911, 0.4911)),
        FUZZ => cubic(w + 10.7269 * w * w + bias) - cubic(bias),
        _ => cubic(w + bias) - cubic(bias),
    }
}

impl Simulator for Yamaha {
    fn new(rate: f64) -> Self {
        Yamaha {
            rate,
            before: Cascade::new(rate),
            gain: Ramp::default(),
            bias: Ramp::default(),
            device: 0,
            was: 0,
            fade: Ramp::default(),
            amount: [0.0; 3],
            after: Cascade::new(rate),
        }
    }
    fn set(&mut self, overdrive: f64, device: usize, speaker: usize, v: f64, n: i32, now: bool) {
        let od = 100.0 * overdrive;
        let d = &DEVICE[device];
        self.gain.to(math::exp(interp(&OVERDRIVE, &d.gain.map(math::ln), od)), n, now);
        self.bias.to(interp(&OVERDRIVE, &d.bias, od), n, now);
        if device != self.device {
            self.was = self.device;
            self.device = device;
            self.fade.to(1.0, n, true);
        }
        self.fade.to(0.0, n, now);
        let (before, after) = filters(device, od);
        self.before.set(before.map(|s| moved(s, self.rate)), false, now);
        let mut all = [UNITY; 9];
        all[..2].copy_from_slice(&after);
        all[0] = scaled(all[0], d.level);
        if v != 0.0 {
            all[2] = presence(speaker.checked_sub(1), v);
        }
        if let Some(k) = speaker.checked_sub(1) {
            let (gain, sections) = &SPEAKER[k];
            all[3..5].copy_from_slice(&unflat());
            for (to, &[b1, b2, a1, a2]) in all[5..].iter_mut().zip(sections) {
                *to = [1.0, b1, b2, a1, a2];
            }
            all[5] = scaled(all[5], *gain);
        }
        self.after.set(all.map(|s| moved(s, self.rate)), false, now);
    }
    fn step(&mut self) {
        self.before.step();
        self.after.step();
        self.amount = [self.gain.next(), self.bias.next(), self.fade.next()];
    }
    fn run(&mut self, x: f64) -> f64 {
        let u = self.before.run(0, x);
        let [gain, bias, fade] = self.amount;
        let mut y = shaper(self.device, u, gain, bias);
        if fade > 0.0 {
            y += fade * (shaper(self.was, u, gain, bias) - y);
        }
        self.after.run(0, y)
    }
}
