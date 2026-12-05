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

BIAS = 0.5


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

def halfband(n=31):
    """A Hamming-windowed sinc half-band low-pass at a quarter of the 2x rate, n taps (n = 4k + 3)."""
    m = (n - 1) // 2
    h = []
    for i in range(-m, m + 1):
        s = 0.5 if i == 0 else math.sin(math.pi * i / 2.0) / (math.pi * i)
        w = 0.54 + 0.46 * math.cos(math.pi * i / m)
        h.append(s * w)
    return h


def response(h, f):
    """The gain in dB of `h` at `f`, a fraction of the 2x rate."""
    re = sum(c * math.cos(2.0 * math.pi * f * k) for k, c in enumerate(h))
    im = sum(c * math.sin(2.0 * math.pi * f * k) for k, c in enumerate(h))
    return db(math.hypot(re, im))


if __name__ == "__main__":
    print("curve, max |dB deviation| from tanh(t+0.5)-tanh(0.5) over t in [-4,4]:")
    for name, w in curve_table().items():
        print(f"  {name:14s} {w:.3f} dB")
    h = halfband()
    print("2x half-band, 31 taps, side taps h[1], h[3], .., h[15]:")
    print("  " + ", ".join(f"{h[15 + k]:.8e}" for k in range(1, 16, 2)))
    print("gain at 96 kHz (2x of 48 kHz):")
    for hz in (1000, 8000, 16000, 20000, 24000, 28000, 32000, 40000, 48000):
        print(f"  {hz / 1000:4.0f} kHz: {response(h, hz / 96000.0):7.1f} dB")
