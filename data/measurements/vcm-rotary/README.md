# Yamaha VCM Rotary Speaker, measured (oscairn/effects#6)

The reference: the VCM Rotary Speaker, type Studio (the MONTAGE M and MODX M Rotary Speaker block, Part 1 only), in
Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered offline at 44.1 kHz (2026-12-06). Each take is a
Performance with one AN-X part, every other effect off, the rotary on with the type's stored defaults except what the
take sets: a steady sine (velocity 60, -19.3 dBFS per channel) or chord (110, 880 and 3520 Hz), or a 55 Hz saw. The
renders are not in this repository; the numbers below are what the model and `dsp/tests/rotary_vcm.rs` are built
from. The parameter value laws (rpm, multipliers) are the MONTAGE M Data List's tables #49 and #65-68.

## Speeds

Every speed parameter at 1, 64 and 127, slow and fast: the rotation rate (the AM and FM lines of each rotor's tone)
is the Data List's rpm / 60 within 0.3%. At the Studio defaults (64): horn 0.7562 Hz slow and 6.8960 fast (table
45.4 and 413.8 rpm), drum 0.7463 and 6.2241 (44.8 and 373.5 rpm).

## Acceleration and braking

The mod wheel switches Speed Control through a controller box (+63); the drum's rate is read revolution by revolution,
the horn's by fitting the harmonics of its rotation to the 880 Hz envelope. A rotor's rate is a first-order lag aimed
past its target and stopped at it. Time constant 1 / (c m), m the Acceleration or Deceleration multiplier
(0.21-2.00, the Data List's table #49):

| Rotor | c | Fitted time constants | Aim past the target |
| --- | --- | --- | --- |
| Drum, speeding up | 0.12 | 8.365 s at x1.00, 4.166 s at x2.00 | +0.84 Hz (fits at three targets: +0.71 to +0.85) |
| Drum, slowing down | 0.228 | 4.411 s at x1.00, 2.217 s at x2.00 | -0.45 Hz (-0.42 to -0.47) |
| Horn, slowing down | 0.919 | 1.088 s at x1.00 | 0 |
| Horn, speeding up | 0.56 | the rise does not fit a lag well | about +1.4 Hz from the arrival times (3.0 s at x1.00, 1.65 s at x2.00); the model uses +1.5 |

Stop slows both rotors with their deceleration and the drum stops in a finite time (its aim is under zero).

## Speed Control by a controller

With the stored value Slow (0) and a box at +63, the wheel's lower third is Slow, the middle third Stop and the upper
third Fast: Stop from about CC 43, Fast from about CC 85 (steps of 8: Slow at 39, Stop at 47 and 79, Fast at 87).

## Bands

Each rotor alone (the other's level 0), the saw at fast, its time-averaged level against the dry saw, dB:

| Hz | 125 | 250 | 400 | 500 | 630 | 800 | 1000 | 1600 | 2000 | 2500 | 4000 | 6300 | 8000 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Drum | 4.4 | -0.8 | -7.5 | -11.8 | -18.3 | -22.5 | -30.4 | -37.5 | -49.3 | | | | |
| Horn | | -28.6 | -14.2 | -5.4 | 1.6 | 1.7 | 2.8 | 9.5 | 10.9 | 6.5 | 0.8 | -11.1 | -20.0 |

The bands cross at 451 Hz. Fitted (rms 1.4 and 1.9 dB): the drum a second-order low-pass at 235 Hz (Q 0.65) and a
first-order one at 355 Hz; the horn a fourth-order high-pass at 519 Hz (Q 0.82), a peak at 1727 Hz (Q 0.83, +12.6 dB)
and a second-order low-pass at 3595 Hz (Q 1.2). The model scales the corners from Crossover 400 Hz.

## Depths

At the defaults: the horn's AM fundamental 46.5% of the mean at 3520 Hz (52% at 880 Hz, L 61-68%, R 41-44%), the
drum's 14.7% at 110 Hz; the Doppler's deviation at the rotation rate 4.08 Hz at 3520 Hz slow (an effective radius of
8.35 cm) and 1.62 Hz at 110 Hz fast (12.8 cm). The horn's modulation is rich in harmonics of the rotation (2nd to 5th
at 14-48% at 3520 Hz); the drum's is nearly sinusoidal.

## Mic L-R Angle

0-60 is 0-180 degrees. The drum is in phase at L and R at every angle (0.1-0.2 degrees). At 0 degrees the horn is the
same at L and R (its AM 36.7%); from 90 degrees L and R decorrelate (correlation 0.37 at 90, 0.50 at 135, 0.59 at
180).

## Levels

Rotor Level v sets the drum to 0.7071 (v / 64)^2 and Horn Level the horn to (v / 64)^2: 79 to 127 raises the drum
8.26 dB (law 8.25), 78 to 127 the horn 8.39-8.43 dB (8.47).

## Tone

The saw at Stop against Tone 64, dB:

| Tone | 63 Hz | 125 | 250 | 500 | 1000 | 2000 | 4000 | 8000 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | 10.7 | 10.1 | 8.3 | 4.8 | -1.1 | -0.2 | 0.7 | 1.1 |
| 32 | 3.3 | 3.3 | 3.3 | 1.9 | -1.7 | -0.4 | 0.6 | 1.0 |
| 96 | -0.5 | -0.3 | 0.3 | 1.5 | 2.9 | 3.8 | 4.5 | 4.8 |
| 127 | -2.4 | -1.9 | -0.3 | 1.8 | 4.3 | 7.4 | 9.2 | 9.8 |

Above 64 a first-order high shelf at 2023 Hz, +0.16 dB a step, and a weaker low cut; below 64 the drum's band rises.

## Drive

A 220 Hz sine at Stop: THD 0.07, 0.18, 0.74, 2.38 and 7.28% at Drive 0, 32, 64, 96 and 127 (velocity 60), 0.50,
2.05, 4.83, 16.0 and 21.6% at velocity 127; mostly odd harmonics. The tone's level over Drive 0: +0.37, +3.4, +5.2 and
+3.3 dB (the curve compresses from 96 up).

## Background noise and types

Background noise (parameter 17 on): -84 dBFS at level 64, -37 dBFS at 127, low and mid heavy, rolling off above
2.5 kHz. Not modeled. Types Classic and Overdrive have other cabinets (about 10 dB less than Studio between
160 and 400 Hz at Stop); not modeled.

## Routing

The rotary plays only while Part 1's Insertion B switch is on (Insertion A's switch does not matter).
