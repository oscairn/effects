# Oscairn Rotary (`org.oscairn.rotary`)

A rotary speaker for the organ chain (organ, drive, rotary): a horn rotor and a drum rotor, a band split that sends the
high band to the horn and the low band to the drum, a Doppler delay and an amplitude pattern for each rotor at each of
two microphones, a cabinet, and a dry/wet mix. The kernel is `dsp/src/rotary.rs`, the plugin `plugin/src/rotary.rs`.

`plugin/tests/rotary_docs.rs` fails when this page and the code disagree: every parameter row (id, name, min, max,
default, unit or labels, hidden), the model defaults table, every field of `Model` and `Cabinet` with its type and
each model's value, and each measured model's tone, drive and horn speed-up laws.

Yamaha, MONTAGE, MODX, SPX and VCM are trademarks of Yamaha Corporation. Oscairn is not affiliated with or endorsed by Yamaha; the names only say which instrument's effect a mode emulates. Roland and VK are trademarks of Roland Corporation, which
is not affiliated with Oscairn and does not endorse it either.

## Parameters

| Id | Name | Min | Max | Default | Unit / labels | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Model | 0 | 255 | 0 | | yes | The fixed voicing ([Models](#models)). Chosen through the host's item picker (`oscairn.item-choice/draft-1`, picker `"model"`, type `org.oscairn.effects.rotary-model`); hidden parameter kept for legacy hosts and state compatibility. Loading one sets ids 5-13 to its values and reports them as their defaults. |
| 2 | Speed (Stop/Slow/Fast) | 0 | 2 | 1 | Stop, Slow, Fast | yes | The speed control before state version 3; it still plays, and sets Speed and Stop. |
| 3 | Horn Level | 0 | 1 | 0.8 | | no | The horn's gain into the mix. |
| 4 | Drum Level | 0 | 1 | 0.8 | | no | The drum's gain into the mix. |
| 5 | Horn Slow | 0.2 | 4 | 0.672 | Hz | no | The horn's slow speed, in revolutions per second. |
| 6 | Horn Fast | 2 | 14 | 7.056 | Hz | no | The horn's fast speed. |
| 7 | Horn Accel | 0.05 | 40 | 0.161 | s | no | The time constant of the horn's lag when it speeds up. Roland VK: here and in ids 8, 11 and 12, the time from Slow to Fast or back, at a constant rate. |
| 8 | Horn Brake | 0.05 | 40 | 0.321 | s | no | The time constant when it slows down (and at Stop). |
| 9 | Drum Slow | 0.1 | 2 | 0.6 | Hz | no | The drum's slow speed. |
| 10 | Drum Fast | 0.5 | 13 | 5.955 | Hz | no | The drum's fast speed. |
| 11 | Drum Accel | 0.05 | 40 | 4.127 | s | no | The drum's time constant speeding up. |
| 12 | Drum Brake | 0.05 | 40 | 1.371 | s | no | The drum's time constant slowing down. |
| 13 | Crossover | 200 | 2000 | 800 | Hz | no | The band split. Neutral and Custom: a second-order low-pass and high-pass at it. Yamaha VCM: the corners of its crossover filters, scaled from it. Roland VK: a first-order split. |
| 14 | Doppler | 0 | 1 | 0.7 | | no | The rotors' radii's scale, so the Doppler's depth. |
| 15 | AM | 0 | 1 | 0.7 | | no | The amplitude pattern's depth (times a model's per-rotor AM scale). |
| 16 | Mic Distance | 0.1 | 3 | 0.42 | m | no | The microphones' distance from the rotors (a fixed delay). Roland VK: nothing. |
| 17 | Mic Angle | 0 | 180 | 90 | deg | no | The angle between the two microphones. Yamaha VCM: the horn's alone; the drum is alike at both. Roland VK: its Spread, 180 the widest. |
| 18 | Tone | 0 | 1 | 0.5 | | no | Neutral and Custom: the cabinet low-pass, 1.5 kHz at 0 to 8 kHz at 1. Yamaha VCM: its tone law ([below](#laws)). Roland VK: tilts its low and high shelves. |
| 19 | Mix | 0 | 1 | 1 | | no | Dry/wet. |
| 20 | Output | -60 | 12 | 0 | dB | no | The wet signal's gain. |
| 21 | Drive | 0 | 1 | 0 | | no | The cabinet amplifier's drive, per rotor after the split. Neutral and Custom: off at 0, the curve faded in up to 1. Yamaha VCM: its drive law, between each band's crossover and speaker filters. |
| 22 | Drive Horn | 0 | 2 | 1 | | no | The horn's share of Drive. |
| 23 | Drive Rotor | 0 | 2 | 1 | | no | The drum's share of Drive. |
| 24 | Speed | 0 | 1 | 0 | Slow, Fast | no | Slow or Fast, for a pedal or the mod wheel. |
| 25 | Stop | 0 | 1 | 0 | Off, On | no | Stops both rotors (with their brake times) whatever Speed says. |
| 26 | Noise | -120 | 0 | -120 | dB | no | Yamaha VCM: the background noise, 0 dB the reference's level 127; off at -120. Neutral and Custom: none. |

## Models

Models are JSON data files of kind `org.oscairn.rotary/model`, version 1 ([schema](rotary-model.schema.json),
`plugin/src/rotary_model.rs`). Each file is validated strictly (64 KiB cap, no unknown fields, finite in-range
values, no symlinks or path traversal) before its `Model` and `Cabinet` values are handed to the `no_std` kernel.
See [models.md](models.md) for asset library discovery, user-installed models, and how the maker models are
installed or left out. A model is pure data: every number and law a model has is in its file, none is in the code.

- **Neutral**: built into the plugin (no file), the first model and the default. A generic Leslie: setBfree's default
  geometry (`b_whirl/whirl.c`, `initValues`: horn radius 19.2 cm, drum 22 cm) and the speeds and times of Herrera,
  Hanson and Abel (AES 127th Convention, 2009), with no measured cabinet. It has no value taken from any maker's
  instrument. It was the "setBfree" model before; a saved state naming that id loads Neutral.
- **Custom**: the neutral voicing the panel starts from, not a sourced one.
- **Yamaha VCM Studio**: Yamaha's VCM Rotary Speaker, type Studio (the MONTAGE M and MODX M Rotary Speaker block), as
  renders of Yamaha's Expanded Softsynth Plugin measure it ([data/measurements/vcm-rotary](../data/measurements/vcm-rotary/README.md),
  [data/measurements/vcm-rotary-gaps](../data/measurements/vcm-rotary-gaps/README.md)). At Doppler 0.7 and AM 0.7, the panel
  defaults, its depths are the measured ones. `dsp/tests/rotary_vcm.rs` compares it with the reference.
- **Yamaha VCM Classic** and **Yamaha VCM Overdrive**: the block's other two types, measured the same way: their own band
  filters, depths, horn mouths, speaker dips and noise, the Classic tone law (its `laws`), Studio's speeds, times and drive law;
  Overdrive adds a preamp before the band filters.
- **Yamaha Rotary Speaker 1**: Yamaha's Rotary Speaker 1 (type `06 20`), measured from renders of Yamaha's Expanded
  Softsynth Plugin: a stereo drum and single-mouth horn with wide Doppler radii, an 800 Hz crossover with flat horn top
  end, fast exponential horn ramps, and neutral tone.
- **Yamaha Rotary Speaker 2**: Yamaha's Rotary Speaker 2 (type `06 30`), measured the same way: a drum heard up
  to 4 kHz and alike at both microphones, a horn from 500 Hz with a strong first mouth and a weaker second one, a passive
  tone control (a corner at 1.4 kHz, 12 dB down to 20 dB up), and a drive that adds even harmonics alone, in both bands.
- **Roland VK Rotary** (package `org.oscairn.effects.roland`, `Models-Roland/`): Roland's VK Rotary, measured from renders
  of the reference ([data/measurements/roland-rotary](../data/measurements/roland-rotary/README.md)): motors that ramp at a
  constant rate, two crossed horn lines, triangle amplitude patterns. Its values are under [`Enclosure`](#enclosure-fields);
  it sets ids 5-13 to 0.7, 7, 1.8382, 1.8382, 0.6, 6, 3.7168, 1.5756 and 760.9.

### What a model sets (ids 5-13)

| Id | Name | Neutral | Custom | Yamaha VCM Studio | Yamaha VCM Classic | Yamaha VCM Overdrive | Yamaha Rotary Speaker 1 | Yamaha Rotary Speaker 2 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 5 | Horn Slow | 0.672 | 0.672 | 0.7566666666666666 (45.4 rpm) | 0.7566666666666666 | 0.7566666666666666 | 1.09 | 0.7683333333333333 (46.1 rpm) |
| 6 | Horn Fast | 7.056 | 7.056 | 6.8966666666666665 (413.8 rpm) | 6.8966666666666665 | 6.8966666666666665 | 7.4 | 6.8966666666666665 (413.8 rpm) |
| 7 | Horn Accel | 0.161 | 0.161 | 1.3736263736263734 (1 / (0.56 x 1.30)) | 1.3736263736263734 | 1.3736263736263734 | 0.5236 | 0.55 |
| 8 | Horn Brake | 0.321 | 0.321 | 0.8370302167908261 (1 / (0.919 x 1.30)) | 0.8370302167908261 | 0.8370302167908261 | 0.5096 | 0.65 |
| 9 | Drum Slow | 0.6 | 0.6 | 0.7466666666666666 (44.8 rpm) | 0.7466666666666666 | 0.7466666666666666 | 0.8 | 0.7566666666666666 (45.4 rpm) |
| 10 | Drum Fast | 5.955 | 5.955 | 6.225 (373.5 rpm) | 6.225 | 6.225 | 6.73 | 6.225 (373.5 rpm) |
| 11 | Drum Accel | 4.127 | 4.127 | 8.333333333333334 (1 / 0.12) | 8.333333333333334 | 8.333333333333334 | 2.901 | 6 |
| 12 | Drum Brake | 1.371 | 1.371 | 4.385964912280701 (1 / 0.228) | 4.385964912280701 | 4.385964912280701 | 2.754 | 3.8 |
| 13 | Crossover | 800 | 800 | 400 | 400 | 400 | 800 | 600 |

### `Model` fields

| Field | Type | Neutral | Custom | Yamaha VCM Studio | Yamaha VCM Classic | Yamaha VCM Overdrive | Yamaha Rotary Speaker 1 | Yamaha Rotary Speaker 2 | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Model.horn_radius | f64 | 0.192 | 0.2 | 0.131 | 0.01 | 0.0095 | 0.35 | 0.1605 | The horn's radius in m, times Doppler: the horn's Doppler depth. |
| Model.drum_radius | f64 | 0.22 | 0.15 | 0.1829 | 0.0568 | 0.0193 | 0.35 | 0.03363 | The drum's radius in m, times Doppler. |
| Model.horn_squarings | u32 | 0 | 0 | 2 | 2 | 2 | 0 | 2 | The horn's amplitude pattern: the cosine squared this many times (0 a cardioid, 4 a narrow opening); each of a measured cabinet's horn mouths has it. |
| Model.drum_squarings | u32 | 2 | 2 | 0 | 0 | 0 | 0 | 0 | The drum's pattern. |
| Model.cabinet_q | f64 | 0.7 | 0.7 | 0.7 | 0.7 | 0.7 | 0.7 | 0.7 | The Q of the cabinet low-pass (not used with a measured cabinet). |
| Model.cabinet | Option<Cabinet> | None | None | Some(VCM) | Some(VCM_CLASSIC) | Some(VCM_OVERDRIVE) | Some(RS1) | Some(RS2) | A measured cabinet: replaces the band split, the cabinet low-pass, the tone and the drive laws (its `laws`), and adds the second horn mouth and the noise. |
| Model.enclosure | Option<Enclosure> | None | None | None | None | None | None | None | An enclosure measured as a whole in place of all the above ([`Enclosure`](#enclosure-fields)); the Roland VK Rotary has one. |

### `Cabinet` fields

Frequencies marked "x Crossover" are ratios to the Crossover parameter; gains in dB.

| Field | Type | Yamaha VCM Studio | Yamaha VCM Classic | Yamaha VCM Overdrive | Yamaha Rotary Speaker 1 | Yamaha Rotary Speaker 2 | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Cabinet.drum_lp | f64 | 0.588 | 0.5022 | 0.537 | 0.6677 | 6.2043 | The drum band's crossover low-pass corner (second-order), x Crossover. |
| Cabinet.drum_lp_q | f64 | 0.651 | 0.8389 | 1.1112 | 0.7367 | 0.81031 | Its Q. |
| Cabinet.drum_lp1 | f64 | 0.887 | 1.7585 | 2.4363 | 18 | 1.7404 | The drum speaker's first-order low-pass, after the drive, x Crossover. |
| Cabinet.horn_hp | f64 | 1.42 | 1.75 | 1.0573 | 0.3372 | 0.5 | The horn band's crossover high-pass corner (two second-order sections), x Crossover. |
| Cabinet.horn_hp_q | f64 | 1 | 1.4 | 0.9845 | 0.4 | 0.41656 | Their Q. |
| Cabinet.horn_peak_hz | f64 | 1727 | 1526 | 1797.5 | 2787.4 | 1008 | The horn speaker's peak, Hz (after the drive). |
| Cabinet.horn_peak_q | f64 | 0.829 | 5.93 | 0.2795 | 0.4 | 0.6205 | Its Q. |
| Cabinet.horn_peak_db | f64 | 12.6 | 13.87 | 22.81 | 3.85 | 10.892 | Its gain. |
| Cabinet.horn_lp_hz | f64 | 3595 | 3215 | 4637.6 | 13984 | 3162.6 | The horn speaker's second-order low-pass, Hz. |
| Cabinet.horn_lp_q | f64 | 1.205 | 1.807 | 1.2 | 1.0184 | 1.3166 | Its Q. |
| Cabinet.drum_gain_db | f64 | 18.1 | 13.6 | 9.6 | 8.53 | 4.4509 | The drum band's gain into the mix, before Drum Level. |
| Cabinet.horn_gain_db | f64 | 7.5 | 9.5 | -2.3 | -0.82 | -4.6047 | The horn band's gain, before Horn Level. |
| Cabinet.horn_am | f64 | 1.25 | 1.1 | 1.1 | 0.68 | 0.75607 | The AM parameter's scale for the horn. |
| Cabinet.drum_am | f64 | 0.366 | 0.047 | 0.204 | 1.15 | 0.385 | The AM parameter's scale for the drum. |
| Cabinet.horn_up_delay_ms | f64 | 70 | 70 | 70 | 0 | 20 | How long the horn holds its speed after a switch upward before it starts to speed up, ms. |
| Cabinet.horn_aim_down | f64 | 0 | 0 | 0 | 0 | 0 | How far under its target the horn's lag aims when it slows down, Hz. |
| Cabinet.drum_aim_up | f64 | 0.84 | 0.84 | 0.84 | 0 | 0.5 | The drum's, speeding up. |
| Cabinet.drum_aim_down | f64 | 0.45 | 0.45 | 0.45 | 0 | 0.3 | The drum's, slowing down. |
| Cabinet.drum_mono | bool | true | true | true | false | true | The drum reaches both microphones from the first's position; Mic Angle moves the horn alone. |
| Cabinet.drum_dips | [(f64, f64, f64); 2] | [(0.0, 1.0, 0.0), (0.0, 1.0, 0.0)] | [(605.0, 8.0, -12.0), (165.0, 4.0, -5.0)] | [(605.0, 8.0, -12.0), (165.0, 4.0, -5.0)] | [(0.0, 1.0, 0.0), (0.0, 1.0, 0.0)] | [(325.8, 2.0, -2.546), (1077.0, 1.097, -5.441)] | Dips in the drum speaker's response, peak filters after its filters: (Hz, Q, dB); 0 dB is none. |
| Cabinet.horn_dip | (f64, f64, f64) | (0.0, 1.0, 0.0) | (1000.0, 4.0, -4.0) | (1000.0, 4.0, -8.0) | (0.0, 1.0, 0.0) | (673.8, 1.975, 3.067) | A dip in the horn speaker's response, the same way. |
| Cabinet.horn_second_gain | f64 | 0.96 | 0.982 | 0.888 | 0 | 0.35404 | The horn's second mouth: its gain against the first's (0: one mouth). |
| Cabinet.horn_second_delay_ms | f64 | 1.5 | 0.078 | 0.078 | 0 | 0.026146 | How much later the second mouth is heard, ms. |
| Cabinet.horn_second_angle | f64 | 211.6 | 188.9 | 186 | 180 | 240 | How far round the horn the second mouth points, degrees. |
| Cabinet.drum_drive_ceiling | f64 | 0.427 | 0.467 | 0.467 | 0.8 | 100 | Where the drum band's drive curve `u / sqrt(1 + (u / ceiling)^2)` levels out (input full scale 1). |
| Cabinet.horn_drive_ceiling | f64 | 0.62 | 0.62 | 0.62 | 0.8 | 100 | The horn band's. |
| Cabinet.drive_asymmetry | f64 | 0.947 | 0.947 | 0.947 | 1 | 1 | The curve's ceiling below zero, times the one above. |
| Cabinet.noise_lp_hz | f64 | 700 | 700 | 700 | 700 | 700 | The background noise's second-order low-pass, Hz (white noise through it, added after each band's drive). |
| Cabinet.noise_lp_q | f64 | 0.707 | 0.707 | 0.707 | 0.707 | 0.707 | Its Q. |
| Cabinet.noise_drum_rms | f64 | 0.0902 | 0.0902 | 0.17 | 0 | 0 | The noise's rms into the drum band at Noise 0 dB. |
| Cabinet.noise_horn_rms | f64 | 0.0356 | 0.0356 | 0.067 | 0 | 0 | Into the horn band. |
| Cabinet.laws | Laws | see Laws | see Laws | see Laws | see Laws | see Laws | The tone, drive and horn speed-up laws, in the file's `laws` object ([below](#laws)); a file without `laws` has `Laws::NEUTRAL`, which changes nothing. |
| Cabinet.pre_drive_db | f64 | 0 | 0 | 2 | 0 | 0 | Overdrive's preamp before the band filters: `u / sqrt(1 + u^2)` on the input over its peak envelope, its gain (dB) at the level 0.1 ... |
| Cabinet.pre_drive_power | f64 | 0 | 0 | 0.5 | 0 | 0 | ... rising with the envelope to this power (0: no preamp), its fundamental divided back out, so a tone keeps its level ... |
| Cabinet.pre_drive_out_db | f64 | 0 | 0 | 2 | 0 | 0 | ... out at this gain (dB) ... |
| Cabinet.pre_drive_expand | f64 | 0 | 0 | 0.1 | 0 | 0 | ... rising with the envelope to this power. |

### `Laws`

The laws of a measured cabinet, in the model file's `cabinet.laws` object, so that the code holds no maker's numbers.
A Tone step is 1/127 of the control (0.5 is the reference's 64).

| Field | Type | Yamaha VCM Studio | Yamaha VCM Classic | Yamaha VCM Overdrive | Yamaha Rotary Speaker 1 | Yamaha Rotary Speaker 2 | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Laws.tone_high_hz | f64 | 2023 | 2023 | 2023 | 2000 | 1388 | A first-order high shelf here ... |
| Laws.tone_high_db | f64 | 0.16 | 0.16 | 0.16 | 0 | 0.2 | ... this many dB a step over 64. |
| Laws.tone_low_hz | f64 | 213 | 213 | 213 | 200 | 1429 | A first-order low shelf here ... |
| Laws.tone_low_db | f64 | 0.1 | 0.1 | 0.1 | 0 | 0.2 | ... minus this many dB a step over 64. |
| Laws.tone_table | [[f64; 4]; 5] | [[0.3, -0.1425, 26.0, -64.0], [0.24, -0.1425, 26.0, 0.0], [0.075, 0.0, 0.0, 0.0], [0.1216, 0.1216, 15.0, 15.0], [0.1216, 0.0, 63.0, 35.0]] | [[0.0, 0.0, -64.0, -64.0], [0.0, 0.0, -32.25, -32.25], [0.0, 0.0, -0.5, -0.5], [0.0, 0.0, 31.25, 31.25], [0.0, 0.0, 63.0, 63.0]] | [[0.0, 0.0, -64.0, -64.0], [0.0, 0.0, -32.25, -32.25], [0.0, 0.0, -0.5, -0.5], [0.0, 0.0, 31.25, 31.25], [0.0, 0.0, 63.0, 63.0]] | [[0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]] | [[0.0, 0.0, -60.0, 0.0], [0.0, 0.0, -40.45, 0.0], [0.0, 0.0, 0.0, 0.0], [0.486, 0.486, 0.0, 48.6], [0.9905, 0.9905, 0.0, 99.05]] | At Tone 0, 1/4, 1/2, 3/4 and 1 (linear between) the drum's and the horn's gains as powers of ten and the high and low shelves' steps over 64; the gains against their value at step 64. Studio's is its measured tone; Classic's and Overdrive's steps are Tone's (127 x Tone - 64) and change no gain. |
| Laws.tone_whole_steps | bool | true | false | false | false | false | The shelves' steps are truncated to whole ones (Studio, as the reference's are). |
| Laws.drive_in_db | [f64; 11] | [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] | [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] | [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] | [0.0, 1.8, 3.6, 5.4, 7.2, 9.0, 10.8, 12.6, 14.4, 16.2, 18.0] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | The gain into the drive curve at Drive 0, 0.1 ... 1 (linear between). |
| Laws.drive_out_db | [f64; 11] | [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0] | [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0] | [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0] | [0.0, -1.2, -2.4, -3.6, -4.8, -6.0, -7.2, -8.4, -9.6, -10.8, -12.0] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | The gain out of it. A quiet signal comes out at the two gains' product. |
| Laws.drive_even | [f64; 11] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] | [0.0325, 0.0417, 0.0535, 0.0683, 0.0868, 0.1102, 0.1343, 0.1637, 0.1915, 0.2149, 0.2412] | How much of the input's magnitude to the power 1.25 is added to it before the band filters, at Drive 0, 0.1 ... 1: even harmonics alone. Not used with a preamp. |
| Laws.horn_up_rate | f64 | 0.997 | 0.997 | 0.997 | 1 | 1 | The horn speeding up (a measured cabinet): a second-order rise to the target, stopped there; its natural frequency times the Horn Accel time, rad. |
| Laws.horn_up_damping | f64 | 0.0395 | 0.0395 | 0.0395 | 1 | 0.5 | Its damping: the speed's change lost per radian. |
| Laws.horn_up_kick | f64 | 0.983 | 0.983 | 0.983 | 1 | 1 | The speed's change when it starts, as a fraction of the rate times the speed it leaves (none from Stop). |

`Laws::NEUTRAL` (a cabinet without `laws`): flat shelves (0 dB a step at 2000 and 200 Hz), a zero table, 0 dB in and out
of the drive curve, and a horn speed-up of rate 1, damping 0 and kick 1.

With a measured cabinet each band's drive sits between its crossover filter and its speaker's, always in the path: the
drum's and the horn's 2x paths run at every Drive (both 15 samples late), so the speaker filters shape what the drive
adds, and the curve (`u / sqrt(1 + (u / ceiling)^2)`, its ceiling the cabinet's) compresses a loud tone as the
reference does. The background noise (Noise) joins each band after its drive. The horn is heard from two mouths, each
with the model's pattern and Doppler at its own angle, the second `horn_second_delay_ms` later. Speeding up, the horn
holds its speed for `horn_up_delay_ms`, then rises as the reference's own speed does (measured through a render): a
lightly damped second-order rise whose natural frequency is `horn_up_rate` over the Horn Accel time, starting with
a change of `horn_up_kick` times that rate times the speed it leaves, and stopped at the target. Studio's tone is the measured tone law (its `tone_table`). Overdrive's preamp keeps a tone's level while its harmonics grow with the level, as the
reference's does.

Known differences from the reference (data/measurements/vcm-rotary-gaps/README.md): the horn's speed-up follows the
reference's speed within 0.06 Hz and reaches its target within 2% of the reference's time (its 70 ms start is measured
from renders, not read); the horn's pattern is the measured one's statistics (its AM harmonics and Doppler averaged over
frequency), not its shape at each frequency, and Classic's and Overdrive's 2nd-5th AM harmonics are a third under; the
drive's THD is within a factor of 2.1 of the reference's (Overdrive's preamp at Drive 0 within a factor of 1.25);
Classic's and Overdrive's band levels are within 3 dB, Studio's within 2.5.

### `Enclosure` fields

A rotary speaker measured as one enclosure, in the model file's `enclosure` object. It replaces the whole wet path; a
model has a cabinet or an enclosure, not both. The band split is first order: what is under the Crossover goes to the drum,
the rest to the horn. The horn has a delay line for each of its two mouths, each fed with some of the other's moving tap;
the drum has one, fed with its own. A tap's delay eases at both ends of its swing, and an amplitude pattern is a triangle.
Horn and Drum Accel are the time from Slow to Fast and Brake the time back; the speed changes at that constant rate from
wherever it is. Mic Distance and Noise do nothing. Drive is the plugin's own, as Neutral's.

| Field | Type | Roland VK Rotary | What it does |
| --- | --- | --- | --- |
| Enclosure.horn_lp | (f64, f64) | (3429.8, 0.7) | The horn's low-pass after the crossover, (Hz, Q). |
| Enclosure.horn_bp | (f64, f64) | (1986.9, 0.2983) | Its band-pass, 0 dB at the middle, (Hz, Q). |
| Enclosure.horn_hp | (f64, f64) | (799.66, 0.7) | Its high-pass, (Hz, Q). |
| Enclosure.horn_cut_hz | f64 | 202.94 | Its first-order low cut, Hz. |
| Enclosure.drum_peaks | [(f64, f64, f64); 2] | [(122.68, 7.9, -2.98), (500.55, 7.09, 6.02)] | The drum's two peak filters after the crossover, (Hz, Q, dB). |
| Enclosure.drum_lps | [(f64, f64); 2] | [(1987.1, 0.7), (1197.0, 0.7)] | Its two low-passes, (Hz, Q). |
| Enclosure.drum_cut_hz | f64 | 50.3 | Its first-order low cut, Hz. |
| Enclosure.horn_delay_ms | f64 | 2.01172 | The horn's moving taps: their middle delay, ms ... |
| Enclosure.horn_sweep_ms | f64 | 1.34301 | ... and how far they swing from end to end at Doppler 1, ms. |
| Enclosure.drum_delay_ms | f64 | 0.8125 | The drum's moving tap, the same way ... |
| Enclosure.drum_sweep_ms | f64 | 1.84524 | ... and its swing, ms. |
| Enclosure.horn_feedback | f64 | 0.29688 | How much of each horn mouth's tap goes into the other mouth's line. |
| Enclosure.drum_feedback | f64 | 0.5 | How much of the drum's tap goes back into its line. |
| Enclosure.horn_reflection | (f64, f64) | (2.4375, 0.20313) | A fixed reflection beside each horn tap, turning with its mouth's pattern: (ms, gain). |
| Enclosure.drum_reflection | (f64, f64) | (0.60417, 0.48) | The drum's, which does not turn. |
| Enclosure.drum_gain | f64 | 0.8 | The drum's moving tap in the mix; the horn's is 1. |
| Enclosure.horn_am | (f64, f64) | (0.675, 0.85714) | The horn's amplitude pattern, a triangle: its middle gain and its swing from end to end at AM 1. |
| Enclosure.drum_am | (f64, f64) | (0.35, 0.28571) | The drum's. |
| Enclosure.cross | f64 | 0.9 | How much of a horn mouth crosses to the other side at Mic Angle 0 (its own side keeps 2 less this). |
| Enclosure.spread | [f64; 11] | [0.0, 30.0, 45.0, 60.0, 75.0, 90.0, 105.0, 120.0, 135.0, 150.0, 180.0] | The Mic Angles, in degrees, at even steps of that crossing's fall to none. |
| Enclosure.low_db | f64 | 5 | The low shelf (400 Hz) at Tone 0.5, dB. |
| Enclosure.high_db | f64 | 3 | The high shelf (2 kHz) at Tone 0.5, dB. |
| Enclosure.tone_db | f64 | 12 | How far Tone tilts the two shelves each way, dB (this plugin's own law: the instrument has two knobs, -15 to 15 dB). |

At Doppler 0.7 and AM 0.7, the panel's defaults, the depths are the reference's. Its Spread is Mic Angle: Spread 0 to 10
are the angles of `spread`, and the reference's own default is 10, 180 degrees (the panel's 90 is Spread 5). Its levels at
their top are Horn Level 1 and Drum Level 1. What was measured, and how close the model comes, is in
[data/measurements/roland-rotary](../data/measurements/roland-rotary/README.md).
