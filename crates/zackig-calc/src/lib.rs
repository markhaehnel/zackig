mod currency;
mod currency_input;
pub use currency::{Code, Money, RateTable};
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

/// The original editor text protects bytes 0..text.len(). A range
/// alone cannot detect an accidentally mismatched worker snapshot.
#[derive(Debug, Clone)]
pub struct BoundOperand {
    pub text: String,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub struct EvalContext {
    pub currency_enabled: bool,
    pub rates: Option<Arc<RateTable>>,
    pub ans: Option<Value>,
    pub prefix: Option<BoundOperand>,
    pub precision: u8,
    pub now: jiff::Zoned,
    pub cities: Cities,
    pub cancelled: Arc<AtomicBool>,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self {
            currency_enabled: false,
            rates: None,
            ans: None,
            prefix: None,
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
    Money(Money),
    Quantity(Quantity),
    Clock(Clock),
    Date(jiff::civil::Date),
    Duration(jiff::SignedDuration),
    Zoned(jiff::Zoned),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum CalcError {
    RateUnavailable,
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
            let mut input = input;
            let prefix = ctx
                .prefix
                .as_ref()
                .filter(|p| !p.text.is_empty() && input.starts_with(&p.text));
            if let Some(p) = prefix {
                input = input[p.text.len()..].trim();
                if p.value.is_temporal() {
                    return time::resume(p.value.clone(), input, ctx);
                }
            } else {
                input = input.trim();
                if parser::starts_time(input) {
                    return time::evaluate(input, ctx);
                }
                if let Some(ans) = ctx.ans.as_ref().filter(|v| v.is_temporal())
                    && input
                        .get(..3)
                        .is_some_and(|s| s.eq_ignore_ascii_case("ans"))
                    && !input[3..].starts_with(|c: char| c.is_ascii_alphanumeric())
                {
                    return time::resume(ans.clone(), input[3..].trim(), ctx);
                }
            }
            let mut tokens = lexer::lex(input, ctx.currency_enabled)?;
            if prefix.is_some() {
                tokens.insert(0, lexer::Token::Bound);
            }
            if ctx.currency_enabled {
                currency_input::normalize(&mut tokens, ctx);
            }
            eval::run(parser::parse(tokens, ctx)?, ctx)
        })
        .map(Outcome::Value)
        .unwrap_or_else(|outcome| outcome)
}
