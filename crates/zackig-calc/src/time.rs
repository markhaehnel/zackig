use crate::{
    CalcError, EvalContext, Number, Outcome, Quantity, Unit, Value, lexer::literal,
    parser::starts_clock, zones,
};
use dashu_int::UBig;
use dashu_ratio::RBig;
use jiff::{SignedDuration, Span, civil::Time, tz::AmbiguousOffset};
use std::fmt;

const SECOND: i128 = 1_000_000_000;
const DAY: i128 = 86400 * SECOND;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub time: Time,
    pub day_offset: i64,
}

impl Clock {
    fn nanos(self) -> i128 {
        i128::from(self.day_offset) * DAY + self.time.duration_since(Time::midnight()).as_nanos()
    }
    fn shift(self, delta: SignedDuration) -> Self {
        Self {
            time: self.time.wrapping_add(delta),
            day_offset: (self.nanos() + delta.as_nanos()).div_euclid(DAY) as i64,
        }
    }
}

impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.time.second() == 0 && self.time.subsec_nanosecond() == 0 {
            write!(f, "{:02}:{:02}", self.time.hour(), self.time.minute())?;
        } else {
            write!(f, "{}", self.time)?;
        }
        if self.day_offset != 0 {
            let suffix = if self.day_offset.unsigned_abs() == 1 {
                ""
            } else {
                "s"
            };
            write!(f, " ({:+} day{suffix})", self.day_offset)?;
        }
        Ok(())
    }
}

fn take<'a>(input: &mut &'a str, predicate: impl Fn(char) -> bool) -> &'a str {
    let tail = input.trim_start_matches(predicate);
    let head = &input[..input.len() - tail.len()];
    *input = tail;
    head
}

// Preserve signs inside IANA identifiers (Etc/GMT+5, Port-au-Prince).
fn zone_name<'a>(input: &mut &'a str) -> &'a str {
    let original = *input;
    while !input.is_empty() && !input.starts_with(['+', '-']) {
        let word = input.split_whitespace().next().unwrap();
        if matches!(word, "in" | "to") || matches!(*input, "i" | "t") {
            break;
        }
        if word.contains('/') {
            *input = &input[word.len()..];
        } else {
            take(input, |c| !c.is_whitespace() && c != '+' && c != '-');
        }
        *input = input.trim_start();
    }
    original[..original.len() - input.len()].trim_end()
}

fn zone(name: &str, tail: &str, ctx: &EvalContext) -> Result<jiff::tz::TimeZone, Outcome> {
    match zones::resolve(name, ctx.cities) {
        Err(_)
            if tail.is_empty()
                && ctx.cities.iter().any(|(city, _)| {
                    city.get(..name.len())
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
                        && city.len() > name.len()
                }) =>
        {
            Err(Outcome::Incomplete)
        }
        result => result.map_err(Into::into),
    }
}

fn clock(input: &mut &str, ctx: &EvalContext) -> Result<Value, Outcome> {
    let (hour, tail) = input.split_once(':').ok_or(CalcError::Syntax)?;
    *input = tail;
    let minute = take(input, |c| c.is_ascii_digit());
    if hour.len() > 2 || minute.len() > 2 {
        return Err(CalcError::Domain.into());
    }
    if minute.len() < 2 {
        return Err(Outcome::Incomplete);
    }
    let time = Time::new(
        hour.parse().map_err(|_| CalcError::Syntax)?,
        minute.parse().map_err(|_| CalcError::Syntax)?,
        0,
        0,
    )
    .map_err(|_| CalcError::Domain)?;
    *input = input.trim_start();
    let name = zone_name(input);
    if name.is_empty() {
        return Ok(Value::Clock(Clock {
            time,
            day_offset: 0,
        }));
    }
    let zone = zone(name, input, ctx)?;
    let local = zone.to_ambiguous_zoned(ctx.now.date().to_datetime(time));
    match local.offset() {
        AmbiguousOffset::Gap { .. } => Err(CalcError::NonexistentTime.into()),
        AmbiguousOffset::Fold { .. } => Err(CalcError::AmbiguousTime.into()),
        AmbiguousOffset::Unambiguous { .. } => Ok(Value::Zoned(
            local.unambiguous().map_err(|_| CalcError::Domain)?,
        )),
    }
}

fn unit(name: &str) -> Result<Unit, Outcome> {
    let unit = Unit::parse(if name == "m" { "min" } else { name }).ok_or(Outcome::Incomplete)?;
    if !unit.is_time() {
        return Err(CalcError::Dimensions.into());
    }
    Ok(unit)
}

fn shift(value: Value, input: &mut &str, subtract: bool) -> Result<Value, Outcome> {
    let text = take(input, |c| c.is_ascii_digit() || matches!(c, '.' | ','));
    if text.is_empty() {
        return Err(CalcError::Syntax.into());
    }
    let amount = literal(text)?;
    *input = input.trim_start();
    let unit = unit(take(input, |c| c.is_ascii_alphabetic()))?;
    *input = input.trim_start();
    let q = Quantity {
        explicit_time: false,
        magnitude: Number::Exact(if subtract { -amount } else { amount }),
        unit,
    };
    if let Value::Date(date) = value {
        if !matches!(unit.symbol().as_str(), "d" | "wk") {
            return Err(CalcError::Dimensions.into());
        }
        let days = exact_integer(q, "d", 1)?;
        let span = Span::new().try_days(days).map_err(|_| CalcError::Limit)?;
        return Ok(Value::Date(
            date.checked_add(span).map_err(|_| CalcError::Limit)?,
        ));
    }
    let delta = SignedDuration::from_nanos(exact_integer(q, "s", SECOND as i64)?);
    Ok(match value {
        Value::Clock(c) => Value::Clock(c.shift(delta)),
        Value::Duration(d) => Value::Duration(d.checked_add(delta).ok_or(CalcError::Limit)?),
        Value::Zoned(z) => Value::Zoned(z.checked_add(delta).map_err(|_| CalcError::Limit)?),
        _ => return Err(CalcError::Dimensions.into()),
    })
}

fn exact_integer(q: Quantity, target: &str, scale: i64) -> Result<i64, CalcError> {
    let Number::Exact(x) = q.convert(Unit::parse(target).unwrap())?.magnitude else {
        return Err(CalcError::Domain);
    };
    let x = x * RBig::from(scale);
    if x.denominator() != &UBig::ONE {
        return Err(CalcError::Domain);
    }
    i64::try_from(x.numerator()).map_err(|_| CalcError::Limit)
}

fn difference(left: Value, right: Value, forward: bool) -> Result<Value, Outcome> {
    let elapsed = match (left, right) {
        (Value::Clock(start), Value::Clock(end)) => {
            let nanos = if forward {
                (end.nanos() - start.nanos()).rem_euclid(DAY)
            } else {
                start.nanos() - end.nanos()
            };
            SignedDuration::from_nanos_i128(nanos)
        }
        (Value::Zoned(start), Value::Zoned(end)) => {
            if forward {
                end.duration_since(&start)
            } else {
                start.duration_since(&end)
            }
        }
        _ => return Err(CalcError::Dimensions.into()),
    };
    Ok(Value::Duration(elapsed))
}

pub(crate) fn evaluate(mut input: &str, ctx: &EvalContext) -> Result<Value, Outcome> {
    let value = if let Some(tail) = input.strip_prefix("today") {
        input = tail.trim_start();
        Value::Date(ctx.now.date())
    } else {
        clock(&mut input, ctx)?
    };
    resume(value, input, ctx)
}

pub(crate) fn resume(
    mut value: Value,
    mut input: &str,
    ctx: &EvalContext,
) -> Result<Value, Outcome> {
    while !input.is_empty() {
        ctx.check()?;
        let op = take(&mut input, |c| c.is_ascii_alphabetic());
        let op = if op.is_empty() {
            let Some(sign) = input.get(..1).filter(|s| matches!(*s, "+" | "-")) else {
                return Err(CalcError::Syntax.into());
            };
            input = &input[1..];
            sign
        } else {
            op
        };
        input = input.trim_start();
        if input.is_empty() {
            return Err(Outcome::Incomplete);
        }
        value = match op {
            "to" if matches!(value, Value::Clock(_) | Value::Zoned(_))
                && input.len() <= 2
                && input.bytes().all(|b| b.is_ascii_digit())
                && matches!(input.parse::<u8>(), Ok(0..=23)) =>
            {
                return Err(Outcome::Incomplete);
            }
            "to" | "-" if starts_clock(input) => {
                difference(value, clock(&mut input, ctx)?, op == "to")?
            }
            "+" | "-" => shift(value, &mut input, op == "-")?,
            "in" | "to" => match value {
                Value::Zoned(z) => {
                    Value::Zoned(z.with_time_zone(zone(zone_name(&mut input), input, ctx)?))
                }
                Value::Duration(d) => {
                    let seconds = RBig::from_parts(d.as_nanos().into(), (SECOND as u64).into());
                    let q = Quantity {
                        explicit_time: false,
                        magnitude: Number::Exact(seconds),
                        unit: Unit::parse("s").unwrap(),
                    };
                    return Ok(Value::Quantity(q.convert(unit(input)?)?));
                }
                _ => return Err(CalcError::Dimensions.into()),
            },
            _ => return Err(Outcome::Incomplete),
        };
    }
    Ok(value)
}
