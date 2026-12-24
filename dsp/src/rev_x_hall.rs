// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hall A, rebuilt on the reference's own structure and its measured coefficient and delay tables (oscairn/effects#23).
//!
//! The reference runs at 44.1 kHz; every gain below is its value there, and every delay is in samples at 44.1 kHz.
//! Per side (the right is the left's mirror, with its own values):
//!  - Input: a gain, a first-order high-pass (HPF Cutoff) and a first-order section set by Low Ratio.
//!  - Two cascaded lattice all-passes diffuse it.
//!  - Diffusion crossfades the filtered input against the diffused signal, plus one tap of this side's tank, into the
//!    early-reflection line. Four of that line's taps, moved by Initial Delay, feed the tank.
//!  - The tank is one long line. Its input is the reflections through a lattice all-pass and a first-order filter, plus
//!    its own tap through a first-order filter times the loop gain (Reverb Time).
//!  - The wet sum adds this tank's taps through an output all-pass to taps of both tanks.
//!  - The last sample's wet sum enters a loop: three nested lattice stages and two first-order filters, closed by a line.
//!    The loop's output, with two of the reflection taps, passes a first-order section (LPF Cutoff) to the output.
//!
//! Reverb Time sets the loop gain and the lattice, tap and loop gains; Room Size every read position and nothing else;
//! Initial Delay the reflection taps; Diffusion the crossfade; HPF and LPF Cutoff their sections; High Ratio the tank's
//! two filters and the loop's first; Low Ratio the input's second section and the loop's second; Decay two of the
//! reflection taps' gains and where all four sit. Each setting is a step of the reference's own tables (`rev_x_hall_data.rs`), measured on it at
//! every step of every parameter; Reverb Time and Room Size were also measured together and act independently.
//! An output gate mutes the tail after about 4 s below -123 dB, as the reference's does. Coefficients ramp over 2 ms
//! after a change; delays move at once. At rates other than 44.1 kHz the delays scale and the first-order sections keep
//! their poles, zeros and gain at the same frequencies.
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

include!("rev_x_hall_data.rs");

/// The reference's rate: the tables' delays are samples at this rate.
const RATE: f64 = 44100.0;
const RAMP_S: f64 = 0.002;
/// The output gate: while the louder side's output is above `GATE_LEVEL` its hold is pulled to -1; in silence it
/// climbs by `GATE_RISE` a sample (about 4 s from -1 to 0), and once it reaches 0 the output fades by `GATE_RELEASE`
/// a sample. Above the threshold its level test wraps with the level's binary fraction, as the reference's does.
const GATE_LEVEL: f64 = 32762.0 / 32768.0;
const GATE_RISE: f64 = 12173.0 / 2147483648.0;
const GATE_RELEASE: f64 = 32766.0 / 32768.0;

/// A side's coefficients, by role.
pub mod c {
    pub const IN_GAIN: usize = 0;
    // input high-pass: y = 2 (x b0 + x1 b1 + y1 a1)
    pub const HP: usize = 1;
    // the input's second section (Low Ratio), the same form
    pub const IN2: usize = 4;
    // first all-pass: d its line's tap, x its input; written 2 (d WD + x WX), out 2 (d OD + x OX), and
    // 2 (d OD + x OXW) for the second stage's write
    pub const A1_WD: usize = 7;
    pub const A1_WX: usize = 8;
    pub const A1_OD: usize = 9;
    pub const A1_OX: usize = 10;
    pub const A1_OXW: usize = 11;
    // second all-pass: written 2 (d WD + u WX) from the first's write output, out 2 (d OD + v OX) from its other output
    pub const A2_WD: usize = 12;
    pub const A2_WX: usize = 13;
    pub const A2_OD: usize = 14;
    pub const A2_OX: usize = 15;
    // the reflection line's input: x DRY + 2 WET (y DIFF + t TANK)
    pub const ER_DRY: usize = 16;
    pub const ER_WET: usize = 17;
    pub const ER_DIFF: usize = 18;
    pub const ER_TANK: usize = 19;
    // the reflection sum: e0 E0 + e1 E1 + E23 (e2 E2 + e3 E3)
    pub const E0: usize = 20;
    pub const E1: usize = 21;
    pub const E23: usize = 22;
    pub const E2: usize = 23;
    pub const E3: usize = 24;
    // the tank's input all-pass, as the first
    pub const TA_WD: usize = 25;
    pub const TA_WX: usize = 26;
    pub const TA_OD: usize = 27;
    pub const TA_OX: usize = 28;
    // its first-order filter
    pub const TG: usize = 29;
    // the tank's own tap's filter and the loop gain
    pub const FB: usize = 32;
    pub const FB_GAIN: usize = 35;
    // the output all-pass's input: four taps and the reflection-feed tap
    pub const S0: usize = 36;
    pub const S_T: usize = 40;
    pub const OA_WD: usize = 41;
    pub const OA_WX: usize = 42;
    pub const OA_OD: usize = 43;
    pub const OA_OX: usize = 44;
    // the wet sum: OA o + OWN (g OWN_G + two own taps) + X2 (two of the other tank's taps) + X4 (four more)
    pub const W_OA: usize = 45;
    pub const W_OWN: usize = 46;
    pub const W_OWN_G: usize = 47;
    pub const W_OWN_T: usize = 48;
    pub const W_X2: usize = 50;
    pub const W_X2_T: usize = 51;
    pub const W_X4: usize = 53;
    pub const W_X4_T: usize = 54;
    // the loop: three stages of four gains each (see `Core::tick`)
    pub const L1: usize = 58;
    pub const L2: usize = 62;
    pub const L3: usize = 66;
    // two first-order filters
    pub const F1: usize = 70;
    pub const F2: usize = 73;
    // the closing line's input: last wet sum, filtered loop
    pub const CL_WET: usize = 76;
    pub const CL_F: usize = 77;
    // the loop's output: last wet sum, filtered loop; then with the reflections' second pair
    pub const MX_WET: usize = 78;
    pub const MX_F: usize = 79;
    pub const V_E: usize = 80;
    pub const V_R: usize = 81;
    // the output section (LPF Cutoff) and the mix of its input and output
    pub const WF: usize = 82;
    pub const P_V: usize = 85;
    pub const P_W: usize = 86;
    pub const COUNT: usize = 87;
    /// The first-order sections, each `[b0, b1, a1]`.
    pub const SECTIONS: [usize; 7] = [HP, IN2, TG, FB, F1, F2, WF];
}

/// A side's delays (samples at 44.1 kHz), by role.
pub mod d {
    pub const A1: usize = 0;
    pub const A2: usize = 1;
    pub const ER: usize = 2; // four taps
    pub const T_ER: usize = 6;
    pub const TA: usize = 7;
    pub const FB: usize = 8;
    pub const S: usize = 9; // three taps
    pub const OA: usize = 12;
    pub const OWN: usize = 13; // two taps
    pub const X2: usize = 15; // two taps of the other tank
    pub const X4: usize = 17; // four taps of the other tank
    pub const J: usize = 21;
    pub const K: usize = 22;
    pub const L: usize = 23;
    pub const M: usize = 24;
    pub const COUNT: usize = 25;
}

/// A side's lines: the first all-pass, the second, the reflections, the tank's input all-pass, the tank, the output
/// all-pass and the loop's four. Their capacities (`CAPACITY`) are the longest delay read from each.
const LINES: usize = 10;
const TANK: usize = 4;

/// The settings as table indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Index {
    pub time: usize,
    pub diffusion: usize,
    pub delay: usize,
    pub hpf: usize,
    pub lpf: usize,
    pub size: usize,
    pub high: usize,
    pub low: usize,
    pub decay: usize,
}

impl Index {
    /// From the plugin's values (seconds, ms, Hz, ratios), to the nearest step of the reference's value tables.
    pub fn from_values(p: &[f32]) -> Index {
        let t = p[0] as f64;
        let time = if t <= 5.0 {
            (t - 0.3) * 10.0
        } else if t <= 14.0 {
            47.0 + (t - 5.0) * 2.0
        } else {
            65.0 + t - 14.0
        };
        let hz = |v: f32, lo: usize, hi: usize| -> usize {
            let l = math::ln(v as f64);
            (lo..=hi).min_by(|&a, &b| (math::ln(HZ[a] as f64) - l).abs().total_cmp(&(math::ln(HZ[b] as f64) - l).abs())).unwrap()
        };
        let r = |v: f32, lo: f64, hi: f64| math::round(v as f64).clamp(lo, hi) as usize;
        Index {
            time: math::round(time).clamp(0.0, 69.0) as usize,
            diffusion: r(p[1], 0.0, 10.0),
            delay: math::round((p[2] as f64 - 0.1) * 127.0 / 199.9).clamp(0.0, 127.0) as usize,
            hpf: hz(p[3], 0, 52),
            lpf: hz(p[4], 34, 60),
            size: r(p[5], 0.0, 31.0),
            high: r(p[6] * 10.0, 1.0, 10.0),
            low: r(p[7] * 10.0, 1.0, 14.0),
            decay: r(p[8], 0.0, 63.0),
        }
    }
}

/// Every coefficient and delay of a setting, at 44.1 kHz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voicing {
    pub c: [[f64; c::COUNT]; 2],
    pub d: [[u32; d::COUNT]; 2],
}

impl Voicing {
    pub fn of(q: Index) -> Voicing {
        let mut v = Voicing { c: [[0.0; c::COUNT]; 2], d: [[0; d::COUNT]; 2] };
        for s in 0..2 {
            for k in 0..c::COUNT {
                v.c[s][k] = BASE[s][k] as f64 / 32768.0;
            }
            for (roles, row) in [
                (&TIME_ROLES[..], &BY_TIME[q.time][s][..]),
                (&DIFFUSION_ROLES[..], &BY_DIFFUSION[q.diffusion][s][..]),
                (&HPF_ROLES[..], &BY_HPF[q.hpf][s][..]),
                (&LPF_ROLES[..], &BY_LPF[q.lpf - 34][s][..]),
                (&HIGH_ROLES[..], &BY_HIGH[q.high - 1][s][..]),
                (&LOW_ROLES[..], &BY_LOW[q.low - 1][s][..]),
                (&DECAY_ROLES[..], &BY_DECAY[q.decay][s][..]),
            ] {
                for (&k, &x) in roles.iter().zip(row) {
                    v.c[s][k] = x as f64 / 32768.0;
                }
            }
            for k in 0..d::COUNT {
                v.d[s][k] = BY_SIZE[q.size][s][k];
            }
            // Decay moves the reflections, but never the first of them before the initial delay, nor any to less
            // than a sample. shortcut: the three parts are rounded each, the reference rounds their sum, so a tap can
            // land a sample off (4 of 555 measured settings); fit the parts' fractions if that ever matters.
            let shift = DECAY_SHIFT[q.decay][s].max(INITIAL_MIN - BY_SIZE[q.size][s][d::ER] as i32);
            for k in 0..4 {
                v.d[s][d::ER + k] = (v.d[s][d::ER + k] as i32 + BY_DELAY[q.delay] as i32 + shift).max(1) as u32;
            }
        }
        v
    }
}

/// A first-order section `y = 2 (x b0 + x1 b1 + y1 a1)` designed at 44.1 kHz, moved to `ratio` times that rate with
/// its pole and zero matched and its gain kept at DC (at Nyquist when its zero sits at DC).
fn retime(s: [f64; 3], ratio: f64) -> [f64; 3] {
    if ratio == 1.0 {
        return s;
    }
    let [b0, b1, a1] = s;
    let p = 2.0 * a1;
    let move_root = |r: f64| if r > 0.0 && r < 1.0 { math::powf(r, 1.0 / ratio) } else { r };
    let p2 = move_root(p);
    if b0 == 0.0 {
        let g = 2.0 * b1 / (1.0 - p);
        return [0.0, g * (1.0 - p2) / 2.0, p2 / 2.0];
    }
    let z = -b1 / b0;
    let z2 = move_root(z);
    let at = if (1.0 - z).abs() < 1e-9 { -1.0 } else { 1.0 };
    let h = 2.0 * (b0 + b1 * at) / (1.0 - p * at);
    let n0 = 2.0 * (1.0 - z2 * at) / (1.0 - p2 * at);
    let b0n = h / n0;
    [b0n, -z2 * b0n, p2 / 2.0]
}

/// The kernel's state, one side.
#[derive(Clone, Copy, Debug, Default)]
struct Side {
    x1: [f64; 7],
    y1: [f64; 7],
    wet: f64,
    out: f64,
}

/// Hall A on the reference's structure.
pub struct Core {
    ratio: f64,
    mask: usize,
    pos: usize,
    base: [[usize; LINES]; 2],
    del: [[usize; d::COUNT]; 2],
    cur: [[f64; c::COUNT]; 2],
    step: [[f64; c::COUNT]; 2],
    ramp_left: i32,
    ramp_n: i32,
    side: [Side; 2],
    hold: f64,
    gate: f64,
    have: bool,
}

impl Core {
    fn layout(rate: f64) -> ([[usize; LINES]; 2], usize) {
        let ratio = rate / RATE;
        let mut base = [[0; LINES]; 2];
        let mut at = 0;
        for s in 0..2 {
            for k in 0..LINES {
                base[s][k] = at;
                at += math::ceil(CAPACITY[s][k] as f64 * ratio) as usize + 2;
            }
        }
        (base, at.next_power_of_two())
    }
    pub fn memory(rate: f64) -> usize {
        Self::layout(rate).1
    }
    pub fn new(rate: f64) -> Core {
        let (base, n) = Self::layout(rate);
        Core {
            ratio: rate / RATE,
            mask: n - 1,
            pos: 0,
            base,
            del: [[1; d::COUNT]; 2],
            cur: [[0.0; c::COUNT]; 2],
            step: [[0.0; c::COUNT]; 2],
            ramp_left: 0,
            ramp_n: math::ceil(RAMP_S * rate) as i32,
            side: [Side::default(); 2],
            hold: 0.0,
            gate: 0.0,
            have: false,
        }
    }
    pub fn clear(&mut self, m: &mut [f32]) {
        m.fill(0.0);
        self.side = [Side::default(); 2];
        self.hold = 0.0;
        self.gate = 0.0;
        self.have = false;
    }
    /// Sets a voicing; the coefficients ramp unless it is the first.
    pub fn set(&mut self, v: &Voicing) {
        let mut t = v.c;
        for s in 0..2 {
            for &k in c::SECTIONS.iter() {
                let r = retime([t[s][k], t[s][k + 1], t[s][k + 2]], self.ratio);
                t[s][k..k + 3].copy_from_slice(&r);
            }
            for k in 0..d::COUNT {
                self.del[s][k] = (math::round(v.d[s][k] as f64 * self.ratio) as usize).max(1);
            }
        }
        if !self.have {
            self.cur = t;
            self.ramp_left = 0;
            self.have = true;
            return;
        }
        for s in 0..2 {
            for k in 0..c::COUNT {
                self.step[s][k] = (t[s][k] - self.cur[s][k]) / self.ramp_n as f64;
            }
        }
        self.ramp_left = self.ramp_n;
    }

    pub fn process(&mut self, m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        // every ring index is masked, so this makes the unchecked accesses in `tick` sound
        assert!(m.len() > self.mask);
        for i in 0..left.len() {
            if self.ramp_left > 0 {
                for s in 0..2 {
                    for k in 0..c::COUNT {
                        self.cur[s][k] += self.step[s][k];
                    }
                }
                self.ramp_left -= 1;
            }
            let (l, r) = self.tick(m, left[i] as f64, right[i] as f64);
            left[i] = l as f32;
            right[i] = r as f32;
        }
    }

    #[inline(always)]
    fn at(&self, m: &[f32], i: usize) -> f64 {
        // SAFETY: `process` asserts `m.len() > mask`, and `i & mask <= mask`.
        unsafe { *m.get_unchecked(i & self.mask) as f64 }
    }
    #[inline(always)]
    fn tap(&self, m: &[f32], s: usize, line: usize, d: usize) -> f64 {
        self.at(m, self.pos + self.base[s][line] + self.del[s][d])
    }
    #[inline(always)]
    fn put(&self, m: &mut [f32], s: usize, line: usize, x: f64) {
        // SAFETY: as in `at`.
        unsafe { *m.get_unchecked_mut((self.pos + self.base[s][line]) & self.mask) = x as f32 }
    }

    /// One sample: every tap is read before any line is written.
    fn tick(&mut self, m: &mut [f32], in_l: f64, in_r: f64) -> (f64, f64) {
        let mut out = [0.0; 2];
        let mut writes = [[0.0; LINES]; 2];
        for s in 0..2 {
            let k = &self.cur[s];
            let st = self.side[s];
            let mut x1 = st.x1;
            let mut y1 = st.y1;
            // first-order section j (index into SECTIONS) on input x
            let mut sec = |j: usize, at: usize, x: f64| -> f64 {
                let y = 2.0 * (x * k[at] + x1[j] * k[at + 1] + y1[j] * k[at + 2]);
                x1[j] = x;
                y1[j] = y;
                y
            };
            let a = 4.0 * k[c::IN_GAIN] * if s == 0 { in_l } else { in_r };
            let x = sec(0, c::HP, a);
            let x = sec(1, c::IN2, x);
            // diffusion
            let d1 = self.tap(m, s, 0, d::A1);
            writes[s][0] = 2.0 * (d1 * k[c::A1_WD] + x * k[c::A1_WX]);
            let u = 2.0 * (d1 * k[c::A1_OD] + x * k[c::A1_OXW]);
            let v = 2.0 * (d1 * k[c::A1_OD] + x * k[c::A1_OX]);
            let d2 = self.tap(m, s, 1, d::A2);
            writes[s][1] = 2.0 * (d2 * k[c::A2_WD] + u * k[c::A2_WX]);
            let y = 2.0 * (d2 * k[c::A2_OD] + v * k[c::A2_OX]);
            let t = self.tap(m, s, TANK, d::T_ER);
            writes[s][2] = x * k[c::ER_DRY] + k[c::ER_WET] * 2.0 * (y * k[c::ER_DIFF] + t * k[c::ER_TANK]);
            // reflections into the tank
            let e = [0, 1, 2, 3].map(|j| self.tap(m, s, 2, d::ER + j));
            let e23 = e[2] * k[c::E2] + e[3] * k[c::E3];
            let es = e[0] * k[c::E0] + e[1] * k[c::E1] + k[c::E23] * e23;
            let ta = self.tap(m, s, 3, d::TA);
            writes[s][3] = 2.0 * (ta * k[c::TA_WD] + es * k[c::TA_WX]);
            let f = 2.0 * (ta * k[c::TA_OD] + es * k[c::TA_OX]);
            let g = sec(2, c::TG, f);
            let b = [0, 1, 2].map(|j| self.tap(m, s, TANK, d::S + j));
            let fb = self.tap(m, s, TANK, d::FB);
            let h = sec(3, c::FB, fb);
            writes[s][TANK] = g + k[c::FB_GAIN] * h;
            // wet sum
            let so = b[0] * k[c::S0] + b[1] * k[c::S0 + 1] + b[2] * k[c::S0 + 2] + fb * k[c::S0 + 3] + t * k[c::S_T];
            let oa = self.tap(m, s, 5, d::OA);
            writes[s][5] = 2.0 * (oa * k[c::OA_WD] + so * k[c::OA_WX]);
            let o = 2.0 * (oa * k[c::OA_OD] + so * k[c::OA_OX]);
            let own = g * k[c::W_OWN_G] + self.tap(m, s, TANK, d::OWN) * k[c::W_OWN_T] + self.tap(m, s, TANK, d::OWN + 1) * k[c::W_OWN_T + 1];
            let n = 1 - s;
            // the other tank's taps, at this side's delays
            let far = |j: usize| self.at(m, self.pos + self.base[n][TANK] + self.del[s][j]);
            let x2 = (0..2).map(|j| far(d::X2 + j) * k[c::W_X2_T + j]).sum::<f64>();
            let x4 = (0..4).map(|j| far(d::X4 + j) * k[c::W_X4_T + j]).sum::<f64>();
            let wet = k[c::W_OA] * o + k[c::W_OWN] * own + k[c::W_X2] * x2 + k[c::W_X4] * x4;
            // the loop, fed by the last sample's wet sum
            let (j, kk, l, mm) = (self.tap(m, s, 6, d::J), self.tap(m, s, 7, d::K), self.tap(m, s, 8, d::L), self.tap(m, s, 9, d::M));
            writes[s][6] = 2.0 * (j * k[c::L1] + kk * k[c::L1 + 1]);
            let p1 = 2.0 * (j * k[c::L1 + 2] + kk * k[c::L1 + 3]);
            writes[s][7] = 2.0 * (p1 * k[c::L2] + l * k[c::L2 + 1]);
            let p2 = 2.0 * (p1 * k[c::L2 + 2] + l * k[c::L2 + 3]);
            writes[s][9] = 2.0 * (mm * k[c::L3] + p2 * k[c::L3 + 1]);
            let p3 = 2.0 * (mm * k[c::L3 + 2] + p2 * k[c::L3 + 3]);
            let q1 = sec(4, c::F1, p3);
            let q2 = sec(5, c::F2, q1);
            writes[s][8] = 2.0 * (st.wet * k[c::CL_WET] + q2 * k[c::CL_F]);
            let mx = st.wet * k[c::MX_WET] + q2 * k[c::MX_F];
            let vv = 2.0 * (e23 * k[c::V_E] + 2.0 * mx * k[c::V_R]);
            let w = sec(6, c::WF, vv);
            let pre = vv * k[c::P_V] + w * k[c::P_W];
            out[s] = OUT_GAIN[s] * st.out;
            self.side[s] = Side { x1, y1, wet, out: pre };
        }
        // the gate, from this sample's outputs; it scales them from the next
        let level = 256.0 * self.side[0].out.abs().max(self.side[1].out.abs()).min(1.0);
        let t = GATE_LEVEL + level + 1.0;
        let loud = t - 2.0 * math::floor(t * 0.5) < 1.0;
        self.hold = (self.hold + GATE_RISE - if loud { 1.0 } else { 0.0 }).clamp(-1.0, 0.0);
        self.gate = if self.hold < 0.0 { -1.0 } else { GATE_RELEASE * self.gate };
        for s in 0..2 {
            self.side[s].out *= self.gate;
        }
        for s in 0..2 {
            for (line, &x) in writes[s].iter().enumerate() {
                self.put(m, s, line, x);
            }
        }
        self.pos = self.pos.wrapping_sub(1) & self.mask;
        (out[0], out[1])
    }
}

/// Hall A as a kernel: its parameters, in the C++ effect's order (Reverb Time s, Diffusion, Initial Delay ms, HPF Hz,
/// LPF Hz, Room Size, High Ratio, Low Ratio, Decay).
pub struct RevXHall {
    core: Core,
    last: Option<Index>,
    quiet: f64,
}

impl RevXHall {
    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        let q = Index::from_values(&p[..9]);
        if self.last == Some(q) {
            return;
        }
        self.last = Some(q);
        let v = Voicing::of(q);
        self.core.set(&v);
        let longest = v.d.iter().flatten().copied().max().unwrap_or(0);
        self.quiet = 0.1 + longest as f64 / RATE;
    }
}

impl Kernel for RevXHall {
    const PARAMS: usize = 9;
    fn memory(rate: f64) -> usize {
        Core::memory(rate)
    }
    fn new(rate: f64) -> Self {
        RevXHall { core: Core::new(rate), last: None, quiet: 0.1 }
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
        self.quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values the converter writes for every step of the reference's tables map back to that step.
    #[test]
    fn values_map_to_their_steps() {
        let base = [3.5f32, 10.0, 67.8, 90.0, 5600.0, 29.0, 0.8, 0.7, 55.0];
        let at = |k: usize, v: f32| {
            let mut p = base;
            p[k] = v;
            Index::from_values(&p)
        };
        for i in 0..70usize {
            let s = if i <= 47 {
                (3.0 + i as f64) / 10.0
            } else if i <= 65 {
                5.0 + 0.5 * (i - 47) as f64
            } else {
                14.0 + (i - 65) as f64
            };
            assert_eq!(at(0, s as f32).time, i);
        }
        for j in 0..128usize {
            assert_eq!(at(2, (0.1 + 199.9 * j as f64 / 127.0) as f32).delay, j);
        }
        for j in 0..53 {
            assert_eq!(at(3, HZ[j]).hpf, j);
        }
        for j in 34..61 {
            assert_eq!(at(4, HZ[j]).lpf, j);
        }
        for j in 1..=10 {
            assert_eq!(at(6, j as f32 / 10.0).high, j);
        }
        for j in 1..=14 {
            assert_eq!(at(7, j as f32 / 10.0).low, j);
        }
    }

    /// Every delay of every setting fits its line.
    #[test]
    fn delays_fit_their_lines() {
        for size in 0..32 {
            for delay in [0, 127] {
                let q = Index { time: 0, diffusion: 0, delay, hpf: 0, lpf: 34, size, high: 1, low: 1, decay: 0 };
                let v = Voicing::of(q);
                for s in 0..2 {
                    for k in 0..d::COUNT {
                        let line = [0, 1, 2, 2, 2, 2, 4, 3, 4, 4, 4, 4, 5, 4, 4, 9, 9, 9, 9, 9, 9, 6, 7, 8, 9][k];
                        let cap = if (d::X2..d::J).contains(&k) { CAPACITY[1 - s][TANK] } else { CAPACITY[s][line] };
                        assert!(v.d[s][k] >= 1 && v.d[s][k] <= cap, "size {size} delay {delay} side {s} role {k}");
                    }
                }
            }
        }
    }
}
