// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn effect model items (RFC 0052, Mode/Model Slices 6, 9a & 9b):
//! `org.oscairn.effects.{reverb,delay,eq,dynamics,tremolo,rotary,chorus,amp,vocoder}-model`, version 1.
//!
//! A compiled-kernel bridge model item is a `<name>.o<effect>-model` folder holding `model.json`
//! (`format`, `version`, `info`, `type`, `kernel`), validated strictly before selecting the compiled
//! kernel in `Category::MODELS`. For `org.oscairn.effects.tremolo-rotary`, the `Rotary` Type shares
//! `org.oscairn.effects.rotary-model` items (parsed via `rotary_model::read`) with `org.oscairn.rotary`.
//! All files are untrusted input: size cap, no symlinks, no unknown fields, valid type/kernel.

use crate::modes;
use crate::rotary_model::{self, list_host_items, HostItem};
use oscairn_plugin::clap_sys::host::clap_host;
use serde_json::{Map, Value};
use std::io::Read;
use std::path::Path;

/// The document filename inside every effect model item folder.
pub const DOCUMENT: &str = "model.json";
/// The format version this reader accepts.
pub const VERSION: u64 = 1;
/// The largest file the reader opens (64 KiB).
pub const MAX_FILE_BYTES: usize = 1 << 16;

/// Default `item-picker` element id for single-picker mode plugins (`Reverb`, `Delay`, `Dynamics`, `Chorus`, `Amp Chain`, `Vocoder`).
pub const DEFAULT_MODEL_PICKER_ID: &str = "model";
/// `item-picker` element id for `Layouts/org.oscairn.effects.reverb/layout.json`.
pub const REVERB_MODEL_PICKER_ID: &str = DEFAULT_MODEL_PICKER_ID;
/// `item-picker` element id for Rotary models in `Layouts/org.oscairn.effects.tremolo-rotary/layout.json`.
pub const TREMOLO_ROTARY_ROTARY_PICKER_ID: &str = "rotary";
/// `item-picker` element id for Auto Pan / Tremolo models in `Layouts/org.oscairn.effects.tremolo-rotary/layout.json`.
pub const TREMOLO_ROTARY_TREMOLO_PICKER_ID: &str = "tremolo";

/// RFC 0052 item type / format ids.
pub const REVERB_MODEL_FORMAT: &str = "org.oscairn.effects.reverb-model";
pub const DELAY_MODEL_FORMAT: &str = "org.oscairn.effects.delay-model";
pub const EQ_MODEL_FORMAT: &str = "org.oscairn.effects.eq-model";
pub const DYNAMICS_MODEL_FORMAT: &str = "org.oscairn.effects.dynamics-model";
pub const TREMOLO_MODEL_FORMAT: &str = "org.oscairn.effects.tremolo-model";
pub const CHORUS_MODEL_FORMAT: &str = "org.oscairn.effects.chorus-model";
pub const AMP_MODEL_FORMAT: &str = "org.oscairn.effects.amp-model";
pub const VOCODER_MODEL_FORMAT: &str = "org.oscairn.effects.vocoder-model";

/// Every allowed top-level field of an RFC 0052 compiled-kernel bridge model document.
pub const FIELDS: [&str; 5] = ["format", "version", "info", "type", "kernel"];
/// Allowed members of the `info` block (standard RFC 0023/0052 fields plus optional `fits`).
const INFO_MEMBERS: [&str; 10] = ["id", "name", "description", "tags", "color", "revision", "parent", "hash", "origin", "fits"];
/// Required members of the `info` block.
const INFO_REQUIRED: [&str; 2] = ["id", "name"];

/// Specification of a compiled-kernel bridge model item format.
#[derive(Clone, Copy, Debug)]
pub struct BridgeFormatSpec {
    pub plugin_id: &'static str,
    pub format: &'static str,
    pub folder_suffix: &'static str,
    pub log_label: &'static str,
    /// `(effect_type_id, display_name)` pairs accepted in the document's `"type"` field.
    pub types: &'static [(u32, &'static str)],
    /// `(kernel_name, registry_model_id)` pairs accepted in the document's `"kernel"` field.
    pub kernels: &'static [(&'static str, &'static str)],
}

/// How one `item-picker` on a mode plugin validates and maps items.
#[derive(Clone, Copy, Debug)]
pub enum PickerKind {
    /// Compiled-kernel bridge document (`model.json` with `type` + `kernel`).
    Bridge(&'static BridgeFormatSpec),
    /// Shared `org.oscairn.effects.rotary-model` item (validated with `rotary_model::read`).
    RotaryData,
}

/// One `item-picker` binding for a mode plugin.
#[derive(Clone, Copy, Debug)]
pub struct PickerSpec {
    pub picker_id: &'static str,
    pub item_type: &'static str,
    pub version: u32,
    pub log_label: &'static str,
    /// `effect_type` values handled by this picker (empty = all types of the plugin).
    pub effect_types: &'static [u32],
    /// Default `effect_type` when `set_item(NULL)` is called while the plugin is on a different picker's type.
    pub default_effect_type: u32,
    pub kind: PickerKind,
}

/// Complete `oscairn.item-choice/draft-1` specification for a mode-based effect plugin.
#[derive(Clone, Copy, Debug)]
pub struct PluginModelSpec {
    pub plugin_id: &'static str,
    pub log_label: &'static str,
    pub pickers: &'static [PickerSpec],
}

pub const REVERB_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.reverb",
    format: REVERB_MODEL_FORMAT,
    folder_suffix: ".oreverb-model",
    log_label: "reverb",
    types: &[
        (0, "Hall"),
        (1, "Room"),
        (2, "Plate"),
        (3, "Gated Reverb"),
        (4, "Reverse Reverb"),
        (5, "Shimmer Reverb"),
        (6, "Space Simulator"),
        (7, "Damper Resonance"),
        (8, "Early Reflection"),
    ],
    kernels: &[
        ("hall-a", "org.oscairn.reverb.yamaha-rev-x-hall"),
        ("tank-hall-b", "org.oscairn.reverb.yamaha-spx-hall"),
        ("tank-stage-a", "org.oscairn.reverb.yamaha-spx-stage"),
        ("tank-hall-c", "org.oscairn.reverb.yamaha-r3-hall"),
        ("monotank-hall-d", "org.oscairn.reverb.yamaha-hd-hall"),
        ("monotank-room-a", "org.oscairn.reverb.yamaha-hd-room"),
        ("monotank-plate-a", "org.oscairn.reverb.yamaha-hd-plate"),
        ("rev-x-room", "org.oscairn.reverb.yamaha-rev-x-room"),
        ("r3-room", "org.oscairn.reverb.yamaha-r3-room"),
        ("spx-room", "org.oscairn.reverb.yamaha-spx-room"),
        ("r3-plate", "org.oscairn.reverb.yamaha-r3-plate"),
        ("gated-reverb", "org.oscairn.reverb.yamaha-gated-reverb"),
        ("reverse-reverb", "org.oscairn.reverb.yamaha-reverse-reverb"),
        ("shimmer-reverb", "org.oscairn.reverb.yamaha-shimmer-reverb"),
        ("space-simulator", "org.oscairn.reverb.yamaha-space-simulator"),
        ("damper-resonance", "org.oscairn.reverb.yamaha-damper-resonance"),
        ("early-reflection", "org.oscairn.reverb.yamaha-early-reflection"),
    ],
};

pub const DELAY_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.delay",
    format: DELAY_MODEL_FORMAT,
    folder_suffix: ".odelay-model",
    log_label: "delay",
    types: &[
        (0, "Cross Delay"),
        (1, "Stereo Delay"),
        (2, "LCR Delay"),
        (3, "Mono Delay"),
        (4, "Analog Delay"),
        (5, "Control Delay"),
        (6, "Beat Repeat"),
        (7, "Vinyl Break"),
    ],
    kernels: &[
        ("tempo-cross-delay", "org.oscairn.delay.yamaha-tempo-cross-delay"),
        ("cross-delay", "org.oscairn.delay.yamaha-cross-delay"),
        ("tempo-delay-stereo", "org.oscairn.delay.yamaha-tempo-delay-stereo"),
        ("delay-lr", "org.oscairn.delay.yamaha-delay-lr"),
        ("delay-lcr", "org.oscairn.delay.yamaha-delay-lcr"),
        ("tempo-delay-mono", "org.oscairn.delay.yamaha-tempo-delay-mono"),
        ("analog-delay-retro", "org.oscairn.delay.yamaha-analog-delay-retro"),
        ("analog-delay-modern", "org.oscairn.delay.yamaha-analog-delay-modern"),
        ("control-delay", "org.oscairn.delay.yamaha-control-delay"),
        ("beat-repeat", "org.oscairn.delay.yamaha-beat-repeat"),
        ("vinyl-break", "org.oscairn.delay.yamaha-vinyl-break"),
    ],
};

pub const EQ_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.eq",
    format: EQ_MODEL_FORMAT,
    folder_suffix: ".oeq-model",
    log_label: "eq",
    types: &[
        (0, "Parametric EQ"),
        (1, "Control Filter"),
        (2, "Mini Filter"),
        (3, "Auto Wah"),
        (4, "Touch Wah"),
        (5, "Pedal Wah"),
        (6, "Dynamic Filter"),
        (7, "Talking Modulator"),
        (8, "Isolator"),
        (9, "Stereo Optimizer"),
        (10, "Presence"),
    ],
    kernels: &[
        ("five-band-eq", "org.oscairn.eq.yamaha-vcm-eq-501"),
        ("two-band-eq", "org.oscairn.eq.yamaha-2-band-eq"),
        ("three-band-eq", "org.oscairn.eq.yamaha-3-band-eq"),
        ("master-eq", "org.oscairn.eq.yamaha-5-band-eq"),
        ("control-filter", "org.oscairn.eq.yamaha-control-filter"),
        ("mini-filter", "org.oscairn.eq.yamaha-vcm-mini-filter"),
        ("auto-wah", "org.oscairn.eq.yamaha-vcm-auto-wah"),
        ("touch-wah", "org.oscairn.eq.yamaha-vcm-touch-wah"),
        ("pedal-wah", "org.oscairn.eq.yamaha-vcm-pedal-wah"),
        ("dynamic-filter", "org.oscairn.eq.yamaha-dynamic-filter"),
        ("talking-modulator", "org.oscairn.eq.yamaha-talking-modulator"),
        ("isolator", "org.oscairn.eq.yamaha-isolator"),
        ("stereo-optimizer", "org.oscairn.eq.yamaha-stereophonic-optimizer"),
        ("presence", "org.oscairn.eq.yamaha-presence"),
    ],
};

pub const DYNAMICS_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.dynamics",
    format: DYNAMICS_MODEL_FORMAT,
    folder_suffix: ".odynamics-model",
    log_label: "dynamics",
    types: &[
        (0, "Compressor"),
        (1, "Multiband Compressor"),
        (2, "Downward Compressor"),
        (3, "Upward Compressor"),
        (4, "Parallel Compressor"),
        (5, "Mid/Side Compressor"),
        (6, "Channel Strip"),
    ],
    kernels: &[
        ("circuit-compressor", "org.oscairn.dynamics.yamaha-vcm-compressor-376"),
        ("compressor-a", "org.oscairn.dynamics.yamaha-classic-compressor"),
        ("compressor-a-variation", "org.oscairn.dynamics.yamaha-classic-compressor-variation"),
        ("multi-band-comp", "org.oscairn.dynamics.yamaha-multi-band-comp"),
        ("uni-comp-down", "org.oscairn.dynamics.yamaha-uni-comp-down"),
        ("uni-comp-up", "org.oscairn.dynamics.yamaha-uni-comp-up"),
        ("parallel-comp", "org.oscairn.dynamics.yamaha-parallel-comp"),
        ("ms-eq-compressor", "org.oscairn.dynamics.yamaha-ms-eq-compressor"),
        ("noise-gate-comp-eq", "org.oscairn.dynamics.yamaha-noise-gate-comp-eq"),
    ],
};

pub const TREMOLO_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.tremolo-rotary",
    format: TREMOLO_MODEL_FORMAT,
    folder_suffix: ".otremolo-model",
    log_label: "tremolo",
    types: &[
        (1, "Auto Pan"),
        (2, "Tremolo"),
        (3, "Ring Modulator"),
        (4, "Dynamic Ring Modulator"),
        (5, "Envelope Ring Modulator"),
        (6, "Auto Synth"),
        (7, "Spiral Phaser"),
        (8, "Spiral Flanger"),
        (9, "Slice"),
    ],
    kernels: &[
        ("auto-pan", "org.oscairn.tremolo.yamaha-auto-pan"),
        ("tremolo", "org.oscairn.tremolo.yamaha-tremolo"),
        ("ring-modulator", "org.oscairn.tremolo.yamaha-ring-modulator"),
        ("dynamic-ring-modulator", "org.oscairn.tremolo.yamaha-dynamic-ring-modulator"),
        ("cs-ring-modulator", "org.oscairn.tremolo.yamaha-cs-ring-modulator"),
        ("auto-synth", "org.oscairn.tremolo.yamaha-auto-synth"),
        ("spiralizer-p", "org.oscairn.tremolo.yamaha-spiralizer-p"),
        ("tempo-spiralizer-p", "org.oscairn.tremolo.yamaha-tempo-spiralizer-p"),
        ("spiralizer-f", "org.oscairn.tremolo.yamaha-spiralizer-f"),
        ("tempo-spiralizer-f", "org.oscairn.tremolo.yamaha-tempo-spiralizer-f"),
        ("slice", "org.oscairn.tremolo.yamaha-slice"),
    ],
};

pub const CHORUS_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.chorus",
    format: CHORUS_MODEL_FORMAT,
    folder_suffix: ".ochorus-model",
    log_label: "chorus",
    types: &[
        (0, "Chorus"),
        (1, "Dual Modulator"),
        (2, "Detune"),
        (3, "Flanger"),
        (4, "Phaser"),
        (5, "Pitch Shifter"),
        (6, "Tech Modulation"),
        (7, "Synth Chorus"),
        (8, "Pedal Chorus"),
        (9, "Dimension"),
        (10, "Ensemble Tremolo"),
    ],
    kernels: &[
        ("chorus-a", "org.oscairn.chorus.yamaha-g-chorus"),
        ("chorus-b", "org.oscairn.chorus.yamaha-spx-chorus"),
        ("dual-modulator", "org.oscairn.chorus.yamaha-2-modulator"),
        ("chorus-c", "org.oscairn.chorus.yamaha-symphonic"),
        ("dual-detune", "org.oscairn.chorus.yamaha-ensemble-detune"),
        ("vcm-flanger", "org.oscairn.chorus.yamaha-vcm-flanger"),
        ("classic-flanger", "org.oscairn.chorus.yamaha-classic-flanger"),
        ("tempo-flanger", "org.oscairn.chorus.yamaha-tempo-flanger"),
        ("vcm-phaser-stereo", "org.oscairn.chorus.yamaha-vcm-phaser-stereo"),
        ("vcm-phaser-mono", "org.oscairn.chorus.yamaha-vcm-phaser-mono"),
        ("pitch-change", "org.oscairn.chorus.yamaha-pitch-change"),
        ("tech-modulation", "org.oscairn.chorus.yamaha-tech-modulation"),
        ("juno-106-chorus", "org.oscairn.chorus.roland-juno-106-chorus"),
        ("ce-1", "org.oscairn.chorus.roland-ce-1"),
        ("sdd-320", "org.oscairn.chorus.roland-sdd-320"),
        ("dynamic-flanger", "org.oscairn.chorus.yamaha-dynamic-flanger"),
        ("tempo-phaser", "org.oscairn.chorus.yamaha-tempo-phaser"),
        ("dynamic-phaser", "org.oscairn.chorus.yamaha-dynamic-phaser"),
        ("gs1-ensemble-tremolo", "org.oscairn.chorus.yamaha-gs1-ensemble-tremolo"),
        ("control-flanger", "org.oscairn.chorus.yamaha-control-flanger"),
        ("control-phaser", "org.oscairn.chorus.yamaha-control-phaser"),
    ],
};

pub const AMP_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.amp-chain",
    format: AMP_MODEL_FORMAT,
    folder_suffix: ".oamp-model",
    log_label: "amp",
    types: &[
        (0, "Amp"),
        (1, "Clean Combo"),
        (2, "Lo-Fi"),
        (3, "Harmonic Enhancer"),
        (4, "Scooped Combo"),
        (5, "Two-Channel Combo"),
        (6, "Lead Stack"),
        (7, "Stereo Preamp"),
        (8, "Amp Simulator"),
        (9, "Comp Distortion Delay"),
        (10, "Comp Distortion"),
        (11, "Bit Crusher"),
        (12, "Wave Folder"),
        (13, "Modulated Drive"),
        (14, "Turntable"),
        (15, "Booster"),
    ],
    kernels: &[
        ("amp-chain", "org.oscairn.amp.yamaha-multi-fx"),
        ("jazz-combo", "org.oscairn.amp.yamaha-jazz-combo"),
        ("lo-fi", "org.oscairn.amp.yamaha-lo-fi"),
        ("harmonic-enhancer", "org.oscairn.amp.yamaha-harmonic-enhancer"),
        ("us-combo", "org.oscairn.amp.yamaha-us-combo"),
        ("british-combo", "org.oscairn.amp.yamaha-british-combo"),
        ("british-lead", "org.oscairn.amp.yamaha-british-lead"),
        ("small-stereo", "org.oscairn.amp.yamaha-small-stereo"),
        ("amp-simulator-1", "org.oscairn.amp.yamaha-amp-simulator-1"),
        ("comp-distortion-delay", "org.oscairn.amp.yamaha-comp-distortion-delay"),
        ("amp-simulator-2", "org.oscairn.amp.yamaha-amp-simulator-2"),
        ("comp-distortion", "org.oscairn.amp.yamaha-comp-distortion"),
        ("bit-crusher", "org.oscairn.amp.yamaha-bit-crusher"),
        ("wave-folder", "org.oscairn.amp.yamaha-wave-folder"),
        ("noisy", "org.oscairn.amp.yamaha-noisy"),
        ("digital-turntable", "org.oscairn.amp.yamaha-digital-turntable"),
        ("mini-booster", "org.oscairn.amp.yamaha-vcm-mini-booster"),
        ("us-high-gain", "org.oscairn.amp.yamaha-us-high-gain"),
        ("british-legend", "org.oscairn.amp.yamaha-british-legend"),
        ("multi-fx-full", "org.oscairn.amp.yamaha-multi-fx-full"),
        ("multi-fx-full-variation", "org.oscairn.amp.yamaha-multi-fx-full-variation"),
    ],
};

pub const VOCODER_SPEC: BridgeFormatSpec = BridgeFormatSpec {
    plugin_id: "org.oscairn.effects.vocoder",
    format: VOCODER_MODEL_FORMAT,
    folder_suffix: ".ovocoder-model",
    log_label: "vocoder",
    types: &[(0, "Vocoder")],
    kernels: &[("vocoder", "org.oscairn.vocoder.yamaha-vocoder")],
};

/// Every compiled-kernel bridge format specification.
pub const ALL_BRIDGE_SPECS: &[&BridgeFormatSpec] =
    &[&REVERB_SPEC, &DELAY_SPEC, &EQ_SPEC, &DYNAMICS_SPEC, &TREMOLO_SPEC, &CHORUS_SPEC, &AMP_SPEC, &VOCODER_SPEC];

const REVERB_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.reverb",
    log_label: "reverb",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: REVERB_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "reverb",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&REVERB_SPEC),
    }],
};

const DELAY_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.delay",
    log_label: "delay",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: DELAY_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "delay",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&DELAY_SPEC),
    }],
};

const EQ_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.eq",
    log_label: "eq",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: EQ_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "eq",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&EQ_SPEC),
    }],
};

const DYNAMICS_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.dynamics",
    log_label: "dynamics",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: DYNAMICS_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "dynamics",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&DYNAMICS_SPEC),
    }],
};

const TREMOLO_ROTARY_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.tremolo-rotary",
    log_label: "tremolo-rotary",
    pickers: &[
        PickerSpec {
            picker_id: TREMOLO_ROTARY_ROTARY_PICKER_ID,
            item_type: rotary_model::FORMAT,
            version: rotary_model::VERSION as u32,
            log_label: "rotary",
            effect_types: &[0],
            default_effect_type: 0,
            kind: PickerKind::RotaryData,
        },
        PickerSpec {
            picker_id: TREMOLO_ROTARY_TREMOLO_PICKER_ID,
            item_type: TREMOLO_MODEL_FORMAT,
            version: VERSION as u32,
            log_label: "tremolo",
            effect_types: &[1, 2, 3, 4, 5, 6, 7, 8, 9],
            default_effect_type: 1,
            kind: PickerKind::Bridge(&TREMOLO_SPEC),
        },
    ],
};

const CHORUS_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.chorus",
    log_label: "chorus",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: CHORUS_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "chorus",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&CHORUS_SPEC),
    }],
};

const AMP_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.amp-chain",
    log_label: "amp",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: AMP_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "amp",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&AMP_SPEC),
    }],
};

const VOCODER_PLUGIN_SPEC: PluginModelSpec = PluginModelSpec {
    plugin_id: "org.oscairn.effects.vocoder",
    log_label: "vocoder",
    pickers: &[PickerSpec {
        picker_id: DEFAULT_MODEL_PICKER_ID,
        item_type: VOCODER_MODEL_FORMAT,
        version: VERSION as u32,
        log_label: "vocoder",
        effect_types: &[],
        default_effect_type: 0,
        kind: PickerKind::Bridge(&VOCODER_SPEC),
    }],
};

/// Return the `oscairn.item-choice/draft-1` specification for a mode-based effect plugin, if wired.
pub fn plugin_spec(plugin_id: &str) -> Option<&'static PluginModelSpec> {
    match plugin_id {
        "org.oscairn.effects.reverb" => Some(&REVERB_PLUGIN_SPEC),
        "org.oscairn.effects.delay" => Some(&DELAY_PLUGIN_SPEC),
        "org.oscairn.effects.eq" => Some(&EQ_PLUGIN_SPEC),
        "org.oscairn.effects.dynamics" => Some(&DYNAMICS_PLUGIN_SPEC),
        "org.oscairn.effects.tremolo-rotary" => Some(&TREMOLO_ROTARY_PLUGIN_SPEC),
        "org.oscairn.effects.chorus" => Some(&CHORUS_PLUGIN_SPEC),
        "org.oscairn.effects.amp-chain" => Some(&AMP_PLUGIN_SPEC),
        "org.oscairn.effects.vocoder" => Some(&VOCODER_PLUGIN_SPEC),
        _ => None,
    }
}

impl PickerSpec {
    /// Whether this picker governs `effect_type`.
    pub fn matches_effect_type(&self, effect_type: u32) -> bool {
        self.effect_types.is_empty() || self.effect_types.contains(&effect_type)
    }

    /// Read and validate an item file at `path`, returning `(item_id, registry_model_id)`.
    pub fn read_item(&self, plugin_id: &str, path: &Path) -> Result<(String, &'static str), String> {
        match self.kind {
            PickerKind::Bridge(spec) => {
                let parsed = read(spec, path)?;
                Ok((parsed.id, parsed.registry_model_id))
            }
            PickerKind::RotaryData => {
                let parsed = rotary_model::read(path)?;
                let Some(entry) = modes::model_by_id(plugin_id, &parsed.id) else {
                    return Err(format!("{}: rotary model '{}' is not supported by {plugin_id}", path.display(), parsed.id));
                };
                if !self.matches_effect_type(entry.effect_type) {
                    return Err(format!("{}: rotary model '{}' does not match Rotary type", path.display(), parsed.id));
                }
                Ok((parsed.id, entry.model_id))
            }
        }
    }
}

impl PluginModelSpec {
    /// Look up a picker by its layout element id.
    pub fn picker(&self, picker_id: &str) -> Option<&'static PickerSpec> {
        self.pickers.iter().find(|p| p.picker_id == picker_id)
    }

    /// Choose which picker handles a saved `(wanted_id, fallback_type)` on state load.
    pub fn picker_for_load(&self, wanted_id: &str, fallback_type: u32) -> &'static PickerSpec {
        if let Some(entry) = modes::model_by_id(self.plugin_id, wanted_id) {
            if let Some(p) = self.pickers.iter().find(|p| p.matches_effect_type(entry.effect_type)) {
                return p;
            }
        }
        self.pickers.iter().find(|p| p.matches_effect_type(fallback_type)).unwrap_or(&self.pickers[0])
    }
}

/// A validated compiled-kernel bridge model item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectModelItem {
    pub id: String,
    pub name: String,
    pub sha256: String,
    pub effect_type: u32,
    pub kernel: String,
    pub registry_model_id: &'static str,
}

impl BridgeFormatSpec {
    /// Map a Type display name to `TYPE_PARAM_ID` (id 2).
    pub fn effect_type_from_name(&self, name: &str) -> Option<u32> {
        self.types.iter().find(|(_, n)| *n == name).map(|(id, _)| *id)
    }

    /// Map a compiled kernel bridge name to its registered `Category::MODELS` `model_id`.
    pub fn kernel_to_model_id(&self, kernel: &str) -> Option<&'static str> {
        self.kernels.iter().find(|(k, _)| *k == kernel).map(|(_, id)| *id)
    }
}

/// Read and strictly validate an effect model bridge `model.json` file against `spec`.
pub fn read(spec: &BridgeFormatSpec, path: &Path) -> Result<EffectModelItem, String> {
    let label = path.display().to_string();
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{label}: {e}"))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(format!("{label}: not a regular file"));
    }
    if meta.len() as usize > MAX_FILE_BYTES {
        return Err(format!("{label}: exceeds {MAX_FILE_BYTES} bytes"));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("{label}: {e}"))?;
    let mut raw = Vec::with_capacity((meta.len() as usize).min(MAX_FILE_BYTES));
    file.take((MAX_FILE_BYTES + 1) as u64).read_to_end(&mut raw).map_err(|e| format!("{label}: {e}"))?;
    if raw.len() > MAX_FILE_BYTES {
        return Err(format!("{label}: exceeds {MAX_FILE_BYTES} bytes"));
    }
    let text = std::str::from_utf8(&raw).map_err(|_| format!("{label}: not valid UTF-8"))?;
    parse(spec, text, &label)
}

/// Parse and strictly validate an effect model bridge JSON document against `spec`.
pub fn parse(spec: &BridgeFormatSpec, text: &str, label: &str) -> Result<EffectModelItem, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("{label}: {e}"))?;
    let obj = value.as_object().ok_or_else(|| format!("{label}: document must be a JSON object"))?;
    check_keys(obj, &FIELDS, label, "root")?;

    let format = str_field(obj, "format", label)?;
    if format != spec.format {
        return Err(format!("{label}: format is '{format}', expected '{}'", spec.format));
    }
    let version = obj.get("version").and_then(Value::as_u64).ok_or_else(|| format!("{label}: missing integer version"))?;
    if version != VERSION {
        return Err(format!("{label}: unsupported version {version} (expected {VERSION})"));
    }

    let info = obj.get("info").and_then(Value::as_object).ok_or_else(|| format!("{label}: missing info object"))?;
    check_keys(info, &INFO_MEMBERS, label, "info")?;
    for req in INFO_REQUIRED {
        if !info.contains_key(req) {
            return Err(format!("{label}: info missing '{req}'"));
        }
    }
    let id = str_field(info, "id", label)?;
    if id.is_empty() || id.len() > 64 {
        return Err(format!("{label}: info.id must be 1..=64 bytes"));
    }
    let name = str_field(info, "name", label)?;
    if name.is_empty() || name.len() > 256 {
        return Err(format!("{label}: info.name must be 1..=256 bytes"));
    }

    let type_name = str_field(obj, "type", label)?;
    let effect_type = spec.effect_type_from_name(type_name).ok_or_else(|| format!("{label}: unknown {} type '{type_name}'", spec.log_label))?;

    if let Some(fits) = info.get("fits") {
        let fits_obj = fits.as_object().ok_or_else(|| format!("{label}: info.fits must be an object"))?;
        if let Some(ft) = fits_obj.get("type") {
            let matches = match ft {
                Value::Number(n) => n.as_u64() == Some(effect_type as u64),
                Value::Array(arr) => {
                    !arr.is_empty() && arr.len() <= 64 && arr.iter().all(|v| v.as_u64().is_some()) && arr.iter().any(|v| v.as_u64() == Some(effect_type as u64))
                }
                _ => false,
            };
            if !matches {
                return Err(format!("{label}: info.fits.type does not match type '{type_name}' ({effect_type})"));
            }
        }
    }

    let kernel = str_field(obj, "kernel", label)?;
    let registry_model_id = spec.kernel_to_model_id(kernel).ok_or_else(|| format!("{label}: unknown compiled {} kernel '{kernel}'", spec.log_label))?;
    let entry = modes::model_by_id(spec.plugin_id, registry_model_id).ok_or_else(|| format!("{label}: kernel '{kernel}' has no registered model"))?;
    if entry.effect_type != effect_type {
        return Err(format!("{label}: kernel '{kernel}' belongs to effect type {}, not '{type_name}' ({effect_type})", entry.effect_type));
    }

    Ok(EffectModelItem { id: id.to_owned(), name: name.to_owned(), sha256: String::new(), effect_type, kernel: kernel.to_owned(), registry_model_id })
}

fn check_keys(obj: &Map<String, Value>, allowed: &[&str], label: &str, scope: &str) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{label}: unknown field '{key}' in {scope}"));
        }
    }
    Ok(())
}

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str, label: &str) -> Result<&'a str, String> {
    obj.get(key).and_then(Value::as_str).ok_or_else(|| format!("{label}: missing string field '{key}'"))
}

/// Resolution result for an effect model item against a host's `oscairn.assets/draft-5` listing.
pub(crate) enum HostResolution {
    /// Host does not offer `oscairn.assets/draft-5`; caller keeps compiled bridge kernels directly.
    NoDraft5,
    /// Found a valid installed item matching RFC 0052's 3-step precedence.
    Found {
        registry_model_id: &'static str,
        sha256: String,
        /// True when matched by id alone while the saved sha256 differed (step 3).
        changed: bool,
    },
    /// Host offers `oscairn.assets/draft-5` but no valid installed item matched (step 4: fallback to Oscairn).
    Missing,
}

fn try_load_host_item(plugin_id: &str, picker: &PickerSpec, item: &HostItem, refused: &mut Vec<String>) -> Option<(&'static str, String)> {
    match picker.read_item(plugin_id, Path::new(&item.path)) {
        Ok((parsed_id, registry_model_id)) => {
            if parsed_id != item.id {
                refused.push(format!("{}: id is {}, expected {}", item.path, parsed_id, item.id));
                return None;
            }
            Some((registry_model_id, item.sha256.clone()))
        }
        Err(e) => {
            refused.push(e);
            None
        }
    }
}

/// Resolve a saved effect model `(wanted_id, wanted_sha256)` via `oscairn.assets/draft-5` (RFC 0052).
pub(crate) fn resolve_host_item(
    spec: &PluginModelSpec,
    host: *const clap_host,
    wanted_id: &str,
    wanted_sha256: &str,
    fallback_type: u32,
    refused: &mut Vec<String>,
) -> HostResolution {
    let picker = spec.picker_for_load(wanted_id, fallback_type);
    let Some(items) = list_host_items(host, picker.item_type, picker.version) else {
        return HostResolution::NoDraft5;
    };
    let has_sha = !wanted_sha256.is_empty();
    // Step 1: exact (id, sha256) match.
    if has_sha {
        for item in items.iter().filter(|i| i.id == wanted_id && i.sha256 == wanted_sha256) {
            if let Some((registry_model_id, sha256)) = try_load_host_item(spec.plugin_id, picker, item, refused) {
                return HostResolution::Found { registry_model_id, sha256, changed: false };
            }
        }
        // Step 2: exact sha256 match (same content under another id).
        for item in items.iter().filter(|i| i.sha256 == wanted_sha256) {
            if let Some((registry_model_id, sha256)) = try_load_host_item(spec.plugin_id, picker, item, refused) {
                return HostResolution::Found { registry_model_id, sha256, changed: false };
            }
        }
    }
    // Step 3: id match (report if sha256 changed).
    for item in items.iter().filter(|i| i.id == wanted_id) {
        if let Some((registry_model_id, sha256)) = try_load_host_item(spec.plugin_id, picker, item, refused) {
            let changed = has_sha && item.sha256 != wanted_sha256;
            return HostResolution::Found { registry_model_id, sha256, changed };
        }
    }
    // Step 4: not installed.
    HostResolution::Missing
}
