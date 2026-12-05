// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rotary kernel allocates nothing on the audio thread: a counting global allocator around `run`.
//! Its own test binary, so no other test's allocations are counted.
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::SeqCst);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::SeqCst);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn process_allocates_nothing() {
    let rate = 48000.0;
    let mut rotary = Rotary::new(rate);
    let mut memory = vec![0.0f32; Rotary::memory(rate)];
    rotary.clear(&mut memory);
    let mut p = [0.0f32; MAX_PARAMS];
    p[SPEED] = 2.0;
    p[HORN_FAST] = 6.0;
    p[HORN_ACCEL] = 0.1;
    p[HORN_BRAKE] = 0.1;
    p[DRUM_FAST] = 1.0;
    p[DRUM_ACCEL] = 0.1;
    p[DRUM_BRAKE] = 0.1;
    p[HORN_LEVEL] = 0.8;
    p[DRUM_LEVEL] = 0.8;
    p[CROSSOVER] = 800.0;
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 1.0;
    p[MIC_ANGLE] = 90.0;
    p[TONE] = 0.5;
    p[MIX] = 1.0;
    p[DRIVE] = 1.0;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    let mut left = vec![0.0f32; 128];
    let mut right = vec![0.0f32; 128];
    // Warm the rotors and the filters up, so the measured call is the steady state.
    for _ in 0..100 {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    let before = ALLOCS.load(Ordering::SeqCst);
    for _ in 0..100 {
        rotary.run(&p, &mut memory, &mut left, &mut right);
    }
    let after = ALLOCS.load(Ordering::SeqCst);
    assert_eq!(after, before, "{} allocations in 100 blocks", after - before);
}
