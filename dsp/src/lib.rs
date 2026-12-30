// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn's effect kernels (oscairn/oscairn#445). Each kernel is the signal path alone: no allocation, no lock, no
//! thread, no standard library unless the `std` feature is on. A kernel names how much memory it needs at a rate
//! ([`Kernel::memory`]) and the host glue hands that in on every call, so the same kernel can run where memory is a
//! static arena (an embedded target) or a heap buffer (a CLAP plugin). The parameters arrive as the kernel's own
//! float table, indexed as the C++ effects' were.
#![cfg_attr(not(feature = "std"), no_std)]
// The kernels keep the C++ effects' indexed loops, so a port reads line for line against them.
#![allow(clippy::needless_range_loop)]
#[cfg(not(any(feature = "std", feature = "libm")))]
compile_error!("oscairn-effects-dsp needs the `std` feature or the `libm` feature for its float functions");

pub mod amp_chain;
pub mod amp_simulator;
pub mod amp_simulator_2;
pub mod analog_delay;
pub mod analog_phaser;
pub mod auto_synth;
pub mod bbd_chorus;
pub mod bbd_ensemble;
pub mod bbd_flanger;
pub mod beat_repeat;
pub mod bit_crusher;
pub mod block;
pub mod booster;
pub mod burst;
pub mod cabinet;
pub mod channel_strip;
pub mod chorus;
pub mod clean_combo;
pub mod comb_room;
pub mod comp;
pub mod comp_distortion;
pub mod control_delay;
pub mod control_filter;
pub mod control_sweep;
pub mod cross;
pub mod damper;
pub mod delay;
pub mod delays;
pub mod distortion_delay;
pub mod dynamic_sweep;
pub mod dynamics;
pub mod enhancer;
pub mod ensemble;
pub mod envelope_ring;
pub mod eq;
pub mod eqs;
pub mod flanger;
pub mod hall;
pub mod hd_reverb;
pub mod high_gain_head;
pub mod insert;
pub mod isolator;
pub mod lead_stack;
pub mod level_comp;
pub mod lofi;
pub mod math;
pub mod mid_side;
pub mod mini_filter;
pub mod modulated_drive;
pub mod mono_amp;
pub mod monotank;
pub mod multi_fx;
pub mod multiband;
pub mod oscairn_amp;
pub mod oscairn_chorus;
pub mod oscairn_delay;
pub mod oscairn_tremolo;
pub mod overdrive;
pub mod oversample;
pub mod parallel;
pub mod phaser;
pub mod pitch_shift;
pub mod plate;
pub mod presence;
pub mod ratematch;
pub mod rev_x_hall;
pub mod rev_x_room;
pub mod reverb1;
pub mod reverb2;
pub mod ring_modulator;
pub mod rotary;
pub mod scooped_combo;
mod sections;
pub mod shimmer;
pub mod slice;
pub mod spiral;
pub mod stereo_optimizer;
pub mod stereo_preamp;
pub mod talking;
pub mod tank;
pub mod tape_delay;
pub mod tech_modulation;
pub mod tremolo_rotary;
pub mod turntable;
pub mod two_channel_combo;
pub mod vinyl_break;
pub mod vocoder;
pub mod voiced_clean_combo;
pub mod voiced_overdrive;
pub mod wah;
pub mod wave_folder;
mod wave_folder_patterns;

/// The parameter slots a kernel's table has (expanded from 32 to 64 to fit the 8-band Parametric EQ's 41 parameters).
pub const MAX_PARAMS: usize = 64;
/// The block a kernel processes at once, in frames; the glue buffers the host's blocks into these.
pub const BLOCK: usize = 16;

/// Data-driven voicing table loaded from a model item's `"voicing"` JSON object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectVoicing {
    TapeDelay(tape_delay::TapeDelayVoicing),
    BbdEnsemble(bbd_ensemble::BbdEnsembleVoicing),
    BbdFlanger(bbd_flanger::BbdFlangerVoicing),
    AnalogPhaser(analog_phaser::AnalogPhaserVoicing),
    CleanCombo(voiced_clean_combo::CleanComboVoicing),
    Overdrive(voiced_overdrive::OverdriveVoicing),
}

/// An effect kernel, in the C++ effects' contract: built for a sample rate, initialized (cleared, parameters read),
/// then run a [`BLOCK`] at a time in place.
pub trait Kernel {
    /// The parameters it reads, at indices 0..PARAMS of the table.
    const PARAMS: usize;
    /// How many f32 of memory it needs at `rate` (delay lines and the like); handed to every call after.
    fn memory(rate: f64) -> usize;
    /// A kernel for `rate`, its memory not yet touched.
    fn new(rate: f64) -> Self;
    /// Apply a data-driven voicing loaded from a model JSON file (main thread, before `initialize`).
    fn set_voicing(&mut self, _voicing: EffectVoicing) {}
    /// As constructed: memory cleared, filters and ramps at rest, the parameters taken at once.
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]);
    /// The side input's next block (a vocoder's modulator), before `process`; for the kernels that have one.
    fn side(&mut self, _left: &[f32; BLOCK], _right: &[f32; BLOCK]) {}
    /// One block in place; `tempo` in BPM.
    fn process(&mut self, params: &[f32; MAX_PARAMS], tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]);
    /// How long the output may stay silent while it still holds sound (the longest gap between echoes).
    fn quiet_seconds(&self) -> f64 {
        0.1
    }
    /// Nothing moves on in silence but free-running LFOs, so sleeping leaves no stale state. (An EQ's fit does, until
    /// it is done.)
    fn at_rest(&self) -> bool {
        true
    }
}
