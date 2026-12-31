mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashSet, VecDeque};
use std::future::IntoFuture;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};

const KNOWN_MODEL: &str = "m16-word";
const UNKNOWN_MODEL: &str = "m16-unregistered";
const PRICE: i64 = 150;
const DONE: &str = "data: [DONE]\n\n";

#[derive(Clone)]
struct RawAnswer {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    abort_immediately: bool,
    stall: Option<Arc<Notify>>,
    chunks: Vec<Vec<u8>>,
}

impl RawAnswer {
    fn json(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "application/json",
            body,
            abort_immediately: false,
            stall: None,
            chunks: Vec::new(),
        }
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body,
            abort_immediately: false,
            stall: None,
            chunks: Vec::new(),
        }
    }

    fn aborted_sse() -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort_immediately: true,
            stall: None,
            chunks: Vec::new(),
        }
    }

    fn stalled_sse(gate: Arc<Notify>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort_immediately: false,
            stall: Some(gate),
            chunks: Vec::new(),
        }
    }

    fn chunked_sse(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort_immediately: false,
            stall: None,
            chunks,
        }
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
                    .unwrap_or_else(|| RawAnswer {
                        status: StatusCode::INTERNAL_SERVER_ERROR,
                        content_type: "application/json",
                        body: b"{}".to_vec(),
                        abort_immediately: false,
                        stall: None,
                        chunks: Vec::new(),
                    });
                let body = if answer.abort_immediately {
                    Body::from_stream(futures_util::stream::unfold(0_u8, |step| async move {
                        match step {
                            0 => Some((
                                Ok::<Bytes, std::io::Error>(Bytes::from_static(
                                    b": keep-alive\n\n",
                                )),
                                1,
                            )),
                            1 => {
                                tokio::time::sleep(Duration::from_millis(50)).await;
                                Some((
                                    Err(std::io::Error::new(
                                        std::io::ErrorKind::ConnectionAborted,
                                        "upstream aborted stream",
                                    )),
                                    2,
                                ))
                            }
                            _ => None,
                        }
                    }))
                } else if let Some(gate) = answer.stall {
                    Body::from_stream(futures_util::stream::unfold(
                        Some(gate),
                        |gate| async move {
                            let gate = gate?;
                            gate.notified().await;
                            None::<(Result<Bytes, std::io::Error>, Option<Arc<Notify>>)>
                        },
                    ))
                } else if !answer.chunks.is_empty() {
                    let q = VecDeque::from(answer.chunks);
                    Body::from_stream(futures_util::stream::unfold(q, |mut q| async move {
                        let next = q.pop_front()?;
                        tokio::time::sleep(Duration::from_millis(25)).await;
                        Some((Ok::<Bytes, std::io::Error>(Bytes::from(next)), q))
                    }))
                } else {
                    Body::from(answer.body)
                };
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

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("oneshot");
    let status = res.status();
    let bytes = res
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes()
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
            Some(&json!({"name": "C6", "slug": format!("c6-{}", db::new_id())})),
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
                "name": "C6 Root",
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
    let email = format!("c6-{}@trib.test", db::new_id());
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

async fn burned_micros(app: &axum::Router, token: &str, stack: &Stack) -> i64 {
    let (s, body) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/pools/{}/bucket-positions", stack.pool_id),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "positions: {body}");
    body.as_array()
        .expect("positions")
        .iter()
        .filter(|p| p["depositor_id"].as_str() == Some(stack.depositor_id.as_str()))
        .map(|p| p["burned_micros"].as_i64().unwrap_or(0))
        .sum()
}

fn completion_json(model: &str, content: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-c6",
        "object": "chat.completion",
        "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

// A R17 A-115: prompt over-reporting up to 1,000,000,000 tokens is unflagged and billed in full on a registered model.
#[ignore = "fixed at ab859af..9a591e2; encoded as doctrine sentence 27"]
#[tokio::test]
async fn poc_c6_a115_prompt_over_reporting_up_to_one_billion_is_unflagged_and_billed_in_full() {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(completion_json(
            KNOWN_MODEL,
            "alpha beta",
            1_000_000_000,
            2,
        ))])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 200_000_000_000).await;
        let (status, answer) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["count_source"], "gateway", "{event}");
        assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
        assert_eq!(event["prompt_tokens"], 1_000_000_000, "{event}");
        assert_eq!(event["recount_flags"], json!([]), "{event}");
        let expected_cost = (1_000_000_000 + 2) * PRICE;
        assert_eq!(event["cost_micros"], expected_cost, "{event}");
        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(settled["distributable_micros"], expected_cost, "{settled}");
    }
}

// A R18/R23 A-116: absurd max_tokens or max_completion_tokens overflows quota::estimate_tokens, panicking in debug and wrapping negative in release.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 36"]
#[tokio::test]
async fn poc_c6_a116_absurd_max_tokens_overflows_estimate_tokens_and_panics_the_handler() {
    let mut max_tok = chat_body(KNOWN_MODEL);
    max_tok["max_tokens"] = json!(i64::MAX);
    assert!(
        std::panic::catch_unwind(|| tributary_gateway::quota::estimate_tokens(&max_tok)).is_err()
    );
    let mut max_comp = chat_body(KNOWN_MODEL);
    max_comp["max_completion_tokens"] = json!(i64::MAX);
    assert!(
        std::panic::catch_unwind(|| tributary_gateway::quota::estimate_tokens(&max_comp)).is_err()
    );
    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().expect("addr")
        );
        tokio::spawn(axum::serve(listener, app.clone()).into_future());
        let outcome = reqwest::Client::new()
            .post(&url)
            .bearer_auth(&stack.key_raw)
            .json(&max_tok)
            .send()
            .await;
        assert!(
            outcome.is_err() || outcome.as_ref().unwrap().status() != StatusCode::BAD_REQUEST,
            "handler crashed instead of returning 400: {outcome:?}"
        );
        assert_eq!(mock.captured_count(), 0);
    }
}

// A R23 A-117: a stalled stream after client disconnect pins both reservations so settle pays the unserved estimate, and runtime shutdown drops the guard's cleanup task.
#[ignore = "fixed at 2573ee8..b165431; encoded as doctrine sentence 30"]
#[tokio::test]
async fn poc_c6_a117_stalled_stream_after_client_disconnect_pins_reservations_and_shutdown_leaks_guard()
 {
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate.clone())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let mut req_body = chat_body(KNOWN_MODEL);
        req_body["stream"] = json!(true);
        req_body["max_tokens"] = json!(1_000);
        let estimate = tributary_gateway::quota::estimate_tokens(&req_body);
        let resp = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &req_body))
            .await
            .expect("stream headers");
        assert_eq!(resp.status(), StatusCode::OK);
        drop(resp);
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, estimate);
        assert_eq!(burned_micros(&app, &token, &stack).await, estimate * PRICE);
        assert!(usage_events(&app, &token, &stack.pool_id).await.is_empty());
        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            settled["distributable_micros"],
            estimate * PRICE,
            "{settled}"
        );
        gate.notify_waiters();
    }

    let dir = tempfile::tempdir().expect("shutdown db dir");
    let file = dir.path().join("shutdown.db");
    std::fs::File::create(&file).expect("sqlite file");
    let url = format!("sqlite://{}", file.display());
    let (key_id, pool_id, depositor_id, estimate) = tokio::task::spawn_blocking({
        let url = url.clone();
        move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("inner rt");
            let result = rt.block_on(async {
                let pool = Db::connect(&url).await.expect("connect");
                db::run_migrations(&pool).await.expect("migrate");
                let gate = Arc::new(Notify::new());
                let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate)]).await;
                let app = test_app(pool.clone(), &mock).await;
                let token = admin_token(&pool, &app).await;
                let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
                quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
                let mut req_body = chat_body(KNOWN_MODEL);
                req_body["stream"] = json!(true);
                req_body["max_tokens"] = json!(1_000);
                let estimate = tributary_gateway::quota::estimate_tokens(&req_body);
                let resp = app
                    .clone()
                    .oneshot(chat_req(&stack.key_raw, &req_body))
                    .await
                    .expect("stream headers");
                assert_eq!(resp.status(), StatusCode::OK);
                assert_eq!(reserved_tokens(&pool, &stack.key_id).await, estimate);
                (stack.key_id, stack.pool_id, stack.depositor_id, estimate)
            });
            rt.shutdown_timeout(Duration::from_millis(50));
            result
        }
    })
    .await
    .expect("blocking shutdown");
    let pool = Db::connect(&url).await.expect("reopen");
    assert_eq!(reserved_tokens(&pool, &key_id).await, estimate);
    let sql = pool.sql(
        "SELECT CAST(COALESCE(SUM(burned_micros), 0) AS BIGINT) AS b \
         FROM depositor_bucket_positions WHERE pool_id = ? AND depositor_id = ?",
    );
    let burned: i64 = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&pool_id)
        .bind(&depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("burned")
        .get("b");
    assert_eq!(burned, estimate * PRICE);
}

// A R19 A-118: on an unregistered model a refused count (flagged) or omitted/zero usage (unflagged) bills the higher reserve estimate and pays the liar, while valid prompt > estimate zeroes completion.
#[ignore = "fixed at ab859af..9a591e2; encoded as doctrine sentence 29"]
#[tokio::test]
async fn poc_c6_a118_refused_supplier_count_bills_higher_reserve_estimate_and_pays_the_liar() {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 4, -1)),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 0, 0)),
            RawAnswer::json(completion_json(UNKNOWN_MODEL, "alpha beta", 500, -1)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL], 10_000_000).await;
        let mut body = chat_body(UNKNOWN_MODEL);
        body["max_tokens"] = json!(4_096);
        let estimate = tributary_gateway::quota::estimate_tokens(&body);
        assert_eq!(estimate, 4_102);

        let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(s, StatusCode::OK);
        let honest = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        let mut seen = HashSet::from([honest["id"].as_str().expect("id").to_string()]);
        assert_eq!(honest["cost_micros"], 6 * PRICE, "{honest}");

        let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(s, StatusCode::OK);
        let lied = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(lied["id"].as_str().expect("id").to_string());
        assert_eq!(lied["cost_micros"], estimate * PRICE, "{lied}");
        assert!(
            lied["cost_micros"].as_i64().unwrap() > honest["cost_micros"].as_i64().unwrap() * 600
        );

        let (s, _) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(s, StatusCode::OK);
        let zeroed = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(zeroed["id"].as_str().expect("id").to_string());
        assert_eq!(zeroed["recount_flags"], json!([]), "{zeroed}");
        assert_eq!(zeroed["cost_micros"], estimate * PRICE, "{zeroed}");

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let negative_billed = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(negative_billed["prompt_tokens"], 500, "{negative_billed}");
        assert_eq!(
            negative_billed["completion_tokens"], -238,
            "signed saturating_sub stores negative billed_completion_tokens: {negative_billed}"
        );
        assert_eq!(
            negative_billed["cost_micros"],
            500 * PRICE,
            "{negative_billed}"
        );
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
        assert_eq!(
            summary["totals"]["tokens"],
            6 + estimate + estimate + 262,
            "negative billed_completion_tokens offsets prompt tokens in window totals while cost prices 500: {summary}"
        );

        let settled = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            settled["distributable_micros"],
            (6 + estimate + estimate + 500) * PRICE,
            "{settled}"
        );
    }
}

// A R18 A-119: max_completion_tokens: null shadows max_tokens to 4,096, conflicting limits use the larger, and unlimited non-reasoning models still trust 4,096.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 28"]
#[tokio::test]
async fn poc_c6_a119_null_max_completion_tokens_shadows_max_tokens_and_limit_edge_shapes() {
    for td in test_dbs().await {
        let mk = |completion: i64, reasoning: i64| {
            json!({
                "id": "chatcmpl-c6-r18",
                "object": "chat.completion",
                "model": KNOWN_MODEL,
                "choices": [{"index": 0, "message": {"role": "assistant", "content": "alpha beta"}, "finish_reason": "stop"}],
                "usage": {
                    "prompt_tokens": 4,
                    "completion_tokens": completion,
                    "completion_tokens_details": {"reasoning_tokens": reasoning}
                }
            })
            .to_string()
            .into_bytes()
        };
        let mock = spawn_raw(vec![
            RawAnswer::json(mk(4_098, 4_096)),
            RawAnswer::json(mk(500, 498)),
            RawAnswer::json(mk(4_098, 4_096)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();

        let mut null_shadow = chat_body(KNOWN_MODEL);
        null_shadow["max_completion_tokens"] = Value::Null;
        null_shadow["max_tokens"] = json!(10);
        assert_eq!(tributary_gateway::quota::estimate_tokens(&null_shadow), 262);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &null_shadow)).await;
        assert_eq!(s, StatusCode::OK);
        let ev1 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev1["id"].as_str().expect("id").to_string());
        assert_eq!(ev1["trusted_reasoning_tokens"], 4_096, "{ev1}");
        assert_eq!(ev1["recount_flags"], json!(["reasoning_declared"]), "{ev1}");

        let mut conflict = chat_body(KNOWN_MODEL);
        conflict["max_tokens"] = json!(10);
        conflict["max_completion_tokens"] = json!(500);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &conflict)).await;
        assert_eq!(s, StatusCode::OK);
        let ev2 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev2["id"].as_str().expect("id").to_string());
        assert_eq!(ev2["trusted_reasoning_tokens"], 498, "{ev2}");
        assert_eq!(ev2["recount_flags"], json!(["reasoning_declared"]), "{ev2}");

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev3 = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(ev3["trusted_reasoning_tokens"], 4_096, "{ev3}");
        assert_eq!(ev3["recount_flags"], json!(["reasoning_declared"]), "{ev3}");
        assert_eq!(ev3["cost_micros"], (4 + 4_098) * PRICE, "{ev3}");
    }
}

// A R18 A-126: visible tokens exceeding max_tokens with any declared reasoning (even 0) makes signed saturating_sub negative, panicking clamp(0, -n) after bytes are sent and making the served request completely free.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 36"]
#[tokio::test]
async fn poc_c6_a126_visible_above_max_tokens_with_declared_reasoning_panics_and_makes_request_free()
 {
    for td in test_dbs().await {
        let zero_reasoning = json!({
            "id": "chatcmpl-c6-free",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "alpha beta gamma delta"}, "finish_reason": "stop"}],
            "usage": {
                "prompt_tokens": 4,
                "completion_tokens": 4,
                "completion_tokens_details": {"reasoning_tokens": 0}
            }
        })
        .to_string()
        .into_bytes();
        let two_choices = json!({
            "id": "chatcmpl-c6-free-n2",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [
                {"index": 0, "message": {"role": "assistant", "content": "a b c d e f"}, "finish_reason": "stop"},
                {"index": 1, "message": {"role": "assistant", "content": "g h i j k l"}, "finish_reason": "stop"}
            ],
            "usage": {
                "prompt_tokens": 4,
                "completion_tokens": 16,
                "completion_tokens_details": {"reasoning_tokens": 4}
            }
        })
        .to_string()
        .into_bytes();
        let mock = spawn_raw(vec![
            RawAnswer::json(zero_reasoning),
            RawAnswer::json(two_choices),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;

        let mut single = chat_body(KNOWN_MODEL);
        single["max_tokens"] = json!(1);
        let (s, resp) = call(&app, chat_req(&stack.key_raw, &single)).await;
        assert_eq!(s, StatusCode::OK, "{resp}");
        assert_eq!(
            resp["choices"][0]["message"]["content"],
            "alpha beta gamma delta"
        );

        let mut multi_n = chat_body(KNOWN_MODEL);
        multi_n["n"] = json!(2);
        multi_n["max_tokens"] = json!(10);
        let (s, resp) = call(&app, chat_req(&stack.key_raw, &multi_n)).await;
        assert_eq!(s, StatusCode::OK, "{resp}");
        assert_eq!(resp["choices"][1]["message"]["content"], "g h i j k l");

        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(usage_events(&app, &token, &stack.pool_id).await.is_empty());
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, 0);
        assert_eq!(burned_micros(&app, &token, &stack).await, 0);
    }
}

// A R18 A-127: reasoning_tokens: 0 flips billing to supplier-wins (+2%) and flags honest traffic, and tolerance lets declared reasoning exceed max_tokens and 4,096 unflagged.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 28"]
#[tokio::test]
async fn poc_c6_a127_zero_reasoning_grants_two_percent_inflation_and_tolerance_exceeds_r18_cap() {
    for td in test_dbs().await {
        let mk = |words: usize, completion: i64, reasoning: i64| {
            let text = vec!["alpha"; words].join(" ");
            json!({
                "id": "chatcmpl-c6-tol",
                "object": "chat.completion",
                "model": KNOWN_MODEL,
                "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
                "usage": {
                    "prompt_tokens": 4,
                    "completion_tokens": completion,
                    "completion_tokens_details": {"reasoning_tokens": reasoning}
                }
            })
            .to_string()
            .into_bytes()
        };
        let mock = spawn_raw(vec![
            RawAnswer::json(mk(100, 102, 0)),
            RawAnswer::json(mk(50, 102, 50)),
            RawAnswer::json(mk(2, 4_179, 4_096)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev1 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev1["id"].as_str().expect("id").to_string());
        assert_eq!(ev1["gateway_completion_tokens"], 100, "{ev1}");
        assert_eq!(ev1["completion_tokens"], 102, "{ev1}");
        assert_eq!(ev1["recount_flags"], json!(["reasoning_declared"]), "{ev1}");

        let mut capped = chat_body(KNOWN_MODEL);
        capped["max_tokens"] = json!(100);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &capped)).await;
        assert_eq!(s, StatusCode::OK);
        let ev2 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev2["id"].as_str().expect("id").to_string());
        assert_eq!(ev2["completion_tokens"], 102, "{ev2}");
        assert_eq!(ev2["recount_flags"], json!(["reasoning_declared"]), "{ev2}");

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev3 = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(ev3["completion_tokens"], 4_179, "{ev3}");
        assert_eq!(ev3["recount_flags"], json!(["reasoning_declared"]), "{ev3}");
    }
}

// A R18/R19 A-128: declared_reasoning is unchecked against MAX_SUPPLIER_COUNT, so max_tokens: i64::MAX - 10 stores near-i64::MAX billed tokens and poisons Postgres usage/summary with 500.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 36"]
#[tokio::test]
async fn poc_c6_a128_unchecked_declared_reasoning_exceeds_one_billion_and_poisons_summary() {
    for td in test_dbs().await {
        let huge_reasoning = i64::MAX - 10;
        let huge_answer = json!({
            "id": "chatcmpl-c6-huge",
            "object": "chat.completion",
            "model": KNOWN_MODEL,
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "alpha beta"}, "finish_reason": "stop"}],
            "usage": {
                "prompt_tokens": 4,
                "completion_tokens": 2,
                "completion_tokens_details": {"reasoning_tokens": huge_reasoning}
            }
        })
        .to_string()
        .into_bytes();
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::json(huge_answer),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let (s, org) = call(
            &app,
            api(
                "POST",
                "/api/v1/orgs",
                &token,
                Some(&json!({"name": "C6 Org", "slug": format!("c6org-{}", db::new_id())})),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{org}");
        let org_id = org["id"].as_str().expect("org id").to_string();
        let (s, pool) = call(
            &app,
            api(
                "POST",
                "/api/v1/pools",
                &token,
                Some(&json!({
                    "org_id": org_id,
                    "name": "C6 Org Pool",
                    "kind": "org",
                    "model_allowlist": [KNOWN_MODEL],
                })),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{pool}");
        let pool_id = pool["id"].as_str().expect("pool id").to_string();
        let (s, pk) = call(
            &app,
            api(
                "POST",
                &format!("/api/v1/pools/{pool_id}/provider-keys"),
                &token,
                Some(&json!({
                    "provider": "openai",
                    "key": TEST_UPSTREAM_KEY,
                    "base_url": mock.base_url,
                })),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{pk}");
        let (s, member) = call(
            &app,
            api(
                "POST",
                "/api/v1/members",
                &token,
                Some(&json!({
                    "org_id": org_id,
                    "email": format!("c6org-{}@trib.test", db::new_id()),
                    "password": "hunter2hunter2"
                })),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{member}");
        let (s, key) = call(
            &app,
            api(
                "POST",
                &format!("/api/v1/pools/{pool_id}/keys"),
                &token,
                Some(&json!({"user_id": member["id"]})),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{key}");
        let stack = Stack {
            pool_id,
            key_id: key["id"].as_str().expect("key id").to_string(),
            key_raw: key["raw"].as_str().expect("raw key").to_string(),
            depositor_id: String::new(),
        };

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let first = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        let seen = HashSet::from([first["id"].as_str().expect("id").to_string()]);

        let mut huge_req = chat_body(KNOWN_MODEL);
        huge_req["max_tokens"] = json!(i64::MAX - 8);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &huge_req)).await;
        assert_eq!(s, StatusCode::OK);
        let second = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(
            second["trusted_reasoning_tokens"], huge_reasoning,
            "{second}"
        );
        assert_eq!(second["completion_tokens"], i64::MAX - 8, "{second}");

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
        if td.name == "postgres" {
            assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR, "postgres: {summary}");
        } else {
            assert!(
                s == StatusCode::INTERNAL_SERVER_ERROR
                    || summary["totals"]["tokens"] == json!(i64::MAX),
                "sqlite: {s} {summary}"
            );
        }
    }
}

// A R20 A-120: upstream 500 errors consume limit_requests quota and flag supplier_prompt_undercount, while HTTP 200 error bodies, empty choices, and aborted streams bill as success.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 32"]
#[tokio::test]
async fn poc_c6_a120_http_200_error_empty_choices_and_aborted_stream_bill_as_success() {
    for td in test_dbs().await {
        let err_body = br#"{"error":{"message":"overloaded","type":"server_error"}}"#.to_vec();
        let empty_choices = br#"{"id":"c6-empty","model":"m16-word","choices":[]}"#.to_vec();
        let mut upstream_500 = RawAnswer::json(err_body.clone());
        upstream_500.status = StatusCode::INTERNAL_SERVER_ERROR;
        let mock = spawn_raw(vec![
            upstream_500,
            RawAnswer::json(err_body.clone()),
            RawAnswer::json(err_body),
            RawAnswer::json(empty_choices.clone()),
            RawAnswer::json(empty_choices),
            RawAnswer::aborted_sse(),
            RawAnswer::aborted_sse(),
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
                    "period": "minute",
                    "limit_requests": 1,
                })),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
        let err_ev = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(
            err_ev["recount_flags"],
            json!(["supplier_prompt_undercount"]),
            "{err_ev}"
        );
        let (s, denied) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(
            s,
            StatusCode::TOO_MANY_REQUESTS,
            "upstream 500 exhausted request quota: {denied}"
        );

        let stack2 = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, UNKNOWN_MODEL],
            10_000_000,
        )
        .await;
        let est = tributary_gateway::quota::estimate_tokens(&chat_body(UNKNOWN_MODEL));
        let mut seen = HashSet::new();
        for (label, model, stream, expected_cost) in [
            ("200 error known", KNOWN_MODEL, false, 4 * PRICE),
            ("200 error unknown", UNKNOWN_MODEL, false, est * PRICE),
            ("200 empty choices known", KNOWN_MODEL, false, 4 * PRICE),
            (
                "200 empty choices unknown",
                UNKNOWN_MODEL,
                false,
                est * PRICE,
            ),
            ("aborted stream known", KNOWN_MODEL, true, 4 * PRICE),
            ("aborted stream unknown", UNKNOWN_MODEL, true, est * PRICE),
        ] {
            let mut body = chat_body(model);
            if stream {
                body["stream"] = json!(true);
            }
            let (s, _) = call_bytes(&app, chat_req(&stack2.key_raw, &body)).await;
            assert_eq!(s, StatusCode::OK, "{label}");
            let ev = wait_new_event(&app, &token, &stack2, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(ev["cost_micros"], expected_cost, "{label}: {ev}");
        }
    }
}

// A R22 A-121: extractor and SSE parser drop object tool args, output_text/nested parts, reasoning, audio data, SSE BOM, bare CR, and overwrite streamed tool names.
#[ignore = "fixed at 3e3d2e7..69a6fb5; encoded as doctrine sentence 35"]
#[tokio::test]
async fn poc_c6_a121_extractor_and_sse_drop_readable_fields_bom_bare_cr_and_overwrite_tool_name() {
    for td in test_dbs().await {
        let mk_msg = |msg: Value| {
            json!({
                "id": "c6-r22", "object": "chat.completion", "model": KNOWN_MODEL,
                "choices": [{"index": 0, "message": msg, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 4, "completion_tokens": 4}
            })
            .to_string()
            .into_bytes()
        };
        let obj_args = mk_msg(json!({
            "role": "assistant", "content": null,
            "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "alpha", "arguments": {"beta": "gamma delta"}}}]
        }));
        let output_text = mk_msg(json!({
            "role": "assistant",
            "content": [{"type": "output_text", "text": "alpha beta gamma delta"}]
        }));
        let nested_part = mk_msg(json!({
            "role": "assistant",
            "content": [{"type": "text", "text": {"value": "alpha beta gamma delta"}}]
        }));
        let reasoning_field = mk_msg(json!({
            "role": "assistant", "content": null, "reasoning": "alpha beta gamma delta"
        }));
        let audio_data = mk_msg(json!({
            "role": "assistant", "content": null,
            "audio": {"id": "a1", "data": "YWxwaGEgYmV0YSBnYW1tYSBkZWx0YQ==", "expires_at": 1}
        }));
        let wiped_name_sse = format!(
            "data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"name\":\"alpha beta gamma\",\"arguments\":\"\"}}}}]}}}}]}}\n\n\
             data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"name\":\"\",\"arguments\":\"delta\"}}}}]}}}}]}}\n\n\
             data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\n\n{DONE}"
        )
        .into_bytes();
        let mut bom_sse = vec![0xEF, 0xBB, 0xBF];
        bom_sse.extend_from_slice(
            format!(
                "data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}]}}\n\n\
                 data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\n\n{DONE}"
            )
            .as_bytes(),
        );
        let bare_cr_sse = format!(
            "data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}]}}\r\r\
             data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\r\rdata: [DONE]\r\r"
        )
        .into_bytes();
        let mut bom_json = vec![0xEF, 0xBB, 0xBF];
        bom_json.extend_from_slice(&completion_json(
            KNOWN_MODEL,
            "alpha beta gamma delta",
            4,
            4,
        ));
        let mut plain_ct_sse = RawAnswer::sse(
            format!(
                "data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}]}}\n\n\
                 data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\n\n{DONE}"
            )
            .into_bytes(),
        );
        plain_ct_sse.content_type = "text/plain";
        let lone_surrogate_json = format!(
            "{{\"id\":\"c6-ls\",\"object\":\"chat.completion\",\"model\":\"{KNOWN_MODEL}\",\
              \"choices\":[{{\"index\":0,\"message\":{{\"role\":\"assistant\",\"content\":\"alpha beta gamma delta \\ud83d\"}},\"finish_reason\":\"stop\"}}],\
              \"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}"
        )
        .into_bytes();
        let float_choice_sse = format!(
            "data: {{\"id\":\"c6-fc\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0.0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"name\":\"alpha\",\"arguments\":\"beta\"}}}}]}}}}]}}\n\n\
             data: {{\"id\":\"c6-fc\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":1.0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"name\":\"gamma\",\"arguments\":\"delta\"}}}}]}}}}]}}\n\n\
             data: {{\"id\":\"c6-fc\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\n\n{DONE}"
        )
        .into_bytes();
        let mock = spawn_raw(vec![
            RawAnswer::json(obj_args),
            RawAnswer::json(output_text),
            RawAnswer::json(nested_part),
            RawAnswer::json(reasoning_field),
            RawAnswer::json(audio_data),
            RawAnswer::sse(wiped_name_sse),
            RawAnswer::sse(bom_sse),
            RawAnswer::sse(bare_cr_sse),
            RawAnswer::json(bom_json),
            plain_ct_sse,
            RawAnswer::json(lone_surrogate_json),
            RawAnswer::sse(float_choice_sse),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let mut seen = HashSet::new();
        for (label, stream, expected) in [
            ("object tool args", false, 1),
            ("output_text part", false, 0),
            ("nested text part", false, 0),
            ("reasoning field", false, 0),
            ("audio data without transcript", false, 0),
            ("streamed tool name wiped by empty name", true, 1),
            ("SSE leading UTF-8 BOM", true, 0),
            ("SSE bare CR line endings", true, 0),
            ("buffered JSON leading UTF-8 BOM", false, 0),
            ("SSE served as text/plain", true, 0),
            ("lone UTF-16 surrogate in multi-word JSON", false, 0),
            ("float choice.index tool_call collision", true, 2),
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            if stream {
                body["stream"] = json!(true);
            }
            let (s, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(s, StatusCode::OK, "{label}");
            assert!(!raw.is_empty(), "{label}");
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(ev["gateway_completion_tokens"], expected, "{label}: {ev}");
        }
    }
}

// D R21 A-122: verify-tokenizer-assets.sh passes a corrupt asset under valid quoted TOML keys, rejects valid TOML forms, tokenizers.image.toml is unchecked against tokenizers.toml, and Dockerfile omits ENV TRIBUTARY_TOKENIZER_REGISTRY.
#[ignore = "fixed at 3e3d2e7..69a6fb5; encoded as doctrine sentence 33"]
#[test]
fn poc_c6_a122_verifier_awk_bypass_valid_toml_rejects_and_image_registry_drift() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("deploy/verify-tokenizer-assets.sh");
    let dir = tempfile::tempdir().expect("tempdir");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good");
    std::fs::write(dir.path().join("good.json"), &good).expect("write good");
    std::fs::write(dir.path().join("corrupt.json"), b"corrupt").expect("write corrupt");
    std::fs::create_dir(dir.path().join("sub dir")).expect("sub dir");
    std::fs::write(dir.path().join("sub dir/good.json"), &good).expect("write spaced");
    let hash = format!("{:x}", Sha256::digest(&good));
    let run = |path: &Path| {
        Command::new("sh")
            .arg(&script)
            .arg(path)
            .output()
            .expect("run verifier")
    };

    let quoted_bypass = dir.path().join("quoted-bypass.toml");
    std::fs::write(
        &quoted_bypass,
        format!(
            "[[models]]\nmodel_id = \"good\"\ntokenizer_id = \"good-v1\"\nasset_path = \"good.json\"\nasset_sha256 = \"{hash}\"\n\n\
             [[models]]\nmodel_id = \"bad\"\ntokenizer_id = \"bad-v1\"\n\"asset_path\" = \"corrupt.json\"\n\"asset_sha256\" = \"{hash}\"\n"
        ),
    )
    .expect("write quoted bypass");
    let opened = tributary_recount::TokenizerRegistry::open(&quoted_bypass).expect("valid TOML");
    assert!(opened.prepare("bad").is_err(), "corrupt asset must fail");
    assert!(
        run(&quoted_bypass).status.success(),
        "verifier passed corrupt asset under quoted TOML keys"
    );

    let overwrite_bypass = dir.path().join("overwrite-bypass.toml");
    std::fs::write(
        &overwrite_bypass,
        format!(
            "[[models]]\nmodel_id = \"bad\"\ntokenizer_id = \"bad-v1\"\nasset_path = \"corrupt.json\"\n\"asset_sha256\" = \"{hash}\"\n\n\
             [[models]]\nmodel_id = \"good\"\ntokenizer_id = \"good-v1\"\nasset_path = \"good.json\"\nasset_sha256 = \"{hash}\"\n"
        ),
    )
    .expect("write overwrite bypass");
    assert!(
        tributary_recount::TokenizerRegistry::open(&overwrite_bypass)
            .expect("valid TOML")
            .prepare("bad")
            .is_err()
    );
    assert!(
        run(&overwrite_bypass).status.success(),
        "verifier silently overwrote asset_path and passed corrupt asset"
    );

    for (name, toml) in [
        (
            "single-quotes.toml",
            format!(
                "[[models]]\nmodel_id = 'good'\ntokenizer_id = 'good-v1'\nasset_path = 'good.json'\nasset_sha256 = '{hash}'\n"
            ),
        ),
        (
            "inline-comment.toml",
            format!(
                "[[models]]\nmodel_id = \"good\"\ntokenizer_id = \"good-v1\"\nasset_path = \"good.json\"\nasset_sha256 = \"{hash}\" # pinned\n"
            ),
        ),
        (
            "reordered.toml",
            format!(
                "[[models]]\nmodel_id = \"good\"\ntokenizer_id = \"good-v1\"\nasset_sha256 = \"{hash}\"\nasset_path = \"good.json\"\n"
            ),
        ),
        (
            "spaced-path.toml",
            format!(
                "[[models]]\nmodel_id = \"good\"\ntokenizer_id = \"good-v1\"\nasset_path = \"sub dir/good.json\"\nasset_sha256 = \"{hash}\"\n"
            ),
        ),
    ] {
        let p = dir.path().join(name);
        std::fs::write(&p, toml).expect("write valid");
        assert!(
            tributary_recount::TokenizerRegistry::open(&p)
                .expect(name)
                .prepare("good")
                .is_ok(),
            "{name} is valid and hash-verified"
        );
        assert!(
            !run(&p).status.success(),
            "{name} should be rejected by awk verifier"
        );
    }

    let dockerfile = std::fs::read_to_string(root.join("deploy/Dockerfile")).expect("Dockerfile");
    let fetch = std::fs::read_to_string(root.join("scripts/fetch-tokenizers.rs")).expect("fetch");
    assert!(!dockerfile.contains("ENV TRIBUTARY_TOKENIZER_REGISTRY"));
    assert!(fetch.contains("tokenizers.toml") && !fetch.contains("tokenizers.image.toml"));
}

// E 0020 A-123: pre-0020 rows disagree across GET /api/v1/usage, GET /api/v1/usage/summary, and unchanged cost_micros, and negative legacy declared_reasoning drives SQL totals negative.
#[ignore = "fixed at ab859af..9a591e2; encoded as doctrine sentence 31"]
#[tokio::test]
async fn poc_c6_a123_pre_0020_rows_disagree_across_usage_list_summary_and_stored_cost() {
    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        let sql = td.pool.sql(
            "INSERT INTO usage_events \
             (id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, \
              cost_micros, latency_ms, status, count_source, tokenizer_id, \
              gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 10, '200', ?, ?, ?, ?, ?)",
        );
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(format!("pre0020-floor-{}", db::new_id()))
            .bind(db::now_ms())
            .bind(&stack.key_id)
            .bind(&stack.pool_id)
            .bind(KNOWN_MODEL)
            .bind(1_200_i64)
            .bind(2_i64)
            .bind(1_500_i64)
            .bind("gateway")
            .bind("m16-word-v1")
            .bind(Some(8_i64))
            .bind(Some(2_i64))
            .bind(None::<i64>)
            .execute(td.pool.pool())
            .await
            .expect("insert legacy floor row");
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(format!("pre0020-neg-{}", db::new_id()))
            .bind(db::now_ms())
            .bind(&stack.key_id)
            .bind(&stack.pool_id)
            .bind(UNKNOWN_MODEL)
            .bind(10_i64)
            .bind(-150_i64)
            .bind(0_i64)
            .bind("supplier")
            .bind("none")
            .bind(None::<i64>)
            .bind(None::<i64>)
            .bind(None::<i64>)
            .execute(td.pool.pool())
            .await
            .expect("insert legacy negative row");

        let events = usage_events(&app, &token, &stack.pool_id).await;
        let floor_ev = events
            .iter()
            .find(|e| e["model"] == KNOWN_MODEL)
            .expect("floor row");
        let neg_ev = events
            .iter()
            .find(|e| e["model"] == UNKNOWN_MODEL)
            .expect("neg row");
        assert_eq!(floor_ev["prompt_tokens"], 8);
        assert_eq!(floor_ev["completion_tokens"], 2);
        assert_eq!(floor_ev["cost_micros"], 1_500);
        assert_eq!(neg_ev["completion_tokens"], -150);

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
        assert_eq!(summary["totals"]["tokens"], 1_202 + 10);

        let stack2 = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(format!("pre0020-neg-reason-{}", db::new_id()))
            .bind(db::now_ms())
            .bind(&stack2.key_id)
            .bind(&stack2.pool_id)
            .bind(KNOWN_MODEL)
            .bind(4_i64)
            .bind(2_i64)
            .bind(0_i64)
            .bind("gateway")
            .bind("m16-word-v1")
            .bind(Some(4_i64))
            .bind(Some(2_i64))
            .bind(Some(-500_i64))
            .execute(td.pool.pool())
            .await
            .expect("insert legacy negative reasoning row");
        let (s, neg_sum) = call(
            &app,
            api(
                "GET",
                &format!("/api/v1/usage/summary?pool_id={}&days=1", stack2.pool_id),
                &token,
                None,
            ),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{neg_sum}");
        assert_eq!(neg_sum["totals"]["tokens"], -494);
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = std::fs::read_to_string(root.join("README.md")).expect("README");
    let mig = std::fs::read_to_string(root.join("migrations/0020_usage_recount_audit.sql"))
        .expect("0020");
    assert!(!mig.contains("UPDATE") && !readme.contains("0020"));
}

// C Suite A-124: four mutants of sentences 18, 19, 21, and 26 (M06 prompt_valid, M07 missing asset, M11 max_completion_tokens, M12 member-cap SQL) survive all 25 doctrine tests.
#[ignore = "fixed at 2573ee8..4aeba47; encoded as doctrine sentence 37"]
#[test]
fn poc_c6_a124_doctrine_suite_misses_prompt_invalid_missing_asset_max_completion_tokens_and_member_cap_sql()
 {
    let suite = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m16_doctrine.rs"),
    )
    .expect("m16_doctrine.rs");
    let s18_start = suite
        .find("async fn declared_reasoning_is_bounded")
        .expect("s18");
    let s19_start = suite
        .find("async fn a_supplier_count_that_is_negative_or_absurd")
        .expect("s19");
    let s20_start = suite
        .find("async fn an_upstream_error_answer_burns_nothing")
        .expect("s20");
    let s21_start = suite
        .find("fn the_shipped_image_carries_the_registry")
        .expect("s21");
    let s22_start = suite
        .find("async fn every_text_field_the_caller_can_read")
        .expect("s22");
    let s26_start = suite
        .find("async fn four_pins_the_buffered_path")
        .expect("s26");

    assert!(
        !suite[s18_start..s19_start].contains("max_completion_tokens"),
        "M11 gap: sentence 18 never sends max_completion_tokens"
    );
    assert!(
        !suite[s19_start..s20_start].contains("supplier_prompt_invalid"),
        "M06 gap: sentence 19 never tests negative or absurd prompt_tokens"
    );
    assert!(
        !suite[s21_start..s22_start].contains("missing.json")
            && !suite[s21_start..s22_start].contains("missing_registry"),
        "M07 gap: sentence 21 never invokes verify-tokenizer-assets.sh with a missing asset file"
    );
    assert!(
        !suite[s26_start..].contains("/api/v1/me/keys"),
        "M12 gap: sentence 26 never exercises control::db::tokens_used_since (/api/v1/me/keys)"
    );
}

// A/B R24 A-125: A-108's alias leg remains unfixed (case and date-suffixed aliases fall back to supplier unflagged) and supplier_model mismatches carry no flag.
#[ignore = "fixed at ab859af..9a591e2; encoded as doctrine sentence 34"]
#[tokio::test]
async fn poc_c6_a125_a108_alias_lookup_and_unflagged_supplier_model_mismatch_remain() {
    for td in test_dbs().await {
        let alias = "m16-word-2026-12-11";
        let upper = "M16-WORD";
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(alias, "alpha beta", 4, 1_000)),
            RawAnswer::json(completion_json(upper, "alpha beta", 4, 1_000)),
            RawAnswer::json(completion_json("gpt-4o-mini", "alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, alias, upper],
            10_000_000,
        )
        .await;
        let mut seen = HashSet::new();

        for model in [alias, upper] {
            let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(model))).await;
            assert_eq!(s, StatusCode::OK, "{model}");
            let ev = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(ev["id"].as_str().expect("id").to_string());
            assert_eq!(ev["count_source"], "supplier", "{model}: {ev}");
            assert_eq!(ev["tokenizer_id"], "none", "{model}: {ev}");
            assert_eq!(ev["completion_tokens"], 1_000, "{model}: {ev}");
            assert_eq!(ev["recount_flags"], json!([]), "{model}: {ev}");
        }

        let (s, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(s, StatusCode::OK);
        let ev = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(ev["model"], KNOWN_MODEL);
        assert_eq!(ev["supplier_model"], "gpt-4o-mini");
        assert_eq!(ev["recount_flags"], json!([]), "{ev}");
    }
}

// F clean: negative/exceeded limits, fuzzed request fields, standard SSE oddities, and active mid-stream disconnect hold cleanly.
#[tokio::test]
async fn clean_c6_reservation_guard_and_reasoning_and_sse_edge_shapes_hold() {
    for td in test_dbs().await {
        let sse_oddities = format!(
            ": keep-alive\r\nevent: message\r\nid: 1\r\ndata:{{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"function_call\":{{\"name\":\"alpha\",\"arguments\":\"beta\"}}}}}}]}}\r\n\r\n\
             data:{{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":2}}}}\r\n\r\ndata:[DONE]\r\n\r\n"
        );
        let chunked = RawAnswer::chunked_sse(vec![
            format!("data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha\"}}}}]}}\n\n").into_bytes(),
            format!("data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\" beta\"}}}}]}}\n\n").into_bytes(),
            format!("data: {{\"id\":\"c6\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":2}}}}\n\n{DONE}").into_bytes(),
        ]);
        let mock = spawn_raw(vec![
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::json(completion_json(KNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::sse(sse_oddities.into_bytes()),
            chunked,
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = admin_token(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL], 10_000_000).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let mut seen = HashSet::new();

        let mut null_so = chat_body(KNOWN_MODEL);
        null_so["stream"] = json!(true);
        null_so["stream_options"] = Value::Null;
        let (s, _) = call(&app, chat_req(&stack.key_raw, &null_so)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, 0);

        let mut neg = chat_body(KNOWN_MODEL);
        neg["max_tokens"] = json!(-5);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &neg)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        let mut fuzzed = chat_body(KNOWN_MODEL);
        fuzzed["tools"] = json!([{"type": "function", "function": {"name": "f"}}]);
        fuzzed["response_format"] = json!({"type": "json_object"});
        fuzzed["metadata"] = json!({"k": [1, true, null]});
        fuzzed["n"] = json!(1);
        fuzzed["logprobs"] = json!(true);
        let (s, _) = call(&app, chat_req(&stack.key_raw, &fuzzed)).await;
        assert_eq!(s, StatusCode::OK);
        let ev3 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev3["id"].as_str().expect("id").to_string());
        assert_eq!(ev3["gateway_completion_tokens"], 2);

        let mut sse_req = chat_body(KNOWN_MODEL);
        sse_req["stream"] = json!(true);
        let (s, _) = call_bytes(&app, chat_req(&stack.key_raw, &sse_req)).await;
        assert_eq!(s, StatusCode::OK);
        let ev4 = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(ev4["id"].as_str().expect("id").to_string());
        assert_eq!(ev4["gateway_completion_tokens"], 2, "{ev4}");

        let resp = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &sse_req))
            .await
            .expect("disconnect stream");
        assert_eq!(resp.status(), StatusCode::OK);
        let mut body = resp.into_body();
        let _ = body.frame().await;
        drop(body);
        let ev5 = wait_new_event(&app, &token, &stack, &seen).await;
        assert!(ev5["gateway_completion_tokens"].as_i64().unwrap() >= 1);
        let deadline = Instant::now() + Duration::from_secs(3);
        while reserved_tokens(&td.pool, &stack.key_id).await != 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(reserved_tokens(&td.pool, &stack.key_id).await, 0);
    }
}
