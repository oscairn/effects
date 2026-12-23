# Yamaha's ring modulators, Auto Synth, spirals and control sweeps, measured

The reference: ten effects as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-23), every other effect off: Ring Modulator, Dynamic Ring Modulator, CS Ring Modulator, Auto
Synth, Spiralizer P and F and their Tempo versions, Control Flanger and Control Phaser. The source is the white noise
waveform. It repeats exactly from take to take once its start is lined up, so a take without the effect is the kernel's
input and the take with it is the answer. The renders are not in this repository; the kernels in `dsp/src/` hold the laws.

"Residual" is the rms of (reference - model) over the rms of the reference, in dB. No gain is fitted. Takes are lined up
by whole samples. The reference's oscillators run free, so their phases are searched for.

## How close the models are

| Part | Residual |
| --- | --- |
| Ring Modulator, LFO off: frequencies, cuts, mix, equalizer | -52 to -69 |
| Ring Modulator, LFO on, 12 test settings | -33 to -63, the fastest LFO -21 |
| Ring Modulator, four stock settings with the LFO on | -27, -49, -55, -78 |
| Dynamic Ring Modulator, not moving | -56 to -72 |
| Dynamic Ring Modulator, moving, in windows of 200 samples | -27 to -55 upward, -17 to -38 downward |
| Dynamic Ring Modulator, four moving stock settings | -15, -19, -28, -36 |
| CS Ring Modulator, not moving | -34 to -51 |
| CS Ring Modulator, stock settings that hardly move | -42 to -70 |
| Auto Synth, line not moving: levels, filters, echoes, feedback | -56 to -75 |
| Auto Synth, level oscillator | -49 to -74, saws at Speed 90 -27 and -29 |
| Auto Synth, line moved by a triangle | -17 to -46 |
| Auto Synth, line moved by a saw | -20 to -30 |
| Auto Synth, line moved by a sine | -18 at Depth 16, -7 at 64, -3 at 127 |
| Spiralizer F, not moving | -39 to -76 |
| Spiralizer P, not moving | -31 to -51 |
| Spiralizer F, moving | -22 to -43 |
| Spiralizer P, moving | -27 to -57, at 17.5 Hz with Feedback 110 -3 |
| Spiralizer F, steps | -23 to -35 |
| Spiralizer P, steps | -36 to -42 |
| Spiralizers, Octave sync, once settled | -20 to -49 |
| Tempo Spiralizers | -26 to -39, one at 8 Hz -17 |
| Spiralizer F, a jump of Offset, over Offset Glide | -25 to -32 up to 24, -8 to -19 from 36 to 60, -25 at 62 |
| Spiralizer P, a jump of Offset, over Offset Glide | -31 to -40 |
| Control Flanger | -26 to -52, Feedback 127 -17, one place near the top -19 |
| Control Phaser | -40 to -89 |

The CS Ring Modulator's envelopes were compared by the frequency of the ring over time: the median error is 0.1 to 0.9 %,
the largest mostly 0.2 to 5 %, once 11 %.

## The laws

- Ring Modulator (`ring_modulator.rs`): the sound through an equalizer; the wet way through two cuts, times a sine on a
  grid of 0.67 Hz. The LFO, on a grid of 0.042 Hz, does not bend the sine's frequency but moves the time it is read at,
  by 32 samples a step of Depth. So a triangle gives two pitches in turn, and the speed counts as much as the depth.
- Dynamic Ring Modulator: the sine's frequency is a straight line over Level Offset, from 0 to a quarter of the sample
  rate, plus the level from the detector of the other dynamic effects (`dynamic_sweep.rs`). Down starts at half the sample
  rate.
- CS Ring Modulator (`envelope_ring.rs`): Drive is a gain of 0.09 dB a step into a soft curve. The oscillator is a slightly
  bent sine. Luster below 0 blends in its square, above 0 a constant. Stereoize speeds one side up and slows the other
  down by up to a half, and the right side hears its own oscillator only as far as Stereoize is up. The envelope works in
  octaves: about 3.4 up or 10.2 down, or, with Deep, to 21.8 kHz or 0.2 Hz. Attack-Decay rises along an exponential that
  is cut off at the top and falls straight to a half, then exponentially; Riser is one exponential.
- Auto Synth (`auto_synth.rs`): not a ring modulator. The sound is read from a line whose length an oscillator sweeps
  over up to 16381 samples, so it plays at many times its speed and backwards. Its sine is drawn through 128 points. Then
  come an echo, with the square of its level, and the level oscillator, over the dry sound too.
- Spiralizers (`spiral.rs`): F is two feedback combs an octave apart that fade into each other over the octave, P a bank
  of band-passes an octave apart over eight octaves that fade in at one end and out at the other. A leveller brings the
  result to the input's level. The time to a new Offset doubles every 4 steps of its rate, up to 4 s; P stops at 0.74 s.
- Control Flanger and Control Phaser (`control_sweep.rs`): the VCM Flanger and the stereo VCM Phaser at Depth 0, the
  control being the place between the lower and the upper end. An upper end under the lower one counts as the lower.

## Known differences

- CS Ring Modulator's envelope starts with a key in the reference, and an effect here sees no keys: a sound that starts
  after 30 ms of silence starts it, and a note struck while another still sounds does not.
- CS Ring Modulator's Drive was read up to a level at which the curve has bent by a tenth; louder is a guess. In 18 of the
  26 stock uses Drive is 0.
- Auto Synth's sine: the reference's points lie up to 1.5 of 16381 samples off the ones here, which is enough to spoil the
  phase of a fast sweep. Six of the seven stock settings that were rendered were not nulled.
- Dynamic Ring Modulator: the stock setting at -15 dB is not explained.
- Spiralizer F's glide to a new Offset is within about 1 % in time, but the combs' phase drifts apart on the way. With one
  side silent the reference is 2 dB louder. A very quiet input nulls to -26 (F) and -31 dB (P).
- Spiralizer P with high Feedback and a speed of 17.5 Hz is a likeness only.

Left out: the side chain inputs of the two ring modulators, and the Spiralizers' switch, as the host bypasses an effect.

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), and how the reference
moves between settings while it sounds, but for the Spiralizers' Offset.
