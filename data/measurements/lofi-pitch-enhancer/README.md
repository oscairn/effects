# Yamaha Lo-Fi, Harmonic Enhancer and Pitch Change, measured (oscairn/effects#21)

The reference: Lo-Fi, Harmonic Enhancer and Pitch Change as Insertion A of one part in Yamaha's Expanded Softsynth Plugin
for MONTAGE M, rendered offline at 44.1 kHz (2026-12-22), every other effect off. The sources are the white noise waveform
and a sine, which repeat exactly from take to take once their start is lined up, so a take without the effect is the
kernel's input and the take with it is the answer. The renders are not in this repository; `dsp/src/lofi.rs`,
`dsp/src/enhancer.rs` and `dsp/src/pitch_shift.rs` hold the laws below.

"Error" is the rms of (model - reference) over the rms of the reference. Takes are lined up by whole samples; no gain
is fitted.

## Lo-Fi

In order: input, low-pass, pre-emphasis, sample hold, slew limit, de-emphasis, Filter Type, Output Level, clip, DC cut,
Mix.

- Input Mode Mono feeds both sides their mean. The dry signal in the Mix stays stereo in either mode.
- Low-pass: second order, bilinear, at the printed frequency; Resonance is its Q.
- Sampling Frequency: 44.1 kHz over a whole number of samples (1 to 128), each value held.
- Word Length does not round the signal. It limits how far the output may move per sample: (15 + word) x 7.59e-5 of full
  scale up to 47, then 2, 4, 8, 16 and 32 units a step from 47, 63, 79, 95 and 111; 127 is 32767 units (2.49), which only
  loud signals with Emphasis reach.
- Bit Assign: twice the slew limit per step, and a gain within 0.07 dB (`BIT_GAIN`).
- Emphasis: a first-order treble shelf (corners 817 Hz and 3.2 kHz) before the hold, its inverse after the slew limit.
- Filter Type: up to four fixed poles and zeros and a DC cut (`FILTERS`).
- Output Level: the printed gain, rounded down to 1/128.
- Mix: an equal-power pair.

## Harmonic Enhancer

- The dry signal passes untouched, bit for bit at Mix Level 0.
- Added to it, each side by itself: second-order high-pass (Q 0.7) at the printed frequency; gain 0.252 x Drive; u + c u^2;
  first-order high-pass at the same frequency; Mix Level / 127.
- c = 0.02106 / sqrt(envelope of u), 1/16 at most. The envelope rises within a sample or two and falls in 127 ms.
- The sum clips at full scale.

## Pitch Change

- Both sides' mean, through a DC cut and a gentle treble roll-off, feeds two voices. Each has a delay line, a feedback path
  round it (0.992 x Feedback / 63), a level (the square of the value) and an equal-power pan. Mix is equal-power too.
- No shift: a plain delay, the printed time rounded up to the next sample.
- Shifted: two heads one spacing apart read the line, one heard at a time but for a crossfade over a quarter of the spacing.
  The delay moves between 1/8 and 11/8 of the spacing on top of the printed time.
- Spacing: 131072 x |1 - ratio| / n samples, rounded to a whole number (one less for shifts up), n from a table by
  semitone (`DOWN`, `UP`); mostly 1200 to 1310. A small Fine alone gives a very short one: 37 samples at +1 cent. The
  ratio is rounded to go with the spacing.
- Crossfade: straight lines through 0.6875 in the middle, or 0.5 with Feedback above 32 either way.
- The heads' travel is counted in 1/65536 of the spacing, which adds a faint noise at 2 semitones up or down, where n is
  odd.
- Shifts of 2 semitones up and more go through a second-order low-pass first, one per two semitones (`UP_FILTERS`). It is
  outside the feedback loop.
- The two voices' heads run half a spacing apart.

## How close the models are

| Model | Takes | Median error | Largest |
| --- | --- | --- | --- |
| Yamaha Lo-Fi | 123 | 0.0002 | 0.0026 (Word Length 1, loud) |
| Yamaha Harmonic Enhancer | 47 | 0.0003 | 0.027 (a 1.76 kHz sine at full Drive, clipping), else 0.004 |
| Yamaha Pitch Change, one voice | 88 | 0.00003 | 0.0003 |
| Yamaha Pitch Change, two shifted voices, each by itself | 6 | 0.0002 | 0.0002 |

Fifteen more Harmonic Enhancer takes with Drive or Mix Level at 0 are exact. The reference's heads run free, so a Pitch
Change take starts anywhere in their travel; the starting point is found for each take, once.

Known differences:

- Lo-Fi's low-pass coefficients are coarse in the reference, which moves a low corner: error 0.003 at 500 Hz, 0.02 at
  250 Hz, 0.03 at 125 Hz and 0.35 at 63 Hz. The model keeps the printed frequency.
- Lo-Fi driven far into its clip: error 0.024 at +18 dB and 0.011 at +36 dB on noise already near full scale. Where exactly
  the reference clips around its DC cut is not settled.

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), and how the reference
moves between settings while it sounds.
