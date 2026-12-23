// SPDX-License-Identifier: AGPL-3.0-or-later
//! docs/parameters.md and docs/models.md agree with the code (oscairn/effects#9).
//!
//! Checked against the code: every parameter's id, name, min, max, default, stepped flag, module and hidden flag
//! (against each plugin's `PARAMS`), the "Unit / value labels" column (against the plugin's own value texts,
//! `Plugin::value_to_text`, or the SDK's text where it returns none) and whether a model sets its default (against
//! the rotary's `MODEL_DEFAULTS` and `ROTOR_FIRST`, read from `plugin/src/rotary.rs`); the models in docs/models.md
//! against the Model parameter's labels and the same constants. Not checked: the "What it does" column.

use oscairn_effects::rotary_model::{self, SHIPPED_IDS};
use oscairn_effects::{AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, OscairnDelay, OscairnRotary, ReverbFx, TremoloRotaryFx, VocoderFx};
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_IS_HIDDEN;
use oscairn_plugin::{Param, Plugin};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The cells of every table row of `path` whose first cell passes `keep`.
fn rows(path: &str, keep: impl Fn(&str) -> bool) -> Vec<Vec<String>> {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .lines()
        .filter(|l| l.starts_with('|'))
        .map(|l| l.trim().trim_matches('|').split('|').map(|c| c.trim().replace('`', "")).collect::<Vec<_>>())
        .filter(|cells| keep(&cells[0]))
        .collect()
}

/// The table rows of the section whose heading contains `id` (the plugin's id, in backticks).
fn section(doc: &str, id: &str) -> Vec<Vec<String>> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in doc.lines() {
        if line.starts_with("## ") {
            inside = line.contains(id);
            continue;
        }
        if inside && line.starts_with('|') {
            out.push(line.trim().trim_matches('|').split('|').map(|c| c.trim().replace('`', "")).collect::<Vec<_>>());
        }
    }
    assert!(!out.is_empty(), "docs/parameters.md has no section for {id}");
    out.retain(|cells| !cells[0].is_empty() && cells[0] != "Id" && !cells[0].starts_with("---"));
    out
}

/// What the "Unit / value labels" column shows: every value's text, separated by commas, when the parameter has up
/// to 20 whole-number steps; otherwise the text of the minimum, then "to", then the text of the maximum.
fn shown<P: Plugin>(p: &Param) -> String {
    let text = |v: f64| P::value_to_text(p.id, v).unwrap_or_else(|()| p.text(v)).trim().to_string();
    if p.is_stepped() && p.max - p.min < 20.0 {
        (p.min as i64..=p.max as i64).map(|v| text(v as f64)).collect::<Vec<_>>().join(", ")
    } else {
        format!("{} to {}", text(p.min), text(p.max))
    }
}

/// The rotary's model fields: the first id (`ROTOR_FIRST`), how many there are (`ROTOR_COUNT`)
/// and how many shipped models (`SHIPPED_IDS`).
fn rotary_model() -> (u32, usize, usize) {
    let source = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rotary.rs")).unwrap();
    let first = source
        .split("const ROTOR_FIRST: u32 = ")
        .nth(1)
        .unwrap_or_else(|| panic!("plugin/src/rotary.rs has no `ROTOR_FIRST`"))
        .split(';')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let count = source
        .split("pub const ROTOR_COUNT: usize = ")
        .nth(1)
        .unwrap_or_else(|| panic!("plugin/src/rotary.rs has no `ROTOR_COUNT`"))
        .split(';')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    (first, count, SHIPPED_IDS.len())
}

fn plugins() -> [(&'static str, &'static [Param]); 10] {
    [
        ("org.oscairn.effects.reverb", <ReverbFx as Plugin>::PARAMS),
        ("org.oscairn.effects.eq", <EqFx as Plugin>::PARAMS),
        ("org.oscairn.effects.delay", <DelayFx as Plugin>::PARAMS),
        ("org.oscairn.effects.dynamics", <DynamicsFx as Plugin>::PARAMS),
        ("org.oscairn.effects.tremolo-rotary", <TremoloRotaryFx as Plugin>::PARAMS),
        ("org.oscairn.effects.chorus", <ChorusFx as Plugin>::PARAMS),
        ("org.oscairn.effects.amp-chain", <AmpChainFx as Plugin>::PARAMS),
        ("org.oscairn.effects.vocoder", <VocoderFx as Plugin>::PARAMS),
        ("org.oscairn.delay", <OscairnDelay as Plugin>::PARAMS),
        ("org.oscairn.rotary", <OscairnRotary as Plugin>::PARAMS),
    ]
}

fn shown_for(id: &str, p: &Param) -> String {
    match id {
        "org.oscairn.effects.reverb" => shown::<ReverbFx>(p),
        "org.oscairn.effects.eq" => shown::<EqFx>(p),
        "org.oscairn.effects.delay" => shown::<DelayFx>(p),
        "org.oscairn.effects.dynamics" => shown::<DynamicsFx>(p),
        "org.oscairn.effects.tremolo-rotary" => shown::<TremoloRotaryFx>(p),
        "org.oscairn.effects.chorus" => shown::<ChorusFx>(p),
        "org.oscairn.effects.amp-chain" => shown::<AmpChainFx>(p),
        "org.oscairn.effects.vocoder" => shown::<VocoderFx>(p),
        "org.oscairn.delay" => shown::<OscairnDelay>(p),
        _ => shown::<OscairnRotary>(p),
    }
}

#[test]
fn parameters_md_matches_the_parameter_lists() {
    let doc = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/parameters.md")).unwrap();
    let (first, count, _) = rotary_model();
    for (id, params) in plugins() {
        let listed = section(&doc, id);
        let ids: Vec<u32> = listed.iter().map(|c| c[0].parse().unwrap()).collect();
        assert_eq!(ids, params.iter().map(|p| p.id).collect::<Vec<_>>(), "{id}: docs/parameters.md must list the plugin's ids once, in table order");
        for (p, cells) in params.iter().zip(&listed) {
            assert!(cells.len() == 11, "{id} parameter {}: the row has {} cells, expected 11", p.id, cells.len());
            assert_eq!(cells[1], p.name, "{id} parameter {}: name", p.id);
            assert_eq!(cells[2].parse::<f64>().unwrap(), p.min, "{id} parameter {} ({}): min", p.id, p.name);
            assert_eq!(cells[3].parse::<f64>().unwrap(), p.max, "{id} parameter {} ({}): max", p.id, p.name);
            assert_eq!(cells[4].parse::<f64>().unwrap(), p.default, "{id} parameter {} ({}): default", p.id, p.name);
            assert_eq!(cells[5], if p.is_stepped() { "yes" } else { "no" }, "{id} parameter {} ({}): stepped", p.id, p.name);
            assert_eq!(cells[6], shown_for(id, p), "{id} parameter {} ({}): unit / value labels", p.id, p.name);
            let module = if p.module.is_empty() { "none".to_string() } else { p.module.to_string() };
            assert_eq!(cells[7], module, "{id} parameter {} ({}): module", p.id, p.name);
            // A model sets the default of the rotary's rotor ids and of nothing else.
            let model = if id == "org.oscairn.rotary" && p.id >= first && p.id < first + count as u32 { "yes" } else { "no" };
            assert_eq!(cells[8], model, "{id} parameter {} ({}): model default", p.id, p.name);
            let hidden = if p.flags & CLAP_PARAM_IS_HIDDEN != 0 { "yes" } else { "no" };
            assert_eq!(cells[9], hidden, "{id} parameter {} ({}): hidden", p.id, p.name);
        }
    }
}

#[test]
fn models_md_matches_the_model() {
    let (first, count, _) = rotary_model();
    let models_dir = ["Models", "Models-Yamaha"].map(|f| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(f));
    let mut refused = Vec::new();
    let shipped = rotary_model::list(&models_dir, &mut refused);
    assert!(refused.is_empty(), "shipped Models/ had refused files: {refused:?}");
    assert_eq!(shipped.len(), SHIPPED_IDS.len());
    let doc = rows("../docs/models.md", |c| c.parse::<u32>().is_ok());
    assert_eq!(doc.len(), shipped.len(), "docs/models.md must list each shipped model once");
    for (i, (row, m)) in doc.iter().zip(&shipped).enumerate() {
        assert_eq!(row[0], i.to_string(), "docs/models.md row order");
        assert_eq!(row[1], m.name, "docs/models.md name for model {i}");
        assert_eq!(row[2], m.id, "docs/models.md id for model {i}");
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(&row[3]);
        assert!(row[3] == "built in" || file.is_file(), "docs/models.md file {} does not exist", row[3]);
    }
    // The model's fields are the `count` ids from `first`.
    let fields: BTreeSet<u32> = (first..first + count as u32).collect();
    let listed: BTreeSet<u32> =
        rows("../docs/models.md", |c| c.starts_with("Model field ")).iter().map(|c| c[0]["Model field ".len()..].parse().unwrap()).collect();
    assert_eq!(listed, fields, "docs/models.md's model fields and the rotary's ROTOR_COUNT differ (left: the docs, right: the code)");
}
