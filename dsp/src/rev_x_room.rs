// SPDX-License-Identifier: AGPL-3.0-or-later
//! Yamaha REV-X Room. Per side:
//!  - the input passes a first-order HPF, a first-order low shelf (corner 800 Hz, gain 10 x low ratio - 10 dB, held at
//!    +1 dB) and a first-order low-pass set by the high ratio, then the initial delay;
//!  - three short combs diffuse it, and diffusion only crossfades the diffused and the plain signal; an all-pass
//!    follows;
//!  - the all-passed signal, with three delayed copies of itself (the decay setting raises them), runs down one line per
//!    side, the right one starting later; each output adds taps of both lines, its own side's late ones through a comb;
//!  - a tank per side of two lines, each through a comb, colours that sum again and feeds back into itself; both ratios
//!    filter each of its rounds;
//!  - a high shelf set by the LPF ends the chain.
//!
//! Room size sets every delay, reverb time the taps' and the tank's gains; nothing is modulated. The delays and gains were read off the
//! reference's responses at every size and at 21 times, and are interpolated by time. Gains and coefficients ramp over
//! 2 ms after a change; delay times move at once.
// Measured values that happen to lie near a constant.
#![allow(clippy::approx_constant)]

use crate::comb_room::interp_n;
use crate::hall::{madd, round_f32, FirstOrder, Line, LineBuf, Ramp};
use crate::math;
use crate::{Kernel, BLOCK, MAX_PARAMS};

/// Delays by room size (samples at 44.1 kHz): the diffusers of both sides, the input all-passes, the crossing delay, the tap
/// comb, the feed taps of both sides, then the taps of left from left, right from right, left from right, right from left.
#[rustfmt::skip]
const SIZES: [[u16; 40]; 32] = [
    [7, 44, 74, 10, 38, 62, 127, 119, 184, 272, 372, 839, 1581, 560, 1531, 2629, 303, 591, 643, 1039, 1335, 1736, 359, 736, 747, 1107, 1420, 1771, 204, 560, 844, 1192, 1551, 1860, 183, 448, 763, 1068, 1528, 1819],
    [8, 57, 94, 12, 49, 79, 164, 152, 212, 346, 411, 967, 1849, 621, 1700, 2825, 388, 757, 826, 1335, 1714, 2226, 462, 944, 963, 1423, 1823, 2272, 262, 717, 1080, 1528, 1989, 2383, 234, 572, 976, 1368, 1958, 2331],
    [10, 70, 115, 15, 60, 96, 200, 183, 240, 419, 449, 1095, 2118, 683, 1868, 3021, 471, 922, 1009, 1632, 2092, 2716, 564, 1151, 1177, 1737, 2226, 2773, 321, 875, 1318, 1864, 2428, 2906, 284, 698, 1189, 1670, 2387, 2841],
    [12, 83, 136, 18, 71, 113, 235, 216, 268, 493, 489, 1224, 2387, 746, 2038, 3218, 556, 1087, 1192, 1928, 2470, 3206, 665, 1360, 1393, 2052, 2628, 3274, 381, 1034, 1554, 2200, 2866, 3429, 333, 822, 1402, 1970, 2817, 3352],
    [14, 96, 156, 21, 82, 130, 272, 247, 296, 567, 527, 1350, 2654, 807, 2207, 3414, 639, 1251, 1375, 2223, 2847, 3695, 767, 1568, 1607, 2368, 3031, 3775, 440, 1192, 1791, 2536, 3303, 3951, 384, 948, 1615, 2272, 3247, 3863],
    [15, 108, 178, 23, 93, 147, 310, 280, 324, 612, 568, 1603, 3162, 867, 2447, 3867, 724, 1416, 1588, 2548, 3187, 4017, 871, 1778, 1852, 2713, 3465, 4308, 500, 1349, 2029, 2873, 3741, 4476, 436, 1072, 1830, 2570, 3677, 4373],
    [18, 122, 198, 26, 104, 163, 347, 311, 352, 656, 608, 1856, 3672, 927, 2687, 4319, 807, 1581, 1800, 2871, 3527, 4339, 975, 1988, 2096, 3060, 3900, 4839, 560, 1508, 2268, 3211, 4179, 4999, 488, 1198, 2044, 2867, 4107, 4884],
    [19, 134, 220, 29, 115, 180, 385, 343, 380, 699, 647, 2107, 4178, 987, 2926, 4769, 892, 1746, 2011, 3195, 3867, 4661, 1079, 2197, 2339, 3405, 4334, 5371, 620, 1666, 2506, 3550, 4618, 5523, 539, 1322, 2257, 3165, 4537, 5393],
    [22, 148, 240, 32, 126, 197, 423, 376, 408, 743, 687, 2358, 4686, 1047, 3166, 5221, 975, 1912, 2223, 3520, 4207, 4984, 1184, 2407, 2583, 3751, 4768, 5904, 680, 1823, 2743, 3887, 5055, 6047, 591, 1447, 2471, 3464, 4967, 5904],
    [23, 159, 261, 34, 137, 215, 458, 410, 430, 806, 728, 2494, 4975, 1109, 3438, 5676, 1061, 2080, 2420, 3827, 4663, 5681, 1281, 2612, 2810, 4077, 5183, 6419, 736, 1981, 2979, 4223, 5492, 6571, 643, 1576, 2686, 3766, 5397, 6416],
    [26, 171, 281, 37, 148, 232, 492, 444, 452, 867, 767, 2627, 5262, 1172, 3712, 6132, 1147, 2248, 2615, 4136, 5119, 6379, 1379, 2815, 3035, 4403, 5599, 6935, 792, 2140, 3216, 4559, 5927, 7096, 695, 1704, 2899, 4067, 5827, 6928],
    [27, 183, 302, 41, 159, 250, 526, 478, 473, 930, 807, 2761, 5551, 1233, 3983, 6584, 1233, 2415, 2811, 4443, 5575, 7077, 1477, 3019, 3262, 4730, 6016, 7451, 848, 2298, 3452, 4895, 6363, 7619, 747, 1831, 3113, 4369, 6257, 7440],
    [29, 194, 322, 44, 171, 269, 560, 511, 496, 991, 848, 2895, 5839, 1296, 4255, 7038, 1319, 2583, 3008, 4752, 6031, 7776, 1576, 3224, 3487, 5055, 6431, 7967, 904, 2455, 3688, 5231, 6800, 8143, 799, 1959, 3327, 4671, 6688, 7952],
    [32, 208, 345, 47, 182, 287, 591, 544, 528, 1064, 888, 3032, 6111, 1352, 4576, 7367, 1408, 2751, 3191, 5048, 6416, 8271, 1684, 3435, 3703, 5375, 6831, 8464, 964, 2612, 4219, 5567, 7239, 8663, 852, 2084, 3543, 4975, 7119, 8464],
    [33, 221, 367, 49, 194, 306, 624, 575, 560, 1136, 927, 3166, 6382, 1408, 4895, 7694, 1495, 2919, 3375, 5343, 6800, 8767, 1791, 3647, 3919, 5695, 7231, 8959, 1023, 2768, 4752, 5904, 7679, 9183, 904, 2208, 3759, 5280, 7552, 8975],
    [36, 234, 386, 52, 203, 321, 664, 608, 591, 1192, 975, 3310, 6669, 1472, 5111, 8047, 1580, 3083, 3583, 5655, 7200, 9279, 1895, 3856, 4151, 6023, 7656, 9480, 1087, 2927, 4704, 6240, 8112, 10703, 952, 2335, 3976, 5583, 7983, 9487],
    [37, 246, 404, 56, 213, 336, 703, 639, 624, 1248, 1023, 3455, 6959, 1535, 5327, 8398, 1663, 3247, 3792, 5967, 7600, 9791, 1999, 4063, 4383, 6352, 8079, 9999, 1151, 3087, 4656, 6576, 8543, 12223, 1000, 2463, 4192, 5887, 8415, 9999],
    [40, 259, 426, 58, 223, 353, 743, 672, 657, 1311, 1060, 3587, 7230, 1595, 5538, 8729, 1748, 3411, 3979, 6271, 7983, 10287, 2100, 4271, 4603, 6675, 8452, 10511, 1207, 3247, 4891, 6911, 8979, 12247, 1050, 2587, 4403, 6184, 8843, 10508],
    [41, 272, 447, 60, 234, 369, 784, 703, 688, 1375, 1095, 3718, 7501, 1655, 5750, 9061, 1831, 3576, 4167, 6576, 8367, 10784, 2200, 4480, 4824, 6999, 8823, 11023, 1263, 3408, 5127, 7247, 9415, 12271, 1099, 2712, 4615, 6479, 9271, 11016],
    [44, 284, 467, 63, 244, 386, 823, 736, 719, 1439, 1132, 3852, 7775, 1715, 5963, 9394, 1916, 3740, 4356, 6879, 8751, 11279, 2299, 4687, 5044, 7324, 9196, 11535, 1319, 3568, 5363, 7583, 9851, 12295, 1150, 2836, 4828, 6775, 9699, 11524],
    [45, 296, 489, 66, 254, 403, 863, 767, 753, 1503, 1168, 3983, 8046, 1775, 6174, 9725, 1999, 3904, 4544, 7183, 9136, 11775, 2399, 4895, 5264, 7647, 9567, 12047, 1375, 3728, 5599, 7919, 10287, 12320, 1199, 2959, 5040, 7071, 10127, 12031],
    [48, 310, 509, 68, 266, 419, 900, 799, 781, 1572, 1207, 4118, 8321, 1835, 6402, 10057, 2084, 4072, 4735, 7484, 9519, 12271, 2503, 5104, 5487, 7967, 9911, 12283, 1435, 3883, 5836, 8255, 10728, 12631, 1251, 3083, 5251, 7372, 10556, 12543],
    [49, 322, 530, 71, 277, 437, 935, 832, 808, 1640, 1248, 4256, 8599, 1895, 6630, 10389, 2167, 4240, 4928, 7783, 9903, 12767, 2608, 5311, 5711, 8288, 10255, 12519, 1495, 4039, 6072, 8591, 11167, 12943, 1304, 3207, 5463, 7671, 10983, 13055],
    [52, 336, 552, 74, 289, 453, 971, 863, 835, 1707, 1288, 4392, 8876, 1955, 6858, 10721, 2252, 4407, 5119, 8083, 10287, 13263, 2712, 5519, 5935, 8607, 10599, 12755, 1555, 4196, 6307, 8927, 11607, 13255, 1356, 3332, 5676, 7971, 11412, 13567],
    [53, 348, 572, 78, 301, 470, 1008, 896, 864, 1775, 1327, 4526, 9149, 2015, 7086, 11054, 2335, 4575, 5311, 8383, 10672, 13759, 2815, 5728, 6159, 8927, 10943, 12991, 1615, 4351, 6543, 9263, 12047, 13567, 1408, 3456, 5887, 8271, 11839, 14079],
    [56, 361, 594, 80, 311, 488, 1043, 931, 893, 1832, 1379, 4667, 9423, 2075, 7322, 11385, 2424, 4739, 5511, 8699, 11375, 14119, 2915, 5935, 6387, 9259, 11311, 13147, 1671, 4507, 6779, 9592, 12483, 14048, 1460, 3583, 6068, 8572, 12271, 14591],
    [59, 373, 615, 82, 322, 505, 1079, 967, 919, 1888, 1431, 4806, 9693, 2136, 7559, 11718, 2511, 4903, 5711, 9015, 12079, 14479, 3015, 6143, 6615, 9591, 11679, 13303, 1727, 4663, 7015, 9919, 12919, 14528, 1512, 3711, 6248, 8871, 12703, 15103],
    [61, 386, 635, 85, 333, 523, 1116, 1004, 947, 1944, 1483, 4947, 9966, 2196, 7795, 12051, 2600, 5067, 5911, 9330, 12783, 14839, 3116, 6352, 6843, 9923, 12047, 13459, 1783, 4820, 7251, 10247, 13355, 15009, 1563, 3839, 6427, 9171, 13135, 15615],
    [63, 399, 657, 88, 344, 541, 1151, 1039, 976, 2000, 1535, 5086, 10238, 2256, 8032, 12383, 2687, 5231, 6110, 9646, 13486, 15199, 3216, 6559, 7070, 10254, 12414, 13614, 1839, 4975, 7488, 10575, 13791, 15489, 1615, 3968, 6607, 9471, 13567, 16127],
    [65, 411, 676, 90, 356, 557, 1184, 1072, 1003, 2070, 1557, 5210, 10495, 2293, 8440, 13067, 2768, 5397, 6292, 9935, 13828, 15477, 3311, 6757, 7279, 10527, 12740, 14476, 1893, 5125, 7717, 10906, 14207, 16463, 1669, 4090, 6800, 9765, 13983, 16623],
    [66, 422, 695, 93, 367, 574, 1215, 1103, 1029, 2138, 1578, 5332, 10750, 2330, 8848, 13751, 2847, 5562, 6474, 10223, 14170, 15754, 3408, 6954, 7487, 10799, 13066, 15339, 1946, 5274, 7946, 11236, 14623, 17436, 1722, 4213, 6991, 10058, 14399, 17119],
    [67, 434, 714, 96, 378, 590, 1248, 1136, 1055, 2208, 1599, 5455, 11007, 2368, 9258, 14437, 2927, 5728, 6655, 10511, 14511, 16031, 3504, 7152, 7695, 11072, 13391, 16201, 1999, 5423, 8176, 11567, 15039, 18409, 1775, 4335, 7183, 10351, 14815, 17615],
];
/// The tank's delays by side and room size, which stop growing at 14: first line, its comb, second line, its comb.
#[rustfmt::skip]
const TANK: [[[u16; 4]; 15]; 2] = [
    [
        [4736, 1202, 3740, 1469], [4784, 1316, 3817, 1469], [4832, 1431, 3893, 1469], [4880, 1545, 3969, 1469], [4927, 1660, 4047, 1469],
        [4975, 1775, 4122, 1469], [5023, 1889, 4199, 1469], [5070, 2003, 4275, 1469], [5118, 2118, 4351, 1469], [5166, 2233, 4428, 1469],
        [5213, 2347, 4504, 1469], [5261, 2462, 4581, 1469], [5309, 2576, 4657, 1469], [5357, 2691, 4733, 1469], [5404, 2806, 4809, 1469],
    ],
    [
        [4813, 1202, 4009, 1483], [4855, 1316, 4065, 1483], [4899, 1431, 4123, 1483], [4941, 1545, 4180, 1483], [4984, 1660, 4237, 1483],
        [5027, 1775, 4294, 1483], [5070, 1889, 4352, 1483], [5113, 2003, 4409, 1483], [5156, 2118, 4466, 1483], [5199, 2233, 4523, 1483],
        [5242, 2347, 4581, 1483], [5285, 2462, 4638, 1483], [5328, 2576, 4695, 1483], [5371, 2691, 4752, 1483], [5414, 2806, 4809, 1469],
    ],
];
/// The reverb times the gains below were read at.
const TIME_AT: [f64; 21] = [0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.3, 1.5, 1.7, 2.0, 2.4, 2.8, 3.3, 4.1, 5.0, 6.0, 7.0, 10.0];
/// By time: level and input all-pass of each side; the taps' gains, four of each group as in `SIZES`; the tank's, per side:
/// first line direct, through its comb, that comb's loop, the second line's same three, feedback to the first and second line.
#[rustfmt::skip]
const GAINS: [[f64; 36]; 21] = [
    [
        0.4791, 0.4792, 0.0799, 0.0798,
        -0.09, 0.0699, 0.0, 0.0, -0.0701, 0.04, 0.0, 0.0, 0.08, -0.0801, 0.0, 0.0, 0.0898, -0.08, 0.05, 0.0,
        -0.0075, -0.003, -0.186, 0.5332, -0.4972, 0.3347, -7.4442, -0.3266,
        0.0082, 0.0018, -0.1869, -0.5369, 0.5079, 0.3355, -10.6183, -0.3397,
    ],
    [
        0.46, 0.4627, 0.2199, 0.1998,
        -0.2012, 0.1301, 0.02, -0.0201, -0.1199, 0.0803, 0.01, 0.0, 0.1501, -0.1102, 0.0801, 0.0, 0.25, -0.2307, 0.1306, -0.0201,
        -0.0395, -0.016, -0.1826, 0.5333, -0.4989, 0.3337, -1.4399, -0.3255,
        0.0345, 0.0075, -0.1828, -0.5389, 0.5065, 0.3342, -2.5513, -0.3386,
    ],
    [
        0.4547, 0.4609, 0.3599, 0.3198,
        -0.3, 0.1999, 0.0899, -0.06, -0.2301, 0.2001, 0.09, -0.01, 0.23, -0.2402, 0.1501, -0.03, 0.2998, -0.32, 0.2301, -0.0801,
        -0.0725, -0.0294, -0.1827, 0.532, -0.4981, 0.3339, -0.7834, -0.3265,
        0.0612, 0.0133, -0.1826, -0.5394, 0.5063, 0.3332, -1.4383, -0.3388,
    ],
    [
        0.4585, 0.4712, 0.3732, 0.3465,
        -0.3451, 0.2473, 0.1435, -0.079, -0.2921, 0.2514, 0.146, -0.0403, 0.2683, -0.2986, 0.2026, -0.0912, 0.3441, -0.3544, 0.2603, -0.1378,
        -0.1064, -0.043, -0.1814, 0.5321, -0.4983, 0.334, -0.5335, -0.3252,
        0.0887, 0.0193, -0.1835, -0.5407, 0.505, 0.3347, -0.9906, -0.3395,
    ],
    [
        0.4382, 0.4524, 0.3865, 0.3731,
        -0.397, 0.2984, 0.1989, -0.0993, -0.3514, 0.3008, 0.2009, -0.0702, 0.302, -0.3526, 0.2518, -0.1512, 0.3961, -0.3967, 0.2973, -0.1984,
        -0.1413, -0.0572, -0.1818, 0.5326, -0.4987, 0.3333, -0.4026, -0.3259,
        0.1166, 0.0254, -0.1818, -0.5402, 0.5051, 0.3338, -0.7561, -0.3392,
    ],
    [
        0.4179, 0.4334, 0.3998, 0.3998,
        -0.4333, 0.3333, 0.2498, -0.1667, -0.4001, 0.3335, 0.2167, -0.0967, 0.3167, -0.367, 0.2868, -0.1767, 0.4332, -0.4166, 0.3335, -0.2334,
        -0.1775, -0.0718, -0.1822, 0.5321, -0.4983, 0.3339, -0.3204, -0.3264,
        0.1451, 0.0316, -0.1819, -0.5396, 0.506, 0.3329, -0.6078, -0.3387,
    ],
    [
        0.4153, 0.4296, 0.3998, 0.3998,
        -0.4666, 0.3668, 0.2999, -0.2333, -0.4502, 0.367, 0.2334, -0.1233, 0.3333, -0.3836, 0.3234, -0.2034, 0.4665, -0.4334, 0.3669, -0.2668,
        -0.1814, -0.0801, -0.201, 0.5338, -0.5142, 0.34, -0.3962, -0.3295,
        0.1519, 0.0406, -0.1967, -0.5535, 0.5285, 0.3379, -0.657, -0.3408,
    ],
    [
        0.4127, 0.4259, 0.3998, 0.3998,
        -0.4999, 0.4001, 0.3498, -0.3, -0.5001, 0.4003, 0.2501, -0.15, 0.35, -0.4003, 0.3601, -0.2301, 0.4998, -0.45, 0.4002, -0.3002,
        -0.1853, -0.0888, -0.2202, 0.5351, -0.5299, 0.3466, -0.4654, -0.3329,
        0.1581, 0.0503, -0.2114, -0.5672, 0.5517, 0.343, -0.6985, -0.3424,
    ],
    [
        0.4101, 0.4221, 0.3998, 0.3998,
        -0.5416, 0.4167, 0.3748, -0.3167, -0.5085, 0.4087, 0.2834, -0.1667, 0.3666, -0.4203, 0.3684, -0.2501, 0.5332, -0.475, 0.4169, -0.3252,
        -0.1889, -0.0978, -0.2393, 0.5364, -0.5459, 0.3533, -0.5289, -0.3362,
        0.1637, 0.0607, -0.2261, -0.5807, 0.5753, 0.348, -0.7338, -0.3438,
    ],
    [
        0.4049, 0.4147, 0.3998, 0.3998,
        -0.625, 0.4503, 0.4247, -0.3501, -0.525, 0.4255, 0.3501, -0.2, 0.3998, -0.4603, 0.3852, -0.2899, 0.5998, -0.525, 0.4503, -0.3752,
        -0.1951, -0.1167, -0.2782, 0.5378, -0.5786, 0.3688, -0.6416, -0.3428,
        0.1731, 0.0832, -0.2557, -0.6061, 0.6247, 0.3576, -0.7885, -0.345,
    ],
    [
        0.3996, 0.4071, 0.3998, 0.3998,
        -0.7082, 0.4838, 0.4743, -0.3832, -0.5418, 0.4434, 0.4172, -0.2333, 0.4331, -0.5002, 0.4015, -0.3304, 0.6665, -0.5751, 0.4838, -0.4257,
        -0.2007, -0.137, -0.3156, 0.5395, -0.6112, 0.3806, -0.736, -0.3482,
        0.1804, 0.108, -0.2851, -0.6322, 0.6746, 0.3678, -0.8311, -0.3478,
    ],
    [
        0.3943, 0.3996, 0.3999, 0.3998,
        -0.7527, 0.5032, 0.5031, -0.4092, -0.5543, 0.4571, 0.4596, -0.2576, 0.455, -0.5277, 0.4167, -0.3641, 0.7056, -0.6089, 0.5018, -0.4586,
        -0.2051, -0.1583, -0.3537, 0.5401, -0.6448, 0.394, -0.818, -0.3538,
        0.1854, 0.1345, -0.3146, -0.657, 0.7269, 0.3776, -0.8631, -0.3493,
    ],
    [
        0.3863, 0.3874, 0.3999, 0.3997,
        -0.7623, 0.5132, 0.5163, -0.4375, -0.5655, 0.4702, 0.4864, -0.281, 0.4708, -0.5512, 0.4387, -0.4047, 0.7225, -0.634, 0.5046, -0.4806,
        -0.2096, -0.1923, -0.4112, 0.5394, -0.696, 0.4138, -0.9226, -0.3622,
        0.1907, 0.1784, -0.3582, -0.694, 0.806, 0.3926, -0.8906, -0.3512,
    ],
    [
        0.3821, 0.3808, 0.3999, 0.3998,
        -0.7751, 0.525, 0.5329, -0.4759, -0.5827, 0.4889, 0.5202, -0.3129, 0.4917, -0.5816, 0.4665, -0.4592, 0.7463, -0.6729, 0.5093, -0.5111,
        -0.2142, -0.2059, -0.4207, 0.5751, -0.7412, 0.4129, -0.9215, -0.375,
        0.2099, 0.2011, -0.3787, -0.7023, 0.8178, 0.3935, -0.8814, -0.3634,
    ],
    [
        0.3773, 0.3712, 0.3999, 0.3998,
        -0.785, 0.5351, 0.5502, -0.5142, -0.6001, 0.5026, 0.5546, -0.3412, 0.515, -0.6134, 0.4957, -0.5161, 0.7737, -0.7074, 0.5102, -0.5423,
        -0.2185, -0.2201, -0.4304, 0.6107, -0.7875, 0.4132, -0.9195, -0.3864,
        0.2323, 0.2275, -0.3974, -0.7147, 0.832, 0.393, -0.8597, -0.3756,
    ],
    [
        0.3712, 0.3591, 0.3999, 0.3998,
        -0.7998, 0.5495, 0.5703, -0.5606, -0.6191, 0.5252, 0.6001, -0.3799, 0.5402, -0.6504, 0.5297, -0.5812, 0.8012, -0.7491, 0.5174, -0.5796,
        -0.2212, -0.2363, -0.4428, 0.6608, -0.8518, 0.4126, -0.9253, -0.3985,
        0.2516, 0.2541, -0.4213, -0.7391, 0.8597, 0.3927, -0.8699, -0.3902,
    ],
    [
        0.3619, 0.3425, 0.3996, 0.3997,
        -0.8189, 0.5649, 0.5968, -0.5895, -0.652, 0.5594, 0.6457, -0.4204, 0.6, -0.6889, 0.5533, -0.6261, 0.8387, -0.7809, 0.5202, -0.6181,
        -0.2372, -0.2741, -0.4597, 0.7181, -0.929, 0.4141, -0.8845, -0.4132,
        0.301, 0.3163, -0.4552, -0.7541, 0.878, 0.3928, -0.8082, -0.41,
    ],
    [
        0.3429, 0.3326, 0.3993, 0.3997,
        -0.8495, 0.587, 0.6306, -0.6285, -0.6854, 0.6025, 0.7102, -0.4662, 0.6737, -0.7306, 0.5778, -0.6817, 0.8764, -0.8126, 0.5224, -0.6708,
        -0.2669, -0.3202, -0.4689, 0.7404, -0.9541, 0.4118, -0.8718, -0.4229,
        0.3121, 0.3396, -0.4648, -0.7686, 0.8945, 0.3921, -0.8215, -0.4169,
    ],
    [
        0.3082, 0.3073, 0.3996, 0.3996,
        -0.9106, 0.587, 0.7048, -0.6807, -0.7154, 0.6075, 0.7206, -0.4806, 0.7301, -0.7457, 0.5888, -0.7118, 0.9351, -0.8314, 0.5539, -0.7228,
        -0.369, -0.468, -0.4792, 0.7269, -0.9386, 0.429, -0.6811, -0.4353,
        0.3797, 0.4488, -0.4822, -0.7685, 0.8942, 0.3934, -0.6672, -0.4212,
    ],
    [
        0.2699, 0.2765, 0.3999, 0.3996,
        -0.9849, 0.5919, 0.7882, -0.7456, -0.7424, 0.6162, 0.7446, -0.4941, 0.7987, -0.758, 0.604, -0.7474, 0.9876, -0.844, 0.5838, -0.787,
        -0.4371, -0.6231, -0.498, 0.733, -0.9421, 0.472, -0.613, -0.451,
        0.4297, 0.5708, -0.5039, -0.7966, 0.9264, 0.3928, -0.6107, -0.4342,
    ],
    [
        0.2689, 0.2754, 0.3999, 0.3996,
        -0.9988, 0.5935, 0.803, -0.7568, -0.748, 0.6173, 0.7478, -0.4969, 0.8109, -0.76, 0.6068, -0.7527, 0.9986, -0.8463, 0.5898, -0.7984,
        -0.435, -0.6341, -0.5014, 0.7339, -0.9431, 0.4829, -0.6227, -0.454,
        0.4316, 0.5772, -0.5046, -0.8022, 0.933, 0.3928, -0.6303, -0.4381,
    ],
];

/// Output level against the gains above.
const LEVEL: f64 = 1.2435;
/// High Ratio 0.1..1.0.
const HIGH_HZ: [f64; 10] = [1000.0, 1402.0, 1803.0, 2201.0, 2806.0, 3208.0, 3611.0, 4013.0, 10088.0, 20000.0];
/// The first copy of the feed by Decay.
const COPY_AT: [f64; 7] = [0.0, 7.0, 16.0, 26.0, 41.0, 55.0, 63.0];
const COPY: [f64; 7] = [0.45, 0.5032, 0.5718, 0.648, 0.7622, 0.869, 0.93];
/// The part of the highs the LPF leaves.
const LPF_FLOOR: f64 = 0.404;
const MAX_INITIAL_S: f64 = 0.2;
/// The taps every room has: gains of the first two on the own side and, by side, on the other.
const OWN_TAPS: [f64; 2] = [-1.0, 0.75];
const CROSS_TAPS: [[f64; 2]; 2] = [[-1.0, 0.75], [-1.0, 0.7]];

/// The parameters, in order.
pub mod params {
    pub const TIME: usize = 0;
    pub const DIFFUSION: usize = 1;
    pub const INITIAL_DELAY: usize = 2;
    pub const HPF: usize = 3;
    pub const LPF: usize = 4;
    pub const SIZE: usize = 5;
    pub const HIGH_RATIO: usize = 6;
    pub const LOW_RATIO: usize = 7;
    pub const DECAY: usize = 8;
    pub const COUNT: usize = 9;
}

/// One side's delays (samples at 44.1 kHz) as the tables give them.
struct Delays {
    diffuse: [f64; 3],
    pass: f64,
    copies: [f64; 3],
    /// Taps of the own line, taps of the other side's; the crossing delay is in neither.
    own: [f64; 6],
    cross: [f64; 6],
    comb: f64,
    tank: [f64; 4],
}
fn delays(size: usize, s: usize) -> Delays {
    let t = &SIZES[size];
    let v = |i: usize| t[i] as f64;
    Delays {
        diffuse: core::array::from_fn(|k| v(3 * s + k)),
        pass: v(6 + s),
        copies: core::array::from_fn(|k| v(10 + 3 * s + k)),
        own: core::array::from_fn(|k| v(16 + 6 * s + k)),
        cross: core::array::from_fn(|k| v(28 + 6 * s + k)),
        comb: v(9),
        tank: TANK[s][size.min(14)].map(|v| v as f64),
    }
}
/// The part of a sample the crossing delay has over the table, by size; it shows once Decay lengthens the delay.
#[rustfmt::skip]
const CROSSING_PART: [f64; 32] = [
    0.65, 0.65, 0.2, 0.65, 0.2, 0.65, 0.2, 0.65, 0.2, 0.65, 0.65, 0.2, 0.65, 0.2, 0.65, 0.65,
    0.2, 0.2, 0.65, 0.9, 0.2, 0.2, 0.2, 0.65, 0.2, 0.2, 0.65, 0.65, 0.2, 0.2, 0.2, 0.2,
];
fn crossing(size: usize, decay: f64) -> f64 {
    math::floor(SIZES[size][8] as f64 + CROSSING_PART[size] + (16.0167 * (decay - 33.0)).max(0.0))
}

/// A side's lines, in the memory's order: input, diffusers, input all-pass, feed, tap line, tap comb, tank.
const LINES: usize = 12;
const INPUT: usize = 0;
const DIFFUSE: usize = 1;
const PASS: usize = 4;
const FEED: usize = 5;
const TAPS: usize = 6;
const COMB: usize = 7;
const TANK_LINES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    time: f64,
    diffusion: f64,
    initial_delay_ms: f64,
    hpf: f64,
    lpf: f64,
    size: usize,
    high: usize,
    low_ratio: f64,
    decay: f64,
}

#[derive(Clone, Copy, Default)]
struct Side {
    lines: [Line; LINES],
    d_input: usize,
    d_diffuse: [usize; 3],
    d_pass: usize,
    d_copies: [usize; 3],
    /// By the side the taps are on, this one first.
    d_taps: [[usize; 6]; 2],
    d_cross: usize,
    d_comb: usize,
    d_tank: [usize; 4],
    level: Ramp,
    pass: Ramp,
    taps: [[Ramp; 4]; 2],
    tank: [Ramp; 8],
    hp: FirstOrder,
    low: FirstOrder,
    high: FirstOrder,
    tank_low: FirstOrder,
    tank_high: FirstOrder,
    out: FirstOrder,
}

pub struct RevXRoom {
    rate: f64,
    fade_len: i32,
    ramping: i32,
    side: [Side; 2],
    diffusion: Ramp,
    copies: [Ramp; 3],
    last: Option<Settings>,
    quiet: f64,
}

fn capacities(rate: f64) -> [[usize; LINES]; 2] {
    let mut c = [[0.0f64; LINES]; 2];
    for size in 0..SIZES.len() {
        for s in 0..2 {
            let d = delays(size, s);
            let mut put = |i: usize, v: f64| c[s][i] = c[s][i].max(v);
            for k in 0..3 {
                put(DIFFUSE + k, d.diffuse[k]);
            }
            put(PASS, d.pass);
            put(FEED, d.copies[2]);
            // both sides read both lines, so they are as long as each other
            put(
                TAPS,
                [d.own[5], d.cross[5], delays(size, 1 - s).own[5], delays(size, 1 - s).cross[5]].iter().fold(0.0, |m: f64, &v| m.max(v)) + crossing(size, 63.0),
            );
            put(COMB, d.comb);
            for k in 0..4 {
                put(TANK_LINES + k, d.tank[k]);
            }
        }
    }
    c.map(|q| {
        let mut q = q;
        q[INPUT] = MAX_INITIAL_S * 44100.0;
        q.map(|v| math::ceil(v / 44100.0 * rate) as usize + 2)
    })
}

impl RevXRoom {
    fn set(&mut self, q: &Settings) {
        let now = self.last.is_none();
        self.last = Some(*q);
        let n = self.fade_len;
        self.ramping = if now { 0 } else { n };
        let rate = self.rate;
        // delays keep their 44.1 kHz length in seconds at other rates
        let at = |v: f64, line: &Line| math::lround(v / 44100.0 * rate).clamp(1, line.cap() as i64) as usize;
        let mut row = 0;
        while row + 2 < TIME_AT.len() && q.time > TIME_AT[row + 1] {
            row += 1;
        }
        let part = ((q.time - TIME_AT[row]) / (TIME_AT[row + 1] - TIME_AT[row])).clamp(0.0, 1.0);
        let g = |i: usize| madd(part, GAINS[row + 1][i] - GAINS[row][i], GAINS[row][i]);
        let low_db = (10.0 * q.low_ratio - 10.0).min(1.0);
        let low_hz = 800.0 * math::powf(10.0, low_db.abs() / 40.0);
        let high_hz = HIGH_HZ[q.high];
        let cross = crossing(q.size, q.decay);
        for s in 0..2 {
            let d = delays(q.size, s);
            let side = &mut self.side[s];
            let line = &side.lines;
            // pushed before it is read
            side.d_input = at(math::floor(q.initial_delay_ms * 44.1 + 1e-6), &line[INPUT]) + 1;
            for k in 0..3 {
                side.d_diffuse[k] = at(d.diffuse[k], &line[DIFFUSE + k]);
                side.d_copies[k] = at(d.copies[k], &line[FEED]);
            }
            side.d_pass = at(d.pass, &line[PASS]);
            // both outputs hear the right side's line the crossing delay late
            let (own, other) = if s == 1 { (cross, 0.0) } else { (0.0, cross) };
            for k in 0..6 {
                side.d_taps[0][k] = at(d.own[k] + own, &line[TAPS]) + 1;
                side.d_taps[1][k] = at(d.cross[k] + other, &line[TAPS]) + 1;
            }
            side.d_cross = if s == 1 { at(cross, &line[TAPS]) + 1 } else { 1 };
            side.d_comb = at(d.comb, &line[COMB]);
            for k in 0..4 {
                side.d_tank[k] = at(d.tank[k], &line[TANK_LINES + k]);
                side.taps[0][k].to(g(4 + 4 * s + k), n, now);
                side.taps[1][k].to(g(12 + 4 * s + k), n, now);
            }
            side.level.to(LEVEL * g(s), n, now);
            side.pass.to(g(2 + s), n, now);
            for k in 0..8 {
                side.tank[k].to(g(20 + 8 * s + k), n, now);
            }
            side.hp.high_pass(q.hpf, rate, n, now);
            for f in [&mut side.low, &mut side.tank_low] {
                f.low_shelf(low_hz, low_db, rate, n, now);
            }
            for f in [&mut side.high, &mut side.tank_high] {
                f.low_pass(high_hz, rate, n, now);
            }
            side.out.low_pass(q.lpf.max(1000.0), rate, n, now);
        }
        self.diffusion.to(q.diffusion / 10.0, n, now);
        self.copies[0].to(interp_n(&COPY_AT, &COPY, q.decay), n, now);
        self.copies[1].to(0.27 * q.decay / 63.0, n, now);
        self.copies[2].to(0.15, n, now);
        // the longest silence between two sounds: the initial delay, the last copy, the last tap, a round of the tank
        let t = &self.side[1];
        self.quiet = 0.1 + (t.d_input + t.d_copies[2] + t.d_taps[0][5] + t.d_tank.iter().sum::<usize>()) as f64 / rate;
    }

    fn run<const RAMP: bool>(&mut self, mut m: &mut [f32], left: &mut [f32], right: &mut [f32]) {
        let mut bufs = self.side.map(|s| s.lines.map(|l| LineBuf::take(l, &mut m)));
        for (s, b) in self.side.iter().zip(&bufs) {
            let fits = |d: &[usize], i: usize| d.iter().all(|&d| d >= 1 && d <= b[i].buf.len());
            assert!(fits(&[s.d_input], INPUT) && fits(&[s.d_pass], PASS) && fits(&s.d_copies, FEED) && fits(&[s.d_comb], COMB));
            assert!((0..3).all(|k| fits(&s.d_diffuse[k..k + 1], DIFFUSE + k)) && (0..4).all(|k| fits(&s.d_tank[k..k + 1], TANK_LINES + k)));
        }
        let fits = |d: &[usize], i: usize| d.iter().all(|&d| d >= 1 && d <= bufs[i][TAPS].buf.len());
        assert!((0..2).all(|i| fits(&self.side[i].d_taps[0], i) && fits(&self.side[i].d_taps[1], 1 - i) && fits(&[self.side[i].d_cross], i)));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = [*l as f64, *r as f64];
            let blend = self.diffusion.at::<RAMP>();
            let copies: [f64; 3] = core::array::from_fn(|k| self.copies[k].at::<RAMP>());
            // SAFETY: every delay read below was asserted to lie inside its line.
            unsafe {
                for i in 0..2 {
                    let (s, b) = (&mut self.side[i], &mut bufs[i]);
                    let v = s.high.run::<RAMP>(s.low.run::<RAMP>(s.hp.run::<RAMP>(x[i])));
                    b[INPUT].push(v);
                    let v = b[INPUT].read_unchecked(s.d_input);
                    let mut comb = |k: usize, x: f64, g: f64| {
                        let z = b[DIFFUSE + k].read_unchecked(s.d_diffuse[k]);
                        b[DIFFUSE + k].push(madd(-g, z, x));
                        z
                    };
                    let u = madd(0.75, comb(0, v, 0.5), 0.5 * v);
                    let w = comb(1, u, 0.5);
                    let h = madd(0.12, u, madd(0.27, w, comb(2, madd(0.36, u, 0.54 * w), 0.4)));
                    let v = madd(blend, h - v, v);
                    let g = s.pass.at::<RAMP>();
                    let z = b[PASS].read_unchecked(s.d_pass);
                    b[PASS].push(madd(g, z, v));
                    let p = madd(-g / 0.64, v, z);
                    let mut a = p;
                    for k in 0..3 {
                        a = madd(copies[k], b[FEED].read_unchecked(s.d_copies[k]), a);
                    }
                    b[FEED].push(p);
                    b[TAPS].push(a);
                }
                for (i, slot) in [(0, &mut *l), (1, &mut *r)] {
                    let s = &mut self.side[i];
                    let mut late = 0.0;
                    let own = &bufs[i][TAPS];
                    let mut y = own.read_unchecked(s.d_cross);
                    for k in 0..4 {
                        late = madd(s.taps[0][k].at::<RAMP>(), own.read_unchecked(s.d_taps[0][2 + k]), late);
                    }
                    let other = &bufs[1 - i][TAPS];
                    for k in 0..2 {
                        y = madd(OWN_TAPS[k], own.read_unchecked(s.d_taps[0][k]), y);
                        y = madd(CROSS_TAPS[i][k], other.read_unchecked(s.d_taps[1][k]), y);
                    }
                    for k in 0..4 {
                        y = madd(s.taps[1][k].at::<RAMP>(), other.read_unchecked(s.d_taps[1][2 + k]), y);
                    }
                    let b = &mut bufs[i];
                    let z = b[COMB].read_unchecked(s.d_comb);
                    b[COMB].push(madd(0.4, z, late));
                    y += madd(-0.6667, late, z);

                    let t: [f64; 8] = core::array::from_fn(|k| s.tank[k].at::<RAMP>());
                    let [first, first_comb, second, second_comb] = core::array::from_fn(|k| b[TANK_LINES + k].read_unchecked(s.d_tank[k]));
                    let v = s.tank_high.run::<RAMP>(s.tank_low.run::<RAMP>(first));
                    let u = madd(t[0], v, t[1] * first_comb);
                    let c = u + madd(t[3], second, t[4] * second_comb);
                    b[TANK_LINES].push(madd(t[6], c, y));
                    b[TANK_LINES + 1].push(madd(t[2], first_comb, v));
                    b[TANK_LINES + 2].push(madd(t[7], c, u));
                    b[TANK_LINES + 3].push(madd(t[5], second_comb, second));
                    let y = s.level.at::<RAMP>() * (y + c);
                    *slot = madd(LPF_FLOOR, y, (1.0 - LPF_FLOOR) * s.out.run::<RAMP>(y)) as f32;
                }
            }
        }
        for (s, b) in self.side.iter_mut().zip(&bufs) {
            for (l, b) in s.lines.iter_mut().zip(b) {
                l.w = b.w;
            }
        }
    }

    fn update(&mut self, p: &[f32; MAX_PARAMS]) {
        use params::*;
        let q = Settings {
            time: p[TIME] as f64,
            diffusion: (round_f32(p[DIFFUSION]) as f64).clamp(0.0, 10.0),
            initial_delay_ms: p[INITIAL_DELAY] as f64,
            hpf: p[HPF] as f64,
            lpf: p[LPF] as f64,
            size: round_f32(p[SIZE]).clamp(0.0, (SIZES.len() - 1) as f32) as usize,
            high: (math::lround(p[HIGH_RATIO] as f64 * 10.0).clamp(1, 10) - 1) as usize,
            low_ratio: p[LOW_RATIO] as f64,
            decay: (round_f32(p[DECAY]) as f64).clamp(0.0, 63.0),
        };
        if self.last != Some(q) {
            self.set(&q);
        }
    }
}

impl Kernel for RevXRoom {
    const PARAMS: usize = params::COUNT;
    fn memory(rate: f64) -> usize {
        capacities(rate).iter().flatten().sum()
    }
    fn new(rate: f64) -> Self {
        let side = capacities(rate).map(|c| Side { lines: c.map(|len| Line { len, w: 0 }), ..Side::default() });
        RevXRoom {
            rate,
            fade_len: (math::lround(0.002 * rate) as i32).max(1),
            ramping: 0,
            side,
            diffusion: Ramp::default(),
            copies: Default::default(),
            last: None,
            quiet: 0.1,
        }
    }
    fn initialize(&mut self, params: &[f32; MAX_PARAMS], memory: &mut [f32]) {
        memory[..Self::memory(self.rate)].fill(0.0);
        for s in &mut self.side {
            for l in &mut s.lines {
                l.w = 0;
            }
            for f in [&mut s.hp, &mut s.low, &mut s.high, &mut s.tank_low, &mut s.tank_high, &mut s.out] {
                f.clear();
            }
        }
        self.last = None;
        self.update(params);
    }
    fn process(&mut self, params: &[f32; MAX_PARAMS], _tempo: f64, memory: &mut [f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) {
        self.update(params);
        let k = (self.ramping.max(0) as usize).min(BLOCK);
        let (l0, l1) = left.split_at_mut(k);
        let (r0, r1) = right.split_at_mut(k);
        if k > 0 {
            self.run::<true>(memory, l0, r0);
        }
        if !l1.is_empty() {
            self.run::<false>(memory, l1, r1);
        }
        self.ramping -= k as i32;
    }
    fn quiet_seconds(&self) -> f64 {
        self.quiet
    }
}
