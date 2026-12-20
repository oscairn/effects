// SPDX-License-Identifier: AGPL-3.0-or-later
//! Values reach the kernel of the mode in use: after a Mode change mid-stream (the kernel is rebuilt on the main
//! thread) and after a state load while running (no rebuild), the render uses the new values, not the defaults.
use oscairn_effects::clap_entry;
use oscairn_plugin::testing::{Harness, Send};
use std::ffi::CString;

const ID: &str = "org.oscairn.effects.reverb";
// Reverb 2's predelay, room size and mix (ids 512 + n), not the defaults.
const VALUES: [(u32, f64); 3] = [(512, 0.3), (513, 0.8), (521, 0.9)];

fn new() -> Harness {
    Harness::new(&clap_entry, &CString::new(ID).unwrap(), 48000.0, 4096).unwrap()
}
fn state(mode: u32, values: &[(u32, f64)]) -> Vec<u8> {
    let mut s = format!("oscairn-effects-1 {ID}\n1={mode}\n");
    for (id, v) in values {
        s += &format!("{id}={v}\n");
    }
    s.into_bytes()
}
fn run(h: &mut Harness, blocks: usize, events: &[Send]) -> Vec<f32> {
    let mut out = Vec::new();
    for b in 0..blocks {
        let mut i: Vec<Vec<f32>> = (0..2).map(|c| (0..128).map(|n| if b < 4 { ((n * (c + 3)) as f32 * 0.37).sin() * 0.5 } else { 0.0 }).collect()).collect();
        let mut o = vec![vec![0.0; 128]; 2];
        h.process(&mut i, &mut o, if b == 0 { events } else { &[] });
        out.extend_from_slice(&o[0]);
        out.extend_from_slice(&o[1]);
    }
    out
}

#[test]
fn a_mode_change_mid_stream_uses_the_values_set() {
    let events = |extra: &[(u32, f64)]| {
        let mut e = vec![Send::Param { time: 0, id: 1, value: 2.0 }];
        e.extend(extra.iter().map(|&(id, value)| Send::Param { time: 0, id, value }));
        e
    };
    let (mut a, mut plain) = (new(), new());
    assert!(a.load(&state(1, &[])) && plain.load(&state(1, &[])));
    run(&mut a, 3, &[]);
    run(&mut plain, 3, &[]);
    run(&mut a, 1, &events(&VALUES));
    run(&mut plain, 1, &events(&[]));
    a.main_thread();
    plain.main_thread();
    let got = run(&mut a, 8, &[]);
    let mut want = new();
    assert!(want.load(&state(2, &VALUES)));
    assert_eq!(got, run(&mut want, 8, &[]), "the rebuilt kernel runs with the values set");
    assert_ne!(got, run(&mut plain, 8, &[]), "and not with the defaults");
}

#[test]
fn a_state_load_while_running_reaches_the_kernel() {
    let (mut a, mut plain) = (new(), new());
    assert!(a.load(&state(2, &[])) && plain.load(&state(2, &[])));
    run(&mut a, 3, &[]);
    run(&mut plain, 3, &[]);
    assert!(a.load(&state(2, &VALUES)));
    assert_ne!(run(&mut a, 8, &[]), run(&mut plain, 8, &[]), "the loaded values are used");
}
