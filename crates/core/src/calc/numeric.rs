//! Definite integrals and roots of plain numbers (MTH-16). `eval` adds the units.
//!
//! Neither method knows how the function was written, only its value at chosen
//! places. A result that does not converge is an error. Both end by themselves,
//! and the function they are given checks the time limit (SEC-04).

use super::quantity::{loss, scaled_loss};
use crate::error::{ErrorCode, MathError};

/// The largest relative error of a result. The verification suite asks for the
/// same (ACC-02).
const TOLERANCE: f64 = 1e-12;

/// The largest relative error of an integral whose function is itself inexact.
/// 1-cos(x) at x = 0.001 has only 10 correct digits, and no method can give more.
const ROUNDED_TOLERANCE: f64 = 1e-9;

/// So many halvings without a smaller error show that what is left is rounding.
const MAX_USELESS_HALVINGS: usize = 10;

/// An integral starts with this many equal parts, so that a narrow peak is not
/// missed so easily.
const FIRST_PARTS: u32 = 8;

/// An integral that needs more parts than this does not converge.
const MAX_PARTS: usize = 1000;

/// The Gauss-Kronrod rule with 21 points, as in QUADPACK. Each line has the
/// distance of two points from the middle, their weight, and their weight in the
/// Gauss rule with 10 points, which uses every other point.
const PAIRS: [(f64, f64, f64); 10] = [
    (0.995_657_163_025_808_1, 0.011_694_638_867_371_874, 0.0),
    (
        0.973_906_528_517_171_7,
        0.032_558_162_307_964_725,
        0.066_671_344_308_688_14,
    ),
    (0.930_157_491_355_708_2, 0.054_755_896_574_351_995, 0.0),
    (
        0.865_063_366_688_984_5,
        0.075_039_674_810_919_96,
        0.149_451_349_150_580_6,
    ),
    (0.780_817_726_586_416_9, 0.093_125_454_583_697_6, 0.0),
    (
        0.679_409_568_299_024_4,
        0.109_387_158_802_297_64,
        0.219_086_362_515_982_04,
    ),
    (0.562_757_134_668_604_7, 0.123_491_976_262_065_85, 0.0),
    (
        0.433_395_394_129_247_2,
        0.134_709_217_311_473_34,
        0.269_266_719_309_996_35,
    ),
    (0.294_392_862_701_460_2, 0.142_775_938_577_060_09, 0.0),
    (
        0.148_874_338_981_631_22,
        0.147_739_104_901_338_49,
        0.295_524_224_714_752_87,
    ),
];
const MIDDLE_WEIGHT: f64 = 0.149_445_554_002_916_9;

/// A number, and how far it can be from the exact one because something was too small
/// for an `f64` and became zero (see `Quantity`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounded {
    pub value: f64,
    pub lost: f64,
}

impl Bounded {
    /// A sum or integral. `size` is that of the terms without their signs. What was lost
    /// no longer counts if it is within the tolerance.
    pub fn total(value: f64, size: f64, lost: f64) -> Bounded {
        let is_negligible = lost <= TOLERANCE * size;
        let lost = if is_negligible { 0.0 } else { lost };
        Bounded { value, lost }
    }
}

type Integrand<'a> = dyn FnMut(f64) -> Result<Bounded, MathError> + 'a;
type Function<'a> = dyn FnMut(f64) -> Result<f64, MathError> + 'a;

fn failed<T>(message: &str) -> Result<T, MathError> {
    Err(MathError::new(ErrorCode::NoConvergence, message))
}

/// The integral over one part of the interval.
struct Part {
    from: f64,
    to: f64,
    value: f64,
    /// The integral of the size of the function.
    size: f64,
    error: f64,
    /// How far `value` can be off because of what became zero.
    lost: f64,
}

impl Part {
    fn new(f: &mut Integrand, from: f64, to: f64) -> Result<Part, MathError> {
        let middle = f64::midpoint(from, to);
        let half = (to - from) / 2.0;
        let Bounded {
            value: at_middle,
            lost,
        } = f(middle)?;
        let mut lost = scaled_loss(lost, MIDDLE_WEIGHT);
        let mut kronrod = MIDDLE_WEIGHT * at_middle;
        let mut gauss = 0.0;
        let mut size = MIDDLE_WEIGHT * at_middle.abs();
        let mut samples = [(MIDDLE_WEIGHT, at_middle); 2 * PAIRS.len() + 1];
        for (i, (distance, weight, gauss_weight)) in PAIRS.into_iter().enumerate() {
            for (side, sign) in [-1.0, 1.0].into_iter().enumerate() {
                let sample = f(middle + sign * half * distance)?;
                let y = sample.value;
                lost += scaled_loss(sample.lost, weight);
                kronrod += weight * y;
                gauss += gauss_weight * y;
                size += weight * y.abs();
                samples[2 * i + side] = (weight, y);
            }
        }
        // The estimate of QUADPACK. The two rules differ by far more than the
        // error of the better one, so their difference is scaled by how much the
        // function varies.
        let mean = kronrod / 2.0;
        let spread: f64 = samples.iter().map(|(w, y)| w * (y - mean).abs()).sum();
        let difference = (kronrod - gauss).abs();
        let error = if spread > 0.0 {
            spread * (200.0 * difference / spread).powf(1.5).min(1.0)
        } else {
            difference
        };
        let half = half.abs();
        Ok(Part {
            from,
            to,
            value: kronrod * (to - from) / 2.0,
            size: size * half,
            error: error * half,
            lost: scaled_loss(lost, half) + loss(size * half, size > 0.0),
        })
    }
}

/// The integral of `f` from `from` to `to`. The part with the largest error is
/// halved until the sum of all errors is small beside the integral of |f|. An
/// integral that is zero because its parts cancel then converges too.
///
/// If halving no longer helps, the error comes from rounding inside `f`, and a small
/// one is accepted.
///
/// Far from a peak, `f` can be too small for an `f64`. Such values count as zero, and
/// the result says how much they could add if that is not negligible.
pub fn integral(f: &mut Integrand, from: f64, to: f64) -> Result<Bounded, MathError> {
    let step = |i: u32| {
        if i == FIRST_PARTS {
            to
        } else {
            from + (to - from) * f64::from(i) / f64::from(FIRST_PARTS)
        }
    };
    let mut parts = Vec::new();
    for i in 0..FIRST_PARTS {
        parts.push(Part::new(f, step(i), step(i + 1))?);
    }
    let mut useless_halvings = 0;
    loop {
        let size: f64 = parts.iter().map(|part| part.size).sum();
        let error: f64 = parts.iter().map(|part| part.error).sum();
        let is_rounding = useless_halvings >= MAX_USELESS_HALVINGS;
        if error <= TOLERANCE * size || (is_rounding && error <= ROUNDED_TOLERANCE * size) {
            let value = compensated_sum(parts.iter().map(|part| part.value));
            let lost = parts.iter().map(|part| part.lost).sum();
            return Ok(Bounded::total(value, size, lost));
        }
        let by_error = |a: &(usize, &Part), b: &(usize, &Part)| a.1.error.total_cmp(&b.1.error);
        let worst = parts.iter().enumerate().max_by(by_error);
        let Some((worst, _)) = worst.filter(|_| parts.len() < MAX_PARTS && error.is_finite())
        else {
            return failed(
                "This integral does not converge. The function may be infinite or jump too often \
                 between the limits.",
            );
        };
        let old = parts.swap_remove(worst);
        let Part { from, to, .. } = old;
        let middle = f64::midpoint(from, to);
        if middle == from || middle == to {
            return failed("This integral does not converge, because of one place in it.");
        }
        let halves = [Part::new(f, from, middle)?, Part::new(f, middle, to)?];
        let [left, right] = &halves;
        let moved = (left.value + right.value - old.value).abs();
        if left.error + right.error >= 0.99 * old.error && moved <= ROUNDED_TOLERANCE * old.size {
            useless_halvings += 1;
        }
        parts.extend(halves);
    }
}

/// Adds numbers and keeps what each addition rounds away (Neumaier's method), so
/// that a long sum is as exact as a short one.
#[derive(Debug, Default, Clone, Copy)]
pub struct Total {
    sum: f64,
    lost: f64,
}

impl Total {
    pub fn add(&mut self, value: f64) {
        let sum = self.sum + value;
        self.lost += if self.sum.abs() >= value.abs() {
            (self.sum - sum) + value
        } else {
            (value - sum) + self.sum
        };
        self.sum = sum;
    }

    pub fn value(self) -> f64 {
        // Beyond the range of an f64, what was lost has no meaning.
        if self.sum.is_finite() {
            self.sum + self.lost
        } else {
            self.sum
        }
    }
}

fn compensated_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut total = Total::default();
    values.for_each(|value| total.add(value));
    total.value()
}

/// Far more than any function needs.
const MAX_ROOT_STEPS: usize = 2000;

/// A root closer to zero than this share of the interval is zero.
const ZERO_ROOT: f64 = 1e-30;

/// Beside a root, a function is small compared with its values at the ends of
/// the interval. If it is larger than this share of them, it may jump instead.
const JUMP: f64 = 1e-6;

/// True if `f` jumps between `b` and `c`, which are next to each other, and does not
/// just rise steeply there, as the cube root of x does at 0. A steep function is much
/// larger a little further away on both sides. One that jumps is about the same
/// there, and one that is infinite is smaller.
fn jumps(
    f: &mut Function,
    b: (f64, f64),
    c: (f64, f64),
    ends: [f64; 2],
) -> Result<bool, MathError> {
    let ((b, fb), (c, fc)) = (b, c);
    let whole = (ends[1] - ends[0]).abs();
    // Far from the root beside the distance of `b` and `c`, and close beside the
    // whole interval.
    let distance = (whole * (c - b).abs()).sqrt();
    let (low, high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
    let away = distance.copysign(b - c);
    for (x, y, away) in [(b, fb, away), (c, fc, -away)] {
        if f((x + away).clamp(low, high))?.abs() < 2.0 * y.abs() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A place between `from` and `to` where `f` is zero, by Brent's method: a line
/// or curve through the last places gives the next one, and halving the interval
/// takes over when that is slow. The root stays between two places where `f` has
/// different signs. It is as exact as an `f64` allows, also if it is much smaller
/// than the interval.
pub fn root(f: &mut Function, from: f64, to: f64) -> Result<f64, MathError> {
    // `b` is the best place so far, `c` lies on the other side of the root, and
    // `a` is the place before `b`.
    let (mut a, mut b) = (from, to);
    let (mut fa, mut fb) = (f(a)?, f(b)?);
    if fa == 0.0 {
        return Ok(a);
    }
    if fb == 0.0 {
        return Ok(b);
    }
    if (fa > 0.0) == (fb > 0.0) {
        return failed(
            "The function has the same sign at both ends of the interval, so there may be no root \
             between them. Choose ends with different signs.",
        );
    }
    let largest = fa.abs().max(fb.abs());
    let nearly_zero = ZERO_ROOT * (to - from).abs();
    let (mut c, mut fc) = (a, fa);
    let mut step = b - a;
    let mut step_before = step;
    for _ in 0..MAX_ROOT_STEPS {
        if (fb > 0.0) == (fc > 0.0) {
            (c, fc) = (a, fa);
            step = b - a;
            step_before = step;
        }
        if fc.abs() < fb.abs() {
            (a, b, c) = (b, c, b);
            (fa, fb, fc) = (fb, fc, fb);
        }
        let smallest = 2.0 * f64::EPSILON * b.abs() + nearly_zero / 2.0;
        let to_middle = (c - b) / 2.0;
        if fb == 0.0 || to_middle.abs() <= smallest {
            let is_large = fb.abs() > JUMP * largest;
            if is_large && jumps(f, (b, fb), (c, fc), [from, to])? {
                return failed(
                    "The function changes its sign here without being zero: it jumps, or is \
                     infinite. Choose an interval without that place.",
                );
            }
            return Ok(if b.abs() <= nearly_zero { 0.0 } else { b });
        }
        let halved = (to_middle, to_middle);
        (step_before, step) = if step_before.abs() < smallest || fa.abs() <= fb.abs() {
            halved
        } else {
            let s = fb / fa;
            // The next place is b + p/q.
            let (p, q) = if a == c {
                (2.0 * to_middle * s, 1.0 - s)
            } else {
                let (q, r) = (fa / fc, fb / fc);
                (
                    s * (2.0 * to_middle * q * (q - r) - (b - a) * (r - 1.0)),
                    (q - 1.0) * (r - 1.0) * (s - 1.0),
                )
            };
            let (p, q) = if p > 0.0 { (p, -q) } else { (-p, q) };
            // Only if it stays well inside, and gets there faster than halving.
            let inside = 3.0 * to_middle * q - (smallest * q).abs();
            if 2.0 * p < inside.min((step_before * q).abs()) {
                (step, p / q)
            } else {
                halved
            }
        };
        (a, fa) = (b, fb);
        b += if step.abs() > smallest {
            step
        } else {
            smallest.copysign(to_middle)
        };
        fb = f(b)?;
    }
    failed("The search for a root does not converge.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::f64::consts::PI;

    fn exact(value: f64) -> Bounded {
        Bounded { value, lost: 0.0 }
    }

    fn integrate(f: fn(f64) -> f64, from: f64, to: f64) -> f64 {
        let result = integral(&mut |x| Ok(exact(f(x))), from, to).unwrap();
        assert_eq!(result.lost, 0.0);
        result.value
    }

    #[track_caller]
    fn assert_close(value: f64, expected: f64) {
        let error = (value - expected).abs();
        assert!(error <= 1e-12 * expected.abs(), "{value} is not {expected}");
    }

    /// A mistyped digit in the table would show here.
    #[test]
    fn mth_16_the_rule_is_exact_for_polynomials() {
        for power in 0..=31 {
            let part = Part::new(&mut |x| Ok(exact(x.powi(power))), 0.0, 1.0).unwrap();
            let expected = 1.0 / f64::from(power + 1);
            assert!((part.value - expected).abs() < 1e-15, "{power}");
        }
        let gauss: f64 = PAIRS.iter().map(|(_, _, weight)| 2.0 * weight).sum();
        assert!((gauss - 2.0).abs() < 1e-15);
    }

    #[test]
    fn mth_16_integrals_match_exact_values() {
        assert_close(integrate(f64::sin, 0.0, PI), 2.0);
        assert_close(integrate(f64::exp, 0.0, 10.0), 10f64.exp() - 1.0);
        assert_close(integrate(f64::exp, 10.0, 0.0), 1.0 - 10f64.exp());
        assert_close(
            integrate(|x| 1.0 / (1.0 + x * x), -5.0, 5.0),
            2.0 * 5f64.atan(),
        );
        // Kinks, jumps, and ends where the function or its slope is infinite.
        assert_close(integrate(|x| (x - 0.3).abs(), 0.0, 1.0), 0.29);
        assert_close(integrate(|x| f64::from(u8::from(x > 0.3)), 0.0, 1.0), 0.7);
        assert_close(integrate(f64::sqrt, 0.0, 1.0), 2.0 / 3.0);
        assert_close(integrate(|x| 1.0 / x.sqrt(), 0.0, 1.0), 2.0);
        // A narrow peak, and very small and large scales.
        assert_close(
            integrate(|x| (-((x - 0.37) / 0.01).powi(2)).exp(), 0.0, 1.0),
            0.01 * PI.sqrt(),
        );
        assert_close(integrate(|x| x * 1e-200, 0.0, 1e-50), 5e-301);
        // All of it is too small.
        let result = integral(&mut |_| Ok(exact(1e-200)), 0.0, 1e-200).unwrap();
        assert!(result.value == 0.0 && result.lost > 0.0, "{result:?}");
    }

    /// Subtracting nearly equal numbers leaves few correct digits. The exact values
    /// are from the power series.
    #[test]
    fn mth_16_integrals_of_inexact_functions_converge() {
        let h: f64 = 1e-3;
        for (f, expected) in [
            (
                (|x| 1.0 - x.cos()) as fn(f64) -> f64,
                h.powi(3) / 6.0 - h.powi(5) / 120.0,
            ),
            (
                |x| x.exp() - 1.0 - x,
                h.powi(3) / 6.0 + h.powi(4) / 24.0 + h.powi(5) / 120.0,
            ),
        ] {
            let mut calls = 0;
            let count = &mut |x| {
                calls += 1;
                Ok(exact(f(x)))
            };
            let value = integral(count, 0.0, h).unwrap().value;
            assert!((value / expected - 1.0).abs() < 1e-9, "{value} {expected}");
            assert!(calls < 10_000, "{calls}");
        }
        // With too few correct digits left, it is still an error.
        let lost = integral(&mut |x: f64| Ok(exact(1.0 - x.cos())), 0.0, 1e-6);
        assert_eq!(lost.unwrap_err().code, ErrorCode::NoConvergence);
    }

    #[test]
    fn mth_16_an_integral_of_zero_converges() {
        assert_eq!(integrate(|_| 0.0, 0.0, 1.0), 0.0);
        assert!(integrate(f64::sin, 0.0, 2.0 * PI).abs() < 1e-14);
    }

    #[test]
    fn mth_16_integrals_that_do_not_converge_are_errors() {
        let all = [
            ((|x| 1.0 / x) as fn(f64) -> f64, 0.0, 1.0),
            (|x| 1.0 / x, -1.0, 2.0),
            (|x| 1.0 / (x * x), -1.0, 1.0),
            (|x| (1e7 * x).sin().signum(), 0.0, 1.0),
            (|x| x.powf(-0.999), 0.0, 1.0),
            (|x| x.powf(-1.001), 0.0, 1.0),
        ];
        for (index, (f, from, to)) in all.into_iter().enumerate() {
            let result = integral(&mut |x| Ok(exact(f(x))), from, to);
            let error = result.expect_err(&index.to_string());
            assert_eq!(error.code, ErrorCode::NoConvergence);
        }
    }

    #[test]
    fn mth_16_long_sums_keep_small_terms() {
        let values = [1e16, 1.0, 1.0, -1e16];
        assert_eq!(compensated_sum(values.into_iter()), 2.0);
        let tenths = std::iter::repeat_n(0.1, 10_000_000);
        assert_eq!(compensated_sum(tenths), 1e6);
        assert_eq!(
            compensated_sum([f64::MAX, f64::MAX].into_iter()),
            f64::INFINITY
        );
    }

    fn solve(f: fn(f64) -> f64, from: f64, to: f64) -> Result<f64, MathError> {
        root(&mut |x| Ok(f(x)), from, to)
    }

    #[test]
    fn mth_16_roots_match_exact_values() {
        assert_close(solve(|x| x * x - 2.0, 0.0, 5.0).unwrap(), 2f64.sqrt());
        assert_close(solve(|x| x * x - 2.0, 5.0, 0.0).unwrap(), 2f64.sqrt());
        assert_close(solve(f64::cos, 0.0, 3.0).unwrap(), PI / 2.0);
        assert_close(
            solve(|x| x.exp() - 1e10, -1.0, 100.0).unwrap(),
            1e10f64.ln(),
        );
        // Far smaller than the interval.
        assert_close(solve(|x| x - 1e-9, -1.0, 1e3).unwrap(), 1e-9);
        assert_close(solve(|x| x.powi(3) - 1e-30, -1.0, 2.0).unwrap(), 1e-10);
        assert_eq!(solve(|x| x.powi(3), -1.0, 2.0), Ok(0.0));
        // At the ends.
        assert_eq!(solve(|x| x, 0.0, 1.0), Ok(0.0));
        assert_eq!(solve(|x| x - 1.0, 0.0, 1.0), Ok(1.0));
    }

    #[test]
    fn mth_16_a_missing_root_is_an_error() {
        for (f, part) in [
            ((|x| x * x + 1.0) as fn(f64) -> f64, "same sign"),
            (|x| 1.0 / (x - 0.3), "jumps, or is infinite"),
            (|x| (x - 0.3).signum(), "jumps, or is infinite"),
            (|x| 1.0 / (x - 0.3).cbrt(), "jumps, or is infinite"),
            (
                |x| x - 0.3 + 0.01 * (x - 0.3).signum(),
                "jumps, or is infinite",
            ),
            (|x| (x - 0.3).signum() * (1.0 + x), "jumps, or is infinite"),
        ] {
            let error = solve(f, 0.0, 1.0).unwrap_err();
            assert_eq!(error.code, ErrorCode::NoConvergence);
            assert!(error.message.contains(part), "{error}");
        }
    }

    proptest! {
        #[test]
        fn mth_16_integrals_of_polynomials_are_exact(
            a in -10f64..10.0, b in -10f64..10.0, from in -5f64..5.0, width in 0.1f64..10.0,
        ) {
            let to = from + width;
            let value = integral(&mut |x| Ok(exact(a * x * x + b)), from, to).unwrap().value;
            let antiderivative = |x: f64| a * x.powi(3) / 3.0 + b * x;
            let scale = a.abs() * (from.abs().powi(3) + to.abs().powi(3)) + b.abs() * 20.0 + 1e-3;
            prop_assert!((value - (antiderivative(to) - antiderivative(from))).abs() <= 1e-13 * scale);
        }

        /// Such a function is still far from zero at the numbers next to its root.
        #[test]
        fn mth_16_a_root_where_the_function_is_steep_is_found(
            x in 0.001f64..0.999, index in 2i32..8, scale in 1e-6f64..1e6,
        ) {
            let power = 1.0 / f64::from(index);
            let f = |t: f64| scale * (t - x).abs().powf(power).copysign(t - x);
            let found = root(&mut |t| Ok(f(t)), 0.0, 1.0);
            prop_assert!(found.is_ok_and(|found| (found - x).abs() <= 1e-15), "{x} {index}");
        }

        #[test]
        fn mth_16_a_jump_is_no_root(x in 0.001f64..0.999, slope in -1f64..1.0) {
            let f = |t: f64| (1.0 + slope * (t - x)).copysign(t - x);
            prop_assert!(root(&mut |t| Ok(f(t)), 0.0, 1.0).is_err());
        }

        #[test]
        fn mth_16_a_root_of_a_cubic_is_found(x in -100f64..100.0, scale in 1e-6f64..1e6) {
            let f = |t: f64| scale * ((t - x) + (t - x).powi(3));
            let found = root(&mut |t| Ok(f(t)), -101.0, 102.0).unwrap();
            prop_assert!((found - x).abs() <= 1e-13 * x.abs().max(1e-3), "{found} {x}");
        }
    }
}
