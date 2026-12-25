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
//! the port's fits match it bit for bit, which shows the port is the same algorithm operation for operation. The
//! five-band networks are only the same response: the C++ way of factoring them fails for crowded low bands.
use oscairn_effects_dsp::block::Framed;
use oscairn_effects_dsp::eq::{bandpass, first_order_shelf, network_biquads, peaking, Biquad, MatchedCascade};
use oscairn_effects_dsp::eqs::{FiveBandEq, ThreeBandEq};
use oscairn_effects_dsp::ratematch::{network_sections, response_db, Matcher, Section, C};
use oscairn_effects_dsp::{Kernel, BLOCK, MAX_PARAMS};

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
        assert_eq!(fits.exact, fits.fits);
    }
}

/// Two bands crowded below 60 Hz: the network's roots once came out as four sections, an index out of bounds.
#[test]
fn crowded_low_bands_do_not_panic_the_five_band_eq() {
    let mut p = [0.0; MAX_PARAMS];
    p[..14]
        .copy_from_slice(&[51.586292, 0.0, 4.2551503, 53.241516, 10.904116, 0.6091124, 30.490858, -8.010429, 1.8527348, 23.052567, 1.6426734, 500.0, 0.0, 0.0]);
    for rate in [44100.0, 44104.41, 48000.0, 96000.0, 192000.0] {
        let mut eq = Box::new(FiveBandEq::new(rate));
        eq.initialize(&p, &mut []);
        for b in 0..1000 {
            let mut l = [if b == 0 { 1.0 } else { 0.0 }; BLOCK];
            let mut r = l;
            eq.process(&p, 120.0, &mut [], &mut l, &mut r);
            assert!(l.iter().chain(&r).all(|x| x.abs() < 10.0), "rate {rate}, block {b}: {l:?}");
        }
    }
}

/// The biquads are the network (1 + boosts) / (1 + cuts) itself, and stable, for any setting in the parameter ranges:
/// bands anywhere, bands crowded below 100 Hz, and bands that coincide, or all but, or sit at the ends of their ranges.
#[test]
fn the_network_biquads_are_the_network_for_any_setting() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for n in 0..50_000 {
        let (mut bp, mut weight, mut role) = ([Biquad::default(); 3], [0.0; 3], [0; 3]);
        let mut set = [[0f32; 3]; 3];
        for b in 0..3 {
            let (f, g, q) = (random(), random(), random());
            let (hz, db, q) = match n % 3 {
                0 => (20.0 * 1000f64.powf(f), -18.0 + 36.0 * g, 0.5 * 32f64.powf(q)),
                1 => (20.0 + 80.0 * f, -18.0 + 36.0 * g, 0.5 * 32f64.powf(q)),
                _ => ([20.0, 50.0, 20000.0][(3.0 * f) as usize], [-18.0, -6.0, 0.0, 6.0, 18.0][(5.0 * g) as usize], [0.5, 0.7, 16.0][(3.0 * q) as usize]),
            };
            // the third kind: the same frequency, or up to 400 steps of an f32 below it
            let hz = f32::from_bits((hz as f32).to_bits() - if n % 3 == 2 { [0, 1, 20, 400][(random() * 4.0) as usize] } else { 0 });
            set[b] = [hz.max(20.0), db as f32, q as f32];
            bandpass(&mut bp[b], 44100.0, set[b][0] as f64, set[b][2] as f64);
            role[b] = if db > 0.0 { 1 } else { -((db < 0.0) as i32) };
            weight[b] = 10f64.powf(set[b][1].abs() as f64 / 20.0) - 1.0;
        }
        let mut net = [Biquad::default(); 3];
        let count = network_biquads(&bp, &weight, &role, &mut net);
        assert!(net[..count].iter().all(|b| b.a2.abs() < 1.0 && b.a1.abs() < 1.0 + b.a2), "unstable: {set:?} {net:?}");
        for k in 0..50 {
            let z1 = C::polar(1.0, -2.0 * std::f64::consts::PI * 20.0 * 1000f64.powf(k as f64 / 49.0) / 44100.0);
            let h = |b: &Biquad| (b.b0 + z1 * (b.b1 + z1 * b.b2)) / (1.0 + z1 * (b.a1 + z1 * b.a2));
            let side = |s: i32| (0..3).filter(|&b| role[b] == s).fold(C::real(1.0), |acc, b| acc + weight[b] * h(&bp[b]));
            let got = net[..count].iter().fold(1.0, |acc, b| acc * h(b).abs());
            let d = 20.0 * (got * side(-1).abs() / side(1).abs()).log10();
            assert!(d.abs() < if n % 3 == 2 { 0.005 } else { 1e-6 }, "{d} dB off: {set:?}");
        }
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
    // a new design: the old cascade plays on while it is fitted, then a crossfade leads to the new one
    let mut high = Biquad::default();
    first_order_shelf(&mut high, 4000.0, -6.0, true);
    c.reset();
    c.set([Some(&low), Some(&high)]);
    assert!(!c.settled());
    let faded = impulse_through(&mut c, 2048);
    assert!(c.settled());
    c.reset();
    let after = impulse_through(&mut c, 256);
    let mut fresh = Box::new(MatchedCascade::<2>::default());
    fresh.prepare(48000.0);
    fresh.set([Some(&low), Some(&high)]);
    let target = impulse_through(&mut fresh, 256);
    assert_eq!(faded[..16], want[..16]);
    assert_ne!(faded[..256], want);
    assert_eq!(after, target);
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

/// Five peaking sections, `i` of a series in which each is far from the one before.
fn five_peaks(i: usize) -> [Biquad; 5] {
    std::array::from_fn(|k| {
        let mut b = Biquad::default();
        let hz = 40.0 * 400f64.powf(((i + 3 * k) * 7 % 16) as f64 / 15.0);
        peaking(&mut b, 44100.0, hz, [-18.0, 6.0, 18.0, -6.0][(i + k) % 4], [0.1, 2.0, 0.5, 16.0][(i / 4 + k) % 4], true);
        b
    })
}

/// The cascade's response from its impulse response, against the design's.
fn assert_plays(c: &mut MatchedCascade<5>, design: &[Biquad; 5]) {
    c.reset();
    let (mut l, mut r) = (vec![0f32; 1 << 16], vec![0f32; 1 << 16]);
    l[0] = 1.0;
    c.process(&mut l, &mut r, 1 << 16, 1.0);
    let secs = design.map(|b| Section { b: [b.b0, b.b1, b.b2], a: [1.0, b.a1, b.a2] });
    let db = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in l.iter().enumerate() {
            let w = std::f64::consts::TAU * f / 48000.0 * i as f64;
            re += *x as f64 * w.cos();
            im -= *x as f64 * w.sin();
        }
        10.0 * (re * re + im * im).log10()
    };
    for f in [50.0, 200.0, 1000.0, 5000.0, 12000.0, 18000.0] {
        // 0.1 dB is the fit's loosest tolerance (a section), and a float's rounding between sections adds to it
        let d = (db(f) - response_db(&secs, f, 44100.0)).abs();
        assert!(d < 0.2, "{f} Hz: {d} dB off the design");
    }
}

#[test]
fn a_fit_spread_over_blocks_ends_soon_at_the_newest_design() {
    let mut c = Box::new(MatchedCascade::<5>::default());
    c.prepare(48000.0);
    let (mut l, mut r) = ([0f32; 16], [0f32; 16]);
    let mut longest = 0;
    for i in 0..64 {
        let d = five_peaks(i);
        c.set(d.each_ref().map(Some));
        let mut blocks = 0;
        while !c.settled() {
            c.process(&mut l, &mut r, 16, 1.0);
            blocks += 1;
        }
        longest = longest.max(blocks);
    }
    println!("five sections, the longest fit and crossfade: {longest} blocks of 16");
    assert!(longest < 450, "{longest} blocks"); // 150 ms at 48 kHz
                                                // a new design every block: the fits in between do not keep the last one from being played
    for i in 0..500 {
        c.set(five_peaks(i).each_ref().map(Some));
        c.process(&mut l, &mut r, 16, 1.0);
    }
    for _ in 0..900 {
        c.process(&mut l, &mut r, 16, 1.0);
    }
    assert!(c.settled());
    assert_plays(&mut c, &five_peaks(499));
}

#[test]
fn an_eq_changed_in_silence_stays_awake_until_its_fit_is_done() {
    let mut p = [0f32; MAX_PARAMS];
    // Three-band: low and high shelf and a peak, all flat.
    p[..7].copy_from_slice(&[200.0, 0.0, 1000.0, 0.0, 1.0, 5000.0, 0.0]);
    let mut fx = Framed::<ThreeBandEq>::new(48000.0, p);
    fx.initialize(&mut []);
    let block = |fx: &mut Framed<ThreeBandEq>| {
        fx.run(120.0, &mut [], None, &mut [0.0; 16], &mut [0.0; 16]);
        (fx.tail(), fx.kernel.at_rest())
    };
    assert_eq!(block(&mut fx), (false, true));
    (fx.params[1], fx.params[3], fx.params[6]) = (6.0, -12.0, 9.0);
    assert_eq!(block(&mut fx), (true, false));
    for _ in 0..2000 {
        if !block(&mut fx).0 {
            break;
        }
    }
    assert_eq!(block(&mut fx), (false, true));
}
