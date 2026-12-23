# Yamaha's filters, wahs and tone effects, measured

The reference: nine effects as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-22), every other effect off: VCM Mini Filter, VCM Auto Wah, VCM Touch Wah, VCM Pedal Wah,
Dynamic Filter, Talking Modulator, Isolator, Stereophonic Optimizer and Presence. The sources are the white noise
waveform, steady or in steps between two levels, and a sine. They repeat exactly from take to take once their start is
lined up, so a take without the effect is the kernel's input and the take with it is the answer. The renders are not in
this repository; the kernels in `dsp/src/` hold the laws below.

"Residual" is the level of (reference - model) against the reference, in dB. No gain is fitted. Takes are lined up by whole
samples; a wah's running LFO also needs its starting phase, which is searched for.

| Effect | Takes | Median | Worst |
| --- | --- | --- | --- |
| Pedal Wah, overdrive 0 | 70 | -62.4 dB | -40.0 dB (pedal down, highest resonance) |
| Pedal Wah, overdrive 2.5 to 40 dB and hot inputs | 36 | -55.2 dB | -35.1 dB (hot input at 40 dB) |
| Auto Wah, sweeping | 12 | -49.4 dB | -38.8 dB |
| Touch Wah, following a stepped level | 26 | -39.5 dB | -32.3 dB |
| Dynamic Filter, standing, resonance up to 48 | 69 | -81.1 dB | -14.0 dB (see there) |
| Dynamic Filter, standing, resonance above 48 | 22 | -40.4 dB | -21.7 dB (high-pass at 127) |
| Dynamic Filter, moving | 6 | -46.2 dB | +0.8 dB (see there) |
| Talking Modulator, standing | 29 | -69.7 dB | -41.8 dB (Output Level 1) |
| Isolator | 53 | -73.4 dB | -48.8 dB |
| Stereophonic Optimizer | 28 | -93.8 dB | -87.8 dB |
| Presence, on its table's points | 25 | -98.9 dB | -72.2 dB |
| Presence, between them | 33 | -48.4 dB | -38.5 dB |
| Mini Filter, Modern low-pass from 110 Hz, no resonance | 5 | -40.5 dB | -26.0 dB |
| Mini Filter, Retro and Standard low-pass from 118 Hz, no resonance | 10 | -30.1 dB | -23.1 dB |
| Mini Filter, high-pass up to 11 kHz, no resonance | 18 | -37.9 dB | -34.1 dB |
| Mini Filter, resonance 0.1 to 0.62 | 20 | -31.4 dB | -18.9 dB |
| Mini Filter, a sine | 27 | -31.7 dB | -22.1 dB |

Settings in use (six for each but Auto Wah, five; Isolator, four; Stereophonic Optimizer and Presence, three): Touch Wah
-32.3 to -42.6 dB, Auto Wah -38.8 to -53.8 dB, Dynamic Filter -52.2 to -79.8 dB (four of the six are all but dry),
Isolator -57.1 to -79.2 dB, Stereophonic Optimizer -87.8 to -94.4 dB, Presence -38.5 to -41.3 dB, Mini Filter -17.9 to
-27.5 dB. Pedal Wah's and Talking Modulator's were not rendered.

## The wahs (`wah.rs`)

One circuit for the three, each side by itself: a filter, then a soft clipping, then the output level.

- The filter is one pair of moving poles between zeros and poles that stand still, a set for each voicing (`CIRCUITS`).
  The gain in front of the pair grows evenly in e-folds with the pedal, and the peak's frequency with its square root.
- Damping is a constant plus a part in proportion to that gain; Resonance Offset halves that part every 6 steps.
- The clipping is `x (1 - |x| / 2c)`, flat from `c` on. Overdrive divides `c` and adds a fiftieth of its gain, so quiet
  sounds grow by 9.5 dB at 40 dB.
- Output Level is the printed gain, but a fiftieth of the sound always passes.
- The pedal runs from Lower Range to Upper Range; with Upper below Lower it stays at Lower. Down turns it over.
- Auto Wah: a sine over the whole range, or a trapezoid: a triangle of twice the height, cut off at both ends.
- Touch Wah: the louder side's level through two equal attack and release stages, times a gain by Sensitivity, less 6.05 of
  127 steps. The attack is 6.55 ms (0.83 to 13.1 ms by Attack Offset), the release 39.7 ms. The bass voicing has 6.0 and
  25.7 ms.

## Dynamic Filter (`dynamic_sweep.rs`, `control_filter.rs`)

The Control Filter's filter with a band-stop added, and in front of it the shelves and the detector of the Dynamic
Phaser. Level Offset and the level add up to a position, which sets the filter's frequency word by a table that is nearly
a straight line. The level moves it by 0.9 times what it moves the phaser by upward, and 4.32 times downward.

Known differences: at the bottom (Level Offset 0, 20 Hz) the smallest levels do not move the reference, but move the
model by a fifth of a step. The output is so quiet there that this is all of it: the +0.8 dB. The -14.0 and -18.6 dB are
the steeper low-passes at the same place. The high-pass is off by -29 to -22 dB from Resonance 104 up.

## Talking Modulator (`talking.rs`)

The sum of both sides, plus Drive times a third-order high-pass of it at 3.2 kHz, twice as loud, through four sections in
a row, each a pair of poles and a pair of zeros and unity at 0 Hz; a table for each vowel. A new vowel is approached
exponentially, in the sections' coefficients. Its time constant doubles every 4 steps of Move Speed and is 0.18 s at 43,
so larger is slower.

Known difference: on the way the reference's poles do not all move at the same pace. A change from A to I, change
included, comes to -43 dB at Move Speed 1, -29 dB at 43 and -21 dB at 62.

## Isolator (`isolator.rs`)

Three bands of a fourth-order crossover at about 400 Hz and 3.5 kHz, each with a gain whose square root is two straight
lines, meeting at unity (level 0). A muted band is gone.

## Stereophonic Optimizer (`stereo_optimizer.rs`)

Second-order low-passes at 353, 800, 1220 and 2000 Hz, each taking its band out of what the ones before left, so the five
bands add up to the sound itself. Each has a gain for either side, then a quarter sine from its sides to its middle.

## Presence (`presence.rs`)

Linear, each side by itself: the sound, a low section that takes some bass away, a shelf and a band of highs, side by side.
The poles depend on Texture alone and move in straight lines between its quarters. The gains depend on both, between the
quarters of each: in dB for the highs over Presence, and by a bent line over Texture (`bend`, fitted at Presence 50).

## Mini Filter (`mini_filter.rs`)

A ladder of four equal stages with a loop around them, solved without a delay. The loop has a curve and so has the output;
Retro bends softly, Standard and Modern later and more sharply. Each texture has its own tuning, from about 20 Hz to
22 kHz. The high-pass takes the same ladder's other end. Two low cuts follow. Mix is linear.

Known differences:

- The reference has a noise that grows with the sound: two takes of its own differ by -38 dB, so no residual here can be
  lower than about that.
- It also has an idle noise, so at a high resonance it sings before any note. The model needs a sound to start.
- At full resonance it sings 1.0 to 1.7 % (18 to 30 cents) higher than the model, and 1 to 3 % louder.
- Low-passes at 45 Hz and below are mostly that noise: -14 to -2 dB. So is the high-pass at 22 kHz: -22 to +0.4 dB.
- Noise that peaks at half of full scale, with an Input Level of 18 or 24 dB: -18 to -7 dB.

## Left out

- The On/Off switches of the Isolator and the Stereophonic Optimizer: the host bypasses an effect.
- Dynamic Filter's side chain and its input level.
- Conversion of an instrument's own settings to these parameters. The Touch Wah's Attack Offset is the instrument's value
  less 64, the Resonance Offsets and the levels in dB half of that.
