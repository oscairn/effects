// SPDX-License-Identifier: AGPL-3.0-or-later
//! The float functions the kernels use. With `std`, the platform's libm through std (what the C++ build called, so a
//! port renders the same); without, the libm crate's, for targets with no standard library.

macro_rules! unary {
    ($($name:ident $f:ident),*) => {$(
        #[cfg(feature = "std")]
        #[inline]
        pub fn $name(x: f64) -> f64 { x.$name() }
        #[cfg(not(feature = "std"))]
        #[inline]
        pub fn $name(x: f64) -> f64 { libm::$f(x) }
    )*};
}
unary!(sin sin, cos cos, tan tan, sinh sinh, asinh asinh, tanh tanh, exp exp, log10 log10, floor floor, ceil ceil, round round, trunc trunc, sqrt sqrt, exp2 exp2, ln log);

#[cfg(feature = "std")]
#[inline]
pub fn powf(x: f64, y: f64) -> f64 {
    x.powf(y)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn powf(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

#[cfg(feature = "std")]
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    x.hypot(y)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

/// C's lround: to nearest, halves away from zero.
#[inline]
pub fn lround(x: f64) -> i64 {
    round(x) as i64
}

#[cfg(feature = "std")]
#[inline]
pub fn sinf(x: f32) -> f32 {
    x.sin()
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn sinf(x: f32) -> f32 {
    libm::sinf(x)
}

#[cfg(feature = "std")]
#[inline]
pub fn cosf(x: f32) -> f32 {
    x.cos()
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn cosf(x: f32) -> f32 {
    libm::cosf(x)
}

#[cfg(feature = "std")]
#[inline]
pub fn exp2f(x: f32) -> f32 {
    x.exp2()
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn exp2f(x: f32) -> f32 {
    libm::exp2f(x)
}
#[cfg(feature = "std")]
#[inline]
pub fn sqrtf(x: f32) -> f32 {
    x.sqrt()
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn sqrtf(x: f32) -> f32 {
    libm::sqrtf(x)
}

#[cfg(feature = "std")]
#[inline]
pub fn powff(x: f32, y: f32) -> f32 {
    x.powf(y)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn powff(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}

pub const PI: f64 = core::f64::consts::PI;
pub const SQRT_2: f64 = core::f64::consts::SQRT_2;

/// Splits `x` into a normalized fraction `m` with `0.5 <= |m| < 1.0` and an integer exponent `e` so `x = m * 2^e`.
#[inline]
pub fn frexp(mut x: f64) -> (f64, i32) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let mut bias = 1022i32;
    let mut bits = x.to_bits();
    if (bits >> 52) & 0x7ff == 0 {
        x *= 18014398509481984.0; // 2^54
        bits = x.to_bits();
        bias += 54;
    }
    let exp = ((bits >> 52) & 0x7ff) as i32 - bias;
    let mant = f64::from_bits((bits & 0x800f_ffff_ffff_ffff) | (1022u64 << 52));
    (mant, exp)
}

/// Computes `x * 2^exp` exactly without depending on `libm` when `std` is enabled.
#[inline]
pub fn ldexp(mut x: f64, mut exp: i32) -> f64 {
    if x == 0.0 || !x.is_finite() || exp == 0 {
        return x;
    }
    while exp > 1023 {
        x *= f64::from_bits(2046u64 << 52); // 2^1023
        exp -= 1023;
    }
    while exp < -1022 {
        x *= f64::from_bits(1u64 << 52); // 2^-1022
        exp += 1022;
    }
    x * f64::from_bits(((exp + 1023) as u64) << 52)
}

#[cfg(feature = "std")]
#[inline]
pub fn atan(x: f64) -> f64 {
    x.atan()
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}

#[cfg(feature = "std")]
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    y.atan2(x)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// x y + z rounded once.
#[cfg(feature = "std")]
#[inline]
pub fn fma(x: f64, y: f64, z: f64) -> f64 {
    x.mul_add(y, z)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn fma(x: f64, y: f64, z: f64) -> f64 {
    libm::fma(x, y, z)
}

/// x y + z rounded once in single precision.
#[cfg(feature = "std")]
#[inline]
pub fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    x.mul_add(y, z)
}
#[cfg(not(feature = "std"))]
#[inline]
pub fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    libm::fmaf(x, y, z)
}
