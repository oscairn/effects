// SPDX-License-Identifier: AGPL-3.0-or-later
//! The vocoder as a host sees it: its two input ports (oscairn/oscairn#830), what they carry, and what it does when the
//! host connects only the first, gives the second one channel, or gives it no memory.
use oscairn_effects::{clap_entry, model_by_id};
use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_plugin::clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::audio_ports::{
    clap_audio_port_info, clap_plugin_audio_ports, CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO,
};
use oscairn_plugin::clap_sys::process::clap_process;
use oscairn_plugin::testing::Harness;
use std::f64::consts::PI;
use std::ffi::CStr;
use std::ptr::{null, null_mut};

const RATE: f64 = 48000.0;
const MODELS: [&str; 2] = ["org.oscairn.vocoder.oscairn-vocoder", "org.oscairn.vocoder.yamaha-vocoder"];

/// The plugin playing `model`, with parameters set by id.
fn vocoder(model: &str, set: &[(u32, f64)]) -> Harness {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.effects.vocoder", RATE, 4096).unwrap();
    assert!(model_by_id("org.oscairn.effects.vocoder", model).is_some());
    let mut state = h.save().unwrap();
    // The state's body, after its length: the magic, the Type, then the model's id after its length.
    let at = state.windows(4).position(|w| w == b"MDL2").unwrap();
    state.truncate(at + 8);
    state.extend((model.len() as u16).to_le_bytes());
    state.extend(model.as_bytes());
    state.extend([0, 0]);
    let body = (state.len() - at) as u32;
    state[at - 4..at].copy_from_slice(&body.to_le_bytes());
    assert!(h.load(&state), "{model}");
    let events: Vec<_> = set.iter().map(|&(id, value)| oscairn_plugin::testing::Send::Param { time: 0, id, value }).collect();
    let (mut i, mut o) = (vec![vec![0.0; 16]; 2], vec![vec![0.0; 16]; 2]);
    h.process(&mut i, &mut o, &events);
    h
}

/// One block with `ports` as the input ports; a channel of None is a null pointer.
fn block(h: &Harness, ports: &[Vec<Option<Vec<f32>>>], frames: usize) -> [Vec<f32>; 2] {
    unsafe extern "C" fn size(_: *const clap_input_events) -> u32 {
        0
    }
    unsafe extern "C" fn get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
        null()
    }
    unsafe extern "C" fn push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
        true
    }
    let buffer = |channels: &mut Vec<*mut f32>| clap_audio_buffer {
        data32: channels.as_mut_ptr(),
        data64: null_mut(),
        channel_count: channels.len() as u32,
        latency: 0,
        constant_mask: 0,
    };
    let mut channels: Vec<Vec<*mut f32>> = ports.iter().map(|p| p.iter().map(|c| c.as_ref().map_or(null_mut(), |c| c.as_ptr().cast_mut())).collect()).collect();
    let inputs: Vec<_> = channels.iter_mut().map(buffer).collect();
    let mut out = [vec![f32::NAN; frames], vec![f32::NAN; frames]];
    let mut out_channels: Vec<*mut f32> = out.iter_mut().map(|c| c.as_mut_ptr()).collect();
    let mut output = buffer(&mut out_channels);
    let in_events = clap_input_events { ctx: null_mut(), size: Some(size), get: Some(get) };
    let out_events = clap_output_events { ctx: null_mut(), try_push: Some(push) };
    let process = clap_process {
        steady_time: -1,
        frames_count: frames as u32,
        transport: null(),
        audio_inputs: inputs.as_ptr(),
        audio_outputs: &mut output,
        audio_inputs_count: inputs.len() as u32,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: &out_events,
    };
    // SAFETY: an active, processing plugin; every pointer lives through the call.
    let status = unsafe { (h.plugin().process.unwrap())(h.plugin(), &process) };
    assert_ne!(status, 0, "CLAP_PROCESS_ERROR");
    out
}

/// A second of sound: `carrier` on port 0, `modulator` as the channels of port 1 (no port for no channels).
fn render(h: &Harness, frames: usize, carrier: &dyn Fn(usize) -> f32, modulator: &[Option<&dyn Fn(usize) -> f32>]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for at in (0..RATE as usize).step_by(frames) {
        let played = |f: &dyn Fn(usize) -> f32| (at..at + frames).map(f).collect::<Vec<f32>>();
        let mut ports = vec![vec![Some(played(carrier)); 2]];
        if !modulator.is_empty() {
            ports.push(modulator.iter().map(|m| m.map(played)).collect());
        }
        for (all, new) in out.iter_mut().zip(block(h, &ports, frames)) {
            all.extend(new);
        }
    }
    out
}

fn saw(i: usize) -> f32 {
    0.4 * ((i as f64 * 110.0 / RATE).fract() * 2.0 - 1.0) as f32
}
/// Two formants.
fn ah(i: usize) -> f32 {
    let t = 2.0 * PI * i as f64 / RATE;
    (0.2 * (770.0 * t).sin() + 0.2 * (1100.0 * t).sin()) as f32
}
fn ee(i: usize) -> f32 {
    let t = 2.0 * PI * i as f64 / RATE;
    (0.2 * (330.0 * t).sin() + 0.2 * (2530.0 * t).sin()) as f32
}

/// The level of the harmonic at `hz` in the second half.
fn level_db(x: &[f32], hz: f64) -> f64 {
    let half = &x[x.len() - 24000..];
    let (mut c, mut s) = (0.0, 0.0);
    for (i, &v) in half.iter().enumerate() {
        let w = 2.0 * PI * hz * i as f64 / RATE;
        c += v as f64 * w.cos();
        s += v as f64 * w.sin();
    }
    20.0 * (c.hypot(s) / 12000.0 + 1e-12).log10()
}

#[test]
fn the_ports_are_a_main_carrier_and_a_modulator() {
    let h = Harness::new(&clap_entry, c"org.oscairn.effects.vocoder", RATE, 4096).unwrap();
    // SAFETY: CLAP_EXT_AUDIO_PORTS is a clap_plugin_audio_ports table.
    let ports = unsafe { h.extension::<clap_plugin_audio_ports>(CLAP_EXT_AUDIO_PORTS.to_bytes_with_nul()) }.unwrap();
    let info = |index: u32, input: bool| {
        // SAFETY: a plain C struct, filled by the plugin on the main thread.
        let mut info: clap_audio_port_info = unsafe { std::mem::zeroed() };
        assert!(unsafe { ports.get.unwrap()(h.plugin(), index, input, &mut info) });
        // SAFETY: the plugin wrote a terminated name and a static port type.
        let (name, kind) = unsafe { (CStr::from_ptr(info.name.as_ptr()).to_owned(), CStr::from_ptr(info.port_type)) };
        assert_eq!(kind, CLAP_PORT_STEREO);
        (name.into_string().unwrap(), info.flags, info.channel_count)
    };
    // SAFETY: as above.
    assert_eq!(unsafe { (ports.count.unwrap()(h.plugin(), true), ports.count.unwrap()(h.plugin(), false)) }, (2, 1));
    assert_eq!(info(0, true), ("Carrier".into(), CLAP_AUDIO_PORT_IS_MAIN, 2));
    assert_eq!(info(1, true), ("Modulator".into(), 0, 2));
    let (_, flags, channels) = info(0, false);
    assert_eq!((flags, channels), (CLAP_AUDIO_PORT_IS_MAIN, 2));
}

/// The carrier's harmonics come out where the modulator has its formants, at any block size.
#[test]
fn the_carrier_speaks_the_modulators_formants() {
    for model in MODELS {
        let mut sizes = Vec::new();
        for frames in [64, 1000, 4096] {
            let say = |m: &dyn Fn(usize) -> f32| render(&vocoder(model, &[]), frames, &saw, &[Some(m), Some(m)])[0][..47000].to_vec();
            let (a, e) = (say(&ah), say(&ee));
            for hz in [770.0, 1100.0] {
                assert!(level_db(&a, hz) > level_db(&e, hz) + 15.0, "{model}: {hz} Hz in ah {}, in ee {}", level_db(&a, hz), level_db(&e, hz));
            }
            for hz in [330.0, 2530.0] {
                assert!(level_db(&e, hz) > level_db(&a, hz) + 15.0, "{model}: {hz} Hz in ee {}, in ah {}", level_db(&e, hz), level_db(&a, hz));
            }
            assert!(level_db(&a, 770.0) > -50.0, "{model}: too quiet to hear");
            sizes.push(a);
        }
        assert!(sizes[0] == sizes[1] && sizes[0] == sizes[2], "{model}: the block size changes the sound");
    }
}

/// No second port, a second port with no channels or null ones, and a silent one are the same: dry carrier at the
/// default 50/50 Mix, silence when all is wet, and the full dry carrier at the dry end of Mix.
#[test]
fn a_host_without_a_modulator_gets_silence_or_the_dry_carrier() {
    let silence = |_: usize| 0.0f32;
    for model in MODELS {
        for modulator in [&[][..], &[None, None], &[Some(&silence as &dyn Fn(usize) -> f32), Some(&silence)]] {
            let default_mix = render(&vocoder(model, &[]), 480, &saw, modulator);
            assert!(default_mix[0][24000..48000].iter().any(|x| x.abs() > 0.05), "{model}: default Mix should pass dry carrier");
            let wet = render(&vocoder(model, &[(263, 63.0)]), 480, &saw, modulator);
            // From half way, when Mix has moved; the plugin is 16 frames late.
            assert!((24000..48000).all(|i| wet[0][i].abs() < 1e-6 && wet[1][i].abs() < 1e-6), "{model}: not silent");
            let dry = render(&vocoder(model, &[(263, -63.0)]), 480, &saw, modulator);
            assert!((24000..48000).all(|i| (dry[0][i] - saw(i - 16)).abs() < 1e-5 && dry[0][i] == dry[1][i]), "{model}: not dry");
        }
    }
}

#[test]
fn one_channel_of_modulator_is_both() {
    for model in MODELS {
        let one = render(&vocoder(model, &[]), 480, &saw, &[Some(&ah)]);
        let two = render(&vocoder(model, &[]), 480, &saw, &[Some(&ah), Some(&ah)]);
        assert!(one == two && one[0].iter().any(|x| x.abs() > 1e-3), "{model}");
    }
}
