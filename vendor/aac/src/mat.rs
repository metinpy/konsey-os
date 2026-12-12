//! `std`siz kayan nokta işlevleri (KonseyOS uyarlaması).
pub trait Mat {
    fn sqrt(self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn exp(self) -> Self;
    fn exp2(self) -> Self;
    fn ln(self) -> Self;
    fn log2(self) -> Self;
    fn log10(self) -> Self;
    fn floor(self) -> Self;
    fn ceil(self) -> Self;
    fn round(self) -> Self;
    fn atan(self) -> Self;
    fn cbrt(self) -> Self;
    fn powf(self, u: Self) -> Self;
    fn powi(self, u: i32) -> Self;
    fn atan2(self, x: Self) -> Self;
    fn hypot(self, x: Self) -> Self;
    fn fract(self) -> Self;
    fn round_ties_even(self) -> Self;
}
impl Mat for f32 {
    fn sqrt(self) -> Self { libm::sqrtf(self) }
    fn sin(self) -> Self { libm::sinf(self) }
    fn cos(self) -> Self { libm::cosf(self) }
    fn exp(self) -> Self { libm::expf(self) }
    fn exp2(self) -> Self { libm::exp2f(self) }
    fn ln(self) -> Self { libm::logf(self) }
    fn log2(self) -> Self { libm::log2f(self) }
    fn log10(self) -> Self { libm::log10f(self) }
    fn floor(self) -> Self { libm::floorf(self) }
    fn ceil(self) -> Self { libm::ceilf(self) }
    fn round(self) -> Self { libm::roundf(self) }
    fn atan(self) -> Self { libm::atanf(self) }
    fn cbrt(self) -> Self { libm::cbrtf(self) }
    fn powf(self, u: Self) -> Self { libm::powf(self, u) }
    fn powi(self, u: i32) -> Self {
        let (mut t, mut s, mut k) = (self, 1.0, u.unsigned_abs());
        while k > 0 {
            if k & 1 == 1 { s *= t; }
            t *= t;
            k >>= 1;
        }
        if u < 0 { 1.0 / s } else { s }
    }
    fn atan2(self, x: Self) -> Self { libm::atan2f(self, x) }
    fn hypot(self, x: Self) -> Self { libm::hypotf(self, x) }
    fn fract(self) -> Self { self - libm::truncf(self) }
    fn round_ties_even(self) -> Self { libm::rintf(self) }
}
impl Mat for f64 {
    fn sqrt(self) -> Self { libm::sqrt(self) }
    fn sin(self) -> Self { libm::sin(self) }
    fn cos(self) -> Self { libm::cos(self) }
    fn exp(self) -> Self { libm::exp(self) }
    fn exp2(self) -> Self { libm::exp2(self) }
    fn ln(self) -> Self { libm::log(self) }
    fn log2(self) -> Self { libm::log2(self) }
    fn log10(self) -> Self { libm::log10(self) }
    fn floor(self) -> Self { libm::floor(self) }
    fn ceil(self) -> Self { libm::ceil(self) }
    fn round(self) -> Self { libm::round(self) }
    fn atan(self) -> Self { libm::atan(self) }
    fn cbrt(self) -> Self { libm::cbrt(self) }
    fn powf(self, u: Self) -> Self { libm::pow(self, u) }
    fn powi(self, u: i32) -> Self {
        let (mut t, mut s, mut k) = (self, 1.0, u.unsigned_abs());
        while k > 0 {
            if k & 1 == 1 { s *= t; }
            t *= t;
            k >>= 1;
        }
        if u < 0 { 1.0 / s } else { s }
    }
    fn atan2(self, x: Self) -> Self { libm::atan2(self, x) }
    fn hypot(self, x: Self) -> Self { libm::hypot(self, x) }
    fn fract(self) -> Self { self - libm::trunc(self) }
    fn round_ties_even(self) -> Self { libm::rint(self) }
}
