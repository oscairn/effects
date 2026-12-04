// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Delay (C++: oscairn/oscairn plugins/delay/delay.cpp): a tempo-synced stereo ping-pong delay. The delay
//! time is a number of beats at the tempo; each repeat crosses to the other side. When the tempo changes the time
//! glides to the new value (a 50 ms time constant, at most half a sample per sample) rather than jumping. Sample
//! accurate: it runs on any run of frames, with no block of its own.
use crate::math;

/// The longest delay, in seconds; the two lines hold this much.
pub const MAX_DELAY_SECONDS: f64 = 2.0;

/// The three parameters, as the plugin's table has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub beats: f64,
    pub feedback: f64,
    pub wet: f64,
}

pub struct Delay {
    rate: f64,
    glide: f64,
    size: usize,
    write: usize,
    delay: f64, // the current delay in samples, gliding; -1 until the first run
    nonzero: usize,
}

impl Delay {
    /// f32 of memory at `rate`: the two lines.
    pub fn memory(rate: f64) -> usize {
        2 * line(rate)
    }
    pub fn new(rate: f64) -> Delay {
        Delay { rate, glide: 1.0 - math::exp(-1.0 / (0.05 * rate)), size: line(rate), write: 0, delay: -1.0, nonzero: 0 }
    }
    pub fn clear(&mut self, memory: &mut [f32]) {
        memory[..2 * self.size].fill(0.0);
        self.write = 0;
        self.delay = -1.0;
        self.nonzero = 0;
    }
    /// Something is still sounding in the lines.
    pub fn tail(&self) -> bool {
        self.nonzero != 0
    }
    /// A run of frames in place, the settings constant through it.
    pub fn run(&mut self, s: Settings, tempo: f64, memory: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let size = self.size;
        let (lines_l, rest) = memory.split_at_mut(size);
        let lines_r = &mut rest[..size];
        let target = math::round((s.beats * 60.0 / tempo * self.rate).clamp(1.0, (size - 2) as f64));
        if self.delay < 0.0 {
            self.delay = target;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if self.delay != target {
                // At most half a sample per sample: the echoes bend in pitch by up to half while gliding, never
                // backwards.
                self.delay += ((target - self.delay) * self.glide).clamp(-0.5, 0.5);
                if (target - self.delay).abs() < 1e-3 {
                    self.delay = target;
                }
            }
            // Read between samples while gliding; at a whole number of samples this is exactly the stored sample.
            let whole = math::floor(self.delay);
            let frac = (self.delay - whole) as f32;
            let read = (self.write + size - whole as usize) % size;
            let older = (read + size - 1) % size;
            let (dry_l, dry_r) = (*l, *r);
            let echo_l = if frac == 0.0 { lines_l[read] } else { lines_l[read] + frac * (lines_l[older] - lines_l[read]) };
            let echo_r = if frac == 0.0 { lines_r[read] } else { lines_r[read] + frac * (lines_r[older] - lines_r[read]) };
            // Ping-pong: the left line is fed from the input and the right echoes, and the other way round.
            let store = |slot: &mut f32, value: f64, nonzero: &mut usize| {
                *nonzero -= (*slot != 0.0) as usize;
                // Bound tails and avoid denormals below -240 dBFS.
                *slot = if value.abs() < 1e-12 { 0.0 } else { value as f32 };
                *nonzero += (*slot != 0.0) as usize;
            };
            store(&mut lines_l[self.write], 0.5 * (dry_l + dry_r) as f64 + s.feedback * echo_r as f64, &mut self.nonzero);
            store(&mut lines_r[self.write], s.feedback * echo_l as f64, &mut self.nonzero);
            self.write = (self.write + 1) % size;
            *l = (dry_l as f64 + s.wet * echo_l as f64) as f32;
            *r = (dry_r as f64 + s.wet * echo_r as f64) as f32;
        }
    }
}

fn line(rate: f64) -> usize {
    (MAX_DELAY_SECONDS * rate) as usize + 1
}
