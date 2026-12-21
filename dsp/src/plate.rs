// SPDX-License-Identifier: AGPL-3.0-or-later
//! Neutral Oscairn Plate reverb (Slice 10). The input is mono-summed, delayed and diffused;
//! two cross-fed tank loops provide the wet stereo tail. Tank constants and decay/damping laws
//! are reused from `monotank::PLATE_A` and `tank::Fit`; Plate A itself is not changed.
use crate::eq;
use crate::hall::{self, FirstOrder, Line, LineBuf, Ramp};
use crate::math::{self, PI};
use crate::monotank;
use crate::tank;
use crate::{Kernel, BLOCK, MAX_PARAMS};

// Slice 10 task text: the neutral input diffuser's four short delays and two gains.
const INPUT_AP_MS: [f64; 4] = [4.7, 3.6, 12.7, 9.3];
const INPUT_AP_GAIN: [f64; 2] = [0.75, 0.625];
// The parameter table's Initial Delay maximum (plugin/src/tables.rs:92).
const MAX_INITIAL_MS: f64 = 200.0;

pub mod params {
    pub const TIME: usize = 0;
    pub const PLATE_TYPE: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const DAMP_FREQ: usize = 3;
    pub const HIGH_RATIO: usize = 4;
    pub const EQ_LOW_FREQ: usize = 5;
    pub const EQ_LOW_GAIN: usize = 6;
    pub const EQ_HIGH_FREQ: usize = 7;
    pub const EQ_HIGH_GAIN: usize = 8;
    pub const COUNT: usize = 9;
}

#[derive(Clone, Copy, Default)]
struct Lines {
    pre: Line,
    input: [Line; 4],
    ap_a: [Line; 2],
    line1: [Line; 2],
    ap_b: [Line; 2],
    line2: [Line; 2],
    total: usize,
}

fn plate_fit() -> &'static tank::Fit {
    monotank::PLATE_A.tank
}

fn alloc_line(offset: &mut usize, ms: f64, rate: f64) -> Line {
    // Two guard samples keep every rounded delay inside its line (hall.rs's Line convention).
    let len = (math::ceil(ms * 0.001 * rate) as usize + 2).max(2);
    *offset += len;
    Line { len, w: 0 }
}

fn make_lines(rate: f64) -> Lines {
    let f = plate_fit();
    let mut lines = Lines::default();
    let mut offset = 0;
    lines.pre = alloc_line(&mut offset, MAX_INITIAL_MS, rate);
    for (i, line) in lines.input.iter_mut().enumerate() {
        *line = alloc_line(&mut offset, INPUT_AP_MS[i], rate);
    }
    for s in 0..2 {
        lines.ap_a[s] = alloc_line(&mut offset, f.ap_a_ms[s], rate);
        lines.line1[s] = alloc_line(&mut offset, f.line1_ms[s], rate);
        lines.ap_b[s] = alloc_line(&mut offset, f.ap_b_ms[s], rate);
        lines.line2[s] = alloc_line(&mut offset, f.line2_ms[s], rate);
    }
    lines.total = offset;
    lines
}

impl Lines {
    fn clear(&mut self) {
        self.pre.w = 0;
        for line in &mut self.input {
            line.w = 0;
        }
        for lines in [&mut self.ap_a, &mut self.line1, &mut self.ap_b, &mut self.line2] {
            for line in lines {
                line.w = 0;
            }
        }
    }
}

struct Buffers<'a> {
    pre: LineBuf<'a>,
    input: [LineBuf<'a>; 4],
    ap_a: [LineBuf<'a>; 2],
    line1: [LineBuf<'a>; 2],
    ap_b: [LineBuf<'a>; 2],
    line2: [LineBuf<'a>; 2],
}

impl<'a> Buffers<'a> {
    fn take(lines: &Lines, m: &mut &'a mut [f32]) -> Self {
        let pre = LineBuf::take(lines.pre, m);
        let input = [LineBuf::take(lines.input[0], m), LineBuf::take(lines.input[1], m), LineBuf::take(lines.input[2], m), LineBuf::take(lines.input[3], m)];
        let ap_a = [LineBuf::take(lines.ap_a[0], m), LineBuf::take(lines.ap_a[1], m)];
        let line1 = [LineBuf::take(lines.line1[0], m), LineBuf::take(lines.line1[1], m)];
        let ap_b = [LineBuf::take(lines.ap_b[0], m), LineBuf::take(lines.ap_b[1], m)];
        let line2 = [LineBuf::take(lines.line2[0], m), LineBuf::take(lines.line2[1], m)];
        Buffers { pre, input, ap_a, line1, ap_b, line2 }
    }

    fn commit(&self, lines: &mut Lines) {
        lines.pre.w = self.pre.w;
        for i in 0..4 {
            lines.input[i].w = self.input[i].w;
        }
        for s in 0..2 {
            lines.ap_a[s].w = self.ap_a[s].w;
            lines.line1[s].w = self.line1[s].w;
            lines.ap_b[s].w = self.ap_b[s].w;
            lines.line2[s].w = self.line2[s].w;
        }
    }
}

// Safe delayed read; delays are clamped at the line boundary as well as when parameters change.
fn sample(buf: &LineBuf, d: usize) -> f64 {
    let len = buf.buf.len();
    let d = d.clamp(1, len - 1);
    let at = if buf.w >= d { buf.w - d } else { buf.w + len - d };
    buf.buf[at] as f64
}

/// Second-order RBJ shelf (slope 1, direct form I) whose coefficients ramp linearly, states per side.
/// Reuses `monotank::Shelf`'s ramp pattern so output EQ moves stay click-free over `fade_len`.
#[derive(Clone, Copy, Debug, Default)]
struct Shelf {
    b0: Ramp,
    b1: Ramp,
    b2: Ramp,
    a1: Ramp,
    a2: Ramp,
    x1: [f64; 2],
    x2: [f64; 2],
    y1: [f64; 2],
    y2: [f64; 2],
}

impl Shelf {
    fn set(&mut self, high: bool, hz: f64, g_db: f64, rate: f64, n: i32, now: bool) {
        let a = math::powf(10.0, g_db / 40.0);
        let w0 = 2.0 * PI * hz.min(0.45 * rate) / rate;
        let c = math::cos(w0);
        let s_a = 2.0 * math::sqrt(a) * math::sin(w0) / 2.0 * math::sqrt(2.0);
        let s = if high { -1.0 } else { 1.0 };
        let c0 = a * ((a + 1.0) - s * (a - 1.0) * c + s_a);
        let c1 = s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * c);
        let c2 = a * ((a + 1.0) - s * (a - 1.0) * c - s_a);
        let d0 = (a + 1.0) + s * (a - 1.0) * c + s_a;
        let d1 = -s * 2.0 * ((a - 1.0) + s * (a + 1.0) * c);
        let d2 = (a + 1.0) + s * (a - 1.0) * c - s_a;
        self.b0.to(c0 / d0, n, now);
        self.b1.to(c1 / d0, n, now);
        self.b2.to(c2 / d0, n, now);
        self.a1.to(d1 / d0, n, now);
        self.a2.to(d2 / d0, n, now);
    }

    #[inline]
    fn step<const RAMP: bool>(&mut self) {
        if RAMP {
            self.b0.next();
            self.b1.next();
            self.b2.next();
            self.a1.next();
            self.a2.next();
        }
    }

    #[inline]
    fn run(&mut self, s: usize, x: f64) -> f64 {
        let y = self.b0.v * x + self.b1.v * self.x1[s] + self.b2.v * self.x2[s] - self.a1.v * self.y1[s] - self.a2.v * self.y2[s];
        self.x2[s] = self.x1[s];
        self.x1[s] = x;
        self.y2[s] = self.y1[s];
        self.y1[s] = y;
        y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    time: f64,
    plate_type: usize,
    initial_delay_ms: f64,
    damp_hz: f64,
    high_ratio: f64,
    eq_low_hz: f64,
    eq_low_db: f64,
    eq_high_hz: f64,
    eq_high_db: f64,
}

pub struct OscairnPlate {
    core: Core,
    last: Option<Settings>,
}

struct Core {
    fit: &'static tank::Fit,
    rate: f64,
    fade_len: i32,
    lines: Lines,
    damp: [FirstOrder; 2],
    shelf: [FirstOrder; 2],
    loop_gain: Ramp,
    rev_g: Ramp,
    level: Ramp,
    cross_g: Ramp,
    d_pre: usize,
    d_input: [usize; 4],
    d_ap_a: [usize; 2],
    d_line1: [usize; 2],
    d_ap_b: [usize; 2],
    d_line2: [usize; 2],
    d_out: [[usize; 4]; 2],
    out_src: [[usize; 4]; 2],
    have: bool,
    ramping: i32,
    quiet: f64,
    plate_type: usize,
    lo: Shelf,
    hi: Shelf,
}
impl Core {
    fn new(rate: f64) -> Core {
        Core {
            fit: plate_fit(),
            rate,
            // MonoTankReverb.h: every gain and coefficient ramps over 5 ms.
            fade_len: (math::lround(0.005 * rate) as i32).max(1),
            lines: make_lines(rate),
            damp: Default::default(),
            shelf: Default::default(),
            loop_gain: Ramp::default(),
            rev_g: Ramp::default(),
            level: Ramp::default(),
            cross_g: Ramp::default(),
            d_pre: 1,
            d_input: [1; 4],
            d_ap_a: [1; 2],
            d_line1: [1; 2],
            d_ap_b: [1; 2],
            d_line2: [1; 2],
            d_out: [[1; 4]; 2],
            out_src: [[0; 4]; 2],
            have: false,
            ramping: 0,
            quiet: 0.1,
            plate_type: 0,
            lo: Shelf::default(),
            hi: Shelf::default(),
        }
    }

    fn clear(&mut self, m: &mut [f32]) {
        m.fill(0.0);
        self.lines.clear();
        for s in 0..2 {
            self.damp[s].clear();
            self.shelf[s].clear();
        }
        self.lo = Shelf::default();
        self.hi = Shelf::default();
        self.loop_gain = Ramp::default();
        self.rev_g = Ramp::default();
        self.level = Ramp::default();
        self.cross_g = Ramp::default();
        self.have = false;
        self.ramping = 0;
        self.quiet = 0.1;
    }

    fn set(&mut self, q: &Settings) {
        let now = !self.have;
        self.have = true;
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let f = self.fit;
        // MonoTankReverb.h's Plate A laws are the source for decay, damping and EQ offsets.
        let laws = monotank::PLATE_A;
        let kind = q.plate_type.min(laws.size_max);
        self.plate_type = q.plate_type;
        let rate = self.rate;
        // tank.rs: delays keep their 44.1 kHz length in seconds at other rates.
        let d = |ms: f64, cap: usize| math::lround(math::round(ms / 1000.0 * eq::DESIGN_RATE) / eq::DESIGN_RATE * rate).clamp(1, cap as i64) as usize;
        self.d_pre = d(q.initial_delay_ms.clamp(0.1, MAX_INITIAL_MS), self.lines.pre.cap());
        for i in 0..4 {
            self.d_input[i] = d(INPUT_AP_MS[i], self.lines.input[i].cap());
        }
        for s in 0..2 {
            self.d_ap_a[s] = d(f.ap_a_ms[s], self.lines.ap_a[s].cap());
            self.d_line1[s] = d(f.line1_ms[s], self.lines.line1[s].cap());
            self.d_ap_b[s] = d(f.ap_b_ms[s], self.lines.ap_b[s].cap());
            self.d_line2[s] = d(f.line2_ms[s], self.lines.line2[s].cap());
        }
        for s in 0..2 {
            for k in 0..4 {
                let w = f.out_line[s][k];
                let side = if w < 2 { s } else { 1 - s };
                let len = if w & 1 != 0 { self.d_line2[side] } else { self.d_line1[side] };
                self.d_out[s][k] = math::lround(f.out_frac[s][k] * len as f64).max(1) as usize;
                self.out_src[s][k] = 2 * side + (w & 1);
            }
        }
        let pass = 0.5
            * (self.d_ap_a[0] + self.d_line1[0] + self.d_ap_b[0] + self.d_line2[0] + self.d_ap_a[1] + self.d_line1[1] + self.d_ap_b[1] + self.d_line2[1])
                as f64
            / rate;
        let time = q.time.clamp(0.3, 30.0);
        let lg = -3.0 * pass / (time * hall::interp(&laws.time_at, &laws.time_scale, time));
        let shelf_db = 20.0 * lg * (1.0 / laws.shelf_ratio[kind] - 1.0);
        let hz = 1.0
            / (1.0 / (laws.damp_corner * q.damp_hz.clamp(1000.0, 20000.0)) + 1.0 / hall::interp(&laws.ratio_at, &laws.ratio_hz, q.high_ratio.clamp(0.0, 1.0)));
        let g = math::powf(10.0, lg).min(0.995 / math::powf(10.0, shelf_db / 20.0).max(1.0));
        self.loop_gain.to(g, n, now);
        self.rev_g.to(f.rev_level, n, now);
        self.level.to(math::powf(10.0, (f.level_db + laws.level_db[kind]) / 20.0), n, now);
        self.cross_g.to(f.cross, n, now);
        for s in 0..2 {
            self.damp[s].low_pass(hz, rate, n, now);
            self.shelf[s].low_shelf(f.shelf_hz, shelf_db, rate, n, now);
        }
        // Output shelf ranges are the existing Plate parameter ranges (tables.rs:95-98).
        self.lo.set(false, q.eq_low_hz.clamp(22.0, 1000.0), q.eq_low_db.clamp(-12.0, 12.0), rate, n, now);
        self.hi.set(true, q.eq_high_hz.clamp(500.0, 18000.0), q.eq_high_db.clamp(-12.0, 12.0), rate, n, now);
        self.quiet = 0.1 + q.initial_delay_ms / 1000.0 + q.time;
    }
}
impl Core {
    fn process(&mut self, m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let frames = left.len() as i32;
        let k = self.ramping.min(frames);
        if k > 0 {
            self.run::<true>(m, left, right, 0, k as usize);
        }
        let from = k.max(0) as usize;
        if from < left.len() {
            self.run::<false>(m, left, right, from, left.len());
        }
        self.ramping -= k;
    }

    #[inline]
    fn at<const RAMP: bool>(r: &mut Ramp) -> f64 {
        if RAMP {
            r.next()
        } else {
            r.v
        }
    }

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32], from: usize, to: usize) {
        let mut b = Buffers::take(&self.lines, &mut m);
        let f = self.fit;
        let (d_pre, d_input, d_ap_a, d_line1, d_ap_b, d_line2, d_out, out_src) =
            (self.d_pre, self.d_input, self.d_ap_a, self.d_line1, self.d_ap_b, self.d_line2, self.d_out, self.out_src);
        let plate_type = self.plate_type;
        for k in from..to {
            let mono = 0.5f32 * (left[k] + right[k]);
            let mut x = sample(&b.pre, d_pre);
            b.pre.push(mono as f64);
            let input_gain = INPUT_AP_GAIN[if plate_type == 0 { 0 } else { 1 }];
            for i in 0..4 {
                let z = sample(&b.input[i], d_input[i]);
                x = b.input[i].allpass(input_gain, x, z);
            }
            let gl = Self::at::<RAMP>(&mut self.loop_gain);
            let rg = Self::at::<RAMP>(&mut self.rev_g);
            let lv = Self::at::<RAMP>(&mut self.level);
            let cg = Self::at::<RAMP>(&mut self.cross_g);
            let back = [sample(&b.line2[0], d_line2[0]), sample(&b.line2[1], d_line2[1])];
            for s in 0..2 {
                let mut a = x + gl * back[1 - s];
                let z = sample(&b.ap_a[s], d_ap_a[s]);
                a = b.ap_a[s].allpass(f.ap_a, a, z);
                let mut v = sample(&b.line1[s], d_line1[s]);
                b.line1[s].push(a);
                v = self.damp[s].run::<RAMP>(v);
                v = self.shelf[s].run::<RAMP>(v);
                let z = sample(&b.ap_b[s], d_ap_b[s]);
                v = b.ap_b[s].allpass(f.ap_b, v, z);
                b.line2[s].push(v);
            }
            let taps = [&b.line1[0], &b.line2[0], &b.line1[1], &b.line2[1]];
            let mut t = [0.0; 2];
            for s in 0..2 {
                for tap in 0..4 {
                    t[s] += f.out_gain[s][tap] * sample(taps[out_src[s][tap]], d_out[s][tap]);
                }
            }
            self.lo.step::<RAMP>();
            self.hi.step::<RAMP>();
            let yl = self.hi.run(0, self.lo.run(0, rg * (t[0] - cg * t[1]) * lv)) as f32;
            let yr = self.hi.run(1, self.lo.run(1, rg * (t[1] - cg * t[0]) * lv)) as f32;
            left[k] = yl;
            right[k] = yr;
        }
        b.commit(&mut self.lines);
    }
}

impl OscairnPlate {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let q = Settings {
            time: p[TIME] as f64,
            plate_type: hall::round_f32(p[PLATE_TYPE]).clamp(0.0, 2.0) as usize,
            initial_delay_ms: p[INITIAL_DELAY] as f64,
            damp_hz: p[DAMP_FREQ] as f64,
            high_ratio: p[HIGH_RATIO] as f64,
            eq_low_hz: p[EQ_LOW_FREQ] as f64,
            eq_low_db: p[EQ_LOW_GAIN] as f64,
            eq_high_hz: p[EQ_HIGH_FREQ] as f64,
            eq_high_db: p[EQ_HIGH_GAIN] as f64,
        };
        if self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        self.core.set(&q);
    }
}

impl Kernel for OscairnPlate {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        make_lines(rate).total
    }

    fn new(rate: f64) -> Self {
        OscairnPlate { core: Core::new(rate), last: None }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.last = None;
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        self.core.process(memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.core.quiet
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 16384;
    const MEMORY: usize = 65536;

    fn params() -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        p[params::TIME] = 2.4;
        p[params::PLATE_TYPE] = 1.0;
        p[params::INITIAL_DELAY] = 12.7;
        p[params::DAMP_FREQ] = 8000.0;
        p[params::HIGH_RATIO] = 0.8;
        p[params::EQ_LOW_FREQ] = 80.0;
        p[params::EQ_LOW_GAIN] = -1.0;
        p[params::EQ_HIGH_FREQ] = 2500.0;
        p[params::EQ_HIGH_GAIN] = 1.0;
        p
    }

    fn run_blocks(
        kernel: &mut OscairnPlate,
        p: &[f32; MAX_PARAMS],
        memory: &mut [f32],
        blocks: usize,
        impulse: bool,
        out_l: &mut [f32; FRAMES],
        out_r: &mut [f32; FRAMES],
    ) {
        for block in 0..blocks {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            if impulse && block == 0 {
                l[0] = 1.0;
            }
            kernel.process(p, 120.0, memory, &mut l, &mut r);
            out_l[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&l);
            out_r[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&r);
        }
    }

    fn render(p: &[f32; MAX_PARAMS], rate: f64, blocks: usize, impulse: bool) -> ([f32; FRAMES], [f32; FRAMES]) {
        assert!(blocks * BLOCK <= FRAMES);
        let n = OscairnPlate::memory(rate);
        assert!(n <= MEMORY);
        let mut kernel = OscairnPlate::new(rate);
        let mut memory = [0.0f32; MEMORY];
        kernel.initialize(p, &mut memory[..n]);
        let (mut out_l, mut out_r) = ([0.0; FRAMES], [0.0; FRAMES]);
        run_blocks(&mut kernel, p, &mut memory[..n], blocks, impulse, &mut out_l, &mut out_r);
        (out_l, out_r)
    }

    fn energy(x: &[f32]) -> f64 {
        x.iter().fold(0.0, |sum, &v| sum + v as f64 * v as f64)
    }

    fn band_energy(x: &[f32], hz: f64, rate: f64) -> f64 {
        let c = 2.0 * math::cos(2.0 * core::f64::consts::PI * hz / rate);
        let (mut s1, mut s2) = (0.0, 0.0);
        for &v in x {
            let s0 = v as f64 + c * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        s1 * s1 + s2 * s2 - c * s1 * s2
    }

    fn high_band_ratio(l: &[f32], r: &[f32], rate: f64) -> f64 {
        let low = band_energy(l, 1000.0, rate) + band_energy(r, 1000.0, rate);
        let high = band_energy(l, 8000.0, rate) + band_energy(r, 8000.0, rate);
        if low > 0.0 {
            high / low
        } else {
            0.0
        }
    }

    #[test]
    fn impulse_is_finite_audible_stereo_and_silence_is_silent() {
        let p = params();
        let (l, r) = render(&p, 48000.0, FRAMES / BLOCK, true);
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
        assert!(l.iter().chain(r.iter()).any(|&x| x.abs() > 1.0e-6));
        assert!(l.iter().zip(r.iter()).any(|(&a, &b)| (a - b).abs() > 1.0e-6));
        let (silent_l, silent_r) = render(&p, 48000.0, FRAMES / BLOCK, false);
        assert!(silent_l.iter().chain(silent_r.iter()).all(|&x| x == 0.0));
    }

    #[test]
    fn longer_reverb_time_has_a_longer_tail() {
        let mut short = params();
        short[params::TIME] = 0.3;
        let mut long = short;
        long[params::TIME] = 8.0;
        let (sl, sr) = render(&short, 48000.0, FRAMES / BLOCK, true);
        let (ll, lr) = render(&long, 48000.0, FRAMES / BLOCK, true);
        let tail = FRAMES - 4096;
        let short_energy = energy(&sl[tail..]) + energy(&sr[tail..]);
        let long_energy = energy(&ll[tail..]) + energy(&lr[tail..]);
        assert!(long_energy > short_energy * 2.0, "short={short_energy}, long={long_energy}");
    }

    #[test]
    fn lower_high_ratio_and_damping_frequency_remove_highs_faster() {
        let mut ratio_low = params();
        ratio_low[params::HIGH_RATIO] = 0.0;
        let mut ratio_high = ratio_low;
        ratio_high[params::HIGH_RATIO] = 1.0;
        let (rl, rr) = render(&ratio_low, 48000.0, FRAMES / BLOCK, true);
        let (rh_l, rh_r) = render(&ratio_high, 48000.0, FRAMES / BLOCK, true);
        let low = high_band_ratio(&rl[4096..], &rr[4096..], 48000.0);
        let high = high_band_ratio(&rh_l[4096..], &rh_r[4096..], 48000.0);
        assert!(high > low * 1.05, "ratio low={low}, high={high}");

        let mut damp_low = params();
        damp_low[params::DAMP_FREQ] = 1000.0;
        let mut damp_high = damp_low;
        damp_high[params::DAMP_FREQ] = 20000.0;
        let (dl, dr) = render(&damp_low, 48000.0, FRAMES / BLOCK, true);
        let (dh_l, dh_r) = render(&damp_high, 48000.0, FRAMES / BLOCK, true);
        let low = high_band_ratio(&dl[4096..], &dr[4096..], 48000.0);
        let high = high_band_ratio(&dh_l[4096..], &dh_r[4096..], 48000.0);
        assert!(high > low * 1.05, "damp low={low}, high={high}");
    }

    #[test]
    fn plate_type_changes_the_impulse_response() {
        let mut bright = params();
        bright[params::PLATE_TYPE] = 0.0;
        let mut warm = bright;
        warm[params::PLATE_TYPE] = 1.0;
        let (bl, br) = render(&bright, 48000.0, FRAMES / BLOCK, true);
        let (wl, wr) = render(&warm, 48000.0, FRAMES / BLOCK, true);
        assert!(bl.iter().zip(br.iter()).chain(wl.iter().zip(wr.iter())).all(|(a, b)| a.is_finite() && b.is_finite()));
        assert!(bl.iter().zip(wl.iter()).any(|(&a, &b)| (a - b).abs() > 1.0e-6) || br.iter().zip(wr.iter()).any(|(&a, &b)| (a - b).abs() > 1.0e-6));
    }

    #[test]
    fn output_shelves_shape_low_and_high_bands() {
        let mut base = params();
        base[params::EQ_LOW_FREQ] = 1000.0;
        base[params::EQ_LOW_GAIN] = 0.0;
        base[params::EQ_HIGH_FREQ] = 8000.0;
        base[params::EQ_HIGH_GAIN] = 0.0;
        let mut low_cut = base;
        low_cut[params::EQ_LOW_GAIN] = -12.0;
        let mut low_boost = base;
        low_boost[params::EQ_LOW_GAIN] = 12.0;
        let (lcl, lcr) = render(&low_cut, 48000.0, FRAMES / BLOCK, true);
        let (llb, lrb) = render(&low_boost, 48000.0, FRAMES / BLOCK, true);
        let cut = band_energy(&lcl[4096..], 1000.0, 48000.0) + band_energy(&lcr[4096..], 1000.0, 48000.0);
        let boost = band_energy(&llb[4096..], 1000.0, 48000.0) + band_energy(&lrb[4096..], 1000.0, 48000.0);
        assert!(boost > cut, "low shelf cut={cut}, boost={boost}");

        let mut high_cut = base;
        high_cut[params::EQ_HIGH_GAIN] = -12.0;
        let mut high_boost = base;
        high_boost[params::EQ_HIGH_GAIN] = 12.0;
        let (hcl, hcr) = render(&high_cut, 48000.0, FRAMES / BLOCK, true);
        let (hlb, hrb) = render(&high_boost, 48000.0, FRAMES / BLOCK, true);
        let cut = band_energy(&hcl[4096..], 8000.0, 48000.0) + band_energy(&hcr[4096..], 8000.0, 48000.0);
        let boost = band_energy(&hlb[4096..], 8000.0, 48000.0) + band_energy(&hrb[4096..], 8000.0, 48000.0);
        assert!(boost > cut, "high shelf cut={cut}, boost={boost}");
    }

    #[test]
    fn parameter_extremes_overflow_and_rates_stay_finite() {
        let min = [0.3, 0.0, 0.1, 1000.0, 0.0, 22.0, -12.0, 500.0, -12.0];
        let max = [30.0, 2.0, 200.0, 20000.0, 1.0, 1000.0, 12.0, 18000.0, 12.0];
        let overflow = [31.0, 3.0, 201.0, 20001.0, 2.0, 1001.0, 13.0, 18001.0, 13.0];
        for rate in [44100.0, 96000.0] {
            for values in [min, max, overflow] {
                let mut p = params();
                p[..params::COUNT].copy_from_slice(&values[..params::COUNT]);
                let (l, r) = render(&p, rate, 32, true);
                assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()), "rate={rate}, values={values:?}");
                let (silent_l, silent_r) = render(&p, rate, 32, false);
                assert!(silent_l.iter().chain(silent_r.iter()).all(|&x| x == 0.0));
            }
        }
    }

    #[test]
    fn initialize_replays_the_same_response() {
        let p = params();
        let rate = 44100.0;
        let n = OscairnPlate::memory(rate);
        assert!(n <= MEMORY);
        let mut kernel = OscairnPlate::new(rate);
        let mut memory = [0.0f32; MEMORY];
        let (mut first_l, mut first_r) = ([0.0; FRAMES], [0.0; FRAMES]);
        let (mut second_l, mut second_r) = ([0.0; FRAMES], [0.0; FRAMES]);
        kernel.initialize(&p, &mut memory[..n]);
        run_blocks(&mut kernel, &p, &mut memory[..n], 32, true, &mut first_l, &mut first_r);
        kernel.initialize(&p, &mut memory[..n]);
        run_blocks(&mut kernel, &p, &mut memory[..n], 32, true, &mut second_l, &mut second_r);
        assert_eq!(first_l, second_l);
        assert_eq!(first_r, second_r);
    }

    #[test]
    fn shelf_gain_jump_ramps_smoothly_without_step_discontinuity() {
        let rate = 48000.0;
        let n = OscairnPlate::memory(rate);
        assert!(n <= MEMORY);
        let warmup_blocks = 128;
        let switch_blocks = 32;
        let total_blocks = warmup_blocks + switch_blocks;
        for (slot, hz, freq_slot, shelf_hz) in
            [(params::EQ_LOW_GAIN, 100.0, params::EQ_LOW_FREQ, 500.0), (params::EQ_HIGH_GAIN, 1000.0, params::EQ_HIGH_FREQ, 500.0)]
        {
            let mut p = params();
            p[params::EQ_LOW_GAIN] = 0.0;
            p[params::EQ_HIGH_GAIN] = 0.0;
            p[freq_slot] = shelf_hz;
            p[slot] = -12.0;

            let mut kernel = OscairnPlate::new(rate);
            let mut memory = [0.0f32; MEMORY];
            kernel.initialize(&p, &mut memory[..n]);

            let mut out_l = [0.0f32; FRAMES];
            let mut out_r = [0.0f32; FRAMES];
            for block in 0..total_blocks {
                if block == warmup_blocks {
                    p[slot] = 12.0;
                }
                let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
                for i in 0..BLOCK {
                    let t = (block * BLOCK + i) as f64 / rate;
                    let s = math::sin(2.0 * PI * hz * t) as f32;
                    l[i] = s;
                    r[i] = s;
                }
                kernel.process(&p, 120.0, &mut memory[..n], &mut l, &mut r);
                out_l[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&l);
                out_r[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&r);
            }

            let total_frames = total_blocks * BLOCK;
            let split = warmup_blocks * BLOCK;
            assert!(out_l[..total_frames].iter().chain(&out_r[..total_frames]).all(|x| x.is_finite()));

            // After the 5 ms (240-sample) ramp settles, peak level must be clearly boosted over pre-switch.
            let pre_peak = out_l[split - 512..split].iter().chain(&out_r[split - 512..split]).fold(0.0f32, |m, &v| m.max(v.abs()));
            let post_peak = out_l[total_frames - 512..total_frames].iter().chain(&out_r[total_frames - 512..total_frames]).fold(0.0f32, |m, &v| m.max(v.abs()));
            assert!(pre_peak > 1.0e-3, "slot={slot}: pre_peak={pre_peak}");
            assert!(post_peak > pre_peak * 4.0, "slot={slot}: pre_peak={pre_peak}, post_peak={post_peak}");

            // At the switch boundary, a ramped shelf has no single-sample jump exceeding normal post-ramp slope.
            let post_max_delta = out_l[total_frames - 512..total_frames]
                .windows(2)
                .chain(out_r[total_frames - 512..total_frames].windows(2))
                .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            let boundary_delta = (out_l[split] - out_l[split - 1]).abs().max((out_r[split] - out_r[split - 1]).abs());
            assert!(boundary_delta < post_max_delta, "slot={slot}: boundary_delta={boundary_delta} >= post_max_delta={post_max_delta} (unramped step click)");
        }
    }
}
