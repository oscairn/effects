// SPDX-License-Identifier: AGPL-3.0-or-later
//! Presence: one knob brings a sound forward and another says where. The two models are one kernel, the sound and three
//! sections beside it, with a [`Voice`] each; the measured one is in `data/measurements/filters-wahs/README.md`.
use crate::flanger::fade_len;
use crate::hall::Ramp;
use crate::math;
use crate::oscairn_chorus::{safe_rate, value};
use crate::sections::{moved, scaled, second_order, Moving, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

pub mod params {
    pub const PRESENCE: usize = 0;
    pub const TEXTURE: usize = 1;
    /// In dB.
    pub const OUTPUT: usize = 2;
    pub const COUNT: usize = 3;
}
use params::*;

/// What the two models differ in.
pub trait Voice {
    /// The gain of the sound itself and the three sections that run beside it, at a presence and a texture of 0 to 1.
    fn design(presence: f64, texture: f64, rate: f64) -> (f64, [Section; 3]);
}
/// The reference's: a thinner bass, a shelf and a band of highs, all three moved by both knobs.
pub struct Yamaha;
/// Up to 9 dB of a shelf that Texture moves from 1 to 8 kHz.
pub struct Oscairn;

/// The knobs' quarters, between which the reference moves its coefficients.
const KNOTS: usize = 5;

/// The three sections at one quarter of Texture.
struct Knot {
    /// The low section's `a1` and `a2`.
    body: [f64; 2],
    /// The shelf's pole.
    edge: f64,
    /// The highs' `a1` and `a2`.
    air: [f64; 2],
    /// At each quarter of Presence: the low section's `b0` and `b1`, the shelf's gain, the highs' `b0` and `b1`, and
    /// the gain of the sound itself, less what the highs need of it to be silent at 0 Hz.
    at: [[f64; 6]; KNOTS],
    /// How much faster than evenly those move towards the next quarter's: the low section's, the highs', the rest.
    bend: [f64; 3],
}
const TEXTURES: [Knot; KNOTS] = [
    Knot {
        body: [-1.998430170772, 0.998430968303],
        edge: 0.69085694,
        air: [-0.58145517, -0.06419514],
        at: [
            [-1.6689747e-4, 1.6681252e-4, -0.03163964, 0.0, 0.0, 1.10215484],
            [-3.0595899e-4, 3.0581509e-4, -0.05810517, 0.01463753, -7.7397066e-3, 1.3191154],
            [-4.5388811e-4, 4.5369182e-4, -0.13836764, 0.37034105, -0.18668789, 1.59425806],
            [-5.3570051e-4, 5.3542983e-4, -0.28597506, 1.05307196, -0.51397669, 2.09891883],
            [-6.35982e-4, 6.3572574e-4, -0.37601203, 1.43139058, -0.6882998, 2.40398319],
        ],
        bend: [0.314, 0.453, 3.556],
    },
    Knot {
        body: [-1.997793305591, 0.997794944067],
        edge: 0.62884522,
        air: [0.13680619, -0.02662219],
        at: [
            [-2.3419172e-4, 2.3401724e-4, -0.04890325, 0.0, 0.0, 1.13150313],
            [-4.2144792e-4, 4.2115211e-4, -0.08598868, 0.03196284, 4.5672208e-3, 1.34794803],
            [-6.2201857e-4, 6.2160847e-4, -0.12628004, 0.78871313, 0.1132595, 1.47174471],
            [-7.4136034e-4, 7.408115e-4, -0.1621927, 2.20587001, 0.31782001, 1.5952543],
            [-8.6810627e-4, 8.6756308e-4, -0.1809346, 2.97577477, 0.42940628, 1.6593297],
        ],
        bend: [2.783, 1.797, 0.804],
    },
    Knot {
        body: [-1.996986379529, 0.996989369013],
        edge: 0.63882447,
        air: [-0.07497535, -0.05938505],
        at: [
            [-3.1775595e-4, 3.1744084e-4, -0.10876553, 0.0, 0.0, 1.29986285],
            [-5.1500634e-4, 5.1451351e-4, -0.1739622, 0.01614078, -1.0511413e-3, 1.49492973],
            [-7.5324778e-4, 7.5255295e-4, -0.25792058, 0.42288405, -0.02616986, 1.74049714],
            [-9.1368675e-4, 9.1278429e-4, -0.3362944, 1.22813961, -0.07350521, 1.98131625],
            [-1.0440161e-3, 1.0430817e-3, -0.377784, 1.68448234, -0.09930329, 2.1081557],
        ],
        bend: [1.853, 6.674, 0.654],
    },
    Knot {
        body: [-1.994855636172, 0.994863562534],
        edge: 0.55145264,
        air: [-0.15948307, -0.42617691],
        at: [
            [-5.3192609e-4, 5.3107364e-4, -0.16228024, 0.0, 0.0, 1.36008665],
            [-8.8266184e-4, 8.8128339e-4, -0.26563967, 1.4042364e-3, -7.3839528e-4, 1.63320751],
            [-1.2864451e-3, 1.2844895e-3, -0.35732436, 0.0339165, -0.02065188, 1.85090112],
            [-1.5421918e-3, 1.5395177e-3, -0.39225833, 0.09327792, -0.06199835, 1.95356321],
            [-1.7784354e-3, 1.7757872e-3, -0.4025237, 0.12492511, -0.08653581, 1.98845129],
        ],
        bend: [1.325, 0.238, 1.356],
    },
    Knot {
        body: [-1.989684185747, 0.989715445873],
        edge: 0.75109864,
        air: [0.25195166, -0.10396004],
        at: [
            [-1.0450874e-3, 1.0419832e-3, -0.06732713, 0.0, 0.0, 1.26323166],
            [-1.7261869e-3, 1.7211375e-3, -0.11063269, 9.0216257e-3, 2.6172355e-3, 1.47627126],
            [-2.5034966e-3, 2.4962846e-3, -0.1611449, 0.23257323, 0.06783859, 1.68826999],
            [-3.0872111e-3, 3.0780553e-3, -0.20410946, 0.67028593, 0.19633032, 1.88214933],
            [-3.4476905e-3, 3.4378783e-3, -0.22635811, 0.91686617, 0.26910336, 1.98180829],
        ],
        bend: [1.0, 1.0, 1.0],
    },
];

/// A place on a knob: the quarter below it and the way to the next.
fn quarter(v: f64) -> (usize, f64) {
    let i = ((v * (KNOTS - 1) as f64) as usize).min(KNOTS - 2);
    (i, v * (KNOTS - 1) as f64 - i as f64)
}
fn mix<const N: usize>(a: [f64; N], b: [f64; N], t: f64) -> [f64; N] {
    core::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

impl Voice for Yamaha {
    fn design(presence: f64, texture: f64, rate: f64) -> (f64, [Section; 3]) {
        let (row, along) = quarter(presence);
        let (knot, over) = quarter(texture);
        let gains = |k: &Knot| {
            let (from, to) = (k.at[row], k.at[row + 1]);
            // The highs grow evenly in dB, from 31 dB under the first quarter.
            let start = if row == 0 { to[3] / 36.0 } else { from[3] };
            let air = (start * math::powf(to[3] / start, along) - start) / (to[3] - start);
            let (plain, highs) = (mix(from, to, along), mix(from, to, air));
            [plain[0], plain[1], plain[2], highs[3], highs[4], plain[5]]
        };
        let (a, b) = (&TEXTURES[knot], &TEXTURES[knot + 1]);
        let [low, high, rest] = a.bend.map(|bend| mix(gains(a), gains(b), over * bend / (1.0 - over + over * bend)));
        let ([low0, low1, ..], [.., air0, air1, _], [_, _, shelf, _, _, own]) = (low, high, rest);
        let (body, air) = (mix(a.body, b.body, over), mix(a.air, b.air, over));
        let edge = a.edge + over * (b.edge - a.edge);
        let sections = [[low0, low1, 0.0, body[0], body[1]], [shelf, 0.0, 0.0, -edge, 0.0], [air0, air1, 0.0, air[0], air[1]]];
        (own - (air0 + air1) / (1.0 + air[0] + air[1]), sections.map(|s| moved(s, rate)))
    }
}
impl Voice for Oscairn {
    fn design(presence: f64, texture: f64, rate: f64) -> (f64, [Section; 3]) {
        let gain = math::powf(10.0, 9.0 * presence / 20.0);
        let low = second_order(1000.0 * math::powf(8.0, texture), 0.5, false, rate);
        (gain, [scaled(low, 1.0 - gain), scaled(UNITY, 0.0), scaled(UNITY, 0.0)])
    }
}

pub struct Presence<V: Voice> {
    rate: f64,
    presence: Ramp,
    texture: Ramp,
    /// Where the running design was made for.
    made: [f64; 2],
    want: (f64, [Section; 3]),
    own: Ramp,
    sections: [Moving<1>; 3],
    output: Ramp,
    last: [f32; COUNT],
    voice: core::marker::PhantomData<V>,
}
pub type YamahaPresence = Presence<Yamaha>;
pub type OscairnPresence = Presence<Oscairn>;

impl<V: Voice> Presence<V> {
    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if now || !(0..COUNT).all(|i| p[i].to_bits() == self.last[i].to_bits()) {
            self.last.copy_from_slice(&p[..COUNT]);
            let n = fade_len(self.rate);
            self.presence.to(value(p[PRESENCE], 0.0, 100.0, 50.0) / 100.0, n, now);
            self.texture.to(value(p[TEXTURE], 0.0, 100.0, 50.0) / 100.0, n, now);
            self.output.to(math::powf(10.0, value(p[OUTPUT], -6.0, 6.0, 0.0) / 20.0), n, now);
        }
        self.presence.advance(BLOCK as i32);
        self.texture.advance(BLOCK as i32);
        let at = [self.presence.v, self.texture.v];
        if now || at != self.made {
            self.made = at;
            self.want = V::design(at[0], at[1], self.rate);
        }
        self.own.to(self.want.0, BLOCK as i32, now);
        for (section, to) in self.sections.iter_mut().zip(self.want.1) {
            section.aim([to], BLOCK, now);
        }
    }
}

impl<V: Voice> Kernel for Presence<V> {
    const PARAMS: usize = COUNT;
    fn memory(_rate: f64) -> usize {
        0
    }
    fn new(rate: f64) -> Self {
        Presence {
            rate: safe_rate(rate),
            presence: Ramp::default(),
            texture: Ramp::default(),
            made: [0.0; 2],
            want: (1.0, [UNITY; 3]),
            own: Ramp::default(),
            sections: core::array::from_fn(|_| Moving::new()),
            output: Ramp::default(),
            last: [f32::NAN; COUNT],
            voice: core::marker::PhantomData,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], _memory: &mut [f32]) {
        *self = Self::new(self.rate);
        self.update(params, true);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, _memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params, false);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            for section in &mut self.sections {
                section.step();
            }
            let (own, output) = (self.own.next(), self.output.next());
            for (ch, side) in [l, r].into_iter().enumerate() {
                let x = *side as f64;
                let beside: f64 = self.sections.iter_mut().map(|s| s.run(ch, x)).sum();
                *side = (output * (own * x + beside)) as f32;
            }
        }
    }
}
