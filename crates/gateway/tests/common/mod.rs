//! Shared integration-test harness: dual-DB pools (SQLite tempfile + Postgres
//! via env) and a hand-rolled axum mock upstream. Never contacts real OpenAI.

#![allow(dead_code)] // helpers are shared across test binaries' needs

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use sha2::{Digest, Sha256};
#[cfg(not(windows))]
use sqlx::sqlite::SqliteConnectOptions;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tower::ServiceExt;
use tributary_control as control;
use tributary_control::chain::{
    ChainDoor, ChainError, ChainFuture, ChainReader, ChainSigner, PrepaidRecord, PrepayIntent,
    RefundIntent, SignedTransaction,
};
use tributary_crypto::{MasterKey, row_ad, seal};
use tributary_gateway::build_full_app_with_chain;
use tributary_gateway::config::Config;
use tributary_gateway::db;
use tributary_gateway::keys;

/// A database under test plus anything that must outlive the pool.
pub struct TestDb {
    pub name: &'static str,
    pub pool: db::Db,
    _keep_alive: Option<tempfile::TempDir>,
}

/// SQLite (always, tempfile per AGENTS test convention) + Postgres when
/// `TRIBUTARY_TEST_DATABASE_URL` is set (CI always sets it).
pub async fn test_dbs() -> Vec<TestDb> {
    let mut dbs = vec![sqlite_db().await];
    match std::env::var("TRIBUTARY_TEST_DATABASE_URL") {
        Ok(url) => match db::Db::connect(&url).await {
            Ok(db) => {
                db::run_migrations(&db).await.expect("postgres migrations");
                dbs.push(TestDb {
                    name: "postgres",
                    pool: db,
                    _keep_alive: None,
                });
            }
            // PANIC, not skip (final-scan): a silent skip turns a
            // red dual-DB suite green SQLite-only — proven to hide a
            // mis-forwarded env var behind a 100%-pass run. Opt out
            // explicitly with TRIBUTARY_ALLOW_PG_SKIP=1.
            Err(err) => {
                if std::env::var("TRIBUTARY_ALLOW_PG_SKIP").is_ok() {
                    eprintln!("postgres tests skipped (allowed): {err:#}");
                } else {
                    panic!(
                        "TRIBUTARY_TEST_DATABASE_URL is set but Postgres connect \
                         failed — refusing to silently pass SQLite-only: {err:#}"
                    );
                }
            }
        },
        Err(_) => eprintln!(
            "TRIBUTARY_TEST_DATABASE_URL unset — Postgres half of the dual-DB \
             suite is skipped (CI always sets it)"
        ),
    }
    dbs
}

async fn sqlite_db() -> TestDb {
    // Linux/CI: real tempfile — absolute /tmp paths round-trip through the
    // sqlx URL form fine.
    #[cfg(not(windows))]
    {
        use sqlx::ConnectOptions;
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("gateway-test.db");
        // Pre-create the file (zero length = valid empty SQLite db) because
        // the URL round-trip does not carry create_if_missing.
        std::fs::File::create(&file).expect("pre-create sqlite file");
        let url = SqliteConnectOptions::new()
            .filename(&file)
            .to_url_lossy()
            .to_string();
        let pool = db::Db::connect(&url).await.expect("sqlite connect");
        db::run_migrations(&pool).await.expect("sqlite migrations");
        TestDb {
            name: "sqlite",
            pool,
            _keep_alive: Some(dir),
        }
    }
    // Windows-local (cargo.exe interop) only: sqlx 0.9's Any driver takes
    // URLs exclusively and its URL round-trip cannot express absolute
    // Windows paths (the drive colon parses as a port separator), nor do
    // relative paths resolve from the UNC test cwd. Tests therefore use a
    // single-connection in-memory database; CI on Linux always exercises
    // the real tempfile path above.
    #[cfg(windows)]
    {
        let pool = db::connect_sqlite_memory().await.expect("sqlite memory");
        db::run_migrations(&pool).await.expect("sqlite migrations");
        TestDb {
            name: "sqlite",
            pool,
            _keep_alive: None,
        }
    }
}

/// Seeds one pool key; returns `(raw_key, row_id)`.
///
/// `pool_id: None` produces an M1-relic key (rejected by the gateway) —
/// useful for auth-failure cases that never reach routing.
pub async fn seed_key(
    pool: &db::Db,
    pool_id: Option<&str>,
    status: &str,
    expires_at: Option<i64>,
    user_id: Option<&str>,
) -> (String, String) {
    let key = keys::generate_key();
    let id = db::new_id();
    db::insert_pool_key(
        pool,
        &db::NewPoolKey {
            id: id.clone(),
            key_hash: key.key_hash,
            key_prefix: key.key_prefix,
            kind: "live".to_string(),
            status: status.to_string(),
            expires_at,
            user_id: user_id.map(str::to_string),
            pool_id: pool_id.map(str::to_string),
            created_at: db::now_ms(),
        },
    )
    .await
    .expect("seed insert");
    (key.raw, id)
}

/// The upstream mock's scripted behavior.
#[derive(Clone)]
pub enum MockMode {
    /// 200 JSON completion with usage {prompt_tokens: 11, completion_tokens: 7}.
    NonStream,
    /// 200 SSE stream; `with_usage` controls the final usage chunk.
    Stream { with_usage: bool },
    /// JSON error with the given status.
    Error(u16),
}

#[derive(Debug, Clone)]
pub struct Captured {
    pub auth: Option<String>,
    pub body: serde_json::Value,
}

#[derive(Clone)]
pub struct MockUpstream {
    pub base_url: String,
    pub captured: Arc<Mutex<Vec<Captured>>>,
}

impl MockUpstream {
    /// How many requests reached the mock upstream (the "never served
    /// traffic" assertion for denied paths).
    pub fn captured_count(&self) -> usize {
        self.captured.lock().unwrap().len()
    }
}

pub async fn spawn_mock(mode: MockMode) -> MockUpstream {
    let captured: Arc<Mutex<Vec<Captured>>> = Arc::new(Mutex::new(Vec::new()));
    let state = (mode, captured.clone());

    let app = Router::new()
        .route(
            "/models",
            axum::routing::get(|headers: HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                if auth == format!("Bearer {TEST_UPSTREAM_KEY}") {
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "object": "list",
                            "data": [{"id": "m-test", "object": "model"}]
                        })),
                    )
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(serde_json::json!({"error": {"message": "bad key"}})),
                    )
                }
            }),
        )
        .route(
            "/chat/completions",
            post(
                |State(state): State<(MockMode, Arc<Mutex<Vec<Captured>>>)>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    let (mode, captured) = state;
                    {
                        let mut guard = captured.lock().unwrap();
                        guard.push(Captured {
                            auth: headers
                                .get(header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string),
                            body: serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
                        });
                    }
                    match mode {
                        MockMode::NonStream => Json(serde_json::json!({
                            "id": "chatcmpl-mock",
                            "object": "chat.completion",
                            "model": "m-test",
                            "choices": [{
                                "index": 0,
                                "message": {"role": "assistant", "content": "Hello!"},
                                "finish_reason": "stop",
                            }],
                            "usage": {"prompt_tokens": 11, "completion_tokens": 7},
                        }))
                        .into_response(),
                        MockMode::Stream { with_usage } => Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "text/event-stream")
                            .body(Body::from(sse_script(with_usage)))
                            .unwrap(),
                        MockMode::Error(code) => (
                            StatusCode::from_u16(code).unwrap(),
                            Json(serde_json::json!({
                                "error": {"message": "mock boom", "type": "server_error"}
                            })),
                        )
                            .into_response(),
                    }
                },
            ),
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        captured,
    }
}

fn sse_script(with_usage: bool) -> String {
    let chunk = |delta: &str| {
        format!(
            "data: {{\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"m-test\",\"choices\":[{{\"index\":0,\"delta\":{delta}}}]}}\n\n"
        )
    };
    let mut script = String::new();
    script.push_str(&chunk(r#"{"role":"assistant","content":"Hel"}"#));
    script.push_str(&chunk(r#"{"content":"lo"}"#));
    script.push_str("data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"m-test\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n");
    if with_usage {
        script.push_str("data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"m-test\",\"choices\":[],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":3}}\n\n");
    }
    script.push_str("data: [DONE]\n\n");
    script
}

/// Upstream key used by tests — proves pool keys are swapped for provider keys.
pub const TEST_UPSTREAM_KEY: &str = "sk-test-upstream-key";

/// Fixed 32-byte test master key (hex) shared by seeding and the app config.
pub const TEST_MASTER_HEX: &str =
    "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

/// The test master key instance (same bytes everywhere in a test run).
pub fn test_master() -> MasterKey {
    MasterKey::from_hex(TEST_MASTER_HEX).expect("test master key parses")
}

#[derive(Default)]
struct TestChainInner {
    records: std::collections::BTreeMap<String, i64>,
    secrets: std::collections::BTreeMap<String, String>,
    pending: std::collections::BTreeMap<String, (String, i64)>,
}

#[derive(Clone, Default)]
struct TestChain {
    inner: Arc<Mutex<TestChainInner>>,
}

static TEST_CHAIN: LazyLock<TestChain> = LazyLock::new(TestChain::default);

impl TestChain {
    fn lock(&self) -> std::sync::MutexGuard<'_, TestChainInner> {
        self.inner.lock().expect("test chain lock")
    }

    fn door(&self) -> ChainDoor {
        ChainDoor {
            reader: Arc::new(self.clone()),
            signer: Arc::new(self.clone()),
        }
    }

    fn broadcast(&self, wallet: &TestWallet, transaction: &SignedTransaction) -> String {
        let parts: Vec<&str> = transaction.transaction.split('/').collect();
        assert_eq!(parts.len(), 4, "prepay transaction shape");
        assert_eq!(parts[0], "prepay");
        assert_eq!(parts[2], wallet.address);
        let amount = parts[3].parse::<i64>().expect("prepay amount");
        self.lock().pending.insert(
            transaction.signature.clone(),
            (parts[1].to_string(), amount),
        );
        transaction.signature.clone()
    }

    fn confirm(&self, signature: &str) {
        let (renter, amount) = self
            .lock()
            .pending
            .remove(signature)
            .expect("confirmed pending prepay");
        let mut inner = self.lock();
        let record = inner.records.entry(renter).or_insert(0);
        *record = record.saturating_add(amount);
    }
}

impl ChainReader for TestChain {
    fn prepaid_record(
        &self,
        renter: &str,
    ) -> ChainFuture<'_, Result<Option<PrepaidRecord>, ChainError>> {
        let found = self
            .lock()
            .records
            .get(renter)
            .copied()
            .map(|amount_micros| PrepaidRecord {
                renter: renter.to_string(),
                amount_micros,
            });
        Box::pin(async move { Ok(found) })
    }
}

impl ChainSigner for TestChain {
    fn sign_prepay(
        &self,
        intent: &PrepayIntent,
    ) -> ChainFuture<'_, Result<SignedTransaction, ChainError>> {
        if intent.renter != intent.renter_key || intent.amount_micros <= 0 {
            return Box::pin(async { Err(ChainError("WrongSourceOwner".into())) });
        }
        let transaction = format!(
            "prepay/{}/{}/{}",
            intent.renter, intent.renter_key, intent.amount_micros
        );
        let signature = test_digest(&transaction);
        Box::pin(async move {
            Ok(SignedTransaction {
                transaction,
                signature,
            })
        })
    }

    fn send_refund(&self, _intent: &RefundIntent) -> ChainFuture<'_, Result<String, ChainError>> {
        Box::pin(async { Err(ChainError("UnsupportedInLegacyFixture".into())) })
    }

    fn verify_wallet_signature(&self, wallet: &str, message: &str, signature: &str) -> bool {
        self.lock().secrets.get(wallet).is_some_and(|secret| {
            signature == format!("wallet-sig:{}", test_digest(&format!("{secret}|{message}")))
        })
    }
}

struct TestWallet {
    address: String,
    secret: String,
}

impl TestWallet {
    fn new(seed: &str) -> Self {
        let address = test_base58(Sha256::digest(seed.as_bytes()).into());
        let secret = test_digest(&format!("{seed}-secret"));
        TEST_CHAIN
            .lock()
            .secrets
            .insert(address.clone(), secret.clone());
        Self { address, secret }
    }

    fn sign(&self, message: &str) -> String {
        format!(
            "wallet-sig:{}",
            test_digest(&format!("{}|{message}", self.secret))
        )
    }
}

fn test_digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn test_base58(bytes: [u8; 32]) -> String {
    const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits = Vec::new();
    for &byte in &bytes {
        let mut carry = u32::from(byte);
        for digit in &mut digits {
            carry += u32::from(*digit) << 8;
            *digit = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut out: String = bytes
        .iter()
        .take_while(|&&byte| byte == 0)
        .map(|_| '1')
        .collect();
    out.extend(
        digits
            .iter()
            .rev()
            .map(|digit| ALPHABET[usize::from(*digit)] as char),
    );
    out
}

pub fn install_test_chain(
    state: &mut tributary_gateway::state::AppState,
    control: &mut control::ControlState,
) {
    let wallet = control::wallet::WalletService::new(TEST_CHAIN.door());
    state.quota.set_wallet(wallet.clone());
    control.wallet = wallet;
}

pub async fn fund_wallet(app: &Router, email: &str, password: &str, seed: &str) -> String {
    let wallet = TestWallet::new(seed);
    let (status, login) = public_api(
        app,
        "POST",
        "/api/v1/auth/login",
        "",
        Some(&serde_json::json!({"email": email, "password": password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "member login: {login}");
    let token = login["token"].as_str().expect("member token");
    let (status, challenge) =
        public_api(app, "GET", "/api/v1/me/wallet/challenge", token, None).await;
    assert_eq!(status, StatusCode::OK, "wallet challenge: {challenge}");
    let message = challenge["message"].as_str().expect("challenge message");
    let (status, bound) = public_api(
        app,
        "PUT",
        "/api/v1/me/wallet",
        token,
        Some(&serde_json::json!({"wallet": wallet.address, "signature": wallet.sign(message)})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "wallet binding: {bound}");
    let (status, topup) = public_api(
        app,
        "POST",
        "/api/v1/me/wallet/topups",
        token,
        Some(&serde_json::json!({"amount_micros": 1_000_000_000_000_000_i64})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "wallet top-up: {topup}");
    let transaction = SignedTransaction {
        transaction: topup["transaction"].as_str().expect("transaction").into(),
        signature: topup["signature"].as_str().expect("signature").into(),
    };
    let signature = TEST_CHAIN.broadcast(&wallet, &transaction);
    TEST_CHAIN.confirm(&signature);
    wallet.address
}

async fn public_api(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<&serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let request = match body {
        Some(body) => builder.body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("API request");
    let response = app.clone().oneshot(request).await.expect("API response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("API body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// Builds the merged app exactly like `serve` does (data + control plane).
/// M4: SMTP stays unconfigured in tests — email alerts take the
/// log-fallback path (the outbox row still persists for assertions).
/// A-019: trusted proxies default to NONE (socket address decides).
pub async fn test_app(pool: db::Db, _mock: &MockUpstream) -> Router {
    test_app_with_trusted(pool, _mock, &[]).await
}

/// Same as [`test_app`] with an explicit trusted-proxy list (A-019
/// journeys: the socket simulates the reverse proxy).
pub async fn test_app_with_trusted(pool: db::Db, _mock: &MockUpstream, trusted: &[&str]) -> Router {
    let config = Config {
        database_url: String::new(),
        master_key: test_master(),
        bind: String::new(),
        default_models: vec!["m-test".to_string(), "m-other".to_string()],
        log_json: false,
        smtp: None,
        geoip_db_path: None,
        trusted_proxies: trusted
            .iter()
            .filter_map(|c| tributary_common::net::Cidr::parse(c))
            .collect(),
        // No static layer in tests — ServeDir is opt-in (TRIBUTARY_STATIC_DIR).
        static_dir: None,
    };
    build_full_app_with_chain(pool, config, TEST_CHAIN.door())
        .await
        .expect("build full app")
}

/// Seeds one organization; returns its id.
pub async fn seed_org(pool: &db::Db) -> String {
    let id = db::new_id();
    control::db::insert_org(
        pool,
        &control::db::OrgRow {
            id: id.clone(),
            name: "Test Org".into(),
            slug: format!("org-{id}"),
            settings: "{}".into(),
            created_at: db::now_ms(),
        },
    )
    .await
    .expect("seed org");
    id
}

/// Seeds one pool with the given model allowlist; returns its id.
pub async fn seed_pool(pool: &db::Db, org_id: &str, models: &[&str]) -> String {
    let id = db::new_id();
    control::db::insert_pool(
        pool,
        &control::db::PoolRow {
            id: id.clone(),
            org_id: org_id.to_string(),
            name: "Test Pool".into(),
            kind: "org".into(),
            model_allowlist: serde_json::to_string(&models).unwrap(),
            status: "active".into(),
            currency: "usd".into(),
            created_at: db::now_ms(),
        },
    )
    .await
    .expect("seed pool");
    id
}

/// Seeds one envelope-encrypted provider key (health ok); returns its id.
pub async fn seed_provider_key(
    pool: &db::Db,
    pool_id: &str,
    base_url: &str,
    raw_upstream_key: &str,
) -> String {
    let id = db::new_id();
    let sealed = seal(
        &test_master(),
        raw_upstream_key.as_bytes(),
        &row_ad("provider_keys", &id),
    )
    .expect("seal provider key");
    let chars: Vec<char> = raw_upstream_key.chars().collect();
    let key_prefix = format!(
        "{}…{}",
        chars[..5].iter().collect::<String>(),
        chars[chars.len() - 4..].iter().collect::<String>()
    );
    control::db::insert_provider_key(
        pool,
        &control::db::ProviderKeyRow {
            id: id.clone(),
            pool_id: pool_id.to_string(),
            provider: "openai".into(),
            base_url: base_url.to_string(),
            ciphertext: sealed.ciphertext,
            dek_wrapped: sealed.dek_wrapped,
            key_prefix,
            health: "ok".into(),
            last_validated_at: Some(db::now_ms()),
            status: "active".into(),
            created_at: db::now_ms(),
        },
    )
    .await
    .expect("seed provider key");
    id
}

/// A fully-routed test setup: org + pool + provider key + member pool key.
#[derive(Debug, Clone)]
pub struct Setup {
    pub org_id: String,
    pub pool_id: String,
    pub provider_key_id: String,
    pub key_id: String,
    /// Raw pool key (`sk-pool-…`) for the member.
    pub key_raw: String,
}

/// The standard happy-path setup every gateway test starts from.
pub async fn setup_working(pool: &db::Db, mock: &MockUpstream) -> Setup {
    let org_id = seed_org(pool).await;
    let pool_id = seed_pool(pool, &org_id, &["m-test", "m-other"]).await;
    let provider_key_id =
        seed_provider_key(pool, &pool_id, &mock.base_url, TEST_UPSTREAM_KEY).await;
    let (key_raw, key_id) = seed_key(pool, Some(&pool_id), "active", None, Some("user-1")).await;
    Setup {
        org_id,
        pool_id,
        provider_key_id,
        key_id,
        key_raw,
    }
}

pub fn chat_request(auth: Option<&str>, body: &serde_json::Value) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(key) = auth {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    builder.body(Body::from(body.to_string())).unwrap()
}

/// Polls until at least `min` usage events exist for the key (streaming rows
/// are written by a background task after the last byte).
pub async fn wait_for_usage(pool: &db::Db, key_id: &str, min: usize) -> Vec<db::UsageEventRow> {
    for _ in 0..100 {
        let rows = db::usage_events_for_key(pool, key_id)
            .await
            .expect("usage read");
        if rows.len() >= min {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("usage events for key {key_id} never reached {min}");
}

/// A minimal chat request body.
pub fn chat_body() -> serde_json::Value {
    serde_json::json!({
        "model": "m-test",
        "messages": [{"role": "user", "content": "hi"}],
    })
}
