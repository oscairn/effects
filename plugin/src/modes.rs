// SPDX-License-Identifier: AGPL-3.0-or-later
//! The C++ plugins' shape (OscairnEffects.cpp): one plugin per effect category, a Mode parameter (id 1) choosing the
//! algorithm, and every mode's parameters listed, id = mode << 8 | index, under a module named after the mode. The
//! selected mode's kernel runs in blocks of 16 frames ([`Framed`]); a mode change builds the new kernel on the main
//! thread. A mode not ported yet passes its input through.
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

impl LegacyModeMapping {
    const fn new(mode: u32, effect_type: u32, model_id: &'static str) -> Self {
        Self { mode, effect_type, model_id }
    }
}

/// Look up the `(Type, model_id)` mapping for any mode-based plugin id and legacy Mode number.
pub fn legacy_mode_mapping(plugin_id: &str, mode: u32) -> Option<LegacyModeMapping> {
    let table = match plugin_id {
        "org.oscairn.effects.reverb" => Reverb::LEGACY_MODES,
        "org.oscairn.effects.delay" => Delay::LEGACY_MODES,
        "org.oscairn.effects.eq" => Eq::LEGACY_MODES,
        "org.oscairn.effects.dynamics" => Dynamics::LEGACY_MODES,
        "org.oscairn.effects.tremolo-rotary" => TremoloRotary::LEGACY_MODES,
        "org.oscairn.effects.chorus" => Chorus::LEGACY_MODES,
        "org.oscairn.effects.amp-chain" => AmpChain::LEGACY_MODES,
        _ => return None,
    };
    table.iter().copied().find(|m| m.mode == mode)
}

/// A kernel with its memory, behind one interface for every mode.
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

/// How a ported mode's kernel is built, and what it allocates at a rate.
type Make = (fn(f64) -> Box<dyn Effect>, fn(f64) -> u64);

/// A mode: its id (the Mode parameter's value and the high bits of its parameters' ids), its kernel when ported,
/// and whether it may skip silent blocks once its tail is over (it runs no free modulation).
pub struct Mode {
    id: u32,
    kernel: Option<Make>,
    skips_asleep: bool,
}
const fn ported<K: Kernel + Send + 'static>(id: u32, skips_asleep: bool) -> Mode {
    Mode { id, kernel: Some((make::<K>, bytes::<K>)), skips_asleep }
}

pub trait Category: Send + 'static {
    const DESCRIPTOR: Descriptor;
    const PARAMS: &'static [Param];
    const TEXT: &'static [Fmt];
    const MODES: &'static [Mode];
    const LEGACY_MODES: &'static [LegacyModeMapping];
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
    const MODES: &'static [Mode] = &[
        ported::<reverb1::Reverb1>(1, true),
        ported::<reverb2::Reverb2>(2, false),
        ported::<hall::HallReverb>(3, true),
        ported::<tank::HallB>(4, true),
        ported::<tank::StageA>(5, true),
        ported::<tank::HallC>(6, true),
        ported::<monotank::HallD>(7, true),
        ported::<monotank::RoomA>(8, true),
        ported::<monotank::PlateA>(9, true),
    ];
    // Types: 0 Hall, 1 Room, 2 Plate (Yamaha SPX Stage maps to Hall; no separate Stage Type).
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 1, "org.oscairn.reverb.oscairn-room"),
        LegacyModeMapping::new(2, 0, "org.oscairn.reverb.oscairn-hall"),
        LegacyModeMapping::new(3, 0, "org.oscairn.reverb.yamaha-rev-x-hall"),
        LegacyModeMapping::new(4, 0, "org.oscairn.reverb.yamaha-spx-hall"),
        LegacyModeMapping::new(5, 0, "org.oscairn.reverb.yamaha-spx-stage"),
        LegacyModeMapping::new(6, 0, "org.oscairn.reverb.yamaha-r3-hall"),
        LegacyModeMapping::new(7, 0, "org.oscairn.reverb.yamaha-hd-hall"),
        LegacyModeMapping::new(8, 1, "org.oscairn.reverb.yamaha-hd-room"),
        LegacyModeMapping::new(9, 2, "org.oscairn.reverb.yamaha-hd-plate"),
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
    const MODES: &'static [Mode] = &[
        ported::<cross::TempoCrossDelay>(1, true),
        ported::<cross::CrossDelay>(2, true),
        ported::<cross::TempoStereoDelay>(3, true),
        ported::<delays::LrDelay>(4, true),
        ported::<delays::LcrDelay>(5, true),
        ported::<delays::TempoMonoDelay>(6, true),
    ];
    // Types: 0 Cross Delay, 1 Stereo Delay, 2 LCR Delay, 3 Mono Delay.
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 0, "org.oscairn.delay.yamaha-tempo-cross-delay"),
        LegacyModeMapping::new(2, 0, "org.oscairn.delay.yamaha-cross-delay"),
        LegacyModeMapping::new(3, 1, "org.oscairn.delay.yamaha-tempo-delay-stereo"),
        LegacyModeMapping::new(4, 1, "org.oscairn.delay.yamaha-delay-lr"),
        LegacyModeMapping::new(5, 2, "org.oscairn.delay.yamaha-delay-lcr"),
        LegacyModeMapping::new(6, 3, "org.oscairn.delay.yamaha-tempo-delay-mono"),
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
    const MODES: &'static [Mode] =
        &[ported::<eqs::FiveBandEq>(1, true), ported::<eqs::TwoBandEq>(2, true), ported::<eqs::ThreeBandEq>(3, true), ported::<eqs::MasterEq>(4, true)];
    // Types: 0 Parametric EQ (unified across all four modes).
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 0, "org.oscairn.eq.yamaha-vcm-eq-501"),
        LegacyModeMapping::new(2, 0, "org.oscairn.eq.yamaha-2-band-eq"),
        LegacyModeMapping::new(3, 0, "org.oscairn.eq.yamaha-3-band-eq"),
        LegacyModeMapping::new(4, 0, "org.oscairn.eq.yamaha-5-band-eq"),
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
    const MODES: &'static [Mode] = &[ported::<dynamics::CircuitCompressor>(1, true), ported::<dynamics::CompressorA>(2, true)];
    // Types: 0 Compressor.
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 0, "org.oscairn.dynamics.yamaha-vcm-compressor-376"),
        LegacyModeMapping::new(2, 0, "org.oscairn.dynamics.yamaha-classic-compressor"),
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
    const MODES: &'static [Mode] =
        &[ported::<tremolo_rotary::RotarySpeaker>(1, false), ported::<tremolo_rotary::AutoPan>(2, false), ported::<tremolo_rotary::Tremolo>(3, false)];
    // Types: 0 Rotary, 1 Auto Pan, 2 Tremolo.
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 0, "org.oscairn.rotary.yamaha-rotary-speaker-1"),
        LegacyModeMapping::new(2, 1, "org.oscairn.tremolo.yamaha-auto-pan"),
        LegacyModeMapping::new(3, 2, "org.oscairn.tremolo.yamaha-tremolo"),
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
    const MODES: &'static [Mode] = &[
        ported::<chorus::ChorusA>(1, false),
        ported::<chorus::ChorusB>(2, false),
        ported::<chorus::DualModulator>(3, false),
        ported::<chorus::ChorusC>(4, false),
        ported::<chorus::DualDetune>(5, false),
    ];
    // Types: 0 Chorus, 1 Dual Modulator, 2 Detune.
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[
        LegacyModeMapping::new(1, 0, "org.oscairn.chorus.yamaha-g-chorus"),
        LegacyModeMapping::new(2, 0, "org.oscairn.chorus.yamaha-spx-chorus"),
        LegacyModeMapping::new(3, 1, "org.oscairn.chorus.yamaha-2-modulator"),
        LegacyModeMapping::new(4, 0, "org.oscairn.chorus.yamaha-symphonic"),
        LegacyModeMapping::new(5, 2, "org.oscairn.chorus.yamaha-ensemble-detune"),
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
    const MODES: &'static [Mode] = &[ported::<amp_chain::AmpChain>(1, false)];
    // Types: 0 Amp.
    const LEGACY_MODES: &'static [LegacyModeMapping] = &[LegacyModeMapping::new(1, 0, "org.oscairn.amp.yamaha-multi-fx")];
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
    wanted: u32,      // the Mode parameter
    model_id: &'static str,
    rate: f64,
    active: bool,
    fx: Option<Box<dyn Effect>>,
    fx_mode: u32,       // the mode fx was built for (0: none)
    unheard: bool,      // no block since activation or reset: a state loaded now rebuilds, as on a fresh instance
    asked: bool,        // a main-thread callback is pending
    rescan: u32,        // parameter rescan flags owed to the host
    events: Cell<bool>, // an event came in this block
    dirty: bool,        // values changed since the kernel's table was loaded
    _category: PhantomData<C>,
}

impl<C: Category> ModeFx<C> {
    fn mode(id: u32) -> Option<&'static Mode> {
        C::MODES.iter().find(|m| m.id == id)
    }
    fn legacy_mode(mode: u32) -> Option<&'static LegacyModeMapping> {
        C::LEGACY_MODES.iter().find(|m| m.mode == mode)
    }
    fn apply_legacy_mode(&mut self, mode: u32) -> Option<&'static LegacyModeMapping> {
        let mapping = Self::legacy_mode(mode)?;
        self.wanted = mapping.mode;
        self.model_id = mapping.model_id;
        if let Some(i) = C::PARAMS.iter().position(|p| p.id == TYPE_PARAM_ID) {
            self.values[i] = mapping.effect_type as f32;
        }
        Some(mapping)
    }
    fn set(&mut self, id: u32, value: f64) {
        let Some(i) = C::PARAMS.iter().position(|p| p.id == id) else { return };
        if !value.is_finite() {
            return;
        }
        if id == MODE_PARAM_ID {
            let m = value.round() as u32;
            if Self::mode(m).is_some() {
                self.values[i] = m as f32;
                let _ = self.apply_legacy_mode(m);
            }
            return;
        }
        self.values[i] = C::PARAMS[i].clamp(value) as f32;
        if id != TYPE_PARAM_ID {
            self.dirty = true;
        }
    }
    /// The selected mode's values into its kernel's table.
    fn load_values(&mut self) {
        let Some(fx) = self.fx.as_mut() else { return };
        self.dirty = false;
        let table = fx.params();
        for (p, v) in C::PARAMS.iter().zip(&self.values) {
            if p.id >> 8 == self.fx_mode {
                table[(p.id & 0xff) as usize] = *v;
            }
        }
    }
    fn build(&mut self) {
        self.fx_mode = self.wanted;
        self.fx = Self::mode(self.wanted).and_then(|m| m.kernel).map(|(make, _)| make(self.rate));
        self.load_values();
        if let Some(fx) = self.fx.as_mut() {
            fx.initialize();
        }
    }
    fn take_values(&mut self, params: &Params) {
        self.dirty = true;
        for (i, p) in C::PARAMS.iter().enumerate() {
            self.values[i] = params.at(i) as f32;
            if p.id == MODE_PARAM_ID {
                let m = params.at(i).round() as u32;
                if Self::mode(m).is_some() {
                    let _ = self.apply_legacy_mode(m);
                }
            }
        }
    }
    fn apply_legacy_mapping_to_params(&mut self, params: &Params) {
        let m = params.get(MODE_PARAM_ID).round() as u32;
        if let Some(mapping) = self.apply_legacy_mode(m) {
            params.set(TYPE_PARAM_ID, mapping.effect_type as f64);
        }
    }
    fn after_load(&mut self) {
        if self.active && (self.wanted != self.fx_mode || self.unheard) {
            self.build();
        }
    }
    fn asleep(&self) -> bool {
        let skips = Self::mode(self.fx_mode).is_some_and(|m| m.skips_asleep);
        self.fx.as_ref().is_some_and(|fx| skips && !fx.tail() && !fx.holds_input())
    }
}

impl<C: Category> Plugin for ModeFx<C> {
    const DESCRIPTOR: Descriptor = C::DESCRIPTOR;
    const PARAMS: &'static [Param] = C::PARAMS;
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;

    fn new(host: Host) -> Self {
        let mut s = ModeFx {
            host,
            values: vec![0.0; C::PARAMS.len()],
            wanted: 0,
            model_id: "",
            rate: 48000.0,
            active: false,
            fx: None,
            fx_mode: 0,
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
        self.fx_mode = 0;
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
                if let Some(mapping) = Self::legacy_mode(value.round() as u32) {
                    let params = block.params();
                    let target = mapping.effect_type as f64;
                    if (params.get(TYPE_PARAM_ID) - target).abs() > 1e-9 {
                        params.set(TYPE_PARAM_ID, target);
                        self.rescan |= CLAP_PARAM_RESCAN_VALUES;
                        if !self.asked {
                            self.asked = true;
                            self.host.request_callback();
                        }
                    }
                }
            }
        }
    }
    fn render(&mut self, block: &mut Block) {
        let _ftz = Ftz::new();
        if self.fx_mode != self.wanted && !self.asked {
            self.asked = true;
            self.host.request_callback();
        }
        if self.fx.is_none() {
            return; // a mode not ported yet: the input, already in the outputs, passes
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
        if self.active && self.wanted != self.fx_mode {
            self.build();
        }
        if self.rescan != 0 {
            self.host.rescan_params(std::mem::take(&mut self.rescan));
        }
    }
    fn load(&mut self, _version: u32, _body: &[u8], params: &Params) -> Result<(), String> {
        self.apply_legacy_mapping_to_params(params);
        self.take_values(params);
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
            if id == MODE_PARAM_ID && Self::mode(v.round() as u32).is_none() {
                continue;
            }
            // As the C++ build: the value as a float, clamped.
            params.set(id, v as f32 as f64);
        }
        self.apply_legacy_mapping_to_params(params);
        self.take_values(params);
        self.after_load();
        Ok(())
    }
    fn value_to_text(id: u32, value: f64) -> Result<String, ()> {
        let i = C::PARAMS.iter().position(|p| p.id == id).ok_or(())?;
        Ok(C::TEXT[i].text(C::PARAMS[i].min, C::PARAMS[i].max, value).unwrap_or_else(|| C::PARAMS[i].text(value)))
    }
    fn memory(&self, rate: f64, _max_frames: u32) -> Option<Memory> {
        let kernel = Self::mode(self.wanted).and_then(|m| m.kernel).map_or(0, |(_, bytes)| bytes(rate));
        Some(Memory { shared_bytes: 0, context_bytes: (std::mem::size_of::<Self>() + 4 * C::PARAMS.len()) as u64 + kernel, asset_bytes: 0 })
    }
}
