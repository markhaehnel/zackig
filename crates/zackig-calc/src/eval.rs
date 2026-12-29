use crate::{
    CalcError, EvalContext, Number, Outcome, Value,
    parser::{Binary, Instruction},
};

struct Operand {
    value: Number,
    percent: bool,
}

impl Operand {
    fn new(value: Number) -> Self {
        Self {
            value,
            percent: false,
        }
    }
    fn apply(self, op: Binary, rhs: Self, precision: usize) -> Result<Number, CalcError> {
        match op {
            Binary::Of | Binary::Off => {
                if !self.percent {
                    return Err(CalcError::Syntax);
                }
                let factor = if op == Binary::Off {
                    Number::Exact(1.into()).binary(Binary::Sub, self.value, precision)?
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
            Instruction::Push(x) => Operand::new(Number::Exact(x)),
            Instruction::Negate => {
                let x = stack.pop().ok_or(CalcError::Syntax)?;
                Operand {
                    value: x.value.negate(),
                    percent: x.percent,
                }
            }
            Instruction::Percent => {
                let x = stack.pop().ok_or(CalcError::Syntax)?;
                Operand {
                    value: x
                        .value
                        .binary(Binary::Div, Number::Exact(100.into()), precision)?,
                    percent: true,
                }
            }
            Instruction::Call(f) => {
                let x = stack.pop().ok_or(CalcError::Syntax)?;
                Operand::new(x.value.function(f, precision)?)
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
    let value = stack.pop().ok_or(CalcError::Syntax)?.value.rendered()?;
    Ok(Value::Scalar(value))
}
