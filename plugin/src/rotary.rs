// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary: a rotary speaker for the organ chain (organ -> drive -> rotary). The kernel is
//! `oscairn-effects-dsp`'s `rotary`; this is the CLAP glue: the parameter table, the block's values into the
//! kernel's table, and the memory declaration.
//!
//! The model parameter is the stock preset: models 0-2 are the fixed voicings (the rotor radii, the shape of each
//! rotor's pattern and the cabinet's resonance), model 3 Custom the neutral one. The panel controls are live in
//! every model. The speed control is stepped (0 Stop, 1 Slow, 2 Fast), as the organ's half-moon switch has it, and
//! a part control can drive it too.
use crate::denormals::Ftz;
use oscairn_effects_dsp::rotary::Rotary;
use oscairn_effects_dsp::MAX_PARAMS;
use oscairn_plugin::sys::oscairn_role::OSCAIRN_ROLE_MIX;
use oscairn_plugin::{AudioPort, Block, Descriptor, Host, Memory, Param, Plugin, Status};

pub struct OscairnRotary {
    rotary: Option<Rotary>,
    memory: Vec<f32>,
}

impl Plugin for OscairnRotary {
    const DESCRIPTOR: Descriptor = Descriptor {
        id: c"org.oscairn.rotary",
        name: c"Oscairn Rotary",
        vendor: c"Oscairn",
        url: c"https://github.com/oscairn/effects",
        version: c"0.1.0",
        description: c"A rotary speaker: horn and drum rotors, Doppler and amplitude modulation, a cabinet tone",
        features: &[c"audio-effect", c"rotary", c"stereo"],
    };
    const PARAMS: &'static [Param] = &[
        Param::new(1, "Model", 0.0, 1.0, 0.0).labels(&["setBfree", "Custom"]).module("Model").priority(1),
        Param::new(2, "Speed", 0.0, 2.0, 1.0).labels(&["Stop", "Slow", "Fast"]).module("Speed").priority(2),
        Param::new(3, "Horn Level", 0.0, 1.0, 0.8).module("Horn").priority(3),
        Param::new(4, "Drum Level", 0.0, 1.0, 0.8).module("Drum").priority(4),
        // The rotor speeds (Hz) and time constants (s) default to setBfree's (b_whirl/whirl.c, initValues), taken
        // from Herrera, Hanson and Abel, "Discrete Time Emulation of the Leslie Speaker" (AES 127th Convention,
        // 2009); its drum slow 0.6 Hz replaces the paper's doubtful 0.101 Hz. HammondWiki's LeslieRotationSpeed
        // gives 400/48 RPM (horn) and 342/40 RPM (drum), near them.
        Param::new(5, "Horn Slow", 0.2, 4.0, 0.672).unit("Hz").module("Horn").priority(5),
        Param::new(6, "Horn Fast", 2.0, 12.0, 7.056).unit("Hz").module("Horn").priority(6),
        Param::new(7, "Horn Accel", 0.05, 10.0, 0.161).unit("s").module("Horn").priority(7),
        Param::new(8, "Horn Brake", 0.05, 10.0, 0.321).unit("s").module("Horn").priority(8),
        Param::new(9, "Drum Slow", 0.1, 2.0, 0.6).unit("Hz").module("Drum").priority(9),
        Param::new(10, "Drum Fast", 0.5, 8.0, 5.955).unit("Hz").module("Drum").priority(10),
        Param::new(11, "Drum Accel", 0.05, 10.0, 4.127).unit("s").module("Drum").priority(11),
        Param::new(12, "Drum Brake", 0.05, 10.0, 1.371).unit("s").module("Drum").priority(12),
        Param::new(13, "Crossover", 200.0, 2000.0, 800.0).unit("Hz").module("Crossover").priority(13),
        Param::new(14, "Doppler", 0.0, 1.0, 0.7).module("Modulation").priority(14),
        Param::new(15, "AM", 0.0, 1.0, 0.7).module("Modulation").priority(15),
        // The default mic distance is setBfree's (b_whirl/whirl.c, initValues: `micDistCm = 42.0`, line 91).
        Param::new(16, "Mic Distance", 0.1, 3.0, 0.42).unit("m").module("Mic").priority(16),
        Param::new(17, "Mic Angle", 0.0, 180.0, 90.0).unit("deg").module("Mic").priority(17),
        Param::new(18, "Tone", 0.0, 1.0, 0.5).module("Tone").priority(18),
        Param::new(19, "Mix", 0.0, 1.0, 1.0).role(OSCAIRN_ROLE_MIX).module("Output").priority(19),
        Param::new(20, "Output", -60.0, 12.0, 0.0).unit("dB").module("Output").priority(20),
        Param::new(21, "Drive", 0.0, 1.0, 0.0).module("Drive").priority(21),
        Param::new(22, "Drive Horn", 0.0, 2.0, 1.0).module("Drive").priority(22),
        Param::new(23, "Drive Rotor", 0.0, 2.0, 1.0).module("Drive").priority(23),
    ];
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;
    /// Version 2 adds the drive parameters (ids 21-23); a version 1 state, which does not name them, loads
    /// with the drive at 0 (their defaults).
    const STATE_VERSION: u32 = 2;

    fn new(_host: Host) -> Self {
        OscairnRotary { rotary: None, memory: Vec::new() }
    }
    fn activate(&mut self, rate: f64, _max_frames: u32) {
        let mut rotary = Rotary::new(rate);
        self.memory = vec![0.0; Rotary::memory(rate)];
        rotary.clear(&mut self.memory);
        self.rotary = Some(rotary);
    }
    fn deactivate(&mut self) {
        self.rotary = None;
        self.memory = Vec::new();
    }
    fn reset(&mut self) {
        if let Some(rotary) = self.rotary.as_mut() {
            rotary.clear(&mut self.memory);
        }
    }
    fn render(&mut self, block: &mut Block) {
        let _ftz = Ftz::new();
        let Some(rotary) = self.rotary.as_mut() else { return };
        let mut params = [0.0f32; MAX_PARAMS];
        for (i, param) in Self::PARAMS.iter().enumerate() {
            params[i] = block.param(param.id) as f32;
        }
        let Some([left, right]) = block.outputs::<2>(0) else { return };
        // Quiet and nothing coming in: the output is silence, and a host honoring CLAP_PROCESS_SLEEP would not
        // have made this call.
        if rotary.quiet() && left.iter().chain(right.iter()).all(|&x| x == 0.0) {
            return;
        }
        rotary.run(&params, &mut self.memory, left, right);
    }
    fn status(&self, input_silent: bool) -> Status {
        // The rotors stand still while it sleeps; nothing is heard of them then.
        if input_silent && self.rotary.as_ref().is_some_and(|r| r.quiet()) {
            Status::Sleep
        } else {
            Status::Continue
        }
    }
    fn memory(&self, rate: f64, _max_frames: u32) -> Option<Memory> {
        Some(Memory { shared_bytes: 0, context_bytes: (std::mem::size_of::<Self>() + 4 * Rotary::memory(rate)) as u64, asset_bytes: 0 })
    }
}
