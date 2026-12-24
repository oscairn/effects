# Design: splitting effect Mode into Type and Model

Status: accepted design, 2026-12-21 (initial proposal 2026-12-20; all 8 open questions resolved by the owner on
2026-12-21, see section 6). Docs only; no code changes with this page. Builds on
[RFC 0052](https://github.com/oscairn/oscairn/blob/main/docs/rfcs/0052-models-as-library-items.md) (models as library
items, the host's item picker, `fits`, `modelsFor`).

Marking: **fact** is read from the code or the documents named; **guess** marks implementation details still to be
verified by measurement. Unless marked, a table row of "Today" is a fact and a "Becomes" row is the accepted design.

## Decisions taken (owner, 2026-12-19 to 2026-12-21)

- Every effect type has a built-in neutral model named **Oscairn**, giving built-in Oscairn models full feature parity
  with maker models. Maker emulations (Yamaha SPX Hall, REV-X Hall, ...) are models, as in MAME.
- Models are library items of type `org.oscairn.effects.<effect>-model` (`reverb-model`, `delay-model`, `eq-model`,
  `dynamics-model`, `chorus-model`, `tremolo-model`, `amp-model`, `vocoder-model`, `rotary-model`), found by type through the host's
  listing call and chosen with the host's item picker. A picker has its own id and a `fits` filter on a stepped
  parameter's integer value, e.g. `"fits":{"mode":4}`.
- Maker models ship in separate packages from this repository (`TAG_PREFIX=yamaha-v` for `org.oscairn.effects.yamaha`),
  soft-linked with `modelsFor`.
- See section 6 for the full record of all 8 owner decisions taken on 2026-12-21.

## 1. What Mode becomes

Today (fact, `plugin/src/modes.rs`, `docs/parameters.md`): each mode plugin has a stepped parameter id 1, "Mode", and
every mode lists its own parameters with id = `mode << 8 | index`, grouped by a module named after the mode. A mode is a
compiled kernel (`Category::MODES`); no mode sets a parameter default (`docs/models.md`). The modes are not all maker
emulations: Reverb 1 and Reverb 2 are Oscairn's own ports, the other modes are named after the Yamaha effect they
reproduce.

Proposal: **Mode splits in two.** The **Type** is what the effect is (Hall, Plate, Room, Stereo Delay, ...), a new
stepped parameter; its value is what the picker's `fits` filter compares. The **Model** is a library item of the
plugin's `*-model` item type, chosen with the host's picker, not a parameter. A type fixes the kind of structure and
the parameters the panel offers; a model supplies the constants, laws and wiring of one design.

Type names below are a guess unless the owner already named them (Hall, Plate, Room, Stereo Delay came from the owner).

### Reverb (`org.oscairn.effects.reverb`, item type `reverb-model`, 9 modes)

| Today (mode, kernel) | Type | Model | Parameter set (ids) |
| --- | --- | --- | --- |
| 1 Reverb 1 (`reverb1`) | Room | Oscairn (built in) | 256-266 |
| 2 Reverb 2 (`reverb2`, the default mode) | Hall | Oscairn (built in) | 512-521 |
| 3 Yamaha REV-X Hall (`hall`, "Hall A" in the prototype) | Hall | Yamaha REV-X Hall | 768-776 |
| 4 Yamaha SPX Hall (`tank::HallB`) | Hall | Yamaha SPX Hall | 1024-1034 |
| 5 Yamaha SPX Stage (`tank::StageA`) | Hall | Yamaha SPX Stage | 1280-1289 |
| 6 Yamaha R3 Hall (`tank::HallC`) | Hall | Yamaha R3 Hall | 1536-1545 |
| 7 Yamaha HD Hall (`monotank::HallD`) | Hall | Yamaha HD Hall | 1792-1800 |
| 8 Yamaha HD Room (`monotank::RoomA`) | Room | Yamaha HD Room | 2048-2056 |
| 9 Yamaha HD Plate (`monotank::PlateA`) | Plate | Yamaha HD Plate | 2304-2312 |
| none (`rev_x_room`) | Room | Yamaha REV-X Room | 2560-2568 |
| none (`comb_room`) | Room | Yamaha SPX Room, Yamaha R3 Room | 2816-2826 |
| none (`comb_room`) | Plate | Yamaha R3 Plate | 3072-3082 |
| none (`comb_room`) | Space Simulator | Oscairn (built in), Yamaha Space Simulator | 3328-3343 |
| none (`burst`) | Gated Reverb | Oscairn (built in), Yamaha Gated Reverb | 3584-3594 |
| none (`burst`) | Reverse Reverb | Oscairn (built in), Yamaha Reverse Reverb | 3840-3850 |
| none (`shimmer`) | Shimmer Reverb | Oscairn (built in), Yamaha Shimmer Reverb | 4096-4119 |
| none (`damper`) | Damper Resonance | Oscairn (built in), Yamaha Damper Resonance | 4352-4353 |
| none (`burst`) | Early Reflection | Oscairn (built in), Yamaha Early Reflection | 4608-4618 |

Neutral models per type (decision 2): **Room** uses `Reverb 1` (`reverb1`) as its neutral `Oscairn` model; **Hall**
uses `Reverb 2` (`reverb2`) as its neutral `Oscairn` model; **Plate** gets a new neutral `Oscairn` model (a dense tank
without pre-echo, built from `Reverb 2`'s building blocks). `Yamaha SPX Stage` (`tank::StageA`) uses the exact same
`TankReverb` kernel as `HallB`/`HallC` (differing only in `Fit` constants: mono spread, early-reflection offsets, and a
tighter 133.6 Hz low shelf), so there is **no separate Stage Type** — `Yamaha SPX Stage` is a model under **Hall**.

The models without a Mode have the parameter sets 10-18. The neutral models of the six new Types are the Yamaha models'
kernels with constants of our own: other delays, gains and echo patterns. The Yamaha models are the instrument's reverb
as it plays on the reverb bus, except Damper Resonance and Early Reflection, which the reverb bus does not offer and which
were measured as insertion effects. As an insertion effect, SPX Room sounds different (one summed input, fewer combs, the same signal on
both outputs), and that version is not built. How the Shimmer Reverb's late tail is built is not
known, so that part is a feedback network of our own at the measured level and decay. With these the reverb's layout has
all 16 pages a layout may have, so Damper Resonance's two controls share the Space Simulator's page, and Gated Reverb and
Reverse Reverb share one.

Damper Resonance is the ringing of a piano's strings while the dampers are up. On the instrument its Damper Control and the
sustain pedal add up, to 127 at most. These plugins take no MIDI, so the model has that sum as one parameter, Damper, and a
host or a converter sends it the pedal; left at 0, it sounds as with the pedal up.

SPX Hall's Feedback (1034) was added to a set the C++ build already had. It is the set's last id and 0 by default, and at 0
the kernel skips it, so older states sound as they did. Its step was measured on the insertion effect; on the reverb bus the
instrument's is 3 % smaller.

### Delay (`org.oscairn.effects.delay`, `delay-model`, 6 modes)

All six modes are Yamaha designs and all six kernels are in `Delay::MODES` (fact; `docs/parameters.md` still says only
mode 1 is ported, which is stale and not changed here).

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha Tempo Cross Delay (`cross::TempoCrossDelay`) | Cross Delay | Yamaha Tempo Cross Delay |
| 2 Yamaha Cross Delay | Cross Delay | Yamaha Cross Delay |
| 3 Yamaha Tempo Delay Stereo | Stereo Delay | Yamaha Tempo Delay Stereo |
| 4 Yamaha Delay LR | Stereo Delay | Yamaha Delay LR |
| 5 Yamaha Delay LCR | LCR Delay | Yamaha Delay LCR |
| 6 Yamaha Tempo Delay Mono | Mono Delay | Yamaha Tempo Delay Mono |
| none | Analog Delay | Yamaha Analog Delay Retro, Yamaha Analog Delay Modern |
| none | Control Delay | Yamaha Control Delay |
| none | Beat Repeat | Yamaha Beat Repeat |
| none | Vinyl Break | Yamaha Vinyl Break |

Neutral Oscairn model (decision 3): every Delay type gets a built-in `Oscairn` neutral model. The separate plugin
`org.oscairn.delay` (tempo-synced stereo ping-pong, 3 parameters) is the nearest starting point for Stereo Delay; the
other three types get a plain delay line with feedback and a damping filter, sharing one compiled algorithm across the
four types.

Analog Delay is the first Type that never was a Mode: its models have parameter set 7 and no legacy Mode, so Mode keeps
its range. Its neutral model and both Yamaha ones are one line per channel with the filters and a soft saturation in the
loop (`dsp/src/analog_delay.rs`).

Control Delay (parameter set 8, no Mode) is an echo whose time glides to a new value. Its neutral model reads the line
between samples; Yamaha Control Delay steps in whole samples (`dsp/src/control_delay.rs`).

Beat Repeat (parameter set 9, no Mode) loops the start of each beat (`dsp/src/beat_repeat.rs`). The instrument has four
types of it (Even, Triplet, Even+Triplet, Free) that differ only in which lengths they offer; Length has all of Free's,
which hold the others', so they are one model. Vinyl Break (set 10, no Mode) slows the sound down to a stop
(`dsp/src/vinyl_break.rs`).

### EQ (`org.oscairn.effects.eq`, `eq-model`, 4 modes)

`TwoBandEq`, `ThreeBandEq`, and `MasterEq` (all `SeriesEq<N, P>`) collapse into **one `Parametric EQ` Type** using a
fixed 8-band pool (each band has `Enabled`, `Type`, `Freq`, `Gain`, `Q`) so the UI can add/remove points by toggling
bands on/off and hiding inactive bands (decision 4). **`Yamaha VCM EQ 501`** (`FiveBandEq`, with its 3-band
parallel/feedback boost-cut network) is also a **model under `Parametric EQ`**, selecting the VCM-501 mid-band topology.

| Today | Type | Model |
| --- | --- | --- |
| *(built in)* | Parametric EQ | Oscairn (built in) |
| 1 Yamaha VCM EQ 501 (`FiveBandEq`: shelves plus 3-band parallel/feedback boost-cut network) | Parametric EQ | Yamaha VCM EQ 501 |
| 2 Two-band EQ (`TwoBandEq`, `SeriesEq`) | Parametric EQ | Yamaha 2-Band EQ |
| 3 Three-band EQ (`ThreeBandEq`, `SeriesEq`) | Parametric EQ | Yamaha 3-Band EQ |
| 4 Master EQ (`MasterEq`, `SeriesEq`, five bands in series) | Parametric EQ | Yamaha 5-Band EQ |

Neutral Oscairn model: series RBJ biquads over the 8-band pool.

A second Type, Control Filter (parameter set 6, no Mode), has a neutral model and Yamaha Control Filter: one resonant
filter, low-pass, high-pass or band-pass, played by its cutoff (`dsp/src/control_filter.rs`).

Nine more Types without a Mode have a neutral and a Yamaha model each, on the parameter sets 7 to 15: Mini Filter
(`mini_filter.rs`), Auto Wah, Touch Wah and Pedal Wah (one circuit, `wah.rs`), Dynamic Filter (the Control Filter's filter
behind the Dynamic Phaser's detector, `dynamic_sweep.rs`), Talking Modulator (`talking.rs`), Isolator (`isolator.rs`),
Stereo Optimizer (`stereo_optimizer.rs`) and Presence (`presence.rs`).

**UI**: `org.oscairn.effects.eq`'s `Layouts/` will include an interactive EQ response-curve widget (RFC 0051 Slint
widget, zero idle CPU). Live audio spectrum overlay (RTA) is tracked as a follow-up host+widget feature.

### Dynamics (`org.oscairn.effects.dynamics`, `dynamics-model`, 2 modes)

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha VCM Compressor 376 (`CircuitCompressor`) | Compressor | Yamaha VCM Compressor 376 |
| 2 Yamaha Classic Compressor (`CompressorA`) | Compressor | Yamaha Classic Compressor |
| none | Compressor | Yamaha Classic Compressor Variation (`CompressorAVariation`) |
| none | Multiband Compressor | Yamaha Multi Band Comp |
| none | Downward Compressor | Yamaha Uni Comp Down |
| none | Upward Compressor | Yamaha Uni Comp Up |
| none | Parallel Compressor | Yamaha Parallel Comp |
| none | Mid/Side Compressor | Yamaha MS EQ Compressor |
| none | Channel Strip | Yamaha Noise Gate Comp EQ |

Neutral Oscairn (decision 3): a built-in soft-knee feed-forward compressor with an RMS-free peak detector.
Multiband Compressor (parameter set 3, no Mode) has its own: Linkwitz-Riley bands that add up flat, each with that knee
(`dsp/src/multiband.rs`). The instrument's effect also has a Side Chain Input Level; it changed nothing in a render of
the insertion effect without a side chain, so it is not a parameter here.

Five more Types have no Mode either, each with a neutral model of its own and a set of its own:
- Downward Compressor (set 4) and Upward Compressor (set 5) are one kernel (`dsp/src/level_comp.rs`): a detector with an EQ
  only it hears, a threshold with a knee, a blend, a high-pass and a clipper. The instrument's two effects have a Side Chain
  Input Level as well, which is not a parameter here: these plugins have no side-chain input.
- Parallel Compressor (set 6) blends a fixed compressor of one of five characters with its input (`dsp/src/parallel.rs`).
- Mid/Side Compressor (set 7) compresses and equalizes the middle and the sides apart (`dsp/src/mid_side.rs`).
- Channel Strip (set 8) is a gate, a compressor and a three-band EQ in a row (`dsp/src/channel_strip.rs`). Its Yamaha model
  has the Classic Compressor (`dynamics.rs`) inside.

Yamaha Classic Compressor Variation shares set 2 with the Classic Compressor: it is that effect as the instrument runs it
on the Variation bus, measured at a lower working level (its threshold 4.13 dB higher).

### Tremolo & Rotary (`org.oscairn.effects.tremolo-rotary`, `tremolo-model` and `rotary-model`, 3 modes)

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha Rotary Speaker 1 (`RotarySpeaker`) | Rotary | Yamaha Rotary Speaker 1 |
| 2 Yamaha Auto Pan (`AutoPan`) | Auto Pan | Yamaha Auto Pan |
| 3 Yamaha Tremolo (`Tremolo`) | Tremolo | Yamaha Tremolo |
| none | Slice | Yamaha Slice |

Neutral Oscairn and rotary sharing (decisions 3 and 5): **Option A** — one shared `org.oscairn.effects.rotary-model`
item type backed by `org.oscairn.rotary`'s engine (`dsp/src/rotary.rs`), shared between `org.oscairn.rotary` and the
Rotary type of Tremolo & Rotary. Tremolo and Auto Pan each get a built-in `Oscairn` neutral model (an LFO amplitude and
pan modulator).

Six Types without a Mode have a neutral model each: Ring Modulator (Yamaha Ring Modulator, set 4) and Dynamic Ring
Modulator (Yamaha Dynamic Ring Modulator, set 5) in `ring_modulator.rs`, Envelope Ring Modulator (Yamaha CS Ring
Modulator, set 6, `envelope_ring.rs`), Auto Synth (Yamaha Auto Synth, set 7, `auto_synth.rs`), and Spiral Phaser and Spiral
Flanger (`spiral.rs`). The spirals share their sets: 8 for the neutral models, Yamaha Spiralizer P and Yamaha Spiralizer
F, and 9 for Yamaha Tempo Spiralizer P and Yamaha Tempo Spiralizer F, whose speed is a note.

Slice (Yamaha Slice, set 10) has one too: a gate, a fade and a pan pattern on the beat (`dsp/src/slice.rs`).

### Chorus (`org.oscairn.effects.chorus`, `chorus-model`, 5 modes)

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha G Chorus (`ChorusA`) | Chorus | Yamaha G Chorus |
| 2 Yamaha SPX Chorus (`ChorusB`) | Chorus | Yamaha SPX Chorus |
| 3 Yamaha 2 Modulator (`DualModulator`) | Dual Modulator | Yamaha 2 Modulator |
| 4 Yamaha Symphonic (`ChorusC`) | Chorus | Yamaha Symphonic |
| 5 Yamaha Ensemble Detune (`DualDetune`) | Detune | Yamaha Ensemble Detune |

Neutral Oscairn (decision 3): every type (`Chorus`, `Dual Modulator`, `Detune`) gets a built-in `Oscairn` neutral model
so built-in Oscairn models have full feature parity with maker models — no maker-only types.

Types without a legacy mode, each with a built-in `Oscairn` model: Flanger (Yamaha VCM Flanger, Yamaha Classic Flanger,
Yamaha Tempo Flanger, Yamaha Dynamic Flanger), Phaser (Yamaha VCM Phaser Stereo, Yamaha VCM Phaser Mono, Yamaha Tempo
Phaser, Yamaha Dynamic Phaser), Pitch Shifter (Yamaha Pitch Change), Tech Modulation (Yamaha Tech Modulation, set 12),
Synth Chorus (Roland Juno-106 Chorus, set 13), Pedal Chorus (Roland CE-1, set 14), Dimension (Roland SDD-320, set 15) and
Ensemble Tremolo (Yamaha GS1 Ensemble Tremolo, set 18). The built-in flanger uses the Classic model's parameters, the
built-in phaser the Stereo model's, and the models of each other type share theirs. Yamaha Tempo Phaser has set 16. Yamaha
Dynamic Flanger and Yamaha Dynamic Phaser share set 17, though their Types differ: all but one control each are the same.
Yamaha Control Flanger (set 19) is a Flanger and Yamaha Control Phaser (set 20) a Phaser: the VCM models with a control in
the place of the LFO (`control_sweep.rs`).

### Amp Chain (`org.oscairn.effects.amp-chain`, `amp-model`, 1 mode)

Mode 1 Yamaha Multi FX (`AmpChain`: compressor, distortion with pre-EQ, presence all-passes, two saturators, speaker
filter, delay) becomes type Amp, model Yamaha Multi FX. Neutral Oscairn (decision 3): built from the repository's
`overdrive` kernel (`dsp/src/overdrive.rs`) plus a speaker filter.

A second Type, Clean Combo (parameter set 2, no Mode), has a neutral model and Yamaha Jazz Combo: distortion stage,
volume and tone controls, ten cabinets, early reflections, and a chorus or vibrato (`dsp/src/clean_combo.rs`).

Two more Types without a Mode, each with a neutral model and a Yamaha one on the same parameters: Lo-Fi (set 3,
`dsp/src/lofi.rs`) and Harmonic Enhancer (set 4, `dsp/src/enhancer.rs`).

Five more amplifiers have controls of their own, so each is a Type of its own rather than a model of Amp or Clean Combo.
None was a Mode, and each has a neutral model. The first three share the cabinets of Clean Combo (`dsp/src/cabinet.rs`)
and one mono frame (`dsp/src/mono_amp.rs`):

| Type (parameter set) | Model | Kernel |
| --- | --- | --- |
| Scooped Combo (5) | Yamaha US Combo | `dsp/src/scooped_combo.rs` |
| Two-Channel Combo (6) | Yamaha British Combo | `dsp/src/two_channel_combo.rs` |
| Lead Stack (7) | Yamaha British Lead | `dsp/src/lead_stack.rs` |
| Stereo Preamp (8) | Yamaha Small Stereo, on the stages of Yamaha Multi FX | `dsp/src/stereo_preamp.rs` |
| Amp Simulator (9) | Yamaha Amp Simulator 1 | `dsp/src/amp_simulator.rs` |

Comp Distortion Delay (set 10, no Mode) is a compressor, a drive and an echo in one: its neutral model runs the neutral
Amp Simulator's drive, and Yamaha Comp Distortion Delay its own (`dsp/src/distortion_delay.rs`).

Six more Types without a Mode have a neutral and a Yamaha model each, on the parameter sets 11 to 16: Comp Distortion
(`comp_distortion.rs`), Bit Crusher (`bit_crusher.rs`), Wave Folder (`wave_folder.rs`), Modulated Drive (Yamaha Noisy,
`modulated_drive.rs`), Turntable (`turntable.rs`) and Booster (Yamaha VCM Mini Booster, `booster.rs`). They share one frame
(`insert.rs`).

Four Yamaha models join Types that were there. Yamaha Amp Simulator 2 (set 17, `amp_simulator_2.rs`) is an Amp Simulator,
Yamaha US High Gain (set 18) and Yamaha British Legend (set 7, the Lead Stack's own; Character 0 is its low sensitivity,
and Tone Shift does nothing) are Lead Stacks (`high_gain_head.rs`), and Yamaha Multi FX Full (set 19, `multi_fx.rs`) is an
Amp: the whole chain of which Yamaha Multi FX has the settings that were modelled first.
Yamaha Multi FX Full Variation shares set 19: the same chain as the instrument runs it on the Variation bus, measured at
a lower working level (0.4398 of the insertion's).

### Vocoder (`org.oscairn.effects.vocoder`, `vocoder-model`)

Made after this design, so it never had a Mode. It is one effect, so it has no Type parameter either: its state and its
items name Type 0, "Vocoder", and its picker has no filter. The neutral model and Yamaha Vocoder share parameter set 1
(`dsp/src/vocoder.rs`). It is the only plugin with a second input port: the kernel gets it through `Kernel::side`, one
block before each `process`, and `Category::AUDIO_INPUTS` names the ports.

### Oscairn Rotary (`org.oscairn.rotary`, `rotary-model`)

Not a mode plugin: parameter id 1 "Model" (0-255) already picks a model by index (`docs/models.md`).

| Today (index) | Becomes |
| --- | --- |
| 0 Neutral (built in, id `org.oscairn.rotary.neutral`; the ids `.default` and `.setbfree` also name it) | built-in model **Oscairn** |
| 1 Custom (`Models/custom.json`) | an item shipped in the effects package's own library part (maker-neutral) |
| 2, 3, 4 Yamaha VCM Studio, Classic, Overdrive (`Models-Yamaha/*.json`) | items of `org.oscairn.effects.yamaha` |
| 5 and up: user models in filename order | items in the user's library; no index mapping survives (see section 2) |

## 2. Parameters and saved states

**Ids never move** (fact: `docs/parameters.md`, RFC 0043): states keep values by id, and `tests/states/README.md` records
that the state format (`oscairn-effects-1 <plugin id>` then `id=value` lines) has not changed since 0.1.0, with Mode's
range only growing.

Proposal:

- id 1 stays, flagged hidden (`CLAP_PARAM_IS_HIDDEN`; the rotary's old speed control, id 2, is the precedent), named
  "Mode (legacy)". Reading it never changes. Writing it, by state or by automation, applies the mapping below.
- A new stepped parameter **Type** takes the first free id. In the mode plugins ids 2-255 are unused (guess: the id
  space is `mode << 8 | index` and mode 0 holds only id 1; check against `tables.rs` before use). Its value is what
  `fits` compares: `"fits":{"type":2}`. Values are assigned once and never renumbered.
- **Fixed per-Type parameter set** (decision 6): for now, each Type defines a fixed parameter set and models do not
  add or remove parameters. Because we are rebuilding the library before public release (decision 1), strict pre-public
  state compatibility does not block giving each Type a clean parameter set (such as `Parametric EQ`'s fixed 8-band
  pool). Model-declared parameters are deferred.

### Old state to (type, model)

A state from a published version carries id 1 = mode number N and every mode's parameters. On load (`load` for the SDK's
state, `load_foreign` for the C++ build's) and on a write to id 1:

1. map N through the table of section 1 to (type, model id);
2. set Type; set the plugin's choice for the picker to that model (`{picker, type, id, sha256}`);
3. leave every other parameter value as saved.

An unknown N keeps the default, as `load_foreign` does today (fact: "an unknown mode keeps the default mode"). New
states carry a body (state version 2, guess for the number) holding the choice per picker; a state without that body is
an old state and takes the table. Id 1 is still written (the legacy number of the chosen model, when it has one) so a
state opens in an older build (guess: worth it; costs nothing).

Reverb default is mode 2 (Reverb 2), so a default instance becomes Hall/Oscairn.

### Sounding the same

Fact: `release/release.conf` claims, per plugin, the oldest version whose states still open and render the same
(`OPENS_STATE_FROM`): reverb 0.5.2, eq 0.1.2, delay 0.2.0, dynamics 0.3.1, tremolo-rotary 0.2.0, chorus 0.2.4,
amp-chain 0.2.2, `org.oscairn.delay` 0.1.0; and `plugin/tests/states.rs` loads every state in `tests/states/` and
compares its render with the digest the published build wrote (relative 1e-4). Pins:

- The mapping table is a test: every mode of every plugin has a row, and each (type, model) it names exists. The states
  test then proves the sound when the maker package is installed.
- **Fallback + report when a maker package is absent (decision 1).** With the Yamaha package absent, a state naming a
  Yamaha model falls back to the type's `Oscairn` neutral model, and the host reports the item missing (RFC 0052,
  "Which item a state gets", step 4). Because we are rebuilding the library before public release, strict pre-public
  state compatibility does not block the clean Type + Model split.
- The state names the item by `{type, id, sha256}`. For migrated states the sha256 is the one of the item as first
  released (a test pins it); the id of a Yamaha item is the old model id string where one exists (for the rotary,
  `org.oscairn.rotary.yamaha-vcm-studio`, 36 bytes, inside the 64-byte limit), so no id table is needed there.
- Rotary states: versions 1-3 (empty body) select by index in the shipped order 0-4, as `docs/models.md` records, so the
  table above applies; version 4 names the model by id string, which maps one to one to the item id. An index of 5 or
  more named a user model by filename order; it cannot be resolved without the old folder scan and falls to Oscairn
  with the item reported missing.
- The rotary's Model parameter (id 1) stays hidden for the same reason the Mode does; RFC 0052 notes a CLAP parameter
  with a list that changes at run time is a poor fit.

### Performance converter

`oscairn/performance-converter` will be updated in lockstep with each Type + Model migration — including mapping
`Yamaha SPX Stage` to the `Hall` Type's `Yamaha SPX Stage` model, and mapping Yamaha 2/3/5-band EQs plus
`Yamaha VCM EQ 501` to the unified `Parametric EQ` Type's corresponding Yamaha models.

## 3. Model data format per effect type

Evidence in the prototype (`proto-bench/`, `dsp/src/graph.rs`):
only **rotary laws** and **two reverbs, REV-X Hall (Hall A) and SPX Hall (Hall B)**, were put in data. Everything else
below is a guess about the same method and is marked.

### What the prototype showed

- The engine (`dsp/src/graph.rs`) reads a text file: tables, lines (delay lengths in samples at the file's rate),
  inputs, a **mapping program** (registers, interpolation, filter designs, `ramp` slots gliding over 2 ms per sample)
  that turns the effect's parameters into slot values when they change, and a list of **nodes**.
- Nodes run in file order, each over a chunk of a 128-frame block; a chunk is no longer than the shortest delay read
  before its line is pushed, so feedback loops of any delay run.
- **Data**: topology, delay lengths, constants, tables, the parameter mapping, which fused node is used where.
- **Stays compiled**: the node loops. Fused nodes in the engine: all-pass chain (`ApN`), multi-tap (`MTap`),
  first-order filter chain (`FoN`), loop (`LoopF`), delay (`Dly`), nested all-pass (`Nest`), output filter (`OutF`),
  plus the unfused arithmetic nodes. A plain-nodes version of Hall A exists for comparison.
- Files: `hall-fused-48000.graph` 347 lines, `hall-plain-48000.graph` 413, `hallb-48000.graph` 314. Names say 48000:
  the file holds a rate and sample lengths, so a model for another rate needs a file per rate or lengths in seconds
  (guess: seconds, rounded by the loader as the compiled kernels do; not designed).
- Equality: the driver `sweep` compares the compiled Hall A with the graph over 60 random settings changes at odd
  block sizes, printing the count of differing samples and the largest difference; `sweepb` does the same for Hall B.
  The commit says "equal over a sweep" for both. I did not rerun them for this page: unverified here.

### Cost evidence (FANTOM-0, 2026-12-19)

`bench 20000`, 128-frame blocks at 48 kHz, ns per block, median, run through the owner's scripts on the test unit with
the unit's Oscairn left running (load average 2.4-2.6 before). A block is 2667 us of audio, so 92 us is 3.5 %.

| Case | Compiled | Data | Difference |
| --- | --- | --- | --- |
| rotary Studio | 112 843 | 114 395 | +1.4 % |
| rotary Classic | 118 390 | 117 534 | -0.7 % |
| rotary Overdrive | 153 841 | 154 703 | +0.6 % |
| Hall A (REV-X Hall) | 92 455 | 91 908 fused; 95 665 plain nodes | -0.6 % fused; +3.5 % plain |
| Hall B (SPX Hall) | 78 322 | 88 822 fused | +13.4 % (10.5 us) |

The graph rings are 104 960 floats at chunk 128 (printed by the bench). Single runs on a loaded unit: read differences
of one or two percent as noise (I have no repeat of the run). No Mac or CI number exists; the repository's own gate
(`tests/cost-gate.sh`) counts instructions on arm64 Linux for cortex-a53 and fails above +2 % over its baseline, so a
data model that costs +13 % cannot pass it unchanged. Decision 7: keep data-model CPU cost as close as possible to
compiled constants and optimize where possible rather than relaxing the budget.

Not measured: memory growth, `activate` time (parsing a graph), and whether the engine's allocation at activate is
acceptable beside the `no_std`, zero-allocation `dsp` crate (CI builds `oscairn-effects-dsp` for `thumbv7em-none-eabihf`
with `libm`; the graph engine in the prototype has `Vec`s, so it would sit in the plugin crate or behind a feature).

### Per type (proposal)

| Type | Data in the model file | Stays compiled |
| --- | --- | --- |
| Reverb (tank, hall, room, plate) | the graph: lines, taps, tables, mapping program (proven for Hall A and B) | the fused nodes; Reverb 1 and Reverb 2 stay compiled as Oscairn models |
| Rotary | `defaults`, `Model`, `Cabinet`, `laws` as `docs/rotary-model.schema.json` (fact: already data) | the rotor, Doppler and cabinet kernel |
| Delay (guess) | line count, tap positions, time law (tempo or ms table), feedback law, filters | delay line with interpolation, tempo mapping |
| EQ (guess) | band list, topology selector (series 8-band pool or VCM-501 3-band parallel/feedback mid network), frequency/gain/Q laws, design rate | biquad cascade, VCM-501 mid-band network, rate matching |
| Dynamics (guess) | knee, time constants, gain table (CompressorA holds a 513-point table and 16-bit quantized coefficients), emphasis shelf | detector and gain stage |
| Chorus, Tremolo (guess) | LFO shapes, tap offsets, wet gains, feedback arrangement | modulated delay, LFO |
| Amp (guess) | stage order and constants | saturators with memory, filters |

A model item is a folder (RFC 0052): `<kind>.json` (format `org.oscairn.effects.<effect>-model`, `version`, `name`,
`type`, `params` naming its parameter set, `fits`) and, for graph models, a graph file. The host hashes the whole folder.
Reading is strict as `plugin/src/rotary_model.rs` is (size cap, no unknown fields, finite in-range values), and one
schema per item type sits in `docs/`, checked against the shipped files by a test as `rotary_docs.rs` does now.

### The bridge for models not in data yet

A maker item whose algorithm is still compiled names the kernel: `"kernel": "tank-hall-b"` and a constants block (the
reverbs' tank family already has "one structure, with constants per mode", `dsp/src/tank.rs`). This lets the packages
and the picker ship before every algorithm is data, and makes each later conversion a model file change with an
unchanged id; once a model's data version lands, its compiled maker kernel can be removed from the effects binary.

## 4. Packaging

**`org.oscairn.effects`** (today `PACKAGE_ID` in `release/release.conf`, `TAG_PREFIX=v`, version 0.4.1): holds the
plugins, their layouts, the type declarations in a required `library` part with only `Types/` (RFC 0052: the type is
known with every model part off), the neutral items that are data (the rotary's Custom), and the compiled Oscairn
models. It declares the nine types `org.oscairn.effects.<kind>-model` (suffix lengths in RFC 0052, all within the
16-character limit). Layouts gain an `item-picker` element per plugin (`"type"`, `"filter": {"field": "type", "param":
<Type id>}`, `none` default `Oscairn`).

**`org.oscairn.effects.yamaha`**: holds every Yamaha model (`Models-Yamaha/` moves in as the rotary's three, plus the
reverb, delay, EQ, dynamics, chorus, tremolo and amp models as they are made). `TAG_PREFIX=yamaha-v` (decision 8, e.g.
`yamaha-v0.1.0`), `modelsFor` `org.oscairn.effects`, no build parts, no plugin check, its items validated by the types'
schemas. Released from this repository.

**`org.oscairn.effects.roland`**: the same for the Roland models (`Models-Roland/`, `release/models/roland.conf`,
`TAG_PREFIX=roland-`, tags `roland-v...`).

What the repository needs (facts about today's setup):

- `release/manifest.py` reads only `release/release.conf` (line 17) and takes `tag dist sdk`; the release workflow
  sources the same file and builds on a tag `v*`. A second package needs a second config and a manifest run that does
  not build plugins. `tag: ['v*']` does not match `yamaha-v1.0.0`, so the plugin release does not fire on the model
  tag, and a new workflow (or a switch in the existing one) handles the model tag.
- The current asset parts `org.oscairn.rotary.models` and `.models-yamaha` (`ASSET_PARTS` in `release.conf`, 1.0.0,
  attached to `org.oscairn.rotary`) are the old route (`oscairn.assets` `library_root`). They stay for one release for
  hosts without draft 5, then go (guess).
- The Yamaha trademark notice stays on the Yamaha package's page, as `docs/models.md` has it now.

## 5. Slices

Each is one pull request, in this order, with tests that fail with the code broken. The host's side (RFC 0052 slices 1,
2, 9-12: listing, `oscairn.item-choice`, `item-picker`) is not built; slices 1-3 do not need it, 5 and later do.

1. **Type parameter and the legacy mapping, no behavior change.** Add Type (new id), hide Mode, the table of section 1 as
   code, apply it in `load`, `load_foreign` and on a write to id 1; `docs/parameters.md` and `plugin/tests/docs.rs`
   updated. Done when: the table test covers every mode of every plugin; `plugin/tests/states.rs` passes with no change
   to any `.render` digest; `effects-compare` cases in CI still pass; every parameter id that exists today exists with
   the same fields.
2. **Model registry in code.** One `(type, model id, name, parameter set, kernel)` list replaces `Category::MODES`;
   the plugin plays through it; the choice is kept in the plugin and in a state body. Done when: same as 1, plus a
   test that a state body round-trips and that an old state and its migrated body render the same.
3. **Types package part.** The `library` part with `Types/` for the nine types; `manifest.py`, `release.yml` and
   `release/check_deps.py` handle it; the PR's release dry run builds it. Done when: the dry-run manifest lists the
   part and the types' IDs and suffixes pass the length rule.
4. **The Yamaha package, with the rotary models only.** Second release config, a manifest run for it, tag `yamaha-v...`,
   `modelsFor`, `Models-Yamaha/` moved in as folders with an info id equal to the old id, a dry-run workflow. Done when:
   a dry run uploads its manifest and zip; the old asset-part test (`rotary_models.rs`) still passes against the moved
   files; the plugin release is unchanged by a tag of the other package.
5. **Rotary on the picker.** `item-picker` in the layout, `oscairn.item-choice` (`set_item`, `get_item`), state version 5
   with `{picker, type, id, sha256}`, Neutral renamed Oscairn, Model parameter hidden, listing by `item_count`, with the
   folder scan kept for hosts without draft 5. Done when: states of versions 1-4 load to the same render
   (`rotary_golden.bin`, `rotary_models.rs`); a missing Yamaha item loads Oscairn and reports it; blocked on RFC 0052
   slices 1, 2, 9-11.
6. **Reverb on the picker, models still compiled** (the kernel bridge). Reverb layout, per-picker `fits` on Type, the
   reverb models as bridge items in the Yamaha package. Done when: every state in `tests/states/org.oscairn.effects.reverb`
   renders as before with the package installed, and with it absent the load reports the missing models.
7. **Graph engine and Hall A, Hall B as data.** The engine from the prototype in the plugin crate with its allocation at
   `activate`; the two reverb models as graph files replace their bridge items. Done when: the sweep tests pass in CI
   (stated tolerance, which must be set; the prototype's is the printed maximum difference), and the cost on the
   FANTOM at `bench 20000` is optimized as close as possible to compiled constants (decision 7; measured +13.4 % for
   Hall B before optimization).
8. **The other reverb kernels as data** (Stage A, Hall C, Hall D, Room A, Plate A), one PR per kernel family. Done when:
   as 7 for each.
9. **Delay, EQ, Dynamics, Chorus, Tremolo & Rotary, Amp Chain on the picker**, one PR per plugin, each as slice 6, then
   its models as data in later PRs, with `oscairn/performance-converter` updated in lockstep for each migration. The EQ
   slice unifies `Parametric EQ` (8-band pool + VCM-501 model) and adds the interactive EQ response-curve widget in
   `org.oscairn.effects.eq`'s `Layouts/` (RFC 0051 Slint widget, zero idle CPU; live RTA spectrum overlay tracked as a
   follow-up). Done when: as 6 for each plugin's `tests/states` folder.
10. **New Oscairn models** where none exists (Plate; every delay type; Parametric EQ; compressor; every chorus type;
    tremolo and auto pan; amp), one PR per type: new algorithms, not migration. Done when: each has its own tests and
    docs, and never changes a migrated state's sound.
11. **Retire the old route.** Drop `ASSET_PARTS`, the old folder scan and the legacy Mode writes after the compatibility
    window the owner sets. Done when: `OPENS_STATE_FROM` is re-claimed with the states test still passing.

Slices 7 and 8 are the only ones that touch DSP code; slice 10 is the only one that adds sound.

## 6. Recorded decisions (owner, 2026-12-21)

1. **Legacy state compatibility on Type/Model split (Q1):** Accept fallback to the type's `Oscairn` neutral model plus a
   missing-item report when a maker package is absent. We are rebuilding the library before public release, so strict
   pre-public state compatibility does not block the clean Type + Model design.
2. **Reverb Types & Models (Q2):**
   - **Q2a:** `Reverb 2` becomes the neutral `Oscairn` model for **Hall**, `Reverb 1` becomes the neutral `Oscairn`
     model for **Room**, and **Plate** gets a new neutral `Oscairn` model.
   - **Q2b:** `Yamaha SPX Stage` (`StageA`) uses the exact same `TankReverb` kernel as `HallB`/`HallC` (differing only
     in `Fit` constants: mono spread, early-reflection offsets, tighter 133.6 Hz low shelf), so there is **no separate
     Stage Type** — `Yamaha SPX Stage` is a model under **Hall**.
3. **Oscairn neutral models (Q3):** **Every Type gets an `Oscairn` neutral model** so built-in Oscairn models have full
   feature parity with maker models.
4. **EQ Types & Models (Q4):**
   - Collapse `TwoBandEq`, `ThreeBandEq`, and `MasterEq` (all `SeriesEq<N, P>`) into **one `Parametric EQ` Type** using
     a fixed 8-band pool (each band has `Enabled`, `Type`, `Freq`, `Gain`, `Q`) so the UI can add/remove points by
     toggling bands on/off and hiding inactive bands; includes an `Oscairn` neutral model plus Yamaha 2-band, 3-band, and
     5-band models.
   - **`Yamaha VCM EQ 501`** (`FiveBandEq`, with its 3-band parallel/feedback boost-cut network) is a **model under
     `Parametric EQ`** (selecting the VCM-501 mid-band topology).
   - **UI:** Build an interactive EQ response-curve widget in `org.oscairn.effects.eq`'s `Layouts/` (RFC 0051 Slint
     widget, zero idle CPU); track live audio spectrum overlay (RTA) as a follow-up host+widget feature.
5. **Rotary model type sharing (Q5):** **Option A** — one shared `org.oscairn.effects.rotary-model` item type backed by
   `org.oscairn.rotary`'s engine.
6. **Per-Type parameter sets (Q6):** **Fixed per-Type parameter set** for now (models do not add or remove parameters).
7. **Data-driven model CPU cost (Q7):** Keep data-model cost as close as possible to compiled constants and optimize
   where possible.
8. **Yamaha model package tag prefix (Q8):** **`yamaha-v`** (e.g. `yamaha-v0.1.0` for `org.oscairn.effects.yamaha`).
