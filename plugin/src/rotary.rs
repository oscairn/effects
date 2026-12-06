// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Rotary: a rotary speaker for the organ chain (organ -> drive -> rotary). The kernel is
//! `oscairn-effects-dsp`'s `rotary`; this is the CLAP glue: the parameter table, the block's values into the
//! kernel's table, and the memory declaration.
//!
//! The model parameter is the stock preset: model 0 is setBfree's voicing (the rotor radii, the shape of each
//! rotor's pattern and the cabinet's resonance), model 1 Custom the neutral one, models 2-4 the measured Yamaha VCM
//! Rotary Speaker's types Studio, Classic and Overdrive. The panel controls are live in every model. A model also sets the defaults of the
//! rotor speeds and times and the Crossover (`MODEL_DEFAULTS`): loading one sets those nine parameters to its
//! values, reports them as their defaults (`param_default`) and asks the host to read the parameters again; a saved
//! state keeps its edited values.
//!
//! Speed is two states, Slow and Fast, as the organ's half-moon switch has it, so a pedal or the mod wheel can
//! drive it; Stop is its own switch. Before version 3 one stepped control held all three (0 Stop, 1 Slow, 2 Fast):
//! it stays, hidden, so an assignment made to it still plays, and it sets the two new ones.
use crate::denormals::Ftz;
use oscairn_effects_dsp::rotary::Rotary;
use oscairn_effects_dsp::MAX_PARAMS;
use oscairn_plugin::clap_sys::ext::params::{CLAP_PARAM_RESCAN_INFO, CLAP_PARAM_RESCAN_VALUES};
use oscairn_plugin::sys::oscairn_role::OSCAIRN_ROLE_MIX;
use oscairn_plugin::{AudioPort, Block, Descriptor, Event, Host, Memory, Param, Params, Plugin, Status};

const MODEL: u32 = 1;
/// The old three-state speed control (0 Stop, 1 Slow, 2 Fast), hidden since version 3.
const OLD_SPEED: u32 = 2;
/// The first of the nine parameters a model sets: Horn Slow, Horn Fast, Horn Accel, Horn Brake, Drum Slow, Drum
/// Fast, Drum Accel, Drum Brake, Crossover (ids 5-13).
const ROTOR_FIRST: u32 = 5;
const SPEED: u32 = 24;
const STOP: u32 = 25;

/// Each model's rotor speeds (Hz), time constants (s) and Crossover (Hz), in the order of ids 5-13. setBfree and
/// Custom have setBfree's speeds and times (b_whirl/whirl.c, initValues), taken from Herrera, Hanson and Abel,
/// "Discrete Time Emulation of the Leslie Speaker" (AES 127th Convention, 2009); its drum slow 0.6 Hz replaces the
/// paper's doubtful 0.101 Hz. HammondWiki's LeslieRotationSpeed gives 400/48 RPM (horn) and 342/40 RPM (drum), near
/// them. Their Crossover is the panel's 800 Hz.
const SETBFREE: [f64; 9] = [0.672, 7.056, 0.161, 0.321, 0.6, 5.955, 4.127, 1.371, 800.0];
/// Yamaha VCM: the reference's type Studio defaults (Rotor and Horn Speed Slow and Fast 64: 44.8, 45.4, 373.5 and
/// 413.8 rpm, measured within 0.2% in its renders), the time constants measured at its acceleration and
/// deceleration multipliers (horn x1.30 at its default 83, drum x1.00 at 64): horn 1 / (0.56 x 1.30) and
/// 1 / (0.919 x 1.30) s, drum 1 / 0.12 and 1 / 0.228 s; Crossover 400 Hz, the corner its band filters are scaled
/// from (data/measurements/vcm-rotary/README.md). Types Classic and Overdrive have the same speeds and times
/// (data/measurements/vcm-rotary-gaps/README.md).
const VCM: [f64; 9] = [45.4 / 60.0, 413.8 / 60.0, 1.0 / (0.56 * 1.3), 1.0 / (0.919 * 1.3), 44.8 / 60.0, 373.5 / 60.0, 1.0 / 0.12, 1.0 / 0.228, 400.0];
const MODEL_DEFAULTS: [[f64; 9]; 5] = [SETBFREE, SETBFREE, VCM, VCM, VCM];

pub struct OscairnRotary {
    rotary: Option<Rotary>,
    memory: Vec<f32>,
    host: Host,
    /// The model whose rotor values are the defaults.
    model: usize,
    /// The rescan flags owed to the host, sent from the main thread.
    rescan: u32,
}

fn model_index(value: f64) -> usize {
    (value.round().max(0.0) as usize).min(MODEL_DEFAULTS.len() - 1)
}

/// The old three-state speed into Speed and Stop.
fn set_from_old_speed(params: &Params, old: f64) {
    params.set(SPEED, if old.round() >= 2.0 { 1.0 } else { 0.0 });
    params.set(STOP, if old.round() <= 0.0 { 1.0 } else { 0.0 });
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
        Param::new(1, "Model", 0.0, 4.0, 0.0)
            .labels(&["setBfree", "Custom", "Yamaha VCM Studio", "Yamaha VCM Classic", "Yamaha VCM Overdrive"])
            .module("Model")
            .priority(1),
        Param::new(OLD_SPEED, "Speed (Stop/Slow/Fast)", 0.0, 2.0, 1.0).labels(&["Stop", "Slow", "Fast"]).module("Speed").hidden(),
        Param::new(3, "Horn Level", 0.0, 1.0, 0.8).module("Horn").priority(3),
        Param::new(4, "Drum Level", 0.0, 1.0, 0.8).module("Drum").priority(4),
        // The rotor speeds (Hz), time constants (s) and Crossover: these defaults are model 0's (`MODEL_DEFAULTS`);
        // the loaded model's are reported through `param_default`.
        Param::new(5, "Horn Slow", 0.2, 4.0, 0.672).unit("Hz").module("Horn").priority(5),
        Param::new(6, "Horn Fast", 2.0, 14.0, 7.056).unit("Hz").module("Horn").priority(6),
        Param::new(7, "Horn Accel", 0.05, 40.0, 0.161).unit("s").module("Horn").priority(7),
        Param::new(8, "Horn Brake", 0.05, 40.0, 0.321).unit("s").module("Horn").priority(8),
        Param::new(9, "Drum Slow", 0.1, 2.0, 0.6).unit("Hz").module("Drum").priority(9),
        Param::new(10, "Drum Fast", 0.5, 13.0, 5.955).unit("Hz").module("Drum").priority(10),
        Param::new(11, "Drum Accel", 0.05, 40.0, 4.127).unit("s").module("Drum").priority(11),
        Param::new(12, "Drum Brake", 0.05, 40.0, 1.371).unit("s").module("Drum").priority(12),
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
        Param::new(SPEED, "Speed", 0.0, 1.0, 0.0).labels(&["Slow", "Fast"]).module("Speed").priority(2),
        Param::new(STOP, "Stop", 0.0, 1.0, 0.0).labels(&["Off", "On"]).module("Speed").priority(24),
        // The background noise of a model with a measured cabinet (Yamaha VCM); off at -120 dB.
        Param::new(26, "Noise", -120.0, 0.0, -120.0).unit("dB").module("Output").priority(25),
    ];
    const AUDIO_INPUTS: &'static [AudioPort] = &[AudioPort { name: "Input", channels: 2 }];
    const AUDIO_OUTPUTS: &'static [AudioPort] = &[AudioPort { name: "Output", channels: 2 }];
    const DECLARES_MEMORY: bool = true;
    /// Version 2 adds the drive parameters (ids 21-23); a version 1 state, which does not name them, loads
    /// with the drive at 0 (their defaults). Version 3 splits the speed control into Speed (Slow/Fast, id 24) and
    /// Stop (id 25); an older state's speed control sets them.
    const STATE_VERSION: u32 = 3;

    fn new(host: Host) -> Self {
        OscairnRotary { rotary: None, memory: Vec::new(), host, model: 0, rescan: 0 }
    }
    fn event(&mut self, event: &Event, block: &mut Block) {
        let Event::Param { id, value, .. } = *event else { return };
        match id {
            // A model load: its rotor values, as values and as defaults.
            MODEL if model_index(value) != self.model => {
                self.model = model_index(value);
                for (i, &v) in MODEL_DEFAULTS[self.model].iter().enumerate() {
                    block.params().set(ROTOR_FIRST + i as u32, v);
                }
                self.rescan |= CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES;
                self.host.request_callback();
            }
            OLD_SPEED => {
                let params = block.params();
                let before = (params.get(SPEED), params.get(STOP));
                set_from_old_speed(params, value);
                // A wheel on the old control sends many values; only a change of state is worth a rescan.
                if before != (params.get(SPEED), params.get(STOP)) {
                    self.rescan |= CLAP_PARAM_RESCAN_VALUES;
                    self.host.request_callback();
                }
            }
            _ => {}
        }
    }
    fn on_main_thread(&mut self) {
        if self.rescan != 0 {
            self.host.rescan_params(std::mem::take(&mut self.rescan));
        }
    }
    fn param_default(&self, id: u32) -> Option<f64> {
        let i = id.checked_sub(ROTOR_FIRST)? as usize;
        MODEL_DEFAULTS[self.model].get(i).copied()
    }
    fn load(&mut self, version: u32, _body: &[u8], params: &Params) -> Result<(), String> {
        if version < 3 {
            set_from_old_speed(params, params.get(OLD_SPEED));
        }
        // The state's own rotor values stay; the defaults are its model's.
        let model = model_index(params.get(MODEL));
        if model != self.model {
            self.model = model;
            self.host.rescan_params(CLAP_PARAM_RESCAN_INFO);
        }
        Ok(())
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
        // The kernel's speed control is the three states: 0 Stop, 1 Slow, 2 Fast.
        params[oscairn_effects_dsp::rotary::SPEED] = if block.param(STOP) >= 0.5 { 0.0 } else { 1.0 + block.param(SPEED).round() as f32 };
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
