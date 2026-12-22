# Yamaha Control Filter, Tech Modulation and Comp Distortion Delay, measured (oscairn/effects#21)

The reference: the three effects as an insertion of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-22), every other effect off. The sources are the white noise waveform and a sine, which
repeat exactly from take to take once their start is lined up, so a take without the effect is the kernel's input and the
take with it is the answer. The renders are not in this repository; `dsp/src/control_filter.rs`,
`dsp/src/tech_modulation.rs` and `dsp/src/distortion_delay.rs` hold the laws below.

"Residual" is the level of (reference - model) against the reference, in dB. No gain is fitted. Takes are lined up by whole
samples; the takes of Tech Modulation's running saw also need its starting phase, see there.

## Control Filter

- A digital state-variable filter, each side by itself. The low-pass, the high-pass and the band-pass are its three outputs,
  each one sample late.
- Cutoff follows a table (`WORD`), smooth between its points.
- Damping halves every 16 steps of Resonance and is 2 at 0. A term that grows with the cutoff widens it, but not for the
  high-pass. High resonances push the frequency up somewhat (`RISE`).
- Low-pass 18 dB adds one pole and Low-pass 24 dB two, above the filter's frequency by a table (`EXTRA`). From cutoff 74 to
  125 they are wide open, so there the three low-passes differ hardly or not at all.
- From Resonance 16 the high-pass, the band-pass and the 24 dB low-pass also lose some highs.
- The output is held within 2.487. Mix is an equal-power pair.

| Takes | Number | Median | Worst |
| --- | --- | --- | --- |
| Resonance 0 | 118 | -97.8 dB | -44.4 dB (Low-pass 24 dB, cutoff 0) |
| Resonance 1 to 48 | 47 | -73.6 dB | -51.8 dB (High-pass, cutoff 127) |
| Resonance above 48 | 51 | -53.8 dB | -20.8 dB (cutoff 4, Resonance 127) |

Known differences: a Resonance of 127 at low cutoffs, where the reference's coarse numbers move the peak: -21 to -37 dB at
cutoff 0, 4, 8, 20, 24, 40 and 56. The high-pass at Resonance 127 is at -38 dB. The steeper low-passes are at -44 to
-61 dB at cutoffs 0 to 4.

## Tech Modulation

In order: high-pass, ring modulation, echo; the unmodulated sound joins after the echo.

- Mod Speed: 5.3833 Hz times a table with straight lines between its points, 0 to 1270 Hz.
- The modulator is a saw read from a table of four cycles. Its place is the running phase plus 0.402 x the input sample,
  so the sound modulates the modulator. A loud input reads past the table's ends: silence behind it, something like noise
  in front.
- Mod High Cut and Mod Resonance: a second-order low-pass on the modulator whose state is held at full scale.
- Mod Gain: the printed gain, but above 1 dB short of it by 1.17, 3.5 and then 4.7. The result is held at full scale.
- Mod Depth: 1 - depth + depth x modulator.
- Mod Balance: an equal-power pair, its unmodulated side at half level. That side has no echo.
- Echo: a line for each side with feedback and damping; the offset shortens the right side in samples.
- Low Cut: first order, followed by a gain of 1.499. Mix is an equal-power pair.

With the modulator out of the way (Mod Depth 0, or Mod Balance fully unmodulated), 32 takes over the high-pass, balance,
delay, offset, feedback, damping and mix: median -73.4 dB, worst -69.2 dB.

With the modulator running, its phase is free and is searched for in each take. Whole takes come to -14 to -31 dB (20 takes),
a loud sine at speed 64 to -7.5 dB. A few places make up most of that: reads in front of the table, for which the model has
a noise of its own, and the exact moment of the saw's jumps. The middle one of all 32-sample stretches is at:

| Takes | Middle stretch |
| --- | --- |
| Noise, Mod Speed 64, Mod Depth 64, 127 | -54, -48 dB |
| 55 Hz sine, Mod Speed 64, 96, 127 | -46, -35, -36 dB |
| 440 Hz sine, Mod Speed 64, 110, 127 | -50, -24, -33 dB |
| Sines, Mod High Cut, Resonance, Gain and Depth, 9 takes | -34 to -49 dB |
| A setting in use (speed 110, depth 68), sine, noise | -66, -72 dB |
| The loud sine | -27 dB |

Known differences: the two above. Not compared: a standing modulator (Mod Speed 0) with depth, since its place is not known.

## Comp Distortion Delay

In order: both sides' mean, limiter, drive, speaker with presence, Output Level, echo.

- Limiter: the level is smoothed twice (41 ms up, 95 ms down each) and what lies above the threshold is divided away. The
  threshold is Compress + 7.8 dB.
- Drive: fixed filters, a gain by Overdrive (`GAIN`), a cubic curve, more fixed filters, for each of the five devices. All
  but Transistor add the square of the sound first, without its DC, which makes the curve uneven. The lowest settings hold
  the level into the curve back and make it up behind it.
- Vintage Tube has a peak at 246 Hz that grows by 1 dB every 8 %, to 8 dB; Fuzz a low shelf that steps every 16 %, up to 49 %.
- Speaker: a filter for each of the five. Presence moves the gain, a zero and three poles of it (`SPEAKER`, measured at seven
  settings each, straight between them). With the speaker at Flat, Presence is a treble shelf above 0 and a low-pass below.
- Output Level: the square of the value.
- Echo: one line, heard by each side at its own time, with a third time for the feedback. Delay Mix is a quarter sine.

Speaker Flat, Presence 0, Compress -6 dB, noise and sine at several levels, without the takes that reach full scale in the
renders:

| Device | Overdrive 0 to 30 %: median, worst | 31 to 70 % | 71 to 100 % |
| --- | --- | --- | --- |
| Transistor | -79.5, -69.1 dB | -79.6, -65.2 dB | -66.8, -53.8 dB |
| Vintage Tube | -69.2, -40.0 dB | -53.9, -47.6 dB | -51.2, -43.9 dB |
| Distortion 1 | -88.5, -75.2 dB | -78.1, -64.7 dB | -49.5, -35.7 dB |
| Distortion 2 | -74.9, -37.6 dB | -54.8, -47.8 dB | -49.0, -37.4 dB |
| Fuzz | -70.2, -31.7 dB | -48.5, -36.8 dB | -37.4, -31.8 dB |

- Speakers with and without Presence, 55 takes: median -76.5 dB, worst -44.8 dB (Megaphone, a loud sound).
- Presence with the speaker at Flat, 14 takes: -56 to -75 dB, but -43 dB at -5.
- Delays, feedback, damping, Delay Mix and Mix: -73 to -78 dB.
- Limiter at work: noise -47 to -48 dB, a sine -22 to -47 dB, worse the more is taken off.
- A setting in use (Vintage Tube 9 %, Twin, Presence 10): -49 dB.

Known differences: Overdrive settings between the measured ones, where the gain is interpolated, are the worst of the first
column for Vintage Tube and Distortion 2; Fuzz at high drives; the limiter far into a steady tone.

Not measured, for any of the three: other sample rates than 44.1 kHz (the models carry their filters and times over), and
how the reference moves between settings while it sounds.
