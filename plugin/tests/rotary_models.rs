// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rotary model asset files (oscairn/effects#15):
//! - bit-identical `Model`, `Cabinet`, `defaults`, and audio renders against the previous compiled-in constants;
//! - hostile file refusal (malformed JSON, NaN/Inf, out-of-range, unknown fields, control chars, oversized,
//!   path traversal, symlinks, duplicate ids);
//! - built-in fallback when no asset directory is present;
//! - `oscairn.assets` `library_root` discovery (shipped + user-models), dynamic `max_value` and `value_to_text`,
//!   and state v4 round-trip by model id across reordering.

use oscairn_effects::clap_entry;
use oscairn_effects::rotary_model::{self, BUILT_IN_ID, BUILT_IN_NAME, MAX_FILE_BYTES, SHIPPED_IDS};
use oscairn_effects_dsp::rotary::*;
use oscairn_effects_dsp::MAX_PARAMS;
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::version::clap_version;
use oscairn_plugin::testing::{Harness, Send};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::atomic::{AtomicUsize, Ordering};

const PREV_SETBFREE_DEFAULTS: [f64; 9] = [0.672, 7.056, 0.161, 0.321, 0.6, 5.955, 4.127, 1.371, 800.0];
const PREV_VCM_DEFAULTS: [f64; 9] =
    [45.4 / 60.0, 413.8 / 60.0, 1.0 / (0.56 * 1.3), 1.0 / (0.919 * 1.3), 44.8 / 60.0, 373.5 / 60.0, 1.0 / 0.12, 1.0 / 0.228, 400.0];

const PREV_DEFAULTS: [[f64; 9]; 5] = [PREV_SETBFREE_DEFAULTS, PREV_SETBFREE_DEFAULTS, PREV_VCM_DEFAULTS, PREV_VCM_DEFAULTS, PREV_VCM_DEFAULTS];

/// The laws as the code had them before they were data.
const PREV_LAWS_STUDIO: Laws = Laws {
    tone_high_hz: 2023.0,
    tone_high_db: 0.16,
    tone_low_hz: 213.0,
    tone_low_db: 0.1,
    tone_table: [[0.3, -0.1425, 26.0, -64.0], [0.24, -0.1425, 26.0, 0.0], [0.075, 0.0, 0.0, 0.0], [0.1216, 0.1216, 15.0, 15.0], [0.1216, 0.0, 63.0, 35.0]],
    tone_whole_steps: true,
    drive_in_db: [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0],
    drive_out_db: [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0],
    horn_up_rate: 0.997,
    horn_up_damping: 0.0395,
    horn_up_kick: 0.983,
};
const PREV_LAWS_CLASSIC: Laws = Laws {
    tone_table: [[0.0, 0.0, -64.0, -64.0], [0.0, 0.0, -32.25, -32.25], [0.0, 0.0, -0.5, -0.5], [0.0, 0.0, 31.25, 31.25], [0.0, 0.0, 63.0, 63.0]],
    tone_whole_steps: false,
    ..PREV_LAWS_STUDIO
};

const PREV_VCM: Cabinet = Cabinet {
    drum_lp: 0.588,
    drum_lp_q: 0.651,
    drum_lp1: 0.887,
    horn_hp: 1.42,
    horn_hp_q: 1.0,
    horn_peak_hz: 1727.0,
    horn_peak_q: 0.829,
    horn_peak_db: 12.6,
    horn_lp_hz: 3595.0,
    horn_lp_q: 1.205,
    drum_gain_db: 18.1,
    horn_gain_db: 7.5,
    horn_am: 1.25,
    drum_am: 0.366,
    horn_up_delay_ms: 70.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    drum_dips: [(0.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
    horn_dip: (0.0, 1.0, 0.0),
    horn_second_gain: 0.96,
    horn_second_delay_ms: 1.5,
    horn_second_angle: 211.6,
    drum_drive_ceiling: 0.427,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.0902,
    noise_horn_rms: 0.0356,
    laws: PREV_LAWS_STUDIO,
    pre_drive_db: 0.0,
    pre_drive_power: 0.0,
    pre_drive_out_db: 0.0,
    pre_drive_expand: 0.0,
};

const PREV_VCM_CLASSIC: Cabinet = Cabinet {
    drum_lp: 0.5022,
    drum_lp_q: 0.8389,
    drum_lp1: 1.7585,
    horn_hp: 1.75,
    horn_hp_q: 1.4,
    horn_peak_hz: 1526.0,
    horn_peak_q: 5.93,
    horn_peak_db: 13.87,
    horn_lp_hz: 3215.0,
    horn_lp_q: 1.807,
    drum_gain_db: 13.6,
    horn_gain_db: 9.5,
    horn_am: 1.1,
    drum_am: 0.047,
    horn_up_delay_ms: 70.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    drum_dips: [(605.0, 8.0, -12.0), (165.0, 4.0, -5.0)],
    horn_dip: (1000.0, 4.0, -4.0),
    horn_second_gain: 0.982,
    horn_second_delay_ms: 0.078,
    horn_second_angle: 188.9,
    drum_drive_ceiling: 0.467,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.0902,
    noise_horn_rms: 0.0356,
    laws: PREV_LAWS_CLASSIC,
    pre_drive_db: 0.0,
    pre_drive_power: 0.0,
    pre_drive_out_db: 0.0,
    pre_drive_expand: 0.0,
};

const PREV_VCM_OVERDRIVE: Cabinet = Cabinet {
    drum_lp: 0.537,
    drum_lp_q: 1.1112,
    drum_lp1: 2.4363,
    horn_hp: 1.0573,
    horn_hp_q: 0.9845,
    horn_peak_hz: 1797.5,
    horn_peak_q: 0.2795,
    horn_peak_db: 22.81,
    horn_lp_hz: 4637.6,
    horn_lp_q: 1.2,
    drum_gain_db: 9.6,
    horn_gain_db: -2.3,
    horn_am: 1.1,
    drum_am: 0.204,
    horn_up_delay_ms: 70.0,
    horn_aim_down: 0.0,
    drum_aim_up: 0.84,
    drum_aim_down: 0.45,
    drum_mono: true,
    drum_dips: [(605.0, 8.0, -12.0), (165.0, 4.0, -5.0)],
    horn_dip: (1000.0, 4.0, -8.0),
    horn_second_gain: 0.888,
    horn_second_delay_ms: 0.078,
    horn_second_angle: 186.0,
    drum_drive_ceiling: 0.467,
    horn_drive_ceiling: 0.62,
    drive_asymmetry: 0.947,
    noise_lp_hz: 700.0,
    noise_lp_q: 0.707,
    noise_drum_rms: 0.17,
    noise_horn_rms: 0.067,
    laws: PREV_LAWS_CLASSIC,
    pre_drive_db: 2.0,
    pre_drive_power: 0.5,
    pre_drive_out_db: 2.0,
    pre_drive_expand: 0.1,
};

const PREV_MODELS: [Model; 5] = [
    Model { horn_radius: 0.192, drum_radius: 0.22, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7, cabinet: None },
    Model { horn_radius: 0.20, drum_radius: 0.15, horn_squarings: 0, drum_squarings: 2, cabinet_q: 0.7, cabinet: None },
    Model { horn_radius: 0.131, drum_radius: 0.1829, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(PREV_VCM) },
    Model { horn_radius: 0.01, drum_radius: 0.0568, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(PREV_VCM_CLASSIC) },
    Model { horn_radius: 0.0095, drum_radius: 0.0193, horn_squarings: 2, drum_squarings: 0, cabinet_q: 0.7, cabinet: Some(PREV_VCM_OVERDRIVE) },
];

fn tempdir(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("oscairn-rotary-models-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn render_dsp(model: Model, defaults: [f64; 9]) -> Vec<f32> {
    let rate = 48000.0;
    let mut r = Rotary::new(rate);
    r.set_model(model);
    let mut mem = vec![0.0f32; Rotary::memory(rate)];
    r.clear(&mut mem);
    let mut p = [0.0f32; MAX_PARAMS];
    p[SPEED] = 2.0;
    p[HORN_LEVEL] = 0.8;
    p[DRUM_LEVEL] = 0.8;
    for i in 0..9 {
        p[HORN_SLOW + i] = defaults[i] as f32;
    }
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 0.42;
    p[MIC_ANGLE] = 90.0;
    p[TONE] = 0.65;
    p[MIX] = 1.0;
    p[OUTPUT] = 0.0;
    p[DRIVE] = 0.6;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    p[NOISE] = -40.0;
    let mut out = Vec::new();
    for b in 0..32 {
        let mut l: Vec<f32> = (0..128).map(|i| ((b * 128 + i) as f32 * 0.045).sin() * 0.4 + ((b * 128 + i) as f32 * 0.13).cos() * 0.2).collect();
        let mut ri = l.clone();
        r.run(&p, &mut mem, &mut l, &mut ri);
        out.extend_from_slice(&l);
        out.extend_from_slice(&ri);
    }
    out
}

#[test]
fn shipped_models_are_bit_identical_to_compiled_constants() {
    let loaded = shipped_by_id();
    assert_eq!(loaded.len(), SHIPPED_IDS.len());
    for (i, m) in loaded.iter().enumerate() {
        assert_eq!(m.id, SHIPPED_IDS[i], "index {i} id");
        let got = render_dsp(m.model, m.defaults);
        assert!(got.iter().all(|x| x.is_finite()), "model {i} ({}) non-finite output", m.id);
        if i < PREV_MODELS.len() {
            assert_eq!(m.model, PREV_MODELS[i], "index {i} ({}) Model struct mismatch", m.id);
            for (j, (&got_d, &want_d)) in m.defaults.iter().zip(&PREV_DEFAULTS[i]).enumerate() {
                assert_eq!(got_d.to_bits(), want_d.to_bits(), "index {i} ({}) default[{j}] bit mismatch: {got_d} vs {want_d}", m.id);
            }
            let want = render_dsp(PREV_MODELS[i], PREV_DEFAULTS[i]);
            assert_eq!(got.len(), want.len());
            for (s, (&a, &b)) in got.iter().zip(&want).enumerate() {
                assert_eq!(a.to_bits(), b.to_bits(), "model {i} ({}) sample {s} differs: {a} vs {b}", m.id);
            }
        }
    }
}

const MINIMAL: &str = r#"{"kind": "org.oscairn.rotary/model", "version": 1, "id": "org.example.test", "name": "Test"}"#;

fn with(extra: &str) -> String {
    format!("{}, {extra}}}", MINIMAL.trim_end_matches('}'))
}

#[test]
fn hostile_json_is_refused() {
    let studio = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Yamaha/yamaha-vcm-studio.json")).unwrap();
    let cases = [
        ("".to_string(), "not valid JSON"),
        ("{".to_string(), "not valid JSON"),
        ("[]".to_string(), "not a JSON object"),
        (with(r#""horn_radius": NaN"#), "not valid JSON"),
        (with(r#""horn_radius": Infinity"#), "not valid JSON"),
        (with(r#""horn_radius": -Infinity"#), "not valid JSON"),
        (MINIMAL.replace("org.oscairn.rotary/model", "org.oscairn.organ/voicing"), "not a rotary model"),
        (MINIMAL.replace(r#""version": 1"#, r#""version": 2"#), "reads version 1"),
        (MINIMAL.replace(r#", "id": "org.example.test""#, ""), "no `id`"),
        (MINIMAL.replace("org.example.test", "../evil"), "character"),
        (MINIMAL.replace("org.example.test", "a..b"), ".."),
        (MINIMAL.replace("org.example.test", "."), ".."),
        (MINIMAL.replace("org.example.test", "a\\b"), "character"),
        (r#"{"kind":"org.oscairn.rotary/model","version":1,"id":"org.example.test","name":"a\u0007b"}"#.to_string(), "control character"),
        (with(r#""unknown": 1"#), "unknown field `unknown`"),
        (with(r#""horn_radius": -0.1"#), "0 to 1"),
        (with(r#""horn_radius": 1.5"#), "0 to 1"),
        (with(r#""drum_radius": 2.0"#), "0 to 1"),
        (with(r#""horn_squarings": 5"#), "0 to 4"),
        (with(r#""drum_squarings": -1"#), "non-negative integer"),
        (with(r#""cabinet_q": 0.0"#), "0.1 to 20"),
        (with(r#""defaults": {"crossover": 50}"#), "200 to 2000"),
        (with(r#""defaults": {"extra": 1}"#), "unknown field `extra`"),
        (with(r#""cabinet": {}"#), "has no"),
        (studio.replace(r#""drum_drive_ceiling": 0.427"#, r#""drum_drive_ceiling": 0.0"#), "0.0001 to 100"),
        (studio.replace(r#""horn_drive_ceiling": 0.62"#, r#""horn_drive_ceiling": -1.0"#), "0.0001 to 100"),
        (studio.replace(r#""drive_asymmetry": 0.947"#, r#""drive_asymmetry": 0.0"#), "0.0001 to 100"),
        (studio.replace(r#""noise_horn_rms": 0.0356"#, r#""noise_horn_rms": 0.0"#), "noise_horn_rms"),
        (studio.replace(r#""pre_drive_expand": 0.0"#, r#""pre_drive_expand": 0.0, "tone": "bright""#), "\"studio\" or \"classic\""),
        (studio.replace(r#""horn_up_rate": 0.997"#, r#""horn_up_rate": 0.0"#), "0.01 to 10"),
        (studio.replace(r#""tone_whole_steps": true"#, r#""tone_whole_steps": 1"#), "not a boolean"),
        (studio.replace(r#""tone_high_db": 0.16"#, r#""tone_high_db": 0.16, "extra": 1"#), "unknown field `extra`"),
        (studio.replace(r#""tone_whole_steps": true,"#, r#""tone_whole_steps": true, "tone_table": [[0.0]],"#), "tone_table"),
        (studio.replace(r#""drive_in_db": [-9.0,"#, r#""drive_in_db": [-9.0, -9.0,"#), "array of 11"),
        (studio.replace(r#""horn_dip": [0.0, 1.0, 0.0]"#, r#""horn_dip": [0.0, 1.0]"#), "expected [hz, q, db]"),
        (studio.replace(r#""drum_mono": true"#, r#""drum_mono": 1"#), "not a boolean"),
        (studio.replace(r#""pre_drive_expand": 0.0"#, r#""pre_drive_expand": 0.0, "extra": 1"#), "unknown field `extra`"),
    ];
    for (text, want) in cases {
        match rotary_model::parse(&text) {
            Ok(_) => panic!("accepted hostile input: {text}"),
            Err(e) => assert!(e.contains(want), "expected {want:?} in error {e:?} for {text}"),
        }
    }
    let big = format!("{}{}", MINIMAL, " ".repeat(MAX_FILE_BYTES));
    assert!(rotary_model::parse(&big).unwrap_err().contains("larger than"));
}

#[test]
fn hostile_paths_oversized_and_symlinks_are_refused() {
    let dir = tempdir("hostile");
    let models = dir.join("Models");
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("good.json"), MINIMAL).unwrap();
    fs::write(models.join("bad.json"), "{broken").unwrap();
    fs::write(models.join("huge.json"), format!("{}{}", MINIMAL, " ".repeat(MAX_FILE_BYTES + 16))).unwrap();
    fs::write(dir.join("outside.json"), MINIMAL).unwrap();
    fs::create_dir_all(models.join("sub")).unwrap();
    fs::write(models.join("sub/nested.json"), MINIMAL).unwrap();

    for bad_name in ["../outside.json", "sub/nested.json", "/etc/passwd", "a\\b.json", "", "bad\0.json", "good.txt"] {
        assert!(rotary_model::read_in_dir(&models, bad_name).is_err(), "accepted {bad_name:?}");
    }
    assert!(rotary_model::read(&models.join("../outside.json")).is_err());
    assert!(rotary_model::read(&models.join("huge.json")).is_err());

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("outside.json"), models.join("link.json")).unwrap();
        assert!(rotary_model::read(&models.join("link.json")).is_err());
    }

    // Duplicate id: second file is refused.
    fs::write(models.join("z-dup.json"), MINIMAL.replace("Test", "Duplicate")).unwrap();
    let mut refused = Vec::new();
    let loaded = rotary_model::list(&[models], &mut refused);
    assert_eq!(loaded.len(), 2, "Neutral and the one good file");
    assert_eq!(loaded[1].name, "Test");
    assert!(refused.len() >= 3, "expected bad/huge/dup (and symlink) refused, got {refused:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_asset_folder_uses_built_in_fallback() {
    let mut refused = Vec::new();
    let loaded = rotary_model::list(&[PathBuf::from("/nonexistent/oscairn-rotary-models")], &mut refused);
    assert!(refused.is_empty());
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, BUILT_IN_ID);
    assert_eq!(loaded[0].name, BUILT_IN_NAME);

    // Harness::new has no oscairn.assets extension and empty plugin path -> standalone fallback renders cleanly.
    let mut h = Harness::new(&clap_entry, c"org.oscairn.rotary", 48000.0, 256).unwrap();
    let mut input = vec![vec![0.25f32; 256]; 2];
    let mut output = vec![vec![0.0f32; 256]; 2];
    h.process(&mut input, &mut output, &[Send::Param { time: 0, id: 1, value: 99.0 }]);
    assert!(output[0].iter().chain(&output[1]).all(|x| x.is_finite()));
}

#[repr(C)]
struct MockHostAssets {
    resolve: *const c_void,
    library_root: Option<unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut c_char, u32) -> bool>,
}
unsafe impl Sync for MockHostAssets {}

struct MockRoots {
    shipped: CString,
    user: CString,
}

static MOCK_ASSETS: MockHostAssets = MockHostAssets { resolve: null(), library_root: Some(mock_library_root) };

unsafe extern "C" fn mock_get_ext(_host: *const clap_host, id: *const c_char) -> *const c_void {
    if !id.is_null() && unsafe { CStr::from_ptr(id) } == c"oscairn.assets/draft-4" {
        return std::ptr::from_ref(&MOCK_ASSETS).cast();
    }
    null()
}

unsafe extern "C" fn mock_library_root(host: *const c_void, id: *const c_char, _ver: *const c_char, out: *mut c_char, cap: u32) -> bool {
    let h = unsafe { &*(host as *const clap_host) };
    let roots = unsafe { &*(h.host_data as *const MockRoots) };
    let id = unsafe { CStr::from_ptr(id) };
    let chosen = if id == c"org.oscairn.rotary.models" || id == c"org.oscairn.rotary.models-yamaha" {
        &roots.shipped
    } else if id == c"org.oscairn.rotary.user-models" {
        &roots.user
    } else {
        return false;
    };
    let bytes = chosen.as_bytes_with_nul();
    if bytes.len() > cap as usize {
        return false;
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr().cast::<c_char>(), out, bytes.len()) };
    true
}

unsafe extern "C" fn noop_host(_: *const clap_host) {}

#[test]
fn oscairn_assets_discovers_shipped_and_user_models() {
    let user_root = tempdir("user-lib");
    let user_models = user_root.join("Models");
    fs::create_dir_all(&user_models).unwrap();
    fs::write(
        user_models.join("custom-horn.json"),
        r#"{"kind":"org.oscairn.rotary/model","version":1,"id":"org.example.custom-horn","name":"Wide Horn","horn_radius":0.35,"defaults":{"crossover":1100}}"#,
    )
    .unwrap();
    // Duplicate of a shipped id must be refused so the shipped one stays first.
    fs::write(
        user_models.join("override-setbfree.json"),
        r#"{"kind":"org.oscairn.rotary/model","version":1,"id":"org.oscairn.rotary.neutral","name":"Hijack"}"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let roots = Box::new(MockRoots { shipped: CString::new(repo_root.to_str().unwrap()).unwrap(), user: CString::new(user_root.to_str().unwrap()).unwrap() });
    let host = clap_host {
        clap_version: clap_version { major: 1, minor: 2, revision: 10 },
        host_data: std::ptr::from_ref(&*roots) as *mut c_void,
        name: c"mock".as_ptr(),
        vendor: c"mock".as_ptr(),
        url: c"".as_ptr(),
        version: c"1.0.0".as_ptr(),
        get_extension: Some(mock_get_ext),
        request_restart: Some(noop_host),
        request_process: Some(noop_host),
        request_callback: Some(noop_host),
    };

    unsafe {
        let factory = clap_entry.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        let plugin = (*factory).create_plugin.unwrap()(factory, &host, c"org.oscairn.rotary".as_ptr());
        assert!(!plugin.is_null());
        assert!((*plugin).init.unwrap()(plugin));
        let params = (*plugin).get_extension.unwrap()(plugin, CLAP_EXT_PARAMS.as_ptr()).cast::<clap_plugin_params>();
        assert!(!params.is_null());

        let mut info: clap_param_info = std::mem::zeroed();
        assert!((*params).get_info.unwrap()(plugin, 0, &mut info));
        assert_eq!(info.id, 1);
        assert_eq!(info.max_value, 7.0, "7 shipped + 1 user model = indices 0..=7");

        let mut buf = [0 as c_char; 128];
        assert!((*params).value_to_text.unwrap()(plugin, 1, 0.0, buf.as_mut_ptr(), buf.len() as u32));
        assert_eq!(CStr::from_ptr(buf.as_ptr()).to_str().unwrap(), "Neutral");
        assert!((*params).value_to_text.unwrap()(plugin, 1, 7.0, buf.as_mut_ptr(), buf.len() as u32));
        assert_eq!(CStr::from_ptr(buf.as_ptr()).to_str().unwrap(), "Wide Horn");

        let mut val = -1.0f64;
        assert!((*params).text_to_value.unwrap()(plugin, 1, c"wide horn".as_ptr(), &mut val));
        assert_eq!(val, 7.0);

        (*plugin).destroy.unwrap()(plugin);
    }
    let _ = fs::remove_dir_all(&user_root);
}

/// A long render with the drive on, the speed switched up and down, the tone swept and the noise on.
fn render_long(model: Model, defaults: [f64; 9]) -> Vec<f32> {
    let rate = 48000.0;
    let mut r = Rotary::new(rate);
    r.set_model(model);
    let mut mem = vec![0.0f32; Rotary::memory(rate)];
    r.clear(&mut mem);
    let mut p = [0.0f32; MAX_PARAMS];
    p[HORN_LEVEL] = 0.8;
    p[DRUM_LEVEL] = 0.8;
    for i in 0..9 {
        p[HORN_SLOW + i] = defaults[i] as f32;
    }
    p[DOPPLER] = 0.7;
    p[AM] = 0.7;
    p[MIC_DISTANCE] = 0.42;
    p[MIC_ANGLE] = 90.0;
    p[MIX] = 1.0;
    p[DRIVE_HORN] = 1.0;
    p[DRIVE_ROTOR] = 1.0;
    p[NOISE] = -40.0;
    let mut out = Vec::new();
    for b in 0..600 {
        p[SPEED] = [1.0, 2.0, 1.0, 2.0, 0.0, 2.0][b / 100];
        p[TONE] = ((b % 100) as f32) / 99.0;
        p[DRIVE] = 0.05 + 0.9 * (((b / 7) % 11) as f32) / 10.0;
        let mut l: Vec<f32> = (0..128).map(|i| ((b * 128 + i) as f32 * 0.045).sin() * 0.4 + ((b * 128 + i) as f32 * 0.13).cos() * 0.2).collect();
        let mut ri = l.clone();
        r.run(&p, &mut mem, &mut l, &mut ri);
        out.extend_from_slice(&l);
        out.extend_from_slice(&ri);
    }
    out
}

/// The shipped models by id, from `Models/` and, when it is there, `Models-Yamaha/`.
fn shipped_by_id() -> Vec<rotary_model::RotaryModel> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let folders: Vec<PathBuf> = ["Models", "Models-Yamaha"].iter().map(|f| root.join(f)).collect();
    let mut refused = Vec::new();
    let list = rotary_model::list(&folders, &mut refused);
    assert!(refused.is_empty(), "{refused:?}");
    list
}

/// What `origin/main` rendered for each model in `GOLDEN_IDS`: every sample of `render_long`, as little-endian f32,
/// one model after the other (about 600 KB each). Not a hash: the platform's libm (sin, cos, exp, pow) differs in the
/// last bits between macOS, Linux and Windows, so each sample is compared within `GOLDEN_TOLERANCE` of the render's peak.
const GOLDEN: &[u8] = include_bytes!("rotary_golden.bin");
const GOLDEN_IDS: [&str; 5] = [
    "org.oscairn.rotary.neutral",
    "org.oscairn.rotary.custom",
    "org.oscairn.rotary.yamaha-vcm-studio",
    "org.oscairn.rotary.yamaha-vcm-classic",
    "org.oscairn.rotary.yamaha-vcm-overdrive",
];
const GOLDEN_TOLERANCE: f32 = 1e-4;

/// Writes the golden file for the current code: `GOLDEN_OUT=<path> cargo test --release -p oscairn-effects --test rotary_models -- --ignored`.
#[test]
#[ignore]
fn write_golden() {
    let list = shipped_by_id();
    let mut bytes = Vec::new();
    for id in GOLDEN_IDS {
        let m = list.iter().find(|m| m.id == id).unwrap();
        bytes.extend(render_long(m.model, m.defaults).iter().flat_map(|s| s.to_le_bytes()));
    }
    fs::write(std::env::var("GOLDEN_OUT").unwrap(), bytes).unwrap();
}

#[test]
fn every_shipped_model_renders_what_main_rendered() {
    let list = shipped_by_id();
    let mut at = 0;
    for id in GOLDEN_IDS {
        let m = list.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id} not loaded"));
        let got = render_long(m.model, m.defaults);
        let want: Vec<f32> = GOLDEN[at..at + got.len() * 4].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        at += got.len() * 4;
        let peak = want.iter().fold(0.0f32, |p, s| p.max(s.abs()));
        let (worst_at, worst) = got.iter().zip(&want).map(|(g, w)| (g - w).abs()).enumerate().fold((0, 0.0f32), |m, (i, d)| if d > m.1 { (i, d) } else { m });
        assert!(worst <= GOLDEN_TOLERANCE * peak, "{id} renders differently: sample {worst_at} is off by {worst} (peak {peak})");
    }
    assert_eq!(at, GOLDEN.len());
}

#[test]
fn a_file_without_laws_or_with_the_old_tone_name_still_loads() {
    let studio = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Yamaha/yamaha-vcm-studio.json")).unwrap().replace("\r\n", "\n");
    let start = studio.find("    \"laws\": {").unwrap();
    let end = start + studio[start..].find("    },\n").unwrap() + "    },\n".len();
    let mut old = studio.clone();
    old.replace_range(start..end, "    \"tone\": \"studio\",\n");
    let m = rotary_model::parse(&old).unwrap();
    assert_eq!(m.model.cabinet.unwrap().laws, Laws::NEUTRAL, "an older file's cabinet runs on the neutral laws");
    let mut without = studio;
    without.replace_range(start..end, "");
    assert_eq!(rotary_model::parse(&without).unwrap().model, m.model);
}

#[test]
fn a_missing_maker_folder_leaves_neutral_and_the_others() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut refused = Vec::new();
    let list = rotary_model::list(&[root.join("Models"), root.join("Models-Yamaha-not-installed")], &mut refused);
    assert!(refused.is_empty());
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, [BUILT_IN_ID, "org.oscairn.rotary.custom"]);
    // A state naming one of the left-out models is reported and loads Neutral.
    let notice = rotary_model::find(&list, "org.oscairn.rotary.yamaha-vcm-studio").unwrap_err();
    assert!(notice.contains("yamaha-vcm-studio") && notice.contains("Neutral"), "{notice}");
    assert_eq!(rotary_model::find(&list, "org.oscairn.rotary.custom"), Ok(1));
    assert_eq!(rotary_model::find(&list, "org.oscairn.rotary.setbfree"), Ok(0));
}
