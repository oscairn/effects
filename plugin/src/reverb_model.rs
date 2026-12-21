// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Reverb model items: type `org.oscairn.effects.reverb-model`, version 1 (RFC 0052, Mode/Model Slice 6).
//!
//! A model item is a `<name>.oreverb-model` folder holding `model.json`. In Slice 6, maker models are compiled
//! kernel bridges (`"kernel": "tank-hall-b"` etc.) validated strictly before selecting the compiled kernel in
//! `Reverb::MODELS`. Files are untrusted input: size cap, no symlinks, no unknown fields, valid type/kernel.

use crate::modes;
use crate::rotary_model::{list_host_items, HostItem};
use oscairn_plugin::clap_sys::host::clap_host;
use serde_json::{Map, Value};
use std::io::Read;
use std::path::Path;

/// The RFC 0052 item type and format every reverb model document declares.
pub const FORMAT: &str = "org.oscairn.effects.reverb-model";
/// The folder suffix of a reverb model item and the name of its document.
pub const FOLDER_SUFFIX: &str = ".oreverb-model";
pub const DOCUMENT: &str = "model.json";
/// The format version this reader accepts.
pub const VERSION: u64 = 1;
/// The largest file the reader opens (64 KiB).
pub const MAX_FILE_BYTES: usize = 1 << 16;
/// The `item-picker` element's id in `Layouts/org.oscairn.effects.reverb/layout.json`.
pub const REVERB_MODEL_PICKER_ID: &str = "model";

/// Every allowed top-level field of an RFC 0052 reverb model bridge document.
pub const FIELDS: [&str; 5] = ["format", "version", "info", "type", "kernel"];
/// Allowed members of the `info` block (standard RFC 0023/0052 fields plus optional `fits`).
const INFO_MEMBERS: [&str; 10] = ["id", "name", "description", "tags", "color", "revision", "parent", "hash", "origin", "fits"];
/// Required members of the `info` block.
const INFO_REQUIRED: [&str; 2] = ["id", "name"];

/// A validated reverb model bridge item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReverbModelItem {
    pub id: String,
    pub name: String,
    pub sha256: String,
    pub effect_type: u32,
    pub kernel: String,
    pub registry_model_id: &'static str,
}

/// Map a reverb Type display name (`"Hall"`, `"Room"`, `"Plate"`) to `TYPE_PARAM_ID` (id 2).
pub fn effect_type_from_name(name: &str) -> Option<u32> {
    match name {
        "Hall" => Some(0),
        "Room" => Some(1),
        "Plate" => Some(2),
        _ => None,
    }
}

/// Map a compiled kernel bridge name to its registered `Reverb::MODELS` `model_id`.
pub fn kernel_to_model_id(kernel: &str) -> Option<&'static str> {
    match kernel {
        "hall-a" => Some("org.oscairn.reverb.yamaha-rev-x-hall"),
        "tank-hall-b" => Some("org.oscairn.reverb.yamaha-spx-hall"),
        "tank-stage-a" => Some("org.oscairn.reverb.yamaha-spx-stage"),
        "tank-hall-c" => Some("org.oscairn.reverb.yamaha-r3-hall"),
        "monotank-hall-d" => Some("org.oscairn.reverb.yamaha-hd-hall"),
        "monotank-room-a" => Some("org.oscairn.reverb.yamaha-hd-room"),
        "monotank-plate-a" => Some("org.oscairn.reverb.yamaha-hd-plate"),
        _ => None,
    }
}

/// Read and strictly validate a reverb model `model.json` file.
pub fn read(path: &Path) -> Result<ReverbModelItem, String> {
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
    parse(text, &label)
}

/// Parse and strictly validate a reverb model JSON document.
pub fn parse(text: &str, label: &str) -> Result<ReverbModelItem, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("{label}: {e}"))?;
    let obj = value.as_object().ok_or_else(|| format!("{label}: document must be a JSON object"))?;
    check_keys(obj, &FIELDS, label, "root")?;

    let format = str_field(obj, "format", label)?;
    if format != FORMAT {
        return Err(format!("{label}: format is '{format}', expected '{FORMAT}'"));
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
    let effect_type = effect_type_from_name(type_name).ok_or_else(|| format!("{label}: unknown reverb type '{type_name}'"))?;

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
    let registry_model_id = kernel_to_model_id(kernel).ok_or_else(|| format!("{label}: unknown compiled reverb kernel '{kernel}'"))?;
    let entry =
        modes::model_by_id("org.oscairn.effects.reverb", registry_model_id).ok_or_else(|| format!("{label}: kernel '{kernel}' has no registered model"))?;
    if entry.effect_type != effect_type {
        return Err(format!("{label}: kernel '{kernel}' belongs to effect type {}, not '{type_name}' ({effect_type})", entry.effect_type));
    }

    Ok(ReverbModelItem { id: id.to_owned(), name: name.to_owned(), sha256: String::new(), effect_type, kernel: kernel.to_owned(), registry_model_id })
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

/// Resolution result for a reverb model item against a host's `oscairn.assets/draft-5` listing.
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

fn try_load_host_item(item: &HostItem, refused: &mut Vec<String>) -> Option<ReverbModelItem> {
    match read(Path::new(&item.path)) {
        Ok(mut m) => {
            if m.id != item.id {
                refused.push(format!("{}: id is {}, expected {}", item.path, m.id, item.id));
                return None;
            }
            m.sha256 = item.sha256.clone();
            Some(m)
        }
        Err(e) => {
            refused.push(e);
            None
        }
    }
}

/// Resolve a saved reverb model `(wanted_id, wanted_sha256)` via `oscairn.assets/draft-5` (RFC 0052).
pub(crate) fn resolve_host_item(host: *const clap_host, wanted_id: &str, wanted_sha256: &str, refused: &mut Vec<String>) -> HostResolution {
    let Some(items) = list_host_items(host, FORMAT, VERSION as u32) else {
        return HostResolution::NoDraft5;
    };
    let has_sha = !wanted_sha256.is_empty();
    // Step 1: exact (id, sha256) match.
    if has_sha {
        for item in items.iter().filter(|i| i.id == wanted_id && i.sha256 == wanted_sha256) {
            if let Some(m) = try_load_host_item(item, refused) {
                return HostResolution::Found { registry_model_id: m.registry_model_id, sha256: m.sha256, changed: false };
            }
        }
        // Step 2: exact sha256 match (same content under another id).
        for item in items.iter().filter(|i| i.sha256 == wanted_sha256) {
            if let Some(m) = try_load_host_item(item, refused) {
                return HostResolution::Found { registry_model_id: m.registry_model_id, sha256: m.sha256, changed: false };
            }
        }
    }
    // Step 3: id match (report if sha256 changed).
    for item in items.iter().filter(|i| i.id == wanted_id) {
        if let Some(m) = try_load_host_item(item, refused) {
            let changed = has_sha && item.sha256 != wanted_sha256;
            return HostResolution::Found { registry_model_id: m.registry_model_id, sha256: m.sha256, changed };
        }
    }
    // Step 4: not installed.
    HostResolution::Missing
}
