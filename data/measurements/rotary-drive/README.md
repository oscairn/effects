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
`u (27 + u^2) / (27 + 9 u^2)` with `u = t + 0.5`, which reaches 1 at `u = 3` with zero slope and is
held at +-1 past it (`measure.py` clamps the same way), minus its value at `t = 0` (so silence stays
silent); one divide per sample, no libm.

## The oversampling

The drive runs at 2x: a half-band low-pass up (zero-stuffed, so the 2x sample on an input sample is
that sample), the curve on both 2x samples, the same half-band down. The half-band is a
Hamming-windowed sinc at a quarter of the 2x rate, 31 taps, eight nonzero side taps (`halfband` in
`measure.py`). Its gain at 96 kHz, from `results.txt`: flat to 16 kHz, -0.3 dB at 20 kHz, -6 dB at
24 kHz (the half-band point), -29 dB at 28 kHz and -52 dB or lower from 32 kHz up, so what the curve
makes between 32 and 48 kHz does not fold into the band. The kernel's test
`the_drive_does_not_alias_audibly_at_48k` drives 7 kHz hard: its folded 6th and 7th harmonics are
74.5 dB under the tone with this path, 24.0 dB with the curve at the base rate.
