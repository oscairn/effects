// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Delay (C++: oscairn/oscairn plugins/delay/delay.cpp, moved here by oscairn/oscairn#441): a tempo-synced
//! stereo ping-pong delay, sample accurate, with no block of its own.
use crate::denormals::Ftz;
use oscairn_effects_dsp::delay::{Delay, Settings};
use oscairn_plugin::clap_sys::events::CLAP_TRANSPORT_HAS_TEMPO;
use oscairn_plugin::sys::oscairn_role::OSCAIRN_ROLE_MIX;
use oscairn_plugin::{AudioPort, Block, Descriptor, Host, Param, Params, Plugin, Status};

const BEATS: u32 = 1;
const FEEDBACK: u32 = 2;
const WET: u32 = 3;

pub struct OscairnDelay {
    delay: Option<Delay>,
    memory: Vec<f32>,
}

impl Plugin for OscairnDelay {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.delay",
        name: c"Oscairn Delay",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.3.0",
        description: c"A tempo-synced stereo ping-pong delay",
        features: &[c"audio-effect", c"delay", c"stereo"],
    };
    const PARAMS: &'static [Param] = &[
        Param::new(BEATS, "Delay beats", 0.0625, 4.0, 0.75),
        Param::new(FEEDBACK, "Feedback", 0.0, 0.95, 0.45),
        Param::new(WET, "Wet", 0.0, 1.0, 0.3).role(OSCAIRN_ROLE_MIX),
    ];
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];

    fn new(_host: Host) -> Self {
        OscairnDelay { delay: None, memory: Vec::new() }
    }
    fn activate(&mut self, rate: f64, _max_frames: u32) {
        let mut d = Delay::new(rate);
        self.memory = vec![0.0; Delay::memory(rate)];
        d.clear(&mut self.memory);
        self.delay = Some(d);
    }
    fn reset(&mut self) {
        if let Some(d) = self.delay.as_mut() {
            d.clear(&mut self.memory);
        }
    }
    fn render(&mut self, block: &mut Block) {
        let _ftz = Ftz::new();
        let tempo = block.transport().filter(|t| t.flags & CLAP_TRANSPORT_HAS_TEMPO != 0 && t.tempo.is_finite() && t.tempo > 0.0).map_or(120.0, |t| t.tempo);
        let s = Settings { beats: block.param(BEATS), feedback: block.param(FEEDBACK), wet: block.param(WET) };
        let Some(d) = self.delay.as_mut() else { return };
        let Some([left, right]) = block.outputs::<2>(0) else { return };
        d.run(s, tempo, &mut self.memory, left, right);
    }
    fn status(&self, _input_silent: bool) -> Status {
        Status::Continue // as the C++ build: never asleep
    }
    /// The C++ build's state: `oscairn-delay-1 <beats> <feedback> <wet>`; a value out of range refuses it.
    fn load_foreign(&mut self, bytes: &[u8], params: &Params) -> Result<(), String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "not text")?;
        let rest = text.strip_prefix("oscairn-delay-1 ").ok_or("not an Oscairn Delay state")?;
        let v: Vec<f64> = rest.split_whitespace().map(str::parse).collect::<Result<_, _>>().map_err(|_| "a bad value")?;
        if v.len() != 3 || v.iter().zip(Self::PARAMS).any(|(x, p)| !x.is_finite() || *x < p.min || *x > p.max) {
            return Err("not three values in range".into());
        }
        for (x, p) in v.iter().zip(Self::PARAMS) {
            params.set(p.id, *x);
        }
        Ok(())
    }
    fn value_to_text(_id: u32, value: f64) -> Result<String, ()> {
        Ok(format!("{value:.3}"))
    }
}
