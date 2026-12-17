// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn's effects as CLAP plugins (oscairn/oscairn#445), on the Oscairn plugin SDK. The signal paths are the
//! kernels of `oscairn-effects-dsp`; this crate is the host glue: parameter tables, modes, block framing, state.
mod denormals;
mod modes;
mod oscairn_delay;
mod rotary;
mod tables;
mod text;

pub use modes::{AmpChainFx, ChorusFx, DelayFx, DynamicsFx, EqFx, ReverbFx, TremoloRotaryFx};
pub use oscairn_delay::OscairnDelay;
pub use rotary::OscairnRotary;

oscairn_plugin::entry!(ReverbFx, EqFx, DelayFx, DynamicsFx, TremoloRotaryFx, ChorusFx, AmpChainFx, OscairnDelay, OscairnRotary);
