// SPDX-License-Identifier: AGPL-3.0-or-later
//! Control Flanger and Control Phaser: the VCM flanger and the stereo VCM phaser without their LFO. A control moves the
//! sweep by hand between a lower and an upper end. The reference's match the existing models at a standing sweep
//! (`data/measurements/ring-spiral/README.md`).
use crate::flanger::{vcm_params, VcmFlanger};
use crate::oscairn_chorus::value;
use crate::phaser::{self, VcmPhaserStereo};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Both start with these; the others are the swept model's from its feedback on.
pub mod params {
    pub const CONTROL: usize = 0;
    pub const LOWER: usize = 1;
    pub const UPPER: usize = 2;
    pub const FEEDBACK: usize = 3;
}

/// The swept models' first parameters, which are the same in both.
const SPEED: usize = vcm_params::SPEED;
const MANUAL: usize = vcm_params::MANUAL;
const DEPTH: usize = vcm_params::DEPTH;
const _: () = assert!(phaser::params::MANUAL == MANUAL && phaser::params::DEPTH == DEPTH && phaser::params::FEEDBACK == params::FEEDBACK);

pub struct Controlled<K>(K);

pub type YamahaControlFlanger = Controlled<VcmFlanger>;
pub type YamahaControlPhaser = Controlled<VcmPhaserStereo>;

/// The swept model's parameters: standing where the control is. An upper end below the lower one counts as the lower.
fn standing(p: &[f32; MAX_PARAMS]) -> [f32; MAX_PARAMS] {
    let [control, lower, upper] = [(params::CONTROL, 64.0), (params::LOWER, 0.0), (params::UPPER, 127.0)].map(|(i, d)| value(p[i], 0.0, 127.0, d));
    let mut swept = *p;
    swept[SPEED] = 0.0;
    swept[MANUAL] = (lower + (upper - lower).max(0.0) * control / 127.0) as f32;
    swept[DEPTH] = 0.0;
    swept
}

impl<K: Kernel> Kernel for Controlled<K> {
    const PARAMS: usize = K::PARAMS;

    fn memory(rate: f64) -> usize {
        K::memory(rate)
    }
    fn new(rate: f64) -> Self {
        Self(K::new(rate))
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        self.0.initialize(&standing(params), memory);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.0.process(&standing(params), tempo, memory, left, right);
    }
    fn quiet_seconds(&self) -> f64 {
        self.0.quiet_seconds()
    }
    fn at_rest(&self) -> bool {
        self.0.at_rest()
    }
}
