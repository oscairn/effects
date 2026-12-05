# The rotary drive's curve and oversampling, measured

`measure.py` prints the two tables below (`python3 data/measurements/rotary-drive/measure.py`);
`results.txt` is its output. The kernel's constants are read from these tables, not chosen by hand.

## The curve

The reference is `tanh(t + 0.5) - tanh(0.5)`, the smooth asymmetric tube-like curve the issue text
(org12) asks for. The candidates are bounded and cheap; the table is the largest `|dB deviation|`
from the reference over `t` in `[-4, 4]`:

| curve | max deviation |
| --- | --- |
| cubic clamp `1.5u - 0.5u^3`, clamped to +-1 | 4.713 dB |
| sqrt rational `a(t+b)/sqrt(1+(t+b)^2)` | 2.138 dB |
| pade `u(27+u^2)/(27+9u^2)`, clamped to +-1 | **0.387 dB** |

The pade clamp is the only candidate within the issue text's 0.5 dB, so the kernel uses it. It is
`u (27 + u^2) / (27 + 9 u^2)` with `u = t + 0.5`, clamped to `[-1, 1]`, minus its value at `t = 0`
(so silence stays silent); one divide per sample, no libm.

## The oversampling

The drive runs at 2x (linear interpolation up, a Hamming-windowed sinc half-band at 0.25 of the 2x
rate down). The table is the in-band error of each tap count against a 64-tap design at the same 2x
rate, in dB relative to the signal, at 100 Hz, 1 kHz, 3 kHz and 7.25 kHz (the organ's top wheel,
note-org10.md); the two designs are aligned by the lag that best matches them first.

| taps | error |
| --- | --- |
| 8 | -41.1 dB |
| 12 | -36.9 dB |
| 16 | **-44.1 dB** |
| 24 | -48.5 dB |
| 32 | -50.7 dB |
| 48 | -58.7 dB |
| 64 | -319.2 dB (the reference itself) |

The criterion is at or below -40 dB (the quietest product the measurement resolves against the
64-tap design's own error, about -50 dB). 8 taps meets it marginally and 12 does not; 16 taps meets
it with 4 dB of margin and is the length the kernel uses (16 MACs per input sample per channel per
rotor).