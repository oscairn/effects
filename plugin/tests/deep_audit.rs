// SPDX-License-Identifier: AGPL-3.0-or-later
//! Deep audit stress & regression tests across all 10 CLAP plugins and every registered model:
//! - Sample rates: 44100, 48000, 88200, 96000, 192000 Hz
//! - Block sizes: 0, 1, 15, 16, 17, 128, 4096 frames
//! - Extreme parameter combinations (min, max, default, jumps) + sustained feedback
//! - Non-finite (NaN, +Inf, -Inf) and subnormal inputs
//! - Reset clearing stale delay/filter/envelope state
//! - Rotary Noise wakeup from quiet, missing-model warning logging, malformed state rejection
//! - Effect model voicing range-order validation and foreign state f32-overflow rejection
//! - `oscairn.item-choice/draft-1::set_item` before `get_extension(CLAP_EXT_PARAMS)`

use oscairn_effects::effect_model::{self, CHORUS_SPEC, DELAY_SPEC};
use oscairn_effects::rotary_model::{self, OscairnItem, FORMAT as ROTARY_FORMAT};
use oscairn_effects::{
    clap_entry, models, AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, OscairnDelay, OscairnPluginItemChoice, OscairnRotary, ReverbFx, TremoloRotaryFx,
    VocoderFx, OSCAIRN_EXT_ITEM_CHOICE, ROTARY_MODEL_PICKER_ID, STATE_MODEL_MAGIC,
};
use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_plugin::clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::log::{clap_host_log, clap_log_severity, CLAP_EXT_LOG, CLAP_LOG_WARNING};
use oscairn_plugin::clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::ext::state::{clap_plugin_state, CLAP_EXT_STATE};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::plugin::clap_plugin;
use oscairn_plugin::clap_sys::process::clap_process;
use oscairn_plugin::clap_sys::stream::clap_istream;
use oscairn_plugin::testing::{Harness, Send};
use oscairn_plugin::{Param, Plugin, CLAP_VERSION};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;

const SAMPLE_RATES: [f64; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];
const BLOCK_SIZES: [usize; 7] = [0, 1, 15, 16, 17, 128, 4096];

fn state_for_model(effect_type: u32, model_id: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(STATE_MODEL_MAGIC);
    body.extend_from_slice(&effect_type.to_le_bytes());
    body.extend_from_slice(&(model_id.len() as u16).to_le_bytes());
    body.extend_from_slice(model_id.as_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    oscairn_plugin::write_state(2, [], &body)
}

fn test_signal(n: usize, seed: u32) -> Vec<Vec<f32>> {
    let mut x = seed;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    for i in 0..n {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((x >> 8) as f32 / 16_777_216.0) * 2.0 - 1.0;
        let sine = (i as f32 * 0.037).sin();
        l[i] = 0.35 * sine + 0.15 * noise;
        r[i] = 0.35 * (i as f32 * 0.053).cos() - 0.15 * noise;
    }
    vec![l, r]
}

fn assert_finite_and_bounded(out: &[Vec<f32>], ctx: &str) {
    for (ch, buf) in out.iter().enumerate() {
        for (i, &s) in buf.iter().enumerate() {
            assert!(s.is_finite(), "{ctx}: non-finite output ch={ch} sample={i}: {s}");
            assert!(s.abs() <= 1e5, "{ctx}: blowup output ch={ch} sample={i}: {s}");
        }
    }
}

fn call_reset(h: &Harness) {
    unsafe {
        let p = h.plugin();
        if let Some(f) = p.reset {
            f(p);
        }
    }
}

fn sweep_plugin(id: &CStr, params: &[Param], has_side: bool) {
    let id_str = id.to_str().unwrap();
    let mode_list = models(id_str);
    let n_in = if has_side { 4 } else { 2 };

    // 1. Sample rate & block size sweep on default model + NaN/Inf.
    for &rate in &SAMPLE_RATES {
        let mut h = Harness::new(&clap_entry, id, rate, 4096).unwrap_or_else(|e| panic!("{id_str} @ {rate}: {e}"));

        for &bs in &BLOCK_SIZES {
            let mut input = if bs == 0 {
                vec![Vec::new(); n_in]
            } else {
                let mut v = test_signal(bs, 0x1234 + bs as u32);
                if has_side {
                    v.extend(test_signal(bs, 0x5678 + bs as u32));
                }
                v
            };
            let mut output = vec![vec![0.0f32; bs]; 2];
            h.process(&mut input, &mut output, &[]);
            assert_finite_and_bounded(&output, &format!("{id_str} default @ {rate}Hz bs={bs}"));
        }

        // Inject NaN, +Inf, -Inf, subnormals, then verify recovery.
        let mut bad_in = test_signal(256, 0x9999);
        if has_side {
            bad_in.extend(test_signal(256, 0xAAAA));
        }
        bad_in[0][0] = f32::NAN;
        bad_in[0][1] = f32::INFINITY;
        bad_in[0][2] = f32::NEG_INFINITY;
        bad_in[0][3] = 1e-40;
        bad_in[1][0] = f32::NEG_INFINITY;
        bad_in[1][5] = f32::NAN;
        if has_side {
            bad_in[2][0] = f32::NAN;
            bad_in[3][1] = f32::INFINITY;
        }
        let mut out = vec![vec![0.0f32; 256]; 2];
        h.process(&mut bad_in, &mut out, &[]);
        assert_finite_and_bounded(&out, &format!("{id_str} NaN-block @ {rate}Hz"));

        for b in 0..8 {
            let mut clean = test_signal(256, 0x2000 + b);
            if has_side {
                clean.extend(test_signal(256, 0x3000 + b));
            }
            h.process(&mut clean, &mut out, &[]);
            assert_finite_and_bounded(&out, &format!("{id_str} post-NaN block {b} @ {rate}Hz"));
        }
    }

    // 2. Every registered model across 44.1k, 48k, 96k, 192k with min, max, jump, sustained feedback, and reset().
    if let Some(entries) = mode_list {
        for &rate in &[44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut h = Harness::new(&clap_entry, id, rate, 4096).unwrap_or_else(|e| panic!("{id_str} @ {rate}: {e}"));
            for entry in entries {
                let label = format!("type={} ({})", entry.effect_type, entry.model_id);
                let param_set = entry.parameter_set;
                let st = state_for_model(entry.effect_type, entry.model_id);
                assert!(h.load(&st), "{id_str} {label} @ {rate}Hz: state load failed");
                h.main_thread();

                let min_ev: Vec<Send> = params.iter().filter(|p| p.id >> 8 == param_set).map(|p| Send::Param { time: 0, id: p.id, value: p.min }).collect();
                let max_ev: Vec<Send> = params.iter().filter(|p| p.id >> 8 == param_set).map(|p| Send::Param { time: 0, id: p.id, value: p.max }).collect();
                let def_ev: Vec<Send> = params.iter().filter(|p| p.id >> 8 == param_set).map(|p| Send::Param { time: 0, id: p.id, value: p.default }).collect();

                for (phase, evs, blocks) in [("min", &min_ev, 4u32), ("max", &max_ev, 16u32), ("min-jump", &min_ev, 4u32), ("default", &def_ev, 4u32)] {
                    for b in 0..blocks {
                        let mut inp = test_signal(256, 0x4000 + b);
                        if has_side {
                            inp.extend(test_signal(256, 0x5000 + b));
                        }
                        if b == 0 {
                            inp[0][0] = f32::NAN;
                            inp[1][1] = f32::INFINITY;
                        }
                        let mut out = vec![vec![0.0f32; 256]; 2];
                        h.process(&mut inp, &mut out, if b == 0 { evs } else { &[] });
                        assert_finite_and_bounded(&out, &format!("{id_str} {label} {phase} b={b} @ {rate}Hz"));
                    }
                }

                // Reset check: after loud signal at default params, reset() + silent input must stay silent
                // (except models that generate self-noise by default: Turntable, ModulatedDrive/Noisy, SynthChorus).
                let generates_noise = entry.model_id.contains("turntable")
                    || entry.model_id.contains("noisy")
                    || entry.model_id.contains("modulated-drive")
                    || entry.model_id.contains("synth-chorus")
                    || entry.model_id.contains("juno-106-chorus");
                if !generates_noise {
                    call_reset(&h);
                    let mut z = vec![vec![0.0f32; 256]; n_in];
                    let mut o = vec![vec![0.0f32; 256]; 2];
                    h.process(&mut z, &mut o, &[]);
                    let peak = o.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
                    assert!(peak < 1e-6, "{id_str} {label} @ {rate}Hz: stale state after reset(): peak={peak}");
                }
            }
        }
    } else {
        for &rate in &SAMPLE_RATES {
            let mut h = Harness::new(&clap_entry, id, rate, 4096).unwrap();
            let min_ev: Vec<Send> = params.iter().map(|p| Send::Param { time: 0, id: p.id, value: p.min }).collect();
            let max_ev: Vec<Send> = params.iter().map(|p| Send::Param { time: 0, id: p.id, value: p.max }).collect();
            let def_ev: Vec<Send> = params.iter().map(|p| Send::Param { time: 0, id: p.id, value: p.default }).collect();
            for (phase, evs, blocks) in [("min", &min_ev, 4u32), ("max", &max_ev, 16u32), ("min-jump", &min_ev, 4u32), ("default", &def_ev, 4u32)] {
                for b in 0..blocks {
                    let mut inp = test_signal(256, 0x7000 + b);
                    let mut out = vec![vec![0.0f32; 256]; 2];
                    h.process(&mut inp, &mut out, if b == 0 { evs } else { &[] });
                    assert_finite_and_bounded(&out, &format!("{id_str} {phase} b={b} @ {rate}Hz"));
                }
            }
            call_reset(&h);
            let mut z = vec![vec![0.0f32; 256]; 2];
            let mut o = vec![vec![0.0f32; 256]; 2];
            h.process(&mut z, &mut o, &[]);
            let peak = o.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
            assert!(peak < 1e-6, "{id_str} @ {rate}Hz: stale state after reset(): peak={peak}");
        }
    }
}

#[test]
fn audit_all_ten_plugins_rates_blocks_extremes_and_non_finite() {
    sweep_plugin(c"org.oscairn.effects.reverb", <ReverbFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.eq", <EqFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.delay", <DelayFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.dynamics", <DynamicsFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.tremolo-rotary", <TremoloRotaryFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.chorus", <ChorusFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.amp-chain", <AmpChainFx as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.effects.vocoder", <VocoderFx as Plugin>::PARAMS, true);
    sweep_plugin(c"org.oscairn.delay", <OscairnDelay as Plugin>::PARAMS, false);
    sweep_plugin(c"org.oscairn.rotary", <OscairnRotary as Plugin>::PARAMS, false);
}

#[test]
fn audit_all_shipped_rotary_models_across_rates() {
    let dirs = ["Models", "Models-Yamaha"].map(|f| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(f));
    let mut refused = Vec::new();
    let shipped = rotary_model::list(&dirs, &mut refused);
    assert!(refused.is_empty(), "refused shipped rotary models: {refused:?}");
    assert_eq!(shipped.len(), rotary_model::SHIPPED_IDS.len());

    for &rate in &SAMPLE_RATES {
        for m in &shipped {
            let mut rotary = oscairn_effects_dsp::rotary::Rotary::new(rate);
            rotary.set_model(m.model);
            let mut mem = vec![0.0f32; oscairn_effects_dsp::rotary::Rotary::memory(rate)];
            rotary.clear(&mut mem);
            let mut p = [0.0f32; oscairn_effects_dsp::MAX_PARAMS];
            for (i, param) in <OscairnRotary as Plugin>::PARAMS.iter().enumerate() {
                p[i] = param.default as f32;
            }
            p[oscairn_effects_dsp::rotary::DRIVE] = 1.0;
            p[oscairn_effects_dsp::rotary::NOISE] = -30.0;
            for b in 0..8 {
                let mut sig = test_signal(256, 0x8000 + b);
                if b == 0 {
                    sig[0][0] = f32::NAN;
                    sig[1][1] = f32::INFINITY;
                }
                let (l, r) = sig.split_at_mut(1);
                rotary.run(&p, &mut mem, &mut l[0], &mut r[0]);
                assert_finite_and_bounded(&sig, &format!("rotary {} @ {rate}Hz b={b}", m.id));
            }
        }
    }
}

#[test]
fn audit_deactivate_and_reactivate_across_rates() {
    unsafe extern "C" fn host_get_extension(_host: *const clap_host, _id: *const c_char) -> *const c_void {
        null()
    }
    unsafe extern "C" fn host_noop(_host: *const clap_host) {}
    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"audit".as_ptr(),
        vendor: c"Oscairn".as_ptr(),
        url: c"https://oscairn.org".as_ptr(),
        version: c"0.1.0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_noop),
        request_process: Some(host_noop),
        request_callback: Some(host_noop),
    };
    let ids = [
        c"org.oscairn.effects.reverb",
        c"org.oscairn.effects.eq",
        c"org.oscairn.effects.delay",
        c"org.oscairn.effects.dynamics",
        c"org.oscairn.effects.tremolo-rotary",
        c"org.oscairn.effects.chorus",
        c"org.oscairn.effects.amp-chain",
        c"org.oscairn.effects.vocoder",
        c"org.oscairn.delay",
        c"org.oscairn.rotary",
    ];
    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        for id in ids {
            let p: *const clap_plugin = ((*factory).create_plugin.unwrap())(factory, &host, id.as_ptr());
            assert!(!p.is_null());
            assert!(((*p).init.unwrap())(p));
            for &rate in &SAMPLE_RATES {
                assert!(((*p).activate.unwrap())(p, rate, 1, 4096));
                assert!(((*p).start_processing.unwrap())(p));
                ((*p).reset.unwrap())(p);
                ((*p).stop_processing.unwrap())(p);
                ((*p).deactivate.unwrap())(p);
            }
            ((*p).destroy.unwrap())(p);
        }
    }
}

fn fill_c_buf(dst: &mut [c_char], s: &str) {
    dst.fill(0);
    for (d, &b) in dst.iter_mut().zip(s.as_bytes()) {
        *d = b as c_char;
    }
}

#[test]
fn rotary_noise_wakes_up_from_quiet_state() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.rotary", 48_000.0, 512).unwrap();
    // Load the Yamaha VCM Studio cabinet model (which has measured cabinet noise) via item-choice.
    let vcm_path = std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Yamaha/Yamaha VCM Studio.orotary-model/model.json")).unwrap();
    assert!(vcm_path.is_file());
    let mut item: OscairnItem = unsafe { std::mem::zeroed() };
    fill_c_buf(&mut item.type_, ROTARY_FORMAT);
    fill_c_buf(&mut item.id, "org.oscairn.rotary.yamaha-vcm-studio");
    fill_c_buf(&mut item.path, vcm_path.to_str().unwrap());
    item.version = 1;
    unsafe {
        let ext = h.extension::<OscairnPluginItemChoice>(OSCAIRN_EXT_ITEM_CHOICE.to_bytes_with_nul()).unwrap();
        let mut msg = [0 as c_char; 256];
        let picker = CString::new(ROTARY_MODEL_PICKER_ID).unwrap();
        let ty = CString::new(ROTARY_FORMAT).unwrap();
        assert!((ext.set_item.unwrap())(h.plugin(), picker.as_ptr(), ty.as_ptr(), &item, msg.as_mut_ptr(), msg.len() as u32));
    }

    // Feed > 0.25 s of silence with Noise at default (-120 dB) so the rotary reaches `quiet() == true`.
    let mut z = vec![vec![0.0f32; 512]; 2];
    let mut out = vec![vec![0.0f32; 512]; 2];
    for _ in 0..30 {
        h.process(&mut z, &mut out, &[]);
    }

    // Now turn Noise (id 26) up to -20 dB while input remains completely silent: noise MUST wake up.
    h.process(&mut z, &mut out, &[Send::Param { time: 0, id: 26, value: -20.0 }]);
    let mut peak = out.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs()));
    h.process(&mut z, &mut out, &[]);
    peak = peak.max(out.iter().flatten().fold(0.0f32, |m, &x| m.max(x.abs())));
    assert!(peak > 1e-4, "rotary cabinet noise stayed silent after waking from quiet: peak={peak}");
}

#[test]
fn rotary_load_logs_warning_when_model_missing_and_rejects_corrupted_body() {
    static LOGS: Mutex<Vec<(clap_log_severity, String)>> = Mutex::new(Vec::new());
    unsafe extern "C" fn host_log(_host: *const clap_host, sev: clap_log_severity, msg: *const c_char) {
        if let Ok(s) = CStr::from_ptr(msg).to_str() {
            LOGS.lock().unwrap().push((sev, s.to_owned()));
        }
    }
    static HOST_LOG: clap_host_log = clap_host_log { log: Some(host_log) };
    unsafe extern "C" fn host_get_extension(_host: *const clap_host, id: *const c_char) -> *const c_void {
        if !id.is_null() && CStr::from_ptr(id) == CLAP_EXT_LOG {
            return std::ptr::from_ref(&HOST_LOG).cast();
        }
        null()
    }
    unsafe extern "C" fn host_noop(_host: *const clap_host) {}

    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"log-test".as_ptr(),
        vendor: c"Oscairn".as_ptr(),
        url: c"https://oscairn.org".as_ptr(),
        version: c"0.1.0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_noop),
        request_process: Some(host_noop),
        request_callback: Some(host_noop),
    };

    struct SliceReader<'a> {
        bytes: &'a [u8],
        pos: usize,
    }
    unsafe extern "C" fn read(stream: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
        let r = &mut *((*stream).ctx as *mut SliceReader<'_>);
        let n = (size as usize).min(r.bytes.len() - r.pos);
        if n > 0 {
            std::ptr::copy_nonoverlapping(r.bytes[r.pos..].as_ptr(), buf.cast::<u8>(), n);
            r.pos += n;
        }
        n as i64
    }
    let load = |p: *const clap_plugin, state_ext: &clap_plugin_state, bytes: &[u8]| -> bool {
        let mut reader = SliceReader { bytes, pos: 0 };
        let stream = clap_istream { ctx: std::ptr::from_mut(&mut reader).cast(), read: Some(read) };
        unsafe { (state_ext.load.unwrap())(p, &stream) }
    };

    LOGS.lock().unwrap().clear();
    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        let p = ((*factory).create_plugin.unwrap())(factory, &host, c"org.oscairn.rotary".as_ptr());
        assert!(!p.is_null());
        assert!(((*p).init.unwrap())(p));
        let state_ext = &*((*p).get_extension.unwrap())(p, CLAP_EXT_STATE.as_ptr()).cast::<clap_plugin_state>();
        let params_ext = &*((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()).cast::<clap_plugin_params>();

        // 1. Missing model id must log CLAP_LOG_WARNING to host.
        let missing_id = "org.example.definitely-missing";
        let mut body = b"MDL1".to_vec();
        body.extend_from_slice(&(missing_id.len() as u16).to_le_bytes());
        body.extend_from_slice(missing_id.as_bytes());
        let st_missing = oscairn_plugin::write_state(4, [(5, 1.75)], &body);
        assert!(load(p, state_ext, &st_missing));
        {
            let logs = LOGS.lock().unwrap();
            assert!(
                logs.iter().any(|(sev, m)| *sev == CLAP_LOG_WARNING && m.contains(missing_id)),
                "expected CLAP_LOG_WARNING for missing rotary model, got: {logs:?}"
            );
        }

        // 2. Malformed non-empty body must be rejected and leave Horn Slow (id 5) intact at 1.75.
        for bad_body in [b"JUNK".as_slice(), b"MDL1\x05\x00abc", b"MDL1\x01\x00aEXTRA", b"MDL1\x02\x00\xff\xfe"] {
            let bad_state = oscairn_plugin::write_state(4, [(5, 3.5)], bad_body);
            assert!(!load(p, state_ext, &bad_state), "corrupted rotary body {bad_body:?} must be rejected");
            let mut v = f64::NAN;
            assert!((params_ext.get_value.unwrap())(p, 5, &mut v));
            assert_eq!(v, 1.75, "corrupted load must not mutate previous parameter values");
        }

        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn mode_item_choice_set_item_works_before_params_extension_queried() {
    unsafe extern "C" fn host_get_extension(_host: *const clap_host, _id: *const c_char) -> *const c_void {
        null()
    }
    unsafe extern "C" fn host_noop(_host: *const clap_host) {}
    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"item-choice-test".as_ptr(),
        vendor: c"Oscairn".as_ptr(),
        url: c"https://oscairn.org".as_ptr(),
        version: c"0.1.0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_noop),
        request_process: Some(host_noop),
        request_callback: Some(host_noop),
    };
    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        let p = ((*factory).create_plugin.unwrap())(factory, &host, c"org.oscairn.effects.eq".as_ptr());
        assert!(!p.is_null());
        assert!(((*p).init.unwrap())(p));
        assert!(((*p).activate.unwrap())(p, 48_000.0, 1, 256));
        assert!(((*p).start_processing.unwrap())(p));

        // Call set_item(NULL) BEFORE ever querying CLAP_EXT_PARAMS.
        let choice = &*((*p).get_extension.unwrap())(p, OSCAIRN_EXT_ITEM_CHOICE.as_ptr()).cast::<OscairnPluginItemChoice>();
        let mut msg = [0 as c_char; 256];
        assert!((choice.set_item.unwrap())(p, c"model".as_ptr(), c"org.oscairn.effects.eq-model".as_ptr(), null(), msg.as_mut_ptr(), msg.len() as u32));

        // Process one block and verify finite non-zero output (unity pass-through on default flat EQ).
        let mut in_l = [0.25f32; 64];
        let mut in_r = [0.25f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let audio_in = clap_audio_buffer { data32: in_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let mut audio_out = clap_audio_buffer { data32: out_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        unsafe extern "C" fn ev_size(_: *const clap_input_events) -> u32 {
            0
        }
        unsafe extern "C" fn ev_get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
            null()
        }
        unsafe extern "C" fn out_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
            true
        }
        let in_ev = clap_input_events { ctx: null_mut(), size: Some(ev_size), get: Some(ev_get) };
        let out_ev = clap_output_events { ctx: null_mut(), try_push: Some(out_push) };
        let proc = clap_process {
            steady_time: 0,
            frames_count: 64,
            transport: null(),
            audio_inputs: &audio_in,
            audio_outputs: &mut audio_out,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_ev,
            out_events: &out_ev,
        };
        ((*p).process.unwrap())(p, &proc);
        assert!(out_l.iter().chain(&out_r).all(|x| x.is_finite()));
        assert!(out_l[32..].iter().any(|&x| x.abs() > 0.1), "EQ after set_item should pass signal at default flat gain");

        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn voicing_rejects_inverted_frequency_ranges_and_foreign_rejects_f32_overflow() {
    let bad_phaser = r#"{
        "format": "org.oscairn.effects.chorus-model",
        "version": 1,
        "info": { "id": "org.example.bad-phaser", "name": "Bad Phaser" },
        "type": "Phaser",
        "kernel": "analog-phaser",
        "voicing": {
            "stages": 4,
            "min_hz": 1000.0,
            "max_hz": 500.0,
            "lfo_min_hz": 0.1,
            "lfo_max_hz": 10.0,
            "feedback_limit": 0.8,
            "dry_mix": 0.7,
            "wet_mix": 0.7,
            "warmth_lp_hz": 8000.0,
            "stereo_phase_deg": 90.0,
            "asymmetry": 0.01
        }
    }"#;
    assert!(effect_model::parse(&CHORUS_SPEC, bad_phaser, "bad_phaser").is_err(), "min_hz > max_hz must be rejected");

    let bad_tape = r#"{
        "format": "org.oscairn.effects.delay-model",
        "version": 1,
        "info": { "id": "org.example.bad-tape", "name": "Bad Tape" },
        "type": "Analog Delay",
        "kernel": "tape-delay",
        "voicing": {
            "time_ms": [40.0, 800.0],
            "loop_gain": 0.9,
            "head_ratios": [0.33, 0.66, 1.0],
            "head_modes": [[1,0,0],[0,1,0],[0,0,1],[0.7,0.7,0],[0.58,0.58,0.58]],
            "saturation_drive": 1.5,
            "saturation_asymmetry": 0.02,
            "low_cut_hz": 1000.0,
            "high_cut_hz": 800.0,
            "wow_hz": 0.5,
            "wow_depth_ms": 0.3,
            "flutter_hz": 6.0,
            "flutter_depth_ms": 0.1
        }
    }"#;
    assert!(effect_model::parse(&DELAY_SPEC, bad_tape, "bad_tape").is_err(), "low_cut_hz > high_cut_hz must be rejected");

    let mut h = Harness::new(&clap_entry, c"org.oscairn.effects.reverb", 48_000.0, 256).unwrap();
    let overflow_state = b"oscairn-effects-1 org.oscairn.effects.reverb\n256=1e300\n";
    assert!(!h.load(overflow_state), "foreign state with f32-overflowing value must be rejected");
}
