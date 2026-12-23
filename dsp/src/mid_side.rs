// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Dynamics plugin's Mid/Side Compressor type (Dynamics parameter set 7): a stereo expander, then the middle and
//! the sides each with two EQ bands, a compressor of one of twelve characters and a level, then a balance of the two.
//!
//! The measured model's laws were fitted to sample-exact gains and transfer functions; the comments say how closely
//! where it is not exact. The neutral model is the same circuit with characters of its own.
use crate::eq::DESIGN_RATE;
use crate::hall::Ramp;
use crate::level_comp::{bell, gain_of, half_gain_hz, over_knee, ramp_samples, ringing_fall, shelf, Blocker, Follower, Steps, INPUT_K, INSERTION_LEVEL};
use crate::math::{self, PI};
use crate::sections::{high_pass1, second_order, Cascade, Section, UNITY};
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Parameter indices within Dynamics parameter set 7.
pub mod params {
    pub const BALANCE: usize = 0;
    pub const MID_GAIN: usize = 1;
    pub const SIDE_GAIN: usize = 2;
    pub const EXPANDER: usize = 3;
    pub const COMP_TYPE: usize = 4;
    /// Threshold, Curve and Makeup Gain of the middle, then of the sides.
    pub const COMP: usize = 5;
    pub const EQ_POSITION: usize = 11;
    /// Frequency, Gain and Q of the middle's low and high band, then of the sides'.
    pub const EQ: usize = 12;
    pub const COUNT: usize = 24;
}

/// One compressor character at one Curve.
#[derive(Clone, Copy)]
struct Law {
    /// Against the Threshold, at the insertion level.
    threshold_db: f64,
    slope: f64,
    knee_db: f64,
    attack_ms: f64,
    release_ms: f64,
    /// The share of the part that is not compressed.
    dry: f64,
    /// The level and, where it saturates, the ceiling (0 for none) of the middle and of the sides.
    gain: [f64; 2],
    ceiling: [f64; 2],
}
const fn law([threshold_db, slope, knee_db, attack_ms, release_ms]: [f64; 5], dry: f64, gain: [f64; 2], ceiling: [f64; 2]) -> Law {
    Law { threshold_db, slope, knee_db, attack_ms, release_ms, dry, gain, ceiling }
}
/// No compressor.
const IDLE: Law = law([0.0, 0.0, 1.0, 10.0, 100.0], 0.0, [1.0, 1.0], [0.0, 0.0]);

/// The measured laws are this far apart in Curve, from 0 to 100; between them they run straight.
const CURVE_STEP: f64 = 12.5;
/// Threshold (decibels, against the parameter, at the insertion level), slope, knee (decibels), attack and release
/// (milliseconds) and the dry share.
#[rustfmt::skip]
const MEASURED_LAWS: [[[f64; 6]; 9]; 12] = [
    // Natural.
    [
        [2.29, 0.1686, 37.11, 26.26, 287.5, 0.3360],
        [2.81, 0.2352, 34.63, 26.07, 260.7, 0.2935],
        [3.44, 0.2658, 31.66, 23.09, 329.5, 0.2560],
        [4.90, 0.3145, 30.27, 23.24, 228.4, 0.1920],
        [6.16, 0.3467, 27.87, 21.19, 219.9, 0.1381],
        [6.76, 0.3860, 26.57, 20.47, 197.9, 0.1231],
        [7.14, 0.4005, 24.25, 17.96, 250.1, 0.1032],
        [7.76, 0.4460, 24.43, 18.05, 173.6, 0.0593],
        [8.21, 0.4687, 23.71, 16.46, 162.2, 0.0304],
    ],
    // Smooth.
    [
        [3.55, 0.2901, 33.64, 20.92, 341.6, 0.2868],
        [4.05, 0.3578, 32.45, 21.42, 326.7, 0.2451],
        [4.11, 0.3860, 30.31, 20.09, 387.3, 0.2111],
        [5.35, 0.4344, 29.67, 22.74, 288.8, 0.1571],
        [6.24, 0.4640, 27.84, 24.20, 286.6, 0.1032],
        [6.96, 0.4992, 26.51, 24.57, 288.5, 0.0982],
        [7.36, 0.5050, 23.95, 23.99, 376.3, 0.0883],
        [8.23, 0.5480, 23.95, 27.88, 325.1, 0.0469],
        [8.59, 0.5666, 23.57, 29.96, 333.2, 0.0055],
    ],
    // Attack.
    [
        [5.97, 0.4136, 28.77, 30.14, 261.8, 0.2491],
        [6.65, 0.4860, 26.88, 29.93, 260.5, 0.2275],
        [7.07, 0.5025, 23.89, 27.34, 340.8, 0.1861],
        [8.85, 0.5703, 22.46, 29.26, 267.8, 0.1286],
        [10.26, 0.6137, 19.72, 28.96, 269.7, 0.0762],
        [10.97, 0.6458, 18.44, 31.04, 294.2, 0.0648],
        [11.22, 0.6282, 15.60, 29.96, 418.5, 0.0584],
        [11.81, 0.6893, 16.93, 33.76, 395.4, 0.0406],
        [12.00, 0.7028, 16.78, 35.29, 427.1, 0.0079],
    ],
    // Loud.
    [
        [4.72, 0.4446, 29.28, 10.05, 43.9, 0.1991],
        [4.79, 0.4777, 29.03, 9.26, 43.0, 0.1442],
        [4.95, 0.4877, 28.34, 7.60, 59.0, 0.1043],
        [5.64, 0.5180, 27.52, 7.63, 43.0, 0.0798],
        [6.36, 0.5337, 26.15, 6.65, 42.8, 0.0604],
        [6.91, 0.5632, 24.97, 5.61, 33.9, 0.0485],
        [7.50, 0.5711, 23.40, 4.18, 34.4, 0.0565],
        [7.80, 0.5876, 22.63, 4.02, 18.3, 0.0261],
        [7.99, 0.5957, 22.39, 3.52, 10.9, 0.0007],
    ],
    // Hard.
    [
        [8.52, 0.6599, 23.40, 9.65, 129.4, 0.2961],
        [8.90, 0.6631, 22.22, 9.53, 118.0, 0.2571],
        [8.98, 0.6459, 21.02, 8.39, 130.4, 0.2321],
        [9.77, 0.6789, 20.24, 8.98, 97.8, 0.1897],
        [10.44, 0.6957, 18.81, 8.91, 86.9, 0.1188],
        [10.68, 0.7025, 18.25, 7.75, 73.4, 0.0999],
        [10.68, 0.6867, 17.64, 5.91, 80.2, 0.0835],
        [11.22, 0.7214, 17.23, 5.28, 56.5, 0.0326],
        [12.13, 0.7615, 15.42, 3.92, 46.0, 0.0007],
    ],
    // Limiter.
    [
        [8.24, 0.5850, 25.04, 1.10, 191.2, 0.2781],
        [9.39, 0.6214, 23.44, 1.08, 178.7, 0.1946],
        [11.22, 0.6640, 18.39, 1.04, 165.9, 0.1362],
        [11.79, 0.7002, 17.64, 1.05, 134.2, 0.1038],
        [12.40, 0.7416, 16.98, 1.05, 114.5, 0.0864],
        [12.92, 0.7827, 15.33, 1.02, 109.0, 0.0659],
        [13.49, 0.8304, 13.73, 0.97, 101.4, 0.0555],
        [14.39, 0.9776, 12.38, 0.84, 94.3, 0.0207],
        [14.55, 1.0043, 9.53, 0.68, 88.8, 0.0007],
    ],
    // CompSat1.
    [
        [12.27, 0.4229, 41.12, 13.94, 320.4, 0.2090],
        [8.50, 0.4790, 31.96, 19.22, 220.7, 0.1826],
        [6.92, 0.4645, 25.68, 21.27, 333.2, 0.1559],
        [9.79, 0.5801, 27.09, 24.70, 233.8, 0.1348],
        [9.44, 0.5452, 21.38, 25.78, 226.6, 0.1142],
        [9.53, 0.5855, 19.53, 17.97, 163.5, 0.0951],
        [10.30, 0.6116, 18.52, 8.87, 141.5, 0.0759],
        [13.79, 0.8645, 23.49, 9.22, 112.0, 0.0412],
        [16.28, 1.0541, 25.50, 7.78, 157.8, 0.0008],
    ],
    // CompSat2.
    [
        [5.20, 0.3691, 31.31, 14.63, 305.5, 0.2077],
        [4.45, 0.4122, 28.84, 21.21, 222.5, 0.1562],
        [5.75, 0.4625, 28.69, 23.58, 361.0, 0.1147],
        [6.90, 0.4995, 23.93, 26.97, 233.1, 0.0962],
        [9.11, 0.5559, 20.32, 27.95, 211.8, 0.0862],
        [9.15, 0.5765, 19.56, 19.40, 154.9, 0.0726],
        [9.65, 0.5868, 18.57, 9.39, 140.9, 0.0661],
        [10.18, 0.6301, 17.63, 10.01, 96.6, 0.0302],
        [11.40, 0.6761, 16.44, 8.61, 128.5, 0.0025],
    ],
    // CompSat3.
    [
        [5.79, 0.3637, 27.36, 15.84, 266.9, 0.1539],
        [5.81, 0.4618, 27.02, 20.12, 198.9, 0.1305],
        [8.49, 0.5837, 22.01, 16.71, 514.6, 0.1105],
        [7.00, 0.5333, 25.02, 25.00, 232.4, 0.0728],
        [7.69, 0.5506, 23.67, 27.51, 232.6, 0.0352],
        [8.65, 0.5856, 21.98, 32.90, 251.5, 0.0270],
        [9.90, 0.6161, 19.78, 33.97, 368.1, 0.0146],
        [10.68, 0.6919, 19.12, 47.59, 307.6, 0.0102],
        [10.71, 0.6439, 14.69, 51.33, 438.9, 0.0049],
    ],
    // LimitSat1.
    [
        [8.63, 0.5664, 23.30, 2.18, 225.8, 0.2062],
        [9.59, 0.6113, 22.07, 2.34, 156.9, 0.1822],
        [10.25, 0.6267, 20.15, 2.28, 182.1, 0.1682],
        [10.61, 0.6461, 19.20, 2.50, 134.8, 0.1355],
        [10.76, 0.6504, 18.39, 2.61, 123.0, 0.1027],
        [11.27, 0.6773, 16.87, 3.00, 111.1, 0.0756],
        [12.25, 0.7256, 15.62, 3.22, 116.5, 0.0481],
        [13.63, 0.8805, 18.00, 3.54, 91.0, 0.0201],
        [13.88, 0.8914, 17.09, 3.45, 98.3, 0.0010],
    ],
    // LimitSat2.
    [
        [8.80, 0.6005, 22.83, 2.32, 189.2, 0.1997],
        [8.88, 0.6146, 21.42, 2.42, 137.7, 0.1797],
        [9.73, 0.6454, 21.05, 2.28, 173.1, 0.1690],
        [9.97, 0.6546, 19.07, 2.57, 125.2, 0.1317],
        [10.73, 0.6803, 17.48, 2.67, 113.7, 0.0991],
        [10.89, 0.6915, 16.97, 3.15, 104.2, 0.0780],
        [11.46, 0.7193, 16.99, 3.13, 114.0, 0.0563],
        [12.46, 0.8080, 17.17, 3.50, 88.2, 0.0302],
        [13.43, 0.8733, 16.54, 3.42, 110.0, 0.0027],
    ],
    // LimitSat3.
    [
        [8.91, 0.6213, 23.05, 2.39, 239.5, 0.1298],
        [8.50, 0.6241, 22.26, 2.91, 192.7, 0.1121],
        [8.85, 0.6413, 22.68, 3.13, 211.3, 0.0978],
        [10.43, 0.6846, 18.88, 3.72, 181.8, 0.0890],
        [12.33, 0.7704, 15.62, 4.15, 179.7, 0.0892],
        [13.30, 0.8700, 17.55, 4.47, 158.2, 0.0781],
        [11.14, 0.6979, 13.94, 5.97, 80.9, 0.0666],
        [12.26, 0.7812, 15.64, 5.28, 90.8, 0.0312],
        [12.01, 0.7585, 15.16, 6.01, 76.9, 0.0050],
    ],
];
/// The level of the six types that do not saturate, at the same Curves.
const MEASURED_LEVEL: [[f64; 9]; 6] = [
    [1.0295, 1.0308, 1.0351, 1.0417, 1.0444, 1.0514, 1.0549, 1.0580, 1.0628],
    [1.0345, 1.0417, 1.0444, 1.0514, 1.0549, 1.0580, 1.0628, 1.0710, 1.0723],
    [1.0373, 1.0401, 1.0447, 1.0497, 1.0511, 1.0642, 1.0771, 1.0881, 1.1027],
    [1.0549, 1.0580, 1.0628, 1.0710, 1.0723, 1.0800, 1.0813, 1.0873, 1.0913],
    [1.0549, 1.0580, 1.0628, 1.0710, 1.0723, 1.0800, 1.0813, 1.0873, 1.0913],
    [1.0549, 1.0580, 1.0628, 1.0710, 1.0723, 1.0800, 1.0813, 1.0873, 1.0913],
];
/// Where the others saturate: the middle's drive (level over ceiling) and ceiling, the sides', and the floor under both
/// ceilings.
#[rustfmt::skip]
const SATURATION: [[[f64; 5]; 9]; 6] = [
    // CompSat1.
    [
        [1.042, 0.9539, 1.098, 0.9107, 0.9079],
        [1.723, 0.6109, 1.845, 0.5733, 0.5746],
        [2.814, 0.3956, 3.067, 0.3664, 0.3657],
        [3.844, 0.3004, 4.233, 0.2749, 0.2755],
        [5.245, 0.2283, 5.843, 0.2072, 0.2071],
        [6.806, 0.1813, 7.650, 0.1631, 0.1453],
        [8.824, 0.1441, 10.015, 0.1289, 0.1459],
        [11.743, 0.1463, 11.741, 0.1463, 0.1464],
        [12.687, 0.1469, 14.597, 0.1468, 0.1460],
    ],
    // CompSat2.
    [
        [6.819, 0.1850, 8.911, 0.1485, 0.1485],
        [7.859, 0.1588, 10.086, 0.1449, 0.1449],
        [9.058, 0.1365, 11.423, 0.1413, 0.1413],
        [10.454, 0.1379, 12.953, 0.1377, 0.1378],
        [12.071, 0.1344, 14.687, 0.1344, 0.1344],
        [14.742, 0.1314, 16.761, 0.1313, 0.1313],
        [15.679, 0.1284, 18.463, 0.1283, 0.1284],
        [19.244, 0.1247, 21.811, 0.1246, 0.1246],
        [22.029, 0.1206, 24.872, 0.1210, 0.1210],
    ],
    // CompSat3.
    [
        [15.875, 0.0946, 19.078, 0.0946, 0.1045],
        [19.335, 0.0886, 23.461, 0.0886, 0.0979],
        [22.746, 0.0830, 27.865, 0.0830, 0.0919],
        [28.029, 0.0777, 34.327, 0.0777, 0.0857],
        [33.350, 0.0729, 40.835, 0.0729, 0.0800],
        [39.312, 0.0683, 45.818, 0.0683, 0.0755],
        [44.767, 0.0634, 49.665, 0.0634, 0.0712],
        [57.818, 0.0581, 53.835, 0.0581, 0.0642],
        [74.674, 0.0528, 58.355, 0.0528, 0.0580],
    ],
    // LimitSat1.
    [
        [1.043, 0.9537, 1.098, 0.9080, 0.9109],
        [1.785, 0.6085, 1.878, 0.5815, 0.5789],
        [2.815, 0.4182, 3.066, 0.3870, 0.3874],
        [3.912, 0.3041, 4.309, 0.2787, 0.2787],
        [5.246, 0.2281, 5.842, 0.2071, 0.1905],
        [6.924, 0.1786, 7.919, 0.1581, 0.1455],
        [8.827, 0.1441, 10.015, 0.1295, 0.1459],
        [10.767, 0.1463, 12.303, 0.1463, 0.1464],
        [12.688, 0.1469, 14.598, 0.1468, 0.1466],
    ],
    // LimitSat2.
    [
        [6.821, 0.1850, 8.911, 0.1484, 0.1485],
        [8.137, 0.1541, 10.264, 0.1450, 0.1449],
        [9.060, 0.1361, 11.425, 0.1412, 0.1413],
        [10.454, 0.1379, 12.952, 0.1378, 0.1378],
        [12.072, 0.1344, 14.687, 0.1344, 0.1344],
        [13.997, 0.1314, 16.761, 0.1313, 0.1313],
        [15.679, 0.1284, 18.463, 0.1283, 0.1284],
        [18.590, 0.1247, 21.438, 0.1245, 0.1246],
        [22.030, 0.1206, 24.871, 0.1210, 0.1210],
    ],
    // LimitSat3.
    [
        [15.875, 0.0946, 19.078, 0.0946, 0.1045],
        [19.335, 0.0886, 23.869, 0.0886, 0.0979],
        [22.746, 0.0830, 27.865, 0.0830, 0.0919],
        [28.029, 0.0777, 34.327, 0.0777, 0.0857],
        [33.350, 0.0729, 40.835, 0.0729, 0.0800],
        [39.312, 0.0683, 45.818, 0.0683, 0.0755],
        [44.767, 0.0634, 49.665, 0.0634, 0.0712],
        [57.818, 0.0581, 53.835, 0.0581, 0.0642],
        [74.674, 0.0528, 58.355, 0.0528, 0.0580],
    ],
];
/// The most drive there is.
const MOST_DRIVE: f64 = 48.0;

/// The two all-passes of each channel in the measured Expander's steps: delay (samples at 44.1 kHz) and coefficient.
#[rustfmt::skip]
const EXPANDER: [[[(usize, f64); 2]; 2]; 10] = [
    [[(5, 0.4397), (37, 0.2785)], [(13, 0.2055), (29, 0.5124)]],
    [[(7, 0.5085), (37, 0.3265)], [(13, 0.2625), (31, 0.5724)]],
    [[(11, 0.5527), (37, 0.3605)], [(17, 0.2937), (31, 0.6194)]],
    [[(13, 0.5714), (47, 0.3806)], [(23, 0.3275), (37, 0.6257)]],
    [[(17, 0.6236), (53, 0.4325)], [(29, 0.3954), (41, 0.6605)]],
    [[(31, 0.6556), (53, 0.4566)], [(37, 0.4186), (47, 0.6936)]],
    [[(31, 0.6986), (59, 0.4926)], [(37, 0.4538), (53, 0.7378)]],
    [[(37, 0.7275), (71, 0.5197)], [(41, 0.4746), (67, 0.7728)]],
    [[(37, 0.7585), (73, 0.5397)], [(43, 0.4986), (67, 0.7998)]],
    [[(41, 0.7826), (73, 0.5718)], [(47, 0.5316), (67, 0.8228)]],
];
/// Longer than any of the all-passes, at 44.1 kHz.
const LONGEST: f64 = 80.0;

/// The measured output against the input after its high-pass.
const OUTPUT: f64 = 0.99546;
/// The high-pass the last four EQ Positions put on the sides.
const SIDE_HIGH_PASS_HZ: f64 = 71.82;
/// Under this Q an EQ band is a shelf.
const LEAST_Q: f64 = 0.1;
/// The lowest level, which is off.
const OFF_DB: f64 = -62.25;

fn mixed(a: f64, b: f64, x: f64) -> f64 {
    a + x * (b - a)
}

fn measured(kind: usize, curve: f64) -> Law {
    let laws = &MEASURED_LAWS[kind - 1];
    let i = ((curve / CURVE_STEP) as usize).min(7);
    let x = curve / CURVE_STEP - i as f64;
    let [threshold, slope, knee, attack, release, dry]: [f64; 6] = core::array::from_fn(|k| mixed(laws[i][k], laws[i + 1][k], x));
    let (gain, ceiling) = if let Some(level) = MEASURED_LEVEL.get(kind - 1) {
        ([mixed(level[i], level[i + 1], x); 2], [0.0; 2])
    } else {
        let rows = &SATURATION[kind - 7];
        // Straight in decibels.
        let [d0, c0, d1, c1, floor]: [f64; 5] = core::array::from_fn(|k| rows[i][k] * math::powf(rows[i + 1][k] / rows[i][k], x));
        let ceiling = [c0.max(floor), c1.max(floor)];
        ([d0.min(MOST_DRIVE) * ceiling[0], d1.min(MOST_DRIVE) * ceiling[1]], ceiling)
    };
    law([threshold, slope, knee, attack, release], dry, gain, ceiling)
}

/// The neutral characters: slope, knee, attack, release, and the ceiling of those that saturate.
#[rustfmt::skip]
const NEUTRAL: [[f64; 5]; 12] = [
    [0.50, 18.0, 20.0, 250.0, 0.0], [0.60, 24.0, 35.0, 400.0, 0.0], [0.65, 12.0, 40.0, 200.0, 0.0],
    [0.65, 18.0, 6.0, 60.0, 0.0], [0.80, 6.0, 8.0, 120.0, 0.0], [0.95, 3.0, 1.0, 120.0, 0.0],
    [0.50, 18.0, 20.0, 250.0, 0.5], [0.50, 18.0, 20.0, 250.0, 0.3], [0.50, 18.0, 20.0, 250.0, 0.18],
    [0.90, 6.0, 2.0, 120.0, 0.5], [0.90, 6.0, 2.0, 120.0, 0.3], [0.90, 6.0, 2.0, 120.0, 0.18],
];
fn neutral(kind: usize, curve: f64) -> Law {
    let [slope, knee, attack, release, ceiling] = NEUTRAL[kind - 1];
    // Curve goes from half the character's slope and half dry to all of it.
    let x = curve / 100.0;
    law([0.0, slope * mixed(0.5, 1.0, x), knee, attack, release], 0.4 * (1.0 - x), [1.0; 2], [ceiling; 2])
}

/// One of the two parts: its EQ in front of the compressor and behind it, and the compressor.
struct Part {
    pre: Cascade<4>,
    post: Cascade<4>,
    follower: Follower,
    steps: Steps,
    level: Ramp,
    threshold: Ramp,
    slope: Ramp,
    knee: Ramp,
    dry: Ramp,
    wet: Ramp,
    gain: Ramp,
    /// One over the ceiling, 0 for none.
    bend: Ramp,
}
impl Part {
    fn new(rate: f64) -> Self {
        Part {
            pre: Cascade::new(rate),
            post: Cascade::new(rate),
            follower: Follower::NEW,
            steps: Steps::default(),
            level: Ramp::default(),
            threshold: Ramp::default(),
            slope: Ramp::default(),
            knee: Ramp::default(),
            dry: Ramp::default(),
            wet: Ramp::default(),
            gain: Ramp::default(),
            bend: Ramp::default(),
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.pre.step();
        self.post.step();
        let x = self.pre.run(0, x);
        let over = self.follower.next(x.abs() * INSERTION_LEVEL, &self.steps) - self.threshold.next();
        let reduction = self.slope.next() * over_knee(over, self.knee.next());
        let wet = self.wet.next() * if reduction == 0.0 { 1.0 } else { gain_of(-reduction) };
        let y = self.gain.next() * (self.dry.next() + wet) * x;
        let bend = self.bend.next();
        let y = if bend > 1e-3 { math::tanh(y * bend) / bend } else { y };
        // The compressor does not hear the level.
        self.level.next() * self.post.run(0, y)
    }
}

/// Both mid/side compressors; [`OscairnMidSide`] and [`YamahaMsEqCompressor`] are its tunings.
pub struct MidSide<const MEASURED: bool> {
    rate: f64,
    input_pole: f64,
    input: [Blocker; 2],
    parts: [Part; 2],
    /// The balance's gains.
    shares: [Ramp; 2],
    /// The Expander's step that runs and the one asked for.
    expander: [usize; 2],
    /// How much of it is heard: it fades out and in again around a change.
    expanded: Ramp,
    leaving: bool,
    at: usize,
    /// The output's peak, falling slowly: the EQ can ring.
    ringing: f64,
    fall: f64,
    last: [f32; params::COUNT],
}
/// The neutral mid/side compressor.
pub type OscairnMidSide = MidSide<false>;
/// The measured model of the instrument's mid/side EQ compressor.
pub type YamahaMsEqCompressor = MidSide<true>;

fn line_length(rate: f64) -> usize {
    ((LONGEST * rate / DESIGN_RATE) as usize + 1).next_power_of_two()
}

impl<const MEASURED: bool> MidSide<MEASURED> {
    fn band(&self, hz: f64, db: f64, q: f64, high: bool) -> Section {
        let db = db.clamp(-24.0, 24.0);
        if db == 0.0 {
            UNITY
        } else if q >= LEAST_Q {
            // As wide as Q says where 3 dB of the gain are left, whatever the gain.
            bell(hz, q * math::powf(10.0, db.abs() / 40.0), db, self.rate)
        } else {
            shelf(half_gain_hz(hz, db, high), core::f64::consts::FRAC_1_SQRT_2, db, high, self.rate)
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS], now: bool) {
        if self.last[..] == p[..params::COUNT] {
            return;
        }
        self.last.copy_from_slice(&p[..params::COUNT]);
        let v = |i: usize| p[i] as f64;
        let n = ramp_samples(self.rate);
        let angle = (v(params::BALANCE).clamp(-100.0, 100.0) + 100.0) / 400.0 * PI;
        self.shares[0].to(core::f64::consts::SQRT_2 * math::cos(angle), n, now);
        self.shares[1].to(core::f64::consts::SQRT_2 * math::sin(angle), n, now);
        self.expander[1] = v(params::EXPANDER).clamp(0.0, 10.0) as usize;
        let position = v(params::EQ_POSITION).clamp(0.0, 7.0) as usize;
        let kind = v(params::COMP_TYPE).clamp(0.0, 12.0) as usize;
        for side in 0..2 {
            let e = |i: usize| v(params::EQ + 6 * side + i);
            let low = self.band(e(0), e(1), e(2), false);
            let high = self.band(e(3), e(4), e(5), true);
            let [first, second] = if side == 1 && position >= 4 {
                [high_pass1(SIDE_HIGH_PASS_HZ, self.rate), second_order(SIDE_HIGH_PASS_HZ, 1.0, true, self.rate)]
            } else {
                [UNITY; 2]
            };
            let post = position >> (1 - side) & 1 == 1;
            let flat = [UNITY, UNITY, first, second];
            let part = &mut self.parts[side];
            part.pre.set(if post { flat } else { [low, high, first, second] }, false, now);
            part.post.set(if post { [low, high, UNITY, UNITY] } else { [UNITY; 4] }, false, now);

            let c = |i: usize| v(params::COMP + 3 * side + i);
            let curve = c(1).clamp(0.0, 100.0);
            let law = match (kind, MEASURED) {
                (0, _) => IDLE,
                (_, true) => measured(kind, curve),
                (_, false) => neutral(kind, curve),
            };
            let level = v(params::MID_GAIN + side);
            part.level.to(if level <= OFF_DB { 0.0 } else { gain_of(level) }, n, now);
            part.steps = Steps::new(law.attack_ms, law.release_ms, self.rate);
            part.threshold.to(c(0) + law.threshold_db, n, now);
            part.slope.to(law.slope, n, now);
            part.knee.to(law.knee_db, n, now);
            part.dry.to(law.dry, n, now);
            part.wet.to((1.0 - law.dry) * if kind == 0 { 1.0 } else { gain_of(c(2)) }, n, now);
            part.gain.to(law.gain[side], n, now);
            let ceiling = law.ceiling[side];
            part.bend.to(if ceiling > 0.0 { INSERTION_LEVEL / ceiling } else { 0.0 }, n, now);
        }
        if now {
            self.expander[0] = self.expander[1];
            self.expanded.to((self.expander[0] > 0) as u8 as f64, 1, true);
        }
    }

    /// The Expander: two all-passes in each channel.
    #[inline]
    fn expand(&mut self, x: [f64; 2], memory: &mut [f32]) -> [f64; 2] {
        let length = line_length(self.rate);
        let steps = &EXPANDER[self.expander[0] - 1];
        let mut y = x;
        for (ch, y) in y.iter_mut().enumerate() {
            for (k, &(delay, g)) in steps[ch].iter().enumerate() {
                let line = &mut memory[(2 * ch + k) * length..][..length];
                let delay = math::lround(delay as f64 * self.rate / DESIGN_RATE) as usize;
                let held = line[(self.at + length - delay) & (length - 1)] as f64;
                let v = *y + g * held;
                line[self.at] = v as f32;
                *y = held - g * v;
            }
        }
        self.at = (self.at + 1) & (length - 1);
        y
    }
}

impl<const MEASURED: bool> Kernel for MidSide<MEASURED> {
    const PARAMS: usize = params::COUNT;

    fn memory(rate: f64) -> usize {
        4 * line_length(rate)
    }

    fn new(rate: f64) -> Self {
        MidSide {
            rate,
            input_pole: Blocker::pole(INPUT_K, rate),
            input: Default::default(),
            parts: [Part::new(rate), Part::new(rate)],
            shares: Default::default(),
            expander: [0; 2],
            expanded: Ramp::default(),
            leaving: false,
            at: 0,
            ringing: 0.0,
            fall: ringing_fall(rate),
            last: [f32::NAN; params::COUNT],
        }
    }

    fn initialize(&mut self, p: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        *self = Self::new(self.rate);
        memory.fill(0.0);
        self.update(p, true);
    }

    fn process(&mut self, p: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(p, false);
        if self.expander[0] != self.expander[1] {
            let n = ramp_samples(self.rate);
            if self.expanded.v > 0.0 && !self.leaving {
                self.leaving = true;
                self.expanded.to(0.0, n, false);
            } else if self.expanded.v < 1e-9 {
                self.leaving = false;
                self.expander[0] = self.expander[1];
                memory.fill(0.0);
                self.expanded.to((self.expander[0] > 0) as u8 as f64, n, false);
            }
        }
        let mut peak = 0.0f64;
        for i in 0..BLOCK {
            let mut x = [left[i] as f64, right[i] as f64];
            if MEASURED {
                x = [self.input[0].run(x[0], self.input_pole), self.input[1].run(x[1], self.input_pole)];
            }
            let expanded = self.expanded.next();
            if self.expander[0] > 0 {
                let y = self.expand(x, memory);
                x = [mixed(x[0], y[0], expanded), mixed(x[1], y[1], expanded)];
            }
            let mid = self.shares[0].next() * self.parts[0].run(0.5 * (x[0] + x[1]));
            let side = self.shares[1].next() * self.parts[1].run(0.5 * (x[0] - x[1]));
            let output = if MEASURED { OUTPUT } else { 1.0 };
            left[i] = (output * (mid + side)) as f32;
            right[i] = (output * (mid - side)) as f32;
            peak = peak.max(mid.abs() + side.abs());
        }
        self.ringing = peak.max(self.ringing * self.fall);
    }

    fn at_rest(&self) -> bool {
        self.ringing < 1e-6 && self.parts.iter().all(|p| p.follower.at_rest())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_comp::testing::*;

    fn parameters(set: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
        let mut p = [0.0; MAX_PARAMS];
        for part in 0..2 {
            p[params::COMP + 3 * part + 1] = 50.0;
            for band in 0..2 {
                p[params::EQ + 6 * part + 3 * band] = [100.0, 5000.0][band];
            }
        }
        for &(i, v) in set {
            p[i] = v;
        }
        p
    }

    #[test]
    fn balance_and_levels_act_on_the_middle_and_the_sides() {
        for rate in RATES {
            let at = |side: bool, p: [f32; MAX_PARAMS]| {
                [sine::<OscairnMidSide>(rate, 1000.0, 0.1, 1.0, side, |_| p).0, sine::<YamahaMsEqCompressor>(rate, 1000.0, 0.1, 1.0, side, |_| p).0]
            };
            for (p, mid, side) in [
                (parameters(&[]), 0.0, 0.0),
                (parameters(&[(params::MID_GAIN, -6.0)]), -6.0, 0.0),
                (parameters(&[(params::SIDE_GAIN, 6.0)]), 0.0, 6.0),
                (parameters(&[(params::BALANCE, -100.0)]), 3.01, -200.0),
                (parameters(&[(params::BALANCE, 100.0)]), -200.0, 3.01),
            ] {
                for (got, want) in at(false, p).into_iter().zip([mid; 2]).chain(at(true, p).into_iter().zip([side; 2])) {
                    assert!((got - want).abs() < 0.1 || got < -100.0 && want < -100.0, "{got} not {want}");
                }
            }
        }
    }

    #[test]
    fn every_character_reduces_loud_sound() {
        for kind in 1..=12 {
            for curve in [0.0, 30.0, 82.0, 100.0] {
                let p = parameters(&[(params::COMP_TYPE, kind as f32), (params::COMP, -40.0), (params::COMP + 1, curve)]);
                for gain in [gain::<OscairnMidSide>, gain::<YamahaMsEqCompressor>] {
                    let [quiet, loud] = [gain(44100.0, 1e-4, p), gain(44100.0, 0.5, p)];
                    assert!(quiet > -0.2 && quiet < 10.5 && loud < quiet - 2.0, "{kind} at {curve}: {quiet} {loud}");
                }
            }
        }
    }

    #[test]
    fn the_bands_sit_before_or_behind_each_compressor() {
        // A boost in front is compressed, one behind is not.
        let at = |position: f32| {
            let set = [
                (params::EQ_POSITION, position),
                (params::COMP_TYPE, 6.0),
                (params::COMP, -40.0),
                (params::EQ, 1000.0),
                (params::EQ + 1, 12.0),
                (params::EQ + 2, 1.0),
            ];
            [gain::<OscairnMidSide>(44100.0, 0.3, parameters(&set)), gain::<YamahaMsEqCompressor>(44100.0, 0.3, parameters(&set))]
        };
        for (before, behind) in at(0.0).into_iter().zip(at(2.0)) {
            assert!(behind > before + 2.0, "{before} {behind}");
        }
        assert_eq!(at(0.0), at(1.0));
    }

    #[test]
    fn the_expander_gives_a_mono_sound_sides_and_changes_without_clicks() {
        for step in 1..=10 {
            // Without the middle only what the Expander made is left.
            let p = parameters(&[(params::BALANCE, 100.0), (params::EXPANDER, step as f32)]);
            assert!(gain::<YamahaMsEqCompressor>(48000.0, 0.1, p) > -40.0);
        }
        let p = parameters(&[]);
        assert!(steps::<YamahaMsEqCompressor>(p, params::EXPANDER, 0.0, 10.0) < 0.01);
    }

    #[test]
    fn extremes_stay_finite_and_come_to_rest() {
        let narrow =
            [(params::EQ, 40.0), (params::EQ + 1, 20.0), (params::EQ + 2, 10.0), (params::EQ + 6, 40.0), (params::EQ + 7, 20.0), (params::EQ + 8, 10.0)];
        let mut all = [parameters(&narrow), parameters(&narrow), parameters(&[(params::MID_GAIN, 12.0), (params::EXPANDER, 5.0)])];
        for (p, kind) in all.iter_mut().zip([0.0, 9.0, 12.0]) {
            p[params::COMP_TYPE] = kind;
            p[params::COMP] = -60.0;
            p[params::COMP + 2] = 20.0;
            p[params::EQ_POSITION] = 7.0;
        }
        settles::<OscairnMidSide>(&all, 12.0);
        settles::<YamahaMsEqCompressor>(&all, 12.0);
    }

    #[test]
    fn parameters_move_without_clicks() {
        let p = parameters(&[(params::COMP_TYPE, 9.0)]);
        for (index, a, b) in [
            (params::MID_GAIN, -62.5, 0.0),
            (params::COMP_TYPE, 1.0, 12.0),
            (params::COMP, -60.0, 0.0),
            (params::COMP + 1, 0.0, 100.0),
            (params::EQ + 1, -20.0, 0.0),
        ] {
            let s = [steps::<OscairnMidSide>(p, index, a, b), steps::<YamahaMsEqCompressor>(p, index, a, b)];
            assert!(s.iter().all(|&s| s < 0.01), "parameter {index}: {s:?}");
        }
    }
}
