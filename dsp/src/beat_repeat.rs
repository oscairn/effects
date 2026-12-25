// SPDX-License-Identifier: AGPL-3.0-or-later
//! Beat Repeat: from each beat (or half, or quarter) on, the sound of its start repeats, forwards or backwards, each
//! repeat faster or shorter than the last if asked. [`YamahaBeatRepeat`] follows the laws in
//! `data/measurements/beat-repeat-slice-vinyl/README.md`; [`OscairnBeatRepeat`] is the same looper with longer fades and
//! Random at every length. Beats are counted from the reset: a kernel hears the tempo, not the song position.
use crate::eq::DESIGN_RATE;
use crate::flanger::{fade_len, line_len};
use crate::hall::Ramp;
use crate::math::{self, PI};
use crate::oscairn_chorus::{input, read_linear, safe_rate, stepped, value};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const REPEAT: usize = 0;
    pub const LENGTH: usize = 1;
    pub const LENGTH_QUANTIZE: usize = 2;
    pub const GATE_TIME: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const PLAY_SPEED: usize = 6;
    pub const PITCH_SWEEP: usize = 7;
    pub const TIME_SWEEP: usize = 8;
    pub const RANDOM: usize = 9;
    pub const FREEZE: usize = 10;
    pub const CYCLE: usize = 11;
    pub const QUANTIZE: usize = 12;
    pub const CYCLE_GATE: usize = 13;
    pub const CYCLE_ATTACK: usize = 14;
    pub const CYCLE_RELEASE: usize = 15;
    pub const FILTER: usize = 16;
    pub const CUTOFF: usize = 17;
    pub const RESONANCE: usize = 18;
    pub const MIX: usize = 19;
    pub const OUTPUT_LEVEL: usize = 20;
    pub const COUNT: usize = 21;
}
use params::*;

/// 100 divided by these is each Length's part of a beat.
pub const LENGTHS: [u16; 128] = [
    25600, 22400, 19200, 17200, 16100, 15100, 14000, 12800, 11600, 10800, 10400, 9600, 9200, 8800, 8400, 8000, 7600, 7200, 6800, 6400, 5600, 4800, 4000, 3600,
    3200, 3000, 2800, 2600, 2400, 2200, 2000, 1900, 1800, 1700, 1600, 1500, 1400, 1350, 1300, 1250, 1200, 1150, 1100, 1050, 1000, 950, 900, 875, 850, 825, 800,
    775, 750, 725, 700, 690, 680, 670, 660, 650, 640, 630, 620, 610, 600, 590, 580, 570, 560, 550, 540, 530, 520, 510, 500, 490, 480, 470, 460, 450, 440, 430,
    420, 410, 400, 390, 380, 370, 360, 350, 340, 330, 320, 310, 300, 290, 280, 270, 260, 250, 240, 230, 225, 220, 215, 210, 205, 200, 195, 190, 185, 180, 175,
    170, 165, 160, 155, 150, 145, 140, 135, 130, 125, 120, 115, 110, 105, 100,
];
const SHORTEST: f64 = 1.0 / 256.0;
/// Random moves the reference's start only when this many repeats fit in a beat.
const RANDOM_AT: [u32; 13] = [3, 7, 8, 10, 11, 12, 14, 15, 24, 30, 68, 108, 116];
/// The shortest fade, as a part of a repeat or a cycle.
const FADE: f64 = 0.0043;
/// The neutral fades' shortest time.
const SMOOTH_SECONDS: f64 = 0.002;
/// shortcut: 4 s of sound at any rate, so below 38 BPM a backward repeat of a whole beat hears its far end held.
const LONGEST: f64 = 4.0 * DESIGN_RATE;
const DC_HZ: f64 = 12.5;

/// Up over `attack`, open for `gate`, down over `release`, all as parts of the whole; no faster than over `fade`.
#[derive(Clone, Copy, Default)]
struct Shape {
    gate: f64,
    attack: f64,
    release: f64,
}
impl Shape {
    fn read(p: &[f32; MAX_PARAMS], gate: usize, attack: usize, release: usize) -> Self {
        let part = |i: usize, d: f64| value(p[i], 0.0, 100.0, d) / 100.0;
        Shape { gate: part(gate, 100.0), attack: part(attack, 0.0), release: part(release, 0.0) }
    }
    /// `edge` shapes the shortest fades, `curve` the ones asked for.
    fn at(&self, phase: f64, fade: f64, edge: impl Fn(f64) -> f64, curve: impl Fn(f64) -> f64) -> f64 {
        if self.gate <= 0.0 {
            return 0.0;
        }
        let side = |from: f64, time: f64| if time > fade { curve((from / time).clamp(0.0, 1.0)) } else { edge((from / fade).clamp(0.0, 1.0)) };
        // The way down begins a shortest fade before the gate closes.
        let down = side(self.gate + (self.release - fade).max(0.0) - phase, self.release);
        side(phase, self.attack).min(down).min(edge(((1.0 - phase) / fade).clamp(0.0, 1.0)))
    }
    fn plain(&self) -> bool {
        self.gate >= 1.0 && self.attack <= 0.0 && self.release <= 0.0
    }
}

/// The filter: a state-variable pair in its two-integrator form.
#[derive(Clone, Copy, Default)]
struct Filter {
    low: f64,
    band: f64,
}
impl Filter {
    /// The corner and damping words.
    fn words(hz: f64, resonance: f64, rate: f64) -> (f64, f64) {
        let part = (hz / rate).min(0.499);
        let f = 2.0 * math::sin(PI * part);
        let q = 2.0 * math::powf(10.0, -resonance / 8.0);
        // Resonance gives way from two fifths of the band up, a fit to the measured corners.
        let over = (2.0 * part - 0.42).max(0.0);
        let q = q + 2.0 * (1.0 - q).max(0.0) * over * over;
        let f = f - f * f / 4.0 * q.min(1.0);
        (f, q.min((3.0 - 2.0 * f).max(1.0)))
    }
    /// The low-pass and the high-pass.
    #[inline]
    fn run(&mut self, x: f64, (f, q): (f64, f64)) -> (f64, f64) {
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        (self.low, high)
    }
}

pub struct BeatRepeat<const MEASURED: bool> {
    rate: f64,
    len: usize,
    write: usize,
    last: [f32; COUNT],
    /// The free-running beat, in beats, that Quantize waits for.
    beat: f64,
    on: bool,
    /// 1 while repeating; the way there and back.
    blend: Ramp,
    /// Beats since the cycle began, and how long it has run in samples.
    cycle: f64,
    /// Samples written since the start of the sound that repeats.
    age: f64,
    frozen: bool,
    /// The running repeat: its length in beats, how far it is, and the samples read of it.
    length: f64,
    phase: f64,
    read: f64,
    /// Where it starts before the sound's start, and the sweeps so far.
    offset: f64,
    speed: f64,
    shorter: f64,
    /// What was left of the cycle when it started, in beats: a repeat is no longer.
    room: f64,
    /// How late the live sound is read, in samples.
    late: f64,
    random: u32,
    shape: Shape,
    cycle_shape: Shape,
    filters: [Filter; 2],
    dc: [[f64; 2]; 2],
    words: [Ramp; 2],
    /// How much of the plain sound, the low-pass and the high-pass is heard.
    taps: [Ramp; 3],
    dry: Ramp,
    wet: Ramp,
}
pub type YamahaBeatRepeat = BeatRepeat<true>;
pub type OscairnBeatRepeat = BeatRepeat<false>;

/// Play Speed; the reference keeps it in whole 16384ths, towards zero.
fn play_speed<const MEASURED: bool>(p: &[f32; MAX_PARAMS]) -> f64 {
    let speed = value(p[PLAY_SPEED], -1.0, 1.0, 1.0);
    if MEASURED {
        (speed * 16384.0) as i32 as f64 / 16384.0
    } else {
        speed
    }
}

/// A sweep of -63..63 as a factor per repeat.
fn sweep(p: f32) -> f64 {
    1.0 + value(p, -63.0, 63.0, 0.0) / 128.0
}

impl<const MEASURED: bool> BeatRepeat<MEASURED> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if !now && (0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            return;
        }
        self.last.copy_from_slice(&p[..COUNT]);
        let n = fade_len(self.rate);
        self.shape = Shape::read(p, GATE_TIME, ATTACK, RELEASE);
        self.cycle_shape = Shape::read(p, CYCLE_GATE, CYCLE_ATTACK, CYCLE_RELEASE);
        let kind = stepped(p[FILTER], 0, 2, 0);
        for (k, tap) in self.taps.iter_mut().enumerate() {
            tap.to((k as i64 == kind) as u8 as f64, n, now);
        }
        let (f, q) = Filter::words(value(p[CUTOFF], 14.1, 21_100.0, 1000.0), value(p[RESONANCE], 0.0, 12.7, 0.0), self.rate);
        self.words[0].to(f, n, now);
        self.words[1].to(q, n, now);
        let mix = (value(p[MIX], -63.0, 63.0, 63.0) + 63.0) / 126.0;
        let level = math::powf(10.0, value(p[OUTPUT_LEVEL], -19.5, 12.0, 0.0) / 20.0);
        self.dry.to(level * (1.0 - mix), n, now);
        self.wet.to(level * mix, n, now);
    }

    fn start_repeat(&mut self, p: &[f32; MAX_PARAMS], beat: f64) {
        self.read = 0.0;
        self.offset = 0.0;
        let slots = (1.0 / self.length + 1e-6) as u32;
        if value(p[RANDOM], 0.0, 1.0, 0.0) >= 0.5 && slots > 1 && (!MEASURED || RANDOM_AT.contains(&slots)) {
            self.random = self.random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let slot = ((self.random >> 16) * slots) >> 16;
            self.offset = math::floor(slot as f64 * 0.5 * beat / slots as f64);
        }
    }

    /// The running repeat in beats.
    fn running(&self) -> f64 {
        (self.length * self.shorter).min(self.room).clamp(SHORTEST, 256.0)
    }

    fn start_cycle(&mut self, p: &[f32; MAX_PARAMS], length: f64, period: f64, beat: f64) {
        // The reference reads the live sound late by a 32768th of what the repeat before read.
        let speed = play_speed::<MEASURED>(p) * self.speed;
        self.late = if MEASURED { self.running() * speed * beat / 32768.0 } else { 0.0 };
        self.room = period;
        self.phase = 0.0;
        self.frozen = value(p[FREEZE], 0.0, 1.0, 0.0) >= 0.5 && self.age >= 0.0;
        if !self.frozen {
            self.age = 0.0;
        }
        (self.speed, self.shorter) = (1.0, 1.0);
        self.length = length;
        self.start_repeat(p, beat);
    }
}

impl<const MEASURED: bool> Kernel for BeatRepeat<MEASURED> {
    const PARAMS: usize = COUNT;
    fn memory(rate: f64) -> usize {
        2 * line_len(LONGEST, rate)
    }
    fn new(rate: f64) -> Self {
        let rate = safe_rate(rate);
        BeatRepeat {
            rate,
            len: line_len(LONGEST, rate),
            write: 0,
            last: [f32::NAN; COUNT],
            beat: 0.0,
            on: false,
            blend: Ramp::default(),
            cycle: 0.0,
            // Nothing to freeze yet.
            age: -1.0,
            frozen: false,
            length: 1.0,
            phase: 0.0,
            read: 0.0,
            offset: 0.0,
            speed: 1.0,
            shorter: 1.0,
            room: 1.0,
            late: 0.0,
            random: 1,
            shape: Shape::default(),
            cycle_shape: Shape::default(),
            filters: [Filter::default(); 2],
            dc: [[0.0; 2]; 2],
            words: [Ramp::default(); 2],
            taps: [Ramp::default(); 3],
            dry: Ramp::default(),
            wet: Ramp::default(),
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        let p = params;
        // A beat in samples.
        let beat = self.rate * 60.0 / tempo.clamp(20.0, 999.0);
        let wanted = value(p[REPEAT], 0.0, 1.0, 0.0) >= 0.5;
        let quantized = value(p[QUANTIZE], 0.0, 1.0, 0.0) >= 0.5;
        let length = 100.0 / LENGTHS[stepped(p[LENGTH], 0, 127, 84) as usize] as f64;
        // Four and above change at once.
        let grid = stepped(p[LENGTH_QUANTIZE], 0, 4, 4);
        let period = [1.0, 0.5, 0.25][stepped(p[CYCLE], 0, 2, 0) as usize];
        let speed = play_speed::<MEASURED>(p);
        let (pitch, time) = (sweep(p[PITCH_SWEEP]), sweep(p[TIME_SWEEP]));
        let smooth = SMOOTH_SECONDS * self.rate;
        let fade = |samples: f64| if MEASURED { FADE } else { (smooth / samples).clamp(FADE, 0.25) };
        let cycle_fade = fade(period * beat);
        let dc = math::exp(-2.0 * PI * DC_HZ / self.rate);
        let switch = fade_len(self.rate);
        let e = core::f64::consts::E;
        let furthest = (self.len - 3) as f64;
        let (line_l, line_r) = memory.split_at_mut(self.len);
        for i in 0..BLOCK {
            let x = [left[i], right[i]].map(input);
            // The free beat, and Repeat's switch on it.
            self.beat += 1.0 / beat;
            let on_beat = self.beat >= 1.0 - 1e-9;
            if on_beat {
                self.beat = (self.beat - 1.0).max(0.0);
            }
            if wanted != self.on && (on_beat || !quantized) {
                self.on = wanted;
                self.blend.to(wanted as u8 as f64, switch, false);
                self.frozen = false;
                if wanted {
                    self.age = -1.0;
                    self.cycle = 0.0;
                    self.start_cycle(p, length, period, beat);
                }
            } else if self.on && self.cycle >= period - 1e-9 {
                // What is over a whole number of samples stays, so that the cycles keep to the beat.
                self.cycle = if self.cycle < 2.0 * period { self.cycle - period } else { 0.0 };
                self.start_cycle(p, length, period, beat);
            }

            if !self.frozen {
                (line_l[self.write], line_r[self.write]) = (x[0] as f32, x[1] as f32);
                self.write = if self.write + 1 == self.len { 0 } else { self.write + 1 };
                self.age += 1.0;
            }
            let blend = self.blend.next();
            let (dry, wet) = (self.dry.next(), self.wet.next());
            let words = (self.words[0].next(), self.words[1].next());
            let taps = [self.taps[0].next(), self.taps[1].next(), self.taps[2].next()];
            if self.on || blend > 0.0 {
                let steps = |c: f64| if grid > 3 { 0 } else { (c * (1 << grid) as f64 + 1e-9) as i64 };
                if grid > 3 || steps(self.cycle) != steps(self.cycle - 1.0 / beat) {
                    self.length = length;
                }
                if self.phase > 1.0 + 1e-9 {
                    self.phase -= 1.0;
                    self.speed = (self.speed * pitch).clamp(1.0 / 64.0, 64.0);
                    self.shorter = (self.shorter / time).clamp(1.0 / 256.0, 256.0);
                    self.room = period - self.cycle;
                    self.late = 0.0;
                    self.start_repeat(p, beat);
                }
                let samples = self.running() * beat;
                let moved = speed * self.speed;
                // The reference's head turns about its third sample, a sample short of it when backwards.
                let head = if MEASURED { (self.read - 2.0) * moved + if moved < 0.0 { 1.0 } else { 2.0 } } else { self.read * moved };
                let delay = self.age + self.offset - head + self.late;
                // Past the live sound the reference plays nothing; a slow head starts up to three samples ahead of it.
                let ahead = MEASURED && delay < -3.0;
                let delay = delay.clamp(1.0, furthest);
                let edge = |u: f64| if MEASURED { u } else { u * u * (3.0 - 2.0 * u) };
                let bent = |u: f64| (math::exp(u) - 1.0) / (e - 1.0);
                // A Length over the cycle has no shape of its own, and then a plain cycle runs on without a fade.
                let over = self.length > period + 1e-9;
                let own = if over { 1.0 } else { self.shape.at(self.phase, fade(samples), edge, edge) };
                let whole = if over && self.cycle_shape.plain() { 1.0 } else { self.cycle_shape.at(self.cycle / period, cycle_fade, edge, bent) };
                let gain = if ahead { 0.0 } else { own.min(whole) };
                for (ch, line) in [&*line_l, &*line_r].into_iter().enumerate() {
                    let sound = read_linear(line, self.write, delay);
                    let (low, high) = self.filters[ch].run(sound, words);
                    let mut y = taps[0] * sound + taps[1] * low + taps[2] * high;
                    y *= gain;
                    let [was, out] = &mut self.dc[ch];
                    *out = y - *was + dc * *out;
                    *was = y;
                    let y = dry * x[ch] + wet * *out;
                    let y = (x[ch] + blend * (y - x[ch])) as f32;
                    *(if ch == 0 { &mut left[i] } else { &mut right[i] }) = y;
                }
                self.read += 1.0;
                self.phase += 1.0 / samples;
            }
            self.cycle += 1.0 / beat;
        }
    }
    fn quiet_seconds(&self) -> f64 {
        // Backwards, a repeat reads as far back as the line goes.
        LONGEST / DESIGN_RATE + 0.1
    }
    fn at_rest(&self) -> bool {
        !self.frozen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flanger::tests::{full, run, smooth, survives};

    /// On, a quarter beat, everything else as it comes.
    const PLAIN: [f32; COUNT] = [1.0, 84.0, 4.0, 100.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 100.0, 0.0, 0.0, 0.0, 1000.0, 0.0, 63.0, 0.0];

    fn with(changes: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
        let mut p = full(&PLAIN);
        for &(i, v) in changes {
            p[i] = v;
        }
        p
    }

    /// An input that never comes back to a value within a few beats.
    fn ramp(n: usize) -> f32 {
        1.0 + n as f32 / 65536.0
    }

    /// Which sample is heard at the end of the block that `at` is in, less what `expected` makes of that time.
    fn check(p: [f32; MAX_PARAMS], at: usize, expected: impl Fn(f64) -> f64) {
        let mut k = YamahaBeatRepeat::new(44100.0);
        let mut memory = vec![0.0; YamahaBeatRepeat::memory(44100.0)];
        k.initialize(&p, &mut memory);
        for n in (0..=at).step_by(BLOCK) {
            let mut l: [f32; BLOCK] = core::array::from_fn(|i| ramp(n + i));
            let mut r = l;
            k.process(&p, 120.0, &mut memory, &mut l, &mut r);
        }
        // The blocker remembers the last sample read.
        let (heard, expected) = ((k.dc[0][0] - 1.0) * 65536.0, expected((at / BLOCK * BLOCK + BLOCK - 1) as f64));
        assert!((heard - expected).abs() < 1.5, "{at}: {heard} for {expected}");
    }

    #[test]
    fn stable_at_every_corner() {
        let corners = [
            (0.0, 1.0),
            (0.0, 127.0),
            (0.0, 4.0),
            (0.0, 100.0),
            (0.0, 100.0),
            (0.0, 100.0),
            (-1.0, 1.0),
            (-63.0, 63.0),
            (-63.0, 63.0),
            (0.0, 1.0),
            (0.0, 0.0),
            (0.0, 2.0),
            (0.0, 1.0),
            (0.0, 100.0),
            (0.0, 100.0),
            (0.0, 100.0),
            (0.0, 2.0),
            (14.1, 21100.0),
            (0.0, 12.7),
            (-63.0, 63.0),
            (-19.5, 12.0),
        ];
        survives::<YamahaBeatRepeat>(&corners);
        survives::<OscairnBeatRepeat>(&corners);
    }

    #[test]
    fn changes_do_not_click() {
        // Both keep a 100 Hz sine whole: the repeats are whole periods of it.
        let mut from = PLAIN;
        from[LENGTH] = 107.0;
        smooth::<OscairnBeatRepeat>(&from, &[(MIX, 0.0), (OUTPUT_LEVEL, 6.0), (FILTER, 1.0), (CUTOFF, 300.0), (RESONANCE, 6.0)]);
    }

    /// The samples the takes read, on a beat of 22050.
    #[test]
    fn repeats_are_the_measured_ones() {
        check(with(&[]), 3000, |n| n);
        for (at, lag) in [(8000, 5513.0), (13_000, 11_026.0), (19_000, 16_538.0)] {
            check(with(&[]), at, |n| n - lag);
        }
        // The next beat is live again.
        check(with(&[]), 24_000, |n| n);
        // Backwards from the start, into the beat before.
        check(with(&[(PLAY_SPEED, -1.0)]), 22_050 + 7500, |n| 22_053.0 - (n - 22_050.0 - 5513.0));
        // Frozen, the first beat's sound comes back in the next.
        check(with(&[(FREEZE, 1.0)]), 24_000, |n| n - 22_050.0);
        // Pitch Sweep 32 is a quarter faster at each repeat, Time Sweep 32 a quarter shorter.
        check(with(&[(PITCH_SWEEP, 32.0)]), 7500, |n| 2.0 + 1.25 * (n - 5513.0 - 2.0));
        check(with(&[(TIME_SWEEP, 32.0)]), 11_000, |n| n - 5513.0 - 4410.0);
        // Quarter cycles of 5512.5 samples are still on the beat after 41 of them.
        check(with(&[(LENGTH, 50.0), (CYCLE, 2.0)]), 228_783, |n| n - 2757.0);
    }

    #[test]
    fn shapes_of_short_cycles_are_the_measured_ones() {
        let level = |changes: &[(usize, f32)], at: usize| {
            let p = with(changes);
            // 2 kHz: far above the blocker, and not in step with the blocks.
            let out = run::<YamahaBeatRepeat>(44100.0, 44_096, |_| p, |n| (n as f32 * 0.3).sin());
            (at..at + 63).fold(0.0f32, |m, n| m.max(out[n][0].abs()))
        };
        // Half a cycle of a whole beat's length: its gate counts for nothing, the cycle's own does.
        assert!(level(&[(LENGTH, 127.0), (CYCLE, 1.0), (GATE_TIME, 25.0)], 22_050 + 8000) > 0.9);
        assert!(level(&[(LENGTH, 127.0), (CYCLE, 1.0), (CYCLE_GATE, 48.0)], 22_050 + 8000) < 0.05);
        // At a whole cycle it does count.
        assert!(level(&[(LENGTH, 127.0), (GATE_TIME, 25.0)], 22_050 + 8000) < 0.05);
        // Eighths, each half as fast again: the sixth catches up with the live sound and falls silent.
        let fast = [(LENGTH, 50.0), (PITCH_SWEEP, 63.0)];
        assert!(level(&fast, 22_050 + 11_500) > 0.5);
        assert!(level(&fast, 22_050 + 16_300) < 0.05);
    }

    #[test]
    fn off_is_the_sound_itself() {
        let out = run::<YamahaBeatRepeat>(44100.0, 9600, |_| with(&[(REPEAT, 0.0), (MIX, 0.0), (OUTPUT_LEVEL, 12.0)]), ramp);
        assert!(out.iter().enumerate().all(|(n, y)| y[0] == ramp(n)));
    }

    /// A click 1.9 s before a cycle that runs backwards comes 1.9 s into it, 3.8 s after it was played.
    #[test]
    fn a_slow_backward_repeat_is_not_cut_off() {
        fn check<K: Kernel>() {
            let rate = 44100.0;
            let mut memory = vec![0.0; K::memory(rate)];
            let mut framed = crate::block::Framed::<K>::new(rate, with(&[(LENGTH, 127.0), (PLAY_SPEED, -1.0)]));
            framed.initialize(&mut memory);
            // A beat is 3 s at 20 BPM.
            let click = (1.1 * rate) as usize / BLOCK;
            let mut heard = 0.0f32;
            for b in 0..(6.0 * rate) as usize / BLOCK {
                let mut l = [if b == click { 1.0 } else { 0.0 }; BLOCK];
                let mut r = l;
                framed.run(20.0, &mut memory, None, &mut l, &mut r);
                if b > click + 1 {
                    heard = l.iter().fold(heard, |a, x| a.max(x.abs()));
                    // The host stops calling a plugin whose tail is over.
                    if !framed.tail() {
                        break;
                    }
                }
            }
            assert!(heard > 0.5, "{}: {heard}", core::any::type_name::<K>());
        }
        check::<YamahaBeatRepeat>();
        check::<OscairnBeatRepeat>();
    }
}
