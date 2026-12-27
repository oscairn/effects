// SPDX-License-Identifier: AGPL-3.0-or-later
//! P2 RT-safety hardening tests (low/extreme sample rates for `eq::peaking` and `reverb1`)
//! and audio sanity tests for the 5 data-driven Roland voicing kernels.
use oscairn_effects_dsp::analog_phaser::{AnalogPhaser, AnalogPhaserVoicing};
use oscairn_effects_dsp::bbd_flanger::{BbdFlanger, BbdFlangerVoicing};
use oscairn_effects_dsp::eq::{self, Biquad};
use oscairn_effects_dsp::reverb1::{self, Reverb1};
use oscairn_effects_dsp::tape_delay::{TapeDelay, TapeDelayVoicing};
use oscairn_effects_dsp::voiced_clean_combo::{CleanComboVoicing, VoicedCleanCombo};
use oscairn_effects_dsp::voiced_overdrive::{OverdriveVoicing, VoicedOverdrive};
use oscairn_effects_dsp::{EffectVoicing, Kernel, BLOCK, MAX_PARAMS};

#[test]
fn eq_peaking_is_finite_at_low_and_extreme_sample_rates() {
    let rates = [8000.0, 11025.0, 16000.0, 22050.0, 32000.0, 44100.0, 48000.0, 96000.0, 192000.0];
    let freqs = [20.0, 200.0, 1000.0, 4000.0, 8000.0, 12000.0, 16000.0, 20000.0];
    let qs = [0.2, 0.7, 2.0, 8.0, 16.0];
    let gains = [-18.0, -6.0, 0.0, 6.0, 18.0];

    for &rate in &rates {
        for &hz in &freqs {
            for &q in &qs {
                let qe = eq::peaking_q_at(rate, hz, q);
                assert!(qe.is_finite() && qe > 0.0, "peaking_q_at({rate}, {hz}, {q}) = {qe}");
                for &g in &gains {
                    let mut b = Biquad::default();
                    eq::peaking(&mut b, rate, hz, g, q, true);
                    for c in [b.b0, b.b1, b.b2, b.a1, b.a2] {
                        assert!(c.is_finite(), "non-finite biquad coeff at rate={rate} hz={hz} q={q} g={g}");
                    }
                    let y = b.run(0, 0.5);
                    assert!(y.is_finite(), "non-finite biquad output at rate={rate} hz={hz} q={q} g={g}");
                }
            }
        }
    }
}

#[test]
fn reverb1_is_finite_at_low_and_extreme_sample_rates() {
    for &rate in &[8000.0, 16000.0, 22050.0, 32000.0, 44100.0, 48000.0, 96000.0, 192000.0] {
        let mut r = Reverb1::new(rate);
        let mut mem = vec![0.0f32; Reverb1::memory(rate)];
        let mut params = [0.0f32; MAX_PARAMS];
        params[reverb1::params::PREDELAY] = -2.0;
        params[reverb1::params::SHAPE] = 2.0;
        params[reverb1::params::ROOM_SIZE] = 0.5;
        params[reverb1::params::DECAY_TIME] = 1.5;
        params[reverb1::params::DAMPING] = 0.3;
        params[reverb1::params::LOW_CUT] = -36.0;
        params[reverb1::params::PEAK_FREQ] = 70.0; // pushes omega near/past Nyquist at low rates
        params[reverb1::params::PEAK_GAIN] = 18.0;
        params[reverb1::params::HIGH_CUT] = 70.0;
        params[reverb1::params::MIX] = 0.5;
        r.initialize(&params, &mut mem);

        for blk in 0..64 {
            let mut l = [if blk == 0 { 0.5f32 } else { 0.0 }; BLOCK];
            let mut rr = [if blk == 0 { -0.5f32 } else { 0.0 }; BLOCK];
            r.process(&params, 120.0, &mut mem, &mut l, &mut rr);
            for i in 0..BLOCK {
                assert!(l[i].is_finite() && rr[i].is_finite(), "reverb1 non-finite at rate={rate} blk={blk} i={i}");
            }
        }
    }
}

fn run_kernel_sanity<K: Kernel>(voicing: EffectVoicing, params: [f32; MAX_PARAMS], rate: f64) -> (f32, f32) {
    let mut k = K::new(rate);
    k.set_voicing(voicing);
    let mut mem = vec![0.0f32; K::memory(rate)];
    k.initialize(&params, &mut mem);

    let mut peak = 0.0f32;
    let mut energy = 0.0f32;
    for blk in 0..256 {
        let mut l = [0.0f32; BLOCK];
        let mut r = [0.0f32; BLOCK];
        for i in 0..BLOCK {
            let t = (blk * BLOCK + i) as f64 / rate;
            let env = if blk < 48 { 0.4 } else { 0.0 };
            l[i] = (env * (2.0 * core::f64::consts::PI * 220.0 * t).sin()) as f32;
            r[i] = (env * (2.0 * core::f64::consts::PI * 330.0 * t).sin()) as f32;
        }
        k.process(&params, 120.0, &mut mem, &mut l, &mut r);
        for i in 0..BLOCK {
            assert!(l[i].is_finite() && r[i].is_finite(), "non-finite sample at rate={rate} blk={blk} i={i}");
            peak = peak.max(l[i].abs()).max(r[i].abs());
            energy += l[i] * l[i] + r[i] * r[i];
        }
    }
    (peak, energy)
}

#[test]
fn all_data_driven_kernels_are_finite_and_bounded_across_rates() {
    for &rate in &[22050.0, 44100.0, 48000.0, 96000.0] {
        // Tape Delay (RE-201 voicing)
        let mut p = [0.0f32; MAX_PARAMS];
        p[0] = 240.0;
        p[1] = 80.0;
        p[2] = 127.0;
        p[3] = 4.0;
        p[4] = 0.0;
        let (peak, energy) = run_kernel_sanity::<TapeDelay>(EffectVoicing::TapeDelay(TapeDelayVoicing::default()), p, rate);
        assert!(peak < 4.0 && energy > 0.01, "tape_delay rate={rate} peak={peak} energy={energy}");

        // BBD Flanger (SBF-325 voicing)
        let mut p = [0.0f32; MAX_PARAMS];
        p[0] = 0.8;
        p[1] = 80.0;
        p[2] = 1.0;
        p[3] = 180.0;
        p[4] = 2.0;
        p[5] = 75.0;
        p[6] = 0.7;
        p[7] = 4.0;
        p[15] = 0.0;
        let (peak, energy) = run_kernel_sanity::<BbdFlanger>(EffectVoicing::BbdFlanger(BbdFlangerVoicing::default()), p, rate);
        assert!(peak < 4.0 && energy > 0.01, "bbd_flanger rate={rate} peak={peak} energy={energy}");

        // Analog Phaser (PH-1 voicing)
        let mut p = [0.0f32; MAX_PARAMS];
        p[0] = 0.6;
        p[1] = 64.0;
        p[2] = 90.0;
        p[3] = 90.0;
        p[4] = 0.0;
        p[5] = 1.0;
        p[6] = 40.0;
        p[7] = 127.0;
        let (peak, energy) = run_kernel_sanity::<AnalogPhaser>(EffectVoicing::AnalogPhaser(AnalogPhaserVoicing::default()), p, rate);
        assert!(peak < 4.0 && energy > 0.01, "analog_phaser rate={rate} peak={peak} energy={energy}");

        // Voiced Clean Combo (JC-120 voicing)
        let mut p = [0.0f32; MAX_PARAMS];
        p[0] = 5.0;
        p[1] = 6.0;
        p[2] = 0.0;
        p[3] = 5.0;
        p[4] = 5.0;
        p[5] = 6.0;
        p[6] = 6.0;
        p[7] = 1.0;
        p[10] = 1.0; // Chorus on
        p[11] = 5.0;
        p[12] = 5.0;
        p[13] = 90.0;
        let (peak, energy) = run_kernel_sanity::<VoicedCleanCombo>(EffectVoicing::CleanCombo(CleanComboVoicing::default()), p, rate);
        assert!(peak < 4.0 && energy > 0.01, "clean_combo rate={rate} peak={peak} energy={energy}");

        // Voiced Overdrive (OD-1 vs DS-1 distinct voicings)
        let mut p = [0.0f32; MAX_PARAMS];
        p[0] = 60.0;
        p[1] = 90.0;
        p[6] = 160.0;
        p[7] = 0.0;
        p[8] = 1000.0;
        p[9] = 0.0;
        p[10] = 0.7;
        p[11] = 5000.0;
        p[12] = 75.0;
        p[13] = 63.0;
        let od1 = OverdriveVoicing {
            pre_hp_hz: 720.0,
            pre_mid_hz: 760.0,
            pre_mid_db: 6.5,
            pre_mid_q: 0.72,
            drive_min_db: 10.0,
            drive_max_db: 38.0,
            clip_asymmetry: 0.28,
            clip_hardness: 1.45,
            post_lp_hz: 4200.0,
            post_low_shelf_hz: 220.0,
            post_low_shelf_db: -2.0,
            output_trim_db: 0.0,
        };
        let ds1 = OverdriveVoicing {
            pre_hp_hz: 160.0,
            pre_mid_hz: 900.0,
            pre_mid_db: -4.5,
            pre_mid_q: 0.85,
            drive_min_db: 18.0,
            drive_max_db: 52.0,
            clip_asymmetry: 0.05,
            clip_hardness: 3.6,
            post_lp_hz: 5200.0,
            post_low_shelf_hz: 140.0,
            post_low_shelf_db: 2.5,
            output_trim_db: -2.0,
        };
        let (peak_od, energy_od) = run_kernel_sanity::<VoicedOverdrive>(EffectVoicing::Overdrive(od1), p, rate);
        let (peak_ds, energy_ds) = run_kernel_sanity::<VoicedOverdrive>(EffectVoicing::Overdrive(ds1), p, rate);
        assert!(peak_od < 4.0 && energy_od > 0.01, "od1 rate={rate} peak={peak_od} energy={energy_od}");
        assert!(peak_ds < 4.0 && energy_ds > 0.01, "ds1 rate={rate} peak={peak_ds} energy={energy_ds}");
        assert!((energy_od - energy_ds).abs() > 1e-3, "OD-1 and DS-1 voicings must produce distinct audio");
    }
}
