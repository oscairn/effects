# Yamaha US Combo, British Combo, British Lead, Small Stereo and Amp Simulator 1, measured (oscairn/effects#17, #21)

The reference: each effect as Insertion A of one part in Yamaha's Expanded Softsynth Plugin for MONTAGE M, rendered
offline at 44.1 kHz (2026-12-22), every other effect off. The sources are the white noise waveform and a sine, which repeat
exactly from take to take, so a take without the effect is the kernel's input and the take with it is the answer. The
renders are not in this repository; the kernels named below hold the laws.

"Residual" is the rms of (model - reference) over the rms of the reference, in dB. Takes are lined up by whole samples; no
gain is fitted. Filter corners are in Hz on the bilinear transform's own axis at 44.1 kHz.

## What they share

- All but Small Stereo feed the mean of both sides through one chain. Small Stereo has a chain per side. Only Amp
  Simulator 1 has a dry sound; it stays stereo, and the Mix is an equal-power pair.
- The soft clipper is 1.5 w - 0.5 w^3, held from 1 on, at the plain sample rate.
- Volume pots follow 0.008 v + 0.274 v^2 + 0.718 v^3. Output Level goes with the square.
- US Combo, British Combo and British Lead have the ten cabinets, Speaker Air and Mic Position of Jazz Combo.
- Tubes and power stages carry a bias that charges while they are driven past a threshold and leaks away.

## US Combo (`dsp/src/scooped_combo.rs`)

Volume, Low Cut, Mid (cut, width, sweep), High Cut and Balance as filters, then a push-pull power stage with a presence
loop round it. Gain Boost adds gain and two shelves; its low-pass comes in with High Cut and was measured with that at 0
and 5 only.

## British Combo (`dsp/src/two_channel_combo.rs`)

- Bright: each volume pot sits behind its own coupling capacitor (6.2 and 579 Hz), and both wipers mix through equal
  resistors. One channel at 0 loads the other, so both up are 1.2 dB louder than the sum of each alone.
- Top Boost: the two channels simply add. The brilliant one has a bright capacitor across its pot and a three-knob tone
  network.
- Cut is a first-order shelf over both; then the clipper.

## British Lead (`dsp/src/lead_stack.rs`)

- Preamp, one tube (Crunch) or two (Hi-Gain, Lead), the tone network, Master, the power stage with its presence loop.
- Tone Shift changes the tone network's slope resistor and capacitors, so it also changes what Bass, Middle and Treble do.

## Small Stereo (`dsp/src/stereo_preamp.rs`)

The stages of the Multi FX chain with their own constants: compressor, nine pre-EQs, seven distortions, twelve speakers.

## Amp Simulator 1 (`dsp/src/amp_simulator.rs`)

- A filter, a gain and a bias over Overdrive, the clipper, a filter; each device has its own.
- Presence with no speaker is a first-order shelf up and a low-pass down. With a speaker it is a second-order shelf of one
  dB a step, at a corner of the speaker's own.

## How close the models are

Median and worst residual (dB). "Quiet" is one note of noise with its level at half or less, "a note" one at
full level, "full" eight at once.

| Model | Takes | Quiet | A note | Full | Sines |
| --- | --- | --- | --- | --- | --- |
| US Combo | 156 | -37, -26 | -26, -8 | -24, -2 | -22, -1 |
| British Combo, Bright | 92 | -39, -28 | -40, -32 | -31, -30 | -37, -14 |
| British Combo, Top Boost | 92 | -38, -21 | -33, -22 | -24, -7 | -20, -13 |
| British Lead, Crunch | 196 | -31, -10 | -26, -23 | -21, -15 | -24, -14 |
| British Lead, Hi-Gain | 35 | -23, -18 | -17, -16 | -10, -9 | -13, -11 |
| British Lead, Lead | 33 | -20, -14 | -11, -11 | -7, -4 | -14, -13 |
| Small Stereo | 221 | -87, -28 | -75, -10 | -24, -10 | -49, -10 |

At the settings Performances use (US Combo: its default):

| Model | Settings | A note | Full |
| --- | --- | --- | --- |
| US Combo | 1 | -27 | not taken |
| British Combo | 1 | -44 | -34 |
| British Lead | 10 | -29, -19 | -20, -13 |
| Small Stereo | 10 | -73, -31 | -72, -27 |
| Amp Simulator 1 | 23 | -33, -14 | -25, -14 |

Amp Simulator 1 by device, "a note", no more than 30% Overdrive and above:

| Device | To 30% | Above |
| --- | --- | --- |
| Transistor | -75, -67 | -72, -67 |
| Vintage Tube | -43, -24 | -22, -22 |
| Distortion 1 | -65, -46 | -30, -29 |
| Distortion 2 | -48, -26 | -10, -10 |
| Fuzz | -36, +3 in one take | -6, -2 |

Known differences:

- US Combo at Volume 10, with Gain Boost or on loud low notes: the power stage is a likeness.
- British Lead's Hi-Gain and Lead characters are likenesses: the reference has more going on in its tubes than two stages.
- Small Stereo's Modern distortion driven hard, and its compressor's first 10 ms at Sustain 10.
- Amp Simulator 1: Fuzz above 30%, and Distortion 1 and 2 above 40% with a quiet input.
  Distortion 2 stays about 10 dB down there with a loud one too.

Not measured: other sample rates than 44.1 kHz (the models carry their filters and times over), and how the reference
moves between settings while it sounds.
