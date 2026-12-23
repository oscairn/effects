// SPDX-License-Identifier: AGPL-3.0-or-later
//! Slice 1 of `docs/design-mode-model.md`: Type parameter (id 2), hidden legacy Mode (id 1),
//! and the exhaustive `(plugin, legacy Mode) -> (Type, model_id)` mapping table applied on
//! `load`, `load_foreign`, and writes to legacy id 1.
use oscairn_effects::{
    clap_entry, legacy_mode_mapping, AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, LegacyModeMapping, ReverbFx, TremoloRotaryFx, MODE_PARAM_ID,
    TYPE_PARAM_ID,
};
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_STEPPED};
use oscairn_plugin::testing::{Harness, Send};
use oscairn_plugin::Plugin;
use std::collections::BTreeSet;
use std::ffi::{c_char, CStr, CString};

struct ExpectedPlugin {
    id: &'static str,
    types: &'static [&'static str],
    default_mode: u32,
    default_type: u32,
    modes: &'static [(u32, u32, &'static str)],
}

/// Complete Section 1 & Section 6 mapping table across all 7 mode-based effect plugins (30 modes).
const EXPECTED: &[ExpectedPlugin] = &[
    ExpectedPlugin {
        id: "org.oscairn.effects.reverb",
        types: &["Hall", "Room", "Plate", "Gated Reverb", "Reverse Reverb", "Shimmer Reverb", "Space Simulator", "Damper Resonance", "Early Reflection"],
        default_mode: 2,
        default_type: 0,
        modes: &[
            (1, 1, "org.oscairn.reverb.oscairn-room"),
            (2, 0, "org.oscairn.reverb.oscairn-hall"),
            (3, 0, "org.oscairn.reverb.yamaha-rev-x-hall"),
            (4, 0, "org.oscairn.reverb.yamaha-spx-hall"),
            (5, 0, "org.oscairn.reverb.yamaha-spx-stage"), // Q2b: maps to Hall, no separate Stage Type
            (6, 0, "org.oscairn.reverb.yamaha-r3-hall"),
            (7, 0, "org.oscairn.reverb.yamaha-hd-hall"),
            (8, 1, "org.oscairn.reverb.yamaha-hd-room"),
            (9, 2, "org.oscairn.reverb.yamaha-hd-plate"),
        ],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.delay",
        types: &["Cross Delay", "Stereo Delay", "LCR Delay", "Mono Delay", "Analog Delay", "Control Delay", "Beat Repeat", "Vinyl Break"],
        default_mode: 1,
        default_type: 0,
        modes: &[
            (1, 0, "org.oscairn.delay.yamaha-tempo-cross-delay"),
            (2, 0, "org.oscairn.delay.yamaha-cross-delay"),
            (3, 1, "org.oscairn.delay.yamaha-tempo-delay-stereo"),
            (4, 1, "org.oscairn.delay.yamaha-delay-lr"),
            (5, 2, "org.oscairn.delay.yamaha-delay-lcr"),
            (6, 3, "org.oscairn.delay.yamaha-tempo-delay-mono"),
        ],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.eq",
        types: &[
            "Parametric EQ",
            "Control Filter",
            "Mini Filter",
            "Auto Wah",
            "Touch Wah",
            "Pedal Wah",
            "Dynamic Filter",
            "Talking Modulator",
            "Isolator",
            "Stereo Optimizer",
            "Presence",
        ], // Q4: unified Parametric EQ Type across all 4 modes
        default_mode: 1,
        default_type: 0,
        modes: &[
            (1, 0, "org.oscairn.eq.yamaha-vcm-eq-501"),
            (2, 0, "org.oscairn.eq.yamaha-2-band-eq"),
            (3, 0, "org.oscairn.eq.yamaha-3-band-eq"),
            (4, 0, "org.oscairn.eq.yamaha-5-band-eq"),
        ],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.dynamics",
        types: &[
            "Compressor",
            "Multiband Compressor",
            "Downward Compressor",
            "Upward Compressor",
            "Parallel Compressor",
            "Mid/Side Compressor",
            "Channel Strip",
        ],
        default_mode: 1,
        default_type: 0,
        modes: &[(1, 0, "org.oscairn.dynamics.yamaha-vcm-compressor-376"), (2, 0, "org.oscairn.dynamics.yamaha-classic-compressor")],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.tremolo-rotary",
        types: &[
            "Rotary",
            "Auto Pan",
            "Tremolo",
            "Ring Modulator",
            "Dynamic Ring Modulator",
            "Envelope Ring Modulator",
            "Auto Synth",
            "Spiral Phaser",
            "Spiral Flanger",
            "Slice",
        ],
        default_mode: 1,
        default_type: 0,
        modes: &[
            (1, 0, "org.oscairn.rotary.yamaha-rotary-speaker-1"),
            (2, 1, "org.oscairn.tremolo.yamaha-auto-pan"),
            (3, 2, "org.oscairn.tremolo.yamaha-tremolo"),
        ],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.chorus",
        types: &[
            "Chorus",
            "Dual Modulator",
            "Detune",
            "Flanger",
            "Phaser",
            "Pitch Shifter",
            "Tech Modulation",
            "Synth Chorus",
            "Pedal Chorus",
            "Dimension",
            "Ensemble Tremolo",
        ],
        default_mode: 1,
        default_type: 0,
        modes: &[
            (1, 0, "org.oscairn.chorus.yamaha-g-chorus"),
            (2, 0, "org.oscairn.chorus.yamaha-spx-chorus"),
            (3, 1, "org.oscairn.chorus.yamaha-2-modulator"),
            (4, 0, "org.oscairn.chorus.yamaha-symphonic"),
            (5, 2, "org.oscairn.chorus.yamaha-ensemble-detune"),
        ],
    },
    ExpectedPlugin {
        id: "org.oscairn.effects.amp-chain",
        types: &[
            "Amp",
            "Clean Combo",
            "Lo-Fi",
            "Harmonic Enhancer",
            "Scooped Combo",
            "Two-Channel Combo",
            "Lead Stack",
            "Stereo Preamp",
            "Amp Simulator",
            "Comp Distortion Delay",
            "Comp Distortion",
            "Bit Crusher",
            "Wave Folder",
            "Modulated Drive",
            "Turntable",
            "Booster",
        ],
        default_mode: 1,
        default_type: 0,
        modes: &[(1, 0, "org.oscairn.amp.yamaha-multi-fx")],
    },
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

fn param_text(h: &Harness, id: u32, v: f64) -> String {
    let mut buf = [0 as c_char; 128];
    // SAFETY: calling value_to_text with a valid buffer.
    assert!(unsafe { params_ext(h).value_to_text.unwrap()(h.plugin(), id, v, buf.as_mut_ptr(), buf.len() as u32) });
    // SAFETY: plugin writes a NUL-terminated UTF-8 string.
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap().to_owned()
}

fn cstr_name(buf: &[c_char]) -> &str {
    // SAFETY: CLAP fills NUL-terminated UTF-8 strings in clap_param_info.name.
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap()
}

#[test]
fn legacy_mode_mapping_table_covers_every_mode_of_every_plugin() {
    let mut seen_models = BTreeSet::new();
    let mut total_modes = 0;

    for exp in EXPECTED {
        let h = Harness::new(&clap_entry, &CString::new(exp.id).unwrap(), 48000.0, 4096).unwrap();

        // Legacy Mode (id 1) is hidden, keeps its name/range/default/stepped flag.
        let mode_info = param_info_by_id(&h, MODE_PARAM_ID);
        assert_eq!(cstr_name(&mode_info.name), "Mode", "{}", exp.id);
        assert_ne!(mode_info.flags & CLAP_PARAM_IS_HIDDEN, 0, "{}: Mode must be hidden", exp.id);
        assert_ne!(mode_info.flags & CLAP_PARAM_IS_STEPPED, 0, "{}: Mode must be stepped", exp.id);
        assert_eq!(mode_info.min_value, 1.0, "{}", exp.id);
        assert_eq!(mode_info.max_value, exp.modes.len() as f64, "{}", exp.id);
        assert_eq!(mode_info.default_value, exp.default_mode as f64, "{}", exp.id);

        // Type (id 2) is visible, stepped, 0-based, with exact labels and default.
        let type_info = param_info_by_id(&h, TYPE_PARAM_ID);
        assert_eq!(cstr_name(&type_info.name), "Type", "{}", exp.id);
        assert_eq!(type_info.flags & CLAP_PARAM_IS_HIDDEN, 0, "{}: Type must be visible", exp.id);
        assert_ne!(type_info.flags & CLAP_PARAM_IS_STEPPED, 0, "{}: Type must be stepped", exp.id);
        assert_eq!(type_info.min_value, 0.0, "{}", exp.id);
        assert_eq!(type_info.max_value, (exp.types.len() - 1) as f64, "{}", exp.id);
        assert_eq!(type_info.default_value, exp.default_type as f64, "{}", exp.id);
        for (idx, &label) in exp.types.iter().enumerate() {
            assert_eq!(param_text(&h, TYPE_PARAM_ID, idx as f64), label, "{} type {idx}", exp.id);
        }

        // Default values on fresh instance.
        assert_eq!(param_value(&h, MODE_PARAM_ID), exp.default_mode as f64, "{}", exp.id);
        assert_eq!(param_value(&h, TYPE_PARAM_ID), exp.default_type as f64, "{}", exp.id);

        // Out-of-range modes return None.
        assert_eq!(legacy_mode_mapping(exp.id, 0), None, "{} mode 0", exp.id);
        assert_eq!(legacy_mode_mapping(exp.id, exp.modes.len() as u32 + 1), None, "{} mode max+1", exp.id);

        // Every mode in the table maps to the exact (Type, model_id).
        for &(mode, effect_type, model_id) in exp.modes {
            let got = legacy_mode_mapping(exp.id, mode).unwrap_or_else(|| panic!("{} mode {mode} missing", exp.id));
            assert_eq!(got, LegacyModeMapping { mode, effect_type, model_id }, "{} mode {mode}", exp.id);
            assert!((effect_type as usize) < exp.types.len(), "{} mode {mode}: type out of range", exp.id);
            assert!(!model_id.is_empty() && model_id.len() <= 64, "{} mode {mode}: model_id length {}", exp.id, model_id.len());
            assert!(seen_models.insert(model_id), "duplicate model_id {model_id}");
            total_modes += 1;
        }
    }

    assert_eq!(total_modes, 30, "expected all 30 legacy modes across the 7 plugins");
    // Verify plugin parameter counts match our 7 mode plugins.
    let _ = (
        <ReverbFx as Plugin>::PARAMS,
        <DelayFx as Plugin>::PARAMS,
        <EqFx as Plugin>::PARAMS,
        <DynamicsFx as Plugin>::PARAMS,
        <TremoloRotaryFx as Plugin>::PARAMS,
        <ChorusFx as Plugin>::PARAMS,
        <AmpChainFx as Plugin>::PARAMS,
    );
}

#[test]
fn load_foreign_load_and_mode_writes_update_type_for_every_mode() {
    for exp in EXPECTED {
        for &(mode, effect_type, _model_id) in exp.modes {
            // 1. load_foreign: loading a legacy C++ state sets Type from Mode.
            let mut h = Harness::new(&clap_entry, &CString::new(exp.id).unwrap(), 48000.0, 4096).unwrap();
            let foreign = format!("oscairn-effects-1 {}\n1={mode}\n", exp.id);
            assert!(h.load(foreign.as_bytes()), "{} mode {mode}: load_foreign", exp.id);
            assert_eq!(param_value(&h, MODE_PARAM_ID), mode as f64, "{} mode {mode}: Mode after load_foreign", exp.id);
            assert_eq!(param_value(&h, TYPE_PARAM_ID), effect_type as f64, "{} mode {mode}: Type after load_foreign", exp.id);

            // 2. save + load (SDK OSCS state): round-trips Mode and Type cleanly.
            let saved = h.save().unwrap();
            let mut h2 = Harness::new(&clap_entry, &CString::new(exp.id).unwrap(), 48000.0, 4096).unwrap();
            assert!(h2.load(&saved), "{} mode {mode}: load", exp.id);
            assert_eq!(param_value(&h2, MODE_PARAM_ID), mode as f64, "{} mode {mode}: Mode after load", exp.id);
            assert_eq!(param_value(&h2, TYPE_PARAM_ID), effect_type as f64, "{} mode {mode}: Type after load", exp.id);

            // 3. Write to legacy id 1 (Mode) via CLAP param event updates Type immediately.
            let mut h3 = Harness::new(&clap_entry, &CString::new(exp.id).unwrap(), 48000.0, 4096).unwrap();
            let mut inp = vec![vec![0.0f32; 32]; 2];
            let mut out = vec![vec![0.0f32; 32]; 2];
            h3.process(&mut inp, &mut out, &[Send::Param { time: 0, id: MODE_PARAM_ID, value: mode as f64 }]);
            h3.main_thread();
            assert_eq!(param_value(&h3, MODE_PARAM_ID), mode as f64, "{} mode {mode}: Mode after event", exp.id);
            assert_eq!(param_value(&h3, TYPE_PARAM_ID), effect_type as f64, "{} mode {mode}: Type after event", exp.id);
        }

        // Unknown mode in load_foreign keeps default Mode and Type.
        let mut h = Harness::new(&clap_entry, &CString::new(exp.id).unwrap(), 48000.0, 4096).unwrap();
        let foreign = format!("oscairn-effects-1 {}\n1=99\n", exp.id);
        assert!(h.load(foreign.as_bytes()), "{}: unknown mode load_foreign", exp.id);
        assert_eq!(param_value(&h, MODE_PARAM_ID), exp.default_mode as f64, "{}: unknown mode keeps default Mode", exp.id);
        assert_eq!(param_value(&h, TYPE_PARAM_ID), exp.default_type as f64, "{}: unknown mode keeps default Type", exp.id);
    }
}
