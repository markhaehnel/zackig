use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::time::Duration;
use zackig_calc::{Code, RateTable};

const URL: &str = "https://api.frankfurter.dev/v2/rates?base=EUR";
const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FeedError {
    Runtime,
    Client,
    Timeout,
    Connect,
    Status(u16),
    Network,
    Body,
    TooLarge,
    Invalid,
}

// Never retain or print an HTTP error's URL, headers, body or source chain.
fn classify(error: reqwest::Error) -> FeedError {
    if error.is_timeout() {
        FeedError::Timeout
    } else if error.is_connect() {
        FeedError::Connect
    } else if error.is_builder() {
        FeedError::Client
    } else if error.is_body() || error.is_decode() {
        FeedError::Body
    } else {
        FeedError::Network
    }
}

pub trait RateSource {
    fn fetch(&self) -> impl Future<Output = Result<RateTable, FeedError>> + Send;
}

pub trait Transport {
    fn get(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, FeedError>> + Send;
}

pub struct Https;

impl Transport for Https {
    async fn get(&self, url: &str) -> Result<Vec<u8>, FeedError> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(classify)?;
        let mut response = client.get(url).send().await.map_err(classify)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(FeedError::Status(response.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(classify)? {
            if chunk.len() > MAX_BYTES - body.len() {
                return Err(FeedError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

pub struct Frankfurter<T>(pub T);

#[derive(Deserialize)]
struct Quote<'a> {
    base: &'a str,
    quote: &'a str,
    date: &'a str,
    // Preserve the original JSON number, including all decimal places.
    #[serde(borrow)]
    rate: &'a RawValue,
}

impl<T: Transport + Sync> RateSource for Frankfurter<T> {
    async fn fetch(&self) -> Result<RateTable, FeedError> {
        let bytes = self.0.get(URL).await?;
        let quotes: Vec<Quote> = serde_json::from_slice(&bytes).map_err(|_| FeedError::Invalid)?;
        let mut rows = Vec::new();
        let mut saw_identity = false;
        for row in quotes {
            if row.base != "EUR" {
                return Err(FeedError::Invalid);
            }
            // Frankfurter may include the base itself. RateTable supplies
            // it implicitly, so validate the exact decimal before omitting it.
            if row.quote.eq_ignore_ascii_case(row.base) {
                let rate = row.rate.get();
                let date: Date = row.date.parse().map_err(|_| FeedError::Invalid)?;
                let is_one = rate == "1"
                    || rate
                        .strip_prefix("1.")
                        .is_some_and(|s| s.bytes().all(|b| b == b'0'));
                if saw_identity
                    || !is_one
                    || rate.len() > 64
                    || row.date != date.to_string()
                    || date > Timestamp::now().to_zoned(TimeZone::UTC).date()
                {
                    return Err(FeedError::Invalid);
                }
                saw_identity = true;
            } else if Code::parse(row.quote).is_some() {
                // Skip non-currency assets outside the calculator vocabulary.
                rows.push((row.quote, row.rate.get(), row.date));
            }
        }
        RateTable::new("EUR", &rows).map_err(|_| FeedError::Invalid)
    }
}

/// Isolate the HTTP runtime from GPUI. Dropping the receiver cancels a
/// pending request, including while waiting for the next body chunk.
pub async fn fetch_once(source: impl RateSource + Send + 'static) -> Result<RateTable, FeedError> {
    let (sender, receiver) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("currency".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(futures_lite::future::or(sender.closed(), async {
                let _ = sender.try_send(source.fetch().await);
            }));
            runtime.shutdown_background();
        })
        .map_err(|_| FeedError::Runtime)?;
    receiver.recv().await.map_err(|_| FeedError::Runtime)?
}
