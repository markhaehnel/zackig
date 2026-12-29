use crate::{
    CalcError,
    parser::{Binary, Function},
};
use dashu_base::{BitTest, SquareRootRem, UnsignedAbs};
use dashu_float::DBig;
use dashu_int::{IBig, UBig};
use dashu_ratio::RBig;
use std::sync::LazyLock;

const MAX_BITS: usize = 32768;
const MAX_DIGITS: usize = 4096;
static OUTPUT_LIMIT: LazyLock<UBig> = LazyLock::new(|| UBig::from(10u8).pow(MAX_DIGITS));

#[derive(Clone, Debug, PartialEq)]
pub enum Number {
    Exact(RBig),
    /// Decimal FBig with guard digits retained for subsequent operations.
    Approx(DBig),
}

fn bits(x: &RBig) -> usize {
    x.numerator().bit_len().max(x.denominator().bit_len())
}

impl Number {
    pub(crate) fn checked(self) -> Result<Self, CalcError> {
        let large = match &self {
            Self::Exact(x) => bits(x) > MAX_BITS,
            Self::Approx(x) => {
                (x.repr().exponent() + x.digits() as isize).unsigned_abs() > MAX_DIGITS
            }
        };
        if large {
            Err(CalcError::Limit)
        } else {
            Ok(self)
        }
    }

    pub(crate) fn rendered(self, precision: u8) -> Result<Self, CalcError> {
        if let Self::Exact(x) = &self
            && bits(x) > MAX_DIGITS * 3
        {
            let magnitude = x.numerator().unsigned_abs();
            if magnitude >= &*OUTPUT_LIMIT * x.denominator()
                || &magnitude * &*OUTPUT_LIMIT < *x.denominator()
            {
                return Err(CalcError::Limit);
            }
        }
        // A magnitude check alone misses leading fractional zeros and
        // rounding carries. Check the expanded digits on the worker.
        if !matches!(&self, Self::Exact(x) if x.denominator() == &UBig::ONE) {
            let (rounded, _) = crate::format::rounded(&self, precision);
            let exponent = rounded.repr().exponent();
            let integer = (rounded.digits() as isize + exponent).max(1);
            if integer - exponent.min(0) > MAX_DIGITS as isize {
                return Err(CalcError::Limit);
            }
        }
        Ok(self)
    }

    fn decimal(self, precision: usize) -> DBig {
        match self {
            Self::Exact(x) => x.to_float(precision).value(),
            Self::Approx(x) => x.with_precision(precision).value(),
        }
    }

    fn zero(&self) -> bool {
        match self {
            Self::Exact(x) => x.is_zero(),
            Self::Approx(x) => x == &DBig::ZERO,
        }
    }

    pub(crate) fn negate(self) -> Self {
        match self {
            Self::Exact(x) => Self::Exact(-x),
            Self::Approx(x) => Self::Approx(-x),
        }
    }

    fn power(self, exponent: Self) -> Result<Self, CalcError> {
        let Self::Exact(e) = exponent else {
            return Err(CalcError::Domain);
        };
        if e.denominator() != &UBig::ONE {
            return Err(CalcError::Domain);
        }
        let n = isize::try_from(e.numerator()).map_err(|_| CalcError::Limit)?;
        if n.unsigned_abs() > MAX_BITS {
            return Err(CalcError::Limit);
        }
        if self.zero() && n <= 0 {
            return Err(CalcError::Domain);
        }
        match self {
            Self::Exact(x) => {
                if bits(&x) * n.unsigned_abs() > MAX_BITS {
                    return Err(CalcError::Limit);
                }
                Self::Exact(x.pow(n))
            }
            Self::Approx(x) => Self::Approx(x.powi(IBig::from(n))),
        }
        .checked()
    }

    pub(crate) fn binary(self, op: Binary, rhs: Self, precision: usize) -> Result<Self, CalcError> {
        if op == Binary::Pow {
            return self.power(rhs);
        }
        if op == Binary::Div && rhs.zero() {
            return Err(CalcError::DivisionByZero);
        }
        match (self, rhs) {
            (Self::Exact(a), Self::Exact(b)) => Self::Exact(match op {
                Binary::Add => a + b,
                Binary::Sub => a - b,
                Binary::Mul => a * b,
                Binary::Div => a / b,
                _ => return Err(CalcError::Syntax),
            }),
            (a, b) => {
                let (a, b) = (a.decimal(precision), b.decimal(precision));
                Self::Approx(match op {
                    Binary::Add => a + b,
                    Binary::Sub => a - b,
                    Binary::Mul => a * b,
                    Binary::Div => a / b,
                    _ => return Err(CalcError::Syntax),
                })
            }
        }
        .checked()
    }

    pub(crate) fn function(self, f: Function, precision: usize) -> Result<Self, CalcError> {
        if let Self::Exact(x) = &self
            && f == Function::Sqrt
            && x >= &RBig::ZERO
        {
            let (n, n_rem) = x.numerator().unsigned_abs().sqrt_rem();
            let (d, d_rem) = x.denominator().sqrt_rem();
            if n_rem.is_zero() && d_rem.is_zero() {
                return Ok(Self::Exact(RBig::from_parts(n.into(), d)));
            }
        }
        let x = self.decimal(precision);
        let value = match f {
            Function::Sqrt if x >= DBig::ZERO => x.sqrt(),
            Function::Ln if x > DBig::ZERO => x.ln(),
            Function::Log10 if x > DBig::ZERO => x.log10(),
            Function::Sin | Function::Cos | Function::Tan => {
                // Phase information would be lost rounding a large argument.
                if x.repr().exponent() + x.digits() as isize > 12 {
                    return Err(CalcError::Limit);
                }
                match f {
                    Function::Sin => x.sin(),
                    Function::Cos => x.cos(),
                    _ => x.tan(),
                }
            }
            _ => return Err(CalcError::Domain),
        };
        Self::Approx(value).checked()
    }
}
