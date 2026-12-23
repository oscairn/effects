# Models

A model is the part of a plugin's sound that belongs to an instrument rather than to the panel. In this
repository the only models are the rotary's (`org.oscairn.rotary`): JSON files of kind
`org.oscairn.rotary/model`, version 1, validated strictly by `plugin/src/rotary_model.rs` against
[rotary-model.schema.json](rotary-model.schema.json) before being passed as plain structs into the `no_std`,
zero-allocation kernel (`dsp/src/rotary.rs`). Nothing else in the repository is a model, a preset or a hidden
setting:

- the reverb, EQ, delay, dynamics, tremolo/rotary, chorus and amp-chain plugins list every mode's parameters,
  but a mode is not a model: no mode sets a parameter's default;
- the vocoder's two models are compiled kernels on the same parameters and set no default either;
- the overdrive is a kernel with no plugin (`dsp/src/overdrive.rs`), so it has no parameters and no model;
- the rotary's old three-state speed control (id 2) is hidden from the host, but it is a parameter, listed in
  [parameters.md](parameters.md), not a model.

Everything about the rotary's models is in [rotary.md](rotary.md): what each model is and its source, every
field of `Model` and `Cabinet` with its type, each model's value and what it does, each measured model's tone, drive and horn
speed-up laws, and the known differences from the reference. `plugin/tests/rotary_docs.rs` fails when that page,
the schema, the shipped files in `Models/` and `Models-Yamaha/` and the code disagree.

`plugin/tests/docs.rs` fails when the shipped models or the fields below disagree with `Models/*.json` and `Models-Yamaha/*.json`,
`SHIPPED_IDS`, `ROTOR_FIRST` and `ROTOR_COUNT`.

Yamaha, MONTAGE, MODX, SPX and VCM are trademarks of Yamaha Corporation. Oscairn is not affiliated with or endorsed by Yamaha; the names only say which instrument's effect a mode emulates. Roland and VK are trademarks of Roland Corporation, which
is not affiliated with Oscairn and does not endorse it either.

## Shipped models

Neutral is part of the plugin and cannot be left out. The Yamaha models are data files in `Models-Yamaha/`, a part of
the package of their own (`org.oscairn.rotary.models-yamaha`): a build or package that leaves the folder out (and a
host that does not install that library) loses those five models and nothing else. Every number and law of a model is
in its file (`cabinet.laws` holds the tone, drive and horn speed-up laws), so the code holds no maker's constants.

| Model | Name | Id | File | Source |
| --- | --- | --- | --- | --- |
| 0 | Neutral | `org.oscairn.rotary.neutral` | built in | a generic Leslie, built into the plugin: setBfree's `b_whirl/whirl.c`, `initValues` geometry, and speeds and times from Herrera, Hanson and Abel, AES 127th Convention, 2009; no value from any maker's instrument |
| 1 | Custom | `org.oscairn.rotary.custom` | `Models/Custom.orotary-model/model.json` | the neutral voicing the panel starts from: setBfree's rotor values, a different geometry; not a sourced one |
| 2 | Yamaha VCM Studio | `org.oscairn.rotary.yamaha-vcm-studio` | `Models-Yamaha/Yamaha VCM Studio.orotary-model/model.json` | measured from renders of Yamaha's VCM Rotary Speaker, type Studio (`data/measurements/vcm-rotary`, `data/measurements/vcm-rotary-gaps`) |
| 3 | Yamaha VCM Classic | `org.oscairn.rotary.yamaha-vcm-classic` | `Models-Yamaha/Yamaha VCM Classic.orotary-model/model.json` | the same reference, type Classic (`data/measurements/vcm-rotary-gaps`) |
| 4 | Yamaha VCM Overdrive | `org.oscairn.rotary.yamaha-vcm-overdrive` | `Models-Yamaha/Yamaha VCM Overdrive.orotary-model/model.json` | the same reference, type Overdrive (`data/measurements/vcm-rotary-gaps`) |
| 5 | Yamaha Rotary Speaker 1 | `org.oscairn.rotary.yamaha-rotary-speaker-1` | `Models-Yamaha/Yamaha Rotary Speaker 1.orotary-model/model.json` | measured from renders of Yamaha's Rotary Speaker 1 (type `06 20`) |
| 6 | Yamaha Rotary Speaker 2 | `org.oscairn.rotary.yamaha-rotary-speaker-2` | `Models-Yamaha/Yamaha Rotary Speaker 2.orotary-model/model.json` | measured from renders of Yamaha's Rotary Speaker 2 (type `06 30`) |

The package `org.oscairn.effects.roland` adds the models in `Models-Roland/`: the Roland VK Rotary
(`org.oscairn.rotary.roland-vk-rotary`, `data/measurements/roland-rotary`) and the items of three compiled chorus kernels
(`data/measurements/bbd-chorus`). The rotary lists its one after the shipped models.

## The fields

Each field a model sets in the host (under `"defaults"` in the JSON file) is one rotor parameter (ids 5-13):
loading a model sets it to the model's value and reports that value as the parameter's default (`param_default`);
a saved state keeps its edited values. The type is `f64`; the range and the unit are the parameter's; the values
per model are in [rotary.md](rotary.md#what-a-model-sets-ids-5-13). The fields of `Model` and `Cabinet` a model
also holds in the kernel have no parameter and are in [rotary.md](rotary.md#model-fields) and
[rotary-model.schema.json](rotary-model.schema.json).

| Model field | Parameter | Type | Range | Effect |
| --- | --- | --- | --- | --- |
| Model field 5 | Horn Slow | f64 | 0.2 to 4.0 Hz | The horn rotor's slow speed, in revolutions per second. |
| Model field 6 | Horn Fast | f64 | 2.0 to 14.0 Hz | The horn rotor's fast speed. |
| Model field 7 | Horn Accel | f64 | 0.05 to 40.0 s | The horn rotor's speed-up time constant. |
| Model field 8 | Horn Brake | f64 | 0.05 to 40.0 s | The horn rotor's slow-down time constant. |
| Model field 9 | Drum Slow | f64 | 0.1 to 2.0 Hz | The drum rotor's slow speed. |
| Model field 10 | Drum Fast | f64 | 0.5 to 13.0 Hz | The drum rotor's fast speed. |
| Model field 11 | Drum Accel | f64 | 0.05 to 40.0 s | The drum rotor's speed-up time constant. |
| Model field 12 | Drum Brake | f64 | 0.05 to 40.0 s | The drum rotor's slow-down time constant. |
| Model field 13 | Crossover | f64 | 200 to 2000 Hz | The band split between the drum and the horn. |

## Discovery, installing, and fallback

The rotary model item type `org.oscairn.effects.rotary-model` is declared in `Types/org.oscairn.effects/rotary-model.json`
(folder `Items/org.oscairn.effects.rotary-model`, suffix `.orotary-model`, document `model.json`). The five Yamaha models ship as a separate
RFC 0052 model package (`org.oscairn.effects.yamaha`, `kind: "models"`, `modelsFor: org.oscairn.effects`).

When an instance initializes:

- Under a host with `oscairn.assets/draft-5`, it lists installed items of type `org.oscairn.effects.rotary-model`
  (version 1) via `item_count` / `item_get`. The host's `item-picker` (layout element `id: "model"`) selects models
  through `oscairn.item-choice/draft-1` (`set_item` / `get_item`).
- Under a host with older `oscairn.assets` (drafts 2-4, `library_root`), it falls back to scanning the legacy asset
  libraries; under a host without `oscairn.assets`, it scans `Oscairn Rotary/{Items/org.oscairn.effects.rotary-model,Models,Models-Yamaha}` beside
  the plugin binary.
- Neutral (`org.oscairn.rotary.neutral`) is built in: it is always the first model and the default, so standalone
  loading and `plugin-check` work cleanly with no assets installed. A file with that id is refused (the built-in is
  kept).
- A saved state names its model by id. If that model is not installed (the Yamaha folder was left out, say), the
  state loads with Neutral and the plugin logs `rotary model <id> is not installed: loaded with Neutral` through
  `clap.log`. The ids `org.oscairn.rotary.default` and `org.oscairn.rotary.setbfree` (what Neutral was before) name
  Neutral.
- Shipped models are ordered canonically (`0..=6`: Neutral, Custom, then the Yamaha ones) so existing saved states
  (versions 1-3) keep the exact same model indices when all are installed. User models follow in filename order, up to 256 models total. Invalid files, symlinks, files
  over 64 KiB, and duplicate ids are refused (with a warning via `clap.log` when available); the first model
  with a given id is kept.
- State version 4 records the active model's string `id` in the state body so saved states remain valid even if
  user models are added or reordered; older states (versions 1-3, empty body) select by the `Model` parameter
  index.

## What a model does when it loads

The Model parameter's value is the model's index (clamped to the loaded list). A change of model:

1. swaps the active `Model` in `dsp::rotary::Rotary` (`set_model`);
2. sets ids 5-13 to the model's nine values (`event`, `MODEL` arm);
3. reports those values as the parameters' defaults (`param_default`), so the host shows them as the defaults;
4. asks the host for a callback and rescan (`CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES`), sent from
   `on_main_thread`.

## Making your own model

Create a `.json` file with `"kind": "org.oscairn.rotary/model"`, `"version": 1`, a unique reverse-DNS `"id"`,
and a `"name"` (see [rotary-model.schema.json](rotary-model.schema.json) for every field and range). Omitted
top-level and `"defaults"` fields inherit Neutral's (setBfree's values). Place the file in your
`org.oscairn.rotary.user-models` library's `Models/` folder (or `Oscairn Rotary/Models` beside the plugin in a
host without `oscairn.assets`). No rebuild is required.

A model with a `cabinet` (a measured one) has every cabinet
field and, optionally, a `laws` object with the tone, drive and horn speed-up laws (see [rotary.md](rotary.md#laws)
and the schema); each `laws` field a file leaves out is the neutral law, which changes nothing, so a model is pure data
and needs no code. The older `cabinet.tone` (`"studio"` or `"classic"`) is still accepted but ignored: a cabinet
written before `laws` existed loads, with the neutral laws.
