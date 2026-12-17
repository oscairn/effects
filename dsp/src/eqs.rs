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
}
