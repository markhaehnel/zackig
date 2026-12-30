//! User-facing aliases stay separate from the strict ISO vocabulary used by rate feeds.
use crate::{
    EvalContext, Unit, Value,
    lexer::Token::{self, *},
};

fn pound(word: &str) -> bool {
    word.eq_ignore_ascii_case("pound") || word.eq_ignore_ascii_case("pounds")
}

fn mass_context(tokens: &[Token<'_>], ctx: &EvalContext) -> bool {
    tokens.iter().any(|token| match token {
        Bound => ctx
            .prefix
            .as_ref()
            .is_some_and(|p| matches!(&p.value, Value::Quantity(q) if q.unit.is_mass())),
        Word(w) if w.eq_ignore_ascii_case("ans") => {
            matches!(&ctx.ans, Some(Value::Quantity(q)) if q.unit.is_mass())
        }
        Word(w) if !pound(w) => Unit::parse(w).is_some_and(Unit::is_mass),
        _ => false,
    })
}

fn qualified(first: &str, second: &str) -> Option<&'static str> {
    match (first, second) {
        ("us" | "american" | "amerikanischer" | "amerikanische", "dollar" | "dollars") => {
            Some("USD")
        }
        ("canadian" | "kanadischer" | "kanadische", "dollar" | "dollars") => Some("CAD"),
        ("australian" | "australischer" | "australische", "dollar" | "dollars") => Some("AUD"),
        ("british" | "britisches" | "britische", "pound" | "pounds" | "pfund") => Some("GBP"),
        ("pound" | "pounds" | "pfund", "sterling") => Some("GBP"),
        ("swiss" | "schweizer", "franc" | "francs" | "franken") => Some("CHF"),
        ("japanese" | "japanische" | "japanischer", "yen") => Some("JPY"),
        _ => None,
    }
}

// Reduce aliases to the same tokens as ISO input, so fractions, percentages,
// conversions and the bound editor prefix keep their usual precedence.
pub(crate) fn normalize(tokens: &mut Vec<Token<'_>>, ctx: &EvalContext) {
    let mut read = 0;
    let mut write = 0;
    // Check the original tokens before collapsing multi-word currency names.
    let mass = tokens.iter().any(|t| matches!(t, Word(w) if pound(w))) && mass_context(tokens, ctx);
    while read < tokens.len() {
        let mut token = tokens[read];
        read += 1;
        match token {
            Symbol(c @ ('€' | '$' | '£' | '¥')) => {
                let code = match c {
                    '€' => "EUR",
                    '$' => "USD",
                    '£' => "GBP",
                    '¥' => "JPY",
                    _ => unreachable!(),
                };
                if let Some(&amount @ Literal(_)) = tokens.get(read) {
                    tokens[write] = amount;
                    write += 1;
                    read += 1;
                }
                token = Word(code);
            }
            Word(word) => {
                let first = word.to_ascii_lowercase();
                let (next, count) = match &tokens[read..] {
                    [Word(w), ..] => (Some(*w), 1),
                    [Symbol('-'), Word(w), ..] => (Some(*w), 2),
                    _ => (None, 0),
                };
                if let Some(code) = next.and_then(|w| qualified(&first, &w.to_ascii_lowercase())) {
                    token = Word(code);
                    read += count;
                } else {
                    token = match first.as_str() {
                        "euro" | "euros" => Word("EUR"),
                        "dollar" | "dollars" => Word("USD"),
                        "pfund" | "sterling" => Word("GBP"),
                        "pound" | "pounds" if !mass => Word("GBP"),
                        "franc" | "francs" | "franken" => Word("CHF"),
                        "yen" => Word("JPY"),
                        "in" => Word("in"),
                        "to" => Word("to"),
                        _ => token,
                    };
                }
            }
            _ => {}
        }
        tokens[write] = token;
        write += 1;
    }
    tokens.truncate(write);
}
