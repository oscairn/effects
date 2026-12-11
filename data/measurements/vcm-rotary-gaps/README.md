# Yamaha VCM Rotary Speaker, the gaps left after the first model (oscairn/effects#6, oscairn/performance-converter#17)

The reference as in [../vcm-rotary](../vcm-rotary/README.md): the VCM Rotary Speaker of Yamaha's Expanded Softsynth
Plugin for MONTAGE M, rendered offline at 44.1 kHz (2026-12-06), one AN-X part, every other effect off, Part 1's
Insertion B switched on (the rotary plays only then), the rotary's 17 parameters all written: the type's stored defaults
except what a take sets. 148 takes; the renders are not in this repository. `dsp/tests/rotary_vcm.rs` checks the model
against the numbers below.

The probe's sine at velocity 60 is 0.109 peak (-22.2 dBFS rms); the first round's tests took it as 0.153.

## The horn's speed-up

The horn alone at 3520 Hz; its rate read in 0.4 s windows: the window's complex baseband matched against the horn's
complex gain over one revolution (21 harmonics of the rotation, fitted on a steady stretch), over rates 0-15 Hz. The
reference does not overshoot: the rate rises slowly at first, faster as it goes, and stops at the target. Two
first-order lags in cascade, each with the code's coefficient c m (c 0.56, written to two places; m the Horn
Acceleration multiplier), the first aimed at twice the target and the rate stopped at the target, fit every take (one
lag aimed past the target, the first model's, misses by 0.35-1.35 Hz rms):

| Take | From (Hz) | To | m | Arrives (s) | Rate at 1/3, 2/3 of the way (s: Hz) | Model arrives |
| --- | --- | --- | --- | --- | --- | --- |
| hacc_14 | 0.756 | 6.897 | 0.21 | 12.56 | 4.19: 1.82, 8.37: 4.04 | 13.44 |
| hacc_40 | 0.756 | 6.897 | 0.62 | 4.37 | 1.46: 1.83, 2.91: 4.06 | 4.55 |
| hacc_64 | 0.756 | 6.897 | 1.00 | 2.74 | 0.91: 1.79, 1.83: 4.02 | 2.82 |
| hacc_83 | 0.756 | 6.897 | 1.30 | 2.30 | 0.77: 1.83, 1.53: 4.28 | 2.17 |
| hacc_127 | 0.756 | 6.897 | 2.00 | 1.51 | 0.50: 2.31, 1.00: 4.25 | 1.41 |
| hstop_83 | Stop | 6.897 | 1.30 | 2.34 | 0.78: 1.41, 1.56: 3.85 | 2.29 |
| hfast_1 | 0.756 | 3.490 | 1.30 | 2.00 | 0.67: 1.44, 1.33: 2.44 | 2.03 |
| hfast_127 | 0.756 | 13.627 | 1.30 | 2.34 | 0.78: 2.87, 1.56: 8.61 | 2.24 |
| hslow_127 | 1.493 | 6.897 | 1.30 | 2.00 | 0.67: 2.68, 1.33: 4.75 | 2.04 |

A speed-up after a reversal (hrev_a, hrev_b) also starts from rest. Slowing down is the first model's single lag
(1 / (0.919 m)). Classic and Overdrive speed up alike (2.79 and 2.84 s at x1.00).

## The horn's speed-up, read from the running reference (2026-12-10)

The reference's horn speed is a state it keeps between blocks; a debugger stopped its processing at every block of
a render and read it (and its targets) directly: horn alone, slow to fast at Horn Acceleration 14, 40, 64, 83 and
127, from Stop at 127, and to 13.6 Hz at 83. The state is Hz / 16 against the targets' Hz x 2048 / 32768. The rise
is not two lags: its second difference is a lightly damped second-order law aimed at the target itself, in every take
(natural frequency 0.560 x m rad/s, the code's 0.56 coefficient times the multiplier; damping 0.040 per radian;
aim 1.000 x the target), stopped at the target. It starts with a change of about the rate times the speed it leaves
(none from Stop), which is why it leaves Stop later than slow. Fitted jointly (0.5583 m, 0.0395, 0.983), it gives
the Stop and 13.6 Hz takes unfitted within 0.005 and 0.008 Hz rms; the previous law misses them by 0.33 and 0.42 Hz
rms (up to 0.96 Hz). The reference's speed 0.5-2 s into the rise and its arrival:

| Multiplier | 0.5 s | 1 s | 1.5 s | 2 s | Arrives (s) |
| --- | --- | --- | --- | --- | --- |
| x0.21 | 0.811 | 0.887 | 0.983 | 1.099 | |
| x0.62 | 0.976 | 1.372 | 1.930 | 2.633 | |
| x1.00 | 1.196 | 2.072 | 3.313 | 4.816 | |
| x1.30 | 1.413 | 2.774 | 4.652 | 6.793 | 2.029 |
| x2.00 | 2.057 | 4.789 | 6.896 | 6.896 | 1.324 |
| x2.00 from Stop | 1.030 | 3.812 | 6.896 | 6.896 | 1.431 |
| x1.30 to 13.6 Hz | 1.845 | 4.452 | 8.217 | 12.625 | |

The rise starts after the switch reaches it: fresh renders of five speed-up takes, tracked as above against the
model's renders of the same takes, put the start 50-105 ms after the switch (70 ms used). Arrival (first window within
0.03 Hz) and the tracked rate's rms difference over the first 3.5 s, the previous law and this one:

| Take | Reference arrives | Previous | Now | Rate rms, previous | Now |
| --- | --- | --- | --- | --- | --- |
| hacc_64 | 2.79 | 2.84 | 2.84 | 0.16 | 0.19 |
| hacc_127 | 1.46 | 1.60 | 1.51 | 0.31 | 0.24 |
| hstop_83 | 2.39 | 2.39 | 2.39 | 0.35 | 0.23 |
| hfast_127 | 2.34 | 2.39 | 2.34 | 0.37 | 0.41 |
| hslow_127 | 2.00 | 2.15 | 2.00 | 0.36 | 0.09 |

## The horn's modulation

The horn alone at slow with the 55 Hz saw (hpat_saw_m30, m0): each harmonic's complex gain over one revolution is
periodic in the horn's angle (the two halves of a take agree to 0.999) and varies strongly from harmonic to harmonic,
as several paths of comparable level would make it. Fitted as image sources sharing the horn's radius and directivity
(the band filter free per harmonic), two paths do most of what three or five general ones do: two mouths of equal gain
211.6 degrees apart, one heard 1.5 ms after the other (Classic and Overdrive: 189 and 186 degrees apart, 0.08 ms).
Over twelve harmonics from 1.1 to 6.9 kHz, the envelope's rotation harmonics and the Doppler as an effective radius
(c x deviation / (2 pi f rate)), L and R averaged:

| Take | AM fundamental | AM 2nd-5th (mean) | Doppler radius |
| --- | --- | --- | --- |
| hpat_saw_m30 (Studio, Mic Angle 90) | 31.1% | 22.9% | 3.74 cm |
| hpat_saw_m0 (Studio, Mic Angle 0) | 18.9% | 20.3% | |
| classic_hpat_saw_m30 | 24.7% | 23.0% | 1.18 cm |
| overdrive_hpat_saw_m30 | 23.0% | 23.4% | 1.11 cm |

The first model (one mouth, a cardioid): 49.6%, 1.4% and 8.33 cm. The model: two mouths with the cosine squared twice
as their pattern: 32.3%, 21.9%, 3.24 cm (Studio).

## Drive

A 220 Hz and a 1760 Hz sine at Stop, velocities 30, 60, 90 and 127 (0.0273, 0.109, 0.248, 0.496 peak), Drive 0-127.
The tone's level over Drive 0 and its THD (220 Hz):

| Drive | v30 | v60 | v90 | v60 THD | v90 THD |
| --- | --- | --- | --- | --- | --- |
| 48 | +2.12 | +1.83 | +1.06 | 0.35% | 1.44% |
| 64 | +3.98 | +3.39 | +1.99 | 0.74% | 2.33% |
| 80 | +6.12 | +4.95 | +3.01 | 1.57% | 3.09% |
| 96 | +7.22 | +5.21 | +2.16 | 2.38% | 6.92% |
| 112 | +7.34 | +4.37 | -0.63 | 3.34% | 12.92% |
| 127 | +7.80 | +3.28 | -2.97 | 7.28% | 17.30% |

The compression is a function of the gain into the curve times the level alone (every take on one line): the
`DrivecurveTable` gain times the sine's peak, 0.13 -> -0.34 dB, 0.53 -> -2.35, 1.22 -> -5.72, 2.77 -> -12.2. A curve
`u / sqrt(1 + (u / M)^2)` fits it within 0.27 dB rms (M 0.6165 at the input). Its harmonics come out filtered: at
Drive 127, velocity 60, the 3rd is -22.9 dB and the 5th -43.1 where the curve alone makes -15 and -26, so the drive
sits after each band's crossover filter and before its speaker's (the drum's first-order low-pass, the horn's peak
and low-pass). Mostly odd: the 2nd at -43.8 dB. The horn band (1760 Hz) compresses alike: +3.33, +5.07, +2.88 dB at
Drive 64, 96, 127, velocity 60.

## Bands

Refit against band_horn_fast and band_drum_fast with the model's own time average: the horn's high-pass at 1.42 x
Crossover (568 Hz), Q 1.0. The horn at 630 Hz: the reference +1.6 dB, the first model -1.7, the model -0.05.

## Background noise

Nothing played; level 1, 32, 48, 96, 127 at Stop and 127 at slow and fast, with Tone 0 and 127, Drive 127, each rotor
alone. The level follows the code's table t(v) = max(1, round(128 x 2^((v - 64) / 8))) (127: 30057) within 0.3 dB:
-125.2, -107.1, -95.1, -58.9 and -35.7 dBFS (L, Stop). Drive leaves it alone (-35.6 at Drive 127) and Tone moves it
(-26.6 at Tone 0): it joins after the drive and before the speakers and tone, and the rotors turn it (each rotor
alone: drum -36.1, horn -46.3 / -43.0 dBFS L / R). Spectrum at Stop, octaves 63 Hz-4 kHz re its total: -9.5, -4.4,
-4.9, -10.4, -10.2, -19.7, -30.8 dB. Classic -37.7 and Overdrive -34.0 dBFS at 127, slow (Studio -37.1).

## Classic and Overdrive

Their tone is the code's shelves across the whole range (2023 Hz, 0.16 dB a step; 213 Hz, 0.1 dB a step; Tone 0: +6.2
dB at 63 Hz, -10.0 at 8 kHz; Tone 127: -6.0, +9.9), not Studio's law. Speeds and times are Studio's. Their bands
(the saw at fast, dB):

| Hz | 125 | 250 | 400 | 500 | 630 | 800 | 1000 | 1600 | 2000 | 2500 | 4000 | 6300 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Classic drum | 3.2 | -2.4 | -12.3 | -15.9 | -27.5 | -24.6 | -29.0 | -39.1 | | | | |
| Classic horn | | -22.5 | -10.1 | -6.8 | 4.2 | 5.6 | 0.3 | 11.8 | 4.3 | 5.1 | 0.3 | -11.7 |
| Overdrive drum | 2.3 | -2.7 | -12.2 | -17.4 | -28.2 | -26.2 | -31.2 | -40.6 | | | | |
| Overdrive horn | | -18.5 | -6.4 | -3.5 | 6.6 | 6.8 | 1.2 | 12.9 | 6.9 | 10.6 | 4.7 | -3.4 |

The drum at 110 Hz, fast: AM 1.7% and FM 0.50 Hz (Classic), 7.5% and 0.17 Hz (Overdrive), against Studio's 14.7% and
1.61 Hz. Classic's drive law is Studio's (+3.39, +5.21, +3.28 dB at Drive 64, 96, 127, velocity 60), its THD higher
(20.2% at 127). Overdrive adds a preamp (the code's for this type alone): THD 21.8% at Drive 0, velocity 60, and 49.4% at
velocity 127, with its level within 1.2 dB of Classic's.

## Controller boxes

Speed Control through a box (the wheel up in steps of 4 every 2.5 s, the horn alone; the step where the horn starts
for each state) and Horn Level, Drive and Background Noise Level (steps of 8 every 1.5 s, read through their laws):

| Box | Stored | Measured |
| --- | --- | --- |
| Speed +127 | Slow | Stop from 24, Fast from 44 |
| Speed +64 | Slow | Stop from 44, Fast from 88 |
| Speed +60 | Slow | Stop from 48, Fast from 92 |
| Speed +32 | Slow | Stop from 88, never Fast |
| Speed -48 | Fast | Stop from 60, Slow from 116 |
| Speed +64 bipolar | Stop | Slow up to 20, Stop from 24, Fast from 108 |
| Horn Level +32 | 78 | 82 at 8, 110 at 64, 127 from 104 |
| Horn Level +64 bipolar | 78 | 14 at 0, 22 at 8, 78 at 64, 126 at 112 |
| Horn Level -64 | 78 | 70 at 8, 14 at 64, 0 from 80 |
| Horn Level +127 | 78 | 94 at 8, 126 at 24 |
| Drive +64 | 0 | the Drive grid's level at Drive = the wheel value |
| Noise Level +32 | 32 | 48 at 32, 64 at 64, 96 at 127 |

Every one is the stored value plus N x ratio / 64 x the box's source (the source minus a half when bipolar),
truncated toward zero and limited to the parameter's range, N its number of values (3 for Speed Control, 128 for a
0-127 parameter), the source the box law's linear curve (8 a step to 64, then 512 / 63 a step, of 1024).

## Exactness (a later pass on the same renders)

- **Studio's tone.** The reference's code sets Studio's tone through a five-point table over Tone (0, 1/4, 1/2, 3/4,
  1, linear between): the drum's gain 10^0.3, 10^0.24, 10^0.075, 10^0.1216, 10^0.1216; the horn's 10^-0.1425,
  10^-0.1425, 1, 10^0.1216, 1; the high shelf's step 90, 90, 64, 79, 127 and the low shelf's 0, 64, 64, 79, 99
  (truncated to whole steps; the shelves 2023 Hz, 0.16 dB a step, and 213 Hz, -0.1 dB a step). Against
  tone_<v>_fast over tone_64_fast at 63 Hz-8 kHz the law is within 0.5 dB (the fit it replaces: 1.5).
- **Overdrive's preamp.** No onset dynamics show at 5 ms (the take's envelope is flat as soon as it sounds), yet the
  tone holds its level from velocity 60 to 127 (+0.05 dB) while its THD grows (21.8% to 49.4%). The model's preamp
  divides the input by its peak envelope before its curve and multiplies the curve's fundamental back out, its gain
  rising with the envelope's square root, its output 2 dB up and rising with the envelope to 0.1: THD 23.2% and 53.9%,
  the level +0.31 dB, and the drive grid over Drive 0 within 0.75 dB at both velocities.
- **Speaker dips.** Per harmonic, both types' drums have a notch at 605 Hz (-42 dB where its neighbours are -22 and
  -30) and a dip at 165 Hz (about -5 dB); both horns dip at 1 kHz. Peak filters at 605 Hz (Q 8, -12 dB), 165 Hz (Q 4,
  -5 dB) and 1 kHz (Q 4, -4 dB Classic, -8 Overdrive) bring the 160, 630 and 1000 Hz bands within 3 dB.
- **The horn's speed-up.** One aim ratio and one delay fit all the takes best (2.21 x the target after 0.197 s): the
  arrivals within 6% (x1.30 from slow 5.4% early), x0.21 within 1% (12.44 against 12.56 s).
