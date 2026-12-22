// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shimmer reverbs: the Yamaha Shimmer Reverb model and the neutral `Oscairn` one, one kernel with a [`Design`] each.
//!  - both sides are summed; the sum feeds two pitch shifters, each reading its line in crossfaded grains at another
//!    speed; a shifter's output returns to its own line or the other's (Feedback, Cross-Feedback);
//!  - there are four chains, one per output for the plain sum and one per shifter: a colour filter, the pre-delay,
//!    all-passes (Diffusion is their gain, two long ones more for the shifters) and a pass of early taps; the shifters'
//!    first go through a steep HPF and LPF;
//!  - each output hears its plain chain and, at the Shimmer Gain, balance and panning, both shifters' chains; what enters
//!    their taps also feeds a network of eight damped lines per output, the late tail; taps and lines are modulated;
//!  - a little of each output crosses to the other, and a tremolo ends the chain.
//!
//! The Yamaha model's shifters, early taps, delays, corners and decay times were read off the reference's responses;
//! how its late tail is built is not known, so that is a network of our own set to the measured levels and decay. Gains
//! and coefficients ramp over 2 ms after a change; delay times move at once.
use crate::comb_room::interp_n;
use crate::cross::ms_balance;
use crate::hall::{madd, FirstOrder, Line, LineBuf, Ramp};
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

const LINES: usize = 8;
const MAX_TAPS: usize = 24;
const MAX_PRE_S: f64 = 0.5;
const MAX_OFFSET_S: f64 = 0.5;
/// Semitones a shifter reaches either way, the fine tune included.
const MAX_SHIFT: f64 = 25.0;
/// Sections of the shimmer's filters each way, and of the colour's low-pass.
const POLES: usize = 3;

/// The late lines hear the shifters this much louder than the early taps do.
const TAIL_SHARE: f64 = 1.41;

/// What makes one of these reverbs; times in samples at 44.1 kHz.
pub struct Design {
    /// An early tap's delay by size, side (or shifter) and number, and the taps' gains by side; the first tap is where the
    /// all-passes end.
    tap: fn(usize, usize, usize) -> f64,
    gains: [&'static [f64]; 2],
    /// The all-passes' shares of the first tap's delay, and their gain at full diffusion.
    passes: [[f64; 4]; 2],
    pass_gain: f64,
    /// The two more all-passes of the shifters' chains: the sum of their delays by shifter and size, the first's share,
    /// and how much later the left output hears the chains, by size.
    extra: [[f64; 11]; 2],
    extra_share: f64,
    later: [f64; 11],
    /// The shifters' chains against the plain ones.
    shimmer: f64,
    /// The late lines by side, and a factor on them by size.
    lines: [[f64; LINES]; 2],
    size: [f64; 11],
    tail: f64,
    cross: f64,
    /// The decay (dB/s) is `decay[0] + decay[1] / time`.
    decay: [f64; 2],
    /// By Color: the settings, their level (dB), low-pass, high-pass and the lines' damping (Hz).
    color_at: &'static [f64],
    color_db: &'static [f64],
    color_low_hz: &'static [f64],
    color_high_hz: &'static [f64],
    damp_hz: &'static [f64],
    /// Modulation at full depth, and its rate at full speed (Hz).
    depth: f64,
    speed_hz: f64,
    /// A grain's period and its crossfade; the shifters' least delay; how much further back a grain starts per 1 of speed
    /// above 1.
    grain: f64,
    fade: f64,
    shift_offset: f64,
    shift_ahead: f64,
    /// The shimmer filters' sections sit at these multiples of the LPF and HPF.
    filter: [f64; 2],
}

/// The early taps of the left side by size.
#[rustfmt::skip]
const LEFT: [[u16; 16]; 11] = [
    [1642, 1894, 2358, 2610, 3083, 3335, 3887, 4139, 4544, 4796, 5184, 5436, 5767, 6019, 6365, 6617],
    [1989, 2351, 2778, 3140, 3578, 3940, 4447, 4809, 5173, 5535, 5896, 6258, 6570, 6932, 7221, 7583],
    [2268, 2730, 3131, 3593, 4018, 4480, 4957, 5419, 5759, 6221, 6571, 7033, 7344, 7806, 8052, 8514],
    [2488, 3050, 3423, 3985, 4390, 4952, 5396, 5958, 6270, 6832, 7167, 7729, 8034, 8596, 8798, 9359],
    [2836, 3536, 3846, 4545, 4896, 5596, 5970, 6669, 6918, 7618, 7904, 8603, 8867, 9567, 9685, 10385],
    [3144, 3913, 4226, 4995, 5358, 6127, 6499, 7268, 7520, 8290, 8592, 9361, 9650, 10419, 10525, 11293],
    [3621, 4494, 4779, 5652, 5994, 6867, 7205, 8078, 8300, 9173, 9461, 10334, 10617, 11490, 11548, 12421],
    [4034, 5067, 5288, 6321, 6609, 7642, 7908, 8941, 9098, 10131, 10371, 11404, 11650, 12683, 12654, 13687],
    [4275, 5412, 5598, 6733, 6996, 8131, 8359, 9496, 9617, 10752, 10972, 12109, 12342, 13397, 13479, 14532],
    [4012, 5273, 5409, 6670, 6890, 8151, 8320, 9581, 9652, 10913, 11095, 12356, 12561, 13672, 13822, 14933],
    [4207, 5519, 5659, 6971, 7200, 8512, 8681, 9993, 10066, 11378, 11573, 12885, 13109, 14261, 14421, 15573],
];
/// The right side has three taps after each of the left's odd ones, by this much at these sizes.
const RIGHT_AT: [f64; 7] = [0.0, 1.0, 4.0, 5.0, 6.0, 8.0, 10.0];
const RIGHT: [[f64; 7]; 3] =
    [[75.0, 142.0, 261.0, 284.0, 306.0, 512.0, 605.0], [383.0, 465.0, 692.0, 742.0, 793.0, 953.0, 1044.0], [511.0, 607.0, 825.0, 882.0, 940.0, 1140.0, 1252.0]];
fn shimmer_tap(size: usize, side: usize, k: usize) -> f64 {
    let left = |k: usize| LEFT[size][k] as f64;
    if side == 0 {
        left(k)
    } else {
        left(2 * (k / 3)) + math::round(interp_n(&RIGHT_AT, &RIGHT[k % 3], size as f64))
    }
}

/// Yamaha Shimmer Reverb.
pub static SHIMMER: Design = Design {
    tap: shimmer_tap,
    gains: [
        &[0.203, -0.176, 0.193, -0.165, -0.336, -0.11, -0.352, -0.116, -0.0935, 0.116, -0.099, 0.11, -0.088, 0.11, -0.104, 0.132],
        &[
            0.193, -0.143, 0.176, -0.176, 0.138, -0.16, -0.132, -0.0935, -0.11, 0.143, 0.104, 0.121, -0.127, 0.088, 0.104, 0.11, -0.099, -0.104, 0.121, 0.088,
            -0.11, -0.143, -0.11, 0.132,
        ],
    ],
    passes: [[0.16, 0.21, 0.28, 0.35], [0.17, 0.2, 0.27, 0.36]],
    pass_gain: 0.8,
    extra: [
        [5116.0, 6320.0, 7521.0, 9110.0, 10700.0, 12135.0, 13572.0, 15150.0, 16723.0, 17820.0, 18921.0],
        [4218.0, 5300.0, 6382.0, 7870.0, 9353.0, 10780.0, 12214.0, 13560.0, 14900.0, 15820.0, 16737.0],
    ],
    extra_share: 0.638,
    later: [34.0, 83.0, 133.0, 178.0, 222.0, 284.0, 345.0, 370.0, 395.0, 443.0, 491.0],
    shimmer: 2.58,
    lines: [[1987.0, 2399.0, 2861.0, 3319.0, 3823.0, 4423.0, 5077.0, 5737.0], [2053.0, 2467.0, 2957.0, 3413.0, 3931.0, 4547.0, 5227.0, 5903.0]],
    size: [0.69, 0.76, 0.83, 0.91, 1.0, 1.09, 1.18, 1.26, 1.34, 1.42, 1.49],
    tail: 1.52,
    cross: 0.148,
    decay: [1.3, 33.0],
    color_at: &[0.0, 0.25, 0.5, 0.75, 0.9, 1.0],
    color_db: &[8.4, 5.1, 2.5, 6.2, 11.1, 13.2],
    color_low_hz: &[1950.0, 3630.0, 8270.0, 20000.0, 20000.0, 20000.0],
    color_high_hz: &[1.0, 1.0, 26.0, 950.0, 1400.0, 1400.0],
    damp_hz: &[3900.0, 5400.0, 10000.0, 18000.0, 20000.0, 21600.0],
    depth: 92.0,
    speed_hz: 8.0,
    grain: 6314.0,
    fade: 1279.0,
    shift_offset: 386.0,
    shift_ahead: 8000.0,
    filter: [0.84, 0.63],
};

/// The neutral taps: the golden ratio scatters them over the room's first echoes, a little later on the right.
fn oscairn_tap(size: usize, side: usize, k: usize) -> f64 {
    const GOLDEN: f64 = 0.618_033_988_749_895;
    let scatter = (k * (side + 1)) as f64 * GOLDEN;
    let at = 1.0 + if k == 0 { 0.07 * side as f64 } else { (k as f64 + 0.8 * (scatter - math::floor(scatter))) / 5.5 };
    math::round(1300.0 * (1.0 + 0.2 * size as f64) * at)
}

/// The neutral shimmer.
pub static OSCAIRN_SHIMMER: Design = Design {
    tap: oscairn_tap,
    gains: [
        &[0.27, -0.254, 0.238, 0.221, -0.211, 0.194, -0.184, -0.173, 0.162, 0.151, -0.14, 0.13, 0.124, -0.113, -0.108, 0.0972],
        &[0.27, 0.254, -0.238, 0.221, 0.211, -0.194, -0.184, 0.173, -0.162, 0.151, 0.14, 0.13, -0.124, 0.113, -0.108, -0.0972],
    ],
    passes: [[0.14, 0.22, 0.27, 0.37], [0.15, 0.2, 0.29, 0.36]],
    pass_gain: 0.78,
    extra: [
        [4409.0, 5281.0, 6163.0, 7043.0, 7927.0, 8821.0, 9689.0, 10589.0, 11471.0, 12343.0, 13229.0],
        [4007.0, 4801.0, 5603.0, 6397.0, 7207.0, 8009.0, 8807.0, 9601.0, 10399.0, 11213.0, 12007.0],
    ],
    extra_share: 0.618,
    later: [60.0, 80.0, 100.0, 120.0, 140.0, 160.0, 180.0, 200.0, 220.0, 240.0, 260.0],
    shimmer: 2.5,
    lines: [[1777.0, 2141.0, 2579.0, 3109.0, 3701.0, 4327.0, 4999.0, 5701.0], [1867.0, 2251.0, 2713.0, 3251.0, 3847.0, 4513.0, 5171.0, 5869.0]],
    size: [0.6, 0.68, 0.76, 0.84, 0.92, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5],
    tail: 1.4,
    cross: 0.15,
    // 60 dB in the reverb time
    decay: [0.5, 60.0],
    color_at: &[0.0, 0.25, 0.5, 0.75, 1.0],
    color_db: &[8.0, 5.0, 3.0, 5.5, 11.0],
    color_low_hz: &[2000.0, 4000.0, 9000.0, 18000.0, 20000.0],
    color_high_hz: &[1.0, 5.0, 40.0, 400.0, 1200.0],
    damp_hz: &[3500.0, 5500.0, 9000.0, 15000.0, 20000.0],
    depth: 80.0,
    speed_hz: 6.0,
    grain: 5292.0,
    fade: 1323.0,
    shift_offset: 441.0,
    shift_ahead: 7000.0,
    filter: [1.0, 0.7],
};

/// The parameters, in order.
pub mod params {
    /// dB; the least is silence.
    pub const GAIN: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const PITCH_1: usize = 2;
    pub const FINE_1: usize = 3;
    pub const PITCH_2: usize = 4;
    pub const FINE_2: usize = 5;
    pub const BALANCE: usize = 6;
    pub const PANNING: usize = 7;
    pub const CROSS_FEEDBACK: usize = 8;
    pub const MIX: usize = 9;
    pub const LPF: usize = 10;
    pub const HPF: usize = 11;
    pub const DELAY_OFFSET: usize = 12;
    /// Seconds; above 100 the decay is the lines' own.
    pub const TIME: usize = 13;
    pub const PRE_DELAY: usize = 14;
    pub const DIFFUSION: usize = 15;
    pub const SIZE: usize = 16;
    pub const COLOR: usize = 17;
    pub const MOD_DEPTH: usize = 18;
    pub const MOD_SPEED: usize = 19;
    pub const AM_DEPTH: usize = 20;
    pub const AM_FREQUENCY: usize = 21;
    pub const AM_WAVE: usize = 22;
    pub const AM_PHASE: usize = 23;
    pub const COUNT: usize = 24;
}
/// The Shimmer Gain at and below which the shimmer is off (dB).
pub const GAIN_OFF_DB: f64 = -60.25;

/// One of the four: the plain sum for the left and right output, then the two shifters.
#[derive(Clone, Copy, Default)]
struct Chain {
    pre: Line,
    /// The two last are the shifters' alone.
    pass: [Line; 6],
    taps: Line,
    out: Line,
    d_pre: usize,
    d_pass: [usize; 6],
    d_taps: [f64; MAX_TAPS],
    d_out: usize,
    color: [FirstOrder; POLES + 1],
    shimmer: [FirstOrder; 2 * POLES],
}

/// One output's late lines.
#[derive(Clone, Copy, Default)]
struct Tail {
    lines: [Line; LINES],
    d_lines: [f64; LINES],
    g_lines: [Ramp; LINES],
    damp: [FirstOrder; LINES],
    /// How much of each shifter's chain this output hears.
    voice: [Ramp; 2],
}

pub struct Shimmer<const DESIGN: usize> {
    rate: f64,
    fade_len: i32,
    ramping: i32,
    have: bool,
    last: [f32; params::COUNT],
    shift: [Line; 2],
    /// How far behind the write each shifter's two grains read.
    grains: [[f64; 2]; 2],
    /// Samples into the current period, and which of the two grains it started.
    clock: f64,
    newest: usize,
    speed: [f64; 2],
    start: [f64; 2],
    chains: [Chain; 4],
    tails: [Tail; 2],
    feedback: [Ramp; 2],
    pass_gain: Ramp,
    color: Ramp,
    depth: Ramp,
    lfo: f64,
    lfo_step: f64,
    am: f64,
    am_step: f64,
    am_wave: usize,
    am_flip: bool,
    am_depth: Ramp,
    am_held: [f64; 2],
    am_out: [f64; 2],
    am_smooth: f64,
    random: u32,
    dry: Ramp,
    wet: Ramp,
}
static DESIGNS: [&Design; 2] = [&SHIMMER, &OSCAIRN_SHIMMER];
/// Yamaha Shimmer Reverb.
pub type ShimmerReverb = Shimmer<0>;
/// The neutral one.
pub type OscairnShimmer = Shimmer<1>;

fn cap(samples_44: f64, rate: f64) -> usize {
    math::ceil(samples_44 / 44100.0 * rate) as usize + 4
}

/// Reads between two samples.
///
/// # Safety
/// `1 <= d` and `d + 1 <= b.buf.len()`.
#[inline(always)]
unsafe fn read_between(b: &LineBuf, d: f64) -> f64 {
    let i = d as usize;
    let part = d - i as f64;
    unsafe {
        let a = b.read_unchecked(i);
        madd(part, b.read_unchecked(i + 1) - a, a)
    }
}

/// The sine of a phase in turns, by a parabola with a correction (to 0.1 %).
#[inline(always)]
fn sine(turns: f64) -> f64 {
    let x = turns - math::floor(turns);
    let x = if x < 0.5 { x } else { x - 1.0 };
    let y = x * (8.0 - 16.0 * x.abs());
    madd(0.225, y * y.abs() - y, y)
}

impl<const DESIGN: usize> Shimmer<DESIGN> {
    const D: &'static Design = DESIGNS[DESIGN];

    /// The all-passes of chain `c` at a size.
    fn passes(c: usize, size: usize) -> [f64; 6] {
        let d = Self::D;
        let first = (d.tap)(size, c % 2, 0);
        let p = d.passes[c % 2].map(|share| share * first);
        let extra = if c < 2 { 0.0 } else { d.extra[c - 2][size] };
        [p[0], p[1], p[2], p[3], extra * d.extra_share, extra * (1.0 - d.extra_share)]
    }

    fn lay_out(rate: f64) -> ([Line; 2], [Chain; 4], [Tail; 2]) {
        let d = Self::D;
        let line = |v: f64| Line { len: cap(v, rate), w: 0 };
        let most = |f: &dyn Fn(usize) -> f64| (0..11).fold(0.0f64, |m, size| m.max(f(size)));
        let speed = math::powf(2.0, MAX_SHIFT / 12.0);
        let shift = MAX_OFFSET_S * 44100.0 + d.shift_offset + (speed - 1.0) * d.shift_ahead + d.grain + d.fade;
        let chains = core::array::from_fn(|c| Chain {
            pre: line(MAX_PRE_S * 44100.0),
            pass: core::array::from_fn(|i| line(most(&|size| Self::passes(c, size)[i]))),
            taps: line(most(&|size| (0..d.gains[c % 2].len()).fold(0.0, |m, k| m.max((d.tap)(size, c % 2, k)))) + 2.0 * d.depth),
            out: line(if c < 2 { 1.0 } else { most(&|size| d.later[size]) }),
            ..Chain::default()
        });
        let tails = core::array::from_fn(|s| Tail { lines: d.lines[s].map(|v| line(v * d.size[10] + 2.0 * d.depth)), ..Tail::default() });
        ([line(shift); 2], chains, tails)
    }

    fn set(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let d = Self::D;
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let rate = self.rate;
        let v = |i: usize| p[i] as f64;
        let unit = |i: usize| v(i).clamp(0.0, 1.0);
        // delays keep their 44.1 kHz length in seconds at other rates
        let k = rate / 44100.0;
        let at = |s: f64, line: &Line| math::lround(s * k).clamp(1, line.cap() as i64) as usize;

        let offset = (v(DELAY_OFFSET) * 44.1).clamp(d.shift_offset, MAX_OFFSET_S * 44100.0);
        for (i, (pitch, fine)) in [(PITCH_1, FINE_1), (PITCH_2, FINE_2)].into_iter().enumerate() {
            let semis = (math::round(v(pitch)) + math::round(v(fine)) / 100.0).clamp(-MAX_SHIFT, MAX_SHIFT);
            self.speed[i] = math::powf(2.0, semis / 12.0);
            self.start[i] = k * (offset + (self.speed[i] - 1.0).max(0.0) * d.shift_ahead);
        }
        let (feedback, crossed) = (unit(FEEDBACK).min(0.99), unit(CROSS_FEEDBACK));
        self.feedback[0].to(feedback * (1.0 - crossed), n, now);
        self.feedback[1].to(feedback * crossed, n, now);

        let gain = if v(GAIN) <= GAIN_OFF_DB { 0.0 } else { d.shimmer * math::powf(10.0, v(GAIN).min(0.0) / 20.0) };
        let (balance, pan) = (unit(BALANCE) * PI / 2.0, unit(PANNING) * PI / 2.0);
        let share = [math::cos(balance), math::sin(balance)];
        let sides = [math::cos(pan), math::sin(pan)];

        let size = math::lround(v(SIZE)).clamp(0, 10) as usize;
        let color = unit(COLOR);
        let of_color = |y: &[f64]| interp_n(d.color_at, y, color);
        let depth = d.depth * unit(MOD_DEPTH);
        let time = v(TIME);
        let decay = d.decay[0] + if time > 100.0 { 0.0 } else { d.decay[1] / time.max(0.1) };
        for (c, chain) in self.chains.iter_mut().enumerate() {
            chain.d_pre = at(v(PRE_DELAY).clamp(0.0, MAX_PRE_S * 1000.0) * 44.1, &chain.pre);
            chain.d_out = at(d.later[size], &chain.out);
            for (i, len) in Self::passes(c, size).into_iter().enumerate() {
                chain.d_pass[i] = at(len, &chain.pass[i]);
            }
            let first = (d.tap)(size, c % 2, 0);
            for i in 0..d.gains[c % 2].len() {
                chain.d_taps[i] = 1.0 + ((d.tap)(size, c % 2, i) - first) * k;
            }
            for i in 0..POLES {
                chain.shimmer[i].low_pass(v(LPF) * d.filter[0], rate, n, now);
                chain.shimmer[POLES + i].high_pass(v(HPF) * d.filter[1], rate, n, now);
                chain.color[i].low_pass(of_color(d.color_low_hz), rate, n, now);
            }
            chain.color[POLES].high_pass(of_color(d.color_high_hz), rate, n, now);
        }
        for (s, tail) in self.tails.iter_mut().enumerate() {
            for i in 0..LINES {
                let len = d.lines[s][i] * d.size[size];
                tail.d_lines[i] = len * k;
                tail.g_lines[i].to(math::powf(10.0, -decay * len / 44100.0 / 20.0), n, now);
                tail.damp[i].low_pass(of_color(d.damp_hz), rate, n, now);
            }
            // the first shifter goes left as the second goes right
            for i in 0..2 {
                tail.voice[i].to(gain * share[i] * sides[s ^ i], n, now);
            }
        }
        self.pass_gain.to(d.pass_gain * math::powf(unit(DIFFUSION), 0.75), n, now);
        self.color.to(math::powf(10.0, of_color(d.color_db) / 20.0), n, now);
        self.depth.to(depth * k, n, now);
        self.lfo_step = d.speed_hz * unit(MOD_SPEED) / rate;
        self.am_depth.to(unit(AM_DEPTH), n, now);
        self.am_step = (v(AM_FREQUENCY).max(0.0) / rate).min(0.5);
        self.am_wave = math::lround(v(AM_WAVE)).clamp(0, 6) as usize;
        self.am_flip = v(AM_PHASE) >= 0.5;
        let balance = ms_balance(math::round(v(MIX)).clamp(-63.0, 63.0));
        self.dry.to(balance.dry, n, now);
        self.wet.to(balance.wet, n, now);
    }

    fn draw(&mut self) -> f64 {
        self.random = self.random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.random >> 8) as f64 / (1u32 << 24) as f64
    }

    /// The tremolo's wave, 0..1, a sample on.
    #[inline(always)]
    fn tremolo(&mut self) -> f64 {
        self.am += self.am_step;
        if self.am >= 1.0 {
            self.am -= 1.0;
            self.am_held = [self.am_held[1], self.draw()];
        }
        let x = self.am;
        match self.am_wave {
            0 => 1.0 - (2.0 * x - 1.0).abs(),
            1 => 0.5 + 0.5 * sine(x),
            2 => (x < 0.5) as u8 as f64,
            3 => x,
            4 => 1.0 - x,
            5 => self.am_held[1],
            // held, but gliding to the next value over the last fifth
            _ => madd((5.0 * x).min(1.0), self.am_held[1] - self.am_held[0], self.am_held[0]),
        }
    }

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let d = Self::D;
        let mut shift = self.shift.map(|l| LineBuf::take(l, &mut m));
        let mut bufs = self
            .chains
            .map(|c| (LineBuf::take(c.pre, &mut m), c.pass.map(|l| LineBuf::take(l, &mut m)), LineBuf::take(c.taps, &mut m), LineBuf::take(c.out, &mut m)));
        let mut lines = self.tails.map(|t| t.lines.map(|l| LineBuf::take(l, &mut m)));
        // twice the depth is the most the modulation adds to a delay
        let swing = 2.0 * d.depth * self.rate / 44100.0;
        for (c, (chain, (pre, pass, taps, out))) in self.chains.iter().zip(&bufs).enumerate() {
            assert!(chain.d_pre >= 1 && chain.d_pre < pre.buf.len() && chain.d_out >= 1 && chain.d_out < out.buf.len());
            assert!((0..6).all(|i| chain.d_pass[i] >= 1 && chain.d_pass[i] < pass[i].buf.len()));
            assert!(chain.d_taps[..d.gains[c % 2].len()].iter().all(|&v| v >= 1.0 && v + swing + 1.0 < taps.buf.len() as f64));
        }
        for (t, lines) in self.tails.iter().zip(&lines) {
            assert!((0..LINES).all(|i| t.d_lines[i] >= 1.0 && t.d_lines[i] + swing + 1.0 < lines[i].buf.len() as f64));
        }
        let furthest = (shift[0].buf.len() - 2) as f64;
        let k = self.rate / 44100.0;
        let (grain, fade) = (d.grain * k, d.fade * k);
        // the network's outputs alternate in sign; its input is spread evenly
        let late_gain = d.tail / LINES as f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let input = 0.5 * (x[0] + x[1]);

            // the shifters
            self.clock += 1.0;
            if self.clock >= grain {
                self.clock -= grain;
                self.newest ^= 1;
                for i in 0..2 {
                    self.grains[i][self.newest] = self.start[i];
                }
            }
            let fresh = (self.clock / fade).min(1.0);
            let mut voice = [0.0; 2];
            for i in 0..2 {
                for (g, weight) in [(self.newest, fresh), (self.newest ^ 1, 1.0 - fresh)] {
                    let behind = (self.grains[i][g] + 1.0 - self.speed[i]).clamp(1.0, furthest);
                    self.grains[i][g] = behind;
                    if weight > 0.0 {
                        // SAFETY: clamped to the line just above.
                        voice[i] = madd(weight, unsafe { read_between(&shift[i], behind) }, voice[i]);
                    }
                }
            }
            let (own, other) = (self.feedback[0].at::<RAMP>(), self.feedback[1].at::<RAMP>());
            for i in 0..2 {
                shift[i].push(input + madd(own, voice[i], other * voice[1 - i]));
            }

            // the chains
            self.lfo += self.lfo_step;
            if self.lfo >= 1.0 {
                self.lfo -= 1.0;
            }
            let depth = self.depth.at::<RAMP>();
            let moved: [f64; LINES] =
                core::array::from_fn(|i| if depth > 0.0 { depth * (1.0 + sine(self.lfo + i as f64 * (1.0 / LINES as f64))) } else { 0.0 });
            let g_pass = self.pass_gain.at::<RAMP>();
            let color = self.color.at::<RAMP>();
            let gains: [[f64; 2]; 2] = core::array::from_fn(|s| core::array::from_fn(|i| self.tails[s].voice[i].at::<RAMP>()));
            let mut y = [0.0; 2];
            let mut feed = [0.0; 2];
            for (c, chain) in self.chains.iter_mut().enumerate() {
                let (pre, pass, taps, out) = &mut bufs[c];
                let mut v = input;
                if c >= 2 {
                    v = voice[c - 2];
                    for f in &mut chain.shimmer {
                        v = f.run::<RAMP>(v);
                    }
                }
                v *= color;
                for f in &mut chain.color {
                    v = f.run::<RAMP>(v);
                }
                // SAFETY: every delay read below was asserted to lie inside its line.
                unsafe {
                    let delayed = pre.read_unchecked(chain.d_pre);
                    pre.push(v);
                    v = delayed;
                    for i in 0..if c < 2 { 4 } else { 6 } {
                        let z = pass[i].read_unchecked(chain.d_pass[i]);
                        v = pass[i].allpass(g_pass, v, z);
                    }
                    taps.push(v);
                    let per = d.gains[c % 2].len() / LINES;
                    let mut early = 0.0;
                    for (i, &g) in d.gains[c % 2].iter().enumerate() {
                        early = madd(g, read_between(taps, chain.d_taps[i] + moved[i / per]), early);
                    }
                    if c < 2 {
                        y[c] = early;
                        feed[c] = v;
                    } else {
                        for s in 0..2 {
                            let g = gains[s][c - 2];
                            y[s] = madd(g, if s == 0 { out.read_unchecked(chain.d_out) } else { early }, y[s]);
                            feed[s] = madd(g * TAIL_SHARE, v, feed[s]);
                        }
                        out.push(early);
                    }
                }
            }

            // the late tails
            for (s, tail) in self.tails.iter_mut().enumerate() {
                let lines = &mut lines[s];
                let mut out: [f64; LINES] = core::array::from_fn(|i| {
                    // SAFETY: asserted above to lie inside its line, modulated as far as it goes.
                    let z = unsafe { read_between(&lines[i], tail.d_lines[i] + moved[(i + 3) % LINES]) };
                    tail.g_lines[i].at::<RAMP>() * tail.damp[i].run::<RAMP>(z)
                });
                let mut late = 0.0;
                for (i, z) in out.iter().enumerate() {
                    late += if (i + s) % 3 == 0 { -z } else { *z };
                }
                // Householder: every line hears the others
                let mean = 2.0 / LINES as f64 * out.iter().sum::<f64>();
                for (i, z) in out.iter_mut().enumerate() {
                    lines[i].push(feed[s] + *z - mean);
                }
                y[s] = madd(late_gain, late, y[s]);
            }

            let wave = self.tremolo();
            let waves = [wave, if self.am_flip { 1.0 - wave } else { wave }];
            let am = self.am_depth.at::<RAMP>();
            let (dry, wet) = (self.dry.at::<RAMP>(), self.wet.at::<RAMP>());
            for (s, slot) in [(0, &mut *l), (1, &mut *r)] {
                // steps of the wave are rounded off, so they do not click
                self.am_out[s] = madd(self.am_smooth, waves[s] - self.am_out[s], self.am_out[s]);
                let u = madd(d.cross, y[1 - s], y[s]) * (1.0 - am * (1.0 - self.am_out[s]));
                *slot = madd(dry, x[s], wet * u) as f32;
            }
        }
        for (l, b) in self.shift.iter_mut().zip(&shift) {
            l.w = b.w;
        }
        for (chain, (pre, pass, taps, out)) in self.chains.iter_mut().zip(&bufs) {
            chain.pre.w = pre.w;
            chain.taps.w = taps.w;
            chain.out.w = out.w;
            for (l, b) in chain.pass.iter_mut().zip(pass) {
                l.w = b.w;
            }
        }
        for (l, b) in self.tails.iter_mut().flat_map(|t| &mut t.lines).zip(lines.iter().flatten()) {
            l.w = b.w;
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        if !self.have || self.last != p[..params::COUNT] {
            self.last.copy_from_slice(&p[..params::COUNT]);
            self.set(p);
        }
    }
}

impl<const DESIGN: usize> Kernel for Shimmer<DESIGN> {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        let (shift, chains, tails) = Self::lay_out(rate);
        let sum = |l: &[Line]| l.iter().map(|l| l.len).sum::<usize>();
        sum(&shift)
            + chains.iter().map(|c| c.pre.len + sum(&c.pass) + c.taps.len + c.out.len).sum::<usize>()
            + tails.iter().map(|t| sum(&t.lines)).sum::<usize>()
    }
    fn new(rate: f64) -> Self {
        let (shift, chains, tails) = Self::lay_out(rate);
        Shimmer {
            rate,
            fade_len: (math::lround(0.002 * rate) as i32).max(1),
            ramping: 0,
            have: false,
            last: [0.0; params::COUNT],
            shift,
            grains: Default::default(),
            clock: 0.0,
            newest: 0,
            speed: [1.0; 2],
            start: [1.0; 2],
            chains,
            tails,
            feedback: Default::default(),
            pass_gain: Ramp::default(),
            color: Ramp::default(),
            depth: Ramp::default(),
            lfo: 0.0,
            lfo_step: 0.0,
            am: 0.0,
            am_step: 0.0,
            am_wave: 0,
            am_flip: false,
            am_depth: Ramp::default(),
            am_held: [0.0; 2],
            am_out: [0.0; 2],
            am_smooth: 1.0 - math::exp(-1.0 / (0.0005 * rate)),
            random: 0,
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..Self::memory(self.rate)].fill(0.0);
        // `new` allocates nothing, so a fresh kernel is the simplest way back to rest
        *self = Self::new(self.rate);
        self.random = 1;
        self.am_held = [self.draw(), self.draw()];
        self.update(params);
        for i in 0..2 {
            self.grains[i] = [self.start[i]; 2];
        }
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let k = (self.ramping.max(0) as usize).min(BLOCK);
        let (l0, l1) = left.split_at_mut(k);
        let (r0, r1) = right.split_at_mut(k);
        if k > 0 {
            self.run::<true>(memory, l0, r0);
        }
        if !l1.is_empty() {
            self.run::<false>(memory, l1, r1);
        }
        self.ramping -= k as i32;
    }
    /// The longest wait: a shifter's delay, the pre-delay, the all-passes and taps of its chain, the last line.
    fn quiet_seconds(&self) -> f64 {
        let c = &self.chains[2];
        let pass = c.pass.iter().map(|l| l.len).sum::<usize>();
        0.1 + (self.shift[0].len + c.pre.len + pass + c.taps.len + self.tails[1].lines[LINES - 1].len) as f64 / self.rate
    }
}
