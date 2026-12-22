// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pitch shifter: two voices, each a delay line read by heads that move at the shifted speed, with its own feedback,
//! pan and level.
//!
//! A voice whose pitch is changed has two heads one spacing apart; one is heard at a time but for a crossfade a
//! quarter of the spacing long. An unshifted voice is a plain delay. [`YamahaPitchChange`] follows laws fitted to
//! renders of the reference at 44.1 kHz (see `data/measurements/lofi-pitch-enhancer/README.md`);
//! [`OscairnPitchShifter`] is the neutral design on the same parameters.
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::lofi::{equal_power, DRY_GAIN};
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, tenths_to_samples, value, FADE_SECONDS};
use crate::sections::{moved, second_order, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    /// Each voice's four, the second voice's after the first's.
    pub const PITCH: usize = 0;
    pub const FINE: usize = 1;
    pub const DELAY: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const PER_VOICE: usize = 4;
    /// Each voice's two, likewise.
    pub const PAN: usize = 8;
    pub const LEVEL: usize = 9;
    pub const MIX: usize = 12;
    pub const COUNT: usize = 13;
}

/// The input filter at 44.1 kHz: a DC cut and the reference's gentle treble roll-off.
const INPUT: [Section; 2] = [[1.0, -1.0, 0.0, -0.997192, 0.0], [0.81065, 1.62081, 0.81065, 1.588868, 0.658692]];
/// By semitones of shift, 0 to 24 down and 0 to 24 up: `131072 |1 - ratio|` over this is the heads' spacing in samples.
const DOWN: [u16; 25] = [2, 6, 11, 16, 22, 26, 30, 36, 40, 44, 48, 48, 52, 56, 60, 60, 64, 64, 72, 72, 72, 72, 72, 80, 80];
const UP: [u16; 25] = [2, 6, 13, 20, 28, 36, 44, 52, 60, 72, 80, 96, 104, 120, 128, 144, 160, 176, 192, 208, 224, 240, 256, 288, 320];
/// What a voice shifted up hears its input through, against aliasing: one low-pass per two semitones from 2 up, at
/// 44.1 kHz.
const UP_FILTERS: [Section; 12] = [
    [0.90769, 1.24809, 0.48626, 1.20347, 0.43808],
    [0.82984, 0.94374, 0.36391, 0.84123, 0.29588],
    [0.76329, 0.66603, 0.27823, 0.49617, 0.21119],
    [0.70542, 0.4076, 0.22115, 0.16265, 0.17137],
    [0.67904, 0.28207, 0.20088, -0.00477, 0.16661],
    [0.65429, 0.15989, 0.18761, -0.17017, 0.17182],
    [0.63084, 0.03883, 0.17972, -0.33767, 0.18695],
    [0.60891, -0.08078, 0.17794, -0.50695, 0.21292],
    [0.58816, -0.19922, 0.18308, -0.67792, 0.24988],
    [0.57463, -0.2817, 0.19052, -0.79982, 0.28319],
    [0.56169, -0.36421, 0.20207, -0.92369, 0.3232],
    [0.55118, -0.43486, 0.21536, -1.03152, 0.36317],
];
/// A head's gain in the middle of a crossfade, with Feedback up to 32 either way and above.
const MIDDLE: [f64; 2] = [0.6875, 0.5];
const LOOP_GAIN: f64 = 0.992;
/// The crossfade from one way of reading the line to another.
const READER_FADE_SECONDS: f64 = 0.005;
/// Longer than the longest delay with the widest spacing (one semitone up with 50 cents) behind it, at 44.1 kHz.
const LONGEST: f64 = 17640.0 + 1.375 * 2000.0;

/// How a voice reads its line; a change crossfades from the old reader to the new.
#[derive(Clone, Copy, PartialEq, Default)]
struct Reader {
    delay: f64,
    /// `1 - ratio`: how much the delay grows per sample. 0 is a plain delay.
    drift: f64,
    spacing: f64,
    /// The reference counts travel in 1/65536 of the spacing, which only an odd divisor's speed does not fit: a faint
    /// noise at 2 semitones either way.
    coarse: bool,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    now: Reader,
    old: Reader,
    want: Reader,
    fade: i32,
    /// How far the newer head has travelled, in spacings.
    travel: f64,
    old_travel: f64,
    feedback: Ramp,
    middle: Ramp,
    gain: [Ramp; 2],
}

pub struct PitchShift<const NEUTRAL: bool> {
    rate: f64,
    fade_len: i32,
    reader_fade: i32,
    line_len: usize,
    write: usize,
    last: [f32; params::COUNT],
    filter: Cascade<2>,
    low_pass: [Cascade<1>; 2],
    voices: [Voice; 2],
    dry: Ramp,
    wet: Ramp,
}

pub type YamahaPitchChange = PitchShift<false>;
pub type OscairnPitchShifter = PitchShift<true>;

/// Cubic Hermite read, for the neutral model: a linear one dulls the treble as the head passes between samples.
fn read_cubic(line: &[f32], write: usize, delay: f64) -> f64 {
    let len = line.len();
    let whole = delay as usize;
    let t = delay - whole as f64;
    let at = |k: usize| line[(write + len - (whole + k - 1)) % len] as f64;
    let (a, b, c, d) = (at(0), at(1), at(2), at(3));
    let (m0, m1) = (0.5 * (c - a), 0.5 * (d - b));
    b + t * (m0 + t * (3.0 * (c - b) - 2.0 * m0 - m1 + t * (2.0 * (b - c) + m0 + m1)))
}

impl<const NEUTRAL: bool> PitchShift<NEUTRAL> {
    /// The gain at `x` of the way into a crossfade.
    fn fade_in(x: f64, middle: f64) -> f64 {
        if NEUTRAL {
            0.5 - 0.5 * math::cos(PI * x)
        } else if x < 0.5 {
            2.0 * middle * x
        } else {
            middle + 2.0 * (1.0 - middle) * (x - 0.5)
        }
    }

    fn read(line: &[f32], write: usize, r: &Reader, travel: f64, middle: f64) -> f64 {
        if r.drift == 0.0 {
            return read_linear(line, write, r.delay);
        }
        let travel = if r.coarse { math::floor(65536.0 * travel) / 65536.0 } else { travel };
        let head = |travel: f64| {
            let way = if r.drift > 0.0 { travel } else { 1.25 - travel };
            let delay = r.delay + (0.125 + way) * r.spacing;
            if NEUTRAL {
                read_cubic(line, write, delay)
            } else {
                read_linear(line, write, delay)
            }
        };
        if travel >= 0.25 {
            return head(travel);
        }
        let x = 4.0 * travel;
        Self::fade_in(x, middle) * head(travel) + Self::fade_in(1.0 - x, middle) * head(1.0 + travel)
    }

    fn reader(&self, p: &[f32]) -> Reader {
        let semitones = stepped(p[params::PITCH], -24, 24, 0);
        let cents = 100.0 * semitones as f64 + value(p[params::FINE], -50.0, 50.0, 0.0);
        let scale = self.rate / DESIGN_RATE;
        // Whole samples, so that an unshifted voice keeps its treble at every rate.
        let delay = math::lround((tenths_to_samples(value(p[params::DELAY], 0.1, 400.0, 0.1)) + 1) as f64 * scale) as f64;
        let drift = 1.0 - math::powf(2.0, cents / 1200.0);
        if drift == 0.0 {
            return Reader { delay, ..Reader::default() };
        }
        if NEUTRAL {
            return Reader { delay, drift, spacing: 1800.0 * scale, coarse: false };
        }
        // The spacing is a whole number of samples at 44.1 kHz, one less on the way up, and the shift is rounded to
        // go with it.
        let up = drift < 0.0;
        let divisor = if semitones < 0 { DOWN } else { UP }[semitones.unsigned_abs() as usize];
        let unit = divisor as f64 / 131072.0;
        let spacing = (math::lround(drift.abs() / unit) - up as i64).max(1) as f64;
        Reader { delay, drift: if up { -spacing * unit } else { spacing * unit }, spacing: spacing * scale, coarse: divisor % 2 == 1 }
    }

    /// The low-pass ahead of a voice's line.
    fn low_pass(&self, semitones: i64) -> Section {
        if semitones < 2 {
            UNITY
        } else if NEUTRAL {
            second_order(0.45 * self.rate / math::powf(2.0, semitones as f64 / 12.0), 0.7, false, self.rate)
        } else {
            moved(UP_FILTERS[semitones as usize / 2 - 1], self.rate)
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..params::COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let p = self.last;
        let n = self.fade_len;
        for i in 0..2 {
            let own = &p[i * params::PER_VOICE..];
            let want = self.reader(own);
            let low_pass = self.low_pass(stepped(own[params::PITCH], -24, 24, 0));
            self.low_pass[i].set([low_pass], false, now);
            let v = &mut self.voices[i];
            v.want = want;
            if now {
                // The voices' heads run half a spacing apart.
                let start = 0.25 + 0.5 * i as f64;
                (v.now, v.old, v.fade, v.travel, v.old_travel) = (want, want, 0, start, start);
            }
            let feedback = value(own[params::FEEDBACK], -63.0, 63.0, 0.0);
            v.feedback.to(LOOP_GAIN * feedback / 63.0, n, now);
            v.middle.to(MIDDLE[usize::from(feedback.abs() > 32.0)], n, now);
            let level = value(p[params::LEVEL + 2 * i], 0.0, 127.0, 127.0) / 127.0;
            let (l, r) = equal_power(value(p[params::PAN + 2 * i], -63.0, 63.0, 0.0));
            v.gain[0].to(l * level * level, n, now);
            v.gain[1].to(r * level * level, n, now);
        }
        let (dry, wet) = equal_power(value(p[params::MIX], -63.0, 63.0, 0.0));
        self.dry.to(if NEUTRAL { dry } else { DRY_GAIN * dry }, n, now);
        self.wet.to(wet, n, now);
    }
}

/// One sample on; the head that has gone a spacing and a quarter is silent by then and starts again.
fn advance(r: &Reader, travel: f64) -> f64 {
    if r.drift == 0.0 {
        return travel;
    }
    let t = travel + r.drift.abs() / r.spacing;
    if t >= 1.0 {
        t - 1.0
    } else {
        t
    }
}

impl<const NEUTRAL: bool> Kernel for PitchShift<NEUTRAL> {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        2 * (math::ceil(LONGEST * safe_rate(rate) / DESIGN_RATE) as usize + 4)
    }

    fn new(rate: f64) -> Self {
        let line_len = Self::memory(rate) / 2;
        let rate = safe_rate(rate);
        let mut filter = Cascade::new(rate);
        filter.set(if NEUTRAL { [INPUT[0], UNITY] } else { INPUT }.map(|s| moved(s, rate)), false, true);
        PitchShift {
            rate,
            fade_len: (math::lround(FADE_SECONDS * rate) as i32).max(1),
            reader_fade: (math::lround(READER_FADE_SECONDS * rate) as i32).max(1),
            line_len,
            write: 0,
            last: [f32::NAN; params::COUNT],
            filter,
            low_pass: [Cascade::new(rate), Cascade::new(rate)],
            voices: [Voice::default(); 2],
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory[..2 * self.line_len].fill(0.0);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        let (first, second) = memory[..2 * self.line_len].split_at_mut(self.line_len);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [input(*l), input(*r)];
            let fed = self.filter.run(0, 0.5 * (x[0] + x[1]));
            let mut sum = [0.0; 2];
            for ((v, low_pass), line) in self.voices.iter_mut().zip(&mut self.low_pass).zip([&mut *first, &mut *second]) {
                low_pass.step();
                if v.fade > 0 {
                    v.fade -= 1;
                } else if v.want != v.now {
                    (v.old, v.old_travel) = (v.now, v.travel);
                    v.now = v.want;
                    v.fade = self.reader_fade;
                }
                let middle = v.middle.next();
                let mut y = Self::read(line, self.write, &v.now, v.travel, middle);
                v.travel = advance(&v.now, v.travel);
                if v.fade > 0 {
                    let old = Self::read(line, self.write, &v.old, v.old_travel, middle);
                    v.old_travel = advance(&v.old, v.old_travel);
                    y += (old - y) * v.fade as f64 / self.reader_fade as f64;
                }
                let kept = low_pass.run(0, fed) + v.feedback.next() * y;
                line[self.write] = if kept.abs() < 1e-15 { 0.0 } else { kept.clamp(-8.0, 8.0) as f32 };
                for (s, g) in sum.iter_mut().zip(v.gain.iter_mut()) {
                    *s += g.next() * y;
                }
            }
            self.write = (self.write + 1) % self.line_len;
            let (dry, wet) = (self.dry.next(), self.wet.next());
            for (c, y) in [l, r].into_iter().enumerate() {
                let v = dry * x[c] + wet * sum[c];
                // The reference's output is full scale at most.
                *y = if NEUTRAL { v } else { v.clamp(-1.0, 1.0) } as f32;
            }
        }
    }

    fn quiet_seconds(&self) -> f64 {
        LONGEST / DESIGN_RATE + 0.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    /// One voice, all wet, on the left; the other silent.
    const ONE: [f32; 13] = [0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.1, 0.0, -63.0, 127.0, 63.0, 0.0, 63.0];

    fn with(changes: &[(usize, f32)]) -> [f32; 13] {
        let mut p = ONE;
        for &(i, v) in changes {
            p[i] = v;
        }
        p
    }

    #[test]
    fn stable_at_every_corner() {
        // The helper wants the sound gone after three seconds, so the longest loops stay at half feedback.
        let voice = [(-24.0, 24.0), (-50.0, 50.0), (0.1, 400.0), (-32.0, 32.0)];
        let corners = [&voice[..], &voice[..], &[(-63.0, 63.0), (0.0, 127.0), (-63.0, 63.0), (127.0, 127.0), (-63.0, 63.0)]].concat();
        survives::<YamahaPitchChange>(&corners);
        survives::<OscairnPitchShifter>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        let changes = [
            (params::PITCH, -5.0),
            (params::PITCH, 7.0),
            (params::FINE, 8.0),
            (params::DELAY, 3.0),
            (params::FEEDBACK, 30.0),
            (params::PAN, 63.0),
            (params::MIX, -63.0),
        ];
        smooth::<YamahaPitchChange>(&ONE, &changes);
        smooth::<OscairnPitchShifter>(&ONE, &changes);
    }

    #[test]
    fn an_unshifted_voice_is_the_measured_delay() {
        for (ms, samples) in [(0.1, 5), (3.2, 142), (6.4, 283), (31.6, 1394), (157.5, 6946), (226.8, 10002), (400.0, 17640)] {
            for rate in [44100.0, 88200.0] {
                let out = run::<YamahaPitchChange>(rate, 40000, |_| full(&with(&[(2, ms)])), |n| if n == 0 { 0.5 } else { 0.0 });
                let first = out.iter().position(|y| y[0].abs() > 1e-4).unwrap();
                assert_eq!(first, samples * (rate / 44100.0) as usize, "{ms} ms at {rate}");
            }
        }
    }

    /// The heads' spacing in samples at 44.1 kHz.
    #[test]
    fn the_spacing_is_as_measured() {
        let shift = YamahaPitchChange::new(44100.0);
        for (semitones, cents, samples) in
            [(-17.0, 0.0, 1281.0), (-7.0, 0.0, 1211.0), (0.0, 1.0, 37.0), (0.0, 25.0, 952.0), (1.0, 0.0, 1298.0), (16.0, 0.0, 1244.0), (24.0, 0.0, 1228.0)]
        {
            assert_eq!(shift.reader(&[semitones, cents, 0.1, 0.0]).spacing, samples, "{semitones} {cents}");
        }
    }

    /// Counts the cycles of a shifted sine.
    fn ratio<K: Kernel>(rate: f64, semitones: f32, cents: f32) -> f64 {
        let hz = 1000.0;
        let out =
            run::<K>(rate, 2 * rate as usize, |_| full(&with(&[(0, semitones), (1, cents)])), |n| 0.3 * math::sin(2.0 * PI * hz * n as f64 / rate) as f32);
        out[rate as usize / 2..].windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count() as f64 / (1.5 * hz)
    }

    #[test]
    fn shifts_by_the_pitch_and_fine_controls() {
        for rate in [44100.0, 48000.0, 96000.0] {
            for (semitones, cents) in [(-24.0, 0.0), (-7.0, 0.0), (0.0, -50.0), (0.0, 50.0), (1.0, 50.0), (12.0, 0.0), (24.0, 50.0)] {
                let expected = 2f64.powf((100.0 * semitones as f64 + cents as f64) / 1200.0);
                // A crossfade can add or drop a part of a cycle.
                let off = |r: f64| (r / expected - 1.0).abs();
                let (y, o) = (ratio::<YamahaPitchChange>(rate, semitones, cents), ratio::<OscairnPitchShifter>(rate, semitones, cents));
                assert!(off(y) < 0.03 && off(o) < 0.03, "{rate} {semitones} {cents}: {y} {o} for {expected}");
            }
        }
    }

    #[test]
    fn the_longest_reach_fits_the_line() {
        for rate in [44100.0, 48000.0, 192000.0] {
            let shift = YamahaPitchChange::new(rate);
            for semitones in -24..=24 {
                for cents in [-50.0, 0.0, 50.0] {
                    let r = shift.reader(&[semitones as f32, cents, 400.0, 0.0]);
                    assert!(r.delay + 1.375 * r.spacing + 3.0 < shift.line_len as f64, "{semitones} {cents}");
                }
            }
        }
    }
}
