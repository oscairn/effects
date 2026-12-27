// SPDX-License-Identifier: AGPL-3.0-or-later
//! A kernel run in its own blocks of [`BLOCK`] frames, whatever the host's block size (C++: OscairnEffects.cpp's
//! process and runBlock). The input of a block is gathered, the block runs when it is full, and its output plays
//! during the next: a latency of [`BLOCK`] frames, the same at every host block size. It also keeps the tail: how
//! long the output has been quiet against the kernel's quiet time.
use crate::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

pub struct Framed<K: Kernel> {
    pub kernel: K,
    /// The kernel's parameter table, read when a block runs.
    pub params: [f32; MAX_PARAMS],
    rate: f64,
    in_l: [f32; BLOCK],
    in_r: [f32; BLOCK],
    side: [[f32; BLOCK]; 2],
    out_l: [f32; BLOCK],
    out_r: [f32; BLOCK],
    pos: usize,
    quiet_blocks: u32,
    quiet_limit: u32,
    tail: bool,
}

/// Any frame other than zero (NaN included).
pub fn sound(l: &[f32], r: &[f32]) -> bool {
    l.iter().zip(r).fold(false, |any, (a, b)| any | (*a != 0.0) | (*b != 0.0))
}

/// Non-finite input samples become silence: one in a feedback path would stay there for good.
pub(crate) fn zero_non_finite(x: &mut [f32]) {
    for x in x {
        *x = if x.is_finite() { *x } else { 0.0 };
    }
}

impl<K: Kernel> Framed<K> {
    pub fn new(rate: f64, params: [f32; MAX_PARAMS]) -> Self {
        Framed {
            kernel: K::new(rate),
            params,
            rate,
            in_l: [0.0; BLOCK],
            in_r: [0.0; BLOCK],
            side: [[0.0; BLOCK]; 2],
            out_l: [0.0; BLOCK],
            out_r: [0.0; BLOCK],
            pos: 0,
            quiet_blocks: 1,
            quiet_limit: 1,
            tail: false,
        }
    }
    /// Apply a data-driven voicing loaded from a model JSON file (main thread, before `initialize`).
    pub fn set_voicing(&mut self, voicing: EffectVoicing) {
        self.kernel.set_voicing(voicing);
    }
    /// The kernel as built, with the current parameters, and the block buffers empty.
    pub fn initialize(&mut self, memory: &mut [f32]) {
        self.kernel.initialize(&self.params, memory);
        self.quiet_limit = self.limit();
        self.clear();
    }
    /// The block buffers empty and the tail over (the kernel untouched).
    pub fn clear(&mut self) {
        self.in_l = [0.0; BLOCK];
        self.in_r = [0.0; BLOCK];
        self.side = [[0.0; BLOCK]; 2];
        self.out_l = [0.0; BLOCK];
        self.out_r = [0.0; BLOCK];
        self.pos = 0;
        self.quiet_blocks = self.quiet_limit;
        self.tail = false;
    }
    fn limit(&self) -> u32 {
        (crate::math::ceil(self.kernel.quiet_seconds() * self.rate / BLOCK as f64) as u32).max(1)
    }
    /// Still sounding: the output has not been quiet for the kernel's quiet time.
    pub fn tail(&self) -> bool {
        self.tail
    }
    /// Input waits in the block buffer.
    pub fn holds_input(&self) -> bool {
        sound(&self.in_l[..self.pos], &self.in_r[..self.pos]) || sound(&self.side[0][..self.pos], &self.side[1][..self.pos])
    }
    /// Frames through in place: each input frame goes into the block, non-finite samples as silence, and the frame
    /// `BLOCK` earlier comes out. Returns whether every input frame was silent. `side` is the side input, as long as the
    /// main one, for a kernel that has one ([`Kernel::side`]): what it holds of it shows in [`Kernel::at_rest`].
    pub fn run(&mut self, tempo: f64, memory: &mut [f32], side: Option<[&[f32]; 2]>, left: &mut [f32], right: &mut [f32]) -> bool {
        let mut silent = true;
        let mut i = 0;
        while i < left.len() {
            let n = (left.len() - i).min(BLOCK - self.pos);
            let (l, r) = (&mut left[i..i + n], &mut right[i..i + n]);
            let p = self.pos;
            self.in_l[p..p + n].copy_from_slice(l);
            self.in_r[p..p + n].copy_from_slice(r);
            zero_non_finite(&mut self.in_l[p..p + n]);
            zero_non_finite(&mut self.in_r[p..p + n]);
            l.copy_from_slice(&self.out_l[p..p + n]);
            r.copy_from_slice(&self.out_r[p..p + n]);
            if let Some(side) = side {
                for (held, side) in self.side.iter_mut().zip(side) {
                    held[p..p + n].copy_from_slice(&side[i..i + n]);
                    zero_non_finite(&mut held[p..p + n]);
                }
            }
            silent = silent && !sound(&self.in_l[p..p + n], &self.in_r[p..p + n]);
            i += n;
            self.pos += n;
            if self.pos == BLOCK {
                self.pos = 0;
                self.block(tempo, memory);
            }
        }
        silent
    }
    fn block(&mut self, tempo: f64, memory: &mut [f32]) {
        self.quiet_limit = self.limit();
        let input = self.in_l.iter().zip(&self.in_r).fold(false, |any, (a, b)| any | (a.abs() > 0.0) | (b.abs() > 0.0));
        self.out_l = self.in_l;
        self.out_r = self.in_r;
        self.kernel.side(&self.side[0], &self.side[1]);
        self.kernel.process(&self.params, tempo, memory, &mut self.out_l, &mut self.out_r);
        let output = self.out_l.iter().zip(&self.out_r).fold(false, |any, (a, b)| any | (a.abs() >= 1e-7) | (b.abs() >= 1e-7));
        // Quiet: no input, output below -140 dBFS and the kernel at rest, for the kernel's quiet time.
        if input || output || !self.kernel.at_rest() {
            self.quiet_blocks = 0;
        } else if self.quiet_blocks < self.quiet_limit {
            self.quiet_blocks += 1;
        }
        self.tail = self.quiet_blocks < self.quiet_limit;
    }
}
