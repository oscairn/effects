# Oscairn Effects

Oscairn's effects in Rust, on the [Oscairn plugin SDK](https://github.com/oscairn/oscairn/tree/main/sdk/rust). This
repository replaces the C++ effects of the [oscairn/sst-effects](https://github.com/oscairn/sst-effects) fork
(oscairn/oscairn#445): each effect is ported, proven equal to the C++ build (same plugin ids and parameters, saved
states loading unchanged, renders compared), and only then does the Effects package switch to this build. The port is
in progress; the C++ build is still the one Oscairn ships.

```text
dsp/       oscairn-effects-dsp: the effect kernels, no_std, no allocation
plugin/    oscairn-effects: the CLAP plugins (one binary), the host glue on the SDK
compare/   effects-compare: proves a port equal to the C++ build; the comparison cases and states
tests/     states/: the saved states of every published Effects version (from oscairn/sst-effects)
release/   the release manifest and its RFC 0043 claims
```

Yamaha, MONTAGE, MODX, SPX and VCM are trademarks of Yamaha Corporation. Oscairn is not affiliated with or endorsed by Yamaha; the names only say which instrument's effect a mode emulates.

## Ported so far

| Plugin | Id | Ported | Not yet |
| --- | --- | --- | --- |
| Oscairn FX Delay | `org.oscairn.effects.delay` | all (modes 1-6: Yamaha Tempo Cross Delay, Yamaha Cross Delay, Yamaha Tempo Delay Stereo, Yamaha Delay LR, Yamaha Delay LCR, Yamaha Tempo Delay Mono) | |
| Oscairn FX Reverb | `org.oscairn.effects.reverb` | all (modes 1-9: Reverb 1, Reverb 2, Yamaha REV-X Hall, Yamaha SPX Hall, Yamaha SPX Stage, Yamaha R3 Hall (tank), Yamaha HD Hall, Yamaha HD Room, Yamaha HD Plate (mono tank)) | |
| Oscairn FX EQ | `org.oscairn.effects.eq` | all (modes 1-4: Yamaha VCM EQ 501, Two-band, Three-band, Master EQ) | |
| Oscairn FX Dynamics | `org.oscairn.effects.dynamics` | all (modes 1-2: Yamaha VCM Compressor 376, Yamaha Classic Compressor) | |
| Oscairn FX Tremolo & Rotary | `org.oscairn.effects.tremolo-rotary` | all (modes 1-3: Yamaha Rotary Speaker 1, Yamaha Auto Pan, Yamaha Tremolo) | |
| Oscairn FX Chorus | `org.oscairn.effects.chorus` | all (modes 1-5: Yamaha G Chorus, Yamaha SPX Chorus, Yamaha 2 Modulator, Yamaha Symphonic, Yamaha Ensemble Detune) | |
| Oscairn FX Amp Chain | `org.oscairn.effects.amp-chain` | all (mode 1: Yamaha Multi FX) | |
| Oscairn Delay | `org.oscairn.delay` | all (moved from oscairn/oscairn `plugins/delay`, oscairn/oscairn#441) | |

All C++ plugins and modes are now ported.

Oscairn Rotary (`org.oscairn.rotary`) has no C++ counterpart: its parameters and models are documented in
[docs/rotary.md](docs/rotary.md), which a test keeps in step with the code.

Every plugin lists all of its C++ counterpart's parameters, with the same ids, names, modules, ranges, defaults,
flags and value texts (`plugin/src/tables.rs`, written by `compare/tables/gen.py` from the C++ build's own
parameter list). A mode not ported yet passes its input through.
Every parameter of every plugin is documented in [docs/parameters.md](docs/parameters.md), and the rotary's
models in [docs/models.md](docs/models.md); `plugin/tests/docs.rs` fails when the docs and the code disagree.

## Design

- **Kernels** (`dsp`) are the signal path alone: no allocation, no lock, no thread and no standard library unless the
  `std` feature is on (it is by default, for the platform's libm, which the C++ build called; without it the `libm`
  crate's). A kernel names the memory it needs at a rate and the glue hands it in on every call, so the same kernel
  runs on a heap buffer here and could run on a static arena in firmware. The `Kernel` trait is the seam a later
  portable-DSP backend would implement. CI builds the crate for `thumbv7em-none-eabihf` to keep it that way.
- **Glue** (`plugin`) is everything CLAP: the parameter tables, the Mode parameter and building a mode's kernel on
  the main thread, the 16-frame block framing the C++ plugins had (and its 16-frame latency), the C++ state formats
  (`load_foreign`), denormals flushed to zero.

## Equal to the C++ build

- `cargo test` runs the C++ build's saved-state test against the port: every state every published version saved
  (`tests/states`) loads and reads back, renders finite, and saved again by the port renders the same; where 0.3.8's
  render digest exists for a ported mode, the render matches it within a relative 1e-4.
- `effects-compare check` renders states through the published C++ build and the port in the same in-process host
  (4 s of the state test's signal, 37-frame blocks, at 44.1, 48 and 96 kHz) and compares parameters and value texts.
  The cases are `compare/cases-effects.txt` (against org.oscairn.effects 0.3.8, pinned by sha256 in
  `compare/reference.txt`) and `compare/cases-delay.txt` (against Oscairn Delay built from oscairn/oscairn); CI runs
  them on macOS arm64 and Linux x86_64 and arm64. The tolerance is 1e-6 of the reference's peak: the kernels are ported
  operation for operation in the same precision, but a C++ compiler may fuse a multiply and an add into one rounding
  (Rust never does), which moves a double's last bit. Measured in CI: Linux x86_64 bit for bit; macOS and Linux arm64
  at most 6.8e-8 (Oscairn Delay bit for bit on all three).

```sh
compare/references.sh macos-arm64 ref      # the C++ builds: the published one and Oscairn Delay
cargo build --release
target/release/effects-compare check ref/oscairn-effects-macos-arm64.clap target/release/liboscairn_effects.dylib compare/cases-effects.txt
target/release/effects-compare check ref/oscairn-delay-macos-arm64.clap target/release/liboscairn_effects.dylib compare/cases-delay.txt
```

## Before the switch

What the C++ plugins do that the SDK cannot yet (oscairn/oscairn#403's next slices):

- native effect contexts (`oscairn.effect-contexts`), latency (the 16 frames), tail and render-mode extensions;
- parameters hidden by mode at run time (`CLAP_PARAM_IS_HIDDEN` and `oscairn.ui` hints for the selected mode only);
- text to value for named steps (the SDK parses numbers only).

And in this repository: the rate matcher's work on a worker thread (it matches on the audio thread now, as the C++
build did offline), the remaining modes and plugins, and the reverb modes replacing the stock SST ones.

## Cost

The effects must not cost more CPU than the C++ build did on the device (a Cortex-A53). `tests/cost-gate.sh` counts the
instructions of one 128-frame block at 48 kHz, for each of the 78 cases in `tests/cost-cases.txt` (every plugin and
mode, with a signal and with silence), with callgrind on arm64 Linux in Docker, and fails a case more than 2 % over
`tests/cost-baseline.txt` (the C++ gate's tolerance). It needs an arm64 Docker with the images `rust:1.95-bookworm` and
one holding valgrind (`fm-cost-img`: Ubuntu 24.04 arm64, valgrind, g++, cmake, git):

```sh
tests/cost-gate.sh fm-cost-img            # check against the baseline (about 3 minutes)
tests/cost-gate.sh fm-cost-img --update   # recount and rewrite the baseline, after a change meant to move it
DOCKER=<command> tests/cost-gate.sh ...   # a docker wrapper, if the machine needs one
```

Run it before every release, and after any change to a kernel; it is not in CI. `tests/cost-vs-cpp.txt` compares the
baseline with the C++ 0.3.9 build, counted by `tests/cost-cpp.sh` the same way (the C++ checkout is only read).

## License

AGPL-3.0-or-later (LICENSE). The SDK and its CLAP bindings are MIT; their license files ship in each release.
