use crate::{CalcError, Outcome};
use dashu_int::{IBig, UBig};
use dashu_ratio::RBig;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Token<'a> {
    Bound,
    Literal(&'a str),
    Word(&'a str),
    Symbol(char),
}

pub(crate) fn lex(mut input: &str, currency_enabled: bool) -> Result<Vec<Token<'_>>, Outcome> {
    let mut tokens = Vec::new();
    while let Some(c) = input.chars().next() {
        let len = match c {
            '0'..='9' | '.' | ',' => input
                .bytes()
                .take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
                .count(),
            'a'..='z' | 'A'..='Z' => {
                if input
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("log10"))
                {
                    5
                } else {
                    input.bytes().take_while(u8::is_ascii_alphabetic).count()
                }
            }
            _ => c.len_utf8(),
        };
        let (part, rest) = input.split_at(len);
        input = rest;
        tokens.push(match c {
            '0'..='9' | '.' | ',' => Token::Literal(part),
            'a'..='z' | 'A'..='Z' => Token::Word(part),
            '+' | '-' | '/' | '*' | '^' | '%' | '(' | ')' | '°' | '²' | '³' => Token::Symbol(c),
            '€' | '$' | '£' | '¥' if currency_enabled => Token::Symbol(c),
            _ if c.is_whitespace() => continue,
            _ => return Err(Outcome::NoMatch),
        });
    }
    Ok(tokens)
}

pub(crate) fn literal(text: &str) -> Result<RBig, Outcome> {
    // A lone separator is always decimal. With both separators, the
    // rightmost is decimal and every earlier group must be well formed.
    let (whole, fraction) = if let Some(index) = text.rfind(['.', ',']) {
        let sep = text.as_bytes()[index] as char;
        let whole = &text[..index];
        let fraction = &text[index + 1..];
        let (whole, fraction) = if whole.contains(sep) {
            // Repeated separators of one kind can only mark thousands.
            if whole.contains(if sep == '.' { ',' } else { '.' }) {
                return Err(CalcError::Grouping.into());
            }
            (text, "")
        } else {
            (whole, fraction)
        };
        let mut groups = whole.split(['.', ',']);
        let first = groups.next().unwrap();
        if whole != first && (!(1..=3).contains(&first.len()) || groups.any(|g| g.len() != 3)) {
            return Err(CalcError::Grouping.into());
        }
        if fraction.is_empty() && whole != text {
            return Err(Outcome::Incomplete);
        }
        (whole.replace(['.', ','], ""), fraction)
    } else {
        (text.to_owned(), "")
    };
    let digits = (whole + fraction)
        .parse::<IBig>()
        .map_err(|_| CalcError::Syntax)?;
    Ok(RBig::from_parts(
        digits,
        UBig::from(10u8).pow(fraction.len()),
    ))
}
