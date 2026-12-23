# Yamaha's other amps, distortions and lo-fi effects, measured

The reference: ten effects as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-22), every other effect off: Amp Simulator 2, Comp Distortion, Bit Crusher, Wave Folder,
Noisy, Multi FX, Digital Turntable, VCM Mini Booster, US High Gain and British Legend. The sources are the white noise
waveform and sines. They repeat exactly from take to take once their start is lined up, so a take without the effect is
the kernel's input and the take with it is the answer. The renders are not in this repository; the kernels in `dsp/src/`
hold the laws.

"Residual" is the rms of (reference - model) over the rms of the reference, in dB. No gain is fitted. Takes are lined up
by whole samples.

## How close the models are

Median and worst residual (dB). "Quiet" is one note of noise with its level at two thirds or less, "a note" one at full
level, "full" four at once. Each note is nulled by itself, from silence.

| Model | Takes | Quiet | A note | Full | A sine |
| --- | --- | --- | --- | --- | --- |
| Amp Simulator 2 | 99 | -56, -25 | -55, -24 | -52, -24 | -51, -26 |
| Comp Distortion | 75 | -77, -16 | -78, -46 | -70, -8 | -90, -29 |
| Bit Crusher, 10 to 16 bits | 29 | -46, -25 | -51, -37 | -51, -43 | -47, -41 |
| Bit Crusher, 4 to 9 bits, Soft | 6 | -39, -30 | -41, -35 | -47, -40 | -45, -38 |
| Bit Crusher, 4 to 9 bits, Hard | 6 | -23, -11 | -37, -25 | -41, -29 | -42, -31 |
| Bit Crusher, 1 to 3 bits | 6 | -11, 0 | -18, 0 | -26, -13 | -23, -15 |
| Wave Folder, standing, Soft | 94 | -45, -18 | -41, -21 | -42, -32 | -44, -31 |
| Wave Folder, standing, Hard | 93 | -54, -29 | -39, -31 | -40, -31 | -42, -27 |
| Wave Folder, Mix | 8 | -68, -59 | -68, -59 | -67, -58 | -68, -58 |
| Noisy, its delay standing | 32 | -68, -62 | -71, -62 | -68, -61 | -72, -59 |
| Mini Booster, lows | 41 | -48, -28 | -50, -28 | -50, -28 | -48, -32 |
| Mini Booster, highs | 18 | -33, -21 | -32, -21 | -33, -24 | -41, -24 |
| Mini Booster, from 2.5 kHz up | 5 | -17, -6 | -17, -6 | -17, -10 | -36, -36 |
| US High Gain, Gain 0.5 to 2 | 24 | -32, -19 | -30, -20 | -22, -14 | -24, -20 |
| US High Gain, Gain 3 to 10 | 30 | -20, -13 | -17, -13 | -15, -13 | -24, -17 |
| US High Gain, the other knobs | 78 | -31, -21 | -31, -21 | -24, -20 | -24, -19 |
| US High Gain, Master | 39 | -26, -11 | -19, -9 | -14, -7 | -17, -6 |
| British Legend, Low, over the gain | 13 | -41, -31 | -41, -32 | -37, -28 | -28, -27 |
| British Legend, High, over the gain | 13 | -29, -21 | -21, -20 | -23, -19 | -26, -21 |
| British Legend, High, the tone knobs | 16 | -31, -23 | -26, -20 | -19, -15 | -19, -3 |
| British Legend, High, Master | 3 | -24, -14 | -15, -12 | -11, -9 | -25, -25 |

At settings Performances or the effect's own presets use, "a note": Comp Distortion -52, British Legend -20 (two),
US High Gain -21, -15, -16 and -12 (Gain 1.9, 3.7, 2.6 and 7.4).

What moves by itself was nulled with its starting phase searched for:

| Part | Residual |
| --- | --- |
| Wave Folder, LFO | -23 to -63 |
| Wave Folder, LFO Shape | -32 to -48 |
| Wave Folder, sequencer | -24 to -37, one pattern -14 |
| Noisy, amplitude modulation with the delay's feedback | -42 to -45 |
| Noisy, a fast ramp | -15 to -27 |
| Noisy, its default | -22 to -28 |
| Noisy, the most feedback and modulation at once | -8 to -10 |
| Multi FX, compressor | -65 to -90 |
| Multi FX, distortions but Modern, pre-EQ | -86 to -95 |
| Multi FX, Modern | -12 to -47 |
| Multi FX, wah pedal | -77 to -84 |
| Multi FX, echoes | -74 to -86 |
| Multi FX, chorus and delay chorus | -19 to -33 |
| Multi FX, phasers | -21 to -32 |

Digital Turntable's surface is random and cannot be nulled. Its dry way nulls to -66 to -78 dB. The noise's rms and
spectrum are within 1 dB of the reference's at the three Tones, the modulation and the two low-passes compared. With
Send at its top bands are up to 3.5 dB off at Tone 0. The clicks' rms is 0.3 to 2.9 dB under the reference's.

## The laws

- Amp Simulator 2 (`amp_simulator_2.rs`): both sides summed, a voice's band limits, one curve whose gain, even part and
  level are a table over Overdrive, the voice's tone, a low-pass; mixed with each side's dry sound.
- Comp Distortion (`comp_distortion.rs`): a compressor on the sum, then a curve whose corners Edge rounds, a low shelf,
  a peak and a low-pass whose coefficients sit on a coarse grid, which low corners notice.
- Bit Crusher (`bit_crusher.rs`): a sample held at the lower rate and rounded. Up to 6 bits each word length has a gain
  of its own. Hard rounding also hears a little of its own output. With Mid/Side on, the links pull the difference's
  rate and word length along on the knobs' own scales.
- Wave Folder (`wave_folder.rs`): three folds in a row, the gain into each a table over Fold, the corners bent in Soft.
  The LFO's rise takes from 0 to all of its cycle by Shape. The sequencer has 16 steps in time with the host.
- Noisy (`modulated_drive.rs`): a peak, a drive that rounds down to coarse levels (straight between -1/2 and 1/2 of
  one), a resonant low-pass, and a very short delay swept by a rising ramp.
- Multi FX (`multi_fx.rs`): the chain of `amp_chain.rs` whole; its distortions, pre-EQs and speakers are Small Stereo's.
- Digital Turntable (`turntable.rs`): one noise is the hiss, and the crackle where it passes a threshold; the dry sound
  can feed it. The right side's noise is the left's 10 samples late. The clicks run on two clocks for each density.
- Mini Booster (`booster.rs`): the dry sound plus an amount of its lows or highs from a resonant four-pole filter.
- US High Gain and British Legend (`high_gain_head.rs`): the gain pot, two or three tubes with filters between them, the
  master and tone network, a power stage and Jazz Combo's cabinets. The tubes' numbers are fitted to the renders, not
  read from the reference.

## Known differences

- US High Gain and British Legend's High sensitivity are likenesses once they distort: see the table. US High Gain's two
  settings with the most gain (Channel 2 and 5, counted from 0) are the furthest off: -13 dB at high Gain, -6 dB with
  the Master away from 5. British Legend's Treble and Presence above 7.5 make sines up to -3 dB off at High.
- Comp Distortion: in six takes with a ratio of 5 or 20 and other attack or release times than the rest, a note
  still hears the compressor's recovery from the one before it. They are not in the table. Run through from the start
  four of them null to -90 dB and two (attack 12 ms, release 170 ms) to -22 to -29 dB. One take that is in the table has
  -8 dB for its loud note only (Mid 12 dB up at a Q of 0.1); why is not known.
- Bit Crusher at a reduced rate cannot be nulled: the reference's sampling clock starts anywhere. The dry part of its
  mix nulls to -46 to -63 dB.
- Wave Folder: the reference's Phase Reset, its envelopes finer than a quarter step, patterns that loop at other than 16
  steps and the blend between pattern variations are not modelled.
- Multi FX: the flangers, Vibe, Tremolo and the auto-wahs are not modelled.
- Mini Booster: from a Resonance of 71% the reference sounds by itself; the model rings but never starts. From 65% on
  residuals go from -20 to 0 dB.

Left out of the table: takes at Gain 0 and output level 0, which are all but silent, and seven takes (three of the Wave
Folder, four of US High Gain) that had played another setting by their sound. Six of those were rendered again, and the
new ones are in it.

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), and how the reference
moves between settings while it sounds.
