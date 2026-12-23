# Yamaha's Vocoder, measured

The reference: the Vocoder (type `0D 60`) as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M,
with a second part on its side chain, rendered offline at 44.1 kHz (2026-12-23), every other effect off. The sources are the
white noise waveform and sines. They repeat exactly from take to take once their starts are lined up, so takes of the two
parts without the effect are the kernel's inputs, and the take with it is the answer. The renders are not in this
repository; `dsp/src/vocoder.rs` holds the laws below.

## What is left

"Residual" is the level of (reference - model) against the reference, for `YamahaVocoder` at 44.1 kHz with noise as the
carrier and as the modulator, over 2.5 s with two modulator notes, a pause and both releases. No gain is fitted. Each of
the three notes is lined up by whole samples.

| Takes | Residual |
| --- | --- |
| Twelve settings in use, Noise Level at 0 | -33.0 to -42.2 dB; -50.7 dB for the one with only the high-pass path |
| Level bands, Attack 1 ms, Release 10 ms | -27.8 dB |
| Level bands, Attack 1 to 200 ms, Release 100 to 1700 ms, four pairs | -34.8 to -36.7 dB |

The best gain for the model is within 0.12 dB of 1 in every take. With their own Noise Level the nine settings that have one are
within 0.3 dB of the reference's level; the noise is random, so it does not cancel.

## The laws

- The carrier and the modulator are each summed to mono, half of left plus right. The dry sound stays stereo.
- Ten bands. A band is two bilinear band-passes in a row, each unity at its centre with a quality of 6, the same for the
  modulator and the carrier. The centres are 148.8 Hz times 1.475 per band, and 1.222 times that. The lowest bands lie up
  to 2.4 % off, so the kernel has the twenty measured centres.
- Formant Shift and Formant Offset move the carrier's bands by one ratio, `1.475^shift + 0.01828 offset`, no lower than
  0.4845. The modulator's bands stay, and no gain changes.
- Each modulator band is rectified and followed by one pole, with one speed up and one down. The time constant is the
  printed time over 16.1.
- The output is the sum over the bands of envelope times carrier band times the band's printed gain, times 1024.
- Beside the bands the modulator passes two second-order high-passes with a quality of 0.7 at HPF Cutoff, or none at Thru.
  HPF Output Level is squared. Output Level and Inst Level do not change this path.
- Mic Output Gate Switch opens that path while the carrier is above about -30.5 dBFS, and closes it below; it fades with a
  time constant of 93 ms. The carrier's level rises in about 0.06 ms and falls in 6.9 ms. The bands have no gate.
- Inst Level and Noise Level are linear, Output Level is squared, and Mic Input Level and the band gains are the printed
  decibels. The noise is white, and joins the carrier after Inst Level, so it speaks without a carrier.
- Dry/Wet is an equal-power balance. The output clips 12 dB over full scale.

## Known differences

- Two settings (6 and 9 of the reference's 24 settings) are not parameters: they did nothing.
- The reference tells the side chain's tap by its part: after its volume and before its pan. Here the modulator is what
  comes in on the second port, so a modulator taken after a centred pan of -3 dB is 3 dB lower than the reference's.
- The reference's coefficients are rounded to short words. The kernel's are not, and the rest of the residual in the low
  bands is likely that.
- With the gate off, the reference still fades the high-pass path in after a setting loads. The kernel starts open.
- The reference's noise has another waveform; only its level was matched.
- Attack, Release, HPF Cutoff and Mic Input Level step through tables in the reference and are continuous here.
- Where in the chain the clipping is was not measured. The kernel clips the sum of dry and wet.
- Other sample rates were not measured: the kernel keeps the bands' centres and widths of 44.1 kHz.
