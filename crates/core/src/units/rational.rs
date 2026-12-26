//! Exact fractions with checked arithmetic.
//!
//! `num_rational::Ratio` reduces fractions to lowest terms, but its `+` and `*`
//! wrap silently on overflow in a release build. These functions report
//! overflow instead (plan Section 12). Use them, never the plain operators.

use std::fmt;

use num_rational::Ratio;

/// The exponent of one base dimension, or of a power: 2, -1, 1/2.
pub type Exponent = Ratio<i32>;

/// An exact unit conversion factor, such as 127/5000 for the inch in meters.
pub type Exact = Ratio<i128>;

/// A fraction no longer fits its integer type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overflow;

impl fmt::Display for Overflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an exponent or unit factor is too large")
    }
}

impl std::error::Error for Overflow {}

/// `numer / denom` in lowest terms. An error if `denom` is zero or the reduced
/// fraction does not fit.
pub fn exponent(numer: i64, denom: i64) -> Result<Exponent, Overflow> {
    // i64::MIN has no positive counterpart, so reducing it could overflow.
    if denom == 0 || numer == i64::MIN || denom == i64::MIN {
        return Err(Overflow);
    }
    let reduced = Ratio::new(numer, denom);
    let numer = i32::try_from(*reduced.numer()).map_err(|_| Overflow)?;
    let denom = i32::try_from(*reduced.denom()).map_err(|_| Overflow)?;
    // i32::MIN is refused too, so that negating an exponent is always safe.
    if numer == i32::MIN {
        return Err(Overflow);
    }
    Ok(Ratio::new_raw(numer, denom))
}

fn parts(a: Exponent) -> (i64, i64) {
    (i64::from(*a.numer()), i64::from(*a.denom()))
}

// In the next three functions, a product of two i32 values always fits an i64,
// and so does the sum of two such products.

pub fn add(a: Exponent, b: Exponent) -> Result<Exponent, Overflow> {
    let ((an, ad), (bn, bd)) = (parts(a), parts(b));
    exponent(an * bd + bn * ad, ad * bd)
}

pub fn sub(a: Exponent, b: Exponent) -> Result<Exponent, Overflow> {
    let ((an, ad), (bn, bd)) = (parts(a), parts(b));
    exponent(an * bd - bn * ad, ad * bd)
}

pub fn mul(a: Exponent, b: Exponent) -> Result<Exponent, Overflow> {
    let ((an, ad), (bn, bd)) = (parts(a), parts(b));
    exponent(an * bn, ad * bd)
}

/// The product of two positive factors.
pub fn mul_exact(a: Exact, b: Exact) -> Result<Exact, Overflow> {
    if *a.numer() <= 0 || *b.numer() <= 0 {
        return Err(Overflow);
    }
    // Cancel across the two fractions first, so that only a result that is
    // really too large overflows.
    let left = Ratio::new(*a.numer(), *b.denom());
    let right = Ratio::new(*b.numer(), *a.denom());
    let numer = left.numer().checked_mul(*right.numer()).ok_or(Overflow)?;
    let denom = left.denom().checked_mul(*right.denom()).ok_or(Overflow)?;
    Ok(Ratio::new_raw(numer, denom))
}

/// A positive factor raised to a whole power, which may be negative.
pub fn pow_exact(base: Exact, power: i32) -> Result<Exact, Overflow> {
    if *base.numer() <= 0 {
        return Err(Overflow);
    }
    let count = power.unsigned_abs();
    let numer = base.numer().checked_pow(count).ok_or(Overflow)?;
    let denom = base.denom().checked_pow(count).ok_or(Overflow)?;
    Ok(if power < 0 {
        Ratio::new_raw(denom, numer)
    } else {
        Ratio::new_raw(numer, denom)
    })
}

/// The nearest `f64`, or within three rounding errors of the exact value when
/// the numerator or denominator is above 2^53. This is the one place where an
/// exact factor becomes an `f64`.
pub fn to_f64(a: Exact) -> f64 {
    *a.numer() as f64 / *a.denom() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn any_exponent() -> impl Strategy<Value = Exponent> {
        (-1000i64..1000, 1i64..1000).prop_map(|(n, d)| exponent(n, d).unwrap())
    }

    proptest! {
        #[test]
        fn unt_08_fractions_add_and_subtract_exactly(a in any_exponent(), b in any_exponent()) {
            prop_assert_eq!(add(a, b), add(b, a));
            prop_assert_eq!(sub(add(a, b).unwrap(), b), Ok(a));
        }

        #[test]
        fn unt_08_fractions_multiply_exactly(a in any_exponent(), b in any_exponent()) {
            prop_assert_eq!(mul(a, b), mul(b, a));
            if *b.numer() != 0 {
                let inverse = exponent(i64::from(*b.denom()), i64::from(*b.numer())).unwrap();
                prop_assert_eq!(mul(mul(a, b).unwrap(), inverse), Ok(a));
            }
        }

        /// Extreme values must give an error or the true answer, never wrap.
        #[test]
        fn unt_08_extreme_fractions_never_wrap(
            an in any::<i32>(), ad in 1..i32::MAX, bn in any::<i32>(), bd in 1..i32::MAX,
        ) {
            let make = |n: i32, d: i32| exponent(i64::from(n), i64::from(d));
            if let (Ok(a), Ok(b)) = (make(an, ad), make(bn, bd)) {
                let wide = |r: Exponent| Ratio::new(i128::from(*r.numer()), i128::from(*r.denom()));
                if let Ok(sum) = add(a, b) {
                    prop_assert_eq!(wide(sum), wide(a) + wide(b));
                }
                if let Ok(difference) = sub(a, b) {
                    prop_assert_eq!(wide(difference), wide(a) - wide(b));
                }
                if let Ok(product) = mul(a, b) {
                    prop_assert_eq!(wide(product), wide(a) * wide(b));
                }
            }
        }

        #[test]
        fn unt_08_factors_multiply_and_cancel(
            an in 1i128..1_000_000, ad in 1i128..1_000_000, bn in 1i128..1_000_000,
            bd in 1i128..1_000_000, power in -3i32..=3,
        ) {
            let (a, b) = (Ratio::new(an, ad), Ratio::new(bn, bd));
            let product = mul_exact(a, b).unwrap();
            prop_assert_eq!(mul_exact(product, pow_exact(b, -1).unwrap()), Ok(a));
            let raised = pow_exact(a, power).unwrap();
            prop_assert_eq!(
                mul_exact(raised, pow_exact(a, -power).unwrap()),
                Ok(Ratio::from_integer(1))
            );
        }
    }

    #[test]
    fn unt_08_fractions_that_do_not_fit_are_errors() {
        assert_eq!(exponent(1, 0), Err(Overflow));
        assert_eq!(exponent(i64::MIN, 1), Err(Overflow));
        assert_eq!(exponent(1, i64::MIN), Err(Overflow));
        assert_eq!(exponent(i64::from(i32::MIN), 1), Err(Overflow));
        assert_eq!(exponent(1, i64::from(i32::MAX) + 1), Err(Overflow));
        let max = Ratio::from_integer(i32::MAX);
        assert_eq!(add(max, max), Err(Overflow));
        assert_eq!(mul(max, max), Err(Overflow));
        assert!(Overflow.to_string().contains("too large"));
    }

    #[test]
    fn unt_08_factors_that_do_not_fit_are_errors() {
        let huge = Ratio::from_integer(i128::MAX);
        let zero = Ratio::from_integer(0);
        assert_eq!(mul_exact(huge, Ratio::from_integer(2)), Err(Overflow));
        assert_eq!(mul_exact(zero, huge), Err(Overflow));
        assert_eq!(pow_exact(huge, 2), Err(Overflow));
        assert_eq!(pow_exact(zero, 1), Err(Overflow));
        // The product fits, although multiplying the parts directly would not.
        assert_eq!(
            mul_exact(huge, pow_exact(huge, -1).unwrap()),
            Ok(Ratio::from_integer(1))
        );
    }

    #[test]
    fn unt_08_factor_becomes_the_nearest_f64() {
        assert_eq!(to_f64(Ratio::new(127, 5000)), 0.0254);
    }
}
