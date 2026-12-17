# Parameters

Every CLAP parameter of every plugin in this repository, one section per plugin, generated from the
code's parameter lists (`plugin/src/tables.rs`, `plugin/src/rotary.rs`, `plugin/src/oscairn_delay.rs`).
`plugin/tests/docs.rs` fails when a row and the code disagree: the ids, names, minimums, maximums,
defaults, stepped flags, the unit / value labels column (the plugin's own value texts), modules, whether a
model sets the default and the hidden flag are compared with the code; the "What it does" column is not
checked.

A parameter's id is the plugin's forever (RFC 0043): saved states keep values by id, so an id never
moves and a new parameter takes a new id at the end of the table. Every parameter is automatable; a
stepped one also carries `CLAP_PARAM_IS_STEPPED` and takes whole numbers. The `module` string is the
page the host groups the parameter under (empty here means the plugin has no module for it: "none").
A parameter with `CLAP_PARAM_IS_HIDDEN` is not shown by the host but keeps its id and its state.

The "Unit / value labels" column shows how the value reads in the host: every value's text, separated by
commas, for a stepped parameter with up to 20 steps; otherwise the text of the minimum, "to", and the text of
the maximum. The text is the plugin's `value_to_text` (the mode plugins use the C++ build's formats in
`plugin/src/text.rs`; where the port does not reproduce a mode's text yet, the SDK's own text, with no unit). The saved state is the C++ build's
(`load_foreign` in `plugin/src/modes.rs` and `plugin/src/oscairn_delay.rs`) or the SDK's own
(`STATE_VERSION` in `plugin/src/rotary.rs`).

A model can set a parameter's default: the rotary's five models set ids 5-13 (`MODEL_DEFAULTS`, `param_default`);
no other plugin has a model. See [models.md](models.md) and, for the rotary, [rotary.md](rotary.md).

## Oscairn FX Reverb (`org.oscairn.effects.reverb`)

The reverb has nine modes (Mode 1-9) and lists every mode's parameters, as the C++ build does; the port
implements mode 3 (Hall A) and passes the other modes' input through. Ids are `mode << 8 | index` (the Mode
parameter itself is id 1).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 9.0 | 2.0 | yes | Reverb 1, Reverb 2, Hall A, Hall B, Stage A, Hall C, Hall D, Room A, Plate A | none | no | no | Which mode plays: 1 Reverb 1, 2 Reverb 2, 3 Hall A, 4 Hall B, 5 Stage A, 6 Hall C, 7 Hall D, 8 Room A, 9 Plate A. Only mode 3 is ported; the other modes pass their input through (`modes.rs`, `Reverb::MODES`). |
| 256 | Pre-Delay | -8.0 | 5.0 | -4.0 | no | -8.00 to 5.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Pre-Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 257 | Room Shape | 0.0 | 3.0 | 0.0 | yes | Type 1, Type 2, Type 3, Type 4 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Room Shape control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 258 | Size | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Size control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 259 | Decay Time | -4.0 | 6.0 | 1.0 | no | -4.00 to 6.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Decay Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 260 | HF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 to 1.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's HF Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 261 | Low Cut | -60.0 | 70.0 | -24.0 | no | -60.00 to 70.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Low Cut control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 262 | Peak Freq | -60.0 | 70.0 | 0.0 | no | -60.00 to 70.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Peak Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 263 | Peak Gain | -48.0 | 48.0 | 0.0 | no | -48.00 dB to 48.00 dB | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Peak Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 264 | High Cut | -60.0 | 70.0 | 70.0 | no | -60.00 to 70.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's High Cut control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 265 | Mix | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 266 | Width | -24.0 | 24.0 | 0.0 | no | -24.00 dB to 24.00 dB | Reverb 1 | no | no | Mode 1 (Reverb 1) is not ported: the C++ build's Width control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 512 | Pre-Delay | -8.0 | 1.0 | -4.0 | no | -8.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Pre-Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 513 | Room Size | -1.0 | 1.0 | 0.0 | no | -1.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Room Size control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 514 | Decay Time | -4.0 | 6.0 | 0.75 | no | -4.00 to 6.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Decay Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 515 | Diffusion | 0.0 | 1.0 | 1.0 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 516 | Buildup | 0.0 | 1.0 | 1.0 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Buildup control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 517 | Modulation | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Modulation control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 518 | LF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's LF Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 519 | HF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's HF Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 520 | Width | -24.0 | 24.0 | 0.0 | no | -24.00 dB to 24.00 dB | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Width control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 521 | Mix | 0.0 | 1.0 | 0.33000001311302185 | no | 0.00 to 1.00 | Reverb 2 | no | no | Mode 2 (Reverb 2) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 768 | Reverb Time | 0.30000001192092896 | 18.0 | 3.5 | no | 0.3 s to 18.0 s | Hall A | no | no | Hall A's Reverb Time: the tank's decay time; sets the loop gain and the output level from fitted tables (`time_at`, `loop_gain`, `level_db`, `dsp/src/hall.rs`, `Core::set`). |
| 769 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Hall A | no | no | Hall A's Diffusion, 0 to 10: how far the input's three all-passes' diffused signal replaces the plain one, a crossfade of round(Diffusion) / 10 (`Core::set`, `mix`). |
| 770 | Initial Delay | 0.10000000149011612 | 200.0 | 67.80000305175781 | no | 0.1 ms to 200.0 ms | Hall A | no | no | Hall A's Initial Delay: the time before the first early reflection, and so before the tank starts to fill, in milliseconds (`Core::set`, `base`). |
| 771 | HPF Cutoff | 20.0 | 8000.0 | 80.0 | no | 20 Hz to 8000 Hz | Hall A | no | no | Hall A's HPF Cutoff: the first-order high-pass on each side's input; off at 20.5 Hz and below (`hp_on`). |
| 772 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Hall A | no | no | Hall A's LPF Cutoff: the first-order low-pass on each side's output; off at 19999.5 Hz and above (`lp_on`). |
| 773 | Room Size | 0.0 | 31.0 | 29.0 | yes | 0 to 31 | Hall A | no | no | Hall A's Room Size, 0 to 31 (rounded): scales the early-reflection taps, the diffusers, the tank's all-passes and its lines through fitted tables (`size_at`, `size_scale`, `line_scale`, `tank_ap_scale`); it changes delays only. |
| 774 | High Ratio | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Hall A | no | no | Hall A's High Ratio, 0.1 to 1.0 (rounded to a tenth): the high-frequency damping, the corner of the low-pass in the input and in the tank loop, one fitted value per tenth (`in_high_hz`, `high_hz`). |
| 775 | Low Ratio | 0.10000000149011612 | 1.399999976158142 | 0.699999988079071 | no | 0.1 to 1.4 | Hall A | no | no | Hall A's Low Ratio, 0.1 to 1.4: the input's low shelf (gain 10 x ratio - 10 dB, held at +2 dB at most, corner near 800 Hz) and the tank loop's low shelf (gain from the fitted `loop_shelf_db`). |
| 776 | Decay | 0.0 | 63.0 | 55.0 | yes | 0 to 63 | Hall A | no | no | Hall A's Decay, 0 to 63 (rounded): shifts the early reflections' delay by a fitted amount (`decay_shift_ms`) and sets the gain of the third and fourth early-reflection taps (`decay_db`). |
| 1024 | Reverb Time | 0.30000001192092896 | 30.0 | 2.0999999046325684 | no | 0.3 s to 30.0 s | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1025 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1026 | Initial Delay | 0.10000000149011612 | 200.0 | 12.699999809265137 | no | 0.1 ms to 200.0 ms | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1027 | HPF Cutoff | 20.0 | 8000.0 | 90.0 | no | 20 Hz to 8000 Hz | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's HPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1028 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's LPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1029 | Reverb Delay | 0.10000000149011612 | 200.0 | 0.10000000149011612 | no | 0.1 ms to 200.0 ms | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Reverb Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1030 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Density control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1031 | ER/Rev Balance | -63.0 | 63.0 | -14.0 | yes | -63 to 63 | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's ER/Rev Balance control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1032 | High Damp | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's High Damp control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1033 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Hall B | no | no | Mode 4 (Hall B) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1280 | Reverb Time | 0.30000001192092896 | 30.0 | 1.899999976158142 | no | 0.3 s to 30.0 s | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1281 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1282 | Initial Delay | 0.10000000149011612 | 200.0 | 25.299999237060547 | no | 0.1 ms to 200.0 ms | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1283 | HPF Cutoff | 20.0 | 8000.0 | 45.0 | no | 20 Hz to 8000 Hz | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's HPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1284 | LPF Cutoff | 1000.0 | 20000.0 | 10000.0 | no | 1000 Hz to 20000 Hz | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's LPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1285 | Reverb Delay | 0.10000000149011612 | 200.0 | 4.800000190734863 | no | 0.1 ms to 200.0 ms | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Reverb Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1286 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Density control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1287 | ER/Rev Balance | -63.0 | 63.0 | -12.0 | yes | -63 to 63 | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's ER/Rev Balance control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1288 | High Damp | 0.10000000149011612 | 1.0 | 0.699999988079071 | no | 0.1 to 1.0 | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's High Damp control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1289 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Stage A | no | no | Mode 5 (Stage A) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1536 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1537 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1538 | Initial Delay | 0.10000000149011612 | 200.0 | 45.70000076293945 | no | 0.1 ms to 200.0 ms | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1539 | HPF Cutoff | 20.0 | 8000.0 | 280.0 | no | 20 Hz to 8000 Hz | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's HPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1540 | LPF Cutoff | 1000.0 | 20000.0 | 2800.0 | no | 1000 Hz to 20000 Hz | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's LPF Cutoff control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1541 | Reverb Delay | 0.10000000149011612 | 200.0 | 70.9000015258789 | no | 0.1 ms to 200.0 ms | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Reverb Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1542 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Density control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1543 | ER/Rev Balance | -63.0 | 63.0 | 9.0 | yes | -63 to 63 | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's ER/Rev Balance control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1544 | High Damp | 0.10000000149011612 | 1.0 | 0.8999999761581421 | no | 0.1 to 1.0 | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's High Damp control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1545 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Hall C | no | no | Mode 6 (Hall C) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1792 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1793 | Room Size | 0.0 | 4.0 | 2.0 | yes | 0, 1, 2, 3, 4 | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's Room Size control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1794 | Initial Delay | 0.10000000149011612 | 200.0 | 37.900001525878906 | no | 0.1 ms to 200.0 ms | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1795 | High Damp Freq | 1000.0 | 20000.0 | 6300.0 | no | 1000 Hz to 20000 Hz | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's High Damp Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1796 | High Ratio | 0.0 | 1.0 | 0.800000011920929 | no | 0.0 to 1.0 | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's High Ratio control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1797 | EQ Low Freq | 22.0 | 1000.0 | 45.0 | no | 22 Hz to 1000 Hz | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's EQ Low Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1798 | EQ Low Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's EQ Low Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1799 | EQ High Freq | 500.0 | 18000.0 | 16000.0 | no | 500 Hz to 18000 Hz | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's EQ High Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1800 | EQ High Gain | -12.0 | 12.0 | 2.0 | no | -12.0 dB to 12.0 dB | Hall D | no | no | Mode 7 (Hall D) is not ported: the C++ build's EQ High Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2048 | Reverb Time | 0.30000001192092896 | 30.0 | 1.2000000476837158 | no | 0.3 s to 30.0 s | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2049 | Room Size | 0.0 | 4.0 | 2.0 | yes | 0, 1, 2, 3, 4 | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's Room Size control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2050 | Initial Delay | 0.10000000149011612 | 200.0 | 6.400000095367432 | no | 0.1 ms to 200.0 ms | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2051 | High Damp Freq | 1000.0 | 20000.0 | 6300.0 | no | 1000 Hz to 20000 Hz | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's High Damp Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2052 | High Ratio | 0.0 | 1.0 | 0.6000000238418579 | no | 0.0 to 1.0 | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's High Ratio control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2053 | EQ Low Freq | 22.0 | 1000.0 | 40.0 | no | 22 Hz to 1000 Hz | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's EQ Low Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2054 | EQ Low Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's EQ Low Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2055 | EQ High Freq | 500.0 | 18000.0 | 18000.0 | no | 500 Hz to 18000 Hz | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's EQ High Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2056 | EQ High Gain | -12.0 | 12.0 | 2.0 | no | -12.0 dB to 12.0 dB | Room A | no | no | Mode 8 (Room A) is not ported: the C++ build's EQ High Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2304 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's Reverb Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2305 | Plate Type | 0.0 | 2.0 | 1.0 | yes | 0, 1, 2 | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's Plate Type control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2306 | Initial Delay | 0.10000000149011612 | 200.0 | 12.699999809265137 | no | 0.1 ms to 200.0 ms | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's Initial Delay control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2307 | High Damp Freq | 1000.0 | 20000.0 | 8000.0 | no | 1000 Hz to 20000 Hz | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's High Damp Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2308 | High Ratio | 0.0 | 1.0 | 0.800000011920929 | no | 0.0 to 1.0 | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's High Ratio control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2309 | EQ Low Freq | 22.0 | 1000.0 | 80.0 | no | 22 Hz to 1000 Hz | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's EQ Low Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2310 | EQ Low Gain | -12.0 | 12.0 | -1.0 | no | -12.0 dB to 12.0 dB | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's EQ Low Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2311 | EQ High Freq | 500.0 | 18000.0 | 2500.0 | no | 500 Hz to 18000 Hz | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's EQ High Freq control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 2312 | EQ High Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Plate A | no | no | Mode 9 (Plate A) is not ported: the C++ build's EQ High Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |

## Oscairn FX Delay (`org.oscairn.effects.delay`)

The delay has six modes (Mode 1-6) and lists every mode's parameters, as the C++ build does; the port
implements mode 1 (Tempo Cross Delay) and passes the other modes' input through. Ids are `mode << 8 | index`
(the Mode parameter itself is id 1).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 6.0 | 1.0 | yes | Tempo Cross Delay, Cross Delay, Tempo Stereo Delay, L/R Delay, L/C/R Delay, Tempo Mono Delay | none | no | no | Which mode plays: 1 Tempo Cross Delay, 2 Cross Delay, 3 Tempo Stereo Delay, 4 L/R Delay, 5 L/C/R Delay, 6 Tempo Mono Delay. Only mode 1 is ported; the other modes pass their input through (`modes.rs`, `Delay::MODES`). |
| 256 | Time L>R | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Tempo Cross Delay | no | no | Tempo Cross Delay's Time L>R: the left-to-right line's length, one of 20 note values (`NOTE_BEATS`, `dsp/src/cross.rs`). |
| 257 | Time R>L | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Tempo Cross Delay | no | no | Tempo Cross Delay's Time R>L: the right-to-left line's length, one of 20 note values (`NOTE_BEATS`). |
| 258 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Tempo Cross Delay | no | no | Tempo Cross Delay's Feedback: the feedback gain per crossing, v x 516 / 32768 (`feedback_gain`). |
| 259 | Input | 0.0 | 4.0 | 0.0 | yes | L, R, L&R, L Mode 2, R Mode 2 | Tempo Cross Delay | no | no | Tempo Cross Delay's Input: which input feeds the lines: L, R, L&R, L Mode 2 or R Mode 2 (`IN_L`..`IN_R_MODE2`). |
| 260 | High Damping | 0.10000000149011612 | 1.0 | 0.5 | no | 0.1 to 1.0 | Tempo Cross Delay | no | no | Tempo Cross Delay's High Damping: the two-tap damping in the feedback paths (`damping_coefficient`). |
| 261 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Tempo Cross Delay | no | no | Tempo Cross Delay's Lag: the lag added to both lines, in milliseconds (value text). |
| 262 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Tempo Cross Delay | no | no | Tempo Cross Delay's Mix: the dry/wet balance, 127 labels from D63>W to D<W63 (`CrossMode::balance`). |
| 263 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Tempo Cross Delay | no | no | Tempo Cross Delay's Low Shelf Frequency: the output EQ's low shelf frequency (`OutputEq::set`). |
| 264 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Cross Delay | no | no | Tempo Cross Delay's Low Shelf Gain: the output EQ's low shelf gain (`OutputEq::set`). |
| 265 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Tempo Cross Delay | no | no | Tempo Cross Delay's High Shelf Frequency: the output EQ's high shelf frequency (`OutputEq::set`). |
| 266 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Cross Delay | no | no | Tempo Cross Delay's High Shelf Gain: the output EQ's high shelf gain (`OutputEq::set`). |
| 512 | Time L>R | 0.10000000149011612 | 1638.300048828125 | 250.0 | no | 0.1 ms to 1638.3 ms | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Time L>R control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 513 | Time R>L | 0.10000000149011612 | 1638.300048828125 | 250.0 | no | 0.1 ms to 1638.3 ms | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Time R>L control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 514 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Feedback control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 515 | Input | 0.0 | 4.0 | 0.0 | yes | L, R, L&R, L Mode 2, R Mode 2 | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Input control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 516 | High Damping | 0.10000000149011612 | 1.0 | 0.5 | no | 0.1 to 1.0 | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's High Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 517 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 518 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Low Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 519 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's Low Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 520 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's High Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 521 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Cross Delay | no | no | Mode 2 (Cross Delay) is not ported: the C++ build's High Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 768 | Delay Time | 0.0 | 19.0 | 9.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Delay Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 769 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Feedback control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 770 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's High Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 771 | L/R Diffusion | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's L/R Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 772 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Lag control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 773 | Mix | -63.0 | 63.0 | -52.0 | yes | D63>W to D<W63 | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 774 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Low Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 775 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's Low Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 776 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's High Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 777 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Stereo Delay | no | no | Mode 3 (Tempo Stereo Delay) is not ported: the C++ build's High Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1024 | Time L | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Time L control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1025 | Time R | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Time R control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1026 | Feedback Time 1 | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Feedback Time 1 control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1027 | Feedback Time 2 | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Feedback Time 2 control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1028 | Feedback | -63.0 | 63.0 | 18.0 | yes | -63 to 63 | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Feedback control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1029 | High Damping | 0.10000000149011612 | 1.0 | 0.30000001192092896 | no | 0.1 to 1.0 | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's High Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1030 | Mix | -63.0 | 63.0 | -22.0 | yes | D63>W to D<W63 | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1031 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Low Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1032 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's Low Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1033 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's High Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1034 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | L/R Delay | no | no | Mode 4 (L/R Delay) is not ported: the C++ build's High Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1280 | Time L | 0.10000000149011612 | 1638.300048828125 | 333.29998779296875 | no | 0.1 ms to 1638.3 ms | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Time L control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1281 | Time R | 0.10000000149011612 | 1638.300048828125 | 166.6999969482422 | no | 0.1 ms to 1638.3 ms | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Time R control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1282 | Time C | 0.10000000149011612 | 1638.300048828125 | 500.0 | no | 0.1 ms to 1638.3 ms | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Time C control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1283 | Feedback Time | 0.10000000149011612 | 1638.300048828125 | 500.0 | no | 0.1 ms to 1638.3 ms | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Feedback Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1284 | Feedback | -63.0 | 63.0 | 10.0 | yes | -63 to 63 | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Feedback control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1285 | Level C | 0.0 | 127.0 | 100.0 | yes | 0 to 127 | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Level C control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1286 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's High Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1287 | Mix | -63.0 | 63.0 | -32.0 | yes | D63>W to D<W63 | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1288 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Low Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1289 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's Low Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1290 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's High Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1291 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | L/C/R Delay | no | no | Mode 5 (L/C/R Delay) is not ported: the C++ build's High Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1536 | Delay Time | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Delay Time control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1537 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Feedback control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1538 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's High Damping control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1539 | L/R Diffusion | -63.0 | 63.0 | 8.0 | no | -63 ms to 63 ms | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's L/R Diffusion control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1540 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Lag control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1541 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Mix control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1542 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Low Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1543 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's Low Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1544 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's High Shelf Frequency control, listed so the ids and the state stay the same; the port passes the mode's input through. |
| 1545 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tempo Mono Delay | no | no | Mode 6 (Tempo Mono Delay) is not ported: the C++ build's High Shelf Gain control, listed so the ids and the state stay the same; the port passes the mode's input through. |

## Oscairn Delay (`org.oscairn.delay`)

A tempo-synced stereo ping-pong delay with three parameters and no mode parameter. Its value text is
`value_to_text`'s `{:.3}`.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Delay beats | 0.0625 | 4.0 | 0.75 | no | 0.062 to 4.000 | none | no | no | The delay time in beats at the host tempo (`Settings.beats`, `dsp/src/delay.rs`); the time glides to a new value over 50 ms. |
| 2 | Feedback | 0.0 | 0.95 | 0.45 | no | 0.000 to 0.950 | none | no | no | The feedback gain (`Settings.feedback`); each repeat crosses to the other side. |
| 3 | Wet | 0.0 | 1.0 | 0.3 | no | 0.000 to 1.000 | none | no | no | The wet level (`Settings.wet`; the host's mix role). |

## Oscairn Rotary (`org.oscairn.rotary`)

A rotary speaker with 26 parameters. The Model parameter (1) chooses the loaded voicing model (up to 256, shipped
in `Models/` plus any user-installed models; at runtime CLAP `get_info` reports the installed count as `max_value`
and `value_to_text` reports each model's name) and which model's rotor values are the defaults; ids 5-13 are the
nine values a model sets (`ROTOR_COUNT`, `param_default`), and the old three-state speed control (2) is hidden.
Version 3 of the state split the speed control into Speed (24) and Stop (25); version 4 records the active model id.
The same parameters, with the models' fields and JSON schema, are in [rotary.md](rotary.md).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Model | 0.0 | 255.0 | 0.0 | yes | 0 to 255 | Model | no | no | The fixed voicing ([Models](models.md)). Loading one sets ids 5-13 to its values and reports them as their defaults. |
| 2 | Speed (Stop/Slow/Fast) | 0.0 | 2.0 | 1.0 | yes | Stop, Slow, Fast | Speed | no | yes | The speed control before state version 3; it still plays, and sets Speed and Stop. |
| 3 | Horn Level | 0.0 | 1.0 | 0.8 | no | 0.00 to 1.00 | Horn | no | no | The horn's gain into the mix. |
| 4 | Drum Level | 0.0 | 1.0 | 0.8 | no | 0.00 to 1.00 | Drum | no | no | The drum's gain into the mix. |
| 5 | Horn Slow | 0.2 | 4.0 | 0.672 | no | 0.20 Hz to 4.00 Hz | Horn | yes | no | The horn's slow speed, in revolutions per second. |
| 6 | Horn Fast | 2.0 | 14.0 | 7.056 | no | 2.00 Hz to 14.00 Hz | Horn | yes | no | The horn's fast speed. |
| 7 | Horn Accel | 0.05 | 40.0 | 0.161 | no | 0.05 s to 40.00 s | Horn | yes | no | The time constant of the horn's lag when it speeds up. |
| 8 | Horn Brake | 0.05 | 40.0 | 0.321 | no | 0.05 s to 40.00 s | Horn | yes | no | The time constant when it slows down (and at Stop). |
| 9 | Drum Slow | 0.1 | 2.0 | 0.6 | no | 0.10 Hz to 2.00 Hz | Drum | yes | no | The drum's slow speed. |
| 10 | Drum Fast | 0.5 | 13.0 | 5.955 | no | 0.50 Hz to 13.00 Hz | Drum | yes | no | The drum's fast speed. |
| 11 | Drum Accel | 0.05 | 40.0 | 4.127 | no | 0.05 s to 40.00 s | Drum | yes | no | The drum's time constant speeding up. |
| 12 | Drum Brake | 0.05 | 40.0 | 1.371 | no | 0.05 s to 40.00 s | Drum | yes | no | The drum's time constant slowing down. |
| 13 | Crossover | 200.0 | 2000.0 | 800.0 | no | 200.00 Hz to 2000.00 Hz | Crossover | yes | no | The band split. setBfree and Custom: a second-order low-pass and high-pass at it. Yamaha VCM: the corners of its crossover filters, scaled from it. |
| 14 | Doppler | 0.0 | 1.0 | 0.7 | no | 0.00 to 1.00 | Modulation | no | no | The rotors' radii's scale, so the Doppler's depth. |
| 15 | AM | 0.0 | 1.0 | 0.7 | no | 0.00 to 1.00 | Modulation | no | no | The amplitude pattern's depth (times a model's per-rotor AM scale). |
| 16 | Mic Distance | 0.1 | 3.0 | 0.42 | no | 0.10 m to 3.00 m | Mic | no | no | The microphones' distance from the rotors (a fixed delay). |
| 17 | Mic Angle | 0.0 | 180.0 | 90.0 | no | 0.00 deg to 180.00 deg | Mic | no | no | The angle between the two microphones. Yamaha VCM: the horn's alone; the drum is alike at both. |
| 18 | Tone | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Tone | no | no | setBfree and Custom: the cabinet low-pass, 1.5 kHz at 0 to 8 kHz at 1. Yamaha VCM: its tone law ([below](#the-yamaha-vcm-tone-and-drive)). |
| 19 | Mix | 0.0 | 1.0 | 1.0 | no | 0.00 to 1.00 | Output | no | no | Dry/wet. |
| 20 | Output | -60.0 | 12.0 | 0.0 | no | -60.00 dB to 12.00 dB | Output | no | no | The wet signal's gain. |
| 21 | Drive | 0.0 | 1.0 | 0.0 | no | 0.00 to 1.00 | Drive | no | no | The cabinet amplifier's drive, per rotor after the split. setBfree and Custom: off at 0, the curve faded in up to 1. Yamaha VCM: its drive law, between each band's crossover and speaker filters. |
| 22 | Drive Horn | 0.0 | 2.0 | 1.0 | no | 0.00 to 2.00 | Drive | no | no | The horn's share of Drive. |
| 23 | Drive Rotor | 0.0 | 2.0 | 1.0 | no | 0.00 to 2.00 | Drive | no | no | The drum's share of Drive. |
| 24 | Speed | 0.0 | 1.0 | 0.0 | yes | Slow, Fast | Speed | no | no | Slow or Fast, for a pedal or the mod wheel. |
| 25 | Stop | 0.0 | 1.0 | 0.0 | yes | Off, On | Speed | no | no | Stops both rotors (with their brake times) whatever Speed says. |
| 26 | Noise | -120.0 | 0.0 | -120.0 | no | -120.00 dB to 0.00 dB | Output | no | no | Yamaha VCM: the background noise, 0 dB the reference's level 127; off at -120. setBfree and Custom: none. |


## Oscairn FX EQ (`org.oscairn.effects.eq`)

Four equalizer modes (Mode 1-4), all ported. All four design at 44.1 kHz and run a rate-matched cascade at other rates. Ids are `mode << 8 | index` (Mode is id 1).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 4.0 | 1.0 | yes | Five-band EQ, Two-band EQ, Three-band EQ, Master EQ | none | no | no | Selects the active mode: 1 Five-band EQ, 2 Two-band EQ, 3 Three-band EQ, 4 Master EQ. |
| 256 | Low Shelf Frequency | 20.0 | 2000.0 | 100.0 | no | 20.0 Hz to 2000.0 Hz | Five-band EQ | no | no | Five-band EQ Low Shelf Frequency control. |
| 257 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Five-band EQ | no | no | Five-band EQ Low Shelf Gain control. |
| 258 | Band 2 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Five-band EQ | no | no | Five-band EQ Band 2 Q control. |
| 259 | Band 2 Frequency | 20.0 | 20000.0 | 400.0 | no | 20.0 Hz to 20000.0 Hz | Five-band EQ | no | no | Five-band EQ Band 2 Frequency control. |
| 260 | Band 2 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Five-band EQ | no | no | Five-band EQ Band 2 Gain control. |
| 261 | Band 3 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Five-band EQ | no | no | Five-band EQ Band 3 Q control. |
| 262 | Band 3 Frequency | 20.0 | 20000.0 | 1000.0 | no | 20.0 Hz to 20000.0 Hz | Five-band EQ | no | no | Five-band EQ Band 3 Frequency control. |
| 263 | Band 3 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Five-band EQ | no | no | Five-band EQ Band 3 Gain control. |
| 264 | Band 4 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Five-band EQ | no | no | Five-band EQ Band 4 Q control. |
| 265 | Band 4 Frequency | 20.0 | 20000.0 | 4000.0 | no | 20.0 Hz to 20000.0 Hz | Five-band EQ | no | no | Five-band EQ Band 4 Frequency control. |
| 266 | Band 4 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Five-band EQ | no | no | Five-band EQ Band 4 Gain control. |
| 267 | High Shelf Frequency | 500.0 | 20000.0 | 8000.0 | no | 500.0 Hz to 20000.0 Hz | Five-band EQ | no | no | Five-band EQ High Shelf Frequency control. |
| 268 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Five-band EQ | no | no | Five-band EQ High Shelf Gain control. |
| 269 | Output Level | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Five-band EQ | no | no | Five-band EQ Output Level control. |
| 512 | Band 1 Type | 0.0 | 5.0 | 0.0 | yes | Off, Low-pass 6 dB, High-pass 6 dB, Low Shelf, High Shelf, Peak | Two-band EQ | no | no | Two-band EQ Band 1 Type control. |
| 513 | Band 1 Frequency | 20.0 | 20000.0 | 63.0 | no | 20.0 Hz to 20000.0 Hz | Two-band EQ | no | no | Two-band EQ Band 1 Frequency control. |
| 514 | Band 1 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Two-band EQ | no | no | Two-band EQ Band 1 Gain control. |
| 515 | Band 1 Q | 0.10000000149011612 | 12.0 | 0.10000000149011612 | no | 0.10 to 12.00 | Two-band EQ | no | no | Two-band EQ Band 1 Q control. |
| 516 | Band 2 Type | 0.0 | 5.0 | 0.0 | yes | Off, Low-pass 6 dB, High-pass 6 dB, Low Shelf, High Shelf, Peak | Two-band EQ | no | no | Two-band EQ Band 2 Type control. |
| 517 | Band 2 Frequency | 20.0 | 20000.0 | 63.0 | no | 20.0 Hz to 20000.0 Hz | Two-band EQ | no | no | Two-band EQ Band 2 Frequency control. |
| 518 | Band 2 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Two-band EQ | no | no | Two-band EQ Band 2 Gain control. |
| 519 | Band 2 Q | 0.10000000149011612 | 12.0 | 0.10000000149011612 | no | 0.10 to 12.00 | Two-band EQ | no | no | Two-band EQ Band 2 Q control. |
| 520 | Output Level | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Two-band EQ | no | no | Two-band EQ Output Level control. |
| 768 | Low Frequency | 20.0 | 5000.0 | 200.0 | no | 20.0 Hz to 5000.0 Hz | Three-band EQ | no | no | Three-band EQ Low Frequency control. |
| 769 | Low Gain | -12.0 | 12.0 | 0.0 | no | -12.00 dB to 12.00 dB | Three-band EQ | no | no | Three-band EQ Low Gain control. |
| 770 | Mid Frequency | 20.0 | 20000.0 | 1000.0 | no | 20.0 Hz to 20000.0 Hz | Three-band EQ | no | no | Three-band EQ Mid Frequency control. |
| 771 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.00 dB to 12.00 dB | Three-band EQ | no | no | Three-band EQ Mid Gain control. |
| 772 | Mid Q | 0.5 | 12.0 | 0.699999988079071 | no | 0.50 to 12.00 | Three-band EQ | no | no | Three-band EQ Mid Q control. |
| 773 | High Frequency | 500.0 | 20000.0 | 8000.0 | no | 500.0 Hz to 20000.0 Hz | Three-band EQ | no | no | Three-band EQ High Frequency control. |
| 774 | High Gain | -12.0 | 12.0 | 0.0 | no | -12.00 dB to 12.00 dB | Three-band EQ | no | no | Three-band EQ High Gain control. |
| 1024 | Band 1 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Master EQ | no | no | Master EQ Band 1 Gain control. |
| 1025 | Band 1 Frequency | 20.0 | 2000.0 | 125.0 | no | 20.0 Hz to 2000.0 Hz | Master EQ | no | no | Master EQ Band 1 Frequency control. |
| 1026 | Band 1 Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.10 to 12.00 | Master EQ | no | no | Master EQ Band 1 Q control. |
| 1027 | Band 1 Shape | 0.0 | 1.0 | 0.0 | yes | Shelf, Peak | Master EQ | no | no | Master EQ Band 1 Shape control. |
| 1028 | Band 2 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Master EQ | no | no | Master EQ Band 2 Gain control. |
| 1029 | Band 2 Frequency | 20.0 | 20000.0 | 400.0 | no | 20.0 Hz to 20000.0 Hz | Master EQ | no | no | Master EQ Band 2 Frequency control. |
| 1030 | Band 2 Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.10 to 12.00 | Master EQ | no | no | Master EQ Band 2 Q control. |
| 1031 | Band 3 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Master EQ | no | no | Master EQ Band 3 Gain control. |
| 1032 | Band 3 Frequency | 20.0 | 20000.0 | 1000.0 | no | 20.0 Hz to 20000.0 Hz | Master EQ | no | no | Master EQ Band 3 Frequency control. |
| 1033 | Band 3 Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.10 to 12.00 | Master EQ | no | no | Master EQ Band 3 Q control. |
| 1034 | Band 4 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Master EQ | no | no | Master EQ Band 4 Gain control. |
| 1035 | Band 4 Frequency | 20.0 | 20000.0 | 4000.0 | no | 20.0 Hz to 20000.0 Hz | Master EQ | no | no | Master EQ Band 4 Frequency control. |
| 1036 | Band 4 Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.10 to 12.00 | Master EQ | no | no | Master EQ Band 4 Q control. |
| 1037 | Band 5 Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Master EQ | no | no | Master EQ Band 5 Gain control. |
| 1038 | Band 5 Frequency | 500.0 | 20000.0 | 8000.0 | no | 500.0 Hz to 20000.0 Hz | Master EQ | no | no | Master EQ Band 5 Frequency control. |
| 1039 | Band 5 Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.10 to 12.00 | Master EQ | no | no | Master EQ Band 5 Q control. |
| 1040 | Band 5 Shape | 0.0 | 1.0 | 0.0 | yes | Shelf, Peak | Master EQ | no | no | Master EQ Band 5 Shape control. |

## Oscairn FX Dynamics (`org.oscairn.effects.dynamics`)

Two compressor modes (Mode 1-2), both ported. Ids are `mode << 8 | index` (Mode is id 1).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 2.0 | 1.0 | yes | Circuit Compressor, Compressor A | none | no | no | Selects the active mode: 1 Circuit Compressor, 2 Compressor A. |
| 256 | Input Level | -139.0 | 0.0 | -18.0 | no | -139.0 dB to 0.0 dB | Circuit Compressor | no | no | Circuit Compressor Input Level control. |
| 257 | Output Level | -139.0 | 0.0 | -18.0 | no | -139.0 dB to 0.0 dB | Circuit Compressor | no | no | Circuit Compressor Output Level control. |
| 258 | Ratio | 0.0 | 4.0 | 1.0 | yes | 2, 4, 8, 12, 20 | Circuit Compressor | no | no | Circuit Compressor Ratio control. |
| 259 | Attack | 0.02199999988079071 | 50.400001525878906 | 8.899999618530273 | no | 0.022 ms to 50.400 ms | Circuit Compressor | no | no | Circuit Compressor Attack control. |
| 260 | Release | 10.880000114440918 | 544.2000122070312 | 144.1999969482422 | no | 10.9 ms to 544.2 ms | Circuit Compressor | no | no | Circuit Compressor Release control. |
| 512 | Attack | 1.0 | 40.0 | 8.0 | no | 1.0 ms to 40.0 ms | Compressor A | no | no | Compressor A Attack control. |
| 513 | Release | 10.0 | 680.0 | 85.0 | no | 10.0 ms to 680.0 ms | Compressor A | no | no | Compressor A Release control. |
| 514 | Threshold | -48.0 | -6.0 | -30.0 | no | -48.0 dB to -6.0 dB | Compressor A | no | no | Compressor A Threshold control. |
| 515 | Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Compressor A | no | no | Compressor A Ratio control. |
| 516 | Output Level | -90.0 | 0.0 | -8.0 | no | -90.0 dB to 0.0 dB | Compressor A | no | no | Compressor A Output Level control. |

## Oscairn FX Tremolo & Rotary (`org.oscairn.effects.tremolo-rotary`)

Three modulation modes (Mode 1-3), all ported. Ids are `mode << 8 | index` (Mode is id 1).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 3.0 | 1.0 | yes | Rotary A, Auto Pan, Tremolo | none | no | no | Selects the active mode: 1 Rotary A, 2 Auto Pan, 3 Tremolo. |
| 256 | Speed | 0.0 | 1.0 | 0.0 | yes | Slow, Fast | Rotary A | no | no | Rotary A Speed control. |
| 257 | Rotor Slow Speed | 0.0 | 2.6500000953674316 | 0.7990000247955322 | no | 0.000 Hz to 2.650 Hz | Rotary A | no | no | Rotary A Rotor Slow Speed control. |
| 258 | Horn Slow Speed | 0.0 | 2.6500000953674316 | 1.093000054359436 | no | 0.000 Hz to 2.650 Hz | Rotary A | no | no | Rotary A Horn Slow Speed control. |
| 259 | Rotor Fast Speed | 0.0 | 39.70000076293945 | 6.729000091552734 | no | 0.000 Hz to 39.700 Hz | Rotary A | no | no | Rotary A Rotor Fast Speed control. |
| 260 | Horn Fast Speed | 0.0 | 39.70000076293945 | 7.4019999504089355 | no | 0.000 Hz to 39.700 Hz | Rotary A | no | no | Rotary A Horn Fast Speed control. |
| 261 | Rotor Ramp Time | 0.0 | 12.699999809265137 | 7.699999809265137 | no | 0.0 s to 12.7 s | Rotary A | no | no | Rotary A Rotor Ramp Time control. |
| 262 | Horn Ramp Time | 0.0 | 12.699999809265137 | 1.399999976158142 | no | 0.0 s to 12.7 s | Rotary A | no | no | Rotary A Horn Ramp Time control. |
| 263 | Rotor Depth | 0.0 | 100.0 | 38.599998474121094 | no | 0.0 % to 100.0 % | Rotary A | no | no | Rotary A Rotor Depth control. |
| 264 | Horn Depth | 0.0 | 100.0 | 44.099998474121094 | no | 0.0 % to 100.0 % | Rotary A | no | no | Rotary A Horn Depth control. |
| 265 | Balance | -100.0 | 100.0 | 14.300000190734863 | no | -100.0 % to 100.0 % | Rotary A | no | no | Rotary A Balance control. |
| 266 | Low Shelf Frequency | 32.0 | 2000.0 | 315.0 | no | 32.000 Hz to 2000.000 Hz | Rotary A | no | no | Rotary A Low Shelf Frequency control. |
| 267 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Rotary A | no | no | Rotary A Low Shelf Gain control. |
| 268 | High Shelf Frequency | 500.0 | 16000.0 | 1200.0 | no | 500.000 Hz to 16000.000 Hz | Rotary A | no | no | Rotary A High Shelf Frequency control. |
| 269 | High Shelf Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Rotary A | no | no | Rotary A High Shelf Gain control. |
| 270 | Mic Angle | 0.0 | 180.0 | 180.0 | no | 0 deg to 180 deg | Rotary A | no | no | Rotary A Mic Angle control. |
| 512 | LFO Speed | 0.0 | 39.70000076293945 | 1.3040000200271606 | no | 0.00 Hz to 39.70 Hz | Auto Pan | no | no | Auto Pan LFO Speed control. |
| 513 | L/R Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Auto Pan | no | no | Auto Pan L/R Depth control. |
| 514 | F/R Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Auto Pan | no | no | Auto Pan F/R Depth control. |
| 515 | Pan Direction | 0.0 | 5.0 | 5.0 | yes | L<>R, L>>R, L<<R, L turn, R turn, L/R | Auto Pan | no | no | Auto Pan Pan Direction control. |
| 516 | LFO Wave | 0.0 | 28.0 | 20.0 | yes | 0 to 28 | Auto Pan | no | no | Auto Pan LFO Wave control. |
| 517 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Auto Pan | no | no | Auto Pan Low Shelf Frequency control. |
| 518 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Auto Pan | no | no | Auto Pan Low Shelf Gain control. |
| 519 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Auto Pan | no | no | Auto Pan High Shelf Frequency control. |
| 520 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Auto Pan | no | no | Auto Pan High Shelf Gain control. |
| 521 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Auto Pan | no | no | Auto Pan Mid Frequency control. |
| 522 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Auto Pan | no | no | Auto Pan Mid Gain control. |
| 523 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Auto Pan | no | no | Auto Pan Mid Width control. |
| 524 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Auto Pan | no | no | Auto Pan Input Mode control. |
| 768 | LFO Speed | 0.0 | 39.70000076293945 | 4.880000114440918 | no | 0.00 Hz to 39.70 Hz | Tremolo | no | no | Tremolo LFO Speed control. |
| 769 | AM Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Tremolo | no | no | Tremolo AM Depth control. |
| 770 | PM Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Tremolo | no | no | Tremolo PM Depth control. |
| 771 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Tremolo | no | no | Tremolo Low Shelf Frequency control. |
| 772 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tremolo | no | no | Tremolo Low Shelf Gain control. |
| 773 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Tremolo | no | no | Tremolo High Shelf Frequency control. |
| 774 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tremolo | no | no | Tremolo High Shelf Gain control. |
| 775 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Tremolo | no | no | Tremolo Mid Frequency control. |
| 776 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Tremolo | no | no | Tremolo Mid Gain control. |
| 777 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Tremolo | no | no | Tremolo Mid Width control. |
| 778 | LFO Phase Difference | -180.0 | 180.0 | 0.0 | no | -180 deg to 180 deg | Tremolo | no | no | Tremolo LFO Phase Difference control. |
| 779 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Tremolo | no | no | Tremolo Input Mode control. |

## Oscairn FX Chorus (`org.oscairn.effects.chorus`)

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 5.0 | 1.0 | yes | Chorus A, Chorus B, Dual Modulator, Chorus C, Dual Detune | none | no | no | Selects the active mode. |
| 256 | LFO Speed | 0.0 | 39.709999084472656 | 0.21028518676757812 | no | 0.00 Hz to 39.71 Hz | Chorus A | no | no | Chorus A LFO Speed control. |
| 257 | PM Depth | 0.0 | 127.0 | 54.0 | yes | 0 to 127 | Chorus A | no | no | Chorus A PM Depth control. |
| 258 | Feedback | -63.0 | 63.0 | 9.0 | yes | -63 to 63 | Chorus A | no | no | Chorus A Feedback control. |
| 259 | Delay Offset | 0.0 | 50.0 | 9.899999618530273 | no | 0.0 ms to 50.0 ms | Chorus A | no | no | Chorus A Delay Offset control. |
| 260 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Chorus A | no | no | Chorus A Low Shelf Frequency control. |
| 261 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus A | no | no | Chorus A Low Shelf Gain control. |
| 262 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Chorus A | no | no | Chorus A High Shelf Frequency control. |
| 263 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus A | no | no | Chorus A High Shelf Gain control. |
| 264 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Chorus A | no | no | Chorus A Mid Frequency control. |
| 265 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus A | no | no | Chorus A Mid Gain control. |
| 266 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Chorus A | no | no | Chorus A Mid Width control. |
| 267 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Chorus A | no | no | Chorus A Mix control. |
| 268 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Chorus A | no | no | Chorus A Input Mode control. |
| 512 | LFO Speed | 0.0 | 39.709999084472656 | 0.5046844482421875 | no | 0.00 Hz to 39.71 Hz | Chorus B | no | no | Chorus B LFO Speed control. |
| 513 | LFO Depth | 0.0 | 127.0 | 23.0 | yes | 0 to 127 | Chorus B | no | no | Chorus B LFO Depth control. |
| 514 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Chorus B | no | no | Chorus B Feedback control. |
| 515 | Delay Offset | 0.0 | 50.0 | 0.10000000149011612 | no | 0.0 ms to 50.0 ms | Chorus B | no | no | Chorus B Delay Offset control. |
| 516 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Chorus B | no | no | Chorus B Low Shelf Frequency control. |
| 517 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus B | no | no | Chorus B Low Shelf Gain control. |
| 518 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Chorus B | no | no | Chorus B High Shelf Frequency control. |
| 519 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus B | no | no | Chorus B High Shelf Gain control. |
| 520 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Chorus B | no | no | Chorus B Mid Frequency control. |
| 521 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus B | no | no | Chorus B Mid Gain control. |
| 522 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Chorus B | no | no | Chorus B Mid Width control. |
| 523 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Chorus B | no | no | Chorus B Mix control. |
| 524 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Chorus B | no | no | Chorus B Input Mode control. |
| 768 | LFO Speed | 0.0 | 39.709999084472656 | 0.25234222412109375 | no | 0.00 Hz to 39.71 Hz | Dual Modulator | no | no | Dual Modulator LFO Speed control. |
| 769 | AM Depth | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dual Modulator | no | no | Dual Modulator AM Depth control. |
| 770 | PM Depth | 0.0 | 127.0 | 54.0 | yes | 0 to 127 | Dual Modulator | no | no | Dual Modulator PM Depth control. |
| 771 | Feedback | -63.0 | 63.0 | 13.0 | yes | -63 to 63 | Dual Modulator | no | no | Dual Modulator Feedback control. |
| 772 | Delay Offset | 0.0 | 50.0 | 17.100000381469727 | no | 0.0 ms to 50.0 ms | Dual Modulator | no | no | Dual Modulator Delay Offset control. |
| 773 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Dual Modulator | no | no | Dual Modulator Low Shelf Frequency control. |
| 774 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dual Modulator | no | no | Dual Modulator Low Shelf Gain control. |
| 775 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Dual Modulator | no | no | Dual Modulator High Shelf Frequency control. |
| 776 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dual Modulator | no | no | Dual Modulator High Shelf Gain control. |
| 777 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Dual Modulator | no | no | Dual Modulator Mid Frequency control. |
| 778 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dual Modulator | no | no | Dual Modulator Mid Gain control. |
| 779 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Dual Modulator | no | no | Dual Modulator Mid Width control. |
| 780 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Dual Modulator | no | no | Dual Modulator Mix control. |
| 781 | Input Mode | 0.0 | 1.0 | 0.0 | yes | Mono, Stereo | Dual Modulator | no | no | Dual Modulator Input Mode control. |
| 1024 | LFO Speed | 0.0 | 39.709999084472656 | 0.4626274108886719 | no | 0.00 Hz to 39.71 Hz | Chorus C | no | no | Chorus C LFO Speed control. |
| 1025 | LFO Depth | 0.0 | 127.0 | 25.0 | yes | 0 to 127 | Chorus C | no | no | Chorus C LFO Depth control. |
| 1026 | Delay Offset | 0.0 | 50.0 | 0.10000000149011612 | no | 0.0 ms to 50.0 ms | Chorus C | no | no | Chorus C Delay Offset control. |
| 1027 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Chorus C | no | no | Chorus C Low Shelf Frequency control. |
| 1028 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus C | no | no | Chorus C Low Shelf Gain control. |
| 1029 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Chorus C | no | no | Chorus C High Shelf Frequency control. |
| 1030 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus C | no | no | Chorus C High Shelf Gain control. |
| 1031 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Chorus C | no | no | Chorus C Mid Frequency control. |
| 1032 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Chorus C | no | no | Chorus C Mid Gain control. |
| 1033 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Chorus C | no | no | Chorus C Mid Width control. |
| 1034 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Chorus C | no | no | Chorus C Mix control. |
| 1280 | Detune | -50.0 | 50.0 | 10.0 | yes | -50 cents to 50 cents | Dual Detune | no | no | Dual Detune Detune control. |
| 1281 | Initial Delay L | 0.0 | 50.0 | 0.0 | no | 0.0 ms to 50.0 ms | Dual Detune | no | no | Dual Detune Initial Delay L control. |
| 1282 | Initial Delay R | 0.0 | 50.0 | 0.0 | no | 0.0 ms to 50.0 ms | Dual Detune | no | no | Dual Detune Initial Delay R control. |
| 1283 | Spread | 0.0 | 63.0 | 32.0 | yes | 0 to 63 | Dual Detune | no | no | Dual Detune Spread control. |
| 1284 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Dual Detune | no | no | Dual Detune Low Shelf Frequency control. |
| 1285 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dual Detune | no | no | Dual Detune Low Shelf Gain control. |
| 1286 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Dual Detune | no | no | Dual Detune High Shelf Frequency control. |
| 1287 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dual Detune | no | no | Dual Detune High Shelf Gain control. |
| 1288 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Dual Detune | no | no | Dual Detune Mix control. |

## Oscairn FX Amp Chain (`org.oscairn.effects.amp-chain`)

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 1.0 | 1.0 | yes | Amp Chain A | none | no | no | Selects the active mode. |
| 256 | Compressor Sustain | 0.0 | 10.0 | 1.7999999523162842 | no | 0.0 to 10.0 | Amp Chain A | no | no | Amp Chain A Compressor Sustain control. |
| 257 | Distortion | 0.0 | 2.0 | 1.0 | yes | Off, Clean 1, Crunch 1 | Amp Chain A | no | no | Amp Chain A Distortion control. |
| 258 | Drive | 0.0 | 10.0 | 1.7999999523162842 | no | 0.0 to 10.0 | Amp Chain A | no | no | Amp Chain A Drive control. |
| 259 | Pre-EQ | 0.0 | 1.0 | 0.0 | yes | Pre-EQ A, Pre-EQ B | Amp Chain A | no | no | Amp Chain A Pre-EQ control. |
| 260 | Tone | 0.0 | 10.0 | 1.5 | no | 0.0 to 10.0 | Amp Chain A | no | no | Amp Chain A Tone control. |
| 261 | Presence | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Amp Chain A | no | no | Amp Chain A Presence control. |
| 262 | Speaker | 0.0 | 2.0 | 1.0 | yes | Off, Speaker A, Speaker B | Amp Chain A | no | no | Amp Chain A Speaker control. |
| 263 | Delay | 0.0 | 2.0 | 1.0 | yes | Off, Stereo Echo A, Mono Delay A | Amp Chain A | no | no | Amp Chain A Delay control. |
| 264 | Delay Control | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Amp Chain A | no | no | Amp Chain A Delay Control control. |
| 265 | Delay Time | 0.0 | 127.0 | 48.0 | yes | 0 to 127 | Amp Chain A | no | no | Amp Chain A Delay Time control. |
| 266 | Output Level | 0.0 | 127.0 | 109.0 | yes | 0 to 127 | Amp Chain A | no | no | Amp Chain A Output Level control. |

## Overdrive (no plugin yet)

`dsp/src/overdrive.rs` is a kernel (Drive, Output, Mix; `PARAMS` is 3) with no CLAP plugin, so it has no
parameters and no model. The rotary's own drive parameters (21-23) are the ones that ship.

