use crate::{
    CalcError, Code, EvalContext, Outcome, Unit, Value,
    lexer::{
        Token::{self, *},
        literal,
    },
};
use dashu_ratio::RBig;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Function {
    Sqrt,
    Sin,
    Cos,
    Tan,
    Ln,
    Log10,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Of,
    Off,
}
#[derive(Clone, Copy)]
pub(crate) enum Reference {
    Ans,
    Prefix,
}

impl Reference {
    pub(crate) fn resolve(self, ctx: &EvalContext) -> Result<&Value, Outcome> {
        match self {
            Self::Ans => ctx.ans.as_ref(),
            Self::Prefix => ctx.prefix.as_ref().map(|p| &p.value),
        }
        .filter(|value| ctx.currency_enabled || !matches!(value, Value::Money(_)))
        .ok_or(Outcome::Incomplete)
    }
}

pub(crate) enum Instruction {
    Recall(Reference),
    Push(RBig),
    Denominate(Code),
    Exchange(Code),
    Attach(Unit),
    Convert(Unit),
    Negate,
    Percent,
    Call(Function),
    Apply(Binary),
}

struct Parser<'a> {
    tokens: std::vec::IntoIter<Token<'a>>,
    program: Vec<Instruction>,
    ambiguous: Vec<usize>,
    currency_enabled: bool,
}

pub(crate) fn parse(
    tokens: Vec<Token<'_>>,
    ctx: &EvalContext,
) -> Result<Vec<Instruction>, Outcome> {
    if tokens.is_empty() {
        return Err(Outcome::NoMatch);
    }
    let mut parser = Parser {
        ambiguous: Vec::new(),
        currency_enabled: ctx.currency_enabled,
        tokens: tokens.into_iter(),
        program: Vec::new(),
    };
    let parsed = parser
        .expression(0, 0)
        .and_then(|_| match parser.tokens.next() {
            None => parser.resolve_m(ctx),
            Some(Word(_)) => Err(Outcome::NoMatch),
            _ => Err(CalcError::Syntax.into()),
        });
    // Once a measure was recognized, a partial word anywhere after it
    // must not make the launch worker learn the expression as an app.
    match parsed {
        Err(Outcome::NoMatch)
            if parser.program.iter().any(|i| {
                matches!(
                    i,
                    Instruction::Attach(_) | Instruction::Denominate(_) | Instruction::Recall(_)
                )
            }) =>
        {
            Err(Outcome::Incomplete)
        }
        _ => parsed.map(|_| parser.program),
    }
}

// Track just enough context to disambiguate m locally before a sum
// becomes an operand of another expression.
enum Measure {
    Scalar,
    Time,
    Other,
    Ambiguous(Vec<usize>),
}

impl Measure {
    fn compatible(self, rhs: Self, minutes: &mut Vec<usize>) -> Self {
        match (self, rhs) {
            (Self::Ambiguous(mut left), Self::Ambiguous(right)) => {
                left.extend(right);
                Self::Ambiguous(left)
            }
            (Self::Time, Self::Ambiguous(indices)) | (Self::Ambiguous(indices), Self::Time) => {
                minutes.extend(indices);
                Self::Time
            }
            (Self::Time, Self::Time) => Self::Time,
            _ => Self::Other,
        }
    }
}

impl Parser<'_> {
    fn resolve_m(&mut self, ctx: &EvalContext) -> Result<(), Outcome> {
        if self.ambiguous.is_empty() {
            return Ok(());
        }
        let mut ambiguous = self.ambiguous.iter().copied().peekable();
        let mut minutes = Vec::new();
        let mut stack: Vec<Measure> = Vec::new();
        for (index, instruction) in self.program.iter().enumerate() {
            match instruction {
                Instruction::Attach(unit) | Instruction::Convert(unit) => {
                    let measure = if ambiguous.next_if_eq(&index).is_some() {
                        Measure::Ambiguous(vec![index])
                    } else if unit.is_time() {
                        Measure::Time
                    } else {
                        Measure::Other
                    };
                    let prior = stack.pop().ok_or(CalcError::Syntax)?;
                    stack.push(if matches!(instruction, Instruction::Convert(_)) {
                        prior.compatible(measure, &mut minutes)
                    } else {
                        measure
                    });
                }
                Instruction::Denominate(_) | Instruction::Exchange(_) => {
                    *stack.last_mut().ok_or(CalcError::Syntax)? = Measure::Other;
                }
                Instruction::Recall(reference) => stack.push(match reference.resolve(ctx)? {
                    Value::Scalar(_) => Measure::Scalar,
                    Value::Quantity(q) if q.unit.is_time() => Measure::Time,
                    _ => Measure::Other,
                }),
                Instruction::Push(_) => stack.push(Measure::Scalar),
                Instruction::Apply(op) => {
                    let right = stack.pop().ok_or(CalcError::Syntax)?;
                    let left = stack.pop().ok_or(CalcError::Syntax)?;
                    stack.push(match (op, left, right) {
                        (_, Measure::Scalar, Measure::Scalar) => Measure::Scalar,
                        // A scalar factor or relative percentage preserves the unit.
                        // Evaluation still rejects addition of a plain scalar.
                        (
                            Binary::Mul | Binary::Div | Binary::Add | Binary::Sub,
                            measure,
                            Measure::Scalar,
                        ) => measure,
                        (Binary::Mul | Binary::Of | Binary::Off, Measure::Scalar, measure) => {
                            measure
                        }
                        (Binary::Add | Binary::Sub, left, right) => {
                            left.compatible(right, &mut minutes)
                        }
                        // A scalar numerator cannot distinguish inverse metres
                        // from inverse minutes.
                        (Binary::Div, Measure::Scalar, Measure::Ambiguous(_)) => {
                            return Err(CalcError::AmbiguousUnit.into());
                        }
                        // Products of measured values and powers use metres.
                        _ => Measure::Other,
                    });
                }
                _ => {}
            }
        }
        if matches!(stack.last(), Some(Measure::Ambiguous(_))) {
            return Err(CalcError::AmbiguousUnit.into());
        }
        for index in minutes {
            match &mut self.program[index] {
                Instruction::Attach(unit) | Instruction::Convert(unit) => {
                    *unit = Unit::parse("min").unwrap()
                }
                _ => unreachable!("only unit instructions are marked"),
            }
        }
        Ok(())
    }

    fn recognize_unit(
        tokens: &[Token<'_>],
        target: bool,
    ) -> Result<(Option<Unit>, usize), Outcome> {
        let (unit, count) = match tokens {
            [Word(kind @ ("square" | "cubic")), Word(name), ..] => {
                let suffix = if *kind == "square" { '²' } else { '³' };
                (
                    Unit::parse(name).and_then(|u| Unit::parse(&format!("{}{suffix}", u.symbol()))),
                    2,
                )
            }
            [Word("square" | "cubic")] => return Err(Outcome::Incomplete),
            [Symbol('°')] => return Err(Outcome::Incomplete),
            [Symbol('°'), Word(name @ ("C" | "F")), ..] => (Unit::parse(name), 2),
            [Word(name), Symbol(power @ ('²' | '³')), ..] => {
                (Unit::parse(&format!("{name}{power}")), 2)
            }
            [Word(name), Symbol('^'), Literal(power @ ("2" | "3")), ..] => {
                let suffix = if *power == "2" { '²' } else { '³' };
                match Unit::parse(&format!("{name}{suffix}")) {
                    Some(unit) => (Some(unit), 3),
                    None => (Unit::parse(name), 1),
                }
            }
            [Word(name), Symbol('/'), Word(denominator), ..] => {
                match Unit::parse(&format!("{name}/{denominator}")) {
                    Some(unit) => (Some(unit), 3),
                    None => (Unit::parse(name), 1),
                }
            }
            [Word("in"), Word(_), ..]
                if !target && !matches!(tokens[1], Word("in" | "to" | "of" | "off")) =>
            {
                (None, 0)
            }
            [Word(name), ..] => (Unit::parse(name), 1),
            _ => (None, 0),
        };
        Ok((unit, count))
    }

    fn unit(&mut self, target: bool) -> Result<Option<Unit>, Outcome> {
        let tokens = self.tokens.as_slice();
        let (unit, count) = Self::recognize_unit(tokens, target)?;
        if unit.is_some() {
            if count == 1 && matches!(tokens[0], Word("m")) {
                self.ambiguous.push(self.program.len());
            }
            for _ in 0..count {
                self.tokens.next();
            }
        }
        Ok(unit)
    }

    fn code(&self, tokens: &[Token<'_>]) -> Option<Code> {
        match tokens.first() {
            Some(Word(name)) if self.currency_enabled => Code::parse(name),
            _ => None,
        }
    }

    fn measure(&mut self) -> Result<(), Outcome> {
        if let Some(code) = self.code(self.tokens.as_slice()) {
            self.tokens.next();
            self.program.push(Instruction::Denominate(code));
            return Ok(());
        }
        let Some(unit) = self.unit(false)? else {
            return Ok(());
        };
        self.program.push(Instruction::Attach(unit));
        while let Some(Literal(text)) = self.tokens.as_slice().first().copied() {
            self.tokens.next();
            self.program.push(Instruction::Push(literal(text)?));
            let next = self.unit(false)?.ok_or(Outcome::Incomplete)?;
            self.program.push(Instruction::Attach(next));
            self.program.push(Instruction::Apply(Binary::Add));
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), Outcome> {
        match self.tokens.next() {
            Some(Symbol(')')) => Ok(()),
            None => Err(Outcome::Incomplete),
            _ => Err(CalcError::Syntax.into()),
        }
    }

    // Emit postfix instructions so long left-associative chains never
    // require recursive evaluation or recursive destruction.
    fn expression(&mut self, min: u8, depth: usize) -> Result<(), Outcome> {
        if depth > 64 {
            return Err(CalcError::Limit.into());
        }
        match self.tokens.next().ok_or(Outcome::Incomplete)? {
            Literal(text) => {
                self.program.push(Instruction::Push(literal(text)?));
                // A simple fraction followed by a unit is one measurement.
                if matches!(min, 0 | 2 | 5)
                    && let [Symbol('/'), Literal(den), rest @ ..] = self.tokens.as_slice()
                    && (self.code(rest).is_some() || Self::recognize_unit(rest, false)?.0.is_some())
                {
                    self.program.push(Instruction::Push(literal(den)?));
                    self.program.push(Instruction::Apply(Binary::Div));
                    self.tokens.next();
                    self.tokens.next();
                }
            }
            Symbol(sign @ ('+' | '-')) => {
                self.expression(5, depth + 1)?;
                if sign == '-' {
                    self.program.push(Instruction::Negate)
                }
            }
            Symbol('(') => {
                self.expression(0, depth + 1)?;
                self.close()?;
            }
            Bound => self.program.push(Instruction::Recall(Reference::Prefix)),
            Word(name) if name.eq_ignore_ascii_case("ans") => {
                self.program.push(Instruction::Recall(Reference::Ans))
            }
            Word(name) => {
                let function = match name.to_ascii_lowercase().as_str() {
                    "sqrt" => Function::Sqrt,
                    "ln" => Function::Ln,
                    "log10" => Function::Log10,
                    "sin" => Function::Sin,
                    "cos" => Function::Cos,
                    "tan" => Function::Tan,
                    _ => return Err(Outcome::NoMatch),
                };
                if self.tokens.next() != Some(Symbol('(')) {
                    return Err(Outcome::NoMatch);
                }
                self.expression(0, depth + 1)?;
                if matches!(function, Function::Sin | Function::Cos | Function::Tan)
                    && matches!(
                        self.tokens.as_slice().first(),
                        Some(Word("rad" | "radian" | "radians"))
                    )
                {
                    self.tokens.next();
                }
                self.close()?;
                self.program.push(Instruction::Call(function));
            }
            _ => return Err(CalcError::Syntax.into()),
        }
        if min <= 5 {
            self.measure()?;
        }
        loop {
            let (op, left, right) = match self.tokens.as_slice().first() {
                Some(Word("in" | "to")) if min == 0 => {
                    self.tokens.next();
                    if let Some(code) = self.code(self.tokens.as_slice()) {
                        self.tokens.next();
                        self.program.push(Instruction::Exchange(code));
                        continue;
                    }
                    let target = self.unit(true)?.ok_or(Outcome::Incomplete)?;
                    self.program.push(Instruction::Convert(target));
                    continue;
                }
                Some(Symbol('+')) => (Binary::Add, 1, 2),
                Some(Symbol('-')) => (Binary::Sub, 1, 2),
                Some(Symbol('*')) => (Binary::Mul, 3, 4),
                Some(Symbol('/')) => (Binary::Div, 3, 4),
                Some(Word("of")) => (Binary::Of, 3, 4),
                Some(Word("off")) => (Binary::Off, 3, 4),
                Some(Symbol('^')) => (Binary::Pow, 6, 6),
                Some(Symbol('%')) if min <= 5 => {
                    self.tokens.next();
                    self.program.push(Instruction::Percent);
                    continue;
                }
                _ => break,
            };
            if left < min {
                break;
            }
            self.tokens.next();
            self.expression(right, depth + 1)?;
            self.program.push(Instruction::Apply(op));
        }
        Ok(())
    }
}

// Route before lexing so IANA paths and partial clocks stay calculator
// input even when they contain characters outside the numeric grammar.
pub(crate) fn starts_time(input: &str) -> bool {
    input.strip_prefix("today").is_some_and(|tail| {
        tail.is_empty() || tail.starts_with(['+', '-']) || tail.starts_with(char::is_whitespace)
    }) || starts_clock(input)
}

pub(crate) fn starts_clock(input: &str) -> bool {
    input.starts_with(|c: char| c.is_ascii_digit())
        && input
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with(':')
}
