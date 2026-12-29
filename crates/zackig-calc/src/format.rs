use crate::{Clock, Number, Value};
use dashu_base::Approximation;
use dashu_float::DBig;
use dashu_int::UBig;
use dashu_ratio::RBig;
use icu_decimal::{
    DecimalFormatter,
    input::Decimal,
    options::{DecimalFormatterOptions, GroupingStrategy},
};

pub struct FormatOptions {
    display: DecimalFormatter,
    plain: DecimalFormatter,
    formatted: DecimalFormatter,
    pub precision: u8,
}

impl FormatOptions {
    /// Build the three formatters once per configuration, with resolved locale tags.
    pub fn new(output: &str, clipboard: &str, precision: u8) -> Self {
        fn formatter(tag: &str, options: DecimalFormatterOptions) -> DecimalFormatter {
            let locale = tag
                .parse::<icu_locale_core::Locale>()
                .map(Into::into)
                .unwrap_or_default();
            DecimalFormatter::try_new(locale, options)
                .or_else(|_| DecimalFormatter::try_new(Default::default(), options))
                .expect("ICU includes root decimal data")
        }
        Self {
            display: formatter(output, Default::default()),
            plain: formatter(clipboard, GroupingStrategy::Never.into()),
            formatted: formatter(clipboard, Default::default()),
            precision,
        }
    }
}

pub struct Formats {
    pub display: String,
    pub rate_hint: Option<String>,
    pub plain: String,
    pub formatted: String,
    pub approximate: bool,
}

pub(crate) fn rounded(number: &Number, precision: u8) -> (DBig, bool) {
    let digits = usize::from(precision.clamp(1, 100));
    match number {
        Number::Exact(x) => match x.to_float(digits) {
            Approximation::Exact(n) => (n, false),
            Approximation::Inexact(n, _) => (n, true),
        },
        Number::Approx(x) => (x.clone().with_precision(digits).value(), true),
    }
}

fn numeric(n: &Number, unit: &str, options: &FormatOptions) -> Formats {
    let (text, approximate) = match n {
        Number::Exact(x) if x.denominator() == &UBig::ONE => (x.numerator().to_string(), false),
        _ => {
            let (decimal, approximate) = rounded(n, options.precision);
            (decimal.to_string(), approximate)
        }
    };
    let decimal: Decimal = text.parse().expect("bounded finite decimal");
    let with_unit = |formatter: &DecimalFormatter| {
        let mut text = formatter.format(&decimal).to_string();
        if !unit.is_empty() {
            if !unit.starts_with('°') {
                text.push(' ');
            }
            text.push_str(unit);
        }
        text
    };
    Formats {
        display: with_unit(&options.display),
        plain: options.plain.format(&decimal).to_string(),
        formatted: with_unit(&options.formatted),
        rate_hint: None,
        approximate,
    }
}

pub fn format_value(value: &Value, options: &FormatOptions) -> Formats {
    let text = match value {
        Value::Scalar(n) => return numeric(n, "", options),
        Value::Money(m) => return numeric(&m.amount, m.code.as_str(), options),
        Value::Quantity(q) => {
            let mut result = numeric(&q.magnitude, &q.unit.symbol(), options);
            if let Some(hours) = q.plain_hours().expect("checked during evaluation") {
                result.plain = numeric(&hours, "", options).plain;
            }
            return result;
        }
        Value::Clock(c) => c.to_string(),
        Value::Date(d) => d.to_string(),
        Value::Zoned(z) => format!(
            "{} {} {} {}",
            Clock {
                time: z.time(),
                day_offset: 0
            },
            z.date(),
            z.time_zone().iana_name().unwrap_or(""),
            z.offset()
        ),
        Value::Duration(d) => {
            let hours = Number::Exact(RBig::from_parts(
                d.as_nanos().into(),
                3_600_000_000_000u64.into(),
            ));
            let text = format!("{}{:#}", if d.is_negative() { "-" } else { "" }, d.abs());
            return Formats {
                display: text.clone(),
                formatted: text,
                plain: numeric(&hours, "", options).plain,
                rate_hint: None,
                approximate: false,
            };
        }
    };
    Formats {
        display: text.clone(),
        plain: text.clone(),
        formatted: text,
        rate_hint: None,
        approximate: false,
    }
}
