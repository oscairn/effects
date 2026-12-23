// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the Amp Chain plugin's insert types share: the parameters taken when they change, the output held to full
//! scale, and rest. An [`Insert`] is the sound of one, a frame at a time.
use crate::mono_amp::ramp_frames;
use crate::{Kernel, BLOCK, MAX_PARAMS};

const REST_LEVEL: f64 = 1e-7;

pub trait Insert {
    const PARAMS: usize;
    fn new(rate: f64) -> Self;
    /// Takes the parameters; `now` at once, else over `n` frames.
    fn set(&mut self, p: &[f32], n: i32, now: bool);
    /// Called before every block of frames.
    fn block(&mut self, _tempo: f64, _left: &[f32; BLOCK], _right: &[f32; BLOCK]) {}
    fn run(&mut self, x: [f64; 2]) -> [f64; 2];
    /// Its slow states have come to rest.
    fn still(&self) -> bool {
        true
    }
}

pub struct Inserted<I: Insert> {
    rate: f64,
    insert: I,
    level: f64,
    last: [f32; MAX_PARAMS],
}

impl<I: Insert> Inserted<I> {
    fn update(&mut self, params: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..I::PARAMS] != params[..I::PARAMS] {
            self.last[..I::PARAMS].copy_from_slice(&params[..I::PARAMS]);
            self.insert.set(&params[..I::PARAMS], ramp_frames(self.rate), now);
        }
    }
}

impl<I: Insert> Kernel for Inserted<I> {
    const PARAMS: usize = I::PARAMS;

    fn memory(_rate: f64) -> usize {
        0
    }

    fn new(rate: f64) -> Self {
        Inserted { rate, insert: I::new(rate), level: 0.0, last: [f32::NAN; MAX_PARAMS] }
    }

    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }

    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        self.insert.block(tempo, left, right);
        self.level = 0.0;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let y = self.insert.run(x);
            for v in x.into_iter().chain(y) {
                self.level = self.level.max(v.abs());
            }
            *l = y[0].clamp(-1.0, 1.0) as f32;
            *r = y[1].clamp(-1.0, 1.0) as f32;
        }
    }

    fn at_rest(&self) -> bool {
        self.level < REST_LEVEL && self.insert.still()
    }
}
