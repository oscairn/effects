// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary's state: the values the host gave it load into a fresh instance and read back the same.
use oscairn_effects::clap_entry;
use oscairn_plugin::testing::{Harness, Send};

#[test]
fn the_state_round_trips() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 512).unwrap();
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(
        &mut input,
        &mut output,
        &[
            Send::Param { time: 0, id: 1, value: 2.0 },
            Send::Param { time: 0, id: 2, value: 2.0 },
            Send::Param { time: 0, id: 13, value: 1200.0 },
            Send::Param { time: 0, id: 19, value: 0.5 },
        ],
    );
    let saved = h.save().unwrap();
    let values = oscairn_plugin::read_state(&saved).unwrap().unwrap().values;
    assert_eq!(values.len(), 20, "every parameter is in the state");
    for (id, value) in [(1, 2.0), (2, 2.0), (13, 1200.0), (19, 0.5)] {
        assert_eq!(values.iter().find(|(i, _)| *i == id), Some(&(id, value)));
    }
    let mut fresh = Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 512).unwrap();
    assert!(fresh.load(&saved));
    assert_eq!(fresh.save().unwrap(), saved);
    // A state saved by the plugin loads into a fresh instance and renders the same.
    let mut again = vec![vec![0.0f32; 512]; 2];
    fresh.process(&mut input, &mut output, &[]);
    fresh.process(&mut input, &mut again, &[]);
    assert_eq!(output, again);
}
