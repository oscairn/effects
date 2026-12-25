// SPDX-License-Identifier: AGPL-3.0-or-later
//! The EQ plugin's four kernels (C++: effects/FiveBandEq.h, TwoBandEq.h, PartAndMasterEq.h):
//! - [`FiveBandEq`] (mode 1): low and high shelves with a three-band boost/cut network.
//! - [`TwoBandEq`] (mode 2): two switchable sections (off, 6 dB LP/HP, shelf, peak) plus output level.
//! - [`ThreeBandEq`] (mode 3): low shelf, bandwidth-preserving peak and high shelf in series.
//! - [`MasterEq`] (mode 4): five bands in series with shelf/peak switches on bands 1 and 5.
//!
//! All four design at 44.1 kHz and run a rate-matched cascade ([`MatchedCascade`]) at other rates.
use crate::eq::{
    bandpass, highpass1, is_identity, lowpass1, master_high_shelf, mid_widening, network_biquads, peaking, shelf, Biquad, MatchedCascade, DESIGN_RATE,
};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Common machinery for an N-section series EQ with P parameters (C++: `SeriesEq` in PartAndMasterEq.h).
pub(crate) struct SeriesEq<const N: usize, const P: usize> {
    rate: f64,
    pub bands: [Biquad; N],
    pub active: [bool; N],
    pub last: [f32; P],
    pub gain: f32,
    matched: bool,
    cascade: MatchedCascade<N>,
}

impl<const N: usize, const P: usize> SeriesEq<N, P> {
    pub fn new(rate: f64) -> Self {
        let mut cascade = MatchedCascade::default();
        cascade.prepare(rate);
        SeriesEq { rate, bands: [Biquad::default(); N], active: [false; N], last: [0.0; P], gain: 1.0, matched: false, cascade }
    }

    pub fn initialize(&mut self, params: &[f32; MAX_PARAMS], design: impl FnOnce(&mut [Biquad; N], &mut [bool; N], &mut f32, &[f32; P], f64)) {
        for b in &mut self.bands {
            b.reset();
        }
        self.cascade.reset();
        self.last = [f32::NAN; P];
        self.update(params, design);
    }

    pub fn update(&mut self, params: &[f32; MAX_PARAMS], design: impl FnOnce(&mut [Biquad; N], &mut [bool; N], &mut f32, &[f32; P], f64)) {
        let mut changed = false;
        for i in 0..P {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        design(&mut self.bands, &mut self.active, &mut self.gain, &self.last, DESIGN_RATE);
        self.matched = self.rate != DESIGN_RATE;
        if self.matched {
            let mut d: [Option<&Biquad>; N] = [None; N];
            for b in 0..N {
                if self.active[b] {
                    d[b] = Some(&self.bands[b]);
                }
            }
            self.cascade.set(d);
        }
    }

    /// No change of the design is still being worked on.
    pub fn settled(&self) -> bool {
        self.cascade.settled()
    }

    pub fn process(
        &mut self,
        params: &[f32; MAX_PARAMS],
        left: &mut [f32; BLOCK],
        right: &mut [f32; BLOCK],
        design: impl FnOnce(&mut [Biquad; N], &mut [bool; N], &mut f32, &[f32; P], f64),
    ) {
        self.update(params, design);
        if self.matched {
            self.cascade.process(left, right, BLOCK, self.gain as f64);
            return;
        }
        for i in 0..BLOCK {
            let mut l = left[i];
            let mut r = right[i];
            for b in 0..N {
                if self.active[b] {
                    l = self.bands[b].run(0, l);
                    r = self.bands[b].run(1, r);
                }
            }
            left[i] = l * self.gain;
            right[i] = r * self.gain;
        }
    }
}

#[inline]
pub(crate) fn set_active<const N: usize>(bands: &mut [Biquad; N], active: &mut [bool; N], b: usize, on: bool) {
    if on && !active[b] {
        bands[b].reset();
    }
    active[b] = on;
}

/// Five-band EQ (C++: `FiveBandEq`, EQ mode 1).
pub struct FiveBandEq {
    rate: f64,
    shelves: [Biquad; 2],
    peaks: [Biquad; 3],
    weight: [f64; 3],
    role: [i32; 3],
    last: [f32; 14],
    gain: f64,
    matched: bool,
    cascade: MatchedCascade<5>,
}

impl FiveBandEq {
    #[inline]
    fn network(&mut self, ch: usize, x: f64) -> f64 {
        let mut y = x;
        for b in 0..3 {
            if self.role[b] > 0 {
                let f = &mut self.peaks[b];
                let bp = f.b0 * x + f.z1[ch];
                f.z1[ch] = -f.a1 * bp + f.z2[ch];
                f.z2[ch] = f.b2 * x - f.a2 * bp;
                y += self.weight[b] * bp;
            }
        }
        let mut acc = y;
        let mut b0sum = 0.0;
        for b in 0..3 {
            if self.role[b] < 0 {
                acc -= self.weight[b] * self.peaks[b].z1[ch];
                b0sum += self.weight[b] * self.peaks[b].b0;
            }
        }
        let z = acc / (1.0 + b0sum);
        for b in 0..3 {
            if self.role[b] < 0 {
                let f = &mut self.peaks[b];
                let bp = f.b0 * z + f.z1[ch];
                f.z1[ch] = -f.a1 * bp + f.z2[ch];
                f.z2[ch] = f.b2 * z - f.a2 * bp;
            }
        }
        z
    }

    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..14 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        self.matched = self.rate != DESIGN_RATE;
        shelf(&mut self.shelves[0], DESIGN_RATE, self.last[0] as f64, self.last[1] as f64, false);
        shelf(&mut self.shelves[1], DESIGN_RATE, self.last[11] as f64, self.last[12] as f64, true);
        let fi = [3, 6, 9];
        let gi = [4, 7, 10];
        let qi = [2, 5, 8];
        for b in 0..3 {
            let g_db = self.last[gi[b]];
            let g = math::powf(10.0, g_db as f64 / 20.0);
            let was = self.role[b];
            self.role[b] = if g_db > 0.0 {
                1
            } else if g_db < 0.0 {
                -1
            } else {
                0
            };
            self.weight[b] = if self.role[b] > 0 {
                g - 1.0
            } else if self.role[b] < 0 {
                1.0 / g - 1.0
            } else {
                0.0
            };
            if self.role[b] != was {
                self.peaks[b].reset();
            }
            bandpass(&mut self.peaks[b], DESIGN_RATE, self.last[fi[b]] as f64, self.last[qi[b]] as f64);
        }
        self.gain = math::powf(10.0, self.last[13] as f64 / 20.0);
        if self.matched {
            let mut net = [Biquad::default(); 3];
            let nn = network_biquads(&self.peaks, &self.weight, &self.role, &mut net);
            let mut design: [Option<&Biquad>; 5] = [None; 5];
            for i in 0..2 {
                if !is_identity(&self.shelves[i]) {
                    design[i] = Some(&self.shelves[i]);
                }
            }
            for i in 0..nn {
                if !is_identity(&net[i]) {
                    design[2 + i] = Some(&net[i]);
                }
            }
            self.cascade.set(design);
        }
    }
}

impl Kernel for FiveBandEq {
    const PARAMS: usize = 14;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        let mut cascade = MatchedCascade::default();
        cascade.prepare(rate);
        FiveBandEq {
            rate,
            shelves: [Biquad::default(); 2],
            peaks: [Biquad::default(); 3],
            weight: [0.0; 3],
            role: [0; 3],
            last: [0.0; 14],
            gain: 1.0,
            matched: false,
            cascade,
        }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        for b in &mut self.shelves {
            b.reset();
        }
        for b in &mut self.peaks {
            b.reset();
        }
        self.cascade.reset();
        self.last = [f32::NAN; 14];
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        if self.matched {
            self.cascade.process(left, right, BLOCK, self.gain);
            return;
        }
        for i in 0..BLOCK {
            let xl = self.shelves[0].run(0, left[i]);
            let xl = self.shelves[1].run(0, xl);
            left[i] = (self.network(0, xl as f64) * self.gain) as f32;
            let xr = self.shelves[0].run(1, right[i]);
            let xr = self.shelves[1].run(1, xr);
            right[i] = (self.network(1, xr as f64) * self.gain) as f32;
        }
    }

    fn at_rest(&self) -> bool {
        self.cascade.settled()
    }
}

/// Two-band EQ (C++: `TwoBandEq`, EQ mode 2).
pub struct TwoBandEq {
    inner: SeriesEq<2, 9>,
}

fn design_two_band(bands: &mut [Biquad; 2], active: &mut [bool; 2], gain: &mut f32, l: &[f32; 9], rate: f64) {
    for b in 0..2 {
        let t = math::lround(l[b * 4] as f64);
        let f = l[b * 4 + 1] as f64;
        let g = l[b * 4 + 2] as f64;
        let q = l[b * 4 + 3] as f64;
        let was = active[b];
        active[b] = t != 0;
        if active[b] && !was {
            bands[b].reset();
        }
        match t {
            1 => lowpass1(&mut bands[b], rate, f),
            2 => highpass1(&mut bands[b], rate, f),
            3 => shelf(&mut bands[b], rate, f, g, false),
            4 => shelf(&mut bands[b], rate, f, g, true),
            5 => peaking(&mut bands[b], rate, f, g, q, false),
            _ => {}
        }
    }
    *gain = math::powff(10.0, l[8] / 20.0);
}

impl Kernel for TwoBandEq {
    const PARAMS: usize = 9;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        TwoBandEq { inner: SeriesEq::new(rate) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.inner.initialize(params, design_two_band);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.inner.process(params, left, right, design_two_band);
    }

    fn at_rest(&self) -> bool {
        self.inner.settled()
    }
}

/// Three-band EQ (C++: `ThreeBandEq`, EQ mode 3).
pub struct ThreeBandEq {
    inner: SeriesEq<3, 7>,
}

fn design_three_band(bands: &mut [Biquad; 3], active: &mut [bool; 3], gain: &mut f32, l: &[f32; 7], rate: f64) {
    set_active(bands, active, 0, l[1] != 0.0);
    set_active(bands, active, 1, l[3] != 0.0);
    set_active(bands, active, 2, l[6] != 0.0);
    shelf(&mut bands[0], rate, l[0] as f64, l[1] as f64, false);
    let mid_freq = l[2] as f64;
    let mid_gain = l[3] as f64;
    let mid_q = l[4] as f64;
    let qc = mid_q * math::powf(10.0, -mid_gain.abs() / 40.0);
    peaking(&mut bands[1], rate, mid_freq, mid_gain, mid_q * mid_widening(mid_freq, qc), false);
    shelf(&mut bands[2], rate, l[5] as f64, l[6] as f64, true);
    *gain = 1.0;
}

impl Kernel for ThreeBandEq {
    const PARAMS: usize = 7;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        ThreeBandEq { inner: SeriesEq::new(rate) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.inner.initialize(params, design_three_band);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.inner.process(params, left, right, design_three_band);
    }

    fn at_rest(&self) -> bool {
        self.inner.settled()
    }
}

/// Master EQ (C++: `MasterEq`, EQ mode 4).
pub struct MasterEq {
    inner: SeriesEq<5, 17>,
}

fn design_master(bands: &mut [Biquad; 5], active: &mut [bool; 5], gain_out: &mut f32, l: &[f32; 17], rate: f64) {
    let g_idx = [0, 4, 7, 10, 13];
    let f_idx = [1, 5, 8, 11, 14];
    let q_idx = [2, 6, 9, 12, 15];
    for b in 0..5 {
        let g = l[g_idx[b]] as f64;
        let fr = l[f_idx[b]] as f64;
        let q = l[q_idx[b]] as f64;
        set_active(bands, active, b, g != 0.0);
        let peak = (b != 0 && b != 4) || math::lround(l[if b == 0 { 3 } else { 16 }] as f64) == 1;
        if peak {
            peaking(&mut bands[b], rate, fr, g, q, false);
        } else if b == 0 {
            shelf(&mut bands[b], rate, fr, g, false);
        } else {
            master_high_shelf(&mut bands[b], rate, fr, g);
        }
    }
    *gain_out = 1.0;
}

impl Kernel for MasterEq {
    const PARAMS: usize = 17;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        MasterEq { inner: SeriesEq::new(rate) }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        self.inner.initialize(params, design_master);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.inner.process(params, left, right, design_master);
    }

    fn at_rest(&self) -> bool {
        self.inner.settled()
    }
}

/// Built-in neutral 8-band Parametric EQ (`org.oscairn.eq.oscairn`, `no_std`-compatible).
///
/// Parameter layout (`0..41`):
/// - For each band `b = 0..8` at base `b * 5`:
///   - `0`: Enabled (`0` = Off, `1` = On)
///   - `1`: Type (`0` = Low Shelf, `1` = Peak, `2` = High Shelf, `3` = Low-pass 6 dB, `4` = High-pass 6 dB)
///   - `2`: Frequency (`20.0..=20000.0` Hz)
///   - `3`: Gain (`-18.0..=18.0` dB)
///   - `4`: Q (`0.1..=12.0`)
/// - `40`: Output Level (`-24.0..=24.0` dB)
///
/// Disabled bands (and unity-gain shelves/peaks) are skipped completely in the audio loop.
pub struct ParametricEq {
    rate: f64,
    bands: [Biquad; 8],
    active: [bool; 8],
    last: [f32; 41],
    gain: f32,
}

fn rbj_peaking(f: &mut Biquad, rate: f64, hz: f64, gain_db: f64, q: f64) {
    let a = math::powf(10.0, gain_db / 40.0);
    let w0 = 2.0 * math::PI * hz.clamp(20.0, 0.49 * rate) / rate;
    let al = math::sin(w0) / (2.0 * q.clamp(0.1, 12.0));
    let c = math::cos(w0);
    f.set(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a);
}

fn rbj_shelf(f: &mut Biquad, rate: f64, hz: f64, gain_db: f64, q: f64, high: bool) {
    let a = math::powf(10.0, gain_db / 40.0);
    let w0 = 2.0 * math::PI * hz.clamp(20.0, 0.49 * rate) / rate;
    let al = math::sin(w0) / (2.0 * q.clamp(0.1, 12.0));
    let c = math::cos(w0);
    let s2 = 2.0 * math::sqrt(a) * al;
    if high {
        f.set(
            a * ((a + 1.0) + (a - 1.0) * c + s2),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - s2),
            (a + 1.0) - (a - 1.0) * c + s2,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - s2,
        );
    } else {
        f.set(
            a * ((a + 1.0) - (a - 1.0) * c + s2),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - s2),
            (a + 1.0) + (a - 1.0) * c + s2,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - s2,
        );
    }
}

impl ParametricEq {
    fn update(&mut self, params: &[f32; MAX_PARAMS]) {
        let mut changed = false;
        for i in 0..41 {
            let v = params[i];
            changed = changed || v != self.last[i];
            self.last[i] = v;
        }
        if !changed {
            return;
        }
        for b in 0..8 {
            let base = b * 5;
            let enabled = self.last[base] >= 0.5;
            let kind = math::lround(self.last[base + 1] as f64);
            let hz = (self.last[base + 2] as f64).clamp(20.0, 20000.0);
            let gain_db = (self.last[base + 3] as f64).clamp(-18.0, 18.0);
            let q = (self.last[base + 4] as f64).clamp(0.1, 12.0);
            let is_pass = kind == 3 || kind == 4;
            let on = enabled && (is_pass || gain_db != 0.0);
            set_active(&mut self.bands, &mut self.active, b, on);
            if !on {
                continue;
            }
            match kind {
                0 => rbj_shelf(&mut self.bands[b], self.rate, hz, gain_db, q, false),
                1 => rbj_peaking(&mut self.bands[b], self.rate, hz, gain_db, q),
                2 => rbj_shelf(&mut self.bands[b], self.rate, hz, gain_db, q, true),
                3 => lowpass1(&mut self.bands[b], self.rate, hz),
                4 => highpass1(&mut self.bands[b], self.rate, hz),
                _ => self.active[b] = false,
            }
        }
        let out_db = self.last[40].clamp(-24.0, 24.0);
        self.gain = if out_db == 0.0 { 1.0 } else { math::powff(10.0, out_db / 20.0) };
    }
}

impl Kernel for ParametricEq {
    const PARAMS: usize = 41;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        ParametricEq { rate, bands: [Biquad::default(); 8], active: [false; 8], last: [0.0; 41], gain: 1.0 }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        for b in &mut self.bands {
            b.reset();
        }
        self.active = [false; 8];
        self.last = [f32::NAN; 41];
        self.update(params);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        for b in 0..8 {
            if self.active[b] {
                let band = &mut self.bands[b];
                for i in 0..BLOCK {
                    left[i] = band.run(0, left[i]);
                    right[i] = band.run(1, right[i]);
                }
            }
        }
        if self.gain != 1.0 {
            for i in 0..BLOCK {
                left[i] *= self.gain;
                right[i] *= self.gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_params() -> [f32; MAX_PARAMS] {
        let mut p = [0.0f32; MAX_PARAMS];
        let defaults = [
            (1.0, 0.0, 100.0),
            (1.0, 1.0, 1000.0),
            (1.0, 2.0, 8000.0),
            (0.0, 1.0, 250.0),
            (0.0, 1.0, 500.0),
            (0.0, 1.0, 2000.0),
            (0.0, 1.0, 4000.0),
            (0.0, 1.0, 12000.0),
        ];
        for (b, (en, ty, hz)) in defaults.iter().enumerate() {
            p[b * 5] = *en;
            p[b * 5 + 1] = *ty;
            p[b * 5 + 2] = *hz;
            p[b * 5 + 3] = 0.0;
            p[b * 5 + 4] = 0.7;
        }
        p[40] = 0.0;
        p
    }

    fn tone_rms(eq: &mut ParametricEq, p: &[f32; MAX_PARAMS], hz: f64) -> f64 {
        let rate = 48000.0;
        let mut l = [0.0f32; BLOCK];
        let mut r = [0.0f32; BLOCK];
        let mut acc = 0.0f64;
        let mut n = 0usize;
        for blk in 0..60 {
            for i in 0..BLOCK {
                let t = (blk * BLOCK + i) as f64 / rate;
                let s = math::sin(2.0 * math::PI * hz * t) as f32;
                l[i] = s;
                r[i] = s;
            }
            eq.process(p, 120.0, &mut [], &mut l, &mut r);
            if blk >= 30 {
                for &x in &l {
                    acc += (x as f64) * (x as f64);
                    n += 1;
                }
            }
        }
        math::sqrt(acc / n as f64)
    }

    #[test]
    fn parametric_eq_flat_and_disabled_bands_are_bit_identical_passthrough() {
        let p = neutral_params();
        let mut eq = ParametricEq::new(48000.0);
        eq.initialize(&p, &mut []);
        assert_eq!(eq.active, [false; 8]);
        let mut l = [0.25f32; BLOCK];
        let mut r = [-0.5f32; BLOCK];
        eq.process(&p, 120.0, &mut [], &mut l, &mut r);
        assert_eq!(l, [0.25f32; BLOCK]);
        assert_eq!(r, [-0.5f32; BLOCK]);
    }

    #[test]
    fn parametric_eq_peak_boost_and_disable_toggle() {
        let mut p = neutral_params();
        // Band 2: Peak at 1 kHz, +6 dB, Q = 1.0
        p[5] = 1.0;
        p[6] = 1.0;
        p[7] = 1000.0;
        p[8] = 6.0;
        p[9] = 1.0;
        let mut eq = ParametricEq::new(48000.0);
        eq.initialize(&p, &mut []);
        assert!(eq.active[1]);
        let rms_1k = tone_rms(&mut eq, &p, 1000.0);
        let gain_db = 20.0 * math::log10(rms_1k / math::sqrt(0.5));
        assert!((gain_db - 6.0).abs() < 0.15, "expected ~+6 dB at 1 kHz, got {gain_db:.2} dB");

        // Disabling Band 2 restores unity.
        p[5] = 0.0;
        eq.initialize(&p, &mut []);
        assert!(!eq.active[1]);
        let rms_off = tone_rms(&mut eq, &p, 1000.0);
        let gain_off = 20.0 * math::log10(rms_off / math::sqrt(0.5));
        assert!(gain_off.abs() < 0.02, "expected 0 dB when disabled, got {gain_off:.2} dB");
    }

    #[test]
    fn parametric_eq_shelves_and_pass_filters_shape_spectrum() {
        let mut p = neutral_params();
        // Band 1: Low Shelf at 200 Hz, +6 dB
        p[0] = 1.0;
        p[1] = 0.0;
        p[2] = 200.0;
        p[3] = 6.0;
        // Band 4: Low-pass 6 dB at 1000 Hz
        p[15] = 1.0;
        p[16] = 3.0;
        p[17] = 1000.0;
        let mut eq = ParametricEq::new(48000.0);
        eq.initialize(&p, &mut []);
        let rms_low = tone_rms(&mut eq, &p, 50.0);
        let rms_high = tone_rms(&mut eq, &p, 8000.0);
        assert!(rms_low > 1.2, "low shelf should boost 50 Hz (rms={rms_low})");
        assert!(rms_high < 0.15, "low-pass should attenuate 8 kHz (rms={rms_high})");
    }
}
