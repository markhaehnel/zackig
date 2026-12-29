mod format;
pub use format::{FormatOptions, Formats, format_value};
mod eval;
mod lexer;
mod number;
mod parser;
mod time;
mod units;
mod zones;
pub use time::Clock;
pub use units::{Quantity, Unit};
pub use zones::{Cities, resolve_city};

pub use number::Number;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone)]
pub struct EvalContext {
    pub precision: u8,
    pub now: jiff::Zoned,
    pub cities: Cities,
    pub cancelled: Arc<AtomicBool>,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self {
            precision: 10,
            now: jiff::Zoned::now(),
            cities: zones::CITIES,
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
    Clock(Clock),
    Date(jiff::civil::Date),
    Duration(jiff::SignedDuration),
    Zoned(jiff::Zoned),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum CalcError {
    Syntax,
    Grouping,
    DivisionByZero,
    Domain,
    Dimensions,
    AmbiguousUnit,
    UnknownCity,
    AmbiguousTime,
    NonexistentTime,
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
        .and_then(|_| {
            let input = input.trim();
            if parser::starts_time(input) {
                time::evaluate(input, ctx)
            } else {
                eval::run(parser::parse(lexer::lex(input)?)?, ctx)
            }
        })
        .map(Outcome::Value)
        .unwrap_or_else(|outcome| outcome)
}
