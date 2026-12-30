// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn's effects as CLAP plugins (oscairn/oscairn#445), on the Oscairn plugin SDK. The signal paths are the
//! kernels of `oscairn-effects-dsp`; this crate is the host glue: parameter tables, modes, block framing, state.
mod denormals;
pub mod effect_model;
mod modes;
mod oscairn_delay;
mod rotary;
pub mod rotary_model;
mod tables;
mod text;

pub use effect_model::{DEFAULT_MODEL_PICKER_ID, REVERB_MODEL_PICKER_ID, TREMOLO_ROTARY_ROTARY_PICKER_ID, TREMOLO_ROTARY_TREMOLO_PICKER_ID};
pub use modes::{
    built_in_model_for_type, decode_state_model_body, default_model_for_type, legacy_mode_mapping, model_by_id, models, AmpChainFx, ChorusFx, DelayFx,
    DynamicsFx, EqFx, LegacyModeMapping, ModelEntry, ReverbFx, StateModelChoice, TremoloRotaryFx, VocoderFx, MODE_PARAM_ID, STATE_MODEL_MAGIC, TYPE_PARAM_ID,
};
pub use oscairn_delay::OscairnDelay;
pub use rotary::OscairnRotary;

use effect_model::PluginModelSpec;
use modes::{ModeItemChoiceBridge, ModelSelection, Sha256};
use oscairn_plugin::clap_sys::entry::clap_plugin_entry;
use oscairn_plugin::clap_sys::events::{
    clap_event_header, clap_event_param_value, clap_input_events, clap_output_events, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE,
};
use oscairn_plugin::clap_sys::ext::audio_ports::{clap_audio_port_info, clap_plugin_audio_ports, CLAP_EXT_AUDIO_PORTS};
use oscairn_plugin::clap_sys::ext::latency::{clap_plugin_latency, CLAP_EXT_LATENCY};
use oscairn_plugin::clap_sys::ext::log::{clap_host_log, CLAP_EXT_LOG, CLAP_LOG_ERROR};
use oscairn_plugin::clap_sys::ext::params::{
    clap_host_params, clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS, CLAP_PARAM_RESCAN_INFO, CLAP_PARAM_RESCAN_VALUES,
};
use oscairn_plugin::clap_sys::ext::state::{clap_host_state, clap_plugin_state, CLAP_EXT_STATE};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use oscairn_plugin::clap_sys::process::{clap_process, clap_process_status};
use oscairn_plugin::clap_sys::stream::{clap_istream, clap_ostream};
use oscairn_plugin::sys;
use oscairn_plugin::{Class, Factory, CLAP_VERSION};
use rotary::RotaryBridge;
use rotary_model::{item_text, OscairnItem, RotaryModel, BUILT_IN_ID, FORMAT as ROTARY_MODEL_FORMAT, VERSION as ROTARY_MODEL_VERSION};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// Oscairn's plugin item-choice extension, `oscairn.item-choice/draft-1` (oscairn-clap `assets.h`, RFC 0052).
pub const OSCAIRN_EXT_ITEM_CHOICE: &CStr = c"oscairn.item-choice/draft-1";
/// The `item-picker` element's id in `Layouts/org.oscairn.rotary/layout.json`.
pub const ROTARY_MODEL_PICKER_ID: &str = "model";

/// `oscairn_plugin_item_choice_t` of `assets.h` (RFC 0052).
#[repr(C)]
pub struct OscairnPluginItemChoice {
    pub set_item: Option<
        unsafe extern "C" fn(
            plugin: *const clap_plugin,
            picker: *const c_char,
            type_: *const c_char,
            item: *const OscairnItem,
            message: *mut c_char,
            message_capacity: u32,
        ) -> bool,
    >,
    pub get_item: Option<unsafe extern "C" fn(plugin: *const clap_plugin, picker: *const c_char, id: *mut c_char, sha256: *mut c_char) -> bool>,
}

/// The plugin binary's path, captured from `clap_entry.init` for `Oscairn Rotary/Models` fallback discovery.
static PLUGIN_PATH: OnceLock<PathBuf> = OnceLock::new();

type RotaryInitResult = (Vec<String>, Arc<RotaryBridge>);

thread_local! {
    /// Host pointer during `OscairnRotary::new` / `ModeFx::new` so they can query `oscairn.assets`.
    static CURRENT_HOST: Cell<*const clap_host> = const { Cell::new(null()) };
    /// Stack slot populated by `report_rotary_init` during `rotary_init`. All thread-locals hold `Copy`
    /// raw pointers (`!needs_drop`) so the `.clap` shared library registers no `__cxa_thread_atexit_impl`
    /// destructor on Linux.
    static ROTARY_INIT_OUT: Cell<*mut Option<RotaryInitResult>> = const { Cell::new(null_mut()) };
    /// Stack slot populated by `report_mode_init` during `mode_init`.
    static MODE_INIT_OUT: Cell<*mut Option<Arc<ModeItemChoiceBridge>>> = const { Cell::new(null_mut()) };
}

const _: () = {
    assert!(!std::mem::needs_drop::<Cell<*const clap_host>>());
    assert!(!std::mem::needs_drop::<Cell<*mut Option<RotaryInitResult>>>());
    assert!(!std::mem::needs_drop::<Cell<*mut Option<Arc<ModeItemChoiceBridge>>>>());
};

pub(crate) fn current_host() -> *const clap_host {
    CURRENT_HOST.with(Cell::get)
}

pub(crate) fn plugin_path() -> Option<&'static Path> {
    PLUGIN_PATH.get().map(PathBuf::as_path)
}

pub(crate) fn report_rotary_init(names: Vec<String>, bridge: Arc<RotaryBridge>) {
    let out = ROTARY_INIT_OUT.with(Cell::get);
    if !out.is_null() {
        // SAFETY: `out` points to the stack-local `Option<RotaryInitResult>` in `rotary_init` on this thread.
        unsafe { *out = Some((names, bridge)) };
    }
}

pub(crate) fn report_mode_init(bridge: Arc<ModeItemChoiceBridge>) {
    let out = MODE_INIT_OUT.with(Cell::get);
    if !out.is_null() {
        // SAFETY: `out` points to the stack-local `Option<Arc<ModeItemChoiceBridge>>` in `mode_init` on this thread.
        unsafe { *out = Some(bridge) };
    }
}

static SDK_FACTORY: Factory = Factory::new(&[
    Class::of::<ReverbFx>(),
    Class::of::<EqFx>(),
    Class::of::<DelayFx>(),
    Class::of::<DynamicsFx>(),
    Class::of::<TremoloRotaryFx>(),
    Class::of::<ChorusFx>(),
    Class::of::<AmpChainFx>(),
    Class::of::<OscairnDelay>(),
    Class::of::<OscairnRotary>(),
    Class::of::<VocoderFx>(),
]);

unsafe fn sdk_factory() -> *const clap_plugin_factory {
    // SAFETY: `CLAP_PLUGIN_FACTORY_ID` is a valid NUL-terminated CLAP factory id.
    unsafe { SDK_FACTORY.get(CLAP_PLUGIN_FACTORY_ID.as_ptr()) }.cast::<clap_plugin_factory>()
}

static WRAP_FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(wrap_get_plugin_count),
    get_plugin_descriptor: Some(wrap_get_plugin_descriptor),
    create_plugin: Some(wrap_create_plugin),
};

unsafe extern "C" fn wrap_get_plugin_count(_f: *const clap_plugin_factory) -> u32 {
    // SAFETY: forwarding to the SDK's static factory.
    unsafe { (*sdk_factory()).get_plugin_count.map_or(0, |f| f(sdk_factory())) }
}

unsafe extern "C" fn wrap_get_plugin_descriptor(_f: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    // SAFETY: forwarding to the SDK's static factory.
    unsafe { (*sdk_factory()).get_plugin_descriptor.map_or(null(), |f| f(sdk_factory(), index)) }
}

unsafe extern "C" fn wrap_create_plugin(_f: *const clap_plugin_factory, host: *const clap_host, id: *const c_char) -> *const clap_plugin {
    // SAFETY: forwarding to the SDK's static factory with the host's arguments.
    let inner = unsafe { (*sdk_factory()).create_plugin.map_or(null(), |f| f(sdk_factory(), host, id)) };
    if inner.is_null() || id.is_null() {
        return inner;
    }
    // SAFETY: `id` is a valid NUL-terminated CLAP plugin id.
    let cid = unsafe { CStr::from_ptr(id) };
    if let Some(spec) = cid.to_str().ok().and_then(effect_model::plugin_spec) {
        let wrapped = Box::new(ModeItemChoicePlugin {
            raw: clap_plugin {
                // SAFETY: `inner` is valid and just created by the SDK factory.
                desc: unsafe { (*inner).desc },
                plugin_data: null_mut(),
                init: Some(mode_init),
                destroy: Some(mode_destroy),
                activate: Some(mode_activate),
                deactivate: Some(mode_deactivate),
                start_processing: Some(mode_start_processing),
                stop_processing: Some(mode_stop_processing),
                reset: Some(mode_reset),
                process: Some(mode_process),
                get_extension: Some(mode_get_extension),
                on_main_thread: Some(mode_on_main_thread),
            },
            inner,
            host,
            spec,
            inner_params: null(),
            inner_state: null(),
            inner_audio_ports: null(),
            inner_ui: null(),
            inner_memory: null(),
            inner_latency: null(),
            host_params: null(),
            host_state: null(),
            host_log: null(),
            bridge: None,
            processing: AtomicBool::new(false),
        });
        return Box::into_raw(wrapped).cast::<clap_plugin>();
    }
    if cid != c"org.oscairn.rotary" {
        return inner;
    }
    let wrapped = Box::new(RotaryPlugin {
        raw: clap_plugin {
            // SAFETY: `inner` is valid and just created by the SDK factory.
            desc: unsafe { (*inner).desc },
            plugin_data: null_mut(),
            init: Some(rotary_init),
            destroy: Some(rotary_destroy),
            activate: Some(rotary_activate),
            deactivate: Some(rotary_deactivate),
            start_processing: Some(rotary_start_processing),
            stop_processing: Some(rotary_stop_processing),
            reset: Some(rotary_reset),
            process: Some(rotary_process),
            get_extension: Some(rotary_get_extension),
            on_main_thread: Some(rotary_on_main_thread),
        },
        inner,
        host,
        inner_params: null(),
        inner_state: null(),
        inner_audio_ports: null(),
        inner_ui: null(),
        inner_memory: null(),
        host_params: null(),
        host_state: null(),
        host_log: null(),
        model_names: Vec::new(),
        bridge: None,
        processing: AtomicBool::new(false),
    });
    Box::into_raw(wrapped).cast::<clap_plugin>()
}

/// Thin wrapper around `OscairnRotary`'s `clap_plugin` so `init` passes the raw host pointer
/// (for `oscairn.assets`), `clap_plugin_params` reports the dynamic model list count and display
/// names, and `oscairn.item-choice/draft-1` (`set_item`/`get_item`) switches models lock-free.
/// Every extension `OscairnRotary` exposes is forwarded with `w.inner` so no SDK callback ever
/// receives the wrapper pointer.
#[repr(C)]
struct RotaryPlugin {
    raw: clap_plugin,
    inner: *const clap_plugin,
    host: *const clap_host,
    inner_params: *const clap_plugin_params,
    inner_state: *const clap_plugin_state,
    inner_audio_ports: *const clap_plugin_audio_ports,
    inner_ui: *const sys::oscairn_plugin_ui,
    inner_memory: *const sys::oscairn_plugin_memory,
    host_params: *const clap_host_params,
    host_state: *const clap_host_state,
    host_log: *const clap_host_log,
    model_names: Vec<String>,
    bridge: Option<Arc<RotaryBridge>>,
    processing: AtomicBool,
}

unsafe extern "C" fn rotary_init(p: *const clap_plugin) -> bool {
    // SAFETY: `p` is a `RotaryPlugin` created by `wrap_create_plugin`, called on the main thread.
    let w = unsafe { &mut *(p as *mut RotaryPlugin) };
    if let Some(get) = unsafe { w.host.as_ref() }.and_then(|h| h.get_extension) {
        w.host_params = unsafe { get(w.host, CLAP_EXT_PARAMS.as_ptr()) }.cast();
        w.host_state = unsafe { get(w.host, CLAP_EXT_STATE.as_ptr()) }.cast();
        w.host_log = unsafe { get(w.host, CLAP_EXT_LOG.as_ptr()) }.cast();
    }
    struct InitGuard;
    impl Drop for InitGuard {
        fn drop(&mut self) {
            CURRENT_HOST.with(|c| c.set(null()));
            ROTARY_INIT_OUT.with(|c| c.set(null_mut()));
        }
    }
    let mut init_out: Option<RotaryInitResult> = None;
    CURRENT_HOST.with(|c| c.set(w.host));
    ROTARY_INIT_OUT.with(|c| c.set(std::ptr::from_mut(&mut init_out)));
    let _guard = InitGuard;
    // SAFETY: forwarding `init` to the inner SDK plugin.
    let ok = unsafe { (*w.inner).init.is_some_and(|f| f(w.inner)) };
    drop(_guard);
    if let Some((names, bridge)) = init_out {
        w.model_names = names;
        w.bridge = Some(bridge);
    }
    ok
}

unsafe extern "C" fn rotary_destroy(p: *const clap_plugin) {
    // SAFETY: `p` is a `RotaryPlugin` created by `wrap_create_plugin`, destroyed once by the host.
    let w = unsafe { Box::from_raw(p as *mut RotaryPlugin) };
    // SAFETY: destroying the inner SDK plugin before dropping the wrapper.
    unsafe {
        if let Some(f) = (*w.inner).destroy {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn rotary_activate(p: *const clap_plugin, rate: f64, min_frames: u32, max_frames: u32) -> bool {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner).activate.is_some_and(|f| f(w.inner, rate, min_frames, max_frames)) }
}

unsafe extern "C" fn rotary_deactivate(p: *const clap_plugin) {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe {
        if let Some(f) = (*w.inner).deactivate {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn rotary_start_processing(p: *const clap_plugin) -> bool {
    // SAFETY: forwarding to the inner SDK plugin; `processing` is atomic so no `&mut` alias with main thread.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    let ok = unsafe { (*w.inner).start_processing.is_some_and(|f| f(w.inner)) };
    if ok {
        w.processing.store(true, Ordering::Release);
    }
    ok
}

unsafe extern "C" fn rotary_stop_processing(p: *const clap_plugin) {
    // SAFETY: forwarding to the inner SDK plugin; `processing` is atomic so no `&mut` alias with main thread.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    w.processing.store(false, Ordering::Release);
    unsafe {
        if let Some(f) = (*w.inner).stop_processing {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn rotary_reset(p: *const clap_plugin) {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe {
        if let Some(f) = (*w.inner).reset {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn rotary_process(p: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner).process.unwrap()(w.inner, process) }
}

unsafe extern "C" fn rotary_on_main_thread(p: *const clap_plugin) {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe {
        if let Some(f) = (*w.inner).on_main_thread {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn rotary_get_extension(p: *const clap_plugin, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    // SAFETY: `p` is a `RotaryPlugin` and `id` is a valid NUL-terminated extension id (main thread).
    let w = unsafe { &mut *(p as *mut RotaryPlugin) };
    let cid = unsafe { CStr::from_ptr(id) };
    let bytes = cid.to_bytes_with_nul();
    let fetch = |id: *const c_char| unsafe { (*w.inner).get_extension.map_or(null(), |f| f(w.inner, id)) };
    if cid == CLAP_EXT_PARAMS {
        if w.inner_params.is_null() {
            w.inner_params = fetch(id).cast();
        }
        return if w.inner_params.is_null() { null() } else { std::ptr::from_ref(&ROTARY_PARAMS).cast() };
    }
    if cid == CLAP_EXT_STATE {
        if w.inner_state.is_null() {
            w.inner_state = fetch(id).cast();
        }
        return if w.inner_state.is_null() { null() } else { std::ptr::from_ref(&ROTARY_STATE).cast() };
    }
    if cid == CLAP_EXT_AUDIO_PORTS {
        if w.inner_audio_ports.is_null() {
            w.inner_audio_ports = fetch(id).cast();
        }
        return if w.inner_audio_ports.is_null() { null() } else { std::ptr::from_ref(&ROTARY_AUDIO_PORTS).cast() };
    }
    if [sys::OSCAIRN_EXT_UI.as_slice(), sys::OSCAIRN_EXT_UI_DRAFT_5, sys::OSCAIRN_EXT_UI_DRAFT_4, sys::OSCAIRN_EXT_UI_DRAFT_3].contains(&bytes) {
        if w.inner_ui.is_null() {
            w.inner_ui = fetch(id).cast();
        }
        return if w.inner_ui.is_null() { null() } else { std::ptr::from_ref(&ROTARY_UI).cast() };
    }
    if bytes == sys::OSCAIRN_EXT_MEMORY {
        if w.inner_memory.is_null() {
            w.inner_memory = fetch(id).cast();
        }
        return if w.inner_memory.is_null() { null() } else { std::ptr::from_ref(&ROTARY_MEMORY).cast() };
    }
    if cid == OSCAIRN_EXT_ITEM_CHOICE {
        return std::ptr::from_ref(&ROTARY_ITEM_CHOICE).cast();
    }
    null()
}

/// Copy `text` into a C buffer of `cap` bytes, NUL-terminated and truncated at a UTF-8 boundary.
unsafe fn write_c_str(dst: *mut c_char, cap: usize, text: &str) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let mut n = text.len().min(cap - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    // SAFETY: caller guarantees `dst` is writable for `cap` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_bytes().as_ptr().cast::<c_char>(), dst, n);
        *dst.add(n) = 0;
    }
}

fn log_rotary_error(w: &RotaryPlugin, msg: &str) {
    let Some(func) = (unsafe { w.host_log.as_ref() }).and_then(|l| l.log) else { return };
    if let Ok(cmsg) = CString::new(msg) {
        // SAFETY: `func` takes the host pointer and a NUL-terminated string on the main thread.
        unsafe { func(w.host, CLAP_LOG_ERROR, cmsg.as_ptr()) };
    }
}

/// Flush the 9 rotor parameter defaults (ids 5..=13) into `w.inner` when not processing so
/// `clap_plugin_params.get_value` immediately reflects the chosen model's defaults.
unsafe fn flush_rotor_defaults(w: &mut RotaryPlugin, defaults: [f64; 9]) {
    if w.inner_params.is_null() {
        w.inner_params = unsafe { (*w.inner).get_extension.map_or(null(), |f| f(w.inner, CLAP_EXT_PARAMS.as_ptr())) }.cast();
    }
    let Some(flush) = (unsafe { w.inner_params.as_ref() }).and_then(|p| p.flush) else { return };
    let mut events = [clap_event_param_value {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: 0,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value: 0.0,
    }; 9];
    for (i, ev) in events.iter_mut().enumerate() {
        ev.param_id = 5 + i as u32;
        ev.value = defaults[i];
    }
    unsafe extern "C" fn ev_size(_list: *const clap_input_events) -> u32 {
        9
    }
    unsafe extern "C" fn ev_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
        let arr = unsafe { &*((*list).ctx as *const [clap_event_param_value; 9]) };
        std::ptr::from_ref(&arr[index as usize].header)
    }
    unsafe extern "C" fn out_push(_list: *const clap_output_events, _ev: *const clap_event_header) -> bool {
        true
    }
    let in_ev = clap_input_events { ctx: std::ptr::from_ref(&events).cast_mut().cast(), size: Some(ev_size), get: Some(ev_get) };
    let out_ev = clap_output_events { ctx: null_mut(), try_push: Some(out_push) };
    // SAFETY: called on the main thread while not processing.
    unsafe { flush(w.inner, &in_ev, &out_ev) };
}

static ROTARY_ITEM_CHOICE: OscairnPluginItemChoice = OscairnPluginItemChoice { set_item: Some(rotary_item_choice_set), get_item: Some(rotary_item_choice_get) };

unsafe extern "C" fn rotary_item_choice_set(
    p: *const clap_plugin,
    picker: *const c_char,
    type_: *const c_char,
    item: *const OscairnItem,
    message: *mut c_char,
    message_capacity: u32,
) -> bool {
    let refuse = |reason: &str| {
        unsafe { write_c_str(message, message_capacity as usize, reason) };
        false
    };
    if p.is_null() {
        return refuse("null plugin");
    }
    if picker.is_null() {
        return refuse("missing picker id");
    }
    let Ok(picker) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return refuse("invalid picker id");
    };
    if picker != ROTARY_MODEL_PICKER_ID {
        return refuse(&format!("unknown picker '{picker}'"));
    }
    if type_.is_null() {
        return refuse("missing item type");
    }
    let Ok(type_) = unsafe { CStr::from_ptr(type_) }.to_str() else {
        return refuse("invalid item type");
    };
    if type_ != ROTARY_MODEL_FORMAT {
        return refuse(&format!("unsupported item type '{type_}'"));
    }
    let w = unsafe { &mut *(p as *mut RotaryPlugin) };
    let Some(bridge) = w.bridge.clone() else {
        return refuse("plugin not initialized");
    };
    let chosen = if item.is_null() {
        RotaryModel::built_in()
    } else {
        let item = unsafe { &*item };
        if item.type_[0] != 0 {
            match item_text(&item.type_) {
                Some(ref t) if t == ROTARY_MODEL_FORMAT => {}
                _ => return refuse("item type does not match org.oscairn.effects.rotary-model"),
            }
        }
        if item.version > ROTARY_MODEL_VERSION as u32 {
            return refuse(&format!("unsupported rotary model version {}: this plugin reads version {ROTARY_MODEL_VERSION}", item.version));
        }
        let Some(id) = item_text(&item.id) else {
            return refuse("invalid rotary model item id");
        };
        if id.is_empty() || rotary_model::canonical_id(&id) == BUILT_IN_ID {
            return refuse("invalid rotary model item id");
        }
        let Some(sha256) = item_text(&item.sha256) else {
            return refuse("invalid rotary model item sha256");
        };
        let Some(path) = item_text(&item.path) else {
            return refuse("invalid rotary model item path");
        };
        if path.is_empty() {
            return refuse("empty rotary model item path");
        }
        let mut m = match rotary_model::read(Path::new(&path)) {
            Ok(m) if m.id == id => m,
            Ok(m) => {
                let e = format!("{path}: its id is {}, expected {id}", m.id);
                log_rotary_error(w, &format!("rotary model refused: {e}"));
                return refuse(&e);
            }
            Err(e) => {
                log_rotary_error(w, &format!("rotary model refused: {e}"));
                return refuse(&e);
            }
        };
        m.sha256 = sha256;
        m
    };
    bridge.set_from_choice(&chosen, true);
    if !w.processing.load(Ordering::Acquire) {
        unsafe { flush_rotor_defaults(w, chosen.defaults) };
    }
    if let Some(rescan) = unsafe { w.host_params.as_ref() }.and_then(|h| h.rescan) {
        unsafe { rescan(w.host, CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES) };
    }
    if let Some(mark_dirty) = unsafe { w.host_state.as_ref() }.and_then(|s| s.mark_dirty) {
        unsafe { mark_dirty(w.host) };
    }
    true
}

unsafe extern "C" fn rotary_item_choice_get(p: *const clap_plugin, picker: *const c_char, id: *mut c_char, sha256: *mut c_char) -> bool {
    if p.is_null() || picker.is_null() || id.is_null() || sha256.is_null() {
        return false;
    }
    let Ok(picker) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return false;
    };
    if picker != ROTARY_MODEL_PICKER_ID {
        return false;
    }
    let w = unsafe { &*(p as *const RotaryPlugin) };
    let Some(ref bridge) = w.bridge else {
        return false;
    };
    let Some((item_id, item_sha)) = bridge.active_item() else {
        return false;
    };
    unsafe {
        write_c_str(id, 65, &item_id);
        write_c_str(sha256, 65, &item_sha);
    }
    true
}

static ROTARY_STATE: clap_plugin_state = clap_plugin_state { save: Some(rs_save), load: Some(rs_load) };
unsafe extern "C" fn rs_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_state).save.is_some_and(|f| f(w.inner, stream)) }
}
unsafe extern "C" fn rs_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_state).load.is_some_and(|f| f(w.inner, stream)) }
}

static ROTARY_AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(rap_count), get: Some(rap_get) };
unsafe extern "C" fn rap_count(p: *const clap_plugin, is_input: bool) -> u32 {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_audio_ports).count.map_or(0, |f| f(w.inner, is_input)) }
}
unsafe extern "C" fn rap_get(p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_audio_ports).get.is_some_and(|f| f(w.inner, index, is_input, info)) }
}

static ROTARY_UI: sys::oscairn_plugin_ui =
    sys::oscairn_plugin_ui { param_hint: Some(rui_param_hint), algorithm: None, seconds: None, tab_count: None, tab: None, param_tab: None, value_icon: None };
unsafe extern "C" fn rui_param_hint(p: *const clap_plugin, param_id: u32, hint: *mut sys::oscairn_param_hint) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_ui).param_hint.is_some_and(|f| f(w.inner, param_id, hint)) }
}

static ROTARY_MEMORY: sys::oscairn_plugin_memory = sys::oscairn_plugin_memory { estimate: Some(rm_estimate), current: Some(rm_current) };
unsafe extern "C" fn rm_estimate(p: *const clap_plugin, rate: f64, max_frames: u32, out: *mut sys::oscairn_memory) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_memory).estimate.is_some_and(|f| f(w.inner, rate, max_frames, out)) }
}
unsafe extern "C" fn rm_current(p: *const clap_plugin, out: *mut sys::oscairn_memory) -> bool {
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_memory).current.is_some_and(|f| f(w.inner, out)) }
}

static ROTARY_PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(rp_count),
    get_info: Some(rp_get_info),
    get_value: Some(rp_get_value),
    value_to_text: Some(rp_value_to_text),
    text_to_value: Some(rp_text_to_value),
    flush: Some(rp_flush),
};

unsafe extern "C" fn rp_count(p: *const clap_plugin) -> u32 {
    // SAFETY: forwarding to the inner `clap_plugin_params`.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_params).count.map_or(0, |f| f(w.inner)) }
}

unsafe extern "C" fn rp_get_info(p: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    // SAFETY: forwarding to the inner `clap_plugin_params`, then clamping Model's max_value.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    let ok = unsafe { (*w.inner_params).get_info.is_some_and(|f| f(w.inner, index, info)) };
    if ok && !info.is_null() {
        let info = unsafe { &mut *info };
        if info.id == 1 {
            info.max_value = w.model_names.len().saturating_sub(1) as f64;
        }
    }
    ok
}

unsafe extern "C" fn rp_get_value(p: *const clap_plugin, param_id: u32, out_value: *mut f64) -> bool {
    // SAFETY: forwarding to the inner `clap_plugin_params`.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner_params).get_value.is_some_and(|f| f(w.inner, param_id, out_value)) }
}

unsafe extern "C" fn rp_value_to_text(p: *const clap_plugin, param_id: u32, value: f64, out_buffer: *mut c_char, out_capacity: u32) -> bool {
    // SAFETY: `p` is a `RotaryPlugin` and `out_buffer` has capacity `out_capacity` bytes.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    if param_id == 1 && !w.model_names.is_empty() && !out_buffer.is_null() && out_capacity > 0 {
        let idx = (value.round().max(0.0) as usize).min(w.model_names.len() - 1);
        let bytes = w.model_names[idx].as_bytes();
        let cap = out_capacity as usize;
        let mut n = bytes.len().min(cap - 1);
        while !w.model_names[idx].is_char_boundary(n) {
            n -= 1;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr().cast::<c_char>(), out_buffer, n);
            *out_buffer.add(n) = 0;
        }
        return true;
    }
    unsafe { (*w.inner_params).value_to_text.is_some_and(|f| f(w.inner, param_id, value, out_buffer, out_capacity)) }
}

unsafe extern "C" fn rp_text_to_value(p: *const clap_plugin, param_id: u32, text: *const c_char, out_value: *mut f64) -> bool {
    // SAFETY: `p` is a `RotaryPlugin`, `text` is a NUL-terminated string, `out_value` is writable.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    if param_id == 1 && !text.is_null() && !out_value.is_null() {
        if let Ok(s) = unsafe { CStr::from_ptr(text) }.to_str() {
            let trimmed = s.trim();
            if let Some(i) = w.model_names.iter().position(|n| n.eq_ignore_ascii_case(trimmed)) {
                unsafe { *out_value = i as f64 };
                return true;
            }
        }
    }
    unsafe { (*w.inner_params).text_to_value.is_some_and(|f| f(w.inner, param_id, text, out_value)) }
}

unsafe extern "C" fn rp_flush(p: *const clap_plugin, in_ev: *const clap_input_events, out_ev: *const clap_output_events) {
    // SAFETY: forwarding to the inner `clap_plugin_params`.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe {
        if let Some(f) = (*w.inner_params).flush {
            f(w.inner, in_ev, out_ev);
        }
    }
}

/// Generic thin wrapper around any `ModeFx<C>` `clap_plugin` wired on `oscairn.item-choice/draft-1`:
/// `init` passes the raw host pointer (for `oscairn.assets/draft-5` and `clap.log`), and
/// `oscairn.item-choice/draft-1` (`set_item`/`get_item`) switches models lock-free via `ModeItemChoiceBridge`.
#[repr(C)]
struct ModeItemChoicePlugin {
    raw: clap_plugin,
    inner: *const clap_plugin,
    host: *const clap_host,
    spec: &'static PluginModelSpec,
    inner_params: *const clap_plugin_params,
    inner_state: *const clap_plugin_state,
    inner_audio_ports: *const clap_plugin_audio_ports,
    inner_ui: *const sys::oscairn_plugin_ui,
    inner_memory: *const sys::oscairn_plugin_memory,
    inner_latency: *const clap_plugin_latency,
    host_params: *const clap_host_params,
    host_state: *const clap_host_state,
    host_log: *const clap_host_log,
    bridge: Option<Arc<ModeItemChoiceBridge>>,
    processing: AtomicBool,
}

unsafe extern "C" fn mode_init(p: *const clap_plugin) -> bool {
    // SAFETY: `p` is a `ModeItemChoicePlugin` created by `wrap_create_plugin`, called on the main thread.
    let w = unsafe { &mut *(p as *mut ModeItemChoicePlugin) };
    if let Some(get) = unsafe { w.host.as_ref() }.and_then(|h| h.get_extension) {
        w.host_params = unsafe { get(w.host, CLAP_EXT_PARAMS.as_ptr()) }.cast();
        w.host_state = unsafe { get(w.host, CLAP_EXT_STATE.as_ptr()) }.cast();
        w.host_log = unsafe { get(w.host, CLAP_EXT_LOG.as_ptr()) }.cast();
    }
    struct InitGuard;
    impl Drop for InitGuard {
        fn drop(&mut self) {
            CURRENT_HOST.with(|c| c.set(null()));
            MODE_INIT_OUT.with(|c| c.set(null_mut()));
        }
    }
    let mut init_out: Option<Arc<ModeItemChoiceBridge>> = None;
    CURRENT_HOST.with(|c| c.set(w.host));
    MODE_INIT_OUT.with(|c| c.set(std::ptr::from_mut(&mut init_out)));
    let _guard = InitGuard;
    // SAFETY: forwarding `init` to the inner SDK plugin.
    let ok = unsafe { (*w.inner).init.is_some_and(|f| f(w.inner)) };
    drop(_guard);
    if let Some(bridge) = init_out {
        w.bridge = Some(bridge);
    }
    ok
}

unsafe extern "C" fn mode_destroy(p: *const clap_plugin) {
    // SAFETY: `p` is a `ModeItemChoicePlugin` created by `wrap_create_plugin`, destroyed once by the host.
    let w = unsafe { Box::from_raw(p as *mut ModeItemChoicePlugin) };
    // SAFETY: destroying the inner SDK plugin before dropping the wrapper.
    unsafe {
        if let Some(f) = (*w.inner).destroy {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn mode_activate(p: *const clap_plugin, rate: f64, min_frames: u32, max_frames: u32) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner).activate.is_some_and(|f| f(w.inner, rate, min_frames, max_frames)) }
}

unsafe extern "C" fn mode_deactivate(p: *const clap_plugin) {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe {
        if let Some(f) = (*w.inner).deactivate {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn mode_start_processing(p: *const clap_plugin) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    let ok = unsafe { (*w.inner).start_processing.is_some_and(|f| f(w.inner)) };
    if ok {
        w.processing.store(true, Ordering::Release);
    }
    ok
}

unsafe extern "C" fn mode_stop_processing(p: *const clap_plugin) {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    w.processing.store(false, Ordering::Release);
    unsafe {
        if let Some(f) = (*w.inner).stop_processing {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn mode_reset(p: *const clap_plugin) {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe {
        if let Some(f) = (*w.inner).reset {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn mode_process(p: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner).process.unwrap()(w.inner, process) }
}

unsafe extern "C" fn mode_on_main_thread(p: *const clap_plugin) {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe {
        if let Some(f) = (*w.inner).on_main_thread {
            f(w.inner);
        }
    }
}

unsafe extern "C" fn mode_get_extension(p: *const clap_plugin, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    let w = unsafe { &mut *(p as *mut ModeItemChoicePlugin) };
    let cid = unsafe { CStr::from_ptr(id) };
    let bytes = cid.to_bytes_with_nul();
    let fetch = |id: *const c_char| unsafe { (*w.inner).get_extension.map_or(null(), |f| f(w.inner, id)) };
    if cid == CLAP_EXT_PARAMS {
        if w.inner_params.is_null() {
            w.inner_params = fetch(id).cast();
        }
        return if w.inner_params.is_null() { null() } else { std::ptr::from_ref(&MODE_PARAMS).cast() };
    }
    if cid == CLAP_EXT_STATE {
        if w.inner_state.is_null() {
            w.inner_state = fetch(id).cast();
        }
        return if w.inner_state.is_null() { null() } else { std::ptr::from_ref(&MODE_STATE).cast() };
    }
    if cid == CLAP_EXT_AUDIO_PORTS {
        if w.inner_audio_ports.is_null() {
            w.inner_audio_ports = fetch(id).cast();
        }
        return if w.inner_audio_ports.is_null() { null() } else { std::ptr::from_ref(&MODE_AUDIO_PORTS).cast() };
    }
    if [sys::OSCAIRN_EXT_UI.as_slice(), sys::OSCAIRN_EXT_UI_DRAFT_5, sys::OSCAIRN_EXT_UI_DRAFT_4, sys::OSCAIRN_EXT_UI_DRAFT_3].contains(&bytes) {
        if w.inner_ui.is_null() {
            w.inner_ui = fetch(id).cast();
        }
        return if w.inner_ui.is_null() { null() } else { std::ptr::from_ref(&MODE_UI).cast() };
    }
    if bytes == sys::OSCAIRN_EXT_MEMORY {
        if w.inner_memory.is_null() {
            w.inner_memory = fetch(id).cast();
        }
        return if w.inner_memory.is_null() { null() } else { std::ptr::from_ref(&MODE_MEMORY).cast() };
    }
    // clap.tail stays hidden: the SDK's answer is 0 (no tail), which is wrong here. The process status keeps the
    // plugin running until its output is quiet.
    if cid == CLAP_EXT_LATENCY {
        if w.inner_latency.is_null() {
            w.inner_latency = fetch(id).cast();
        }
        return if w.inner_latency.is_null() { null() } else { std::ptr::from_ref(&MODE_LATENCY).cast() };
    }
    if cid == OSCAIRN_EXT_ITEM_CHOICE {
        return std::ptr::from_ref(&MODE_ITEM_CHOICE).cast();
    }
    null()
}

fn log_mode_error(w: &ModeItemChoicePlugin, msg: &str) {
    let Some(func) = (unsafe { w.host_log.as_ref() }).and_then(|l| l.log) else { return };
    if let Ok(cmsg) = CString::new(msg) {
        // SAFETY: `func` takes the host pointer and a NUL-terminated string on the main thread.
        unsafe { func(w.host, CLAP_LOG_ERROR, cmsg.as_ptr()) };
    }
}

/// Flush `TYPE_PARAM_ID` (and `MODE_PARAM_ID` when present) into `w.inner` when not processing so
/// `clap_plugin_params.get_value` immediately reflects the chosen model's Type and legacy Mode.
unsafe fn flush_mode_type_mode(w: &mut ModeItemChoicePlugin, effect_type: u32, legacy_mode: Option<u32>) {
    if w.inner_params.is_null() {
        w.inner_params = unsafe { (*w.inner).get_extension.map_or(null(), |f| f(w.inner, CLAP_EXT_PARAMS.as_ptr())) }.cast();
    }
    let Some(flush) = (unsafe { w.inner_params.as_ref() }).and_then(|p| p.flush) else { return };
    let mut events = [clap_event_param_value {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: TYPE_PARAM_ID,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value: effect_type as f64,
    }; 2];
    let count: u32 = if let Some(mode) = legacy_mode {
        events[1].param_id = MODE_PARAM_ID;
        events[1].value = mode as f64;
        2
    } else {
        1
    };
    struct EvCtx<'a> {
        events: &'a [clap_event_param_value; 2],
        count: u32,
    }
    let ctx = EvCtx { events: &events, count };
    unsafe extern "C" fn ev_size(list: *const clap_input_events) -> u32 {
        unsafe { (*((*list).ctx as *const EvCtx<'_>)).count }
    }
    unsafe extern "C" fn ev_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
        let c = unsafe { &*((*list).ctx as *const EvCtx<'_>) };
        std::ptr::from_ref(&c.events[index as usize].header)
    }
    unsafe extern "C" fn out_push(_list: *const clap_output_events, _ev: *const clap_event_header) -> bool {
        true
    }
    let in_ev = clap_input_events { ctx: std::ptr::from_ref(&ctx).cast_mut().cast(), size: Some(ev_size), get: Some(ev_get) };
    let out_ev = clap_output_events { ctx: null_mut(), try_push: Some(out_push) };
    // SAFETY: called on the main thread while not processing.
    unsafe { flush(w.inner, &in_ev, &out_ev) };
}

static MODE_ITEM_CHOICE: OscairnPluginItemChoice = OscairnPluginItemChoice { set_item: Some(mode_item_choice_set), get_item: Some(mode_item_choice_get) };

unsafe extern "C" fn mode_item_choice_set(
    p: *const clap_plugin,
    picker: *const c_char,
    type_: *const c_char,
    item: *const OscairnItem,
    message: *mut c_char,
    message_capacity: u32,
) -> bool {
    let refuse = |reason: &str| {
        unsafe { write_c_str(message, message_capacity as usize, reason) };
        false
    };
    if p.is_null() {
        return refuse("null plugin");
    }
    if picker.is_null() {
        return refuse("missing picker id");
    }
    let Ok(picker_id) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return refuse("invalid picker id");
    };
    let w = unsafe { &mut *(p as *mut ModeItemChoicePlugin) };
    let Some(picker_spec) = w.spec.picker(picker_id) else {
        return refuse(&format!("unknown picker '{picker_id}'"));
    };
    if type_.is_null() {
        return refuse("missing item type");
    }
    let Ok(type_) = unsafe { CStr::from_ptr(type_) }.to_str() else {
        return refuse("invalid item type");
    };
    if type_ != picker_spec.item_type {
        return refuse(&format!("unsupported item type '{type_}'"));
    }
    let Some(bridge) = w.bridge.clone() else {
        return refuse("plugin not initialized");
    };
    let label = picker_spec.log_label;
    let sel = if item.is_null() {
        let cur_type = bridge.current_effect_type();
        let target_type = if picker_spec.matches_effect_type(cur_type) { cur_type } else { picker_spec.default_effect_type };
        if let Some(entry) = built_in_model_for_type(w.spec.plugin_id, target_type) {
            ModelSelection::from_entry(entry, Sha256::EMPTY)
        } else {
            ModelSelection::built_in_pass_through(target_type)
        }
    } else {
        let item = unsafe { &*item };
        if item.type_[0] != 0 {
            match item_text(&item.type_) {
                Some(ref t) if t == picker_spec.item_type => {}
                _ => return refuse(&format!("item type does not match {}", picker_spec.item_type)),
            }
        }
        if item.version > picker_spec.version {
            return refuse(&format!("unsupported {label} model version {}: this plugin reads version {}", item.version, picker_spec.version));
        }
        let Some(id) = item_text(&item.id) else {
            return refuse(&format!("invalid {label} model item id"));
        };
        if id.is_empty() {
            return refuse(&format!("invalid {label} model item id"));
        }
        let Some(sha256) = item_text(&item.sha256) else {
            return refuse(&format!("invalid {label} model item sha256"));
        };
        let Some(path) = item_text(&item.path) else {
            return refuse(&format!("invalid {label} model item path"));
        };
        if path.is_empty() {
            return refuse(&format!("empty {label} model item path"));
        }
        let (registry_model_id, voicing) = match picker_spec.read_item(w.spec.plugin_id, Path::new(&path)) {
            Ok((parsed_id, reg_id, voicing)) if parsed_id == id => (reg_id, voicing),
            Ok((parsed_id, _, _)) => {
                let e = format!("{path}: its id is {parsed_id}, expected {id}");
                log_mode_error(w, &format!("{label} model refused: {e}"));
                return refuse(&e);
            }
            Err(e) => {
                log_mode_error(w, &format!("{label} model refused: {e}"));
                return refuse(&e);
            }
        };
        let Some(entry) = model_by_id(w.spec.plugin_id, registry_model_id) else {
            let e = format!("{label} model '{id}' has no compiled kernel");
            log_mode_error(w, &e);
            return refuse(&e);
        };
        ModelSelection::from_entry_with_voicing(entry, Sha256::from_str(&sha256), voicing)
    };
    if w.inner_params.is_null() {
        w.inner_params = unsafe { (*w.inner).get_extension.map_or(null(), |f| f(w.inner, CLAP_EXT_PARAMS.as_ptr())) }.cast();
    }
    bridge.set_from_choice(sel, |id| {
        let mut v = 0.0;
        // SAFETY: `inner_params` is the inner plugin's table; `get_value` is a main-thread call, as this one.
        unsafe { w.inner_params.as_ref() }.and_then(|p| p.get_value).is_some_and(|f| unsafe { f(w.inner, id, &mut v) }).then_some(v)
    });
    if !w.processing.load(Ordering::Acquire) {
        unsafe { flush_mode_type_mode(w, sel.effect_type, sel.legacy_mode()) };
    }
    if let Some(rescan) = unsafe { w.host_params.as_ref() }.and_then(|h| h.rescan) {
        unsafe { rescan(w.host, CLAP_PARAM_RESCAN_VALUES) };
    }
    if let Some(mark_dirty) = unsafe { w.host_state.as_ref() }.and_then(|s| s.mark_dirty) {
        unsafe { mark_dirty(w.host) };
    }
    true
}

unsafe extern "C" fn mode_item_choice_get(p: *const clap_plugin, picker: *const c_char, id: *mut c_char, sha256: *mut c_char) -> bool {
    if p.is_null() || picker.is_null() || id.is_null() || sha256.is_null() {
        return false;
    }
    let Ok(picker_id) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return false;
    };
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    let Some(picker_spec) = w.spec.picker(picker_id) else {
        return false;
    };
    let Some(ref bridge) = w.bridge else {
        return false;
    };
    let Some((item_id, item_sha)) = bridge.active_item(picker_spec) else {
        return false;
    };
    unsafe {
        write_c_str(id, 65, item_id);
        write_c_str(sha256, 65, &item_sha);
    }
    true
}

static MODE_STATE: clap_plugin_state = clap_plugin_state { save: Some(mode_s_save), load: Some(mode_s_load) };
unsafe extern "C" fn mode_s_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_state).save.is_some_and(|f| f(w.inner, stream)) }
}
unsafe extern "C" fn mode_s_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_state).load.is_some_and(|f| f(w.inner, stream)) }
}

static MODE_AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(mode_ap_count), get: Some(mode_ap_get) };
unsafe extern "C" fn mode_ap_count(p: *const clap_plugin, is_input: bool) -> u32 {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_audio_ports).count.map_or(0, |f| f(w.inner, is_input)) }
}
unsafe extern "C" fn mode_ap_get(p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_audio_ports).get.is_some_and(|f| f(w.inner, index, is_input, info)) }
}

static MODE_UI: sys::oscairn_plugin_ui = sys::oscairn_plugin_ui {
    param_hint: Some(mode_ui_param_hint),
    algorithm: None,
    seconds: None,
    tab_count: None,
    tab: None,
    param_tab: None,
    value_icon: None,
};
unsafe extern "C" fn mode_ui_param_hint(p: *const clap_plugin, param_id: u32, hint: *mut sys::oscairn_param_hint) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_ui).param_hint.is_some_and(|f| f(w.inner, param_id, hint)) }
}

static MODE_MEMORY: sys::oscairn_plugin_memory = sys::oscairn_plugin_memory { estimate: Some(mode_m_estimate), current: Some(mode_m_current) };
unsafe extern "C" fn mode_m_estimate(p: *const clap_plugin, rate: f64, max_frames: u32, out: *mut sys::oscairn_memory) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_memory).estimate.is_some_and(|f| f(w.inner, rate, max_frames, out)) }
}
unsafe extern "C" fn mode_m_current(p: *const clap_plugin, out: *mut sys::oscairn_memory) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_memory).current.is_some_and(|f| f(w.inner, out)) }
}

static MODE_LATENCY: clap_plugin_latency = clap_plugin_latency { get: Some(mode_latency_get) };
unsafe extern "C" fn mode_latency_get(p: *const clap_plugin) -> u32 {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_latency).get.map_or(0, |f| f(w.inner)) }
}

static MODE_PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(mode_p_count),
    get_info: Some(mode_p_get_info),
    get_value: Some(mode_p_get_value),
    value_to_text: Some(mode_p_value_to_text),
    text_to_value: Some(mode_p_text_to_value),
    flush: Some(mode_p_flush),
};
unsafe extern "C" fn mode_p_count(p: *const clap_plugin) -> u32 {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_params).count.map_or(0, |f| f(w.inner)) }
}
unsafe extern "C" fn mode_p_get_info(p: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_params).get_info.is_some_and(|f| f(w.inner, index, info)) }
}
unsafe extern "C" fn mode_p_get_value(p: *const clap_plugin, param_id: u32, out_value: *mut f64) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_params).get_value.is_some_and(|f| f(w.inner, param_id, out_value)) }
}
unsafe extern "C" fn mode_p_value_to_text(p: *const clap_plugin, param_id: u32, value: f64, out_buffer: *mut c_char, out_capacity: u32) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_params).value_to_text.is_some_and(|f| f(w.inner, param_id, value, out_buffer, out_capacity)) }
}
unsafe extern "C" fn mode_p_text_to_value(p: *const clap_plugin, param_id: u32, text: *const c_char, out_value: *mut f64) -> bool {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe { (*w.inner_params).text_to_value.is_some_and(|f| f(w.inner, param_id, text, out_value)) }
}
unsafe extern "C" fn mode_p_flush(p: *const clap_plugin, in_ev: *const clap_input_events, out_ev: *const clap_output_events) {
    let w = unsafe { &*(p as *const ModeItemChoicePlugin) };
    unsafe {
        if let Some(f) = (*w.inner_params).flush {
            f(w.inner, in_ev, out_ev);
        }
    }
}

extern "C" fn entry_init(path: *const c_char) -> bool {
    if !path.is_null() {
        // SAFETY: `path` is the NUL-terminated path to the plugin binary passed by the CLAP host.
        if let Ok(s) = unsafe { CStr::from_ptr(path) }.to_str() {
            if !s.is_empty() {
                let _ = PLUGIN_PATH.set(PathBuf::from(s));
            }
        }
    }
    Factory::init(path)
}

unsafe extern "C" fn entry_get_factory(id: *const c_char) -> *const c_void {
    if !id.is_null() && unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        return std::ptr::from_ref(&WRAP_FACTORY).cast();
    }
    // SAFETY: forwarding other factory ids to the SDK factory.
    unsafe { SDK_FACTORY.get(id) }
}

/// The CLAP entry point.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static clap_entry: clap_plugin_entry =
    clap_plugin_entry { clap_version: CLAP_VERSION, init: Some(entry_init), deinit: Some(Factory::deinit), get_factory: Some(entry_get_factory) };
