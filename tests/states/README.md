# Saved states of published package versions

One directory per published `org.oscairn.effects` package version, one per plugin inside it,
holding states saved by that version's own published macOS arm64 build (release record
sha256 checked, state saved through the host's `oscairn-plugin-check`, which keeps the
saved state of the plugin it plays). Each `.state` file is a plugin state exactly as the
plugin saves it (`oscairn-effects-1 <plugin id>` and one `parameter id=value` line per
parameter).

| Package version | Plugins in it |
| --- | --- |
| 0.1.0, 0.1.1 | reverb, eq, delay, dynamics |
| 0.2.0, 0.2.1 | reverb, eq, delay, dynamics, tremolo-rotary |
| 0.3.5, 0.3.6, 0.3.7, 0.3.8, 0.3.9 | reverb, eq, delay, dynamics, tremolo-rotary, chorus, amp-chain |

Per plugin: `default.state` (nothing changed), then non-default states. Reverb has
`mode-N.state` for every mode that version has (Mode set, plus two of the mode's parameters
moved). Every other plugin has `tweak-mode-D.state` (its default mode, two parameters moved)
and, when that version has more than one mode, `mode-N.state` for its highest mode.

Why every published version is covered: the state format (`oscairn-effects-1`, the
plugin id, parameter ids) has not changed since 0.1.0. Every parameter id a covered version
saves exists in the current build with the same module, name, range, default and stepping,
except Mode, whose range only grew (modes are never renumbered), and the current load skips
unknown ids and keeps defaults for missing ones. No published version needs a conversion.

Every `.state` is loaded by the test "States saved by published package versions open in
this build" (`plugin/tests/states.rs`): it must load, every parameter must read back as
saved, and the plugin must render a finite signal. Every state of 0.2.0 and later also has a
`.render` file written by that version's own published macOS arm64 build: the RMS of each 1200
samples of the left, then the right channel, for the test's own signal at 48 kHz in 37-sample
blocks. The current build must match within a relative 1e-4.

0.2.0, 0.2.1 and 0.3.9 were made with their published builds (release asset sha256 as in the
release record) by `effects-compare save <build> <plugin id> <state> <out>`: the state of the
nearest later version loaded into that build and saved again (the 0.3.8 states into 0.3.9, the
0.3.5 states into 0.2.x, skipping what the build does not have: chorus and amp-chain, dynamics
mode 2). The `.render` files come from `effects-compare render` on the same build; the
0.3.8 ones, redone that way, came out byte for byte as they were. The 0.3.9 states are the
0.3.8 states byte for byte (0.3.9 saves the same text).

When a version is published, add its directory the same way and keep the older ones.
