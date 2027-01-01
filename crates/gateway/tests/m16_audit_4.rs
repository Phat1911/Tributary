mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::money::MicroUsd;
use tributary_ledger::settle::Bucket;

const KNOWN_MODEL: &str = "m16-word";
const PRICE: i64 = 150;

#[derive(Clone)]
struct RawAnswer {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    stall: Option<Arc<Notify>>,
    chunks: Vec<Vec<u8>>,
    chunk_delay_ms: u64,
}

impl RawAnswer {
    fn json(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "application/json",
            body,
            stall: None,
            chunks: Vec::new(),
            chunk_delay_ms: 0,
        }
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            content_type: "text/event-stream",
            ..Self::json(body)
        }
    }

    fn chunked_sse(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            body: Vec::new(),
            chunks,
            ..Self::sse(Vec::new())
        }
    }

    fn stalled_after_sse(gate: Arc<Notify>, body: Vec<u8>) -> Self {
        Self::stalled_after_chunks(vec![body], 0, gate)
    }

    fn stalled_after_chunks(chunks: Vec<Vec<u8>>, delay_ms: u64, gate: Arc<Notify>) -> Self {
        Self {
            stall: Some(gate),
            chunk_delay_ms: delay_ms,
            ..Self::chunked_sse(chunks)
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
                    .unwrap_or_else(|| {
                        let mut missing = RawAnswer::json(b"{}".to_vec());
                        missing.status = StatusCode::INTERNAL_SERVER_ERROR;
                        missing
                    });
                let body = if !answer.chunks.is_empty() {
                    let chunks = VecDeque::from(answer.chunks);
                    let delay = answer.chunk_delay_ms;
                    let gate = answer.stall;
                    Body::from_stream(futures_util::stream::unfold(
                        (chunks, delay, gate),
                        |(mut chunks, delay, gate)| async move {
                            if let Some(next) = chunks.pop_front() {
                                tokio::time::sleep(Duration::from_millis(delay)).await;
                                return Some((
                                    Ok::<Bytes, std::io::Error>(Bytes::from(next)),
                                    (chunks, delay, gate),
                                ));
                            }
                            gate?.notified().await;
                            None
                        },
                    ))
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

struct Stack {
    pool_id: String,
    key_id: String,
    key_raw: String,
    depositor_id: String,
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

fn chat_body(model: &str) -> Value {
    json!({
        "model": model,
        "messages": [{"role": "user", "content": "alpha beta gamma delta"}]
    })
}

fn stream_chat_body(model: &str) -> Value {
    let mut body = chat_body(model);
    body["stream"] = Value::Bool(true);
    body
}

async fn call(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("response body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024 * 1024)
        .await
        .expect("response body");
    (status, bytes.to_vec())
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

async fn wait_new_event_opt(
    app: &axum::Router,
    token: &str,
    stack: &Stack,
    before: &HashSet<String>,
    attempts: usize,
) -> Option<Value> {
    for _ in 0..attempts {
        if let Some(event) = usage_events(app, token, &stack.pool_id)
            .await
            .into_iter()
            .find(|event| {
                event["pool_key_id"] == json!(stack.key_id)
                    && !before.contains(event["id"].as_str().unwrap_or_default())
            })
        {
            return Some(event);
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    None
}

async fn wait_new_event(
    app: &axum::Router,
    token: &str,
    stack: &Stack,
    before: &HashSet<String>,
) -> Value {
    wait_new_event_opt(app, token, stack, before, 2_000)
        .await
        .expect("new usage event did not land")
}

fn has_flag(event: &Value, flag: &str) -> bool {
    event["recount_flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|candidate| candidate == flag))
}

fn repeated_words(count: usize) -> String {
    vec!["alpha"; count].join(" ")
}

fn word_count(text: &str) -> i64 {
    text.split_whitespace().count() as i64
}

fn raw_sse_event(choices: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "m16-c8", "object": "chat.completion.chunk", "model": KNOWN_MODEL, "choices": choices})
    )
}

fn raw_content_chunk(text: &str) -> String {
    raw_sse_event(json!([{"index": 0, "delta": {"content": text}}]))
}

fn raw_usage_chunk(prompt: i64, completion: i64) -> String {
    format!(
        "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":{prompt},\"completion_tokens\":{completion}}}}}\n\n"
    )
}

fn raw_completion(text: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-m16-c8",
        "object": "chat.completion",
        "model": KNOWN_MODEL,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

fn error_event() -> Vec<u8> {
    b"data: {\"error\":{\"message\":\"overloaded\",\"type\":\"server_error\"}}\n\n".to_vec()
}

fn done_event() -> Vec<u8> {
    b"data: [DONE]\n\n".to_vec()
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

async fn settle(app: &axum::Router, token: &str, pool_id: &str) -> (StatusCode, Value) {
    call(
        app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/settle"),
            token,
            Some(&json!({"from_ms": 0, "to_ms": db::now_ms() + 60_000, "fee_bps": 800})),
        ),
    )
    .await
}

async fn request_limit(app: &axum::Router, token: &str, key_id: &str, limit: i64) {
    let (status, rule) = call(
        app,
        api(
            "POST",
            "/api/v1/quota-rules",
            token,
            Some(&json!({
                "subject_kind": "pool_key",
                "subject_id": key_id,
                "period": "minute",
                "limit_requests": limit
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "request limit: {rule}");
}

async fn read_until(response: Response, marker: &str) -> (Vec<u8>, Body) {
    let mut body = response.into_body();
    let mut raw = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(20), body.frame())
            .await
            .unwrap_or_else(|_| panic!("stream did not reach {marker}"))
            .transpose()
            .expect("frame");
        let Some(frame) = frame else {
            panic!("stream ended before {marker}");
        };
        if let Ok(data) = frame.into_data() {
            raw.extend_from_slice(&data);
        }
        if String::from_utf8_lossy(&raw).contains(marker) {
            return (raw, body);
        }
    }
}

async fn open(app: &axum::Router, stack: &Stack, gate: Arc<Notify>) -> (Response, Arc<Notify>) {
    let response = app
        .clone()
        .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
        .await
        .expect("stream headers");
    assert_eq!(response.status(), StatusCode::OK);
    (response, gate)
}

async fn lease_counts(pool: &Db, pool_id: &str) -> (i64, i64) {
    let quota = pool.sql(
        "SELECT COUNT(*) AS n FROM quota_reservation_leases l \
         JOIN pool_keys k ON k.id = l.subject_id WHERE k.pool_id = ?",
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

async fn position_row(pool: &Db, stack: &Stack) -> (i64, i64, i64) {
    let sql = pool.sql(
        "SELECT burned_micros, reserved_micros, settled_burn_micros \
         FROM depositor_bucket_positions WHERE pool_id = ? AND depositor_id = ?",
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&stack.pool_id)
        .bind(&stack.depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("bucket position");
    (
        row.get("burned_micros"),
        row.get("reserved_micros"),
        row.get("settled_burn_micros"),
    )
}

async fn wait_position(pool: &Db, stack: &Stack, burned: i64, reserved: i64) -> (i64, i64, i64) {
    let mut position = position_row(pool, stack).await;
    for _ in 0..200 {
        if position.0 == burned && position.1 == reserved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        position = position_row(pool, stack).await;
    }
    position
}

async fn wait_lease_counts(pool: &Db, pool_id: &str, expected: (i64, i64)) -> (i64, i64) {
    let mut counts = lease_counts(pool, pool_id).await;
    for _ in 0..200 {
        if counts == expected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        counts = lease_counts(pool, pool_id).await;
    }
    counts
}

// The Postgres half of test_dbs() is one shared database and release_expired_capacity is global (WHERE last_renewed_at <= ?): the slow-recount probe's now-cutoff sweep (line 1113) deleted the swept-lease probe's live leases mid-leg in CI run 52936578930 — every DB test in this file takes a turn on the lease table.
static LEASE_TABLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn lease_table_turn() -> tokio::sync::MutexGuard<'static, ()> {
    LEASE_TABLE.lock().await
}

async fn sweep_expired_at(pool: &Db, cutoff: i64) {
    db::release_expired_reservations(pool, cutoff)
        .await
        .expect("quota expiry sweep");
    tributary_gateway::depositor_mode::release_expired_capacity(pool, cutoff)
        .await
        .expect("capacity expiry sweep");
}

async fn age_leases(pool: &Db, stack: &Stack, at: i64) {
    let quota =
        pool.sql("UPDATE quota_reservation_leases SET last_renewed_at = ? WHERE subject_id = ?");
    sqlx::query(sqlx::AssertSqlSafe(quota.as_str()))
        .bind(at)
        .bind(&stack.key_id)
        .execute(pool.pool())
        .await
        .expect("age the quota lease");
    let capacity =
        pool.sql("UPDATE depositor_reservation_leases SET last_renewed_at = ? WHERE pool_id = ?");
    sqlx::query(sqlx::AssertSqlSafe(capacity.as_str()))
        .bind(at)
        .bind(&stack.pool_id)
        .execute(pool.pool())
        .await
        .expect("age the capacity lease");
}

async fn capacity_heartbeat(pool: &Db, pool_id: &str) -> Option<i64> {
    let sql = pool.sql(
        "SELECT MAX(last_renewed_at) AS at FROM depositor_reservation_leases WHERE pool_id = ?",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(pool_id)
        .fetch_one(pool.pool())
        .await
        .expect("capacity heartbeat")
        .get::<Option<i64>, _>("at")
}

fn decoded_words(raw: &[u8]) -> i64 {
    String::from_utf8_lossy(raw)
        .split("\n\n")
        .filter_map(|frame| {
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::from_str::<Value>(&data).ok()
        })
        .filter_map(|value| {
            value
                .pointer("/choices/0/delta/content")?
                .as_str()
                .map(|content| content.to_string())
        })
        .map(|content| word_count(&content))
        .sum()
}

async fn boot(
    td: &common::TestDb,
    answers: Vec<RawAnswer>,
    contributed_micros: i64,
) -> (axum::Router, String, Stack) {
    let mock = spawn_raw(answers).await;
    let app = test_app(td.pool.clone(), &mock).await;
    let _ = tributary_control::create_host_admin(&td.pool, "root@tributary.dev", "hunter2hunter2")
        .await;
    let mut token = None;
    for _ in 0..40 {
        let (_, body) = call(
            &app,
            api(
                "POST",
                "/api/v1/auth/login",
                "",
                Some(&json!({"email": "root@tributary.dev", "password": "hunter2hunter2"})),
            ),
        )
        .await;
        if let Some(found) = body["token"].as_str() {
            token = Some(found.to_string());
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let token = token.expect("shared admin login");
    let (status, org) = call(
        &app,
        api(
            "POST",
            "/api/v1/orgs",
            &token,
            Some(&json!({"name": "M16 C8", "slug": format!("m16c8-{}", db::new_id())})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "org: {org}");
    let org_id = org["id"].as_str().expect("org id").to_string();
    let (status, pool) = call(
        &app,
        api(
            "POST",
            "/api/v1/pools",
            &token,
            Some(&json!({
                "org_id": org_id,
                "name": "M16 C8",
                "kind": "root",
                "model_allowlist": [KNOWN_MODEL]
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "root pool: {pool}");
    let pool_id = pool["id"].as_str().expect("pool id").to_string();
    let (status, deposit) = call(
        &app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/deposits"),
            &token,
            Some(&json!({
                "provider": "openai",
                "key": TEST_UPSTREAM_KEY,
                "base_url": mock.base_url,
                "model_families": [KNOWN_MODEL],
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
    let email = format!("m16c8-{}@trib.test", db::new_id());
    let (status, member) = call(
        &app,
        api(
            "POST",
            "/api/v1/members",
            &token,
            Some(&json!({"org_id": org_id, "email": email, "password": "hunter2hunter2"})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "member: {member}");
    let user_id = member["id"].as_str().expect("member id").to_string();
    let (status, key) = call(
        &app,
        api(
            "POST",
            &format!("/api/v1/pools/{pool_id}/keys"),
            &token,
            Some(&json!({"user_id": user_id})),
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
    (
        app,
        token,
        Stack {
            pool_id,
            key_id: key["id"].as_str().expect("key id").to_string(),
            key_raw: key["raw"].as_str().expect("raw key").to_string(),
            depositor_id,
        },
    )
}

// A-144 fixed in D4d: the same delivered content is billed two ways — the delivered meter sees a usage chunk only when it shares a frame with forwarded content, and the disconnect override then bills the supplier's declared count (≤ gateway + 2%): a close after [DONE] bills 510 where the read-to-end control bills 500 (sentence 48 pins status only), and an honest supplier's 510 is ignored on every real abandonment (sentence 47's leg passes on a coalesced rig frame).
#[tokio::test]
#[ignore = "fixed in D4d; encoded as doctrine sentence 51"]
async fn poc_c8_a144_abandoned_and_just_completed_streams_bill_by_frame_shape_and_close_timing() {
    for td in test_dbs().await {
        let content = format!("{} omega", repeated_words(499));
        let content_frame = raw_content_chunk(&content).into_bytes();
        let usage_frame = raw_usage_chunk(4, 510).into_bytes();
        let whole = concat(&[&content_frame, &usage_frame, &done_event()]);
        let gates: Vec<_> = (0..3).map(|_| Arc::new(Notify::new())).collect();
        let (app, token, stack) = boot(
            &td,
            vec![
                RawAnswer::sse(whole.clone()),
                RawAnswer::stalled_after_sse(gates[0].clone(), whole.clone()),
                RawAnswer::stalled_after_sse(
                    gates[1].clone(),
                    concat(&[&content_frame, &usage_frame]),
                ),
                RawAnswer::stalled_after_chunks(
                    vec![content_frame.clone(), usage_frame.clone()],
                    150,
                    gates[2].clone(),
                ),
            ],
            1_000_000_000,
        )
        .await;
        let mut seen = HashSet::new();

        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&raw).contains("[DONE]"));
        let read_to_end = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(read_to_end["id"].as_str().expect("id").to_string());

        let (response, gate) = open(&app, &stack, gates[0].clone()).await;
        let (raw, held) = read_until(response, "[DONE]").await;
        assert!(String::from_utf8_lossy(&raw).contains("omega"));
        drop(held);
        let closed_after_done = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(closed_after_done["id"].as_str().expect("id").to_string());
        gate.notify_one();

        let (response, gate) = open(&app, &stack, gates[1].clone()).await;
        let (_, held) = read_until(response, "omega").await;
        drop(held);
        let abandoned_coalesced = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(abandoned_coalesced["id"].as_str().expect("id").to_string());
        gate.notify_one();

        let (response, gate) = open(&app, &stack, gates[2].clone()).await;
        let (_, held) = read_until(response, "omega").await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(held);
        let abandoned_split = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(abandoned_split["id"].as_str().expect("id").to_string());
        gate.notify_one();

        for (label, event, completion, cost) in [
            ("read to end", &read_to_end, 500, 75_600),
            ("close after [DONE]", &closed_after_done, 510, 77_100),
            (
                "abandoned, usage coalesced with the content",
                &abandoned_coalesced,
                510,
                77_100,
            ),
            (
                "abandoned, usage in its own frame",
                &abandoned_split,
                500,
                75_600,
            ),
        ] {
            assert_eq!(event["status"], "200", "{label}: {event}");
            assert_eq!(event["gateway_completion_tokens"], 500, "{label}: {event}");
            assert_eq!(event["completion_tokens"], completion, "{label}: {event}");
            assert_eq!(event["cost_micros"], cost, "{label}: {event}");
        }
        let total = 75_600 + 77_100 + 77_100 + 75_600;
        let position = wait_position(&td.pool, &stack, total, 0).await;
        assert_eq!((position.0, position.1), (total, 0));
        assert_eq!(
            wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await,
            (0, 0)
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "settle: {settlement}");
        assert_eq!(settlement["distributable_micros"], total, "{settlement}");
    }
}

// A-145 fixed in D4d: a byte-order mark before a usage-only stream is a billed 200 — the mark glues onto the first `data:` line so the usage is never read, the prompt is billed, the honest supplier is flagged supplier_prompt_undercount and the request limit is consumed — where R27 and sentence 38 say an answer with no choices is a failure that burns nothing; the same stream without the mark is free.
#[tokio::test]
#[ignore = "fixed in D4d; encoded as doctrine sentence 52"]
async fn poc_c8_a145_a_byte_order_mark_turns_a_usage_only_failure_into_a_billed_200() {
    for td in test_dbs().await {
        let bom = b"\xef\xbb\xbf".to_vec();
        let usage_done = concat(&[raw_usage_chunk(4, 7).as_bytes(), &done_event()]);
        let assert_billed_prompt = |event: &Value| {
            assert_eq!(event["status"], "200", "{event}");
            assert_eq!(event["prompt_tokens"], 4, "{event}");
            assert_eq!(event["completion_tokens"], 0, "{event}");
            assert_eq!(event["cost_micros"], 4 * PRICE, "{event}");
            assert_eq!(event["supplier_prompt_tokens"], 0, "{event}");
            assert_eq!(
                event["recount_flags"],
                json!(["supplier_prompt_undercount"]),
                "{event}"
            );
        };

        let gate = Arc::new(Notify::new());
        let (app, token, stack) = boot(
            &td,
            vec![RawAnswer::stalled_after_sse(
                gate.clone(),
                concat(&[&bom, &usage_done]),
            )],
            1_000_000_000,
        )
        .await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("bom usage-only headers");
        let (raw, held) = read_until(response, "[DONE]").await;
        let text = String::from_utf8_lossy(&raw).to_string();
        assert!(
            text.contains('\u{feff}') && text.contains("\"usage\""),
            "the unread usage chunk leaked to the client: {text}"
        );
        drop(held);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_billed_prompt(&event);
        gate.notify_one();
        wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
        let (status, denied) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "an answer with no content consumed the request limit: {denied}"
        );
        assert_eq!(
            wait_position(&td.pool, &stack, 4 * PRICE, 0).await.0,
            4 * PRICE
        );

        let gate = Arc::new(Notify::new());
        let (app, token, stack) = boot(
            &td,
            vec![RawAnswer::stalled_after_sse(
                gate.clone(),
                usage_done.clone(),
            )],
            1_000_000_000,
        )
        .await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("usage-only headers");
        let (_, held) = read_until(response, "[DONE]").await;
        drop(held);
        assert!(
            wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 40)
                .await
                .is_none(),
            "a usage-only stream without the mark must stay free"
        );
        gate.notify_one();

        let (app, token, stack) = boot(&td, vec![RawAnswer::sse(bom.clone())], 1_000_000_000).await;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(raw, bom);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["status"], "200", "{event}");
        assert_eq!(event["cost_micros"], 4 * PRICE, "{event}");
        assert!(!has_flag(&event, "supplier_completion_mismatch"), "{event}");

        let gate = Arc::new(Notify::new());
        let (app, token, stack) = boot(
            &td,
            vec![RawAnswer::stalled_after_sse(gate.clone(), bom.clone())],
            1_000_000_000,
        )
        .await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("bom-only headers");
        drop(response);
        assert!(
            wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 40)
                .await
                .is_none(),
            "a byte-order mark alone that reached nobody must stay free"
        );
        gate.notify_one();

        let (app, token, stack) = boot(
            &td,
            vec![RawAnswer::sse(concat(&[&bom, &usage_done]))],
            1_000_000_000,
        )
        .await;
        let (status, _) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_billed_prompt(&event);
    }
}

// A-147 A-148 clean: after the expiry sweep deletes a lease, every later renew is a no-op and the settle adds the burn once without touching a live neighbour's reservation; burned never exceeds contributed (the R34 clip).
#[tokio::test]
async fn clean_c8_a_swept_lease_renews_to_nothing_and_settles_once_beside_a_live_reservation() {
    use tributary_gateway::depositor_mode as dm;
    for td in test_dbs().await {
        let _turn = lease_table_turn().await;
        for (label, offset, swept) in [("equal", 0, true), ("over", -1, true), ("under", 1, false)]
        {
            let (_app, _token, stack) = boot(&td, Vec::new(), 1_000_000).await;
            let sql = td.pool.sql(
                "SELECT p.provider, p.model_family, k.id AS key_id \
                 FROM depositor_bucket_positions p \
                 JOIN provider_keys k ON k.pool_id = p.pool_id AND k.depositor_id = p.depositor_id \
                 WHERE p.pool_id = ? AND p.depositor_id = ?",
            );
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&stack.pool_id)
                .bind(&stack.depositor_id)
                .fetch_one(td.pool.pool())
                .await
                .expect("bucket and key");
            let bucket = Bucket {
                provider: row.get("provider"),
                model_family: row.get("model_family"),
            };
            let key_id: String = row.get("key_id");
            let reserve = |micros: i64| {
                let (db, key_id, bucket) = (td.pool.clone(), key_id.clone(), bucket.clone());
                async move {
                    dm::reserve_bucket_capacity_for(
                        &db,
                        &key_id,
                        &bucket,
                        MicroUsd::new(micros),
                        "m16c8-instance",
                        "m16c8-owner",
                    )
                    .await
                    .expect("reserve")
                }
            };
            let swept_lease = reserve(100_000).await;
            let live = reserve(50_000).await;
            let third = reserve(20_000).await;
            assert_eq!(
                position_row(&td.pool, &stack).await,
                (0, 170_000, 0),
                "{label}"
            );
            let cutoff = db::now_ms() - 150_000;
            let age = td
                .pool
                .sql("UPDATE depositor_reservation_leases SET last_renewed_at = ? WHERE id = ?");
            sqlx::query(sqlx::AssertSqlSafe(age.as_str()))
                .bind(cutoff + offset)
                .bind(&swept_lease.lease_id)
                .execute(td.pool.pool())
                .await
                .expect("age the swept lease");
            dm::release_expired_capacity(&td.pool, cutoff)
                .await
                .expect("sweep");
            assert_eq!(
                lease_counts(&td.pool, &stack.pool_id).await.1,
                if swept { 2 } else { 3 },
                "{label}: sweep boundary"
            );
            assert_eq!(
                position_row(&td.pool, &stack).await.1,
                if swept { 70_000 } else { 170_000 },
                "{label}: reservation after the sweep"
            );
            for _ in 0..5 {
                dm::renew_bucket_capacity_for(&td.pool, &swept_lease, db::now_ms())
                    .await
                    .expect("renew");
            }
            assert_eq!(
                lease_counts(&td.pool, &stack.pool_id).await.1,
                if swept { 2 } else { 3 },
                "{label}: a renew after the sweep must not re-create the lease"
            );
            dm::settle_bucket_capacity_for(&td.pool, &swept_lease, MicroUsd::new(60_000))
                .await
                .expect("settle the swept lease");
            assert_eq!(
                position_row(&td.pool, &stack).await,
                (60_000, 70_000, 0),
                "{label}: the swept settle adds its burn and leaves the live reservations alone"
            );
            dm::settle_bucket_capacity_for(&td.pool, &live, MicroUsd::new(40_000))
                .await
                .expect("settle the live lease");
            dm::release_bucket_capacity_for(&td.pool, &third)
                .await
                .expect("release the third");
            assert_eq!(
                position_row(&td.pool, &stack).await,
                (100_000, 0, 0),
                "{label}"
            );
            assert_eq!(lease_counts(&td.pool, &stack.pool_id).await.1, 0, "{label}");
            let clip = reserve(300_000).await;
            dm::settle_bucket_capacity_for(&td.pool, &clip, MicroUsd::new(950_000))
                .await
                .expect("settle past the contribution");
            assert_eq!(
                position_row(&td.pool, &stack).await,
                (1_000_000, 0, 0),
                "{label}: burned is clipped to the contribution, never above"
            );
        }
    }
}

// A-147 clean, end to end: a 200,000-word answer whose lease the sweep deletes while the gateway is still counting it is paid once at every cutoff — the sweep's release is never subtracted again and a renew after the sweep recreates nothing.
#[tokio::test]
async fn clean_c8_a_lease_swept_during_a_slow_recount_is_settled_once() {
    for td in test_dbs().await {
        let _turn = lease_table_turn().await;
        let content = repeated_words(200_000);
        let stream = concat(&[
            raw_content_chunk(&content).as_bytes(),
            raw_usage_chunk(4, 200_000).as_bytes(),
            &done_event(),
        ]);
        let gates: Vec<_> = (0..3).map(|_| Arc::new(Notify::new())).collect();
        let mock = spawn_raw(
            gates
                .iter()
                .map(|gate| RawAnswer::stalled_after_sse(gate.clone(), stream.clone()))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let _ =
            tributary_control::create_host_admin(&td.pool, "root@tributary.dev", "hunter2hunter2")
                .await;
        let mut token = None;
        for _ in 0..40 {
            let (_, body) = call(
                &app,
                api(
                    "POST",
                    "/api/v1/auth/login",
                    "",
                    Some(&json!({"email": "root@tributary.dev", "password": "hunter2hunter2"})),
                ),
            )
            .await;
            if let Some(found) = body["token"].as_str() {
                token = Some(found.to_string());
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let token = token.expect("shared admin login");
        let (status, org) = call(
            &app,
            api(
                "POST",
                "/api/v1/orgs",
                &token,
                Some(&json!({"name": "M16 C8 slow", "slug": format!("m16c8s-{}", db::new_id())})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "org: {org}");
        let org_id = org["id"].as_str().expect("org id").to_string();
        let (status, pool) = call(
            &app,
            api(
                "POST",
                "/api/v1/pools",
                &token,
                Some(&json!({
                    "org_id": org_id,
                    "name": "M16 C8 slow",
                    "kind": "root",
                    "model_allowlist": [KNOWN_MODEL]
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "root pool: {pool}");
        let pool_id = pool["id"].as_str().expect("pool id").to_string();
        let (status, deposit) = call(
            &app,
            api(
                "POST",
                &format!("/api/v1/pools/{pool_id}/deposits"),
                &token,
                Some(&json!({
                    "provider": "openai",
                    "key": TEST_UPSTREAM_KEY,
                    "base_url": mock.base_url,
                    "model_families": [KNOWN_MODEL],
                    "contributed_micros": 1_000_000_000
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "deposit: {deposit}");
        let depositor_id = deposit["depositor_id"]
            .as_str()
            .expect("depositor id")
            .to_string();
        let email = format!("m16c8s-{}@trib.test", db::new_id());
        let (status, member) = call(
            &app,
            api(
                "POST",
                "/api/v1/members",
                &token,
                Some(&json!({"org_id": org_id, "email": email, "password": "hunter2hunter2"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "member: {member}");
        let user_id = member["id"].as_str().expect("member id").to_string();
        let (status, key) = call(
            &app,
            api(
                "POST",
                &format!("/api/v1/pools/{pool_id}/keys"),
                &token,
                Some(&json!({"user_id": user_id})),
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
        let stack = Stack {
            pool_id,
            key_id: key["id"].as_str().expect("key id").to_string(),
            key_raw: key["raw"].as_str().expect("raw key").to_string(),
            depositor_id,
        };
        let cost = (4 + 200_000) * PRICE;
        let mut seen = HashSet::new();
        let mut observed_mid_recount = 0;
        for (index, (label, offset)) in [("equal", 0), ("over", -1), ("under", 1)]
            .into_iter()
            .enumerate()
        {
            let before = position_row(&td.pool, &stack).await.0;
            let mut body = stream_chat_body(KNOWN_MODEL);
            body["max_tokens"] = json!(200_000);
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &body))
                .await
                .expect("slow recount headers");
            let (_, held) = read_until(response, "[DONE]").await;
            let opened = db::now_ms();
            gates[index].notify_one();
            let mut renewed = None;
            for _ in 0..400 {
                if let Some(at) = capacity_heartbeat(&td.pool, &stack.pool_id).await
                    && at >= opened
                {
                    renewed = Some(at);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            let renewed = renewed.expect("the recount's first renew");
            let cutoff = renewed - 1;
            age_leases(&td.pool, &stack, cutoff + offset).await;
            sweep_expired_at(&td.pool, cutoff).await;
            let leases_after_sweep = lease_counts(&td.pool, &stack.pool_id).await;
            let burned_after_sweep = position_row(&td.pool, &stack).await.0;
            if leases_after_sweep.1 == 0 && burned_after_sweep == before {
                observed_mid_recount += 1;
            }
            drop(held);
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("id").to_string());
            assert_eq!(event["completion_tokens"], 200_000, "{label}: {event}");
            assert_eq!(event["cost_micros"], cost, "{label}: {event}");
            let position = wait_position(&td.pool, &stack, before + cost, 0).await;
            assert_eq!((position.0, position.1), (before + cost, 0), "{label}");
            assert_eq!(
                wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await,
                (0, 0),
                "{label}"
            );
            let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
            assert_eq!(status, StatusCode::OK, "{label}: {settlement}");
            assert_eq!(
                settlement["distributable_micros"], cost,
                "{label}: {settlement}"
            );
        }
        eprintln!(
            "c8: the sweep landed mid-recount in {observed_mid_recount} of 3 legs ({})",
            td.name
        );
    }
}

// A-149 A-150 (not confirmed, measured): 10,000 tokens after an error event reach the client uncounted — the row bills the six-token prefix and no request limit is consumed, so a mid-stream-erroring supplier serves unlimited billed-prefix requests under limit_requests = 1 (sentence 50 and R27 as ruled).
#[tokio::test]
async fn obs_c8_content_after_an_error_is_delivered_free_and_never_consumes_the_request_limit() {
    for td in test_dbs().await {
        let _turn = lease_table_turn().await;
        let prefix = format!("{} omega", repeated_words(99));
        let failing = || {
            RawAnswer::chunked_sse(vec![
                raw_content_chunk(&prefix).into_bytes(),
                error_event(),
                done_event(),
            ])
        };
        let (app, token, stack) = boot(
            &td,
            vec![
                failing(),
                failing(),
                failing(),
                RawAnswer::json(raw_completion("alpha", 4, 1)),
            ],
            1_000_000_000,
        )
        .await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let mut seen = HashSet::new();
        let mut burned = 0;
        for _ in 0..3 {
            let (status, raw) = call_bytes(
                &app,
                chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert!(String::from_utf8_lossy(&raw).contains("omega"));
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("id").to_string());
            assert_eq!(event["status"], "502", "{event}");
            assert_eq!(event["cost_micros"], 104 * PRICE, "{event}");
            burned += 104 * PRICE;
            wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
        }
        let (status, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "the first clean request is served");
        let (status, next) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "the request limit must still hold the second clean request: {next}"
        );
        assert_eq!(
            wait_position(&td.pool, &stack, burned + 5 * PRICE, 0)
                .await
                .0,
            burned + 5 * PRICE
        );

        let suffix = format!("{} zeta", repeated_words(9_999));
        let (app, token, stack) = boot(
            &td,
            vec![
                RawAnswer::chunked_sse(vec![
                    raw_content_chunk("alpha beta").into_bytes(),
                    error_event(),
                    raw_content_chunk(&suffix).into_bytes(),
                    raw_usage_chunk(4, 10_002).into_bytes(),
                    done_event(),
                ]),
                RawAnswer::json(raw_completion("alpha", 4, 1)),
            ],
            1_000_000_000,
        )
        .await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let delivered = decoded_words(&raw);
        assert_eq!(delivered, 10_002, "the words that reached the client");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["status"], "502", "{event}");
        assert_eq!(event["completion_tokens"], 2, "{event}");
        assert_eq!(event["cost_micros"], 6 * PRICE, "{event}");
        assert_eq!(event["recount_flags"], json!([]), "{event}");
        assert_eq!(
            wait_position(&td.pool, &stack, 6 * PRICE, 0).await.0,
            6 * PRICE
        );
        wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
        let (status, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "the failed stream consumed no request limit"
        );
        eprintln!(
            "c8: {delivered} words reached the client after a 2-token billable prefix; billed {} micros, unbilled {} micros at the slice rate",
            6 * PRICE,
            10_000 * PRICE
        );
    }
}

// A-146: three gaps let mutants of sentences 47–50 survive — sentence 47's honest usage shares one frame with its content (a disconnect can never separate delivered from received), sentence 48's supplier declares exactly the gateway count (the row cannot show which count was billed), and sentence 49 holds no concurrent live lease while a swept one settles.
#[test]
fn poc_c8_a146_three_gaps_let_mutants_of_sentences_47_to_50_survive_the_doctrine_suite() {
    let suite = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m16_doctrine.rs"),
    )
    .expect("m16_doctrine.rs");
    let s47 = suite
        .find("async fn a_stream_the_client_abandons")
        .expect("s47");
    let s48 = suite.find("async fn a_stream_that_delivered").expect("s48");
    let s49 = suite
        .find("async fn a_served_request_is_paid")
        .expect("s49");
    let honest = suite[s47..s48]
        .find("raw_usage_chunk(4, 510)")
        .expect("the honest-usage leg");
    let before = &suite[s47..s47 + honest];
    assert!(
        before
            .rsplit("raw_content_chunk(&content)")
            .next()
            .is_some_and(|tail| tail.len() < 40),
        "M02 gap: sentence 47's honest usage is coalesced into the content frame"
    );
    assert!(
        suite[s48..s49].contains("raw_usage_chunk(4, 3)")
            && suite[s48..s49].contains("\"alpha beta gamma\""),
        "M13 gap: sentence 48's supplier declares exactly the gateway count"
    );
    let s50 = suite
        .find("async fn content_delivered_before")
        .expect("s50");
    let opens = suite[s49..s50].matches(".oneshot(").count();
    let waits = suite[s49..s50].matches("wait_new_event_opt(").count();
    assert!(
        opens >= 1 && opens == waits,
        "M04/M05 gap: sentence 49 opens {opens} streams and waits for {waits} rows, so no lease is ever concurrent with the swept one"
    );
}
