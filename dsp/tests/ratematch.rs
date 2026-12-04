// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rate matcher against the C++ one: compare/cpp/ratematch_dump.cpp ran RateMatch.h on a fixed list of 44.1 kHz
//! designs (macOS arm64, Apple clang -O2, its default -ffp-contract=on) and wrote ratematch_expected.txt; this runs
//! the same designs through the port and compares the fits.
//!
//! The fit is an iterative search (Aberth roots, Levenberg-Marquardt), so one last-bit difference can steer it to
//! another, equally good fit with different coefficients: the C++ build fuses multiply-adds (FMA) where Rust never
//! does, and other platforms' libm differ in the last bit. Both fits meet the same tolerance against the same design
//! (0.01 dB within 20 dB of the EQ's peak, 0.1 dB below), so what is asserted is their responses: within 0.02 dB of
//! each other from 20 Hz to the fitted band's top wherever the design is within 20 dB of its peak, 0.2 dB below.
//! The same driver built with -ffp-contract=off wrote ratematch_expected_nofma.txt: on macOS arm64 (the same libm)
//! the port matches it bit for bit, which shows the port is the same algorithm operation for operation.
use oscairn_effects_dsp::eq::{first_order_shelf, Biquad, MatchedCascade};
use oscairn_effects_dsp::ratematch::{network_sections, response_db, Matcher, Section};

struct Reader {
    t: Vec<String>,
    at: usize,
}
impl Reader {
    fn word(&mut self) -> Option<String> {
        self.at += 1;
        self.t.get(self.at - 1).cloned()
    }
    fn f(&mut self) -> f64 {
        self.word().unwrap().parse().unwrap()
    }
    fn n(&mut self) -> usize {
        self.word().unwrap().parse().unwrap()
    }
    fn section(&mut self) -> Section {
        let (b0, b1, b2, a1, a2) = (self.f(), self.f(), self.f(), self.f(), self.f());
        Section { b: [b0, b1, b2], a: [1.0, a1, a2] }
    }
}

#[derive(Default)]
struct Diff {
    fits: usize,
    exact: usize,
    coef: f64,
    db: f64,
}

impl Diff {
    fn coefficients(&mut self, got: &[Section], want: &[Section]) {
        let same = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| g == w);
        self.exact += same as usize;
        if got.len() == want.len() {
            for (g, w) in got.iter().zip(want) {
                for (x, y) in g.b.iter().chain(&g.a).zip(w.b.iter().chain(&w.a)) {
                    self.coef = self.coef.max((x - y).abs() / y.abs().max(1e-9));
                }
            }
        } else {
            self.coef = f64::INFINITY;
        }
    }
}

#[test]
fn the_port_fits_as_the_cpp_matcher_does() {
    compare(include_str!("../../compare/cpp/ratematch_expected.txt"), false);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn the_port_is_the_cpp_matcher_bit_for_bit_without_fused_multiply_adds() {
    compare(include_str!("../../compare/cpp/ratematch_expected_nofma.txt"), true);
}

fn compare(text: &str, exact: bool) {
    let mut r = Reader { t: text.split_whitespace().map(str::to_owned).collect(), at: 0 };
    let mut matcher = Box::new(Matcher::new());
    let (mut fits, mut nets) = (Diff::default(), Diff::default());
    while let Some(w) = r.word() {
        match w.as_str() {
            "M" => *matcher = Matcher::new(),
            "I" => {
                let rate = r.f();
                let n = r.n();
                let slots: Vec<usize> = (0..n).map(|_| r.n()).collect();
                let design: Vec<Section> = (0..n).map(|_| r.section()).collect();
                assert_eq!(r.word().as_deref(), Some("O"));
                let count = r.n();
                let want_counts: Vec<usize> = (0..n).map(|_| r.n()).collect();
                let want: Vec<Section> = (0..count).map(|_| r.section()).collect();
                let mut out = [Section::default(); 15];
                let mut counts = [0; 5];
                let got = matcher.match_sections(&design, rate, &mut out, Some(&slots), Some(&mut counts[..n]));
                if exact {
                    assert_eq!(&counts[..n], &want_counts[..], "rate {rate}");
                }
                fits.fits += 1;
                fits.coefficients(&out[..got], &want);
                // the responses, on the band the matcher fits
                let top = 20000f64.min(0.45 * rate);
                let peak = (0..400).map(|k| response_db(&design, 20.0 * (top / 20.0).powf(k as f64 / 399.0), 44100.0)).fold(f64::MIN, f64::max);
                for k in 0..400 {
                    let f = 20.0 * (top / 20.0).powf(k as f64 / 399.0);
                    let d = (response_db(&out[..got], f, rate) - response_db(&want, f, rate)).abs();
                    let main = response_db(&design, f, 44100.0) > peak - 20.0;
                    assert!(d <= if main { 0.02 } else { 0.2 }, "rate {rate}, {f:.0} Hz: {d} dB apart");
                    fits.db = fits.db.max(d);
                }
            }
            "N" => {
                let bp = [r.section(), r.section(), r.section()];
                let weight = [r.f(), r.f(), r.f()];
                let role = [r.f() as i32, r.f() as i32, r.f() as i32];
                assert_eq!(r.word().as_deref(), Some("P"));
                let count = r.n();
                let want: Vec<Section> = (0..count).map(|_| r.section()).collect();
                let mut out = [Section::default(); 3];
                let got = network_sections(&bp, &weight, &role, &mut out);
                nets.fits += 1;
                nets.coefficients(&out[..got], &want);
                for k in 0..400 {
                    let f = 20.0 * 1000f64.powf(k as f64 / 399.0);
                    let d = (response_db(&out[..got], f, 44100.0) - response_db(&want, f, 44100.0)).abs();
                    assert!(d < 1e-6, "network {role:?}, {f:.0} Hz: {d} dB apart");
                    nets.db = nets.db.max(d);
                }
            }
            other => panic!("unexpected {other}"),
        }
    }
    println!(
        "fits: {} of {} bit-exact, coefficients within {:.3e} (relative), responses within {:.3e} dB; networks: {} of {} bit-exact, within {:.3e} dB",
        fits.exact, fits.fits, fits.coef, fits.db, nets.exact, nets.fits, nets.db
    );
    assert!(fits.fits > 100 && nets.fits == 15);
    if exact {
        assert_eq!((fits.exact, nets.exact), (fits.fits, nets.fits));
    }
}

fn impulse_through(c: &mut MatchedCascade<2>, n: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let (mut l, mut r) = ([0f32; 16], [0f32; 16]);
    for b in 0..n / 16 {
        l = [0.0; 16];
        l[0] = if b == 0 { 1.0 } else { 0.0 };
        r = l;
        c.process(&mut l, &mut r, 16, 1.0);
        assert_eq!(l, r);
        out.extend_from_slice(&l);
    }
    let _ = (l, r);
    out
}

#[test]
fn the_cascade_plays_the_matched_sections_and_crossfades_to_a_new_design() {
    let mut low = Biquad::default();
    first_order_shelf(&mut low, 250.0, 6.0, false);
    let mut c = Box::new(MatchedCascade::<2>::default());
    c.prepare(48000.0);
    c.set([Some(&low), None]);
    // the same as the matcher's sections run one after another, a float between sections
    let mut m = Box::new(Matcher::new());
    let design = Section { b: [low.b0, low.b1, low.b2], a: [1.0, low.a1, low.a2] };
    let mut secs = [Section::default(); 3];
    let n = m.match_sections(&[design], 48000.0, &mut secs, Some(&[0]), None);
    let mut direct: Vec<Biquad> =
        secs[..n].iter().map(|s| Biquad { b0: s.b[0], b1: s.b[1], b2: s.b[2], a1: s.a[1], a2: s.a[2], ..Biquad::default() }).collect();
    let want: Vec<f32> = (0..256).map(|i| direct.iter_mut().fold(if i == 0 { 1.0 } else { 0.0 }, |x, b| b.run(0, x))).collect();
    assert_eq!(impulse_through(&mut c, 256), want);
    // a new design: 2 ms (96 samples) from the old cascade's output to the new one's
    let mut high = Biquad::default();
    first_order_shelf(&mut high, 4000.0, -6.0, true);
    c.reset();
    c.set([Some(&low), Some(&high)]);
    let faded = impulse_through(&mut c, 256);
    let mut fresh = Box::new(MatchedCascade::<2>::default());
    fresh.prepare(48000.0);
    fresh.set([Some(&low), Some(&high)]);
    let target = impulse_through(&mut fresh, 256);
    assert_eq!(faded[0], want[0]); // the first sample is all the old cascade
    assert_ne!(faded[50], target[50]);
    assert_eq!(faded[96..], target[96..]);
    // nothing left: the input times the gain
    c.set([None, None]);
    let (mut l, mut r) = ([0.5f32; 16], [0.25f32; 16]);
    for _ in 0..8 {
        l = [0.5; 16];
        r = [0.25; 16];
        c.process(&mut l, &mut r, 16, 2.0);
    }
    assert_eq!((l, r), ([1.0; 16], [0.5; 16]));
}
