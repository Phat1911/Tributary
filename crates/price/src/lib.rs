//! M15 spend guard: exact integer prices, a small cache, and fail-closed
//! decisions for the operator's custodial-prepay and post-root commands.
//!
//! Prices are millionths of one US dollar. Parsing accepts only values that
//! convert to an integer ppm exactly; an over-precise answer is unavailable,
//! never rounded across the 0.5% refusal boundary.

// A float used for money is a security finding (AGENTS.md). Make any float
// arithmetic in this crate a compile-time error, including in tests.
#![deny(clippy::float_arithmetic)]

pub use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One US dollar expressed in the ppm integer convention.
pub const ONE_USD_PPM: u32 = 1_000_000;
/// The inclusive band: |1 USD − USDC| must not exceed 0.5%.
pub const PEG_TOLERANCE_PPM: u32 = 5_000;
/// Fresh answers avoid another upstream request for this long.
pub const CACHE_TTL: Duration = Duration::from_secs(60);
/// No decision may rely on an observation older than this.
pub const MAX_PRICE_AGE: Duration = Duration::from_secs(300);
/// CoinGecko's public host requires a descriptive User-Agent (A-094).
pub const USER_AGENT: &str =
    "tributary-spending-guard/0.1.4 (+https://github.com/Phat1911/Tributary)";
/// Maximum tolerated source-clock lead, including an ordinary network round trip.
pub const MAX_CLOCK_SKEW: Duration = Duration::from_secs(120);

/// True when an age is not beyond the permitted source-clock lead.
fn within_clock_skew(age: chrono::Duration) -> bool {
    age >= -chrono::Duration::from_std(MAX_CLOCK_SKEW).expect("clock-skew duration")
}

/// One successful USDC/USD and SOL/USD observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
// serde: operation records and the status API use these exact integer fields.
pub struct Prices {
    pub usdc_ppm: u32,
    pub sol_ppm: u64,
    pub fetched_at: DateTime<Utc>,
}

/// Upstream/parse failures carry no secrets and no response bodies.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
// thiserror: typed failures without hand-writing Display and Error.
pub enum PriceError {
    #[error("price request failed: {0}")]
    Http(String),
    #[error("price response was not exact integer-ppm data: {0}")]
    Parse(String),
    #[error("operation record I/O failed: {0}")]
    Io(String),
    #[error("invalid price configuration: {0}")]
    Config(String),
}

/// The two decisions that stop an operation in enforce mode.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpendGuardError {
    #[error("PegDrift: usdc_ppm={usdc_ppm}, fetched_at={fetched_at}")]
    PegDrift {
        usdc_ppm: u32,
        fetched_at: DateTime<Utc>,
    },
    #[error("PriceUnavailable: no successful price observation newer than 300 seconds")]
    PriceUnavailable,
}

/// Runtime policy. Enforce is the default; override is explicit and stamped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")] // serde: stable wire strings enforce/override.
pub enum SpendGuardMode {
    Enforce,
    Override,
}

impl SpendGuardMode {
    /// Reads SPEND_GUARD_MODE, defaulting only when it is absent or blank.
    /// An unknown value is an error rather than a silent security-mode change.
    pub fn from_env() -> Result<Self, PriceError> {
        match std::env::var("SPEND_GUARD_MODE") {
            Ok(raw) if !raw.trim().is_empty() => match raw.trim() {
                "enforce" => Ok(Self::Enforce),
                "override" => Ok(Self::Override),
                other => Err(PriceError::Config(format!(
                    "SPEND_GUARD_MODE must be enforce or override, got {other}"
                ))),
            },
            _ => Ok(Self::Enforce),
        }
    }

    /// Stable lowercase string for API responses and operation records.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Enforce => "enforce",
            Self::Override => "override",
        }
    }
}

/// The object attached to an operation at execution time, never later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceStamp {
    pub usdc_ppm: u32,
    pub sol_ppm: u64,
    pub fetched_at: DateTime<Utc>,
    pub source: String,
}

/// A decision and its evidence. `mode` is recorded beside every stamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardDecision {
    pub stamp: PriceStamp,
    pub mode: SpendGuardMode,
}

/// Boxed, Send future shared by every object-safe price source.
pub type PriceFuture<'a> = Pin<Box<dyn Future<Output = Result<Prices, PriceError>> + Send + 'a>>;

/// One async price source. Boxing keeps the trait object-safe so production
/// and tests can share one cached guard without an async-trait dependency.
pub trait PriceSource: Send + Sync {
    /// Fetches one observation; no cache or peg policy belongs to a source.
    fn fetch(&self) -> PriceFuture<'_>;
}

/// Boxed response body returned by a caller-supplied HTTP transport.
pub type HttpFuture<'a> = Pin<Box<dyn Future<Output = Result<String, PriceError>> + Send + 'a>>;

/// Minimal transport seam supplied by control (reqwest 0.12) and the legacy
/// standalone ops graphs (their existing reqwest 0.11). The CoinGecko parser,
/// endpoint, authentication choice, and guard remain shared in this crate.
pub trait HttpGet: Send + Sync {
    /// Gets a body with exactly the supplied headers; implementations forward
    /// every header generically, never invent one, and never log their values.
    fn get_text<'a>(&'a self, url: &'a str, headers: &'a [(&'a str, &'a str)]) -> HttpFuture<'a>;
}

/// CoinGecko's simple-price source. The key is held only in this opaque
/// struct, sent as a header, never put in the URL, logs, errors, or records.
pub struct CoinGeckoPriceSource<H> {
    http: H,
    api_key: Option<String>,
    analyst: bool,
    endpoint: String,
}

impl<H: HttpGet> CoinGeckoPriceSource<H> {
    /// Builds the production source over the caller's reqwest transport.
    /// COINGECKO_API_KEY is optional for Demo; analyst selects the Pro header.
    pub fn from_env(http: H) -> Result<Self, PriceError> {
        let analyst = match std::env::var("COINGECKO_API_PLAN") {
            Ok(raw) if raw.eq_ignore_ascii_case("analyst") => true,
            Ok(raw) if raw.eq_ignore_ascii_case("demo") || raw.trim().is_empty() => false,
            Ok(other) => {
                return Err(PriceError::Config(format!(
                    "COINGECKO_API_PLAN must be demo or analyst, got {other}"
                )));
            }
            Err(_) => false,
        };
        Ok(Self {
            http,
            api_key: std::env::var("COINGECKO_API_KEY")
                .ok()
                .filter(|key| !key.is_empty()),
            analyst,
            endpoint: std::env::var("COINGECKO_API_URL").unwrap_or_else(|_| {
                let host = if analyst {
                    "https://pro-api.coingecko.com"
                } else {
                    "https://api.coingecko.com"
                };
                default_endpoint(host)
            }),
        })
    }

    /// Parses a recorded/simple-price body without deserializing through a
    /// float. CoinGecko may encode decimals as JSON numbers or strings.
    pub fn parse_body(body: &str, fetched_at: DateTime<Utc>) -> Result<Prices, PriceError> {
        parse_simple_price(body, fetched_at)
    }
}

impl<H: HttpGet> PriceSource for CoinGeckoPriceSource<H> {
    /// Fetches only public price data. The transport never sees logging or a
    /// response-body error path that could reflect the authentication header.
    fn fetch(&self) -> PriceFuture<'_> {
        Box::pin(async move {
            let key_header = self.api_key.as_deref().map(|key| {
                let name = if self.analyst {
                    "x-cg-pro-api-key"
                } else {
                    "x-cg-demo-api-key"
                };
                (name, key)
            });
            // User-Agent is always first; authentication follows only when a
            // key exists. Transports receive this exact list, nothing else.
            let headers = std::iter::once(("User-Agent", USER_AGENT))
                .chain(key_header)
                .collect::<Vec<_>>();
            let body = self.http.get_text(&self.endpoint, &headers).await?;
            Self::parse_body(&body, Utc::now())
        })
    }
}

/// Deterministic source for unit/integration tests and the CLIs' explicit
/// SPEND_GUARD_SOURCE=mock refusal journeys. It never performs network I/O.
#[derive(Clone)]
pub struct MockPriceSource {
    answers: Arc<Mutex<Vec<Result<Prices, PriceError>>>>,
    calls: Arc<Mutex<usize>>,
}

impl MockPriceSource {
    /// Repeats one successful answer forever.
    pub fn new(prices: Prices) -> Self {
        Self::with_answers(vec![Ok(prices)])
    }

    /// Repeats PriceUnavailable behavior through a synthetic source failure.
    pub fn unavailable() -> Self {
        Self::with_answers(vec![Err(PriceError::Http("mock unavailable".into()))])
    }

    /// Uses each scripted answer in turn, then repeats the final answer.
    pub fn with_answers(answers: Vec<Result<Prices, PriceError>>) -> Self {
        assert!(!answers.is_empty(), "a mock needs at least one answer");
        Self {
            answers: Arc::new(Mutex::new(answers)),
            calls: Arc::new(Mutex::new(0)),
        }
    }

    /// Number of source calls; cache tests use this to prove no second fetch.
    pub fn calls(&self) -> usize {
        *self.calls.lock().expect("mock calls lock")
    }
}

impl PriceSource for MockPriceSource {
    /// Returns scripted data, repeating the last answer for stable tests.
    fn fetch(&self) -> PriceFuture<'_> {
        Box::pin(async move {
            *self.calls.lock().expect("mock calls lock") += 1;
            let mut answers = self.answers.lock().expect("mock answers lock");
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            }
        })
    }
}

#[derive(Debug, Clone)]
struct CachedPrices {
    prices: Prices,
    received_at: DateTime<Utc>,
}

impl CachedPrices {
    /// The fast path is under 60 seconds old and the observation is under 300
    /// seconds old. A small negative age is bounded clock skew, not stale data.
    fn usable(&self, now: DateTime<Utc>) -> bool {
        let cache_age = now.signed_duration_since(self.received_at);
        let price_age = now.signed_duration_since(self.prices.fetched_at);
        within_clock_skew(cache_age)
            && cache_age <= chrono::Duration::from_std(CACHE_TTL).expect("TTL duration")
            && within_clock_skew(price_age)
            && price_age <= chrono::Duration::from_std(MAX_PRICE_AGE).expect("age duration")
    }

    /// Between the 60-second fast path and the 300-second hard limit, the
    /// last good answer remains usable when a refresh fails. Answers more than
    /// 120 seconds in the future remain invalid (A-095).
    fn last_known(&self, now: DateTime<Utc>) -> bool {
        let price_age = now.signed_duration_since(self.prices.fetched_at);
        within_clock_skew(price_age)
            && price_age <= chrono::Duration::from_std(MAX_PRICE_AGE).expect("age duration")
    }
}

/// Shared source + cache + policy. Clones share one in-process cache.
#[derive(Clone)]
pub struct SpendGuard {
    source: Arc<dyn PriceSource>,
    source_name: Arc<str>,
    mode: SpendGuardMode,
    cache: Arc<Mutex<Option<CachedPrices>>>,
}

impl SpendGuard {
    /// Wraps a source under an explicit mode. `source_name` is the provenance
    /// written to normal stamps (production passes exactly "coingecko").
    pub fn new(
        source: Arc<dyn PriceSource>,
        source_name: impl Into<Arc<str>>,
        mode: SpendGuardMode,
    ) -> Self {
        Self {
            source,
            source_name: source_name.into(),
            mode,
            cache: Arc::new(Mutex::new(None)),
        }
    }

    /// Test-friendly constructor; mock provenance is never mislabeled as a
    /// real CoinGecko observation.
    pub fn mock(source: MockPriceSource, mode: SpendGuardMode) -> Self {
        Self::new(Arc::new(source), "mock", mode)
    }

    /// Reads the environment over a caller-supplied reqwest transport. Mock
    /// mode needs both ppm values; production defaults to CoinGecko + enforce.
    pub fn from_http<H: HttpGet + 'static>(http: H) -> Result<Self, PriceError> {
        let mode = SpendGuardMode::from_env()?;
        let source = std::env::var("SPEND_GUARD_SOURCE").unwrap_or_else(|_| "coingecko".into());
        if source == "mock" {
            let usdc_ppm = env_u64("SPEND_GUARD_MOCK_USDC_PPM")?;
            let sol_ppm = env_u64("SPEND_GUARD_MOCK_SOL_PPM")?;
            let usdc_ppm = u32::try_from(usdc_ppm)
                .map_err(|_| PriceError::Config("mock USDC ppm exceeds u32".into()))?;
            return Ok(Self::mock(
                MockPriceSource::new(Prices {
                    usdc_ppm,
                    sol_ppm,
                    fetched_at: Utc::now(),
                }),
                mode,
            ));
        }
        if source != "coingecko" {
            return Err(PriceError::Config(
                "SPEND_GUARD_SOURCE must be coingecko or mock".into(),
            ));
        }
        Ok(Self::new(
            Arc::new(CoinGeckoPriceSource::from_env(http)?),
            "coingecko",
            mode,
        ))
    }

    /// The mode selected for this guard, exposed with every status/decision.
    pub const fn mode(&self) -> SpendGuardMode {
        self.mode
    }

    /// Provenance for an ordinary observation ("coingecko" in production).
    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    /// Reads only the last cached observation. The dashboard can use this to
    /// avoid a network call; `None` honestly means there is no dollar figure.
    pub fn last_cached(&self) -> Option<Prices> {
        self.cache
            .lock()
            .expect("price cache lock")
            .as_ref()
            .map(|cached| cached.prices)
    }

    /// Fetches through the 60/300-second policy. Refresh failures can fall
    /// back to a last-known answer only until the 300-second hard limit.
    pub async fn prices(&self) -> Result<Prices, PriceError> {
        self.prices_at(Utc::now()).await
    }

    /// Deterministic clock seam for cache tests; production calls `prices`.
    pub async fn prices_at(&self, now: DateTime<Utc>) -> Result<Prices, PriceError> {
        if let Some(cached) = self.cache.lock().expect("price cache lock").clone()
            && cached.usable(now)
        {
            return Ok(cached.prices);
        }

        match self.source.fetch().await {
            Ok(prices) => {
                // A network answer is normally stamped after this call's
                // original `now`. Permit that bounded round-trip skew, clamp
                // receipt to the later instant, but refuse a wildly wrong clock.
                let source_lead = prices.fetched_at.signed_duration_since(now);
                let received_at = now.max(prices.fetched_at);
                let answer = CachedPrices {
                    prices,
                    received_at,
                };
                if source_lead
                    > chrono::Duration::from_std(MAX_CLOCK_SKEW).expect("clock-skew duration")
                    || !answer.last_known(received_at)
                {
                    return Err(PriceError::Http(
                        "source returned a future or stale fetched_at".into(),
                    ));
                }
                *self.cache.lock().expect("price cache lock") = Some(answer);
                Ok(prices)
            }
            Err(err) => {
                if let Some(cached) = self.cache.lock().expect("price cache lock").clone()
                    && cached.last_known(now)
                {
                    return Ok(cached.prices);
                }
                Err(err)
            }
        }
    }

    /// Applies the peg band. Enforce refuses drift/unavailability; override
    /// always proceeds and marks provenance. With no override-time answer,
    /// zero ppm fields mean "not observed", never a claim that price was zero.
    pub async fn check(&self) -> Result<GuardDecision, SpendGuardError> {
        self.check_at(Utc::now()).await
    }

    /// Clock-injected form of `check`, used by exact cache/boundary tests.
    pub async fn check_at(&self, now: DateTime<Utc>) -> Result<GuardDecision, SpendGuardError> {
        let observed = self.prices_at(now).await;
        match (self.mode, observed) {
            (SpendGuardMode::Enforce, Ok(prices)) if within_band(prices.usdc_ppm) => {
                Ok(GuardDecision {
                    stamp: PriceStamp {
                        usdc_ppm: prices.usdc_ppm,
                        sol_ppm: prices.sol_ppm,
                        fetched_at: prices.fetched_at,
                        source: self.source_name.to_string(),
                    },
                    mode: self.mode,
                })
            }
            (SpendGuardMode::Enforce, Ok(prices)) => Err(SpendGuardError::PegDrift {
                usdc_ppm: prices.usdc_ppm,
                fetched_at: prices.fetched_at,
            }),
            (SpendGuardMode::Enforce, Err(_)) => Err(SpendGuardError::PriceUnavailable),
            (SpendGuardMode::Override, observed) => {
                let prices = observed.ok();
                Ok(GuardDecision {
                    stamp: PriceStamp {
                        usdc_ppm: prices.map_or(0, |p| p.usdc_ppm),
                        sol_ppm: prices.map_or(0, |p| p.sol_ppm),
                        fetched_at: prices.map_or(now, |p| p.fetched_at),
                        source: "override".into(),
                    },
                    mode: self.mode,
                })
            }
        }
    }
}

/// True exactly on the inclusive ±5,000 ppm band, with unsigned arithmetic.
pub const fn within_band(usdc_ppm: u32) -> bool {
    usdc_ppm.abs_diff(ONE_USD_PPM) <= PEG_TOLERANCE_PPM
}

/// Builds the default simple-price URL with six decimals: those answers are
/// exactly representable in ppm, unlike `precision=full` (A-093). No rounding.
fn default_endpoint(host: &str) -> String {
    format!("{host}/api/v3/simple/price?ids=usd-coin%2Csolana&vs_currencies=usd&precision=6")
}

/// Reads a nonnegative u64 mock setting without accepting floats or signs.
fn env_u64(name: &str) -> Result<u64, PriceError> {
    std::env::var(name)
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .ok_or_else(|| PriceError::Config(format!("{name} must be a nonnegative integer")))
}

/// Parses CoinGecko's `{asset: {usd: decimal}}` response into integer ppm.
pub fn parse_simple_price(body: &str, fetched_at: DateTime<Utc>) -> Result<Prices, PriceError> {
    let root: serde_json::Value = serde_json::from_str(body)
        .map_err(|err| PriceError::Parse(format!("invalid JSON: {err}")))?;
    let usdc = decimal_field(&root, "usd-coin")?;
    let sol = decimal_field(&root, "solana")?;
    Ok(Prices {
        usdc_ppm: u32::try_from(usdc)
            .map_err(|_| PriceError::Parse("USDC ppm exceeds u32".into()))?,
        sol_ppm: sol,
        fetched_at,
    })
}

/// Extracts one decimal token and hands its original text to the integer parser.
fn decimal_field(root: &serde_json::Value, asset: &str) -> Result<u64, PriceError> {
    let value = root
        .get(asset)
        .and_then(|entry| entry.get("usd"))
        .ok_or_else(|| PriceError::Parse(format!("missing {asset}.usd")))?;
    let text = match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        _ => return Err(PriceError::Parse(format!("{asset}.usd is not a decimal"))),
    };
    decimal_to_ppm(&text)
}

/// Converts a nonnegative base-10 decimal to ppm using only checked integer
/// arithmetic. Exponents are supported exactly; inexact sub-ppm input fails.
pub fn decimal_to_ppm(input: &str) -> Result<u64, PriceError> {
    let text = input.trim();
    if text.is_empty() || text.starts_with('-') {
        return Err(PriceError::Parse("price must be nonnegative".into()));
    }
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) if !exponent.contains(['e', 'E']) => {
            let exponent = exponent
                .parse::<i32>()
                .map_err(|_| PriceError::Parse("invalid exponent".into()))?;
            (mantissa, exponent)
        }
        Some(_) => return Err(PriceError::Parse("multiple exponents".into())),
        None => (unsigned, 0),
    };
    let mut parts = mantissa.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(PriceError::Parse("invalid decimal".into()));
    }
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_start_matches('0');
    let mut value = if significant.is_empty() {
        0_u64
    } else {
        significant
            .parse::<u64>()
            .map_err(|_| PriceError::Parse("price exceeds u64".into()))?
    };
    let scale = i64::from(exponent) - fraction.len() as i64 + 6;
    if scale >= 0 {
        let factor = 10_u64
            .checked_pow(
                u32::try_from(scale).map_err(|_| PriceError::Parse("scale overflow".into()))?,
            )
            .ok_or_else(|| PriceError::Parse("price exceeds u64".into()))?;
        value = value
            .checked_mul(factor)
            .ok_or_else(|| PriceError::Parse("price exceeds u64".into()))?;
    } else {
        let divisor = 10_u64
            .checked_pow(
                u32::try_from(-scale).map_err(|_| PriceError::Parse("scale overflow".into()))?,
            )
            .ok_or_else(|| PriceError::Parse("price has inexact sub-ppm digits".into()))?;
        if value % divisor != 0 {
            return Err(PriceError::Parse(
                "price has nonzero precision below one ppm".into(),
            ));
        }
        value /= divisor;
    }
    Ok(value)
}

/// Resolves the evidence file for an ops crate. Tests can redirect writes with
/// SPEND_GUARD_RECORD_PATH; the default is the repo's deploy/devnet-m11.json.
pub fn operation_record_path(manifest_dir: &str) -> std::path::PathBuf {
    std::env::var_os("SPEND_GUARD_RECORD_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(manifest_dir).join("../../deploy/devnet-m11.json"))
}

/// Appends one new operation to the JSON evidence document's
/// `spend_guard_operations` array. Existing operations are never edited;
/// historical pre-M15 operations deliberately receive no invented price.
pub fn append_operation_record(
    path: &std::path::Path,
    operation: &str,
    signature: &str,
    detail: serde_json::Value,
    decision: &GuardDecision,
) -> Result<(), PriceError> {
    let raw = std::fs::read_to_string(path).map_err(|err| PriceError::Io(err.to_string()))?;
    let mut root: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|err| PriceError::Parse(format!("operation record JSON: {err}")))?;
    let object = root
        .as_object_mut()
        .ok_or_else(|| PriceError::Parse("operation record root is not an object".into()))?;
    let operations = object
        .entry("spend_guard_operations")
        .or_insert_with(|| serde_json::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| PriceError::Parse("spend_guard_operations is not an array".into()))?;
    let stamp =
        serde_json::to_value(&decision.stamp).map_err(|err| PriceError::Parse(err.to_string()))?;
    let mut stamp = stamp;
    stamp["mode"] = serde_json::Value::String(decision.mode.as_str().into());
    operations.push(serde_json::json!({
        "operation": operation,
        "signature": signature,
        "detail": detail,
        "recorded_at": Utc::now(),
        "spend_guard": stamp,
    }));
    let encoded =
        serde_json::to_string_pretty(&root).map_err(|err| PriceError::Parse(err.to_string()))?;
    let temporary = path.with_extension("json.spend-guard.tmp");
    std::fs::write(&temporary, format!("{encoded}\n"))
        .map_err(|err| PriceError::Io(err.to_string()))?;
    std::fs::rename(&temporary, path).map_err(|err| PriceError::Io(err.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests;
