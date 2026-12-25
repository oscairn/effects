// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary model items: type `org.oscairn.effects.rotary-model`, version 1 (RFC 0052, oscairn/effects#15).
//!
//! A model item is a `<name>.orotary-model` folder holding `model.json` (`docs/rotary-model.schema.json`,
//! `docs/rotary.md`, `docs/models.md`); legacy flat `.json` files of kind `org.oscairn.rotary/model` are also
//! accepted by the reader. Files are untrusted input: the reader checks size, format/kind, version, every field's
//! type, finiteness, range and array length, and refuses unknown fields and symlinks before anything reaches
//! `oscairn-effects-dsp`.

use oscairn_effects_dsp::rotary::{Cabinet, Enclosure, Laws, Model};
use oscairn_plugin::clap_sys::host::clap_host;
use serde_json::{Map, Value};
use std::ffi::{c_char, c_void, CStr};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The RFC 0052 item type and format every rotary model document declares.
pub const FORMAT: &str = "org.oscairn.effects.rotary-model";
/// The folder suffix of a rotary model item and the name of its document.
pub const FOLDER_SUFFIX: &str = ".orotary-model";
pub const DOCUMENT: &str = "model.json";
/// The legacy flat-file kind accepted for backward compatibility.
pub const KIND: &str = "org.oscairn.rotary/model";
/// The format version this reader accepts.
pub const VERSION: u64 = 1;
/// The largest file the reader opens (64 KiB).
pub const MAX_FILE_BYTES: usize = 1 << 16;
/// The maximum number of models an instance lists.
pub const MAX_MODELS: usize = 256;

/// The built-in Neutral model's id and name: always the first model, the default, and what a saved state naming a
/// model that is not installed loads with.
pub const BUILT_IN_ID: &str = "org.oscairn.rotary.neutral";
pub const BUILT_IN_NAME: &str = "Neutral";
/// Ids Neutral has had: the built-in "Default" and the setBfree file it replaced (same geometry and defaults).
const NEUTRAL_ALIASES: [&str; 2] = ["org.oscairn.rotary.default", "org.oscairn.rotary.setbfree"];

/// The id a saved state's model id names now.
pub fn canonical_id(id: &str) -> &str {
    if NEUTRAL_ALIASES.contains(&id) {
        BUILT_IN_ID
    } else {
        id
    }
}

/// Neutral's rotor and crossover defaults (ids 5-13): the speeds and times of Herrera, Hanson and Abel (AES 127th
/// Convention, 2009) as setBfree uses them, and 800 Hz.
pub const DEFAULT_ROTOR: [f64; 9] = [0.672, 7.056, 0.161, 0.321, 0.6, 5.955, 4.127, 1.371, 800.0];

/// Canonical order of the seven shipped models so existing saved states (indices 0-4) stay stable.
pub const SHIPPED_IDS: [&str; 7] = [
    BUILT_IN_ID,
    "org.oscairn.rotary.custom",
    "org.oscairn.rotary.yamaha-vcm-studio",
    "org.oscairn.rotary.yamaha-vcm-classic",
    "org.oscairn.rotary.yamaha-vcm-overdrive",
    "org.oscairn.rotary.yamaha-rotary-speaker-1",
    "org.oscairn.rotary.yamaha-rotary-speaker-2",
];

/// Every allowed top-level field of an RFC 0052 rotary model item document.
pub const FIELDS: [&str; 11] =
    ["format", "version", "info", "horn_radius", "drum_radius", "horn_squarings", "drum_squarings", "cabinet_q", "defaults", "cabinet", "enclosure"];

/// Every allowed top-level field of a legacy flat rotary model file (`kind: "org.oscairn.rotary/model"`).
const LEGACY_FIELDS: [&str; 12] =
    ["kind", "version", "id", "name", "notes", "horn_radius", "drum_radius", "horn_squarings", "drum_squarings", "cabinet_q", "defaults", "cabinet"];

/// Required members of an RFC 0052 document's `info` block.
const INFO_MEMBERS: [&str; 9] = ["id", "name", "description", "tags", "color", "revision", "parent", "hash", "origin"];

/// Every allowed field of `defaults` (in the order of parameter ids 5-13).
pub const DEFAULT_FIELDS: [&str; 9] = ["horn_slow", "horn_fast", "horn_accel", "horn_brake", "drum_slow", "drum_fast", "drum_accel", "drum_brake", "crossover"];

/// Parameter ranges for `defaults` (matching `OscairnRotary::PARAMS` ids 5-13).
const DEFAULT_RANGES: [(f64, f64); 9] =
    [(0.2, 4.0), (2.0, 14.0), (0.05, 40.0), (0.05, 40.0), (0.1, 2.0), (0.5, 13.0), (0.05, 40.0), (0.05, 40.0), (200.0, 2000.0)];

/// Every allowed (and required) field of `cabinet`.
pub const CABINET_FIELDS: [&str; 37] = [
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
    "laws",
    "pre_drive_db",
    "pre_drive_power",
    "pre_drive_out_db",
    "pre_drive_expand",
];

/// The fields of `cabinet` an older file may leave out: `tone` (a name, "studio" or "classic", still accepted and
/// ignored since the tone law is data) and `laws`.
pub const CABINET_OPTIONAL: [&str; 2] = ["tone", "laws"];

/// Every field of `enclosure`, all required.
pub const ENCLOSURE_FIELDS: [&str; 23] = [
    "horn_lp",
    "horn_bp",
    "horn_hp",
    "horn_cut_hz",
    "drum_peaks",
    "drum_lps",
    "drum_cut_hz",
    "horn_delay_ms",
    "horn_sweep_ms",
    "drum_delay_ms",
    "drum_sweep_ms",
    "horn_feedback",
    "drum_feedback",
    "horn_reflection",
    "drum_reflection",
    "drum_gain",
    "horn_am",
    "drum_am",
    "cross",
    "spread",
    "low_db",
    "high_db",
    "tone_db",
];

/// Every allowed field of `cabinet.laws` (all optional: what a file leaves out is [`Laws::NEUTRAL`]'s).
pub const LAWS_FIELDS: [&str; 12] = [
    "tone_high_hz",
    "tone_high_db",
    "tone_low_hz",
    "tone_low_db",
    "tone_table",
    "tone_whole_steps",
    "drive_in_db",
    "drive_out_db",
    "drive_even",
    "horn_up_rate",
    "horn_up_damping",
    "horn_up_kick",
];

/// `oscairn_item_t` of `assets.h` (RFC 0052).
#[repr(C)]
pub struct OscairnItem {
    pub type_: [c_char; 129],
    pub id: [c_char; 65],
    pub name: [c_char; 257],
    pub sha256: [c_char; 65],
    pub library: [c_char; 65],
    pub path: [c_char; 1024],
    pub version: u32,
}

/// Oscairn's host assets extension, `oscairn.assets/draft-5` (RFC 0052).
/// Matches `oscairn_host_assets_t` of `assets.h`: drafts 1..=4 (`resolve`, `library_root`, `create`,
/// `resolve_sample`) followed by draft 5 (`item_count`, `item_get`).
#[repr(C)]
struct OscairnHostAssetsDraft5 {
    resolve: *const c_void,
    library_root: Option<unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut c_char, u32) -> bool>,
    create: *const c_void,
    resolve_sample: *const c_void,
    item_count: Option<unsafe extern "C" fn(*const clap_host, *const c_char, u32) -> u32>,
    item_get: Option<unsafe extern "C" fn(*const clap_host, u32, *mut OscairnItem) -> bool>,
}

const _: () = {
    assert!(std::mem::size_of::<OscairnItem>() == std::mem::size_of::<oscairn_plugin::sys::oscairn_item>());
    assert!(std::mem::offset_of!(OscairnItem, version) == std::mem::offset_of!(oscairn_plugin::sys::oscairn_item, version));
    assert!(std::mem::size_of::<OscairnHostAssetsDraft5>() == std::mem::size_of::<oscairn_plugin::sys::oscairn_host_assets>());
    assert!(std::mem::offset_of!(OscairnHostAssetsDraft5, item_count) == std::mem::offset_of!(oscairn_plugin::sys::oscairn_host_assets, item_count));
    assert!(std::mem::offset_of!(OscairnHostAssetsDraft5, item_get) == std::mem::offset_of!(oscairn_plugin::sys::oscairn_host_assets, item_get));
};

/// Oscairn's host assets extension (prefix shared by drafts 2 to 4).
#[repr(C)]
struct OscairnHostAssets {
    resolve: *const c_void,
    library_root: Option<unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut c_char, u32) -> bool>,
}

pub const OSCAIRN_EXT_ASSETS_DRAFT_5: &CStr = c"oscairn.assets/draft-5";
const OSCAIRN_ITEMS_MAX: u32 = 1024;
const OSCAIRN_EXT_ASSETS: [&CStr; 3] = [c"oscairn.assets/draft-4", c"oscairn.assets/draft-3", c"oscairn.assets/draft-2"];
/// Asset libraries consulted in order on hosts without draft-5 `item_count`/`item_get`.
const MODEL_LIBRARIES: [(&CStr, &CStr, &str); 3] = [
    (c"org.oscairn.rotary.models", c"1.0.0", "Models"),
    (c"org.oscairn.rotary.models-yamaha", c"1.0.0", MAKER_FOLDER),
    (c"org.oscairn.rotary.user-models", c"", "Models"),
];
/// The folder of the Yamaha models beside `Models` (and in their library): installing or removing it adds or
/// removes them.
pub const MAKER_FOLDER: &str = "Models-Yamaha";

/// Decode a NUL-terminated fixed-size C buffer from `OscairnItem` as UTF-8.
pub fn item_text(buf: &[c_char]) -> Option<String> {
    let end = buf.iter().position(|&c| c == 0)?;
    let bytes: Vec<u8> = buf[..end].iter().map(|&c| c.to_ne_bytes()[0]).collect();
    String::from_utf8(bytes).ok()
}

/// A validated rotary model ready to hand to `oscairn-effects-dsp`.
#[derive(Clone, Debug, PartialEq)]
pub struct RotaryModel {
    pub id: String,
    pub name: String,
    /// Content hash reported by the host (`oscairn.assets/draft-5` or `set_item`), or empty when listed locally.
    pub sha256: String,
    pub model: Model,
    pub defaults: [f64; 9],
}

impl RotaryModel {
    /// The built-in Neutral model: a generic Leslie with setBfree's geometry (horn 19.2 cm, drum 22.0 cm, from
    /// `b_whirl/whirl.c`) and the AES speeds above, and no measured cabinet.
    pub fn built_in() -> Self {
        Self { id: BUILT_IN_ID.into(), name: BUILT_IN_NAME.into(), sha256: String::new(), model: Model::DEFAULT, defaults: DEFAULT_ROTOR }
    }
}

/// Lists models from `oscairn.assets/draft-5` (`item_count`/`item_get` for `org.oscairn.effects.rotary-model`),
/// or falls back to `model_folders` (`oscairn.assets/draft-2..4` `library_root` or filesystem beside the plugin).
pub(crate) fn discover_models(host: *const clap_host, plugin_path: Option<&Path>, refused: &mut Vec<String>) -> Vec<RotaryModel> {
    if let Some(items) = host_items(host, refused) {
        return items;
    }
    let folders = model_folders(host, plugin_path);
    list(&folders, refused)
}

/// A raw item entry returned by `oscairn.assets/draft-5` (`item_count`/`item_get`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostItem {
    pub id: String,
    pub sha256: String,
    pub path: String,
    pub version: u32,
}

/// Lists installed items of `format` (up to `max_version`) via `oscairn.assets/draft-5`.
/// Returns `None` when the host does not offer `oscairn.assets/draft-5`.
pub(crate) fn list_host_items(host: *const clap_host, format: &str, max_version: u32) -> Option<Vec<HostItem>> {
    // SAFETY: `host` is the host pointer passed to `create_plugin`, or null in standalone unit tests.
    let get = unsafe { host.as_ref() }.and_then(|h| h.get_extension)?;
    // SAFETY: querying `oscairn.assets/draft-5` on the main thread.
    let assets = unsafe { get(host, OSCAIRN_EXT_ASSETS_DRAFT_5.as_ptr()) } as *const OscairnHostAssetsDraft5;
    // SAFETY: `assets` is valid when non-null.
    let assets = unsafe { assets.as_ref() }?;
    let (item_count, item_get) = (assets.item_count?, assets.item_get?);
    let ty = std::ffi::CString::new(format).ok()?;
    // SAFETY: calling host's `item_count` on the main thread with a NUL-terminated type id.
    let count = unsafe { item_count(host, ty.as_ptr(), max_version) }.min(OSCAIRN_ITEMS_MAX);
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        // SAFETY: `OscairnItem` is plain C data; zero-initializing ensures NUL termination.
        let mut item: OscairnItem = unsafe { std::mem::zeroed() };
        // SAFETY: calling host's `item_get` on the main thread.
        if !unsafe { item_get(host, index, &mut item) } {
            break;
        }
        let (Some(id), Some(path), Some(sha256)) = (item_text(&item.id), item_text(&item.path), item_text(&item.sha256)) else {
            continue;
        };
        if id.is_empty() || path.is_empty() {
            continue;
        }
        out.push(HostItem { id, sha256, path, version: item.version });
    }
    Some(out)
}

/// Lists rotary model items via `oscairn.assets/draft-5`; returns `None` when the host does not offer draft 5.
fn host_items(host: *const clap_host, refused: &mut Vec<String>) -> Option<Vec<RotaryModel>> {
    let items = list_host_items(host, FORMAT, VERSION as u32)?;
    let mut loaded: Vec<RotaryModel> = vec![RotaryModel::built_in()];
    for item in items {
        if loaded.len() >= MAX_MODELS {
            refused.push(format!("more than {MAX_MODELS} rotary models; skipped remaining host items"));
            break;
        }
        if canonical_id(&item.id) == BUILT_IN_ID {
            continue;
        }
        match read(Path::new(&item.path)) {
            Ok(mut m) => {
                if m.id != item.id {
                    refused.push(format!("{}: id is {}, expected {}", item.path, m.id, item.id));
                    continue;
                }
                if loaded.iter().any(|x| x.id == m.id) {
                    refused.push(format!("{}: id {} is already loaded; keeping the first", item.path, m.id));
                    continue;
                }
                m.sha256 = item.sha256;
                loaded.push(m);
            }
            Err(e) => refused.push(e),
        }
    }
    Some(order_models(loaded))
}

fn order_models(mut loaded: Vec<RotaryModel>) -> Vec<RotaryModel> {
    let mut ordered = Vec::with_capacity(loaded.len());
    for shipped in SHIPPED_IDS {
        if let Some(pos) = loaded.iter().position(|m| m.id == shipped) {
            ordered.push(loaded.remove(pos));
        }
    }
    ordered.extend(loaded);
    ordered
}

/// Discovers model folders from `oscairn.assets` (drafts 2-4 `library_root`),
/// or `<plugin_dir>/Oscairn Rotary/{Items/org.oscairn.effects.rotary-model,Models,Models-Yamaha}` when the host does not offer `oscairn.assets`.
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
            .filter_map(|(id, version, folder)| {
                let mut path = [0 as c_char; 4096];
                // SAFETY: `library_root` writes a NUL-terminated UTF-8 path up to `path.len()` bytes.
                let found = unsafe { library_root(host as *const c_void, id.as_ptr(), version.as_ptr(), path.as_mut_ptr(), path.len() as u32) };
                if !found {
                    return None;
                }
                // SAFETY: `library_root` returned true and NUL-terminated `path`.
                let root = unsafe { CStr::from_ptr(path.as_ptr()) }.to_str().ok()?;
                Some(PathBuf::from(root).join(folder))
            })
            .collect(),
        None if assets.is_some() => Vec::new(),
        None => plugin_path
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|p| p.parent())
            .map(|d| ["Items/org.oscairn.effects.rotary-model", "Models", MAKER_FOLDER].map(|f| d.join("Oscairn Rotary").join(f)).to_vec())
            .unwrap_or_default(),
    }
}

/// Loads all valid rotary models in `folders` (in folder order, sorted by entry name): RFC 0052 item folders
/// `<name>.orotary-model/model.json` and legacy flat `.json` files.
/// Symlinks, invalid files, and duplicate ids are skipped with a message appended to `refused`.
/// Neutral is built in and always first; shipped models (matching [`SHIPPED_IDS`]) follow in canonical order so
/// existing saved states (indices 0-4) stay stable, then user models in discovery order. A folder that is not
/// installed adds nothing.
pub fn list(folders: &[PathBuf], refused: &mut Vec<String>) -> Vec<RotaryModel> {
    let mut loaded: Vec<RotaryModel> = vec![RotaryModel::built_in()];
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(FOLDER_SUFFIX) || n.ends_with(".json"))
            .collect();
        names.sort();
        for name in names {
            if loaded.len() >= MAX_MODELS {
                refused.push(format!("{}: more than {MAX_MODELS} rotary models; skipped", folder.join(&name).display()));
                break;
            }
            let res = if name.ends_with(FOLDER_SUFFIX) { read_item_in_dir(folder, &name) } else { read_in_dir(folder, &name) };
            match res {
                Ok(m) if loaded.iter().any(|x| x.id == m.id) => {
                    refused.push(format!("{}: id {} is already loaded; keeping the first", folder.join(&name).display(), m.id));
                }
                Ok(m) => loaded.push(m),
                Err(e) => refused.push(e),
            }
        }
    }
    order_models(loaded)
}

/// Reads and validates an RFC 0052 item folder `<folder>/<dirname>/model.json` strictly inside `root`.
pub fn read_item_in_dir(root: &Path, dirname: &str) -> Result<RotaryModel, String> {
    if dirname.is_empty()
        || dirname.contains('\0')
        || dirname.contains('/')
        || dirname.contains('\\')
        || !dirname.ends_with(FOLDER_SUFFIX)
        || dirname.len() <= FOLDER_SUFFIX.len()
    {
        return Err(format!("{dirname:?}: invalid rotary model folder name"));
    }
    let mut comps = Path::new(dirname).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => return Err(format!("{dirname:?}: path traversal or non-folder name")),
    }
    let canon_root = std::fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let item_dir = canon_root.join(dirname);
    let dir_meta = std::fs::symlink_metadata(&item_dir).map_err(|e| format!("{}: {e}", item_dir.display()))?;
    if !dir_meta.file_type().is_dir() {
        return Err(format!("{}: not a directory (symlinks are refused)", item_dir.display()));
    }
    let doc = item_dir.join(DOCUMENT);
    let model = read(&doc)?;
    if let Ok(canon_file) = std::fs::canonicalize(&doc) {
        if !canon_file.starts_with(&canon_root) {
            return Err(format!("{}: resolves outside model folder", doc.display()));
        }
    }
    Ok(model)
}

/// The index of the model a saved state names, or the notice to report when it is not installed (the caller then
/// loads Neutral, index 0).
pub fn find(models: &[RotaryModel], id: &str) -> Result<usize, String> {
    let want = canonical_id(id);
    models.iter().position(|m| m.id == want).ok_or_else(|| format!("rotary model {id} is not installed: loaded with {}", models[0].name))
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

    let (id, name) = if obj.contains_key("format") {
        only(obj, &FIELDS, "model")?;
        match obj.get("format") {
            Some(Value::String(f)) if f == FORMAT => {}
            Some(other) => return Err(format!("format is {other}, not \"{FORMAT}\": not a rotary model")),
            None => unreachable!(),
        }
        match obj.get("version") {
            Some(v) if v.as_u64() == Some(VERSION) => {}
            Some(v) => return Err(format!("version {v}: this plugin reads version {VERSION}")),
            None => return Err("no `version`".into()),
        }
        let info = obj.get("info").and_then(Value::as_object).ok_or("no `info` object")?;
        only(info, &INFO_MEMBERS, "info")?;
        for &m in &INFO_MEMBERS {
            if !info.contains_key(m) {
                return Err(format!("`info` has no `{m}`"));
            }
        }
        let id = text_field(info, "id", 128)?.ok_or("no `info.id`")?;
        let name = text_field(info, "name", 64)?.ok_or("no `info.name`")?;
        if let Some(desc) = info.get("description").and_then(Value::as_str) {
            if desc.len() > 4096 {
                return Err(format!("`info.description` is {} bytes: at most 4096", desc.len()));
            }
        } else {
            return Err("`info.description` is not a string".into());
        }
        if !info.get("tags").is_some_and(Value::is_array) {
            return Err("`info.tags` is not an array".into());
        }
        for key in ["color", "revision", "parent", "hash"] {
            if !info.get(key).is_some_and(Value::is_string) {
                return Err(format!("`info.{key}` is not a string"));
            }
        }
        if !info.get("origin").is_some_and(|v| v.is_null() || v.is_object()) {
            return Err("`info.origin` is neither null nor an object".into());
        }
        (id, name)
    } else {
        only(obj, &LEGACY_FIELDS, "model")?;
        match obj.get("kind") {
            Some(Value::String(k)) if k == KIND => {}
            Some(other) => return Err(format!("kind is {other}, not \"{KIND}\": not a rotary model")),
            None => return Err(format!("no `format` or `kind`: a rotary model says \"format\": \"{FORMAT}\"")),
        }
        match obj.get("version") {
            Some(v) if v.as_u64() == Some(VERSION) => {}
            Some(v) => return Err(format!("version {v}: this plugin reads version {VERSION}")),
            None => return Err("no `version`".into()),
        }
        let id = text_field(obj, "id", 128)?.ok_or("no `id`")?;
        let name = text_field(obj, "name", 64)?.ok_or("no `name`")?;
        text_field(obj, "notes", 4096)?;
        (id, name)
    };

    if !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err(format!("`id` {id:?} has a character other than A-Z, a-z, 0-9, '.', '-' and '_'"));
    }
    if id == "." || id == ".." || id.contains("..") {
        return Err(format!("`id` {id:?} must not contain '..' or be '.'"));
    }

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
    if let Some(x) = obj.get("enclosure").filter(|x| !x.is_null()) {
        if model.cabinet.is_some() {
            return Err("a model has a `cabinet` or an `enclosure`, not both".into());
        }
        model.enclosure = Some(parse_enclosure(x)?);
    }

    Ok(RotaryModel { id, name, sha256: String::new(), model, defaults })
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
    if let Some(t) = c.get("tone") {
        match t.as_str() {
            Some("studio" | "classic") => {}
            Some(other) => return Err(format!("`cabinet.tone` is {other:?}: \"studio\" or \"classic\"")),
            None => return Err("`cabinet.tone` is not a string".into()),
        }
    }
    let laws = match c.get("laws") {
        Some(x) => parse_laws(x)?,
        None => Laws::NEUTRAL,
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
        laws,
        pre_drive_db: num("pre_drive_db", -48.0, 48.0)?,
        pre_drive_power: num("pre_drive_power", 0.0, 4.0)?,
        pre_drive_out_db: num("pre_drive_out_db", -48.0, 48.0)?,
        pre_drive_expand: num("pre_drive_expand", 0.0, 4.0)?,
    })
}

fn parse_enclosure(x: &Value) -> Result<Enclosure, String> {
    let e = x.as_object().ok_or("`enclosure` is neither null nor an object")?;
    only(e, &ENCLOSURE_FIELDS, "enclosure")?;
    let get = |k: &str| e.get(k).ok_or_else(|| format!("`enclosure` has no `{k}`"));
    let num = |k: &str, min: f64, max: f64| number(get(k)?, &format!("enclosure.{k}"), min, max);
    let pair = |x: &Value, k: &str, (a, b): (f64, f64), (c, d): (f64, f64)| match x.as_array().map(Vec::as_slice) {
        Some([x, y]) => Ok((number(x, &format!("enclosure.{k}[0]"), a, b)?, number(y, &format!("enclosure.{k}[1]"), c, d)?)),
        _ => Err(format!("`enclosure.{k}` is not an array of 2 numbers")),
    };
    let (hz, q) = ((20.0, 20000.0), (0.05, 50.0));
    let filter = |k: &str| pair(get(k)?, k, hz, q);
    let two = |k: &str| match get(k)?.as_array().map(Vec::as_slice) {
        Some([x, y]) => Ok((x, y)),
        _ => Err(format!("`enclosure.{k}` is not an array of 2 filters")),
    };
    let (peaks, lps) = (two("drum_peaks")?, two("drum_lps")?);
    let drum_peaks = [parse_dip(peaks.0, "enclosure.drum_peaks[0]")?, parse_dip(peaks.1, "enclosure.drum_peaks[1]")?];
    if drum_peaks.iter().any(|p| p.0 < hz.0) {
        return Err("`enclosure.drum_peaks` has a peak under 20 Hz".into());
    }
    let angles = get("spread")?.as_array().filter(|a| a.len() == 11).ok_or("`enclosure.spread` is not an array of 11 numbers")?;
    let mut spread = [0.0; 11];
    for (i, (into, x)) in spread.iter_mut().zip(angles).enumerate() {
        *into = number(x, &format!("enclosure.spread[{i}]"), 0.0, 180.0)?;
    }
    if spread[0] != 0.0 || spread.windows(2).any(|w| w[0] >= w[1]) {
        return Err("`enclosure.spread` does not rise from 0".into());
    }
    Ok(Enclosure {
        horn_lp: filter("horn_lp")?,
        horn_bp: filter("horn_bp")?,
        horn_hp: filter("horn_hp")?,
        horn_cut_hz: num("horn_cut_hz", 1.0, 2000.0)?,
        drum_peaks,
        drum_lps: [pair(lps.0, "drum_lps[0]", hz, q)?, pair(lps.1, "drum_lps[1]", hz, q)?],
        drum_cut_hz: num("drum_cut_hz", 1.0, 2000.0)?,
        horn_delay_ms: num("horn_delay_ms", 0.0, 5.0)?,
        horn_sweep_ms: num("horn_sweep_ms", 0.0, 5.0)?,
        drum_delay_ms: num("drum_delay_ms", 0.0, 5.0)?,
        drum_sweep_ms: num("drum_sweep_ms", 0.0, 5.0)?,
        // Under 1, so what goes round dies away.
        horn_feedback: num("horn_feedback", -0.9, 0.9)?,
        drum_feedback: num("drum_feedback", -0.9, 0.9)?,
        horn_reflection: pair(get("horn_reflection")?, "horn_reflection", (0.0, 5.0), (-2.0, 2.0))?,
        drum_reflection: pair(get("drum_reflection")?, "drum_reflection", (0.0, 5.0), (-2.0, 2.0))?,
        drum_gain: num("drum_gain", 0.0, 4.0)?,
        horn_am: pair(get("horn_am")?, "horn_am", (0.0, 4.0), (0.0, 4.0))?,
        drum_am: pair(get("drum_am")?, "drum_am", (0.0, 4.0), (0.0, 4.0))?,
        cross: num("cross", 0.0, 1.0)?,
        spread,
        low_db: num("low_db", -15.0, 15.0)?,
        high_db: num("high_db", -15.0, 15.0)?,
        tone_db: num("tone_db", 0.0, 15.0)?,
    })
}

fn parse_laws(x: &Value) -> Result<Laws, String> {
    let l = x.as_object().ok_or("`cabinet.laws` is not an object")?;
    only(l, &LAWS_FIELDS, "cabinet.laws")?;
    let mut laws = Laws::NEUTRAL;
    let num = |k: &str, min: f64, max: f64, into: &mut f64| -> Result<(), String> {
        if let Some(v) = l.get(k) {
            *into = number(v, &format!("cabinet.laws.{k}"), min, max)?;
        }
        Ok(())
    };
    num("tone_high_hz", 20.0, 20000.0, &mut laws.tone_high_hz)?;
    num("tone_high_db", -4.0, 4.0, &mut laws.tone_high_db)?;
    num("tone_low_hz", 20.0, 20000.0, &mut laws.tone_low_hz)?;
    num("tone_low_db", -4.0, 4.0, &mut laws.tone_low_db)?;
    num("horn_up_rate", 0.01, 10.0, &mut laws.horn_up_rate)?;
    num("horn_up_damping", 0.0, 5.0, &mut laws.horn_up_damping)?;
    num("horn_up_kick", 0.0, 5.0, &mut laws.horn_up_kick)?;
    if let Some(v) = l.get("tone_whole_steps") {
        laws.tone_whole_steps = v.as_bool().ok_or("`cabinet.laws.tone_whole_steps` is not a boolean")?;
    }
    if let Some(v) = l.get("tone_table") {
        let rows = v.as_array().filter(|r| r.len() == 5).ok_or("`cabinet.laws.tone_table` is not an array of 5 rows")?;
        for (i, row) in rows.iter().enumerate() {
            let row = row.as_array().filter(|r| r.len() == 4).ok_or_else(|| format!("`cabinet.laws.tone_table[{i}]` is not an array of 4 numbers"))?;
            for (j, cell) in row.iter().enumerate() {
                // Columns: drum gain and horn gain (powers of ten), high and low shelf steps over 64.
                let (min, max) = if j < 2 { (-4.0, 4.0) } else { (-128.0, 128.0) };
                laws.tone_table[i][j] = number(cell, &format!("cabinet.laws.tone_table[{i}][{j}]"), min, max)?;
            }
        }
    }
    for (key, min, max, into) in [
        ("drive_in_db", -48.0, 48.0, &mut laws.drive_in_db),
        ("drive_out_db", -48.0, 48.0, &mut laws.drive_out_db),
        ("drive_even", -1.0, 1.0, &mut laws.drive_even),
    ] {
        if let Some(v) = l.get(key) {
            let a = v.as_array().filter(|a| a.len() == 11).ok_or_else(|| format!("`cabinet.laws.{key}` is not an array of 11 numbers"))?;
            for (i, cell) in a.iter().enumerate() {
                into[i] = number(cell, &format!("cabinet.laws.{key}[{i}]"), min, max)?;
            }
        }
    }
    Ok(laws)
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
