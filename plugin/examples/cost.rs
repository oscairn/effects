// SPDX-License-Identifier: AGPL-3.0-or-later
//! The per-block cost of one plugin mode, for counting instructions on the device's CPU class (tests/cost-a53.sh).
//! The Rust counterpart of the C++ build's OscairnEffectsCost tool, with the same arguments and signals:
//!
//!   cost <plugin-id> <rate> <blocks> <signal|mono|low|full|silence> ["Module/Name=value" ...]
//!
//! Activates the plugin at <rate> with 128-frame blocks, runs one second to warm up, then <blocks> blocks inside
//! `cost_run`, which callgrind (`--toggle-collect=*cost_run*`) counts alone. The signal is deterministic noise (low:
//! 1/64 of it, full: four times it; mono: the same in both channels, where signal has the right one inverted, which
//! an effect that sums its inputs turns into silence); silence is zeros, after the warm-up's tail has ended.
use oscairn_effects::clap_entry;
use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_plugin::clap_sys::events::{clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::process::clap_process;
use oscairn_plugin::testing::{Harness, Send};
use std::ffi::{c_char, CStr, CString};
use std::path::Path;

const FRAMES: usize = 128;

struct Host {
    h: Harness,
    l: Vec<f32>,
    r: Vec<f32>,
    ol: Vec<f32>,
    or: Vec<f32>,
    seed: u32,
    gain: f64,
    mono: bool,
}

unsafe extern "C" fn no_events(_: *const clap_input_events) -> u32 {
    0
}
unsafe extern "C" fn no_event(_: *const clap_input_events, _: u32) -> *const oscairn_plugin::clap_sys::events::clap_event_header {
    std::ptr::null()
}
unsafe extern "C" fn drop_event(_: *const clap_output_events, _: *const oscairn_plugin::clap_sys::events::clap_event_header) -> bool {
    true
}

impl Host {
    fn block(&mut self) {
        for i in 0..FRAMES {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            self.l[i] = if self.gain != 0.0 { ((f64::from(self.seed) / 4294967296.0 - 0.5) * self.gain) as f32 } else { 0.0 };
            self.r[i] = if self.mono { self.l[i] } else { -self.l[i] };
        }
        let mut ins = [self.l.as_mut_ptr(), self.r.as_mut_ptr()];
        let mut outs = [self.ol.as_mut_ptr(), self.or.as_mut_ptr()];
        let ib = clap_audio_buffer { data32: ins.as_mut_ptr(), data64: std::ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let mut ob = clap_audio_buffer { data32: outs.as_mut_ptr(), data64: std::ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let in_events = clap_input_events { ctx: std::ptr::null_mut(), size: Some(no_events), get: Some(no_event) };
        let out_events = clap_output_events { ctx: std::ptr::null_mut(), try_push: Some(drop_event) };
        let process = clap_process {
            steady_time: -1,
            frames_count: FRAMES as u32,
            transport: std::ptr::null(),
            audio_inputs: &ib,
            audio_outputs: &mut ob,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_events,
            out_events: &out_events,
        };
        let p = self.h.plugin();
        // SAFETY: an active, processing plugin; every pointer lives through the call.
        unsafe { (p.process.expect("process"))(p, &process) };
    }
}

/// The measured region: `blocks` process calls of 128 frames.
#[inline(never)]
fn cost_run(h: &mut Host, blocks: usize) {
    for _ in 0..blocks {
        h.block();
    }
}

fn text(chars: &[c_char]) -> String {
    // SAFETY: CLAP's strings are NUL-terminated within their arrays.
    unsafe { CStr::from_ptr(chars.as_ptr()) }.to_string_lossy().into_owned()
}

/// Every parameter as (id, "Module/Name", or "Name" without a module).
fn params(h: &Harness) -> Vec<(u32, String)> {
    // SAFETY: CLAP_EXT_PARAMS's table is a clap_plugin_params.
    let p = unsafe { h.extension::<clap_plugin_params>(CLAP_EXT_PARAMS.to_bytes_with_nul()) }.expect("no clap.params");
    // SAFETY: the plugin's own table, called as CLAP says, on the main thread.
    let n = unsafe { p.count.unwrap()(h.plugin()) };
    (0..n)
        .map(|i| {
            // SAFETY: zeroed is a valid clap_param_info, which the plugin fills.
            let mut info: clap_param_info = unsafe { std::mem::zeroed() };
            // SAFETY: as above.
            assert!(unsafe { p.get_info.unwrap()(h.plugin(), i, &mut info) });
            let (module, name) = (text(&info.module), text(&info.name));
            let full = if module.is_empty() { name } else { format!("{module}/{name}") };
            (info.id, full)
        })
        .collect()
}

/// Stages the shipped rotary models beside a dummy plugin path, as the rotary tests do.
fn stage_models() {
    let dir = std::env::temp_dir().join(format!("oscairn-cost-{}", std::process::id()));
    let models = dir.join("Oscairn Rotary").join("Models");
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
    let path = CString::new(dir.join("oscairn-effects.clap").to_str().unwrap()).unwrap();
    // SAFETY: the entry's init, called as CLAP orders it, with a NUL-terminated path.
    assert!(unsafe { clap_entry.init.unwrap()(path.as_ptr()) });
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 5 {
        eprintln!("usage: {} <plugin-id> <rate> <blocks> <signal|mono|low|full|silence> [\"Module/Name=value\" ...]", a[0]);
        std::process::exit(2);
    }
    let rate: f64 = a[2].parse().unwrap();
    let blocks: usize = a[3].parse().unwrap();
    if a[1] == "org.oscairn.rotary" {
        stage_models();
    }
    let mut h = Harness::new(&clap_entry, &CString::new(a[1].as_str()).unwrap(), rate, FRAMES as u32).unwrap();
    let mut sends = Vec::new();
    for arg in &a[5..] {
        let (key, value) = arg.rsplit_once('=').expect("Module/Name=value");
        let all = params(&h);
        let ids: Vec<u32> = all.iter().filter(|(_, name)| name == key).map(|(id, _)| *id).collect();
        assert!(!ids.is_empty(), "unknown parameter {key}; the plugin has {:?}", all.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>());
        sends.extend(ids.into_iter().map(|id| Send::Param { time: 0, id, value: value.parse().unwrap() }));
    }
    h.process(&mut vec![vec![0.0; FRAMES]; 2], &mut vec![vec![0.0; FRAMES]; 2], &sends);
    h.main_thread(); // a mode change rebuilds the kernel in the host's main-thread callback
    let gain = match a[4].as_str() {
        "low" => 0.5 / 64.0,
        "full" => 2.0,
        _ => 0.5,
    };
    let mut host = Host { h, l: vec![0.0; FRAMES], r: vec![0.0; FRAMES], ol: vec![0.0; FRAMES], or: vec![0.0; FRAMES], seed: 1, gain, mono: a[4] == "mono" };
    let warm = (rate / FRAMES as f64).ceil() as usize;
    (0..warm).for_each(|_| host.block());
    if a[4] == "silence" {
        host.gain = 0.0;
        (0..30 * warm).for_each(|_| host.block()); // let the tail end first
    }
    // Callgrind counts only inside the measured calls, and they are the last thing the process does.
    cost_run(&mut host, blocks);
    // Where a parameter should change the sound, this tells whether it did.
    eprintln!("last block: sum |out| {:.6}", host.ol.iter().chain(&host.or).map(|x| f64::from(x.abs())).sum::<f64>());
}
