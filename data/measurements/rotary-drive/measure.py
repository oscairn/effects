#!/usr/bin/env python3
"""Choose the rotary drive's curve and oversampling filter from measurements.

Two questions, both answered with numbers the kernel's constants are taken from:

1. Which bounded, cheap curve is within 0.5 dB of the reference tube-like curve
   `tanh(t + b) - tanh(b)` (the issue text's "smooth tube-like asymmetric saturation")?
2. How long must the 2x half-band down-sampling filter be before the oversampled
   drive's in-band error (aliasing plus imaging) is at or below -40 dB relative to
   the signal, measured against a 64-tap design at the same 2x rate?

Run: python3 data/measurements/rotary-drive/measure.py
Prints the two tables; the kernel's constants are read from them.
"""

import math

RATE = 48000.0
BIAS = 0.5
# The criterion for the 2x filter: the in-band error at or below this level, in dB
# relative to the signal. -40 dB is the quietest product the measurement resolves
# against the 64-tap design's own error (about -50 dB).
CRITERION = -40.0


def db(x):
    return 20.0 * math.log10(max(abs(x), 1e-12))


# ---------------------------------------------------------------- the curve

def ref(t):
    return math.tanh(t + BIAS) - math.tanh(BIAS)


def cubic(u):
    if u > 1.0:
        return 1.0
    if u < -1.0:
        return -1.0
    return 1.5 * u - 0.5 * u * u * u


def c_cubic(t):
    return cubic(t + BIAS) - cubic(BIAS)


def c_sqrt(t):
    # a * (t + b) / sqrt(1 + (t + b)^2), minus its value at 0
    a, b = 1.30, BIAS
    return a * (t + b) / math.sqrt(1.0 + (t + b) ** 2) - a * b / math.sqrt(1.0 + b * b)


def c_pade(t):
    # u (27 + u^2) / (27 + 9 u^2), clamped to +-1, minus its value at 0
    def p(u):
        v = u * (27.0 + u * u) / (27.0 + 9.0 * u * u)
        return max(-1.0, min(1.0, v))
    return p(t + BIAS) - p(BIAS)


CURVES = [("cubic clamp", c_cubic), ("sqrt rational", c_sqrt), ("pade clamp", c_pade)]


def curve_table():
    worst = {name: 0.0 for name, _ in CURVES}
    for i in range(-4000, 4001):
        t = i / 1000.0
        r = ref(t)
        if abs(r) < 1e-3:
            continue
        for name, f in CURVES:
            worst[name] = max(worst[name], abs(db(f(t)) - db(r)))
    return worst


# ---------------------------------------------------------- the oversampling

def halfband(n):
    """A Hamming-windowed sinc half-band low-pass at 0.25 of the 2x rate, n taps."""
    c = (n - 1) / 2.0
    h = []
    for i in range(n):
        x = 0.5 * (i - c)
        s = 1.0 if x == 0.0 else math.sin(2.0 * math.pi * x) / (2.0 * math.pi * x)
        # Hamming window
        w = 0.54 - 0.46 * math.cos(2.0 * math.pi * i / (n - 1))
        h.append(s * w)
    return h


def upsample_linear(x):
    """2x, linear interpolation between samples."""
    out = []
    for i in range(len(x) - 1):
        out.append(x[i])
        out.append(0.5 * (x[i] + x[i + 1]))
    out.append(x[-1])
    out.append(x[-1])
    return out


def downsample(h, y):
    n = len(h)
    out = []
    for m in range((n + 1) // 2, (len(y) - 1) // 2 + 1):
        acc = 0.0
        for k in range(n):
            acc += h[k] * y[2 * m - k]
        out.append(acc)
    return out



def drive_render(x, h, f):
    y = upsample_linear(x)
    y = [f(t) for t in y]
    return downsample(h, y)


def sine(freq, n):
    return [0.5 * math.sin(2.0 * math.pi * freq * i / RATE) for i in range(n)]


def best_shift(want, got, lo, hi):
    """The lag in [lo, hi] that makes `got` match `want` best, and the error there."""
    n = len(want) - hi - 10
    best = None
    for lag in range(lo, hi + 1):
        err = sum((got[i] - want[i + lag]) ** 2 for i in range(200, n))
        if best is None or err < best[1]:
            best = (lag, err)
    return best


def oversampling_table():
    # The error of each 2x half-band against a 64-tap one at the same 2x rate (whose own
    # error is about -50 dB), relative to the signal: the two designs have different group
    # delays, so the lag that best aligns them is found first and the error is measured
    # there. The error is the aliasing and imaging the shorter filter leaves in band.
    rows = []
    ref = halfband(64)
    for n in (8, 12, 16, 24, 32, 48, 64):
        h = halfband(n)
        worst = -1e9
        for f0 in (100.0, 1000.0, 3000.0, 7250.0):
            x = sine(f0, 1500)
            want = drive_render(x, ref, c_pade)
            got = drive_render(x, h, c_pade)
            _, err = best_shift(want, got, -40, 40)
            sig = sum(v * v for v in want[200:len(want) - 100])
            worst = max(worst, 10.0 * math.log10(max(err, 1e-30) / sig))
        rows.append((n, worst))
    return rows


if __name__ == "__main__":
    print("curve, max |dB deviation| from tanh(t+0.5)-tanh(0.5) over t in [-4,4]:")
    for name, w in curve_table().items():
        print(f"  {name:14s} {w:.3f} dB")
    print(f"2x oversampling, in-band error against a 64-tap design, dB (criterion {CRITERION:.0f}):")
    for n, w in oversampling_table():
        print(f"  {n:2d} taps: {w:.1f} dB")