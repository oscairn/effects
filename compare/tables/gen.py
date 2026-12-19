#!/usr/bin/env python3
"""Writes plugin/src/tables.rs from the C++ build's parameter dumps (effects-compare dump <clap> <id> > <name>.tsv):
the same ids, names, modules, ranges, defaults and flags, and each parameter's value text format, inferred from the
dumped texts and checked against every one of them. Run from this folder: python3 gen.py > ../../plugin/src/tables.rs
"""
import re, sys

CATEGORIES = [
    ("reverb", "REVERB"),
    ("delay", "DELAY"),
    ("eq", "EQ"),
    ("dynamics", "DYNAMICS"),
    ("tremolo-rotary", "TREMOLO_ROTARY"),
    ("chorus", "CHORUS"),
    ("amp-chain", "AMP_CHAIN"),
]
HIDDEN = 0x4
MIX_NAMES = {"Mix", "Horn Depth", "L/R Depth", "AM Depth"}


def f32(x):
    import struct
    return struct.unpack("f", struct.pack("f", x))[0]


def probe(lo, hi, default, stepped):
    if stepped and hi - lo <= 256:
        return [float(v) for v in range(int(lo), int(hi) + 1)]
    return [lo + (hi - lo) * k / 40 for k in range(41)] + [default]


def fmt_float(v, dp, unit):
    # As std::format "{:.{}f} {}" of the float value; Python's % on the exact double of a float rounds the same way.
    return "%.*f %s" % (dp, f32(v), unit)


def infer(lo, hi, default, flags, texts, module, pname):
    # Reverb2.h's paramAt uses these ParamMetaData formats; Reverb 1 stays unported.
    if module == "Reverb 2":
        if pname in {"Pre-Delay", "Decay Time"}:
            return "Fmt::Log2Seconds"
        if pname in {"Room Size", "Diffusion", "Buildup", "Modulation", "LF Damping", "HF Damping", "Mix"}:
            return "Fmt::Percent"
    stepped = flags & 1
    values = probe(lo, hi, default, stepped)
    if stepped:
        if all(t == str(int(round(v))) for v, t in zip(values, texts)):
            return "Fmt::Int"
        return "Fmt::Labels(&[%s])" % ", ".join('"%s"' % t.replace('"', '\\"') for t in texts)
    m = re.fullmatch(r"-?\d+(?:\.(\d+))? (.*)", texts[-1])
    if m:
        dp, unit = len(m.group(1) or ""), m.group(2)
        if all(fmt_float(v, dp, unit) == t for v, t in zip(values, texts)):
            return 'Fmt::Float(%d, "%s")' % (dp, unit)
    return "Fmt::Unported"


def main():
    out = ["// SPDX-License-Identifier: AGPL-3.0-or-later",
           "// Written by compare/tables/gen.py from the C++ build's parameter dumps (compare/tables/*.tsv): do not edit.",
           "// Every parameter of every mode, as the C++ plugins list them; Fmt::Unported marks a value text this port",
           "// does not reproduce yet (the stock SST reverbs' modes, which are being replaced).",
           "use crate::text::Fmt;",
           "use oscairn_plugin::sys::oscairn_role::OSCAIRN_ROLE_MIX;",
           "use oscairn_plugin::Param;",
           ""]
    for name, const in CATEGORIES:
        rows = [l.rstrip("\n").split("\t") for l in open(name + ".tsv")]
        modes = {}
        for r in rows:
            modes.setdefault(r[2], []).append(r[1])
        params, fmts = [], []
        for pid, pname, module, lo, hi, default, flags, texts in rows:
            pid, lo, hi, default, flags = int(pid), float(lo), float(hi), float(default), int(flags, 16) & ~HIDDEN
            texts = texts.split("|")
            if pid == 1:
                params.append('Param::new(1, "Mode", %r, %r, %r).flags(%#x).priority(1)' % (lo, hi, default, flags))
                fmts.append("Fmt::Labels(&[%s])" % ", ".join('"%s"' % t for t in texts))
                continue
            role = pname in MIX_NAMES or (pname == "Output Level" and "Mix" not in modes[module])
            params.append('Param::new(%d, "%s", %r, %r, %r).module("%s").flags(%#x).priority(%d)%s'
                          % (pid, pname, lo, hi, default, module, flags, 2 + (pid & 0xff), ".role(OSCAIRN_ROLE_MIX)" if role else ""))
            fmts.append(infer(lo, hi, default, flags, texts, module, pname))
        out.append("pub const %s: &[Param] = &[" % const)
        out += ["    %s," % p for p in params]
        out.append("];")
        out.append("pub const %s_TEXT: &[Fmt] = &[" % const)
        out += ["    %s," % f for f in fmts]
        out.append("];")
        out.append("")
    print("\n".join(out))


main()
