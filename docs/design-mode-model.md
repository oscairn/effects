# Design: splitting effect Mode into Type and Model

Status: proposal, 2026-12-20. Docs only; no code changes with this page. Builds on
[RFC 0052](https://github.com/oscairn/oscairn/blob/main/docs/rfcs/0052-models-as-library-items.md) (models as library
items, the host's item picker, `fits`, `modelsFor`), which is itself not built yet.

Marking: **fact** is read from the code or the documents named; **guess** is mine and needs the owner or a measurement.
Unless marked, a table row of "Today" is a fact and a "Becomes" row is a proposal.

## Decisions taken (owner, 2026-12-19/20)

- Every effect type has a built-in neutral model named **Oscairn**. Maker emulations (Yamaha SPX Hall, REV-X Hall, ...)
  are models, as in MAME.
- Models are library items of type `org.oscairn.effects.<effect>-model` (`reverb-model`, `delay-model`, `eq-model`,
  `dynamics-model`, `chorus-model`, `tremolo-model`, `amp-model`, `rotary-model`), found by type through the host's
  listing call and chosen with the host's item picker. A picker has its own id and a `fits` filter on a stepped
  parameter's integer value, e.g. `"fits":{"mode":4}`.
- Maker models ship in separate packages from this repository (own `TAG_PREFIX`), soft-linked with `modelsFor`.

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
| 1 Reverb 1 (`reverb1`) | Room (guess) | Oscairn (built in) | 256-266 |
| 2 Reverb 2 (`reverb2`, the default mode) | Hall (guess) | Oscairn (built in) | 512-521 |
| 3 Yamaha REV-X Hall (`hall`, "Hall A" in the prototype) | Hall | Yamaha REV-X Hall | 768-776 |
| 4 Yamaha SPX Hall (`tank::HallB`) | Hall | Yamaha SPX Hall | 1024-1033 |
| 5 Yamaha SPX Stage (`tank::StageA`) | Hall (guess; or a Stage type) | Yamaha SPX Stage | 1280-1289 |
| 6 Yamaha R3 Hall (`tank::HallC`) | Hall | Yamaha R3 Hall | 1536-1545 |
| 7 Yamaha HD Hall (`monotank::HallD`) | Hall | Yamaha HD Hall | 1792-1800 |
| 8 Yamaha HD Room (`monotank::RoomA`) | Room | Yamaha HD Room | 2048-2056 |
| 9 Yamaha HD Plate (`monotank::PlateA`) | Plate | Yamaha HD Plate | 2304-2312 |

The neutral model per type: Room has one (Reverb 1: four delay-time presets, size, decay). Hall has one only if Reverb 2
(four tank blocks, buildup, modulation) is accepted as the neutral hall (guess; its parameters are named Room Size, not
Hall). **Plate has none**: it would be a new compiled algorithm, a dense tank without pre-echo, built from Reverb 2's
building blocks (guess). If Stage becomes its own type it has none either (guess: Hall's tank with the early
reflections weighted up).

### Delay (`org.oscairn.effects.delay`, `delay-model`, 6 modes)

All six modes are Yamaha designs and all six kernels are in `Delay::MODES` (fact; `docs/parameters.md` still says only
mode 1 is ported, which is stale and not changed here).

| Today | Type (guess) | Model |
| --- | --- | --- |
| 1 Yamaha Tempo Cross Delay (`cross::TempoCrossDelay`) | Cross Delay | Yamaha Tempo Cross Delay |
| 2 Yamaha Cross Delay | Cross Delay | Yamaha Cross Delay |
| 3 Yamaha Tempo Delay Stereo | Stereo Delay | Yamaha Tempo Delay Stereo |
| 4 Yamaha Delay LR | Stereo Delay | Yamaha Delay LR |
| 5 Yamaha Delay LCR | LCR Delay | Yamaha Delay LCR |
| 6 Yamaha Tempo Delay Mono | Mono Delay | Yamaha Tempo Delay Mono |

Neutral Oscairn model: **none exists in this plugin** for any type. The separate plugin `org.oscairn.delay` (tempo
synced stereo ping-pong, 3 parameters) is the nearest thing and the natural Oscairn model of Stereo Delay (guess); the
other three types would need a plain delay line with feedback and a damping filter (guess), one compiled algorithm
shared by the four types.

### EQ (`org.oscairn.effects.eq`, `eq-model`, 4 modes)

Mode names carry no maker for modes 2-4 ("Two-band EQ", "Three-band EQ", "Master EQ"); the kernels' C++ source is
`TwoBandEq.h`, `PartAndMasterEq.h`. Whether they are Yamaha designs is not stated anywhere I read (open question).

| Today | Type (guess) | Model (guess) |
| --- | --- | --- |
| 1 Yamaha VCM EQ 501 (`FiveBandEq`: shelves plus a three-band boost/cut network) | Console EQ | Yamaha VCM EQ 501 |
| 2 Two-band EQ | Two-band | the maker's if Yamaha, else Oscairn |
| 3 Three-band EQ | Three-band | same |
| 4 Master EQ (five bands in series, shelf/peak switches on 1 and 5) | Five-band | same |

Neutral Oscairn models: none exist as such. Cheapest: series RBJ biquads, one per band (guess), one algorithm for
Two-band, Three-band and Five-band with a different band count.

### Dynamics (`org.oscairn.effects.dynamics`, `dynamics-model`, 2 modes)

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha VCM Compressor 376 (`CircuitCompressor`) | Compressor | Yamaha VCM Compressor 376 |
| 2 Yamaha Classic Compressor (`CompressorA`) | Compressor | Yamaha Classic Compressor |

Neutral Oscairn: none exists. It would be a soft-knee feed-forward compressor with an RMS-free peak detector (guess).

### Tremolo & Rotary (`org.oscairn.effects.tremolo-rotary`, `tremolo-model` and `rotary-model`, 3 modes)

| Today | Type | Model |
| --- | --- | --- |
| 1 Yamaha Rotary Speaker 1 (`RotarySpeaker`) | Rotary | Yamaha Rotary Speaker 1 |
| 2 Yamaha Auto Pan (`AutoPan`) | Auto Pan | Yamaha Auto Pan |
| 3 Yamaha Tremolo (`Tremolo`) | Tremolo | Yamaha Tremolo |

Neutral Oscairn: Rotary can reuse the neutral rotary of `org.oscairn.rotary` (`dsp/src/rotary.rs`), if the same model
schema can describe Yamaha Rotary Speaker 1, which has quantized shelves and four-tap Doppler lines the rotary schema
has no field for (open question). Tremolo and Auto Pan have none: an LFO amplitude and pan modulator (guess).

### Chorus (`org.oscairn.effects.chorus`, `chorus-model`, 5 modes)

| Today | Type (guess) | Model |
| --- | --- | --- |
| 1 Yamaha G Chorus (`ChorusA`) | Chorus | Yamaha G Chorus |
| 2 Yamaha SPX Chorus (`ChorusB`) | Chorus | Yamaha SPX Chorus |
| 3 Yamaha 2 Modulator (`DualModulator`) | Dual Modulator | Yamaha 2 Modulator |
| 4 Yamaha Symphonic (`ChorusC`) | Chorus | Yamaha Symphonic |
| 5 Yamaha Ensemble Detune (`DualDetune`) | Detune | Yamaha Ensemble Detune |

Neutral Oscairn: none exists. Chorus would be a two-voice modulated delay (guess); Dual Modulator and Detune would
need their own (guess), or be types with only maker models, which breaks the owner's "every type has an Oscairn model"
and is an open question.

### Amp Chain (`org.oscairn.effects.amp-chain`, `amp-model`, 1 mode)

Mode 1 Yamaha Multi FX (`AmpChain`: compressor, distortion with pre-EQ, presence all-passes, two saturators, speaker
filter, delay) becomes type Amp, model Yamaha Multi FX. Neutral Oscairn: none; the repository's `overdrive` kernel
(`dsp/src/overdrive.rs`, no plugin yet) plus a speaker filter is the nearest piece (guess).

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
- Every existing parameter id stays, with its range, default, text and stepping. A **parameter set** (today: the ids of
  one mode) belongs to the models that name it in their document (`params`). A model of a type uses one of the type's
  sets; the panel shows that set, as it shows one module per mode today. The sets of one type differ today (REV-X Hall
  has Room Size and High Ratio, SPX Hall has Reverb Delay, Density and Mix, HD Hall has EQ shelves), so a type cannot have
  one fixed set without renumbering (guess: that is the right trade; the alternative of one common set per type
  moves ids and is rejected).
- Consequence: a **new model can use only a set its type already has**; it cannot add parameters. This is a limit of the
  proposal, to be lifted later by model-declared parameters (not designed here).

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

Reverb default is mode 2 (Reverb 2), so a default instance becomes Hall/Oscairn if Reverb 2 is accepted as the neutral
hall.

### Sounding the same

Fact: `release/release.conf` claims, per plugin, the oldest version whose states still open and render the same
(`OPENS_STATE_FROM`): reverb 0.5.2, eq 0.1.2, delay 0.2.0, dynamics 0.3.1, tremolo-rotary 0.2.0, chorus 0.2.4,
amp-chain 0.2.2, `org.oscairn.delay` 0.1.0; and `plugin/tests/states.rs` loads every state in `tests/states/` and
compares its render with the digest the published build wrote (relative 1e-4). The claims keep their values only if
that test passes unchanged after each slice. Pins:

- The mapping table is a test: every mode of every plugin has a row, and each (type, model) it names exists. The states
  test then proves the sound.
- **A maker model must be installed for its states to sound the same.** With the Yamaha package absent a state naming
  one falls to the type's Oscairn model, and the host reports it missing (RFC 0052, "Which item a state gets", step 4).
  That changes the sound of old Yamaha states on a host without the package. See open questions.
- The state names the item by `{type, id, sha256}`. For migrated states the sha256 is the one of the item as first
  released (a test pins it); the id of a Yamaha item is the old model id string where one exists (for the rotary,
  `org.oscairn.rotary.yamaha-vcm-studio`, 36 bytes, inside the 64-byte limit), so no id table is needed there.
- Rotary states: versions 1-3 (empty body) select by index in the shipped order 0-4, as `docs/models.md` records, so the
  table above applies; version 4 names the model by id string, which maps one to one to the item id. An index of 5 or
  more named a user model by filename order; it cannot be resolved without the old folder scan and falls to Oscairn
  with the item reported missing (guess: keep the old folder scan for one release to avoid this; measure how many
  such states exist, which I cannot).
- The rotary's Model parameter (id 1) stays hidden for the same reason the Mode does; RFC 0052 notes a CLAP parameter
  with a list that changes at run time is a poor fit.

## 3. Model data format per effect type

Evidence in the prototype (branch `model-data-proto` in `../effects-rs-modeldata`, `proto-bench/`, `dsp/src/graph.rs`):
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

### Cost evidence (FANTOM, notes/fantom-modeldata-bench-2026-12-19.md)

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
data model that costs +13 % cannot pass it unchanged. The gate's tolerance for a data model is an open question.

Not measured: memory growth, `activate` time (parsing a graph), and whether the engine's allocation at activate is
acceptable beside the `no_std`, zero-allocation `dsp` crate (CI builds `oscairn-effects-dsp` for `thumbv7em-none-eabihf`
with `libm`; the graph engine in the prototype has `Vec`s, so it would sit in the plugin crate or behind a feature).

### Per type (proposal)

| Type | Data in the model file | Stays compiled |
| --- | --- | --- |
| Reverb (tank, hall, room, plate) | the graph: lines, taps, tables, mapping program (proven for Hall A and B) | the fused nodes; Reverb 1 and Reverb 2 stay compiled as Oscairn models |
| Rotary | `defaults`, `Model`, `Cabinet`, `laws` as `docs/rotary-model.schema.json` (fact: already data) | the rotor, Doppler and cabinet kernel |
| Delay (guess) | line count, tap positions, time law (tempo or ms table), feedback law, filters | delay line with interpolation, tempo mapping |
| EQ (guess) | band list: kind, frequency/gain/Q laws, design rate (the kernels design at 44.1 kHz and run a rate-matched cascade) | biquad cascade, rate matching |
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
unchanged id (guess; the compiled maker kernels remain in the effects binary until their data version lands, which
leaves maker code in the effects package, an owner question).

## 4. Packaging

**`org.oscairn.effects`** (today `PACKAGE_ID` in `release/release.conf`, `TAG_PREFIX=v`, version 0.4.1): holds the
plugins, their layouts, the type declarations in a required `library` part with only `Types/` (RFC 0052: the type is
known with every model part off), the neutral items that are data (the rotary's Custom), and the compiled Oscairn
models. It declares the eight types `org.oscairn.effects.<kind>-model` (suffix lengths in RFC 0052, all within the
16-character limit). Layouts gain an `item-picker` element per plugin (`"type"`, `"filter": {"field": "type", "param":
<Type id>}`, `none` default `Oscairn`).

**`org.oscairn.effects.yamaha`**: holds every Yamaha model (`Models-Yamaha/` moves in as the rotary's three, plus the
reverb, delay, EQ, dynamics, chorus, tremolo and amp models as they are made). Own `TAG_PREFIX` (guess: `yamaha-v`),
`modelsFor` `org.oscairn.effects`, no build parts, no plugin check, its items validated by the types' schemas. Released
from this repository.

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
3. **Types package part.** The `library` part with `Types/` for the eight types; `manifest.py`, `release.yml` and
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
   FANTOM at `bench 20000` is within the figure the owner sets (measured +13.4 % for Hall B today).
8. **The other reverb kernels as data** (Stage A, Hall C, Hall D, Room A, Plate A), one PR per kernel family. Done when:
   as 7 for each.
9. **Delay, EQ, Dynamics, Chorus, Tremolo & Rotary, Amp Chain on the picker**, one PR per plugin, each as slice 6, then
   its models as data in later PRs. Done when: as 6 for each plugin's `tests/states` folder.
10. **New Oscairn models** where none exists (Plate; every delay type; EQ; compressor; chorus; tremolo and auto pan;
    amp), one PR per type: new algorithms, not migration. Done when: each has its own tests and docs, and never changes
    a migrated state's sound.
11. **Retire the old route.** Drop `ASSET_PARTS`, the old folder scan and the legacy Mode writes after the compatibility
    window the owner sets. Done when: `OPENS_STATE_FROM` is re-claimed with the states test still passing.

Slices 7 and 8 are the only ones that touch DSP code; slice 10 is the only one that adds sound.

## 6. Open questions for the owner

1. Old Yamaha states without the Yamaha package fall back to Oscairn and change sound. Make the package a hard
   dependency of the effects package, ship the maker kernels compiled in the effects binary until their data lands, or
   accept the report?
2. Is Reverb 2 the neutral Hall and Reverb 1 the neutral Room, and is SPX Stage a Hall model or its own type?
3. May a type have only maker models (Delay's Cross, LCR, Mono; Dual Modulator; Detune) and so no Oscairn model, or do
   they merge into types that have one?
4. Are Two-band, Three-band and Master EQ Yamaha designs (models of the Yamaha package) or Oscairn's own?
5. One `rotary-model` type for both `org.oscairn.rotary` and the Tremolo & Rotary plugin, which needs the schema to
   describe Yamaha Rotary Speaker 1?
6. Is a new model limited to a parameter set its type already has (this design), or must models declare parameters?
7. What cost increase may a data model have (the gate says 2 %; Hall B measured +13.4 %)?
8. Tag prefix for the Yamaha package: `yamaha-v`?
