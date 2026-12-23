// SPDX-License-Identifier: AGPL-3.0-or-later
//! Proves a port equal to the build it replaces: loads two CLAP binaries (the C++ reference and the Rust port) through
//! the same in-process host, compares their parameters (info and value texts), and renders saved states through both.
//!
//!   effects-compare check <reference.clap> <port.clap> <cases.txt>
//!   effects-compare dump <plugin.clap> <plugin-id>
//!   effects-compare render <plugin.clap> <state> <rate> <out.f32>
//!   effects-compare save <plugin.clap> <plugin-id> <state in, or - for the defaults> <state out>
//!
//! cases.txt: one case a line, `<state file> <rate> <tolerance>` (paths relative to the file, # comments), and
//! `unported <module>` for a mode whose value texts the port does not reproduce yet (its parameters' info is still
//! compared). A case
//! passes when the largest sample difference, over the reference render's peak, is within the tolerance. The signal
//! is the C++ state test's (noise left, a decaying sine right, 9,600 frames), then silence, 4 s in all, in blocks of
//! 37 frames.
use oscairn_plugin::clap_sys::entry::clap_plugin_entry;
use oscairn_plugin::clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_STEPPED};
use oscairn_plugin::testing::Harness;
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::process::ExitCode;

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// A binary's `clap_entry`; the library stays loaded for the process's life.
fn entry(path: &str) -> &'static clap_plugin_entry {
    let c = CString::new(path).unwrap();
    // SAFETY: a NUL-terminated path; RTLD_NOW (2) on Linux and macOS.
    let lib = unsafe { dlopen(c.as_ptr(), 2) };
    assert!(!lib.is_null(), "cannot load {path}");
    // SAFETY: as above.
    let sym = unsafe { dlsym(lib, c"clap_entry".as_ptr()) };
    assert!(!sym.is_null(), "{path} has no clap_entry");
    // SAFETY: CLAP's entry symbol is a clap_plugin_entry, and the library is never unloaded.
    unsafe { &*sym.cast::<clap_plugin_entry>() }
}

fn harness(path: &str, id: &str, rate: f64) -> Harness {
    Harness::new(entry(path), &CString::new(id).unwrap(), rate, 4096).unwrap_or_else(|e| panic!("{path} {id}: {e}"))
}

/// The plugin id a saved state (the C++ builds' formats) is for.
fn state_id(bytes: &[u8]) -> String {
    let first = String::from_utf8_lossy(bytes.split(|&b| b == b'\n').next().unwrap_or_default()).into_owned();
    match first.split_once(' ') {
        Some(("oscairn-effects-1", id)) => id.to_owned(),
        Some(("oscairn-delay-1", _)) => "org.oscairn.delay".to_owned(),
        _ => panic!("not a state this tool knows: {first}"),
    }
}

/// The C++ state test's signal, then silence.
fn signal(frames: usize) -> [Vec<f32>; 2] {
    let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    let mut x: u32 = 12345;
    for i in 0..frames.min(9600) {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((x >> 8) as f32 / 16777216.0) * 2.0 - 1.0;
        l[i] = 0.5 * noise;
        r[i] = 0.4 * ((i as f64 * 0.031).sin() as f32) * (-(i as f32) / 4000.0).exp();
    }
    [l, r]
}

fn render(path: &str, state: &[u8], rate: f64) -> [Vec<f32>; 2] {
    let mut h = harness(path, &state_id(state), rate);
    assert!(h.load(state), "{path} refused the state");
    let input = signal((4.0 * rate) as usize);
    let n = input[0].len();
    let mut out = [vec![0.0; n], vec![0.0; n]];
    let mut at = 0;
    while at < n {
        let k = 37.min(n - at);
        let mut i = vec![input[0][at..at + k].to_vec(), input[1][at..at + k].to_vec()];
        let mut o = vec![vec![0.0; k]; 2];
        h.process(&mut i, &mut o, &[]);
        out[0][at..at + k].copy_from_slice(&o[0]);
        out[1][at..at + k].copy_from_slice(&o[1]);
        at += k;
    }
    out
}

fn params(h: &Harness) -> &clap_plugin_params {
    // SAFETY: CLAP_EXT_PARAMS's table is a clap_plugin_params.
    unsafe { h.extension::<clap_plugin_params>(CLAP_EXT_PARAMS.to_bytes_with_nul()) }.expect("no clap.params")
}

fn text(chars: &[c_char]) -> String {
    // SAFETY: CLAP's strings are NUL-terminated within their arrays.
    unsafe { CStr::from_ptr(chars.as_ptr()) }.to_string_lossy().into_owned()
}

struct Info {
    id: u32,
    name: String,
    module: String,
    min: f64,
    max: f64,
    default: f64,
    flags: u32,
}

fn infos(h: &Harness) -> Vec<Info> {
    let p = params(h);
    // SAFETY: the plugin's own table, called as CLAP says, on the main thread.
    let n = unsafe { p.count.unwrap()(h.plugin()) };
    (0..n)
        .map(|i| {
            // SAFETY: zeroed is a valid clap_param_info, which the plugin fills.
            let mut info: clap_param_info = unsafe { std::mem::zeroed() };
            // SAFETY: as above.
            assert!(unsafe { p.get_info.unwrap()(h.plugin(), i, &mut info) });
            Info {
                id: info.id,
                name: text(&info.name),
                module: text(&info.module),
                min: info.min_value,
                max: info.max_value,
                default: info.default_value,
                flags: info.flags,
            }
        })
        .collect()
}

fn value_text(h: &Harness, id: u32, v: f64) -> Option<String> {
    let mut buf = [0 as c_char; 256];
    // SAFETY: as infos; our buffer and its length.
    unsafe { params(h).value_to_text.unwrap()(h.plugin(), id, v, buf.as_mut_ptr(), 256) }.then(|| text(&buf))
}

/// The values whose texts are compared: every step of a stepped parameter (up to 256), else 41 points and the
/// default.
fn probe_values(i: &Info) -> Vec<f64> {
    if i.flags & CLAP_PARAM_IS_STEPPED != 0 && i.max - i.min <= 256.0 {
        (i.min as i64..=i.max as i64).map(|v| v as f64).collect()
    } else {
        (0..=40).map(|k| i.min + (i.max - i.min) * k as f64 / 40.0).chain([i.default]).collect()
    }
}

// origin/main #37 renamed the display modes after the C++ 0.3.8 reference was built.
// Normalize only those deliberate aliases; every other parameter field and every audio sample is compared.
fn reference_name(s: &str) -> &str {
    match s {
        "Yamaha Multi FX" => "Amp Chain A",
        "Yamaha G Chorus" => "Chorus A",
        "Yamaha SPX Chorus" => "Chorus B",
        "Yamaha 2 Modulator" => "Dual Modulator",
        "Yamaha Symphonic" => "Chorus C",
        "Yamaha Ensemble Detune" => "Dual Detune",
        "Yamaha Tempo Cross Delay" => "Tempo Cross Delay",
        "Yamaha Cross Delay" => "Cross Delay",
        "Yamaha Tempo Delay Stereo" => "Tempo Stereo Delay",
        "Yamaha Delay LR" => "L/R Delay",
        "Yamaha Delay LCR" => "L/C/R Delay",
        "Yamaha Tempo Delay Mono" => "Tempo Mono Delay",
        "Yamaha VCM Compressor 376" => "Circuit Compressor",
        "Yamaha Classic Compressor" => "Compressor A",
        "Yamaha VCM EQ 501" => "Five-band EQ",
        "Yamaha Rotary Speaker 1" => "Rotary A",
        "Yamaha Auto Pan" => "Auto Pan",
        "Yamaha Tremolo" => "Tremolo",
        "Yamaha REV-X Hall" => "Hall A",
        "Yamaha SPX Hall" => "Hall B",
        "Yamaha SPX Stage" => "Stage A",
        "Yamaha R3 Hall" => "Hall C",
        "Yamaha HD Hall" => "Hall D",
        "Yamaha HD Room" => "Room A",
        "Yamaha HD Plate" => "Plate A",
        _ => s,
    }
}

fn reference_text(text: Option<String>) -> Option<String> {
    text.map(|s| reference_name(&s).to_owned())
}

/// The parameter sets the C++ build never had: the built-in 8-band EQ's and those of the models without a legacy Mode.
const PORT_ONLY: [&str; 70] = [
    "Parametric EQ",
    "Multiband Compressor",
    "Clean Combo",
    "Analog Delay",
    "Yamaha REV-X Room",
    "Yamaha SPX and R3 Room",
    "Yamaha R3 Plate",
    "Space Simulator",
    "Gated Reverb",
    "Reverse Reverb",
    "Shimmer Reverb",
    "Damper Resonance",
    "Yamaha VCM Flanger",
    "Yamaha Classic Flanger",
    "Yamaha Tempo Flanger",
    "Yamaha VCM Phaser Stereo",
    "Yamaha VCM Phaser Mono",
    "Pitch Shifter",
    "Lo-Fi",
    "Harmonic Enhancer",
    "Scooped Combo",
    "Two-Channel Combo",
    "Lead Stack",
    "Stereo Preamp",
    "Amp Simulator",
    "Tech Modulation",
    "Comp Distortion Delay",
    "Control Filter",
    "Synth Chorus",
    "Pedal Chorus",
    "Dimension",
    "Yamaha Tempo Phaser",
    "Dynamic Flanger and Phaser",
    "Ensemble Tremolo",
    "Control Delay",
    "Beat Repeat",
    "Vinyl Break",
    "Slice",
    "Mini Filter",
    "Auto Wah",
    "Touch Wah",
    "Pedal Wah",
    "Dynamic Filter",
    "Talking Modulator",
    "Isolator",
    "Stereo Optimizer",
    "Presence",
    "Early Reflection",
    "Downward Compressor",
    "Upward Compressor",
    "Parallel Compressor",
    "Mid/Side Compressor",
    "Channel Strip",
    "Comp Distortion",
    "Bit Crusher",
    "Wave Folder",
    "Modulated Drive",
    "Turntable",
    "Booster",
    "Amp Simulator 2",
    "High-Gain Head",
    "Multi-Effect Chain",
    "Ring Modulator",
    "Dynamic Ring Modulator",
    "Envelope Ring Modulator",
    "Auto Synth",
    "Spiral",
    "Tempo Spiral",
    "Control Flanger",
    "Control Phaser",
];

/// The SPX Hall's feedback, which the C++ build never had either; the rest of its set it did.
const PORT_ONLY_PARAM: (u32, &str) = (1034, "Yamaha SPX Hall");

/// Parameters equal: every parameter from the C++ reference exists in the port with the same id, order, name, module,
/// range, default, flags (except IS_HIDDEN, since the C++ build hides unselected modes' parameters at run time and the
/// port hides legacy Mode) and value texts. The port may additionally declare the new `Type` parameter (id 2) and the
/// modules in [`PORT_ONLY`] and [`PORT_ONLY_PARAM`]. Returns the differences.
fn compare_params(a: &Harness, b: &Harness, unported: &[String]) -> Vec<String> {
    let ia = infos(a);
    let ib: Vec<Info> = infos(b)
        .into_iter()
        .filter(|y| !(y.id == 2 && y.name == "Type" || PORT_ONLY.contains(&y.module.as_str()) || (y.id, y.module.as_str()) == PORT_ONLY_PARAM))
        .collect();
    let mut bad = Vec::new();
    if ia.len() != ib.len() {
        bad.push(format!("{} parameters against {}", ia.len(), ib.len()));
    }
    for (x, y) in ia.iter().zip(&ib) {
        let (module_x, module_y) = (reference_name(&x.module), reference_name(&y.module));
        let same = x.id == y.id
            && x.name == y.name
            && module_x == module_y
            && x.min == y.min
            && x.max == y.max
            && x.default == y.default
            && (x.flags & !CLAP_PARAM_IS_HIDDEN) == (y.flags & !CLAP_PARAM_IS_HIDDEN);
        if !same {
            bad.push(format!(
                "param {}: {}/{} [{}, {}] {} flags {:#x} against {} {}/{} [{}, {}] {} flags {:#x}",
                x.id, x.module, x.name, x.min, x.max, x.default, x.flags, y.id, y.module, y.name, y.min, y.max, y.default, y.flags
            ));
            continue;
        }
        if unported.iter().any(|m| m == module_x) {
            continue; // a mode whose value texts are not reproduced yet
        }
        for v in probe_values(x) {
            let (ta, tb) = (value_text(a, x.id, v), value_text(b, y.id, v));
            let (ta, tb) = if x.id == 1 { (reference_text(ta), reference_text(tb)) } else { (ta, tb) };
            if ta != tb {
                bad.push(format!("param {} {}/{} at {v}: {ta:?} against {tb:?}", x.id, x.module, x.name));
            }
        }
    }
    bad
}

fn check(reference: &str, port: &str, cases: &str) -> bool {
    let dir = Path::new(cases).parent().unwrap_or(Path::new("."));
    let list = std::fs::read_to_string(cases).unwrap_or_else(|e| panic!("{cases}: {e}"));
    let mut ok = true;
    let mut ids = BTreeSet::new();
    let mut unported = Vec::new();
    println!("{:<44} {:>6} {:>9} {:>10} {:>9}", "state", "rate", "peak", "diff/peak", "tolerance");
    for line in list.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty()) {
        if let Some(module) = line.strip_prefix("unported ") {
            unported.push(module.to_owned());
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        let (file, rate, tol): (&str, f64, f64) = (f[0], f[1].parse().unwrap(), f[2].parse().unwrap());
        let state = std::fs::read(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        ids.insert(state_id(&state));
        let (a, b) = (render(reference, &state, rate), render(port, &state, rate));
        let peak = a.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let diff = a.iter().flatten().zip(b.iter().flatten()).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let finite = b.iter().flatten().all(|x| x.is_finite());
        let pass = finite && peak > 0.0 && (diff / peak) as f64 <= tol;
        println!("{file:<44} {rate:>6} {peak:>9.6} {:>10.3e} {tol:>9.0e} {}", diff / peak, if pass { "ok" } else { "FAIL" });
        ok &= pass;
    }
    for id in ids {
        let (a, b) = (harness(reference, &id, 48000.0), harness(port, &id, 48000.0));
        let bad = compare_params(&a, &b, &unported);
        println!("{id}: parameters {}", if bad.is_empty() { "equal".to_owned() } else { format!("differ ({})", bad.len()) });
        for d in bad.iter().take(20) {
            println!("  {d}");
        }
        ok &= bad.is_empty();
    }
    ok
}

/// Prints the plugin's parameters, one a line, with their value texts, to write the port's table from.
fn dump(path: &str, id: &str) {
    let h = harness(path, id, 48000.0);
    for i in infos(&h) {
        let texts: Vec<String> = probe_values(&i).iter().map(|&v| value_text(&h, i.id, v).unwrap_or_default()).collect();
        println!("{}\t{}\t{}\t{:?}\t{:?}\t{:?}\t{:#x}\t{}", i.id, i.name, i.module, i.min, i.max, i.default, i.flags, texts.join("|"));
    }
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("check") if a.len() == 5 => {
            if check(&a[2], &a[3], &a[4]) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("dump") if a.len() == 4 => {
            dump(&a[2], &a[3]);
            ExitCode::SUCCESS
        }
        Some("render") if a.len() == 6 => {
            let state = std::fs::read(&a[3]).unwrap();
            let out = render(&a[2], &state, a[4].parse().unwrap());
            let bytes: Vec<u8> = out.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            std::fs::write(&a[5], bytes).unwrap();
            ExitCode::SUCCESS
        }
        Some("save") if a.len() == 6 => {
            // The state as this build saves it: what a build of that version wrote, for the states in tests/states.
            let mut h = harness(&a[2], &a[3], 48000.0);
            assert!(a[4] == "-" || h.load(&std::fs::read(&a[4]).unwrap()), "{} refused the state", a[2]);
            std::fs::write(&a[5], h.save().unwrap()).unwrap();
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "usage: effects-compare check <reference.clap> <port.clap> <cases.txt>\n       effects-compare dump <plugin.clap> <plugin-id>\n       effects-compare render <plugin.clap> <state> <rate> <out.f32>\n       effects-compare save <plugin.clap> <plugin-id> <state in or -> <state out>"
            );
            ExitCode::FAILURE
        }
    }
}
