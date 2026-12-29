mod eval;
mod lexer;
mod number;
mod parser;
mod units;
pub use units::{Quantity, Unit};

pub use number::Number;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone)]
pub struct EvalContext {
    pub precision: u8,
    pub cancelled: Arc<AtomicBool>,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self {
            precision: 10,
            cancelled: Arc::default(),
        }
    }
}

impl EvalContext {
    fn check(&self) -> Result<(), Outcome> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err(Outcome::Incomplete)
        } else {
            Ok(())
        }
    }
    fn working_precision(&self) -> usize {
        usize::from(self.precision.clamp(1, 100)) + 16
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    NoMatch,
    Incomplete,
    Invalid(CalcError),
    Value(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Scalar(Number),
    Quantity(Quantity),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum CalcError {
    Syntax,
    Grouping,
    DivisionByZero,
    Domain,
    Dimensions,
    AmbiguousUnit,
    Limit,
}

impl From<CalcError> for Outcome {
    fn from(error: CalcError) -> Self {
        Self::Invalid(error)
    }
}

pub fn evaluate(input: &str, ctx: &EvalContext) -> Outcome {
    if input.len() > 4096 {
        return CalcError::Limit.into();
    }
    ctx.check()
        .and_then(|_| lexer::lex(input))
        .and_then(parser::parse)
        .and_then(|program| eval::run(program, ctx))
        .map(Outcome::Value)
        .unwrap_or_else(|outcome| outcome)
}
