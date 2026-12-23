# Roland Juno-106 Chorus, CE-1 and SDD-320, measured

The reference: Roland's own effect models of the three, rendered offline at 44.1 and 48 kHz (2026-12-22) from a sine with
noise on each side (441 Hz left, 997 Hz right), 2.2 s a take. The renders are not in this repository; `dsp/src/bbd_chorus.rs`
holds the laws. The Level control of all three is 2^(level / 127) - 1. The shelves are first order at 400 Hz and 2 kHz.

## Juno-106 Chorus

- Both sides are added into one line; each side hears a tap of its own beside its dry sound.
- In front of the line: two low-passes at 10 kHz (Q 1) and a high-pass at 30 Hz. Behind it: a state-variable low-pass at
  3855 Hz (Q 0.65).
- The sweep is a triangle, its rate 0.024 Hz up on one half and down on the other.

| Mode | Rate | Depth | Shortest delay | Taps |
| --- | --- | --- | --- | --- |
| I | 0.48 Hz | 4 ms | 1.5 ms | opposite |
| II | 0.82 Hz | 4 ms | 1.5 ms | opposite |
| I+II | 9.2 Hz | 0.3 ms | 3.3 ms | together |
| III (JX I) | 0.72 Hz | 4.5 ms | 1.1 ms | opposite |
| IV (JX II) | 1.1 Hz | 4.5 ms | 1.1 ms | opposite |

- Noise: hiss through a high-pass at 5 kHz and a low-pass at 7.6 kHz, louder toward the sweep's long end. At 127 it is at
  -24.8 dB left and -25.2 dB right; the model's is within 0.2 dB. The noise itself is not the reference's.

## CE-1

- A line a side, 72 samples at 44.1 kHz and up to 132 more; each side hears its dry sound and the *other* side's line.
- Intensity: 1/3 to 2.3 Hz. The sweep is a triangle rounded at 27.5 Hz; the taps get louder toward its long end.
- Behind the lines: a low-pass at 4976 Hz (Q 0.57), a little lift above 1187 Hz, and low cuts at 3.4 and 13.7 Hz.

## SDD-320

- A line a side, swept in opposite directions; the left tap is 16 samples at 44.1 kHz sooner.
- Each side is its dry sound, plus the other side's line, less some of its own: 0.316 of it, or all with the fourth button.
- Behind the lines: low-passes at 8755 Hz (Q 0.6 and 1.3); low cuts at 159 Hz where a tap is its own side's, at 482 and
  585 Hz where it is the other's.
- Buttons 1 to 4: 0.25, 0.25, 0.5, 0.5 Hz; shortest delay 7, 4, 5, 5 ms; depth 4, 5, 5, 5 ms. Button 4 with another keeps
  the other's sweep.

## How close

"Residual" is the level of (reference - model) against the reference, in dB. No gain is fitted.

| Takes | Residual |
| --- | --- |
| Juno-106: the five modes at 48 kHz, mode I effect only at 44.1 kHz, no noise | -72.2 dB each |
| CE-1: Intensity 64; Intensity 127 with the shelves at +6 and -9 dB (both 48 kHz) | -62.8, -74.7 dB |
| CE-1: Intensity 0 at 44.1 kHz | -56.8 dB |
| SDD-320: the seven modes at 48 kHz | -71.3 to -73.1 dB |
| SDD-320: button 2 with the shelves at -6 and +8 dB, at 44.1 kHz | -71.1 dB |

`dsp/tests/bbd_chorus.rs` checks the models' answers to clicks against the reference's. The controls' defaults (Intensity 64,
Noise 3, levels at the top) are this plugin's choice where the instrument's are not known for certain.
