//! docs/rotary.md agrees with the code, Models/*.json, and docs/rotary-model.schema.json (oscairn/effects#6, #15):
//! every parameter row (id, name, min, max, default, unit or labels, hidden) against the plugin's list;
//! the model defaults table against each shipped JSON model; every field of `Model` and `Cabinet` (name and type,
//! read from dsp/src/rotary.rs) and each model's value; every schema property against `rotary_model` constants;
//! and each measured model's laws; the `Enclosure` table against the Roland item.
use oscairn_effects::rotary_model::{self, RotaryModel, CABINET_FIELDS, CABINET_OPTIONAL, DEFAULT_FIELDS, ENCLOSURE_FIELDS, FIELDS, LAWS_FIELDS, SHIPPED_IDS};
use oscairn_effects::OscairnRotary;
use oscairn_effects_dsp::rotary::*;
use oscairn_plugin::clap_sys::ext::params::CLAP_PARAM_IS_HIDDEN;
use oscairn_plugin::Plugin;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const DOC: &str = "../docs/rotary.md";

fn shipped() -> Vec<RotaryModel> {
    let mut refused = Vec::new();
    let models = rotary_model::list(&["Models", "Models-Yamaha"].map(|f| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(f)), &mut refused);
    assert!(refused.is_empty(), "shipped Models/ had refused files: {refused:?}");
    assert_eq!(models.len(), SHIPPED_IDS.len());
    models
}

/// The cells of every table row whose first cell passes `keep`.
fn rows(keep: impl Fn(&str) -> bool) -> Vec<Vec<String>> {
    fs::read_to_string(DOC)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with('|'))
        .map(|l| l.trim().trim_matches('|').split('|').map(|c| c.trim().replace('`', "")).collect::<Vec<_>>())
        .filter(|cells| keep(&cells[0]))
        .collect()
}

#[test]
fn the_parameter_table_is_the_parameter_list() {
    let doc = rows(|c| c.parse::<u32>().is_ok());
    // The defaults table's rows also start with an id (2 + SHIPPED_IDS.len() cells): the parameter table's rows have 8.
    let doc: Vec<_> = doc.into_iter().filter(|c| c.len() == 8).collect();
    let params = OscairnRotary::PARAMS;
    assert_eq!(doc.len(), params.len(), "docs/rotary.md lists {} parameters, the plugin {}", doc.len(), params.len());
    for (p, c) in params.iter().zip(&doc) {
        assert_eq!(c[0], p.id.to_string(), "row order");
        assert_eq!(c[1], p.name, "parameter {}: name", p.id);
        assert_eq!(c[2], p.min.to_string(), "parameter {}: min", p.id);
        assert_eq!(c[3], p.max.to_string(), "parameter {}: max", p.id);
        assert_eq!(c[4], p.default.to_string(), "parameter {}: default", p.id);
        let unit = if p.labels.is_empty() { p.unit.to_string() } else { p.labels.join(", ") };
        assert_eq!(c[5], unit, "parameter {}: unit or labels", p.id);
        assert_eq!(c[6], if p.flags & CLAP_PARAM_IS_HIDDEN != 0 { "yes" } else { "no" }, "parameter {}: hidden", p.id);
    }
}

#[test]
fn the_defaults_table_is_each_model_s() {
    let models = shipped();
    let doc: Vec<_> = rows(|c| c.parse::<u32>().is_ok()).into_iter().filter(|c| c.len() == 2 + SHIPPED_IDS.len()).collect();
    let ids: Vec<u32> = doc.iter().map(|c| c[0].parse().unwrap()).collect();
    assert_eq!(ids, (5..=13).collect::<Vec<_>>(), "the defaults table lists ids 5-13");
    for (model, m) in models.iter().enumerate() {
        for (i, c) in doc.iter().enumerate() {
            let shown = c[2 + model].split(' ').next().unwrap();
            assert_eq!(shown, m.defaults[i].to_string(), "model {model} ({}), parameter {}", m.id, 5 + i);
        }
    }
}

/// The `pub name: type,` fields of the struct that begins with `header` in dsp/src/rotary.rs.
fn fields(header: &str) -> Vec<(String, String)> {
    let source = fs::read_to_string("../dsp/src/rotary.rs").unwrap();
    let body = source.split(header).nth(1).unwrap();
    let mut out = Vec::new();
    for line in body.lines().skip(1).map(str::trim) {
        if line == "}" {
            break;
        }
        if let Some(field) = line.strip_prefix("pub ") {
            let (name, ty) = field.split_once(':').unwrap();
            out.push((name.trim().to_string(), ty.trim().trim_end_matches(',').to_string()));
        }
    }
    out
}

fn model_value(m: &RotaryModel, field: &str) -> String {
    match field {
        "horn_radius" => m.model.horn_radius.to_string(),
        "drum_radius" => m.model.drum_radius.to_string(),
        "horn_squarings" => m.model.horn_squarings.to_string(),
        "drum_squarings" => m.model.drum_squarings.to_string(),
        "cabinet_q" => m.model.cabinet_q.to_string(),
        "cabinet" => match m.model.cabinet.as_ref().map(|_| m.id.as_str()) {
            None => "None".into(),
            Some("org.oscairn.rotary.yamaha-vcm-studio") => "Some(VCM)".into(),
            Some("org.oscairn.rotary.yamaha-vcm-classic") => "Some(VCM_CLASSIC)".into(),
            Some("org.oscairn.rotary.yamaha-vcm-overdrive") => "Some(VCM_OVERDRIVE)".into(),
            Some("org.oscairn.rotary.yamaha-rotary-speaker-1") => "Some(RS1)".into(),
            Some("org.oscairn.rotary.yamaha-rotary-speaker-2") => "Some(RS2)".into(),
            Some(other) => panic!("a cabinet the docs test does not know: {other}"),
        },
        "enclosure" => m.model.enclosure.map_or("None", |_| "Some").into(),
        _ => panic!("Model.{field} has no value here: add it to model_value"),
    }
}

fn cabinet_value(c: &Cabinet, field: &str) -> String {
    match field {
        "drum_lp" => c.drum_lp.to_string(),
        "drum_lp_q" => c.drum_lp_q.to_string(),
        "drum_lp1" => c.drum_lp1.to_string(),
        "horn_hp" => c.horn_hp.to_string(),
        "horn_hp_q" => c.horn_hp_q.to_string(),
        "horn_peak_hz" => c.horn_peak_hz.to_string(),
        "horn_peak_q" => c.horn_peak_q.to_string(),
        "horn_peak_db" => c.horn_peak_db.to_string(),
        "horn_lp_hz" => c.horn_lp_hz.to_string(),
        "horn_lp_q" => c.horn_lp_q.to_string(),
        "drum_gain_db" => c.drum_gain_db.to_string(),
        "horn_gain_db" => c.horn_gain_db.to_string(),
        "horn_am" => c.horn_am.to_string(),
        "drum_am" => c.drum_am.to_string(),
        "horn_up_delay_ms" => c.horn_up_delay_ms.to_string(),
        "horn_aim_down" => c.horn_aim_down.to_string(),
        "drum_aim_up" => c.drum_aim_up.to_string(),
        "drum_aim_down" => c.drum_aim_down.to_string(),
        "drum_mono" => c.drum_mono.to_string(),
        "drum_dips" => format!("{:?}", c.drum_dips),
        "horn_dip" => format!("{:?}", c.horn_dip),
        "drum_drive_ceiling" => c.drum_drive_ceiling.to_string(),
        "horn_drive_ceiling" => c.horn_drive_ceiling.to_string(),
        "drive_asymmetry" => c.drive_asymmetry.to_string(),
        "noise_lp_hz" => c.noise_lp_hz.to_string(),
        "noise_lp_q" => c.noise_lp_q.to_string(),
        "noise_drum_rms" => c.noise_drum_rms.to_string(),
        "noise_horn_rms" => c.noise_horn_rms.to_string(),
        "laws" => "see Laws".into(),
        "pre_drive_db" => c.pre_drive_db.to_string(),
        "pre_drive_power" => c.pre_drive_power.to_string(),
        "pre_drive_out_db" => c.pre_drive_out_db.to_string(),
        "pre_drive_expand" => c.pre_drive_expand.to_string(),
        "horn_second_gain" => c.horn_second_gain.to_string(),
        "horn_second_delay_ms" => c.horn_second_delay_ms.to_string(),
        "horn_second_angle" => c.horn_second_angle.to_string(),
        _ => panic!("Cabinet.{field} has no value here: add it to cabinet_value"),
    }
}

fn laws_value(l: &Laws, field: &str) -> String {
    match field {
        "tone_high_hz" => l.tone_high_hz.to_string(),
        "tone_high_db" => l.tone_high_db.to_string(),
        "tone_low_hz" => l.tone_low_hz.to_string(),
        "tone_low_db" => l.tone_low_db.to_string(),
        "tone_table" => format!("{:?}", l.tone_table),
        "tone_whole_steps" => l.tone_whole_steps.to_string(),
        "drive_in_db" => format!("{:?}", l.drive_in_db),
        "drive_out_db" => format!("{:?}", l.drive_out_db),
        "drive_even" => format!("{:?}", l.drive_even),
        "horn_up_rate" => l.horn_up_rate.to_string(),
        "horn_up_damping" => l.horn_up_damping.to_string(),
        "horn_up_kick" => l.horn_up_kick.to_string(),
        _ => panic!("Laws.{field} has no value here: add it to laws_value"),
    }
}

#[test]
fn the_field_tables_are_the_model_structs() {
    let models = shipped();
    let cabinets: Vec<&Cabinet> = models.iter().filter_map(|m| m.model.cabinet.as_ref()).collect();
    assert_eq!(cabinets.len(), 5);
    for (strukt, header, columns) in
        [("Model", "pub struct Model {", models.len()), ("Cabinet", "pub struct Cabinet {", cabinets.len()), ("Laws", "pub struct Laws {", cabinets.len())]
    {
        let code = fields(header);
        let doc = rows(|c| c.starts_with(&format!("{strukt}.")));
        let names: Vec<String> = doc.iter().map(|c| c[0].trim_start_matches(&format!("{strukt}.")).to_string()).collect();
        let code_names: Vec<String> = code.iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, code_names, "docs/rotary.md's {strukt} table and the struct list different fields (left: the docs)");
        for ((name, ty), c) in code.iter().zip(&doc) {
            assert_eq!(&c[1], ty, "{strukt}.{name}: type");
            for col in 0..columns {
                let want = match strukt {
                    "Model" => model_value(&models[col], name),
                    "Cabinet" => cabinet_value(cabinets[col], name),
                    _ => laws_value(&cabinets[col].laws, name),
                };
                assert_eq!(c[2 + col], want, "{strukt}.{name}: value in column {col}");
            }
        }
    }
}

/// The Roland VK Rotary's enclosure, from its file.
fn enclosure() -> Value {
    let text = fs::read_to_string("../Models-Roland/Roland VK Rotary.orotary-model/model.json").unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["enclosure"].take()
}

#[test]
fn the_enclosure_table_is_the_struct_and_the_roland_item() {
    let (code, item) = (fields("pub struct Enclosure {"), enclosure());
    let doc = rows(|c| c.starts_with("Enclosure."));
    assert_eq!(code.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ENCLOSURE_FIELDS, "the reader's fields are the struct's");
    assert_eq!(doc.len(), code.len());
    for ((name, ty), c) in code.iter().zip(&doc) {
        assert_eq!((c[0].as_str(), &c[1]), (format!("Enclosure.{name}").as_str(), ty));
        // The table shows tuples; the file has arrays.
        let shown: Value = serde_json::from_str(&c[2].replace('(', "[").replace(')', "]")).unwrap();
        let numbers = |v: &Value| v.to_string().split([',', '[', ']']).filter(|x| !x.is_empty()).map(|x| x.parse::<f64>().unwrap()).collect::<Vec<_>>();
        assert_eq!(numbers(&shown), numbers(&item[name]), "Enclosure.{name}: value");
    }
}

#[test]
fn the_schema_covers_every_reader_field() {
    let schema: Value = serde_json::from_str(&fs::read_to_string("../docs/rotary-model.schema.json").unwrap()).unwrap();
    fn keys(v: &Value) -> BTreeSet<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }
    assert_eq!(keys(&schema["properties"]), FIELDS.into_iter().collect::<BTreeSet<_>>(), "top-level schema properties");
    assert_eq!(keys(&schema["$defs"]["defaults"]["properties"]), DEFAULT_FIELDS.into_iter().collect::<BTreeSet<_>>(), "defaults schema properties");
    assert_eq!(keys(&schema["$defs"]["cabinet"]["properties"]), CABINET_FIELDS.into_iter().collect::<BTreeSet<_>>(), "cabinet schema properties");
    let req = schema["$defs"]["cabinet"]["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<BTreeSet<_>>();
    assert_eq!(req, CABINET_FIELDS.into_iter().filter(|f| !CABINET_OPTIONAL.contains(f)).collect::<BTreeSet<_>>(), "cabinet schema required");
    assert_eq!(keys(&schema["$defs"]["enclosure"]["properties"]), ENCLOSURE_FIELDS.into_iter().collect::<BTreeSet<_>>(), "enclosure schema properties");
    let req = schema["$defs"]["enclosure"]["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<BTreeSet<_>>();
    assert_eq!(req, ENCLOSURE_FIELDS.into_iter().collect::<BTreeSet<_>>(), "enclosure schema required");
    assert_eq!(keys(&schema["$defs"]["laws"]["properties"]), LAWS_FIELDS.into_iter().collect::<BTreeSet<_>>(), "laws schema properties");
    // Every `Model` and `Cabinet` struct field is also in the schema.
    for (name, _) in fields("pub struct Model {") {
        assert!(FIELDS.contains(&name.as_str()), "Model.{name} missing from FIELDS");
    }
    for (name, _) in fields("pub struct Cabinet {") {
        assert!(CABINET_FIELDS.contains(&name.as_str()), "Cabinet.{name} missing from CABINET_FIELDS");
    }
    for (name, _) in fields("pub struct Laws {") {
        assert!(LAWS_FIELDS.contains(&name.as_str()), "Laws.{name} missing from LAWS_FIELDS");
    }
}
