# Yamaha Early Reflection and five dynamics effects, measured

The reference: six effects as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-22), every other effect off: Early Reflection, Uni Comp Down, Uni Comp Up, Parallel Comp,
M/S EQ Compressor and Noise Gate+Comp+EQ. The sources are the white and pink noise waveforms and a sine, steady, in
steps of level or decaying from full scale. They repeat exactly from take to take once their start is lined up, so a
take without the effect is the kernel's input and the take with it is the answer. The renders are not in this
repository; the kernels in `dsp/src/` hold the laws below.

"Residual" is the level of (reference - model) against the reference, in dB. No gain is fitted. Takes are lined up by
whole samples. In some pairs of takes the note starts a fraction of a sample apart, which alone gives about -28 dB on
noise with no difference in level; those are marked "start" below.

## How close the models are

The settings the instrument's own sounds use, each with noise at full level:

| Effect | Settings | Median | Largest |
| --- | --- | --- | --- |
| Early Reflection | 86 | -69.8 dB | -8.9 dB (one sample, see there), then -50.9 dB |
| Uni Comp Down | 29 | -72.6 dB | -28.0 and -28.1 dB (start), then -32.8 dB and -47.9 dB |
| Uni Comp Up | 6 | -66.7 dB | -57.1 dB |
| Parallel Comp | 31 | -47.2 dB | -28.1 dB twice (start), then -32.3 dB |
| M/S EQ Compressor | 19 | -57.8 dB | -25.5 and -27.9 dB (start), then -34.0 dB |
| Noise Gate+Comp+EQ | 3 | -68.0 dB | -66.1 dB (without the note's end, where one take starts to fade earlier) |

The other settings, made to find the laws:

| Effect | Takes | Median |
| --- | --- | --- |
| Early Reflection | 144 | -67.2 dB |
| Uni Comp Down | 175 | -63.9 dB |
| Parallel Comp | 402 | -46.3 dB |
| M/S EQ Compressor | 424 | -67.5 dB |
| Noise Gate+Comp+EQ | 67 | -62.7 dB |

## Early Reflection (`burst.rs`)

The Gated Reverb's kernel with six patterns of 18 echoes (small hall, large hall, random, reverse, plate, spring) and
three sets of all-passes. Reverse, plate and spring start later than Initial Delay says. The echoes run two samples
behind the dry sound.

Known differences:

- One Initial Delay, 30.0 ms, comes one sample away from the reference: -8.9 dB on noise, in one stock setting.
- Feedback together with High Damp 0.3: the returning echoes are up to 0.26 dB off (-34.9 dB).

## Uni Comp Down and Up (`level_comp.rs`)

- The louder side moves both. The detector moves in decibels from a floor of -70 dB, at a rate that grows with the
  distance; the fall is 8 dB per Release at most.
- The knee is quadratic, 6.5 dB wide for each step of Knee. Ratio is the usual one. Up raises what is under the
  threshold, by Gain Limit at most.
- Mix is linear. Output Level and Makeup Gain go in steps of 1/128.
- The high-pass behind the compressor lies lower than printed, except at its highest setting (`POST_AT`, `POST_K`).
- The clipper is hard. Its ceiling falls by 0.314 dB a step and its output rises by a table (`CLIP_GAIN_DB`).

Known differences:

- With 15 dB of side-chain EQ the first tenth of a second is up to 0.8 dB off.
- One stock setting of Down with a long attack comes to -32.8 dB.
- Side Chain Input Level is left out: these plugins have no side-chain input.

## Parallel Comp (`parallel.rs`)

- The gain is a curve over the detector's level for each of the five types at five Textures, and so are the times.
- The detector hears a filtered sound, two shelves by type and Texture (`HEARD`).
- The compressed part clips. Up to a Compression of 75, where it has half of the output, the compressor is driven at
  half level.

Known differences: a steady sine is within about 0.1 dB and noise within about 0.3 dB. Rich at Texture 100 is up to 0.5
dB off, by frequency.

## M/S EQ Compressor (`mid_side.rs`)

- Balance is an equal-power pair. The Expander is two all-passes for each side of the sound, ten sets of them.
- Each part has an EQ before or behind its compressor, and its level last: the compressor does not hear Mid Gain or Side
  Gain.
- EQ Positions 4 to 7 add a third-order high-pass at 72 Hz to the sides.
- Q is a bell's; under 0.1 the band is a shelf.
- Each of the twelve compressor types is a threshold, a slope, a knee, two times, a dry share and a level. Each runs in
  straight lines over Curve between nine points, 12.5 apart.
- The six types with "Sat" in their name end in `c tanh(d x)`. The drive and the ceiling `c` run between the same nine
  points, in decibels, with a most drive and a least ceiling. Fitted alone, the curve is at -75 dB.

Known differences:

- With the threshold at -45 dB or lower and a sound near full scale, the reference compresses up to 1.7 dB more than the
  model.
- Stock settings are within 0.21 dB, all but two of them within 0.05 dB.

## Noise Gate+Comp+EQ (`channel_strip.rs`)

- The gate opens in three straight pieces over about 4 dB of level, and its gain is smoothed by Attack.
- The compressor is the Classic Compressor (`dynamics.rs`) with its threshold 3 dB higher. As there, an Output Level of
  0 dB is 12 dB of gain.
- The EQ's shelves and bell have their coefficients in 16-bit words. At low frequencies that is heard, and the model
  rounds them alike.

Known differences:

- Low shelves boosted at 32 and 36 Hz leave a constant offset in the reference that does not go away after a note. The
  model lets it fade with a corner of 0.5 Hz.
- The compressor's attack: -44.6 dB on a decaying sine, most of it in the first millisecond.
