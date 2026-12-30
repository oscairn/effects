// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary: a rotary speaker for the organ chain (organ -> drive -> rotary). The kernel is
//! `oscairn-effects-dsp`'s `rotary`; this is the CLAP glue: loading validated model files from
//! `org.oscairn.rotary.models` / `org.oscairn.rotary.user-models` (or `Oscairn Rotary/Models` beside
//! the plugin, falling back to the built-in default when none exist), the parameter table, the block's
//! values into the kernel's table, and the memory declaration.
//!
//! A model sets the kernel's voicing (`Model` / `Cabinet`) and the defaults of the rotor speeds and times
//! and the Crossover (ids 5-13): loading one sets those nine parameters to its values, reports them as
//! their defaults (`param_default`) and asks the host to read the parameters again; a saved state keeps
//! its edited values.
//!
//! Speed is two states, Slow and Fast, as the organ's half-moon switch has it, so a pedal or the mod wheel can
//! drive it; Stop is its own switch. Before version 3 one stepped control held all three (0 Stop, 1 Slow, 2 Fast):
//! it stays, hidden, so an assignment made to it still plays, and it sets the two new ones.
use crate::denormals::Ftz;
use crate::rotary_model::{self, RotaryModel, BUILT_IN_ID, MAX_MODELS};
use oscairn_effects_dsp::rotary::{Model, Rotary};
use oscairn_effects_dsp::MAX_PARAMS;
use oscairn_plugin::clap_sys::ext::log::{clap_host_log, CLAP_EXT_LOG, CLAP_LOG_WARNING};
use oscairn_plugin::clap_sys::ext::params::{
    CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_ENUM, CLAP_PARAM_IS_STEPPED, CLAP_PARAM_RESCAN_INFO, CLAP_PARAM_RESCAN_VALUES,
};
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::sys::oscairn_role::OSCAIRN_ROLE_MIX;
use oscairn_plugin::{AudioPort, Block, Descriptor, Event, Host, Memory, Param, Params, Plugin, Status};
use std::ffi::CString;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};

const MODEL: u32 = 1;
/// The old three-state speed control (0 Stop, 1 Slow, 2 Fast), hidden since version 3.
const OLD_SPEED: u32 = 2;
/// The first of the nine parameters a model sets: Horn Slow, Horn Fast, Horn Accel, Horn Brake, Drum Slow, Drum
/// Fast, Drum Accel, Drum Brake, Crossover (ids 5-13).
const ROTOR_FIRST: u32 = 5;
/// Number of parameters a model provides defaults for (ids 5-13); read by `plugin/tests/docs.rs`.
#[allow(dead_code)]
pub const ROTOR_COUNT: usize = 9;
const SPEED: u32 = 24;
const STOP: u32 = 25;
/// Magic prefix for the active model id in state version 4's body.
const STATE_MODEL_MAGIC: &[u8; 4] = b"MDL1";

/// Main-thread model state shared between `RotaryPlugin` (`oscairn.item-choice/draft-1`) and `OscairnRotary`.
#[derive(Clone)]
pub(crate) struct MainModelState {
    pub active_id: String,
    pub active_sha256: String,
    pub active_model: Model,
    pub active_defaults: [f64; 9],
    pub is_built_in: bool,
}

impl MainModelState {
    fn from_model(m: &RotaryModel) -> Self {
        Self { active_id: m.id.clone(), active_sha256: m.sha256.clone(), active_model: m.model, active_defaults: m.defaults, is_built_in: m.id == BUILT_IN_ID }
    }
}

/// Lock-free payload handed from main thread (`set_item`) to audio thread (`render`) and retired back.
struct AudioModelUpdate {
    model: Model,
    defaults: [f64; 9],
    set_values: bool,
    next: *mut AudioModelUpdate,
}

/// Shared bridge between the outer `RotaryPlugin` wrapper (main thread `item-choice`) and `OscairnRotary`.
/// The audio thread touches only `pending`, `retired`, and `param_model_dirty` (all lock-free, zero allocations).
pub(crate) struct RotaryBridge {
    main: Mutex<MainModelState>,
    pending: AtomicPtr<AudioModelUpdate>,
    retired: AtomicPtr<AudioModelUpdate>,
    param_model_dirty: AtomicBool,
}

// SAFETY: `AudioModelUpdate` contains only plain `Copy` fields and a raw link owned by `RotaryBridge`;
// ownership transfers cleanly via atomic swaps and all allocations/drops happen on the main thread.
unsafe impl Send for RotaryBridge {}
unsafe impl Sync for RotaryBridge {}

impl RotaryBridge {
    pub(crate) fn new(initial: &RotaryModel) -> Self {
        Self {
            main: Mutex::new(MainModelState::from_model(initial)),
            pending: AtomicPtr::new(null_mut()),
            retired: AtomicPtr::new(null_mut()),
            param_model_dirty: AtomicBool::new(false),
        }
    }

    /// Main thread: install a model chosen via `oscairn.item-choice/draft-1` (`set_item`).
    pub(crate) fn set_from_choice(&self, m: &RotaryModel, set_values: bool) {
        self.param_model_dirty.store(false, Ordering::Release);
        if let Ok(mut guard) = self.main.lock() {
            *guard = MainModelState::from_model(m);
        }
        let node = Box::into_raw(Box::new(AudioModelUpdate { model: m.model, defaults: m.defaults, set_values, next: null_mut() }));
        let prev = self.pending.swap(node, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` was never consumed by the audio thread and was allocated via `Box::into_raw`.
            unsafe { drop(Box::from_raw(prev)) };
        }
        self.reclaim();
    }

    /// Main thread: update main-thread state (e.g. on `load` or syncing a legacy param 1 change).
    pub(crate) fn set_main_from_model(&self, m: &RotaryModel) {
        if let Ok(mut guard) = self.main.lock() {
            *guard = MainModelState::from_model(m);
        }
    }

    /// Main thread: clear any unconsumed pending audio update (used on `activate`/`load`).
    pub(crate) fn clear_pending(&self) {
        let prev = self.pending.swap(null_mut(), Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` was allocated via `Box::into_raw` and is now exclusively owned here.
            unsafe { drop(Box::from_raw(prev)) };
        }
        self.reclaim();
    }

    /// Main thread: read the active `(id, sha256)` for `get_item`; `None` when built-in Neutral is active.
    pub(crate) fn active_item(&self) -> Option<(String, String)> {
        let guard = self.main.lock().ok()?;
        if guard.is_built_in {
            None
        } else {
            Some((guard.active_id.clone(), guard.active_sha256.clone()))
        }
    }

    /// Main thread: snapshot of the current main-thread model state.
    pub(crate) fn snapshot(&self) -> MainModelState {
        self.main.lock().expect("rotary bridge lock").clone()
    }

    /// Audio thread: take a pending update if one was published by `set_item`, and retire the node.
    fn take_pending_audio(&self) -> Option<(Model, [f64; 9], bool)> {
        let ptr = self.pending.swap(null_mut(), Ordering::AcqRel);
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `ptr` was exclusively acquired from `pending` and is valid until retired and reclaimed.
        let (model, defaults, set_values) = unsafe { ((*ptr).model, (*ptr).defaults, (*ptr).set_values) };
        // Push `ptr` onto the lock-free retired stack for main-thread reclamation.
        let mut head = self.retired.load(Ordering::Relaxed);
        loop {
            // SAFETY: `ptr` is uniquely owned by this thread until CAS succeeds.
            unsafe { (*ptr).next = head };
            match self.retired.compare_exchange_weak(head, ptr, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => head = actual,
            }
        }
        Some((model, defaults, set_values))
    }

    /// Main thread: reclaim all retired `AudioModelUpdate` nodes.
    pub(crate) fn reclaim(&self) {
        let mut head = self.retired.swap(null_mut(), Ordering::AcqRel);
        while !head.is_null() {
            // SAFETY: every node in `retired` was allocated with `Box::into_raw` and is now exclusively owned here.
            unsafe {
                let next = (*head).next;
                drop(Box::from_raw(head));
                head = next;
            }
        }
    }
}

impl Drop for RotaryBridge {
    fn drop(&mut self) {
        self.clear_pending();
    }
}

/// Raw `clap_host` pointer captured during `init` for main-thread-only `clap.log` calls.
#[derive(Clone, Copy)]
struct MainHost(*const clap_host);

// SAFETY: `MainHost` is only ever dereferenced on the CLAP main thread (`new`, `load`).
unsafe impl Send for MainHost {}

pub struct OscairnRotary {
    rotary: Option<Rotary>,
    memory: Vec<f32>,
    host: Host,
    raw_host: MainHost,
    /// Loaded models (always non-empty; falls back to the built-in default if no asset directory exists).
    models: Vec<RotaryModel>,
    /// Index into `models` of the active model (for legacy param 1).
    model: usize,
    /// Shared bridge for `oscairn.item-choice/draft-1`.
    bridge: Arc<RotaryBridge>,
    /// The rescan flags owed to the host, sent from the main thread.
    rescan: u32,
}

impl OscairnRotary {
    fn sync_param_model_to_bridge(&self) {
        if self.bridge.param_model_dirty.swap(false, Ordering::AcqRel) {
            self.bridge.set_main_from_model(&self.models[self.model]);
        }
    }
}

fn model_index(value: f64, count: usize) -> usize {
    (value.round().max(0.0) as usize).min(count.saturating_sub(1))
}

/// The old three-state speed into Speed and Stop.
fn set_from_old_speed(params: &Params, old: f64) {
    params.set(SPEED, if old.round() >= 2.0 { 1.0 } else { 0.0 });
    params.set(STOP, if old.round() <= 0.0 { 1.0 } else { 0.0 });
}

fn log_warning(host: *const clap_host, msg: &str) {
    // SAFETY: `host` is the host pointer passed to `create_plugin` (or null in unit tests), on the main thread.
    let Some(get) = (unsafe { host.as_ref() }).and_then(|h| h.get_extension) else { return };
    // SAFETY: querying standard CLAP log extension on the main thread.
    let log = unsafe { get(host, CLAP_EXT_LOG.as_ptr()) } as *const clap_host_log;
    // SAFETY: `log` is non-null and points to the host's `clap_host_log` table.
    let Some(func) = (unsafe { log.as_ref() }).and_then(|l| l.log) else { return };
    if let Ok(cmsg) = CString::new(msg) {
        // SAFETY: `func` takes a valid host pointer and NUL-terminated message string.
        unsafe { func(host, CLAP_LOG_WARNING, cmsg.as_ptr()) };
    }
}

fn decode_model_id(body: &[u8]) -> Result<Option<&str>, &'static str> {
    if body.is_empty() {
        return Ok(None);
    }
    if body.len() < 6 || &body[..4] != STATE_MODEL_MAGIC {
        return Err("malformed rotary model state body");
    }
    let len = u16::from_le_bytes([body[4], body[5]]) as usize;
    if body.len() != 6 + len {
        return Err("truncated or trailing rotary model state body");
    }
    std::str::from_utf8(&body[6..6 + len]).map(Some).map_err(|_| "invalid utf-8 in rotary model id")
}

impl Plugin for OscairnRotary {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.rotary",
        name: c"Oscairn Rotary",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.5.6",
        description: c"A rotary speaker: horn and drum rotors, Doppler and amplitude modulation, a cabinet tone",
        features: &[c"audio-effect", c"rotary", c"stereo"],
    };
    const PARAMS: &'static [Param] = &[
        Param::new(1, "Model", 0.0, (MAX_MODELS - 1) as f64, 0.0)
            .flags(CLAP_PARAM_IS_AUTOMATABLE | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_ENUM)
            .module("Model")
            .priority(1)
            .hidden(),
        Param::new(OLD_SPEED, "Speed (Stop/Slow/Fast)", 0.0, 2.0, 1.0).labels(&["Stop", "Slow", "Fast"]).module("Speed").hidden(),
        Param::new(3, "Horn Level", 0.0, 1.0, 0.8).module("Horn").priority(3),
        Param::new(4, "Drum Level", 0.0, 1.0, 0.8).module("Drum").priority(4),
        // The rotor speeds (Hz), time constants (s) and Crossover: static table defaults match the built-in
        // fallback; the loaded model's defaults are reported through `param_default`.
        Param::new(5, "Horn Slow", 0.2, 4.0, 0.672).unit("Hz").module("Horn").priority(5),
        Param::new(6, "Horn Fast", 2.0, 14.0, 7.056).unit("Hz").module("Horn").priority(6),
        Param::new(7, "Horn Accel", 0.05, 40.0, 0.161).unit("s").module("Horn").priority(7),
        Param::new(8, "Horn Brake", 0.05, 40.0, 0.321).unit("s").module("Horn").priority(8),
        Param::new(9, "Drum Slow", 0.1, 2.0, 0.6).unit("Hz").module("Drum").priority(9),
        Param::new(10, "Drum Fast", 0.5, 13.0, 5.955).unit("Hz").module("Drum").priority(10),
        Param::new(11, "Drum Accel", 0.05, 40.0, 4.127).unit("s").module("Drum").priority(11),
        Param::new(12, "Drum Brake", 0.05, 40.0, 1.371).unit("s").module("Drum").priority(12),
        Param::new(13, "Crossover", 200.0, 2000.0, 800.0).unit("Hz").module("Crossover").priority(13),
        Param::new(14, "Doppler", 0.0, 1.0, 0.7).module("Modulation").priority(14),
        Param::new(15, "AM", 0.0, 1.0, 0.7).module("Modulation").priority(15),
        // The default mic distance is setBfree's (b_whirl/whirl.c, initValues: `micDistCm = 42.0`, line 91).
        Param::new(16, "Mic Distance", 0.1, 3.0, 0.42).unit("m").module("Mic").priority(16),
        Param::new(17, "Mic Angle", 0.0, 180.0, 90.0).unit("deg").module("Mic").priority(17),
        Param::new(18, "Tone", 0.0, 1.0, 0.5).module("Tone").priority(18),
        Param::new(19, "Mix", 0.0, 1.0, 1.0).role(OSCAIRN_ROLE_MIX).module("Output").priority(19),
        Param::new(20, "Output", -60.0, 12.0, 0.0).unit("dB").module("Output").priority(20),
        Param::new(21, "Drive", 0.0, 1.0, 0.0).module("Drive").priority(21),
        Param::new(22, "Drive Horn", 0.0, 2.0, 1.0).module("Drive").priority(22),
        Param::new(23, "Drive Rotor", 0.0, 2.0, 1.0).module("Drive").priority(23),
        Param::new(SPEED, "Speed", 0.0, 1.0, 0.0).labels(&["Slow", "Fast"]).module("Speed").priority(2),
        Param::new(STOP, "Stop", 0.0, 1.0, 0.0).labels(&["Off", "On"]).module("Speed").priority(24),
        // The background noise of a model with a measured cabinet (Yamaha VCM); off at -120 dB.
        Param::new(26, "Noise", -120.0, 0.0, -120.0).unit("dB").module("Output").priority(25),
    ];
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;
    /// Version 2 adds the drive parameters (ids 21-23). Version 3 splits the speed control into Speed (24) and
    /// Stop (25). Version 4 records the active model's string id in the state body so user models survive
    /// reordering; older states (empty body) select by Model parameter index.
    const STATE_VERSION: u32 = 4;

    fn new(host: Host) -> Self {
        let raw_host = crate::current_host();
        let mut refused = Vec::new();
        let models = rotary_model::discover_models(raw_host, crate::plugin_path(), &mut refused);
        for reason in refused {
            log_warning(raw_host, &format!("rotary model refused: {reason}"));
        }
        let bridge = Arc::new(RotaryBridge::new(&models[0]));
        crate::report_rotary_init(models.iter().map(|m| m.name.clone()).collect(), Arc::clone(&bridge));
        OscairnRotary { rotary: None, memory: Vec::new(), host, raw_host: MainHost(raw_host), models, model: 0, bridge, rescan: 0 }
    }
    fn event(&mut self, event: &Event, block: &mut Block) {
        let Event::Param { id, value, .. } = *event else { return };
        match id {
            // A model load: its voicing and rotor values, as values and as defaults.
            MODEL => {
                let next = model_index(value, self.models.len());
                if (next as f64 - value).abs() > 1e-9 {
                    block.params().set(MODEL, next as f64);
                }
                if next != self.model {
                    self.model = next;
                    if let Some(rotary) = self.rotary.as_mut() {
                        rotary.set_model(self.models[next].model);
                    }
                    for (i, &v) in self.models[next].defaults.iter().enumerate() {
                        block.params().set(ROTOR_FIRST + i as u32, v);
                    }
                    self.bridge.param_model_dirty.store(true, Ordering::Release);
                    self.rescan |= CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES;
                    self.host.request_callback();
                }
            }
            OLD_SPEED => {
                let params = block.params();
                let before = (params.get(SPEED), params.get(STOP));
                set_from_old_speed(params, value);
                // A wheel on the old control sends many values; only a change of state is worth a rescan.
                if before != (params.get(SPEED), params.get(STOP)) {
                    self.rescan |= CLAP_PARAM_RESCAN_VALUES;
                    self.host.request_callback();
                }
            }
            _ => {}
        }
    }
    fn on_main_thread(&mut self) {
        self.bridge.reclaim();
        self.sync_param_model_to_bridge();
        if self.rescan != 0 {
            self.host.rescan_params(std::mem::take(&mut self.rescan));
        }
    }
    fn param_default(&self, id: u32) -> Option<f64> {
        self.sync_param_model_to_bridge();
        let i = id.checked_sub(ROTOR_FIRST)? as usize;
        self.bridge.snapshot().active_defaults.get(i).copied()
    }
    fn save(&self, body: &mut Vec<u8>) {
        self.sync_param_model_to_bridge();
        let snap = self.bridge.snapshot();
        let id = snap.active_id.as_bytes();
        body.extend_from_slice(STATE_MODEL_MAGIC);
        body.extend_from_slice(&(id.len() as u16).to_le_bytes());
        body.extend_from_slice(id);
    }
    fn load(&mut self, version: u32, body: &[u8], params: &Params) -> Result<(), String> {
        let named = decode_model_id(body).map_err(str::to_owned)?;
        if version < 3 {
            set_from_old_speed(params, params.get(OLD_SPEED));
        }
        let model = match named {
            Some(id) => rotary_model::find(&self.models, id).unwrap_or_else(|notice| {
                log_warning(self.raw_host.0, &notice);
                0
            }),
            None => model_index(params.get(MODEL), self.models.len()),
        };
        params.set(MODEL, model as f64);
        self.bridge.clear_pending();
        self.bridge.param_model_dirty.store(false, Ordering::Release);
        let prev_id = self.bridge.snapshot().active_id;
        self.bridge.set_main_from_model(&self.models[model]);
        if let Some(rotary) = self.rotary.as_mut() {
            rotary.set_model(self.models[model].model);
        }
        // The state's own rotor values stay; the defaults are its model's.
        if model != self.model || prev_id != self.models[model].id {
            self.model = model;
            self.host.rescan_params(CLAP_PARAM_RESCAN_INFO);
        }
        Ok(())
    }
    fn activate(&mut self, rate: f64, _max_frames: u32) {
        self.sync_param_model_to_bridge();
        self.bridge.clear_pending();
        let mut rotary = Rotary::new(rate);
        rotary.set_model(self.bridge.snapshot().active_model);
        self.memory = vec![0.0; Rotary::memory(rate)];
        rotary.clear(&mut self.memory);
        self.rotary = Some(rotary);
    }
    fn deactivate(&mut self) {
        self.rotary = None;
        self.memory = Vec::new();
    }
    fn reset(&mut self) {
        if let Some(rotary) = self.rotary.as_mut() {
            rotary.clear(&mut self.memory);
        }
    }
    fn render(&mut self, block: &mut Block) {
        let _ftz = Ftz::new();
        let Some(rotary) = self.rotary.as_mut() else { return };
        if let Some((model, defaults, set_values)) = self.bridge.take_pending_audio() {
            rotary.set_model(model);
            if set_values {
                for (i, &v) in defaults.iter().enumerate() {
                    block.params().set(ROTOR_FIRST + i as u32, v);
                }
            }
            self.host.request_callback();
        }
        let mut params = [0.0f32; MAX_PARAMS];
        for (i, param) in Self::PARAMS.iter().enumerate() {
            params[i] = block.param(param.id) as f32;
        }
        // The kernel's speed control is the three states: 0 Stop, 1 Slow, 2 Fast.
        params[oscairn_effects_dsp::rotary::SPEED] = if block.param(STOP) >= 0.5 { 0.0 } else { 1.0 + block.param(SPEED).round() as f32 };
        let Some([left, right]) = block.outputs::<2>(0) else { return };
        // Quiet and nothing coming in (and cabinet noise is off): the output is silence, and a host honoring
        // CLAP_PROCESS_SLEEP would not have made this call.
        if rotary.quiet()
            && params[oscairn_effects_dsp::rotary::NOISE] <= oscairn_effects_dsp::rotary::NOISE_OFF_DB
            && left.iter().chain(right.iter()).all(|&x| x == 0.0)
        {
            return;
        }
        rotary.run(&params, &mut self.memory, left, right);
    }
    fn status(&self, input_silent: bool) -> Status {
        // The rotors stand still while it sleeps; nothing is heard of them then.
        if input_silent && self.rotary.as_ref().is_some_and(|r| r.quiet()) {
            Status::Sleep
        } else {
            Status::Continue
        }
    }
    fn memory(&self, rate: f64, _max_frames: u32) -> Option<Memory> {
        Some(Memory { shared_bytes: 0, context_bytes: (std::mem::size_of::<Self>() + 4 * Rotary::memory(rate)) as u64, asset_bytes: 0 })
    }
}
