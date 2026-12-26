// SPDX-License-Identifier: AGPL-3.0-or-later
//! The C++ build's saved-state test, kept passing by the port (tests/states, from oscairn/sst-effects): every state a
//! published Effects version saved, for a plugin this build has, loads; every parameter reads back as saved; the
//! render is finite; and where the state has a render digest (.render, written by that version's own build: the RMS of
//! each 1200 frames, left then right) and the state's mode is ported, the port's render matches it within a relative
//! 1e-4 (reverb modes 3-6 were recalibrated after 0.9.0: their digests are that build's). Every state of 0.2.0 and later has one; the release's RFC 0043 claim (release/release.conf) starts no earlier. Then each
//! state saved again by the port loads into a fresh instance and renders the same, bit for bit.
use oscairn_effects::clap_entry;
use oscairn_plugin::clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use oscairn_plugin::testing::Harness;
use std::ffi::CString;
use std::path::{Path, PathBuf};

/// The modes this build runs, by plugin (the others pass their input through).
const PORTED: &[(&str, u32)] = &[
    ("org.oscairn.effects.amp-chain", 1),
    ("org.oscairn.effects.chorus", 1),
    ("org.oscairn.effects.chorus", 2),
    ("org.oscairn.effects.chorus", 3),
    ("org.oscairn.effects.chorus", 4),
    ("org.oscairn.effects.chorus", 5),
    ("org.oscairn.effects.delay", 1),
    ("org.oscairn.effects.delay", 2),
    ("org.oscairn.effects.delay", 3),
    ("org.oscairn.effects.delay", 4),
    ("org.oscairn.effects.delay", 5),
    ("org.oscairn.effects.delay", 6),
    ("org.oscairn.effects.dynamics", 1),
    ("org.oscairn.effects.dynamics", 2),
    ("org.oscairn.effects.eq", 1),
    ("org.oscairn.effects.eq", 2),
    ("org.oscairn.effects.eq", 3),
    ("org.oscairn.effects.eq", 4),
    ("org.oscairn.effects.reverb", 1),
    ("org.oscairn.effects.reverb", 2),
    ("org.oscairn.effects.reverb", 3),
    ("org.oscairn.effects.reverb", 4),
    ("org.oscairn.effects.reverb", 5),
    ("org.oscairn.effects.reverb", 6),
    ("org.oscairn.effects.reverb", 7),
    ("org.oscairn.effects.reverb", 8),
    ("org.oscairn.effects.reverb", 9),
    ("org.oscairn.effects.tremolo-rotary", 1),
    ("org.oscairn.effects.tremolo-rotary", 2),
    ("org.oscairn.effects.tremolo-rotary", 3),
];

fn signal(n: usize) -> Vec<Vec<f32>> {
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut x: u32 = 12345;
    for i in 0..n.min(9600) {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        l[i] = 0.5 * (((x >> 8) as f32 / 16777216.0) * 2.0 - 1.0);
        r[i] = 0.4 * ((i as f64 * 0.031).sin() as f32) * (-(i as f32) / 4000.0).exp();
    }
    vec![l, r]
}

fn render(h: &mut Harness) -> Vec<Vec<f32>> {
    let input = signal(24000);
    let mut out = vec![Vec::new(), Vec::new()];
    for at in (0..24000).step_by(37) {
        let k = 37.min(24000 - at);
        let mut i: Vec<Vec<f32>> = input.iter().map(|c| c[at..at + k].to_vec()).collect();
        let mut o = vec![vec![0.0; k]; 2];
        h.process(&mut i, &mut o, &[]);
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
    }
    out
}

fn value(h: &Harness, id: u32) -> f64 {
    // SAFETY: CLAP_EXT_PARAMS's table is a clap_plugin_params; the plugin's call with our out value.
    unsafe {
        let p = h.extension::<clap_plugin_params>(CLAP_EXT_PARAMS.to_bytes_with_nul()).unwrap();
        let mut v = f64::NAN;
        assert!(p.get_value.unwrap()(h.plugin(), id, &mut v));
        v
    }
}

fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v
}

#[test]
fn states_saved_by_published_versions_open_in_this_build() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/states");
    let (mut opened, mut rendered) = (0, 0);
    // tests/states/<plugin id>/<plugin version>/*.state, the layout oscairn/packages' state check reads.
    for plugin in sorted(&root).into_iter().filter(|p| p.is_dir()) {
        let dir_id = plugin.file_name().unwrap().to_str().unwrap();
        for version in sorted(&plugin).into_iter().filter(|p| p.is_dir()) {
            for file in sorted(&version).into_iter().filter(|f| f.extension().is_some_and(|e| e == "state")) {
                let bytes = std::fs::read(&file).unwrap();
                let is_text = bytes.starts_with(b"oscairn-effects-1 ");
                let text = is_text.then(|| std::str::from_utf8(&bytes).unwrap());
                let id = match text {
                    Some(t) => &t[18..t.find('\n').unwrap()],
                    None => {
                        assert!(bytes.starts_with(b"OSCS"), "{}", file.display());
                        dir_id
                    }
                };
                let Ok(mut h) = Harness::new(&clap_entry, &CString::new(id).unwrap(), 48000.0, 4096) else { continue };
                assert!(h.load(&bytes), "{}", file.display());
                let mut mode = 0;
                // Plugins with no Mode parameter (1): every state with a digest is checked against it.
                let modeless = ["org.oscairn.delay", "org.oscairn.rotary", "org.oscairn.effects.vocoder"].contains(&id);
                if let Some(t) = text {
                    for line in t.lines().skip(1) {
                        let (k, v) = line.split_once('=').unwrap();
                        let (k, v): (u32, f64) = (k.parse().unwrap(), v.parse().unwrap());
                        assert_eq!(value(&h, k), v, "{} parameter {k}", file.display());
                        if k == 1 {
                            mode = v as u32;
                        }
                    }
                } else if !modeless {
                    mode = value(&h, 1) as u32;
                }
                let out = render(&mut h);
                assert!(out.iter().flatten().all(|x| x.is_finite()), "{}", file.display());
                opened += 1;
                // Saved again by the port, loaded into a fresh instance: the same values and render.
                let saved = h.save().unwrap();
                let mut again = Harness::new(&clap_entry, &CString::new(id).unwrap(), 48000.0, 4096).unwrap();
                assert!(again.load(&saved));
                let mut fresh = Harness::new(&clap_entry, &CString::new(id).unwrap(), 48000.0, 4096).unwrap();
                assert!(fresh.load(&bytes));
                assert_eq!(render(&mut again), render(&mut fresh), "{} round trip", file.display());
                let digest = file.with_extension("render");
                if !digest.exists() || (!modeless && !PORTED.contains(&(id, mode))) {
                    continue;
                }
                let want: Vec<f64> = std::fs::read_to_string(&digest).unwrap().split_whitespace().map(|w| w.parse().unwrap()).collect();
                let got = out.iter().flat_map(|c| c.chunks(1200).map(|w| (w.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / 1200.0).sqrt()));
                for (k, (g, w)) in got.zip(&want).enumerate() {
                    let d = (g - w).abs();
                    assert!(d <= 1e-7 || d <= 1e-4 * w.abs(), "{} window {k}: {g} against {w}", file.display());
                }
                rendered += 1;
            }
        }
    }
    eprintln!("{opened} states opened, {rendered} renders matched");
    assert!(opened > 0);
    assert_eq!(rendered, 434);
}
