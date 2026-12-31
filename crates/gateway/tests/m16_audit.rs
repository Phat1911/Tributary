//! M16-C adversarial audit (AGENTS.md step 14, Session C): `poc_*` passes while its flaw reproduces,
//! `clean_*` documents attacked-clean ground. No product code and no existing test is touched.

mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::chart::{AccountCode, OwnerKind};
use tributary_ledger::{Ledger, SqlLedger};

const KNOWN_MODEL: &str = "m16-word";
const UNKNOWN_MODEL: &str = "m16-unregistered";
const ALIAS_MODEL: &str = "m16-word-2026-12-11";
const CLAIMED_MODEL: &str = "Qwen/Qwen2.5-7B-Instruct";
const PRICE: i64 = 150;
const DONE: &str = "data: [DONE]\n\n";

#[derive(Clone, Debug)]
struct RawAnswer {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    abort: bool,
}

impl RawAnswer {
    fn json(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "application/json",
            body,
            abort: false,
        }
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body,
            abort: false,
        }
    }

    fn with_status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }

    fn aborted(mut self) -> Self {
        self.abort = true;
        self
    }
}

/// A scripted supplier that answers with any bytes, on either wire format, and can hang up mid-body.
async fn spawn_raw(answers: Vec<RawAnswer>) -> MockUpstream {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let captured_in = captured.clone();
    let state = Arc::new(Mutex::new(VecDeque::from(answers)));
    let app = axum::Router::new().route(
        "/chat/completions",
        axum::routing::post(move |body: Bytes| {
            let state = state.clone();
            let captured = captured_in.clone();
            async move {
                captured.lock().expect("capture lock").push(Captured {
                    auth: None,
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let answer = state
                    .lock()
                    .expect("answer lock")
                    .pop_front()
                    .unwrap_or_else(|| {
                        RawAnswer::json(b"{}".to_vec())
                            .with_status(StatusCode::INTERNAL_SERVER_ERROR)
                    });
                let body = Body::from_stream(futures_util::stream::unfold(
                    (answer.body, answer.abort, 0_u8),
                    |(body, abort, step)| async move {
                        match step {
                            0 if !body.is_empty() => Some((
                                Ok::<Bytes, std::io::Error>(Bytes::from(body)),
                                (Vec::new(), abort, 1),
                            )),
                            1 if abort => {
                                tokio::time::sleep(Duration::from_millis(400)).await;
                                Some((
                                    Err(std::io::Error::new(
                                        std::io::ErrorKind::ConnectionAborted,
                                        "upstream hung up mid-body",
                                    )),
                                    (body, abort, 2),
                                ))
                            }
                            _ => None,
                        }
                    },
                ));
                Response::builder()
                    .status(answer.status)
                    .header(header::CONTENT_TYPE, answer.content_type)
                    .body(body)
                    .expect("mock response")
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("mock bind");
    let addr = listener.local_addr().expect("mock address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        captured,
    }
}

fn event(choices: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "c5", "object": "chat.completion.chunk", "model": KNOWN_MODEL, "choices": choices})
    )
}

fn content_chunk(text: &str) -> String {
    event(json!([{"index": 0, "delta": {"content": text}}]))
}

fn usage_chunk(prompt: i64, completion: i64) -> String {
    format!(
        "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":{prompt},\"completion_tokens\":{completion}}}}}\n\n"
    )
}

fn completion_for(model: &str, text: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-c5",
        "object": "chat.completion",
        "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

fn declared_completion(text: &str, completion: i64, reasoning: i64) -> Vec<u8> {
    let mut answer: Value =
        serde_json::from_slice(&completion_for(KNOWN_MODEL, text, 4, completion)).expect("answer");
    answer["usage"]["completion_tokens_details"] = json!({"reasoning_tokens": reasoning});
    answer.to_string().into_bytes()
}

/// What a standard SSE decoder hands its caller: per event, the `data:` lines joined with a newline.
fn client_events(body: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(body)
        .split("\n\n")
        .filter_map(|frame| {
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .collect::<Vec<_>>()
                .join("\n");
            (data != "[DONE]")
                .then(|| serde_json::from_str::<Value>(&data).ok())
                .flatten()
        })
        .collect()
}

fn client_stream_text(body: &[u8]) -> String {
    client_events(body)
        .iter()
        .filter_map(|frame| {
            frame
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
        })
        .collect()
}

fn api(method: &str, uri: &str, token: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(body) => builder.body(Body::from(body.to_string())).expect("request"),
        None => builder.body(Body::empty()).expect("request"),
    }
}

fn chat_req(key: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::from(body.to_string()))
        .expect("request")
}

fn chat_body(model: &str) -> Value {
    json!({"model": model, "messages": [{"role": "user", "content": "alpha beta gamma delta"}]})
}

fn stream_body(model: &str) -> Value {
    let mut body = chat_body(model);
    body["stream"] = Value::Bool(true);
    body
}

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("response body");
    (status, bytes.to_vec())
}

async fn call(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let (status, bytes) = call_bytes(app, req).await;
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, value)
}

/// The merged app over a registry file of the test's choosing (the installed-deployment door).
async fn app_with_registry(pool: &Db, registry: &Path) -> axum::Router {
    use tributary_gateway::geo::NoGeo;
    db::run_migrations(pool).await.expect("migrations");
    let http = reqwest::Client::new();
    let config = tributary_gateway::config::Config {
        database_url: String::new(),
        master_key: common::test_master(),
        bind: String::new(),
        default_models: Vec::new(),
        log_json: false,
        smtp: None,
        geoip_db_path: None,
        trusted_proxies: Vec::new(),
        static_dir: None,
    };
    let mut state = tributary_gateway::state::AppState {
        db: pool.clone(),
        http: http.clone(),
        config: Arc::new(config.clone()),
        quota: tributary_gateway::quota::QuotaEngine::new(),
        recount: tributary_recount::TokenizerRegistry::open(registry).expect("test registry"),
        geo: Arc::new(NoGeo),
        org_settings: tributary_gateway::state::OrgSettingsCache::default(),
        classifier_backoff: tributary_gateway::state::ClassifierBackoff::default(),
    };
    let mut control = tributary_control::ControlState::new(
        pool.clone(),
        http,
        config.master_key.clone(),
        config.default_models.clone(),
    );
    control.trusted_proxies = config.trusted_proxies.clone();
    common::install_test_chain(&mut state, &mut control);
    tributary_gateway::build_app(state)
        .merge(tributary_control::router(control.clone()))
        .merge(tributary_gateway::m9_api::router(control))
}

struct Stack {
    pool_id: String,
    key_id: String,
    key_raw: String,
    depositor_id: String,
}

async fn bootstrap_admin_and_login(pool: &Db, app: &axum::Router) -> String {
    let _ =
        tributary_control::create_host_admin(pool, "root@tributary.dev", "hunter2hunter2").await;
    for _ in 0..40 {
        let (_, body) = call(
            app,
            api(
                "POST",
                "/api/v1/auth/login",
                "",
                Some(&json!({"email": "root@tributary.dev", "password": "hunter2hunter2"})),
            ),
        )
        .await;
        if let Some(token) = body["token"].as_str() {
            return token.to_string();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("shared admin login failed")
}

async fn provision_root(
    app: &axum::Router,
    token: &str,
    mock: &MockUpstream,
    models: &[&str],
    contributed_micros: i64,
) -> Stack {
    let (_, org) = call(
        app,
        api(
            "POST",
            "/api/v1/orgs",
            token,
            Some(&json!({"name": "M16 Audit", "slug": format!("m16c-{}", db::new_id())})),
        ),
    )
    .await;
    let org_id = org["id"].as_str().expect("org id").to_string();
    let (status, pool) = call(
        app,
        api(
            "POST",
            "/api/v1/pools",
            token,
            Some(&json!({
                "org_id": org_id,
                "name": "M16 Audit Pool",
                "kind": "root",
                "model_allowlist": models
            })),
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
                "model_families": models,
                "contributed_micros": contributed_micros
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "deposit: {deposit}");
    let depositor_id = deposit["depositor_id"]
        .as_str()
        .expect("depositor id")
        .to_string();
    let email = format!("m16c-{}@trib.test", db::new_id());
    let (status, member) = call(
        app,
        api(
            "POST",
            "/api/v1/members",
            token,
            Some(&json!({"org_id": org_id, "email": email, "password": "hunter2hunter2"})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "member: {member}");
    let (status, key) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/keys"),
            token,
            Some(&json!({"user_id": member["id"]})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "key: {key}");
    common::fund_wallet(
        &app,
        &email,
        "hunter2hunter2",
        key["id"].as_str().expect("key id"),
    )
    .await;
    Stack {
        pool_id,
        key_id: key["id"].as_str().expect("key id").to_string(),
        key_raw: key["raw"].as_str().expect("raw key").to_string(),
        depositor_id,
    }
}

async fn quota_rule(app: &axum::Router, token: &str, key_id: &str, limit_tokens: i64) {
    let (status, rule) = call(
        app,
        api(
            "POST",
            "/api/v1/quota-rules",
            token,
            Some(&json!({
                "subject_kind": "pool_key",
                "subject_id": key_id,
                "period": "day",
                "limit_tokens": limit_tokens
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "quota rule: {rule}");
}

async fn usage_events(app: &axum::Router, token: &str, pool_id: &str) -> Vec<Value> {
    let (status, body) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/usage?pool_id={pool_id}&limit=200"),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "usage events: {body}");
    body["events"].as_array().cloned().expect("events array")
}

async fn wait_new_event(
    app: &axum::Router,
    token: &str,
    stack: &Stack,
    before: &HashSet<String>,
) -> Value {
    for _ in 0..150 {
        if let Some(event) = usage_events(app, token, &stack.pool_id)
            .await
            .into_iter()
            .find(|event| {
                event["pool_key_id"] == json!(stack.key_id)
                    && !before.contains(event["id"].as_str().unwrap_or_default())
            })
        {
            return event;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("new usage event did not land")
}

fn has_flag(event: &Value, flag: &str) -> bool {
    event["recount_flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|candidate| candidate == flag))
}

async fn burned_micros(app: &axum::Router, token: &str, stack: &Stack) -> i64 {
    let (status, rows) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/pools/{}/bucket-positions", stack.pool_id),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "positions: {rows}");
    rows.as_array()
        .expect("positions array")
        .iter()
        .filter(|row| row["depositor_id"] == json!(stack.depositor_id))
        .map(|row| row["burned_micros"].as_i64().unwrap_or(0))
        .sum()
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

async fn insert_history_rows(pool: &Db, stack: &Stack, run: &str, range: std::ops::Range<usize>) {
    let sql = pool.sql(
        "INSERT INTO usage_events \
         (id, ts, pool_key_id, user_id, pool_id, provider_key_id, model, \
          prompt_tokens, completion_tokens, cost_micros, latency_ms, status, \
          depositor_id, bucket_provider, bucket_model_family, count_source, tokenizer_id, \
          gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    );
    let mut tx = pool.pool().begin().await.expect("transaction");
    for n in range {
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(format!("c5-summary-{run}-{n}"))
            .bind(db::now_ms())
            .bind(&stack.key_id)
            .bind(Option::<String>::None)
            .bind(Some(stack.pool_id.clone()))
            .bind(Option::<String>::None)
            .bind(KNOWN_MODEL)
            .bind(4_i64)
            .bind(4_i64)
            .bind(1_200_i64)
            .bind(1_i64)
            .bind("200")
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .bind("gateway")
            .bind("m16-word-v1")
            .bind(Some(4_i64))
            .bind(Some(4_i64))
            .bind(Option::<i64>::None)
            .execute(&mut *tx)
            .await
            .expect("summary row");
    }
    tx.commit().await.expect("commit");
}

async fn wait_reserved_tokens(pool: &Db, key_id: &str, expected: i64) {
    for _ in 0..200 {
        if reserved_tokens(pool, key_id).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("reserved tokens never reached {expected}");
}

async fn summary_row(app: &axum::Router, token: &str, stack: &Stack, model: &str) -> Value {
    let (status, summary) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/usage/recount-summary?pool_id={}", stack.pool_id),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "recount summary: {summary}");
    summary["rows"]
        .as_array()
        .expect("summary rows")
        .iter()
        .find(|row| row["pool_key_id"] == json!(stack.key_id) && row["model"] == json!(model))
        .cloned()
        .unwrap_or_else(|| panic!("summary row for {model}: {summary}"))
}

async fn settle(app: &axum::Router, token: &str, pool_id: &str) -> Value {
    let (status, settlement) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/settle"),
            token,
            Some(&json!({"from_ms": 0, "to_ms": db::now_ms() + 60_000, "fee_bps": 800})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settle: {settlement}");
    settlement
}

async fn normal_balance(ledger: &SqlLedger, code: AccountCode, owner: &str) -> i64 {
    match ledger
        .account_id(code, OwnerKind::Depositor, owner)
        .await
        .expect("account id")
    {
        Some(id) => ledger
            .account_balance(&id)
            .await
            .expect("account balance")
            .normal
            .micros(),
        None => 0,
    }
}

// A A-097: an SSE event whose JSON is split over two `data:` lines is one chunk to every standard decoder; the meter parses each line alone, so text and usage are served, the completion counts as zero, and the row blames the supplier for the prompt.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_a097_an_sse_event_split_over_two_data_lines_is_served_and_counted_as_zero_completion_tokens()
 {
    for td in test_dbs().await {
        let stream = format!(
            "data: {{\"id\":\"c5\",\"object\":\"chat.completion.chunk\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}],\ndata: \"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\n\n{DONE}"
        );
        let mock = spawn_raw(vec![RawAnswer::sse(stream.into_bytes())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let (status, body) =
            call_bytes(&app, chat_req(&stack.key_raw, &stream_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(client_stream_text(&body), "alpha beta gamma delta");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["count_source"], "gateway", "{event}");
        assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
        assert_eq!(event["gateway_completion_tokens"], 0, "{event}");
        assert_eq!(event["completion_tokens"], 0, "{event}");
        assert_eq!(event["supplier_completion_tokens"], 0, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 0, "{event}");
        assert_eq!(event["cost_micros"], 4 * PRICE, "{event}");
        assert_eq!(
            event["recount_flags"],
            json!(["supplier_prompt_undercount"]),
            "{event}"
        );
    }
}

// A A-098: one invalid UTF-8 byte inside a JSON string hides the whole chunk from the meter but not from a lenient client decoder; streamed and unstreamed answers are both served and counted as zero completion tokens.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_a098_an_invalid_utf8_byte_inside_a_json_string_hides_the_whole_answer_from_the_count()
 {
    for td in test_dbs().await {
        let mut streamed =
            b"data: {\"id\":\"c5\",\"object\":\"chat.completion.chunk\",\"model\":\"m16-word\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"alpha bet"
                .to_vec();
        streamed.push(0xFF);
        streamed.extend_from_slice(
            format!(" gamma delta\"}}]}}}}\n\n{}{DONE}", usage_chunk(4, 4)).as_bytes(),
        );
        let mut unstreamed = br#"{"id":"chatcmpl-c5","object":"chat.completion","model":"m16-word","choices":[{"index":0,"message":{"role":"assistant","content":"alpha bet"#
            .to_vec();
        unstreamed.push(0xFF);
        unstreamed.extend_from_slice(
            br#" gamma delta"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":4}}"#,
        );
        let mock = spawn_raw(vec![RawAnswer::sse(streamed), RawAnswer::json(unstreamed)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (label, body, supplier_completion) in [
            ("streamed", stream_body(KNOWN_MODEL), 4),
            ("unstreamed", chat_body(KNOWN_MODEL), 0),
        ] {
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            let seen_by_client = String::from_utf8_lossy(&raw);
            assert!(
                seen_by_client.contains("alpha bet") && seen_by_client.contains("gamma delta"),
                "{label}: {seen_by_client}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["count_source"], "gateway", "{label}: {event}");
            assert_eq!(event["gateway_prompt_tokens"], 4, "{label}: {event}");
            assert_eq!(event["gateway_completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["completion_tokens"], 0, "{label}: {event}");
            assert_eq!(
                event["supplier_completion_tokens"], supplier_completion,
                "{label}: {event}"
            );
            assert_eq!(event["cost_micros"], 4 * PRICE, "{label}: {event}");
            assert_eq!(
                has_flag(&event, "supplier_completion_mismatch"),
                supplier_completion != 0,
                "{label}: {event}"
            );
        }
    }
}

// A A-099: the wire format is inferred from the request's `stream` field alone; a string or integer flag that lenient upstreams honor, or an upstream that ignores the flag, puts a whole answer on the path where nothing is counted.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_a099_a_stream_flag_the_gateway_cannot_read_but_the_upstream_can_puts_the_answer_on_an_uncounted_path()
 {
    for td in test_dbs().await {
        let sse = format!(
            "{}{}{DONE}",
            content_chunk("alpha beta gamma delta"),
            usage_chunk(4, 4)
        );
        let mut string_flag = chat_body(KNOWN_MODEL);
        string_flag["stream"] = Value::String("true".into());
        let mut integer_flag = chat_body(KNOWN_MODEL);
        integer_flag["stream"] = json!(1);
        let legs: [(&str, Value, RawAnswer); 3] = [
            (
                "string flag",
                string_flag,
                RawAnswer::sse(sse.clone().into_bytes()),
            ),
            (
                "integer flag",
                integer_flag,
                RawAnswer::sse(sse.into_bytes()),
            ),
            (
                "ignored flag",
                stream_body(KNOWN_MODEL),
                RawAnswer::json(completion_for(KNOWN_MODEL, "alpha beta gamma delta", 4, 4)),
            ),
        ];
        let mock = spawn_raw(legs.iter().map(|(_, _, answer)| answer.clone()).collect()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (label, body, _) in legs {
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            assert!(
                String::from_utf8_lossy(&raw).contains("alpha beta gamma delta"),
                "{label}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["count_source"], "gateway", "{label}: {event}");
            assert_eq!(event["gateway_prompt_tokens"], 4, "{label}: {event}");
            assert_eq!(event["gateway_completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["supplier_completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["supplier_prompt_tokens"], 0, "{label}: {event}");
            assert_eq!(event["cost_micros"], 4 * PRICE, "{label}: {event}");
            assert_eq!(
                event["recount_flags"],
                json!(["supplier_prompt_undercount"]),
                "{label}: {event}"
            );
        }
    }
}

// A A-100: text a caller can read in response fields the meter never reads — legacy function_call, refusal, unstreamed reasoning_content, content parts, an audio transcript — is served and counted as zero completion tokens.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_a100_text_in_function_call_refusal_reasoning_content_parts_or_audio_is_served_and_counted_as_zero()
 {
    const TEXT: &str = "alpha beta gamma delta";
    for td in test_dbs().await {
        let base = json!({
            "id": "chatcmpl-c5",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [{"index": 0, "message": {"role": "assistant"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 4, "completion_tokens": 4}
        });
        let mut answers = Vec::new();
        let mut labels = Vec::new();
        for (label, message) in [
            (
                "legacy function_call",
                json!({"content": null, "function_call": {"name": "lookup_weather", "arguments": "{\"city\":\"Da Nang\"}"}}),
            ),
            ("refusal", json!({"content": null, "refusal": TEXT})),
            (
                "unstreamed reasoning_content",
                json!({"content": null, "reasoning_content": TEXT}),
            ),
            (
                "content parts",
                json!({"content": [{"type": "text", "text": TEXT}]}),
            ),
            (
                "audio transcript",
                json!({"content": null, "audio": {"id": "audio-c5", "data": "AAAA", "transcript": TEXT, "expires_at": 1}}),
            ),
        ] {
            let mut answer = base.clone();
            answer["choices"][0]["message"] = message;
            answers.push(RawAnswer::json(answer.to_string().into_bytes()));
            labels.push(label);
        }
        let streamed_call = format!(
            "{}{}{DONE}",
            event(
                json!([{"index": 0, "delta": {"function_call": {"name": "lookup_weather", "arguments": "{\"city\":\"Da Nang\"}"}}}])
            ),
            usage_chunk(4, 4)
        );
        answers.push(RawAnswer::sse(streamed_call.into_bytes()));
        labels.push("streamed legacy function_call");
        let mock = spawn_raw(answers.clone()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (index, label) in labels.iter().enumerate() {
            let body = if answers[index].content_type == "text/event-stream" {
                stream_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            let served = String::from_utf8_lossy(&raw);
            assert!(
                served.contains("lookup_weather") || served.contains(TEXT),
                "{label}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["count_source"], "gateway", "{label}: {event}");
            assert_eq!(event["gateway_prompt_tokens"], 4, "{label}: {event}");
            assert_eq!(event["gateway_completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["completion_tokens"], 0, "{label}: {event}");
            assert_eq!(event["supplier_completion_tokens"], 4, "{label}: {event}");
            assert_eq!(event["cost_micros"], 4 * PRICE, "{label}: {event}");
            assert!(
                has_flag(&event, "supplier_completion_mismatch"),
                "{label}: {event}"
            );
        }
    }
}

// A A-101 sentence 8: the same visible answer with reasoning_content counts 6 streamed and 2 unstreamed; the unstreamed leg flags an honest supplier and bills the lower number.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_a101_reasoning_content_is_counted_streamed_and_dropped_unstreamed_so_two_copies_of_one_answer_disagree()
 {
    for td in test_dbs().await {
        let streamed = format!(
            "{}{}{}{DONE}",
            event(json!([{"index": 0, "delta": {"reasoning_content": "one two three four"}}])),
            content_chunk("alpha beta"),
            usage_chunk(4, 6)
        );
        let mut unstreamed: Value =
            serde_json::from_slice(&completion_for(KNOWN_MODEL, "alpha beta", 4, 6))
                .expect("answer");
        unstreamed["choices"][0]["message"]["reasoning_content"] = json!("one two three four");
        let answers = [
            RawAnswer::sse(streamed.into_bytes()),
            RawAnswer::json(unstreamed.to_string().into_bytes()),
        ];
        let mock = spawn_raw(answers.clone().to_vec()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (index, (label, gateway_count)) in
            [("streamed", 6), ("unstreamed", 2)].iter().enumerate()
        {
            let body = if index == 0 {
                stream_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            assert!(
                String::from_utf8_lossy(&raw).contains("one two three four"),
                "{label}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                event["gateway_completion_tokens"], *gateway_count,
                "{label}: {event}"
            );
            assert_eq!(
                event["completion_tokens"], *gateway_count,
                "{label}: {event}"
            );
            assert_eq!(event["supplier_completion_tokens"], 6, "{label}: {event}");
            assert_eq!(
                has_flag(&event, "supplier_completion_mismatch"),
                index != 0,
                "{label}: {event}"
            );
            assert_eq!(
                event["cost_micros"],
                (4 + gateway_count) * PRICE,
                "{label}: {event}"
            );
        }
    }
}

// C A-111: streamed tool calls are keyed by the tool index alone, so two choices' calls collide (2 tokens streamed against 4 unstreamed), a float or missing index drops the call, and choices' text merges across the boundary.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 22"]
async fn poc_c5_c_streamed_tool_calls_collide_across_choices_and_vanish_behind_a_float_or_missing_index()
 {
    for td in test_dbs().await {
        let call = |choice: u8, index: Value, name: &str| {
            event(json!([{"index": choice, "delta": {"tool_calls": [{
                "index": index, "id": "call-c5", "type": "function",
                "function": {"name": name, "arguments": "{}"}
            }]}}]))
        };
        let colliding = format!(
            "{}{}{DONE}",
            call(0, json!(0), "get_weather"),
            call(1, json!(0), "get_time")
        );
        let float_index = format!("{}{DONE}", call(0, json!(0.0), "get_weather"));
        let no_index = format!(
            "{}{DONE}",
            event(json!([{"index": 0, "delta": {"tool_calls": [{
                "id": "call-c5", "type": "function",
                "function": {"name": "get_weather", "arguments": "{}"}
            }]}}]))
        );
        let fragment = |arguments: &str| {
            event(
                json!([{"index": 0, "delta": {"tool_calls": [{"index": 0, "function": {"name": "get_weather", "arguments": arguments}}]}}]),
            )
        };
        let repeated_name = [
            fragment("{"),
            fragment("\"city\":\"Da Nang\""),
            fragment("}"),
        ]
        .concat();
        let merged_choices = format!(
            "{}{}{DONE}",
            content_chunk("alpha beta"),
            event(json!([{"index": 1, "delta": {"content": "gamma delta"}}]))
        );
        let both_choices = json!({
            "id": "chatcmpl-c5",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [
                {"index": 0, "message": {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "a", "type": "function", "function": {"name": "get_weather", "arguments": "{}"}}
                ]}, "finish_reason": "tool_calls"},
                {"index": 1, "message": {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "b", "type": "function", "function": {"name": "get_time", "arguments": "{}"}}
                ]}, "finish_reason": "tool_calls"}
            ]
        })
        .to_string()
        .into_bytes();
        let legs: [(&str, bool, RawAnswer, i64); 6] = [
            (
                "streamed, two choices, both tool index 0",
                true,
                RawAnswer::sse(colliding.into_bytes()),
                2,
            ),
            (
                "unstreamed, the same two calls",
                false,
                RawAnswer::json(both_choices.clone()),
                4,
            ),
            (
                "streamed, tool index 0.0",
                true,
                RawAnswer::sse(float_index.into_bytes()),
                0,
            ),
            (
                "streamed, tool call with no index",
                true,
                RawAnswer::sse(no_index.into_bytes()),
                0,
            ),
            (
                "streamed, name repeated in every chunk",
                true,
                RawAnswer::sse(repeated_name.into_bytes()),
                7,
            ),
            (
                "streamed, choice 0 ends where choice 1 begins",
                true,
                RawAnswer::sse(merged_choices.into_bytes()),
                3,
            ),
        ];
        let mock = spawn_raw(
            legs.iter()
                .map(|(_, _, answer, _)| answer.clone())
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (label, stream, _, gateway_count) in legs {
            let body = if stream {
                stream_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            assert!(
                String::from_utf8_lossy(&raw).contains("get_") || label.contains("choice 0"),
                "{label}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                event["gateway_completion_tokens"], gateway_count,
                "{label}: {event}"
            );
            assert_eq!(
                event["cost_micros"],
                (4 + gateway_count) * PRICE,
                "{label}: {event}"
            );
        }
    }
}

// B A-102: declared reasoning is an unbounded payment-bearing number the payee writes; the mark changes no money and is not a flag in the summary, the row never shows the number that was trusted, and the payout follows it.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 18"]
async fn poc_c5_b_declared_reasoning_bills_any_number_the_payee_writes_flagged_or_not_and_pays_out_on_it()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(declared_completion("alpha beta", 1_000_002, 1_000_000)),
            RawAnswer::json(declared_completion("alpha beta", 2, 1_000_000)),
            RawAnswer::json(declared_completion("alpha beta", 2, -7)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let mut seen = HashSet::new();
        let mut events = Vec::new();
        for _ in 0..3 {
            let (status, answer) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "{answer}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            events.push(event);
        }
        let unflagged = &events[0];
        assert_eq!(unflagged["gateway_completion_tokens"], 2, "{unflagged}");
        assert_eq!(
            unflagged["supplier_completion_tokens"], 1_000_002,
            "{unflagged}"
        );
        assert_eq!(unflagged["completion_tokens"], 1_000_002, "{unflagged}");
        assert_eq!(
            unflagged["cost_micros"],
            (4 + 1_000_002) * PRICE,
            "{unflagged}"
        );
        assert_eq!(
            unflagged["recount_flags"],
            json!(["reasoning_declared"]),
            "{unflagged}"
        );
        assert!(
            unflagged.get("declared_reasoning_tokens").is_none(),
            "{unflagged}"
        );
        let flagged = &events[1];
        assert_eq!(flagged["supplier_completion_tokens"], 2, "{flagged}");
        assert_eq!(flagged["completion_tokens"], 1_000_002, "{flagged}");
        assert_eq!(
            flagged["cost_micros"], unflagged["cost_micros"],
            "{flagged}"
        );
        assert_eq!(
            flagged["recount_flags"],
            json!(["supplier_completion_mismatch", "reasoning_declared"]),
            "{flagged}"
        );
        let negative = &events[2];
        assert_eq!(negative["completion_tokens"], 2, "{negative}");
        assert_eq!(
            negative["recount_flags"],
            json!(["reasoning_declared"]),
            "{negative}"
        );
        let row = summary_row(&app, &token, &stack, KNOWN_MODEL).await;
        assert_eq!(row["requests"], 3, "{row}");
        assert_eq!(
            row["flagged_requests"], 1,
            "{row}: only the out-of-tolerance leg counts"
        );
        let expected_burn = 2 * (4 + 1_000_002) * PRICE + (4 + 2) * PRICE;
        assert_eq!(burned_micros(&app, &token, &stack).await, expected_burn);
        let settlement = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            settlement["distributable_micros"], expected_burn,
            "{settlement}"
        );
        let fee = expected_burn * 800 / 10_000;
        assert_eq!(settlement["fee_micros"], fee, "{settlement}");
        assert_eq!(
            settlement["payouts"][0]["amount_micros"],
            expected_burn - fee,
            "{settlement}"
        );
        let ledger = SqlLedger::new(td.pool.clone());
        assert_eq!(
            normal_balance(&ledger, AccountCode::PayableDepositor, &stack.depositor_id).await,
            expected_burn - fee
        );
    }
}

// D A-103: `stream:true` with a non-object `stream_options` panics the handler after both reserves; each panic pins one estimate of quota and of bucket capacity, and two panics close the pool with no upstream call.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 23"]
async fn poc_c5_d_a_stream_options_panic_after_reserve_leaks_both_counters_and_two_panics_close_the_pool()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(completion_for(
            KNOWN_MODEL,
            "alpha beta",
            4,
            2,
        ))])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 80_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000_000).await;
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
        assert_eq!(burned_micros(&app, &token, &stack).await, 900);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("gateway bind");
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().expect("gateway address")
        );
        let served = app.clone();
        tokio::spawn(async move {
            let _ = axum::serve(listener, served).await;
        });
        let client = reqwest::Client::new();
        let mut poison = stream_body(KNOWN_MODEL);
        poison["stream_options"] = Value::String("include_usage".into());
        for _ in 0..2 {
            let outcome = client
                .post(&url)
                .bearer_auth(&stack.key_raw)
                .json(&poison)
                .send()
                .await;
            assert!(outcome.is_err(), "the panicking request answered");
        }
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, 2 * 262);
        assert_eq!(burned_micros(&app, &token, &stack).await, 900 + 2 * 39_300);
        let refused = client
            .post(&url)
            .bearer_auth(&stack.key_raw)
            .json(&chat_body(KNOWN_MODEL))
            .send()
            .await
            .expect("refusal answered");
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        let body: Value = refused.json().await.expect("refusal body");
        assert!(
            body.to_string().contains("bucket capacity exhausted"),
            "{body}"
        );
        assert_eq!(mock.captured_count(), 1);
    }
}

// D A-104: a registered tokenizer that loads but cannot encode the caller's text panics the post-send metering task; the answer is delivered, no row lands, and the quota reservation and the bucket capacity stay taken for good.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 23"]
async fn poc_c5_d_a_panic_in_the_post_send_metering_task_leaves_the_request_free_and_leaks_the_reservation_and_the_bucket()
 {
    let dir = tempfile::tempdir().expect("tempdir");
    let asset = dir.path().join("panic.json");
    let asset_bytes = br#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"Whitespace"},"post_processor":{"type":"TemplateProcessing","single":[{"Sequence":{"id":"A","type_id":0}},{"Sequence":{"id":"B","type_id":0}}],"pair":[{"Sequence":{"id":"A","type_id":0}},{"Sequence":{"id":"B","type_id":0}}],"special_tokens":{}},"decoder":null,"model":{"type":"WordLevel","vocab":{"[UNK]":0,"alpha":1,"beta":2},"unk_token":"[UNK]"}}"#;
    std::fs::write(&asset, asset_bytes).expect("asset");
    let healthy = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("healthy asset");
    std::fs::write(dir.path().join("ok.json"), &healthy).expect("healthy asset");
    let registry = dir.path().join("tokenizers.toml");
    std::fs::write(
        &registry,
        format!(
            "[[models]]\nmodel_id = \"c5-panic\"\ntokenizer_id = \"c5-panic-v1\"\nasset_path = \"panic.json\"\nasset_sha256 = \"{:x}\"\n\n\
             [[models]]\nmodel_id = \"c5-ok\"\ntokenizer_id = \"c5-ok-v1\"\nasset_path = \"ok.json\"\nasset_sha256 = \"{:x}\"\n",
            Sha256::digest(asset_bytes),
            Sha256::digest(&healthy)
        ),
    )
    .expect("registry");
    let opened = tributary_recount::TokenizerRegistry::open(&registry).expect("registry parses");
    let verified = opened
        .prepare("c5-panic")
        .expect("registered")
        .expect("hash-verified tokenizer");
    assert!(
        std::panic::catch_unwind(|| verified.count("alpha beta")).is_err(),
        "a hash-verified registered tokenizer must be able to fail at encode"
    );
    for td in test_dbs().await {
        let answers = || {
            vec![
                RawAnswer::json(completion_for("c5-panic", "alpha beta", 4, 2)),
                RawAnswer::json(completion_for("c5-ok", "alpha beta", 4, 2)),
            ]
        };
        let mock = spawn_raw(answers()).await;
        let app = app_with_registry(&td.pool, &registry).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack =
            provision_root(&app, &token, &mock, &["c5-panic", "c5-ok"], 1_000_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000_000).await;
        let mut body = chat_body("c5-panic");
        body["messages"] = json!([{"role": "user", "content": "alpha beta"}]);
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(usage_events(&app, &token, &stack.pool_id).await.is_empty());
        wait_reserved_tokens(&td.pool, &stack.key_id, 259).await;
        assert_eq!(burned_micros(&app, &token, &stack).await, 38_850);

        let mut known_words = chat_body("c5-ok");
        known_words["messages"] = json!([{"role": "user", "content": "alpha beta"}]);
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &known_words)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["count_source"], "gateway", "{event}");
        assert_eq!(event["gateway_prompt_tokens"], 2, "{event}");
        assert_eq!(event["gateway_completion_tokens"], 2, "{event}");
        assert_eq!(burned_micros(&app, &token, &stack).await, 38_850 + 600);
        wait_reserved_tokens(&td.pool, &stack.key_id, 259).await;
    }
}

// D A-105: when the upstream breaks inside the body of an unstreamed answer the quota reservation goes back but the depositor's bucket capacity does not; the estimate stays burned with no row behind it.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 23"]
async fn poc_c5_d_an_upstream_that_breaks_mid_body_leaks_the_bucket_estimate_and_writes_no_row() {
    for td in test_dbs().await {
        let whole = completion_for(KNOWN_MODEL, "alpha beta", 4, 2);
        let half = whole[..whole.len() / 2].to_vec();
        let mock = spawn_raw(vec![
            RawAnswer::json(half).aborted(),
            RawAnswer::json(whole.clone()),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000_000).await;
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{answer}");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(usage_events(&app, &token, &stack.pool_id).await.is_empty());
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, 0);
        assert_eq!(burned_micros(&app, &token, &stack).await, 39_300);

        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(burned_micros(&app, &token, &stack).await, 39_300 + 900);
    }
}

// G A-106: one absurd supplier count on a supplier-counted model is stored and priced at i64::MAX and poisons every later aggregate over the window: Postgres overflows to a 500, SQLite floats to i64::MAX and locks the key out for the day.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 19"]
async fn poc_c5_g_one_absurd_supplier_count_is_stored_and_poisons_every_later_aggregate_of_the_window()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_for(UNKNOWN_MODEL, "alpha", 10, 10)),
            RawAnswer::json(completion_for(UNKNOWN_MODEL, "alpha", 10, i64::MAX)),
            RawAnswer::json(completion_for(UNKNOWN_MODEL, "alpha", 10, 10)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL], 1_000_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000_000).await;
        let mut seen = HashSet::new();
        for (label, cost) in [("honest", json!(3_000)), ("absurd", json!(i64::MAX))] {
            let (status, answer) =
                call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "{label}: {answer}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["count_source"], "supplier", "{label}: {event}");
            assert_eq!(event["cost_micros"], cost, "{label}: {event}");
            assert_eq!(event["recount_flags"], json!([]), "{label}: {event}");
        }
        let engine = td.name;
        let postgres = engine == "postgres";
        let (status, answer) =
            call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
        let expected = if postgres {
            StatusCode::INTERNAL_SERVER_ERROR
        } else {
            StatusCode::TOO_MANY_REQUESTS
        };
        assert_eq!(status, expected, "{engine}: {answer}");
        let (status, summary) = call(
            &app,
            api(
                "GET",
                &format!("/api/v1/usage/summary?pool_id={}&days=1", stack.pool_id),
                &token,
                None,
            ),
        )
        .await;
        assert_eq!(
            status,
            if postgres {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::OK
            },
            "{engine}: {summary}"
        );
        let events = usage_events(&app, &token, &stack.pool_id).await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["cost_micros"], json!(i64::MAX), "{events:?}");
        assert_eq!(mock.captured_count(), 2);
    }
}

// G A-107: on a supplier-counted model a negative supplier count is stored and summed as-is: 110 honest tokens less one "-150" answer leave the window at -40, so a supplier can hand any key back its quota.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 19"]
async fn poc_c5_g_a_negative_supplier_count_is_a_quota_credit_the_window_total_drops_below_zero() {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_for(UNKNOWN_MODEL, "alpha beta", 100, 10)),
            RawAnswer::json(completion_for(UNKNOWN_MODEL, "alpha beta", -150, 0)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL], 1_000_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000).await;
        let mut seen = HashSet::new();
        for (label, supplier_prompt, window_tokens) in [("honest", 100, 110), ("credit", -150, -40)]
        {
            let (status, answer) =
                call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "{label}: {answer}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["prompt_tokens"], supplier_prompt, "{label}: {event}");
            assert_eq!(event["recount_flags"], json!([]), "{label}: {event}");
            let (status, summary) = call(
                &app,
                api(
                    "GET",
                    &format!("/api/v1/usage/summary?pool_id={}&days=1", stack.pool_id),
                    &token,
                    None,
                ),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{summary}");
            assert_eq!(
                summary["totals"]["tokens"], window_tokens,
                "{label}: {summary}"
            );
        }
    }
}

// G A-109: `tools`, `name` and image parts are request text the supplier tokenizes and the gateway does not; a 1,200-token prompt is billed as 8 with no flag anywhere, so the check is one-sided in the buyer's favour.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 17"]
async fn poc_c5_g_prompt_text_outside_message_content_is_never_counted_and_the_undercount_carries_no_flag()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(completion_for(
            KNOWN_MODEL,
            "alpha beta",
            1_200,
            2,
        ))])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let tools: Vec<Value> = (0..12)
            .map(|n| {
                json!({
                    "type": "function",
                    "function": {
                        "name": format!("tool_{n}"),
                        "description": format!("{}{n}", "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua ".repeat(3)),
                        "parameters": {"type": "object", "properties": {"query": {"type": "string"}}}
                    }
                })
            })
            .collect();
        let mut body = chat_body(KNOWN_MODEL);
        body["messages"] = json!([
            {"role": "system", "content": "alpha beta gamma delta"},
            {"role": "user", "name": "alice bob charlie dog eagle fox green hat", "content": [
                {"type": "text", "text": "alpha beta gamma delta"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}}
            ]}
        ]);
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["gateway_prompt_tokens"], 8, "{event}");
        assert_eq!(event["prompt_tokens"], 8, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 1_200, "{event}");
        assert_eq!(event["recount_flags"], json!([]), "{event}");
        assert_eq!(event["cost_micros"], (8 + 2) * PRICE, "{event}");
        let row = summary_row(&app, &token, &stack, KNOWN_MODEL).await;
        assert_eq!(row["flagged_requests"], 0, "{row}");
    }
}

// E A-108: the row's model is whatever name the supplier writes in its answer, so a claimed foreign model is credited with a gateway count its tokenizer never made; and the registry is keyed by exact request string, so an allowed alias of a registered model is billed on the supplier's word.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 24"]
async fn poc_c5_e_the_row_takes_the_suppliers_model_name_and_an_allowed_alias_of_a_registered_model_is_counted_by_the_supplier()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_for(
                CLAIMED_MODEL,
                "alpha beta gamma delta",
                4,
                4,
            )),
            RawAnswer::json(completion_for(
                ALIAS_MODEL,
                "alpha beta gamma delta",
                4,
                400,
            )),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, ALIAS_MODEL],
            1_000_000_000,
        )
        .await;
        let mut seen = HashSet::new();
        for (model, row_model, source, cost) in [
            (
                KNOWN_MODEL,
                CLAIMED_MODEL,
                "gateway",
                json!((4 + 4) * PRICE),
            ),
            (
                ALIAS_MODEL,
                ALIAS_MODEL,
                "supplier",
                json!((4 + 400) * PRICE),
            ),
        ] {
            let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(model))).await;
            assert_eq!(status, StatusCode::OK, "{answer}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["model"], row_model, "{event}");
            assert_eq!(event["count_source"], source, "{event}");
            assert_eq!(
                event["tokenizer_id"],
                if source == "gateway" {
                    "m16-word-v1"
                } else {
                    "none"
                },
                "{event}"
            );
            assert_eq!(event["cost_micros"], cost, "{event}");
            assert_eq!(event["recount_flags"], json!([]), "{event}");
        }
        let claimed = summary_row(&app, &token, &stack, CLAIMED_MODEL).await;
        assert_eq!(claimed["requests"], 1, "{claimed}");
        assert_eq!(claimed["gateway_counted_requests"], 1, "{claimed}");
        assert_eq!(claimed["gateway_counted_share_ppm"], 1_000_000, "{claimed}");
        let alias = summary_row(&app, &token, &stack, ALIAS_MODEL).await;
        assert_eq!(alias["gateway_counted_requests"], 0, "{alias}");
    }
}

// E A-110: the shipped registry document resolves only from the source checkout; copied verbatim to an installed location none of its four assets is found, so an installed binary serves no registered model without a hand-rewritten registry.
#[test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 21"]
fn poc_c5_e_the_shipped_registry_document_resolves_only_from_the_source_checkout() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../recount/tokenizers.toml");
    let text = std::fs::read_to_string(&source).expect("registry document");
    assert!(
        text.contains("../../target/tokenizers/"),
        "the only real tokenizer no longer lives under the build directory"
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let installed = dir.path().join("tokenizers.toml");
    std::fs::copy(&source, &installed).expect("install");
    let registry = tributary_recount::TokenizerRegistry::open(&installed).expect("parses");
    for model in [KNOWN_MODEL, "m16-corrupt", "m16-missing", CLAIMED_MODEL] {
        match registry.prepare(model) {
            Err(error) => assert!(error.to_string().contains("tokenizer asset"), "{error}"),
            Ok(_) => panic!("{model} resolved outside the source checkout"),
        }
    }
    let embedded = tributary_recount::TokenizerRegistry::open_default().expect("default registry");
    assert!(embedded.prepare(KNOWN_MODEL).expect("prepare").is_some());
}

// E clean: a registry entry that traverses to a host file is refused unless the file is itself a valid tokenizer with the pinned hash.
#[test]
fn clean_c5_e_registry_path_traversal_to_a_host_file_cannot_produce_a_tokenizer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let back = "../".repeat(dir.path().components().count());
    let secret = std::fs::read("/etc/passwd").expect("host file");
    let path = dir.path().join("tokenizers.toml");
    std::fs::write(
        &path,
        format!(
            "[[models]]\nmodel_id = \"c5-traverse\"\ntokenizer_id = \"c5-traverse-v1\"\n\
             asset_path = \"{back}etc/passwd\"\nasset_sha256 = \"{:x}\"\n",
            Sha256::digest(&secret)
        ),
    )
    .expect("registry");
    let registry = tributary_recount::TokenizerRegistry::open(&path).expect("parses");
    match registry.prepare("c5-traverse") {
        Err(error) => assert!(
            error.to_string().contains("invalid tokenizer JSON"),
            "{error}"
        ),
        Ok(_) => panic!("a host file became a tokenizer"),
    }
}

// E clean: two registry entries for one model id refuse the whole registry at parse time.
#[test]
fn clean_c5_e_duplicate_model_ids_in_the_registry_are_refused_at_parse() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("tokenizers.toml");
    std::fs::write(&path, "[[models]]\nmodel_id = \"c5\"\ntokenizer_id = \"a\"\nasset_path = \"a.json\"\nasset_sha256 = \"00\"\n[[models]]\nmodel_id = \"c5\"\ntokenizer_id = \"b\"\nasset_path = \"b.json\"\nasset_sha256 = \"00\"\n")
        .expect("registry");
    assert!(tributary_recount::TokenizerRegistry::open(&path).is_err());
}

// F A-112: the recount summary reads every usage row of the pool on every call, with no window, limit or index beyond pool_id; rows are inserted directly to time the read, which grows with the pool's whole history.
#[tokio::test]
async fn poc_c5_f_the_recount_summary_reads_every_row_of_the_pool_on_every_call() {
    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let run = db::new_id();
        let mut inserted = 0;
        let mut timings = Vec::new();
        for batch in [4_000, 16_000] {
            insert_history_rows(&td.pool, &stack, &run, inserted..inserted + batch).await;
            inserted += batch;
            let started = Instant::now();
            let row = summary_row(&app, &token, &stack, KNOWN_MODEL).await;
            timings.push((inserted, started.elapsed().as_millis()));
            assert_eq!(row["requests"], inserted, "{row}");
        }
        eprintln!("c5 recount-summary read (rows, ms): {timings:?}");
    }
}

// A A-113 (A-062 after M16): an HTTP-error answer lands a row that bills the gateway's own prompt count, so a failed call consumes the caller's token window.
#[tokio::test]
#[ignore = "fixed at a06b8c8..f80f267; encoded as doctrine sentence 20"]
async fn poc_c5_a_an_upstream_http_error_bills_the_gateways_prompt_count_to_the_caller() {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(
                br#"{"error":{"message":"rate limited","type":"rate_limit_error"}}"#.to_vec(),
            )
            .with_status(StatusCode::TOO_MANY_REQUESTS),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{answer}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        quota_rule(&app, &token, &stack.key_id, 4).await;
        assert_eq!(event["status"], "429", "{event}");
        assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
        assert_eq!(event["prompt_tokens"], 4, "{event}");
        assert_eq!(event["completion_tokens"], 0, "{event}");
        assert_eq!(event["cost_micros"], 4 * PRICE, "{event}");
        tokio::time::sleep(Duration::from_millis(5_500)).await;
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{answer}");
        assert!(answer.to_string().contains("Limit reached"), "{answer}");
        assert_eq!(mock.captured_count(), 1);
    }
}

// A clean: no other OpenAI-style route reaches the supplier; /v1/models answers locally and only /v1/chat/completions dials upstream, behind the meter.
#[tokio::test]
async fn clean_c5_a_no_gateway_route_but_chat_completions_reaches_the_upstream() {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(completion_for(
            "m-test",
            "alpha beta",
            4,
            2,
        ))])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let setup = common::setup_working(&td.pool, &mock).await;
        for path in [
            "/v1/completions",
            "/v1/embeddings",
            "/v1/responses",
            "/v1/images/generations",
            "/v1/audio/transcriptions",
            "/v1/audio/speech",
            "/v1/moderations",
            "/v1/rerank",
            "/v1/messages",
        ] {
            let request = Request::builder()
                .method("POST")
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", setup.key_raw))
                .body(Body::from(chat_body("m-test").to_string()))
                .expect("request");
            let (status, body) = call(&app, request).await;
            assert!(
                status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED,
                "{path}: {status} {body}"
            );
        }
        let (status, models) = call(&app, api("GET", "/v1/models", &setup.key_raw, None)).await;
        assert_eq!(status, StatusCode::OK, "{models}");
        assert!(models.to_string().contains("m-test"), "{models}");
        assert_eq!(mock.captured_count(), 0);
        let (status, answer) = call(&app, chat_req(&setup.key_raw, &chat_body("m-test"))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(mock.captured_count(), 1);
    }
}

// A clean: with n above one the unstreamed meter counts every choice's content (two two-word choices count 4).
#[tokio::test]
async fn clean_c5_a_every_choice_of_an_unstreamed_multi_choice_answer_is_counted() {
    for td in test_dbs().await {
        let answer = json!({
            "id": "chatcmpl-c5",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [
                {"index": 0, "message": {"role": "assistant", "content": "alpha beta"}, "finish_reason": "stop"},
                {"index": 1, "message": {"role": "assistant", "content": "gamma delta"}, "finish_reason": "stop"}
            ]
        })
        .to_string()
        .into_bytes();
        let mock = spawn_raw(vec![RawAnswer::json(answer)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000_000).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["gateway_completion_tokens"], 4, "{event}");
        assert_eq!(event["completion_tokens"], 4, "{event}");
    }
}

// G clean: the tolerance predicate holds at the i64 extremes and flags them.
#[test]
fn clean_c5_g_the_tolerance_predicate_holds_at_the_i64_extremes() {
    assert!(tributary_recount::completion_is_outside_tolerance(
        i64::MIN,
        i64::MAX
    ));
    assert!(tributary_recount::completion_is_outside_tolerance(0, 1));
    assert!(!tributary_recount::completion_is_outside_tolerance(0, 0));
    assert!(!tributary_recount::completion_is_outside_tolerance(
        i64::MAX,
        i64::MAX
    ));
}

// A A-098 (observation): a surrogate pair split across two deltas is one emoji to any client; to the meter each half is an unparseable string, so both halves are dropped from the count.
#[test]
fn obs_c5_c_a_surrogate_pair_split_across_deltas_is_dropped_from_the_count_by_both_halves() {
    let stream = concat!(
        "data: {\"id\":\"c5\",\"model\":\"m16-word\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\\ud83d\"}}]}\n\n",
        "data: {\"id\":\"c5\",\"model\":\"m16-word\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\\ude00\"}}]}\n\n"
    );
    let mut meter = tributary_gateway::sse::SseMeter::new(true);
    let wire = [meter.feed(stream.as_bytes()), meter.finish()].concat();
    let forwarded = String::from_utf8_lossy(&wire).into_owned();
    assert!(
        forwarded.contains("\\ud83d") && forwarded.contains("\\ude00"),
        "{forwarded}"
    );
    assert_eq!(meter.counted_completion_text(), "");
}
