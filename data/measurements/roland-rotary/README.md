# Roland VK Rotary, measured

The reference: Roland's VK Rotary effect, rendered offline at 48 kHz with its own control values (2026-12-22). The inputs
were clicks, and a sine with noise on each side (441 Hz left, 997 Hz right). The renders are not in this repository. The laws
are the `enclosure` of `Models-Roland/Roland VK Rotary.orotary-model/model.json`; `docs/rotary.md` says what each field does.

- Both inputs are added at half. A first-order split near 761 Hz makes the drum's band and the horn's.
- Horn: low-pass 3430 Hz (Q 0.7), band-pass 1987 Hz (Q 0.298), high-pass 800 Hz (Q 0.7), low cut 203 Hz.
- Drum: peaks at 122.7 Hz (-3 dB) and 500.6 Hz (+6 dB), low-passes 1987 and 1197 Hz (Q 0.7), low cut 50 Hz.
- Horn taps swing over 45.1 samples, the drum's over 62, eased at both ends. Beside each is a fixed tap.
- 0.297 of a horn mouth's tap goes into the other mouth's line, and half of the drum's into its own.
- Amplitude: horn 0.375 to 0.975, drum 0.25 to 0.45, a triangle over the turn. The drum's is a quarter turn from its swing.
- Spread 0 to 10 sets the angle between the mouths (0, 30, 45, 60, 75, 90, 105, 120, 135, 150, 180 degrees) and how much
  they cross: 0.9 at 0, 0.09 less a step.
- Speeds are 0.05 Hz a step. They move in steps of 4 ms at a constant rate: 3.43 Hz/s at a transition of 80, 1.45 at 60.
- Shelves: first order, 400 Hz and 2 kHz. By default +5 and +3 dB.

"Residual" is the level of (reference - model) against the reference, in dB, with no gain fitted, the first 200 samples left out.

| Render | Residual |
| --- | --- |
| Standing still: Spread 10, flat; the same with +5 and +3 dB; Spread 3; lower levels | -68.2, -68.2, -69.6, -66.3 dB |
| Speeding up to Fast: both rotors, the horn, the drum | -57.1, -56.8, -63.3 dB |
| Slow, then Fast, then the brake | -58.3 dB |
| Fast, Spread 3, shelves +7 and -7 dB, lower levels | -58.8 dB |

These residuals were measured with the unrounded values. `plugin/tests/rotary_roland.rs` checks the shipped file against
the reference's answer to clicks while it speeds up, within 0.0005.

Not modelled: the overdrive in front of it, which is off by default, and its second cabinet type.
