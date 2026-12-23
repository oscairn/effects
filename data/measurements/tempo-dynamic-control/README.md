# Yamaha Tempo Phaser, Dynamic Phaser, Dynamic Flanger, GS1 Ensemble & Tremolo and Control Delay, measured (oscairn/effects#21)

The reference: these five effect types as Insertion A of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M,
rendered offline at 44.1 kHz (2026-12-22), every other effect off. The sources are the white noise waveform, which repeats
exactly from take to take once its start is lined up, and a sine for the levels. A take without the effect is the
kernel's input and the take with it is the answer. The renders are not in this repository; `dsp/src/dynamic_sweep.rs`,
`dsp/src/ensemble.rs` and `dsp/src/control_delay.rs` hold the laws below.

"Residual" is the energy of (model - reference) over the energy of the reference, both channels, in dB. Takes are lined
up by whole samples; no gain is fitted.

## Tempo Phaser

- Mono into 4 to 22 equal first-order all-pass sections (1/z - c) / (1 - c/z), with 1 - c = x^4 + 0.00008 and
  x = offset + (1 - offset) x depth x triangle, offset and depth from 0 to 1.
- Feedback (value x 516 / 32768) and the wet signal both leave the chain two samples late.
- Diffusion Mono: the last section on both sides. Stereo: the section before the last on the left, the last one turned
  over on the right.
- Mix is an equal-power pair; the two shelves come last.
- At 120 BPM the reference's LFO runs 0.12 % slow on 16th, 8th and 4thx4 (settings 5, 8, 17) and 0.46-0.52 %
  slow on settings 12, 15, 19 and 29; the model keeps to the tempo.

## Dynamic Phaser and Dynamic Flanger

- The two shelves come first: the detector hears them, and so does the loop.
- Detector: the louder channel moves both. A one-pole attack and release, then a smoother of three samples. The
  release's own rate grows by e^(Release Curve / 32768) a sample from the last rise on, up to twice.
- Threshold: the detector hears nothing while gain x level is below 3.97 x (Threshold / 127)^4.
- Phaser: gain 6.737 x (Sensitivity / 127)^4. Up: 1 - c = Level Offset / 127 + gain x level. Down: c = 0.997 x Level Offset /
  127 + 2.155 x gain x level, at most 0.997. Feedback and wet signal are one sample late; the wet level is 0.891.
- Flanger: the delay is Delay Offset + 1 sample and a sweep of 112 samples above it. Up starts at the top and comes down
  by 1338 x (Sensitivity / 127)^4 samples x level, up to Sensitivity 110, from there in a straight line to 978 at 127;
  Down starts at the bottom and goes up 5/3 as far. Level Offset 127 starts half the range in. The sweep stops at its
  ends. The wet level is 0.794.

## Control Delay

- Time: tenths of a millisecond x 18063 / 4096, rounded down to an even number of samples.
- A new time is approached by k / 2^23 of the distance a sample, k = (4 + (i mod 4)) x 2^(3 + floor(i / 4)),
  i = 50 - Transition Rate. The line is read at whole samples only, so a glide moves in steps.
- High Damp mixes in the sound one sample older: g = 5 (1 - damp) / 9. Feedback is value x 516 / 32768. Mix is an equal-power pair.

## GS1 Ensemble & Tremolo

- Mono, a 25.6 Hz low cut, Drive (a mix of the signal and a lopsided squeeze, 17 points in `DRIVEN`), then one line with three taps.
- A tap's delay in samples is 1 / (0.012581 + D (0.0029265 - 0.0061515 sin(slow) - 0.0017319 sin(fast))) - 0.054, D the
  depth: Depth / 100 up to 100, half as steep above. The fast LFO runs at the printed speed, the slow one at a tenth of it.
  The other two taps are 5/16 of a cycle before and after the first.
- Level: 2^(D / 3) / 3. Pan P spreads the outer taps: 1 + 0.664 P on their own side, 1 - P on the other; the middle one is
  1 - 0.24 P on both.
- Behind the taps: gain 1.2713, a 70.8 Hz low cut and three second-order low-passes (5776, 8239 and 39880 Hz).
- Mix is linear. Tremolo, last: 1 - (depth x saw)^2, saw from -1 to 1. Phase Invert puts the right side half a cycle away.

## How close the models are

Sweep at rest, from the first sample:

| Model | Takes | Median | Largest |
| --- | --- | --- | --- |
| Tempo Phaser, Depth 0 | 58 | -60 dB | -23 dB (Feedback +-63; the next is -46 dB) |
| Dynamic Phaser, Sensitivity 0 | 24 | -80 dB | -66 dB |
| Dynamic Flanger, Sensitivity 0 | 75 | -72 dB | -39 dB (Feedback +-63) |
| Control Delay | 31 | -69 dB | -60 dB (Feedback +-63) |
| GS1 Ensemble, Depth 0 | 19 | -44 dB | -32 dB (noise at Drive 100; a sine at Drive 100 is at -46 dB) |

Moving. The reference's LFOs run free, so the phase was searched for each take:

| Model | Takes | Residual |
| --- | --- | --- |
| Tempo Phaser, five factory settings, LFO at the tempo | 5 | -19 to -76 dB |
| Tempo Phaser, model's tempo lowered by 0.1-0.5 % to follow the reference's LFO | 10 | -33 to -61 dB |
| Dynamic Phaser | 96 | median -46 dB, largest -29 dB but for one factory setting at -15 dB |
| Dynamic Flanger | 53 | median about -33 dB, largest -20 dB |
| GS1 Ensemble with its LFOs on | 9 | -32 to -37 dB |
| GS1 Tremolo alone, 0.1 to 2 Hz | 5 | -53 to -74 dB |
| GS1 Tremolo alone, 4.6, 10 and 20 Hz | 3 | -25, -12 and -8 dB |

## Known differences

- Tempo Phaser: the LFO's small errors above. The sweep starts at phase 0; the reference can restart it with a note, which
  an insert effect cannot see, so that control is left out.
- Dynamic Phaser: the factory setting at -15 dB has Feedback -63 and Level Offset 0, where a very small difference in the
  sweep is a large one in the sound.
- Dynamic Flanger: loud signals with Direction Down, and high Feedback, are the least close (-20 dB).
- GS1 Tremolo: the reference's LFO runs 0.12 % slow at 0.5 Hz, 0.34 % at 4.6 Hz and 0.75 % at 10 and 20 Hz, which is what the
  last row of the table shows. With the speed followed, the model's gain curve is within 0.0001-0.004 rms of the
  reference's. The model runs at the printed speed.
- Control Delay: the glide was checked as a law, not by a whole render. Against the reference's steps the law is within
  0.02 samples rms at Transition Rate 42, 0.2 at 37, 0.4 at 35 and 1.7 at 30; faster glides (below 30) follow the same
  formula and were not resolved. One time setting, 0.2 ms, differs in the first 4096 samples of its take (-11 dB overall).
- Control Delay's second type, Scratch, is left out: it needs a controller's rest position, and no factory setting uses it.
- The side-chain level of the dynamic pair is left out: without a side chain it changed nothing.

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), tempos other than 120 BPM.
