//! The dimension of a quantity: seven exact exponents, one per SI base
//! dimension. A force is length 1, mass 1, time -2.

use std::fmt;

use super::rational::{self, Exponent, Overflow};

/// One SI base dimension. The number is its place in a [`Dimension`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Length = 0,
    Mass = 1,
    Time = 2,
    Current = 3,
    Temperature = 4,
    Amount = 5,
    LuminousIntensity = 6,
}

/// The SI base units, in the customary order for writing a derived unit.
pub const SI_BASE_UNITS: [(Base, &str); 7] = [
    (Base::Mass, "kg"),
    (Base::Length, "m"),
    (Base::Time, "s"),
    (Base::Current, "A"),
    (Base::Temperature, "K"),
    (Base::Amount, "mol"),
    (Base::LuminousIntensity, "cd"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dimension([Exponent; 7]);

impl Dimension {
    /// The dimension of a plain number.
    pub const NONE: Dimension = Dimension([Exponent::new_raw(0, 1); 7]);

    /// Whole exponents, in the order of [`Base`].
    pub const fn new(exponents: [i32; 7]) -> Dimension {
        let mut dimension = Dimension::NONE;
        let mut i = 0;
        while i < 7 {
            dimension.0[i] = Exponent::new_raw(exponents[i], 1);
            i += 1;
        }
        dimension
    }

    pub fn get(&self, base: Base) -> Exponent {
        self.0[base as usize]
    }

    pub fn is_none(&self) -> bool {
        *self == Dimension::NONE
    }

    /// The dimension of a product.
    pub fn times(&self, other: &Dimension) -> Result<Dimension, Overflow> {
        let mut result = *self;
        for (a, b) in result.0.iter_mut().zip(other.0) {
            *a = rational::add(*a, b)?;
        }
        Ok(result)
    }

    /// The dimension of a quotient.
    pub fn per(&self, other: &Dimension) -> Result<Dimension, Overflow> {
        let mut result = *self;
        for (a, b) in result.0.iter_mut().zip(other.0) {
            *a = rational::sub(*a, b)?;
        }
        Ok(result)
    }

    /// The dimension of a power. A root is a power of 1/2, 1/3 and so on.
    pub fn pow(&self, power: Exponent) -> Result<Dimension, Overflow> {
        let mut result = *self;
        for a in &mut result.0 {
            *a = rational::mul(*a, power)?;
        }
        Ok(result)
    }
}

/// Writes SI base units, as in `kg*m*s^-2`, or `1` for a plain number.
impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (base, symbol) in SI_BASE_UNITS {
            let power = self.get(base);
            if *power.numer() == 0 {
                continue;
            }
            if !first {
                f.write_str("*")?;
            }
            first = false;
            f.write_str(symbol)?;
            if *power.denom() != 1 {
                write!(f, "^({power})")?;
            } else if *power.numer() != 1 {
                write!(f, "^{power}")?;
            }
        }
        if first { f.write_str("1") } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::rational::exponent;
    use proptest::prelude::*;

    const FORCE: Dimension = Dimension::new([1, 1, -2, 0, 0, 0, 0]);
    const LENGTH: Dimension = Dimension::new([1, 0, 0, 0, 0, 0, 0]);

    fn any_dimension() -> impl Strategy<Value = Dimension> {
        prop::array::uniform7((-20i64..20, 1i64..6))
            .prop_map(|parts| Dimension(parts.map(|(n, d)| exponent(n, d).unwrap())))
    }

    proptest! {
        #[test]
        fn unt_02_product_and_quotient_are_inverses(a in any_dimension(), b in any_dimension()) {
            prop_assert_eq!(a.times(&b), b.times(&a));
            prop_assert_eq!(a.times(&b).unwrap().per(&b), Ok(a));
            prop_assert_eq!(a.per(&a), Ok(Dimension::NONE));
        }

        #[test]
        fn unt_02_product_is_associative(
            a in any_dimension(), b in any_dimension(), c in any_dimension(),
        ) {
            prop_assert_eq!(
                a.times(&b).unwrap().times(&c),
                a.times(&b.times(&c).unwrap())
            );
        }

        #[test]
        fn unt_02_root_undoes_a_power(a in any_dimension(), n in 1i64..10) {
            let raised = a.pow(exponent(n, 1).unwrap()).unwrap();
            prop_assert_eq!(raised.pow(exponent(1, n).unwrap()), Ok(a));
        }
    }

    #[test]
    fn unt_02_dimensions_read_as_si_base_units() {
        assert_eq!(FORCE.to_string(), "kg*m*s^-2");
        assert_eq!(Dimension::NONE.to_string(), "1");
        let half = LENGTH.pow(exponent(1, 2).unwrap()).unwrap();
        assert_eq!(half.to_string(), "m^(1/2)");
        assert_eq!(half.get(Base::Length), exponent(1, 2).unwrap());
        assert!(Dimension::NONE.is_none() && !half.is_none());
    }

    #[test]
    fn unt_02_exponent_overflow_is_an_error() {
        let max = Exponent::from_integer(i32::MAX);
        let huge = LENGTH.pow(max).unwrap();
        assert_eq!(huge.times(&LENGTH), Err(Overflow));
        assert_eq!(huge.pow(max), Err(Overflow));
        let negative = LENGTH
            .pow(exponent(-i64::from(i32::MAX), 1).unwrap())
            .unwrap();
        assert_eq!(negative.per(&LENGTH), Err(Overflow));
    }
}
