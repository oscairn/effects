// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's Channel Strip type (Dynamics parameter set 8): a gate, a compressor and a three-band EQ in
//! series. The compressor is the one the Compressor type has: `comp.rs`'s in the neutral model, `dynamics.rs`'s
//! `CompressorA` in the measured one.
//!
//! The measured gate's gain comes from sample-exact ratios between the processed and the dry output: three straight
//! pieces over the level, open 4 dB over where it is closed. The EQ's laws are exact.
use crate::comp::{self, OscairnCompressor};
use crate::dynamics::{attack_smoother, release_decay, CompressorA};
use crate::eq::{self, DESIGN_RATE};
use crate::hall::Ramp;
use crate::level_comp::{gain_of, half_gain_hz, in_words, ramp_samples, ringing_fall, shelf};
use crate::math::{self, PI};
use crate::sections::{moved, taken, Cascade, Section};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter set 8.
pub mod params {
    pub const GATE_ATTACK: usize = 0;
    pub const GATE_RELEASE: usize = 1;
    pub const GATE_THRESHOLD: usize = 2;
    pub const COMP_ATTACK: usize = 3;
    pub const COMP_RELEASE: usize = 4;
    pub const COMP_THRESHOLD: usize = 5;
    pub const COMP_RATIO: usize = 6;
    pub const OUTPUT: usize = 7;
    pub const LOW_FREQUENCY: usize = 8;
    pub const LOW_GAIN: usize = 9;
    pub const MID_FREQUENCY: usize = 10;
    pub const MID_GAIN: usize = 11;
    pub const MID_WIDTH: usize = 12;
    pub const HIGH_FREQUENCY: usize = 13;
    pub const HIGH_GAIN: usize = 14;
    pub const COUNT: usize = 15;
}

/// The measured gate's gain at a level of 5, 6, 7 and 8 units; between them it is straight.
const GATE_AT: f64 = 5.0;
const GATE_GAIN: [f64; 4] = [0.0, 0.25, 0.75, 1.0];
/// The units of a level at the threshold.
const GATE_UNITS: f64 = 13.2;
const SHELF_Q: f64 = 0.5;
/// The measured strip's compressor starts this much later than the Compressor type's.
const THRESHOLD_DB: f32 = 3.01;

fn measured_gate(units: f64) -> f64 {
    let at = (units - GATE_AT).clamp(0.0, 3.0);
    let i = (at as usize).min(2);
    GATE_GAIN[i] + (at - i as f64) * (GATE_GAIN[i + 1] - GATE_GAIN[i])
}

/// The words of the lowest shelves' boosts put a pole on 1, and the instrument keeps an offset after a sound. Here it
/// leaves, slower than anything heard.
fn leaking(s: Section) -> Section {
    let [b0, b1, b2, a1, a2] = s;
    if 1.0 + a1 + a2 > 1e-9 {
        return s;
    }
    let leak = 1.0 - 2.0 * PI * 0.5 / DESIGN_RATE;
    [b0, b1, b2, -(leak + a2), leak * a2]
}

/// The gate: a held peak, the gain it gives and that gain smoothed by the attack.
struct Gate<const MEASURED: bool> {
    rate: f64,
    /// The peak follower's two stages.
    level: [f64; 2],
    fall: f64,
    /// The gain's smoother, the gain and what the smoother heard last.
    smoother: [f64; 2],
    gain: f64,
    heard: f64,
    /// The level the gate is open from.
    open: Ramp,
}
impl<const MEASURED: bool> Gate<MEASURED> {
    fn new(rate: f64) -> Self {
        Gate { rate, level: [0.0; 2], fall: 0.0, smoother: [0.0; 2], gain: 0.0, heard: 0.0, open: Ramp::default() }
    }

    fn update(&mut self, attack_ms: f64, release_ms: f64, threshold_db: f64, now: bool) {
        self.fall = release_decay(release_ms.max(1.0), self.rate);
        self.smoother = attack_smoother(attack_ms.max(0.1), self.rate);
        self.open.to(math::powf(10.0, -threshold_db / 20.0), ramp_samples(self.rate), now);
    }

    /// The gate's gain after it heard a frame.
    #[inline]
    fn next(&mut self, l: f64, r: f64) -> f64 {
        let peak = if MEASURED { 0.5 * (l + r).abs() } else { l.abs().max(r.abs()) };
        self.level[0] = peak.max(self.fall * self.level[0]);
        self.level[1] = peak.max((1.0 - self.fall) * self.level[0] + self.fall * self.level[1]);
        if self.level[0] < 1e-12 {
            self.level = [0.0; 2];
        }
        let over = self.level[1] * self.open.next();
        // The neutral gate opens over the 6 dB under its threshold.
        let want = if MEASURED { measured_gate(GATE_UNITS * over) } else { (2.0 * over - 1.0).clamp(0.0, 1.0) };
        self.gain = self.smoother[0] * (want + self.heard) + self.smoother[1] * self.gain;
        self.heard = want;
        self.gain
    }

    fn at_rest(&self) -> bool {
        self.level[1] == 0.0 && self.gain < 1e-6
    }
}

/// Both channel strips; [`OscairnStrip`] and [`YamahaNoiseGateCompEq`] are its tunings.
pub struct Strip<C: Kernel, const MEASURED: bool> {
    rate: f64,
    gate: Gate<MEASURED>,
    comp: C,
    comp_params: [f32; MAX_PARAMS],
    eq: Cascade<3>,
    output: Ramp,
    /// The output's peak, falling slowly: the EQ can ring.
    ringing: f64,
    fall: f64,
    last: [f32; params::COUNT],
}
/// The neutral strip.
pub type OscairnStrip = Strip<OscairnCompressor, false>;
/// The measured model of the instrument's gate, compressor and EQ.
pub type YamahaNoiseGateCompEq = Strip<CompressorA, true>;

impl<C: Kernel, const MEASURED: bool> Strip<C, MEASURED> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == p[..params::COUNT] {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let v = |i: usize| p[i] as f64;
        self.gate.update(v(params::GATE_ATTACK), v(params::GATE_RELEASE), v(params::GATE_THRESHOLD), now);
        let c = &mut self.comp_params;
        c[comp::params::ATTACK] = p[params::COMP_ATTACK];
        c[comp::params::RELEASE] = p[params::COMP_RELEASE];
        c[comp::params::THRESHOLD] = p[params::COMP_THRESHOLD] + if MEASURED { THRESHOLD_DB } else { 0.0 };
        c[comp::params::RATIO] = p[params::COMP_RATIO];
        // The measured compressor glides to its own output level; the neutral one would jump.
        c[comp::params::OUTPUT] = if MEASURED { p[params::OUTPUT] } else { 0.0 };
        self.output.to(if MEASURED { 1.0 } else { gain_of(v(params::OUTPUT)) }, ramp_samples(self.rate), now);
        let db = |i: usize| v(i).clamp(-24.0, 24.0);
        let width = v(params::MID_WIDTH).max(if MEASURED { 1.0 } else { 0.1 });
        let design = |rate: f64| {
            [
                shelf(half_gain_hz(v(params::LOW_FREQUENCY), db(params::LOW_GAIN), true), SHELF_Q, db(params::LOW_GAIN), false, rate),
                taken(|b| eq::peaking(b, rate, v(params::MID_FREQUENCY), db(params::MID_GAIN), width, false)),
                shelf(half_gain_hz(v(params::HIGH_FREQUENCY), db(params::HIGH_GAIN), false), SHELF_Q, db(params::HIGH_GAIN), true, rate),
            ]
        };
        let mut bands = design(self.rate);
        if MEASURED {
            // The words' steps are heard at low frequencies, so those of 44.1 kHz stay at other rates.
            let [low, mid, high] = design(DESIGN_RATE);
            bands[0] = moved(leaking(in_words(low, 1)), self.rate);
            if self.rate == DESIGN_RATE {
                bands[1] = in_words(mid, 1);
                bands[2] = in_words(high, 4);
            }
        }
        self.eq.set(bands, false, now);
    }
}

impl<C: Kernel, const MEASURED: bool> Kernel for Strip<C, MEASURED> {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        C::memory(rate)
    }

    fn new(rate: f64) -> Self {
        Strip {
            rate,
            gate: Gate::new(rate),
            comp: C::new(rate),
            comp_params: [0.0; MAX_PARAMS],
            eq: Cascade::new(rate),
            output: Ramp::default(),
            ringing: 0.0,
            fall: ringing_fall(rate),
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.gate = Gate::new(self.rate);
        self.eq = Cascade::new(self.rate);
        self.ringing = 0.0;
        self.last = [f32::NAN; params::COUNT];
        self.update(p, true);
        self.comp.initialize(&self.comp_params, memory);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.gate.next(*l as f64, *r as f64) as f32;
            *l *= gain;
            *r *= gain;
        }
        self.comp.process(&self.comp_params, tempo, memory, left, right);
        let mut peak = 0.0f64;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.eq.step();
            let output = self.output.next();
            *l = (output * self.eq.run(0, *l as f64)) as f32;
            *r = (output * self.eq.run(1, *r as f64)) as f32;
            peak = peak.max(l.abs().max(r.abs()) as f64);
        }
        self.ringing = peak.max(self.ringing * self.fall);
    }

    fn at_rest(&self) -> bool {
        self.ringing < 1e-6 && self.gate.at_rest() && self.comp.at_rest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_comp::testing::*;

    /// Everything open and flat.
    fn parameters(set: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        for &(i, v) in [
            (params::GATE_ATTACK, 1.0),
            (params::GATE_RELEASE, 100.0),
            (params::GATE_THRESHOLD, -72.0),
            (params::COMP_ATTACK, 5.0),
            (params::COMP_RELEASE, 100.0),
            (params::COMP_RATIO, 1.0),
            (params::LOW_FREQUENCY, 200.0),
            (params::MID_FREQUENCY, 1000.0),
            (params::MID_WIDTH, 1.0),
            (params::HIGH_FREQUENCY, 5000.0),
        ]
        .iter()
        .chain(set)
        {
            p[i] = v;
        }
        p
    }

    /// The measured compressor's 0 dB of output is 12 dB of gain, as in the Compressor type.
    const OFFSET_DB: [f64; 2] = [0.0, 12.04];

    #[test]
    fn the_gate_is_shut_under_its_threshold_and_open_over_it() {
        for rate in RATES {
            let p = parameters(&[(params::GATE_THRESHOLD, -30.0)]);
            let level = |db: f64| gain_of(db);
            let gains = |db| [gain::<OscairnStrip>(rate, level(db), p), gain::<YamahaNoiseGateCompEq>(rate, level(db), p)];
            assert!(gains(-50.0).iter().all(|&g| g < -100.0), "{:?}", gains(-50.0));
            assert!(gains(-20.0).iter().zip(OFFSET_DB).all(|(&g, o)| (g - o).abs() < 0.1), "{:?}", gains(-20.0));
        }
        assert_eq!([4.0, 5.5, 6.5, 7.5, 9.0].map(measured_gate), [0.0, 0.125, 0.5, 0.875, 1.0]);
    }

    #[test]
    fn the_compressor_and_the_output_level_follow_their_parameters() {
        for rate in RATES {
            let p = parameters(&[(params::COMP_THRESHOLD, -30.0), (params::COMP_RATIO, 4.0)]);
            for g in [gain::<OscairnStrip>, gain::<YamahaNoiseGateCompEq>] {
                assert!(g(rate, 0.5, p) < g(rate, 0.01, p) - 8.0);
            }
            let p = parameters(&[(params::OUTPUT, -12.0)]);
            for (g, offset) in [gain::<OscairnStrip>, gain::<YamahaNoiseGateCompEq>].into_iter().zip(OFFSET_DB) {
                assert!((g(rate, 0.1, p) + 12.0 - offset).abs() < 0.1, "{}", g(rate, 0.1, p));
            }
        }
    }

    #[test]
    fn each_band_moves_its_own_frequencies() {
        for rate in RATES {
            for (index, hz) in [(params::LOW_GAIN, 20.0), (params::MID_GAIN, 1000.0), (params::HIGH_GAIN, 20000.0)] {
                for db in [-12.0, 12.0] {
                    let [p, flat] = [parameters(&[(index, db)]), parameters(&[])];
                    for g in [
                        sine::<OscairnStrip>(rate, hz, 0.02, 2.0, false, |_| p).0 - sine::<OscairnStrip>(rate, hz, 0.02, 2.0, false, |_| flat).0,
                        sine::<YamahaNoiseGateCompEq>(rate, hz, 0.02, 2.0, false, |_| p).0
                            - sine::<YamahaNoiseGateCompEq>(rate, hz, 0.02, 2.0, false, |_| flat).0,
                    ] {
                        assert!((g - db as f64).abs() < 1.0, "{rate} {hz} Hz: {g} not {db}");
                    }
                }
            }
        }
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        let all = [
            parameters(&[
                (params::LOW_FREQUENCY, 32.0),
                (params::LOW_GAIN, 12.0),
                (params::MID_FREQUENCY, 100.0),
                (params::MID_GAIN, 12.0),
                (params::MID_WIDTH, 12.0),
            ]),
            parameters(&[(params::COMP_THRESHOLD, -48.0), (params::COMP_RATIO, 20.0), (params::HIGH_FREQUENCY, 16000.0), (params::HIGH_GAIN, 12.0)]),
        ];
        settles::<OscairnStrip>(&all, 8.0);
        settles::<YamahaNoiseGateCompEq>(&all, 8.0);
    }

    #[test]
    fn parameters_move_without_clicks() {
        let p = parameters(&[]);
        for (index, a, b) in
            [(params::OUTPUT, -24.0, 0.0), (params::LOW_GAIN, -12.0, 0.0), (params::MID_GAIN, -12.0, 0.0), (params::COMP_THRESHOLD, -48.0, 0.0)]
        {
            let s = [steps::<OscairnStrip>(p, index, a, b), steps::<YamahaNoiseGateCompEq>(p, index, a, b)];
            assert!(s.iter().all(|&s| s < 0.01), "parameter {index}: {s:?}");
        }
    }
}
