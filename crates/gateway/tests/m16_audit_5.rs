mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::money::MicroUsd;
use tributary_ledger::settle::Bucket;

const KNOWN_MODEL: &str = "m16-word";
const PRICE: i64 = 150;
const BOM: &[u8] = b"\xef\xbb\xbf";
const UTF16_BOM: &[u8] = b"\xff\xfe";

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
            chunk_delay_ms: 25,
        }
    }

    fn with_status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            content_type: "text/event-stream",
            ..Self::json(body)
        }
    }

    fn chunked_sse(chunks: Vec<Vec<u8>>, delay_ms: u64) -> Self {
        Self {
            body: Vec::new(),
            chunks,
            chunk_delay_ms: delay_ms,
            ..Self::sse(Vec::new())
        }
    }

    fn stalled_after_chunks(chunks: Vec<Vec<u8>>, delay_ms: u64, gate: Arc<Notify>) -> Self {
        Self {
            stall: Some(gate),
            ..Self::chunked_sse(chunks, delay_ms)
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
                        RawAnswer::json(b"{}".to_vec())
                            .with_status(StatusCode::INTERNAL_SERVER_ERROR)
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

async fn issue_key(
    app: &axum::Router,
    token: &str,
    org_id: &str,
    pool_id: &str,
) -> (String, String) {
    let email = format!("c9-{}@trib.test", db::new_id());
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
        app,
        &email,
        "hunter2hunter2",
        key["id"].as_str().expect("key id"),
    )
    .await;
    (
        key["id"].as_str().expect("key id").to_string(),
        key["raw"].as_str().expect("raw key").to_string(),
    )
}

async fn provision_root(
    app: &axum::Router,
    token: &str,
    mock: &MockUpstream,
    contributed_micros: i64,
) -> Stack {
    let (status, org) = call(
        app,
        api(
            "POST",
            "/api/v1/orgs",
            token,
            Some(&json!({"name": "M16 C9", "slug": format!("c9-{}", db::new_id())})),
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
            Some(&json!({
                "org_id": org_id,
                "name": "M16 C9 Recount",
                "kind": "root",
                "model_allowlist": [KNOWN_MODEL]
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
    let (key_id, key_raw) = issue_key(app, token, &org_id, &pool_id).await;
    Stack {
        pool_id,
        key_id,
        key_raw,
        depositor_id,
    }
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
    wait_new_event_opt(app, token, stack, before, 400)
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

fn occurrences(raw: &[u8], word: &str) -> i64 {
    String::from_utf8_lossy(raw)
        .split_whitespace()
        .filter(|token| token.contains(word))
        .count() as i64
}

fn raw_content_chunk(text: &str) -> String {
    format!(
        "data: {{\"id\":\"m16\",\"object\":\"chat.completion.chunk\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{}}}}}]}}\n\n",
        serde_json::to_string(text).expect("content JSON")
    )
}

fn raw_usage_chunk(prompt: i64, completion: i64) -> String {
    format!(
        "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":{prompt},\"completion_tokens\":{completion}}}}}\n\n"
    )
}

fn raw_completion(text: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-m16-c9",
        "object": "chat.completion",
        "model": KNOWN_MODEL,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

const DONE: &[u8] = b"data: [DONE]\n\n";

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

async fn token_limit(app: &axum::Router, token: &str, key_id: &str, limit: i64) {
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
                "limit_tokens": limit
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "token limit: {rule}");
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

async fn read_rest(body: &mut Body) -> Vec<u8> {
    let mut raw = Vec::new();
    while let Some(frame) = tokio::time::timeout(Duration::from_secs(20), body.frame())
        .await
        .expect("stream did not end")
        .transpose()
        .expect("frame")
    {
        if let Ok(data) = frame.into_data() {
            raw.extend_from_slice(&data);
        }
    }
    raw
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

async fn sweep_expired_at(pool: &Db, cutoff: i64) {
    db::release_expired_reservations(pool, cutoff)
        .await
        .expect("quota expiry sweep");
    tributary_gateway::depositor_mode::release_expired_capacity(pool, cutoff)
        .await
        .expect("capacity expiry sweep");
}

async fn usage_window_tokens(app: &axum::Router, token: &str, stack: &Stack) -> i64 {
    let (status, summary) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/usage/summary?pool_id={}&days=1", stack.pool_id),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "usage summary: {summary}");
    summary["totals"]["tokens"].as_i64().unwrap_or(-1)
}

fn assert_free_failure(label: &str, event: Option<&Value>) {
    let Some(event) = event else {
        return;
    };
    assert_eq!(event["cost_micros"], 0, "{label}: {event}");
    assert_eq!(event["recount_flags"], json!([]), "{label}: {event}");
    let status = event["status"]
        .as_str()
        .and_then(|status| status.parse::<i64>().ok())
        .unwrap_or(0);
    assert!(
        !(200..300).contains(&status),
        "{label}: a free failure carries a 2xx row: {event}"
    );
}

// A-151 fixed in D4e; encoded as doctrine sentence 52: two byte-order marks before a usage-only stream are a billed 200 again — D4d's fix for A-145 strips exactly one mark per line, so a second mark keeps the first `data:` line unread, usage_only stays false, the mark flag bills the prompt (600 micros), the honest supplier is flagged supplier_prompt_undercount, the usage chunk leaks to the client and the request limit is consumed; one mark is the free failure of sentence 52 and three marks bill like two.
#[tokio::test]
#[ignore = "fixed in D4e; encoded as doctrine sentence 52"]
async fn poc_c9_a151_two_byte_order_marks_before_a_usage_only_stream_are_a_billed_200_with_the_usage_leaked_and_the_request_limit_consumed()
 {
    for td in test_dbs().await {
        let usage_done = concat(&[raw_usage_chunk(4, 7).as_bytes(), DONE]);
        for (label, marks, billed) in [
            ("one mark", 1, false),
            ("two marks", 2, true),
            ("three marks", 3, true),
        ] {
            let mut body = Vec::new();
            for _ in 0..marks {
                body.extend_from_slice(BOM);
            }
            body.extend_from_slice(&usage_done);
            let mock = spawn_raw(vec![
                RawAnswer::sse(body),
                RawAnswer::json(raw_completion("alpha beta", 4, 2)),
            ])
            .await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
            request_limit(&app, &token, &stack.key_id, 1).await;
            let (status, raw) = call_bytes(
                &app,
                chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
            )
            .await;
            let text = String::from_utf8_lossy(&raw).to_string();
            let leaked = text.contains("\"usage\"");
            let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 400).await;
            let expected_burn = if billed { 4 * PRICE } else { 0 };
            let position = wait_position(&td.pool, &stack, expected_burn, 0).await;
            let leases = wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
            let (next, next_body) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;

            assert_eq!(status, StatusCode::OK, "{label} / {}: {text}", td.name);
            assert_eq!(
                leaked, billed,
                "{label} / {}: usage leak = {leaked}",
                td.name
            );
            assert_eq!(
                (position.0, position.1),
                (expected_burn, 0),
                "{label} / {}",
                td.name
            );
            assert_eq!(leases, (0, 0), "{label} / {}", td.name);
            if billed {
                let event = event.unwrap_or_else(|| panic!("{label} / {}: no billed row", td.name));
                assert_eq!(event["status"], "200", "{label} / {}: {event}", td.name);
                assert_eq!(event["prompt_tokens"], 4, "{label} / {}: {event}", td.name);
                assert_eq!(
                    event["completion_tokens"], 0,
                    "{label} / {}: {event}",
                    td.name
                );
                assert_eq!(
                    event["cost_micros"],
                    4 * PRICE,
                    "{label} / {}: {event}",
                    td.name
                );
                assert!(
                    has_flag(&event, "supplier_prompt_undercount"),
                    "{label} / {}: {event}",
                    td.name
                );
                assert_eq!(
                    next,
                    StatusCode::TOO_MANY_REQUESTS,
                    "{label} / {}: the request limit was not consumed: {next_body}",
                    td.name
                );
            } else {
                assert_free_failure(&format!("{label} / {}", td.name), event.as_ref());
                assert_eq!(
                    next,
                    StatusCode::OK,
                    "{label} / {}: the free failure consumed the request limit: {next_body}",
                    td.name
                );
            }
        }
    }
}

// A-152 (constructed state, not a real crash): a usage row whose settle never ran — the state a process leaves when it dies between the insert and the settle — is billed to the member, is never added to the bucket's burned, and neither the expiry sweep nor /settle reconciles it: the sweep releases the aged lease without reading the row, the depositor is paid 0 for a 75,600-micro row and the member's window carries its 504 tokens.
#[tokio::test]
async fn poc_c9_a152_a_usage_row_whose_settle_never_ran_bills_the_member_and_is_never_paid_to_the_depositor()
 {
    use tributary_gateway::depositor_mode as dm;

    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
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
        let estimate = MicroUsd::new(504 * PRICE);
        let reservation = dm::reserve_bucket_capacity_for(
            &td.pool,
            &key_id,
            &bucket,
            estimate,
            "c9-crashed-instance",
            "c9-crashed-owner",
        )
        .await
        .expect("reserve");
        let cost = 504 * PRICE;
        let insert = td.pool.sql(
            "INSERT INTO usage_events \
             (id, ts, pool_key_id, user_id, pool_id, provider_key_id, model, \
              prompt_tokens, completion_tokens, cost_micros, latency_ms, status, \
              depositor_id, bucket_provider, bucket_model_family, count_source, tokenizer_id, \
              gateway_prompt_tokens, gateway_completion_tokens, billed_prompt_tokens, billed_completion_tokens) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        );
        sqlx::query(sqlx::AssertSqlSafe(insert.as_str()))
            .bind(db::new_id())
            .bind(db::now_ms())
            .bind(&stack.key_id)
            .bind(Option::<String>::None)
            .bind(Some(stack.pool_id.clone()))
            .bind(Some(key_id.clone()))
            .bind(KNOWN_MODEL)
            .bind(4_i64)
            .bind(500_i64)
            .bind(cost)
            .bind(1_i64)
            .bind("200")
            .bind(Some(stack.depositor_id.clone()))
            .bind(Some(bucket.provider.clone()))
            .bind(Some(bucket.model_family.clone()))
            .bind("gateway")
            .bind("m16-word-v1")
            .bind(4_i64)
            .bind(500_i64)
            .bind(4_i64)
            .bind(500_i64)
            .execute(td.pool.pool())
            .await
            .expect("the row the crashed process did write");
        assert_eq!(
            position_row(&td.pool, &stack).await,
            (0, cost, 0),
            "{}: the reservation is still held after the insert",
            td.name
        );

        let cutoff = db::now_ms() - 150_000;
        let age = td
            .pool
            .sql("UPDATE depositor_reservation_leases SET last_renewed_at = ? WHERE id = ?");
        sqlx::query(sqlx::AssertSqlSafe(age.as_str()))
            .bind(cutoff - 1)
            .bind(&reservation.lease_id)
            .execute(td.pool.pool())
            .await
            .expect("age the lease past the expiry");
        sweep_expired_at(&td.pool, cutoff).await;

        assert_eq!(
            position_row(&td.pool, &stack).await,
            (0, 0, 0),
            "{}: the sweep released the lease and added no burn",
            td.name
        );
        assert_eq!(
            lease_counts(&td.pool, &stack.pool_id).await,
            (0, 0),
            "{}",
            td.name
        );
        assert_eq!(
            usage_window_tokens(&app, &token, &stack).await,
            504,
            "{}: the member's window bills the row",
            td.name
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "{}: {settlement}", td.name);
        assert_eq!(
            settlement["distributable_micros"], 0,
            "{}: the depositor is paid nothing for the row: {settlement}",
            td.name
        );
    }
}

// L3 observations (measured, encoded or supplier-only): a mark before the content and a mark at a frame boundary mid-stream leave the delivered text uncounted (sentence 35 pins the first as R28's "not repaired"; the second is its extension: everything after the mark is read, delivered and billed zero), and the honest supplier's own count flags it supplier_completion_mismatch.
#[tokio::test]
async fn obs_c9_l3_a_mark_before_or_inside_a_content_stream_leaves_the_delivered_text_uncounted_and_flags_the_supplier()
 {
    for td in test_dbs().await {
        let first = repeated_words(100);
        let second = format!("{} omega", repeated_words(99));
        for (label, answer, delivered, counted) in [
            (
                "mark before the content",
                RawAnswer::sse(concat(&[
                    BOM,
                    raw_content_chunk(&first).as_bytes(),
                    raw_usage_chunk(4, 200).as_bytes(),
                    DONE,
                ])),
                100,
                0,
            ),
            (
                "mark at a frame boundary mid-stream",
                RawAnswer::chunked_sse(
                    vec![
                        raw_content_chunk(&first).into_bytes(),
                        concat(&[BOM, raw_content_chunk(&second).as_bytes()]),
                        raw_usage_chunk(4, 200).into_bytes(),
                        DONE.to_vec(),
                    ],
                    25,
                ),
                199,
                100,
            ),
            (
                "UTF-16 mark before the content",
                RawAnswer::chunked_sse(
                    vec![
                        concat(&[UTF16_BOM, raw_content_chunk(&first).as_bytes()]),
                        raw_content_chunk(&second).into_bytes(),
                        raw_usage_chunk(4, 200).into_bytes(),
                        DONE.to_vec(),
                    ],
                    25,
                ),
                199,
                100,
            ),
        ] {
            let mock = spawn_raw(vec![answer]).await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
            let (status, raw) = call_bytes(
                &app,
                chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{label} / {}", td.name);
            assert_eq!(
                occurrences(&raw, "alpha"),
                delivered,
                "{label} / {}: the client's words",
                td.name
            );
            let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
            assert_eq!(
                event["gateway_completion_tokens"], counted,
                "{label} / {}: {event}",
                td.name
            );
            assert_eq!(
                event["completion_tokens"], counted,
                "{label} / {}: {event}",
                td.name
            );
            assert_eq!(
                event["cost_micros"],
                (4 + counted) * PRICE,
                "{label} / {}: {event}",
                td.name
            );
            assert!(
                has_flag(&event, "supplier_completion_mismatch"),
                "{label} / {}: the honest supplier is not flagged: {event}",
                td.name
            );
            let position = wait_position(&td.pool, &stack, (4 + counted) * PRICE, 0).await;
            assert_eq!(position.1, 0, "{label} / {}", td.name);
        }
    }
}

// L3 observations (measured, supplier-only framing): a usage chunk with no choices ahead of the content latches usage_only, so the delivered answer is a free 502 at EOF and no row at all on a disconnect; a UTF-16 mark before a usage-only stream is refused before the first token (502, no row, no request-limit use) — the free failure of sentences 38 and 42.
#[tokio::test]
async fn obs_c9_l3_usage_before_any_choice_or_a_utf16_mark_before_a_usage_only_stream_serves_or_fails_for_free()
 {
    for td in test_dbs().await {
        let content = format!("{} omega", repeated_words(499));
        for (label, close_early, expect_row) in [
            ("usage first, read to end", false, true),
            ("usage first, disconnect", true, false),
        ] {
            let gate = Arc::new(Notify::new());
            let mock = spawn_raw(vec![
                RawAnswer::stalled_after_chunks(
                    vec![
                        raw_usage_chunk(4, 500).into_bytes(),
                        raw_content_chunk(&content).into_bytes(),
                        DONE.to_vec(),
                    ],
                    150,
                    gate.clone(),
                ),
                RawAnswer::json(raw_completion("alpha beta", 4, 2)),
            ])
            .await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
            request_limit(&app, &token, &stack.key_id, 1).await;
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
                .await
                .expect("headers");
            assert_eq!(response.status(), StatusCode::OK, "{label} / {}", td.name);
            let (raw, held) = read_until(response, "omega").await;
            assert_eq!(occurrences(&raw, "alpha"), 499, "{label} / {}", td.name);
            if !close_early {
                gate.notify_one();
                let mut held = held;
                let rest = read_rest(&mut held).await;
                assert!(String::from_utf8_lossy(&rest).contains("[DONE]"), "{label}");
            } else {
                drop(held);
            }
            let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 400).await;
            assert_eq!(
                event.is_some(),
                expect_row,
                "{label} / {}: {event:?}",
                td.name
            );
            assert_free_failure(&format!("{label} / {}", td.name), event.as_ref());
            if close_early {
                gate.notify_one();
            }
            let position = wait_position(&td.pool, &stack, 0, 0).await;
            assert_eq!((position.0, position.1), (0, 0), "{label} / {}", td.name);
            let leases = wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
            assert_eq!(leases, (0, 0), "{label} / {}", td.name);
            let (next, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(
                next,
                StatusCode::OK,
                "{label} / {}: the request limit",
                td.name
            );
        }

        let usage_done = concat(&[UTF16_BOM, raw_usage_chunk(4, 7).as_bytes(), DONE]);
        let mock = spawn_raw(vec![
            RawAnswer::sse(usage_done),
            RawAnswer::json(raw_completion("alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_GATEWAY,
            "UTF-16 mark / {}: {}",
            td.name,
            String::from_utf8_lossy(&raw)
        );
        let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 100).await;
        assert_free_failure(&format!("UTF-16 mark / {}", td.name), event.as_ref());
        let position = wait_position(&td.pool, &stack, 0, 0).await;
        assert_eq!(
            (position.0, position.1),
            (0, 0),
            "UTF-16 mark / {}",
            td.name
        );
        let (next, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(
            next,
            StatusCode::OK,
            "UTF-16 mark / {}: the request limit",
            td.name
        );
    }
}

// L5 clean (sentence 51, R31): a supplier declaring below the gateway's count is billed the gateway's 500 on a read-to-end stream and on an abandonment, and a usage chunk after [DONE] is read when the caller reads to the end; measured beside them: a usage chunk that arrives after the client closed (the SDKs close on [DONE]) and a stream abandoned before any usage leave supplier_prompt_tokens 0, so the honest supplier is flagged supplier_prompt_undercount; a multi-byte character split at the end of the last delivered frame before a disconnect is neither delivered nor billed.
#[tokio::test]
async fn clean_c9_l5_an_under_declaring_supplier_is_billed_the_gateway_count_and_an_unread_usage_flags_the_honest_supplier()
 {
    for td in test_dbs().await {
        let content = format!("{} omega", repeated_words(499));
        let content_frame = raw_content_chunk(&content).into_bytes();
        let gate = Arc::new(Notify::new());
        let gate_again = Arc::new(Notify::new());
        let split_frame = raw_content_chunk("alpha é beta").into_bytes();
        let split_at = split_frame
            .windows(2)
            .position(|window| window == [0xC3, 0xA9])
            .expect("UTF-8 é")
            + 1;
        let (split_head, split_tail) = split_frame.split_at(split_at);
        let mock = spawn_raw(vec![
            RawAnswer::sse(concat(&[
                &content_frame,
                raw_usage_chunk(4, 100).as_bytes(),
                DONE,
            ])),
            RawAnswer::stalled_after_chunks(
                vec![content_frame.clone(), raw_usage_chunk(4, 50).into_bytes()],
                150,
                gate.clone(),
            ),
            RawAnswer::chunked_sse(
                vec![
                    content_frame.clone(),
                    DONE.to_vec(),
                    raw_usage_chunk(4, 500).into_bytes(),
                ],
                25,
            ),
            RawAnswer::chunked_sse(
                vec![
                    content_frame.clone(),
                    DONE.to_vec(),
                    raw_usage_chunk(4, 500).into_bytes(),
                ],
                150,
            ),
            RawAnswer::stalled_after_chunks(vec![content_frame.clone()], 150, gate_again.clone()),
            RawAnswer::chunked_sse(
                vec![
                    raw_content_chunk(&content).into_bytes(),
                    split_head.to_vec(),
                    concat(&[split_tail, raw_usage_chunk(4, 103).as_bytes(), DONE]),
                ],
                300,
            ),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
        let mut seen = HashSet::new();
        let mut burned = 0;

        // (1) under-declared, read to end
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&raw).contains("[DONE]"));
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["gateway_completion_tokens"], 500, "{event}");
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["cost_micros"], 504 * PRICE, "{event}");
        assert!(has_flag(&event, "supplier_completion_mismatch"), "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 4, "{event}");
        assert!(!has_flag(&event, "supplier_prompt_undercount"), "{event}");
        burned += 504 * PRICE;

        // (2) under-declared, abandoned after the usage frame
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("headers");
        let (raw, held) = read_until(response, "omega").await;
        assert_eq!(occurrences(&raw, "alpha"), 499);
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(held);
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["cost_micros"], 504 * PRICE, "{event}");
        burned += 504 * PRICE;
        gate.notify_one();

        // (3) usage after [DONE], read to end
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            !String::from_utf8_lossy(&raw).contains("\"usage\""),
            "the late usage chunk leaked"
        );
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 4, "{event}");
        assert!(!has_flag(&event, "supplier_prompt_undercount"), "{event}");
        burned += 504 * PRICE;

        // (4) usage after [DONE], client closes on [DONE]
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("headers");
        let (_, held) = read_until(response, "[DONE]").await;
        drop(held);
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["prompt_tokens"], 4, "{event}");
        assert_eq!(event["cost_micros"], 504 * PRICE, "{event}");
        assert_eq!(
            event["supplier_prompt_tokens"], 0,
            "the usage arrived after the close: {event}"
        );
        // R27, ruling of 27 December: an abandonment with no usage read is not the supplier's misconduct.
        assert!(!has_flag(&event, "supplier_prompt_undercount"), "{event}");
        burned += 504 * PRICE;
        tokio::time::sleep(Duration::from_millis(400)).await;

        // (5) abandoned before any usage
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("headers");
        let (raw, held) = read_until(response, "omega").await;
        assert_eq!(occurrences(&raw, "alpha"), 499);
        drop(held);
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["prompt_tokens"], 4, "{event}");
        assert_eq!(event["cost_micros"], 504 * PRICE, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 0, "{event}");
        // R27, ruling of 27 December: an abandonment with no usage read is not the supplier's misconduct.
        assert!(!has_flag(&event, "supplier_prompt_undercount"), "{event}");
        assert!(has_flag(&event, "supplier_completion_mismatch"), "{event}");
        burned += 504 * PRICE;
        gate_again.notify_one();

        // (6) multi-byte split at the end of the last delivered frame, then a disconnect
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("headers");
        let (raw, held) = read_until(response, "omega").await;
        assert_eq!(occurrences(&raw, "alpha"), 499);
        tokio::time::sleep(Duration::from_millis(450)).await;
        drop(held);
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().unwrap().to_string());
        assert_eq!(event["gateway_completion_tokens"], 500, "{event}");
        assert_eq!(event["completion_tokens"], 500, "{event}");
        assert_eq!(event["cost_micros"], 504 * PRICE, "{event}");
        burned += 504 * PRICE;

        let position = wait_position(&td.pool, &stack, burned, 0).await;
        assert_eq!((position.0, position.1), (burned, 0), "{}", td.name);
        let leases = wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
        assert_eq!(leases, (0, 0), "{}", td.name);
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "{}", td.name);
        assert_eq!(
            settlement["distributable_micros"], burned,
            "{}: {settlement}",
            td.name
        );
    }
}

// L6 (clean; pins C8's observation 1 and kills the feed-before-send mutant): with a client that reads nothing, a stream of forty one-word frames (each ending in a space, since consecutive deltas concatenate as a client reassembles them) fills the 32-slot channel, the thirty-third send blocks, and a disconnect then bills exactly the thirty-two frames that were enqueued — never the blocked thirty-third — at the gateway's count (sentence 47: billed for the content that was forwarded).
#[tokio::test]
async fn clean_c9_l6_a_disconnect_behind_a_full_channel_bills_exactly_the_enqueued_frames() {
    for td in test_dbs().await {
        let frames: Vec<Vec<u8>> = (0..40)
            .map(|_| raw_content_chunk("alpha ").into_bytes())
            .collect();
        let mock = spawn_raw(vec![RawAnswer::chunked_sse(frames, 0)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, 1_000_000_000).await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("headers");
        assert_eq!(response.status(), StatusCode::OK);
        tokio::time::sleep(Duration::from_millis(600)).await;
        let (_, live_reserved, _) = position_row(&td.pool, &stack).await;
        assert!(live_reserved > 0, "{}: the stream is still held", td.name);
        drop(response);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(
            event["gateway_completion_tokens"], 32,
            "{}: {event}",
            td.name
        );
        assert_eq!(event["completion_tokens"], 32, "{}: {event}", td.name);
        assert_eq!(
            event["cost_micros"],
            (4 + 32) * PRICE,
            "{}: {event}",
            td.name
        );
        let position = wait_position(&td.pool, &stack, (4 + 32) * PRICE, 0).await;
        assert_eq!(
            (position.0, position.1),
            ((4 + 32) * PRICE, 0),
            "{}",
            td.name
        );
        let leases = wait_lease_counts(&td.pool, &stack.pool_id, (0, 0)).await;
        assert_eq!(leases, (0, 0), "{}", td.name);
    }
}

// L2 (measured, accepted by R34 and A-047): the reservation is the forwarded character count over four plus the cap, so a registered model whose tokenizer counts more than one token per four characters is under-reserved — with the shipped Qwen tokenizer a prose-heavy tools schema estimates 675 against 634 real tokens (0.94), a terse schema 395 against 475 (1.20), code 306 against 492 (1.61) and a pasted JSON log 261 against 600 (2.30); end to end the word tokenizer on single-letter words (200 tokens against an estimate of 101) admits a request whose 201 billed tokens settle past a 150-token day window and clip a 20,000-micro contribution.
#[tokio::test]
async fn obs_c9_l2_the_reservation_under_reserves_a_registered_model_whose_tokenizer_counts_more_than_one_token_per_four_characters()
 {
    let registry = tributary_recount::TokenizerRegistry::open_default().expect("default registry");
    let word = registry
        .prepare(KNOWN_MODEL)
        .expect("word tokenizer")
        .expect("known");
    let short_words = vec!["a"; 200].join(" ");
    let mut body = chat_body(KNOWN_MODEL);
    body["messages"] = json!([{"role": "user", "content": short_words}]);
    body["max_tokens"] = json!(1);
    let estimate = tributary_gateway::quota::estimate_tokens(&body);
    let tokenizer_count = tributary_recount::try_count_prompt(&word, &body).expect("count") as i64;
    assert_eq!(estimate, 101);
    assert_eq!(tokenizer_count, 200);

    let qwen = registry
        .prepare("Qwen/Qwen2.5-7B-Instruct")
        .expect("the shipped Qwen asset verifies")
        .expect("registered");
    let prose: serde_json::Map<String, Value> = (1..=24)
        .map(|index| {
            (
                format!("field_name_number_{index:02}"),
                json!({"type": "string", "description": format!("The value recorded for column {index} of the report")}),
            )
        })
        .collect();
    let terse: serde_json::Map<String, Value> = ('a'..='x')
        .map(|key| {
            (
                key.to_string(),
                json!({"type": "string", "enum": ["x", "y", "z"], "default": "x"}),
            )
        })
        .collect();
    let mut shapes: Vec<(&str, Value)> = Vec::new();
    for (label, properties) in [("prose-heavy schema", prose), ("terse schema", terse)] {
        let mut tools = chat_body(KNOWN_MODEL);
        tools["tools"] = json!([{
            "type": "function",
            "function": {
                "name": "submit_report",
                "description": "Submit the weekly report with every column filled in",
                "parameters": {"type": "object", "properties": properties, "required": []}
            }
        }]);
        tools["max_tokens"] = json!(1);
        shapes.push((label, tools));
    }
    let mut code = chat_body(KNOWN_MODEL);
    code["messages"] = json!([{"role": "user", "content": "function f(a,b){const c=a+b;for(let i=0;i<c;i++){if(i%2===0){console.log(i,a[i],b[i]);}}return c*a/b;}".repeat(12)}]);
    shapes.push(("code as the prompt", code));
    let mut log = chat_body(KNOWN_MODEL);
    log["messages"] = json!([{"role": "user", "content": r#"{"ts":"2026-12-27T10:00:00Z","lvl":"info","svc":"gw","req":"r_01","status":200,"ms":12}"#.repeat(12)}]);
    shapes.push(("a pasted JSON log", log));
    let mut ratios = Vec::new();
    for (label, body) in &shapes {
        let chars = tributary_recount::character_count_forwarded_prompt(body);
        let qwen_count =
            tributary_recount::try_count_forwarded_prompt(&qwen, body).expect("count") as i64;
        let ratio = qwen_count as f64 / chars as f64;
        eprintln!(
            "L2 {label}: characters/4 = {chars}, Qwen tokens = {qwen_count}, ratio {ratio:.2}"
        );
        ratios.push((*label, ratio));
    }
    fn ratio_of(ratios: &[(&str, f64)], label: &str) -> f64 {
        ratios
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, ratio)| *ratio)
            .expect(label)
    }
    let prose = ratio_of(&ratios, "prose-heavy schema");
    let terse = ratio_of(&ratios, "terse schema");
    let code = ratio_of(&ratios, "code as the prompt");
    let log = ratio_of(&ratios, "a pasted JSON log");
    assert!(prose < 1.0, "{ratios:?}");
    assert!(terse > 1.1 && code > 1.5 && log > 2.0, "{ratios:?}");

    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion("alpha", 200, 1)),
            RawAnswer::json(raw_completion("alpha", 200, 1)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, 20_000).await;
        token_limit(&app, &token, &stack.key_id, 150).await;
        let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}: the under-reserved request is admitted: {response}",
            td.name
        );
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["prompt_tokens"], 200, "{event}");
        assert_eq!(event["completion_tokens"], 1, "{event}");
        assert_eq!(event["cost_micros"], 201 * PRICE, "{event}");
        let position = wait_position(&td.pool, &stack, 20_000, 0).await;
        assert_eq!(
            (position.0, position.1),
            (20_000, 0),
            "{}: the depositor served 30,150 micros and is paid to the contribution",
            td.name
        );
        assert_eq!(
            usage_window_tokens(&app, &token, &stack).await,
            201,
            "{}",
            td.name
        );
        let (status, refused) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "{}: {refused}",
            td.name
        );
    }
}

// L7 (not confirmed, with the drift): the two fixtures moved from 0 to 1 still reserve what their sentences need — sentence 11's second request admits at 14 + 7 ≤ 21 and sentence 43's character prompt of 100 is not capped at 101 — but their leading comment lines still cite "zero is refused since the ruling of 23 December", a ruling withdrawn on 27 December.
#[test]
fn obs_c9_l7_the_two_moved_fixtures_still_carry_their_sentences_and_cite_a_withdrawn_ruling() {
    let mut body = chat_body(KNOWN_MODEL);
    body["max_tokens"] = json!(1);
    let estimate = tributary_gateway::quota::estimate_tokens(&body);
    assert_eq!(estimate, 7);
    assert!(
        14 + estimate <= 21 && 17 + estimate > 21,
        "the fixture still separates the gateway count from the supplier's"
    );
    let mut parts = chat_body("m16-unregistered");
    parts["max_tokens"] = json!(1);
    parts["messages"] =
        json!([{"role": "user", "content": [{"type": "text", "text": "a".repeat(400)}]}]);
    assert_eq!(tributary_gateway::quota::estimate_tokens(&parts), 101);
    assert_eq!(tributary_recount::character_count_prompt(&parts), 100);

    let suite = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m16_doctrine.rs"),
    )
    .expect("m16_doctrine.rs");
    for (anchor, next, fixture) in [
        (
            "async fn the_quota_settle_and_the_ledgers_attributed_burn",
            "// 12 ",
            "\"max_tokens\"] = json!(1)",
        ),
        (
            "async fn the_reserve_estimate_uses_the_character_rule_of_r24",
            "// 44 ",
            "\"max_tokens\": 1",
        ),
    ] {
        let start = suite.find(anchor).expect("sentence");
        let end = suite[start..]
            .find(next)
            .map(|offset| start + offset)
            .expect("next sentence");
        assert!(
            suite[start..end].contains(fixture),
            "{anchor}: the fixture is no longer 1"
        );
        let comment_start = suite[..start].rfind("\n// ").expect("leading comment") + 1;
        assert!(
            suite[comment_start..start].contains("zero is refused since the ruling of 23 December"),
            "{anchor}: the stale citation is gone"
        );
    }
    let mut zero = chat_body(KNOWN_MODEL);
    zero["max_tokens"] = json!(0);
    assert_eq!(
        tributary_gateway::quota::validate_completion_limits(&zero),
        Ok(()),
        "R-a is withdrawn: zero is accepted again"
    );
}
