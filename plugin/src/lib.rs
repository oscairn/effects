// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn's effects as CLAP plugins (oscairn/oscairn#445), on the Oscairn plugin SDK. The signal paths are the
//! kernels of `oscairn-effects-dsp`; this crate is the host glue: parameter tables, modes, block framing, state.
mod denormals;
mod modes;
mod oscairn_delay;
mod rotary;
pub mod rotary_model;
mod tables;
mod text;

pub use modes::{AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, ReverbFx, TremoloRotaryFx};
pub use oscairn_delay::OscairnDelay;
pub use rotary::OscairnRotary;

use oscairn_plugin::clap_sys::entry::clap_plugin_entry;
use oscairn_plugin::clap_sys::events::{clap_input_events, clap_output_events};
use oscairn_plugin::clap_sys::ext::audio_ports::{clap_audio_port_info, clap_plugin_audio_ports, CLAP_EXT_AUDIO_PORTS};
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::clap_sys::ext::state::{clap_plugin_state, CLAP_EXT_STATE};
use oscairn_plugin::clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use oscairn_plugin::clap_sys::process::{clap_process, clap_process_status};
use oscairn_plugin::clap_sys::stream::{clap_istream, clap_ostream};
use oscairn_plugin::sys;
use oscairn_plugin::{Class, Factory, CLAP_VERSION};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

/// The plugin binary's path, captured from `clap_entry.init` for `Oscairn Rotary/Models` fallback discovery.
static PLUGIN_PATH: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    /// Host pointer during `OscairnRotary::new` so it can query `oscairn.assets` `library_root`.
    static CURRENT_HOST: Cell<*const clap_host> = const { Cell::new(null()) };
    /// Display names of the models loaded by `OscairnRotary::new`, captured by `RotaryPlugin::init`.
    static LAST_MODEL_NAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn current_host() -> *const clap_host {
    CURRENT_HOST.with(Cell::get)
}

pub(crate) fn plugin_path() -> Option<&'static Path> {
    PLUGIN_PATH.get().map(PathBuf::as_path)
}

pub(crate) fn report_rotary_model_names(names: Vec<String>) {
    LAST_MODEL_NAMES.with(|cell| *cell.borrow_mut() = names);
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
    if unsafe { CStr::from_ptr(id) } != c"org.oscairn.rotary" {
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
        model_names: Vec::new(),
    });
    Box::into_raw(wrapped).cast::<clap_plugin>()
}

/// Thin wrapper around `OscairnRotary`'s `clap_plugin` so `init` passes the raw host pointer
/// (for `oscairn.assets` `library_root`) and `clap_plugin_params` reports the dynamic model list
/// count and display names. Every extension `OscairnRotary` exposes is forwarded with `w.inner`
/// so no SDK callback ever receives the wrapper pointer.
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
    model_names: Vec<String>,
}

unsafe extern "C" fn rotary_init(p: *const clap_plugin) -> bool {
    // SAFETY: `p` is a `RotaryPlugin` created by `wrap_create_plugin`, called on the main thread.
    let w = unsafe { &mut *(p as *mut RotaryPlugin) };
    CURRENT_HOST.with(|c| c.set(w.host));
    LAST_MODEL_NAMES.with(|c| c.borrow_mut().clear());
    // SAFETY: forwarding `init` to the inner SDK plugin.
    let ok = unsafe { (*w.inner).init.is_some_and(|f| f(w.inner)) };
    CURRENT_HOST.with(|c| c.set(null()));
    w.model_names = LAST_MODEL_NAMES.with(|c| std::mem::take(&mut *c.borrow_mut()));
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
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
    unsafe { (*w.inner).start_processing.is_some_and(|f| f(w.inner)) }
}

unsafe extern "C" fn rotary_stop_processing(p: *const clap_plugin) {
    // SAFETY: forwarding to the inner SDK plugin.
    let w = unsafe { &*(p as *const RotaryPlugin) };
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
    null()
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
