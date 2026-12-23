# Yamaha Beat Repeat, Slice and Vinyl Break, measured (oscairn/effects#21)

The reference: six effect types as Insertion A of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M (Beat
Repeat Even, Triplet, Even+Triplet and Free, Slice, Vinyl Break), rendered offline at 44.1 kHz (2026-12-23), every other
effect off. The sources are the white noise waveform, which repeats exactly from take to take once its start is lined up,
and a sine. A take without the effect is the kernel's input and the take with it is the answer. The renders are not in
this repository; `dsp/src/beat_repeat.rs`, `dsp/src/slice.rs` and `dsp/src/vinyl_break.rs` hold the laws below.

"Residual" is the energy of (model - reference) over the energy of the reference, both channels, in dB. Takes are lined
up by whole samples; no gain is fitted. White noise is the hardest case: a read half a sample off is already near -5 dB.
All takes ran at 120 BPM, so how the laws scale with the tempo follows from the printed note values, not from a measurement.

## Beat Repeat

One kernel holds all four: they differ only in the Lengths they offer, which are entries of the Free table.

- A cycle is a beat, a half or a quarter of one. Each begins live and then repeats what was heard since its start. Freeze
  keeps the sound of the cycle before.
- A repeat is Length long but never longer than what is left of the cycle. Pitch Sweep multiplies the speed by
  1 + sweep / 128 at each repeat, Time Sweep divides the length by the same.
- The read head turns about its third sample: position = 2 + speed x (n - 2), one less when backwards. Play Speed is kept
  in whole 16384ths. A head that overtakes the live sound falls silent.
- The live part is read late by a 32768th of what the repeat before read (0.17 samples at a quarter beat).
- A repeat's shape is a line up over Attack, open for Gate Time, and a line down over Release, no steeper than over 0.43 %
  of the repeat. The cycle has one of its own, bent as (e^u - 1) / (e - 1) where Attack or Release is above 0. The lower of
  the two is heard, not their product. The way down begins 0.43 % before the gate closes.
- With a Length above the cycle a repeat has no shape at all, and a cycle without one of its own runs on without a fade.
- The filter is a two-integrator loop: f0 = 2 sin(pi hz / rate), q = 2 x 10^(-Resonance / 8), f = f0 - f0^2 / 4 x min(q, 1),
  damping min(q, max(3 - 2f, 1)). Above two fifths of the band the reference's resonance gives way; the model adds
  2 (1 - q) (2 hz / rate - 0.42)^2 to q, a fit. A 12.5 Hz low cut follows the shapes.
- Mix is linear. Output Level sets the whole mix, dry too, while Repeat is on; off is the sound itself.
- Random moves a repeat's start by up to half a beat, only where 3, 7, 8, 10, 11, 12, 14, 15, 24, 30, 68, 108 or 116
  repeats fit in one.
- Quantize holds the switch until the next beat.

## Slice

- Steps from a 16th to a 4th with a gate open for Gate Time. The closed level is sin(pi / 2 x Divide Min / 126). The gate
  moves from end to end in 172 samples, at exactly 50 % in 86.
- A fade runs over the steps whatever Divide is: down over 1, 2 or 4 beats, or 4 beats up-down or down-up, to a floor of
  Fade Min / 127. A step of Phase is half a beat.
- The ten pan patterns sit on the 16ths of a bar, constant power.
- Drive clips hard at 1 / (0.5449 + 0.06302 x Drive)^2. The wet level is 1.1107, Mix is an equal-power pair, the shelves
  come last.

## Vinyl Break

- Fast, Middle, Slow, Vinyl Stop and Power Off take 26430, 49085, 161900, 245190 and 332000 samples at Speed Adjust 0, 0.7
  to 1.3 times that over its range. The speed falls along a curve of its own for each and the level with it; a last half
  second leads to silence. `MEASURED_STOPS` has the numbers.
- Live and slowed sound cross over with a time constant of 166 samples. A setting that loads with Break on starts at rest.
- Mix is linear. Output Level sets the whole mix while Break is on; off is the sound itself.

## How close the models are

| Takes | Number | Median | Largest |
| --- | --- | --- | --- |
| Beat Repeat, the factory settings | 60 | -46 dB | -9 dB |
| Beat Repeat, gates, attacks, releases, both shapes | 42 | -43 dB | -21 dB (Gate Time 1 %) |
| Beat Repeat, Mix and Output Level | 13 | -46 dB | -42 dB |
| Slice, the factory settings | 28 | -75 dB | -32 dB |
| Slice, single parameters | 122 | -41 dB | -16 dB (8th and 4th triplets; the next is -28 dB) |

Freeze, switched on and off: -46 dB. Of the 60 factory settings of Beat Repeat 51 are at -30 dB or better and nine above:
-28, -28, -20, -18, -17, -16, -16, -14 (Random is on) and -9 dB (Free setting 105, see below). Six that have Quantize on
were compared with it off, because the reference then starts at another time (also below).

Left out of the Slice row: seven loud sines for Drive, since the part's volume acts behind the effect there and the dry
take is not its input; one take with Phase Reset; and one whose start was not lined up.

Vinyl Break off and with Mix fully dry is the reference's output exactly. During a stop the level was compared, not the
wave: within 0.5 dB over most of a stop, up to 1.9 dB for Fast below a tenth of its level, and lower than the reference by
more in the last fifth of a second.

## Known differences

- The kernels hear the tempo, not the song position or notes: beats are counted from the reset. Slice's Phase Reset is not
  modelled.
- Beat Repeat, some Lengths of Free never repeat in the reference (103, 105, 108, 110, 115, 120 and 125 of the ones
  compared), three more are at -5 to -6 dB (61, 70, 100), and 1/256 of a beat is silent; the model plays the printed length.
- Beat Repeat, Random: the sequence is the model's own, so those takes cannot be compared sample by sample.
- Beat Repeat, Lengths of 1/32 of a beat and less: -16 to -28 dB. Repeats that a Time or Pitch Sweep takes to its extremes: from
  -19 dB up to no match at Length 1/16 with Pitch Sweep at an end.
- Beat Repeat, a repeat cut short by the end of its cycle, with Attack and Release: up to 1.5 dB apart.
- Beat Repeat's filter: Resonance above 40 with a corner over 5 kHz. The high-pass is up to 5 dB louder in the model, the
  low-pass is at -19 to -4 dB. The low-pass below 100 Hz is at -18 to -24 dB.
- Beat Repeat with Quantize on can begin beats after a Performance loads in the reference; the model begins on the next beat.
- Slice, triplet Divides: the reference's steps fall on 128ths of a beat, 1 to 3 ms late; the model keeps to the note.
- Vinyl Break: the reference reads between samples over four points, the model over two (about -16 dB on white noise at
  slow speeds). A change of Speed during a stop waits for the next one in the model; the reference was not measured there.
- The neutral Oscairn models are not measured against anything: the same structure with longer, rounded fades and a soft
  drive.
