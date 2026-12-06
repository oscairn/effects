// SPDX-License-Identifier: AGPL-3.0-or-later
//! The overdrive kernel allocates nothing on the audio thread: a counting global allocator around `run`.
//! Its own test binary, so no other test's allocations are counted.
use oscairn_effects_dsp::overdrive::*;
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
    let mut overdrive = Overdrive::new(rate);
    let mut p = [0.0f32; MAX_PARAMS];
    p[DRIVE] = 1.0;
    p[OUTPUT] = 0.0;
    p[MIX] = 1.0;
    let mut left = vec![0.0f32; 128];
    let mut right = vec![0.0f32; 128];
    // Warm the path up, so the measured call is the steady state.
    for _ in 0..100 {
        overdrive.run(&p, &mut left, &mut right);
    }
    let before = ALLOCS.load(Ordering::SeqCst);
    for _ in 0..100 {
        overdrive.run(&p, &mut left, &mut right);
    }
    let after = ALLOCS.load(Ordering::SeqCst);
    assert_eq!(after, before, "{} allocations in 100 blocks", after - before);
}
