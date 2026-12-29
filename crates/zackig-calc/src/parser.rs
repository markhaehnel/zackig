use crate::{
    CalcError, Outcome, Unit,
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
pub(crate) enum Instruction {
    Push(RBig),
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
}

pub(crate) fn parse(tokens: Vec<Token<'_>>) -> Result<Vec<Instruction>, Outcome> {
    if tokens.is_empty() {
        return Err(Outcome::NoMatch);
    }
    let mut parser = Parser {
        ambiguous: Vec::new(),
        tokens: tokens.into_iter(),
        program: Vec::new(),
    };
    parser.expression(0, 0)?;
    match parser.tokens.next() {
        None => {
            parser.resolve_m()?;
            Ok(parser.program)
        }
        Some(Word(_))
            if parser
                .program
                .iter()
                .any(|i| matches!(i, Instruction::Attach(_))) =>
        {
            Err(Outcome::Incomplete)
        }
        Some(Word(_)) => Err(Outcome::NoMatch),
        _ => Err(CalcError::Syntax.into()),
    }
}

impl Parser<'_> {
    fn resolve_m(&mut self) -> Result<(), Outcome> {
        if self.ambiguous.is_empty() {
            return Ok(());
        }
        let mut unit_count = 0;
        let mut time = false;
        let mut product = false;
        // Only products of two measured operands resolve m as length.
        // Multiplication by a scalar leaves the ambiguity intact.
        let mut measured = Vec::new();
        for instruction in &self.program {
            match instruction {
                Instruction::Attach(unit) | Instruction::Convert(unit) => {
                    unit_count += 1;
                    time |= unit.is_time();
                    *measured.last_mut().ok_or(CalcError::Syntax)? = true;
                }
                Instruction::Push(_) => measured.push(false),
                Instruction::Apply(op) => {
                    let right = measured.pop().ok_or(CalcError::Syntax)?;
                    let left = measured.last_mut().ok_or(CalcError::Syntax)?;
                    product |= match op {
                        Binary::Mul | Binary::Div => *left && right,
                        Binary::Pow => *left,
                        _ => false,
                    };
                    *left |= right;
                }
                _ => {}
            }
        }
        // m in a duration sum is minutes, while m/s and products of
        // lengths use metres. A requested time unit also resolves m.
        if time && !product {
            for &index in &self.ambiguous {
                match &mut self.program[index] {
                    Instruction::Attach(unit) | Instruction::Convert(unit) => {
                        *unit = Unit::parse("min").unwrap()
                    }
                    _ => unreachable!("only unit instructions are marked"),
                }
            }
        } else if unit_count == self.ambiguous.len() && !product {
            return Err(CalcError::AmbiguousUnit.into());
        }
        Ok(())
    }

    fn unit(&mut self, target: bool) -> Result<Option<Unit>, Outcome> {
        let tokens = self.tokens.as_slice();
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

    fn measure(&mut self) -> Result<(), Outcome> {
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
                    && let [Symbol('/'), Literal(den), next, ..] = self.tokens.as_slice()
                    && (matches!(next, Word(name) if Unit::parse(name).is_some())
                        || matches!(next, Symbol('°')))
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
