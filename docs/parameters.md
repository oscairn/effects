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
`plugin/src/text.rs`, for every mode, compared with the C++ build's by `effects-compare`). The saved state is the C++ build's
(`load_foreign` in `plugin/src/modes.rs` and `plugin/src/oscairn_delay.rs`) or the SDK's own
(`STATE_VERSION` in `plugin/src/rotary.rs`).

A model can set a parameter's default: the rotary's five models set ids 5-13 (`MODEL_DEFAULTS`, `param_default`);
no other plugin has a model. See [models.md](models.md) and, for the rotary, [rotary.md](rotary.md).

Yamaha, MONTAGE, MODX, SPX and VCM are trademarks of Yamaha Corporation. Oscairn is not affiliated with or endorsed by Yamaha; the names only say which instrument's effect a mode emulates.

## Oscairn FX Reverb (`org.oscairn.effects.reverb`)

The reverb has nine modes (Mode 1-9) and lists every mode's parameters, as the C++ build does; the port
implements modes 1-9. Ids are `mode << 8 | index` (the Mode
parameter itself is id 1). Sets 10-18 belong to models that never were a Mode: Yamaha REV-X Room, Yamaha SPX Room and
Yamaha R3 Room (one set), Yamaha R3 Plate, and the Types Space Simulator, Gated Reverb, Reverse Reverb, Shimmer Reverb,
Damper Resonance and Early Reflection.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 9.0 | 2.0 | yes | Reverb 1, Reverb 2, Yamaha REV-X Hall, Yamaha SPX Hall, Yamaha SPX Stage, Yamaha R3 Hall, Yamaha HD Hall, Yamaha HD Room, Yamaha HD Plate | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type and model: 1 Reverb 1 (Room), 2 Reverb 2 (Hall), 3 Yamaha REV-X Hall (Hall), 4 Yamaha SPX Hall (Hall), 5 Yamaha SPX Stage (Hall), 6 Yamaha R3 Hall (Hall), 7 Yamaha HD Hall (Hall), 8 Yamaha HD Room (Room), 9 Yamaha HD Plate (Plate). |
| 2 | Type | 0.0 | 8.0 | 0.0 | yes | Hall, Room, Plate, Gated Reverb, Reverse Reverb, Shimmer Reverb, Space Simulator, Damper Resonance, Early Reflection | none | no | no | Effect type (`fits` filter target for reverb models): 0 Hall, 1 Room, 2 Plate, 3 Gated Reverb, 4 Reverse Reverb, 5 Shimmer Reverb, 6 Space Simulator, 7 Damper Resonance, 8 Early Reflection (`Yamaha SPX Stage` maps to Hall). |
| 256 | Pre-Delay | -8.0 | 5.0 | -4.0 | no | 3.9 ms to 32.00 s | Reverb 1 | no | no | Reverb 1's Pre-Delay: the mono input's ring-buffer delay on a log2 scale (`process`, `pdtime`). |
| 257 | Room Shape | 0.0 | 3.0 | 0.0 | yes | Type 1, Type 2, Type 3, Type 4 | Reverb 1 | no | no | Reverb 1's Room Shape: selects one of the four delay-time presets (`loadpreset`, `PRESETS`). |
| 258 | Size | 0.0 | 1.0 | 0.5 | no | 0.00 % to 100.00 % | Reverb 1 | no | no | Reverb 1's Size: scales every preset delay time (`loadpreset`). |
| 259 | Decay Time | -4.0 | 6.0 | 1.0 | no | 0.06 s to 64.00 s | Reverb 1 | no | no | Reverb 1's Decay Time: sets each tap's feedback gain on a log2 scale (`update_rtime`). |
| 260 | HF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 % to 100.00 % | Reverb 1 | no | no | Reverb 1's HF Damping: one-pole damping of the tap outputs, clamped to 0.01–0.99 (`process`). |
| 261 | Low Cut | -60.0 | 70.0 | -24.0 | no | 13.75 Hz to 25087.71 Hz | Reverb 1 | no | no | Reverb 1's Low Cut: high-pass filter on the wet signal (`initialize`, `process`). |
| 262 | Peak Freq | -60.0 | 70.0 | 0.0 | no | 13.75 Hz to 25087.71 Hz | Reverb 1 | no | no | Reverb 1's Peak Freq: centre of the wet peak-EQ section (`update_filters`). |
| 263 | Peak Gain | -48.0 | 48.0 | 0.0 | no | -48.00 dB to 48.00 dB | Reverb 1 | no | no | Reverb 1's Peak Gain: gain of the wet peak-EQ section (`update_filters`). |
| 264 | High Cut | -60.0 | 70.0 | 70.0 | no | 13.75 Hz to 25087.71 Hz | Reverb 1 | no | no | Reverb 1's High Cut: low-pass filter on the wet signal (`update_filters`). |
| 265 | Mix | 0.0 | 1.0 | 0.5 | no | 0.00 % to 100.00 % | Reverb 1 | no | no | Reverb 1's Mix: dry/wet crossfade with the reference's block interpolator (`process`). |
| 266 | Width | -24.0 | 24.0 | 0.0 | no | -24.00 dB to 24.00 dB | Reverb 1 | no | no | Reverb 1's Width: mid/side width gain in decibels (`process`). |
| 512 | Pre-Delay | -8.0 | 1.0 | -4.0 | no | 0s to 2.00 s | Reverb 2 | no | no | Reverb 2's Pre-Delay control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 513 | Room Size | -1.0 | 1.0 | 0.0 | no | -100.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's Room Size control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 514 | Decay Time | -4.0 | 6.0 | 0.75 | no | 0s to 64.00 s | Reverb 2 | no | no | Reverb 2's Decay Time control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 515 | Diffusion | 0.0 | 1.0 | 1.0 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's Diffusion control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 516 | Buildup | 0.0 | 1.0 | 1.0 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's Buildup control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 517 | Modulation | 0.0 | 1.0 | 0.5 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's Modulation control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 518 | LF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's LF Damping control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 519 | HF Damping | 0.0 | 1.0 | 0.20000000298023224 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's HF Damping control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 520 | Width | -24.0 | 24.0 | 0.0 | no | -24.00 dB to 24.00 dB | Reverb 2 | no | no | Reverb 2's Width control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 521 | Mix | 0.0 | 1.0 | 0.33000001311302185 | no | 0.00 % to 100.00 % | Reverb 2 | no | no | Reverb 2's Mix control, processed by the Rust port (`dsp/src/reverb2.rs`). |
| 768 | Reverb Time | 0.30000001192092896 | 18.0 | 3.5 | no | 0.3 s to 18.0 s | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Reverb Time: the tank's decay time; sets the loop gain (with Room Size) and the output level from fitted tables (`time_at`, `loop_gain`, `level_db`, `dsp/src/hall.rs`, `Core::set`). |
| 769 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Diffusion, 0 to 10: how far the input's three all-passes' diffused signal replaces the plain one, a crossfade of round(Diffusion) / 10 (`Core::set`, `mix`). |
| 770 | Initial Delay | 0.10000000149011612 | 200.0 | 67.80000305175781 | no | 0.1 ms to 200.0 ms | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Initial Delay: the time before the first early reflection, and so before the tank starts to fill, in milliseconds (`Core::set`, `base`). |
| 771 | HPF Cutoff | 20.0 | 8000.0 | 80.0 | no | 20 Hz to 8000 Hz | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's HPF Cutoff: the first-order high-pass on each side's input; off at 20.5 Hz and below (`hp_on`). |
| 772 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's LPF Cutoff: the first-order low-pass on each side's output; off at 19999.5 Hz and above (`lp_on`). |
| 773 | Room Size | 0.0 | 31.0 | 29.0 | yes | 0 to 31 | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Room Size, 0 to 31 (rounded): scales the early-reflection taps, the diffusers, the tank's all-passes and its lines through fitted tables (`size_at`, `size_scale`, `line_scale`, `tank_ap_scale`), and picks the loop gain and the loop's high-frequency damping (`loop_gain`, `high_scale`), as small rooms ring on longer than their size alone gives. |
| 774 | High Ratio | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's High Ratio, 0.1 to 1.0 (rounded to a tenth): the high-frequency damping, the corner of the low-pass in the input and in the tank loop, one fitted value per tenth (`in_high_hz`, `high_hz`). |
| 775 | Low Ratio | 0.10000000149011612 | 1.399999976158142 | 0.699999988079071 | no | 0.1 to 1.4 | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Low Ratio, 0.1 to 1.4: the input's low shelf (gain 10 x ratio - 10 dB, held at +2 dB at most, corner near 800 Hz) and the tank loop's low shelf (gain from the fitted `loop_shelf_db`). |
| 776 | Decay | 0.0 | 63.0 | 55.0 | yes | 0 to 63 | Yamaha REV-X Hall | no | no | Yamaha REV-X Hall's Decay, 0 to 63 (rounded): shifts the early reflections' delay by a fitted amount (`decay_shift_ms`), sets the gain of the third and fourth early-reflection taps (`decay_db`) and of the tank's feed (`tank_db`). |
| 1024 | Reverb Time | 0.30000001192092896 | 30.0 | 2.0999999046325684 | no | 0.3 s to 30.0 s | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Reverb Time control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1025 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Diffusion control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1026 | Initial Delay | 0.10000000149011612 | 200.0 | 12.699999809265137 | no | 0.1 ms to 200.0 ms | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Initial Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1027 | HPF Cutoff | 20.0 | 8000.0 | 90.0 | no | 20 Hz to 8000 Hz | Yamaha SPX Hall | no | no | Yamaha SPX Hall's HPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1028 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Yamaha SPX Hall | no | no | Yamaha SPX Hall's LPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1029 | Reverb Delay | 0.10000000149011612 | 200.0 | 0.10000000149011612 | no | 0.1 ms to 200.0 ms | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Reverb Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1030 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Density control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1031 | ER/Rev Balance | -63.0 | 63.0 | -14.0 | yes | -63 to 63 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's ER/Rev Balance control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1032 | High Damp | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's High Damp control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1033 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Mix: dry and wet both at unity at 0; towards either end the other side falls as the square of its distance to it (`ms_balance`). |
| 1034 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha SPX Hall | no | no | Yamaha SPX Hall's Feedback: how much of the input returns after the Initial Delay plus the Reverb Delay, negative inverted; 516/32768 a step (`dsp/src/tank.rs`). |
| 1280 | Reverb Time | 0.30000001192092896 | 30.0 | 1.899999976158142 | no | 0.3 s to 30.0 s | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Reverb Time control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1281 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Diffusion control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1282 | Initial Delay | 0.10000000149011612 | 200.0 | 25.299999237060547 | no | 0.1 ms to 200.0 ms | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Initial Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1283 | HPF Cutoff | 20.0 | 8000.0 | 45.0 | no | 20 Hz to 8000 Hz | Yamaha SPX Stage | no | no | Yamaha SPX Stage's HPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1284 | LPF Cutoff | 1000.0 | 20000.0 | 10000.0 | no | 1000 Hz to 20000 Hz | Yamaha SPX Stage | no | no | Yamaha SPX Stage's LPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1285 | Reverb Delay | 0.10000000149011612 | 200.0 | 4.800000190734863 | no | 0.1 ms to 200.0 ms | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Reverb Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1286 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Density control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1287 | ER/Rev Balance | -63.0 | 63.0 | -12.0 | yes | -63 to 63 | Yamaha SPX Stage | no | no | Yamaha SPX Stage's ER/Rev Balance control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1288 | High Damp | 0.10000000149011612 | 1.0 | 0.699999988079071 | no | 0.1 to 1.0 | Yamaha SPX Stage | no | no | Yamaha SPX Stage's High Damp control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1289 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Yamaha SPX Stage | no | no | Yamaha SPX Stage's Mix: dry and wet both at unity at 0; towards either end the other side falls as the square of its distance to it (`ms_balance`). |
| 1536 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Reverb Time control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1537 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Diffusion control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1538 | Initial Delay | 0.10000000149011612 | 200.0 | 45.70000076293945 | no | 0.1 ms to 200.0 ms | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Initial Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1539 | HPF Cutoff | 20.0 | 8000.0 | 280.0 | no | 20 Hz to 8000 Hz | Yamaha R3 Hall | no | no | Yamaha R3 Hall's HPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1540 | LPF Cutoff | 1000.0 | 20000.0 | 2800.0 | no | 1000 Hz to 20000 Hz | Yamaha R3 Hall | no | no | Yamaha R3 Hall's LPF Cutoff control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1541 | Reverb Delay | 0.10000000149011612 | 200.0 | 70.9000015258789 | no | 0.1 ms to 200.0 ms | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Reverb Delay control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1542 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Density control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1543 | ER/Rev Balance | -63.0 | 63.0 | 9.0 | yes | -63 to 63 | Yamaha R3 Hall | no | no | Yamaha R3 Hall's ER/Rev Balance control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1544 | High Damp | 0.10000000149011612 | 1.0 | 0.8999999761581421 | no | 0.1 to 1.0 | Yamaha R3 Hall | no | no | Yamaha R3 Hall's High Damp control, processed by the Rust port (`dsp/src/tank.rs`). |
| 1545 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Yamaha R3 Hall | no | no | Yamaha R3 Hall's Mix: dry and wet both at unity at 0; towards either end the other side falls as the square of its distance to it (`ms_balance`). |
| 1792 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Yamaha HD Hall | no | no | Yamaha HD Hall's Reverb Time control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1793 | Room Size | 0.0 | 4.0 | 2.0 | yes | 0, 1, 2, 3, 4 | Yamaha HD Hall | no | no | Yamaha HD Hall's Room Size control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1794 | Initial Delay | 0.10000000149011612 | 200.0 | 37.900001525878906 | no | 0.1 ms to 200.0 ms | Yamaha HD Hall | no | no | Yamaha HD Hall's Initial Delay control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1795 | High Damp Freq | 1000.0 | 20000.0 | 6300.0 | no | 1000 Hz to 20000 Hz | Yamaha HD Hall | no | no | Yamaha HD Hall's High Damp Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1796 | High Ratio | 0.0 | 1.0 | 0.800000011920929 | no | 0.0 to 1.0 | Yamaha HD Hall | no | no | Yamaha HD Hall's High Ratio control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1797 | EQ Low Freq | 22.0 | 1000.0 | 45.0 | no | 22 Hz to 1000 Hz | Yamaha HD Hall | no | no | Yamaha HD Hall's EQ Low Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1798 | EQ Low Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Hall | no | no | Yamaha HD Hall's EQ Low Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1799 | EQ High Freq | 500.0 | 18000.0 | 16000.0 | no | 500 Hz to 18000 Hz | Yamaha HD Hall | no | no | Yamaha HD Hall's EQ High Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 1800 | EQ High Gain | -12.0 | 12.0 | 2.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Hall | no | no | Yamaha HD Hall's EQ High Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2048 | Reverb Time | 0.30000001192092896 | 30.0 | 1.2000000476837158 | no | 0.3 s to 30.0 s | Yamaha HD Room | no | no | Yamaha HD Room's Reverb Time control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2049 | Room Size | 0.0 | 4.0 | 2.0 | yes | 0, 1, 2, 3, 4 | Yamaha HD Room | no | no | Yamaha HD Room's Room Size control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2050 | Initial Delay | 0.10000000149011612 | 200.0 | 6.400000095367432 | no | 0.1 ms to 200.0 ms | Yamaha HD Room | no | no | Yamaha HD Room's Initial Delay control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2051 | High Damp Freq | 1000.0 | 20000.0 | 6300.0 | no | 1000 Hz to 20000 Hz | Yamaha HD Room | no | no | Yamaha HD Room's High Damp Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2052 | High Ratio | 0.0 | 1.0 | 0.6000000238418579 | no | 0.0 to 1.0 | Yamaha HD Room | no | no | Yamaha HD Room's High Ratio control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2053 | EQ Low Freq | 22.0 | 1000.0 | 40.0 | no | 22 Hz to 1000 Hz | Yamaha HD Room | no | no | Yamaha HD Room's EQ Low Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2054 | EQ Low Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Room | no | no | Yamaha HD Room's EQ Low Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2055 | EQ High Freq | 500.0 | 18000.0 | 18000.0 | no | 500 Hz to 18000 Hz | Yamaha HD Room | no | no | Yamaha HD Room's EQ High Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2056 | EQ High Gain | -12.0 | 12.0 | 2.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Room | no | no | Yamaha HD Room's EQ High Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2304 | Reverb Time | 0.30000001192092896 | 30.0 | 2.4000000953674316 | no | 0.3 s to 30.0 s | Yamaha HD Plate | no | no | Yamaha HD Plate's Reverb Time control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2305 | Plate Type | 0.0 | 2.0 | 1.0 | yes | 0, 1, 2 | Yamaha HD Plate | no | no | Yamaha HD Plate's Plate Type control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2306 | Initial Delay | 0.10000000149011612 | 200.0 | 12.699999809265137 | no | 0.1 ms to 200.0 ms | Yamaha HD Plate | no | no | Yamaha HD Plate's Initial Delay control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2307 | High Damp Freq | 1000.0 | 20000.0 | 8000.0 | no | 1000 Hz to 20000 Hz | Yamaha HD Plate | no | no | Yamaha HD Plate's High Damp Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2308 | High Ratio | 0.0 | 1.0 | 0.800000011920929 | no | 0.0 to 1.0 | Yamaha HD Plate | no | no | Yamaha HD Plate's High Ratio control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2309 | EQ Low Freq | 22.0 | 1000.0 | 80.0 | no | 22 Hz to 1000 Hz | Yamaha HD Plate | no | no | Yamaha HD Plate's EQ Low Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2310 | EQ Low Gain | -12.0 | 12.0 | -1.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Plate | no | no | Yamaha HD Plate's EQ Low Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2311 | EQ High Freq | 500.0 | 18000.0 | 2500.0 | no | 500 Hz to 18000 Hz | Yamaha HD Plate | no | no | Yamaha HD Plate's EQ High Freq control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2312 | EQ High Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Yamaha HD Plate | no | no | Yamaha HD Plate's EQ High Gain control, processed by the Rust port (`dsp/src/monotank.rs`). |
| 2560 | Reverb Time | 0.30000001192092896 | 10.0 | 0.5 | no | 0.3 s to 10.0 s | Yamaha REV-X Room | no | no | Yamaha REV-X Room Reverb Time: the decay time of the late part (`dsp/src/rev_x_room.rs`). |
| 2561 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha REV-X Room | no | no | Yamaha REV-X Room Diffusion: crossfades the diffused input in (`dsp/src/rev_x_room.rs`). |
| 2562 | Initial Delay | 0.10000000149011612 | 200.0 | 0.10000000149011612 | no | 0.1 ms to 200.0 ms | Yamaha REV-X Room | no | no | Yamaha REV-X Room Initial Delay: the time before the reverb (`dsp/src/rev_x_room.rs`). |
| 2563 | HPF Cutoff | 20.0 | 8000.0 | 50.0 | no | 20 Hz to 8000 Hz | Yamaha REV-X Room | no | no | Yamaha REV-X Room HPF Cutoff: the high-pass filter's corner (`dsp/src/rev_x_room.rs`). |
| 2564 | LPF Cutoff | 1000.0 | 20000.0 | 6300.0 | no | 1000 Hz to 20000 Hz | Yamaha REV-X Room | no | no | Yamaha REV-X Room LPF Cutoff: the corner above which the highs fall by 8 dB (`dsp/src/rev_x_room.rs`). |
| 2565 | Room Size | 0.0 | 31.0 | 19.0 | yes | 0 to 31 | Yamaha REV-X Room | no | no | Yamaha REV-X Room Room Size: sets every delay (`dsp/src/rev_x_room.rs`). |
| 2566 | High Ratio | 0.10000000149011612 | 1.0 | 0.699999988079071 | no | 0.1 to 1.0 | Yamaha REV-X Room | no | no | Yamaha REV-X Room High Ratio: the highs' decay (`dsp/src/rev_x_room.rs`). |
| 2567 | Low Ratio | 0.10000000149011612 | 1.399999976158142 | 1.0 | no | 0.1 to 1.4 | Yamaha REV-X Room | no | no | Yamaha REV-X Room Low Ratio: the lows' decay and level (`dsp/src/rev_x_room.rs`). |
| 2568 | Decay | 0.0 | 63.0 | 26.0 | yes | 0 to 63 | Yamaha REV-X Room | no | no | Yamaha REV-X Room Decay: the level of the later repeats of the input (`dsp/src/rev_x_room.rs`). |
| 2816 | Reverb Time | 0.30000001192092896 | 30.0 | 0.800000011920929 | no | 0.3 s to 30.0 s | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Reverb Time: the decay time of the late part (`dsp/src/comb_room.rs`). |
| 2817 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Diffusion: how far the two outputs differ, by delaying echoes on one side (`dsp/src/comb_room.rs`). |
| 2818 | Initial Delay | 0.10000000149011612 | 200.0 | 25.299999237060547 | no | 0.1 ms to 200.0 ms | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Initial Delay: the time before the reverb (`dsp/src/comb_room.rs`). |
| 2819 | HPF Cutoff | 20.0 | 8000.0 | 32.0 | no | 20 Hz to 8000 Hz | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room HPF Cutoff: the high-pass filter's corner (`dsp/src/comb_room.rs`). |
| 2820 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room LPF Cutoff: the low-pass filter's corner (`dsp/src/comb_room.rs`). |
| 2821 | Reverb Delay | 0.10000000149011612 | 200.0 | 8.0 | no | 0.1 ms to 200.0 ms | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Reverb Delay: how long after the early reflections the late part starts (`dsp/src/comb_room.rs`). |
| 2822 | Density | 0.0 | 4.0 | 3.0 | yes | 0, 1, 2, 3, 4 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Density: how many all-passes thicken the echoes (`dsp/src/comb_room.rs`). |
| 2823 | ER/Rev Balance | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room ER/Rev Balance: the early reflections against the late part (`dsp/src/comb_room.rs`). |
| 2824 | High Damp | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room High Damp: the highs in each round; lower dies away darker (`dsp/src/comb_room.rs`). |
| 2825 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Feedback: how much returns to the input after the Initial Delay, negative inverted (`dsp/src/comb_room.rs`). |
| 2826 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Yamaha SPX and R3 Room | no | no | Yamaha SPX and R3 Room Mix: the balance of the dry signal and the reverb (`dsp/src/comb_room.rs`). |
| 3072 | Reverb Time | 0.30000001192092896 | 30.0 | 2.5999999046325684 | no | 0.3 s to 30.0 s | Yamaha R3 Plate | no | no | Yamaha R3 Plate Reverb Time: the decay time of the late part (`dsp/src/comb_room.rs`). |
| 3073 | Diffusion | 0.0 | 10.0 | 10.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha R3 Plate | no | no | Yamaha R3 Plate Diffusion: how far the two outputs differ, by delaying echoes on one side (`dsp/src/comb_room.rs`). |
| 3074 | Initial Delay | 0.10000000149011612 | 200.0 | 9.5 | no | 0.1 ms to 200.0 ms | Yamaha R3 Plate | no | no | Yamaha R3 Plate Initial Delay: the time before the reverb (`dsp/src/comb_room.rs`). |
| 3075 | HPF Cutoff | 20.0 | 8000.0 | 50.0 | no | 20 Hz to 8000 Hz | Yamaha R3 Plate | no | no | Yamaha R3 Plate HPF Cutoff: the high-pass filter's corner (`dsp/src/comb_room.rs`). |
| 3076 | LPF Cutoff | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Yamaha R3 Plate | no | no | Yamaha R3 Plate LPF Cutoff: the low-pass filter's corner (`dsp/src/comb_room.rs`). |
| 3077 | Reverb Delay | 0.10000000149011612 | 200.0 | 3.200000047683716 | no | 0.1 ms to 200.0 ms | Yamaha R3 Plate | no | no | Yamaha R3 Plate Reverb Delay: how long after the early reflections the late part starts (`dsp/src/comb_room.rs`). |
| 3078 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Yamaha R3 Plate | no | no | Yamaha R3 Plate Density: how many all-passes thicken the echoes (`dsp/src/comb_room.rs`). |
| 3079 | ER/Rev Balance | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha R3 Plate | no | no | Yamaha R3 Plate ER/Rev Balance: the early reflections against the late part (`dsp/src/comb_room.rs`). |
| 3080 | High Damp | 0.10000000149011612 | 1.0 | 0.5 | no | 0.1 to 1.0 | Yamaha R3 Plate | no | no | Yamaha R3 Plate High Damp: the highs in each round; lower dies away darker (`dsp/src/comb_room.rs`). |
| 3081 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha R3 Plate | no | no | Yamaha R3 Plate Feedback: how much returns to the input after the Initial Delay, negative inverted (`dsp/src/comb_room.rs`). |
| 3082 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Yamaha R3 Plate | no | no | Yamaha R3 Plate Mix: the balance of the dry signal and the reverb (`dsp/src/comb_room.rs`). |
| 3328 | Reverb Time | 0.30000001192092896 | 30.0 | 5.5 | no | 0.3 s to 30.0 s | Space Simulator | no | no | Space Simulator Reverb Time: the decay time of the late part (`dsp/src/comb_room.rs`). |
| 3329 | Diffusion | 0.0 | 10.0 | 6.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Space Simulator | no | no | Space Simulator Diffusion: how far the two outputs differ, by delaying echoes on one side (`dsp/src/comb_room.rs`). |
| 3330 | Initial Delay | 0.10000000149011612 | 200.0 | 30.0 | no | 0.1 ms to 200.0 ms | Space Simulator | no | no | Space Simulator Initial Delay: the time before the reverb (`dsp/src/comb_room.rs`). |
| 3331 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Space Simulator | no | no | Space Simulator HPF Cutoff: the high-pass filter's corner (`dsp/src/comb_room.rs`). |
| 3332 | LPF Cutoff | 1000.0 | 20000.0 | 3200.0 | no | 1000 Hz to 20000 Hz | Space Simulator | no | no | Space Simulator LPF Cutoff: the low-pass filter's corner (`dsp/src/comb_room.rs`). |
| 3333 | Reverb Delay | 0.10000000149011612 | 200.0 | 31.600000381469727 | no | 0.1 ms to 200.0 ms | Space Simulator | no | no | Space Simulator Reverb Delay: how long after the early reflections the late part starts (`dsp/src/comb_room.rs`). |
| 3334 | Density | 0.0 | 4.0 | 4.0 | yes | 0, 1, 2, 3, 4 | Space Simulator | no | no | Space Simulator Density: how many all-passes thicken the echoes (`dsp/src/comb_room.rs`). |
| 3335 | ER/Rev Balance | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Space Simulator | no | no | Space Simulator ER/Rev Balance: the early reflections against the late part (`dsp/src/comb_room.rs`). |
| 3336 | High Damp | 0.10000000149011612 | 1.0 | 0.699999988079071 | no | 0.1 to 1.0 | Space Simulator | no | no | Space Simulator High Damp: the highs in each round; lower dies away darker (`dsp/src/comb_room.rs`). |
| 3337 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Space Simulator | no | no | Space Simulator Feedback: how much returns to the input after the Initial Delay, negative inverted (`dsp/src/comb_room.rs`). |
| 3338 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Space Simulator | no | no | Space Simulator Mix: the balance of the dry signal and the reverb (`dsp/src/comb_room.rs`). |
| 3339 | Width | 0.5 | 30.200000762939453 | 9.100000381469727 | no | 0.5 m to 30.2 m | Space Simulator | no | no | Space Simulator Width: the room's width, the length of two of the six combs (`dsp/src/comb_room.rs`). |
| 3340 | Height | 0.5 | 30.200000762939453 | 14.199999809265137 | no | 0.5 m to 30.2 m | Space Simulator | no | no | Space Simulator Height: the room's height (`dsp/src/comb_room.rs`). |
| 3341 | Depth | 0.5 | 30.200000762939453 | 19.399999618530273 | no | 0.5 m to 30.2 m | Space Simulator | no | no | Space Simulator Depth: the room's depth (`dsp/src/comb_room.rs`). |
| 3342 | Wall Vary | 0.0 | 30.0 | 16.0 | yes | 0 to 30 | Space Simulator | no | no | Space Simulator Wall Vary: how far the second comb of each dimension differs from the first (`dsp/src/comb_room.rs`). |
| 3343 | Space Type | 0.0 | 1.0 | 1.0 | yes | Type 0, Type 1 | Space Simulator | no | no | Space Simulator Space Type: the early reflections and the balance of lows; 1 starts sooner and brighter (`dsp/src/comb_room.rs`). |
| 3584 | Pattern | 0.0 | 1.0 | 0.0 | yes | Type A, Type B | Gated Reverb | no | no | Gated Reverb Pattern: one of two sets of echoes (`dsp/src/burst.rs`). |
| 3585 | Room Size | 0.10000000149011612 | 20.0 | 2.5 | no | 0.1 m to 20.0 m | Gated Reverb | no | no | Gated Reverb Room Size: stretches the echoes in time (`dsp/src/burst.rs`). |
| 3586 | Diffusion | 0.0 | 10.0 | 6.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Gated Reverb | no | no | Gated Reverb Diffusion: how far the two outputs differ, by delaying echoes on one side (`dsp/src/burst.rs`). |
| 3587 | Initial Delay | 0.10000000149011612 | 200.0 | 3.200000047683716 | no | 0.1 ms to 200.0 ms | Gated Reverb | no | no | Gated Reverb Initial Delay: the time before the reverb (`dsp/src/burst.rs`). |
| 3588 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Gated Reverb | no | no | Gated Reverb Feedback: how much returns to the input after the last echo, negative inverted (`dsp/src/burst.rs`). |
| 3589 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Gated Reverb | no | no | Gated Reverb HPF Cutoff: the high-pass filter's corner (`dsp/src/burst.rs`). |
| 3590 | LPF Cutoff | 1000.0 | 20000.0 | 3200.0 | no | 1000 Hz to 20000 Hz | Gated Reverb | no | no | Gated Reverb LPF Cutoff: the low-pass filter's corner (`dsp/src/burst.rs`). |
| 3591 | Liveness | 0.0 | 10.0 | 4.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Gated Reverb | no | no | Gated Reverb Liveness: how evenly loud the echoes are (`dsp/src/burst.rs`). |
| 3592 | Density | 0.0 | 3.0 | 3.0 | yes | 0, 1, 2, 3 | Gated Reverb | no | no | Gated Reverb Density: how many all-passes thicken the echoes (`dsp/src/burst.rs`). |
| 3593 | High Damp | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Gated Reverb | no | no | Gated Reverb High Damp: the highs that return (`dsp/src/burst.rs`). |
| 3594 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Gated Reverb | no | no | Gated Reverb Mix: the balance of the dry signal and the reverb (`dsp/src/burst.rs`). |
| 3840 | Pattern | 0.0 | 1.0 | 1.0 | yes | Type A, Type B | Reverse Reverb | no | no | Reverse Reverb Pattern: one of two sets of echoes (`dsp/src/burst.rs`). |
| 3841 | Room Size | 0.10000000149011612 | 20.0 | 3.0999999046325684 | no | 0.1 m to 20.0 m | Reverse Reverb | no | no | Reverse Reverb Room Size: stretches the echoes in time (`dsp/src/burst.rs`). |
| 3842 | Diffusion | 0.0 | 10.0 | 8.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Reverse Reverb | no | no | Reverse Reverb Diffusion: how far the two outputs differ, by delaying echoes on one side (`dsp/src/burst.rs`). |
| 3843 | Initial Delay | 0.10000000149011612 | 200.0 | 4.800000190734863 | no | 0.1 ms to 200.0 ms | Reverse Reverb | no | no | Reverse Reverb Initial Delay: the time before the reverb (`dsp/src/burst.rs`). |
| 3844 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Reverse Reverb | no | no | Reverse Reverb Feedback: how much returns to the input after the last echo, negative inverted (`dsp/src/burst.rs`). |
| 3845 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Reverse Reverb | no | no | Reverse Reverb HPF Cutoff: the high-pass filter's corner (`dsp/src/burst.rs`). |
| 3846 | LPF Cutoff | 1000.0 | 20000.0 | 4500.0 | no | 1000 Hz to 20000 Hz | Reverse Reverb | no | no | Reverse Reverb LPF Cutoff: the low-pass filter's corner (`dsp/src/burst.rs`). |
| 3847 | Liveness | 0.0 | 10.0 | 6.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Reverse Reverb | no | no | Reverse Reverb Liveness: how evenly loud the echoes are (`dsp/src/burst.rs`). |
| 3848 | Density | 0.0 | 3.0 | 3.0 | yes | 0, 1, 2, 3 | Reverse Reverb | no | no | Reverse Reverb Density: how many all-passes thicken the echoes (`dsp/src/burst.rs`). |
| 3849 | High Damp | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Reverse Reverb | no | no | Reverse Reverb High Damp: the highs that return (`dsp/src/burst.rs`). |
| 3850 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Reverse Reverb | no | no | Reverse Reverb Mix: the balance of the dry signal and the reverb (`dsp/src/burst.rs`). |
| 4096 | Shimmer Gain | -60.5 | 0.0 | -10.0 | no | -60.5 dB to 0.0 dB | Shimmer Reverb | no | no | Shimmer Reverb Shimmer Gain: the level of the pitch-shifted signal in the reverb; the least is off (`dsp/src/shimmer.rs`). |
| 4097 | Shimmer Feedback | 0.0 | 0.9900000095367432 | 0.5690000057220459 | no | 0.00 % to 99.00 % | Shimmer Reverb | no | no | Shimmer Reverb Shimmer Feedback: how much of the shifters' output returns to their input (`dsp/src/shimmer.rs`). |
| 4098 | Pitch 1 | -24.0 | 24.0 | 12.0 | yes | -24 to 24 | Shimmer Reverb | no | no | Shimmer Reverb Pitch 1: the first shifter's pitch in semitones (`dsp/src/shimmer.rs`). |
| 4099 | Fine 1 | -100.0 | 100.0 | -9.0 | yes | -100 to 100 | Shimmer Reverb | no | no | Shimmer Reverb Fine 1: its fine tune in cents (`dsp/src/shimmer.rs`). |
| 4100 | Pitch 2 | -24.0 | 24.0 | 12.0 | yes | -24 to 24 | Shimmer Reverb | no | no | Shimmer Reverb Pitch 2: the second shifter's pitch in semitones (`dsp/src/shimmer.rs`). |
| 4101 | Fine 2 | -100.0 | 100.0 | 17.0 | yes | -100 to 100 | Shimmer Reverb | no | no | Shimmer Reverb Fine 2: its fine tune in cents (`dsp/src/shimmer.rs`). |
| 4102 | Pitch Balance | 0.0 | 1.0 | 0.5 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Pitch Balance: the first shifter against the second (`dsp/src/shimmer.rs`). |
| 4103 | Pitch Panning | 0.0 | 1.0 | 0.0 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Pitch Panning: 0 sends the first left and the second right, 100 % the other way (`dsp/src/shimmer.rs`). |
| 4104 | Cross-Feedback | 0.0 | 1.0 | 0.6010000109672546 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Cross-Feedback: how much of the feedback comes from the other shifter (`dsp/src/shimmer.rs`). |
| 4105 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Shimmer Reverb | no | no | Shimmer Reverb Mix: the balance of the dry signal and the reverb (`dsp/src/shimmer.rs`). |
| 4106 | Shimmer LPF | 500.0 | 20000.0 | 7720.0 | no | 500 Hz to 20000 Hz | Shimmer Reverb | no | no | Shimmer Reverb Shimmer LPF: the low-pass on the shifted signal (`dsp/src/shimmer.rs`). |
| 4107 | Shimmer HPF | 20.0 | 2000.0 | 95.0 | no | 20 Hz to 2000 Hz | Shimmer Reverb | no | no | Shimmer Reverb Shimmer HPF: the high-pass on the shifted signal (`dsp/src/shimmer.rs`). |
| 4108 | Delay Offset | 0.0 | 500.0 | 50.5 | no | 0.0 ms to 500.0 ms | Shimmer Reverb | no | no | Shimmer Reverb Delay Offset: delays the shifted signal (`dsp/src/shimmer.rs`). |
| 4109 | Reverb Time | 0.10000000149011612 | 101.0 | 8.399999618530273 | no | 0.1 s to 101.0 s | Shimmer Reverb | no | no | Shimmer Reverb Reverb Time: the decay time; above 100 s it hardly decays (`dsp/src/shimmer.rs`). |
| 4110 | Pre-Delay | 0.10000000149011612 | 500.0 | 32.79999923706055 | no | 0.1 ms to 500.0 ms | Shimmer Reverb | no | no | Shimmer Reverb Pre-Delay: the time before the reverb (`dsp/src/shimmer.rs`). |
| 4111 | Diffusion | 0.0 | 1.0 | 0.9760000109672546 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Diffusion: smears the input over time (`dsp/src/shimmer.rs`). |
| 4112 | Size | 0.0 | 10.0 | 6.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Shimmer Reverb | no | no | Shimmer Reverb Size: sets the delays (`dsp/src/shimmer.rs`). |
| 4113 | Color | 0.0 | 1.0 | 0.628000020980835 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Color: from dark to bright and thin (`dsp/src/shimmer.rs`). |
| 4114 | Mod Depth | 0.0 | 1.0 | 0.3449999988079071 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Mod Depth: how far the delays move (`dsp/src/shimmer.rs`). |
| 4115 | Mod Speed | 0.0 | 1.0 | 0.3009999990463257 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb Mod Speed: how fast they move (`dsp/src/shimmer.rs`). |
| 4116 | AM Depth | 0.0 | 1.0 | 0.0949999988079071 | no | 0.00 % to 100.00 % | Shimmer Reverb | no | no | Shimmer Reverb AM Depth: the depth of the tremolo at the end (`dsp/src/shimmer.rs`). |
| 4117 | AM Frequency | 0.009999999776482582 | 5470.0 | 1.840000033378601 | no | 0.01 Hz to 5470.00 Hz | Shimmer Reverb | no | no | Shimmer Reverb AM Frequency: its rate (`dsp/src/shimmer.rs`). |
| 4118 | AM Waveform | 0.0 | 6.0 | 1.0 | yes | Triangle, Sine, Square, Saw Up, Saw Down, Random, Smooth Random | Shimmer Reverb | no | no | Shimmer Reverb AM Waveform: its wave (`dsp/src/shimmer.rs`). |
| 4119 | AM Phase | 0.0 | 1.0 | 1.0 | yes | 0, 180 | Shimmer Reverb | no | no | Shimmer Reverb AM Phase: 180 inverts it on the right (`dsp/src/shimmer.rs`). |
| 4352 | Damper | 0.0 | 127.0 | 0.0 | no | 0 to 127 | Damper Resonance | no | no | Damper Resonance Damper: how far the piano's dampers are lifted; more lets the strings ring longer and louder. The plugin takes no MIDI, so a host sends the sustain pedal here (`dsp/src/damper.rs`). |
| 4353 | Mix | -63.0 | 63.0 | -33.0 | yes | D63>W to D<W63 | Damper Resonance | no | no | Damper Resonance Mix: the balance of the dry signal and the resonance (`dsp/src/damper.rs`). |
| 4608 | Pattern | 0.0 | 5.0 | 1.0 | yes | Small Hall, Large Hall, Random, Reverse, Plate, Spring | Early Reflection | no | no | Early Reflection Pattern: which of six sets of echoes plays. |
| 4609 | Room Size | 0.10000000149011612 | 20.0 | 5.599999904632568 | no | 0.1 m to 20.0 m | Early Reflection | no | no | Early Reflection Room Size: stretches the echoes in time. |
| 4610 | Diffusion | 0.0 | 10.0 | 5.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Early Reflection | no | no | Early Reflection Diffusion: how far the two outputs differ, by delaying echoes on one side. |
| 4611 | Initial Delay | 0.10000000149011612 | 200.0 | 25.299999237060547 | no | 0.1 ms to 200.0 ms | Early Reflection | no | no | Early Reflection Initial Delay: the time before the echoes. |
| 4612 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Early Reflection | no | no | Early Reflection Feedback: how much returns to the input after the last echo, negative inverted. |
| 4613 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Early Reflection | no | no | Early Reflection HPF Cutoff: the high-pass filter's corner. |
| 4614 | LPF Cutoff | 1000.0 | 20000.0 | 8000.0 | no | 1000 Hz to 20000 Hz | Early Reflection | no | no | Early Reflection LPF Cutoff: the low-pass filter's corner. |
| 4615 | Liveness | 0.0 | 10.0 | 1.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Early Reflection | no | no | Early Reflection Liveness: how evenly loud the echoes are. |
| 4616 | Density | 0.0 | 3.0 | 3.0 | yes | 0, 1, 2, 3 | Early Reflection | no | no | Early Reflection Density: how many all-passes thicken the echoes. |
| 4617 | High Damp | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Early Reflection | no | no | Early Reflection High Damp: the highs that return. |
| 4618 | Mix | -63.0 | 63.0 | -30.0 | yes | D63>W to D<W63 | Early Reflection | no | no | Early Reflection Mix: the balance of the dry signal and the echoes. |

## Oscairn FX Delay (`org.oscairn.effects.delay`)

The delay has six modes (Mode 1-6) and lists every mode's parameters, as the C++ build does; the port
implements all six modes. Ids are `mode << 8 | index`
(the Mode parameter itself is id 1). Set 7, Analog Delay, belongs to a Type that has no Mode.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 6.0 | 1.0 | yes | Yamaha Tempo Cross Delay, Yamaha Cross Delay, Yamaha Tempo Delay Stereo, Yamaha Delay LR, Yamaha Delay LCR, Yamaha Tempo Delay Mono | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type and model: 1 Yamaha Tempo Cross Delay (Cross Delay), 2 Yamaha Cross Delay (Cross Delay), 3 Yamaha Tempo Delay Stereo (Stereo Delay), 4 Yamaha Delay LR (Stereo Delay), 5 Yamaha Delay LCR (LCR Delay), 6 Yamaha Tempo Delay Mono (Mono Delay). |
| 2 | Type | 0.0 | 7.0 | 0.0 | yes | Cross Delay, Stereo Delay, LCR Delay, Mono Delay, Analog Delay, Control Delay, Beat Repeat, Vinyl Break | none | no | no | Effect type (`fits` filter target for delay models): 0 Cross Delay, 1 Stereo Delay, 2 LCR Delay, 3 Mono Delay, 4 Analog Delay, 5 Control Delay, 6 Beat Repeat, 7 Vinyl Break. |
| 256 | Time L>R | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Time L>R: the left-to-right line's length, one of 20 note values (`NOTE_BEATS`, `dsp/src/cross.rs`). |
| 257 | Time R>L | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Time R>L: the right-to-left line's length, one of 20 note values (`NOTE_BEATS`). |
| 258 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Feedback: the feedback gain per crossing, v x 516 / 32768 (`feedback_gain`). |
| 259 | Input | 0.0 | 4.0 | 0.0 | yes | L, R, L&R, L Mode 2, R Mode 2 | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Input: which input feeds the lines: L, R, L&R, L Mode 2 or R Mode 2 (`IN_L`..`IN_R_MODE2`). |
| 260 | High Damping | 0.10000000149011612 | 1.0 | 0.5 | no | 0.1 to 1.0 | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's High Damping: the two-tap damping in the feedback paths (`damping_coefficient`). |
| 261 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Lag: the lag added to both lines, in milliseconds (value text). |
| 262 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Mix: the dry/wet balance, 127 labels from D63>W to D<W63 (`CrossMode::balance`). |
| 263 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Low Shelf Frequency: the output EQ's low shelf frequency (`OutputEq::set`). |
| 264 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's Low Shelf Gain: the output EQ's low shelf gain (`OutputEq::set`). |
| 265 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's High Shelf Frequency: the output EQ's high shelf frequency (`OutputEq::set`). |
| 266 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Cross Delay | no | no | Yamaha Tempo Cross Delay's High Shelf Gain: the output EQ's high shelf gain (`OutputEq::set`). |
| 512 | Time L>R | 0.10000000149011612 | 1638.300048828125 | 250.0 | no | 0.1 ms to 1638.3 ms | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Time L>R control, processed by the Rust port (`dsp/src/cross.rs`). |
| 513 | Time R>L | 0.10000000149011612 | 1638.300048828125 | 250.0 | no | 0.1 ms to 1638.3 ms | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Time R>L control, processed by the Rust port (`dsp/src/cross.rs`). |
| 514 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Feedback control, processed by the Rust port (`dsp/src/cross.rs`). |
| 515 | Input | 0.0 | 4.0 | 0.0 | yes | L, R, L&R, L Mode 2, R Mode 2 | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Input control, processed by the Rust port (`dsp/src/cross.rs`). |
| 516 | High Damping | 0.10000000149011612 | 1.0 | 0.5 | no | 0.1 to 1.0 | Yamaha Cross Delay | no | no | Yamaha Cross Delay's High Damping control, processed by the Rust port (`dsp/src/cross.rs`). |
| 517 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Mix control, processed by the Rust port (`dsp/src/cross.rs`). |
| 518 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Low Shelf Frequency control, processed by the Rust port (`dsp/src/cross.rs`). |
| 519 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Cross Delay | no | no | Yamaha Cross Delay's Low Shelf Gain control, processed by the Rust port (`dsp/src/cross.rs`). |
| 520 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Cross Delay | no | no | Yamaha Cross Delay's High Shelf Frequency control, processed by the Rust port (`dsp/src/cross.rs`). |
| 521 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Cross Delay | no | no | Yamaha Cross Delay's High Shelf Gain control, processed by the Rust port (`dsp/src/cross.rs`). |
| 768 | Delay Time | 0.0 | 19.0 | 9.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Delay Time control, processed by the Rust port (`dsp/src/cross.rs`). |
| 769 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Feedback control, processed by the Rust port (`dsp/src/cross.rs`). |
| 770 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's High Damping control, processed by the Rust port (`dsp/src/cross.rs`). |
| 771 | L/R Diffusion | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's L/R Diffusion control, processed by the Rust port (`dsp/src/cross.rs`). |
| 772 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Lag control, processed by the Rust port (`dsp/src/cross.rs`). |
| 773 | Mix | -63.0 | 63.0 | -52.0 | yes | D63>W to D<W63 | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Mix control, processed by the Rust port (`dsp/src/cross.rs`). |
| 774 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Low Shelf Frequency control, processed by the Rust port (`dsp/src/cross.rs`). |
| 775 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's Low Shelf Gain control, processed by the Rust port (`dsp/src/cross.rs`). |
| 776 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's High Shelf Frequency control, processed by the Rust port (`dsp/src/cross.rs`). |
| 777 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Delay Stereo | no | no | Yamaha Tempo Delay Stereo's High Shelf Gain control, processed by the Rust port (`dsp/src/cross.rs`). |
| 1024 | Time L | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LR | no | no | Yamaha Delay LR's Time L control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1025 | Time R | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LR | no | no | Yamaha Delay LR's Time R control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1026 | Feedback Time 1 | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LR | no | no | Yamaha Delay LR's Feedback Time 1 control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1027 | Feedback Time 2 | 0.10000000149011612 | 1638.300048828125 | 400.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LR | no | no | Yamaha Delay LR's Feedback Time 2 control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1028 | Feedback | -63.0 | 63.0 | 18.0 | yes | -63 to 63 | Yamaha Delay LR | no | no | Yamaha Delay LR's Feedback control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1029 | High Damping | 0.10000000149011612 | 1.0 | 0.30000001192092896 | no | 0.1 to 1.0 | Yamaha Delay LR | no | no | Yamaha Delay LR's High Damping control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1030 | Mix | -63.0 | 63.0 | -22.0 | yes | D63>W to D<W63 | Yamaha Delay LR | no | no | Yamaha Delay LR's Mix control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1031 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Delay LR | no | no | Yamaha Delay LR's Low Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1032 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Delay LR | no | no | Yamaha Delay LR's Low Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1033 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Delay LR | no | no | Yamaha Delay LR's High Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1034 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Delay LR | no | no | Yamaha Delay LR's High Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1280 | Time L | 0.10000000149011612 | 1638.300048828125 | 333.29998779296875 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Time L control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1281 | Time R | 0.10000000149011612 | 1638.300048828125 | 166.6999969482422 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Time R control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1282 | Time C | 0.10000000149011612 | 1638.300048828125 | 500.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Time C control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1283 | Feedback Time | 0.10000000149011612 | 1638.300048828125 | 500.0 | no | 0.1 ms to 1638.3 ms | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Feedback Time control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1284 | Feedback | -63.0 | 63.0 | 10.0 | yes | -63 to 63 | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Feedback control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1285 | Level C | 0.0 | 127.0 | 100.0 | yes | 0 to 127 | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Level C control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1286 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Yamaha Delay LCR | no | no | Yamaha Delay LCR's High Damping control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1287 | Mix | -63.0 | 63.0 | -32.0 | yes | D63>W to D<W63 | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Mix control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1288 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Low Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1289 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Delay LCR | no | no | Yamaha Delay LCR's Low Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1290 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Delay LCR | no | no | Yamaha Delay LCR's High Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1291 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Delay LCR | no | no | Yamaha Delay LCR's High Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1536 | Delay Time | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Delay Time control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1537 | Feedback | -63.0 | 63.0 | 16.0 | yes | -63 to 63 | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Feedback control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1538 | High Damping | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's High Damping control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1539 | L/R Diffusion | -63.0 | 63.0 | 8.0 | no | -63 ms to 63 ms | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's L/R Diffusion control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1540 | Lag | -63.0 | 63.0 | 0.0 | no | -63 ms to 63 ms | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Lag control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1541 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Mix control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1542 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Low Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1543 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's Low Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1544 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's High Shelf Frequency control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1545 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Delay Mono | no | no | Yamaha Tempo Delay Mono's High Shelf Gain control, processed by the Rust port (`dsp/src/delays.rs`). |
| 1792 | Delay Time | 25.0 | 1000.0 | 200.0 | no | 25.0 ms to 1000.0 ms | Analog Delay | no | no | Analog Delay Delay Time: the time between repeats; a change glides, bending the pitch. Retro ends at 800 ms and Modern starts at 50 ms. |
| 1793 | Feedback | 0.0 | 127.0 | 70.0 | yes | 0 to 127 | Analog Delay | no | no | Analog Delay Feedback: how much of each repeat feeds the next, with the square of the value. At 127 the Yamaha models can sustain on their own; the Oscairn model always dies away. |
| 1794 | Input Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Analog Delay | no | no | Analog Delay Input Level: the level into the delay line, with the square of the value. |
| 1795 | Voicing | 0.0 | 4.0 | 0.0 | yes | Mellow, Dub, Narrow, Soft, Dark | Analog Delay | no | no | Analog Delay Voicing: the filters every repeat passes; each model has its own five, and the Yamaha models' colour the dry signal too. |
| 1796 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Analog Delay | no | no | Analog Delay Mix: the balance of the dry signal and the repeats, equal-power (`tempo_balance`). |
| 2048 | Delay Time | 0.10000000149011612 | 1486.0 | 300.0 | no | 0.1 ms to 1486.0 ms | Control Delay | no | no | Control Delay Delay Time: the time between repeats; a change glides, bending the pitch. |
| 2049 | Transition Rate | 1.0 | 48.0 | 20.0 | yes | 1 to 48 | Control Delay | no | no | Control Delay Transition Rate: how slowly the time glides to a new value. |
| 2050 | Feedback | -63.0 | 63.0 | 20.0 | yes | -63 to 63 | Control Delay | no | no | Control Delay Feedback: how much of each repeat goes back in. |
| 2051 | High Damp | 0.10000000149011612 | 1.0 | 1.0 | no | 0.1 to 1.0 | Control Delay | no | no | Control Delay High Damp: how much treble each repeat keeps. |
| 2052 | Mix | -63.0 | 63.0 | 0.0 | yes | D63>W to D<W63 | Control Delay | no | no | Control Delay Mix: the balance of the dry signal and the repeats, equal-power. |
| 2053 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Control Delay | no | no | Control Delay Low Shelf Frequency: the low shelf's frequency. |
| 2054 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Control Delay | no | no | Control Delay Low Shelf Gain: the low shelf's gain. |
| 2055 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Control Delay | no | no | Control Delay High Shelf Frequency: the high shelf's frequency. |
| 2056 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Control Delay | no | no | Control Delay High Shelf Gain: the high shelf's gain. |
| 2304 | Repeat | 0.0 | 1.0 | 1.0 | yes | Off, On | Beat Repeat | no | no | Beat Repeat Repeat: starts a cycle of repeats; off is the live sound. |
| 2305 | Length | 0.0 | 127.0 | 84.0 | yes | 1/256.00 to 1/1.00 | Beat Repeat | no | no | Beat Repeat Length: how long each repeat is, as a part of a beat. |
| 2306 | Length Change Quantize | 0.0 | 4.0 | 4.0 | yes | 1 Beat, 1/2 Beat, 1/4 Beat, 1/8 Beat, Off | Beat Repeat | no | no | Beat Repeat Length Change Quantize: the grid a change of Length waits for. |
| 2307 | Gate Time | 0.0 | 100.0 | 100.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Gate Time: how much of each repeat is heard, in percent. |
| 2308 | Attack Time | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Attack Time: how long each repeat fades in, in percent of it. |
| 2309 | Release Time | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Release Time: how long each repeat fades out after its Gate Time, in percent of it. |
| 2310 | Play Speed | -1.0 | 1.0 | 1.0 | no | -1.00 to 1.00 | Beat Repeat | no | no | Beat Repeat Play Speed: the speed of the repeats; negative values play backwards. |
| 2311 | Pitch Sweep | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Beat Repeat | no | no | Beat Repeat Pitch Sweep: how much faster (or slower) each repeat plays than the one before. |
| 2312 | Time Sweep | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Beat Repeat | no | no | Beat Repeat Time Sweep: how much shorter (or longer) each repeat is than the one before. |
| 2313 | Random | 0.0 | 1.0 | 0.0 | yes | Off, On | Beat Repeat | no | no | Beat Repeat Random: each repeat starts at a random place of the last half beat. |
| 2314 | Freeze | 0.0 | 1.0 | 0.0 | yes | Off, On | Beat Repeat | no | no | Beat Repeat Freeze: keeps repeating the same sound from the next cycle on. |
| 2315 | Retrigger Cycle | 0.0 | 2.0 | 0.0 | yes | 1 Beat, 1/2 Beat, 1/4 Beat | Beat Repeat | no | no | Beat Repeat Retrigger Cycle: how often new sound is taken in. |
| 2316 | Retrigger Quantize | 0.0 | 1.0 | 0.0 | yes | Off, On | Beat Repeat | no | no | Beat Repeat Retrigger Quantize: Repeat's switch waits for the beat (counted from the reset). |
| 2317 | Retrigger Gate Time | 0.0 | 100.0 | 100.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Retrigger Gate Time: how much of each cycle is heard, in percent. |
| 2318 | Retrigger Attack Time | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Retrigger Attack Time: how long each cycle fades in, in percent of it. |
| 2319 | Retrigger Release Time | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Beat Repeat | no | no | Beat Repeat Retrigger Release Time: how long each cycle fades out after its gate, in percent of it. |
| 2320 | Filter Type | 0.0 | 2.0 | 0.0 | yes | Thru, LPF, HPF | Beat Repeat | no | no | Beat Repeat Filter Type: the filter over the repeats. |
| 2321 | Cutoff Frequency | 14.100000381469727 | 21100.0 | 1000.0 | no | 14.1 Hz to 21100.0 Hz | Beat Repeat | no | no | Beat Repeat Cutoff Frequency: the filter's corner. |
| 2322 | Resonance | 0.0 | 12.699999809265137 | 0.0 | no | 0.0 to 12.7 | Beat Repeat | no | no | Beat Repeat Resonance: the peak at the filter's corner. |
| 2323 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Beat Repeat | no | no | Beat Repeat Mix: the balance of the dry signal and the repeats, linear. |
| 2324 | Output Level | -19.5 | 12.0 | 0.0 | no | -19.5 dB to 12.0 dB | Beat Repeat | no | no | Beat Repeat Output Level: the level of the whole mix while Repeat is on. |
| 2560 | Break | 0.0 | 1.0 | 0.0 | yes | Off, On | Vinyl Break | no | no | Vinyl Break Break: slows the sound down to a stop; off is the live sound. |
| 2561 | Speed | 0.0 | 4.0 | 1.0 | yes | Fast, Middle, Slow, Vinyl Stop, Power Off | Vinyl Break | no | no | Vinyl Break Speed: which of five stops, from quick to long; it counts from the next break. |
| 2562 | Speed Adjust | -30.0 | 30.0 | 0.0 | no | -30.0 % to 30.0 % | Vinyl Break | no | no | Vinyl Break Speed Adjust: how much quicker the stop is; it counts from the next break. |
| 2563 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Vinyl Break | no | no | Vinyl Break Mix: the balance of the dry signal and the slowed sound while Break is on, linear. |
| 2564 | Output Level | -19.5 | 12.0 | 0.0 | no | -19.5 dB to 12.0 dB | Vinyl Break | no | no | Vinyl Break Output Level: the level of the whole mix while Break is on. |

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
| 1 | Model | 0.0 | 255.0 | 0.0 | yes | 0 to 255 | Model | no | yes | The fixed voicing ([Models](models.md)). Chosen through the host's item picker (`oscairn.item-choice/draft-1`, picker `"model"`, type `org.oscairn.effects.rotary-model`); hidden parameter kept for state compatibility. Loading one sets ids 5-13 to its values and reports them as their defaults. |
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

Four equalizer modes (Mode 1-4), all ported. All four design at 44.1 kHz and run a rate-matched cascade at other rates. Ids are `mode << 8 | index` (Mode is id 1). Sets 6 to 15 belong to the Types that have no Mode, Control Filter to Presence.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 4.0 | 1.0 | yes | Yamaha VCM EQ 501, Two-band EQ, Three-band EQ, Master EQ | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type (Parametric EQ) and model: 1 Yamaha VCM EQ 501, 2 Two-band EQ, 3 Three-band EQ, 4 Master EQ. |
| 2 | Type | 0.0 | 10.0 | 0.0 | yes | Parametric EQ, Control Filter, Mini Filter, Auto Wah, Touch Wah, Pedal Wah, Dynamic Filter, Talking Modulator, Isolator, Stereo Optimizer, Presence | none | no | no | Effect type (`fits` filter target for EQ models): 0 Parametric EQ, 1 Control Filter, 2 Mini Filter, 3 Auto Wah, 4 Touch Wah, 5 Pedal Wah, 6 Dynamic Filter, 7 Talking Modulator, 8 Isolator, 9 Stereo Optimizer, 10 Presence. |
| 256 | Low Shelf Frequency | 20.0 | 2000.0 | 100.0 | no | 20.0 Hz to 2000.0 Hz | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Low Shelf Frequency control. |
| 257 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Low Shelf Gain control. |
| 258 | Band 2 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 2 Q control. |
| 259 | Band 2 Frequency | 20.0 | 20000.0 | 400.0 | no | 20.0 Hz to 20000.0 Hz | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 2 Frequency control. |
| 260 | Band 2 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 2 Gain control. |
| 261 | Band 3 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 3 Q control. |
| 262 | Band 3 Frequency | 20.0 | 20000.0 | 1000.0 | no | 20.0 Hz to 20000.0 Hz | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 3 Frequency control. |
| 263 | Band 3 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 3 Gain control. |
| 264 | Band 4 Q | 0.5 | 16.0 | 0.699999988079071 | no | 0.50 to 16.00 | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 4 Q control. |
| 265 | Band 4 Frequency | 20.0 | 20000.0 | 4000.0 | no | 20.0 Hz to 20000.0 Hz | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 4 Frequency control. |
| 266 | Band 4 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Band 4 Gain control. |
| 267 | High Shelf Frequency | 500.0 | 20000.0 | 8000.0 | no | 500.0 Hz to 20000.0 Hz | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 High Shelf Frequency control. |
| 268 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 High Shelf Gain control. |
| 269 | Output Level | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha VCM EQ 501 | no | no | Yamaha VCM EQ 501 Output Level control. |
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
| 1280 | Band 1 Enabled | 0.0 | 1.0 | 1.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 1 enable switch. |
| 1281 | Band 1 Type | 0.0 | 4.0 | 0.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 1 filter type. |
| 1282 | Band 1 Frequency | 20.0 | 20000.0 | 100.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 1 center/corner frequency. |
| 1283 | Band 1 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 1 gain. |
| 1284 | Band 1 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 1 Q factor. |
| 1285 | Band 2 Enabled | 0.0 | 1.0 | 1.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 2 enable switch. |
| 1286 | Band 2 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 2 filter type. |
| 1287 | Band 2 Frequency | 20.0 | 20000.0 | 1000.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 2 center/corner frequency. |
| 1288 | Band 2 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 2 gain. |
| 1289 | Band 2 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 2 Q factor. |
| 1290 | Band 3 Enabled | 0.0 | 1.0 | 1.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 3 enable switch. |
| 1291 | Band 3 Type | 0.0 | 4.0 | 2.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 3 filter type. |
| 1292 | Band 3 Frequency | 20.0 | 20000.0 | 8000.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 3 center/corner frequency. |
| 1293 | Band 3 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 3 gain. |
| 1294 | Band 3 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 3 Q factor. |
| 1295 | Band 4 Enabled | 0.0 | 1.0 | 0.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 4 enable switch. |
| 1296 | Band 4 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 4 filter type. |
| 1297 | Band 4 Frequency | 20.0 | 20000.0 | 250.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 4 center/corner frequency. |
| 1298 | Band 4 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 4 gain. |
| 1299 | Band 4 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 4 Q factor. |
| 1300 | Band 5 Enabled | 0.0 | 1.0 | 0.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 5 enable switch. |
| 1301 | Band 5 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 5 filter type. |
| 1302 | Band 5 Frequency | 20.0 | 20000.0 | 500.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 5 center/corner frequency. |
| 1303 | Band 5 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 5 gain. |
| 1304 | Band 5 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 5 Q factor. |
| 1305 | Band 6 Enabled | 0.0 | 1.0 | 0.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 6 enable switch. |
| 1306 | Band 6 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 6 filter type. |
| 1307 | Band 6 Frequency | 20.0 | 20000.0 | 2000.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 6 center/corner frequency. |
| 1308 | Band 6 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 6 gain. |
| 1309 | Band 6 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 6 Q factor. |
| 1310 | Band 7 Enabled | 0.0 | 1.0 | 0.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 7 enable switch. |
| 1311 | Band 7 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 7 filter type. |
| 1312 | Band 7 Frequency | 20.0 | 20000.0 | 4000.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 7 center/corner frequency. |
| 1313 | Band 7 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 7 gain. |
| 1314 | Band 7 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 7 Q factor. |
| 1315 | Band 8 Enabled | 0.0 | 1.0 | 0.0 | yes | Off, On | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 8 enable switch. |
| 1316 | Band 8 Type | 0.0 | 4.0 | 1.0 | yes | Low Shelf, Peak, High Shelf, Low-pass 6 dB, High-pass 6 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 8 filter type. |
| 1317 | Band 8 Frequency | 20.0 | 20000.0 | 12000.0 | no | 20.0 Hz to 20000.0 Hz | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 8 center/corner frequency. |
| 1318 | Band 8 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 8 gain. |
| 1319 | Band 8 Q | 0.1 | 12.0 | 0.7 | no | 0.10 to 12.00 | Parametric EQ | no | no | Built-in Oscairn Parametric EQ Band 8 Q factor. |
| 1320 | Output Level | -24.0 | 24.0 | 0.0 | no | -24.0 dB to 24.0 dB | Parametric EQ | no | no | Built-in Oscairn Parametric EQ output trim gain. |
| 1536 | Filter Type | 0.0 | 4.0 | 0.0 | yes | Low-pass 12 dB, Low-pass 18 dB, Low-pass 24 dB, High-pass, Band-pass | Control Filter | no | no | Control Filter Filter Type: what passes, and how steeply the low-passes fall. |
| 1537 | Cutoff | 0.0 | 127.0 | 81.0 | yes | 0 to 127 | Control Filter | no | no | Control Filter Cutoff: the filter's frequency. |
| 1538 | Resonance | 0.0 | 127.0 | 58.0 | yes | 0 to 127 | Control Filter | no | no | Control Filter Resonance: the peak at the cutoff. |
| 1539 | Output Level | -12.0 | 12.0 | 0.0 | no | -12 dB to 12 dB | Control Filter | no | no | Control Filter Output Level: the filtered sound's level. |
| 1540 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Control Filter | no | no | Control Filter Mix: dry (-63) to filtered (63). |
| 1792 | Cutoff | 0.0 | 100.0 | 58.0 | no | 0.00 to 100.00 | Mini Filter | no | no | Mini Filter Cutoff: the filter's frequency, three decades from end to end. |
| 1793 | Resonance | 0.0 | 1.0 | 0.3 | no | 0.000 to 1.000 | Mini Filter | no | no | Mini Filter Resonance: the peak at the cutoff; near the top the filter sings by itself. |
| 1794 | Filter Type | 0.0 | 1.0 | 0.0 | yes | Low-pass, High-pass | Mini Filter | no | no | Mini Filter Filter Type: what passes. |
| 1795 | Texture | 0.0 | 2.0 | 0.0 | yes | Retro, Standard, Modern | Mini Filter | no | no | Mini Filter Texture: how the filter's stages bend a loud sound, and how it is tuned. |
| 1796 | Input Level | -36.0 | 24.0 | 0.0 | no | -36.0 dB to 24.0 dB | Mini Filter | no | no | Mini Filter Input Level: the level into the filter, which saturates when driven. |
| 1797 | Output Level | -40.0 | 20.0 | 0.0 | no | -40.0 dB to 20.0 dB | Mini Filter | no | no | Mini Filter Output Level: the filtered sound's level. |
| 1798 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Mini Filter | no | no | Mini Filter Mix: dry (-63) to filtered (63). |
| 2048 | Speed | 0.1 | 20.0 | 1.1 | no | 0.10 Hz to 20.00 Hz | Auto Wah | no | no | Auto Wah Speed: the sweep's speed. |
| 2049 | Lower Range | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Auto Wah | no | no | Auto Wah Lower Range: the filter's position when the sweep is at its lowest. |
| 2050 | Upper Range | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Auto Wah | no | no | Auto Wah Upper Range: the filter's position when the sweep is at its highest. |
| 2051 | Resonance Offset | -12.0 | 12.0 | 0.0 | no | -12.0 to 12.0 | Auto Wah | no | no | Auto Wah Resonance Offset: how much sharper (above 0) or duller (below 0) the peak is than the pedal's own. |
| 2052 | Wave | 0.0 | 1.0 | 0.0 | yes | Sine, Trapezoid | Auto Wah | no | no | Auto Wah Wave: the sweep's shape. |
| 2053 | Voicing | 0.0 | 3.0 | 1.0 | yes | High, Mid, Low, Bass | Auto Wah | no | no | Auto Wah Voicing: which circuit filters: the last is for bass. |
| 2054 | Overdrive | 0.0 | 40.0 | 0.0 | no | 0.0 dB to 40.0 dB | Auto Wah | no | no | Auto Wah Overdrive: gain into the soft clipping before the filter. |
| 2055 | Output Level | -20.0 | 10.0 | 0.0 | no | -20.0 dB to 10.0 dB | Auto Wah | no | no | Auto Wah Output Level: the level after the filter. |
| 2304 | Sensitivity | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Touch Wah | no | no | Touch Wah Sensitivity: how far a loud sound moves the pedal. |
| 2305 | Lower Range | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Touch Wah | no | no | Touch Wah Lower Range: the filter's position when the sweep is at its lowest. |
| 2306 | Upper Range | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Touch Wah | no | no | Touch Wah Upper Range: the filter's position when the sweep is at its highest. |
| 2307 | Resonance Offset | -12.0 | 12.0 | 0.0 | no | -12.0 to 12.0 | Touch Wah | no | no | Touch Wah Resonance Offset: how much sharper (above 0) or duller (below 0) the peak is than the pedal's own. |
| 2308 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Touch Wah | no | no | Touch Wah Direction: Down turns the sweep over. |
| 2309 | Voicing | 0.0 | 3.0 | 1.0 | yes | High, Mid, Low, Bass | Touch Wah | no | no | Touch Wah Voicing: which circuit filters: the last is for bass. |
| 2310 | Overdrive | 0.0 | 40.0 | 0.0 | no | 0.0 dB to 40.0 dB | Touch Wah | no | no | Touch Wah Overdrive: gain into the soft clipping before the filter. |
| 2311 | Output Level | -20.0 | 10.0 | 0.0 | no | -20.0 dB to 10.0 dB | Touch Wah | no | no | Touch Wah Output Level: the level after the filter. |
| 2312 | Attack Offset | -5.0 | 5.0 | 0.0 | yes | -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5 | Touch Wah | no | no | Touch Wah Attack Offset: how fast the pedal follows a rising sound. |
| 2560 | Pedal | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Pedal Wah | no | no | Pedal Wah Pedal: the pedal's position. |
| 2561 | Lower Range | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Pedal Wah | no | no | Pedal Wah Lower Range: the filter's position when the sweep is at its lowest. |
| 2562 | Upper Range | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Pedal Wah | no | no | Pedal Wah Upper Range: the filter's position when the sweep is at its highest. |
| 2563 | Resonance Offset | -12.0 | 12.0 | 0.0 | no | -12.0 to 12.0 | Pedal Wah | no | no | Pedal Wah Resonance Offset: how much sharper (above 0) or duller (below 0) the peak is than the pedal's own. |
| 2564 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Pedal Wah | no | no | Pedal Wah Direction: Down turns the sweep over. |
| 2565 | Voicing | 0.0 | 3.0 | 1.0 | yes | High, Mid, Low, Bass | Pedal Wah | no | no | Pedal Wah Voicing: which circuit filters: the last is for bass. |
| 2566 | Overdrive | 0.0 | 40.0 | 0.0 | no | 0.0 dB to 40.0 dB | Pedal Wah | no | no | Pedal Wah Overdrive: gain into the soft clipping before the filter. |
| 2567 | Output Level | -20.0 | 10.0 | 0.0 | no | -20.0 dB to 10.0 dB | Pedal Wah | no | no | Pedal Wah Output Level: the level after the filter. |
| 2816 | Filter Type | 0.0 | 5.0 | 0.0 | yes | Low-pass 12 dB, Low-pass 18 dB, Low-pass 24 dB, High-pass, Band-pass, Band-stop | Dynamic Filter | no | no | Dynamic Filter Filter Type: what passes, and how steeply the low-passes fall. |
| 2817 | Sensitivity | 0.0 | 127.0 | 75.0 | yes | 0 to 127 | Dynamic Filter | no | no | Dynamic Filter Sensitivity: how far a loud sound moves the filter. |
| 2818 | Level Offset | 0.0 | 127.0 | 20.0 | yes | 0 to 127 | Dynamic Filter | no | no | Dynamic Filter Level Offset: the filter's position in silence. |
| 2819 | Resonance | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Dynamic Filter | no | no | Dynamic Filter Resonance: the peak at the cutoff. |
| 2820 | Attack | 0.3 | 227.0 | 0.3 | no | 0.3 ms to 227.0 ms | Dynamic Filter | no | no | Dynamic Filter Attack: how fast the filter follows a rising sound. |
| 2821 | Release | 2.6 | 2171.0 | 282.0 | no | 2.6 ms to 2171.0 ms | Dynamic Filter | no | no | Dynamic Filter Release: how fast it comes back. |
| 2822 | Release Curve | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Filter | no | no | Dynamic Filter Release Curve: how much the release gathers speed. |
| 2823 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Dynamic Filter | no | no | Dynamic Filter Direction: Down turns the sweep over. |
| 2824 | Threshold | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Filter | no | no | Dynamic Filter Threshold: the level below which nothing moves. |
| 2825 | EQ Low Freq | 32.0 | 2000.0 | 250.0 | no | 32.0 Hz to 2000.0 Hz | Dynamic Filter | no | no | Dynamic Filter EQ Low Freq: the low shelf's frequency, before the detector and the filter. |
| 2826 | EQ Low Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Filter | no | no | Dynamic Filter EQ Low Gain: the low shelf's gain. |
| 2827 | EQ High Freq | 500.0 | 16000.0 | 5000.0 | no | 500.0 Hz to 16000.0 Hz | Dynamic Filter | no | no | Dynamic Filter EQ High Freq: the high shelf's frequency, before the detector and the filter. |
| 2828 | EQ High Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Filter | no | no | Dynamic Filter EQ High Gain: the high shelf's gain. |
| 2829 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Dynamic Filter | no | no | Dynamic Filter Mix: dry (-63) to filtered (63). |
| 3072 | Vowel | 0.0 | 4.0 | 0.0 | yes | A, I, U, E, O | Talking Modulator | no | no | Talking Modulator Vowel: the vowel the sound speaks. |
| 3073 | Move Speed | 1.0 | 62.0 | 42.0 | yes | 1 to 62 | Talking Modulator | no | no | Talking Modulator Move Speed: how long one vowel takes to turn into the next: the larger, the slower. |
| 3074 | Drive | 0.0 | 127.0 | 36.0 | yes | 0 to 127 | Talking Modulator | no | no | Talking Modulator Drive: how much the highs are brought up before the vowel. |
| 3075 | Output Level | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Talking Modulator | no | no | Talking Modulator Output Level: the level after it. |
| 3328 | Low Level | -64.0 | 63.0 | 0.0 | yes | -64 to 63 | Isolator | no | no | Isolator Low Level: the low band's gain: silent at -64, unity at 0. |
| 3329 | Mid Level | -64.0 | 63.0 | 0.0 | yes | -64 to 63 | Isolator | no | no | Isolator Mid Level: the mid band's gain: silent at -64, unity at 0. |
| 3330 | High Level | -64.0 | 63.0 | 0.0 | yes | -64 to 63 | Isolator | no | no | Isolator High Level: the high band's gain: silent at -64, unity at 0. |
| 3331 | Low Mute | 0.0 | 1.0 | 0.0 | yes | Off, On | Isolator | no | no | Isolator Low Mute: silences the low band. |
| 3332 | Mid Mute | 0.0 | 1.0 | 0.0 | yes | Off, On | Isolator | no | no | Isolator Mid Mute: silences the mid band. |
| 3333 | High Mute | 0.0 | 1.0 | 0.0 | yes | Off, On | Isolator | no | no | Isolator High Mute: silences the high band. |
| 3584 | Low L | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Low L: the low band's gain on the left. |
| 3585 | Low R | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Low R: the low band's gain on the right. |
| 3586 | Low Mid L | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Low Mid L: the low mid band's gain on the left. |
| 3587 | Low Mid R | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Low Mid R: the low mid band's gain on the right. |
| 3588 | Mid L | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Mid L: the mid band's gain on the left. |
| 3589 | Mid R | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer Mid R: the mid band's gain on the right. |
| 3590 | High Mid L | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer High Mid L: the high mid band's gain on the left. |
| 3591 | High Mid R | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer High Mid R: the high mid band's gain on the right. |
| 3592 | High L | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer High L: the high band's gain on the left. |
| 3593 | High R | -14.0 | 6.0 | 0.0 | no | -14.00 dB to 6.00 dB | Stereo Optimizer | no | no | Stereo Optimizer High R: the high band's gain on the right. |
| 3594 | Low Center | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Stereo Optimizer | no | no | Stereo Optimizer Low Center: the low band's balance: 0 its sides alone, 0.5 as it is, 1 its middle alone. |
| 3595 | Low Mid Center | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Stereo Optimizer | no | no | Stereo Optimizer Low Mid Center: the low mid band's balance: 0 its sides alone, 0.5 as it is, 1 its middle alone. |
| 3596 | Mid Center | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Stereo Optimizer | no | no | Stereo Optimizer Mid Center: the mid band's balance: 0 its sides alone, 0.5 as it is, 1 its middle alone. |
| 3597 | High Mid Center | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Stereo Optimizer | no | no | Stereo Optimizer High Mid Center: the high mid band's balance: 0 its sides alone, 0.5 as it is, 1 its middle alone. |
| 3598 | High Center | 0.0 | 1.0 | 0.5 | no | 0.00 to 1.00 | Stereo Optimizer | no | no | Stereo Optimizer High Center: the high band's balance: 0 its sides alone, 0.5 as it is, 1 its middle alone. |
| 3840 | Presence | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Presence | no | no | Presence Presence: how far the effect goes. |
| 3841 | Texture | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Presence | no | no | Presence Texture: where it goes: the character of the lift. |
| 3842 | Output Level | -6.0 | 6.0 | 0.0 | no | -6.0 dB to 6.0 dB | Presence | no | no | Presence Output Level: the level after it. |

## Oscairn FX Dynamics (`org.oscairn.effects.dynamics`)

Two compressor modes (Mode 1-2), both ported. Ids are `mode << 8 | index` (Mode is id 1). Sets 3-8 belong to
the Types that have no Mode: Multiband Compressor, Downward Compressor, Upward Compressor, Parallel Compressor,
Mid/Side Compressor and Channel Strip.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 2.0 | 1.0 | yes | Yamaha VCM Compressor 376, Yamaha Classic Compressor | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type (Compressor) and model: 1 Yamaha VCM Compressor 376, 2 Yamaha Classic Compressor. |
| 2 | Type | 0.0 | 6.0 | 0.0 | yes | Compressor, Multiband Compressor, Downward Compressor, Upward Compressor, Parallel Compressor, Mid/Side Compressor, Channel Strip | none | no | no | Effect type (`fits` filter target for dynamics models): 0 Compressor, 1 Multiband Compressor, 2 Downward Compressor, 3 Upward Compressor, 4 Parallel Compressor, 5 Mid/Side Compressor, 6 Channel Strip. |
| 256 | Input Level | -139.0 | 0.0 | -18.0 | no | -139.0 dB to 0.0 dB | Yamaha VCM Compressor 376 | no | no | Yamaha VCM Compressor 376 Input Level control. |
| 257 | Output Level | -139.0 | 0.0 | -18.0 | no | -139.0 dB to 0.0 dB | Yamaha VCM Compressor 376 | no | no | Yamaha VCM Compressor 376 Output Level control. |
| 258 | Ratio | 0.0 | 4.0 | 1.0 | yes | 2, 4, 8, 12, 20 | Yamaha VCM Compressor 376 | no | no | Yamaha VCM Compressor 376 Ratio control. |
| 259 | Attack | 0.02199999988079071 | 50.400001525878906 | 8.899999618530273 | no | 0.022 ms to 50.400 ms | Yamaha VCM Compressor 376 | no | no | Yamaha VCM Compressor 376 Attack control. |
| 260 | Release | 10.880000114440918 | 544.2000122070312 | 144.1999969482422 | no | 10.9 ms to 544.2 ms | Yamaha VCM Compressor 376 | no | no | Yamaha VCM Compressor 376 Release control. |
| 512 | Attack | 1.0 | 40.0 | 8.0 | no | 1.0 ms to 40.0 ms | Yamaha Classic Compressor | no | no | Yamaha Classic Compressor Attack control. |
| 513 | Release | 10.0 | 680.0 | 85.0 | no | 10.0 ms to 680.0 ms | Yamaha Classic Compressor | no | no | Yamaha Classic Compressor Release control. |
| 514 | Threshold | -48.0 | -6.0 | -30.0 | no | -48.0 dB to -6.0 dB | Yamaha Classic Compressor | no | no | Yamaha Classic Compressor Threshold control. |
| 515 | Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Yamaha Classic Compressor | no | no | Yamaha Classic Compressor Ratio control. |
| 516 | Output Level | -90.0 | 0.0 | -8.0 | no | -90.0 dB to 0.0 dB | Yamaha Classic Compressor | no | no | Yamaha Classic Compressor Output Level control. |
| 768 | Low Attack | 1.0 | 200.0 | 26.0 | no | 1.0 ms to 200.0 ms | Multiband Compressor | no | no | Multiband Compressor Low Attack: the low band's attack: the time constant its detector rises with. |
| 769 | Low Threshold | -54.0 | -6.0 | -37.0 | no | -54.0 dB to -6.0 dB | Multiband Compressor | no | no | Multiband Compressor Low Threshold: the level above which the low band is compressed; the Yamaha model's detector sits 12.1 dB higher, at a working level 7.9 dB lower. |
| 770 | Low Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Multiband Compressor | no | no | Multiband Compressor Low Ratio: the low band's ratio above its threshold; 1 leaves it alone. The Oscairn model has a 6 dB soft knee, the Yamaha model a hard one. |
| 771 | Low Gain | -90.0 | 18.0 | 4.0 | no | -90.0 dB to 18.0 dB | Multiband Compressor | no | no | Multiband Compressor Low Gain: the low band's gain after the compressor; the lowest value turns the band off. |
| 772 | Mid Attack | 1.0 | 200.0 | 23.0 | no | 1.0 ms to 200.0 ms | Multiband Compressor | no | no | Multiband Compressor Mid Attack: the mid band's attack: the time constant its detector rises with. |
| 773 | Mid Threshold | -54.0 | -6.0 | -43.0 | no | -54.0 dB to -6.0 dB | Multiband Compressor | no | no | Multiband Compressor Mid Threshold: the level above which the mid band is compressed; the Yamaha model's detector sits 12.1 dB higher, at a working level 7.9 dB lower. |
| 774 | Mid Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Multiband Compressor | no | no | Multiband Compressor Mid Ratio: the mid band's ratio above its threshold; 1 leaves it alone. The Oscairn model has a 6 dB soft knee, the Yamaha model a hard one. |
| 775 | Mid Gain | -90.0 | 18.0 | 3.0 | no | -90.0 dB to 18.0 dB | Multiband Compressor | no | no | Multiband Compressor Mid Gain: the mid band's gain after the compressor; the lowest value turns the band off. |
| 776 | High Attack | 1.0 | 200.0 | 5.0 | no | 1.0 ms to 200.0 ms | Multiband Compressor | no | no | Multiband Compressor High Attack: the high band's attack: the time constant its detector rises with. |
| 777 | High Threshold | -54.0 | -6.0 | -43.0 | no | -54.0 dB to -6.0 dB | Multiband Compressor | no | no | Multiband Compressor High Threshold: the level above which the high band is compressed; the Yamaha model's detector sits 12.1 dB higher, at a working level 7.9 dB lower. |
| 778 | High Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Multiband Compressor | no | no | Multiband Compressor High Ratio: the high band's ratio above its threshold; 1 leaves it alone. The Oscairn model has a 6 dB soft knee, the Yamaha model a hard one. |
| 779 | High Gain | -90.0 | 18.0 | 3.0 | no | -90.0 dB to 18.0 dB | Multiband Compressor | no | no | Multiband Compressor High Gain: the high band's gain after the compressor; the lowest value turns the band off. |
| 780 | Low Crossover | 16.0 | 20000.0 | 315.0 | no | 16.0 Hz to 20000.0 Hz | Multiband Compressor | no | no | Multiband Compressor Low Crossover: the frequency between the low and mid bands. |
| 781 | High Crossover | 16.0 | 20000.0 | 4000.0 | no | 16.0 Hz to 20000.0 Hz | Multiband Compressor | no | no | Multiband Compressor High Crossover: the frequency between the mid and high bands, never below Low Crossover's. |
| 782 | Release | 10.0 | 3000.0 | 65.0 | no | 10.0 ms to 3000.0 ms | Multiband Compressor | no | no | Multiband Compressor Release: the release of all three bands. |
| 1024 | Threshold | -60.0 | 0.0 | -35.0 | no | -60.0 dB to 0.0 dB | Downward Compressor | no | no | Downward Compressor Threshold: the level above which it reduces; the Yamaha model works at a level 7.9 dB lower than the sound it is given. |
| 1025 | Knee | 0.0 | 8.0 | 3.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8 | Downward Compressor | no | no | Downward Compressor Knee: how gradually it sets in around the threshold, 6.5 dB wider a step. |
| 1026 | Attack | 0.009999999776482582 | 80.0 | 4.09499979019165 | no | 0.010 ms to 80.000 ms | Downward Compressor | no | no | Downward Compressor Attack: how fast the detector follows a rising level. |
| 1027 | Release | 6.25 | 999.0 | 227.8000030517578 | no | 6.2 ms to 999.0 ms | Downward Compressor | no | no | Downward Compressor Release: how fast the detector lets go. |
| 1028 | Ratio | 1.0 | 500.0 | 4.0 | no | 1.00 to 500.00 | Downward Compressor | no | no | Downward Compressor Ratio: how strongly it reduces what is over the threshold; the highest value is infinite. |
| 1029 | Side EQ | 0.0 | 1.0 | 0.0 | yes | Off, On | Downward Compressor | no | no | Downward Compressor Side EQ: the switch of the detector's own EQ, which the sound does not pass. |
| 1030 | Side EQ Q | 0.10000000149011612 | 10.0 | 0.6000000238418579 | no | 0.10 to 10.00 | Downward Compressor | no | no | Downward Compressor Side EQ Q: how narrow the detector's EQ is. |
| 1031 | Side EQ Frequency | 11.890000343322754 | 17780.0 | 794.2999877929688 | no | 11.9 Hz to 17780.0 Hz | Downward Compressor | no | no | Downward Compressor Side EQ Frequency: the centre of the detector's EQ. |
| 1032 | Side EQ Gain | -30.0 | 30.0 | 0.0 | no | -30.0 dB to 30.0 dB | Downward Compressor | no | no | Downward Compressor Side EQ Gain: the gain of the detector's EQ. |
| 1033 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Downward Compressor | no | no | Downward Compressor Mix: the balance of the dry sound and the compressed one. |
| 1034 | Output Level | -20.0 | 40.0 | 0.0 | no | -20.0 dB to 40.0 dB | Downward Compressor | no | no | Downward Compressor Output Level: the level of everything. |
| 1035 | Makeup Gain | -20.0 | 40.0 | 3.0 | no | -20.0 dB to 40.0 dB | Downward Compressor | no | no | Downward Compressor Makeup Gain: the level of the compressed sound. |
| 1036 | Post HPF | 0.0 | 80.3499984741211 | 0.0 | no | 0.0 Hz to 80.3 Hz | Downward Compressor | no | no | Downward Compressor Post HPF: the corner of a high-pass on the compressed sound; 0 is off. |
| 1037 | Clipper | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Downward Compressor | no | no | Downward Compressor Clipper: how far down the output is clipped, made up in level; 0 is off. |
| 1038 | Clipper Source | 0.0 | 1.0 | 0.0 | yes | Dry+Wet, Wet | Downward Compressor | no | no | Downward Compressor Clipper Source: whether the clipper has the whole output or the compressed sound alone. |
| 1280 | Threshold | -60.0 | 0.0 | -35.0 | no | -60.0 dB to 0.0 dB | Upward Compressor | no | no | Upward Compressor Threshold: the level under which it raises; the Yamaha model works at a level 7.9 dB lower than the sound it is given. |
| 1281 | Knee | 0.0 | 8.0 | 3.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8 | Upward Compressor | no | no | Upward Compressor Knee: how gradually it sets in around the threshold, 6.5 dB wider a step. |
| 1282 | Attack | 0.009999999776482582 | 80.0 | 4.09499979019165 | no | 0.010 ms to 80.000 ms | Upward Compressor | no | no | Upward Compressor Attack: how fast the detector follows a rising level. |
| 1283 | Release | 6.25 | 999.0 | 227.8000030517578 | no | 6.2 ms to 999.0 ms | Upward Compressor | no | no | Upward Compressor Release: how fast the detector lets go. |
| 1284 | Ratio | 1.0 | 500.0 | 4.0 | no | 1.00 to 500.00 | Upward Compressor | no | no | Upward Compressor Ratio: how strongly it raises what is under the threshold; the highest value is infinite. |
| 1285 | Side EQ | 0.0 | 1.0 | 0.0 | yes | Off, On | Upward Compressor | no | no | Upward Compressor Side EQ: the switch of the detector's own EQ, which the sound does not pass. |
| 1286 | Side EQ Q | 0.10000000149011612 | 10.0 | 0.6000000238418579 | no | 0.10 to 10.00 | Upward Compressor | no | no | Upward Compressor Side EQ Q: how narrow the detector's EQ is. |
| 1287 | Side EQ Frequency | 11.890000343322754 | 17780.0 | 794.2999877929688 | no | 11.9 Hz to 17780.0 Hz | Upward Compressor | no | no | Upward Compressor Side EQ Frequency: the centre of the detector's EQ. |
| 1288 | Side EQ Gain | -30.0 | 30.0 | 0.0 | no | -30.0 dB to 30.0 dB | Upward Compressor | no | no | Upward Compressor Side EQ Gain: the gain of the detector's EQ. |
| 1289 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Upward Compressor | no | no | Upward Compressor Mix: the balance of the dry sound and the compressed one. |
| 1290 | Output Level | -20.0 | 40.0 | 0.0 | no | -20.0 dB to 40.0 dB | Upward Compressor | no | no | Upward Compressor Output Level: the level of everything. |
| 1291 | Makeup Gain | -20.0 | 20.0 | 0.0 | no | -20.0 dB to 20.0 dB | Upward Compressor | no | no | Upward Compressor Makeup Gain: the level of the compressed sound. |
| 1292 | Post HPF | 0.0 | 80.3499984741211 | 0.0 | no | 0.0 Hz to 80.3 Hz | Upward Compressor | no | no | Upward Compressor Post HPF: the corner of a high-pass on the compressed sound; 0 is off. |
| 1293 | Clipper | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Upward Compressor | no | no | Upward Compressor Clipper: how far down the output is clipped, made up in level; 0 is off. |
| 1294 | Clipper Source | 0.0 | 1.0 | 0.0 | yes | Dry+Wet, Wet | Upward Compressor | no | no | Upward Compressor Clipper Source: whether the clipper has the whole output or the compressed sound alone. |
| 1295 | Gain Limit | 0.0 | 12.0 | 6.0 | no | 0.0 dB to 12.0 dB | Upward Compressor | no | no | Upward Compressor Gain Limit: the most it raises. |
| 1536 | Character | 0.0 | 4.0 | 2.0 | yes | Natural, Rich, Punchy, Electronic, Loud | Parallel Compressor | no | no | Parallel Compressor Character: which of five compressors plays. |
| 1537 | Compression | 0.0 | 100.0 | 35.0 | yes | 0 to 100 | Parallel Compressor | no | no | Parallel Compressor Compression: from the dry sound alone to the compressed sound alone. |
| 1538 | Texture | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Parallel Compressor | no | no | Parallel Compressor Texture: moves the compressor's threshold, knee and times together. |
| 1539 | Output Level | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parallel Compressor | no | no | Parallel Compressor Output Level: the level after the blend. |
| 1540 | Input Level | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Parallel Compressor | no | no | Parallel Compressor Input Level: the level into the compressor and the blend. |
| 1792 | M/S Balance | -100.0 | 100.0 | 0.0 | yes | -100 to 100 | Mid/Side Compressor | no | no | Mid/Side Compressor M/S Balance: from the middle alone to the sides alone. |
| 1793 | Mid Gain | -62.5 | 24.0 | 0.0 | no | -62.5 dB to 24.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Gain: the middle's level; the lowest value turns it off. |
| 1794 | Side Gain | -62.5 | 24.0 | 0.0 | no | -62.5 dB to 24.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Side Gain: the sides' level; the lowest value turns them off. |
| 1795 | Stereo Expander | 0.0 | 10.0 | 0.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Mid/Side Compressor | no | no | Mid/Side Compressor Stereo Expander: spreads the sound by turning the phases of the two channels differently; 0 is off. |
| 1796 | Compressor Type | 0.0 | 12.0 | 1.0 | yes | Off, Natural, Smooth, Attack, Loud, Hard, Limiter, CompSat1, CompSat2, CompSat3, LimitSat1, LimitSat2, LimitSat3 | Mid/Side Compressor | no | no | Mid/Side Compressor Compressor Type: which of twelve compressors both parts have. |
| 1797 | Mid Threshold | -60.0 | 0.0 | -30.0 | no | -60.0 dB to 0.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Threshold: the level above which the mid is compressed; the Yamaha model works at a level 7.9 dB lower than the sound it is given. |
| 1798 | Mid Curve | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Curve: how strongly the mid's compressor turns down. |
| 1799 | Mid Makeup Gain | -20.0 | 20.0 | 0.0 | no | -20.0 dB to 20.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Makeup Gain: the level of the mid's compressed part. |
| 1800 | Side Threshold | -60.0 | 0.0 | -30.0 | no | -60.0 dB to 0.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Side Threshold: the level above which the side is compressed; the Yamaha model works at a level 7.9 dB lower than the sound it is given. |
| 1801 | Side Curve | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Mid/Side Compressor | no | no | Mid/Side Compressor Side Curve: how strongly the side's compressor turns down. |
| 1802 | Side Makeup Gain | -20.0 | 20.0 | 0.0 | no | -20.0 dB to 20.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Side Makeup Gain: the level of the side's compressed part. |
| 1803 | EQ Position | 0.0 | 7.0 | 0.0 | yes | Pre/Pre, Pre/Post, Post/Pre, Post/Post, Pre/PreLC, Pre/PstLC, Pst/PreLC, Pst/PstLC | Mid/Side Compressor | no | no | Mid/Side Compressor EQ Position: whether the middle's and the sides' EQ come before or after their compressors. |
| 1804 | Mid Low Frequency | 16.0 | 10000.0 | 100.0 | no | 16.0 Hz to 10000.0 Hz | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Low Frequency: the frequency of the mid's low EQ band. |
| 1805 | Mid Low Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Low Gain: the gain of the mid's low EQ band. |
| 1806 | Mid Low Q | 0.0 | 16.0 | 0.0 | no | 0.0 to 16.0 | Mid/Side Compressor | no | no | Mid/Side Compressor Mid Low Q: how narrow the mid's low EQ band is; under 0.1 it is a shelf. |
| 1807 | Mid High Frequency | 400.0 | 16000.0 | 4000.0 | no | 400.0 Hz to 16000.0 Hz | Mid/Side Compressor | no | no | Mid/Side Compressor Mid High Frequency: the frequency of the mid's high EQ band. |
| 1808 | Mid High Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Mid High Gain: the gain of the mid's high EQ band. |
| 1809 | Mid High Q | 0.0 | 16.0 | 0.0 | no | 0.0 to 16.0 | Mid/Side Compressor | no | no | Mid/Side Compressor Mid High Q: how narrow the mid's high EQ band is; under 0.1 it is a shelf. |
| 1810 | Side Low Frequency | 16.0 | 10000.0 | 300.0 | no | 16.0 Hz to 10000.0 Hz | Mid/Side Compressor | no | no | Mid/Side Compressor Side Low Frequency: the frequency of the side's low EQ band. |
| 1811 | Side Low Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Side Low Gain: the gain of the side's low EQ band. |
| 1812 | Side Low Q | 0.0 | 16.0 | 0.0 | no | 0.0 to 16.0 | Mid/Side Compressor | no | no | Mid/Side Compressor Side Low Q: how narrow the side's low EQ band is; under 0.1 it is a shelf. |
| 1813 | Side High Frequency | 400.0 | 16000.0 | 8000.0 | no | 400.0 Hz to 16000.0 Hz | Mid/Side Compressor | no | no | Mid/Side Compressor Side High Frequency: the frequency of the side's high EQ band. |
| 1814 | Side High Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Mid/Side Compressor | no | no | Mid/Side Compressor Side High Gain: the gain of the side's high EQ band. |
| 1815 | Side High Q | 0.0 | 16.0 | 0.0 | no | 0.0 to 16.0 | Mid/Side Compressor | no | no | Mid/Side Compressor Side High Q: how narrow the side's high EQ band is; under 0.1 it is a shelf. |
| 2048 | Gate Attack | 1.0 | 200.0 | 10.0 | no | 1.0 ms to 200.0 ms | Channel Strip | no | no | Channel Strip Gate Attack: how fast the gate opens. |
| 2049 | Gate Release | 10.0 | 3000.0 | 140.0 | no | 10.0 ms to 3000.0 ms | Channel Strip | no | no | Channel Strip Gate Release: how fast the gate closes. |
| 2050 | Gate Threshold | -73.0 | -30.0 | -73.0 | no | -73.0 dB to -30.0 dB | Channel Strip | no | no | Channel Strip Gate Threshold: the level under which the gate closes. |
| 2051 | Comp Attack | 1.0 | 200.0 | 2.0 | no | 1.0 ms to 200.0 ms | Channel Strip | no | no | Channel Strip Comp Attack: how fast the compressor turns down. |
| 2052 | Comp Release | 10.0 | 3000.0 | 230.0 | no | 10.0 ms to 3000.0 ms | Channel Strip | no | no | Channel Strip Comp Release: how fast the compressor lets go. |
| 2053 | Comp Threshold | -48.0 | -6.0 | -18.0 | no | -48.0 dB to -6.0 dB | Channel Strip | no | no | Channel Strip Comp Threshold: the level above which the compressor turns down. |
| 2054 | Comp Ratio | 1.0 | 20.0 | 3.0 | no | 1.0 to 20.0 | Channel Strip | no | no | Channel Strip Comp Ratio: the compressor's ratio above its threshold. |
| 2055 | Comp Output Level | -90.0 | 0.0 | -3.5999999046325684 | no | -90.0 dB to 0.0 dB | Channel Strip | no | no | Channel Strip Comp Output Level: the compressor's output level, under the Classic Compressor's scale; the lowest value is silence. |
| 2056 | EQ Low Frequency | 32.0 | 2000.0 | 250.0 | no | 32.0 Hz to 2000.0 Hz | Channel Strip | no | no | Channel Strip EQ Low Frequency: the low shelf's frequency. |
| 2057 | EQ Low Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Channel Strip | no | no | Channel Strip EQ Low Gain: the low shelf's gain. |
| 2058 | EQ Mid Frequency | 100.0 | 10000.0 | 1000.0 | no | 100.0 Hz to 10000.0 Hz | Channel Strip | no | no | Channel Strip EQ Mid Frequency: the bell's frequency. |
| 2059 | EQ Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Channel Strip | no | no | Channel Strip EQ Mid Gain: the bell's gain. |
| 2060 | EQ Mid Width | 0.10000000149011612 | 12.0 | 1.0 | no | 0.1 to 12.0 | Channel Strip | no | no | Channel Strip EQ Mid Width: the bell's Q. |
| 2061 | EQ High Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.0 Hz to 16000.0 Hz | Channel Strip | no | no | Channel Strip EQ High Frequency: the high shelf's frequency. |
| 2062 | EQ High Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Channel Strip | no | no | Channel Strip EQ High Gain: the high shelf's gain. |

## Oscairn FX Tremolo & Rotary (`org.oscairn.effects.tremolo-rotary`)

Three modulation modes (Mode 1-3), all ported. Ids are `mode << 8 | index` (Mode is id 1). Sets 4 to 9 belong to the Types
that have no Mode, Ring Modulator to the spirals; Spiral Phaser and Spiral Flanger share sets 8 and 9.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 3.0 | 1.0 | yes | Yamaha Rotary Speaker 1, Yamaha Auto Pan, Yamaha Tremolo | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type and model: 1 Yamaha Rotary Speaker 1 (Rotary), 2 Yamaha Auto Pan (Auto Pan), 3 Yamaha Tremolo (Tremolo). |
| 2 | Type | 0.0 | 9.0 | 0.0 | yes | Rotary, Auto Pan, Tremolo, Ring Modulator, Dynamic Ring Modulator, Envelope Ring Modulator, Auto Synth, Spiral Phaser, Spiral Flanger, Slice | none | no | no | Effect type (`fits` filter target for tremolo and rotary models): 0 Rotary, 1 Auto Pan, 2 Tremolo, 3 Ring Modulator, 4 Dynamic Ring Modulator, 5 Envelope Ring Modulator, 6 Auto Synth, 7 Spiral Phaser, 8 Spiral Flanger, 9 Slice. |
| 256 | Speed | 0.0 | 1.0 | 0.0 | yes | Slow, Fast | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Speed control. |
| 257 | Rotor Slow Speed | 0.0 | 2.6500000953674316 | 0.7990000247955322 | no | 0.000 Hz to 2.650 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Rotor Slow Speed control. |
| 258 | Horn Slow Speed | 0.0 | 2.6500000953674316 | 1.093000054359436 | no | 0.000 Hz to 2.650 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Horn Slow Speed control. |
| 259 | Rotor Fast Speed | 0.0 | 39.70000076293945 | 6.729000091552734 | no | 0.000 Hz to 39.700 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Rotor Fast Speed control. |
| 260 | Horn Fast Speed | 0.0 | 39.70000076293945 | 7.4019999504089355 | no | 0.000 Hz to 39.700 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Horn Fast Speed control. |
| 261 | Rotor Ramp Time | 0.0 | 12.699999809265137 | 7.699999809265137 | no | 0.0 s to 12.7 s | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Rotor Ramp Time control. |
| 262 | Horn Ramp Time | 0.0 | 12.699999809265137 | 1.399999976158142 | no | 0.0 s to 12.7 s | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Horn Ramp Time control. |
| 263 | Rotor Depth | 0.0 | 100.0 | 38.599998474121094 | no | 0.0 % to 100.0 % | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Rotor Depth control. |
| 264 | Horn Depth | 0.0 | 100.0 | 44.099998474121094 | no | 0.0 % to 100.0 % | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Horn Depth control. |
| 265 | Balance | -100.0 | 100.0 | 14.300000190734863 | no | -100.0 % to 100.0 % | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Balance control. |
| 266 | Low Shelf Frequency | 32.0 | 2000.0 | 315.0 | no | 32.000 Hz to 2000.000 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Low Shelf Frequency control. |
| 267 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Low Shelf Gain control. |
| 268 | High Shelf Frequency | 500.0 | 16000.0 | 1200.0 | no | 500.000 Hz to 16000.000 Hz | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 High Shelf Frequency control. |
| 269 | High Shelf Gain | -12.0 | 12.0 | 1.0 | no | -12.0 dB to 12.0 dB | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 High Shelf Gain control. |
| 270 | Mic Angle | 0.0 | 180.0 | 180.0 | no | 0 deg to 180 deg | Yamaha Rotary Speaker 1 | no | no | Yamaha Rotary Speaker 1 Mic Angle control. |
| 512 | LFO Speed | 0.0 | 39.70000076293945 | 1.3040000200271606 | no | 0.00 Hz to 39.70 Hz | Yamaha Auto Pan | no | no | Yamaha Auto Pan LFO Speed control. |
| 513 | L/R Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Yamaha Auto Pan | no | no | Yamaha Auto Pan L/R Depth control. |
| 514 | F/R Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Yamaha Auto Pan | no | no | Yamaha Auto Pan F/R Depth control. |
| 515 | Pan Direction | 0.0 | 5.0 | 5.0 | yes | L<>R, L>>R, L<<R, L turn, R turn, L/R | Yamaha Auto Pan | no | no | Yamaha Auto Pan Pan Direction control. |
| 516 | LFO Wave | 0.0 | 28.0 | 20.0 | yes | 0 to 28 | Yamaha Auto Pan | no | no | Yamaha Auto Pan LFO Wave control. |
| 517 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Auto Pan | no | no | Yamaha Auto Pan Low Shelf Frequency control. |
| 518 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Auto Pan | no | no | Yamaha Auto Pan Low Shelf Gain control. |
| 519 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Auto Pan | no | no | Yamaha Auto Pan High Shelf Frequency control. |
| 520 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Auto Pan | no | no | Yamaha Auto Pan High Shelf Gain control. |
| 521 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha Auto Pan | no | no | Yamaha Auto Pan Mid Frequency control. |
| 522 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Auto Pan | no | no | Yamaha Auto Pan Mid Gain control. |
| 523 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha Auto Pan | no | no | Yamaha Auto Pan Mid Width control. |
| 524 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Yamaha Auto Pan | no | no | Yamaha Auto Pan Input Mode control. |
| 768 | LFO Speed | 0.0 | 39.70000076293945 | 4.880000114440918 | no | 0.00 Hz to 39.70 Hz | Yamaha Tremolo | no | no | Tremolo LFO Speed control. |
| 769 | AM Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Yamaha Tremolo | no | no | Tremolo AM Depth control. |
| 770 | PM Depth | 0.0 | 100.0 | 0.0 | no | 0.0 % to 100.0 % | Yamaha Tremolo | no | no | Tremolo PM Depth control. |
| 771 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tremolo | no | no | Tremolo Low Shelf Frequency control. |
| 772 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tremolo | no | no | Tremolo Low Shelf Gain control. |
| 773 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tremolo | no | no | Tremolo High Shelf Frequency control. |
| 774 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tremolo | no | no | Tremolo High Shelf Gain control. |
| 775 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha Tremolo | no | no | Tremolo Mid Frequency control. |
| 776 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tremolo | no | no | Tremolo Mid Gain control. |
| 777 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha Tremolo | no | no | Tremolo Mid Width control. |
| 778 | LFO Phase Difference | -180.0 | 180.0 | 0.0 | no | -180 deg to 180 deg | Yamaha Tremolo | no | no | Tremolo LFO Phase Difference control. |
| 779 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Yamaha Tremolo | no | no | Tremolo Input Mode control. |
| 1024 | Frequency | -118.0 | 58.0 | 0.0 | no | 0.48 Hz to 12543.86 Hz | Ring Modulator | no | no | Ring Modulator Frequency: the frequency the sound is multiplied by. |
| 1025 | LFO Wave | 0.0 | 1.0 | 0.0 | yes | Triangle, Sine | Ring Modulator | no | no | Ring Modulator LFO Wave: the shape of the LFO on the frequency. |
| 1026 | LFO Depth | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Ring Modulator | no | no | Ring Modulator LFO Depth: how far the LFO moves the frequency. |
| 1027 | LFO Speed | 0.0 | 39.70000076293945 | 1.0 | no | 0.00 Hz to 39.70 Hz | Ring Modulator | no | no | Ring Modulator LFO Speed: the LFO's speed. |
| 1028 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Ring Modulator | no | no | Ring Modulator HPF Cutoff: takes the lows away before the effect. |
| 1029 | LPF Cutoff | 1000.0 | 20000.0 | 20000.0 | no | 1000 Hz to 20000 Hz | Ring Modulator | no | no | Ring Modulator LPF Cutoff: takes the highs away before the effect. |
| 1030 | EQ Low Freq | 32.0 | 2000.0 | 250.0 | no | 32.0 Hz to 2000.0 Hz | Ring Modulator | no | no | Ring Modulator EQ Low Freq: the low shelf's frequency, before the effect. |
| 1031 | EQ Low Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Ring Modulator | no | no | Ring Modulator EQ Low Gain: the low shelf's gain. |
| 1032 | EQ High Freq | 500.0 | 16000.0 | 4000.0 | no | 500.0 Hz to 16000.0 Hz | Ring Modulator | no | no | Ring Modulator EQ High Freq: the high shelf's frequency, before the effect. |
| 1033 | EQ High Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Ring Modulator | no | no | Ring Modulator EQ High Gain: the high shelf's gain. |
| 1034 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Ring Modulator | no | no | Ring Modulator Mix: dry (-63) to the ring modulation alone (63). |
| 1280 | Sensitivity | 0.0 | 127.0 | 62.0 | yes | 0 to 127 | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Sensitivity: how far a loud sound moves the frequency. |
| 1281 | Level Offset | 0.0 | 127.0 | 33.0 | yes | 0 to 127 | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Level Offset: the frequency in silence. |
| 1282 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator HPF Cutoff: takes the lows away before the effect. |
| 1283 | LPF Cutoff | 1000.0 | 20000.0 | 20000.0 | no | 1000 Hz to 20000 Hz | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator LPF Cutoff: takes the highs away before the effect. |
| 1284 | Attack | 0.30000001192092896 | 227.0 | 0.30000001192092896 | no | 0.3 ms to 227.0 ms | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Attack: how fast the frequency follows a rising sound. |
| 1285 | Release | 2.5999999046325684 | 2171.0 | 282.0 | no | 2.6 ms to 2171.0 ms | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Release: how fast it comes back. |
| 1286 | Release Curve | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Release Curve: how much the release gathers speed. |
| 1287 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Direction: which way a loud sound moves it. |
| 1288 | Threshold | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Threshold: the level below which nothing moves. |
| 1289 | EQ Low Freq | 32.0 | 2000.0 | 250.0 | no | 32.0 Hz to 2000.0 Hz | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator EQ Low Freq: the low shelf's frequency, before the effect. |
| 1290 | EQ Low Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator EQ Low Gain: the low shelf's gain. |
| 1291 | EQ High Freq | 500.0 | 16000.0 | 4000.0 | no | 500.0 Hz to 16000.0 Hz | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator EQ High Freq: the high shelf's frequency, before the effect. |
| 1292 | EQ High Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator EQ High Gain: the high shelf's gain. |
| 1293 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Dynamic Ring Modulator | no | no | Dynamic Ring Modulator Mix: dry (-63) to the ring modulation alone (63). |
| 1536 | Attack | 0.0 | 100.0 | 43.0 | yes | 0 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Attack: how long the envelope rises. |
| 1537 | Decay | 0.0 | 100.0 | 43.0 | yes | 0 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Decay: how long it falls. |
| 1538 | Depth | -100.0 | 100.0 | 56.0 | no | -100.0 to 100.0 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Depth: how far the envelope bends the speed, down below 0. |
| 1539 | Speed | 0.20000000298023224 | 2000.0 | 40.0 | no | 0.2 Hz to 2000.0 Hz | Envelope Ring Modulator | no | no | Envelope Ring Modulator Speed: the oscillator's speed without the envelope. |
| 1540 | Modulation | 0.0 | 100.0 | 100.0 | yes | 0 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Modulation: dry (0) to the ring modulation alone (100). |
| 1541 | Stereo Spread | -100.0 | 100.0 | 0.0 | no | -100 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Stereo Spread: moves the two sides' speeds apart. |
| 1542 | Luster | -100.0 | 100.0 | 0.0 | no | -100 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Luster: the oscillator from its square, an octave up (-100), over itself (0) to a tremolo (100). |
| 1543 | Drive | 0.0 | 100.0 | 0.0 | yes | 0 to 100 | Envelope Ring Modulator | no | no | Envelope Ring Modulator Drive: gain into a soft curve. |
| 1544 | Output Level | -24.0 | 6.0 | 0.0 | no | -24.0 dB to 6.0 dB | Envelope Ring Modulator | no | no | Envelope Ring Modulator Output Level: the level after it all. |
| 1545 | Envelope | 0.0 | 1.0 | 0.0 | yes | Attack-Decay, Riser | Envelope Ring Modulator | no | no | Envelope Ring Modulator Envelope: rise and fall, or rise ever faster and stay. |
| 1546 | Depth Range | 0.0 | 1.0 | 0.0 | yes | Normal, Deep | Envelope Ring Modulator | no | no | Envelope Ring Modulator Depth Range: Deep lets the envelope reach the ends of what can be heard. |
| 1547 | Restart | 0.0 | 1.0 | 1.0 | yes | Off, On | Envelope Ring Modulator | no | no | Envelope Ring Modulator Restart: starts each envelope from the bottom, or from where the last one is. |
| 1792 | Speed | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth Speed: how fast the oscillator moves the line the sound is read from. |
| 1793 | Wave | 0.0 | 3.0 | 0.0 | yes | Triangle, Sine, Saw Up, Saw Down | Auto Synth | no | no | Auto Synth Wave: the oscillator's shape. |
| 1794 | Depth | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth Depth: how far it moves it. |
| 1795 | Depth Offset R | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Auto Synth | no | no | Auto Synth Depth Offset R: added to the depth on the right. |
| 1796 | HPF Cutoff | 20.0 | 8000.0 | 20.0 | no | 20 Hz to 8000 Hz | Auto Synth | no | no | Auto Synth HPF Cutoff: takes the lows away before the effect. |
| 1797 | LPF Cutoff | 1000.0 | 20000.0 | 20000.0 | no | 1000 Hz to 20000 Hz | Auto Synth | no | no | Auto Synth LPF Cutoff: takes the highs away before the effect. |
| 1798 | Delay Time | 0.10000000149011612 | 370.0 | 180.0 | no | 0.1 ms to 370.0 ms | Auto Synth | no | no | Auto Synth Delay Time: the echo's time. |
| 1799 | Delay Offset R | 0.0 | 884.0 | 10.0 | yes | 0 to 884 | Auto Synth | no | no | Auto Synth Delay Offset R: how many samples at 44.1 kHz the right echo is shorter. |
| 1800 | Delay Level | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth Delay Level: the echo's level. |
| 1801 | Dry Level | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth Dry Level: the level of the sound without the effect. |
| 1802 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Auto Synth | no | no | Auto Synth Feedback: how much of the echo comes back, negative turned over. |
| 1803 | Feedback Offset R | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Auto Synth | no | no | Auto Synth Feedback Offset R: added to the feedback on the right. |
| 1804 | AM Speed | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth AM Speed: how fast a second oscillator moves the level. |
| 1805 | AM Wave | 0.0 | 3.0 | 0.0 | yes | Triangle, Sine, Saw Up, Saw Down | Auto Synth | no | no | Auto Synth AM Wave: its shape. |
| 1806 | AM Depth | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Auto Synth | no | no | Auto Synth AM Depth: how far it turns the level down. |
| 1807 | AM Phase R | 0.0 | 1.0 | 0.0 | yes | Normal, Inverse | Auto Synth | no | no | Auto Synth AM Phase R: Inverse turns it over on the right. |
| 2048 | Speed | -39.70000076293945 | 39.70000076293945 | 0.5 | no | -39.70 Hz to 39.70 Hz | Spiral | no | no | Spiral Speed: octaves (or steps) a second, down below 0. |
| 2049 | Offset | 0.0 | 127.0 | 60.0 | yes | 0 to 127 | Spiral | no | no | Spiral Offset: the note the effect stands on, as a MIDI key. |
| 2050 | Feedback | 0.0 | 127.0 | 96.0 | yes | 0 to 127 | Spiral | no | no | Spiral Feedback: how sharply it rings. |
| 2051 | Step Mode | 0.0 | 2.0 | 0.0 | yes | Continuous, Semitones, Scale | Spiral | no | no | Spiral Step Mode: whether the spiral moves evenly, in steps of so many semitones, or along a scale. |
| 2052 | Step Semitones | 1.0 | 12.0 | 1.0 | yes | 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 | Spiral | no | no | Spiral Step Semitones: the size of a step in the Semitones mode. |
| 2053 | Scale | 0.0 | 2.0 | 0.0 | yes | Major, Natural Minor, Harmonic Minor | Spiral | no | no | Spiral Scale: the scale of the Scale mode. |
| 2054 | Sync | 0.0 | 1.0 | 0.0 | yes | Step, Octave | Spiral | no | no | Spiral Sync: what one turn of the speed is, when it moves in steps. |
| 2055 | Offset Glide | 1.0 | 62.0 | 12.0 | yes | 1 to 62 | Spiral | no | no | Spiral Offset Glide: how long the spiral takes to a new Offset: doubles every 4. |
| 2056 | Step Glide | 0.0 | 14.0 | 0.0 | yes | 1/48, 3/128, 1/32, 1/24, 3/64, 1/16, 1/12, 3/32, 1/8, 1/6, 3/16, 1/4, 1/3, 3/8, 1/2 | Spiral | no | no | Spiral Step Glide: the share of a step the way to it takes. |
| 2057 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Spiral | no | no | Spiral Mix: dry (-63) to the effect alone (63). |
| 2304 | Speed | 0.0 | 19.0 | 11.0 | yes | 1/32 triplet, 1/64 dotted, 1/32, 1/16 triplet, 1/32 dotted, 1/16, 1/8 triplet, 1/16 dotted, 1/8, 1/4 triplet, 1/8 dotted, 1/4, 1/2 triplet, 1/4 dotted, 1/2, 1/1 triplet, 1/2 dotted, 4 quarters, 5 quarters, 6 quarters | Tempo Spiral | no | no | Tempo Spiral Speed: the note one octave (or step) lasts, at the host's tempo. |
| 2305 | Offset | 0.0 | 127.0 | 60.0 | yes | 0 to 127 | Tempo Spiral | no | no | Tempo Spiral Offset: the note the effect stands on, as a MIDI key. |
| 2306 | Feedback | 0.0 | 127.0 | 96.0 | yes | 0 to 127 | Tempo Spiral | no | no | Tempo Spiral Feedback: how sharply it rings. |
| 2307 | Step Mode | 0.0 | 2.0 | 0.0 | yes | Continuous, Semitones, Scale | Tempo Spiral | no | no | Tempo Spiral Step Mode: whether the spiral moves evenly, in steps of so many semitones, or along a scale. |
| 2308 | Step Semitones | 1.0 | 12.0 | 1.0 | yes | 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 | Tempo Spiral | no | no | Tempo Spiral Step Semitones: the size of a step in the Semitones mode. |
| 2309 | Scale | 0.0 | 2.0 | 0.0 | yes | Major, Natural Minor, Harmonic Minor | Tempo Spiral | no | no | Tempo Spiral Scale: the scale of the Scale mode. |
| 2310 | Sync | 0.0 | 1.0 | 0.0 | yes | Step, Octave | Tempo Spiral | no | no | Tempo Spiral Sync: what one turn of the speed is, when it moves in steps. |
| 2311 | Offset Glide | 1.0 | 62.0 | 12.0 | yes | 1 to 62 | Tempo Spiral | no | no | Tempo Spiral Offset Glide: how long the spiral takes to a new Offset: doubles every 4. |
| 2312 | Step Glide | 0.0 | 14.0 | 0.0 | yes | 1/48, 3/128, 1/32, 1/24, 3/64, 1/16, 1/12, 3/32, 1/8, 1/6, 3/16, 1/4, 1/3, 3/8, 1/2 | Tempo Spiral | no | no | Tempo Spiral Step Glide: the share of a step the way to it takes. |
| 2313 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Tempo Spiral | no | no | Tempo Spiral Mix: dry (-63) to the effect alone (63). |
| 2314 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Tempo Spiral | no | no | Tempo Spiral Direction: which way the spiral goes. |
| 2560 | Divide | 5.0 | 11.0 | 8.0 | yes | 16th, 8th/3, 16th., 8th, 4th/3, 8th., 4th | Slice | no | no | Slice Divide: the length of a slice at the host's tempo. |
| 2561 | Gate Time | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Slice | no | no | Slice Gate Time: how much of each slice is open, in percent. |
| 2562 | Divide Min Level | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Slice | no | no | Slice Divide Min Level: the level of the closed part. |
| 2563 | Fade Type | 0.0 | 4.0 | 0.0 | yes | Down 1 Beat, Down 2 Beats, Down 4 Beats, Up-Down 4 Beats, Down-Up 4 Beats | Slice | no | no | Slice Fade Type: the fade that runs over the slices. |
| 2564 | Fade Min Level | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Slice | no | no | Slice Fade Min Level: where the fade ends. |
| 2565 | Fade Phase | 0.0 | 15.0 | 0.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15 | Slice | no | no | Slice Fade Phase: how many half beats late the fade runs. |
| 2566 | Pan Type | 0.0 | 9.0 | 0.0 | yes | A, B, C, D, E, F, G, H, I, J | Slice | no | no | Slice Pan Type: which pattern of left and right the 16ths follow. |
| 2567 | Pan Depth | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Slice | no | no | Slice Pan Depth: how far the pattern goes to the sides; negative values swap them. |
| 2568 | Drive | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Slice | no | no | Slice Drive: how early the sound is clipped. |
| 2569 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Slice | no | no | Slice Low Shelf Frequency: the low shelf's frequency. |
| 2570 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Slice | no | no | Slice Low Shelf Gain: the low shelf's gain. |
| 2571 | High Shelf Frequency | 500.0 | 16000.0 | 4000.0 | no | 500.00 Hz to 16000.00 Hz | Slice | no | no | Slice High Shelf Frequency: the high shelf's frequency. |
| 2572 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Slice | no | no | Slice High Shelf Gain: the high shelf's gain. |
| 2573 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Slice | no | no | Slice Mix: the balance of the dry signal and the slices, equal-power. |

## Oscairn FX Chorus (`org.oscairn.effects.chorus`)

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 5.0 | 1.0 | yes | Yamaha G Chorus, Yamaha SPX Chorus, Yamaha 2 Modulator, Yamaha Symphonic, Yamaha Ensemble Detune | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type and model: 1 Yamaha G Chorus (Chorus), 2 Yamaha SPX Chorus (Chorus), 3 Yamaha 2 Modulator (Dual Modulator), 4 Yamaha Symphonic (Chorus), 5 Yamaha Ensemble Detune (Detune). |
| 2 | Type | 0.0 | 10.0 | 0.0 | yes | Chorus, Dual Modulator, Detune, Flanger, Phaser, Pitch Shifter, Tech Modulation, Synth Chorus, Pedal Chorus, Dimension, Ensemble Tremolo | none | no | no | Effect type (`fits` filter target for chorus models): 0 Chorus, 1 Dual Modulator, 2 Detune, 3 Flanger, 4 Phaser, 5 Pitch Shifter, 6 Tech Modulation, 7 Synth Chorus, 8 Pedal Chorus, 9 Dimension, 10 Ensemble Tremolo. |
| 256 | LFO Speed | 0.0 | 39.709999084472656 | 0.21028518676757812 | no | 0.00 Hz to 39.71 Hz | Yamaha G Chorus | no | no | Yamaha G Chorus LFO Speed control. |
| 257 | PM Depth | 0.0 | 127.0 | 54.0 | yes | 0 to 127 | Yamaha G Chorus | no | no | Yamaha G Chorus PM Depth control. |
| 258 | Feedback | -63.0 | 63.0 | 9.0 | yes | -63 to 63 | Yamaha G Chorus | no | no | Yamaha G Chorus Feedback control. |
| 259 | Delay Offset | 0.0 | 50.0 | 9.899999618530273 | no | 0.0 ms to 50.0 ms | Yamaha G Chorus | no | no | Yamaha G Chorus Delay Offset control. |
| 260 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha G Chorus | no | no | Yamaha G Chorus Low Shelf Frequency control. |
| 261 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha G Chorus | no | no | Yamaha G Chorus Low Shelf Gain control. |
| 262 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha G Chorus | no | no | Yamaha G Chorus High Shelf Frequency control. |
| 263 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha G Chorus | no | no | Yamaha G Chorus High Shelf Gain control. |
| 264 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha G Chorus | no | no | Yamaha G Chorus Mid Frequency control. |
| 265 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha G Chorus | no | no | Yamaha G Chorus Mid Gain control. |
| 266 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha G Chorus | no | no | Yamaha G Chorus Mid Width control. |
| 267 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Yamaha G Chorus | no | no | Yamaha G Chorus Mix control. |
| 268 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Yamaha G Chorus | no | no | Yamaha G Chorus Input Mode control. |
| 512 | LFO Speed | 0.0 | 39.709999084472656 | 0.5046844482421875 | no | 0.00 Hz to 39.71 Hz | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus LFO Speed control. |
| 513 | LFO Depth | 0.0 | 127.0 | 23.0 | yes | 0 to 127 | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus LFO Depth control. |
| 514 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Feedback control. |
| 515 | Delay Offset | 0.0 | 50.0 | 0.10000000149011612 | no | 0.0 ms to 50.0 ms | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Delay Offset control. |
| 516 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Low Shelf Frequency control. |
| 517 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Low Shelf Gain control. |
| 518 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus High Shelf Frequency control. |
| 519 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus High Shelf Gain control. |
| 520 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Mid Frequency control. |
| 521 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Mid Gain control. |
| 522 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Mid Width control. |
| 523 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Mix control. |
| 524 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Yamaha SPX Chorus | no | no | Yamaha SPX Chorus Input Mode control. |
| 768 | LFO Speed | 0.0 | 39.709999084472656 | 0.25234222412109375 | no | 0.00 Hz to 39.71 Hz | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator LFO Speed control. |
| 769 | AM Depth | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator AM Depth control. |
| 770 | PM Depth | 0.0 | 127.0 | 54.0 | yes | 0 to 127 | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator PM Depth control. |
| 771 | Feedback | -63.0 | 63.0 | 13.0 | yes | -63 to 63 | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Feedback control. |
| 772 | Delay Offset | 0.0 | 50.0 | 17.100000381469727 | no | 0.0 ms to 50.0 ms | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Delay Offset control. |
| 773 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Low Shelf Frequency control. |
| 774 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Low Shelf Gain control. |
| 775 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator High Shelf Frequency control. |
| 776 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator High Shelf Gain control. |
| 777 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Mid Frequency control. |
| 778 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Mid Gain control. |
| 779 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Mid Width control. |
| 780 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Mix control. |
| 781 | Input Mode | 0.0 | 1.0 | 0.0 | yes | Mono, Stereo | Yamaha 2 Modulator | no | no | Yamaha 2 Modulator Input Mode control. |
| 1024 | LFO Speed | 0.0 | 39.709999084472656 | 0.4626274108886719 | no | 0.00 Hz to 39.71 Hz | Yamaha Symphonic | no | no | Yamaha Symphonic LFO Speed control. |
| 1025 | LFO Depth | 0.0 | 127.0 | 25.0 | yes | 0 to 127 | Yamaha Symphonic | no | no | Yamaha Symphonic LFO Depth control. |
| 1026 | Delay Offset | 0.0 | 50.0 | 0.10000000149011612 | no | 0.0 ms to 50.0 ms | Yamaha Symphonic | no | no | Yamaha Symphonic Delay Offset control. |
| 1027 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Symphonic | no | no | Yamaha Symphonic Low Shelf Frequency control. |
| 1028 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Symphonic | no | no | Yamaha Symphonic Low Shelf Gain control. |
| 1029 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Symphonic | no | no | Yamaha Symphonic High Shelf Frequency control. |
| 1030 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Symphonic | no | no | Yamaha Symphonic High Shelf Gain control. |
| 1031 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha Symphonic | no | no | Yamaha Symphonic Mid Frequency control. |
| 1032 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Symphonic | no | no | Yamaha Symphonic Mid Gain control. |
| 1033 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha Symphonic | no | no | Yamaha Symphonic Mid Width control. |
| 1034 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Yamaha Symphonic | no | no | Yamaha Symphonic Mix control. |
| 1280 | Detune | -50.0 | 50.0 | 10.0 | yes | -50 cents to 50 cents | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Detune control. |
| 1281 | Initial Delay L | 0.0 | 50.0 | 0.0 | no | 0.0 ms to 50.0 ms | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Initial Delay L control. |
| 1282 | Initial Delay R | 0.0 | 50.0 | 0.0 | no | 0.0 ms to 50.0 ms | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Initial Delay R control. |
| 1283 | Spread | 0.0 | 63.0 | 32.0 | yes | 0 to 63 | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Spread control. |
| 1284 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Low Shelf Frequency control. |
| 1285 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Low Shelf Gain control. |
| 1286 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune High Shelf Frequency control. |
| 1287 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune High Shelf Gain control. |
| 1288 | Mix | -63.0 | 63.0 | -63.0 | yes | -63 to 63 | Yamaha Ensemble Detune | no | no | Yamaha Ensemble Detune Mix control. |
| 1536 | Speed | 0.03999999910593033 | 10.0 | 0.4000000059604645 | no | 0.040 Hz to 10.000 Hz | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Speed control. |
| 1537 | Manual | 0.0 | 127.0 | 65.0 | yes | 0 to 127 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Manual control. |
| 1538 | Depth | 0.0 | 127.0 | 74.0 | yes | 0 to 127 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Depth control. |
| 1539 | Feedback | 0.0 | 127.0 | 50.0 | yes | 0 to 127 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Feedback control. |
| 1540 | Flanger Type | 1.0 | 3.0 | 2.0 | yes | 1, 2, 3 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Flanger Type control. |
| 1541 | Spread | 0.0 | 127.0 | 90.0 | yes | 0 to 127 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Spread control. |
| 1542 | Mix | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Yamaha VCM Flanger | no | no | Yamaha VCM Flanger Mix control. |
| 1792 | LFO Speed | 0.0 | 39.709999084472656 | 1.0934818983078003 | no | 0.00 Hz to 39.71 Hz | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger LFO Speed control. |
| 1793 | LFO Depth | 0.0 | 127.0 | 34.0 | yes | 0 to 127 | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger LFO Depth control. |
| 1794 | LFO Wave | 0.0 | 2.0 | 0.0 | yes | Triangle, Sine, Random | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger LFO Wave control. |
| 1795 | Modulation Phase | -180.0 | 180.0 | 180.0 | no | -180.0 deg to 180.0 deg | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Modulation Phase control. |
| 1796 | Delay Offset | 0.09000000357627869 | 36.209999084472656 | 0.6499999761581421 | no | 0.09 ms to 36.21 ms | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Delay Offset control. |
| 1797 | Feedback | -100.0 | 100.0 | 51.0 | yes | -100 % to 100 % | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Feedback control. |
| 1798 | Feedback High Damp | 0.10000000149011612 | 1.0 | 0.8999999761581421 | no | 0.1 to 1.0 | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Feedback High Damp control. |
| 1799 | Analog Feel | 0.0 | 10.0 | 0.0 | yes | 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Analog Feel control. |
| 1800 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Low Shelf Frequency control. |
| 1801 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Low Shelf Gain control. |
| 1802 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger High Shelf Frequency control. |
| 1803 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger High Shelf Gain control. |
| 1804 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Mid Frequency control. |
| 1805 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Mid Gain control. |
| 1806 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Mid Width control. |
| 1807 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha Classic Flanger | no | no | Yamaha Classic Flanger and Oscairn flanger Mix control. |
| 2048 | LFO Speed | 5.0 | 29.0 | 17.0 | yes | 16th to 4thx16 | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger LFO Speed control. |
| 2049 | LFO Depth | 0.0 | 127.0 | 77.0 | yes | 0 to 127 | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger LFO Depth control. |
| 2050 | LFO Phase Difference | -180.0 | 180.0 | 129.0 | yes | -180 deg to 180 deg | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger LFO Phase Difference control. |
| 2051 | Delay Offset | 0.0 | 50.0 | 4.699999809265137 | no | 0.0 ms to 50.0 ms | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Delay Offset control. |
| 2052 | Feedback | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Feedback control. |
| 2053 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Low Shelf Frequency control. |
| 2054 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Low Shelf Gain control. |
| 2055 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger High Shelf Frequency control. |
| 2056 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger High Shelf Gain control. |
| 2057 | Mid Frequency | 100.0 | 10000.0 | 1600.0 | no | 100.00 Hz to 10000.00 Hz | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Mid Frequency control. |
| 2058 | Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Mid Gain control. |
| 2059 | Mid Width | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Mid Width control. |
| 2060 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha Tempo Flanger | no | no | Yamaha Tempo Flanger Mix control. |
| 2304 | Speed | 0.10000000149011612 | 10.0 | 0.16599999368190765 | no | 0.100 Hz to 10.000 Hz | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Speed control. |
| 2305 | Manual | 0.0 | 127.0 | 55.0 | yes | 0 to 127 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Manual control. |
| 2306 | Depth | 0.0 | 127.0 | 89.0 | yes | 0 to 127 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Depth control. |
| 2307 | Feedback | 0.0 | 127.0 | 106.0 | yes | 0 to 127 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Feedback control. |
| 2308 | Stage | 0.0 | 3.0 | 3.0 | yes | 4, 6, 8, 10 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Stage control. |
| 2309 | Phaser Mode | 1.0 | 2.0 | 1.0 | yes | 1, 2 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Phaser Mode control. |
| 2310 | Color | 0.0 | 127.0 | 52.0 | yes | 0 to 127 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Color control. |
| 2311 | Spread | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Yamaha VCM Phaser Stereo | no | no | Yamaha VCM Phaser Stereo and Oscairn phaser Spread control. |
| 2560 | Speed | 0.10000000149011612 | 10.0 | 0.2370000034570694 | no | 0.100 Hz to 10.000 Hz | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Speed control. |
| 2561 | Manual | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Manual control. |
| 2562 | Depth | 0.0 | 127.0 | 45.0 | yes | 0 to 127 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Depth control. |
| 2563 | Feedback | 0.0 | 127.0 | 79.0 | yes | 0 to 127 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Feedback control. |
| 2564 | Stage | 0.0 | 5.0 | 0.0 | yes | 4, 6, 8, 10, 12, 16 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Stage control. |
| 2565 | Phaser Mode | 1.0 | 3.0 | 1.0 | yes | 1, 2, 3 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Phaser Mode control. |
| 2566 | Color | 0.0 | 127.0 | 38.0 | yes | 0 to 127 | Yamaha VCM Phaser Mono | no | no | Yamaha VCM Phaser Mono Color control. |
| 2816 | Pitch 1 | -24.0 | 24.0 | 0.0 | yes | -24 st to 24 st | Pitch Shifter | no | no | Pitch Shifter Pitch 1: voice 1's shift in semitones. |
| 2817 | Fine 1 | -50.0 | 50.0 | -8.0 | yes | -50 ct to 50 ct | Pitch Shifter | no | no | Pitch Shifter Fine 1: voice 1's shift in cents, on top of Pitch. |
| 2818 | Delay 1 | 0.10000000149011612 | 400.0 | 0.10000000149011612 | no | 0.1 ms to 400.0 ms | Pitch Shifter | no | no | Pitch Shifter Delay 1: voice 1's delay. |
| 2819 | Feedback 1 | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Pitch Shifter | no | no | Pitch Shifter Feedback 1: how much of voice 1 goes round again; negative turns it over. |
| 2820 | Pitch 2 | -24.0 | 24.0 | 0.0 | yes | -24 st to 24 st | Pitch Shifter | no | no | Pitch Shifter Pitch 2: voice 2's shift in semitones. |
| 2821 | Fine 2 | -50.0 | 50.0 | 8.0 | yes | -50 ct to 50 ct | Pitch Shifter | no | no | Pitch Shifter Fine 2: voice 2's shift in cents, on top of Pitch. |
| 2822 | Delay 2 | 0.10000000149011612 | 400.0 | 0.10000000149011612 | no | 0.1 ms to 400.0 ms | Pitch Shifter | no | no | Pitch Shifter Delay 2: voice 2's delay. |
| 2823 | Feedback 2 | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Pitch Shifter | no | no | Pitch Shifter Feedback 2: how much of voice 2 goes round again; negative turns it over. |
| 2824 | Pan 1 | -63.0 | 63.0 | -39.0 | yes | -63 to 63 | Pitch Shifter | no | no | Pitch Shifter Pan 1: voice 1's place, left (-63) to right (63). |
| 2825 | Level 1 | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Pitch Shifter | no | no | Pitch Shifter Level 1: voice 1's level, with the square of the value. |
| 2826 | Pan 2 | -63.0 | 63.0 | 39.0 | yes | -63 to 63 | Pitch Shifter | no | no | Pitch Shifter Pan 2: voice 2's place, left (-63) to right (63). |
| 2827 | Level 2 | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Pitch Shifter | no | no | Pitch Shifter Level 2: voice 2's level, with the square of the value. |
| 2828 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Pitch Shifter | no | no | Pitch Shifter Mix: dry (-63) to shifted (63). |
| 3072 | Mod Speed | 0.0 | 127.0 | 110.0 | yes | 0 to 127 | Tech Modulation | no | no | Tech Modulation Mod Speed: how fast the modulator runs, from standing still up into the audible. |
| 3073 | Mod Depth | 0.0 | 127.0 | 68.0 | yes | 0 to 127 | Tech Modulation | no | no | Tech Modulation Mod Depth: how much of the sound the modulator turns over. |
| 3074 | Mod Gain | -12.0 | 12.0 | 4.0 | no | -12 dB to 12 dB | Tech Modulation | no | no | Tech Modulation Mod Gain: the modulator's gain; above 0 dB it is held at full scale, which squares it off. |
| 3075 | Mod Balance | -63.0 | 63.0 | -17.0 | yes | -63 to 63 | Tech Modulation | no | no | Tech Modulation Mod Balance: the unmodulated sound (-63) against the modulated one (63). |
| 3076 | Low Cut | 20.0 | 8000.0 | 63.0 | no | 20 Hz to 8000 Hz | Tech Modulation | no | no | Tech Modulation Low Cut: the high-pass ahead of the modulation. |
| 3077 | Mod High Cut | 1000.0 | 20000.0 | 9000.0 | no | 1000 Hz to 20000 Hz | Tech Modulation | no | no | Tech Modulation Mod High Cut: the low-pass on the modulator. |
| 3078 | Mod Resonance | 1.0 | 12.0 | 8.800000190734863 | no | 1.0 to 12.0 | Tech Modulation | no | no | Tech Modulation Mod Resonance: the peak of the modulator's low-pass. |
| 3079 | Delay Time | 0.10000000149011612 | 740.0 | 140.10000610351562 | no | 0.1 ms to 740.0 ms | Tech Modulation | no | no | Tech Modulation Delay Time: when the modulated sound is heard, and how far its repeats lie apart. |
| 3080 | Delay Offset R | 0.0 | 884.0 | 334.0 | yes | 0 to 884 | Tech Modulation | no | no | Tech Modulation Delay Offset R: how much sooner the right side is, in samples at 44.1 kHz. |
| 3081 | Feedback | -63.0 | 63.0 | 36.0 | yes | -63 to 63 | Tech Modulation | no | no | Tech Modulation Feedback: how much of the modulated sound goes round again; negative turns it over. |
| 3082 | Feedback Offset R | -63.0 | 63.0 | 9.0 | yes | -63 to 63 | Tech Modulation | no | no | Tech Modulation Feedback Offset R: what the right side adds to Feedback. |
| 3083 | High Damp | 0.10000000149011612 | 1.0 | 0.10000000149011612 | no | 0.1 to 1.0 | Tech Modulation | no | no | Tech Modulation High Damp: the highs in each repeat; lower dies away darker. |
| 3084 | High Damp Offset R | -0.8999999761581421 | 0.8999999761581421 | 0.0 | no | -0.9 to 0.9 | Tech Modulation | no | no | Tech Modulation High Damp Offset R: what the right side adds to High Damp. |
| 3085 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Tech Modulation | no | no | Tech Modulation Mix: dry (-63) to effect (63). |
| 3328 | Chorus Mode | 0.0 | 4.0 | 0.0 | yes | I, II, I+II, III, IV | Synth Chorus | no | no | Synth Chorus Chorus Mode: the chorus button: rate, depth and delay; III and IV are a faster, deeper pair. |
| 3329 | Noise | 0.0 | 127.0 | 3.0 | yes | 0 to 127 | Synth Chorus | no | no | Synth Chorus Noise: the lines' hiss, swelling with the sweep; 0 is none. |
| 3330 | Balance | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Synth Chorus | no | no | Synth Chorus Balance: the dry sound (0) against the effect (100), both full at 50. |
| 3331 | Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Synth Chorus | no | no | Synth Chorus Level: the output level. |
| 3584 | Intensity | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Pedal Chorus | no | no | Pedal Chorus Intensity: how fast the sweep runs, its depth and level with it. |
| 3585 | Low | -15.0 | 15.0 | 0.0 | no | -15.0 dB to 15.0 dB | Pedal Chorus | no | no | Pedal Chorus Low: the low shelf's gain. |
| 3586 | High | -15.0 | 15.0 | 0.0 | no | -15.0 dB to 15.0 dB | Pedal Chorus | no | no | Pedal Chorus High: the high shelf's gain. |
| 3587 | Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Pedal Chorus | no | no | Pedal Chorus Level: the output level. |
| 3840 | Dimension Mode | 0.0 | 6.0 | 0.0 | yes | 1, 2, 3, 4, 1+4, 2+4, 3+4 | Dimension | no | no | Dimension Dimension Mode: the button, or pair of buttons, held down. |
| 3841 | Low | -15.0 | 15.0 | 0.0 | no | -15.0 dB to 15.0 dB | Dimension | no | no | Dimension Low: the low shelf's gain. |
| 3842 | High | -15.0 | 15.0 | 0.0 | no | -15.0 dB to 15.0 dB | Dimension | no | no | Dimension High: the high shelf's gain. |
| 3843 | Effect Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Dimension | no | no | Dimension Effect Level: how much of the two lines is heard. |
| 3844 | Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Dimension | no | no | Dimension Level: the output level. |
| 4096 | LFO Speed | 5.0 | 29.0 | 21.0 | yes | 16th to 4thx16 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser LFO Speed: the sweep's length as a note value at the host's tempo. |
| 4097 | LFO Depth | 0.0 | 127.0 | 111.0 | yes | 0 to 127 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser LFO Depth: how much of the range above Phase Shift Offset the sweep covers. |
| 4098 | Phase Shift Offset | 0.0 | 127.0 | 74.0 | yes | 0 to 127 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Phase Shift Offset: where the sweep starts. |
| 4099 | Feedback | -63.0 | 63.0 | 33.0 | yes | -63 to 63 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Feedback: how much of the last section goes back in. |
| 4100 | Stage | 4.0 | 22.0 | 6.0 | yes | 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Stage: how many all-pass sections the sound passes. |
| 4101 | Diffusion | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Diffusion: Stereo hears the left before the last section and the right after it. |
| 4102 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Low Shelf Frequency: the low shelf's frequency. |
| 4103 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Low Shelf Gain: the low shelf's gain. |
| 4104 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser High Shelf Frequency: the high shelf's frequency. |
| 4105 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser High Shelf Gain: the high shelf's gain. |
| 4106 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Yamaha Tempo Phaser | no | no | Yamaha Tempo Phaser Mix: the balance of the dry signal and the effect, equal-power. |
| 4352 | Sensitivity | 0.0 | 127.0 | 95.0 | yes | 0 to 127 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Sensitivity: how far the sound's level moves the sweep. |
| 4353 | Dyna Level Offset | 0.0 | 127.0 | 16.0 | yes | 0 to 127 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Dyna Level Offset: where the sweep rests in silence. |
| 4354 | Feedback | -63.0 | 63.0 | 32.0 | yes | -63 to 63 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Feedback: how much of the effect goes back in. |
| 4355 | Attack | 0.30000001192092896 | 227.0 | 0.30000001192092896 | no | 0.3 ms to 227.0 ms | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Attack: how fast the sweep follows a rising level. |
| 4356 | Release | 2.5999999046325684 | 2171.0 | 282.0 | no | 2.6 ms to 2171.0 ms | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Release: how fast the sweep comes back. |
| 4357 | Release Curve | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Release Curve: how soon a release speeds up, to twice its rate; 0 keeps it even. |
| 4358 | Direction | 0.0 | 1.0 | 0.0 | yes | Up, Down | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Direction: which way a louder sound moves the sweep in pitch. |
| 4359 | Threshold | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Threshold: levels under this do not move the sweep; a higher Sensitivity lowers it. |
| 4360 | Stage | 4.0 | 6.0 | 6.0 | yes | 4, 5, 6 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Stage: how many all-pass sections the sound passes (Dynamic Phaser only). |
| 4361 | Delay Offset | 0.0 | 50.0 | 0.20000000298023224 | no | 0.0 ms to 50.0 ms | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Delay Offset: the sweep's shortest delay (Dynamic Flanger only). |
| 4362 | Low Shelf Frequency | 32.0 | 2000.0 | 250.0 | no | 32.00 Hz to 2000.00 Hz | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Low Shelf Frequency: the low shelf's frequency. |
| 4363 | Low Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Low Shelf Gain: the low shelf's gain. |
| 4364 | High Shelf Frequency | 500.0 | 16000.0 | 5000.0 | no | 500.00 Hz to 16000.00 Hz | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser High Shelf Frequency: the high shelf's frequency. |
| 4365 | High Shelf Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser High Shelf Gain: the high shelf's gain. |
| 4366 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Dynamic Flanger and Phaser | no | no | Dynamic Flanger and Phaser Mix: the balance of the dry signal and the effect, equal-power. |
| 4608 | Ensemble Depth | 0.0 | 200.0 | 100.0 | yes | 0 to 200 | Ensemble Tremolo | no | no | Ensemble Tremolo Ensemble Depth: how far the three taps are swept. |
| 4609 | Ensemble Speed | 0.10000000149011612 | 20.0 | 6.400000095367432 | no | 0.1 Hz to 20.0 Hz | Ensemble Tremolo | no | no | Ensemble Tremolo Ensemble Speed: the fast sweep's rate; the slow one runs at a tenth of it. |
| 4610 | Ensemble Pan | 0.0 | 100.0 | 100.0 | yes | 0 to 100 | Ensemble Tremolo | no | no | Ensemble Tremolo Ensemble Pan: how far the taps are spread to the sides. |
| 4611 | Drive | 0.0 | 100.0 | 15.0 | yes | 0 to 100 | Ensemble Tremolo | no | no | Ensemble Tremolo Drive: how hard the line is driven. |
| 4612 | Ensemble Mix | 0.0 | 100.0 | 100.0 | yes | 0 to 100 | Ensemble Tremolo | no | no | Ensemble Tremolo Ensemble Mix: the dry sound (0) against the ensemble (100). |
| 4613 | Tremolo | 0.0 | 1.0 | 0.0 | yes | Off, On | Ensemble Tremolo | no | no | Ensemble Tremolo Tremolo: the tremolo's switch. |
| 4614 | Tremolo Phase | 0.0 | 1.0 | 0.0 | yes | Normal, Invert | Ensemble Tremolo | no | no | Ensemble Tremolo Tremolo Phase: Invert turns the right side half a cycle behind the left. |
| 4615 | Tremolo Depth | 0.0 | 100.0 | 50.0 | yes | 0 to 100 | Ensemble Tremolo | no | no | Ensemble Tremolo Tremolo Depth: how far the tremolo turns the sound down. |
| 4616 | Tremolo Speed | 0.10000000149011612 | 20.0 | 4.599999904632568 | no | 0.1 Hz to 20.0 Hz | Ensemble Tremolo | no | no | Ensemble Tremolo Tremolo Speed: the tremolo's rate. |
| 4864 | Control | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Control: where the delay stands between the two ends. |
| 4865 | Lower Range | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Lower Range: the lower end. |
| 4866 | Upper Range | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Upper Range: the upper end; below the lower one it counts as that. |
| 4867 | Feedback | 0.0 | 127.0 | 72.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Feedback: how much returns into the line. |
| 4868 | Flanger Type | 1.0 | 3.0 | 1.0 | yes | 1, 2, 3 | Control Flanger | no | no | Control Flanger Flanger Type: how the sides' lines feed each other. |
| 4869 | Spread | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Spread: moves the sides apart. |
| 4870 | Mix | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Control Flanger | no | no | Control Flanger Mix: dry (0) to the delay alone (127). |
| 5120 | Control | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Control: where the phaser stands between the two ends. |
| 5121 | Lower Range | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Lower Range: the lower end. |
| 5122 | Upper Range | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Upper Range: the upper end; below the lower one it counts as that. |
| 5123 | Feedback | 0.0 | 127.0 | 78.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Feedback: how much returns to the first section. |
| 5124 | Stage | 0.0 | 3.0 | 1.0 | yes | 4, 6, 8, 10 | Control Phaser | no | no | Control Phaser Stage: how many sections. |
| 5125 | Phaser Mode | 1.0 | 2.0 | 1.0 | yes | 1, 2 | Control Phaser | no | no | Control Phaser Phaser Mode: how they are wired. |
| 5126 | Color | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Color: the tone of the second mode. |
| 5127 | Spread | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Control Phaser | no | no | Control Phaser Spread: moves the sides apart. |

## Oscairn FX Amp Chain (`org.oscairn.effects.amp-chain`)

Set 1 is the Amp Type's; the other sets, 2 to 19, belong to Types or models that have no Mode. Ids are `set << 8 | index`.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Mode | 1.0 | 1.0 | 1.0 | yes | Yamaha Multi FX | none | no | yes | Legacy mode selector (hidden; kept for saved states and assignments). Writing it maps to Type (Amp) and model (Yamaha Multi FX). |
| 2 | Type | 0.0 | 15.0 | 0.0 | yes | Amp, Clean Combo, Lo-Fi, Harmonic Enhancer, Scooped Combo, Two-Channel Combo, Lead Stack, Stereo Preamp, Amp Simulator, Comp Distortion Delay, Comp Distortion, Bit Crusher, Wave Folder, Modulated Drive, Turntable, Booster | none | no | no | Effect type (`fits` filter target for amp models): 0 Amp, 1 Clean Combo, 2 Lo-Fi, 3 Harmonic Enhancer, 4 Scooped Combo, 5 Two-Channel Combo, 6 Lead Stack, 7 Stereo Preamp, 8 Amp Simulator, 9 Comp Distortion Delay, 10 Comp Distortion, 11 Bit Crusher, 12 Wave Folder, 13 Modulated Drive, 14 Turntable, 15 Booster. |
| 256 | Compressor Sustain | 0.0 | 10.0 | 1.7999999523162842 | no | 0.0 to 10.0 | Yamaha Multi FX | no | no | Yamaha Multi FX Compressor Sustain control. |
| 257 | Distortion | 0.0 | 2.0 | 1.0 | yes | Off, Clean 1, Crunch 1 | Yamaha Multi FX | no | no | Yamaha Multi FX Distortion control. |
| 258 | Drive | 0.0 | 10.0 | 1.7999999523162842 | no | 0.0 to 10.0 | Yamaha Multi FX | no | no | Yamaha Multi FX Drive control. |
| 259 | Pre-EQ | 0.0 | 1.0 | 0.0 | yes | Pre-EQ A, Pre-EQ B | Yamaha Multi FX | no | no | Yamaha Multi FX Pre-EQ control. |
| 260 | Tone | 0.0 | 10.0 | 1.5 | no | 0.0 to 10.0 | Yamaha Multi FX | no | no | Yamaha Multi FX Tone control. |
| 261 | Presence | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Yamaha Multi FX | no | no | Yamaha Multi FX Presence control. |
| 262 | Speaker | 0.0 | 2.0 | 1.0 | yes | Off, Speaker A, Speaker B | Yamaha Multi FX | no | no | Yamaha Multi FX Speaker control. |
| 263 | Delay | 0.0 | 2.0 | 1.0 | yes | Off, Stereo Echo A, Mono Delay A | Yamaha Multi FX | no | no | Yamaha Multi FX Delay control. |
| 264 | Delay Control | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Yamaha Multi FX | no | no | Yamaha Multi FX Delay Control control. |
| 265 | Delay Time | 0.0 | 127.0 | 48.0 | yes | 0 to 127 | Yamaha Multi FX | no | no | Yamaha Multi FX Delay Time control. |
| 266 | Output Level | 0.0 | 127.0 | 109.0 | yes | 0 to 127 | Yamaha Multi FX | no | no | Yamaha Multi FX Output Level control. |
| 512 | Panning | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Panning: where the chorus puts its two sounds: at 0 both are on both sides, at 10 the direct sound is left and the modulated one right. Nothing with Chorus off. |
| 513 | Volume | 0.0 | 10.0 | 6.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Volume: the volume control before the tone controls; 0 is silent. |
| 514 | Distortion | 0.0 | 10.0 | 0.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Distortion: the drive of the distortion stage; at 0 the stage is out of the path. |
| 515 | Bass | 0.0 | 10.0 | 10.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Bass: the bass control. |
| 516 | Middle | 0.0 | 10.0 | 4.5 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Middle: the middle control. |
| 517 | Treble | 0.0 | 10.0 | 4.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Treble: the treble control. |
| 518 | High Treble | 0.0 | 10.0 | 7.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo High Treble: the brightness above the treble control; on the Yamaha model it works across the volume control, so it does most at low volumes. |
| 519 | Speaker | 0.0 | 10.0 | 8.0 | yes | Off, 4x12 A, 2x12 A, 1x12, 4x10, 2x12 B, 4x12 B, 4x12 C, 2x12 C, 2x12 D, 1x8 | Clean Combo | no | no | Clean Combo Speaker: the cabinet; each model has its own ten. |
| 520 | Speaker Air | 0.0 | 2.0 | 0.0 | yes | 0, 1, 2 | Clean Combo | no | no | Clean Combo Speaker Air: the level of the cabinet's early reflections. |
| 521 | Mic Position | 0.0 | 1.0 | 0.0 | yes | Center, Edge | Clean Combo | no | no | Clean Combo Mic Position: the microphone before the cone's centre or its edge. |
| 522 | Chorus | 0.0 | 2.0 | 0.0 | yes | Off, Chorus, Vibrato | Clean Combo | no | no | Clean Combo Chorus: the modulation after the cabinet: a slow chorus of fixed speed or a vibrato. |
| 523 | Vib Speed | 0.0 | 10.0 | 7.5 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Vib Speed: the vibrato's speed, about 2 to 10 Hz; the chorus ignores it. |
| 524 | Depth | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Clean Combo | no | no | Clean Combo Depth: how far the chorus or the vibrato bends. |
| 525 | Output Level | 0.0 | 127.0 | 84.0 | yes | 0 to 127 | Clean Combo | no | no | Clean Combo Output Level: the level after the amplifier, with the square of the value. |
| 768 | Sample Rate | 344.53125 | 44100.0 | 14700.0 | no | 345 Hz to 44100 Hz | Lo-Fi | no | no | Lo-Fi Sample Rate: how often the sound is sampled; between samples it is held. 44100 Hz holds nothing. |
| 769 | Word Length | 1.0 | 127.0 | 100.0 | yes | 1 to 127 | Lo-Fi | no | no | Lo-Fi Word Length: how coarse the converter is: 1 is the coarsest, 127 clean. The Yamaha model limits how fast the signal may move, the Oscairn one rounds it. |
| 770 | Output Level | -6.0 | 36.0 | -1.0 | no | -6 dB to 36 dB | Lo-Fi | no | no | Lo-Fi Output Level: the level of the processed signal. |
| 771 | Low-pass Cutoff | 63.0 | 20000.0 | 14000.0 | no | 63 Hz to 20000 Hz | Lo-Fi | no | no | Lo-Fi Low-pass Cutoff: the low-pass ahead of the converter. |
| 772 | Filter Type | 0.0 | 5.0 | 1.0 | yes | Thru, Power Bass, Radio, Telephone, Clean, Low | Lo-Fi | no | no | Lo-Fi Filter Type: the tone of the processed signal. |
| 773 | Resonance | 1.0 | 12.0 | 12.0 | no | 1.0 to 12.0 | Lo-Fi | no | no | Lo-Fi Resonance: the low-pass's peak. |
| 774 | Bit Assign | 0.0 | 6.0 | 0.0 | yes | 0, 1, 2, 3, 4, 5, 6 | Lo-Fi | no | no | Lo-Fi Bit Assign: makes the converter finer by a factor of two per step. |
| 775 | Emphasis | 0.0 | 1.0 | 1.0 | yes | Off, On | Lo-Fi | no | no | Lo-Fi Emphasis: raises the treble ahead of the converter and lowers it after. |
| 776 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Lo-Fi | no | no | Lo-Fi Mix: dry (-63) to processed (63). |
| 777 | Input Mode | 0.0 | 1.0 | 1.0 | yes | Mono, Stereo | Lo-Fi | no | no | Lo-Fi Input Mode: whether the processed signal starts from both sides' mean. |
| 1024 | High-pass Frequency | 500.0 | 16000.0 | 3200.0 | no | 500 Hz to 16000 Hz | Harmonic Enhancer | no | no | Harmonic Enhancer High-pass Frequency: where the treble that makes the harmonics begins. |
| 1025 | Drive | 0.0 | 127.0 | 10.0 | yes | 0 to 127 | Harmonic Enhancer | no | no | Harmonic Enhancer Drive: how hard that treble is driven; 0 is silent. |
| 1026 | Mix Level | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Harmonic Enhancer | no | no | Harmonic Enhancer Mix Level: how much of it is added to the untouched signal. |
| 1280 | Gain Boost | 0.0 | 1.0 | 0.0 | yes | Off, On | Scooped Combo | no | no | Scooped Combo Gain Boost: more gain before the power stage. |
| 1281 | Volume | 0.0 | 10.0 | 3.7 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Volume: the volume control, which also drives the power stage; 0 is silent. |
| 1282 | Low Cut | 0.0 | 10.0 | 3.0 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Low Cut: how much of the lows is taken out. |
| 1283 | Mid Cut | 0.0 | 10.0 | 7.0 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Mid Cut: how deep the band below is cut. |
| 1284 | Mid Width | 0.0 | 10.0 | 4.2 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Mid Width: how wide the cut band is. |
| 1285 | Mid Sweep | 0.0 | 10.0 | 6.0 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Mid Sweep: where the cut band is, up to about 1.5 kHz. |
| 1286 | High Cut | 0.0 | 10.0 | 2.5 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo High Cut: how much of the highs is taken out. |
| 1287 | Balance | 0.0 | 10.0 | 3.1 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Balance: the lows against the highs; even at 5. |
| 1288 | Presence | 0.0 | 10.0 | 8.5 | no | 0.0 to 10.0 | Scooped Combo | no | no | Scooped Combo Presence: the highs of the power stage. |
| 1289 | Speaker | 0.0 | 10.0 | 1.0 | yes | Off, 4x12 A, 2x12 A, 1x12, 4x10, 2x12 B, 4x12 B, 4x12 C, 2x12 C, 2x12 D, 1x8 | Scooped Combo | no | no | Scooped Combo Speaker: the cabinet; each model has its own ten. |
| 1290 | Speaker Air | 0.0 | 2.0 | 2.0 | yes | 0, 1, 2 | Scooped Combo | no | no | Scooped Combo Speaker Air: the level of the cabinet's early reflections. |
| 1291 | Mic Position | 0.0 | 1.0 | 1.0 | yes | Center, Edge | Scooped Combo | no | no | Scooped Combo Mic Position: the microphone before the cone's centre or its edge. |
| 1292 | Output Level | 0.0 | 127.0 | 80.0 | yes | 0 to 127 | Scooped Combo | no | no | Scooped Combo Output Level: the level after the amplifier, with the square of the value. |
| 1536 | Mode | 0.0 | 1.0 | 0.0 | yes | Bright, Top Boost | Two-Channel Combo | no | no | Two-Channel Combo Mode: Top Boost gives the brilliant channel more gain and its Bass and Treble controls. |
| 1537 | Normal | 0.0 | 10.0 | 3.6 | no | 0.0 to 10.0 | Two-Channel Combo | no | no | Two-Channel Combo Normal: the normal channel's volume. |
| 1538 | Brilliant | 0.0 | 10.0 | 7.0 | no | 0.0 to 10.0 | Two-Channel Combo | no | no | Two-Channel Combo Brilliant: the brilliant channel's volume. |
| 1539 | Bass | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Two-Channel Combo | no | no | Two-Channel Combo Bass: the brilliant channel's bass; Top Boost only. |
| 1540 | Treble | 0.0 | 10.0 | 6.2 | no | 0.0 to 10.0 | Two-Channel Combo | no | no | Two-Channel Combo Treble: the brilliant channel's treble; Top Boost only. |
| 1541 | Cut | 0.0 | 10.0 | 0.0 | no | 0.0 to 10.0 | Two-Channel Combo | no | no | Two-Channel Combo Cut: how much of both channels' highs is taken out. |
| 1542 | Speaker | 0.0 | 10.0 | 2.0 | yes | Off, 4x12 A, 2x12 A, 1x12, 4x10, 2x12 B, 4x12 B, 4x12 C, 2x12 C, 2x12 D, 1x8 | Two-Channel Combo | no | no | Two-Channel Combo Speaker: the cabinet; each model has its own ten. |
| 1543 | Speaker Air | 0.0 | 2.0 | 2.0 | yes | 0, 1, 2 | Two-Channel Combo | no | no | Two-Channel Combo Speaker Air: the level of the cabinet's early reflections. |
| 1544 | Mic Position | 0.0 | 1.0 | 1.0 | yes | Center, Edge | Two-Channel Combo | no | no | Two-Channel Combo Mic Position: the microphone before the cone's centre or its edge. |
| 1545 | Output Level | 0.0 | 127.0 | 80.0 | yes | 0 to 127 | Two-Channel Combo | no | no | Two-Channel Combo Output Level: the level after the amplifier, with the square of the value. |
| 1792 | Character | 0.0 | 2.0 | 2.0 | yes | Crunch, Hi-Gain, Lead | Lead Stack | no | no | Lead Stack Character: how much gain the preamp has. |
| 1793 | Preamp | 0.0 | 10.0 | 1.3 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Preamp: the drive of the preamp; 0 is silent. |
| 1794 | Tone Shift | 0.0 | 2.0 | 1.0 | yes | Normal, Loose, Tight | Lead Stack | no | no | Lead Stack Tone Shift: where the tone controls work, and how much low end is left. |
| 1795 | Bass | 0.0 | 10.0 | 2.1 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Bass: the bass control. |
| 1796 | Middle | 0.0 | 10.0 | 3.1 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Middle: the middle control. |
| 1797 | Treble | 0.0 | 10.0 | 2.4 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Treble: the treble control. |
| 1798 | Presence | 0.0 | 10.0 | 0.0 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Presence: the highs of the power stage. |
| 1799 | Master | 0.0 | 10.0 | 8.0 | no | 0.0 to 10.0 | Lead Stack | no | no | Lead Stack Master: the level into the power stage; 0 is silent. |
| 1800 | Speaker | 0.0 | 10.0 | 6.0 | yes | Off, 4x12 A, 2x12 A, 1x12, 4x10, 2x12 B, 4x12 B, 4x12 C, 2x12 C, 2x12 D, 1x8 | Lead Stack | no | no | Lead Stack Speaker: the cabinet; each model has its own ten. |
| 1801 | Speaker Air | 0.0 | 2.0 | 0.0 | yes | 0, 1, 2 | Lead Stack | no | no | Lead Stack Speaker Air: the level of the cabinet's early reflections. |
| 1802 | Mic Position | 0.0 | 1.0 | 0.0 | yes | Center, Edge | Lead Stack | no | no | Lead Stack Mic Position: the microphone before the cone's centre or its edge. |
| 1803 | Output Level | 0.0 | 127.0 | 84.0 | yes | 0 to 127 | Lead Stack | no | no | Lead Stack Output Level: the level after the amplifier, with the square of the value. |
| 2048 | Compressor | 0.0 | 1.0 | 1.0 | yes | Off, On | Stereo Preamp | no | no | Stereo Preamp Compressor: the compressor before everything else. |
| 2049 | Sustain | 0.0 | 10.0 | 3.2 | no | 0.0 to 10.0 | Stereo Preamp | no | no | Stereo Preamp Sustain: how much it compresses. |
| 2050 | Comp Level | 0.0 | 10.0 | 6.4 | no | 0.0 to 10.0 | Stereo Preamp | no | no | Stereo Preamp Comp Level: the level after the compressor. |
| 2051 | Distortion | 1.0 | 7.0 | 4.0 | yes | Overdrive, Distortion 1, Distortion 2, Clean, Crunch, Hi-Gain, Modern | Stereo Preamp | no | no | Stereo Preamp Distortion: the kind of distortion. |
| 2052 | Drive | 0.0 | 10.0 | 2.5 | no | 0.0 to 10.0 | Stereo Preamp | no | no | Stereo Preamp Drive: how hard it is driven. |
| 2053 | Pre-EQ | 0.0 | 8.0 | 8.0 | yes | High Boost, Mid Boost, Mid Cut 1, Mid Cut 2, Mid Cut 3, Low Cut 1, Low Cut 2, High Cut, High/Low | Stereo Preamp | no | no | Stereo Preamp Pre-EQ: the filter before the distortion. |
| 2054 | Tone | 0.0 | 10.0 | 5.6 | no | 0.0 to 10.0 | Stereo Preamp | no | no | Stereo Preamp Tone: moves the pre-EQ's bands. |
| 2055 | Presence | 0.0 | 10.0 | 4.6 | no | 0.0 to 10.0 | Stereo Preamp | no | no | Stereo Preamp Presence: the highs after the distortion. |
| 2056 | Speaker | 0.0 | 12.0 | 0.0 | yes | Off, Stack, Twin, Tweed, Oldies, Modern, Mean, Soft, Small, Dip 1, Dip 2, Metal, Light | Stereo Preamp | no | no | Stereo Preamp Speaker: the speaker filter. |
| 2057 | Output Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Stereo Preamp | no | no | Stereo Preamp Output Level: the level after the preamp, with the square of the value. |
| 2304 | Overdrive | 0.0 | 100.0 | 13.0 | no | 0 % to 100 % | Amp Simulator | no | no | Amp Simulator Overdrive: how hard the device is driven. |
| 2305 | Device | 0.0 | 4.0 | 3.0 | yes | Transistor, Vintage Tube, Distortion 1, Distortion 2, Fuzz | Amp Simulator | no | no | Amp Simulator Device: what distorts. |
| 2306 | Speaker | 0.0 | 5.0 | 0.0 | yes | Flat, Stack, Combo, Twin, Radio, Megaphone | Amp Simulator | no | no | Amp Simulator Speaker: the speaker. |
| 2307 | Presence | -10.0 | 10.0 | 7.0 | yes | -10 to 10 | Amp Simulator | no | no | Amp Simulator Presence: more or less of the highs; 0 leaves them. |
| 2308 | Output Level | 0.0 | 100.0 | 28.0 | no | 0 % to 100 % | Amp Simulator | no | no | Amp Simulator Output Level: the level of the amplifier, with the square of the value. |
| 2309 | Mix | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Amp Simulator | no | no | Amp Simulator Mix: the dry sound at -63, the amplifier at 63, both alike at 0. |
| 2560 | Overdrive | 0.0 | 100.0 | 9.0 | no | 0 % to 100 % | Comp Distortion Delay | no | no | Comp Distortion Delay Overdrive: how hard the device is driven. |
| 2561 | Device | 0.0 | 4.0 | 1.0 | yes | Transistor, Vintage Tube, Distortion 1, Distortion 2, Fuzz | Comp Distortion Delay | no | no | Comp Distortion Delay Device: what distorts. |
| 2562 | Speaker | 0.0 | 5.0 | 3.0 | yes | Flat, Stack, Combo, Twin, Radio, Megaphone | Comp Distortion Delay | no | no | Comp Distortion Delay Speaker: the speaker the sound comes from. |
| 2563 | Presence | -10.0 | 10.0 | 10.0 | yes | -10 to 10 | Comp Distortion Delay | no | no | Comp Distortion Delay Presence: the highs of the speaker. |
| 2564 | Output Level | 0.0 | 100.0 | 35.0 | no | 0 % to 100 % | Comp Distortion Delay | no | no | Comp Distortion Delay Output Level: the distorted sound's level, with the square of the value. |
| 2565 | Compress | -48.0 | -6.0 | -6.0 | no | -48 dB to -6 dB | Comp Distortion Delay | no | no | Comp Distortion Delay Compress: the level the compressor ahead of the drive acts from. |
| 2566 | Delay L | 0.10000000149011612 | 1638.300048828125 | 68.4000015258789 | no | 0.1 ms to 1638.3 ms | Comp Distortion Delay | no | no | Comp Distortion Delay Delay L: when the left side hears the echo. |
| 2567 | Delay R | 0.10000000149011612 | 1638.300048828125 | 102.5 | no | 0.1 ms to 1638.3 ms | Comp Distortion Delay | no | no | Comp Distortion Delay Delay R: when the right side hears the echo. |
| 2568 | Feedback Time | 0.10000000149011612 | 1638.300048828125 | 102.5 | no | 0.1 ms to 1638.3 ms | Comp Distortion Delay | no | no | Comp Distortion Delay Feedback Time: how far the repeats lie apart. |
| 2569 | Feedback | -63.0 | 63.0 | 15.0 | yes | -63 to 63 | Comp Distortion Delay | no | no | Comp Distortion Delay Feedback: how much goes round again; negative turns it over. |
| 2570 | High Damp | 0.10000000149011612 | 1.0 | 0.800000011920929 | no | 0.1 to 1.0 | Comp Distortion Delay | no | no | Comp Distortion Delay High Damp: the highs in each repeat; lower dies away darker. |
| 2571 | Delay Mix | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Comp Distortion Delay | no | no | Comp Distortion Delay Delay Mix: the echoes' level beside the distorted sound. |
| 2572 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Comp Distortion Delay | no | no | Comp Distortion Delay Mix: dry (-63) to effect (63). |
| 2816 | Overdrive | 0.0 | 100.0 | 24.0 | no | 0 % to 100 % | Comp Distortion | no | no | Comp Distortion Overdrive: how hard the clipper is driven. |
| 2817 | Edge | 0.0 | 127.0 | 112.0 | yes | 0 to 127 | Comp Distortion | no | no | Comp Distortion Edge: how sharply it clips, from soft to hard. |
| 2818 | Threshold | -48.0 | -6.0 | -34.0 | no | -48 dB to -6 dB | Comp Distortion | no | no | Comp Distortion Threshold: the level the compressor ahead of the drive acts from. |
| 2819 | Ratio | 1.0 | 20.0 | 1.0 | no | 1.0 to 20.0 | Comp Distortion | no | no | Comp Distortion Ratio: how much it compresses above that; 1 leaves the level alone. |
| 2820 | Attack | 1.0 | 40.0 | 8.0 | no | 1 ms to 40 ms | Comp Distortion | no | no | Comp Distortion Attack: how fast it takes hold. |
| 2821 | Release | 10.0 | 680.0 | 85.0 | no | 10 ms to 680 ms | Comp Distortion | no | no | Comp Distortion Release: how fast it lets go. |
| 2822 | EQ Low Freq | 32.0 | 2000.0 | 160.0 | no | 32 Hz to 2000 Hz | Comp Distortion | no | no | Comp Distortion EQ Low Freq: the low shelf's frequency. |
| 2823 | EQ Low Gain | -12.0 | 12.0 | 4.0 | no | -12.0 dB to 12.0 dB | Comp Distortion | no | no | Comp Distortion EQ Low Gain: the low shelf's gain. |
| 2824 | EQ Mid Freq | 100.0 | 10000.0 | 2000.0 | no | 100 Hz to 10000 Hz | Comp Distortion | no | no | Comp Distortion EQ Mid Freq: the mid band's frequency. |
| 2825 | EQ Mid Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Comp Distortion | no | no | Comp Distortion EQ Mid Gain: the mid band's gain. |
| 2826 | EQ Mid Q | 0.10000000149011612 | 12.0 | 0.699999988079071 | no | 0.1 to 12.0 | Comp Distortion | no | no | Comp Distortion EQ Mid Q: how narrow the mid band is. |
| 2827 | Low-pass Cutoff | 1000.0 | 20000.0 | 5000.0 | no | 1000 Hz to 20000 Hz | Comp Distortion | no | no | Comp Distortion Low-pass Cutoff: the highs left after the drive. |
| 2828 | Output Level | 0.0 | 100.0 | 63.0 | no | 0 % to 100 % | Comp Distortion | no | no | Comp Distortion Output Level: the distorted sound's level. |
| 2829 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Comp Distortion | no | no | Comp Distortion Mix: dry (-63) to effect (63). |
| 3072 | Sample Rate | 758.2999877929688 | 44100.0 | 38905.8984375 | no | 758 Hz to 44100 Hz | Bit Crusher | no | no | Bit Crusher Sample Rate: how often the sound is sampled; with Mid/Side, its middle. |
| 3073 | Bits | 1.0 | 16.0 | 14.0 | yes | 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 | Bit Crusher | no | no | Bit Crusher Bits: how finely each sample is measured; with Mid/Side, the middle's. |
| 3074 | Crush Type | 0.0 | 1.0 | 0.0 | yes | Soft, Hard | Bit Crusher | no | no | Bit Crusher Crush Type: how the levels are rounded: Soft towards silence, Hard to the nearest. |
| 3075 | Input Level | -19.5 | 12.0 | 0.0 | no | -19.5 dB to 12.0 dB | Bit Crusher | no | no | Bit Crusher Input Level: the level into the crusher. |
| 3076 | Mid/Side | 0.0 | 1.0 | 0.0 | yes | Off, On | Bit Crusher | no | no | Bit Crusher Mid/Side: crushes the middle and the sides apart, not left and right. |
| 3077 | Side Sample Rate | 758.2999877929688 | 44100.0 | 3626.60009765625 | no | 758 Hz to 44100 Hz | Bit Crusher | no | no | Bit Crusher Side Sample Rate: the sides' own sample rate. |
| 3078 | Side Bits | 1.0 | 16.0 | 7.0 | yes | 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 | Bit Crusher | no | no | Bit Crusher Side Bits: the sides' own bits. |
| 3079 | Rate Link | -1.0 | 1.0 | 0.9599999785423279 | no | -1.00 to 1.00 | Bit Crusher | no | no | Bit Crusher Rate Link: how far the sides' sample rate follows the middle's; below 0 it goes the other way. |
| 3080 | Bits Link | -1.0 | 1.0 | 0.9599999785423279 | no | -1.00 to 1.00 | Bit Crusher | no | no | Bit Crusher Bits Link: how far the sides' bits follow the middle's; below 0 they go the other way. |
| 3081 | Output Level | -19.5 | 12.0 | 0.0 | no | -19.5 dB to 12.0 dB | Bit Crusher | no | no | Bit Crusher Output Level: the crushed sound's level. |
| 3082 | Mix | -63.0 | 63.0 | -27.0 | yes | -63 to 63 | Bit Crusher | no | no | Bit Crusher Mix: dry (-63) to effect (63). |
| 3328 | Fold | 0.0 | 100.0 | 39.5 | no | 0.0 % to 100.0 % | Wave Folder | no | no | Wave Folder Fold: how many times a loud wave is folded back. |
| 3329 | Curve | 0.0 | 1.0 | 1.0 | yes | Soft, Hard | Wave Folder | no | no | Wave Folder Curve: how sharp the folds are. |
| 3330 | LFO Speed | 0.009999999776482582 | 1400.0 | 286.3999938964844 | no | 0.01 Hz to 1400.00 Hz | Wave Folder | no | no | Wave Folder LFO Speed: how fast the LFO moves Fold; it reaches audio rates. |
| 3331 | LFO Depth | 0.0 | 100.0 | 0.0 | no | 0 % to 100 % | Wave Folder | no | no | Wave Folder LFO Depth: how far the LFO moves Fold. |
| 3332 | LFO Shape | -50.0 | 50.0 | 27.0 | yes | -50 to 50 | Wave Folder | no | no | Wave Folder LFO Shape: the LFO's wave: 0 a triangle, towards either end a saw. |
| 3333 | Sequencer Depth | 0.0 | 100.0 | 0.0 | no | 0 % to 100 % | Wave Folder | no | no | Wave Folder Sequencer Depth: how far the step sequencer moves Fold. |
| 3334 | Sequencer Clock | 0.0 | 15.0 | 11.0 | yes | 1/8, 3/32, 1/12, 1/16, 3/64, 1/24, 1/32, 3/128, 1/48, 1/64, 1/80, 1/96, 1/112, 1/128, 1/144, 1/160 | Wave Folder | no | no | Wave Folder Sequencer Clock: the length of a step, in parts of a whole note at the host's tempo. |
| 3335 | Sequencer Pattern | 0.0 | 9.0 | 9.0 | yes | A, B, C, D, E, F, G, H, I, J | Wave Folder | no | no | Wave Folder Sequencer Pattern: which steps move it. |
| 3336 | Pattern Variation | 0.0 | 100.0 | 34.0 | no | 0 % to 100 % | Wave Folder | no | no | Wave Folder Pattern Variation: how far the pattern moves from its first form to its last. |
| 3337 | Input Level | -40.0 | 20.0 | -0.5 | no | -40.0 dB to 20.0 dB | Wave Folder | no | no | Wave Folder Input Level: the level into the folder. |
| 3338 | Output Level | -40.0 | 20.0 | 0.0 | no | -40.0 dB to 20.0 dB | Wave Folder | no | no | Wave Folder Output Level: the folded sound's level. |
| 3339 | Mix | 0.0 | 100.0 | 100.0 | no | 0 % to 100 % | Wave Folder | no | no | Wave Folder Mix: dry (0) to folded (100). |
| 3584 | Drive | 0.0 | 100.0 | 15.0 | no | 0 % to 100 % | Modulated Drive | no | no | Modulated Drive Drive: how hard the sound is driven into coarse levels. |
| 3585 | EQ Freq | 100.0 | 10000.0 | 4000.0 | no | 100 Hz to 10000 Hz | Modulated Drive | no | no | Modulated Drive EQ Freq: the frequency of the peak before the drive. |
| 3586 | EQ Gain | -12.0 | 12.0 | 0.0 | no | -12.0 dB to 12.0 dB | Modulated Drive | no | no | Modulated Drive EQ Gain: the peak's gain. |
| 3587 | EQ Q | 1.0 | 12.0 | 1.0 | no | 1.0 to 12.0 | Modulated Drive | no | no | Modulated Drive EQ Q: how narrow the peak is. |
| 3588 | Low-pass Cutoff | 1000.0 | 20000.0 | 20000.0 | no | 1000 Hz to 20000 Hz | Modulated Drive | no | no | Modulated Drive Low-pass Cutoff: the highs left after the drive. |
| 3589 | Resonance | 1.0 | 12.0 | 1.0 | no | 1.0 to 12.0 | Modulated Drive | no | no | Modulated Drive Resonance: the peak at that cutoff. |
| 3590 | Mod Speed | 0.0 | 317.6199951171875 | 0.07999999821186066 | no | 0.00 Hz to 317.62 Hz | Modulated Drive | no | no | Modulated Drive Mod Speed: how often the short delay is swept; it reaches audio rates. |
| 3591 | Mod Depth | 0.0 | 10.0 | 10.0 | no | 0.0 to 10.0 | Modulated Drive | no | no | Modulated Drive Mod Depth: how far the delay is swept. |
| 3592 | Feedback | -63.0 | 63.0 | -10.0 | yes | -63 to 63 | Modulated Drive | no | no | Modulated Drive Feedback: how much of the delayed sound goes round again; negative turns it over. |
| 3593 | Mod Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Modulated Drive | no | no | Modulated Drive Mod Mix: the driven sound at -63, the delayed one at 63. |
| 3594 | Tremolo Speed | 0.0 | 39.70249938964844 | 0.6299999952316284 | no | 0.00 Hz to 39.70 Hz | Modulated Drive | no | no | Modulated Drive Tremolo Speed: how fast the delayed sound's level moves. |
| 3595 | Tremolo Depth | 0.0 | 100.0 | 19.0 | no | 0 % to 100 % | Modulated Drive | no | no | Modulated Drive Tremolo Depth: how far it moves. |
| 3596 | Mix | -63.0 | 63.0 | -50.0 | yes | -63 to 63 | Modulated Drive | no | no | Modulated Drive Mix: dry (-63) to effect (63). |
| 3840 | Click Density | 0.0 | 5.0 | 0.0 | yes | 0, 1, 2, 3, 4, 5 | Turntable | no | no | Turntable Click Density: how often a click comes. |
| 3841 | Click Level | 0.0 | 100.0 | 0.0 | no | 0 % to 100 % | Turntable | no | no | Turntable Click Level: the clicks' level. |
| 3842 | Noise Tone | 0.0 | 6.0 | 3.0 | yes | 0, 1, 2, 3, 4, 5, 6 | Turntable | no | no | Turntable Noise Tone: the surface noise, from mostly hiss to mostly crackle; it gets louder. |
| 3843 | Noise Mod Speed | 0.0 | 39.70249938964844 | 0.20000000298023224 | no | 0.00 Hz to 39.70 Hz | Turntable | no | no | Turntable Noise Mod Speed: how fast the crackle comes and goes. |
| 3844 | Noise Mod Depth | 0.0 | 100.0 | 57.0 | no | 0 % to 100 % | Turntable | no | no | Turntable Noise Mod Depth: how far it does. |
| 3845 | Send to Noise | 0.0 | 100.0 | 3.0 | no | 0 % to 100 % | Turntable | no | no | Turntable Send to Noise: how much the sound itself makes the noise crackle. |
| 3846 | Noise Low-pass | 1000.0 | 20000.0 | 8000.0 | no | 1000 Hz to 20000 Hz | Turntable | no | no | Turntable Noise Low-pass: the highs left in the noise. |
| 3847 | Noise Resonance | 1.0 | 12.0 | 1.5 | no | 1.0 to 12.0 | Turntable | no | no | Turntable Noise Resonance: the peak at that cutoff. |
| 3848 | Noise Level | 0.0 | 100.0 | 16.0 | no | 0 % to 100 % | Turntable | no | no | Turntable Noise Level: the surface noise's level; it is heard without any sound too. |
| 3849 | Dry Level | 0.0 | 100.0 | 100.0 | no | 0 % to 100 % | Turntable | no | no | Turntable Dry Level: the sound's own level. |
| 3850 | Dry Low-pass | 1000.0 | 20000.0 | 5600.0 | no | 1000 Hz to 20000 Hz | Turntable | no | no | Turntable Dry Low-pass: the highs left in the sound. |
| 4096 | Frequency | 20.0 | 20000.0 | 10100.0 | no | 20 Hz to 20000 Hz | Booster | no | no | Booster Frequency: where the boosted band ends or begins. |
| 4097 | Resonance | 0.0 | 100.0 | 16.0 | no | 0 % to 100 % | Booster | no | no | Booster Resonance: the peak at that frequency. |
| 4098 | Boost | 0.0 | 20.0 | 5.0 | no | 0.0 dB to 20.0 dB | Booster | no | no | Booster Boost: how much of the band is added. |
| 4099 | Band | 0.0 | 1.0 | 0.0 | yes | Low, High | Booster | no | no | Booster Band: which side of the frequency is boosted. |
| 4100 | Texture | 0.0 | 2.0 | 0.0 | yes | Retro, Standard, Modern | Booster | no | no | Booster Texture: the filter's character. |
| 4101 | Input Level | -36.0 | 24.0 | 4.5 | no | -36.0 dB to 24.0 dB | Booster | no | no | Booster Input Level: the level before it. |
| 4102 | Output Level | -40.0 | 20.0 | -10.0 | no | -40.0 dB to 20.0 dB | Booster | no | no | Booster Output Level: the level after it. |
| 4352 | Overdrive | 0.0 | 100.0 | 9.0 | no | 0 % to 100 % | Amp Simulator 2 | no | no | Amp Simulator 2 Overdrive: how hard the amplifier is driven. |
| 4353 | Voice | 0.0 | 6.0 | 3.0 | yes | Off, Stack, Combo, Tube, Crunch, High Gain, British | Amp Simulator 2 | no | no | Amp Simulator 2 Voice: which amplifier. |
| 4354 | Low-pass Cutoff | 1000.0 | 20000.0 | 14000.0 | no | 1000 Hz to 20000 Hz | Amp Simulator 2 | no | no | Amp Simulator 2 Low-pass Cutoff: the highs left after it. |
| 4355 | Output Level | 0.0 | 100.0 | 100.0 | no | 0 % to 100 % | Amp Simulator 2 | no | no | Amp Simulator 2 Output Level: the amplifier's level. |
| 4356 | Mix | -63.0 | 63.0 | 63.0 | yes | -63 to 63 | Amp Simulator 2 | no | no | Amp Simulator 2 Mix: the dry sound at -63, the amplifier at 63, both alike at 0. |
| 4608 | Channel | 0.0 | 5.0 | 4.0 | yes | 1 Raw, 1 Vintage, 1 Modern, 2 Raw, 2 Vintage, 2 Modern | High-Gain Head | no | no | High-Gain Head Channel: the preamp: two channels, each in three modes. |
| 4609 | Gain | 0.0 | 10.0 | 1.899999976158142 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Gain: how hard the preamp is driven. |
| 4610 | Bass | 0.0 | 10.0 | 2.5999999046325684 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Bass: the lows. |
| 4611 | Middle | 0.0 | 10.0 | 5.199999809265137 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Middle: the middle. |
| 4612 | Treble | 0.0 | 10.0 | 2.0 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Treble: the highs. |
| 4613 | Presence | 0.0 | 10.0 | 0.6000000238418579 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Presence: the highs in the power stage. |
| 4614 | Master | 0.0 | 10.0 | 4.0 | no | 0.0 to 10.0 | High-Gain Head | no | no | High-Gain Head Master: how hard the power stage is driven. |
| 4615 | Speaker | 0.0 | 10.0 | 7.0 | yes | Off, 4x12 A, 2x12 A, 1x12, 4x10, 2x12 B, 4x12 B, 4x12 C, 2x12 C, 2x12 D, 1x8 | High-Gain Head | no | no | High-Gain Head Speaker: the cabinet. |
| 4616 | Speaker Air | 0.0 | 2.0 | 0.0 | yes | 0, 1, 2 | High-Gain Head | no | no | High-Gain Head Speaker Air: the reflections around the cabinet. |
| 4617 | Mic Position | 0.0 | 1.0 | 0.0 | yes | Center, Edge | High-Gain Head | no | no | High-Gain Head Mic Position: where the microphone stands before the speaker. |
| 4618 | Output Level | 0.0 | 127.0 | 77.0 | yes | 0 to 127 | High-Gain Head | no | no | High-Gain Head Output Level: the level after the amplifier, with the square of the value. |
| 4864 | Compressor Sustain | 0.0 | 10.0 | 1.7999999523162842 | no | 0.0 to 10.0 | Multi-Effect Chain | no | no | Multi-Effect Chain Compressor Sustain: how much the compressor holds; 0 is off. |
| 4865 | Wah | 0.0 | 1.0 | 0.0 | yes | Off, On | Multi-Effect Chain | no | no | Multi-Effect Chain Wah: the pedal wah. |
| 4866 | Wah Pedal | 0.0 | 100.0 | 0.0 | no | 0 % to 100 % | Multi-Effect Chain | no | no | Multi-Effect Chain Wah Pedal: the pedal's position. |
| 4867 | Phaser | 0.0 | 2.0 | 0.0 | yes | Off, Standard, Wide | Multi-Effect Chain | no | no | Multi-Effect Chain Phaser: the phaser. |
| 4868 | Phaser Speed | 0.05000000074505806 | 20.0 | 0.10000000149011612 | no | 0.05 Hz to 20.00 Hz | Multi-Effect Chain | no | no | Multi-Effect Chain Phaser Speed: the phaser's speed. |
| 4869 | Distortion | 0.0 | 7.0 | 5.0 | yes | Off, Overdrive, Distortion 1, Distortion 2, Clean, Crunch, Hi-Gain, Modern | Multi-Effect Chain | no | no | Multi-Effect Chain Distortion: what distorts. |
| 4870 | Drive | 0.0 | 10.0 | 0.4000000059604645 | no | 0.0 to 10.0 | Multi-Effect Chain | no | no | Multi-Effect Chain Drive: how hard it is driven. |
| 4871 | Pre-EQ | 0.0 | 8.0 | 0.0 | yes | High Boost, Mid Boost, Mid Cut 1, Mid Cut 2, Mid Cut 3, Low Cut 1, Low Cut 2, High Cut, High/Low | Multi-Effect Chain | no | no | Multi-Effect Chain Pre-EQ: the tone ahead of it. |
| 4872 | Tone | 0.0 | 10.0 | 1.5 | no | 0.0 to 10.0 | Multi-Effect Chain | no | no | Multi-Effect Chain Tone: the tone after it. |
| 4873 | Presence | 0.0 | 10.0 | 5.0 | no | 0.0 to 10.0 | Multi-Effect Chain | no | no | Multi-Effect Chain Presence: the highs. |
| 4874 | Speaker | 0.0 | 12.0 | 2.0 | yes | Off, Stack, Twin, Tweed, Oldies, Modern, Mean, Soft, Small, Dip 1, Dip 2, Metal, Light | Multi-Effect Chain | no | no | Multi-Effect Chain Speaker: the speaker. |
| 4875 | Delay | 0.0 | 10.0 | 7.0 | yes | Off, Delay, Echo 1, Echo 2, Chorus, Delay Chorus, Stereo Delay, Stereo Echo 1, Stereo Echo 2, Stereo Chorus, Stereo Delay Chorus | Multi-Effect Chain | no | no | Multi-Effect Chain Delay: the echo or chorus at the end. |
| 4876 | Delay Control | 0.0 | 127.0 | 40.0 | yes | 0 to 127 | Multi-Effect Chain | no | no | Multi-Effect Chain Delay Control: how much of it. |
| 4877 | Delay Time | 0.0 | 127.0 | 48.0 | yes | 0 to 127 | Multi-Effect Chain | no | no | Multi-Effect Chain Delay Time: the echo's time; the chorus's speed. |
| 4878 | Output Level | 0.0 | 127.0 | 93.0 | yes | 0 to 127 | Multi-Effect Chain | no | no | Multi-Effect Chain Output Level: the level after it all. |

## Oscairn FX Vocoder (`org.oscairn.effects.vocoder`)

The vocoder has two stereo inputs: Carrier, the main one, and Modulator. It is one Type, so it has no Mode and no Type
parameter: ids start at 256, and the model (Oscairn or Yamaha Vocoder, `dsp/src/vocoder.rs`) is chosen with the picker.
Both models take the same parameters. Both inputs are summed to mono on the way to the bands, and the dry sound stays
stereo. Without a modulator the vocoded sound is silent.

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Module | Model default | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 256 | Formant Shift | -2.0 | 2.0 | 0.0 | yes | -2, -1, 0, 1, 2 | Vocoder | no | no | Vocoder Formant Shift: moves the carrier's bands by whole bands against the modulator's (`design`). |
| 257 | Formant Offset | -63.0 | 63.0 | 0.0 | yes | -63 to 63 | Vocoder | no | no | Vocoder Formant Offset: moves them in finer steps, on top of Formant Shift, by a ratio (`update`). |
| 258 | Attack | 1.0 | 200.0 | 40.0 | no | 1 ms to 200 ms | Vocoder | no | no | Vocoder Attack: how fast a band opens; the printed time is about 16 time constants (`TIMES`). |
| 259 | Release | 10.0 | 3000.0 | 340.0 | no | 10 ms to 3000 ms | Vocoder | no | no | Vocoder Release: how fast a band closes, on the same scale as Attack. |
| 260 | Modulator Gate | 0.0 | 1.0 | 1.0 | yes | Off, On | Vocoder | no | no | Vocoder Modulator Gate: On passes the highs of HPF Cutoff only while the carrier sounds (`GATE_LEVEL`). |
| 261 | HPF Cutoff | 450.0 | 16000.0 | 11000.0 | no | Thru to 16000 Hz | Vocoder | no | no | Vocoder HPF Cutoff: the modulator's sound above this passes beside the bands, so consonants stay clear; Thru passes all of it (`THRU`). |
| 262 | HPF Level | 0.0 | 127.0 | 64.0 | yes | 0 to 127 | Vocoder | no | no | Vocoder HPF Level: the level of that sound, squared; Output Level does not change it. |
| 263 | Mix | -63.0 | 63.0 | 63.0 | yes | D63>W to D<W63 | Vocoder | no | no | Vocoder Mix: equal-power balance of the carrier and the vocoded sound. |
| 264 | Modulator Level | -63.0 | 24.0 | 0.0 | no | -inf dB to 24.0 dB | Vocoder | no | no | Vocoder Modulator Level: the modulator's level into the bands and the high-pass; -inf is none. |
| 265 | Carrier Level | 0.0 | 127.0 | 127.0 | yes | 0 to 127 | Vocoder | no | no | Vocoder Carrier Level: the carrier's level into the bands; the dry sound keeps its own. |
| 266 | Noise Level | 0.0 | 127.0 | 0.0 | yes | 0 to 127 | Vocoder | no | no | Vocoder Noise Level: noise added to the carrier: all the time in Yamaha Vocoder, only while the modulator hisses in Oscairn (`Hiss`). |
| 267 | Output Level | 0.0 | 127.0 | 96.0 | yes | 0 to 127 | Vocoder | no | no | Vocoder Output Level: the level of the vocoded sound, squared. |
| 268 | Band 1 Gain | -18.0 | 18.0 | -4.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 1 Gain: the gain of band 1 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 269 | Band 2 Gain | -18.0 | 18.0 | -4.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 2 Gain: the gain of band 2 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 270 | Band 3 Gain | -18.0 | 18.0 | -4.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 3 Gain: the gain of band 3 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 271 | Band 4 Gain | -18.0 | 18.0 | -4.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 4 Gain: the gain of band 4 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 272 | Band 5 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 5 Gain: the gain of band 5 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 273 | Band 6 Gain | -18.0 | 18.0 | 0.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 6 Gain: the gain of band 6 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 274 | Band 7 Gain | -18.0 | 18.0 | 4.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 7 Gain: the gain of band 7 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 275 | Band 8 Gain | -18.0 | 18.0 | 8.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 8 Gain: the gain of band 8 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 276 | Band 9 Gain | -18.0 | 18.0 | 12.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 9 Gain: the gain of band 9 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |
| 277 | Band 10 Gain | -18.0 | 18.0 | 12.0 | no | -18.0 dB to 18.0 dB | Vocoder | no | no | Vocoder Band 10 Gain: the gain of band 10 of ten, from low to high; Oscairn's sixteen bands take theirs from the ten, by frequency (`gain`). |

## Overdrive (no plugin yet)

`dsp/src/overdrive.rs` is a kernel (Drive, Output, Mix; `PARAMS` is 3) with no CLAP plugin, so it has no
parameters and no model. The rotary's own drive parameters (21-23) are the ones that ship.

