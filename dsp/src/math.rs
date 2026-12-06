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
unary!(sin sin, cos cos, tan tan, exp exp, log10 log10, floor floor, ceil ceil, round round, sqrt sqrt, exp2 exp2, ln log);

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
