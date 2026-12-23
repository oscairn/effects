# Oscairn Effects

Oscairn Effects (`org.oscairn.effects`) is the official suite of ten CLAP audio effects for Oscairn, covering reverb, delay, EQ, dynamics, modulation, vocoding, rotary speakers, and guitar/keyboard amp chains.

## What it does

The Effects package provides the everyday mixing tools and character processors needed to polish any instrument or full performance:

- **Oscairn FX Reverb** (`org.oscairn.effects.reverb`) — concert halls, rooms, stages, plates, plus gated, reverse, shimmer, space-simulator, and early-reflection reverbs.
- **Oscairn FX Delay** (`org.oscairn.effects.delay`) — stereo, mono, cross, LR, and LCR delays (with tempo sync), plus Analog Delay, Control Delay, Beat Repeat and Vinyl Break types.
- **Oscairn FX EQ** (`org.oscairn.effects.eq`) — two-band, three-band, vintage-style parametric, and master equalizers, plus Control Filter, Mini Filter, Dynamic Filter, Auto Wah, Touch Wah, Pedal Wah, Talking Modulator, Isolator, Stereo Optimizer and Presence types.
- **Oscairn FX Dynamics** (`org.oscairn.effects.dynamics`) — classic and vintage FET-style compressors, plus multiband, downward, upward, parallel, and mid/side compressors and a channel strip (gate, compressor, EQ).
- **Oscairn FX Chorus** (`org.oscairn.effects.chorus`) — chorus, symphonic, dual-modulator, and ensemble detune modes, plus dedicated Flanger, Phaser, Pitch Shifter, Tech Modulation, Synth Chorus, Pedal Chorus, Dimension and Ensemble Tremolo types.
- **Oscairn FX Tremolo & Rotary** (`org.oscairn.effects.tremolo-rotary`) — tremolo, stereo auto-pan, and rotary speaker modulation, plus Ring Modulator, Dynamic Ring Modulator, Envelope Ring Modulator, Auto Synth, Spiral Phaser, Spiral Flanger and tempo-locked Slice types.
- **Oscairn FX Amp Chain** (`org.oscairn.effects.amp-chain`) — multi-effects, combo, lead and simulated amplifiers for electric pianos, organs, clavs, and guitars, plus Lo-Fi, Harmonic Enhancer, Comp Distortion Delay, Comp Distortion, Bit Crusher, Wave Folder, Modulated Drive, Turntable and Booster types.
- **Oscairn FX Vocoder** (`org.oscairn.effects.vocoder`) — a filter-bank vocoder with a second stereo input for the modulator: formant shift, ten band gains, consonants passed beside the bands, and noise for whispering.
- **Oscairn Delay** (`org.oscairn.delay`) — lightweight, clean stereo feedback delay.
- **Oscairn Rotary** (`org.oscairn.rotary`) — dedicated dual-rotor rotary speaker cabinet built specifically for organ and electric piano chains.

## How it works

All ten plugins are shipped together in a single, zero-allocation real-time audio bundle designed for low-latency live performance:

- **Type & Mode selection** — each multi-mode effect lets you choose a processing **Type** or **Mode** (such as Hall vs. Plate reverb, or Chorus vs. Flanger vs. Phaser) and exposes the controls tailored to that processor.
- **Dedicated Rotary Speaker (`org.oscairn.rotary`)** — splits the incoming signal at an adjustable crossover into a high-frequency horn rotor and a low-frequency drum rotor, each with independent slow/fast speeds, acceleration and braking inertia, Doppler pitch shift, amplitude modulation, dual-microphone placement (distance and angle), cabinet tone, and per-rotor amplifier drive.

## Models & customization

Every effect in the suite works out of the box with no extra downloads.

- **Built-in Neutral & Oscairn defaults** — multi-mode effects include built-in **Oscairn** defaults alongside their classic studio modes, and **Oscairn Rotary** includes the built-in **Neutral** rotary cabinet model (`org.oscairn.rotary.neutral`).
- **RFC 0052 Rotary Speaker models** — **Oscairn Rotary** supports installable JSON model packages (stored under `Items/org.oscairn.effects.rotary-model/`) that define custom cabinet geometry, rotor speeds, inertia times, tone curves, and overdrive character. You can install additional model packs or create your own JSON model file.

## Further reading

- [Parameters reference](parameters.md) — complete parameter list for every effect plugin.
- [Rotary speaker guide](rotary.md) — detailed walkthrough of `Oscairn Rotary` parameters and cabinet modeling.
- [Models](models.md) — how rotary speaker models work and how to install or author your own.
- [Repository README](../README.md) — building from source and developer documentation.
