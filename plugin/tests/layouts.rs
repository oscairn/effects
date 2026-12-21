// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host layout files in Layouts/ (oscairn/effects#29): each is a version 1 layout that fits the FANTOM's Part
//! Edit area, names only parameters its plugin declares, and shows every parameter that is not hidden. The host
//! applies a file in Layouts/<plugin id>/ to that plugin only, so each folder is named by a real plugin id.

use oscairn_effects::{AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, OscairnDelay, OscairnRotary, ReverbFx, TremoloRotaryFx};
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_IS_HIDDEN;
use oscairn_plugin::{Param, Plugin};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// The folder of each plugin's layout (its plugin id), with the plugin's parameters.
fn plugins() -> [(&'static str, &'static [Param]); 9] {
    [
        ("org.oscairn.effects.reverb", <ReverbFx as Plugin>::PARAMS),
        ("org.oscairn.effects.eq", <EqFx as Plugin>::PARAMS),
        ("org.oscairn.effects.delay", <DelayFx as Plugin>::PARAMS),
        ("org.oscairn.effects.dynamics", <DynamicsFx as Plugin>::PARAMS),
        ("org.oscairn.effects.tremolo-rotary", <TremoloRotaryFx as Plugin>::PARAMS),
        ("org.oscairn.effects.chorus", <ChorusFx as Plugin>::PARAMS),
        ("org.oscairn.effects.amp-chain", <AmpChainFx as Plugin>::PARAMS),
        ("org.oscairn.rotary", <OscairnRotary as Plugin>::PARAMS),
        ("org.oscairn.delay", <OscairnDelay as Plugin>::PARAMS),
    ]
}

fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts").join(name).join("layout.json");
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"))).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Every element of every page, with its page's title.
fn elements(layout: &Value) -> Vec<(&str, &Value)> {
    let mut out = Vec::new();
    for page in layout["pages"].as_array().unwrap() {
        for e in page["elements"].as_array().expect("a version 1 page holds elements") {
            out.push((page["title"].as_str().unwrap(), e));
        }
    }
    out
}

fn ids(layout: &Value) -> Vec<u64> {
    elements(layout)
        .iter()
        .filter(|(_, e)| e["element"] != "item-picker")
        .map(|(_, e)| e["parameter"]["id"].as_u64().expect("every parameter element names a parameter by id"))
        .collect()
}

#[test]
fn layouts_are_version_1_files_that_fit_the_fantom() {
    for (name, params) in plugins() {
        let l = read(name);
        assert_eq!(l["format"], "oscairn.layout", "{name}");
        assert_eq!(l["version"], 1, "{name}");
        let (w, h) = (l["screen"]["min"]["width"].as_u64().unwrap(), l["screen"]["min"]["height"].as_u64().unwrap());
        assert!(w <= 640 && h <= 340, "{name}: minimum {w}x{h} does not fit the FANTOM's Part Edit area");
        assert!(l["pages"].as_array().unwrap().len() <= 16, "{name}");
        let mut picker_ids = BTreeSet::new();
        for (page, e) in elements(&l) {
            let kind = e["element"].as_str().unwrap();
            assert!(["knob", "slider", "switch", "list", "item-picker"].contains(&kind), "{name} {page}: {e}");
            if kind == "item-picker" {
                let id = e["id"].as_str().unwrap_or("");
                assert!(!id.is_empty() && id.len() <= 32, "{name} {page}: item-picker missing/invalid id");
                assert!(picker_ids.insert(id.to_owned()), "{name} {page}: duplicate item-picker id '{id}'");
                assert!(e["type"].as_str().is_some_and(|s| !s.is_empty()), "{name} {page}: item-picker missing type");
                assert!(e["maxVersion"].as_u64().is_some_and(|v| v >= 1), "{name} {page}: item-picker missing maxVersion");
                if let Some(none) = e.get("none") {
                    assert!(none.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 32), "{name} {page}: invalid item-picker none");
                }
                if let Some(filter) = e.get("filter") {
                    let f = filter.as_object().unwrap_or_else(|| panic!("{name} {page}: filter must be an object"));
                    assert!(f.get("field").and_then(Value::as_str).is_some_and(|s| !s.is_empty() && s.len() <= 32), "{name} {page}: invalid filter.field");
                    let pid = f.get("param").and_then(Value::as_u64).unwrap_or_else(|| panic!("{name} {page}: filter missing param")) as u32;
                    let param = params.iter().find(|p| p.id == pid).unwrap_or_else(|| panic!("{name} {page}: filter.param {pid} does not exist"));
                    assert!(param.is_stepped(), "{name} {page}: filter.param {pid} is not stepped");
                }
            }
        }
    }
}

#[test]
fn every_id_exists_and_every_visible_parameter_is_on_a_page() {
    for (name, params) in plugins() {
        let named = ids(&read(name));
        for id in &named {
            assert!(params.iter().any(|p| p.id as u64 == *id), "{name}: parameter {id} is not the plugin's");
        }
        for p in params.iter().filter(|p| p.flags & CLAP_PARAM_IS_HIDDEN == 0) {
            assert!(named.contains(&(p.id as u64)), "{name}: parameter {} ({}) is on no page", p.id, p.name);
        }
    }
}

#[test]
fn no_page_shows_a_parameter_twice() {
    for (name, _) in plugins() {
        for page in read(name)["pages"].as_array().unwrap() {
            let ids: Vec<u64> =
                page["elements"].as_array().unwrap().iter().filter(|e| e["element"] != "item-picker").map(|e| e["parameter"]["id"].as_u64().unwrap()).collect();
            assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "{name} {}: a parameter twice", page["title"]);
        }
    }
}

#[test]
fn every_folder_is_a_plugin_id_and_holds_only_json_files() {
    let ids = [
        <ReverbFx as Plugin>::DESCRIPTOR.id,
        <EqFx as Plugin>::DESCRIPTOR.id,
        <DelayFx as Plugin>::DESCRIPTOR.id,
        <DynamicsFx as Plugin>::DESCRIPTOR.id,
        <TremoloRotaryFx as Plugin>::DESCRIPTOR.id,
        <ChorusFx as Plugin>::DESCRIPTOR.id,
        <AmpChainFx as Plugin>::DESCRIPTOR.id,
        <OscairnRotary as Plugin>::DESCRIPTOR.id,
        <OscairnDelay as Plugin>::DESCRIPTOR.id,
    ]
    .map(|c| c.to_str().unwrap());
    assert_eq!(plugins().map(|(n, _)| n), ids, "the folders are the plugins' ids, in order");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts");
    for entry in std::fs::read_dir(root).unwrap().map(|e| e.unwrap()) {
        let name = entry.file_name().into_string().unwrap();
        assert!(ids.contains(&name.as_str()), "Layouts/{name} is not a plugin id");
        for f in std::fs::read_dir(entry.path()).unwrap().map(|e| e.unwrap().path()) {
            assert_eq!(f.extension().and_then(|x| x.to_str()), Some("json"), "{f:?}");
        }
    }
}
