# Oscairn Effects

Oscairn's effects in Rust, on the [Oscairn plugin SDK](https://github.com/oscairn/oscairn/tree/main/sdk/rust). This
repository replaces the C++ effects of the [oscairn/sst-effects](https://github.com/oscairn/sst-effects) fork
(oscairn/oscairn#445): each effect is ported, proven equal to the C++ build (same plugin ids and parameters, saved
states loading unchanged, renders compared), and the Effects package (`org.oscairn.effects`) ships this build in
place of the C++ one. Every C++ plugin and mode is ported.

```text
dsp/       oscairn-effects-dsp: the effect kernels, no_std, no allocation
plugin/    oscairn-effects: the CLAP plugins (one binary), the host glue on the SDK
compare/   effects-compare: proves a port equal to the C++ build; the comparison cases and states
tests/     states/: the saved states of every published Effects version (from oscairn/sst-effects)
release/   the release manifest and its RFC 0043 claims
```

Yamaha, MONTAGE, MODX, SPX and VCM are trademarks of Yamaha Corporation; Roland, JUNO, VK, CE-1, SDD-320 and Dimension D are trademarks of Roland Corporation. Oscairn is not affiliated with or endorsed by either; the names only say which instrument's effect a mode emulates.

## Plugins

| Plugin | Id | Modes |
| --- | --- | --- |
| Oscairn FX Delay | `org.oscairn.effects.delay` | modes 1-6: Yamaha Tempo Cross Delay, Yamaha Cross Delay, Yamaha Tempo Delay Stereo, Yamaha Delay LR, Yamaha Delay LCR, Yamaha Tempo Delay Mono; and the Types Analog Delay: Oscairn, Yamaha Analog Delay Retro, Yamaha Analog Delay Modern, Control Delay: Oscairn, Yamaha Control Delay, Beat Repeat: Oscairn, Yamaha Beat Repeat, and Vinyl Break: Oscairn, Yamaha Vinyl Break |
| Oscairn FX Reverb | `org.oscairn.effects.reverb` | modes 1-9: Reverb 1, Reverb 2, Yamaha REV-X Hall, Yamaha SPX Hall, Yamaha SPX Stage, Yamaha R3 Hall (tank), Yamaha HD Hall, Yamaha HD Room, Yamaha HD Plate (mono tank); without a mode Yamaha REV-X Room, Yamaha R3 Room, Yamaha SPX Room, Yamaha R3 Plate; and the Types Gated Reverb, Reverse Reverb, Shimmer Reverb, Space Simulator, Damper Resonance and Early Reflection: Oscairn and a Yamaha model each |
| Oscairn FX EQ | `org.oscairn.effects.eq` | modes 1-4: Yamaha VCM EQ 501, Two-band, Three-band, Master EQ; and the Types Control Filter: Oscairn, Yamaha Control Filter, Mini Filter: Oscairn, Yamaha VCM Mini Filter, Auto Wah: Oscairn, Yamaha VCM Auto Wah, Touch Wah: Oscairn, Yamaha VCM Touch Wah, Pedal Wah: Oscairn, Yamaha VCM Pedal Wah, Dynamic Filter: Oscairn, Yamaha Dynamic Filter, Talking Modulator: Oscairn, Yamaha Talking Modulator, Isolator: Oscairn, Yamaha Isolator, Stereo Optimizer: Oscairn, Yamaha Stereophonic Optimizer, and Presence: Oscairn, Yamaha Presence |
| Oscairn FX Dynamics | `org.oscairn.effects.dynamics` | modes 1-2: Yamaha VCM Compressor 376, Yamaha Classic Compressor; without a mode Yamaha Classic Compressor Variation; and the Types Multiband Compressor: Oscairn, Yamaha Multi Band Comp, Downward Compressor: Oscairn, Yamaha Uni Comp Down, Upward Compressor: Oscairn, Yamaha Uni Comp Up, Parallel Compressor: Oscairn, Yamaha Parallel Comp, Mid/Side Compressor: Oscairn, Yamaha MS EQ Compressor, and Channel Strip: Oscairn, Yamaha Noise Gate Comp EQ |
| Oscairn FX Tremolo & Rotary | `org.oscairn.effects.tremolo-rotary` | modes 1-3: Yamaha Rotary Speaker 1, Yamaha Auto Pan, Yamaha Tremolo; and the Types Ring Modulator: Oscairn, Yamaha Ring Modulator, Dynamic Ring Modulator: Oscairn, Yamaha Dynamic Ring Modulator, Envelope Ring Modulator: Oscairn, Yamaha CS Ring Modulator, Auto Synth: Oscairn, Yamaha Auto Synth, Spiral Phaser: Oscairn, Yamaha Spiralizer P, Yamaha Tempo Spiralizer P, Spiral Flanger: Oscairn, Yamaha Spiralizer F, Yamaha Tempo Spiralizer F, and Slice: Oscairn, Yamaha Slice |
| Oscairn FX Chorus | `org.oscairn.effects.chorus` | modes 1-5: Yamaha G Chorus, Yamaha SPX Chorus, Yamaha 2 Modulator, Yamaha Symphonic, Yamaha Ensemble Detune; and the Types Flanger: Oscairn, Yamaha VCM Flanger, Yamaha Classic Flanger, Yamaha Tempo Flanger, Yamaha Dynamic Flanger, Yamaha Control Flanger, Phaser: Oscairn, Yamaha VCM Phaser Stereo, Yamaha VCM Phaser Mono, Yamaha Tempo Phaser, Yamaha Dynamic Phaser, Yamaha Control Phaser, Pitch Shifter: Oscairn, Yamaha Pitch Change, Tech Modulation: Oscairn, Yamaha Tech Modulation, Synth Chorus: Oscairn, Roland Juno-106 Chorus, Pedal Chorus: Oscairn, Roland CE-1, Dimension: Oscairn, Roland SDD-320, and Ensemble Tremolo: Oscairn, Yamaha GS1 Ensemble Tremolo |
| Oscairn FX Amp Chain | `org.oscairn.effects.amp-chain` | mode 1: Yamaha Multi FX; without a mode Yamaha Multi FX Full and Yamaha Multi FX Full Variation; and the Types Clean Combo: Oscairn, Yamaha Jazz Combo, Lo-Fi: Oscairn, Yamaha Lo-Fi, Harmonic Enhancer: Oscairn, Yamaha Harmonic Enhancer, Scooped Combo: Oscairn, Yamaha US Combo, Two-Channel Combo: Oscairn, Yamaha British Combo, Lead Stack: Oscairn, Yamaha British Lead, Yamaha US High Gain, Yamaha British Legend, Stereo Preamp: Oscairn, Yamaha Small Stereo, Amp Simulator: Oscairn, Yamaha Amp Simulator 1, Yamaha Amp Simulator 2, Comp Distortion Delay: Oscairn, Yamaha Comp Distortion Delay, Comp Distortion: Oscairn, Yamaha Comp Distortion, Bit Crusher: Oscairn, Yamaha Bit Crusher, Wave Folder: Oscairn, Yamaha Wave Folder, Modulated Drive: Oscairn, Yamaha Noisy, Turntable: Oscairn, Yamaha Digital Turntable, and Booster: Oscairn, Yamaha VCM Mini Booster |
| Oscairn FX Vocoder | `org.oscairn.effects.vocoder` | no modes, a second input for the modulator: Oscairn, Yamaha Vocoder |
| Oscairn Delay | `org.oscairn.delay` | moved from oscairn/oscairn `plugins/delay`, oscairn/oscairn#441 |

Maker models are packages of their own: `Models-Yamaha/` is `org.oscairn.effects.yamaha`, `Models-Roland/` is
`org.oscairn.effects.roland`.

Oscairn Rotary (`org.oscairn.rotary`) has no C++ counterpart: its parameters and models are documented in
[docs/rotary.md](docs/rotary.md), which a test keeps in step with the code.

The vocoder has no C++ counterpart either.

Every other plugin lists all of its C++ counterpart's parameters, with the same ids, names, modules, ranges, defaults,
flags and value texts (`plugin/src/tables.rs`, written by `compare/tables/gen.py` from the C++ build's own
parameter list).
Every parameter of every plugin is documented in [docs/parameters.md](docs/parameters.md), and the rotary's
models in [docs/models.md](docs/models.md); `plugin/tests/docs.rs` fails when the docs and the code disagree.

## Design

- **Kernels** (`dsp`) are the signal path alone: no allocation, no lock, no thread and no standard library unless the
  `std` feature is on (it is by default, for the platform's libm, which the C++ build called; without it the `libm`
  crate's). A kernel names the memory it needs at a rate and the glue hands it in on every call, so the same kernel
  runs on a heap buffer here and could run on a static arena in firmware. The `Kernel` trait is the seam a later
  portable-DSP backend would implement. CI builds the crate for `thumbv7em-none-eabihf` to keep it that way.
- **Glue** (`plugin`) is everything CLAP: the parameter tables, the Mode parameter and building a mode's kernel on
  the main thread, the 16-frame block framing the C++ plugins had (its 16 frames are the reported latency), the C++
  state formats (`load_foreign`), denormals flushed to zero.

## Equal to the C++ build

- `cargo test` runs the C++ build's saved-state test against the port: every state every published version saved
  (`tests/states`) loads and reads back, renders finite, and saved again by the port renders the same; every state of
  0.2.0 and later also has the render digest its own published build wrote, and the port's render matches it within a
  relative 1e-4 (the digests of Reverb modes 3-6 are this build's: they are recalibrated on the reference since).
  `effects-compare save` writes a state as a given build saves it (how 0.3.9's were made).
- `effects-compare check` renders states through the published C++ build and the port in the same in-process host
  (4 s of the state test's signal, 37-frame blocks, at 44.1, 48 and 96 kHz) and compares parameters and value texts.
  The cases are `compare/cases-effects.txt` (all modes but the recalibrated Reverb 3, 4 and 6; against
  org.oscairn.effects 0.3.8, pinned by sha256 in `compare/reference.txt`) and `compare/cases-delay.txt` (against Oscairn Delay built from oscairn/oscairn); CI runs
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

## Still open

What the C++ plugins do that the SDK cannot yet (oscairn/oscairn#403's next slices):

- native effect contexts (`oscairn.effect-contexts`), tail and render-mode extensions;
- parameters hidden by mode at run time (`CLAP_PARAM_IS_HIDDEN` and `oscairn.ui` hints for the selected mode only);
- text to value for named steps (the SDK parses numbers only).

And in this repository: the rate matcher's work on a worker thread (it matches on the audio thread now, as the C++
build did offline). `cargo test --release -p oscairn-effects-dsp --test bench rate_match -- --nocapture` times it at
48 kHz: on an Apple M5 Ultra one changed EQ section takes up to 0.7 ms (median 0.03 ms), five at once up to 1.3 ms,
and a delay's damping 0.1 ms. Not measured on a Cortex-A53, where a 128-frame block lasts 2.7 ms.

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
