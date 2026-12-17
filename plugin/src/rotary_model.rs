// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary model files: kind `org.oscairn.rotary/model`, version 1 (oscairn/effects#15).
//!
//! A model file is one JSON object (`docs/rotary-model.schema.json`, `docs/rotary.md`, `docs/models.md`).
//! Files are untrusted input: the reader checks size, kind, version, every field's type, finiteness, range
//! and array length, and refuses unknown fields and symlinks before anything reaches `oscairn-effects-dsp`.

use oscairn_effects_dsp::rotary::{Cabinet, Model, VcmTone};
use oscairn_plugin::clap_sys::host::clap_host;
use serde_json::{Map, Value};
use std::ffi::{c_char, c_void, CStr};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The kind every rotary model file declares.
pub const KIND: &str = "org.oscairn.rotary/model";
/// The format version this reader accepts.
pub const VERSION: u64 = 1;
/// The largest file the reader opens (64 KiB).
pub const MAX_FILE_BYTES: usize = 1 << 16;
/// The maximum number of models an instance lists.
pub const MAX_MODELS: usize = 256;

/// The built-in fallback model's id and name, used when no asset folder supplies models.
pub const BUILT_IN_ID: &str = "org.oscairn.rotary.default";
pub const BUILT_IN_NAME: &str = "Default";

/// The built-in fallback rotor and crossover defaults (ids 5-13): setBfree's values and 800 Hz.
pub const DEFAULT_ROTOR: [f64; 9] = [0.672, 7.056, 0.161, 0.321, 0.6, 5.955, 4.127, 1.371, 800.0];

/// Canonical order of the five shipped models so existing saved states (indices 0-4) stay stable.
pub const SHIPPED_IDS: [&str; 5] = [
    "org.oscairn.rotary.setbfree",
    "org.oscairn.rotary.custom",
    "org.oscairn.rotary.yamaha-vcm-studio",
    "org.oscairn.rotary.yamaha-vcm-classic",
    "org.oscairn.rotary.yamaha-vcm-overdrive",
];

/// Every allowed top-level field of a rotary model file.
pub const FIELDS: [&str; 12] =
    ["kind", "version", "id", "name", "notes", "horn_radius", "drum_radius", "horn_squarings", "drum_squarings", "cabinet_q", "defaults", "cabinet"];

/// Every allowed field of `defaults` (in the order of parameter ids 5-13).
pub const DEFAULT_FIELDS: [&str; 9] = ["horn_slow", "horn_fast", "horn_accel", "horn_brake", "drum_slow", "drum_fast", "drum_accel", "drum_brake", "crossover"];

/// Parameter ranges for `defaults` (matching `OscairnRotary::PARAMS` ids 5-13).
const DEFAULT_RANGES: [(f64, f64); 9] =
    [(0.2, 4.0), (2.0, 14.0), (0.05, 40.0), (0.05, 40.0), (0.1, 2.0), (0.5, 13.0), (0.05, 40.0), (0.05, 40.0), (200.0, 2000.0)];

/// Every allowed (and required) field of `cabinet`.
pub const CABINET_FIELDS: [&str; 36] = [
    "drum_lp",
    "drum_lp_q",
    "drum_lp1",
    "horn_hp",
    "horn_hp_q",
    "horn_peak_hz",
    "horn_peak_q",
    "horn_peak_db",
    "horn_lp_hz",
    "horn_lp_q",
    "drum_gain_db",
    "horn_gain_db",
    "horn_am",
    "drum_am",
    "horn_up_delay_ms",
    "horn_aim_down",
    "drum_aim_up",
    "drum_aim_down",
    "drum_mono",
    "drum_dips",
    "horn_dip",
    "horn_second_gain",
    "horn_second_delay_ms",
    "horn_second_angle",
    "drum_drive_ceiling",
    "horn_drive_ceiling",
    "drive_asymmetry",
    "noise_lp_hz",
    "noise_lp_q",
    "noise_drum_rms",
    "noise_horn_rms",
    "tone",
    "pre_drive_db",
    "pre_drive_power",
    "pre_drive_out_db",
    "pre_drive_expand",
];

/// Oscairn's host assets extension (prefix shared by drafts 2 to 4).
#[repr(C)]
struct OscairnHostAssets {
    resolve: *const c_void,
    library_root: Option<unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut c_char, u32) -> bool>,
}

const OSCAIRN_EXT_ASSETS: [&CStr; 3] = [c"oscairn.assets/draft-4", c"oscairn.assets/draft-3", c"oscairn.assets/draft-2"];
/// Asset libraries consulted in order: the shipped models, then user-installed models.
const MODEL_LIBRARIES: [(&CStr, &CStr); 2] = [(c"org.oscairn.rotary.models", c"1.0.0"), (c"org.oscairn.rotary.user-models", c"")];

/// A validated rotary model ready to hand to `oscairn-effects-dsp`.
#[derive(Clone, Debug, PartialEq)]
pub struct RotaryModel {
    pub id: String,
    pub name: String,
    pub model: Model,
    pub defaults: [f64; 9],
}

impl RotaryModel {
    /// The built-in fallback model when no asset files are installed.
    pub fn built_in() -> Self {
        Self { id: BUILT_IN_ID.into(), name: BUILT_IN_NAME.into(), model: Model::DEFAULT, defaults: DEFAULT_ROTOR }
    }
}

/// Discovers model folders from `oscairn.assets` (shipped library, then user library),
/// or `<plugin_dir>/Oscairn Rotary/Models` when the host does not offer `oscairn.assets`.
pub(crate) fn model_folders(host: *const clap_host, plugin_path: Option<&Path>) -> Vec<PathBuf> {
    // SAFETY: `host` is the host pointer passed to `create_plugin`, or null in standalone unit tests.
    let get = unsafe { host.as_ref() }.and_then(|h| h.get_extension);
    let assets = get.and_then(|get| {
        OSCAIRN_EXT_ASSETS
            .iter()
            // SAFETY: querying the host for a standard NUL-terminated extension id on the main thread.
            .map(|id| unsafe { get(host, id.as_ptr()) } as *const OscairnHostAssets)
            .find(|p| !p.is_null())
    });
    // SAFETY: `assets` is non-null and points to the host's `oscairn_host_assets` table.
    match assets.and_then(|a| unsafe { (*a).library_root }) {
        Some(library_root) => MODEL_LIBRARIES
            .iter()
            .filter_map(|(id, version)| {
                let mut path = [0 as c_char; 4096];
                // SAFETY: `library_root` writes a NUL-terminated UTF-8 path up to `path.len()` bytes.
                let found = unsafe { library_root(host as *const c_void, id.as_ptr(), version.as_ptr(), path.as_mut_ptr(), path.len() as u32) };
                if !found {
                    return None;
                }
                // SAFETY: `library_root` returned true and NUL-terminated `path`.
                let root = unsafe { CStr::from_ptr(path.as_ptr()) }.to_str().ok()?;
                Some(PathBuf::from(root).join("Models"))
            })
            .collect(),
        None if assets.is_some() => Vec::new(),
        None => plugin_path
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|p| p.parent())
            .map(|d| vec![d.join("Oscairn Rotary").join("Models")])
            .unwrap_or_default(),
    }
}

/// Loads all valid `.json` models in `folders` (in folder order, sorted by filename).
/// Symlinks, invalid files, and duplicate ids are skipped with a message appended to `refused`.
/// Shipped models (matching [`SHIPPED_IDS`]) are placed first in canonical order so existing
/// saved states (indices 0-4) stay stable; user models follow in discovery order.
/// If no valid model is found, returns the single built-in fallback model.
pub fn list(folders: &[PathBuf], refused: &mut Vec<String>) -> Vec<RotaryModel> {
    let mut loaded: Vec<RotaryModel> = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut names: Vec<String> = entries.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".json")).collect();
        names.sort();
        for name in names {
            if loaded.len() >= MAX_MODELS {
                refused.push(format!("{}: more than {MAX_MODELS} rotary models; skipped", folder.join(&name).display()));
                break;
            }
            match read_in_dir(folder, &name) {
                Ok(m) if loaded.iter().any(|x| x.id == m.id) => {
                    refused.push(format!("{}: id {} is already loaded; keeping the first", folder.join(&name).display(), m.id));
                }
                Ok(m) => loaded.push(m),
                Err(e) => refused.push(e),
            }
        }
    }
    if loaded.is_empty() {
        return vec![RotaryModel::built_in()];
    }
    let mut ordered = Vec::with_capacity(loaded.len());
    for shipped in SHIPPED_IDS {
        if let Some(pos) = loaded.iter().position(|m| m.id == shipped) {
            ordered.push(loaded.remove(pos));
        }
    }
    ordered.extend(loaded);
    ordered
}

/// Reads and validates a single `.json` file strictly inside `root`.
/// Refuses path traversal, subdirectories, absolute paths, backslashes, NULs, and symlinks.
pub fn read_in_dir(root: &Path, filename: &str) -> Result<RotaryModel, String> {
    if filename.is_empty() || filename.contains('\0') || filename.contains('/') || filename.contains('\\') || !filename.ends_with(".json") {
        return Err(format!("{filename:?}: invalid model filename"));
    }
    let mut comps = Path::new(filename).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => return Err(format!("{filename:?}: path traversal or non-file name")),
    }
    let canon_root = std::fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let path = canon_root.join(filename);
    let model = read(&path)?;
    if let Ok(canon_file) = std::fs::canonicalize(&path) {
        if !canon_file.starts_with(&canon_root) {
            return Err(format!("{}: resolves outside model folder", path.display()));
        }
    }
    Ok(model)
}

/// Reads and validates the model file at `path`. Refuses symlinks, non-files, and files over [`MAX_FILE_BYTES`].
pub fn read(path: &Path) -> Result<RotaryModel, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(fail("path contains `..`".into()));
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| fail(e.to_string()))?;
    if !meta.file_type().is_file() {
        return Err(fail("not a regular file (symlinks and directories are refused)".into()));
    }
    if meta.len() > MAX_FILE_BYTES as u64 {
        return Err(fail(format!("larger than {MAX_FILE_BYTES} bytes")));
    }
    let mut text = String::new();
    std::fs::File::open(path).and_then(|f| f.take(MAX_FILE_BYTES as u64 + 1).read_to_string(&mut text)).map_err(|e| fail(e.to_string()))?;
    if text.len() > MAX_FILE_BYTES {
        return Err(fail(format!("larger than {MAX_FILE_BYTES} bytes")));
    }
    parse(&text).map_err(fail)
}

/// Parses and validates a rotary model JSON string.
pub fn parse(text: &str) -> Result<RotaryModel, String> {
    if text.len() > MAX_FILE_BYTES {
        return Err(format!("larger than {MAX_FILE_BYTES} bytes"));
    }
    let root: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let obj = root.as_object().ok_or("not a JSON object")?;
    only(obj, &FIELDS, "model")?;

    match obj.get("kind") {
        Some(Value::String(k)) if k == KIND => {}
        Some(other) => return Err(format!("kind is {other}, not \"{KIND}\": not a rotary model")),
        None => return Err(format!("no `kind`: a rotary model says \"kind\": \"{KIND}\"")),
    }
    match obj.get("version") {
        Some(v) if v.as_u64() == Some(VERSION) => {}
        Some(v) => return Err(format!("version {v}: this plugin reads version {VERSION}")),
        None => return Err("no `version`".into()),
    }

    let id = text_field(obj, "id", 128)?.ok_or("no `id`")?;
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err(format!("`id` {id:?} has a character other than A-Z, a-z, 0-9, '.', '-' and '_'"));
    }
    if id == "." || id == ".." || id.contains("..") {
        return Err(format!("`id` {id:?} must not contain '..' or be '.'"));
    }
    let name = text_field(obj, "name", 64)?.ok_or("no `name`")?;
    text_field(obj, "notes", 4096)?;

    let mut model = Model::DEFAULT;
    if let Some(x) = obj.get("horn_radius") {
        model.horn_radius = number(x, "horn_radius", 0.0, 1.0)?;
    }
    if let Some(x) = obj.get("drum_radius") {
        model.drum_radius = number(x, "drum_radius", 0.0, 1.0)?;
    }
    if let Some(x) = obj.get("horn_squarings") {
        model.horn_squarings = uint(x, "horn_squarings", 0, 4)?;
    }
    if let Some(x) = obj.get("drum_squarings") {
        model.drum_squarings = uint(x, "drum_squarings", 0, 4)?;
    }
    if let Some(x) = obj.get("cabinet_q") {
        model.cabinet_q = number(x, "cabinet_q", 0.1, 20.0)?;
    }

    let mut defaults = DEFAULT_ROTOR;
    if let Some(x) = obj.get("defaults") {
        let d = x.as_object().ok_or("`defaults` is not an object")?;
        only(d, &DEFAULT_FIELDS, "defaults")?;
        for (i, &field) in DEFAULT_FIELDS.iter().enumerate() {
            if let Some(v) = d.get(field) {
                let (min, max) = DEFAULT_RANGES[i];
                defaults[i] = number(v, &format!("defaults.{field}"), min, max)?;
            }
        }
    }

    if let Some(x) = obj.get("cabinet") {
        model.cabinet = if x.is_null() { None } else { Some(parse_cabinet(x)?) };
    }

    Ok(RotaryModel { id, name, model, defaults })
}

fn parse_cabinet(x: &Value) -> Result<Cabinet, String> {
    let c = x.as_object().ok_or("`cabinet` is neither null nor an object")?;
    only(c, &CABINET_FIELDS, "cabinet")?;
    let get = |k: &str| c.get(k).ok_or_else(|| format!("`cabinet` has no `{k}`"));
    let num = |k: &str, min: f64, max: f64| number(get(k)?, &format!("cabinet.{k}"), min, max);
    let drum_dips_arr = get("drum_dips")?.as_array().ok_or("`cabinet.drum_dips` is not an array")?;
    if drum_dips_arr.len() != 2 {
        return Err(format!("`cabinet.drum_dips` has {} entries: expected 2", drum_dips_arr.len()));
    }
    let drum_dips = [parse_dip(&drum_dips_arr[0], "cabinet.drum_dips[0]")?, parse_dip(&drum_dips_arr[1], "cabinet.drum_dips[1]")?];
    let horn_dip = parse_dip(get("horn_dip")?, "cabinet.horn_dip")?;
    let drum_mono = get("drum_mono")?.as_bool().ok_or("`cabinet.drum_mono` is not a boolean")?;
    let tone = match get("tone")?.as_str() {
        Some("studio") => VcmTone::Studio,
        Some("classic") => VcmTone::Classic,
        Some(other) => return Err(format!("`cabinet.tone` is {other:?}: \"studio\" or \"classic\"")),
        None => return Err("`cabinet.tone` is not a string".into()),
    };
    let noise_drum_rms = num("noise_drum_rms", 0.0, 4.0)?;
    let noise_horn_rms = num("noise_horn_rms", 0.0, 4.0)?;
    if noise_drum_rms > 0.0 && noise_horn_rms == 0.0 {
        return Err("`cabinet.noise_horn_rms` must be > 0 when `cabinet.noise_drum_rms` is > 0".into());
    }
    Ok(Cabinet {
        drum_lp: num("drum_lp", 0.05, 10.0)?,
        drum_lp_q: num("drum_lp_q", 0.1, 20.0)?,
        drum_lp1: num("drum_lp1", 0.05, 20.0)?,
        horn_hp: num("horn_hp", 0.05, 10.0)?,
        horn_hp_q: num("horn_hp_q", 0.1, 20.0)?,
        horn_peak_hz: num("horn_peak_hz", 20.0, 20000.0)?,
        horn_peak_q: num("horn_peak_q", 0.05, 50.0)?,
        horn_peak_db: num("horn_peak_db", -48.0, 48.0)?,
        horn_lp_hz: num("horn_lp_hz", 20.0, 20000.0)?,
        horn_lp_q: num("horn_lp_q", 0.1, 20.0)?,
        drum_gain_db: num("drum_gain_db", -48.0, 48.0)?,
        horn_gain_db: num("horn_gain_db", -48.0, 48.0)?,
        horn_am: num("horn_am", 0.0, 4.0)?,
        drum_am: num("drum_am", 0.0, 4.0)?,
        horn_up_delay_ms: num("horn_up_delay_ms", 0.0, 2000.0)?,
        horn_aim_down: num("horn_aim_down", 0.0, 10.0)?,
        drum_aim_up: num("drum_aim_up", 0.0, 10.0)?,
        drum_aim_down: num("drum_aim_down", 0.0, 10.0)?,
        drum_mono,
        drum_dips,
        horn_dip,
        horn_second_gain: num("horn_second_gain", 0.0, 4.0)?,
        horn_second_delay_ms: num("horn_second_delay_ms", 0.0, 20.0)?,
        horn_second_angle: num("horn_second_angle", -360.0, 360.0)?,
        drum_drive_ceiling: num("drum_drive_ceiling", 1e-4, 100.0)?,
        horn_drive_ceiling: num("horn_drive_ceiling", 1e-4, 100.0)?,
        drive_asymmetry: num("drive_asymmetry", 1e-4, 100.0)?,
        noise_lp_hz: num("noise_lp_hz", 20.0, 20000.0)?,
        noise_lp_q: num("noise_lp_q", 0.1, 20.0)?,
        noise_drum_rms,
        noise_horn_rms,
        tone,
        pre_drive_db: num("pre_drive_db", -48.0, 48.0)?,
        pre_drive_power: num("pre_drive_power", 0.0, 4.0)?,
        pre_drive_out_db: num("pre_drive_out_db", -48.0, 48.0)?,
        pre_drive_expand: num("pre_drive_expand", 0.0, 4.0)?,
    })
}

fn parse_dip(x: &Value, at: &str) -> Result<(f64, f64, f64), String> {
    let a = x.as_array().ok_or_else(|| format!("`{at}` is not an array"))?;
    if a.len() != 3 {
        return Err(format!("`{at}` has {} entries: expected [hz, q, db]", a.len()));
    }
    Ok((number(&a[0], &format!("{at}[0]"), 0.0, 20000.0)?, number(&a[1], &format!("{at}[1]"), 0.05, 50.0)?, number(&a[2], &format!("{at}[2]"), -48.0, 48.0)?))
}

fn text_field(obj: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, String> {
    let Some(x) = obj.get(key) else { return Ok(None) };
    let s = x.as_str().ok_or_else(|| format!("`{key}` is not a string"))?;
    if s.is_empty() || s.len() > max {
        return Err(format!("`{key}` is {} bytes: 1 to {max}", s.len()));
    }
    if s.chars().any(char::is_control) && key != "notes" {
        return Err(format!("`{key}` has a control character"));
    }
    Ok(Some(s.to_string()))
}

fn only(obj: &Map<String, Value>, allowed: &[&str], at: &str) -> Result<(), String> {
    match obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(key) => Err(format!("`{at}` has an unknown field `{key}`")),
        None => Ok(()),
    }
}

fn number(x: &Value, at: &str, min: f64, max: f64) -> Result<f64, String> {
    let n = x.as_f64().ok_or_else(|| format!("`{at}` is {x}, not a number"))?;
    if !n.is_finite() || !(min..=max).contains(&n) {
        return Err(format!("`{at}` is {n}: {min} to {max}"));
    }
    Ok(n)
}

fn uint(x: &Value, at: &str, min: u32, max: u32) -> Result<u32, String> {
    let n = x.as_u64().ok_or_else(|| format!("`{at}` is {x}, not a non-negative integer"))?;
    if n < min as u64 || n > max as u64 {
        return Err(format!("`{at}` is {n}: {min} to {max}"));
    }
    Ok(n as u32)
}
