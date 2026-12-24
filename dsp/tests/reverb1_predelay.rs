// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reverb 1's Pre-Delay over its whole range: the first reflection moves by the time set, also past the taps' own
//! line (32768 samples), and the reverb keeps sounding until it has come.
use oscairn_effects_dsp::block::Framed;
use oscairn_effects_dsp::reverb1::{params::*, Reverb1};
use oscairn_effects_dsp::{Kernel, MAX_PARAMS};

/// The frame of an impulse's first reflection, with the memory full of old samples before the start.
fn first_reflection(rate: f64, predelay: f32) -> usize {
    let mut p = [0.0; MAX_PARAMS];
    (p[PREDELAY], p[ROOM_SIZE], p[DECAY_TIME], p[LOW_CUT], p[HIGH_CUT], p[MIX]) = (predelay, 0.5, 1.0, -60.0, 70.0, 1.0);
    let mut memory = vec![0.5; Reverb1::memory(rate)];
    let mut fx = Framed::<Reverb1>::new(rate, p);
    fx.initialize(&mut memory);
    let mut at = 0;
    loop {
        let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
        if at == 0 {
            (l[0], r[0]) = (1.0, 1.0);
        }
        fx.run(120.0, &mut memory, None, &mut l, &mut r);
        // The Mix glides up to wet in the first blocks: what is heard there is the dry impulse.
        if let Some(i) = l.iter().position(|x| x.abs() > 1e-6).filter(|_| at > 0) {
            return at + i;
        }
        at += 512;
        assert!(fx.tail(), "asleep after {at} frames, before the reflection (rate {rate}, Pre-Delay {predelay})");
    }
}

#[test]
fn the_pre_delay_never_folds_back() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let near = first_reflection(rate, -8.0);
        for predelay in [-1.0f32, 0.0, 1.0, 3.0, 5.0] {
            let want = (rate * 2f64.powf(predelay as f64)) as usize - (rate as f32 * 2f32.powf(-8.0)) as usize;
            let got = first_reflection(rate, predelay) - near;
            assert!(got.abs_diff(want) <= 1, "rate {rate}, Pre-Delay {predelay}: {got} frames later, not {want}");
        }
    }
}
