use crate::{
    CalcError, EvalContext, Money, Number, Outcome, Quantity, Value,
    parser::{Binary, Instruction},
};

impl Value {
    pub(crate) fn is_temporal(&self) -> bool {
        matches!(
            self,
            Self::Clock(_) | Self::Date(_) | Self::Zoned(_) | Self::Duration(_)
        )
    }

    fn scalar(self) -> Result<Number, CalcError> {
        match self {
            Value::Scalar(n) => Ok(n),
            _ => Err(CalcError::Dimensions),
        }
    }

    fn binary(self, op: Binary, rhs: Value, precision: usize) -> Result<Value, CalcError> {
        match (self, rhs) {
            (Self::Scalar(a), Self::Scalar(b)) => a.binary(op, b, precision).map(Self::Scalar),
            (Self::Money(mut a), Self::Money(b))
                if a.code == b.code && matches!(op, Binary::Add | Binary::Sub) =>
            {
                a.include(&b);
                a.amount = a.amount.binary(op, b.amount, precision)?;
                Ok(Self::Money(a))
            }
            (Self::Scalar(n), Self::Money(m)) if op == Binary::Mul => {
                Self::Money(m).binary(op, Self::Scalar(n), precision)
            }
            (Self::Money(mut m), Self::Scalar(n)) if matches!(op, Binary::Mul | Binary::Div) => {
                m.amount = m.amount.binary(op, n, precision)?;
                Ok(Self::Money(m))
            }
            (Self::Quantity(a), Self::Quantity(b)) => a.binary(op, b, precision),
            (Self::Quantity(q), Self::Scalar(n)) => q.scale(op, n, precision),
            (Self::Scalar(n), Self::Quantity(q)) => match op {
                Binary::Mul => q.scale(op, n, precision),
                Binary::Div => q.reciprocal(n, precision),
                _ => Err(CalcError::Dimensions),
            },
            _ => Err(CalcError::Dimensions),
        }
    }
}

struct Operand {
    value: Value,
    percent: bool,
}

impl Operand {
    fn new(value: Value) -> Self {
        Self {
            value,
            percent: false,
        }
    }
    fn apply(self, op: Binary, rhs: Self, precision: usize) -> Result<Value, CalcError> {
        match op {
            Binary::Of | Binary::Off => {
                if !self.percent {
                    return Err(CalcError::Syntax);
                }
                let factor = if op == Binary::Off {
                    Value::Scalar(Number::Exact(1.into())).binary(
                        Binary::Sub,
                        self.value,
                        precision,
                    )?
                } else {
                    self.value
                };
                factor.binary(Binary::Mul, rhs.value, precision)
            }
            Binary::Add | Binary::Sub if rhs.percent => {
                let delta = self
                    .value
                    .clone()
                    .binary(Binary::Mul, rhs.value, precision)?;
                self.value.binary(op, delta, precision)
            }
            _ => self.value.binary(op, rhs.value, precision),
        }
    }
}

pub(crate) fn run(program: Vec<Instruction>, ctx: &EvalContext) -> Result<Value, Outcome> {
    let mut stack: Vec<Operand> = Vec::new();
    let precision = ctx.working_precision();
    for instruction in program {
        ctx.check()?;
        let operand = match instruction {
            Instruction::Recall(reference) => Operand::new(reference.resolve(ctx)?.clone()),
            Instruction::Push(x) => Operand::new(Value::Scalar(Number::Exact(x))),
            Instruction::Denominate(code) => {
                let x = stack.pop().ok_or(CalcError::Syntax)?.value.scalar()?;
                Operand::new(Value::Money(Money::new(x, code)))
            }
            Instruction::Exchange(code) => {
                let Value::Money(m) = stack.pop().ok_or(CalcError::Syntax)?.value else {
                    return Err(CalcError::Dimensions.into());
                };
                let table = ctx.rates.as_ref().ok_or(CalcError::RateUnavailable)?;
                let mut converted = table.convert(&m.amount, m.code, code)?;
                converted.include(&m);
                Operand::new(Value::Money(converted))
            }
            Instruction::Attach(unit) => {
                let x = stack.pop().ok_or(CalcError::Syntax)?.value.scalar()?;
                Operand::new(Value::Quantity(Quantity::new(x, unit, precision)?))
            }
            Instruction::Convert(unit) => {
                let Value::Quantity(q) = stack.pop().ok_or(CalcError::Syntax)?.value else {
                    return Err(CalcError::Dimensions.into());
                };
                Operand::new(Value::Quantity(q.convert(unit)?))
            }
            Instruction::Negate => {
                let mut x = stack.pop().ok_or(CalcError::Syntax)?;
                x.value = match x.value {
                    Value::Scalar(n) => Value::Scalar(n.negate()),
                    Value::Money(mut m) => {
                        m.amount = m.amount.negate();
                        Value::Money(m)
                    }
                    Value::Quantity(q) => {
                        let mut negated = Quantity::new(q.magnitude.negate(), q.unit, precision)?;
                        negated.explicit_time = q.explicit_time;
                        Value::Quantity(negated)
                    }
                    _ => return Err(CalcError::Dimensions.into()),
                };
                x
            }
            Instruction::Percent => {
                let x = stack.pop().ok_or(CalcError::Syntax)?;
                Operand {
                    value: Value::Scalar(x.value.scalar()?.binary(
                        Binary::Div,
                        Number::Exact(100.into()),
                        precision,
                    )?),
                    percent: true,
                }
            }
            Instruction::Call(f) => {
                let x = stack.pop().ok_or(CalcError::Syntax)?;
                Operand::new(Value::Scalar(x.value.scalar()?.function(f, precision)?))
            }
            Instruction::Apply(op) => {
                let rhs = stack.pop().ok_or(CalcError::Syntax)?;
                let lhs = stack.pop().ok_or(CalcError::Syntax)?;
                Operand::new(lhs.apply(op, rhs, precision)?)
            }
        };
        stack.push(operand)
    }
    ctx.check()?;
    Ok(match stack.pop().ok_or(CalcError::Syntax)?.value {
        Value::Scalar(n) => Value::Scalar(n.rendered(ctx.precision)?),
        Value::Money(mut m) => {
            m.amount = m.amount.rendered(ctx.precision)?;
            Value::Money(m)
        }
        Value::Quantity(mut q) => {
            if let Some(hours) = q.plain_hours()? {
                hours.rendered(ctx.precision)?;
            }
            q.magnitude = q.magnitude.rendered(ctx.precision)?;
            Value::Quantity(q)
        }
        value => value,
    })
}
