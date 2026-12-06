# Models

A model is the part of a plugin's sound that belongs to an instrument rather than to the panel. In this
repository the only models are the rotary's (`MODELS` in `dsp/src/rotary.rs`, `MODEL_DEFAULTS` in
`plugin/src/rotary.rs`): five, chosen by the Model parameter (id 1). Nothing else in the repository is a
model, a preset or a hidden setting:

- the reverb and the delay list every mode's parameters, but a mode is not a model: no mode sets a parameter's
  default, and the port implements only one mode of each (`modes.rs`);
- the overdrive is a kernel with no plugin (`dsp/src/overdrive.rs`), so it has no parameters and no model;
- the rotary's old three-state speed control (id 2) is hidden from the host, but it is a parameter, listed in
  [parameters.md](parameters.md), not a model;
- there is no model file format, no asset type and no host selector: a model is compiled Rust, and the shipped
  models are the only ones.

Everything about the rotary's models is in [rotary.md](rotary.md): what each model is and its source, every
field of `Model` and `Cabinet` with its type, each model's value and what it does, the Yamaha VCM tone and drive
constants, how to make your own model, and the known differences from the reference. `plugin/tests/rotary_docs.rs`
fails when that page and the code disagree. This page lists what a model sets in the host's parameters.

`plugin/tests/docs.rs` fails when the models or the fields below disagree with the code: the model names
against the Model parameter's labels, and the fields against the ids the plugin reports a default for
(`ROTOR_FIRST` and the length of a row of `MODEL_DEFAULTS`, read from `plugin/src/rotary.rs`).

## The models

| Model | Name | Source |
| --- | --- | --- |
| 0 | setBfree | setBfree's `b_whirl/whirl.c`, `initValues`, geometry, speeds and times (the speeds from Herrera, Hanson and Abel, AES 127th Convention, 2009) |
| 1 | Custom | the neutral voicing the panel starts from: setBfree's rotor values, a different geometry; not a sourced one |
| 2 | Yamaha VCM Studio | measured from renders of Yamaha's VCM Rotary Speaker, type Studio (`data/measurements/vcm-rotary`, `data/measurements/vcm-rotary-gaps`) |
| 3 | Yamaha VCM Classic | the same reference, type Classic (`data/measurements/vcm-rotary-gaps`) |
| 4 | Yamaha VCM Overdrive | the same reference, type Overdrive (`data/measurements/vcm-rotary-gaps`) |

## The fields

Each field a model sets in the host is one rotor parameter (ids 5-13): loading a model sets it to the model's
value and reports that value as the parameter's default (`param_default`); a saved state keeps its edited
values. The type is `f64` in `MODEL_DEFAULTS`; the range and the unit are the parameter's; the values per model
are in [rotary.md](rotary.md#what-a-model-sets-ids-5-13). The fields of `Model` and `Cabinet` a model also holds
in the kernel have no parameter and are in [rotary.md](rotary.md#model-fields).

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

## What a model does when it loads

The Model parameter's value is the model's index (`model_index` clamps it to the table). A change of model:

1. sets ids 5-13 to the model's nine values (`event`, `MODEL` arm);
2. reports those values as the parameters' defaults (`param_default`), so the host shows them as the defaults;
3. asks the host for a callback and rescan (`CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES`), sent from
   `on_main_thread`.

## Making your own model

What works today: add an entry to `MODELS` (`dsp/src/rotary.rs`, with a `Cabinet` for a measured one), a row to
`MODEL_DEFAULTS` (`plugin/src/rotary.rs`) and a label to the Model parameter, with a source named in a comment
next to the numbers; rebuild (`cargo build --release`; the model is compiled in, there is no file to install);
validate with `cargo test --release --workspace`; then document it in [rotary.md](rotary.md) and the tables
above. Not possible today: packaging a model as an asset, installing it into a running host and selecting it
from anything but the Model parameter.
