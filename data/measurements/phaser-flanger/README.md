# Yamaha phasers and flangers, measured (oscairn/effects#19)

The reference: VCM Phaser Stereo, VCM Phaser Mono, VCM Flanger, Classic Flanger and Tempo Flanger as Insertion A of one
part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered offline at 44.1 kHz (2026-12-22), every other effect
off. The source is the white noise waveform, which repeats exactly from take to take once its start is lined up, so a
take without the effect is the kernel's input and the take with it is the answer. The renders are not in this repository;
`dsp/src/phaser.rs` and `dsp/src/flanger.rs` hold the laws below.

"Error" is the rms of (model - reference) over the rms of the reference, the worse channel. Takes are
lined up by whole samples; no gain is fitted.

## Phasers

- Output: 0.729 x (dry through a 20 Hz low cut) + 0.685 x (first-order all-pass chain, through a low cut of 30-130 Hz).
- Every swept section has the same corner. Manual to corner, Depth 0: 95.9 Hz at 0, 437 at 32, 1624 at 64, 4244 at 96,
  7999 at 127 (17 points in `MANUAL_HZ`).
- Depth: the sweep covers 0.8 x Depth of Manual's 127 steps, and Manual places it in what is left.
- Color: a second, fixed corner at 300 x 10^(Color / 127) Hz, used by some of the sections in some Stage and Mode choices.
- Stage and Mode choose how many sections sweep, how many sit at Color's corner, and how many of each are inside the
  feedback loop:

| Stage | Stereo Mode 1 | Stereo Mode 2 | Mono Mode 1 | Mono Mode 2 |
| --- | --- | --- | --- | --- |
| 4 | 4, loop 2 | 4, loop 4 | 4, loop 2 | 4, loop 4 |
| 6 | 6, loop 6 | 4+2, loop 4+2 | 6, loop 6 | 4+2, loop 4+2 |
| 8 | 8, loop 4 | 6+2, loop 5+1 | 8, loop 8 | 5+3, loop 5+3 |
| 10 | 6+4, loop 5+1 | 10, loop 5 | 6+4, loop 5+1 | 10, loop 8 |
| 12 | | | 12, loop 6 | 8+4, loop 7+1 |
| 16 | | | 16, loop 8 | 8+8, loop 7+1 |

- Mono's Mode 3 is Mode 1 or 2 through a fixed tone filter (`MONO_TONE`).
- Feedback: loop gain 0.00715 per step. The loop is solved by a fixed number of passes a sample (two in stereo, three in
  mono), which shows at the top of the spectrum near full Feedback.
- LFO: rises and falls like a capacitor charging (bend 0.522), smoothed by 28.5 ms.
- Spread (stereo) raises the right channel's corners by up to about a fifth.

## VCM Flanger

- Delay: 22.05 samples (0.5 ms) x e^(0.02905 x position), position 0-127 placed by Manual and Depth as in the phasers.
- Mix is an equal-power pair. The LFO is a triangle smoothed by 93 ms.
- Type 1: each side feeds itself. Types 2 and 3: the sides feed each other, tilted by Spread. Type 2's sides run at 0.891
  and 1.122 times the delay; Type 3's wet signal is upside down. Spread moves the sides apart by up to 3 (Type 1) or 1.5
  (Type 3) steps each.

## Classic Flanger

- Delay Offset has 140 steps, each held to an eighth of a sample: 4 + step samples up to 16, exponential to 396, then
  19.37 samples a step. The LFO adds up to LFO Depth steps on the same scale.
- Feedback: 0.979 x the percentage, one sample late, after a one-pole low-pass (3.1 kHz at High Damp 0.1, 12.6 kHz at 0.9,
  20 kHz at 1.0). A negative Feedback also turns the wet signal over.
- Analog Feel moves an all-pass in the loop from 11 kHz (0) to 33 Hz (10).
- LFO, triangle: used as it is. Below 0.34 Hz (settings 4 to 8) the reference runs 0.4-0.8 % slower than it prints; the
  model runs at the printed speed.
- LFO, sine: the triangle through a one-pole smoother that moves by k / 32768 of the distance per sample, k a whole number:
  floor(5.28 + 0.18 e^(0.0514 x setting)), the setting being the speed's place in the reference's list of 128. The delay
  is exponential in the LFO, so a k off by one leaves the sweep clearly wrong (error 0.14-0.75 against 0.02-0.09).
  Measured k by setting: 4-26: 5, 28-41: 6, 45-52: 7, 56: 8, 60: 9, 64-67: 10, 70: 11, 73: 12, 76: 14, 82: 17, 86: 20,
  90: 23, 95: 29, 100: 36, 105: 45, 110: 56, 117: 79, 127: 128. A first formula fitted to 16 of these
  gave the right k, or a range of two or three with the right one in it, for eleven of twelve new settings; the twelfth, 4,
  was the slow LFO above and is also 5. The numbers here are refitted to all of them.
- LFO, random: followed as straight lines between random points, eight a cycle, between 0.14 and 0.84 of the depth. That
  traces two takes to about 1 % of their range, but the reference's points are not independent of each other and spread
  less at slow speeds, which the model does not copy.

## Tempo Flanger

- Delay: Delay Offset + 1 sample + up to 512 samples of triangle sweep at LFO Depth 127.
- The two LFOs come only 0, 30, 45, 60, 90, 120, 135, 150 or 180 degrees apart; the setting is rounded to one of them at
  uneven borders (`TEMPO_PHASES`).
- At 120 BPM the reference's LFO runs 0.1 % slow on straight notes, 0.5 % on triplets and 0.6 % on dotted ones
  and 4thx7; the model keeps to the tempo.

## How close the models are

Depth 0, from the first sample:

| Model | Takes | Median error | Largest |
| --- | --- | --- | --- |
| VCM Phaser Stereo | 133 | 0.002 | 0.048 (Feedback 127) |
| VCM Phaser Mono | 63 | 0.002 | 0.074 (Feedback 127) |
| VCM Flanger | 65 | 0.012 | 0.107 (Feedback 127) |
| Classic Flanger | 42 | 0.002 | 0.060 (Feedback -100 %) |
| Tempo Flanger | 20 | 0.0004 | 0.014 (Feedback +-63) |

With the LFO running, in windows of 1500 samples, the LFO's phase found for each window (the reference's LFO runs free, so a
take starts anywhere in its cycle); medians per take:

| Model | Takes | Error |
| --- | --- | --- |
| VCM Phaser Stereo | 5 | 0.0004-0.051, the largest at the stored defaults (Feedback 106) |
| VCM Phaser Mono | 3 | 0.0004-0.065, the largest with 16 sections |
| VCM Flanger | 8 | 0.008-0.034 |
| Classic Flanger, triangle | 5 | 0.026-0.073 |
| Classic Flanger, sine | 17 | 0.021-0.093, growing with the speed |
| Tempo Flanger | 7 | 0.003-0.051 (one of them, on a dotted note, with the tempo set 0.7 % lower to follow the reference's LFO) |

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), tempos other than 120 BPM,
the VCM Flanger's loop at full Feedback above Manual 64, and Classic's random wave as a whole render.
