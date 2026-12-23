// SPDX-License-Identifier: AGPL-3.0-or-later
//! The EQ effect's filters and wahs: each type's neutral and measured model, on one table of settings.
mod common;
use common::kernels::*;
use oscairn_effects_dsp::dynamic_sweep::{self, OscairnDynamicFilter, YamahaDynamicFilter};
use oscairn_effects_dsp::isolator::{self, OscairnIsolator, YamahaIsolator};
use oscairn_effects_dsp::mini_filter::{self, OscairnMiniFilter, YamahaMiniFilter};
use oscairn_effects_dsp::presence::{self, OscairnPresence, YamahaPresence};
use oscairn_effects_dsp::stereo_optimizer::{self, OscairnStereoOptimizer, YamahaStereoOptimizer};
use oscairn_effects_dsp::talking::{self, OscairnTalkingModulator, YamahaTalkingModulator};
use oscairn_effects_dsp::wah::{self, OscairnAutoWah, OscairnPedalWah, OscairnTouchWah, YamahaAutoWah, YamahaPedalWah, YamahaTouchWah};
use oscairn_effects_dsp::Kernel;

/// Ordinary settings of each type, and each parameter's top.
const MINI: &[f32] = &[58.0, 0.3, 0.0, 0.0, 0.0, 0.0, 63.0];
/// The resonance stops short of where the filter sings by itself.
const MINI_TOP: &[f32] = &[100.0, 0.5, 1.0, 2.0, 24.0, 20.0, -63.0];
const AUTO: &[f32] = &[1.1, 0.0, 127.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const AUTO_TOP: &[f32] = &[20.0, 127.0, 127.0, 12.0, 1.0, 3.0, 40.0, 10.0];
const TOUCH: &[f32] = &[64.0, 0.0, 127.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
const TOUCH_TOP: &[f32] = &[127.0, 127.0, 127.0, 12.0, 1.0, 3.0, 40.0, 10.0, 5.0];
const DYNAMIC: &[f32] = &[0.0, 75.0, 20.0, 40.0, 0.3, 282.0, 0.0, 0.0, 0.0, 250.0, 0.0, 5000.0, 0.0, 63.0];
const DYNAMIC_TOP: &[f32] = &[5.0, 127.0, 127.0, 127.0, 227.0, 1500.0, 127.0, 1.0, 127.0, 2000.0, 12.0, 16000.0, 12.0, -63.0];
const TALK: &[f32] = &[0.0, 42.0, 36.0, 64.0];
const TALK_TOP: &[f32] = &[4.0, 62.0, 127.0, 127.0];
const ISOLATOR: &[f32] = &[0.0; 6];
const ISOLATOR_TOP: &[f32] = &[63.0, 63.0, 63.0, 1.0, 1.0, 1.0];
const OPTIMIZER: &[f32] = &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5];
const OPTIMIZER_TOP: &[f32] = &[6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const PRESENCE: &[f32] = &[50.0, 50.0, 0.0];
const PRESENCE_TOP: &[f32] = &[100.0, 100.0, 6.0];

/// Runs a check on every model with its settings.
macro_rules! each {
    ($check:ident($($which:ident),+)) => {
        each!(@ $check, OscairnMiniFilter, YamahaMiniFilter, MINI, MINI_TOP, $($which),+);
        each!(@ $check, OscairnAutoWah, YamahaAutoWah, AUTO, AUTO_TOP, $($which),+);
        each!(@ $check, OscairnTouchWah, YamahaTouchWah, TOUCH, TOUCH_TOP, $($which),+);
        each!(@ $check, OscairnPedalWah, YamahaPedalWah, AUTO, AUTO_TOP, $($which),+);
        each!(@ $check, OscairnDynamicFilter, YamahaDynamicFilter, DYNAMIC, DYNAMIC_TOP, $($which),+);
        each!(@ $check, OscairnTalkingModulator, YamahaTalkingModulator, TALK, TALK_TOP, $($which),+);
        each!(@ $check, OscairnIsolator, YamahaIsolator, ISOLATOR, ISOLATOR_TOP, $($which),+);
        each!(@ $check, OscairnStereoOptimizer, YamahaStereoOptimizer, OPTIMIZER, OPTIMIZER_TOP, $($which),+);
        each!(@ $check, OscairnPresence, YamahaPresence, PRESENCE, PRESENCE_TOP, $($which),+);
    };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, top) => { $check::<$a>($top); $check::<$b>($top); };
    (@ $check:ident, $a:ty, $b:ty, $p:expr, $top:expr, usual, top) => { $check::<$a>($p, $top); $check::<$b>($p, $top); };
}

#[test]
fn extremes_stay_finite_and_come_to_rest() {
    each!(extremes(top));
}

#[test]
fn silence_stays_silent() {
    each!(silent(usual, top));
}

#[test]
fn parameters_move_without_clicks() {
    each!(clicks(usual, top));
}

#[test]
fn the_parameter_counts_are_the_tables() {
    assert_eq!(mini_filter::params::COUNT, MINI_TOP.len());
    assert_eq!([YamahaAutoWah::PARAMS, YamahaPedalWah::PARAMS, YamahaTouchWah::PARAMS], [AUTO_TOP.len(), AUTO_TOP.len(), TOUCH_TOP.len()]);
    assert_eq!(wah::params::ATTACK + 1, TOUCH_TOP.len());
    assert_eq!(dynamic_sweep::filter_params::COUNT, DYNAMIC_TOP.len());
    assert_eq!(talking::params::COUNT, TALK_TOP.len());
    assert_eq!(isolator::params::COUNT, ISOLATOR_TOP.len());
    assert_eq!(stereo_optimizer::params::COUNT, OPTIMIZER_TOP.len());
    assert_eq!(presence::params::COUNT, PRESENCE_TOP.len());
}

#[test]
fn the_measured_models_have_the_references_gains() {
    matches::<YamahaPedalWah>(&[64.0, 0.0, 127.0, 0.0, 0.0, 0.0, 0.0, 0.0], [-19.83, 11.18, -17.47], 0.2);
    matches::<YamahaPedalWah>(&[0.0, 0.0, 127.0, 0.0, 0.0, 1.0, 0.0, 0.0], [-16.79, -14.45, -29.96], 0.2);
    matches::<YamahaPedalWah>(&[127.0, 0.0, 127.0, 0.0, 0.0, 2.0, 0.0, 0.0], [-17.23, 0.8, -1.22], 0.2);
    matches::<YamahaTouchWah>(&[0.0, 64.0, 64.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0], [-9.74, -1.35, -22.16], 0.2);
    let dynamic = |kind, offset, resonance| [kind, 0.0, offset, resonance, 0.3, 369.0, 0.0, 0.0, 0.0, 250.0, 0.0, 5000.0, 0.0, 63.0];
    matches::<YamahaDynamicFilter>(&dynamic(0.0, 64.0, 16.0), [-1.0, -0.8, -6.06], 0.1);
    matches::<YamahaDynamicFilter>(&dynamic(3.0, 64.0, 16.0), [-60.59, -20.39, 2.05], 0.3);
    matches::<YamahaDynamicFilter>(&dynamic(5.0, 64.0, 48.0), [-1.0, -1.1, -1.0], 0.1);
    matches::<YamahaTalkingModulator>(&[0.0, 62.0, 0.0, 64.0], [-5.91, 8.84, 6.24], 0.1);
    matches::<YamahaTalkingModulator>(&[2.0, 62.0, 0.0, 64.0], [-5.65, -1.17, 4.99], 0.1);
    matches::<YamahaTalkingModulator>(&[1.0, 62.0, 127.0, 64.0], [-5.55, -5.18, 17.26], 0.1);
    matches::<YamahaPresence>(&[100.0, 50.0, 0.0], [0.47, 1.22, 3.85], 0.1);
    matches::<YamahaPresence>(&[50.0, 100.0, 0.0], [-0.21, 1.39, 3.6], 0.1);
    matches::<YamahaPresence>(&[72.0, 65.0, 2.9], [3.32, 3.9, 6.39], 0.1);
    matches::<YamahaIsolator>(&[12.0, 0.0, -64.0, 0.0, 0.0, 0.0], [3.3, 0.05, -12.92], 0.1);
    matches::<YamahaIsolator>(&[22.0, -33.0, 32.0, 0.0, 0.0, 0.0], [5.71, -10.87, 6.3], 0.1);
    let high_down = with(OPTIMIZER, &[(8, -14.0), (10, 1.0), (11, 1.0), (12, 1.0), (13, 1.0), (14, 1.0)]);
    matches::<YamahaStereoOptimizer>(&high_down, [3.01, 8.06, -17.41], 0.1);
    matches::<YamahaMiniFilter>(&[75.0, 0.0, 0.0, 0.0, 0.0, 0.0, 63.0], [1.87, 1.91, -12.62], 0.2);
    matches::<YamahaMiniFilter>(&[50.0, 0.0, 1.0, 2.0, 0.0, 0.0, 63.0], [-60.54, -1.16, 1.98], 0.5);
}

#[test]
fn the_response_holds_across_rates() {
    fn both<A: Kernel, B: Kernel>(p: &[f32]) {
        holds_across_rates::<A>(p);
        holds_across_rates::<B>(p);
    }
    for voicing in 0..4 {
        let p = with(AUTO, &[(wah::params::DRIVER, 64.0), (wah::params::VOICING, voicing as f32), (wah::params::OVERDRIVE, 20.0)]);
        both::<OscairnPedalWah, YamahaPedalWah>(&p);
    }
    for kind in 0..6 {
        // Where neither model's slope runs into the top of the band.
        let at = |offset| with(DYNAMIC, &[(0, kind as f32), (1, 0.0), (2, offset)]);
        holds_across_rates::<OscairnDynamicFilter>(&at(96.0));
        holds_across_rates::<YamahaDynamicFilter>(&at(64.0));
    }
    for vowel in 0..5 {
        both::<OscairnTalkingModulator, YamahaTalkingModulator>(&with(TALK, &[(0, vowel as f32)]));
    }
    for texture in [0.0, 30.0, 65.0, 100.0] {
        both::<OscairnPresence, YamahaPresence>(&with(PRESENCE, &[(1, texture)]));
    }
    for texture in 0..3 {
        both::<OscairnMiniFilter, YamahaMiniFilter>(&with(MINI, &[(0, 75.0), (1, 0.0), (3, texture as f32)]));
    }
    both::<OscairnIsolator, YamahaIsolator>(&with(ISOLATOR, &[(0, 30.0), (2, -30.0)]));
    both::<OscairnStereoOptimizer, YamahaStereoOptimizer>(&with(OPTIMIZER, &[(0, -10.0), (4, 6.0), (8, -10.0)]));
}

/// The largest level over 10 ms, frame after frame of them.
fn levels(x: &[f32]) -> Vec<f32> {
    x.chunks(480).map(|c| c.iter().fold(0.0, |a, x| x.abs().max(a))).collect()
}

#[test]
fn the_lfo_the_level_and_the_knob_move_the_peak() {
    fn check<A: Kernel, T: Kernel, P: Kernel>() {
        let name = std::any::type_name::<A>();
        // A 1 Hz sweep passes a steady sine twice a second.
        let auto = levels(&run::<A>(48000.0, 3.0, 1000.0, 0.01, |_| with(AUTO, &[(0, 1.0)])));
        let near = |from: usize, to: usize| auto[from..to].iter().fold(0.0, |a: f32, &x| a.max(x));
        let far = auto[100..].iter().fold(1.0, |a: f32, &x| a.min(x));
        assert!(near(100, 200) > 3.0 * far && (near(100, 200) - near(200, 300)).abs() < 0.05 * near(100, 200), "{name}");
        // A loud sound opens the filter and a quiet one leaves it down: more than twice the highs for the level.
        let gain = |level: f64| levels(&run::<T>(48000.0, 1.0, 2000.0, level, |_| params(TOUCH)))[90] / level as f32;
        assert!(gain(0.1) > 2.0 * gain(0.0003), "{name}: {} {}", gain(0.1), gain(0.0003));
        let down = |level: f64| levels(&run::<T>(48000.0, 1.0, 2000.0, level, |_| with(TOUCH, &[(4, 1.0)])))[90] / level as f32;
        assert!(down(0.1) < 0.5 * down(0.0003), "{name} down");
        // Down turns the knob over.
        let pedal = |position: f32, direction: f32| gain_db::<P>(48000.0, 700.0, with(AUTO, &[(0, position), (4, direction)]));
        assert!((pedal(27.0, 0.0) - pedal(100.0, 1.0)).abs() < 0.01 && (pedal(27.0, 0.0) - pedal(27.0, 1.0)).abs() > 1.0, "{name}");
    }
    check::<OscairnAutoWah, OscairnTouchWah, OscairnPedalWah>();
    check::<YamahaAutoWah, YamahaTouchWah, YamahaPedalWah>();
}

#[test]
fn a_loud_sound_moves_the_dynamic_filter() {
    fn check<K: Kernel>() {
        let gain = |level: f64| levels(&run::<K>(48000.0, 1.0, 2000.0, level, |_| params(DYNAMIC)))[90] / level as f32;
        assert!(gain(0.2) > 2.0 * gain(0.001), "{}: {} {}", std::any::type_name::<K>(), gain(0.2), gain(0.001));
    }
    check::<OscairnDynamicFilter>();
    check::<YamahaDynamicFilter>();
}

#[test]
fn a_vowel_glides_at_the_move_speed() {
    fn check<K: Kernel>() {
        let settled = |speed: f32| {
            let out = levels(&run::<K>(48000.0, 3.0, 300.0, 0.01, |t| with(TALK, &[(0, if t < 0.5 { 0.0 } else { 1.0 }), (1, speed)])));
            let end = levels(&run::<K>(48000.0, 1.0, 300.0, 0.01, |_| with(TALK, &[(0, 1.0), (1, speed)])))[90];
            out[50..].iter().position(|x| (x - end).abs() < 0.05 * end).unwrap_or(out.len())
        };
        let (fast, slow, slowest) = (settled(1.0), settled(43.0), settled(62.0));
        assert!(fast < 5 && slow > 10 && slowest > 2 * slow, "{}: {fast} {slow} {slowest}", std::any::type_name::<K>());
    }
    check::<OscairnTalkingModulator>();
    check::<YamahaTalkingModulator>();
}

#[test]
fn a_muted_band_is_gone_and_the_optimizer_starts_transparent() {
    for db in [gain_db::<OscairnIsolator>(48000.0, 60.0, with(ISOLATOR, &[(3, 1.0)])), gain_db::<YamahaIsolator>(48000.0, 60.0, with(ISOLATOR, &[(3, 1.0)]))] {
        assert!(db < -12.0, "{db}");
    }
    for hz in [100.0, 1000.0, 5000.0] {
        assert!(gain_db::<OscairnStereoOptimizer>(48000.0, hz, params(OPTIMIZER)).abs() < 1e-3);
        assert!(gain_db::<YamahaStereoOptimizer>(48000.0, hz, params(OPTIMIZER)).abs() < 1e-3);
    }
}

#[test]
fn full_resonance_sings_by_itself() {
    fn check<K: Kernel>() {
        let p = with(MINI, &[(0, 50.0), (1, 1.0)]);
        let mut k = K::new(48000.0);
        k.initialize(&p, &mut []);
        let mut most = 0.0;
        for b in 0..6000 {
            let mut l = [if b < 10 { 0.1 } else { 0.0 }; 16];
            let mut r = l;
            k.process(&p, 120.0, &mut [], &mut l, &mut r);
            most = l.iter().fold(if b % 100 == 0 { 0.0 } else { most }, |a: f32, x| a.max(x.abs()));
        }
        assert!((0.02..2.0).contains(&most) && !k.at_rest(), "{}: {most}", std::any::type_name::<K>());
    }
    check::<OscairnMiniFilter>();
    check::<YamahaMiniFilter>();
}
