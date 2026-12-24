// SPDX-License-Identifier: AGPL-3.0-or-later
//! Slice 2 of `docs/design-mode-model.md`: unified model registry (`Category::MODELS`),
//! `(type, model_id)` state body (`MDL2`) round-trip, identical rendering between pre-v2 and
//! migrated v2 states, and switching via the Type parameter (id 2).
use oscairn_effects::{
    clap_entry, decode_state_model_body, default_model_for_type, legacy_mode_mapping, model_by_id, models, StateModelChoice, MODE_PARAM_ID, STATE_MODEL_MAGIC,
    TYPE_PARAM_ID,
};
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::testing::{Harness, Send};
use std::collections::BTreeSet;
use std::ffi::CString;

const PLUGINS: &[&str] = &[
    "org.oscairn.effects.reverb",
    "org.oscairn.effects.delay",
    "org.oscairn.effects.eq",
    "org.oscairn.effects.dynamics",
    "org.oscairn.effects.tremolo-rotary",
    "org.oscairn.effects.chorus",
    "org.oscairn.effects.amp-chain",
    "org.oscairn.effects.vocoder",
];

fn params_ext(h: &Harness) -> &clap_plugin_params {
    // SAFETY: CLAP_EXT_PARAMS is a standard clap_plugin_params table.
    unsafe { h.extension::<clap_plugin_params>(CLAP_EXT_PARAMS.to_bytes_with_nul()) }.expect("clap.params")
}

fn param_value(h: &Harness, id: u32) -> f64 {
    let mut v = f64::NAN;
    // SAFETY: calling get_value on the plugin's params extension with a valid out pointer.
    assert!(unsafe { params_ext(h).get_value.unwrap()(h.plugin(), id, &mut v) }, "get_value({id})");
    v
}

fn param_info_by_id(h: &Harness, id: u32) -> clap_param_info {
    let p = params_ext(h);
    // SAFETY: calling count/get_info on the main thread.
    let n = unsafe { p.count.unwrap()(h.plugin()) };
    for i in 0..n {
        let mut info: clap_param_info = unsafe { std::mem::zeroed() };
        assert!(unsafe { p.get_info.unwrap()(h.plugin(), i, &mut info) });
        if info.id == id {
            return info;
        }
    }
    panic!("parameter id {id} not found");
}

fn extract_mdl2_choice(saved: &[u8]) -> StateModelChoice<'_> {
    assert!(saved.starts_with(b"OSCS"), "expected OSCS state header");
    let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).expect("saved state must contain MDL2 model body");
    decode_state_model_body(&saved[pos..]).expect("MDL2 body must decode cleanly").expect("MDL2 body must be non-empty")
}

fn test_signal(n: usize) -> Vec<Vec<f32>> {
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut x: u32 = 12345;
    for i in 0..n.min(2400) {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        l[i] = 0.5 * (((x >> 8) as f32 / 16777216.0) * 2.0 - 1.0);
        r[i] = 0.4 * ((i as f64 * 0.031).sin() as f32) * (-(i as f32) / 1200.0).exp();
    }
    vec![l, r]
}

fn render(h: &mut Harness, frames: usize) -> Vec<Vec<f32>> {
    let input = test_signal(frames);
    let mut out = vec![Vec::new(), Vec::new()];
    for at in (0..frames).step_by(64) {
        let k = 64.min(frames - at);
        let mut i: Vec<Vec<f32>> = input.iter().map(|c| c[at..at + k].to_vec()).collect();
        let mut o = vec![vec![0.0; k]; 2];
        h.process(&mut i, &mut o, &[]);
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
    }
    out
}

#[test]
fn registry_is_single_source_of_truth_for_all_plugins() {
    let mut seen_ids = BTreeSet::new();
    let mut total = 0;

    for &plugin_id in PLUGINS {
        let reg = models(plugin_id).unwrap_or_else(|| panic!("{plugin_id} missing from registry"));
        assert!(!reg.is_empty(), "{plugin_id} registry is empty");

        let h = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
        // The vocoder is one Type and has no parameter for it.
        let max_type = if plugin_id == "org.oscairn.effects.vocoder" { 0 } else { param_info_by_id(&h, TYPE_PARAM_ID).max_value as u32 };

        // Every Type value 0..=max_type has a default model in the registry.
        for t in 0..=max_type {
            let def = default_model_for_type(plugin_id, t).unwrap_or_else(|| panic!("{plugin_id} type {t} has no default model"));
            assert_eq!(def.effect_type, t);
        }
        assert!(default_model_for_type(plugin_id, max_type + 1).is_none());

        for entry in reg {
            assert!(!entry.display_name.is_empty(), "{plugin_id} {}: empty display_name", entry.model_id);
            assert!(!entry.model_id.is_empty() && entry.model_id.len() <= 64, "{plugin_id} {}: bad id len", entry.model_id);
            assert!(seen_ids.insert(entry.model_id), "duplicate model_id {}", entry.model_id);
            assert!(entry.effect_type <= max_type, "{plugin_id} {}: effect_type out of range", entry.model_id);
            assert!(entry.has_kernel(), "{plugin_id} {}: missing compiled kernel", entry.model_id);

            let by_id = model_by_id(plugin_id, entry.model_id).unwrap();
            assert_eq!(by_id.effect_type, entry.effect_type);
            assert_eq!(by_id.parameter_set, entry.parameter_set);
            assert_eq!(by_id.legacy_mode, entry.legacy_mode);

            if let Some(m) = entry.legacy_mode {
                assert_eq!(entry.parameter_set, m);
                let legacy = legacy_mode_mapping(plugin_id, m).unwrap();
                assert_eq!(legacy.effect_type, entry.effect_type);
                assert_eq!(legacy.model_id, entry.model_id);
            }
            total += 1;
        }
    }
    assert_eq!(total, 178, "34 models that were Modes, 9 neutral ones for their Types, and 135 that never were Modes");
    assert!(models("org.oscairn.unknown").is_none());
}

#[test]
fn state_body_round_trips_and_renders_identically_to_legacy_state() {
    for &plugin_id in PLUGINS {
        let reg = models(plugin_id).unwrap();
        for entry in reg {
            let Some(mode) = entry.legacy_mode else {
                continue;
            };
            let legacy_text = format!("oscairn-effects-1 {plugin_id}\n1={mode}\n");

            // 1. Load legacy text state (no model body) and save migrated v2 state (with MDL2 body).
            let mut h_legacy = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
            assert!(h_legacy.load(legacy_text.as_bytes()), "{plugin_id} mode {mode}: load legacy");
            let saved_v2 = h_legacy.save().unwrap();
            let choice = extract_mdl2_choice(&saved_v2);
            assert_eq!(
                choice,
                StateModelChoice { effect_type: entry.effect_type, model_id: entry.model_id, sha256: "" },
                "{plugin_id} {}: MDL2 body mismatch after save",
                entry.model_id
            );

            // 2. Load migrated v2 state into a fresh instance and verify round-trip of Type, Mode, and MDL2 body.
            let mut h_migrated = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
            assert!(h_migrated.load(&saved_v2), "{plugin_id} {}: load v2", entry.model_id);
            assert_eq!(param_value(&h_migrated, TYPE_PARAM_ID), entry.effect_type as f64);
            assert_eq!(param_value(&h_migrated, MODE_PARAM_ID), mode as f64);
            let resaved = h_migrated.save().unwrap();
            assert_eq!(extract_mdl2_choice(&resaved), choice, "{plugin_id} {}: re-saved MDL2 body mismatch", entry.model_id);

            // 3. Old state (without model body) and migrated state (with MDL2 body) render identically bit-for-bit.
            let mut h_old_render = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
            assert!(h_old_render.load(legacy_text.as_bytes()));
            let out_old = render(&mut h_old_render, 4096);
            let out_new = render(&mut h_migrated, 4096);
            assert_eq!(out_old, out_new, "{plugin_id} {}: old vs migrated v2 state render mismatch", entry.model_id);
        }
    }
}

#[test]
fn writing_type_param_switches_cleanly_and_preserves_model_within_same_type() {
    // 1. Across every plugin and every Type value, writing id 2 selects the default model for that Type,
    //    updates Mode (id 1) and the saved MDL2 body, and renders identically to a fresh instance on that model.
    for &plugin_id in PLUGINS.iter().filter(|p| **p != "org.oscairn.effects.vocoder") {
        let h_info = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
        let max_type = param_info_by_id(&h_info, TYPE_PARAM_ID).max_value as u32;
        if max_type == 0 {
            continue;
        }

        let mut h = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
        // Walk through every type (starting from max_type down to 0 so every step changes Type).
        for t in (0..=max_type).rev() {
            let expected = default_model_for_type(plugin_id, t).unwrap();
            let previous_mode = param_value(&h, MODE_PARAM_ID);
            let mut inp = vec![vec![0.0f32; 32]; 2];
            let mut out = vec![vec![0.0f32; 32]; 2];
            h.process(&mut inp, &mut out, &[Send::Param { time: 0, id: TYPE_PARAM_ID, value: t as f64 }]);
            h.main_thread();

            assert_eq!(param_value(&h, TYPE_PARAM_ID), t as f64, "{plugin_id} type {t}");
            if let Some(mode) = expected.legacy_mode {
                assert_eq!(param_value(&h, MODE_PARAM_ID), mode as f64, "{plugin_id} type {t}");
            } else {
                assert_eq!(param_value(&h, MODE_PARAM_ID), previous_mode, "{plugin_id} built-in type {t} must not invent a legacy Mode");
            }
            let saved = h.save().unwrap();
            let choice = extract_mdl2_choice(&saved);
            assert_eq!(choice.effect_type, t, "{plugin_id} type {t}");
            assert_eq!(choice.model_id, expected.model_id, "{plugin_id} type {t}");

            // A fresh instance loaded with that saved state renders identically to the same default model.
            let mut h_from_saved = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
            assert!(h_from_saved.load(&saved));
            let mut h_ref = Harness::new(&clap_entry, &CString::new(plugin_id).unwrap(), 48000.0, 4096).unwrap();
            if let Some(mode) = expected.legacy_mode {
                let ref_state = format!("oscairn-effects-1 {plugin_id}\n1={mode}\n");
                assert!(h_ref.load(ref_state.as_bytes()));
            } else {
                let mut ref_in = vec![vec![0.0f32; 32]; 2];
                let mut ref_out = vec![vec![0.0f32; 32]; 2];
                h_ref.process(&mut ref_in, &mut ref_out, &[Send::Param { time: 0, id: TYPE_PARAM_ID, value: t as f64 }]);
                h_ref.main_thread();
            }
            assert_eq!(render(&mut h_from_saved, 2048), render(&mut h_ref, 2048), "{plugin_id} type {t}: render mismatch");
        }
    }

    // 2. Writing the SAME Type keeps the currently active model (does NOT reset to the Type's default).
    let mut reverb = Harness::new(&clap_entry, c"org.oscairn.effects.reverb", 48000.0, 4096).unwrap();
    // Select Yamaha REV-X Hall (legacy mode 3, Type 0 = Hall).
    assert!(reverb.load(b"oscairn-effects-1 org.oscairn.effects.reverb\n1=3\n"));
    let mut inp = vec![vec![0.0f32; 32]; 2];
    let mut out = vec![vec![0.0f32; 32]; 2];
    reverb.process(&mut inp, &mut out, &[Send::Param { time: 0, id: TYPE_PARAM_ID, value: 0.0 }]);
    reverb.main_thread();
    let saved = reverb.save().unwrap();
    let choice = extract_mdl2_choice(&saved);
    assert_eq!(choice.effect_type, 0);
    assert_eq!(choice.model_id, "org.oscairn.reverb.yamaha-rev-x-hall");
    assert_eq!(param_value(&reverb, MODE_PARAM_ID), 3.0);

    // Switching to Type 1 (Room) then back to Type 0 (Hall) selects Hall's default (Oscairn Hall, mode 2).
    reverb.process(&mut inp, &mut out, &[Send::Param { time: 0, id: TYPE_PARAM_ID, value: 1.0 }]);
    reverb.main_thread();
    assert_eq!(extract_mdl2_choice(&reverb.save().unwrap()).model_id, "org.oscairn.reverb.oscairn-room");
    reverb.process(&mut inp, &mut out, &[Send::Param { time: 0, id: TYPE_PARAM_ID, value: 0.0 }]);
    reverb.main_thread();
    assert_eq!(extract_mdl2_choice(&reverb.save().unwrap()).model_id, "org.oscairn.reverb.oscairn-hall");
}

#[test]
fn decode_state_model_body_handles_empty_valid_and_malformed_inputs() {
    assert_eq!(decode_state_model_body(&[]), Ok(None));
    assert!(decode_state_model_body(b"BAD!12345678").is_err());
    assert!(decode_state_model_body(b"MDL2").is_err());

    // Valid body with sha256.
    let mut buf = Vec::new();
    buf.extend_from_slice(STATE_MODEL_MAGIC);
    buf.extend_from_slice(&2u32.to_le_bytes());
    let id = b"org.oscairn.reverb.yamaha-hd-plate";
    let sha = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    buf.extend_from_slice(&(id.len() as u16).to_le_bytes());
    buf.extend_from_slice(id);
    buf.extend_from_slice(&(sha.len() as u16).to_le_bytes());
    buf.extend_from_slice(sha);
    assert_eq!(
        decode_state_model_body(&buf),
        Ok(Some(StateModelChoice {
            effect_type: 2,
            model_id: "org.oscairn.reverb.yamaha-hd-plate",
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        }))
    );

    // Trailing garbage is rejected.
    buf.push(0);
    assert!(decode_state_model_body(&buf).is_err());
}
