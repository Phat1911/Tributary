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
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::chart::{AccountCode, OwnerKind};
use tributary_ledger::{Ledger, SqlLedger};

const KNOWN_MODEL: &str = "m16-word";
const UNKNOWN_MODEL: &str = "m16-unregistered";
const DATE_ALIAS: &str = "m16-word-2026-12-11";
const PRICE: i64 = 150;

#[derive(Clone)]
struct RawAnswer {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    abort_after_body: bool,
    stall: Option<Arc<Notify>>,
    extra_header: Option<(&'static str, &'static str)>,
}

impl RawAnswer {
    fn json(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "application/json",
            body,
            abort_after_body: false,
            stall: None,
            extra_header: None,
        }
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body,
            abort_after_body: false,
            stall: None,
            extra_header: None,
        }
    }

    fn with_status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }

    fn aborted(mut self) -> Self {
        self.abort_after_body = true;
        self
    }

    fn stalled_sse(gate: Arc<Notify>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort_after_body: false,
            stall: Some(gate),
            extra_header: None,
        }
    }

    fn gated_sse(gate: Arc<Notify>, body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body,
            abort_after_body: false,
            stall: Some(gate),
            extra_header: None,
        }
    }

    fn with_header(mut self, name: &'static str, value: &'static str) -> Self {
        self.extra_header = Some((name, value));
        self
    }
}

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
                let body = if answer.abort_after_body {
                    Body::from_stream(futures_util::stream::unfold(
                        (answer.body, 0_u8),
                        |(body, step)| async move {
                            match step {
                                0 if !body.is_empty() => Some((
                                    Ok::<Bytes, std::io::Error>(Bytes::from(body)),
                                    (Vec::new(), 1),
                                )),
                                1 => {
                                    tokio::time::sleep(Duration::from_millis(50)).await;
                                    Some((
                                        Err(std::io::Error::new(
                                            std::io::ErrorKind::ConnectionAborted,
                                            "upstream aborted stream",
                                        )),
                                        (body, 2),
                                    ))
                                }
                                _ => None,
                            }
                        },
                    ))
                } else if let Some(gate) = answer.stall {
                    let bytes = answer.body;
                    Body::from_stream(futures_util::stream::unfold(
                        (Some(gate), bytes, 0_u8),
                        |(gate, body, step)| async move {
                            match step {
                                0 => {
                                    let gate = gate?;
                                    gate.notified().await;
                                    if body.is_empty() {
                                        None
                                    } else {
                                        Some((
                                            Ok::<Bytes, std::io::Error>(Bytes::from(body.clone())),
                                            (None, body, 1),
                                        ))
                                    }
                                }
                                _ => None,
                            }
                        },
                    ))
                } else {
                    Body::from(answer.body)
                };
                let mut builder = Response::builder()
                    .status(answer.status)
                    .header(header::CONTENT_TYPE, answer.content_type);
                if let Some((k, v)) = answer.extra_header {
                    builder = builder.header(k, v);
                }
                builder.body(body).expect("mock response")
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind raw mock");
    let addr = listener.local_addr().expect("mock addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        captured,
    }
}

struct Stack {
    pool_id: String,
    key_id: String,
    key_raw: String,
    depositor_id: String,
}

fn api(method: &str, uri: &str, token: &str, body: Option<&Value>) -> Request<Body> {
    let b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(v) => b.body(Body::from(v.to_string())).expect("req"),
        None => b.body(Body::empty()).expect("req"),
    }
}

fn chat_req(key: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::from(body.to_string()))
        .expect("chat req")
}

fn chat_body(model: &str) -> Value {
    json!({
        "model": model,
        "messages": [{"role": "user", "content": "alpha beta gamma delta"}]
    })
}

async fn drain_holding(response: axum::response::Response) -> (Vec<u8>, Body) {
    use http_body_util::BodyExt;
    let mut body = response.into_body();
    let mut raw = Vec::new();
    while let Some(frame) = tokio::time::timeout(Duration::from_secs(10), body.frame())
        .await
        .expect("stream did not end")
        .transpose()
        .expect("frame")
    {
        if let Ok(data) = frame.into_data() {
            raw.extend_from_slice(&data);
        }
    }
    (raw, body)
}

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("oneshot");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 16 * 1024 * 1024)
        .await
        .expect("body")
        .to_vec();
    (status, bytes)
}

async fn call(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let (status, bytes) = call_bytes(app, req).await;
    let body = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, body)
}

async fn admin_token(pool: &Db, app: &axum::Router) -> String {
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
    panic!("admin login failed")
}

async fn provision_root(
    app: &axum::Router,
    token: &str,
    mock: &MockUpstream,
    models: &[&str],
    contributed_micros: i64,
) -> Stack {
    let (s, org) = call(
        app,
        api(
            "POST",
            "/api/v1/orgs",
            token,
            Some(&json!({"name": "C7", "slug": format!("c7-{}", db::new_id())})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "org: {org}");
    let org_id = org["id"].as_str().expect("org id").to_string();
    let (s, pool) = call(
        app,
        api(
            "POST",
            "/api/v1/pools",
            token,
            Some(&json!({
                "org_id": org_id,
                "name": "C7 Root",
                "kind": "root",
                "model_allowlist": models,
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "pool: {pool}");
    let pool_id = pool["id"].as_str().expect("pool id").to_string();
    let (s, dep) = call(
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
                "contributed_micros": contributed_micros,
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "deposit: {dep}");
    let depositor_id = dep["depositor_id"].as_str().expect("depositor").to_string();
    let email = format!("c7-{}@trib.test", db::new_id());
    let (s, member) = call(
        app,
        api(
            "POST",
            "/api/v1/members",
            token,
            Some(&json!({
                "org_id": org_id,
                "email": email,
                "password": "hunter2hunter2"
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "member: {member}");
    let (s, key) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/keys"),
            token,
            Some(&json!({"user_id": member["id"]})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "key: {key}");
    common::fund_wallet(
        app,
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

async fn usage_events(app: &axum::Router, token: &str, pool_id: &str) -> Vec<Value> {
    let (s, body) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/usage?pool_id={pool_id}&limit=200"),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "usage: {body}");
    body["events"].as_array().cloned().unwrap_or_default()
}

async fn wait_new_event(
    app: &axum::Router,
    token: &str,
    stack: &Stack,
    seen: &HashSet<String>,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(ev) = usage_events(app, token, &stack.pool_id)
            .await
            .into_iter()
            .find(|e| e["id"].as_str().is_some_and(|id| !seen.contains(id)))
        {
            return ev;
        }
        assert!(Instant::now() < deadline, "usage row did not appear");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn settle(app: &axum::Router, token: &str, pool_id: &str) -> Value {
    let (s, body) = call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/settle"),
            token,
            Some(&json!({
                "from_ms": 0,
                "to_ms": db::now_ms() + 60_000,
                "fee_bps": 800,
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "settle: {body}");
    body
}

async fn member_token_for_key(pool: &Db, app: &axum::Router, key_id: &str) -> String {
    let sql = pool.sql("SELECT user_id FROM pool_keys WHERE id = ?");
    let user_id: String = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key_id)
        .fetch_one(pool.pool())
        .await
        .expect("key owner")
        .get("user_id");
    let sql = pool.sql("SELECT email FROM users WHERE id = ?");
    let email: String = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(user_id)
        .fetch_one(pool.pool())
        .await
        .expect("member email")
        .get("email");
    let (s, body) = call(
        app,
        api(
            "POST",
            "/api/v1/auth/login",
            "",
            Some(&json!({"email": email, "password": "hunter2hunter2"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "member login: {body}");
    body["token"].as_str().expect("member token").to_string()
}

fn completion_json(model: &str, content: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-c7",
        "object": "chat.completion",
        "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

fn has_flag(event: &Value, flag: &str) -> bool {
    event["recount_flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|candidate| candidate == flag))
}

fn repeated_words(count: usize) -> String {
    vec!["alpha"; count].join(" ")
}

fn raw_content_chunk(text: &str) -> String {
    format!(
        "data: {{\"id\":\"c7\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{}}}}}]}}\n\n",
        serde_json::to_string(text).expect("content")
    )
}

fn raw_usage_chunk(prompt: i64, completion: i64) -> String {
    format!(
        "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":{prompt},\"completion_tokens\":{completion}}}}}\n\n"
    )
}

async fn quota_rule(app: &axum::Router, token: &str, key_id: &str, limit_tokens: i64) {
    let (s, body) = call(
        app,
        api(
            "POST",
            "/api/v1/quota-rules",
            token,
            Some(&json!({
                "subject_kind": "pool_key",
                "subject_id": key_id,
                "period": "day",
                "limit_tokens": limit_tokens,
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "quota rule: {body}");
}

async fn request_limit(app: &axum::Router, token: &str, key_id: &str, limit: i64) {
    let (s, body) = call(
        app,
        api(
            "POST",
            "/api/v1/quota-rules",
            token,
            Some(&json!({
                "subject_kind": "pool_key",
                "subject_id": key_id,
                "period": "minute",
                "limit_requests": limit,
            })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "request limit: {body}");
}

async fn reserved_tokens(pool: &Db, key_id: &str) -> i64 {
    let sql = pool.sql(
        "SELECT CAST(COALESCE(SUM(reserved_tokens), 0) AS BIGINT) AS r \
         FROM quota_buckets WHERE subject_kind = 'pool_key' AND subject_id = ?",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key_id)
        .fetch_one(pool.pool())
        .await
        .expect("reserved")
        .get("r")
}

async fn lease_counts(pool: &Db, pool_id: &str) -> (i64, i64) {
    let quota = pool.sql(
        "SELECT COUNT(*) AS n FROM quota_reservation_leases l \
         JOIN quota_buckets b ON b.subject_id = l.subject_id WHERE b.subject_id IN \
         (SELECT id FROM pool_keys WHERE pool_id = ?)",
    );
    let quota: i64 = sqlx::query(sqlx::AssertSqlSafe(quota.as_str()))
        .bind(pool_id)
        .fetch_one(pool.pool())
        .await
        .expect("quota leases")
        .get("n");
    let capacity =
        pool.sql("SELECT COUNT(*) AS n FROM depositor_reservation_leases WHERE pool_id = ?");
    let capacity: i64 = sqlx::query(sqlx::AssertSqlSafe(capacity.as_str()))
        .bind(pool_id)
        .fetch_one(pool.pool())
        .await
        .expect("capacity leases")
        .get("n");
    (quota, capacity)
}

async fn position(pool: &Db, pool_id: &str, depositor_id: &str) -> (i64, i64, i64) {
    let sql = pool.sql(
        "SELECT burned_micros, reserved_micros, settled_burn_micros \
         FROM depositor_bucket_positions WHERE pool_id = ? AND depositor_id = ?",
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(pool_id)
        .bind(depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("position");
    (
        row.get("burned_micros"),
        row.get("reserved_micros"),
        row.get("settled_burn_micros"),
    )
}

async fn app_for_instance(pool: &Db, instance: &str) -> axum::Router {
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
        quota: tributary_gateway::quota::QuotaEngine::for_instance(instance),
        recount: tributary_recount::TokenizerRegistry::open_default().expect("default registry"),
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

// Extractor A-132: SseMeter::feed splits CRLF (\r\n) into \r and \n, firing finish_event after every line and dropping multi-line CRLF SSE events to 0 completion tokens.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 42"]
async fn poc_c7_a132_crlf_multiline_sse_event_counts_zero_completion_tokens() {
    for td in test_dbs().await {
        let crlf_split = format!(
            "data: {{\"id\":\"c7\",\"object\":\"chat.completion.chunk\",\"model\":\"{KNOWN_MODEL}\",\r\n\
             data: \"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}]}}\r\n\r\n\
             data: {{\"id\":\"c7\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\r\n\r\n\
             data: [DONE]\r\n\r\n"
        );
        let mock = spawn_raw(vec![RawAnswer::sse(crlf_split.into_bytes())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut body = chat_body(KNOWN_MODEL);
        body["stream"] = json!(true);
        let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&raw).contains("alpha beta gamma delta"));
        let ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(ev["gateway_completion_tokens"], 0, "{ev}");
        assert_eq!(ev["completion_tokens"], 0, "{ev}");
    }
}

// Failures A-133: a stream that emits a usage chunk and aborts before any token, or a 200 SSE stream carrying an error object, bills as a served 200 and consumes a request limit.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 42"]
async fn poc_c7_a133_stream_usage_then_abort_and_200_sse_error_object_bill_and_consume_request_limit()
 {
    for td in test_dbs().await {
        let usage_only = format!(
            "data: {{\"id\":\"c7\",\"model\":\"{UNKNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":60,\"completion_tokens\":50}}}}\n\n"
        );
        let mock = spawn_raw(vec![RawAnswer::sse(usage_only.into_bytes()).aborted()]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL], 10_000_000).await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let mut body = chat_body(UNKNOWN_MODEL);
        body["stream"] = json!(true);
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &body))
            .await
            .expect("aborted stream");
        let (raw, held) = drain_holding(response).await;
        assert!(
            !String::from_utf8_lossy(&raw).contains("content"),
            "{raw:?}"
        );
        let ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        drop(held);
        assert_eq!(ev["status"], "200", "{ev}");
        assert_eq!(ev["prompt_tokens"], 60, "{ev}");
        assert_eq!(ev["completion_tokens"], 50, "{ev}");
        assert_eq!(ev["cost_micros"], 110 * PRICE, "{ev}");
        assert_eq!(ev["recount_flags"], json!([]), "{ev}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (s, denied) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(
            s,
            StatusCode::TOO_MANY_REQUESTS,
            "aborted stream consumed request limit: {denied}"
        );

        let sse_error =
            b"data: {\"error\":{\"message\":\"overloaded\",\"type\":\"server_error\"}}\n\n"
                .to_vec();
        let mock2 = spawn_raw(vec![RawAnswer::sse(sse_error)]).await;
        let app2 = test_app(td.pool.clone(), &mock2).await;
        let stack2 = provision_root(&app2, &token, &mock2, &[KNOWN_MODEL], 10_000_000).await;
        request_limit(&app2, &token, &stack2.key_id, 1).await;
        let mut body2 = chat_body(KNOWN_MODEL);
        body2["stream"] = json!(true);
        let response = app2
            .clone()
            .oneshot(chat_req(&stack2.key_raw, &body2))
            .await
            .expect("error stream");
        assert_eq!(response.status(), StatusCode::OK);
        let (_raw, held) = drain_holding(response).await;
        let ev2 = wait_new_event(&app2, &token, &stack2, &HashSet::new()).await;
        drop(held);
        assert_eq!(ev2["status"], "200", "{ev2}");
        assert_eq!(ev2["prompt_tokens"], 4, "{ev2}");
        assert_eq!(ev2["cost_micros"], 4 * PRICE, "{ev2}");
        assert!(has_flag(&ev2, "supplier_prompt_undercount"), "{ev2}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (s, denied) = call(&app2, chat_req(&stack2.key_raw, &body2)).await;
        assert_eq!(
            s,
            StatusCode::TOO_MANY_REQUESTS,
            "200 SSE error consumed request limit: {denied}"
        );
    }
}

// Character fallback A-134: quota::estimate_tokens ignores array-of-parts content and counts UTF-8 bytes/4 for CJK, capping unregistered character fallback far below actual text.
#[tokio::test]
#[ignore = "fixed at 3a014e8..637f6cf; encoded as doctrine sentence 43"]
async fn poc_c7_a134_unregistered_character_fallback_capped_by_string_only_estimate_underbills_parts_and_cjk()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 0, 0)),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "天地玄黄", 0, 0)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();

        let parts_req = json!({
            "model": UNKNOWN_MODEL,
            "max_tokens": 1,
            "messages": [{"role": "user", "content": [{"type": "text", "text": "a".repeat(400)}]}]
        });
        let (s, _) = call(&app, chat_req(&stack.key_raw, &parts_req)).await;
        assert_eq!(s, StatusCode::OK);
        let ev1 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev1["id"].as_str().expect("id").to_string());
        assert_eq!(ev1["prompt_tokens"], 2, "{ev1}");
        assert_eq!(ev1["completion_tokens"], 0, "{ev1}");

        let cjk_req = json!({
            "model": UNKNOWN_MODEL,
            "max_tokens": 0,
            "messages": [{"role": "user", "content": "天".repeat(100)}]
        });
        let (s, _) = call(&app, chat_req(&stack.key_raw, &cjk_req)).await;
        assert_eq!(s, StatusCode::OK);
        let ev2 = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(ev2["prompt_tokens"], 75, "{ev2}");
        assert_eq!(ev2["completion_tokens"], 0, "{ev2}");
    }
}

// Verifier A-135: derive_image_registry writes an empty registry file before verify_all() fails, and the gateway starts silently on an empty registry.
#[tokio::test]
#[ignore = "fixed at 3a014e8..637f6cf; encoded as doctrine sentence 41"]
async fn poc_c7_a135_derive_image_registry_leaves_empty_file_and_empty_registry_starts_silently() {
    let dir = tempfile::tempdir().expect("tempdir");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good");
    std::fs::write(dir.path().join("good.json"), &good).expect("write good");
    let hash = format!("{:x}", Sha256::digest(&good));
    let source = dir.path().join("only-fixtures.toml");
    std::fs::write(
        &source,
        format!(
            "[[models]]\nmodel_id = \"m16-word\"\ntokenizer_id = \"m16-word-v1\"\nasset_path = \"good.json\"\nasset_sha256 = \"{hash}\"\nfixture = true\n"
        ),
    )
    .expect("write source");
    let derived = dir.path().join("derived.toml");
    let out = Command::new(env!("CARGO_BIN_EXE_tributary-gateway"))
        .args(["verify-tokenizers"])
        .arg(&source)
        .arg("--derive-image")
        .arg(&derived)
        .output()
        .expect("run derive");
    assert!(!out.status.success(), "only-fixtures must fail verify_all");
    assert!(derived.exists(), "empty derived file was left on disk");
    let text = std::fs::read_to_string(&derived).expect("read derived");
    assert!(text.contains("models = []"), "{text}");

    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(completion_json(
            KNOWN_MODEL,
            "alpha beta",
            4,
            50,
        ))])
        .await;
        let app = app_with_registry(&td.pool, &derived).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(ev["count_source"], "supplier", "{ev}");
    }
}

// Reservations clean: distinct instance restarts spare live leases, double-release is idempotent, and in-flight stream reserves are excluded from settle.
#[tokio::test]
async fn clean_c7_reservations_leases_and_settle_arithmetic_hold() {
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate.clone())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;

        let mut req = chat_body(KNOWN_MODEL);
        req["stream"] = json!(true);
        req["max_tokens"] = json!(100);
        let resp = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &req))
            .await
            .expect("stream");
        assert_eq!(resp.status(), StatusCode::OK);

        db::release_reservations_for_instance(&td.pool, "other-instance")
            .await
            .expect("other instance quota release");
        tributary_gateway::depositor_mode::release_capacity_for_instance(
            &td.pool,
            "other-instance",
        )
        .await
        .expect("other instance capacity release");

        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], 0, "{settled}");

        drop(resp);
        gate.notify_waiters();
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

// Edge shapes clean: non-1 n, alias limits, 1B reasoning, legacy rows, surrogate scanner, 200 empty/201/204/429, and never-free bucket drain hold.
#[tokio::test]
async fn clean_c7_limits_reasoning_history_extractor_failures_and_never_free_hold() {
    assert!(tributary_recount::parse_response_json(r#"{"a":"\"\\ud83d"}"#).is_ok());
    assert!(tributary_recount::parse_response_json(r#"{"a":"\ude00"}"#).is_ok());
    assert!(tributary_recount::parse_response_json(r#"{"a":"\ud83d\ude00"}"#).is_ok());
    assert!(tributary_recount::parse_response_json(r#"{"a":"abc\"#).is_err());

    for td in test_dbs().await {
        let mut n_str_resp =
            serde_json::from_slice::<Value>(&completion_json(KNOWN_MODEL, "alpha beta", 4, 12))
                .expect("json");
        n_str_resp["usage"]["completion_tokens_details"] = json!({"reasoning_tokens": 10});
        let mock = spawn_raw(vec![
            RawAnswer::json(n_str_resp.to_string().into_bytes()),
            RawAnswer::json(b"{}".to_vec()),
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 4, 2))
                .with_status(StatusCode::CREATED),
            RawAnswer::json(Vec::new()).with_status(StatusCode::NO_CONTENT),
            RawAnswer::json(br#"{"error":{"message":"slow"}}"#.to_vec())
                .with_status(StatusCode::TOO_MANY_REQUESTS)
                .with_header("retry-after", "3"),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 0, 0)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, UNKNOWN_MODEL, DATE_ALIAS],
            10_000_000,
        )
        .await;
        let mut seen = HashSet::new();

        let mut n_str = chat_body(DATE_ALIAS);
        n_str["n"] = json!("2");
        let (s, _) = call(&app, chat_req(&stack.key_raw, &n_str)).await;
        assert_eq!(s, StatusCode::OK);
        let ev1 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev1["id"].as_str().expect("id").to_string());
        assert_eq!(ev1["completion_tokens"], 2, "{ev1}");
        assert!(has_flag(&ev1, "reasoning_declared_untrusted"), "{ev1}");

        for expected_status in [
            StatusCode::OK,
            StatusCode::CREATED,
            StatusCode::NO_CONTENT,
            StatusCode::TOO_MANY_REQUESTS,
        ] {
            let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(s, expected_status);
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            if expected_status == StatusCode::CREATED {
                assert_eq!(ev["cost_micros"], 6 * PRICE, "{ev}");
            } else {
                assert_eq!(ev["cost_micros"], 0, "{ev}");
            }
        }

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev_nf = wait_new_event(&app, &token, &stack, &seen).await;
        assert!(ev_nf["cost_micros"].as_i64().unwrap() > 0, "{ev_nf}");
        assert!(has_flag(&ev_nf, "supplier_usage_missing"), "{ev_nf}");
    }

    assert_eq!(tributary_recount::character_count("   "), 1);
    assert_eq!(tributary_recount::character_count("👍🏽"), 1);
    assert_eq!(tributary_recount::character_count("ＡＢＣＤ"), 4);
    let exact = tributary_recount::reconcile_counts_with_bounds(
        tributary_recount::RecountInput {
            supplier_prompt: 68,
            supplier_completion: 2,
            gateway_prompt: Some(4),
            gateway_completion: Some(2),
            declared_reasoning: None,
            completion_limit: Some(1_000_000_000),
            estimate_tokens: 1_000_000_006,
            success: true,
        },
        true,
        tributary_recount::RecountBounds {
            forwarded_prompt: Some(4),
            ..Default::default()
        },
    );
    assert_eq!(exact.billed_prompt_tokens, 68);
    assert!(exact.flags.is_empty(), "{:?}", exact.flags);
    let over = tributary_recount::reconcile_counts_with_bounds(
        tributary_recount::RecountInput {
            supplier_prompt: 69,
            supplier_completion: 2,
            gateway_prompt: Some(4),
            gateway_completion: Some(2),
            declared_reasoning: Some(1_000_000_000),
            completion_limit: Some(1_000_000_000),
            estimate_tokens: 1_000_000_006,
            success: true,
        },
        true,
        tributary_recount::RecountBounds {
            forwarded_prompt: Some(4),
            ..Default::default()
        },
    );
    assert_eq!(over.billed_prompt_tokens, 68);
    assert_eq!(over.billed_completion_tokens, 1_000_000_000);
    assert!(over.flags.iter().any(|f| f == "supplier_prompt_overcount"));
    assert!(
        over.flags
            .iter()
            .any(|f| f == "reasoning_declared_over_limit")
    );

    let mut ex = tributary_recount::CompletionExtractor::default();
    ex.ingest(
        0,
        &json!({
            "content": [{"type": "text", "text": 42}],
            "audio": {"id": "a1", "data": "AAAA", "transcript": ""},
            "tool_calls": [{"index": 0, "function": {"name": "f", "arguments": [1, 2]}}]
        }),
    );
    assert!(ex.answer_uncounted());
    assert!(ex.text().contains("[1,2]"));
}

// Whole journey (Task D): buyer path through public API with lying registered, honest unregistered, and stalled stream; verifies row, summary, member cap, settle, and root record.
#[tokio::test]
async fn journey_c7_buyer_end_to_end_lying_registered_honest_unregistered_and_stalled_stream() {
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(
                KNOWN_MODEL,
                "alpha beta",
                1_000_000_000,
                500,
            )),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "epsilon zeta", 8, 9)),
            RawAnswer::stalled_sse(gate.clone()),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, UNKNOWN_MODEL],
            10_000_000,
        )
        .await;
        let (s, _) = call(
            &app,
            api(
                "POST",
                "/api/v1/quota-rules",
                &token,
                Some(&json!({
                    "subject_kind": "pool_key",
                    "subject_id": stack.key_id,
                    "period": "day",
                    "limit_tokens": 10_000,
                })),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let mut seen = HashSet::new();

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev_lie = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev_lie["id"].as_str().expect("id").to_string());
        assert_eq!(ev_lie["prompt_tokens"], 68, "{ev_lie}");
        assert_eq!(ev_lie["completion_tokens"], 2, "{ev_lie}");
        assert!(has_flag(&ev_lie, "supplier_prompt_overcount"), "{ev_lie}");
        assert!(
            has_flag(&ev_lie, "supplier_completion_mismatch"),
            "{ev_lie}"
        );

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev_honest = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev_honest["id"].as_str().expect("id").to_string());
        assert_eq!(ev_honest["prompt_tokens"], 8, "{ev_honest}");
        assert_eq!(ev_honest["completion_tokens"], 9, "{ev_honest}");
        assert_eq!(ev_honest["recount_flags"], json!([]), "{ev_honest}");

        let mut stall_req = chat_body(KNOWN_MODEL);
        stall_req["stream"] = json!(true);
        stall_req["max_tokens"] = json!(500);
        let resp = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stall_req))
            .await
            .expect("stalled");
        assert_eq!(resp.status(), StatusCode::OK);
        drop(resp);
        gate.notify_waiters();
        tokio::time::sleep(Duration::from_millis(200)).await;

        let expected_tokens = 68 + 2 + 8 + 9;
        let expected_cost = expected_tokens * PRICE;

        let (s, summary) = call(
            &app,
            api(
                "GET",
                &format!("/api/v1/usage/summary?pool_id={}&days=1", stack.pool_id),
                &token,
                None,
            ),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{summary}");
        assert_eq!(summary["totals"]["tokens"], expected_tokens, "{summary}");
        assert_eq!(summary["totals"]["requests"], 2, "{summary}");

        let member = member_token_for_key(&td.pool, &app, &stack.key_id).await;
        let (s, keys) = call(&app, api("GET", "/api/v1/me/keys", &member, None)).await;
        assert_eq!(s, StatusCode::OK, "{keys}");
        let key = keys
            .as_array()
            .expect("keys")
            .iter()
            .find(|k| k["id"] == json!(stack.key_id))
            .expect("key");
        assert_eq!(key["cap"]["used_tokens"], expected_tokens, "{key}");

        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], expected_cost, "{settled}");
        let fee = expected_cost * 800 / 10_000;
        assert_eq!(settled["fee_micros"], fee, "{settled}");

        let sql = td.pool.sql(
            "SELECT response_json FROM settle_runs WHERE pool_id = ? ORDER BY created_at DESC LIMIT 1",
        );
        let root_json: String = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&stack.pool_id)
            .fetch_one(td.pool.pool())
            .await
            .expect("settle_runs")
            .get("response_json");
        let root: Value = serde_json::from_str(&root_json).expect("root json");
        assert_eq!(root["distributable_micros"], expected_cost, "{root}");

        let ledger = SqlLedger::new(td.pool.clone());
        let payable = match ledger
            .account_id(
                AccountCode::PayableDepositor,
                OwnerKind::Depositor,
                &stack.depositor_id,
            )
            .await
            .expect("account id")
        {
            Some(id) => ledger
                .account_balance(&id)
                .await
                .expect("balance")
                .normal
                .micros(),
            None => 0,
        };
        assert_eq!(payable, expected_cost - fee);
    }
}

// Suite A-141: four mutants (M04 settle ignores reserved_micros, M08 derive skips verify_all, M09 surrogate scanner rewrites valid pairs, M10 failed 200 keeps status 200) survive all 37 doctrine sentences.
#[test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 46 (pins)"]
fn poc_c7_a141_four_mutants_of_sentences_30_32_33_35_survive_the_doctrine_suite() {
    let suite = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m16_doctrine.rs"),
    )
    .expect("m16_doctrine.rs");
    let s30 = suite.find("async fn a_stream_ends_when").expect("s30");
    let s31 = suite.find("async fn history_is_frozen").expect("s31");
    let s32 = suite
        .find("async fn a_2xx_answer_that_carries")
        .expect("s32");
    let s33 = suite.find("fn the_build_verifier_is").expect("s33");
    let s35 = suite.find("async fn the_extractor_reads").expect("s35");
    let s36 = suite.find("async fn the_boundaries_hold").expect("s36");

    assert!(
        suite[s30..s31].find("drop(response)") < suite[s30..s31].find("settle(&app"),
        "M04 gap: sentence 30 drops the stream before calling settle"
    );
    assert!(
        !suite[s32..s33].contains("event[\"status\"]"),
        "M10 gap: sentence 32 never asserts non-2xx status on 200-error/empty-choices rows"
    );
    assert!(
        !suite[s35..s36].contains("\\ude00"),
        "M09 gap: sentence 35 never tests a valid UTF-16 surrogate pair"
    );
}

// Reservations A-136: a boot under a shared instance name releases a LIVE peer's leases; the peer's in-flight request then settles into the void — its row carries the cost, the position never does, settle pays nothing.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 40"]
async fn poc_c7_a136_a_restart_under_a_shared_instance_name_releases_a_live_peers_leases_and_its_served_request_is_never_paid()
 {
    for td in test_dbs().await {
        for (label, newcomer, expect_paid) in [("shared name", "c7-shared", false)] {
            let gate = Arc::new(Notify::new());
            let stream = format!(
                "{}{}data: [DONE]\n\n",
                raw_content_chunk("alpha beta"),
                raw_usage_chunk(4, 2)
            );
            let mock = spawn_raw(vec![RawAnswer::gated_sse(
                gate.clone(),
                stream.into_bytes(),
            )])
            .await;
            let peer = app_for_instance(&td.pool, "c7-shared").await;
            let token = admin_token(&td.pool, &peer).await;
            let stack = provision_root(&peer, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
            quota_rule(&peer, &token, &stack.key_id, 1_000_000).await;
            let mut req = chat_body(KNOWN_MODEL);
            req["stream"] = json!(true);
            req["max_tokens"] = json!(100);
            let resp = peer
                .clone()
                .oneshot(chat_req(&stack.key_raw, &req))
                .await
                .expect("stream headers");
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                lease_counts(&td.pool, &stack.pool_id).await,
                (1, 1),
                "{label}: leases pinned before the restart"
            );
            db::release_reservations_for_instance(&td.pool, newcomer)
                .await
                .expect("newcomer quota release");
            tributary_gateway::depositor_mode::release_capacity_for_instance(&td.pool, newcomer)
                .await
                .expect("newcomer capacity release");
            let live = if expect_paid { 1 } else { 0 };
            assert_eq!(
                lease_counts(&td.pool, &stack.pool_id).await,
                (live, live),
                "{label}: leases after the newcomer's startup release"
            );
            gate.notify_waiters();
            let (body, held) = drain_holding(resp).await;
            assert!(String::from_utf8_lossy(&body).contains("alpha beta"));
            let ev = wait_new_event(&peer, &token, &stack, &HashSet::new()).await;
            drop(held);
            assert_eq!(ev["status"], "200", "{label}: {ev}");
            assert_eq!(ev["cost_micros"], 6 * PRICE, "{label}: {ev}");
            tokio::time::sleep(Duration::from_millis(400)).await;
            let (burned, reserved, settled_burn) =
                position(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            assert_eq!((reserved, settled_burn), (0, 0), "{label}");
            let settled = settle(&peer, &token, &stack.pool_id).await;
            assert_eq!(
                settled["distributable_micros"],
                if expect_paid { 6 * PRICE } else { 0 },
                "{label}: the row says {} micros, the position says burned {burned}: {settled}",
                ev["cost_micros"]
            );
        }
    }
}

// Reservations A-137: a boot that dies under an ephemeral instance id never has its leases released — the next boot carries a new name and the TTL sweep covers quota windows only — so the estimate stays burned and reserved in the depositor's position for good.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 40"]
async fn poc_c7_a137_a_dead_boot_under_a_new_instance_name_never_releases_its_leases_and_the_estimate_stays_pinned_forever()
 {
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate.clone())]).await;
        let dead = app_for_instance(&td.pool, "c7-dead-boot").await;
        let token = admin_token(&td.pool, &dead).await;
        let stack = provision_root(&dead, &token, &mock, &[KNOWN_MODEL], 60_000).await;
        quota_rule(&dead, &token, &stack.key_id, 1_000).await;
        let mut req = chat_body(KNOWN_MODEL);
        req["stream"] = json!(true);
        req["max_tokens"] = json!(100);
        let estimate = tributary_gateway::quota::estimate_tokens(&req);
        let resp = dead
            .clone()
            .oneshot(chat_req(&stack.key_raw, &req))
            .await
            .expect("stream headers");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(lease_counts(&td.pool, &stack.pool_id).await, (1, 1));
        db::release_reservations_for_instance(&td.pool, "c7-new-boot")
            .await
            .expect("new boot quota release");
        tributary_gateway::depositor_mode::release_capacity_for_instance(&td.pool, "c7-new-boot")
            .await
            .expect("new boot capacity release");
        db::sweep_reservation_windows(&td.pool, db::now_ms())
            .await
            .expect("ttl sweep");
        assert_eq!(
            lease_counts(&td.pool, &stack.pool_id).await,
            (1, 1),
            "the dead boot's quota and capacity leases outlive the new boot and the sweep"
        );
        let (burned, reserved, _) = position(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        assert_eq!((burned, reserved), (estimate * PRICE, estimate * PRICE));
        let settled = settle(&dead, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], 0, "{settled}");
        let mut big = chat_body(KNOWN_MODEL);
        big["max_tokens"] = json!(300);
        let (s, denied) = call(&dead, chat_req(&stack.key_raw, &big)).await;
        assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{denied}");
        let deadline = Instant::now() + Duration::from_secs(2);
        while reserved_tokens(&td.pool, &stack.key_id).await != estimate
            && Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, estimate);
        drop(resp);
        gate.notify_waiters();
    }
}

// Ceiling A-138: the forwarded count misses the legacy `functions` array, a top-level `response_schema`, and `file` parts, so an honest supplier that reports the tokens it really processed is cut to 68 and flagged supplier_prompt_overcount.
#[tokio::test]
#[ignore = "fixed at 3a014e8..637f6cf; encoded as doctrine sentence 44"]
async fn poc_c7_a138_forwarded_prompt_omits_legacy_functions_response_schema_and_file_parts_so_an_honest_supplier_is_cut_and_flagged()
 {
    let tokenizer = tributary_recount::TokenizerRegistry::open_default()
        .expect("registry")
        .prepare(KNOWN_MODEL)
        .expect("prepare")
        .expect("word tokenizer");
    let functions = (0..40)
        .map(|index| {
            json!({
                "name": format!("lookup_{index}"),
                "description": repeated_words(10),
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}
            })
        })
        .collect::<Vec<_>>();
    let schema = json!({
        "type": "object",
        "properties": {"city": {"type": "string", "description": repeated_words(400)}},
        "required": ["city"]
    });
    let mut functions_body = chat_body(KNOWN_MODEL);
    functions_body["functions"] = json!(functions);
    let mut schema_body = chat_body(KNOWN_MODEL);
    schema_body["response_schema"] = schema.clone();
    let mut tools_body = chat_body(KNOWN_MODEL);
    tools_body["tools"] = json!([{
        "type": "function",
        "function": {"name": "lookup", "description": repeated_words(400), "parameters": {"type": "object", "properties": {}}}
    }]);
    let mut file_body = chat_body(KNOWN_MODEL);
    file_body["messages"] = json!([{
        "role": "user",
        "content": [
            {"type": "text", "text": "alpha beta gamma delta"},
            {"type": "file", "file": {"filename": "brief.pdf", "file_data": "data:application/pdf;base64,JVBERi0xLjQK"}}
        ]
    }]);
    let functions_tokens = tokenizer.count(&json!(functions).to_string()) as i64;
    let schema_tokens = tokenizer.count(&schema.to_string()) as i64;
    let tools_tokens = tokenizer.count(&tools_body["tools"].to_string()) as i64;
    assert!(functions_tokens > 64 && schema_tokens > 64 && tools_tokens > 64);
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(
                KNOWN_MODEL,
                "alpha beta",
                4 + functions_tokens,
                2,
            )),
            RawAnswer::json(completion_json(
                KNOWN_MODEL,
                "alpha beta",
                4 + schema_tokens,
                2,
            )),
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 5_000, 2)),
            RawAnswer::json(completion_json(
                KNOWN_MODEL,
                "alpha beta",
                4 + tools_tokens,
                2,
            )),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();
        for (label, body, honest, expected) in [
            (
                "legacy functions",
                functions_body.clone(),
                4 + functions_tokens,
                68,
            ),
            (
                "response_schema",
                schema_body.clone(),
                4 + schema_tokens,
                68,
            ),
            ("file part", file_body.clone(), 5_000, 68),
            (
                "control: tools",
                tools_body.clone(),
                4 + tools_tokens,
                4 + tools_tokens,
            ),
        ] {
            let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(s, StatusCode::OK, "{label}");
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(ev["supplier_prompt_tokens"], honest, "{label}: {ev}");
            assert_eq!(
                ev["prompt_tokens"], expected,
                "{label}: honest {honest}, billed {}: {ev}",
                ev["prompt_tokens"]
            );
            assert_eq!(
                has_flag(&ev, "supplier_prompt_overcount"),
                label != "control: tools",
                "{label}: {ev}"
            );
        }
    }
}

// Limits A-139: `n: null` (the default, one choice) and `n: 1.0` read as "not one choice", so a reasoning model's declared reasoning is refused as untrusted and the honest supplier is billed the visible count and flagged.
#[tokio::test]
#[ignore = "fixed at 3a014e8..637f6cf; encoded as doctrine sentence 45"]
async fn poc_c7_a139_a_null_or_float_one_n_disables_declared_reasoning_trust() {
    for td in test_dbs().await {
        let mut declared: Value =
            serde_json::from_slice(&completion_json(KNOWN_MODEL, "alpha beta", 4, 12))
                .expect("json");
        declared["usage"]["completion_tokens_details"] = json!({"reasoning_tokens": 10});
        let mock = spawn_raw(
            (0..3)
                .map(|_| RawAnswer::json(declared.to_string().into_bytes()))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();
        for (label, n, trusted, billed) in [
            ("null", Value::Null, None, 2),
            ("float one", json!(1.0), None, 2),
            ("integer one", json!(1), Some(10), 12),
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            body["n"] = n;
            let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(s, StatusCode::OK, "{label}");
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(
                ev["trusted_reasoning_tokens"].as_i64(),
                trusted,
                "{label}: {ev}"
            );
            assert_eq!(ev["completion_tokens"], billed, "{label}: {ev}");
            assert_eq!(
                has_flag(&ev, "reasoning_declared_untrusted"),
                trusted.is_none(),
                "{label}: {ev}"
            );
        }
    }
}

async fn assert_history_numbers(
    app: &axum::Router,
    pool: &Db,
    token: &str,
    stack: &Stack,
    label: &str,
) {
    quota_rule(app, token, &stack.key_id, 1_000).await;
    let events = usage_events(app, token, &stack.pool_id).await;
    let zero = events
        .iter()
        .find(|event| event["supplier_completion_tokens"] == 102)
        .unwrap_or_else(|| panic!("{label}: zero-declaration row: {events:?}"));
    assert_eq!(zero["cost_micros"], 15_900, "{label}: {zero}");
    assert_eq!(
        zero["completion_tokens"], 100,
        "{label}: 0023 rewrote billed completion to 100 despite stored cost 15,900 ((4+102)*150): {zero}"
    );
    let floor = events
        .iter()
        .find(|event| event["supplier_prompt_tokens"] == 1_200)
        .unwrap_or_else(|| panic!("{label}: floor row: {events:?}"));
    assert_eq!(
        (
            floor["prompt_tokens"].clone(),
            floor["completion_tokens"].clone()
        ),
        (json!(10), json!(2)),
        "{label}: {floor}"
    );
    let (s, summary) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/usage/summary?pool_id={}&days=7", stack.pool_id),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{label}: {summary}");
    assert_eq!(
        summary["totals"]["tokens"], 116,
        "{label}: list says 10+2+4+102, summary says {}: {summary}",
        summary["totals"]["tokens"]
    );
    let member = member_token_for_key(pool, app, &stack.key_id).await;
    let (s, keys) = call(app, api("GET", "/api/v1/me/keys", &member, None)).await;
    assert_eq!(s, StatusCode::OK, "{label}: {keys}");
    let cap = keys
        .as_array()
        .expect("keys")
        .iter()
        .find(|key| key["id"] == json!(stack.key_id))
        .and_then(|key| key["cap"].as_object())
        .expect("cap");
    assert_eq!(
        cap["used_tokens"], 116,
        "{label}: member cap disagrees with the list: {keys}"
    );
}

// History A-140: migration 0023 freezes a legacy zero-declaration row under the NEW rule (gateway count 100) although it was billed 102, so the list, the summary and the member cap disagree with the stored cost.
#[tokio::test]
#[ignore = "fixed at 3a014e8..637f6cf; encoded as doctrine sentence 46"]
async fn poc_c7_a140_migration_0023_rewrites_a_legacy_zero_declaration_row_under_the_new_rule() {
    let insert = |pool: &Db, with_billed: bool| {
        let columns = "id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, cost_micros, latency_ms, status, count_source, tokenizer_id, gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens";
        let billed = if with_billed {
            ", billed_prompt_tokens, billed_completion_tokens"
        } else {
            ""
        };
        let marks = if with_billed { ", ?, ?" } else { "" };
        pool.sql(&format!(
            "INSERT INTO usage_events ({columns}{billed}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 10, '200', ?, ?, ?, ?, ?{marks})"
        ))
    };
    async fn legacy_rows(
        pool: &Db,
        sql: String,
        with_billed: bool,
        key_id: String,
        pool_id: String,
    ) {
        let ts = tributary_common::time::period_start_ms(
            tributary_common::time::Period::Day,
            db::now_ms(),
        ) + 1_000;
        for (id, prompt, completion, cost, gateway_prompt, gateway_completion, declared) in [
            (
                "c7-zero-decl",
                4_i64,
                102_i64,
                15_900_i64,
                4_i64,
                100_i64,
                Some(0_i64),
            ),
            ("c7-floor", 1_200_i64, 2_i64, 1_800_i64, 10_i64, 2_i64, None),
        ] {
            let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(format!("{id}-{}", db::new_id()))
                .bind(ts)
                .bind(&key_id)
                .bind(&pool_id)
                .bind(KNOWN_MODEL)
                .bind(prompt)
                .bind(completion)
                .bind(cost)
                .bind("gateway")
                .bind("m16-word-v1")
                .bind(Some(gateway_prompt))
                .bind(Some(gateway_completion))
                .bind(declared);
            if with_billed {
                q = q.bind(None::<i64>).bind(None::<i64>);
            }
            q.execute(pool.pool()).await.expect("legacy row");
        }
    }

    let dir = tempfile::tempdir().expect("legacy directory");
    let file = dir.path().join("legacy.db");
    std::fs::File::create(&file).expect("legacy database");
    let pool = Db::connect(&format!("sqlite://{}", file.display()))
        .await
        .expect("legacy connect");
    db::MIGRATIONS
        .run_to(19, pool.pool())
        .await
        .expect("migrate to 0019");
    let admin = tributary_control::create_host_admin(&pool, "root@tributary.dev", "hunter2hunter2")
        .await
        .expect("admin");
    let org_id = common::seed_org(&pool).await;
    let pool_id = common::seed_pool(&pool, &org_id, &[KNOWN_MODEL]).await;
    let (raw, key_id) =
        common::seed_key(&pool, Some(&pool_id), "active", None, Some(&admin.id)).await;
    legacy_rows(
        &pool,
        insert(&pool, false),
        false,
        key_id.clone(),
        pool_id.clone(),
    )
    .await;
    db::run_migrations(&pool)
        .await
        .expect("upgrade through 0023");
    let mock = spawn_raw(Vec::new()).await;
    let app = test_app(pool.clone(), &mock).await;
    let token = admin_token(&pool, &app).await;
    assert_history_numbers(
        &app,
        &pool,
        &token,
        &Stack {
            pool_id,
            key_id,
            key_raw: raw,
            depositor_id: String::new(),
        },
        "sqlite",
    )
    .await;

    for td in test_dbs().await.iter().filter(|td| td.name == "postgres") {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        legacy_rows(
            &td.pool,
            insert(&td.pool, true),
            true,
            stack.key_id.clone(),
            stack.pool_id.clone(),
        )
        .await;
        let migration = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../migrations/0023_freeze_legacy_billed_counts.sql"),
        )
        .expect("0023");
        sqlx::query(sqlx::AssertSqlSafe(td.pool.sql(&migration).as_str()))
            .execute(td.pool.pool())
            .await
            .expect("apply 0023");
        assert_history_numbers(&app, &td.pool, &token, &stack, "postgres").await;
    }
}

fn run_gateway_until_exit(
    args: &[&str],
    env: &[(&str, &str)],
) -> (Option<std::process::ExitStatus>, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tributary-gateway"));
    command.args(args);
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn gateway");
    let mut stdout = child.stdout.take().expect("stdout");
    let mut stderr = child.stderr.take().expect("stderr");
    let out = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut bytes);
        bytes
    });
    let err = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stderr, &mut bytes);
        bytes
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait().expect("status") {
            Some(status) => break Some(status),
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.join().expect("stdout reader")),
        String::from_utf8_lossy(&err.join().expect("stderr reader"))
    );
    (status, text)
}

// Clean pins: a valid surrogate pair survives the scanner (M09); a 200-error row carries 502 and spares a request limit (M10); a symlinked asset is re-verified on every fresh load; a missing installed registry refuses to start.
#[tokio::test]
async fn clean_c7_surrogate_pair_failure_status_symlinked_asset_and_missing_registry_hold() {
    let pair = tributary_recount::parse_response_json(r#"{"t":"\ud83d\ude00"}"#).expect("pair");
    assert_eq!(pair["t"], "😀");
    let upper = tributary_recount::parse_response_json(r#"{"t":"\uD83D\uDE00"}"#).expect("upper");
    assert_eq!(upper["t"], "😀");
    let low = tributary_recount::parse_response_json(r#"{"t":"\ude00"}"#).expect("low");
    assert_eq!(low["t"], "\u{fffd}");
    let escaped = tributary_recount::parse_response_json(r#"{"t":"\"\\ud83d","u":"alpha"}"#)
        .expect("escaped");
    assert_eq!(escaped["t"], "\"\\ud83d");
    assert!(tributary_recount::parse_response_json(r#"{"t":"\ud83"#).is_err());

    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(br#"{"error":{"message":"overloaded"}}"#.to_vec()),
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let mut seen = HashSet::new();
        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let failed = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(failed["id"].as_str().expect("id").to_string());
        assert_eq!(failed["status"], "502", "{failed}");
        assert_eq!(
            (
                failed["cost_micros"].clone(),
                failed["recount_flags"].clone()
            ),
            (json!(0), json!([])),
            "{failed}"
        );
        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK, "a failed 200 consumed the request limit");
        let served = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(served["status"], "200", "{served}");
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    std::fs::write(dir.path().join("good.json"), &good).expect("good asset");
    std::fs::write(dir.path().join("corrupt.json"), b"corrupt").expect("corrupt asset");
    let hash = format!("{:x}", Sha256::digest(&good));
    let registry = dir.path().join("tokenizers.toml");
    std::fs::write(
        &registry,
        format!("[[models]]\nmodel_id = \"c7-link\"\ntokenizer_id = \"c7-link-v1\"\nasset_path = \"link.json\"\nasset_sha256 = \"{hash}\"\n"),
    )
    .expect("registry");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("good.json"), dir.path().join("link.json"))
            .expect("symlink");
        let loaded = tributary_recount::TokenizerRegistry::open(&registry).expect("opens");
        let prepared = loaded
            .prepare("c7-link")
            .expect("prepare")
            .expect("registered");
        assert_eq!(prepared.count("alpha beta"), 2);
        std::fs::remove_file(dir.path().join("link.json")).expect("unlink");
        std::os::unix::fs::symlink(
            dir.path().join("corrupt.json"),
            dir.path().join("link.json"),
        )
        .expect("resymlink");
        let swapped = tributary_recount::TokenizerRegistry::open(&registry).expect("opens");
        assert!(
            swapped.prepare("c7-link").is_err(),
            "a swapped symlink passed verification"
        );
        assert_eq!(
            prepared.count("gamma delta"),
            2,
            "an already-loaded tokenizer keeps its verified bytes"
        );
    }

    let db_file = dir.path().join("startup.db");
    std::fs::File::create(&db_file).expect("database");
    let (status, output) = run_gateway_until_exit(
        &["serve"],
        &[
            (
                "TRIBUTARY_DATABASE_URL",
                &format!("sqlite://{}", db_file.display()),
            ),
            ("TRIBUTARY_MASTER_KEY", common::TEST_MASTER_HEX),
            ("TRIBUTARY_BIND", "127.0.0.1:0"),
            (
                "TRIBUTARY_TOKENIZER_REGISTRY",
                dir.path().join("absent.toml").to_str().expect("utf8 path"),
            ),
        ],
    );
    let status = status.expect("serve with a missing registry never exited");
    assert!(
        !status.success(),
        "serve started without its registry: {output}"
    );
    assert!(output.contains("tokenizer registry"), "{output}");

    let pre18_file = dir.path().join("pre18.db");
    std::fs::File::create(&pre18_file).expect("pre18 db");
    let pre18 = Db::connect(&format!("sqlite://{}", pre18_file.display()))
        .await
        .expect("pre18 connect");
    db::MIGRATIONS
        .run_to(17, pre18.pool())
        .await
        .expect("run_to 17");
    let org_id = common::seed_org(&pre18).await;
    let pool_id = common::seed_pool(&pre18, &org_id, &[KNOWN_MODEL]).await;
    let (_raw, key_id) = common::seed_key(&pre18, Some(&pool_id), "active", None, None).await;
    sqlx::query(
        "INSERT INTO usage_events (id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, cost_micros, latency_ms, status)          VALUES ('pre18-row', ?, ?, ?, ?, 11, 7, 2700, 5, '200')",
    )
    .bind(db::now_ms())
    .bind(&key_id)
    .bind(&pool_id)
    .bind(KNOWN_MODEL)
    .execute(pre18.pool())
    .await
    .expect("insert pre18 row");
    db::run_migrations(&pre18).await.expect("upgrade pre18");
    let row = sqlx::query("SELECT count_source, billed_prompt_tokens, billed_completion_tokens FROM usage_events WHERE id = 'pre18-row'")
        .fetch_one(pre18.pool())
        .await
        .expect("read pre18");
    assert_eq!(row.get::<String, _>("count_source"), "supplier");
    assert_eq!(row.get::<Option<i64>, _>("billed_prompt_tokens"), Some(11));
    assert_eq!(
        row.get::<Option<i64>, _>("billed_completion_tokens"),
        Some(7)
    );
}

// Observations, not findings: the per-image allowance scales with junk parts; the never-free bill is the content-only floor; fractional choice indexes merge into choice 0; an unregistered model's prompt count is the supplier's word; a 1 MB tools array costs CPU in the metering task.
#[tokio::test]
async fn obs_c7_image_allowance_content_floor_fractional_indexes_supplier_word_and_tools_cpu() {
    for td in test_dbs().await {
        let mut images = chat_body(KNOWN_MODEL);
        images["messages"] = json!([{
            "role": "user",
            "content": (0..10)
                .map(|_| json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}))
                .chain([json!({"type": "text", "text": "alpha beta gamma delta"})])
                .collect::<Vec<_>>()
        }]);
        let mut tools = chat_body(UNKNOWN_MODEL);
        tools["tools"] = json!((0..2_000)
            .map(|index| json!({"type": "function", "function": {"name": format!("f{index}"), "description": "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua"}}))
            .collect::<Vec<_>>());
        let mut fractional = String::new();
        for (index, name, arguments) in [(0.5, "alpha", "beta"), (1.5, "gamma", "delta")] {
            fractional.push_str(&format!(
                "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":{index},\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"c\",\"type\":\"function\",\"function\":{{\"name\":\"{name}\",\"arguments\":\"{arguments}\"}}}}]}}}}]}}\n\n"
            ));
        }
        fractional.push_str(&format!("{}data: [DONE]\n\n", raw_usage_chunk(4, 4)));
        let huge_prompt = "a".repeat(25_000);
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(
                KNOWN_MODEL,
                "alpha beta",
                4 + 64 + 40_960,
                2,
            )),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 0, 0)),
            RawAnswer::sse(fractional.into_bytes()),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 1, 1)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, UNKNOWN_MODEL],
            1_000_000_000_000,
        )
        .await;
        let mut seen = HashSet::new();
        let mut supplier_word = chat_body(UNKNOWN_MODEL);
        supplier_word["messages"] = json!([{"role": "user", "content": huge_prompt}]);
        for (label, body, prompt, completion, flags) in [
            ("ten junk images", images, 4 + 64 + 40_960, 2, json!([])),
            (
                "tools with zero usage",
                tools,
                6,
                3,
                json!(["supplier_usage_missing"]),
            ),
            (
                "fractional choice indexes",
                stream_body(),
                4,
                2,
                json!(["supplier_completion_mismatch"]),
            ),
            ("supplier word 1/1", supplier_word, 1, 1, json!([])),
        ] {
            let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(s, StatusCode::OK, "{label}");
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(
                (
                    ev["prompt_tokens"].clone(),
                    ev["completion_tokens"].clone(),
                    ev["recount_flags"].clone()
                ),
                (json!(prompt), json!(completion), flags),
                "{label}: {ev}"
            );
        }
    }
    let qwen = tributary_recount::TokenizerRegistry::open_default()
        .expect("registry")
        .prepare("Qwen/Qwen2.5-7B-Instruct")
        .expect("prepare")
        .expect("qwen tokenizer");
    let mut megabyte = chat_body(KNOWN_MODEL);
    megabyte["tools"] = json!((0..6_000)
        .map(|index| json!({"type": "function", "function": {"name": format!("f{index}"), "description": "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua"}}))
        .collect::<Vec<_>>());
    let started = Instant::now();
    let tokens = tributary_recount::try_count_forwarded_prompt(&qwen, &megabyte).expect("count");
    eprintln!(
        "c7 qwen tokenizer on a {} KB tools array: {} tokens in {} ms",
        megabyte["tools"].to_string().len() / 1024,
        tokens,
        started.elapsed().as_millis()
    );
}

fn stream_body() -> Value {
    let mut body = chat_body(KNOWN_MODEL);
    body["stream"] = json!(true);
    body
}

// Reservations A-142: on a normal completed stream, drop(tx) lets hyper drop CleanupStream before the metering task settles, stealing ReservationGuard and releasing capacity so burned_micros and settle payout are zero.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 38"]
async fn poc_c7_a142_completed_stream_drops_cleanup_stream_before_settle_so_depositor_is_paid_zero()
{
    for td in test_dbs().await {
        let answer_text = repeated_words(2_000);
        let stream = format!(
            "{}{}data: [DONE]\n\n",
            raw_content_chunk(&answer_text),
            raw_usage_chunk(4, 2_000)
        );
        let mock = spawn_raw(vec![RawAnswer::sse(stream.into_bytes())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut req = chat_body(KNOWN_MODEL);
        req["stream"] = json!(true);
        let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &req)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&raw).contains("alpha"));
        let ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(ev["status"], "200", "{ev}");
        assert_eq!(ev["completion_tokens"], 2_000, "{ev}");
        assert_eq!(ev["cost_micros"], 2_004 * PRICE, "{ev}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (burned, reserved, settled_burn) =
            position(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        assert_eq!((burned, reserved, settled_burn), (0, 0, 0));
        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], 0, "{settled}");
    }
}

// Settle A-143: burned_micros mixes metered burn and in-flight reserved_micros under one contributed_micros clamp, so a concurrent reservation clips a settling request's burn and permanently erases honest depositor earnings when it releases.
#[tokio::test]
#[ignore = "fixed at 3a5c0aa..fa10c75; encoded as doctrine sentence 39"]
async fn poc_c7_a143_concurrent_reservation_clamp_erases_metered_burn_and_underpays_settle() {
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![
            RawAnswer::stalled_sse(gate.clone()),
            RawAnswer::json(completion_json(KNOWN_MODEL, &repeated_words(500), 4, 500)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 100_000).await;

        let mut stalled = chat_body(KNOWN_MODEL);
        stalled["stream"] = json!(true);
        stalled["max_tokens"] = json!(250);
        let resp = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stalled))
            .await
            .expect("stalled stream");
        assert_eq!(resp.status(), StatusCode::OK);

        let parts_req = json!({
            "model": KNOWN_MODEL,
            "max_tokens": 1,
            "messages": [{"role": "user", "content": [{"type": "text", "text": "alpha beta gamma delta"}]}]
        });
        let (s, _) = call(&app, chat_req(&stack.key_raw, &parts_req)).await;
        assert_eq!(s, StatusCode::OK);
        let ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(ev["cost_micros"], 504 * PRICE, "{ev}");
        tokio::time::sleep(Duration::from_millis(200)).await;

        drop(resp);
        gate.notify_waiters();
        tokio::time::sleep(Duration::from_millis(300)).await;

        let (burned, reserved, _) = position(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        assert_eq!(reserved, 0);
        assert!(
            burned < 504 * PRICE,
            "expected concurrent clamp to erase honest burn below {}: burned={burned}",
            504 * PRICE
        );
        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], burned, "{settled}");
        assert!(settled["distributable_micros"].as_i64().unwrap() < 504 * PRICE);
    }
}
