# Saved states of published plugin versions

Laid out `tests/states/<plugin id>/<plugin version>/*.state`, as oscairn/packages' state check reads them, one
directory per published version of each `org.oscairn.effects.*` plugin. The states are those saved by the published
macOS arm64 build of the package that shipped that plugin version (release record sha256 checked). Each `.state`
file is a plugin state exactly as the plugin saves it (`oscairn-effects-1 <plugin id>` and one `parameter id=value`
line per parameter). No two package versions shipped the same plugin version, so each has one set.

Plugin versions by package version (0.1.0 and 0.1.1 read from the C++ sources' version strings, the others from each
release's oscairn-release.json; they have no builds left, so no digests):

| Package | reverb | eq | delay | dynamics | tremolo-rotary | chorus | amp-chain | org.oscairn.delay | org.oscairn.rotary | vocoder |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0.1.0 | 0.5.0 | 0.1.0 | 0.1.0 | 0.2.0 | | | | | |
| 0.1.1 | 0.5.1 | 0.1.1 | 0.1.1 | 0.2.1 | | | | | |
| 0.2.0 | 0.5.2 | 0.1.2 | 0.2.0 | 0.2.2 | 0.2.0 | | | | |
| 0.2.1 | 0.5.3 | 0.1.3 | 0.2.1 | 0.2.3 | 0.2.1 | | | | |
| 0.3.5 | 0.5.9 | 0.1.9 | 0.2.7 | 0.3.1 | 0.2.7 | 0.2.4 | 0.2.2 | | |
| 0.3.6 | 0.6.0 | 0.1.10 | 0.2.8 | 0.3.2 | 0.2.8 | 0.2.5 | 0.2.3 | | |
| 0.3.7 | 0.6.1 | 0.1.11 | 0.2.9 | 0.3.3 | 0.2.9 | 0.2.6 | 0.2.4 | | |
| 0.3.8 | 0.7.0 | 0.1.12 | 0.2.10 | 0.3.4 | 0.2.10 | 0.2.7 | 0.2.5 | | |
| 0.3.9 | 0.7.1 | 0.1.13 | 0.2.11 | 0.3.5 | 0.2.11 | 0.2.8 | 0.2.6 | | |
| 0.4.1 | 0.8.0 | 0.2.0 | 0.3.0 | 0.4.0 | 0.3.0 | 0.3.0 | 0.3.0 | 0.2.0 | |
| 0.4.5 | 0.8.1 | 0.2.1 | 0.3.1 | 0.4.1 | 0.3.1 | 0.3.1 | 0.3.1 | 0.2.1 | 0.2.1 |
| 0.5.1 | 0.9.0 | 0.3.0 | 0.4.0 | 0.5.0 | 0.4.0 | 0.4.0 | 0.4.0 | 0.3.0 | 0.3.0 |
| 0.5.2 | 0.9.1 | 0.3.1 | 0.4.1 | 0.5.1 | 0.4.1 | 0.4.1 | 0.4.1 | 0.3.1 | 0.3.1 |
| 0.6.0 | 0.10.0 | 0.4.0 | 0.5.0 | 0.6.0 | 0.5.0 | 0.5.0 | 0.5.0 | 0.4.0 | 0.4.0 |
| 0.6.1 | 0.10.1 | 0.4.1 | 0.5.1 | 0.6.1 | 0.5.1 | 0.5.1 | 0.5.1 | 0.4.1 | 0.4.1 |
| 0.7.1 | 0.11.0 | 0.5.0 | 0.6.0 | 0.7.0 | 0.6.0 | 0.6.0 | 0.6.0 | 0.5.0 | 0.5.0 | 0.1.1 |
| 0.7.4 | 0.11.1 | 0.5.1 | 0.6.1 | 0.7.1 | 0.6.1 | 0.6.1 | 0.6.1 | 0.5.1 | 0.5.1 | 0.1.2 |
| 0.7.5 | 0.11.2 | 0.5.2 | 0.6.2 | 0.7.2 | 0.6.2 | 0.6.2 | 0.6.2 | 0.5.2 | 0.5.2 | 0.1.3 |
| 0.7.7 | 0.11.3 | 0.5.3 | 0.6.3 | 0.7.3 | 0.6.3 | 0.6.3 | 0.6.3 | 0.5.3 | 0.5.3 | 0.1.4 |
| 0.8.0 | 0.11.4 | 0.5.4 | 0.6.4 | 0.7.4 | 0.6.4 | 0.6.4 | 0.6.4 | 0.5.4 | 0.5.4 | 0.1.5 |
| 0.9.0 | 0.11.5 | 0.5.5 | 0.6.5 | 0.7.5 | 0.6.5 | 0.6.5 | 0.6.5 | 0.5.5 | 0.5.5 | 0.1.6 |
| 0.9.1 | 0.11.6 | 0.5.6 | 0.6.6 | 0.7.6 | 0.6.6 | 0.6.6 | 0.6.6 | 0.5.6 | 0.5.6 | 0.1.7 |
| 0.9.2 | 0.11.7 | 0.5.7 | 0.6.7 | 0.7.7 | 0.6.7 | 0.6.7 | 0.6.7 | 0.5.7 | 0.5.7 | 0.1.8 |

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
blocks. The current build must match within a relative 1e-4. The exceptions are the reverb's `mode-3` to `mode-6`,
whose sound was changed on purpose after 0.9.0 (Hall A's tank, Hall B's and Hall C's level, the tank modes' Mix
law): their `.render` files are written by the build that made the change.

The states of package 0.2.0, 0.2.1 and 0.3.9 were made with their published builds (release asset sha256 as in the
release record) by `effects-compare save <build> <plugin id> <state> <out>`: the state of the
nearest later version loaded into that build and saved again (the 0.3.8 states into 0.3.9, the
0.3.5 states into 0.2.x, skipping what the build does not have: chorus and amp-chain, dynamics
mode 2). The `.render` files come from `effects-compare render` on the same build; the
package 0.3.8's, redone that way, came out byte for byte as they were. The 0.3.9 states are the
0.3.8 states byte for byte (0.3.9 saves the same text).

The package 0.7.1 states are the 0.6.1 states loaded into 0.7.1's published macOS arm64 build and saved again (its
binary state), with `.render` files from that build. The vocoder, first published in 0.7.1, has only `default.state`
(saved from the defaults).

The package 0.7.4 states are the 0.7.1 states loaded into 0.7.4's published macOS arm64 build and saved again, with
`.render` files from that build (except reverb `mode-3.render`, written from the rebuilt Hall A in 0.7.5).

The package 0.7.5 states are the 0.7.4 states loaded into 0.7.5's published macOS arm64 build and saved again, with
`.render` files from that build.

The package 0.7.7 states match the 0.7.5 format and renders (only RT-safety guards were added between 0.7.5 and 0.7.7).

The package 0.8.0 states match the 0.7.7 format and renders (only data-driven Roland models and P2 RT-safety hardening were added between 0.7.7 and 0.8.0).

The package 0.9.0 states capture the 0.9.0 release (9-line modulated FDN Hall D/Room A/Plate A and smooth Parametric EQ curve widget).

The package 0.9.1 states capture the 0.9.1 release (EnsembleChorus + RT-safety, state restore, and rotary noise wakeup hardening).

The package 0.9.2 states capture the 0.9.2 release (va-dsp update to 6db7a56; same state format and renders as 0.9.1).

When a version is published, add its directory the same way and keep the older ones.
