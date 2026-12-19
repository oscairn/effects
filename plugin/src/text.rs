// SPDX-License-Identifier: AGPL-3.0-or-later
//! Value texts as the C++ plugins write them (sst's ParamMetaData formats).

/// How a parameter's value reads.
pub enum Fmt {
    /// A whole number.
    Int,
    /// The value as a float, to so many decimals, a space, then the unit (the space even with no unit).
    Float(usize, &'static str),
    /// One name per step from the minimum.
    Labels(&'static [&'static str]),
    /// Percent with two decimals, as ParamMetaData::asPercent/asPercentBipolar.
    Percent,
    /// 2^value seconds, with milliseconds below one second and "0s" at the minimum.
    Log2Seconds,
    /// Not reproduced yet: the SDK's own text.
    Unported,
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
            Fmt::Labels(names) => names.get((value.round() - min).max(0.0) as usize).map(|s| (*s).to_owned()),
            Fmt::Unported => None,
        }
    }
}
