// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mono tank reverbs: Hall D, Room A and Plate A (C++: effects/MonoTankReverb.h). Built on the tank reverb's
//! structure ([`crate::tank`]) with mono-summed input, fitted knot tables for decay time and high-ratio damping
//! ceiling, per-size/type low shelf and level offsets, and two second-order RBJ output shelves.
use crate::hall::{interp, round_f32, Ramp};
use crate::math::{self, PI};
use crate::tank;
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub const TIME_KNOTS: usize = 9;
pub const RATIO_KNOTS: usize = 5;

pub struct Fit {
    pub size_max: usize,
    pub tank: &'static tank::Fit,
    pub time_at: [f64; TIME_KNOTS],
    pub time_scale: [f64; TIME_KNOTS],
    pub damp_corner: f64,
    pub ratio_at: [f64; RATIO_KNOTS],
    pub ratio_hz: [f64; RATIO_KNOTS],
    pub shelf_ratio: [f64; 5],
    pub level_db: [f64; 5],
    pub eq_low_scale: f64,
    pub eq_high_scale: f64,
    pub hpf_hz: f64,
    pub lpf_hz: f64,
}

const HALL_D_TANK: tank::Fit = tank::Fit {
    er_ms: [[0.0, 7.3, 15.9, 23.1, 34.7, 46.2], [2.88, 10.18, 18.78, 25.98, 37.58, 49.08]],
    er_gain: [[0.1997, 0.6263, 0.9976, 0.4265, 0.00063, 0.308], [0.00038, 0.00052, 0.00051, 0.1899, 0.441, 0.00034]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 29.68,
    spread: 0.0,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [5.04, 6.71],
    line1_ms: [55.8, 52.57],
    ap_b_ms: [21.48, 30.11],
    line2_ms: [46.38, 39.73],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[0.2845, -0.8421, 2.0, 0.9135], [0.3193, 0.2555, -1.382, -1.102]],
    cross: 0.1255,
    time_scale: 1.0,
    damp_a: 0.0,
    damp_b: 0.0,
    shelf_hz: 500.0,
    shelf_ratio: 1.0,
    er_level: 0.9203,
    rev_level: 1.482,
    level_db: -12.3,
};

const ROOM_A_TANK: tank::Fit = tank::Fit {
    er_ms: [[0.0, 7.3, 15.9, 23.1, 34.7, 46.2], [2.88, 10.18, 18.78, 25.98, 37.58, 49.08]],
    er_gain: [[0.1407, 0.006516, 0.00056, 1.342, 0.00056, 1.999], [0.00041, 0.0005, 0.03168, 0.03661, 0.00056, 0.00046]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 38.1,
    spread: 0.0,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [6.5, 8.64],
    line1_ms: [71.89, 67.74],
    ap_b_ms: [27.67, 38.79],
    line2_ms: [59.76, 51.19],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[-0.02936, 1.91, 2.0, 1.536], [-0.1177, 0.7878, 2.0, -1.133]],
    cross: 0.2391,
    time_scale: 1.0,
    damp_a: 0.0,
    damp_b: 0.0,
    shelf_hz: 500.0,
    shelf_ratio: 1.0,
    er_level: 0.248,
    rev_level: 1.536,
    level_db: -4.426,
};

const PLATE_A_TANK: tank::Fit = tank::Fit {
    er_ms: [[0.0, 1.1, 2.4, 3.4, 4.7, 5.8], [0.0, 1.1, 2.4, 3.4, 4.7, 5.8]],
    er_gain: [[0.3938, 0.00041, 0.00046, 0.9493, 0.659, 0.8512], [0.6525, 0.2162, 0.6091, 0.5906, 0.7328, 1.026]],
    er_from: [[0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]],
    er_ap_ms: [4.7, 5.3],
    feed_ms: 19.08,
    spread: 0.0,
    in_ap_ms: [3.1, 3.5],
    ap_a_ms: [6.69, 8.9],
    line1_ms: [74.04, 69.76],
    ap_b_ms: [28.5, 39.95],
    line2_ms: [61.55, 52.72],
    ap_a: 0.62,
    ap_b: 0.5,
    in_ap_at_4: 0.65,
    out_line: [[2, 0, 1, 2], [2, 0, 1, 2]],
    out_frac: [[0.0, 0.37, 0.21, 0.63], [0.0, 0.41, 0.27, 0.58]],
    out_gain: [[0.2531, -0.8353, -1.825, -0.2263], [-0.09344, -0.5304, -1.66, 0.744]],
    cross: -0.2926,
    time_scale: 1.0,
    damp_a: 0.0,
    damp_b: 0.0,
    shelf_hz: 200.0,
    shelf_ratio: 1.0,
    er_level: 0.626,
    rev_level: 1.503,
    level_db: -11.25,
};

pub const HALL_D: Fit = Fit {
    size_max: 4,
    tank: &HALL_D_TANK,
    time_at: [1.1, 1.9, 2.7, 3.5, 4.3, 5.5, 9.5, 17.0, 30.0],
    time_scale: [0.964, 0.984, 0.978, 0.932, 0.886, 0.86, 0.825, 0.784, 0.686],
    damp_corner: 0.839,
    ratio_at: [0.0, 0.2, 0.5, 0.8, 1.0],
    ratio_hz: [7721.0, 10810.0, 30440.0, 200000.0, 200000.0],
    shelf_ratio: [1.18, 1.18, 1.18, 1.18, 1.18],
    level_db: [0.0, 0.0, 0.0, 0.0, 0.0],
    eq_low_scale: 1.13,
    eq_high_scale: 0.87,
    hpf_hz: 69.7,
    lpf_hz: 11650.0,
};

pub const ROOM_A: Fit = Fit {
    size_max: 4,
    tank: &ROOM_A_TANK,
    time_at: [1.1, 1.9, 2.7, 3.5, 4.3, 5.5, 9.5, 17.0, 30.0],
    time_scale: [0.946, 0.981, 1.015, 0.965, 0.912, 0.878, 0.749, 0.651, 0.572],
    damp_corner: 0.539,
    ratio_at: [0.0, 0.2, 0.5, 0.6, 1.0],
    ratio_hz: [3400.0, 3400.0, 5956.0, 9524.0, 180460.0],
    shelf_ratio: [0.895, 0.895, 0.895, 0.895, 0.895],
    level_db: [0.0, 0.0, 0.0, 0.0, 0.0],
    eq_low_scale: 1.04,
    eq_high_scale: 1.03,
    hpf_hz: 79.3,
    lpf_hz: 16450.0,
};

pub const PLATE_A: Fit = Fit {
    size_max: 2,
    tank: &PLATE_A_TANK,
    time_at: [1.1, 1.9, 2.7, 3.5, 4.3, 5.5, 9.5, 17.0, 30.0],
    time_scale: [1.017, 1.072, 1.056, 1.035, 1.01, 1.014, 1.063, 1.062, 1.045],
    damp_corner: 0.607,
    ratio_at: [0.0, 0.2, 0.5, 0.8, 1.0],
    ratio_hz: [3710.0, 4993.0, 17346.0, 99400.0, 200000.0],
    shelf_ratio: [0.713, 0.861, 1.046, 1.046, 1.046],
    level_db: [-4.56, 0.0, 0.51, 0.51, 0.51],
    eq_low_scale: 1.07,
    eq_high_scale: 0.85,
    hpf_hz: 20.0,
    lpf_hz: 9710.0,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub time: f64,
    pub size: f64,
    pub initial_delay_ms: f64,
    pub damp_hz: f64,
    pub high_ratio: f64,
    pub eq_low_hz: f64,
    pub eq_low_db: f64,
    pub eq_high_hz: f64,
    pub eq_high_db: f64,
}

/// A second-order RBJ shelf (slope 1, direct form I) whose coefficients ramp linearly, states per side.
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
    fn clear(&mut self) {
        self.x1 = [0.0; 2];
        self.x2 = [0.0; 2];
        self.y1 = [0.0; 2];
        self.y2 = [0.0; 2];
    }
}

struct Core {
    fit: &'static Fit,
    t: tank::Core,
    lo: Shelf,
    hi: Shelf,
    ramping: i32,
}

impl Core {
    fn new(fit: &'static Fit, rate: f64) -> Self {
        Core { fit, t: tank::Core::new(fit.tank, rate), lo: Shelf::default(), hi: Shelf::default(), ramping: 0 }
    }
    fn clear(&mut self, m: &mut [f32]) {
        self.t.clear(m);
        self.lo.clear();
        self.hi.clear();
    }
    fn set(&mut self, q: &Settings) {
        let f = self.fit;
        let now = !self.t.have;
        let ts = tank::Settings {
            time: q.time,
            diffusion: 10.0,
            initial_delay_ms: q.initial_delay_ms,
            hpf: f.hpf_hz,
            lpf: f.lpf_hz,
            reverb_delay_ms: 0.1,
            density: 4.0,
            balance: 0.0,
            high_damp: 1.0,
            mix: 63.0,
            feedback: 0.0,
        };
        self.t.set(&ts);
        let n = self.t.fade_len;
        self.ramping = if now { 0 } else { n };
        let size = math::round(q.size).clamp(0.0, f.size_max as f64) as usize;
        let rate = self.t.rate;
        let pass = 0.5
            * (self.t.d_ap_a[0]
                + self.t.d_line1[0]
                + self.t.d_ap_b[0]
                + self.t.d_line2[0]
                + self.t.d_ap_a[1]
                + self.t.d_line1[1]
                + self.t.d_ap_b[1]
                + self.t.d_line2[1]) as f64
            / rate;
        let time = q.time.clamp(0.3, 30.0);
        let lg = -3.0 * pass / (time * interp(&f.time_at, &f.time_scale, time));
        let shelf_db = 20.0 * lg * (1.0 / f.shelf_ratio[size] - 1.0);
        let hz = 1.0 / (1.0 / (f.damp_corner * q.damp_hz.clamp(1000.0, 20000.0)) + 1.0 / interp(&f.ratio_at, &f.ratio_hz, q.high_ratio.clamp(0.0, 1.0)));
        let g = math::powf(10.0, lg).min(0.995 / math::powf(10.0, shelf_db / 20.0).max(1.0));
        self.t.loop_gain.to(g, n, now);
        for s in 0..2 {
            self.t.damp[s].low_pass(hz, rate, n, now);
            self.t.shelf[s].low_shelf(f.tank.shelf_hz, shelf_db, rate, n, now);
        }
        self.t.level.to(math::powf(10.0, (f.tank.level_db + f.level_db[size]) / 20.0), n, now);
        self.lo.set(false, f.eq_low_scale * q.eq_low_hz.clamp(22.0, 1000.0), q.eq_low_db.clamp(-12.0, 12.0), rate, n, now);
        self.hi.set(true, f.eq_high_scale * q.eq_high_hz.clamp(500.0, 18000.0), q.eq_high_db.clamp(-12.0, 12.0), rate, n, now);
    }
    fn process(&mut self, m: &mut [f32], l: &mut [f32], r: &mut [f32]) {
        let frames = l.len();
        for (li, ri) in l.iter_mut().zip(r.iter_mut()) {
            let mono = 0.5f32 * (*li + *ri);
            *li = mono;
            *ri = mono;
        }
        self.t.process(m, l, r);
        let k = self.ramping.min(frames as i32);
        if k > 0 {
            self.eq::<true>(l, r, 0, k as usize);
        }
        let from = k.max(0) as usize;
        if from < frames {
            self.eq::<false>(l, r, from, frames);
        }
        self.ramping -= k;
    }
    fn eq<const RAMP: bool>(&mut self, l: &mut [f32], r: &mut [f32], from: usize, to: usize) {
        for (li, ri) in l[from..to].iter_mut().zip(&mut r[from..to]) {
            self.lo.step::<RAMP>();
            self.hi.step::<RAMP>();
            *li = self.hi.run(0, self.lo.run(0, *li as f64)) as f32;
            *ri = self.hi.run(1, self.lo.run(1, *ri as f64)) as f32;
        }
    }
}

pub mod params {
    pub const TIME: usize = 0;
    pub const SIZE: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const DAMP_FREQ: usize = 3;
    pub const HIGH_RATIO: usize = 4;
    pub const EQ_LOW_FREQ: usize = 5;
    pub const EQ_LOW_GAIN: usize = 6;
    pub const EQ_HIGH_FREQ: usize = 7;
    pub const EQ_HIGH_GAIN: usize = 8;
    pub const COUNT: usize = 9;
}

pub trait MonoTankMode {
    const FIT: &'static Fit;
}

pub struct MonoTankReverb<M: MonoTankMode> {
    core: Core,
    last: Option<Settings>,
    _mode: core::marker::PhantomData<M>,
}

impl<M: MonoTankMode> MonoTankReverb<M> {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let q = Settings {
            time: p[TIME] as f64,
            size: round_f32(p[SIZE]) as f64,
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

impl<M: MonoTankMode> Kernel for MonoTankReverb<M> {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        tank::Core::memory(M::FIT.tank, rate)
    }
    fn new(rate: f64) -> Self {
        MonoTankReverb { core: Core::new(M::FIT, rate), last: None, _mode: core::marker::PhantomData }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.core.clear(memory);
        self.core.t.have = false;
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        self.core.process(memory, left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        0.1 + self.core.t.quiet
    }
}

pub struct HallDMode;
impl MonoTankMode for HallDMode {
    const FIT: &'static Fit = &HALL_D;
}
pub struct RoomAMode;
impl MonoTankMode for RoomAMode {
    const FIT: &'static Fit = &ROOM_A;
}
pub struct PlateAMode;
impl MonoTankMode for PlateAMode {
    const FIT: &'static Fit = &PLATE_A;
}

pub type HallD = MonoTankReverb<HallDMode>;
pub type RoomA = MonoTankReverb<RoomAMode>;
pub type PlateA = MonoTankReverb<PlateAMode>;
