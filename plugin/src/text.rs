// SPDX-License-Identifier: AGPL-3.0-or-later
//! Value texts as the C++ plugins write them (sst's ParamMetaData formats).

/// How a parameter's value reads.
pub enum Fmt {
    /// A whole number.
    Int,
    /// The value as a float, to so many decimals, a space, then the unit (the space even with no unit).
    Float(usize, &'static str),
    /// ParamMetaData::withLog2SecondsFormatting: 2^value seconds, two decimals.
    Log2SecondsPlain,
    /// ParamMetaData::asEnvelopeTime: milliseconds below one second, seconds otherwise.
    EnvelopeTime,
    /// ParamMetaData::asAudibleFrequency: 440 * 2^(value / 12), two decimals, Hz.
    AudibleFrequency,
    /// One name per step from the minimum.
    Labels(&'static [&'static str]),
    /// Percent with two decimals, as ParamMetaData::asPercent/asPercentBipolar (ParamMetadata.h:1095-1103).
    Percent,
    /// 2^value seconds, with milliseconds below one second and "0s" at the minimum.
    Log2Seconds,
    /// A name for every value below an edge, another format from there on.
    Below(f64, &'static str, &'static Fmt),
    /// Not reproduced yet: the SDK's own text.
    Unported,
}

// ParamMetadata.h:1414-1435, A_TWO_TO_THE_B with A=1, B=1, C=D=0.
fn log2_seconds(value: f32) -> f64 {
    let exponent = 1.0f32 * value + 0.0f32;
    1.0f64 * 2.0f64.powf(exponent as f64) + 0.0f64
}

impl Fmt {
    pub fn text(&self, min: f64, max: f64, value: f64) -> Option<String> {
        match self {
            Fmt::Int => Some(format!("{}", value.round() as i64)),
            Fmt::Float(dp, unit) => Some(format!("{:.*} {unit}", dp, value as f32)),
            Fmt::Percent => Some(format!("{:.2} %", (value as f32) * 100.0 + 0.0)),
            Fmt::Log2Seconds => {
                let v = value as f32;
                let min = min as f32;
                let tolerance = 1e-6f32 * ((max as f32) - min);
                if (v - min).abs() < tolerance {
                    return Some("0s".into());
                }
                let seconds = 2.0f64.powf((v + 0.0) as f64);
                if seconds < 1.0 {
                    Some(format!("{:.1} ms", seconds * 1000.0))
                } else {
                    Some(format!("{:.2} s", seconds))
                }
            }
            Fmt::Log2SecondsPlain => Some(format!("{:.2} s", log2_seconds(value as f32))),
            // ParamMetadata.h:1157-1166 and 1074-1079, the alternate millisecond scale.
            Fmt::EnvelopeTime => {
                let mut dval = log2_seconds(value as f32);
                if dval < 1.0 {
                    dval *= 1000.0;
                    Some(format!("{dval:.1} ms"))
                } else {
                    Some(format!("{dval:.2} s"))
                }
            }
            // ParamMetadata.h:844-849 and 1190-1193, semitone zero at 440 Hz.
            Fmt::AudibleFrequency => {
                let b = (1.0f64 / 12.0f64) as f32;
                let exponent = b * value as f32 + 0.0f32;
                let dval = 440.0f32 as f64 * 2.0f64.powf(exponent as f64) + 0.0f64;
                Some(format!("{dval:.2} Hz"))
            }
            Fmt::Labels(names) => names.get((value.round() - min).max(0.0) as usize).map(|s| (*s).to_owned()),
            Fmt::Below(edge, name, _) if value < *edge => Some((*name).to_owned()),
            Fmt::Below(_, _, fmt) => fmt.text(min, max, value),
            Fmt::Unported => None,
        }
    }
}
