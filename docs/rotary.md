# Oscairn Rotary (`org.oscairn.rotary`)

A rotary speaker for the organ chain (organ, drive, rotary): a horn rotor and a drum rotor, a band split that sends the
high band to the horn and the low band to the drum, a Doppler delay and an amplitude pattern for each rotor at each of
two microphones, a cabinet, and a dry/wet mix. The kernel is `dsp/src/rotary.rs`, the plugin `plugin/src/rotary.rs`.

`plugin/tests/rotary_docs.rs` fails when this page and the code disagree: every parameter row (id, name, min, max,
default, unit or labels, hidden), the model defaults table, every field of `Model` and `Cabinet` with its type and
each model's value, and the VCM tone and drive constants.

## Parameters

| Id | Name | Min | Max | Default | Unit / labels | Hidden | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Model | 0 | 2 | 0 | setBfree, Custom, Yamaha VCM | no | The fixed voicing ([Models](#models)). Loading one sets ids 5-13 to its values and reports them as their defaults. |
| 2 | Speed (Stop/Slow/Fast) | 0 | 2 | 1 | Stop, Slow, Fast | yes | The speed control before state version 3; it still plays, and sets Speed and Stop. |
| 3 | Horn Level | 0 | 1 | 0.8 | | no | The horn's gain into the mix. |
| 4 | Drum Level | 0 | 1 | 0.8 | | no | The drum's gain into the mix. |
| 5 | Horn Slow | 0.2 | 4 | 0.672 | Hz | no | The horn's slow speed, in revolutions per second. |
| 6 | Horn Fast | 2 | 14 | 7.056 | Hz | no | The horn's fast speed. |
| 7 | Horn Accel | 0.05 | 40 | 0.161 | s | no | The time constant of the horn's lag when it speeds up. |
| 8 | Horn Brake | 0.05 | 40 | 0.321 | s | no | The time constant when it slows down (and at Stop). |
| 9 | Drum Slow | 0.1 | 2 | 0.6 | Hz | no | The drum's slow speed. |
| 10 | Drum Fast | 0.5 | 13 | 5.955 | Hz | no | The drum's fast speed. |
| 11 | Drum Accel | 0.05 | 40 | 4.127 | s | no | The drum's time constant speeding up. |
| 12 | Drum Brake | 0.05 | 40 | 1.371 | s | no | The drum's time constant slowing down. |
| 13 | Crossover | 200 | 2000 | 800 | Hz | no | The band split. setBfree and Custom: a second-order low-pass and high-pass at it. Yamaha VCM: the corners of its band filters, scaled from it. |
| 14 | Doppler | 0 | 1 | 0.7 | | no | The rotors' radii's scale, so the Doppler's depth. |
| 15 | AM | 0 | 1 | 0.7 | | no | The amplitude pattern's depth (times a model's per-rotor AM scale). |
| 16 | Mic Distance | 0.1 | 3 | 0.42 | m | no | The microphones' distance from the rotors (a fixed delay). |
| 17 | Mic Angle | 0 | 180 | 90 | deg | no | The angle between the two microphones. Yamaha VCM: the horn's alone; the drum is alike at both. |
| 18 | Tone | 0 | 1 | 0.5 | | no | setBfree and Custom: the cabinet low-pass, 1.5 kHz at 0 to 8 kHz at 1. Yamaha VCM: its tone law ([below](#the-yamaha-vcm-tone-and-drive)). |
| 19 | Mix | 0 | 1 | 1 | | no | Dry/wet. |
| 20 | Output | -60 | 12 | 0 | dB | no | The wet signal's gain. |
| 21 | Drive | 0 | 1 | 0 | | no | The cabinet amplifier's drive, per rotor after the split. setBfree and Custom: off at 0, the curve faded in up to 1. Yamaha VCM: its drive law. |
| 22 | Drive Horn | 0 | 2 | 1 | | no | The horn's share of Drive. |
| 23 | Drive Rotor | 0 | 2 | 1 | | no | The drum's share of Drive. |
| 24 | Speed | 0 | 1 | 0 | Slow, Fast | no | Slow or Fast, for a pedal or the mod wheel. |
| 25 | Stop | 0 | 1 | 0 | Off, On | no | Stops both rotors (with their brake times) whatever Speed says. |

## Models

A model is fixed data in the kernel (`MODELS` in `dsp/src/rotary.rs`) plus the defaults it sets (`MODEL_DEFAULTS` in
`plugin/src/rotary.rs`). There is no model file yet: to make your own, add an entry to both arrays and a label to the
Model parameter, and list it here.

- **setBfree**: setBfree's default geometry (`b_whirl/whirl.c`, `initValues`: horn radius 19.2 cm, drum 22 cm) and its
  speeds and times (from Herrera, Hanson and Abel, AES 127th Convention, 2009).
- **Custom**: the neutral voicing the panel starts from, not a sourced one.
- **Yamaha VCM**: Yamaha's VCM Rotary Speaker, type Studio (the MONTAGE M and MODX M Rotary Speaker block), as renders
  of Yamaha's Expanded Softsynth Plugin measure it ([data/measurements/vcm-rotary](../data/measurements/vcm-rotary/README.md)).
  At Doppler 0.7 and AM 0.7, the panel defaults, its depths are the measured ones. `dsp/tests/rotary_vcm.rs` compares
  it with the reference.

### What a model sets (ids 5-13)

| Id | Name | setBfree | Custom | Yamaha VCM |
| --- | --- | --- | --- | --- |
| 5 | Horn Slow | 0.672 | 0.672 | 0.7566666666666666 (45.4 rpm) |
| 6 | Horn Fast | 7.056 | 7.056 | 6.8966666666666665 (413.8 rpm) |
| 7 | Horn Accel | 0.161 | 0.161 | 1.3736263736263734 (1 / (0.56 x 1.30)) |
| 8 | Horn Brake | 0.321 | 0.321 | 0.8370302167908261 (1 / (0.919 x 1.30)) |
| 9 | Drum Slow | 0.6 | 0.6 | 0.7466666666666666 (44.8 rpm) |
| 10 | Drum Fast | 5.955 | 5.955 | 6.225 (373.5 rpm) |
| 11 | Drum Accel | 4.127 | 4.127 | 8.333333333333334 (1 / 0.12) |
| 12 | Drum Brake | 1.371 | 1.371 | 4.385964912280701 (1 / 0.228) |
| 13 | Crossover | 800 | 800 | 400 |

### `Model` fields

| Field | Type | setBfree | Custom | Yamaha VCM | What it does |
| --- | --- | --- | --- | --- | --- |
| Model.horn_radius | f64 | 0.192 | 0.2 | 0.1193 | The horn's radius in m, times Doppler: the horn's Doppler depth. |
| Model.drum_radius | f64 | 0.22 | 0.15 | 0.1829 | The drum's radius in m, times Doppler. |
| Model.horn_squarings | u32 | 0 | 0 | 0 | The horn's amplitude pattern: the cosine squared this many times (0 a cardioid, 4 a narrow opening). |
| Model.drum_squarings | u32 | 2 | 2 | 0 | The drum's pattern. |
| Model.cabinet_q | f64 | 0.7 | 0.7 | 0.7 | The Q of the cabinet low-pass (not used with a measured cabinet). |
| Model.cabinet | Option<Cabinet> | None | None | Some(VCM) | A measured cabinet: replaces the band split, the cabinet low-pass, the tone and the drive laws. |

### `Cabinet` fields

Frequencies marked "x Crossover" are ratios to the Crossover parameter; gains in dB.

| Field | Type | Yamaha VCM | What it does |
| --- | --- | --- | --- |
| Cabinet.drum_lp | f64 | 0.588 | The drum band's second-order low-pass corner, x Crossover. |
| Cabinet.drum_lp_q | f64 | 0.651 | Its Q. |
| Cabinet.drum_lp1 | f64 | 0.887 | The drum band's first-order low-pass after it, x Crossover. |
| Cabinet.horn_hp | f64 | 1.297 | The horn band's high-pass corner (two second-order sections), x Crossover. |
| Cabinet.horn_hp_q | f64 | 0.822 | Their Q. |
| Cabinet.horn_peak_hz | f64 | 1727 | The horn's peak, Hz. |
| Cabinet.horn_peak_q | f64 | 0.829 | Its Q. |
| Cabinet.horn_peak_db | f64 | 12.6 | Its gain. |
| Cabinet.horn_lp_hz | f64 | 3595 | The horn's second-order low-pass, Hz. |
| Cabinet.horn_lp_q | f64 | 1.205 | Its Q. |
| Cabinet.drum_gain_db | f64 | 18.1 | The drum band's gain into the mix, before Drum Level. |
| Cabinet.horn_gain_db | f64 | 7.5 | The horn band's gain, before Horn Level. |
| Cabinet.horn_am | f64 | 0.93 | The AM parameter's scale for the horn. |
| Cabinet.drum_am | f64 | 0.366 | The AM parameter's scale for the drum. |
| Cabinet.horn_aim_up | f64 | 1.5 | How far past its target the horn's lag aims when it speeds up, Hz (it stops at the target). |
| Cabinet.horn_aim_down | f64 | 0 | How far under its target it aims when it slows down. |
| Cabinet.drum_aim_up | f64 | 0.84 | The drum's, speeding up. |
| Cabinet.drum_aim_down | f64 | 0.45 | The drum's, slowing down. |
| Cabinet.drum_mono | bool | true | The drum reaches both microphones from the first's position; Mic Angle moves the horn alone. |
| Cabinet.drive_scale | f64 | 0.4 | The drive's input scale into the curve, after Drive's gain: where the curve bends. |

### The Yamaha VCM tone and drive

A Tone step is 1/127 of the control (0.5 is the reference's 64).

| Constant | Value | What it does |
| --- | --- | --- |
| VCM_TONE_HIGH_HZ | 2023 | Above step 64: a first-order high shelf here ... |
| VCM_TONE_HIGH_DB | 0.16 | ... rising this many dB a step. |
| VCM_TONE_LOW_HZ | 213 | Above step 64: a first-order low shelf here ... |
| VCM_TONE_LOW_DB | 0.04 | ... falling this many dB a step. |
| VCM_TONE_DRUM_DB | 10.7 | Below step 64 the drum's band rises by this x ((64 - step) / 64) ^ VCM_TONE_DRUM_POWER dB. |
| VCM_TONE_DRUM_POWER | 1.7 | The power of that law. |
| VCM_DRIVE_IN_DB | [-9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] | The gain into the drive curve at Drive 0, 0.1 ... 1 (linear between). |
| VCM_DRIVE_OUT_DB | [9.0, 6.0, 3.0, 1.0, -0.5, -2.0, -3.0, -5.0, -7.0, -10.0, -12.0] | The gain out of it. A quiet signal comes out at the two gains' product. |

With a measured cabinet the drive curve is always in the path, so both rotors pass through the horn's 2x path and the
drum's matching delay (15 samples) at every Drive.

Known differences from the reference (data/measurements/vcm-rotary/README.md): from Drive 96 up the reference
compresses a tone more (at Drive 127 3.3 dB over Drive 0, here 8.8 dB); its horn has a richer modulation (strong 2nd
to 5th harmonics of the rotation, from paths this model does not have); the horn band's level at 630 Hz is 3.3 dB
under the reference's; Yamaha's background noise is not modeled (its level at the stored 64 is -84 dBFS).
