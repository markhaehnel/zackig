use crate::{CalcError, Number, lexer::literal, parser::Binary};
use dashu_ratio::RBig;
use jiff::{Timestamp, civil::Date};
use std::collections::BTreeMap;

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Code(&'static str);

impl Code {
    pub fn parse(text: &str) -> Option<Self> {
        // Explicit currency vocabulary keeps arbitrary three-letter app
        // names out of the calculator even before a cache is available.
        const CODES: &str = "
            AED AFN ALL AMD AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP
            BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP
            GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES
            KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU
            MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON
            RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SYP SZL THB TJS TMT TND TOP
            TRY TTD TWD TZS UAH UGX USD UYU UZS VED VES VND VUV WST XAF XCD XCG XDR XOF XPF YER ZAR
            ZMW ZWG";
        if text.len() != 3 {
            return None;
        }
        CODES
            .split_ascii_whitespace()
            .find(|code| code.eq_ignore_ascii_case(text))
            .map(Self)
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Debug)]
struct Quote {
    decimal: String,
    rate: RBig,
    date: Date,
}

#[derive(Clone, Debug)]
pub struct RateTable {
    base: Code,
    quotes: BTreeMap<Code, Quote>,
}

impl RateTable {
    /// Each row contains an ISO code, exact decimal units per base and
    /// that quote's observation date. The base is implicitly one.
    pub fn new(base: &str, rows: &[(&str, &str, &str)]) -> Result<Self, CalcError> {
        let invalid = CalcError::RateUnavailable;
        let base = Code::parse(base).ok_or(invalid)?;
        if rows.is_empty() || rows.len() > 256 {
            return Err(invalid);
        }
        let mut quotes = BTreeMap::new();
        for &(name, decimal, day) in rows {
            let code = Code::parse(name).ok_or(invalid)?;
            if code == base
                || quotes.contains_key(&code)
                || decimal.len() > 64
                || !decimal.starts_with(|c: char| c.is_ascii_digit())
                || !decimal.bytes().all(|c| c.is_ascii_digit() || c == b'.')
            {
                return Err(invalid);
            }
            let rate = literal(decimal).map_err(|_| invalid)?;
            let date: Date = day.parse().map_err(|_| invalid)?;
            if rate <= RBig::ZERO || day.len() != 10 || day != date.to_string() {
                return Err(invalid);
            }
            quotes.insert(
                code,
                Quote {
                    decimal: decimal.into(),
                    rate,
                    date,
                },
            );
        }
        Ok(Self { base, quotes })
    }

    pub fn base(&self) -> Code {
        self.base
    }

    pub fn rows(&self) -> impl Iterator<Item = (Code, &str, Date)> {
        self.quotes
            .iter()
            .map(|(&code, quote)| (code, quote.decimal.as_str(), quote.date))
    }

    pub fn convert(&self, amount: &Number, from: Code, to: Code) -> Result<Money, CalcError> {
        let mut money = Money::new(amount.clone(), to);
        let mut factor = RBig::ONE;
        for code in [from, to] {
            if code == self.base {
                continue;
            }
            let quote = self.quotes.get(&code).ok_or(CalcError::RateUnavailable)?;
            money.observe(quote.date);
            if from != to {
                if code == from {
                    factor /= &quote.rate;
                } else {
                    factor *= &quote.rate;
                }
            }
        }
        let precision = match amount {
            Number::Exact(_) => 0, // exact factors never promote an exact amount
            Number::Approx(value) => value.precision(),
        };
        money.amount = amount
            .clone()
            .binary(Binary::Mul, Number::Exact(factor), precision)?;
        Ok(money)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Money {
    pub amount: Number,
    pub code: Code,
    // Preserve the full date range of the rates used across ans and Tab.
    dates: Option<(Date, Date)>,
}

impl Money {
    pub(crate) fn new(amount: Number, code: Code) -> Self {
        Self {
            amount,
            code,
            dates: None,
        }
    }

    fn observe(&mut self, date: Date) {
        let (first, last) = self.dates.unwrap_or((date, date));
        self.dates = Some((date.min(first), date.max(last)));
    }

    pub(crate) fn include(&mut self, other: &Self) {
        if let Some((first, last)) = other.dates {
            self.observe(first);
            self.observe(last);
        }
    }

    /// Daily quotes lack a time of day. Count age from midnight UTC.
    pub fn rate_hint(&self, now: Timestamp) -> Option<String> {
        let (first, last) = self.dates?;
        let start = first.at(0, 0, 0, 0).in_tz("UTC").ok()?.timestamp();
        let age = now.duration_since(start);
        let stale = if age > jiff::SignedDuration::from_hours(72) {
            "stale · "
        } else {
            ""
        };
        let dates = if first == last {
            first.to_string()
        } else {
            format!("{first}–{last}")
        };
        Some(format!("{stale}{dates} · {}h", age.as_hours().max(0)))
    }
}
