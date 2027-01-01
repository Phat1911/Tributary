//! M10 doctrine suite (D50, wallet-only prepayment): the renter's own door to the chain.
//!
//! Session A (AGENTS.md step 14): seven sentences, each RED on main at eff5e56 for its stated reason.
//! The public surface the sentences need — the contract Session B builds to (the same table is in
//! PLAN.md under "M10 / Session A1: the public surface the sentences need"):
//!
//! | Route | Request | Response |
//! |---|---|---|
//! | GET /api/v1/me/wallet/challenge | session | 200 `{"message"}`: the text the wallet signs to bind |
//! | PUT /api/v1/me/wallet | `{"wallet": base58 pubkey, "signature": that wallet's signature over the challenge}` | 200 `{"wallet"}`; 400 when the signature is not that wallet's |
//! | GET /api/v1/me/balance | session | 200 `{"wallet": string\|null, "on_chain_micros", "spent_micros", "spendable_micros"}`; `on_chain` is the chain reader's record for the bound wallet, `spendable = on_chain − spent` |
//! | POST /api/v1/me/wallet/topups | `{"amount_micros" > 0, "paying_wallet"?: base58}` | 201 `{"transaction", "signature"}`: the backend's co-signature over `prepay_renter(renter = renter_key = the bound wallet, amount)`; 403 when the paying key would not be the renter's bound wallet (another key named, or none bound) |
//! | POST /api/v1/me/wallet/withdraw | `{"destination"?: base58}` | 200 `{"signature", "amount_micros"}`: the assisted `refund_renter(renter = destination = the bound wallet, amount = spendable)`, sent by the backend; 403 when `destination` is any other address |
//! | POST /v1/chat/completions | the contract unchanged | a root-pool key whose spendable is below the request's estimate is refused 402 `{"error": {"code": "insufficient_balance", "message": …}}` with a message naming the top-up and the wallet, before any reservation or supplier call; an org-pool key never needs a wallet (rule 10) |
//! | GET /api/v1/me/usage, GET /api/v1/usage | the contract unchanged | a row paid from a prepaid balance carries `"renter_wallet"`: the wallet whose on-chain record paid it |
//!
//! The renter's account and key are provisioned by the org admin through the routes that exist today
//! (POST /api/v1/members, POST /api/v1/pools/{id}/keys); a member self-issue route is not part of M10.
//! The product never takes a transaction signature from the renter: a balance is read from the chain
//! for the bound wallet (sentence 6). The chain door is `tributary_control::chain` (a reader and a
//! signer); the double below answers as the program does for the cases these sentences need, each
//! rule pinned by the program's own test under `programs/pool/tests`:
//!   prepay — amount 0 refused: adversarial `prepay_refuses_zero_and_refuses_when_paused`;
//!            source owner ≠ renter_key refused: adversarial `prepay_wrong_source_owner_refused`;
//!            without the backend's signature refused: adversarial `prepay_without_backend_gate_refused`;
//!            the record credited is the `renter` ARG's, whoever paid: audit_session_c
//!            `c3_prepay_can_credit_a_third_identitys_record` (A-043 — the door, not the program, binds the two).
//!   refund — above the record refused, nothing moves: adversarial `refund_exceeding_own_record_refused`;
//!            destination owner ≠ renter refused: adversarial `refund_cannot_draw_another_renters_record`;
//!            the backend's signature alone sends it: journey `journey_renter_prepay_refund_round_trip`.
//!   read   — a record exists only once a prepay confirmed: adversarial
//!            `refund_cannot_draw_another_renters_record` (shape 2, a never-born record).
//! Nothing else is modelled: roots, pauses, bonds and the direct refund door are outside these sentences.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_dbs};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use tributary_control::chain::{
    ChainDoor, ChainError, ChainFuture, ChainReader, ChainSigner, PrepaidRecord, PrepayIntent,
    RefundIntent, SignedTransaction,
};
use tributary_gateway::build_full_app_with_chain;
use tributary_gateway::config::Config;
use tributary_gateway::db::{self, Db};

const MODEL: &str = "m16-word";
const PRICE_MICROS_PER_TOKEN: i64 = 150;
const WORDS: i64 = 4;
const REQUEST_COST_MICROS: i64 = 2 * WORDS * PRICE_MICROS_PER_TOKEN;
const PASSWORD: &str = "hunter2hunter2";
const USDC: i64 = 1_000_000;
type Router = axum::Router;

enum Pending {
    Prepay { renter: String, amount: i64 },
    Refund { renter: String, amount: i64 },
}

#[derive(Default)]
struct ChainInner {
    records: BTreeMap<String, i64>,
    secrets: BTreeMap<String, String>,
    prepays_signed: Vec<PrepayIntent>,
    refunds_asked: Vec<RefundIntent>,
    refunds_sent: Vec<RefundIntent>,
    pending: BTreeMap<String, Pending>,
}

#[derive(Clone, Default)]
struct ChainDouble {
    inner: Arc<Mutex<ChainInner>>,
}

struct Wallet {
    address: String,
    secret: String,
}

impl Wallet {
    fn sign(&self, message: &str) -> String {
        format!(
            "wallet-sig:{}",
            digest(&format!("{}|{message}", self.secret))
        )
    }
}

fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// Wallets are valid base58 32-byte pubkeys so a format check in the door can never be why a sentence is red.
fn base58(bytes: [u8; 32]) -> String {
    const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits: Vec<u8> = Vec::new();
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

impl ChainDouble {
    fn new() -> Self {
        Self::default()
    }

    fn door(&self) -> ChainDoor {
        ChainDoor {
            reader: Arc::new(self.clone()),
            signer: Arc::new(self.clone()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ChainInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wallet(&self, label: &str) -> Wallet {
        let wallet = Wallet {
            address: base58(Sha256::digest(label.as_bytes()).into()),
            secret: digest(&format!("{label}-secret")),
        };
        self.lock()
            .secrets
            .insert(wallet.address.clone(), wallet.secret.clone());
        wallet
    }

    fn record(&self, renter: &str) -> Option<i64> {
        self.lock().records.get(renter).copied()
    }

    fn prepays_signed(&self) -> Vec<PrepayIntent> {
        self.lock().prepays_signed.clone()
    }

    fn refunds_asked(&self) -> Vec<RefundIntent> {
        self.lock().refunds_asked.clone()
    }

    fn refunds_sent(&self) -> Vec<RefundIntent> {
        self.lock().refunds_sent.clone()
    }

    // The renter's wallet signs and broadcasts the co-signed prepay; the program's prepay rules apply.
    fn broadcast(&self, wallet: &Wallet, tx: &SignedTransaction) -> Result<String, ChainError> {
        let parts: Vec<&str> = tx.transaction.split('/').collect();
        if parts.len() != 4 || parts[0] != "prepay" {
            return Err(ChainError("MissingBackendSignature".into()));
        }
        let renter = parts[1].to_string();
        let renter_key = parts[2];
        let amount = parts[3].parse::<i64>().unwrap_or(0);
        if amount == 0 {
            return Err(ChainError("ZeroAmount".into()));
        }
        if wallet.address != renter_key {
            return Err(ChainError("WrongSourceOwner".into()));
        }
        self.lock()
            .pending
            .insert(tx.signature.clone(), Pending::Prepay { renter, amount });
        Ok(tx.signature.clone())
    }

    // The network finalizes a broadcast transaction; nothing is visible to the reader before this.
    fn confirm(&self, signature: &str) {
        let mut inner = self.lock();
        match inner.pending.remove(signature) {
            Some(Pending::Prepay { renter, amount }) => {
                *inner.records.entry(renter).or_insert(0) += amount;
            }
            Some(Pending::Refund { renter, amount }) => {
                *inner.records.entry(renter).or_insert(0) -= amount;
            }
            None => panic!("confirm: unknown signature {signature}"),
        }
    }
}

impl ChainReader for ChainDouble {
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

impl ChainSigner for ChainDouble {
    fn sign_prepay(
        &self,
        intent: &PrepayIntent,
    ) -> ChainFuture<'_, Result<SignedTransaction, ChainError>> {
        self.lock().prepays_signed.push(intent.clone());
        let transaction = format!(
            "prepay/{}/{}/{}",
            intent.renter, intent.renter_key, intent.amount_micros
        );
        let signed = SignedTransaction {
            signature: digest(&transaction),
            transaction,
        };
        Box::pin(async move { Ok(signed) })
    }

    fn send_refund(&self, intent: &RefundIntent) -> ChainFuture<'_, Result<String, ChainError>> {
        let mut inner = self.lock();
        inner.refunds_asked.push(intent.clone());
        let record = inner.records.get(&intent.renter).copied().unwrap_or(0);
        let refused = if intent.destination != intent.renter {
            Some("WrongDestinationOwner")
        } else if intent.amount_micros > record {
            Some("PrepaidInsufficient")
        } else {
            None
        };
        if let Some(code) = refused {
            return Box::pin(async move { Err(ChainError(code.into())) });
        }
        inner.refunds_sent.push(intent.clone());
        let signature = digest(&format!(
            "refund/{}/{}/{}",
            intent.renter, intent.destination, intent.amount_micros
        ));
        inner.pending.insert(
            signature.clone(),
            Pending::Refund {
                renter: intent.renter.clone(),
                amount: intent.amount_micros,
            },
        );
        Box::pin(async move { Ok(signature) })
    }

    fn verify_wallet_signature(&self, wallet: &str, message: &str, signature: &str) -> bool {
        self.lock().secrets.get(wallet).is_some_and(|secret| {
            signature == format!("wallet-sig:{}", digest(&format!("{secret}|{message}")))
        })
    }
}

struct Stack {
    org_id: String,
    pool_id: String,
    depositor_id: String,
}

struct Renter {
    email: String,
    key_id: String,
    key_raw: String,
}

fn api(method: &str, uri: &str, token: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(body) => builder.body(Body::from(body.to_string())).unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

fn chat_req(key: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn chat_body() -> Value {
    json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": "alpha beta gamma delta"}]
    })
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, value)
}

async fn spawn_answer() -> MockUpstream {
    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use axum::{Json, Router as AxumRouter};
    let captured = Arc::new(Mutex::new(Vec::new()));
    let app = AxumRouter::new()
        .route(
            "/models",
            axum::routing::get(|headers: HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default();
                if auth == format!("Bearer {TEST_UPSTREAM_KEY}") {
                    (
                        StatusCode::OK,
                        Json(json!({"object": "list", "data": [{"id": MODEL, "object": "model"}]})),
                    )
                        .into_response()
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({"error": {"message": "bad key"}})),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/chat/completions",
            post(
                |State(captured): State<Arc<Mutex<Vec<Captured>>>>,
                 headers: HeaderMap,
                 body: axum::body::Bytes| async move {
                    captured.lock().unwrap().push(Captured {
                        auth: headers
                            .get(header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_string),
                        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                    });
                    let answer = json!({
                        "id": "chatcmpl-m10",
                        "object": "chat.completion",
                        "model": MODEL,
                        "choices": [{
                            "index": 0,
                            "message": {"role": "assistant", "content": "alpha beta gamma delta"},
                            "finish_reason": "stop"
                        }],
                        "usage": {"prompt_tokens": WORDS, "completion_tokens": WORDS}
                    });
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(answer.to_string()))
                        .unwrap()
                },
            ),
        )
        .with_state(captured.clone());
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

async fn app_over(pool: &Db, chain: &ChainDouble) -> Router {
    let config = Config {
        database_url: String::new(),
        master_key: common::test_master(),
        bind: String::new(),
        default_models: vec![MODEL.to_string()],
        log_json: false,
        smtp: None,
        geoip_db_path: None,
        trusted_proxies: Vec::new(),
        static_dir: None,
    };
    build_full_app_with_chain(pool.clone(), config, chain.door())
        .await
        .expect("app over the chain double")
}

async fn bootstrap_admin_and_login(pool: &Db, app: &Router) -> String {
    let _ = tributary_control::create_host_admin(pool, "root@tributary.dev", PASSWORD).await;
    for _ in 0..40 {
        let (_, body) = call(
            app,
            api(
                "POST",
                "/api/v1/auth/login",
                "",
                Some(&json!({"email": "root@tributary.dev", "password": PASSWORD})),
            ),
        )
        .await;
        if let Some(token) = body["token"].as_str() {
            return token.to_string();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("admin login failed")
}

async fn provision_root(app: &Router, token: &str, mock: &MockUpstream) -> Stack {
    let (status, org) = call(
        app,
        api(
            "POST",
            "/api/v1/orgs",
            token,
            Some(&json!({"name": "M10 Doctrine", "slug": format!("m10-{}", db::new_id())})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "org: {org}");
    let org_id = org["id"].as_str().expect("org id").to_string();
    let (status, pool) = call(
        app,
        api(
            "POST",
            "/api/v1/pools",
            token,
            Some(&json!({"org_id": org_id, "name": "M10 Root", "kind": "root", "model_allowlist": [MODEL]})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "root pool: {pool}");
    let pool_id = pool["id"].as_str().expect("pool id").to_string();
    let (status, deposit) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/deposits"),
            token,
            Some(&json!({
                "provider": "openai",
                "key": TEST_UPSTREAM_KEY,
                "base_url": mock.base_url,
                "model_families": [MODEL],
                "contributed_micros": 1_000_000_000_i64
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "deposit: {deposit}");
    Stack {
        org_id,
        pool_id,
        depositor_id: deposit["depositor_id"]
            .as_str()
            .expect("depositor id")
            .to_string(),
    }
}

async fn provision_org_pool(
    app: &Router,
    token: &str,
    mock: &MockUpstream,
    org_id: &str,
) -> String {
    let (status, pool) = call(
        app,
        api(
            "POST",
            "/api/v1/pools",
            token,
            Some(&json!({"org_id": org_id, "name": "M10 Org", "kind": "org", "model_allowlist": [MODEL]})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "org pool: {pool}");
    let pool_id = pool["id"].as_str().expect("pool id").to_string();
    let (status, key) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/provider-keys"),
            token,
            Some(&json!({"key": TEST_UPSTREAM_KEY, "base_url": mock.base_url})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "provider key: {key}");
    pool_id
}

async fn add_key(app: &Router, token: &str, org_id: &str, pool_id: &str) -> Renter {
    let email = format!("m10-{}@trib.test", db::new_id());
    let (status, member) = call(
        app,
        api(
            "POST",
            "/api/v1/members",
            token,
            Some(&json!({"org_id": org_id, "email": email, "password": PASSWORD})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "member: {member}");
    let user_id = member["id"].as_str().expect("member id").to_string();
    let (status, key) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/keys"),
            token,
            Some(&json!({"user_id": user_id})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "key: {key}");
    Renter {
        email,
        key_id: key["id"].as_str().expect("key id").to_string(),
        key_raw: key["raw"].as_str().expect("raw key").to_string(),
    }
}

async fn login(app: &Router, email: &str) -> String {
    let (status, body) = call(
        app,
        api(
            "POST",
            "/api/v1/auth/login",
            "",
            Some(&json!({"email": email, "password": PASSWORD})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "member login: {body}");
    body["token"].as_str().expect("member token").to_string()
}

async fn bind_wallet(app: &Router, token: &str, wallet: &Wallet) {
    let (status, challenge) =
        call(app, api("GET", "/api/v1/me/wallet/challenge", token, None)).await;
    assert_eq!(status, StatusCode::OK, "wallet challenge: {challenge}");
    let message = challenge["message"].as_str().expect("challenge message");
    let (status, body) = call(
        app,
        api(
            "PUT",
            "/api/v1/me/wallet",
            token,
            Some(&json!({"wallet": wallet.address, "signature": wallet.sign(message)})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bind wallet: {body}");
    assert_eq!(body["wallet"], json!(wallet.address), "{body}");
}

async fn present_wallet(
    app: &Router,
    token: &str,
    wallet: &str,
    signature: &str,
) -> (StatusCode, Value) {
    call(
        app,
        api(
            "PUT",
            "/api/v1/me/wallet",
            token,
            Some(&json!({"wallet": wallet, "signature": signature})),
        ),
    )
    .await
}

async fn balance(app: &Router, token: &str) -> Value {
    let (status, body) = call(app, api("GET", "/api/v1/me/balance", token, None)).await;
    assert_eq!(status, StatusCode::OK, "balance: {body}");
    assert_eq!(
        body["spendable_micros"].as_i64().unwrap_or(0),
        body["on_chain_micros"].as_i64().unwrap_or(0) - body["spent_micros"].as_i64().unwrap_or(0),
        "spendable is on_chain minus spent: {body}"
    );
    body
}

fn assert_balance(
    body: &Value,
    wallet: Option<&str>,
    on_chain: i64,
    spent: i64,
    spendable: i64,
    note: &str,
) {
    assert_eq!(body["wallet"], json!(wallet), "{note}: {body}");
    assert_eq!(body["on_chain_micros"], json!(on_chain), "{note}: {body}");
    assert_eq!(body["spent_micros"], json!(spent), "{note}: {body}");
    assert_eq!(body["spendable_micros"], json!(spendable), "{note}: {body}");
}

async fn topup(app: &Router, token: &str, body: &Value) -> (StatusCode, Value) {
    call(
        app,
        api("POST", "/api/v1/me/wallet/topups", token, Some(body)),
    )
    .await
}

async fn withdraw(app: &Router, token: &str, body: &Value) -> (StatusCode, Value) {
    call(
        app,
        api("POST", "/api/v1/me/wallet/withdraw", token, Some(body)),
    )
    .await
}

fn signed_transaction(body: &Value) -> SignedTransaction {
    SignedTransaction {
        transaction: body["transaction"]
            .as_str()
            .expect("transaction")
            .to_string(),
        signature: body["signature"].as_str().expect("signature").to_string(),
    }
}

async fn top_up_confirmed(
    app: &Router,
    token: &str,
    chain: &ChainDouble,
    wallet: &Wallet,
    amount: i64,
) {
    let (status, body) = topup(app, token, &json!({"amount_micros": amount})).await;
    assert_eq!(status, StatusCode::CREATED, "top-up: {body}");
    let signature = chain
        .broadcast(wallet, &signed_transaction(&body))
        .expect("the wallet broadcasts its own prepay");
    chain.confirm(&signature);
    assert_eq!(chain.record(&wallet.address), Some(amount));
}

async fn my_usage(app: &Router, token: &str) -> Vec<Value> {
    let (status, body) = call(app, api("GET", "/api/v1/me/usage?limit=200", token, None)).await;
    assert_eq!(status, StatusCode::OK, "my usage: {body}");
    body["events"].as_array().cloned().expect("events array")
}

async fn row_ids(app: &Router, token: &str) -> HashSet<String> {
    my_usage(app, token)
        .await
        .iter()
        .map(|row| row["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

async fn wait_new_row(app: &Router, token: &str, before: &HashSet<String>) -> Value {
    for _ in 0..200 {
        if let Some(row) = my_usage(app, token)
            .await
            .into_iter()
            .find(|row| !before.contains(row["id"].as_str().unwrap_or_default()))
        {
            return row;
        }
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    panic!("no usage row landed")
}

async fn served(app: &Router, key_raw: &str, token: &str) -> Value {
    let before = row_ids(app, token).await;
    let (status, body) = call(app, chat_req(key_raw, &chat_body())).await;
    assert_eq!(status, StatusCode::OK, "chat: {body}");
    wait_new_row(app, token, &before).await
}

async fn wait_spendable(app: &Router, token: &str, expected: i64) -> Value {
    for _ in 0..200 {
        let body = balance(app, token).await;
        if body["spendable_micros"] == json!(expected) {
            return body;
        }
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    panic!("spendable never reached {expected}");
}

async fn reserved_tokens(pool: &Db, key_id: &str) -> i64 {
    let sql = pool.sql(
        "SELECT CAST(COALESCE(SUM(reserved_tokens), 0) AS BIGINT) AS t FROM quota_buckets \
         WHERE subject_kind = 'pool_key' AND subject_id = ?",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key_id)
        .fetch_one(pool.pool())
        .await
        .expect("reserved tokens")
        .get("t")
}

async fn bucket_reserved(pool: &Db, depositor_id: &str) -> i64 {
    let sql = pool.sql(
        "SELECT CAST(COALESCE(SUM(reserved_micros), 0) AS BIGINT) AS t FROM depositor_bucket_positions \
         WHERE depositor_id = ?",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("bucket reserved")
        .get("t")
}

// 1 D50 M10 RED on main at eff5e56: nothing gates a root-pool key on a prepaid balance, so the request is served 200 and reaches the supplier.
#[tokio::test]
async fn a_renter_with_no_on_chain_record_has_nothing_to_spend_a_request_through_its_key_is_refused_with_a_message_that_says_how_to_top_up_nothing_is_reserved_and_nothing_reaches_a_supplier()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;

        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let (status, body) = call(&app, chat_req(&renter.key_raw, &chat_body())).await;
        assert_eq!(
            status,
            StatusCode::PAYMENT_REQUIRED,
            "a key with no record behind it: {body}"
        );
        assert_eq!(body["error"]["code"], "insufficient_balance", "{body}");
        let message = body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase();
        assert!(
            message.contains("top up") && message.contains("wallet"),
            "the refusal says how to top up: {body}"
        );
        assert_eq!(mock.captured_count(), 0, "nothing reaches a supplier");
        assert_eq!(
            reserved_tokens(&td.pool, &renter.key_id).await,
            0,
            "nothing is reserved"
        );
        assert_eq!(
            bucket_reserved(&td.pool, &stack.depositor_id).await,
            0,
            "no bucket capacity is held"
        );

        let token = login(&app, &renter.email).await;
        let wallet = chain.wallet("renter-1");
        bind_wallet(&app, &token, &wallet).await;
        assert_eq!(chain.record(&wallet.address), None);
        let (status, body) = call(&app, chat_req(&renter.key_raw, &chat_body())).await;
        assert_eq!(
            status,
            StatusCode::PAYMENT_REQUIRED,
            "a bound wallet with no record on chain: {body}"
        );
        assert_eq!(mock.captured_count(), 0, "still nothing reaches a supplier");

        // Rule 10, green by design: an org-pool member never needs a wallet.
        let org_pool = provision_org_pool(&app, &admin, &mock, &stack.org_id).await;
        let member = add_key(&app, &admin, &stack.org_id, &org_pool).await;
        let (status, body) = call(&app, chat_req(&member.key_raw, &chat_body())).await;
        assert_eq!(status, StatusCode::OK, "org pool without a wallet: {body}");
        assert_eq!(mock.captured_count(), 1);
    }
}

// 2 D50 M10 A-043 RED on main at eff5e56: the wallet routes are 404 — no door co-signs a prepay, so nothing binds the paying key to the renter's own wallet.
#[tokio::test]
async fn the_backend_co_signs_a_prepayment_only_for_the_renters_own_wallet_a_prepay_whose_paying_key_is_the_renters_own_is_signed_the_same_request_naming_any_other_key_is_refused_with_nothing_signed()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let token = login(&app, &renter.email).await;
        let own = chain.wallet("renter-a");
        let other = chain.wallet("renter-b");
        bind_wallet(&app, &token, &own).await;

        let own_intent = PrepayIntent {
            renter: own.address.clone(),
            renter_key: own.address.clone(),
            amount_micros: 10 * USDC,
        };
        for (label, request) in [
            (
                "naming the renter's own wallet",
                json!({"paying_wallet": own.address, "amount_micros": 10 * USDC}),
            ),
            ("naming no wallet", json!({"amount_micros": 10 * USDC})),
        ] {
            let (status, body) = topup(&app, &token, &request).await;
            assert_eq!(status, StatusCode::CREATED, "top-up {label}: {body}");
            assert_eq!(
                chain.prepays_signed().last(),
                Some(&own_intent),
                "signed {label}: the record key and the paying key are both the renter's own wallet"
            );
            let signature = chain
                .broadcast(&own, &signed_transaction(&body))
                .expect("the signed prepay is a real prepay for this wallet");
            chain.confirm(&signature);
        }
        assert_eq!(chain.record(&own.address), Some(20 * USDC));

        for (label, request) in [
            (
                "another renter's key",
                json!({"paying_wallet": other.address, "amount_micros": 10 * USDC}),
            ),
            (
                "a key nobody bound",
                json!({"paying_wallet": base58([7; 32]), "amount_micros": 10 * USDC}),
            ),
        ] {
            let (status, refused) = topup(&app, &token, &request).await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "top-up naming {label}: {refused}"
            );
        }
        assert_eq!(
            chain.prepays_signed().len(),
            2,
            "nothing signed for any other key"
        );
        assert_eq!(
            chain.record(&other.address),
            None,
            "no other record was credited (A-043 closed at the door)"
        );

        let no_wallet = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let no_wallet_token = login(&app, &no_wallet.email).await;
        let (status, refused) =
            topup(&app, &no_wallet_token, &json!({"amount_micros": 10 * USDC})).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "top-up with no wallet bound: {refused}"
        );
        assert_eq!(
            chain.prepays_signed().len(),
            2,
            "a renter without a wallet has no own key to sign for"
        );
    }
}

// 3 D50 M10 RED on main at eff5e56: the wallet routes are 404 — no balance is read from the chain, and a request is served without one.
#[tokio::test]
async fn nothing_is_spendable_before_the_chain_says_so_after_the_co_signature_and_before_confirmation_the_balance_is_still_zero_and_requests_are_still_refused_only_when_the_reader_finds_the_renters_record_on_chain_is_the_balance_spendable_exactly_equal_to_that_record_never_more()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let token = login(&app, &renter.email).await;
        let wallet = chain.wallet("renter-3");
        bind_wallet(&app, &token, &wallet).await;

        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            0,
            0,
            0,
            "a bound wallet with no record",
        );

        let (status, first) = topup(&app, &token, &json!({"amount_micros": 10 * USDC})).await;
        assert_eq!(status, StatusCode::CREATED, "top-up: {first}");
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            0,
            0,
            0,
            "a co-signature alone spends nothing",
        );
        let (status, body) = call(&app, chat_req(&renter.key_raw, &chat_body())).await;
        assert_eq!(
            status,
            StatusCode::PAYMENT_REQUIRED,
            "refused after the co-signature: {body}"
        );

        let first_sig = chain
            .broadcast(&wallet, &signed_transaction(&first))
            .expect("broadcast");
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            0,
            0,
            0,
            "broadcast is not confirmation",
        );
        chain.confirm(&first_sig);
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            10 * USDC,
            0,
            10 * USDC,
            "spendable exactly when the reader finds the record",
        );
        assert_eq!(chain.record(&wallet.address), Some(10 * USDC));

        let (status, _) = topup(&app, &token, &json!({"amount_micros": 5 * USDC})).await;
        assert_eq!(status, StatusCode::CREATED, "a second co-signature");
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            10 * USDC,
            0,
            10 * USDC,
            "a signed top-up the wallet never sent adds nothing",
        );
        let (_, third) = topup(&app, &token, &json!({"amount_micros": 3 * USDC})).await;
        let third_sig = chain
            .broadcast(&wallet, &signed_transaction(&third))
            .expect("broadcast");
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            10 * USDC,
            0,
            10 * USDC,
            "a broadcast top-up adds nothing before confirmation",
        );
        chain.confirm(&third_sig);
        assert_balance(
            &balance(&app, &token).await,
            Some(&wallet.address),
            13 * USDC,
            0,
            13 * USDC,
            "never more than the record",
        );
        assert_eq!(chain.record(&wallet.address), Some(13 * USDC));

        let row = served(&app, &renter.key_raw, &token).await;
        assert_eq!(row["cost_micros"], json!(REQUEST_COST_MICROS), "{row}");
        let after = wait_spendable(&app, &token, 13 * USDC - REQUEST_COST_MICROS).await;
        assert_eq!(
            after["on_chain_micros"],
            json!(13 * USDC),
            "the record does not move on consumption"
        );
    }
}

// 4 D50 M10 RED on main at eff5e56: the wallet routes are 404 — no spendable figure exists and usage rows carry no renter_wallet. A request whose reserve estimate (max_tokens included) exceeds the balance is refused.
#[tokio::test]
async fn a_request_spends_from_that_balance_at_the_gateways_count_each_served_request_lowers_the_spendable_balance_by_its_cost_the_usage_row_carries_the_renters_record_and_a_request_that_would_cost_more_than_the_balance_is_refused_before_it_reaches_a_supplier()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let token = login(&app, &renter.email).await;
        let wallet = chain.wallet("renter-4");
        bind_wallet(&app, &token, &wallet).await;
        top_up_confirmed(&app, &token, &chain, &wallet, 10 * USDC).await;

        let mut spendable = 10 * USDC;
        for served_count in 1..=2 {
            let row = served(&app, &renter.key_raw, &token).await;
            assert_eq!(
                row["cost_micros"],
                json!(REQUEST_COST_MICROS),
                "8 tokens at the price table: {row}"
            );
            assert_eq!(
                row["renter_wallet"],
                json!(wallet.address),
                "the usage row carries the renter's record: {row}"
            );
            spendable -= REQUEST_COST_MICROS;
            let after = wait_spendable(&app, &token, spendable).await;
            assert_eq!(
                after["spent_micros"],
                json!(served_count * REQUEST_COST_MICROS),
                "{after}"
            );
            assert_eq!(after["on_chain_micros"], json!(10 * USDC), "{after}");
        }

        let mut costly = chat_body();
        costly["max_tokens"] = json!(100_000);
        let (status, body) = call(&app, chat_req(&renter.key_raw, &costly)).await;
        assert_eq!(
            status,
            StatusCode::PAYMENT_REQUIRED,
            "a request priced above the balance: {body}"
        );
        assert_eq!(body["error"]["code"], "insufficient_balance", "{body}");
        assert_eq!(
            mock.captured_count(),
            2,
            "refused before it reaches a supplier"
        );
        assert_eq!(
            reserved_tokens(&td.pool, &renter.key_id).await,
            0,
            "nothing reserved"
        );
        assert_eq!(
            bucket_reserved(&td.pool, &stack.depositor_id).await,
            0,
            "no bucket capacity held"
        );
        assert_eq!(
            balance(&app, &token).await["spendable_micros"],
            json!(spendable)
        );

        let rows = my_usage(&app, &token).await;
        assert_eq!(
            rows.len(),
            2,
            "a refused request writes no usage row: {rows:?}"
        );
        assert!(
            rows.iter()
                .all(|row| row["renter_wallet"] == json!(wallet.address)),
            "{rows:?}"
        );
    }
}

// 5 D50 M10 RED on main at eff5e56: the wallet routes are 404 — no withdrawal exists through the product; a refund is an operator command today.
#[tokio::test]
async fn the_renter_withdraws_what_is_left_to_its_own_wallet_only_through_the_product_after_the_refund_is_confirmed_the_spendable_balance_is_zero_and_the_record_shows_it_a_withdrawal_to_any_other_address_is_refused()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let token = login(&app, &renter.email).await;
        let wallet = chain.wallet("renter-5");
        let other = chain.wallet("renter-5-other");
        bind_wallet(&app, &token, &wallet).await;
        top_up_confirmed(&app, &token, &chain, &wallet, 10 * USDC).await;
        served(&app, &renter.key_raw, &token).await;
        let left = 10 * USDC - REQUEST_COST_MICROS;
        assert_eq!(
            wait_spendable(&app, &token, left).await["spendable_micros"],
            json!(left)
        );

        let (status, body) = withdraw(&app, &token, &json!({"destination": other.address})).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "a withdrawal to another address: {body}"
        );
        assert!(
            chain.refunds_asked().is_empty(),
            "refused before the key is asked: {:?}",
            chain.refunds_asked()
        );
        assert!(chain.refunds_sent().is_empty(), "nothing signed");

        let (status, body) = withdraw(&app, &token, &json!({})).await;
        assert_eq!(status, StatusCode::OK, "withdraw the rest: {body}");
        assert_eq!(body["amount_micros"], json!(left), "{body}");
        let signature = body["signature"]
            .as_str()
            .expect("refund signature")
            .to_string();
        assert_eq!(
            chain.refunds_sent(),
            vec![RefundIntent {
                renter: wallet.address.clone(),
                destination: wallet.address.clone(),
                amount_micros: left
            }],
            "one assisted refund, to the renter's own wallet, for what is left"
        );
        assert_eq!(
            balance(&app, &token).await["spendable_micros"],
            json!(left),
            "sent is not confirmed"
        );

        chain.confirm(&signature);
        let after = wait_spendable(&app, &token, 0).await;
        assert_eq!(
            after["on_chain_micros"],
            json!(REQUEST_COST_MICROS),
            "the record holds exactly what was consumed: {after}"
        );
        assert_eq!(after["spent_micros"], json!(REQUEST_COST_MICROS), "{after}");
        assert_eq!(chain.record(&wallet.address), Some(REQUEST_COST_MICROS));
        assert_eq!(
            chain.record(&other.address),
            None,
            "nothing reached the other address"
        );
    }
}

// 6 D50 M10 RED on main at eff5e56: the wallet routes are 404 — no ownership proof exists, so nothing stops a renter from claiming another renter's record.
#[tokio::test]
async fn a_forged_payment_is_refused_a_renter_presenting_another_renters_transaction_signature_or_a_record_that_is_not_its_own_gains_no_balance()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let victim = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let victim_token = login(&app, &victim.email).await;
        let victim_wallet = chain.wallet("renter-6-victim");
        bind_wallet(&app, &victim_token, &victim_wallet).await;
        top_up_confirmed(&app, &victim_token, &chain, &victim_wallet, 5 * USDC).await;

        let forger = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;
        let forger_token = login(&app, &forger.email).await;
        assert_balance(
            &balance(&app, &forger_token).await,
            None,
            0,
            0,
            0,
            "another renter's record is not this renter's balance",
        );

        let victim_tx = digest(&format!(
            "prepay/{}/{}/{}",
            victim_wallet.address,
            victim_wallet.address,
            5 * USDC
        ));
        for (label, signature) in [
            ("the victim's transaction signature", victim_tx),
            (
                "a made-up signature",
                format!("wallet-sig:{}", digest("made up")),
            ),
        ] {
            let (status, body) =
                present_wallet(&app, &forger_token, &victim_wallet.address, &signature).await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "binding on {label}: {body}"
            );
        }
        let after = balance(&app, &forger_token).await;
        assert_ne!(
            after["wallet"],
            json!(victim_wallet.address),
            "the other renter's wallet was not bound: {after}"
        );
        assert_eq!(after["spendable_micros"], json!(0), "{after}");

        let own = chain.wallet("renter-6-forger");
        bind_wallet(&app, &forger_token, &own).await;
        assert_balance(
            &balance(&app, &forger_token).await,
            Some(&own.address),
            0,
            0,
            0,
            "a bound wallet with no record of its own",
        );
        let (status, body) = call(&app, chat_req(&forger.key_raw, &chat_body())).await;
        assert_eq!(
            status,
            StatusCode::PAYMENT_REQUIRED,
            "the forger still has nothing to spend: {body}"
        );
        assert_eq!(mock.captured_count(), 0, "nothing reaches a supplier");

        assert_eq!(
            chain.record(&victim_wallet.address),
            Some(5 * USDC),
            "the victim's record is untouched"
        );
        assert_eq!(
            balance(&app, &victim_token).await["spendable_micros"],
            json!(5 * USDC)
        );
    }
}

// 7 D50 M10 workflow-step-12 RED on main at eff5e56: the journey stops at its first chain step — GET /api/v1/me/wallet/challenge is 404.
#[tokio::test]
async fn the_journey_passes_through_the_public_api_only_sign_in_create_a_key_top_up_from_a_wallet_make_a_request_watch_the_balance_move_and_withdraw_the_rest_with_no_row_seeded_by_hand()
 {
    for td in test_dbs().await {
        let chain = ChainDouble::new();
        let mock = spawn_answer().await;
        let app = app_over(&td.pool, &chain).await;
        let admin = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &admin, &mock).await;
        let renter = add_key(&app, &admin, &stack.org_id, &stack.pool_id).await;

        let token = login(&app, &renter.email).await;
        let wallet = chain.wallet("renter-7");
        bind_wallet(&app, &token, &wallet).await;

        let (status, top_up) = topup(&app, &token, &json!({"amount_micros": 10 * USDC})).await;
        assert_eq!(status, StatusCode::CREATED, "top up: {top_up}");
        let signature = chain
            .broadcast(&wallet, &signed_transaction(&top_up))
            .expect("the wallet sends its prepay");
        chain.confirm(&signature);
        assert_eq!(
            wait_spendable(&app, &token, 10 * USDC).await["spendable_micros"],
            json!(10 * USDC)
        );

        let row = served(&app, &renter.key_raw, &token).await;
        assert_eq!(row["renter_wallet"], json!(wallet.address), "{row}");
        let left = 10 * USDC - REQUEST_COST_MICROS;
        let moved = wait_spendable(&app, &token, left).await;
        assert_eq!(
            moved["spent_micros"],
            json!(REQUEST_COST_MICROS),
            "the balance moved by the request's cost: {moved}"
        );

        let (status, refund) = withdraw(&app, &token, &json!({})).await;
        assert_eq!(status, StatusCode::OK, "withdraw: {refund}");
        assert_eq!(refund["amount_micros"], json!(left), "{refund}");
        chain.confirm(refund["signature"].as_str().expect("refund signature"));
        let done = wait_spendable(&app, &token, 0).await;
        assert_eq!(
            done["on_chain_micros"],
            json!(REQUEST_COST_MICROS),
            "{done}"
        );
    }
}
