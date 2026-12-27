// SPDX-License-Identifier: AGPL-3.0-or-later
//! Slice 3 (all 9 `Types/org.oscairn.effects/*.json` manifests) and Slices 6 & 9a (`org.oscairn.effects.{reverb,delay,
//! dynamics,chorus,tremolo-rotary,amp-chain}` on `oscairn.item-choice/draft-1` + `oscairn.assets/draft-5` + compiled
//! kernel bridge, lock-free zero-allocation audio thread, missing-model fallback + warning, and bit-identical
//! rendering of every saved state in `tests/states/`).
use oscairn_effects::effect_model::{
    self, BridgeFormatSpec, ALL_BRIDGE_SPECS, AMP_MODEL_FORMAT, AMP_SPEC, CHORUS_MODEL_FORMAT, CHORUS_SPEC, DEFAULT_MODEL_PICKER_ID, DELAY_MODEL_FORMAT,
    DELAY_SPEC, DYNAMICS_MODEL_FORMAT, DYNAMICS_SPEC, EQ_MODEL_FORMAT, EQ_SPEC, REVERB_MODEL_FORMAT, REVERB_SPEC, TREMOLO_MODEL_FORMAT,
    TREMOLO_ROTARY_ROTARY_PICKER_ID, TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_SPEC, VOCODER_SPEC,
};
use oscairn_effects::rotary_model::{self, OscairnItem, FORMAT as ROTARY_MODEL_FORMAT, OSCAIRN_EXT_ASSETS_DRAFT_5};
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
    item_type: String,
    id: String,
    name: String,
    sha256: String,
    path: String,
    version: u32,
}

struct MockHostState {
    items: Vec<MockItem>,
    last_list: Mutex<Vec<MockItem>>,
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
    let filtered: Vec<MockItem> = state.items.iter().filter(|i| i.item_type == ty && (max_version == 0 || i.version <= max_version)).cloned().collect();
    let count = filtered.len() as u32;
    *state.last_list.lock().unwrap() = filtered;
    count
}

unsafe extern "C" fn mock_item_get(host: *const clap_host, index: u32, out: *mut OscairnItem) -> bool {
    let state = unsafe { &*((*host).host_data as *const MockHostState) };
    let list = state.last_list.lock().unwrap();
    let Some(item) = list.get(index as usize) else { return false };
    let out = unsafe { &mut *out };
    unsafe {
        copy_c_str(&mut out.type_, &item.item_type);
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

struct Draft5EffectHost {
    state: Box<MockHostState>,
    host: Box<clap_host>,
    plugin: *const clap_plugin,
}

impl Draft5EffectHost {
    fn new(plugin_id: &str, items: Vec<MockItem>) -> Self {
        let state = Box::new(MockHostState {
            items,
            last_list: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
            dirty_count: AtomicUsize::new(0),
            rescan_count: AtomicUsize::new(0),
            callback_count: AtomicUsize::new(0),
        });
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::from_ref(&*state).cast_mut().cast(),
            name: c"effect-draft5-test".as_ptr(),
            vendor: c"Oscairn".as_ptr(),
            url: c"https://oscairn.org".as_ptr(),
            version: c"1.0.0".as_ptr(),
            get_extension: Some(mock_get_extension),
            request_restart: None,
            request_process: None,
            request_callback: Some(mock_request_callback),
        });
        let cid = CString::new(plugin_id).unwrap();
        unsafe {
            assert!(clap_entry.init.unwrap()(c"".as_ptr()));
            let factory = clap_entry.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
            let plugin = (*factory).create_plugin.unwrap()(factory, std::ptr::from_ref(&*host), cid.as_ptr());
            assert!(!plugin.is_null(), "failed to create {plugin_id}");
            assert!((*plugin).init.unwrap()(plugin));
            assert!((*plugin).activate.unwrap()(plugin, 48000.0, 1, 4096));
            assert!((*plugin).start_processing.unwrap()(plugin));
            Self { state, host, plugin }
        }
    }

    fn item_choice(&self) -> &OscairnPluginItemChoice {
        unsafe {
            let p = (*self.plugin).get_extension.unwrap()(self.plugin, OSCAIRN_EXT_ITEM_CHOICE.as_ptr()).cast::<OscairnPluginItemChoice>();
            assert!(!p.is_null(), "plugin must expose oscairn.item-choice/draft-1");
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

    fn set_item(&self, picker_id: &str, item_type: &str, item: Option<&OscairnItem>) -> Result<(), String> {
        let mut msg = [0 as c_char; 256];
        let picker = CString::new(picker_id).unwrap();
        let ty = CString::new(item_type).unwrap();
        let ptr = item.map_or(null(), std::ptr::from_ref);
        let ok = unsafe { self.item_choice().set_item.unwrap()(self.plugin, picker.as_ptr(), ty.as_ptr(), ptr, msg.as_mut_ptr(), msg.len() as u32) };
        if ok {
            Ok(())
        } else {
            Err(unsafe { CStr::from_ptr(msg.as_ptr()) }.to_string_lossy().into_owned())
        }
    }

    fn get_item(&self, picker_id: &str) -> Option<(String, String)> {
        let mut id = [0 as c_char; 65];
        let mut sha = [0 as c_char; 65];
        let picker = CString::new(picker_id).unwrap();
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

impl Drop for Draft5EffectHost {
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

fn shipped_yamaha_bridge_items(spec: &BridgeFormatSpec) -> Vec<MockItem> {
    shipped_bridge_items("Models-Yamaha", spec)
}

fn shipped_bridge_items(folder: &str, spec: &BridgeFormatSpec) -> Vec<MockItem> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(folder);
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(spec.folder_suffix)))
        .collect();
    entries.sort();
    entries
        .into_iter()
        .enumerate()
        .map(|(i, folder)| {
            let doc = folder.join("model.json").canonicalize().unwrap();
            let parsed = effect_model::read(spec, &doc).unwrap_or_else(|e| panic!("shipped item {}: {e}", doc.display()));
            MockItem {
                item_type: spec.format.to_owned(),
                id: parsed.id,
                name: parsed.name,
                sha256: format!("{:064x}", i + 1),
                path: doc.to_string_lossy().into_owned(),
                version: 1,
            }
        })
        .collect()
}

fn shipped_yamaha_rotary_items() -> Vec<MockItem> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Yamaha");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".orotary-model")))
        .collect();
    entries.sort();
    entries
        .into_iter()
        .enumerate()
        .map(|(i, folder)| {
            let doc = folder.join("model.json").canonicalize().unwrap();
            let parsed = rotary_model::read(&doc).unwrap_or_else(|e| panic!("shipped rotary item {}: {e}", doc.display()));
            MockItem {
                item_type: ROTARY_MODEL_FORMAT.to_owned(),
                id: parsed.id,
                name: parsed.name,
                sha256: format!("{:064x}", 0x100 + i + 1),
                path: doc.to_string_lossy().into_owned(),
                version: 1,
            }
        })
        .collect()
}

fn all_shipped_yamaha_items() -> Vec<MockItem> {
    let mut all = shipped_yamaha_rotary_items();
    for spec in ALL_BRIDGE_SPECS {
        all.extend(shipped_yamaha_bridge_items(spec));
    }
    all
}

fn make_oscairn_item(item: &MockItem) -> OscairnItem {
    let mut out: OscairnItem = unsafe { std::mem::zeroed() };
    unsafe {
        copy_c_str(&mut out.type_, &item.item_type);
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

fn render_draft5(h: &Draft5EffectHost, frames: usize) -> Vec<Vec<f32>> {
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
fn slice3_all_nine_effect_types_are_valid_oscairn_type_v1_manifests() {
    let expected = [
        ("rotary-model.json", "org.oscairn.effects.rotary-model", ".orotary-model", "Items/org.oscairn.effects.rotary-model", false),
        ("reverb-model.json", "org.oscairn.effects.reverb-model", ".oreverb-model", "Items/org.oscairn.effects.reverb-model", true),
        ("delay-model.json", "org.oscairn.effects.delay-model", ".odelay-model", "Items/org.oscairn.effects.delay-model", true),
        ("eq-model.json", "org.oscairn.effects.eq-model", ".oeq-model", "Items/org.oscairn.effects.eq-model", true),
        ("dynamics-model.json", "org.oscairn.effects.dynamics-model", ".odynamics-model", "Items/org.oscairn.effects.dynamics-model", true),
        ("tremolo-model.json", "org.oscairn.effects.tremolo-model", ".otremolo-model", "Items/org.oscairn.effects.tremolo-model", true),
        ("chorus-model.json", "org.oscairn.effects.chorus-model", ".ochorus-model", "Items/org.oscairn.effects.chorus-model", true),
        ("amp-model.json", "org.oscairn.effects.amp-model", ".oamp-model", "Items/org.oscairn.effects.amp-model", true),
        ("vocoder-model.json", "org.oscairn.effects.vocoder-model", ".ovocoder-model", "Items/org.oscairn.effects.vocoder-model", true),
    ];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Types/org.oscairn.effects");
    let mut files: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".json")).collect();
    files.sort();
    assert_eq!(files.len(), 9, "expected all 9 effect model type manifests");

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
fn all_shipped_yamaha_bridge_items_parse_and_match_registry() {
    let expected_counts = [
        (&REVERB_SPEC, 17usize),
        (&DELAY_SPEC, 11),
        (&EQ_SPEC, 14),
        (&DYNAMICS_SPEC, 9),
        (&TREMOLO_SPEC, 11),
        (&CHORUS_SPEC, 18),
        (&AMP_SPEC, 21),
        (&VOCODER_SPEC, 1),
    ];
    for (spec, count) in expected_counts {
        let items = shipped_yamaha_bridge_items(spec);
        assert_eq!(items.len(), count, "{}: expected {count} Yamaha bridge items in Models-Yamaha/", spec.format);
        for item in &items {
            let parsed = effect_model::read(spec, Path::new(&item.path)).unwrap();
            let entry = model_by_id(spec.plugin_id, parsed.registry_model_id).unwrap();
            assert_eq!(parsed.id, entry.model_id);
            assert_eq!(parsed.effect_type, entry.effect_type);
            assert!(!entry.built_in);
            if parsed.id == "org.oscairn.reverb.yamaha-spx-stage" {
                // Q2b: Yamaha SPX Stage is a model under Hall (effect_type 0).
                assert_eq!(parsed.effect_type, 0);
            }
        }
    }
    // Rotary Speaker 1 is also present in Models-Yamaha/ for Tremolo & Rotary.
    let rotary_items = shipped_yamaha_rotary_items();
    assert!(rotary_items.iter().any(|i| i.id == "org.oscairn.rotary.yamaha-rotary-speaker-1"));
}

#[test]
fn all_shipped_roland_items_parse_and_match_registry() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Roland");
    let mut seen = 0;
    for spec in ALL_BRIDGE_SPECS {
        for item in shipped_bridge_items("Models-Roland", spec) {
            let parsed = effect_model::read(spec, Path::new(&item.path)).unwrap();
            let entry = model_by_id(spec.plugin_id, parsed.registry_model_id).unwrap();
            assert_eq!((parsed.id.as_str(), parsed.name.as_str(), parsed.effect_type), (entry.model_id, entry.display_name, entry.effect_type));
            assert!(!entry.built_in);
            seen += 1;
        }
    }
    assert_eq!(seen, 9);
    let mut refused = Vec::new();
    let rotaries = rotary_model::list(std::slice::from_ref(&dir), &mut refused);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(rotaries.iter().skip(1).map(|m| m.id.as_str()).collect::<Vec<_>>(), ["org.oscairn.rotary.roland-vk-rotary"]);
    // Nothing in the folder is left out by both.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 10);
}

#[test]
fn effect_model_parser_refuses_malformed_and_unknown_documents() {
    let base = r#"{
        "format": "org.oscairn.effects.reverb-model",
        "version": 1,
        "info": { "id": "org.oscairn.reverb.yamaha-spx-hall", "name": "Yamaha SPX Hall", "fits": { "type": 0 } },
        "type": "Hall",
        "kernel": "tank-hall-b"
    }"#;
    assert!(effect_model::parse(&REVERB_SPEC, base, "ok").is_ok());

    let bad_cases = [
        base.replace("tank-hall-b", "nonexistent-kernel"),
        base.replace(r#""type": "Hall""#, r#""type": "Room""#), // kernel/type mismatch
        base.replace(r#""type": 0"#, r#""type": 1"#),           // fits.type mismatch
        base.replace(r#""version": 1"#, r#""version": 2"#),
        base.replace("org.oscairn.effects.reverb-model", "org.oscairn.effects.rotary-model"),
        base.replace(r#""kernel": "tank-hall-b""#, r#""kernel": "tank-hall-b", "extra": 1"#),
    ];
    for (idx, bad) in bad_cases.iter().enumerate() {
        assert!(effect_model::parse(&REVERB_SPEC, bad, "bad").is_err(), "case {idx} should be refused");
    }

    // Cross-format rejection: a delay document must be refused by chorus/dynamics/amp/tremolo parsers.
    let delay_doc = r#"{
        "format": "org.oscairn.effects.delay-model",
        "version": 1,
        "info": { "id": "org.oscairn.delay.yamaha-delay-lcr", "name": "Yamaha Delay LCR", "fits": { "type": 2 } },
        "type": "LCR Delay",
        "kernel": "delay-lcr"
    }"#;
    assert!(effect_model::parse(&DELAY_SPEC, delay_doc, "delay").is_ok());
    assert!(effect_model::parse(&CHORUS_SPEC, delay_doc, "wrong").is_err());
    assert!(effect_model::parse(&DYNAMICS_SPEC, delay_doc, "wrong").is_err());
    assert!(effect_model::parse(&TREMOLO_SPEC, delay_doc, "wrong").is_err());
    assert!(effect_model::parse(&AMP_SPEC, delay_doc, "wrong").is_err());
}

#[test]
fn reverb_item_choice_set_get_null_refusal_and_state_roundtrip() {
    let items = shipped_yamaha_bridge_items(&REVERB_SPEC);
    let h = Draft5EffectHost::new("org.oscairn.effects.reverb", items.clone());

    // Default is built-in Oscairn (Hall / Reverb 2): get_item returns None.
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "default built-in model must report get_item -> false");
    assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);

    // Choose Yamaha REV-X Hall via set_item.
    let revx = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-rev-x-hall").unwrap();
    let revx_c = make_oscairn_item(revx);
    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&revx_c)).expect("set_item(REV-X Hall) must succeed");
    assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((revx.id.clone(), revx.sha256.clone())));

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

    let h2 = Draft5EffectHost::new("org.oscairn.effects.reverb", items.clone());
    assert!(h2.load(&saved));
    assert_eq!(h2.get_item(DEFAULT_MODEL_PICKER_ID), Some((revx.id.clone(), revx.sha256.clone())));
    let h3 = Draft5EffectHost::new("org.oscairn.effects.reverb", items.clone());
    h3.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&revx_c)).unwrap();
    assert_eq!(render_draft5(&h2, 1024), render_draft5(&h3, 1024));

    // Choose Yamaha HD Room (Type 1 = Room), then set_item(NULL) -> built-in Oscairn Room (Reverb 1, mode 1).
    let room = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-room").unwrap();
    let room_c = make_oscairn_item(room);
    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&room_c)).expect("set_item(HD Room) must succeed");
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 8.0);
    assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((room.id.clone(), room.sha256.clone())));

    // NULL selects built-in Oscairn for the current Type (Room -> Reverb 1, mode 1).
    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, None).expect("set_item(NULL) must never be refused");
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "NULL must switch to built-in Oscairn");
    assert_eq!(h.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 1.0);

    // Invalid set_item refusals leave state untouched.
    let mut bad_ver = make_oscairn_item(revx);
    bad_ver.version = 99;
    let err = h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&bad_ver)).unwrap_err();
    assert!(err.contains("version"), "unexpected error: {err}");
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none());

    let mut bad_path = make_oscairn_item(revx);
    unsafe { copy_c_str(&mut bad_path.path, "/nonexistent/model.json") };
    assert!(h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&bad_path)).is_err());
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none());

    // Wrong picker id refused.
    assert!(h.set_item("wrong-picker", REVERB_MODEL_FORMAT, None).is_err());
}

#[test]
fn reverb_plate_builtin_null_has_finite_stereo_tail_and_zero_alloc() {
    let items = shipped_yamaha_bridge_items(&REVERB_SPEC);
    let h = Draft5EffectHost::new("org.oscairn.effects.reverb", items.clone());
    let plate = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-plate").unwrap();
    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&make_oscairn_item(plate))).unwrap();
    let mut il = vec![0.1f32; 64];
    let mut ir = vec![-0.1f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 2.0);

    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, None).unwrap();
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "Plate model swap allocated on the audio thread");
    h.on_main_thread();
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "NULL must select built-in Oscairn Plate");
    assert_eq!(h.param_value(TYPE_PARAM_ID), 2.0);

    let tail = render_draft5(&h, 4096);
    assert!(tail[0].iter().chain(tail[1].iter()).all(|x| x.is_finite()));
    assert!(tail[0].iter().chain(tail[1].iter()).any(|&x| x.abs() > 1.0e-6));
    assert!(tail[0].iter().zip(&tail[1]).any(|(&a, &b)| (a - b).abs() > 1.0e-6));
}

#[test]
fn slice9a_single_picker_plugins_set_get_null_zero_alloc_and_missing_fallback() {
    let cases: &[(&str, &BridgeFormatSpec, &str, &str, u32, u32)] = &[
        ("org.oscairn.effects.delay", &DELAY_SPEC, DELAY_MODEL_FORMAT, "org.oscairn.delay.yamaha-delay-lcr", 2, 5),
        ("org.oscairn.effects.dynamics", &DYNAMICS_SPEC, DYNAMICS_MODEL_FORMAT, "org.oscairn.dynamics.yamaha-classic-compressor", 0, 2),
        ("org.oscairn.effects.chorus", &CHORUS_SPEC, CHORUS_MODEL_FORMAT, "org.oscairn.chorus.yamaha-ensemble-detune", 2, 5),
        ("org.oscairn.effects.amp-chain", &AMP_SPEC, AMP_MODEL_FORMAT, "org.oscairn.amp.yamaha-multi-fx", 0, 1),
    ];

    for &(plugin_id, spec, format, target_id, expected_type, expected_mode) in cases {
        let items = shipped_yamaha_bridge_items(spec);
        let target = items.iter().find(|i| i.id == target_id).unwrap();
        let target_c = make_oscairn_item(target);

        let h = Draft5EffectHost::new(plugin_id, items.clone());
        h.set_item(DEFAULT_MODEL_PICKER_ID, format, Some(&target_c)).unwrap_or_else(|e| panic!("{plugin_id}: set_item failed: {e}"));
        assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((target.id.clone(), target.sha256.clone())), "{plugin_id}");

        // Zero allocations on the audio thread when consuming the lock-free model swap!
        let mut il = vec![0.1f32; 64];
        let mut ir = vec![-0.1f32; 64];
        let mut ol = vec![0.0f32; 64];
        let mut or = vec![0.0f32; 64];
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{plugin_id}: process() allocated on audio thread");
        h.on_main_thread();

        assert_eq!(h.param_value(TYPE_PARAM_ID), expected_type as f64, "{plugin_id}");
        assert_eq!(h.param_value(MODE_PARAM_ID), expected_mode as f64, "{plugin_id}");

        // Save state and verify round-trip on a fresh host with Models-Yamaha installed.
        let saved = h.save();
        let h2 = Draft5EffectHost::new(plugin_id, items.clone());
        assert!(h2.load(&saved), "{plugin_id}: load saved state");
        assert_eq!(h2.get_item(DEFAULT_MODEL_PICKER_ID), Some((target.id.clone(), target.sha256.clone())), "{plugin_id}");

        // Missing-model fallback + warning when Models-Yamaha is absent on a draft-5 host.
        let missing = Draft5EffectHost::new(plugin_id, Vec::new());
        assert!(missing.load(&saved), "{plugin_id}: load with missing models");
        assert!(missing.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "{plugin_id}: missing model must fall back to built-in Oscairn");
        assert_eq!(missing.param_value(TYPE_PARAM_ID), expected_type as f64, "{plugin_id}: missing fallback keeps Type");
        assert!(
            missing.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains(target_id) && msg.contains("not installed")),
            "{plugin_id}: expected missing model warning, got {:?}",
            missing.logs()
        );

        // NULL selects built-in Oscairn (never refused) and get_item reports None.
        h.set_item(DEFAULT_MODEL_PICKER_ID, format, None).unwrap_or_else(|e| panic!("{plugin_id}: set_item(NULL) refused: {e}"));
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{plugin_id}: process() allocated on NULL swap");
        h.on_main_thread();
        assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "{plugin_id}: NULL must report get_item -> false");

        // Invalid item refusals (wrong picker, wrong type, bad version, bad path).
        assert!(h.set_item("bad-picker", format, None).is_err(), "{plugin_id}");
        assert!(h.set_item(DEFAULT_MODEL_PICKER_ID, "org.oscairn.effects.reverb-model", None).is_err(), "{plugin_id}");
        let mut bad_ver = make_oscairn_item(target);
        bad_ver.version = 99;
        assert!(h.set_item(DEFAULT_MODEL_PICKER_ID, format, Some(&bad_ver)).is_err(), "{plugin_id}");
        let mut bad_path = make_oscairn_item(target);
        unsafe { copy_c_str(&mut bad_path.path, "/nonexistent/model.json") };
        assert!(h.set_item(DEFAULT_MODEL_PICKER_ID, format, Some(&bad_path)).is_err(), "{plugin_id}");
    }
}

#[test]
fn tremolo_rotary_dual_pickers_set_get_null_zero_alloc_and_missing_fallback() {
    let items = all_shipped_yamaha_items();
    let h = Draft5EffectHost::new("org.oscairn.effects.tremolo-rotary", items.clone());

    let rot1 = items.iter().find(|i| i.id == "org.oscairn.rotary.yamaha-rotary-speaker-1").unwrap();
    let autopan = items.iter().find(|i| i.id == "org.oscairn.tremolo.yamaha-auto-pan").unwrap();
    let trem = items.iter().find(|i| i.id == "org.oscairn.tremolo.yamaha-tremolo").unwrap();

    // Select Rotary Speaker 1 via "rotary" picker (org.oscairn.effects.rotary-model).
    h.set_item(TREMOLO_ROTARY_ROTARY_PICKER_ID, ROTARY_MODEL_FORMAT, Some(&make_oscairn_item(rot1))).unwrap();
    assert_eq!(h.get_item(TREMOLO_ROTARY_ROTARY_PICKER_ID), Some((rot1.id.clone(), rot1.sha256.clone())));
    assert!(h.get_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID).is_none(), "tremolo picker must report none while Rotary is active");

    let mut il = vec![0.1f32; 64];
    let mut ir = vec![-0.1f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 1.0);
    let rot_state = h.save();

    // Switch to Auto Pan via "tremolo" picker (org.oscairn.effects.tremolo-model).
    h.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_MODEL_FORMAT, Some(&make_oscairn_item(autopan))).unwrap();
    assert_eq!(h.get_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID), Some((autopan.id.clone(), autopan.sha256.clone())));
    assert!(h.get_item(TREMOLO_ROTARY_ROTARY_PICKER_ID).is_none(), "rotary picker must report none while Auto Pan is active");
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 2.0);

    // Switch to Tremolo via "tremolo" picker.
    h.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_MODEL_FORMAT, Some(&make_oscairn_item(trem))).unwrap();
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert_eq!(h.param_value(TYPE_PARAM_ID), 2.0);
    assert_eq!(h.param_value(MODE_PARAM_ID), 3.0);
    let trem_state = h.save();

    // Cross-picker type mismatch refused.
    assert!(h.set_item(TREMOLO_ROTARY_ROTARY_PICKER_ID, TREMOLO_MODEL_FORMAT, None).is_err());
    assert!(h.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, ROTARY_MODEL_FORMAT, None).is_err());

    // NULL on tremolo picker -> built-in Oscairn, keeping Type 2 (Tremolo).
    h.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_MODEL_FORMAT, None).unwrap();
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    h.on_main_thread();
    assert!(h.get_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID).is_none());
    assert_eq!(h.param_value(TYPE_PARAM_ID), 2.0);

    // Missing-model fallback + warning for BOTH rotary and tremolo states.
    let missing_rot = Draft5EffectHost::new("org.oscairn.effects.tremolo-rotary", Vec::new());
    assert!(missing_rot.load(&rot_state));
    assert!(missing_rot.get_item(TREMOLO_ROTARY_ROTARY_PICKER_ID).is_none());
    assert_eq!(missing_rot.param_value(TYPE_PARAM_ID), 0.0);
    assert!(missing_rot.logs().iter().any(|(s, m)| *s == CLAP_LOG_WARNING && m.contains("yamaha-rotary-speaker-1") && m.contains("not installed")));

    let missing_trem = Draft5EffectHost::new("org.oscairn.effects.tremolo-rotary", Vec::new());
    assert!(missing_trem.load(&trem_state));
    assert!(missing_trem.get_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID).is_none());
    assert_eq!(missing_trem.param_value(TYPE_PARAM_ID), 2.0);
    assert!(missing_trem.logs().iter().any(|(s, m)| *s == CLAP_LOG_WARNING && m.contains("yamaha-tremolo") && m.contains("not installed")));
}

#[test]
fn missing_yamaha_reverb_models_fall_back_to_oscairn_and_log_warning() {
    let items = shipped_yamaha_bridge_items(&REVERB_SPEC);
    let installed = Draft5EffectHost::new("org.oscairn.effects.reverb", items.clone());

    // Save a Hall Yamaha model state (REV-X Hall, Type 0).
    let revx = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-rev-x-hall").unwrap();
    installed.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&make_oscairn_item(revx))).unwrap();
    let hall_state = installed.save();

    // Save a Room Yamaha model state (HD Room, Type 1).
    let room = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-room").unwrap();
    installed.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&make_oscairn_item(room))).unwrap();
    let room_state = installed.save();

    // Load both on a draft-5 host with NO installed reverb models.
    let missing_host = Draft5EffectHost::new("org.oscairn.effects.reverb", Vec::new());
    assert!(missing_host.load(&hall_state));
    assert!(missing_host.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "missing Hall model must fall back to built-in Oscairn");
    assert_eq!(missing_host.param_value(TYPE_PARAM_ID), 0.0);
    assert_eq!(missing_host.param_value(MODE_PARAM_ID), 2.0, "Hall fallback must be Reverb 2");
    assert!(
        missing_host.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains("yamaha-rev-x-hall") && msg.contains("not installed")),
        "expected missing model warning, got {:?}",
        missing_host.logs()
    );

    let missing_room_host = Draft5EffectHost::new("org.oscairn.effects.reverb", Vec::new());
    assert!(missing_room_host.load(&room_state));
    assert!(missing_room_host.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "missing Room model must fall back to built-in Oscairn");
    assert_eq!(missing_room_host.param_value(TYPE_PARAM_ID), 1.0);
    assert_eq!(missing_room_host.param_value(MODE_PARAM_ID), 1.0, "Room fallback must be Reverb 1");
    assert!(
        missing_room_host.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains("yamaha-hd-room") && msg.contains("not installed")),
        "expected missing model warning, got {:?}",
        missing_room_host.logs()
    );
}

#[test]
fn slice9b_eq_item_choice_builtin_parametric_eq_zero_alloc_and_missing_fallback() {
    let items = shipped_yamaha_bridge_items(&EQ_SPEC);
    assert_eq!(items.len(), 14, "expected 14 Yamaha EQ bridge items in Models-Yamaha/");
    let h = Draft5EffectHost::new("org.oscairn.effects.eq", items.clone());

    // Switch through the 4 Yamaha models of the Parametric EQ Type and verify get_item + zero audio-thread allocations.
    let mut il = vec![0.1f32; 64];
    let mut ir = vec![-0.1f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    for (target_id, expected_mode) in [
        ("org.oscairn.eq.yamaha-vcm-eq-501", 1.0),
        ("org.oscairn.eq.yamaha-2-band-eq", 2.0),
        ("org.oscairn.eq.yamaha-3-band-eq", 3.0),
        ("org.oscairn.eq.yamaha-5-band-eq", 4.0),
    ] {
        let target = items.iter().find(|i| i.id == target_id).unwrap();
        let target_c = make_oscairn_item(target);
        h.set_item(DEFAULT_MODEL_PICKER_ID, EQ_MODEL_FORMAT, Some(&target_c)).unwrap();
        assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((target.id.clone(), target.sha256.clone())));

        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "EQ process() allocated on audio thread");
        h.on_main_thread();

        assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);
        assert_eq!(h.param_value(MODE_PARAM_ID), expected_mode);
    }

    // Save Master EQ state, verify missing-model fallback to built-in 8-band Oscairn Parametric EQ + warning.
    let master_state = h.save();
    let missing = Draft5EffectHost::new("org.oscairn.effects.eq", Vec::new());
    assert!(missing.load(&master_state));
    assert!(missing.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "missing EQ model must fall back to built-in Oscairn");
    assert_eq!(missing.param_value(TYPE_PARAM_ID), 0.0);
    assert!(
        missing.logs().iter().any(|(sev, msg)| *sev == CLAP_LOG_WARNING && msg.contains("yamaha-5-band-eq") && msg.contains("not installed")),
        "expected missing EQ model warning, got {:?}",
        missing.logs()
    );

    // set_item(NULL) activates built-in 8-band Oscairn Parametric EQ (zero audio-thread allocations).
    h.set_item(DEFAULT_MODEL_PICKER_ID, EQ_MODEL_FORMAT, None).expect("set_item(NULL) must never be refused");
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "EQ process() allocated on NULL swap");
    h.on_main_thread();
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none());

    // Round-trip the built-in Oscairn Parametric EQ state and verify MDL2 body names org.oscairn.eq.oscairn.
    let oscairn_state = h.save();
    let pos = oscairn_state.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
    let choice = decode_state_model_body(&oscairn_state[pos..]).unwrap().unwrap();
    assert_eq!(choice.model_id, "org.oscairn.eq.oscairn");
    assert_eq!(choice.effect_type, 0);
    let h2 = Draft5EffectHost::new("org.oscairn.effects.eq", Vec::new());
    assert!(h2.load(&oscairn_state));
    assert!(h2.get_item(DEFAULT_MODEL_PICKER_ID).is_none());
    assert!(h2.logs().is_empty(), "loading built-in Oscairn EQ must log no warnings");
}

#[test]
fn slice10_delay_builtin_models_select_render_and_stay_allocation_free() {
    let items = shipped_yamaha_bridge_items(&DELAY_SPEC);
    let cases = [
        (0, 1, "org.oscairn.delay.oscairn-cross-delay", "512=20\n513=20\n514=0\n515=0\n517=63\n"),
        (1, 4, "org.oscairn.delay.oscairn-stereo-delay", "1024=20\n1025=20\n1026=20\n1027=20\n1028=0\n1030=63\n"),
        (2, 5, "org.oscairn.delay.oscairn-lcr-delay", "1280=20\n1281=30\n1282=40\n1283=50\n1284=0\n1287=63\n"),
        (3, 6, "org.oscairn.delay.oscairn-mono-delay", "1536=2\n1537=0\n1539=8\n1540=0\n1541=63\n"),
    ];
    for (effect_type, mode, model_id, extra) in cases {
        let state = format!("oscairn-effects-1 org.oscairn.effects.delay\n1={mode}\n{extra}");
        let h = Draft5EffectHost::new("org.oscairn.effects.delay", items.clone());
        assert!(h.load(state.as_bytes()), "delay type {effect_type} state must load");
        assert_eq!(h.param_value(TYPE_PARAM_ID), effect_type as f64);
        h.set_item(DEFAULT_MODEL_PICKER_ID, DELAY_MODEL_FORMAT, None).unwrap();

        let mut il = vec![0.1f32; 64];
        let mut ir = vec![-0.1f32; 64];
        let mut ol = vec![0.0f32; 64];
        let mut or = vec![0.0f32; 64];
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "delay type {effect_type}: NULL swap allocated");
        h.on_main_thread();
        assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "built-in delay must report get_item -> false");
        assert_eq!(h.param_value(TYPE_PARAM_ID), effect_type as f64);

        let saved = h.save();
        let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
        let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
        assert_eq!(choice.effect_type, effect_type);
        assert_eq!(choice.model_id, model_id);

        let out = render_draft5(&h, 4096);
        assert!(out.iter().flatten().all(|x| x.is_finite()), "delay type {effect_type}: non-finite audio");
        assert!(out.iter().flatten().skip(16).any(|&x| x.abs() > 1.0e-6), "delay type {effect_type}: no audible delayed output");

        // The same legacy state falls back to this built-in when Yamaha is absent.
        let missing = Draft5EffectHost::new("org.oscairn.effects.delay", Vec::new());
        assert!(missing.load(state.as_bytes()), "delay type {effect_type}: missing-model state must load");
        assert_eq!(missing.param_value(TYPE_PARAM_ID), effect_type as f64);
        assert!(missing.get_item(DEFAULT_MODEL_PICKER_ID).is_none());
        let missing_saved = missing.save();
        let pos = missing_saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
        let choice = decode_state_model_body(&missing_saved[pos..]).unwrap().unwrap();
        assert_eq!(choice.model_id, model_id, "delay type {effect_type}: wrong missing-model fallback");
    }
}

/// The models that never were Modes: each Yamaha item selects its Type and plays, the state brings it back, "none" is the
/// Type's built-in model, and a state whose item is missing falls back to that.
#[test]
fn models_without_a_mode_select_render_restore_and_stay_allocation_free() {
    let cases = [
        (&DYNAMICS_SPEC, 1, "org.oscairn.dynamics.oscairn-multiband", "org.oscairn.dynamics.yamaha-multi-band-comp"),
        (&AMP_SPEC, 1, "org.oscairn.amp-chain.oscairn-clean-combo", "org.oscairn.amp.yamaha-jazz-combo"),
        (&AMP_SPEC, 4, "org.oscairn.amp-chain.oscairn-scooped-combo", "org.oscairn.amp.yamaha-us-combo"),
        (&AMP_SPEC, 5, "org.oscairn.amp-chain.oscairn-two-channel-combo", "org.oscairn.amp.yamaha-british-combo"),
        (&AMP_SPEC, 6, "org.oscairn.amp-chain.oscairn-lead-stack", "org.oscairn.amp.yamaha-british-lead"),
        (&AMP_SPEC, 7, "org.oscairn.amp-chain.oscairn-stereo-preamp", "org.oscairn.amp.yamaha-small-stereo"),
        (&AMP_SPEC, 8, "org.oscairn.amp-chain.oscairn-amp-simulator", "org.oscairn.amp.yamaha-amp-simulator-1"),
        (&DELAY_SPEC, 4, "org.oscairn.delay.oscairn-analog-delay", "org.oscairn.delay.yamaha-analog-delay-retro"),
        (&DELAY_SPEC, 4, "org.oscairn.delay.oscairn-analog-delay", "org.oscairn.delay.yamaha-analog-delay-modern"),
        (&DELAY_SPEC, 5, "org.oscairn.delay.oscairn-control-delay", "org.oscairn.delay.yamaha-control-delay"),
        (&DELAY_SPEC, 6, "org.oscairn.delay.oscairn-beat-repeat", "org.oscairn.delay.yamaha-beat-repeat"),
        (&DELAY_SPEC, 7, "org.oscairn.delay.oscairn-vinyl-break", "org.oscairn.delay.yamaha-vinyl-break"),
        (&TREMOLO_SPEC, 9, "org.oscairn.tremolo-rotary.oscairn-slice", "org.oscairn.tremolo.yamaha-slice"),
        (&REVERB_SPEC, 1, "org.oscairn.reverb.oscairn-room", "org.oscairn.reverb.yamaha-rev-x-room"),
        (&REVERB_SPEC, 1, "org.oscairn.reverb.oscairn-room", "org.oscairn.reverb.yamaha-r3-room"),
        (&REVERB_SPEC, 1, "org.oscairn.reverb.oscairn-room", "org.oscairn.reverb.yamaha-spx-room"),
        (&REVERB_SPEC, 2, "org.oscairn.reverb.oscairn-plate", "org.oscairn.reverb.yamaha-r3-plate"),
        (&REVERB_SPEC, 3, "org.oscairn.reverb.oscairn-gated-reverb", "org.oscairn.reverb.yamaha-gated-reverb"),
        (&REVERB_SPEC, 4, "org.oscairn.reverb.oscairn-reverse-reverb", "org.oscairn.reverb.yamaha-reverse-reverb"),
        (&REVERB_SPEC, 5, "org.oscairn.reverb.oscairn-shimmer-reverb", "org.oscairn.reverb.yamaha-shimmer-reverb"),
        (&REVERB_SPEC, 6, "org.oscairn.reverb.oscairn-space-simulator", "org.oscairn.reverb.yamaha-space-simulator"),
        (&REVERB_SPEC, 7, "org.oscairn.reverb.oscairn-damper-resonance", "org.oscairn.reverb.yamaha-damper-resonance"),
        (&REVERB_SPEC, 8, "org.oscairn.reverb.oscairn-early-reflection", "org.oscairn.reverb.yamaha-early-reflection"),
        (&DYNAMICS_SPEC, 2, "org.oscairn.dynamics.oscairn-downward", "org.oscairn.dynamics.yamaha-uni-comp-down"),
        (&DYNAMICS_SPEC, 3, "org.oscairn.dynamics.oscairn-upward", "org.oscairn.dynamics.yamaha-uni-comp-up"),
        (&DYNAMICS_SPEC, 4, "org.oscairn.dynamics.oscairn-parallel", "org.oscairn.dynamics.yamaha-parallel-comp"),
        (&DYNAMICS_SPEC, 5, "org.oscairn.dynamics.oscairn-mid-side", "org.oscairn.dynamics.yamaha-ms-eq-compressor"),
        (&DYNAMICS_SPEC, 6, "org.oscairn.dynamics.oscairn-channel-strip", "org.oscairn.dynamics.yamaha-noise-gate-comp-eq"),
    ];
    for (spec, effect_type, built_in, yamaha) in cases {
        let items = shipped_yamaha_bridge_items(spec);
        let picker = if spec.format == TREMOLO_MODEL_FORMAT { TREMOLO_ROTARY_TREMOLO_PICKER_ID } else { DEFAULT_MODEL_PICKER_ID };
        let item = items.iter().find(|i| i.id == yamaha).unwrap();
        let block = |h: &Draft5EffectHost| {
            let (mut il, mut ir, mut ol, mut or) = ([0.1f32; 64], [0.1f32; 64], [0.0f32; 64], [0.0f32; 64]);
            THREAD_ALLOCS.with(|c| c.set(0));
            COUNT_THIS_THREAD.with(|c| c.set(true));
            h.process_block(&mut il, &mut ir, &mut ol, &mut or);
            COUNT_THIS_THREAD.with(|c| c.set(false));
            assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{yamaha}: a block allocated");
        };
        let model = |h: &Draft5EffectHost| {
            let saved = h.save();
            let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
            let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
            assert_eq!(choice.effect_type, effect_type);
            choice.model_id.to_string()
        };
        let h = Draft5EffectHost::new(spec.plugin_id, items.clone());
        let mut renders = Vec::new();
        for (choice, id) in [(Some(make_oscairn_item(item)), yamaha), (None, built_in)] {
            h.set_item(picker, spec.format, choice.as_ref()).unwrap();
            block(&h);
            h.on_main_thread();
            block(&h);
            assert_eq!(h.param_value(TYPE_PARAM_ID), effect_type as f64);
            assert_eq!(h.get_item(picker).map(|i| i.0), choice.map(|_| id.to_string()));
            assert_eq!(model(&h), id);

            let render = |items: &[MockItem]| {
                let fresh = Draft5EffectHost::new(spec.plugin_id, items.to_vec());
                assert!(fresh.load(&h.save()));
                let out = render_draft5(&fresh, 24000);
                assert!(out.iter().all(|c| c.iter().all(|x| x.is_finite()) && c.iter().any(|x| x.abs() > 1e-3)), "{id}: not a sound");
                (out, model(&fresh))
            };
            let (out, restored) = render(&items);
            assert_eq!(restored, id);
            let (missing_out, _) = render(&[]);
            renders.push((out, missing_out));
        }
        let ((yamaha_out, fallback), (neutral, _)) = (&renders[0], &renders[1]);
        // Vinyl Break is the sound itself until Break is on.
        assert!(yamaha_out != neutral || yamaha.contains("vinyl-break"), "{yamaha}: the two models sound the same");
        assert_eq!(fallback, neutral, "{yamaha}: a missing item must play the Type's own built-in model");
    }
}

#[test]
fn slice10_dynamics_builtin_compressor_selects_compresses_and_stays_allocation_free() {
    let items = shipped_yamaha_bridge_items(&DYNAMICS_SPEC);
    assert_eq!(items.len(), 9, "expected the nine shipped Dynamics bridge items");
    let configure = |ratio: f64| {
        let h = Draft5EffectHost::new("org.oscairn.effects.dynamics", items.clone());
        let state = format!("oscairn-effects-1 org.oscairn.effects.dynamics\n1=2\n512=1\n513=10\n514=-12\n515={ratio}\n516=0\n517=123\n");
        assert!(h.load(state.as_bytes()), "Dynamics test state must load");
        h.set_item(DEFAULT_MODEL_PICKER_ID, DYNAMICS_MODEL_FORMAT, None).unwrap();
        let mut zeros_l = [0.0f32; 64];
        let mut zeros_r = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut zeros_l, &mut zeros_r, &mut out_l, &mut out_r);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "Dynamics NULL swap allocated");
        h.on_main_thread();
        assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "built-in compressor must report get_item -> false");
        assert_eq!(h.param_value(TYPE_PARAM_ID), 0.0);
        h
    };
    let unity = configure(1.0);
    let hot = configure(4.0);

    let frames = 4096;
    let unity_out = render_draft5(&unity, frames);
    let hot_out = render_draft5(&hot, frames);
    let input = test_signal(frames);
    for channel in &unity_out {
        for &x in channel.iter().take(16) {
            assert_eq!(x, 0.0);
        }
    }
    for i in 16..frames {
        assert_eq!(unity_out[0][i], input[0][i - 16], "unity render is not the framed pass-through at {i}");
        assert_eq!(unity_out[1][i], input[1][i - 16], "unity render is not the framed pass-through at {i}");
    }
    let changed = (16..frames).any(|i| (hot_out[0][i] - unity_out[0][i]).abs() > 1e-4 || (hot_out[1][i] - unity_out[1][i]).abs() > 1e-4);
    assert!(changed, "hot signal was not compressed");
    assert!(hot_out.iter().flatten().all(|x| x.is_finite()));

    let saved = hot.save();
    let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
    let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
    assert_eq!(choice.model_id, "org.oscairn.dynamics.oscairn-comp");
    assert_eq!(choice.effect_type, 0);
    assert!(model_by_id("org.oscairn.effects.dynamics", "ORG.OSCAIRN.DYNAMICS.OSCAIRN-COMP").is_none());

    // A steady audio block, after the swap, also allocates nothing.
    let mut il = vec![0.5f32; 64];
    let mut ir = vec![-0.5f32; 64];
    let mut ol = [0.0f32; 64];
    let mut or = [0.0f32; 64];
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    hot.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "Dynamics process allocated");
    let mut empty_l: [f32; 0] = [];
    let mut empty_r: [f32; 0] = [];
    let mut empty_out_l: [f32; 0] = [];
    let mut empty_out_r: [f32; 0] = [];
    hot.process_block(&mut empty_l, &mut empty_r, &mut empty_out_l, &mut empty_out_r);

    // Both legacy modes still resolve to their shipped Yamaha kernels when items are installed.
    for (target_id, mode) in [("org.oscairn.dynamics.yamaha-vcm-compressor-376", 1.0), ("org.oscairn.dynamics.yamaha-classic-compressor", 2.0)] {
        let h = Draft5EffectHost::new("org.oscairn.effects.dynamics", items.clone());
        let target = items.iter().find(|i| i.id == target_id).unwrap();
        let target_c = make_oscairn_item(target);
        h.set_item(DEFAULT_MODEL_PICKER_ID, DYNAMICS_MODEL_FORMAT, Some(&target_c)).unwrap();
        let mut zeros_l = [0.0f32; 64];
        let mut zeros_r = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        h.process_block(&mut zeros_l, &mut zeros_r, &mut out_l, &mut out_r);
        h.on_main_thread();
        assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((target.id.clone(), target.sha256.clone())));
        assert_eq!(h.param_value(MODE_PARAM_ID), mode);
    }
}

#[test]
fn slice10_tremolo_rotary_builtin_models_select_modulate_and_stay_allocation_free() {
    let plugin = "org.oscairn.effects.tremolo-rotary";
    for (mode, speed_id, depth_id, expected_type, expected_model) in
        [(2, 512, 513, 1, "org.oscairn.tremolo-rotary.oscairn-auto-pan"), (3, 768, 769, 2, "org.oscairn.tremolo-rotary.oscairn-tremolo")]
    {
        let state = format!("oscairn-effects-1 {plugin}\n1={mode}\n{speed_id}=8\n{depth_id}=100\n");
        let h = Draft5EffectHost::new(plugin, Vec::new());
        assert!(h.load(state.as_bytes()), "{expected_model}: legacy state must load without Yamaha items");
        h.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_MODEL_FORMAT, None).unwrap();

        let mut il = [0.1f32; 64];
        let mut ir = [-0.1f32; 64];
        let mut ol = [0.0f32; 64];
        let mut or = [0.0f32; 64];
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{expected_model}: NULL swap allocated");
        h.on_main_thread();

        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{expected_model}: steady process allocated");
        assert_eq!(h.param_value(TYPE_PARAM_ID), expected_type as f64);
        assert!(h.get_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID).is_none(), "built-in must report get_item -> false");
        assert!(model_by_id(plugin, expected_model).is_some_and(|m| m.built_in));

        let saved = h.save();
        let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
        let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
        assert_eq!(choice.effect_type, expected_type as u32);
        assert_eq!(choice.model_id, expected_model);

        // The same host with zero depth is the control for audible modulation.
        let plain_state = format!("oscairn-effects-1 {plugin}\n1={mode}\n{speed_id}=8\n{depth_id}=0\n");
        let plain = Draft5EffectHost::new(plugin, Vec::new());
        assert!(plain.load(plain_state.as_bytes()));
        plain.set_item(TREMOLO_ROTARY_TREMOLO_PICKER_ID, TREMOLO_MODEL_FORMAT, None).unwrap();
        plain.process_block(&mut il, &mut ir, &mut ol, &mut or);
        plain.on_main_thread();
        let modulated = render_draft5(&h, 4096);
        let unmodulated = render_draft5(&plain, 4096);
        assert!(modulated.iter().flatten().all(|x| x.is_finite()));
        let changed = modulated[0].iter().zip(&unmodulated[0]).chain(modulated[1].iter().zip(&unmodulated[1])).any(|(a, b)| (*a - *b).abs() > 1e-4);
        assert!(changed, "{expected_model}: depth had no audible effect");
    }
}

#[test]
fn all_seven_effect_plugins_states_render_bit_identically_with_models_yamaha_installed_via_draft5() {
    let items = all_shipped_yamaha_items();
    let plugins = [
        "org.oscairn.effects.reverb",
        "org.oscairn.effects.delay",
        "org.oscairn.effects.eq",
        "org.oscairn.effects.dynamics",
        "org.oscairn.effects.chorus",
        "org.oscairn.effects.tremolo-rotary",
        "org.oscairn.effects.amp-chain",
    ];
    let mut total_checked = 0usize;
    for plugin_id in plugins {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/states").join(plugin_id);
        let mut checked = 0usize;
        let mut versions: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
        versions.sort();
        let cid = CString::new(plugin_id).unwrap();
        for version in versions {
            let mut files: Vec<PathBuf> =
                std::fs::read_dir(&version).unwrap().map(|e| e.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "state")).collect();
            files.sort();
            for file in files {
                let bytes = std::fs::read(&file).unwrap();
                let draft5 = Draft5EffectHost::new(plugin_id, items.clone());
                assert!(draft5.load(&bytes), "draft-5 load failed: {}", file.display());
                let mut plain = Harness::new(&clap_entry, &cid, 48000.0, 4096).unwrap();
                assert!(plain.load(&bytes), "plain load failed: {}", file.display());
                let out_d5 = render_draft5(&draft5, 4096);
                let out_plain = render_harness(&mut plain, 4096);
                assert_eq!(out_d5, out_plain, "draft-5 render differed from plain render for {}", file.display());
                checked += 1;
            }
        }
        assert!(checked > 0, "expected saved test states for {plugin_id}");
        total_checked += checked;
    }
    assert!(total_checked > 0);
}

#[test]
fn slice10_amp_builtin_oscairn_selects_processes_and_stays_allocation_free() {
    let items = shipped_yamaha_bridge_items(&AMP_SPEC);
    let h = Draft5EffectHost::new("org.oscairn.effects.amp-chain", items);
    h.set_item(DEFAULT_MODEL_PICKER_ID, AMP_MODEL_FORMAT, None).unwrap();

    let mut il = vec![0.1f32; 64];
    let mut ir = vec![-0.1f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    THREAD_ALLOCS.with(|c| c.set(0));
    COUNT_THIS_THREAD.with(|c| c.set(true));
    h.process_block(&mut il, &mut ir, &mut ol, &mut or);
    COUNT_THIS_THREAD.with(|c| c.set(false));
    assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "Amp NULL swap allocated");
    h.on_main_thread();
    assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "built-in Amp must report get_item -> false");

    let saved = h.save();
    let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
    let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
    assert_eq!(choice.model_id, "org.oscairn.amp-chain.oscairn-amp");
    assert_eq!(choice.effect_type, 0);

    let frames = 4096;
    let out = render_draft5(&h, frames);
    let input = test_signal(frames);
    assert!(out.iter().flatten().all(|x| x.is_finite()));
    assert!(out.iter().flatten().any(|&x| x != 0.0), "built-in Amp produced silence");
    let changed = (16..frames).any(|i| (out[0][i] - input[0][i - 16]).abs() > 1e-4 || (out[1][i] - input[1][i - 16]).abs() > 1e-4);
    assert!(changed, "built-in Amp is pass-through");
}

#[test]
fn slice10_chorus_builtin_models_select_without_yamaha_and_stay_allocation_free() {
    let cases = [
        (0, "org.oscairn.chorus.oscairn-chorus", "1=1\n2=0\n256=8\n257=127\n258=0\n259=10\n267=63\n268=1\n"),
        (1, "org.oscairn.chorus.oscairn-dual-modulator", "1=3\n2=1\n768=8\n769=127\n770=127\n771=0\n772=10\n780=63\n781=1\n"),
        (2, "org.oscairn.chorus.oscairn-detune", "1=5\n2=2\n1280=50\n1281=0\n1282=0\n1283=63\n1288=63\n"),
    ];
    for (effect_type, model_id, parameters) in cases {
        let h = Draft5EffectHost::new("org.oscairn.effects.chorus", Vec::new());
        let state = format!("oscairn-effects-1 org.oscairn.effects.chorus\n{parameters}");
        assert!(h.load(state.as_bytes()), "chorus state must load for Type {effect_type}");
        h.set_item(DEFAULT_MODEL_PICKER_ID, CHORUS_MODEL_FORMAT, None).unwrap();
        let mut zeros_l = [0.0f32; 64];
        let mut zeros_r = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        h.process_block(&mut zeros_l, &mut zeros_r, &mut out_l, &mut out_r);
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "Chorus NULL swap allocated for Type {effect_type}");
        h.on_main_thread();
        assert!(h.get_item(DEFAULT_MODEL_PICKER_ID).is_none(), "built-in Chorus must report get_item -> false");
        assert_eq!(h.param_value(TYPE_PARAM_ID), effect_type as f64);
        let saved = h.save();
        let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
        let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
        assert_eq!(choice.model_id, model_id);
        assert_eq!(choice.effect_type, effect_type);
        let out = render_draft5(&h, 4096);
        assert!(out.iter().flatten().all(|x| x.is_finite()));
        assert!(out.iter().flatten().any(|&x| x != 0.0), "built-in Chorus produced silence for Type {effect_type}");
    }
}

/// The item chosen on a plugin that is not processing, before or after activation, is the one that plays, whatever main
/// thread calls and restarts come before the next block.
#[test]
fn a_choice_made_while_not_processing_stays() {
    for spec in ALL_BRIDGE_SPECS {
        let picker = if spec.plugin_id == TREMOLO_SPEC.plugin_id { TREMOLO_ROTARY_TREMOLO_PICKER_ID } else { DEFAULT_MODEL_PICKER_ID };
        let items = shipped_yamaha_bridge_items(spec);
        for item in &items {
            for active in [true, false] {
                let what = format!("{}, active: {active}", item.id);
                let h = Draft5EffectHost::new(spec.plugin_id, items.clone());
                // SAFETY: the plugin's own functions, on this thread, in the order CLAP asks for.
                let (stop, restart) = unsafe {
                    let p = &*h.plugin;
                    (
                        || {
                            p.stop_processing.unwrap()(p);
                            if !active {
                                p.deactivate.unwrap()(p);
                            }
                        },
                        || {
                            if active {
                                p.deactivate.unwrap()(p);
                            }
                            assert!(p.activate.unwrap()(p, 48000.0, 1, 4096) && p.start_processing.unwrap()(p));
                        },
                    )
                };
                stop();
                h.set_item(picker, spec.format, Some(&make_oscairn_item(item))).unwrap();
                let chosen = Some((item.id.clone(), item.sha256.clone()));
                h.on_main_thread();
                assert_eq!(h.get_item(picker), chosen, "{what}, after a main-thread call");
                restart();
                h.on_main_thread();
                assert_eq!(h.get_item(picker), chosen, "{what}, after a restart");
                let got = render_draft5(&h, 1024);
                h.on_main_thread();
                assert_eq!(h.get_item(picker), chosen, "{what}, after playing");
                let want = Draft5EffectHost::new(spec.plugin_id, items.clone());
                want.set_item(picker, spec.format, Some(&make_oscairn_item(item))).unwrap();
                assert_eq!(got, render_draft5(&want, 1024), "{what}: another model plays");
            }
        }
    }
}

/// A choice waiting for the audio thread is not lost to a main-thread call, and a Type set after it wins.
#[test]
fn a_waiting_choice_survives_a_main_thread_call_and_yields_to_a_later_type() {
    let items = shipped_yamaha_bridge_items(&REVERB_SPEC);
    let plate = items.iter().find(|i| i.id == "org.oscairn.reverb.yamaha-hd-plate").unwrap();
    let h = Draft5EffectHost::new(REVERB_SPEC.plugin_id, items.clone());
    h.set_item(DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_FORMAT, Some(&make_oscairn_item(plate))).unwrap();
    h.on_main_thread();
    assert_eq!(h.get_item(DEFAULT_MODEL_PICKER_ID), Some((plate.id.clone(), plate.sha256.clone())));

    let mut later = Harness::new(&clap_entry, c"org.oscairn.effects.reverb", 48000.0, 4096).unwrap();
    // SAFETY: the item-choice table of a live plugin, called with valid strings and one item on the main thread.
    unsafe {
        let choice = later.extension::<OscairnPluginItemChoice>(OSCAIRN_EXT_ITEM_CHOICE.to_bytes_with_nul()).unwrap();
        let (picker, ty) = (CString::new(DEFAULT_MODEL_PICKER_ID).unwrap(), CString::new(REVERB_MODEL_FORMAT).unwrap());
        assert!(choice.set_item.unwrap()(later.plugin(), picker.as_ptr(), ty.as_ptr(), &make_oscairn_item(plate), null_mut(), 0));
    }
    let (mut i, mut o) = (vec![vec![0.0f32; 64]; 2], vec![vec![0.0f32; 64]; 2]);
    later.process(&mut i, &mut o, &[oscairn_plugin::testing::Send::Param { time: 0, id: TYPE_PARAM_ID, value: 1.0 }]);
    later.main_thread();
    let saved = later.save().unwrap();
    let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
    assert_eq!(decode_state_model_body(&saved[pos..]).unwrap().unwrap().effect_type, 1);
}

/// Every `(item id, Type, built-in id)`: the item selects, saves and loads, clearing it leaves the Type's built-in model,
/// and neither allocates on the audio thread.
fn models_select_save_and_stay_allocation_free(spec: &BridgeFormatSpec, rows: &[(&str, u32, &str)]) {
    let plugin = spec.plugin_id;
    let picker = if plugin == TREMOLO_SPEC.plugin_id { TREMOLO_ROTARY_TREMOLO_PICKER_ID } else { DEFAULT_MODEL_PICKER_ID };
    let mut items = shipped_yamaha_bridge_items(spec);
    items.extend(shipped_bridge_items("Models-Roland", spec));
    let no_alloc = |h: &Draft5EffectHost, what: &str| {
        let (mut il, mut ir, mut ol, mut or) = ([0.1f32; 64], [-0.1f32; 64], [0.0f32; 64], [0.0f32; 64]);
        THREAD_ALLOCS.with(|c| c.set(0));
        COUNT_THIS_THREAD.with(|c| c.set(true));
        for _ in 0..64 {
            h.process_block(&mut il, &mut ir, &mut ol, &mut or);
        }
        COUNT_THIS_THREAD.with(|c| c.set(false));
        assert_eq!(THREAD_ALLOCS.with(std::cell::Cell::get), 0, "{what} allocated on the audio thread");
        h.on_main_thread();
    };
    // The vocoder is one Type and has no parameter for it.
    let type_is = |h: &Draft5EffectHost, t: u32| assert!(plugin == VOCODER_SPEC.plugin_id || h.param_value(TYPE_PARAM_ID) == t as f64);
    let audible = |h: &Draft5EffectHost, what: &str| {
        let out = render_draft5(h, 4096);
        assert!(out.iter().flatten().all(|x| x.is_finite()), "{what}");
        let input = test_signal(4096);
        // The Stereo Optimizer's bands add up to the sound itself until one is moved.
        let changed = (16..4096).any(|i| (out[0][i] - input[0][i - 16]).abs() > 1e-3);
        assert!(changed || what.contains("optimizer"), "{what} is pass-through");
        out
    };
    for &(id, effect_type, built_in) in rows {
        let item = items.iter().find(|i| i.id == id).unwrap();
        let h = Draft5EffectHost::new(plugin, items.clone());
        h.set_item(picker, spec.format, Some(&make_oscairn_item(item))).unwrap();
        no_alloc(&h, id);
        assert_eq!(h.get_item(picker), Some((item.id.clone(), item.sha256.clone())));
        type_is(&h, effect_type);
        audible(&h, id);

        let loaded = Draft5EffectHost::new(plugin, items.clone());
        assert!(loaded.load(&h.save()), "{id}");
        no_alloc(&loaded, id);
        assert_eq!(loaded.get_item(picker), Some((item.id.clone(), item.sha256.clone())), "{id} after load");
        type_is(&loaded, effect_type);

        h.set_item(picker, spec.format, None).unwrap();
        no_alloc(&h, built_in);
        assert!(h.get_item(picker).is_none());
        type_is(&h, effect_type);
        let saved = h.save();
        let pos = saved.windows(STATE_MODEL_MAGIC.len()).position(|w| w == STATE_MODEL_MAGIC).unwrap();
        let choice = decode_state_model_body(&saved[pos..]).unwrap().unwrap();
        assert_eq!((choice.effect_type, choice.model_id), (effect_type, built_in));
        audible(&h, built_in);
    }
}

#[test]
fn chorus_types_without_a_mode_select_save_and_stay_allocation_free() {
    models_select_save_and_stay_allocation_free(
        &CHORUS_SPEC,
        &[
            ("org.oscairn.chorus.yamaha-vcm-flanger", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.yamaha-classic-flanger", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.yamaha-tempo-flanger", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.yamaha-vcm-phaser-stereo", 4, "org.oscairn.chorus.oscairn-phaser"),
            ("org.oscairn.chorus.yamaha-vcm-phaser-mono", 4, "org.oscairn.chorus.oscairn-phaser"),
            ("org.oscairn.chorus.yamaha-pitch-change", 5, "org.oscairn.chorus.oscairn-pitch-shifter"),
            ("org.oscairn.chorus.yamaha-tech-modulation", 6, "org.oscairn.chorus.oscairn-tech-modulation"),
            ("org.oscairn.chorus.roland-juno-106-chorus", 7, "org.oscairn.chorus.oscairn-synth-chorus"),
            ("org.oscairn.chorus.roland-ce-1", 8, "org.oscairn.chorus.oscairn-pedal-chorus"),
            ("org.oscairn.chorus.roland-sdd-320", 9, "org.oscairn.chorus.oscairn-dimension"),
            ("org.oscairn.chorus.yamaha-dynamic-flanger", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.yamaha-tempo-phaser", 4, "org.oscairn.chorus.oscairn-phaser"),
            ("org.oscairn.chorus.yamaha-dynamic-phaser", 4, "org.oscairn.chorus.oscairn-phaser"),
            ("org.oscairn.chorus.yamaha-gs1-ensemble-tremolo", 10, "org.oscairn.chorus.oscairn-ensemble-tremolo"),
            ("org.oscairn.chorus.yamaha-control-flanger", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.yamaha-control-phaser", 4, "org.oscairn.chorus.oscairn-phaser"),
        ],
    );
}

#[test]
fn tremolo_types_without_a_mode_select_save_and_stay_allocation_free() {
    models_select_save_and_stay_allocation_free(
        &TREMOLO_SPEC,
        &[
            ("org.oscairn.tremolo.yamaha-ring-modulator", 3, "org.oscairn.tremolo-rotary.oscairn-ring-modulator"),
            ("org.oscairn.tremolo.yamaha-dynamic-ring-modulator", 4, "org.oscairn.tremolo-rotary.oscairn-dynamic-ring-modulator"),
            ("org.oscairn.tremolo.yamaha-cs-ring-modulator", 5, "org.oscairn.tremolo-rotary.oscairn-envelope-ring-modulator"),
            ("org.oscairn.tremolo.yamaha-auto-synth", 6, "org.oscairn.tremolo-rotary.oscairn-auto-synth"),
            ("org.oscairn.tremolo.yamaha-spiralizer-p", 7, "org.oscairn.tremolo-rotary.oscairn-spiral-phaser"),
            ("org.oscairn.tremolo.yamaha-tempo-spiralizer-p", 7, "org.oscairn.tremolo-rotary.oscairn-spiral-phaser"),
            ("org.oscairn.tremolo.yamaha-spiralizer-f", 8, "org.oscairn.tremolo-rotary.oscairn-spiral-flanger"),
            ("org.oscairn.tremolo.yamaha-tempo-spiralizer-f", 8, "org.oscairn.tremolo-rotary.oscairn-spiral-flanger"),
        ],
    );
}

#[test]
fn vocoder_model_selects_saves_and_stays_allocation_free() {
    models_select_save_and_stay_allocation_free(&VOCODER_SPEC, &[("org.oscairn.vocoder.yamaha-vocoder", 0, "org.oscairn.vocoder.oscairn-vocoder")]);
}

#[test]
fn amp_chain_effects_select_save_and_stay_allocation_free() {
    models_select_save_and_stay_allocation_free(
        &AMP_SPEC,
        &[
            ("org.oscairn.amp.yamaha-lo-fi", 2, "org.oscairn.amp-chain.oscairn-lo-fi"),
            ("org.oscairn.amp.yamaha-harmonic-enhancer", 3, "org.oscairn.amp-chain.oscairn-harmonic-enhancer"),
            ("org.oscairn.amp.yamaha-comp-distortion-delay", 9, "org.oscairn.amp-chain.oscairn-comp-distortion-delay"),
            ("org.oscairn.amp.yamaha-comp-distortion", 10, "org.oscairn.amp-chain.oscairn-comp-distortion"),
            ("org.oscairn.amp.yamaha-bit-crusher", 11, "org.oscairn.amp-chain.oscairn-bit-crusher"),
            ("org.oscairn.amp.yamaha-wave-folder", 12, "org.oscairn.amp-chain.oscairn-wave-folder"),
            ("org.oscairn.amp.yamaha-noisy", 13, "org.oscairn.amp-chain.oscairn-modulated-drive"),
            ("org.oscairn.amp.yamaha-digital-turntable", 14, "org.oscairn.amp-chain.oscairn-turntable"),
            ("org.oscairn.amp.yamaha-vcm-mini-booster", 15, "org.oscairn.amp-chain.oscairn-booster"),
            ("org.oscairn.amp.yamaha-amp-simulator-2", 8, "org.oscairn.amp-chain.oscairn-amp-simulator"),
            ("org.oscairn.amp.yamaha-us-high-gain", 6, "org.oscairn.amp-chain.oscairn-lead-stack"),
            ("org.oscairn.amp.yamaha-british-legend", 6, "org.oscairn.amp-chain.oscairn-lead-stack"),
            ("org.oscairn.amp.yamaha-multi-fx-full", 0, "org.oscairn.amp-chain.oscairn-amp"),
        ],
    );
}

#[test]
fn control_filter_models_select_save_and_stay_allocation_free() {
    models_select_save_and_stay_allocation_free(
        &EQ_SPEC,
        &[
            ("org.oscairn.eq.yamaha-control-filter", 1, "org.oscairn.eq.oscairn-control-filter"),
            ("org.oscairn.eq.yamaha-vcm-mini-filter", 2, "org.oscairn.eq.oscairn-mini-filter"),
            ("org.oscairn.eq.yamaha-vcm-auto-wah", 3, "org.oscairn.eq.oscairn-auto-wah"),
            ("org.oscairn.eq.yamaha-vcm-touch-wah", 4, "org.oscairn.eq.oscairn-touch-wah"),
            ("org.oscairn.eq.yamaha-vcm-pedal-wah", 5, "org.oscairn.eq.oscairn-pedal-wah"),
            ("org.oscairn.eq.yamaha-dynamic-filter", 6, "org.oscairn.eq.oscairn-dynamic-filter"),
            ("org.oscairn.eq.yamaha-talking-modulator", 7, "org.oscairn.eq.oscairn-talking-modulator"),
            ("org.oscairn.eq.yamaha-isolator", 8, "org.oscairn.eq.oscairn-isolator"),
            ("org.oscairn.eq.yamaha-stereophonic-optimizer", 9, "org.oscairn.eq.oscairn-stereo-optimizer"),
            ("org.oscairn.eq.yamaha-presence", 10, "org.oscairn.eq.oscairn-presence"),
        ],
    );
}

#[test]
fn roland_data_driven_models_select_save_validate_and_stay_allocation_free() {
    models_select_save_and_stay_allocation_free(&DELAY_SPEC, &[("org.oscairn.delay.roland-re-201-space-echo", 4, "org.oscairn.delay.oscairn-analog-delay")]);
    models_select_save_and_stay_allocation_free(
        &CHORUS_SPEC,
        &[
            ("org.oscairn.chorus.roland-sbf-325", 3, "org.oscairn.chorus.oscairn-flanger"),
            ("org.oscairn.chorus.roland-ph-1", 4, "org.oscairn.chorus.oscairn-phaser"),
        ],
    );
    models_select_save_and_stay_allocation_free(
        &AMP_SPEC,
        &[
            ("org.oscairn.amp.roland-jc-120-clean", 1, "org.oscairn.amp-chain.oscairn-clean-combo"),
            ("org.oscairn.amp.boss-od-1", 10, "org.oscairn.amp-chain.oscairn-comp-distortion"),
            ("org.oscairn.amp.boss-ds-1", 10, "org.oscairn.amp-chain.oscairn-comp-distortion"),
        ],
    );

    // Every new Roland data-driven model must carry a parsed voicing block.
    for (spec, file) in [
        (&DELAY_SPEC, "Roland RE-201 Space Echo.odelay-model/model.json"),
        (&CHORUS_SPEC, "Roland SBF-325 Stereo Flanger.ochorus-model/model.json"),
        (&CHORUS_SPEC, "Roland PH-1 Phaser.ochorus-model/model.json"),
        (&AMP_SPEC, "Roland JC-120 Clean.oamp-model/model.json"),
        (&AMP_SPEC, "Boss OD-1 Overdrive.oamp-model/model.json"),
        (&AMP_SPEC, "Boss DS-1 Distortion.oamp-model/model.json"),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Roland").join(file);
        let parsed = effect_model::read(spec, &path).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(parsed.voicing.is_some(), "{file} must parse a data-driven voicing block");
    }

    // Compiled-only bridge kernels must refuse a `voicing` block.
    let bad_reverb = r#"{
        "format": "org.oscairn.effects.reverb-model",
        "version": 1,
        "info": { "id": "org.oscairn.reverb.yamaha-spx-hall", "name": "Yamaha SPX Hall", "fits": { "type": 0 } },
        "type": "Hall",
        "kernel": "tank-hall-b",
        "voicing": {}
    }"#;
    assert!(effect_model::parse(&REVERB_SPEC, bad_reverb, "bad-voicing").is_err());

    // Out-of-range voicing parameter must be refused.
    let bad_od = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Models-Roland/Boss OD-1 Overdrive.oamp-model/model.json"))
        .unwrap()
        .replace("0.28", "9.99");
    assert!(effect_model::parse(&AMP_SPEC, &bad_od, "bad-od-range").is_err());
}
