use crate::{
    CalcError, Outcome,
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
    Negate,
    Percent,
    Call(Function),
    Apply(Binary),
}

struct Parser<'a> {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token<'a>>>,
    program: Vec<Instruction>,
}

pub(crate) fn parse(tokens: Vec<Token<'_>>) -> Result<Vec<Instruction>, Outcome> {
    if tokens.is_empty() {
        return Err(Outcome::NoMatch);
    }
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
        program: Vec::new(),
    };
    parser.expression(0, 0)?;
    match parser.tokens.next() {
        None => Ok(parser.program),
        Some(Word(_)) => Err(Outcome::NoMatch),
        _ => Err(CalcError::Syntax.into()),
    }
}

impl Parser<'_> {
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
            Literal(text) => self.program.push(Instruction::Push(literal(text)?)),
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
                    && matches!(self.tokens.peek(), Some(Word("rad" | "radian" | "radians")))
                {
                    self.tokens.next();
                }
                self.close()?;
                self.program.push(Instruction::Call(function));
            }
            _ => return Err(CalcError::Syntax.into()),
        }
        loop {
            let (op, left, right) = match self.tokens.peek() {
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
