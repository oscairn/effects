// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary's state: the values the host gave it load into a fresh instance and read back the same, a state
//! saved before the drive parameters existed (version 1) loads with the drive at 0, and one saved before Speed and
//! Stop were split (version 2) sets them from its speed control. A model load sets the rotor values and defaults.
use oscairn_effects::clap_entry;
use oscairn_plugin::testing::{Harness, Send};
use std::ffi::CString;
use std::path::Path;
use std::sync::OnceLock;

/// Stages the shipped `Models/` and `Models-Yamaha/` into `Oscairn Rotary/Models` beside a dummy plugin path once so
/// `Harness::new` (which has no `oscairn.assets` extension) discovers the five shipped models.
fn harness() -> Harness {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("oscairn-rotary-test-{}", std::process::id()));
        let models = dir.join("Oscairn Rotary").join("Models");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&models).unwrap();
        for folder in ["Models", "Models-Yamaha"] {
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(folder);
            for entry in std::fs::read_dir(&src).unwrap() {
                let entry = entry.unwrap();
                let dst = models.join(entry.file_name());
                if entry.path().is_dir() {
                    std::fs::create_dir_all(&dst).unwrap();
                    for sub in std::fs::read_dir(entry.path()).unwrap() {
                        let sub = sub.unwrap();
                        std::fs::copy(sub.path(), dst.join(sub.file_name())).unwrap();
                    }
                } else {
                    std::fs::copy(entry.path(), dst).unwrap();
                }
            }
        }
        let fake_plugin = dir.join("oscairn-effects.clap");
        let cpath = CString::new(fake_plugin.to_str().unwrap()).unwrap();
        assert!(unsafe { clap_entry.init.unwrap()(cpath.as_ptr()) });
    });
    Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 512).unwrap()
}

#[test]
fn the_state_round_trips() {
    let mut h = harness();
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
    assert_eq!(values.len(), 26, "every parameter is in the state");
    for (id, value) in [(1, 1.0), (2, 2.0), (13, 1200.0), (19, 0.5), (21, 1.0), (22, 0.5), (23, 1.5)] {
        assert_eq!(values.iter().find(|(i, _)| *i == id), Some(&(id, value)));
    }
    let mut fresh = harness();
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
    let mut h = harness();
    assert!(h.load(&old), "the version 1 state loads");
    // The drive parameters are at their defaults (0, 1, 1), and the state saves as version 4 with them.
    let saved = h.save().unwrap();
    let state = oscairn_plugin::read_state(&saved).unwrap().unwrap();
    assert_eq!(state.version, 4);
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
    // A state saved with a model past the list's end (7; the list is five) loads with the parameter clamp bringing it
    // to 4, the last (Yamaha VCM Overdrive). The rotary was never published, so no such state is out.
    let mut old = Vec::new();
    old.extend_from_slice(b"OSCS");
    old.push(1);
    old.extend_from_slice(&2u32.to_le_bytes());
    old.extend_from_slice(&23u32.to_le_bytes());
    let v2 = [
        (1u32, 7.0f64),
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
    let mut h = harness();
    assert!(h.load(&old), "the state with model 7 loads");
    let values = oscairn_plugin::read_state(&h.save().unwrap()).unwrap().unwrap().values;
    let last = (oscairn_effects::rotary_model::SHIPPED_IDS.len() - 1) as f64;
    assert_eq!(values.iter().find(|(i, _)| *i == 1), Some(&(1, last)), "model 7 loads as {last}, the last");
    // And it renders.
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(&mut input, &mut output, &[]);
}

/// A state of `version` with the given parameter values and no body.
fn state(version: u32, values: &[(u32, f64)]) -> Vec<u8> {
    let mut s = Vec::new();
    s.extend_from_slice(b"OSCS");
    s.push(1);
    s.extend_from_slice(&version.to_le_bytes());
    s.extend_from_slice(&(values.len() as u32).to_le_bytes());
    for (id, value) in values {
        s.extend_from_slice(&id.to_le_bytes());
        s.extend_from_slice(&value.to_le_bytes());
    }
    s.extend_from_slice(&0u32.to_le_bytes());
    s
}

/// A version 4 state with Model `index` and a body naming `id`.
fn state_naming(index: f64, id: &str) -> Vec<u8> {
    let mut body = b"MDL1".to_vec();
    body.extend_from_slice(&(id.len() as u16).to_le_bytes());
    body.extend_from_slice(id.as_bytes());
    oscairn_plugin::write_state(4, [(1, index)], &body)
}

#[test]
fn a_state_naming_a_model_that_is_not_installed_loads_with_neutral() {
    let mut h = harness();
    assert!(h.load(&state_naming(3.0, "org.example.not-installed")));
    assert_eq!(value(&h, 1), 0.0, "Neutral, the first model");
    // An installed one is kept, and the id of the setBfree file Neutral replaced is Neutral's.
    assert!(h.load(&state_naming(0.0, "org.oscairn.rotary.yamaha-vcm-classic")));
    assert_eq!(value(&h, 1), 3.0);
    assert!(h.load(&state_naming(3.0, "org.oscairn.rotary.setbfree")));
    assert_eq!(value(&h, 1), 0.0);
}

fn value(h: &Harness, id: u32) -> f64 {
    let saved = h.save().unwrap();
    let state = oscairn_plugin::read_state(&saved).unwrap().unwrap();
    state.values.iter().find(|(i, _)| *i == id).unwrap().1
}

/// One second of a 440 Hz tone through the rotary, after `events`.
fn render(h: &mut Harness, events: &[Send]) -> Vec<f32> {
    let mut all = Vec::new();
    let mut output = vec![vec![0.0f32; 512]; 2];
    for b in 0..94 {
        let mut input: Vec<Vec<f32>> = (0..2).map(|_| (0..512).map(|i| ((b * 512 + i) as f32 * 0.0576).sin() * 0.5).collect()).collect();
        h.process(&mut input, &mut output, if b == 0 { events } else { &[] });
        all.extend_from_slice(&output[0]);
    }
    all
}

#[test]
fn speed_is_slow_or_fast_and_stop_is_its_own_switch() {
    // Speed (id 24) is two states for a pedal or the mod wheel; the old three-state control (id 2) still plays,
    // through the same two: Fast on either sounds the same, as does Stop.
    let new = |events: &[Send]| render(&mut harness(), events);
    let fast = new(&[Send::Param { time: 0, id: 24, value: 1.0 }]);
    assert_eq!(fast, new(&[Send::Param { time: 0, id: 2, value: 2.0 }]));
    assert_ne!(fast, new(&[]), "Fast sounds like Slow");
    let stop = new(&[Send::Param { time: 0, id: 25, value: 1.0 }]);
    assert_eq!(stop, new(&[Send::Param { time: 0, id: 2, value: 0.0 }]));
    assert_ne!(stop, new(&[]), "Stop sounds like Slow");
    // Stop holds the rotors whatever Speed says.
    assert_eq!(stop, new(&[Send::Param { time: 0, id: 25, value: 1.0 }, Send::Param { time: 0, id: 24, value: 1.0 }]));
}

#[test]
fn a_version_2_state_sets_speed_and_stop_from_its_speed_control() {
    for (old, speed, stop) in [(0.0, 0.0, 1.0), (1.0, 0.0, 0.0), (2.0, 1.0, 0.0)] {
        let mut h = harness();
        assert!(h.load(&state(2, &[(1, 0.0), (2, old), (5, 1.5)])));
        assert_eq!((value(&h, 24), value(&h, 25)), (speed, stop), "old speed {old}");
        assert_eq!(value(&h, 5), 1.5, "the state's Horn Slow is kept");
    }
    // A version 3 state's Speed and Stop are its own, whatever its old control says.
    let mut h = harness();
    assert!(h.load(&state(3, &[(2, 0.0), (24, 1.0), (25, 0.0)])));
    assert_eq!((value(&h, 24), value(&h, 25)), (1.0, 0.0));
}

#[test]
fn a_model_sets_the_rotor_values_and_their_defaults() {
    // Every model's rotor values are setBfree's today.
    let setbfree = [0.672, 7.056, 0.161, 0.321, 0.6, 5.955, 4.127, 1.371];
    let mut h = harness();
    for (i, &v) in setbfree.iter().enumerate() {
        assert_eq!(h.param_default(5 + i as u32), Some(v));
    }
    assert_eq!(h.main_thread(), 0);
    // An edited Horn Slow, then a model load: the model's value comes back and the host is asked to read the
    // values and the defaults again.
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(&mut input, &mut output, &[Send::Param { time: 0, id: 5, value: 2.0 }]);
    assert_eq!(value(&h, 5), 2.0);
    assert_eq!(h.main_thread(), 0, "an edit is not a model load");
    h.process(&mut input, &mut output, &[Send::Param { time: 0, id: 1, value: 1.0 }]);
    assert_eq!(value(&h, 5), setbfree[0]);
    let rescan = h.main_thread();
    assert_eq!(rescan, (1 << 2) | 1, "CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES");
    // A saved state keeps its edited values with its model.
    let mut fresh = harness();
    assert!(fresh.load(&state(3, &[(1, 1.0), (5, 1.5), (10, 3.0)])));
    assert_eq!((value(&fresh, 5), value(&fresh, 10)), (1.5, 3.0));
    assert_eq!(fresh.param_default(5), Some(setbfree[0]));
}

#[test]
fn the_yamaha_vcm_model_sets_the_reference_s_speeds_and_times() {
    // Model 2's rotor speeds against the reference's renders at its type Studio defaults (def_slow, def_fast: horn
    // 0.7562 and 6.8960 Hz, drum 0.7463 and 6.2241 Hz), within 0.5%; its drum and horn braking and the drum's
    // acceleration against the time constants fitted to its renders (acc_64 at x1.00: drum 8.365 s up and 4.411 s
    // down, horn 1.088 s down; the horn's at the default x1.30), within 5%; the Crossover its band filters are
    // scaled from.
    let mut h = harness();
    let mut input = vec![vec![0.0f32; 512]; 2];
    let mut output = vec![vec![0.0f32; 512]; 2];
    h.process(&mut input, &mut output, &[Send::Param { time: 0, id: 1, value: 2.0 }]);
    for (id, want, tol) in
        [(5, 0.7562, 0.005), (6, 6.8960, 0.005), (9, 0.7463, 0.005), (10, 6.2241, 0.005), (8, 1.088 / 1.3, 0.05), (11, 8.365, 0.05), (12, 4.411, 0.05)]
    {
        let got = value(&h, id);
        assert!((got / want - 1.0).abs() <= tol, "parameter {id}: {got}, the reference {want}");
        assert_eq!(h.param_default(id), Some(got), "parameter {id}'s default is the model's");
    }
    assert_eq!(value(&h, 13), 400.0);
}
