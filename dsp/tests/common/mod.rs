#![allow(dead_code)]
pub mod kernels;

use oscairn_effects_dsp::rotary::{Cabinet, Laws, Model};
use serde_json::Value;
use std::path::Path;

/// Model 0 is the built-in Neutral (`Model::DEFAULT`); the rest are files.
const FILES: [&str; 7] = [
    "",
    "Models/Custom.orotary-model/model.json",
    "Models-Yamaha/Yamaha VCM Studio.orotary-model/model.json",
    "Models-Yamaha/Yamaha VCM Classic.orotary-model/model.json",
    "Models-Yamaha/Yamaha VCM Overdrive.orotary-model/model.json",
    "Models-Yamaha/Yamaha Rotary Speaker 1.orotary-model/model.json",
    "Models-Yamaha/Yamaha Rotary Speaker 2.orotary-model/model.json",
];

fn arr<const N: usize>(v: &Value) -> [f64; N] {
    std::array::from_fn(|i| v[i].as_f64().unwrap())
}

fn laws(v: &Value) -> Laws {
    Laws {
        tone_high_hz: f(v, "tone_high_hz"),
        tone_high_db: f(v, "tone_high_db"),
        tone_low_hz: f(v, "tone_low_hz"),
        tone_low_db: f(v, "tone_low_db"),
        tone_table: std::array::from_fn(|i| arr(&v["tone_table"][i])),
        tone_whole_steps: v["tone_whole_steps"].as_bool().unwrap(),
        drive_in_db: arr(&v["drive_in_db"]),
        drive_out_db: arr(&v["drive_out_db"]),
        drive_even: v.get("drive_even").map_or([0.0; 11], arr),
        horn_up_rate: f(v, "horn_up_rate"),
        horn_up_damping: f(v, "horn_up_damping"),
        horn_up_kick: f(v, "horn_up_kick"),
    }
}

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_else(|| panic!("missing/invalid f64 `{k}`"))
}

fn dip(v: &Value) -> (f64, f64, f64) {
    let a = v.as_array().expect("dip array");
    (a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap())
}

pub fn shipped_all() -> [Model; 7] {
    std::array::from_fn(shipped)
}

pub fn shipped(index: usize) -> Model {
    let name = FILES[index.min(FILES.len() - 1)];
    if name.is_empty() {
        return Model::DEFAULT;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))).unwrap();
    let cabinet = v.get("cabinet").and_then(Value::as_object).map(|c| {
        let c = Value::Object(c.clone());
        let dd = c["drum_dips"].as_array().unwrap();
        Cabinet {
            drum_lp: f(&c, "drum_lp"),
            drum_lp_q: f(&c, "drum_lp_q"),
            drum_lp1: f(&c, "drum_lp1"),
            horn_hp: f(&c, "horn_hp"),
            horn_hp_q: f(&c, "horn_hp_q"),
            horn_peak_hz: f(&c, "horn_peak_hz"),
            horn_peak_q: f(&c, "horn_peak_q"),
            horn_peak_db: f(&c, "horn_peak_db"),
            horn_lp_hz: f(&c, "horn_lp_hz"),
            horn_lp_q: f(&c, "horn_lp_q"),
            drum_gain_db: f(&c, "drum_gain_db"),
            horn_gain_db: f(&c, "horn_gain_db"),
            horn_am: f(&c, "horn_am"),
            drum_am: f(&c, "drum_am"),
            horn_up_delay_ms: f(&c, "horn_up_delay_ms"),
            horn_aim_down: f(&c, "horn_aim_down"),
            drum_aim_up: f(&c, "drum_aim_up"),
            drum_aim_down: f(&c, "drum_aim_down"),
            drum_mono: c["drum_mono"].as_bool().unwrap(),
            drum_dips: [dip(&dd[0]), dip(&dd[1])],
            horn_dip: dip(&c["horn_dip"]),
            horn_second_gain: f(&c, "horn_second_gain"),
            horn_second_delay_ms: f(&c, "horn_second_delay_ms"),
            horn_second_angle: f(&c, "horn_second_angle"),
            drum_drive_ceiling: f(&c, "drum_drive_ceiling"),
            horn_drive_ceiling: f(&c, "horn_drive_ceiling"),
            drive_asymmetry: f(&c, "drive_asymmetry"),
            noise_lp_hz: f(&c, "noise_lp_hz"),
            noise_lp_q: f(&c, "noise_lp_q"),
            noise_drum_rms: f(&c, "noise_drum_rms"),
            noise_horn_rms: f(&c, "noise_horn_rms"),
            laws: laws(&c["laws"]),
            pre_drive_db: f(&c, "pre_drive_db"),
            pre_drive_power: f(&c, "pre_drive_power"),
            pre_drive_out_db: f(&c, "pre_drive_out_db"),
            pre_drive_expand: f(&c, "pre_drive_expand"),
        }
    });
    Model {
        horn_radius: f(&v, "horn_radius"),
        drum_radius: f(&v, "drum_radius"),
        horn_squarings: v["horn_squarings"].as_u64().unwrap() as u32,
        drum_squarings: v["drum_squarings"].as_u64().unwrap() as u32,
        cabinet_q: f(&v, "cabinet_q"),
        cabinet,
        enclosure: None,
    }
}
