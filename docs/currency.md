# Currency conversion

Currency conversion is on by default. Try `100 USD in EUR`, `5€ in $`, or `5 Schweizer Franken in Euro`. You can mix ISO codes, symbols, and common English or German currency names.

Zackig reads `$` as USD, `£` as GBP, and `¥` as JPY. Use explicit codes to distinguish currencies that share a symbol. In a weight conversion such as `5 pounds in kg`, pounds means `lb`.

To turn off currency conversions and background rate downloads, edit the `[currency]` section in [your config](settings.md).

```toml
[currency]
enabled = false
```

An existing `enabled = false` continues to apply after an update. Zackig keeps the last valid rates in `rates.redb` for future offline use.

## Source selection

We evaluated the [ECB daily XML table](https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml) first. It offers roughly 30 EUR pairs, typically updated around 16:00 CET on working days except TARGET closures. See the [ECB reference rates](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html) and [reuse terms](https://www.ecb.europa.eu/services/using-our-site/disclaimer/html/index.en.html), which require accurate reproduction and source credit. Its limited coverage leaves many supported currencies unavailable.

Zackig uses only [Frankfurter v2](https://frankfurter.dev/), with a fixed HTTPS GET to `https://api.frankfurter.dev/v2/rates?base=EUR`. Its default blend covers a broader range of currencies across official sources. The provider's FAQ permits commercial use and indefinite caching of blended rates without required attribution. Individual providers have separate terms. The public service has no uptime guarantee. Use these reference values for estimates.

The request needs no key and contains no query text, calculation, amount or selected pair. The service can observe ordinary connection metadata such as the source IP. Redirects and automatic retries are disabled. The client limits a response to 64 KiB and a request to 15 seconds. Only codes in the calculator's currency list are imported. Unsupported assets are skipped. Invalid tables, including future-dated currency quotes, never replace a usable snapshot. Conversions use exact decimal rates and local cross-rate arithmetic.

## Timing

At startup or when you enable currency conversion, Zackig loads the cache and refreshes in the background if the cache is missing or the last successful fetch was at least 24 hours ago. While enabled it checks once a minute. Failed fetches leave the previous table available and retry after 15 minutes, doubling up to 24 hours. Without a usable rate the conversion is unavailable.

If a cache write fails, Zackig retries it once after one second without contacting the provider. A second failure emits a diagnostic and leaves the new rates in memory. Restarting then uses the last successfully saved snapshot, if any.

Each row carries its own observation date. Results show the date or range of dates used and elapsed hours from the earliest day's midnight UTC. After 72 hours the result is marked stale, including through weekends and holidays. Fetching the same data again leaves its age unchanged.

## Explicit live check

Ordinary tests stay offline. With explicit approval, run once per intended host.

```sh
cargo test -p zackig --release --test refresh live_table -- --ignored
```

The test makes one request, validates dated quotes, saves to a disposable directory, reopens it offline, converts EUR to USD and checks disabling. It leaves the resident profile alone.
