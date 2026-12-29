mod catalog;

use crate::{CalcError, Number, Value, parser::Binary};
use dashu_ratio::RBig;

type Dimensions = [i8; 4];
type Ratio = (i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    symbol: &'static str,
    dimensions: Dimensions,
    scale: Ratio,
    offset: Option<Ratio>,
}

impl Unit {
    pub fn symbol(self) -> String {
        if !self.symbol.is_empty() {
            return self.symbol.to_owned();
        }
        ["m", "kg", "s", "b"]
            .into_iter()
            .zip(self.dimensions)
            .filter_map(|(name, n)| match n {
                0 => None,
                1 => Some(name.to_string()),
                _ => Some(format!("{name}^{n}")),
            })
            .collect::<Vec<_>>()
            .join("·")
    }
}

#[derive(Debug, Clone)]
pub struct Quantity {
    pub magnitude: Number,
    pub unit: Unit,
    /// Preserve the user's explicit duration conversion for plain copy.
    pub(crate) explicit_time: bool,
}

// Copy preferences do not change the mathematical quantity.
impl PartialEq for Quantity {
    fn eq(&self, other: &Self) -> bool {
        self.magnitude == other.magnitude && self.unit == other.unit
    }
}

fn ratio((n, d): Ratio) -> Number {
    Number::Exact(RBig::from_parts(n.into(), (d as u64).into()))
}

impl Quantity {
    pub(crate) fn new(magnitude: Number, unit: Unit, precision: usize) -> Result<Self, CalcError> {
        let q = Self {
            magnitude,
            unit,
            explicit_time: false,
        };
        if unit.offset.is_some() {
            let negative = match q.base(precision)? {
                Number::Exact(n) => n < RBig::ZERO,
                Number::Approx(n) => n < dashu_float::DBig::ZERO,
            };
            if negative {
                return Err(CalcError::Domain);
            }
        }
        Ok(q)
    }

    fn base(&self, precision: usize) -> Result<Number, CalcError> {
        let mut x = self.magnitude.clone();
        if let Some(offset) = self.unit.offset {
            x = x.binary(Binary::Add, ratio(offset), precision)?;
        }
        x.binary(Binary::Mul, ratio(self.unit.scale), precision)
    }

    pub fn convert(&self, target: Unit) -> Result<Self, CalcError> {
        if self.unit.dimensions != target.dimensions
            || self.unit.offset.is_some() != target.offset.is_some()
        {
            return Err(CalcError::Dimensions);
        }
        let precision = match &self.magnitude {
            Number::Exact(_) => 0,
            Number::Approx(n) => n.precision(),
        };
        let mut magnitude =
            self.base(precision)?
                .binary(Binary::Div, ratio(target.scale), precision)?;
        if let Some(offset) = target.offset {
            magnitude = magnitude.binary(Binary::Sub, ratio(offset), precision)?;
        }
        Ok(Self {
            magnitude,
            unit: target,
            explicit_time: target.is_time(),
        })
    }

    pub(crate) fn plain_hours(&self) -> Result<Option<Number>, CalcError> {
        if self.unit.is_time() && !self.explicit_time && self.unit.symbol != "h" {
            return Ok(Some(self.convert(Unit::parse("h").unwrap())?.magnitude));
        }
        Ok(None)
    }

    pub(crate) fn linear(&self) -> Result<(), CalcError> {
        if self.unit.offset.is_some() {
            Err(CalcError::Dimensions)
        } else {
            Ok(())
        }
    }

    fn product(value: Number, dimensions: Dimensions) -> Value {
        if dimensions == [0; 4] {
            Value::Scalar(value)
        } else {
            Value::Quantity(Self {
                magnitude: value,
                unit: Unit::base(dimensions),
                explicit_time: false,
            })
        }
    }

    pub(crate) fn binary(
        self,
        op: Binary,
        rhs: Self,
        precision: usize,
    ) -> Result<Value, CalcError> {
        self.linear()?;
        rhs.linear()?;
        match op {
            Binary::Add | Binary::Sub => {
                let rhs = rhs.convert(self.unit)?;
                Ok(Value::Quantity(Self {
                    magnitude: self.magnitude.binary(op, rhs.magnitude, precision)?,
                    ..self
                }))
            }
            Binary::Mul | Binary::Div => {
                let mut dimensions = self.unit.dimensions;
                for (a, b) in dimensions.iter_mut().zip(rhs.unit.dimensions) {
                    *a = if op == Binary::Mul {
                        a.checked_add(b)
                    } else {
                        a.checked_sub(b)
                    }
                    .ok_or(CalcError::Limit)?;
                }
                Ok(Self::product(
                    self.base(precision)?
                        .binary(op, rhs.base(precision)?, precision)?,
                    dimensions,
                ))
            }
            _ => Err(CalcError::Dimensions),
        }
    }

    pub(crate) fn scale(
        mut self,
        op: Binary,
        scalar: Number,
        precision: usize,
    ) -> Result<Value, CalcError> {
        self.linear()?;
        match op {
            Binary::Mul | Binary::Div => {
                self.magnitude = self.magnitude.binary(op, scalar, precision)?;
                Ok(Value::Quantity(self))
            }
            Binary::Pow => {
                let Number::Exact(n) = &scalar else {
                    return Err(CalcError::Domain);
                };
                let power = i8::try_from(n.numerator()).map_err(|_| CalcError::Limit)?;
                let mut dimensions = self.unit.dimensions;
                for d in &mut dimensions {
                    *d = d.checked_mul(power).ok_or(CalcError::Limit)?;
                }
                Ok(Self::product(
                    self.base(precision)?.binary(op, scalar, precision)?,
                    dimensions,
                ))
            }
            _ => Err(CalcError::Dimensions),
        }
    }

    pub(crate) fn reciprocal(self, scalar: Number, precision: usize) -> Result<Value, CalcError> {
        self.linear()?;
        let mut dimensions = self.unit.dimensions;
        for d in &mut dimensions {
            *d = d.checked_neg().ok_or(CalcError::Limit)?;
        }
        Ok(Self::product(
            scalar.binary(Binary::Div, self.base(precision)?, precision)?,
            dimensions,
        ))
    }
}
