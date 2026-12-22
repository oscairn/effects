// SPDX-License-Identifier: AGPL-3.0-or-later
//! The cabinet the Amp Chain plugin's combo and stack types end in: ten speakers with the microphone at the cone's
//! centre or edge, and two early reflections. The neutral cabinets are plain designs; the measured ones are fitted to
//! renders.
use crate::eq::{self, DESIGN_RATE};
use crate::hall::Ramp;
use crate::math;
use crate::sections::{moved, scaled, second_order, taken, Cascade, Section, UNITY};

pub const CABINETS: usize = 10;
/// The longest reflection.
const AIR_SECONDS: f64 = 0.025;

/// One cabinet's reflections: two of (seconds, gain).
pub type Air = [(f64, f64); 2];

pub trait Speakers {
    #[doc(hidden)]
    fn cabinet(k: usize, edge: bool, rate: f64) -> [[f64; 5]; 4];
    fn air(k: usize) -> Air;
    #[doc(hidden)]
    fn air_filter(rate: f64) -> [f64; 5];
}

pub struct Neutral;
/// The neutral cabinets: high-pass (Hz, Q), presence peak (Hz, dB) and low-pass (Hz, Q); from big closed boxes to a
/// small open one.
const NEUTRAL: [[(f64, f64); 3]; CABINETS] = [
    [(75.0, 1.0), (2600.0, 4.0), (4600.0, 0.9)],
    [(90.0, 0.8), (2300.0, 3.0), (5400.0, 0.9)],
    [(110.0, 0.8), (1900.0, 3.0), (4800.0, 0.8)],
    [(85.0, 0.7), (2800.0, 4.0), (6200.0, 0.9)],
    [(95.0, 0.9), (1600.0, 2.0), (5000.0, 0.7)],
    [(70.0, 1.1), (3100.0, 5.0), (5200.0, 1.0)],
    [(80.0, 0.9), (2100.0, 3.0), (4200.0, 0.8)],
    [(90.0, 0.7), (3400.0, 3.0), (7000.0, 0.8)],
    [(105.0, 0.7), (1400.0, 2.0), (6000.0, 0.7)],
    [(160.0, 0.9), (1200.0, 4.0), (3800.0, 0.9)],
];
impl Speakers for Neutral {
    fn cabinet(k: usize, edge: bool, rate: f64) -> [Section; 4] {
        let [(high, high_q), (peak, db), (low, low_q)] = NEUTRAL[k];
        // Off the cone's centre there is less presence and less top.
        let (db, low) = if edge { (db * 0.3, low * 0.7) } else { (db, low) };
        [
            second_order(high, high_q, true, rate),
            taken(|b| eq::peaking(b, rate, peak, db, 1.0, false)),
            second_order(low, low_q, false, rate),
            second_order(low * 1.3, 0.6, false, rate),
        ]
    }
    fn air(k: usize) -> Air {
        let first = 0.0045 + 0.0011 * k as f64;
        [(first, -0.22), (first * 1.83, 0.16)]
    }
    fn air_filter(rate: f64) -> Section {
        second_order(2500.0, 0.6, false, rate)
    }
}

/// The cabinets the measured amplifiers share.
pub struct Measured;

/// The cabinets at 44.1 kHz, microphone at the centre and at the edge: gain, then four sections as b1, b2, a1, a2
/// with b0 and a0 at 1.
type Sections = (f64, [[f64; 4]; 4]);
#[rustfmt::skip]
const CABINET: [[Sections; 2]; CABINETS] = [
    [
        (0.0532288, [[-0.946404, 0.719095, -1.184447, 0.696411], [-1.999608, 0.999608, -1.203615, 0.471193], [-1.865814, 0.878845, -1.992348, 0.992569], [1.999999, 0.999999, -1.728394, 0.741944]]),
        (0.0403480, [[1.996620, 1.000001, -0.554199, 0.372315], [-0.775466, 0.920186, -1.297242, 0.585572], [-1.999608, 0.999608, -1.992348, 0.992569], [-1.845745, 0.860330, -1.775269, 0.785279]]),
    ],
    [
        (0.0411534, [[1.998537, 0.999425, -0.832396, 0.385009], [-1.851948, 0.890909, -1.776855, 0.835571], [-1.999621, 0.999621, -1.996837, 0.996916], [0.000591, -1.000564, -1.618043, 0.627076]]),
        (0.0191964, [[1.990150, 0.991112, -1.024535, 0.643188], [-1.935139, 0.968823, -1.875854, 0.910034], [-1.999614, 0.999614, -1.996837, 0.996916], [0.008986, -1.008972, -1.776611, 0.782349]]),
    ],
    [
        (0.0733172, [[2.004744, 0.999992, -1.074584, 0.419917], [-1.999608, 0.999608, -1.964233, 0.965698], [-1.948770, 0.950224, -1.992978, 0.993036], [-0.992138, 0.090198, -1.404288, 0.543085]]),
        (0.0509436, [[1.996813, 0.999994, -1.956299, 0.958130], [-1.999608, 0.999608, -1.992978, 0.993036], [-1.936208, 0.938020, -1.222191, 0.479256], [-0.995250, 0.133242, -1.309168, 0.490698]]),
    ],
    [
        (0.0262959, [[-1.864988, 0.892633, -1.256838, 0.660767], [-1.999607, 0.999607, -1.998043, 0.998147], [-0.043507, -0.956495, -1.770513, 0.796758], [2.045541, 1.045493, -1.486685, 0.506460]]),
        (0.0187885, [[2.006465, 1.006506, -1.189576, 0.571900], [-1.891152, 0.923239, -1.800661, 0.827272], [-1.999605, 0.999605, -1.998043, 0.998147], [-0.006468, -0.993538, -1.552244, 0.569211]]),
    ],
    [
        (0.0520639, [[-1.028367, 0.937211, -1.078369, 0.729615], [-1.999608, 0.999608, -1.338380, 0.619874], [-1.817528, 0.832555, -1.990885, 0.990983], [2.003470, 0.999997, -1.756960, 0.771486]]),
        (0.0267577, [[-1.068307, 0.803747, -1.173219, 0.656249], [-1.873234, 0.901489, -1.350947, 0.563106], [-1.999608, 0.999608, -1.990885, 0.990983], [1.995403, 1.000004, -1.818236, 0.838744]]),
    ],
    [
        (0.0690602, [[1.996595, 0.999995, -1.280761, 0.758911], [-0.893234, 0.787538, -1.993898, 0.994131], [-1.999608, 0.999608, -1.597914, 0.625744], [-1.851319, 0.866759, -0.892812, 0.179688]]),
        (0.0220844, [[-0.788412, 0.919730, -0.712768, 0.520386], [-1.999608, 0.999608, -1.326172, 0.575073], [-1.746056, 0.772190, -1.993898, 0.994131], [2.002615, 1.000000, -1.760133, 0.773072]]),
    ],
    [
        (0.0215597, [[-1.865106, 0.892726, -1.418214, 0.640992], [-1.999608, 0.999608, -1.846315, 0.873658], [-0.013733, -0.924667, -1.990652, 0.990765], [2.047450, 1.047400, -1.190793, 0.212766]]),
        (0.0144312, [[1.996504, 1.000711, -1.388671, 0.620360], [-1.999608, 0.999608, -1.990652, 0.990765], [-1.825411, 0.844090, -1.789329, 0.807636], [0.140591, -0.858056, -1.136859, 0.200941]]),
    ],
    [
        (0.0908518, [[-1.884013, 0.901380, -1.338381, 0.619875], [-1.999660, 0.999660, -1.995639, 0.995752], [-1.813982, 0.813992, -1.814311, 0.831038], [2.000000, 0.999999, -1.754550, 0.758458]]),
        (0.0736734, [[-1.873417, 0.891481, -1.260241, 0.572500], [-1.999543, 0.999544, -1.995639, 0.995751], [-1.770831, 0.770817, -1.797579, 0.814899], [2.002843, 0.999999, -1.775928, 0.779483]]),
    ],
    [
        (0.0675059, [[-1.767587, 0.790423, -1.399289, 0.605954], [-1.999590, 0.999590, -1.993211, 0.993340], [-1.931461, 0.931459, -1.947988, 0.948599], [2.002361, 0.999997, -1.543165, 0.589451]]),
        (0.0360003, [[1.994635, 0.999997, -1.362793, 0.590211], [-1.890980, 0.929230, -1.852662, 0.890137], [-1.999600, 0.999600, -1.993212, 0.993340], [-1.931486, 0.931485, -1.947998, 0.948609]]),
    ],
    [
        (0.0161917, [[-1.000000, 0.000000, -1.464599, 0.667728], [-1.850513, 0.850543, -1.987465, 0.988038], [1.649460, 0.665998, -0.749018, 0.000000], [2.059531, 1.059464, 0.247913, -0.323070]]),
        (0.0135626, [[-1.999608, 0.999608, -1.258668, 0.523313], [-1.529707, 0.570259, -1.987465, 0.988037], [1.907475, 0.908841, -1.610202, 0.648188], [2.058783, 1.057358, 0.586971, -0.359572]]),
    ],
];
/// The reflections, delays in samples at 44.1 kHz, and the filter they share.
const AIR: [Air; CABINETS] = [
    [(560.0, -0.00487), (997.0, -0.00480)],
    [(450.0, -0.00428), (900.0, -0.00421)],
    [(419.0, -0.00423), (653.0, -0.00427)],
    [(635.0, 0.00413), (825.0, 0.00407)],
    [(44.0, -0.00410), (71.0, -0.00334)],
    [(613.0, -0.00427), (1094.0, -0.00418)],
    [(335.0, -0.00483), (997.0, -0.00482)],
    [(644.0, -0.00426), (997.0, -0.00417)],
    [(719.0, -0.00486), (1036.0, -0.00478)],
    [(375.0, -0.00491), (732.0, -0.00463)],
];
const AIR_FILTER: Section = [1.0, -1.15307, 0.14066, -1.96508, 0.9654];

impl Speakers for Measured {
    fn cabinet(k: usize, edge: bool, rate: f64) -> [Section; 4] {
        let (gain, sections) = &CABINET[k][edge as usize];
        let mut out = sections.map(|[b1, b2, a1, a2]| moved([1.0, b1, b2, a1, a2], rate));
        out[0] = scaled(out[0], *gain);
        out
    }
    fn air(k: usize) -> Air {
        AIR[k].map(|(samples, gain)| (samples / DESIGN_RATE, gain))
    }
    fn air_filter(rate: f64) -> Section {
        moved(AIR_FILTER, rate)
    }
}

/// `d` frames back from the write position `w` of a ring of `len`.
#[inline]
pub(crate) fn back(w: usize, d: usize, len: usize) -> usize {
    if w >= d {
        w - d
    } else {
        w + len - d
    }
}

/// The running cabinet. Its reflections' line is the kernel's memory, `frames(rate)` long.
pub(crate) struct Cabinet {
    rate: f64,
    sections: Cascade<4>,
    air_filter: Cascade<1>,
    air: Ramp,
    /// The cabinet whose reflections play, and the one they fade out for.
    air_of: usize,
    air_to: usize,
    air_amount: f64,
    taps: [(usize, f64); 2],
    len: usize,
    w: usize,
}

impl Cabinet {
    pub(crate) fn frames(rate: f64) -> usize {
        math::ceil(AIR_SECONDS * rate) as usize + 2
    }

    pub(crate) fn new<S: Speakers>(rate: f64) -> Self {
        let mut air_filter = Cascade::new(rate);
        air_filter.set([S::air_filter(rate)], false, true);
        Cabinet {
            rate,
            sections: Cascade::new(rate),
            air_filter,
            air: Ramp::default(),
            air_of: 0,
            air_to: 0,
            air_amount: 0.0,
            taps: [(1, 0.0); 2],
            len: Self::frames(rate),
            w: 0,
        }
    }

    /// `speaker` 0 is none, `air` 0 to 2; ramps last `n` frames.
    pub(crate) fn set<S: Speakers>(&mut self, speaker: usize, air: usize, edge: bool, n: i32, now: bool) {
        let (sections, amount) = match speaker {
            0 => ([UNITY; 4], 0.0),
            k => (S::cabinet(k - 1, edge, self.rate), air as f64),
        };
        self.sections.set(sections, true, now);
        self.air_amount = amount;
        self.air_to = speaker.max(1) - 1;
        if now {
            self.air_of = self.air_to;
        }
        // Another cabinet's reflections start from nothing, once the last one's have faded out.
        self.air.to(if self.air_of == self.air_to { amount } else { 0.0 }, n, now);
    }

    /// Before every block.
    pub(crate) fn prepare<S: Speakers>(&mut self, n: i32) {
        if self.air_of != self.air_to && self.air.v.abs() < 1e-9 {
            self.air_of = self.air_to;
            self.air.to(self.air_amount, n, false);
        }
        self.taps = S::air(self.air_of).map(|(seconds, gain)| ((math::lround(seconds * self.rate) as usize).clamp(1, self.len - 1), gain));
    }

    #[inline]
    pub(crate) fn run(&mut self, x: f64, line: &mut [f32]) -> f64 {
        self.sections.step();
        let x = self.sections.run(0, x);
        let w = self.w;
        let reflected = self.taps.iter().map(|&(d, gain)| gain * line[back(w, d, self.len)] as f64).sum();
        line[w] = x as f32;
        self.w = if w + 1 == self.len { 0 } else { w + 1 };
        x + self.air.next() * self.air_filter.run(0, reflected)
    }
}
