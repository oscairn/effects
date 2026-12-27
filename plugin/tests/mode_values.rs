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

#[test]
fn non_finite_transport_tempo_does_not_break_mode_effect() {
    use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
    use oscairn_plugin::clap_sys::events::{
        clap_event_header, clap_event_transport, clap_input_events, clap_output_events, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT,
        CLAP_TRANSPORT_HAS_TEMPO,
    };
    use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
    use oscairn_plugin::clap_sys::host::clap_host;
    use oscairn_plugin::clap_sys::process::clap_process;
    use oscairn_plugin::CLAP_VERSION;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    unsafe extern "C" fn in_size(_: *const clap_input_events) -> u32 {
        0
    }
    unsafe extern "C" fn in_get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
        null()
    }
    unsafe extern "C" fn out_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
        true
    }

    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"test".as_ptr(),
        vendor: c"Oscairn".as_ptr(),
        url: c"".as_ptr(),
        version: c"0.1.0".as_ptr(),
        get_extension: None,
        request_restart: None,
        request_process: None,
        request_callback: None,
    };
    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        let p = ((*factory).create_plugin.unwrap())(factory, &host, c"org.oscairn.effects.delay".as_ptr());
        assert!(!p.is_null());
        assert!(((*p).init.unwrap())(p));
        assert!(((*p).activate.unwrap())(p, 48_000.0, 1, 256));
        assert!(((*p).start_processing.unwrap())(p));

        for bad_tempo in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut transport: clap_event_transport = std::mem::zeroed();
            transport.header = clap_event_header {
                size: std::mem::size_of::<clap_event_transport>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_TRANSPORT,
                flags: 0,
            };
            transport.flags = CLAP_TRANSPORT_HAS_TEMPO;
            transport.tempo = bad_tempo;

            let mut in_l = [0.25f32; 128];
            let mut in_r = [-0.25f32; 128];
            let mut out_l = [0.0f32; 128];
            let mut out_r = [0.0f32; 128];
            let mut in_ch = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
            let mut out_ch = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
            let input = clap_audio_buffer { data32: in_ch.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
            let mut output = clap_audio_buffer { data32: out_ch.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
            let ins = clap_input_events { ctx: null_mut(), size: Some(in_size), get: Some(in_get) };
            let outs = clap_output_events { ctx: null_mut(), try_push: Some(out_push) };
            let proc = clap_process {
                steady_time: -1,
                frames_count: 128,
                transport: &transport,
                audio_inputs: &input,
                audio_outputs: &mut output,
                audio_inputs_count: 1,
                audio_outputs_count: 1,
                in_events: &ins,
                out_events: &outs,
            };
            ((*p).process.unwrap())(p, &proc);
            assert!(out_l.iter().chain(&out_r).all(|x| x.is_finite()), "non-finite output for tempo={bad_tempo}");
        }

        let _ = null::<c_void>();
        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}
