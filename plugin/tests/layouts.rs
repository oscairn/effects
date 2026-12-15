// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host layout files in Layouts/ (oscairn/effects#29): each is a version 1 layout that fits the FANTOM's Part
//! Edit area, names only parameters its plugin declares, and shows every parameter that is not hidden. The host
//! reads every file in Layouts/ for every plugin of this library, and a plugin takes the first file (by name)
//! whose parameters all exist in it, full before compact; the last test checks each plugin gets its own.

use oscairn_effects::{DelayFx, OscairnDelay, OscairnRotary, ReverbFx};
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_IS_HIDDEN;
use oscairn_plugin::{Param, Plugin};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// The layout file of each plugin, with the plugin's parameters.
fn plugins() -> [(&'static str, &'static [Param]); 4] {
    [
        ("01-reverb.json", <ReverbFx as Plugin>::PARAMS),
        ("02-delay.json", <DelayFx as Plugin>::PARAMS),
        ("03-rotary.json", <OscairnRotary as Plugin>::PARAMS),
        ("04-oscairn-delay.json", <OscairnDelay as Plugin>::PARAMS),
    ]
}

fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts").join(name);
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
    elements(layout).iter().map(|(_, e)| e["parameter"]["id"].as_u64().expect("every element names a parameter by id")).collect()
}

#[test]
fn layouts_are_version_1_files_that_fit_the_fantom() {
    for (name, _) in plugins() {
        let l = read(name);
        assert_eq!(l["format"], "oscairn.layout", "{name}");
        assert_eq!(l["version"], 1, "{name}");
        let (w, h) = (l["screen"]["min"]["width"].as_u64().unwrap(), l["screen"]["min"]["height"].as_u64().unwrap());
        assert!(w <= 640 && h <= 340, "{name}: minimum {w}x{h} does not fit the FANTOM's Part Edit area");
        assert!(l["pages"].as_array().unwrap().len() <= 16, "{name}");
        for (page, e) in elements(&l) {
            assert!(["knob", "slider", "switch", "list"].contains(&e["element"].as_str().unwrap()), "{name} {page}: {e}");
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
            let ids: Vec<u64> = page["elements"].as_array().unwrap().iter().map(|e| e["parameter"]["id"].as_u64().unwrap()).collect();
            assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "{name} {}: a parameter twice", page["title"]);
        }
    }
}

#[test]
fn each_plugin_takes_its_own_file() {
    for (own, params) in plugins() {
        let first = plugins()
            .iter()
            .map(|(n, _)| (*n, read(n)))
            .filter(|(_, l)| ids(l).iter().all(|id| params.iter().any(|p| p.id as u64 == *id)))
            .min_by_key(|(n, l)| (l["screen"]["mode"] != "full", *n))
            .unwrap()
            .0;
        assert_eq!(first, own, "the host would draw {first} for {own}'s plugin");
    }
}
