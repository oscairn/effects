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
    /// Not reproduced yet: the SDK's own text.
    Unported,
}

impl Fmt {
    pub fn text(&self, min: f64, value: f64) -> Option<String> {
        match self {
            Fmt::Int => Some(format!("{}", value.round() as i64)),
            Fmt::Float(dp, unit) => Some(format!("{:.*} {unit}", dp, value as f32)),
            Fmt::Labels(names) => names.get((value.round() - min).max(0.0) as usize).map(|s| (*s).to_owned()),
            Fmt::Unported => None,
        }
    }
}
