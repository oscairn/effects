// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary's state: the values the host gave it load into a fresh instance and read back the same, and a
//! state saved before the drive parameters existed (version 1) loads with the drive at 0.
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
            Send::Param { time: 0, id: 1, value: 1.0 },
            Send::Param { time: 0, id: 2, value: 2.0 },
            Send::Param { time: 0, id: 13, value: 1200.0 },
            Send::Param { time: 0, id: 19, value: 0.5 },
            Send::Param { time: 0, id: 21, value: 1.0 },
            Send::Param { time: 0, id: 22, value: 0.5 },
            Send::Param { time: 0, id: 23, value: 1.5 },
        ],
    );
    let saved = h.save().unwrap();
    let values = oscairn_plugin::read_state(&saved).unwrap().unwrap().values;
    assert_eq!(values.len(), 23, "every parameter is in the state");
    for (id, value) in [(1, 1.0), (2, 2.0), (13, 1200.0), (19, 0.5), (21, 1.0), (22, 0.5), (23, 1.5)] {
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

#[test]
fn a_state_from_before_the_drive_loads_with_the_drive_off() {
    // A version 1 state: the same format, the 20 parameters the plugin had before the drive, no drive ids.
    let mut old = Vec::new();
    old.extend_from_slice(b"OSCS");
    old.push(1);
    old.extend_from_slice(&1u32.to_le_bytes());
    old.extend_from_slice(&20u32.to_le_bytes());
    // The 20 parameters at the values version 1 shipped as defaults.
    let v1 = [
        (1u32, 0.0f64),
        (2, 1.0),
        (13, 800.0),
        (19, 1.0),
        (20, 0.0),
        (3, 0.8),
        (4, 0.8),
        (5, 0.8),
        (6, 6.0),
        (7, 1.5),
        (8, 1.0),
        (9, 0.4),
        (10, 0.9),
        (11, 2.0),
        (12, 1.5),
        (14, 0.7),
        (15, 0.7),
        (16, 1.0),
        (17, 90.0),
        (18, 0.5),
    ];
    for (id, value) in v1 {
        old.extend_from_slice(&id.to_le_bytes());
        old.extend_from_slice(&value.to_le_bytes());
    }
    old.extend_from_slice(&0u32.to_le_bytes());
    let mut h = Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 512).unwrap();
    assert!(h.load(&old), "the version 1 state loads");
    // The drive parameters are at their defaults (0, 1, 1), and the state saves as version 2 with them.
    let saved = h.save().unwrap();
    let state = oscairn_plugin::read_state(&saved).unwrap().unwrap();
    assert_eq!(state.version, 2);
    for (id, value) in [(21, 0.0), (22, 1.0), (23, 1.0)] {
        assert_eq!(state.values.iter().find(|(i, _)| *i == id), Some(&(id, value)), "parameter {id}");
    }
    // And every value the old state held is kept, through a render.
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(&mut input, &mut output, &[]);
    let saved = h.save().unwrap();
    let state = oscairn_plugin::read_state(&saved).unwrap().unwrap();
    for (id, value) in v1 {
        assert_eq!(state.values.iter().find(|(i, _)| *i == id), Some(&(id, value)), "parameter {id}");
    }
}

#[test]
fn a_state_with_a_model_past_the_end_loads() {
    // A state saved when the Model list had four entries holds model 3; the list is now two, so 3 is past the end
    // and the kernel loads it as model 0. The state still loads.
    let mut old = Vec::new();
    old.extend_from_slice(b"OSCS");
    old.push(1);
    old.extend_from_slice(&2u32.to_le_bytes());
    old.extend_from_slice(&23u32.to_le_bytes());
    let v2 = [
        (1u32, 3.0f64),
        (2, 1.0),
        (3, 0.8),
        (4, 0.8),
        (5, 0.8),
        (6, 6.0),
        (7, 1.5),
        (8, 1.0),
        (9, 0.4),
        (10, 0.9),
        (11, 2.0),
        (12, 1.5),
        (13, 800.0),
        (14, 0.7),
        (15, 0.7),
        (16, 1.0),
        (17, 90.0),
        (18, 0.5),
        (19, 1.0),
        (20, 0.0),
        (21, 0.0),
        (22, 1.0),
        (23, 1.0),
    ];
    for (id, value) in v2 {
        old.extend_from_slice(&id.to_le_bytes());
        old.extend_from_slice(&value.to_le_bytes());
    }
    old.extend_from_slice(&0u32.to_le_bytes());
    let mut h = Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 512).unwrap();
    assert!(h.load(&old), "the state with model 3 loads");
    // The Model parameter is now 0..1 with two labels, so 3 is past the end and maps to model 0.
    let model = <oscairn_effects::OscairnRotary as oscairn_plugin::Plugin>::PARAMS.iter().find(|p| p.id == 1).unwrap();
    assert_eq!(model.max, 1.0, "the model list is two");
    assert_eq!(model.labels.len(), 2, "the model list has two labels");
    // And it renders.
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(&mut input, &mut output, &[]);
}
