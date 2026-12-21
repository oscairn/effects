// SPDX-License-Identifier: AGPL-3.0-or-later
//! Slice 3 (all 8 `Types/org.oscairn.effects/*.json` manifests) and Slice 6 (`org.oscairn.effects.reverb` on
//! `oscairn.item-choice/draft-1` + `oscairn.assets/draft-5` + compiled kernel bridge, lock-free zero-allocation
//! audio thread, missing-model fallback + warning, and bit-identical rendering of `tests/states/org.oscairn.effects.reverb/`).
use oscairn_effects::reverb_model::{self, FORMAT as REVERB_MODEL_FORMAT, REVERB_MODEL_PICKER_ID};
use oscairn_effects::rotary_model::{OscairnItem, OSCAIRN_EXT_ASSETS_DRAFT_5};
use oscairn_effects::{
    clap_entry, decode_state_model_body, model_by_id, OscairnPluginItemChoice, MODE_PARAM_ID, OSCAIRN_EXT_ITEM_CHOICE, STATE_MODEL_MAGIC, TYPE_PARAM_ID,
};
use oscairn_plugin::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_plugin::clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::log::{clap_host_log, clap_log_severity, CLAP_EXT_LOG, CLAP_LOG_WARNING};
use oscairn_plugin::clap_sys::ext::params::{clap_host_params, clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::ext::state::{clap_host_state, clap_plugin_state, CLAP_EXT_STATE};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::plugin::clap_plugin;
use oscairn_plugin::clap_sys::process::clap_process;
use oscairn_plugin::clap_sys::stream::{clap_istream, clap_ostream};
use oscairn_plugin::testing::Harness;
use oscairn_plugin::CLAP_VERSION;
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Counting allocator used to prove `process()` allocates zero bytes on the audio thread (including the block
/// that swaps in a model published by `set_item`). Scoped to the current thread so parallel tests do not interfere.
struct CountingAlloc;
thread_local! {
    static COUNT_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static THREAD_ALLOCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_THIS_THREAD.try_with(std::cell::Cell::get).unwrap_or(false) {
            let _ = THREAD_ALLOCS.try_with(|c| c.set(c.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT_THIS_THREAD.try_with(std::cell::Cell::get).unwrap_or(false) {
            let _ = THREAD_ALLOCS.try_with(|c| c.set(c.get() + 1));
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// Mirrors the 6-field `oscairn_host_assets_t` layout of `assets.h`.
#[repr(C)]
struct MockHostAssetsDraft5 {
    resolve: *const c_void,
    library_root: *const c_void,
    create: *const c_void,
    resolve_sample: *const c_void,
    item_count: Option<unsafe extern "C" fn(*const clap_host, *const c_char, u32) -> u32>,
    item_get: Option<unsafe extern "C" fn(*const clap_host, u32, *mut OscairnItem) -> bool>,
}

unsafe impl Sync for MockHostAssetsDraft5 {}

#[derive(Clone)]
struct MockItem {
    id: String,
    name: String,
    sha256: String,
    path: String,
    version: u32,
}

struct MockHostState {
    items: Vec<MockItem>,
    logs: Mutex<Vec<(clap_log_severity, String)>>,
    dirty_count: AtomicUsize,
    rescan_count: AtomicUsize,
    callback_count: AtomicUsize,
}

unsafe fn copy_c_str(dst: &mut [c_char], s: &str) {
    let n = s.len().min(dst.len() - 1);
    for (i, &b) in s.as_bytes()[..n].iter().enumerate() {
        dst[i] = b as c_char;
    }
    dst[n] = 0;
}

unsafe extern "C" fn mock_item_count(host: *const clap_host, ty: *const c_char, max_version: u32) -> u32 {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    let ty = unsafe { CStr::from_ptr(ty) }.to_str().unwrap_or("");
    if ty != REVERB_MODEL_FORMAT {
        return 0;
    }
    state.items.iter().filter(|i| max_version == 0 || i.version <= max_version).count() as u32
}

unsafe extern "C" fn mock_item_get(host: *const clap_host, index: u32, out: *mut OscairnItem) -> bool {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    let Some(item) = state.items.get(index as usize) else { return false };
    let out = unsafe { &mut *out };
    unsafe {
        copy_c_str(&mut out.type_, REVERB_MODEL_FORMAT);
        copy_c_str(&mut out.id, &item.id);
        copy_c_str(&mut out.name, &item.name);
        copy_c_str(&mut out.sha256, &item.sha256);
        copy_c_str(&mut out.library, "org.oscairn.effects.yamaha");
        copy_c_str(&mut out.path, &item.path);
    }
    out.version = item.version;
    true
}

unsafe extern "C" fn mock_log(host: *const clap_host, severity: clap_log_severity, msg: *const c_char) {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    let s = unsafe { CStr::from_ptr(msg) }.to_string_lossy().into_owned();
    state.logs.lock().unwrap().push((severity, s));
}

unsafe extern "C" fn mock_mark_dirty(host: *const clap_host) {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    state.dirty_count.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn mock_rescan(host: *const clap_host, _flags: u32) {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    state.rescan_count.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn mock_request_callback(host: *const clap_host) {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    state.callback_count.fetch_add(1, Ordering::Relaxed);
}

static MOCK_ASSETS_DRAFT5: MockHostAssetsDraft5 = MockHostAssetsDraft5 {
    resolve: null(),
    library_root: null(),
    create: null(),
    resolve_sample: null(),
    item_count: Some(mock_item_count),
    item_get: Some(mock_item_get),
};
static MOCK_HOST_LOG: clap_host_log = clap_host_log { log: Some(mock_log) };
static MOCK_HOST_STATE: clap_host_state = clap_host_state { mark_dirty: Some(mock_mark_dirty) };
static MOCK_HOST_PARAMS: clap_host_params = clap_host_params { rescan: Some(mock_rescan), clear: None, request_flush: None };

unsafe extern "C" fn mock_get_extension(_host: *const clap_host, id: *const c_char) -> *const c_void {
    let cid = unsafe { CStr::from_ptr(id) };
    if cid == OSCAIRN_EXT_ASSETS_DRAFT_5 {
        return std::ptr::from_ref(&MOCK_ASSETS_DRAFT5).cast();
    }
    if cid == CLAP_EXT_LOG {
        return std::ptr::from_ref(&MOCK_HOST_LOG).cast();
    }
    if cid == CLAP_EXT_STATE {
        return std::ptr::from_ref(&MOCK_HOST_STATE).cast();
    }
    if cid == CLAP_EXT_PARAMS {
        return std::ptr::from_ref(&MOCK_HOST_PARAMS).cast();
    }
    null()
}

struct Draft5ReverbHost {
    state: Box<MockHostState>,
    host: Box<clap_host>,
    plugin: *const clap_plugin,
}

impl Draft5ReverbHost {
    fn new(items: Vec<MockItem>) -> Self {
        let state = Box::new(MockHostState {
            items,
            logs: Mutex::new(Vec::new()),
            dirty_count: AtomicUsize::new(0),
            rescan_count: AtomicUsize::new(0),
            callback_count: AtomicUsize::new(0),
        });
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::from_ref(&*state).cast_mut().cast(),
            name: c"reverb-draft5-test".as_ptr(),
            vendor: c"Oscairn".as_ptr(),
            url: c"https://oscairn.org".as_ptr(),
            version: c"1.0.0".as_ptr(),
            get_extension: Some(mock_get_extension),
            request_restart: None,
            request_process: None,
            request_callback: Some(mock_request_callback),
        });
        unsafe {
            assert!(clap_entry.init.unwrap()(c"".as_ptr()));
            let factory = clap_entry.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
            let plugin = (*factory).create_plugin.unwrap()(factory, std::ptr::from_ref(&*host), c"org.oscairn.effects.reverb".as_ptr());
            assert!(!plugin.is_null());
            assert!((*plugin).init.unwrap()(plugin));
            assert!((*plugin).activate.unwrap()(plugin, 48000.0, 1, 4096));
            assert!((*plugin).start_processing.unwrap()(plugin));
            Self { state, host, plugin }
        }
    }

    fn item_choice(&self) -> &OscairnPluginItemChoice {
        unsafe {
            let p = (*self.plugin).get_extension.unwrap()(self.plugin, OSCAIRN_EXT_ITEM_CHOICE.as_ptr()).cast::<OscairnPluginItemChoice>();
            assert!(!p.is_null(), "reverb must expose oscairn.item-choice/draft-1");
            &*p
        }
    }

    fn params(&self) -> &clap_plugin_params {
        unsafe {
            let p = (*self.plugin).get_extension.unwrap()(self.plugin, CLAP_EXT_PARAMS.as_ptr()).cast::<clap_plugin_params>();
            assert!(!p.is_null());
            &*p
        }
    }

    fn param_value(&self, id: u32) -> f64 {
        let mut v = f64::NAN;
        assert!(unsafe { self.params().get_value.unwrap()(self.plugin, id, &mut v) });
        v
    }

    fn set_item(&self, item: Option<&OscairnItem>) -> Result<(), String> {
        let mut msg = [0 as c_char; 256];
        let picker = CString::new(REVERB_MODEL_PICKER_ID).unwrap();
        let ty = CString::new(REVERB_MODEL_FORMAT).unwrap();
        let ptr = item.map_or(null(), std::ptr::from_ref);
        let ok = unsafe { self.item_choice().set_item.unwrap()(self.plugin, picker.as_ptr(), ty.as_ptr(), ptr, msg.as_mut_ptr(), msg.len() as u32) };
        if ok {
            Ok(())
        } else {
            Err(unsafe { CStr::from_ptr(msg.as_ptr()) }.to_string_lossy().into_owned())
        }
    }

    fn get_item(&self) -> Option<(String, String)> {
        let mut id = [0 as c_char; 65];
        let mut sha = [0 as c_char; 65];
        let picker = CString::new(REVERB_MODEL_PICKER_ID).unwrap();
        let ok = unsafe { self.item_choice().get_item.unwrap()(self.plugin, picker.as_ptr(), id.as_mut_ptr(), sha.as_mut_ptr()) };
        if ok {
            Some((
                unsafe { CStr::from_ptr(id.as_ptr()) }.to_string_lossy().into_owned(),
                unsafe { CStr::from_ptr(sha.as_ptr()) }.to_string_lossy().into_owned(),
            ))
        } else {
            None
        }
    }

    fn save(&self) -> Vec<u8> {
        let buf: Vec<u8> = Vec::new();
        unsafe extern "C" fn write_fn(s: *const clap_ostream, data: *const c_void, size: u64) -> i64 {
            let v = unsafe { &mut *((*s).ctx as *mut Vec<u8>) };
            let slice = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            v.extend_from_slice(slice);
            size as i64
        }
        let stream = clap_ostream { ctx: std::ptr::from_ref(&buf).cast_mut().cast(), write: Some(write_fn) };
        unsafe {
            let st = (*self.plugin).get_extension.unwrap()(self.plugin, CLAP_EXT_STATE.as_ptr()).cast::<clap_plugin_state>();
            assert!((*st).save.unwrap()(self.plugin, &stream));
        }
        buf
    }

    fn load(&self, bytes: &[u8]) -> bool {
        struct Reader<'a> {
            data: &'a [u8],
            pos: usize,
        }
        let mut reader = Reader { data: bytes, pos: 0 };
        unsafe extern "C" fn read_fn(s: *const clap_istream, out: *mut c_void, size: u64) -> i64 {
            let r = unsafe { &mut *((*s).ctx as *mut Reader<'_>) };
            let rem = r.data.len().saturating_sub(r.pos);
            let n = (size as usize).min(rem);
            if n > 0 {
                unsafe { std::ptr::copy_nonoverlapping(r.data.as_ptr().add(r.pos), out.cast::<u8>(), n) };
                r.pos += n;
            }
            n as i64
        }
        let stream = clap_istream { ctx: std::ptr::from_mut(&mut reader).cast(), read: Some(read_fn) };
        unsafe {
            let st = (*self.plugin).get_extension.unwrap()(self.plugin, CLAP_EXT_STATE.as_ptr()).cast::<clap_plugin_state>();
            (*st).load.unwrap()(self.plugin, &stream)
        }
    }

    fn process_block(&self, in_l: &mut [f32], in_r: &mut [f32], out_l: &mut [f32], out_r: &mut [f32]) {
        assert_eq!(in_l.len(), in_r.len());
        assert_eq!(in_l.len(), out_l.len());
        assert_eq!(in_l.len(), out_r.len());
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let in_buf = clap_audio_buffer { data32: in_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let mut out_buf = clap_audio_buffer { data32: out_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        unsafe extern "C" fn empty_size(_: *const clap_input_events) -> u32 {
            0
        }
        unsafe extern "C" fn empty_get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
            null()
        }
        unsafe extern "C" fn empty_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
            true
        }
        let in_ev = clap_input_events { ctx: null_mut(), size: Some(empty_size), get: Some(empty_get) };
        let out_ev = clap_output_events { ctx: null_mut(), try_push: Some(empty_push) };
        let proc = clap_process {
            steady_time: -1,
            frames_count: in_l.len() as u32,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_ev,
            out_events: &out_ev,
        };
        unsafe {
            (*self.plugin).process.unwrap()(self.plugin, &proc);
        }
    }

    fn on_main_thread(&self) {
        unsafe {
            if let Some(f) = (*self.plugin).on_main_thread {
                f(self.plugin);
            }
        }
    }

    fn logs(&self) -> Vec<(clap_log_severity, String)> {
        self.state.logs.lock().unwrap().clone()
    }
}

impl Drop for Draft5ReverbHost {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = (*self.plugin).stop_processing {
                f(self.plugin);
            }
            if let Some(f) = (*self.plugin).deactivate {
                f(self.plugin);
            }
            if let Some(f) = (*self.plugin).destroy {
                f(self.plugin);
            }
        }
        let _ = &self.host;
    }
}

fn shipped_yamaha_reverb_items() -> Vec<MockItem> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Yamaha");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".oreverb-model")))
        .collect();
    entries.sort();
    entries
        .into_iter()
        .enumerate()
        .map(|(i, folder)| {
            let doc = folder.join("model.json").canonicalize().unwrap();
            let parsed = reverb_model::read(&doc).unwrap_or_else(|e| panic!("shipped item {}: {e}", doc.display()));
            MockItem { id: parsed.id, name: parsed.name, sha256: format!("{:064x}", i + 1), path: doc.to_string_lossy().into_owned(), version: 1 }
        })
        .collect()
}

fn make_oscairn_item(item: &MockItem) -> OscairnItem {
    let mut out: OscairnItem = unsafe { std::mem::zeroed() };
    unsafe {
        copy_c_str(&mut out.type_, REVERB_MODEL_FORMAT);
        copy_c_str(&mut out.id, &item.id);
        copy_c_str(&mut out.name, &item.name);
        copy_c_str(&mut out.sha256, &item.sha256);
        copy_c_str(&mut out.library, "org.oscairn.effects.yamaha");
        copy_c_str(&mut out.path, &item.path);
    }
    out.version = item.version;
    out
}

fn test_signal(n: usize) -> Vec<Vec<f32>> {
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut x: u32 = 12345;
    for i in 0..n.min(9600) {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        l[i] = 0.5 * (((x >> 8) as f32 / 16777216.0) * 2.0 - 1.0);
        r[i] = 0.4 * ((i as f64 * 0.031).sin() as f32) * (-(i as f32) / 4000.0).exp();
    }
    vec![l, r]
}

fn render_draft5(h: &Draft5ReverbHost, frames: usize) -> Vec<Vec<f32>> {
    let input = test_signal(frames);
    let mut out = vec![Vec::new(), Vec::new()];
    for at in (0..frames).step_by(37) {
        let k = 37.min(frames - at);
        let mut il = input[0][at..at + k].to_vec();
        let mut ir = input[1][at..at + k].to_vec();
        let mut ol = vec![0.0f32; k];
        let mut or = vec![0.0f32; k];
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        out[0].extend_from_slice(&ol);
        out[1].extend_from_slice(&or);
    }
    out
}

fn render_harness(h: &mut Harness, frames: usize) -> Vec<Vec<f32>> {
    let input = test_signal(frames);
    let mut out = vec![Vec::new(), Vec::new()];
    for at in (0..frames).step_by(37) {
        let k = 37.min(frames - at);
        let mut i: Vec<Vec<f32>> = input.iter().map(|c| c[at..at + k].to_vec()).collect();
        let mut o = vec![vec![0.0; k]; 2];
        h.process(&mut i, &mut o, &[]);
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
    }
    out
}

#[test]
fn slice3_all_eight_effect_types_are_valid_oscairn_type_v1_manifests() {
    let expected = [
        ("rotary-model.json", "org.oscairn.effects.rotary-model", ".orotary-model", "RotaryModels", false),
        ("reverb-model.json", "org.oscairn.effects.reverb-model", ".oreverb-model", "ReverbModels", true),
        ("delay-model.json", "org.oscairn.effects.delay-model", ".odelay-model", "DelayModels", true),
        ("eq-model.json", "org.oscairn.effects.eq-model", ".oeq-model", "EqModels", true),
        ("dynamics-model.json", "org.oscairn.effects.dynamics-model", ".odynamics-model", "DynamicsModels", true),
        ("tremolo-model.json", "org.oscairn.effects.tremolo-model", ".otremolo-model", "TremoloModels", true),
        ("chorus-model.json", "org.oscairn.effects.chorus-model", ".ochorus-model", "ChorusModels", true),
        ("amp-model.json", "org.oscairn.effects.amp-model", ".oamp-model", "AmpModels", true),
    ];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Types/org.oscairn.effects");
    let mut files: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".json")).collect();
    files.sort();
    assert_eq!(files.len(), 8, "expected all 8 effect model type manifests");

    for (file, id, suffix, folder, expects_type_field) in expected {
        assert!(suffix.len() >= 2 && suffix.len() <= 16, "{id}: suffix {suffix} exceeds 16 chars");
        let raw = std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let doc: Value = serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(doc["format"], "oscairn.type");
        assert_eq!(doc["version"], 1);
        assert_eq!(doc["id"], id);
        assert_eq!(doc["storage"], "managed");
        assert_eq!(doc["identity"], "id");
        assert_eq!(doc["folder"], folder);
        assert_eq!(doc["recognize"]["folder"], suffix);
        assert_eq!(doc["recognize"]["document"], "model.json");
        assert_eq!(doc["recognize"]["format"], id);
        let fields = doc["fields"].as_array().unwrap();
        if expects_type_field {
            assert!(fields.iter().any(|f| f["id"] == "type" && f["name"] == "Type" && f["facet"] == true), "{file}: expected type facet field");
        }
    }
}

#[test]
fn all_seven_yamaha_reverb_bridge_items_parse_and_match_registry() {
    let items = shipped_yamaha_reverb_items();
    assert_eq!(items.len(), 7, "expected 7 Yamaha reverb bridge items in Models-Yamaha/");
    for item in &items {
        let parsed = reverb_model::read(Path::new(&item.path)).unwrap();
        let entry = model_by_id("org.oscairn.effects.reverb", parsed.registry_model_id).unwrap();
        assert_eq!(parsed.id, entry.model_id);
        assert_eq!(parsed.effect_type, entry.effect_type);
        assert!(!entry.built_in);
        if parsed.id == "org.oscairn.reverb.yamaha-spx-stage" {
            // Q2b: Yamaha SPX Stage is a model under Hall (effect_type 0).
            assert_eq!(parsed.effect_type, 0);
        }
    }
}

#[test]
fn reverb_model_parser_refuses_malformed_and_unknown_documents() {
    let base = r#"{
        "format": "org.oscairn.effects.reverb-model",
        "version": 1,
        "info": { "id": "org.oscairn.reverb.yamaha-spx-hall", "name": "Yamaha SPX Hall", "fits": { "type": 0 } },
        "type": "Hall",
        "kernel": "tank-hall-b"
    }"#;
    assert!(reverb_model::parse(base, "ok").is_ok());

    let bad_cases = [
        base.replace("tank-hall-b", "nonexistent-kernel"),
        base.replace(r#""type": "Hall""#, r#""type": "Room""#), // kernel/type mismatch
        base.replace(r#""type": 0"#, r#""type": 1"#),           // fits.type mismatch
        base.replace(r#""version": 1"#, r#""version": 2"#),
        base.replace("org.oscairn.effects.reverb-model", "org.oscairn.effects.rotary-model"),
        base.replace(r#""kernel": "tank-hall-b""#, r#""kernel": "tank-hall-b", "extra": 1"#),
    ];
    for (idx, bad) in bad_cases.iter().enumerate() {
        assert!(reverb_model::parse(bad, "bad").is_err(), "case {idx} should be refused");
    }
}

#[test]
fn reverb_item_choice_set_get_null_refusal_and_state_roundtrip() {
    let items = shipped_yamaha_reverb_items();
    let h = Draft5ReverbHost::new(items.clone());

    // Default is built-in Oscairn (Hall / Reverb 2): get_item returns None.
    assert!(h.get_item().is_none(), "default built-in model must report get_item -> false");
    assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);

    // Choose Yamaha REV-X Hall via set_item.
    let revx = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-rev-x-hall").unwrap();
    let revx_c = make_oscairn_item(revx);
    h.set_item(Some(&revx_c)).expect("set_item(REV-X Hall) must succeed");
    assert_eq!(h.get_item(), Some((revx.id.clone(), revx.sha256.clone())));

    // Render one block to consume the lock-free audio update and check zero allocations!
    let mut il = vec![0.1f32; 64];
    let mut ir = vec![-0.1f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "process() must allocate/deallocate nothing when swapping in a set_item model");
    h.on_main_thread();

    assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 3.0);

    // State round-trip into a fresh draft-5 host instance with Models-Yamaha installed.
    let saved = h.save();
    let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
    let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
    assert_eq!(choice.model_id, revx.id);
    assert_eq!(choice.sha256, revx.sha256);

    let h2 = Draft5ReverbHost::new(items.clone());
    assert!(h2.load(&saved));
    assert_eq!(h2.get_item(), Some((revx.id.clone(), revx.sha256.clone())));
    let h3 = Draft5ReverbHost::new(items.clone());
    h3.set_item(Some(&revx_c)).unwrap();
    assert_eq!(render_draft5(&h2, 1024), render_draft5(&h3, 1024));

    // Choose Yamaha HD Room (Type 1 = Room), then set_item(NULL) -> built-in Oscairn Room (Reverb 1, mode 1).
    let room = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-room").unwrap();
    let room_c = make_oscairn_item(room);
    h.set_item(Some(&room_c)).expect("set_item(HD Room) must succeed");
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 8.0);
    assert_eq!(h.get_item(), Some((room.id.clone(), room.sha256.clone())));

    // NULL selects built-in Oscairn for the current Type (Room -> Reverb 1, mode 1).
    h.set_item(None).expect("set_item(NULL) must never be refused");
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert!(h.get_item().is_none(), "NULL must switch to built-in Oscairn");
    assert_eq!(h.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 1.0);

    // Invalid set_item refusals leave state untouched.
    let mut bad_ver = make_oscairn_item(revx);
    bad_ver.version = 99;
    let err = h.set_item(Some(&bad_ver)).unwrap_err();
    assert!(err.contains("version"), "unexpected error: {err}");
    assert!(h.get_item().is_none());

    let mut bad_path = make_oscairn_item(revx);
    unsafe { copy_c_str(&mut bad_path.path, "/nonexistent/model.json") };
    assert!(h.set_item(Some(&bad_path)).is_err());
    assert!(h.get_item().is_none());

    // Wrong picker id refused.
    let mut msg = [0 as c_char; 128];
    let ok = unsafe {
        h.item_choice().set_item.unwrap()(
            h.plugin,
            c"wrong-picker".as_ptr(),
            CString::new(REVERB_MODEL_FORMAT).unwrap().as_ptr(),
            null(),
            msg.as_mut_ptr(),
            msg.len() as u32,
        )
    };
    assert!(!ok);
}

#[test]
fn missing_yamaha_reverb_models_fall_back_to_oscairn_and_log_warning() {
    let items = shipped_yamaha_reverb_items();
    let installed = Draft5ReverbHost::new(items.clone());

    // Save a Hall Yamaha model state (REV-X Hall, Type 0).
    let revx = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-rev-x-hall").unwrap();
    installed.set_item(Some(&make_oscairn_item(revx))).unwrap();
    let hall_state = installed.save();

    // Save a Room Yamaha model state (HD Room, Type 1).
    let room = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-room").unwrap();
    installed.set_item(Some(&make_oscairn_item(room))).unwrap();
    let room_state = installed.save();

    // Load both on a draft-5 host with NO installed reverb models.
    let missing_host = Draft5ReverbHost::new(Vec::new());
    assert!(missing_host.load(&hall_state));
    assert!(missing_host.get_item().is_none(), "missing Hall model must fall back to built-in Oscairn");
    assert_eq!(missing_host.param_value(TYPE_PARAM_ID), 0.0);
    assert_eq!(missing_host.param_value(MODE_PARAM_ID), 2.0, "Hall fallback must be Reverb 2");
    assert!(
        missing_host.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains("yamaha-rev-x-hall") && msg.contains("not installed")),
        "expected missing model warning, got {:?}",
        missing_host.logs()
    );

    let missing_room_host = Draft5ReverbHost::new(Vec::new());
    assert!(missing_room_host.load(&room_state));
    assert!(missing_room_host.get_item().is_none(), "missing Room model must fall back to built-in Oscairn");
    assert_eq!(missing_room_host.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(missing_room_host.param_value(MODE_PARAM_ID), 1.0, "Room fallback must be Reverb 1");
    assert!(
        missing_room_host.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains("yamaha-hd-room") && msg.contains("not installed")),
        "expected missing model warning, got {:?}",
        missing_room_host.logs()
    );
}

#[test]
fn reverb_states_render_bit_identically_with_models_yamaha_installed_via_draft5() {
    let items = shipped_yamaha_reverb_items();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/states/org.oscairn.effects.reverb");
    let mut checked = 0usize;
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    versions.sort();
    for version in versions {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(&version).unwrap().map(|e| e.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "state")).collect();
        files.sort();
        for file in files {
            let bytes = std::fs::read(&file).unwrap();
            let draft5 = Draft5ReverbHost::new(items.clone());
            assert!(draft5.load(&bytes), "draft-5 load failed: {}", file.display());
            let mut plain = Harness::new(&clap_entry, c"org.oscairn.effects.reverb", 48000.0, 4096).unwrap();
            assert!(plain.load(&bytes), "plain load failed: {}", file.display());
            let out_d5 = render_draft5(&draft5, 4096);
            let out_plain = render_harness(&mut plain, 4096);
            assert_eq!(out_d5, out_plain, "draft-5 render differed from plain render for {}", file.display());
            checked += 1;
        }
    }
    assert!(checked > 0, "expected reverb test states");
}
