// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reverb 2 (C++: effects/Reverb2.h), ported statement by statement.
//!
//! The four tank blocks each contain two all-passes, a damping pair and a
//! modulated delay. The input has four all-passes and a pre-delay. Delay
//! storage is handed in by the host; its sizes follow OscairnConfig.h's
//! SizedConfig rates. Signal state and delay arithmetic is f32; the reference's
//! double intermediates are preserved where they affect rounding.
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices in Reverb2.h's rev2_params order.
pub mod params {
    pub const PREDELAY: usize = 0;
    pub const ROOM_SIZE: usize = 1;
    pub const DECAY_TIME: usize = 2;
    pub const DIFFUSION: usize = 3;
    pub const BUILDUP: usize = 4;
    pub const MODULATION: usize = 5;
    pub const LF_DAMPING: usize = 6;
    pub const HF_DAMPING: usize = 7;
    pub const WIDTH: usize = 8;
    pub const MIX: usize = 9;
    pub const COUNT: usize = 10;
}

// The reference compiler contracts these scalar expressions on AArch64/FMA targets.
#[inline(always)]
fn madd(a: f32, b: f32, c: f32) -> f32 {
    #[cfg(all(feature = "std", any(target_arch = "aarch64", target_feature = "fma")))]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(all(feature = "std", any(target_arch = "aarch64", target_feature = "fma"))))]
    {
        a * b + c
    }
}

#[derive(Clone, Copy, Default)]
struct Line {
    offset: usize,
    len: usize,
    k: usize,
    active: usize,
}

impl Line {
    fn set_len(&mut self, len: i32) {
        self.active = len.clamp(0, self.len as i32 - 1) as usize;
    }

    // Reverb2.h: allpass::process.
    fn allpass(&mut self, m: &mut [f32], input: f32, coeff: f32) -> f32 {
        self.k += 1;
        if self.k >= self.active {
            self.k = 0;
        }
        let at = self.offset + self.k;
        let delayed = m[at];
        let delay_in = madd(-coeff, delayed, input);
        let result = madd(coeff, delay_in, delayed);
        m[at] = delay_in;
        result
    }

    // Reverb2.h: delay::process. The delay allocation is a power of two.
    fn delay(&mut self, m: &mut [f32], input: f32, tap1: i32, tap2: i32, modulation: i32) -> (f32, f32, f32) {
        let mask = self.len as i32 - 1;
        self.k = (self.k + 1) & (self.len - 1);
        let k = self.k as i32;
        let tap_out1 = m[self.offset + ((k - tap1) & mask) as usize];
        let tap_out2 = m[self.offset + ((k - tap2) & mask) as usize];
        let modulation_int = modulation >> 8;
        let modulation_frac1 = modulation & 255;
        let modulation_frac2 = 256 - modulation_frac1;
        let d1 = m[self.offset + ((k - self.active as i32 + modulation_int + 1) & mask) as usize];
        let d2 = m[self.offset + ((k - self.active as i32 + modulation_int) & mask) as usize];
        let multiplier = 1.0f32 / 256.0f32;
        let result = madd(d1, modulation_frac1 as f32, d2 * modulation_frac2 as f32) * multiplier;
        m[self.offset + self.k] = input;
        (result, tap_out1, tap_out2)
    }

    // Reverb2.h: predelay::process.
    fn predelay(&mut self, m: &mut [f32], input: f32, tap: i32) -> f32 {
        self.k += 1;
        if self.k == self.len {
            self.k = 0;
        }
        let mut p = self.k as i32 - tap;
        while p < 0 {
            p += self.len as i32;
        }
        let result = m[self.offset + p as usize];
        m[self.offset + self.k] = input;
        result
    }
}

#[derive(Clone, Copy, Default)]
struct OnePole {
    a0: f32,
}
impl OnePole {
    // Reverb2.h: onepole_filter::process_lowpass/highpass.
    fn lowpass(&mut self, x: f32, c0: f32) -> f32 {
        self.a0 = madd(self.a0, c0, x * (1.0 - c0));
        self.a0
    }
    fn highpass(&mut self, x: f32, c0: f32) -> f32 {
        self.a0 = madd(self.a0, 1.0 - c0, x * c0);
        x - self.a0
    }
}

/// Reverb2.h's lipol<float, 16, true>: a per-sample linear ramp.
#[derive(Clone, Copy)]
struct Lipol {
    v: f32,
    new_v: f32,
    dv: f32,
    first_run: bool,
}
impl Lipol {
    fn new() -> Self {
        Self { v: 0.0, new_v: 0.0, dv: 0.0, first_run: true }
    }
    fn new_value(&mut self, f: f32) {
        self.v = self.new_v;
        self.new_v = f;
        if self.first_run {
            self.v = f;
            self.first_run = false;
        }
        self.dv = (self.new_v - self.v) * (1.0f32 / BLOCK as f32);
    }
    fn process(&mut self) {
        self.v += self.dv;
    }
}

/// lipol_sse<16, false>, with its four SIMD registers written scalarly.
#[derive(Clone, Copy)]
struct BlockLipol {
    line: [f32; BLOCK],
    target: f32,
    current: f32,
}
impl Default for BlockLipol {
    fn default() -> Self {
        Self { line: [0.0; BLOCK], target: 0.0, current: 0.0 }
    }
}
impl BlockLipol {
    // BlockInterpolators.h: set_target_smoothed and updateLine.
    fn set_target_smoothed(&mut self, f: f32) {
        self.current = self.target;
        #[cfg(not(target_os = "linux"))]
        let p1 = 0.25f32 * f;
        let p2 = 0.75f32 * self.target;
        // GCC contracts p1 + p2 on Linux; Apple Clang keeps the separate operations.
        #[cfg(target_os = "linux")]
        let target = madd(f, 0.25f32, p2);
        #[cfg(not(target_os = "linux"))]
        let target = p1 + p2;
        self.target = target;
        self.update_line();
    }
    fn update_line(&mut self) {
        let cs = self.current;
        let dy0 = (self.target - self.current) * 0.25f32;
        let mut dy = [dy0 * 0.25f32, dy0 * 0.5f32, dy0 * 0.75f32, dy0];
        for i in 0..4 {
            for j in 0..4 {
                self.line[i * 4 + j] = cs + dy[j];
            }
            for j in 0..4 {
                dy[j] += dy0;
            }
        }
        self.current = self.target;
    }
}

/// QuadratureOscillators.h: SurgeQuadrOsc<float>.
#[derive(Clone, Copy)]
struct QuadrOsc {
    r: f32,
    i: f32,
    dr: f32,
    di: f32,
}
impl QuadrOsc {
    fn new() -> Self {
        Self { r: 0.0, i: -1.0, dr: 1.0, di: 0.0 }
    }
    fn set_rate(&mut self, w: f32) {
        // GCC promotes these C++ math calls to double on Linux; Apple Clang keeps the float overloads.
        #[cfg(target_os = "linux")]
        {
            self.dr = math::cos(w as f64) as f32;
            self.di = math::sin(w as f64) as f32;
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.dr = math::cosf(w);
            self.di = math::sinf(w);
        }
        let sum = madd(self.r, self.r, self.i * self.i);
        #[cfg(target_os = "linux")]
        {
            let n = 1.0f64 / math::sqrt(sum as f64);
            self.r = (self.r as f64 * n) as f32;
            self.i = (self.i as f64 * n) as f32;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let n = 1.0f32 / math::sqrtf(sum);
            self.r *= n;
            self.i *= n;
        }
    }
    fn process(&mut self) {
        let lr = self.r;
        let li = self.i;
        #[cfg(all(feature = "std", target_os = "linux", any(target_arch = "aarch64", target_feature = "fma")))]
        {
            let r_product = self.dr * lr;
            self.r = (-self.di).mul_add(li, r_product);
            let i_product = self.dr * li;
            self.i = self.di.mul_add(lr, i_product);
        }
        #[cfg(all(target_os = "linux", not(all(feature = "std", any(target_arch = "aarch64", target_feature = "fma")))))]
        {
            self.r = self.dr * lr - self.di * li;
            self.i = self.dr * li + self.di * lr;
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.r = madd(self.dr, lr, -(self.di * li));
            self.i = madd(self.dr, li, self.di * lr);
        }
    }
}

#[derive(Clone, Copy)]
struct Lines {
    input: [Line; 4],
    allpass: [[Line; 2]; 4],
    delay: [Line; 4],
    pre: Line,
    total: usize,
}

fn next_power_of_two(n: usize) -> usize {
    let mut p = 1;
    while p < n {
        p <<= 1;
    }
    p
}

// OscairnConfig.h: SizedConfig and sizedRates. Above the last tier Cfg's
// fallback sizes apply (Reverb2.h: MAX_* and PREDELAY_BUFFER_SIZE*).
fn lines(rate: f64) -> Lines {
    const RATES: [f64; 6] = [44100.0, 48000.0, 88200.0, 96000.0, 176400.0, 192000.0];
    let tier = RATES.iter().copied().find(|&r| rate <= r);
    let (max_allpass, max_delay, predelay) = match tier {
        Some(r) => {
            let ap = (r * 0.0605 * 2.0) as usize + 4;
            let delay = next_power_of_two((r * (0.1788 * 2.0 + 0.005)) as usize + 4);
            (ap, delay, 2 * r as usize + 4)
        }
        None => (16384 * 8, 16384 * 8, 48000 * 8 * 4),
    };
    let mut result = Lines { input: [Line::default(); 4], allpass: [[Line::default(); 2]; 4], delay: [Line::default(); 4], pre: Line::default(), total: 0 };
    let mut offset = 0;
    for line in &mut result.input {
        *line = Line { offset, len: max_allpass, k: 0, active: 1 };
        offset += max_allpass;
    }
    for block in &mut result.allpass {
        for line in block {
            *line = Line { offset, len: max_allpass, k: 0, active: 1 };
            offset += max_allpass;
        }
    }
    for line in &mut result.delay {
        *line = Line { offset, len: max_delay, k: 0, active: 1 };
        offset += max_delay;
    }
    result.pre = Line { offset, len: predelay, k: 0, active: 1 };
    offset += predelay;
    result.total = offset;
    result
}

pub struct Reverb2 {
    rate: f64,
    lines: Lines,
    hf_damper: [OnePole; 4],
    lf_damper: [OnePole; 4],
    tap_time_l: [i32; 4],
    tap_time_r: [i32; 4],
    tap_gain_l: [f32; 4],
    tap_gain_r: [f32; 4],
    state: f32,
    decay_multiply: Lipol,
    diffusion: Lipol,
    buildup: Lipol,
    hf_coefficient: Lipol,
    lf_coefficient: Lipol,
    modulation: Lipol,
    lfo: QuadrOsc,
    last_decay_time: f32,
    ringout_time: i32,
    width: BlockLipol,
    mix: BlockLipol,
    quiet: f64,
}

// Reverb2.h: calc_size's tap times, input all-passes, tank all-passes and delays, in milliseconds.
const TAP_TIME_L_MS: [f32; 4] = [80.3, 59.3, 97.7, 122.6];
const TAP_TIME_R_MS: [f32; 4] = [35.5, 101.6, 73.9, 80.3];
const INPUT_ALLPASS_MS: [f32; 4] = [4.76, 6.81, 10.13, 16.72];
const TANK_ALLPASS_MS: [[f32; 2]; 4] = [[38.2, 53.4], [44.0, 41.0], [48.3, 60.5], [38.9, 42.2]];
const TANK_DELAY_MS: [f32; 4] = [178.8, 126.5, 106.1, 139.4];

impl Reverb2 {
    fn ms_to_samples(ms: f32, scale: f32, rate: f64) -> i32 {
        let samplerate = rate as f32;
        let a = samplerate * ms * 0.001f32;
        let b = a * scale;
        b as i32
    }

    // Reverb2.h: setvars and calc_size.
    fn setvars(&mut self) {
        self.tap_gain_l = [1.5f32 / 4.0, 1.2 / 4.0, 1.0 / 4.0, 0.8 / 4.0];
        self.tap_gain_r = self.tap_gain_l;
        self.calc_size(1.0);
    }

    fn calc_size(&mut self, scale: f32) {
        let rate = self.rate;
        for b in 0..4 {
            self.tap_time_l[b] = Self::ms_to_samples(TAP_TIME_L_MS[b], scale, rate);
            self.tap_time_r[b] = Self::ms_to_samples(TAP_TIME_R_MS[b], scale, rate);
            self.lines.input[b].set_len(Self::ms_to_samples(INPUT_ALLPASS_MS[b], scale, rate));
            self.lines.allpass[b][0].set_len(Self::ms_to_samples(TANK_ALLPASS_MS[b][0], scale, rate));
            self.lines.allpass[b][1].set_len(Self::ms_to_samples(TANK_ALLPASS_MS[b][1], scale, rate));
            self.lines.delay[b].set_len(Self::ms_to_samples(TANK_DELAY_MS[b], scale, rate));
        }
    }

    // OscairnEffects.cpp: EffectOf::quietSeconds for Reverb 2.
    fn update_quiet(&mut self, p: &[f32; MAX_PARAMS]) {
        let pre = math::exp2f(p[params::PREDELAY]);
        let room = math::exp2f(p[params::ROOM_SIZE]);
        self.quiet = 0.1 + pre as f64 + 0.3088 * room as f64;
    }

    fn clear(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..self.lines.total].fill(0.0);
        for line in &mut self.lines.input {
            line.k = 0;
            line.active = 1;
        }
        for block in &mut self.lines.allpass {
            for line in block {
                line.k = 0;
                line.active = 1;
            }
        }
        for line in &mut self.lines.delay {
            line.k = 0;
            line.active = 1;
        }
        self.lines.pre.k = 0;
        self.lines.pre.active = 1;
        self.hf_damper = [OnePole::default(); 4];
        self.lf_damper = [OnePole::default(); 4];
        self.state = 0.0;
        self.decay_multiply = Lipol::new();
        self.diffusion = Lipol::new();
        self.buildup = Lipol::new();
        self.hf_coefficient = Lipol::new();
        self.lf_coefficient = Lipol::new();
        self.modulation = Lipol::new();
        self.lfo = QuadrOsc::new();
        self.last_decay_time = -1.0;
        self.ringout_time = 0;
        self.width = BlockLipol::default();
        self.mix = BlockLipol::default();
        self.setvars();
        self.update_quiet(p);
    }
}

impl Reverb2 {
    // Reverb2.h: update_rtime. Config's temposync ratio is one.
    fn update_rtime(&mut self, p: &[f32; MAX_PARAMS]) {
        let ts = 1.0f32;
        let pdlyt = (math::exp2f(p[params::PREDELAY]) * ts).max(0.1) * 2.0;
        let dcyt = math::exp2f(p[params::DECAY_TIME]).max(1.0) * 2.0;
        let t = (self.rate * (dcyt + pdlyt) as f64) / BLOCK as f64;
        self.ringout_time = (t as f32) as i32; // the reference's t is a float
    }

    pub fn ringout_time(&self) -> i32 {
        self.ringout_time
    }

    fn run(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update_quiet(p);
        let scale = math::exp2f(p[params::ROOM_SIZE]);
        self.calc_size(scale);
        if (p[params::DECAY_TIME] - self.last_decay_time).abs() > 0.001 {
            self.update_rtime(p);
        }
        self.last_decay_time = p[params::DECAY_TIME];

        // The literal in the reference is a double; the assignment back to float is intentional.
        let loop_time_s = (0.5508f64 * scale as f64) as f32;
        let decay = math::powff(0.001, loop_time_s / (4.0 * math::exp2f(p[params::DECAY_TIME])));
        self.decay_multiply.new_value(decay);
        self.diffusion.new_value(0.7 * p[params::DIFFUSION]);
        self.buildup.new_value(0.7 * p[params::BUILDUP]);
        // These two literals are doubles in Reverb2.h, unlike the 0.7f above.
        self.hf_coefficient.new_value((0.8f64 * p[params::HF_DAMPING] as f64) as f32);
        self.lf_coefficient.new_value((0.2f64 * p[params::LF_DAMPING] as f64) as f32);
        let modulation_target = ((p[params::MODULATION] as f64 * self.rate) * (0.001f32 as f64) * (5.0f32 as f64)) as f32;
        self.modulation.new_value(modulation_target);

        // WidthProvider.h: nonlinear width is dbToLinear; Config::dbToLinear uses pow(float, float).
        self.width.set_target_smoothed(math::powff(10.0, p[params::WIDTH] / 20.0));
        self.mix.set_target_smoothed(p[params::MIX]);
        let w = ((2.0f64 * core::f64::consts::PI) * (math::exp2f(-2.0) as f64) / self.rate) as f32;
        self.lfo.set_rate(w);
        let pre_delay = self.rate * (math::exp2f(p[params::PREDELAY]) as f64) * (1.0f32 as f64);
        let pdt = (pre_delay as i32).clamp(1, (self.lines.pre.len as i32).min(48000 * 8 * 3) - 1); // PREDELAY_BUFFER_SIZE_LIMIT

        let mut wet_l = [0.0f32; BLOCK];
        let mut wet_r = [0.0f32; BLOCK];
        let mut input_ap = self.lines.input;
        let mut allpass = self.lines.allpass;
        let mut delays = self.lines.delay;
        let mut pre = self.lines.pre;
        for k in 0..BLOCK {
            let mut input = (left[k] + right[k]) * 0.5f32;
            input = pre.predelay(memory, input, pdt);
            for i in 0..4 {
                input = input_ap[i].allpass(memory, input, self.diffusion.v);
            }
            let mut x = self.state;
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            let lfos = [self.lfo.r, self.lfo.i, -self.lfo.r, -self.lfo.i];
            let hdc = self.hf_coefficient.v.clamp(0.01, 0.99);
            let ldc = self.lf_coefficient.v.clamp(0.01, 0.99);
            for b in 0..4 {
                x += input;
                for c in 0..2 {
                    x = allpass[b][c].allpass(memory, x, self.buildup.v);
                }
                x = self.hf_damper[b].lowpass(x, hdc);
                x = self.lf_damper[b].highpass(x, ldc);
                let modulation = (self.modulation.v * lfos[b] * 256.0f32) as i32;
                let (y, tap_out_l, tap_out_r) = delays[b].delay(memory, x, self.tap_time_l[b], self.tap_time_r[b], modulation);
                x = y;
                out_l = madd(tap_out_l, self.tap_gain_l[b], out_l);
                out_r = madd(tap_out_r, self.tap_gain_r[b], out_r);
                x *= self.decay_multiply.v;
            }
            wet_l[k] = out_l;
            wet_r[k] = out_r;
            self.state = x;
            self.decay_multiply.process();
            self.diffusion.process();
            self.buildup.process();
            self.hf_coefficient.process();
            // Reverb2.h does not process _lf_damp_coefficent here; keep that behavior.
            self.lfo.process();
            self.modulation.process();
        }
        self.lines.input = input_ap;
        self.lines.allpass = allpass;
        self.lines.delay = delays;
        self.lines.pre = pre;

        // WidthProvider.h and MidSide.h: only the side is scaled for nonlinear width.
        for k in 0..BLOCK {
            let mid = 0.5f32 * (wet_l[k] + wet_r[k]);
            let side = 0.5f32 * (wet_l[k] - wet_r[k]);
            let side = side * self.width.line[k];
            wet_l[k] = mid + side;
            wet_r[k] = mid - side;
            let m = self.mix.line[k];
            let dry_l = left[k] * (1.0 - m);
            let wet_l_mix = wet_l[k] * m;
            left[k] = dry_l + wet_l_mix;
            let dry_r = right[k] * (1.0 - m);
            let wet_r_mix = wet_r[k] * m;
            right[k] = dry_r + wet_r_mix;
        }
    }
}

impl Kernel for Reverb2 {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        lines(rate).total
    }

    fn new(rate: f64) -> Self {
        let mut result = Reverb2 {
            rate,
            lines: lines(rate),
            hf_damper: [OnePole::default(); 4],
            lf_damper: [OnePole::default(); 4],
            tap_time_l: [0; 4],
            tap_time_r: [0; 4],
            tap_gain_l: [0.0; 4],
            tap_gain_r: [0.0; 4],
            state: 0.0,
            decay_multiply: Lipol::new(),
            diffusion: Lipol::new(),
            buildup: Lipol::new(),
            hf_coefficient: Lipol::new(),
            lf_coefficient: Lipol::new(),
            modulation: Lipol::new(),
            lfo: QuadrOsc::new(),
            last_decay_time: -1.0,
            ringout_time: 0,
            width: BlockLipol::default(),
            mix: BlockLipol::default(),
            quiet: 0.1,
        };
        result.setvars();
        result
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.clear(params, memory);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.run(params, memory, left, right);
    }

    fn quiet_seconds(&self) -> f64 {
        self.quiet
    }
}
