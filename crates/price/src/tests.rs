use super::*;
use chrono::TimeZone;

/// Reqwest 0.12 transport used only by the explicitly enabled live smoke.
struct LiveHttp(reqwest::Client);

impl HttpGet for LiveHttp {
    /// Forwards every supplied header and never logs the request.
    fn get_text<'a>(&'a self, url: &'a str, headers: &'a [(&'a str, &'a str)]) -> HttpFuture<'a> {
        Box::pin(async move {
            let mut request = self.0.get(url).timeout(Duration::from_secs(10));
            for &(name, value) in headers {
                request = request.header(name, value);
            }
            request
                .send()
                .await
                .map_err(|err| PriceError::Http(err.to_string()))?
                .error_for_status()
                .map_err(|err| PriceError::Http(err.to_string()))?
                .text()
                .await
                .map_err(|err| PriceError::Http(err.to_string()))
        })
    }
}

/// One call's owned `(name, value)` header list; naming it keeps clippy's
/// type-complexity lint meaningful instead of suppressing it.
type RecordedCall = Vec<(String, String)>;

/// Recording fake returns a valid six-decimal body and captures the exact
/// header list for each call without any network access.
#[derive(Clone, Default)] // std: cheap shared handles + an empty recording.
struct RecordingTransport {
    calls: Arc<Mutex<Vec<RecordedCall>>>,
}

impl RecordingTransport {
    /// Returns owned header pairs so assertions can outlive the request.
    fn calls(&self) -> Vec<RecordedCall> {
        self.calls.lock().expect("recorded headers").clone()
    }
}

impl HttpGet for RecordingTransport {
    /// Records exactly what the source supplied; the fake adds no headers.
    fn get_text<'a>(&'a self, _url: &'a str, headers: &'a [(&'a str, &'a str)]) -> HttpFuture<'a> {
        let recorded = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        self.calls.lock().expect("recorded headers").push(recorded);
        let body =
            include_str!("../tests/fixtures/coingecko-simple-price-six-decimals.json").to_string();
        Box::pin(async move { Ok(body) })
    }
}

/// Constructs a source directly so the keyed/keyless test never reads ambient
/// credentials or depends on the host's environment.
fn recording_source(
    transport: RecordingTransport,
    api_key: Option<&str>,
) -> CoinGeckoPriceSource<RecordingTransport> {
    CoinGeckoPriceSource {
        http: transport,
        api_key: api_key.map(str::to_string),
        analyst: false,
        endpoint: default_endpoint("https://api.coingecko.com"),
    }
}

#[tokio::test]
async fn every_call_has_user_agent_and_only_keyed_calls_have_key_header() {
    let keyless_transport = RecordingTransport::default();
    recording_source(keyless_transport.clone(), None)
        .fetch()
        .await
        .expect("keyless fixture");
    let keyed_transport = RecordingTransport::default();
    recording_source(keyed_transport.clone(), Some("test-only-key"))
        .fetch()
        .await
        .expect("keyed fixture");

    for (transport, has_key) in [(keyless_transport, false), (keyed_transport, true)] {
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].first(),
            Some(&("User-Agent".into(), USER_AGENT.into()))
        );
        assert_eq!(calls[0].len(), if has_key { 2 } else { 1 });
        assert_eq!(
            calls[0]
                .iter()
                .any(|(name, value)| name == "x-cg-demo-api-key" && value == "test-only-key"),
            has_key
        );
    }
}

/// Fixed UTC instant keeps every cache and stamp assertion deterministic.
fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(seconds, 0).single().expect("test time")
}

/// A valid observation with independent USDC and SOL integer prices.
fn prices(usdc_ppm: u32) -> Prices {
    Prices {
        usdc_ppm,
        sol_ppm: 150_250_000,
        fetched_at: at(1_000),
    }
}

#[test]
fn peg_boundaries_are_inclusive_on_both_sides() {
    for passing in [995_000, 1_000_000, 1_005_000] {
        assert!(within_band(passing), "{passing} must pass");
    }
    for refused in [994_999, 1_005_001] {
        assert!(!within_band(refused), "{refused} must refuse");
    }
}

#[tokio::test]
async fn enforce_and_override_stamp_the_exact_boundary_decisions() {
    for (usdc_ppm, passing) in [
        (995_000, true),
        (994_999, false),
        (1_005_000, true),
        (1_005_001, false),
    ] {
        let guard = SpendGuard::mock(
            MockPriceSource::new(prices(usdc_ppm)),
            SpendGuardMode::Enforce,
        );
        let result = guard.check_at(at(1_000)).await;
        assert_eq!(result.is_ok(), passing, "boundary {usdc_ppm}");
        if passing {
            let decision = result.expect("passing boundary");
            assert_eq!(decision.stamp.usdc_ppm, usdc_ppm);
            assert_eq!(decision.stamp.source, "mock");
            assert_eq!(decision.mode, SpendGuardMode::Enforce);
        } else {
            assert_eq!(
                result.expect_err("drift must refuse"),
                SpendGuardError::PegDrift {
                    usdc_ppm,
                    fetched_at: at(1_000),
                }
            );
        }
    }
}

#[tokio::test]
async fn no_answer_is_typed_price_unavailable_in_enforce() {
    let guard = SpendGuard::mock(MockPriceSource::unavailable(), SpendGuardMode::Enforce);
    assert_eq!(
        guard.check_at(at(1_000)).await.expect_err("fail closed"),
        SpendGuardError::PriceUnavailable
    );
}

#[tokio::test]
async fn no_answer_passes_with_an_honest_override_stamp() {
    let guard = SpendGuard::mock(MockPriceSource::unavailable(), SpendGuardMode::Override);
    let decision = guard.check_at(at(2_000)).await.expect("override");
    assert_eq!(decision.mode, SpendGuardMode::Override);
    assert_eq!(decision.stamp.source, "override");
    assert_eq!(decision.stamp.usdc_ppm, 0);
    assert_eq!(decision.stamp.sol_ppm, 0);
    assert_eq!(decision.stamp.fetched_at, at(2_000));
}

#[tokio::test]
async fn override_with_an_observation_keeps_its_numbers_and_marks_override() {
    let guard = SpendGuard::mock(
        MockPriceSource::new(prices(994_999)),
        SpendGuardMode::Override,
    );
    let decision = guard.check_at(at(1_000)).await.expect("override");
    assert_eq!(decision.stamp.usdc_ppm, 994_999);
    assert_eq!(decision.stamp.sol_ppm, 150_250_000);
    assert_eq!(decision.stamp.source, "override");
}

#[tokio::test]
async fn cache_reuses_the_successful_answer_through_sixty_seconds() {
    let source = MockPriceSource::with_answers(vec![
        Ok(prices(1_000_000)),
        Err(PriceError::Http("second call must not happen".into())),
    ]);
    let guard = SpendGuard::mock(source.clone(), SpendGuardMode::Enforce);
    guard.prices_at(at(1_000)).await.expect("first fetch");
    guard.prices_at(at(1_060)).await.expect("cached fetch");
    assert_eq!(source.calls(), 1, "60 seconds is still the fast path");
}

#[tokio::test]
async fn cache_can_use_last_known_after_a_failed_refresh_until_300_seconds() {
    let source = MockPriceSource::with_answers(vec![
        Ok(prices(1_000_000)),
        Err(PriceError::Http("offline".into())),
    ]);
    let guard = SpendGuard::mock(source.clone(), SpendGuardMode::Enforce);
    guard.prices_at(at(1_000)).await.expect("first fetch");
    let cached = guard.prices_at(at(1_061)).await.expect("last known");
    assert_eq!(cached, prices(1_000_000));
    assert_eq!(source.calls(), 2, "the 60-second fast path expired");
}

#[tokio::test]
async fn cache_treats_300_seconds_as_the_hard_staleness_limit() {
    let source = MockPriceSource::with_answers(vec![
        Ok(prices(1_000_000)),
        Err(PriceError::Http("offline".into())),
    ]);
    let guard = SpendGuard::mock(source, SpendGuardMode::Enforce);
    guard.prices_at(at(1_000)).await.expect("first fetch");
    assert_eq!(
        guard
            .prices_at(at(1_300))
            .await
            .expect("exactly 300 is not older"),
        prices(1_000_000)
    );
    assert_eq!(
        guard.check_at(at(1_301)).await.expect_err("stale fails"),
        SpendGuardError::PriceUnavailable
    );
}

#[tokio::test]
async fn post_fetch_timestamp_one_second_after_injected_now_is_accepted_and_cached() {
    let mut answer = prices(1_000_000);
    answer.fetched_at = at(1_001);
    let source = MockPriceSource::new(answer);
    let guard = SpendGuard::mock(source.clone(), SpendGuardMode::Enforce);
    let first = guard.check_at(at(1_000)).await.expect("round-trip delay");
    let second = guard.check_at(at(1_000)).await.expect("cached answer");
    assert_eq!(first.stamp.fetched_at, at(1_001));
    assert_eq!(second.stamp.fetched_at, first.stamp.fetched_at);
    assert_eq!(source.calls(), 1, "the cached answer must not refetch");
}

#[tokio::test]
async fn prices_with_real_clock_accepts_production_shaped_mock_answer() {
    let answer = Prices {
        fetched_at: Utc::now(),
        ..prices(1_000_000)
    };
    let guard = SpendGuard::mock(MockPriceSource::new(answer), SpendGuardMode::Enforce);
    let observed = guard.prices().await.expect("real-clock fetch");
    assert_eq!(observed, answer);
}

#[tokio::test]
async fn answer_more_than_120_seconds_in_the_future_is_refused() {
    let mut answer = prices(1_000_000);
    answer.fetched_at = at(1_121);
    let guard = SpendGuard::mock(MockPriceSource::new(answer), SpendGuardMode::Enforce);
    assert_eq!(
        guard.check_at(at(1_000)).await.expect_err("future answer"),
        SpendGuardError::PriceUnavailable
    );

    // Exactly 120 seconds is the permitted skew boundary, not a stale answer.
    answer.fetched_at = at(1_120);
    let boundary = SpendGuard::mock(MockPriceSource::new(answer), SpendGuardMode::Enforce);
    boundary
        .check_at(at(1_000))
        .await
        .expect("120-second skew boundary");
}

#[test]
fn recorded_coingecko_fixture_parses_to_integer_ppm() {
    let fixture = include_str!("../tests/fixtures/coingecko-simple-price.json");
    let parsed = parse_simple_price(fixture, at(1_000)).expect("fixture parses");
    assert_eq!(parsed.usdc_ppm, 999_900);
    assert_eq!(parsed.sol_ppm, 150_250_000);
    assert_eq!(parsed.fetched_at, at(1_000));
}

#[test]
fn full_precision_live_answer_is_refused_instead_of_rounded() {
    // The director's 2026-12-09 live response has nonzero sub-ppm digits.
    // Asking for six decimals makes the response exact in ppm; rounding this
    // body could silently move a value across the guard's 0.5% boundary.
    let body = r#"{"usd-coin":{"usd":0.9996953322866963},"solana":{"usd":59.3792135495788}}"#;
    let error = parse_simple_price(body, at(1_000)).expect_err("sub-ppm must refuse");
    assert!(
        error
            .to_string()
            .contains("nonzero precision below one ppm"),
        "{error}"
    );
}

#[test]
fn default_endpoint_requests_six_decimal_places() {
    let endpoint = default_endpoint("https://api.coingecko.com");
    assert!(endpoint.contains("precision=6"), "{endpoint}");
    assert!(!endpoint.contains("precision=full"), "{endpoint}");
}

#[test]
fn recorded_six_decimal_live_fixture_parses_exactly() {
    let fixture = include_str!("../tests/fixtures/coingecko-simple-price-six-decimals.json");
    let parsed = parse_simple_price(fixture, at(1_000)).expect("six-decimal fixture parses");
    assert_eq!(parsed.usdc_ppm, 999_724);
    assert_eq!(parsed.sol_ppm, 59_373_979);
    assert_eq!(parsed.fetched_at, at(1_000));
}

#[test]
fn parser_accepts_decimal_strings_and_exponents_without_floats() {
    let parsed = parse_simple_price(
        r#"{"usd-coin":{"usd":"0.999900"},"solana":{"usd":"1.5025e2"}}"#,
        at(1_000),
    )
    .expect("exact decimals parse");
    assert_eq!(parsed.usdc_ppm, 999_900);
    assert_eq!(parsed.sol_ppm, 150_250_000);
    assert_eq!(decimal_to_ppm("0.000001").expect("one ppm"), 1);
    assert_eq!(decimal_to_ppm("1.23000000").expect("zeros"), 1_230_000);
}

#[test]
fn parser_refuses_negative_nonnumeric_and_inexact_sub_ppm_values() {
    for invalid in ["-1", "nope", "0.0000001", "1e-100", "1.2.3"] {
        assert!(decimal_to_ppm(invalid).is_err(), "accepted {invalid}");
    }
}

#[test]
fn operation_record_appends_price_source_and_mode_without_editing_history() {
    let directory = tempfile::tempdir().expect("temporary record directory");
    let path = directory.path().join("devnet-m11.json");
    std::fs::write(&path, r#"{"prepay":{"sig":"historical"}}"#).expect("seed record");
    let decision = GuardDecision {
        stamp: PriceStamp {
            usdc_ppm: 999_900,
            sol_ppm: 150_250_000,
            fetched_at: at(1_000),
            source: "coingecko".into(),
        },
        mode: SpendGuardMode::Enforce,
    };
    append_operation_record(
        &path,
        "prepay_renter",
        "new-signature",
        serde_json::json!({"amount_micro_usdc": 200_000}),
        &decision,
    )
    .expect("append record");
    let root: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read record"))
            .expect("record JSON");
    assert_eq!(root["prepay"]["sig"], "historical");
    let operation = &root["spend_guard_operations"][0];
    assert_eq!(operation["operation"], "prepay_renter");
    assert_eq!(operation["signature"], "new-signature");
    assert_eq!(operation["detail"]["amount_micro_usdc"], 200_000);
    assert_eq!(operation["spend_guard"]["usdc_ppm"], 999_900);
    assert_eq!(operation["spend_guard"]["sol_ppm"], 150_250_000);
    assert_eq!(operation["spend_guard"]["source"], "coingecko");
    assert_eq!(operation["spend_guard"]["mode"], "enforce");
    assert_eq!(
        operation["spend_guard"]["fetched_at"],
        serde_json::to_value(at(1_000)).expect("chrono wire form")
    );
    let override_decision = GuardDecision {
        stamp: PriceStamp {
            usdc_ppm: 0,
            sol_ppm: 0,
            fetched_at: at(2_000),
            source: "override".into(),
        },
        mode: SpendGuardMode::Override,
    };
    append_operation_record(
        &path,
        "post_root",
        "override-signature",
        serde_json::json!({"window": 42}),
        &override_decision,
    )
    .expect("append override record");
    let root: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read twice"))
            .expect("record JSON");
    assert_eq!(root["prepay"]["sig"], "historical");
    assert_eq!(
        root["spend_guard_operations"].as_array().map(Vec::len),
        Some(2)
    );
    let post_root = &root["spend_guard_operations"][1];
    assert_eq!(post_root["operation"], "post_root");
    assert_eq!(post_root["spend_guard"]["source"], "override");
    assert_eq!(post_root["spend_guard"]["mode"], "override");
    assert_eq!(post_root["spend_guard"]["usdc_ppm"], 0);
    assert!(
        !directory
            .path()
            .join("devnet-m11.json.spend-guard.tmp")
            .exists()
    );
}

/// Live API proof is deliberately outside normal CI. Run explicitly with:
/// `COINGECKO_API_KEY=… cargo test -p tributary-price coingecko_live_smoke -- --ignored`.
#[tokio::test]
#[ignore = "live CoinGecko; requires COINGECKO_API_KEY and an explicit --ignored run"]
async fn coingecko_live_smoke() {
    assert!(
        std::env::var("COINGECKO_API_KEY").is_ok_and(|key| !key.is_empty()),
        "COINGECKO_API_KEY is required for the live smoke test"
    );
    let source = CoinGeckoPriceSource::from_env(LiveHttp(reqwest::Client::new()))
        .expect("production source");
    let prices = source.fetch().await.expect("live CoinGecko answer");
    assert!(prices.usdc_ppm > 0);
    assert!(prices.sol_ppm > 0);
    assert!(
        Utc::now()
            .signed_duration_since(prices.fetched_at)
            .num_seconds()
            <= 300
    );
}

/// Explicit keyless public-host proof (A-094/A-095): run with
/// `cargo test -p tributary-price coingecko_public_keyless_live_smoke -- --ignored --nocapture`.
/// Direct construction guarantees no ambient key or Pro endpoint can hide a
/// missing User-Agent. Both checks use the full production guard path; equal
/// timestamps prove the second answer came from cache rather than a new fetch.
#[tokio::test]
#[ignore = "explicit live public CoinGecko request without an API key"]
async fn coingecko_public_keyless_live_smoke() {
    let source = CoinGeckoPriceSource {
        http: LiveHttp(reqwest::Client::new()),
        api_key: None,
        analyst: false,
        endpoint: default_endpoint("https://api.coingecko.com"),
    };
    let guard = SpendGuard::new(Arc::new(source), "coingecko", SpendGuardMode::Enforce);
    let first = guard.check().await.expect("first full guard check");
    let second = guard.check().await.expect("cached full guard check");
    assert!(first.stamp.usdc_ppm > 0 && first.stamp.sol_ppm > 0);
    assert_eq!(first.stamp.fetched_at, second.stamp.fetched_at);
    println!(
        "keyless public CoinGecko through check(): usdc_ppm={} sol_ppm={}",
        first.stamp.usdc_ppm, first.stamp.sol_ppm
    );
}
