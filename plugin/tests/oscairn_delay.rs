// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Delay keeps the C++ build's saved states: they load, read back, and survive the port's own save.
use oscairn_effects::clap_entry;
use oscairn_plugin::testing::Harness;

#[test]
fn opens_the_cpp_builds_state_and_refuses_values_out_of_range() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.delay", 48000.0, 512).unwrap();
    assert!(h.load(b"oscairn-delay-1 0.5 0.80000000000000004 0.59999999999999998\n"));
    let values = oscairn_plugin::read_state(&h.save().unwrap()).unwrap().unwrap().values;
    assert_eq!(values, vec![(1, 0.5), (2, 0.8), (3, 0.6)]);
    assert!(!h.load(b"oscairn-delay-1 0.5 0.99 0.6\n")); // feedback above 0.95
    assert!(!h.load(b"oscairn-delay-1 0.5 0.8\n"));
    // A refused state leaves the values as they were.
    let after = oscairn_plugin::read_state(&h.save().unwrap()).unwrap().unwrap().values;
    assert_eq!(after, values);
}

#[test]
fn echoes_cross_sides_at_the_tempo() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.delay", 48000.0, 512).unwrap();
    assert!(h.load(b"oscairn-delay-1 0.5 0.5 1\n")); // half a beat at 120 BPM: 12,000 frames
    let mut out = vec![vec![0.0; 500]; 2];
    let mut left = Vec::new();
    let mut right = Vec::new();
    for b in 0..60 {
        let mut input = vec![vec![0.0; 500]; 2];
        if b == 0 {
            input[0][0] = 1.0;
        }
        h.process(&mut input, &mut out, &[]);
        left.extend_from_slice(&out[0]);
        right.extend_from_slice(&out[1]);
    }
    assert_eq!(left[0], 1.0); // the dry impulse
    assert_eq!((left[12000], right[12000]), (0.5, 0.0)); // the left line holds half the mono sum
    assert_eq!((left[24000], right[24000]), (0.0, 0.25)); // and crosses to the right
}
