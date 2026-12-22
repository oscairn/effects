// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's Multiband Compressor type (Dynamics parameter set 3): the neutral [`OscairnMultiband`] and
//! the measured [`YamahaMultiband`].
//!
//! Both split the input into three bands, compress each with its own attack, threshold, ratio and gain and one
//! common release, and add the bands again. The neutral one uses fourth-order Linkwitz-Riley crossovers (flat sum)
//! and the soft-knee law of `comp.rs`. The other one's laws were measured on the instrument's effect with
//! sample-exact differences between the dry and the processed output; the comments on its constants say what each is.
use crate::comp::reduction_db;
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter set 3. Bands are low, mid, high.
pub mod params {
    pub const ATTACK: usize = 0;
    pub const THRESHOLD: usize = 1;
    pub const RATIO: usize = 2;
    pub const GAIN: usize = 3;
    /// Parameters per band.
    pub const BAND: usize = 4;
    pub const LOW_CROSSOVER: usize = 12;
    pub const HIGH_CROSSOVER: usize = 13;
    pub const RELEASE: usize = 14;
    pub const COUNT: usize = 15;
}

const BANDS: usize = 3;
/// A detector below this is at rest (-140 dBFS), as in `comp.rs`.
const REST_LEVEL: f64 = 1e-7;
/// Coefficients and gains ramp over this long.
const RAMP_SECONDS: f64 = 0.005;

/// The bottom of the Gain range means the band is off.
fn band_gain(db: f64) -> f64 {
    if db <= -89.5 {
        0.0
    } else {
        math::powf(10.0, db / 20.0)
    }
}

/// The per-sample coefficient of a one-pole with time constant `ms`.
fn one_pole(ms: f64, rate: f64) -> f64 {
    1.0 - math::exp(-1000.0 / (ms.max(0.01) * rate))
}

/// The parameters changed since `last`, which takes them.
fn changed(last: &mut [f32; params::COUNT], p: &[f32; MAX_PARAMS]) -> bool {
    let now = &p[..params::COUNT];
    let changed = last[..] != *now;
    last.copy_from_slice(now);
    changed
}

fn ramp_samples(rate: f64) -> i32 {
    (math::lround(RAMP_SECONDS * rate) as i32).max(1)
}

// ---- The neutral model ----

/// A zero-delay state-variable filter's state: the two integrators.
#[derive(Clone, Copy, Default)]
struct Svf {
    s1: f64,
    s2: f64,
}
impl Svf {
    /// (low, band, high) of a second-order Butterworth at the prewarped `g`; `d` is `1 / (1 + g (g + sqrt 2))`.
    #[inline]
    fn run(&mut self, x: f64, g: f64, d: f64) -> (f64, f64, f64) {
        let high = (x - (math::SQRT_2 + g) * self.s1 - self.s2) * d;
        let band = g * high + self.s1;
        let low = g * band + self.s2;
        self.s1 = g * high + band;
        self.s2 = g * band + low;
        (low, band, high)
    }
}

/// One channel's crossover: each side of a split is two cascaded Butterworths, and the low band also runs through the
/// upper split's all-pass, so the three bands add up flat.
#[derive(Clone, Copy, Default)]
struct Split {
    first: Svf,
    low: Svf,
    rest: Svf,
    second: Svf,
    mid: Svf,
    high: Svf,
    align: Svf,
}
impl Split {
    #[inline]
    fn run(&mut self, x: f64, g: [f64; 2], d: [f64; 2]) -> [f64; BANDS] {
        let (l, _, h) = self.first.run(x, g[0], d[0]);
        let low = self.low.run(l, g[0], d[0]).0;
        let rest = self.rest.run(h, g[0], d[0]).2;
        let (l, _, h) = self.second.run(rest, g[1], d[1]);
        let (al, ab, ah) = self.align.run(low, g[1], d[1]);
        [al - math::SQRT_2 * ab + ah, self.mid.run(l, g[1], d[1]).0, self.high.run(h, g[1], d[1]).2]
    }
}

/// The neutral stereo three-band compressor: Linkwitz-Riley bands, a linked peak detector and a soft knee per band.
pub struct OscairnMultiband {
    rate: f64,
    split: [Split; 2],
    corner: [Ramp; 2],
    gain: [Ramp; BANDS],
    threshold: [Ramp; BANDS],
    /// The ratio's inverse, in which the gain moves evenly.
    slope: [Ramp; BANDS],
    envelope: [f64; BANDS],
    last: [f32; params::COUNT],
}

impl OscairnMultiband {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !changed(&mut self.last, p) {
            return;
        }
        let n = ramp_samples(self.rate);
        let low = p[params::LOW_CROSSOVER] as f64;
        let high = (p[params::HIGH_CROSSOVER] as f64).max(low);
        for (ramp, hz) in self.corner.iter_mut().zip([low, high]) {
            ramp.to(math::tan(PI * hz.clamp(10.0, 0.45 * self.rate) / self.rate), n, now);
        }
        for b in 0..BANDS {
            let at = b * params::BAND;
            self.gain[b].to(band_gain(p[at + params::GAIN] as f64), n, now);
            self.threshold[b].to(p[at + params::THRESHOLD] as f64, n, now);
            self.slope[b].to(1.0 / (p[at + params::RATIO] as f64).max(1.0), n, now);
        }
    }
}

impl Kernel for OscairnMultiband {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        OscairnMultiband {
            rate,
            split: Default::default(),
            corner: Default::default(),
            gain: Default::default(),
            threshold: Default::default(),
            slope: Default::default(),
            envelope: [0.0; BANDS],
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        let release = one_pole(p[params::RELEASE] as f64, self.rate);
        let attack: [f64; BANDS] = core::array::from_fn(|b| one_pole(p[b * params::BAND + params::ATTACK] as f64, self.rate));
        for i in 0..BLOCK {
            let g = [self.corner[0].next(), self.corner[1].next()];
            let d = g.map(|g| 1.0 / (1.0 + g * (g + math::SQRT_2)));
            let l = self.split[0].run(left[i] as f64, g, d);
            let r = self.split[1].run(right[i] as f64, g, d);
            let (mut out_l, mut out_r) = (0.0, 0.0);
            for b in 0..BANDS {
                let peak = l[b].abs().max(r[b].abs());
                let e = &mut self.envelope[b];
                *e += if peak > *e { attack[b] } else { release } * (peak - *e);
                let db = if *e > REST_LEVEL { 20.0 * math::log10(*e) } else { f64::NEG_INFINITY };
                let reduction = reduction_db(db, self.threshold[b].next(), 1.0 / self.slope[b].next());
                let gain = self.gain[b].next() * if reduction > 0.0 { math::powf(10.0, -reduction / 20.0) } else { 1.0 };
                out_l += gain * l[b];
                out_r += gain * r[b];
            }
            left[i] = out_l as f32;
            right[i] = out_r as f32;
        }
    }

    fn at_rest(&self) -> bool {
        self.envelope.iter().all(|&e| e < REST_LEVEL)
    }
}

// ---- The measured model ----

/// The level the effect works at, as `dynamics.rs`'s `CompressorA`.
const INSERTION_LEVEL: f64 = 0.402_053_5;
/// The input high-pass's gain and pole, as `CompressorA`'s.
const HP_GAIN: f64 = 2.0 * 16361.0 / 32768.0;
const HP_POLE: f64 = 2.0 * 16337.0 / 32768.0;
/// The crossovers' one-pole coefficients (over 32768), measured at these semitones around 315 Hz.
const CROSSOVER_AT: [f64; 23] =
    [-52.0, -42.0, -32.0, -22.0, -12.0, -6.0, 0.0, 8.0, 12.0, 18.0, 24.0, 28.0, 36.0, 40.0, 44.0, 48.0, 52.0, 55.0, 58.0, 62.0, 66.0, 69.0, 72.0];
const CROSSOVER_K: [f64; 23] = [
    36.0, 65.0, 116.0, 206.0, 365.0, 514.0, 721.0, 1128.0, 1408.0, 1951.0, 2683.0, 3299.0, 4885.0, 5864.0, 6955.0, 8129.0, 9337.0, 10227.0, 11069.0, 12063.0,
    12852.0, 13277.0, 13528.0,
];
/// The detector passes the threshold this much above the Threshold parameter, at the insertion level.
const THRESHOLD_OFFSET_DB: f64 = 12.095;
/// After an attack the release runs at half its coefficient, rising to all of it over this many samples at 44.1 kHz.
const RELEASE_RISE: f64 = 720.0;
/// The gain is read from a table over the detector and interpolated: steps of 1/32 above 1/16, finer below.
const FINE: usize = 64;
const FINE_TOP: f64 = 1.0 / 16.0;
const TABLE: usize = FINE + 32;

fn crossover_k(hz: f64, rate: f64) -> f64 {
    let at = 12.0 * math::log10(hz.max(1.0) / 315.0) / math::log10(2.0);
    let i = CROSSOVER_AT.iter().position(|&a| at <= a).unwrap_or(CROSSOVER_AT.len() - 1).max(1);
    // Between measured points the coefficient is interpolated in the logarithm: it doubles with an octave.
    let x = ((at - CROSSOVER_AT[i - 1]) / (CROSSOVER_AT[i] - CROSSOVER_AT[i - 1])).clamp(0.0, 1.0);
    let k44 = CROSSOVER_K[i - 1] * math::powf(CROSSOVER_K[i] / CROSSOVER_K[i - 1], x) / 32768.0;
    1.0 - math::powf(1.0 - k44, DESIGN_RATE / rate)
}

/// The gain at detector level `e` for the threshold `thr` and ratio slope `1 - 1/ratio`: a hard knee.
fn gain_law(e: f64, thr: f64, slope: f64) -> f64 {
    if e <= thr {
        1.0
    } else {
        math::powf(e / thr, -slope)
    }
}

/// One band's detector and gain table, linked over the channels.
#[derive(Clone, Copy)]
struct Band {
    e: f64,
    /// Samples (at 44.1 kHz) since the detector last rose.
    since: f64,
    table: [f32; TABLE + 1],
    target: [f32; TABLE + 1],
}
impl Band {
    const NEW: Band = Band { e: 0.0, since: RELEASE_RISE, table: [1.0; TABLE + 1], target: [1.0; TABLE + 1] };

    fn set(&mut self, threshold: f64, ratio: f64, now: bool) {
        let thr = math::powf(10.0, (threshold + THRESHOLD_OFFSET_DB) / 20.0);
        let slope = 1.0 - 1.0 / ratio.max(1.0);
        for (i, t) in self.target.iter_mut().enumerate() {
            // The last coarse steps lie past full scale, where the band's clamp holds the output anyway.
            let e = if i <= FINE { i as f64 * FINE_TOP / FINE as f64 } else { FINE_TOP + (i - FINE) as f64 / 32.0 };
            *t = gain_law(e, thr, slope) as f32;
        }
        if now {
            self.table = self.target;
        }
    }

    /// Moves the table towards its target, a block at a time.
    fn glide(&mut self, k: f32) {
        for (v, &t) in self.table.iter_mut().zip(&self.target) {
            let d = t - *v;
            *v = if d.abs() < 1e-6 { t } else { *v + k * d };
        }
    }

    #[inline]
    fn next(&mut self, level: f64, attack: f64, release: f64, step: f64) -> f64 {
        if level > self.e {
            self.e += attack * (level - self.e);
            self.since = 0.0;
        } else {
            let rise = 0.5 + 0.5 * (self.since / RELEASE_RISE).min(1.0);
            self.e += release * rise * (level - self.e);
            self.since += step;
        }
        let at = if self.e < FINE_TOP { self.e * FINE as f64 / FINE_TOP } else { FINE as f64 + (self.e - FINE_TOP) * 32.0 };
        let i = (at as usize).min(TABLE - 1);
        let f = (at - i as f64).min(1.0);
        self.table[i] as f64 * (1.0 - f) + self.table[i + 1] as f64 * f
    }
}

/// The one-pole splits and the high-pass of one channel.
#[derive(Clone, Copy, Default)]
struct Channel {
    x1: f64,
    y1: f64,
    low: f64,
    mid: f64,
}
impl Channel {
    /// The bands as the detector takes them (low and mid one sample late), and as the output takes them on the right.
    #[inline]
    fn run(&mut self, x: f64, pole: f64, k: [f64; 2]) -> ([f64; BANDS], [f64; BANDS]) {
        let y = HP_GAIN * (x - self.x1) + pole * self.y1;
        self.x1 = x;
        self.y1 = y;
        let (low, mid) = (self.low, self.mid);
        self.low += k[0] * (y - low);
        let rest = y - low;
        self.mid += k[1] * (rest - mid);
        let high = rest - mid;
        ([low, mid, high], [self.low, self.mid, high])
    }
}

/// The measured model of the instrument's multiband compressor.
pub struct YamahaMultiband {
    rate: f64,
    pole: f64,
    channels: [Channel; 2],
    crossover: [Ramp; 2],
    bands: [Band; BANDS],
    gain: [Ramp; BANDS],
    moving: i32,
    last: [f32; params::COUNT],
}

impl YamahaMultiband {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !changed(&mut self.last, p) {
            return;
        }
        let n = ramp_samples(self.rate);
        let low = p[params::LOW_CROSSOVER] as f64;
        let high = (p[params::HIGH_CROSSOVER] as f64).max(low);
        for (ramp, hz) in self.crossover.iter_mut().zip([low, high]) {
            ramp.to(crossover_k(hz, self.rate), n, now);
        }
        for b in 0..BANDS {
            let at = b * params::BAND;
            self.gain[b].to(band_gain(p[at + params::GAIN] as f64), n, now);
            self.bands[b].set(p[at + params::THRESHOLD] as f64, p[at + params::RATIO] as f64, now);
        }
        // Enough blocks for the tables to arrive: the glide's time constant is a ramp's length.
        self.moving = if now { 0 } else { 16 * n / BLOCK as i32 };
    }
}

impl Kernel for YamahaMultiband {
    const PARAMS: usize = params::COUNT;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        YamahaMultiband {
            rate,
            pole: math::powf(HP_POLE, DESIGN_RATE / rate),
            channels: Default::default(),
            crossover: Default::default(),
            bands: [Band::NEW; BANDS],
            gain: Default::default(),
            moving: 0,
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        if self.moving > 0 {
            self.moving -= 1;
            for band in self.bands.iter_mut() {
                band.glide((BLOCK as f64 / (RAMP_SECONDS * self.rate)).min(1.0) as f32);
            }
        }
        let step = DESIGN_RATE / self.rate;
        // Time constants as the measured one-poles have them: the coefficient is the inverse of the time.
        let k = |ms: f64| (1000.0 / (ms * self.rate)).min(1.0);
        let release = k((p[params::RELEASE] as f64).max(1.0));
        let attack: [f64; BANDS] = core::array::from_fn(|b| k((p[b * params::BAND + params::ATTACK] as f64).max(0.05)));
        for i in 0..BLOCK {
            let c = [self.crossover[0].next(), self.crossover[1].next()];
            let (l, _) = self.channels[0].run(left[i] as f64 * INSERTION_LEVEL, self.pole, c);
            let (r, out_r) = self.channels[1].run(right[i] as f64 * INSERTION_LEVEL, self.pole, c);
            let (mut sum_l, mut sum_r) = (0.0, 0.0);
            for b in 0..BANDS {
                let g = self.bands[b].next(l[b].abs().max(r[b].abs()), attack[b], release, step);
                let gain = self.gain[b].next();
                // Each band saturates softly on its way out: v - v|v|/2, flat past full scale.
                let soft = |x: f64| {
                    let v = (g * x).clamp(-1.0, 1.0);
                    gain * (v - 0.5 * v * v.abs())
                };
                sum_l += soft(l[b]);
                sum_r += soft(out_r[b]);
            }
            left[i] = (sum_l / INSERTION_LEVEL) as f32;
            right[i] = (sum_r / INSERTION_LEVEL) as f32;
        }
    }

    fn at_rest(&self) -> bool {
        self.moving == 0 && self.bands.iter().all(|b| b.e < REST_LEVEL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

    /// Every band at `threshold`, `ratio`, `gain`; attack 5 ms, crossovers 315 Hz and 4 kHz, release 65 ms.
    fn parameters(threshold: f32, ratio: f32, gain: f32) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        for b in 0..BANDS {
            p[b * params::BAND..(b + 1) * params::BAND].copy_from_slice(&[5.0, threshold, ratio, gain]);
        }
        p[params::LOW_CROSSOVER] = 315.0;
        p[params::HIGH_CROSSOVER] = 4000.0;
        p[params::RELEASE] = 65.0;
        p
    }

    /// The RMS of the second half of `seconds` of a sine through `k`, and the largest step between samples.
    fn sine<K: Kernel>(k: &mut K, rate: f64, hz: f64, level: f64, seconds: f64, p: impl Fn(usize) -> [f32; MAX_PARAMS]) -> (f64, f64) {
        let blocks = (seconds * rate) as usize / BLOCK;
        let (mut sum, mut step, mut last) = (0.0, 0.0f64, 0.0);
        for b in 0..blocks {
            let mut l: [f32; BLOCK] = core::array::from_fn(|i| (level * math::sin(2.0 * PI * hz * (b * BLOCK + i) as f64 / rate)) as f32);
            let mut r = l;
            k.process(&p(b), 120.0, &mut [], &mut l, &mut r);
            for x in l {
                assert!(x.is_finite());
                if b >= blocks / 2 {
                    sum += x as f64 * x as f64;
                    step = step.max((x as f64 - last).abs());
                }
                last = x as f64;
            }
        }
        (math::sqrt(sum / ((blocks - blocks / 2) * BLOCK) as f64), step)
    }

    fn db(x: f64) -> f64 {
        20.0 * math::log10(x)
    }

    fn level<K: Kernel>(rate: f64, hz: f64, input: f64, p: [f32; MAX_PARAMS]) -> f64 {
        let mut k = K::new(rate);
        k.initialize(&p, &mut []);
        db(sine(&mut k, rate, hz, input, 1.0, |_| p).0 / (input / math::SQRT_2))
    }

    #[test]
    fn neutral_bands_add_up_flat() {
        for rate in RATES {
            for hz in [40.0, 315.0, 1000.0, 4000.0, 12000.0] {
                let g = level::<OscairnMultiband>(rate, hz, 0.01, parameters(-6.0, 1.0, 0.0));
                assert!(g.abs() < 0.05, "{rate} {hz}: {g} dB");
            }
        }
    }

    #[test]
    fn a_band_compresses_alone() {
        for rate in RATES {
            let mut p = parameters(-40.0, 1.0, 0.0);
            p[params::BAND + params::RATIO] = 4.0;
            // 1 kHz at -20 dB is 20 dB over: 15 dB of reduction at ratio 4, a little less for the detector's ripple.
            let mid = level::<OscairnMultiband>(rate, 1000.0, 0.1, p);
            assert!((-15.5..-12.0).contains(&mid), "{rate}: {mid}");
            assert!(level::<OscairnMultiband>(rate, 40.0, 0.1, p).abs() < 0.3);
            assert!(level::<OscairnMultiband>(rate, 14000.0, 0.1, p).abs() < 0.3);
            // The measured model's threshold is 12.1 dB up at a level 7.9 dB down: here -20 dB. Its one-pole splits
            // leave some of 1 kHz in the two open bands, so the whole falls by less than the mid band's 10 dB.
            let open = level::<YamahaMultiband>(rate, 1000.0, 0.1, parameters(-40.0, 1.0, 0.0));
            let mid = level::<YamahaMultiband>(rate, 1000.0, 0.1, p) - open;
            assert!(mid.abs() < 0.3, "{rate}: {mid}");
            let loud = level::<YamahaMultiband>(rate, 1000.0, 0.5, p) - level::<YamahaMultiband>(rate, 1000.0, 0.5, parameters(-40.0, 1.0, 0.0));
            assert!((-7.0..-3.0).contains(&loud), "{rate}: {loud}");
        }
    }

    #[test]
    fn a_band_at_the_bottom_of_its_gain_is_off() {
        for b in 0..BANDS {
            let mut p = parameters(-6.0, 1.0, -90.0);
            assert!(level::<OscairnMultiband>(48000.0, 1000.0, 0.1, p) < -200.0);
            assert!(level::<YamahaMultiband>(48000.0, 1000.0, 0.1, p) < -200.0);
            p[b * params::BAND + params::GAIN] = 0.0;
            assert!(level::<OscairnMultiband>(48000.0, [60.0, 1000.0, 14000.0][b], 0.1, p) > -0.5);
        }
    }

    fn extremes<K: Kernel>() {
        for rate in RATES {
            for low in [16.0, 20000.0] {
                for (threshold, ratio, gain) in [(-54.0, 20.0, 18.0), (-6.0, 1.0, -90.0)] {
                    let mut p = parameters(threshold, ratio, gain);
                    p[params::LOW_CROSSOVER] = low;
                    p[params::HIGH_CROSSOVER] = 20016.0 - low;
                    let mut k = K::new(rate);
                    k.initialize(&p, &mut []);
                    sine(&mut k, rate, 700.0, 4.0, 0.2, |_| p);
                    p[params::RELEASE] = 10.0;
                    for _ in 0..(rate * 2.0) as usize / BLOCK {
                        k.process(&p, 120.0, &mut [], &mut [0.0; BLOCK], &mut [0.0; BLOCK]);
                    }
                    assert!(k.at_rest());
                }
            }
        }
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        extremes::<OscairnMultiband>();
        extremes::<YamahaMultiband>();
    }

    /// A 100 Hz sine moves at most 0.0013 a sample at this level; a parameter that jumped would add a step.
    fn steps<K: Kernel>(index: usize, a: f32, b: f32) -> f64 {
        let mut p = parameters(-40.0, 4.0, 0.0);
        p[index] = a;
        let mut q = p;
        q[index] = b;
        let mut k = K::new(48000.0);
        k.initialize(&p, &mut []);
        sine(&mut k, 48000.0, 100.0, 0.1, 1.0, |block| if block / 100 % 2 == 0 { p } else { q }).1
    }

    #[test]
    fn parameters_move_without_clicks() {
        for (index, a, b) in [(params::GAIN, -90.0, 0.0), (params::THRESHOLD, -54.0, -6.0), (params::LOW_CROSSOVER, 50.0, 2000.0), (params::RATIO, 1.0, 20.0)] {
            let (o, y) = (steps::<OscairnMultiband>(index, a, b), steps::<YamahaMultiband>(index, a, b));
            assert!(o < 0.005 && y < 0.005, "parameter {index}: {o} {y}");
        }
    }
}
