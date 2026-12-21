// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mode-based effect plugins (`org.oscairn.effects.*`): one plugin per effect category, a visible stepped Type
//! parameter (id 2), a hidden legacy Mode parameter (id 1), and a unified model registry (`Category::MODELS`) mapping
//! `(effect_type, model_id)` <-> `(legacy_mode, parameter_set, kernel)`. The selected model's kernel runs in blocks of
//! 16 frames ([`Framed`]); a model change builds the new kernel on the main thread.
use crate::denormals::Ftz;
use crate::tables;
use crate::text::Fmt;
use oscairn_effects_dsp::block::sound;
use oscairn_effects_dsp::block::Framed;
use oscairn_effects_dsp::{amp_chain, chorus, cross, delays, dynamics, eqs, hall, monotank, reverb1, reverb2, tank, tremolo_rotary, Kernel, MAX_PARAMS};
use oscairn_plugin::clap_sys::events::CLAP_TRANSPORT_HAS_TEMPO;
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_RESCAN_VALUES;
use oscairn_plugin::{AudioPort, Block, Descriptor, Event, Host, Memory, Param, Params, Plugin, Status};
use std::cell::Cell;
use std::marker::PhantomData;

/// Legacy Mode parameter id (hidden; kept for saved states and existing assignments).
pub const MODE_PARAM_ID: u32 = 1;
/// Effect Type parameter id (0-based stepped selector; `fits` filter target for model pickers).
pub const TYPE_PARAM_ID: u32 = 2;
/// Magic prefix for the active model choice in `ModeFx` state version 2's body.
pub const STATE_MODEL_MAGIC: &[u8; 4] = b"MDL2";

/// Legacy `(plugin, Mode)` mapping to `(Type, model_id)` (`docs/design-mode-model.md`, Section 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyModeMapping {
    /// Legacy Mode parameter value (id 1, 1-based).
    pub mode: u32,
    /// New Type parameter value (id 2, 0-based).
    pub effect_type: u32,
    /// Target model item id (RFC 0052, <= 64 bytes).
    pub model_id: &'static str,
}

/// Decoded active model choice from a `ModeFx` state body (`MDL2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateModelChoice<'a> {
    /// Effect Type parameter value (id 2, 0-based).
    pub effect_type: u32,
    /// Active model item id (RFC 0052, <= 64 bytes).
    pub model_id: &'a str,
    /// Optional hex SHA-256 digest of the model item (empty when built-in or unset).
    pub sha256: &'a str,
}

/// Stack-allocated optional hex SHA-256 string (up to 64 bytes), `Copy` and zero-allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sha256 {
    buf: [u8; 64],
    len: u8,
}

impl Sha256 {
    const EMPTY: Self = Self { buf: [0; 64], len: 0 };

    fn from_str(s: &str) -> Self {
        let bytes = s.as_bytes();
        let n = bytes.len().min(64);
        let mut buf = [0u8; 64];
        buf[..n].copy_from_slice(&bytes[..n]);
        Self { buf, len: n as u8 }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }
}

/// Encode `(effect_type, model_id, sha256)` into a `ModeFx` state version 2 body.
fn encode_model_body(body: &mut Vec<u8>, effect_type: u32, model_id: &str, sha256: &str) {
    let id = model_id.as_bytes();
    let sha = sha256.as_bytes();
    body.extend_from_slice(STATE_MODEL_MAGIC);
    body.extend_from_slice(&effect_type.to_le_bytes());
    body.extend_from_slice(&(id.len() as u16).to_le_bytes());
    body.extend_from_slice(id);
    body.extend_from_slice(&(sha.len() as u16).to_le_bytes());
    body.extend_from_slice(sha);
}

/// Decode a `ModeFx` state body (`MDL2`). Returns `Ok(None)` when `body` is empty (pre-v2 state).
pub fn decode_state_model_body(body: &[u8]) -> Result<Option<StateModelChoice<'_>>, &'static str> {
    if body.is_empty() {
        return Ok(None);
    }
    if body.len() < 12 || &body[..4] != STATE_MODEL_MAGIC {
        return Err("malformed model state body");
    }
    let effect_type = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
    let id_len = u16::from_le_bytes([body[8], body[9]]) as usize;
    let id_end = 10usize.checked_add(id_len).ok_or("malformed model state body")?;
    let sha_len_end = id_end.checked_add(2).ok_or("malformed model state body")?;
    if sha_len_end > body.len() {
        return Err("truncated model state body");
    }
    let model_id = std::str::from_utf8(&body[10..id_end]).map_err(|_| "invalid utf-8 in model id")?;
    let sha_len = u16::from_le_bytes([body[id_end], body[id_end + 1]]) as usize;
    if sha_len > 64 {
        return Err("model sha256 too long");
    }
    let sha_end = sha_len_end.checked_add(sha_len).ok_or("malformed model state body")?;
    if sha_end != body.len() {
        return Err("truncated or trailing model state body");
    }
    let sha256 = std::str::from_utf8(&body[sha_len_end..sha_end]).map_err(|_| "invalid utf-8 in model sha256")?;
    Ok(Some(StateModelChoice { effect_type, model_id, sha256 }))
}

/// A kernel with its memory, behind one interface for every model.
trait Effect: Send {
    fn params(&mut self) -> &mut [f32; MAX_PARAMS];
    fn initialize(&mut self);
    fn run(&mut self, tempo: f64, left: &mut [f32], right: &mut [f32]);
    fn tail(&self) -> bool;
    fn holds_input(&self) -> bool;
}

struct Fx<K: Kernel> {
    framed: Framed<K>,
    memory: Vec<f32>,
}

impl<K: Kernel + Send> Effect for Fx<K> {
    fn params(&mut self) -> &mut [f32; MAX_PARAMS] {
        &mut self.framed.params
    }
    fn initialize(&mut self) {
        self.framed.initialize(&mut self.memory);
    }
    fn run(&mut self, tempo: f64, left: &mut [f32], right: &mut [f32]) {
        self.framed.run(tempo, &mut self.memory, left, right);
    }
    fn tail(&self) -> bool {
        self.framed.tail()
    }
    fn holds_input(&self) -> bool {
        self.framed.holds_input()
    }
}

fn make<K: Kernel + Send + 'static>(rate: f64) -> Box<dyn Effect> {
    Box::new(Fx::<K> { framed: Framed::new(rate, [0.0; MAX_PARAMS]), memory: vec![0.0; K::memory(rate)] })
}
fn bytes<K: Kernel + Send + 'static>(rate: f64) -> u64 {
    (std::mem::size_of::<Fx<K>>() + 4 * K::memory(rate)) as u64
}

/// How a compiled model's kernel is built, and what it allocates at a rate.
type Make = (fn(f64) -> Box<dyn Effect>, fn(f64) -> u64);

/// A registered model entry for a mode-based effect category: the single source of truth mapping
/// `(effect_type, model_id)` <-> `(legacy_mode, parameter_set, kernel)`.
pub struct ModelEntry {
    /// Effect Type parameter value (id 2, 0-based).
    pub effect_type: u32,
    /// Stable model item id (RFC 0052, <= 64 bytes).
    pub model_id: &'static str,
    /// Human-readable display name of this model.
    pub display_name: &'static str,
    /// Parameter set namespace (the high byte `param_id >> 8` of this model's parameters).
    pub parameter_set: u32,
    /// Legacy Mode parameter value (id 1, 1-based), if this model maps from a legacy mode.
    pub legacy_mode: Option<u32>,
    kernel: Option<Make>,
    skips_asleep: bool,
}

impl ModelEntry {
    /// Whether this model entry has a compiled kernel attached.
    pub const fn has_kernel(&self) -> bool {
        self.kernel.is_some()
    }
}

const fn model<K: Kernel + Send + 'static>(
    effect_type: u32,
    model_id: &'static str,
    display_name: &'static str,
    legacy_mode: u32,
    skips_asleep: bool,
) -> ModelEntry {
    ModelEntry {
        effect_type,
        model_id,
        display_name,
        parameter_set: legacy_mode,
        legacy_mode: Some(legacy_mode),
        kernel: Some((make::<K>, bytes::<K>)),
        skips_asleep,
    }
}

/// Return the model registry for a mode-based plugin id.
pub fn models(plugin_id: &str) -> Option<&'static [ModelEntry]> {
    match plugin_id {
        "org.oscairn.effects.reverb" => Some(Reverb::MODELS),
        "org.oscairn.effects.delay" => Some(Delay::MODELS),
        "org.oscairn.effects.eq" => Some(Eq::MODELS),
        "org.oscairn.effects.dynamics" => Some(Dynamics::MODELS),
        "org.oscairn.effects.tremolo-rotary" => Some(TremoloRotary::MODELS),
        "org.oscairn.effects.chorus" => Some(Chorus::MODELS),
        "org.oscairn.effects.amp-chain" => Some(AmpChain::MODELS),
        _ => None,
    }
}

/// Look up a registered model by `(plugin_id, model_id)`.
pub fn model_by_id(plugin_id: &str, model_id: &str) -> Option<&'static ModelEntry> {
    models(plugin_id)?.iter().find(|m| m.model_id == model_id)
}

/// Look up the default (first registered) model for `(plugin_id, effect_type)`.
pub fn default_model_for_type(plugin_id: &str, effect_type: u32) -> Option<&'static ModelEntry> {
    models(plugin_id)?.iter().find(|m| m.effect_type == effect_type)
}

/// Look up the `(Type, model_id)` mapping for any mode-based plugin id and legacy Mode number.
pub fn legacy_mode_mapping(plugin_id: &str, mode: u32) -> Option<LegacyModeMapping> {
    let entry = models(plugin_id)?.iter().find(|m| m.legacy_mode == Some(mode))?;
    Some(LegacyModeMapping { mode, effect_type: entry.effect_type, model_id: entry.model_id })
}

pub trait Category: Send + 'static {
    const DESCRIPTOR: Descriptor;
    const PARAMS: &'static [Param];
    const TEXT: &'static [Fmt];
    const MODELS: &'static [ModelEntry];
}

pub struct Reverb;
impl Category for Reverb {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.reverb",
        name: c"Oscairn FX Reverb",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.8.1",
        description: c"Reverbs, one mode per algorithm",
        features: &[c"audio-effect", c"reverb", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::REVERB;
    const TEXT: &'static [Fmt] = tables::REVERB_TEXT;
    // Types: 0 Hall, 1 Room, 2 Plate (Yamaha SPX Stage maps to Hall; no separate Stage Type).
    const MODELS: &'static [ModelEntry] = &[
        model::<reverb1::Reverb1>(1, "org.oscairn.reverb.oscairn-room", "Oscairn", 1, true),
        model::<reverb2::Reverb2>(0, "org.oscairn.reverb.oscairn-hall", "Oscairn", 2, false),
        model::<hall::HallReverb>(0, "org.oscairn.reverb.yamaha-rev-x-hall", "Yamaha REV-X Hall", 3, true),
        model::<tank::HallB>(0, "org.oscairn.reverb.yamaha-spx-hall", "Yamaha SPX Hall", 4, true),
        model::<tank::StageA>(0, "org.oscairn.reverb.yamaha-spx-stage", "Yamaha SPX Stage", 5, true),
        model::<tank::HallC>(0, "org.oscairn.reverb.yamaha-r3-hall", "Yamaha R3 Hall", 6, true),
        model::<monotank::HallD>(0, "org.oscairn.reverb.yamaha-hd-hall", "Yamaha HD Hall", 7, true),
        model::<monotank::RoomA>(1, "org.oscairn.reverb.yamaha-hd-room", "Yamaha HD Room", 8, true),
        model::<monotank::PlateA>(2, "org.oscairn.reverb.yamaha-hd-plate", "Yamaha HD Plate", 9, true),
    ];
}

pub struct Delay;
impl Category for Delay {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.delay",
        name: c"Oscairn FX Delay",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.3.1",
        description: c"Delays, one mode per design",
        features: &[c"audio-effect", c"delay", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::DELAY;
    const TEXT: &'static [Fmt] = tables::DELAY_TEXT;
    // Types: 0 Cross Delay, 1 Stereo Delay, 2 LCR Delay, 3 Mono Delay.
    const MODELS: &'static [ModelEntry] = &[
        model::<cross::TempoCrossDelay>(0, "org.oscairn.delay.yamaha-tempo-cross-delay", "Yamaha Tempo Cross Delay", 1, true),
        model::<cross::CrossDelay>(0, "org.oscairn.delay.yamaha-cross-delay", "Yamaha Cross Delay", 2, true),
        model::<cross::TempoStereoDelay>(1, "org.oscairn.delay.yamaha-tempo-delay-stereo", "Yamaha Tempo Delay Stereo", 3, true),
        model::<delays::LrDelay>(1, "org.oscairn.delay.yamaha-delay-lr", "Yamaha Delay LR", 4, true),
        model::<delays::LcrDelay>(2, "org.oscairn.delay.yamaha-delay-lcr", "Yamaha Delay LCR", 5, true),
        model::<delays::TempoMonoDelay>(3, "org.oscairn.delay.yamaha-tempo-delay-mono", "Yamaha Tempo Delay Mono", 6, true),
    ];
}

pub struct Eq;
impl Category for Eq {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.eq",
        name: c"Oscairn FX EQ",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.2.1",
        description: c"Equalizers, one mode per design",
        features: &[c"audio-effect", c"equalizer", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::EQ;
    const TEXT: &'static [Fmt] = tables::EQ_TEXT;
    // Types: 0 Parametric EQ (unified across all four models).
    const MODELS: &'static [ModelEntry] = &[
        model::<eqs::FiveBandEq>(0, "org.oscairn.eq.yamaha-vcm-eq-501", "Yamaha VCM EQ 501", 1, true),
        model::<eqs::TwoBandEq>(0, "org.oscairn.eq.yamaha-2-band-eq", "Yamaha 2-Band EQ", 2, true),
        model::<eqs::ThreeBandEq>(0, "org.oscairn.eq.yamaha-3-band-eq", "Yamaha 3-Band EQ", 3, true),
        model::<eqs::MasterEq>(0, "org.oscairn.eq.yamaha-5-band-eq", "Yamaha 5-Band EQ", 4, true),
    ];
}

pub struct Dynamics;
impl Category for Dynamics {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.dynamics",
        name: c"Oscairn FX Dynamics",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.4.1",
        description: c"Compressors and other dynamics, one mode per design",
        features: &[c"audio-effect", c"compressor", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::DYNAMICS;
    const TEXT: &'static [Fmt] = tables::DYNAMICS_TEXT;
    // Types: 0 Compressor.
    const MODELS: &'static [ModelEntry] = &[
        model::<dynamics::CircuitCompressor>(0, "org.oscairn.dynamics.yamaha-vcm-compressor-376", "Yamaha VCM Compressor 376", 1, true),
        model::<dynamics::CompressorA>(0, "org.oscairn.dynamics.yamaha-classic-compressor", "Yamaha Classic Compressor", 2, true),
    ];
}

pub struct TremoloRotary;
impl Category for TremoloRotary {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.tremolo-rotary",
        name: c"Oscairn FX Tremolo & Rotary",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.3.1",
        description: c"Tremolos and rotary speakers, one mode per design",
        features: &[c"audio-effect", c"tremolo", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::TREMOLO_ROTARY;
    const TEXT: &'static [Fmt] = tables::TREMOLO_ROTARY_TEXT;
    // Types: 0 Rotary, 1 Auto Pan, 2 Tremolo.
    const MODELS: &'static [ModelEntry] = &[
        model::<tremolo_rotary::RotarySpeaker>(0, "org.oscairn.rotary.yamaha-rotary-speaker-1", "Yamaha Rotary Speaker 1", 1, false),
        model::<tremolo_rotary::AutoPan>(1, "org.oscairn.tremolo.yamaha-auto-pan", "Yamaha Auto Pan", 2, false),
        model::<tremolo_rotary::Tremolo>(2, "org.oscairn.tremolo.yamaha-tremolo", "Yamaha Tremolo", 3, false),
    ];
}

pub struct Chorus;
impl Category for Chorus {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.chorus",
        name: c"Oscairn FX Chorus",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.3.1",
        description: c"Choruses and modulators, one mode per design",
        features: &[c"audio-effect", c"chorus", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::CHORUS;
    const TEXT: &'static [Fmt] = tables::CHORUS_TEXT;
    // Types: 0 Chorus, 1 Dual Modulator, 2 Detune.
    const MODELS: &'static [ModelEntry] = &[
        model::<chorus::ChorusA>(0, "org.oscairn.chorus.yamaha-g-chorus", "Yamaha G Chorus", 1, false),
        model::<chorus::ChorusB>(0, "org.oscairn.chorus.yamaha-spx-chorus", "Yamaha SPX Chorus", 2, false),
        model::<chorus::DualModulator>(1, "org.oscairn.chorus.yamaha-2-modulator", "Yamaha 2 Modulator", 3, false),
        model::<chorus::ChorusC>(0, "org.oscairn.chorus.yamaha-symphonic", "Yamaha Symphonic", 4, false),
        model::<chorus::DualDetune>(2, "org.oscairn.chorus.yamaha-ensemble-detune", "Yamaha Ensemble Detune", 5, false),
    ];
}

pub struct AmpChain;
impl Category for AmpChain {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.amp-chain",
        name: c"Oscairn FX Amp Chain",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.3.1",
        description: c"Amp and effects chains, one mode per design",
        features: &[c"audio-effect", c"distortion", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::AMP_CHAIN;
    const TEXT: &'static [Fmt] = tables::AMP_CHAIN_TEXT;
    // Types: 0 Amp.
    const MODELS: &'static [ModelEntry] = &[model::<amp_chain::AmpChain>(0, "org.oscairn.amp.yamaha-multi-fx", "Yamaha Multi FX", 1, false)];
}

pub type ReverbFx = ModeFx<Reverb>;
pub type DelayFx = ModeFx<Delay>;
pub type EqFx = ModeFx<Eq>;
pub type DynamicsFx = ModeFx<Dynamics>;
pub type TremoloRotaryFx = ModeFx<TremoloRotary>;
pub type ChorusFx = ModeFx<Chorus>;
pub type AmpChainFx = ModeFx<AmpChain>;

pub struct ModeFx<C: Category> {
    host: Host,
    values: Vec<f32>, // by table index, as the kernels read them
    wanted: &'static ModelEntry,
    model_sha256: Sha256,
    rate: f64,
    active: bool,
    fx: Option<Box<dyn Effect>>,
    fx_model: Option<&'static ModelEntry>, // the model `fx` was built for (`None` until built)
    unheard: bool,                         // no block since activation or reset: a state loaded now rebuilds, as on a fresh instance
    asked: bool,                           // a main-thread callback is pending
    rescan: u32,                           // parameter rescan flags owed to the host
    events: Cell<bool>,                    // an event came in this block
    dirty: bool,                           // values changed since the kernel's table was loaded
    _category: PhantomData<C>,
}

impl<C: Category> ModeFx<C> {
    fn model_by_legacy_mode(mode: u32) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.legacy_mode == Some(mode))
    }
    fn model_by_id(model_id: &str) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.model_id == model_id)
    }
    fn default_model_for_type(effect_type: u32) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.effect_type == effect_type)
    }
    fn default_model() -> &'static ModelEntry {
        C::PARAMS.iter().find(|p| p.id == MODE_PARAM_ID).and_then(|p| Self::model_by_legacy_mode(p.default.round() as u32)).unwrap_or(&C::MODELS[0])
    }
    fn needs_rebuild(&self) -> bool {
        self.fx_model.map(|m| m.model_id) != Some(self.wanted.model_id)
    }
    fn select_model(&mut self, entry: &'static ModelEntry, sha256: Sha256) {
        self.wanted = entry;
        self.model_sha256 = sha256;
        if let Some(i) = C::PARAMS.iter().position(|p| p.id == TYPE_PARAM_ID) {
            self.values[i] = entry.effect_type as f32;
        }
        if let Some(mode) = entry.legacy_mode {
            if let Some(i) = C::PARAMS.iter().position(|p| p.id == MODE_PARAM_ID) {
                self.values[i] = mode as f32;
            }
        }
    }
    fn set(&mut self, id: u32, value: f64) {
        let Some(i) = C::PARAMS.iter().position(|p| p.id == id) else { return };
        if !value.is_finite() {
            return;
        }
        if id == MODE_PARAM_ID {
            let m = value.round() as u32;
            if let Some(entry) = Self::model_by_legacy_mode(m) {
                self.select_model(entry, Sha256::EMPTY);
            }
            return;
        }
        if id == TYPE_PARAM_ID {
            let t = C::PARAMS[i].clamp(value).round() as u32;
            self.values[i] = t as f32;
            if self.wanted.effect_type != t {
                if let Some(entry) = Self::default_model_for_type(t) {
                    self.select_model(entry, Sha256::EMPTY);
                }
            }
            return;
        }
        self.values[i] = C::PARAMS[i].clamp(value) as f32;
        self.dirty = true;
    }
    /// Load the active model's parameter set into its kernel's table.
    fn load_values(&mut self) {
        let Some(fx) = self.fx.as_mut() else { return };
        let Some(model) = self.fx_model else { return };
        self.dirty = false;
        let table = fx.params();
        for (p, v) in C::PARAMS.iter().zip(&self.values) {
            if p.id >> 8 == model.parameter_set {
                table[(p.id & 0xff) as usize] = *v;
            }
        }
    }
    fn build(&mut self) {
        self.fx_model = Some(self.wanted);
        self.fx = self.wanted.kernel.map(|(make, _)| make(self.rate));
        self.load_values();
        if let Some(fx) = self.fx.as_mut() {
            fx.initialize();
        }
    }
    fn take_values(&mut self, params: &Params) {
        self.dirty = true;
        for i in 0..C::PARAMS.len() {
            self.values[i] = params.at(i) as f32;
        }
    }
    fn sync_params_for_model(&self, params: &Params, entry: &ModelEntry) {
        params.set(TYPE_PARAM_ID, entry.effect_type as f64);
        if let Some(mode) = entry.legacy_mode {
            params.set(MODE_PARAM_ID, mode as f64);
        }
    }
    fn after_load(&mut self) {
        if self.active && (self.needs_rebuild() || self.unheard) {
            self.build();
        }
    }
    fn asleep(&self) -> bool {
        let skips = self.fx_model.is_some_and(|m| m.skips_asleep);
        self.fx.as_ref().is_some_and(|fx| skips && !fx.tail() && !fx.holds_input())
    }
}

impl<C: Category> Plugin for ModeFx<C> {
    const DESCRIPTOR: Descriptor = C::DESCRIPTOR;
    const PARAMS: &'static [Param] = C::PARAMS;
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;
    /// Version 2 writes the active `(effect_type, model_id, sha256)` choice in the state body (`MDL2`).
    /// Version 1 states have an empty body and migrate via legacy `Mode` (id 1).
    const STATE_VERSION: u32 = 2;

    fn new(host: Host) -> Self {
        let default = Self::default_model();
        let mut s = ModeFx {
            host,
            values: vec![0.0; C::PARAMS.len()],
            wanted: default,
            model_sha256: Sha256::EMPTY,
            rate: 48000.0,
            active: false,
            fx: None,
            fx_model: None,
            unheard: false,
            asked: false,
            rescan: 0,
            events: Cell::new(false),
            dirty: true,
            _category: PhantomData,
        };
        for p in C::PARAMS {
            s.set(p.id, p.default);
        }
        s
    }
    fn activate(&mut self, rate: f64, _max_frames: u32) {
        self.rate = rate;
        self.active = true;
        self.build();
        self.unheard = true;
    }
    fn deactivate(&mut self) {
        self.active = false;
        self.fx = None;
        self.fx_model = None;
    }
    fn reset(&mut self) {
        self.load_values();
        if let Some(fx) = self.fx.as_mut() {
            fx.initialize();
        }
        self.unheard = true;
    }
    fn event(&mut self, event: &Event, block: &mut Block) {
        self.events.set(true);
        if let Event::Param { id, value, .. } = *event {
            self.set(id, value);
            if id == MODE_PARAM_ID && value.is_finite() {
                if let Some(entry) = Self::model_by_legacy_mode(value.round() as u32) {
                    let params = block.params();
                    let target = entry.effect_type as f64;
                    if (params.get(TYPE_PARAM_ID) - target).abs() > 1e-9 {
                        params.set(TYPE_PARAM_ID, target);
                        self.rescan |= CLAP_PARAM_RESCAN_VALUES;
                        if !self.asked {
                            self.asked = true;
                            self.host.request_callback();
                        }
                    }
                }
            } else if id == TYPE_PARAM_ID && value.is_finite() {
                if let Some(mode) = self.wanted.legacy_mode {
                    let params = block.params();
                    let target = mode as f64;
                    if (params.get(MODE_PARAM_ID) - target).abs() > 1e-9 {
                        params.set(MODE_PARAM_ID, target);
                        self.rescan |= CLAP_PARAM_RESCAN_VALUES;
                        if !self.asked {
                            self.asked = true;
                            self.host.request_callback();
                        }
                    }
                }
            }
            if self.needs_rebuild() && !self.asked {
                self.asked = true;
                self.host.request_callback();
            }
        }
    }
    fn render(&mut self, block: &mut Block) {
        let _ftz = Ftz::new();
        if self.needs_rebuild() && !self.asked {
            self.asked = true;
            self.host.request_callback();
        }
        if self.fx.is_none() {
            return; // a model without a compiled kernel: the input, already in the outputs, passes
        }
        self.unheard = false;
        let tempo = block.transport().filter(|t| t.flags & CLAP_TRANSPORT_HAS_TEMPO != 0 && t.tempo > 0.0).map_or(120.0, |t| t.tempo);
        if self.dirty {
            self.load_values();
        }
        let asleep = self.asleep() && !self.events.get();
        let Some([left, right]) = block.outputs::<2>(0) else { return };
        // Asleep and nothing coming in: a host honoring CLAP_PROCESS_SLEEP would not make this call, so it plays
        // silence and changes nothing. (shortcut: per run, where the C++ build looks at the whole host block; they
        // differ only in a block with an event after silent frames.)
        if asleep && !sound(left, right) {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        if let Some(fx) = self.fx.as_mut() {
            fx.run(tempo, left, right);
        }
    }
    fn status(&self, input_silent: bool) -> Status {
        self.events.set(false);
        let held = self.fx.as_ref().is_some_and(|fx| fx.tail() || fx.holds_input());
        if input_silent && !held {
            Status::Sleep
        } else {
            Status::Continue
        }
    }
    fn on_main_thread(&mut self) {
        self.asked = false;
        if self.active && self.needs_rebuild() {
            self.build();
        }
        if self.rescan != 0 {
            self.host.rescan_params(std::mem::take(&mut self.rescan));
        }
    }
    fn save(&self, body: &mut Vec<u8>) {
        encode_model_body(body, self.wanted.effect_type, self.wanted.model_id, self.model_sha256.as_str());
    }
    fn load(&mut self, _version: u32, body: &[u8], params: &Params) -> Result<(), String> {
        let (entry, sha256) = match decode_state_model_body(body).map_err(str::to_owned)? {
            Some(choice) => match Self::model_by_id(choice.model_id) {
                Some(entry) => (entry, Sha256::from_str(choice.sha256)),
                None => {
                    let fallback = Self::default_model_for_type(choice.effect_type)
                        .or_else(|| Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32))
                        .unwrap_or_else(Self::default_model);
                    (fallback, Sha256::EMPTY)
                }
            },
            None => {
                let entry = Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32).unwrap_or_else(Self::default_model);
                (entry, Sha256::EMPTY)
            }
        };
        self.sync_params_for_model(params, entry);
        self.take_values(params);
        self.select_model(entry, sha256);
        self.after_load();
        Ok(())
    }
    /// The C++ build's state: `oscairn-effects-1 <plugin id>`, then one `id=value` line per parameter. Unknown ids
    /// are skipped, missing ones keep their defaults, an unknown mode keeps the default mode.
    fn load_foreign(&mut self, bytes: &[u8], params: &Params) -> Result<(), String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "not text")?;
        let header = format!("oscairn-effects-1 {}\n", C::DESCRIPTOR.id.to_str().unwrap_or_default());
        let body = text.strip_prefix(header.as_str()).ok_or("not a state of this plugin")?;
        let mut parsed = Vec::new();
        for line in body.split_terminator('\n') {
            let (id, v) = line.split_once('=').ok_or("a line without =")?;
            let id: u32 = id.parse().map_err(|_| "a bad id")?;
            let v: f64 = v.trim_end().parse().map_err(|_| "a bad value")?;
            if !v.is_finite() {
                return Err("a value that is not finite".into());
            }
            parsed.push((id, v));
        }
        for (id, v) in parsed {
            if id == MODE_PARAM_ID && Self::model_by_legacy_mode(v.round() as u32).is_none() {
                continue;
            }
            // As the C++ build: the value as a float, clamped.
            params.set(id, v as f32 as f64);
        }
        let entry = Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32).unwrap_or_else(Self::default_model);
        self.sync_params_for_model(params, entry);
        self.take_values(params);
        self.select_model(entry, Sha256::EMPTY);
        self.after_load();
        Ok(())
    }
    fn value_to_text(id: u32, value: f64) -> Result<String, ()> {
        let i = C::PARAMS.iter().position(|p| p.id == id).ok_or(())?;
        Ok(C::TEXT[i].text(C::PARAMS[i].min, C::PARAMS[i].max, value).unwrap_or_else(|| C::PARAMS[i].text(value)))
    }
    fn memory(&self, rate: f64, _max_frames: u32) -> Option<Memory> {
        let kernel = self.wanted.kernel.map_or(0, |(_, bytes)| bytes(rate));
        Some(Memory { shared_bytes: 0, context_bytes: (std::mem::size_of::<Self>() + 4 * C::PARAMS.len()) as u64 + kernel, asset_bytes: 0 })
    }
}
