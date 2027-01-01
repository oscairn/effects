// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host layout files in Layouts/ (oscairn/effects#29): each plugin folder holds one or more version 1 or 2
//! `*.json` layout files (e.g. `layout.json`, or desktop `eq.json` + compact `eq-compact.json`), at least one of which
//! fits the FANTOM's Part Edit area; each places only parameters its plugin declares and does not hide (the host
//! refuses a file that places a hidden one, #82), and shows every parameter that is not hidden. Every widget compiles
//! and stays within the 16 KiB host file limit. The host applies a file in Layouts/<plugin id>/ to that plugin only,
//! so each folder is named by a real plugin id.

use i_slint_compiler::diagnostics::BuildDiagnostics;
use i_slint_compiler::generator::OutputFormat;
use i_slint_compiler::parser::parse_file;
use i_slint_compiler::{compile_syntax_node, CompilerConfiguration};
use oscairn_effects::{AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, OscairnDelay, OscairnRotary, ReverbFx, TremoloRotaryFx, VocoderFx};
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_IS_HIDDEN;
use oscairn_plugin::{Param, Plugin};
use serde_json::Value;
use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// The folder of each plugin's layout (its plugin id), with the plugin's parameters.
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
        ("org.oscairn.rotary", <OscairnRotary as Plugin>::PARAMS),
        ("org.oscairn.delay", <OscairnDelay as Plugin>::PARAMS),
    ]
}

/// Every `*.json` layout file in `Layouts/<name>/`, sorted by filename.
fn read_all(name: &str) -> Vec<(String, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts").join(name);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{name}: no layout json files");
    files
        .into_iter()
        .map(|p| {
            let label = format!("{name}/{}", p.file_name().unwrap().to_str().unwrap());
            let doc = serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{label}: {e}"))).unwrap_or_else(|e| panic!("{label}: {e}"));
            (label, doc)
        })
        .collect()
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
    let mut out = Vec::new();
    for (_, e) in elements(layout) {
        match e["element"].as_str().unwrap() {
            "item-picker" | "selection" => {}
            "widget" => {
                if let Some(arr) = e.get("parameters").and_then(Value::as_array) {
                    for p in arr {
                        out.push(p["id"].as_u64().expect("widget parameter ref names a parameter by id"));
                    }
                }
            }
            _ => out.push(e["parameter"]["id"].as_u64().expect("every parameter element names a parameter by id")),
        }
    }
    out
}

#[test]
fn layouts_are_version_1_files_that_fit_the_fantom() {
    for (name, params) in plugins() {
        let mut fits_fantom = false;
        for (label, l) in read_all(name) {
            assert_eq!(l["format"], "oscairn.layout", "{label}");
            let version = l["version"].as_u64().unwrap_or(0);
            assert!(matches!(version, 1 | 2), "{label}: unsupported layout version {version}");
            let (w, h) = (l["screen"]["min"]["width"].as_u64().unwrap(), l["screen"]["min"]["height"].as_u64().unwrap());
            if w <= 640 && h <= 340 {
                fits_fantom = true;
            }
            assert!(l["pages"].as_array().unwrap().len() <= 16, "{label}");
            let mut picker_ids = BTreeSet::new();
            for page in l["pages"].as_array().unwrap() {
                let page_title = page["title"].as_str().unwrap();
                let mut selections = BTreeSet::new();
                for e in page["elements"].as_array().unwrap() {
                    if e["element"] == "selection" {
                        let sid = e["id"].as_str().unwrap_or("");
                        assert!(!sid.is_empty(), "{label} {page_title}: selection missing id");
                        assert!(e["count"].as_u64().is_some_and(|c| c >= 1), "{label} {page_title}: selection missing count");
                        selections.insert(sid.to_owned());
                    }
                }
                for e in page["elements"].as_array().unwrap() {
                    let kind = e["element"].as_str().unwrap();
                    let allowed = if version == 2 {
                        &["knob", "slider", "switch", "list", "item-picker", "selection", "widget"][..]
                    } else {
                        &["knob", "slider", "switch", "list", "item-picker"][..]
                    };
                    assert!(allowed.contains(&kind), "{label} {page_title}: {e}");
                    if kind == "item-picker" {
                        let id = e["id"].as_str().unwrap_or("");
                        assert!(!id.is_empty() && id.len() <= 32, "{label} {page_title}: item-picker missing/invalid id");
                        assert!(picker_ids.insert(id.to_owned()), "{label} {page_title}: duplicate item-picker id '{id}'");
                        assert!(e["type"].as_str().is_some_and(|s| !s.is_empty()), "{label} {page_title}: item-picker missing type");
                        assert!(e["maxVersion"].as_u64().is_some_and(|v| v >= 1), "{label} {page_title}: item-picker missing maxVersion");
                        if let Some(none) = e.get("none") {
                            assert!(none.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 32), "{label} {page_title}: invalid item-picker none");
                        }
                        if let Some(filter) = e.get("filter") {
                            let f = filter.as_object().unwrap_or_else(|| panic!("{label} {page_title}: filter must be an object"));
                            assert!(
                                f.get("field").and_then(Value::as_str).is_some_and(|s| !s.is_empty() && s.len() <= 32),
                                "{label} {page_title}: invalid filter.field"
                            );
                            let pid = f.get("param").and_then(Value::as_u64).unwrap_or_else(|| panic!("{label} {page_title}: filter missing param")) as u32;
                            let param =
                                params.iter().find(|p| p.id == pid).unwrap_or_else(|| panic!("{label} {page_title}: filter.param {pid} does not exist"));
                            assert!(param.is_stepped(), "{label} {page_title}: filter.param {pid} is not stepped");
                        }
                    } else if kind == "widget" {
                        let src = e["source"].as_str().unwrap_or("");
                        assert!(src.starts_with("widgets/") && src.ends_with(".slint"), "{label} {page_title}: invalid widget source '{src}'");
                        let widget_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts").join(name).join(src);
                        assert!(widget_path.is_file(), "{label} {page_title}: widget file does not exist: {}", widget_path.display());
                        assert!(e["component"].as_str().is_some_and(|s| !s.is_empty()), "{label} {page_title}: widget missing component");
                        assert_eq!(e["api"].as_u64(), Some(1), "{label} {page_title}: widget api must be 1");
                        assert!(e.get("place").is_some(), "{label} {page_title}: widget missing place");
                        assert!(
                            e.get("fallback").is_some_and(|fb| fb.is_object() || fb.as_array().is_some_and(|a| !a.is_empty())),
                            "{label} {page_title}: widget missing fallback"
                        );
                        if let Some(sel) = e.get("selection").and_then(Value::as_str) {
                            assert!(selections.contains(sel), "{label} {page_title}: widget selection '{sel}' not declared on page");
                        }
                        if let Some(arr) = e.get("parameters").and_then(Value::as_array) {
                            assert!(arr.len() <= 128, "{label} {page_title}: widget binds more than 128 parameters");
                        }
                    }
                }
            }
        }
        assert!(fits_fantom, "{name}: no layout fits the FANTOM's 640x340 Part Edit area");
    }
}

#[test]
fn every_id_exists_and_is_not_hidden_and_every_visible_parameter_is_on_a_page() {
    for (name, params) in plugins() {
        for (label, layout) in read_all(name) {
            let named = ids(&layout);
            for id in &named {
                let p = params.iter().find(|p| p.id as u64 == *id).unwrap_or_else(|| panic!("{label}: parameter {id} is not the plugin's"));
                assert_eq!(p.flags & CLAP_PARAM_IS_HIDDEN, 0, "{label}: parameter {id} ({}) is hidden, so the host refuses the layout", p.name);
            }
            for p in params.iter().filter(|p| p.flags & CLAP_PARAM_IS_HIDDEN == 0) {
                assert!(named.contains(&(p.id as u64)), "{label}: parameter {} ({}) is on no page", p.id, p.name);
            }
        }
    }
}

#[test]
fn no_page_shows_a_parameter_twice() {
    for (name, _) in plugins() {
        for (label, layout) in read_all(name) {
            for page in layout["pages"].as_array().unwrap() {
                let mut ids = Vec::new();
                for e in page["elements"].as_array().unwrap() {
                    match e["element"].as_str().unwrap() {
                        "item-picker" | "selection" => {}
                        "widget" => {
                            if let Some(arr) = e.get("parameters").and_then(Value::as_array) {
                                for p in arr {
                                    ids.push(p["id"].as_u64().unwrap());
                                }
                            }
                        }
                        _ => ids.push(e["parameter"]["id"].as_u64().unwrap()),
                    }
                }
                assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "{label} {}: a parameter twice", page["title"]);
            }
        }
    }
}

#[test]
fn every_folder_is_a_plugin_id_and_holds_only_its_layout_and_widgets() {
    let ids = [
        <ReverbFx as Plugin>::DESCRIPTOR.id,
        <EqFx as Plugin>::DESCRIPTOR.id,
        <DelayFx as Plugin>::DESCRIPTOR.id,
        <DynamicsFx as Plugin>::DESCRIPTOR.id,
        <TremoloRotaryFx as Plugin>::DESCRIPTOR.id,
        <ChorusFx as Plugin>::DESCRIPTOR.id,
        <AmpChainFx as Plugin>::DESCRIPTOR.id,
        <VocoderFx as Plugin>::DESCRIPTOR.id,
        <OscairnRotary as Plugin>::DESCRIPTOR.id,
        <OscairnDelay as Plugin>::DESCRIPTOR.id,
    ]
    .map(|c| c.to_str().unwrap());
    assert_eq!(plugins().map(|(n, _)| n), ids, "the folders are the plugins' ids, in order");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Layouts");
    for entry in std::fs::read_dir(root).unwrap().map(|e| e.unwrap()) {
        let name = entry.file_name().into_string().unwrap();
        assert!(ids.contains(&name.as_str()), "Layouts/{name} is not a plugin id");
        let mut json_count = 0;
        for f in std::fs::read_dir(entry.path()).unwrap().map(|e| e.unwrap().path()) {
            if f.is_dir() {
                assert_eq!(f.file_name().and_then(|x| x.to_str()), Some("widgets"), "{f:?}");
                for w in std::fs::read_dir(&f).unwrap().map(|e| e.unwrap().path()) {
                    assert_eq!(w.extension().and_then(|x| x.to_str()), Some("slint"), "{w:?}");
                    let len = std::fs::metadata(&w).unwrap().len();
                    assert!(len <= 16 * 1024, "{w:?}: {len} bytes exceeds the 16 KiB widget file cap");
                }
            } else {
                assert_eq!(f.extension().and_then(|x| x.to_str()), Some("json"), "{f:?}: expected layout .json file");
                json_count += 1;
            }
        }
        assert!(json_count >= 1, "Layouts/{name}: expected at least one layout json file");
    }
}

/// Every widget a layout names compiles as the host compiles it (`@oscairn/` is the host's library, copied in
/// tests/slint) and exports the component the layout names.
#[test]
fn every_widget_compiles() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut compiled = 0;
    for (name, _) in plugins() {
        for (_, layout) in read_all(name) {
            for (_, e) in elements(&layout).into_iter().filter(|(_, e)| e["element"] == "widget") {
                let path = root.join("../Layouts").join(name).join(e["source"].as_str().unwrap());
                let mut config = CompilerConfiguration::new(OutputFormat::Interpreter);
                config.library_paths.insert("oscairn".into(), root.join("tests/slint"));
                let mut diagnostics = BuildDiagnostics::default();
                let node = parse_file(&path, &mut diagnostics).unwrap_or_else(|| panic!("{}: not read", path.display()));
                // Every import is a file read at once, so the compiler's future never waits.
                let mut compile = pin!(compile_syntax_node(node, diagnostics, config));
                let Poll::Ready((doc, diagnostics, _)) = compile.as_mut().poll(&mut Context::from_waker(Waker::noop())) else { panic!("the compiler waited") };
                assert!(diagnostics.is_empty(), "{}: {:#?}", path.display(), diagnostics.to_string_vec());
                let component = e["component"].as_str().unwrap();
                assert!(doc.exported_roots().any(|c| c.id == component), "{}: exports no component {component}", path.display());
                compiled += 1;
            }
        }
    }
    assert!(compiled > 0, "no layout names a widget");
}
