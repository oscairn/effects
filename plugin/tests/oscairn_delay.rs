// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Delay keeps the C++ build's saved states: they load, read back, and survive the port's own save,
//! and exposes native effect contexts (`oscairn.effect-contexts/draft`) with up to 16 sibling contexts.
use oscairn_effects::clap_entry;
use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_plugin::clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::ext::state::{clap_plugin_state, CLAP_EXT_STATE};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::plugin::clap_plugin;
use oscairn_plugin::clap_sys::process::{clap_process, CLAP_PROCESS_CONTINUE};
use oscairn_plugin::clap_sys::stream::clap_istream;
use oscairn_plugin::sys::{oscairn_effect_resources, oscairn_plugin_effect_contexts, OSCAIRN_EXT_EFFECT_CONTEXTS};
use oscairn_plugin::testing::Harness;
use oscairn_plugin::CLAP_VERSION;
use std::ffi::{c_void, CStr};
use std::ptr::{null, null_mut};

unsafe extern "C" fn host_get_extension(_host: *const clap_host, _id: *const std::ffi::c_char) -> *const c_void {
    null()
}
unsafe extern "C" fn host_noop(_host: *const clap_host) {}

fn dummy_host() -> clap_host {
    clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"test".as_ptr(),
        vendor: c"Oscairn".as_ptr(),
        url: c"https://oscairn.org".as_ptr(),
        version: c"0.1.0".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_noop),
        request_process: Some(host_noop),
        request_callback: Some(host_noop),
    }
}

struct RawDelay {
    plugin: *const clap_plugin,
}

impl RawDelay {
    fn create_root(host: &clap_host) -> Self {
        unsafe {
            assert!((clap_entry.init.unwrap())(c"".as_ptr()));
            let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
            assert!(!factory.is_null());
            let plugin = ((*factory).create_plugin.unwrap())(factory, host, c"org.oscairn.delay".as_ptr());
            assert!(!plugin.is_null());
            assert!(((*plugin).init.unwrap())(plugin));
            RawDelay { plugin }
        }
    }

    fn effect_contexts(&self) -> &'static oscairn_plugin_effect_contexts {
        unsafe {
            let ext =
                ((*self.plugin).get_extension.unwrap())(self.plugin, OSCAIRN_EXT_EFFECT_CONTEXTS.as_ptr().cast()).cast::<oscairn_plugin_effect_contexts>();
            assert!(!ext.is_null(), "org.oscairn.delay must expose oscairn.effect-contexts/draft");
            &*ext
        }
    }

    fn create_child(&self, host: &clap_host) -> Option<Self> {
        let ext = self.effect_contexts();
        unsafe {
            let child = (ext.create.unwrap())(self.plugin, host);
            if child.is_null() {
                return None;
            }
            assert!(((*child).init.unwrap())(child));
            Some(RawDelay { plugin: child })
        }
    }

    fn resources(&self) -> Option<oscairn_effect_resources> {
        let ext = self.effect_contexts();
        let mut out = oscairn_effect_resources { shared_bytes: 0, context_bytes: 0, capacity: 0, prepared: 0, tail_active: false };
        unsafe { (ext.resources.unwrap())(self.plugin, &mut out).then_some(out) }
    }

    fn activate(&self, rate: f64, max_frames: u32) {
        unsafe {
            assert!(((*self.plugin).activate.unwrap())(self.plugin, rate, 1, max_frames));
            assert!(((*self.plugin).start_processing.unwrap())(self.plugin));
        }
    }

    fn reset(&self) {
        unsafe { ((*self.plugin).reset.unwrap())(self.plugin) }
    }

    fn load_state(&self, bytes: &[u8]) -> bool {
        struct SliceReader<'a> {
            bytes: &'a [u8],
            pos: usize,
        }
        unsafe extern "C" fn read(stream: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
            let r = &mut *((*stream).ctx.cast::<SliceReader>());
            let n = (size as usize).min(r.bytes.len() - r.pos);
            std::ptr::copy_nonoverlapping(r.bytes.as_ptr().add(r.pos), buf.cast::<u8>(), n);
            r.pos += n;
            n as i64
        }
        let mut reader = SliceReader { bytes, pos: 0 };
        let stream = clap_istream { ctx: (&mut reader as *mut SliceReader).cast(), read: Some(read) };
        unsafe {
            let ext = ((*self.plugin).get_extension.unwrap())(self.plugin, CLAP_EXT_STATE.as_ptr()).cast::<clap_plugin_state>();
            assert!(!ext.is_null());
            ((*ext).load.unwrap())(self.plugin, &stream)
        }
    }

    fn param_value(&self, id: u32) -> f64 {
        let mut v = f64::NAN;
        unsafe {
            let ext = ((*self.plugin).get_extension.unwrap())(self.plugin, CLAP_EXT_PARAMS.as_ptr()).cast::<clap_plugin_params>();
            assert!(!ext.is_null());
            assert!(((*ext).get_value.unwrap())(self.plugin, id, &mut v));
        }
        v
    }

    fn process(&self, in_l: &[f32], in_r: &[f32], out_l: &mut [f32], out_r: &mut [f32]) {
        unsafe extern "C" fn in_size(_: *const clap_input_events) -> u32 {
            0
        }
        unsafe extern "C" fn in_get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
            null()
        }
        unsafe extern "C" fn out_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
            true
        }
        let mut in_ptrs = [in_l.as_ptr().cast_mut(), in_r.as_ptr().cast_mut()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let mut in_buf = clap_audio_buffer { data32: in_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let mut out_buf = clap_audio_buffer { data32: out_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let in_events = clap_input_events { ctx: null_mut(), size: Some(in_size), get: Some(in_get) };
        let out_events = clap_output_events { ctx: null_mut(), try_push: Some(out_push) };
        let proc = clap_process {
            steady_time: -1,
            frames_count: in_l.len() as u32,
            transport: null(),
            audio_inputs: &mut in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_events,
            out_events: &out_events,
        };
        unsafe {
            assert_eq!(((*self.plugin).process.unwrap())(self.plugin, &proc), CLAP_PROCESS_CONTINUE);
        }
    }
}

impl Drop for RawDelay {
    fn drop(&mut self) {
        unsafe {
            ((*self.plugin).destroy.unwrap())(self.plugin);
        }
    }
}

#[test]
fn opens_the_cpp_builds_state_and_refuses_values_out_of_range() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.delay", 48000.0, 512).unwrap();
    assert!(h.load(b"oscairn-delay-1 0.5 0.80000000000000004 0.59999999999999998\n"));
    let values = oscairn_plugin::read_state(&h.save().unwrap()).unwrap().unwrap().values;
    assert_eq!(values, vec![(1, 0.5), (2, 0.8), (3, 0.6)]);
    assert!(!h.load(b"oscairn-delay-1 0.5 0.99 0.6\n")); // feedback above 0.95
    assert!(!h.load(b"oscairn-delay-1 0.5 0.8\n"));
    // A refused state leaves the values as they were.
    let after = oscairn_plugin::read_state(&h.save().unwrap()).unwrap().unwrap().values;
    assert_eq!(after, values);
}

#[test]
fn echoes_cross_sides_at_the_tempo() {
    let mut h = Harness::new(&clap_entry, c"org.oscairn.delay", 48000.0, 512).unwrap();
    assert!(h.load(b"oscairn-delay-1 0.5 0.5 1\n")); // half a beat at 120 BPM: 12,000 frames
    let mut out = vec![vec![0.0; 500]; 2];
    let mut left = Vec::new();
    let mut right = Vec::new();
    for b in 0..60 {
        let mut input = vec![vec![0.0; 500]; 2];
        if b == 0 {
            input[0][0] = 1.0;
        }
        h.process(&mut input, &mut out, &[]);
        left.extend_from_slice(&out[0]);
        right.extend_from_slice(&out[1]);
    }
    assert_eq!(left[0], 1.0); // the dry impulse
    assert_eq!((left[12000], right[12000]), (0.5, 0.0)); // the left line holds half the mono sum
    assert_eq!((left[24000], right[24000]), (0.0, 0.25)); // and crosses to the right
}

#[test]
fn effect_contexts_share_engine_with_independent_state_audio_and_capacity() {
    let host = dummy_host();
    let root = RawDelay::create_root(&host);

    // Before activate, no engine exists yet.
    assert!(root.resources().is_none());
    assert!(root.create_child(&host).is_none());

    root.activate(48000.0, 512);
    let r0 = root.resources().unwrap();
    assert_eq!(r0.capacity, 16);
    assert_eq!(r0.prepared, 1);
    assert!(r0.shared_bytes > 0);
    assert!(r0.context_bytes >= 2 * (96_001 * 4));
    assert!(!r0.tail_active);

    // Child shares engine; unactivated child has no ring buffer allocated yet.
    let child = root.create_child(&host).expect("child context");
    let rc_unprepared = child.resources().unwrap();
    assert_eq!(rc_unprepared.prepared, 2);
    assert_eq!(root.resources().unwrap().prepared, 2);
    assert!(rc_unprepared.context_bytes < r0.context_bytes);
    assert!(!rc_unprepared.tail_active);

    child.activate(48000.0, 512);
    let rc = child.resources().unwrap();
    assert_eq!(rc.context_bytes, r0.context_bytes);
    assert_eq!(rc.shared_bytes, r0.shared_bytes);

    // Independent parameters and audio between parent (0.25 beats = 6000 frames) and child (0.5 beats = 12000 frames).
    assert!(root.load_state(b"oscairn-delay-1 0.25 0.5 1.0\n"));
    assert!(child.load_state(b"oscairn-delay-1 0.5 0.25 1.0\n"));
    assert_eq!(root.param_value(1), 0.25);
    assert_eq!(child.param_value(1), 0.5);

    let mut root_l = Vec::new();
    let mut child_l = Vec::new();
    for b in 0..30 {
        let mut in_l = [0.0f32; 500];
        let in_r = [0.0f32; 500];
        if b == 0 {
            in_l[0] = 1.0;
        }
        let mut out_l = [0.0f32; 500];
        let mut out_r = [0.0f32; 500];
        root.process(&in_l, &in_r, &mut out_l, &mut out_r);
        root_l.extend_from_slice(&out_l);

        // Child receives silence on block 0..30 except an impulse on block 0 too, with different timing & feedback.
        child.process(&in_l, &in_r, &mut out_l, &mut out_r);
        child_l.extend_from_slice(&out_l);
    }
    assert_eq!(root_l[6000], 0.5);
    assert_eq!(root_l[12000], 0.0);
    assert_eq!(child_l[6000], 0.0);
    assert_eq!(child_l[12000], 0.5);

    // Tail is active on both, and reset clears only the reset context's tail.
    assert!(root.resources().unwrap().tail_active);
    assert!(child.resources().unwrap().tail_active);
    root.reset();
    assert!(!root.resources().unwrap().tail_active);
    assert!(child.resources().unwrap().tail_active);

    // Fill capacity to 16 (already have root + child = 2, add 14 more).
    let mut extras: Vec<RawDelay> = (0..14).map(|_| root.create_child(&host).expect("within capacity")).collect();
    assert_eq!(root.resources().unwrap().prepared, 16);
    assert!(root.create_child(&host).is_none(), "17th context must fail");
    assert_eq!(root.resources().unwrap().prepared, 16);

    // Dropping one frees a slot; destroying root keeps children alive and working.
    extras.pop();
    assert_eq!(root.resources().unwrap().prepared, 15);
    let replacement = root.create_child(&host).expect("slot freed");
    assert_eq!(root.resources().unwrap().prepared, 16);
    drop(replacement);
    drop(extras);
    assert_eq!(root.resources().unwrap().prepared, 2);

    // Destroy the originating context; child retains engine and continues processing.
    drop(root);
    assert_eq!(child.resources().unwrap().prepared, 1);
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    child.process(&[0.0; 64], &[0.0; 64], &mut out_l, &mut out_r);
    assert!(CStr::from_bytes_with_nul(OSCAIRN_EXT_EFFECT_CONTEXTS).is_ok());
}
