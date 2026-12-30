// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mode-based effect plugins (`org.oscairn.effects.*`): one plugin per effect category, a visible stepped Type
//! parameter (id 2), a hidden legacy Mode parameter (id 1), and a unified model registry (`Category::MODELS`) mapping
//! `(effect_type, model_id)` <-> `(legacy_mode, parameter_set, kernel)`. The selected model's kernel runs in blocks of
//! 16 frames ([`Framed`]); a model change builds the new kernel on the main thread.
use crate::denormals::Ftz;
use crate::effect_model::{self, HostResolution, PickerSpec};
use crate::tables;
use crate::text::Fmt;
use oscairn_effects_dsp::block::sound;
use oscairn_effects_dsp::block::Framed;
use oscairn_effects_dsp::{
    amp_chain, amp_simulator, amp_simulator_2, analog_delay, analog_phaser, auto_synth, bbd_chorus, bbd_ensemble, bbd_flanger, beat_repeat, bit_crusher,
    booster, burst, channel_strip, chorus, clean_combo, comb_room, comp, comp_distortion, control_delay, control_filter, control_sweep, cross, damper, delays,
    distortion_delay, dynamic_sweep, dynamics, enhancer, ensemble, envelope_ring, eqs, flanger, hd_reverb, high_gain_head, isolator, lead_stack, level_comp,
    lofi, mid_side, mini_filter, modulated_drive, multi_fx, multiband, oscairn_amp, oscairn_chorus, oscairn_delay, oscairn_tremolo, parallel, phaser,
    pitch_shift, plate, presence, rev_x_hall, rev_x_room, reverb1, reverb2, ring_modulator, scooped_combo, shimmer, slice, spiral, stereo_optimizer,
    stereo_preamp, talking, tank, tape_delay, tech_modulation, tremolo_rotary, turntable, two_channel_combo, vinyl_break, vocoder, voiced_clean_combo,
    voiced_overdrive, wah, wave_folder, EffectVoicing, Kernel, BLOCK, MAX_PARAMS,
};
use oscairn_plugin::clap_sys::events::CLAP_TRANSPORT_HAS_TEMPO;
use oscairn_plugin::clap_sys::ext::log::{clap_host_log, CLAP_EXT_LOG, CLAP_LOG_WARNING};
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_RESCAN_VALUES;
use oscairn_plugin::clap_sys::host::clap_host;
use oscairn_plugin::{AudioPort, Block, Descriptor, Event, Host, Memory, Param, Params, Plugin, Status};
use std::cell::Cell;
use std::ffi::CString;
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Legacy Mode parameter id (hidden; kept for saved states and existing assignments).
pub const MODE_PARAM_ID: u32 = 1;
/// Effect Type parameter id (0-based stepped selector; `fits` filter target for model pickers).
pub const TYPE_PARAM_ID: u32 = 2;
/// Magic prefix for the active model choice in `ModeFx` state version 2's body.
pub const STATE_MODEL_MAGIC: &[u8; 4] = b"MDL2";
/// How much of the side input `render` copies at once.
const SIDE_FRAMES: usize = 256;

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
pub(crate) struct Sha256 {
    buf: [u8; 64],
    len: u8,
}

impl Sha256 {
    pub(crate) const EMPTY: Self = Self { buf: [0; 64], len: 0 };

    pub(crate) fn from_str(s: &str) -> Self {
        let bytes = s.as_bytes();
        let n = bytes.len().min(64);
        let mut buf = [0u8; 64];
        buf[..n].copy_from_slice(&bytes[..n]);
        Self { buf, len: n as u8 }
    }

    pub(crate) fn as_str(&self) -> &str {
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
    fn set_voicing(&mut self, voicing: EffectVoicing);
    fn initialize(&mut self);
    fn run(&mut self, tempo: f64, side: Option<[&[f32]; 2]>, left: &mut [f32], right: &mut [f32]);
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
    fn set_voicing(&mut self, voicing: EffectVoicing) {
        self.framed.set_voicing(voicing);
    }
    fn initialize(&mut self) {
        self.framed.initialize(&mut self.memory);
    }
    fn run(&mut self, tempo: f64, side: Option<[&[f32]; 2]>, left: &mut [f32], right: &mut [f32]) {
        self.framed.run(tempo, &mut self.memory, side, left, right);
    }
    fn tail(&self) -> bool {
        self.framed.tail()
    }
    fn holds_input(&self) -> bool {
        self.framed.holds_input()
    }
}

fn make<K: Kernel + Send + 'static>(rate: f64) -> Box<dyn Effect> {
    let mut memory = vec![0.0; K::memory(rate)];
    // Every page touched here, on the main thread: a kernel need not clear a long line before it first writes there.
    std::hint::black_box(&mut memory).fill(0.0);
    Box::new(Fx::<K> { framed: Framed::new(rate, [0.0; MAX_PARAMS]), memory })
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
    /// Whether this entry is a built-in Oscairn model (selected by `set_item(NULL)` and reported as `get_item -> false`).
    pub built_in: bool,
    kernel: Option<Make>,
    skips_asleep: bool,
}

impl ModelEntry {
    /// Whether this model entry has a compiled kernel attached.
    pub const fn has_kernel(&self) -> bool {
        self.kernel.is_some()
    }

    fn make_effect(&self, rate: f64) -> Option<Box<dyn Effect>> {
        self.kernel.map(|(make, _)| make(rate))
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
        built_in: false,
        kernel: Some((make::<K>, bytes::<K>)),
        skips_asleep,
    }
}

const fn built_in_model<K: Kernel + Send + 'static>(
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
        built_in: true,
        kernel: Some((make::<K>, bytes::<K>)),
        skips_asleep,
    }
}

const fn built_in_model_param_set<K: Kernel + Send + 'static>(
    effect_type: u32,
    model_id: &'static str,
    display_name: &'static str,
    parameter_set: u32,
    skips_asleep: bool,
) -> ModelEntry {
    ModelEntry { effect_type, model_id, display_name, parameter_set, legacy_mode: None, built_in: true, kernel: Some((make::<K>, bytes::<K>)), skips_asleep }
}

/// A model of a Type that never was a Mode: it has a parameter set and no legacy Mode.
const fn model_param_set<K: Kernel + Send + 'static>(
    effect_type: u32,
    model_id: &'static str,
    display_name: &'static str,
    parameter_set: u32,
    skips_asleep: bool,
) -> ModelEntry {
    ModelEntry { effect_type, model_id, display_name, parameter_set, legacy_mode: None, built_in: false, kernel: Some((make::<K>, bytes::<K>)), skips_asleep }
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
        "org.oscairn.effects.vocoder" => Some(Vocoder::MODELS),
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

/// Look up the built-in `Oscairn` neutral model for `(plugin_id, effect_type)`. A Type-0 model is also
/// the shared neutral fallback for types that do not have one yet (for example Reverb Plate). Never fall
/// back to a built-in model of a different, nonzero Type.
pub fn built_in_model_for_type(plugin_id: &str, effect_type: u32) -> Option<&'static ModelEntry> {
    let list = models(plugin_id)?;
    list.iter().find(|m| m.built_in && m.effect_type == effect_type).or_else(|| list.iter().find(|m| m.built_in && m.effect_type == 0))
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
    /// The main input, then the side input of a category whose kernels take one ([`Kernel::side`]).
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
}

pub struct Reverb;
impl Category for Reverb {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.reverb",
        name: c"Oscairn FX Reverb",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.11.5",
        description: c"Reverbs, one mode per algorithm",
        features: &[c"audio-effect", c"reverb", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::REVERB;
    const TEXT: &'static [Fmt] = tables::REVERB_TEXT;
    // Types: 0 Hall, 1 Room, 2 Plate, 3 Gated Reverb, 4 Reverse Reverb, 5 Shimmer Reverb, 6 Space Simulator, 7 Damper
    // Resonance, 8 Early Reflection (Yamaha SPX Stage maps to Hall; no separate Stage Type).
    const MODELS: &'static [ModelEntry] = &[
        built_in_model::<reverb1::Reverb1>(1, "org.oscairn.reverb.oscairn-room", "Oscairn", 1, true),
        built_in_model::<reverb2::Reverb2>(0, "org.oscairn.reverb.oscairn-hall", "Oscairn", 2, false),
        model::<rev_x_hall::RevXHall>(0, "org.oscairn.reverb.yamaha-rev-x-hall", "Yamaha REV-X Hall", 3, true),
        model::<tank::HallB>(0, "org.oscairn.reverb.yamaha-spx-hall", "Yamaha SPX Hall", 4, true),
        model::<tank::StageA>(0, "org.oscairn.reverb.yamaha-spx-stage", "Yamaha SPX Stage", 5, true),
        model::<tank::HallC>(0, "org.oscairn.reverb.yamaha-r3-hall", "Yamaha R3 Hall", 6, true),
        model::<hd_reverb::HallD>(0, "org.oscairn.reverb.yamaha-hd-hall", "Yamaha HD Hall", 7, true),
        model::<hd_reverb::RoomA>(1, "org.oscairn.reverb.yamaha-hd-room", "Yamaha HD Room", 8, true),
        built_in_model_param_set::<plate::OscairnPlate>(2, "org.oscairn.reverb.oscairn-plate", "Oscairn", 9, true),
        model::<hd_reverb::PlateA>(2, "org.oscairn.reverb.yamaha-hd-plate", "Yamaha HD Plate", 9, true),
        model_param_set::<rev_x_room::RevXRoom>(1, "org.oscairn.reverb.yamaha-rev-x-room", "Yamaha REV-X Room", 10, true),
        model_param_set::<comb_room::R3Room>(1, "org.oscairn.reverb.yamaha-r3-room", "Yamaha R3 Room", 11, true),
        model_param_set::<comb_room::SpxRoom>(1, "org.oscairn.reverb.yamaha-spx-room", "Yamaha SPX Room", 11, true),
        model_param_set::<comb_room::R3Plate>(2, "org.oscairn.reverb.yamaha-r3-plate", "Yamaha R3 Plate", 12, true),
        built_in_model_param_set::<burst::OscairnGated>(3, "org.oscairn.reverb.oscairn-gated-reverb", "Oscairn", 14, true),
        model_param_set::<burst::GatedReverb>(3, "org.oscairn.reverb.yamaha-gated-reverb", "Yamaha Gated Reverb", 14, true),
        built_in_model_param_set::<burst::OscairnReverse>(4, "org.oscairn.reverb.oscairn-reverse-reverb", "Oscairn", 15, true),
        model_param_set::<burst::ReverseReverb>(4, "org.oscairn.reverb.yamaha-reverse-reverb", "Yamaha Reverse Reverb", 15, true),
        built_in_model_param_set::<shimmer::OscairnShimmer>(5, "org.oscairn.reverb.oscairn-shimmer-reverb", "Oscairn", 16, true),
        model_param_set::<shimmer::ShimmerReverb>(5, "org.oscairn.reverb.yamaha-shimmer-reverb", "Yamaha Shimmer Reverb", 16, true),
        built_in_model_param_set::<comb_room::OscairnSpace>(6, "org.oscairn.reverb.oscairn-space-simulator", "Oscairn", 13, true),
        model_param_set::<comb_room::SpaceSimulator>(6, "org.oscairn.reverb.yamaha-space-simulator", "Yamaha Space Simulator", 13, true),
        built_in_model_param_set::<damper::OscairnDamper>(7, "org.oscairn.reverb.oscairn-damper-resonance", "Oscairn", 17, true),
        model_param_set::<damper::DamperResonance>(7, "org.oscairn.reverb.yamaha-damper-resonance", "Yamaha Damper Resonance", 17, true),
        built_in_model_param_set::<burst::OscairnEarly>(8, "org.oscairn.reverb.oscairn-early-reflection", "Oscairn", 18, true),
        model_param_set::<burst::EarlyReflection>(8, "org.oscairn.reverb.yamaha-early-reflection", "Yamaha Early Reflection", 18, true),
    ];
}

pub struct Delay;
impl Category for Delay {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.delay",
        name: c"Oscairn FX Delay",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.6.5",
        description: c"Delays, one mode per design",
        features: &[c"audio-effect", c"delay", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::DELAY;
    const TEXT: &'static [Fmt] = tables::DELAY_TEXT;
    // Types: 0 Cross Delay, 1 Stereo Delay, 2 LCR Delay, 3 Mono Delay, 4 Analog Delay.
    const MODELS: &'static [ModelEntry] = &[
        built_in_model_param_set::<oscairn_delay::OscairnCrossDelay>(0, "org.oscairn.delay.oscairn-cross-delay", "Oscairn", 2, true),
        model::<cross::TempoCrossDelay>(0, "org.oscairn.delay.yamaha-tempo-cross-delay", "Yamaha Tempo Cross Delay", 1, true),
        model::<cross::CrossDelay>(0, "org.oscairn.delay.yamaha-cross-delay", "Yamaha Cross Delay", 2, true),
        built_in_model_param_set::<oscairn_delay::OscairnStereoDelay>(1, "org.oscairn.delay.oscairn-stereo-delay", "Oscairn", 4, true),
        model::<cross::TempoStereoDelay>(1, "org.oscairn.delay.yamaha-tempo-delay-stereo", "Yamaha Tempo Delay Stereo", 3, true),
        model::<delays::LrDelay>(1, "org.oscairn.delay.yamaha-delay-lr", "Yamaha Delay LR", 4, true),
        built_in_model_param_set::<oscairn_delay::OscairnLcrDelay>(2, "org.oscairn.delay.oscairn-lcr-delay", "Oscairn", 5, true),
        model::<delays::LcrDelay>(2, "org.oscairn.delay.yamaha-delay-lcr", "Yamaha Delay LCR", 5, true),
        built_in_model_param_set::<oscairn_delay::OscairnMonoDelay>(3, "org.oscairn.delay.oscairn-mono-delay", "Oscairn", 6, true),
        model::<delays::TempoMonoDelay>(3, "org.oscairn.delay.yamaha-tempo-delay-mono", "Yamaha Tempo Delay Mono", 6, true),
        built_in_model_param_set::<analog_delay::OscairnAnalogDelay>(4, "org.oscairn.delay.oscairn-analog-delay", "Oscairn", 7, true),
        model_param_set::<analog_delay::YamahaAnalogDelayRetro>(4, "org.oscairn.delay.yamaha-analog-delay-retro", "Yamaha Analog Delay Retro", 7, true),
        model_param_set::<analog_delay::YamahaAnalogDelayModern>(4, "org.oscairn.delay.yamaha-analog-delay-modern", "Yamaha Analog Delay Modern", 7, true),
        model_param_set::<tape_delay::TapeDelay>(4, "org.oscairn.delay.roland-re-201-space-echo", "Roland RE-201 Space Echo", 7, true),
        built_in_model_param_set::<control_delay::OscairnControlDelay>(5, "org.oscairn.delay.oscairn-control-delay", "Oscairn", 8, true),
        model_param_set::<control_delay::YamahaControlDelay>(5, "org.oscairn.delay.yamaha-control-delay", "Yamaha Control Delay", 8, true),
        built_in_model_param_set::<beat_repeat::OscairnBeatRepeat>(6, "org.oscairn.delay.oscairn-beat-repeat", "Oscairn", 9, false),
        model_param_set::<beat_repeat::YamahaBeatRepeat>(6, "org.oscairn.delay.yamaha-beat-repeat", "Yamaha Beat Repeat", 9, false),
        built_in_model_param_set::<vinyl_break::OscairnVinylBreak>(7, "org.oscairn.delay.oscairn-vinyl-break", "Oscairn", 10, true),
        model_param_set::<vinyl_break::YamahaVinylBreak>(7, "org.oscairn.delay.yamaha-vinyl-break", "Yamaha Vinyl Break", 10, true),
    ];
}

pub struct Eq;
impl Category for Eq {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.eq",
        name: c"Oscairn FX EQ",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.5.5",
        description: c"Equalizers, one mode per design",
        features: &[c"audio-effect", c"equalizer", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::EQ;
    const TEXT: &'static [Fmt] = tables::EQ_TEXT;
    // Types: 0 Parametric EQ (unified across all four Yamaha models plus built-in 8-band Oscairn Parametric EQ), 1 Control
    // Filter, 2 Mini Filter, 3 Auto Wah, 4 Touch Wah, 5 Pedal Wah, 6 Dynamic Filter, 7 Talking Modulator, 8 Isolator,
    // 9 Stereo Optimizer, 10 Presence.
    const MODELS: &'static [ModelEntry] = &[
        model::<eqs::FiveBandEq>(0, "org.oscairn.eq.yamaha-vcm-eq-501", "Yamaha VCM EQ 501", 1, true),
        model::<eqs::TwoBandEq>(0, "org.oscairn.eq.yamaha-2-band-eq", "Yamaha 2-Band EQ", 2, true),
        model::<eqs::ThreeBandEq>(0, "org.oscairn.eq.yamaha-3-band-eq", "Yamaha 3-Band EQ", 3, true),
        model::<eqs::MasterEq>(0, "org.oscairn.eq.yamaha-5-band-eq", "Yamaha 5-Band EQ", 4, true),
        built_in_model_param_set::<eqs::ParametricEq>(0, "org.oscairn.eq.oscairn", "Oscairn", 5, true),
        built_in_model_param_set::<control_filter::OscairnControlFilter>(1, "org.oscairn.eq.oscairn-control-filter", "Oscairn", 6, false),
        model_param_set::<control_filter::YamahaControlFilter>(1, "org.oscairn.eq.yamaha-control-filter", "Yamaha Control Filter", 6, false),
        built_in_model_param_set::<mini_filter::OscairnMiniFilter>(2, "org.oscairn.eq.oscairn-mini-filter", "Oscairn", 7, false),
        model_param_set::<mini_filter::YamahaMiniFilter>(2, "org.oscairn.eq.yamaha-vcm-mini-filter", "Yamaha VCM Mini Filter", 7, false),
        built_in_model_param_set::<wah::OscairnAutoWah>(3, "org.oscairn.eq.oscairn-auto-wah", "Oscairn", 8, false),
        model_param_set::<wah::YamahaAutoWah>(3, "org.oscairn.eq.yamaha-vcm-auto-wah", "Yamaha VCM Auto Wah", 8, false),
        built_in_model_param_set::<wah::OscairnTouchWah>(4, "org.oscairn.eq.oscairn-touch-wah", "Oscairn", 9, false),
        model_param_set::<wah::YamahaTouchWah>(4, "org.oscairn.eq.yamaha-vcm-touch-wah", "Yamaha VCM Touch Wah", 9, false),
        built_in_model_param_set::<wah::OscairnPedalWah>(5, "org.oscairn.eq.oscairn-pedal-wah", "Oscairn", 10, false),
        model_param_set::<wah::YamahaPedalWah>(5, "org.oscairn.eq.yamaha-vcm-pedal-wah", "Yamaha VCM Pedal Wah", 10, false),
        built_in_model_param_set::<dynamic_sweep::OscairnDynamicFilter>(6, "org.oscairn.eq.oscairn-dynamic-filter", "Oscairn", 11, false),
        model_param_set::<dynamic_sweep::YamahaDynamicFilter>(6, "org.oscairn.eq.yamaha-dynamic-filter", "Yamaha Dynamic Filter", 11, false),
        built_in_model_param_set::<talking::OscairnTalkingModulator>(7, "org.oscairn.eq.oscairn-talking-modulator", "Oscairn", 12, false),
        model_param_set::<talking::YamahaTalkingModulator>(7, "org.oscairn.eq.yamaha-talking-modulator", "Yamaha Talking Modulator", 12, false),
        built_in_model_param_set::<isolator::OscairnIsolator>(8, "org.oscairn.eq.oscairn-isolator", "Oscairn", 13, false),
        model_param_set::<isolator::YamahaIsolator>(8, "org.oscairn.eq.yamaha-isolator", "Yamaha Isolator", 13, false),
        built_in_model_param_set::<stereo_optimizer::OscairnStereoOptimizer>(9, "org.oscairn.eq.oscairn-stereo-optimizer", "Oscairn", 14, false),
        model_param_set::<stereo_optimizer::YamahaStereoOptimizer>(
            9,
            "org.oscairn.eq.yamaha-stereophonic-optimizer",
            "Yamaha Stereophonic Optimizer",
            14,
            false,
        ),
        built_in_model_param_set::<presence::OscairnPresence>(10, "org.oscairn.eq.oscairn-presence", "Oscairn", 15, false),
        model_param_set::<presence::YamahaPresence>(10, "org.oscairn.eq.yamaha-presence", "Yamaha Presence", 15, false),
    ];
}

pub struct Dynamics;
impl Category for Dynamics {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.dynamics",
        name: c"Oscairn FX Dynamics",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.7.5",
        description: c"Compressors and other dynamics, one mode per design",
        features: &[c"audio-effect", c"compressor", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::DYNAMICS;
    const TEXT: &'static [Fmt] = tables::DYNAMICS_TEXT;
    // Types: 0 Compressor, 1 Multiband Compressor, 2 Downward Compressor, 3 Upward Compressor, 4 Parallel Compressor,
    // 5 Mid/Side Compressor, 6 Channel Strip.
    const MODELS: &'static [ModelEntry] = &[
        model::<dynamics::CircuitCompressor>(0, "org.oscairn.dynamics.yamaha-vcm-compressor-376", "Yamaha VCM Compressor 376", 1, true),
        model::<dynamics::CompressorA>(0, "org.oscairn.dynamics.yamaha-classic-compressor", "Yamaha Classic Compressor", 2, true),
        model_param_set::<dynamics::CompressorAVariation>(
            0,
            "org.oscairn.dynamics.yamaha-classic-compressor-variation",
            "Yamaha Classic Compressor Variation",
            2,
            true,
        ),
        built_in_model_param_set::<comp::OscairnCompressor>(0, "org.oscairn.dynamics.oscairn-comp", "Oscairn", 2, true),
        built_in_model_param_set::<multiband::OscairnMultiband>(1, "org.oscairn.dynamics.oscairn-multiband", "Oscairn", 3, true),
        model_param_set::<multiband::YamahaMultiband>(1, "org.oscairn.dynamics.yamaha-multi-band-comp", "Yamaha Multi Band Comp", 3, true),
        built_in_model_param_set::<level_comp::OscairnDownward>(2, "org.oscairn.dynamics.oscairn-downward", "Oscairn", 4, true),
        model_param_set::<level_comp::YamahaUniCompDown>(2, "org.oscairn.dynamics.yamaha-uni-comp-down", "Yamaha Uni Comp Down", 4, true),
        built_in_model_param_set::<level_comp::OscairnUpward>(3, "org.oscairn.dynamics.oscairn-upward", "Oscairn", 5, true),
        model_param_set::<level_comp::YamahaUniCompUp>(3, "org.oscairn.dynamics.yamaha-uni-comp-up", "Yamaha Uni Comp Up", 5, true),
        built_in_model_param_set::<parallel::OscairnParallel>(4, "org.oscairn.dynamics.oscairn-parallel", "Oscairn", 6, true),
        model_param_set::<parallel::YamahaParallel>(4, "org.oscairn.dynamics.yamaha-parallel-comp", "Yamaha Parallel Comp", 6, true),
        built_in_model_param_set::<mid_side::OscairnMidSide>(5, "org.oscairn.dynamics.oscairn-mid-side", "Oscairn", 7, true),
        model_param_set::<mid_side::YamahaMsEqCompressor>(5, "org.oscairn.dynamics.yamaha-ms-eq-compressor", "Yamaha MS EQ Compressor", 7, true),
        built_in_model_param_set::<channel_strip::OscairnStrip>(6, "org.oscairn.dynamics.oscairn-channel-strip", "Oscairn", 8, true),
        model_param_set::<channel_strip::YamahaNoiseGateCompEq>(6, "org.oscairn.dynamics.yamaha-noise-gate-comp-eq", "Yamaha Noise Gate Comp EQ", 8, true),
    ];
}

pub struct TremoloRotary;
impl Category for TremoloRotary {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.tremolo-rotary",
        name: c"Oscairn FX Tremolo & Rotary",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.6.5",
        description: c"Tremolos and rotary speakers, one mode per design",
        features: &[c"audio-effect", c"tremolo", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::TREMOLO_ROTARY;
    const TEXT: &'static [Fmt] = tables::TREMOLO_ROTARY_TEXT;
    // Types: 0 Rotary, 1 Auto Pan, 2 Tremolo, 3 Ring Modulator, 4 Dynamic Ring Modulator, 5 Envelope Ring Modulator,
    // 6 Auto Synth, 7 Spiral Phaser, 8 Spiral Flanger, 9 Slice.
    const MODELS: &'static [ModelEntry] = &[
        model::<tremolo_rotary::RotarySpeaker>(0, "org.oscairn.rotary.yamaha-rotary-speaker-1", "Yamaha Rotary Speaker 1", 1, false),
        model::<tremolo_rotary::AutoPan>(1, "org.oscairn.tremolo.yamaha-auto-pan", "Yamaha Auto Pan", 2, false),
        model::<tremolo_rotary::Tremolo>(2, "org.oscairn.tremolo.yamaha-tremolo", "Yamaha Tremolo", 3, false),
        built_in_model_param_set::<oscairn_tremolo::OscairnAutoPan>(1, "org.oscairn.tremolo-rotary.oscairn-auto-pan", "Oscairn", 2, true),
        built_in_model_param_set::<oscairn_tremolo::OscairnTremolo>(2, "org.oscairn.tremolo-rotary.oscairn-tremolo", "Oscairn", 3, true),
        built_in_model_param_set::<ring_modulator::OscairnRingModulator>(3, "org.oscairn.tremolo-rotary.oscairn-ring-modulator", "Oscairn", 4, false),
        model_param_set::<ring_modulator::YamahaRingModulator>(3, "org.oscairn.tremolo.yamaha-ring-modulator", "Yamaha Ring Modulator", 4, false),
        built_in_model_param_set::<ring_modulator::OscairnDynamicRingModulator>(
            4,
            "org.oscairn.tremolo-rotary.oscairn-dynamic-ring-modulator",
            "Oscairn",
            5,
            false,
        ),
        model_param_set::<ring_modulator::YamahaDynamicRingModulator>(
            4,
            "org.oscairn.tremolo.yamaha-dynamic-ring-modulator",
            "Yamaha Dynamic Ring Modulator",
            5,
            false,
        ),
        built_in_model_param_set::<envelope_ring::OscairnEnvelopeRing>(5, "org.oscairn.tremolo-rotary.oscairn-envelope-ring-modulator", "Oscairn", 6, false),
        model_param_set::<envelope_ring::YamahaEnvelopeRing>(5, "org.oscairn.tremolo.yamaha-cs-ring-modulator", "Yamaha CS Ring Modulator", 6, false),
        built_in_model_param_set::<auto_synth::OscairnAutoSynth>(6, "org.oscairn.tremolo-rotary.oscairn-auto-synth", "Oscairn", 7, false),
        model_param_set::<auto_synth::YamahaAutoSynth>(6, "org.oscairn.tremolo.yamaha-auto-synth", "Yamaha Auto Synth", 7, false),
        built_in_model_param_set::<spiral::OscairnSpiralPhaser>(7, "org.oscairn.tremolo-rotary.oscairn-spiral-phaser", "Oscairn", 8, false),
        model_param_set::<spiral::YamahaSpiralPhaser>(7, "org.oscairn.tremolo.yamaha-spiralizer-p", "Yamaha Spiralizer P", 8, false),
        model_param_set::<spiral::YamahaTempoSpiralPhaser>(7, "org.oscairn.tremolo.yamaha-tempo-spiralizer-p", "Yamaha Tempo Spiralizer P", 9, false),
        built_in_model_param_set::<spiral::OscairnSpiralFlanger>(8, "org.oscairn.tremolo-rotary.oscairn-spiral-flanger", "Oscairn", 8, false),
        model_param_set::<spiral::YamahaSpiralFlanger>(8, "org.oscairn.tremolo.yamaha-spiralizer-f", "Yamaha Spiralizer F", 8, false),
        model_param_set::<spiral::YamahaTempoSpiralFlanger>(8, "org.oscairn.tremolo.yamaha-tempo-spiralizer-f", "Yamaha Tempo Spiralizer F", 9, false),
        built_in_model_param_set::<slice::OscairnSlice>(9, "org.oscairn.tremolo-rotary.oscairn-slice", "Oscairn", 10, false),
        model_param_set::<slice::YamahaSlice>(9, "org.oscairn.tremolo.yamaha-slice", "Yamaha Slice", 10, false),
    ];
}

pub struct Chorus;
impl Category for Chorus {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.chorus",
        name: c"Oscairn FX Chorus",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.6.5",
        description: c"Choruses and modulators, one mode per design",
        features: &[c"audio-effect", c"chorus", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::CHORUS;
    const TEXT: &'static [Fmt] = tables::CHORUS_TEXT;
    // Types: 0 Chorus, 1 Dual Modulator, 2 Detune, 3 Flanger, 4 Phaser, 5 Pitch Shifter, 6 Tech Modulation,
    // 7 Synth Chorus, 8 Pedal Chorus, 9 Dimension, 10 Ensemble Tremolo.
    const MODELS: &'static [ModelEntry] = &[
        model::<chorus::ChorusA>(0, "org.oscairn.chorus.yamaha-g-chorus", "Yamaha G Chorus", 1, false),
        model::<chorus::ChorusB>(0, "org.oscairn.chorus.yamaha-spx-chorus", "Yamaha SPX Chorus", 2, false),
        model::<chorus::DualModulator>(1, "org.oscairn.chorus.yamaha-2-modulator", "Yamaha 2 Modulator", 3, false),
        model::<chorus::ChorusC>(0, "org.oscairn.chorus.yamaha-symphonic", "Yamaha Symphonic", 4, false),
        model::<chorus::DualDetune>(2, "org.oscairn.chorus.yamaha-ensemble-detune", "Yamaha Ensemble Detune", 5, false),
        built_in_model_param_set::<oscairn_chorus::OscairnChorus>(0, "org.oscairn.chorus.oscairn-chorus", "Oscairn", 1, false),
        built_in_model_param_set::<oscairn_chorus::OscairnDualModulator>(1, "org.oscairn.chorus.oscairn-dual-modulator", "Oscairn", 3, false),
        built_in_model_param_set::<oscairn_chorus::OscairnDetune>(2, "org.oscairn.chorus.oscairn-detune", "Oscairn", 5, false),
        built_in_model_param_set::<flanger::OscairnFlanger>(3, "org.oscairn.chorus.oscairn-flanger", "Oscairn", 7, false),
        model_param_set::<flanger::VcmFlanger>(3, "org.oscairn.chorus.yamaha-vcm-flanger", "Yamaha VCM Flanger", 6, false),
        model_param_set::<flanger::ClassicFlanger>(3, "org.oscairn.chorus.yamaha-classic-flanger", "Yamaha Classic Flanger", 7, false),
        model_param_set::<flanger::TempoFlanger>(3, "org.oscairn.chorus.yamaha-tempo-flanger", "Yamaha Tempo Flanger", 8, false),
        built_in_model_param_set::<phaser::OscairnPhaser>(4, "org.oscairn.chorus.oscairn-phaser", "Oscairn", 9, false),
        model_param_set::<phaser::VcmPhaserStereo>(4, "org.oscairn.chorus.yamaha-vcm-phaser-stereo", "Yamaha VCM Phaser Stereo", 9, false),
        model_param_set::<phaser::VcmPhaserMono>(4, "org.oscairn.chorus.yamaha-vcm-phaser-mono", "Yamaha VCM Phaser Mono", 10, false),
        built_in_model_param_set::<pitch_shift::OscairnPitchShifter>(5, "org.oscairn.chorus.oscairn-pitch-shifter", "Oscairn", 11, false),
        model_param_set::<pitch_shift::YamahaPitchChange>(5, "org.oscairn.chorus.yamaha-pitch-change", "Yamaha Pitch Change", 11, false),
        built_in_model_param_set::<tech_modulation::OscairnTechModulation>(6, "org.oscairn.chorus.oscairn-tech-modulation", "Oscairn", 12, false),
        model_param_set::<tech_modulation::YamahaTechModulation>(6, "org.oscairn.chorus.yamaha-tech-modulation", "Yamaha Tech Modulation", 12, false),
        built_in_model_param_set::<bbd_chorus::OscairnSynthChorus>(7, "org.oscairn.chorus.oscairn-synth-chorus", "Oscairn", 13, false),
        model_param_set::<bbd_chorus::RolandJuno106Chorus>(7, "org.oscairn.chorus.roland-juno-106-chorus", "Roland Juno-106 Chorus", 13, false),
        built_in_model_param_set::<bbd_chorus::OscairnPedalChorus>(8, "org.oscairn.chorus.oscairn-pedal-chorus", "Oscairn", 14, false),
        model_param_set::<bbd_chorus::RolandCe1>(8, "org.oscairn.chorus.roland-ce-1", "Roland CE-1", 14, false),
        built_in_model_param_set::<bbd_chorus::OscairnDimensionChorus>(9, "org.oscairn.chorus.oscairn-dimension", "Oscairn", 15, false),
        model_param_set::<bbd_chorus::RolandSdd320>(9, "org.oscairn.chorus.roland-sdd-320", "Roland SDD-320", 15, false),
        model_param_set::<dynamic_sweep::DynamicFlanger>(3, "org.oscairn.chorus.yamaha-dynamic-flanger", "Yamaha Dynamic Flanger", 17, false),
        model_param_set::<dynamic_sweep::TempoPhaser>(4, "org.oscairn.chorus.yamaha-tempo-phaser", "Yamaha Tempo Phaser", 16, false),
        model_param_set::<dynamic_sweep::DynamicPhaser>(4, "org.oscairn.chorus.yamaha-dynamic-phaser", "Yamaha Dynamic Phaser", 17, false),
        built_in_model_param_set::<ensemble::OscairnEnsemble>(10, "org.oscairn.chorus.oscairn-ensemble-tremolo", "Oscairn", 18, false),
        model_param_set::<ensemble::YamahaGs1Ensemble>(10, "org.oscairn.chorus.yamaha-gs1-ensemble-tremolo", "Yamaha GS1 Ensemble Tremolo", 18, false),
        model_param_set::<control_sweep::YamahaControlFlanger>(3, "org.oscairn.chorus.yamaha-control-flanger", "Yamaha Control Flanger", 19, false),
        model_param_set::<control_sweep::YamahaControlPhaser>(4, "org.oscairn.chorus.yamaha-control-phaser", "Yamaha Control Phaser", 20, false),
        model_param_set::<bbd_flanger::BbdFlanger>(3, "org.oscairn.chorus.roland-sbf-325", "Roland SBF-325 Stereo Flanger", 7, false),
        model_param_set::<analog_phaser::AnalogPhaser>(4, "org.oscairn.chorus.roland-ph-1", "Roland PH-1 Phaser", 9, false),
        model_param_set::<bbd_ensemble::BbdEnsemble>(10, "org.oscairn.chorus.bbd-ensemble", "BBD Ensemble", 18, false),
    ];
}

pub struct AmpChain;
impl Category for AmpChain {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.amp-chain",
        name: c"Oscairn FX Amp Chain",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.6.5",
        description: c"Amp and effects chains, one mode per design",
        features: &[c"audio-effect", c"distortion", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::AMP_CHAIN;
    const TEXT: &'static [Fmt] = tables::AMP_CHAIN_TEXT;
    // Types: 0 Amp, 1 Clean Combo, 2 Lo-Fi, 3 Harmonic Enhancer, 4 Scooped Combo, 5 Two-Channel Combo, 6 Lead Stack,
    // 7 Stereo Preamp, 8 Amp Simulator, 9 Comp Distortion Delay, 10 Comp Distortion, 11 Bit Crusher, 12 Wave Folder,
    // 13 Modulated Drive, 14 Turntable, 15 Booster.
    const MODELS: &'static [ModelEntry] = &[
        model::<amp_chain::AmpChain>(0, "org.oscairn.amp.yamaha-multi-fx", "Yamaha Multi FX", 1, false),
        built_in_model_param_set::<oscairn_amp::OscairnAmp>(0, "org.oscairn.amp-chain.oscairn-amp", "Oscairn", 1, true),
        model_param_set::<multi_fx::YamahaMultiFx>(0, "org.oscairn.amp.yamaha-multi-fx-full", "Yamaha Multi FX Full", 19, false),
        model_param_set::<multi_fx::YamahaMultiFxVariation>(0, "org.oscairn.amp.yamaha-multi-fx-full-variation", "Yamaha Multi FX Full Variation", 19, false),
        built_in_model_param_set::<clean_combo::OscairnCleanCombo>(1, "org.oscairn.amp-chain.oscairn-clean-combo", "Oscairn", 2, false),
        model_param_set::<clean_combo::YamahaJazzCombo>(1, "org.oscairn.amp.yamaha-jazz-combo", "Yamaha Jazz Combo", 2, false),
        model_param_set::<voiced_clean_combo::VoicedCleanCombo>(1, "org.oscairn.amp.roland-jc-120-clean", "Roland JC-120 Clean", 2, false),
        built_in_model_param_set::<lofi::OscairnLoFi>(2, "org.oscairn.amp-chain.oscairn-lo-fi", "Oscairn", 3, false),
        model_param_set::<lofi::YamahaLoFi>(2, "org.oscairn.amp.yamaha-lo-fi", "Yamaha Lo-Fi", 3, false),
        built_in_model_param_set::<enhancer::OscairnEnhancer>(3, "org.oscairn.amp-chain.oscairn-harmonic-enhancer", "Oscairn", 4, false),
        model_param_set::<enhancer::YamahaHarmonicEnhancer>(3, "org.oscairn.amp.yamaha-harmonic-enhancer", "Yamaha Harmonic Enhancer", 4, false),
        built_in_model_param_set::<scooped_combo::OscairnScoopedCombo>(4, "org.oscairn.amp-chain.oscairn-scooped-combo", "Oscairn", 5, false),
        model_param_set::<scooped_combo::YamahaUsCombo>(4, "org.oscairn.amp.yamaha-us-combo", "Yamaha US Combo", 5, false),
        built_in_model_param_set::<two_channel_combo::OscairnTwoChannelCombo>(5, "org.oscairn.amp-chain.oscairn-two-channel-combo", "Oscairn", 6, false),
        model_param_set::<two_channel_combo::YamahaBritishCombo>(5, "org.oscairn.amp.yamaha-british-combo", "Yamaha British Combo", 6, false),
        built_in_model_param_set::<lead_stack::OscairnLeadStack>(6, "org.oscairn.amp-chain.oscairn-lead-stack", "Oscairn", 7, false),
        model_param_set::<lead_stack::YamahaBritishLead>(6, "org.oscairn.amp.yamaha-british-lead", "Yamaha British Lead", 7, false),
        model_param_set::<high_gain_head::YamahaUsHighGain>(6, "org.oscairn.amp.yamaha-us-high-gain", "Yamaha US High Gain", 18, false),
        model_param_set::<high_gain_head::YamahaBritishLegend>(6, "org.oscairn.amp.yamaha-british-legend", "Yamaha British Legend", 7, false),
        built_in_model_param_set::<stereo_preamp::OscairnStereoPreamp>(7, "org.oscairn.amp-chain.oscairn-stereo-preamp", "Oscairn", 8, false),
        model_param_set::<stereo_preamp::YamahaSmallStereo>(7, "org.oscairn.amp.yamaha-small-stereo", "Yamaha Small Stereo", 8, false),
        built_in_model_param_set::<amp_simulator::OscairnAmpSimulator>(8, "org.oscairn.amp-chain.oscairn-amp-simulator", "Oscairn", 9, false),
        model_param_set::<amp_simulator::YamahaAmpSimulator1>(8, "org.oscairn.amp.yamaha-amp-simulator-1", "Yamaha Amp Simulator 1", 9, false),
        model_param_set::<amp_simulator_2::YamahaAmpSimulator2>(8, "org.oscairn.amp.yamaha-amp-simulator-2", "Yamaha Amp Simulator 2", 17, false),
        built_in_model_param_set::<distortion_delay::OscairnCompDistortionDelay>(
            9,
            "org.oscairn.amp-chain.oscairn-comp-distortion-delay",
            "Oscairn",
            10,
            false,
        ),
        model_param_set::<distortion_delay::YamahaCompDistortionDelay>(
            9,
            "org.oscairn.amp.yamaha-comp-distortion-delay",
            "Yamaha Comp Distortion Delay",
            10,
            false,
        ),
        built_in_model_param_set::<comp_distortion::OscairnCompDistortion>(10, "org.oscairn.amp-chain.oscairn-comp-distortion", "Oscairn", 11, false),
        model_param_set::<comp_distortion::YamahaCompDistortion>(10, "org.oscairn.amp.yamaha-comp-distortion", "Yamaha Comp Distortion", 11, false),
        model_param_set::<voiced_overdrive::VoicedOverdrive>(10, "org.oscairn.amp.boss-od-1", "Boss OD-1 Overdrive", 11, false),
        model_param_set::<voiced_overdrive::VoicedOverdrive>(10, "org.oscairn.amp.boss-ds-1", "Boss DS-1 Distortion", 11, false),
        built_in_model_param_set::<bit_crusher::OscairnBitCrusher>(11, "org.oscairn.amp-chain.oscairn-bit-crusher", "Oscairn", 12, false),
        model_param_set::<bit_crusher::YamahaBitCrusher>(11, "org.oscairn.amp.yamaha-bit-crusher", "Yamaha Bit Crusher", 12, false),
        built_in_model_param_set::<wave_folder::OscairnWaveFolder>(12, "org.oscairn.amp-chain.oscairn-wave-folder", "Oscairn", 13, false),
        model_param_set::<wave_folder::YamahaWaveFolder>(12, "org.oscairn.amp.yamaha-wave-folder", "Yamaha Wave Folder", 13, false),
        built_in_model_param_set::<modulated_drive::OscairnModulatedDrive>(13, "org.oscairn.amp-chain.oscairn-modulated-drive", "Oscairn", 14, false),
        model_param_set::<modulated_drive::YamahaNoisy>(13, "org.oscairn.amp.yamaha-noisy", "Yamaha Noisy", 14, false),
        built_in_model_param_set::<turntable::OscairnTurntable>(14, "org.oscairn.amp-chain.oscairn-turntable", "Oscairn", 15, false),
        model_param_set::<turntable::YamahaDigitalTurntable>(14, "org.oscairn.amp.yamaha-digital-turntable", "Yamaha Digital Turntable", 15, false),
        built_in_model_param_set::<booster::OscairnBooster>(15, "org.oscairn.amp-chain.oscairn-booster", "Oscairn", 16, false),
        model_param_set::<booster::YamahaMiniBooster>(15, "org.oscairn.amp.yamaha-vcm-mini-booster", "Yamaha VCM Mini Booster", 16, false),
    ];
}

/// One Type, so it has neither a Type parameter nor a Mode: the models are the neutral one and the items'.
pub struct Vocoder;
impl Category for Vocoder {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.effects.vocoder",
        name: c"Oscairn FX Vocoder",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.1.6",
        description: c"A vocoder: the carrier speaks what the modulator, on the second input, says",
        features: &[c"audio-effect", c"filter", c"stereo"],
    };
    const PARAMS: &'static [Param] = tables::VOCODER;
    const TEXT: &'static [Fmt] = tables::VOCODER_TEXT;
    const MODELS: &'static [ModelEntry] = &[
        built_in_model_param_set::<vocoder::OscairnVocoder>(0, "org.oscairn.vocoder.oscairn-vocoder", "Oscairn", 1, false),
        model_param_set::<vocoder::YamahaVocoder>(0, "org.oscairn.vocoder.yamaha-vocoder", "Yamaha Vocoder", 1, false),
    ];
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Carrier", channels: 2 }, AudioPort { name: "Modulator", channels: 2 }];
}

pub type ReverbFx = ModeFx<Reverb>;
pub type DelayFx = ModeFx<Delay>;
pub type EqFx = ModeFx<Eq>;
pub type DynamicsFx = ModeFx<Dynamics>;
pub type TremoloRotaryFx = ModeFx<TremoloRotary>;
pub type ChorusFx = ModeFx<Chorus>;
pub type AmpChainFx = ModeFx<AmpChain>;
pub type VocoderFx = ModeFx<Vocoder>;

/// Raw `clap_host` pointer captured during `init` for main-thread-only `oscairn.assets/draft-5` and `clap.log` calls.
#[derive(Clone, Copy)]
struct MainHost(*const clap_host);

// SAFETY: `MainHost` is only ever dereferenced on the CLAP main thread (`new`, `load`, `load_foreign`).
unsafe impl Send for MainHost {}

fn log_warning(host: *const clap_host, msg: &str) {
    // SAFETY: called on the CLAP main thread with the host pointer passed to `create_plugin` (or null in unit tests).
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

/// Active model selection shared between `ModeItemChoicePlugin` (`oscairn.item-choice/draft-1`) and `ModeFx<C>`.
#[derive(Clone, Copy)]
pub(crate) struct ModelSelection {
    /// Active compiled model entry, or `None` when built-in Oscairn pass-through is selected
    /// on a plugin that does not yet have a dedicated built-in Oscairn kernel (before Slice 10).
    pub(crate) entry: Option<&'static ModelEntry>,
    /// Active `Type` parameter value (id 2, 0-based). Matches `entry.effect_type` when `entry` is `Some`.
    pub(crate) effect_type: u32,
    /// Optional hex SHA-256 digest of the active model item (empty when built-in or unset).
    pub(crate) sha256: Sha256,
    /// Optional data-driven voicing table loaded from the active model's `model.json`.
    pub(crate) voicing: Option<EffectVoicing>,
}

impl ModelSelection {
    pub(crate) const fn from_entry(entry: &'static ModelEntry, sha256: Sha256) -> Self {
        Self { entry: Some(entry), effect_type: entry.effect_type, sha256, voicing: None }
    }

    pub(crate) const fn from_entry_with_voicing(entry: &'static ModelEntry, sha256: Sha256, voicing: Option<EffectVoicing>) -> Self {
        Self { entry: Some(entry), effect_type: entry.effect_type, sha256, voicing }
    }

    pub(crate) const fn built_in_pass_through(effect_type: u32) -> Self {
        Self { entry: None, effect_type, sha256: Sha256::EMPTY, voicing: None }
    }

    pub(crate) const fn is_built_in(&self) -> bool {
        match self.entry {
            Some(e) => e.built_in,
            None => true,
        }
    }

    pub(crate) const fn model_id(&self) -> &'static str {
        match self.entry {
            Some(e) => e.model_id,
            None => "",
        }
    }

    pub(crate) const fn legacy_mode(&self) -> Option<u32> {
        match self.entry {
            Some(e) => e.legacy_mode,
            None => None,
        }
    }
}

/// Lock-free payload handed from main thread (`set_item`) to audio thread (`render`) and retired back.
struct ModeAudioUpdate {
    sel: ModelSelection,
    fx: Option<Box<dyn Effect>>,
    next: *mut ModeAudioUpdate,
}

/// Shared lock-free bridge between `ModeItemChoicePlugin` (`oscairn.item-choice/draft-1`) and `ModeFx<C>`.
/// The audio thread touches only `pending` and `retired` (lock-free atomic swaps, zero allocations, zero drops).
pub(crate) struct ModeItemChoiceBridge {
    main: Mutex<ModelSelection>,
    pending: AtomicPtr<ModeAudioUpdate>,
    retired: AtomicPtr<ModeAudioUpdate>,
    rate_bits: AtomicU64,
    active: AtomicBool,
}

// SAFETY: `ModeAudioUpdate` holds only `Send` fields (`ModelSelection`, `Option<Box<dyn Effect>>`)
// and a raw link owned by `ModeItemChoiceBridge`; ownership transfers via atomic swaps and all allocations/drops happen on the main thread.
unsafe impl Send for ModeItemChoiceBridge {}
unsafe impl Sync for ModeItemChoiceBridge {}

impl ModeItemChoiceBridge {
    pub(crate) fn new(initial: &'static ModelEntry) -> Self {
        Self {
            main: Mutex::new(ModelSelection::from_entry(initial, Sha256::EMPTY)),
            pending: AtomicPtr::new(null_mut()),
            retired: AtomicPtr::new(null_mut()),
            rate_bits: AtomicU64::new(48000.0f64.to_bits()),
            active: AtomicBool::new(false),
        }
    }

    /// Main thread: install a model selection chosen via `oscairn.item-choice/draft-1` (`set_item`).
    /// When active, builds the compiled kernel on the main thread so the audio thread performs zero allocations, and
    /// initializes it with the parameters as `value` reads them by id, so an EQ's first fit is done here too.
    pub(crate) fn set_from_choice(&self, sel: ModelSelection, value: impl Fn(u32) -> Option<f64>) {
        if let Ok(mut guard) = self.main.lock() {
            *guard = sel;
        }
        let fx = if self.active.load(Ordering::Acquire) {
            let rate = f64::from_bits(self.rate_bits.load(Ordering::Acquire));
            sel.entry.and_then(|e| {
                let mut fx = e.make_effect(rate)?;
                if let Some(voicing) = sel.voicing {
                    fx.set_voicing(voicing);
                }
                for (i, p) in fx.params().iter_mut().enumerate() {
                    if let Some(v) = value(e.parameter_set << 8 | i as u32) {
                        *p = v as f32;
                    }
                }
                fx.initialize();
                Some(fx)
            })
        } else {
            None
        };
        let node = Box::into_raw(Box::new(ModeAudioUpdate { sel, fx, next: null_mut() }));
        let prev = self.pending.swap(node, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` was never consumed by the audio thread and was allocated via `Box::into_raw`.
            unsafe { drop(Box::from_raw(prev)) };
        }
        self.reclaim();
    }

    /// Main thread: update main-thread state (e.g. on `load` or syncing a param change).
    fn set_main(&self, sel: ModelSelection) {
        if let Ok(mut guard) = self.main.lock() {
            *guard = sel;
        }
    }

    /// Main thread: snapshot of the current main-thread model choice.
    fn snapshot(&self) -> ModelSelection {
        *self.main.lock().expect("mode item choice bridge lock")
    }

    /// Main thread: current `effect_type` (`TYPE_PARAM_ID`, 0-based).
    pub(crate) fn current_effect_type(&self) -> u32 {
        self.snapshot().effect_type
    }

    /// Main thread: active `(id, sha256)` for `get_item` on `picker`; `None` when built-in Oscairn is active
    /// or when the active Type belongs to a different picker.
    pub(crate) fn active_item(&self, picker: &PickerSpec) -> Option<(&'static str, String)> {
        let sel = self.snapshot();
        if sel.is_built_in() || !picker.matches_effect_type(sel.effect_type) {
            None
        } else {
            Some((sel.model_id(), sel.sha256.as_str().to_owned()))
        }
    }

    /// Main thread: record activation state and sample rate.
    pub(crate) fn set_active(&self, active: bool, rate: f64) {
        self.rate_bits.store(rate.to_bits(), Ordering::Release);
        self.active.store(active, Ordering::Release);
    }

    /// Main thread: a choice waits for the audio thread, so the main-thread state is newer than the plugin's.
    fn has_pending(&self) -> bool {
        !self.pending.load(Ordering::Acquire).is_null()
    }

    /// Main thread: clear any unconsumed pending update and reclaim retired nodes.
    pub(crate) fn clear_pending(&self) {
        let prev = self.pending.swap(null_mut(), Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` was allocated via `Box::into_raw` and is now exclusively owned here.
            unsafe { drop(Box::from_raw(prev)) };
        }
        self.reclaim();
    }

    /// Audio thread: take a pending update if published by `set_item`, swap `fx` in place without
    /// allocating or dropping, and retire the node (holding the old `fx`) for main-thread reclamation.
    fn take_pending_audio(&self, current_fx: &mut Option<Box<dyn Effect>>) -> Option<ModelSelection> {
        let ptr = self.pending.swap(null_mut(), Ordering::AcqRel);
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `ptr` was exclusively acquired from `pending` and is valid until retired and reclaimed.
        let sel = unsafe {
            std::mem::swap(&mut (*ptr).fx, current_fx);
            (*ptr).sel
        };
        let mut head = self.retired.load(Ordering::Relaxed);
        loop {
            // SAFETY: `ptr` is uniquely owned by this thread until CAS succeeds.
            unsafe { (*ptr).next = head };
            match self.retired.compare_exchange_weak(head, ptr, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => head = actual,
            }
        }
        Some(sel)
    }

    /// Main thread: reclaim all retired `ModeAudioUpdate` nodes (and the old kernels they carry).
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

impl Drop for ModeItemChoiceBridge {
    fn drop(&mut self) {
        self.clear_pending();
    }
}

pub struct ModeFx<C: Category> {
    host: Host,
    raw_host: MainHost,
    bridge: Option<Arc<ModeItemChoiceBridge>>,
    values: Vec<f32>, // by table index, as the kernels read them
    wanted: ModelSelection,
    rate: f64,
    active: bool,
    fx: Option<Box<dyn Effect>>,
    fx_model: Option<&'static ModelEntry>, // the model `fx` was built for (`None` until built or built-in pass-through)
    unheard: bool,                         // no block since activation or reset: a state loaded now rebuilds, as on a fresh instance
    asked: bool,                           // a main-thread callback is pending
    rescan: u32,                           // parameter rescan flags owed to the host
    events: Cell<bool>,                    // an event came in this block
    dirty: bool,                           // values changed since the kernel's table was loaded
    _category: PhantomData<C>,
}

impl<C: Category> ModeFx<C> {
    fn plugin_id() -> &'static str {
        C::DESCRIPTOR.id.to_str().unwrap_or_default()
    }
    fn model_by_legacy_mode(mode: u32) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.legacy_mode == Some(mode))
    }
    fn model_by_id(model_id: &str) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.model_id == model_id)
    }
    fn default_model_for_type(effect_type: u32) -> Option<&'static ModelEntry> {
        C::MODELS.iter().find(|m| m.effect_type == effect_type)
    }
    fn built_in_selection(effect_type: u32) -> ModelSelection {
        if let Some(entry) =
            C::MODELS.iter().find(|m| m.built_in && m.effect_type == effect_type).or_else(|| C::MODELS.iter().find(|m| m.built_in && m.effect_type == 0))
        {
            ModelSelection::from_entry(entry, Sha256::EMPTY)
        } else {
            ModelSelection::built_in_pass_through(effect_type)
        }
    }
    fn default_model() -> &'static ModelEntry {
        C::PARAMS.iter().find(|p| p.id == MODE_PARAM_ID).and_then(|p| Self::model_by_legacy_mode(p.default.round() as u32)).unwrap_or(&C::MODELS[0])
    }
    /// Take a choice published by `set_item`: its kernel, its values, and Type and Mode as the host reads them. False
    /// when none waits.
    fn take_choice(&mut self, params: &Params) -> bool {
        let Some(sel) = self.bridge.as_ref().and_then(|bridge| bridge.take_pending_audio(&mut self.fx)) else { return false };
        self.fx_model = sel.entry;
        self.select_model(sel);
        self.load_values();
        if let Some(fx) = self.fx.as_mut() {
            fx.initialize();
        }
        self.sync_params_for_selection(params, sel);
        self.rescan |= CLAP_PARAM_RESCAN_VALUES;
        if !self.asked {
            self.asked = true;
            self.host.request_callback();
        }
        true
    }
    fn needs_rebuild(&self) -> bool {
        self.fx_model.map(|m| m.model_id) != self.wanted.entry.map(|m| m.model_id)
    }
    fn select_model(&mut self, sel: ModelSelection) {
        self.wanted = sel;
        if let Some(i) = C::PARAMS.iter().position(|p| p.id == TYPE_PARAM_ID) {
            self.values[i] = sel.effect_type as f32;
        }
        if let Some(mode) = sel.legacy_mode() {
            if let Some(i) = C::PARAMS.iter().position(|p| p.id == MODE_PARAM_ID) {
                self.values[i] = mode as f32;
            }
        }
    }
    /// On a host offering `oscairn.assets/draft-5`, verify that a non-built-in model item is installed;
    /// fall back to the Type's built-in `Oscairn` model and log a warning when absent.
    fn resolve_model(&self, wanted_id: &str, wanted_sha256: &str, fallback_type: u32) -> ModelSelection {
        if wanted_id.is_empty() {
            return Self::built_in_selection(fallback_type);
        }
        if let Some(entry) = Self::model_by_id(wanted_id) {
            if entry.built_in {
                return ModelSelection::from_entry(entry, Sha256::EMPTY);
            }
        }
        let Some(spec) = self.bridge.as_ref().and_then(|_| effect_model::plugin_spec(Self::plugin_id())) else {
            return match Self::model_by_id(wanted_id) {
                Some(entry) => ModelSelection::from_entry(entry, Sha256::from_str(wanted_sha256)),
                None => Self::built_in_selection(fallback_type),
            };
        };
        let label = spec.log_label;
        let mut refused = Vec::new();
        let resolved = effect_model::resolve_host_item(spec, self.raw_host.0, wanted_id, wanted_sha256, fallback_type, &mut refused);
        for reason in refused {
            log_warning(self.raw_host.0, &format!("{label} model refused: {reason}"));
        }
        match resolved {
            HostResolution::NoDraft5 => match Self::model_by_id(wanted_id) {
                Some(entry) => ModelSelection::from_entry(entry, Sha256::from_str(wanted_sha256)),
                None => {
                    log_warning(self.raw_host.0, &format!("{label} model '{wanted_id}' is not installed; Oscairn plays"));
                    Self::built_in_selection(fallback_type)
                }
            },
            HostResolution::Found { registry_model_id, sha256, voicing, changed } => {
                if changed {
                    log_warning(self.raw_host.0, &format!("{label} model '{wanted_id}' has changed since this state was saved; the installed one plays"));
                }
                match Self::model_by_id(registry_model_id) {
                    Some(entry) => ModelSelection::from_entry_with_voicing(entry, Sha256::from_str(&sha256), voicing.map(|v| *v)),
                    None => Self::built_in_selection(fallback_type),
                }
            }
            HostResolution::Missing => {
                log_warning(self.raw_host.0, &format!("{label} model '{wanted_id}' is not installed; Oscairn plays"));
                Self::built_in_selection(fallback_type)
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
                // The Mode of the model already chosen keeps the chosen item's sha256.
                let same = self.wanted.entry.is_some_and(|e| e.model_id == entry.model_id);
                self.select_model(if same { self.wanted } else { ModelSelection::from_entry(entry, Sha256::EMPTY) });
            }
            return;
        }
        if id == TYPE_PARAM_ID {
            let t = C::PARAMS[i].clamp(value).round() as u32;
            self.values[i] = t as f32;
            if self.wanted.effect_type != t {
                if let Some(entry) = Self::default_model_for_type(t) {
                    self.select_model(ModelSelection::from_entry(entry, Sha256::EMPTY));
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
        self.fx_model = self.wanted.entry;
        self.fx = self.wanted.entry.and_then(|e| e.make_effect(self.rate));
        if let (Some(fx), Some(voicing)) = (self.fx.as_mut(), self.wanted.voicing) {
            fx.set_voicing(voicing);
        }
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
    fn sync_params_for_selection(&self, params: &Params, sel: ModelSelection) {
        params.set(TYPE_PARAM_ID, sel.effect_type as f64);
        if let Some(mode) = sel.legacy_mode() {
            params.set(MODE_PARAM_ID, mode as f64);
        }
    }
    fn after_load(&mut self) {
        if let Some(ref bridge) = self.bridge {
            bridge.clear_pending();
            bridge.set_main(self.wanted);
        }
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
    const AUDIO_INPUTS: &'static [AudioPort] = C::AUDIO_INPUTS;
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;
    /// Version 2 writes the active `(effect_type, model_id, sha256)` choice in the state body (`MDL2`).
    /// Version 1 states have an empty body and migrate via legacy `Mode` (id 1).
    const STATE_VERSION: u32 = 2;

    fn new(host: Host) -> Self {
        let raw_host = MainHost(crate::current_host());
        let default = Self::default_model();
        let bridge = if effect_model::plugin_spec(Self::plugin_id()).is_some() {
            let b = Arc::new(ModeItemChoiceBridge::new(default));
            crate::report_mode_init(Arc::clone(&b));
            Some(b)
        } else {
            None
        };
        let mut s = ModeFx {
            host,
            raw_host,
            bridge,
            values: vec![0.0; C::PARAMS.len()],
            wanted: ModelSelection::from_entry(default, Sha256::EMPTY),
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
        if let Some(bridge) = self.bridge.as_ref() {
            bridge.clear_pending();
            let snap = bridge.snapshot();
            bridge.set_active(true, rate);
            self.select_model(snap);
        }
        self.build();
        self.unheard = true;
    }
    fn deactivate(&mut self) {
        self.active = false;
        if let Some(ref bridge) = self.bridge {
            bridge.set_active(false, self.rate);
            bridge.clear_pending();
        }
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
            // A choice still waiting is older than this event: take it first, or its Type reads as a change of Type.
            if (id == TYPE_PARAM_ID || id == MODE_PARAM_ID) && value.is_finite() && self.take_choice(block.params()) {
                block.params().set(id, value);
            }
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
                if let Some(mode) = self.wanted.legacy_mode() {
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
        self.take_choice(block.params());
        if self.needs_rebuild() && !self.asked {
            self.asked = true;
            self.host.request_callback();
        }
        if self.fx.is_none() {
            return; // a model without a compiled kernel: the input, already in the outputs, passes
        }
        self.unheard = false;
        let tempo = block.transport().filter(|t| t.flags & CLAP_TRANSPORT_HAS_TEMPO != 0 && t.tempo.is_finite() && t.tempo > 0.0).map_or(120.0, |t| t.tempo);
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
        let Some(fx) = self.fx.as_mut() else { return };
        if C::AUDIO_INPUTS.len() < 2 {
            fx.run(tempo, None, left, right);
            return;
        }
        // The outputs borrow the block, so the side input is copied, a piece at a time.
        let mut at = 0;
        while at < block.frames() {
            let mut side = [[0.0; SIDE_FRAMES]; 2];
            let n = SIDE_FRAMES.min(block.frames() - at);
            // One channel is both sides; a host that gives no second port gives silence.
            let given = block.input(1, 0).map(|l| (l, block.input(1, 1).unwrap_or(l)));
            if let Some((l, r)) = given {
                side[0][..n].copy_from_slice(&l[at..at + n]);
                side[1][..n].copy_from_slice(&r[at..at + n]);
            }
            let Some([left, right]) = block.outputs::<2>(0) else { return };
            fx.run(tempo, Some([&side[0][..n], &side[1][..n]]), &mut left[at..at + n], &mut right[at..at + n]);
            at += n;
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
        if let Some(ref bridge) = self.bridge {
            bridge.reclaim();
        }
        if self.active && self.needs_rebuild() {
            self.build();
        }
        if let Some(bridge) = self.bridge.as_ref().filter(|bridge| !bridge.has_pending()) {
            bridge.set_main(self.wanted);
        }
        if self.rescan != 0 {
            self.host.rescan_params(std::mem::take(&mut self.rescan));
        }
    }
    /// [`Framed`]'s block delay, the same for every model.
    fn latency(&self) -> u32 {
        BLOCK as u32
    }
    fn save(&self, body: &mut Vec<u8>) {
        let sel = if let Some(ref bridge) = self.bridge { bridge.snapshot() } else { self.wanted };
        encode_model_body(body, sel.effect_type, sel.model_id(), sel.sha256.as_str());
    }
    fn load(&mut self, _version: u32, body: &[u8], params: &Params) -> Result<(), String> {
        let sel = match decode_state_model_body(body).map_err(str::to_owned)? {
            Some(choice) => {
                if self.bridge.is_some() {
                    self.resolve_model(choice.model_id, choice.sha256, choice.effect_type)
                } else {
                    match Self::model_by_id(choice.model_id) {
                        Some(entry) => ModelSelection::from_entry(entry, Sha256::from_str(choice.sha256)),
                        None => {
                            let fallback = Self::default_model_for_type(choice.effect_type)
                                .or_else(|| Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32))
                                .unwrap_or_else(Self::default_model);
                            ModelSelection::from_entry(fallback, Sha256::EMPTY)
                        }
                    }
                }
            }
            None => {
                let entry = Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32).unwrap_or_else(Self::default_model);
                if self.bridge.is_some() && !entry.built_in {
                    self.resolve_model(entry.model_id, "", entry.effect_type)
                } else {
                    ModelSelection::from_entry(entry, Sha256::EMPTY)
                }
            }
        };
        self.sync_params_for_selection(params, sel);
        self.take_values(params);
        self.select_model(sel);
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
        let legacy = Self::model_by_legacy_mode(params.get(MODE_PARAM_ID).round() as u32).unwrap_or_else(Self::default_model);
        let sel = if self.bridge.is_some() && !legacy.built_in {
            self.resolve_model(legacy.model_id, "", legacy.effect_type)
        } else {
            ModelSelection::from_entry(legacy, Sha256::EMPTY)
        };
        self.sync_params_for_selection(params, sel);
        self.take_values(params);
        self.select_model(sel);
        self.after_load();
        Ok(())
    }
    fn value_to_text(id: u32, value: f64) -> Result<String, ()> {
        let i = C::PARAMS.iter().position(|p| p.id == id).ok_or(())?;
        Ok(C::TEXT[i].text(C::PARAMS[i].min, C::PARAMS[i].max, value).unwrap_or_else(|| C::PARAMS[i].text(value)))
    }
    fn memory(&self, rate: f64, _max_frames: u32) -> Option<Memory> {
        let kernel = self.wanted.entry.and_then(|e| e.kernel).map_or(0, |(_, bytes)| bytes(rate));
        Some(Memory { shared_bytes: 0, context_bytes: (std::mem::size_of::<Self>() + 4 * C::PARAMS.len()) as u64 + kernel, asset_bytes: 0 })
    }
}
