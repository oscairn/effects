// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every plugin's reported latency is the delay of its dry sound, and `clap.tail` is not offered where the answer would
//! be a wrong 0.
use oscairn_effects::clap_entry;
use oscairn_plugin::clap_sys::ext::latency::{clap_plugin_latency, CLAP_EXT_LATENCY};
use oscairn_plugin::clap_sys::ext::tail::{clap_plugin_tail, CLAP_EXT_TAIL};
use oscairn_plugin::testing::Harness;
use std::ffi::CString;

fn latency(h: &Harness) -> u32 {
    // SAFETY: the plugin's latency table, called with that plugin on the main thread.
    unsafe { h.extension::<clap_plugin_latency>(CLAP_EXT_LATENCY.to_bytes_with_nul()).expect("clap.latency").get.unwrap()(h.plugin()) }
}

#[test]
fn the_framed_effects_report_their_block_delay() {
    for name in ["reverb", "eq", "delay", "dynamics", "tremolo-rotary", "chorus", "amp-chain", "vocoder"] {
        let h = Harness::new(&clap_entry, &CString::new(format!("org.oscairn.effects.{name}")).unwrap(), 48000.0, 4096).unwrap();
        assert_eq!(latency(&h), 16, "{name}");
        // SAFETY: only asks whether the table is there.
        assert!(unsafe { h.extension::<clap_plugin_tail>(CLAP_EXT_TAIL.to_bytes_with_nul()) }.is_none(), "{name}");
    }
}

#[test]
fn the_reported_latency_is_the_dry_sounds_delay() {
    // Reverb 2 with its Mix (id 521) at 0, at host blocks that do not line up with the plugin's.
    for frames in [1usize, 16, 37, 256] {
        let mut h = Harness::new(&clap_entry, c"org.oscairn.effects.reverb", 48000.0, 4096).unwrap();
        assert!(h.load(b"oscairn-effects-1 org.oscairn.effects.reverb\n1=2\n521=0\n"));
        let mut heard = Vec::new();
        while heard.len() < 512 {
            let mut i = vec![vec![0.0f32; frames]; 2];
            if (heard.len()..heard.len() + frames).contains(&100) {
                (i[0][100 - heard.len()], i[1][100 - heard.len()]) = (1.0, 1.0);
            }
            let mut o = vec![vec![0.0f32; frames]; 2];
            h.process(&mut i, &mut o, &[]);
            heard.extend_from_slice(&o[0]);
        }
        let at = heard.iter().position(|x| x.abs() > 0.5).unwrap();
        assert_eq!(at - 100, latency(&h) as usize, "{frames}-frame blocks");
    }
}
