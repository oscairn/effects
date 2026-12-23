// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Amp Chain plugin's two other measured lead amplifiers: [`YamahaUsHighGain`] (Amp parameter set 18) and
//! [`YamahaBritishLegend`], which has the Lead Stack's own parameters (set 7).
//!
//! Both are the same circuit with other parts: a gain pot, up to three tube stages with the filters before each, a
//! tone network, a master volume, a presence control and a power stage.
use crate::cabinet::Measured;
use crate::hall::{interp, Ramp};
use crate::lead_stack::params as lead;
use crate::math;
use crate::mono_amp::{cubic, knob, step, taper, MonoAmp, Places, Tube, TubeState, Voice};
use crate::sections::{bilinear, first_order, moved, pair, scaled, Cascade, Section, UNITY};

/// Parameter indices within Amp parameter set 18.
pub mod params {
    pub const CHANNEL: usize = 0;
    pub const GAIN: usize = 1;
    pub const BASS: usize = 2;
    pub const MIDDLE: usize = 3;
    pub const TREBLE: usize = 4;
    pub const PRESENCE: usize = 5;
    pub const MASTER: usize = 6;
    pub const SPEAKER: usize = 7;
    pub const SPEAKER_AIR: usize = 8;
    pub const MIC_POSITION: usize = 9;
    pub const OUTPUT: usize = 10;
    pub const COUNT: usize = 11;
}
use params as P;

pub type YamahaUsHighGain = MonoAmp<UsHighGain>;
pub type YamahaBritishLegend = MonoAmp<BritishLegend>;

/// A tube with what comes before it: the gain, a high-pass, a low-pass and a shelf's zero and pole (Hz).
struct Stage {
    gain: f64,
    before: [f64; 4],
    tube: Tube,
}
/// Two zeros and two poles (Hz, Q) and a gain.
type Curve = [f64; 5];
struct Head {
    /// The gain pot's zero, then its pole and its level next to the taper with the knob `at` these places.
    zero: f64,
    at: &'static [f64],
    pole: &'static [f64],
    level: &'static [f64],
    /// The zero of every low-pass.
    air: f64,
    first: Option<Stage>,
    stages: [Stage; 2],
    /// The master's gain, a high-pass and a low-pass, and the tone network with every knob at 5.
    master: [f64; 3],
    tone: Curve,
    /// What the knobs change of that, at 0, 2.5, 7.5 and 10: the bass, middle, treble and presence.
    knobs: [&'static [Curve; 4]; 4],
    bias: f64,
    /// The power stage's high-pass, and its level at Output Level 127.
    after: [f64; 2],
}
const BASS: [Curve; 4] = [
    [297.65, 0.26573, 585.65, 0.56148, 0.25588],
    [287.9, 0.2742, 439.45, 0.44483, 0.42601],
    [280.96, 0.23883, 205.32, 0.17073, 1.8786],
    [280.69, 0.23602, 171.39, 0.13994, 2.6935],
];
const BASS_6: [Curve; 4] = [
    [265.13, 0.27762, 520.59, 0.57853, 0.25741],
    [262.48, 0.28927, 399.95, 0.4685, 0.42768],
    [258.96, 0.25808, 189.54, 0.18435, 1.8729],
    [258.81, 0.25541, 158.4, 0.15129, 2.681],
];
const MIDDLE: [Curve; 4] = [
    [664.2, 1.6527, 608.09, 0.85533, 0.98495],
    [624.63, 1.0733, 602.98, 0.85279, 0.99106],
    [585.11, 0.74364, 598.91, 0.85946, 1.0141],
    [572.97, 0.66885, 596.24, 0.85441, 1.0284],
];
const MIDDLE_6: [Curve; 4] = [
    [576.55, 1.4715, 529.22, 0.8849, 0.98125],
    [541.88, 1.0591, 523.54, 0.87858, 0.98983],
    [507.29, 0.78615, 518.99, 0.88812, 1.0149],
    [496.55, 0.71698, 516.3, 0.88299, 1.0297],
];
const PRESENCE_1: [Curve; 4] = [
    [478.46, 0.24035, 434.06, 0.26769, 0.99633],
    [427.93, 0.21121, 407.83, 0.22281, 0.99792],
    [357.62, 0.24034, 373.62, 0.2289, 1.0023],
    [372.75, 0.34163, 405.77, 0.31198, 1.0026],
];
const PRESENCE_3: [Curve; 4] = [
    [103.51, 0.40288, 99.972, 0.41774, 0.99847],
    [141.05, 0.4664, 137.73, 0.47748, 1.0007],
    [246.42, 0.49347, 254.71, 0.47767, 1.0002],
    [265.87, 0.486, 278.86, 0.46362, 1.0008],
];
const PRESENCE_4: [Curve; 4] = [
    [32.525, 0.30924, 30.833, 0.33545, 0.97557],
    [54.928, 0.43704, 51.932, 0.45795, 1.0133],
    [143.21, 0.45738, 173.17, 0.3782, 1.0034],
    [191.58, 0.40599, 333.67, 0.23493, 1.0021],
];
const PRESENCE_6: [Curve; 4] = [
    [733.61, 0.30252, 573.05, 0.39174, 0.99775],
    [561.36, 0.27504, 501.11, 0.30899, 0.99706],
    [354.14, 0.42609, 394.28, 0.38246, 1.0013],
    [306.12, 0.51104, 378.65, 0.4184, 1.0011],
];
const STACK_BASS: [Curve; 4] = [
    [347.2, 2.4831, 401.7, 1.489, 0.80941],
    [401.16, 2.043, 440.27, 2.0211, 0.86096],
    [74.438, 28.405, 74.643, 16.593, 1.0075],
    [74.22, 37.004, 74.795, 16.673, 0.99987],
];
const STACK_MIDDLE: [Curve; 4] = [
    [961.54, 2.1862, 964.85, 1.1632, 0.78761],
    [990.31, 1.4193, 1001.1, 1.1768, 0.89521],
    [1140.4, 1.0081, 1118.8, 1.1001, 1.1033],
    [1209.3, 0.92973, 1163.4, 1.0599, 1.1964],
];
const STACK_PRESENCE: [Curve; 4] = [
    [338.93, 0.7272, 346.37, 0.82911, 0.74324],
    [315.45, 0.61486, 321.88, 0.68275, 0.81093],
    [411.29, 1.0039, 384.24, 0.75541, 1.4626],
    [430.63, 1.1336, 388.06, 0.7254, 1.7554],
];
const STACK_TREBLE: [Curve; 4] = [
    [504.47, 0.27777, 503.35, 0.77754, 0.44268],
    [382.99, 0.50385, 433.98, 0.8773, 0.56894],
    [439.96, 1.5879, 388.12, 1.0231, 1.6015],
    [452.07, 2.176, 366.37, 1.0619, 2.2589],
];
const TREBLE_1: [Curve; 4] = [
    [711.17, 0.35849, 593.04, 0.70927, 1.0909],
    [655.64, 0.4162, 572.31, 0.57405, 1.0382],
    [459.69, 0.30413, 579.25, 0.21205, 0.97522],
    [404.27, 0.25981, 776.78, 0.10974, 0.95679],
];
const TREBLE_3: [Curve; 4] = [
    [668.69, 0.4004, 598.84, 0.74008, 1.0957],
    [630.08, 0.47147, 561.92, 0.66032, 1.0465],
    [480.91, 0.26849, 625.09, 0.18254, 0.97502],
    [418.67, 0.24479, 869.06, 0.095401, 0.95881],
];
const TREBLE_4: [Curve; 4] = [
    [600.22, 0.43027, 580.32, 0.72775, 1.097],
    [639.4, 0.42427, 570.62, 0.58982, 1.0489],
    [530.77, 0.28243, 689.49, 0.19193, 0.97306],
    [449.16, 0.23541, 977.15, 0.088492, 0.95678],
];
const TREBLE_6: [Curve; 4] = [
    [607.24, 0.38897, 495.26, 0.72373, 1.0876],
    [538.88, 0.43676, 467.53, 0.60559, 1.0371],
    [378.67, 0.35958, 472.83, 0.25396, 0.9776],
    [328.86, 0.27925, 628.41, 0.12057, 0.96518],
];

/// The high-gain head's six settings, then the older stack at high and low sensitivity.
const HEADS: [Head; 8] = [
    Head {
        zero: 957.6,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[17580.0, 17694.0, 16369.0, 15288.0, 11007.0, 6644.0],
        level: &[1.0017, 1.0, 1.0417, 1.0275, 1.0104, 1.0181],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.0027162,
            before: [137.49, 4.3242, 9.3275, 2862.6],
            tube: Tube { bias: 0.96098, threshold: 0.13057, charge: 0.0031608, leak: 0.0078258, limit: 10.121 },
        }),
        stages: [
            Stage {
                gain: 1806.1,
                before: [0.093362, 21874.0, 43.968, 14.463],
                tube: Tube { bias: -0.8702, threshold: -0.018777, charge: 0.005622, leak: 0.010445, limit: 4.3429 },
            },
            Stage {
                gain: 13.803,
                before: [22.517, 1749.3, 11174.0, 5700.8],
                tube: Tube { bias: -0.5252, threshold: -0.89845, charge: 0.0075776, leak: 0.013203, limit: 1.4237 },
            },
        ],
        master: [3.8605, 25.648, 19058.0],
        tone: [641.36, 0.8118, 342.83, 0.27241, 1.0],
        knobs: [&BASS, &MIDDLE, &TREBLE_1, &PRESENCE_1],
        bias: 0.010508,
        after: [5.5948, -1.1202],
    },
    Head {
        zero: 18062.0,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[5999.0, 5569.9, 4950.0, 3386.1, 1786.6, 973.61],
        level: &[0.94386, 1.0, 0.9709, 0.97513, 0.94106, 0.87223],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.061232,
            before: [1.5012, 23490.0, 22.269, 414.07],
            tube: Tube { bias: -2.8612, threshold: -0.72841, charge: 0.2209, leak: 0.13554, limit: 10.0 },
        }),
        stages: [
            Stage {
                gain: 0.095226,
                before: [0.044169, 21.824, 13289.0, 20361.0],
                tube: Tube { bias: 0.92618, threshold: -0.05, charge: 0.003, leak: 0.006, limit: 10.0 },
            },
            Stage {
                gain: 18.746,
                before: [0.84648, 1800.5, 0.32083, 5669.3],
                tube: Tube { bias: -0.51159, threshold: -0.77373, charge: 0.0078602, leak: 0.012894, limit: 1.4075 },
            },
        ],
        master: [4.4971, 36.561, 17018.0],
        tone: [630.74, 0.82019, 313.76, 0.26034, 1.0],
        knobs: [&BASS, &MIDDLE, &TREBLE_1, &PRESENCE_1],
        bias: 0.011475,
        after: [4.2957, -1.1182],
    },
    Head {
        zero: 11870.0,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[6016.9, 5782.2, 5015.1, 3424.8, 1817.3, 997.57],
        level: &[0.99041, 1.0, 0.9622, 0.94727, 0.75202, 0.62416],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.35193,
            before: [14.177, 16097.0, 788.64, 2397.3],
            tube: Tube { bias: -13.892, threshold: -0.9357, charge: 0.044651, leak: 0.0056011, limit: 14.855 },
        }),
        stages: [
            Stage {
                gain: 0.043549,
                before: [0.35729, 26786.0, 1588.6, 1119.2],
                tube: Tube { bias: 0.0083406, threshold: -1.3843, charge: 0.0000490734, leak: 0.0000246368, limit: 5.3372 },
            },
            Stage {
                gain: 781937.7165579059,
                before: [3125.4, 4576.5, 15738.0, 25.136],
                tube: Tube { bias: -0.59212, threshold: -0.9062, charge: 0.0084873, leak: 0.01256, limit: 1.5222 },
            },
        ],
        master: [83.129, 819.5, 15132.0],
        tone: [619.12, 0.83669, 88.485, 0.456, 1.0],
        knobs: [&BASS, &MIDDLE, &TREBLE_3, &PRESENCE_3],
        bias: 0.0037246,
        after: [3.4766, -1.1029],
    },
    Head {
        zero: 910.87,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[18441.0, 18571.0, 16871.0, 15612.0, 11393.0, 6992.8],
        level: &[1.0019, 1.0, 1.0325, 1.0161, 0.99523, 0.99492],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.055687,
            before: [0.35543, 2728.4, 14077.0, 17483.0],
            tube: Tube { bias: -5.3111, threshold: -0.44639, charge: 0.020855, leak: 0.0050086, limit: 11.329 },
        }),
        stages: [
            Stage {
                gain: 0.081124,
                before: [1.117, 21545.0, 47063.0, 46353.0],
                tube: Tube { bias: 0.76584, threshold: -0.47442, charge: 0.0016523, leak: 0.021916, limit: 7.7028 },
            },
            Stage {
                gain: 500.59,
                before: [24.655, 5173.5, 11041.0, 1737.0],
                tube: Tube { bias: -0.58043, threshold: -0.76068, charge: 0.0069865, leak: 0.0088835, limit: 1.342 },
            },
        ],
        master: [3.5072, 41.085, 15053.0],
        tone: [543.52, 0.80152, 274.87, 0.44958, 1.0],
        knobs: [&BASS, &MIDDLE, &TREBLE_4, &PRESENCE_4],
        bias: 0.0057748,
        after: [4.003, -1.1173],
    },
    Head {
        zero: 27.026,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[5788.6, 5383.5, 4788.6, 3281.9, 1742.1, 964.22],
        level: &[0.94956, 1.0, 0.97641, 0.96995, 0.9459, 0.88785],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.058569,
            before: [3.6204, 22356.0, 17348.0, 448.98],
            tube: Tube { bias: -2.6274, threshold: -0.5041, charge: 0.22405, leak: 0.14199, limit: 10.492 },
        }),
        stages: [
            Stage {
                gain: 0.067984,
                before: [22.4, 18926.0, 168.24, 143.06],
                tube: Tube { bias: 0.86261, threshold: -0.85472, charge: 0.0036777, leak: 0.006488, limit: 7.3443 },
            },
            Stage {
                gain: 1577.8,
                before: [0.43648, 2102.0, 8993.7, 3929.8],
                tube: Tube { bias: -0.65139, threshold: -0.83928, charge: 0.0088506, leak: 0.011542, limit: 1.5603 },
            },
        ],
        master: [3.4355, 43.463, 14232.0],
        tone: [536.8, 0.80285, 273.4, 0.46174, 1.0],
        knobs: [&BASS, &MIDDLE, &TREBLE_4, &PRESENCE_4],
        bias: 0.0057609,
        after: [3.8566, -1.1189],
    },
    Head {
        zero: 29.05,
        at: &[0.05, 0.15, 0.3, 0.5, 0.75, 1.0],
        pole: &[5887.0, 5583.0, 4719.3, 3257.8, 1745.8, 979.69],
        level: &[0.98599, 1.0, 0.97301, 0.93139, 0.76221, 0.63867],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.079215,
            before: [0.50861, 30261.0, 24715.0, 460.54],
            tube: Tube { bias: -2.2682, threshold: -0.41369, charge: 0.21659, leak: 0.15074, limit: 10.0 },
        }),
        stages: [
            Stage {
                gain: 0.01496,
                before: [0.22597, 14385.0, 183.76, 137.76],
                tube: Tube { bias: 0.96076, threshold: -0.96129, charge: 0.0074999, leak: 0.01174, limit: 10.0 },
            },
            Stage {
                gain: 35615.0,
                before: [35.199, 2965.1, 7273.4, 2952.1],
                tube: Tube { bias: 0.029247, threshold: 9.198, charge: 0.0017362, leak: 0.010258, limit: 24.01 },
            },
        ],
        master: [5.0363, 52.202, 12436.0],
        tone: [540.65, 0.85514, 322.94, 0.36035, 1.0],
        knobs: [&BASS_6, &MIDDLE_6, &TREBLE_6, &PRESENCE_6],
        bias: 0.00059158,
        after: [3.7727, -1.1018],
    },
    Head {
        zero: 5633.0,
        at: &[0.05, 0.1, 0.2, 0.36, 0.5, 0.6, 0.75, 1.0],
        pole: &[10703.0, 9968.2, 8046.5, 4691.9, 2999.5, 2044.2, 1530.1, 773.68],
        level: &[0.98928, 1.0, 0.97999, 0.89703, 0.7945, 0.68719, 0.65008, 0.57628],
        air: 18004.0,
        first: Some(Stage {
            gain: 0.12246,
            before: [0.1519, 4622.3, 222.48, 12058.0],
            tube: Tube { bias: -1.026, threshold: -1.6133, charge: 0.088315, leak: 0.22676, limit: 8.4426 },
        }),
        stages: [
            Stage {
                gain: 2.4448,
                before: [6.2595, 17433.0, 2854.2, 3484.4],
                tube: Tube { bias: -1.3174, threshold: -2.1122, charge: 0.0045117, leak: 0.011053, limit: 14.505 },
            },
            Stage {
                gain: 0.15927,
                before: [0.40395, 16941.0, 32.049, 3.4283],
                tube: Tube { bias: 0.94138, threshold: -0.94523, charge: 0.011661, leak: 0.023722, limit: 7.8205 },
            },
        ],
        master: [10718.0, 527.85, 218.73],
        tone: [542.97, 1.2888, 1959.6, 0.10378, 1.0],
        knobs: [&STACK_BASS, &STACK_MIDDLE, &STACK_TREBLE, &STACK_PRESENCE],
        bias: 0.0026634,
        after: [3.301, 0.44031],
    },
    Head {
        zero: 895.92,
        at: &[0.05, 0.1, 0.2, 0.36, 0.5, 0.6, 0.75, 1.0],
        pole: &[10491.0, 9911.9, 8036.3, 4579.8, 2757.6, 1940.7, 1344.0, 602.65],
        level: &[0.99579, 1.0, 0.99113, 0.96427, 0.90921, 0.87888, 0.75715, 0.81897],
        air: 18004.0,
        first: None,
        stages: [
            Stage {
                gain: 0.038252,
                before: [0.23592, 16298.0, 835.17, 3313.2],
                tube: Tube { bias: -1.7575, threshold: -0.77576, charge: 0.016236, leak: 0.0068099, limit: 11.5 },
            },
            Stage {
                gain: 1.397,
                before: [0.25766, 3054.4, 4196.3, 1073.4],
                tube: Tube { bias: -1.3723, threshold: -0.48418, charge: 0.016832, leak: 0.0060416, limit: 11.645 },
            },
        ],
        master: [1.4661, 0.22842, 18706.0],
        tone: [504.56, 0.64282, 1354.0, 0.072195, 1.0],
        knobs: [&STACK_BASS, &STACK_MIDDLE, &STACK_TREBLE, &STACK_PRESENCE],
        bias: 0.0027118,
        after: [0.28084, -0.44281],
    },
];

const KNOB_AT: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// A knob's curve at `v`, between the measured ones; at the middle it changes nothing.
fn turned(table: &[Curve; 4], v: f64) -> Section {
    let [low, near, over, high] = table;
    // At the middle: halfway between its neighbours, zeros and poles alike.
    let mid = |i: usize| math::sqrt(math::sqrt(near[i % 4] * near[(i + 2) % 4] * over[i % 4] * over[(i + 2) % 4]));
    let at = |i: usize| {
        let mid = if i == 4 { 1.0 } else { mid(i) };
        math::exp(interp(&KNOB_AT, &[low[i], near[i], mid, over[i], high[i]].map(math::ln), v))
    };
    curve(&[at(0), at(1), at(2), at(3), at(4)])
}

fn curve(&[zero, zero_q, pole, pole_q, gain]: &Curve) -> Section {
    scaled(bilinear(pair(zero, zero_q), pair(pole, pole_q)), gain)
}

pub struct Amp {
    rate: f64,
    head: Option<usize>,
    pot: Cascade<4>,
    first: Option<TubeState>,
    before: [Cascade<3>; 2],
    tubes: [TubeState; 2],
    /// When the channel changes the amplifier fades out, takes the next one and its knobs, and fades in.
    fade: Ramp,
    next: Option<(usize, [f64; 6])>,
    frames: i32,
    tone: Cascade<7>,
    bias: f64,
    after: Cascade<1>,
}

impl Amp {
    fn new(rate: f64) -> Self {
        let idle = TubeState::new(HEADS[0].stages[0].tube, rate);
        Amp {
            rate,
            head: None,
            pot: Cascade::new(rate),
            first: None,
            before: [Cascade::new(rate), Cascade::new(rate)],
            tubes: [idle; 2],
            fade: Ramp::default(),
            next: None,
            frames: 1,
            tone: Cascade::new(rate),
            bias: 0.0,
            after: Cascade::new(rate),
        }
    }

    /// `knobs`: gain, bass, middle, treble, presence and master, 0 to 1.
    fn set(&mut self, which: usize, knobs: [f64; 6], n: i32, now: bool) {
        self.frames = n;
        if !now && self.head != Some(which) {
            self.next = Some((which, knobs));
            self.fade.to(0.0, n, false);
        } else {
            if self.next.take().is_some() {
                self.fade.to(1.0, n, now);
            }
            self.take(which, knobs, n, now);
        }
    }

    fn take(&mut self, which: usize, [gain, bass, middle, treble, presence, master]: [f64; 6], n: i32, now: bool) {
        let head = &HEADS[which];
        let rate = self.rate;
        // Another channel's circuit starts from silence.
        let fresh = self.head != Some(which);
        if fresh {
            self.head = Some(which);
            self.first = head.first.as_ref().map(|s| TubeState::new(s.tube, rate));
            self.tubes = [0, 1].map(|i| TubeState::new(head.stages[i].tube, rate));
            self.bias = head.bias;
            self.fade.to(1.0, n, self.next.is_none());
        }
        let low = |hz: f64| first_order(head.air, hz);
        let filters = |s: &Stage| [scaled(first_order(0.0, s.before[0]), s.gain), low(s.before[1]), first_order(s.before[2], s.before[3])];
        let level = interp(head.at, head.level, gain) * taper(gain) / taper(0.15);
        let pot = scaled(first_order(head.zero, interp(head.at, head.pole, gain)), level);
        // Without a first tube the pot is before the second's filters.
        let [a, b, c] = head.first.as_ref().map_or([UNITY; 3], filters);
        self.pot.set([pot, a, b, c].map(|s| moved(s, rate)), fresh, now);
        for (cascade, stage) in self.before.iter_mut().zip(&head.stages) {
            cascade.set(filters(stage).map(|s| moved(s, rate)), fresh, now);
        }
        let [level, high_pass, low_pass] = head.master;
        let [b, m, t, p] = [0, 1, 2, 3].map(|i| turned(head.knobs[i], [bass, middle, treble, presence][i]));
        let tone = [scaled(first_order(0.0, high_pass), level * taper(master) / taper(0.5)), low(low_pass), curve(&head.tone), b, m, t, p];
        self.tone.set(tone.map(|s| moved(s, rate)), fresh, now);
        self.after.set([moved(scaled(first_order(0.0, head.after[0]), head.after[1]), rate)], fresh, now);
    }

    fn run(&mut self, x: f64) -> f64 {
        let fade = self.fade.next();
        if fade == 0.0 {
            if let Some((which, knobs)) = self.next {
                self.take(which, knobs, self.frames, true);
                self.next = None;
            }
        }
        self.pot.step();
        let mut y = self.pot.run(0, x);
        if let Some(tube) = &mut self.first {
            y = tube.run(y);
        }
        for (before, tube) in self.before.iter_mut().zip(&mut self.tubes) {
            before.step();
            y = tube.run(before.run(0, y));
        }
        self.tone.step();
        self.after.step();
        let y = cubic(self.tone.run(0, y) + self.bias) - cubic(self.bias);
        fade * self.after.run(0, y)
    }

    fn still(&self) -> bool {
        self.first.is_none_or(|t| t.still()) && self.tubes.iter().all(|t| t.still())
    }
}

/// The two-channel high-gain head. Noise at 54 settings of channel and gain nulls to -26 dB in the middle when quiet and
/// -17 dB when loud; the least at full gain, -13 dB.
pub struct UsHighGain(Amp);
impl Voice for UsHighGain {
    type Speakers = Measured;
    const PLACES: Places = Places { speaker: P::SPEAKER, output: P::OUTPUT, count: P::COUNT };
    const OUTPUT: f64 = 1.0;
    fn new(rate: f64) -> Self {
        UsHighGain(Amp::new(rate))
    }
    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let knobs = [P::GAIN, P::BASS, P::MIDDLE, P::TREBLE, P::PRESENCE, P::MASTER].map(|i| knob(p, i));
        self.0.set(step(p, P::CHANNEL, 5), knobs, n, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.0.run(x)
    }
    fn still(&self) -> bool {
        self.0.still()
    }
}

/// The older stack, with an input for each sensitivity: Character 0 is the low one, which has a tube less. It has no
/// Tone Shift. Noise over the gain nulls to -41 dB in the middle at low sensitivity, and to -29 dB (quiet) and -23 dB
/// (loud) at high.
pub struct BritishLegend(Amp);
impl Voice for BritishLegend {
    type Speakers = Measured;
    const PLACES: Places = Places { speaker: lead::SPEAKER, output: lead::OUTPUT, count: lead::COUNT };
    const OUTPUT: f64 = 1.0;
    fn new(rate: f64) -> Self {
        BritishLegend(Amp::new(rate))
    }
    fn set(&mut self, p: &[f32], n: i32, now: bool) {
        let knobs = [lead::PREAMP, lead::BASS, lead::MIDDLE, lead::TREBLE, lead::PRESENCE, lead::MASTER].map(|i| knob(p, i));
        self.0.set(if step(p, lead::CHARACTER, 2) == 0 { 7 } else { 6 }, knobs, n, now);
    }
    fn run(&mut self, x: f64) -> f64 {
        self.0.run(x)
    }
    fn still(&self) -> bool {
        self.0.still()
    }
}
