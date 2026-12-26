mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::future::IntoFuture;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::chart::{AccountCode, OwnerKind};
use tributary_ledger::{Ledger, SqlLedger};

/// The supplier completion-count mismatch tolerance defaults to two percent.
const DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT: i64 = 2;
const WORD_TOKENIZER_ID: &str = "m16-word-v1";
const KNOWN_MODEL: &str = "m16-word";
const NON_REASONING_MODEL: &str = "m16-word-nonreasoning";
const UNKNOWN_MODEL: &str = "m16-unregistered";
const CORRUPT_MODEL: &str = "m16-corrupt";
const MISSING_MODEL: &str = "m16-missing";
const PRICE_MICROS_PER_TOKEN: i64 = 150;

#[derive(Clone)]
struct Answer {
    text: String,
    usage: Option<(i64, i64)>,
    delay_before_usage_ms: u64,
    tool_calls: Vec<(String, String)>,
    reasoning_tokens: Option<i64>,
    reasoning_content: Option<String>,
}

impl Answer {
    fn new(text: &str, usage: Option<(i64, i64)>) -> Self {
        Self {
            text: text.to_string(),
            usage,
            delay_before_usage_ms: 0,
            tool_calls: Vec::new(),
            reasoning_tokens: None,
            reasoning_content: None,
        }
    }

    fn delayed_usage(mut self, delay_ms: u64) -> Self {
        self.delay_before_usage_ms = delay_ms;
        self
    }

    fn with_tool_call(mut self, name: &str, arguments: &str) -> Self {
        self.tool_calls
            .push((name.to_string(), arguments.to_string()));
        self
    }

    fn with_declared_reasoning(mut self, tokens: i64) -> Self {
        self.reasoning_tokens = Some(tokens);
        self
    }

    fn with_reasoning_content(mut self, text: &str) -> Self {
        self.reasoning_content = Some(text.to_string());
        self
    }
}

struct MockState {
    answers: VecDeque<Answer>,
    captured: Arc<Mutex<Vec<Captured>>>,
}

struct Stack {
    org_id: String,
    pool_id: String,
    key_id: String,
    key_raw: String,
    depositor_id: String,
}

fn answer(text: &str, prompt: i64, completion: i64) -> Answer {
    Answer::new(text, Some((prompt, completion)))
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
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, value)
}

async fn spawn_scripted(answers: Vec<Answer>) -> MockUpstream {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(Mutex::new(MockState {
        answers: answers.into(),
        captured: captured.clone(),
    }));
    let app = axum::Router::new()
        .route(
            "/models",
            axum::routing::get(|headers: axum::http::HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                if auth == format!("Bearer {TEST_UPSTREAM_KEY}") {
                    (
                        StatusCode::OK,
                        axum::Json(json!({
                            "object": "list",
                            "data": [
                                {"id": KNOWN_MODEL, "object": "model"},
                                {"id": UNKNOWN_MODEL, "object": "model"},
                                {"id": CORRUPT_MODEL, "object": "model"},
                                {"id": MISSING_MODEL, "object": "model"}
                            ]
                        })),
                    )
                        .into_response()
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({"error": {"message": "bad key"}})),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/chat/completions",
            axum::routing::post(
                |axum::extract::State(state): axum::extract::State<Arc<Mutex<MockState>>>,
                 headers: axum::http::HeaderMap,
                 body: Bytes| async move {
                    let (answer, request) = {
                        let mut guard = state.lock().expect("mock state lock");
                        let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                        guard
                            .captured
                            .lock()
                            .expect("mock capture lock")
                            .push(Captured {
                                auth: headers
                                    .get(header::AUTHORIZATION)
                                    .and_then(|v| v.to_str().ok())
                                    .map(str::to_string),
                                body: request.clone(),
                            });
                        (
                            guard
                                .answers
                                .pop_front()
                                .unwrap_or_else(|| Answer::new("alpha", None)),
                            request,
                        )
                    };
                    let model = request["model"].as_str().unwrap_or(KNOWN_MODEL).to_string();
                    if request["stream"].as_bool().unwrap_or(false) {
                        Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "text/event-stream")
                            .body(sse_body(answer, &model))
                            .expect("stream response")
                    } else {
                        let message = if answer.tool_calls.is_empty() {
                            json!({"role": "assistant", "content": answer.text})
                        } else {
                            json!({
                                "role": "assistant",
                                "content": Value::Null,
                                "tool_calls": answer
                                    .tool_calls
                                    .iter()
                                    .enumerate()
                                    .map(|(index, (name, arguments))| {
                                        tool_call_json(index, name, arguments)
                                    })
                                    .collect::<Vec<Value>>()
                            })
                        };
                        let mut response = json!({
                            "id": "chatcmpl-m16",
                            "object": "chat.completion",
                            "model": model,
                            "choices": [{
                                "index": 0,
                                "message": message,
                                "finish_reason": "stop"
                            }]
                        });
                        if let Some((prompt_tokens, completion_tokens)) = answer.usage {
                            let mut usage = json!({
                                "prompt_tokens": prompt_tokens,
                                "completion_tokens": completion_tokens
                            });
                            if let Some(reasoning_tokens) = answer.reasoning_tokens {
                                usage["completion_tokens_details"] =
                                    json!({"reasoning_tokens": reasoning_tokens});
                            }
                            response["usage"] = usage;
                        }
                        axum::Json(response).into_response()
                    }
                },
            ),
        )
        .with_state(state);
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

fn sse_body(answer: Answer, model: &str) -> Body {
    let mut steps = VecDeque::new();
    if answer.tool_calls.is_empty() {
        if let Some(reasoning) = &answer.reasoning_content {
            steps.push_back((
                Bytes::from(sse_delta(model, json!({"reasoning_content": reasoning}))),
                0,
            ));
        }
        let midpoint = answer.text.len() / 2;
        let (first, second) = answer.text.split_at(midpoint);
        steps.push_back((Bytes::from(sse_content(model, first)), 0));
        steps.push_back((Bytes::from(sse_content(model, second)), 0));
    } else if answer.tool_calls.len() == 1 {
        let (name, arguments) = &answer.tool_calls[0];
        let (first, second) = arguments.split_at(arguments.len() / 2);
        for delta in [
            json!({
                "index": 0,
                "id": "call_m16-0",
                "type": "function",
                "function": {"name": name, "arguments": ""}
            }),
            json!({"index": 0, "function": {"arguments": first}}),
            json!({"index": 0, "function": {"arguments": second}}),
        ] {
            steps.push_back((
                Bytes::from(sse_delta(model, json!({"tool_calls": [delta]}))),
                0,
            ));
        }
    } else {
        let fragments: Vec<(&str, &str)> = answer
            .tool_calls
            .iter()
            .map(|(_, arguments)| arguments.split_at(arguments.len() / 2))
            .collect();
        for (index, (name, _)) in answer.tool_calls.iter().enumerate() {
            let delta = json!({
                "index": index,
                "id": format!("call_m16-{index}"),
                "type": "function",
                "function": {"name": name, "arguments": fragments[index].0}
            });
            steps.push_back((
                Bytes::from(sse_delta(model, json!({"tool_calls": [delta]}))),
                0,
            ));
        }
        for (index, (_, second)) in fragments.iter().enumerate() {
            let delta = json!({"index": index, "function": {"arguments": second}});
            steps.push_back((
                Bytes::from(sse_delta(model, json!({"tool_calls": [delta]}))),
                0,
            ));
        }
    }
    if let Some((prompt_tokens, completion_tokens)) = answer.usage {
        let details = answer
            .reasoning_tokens
            .map(|tokens| {
                format!(",\"completion_tokens_details\":{{\"reasoning_tokens\":{tokens}}}")
            })
            .unwrap_or_default();
        steps.push_back((
            Bytes::from(format!(
                "data: {{\"id\":\"m16\",\"object\":\"chat.completion.chunk\",\"model\":\"{model}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":{prompt_tokens},\"completion_tokens\":{completion_tokens}{details}}}}}\n\n"
            )),
            answer.delay_before_usage_ms,
        ));
    }
    steps.push_back((Bytes::from("data: [DONE]\n\n"), 0));
    Body::from_stream(futures_util::stream::unfold(
        steps,
        |mut steps| async move {
            let (bytes, delay_ms) = steps.pop_front()?;
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            Some((Ok::<Bytes, Infallible>(bytes), steps))
        },
    ))
}

fn tool_call_json(index: usize, name: &str, arguments: &str) -> Value {
    json!({
        "id": format!("call_m16-{index}"),
        "type": "function",
        "function": {"name": name, "arguments": arguments}
    })
}

fn sse_content(model: &str, content: &str) -> String {
    format!(
        "data: {{\"id\":\"m16\",\"object\":\"chat.completion.chunk\",\"model\":\"{model}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{}}}}}]}}\n\n",
        serde_json::to_string(content).expect("content JSON")
    )
}

fn sse_delta(model: &str, delta: Value) -> String {
    format!(
        "data: {{\"id\":\"m16\",\"object\":\"chat.completion.chunk\",\"model\":\"{model}\",\"choices\":[{{\"index\":0,\"delta\":{delta}}}]}}\n\n"
    )
}

async fn bootstrap_admin_and_login(pool: &db::Db, app: &axum::Router) -> String {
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
) -> Stack {
    provision_root_with_contribution(app, token, mock, models, 1_000_000_000_i64).await
}

async fn provision_root_with_contribution(
    app: &axum::Router,
    token: &str,
    mock: &MockUpstream,
    models: &[&str],
    contributed_micros: i64,
) -> Stack {
    let (status, org) = call(
        app,
        api(
            "POST",
            "/api/v1/orgs",
            token,
            Some(&json!({"name": "M16 Doctrine", "slug": format!("m16-{}", db::new_id())})),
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
                "name": "M16 Recount",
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
    let (key_id, key_raw, _) = issue_key(app, token, &org_id, &pool_id).await;
    Stack {
        org_id,
        pool_id,
        key_id,
        key_raw,
        depositor_id,
    }
}

async fn issue_key(
    app: &axum::Router,
    token: &str,
    org_id: &str,
    pool_id: &str,
) -> (String, String, String) {
    let email = format!("m16-{}@trib.test", db::new_id());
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
    (
        key["id"].as_str().expect("key id").to_string(),
        key["raw"].as_str().expect("raw key").to_string(),
        user_id,
    )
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
    wait_new_event_opt(app, token, stack, before, 100)
        .await
        .expect("new usage event did not land")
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

fn has_flag(event: &Value, flag: &str) -> bool {
    event["recount_flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|candidate| candidate == flag))
}

fn completion_is_outside_tolerance(gateway: i64, supplier: i64) -> bool {
    (gateway - supplier).abs() * 100 > gateway * DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT
}

fn repeated_words(count: usize) -> String {
    vec!["alpha"; count].join(" ")
}

fn word_count(text: &str) -> i64 {
    text.split_whitespace().count() as i64
}

fn message_word_count(message: &Value) -> i64 {
    let content = &message["content"];
    if let Some(text) = content.as_str() {
        return word_count(text);
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "text")
        .map(|part| word_count(part["text"].as_str().expect("text part")))
        .sum()
}

async fn positions(app: &axum::Router, token: &str, pool_id: &str) -> Vec<Value> {
    let (status, body) = call(
        app,
        api(
            "GET",
            &format!("/api/v1/pools/{pool_id}/bucket-positions"),
            token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "positions: {body}");
    body.as_array().cloned().expect("positions array")
}

fn position_sum(rows: &[Value], depositor_id: &str, field: &str) -> i64 {
    rows.iter()
        .filter(|row| row["depositor_id"] == json!(depositor_id))
        .map(|row| row[field].as_i64().unwrap_or(0))
        .sum()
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

async fn normal_balance(
    ledger: &SqlLedger,
    code: AccountCode,
    kind: OwnerKind,
    owner: &str,
) -> i64 {
    match ledger
        .account_id(code, kind, owner)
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

fn registry() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../recount/tokenizers.toml")
}

fn registry_entry(model: &str) -> String {
    std::fs::read_to_string(registry())
        .expect("tokenizer registry")
        .split("[[models]]")
        .find(|entry| entry.contains(&format!("model_id = \"{model}\"")))
        .unwrap_or_else(|| panic!("registry entry for {model}"))
        .to_string()
}

fn registry_field(entry: &str, field: &str) -> String {
    entry
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(&format!("{field} = ")))
        .and_then(|line| line.split_once('='))
        .map(|(_, value)| value.trim().trim_matches('"').to_string())
        .unwrap_or_else(|| panic!("{field} in registry entry"))
}

fn asset_hash(entry: &str) -> String {
    let asset = registry_field(entry, "asset_path");
    let path = registry().parent().expect("registry parent").join(asset);
    format!(
        "{:x}",
        Sha256::digest(std::fs::read(path).expect("tokenizer asset"))
    )
}

fn record_mismatch(failures: &mut Vec<String>, label: &str, actual: &Value, expected: &Value) {
    if actual != expected {
        failures.push(format!("{label}: expected {expected}, got {actual}"));
    }
}

fn record_free_failure(failures: &mut Vec<String>, label: &str, event: Option<&Value>) {
    let Some(event) = event else {
        return;
    };
    record_mismatch(
        failures,
        &format!("{label} cost"),
        &event["cost_micros"],
        &json!(0),
    );
    record_mismatch(
        failures,
        &format!("{label} flags"),
        &event["recount_flags"],
        &json!([]),
    );
    let status = event["status"]
        .as_str()
        .and_then(|status| status.parse::<i64>().ok())
        .unwrap_or(0);
    if (200..300).contains(&status) {
        failures.push(format!("{label} row carries a 2xx status: {event}"));
    }
}

#[derive(Clone)]
struct RawAnswer {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    abort: bool,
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
            abort: false,
            stall: None,
            chunks: Vec::new(),
            chunk_delay_ms: 25,
        }
    }

    fn sse(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body,
            abort: false,
            stall: None,
            chunks: Vec::new(),
            chunk_delay_ms: 25,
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

    fn stalled_sse(gate: Arc<Notify>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort: false,
            stall: Some(gate),
            chunks: Vec::new(),
            chunk_delay_ms: 25,
        }
    }

    /// A stream that sends `body` once the gate opens (a live, held stream).
    fn gated_sse(gate: Arc<Notify>, body: Vec<u8>) -> Self {
        Self {
            body,
            ..Self::stalled_sse(gate)
        }
    }

    fn chunked_sse(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: Vec::new(),
            abort: false,
            stall: None,
            chunks,
            chunk_delay_ms: 25,
        }
    }

    /// A stream that forwards one chunk every `delay_ms` (a sign of life).
    fn chunked_sse_delayed(chunks: Vec<Vec<u8>>, delay_ms: u64) -> Self {
        Self {
            chunk_delay_ms: delay_ms,
            ..Self::chunked_sse(chunks)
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

    fn with_content_type(mut self, content_type: &'static str) -> Self {
        self.content_type = content_type;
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
                let body = if answer.abort {
                    Body::from_stream(futures_util::stream::unfold(
                        (answer.body, 0_u8),
                        |(body, step)| async move {
                            match step {
                                0 if !body.is_empty() => Some((
                                    Ok::<Bytes, std::io::Error>(Bytes::from(body)),
                                    (Vec::new(), 1),
                                )),
                                1 => {
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                    Some((
                                        Err(std::io::Error::new(
                                            std::io::ErrorKind::ConnectionAborted,
                                            "upstream hung up mid-body",
                                        )),
                                        (body, 2),
                                    ))
                                }
                                _ => None,
                            }
                        },
                    ))
                } else if !answer.chunks.is_empty() {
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
                } else if let Some(gate) = answer.stall {
                    let held = answer.body;
                    Body::from_stream(futures_util::stream::unfold(
                        (Some(gate), held),
                        |(gate, held)| async move {
                            let gate = gate?;
                            gate.notified().await;
                            if held.is_empty() {
                                None
                            } else {
                                Some((
                                    Ok::<Bytes, std::io::Error>(Bytes::from(held.clone())),
                                    (None, held),
                                ))
                            }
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

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024 * 1024)
        .await
        .expect("response body");
    (status, bytes.to_vec())
}

async fn spawn_gateway(app: &axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("gateway bind");
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().expect("gateway address")
    );
    tokio::spawn(axum::serve(listener, app.clone()).into_future());
    url
}

async fn call_wire(url: &str, key: &str, body: &Value) -> (StatusCode, Value) {
    let outcome = reqwest::Client::new()
        .post(url)
        .bearer_auth(key)
        .json(body)
        .send()
        .await;
    match outcome {
        Ok(response) => {
            let status = response.status();
            let bytes = response.bytes().await.expect("wire response body");
            let value = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
            (status, value)
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"transport_error": err.to_string()}),
        ),
    }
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
    let (status, body) = call(
        app,
        api(
            "POST",
            "/api/v1/auth/login",
            "",
            Some(&json!({"email": email, "password": "hunter2hunter2"})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "member login: {body}");
    body["token"].as_str().expect("member token").to_string()
}

fn raw_completion(model: &str, text: &str, prompt: i64, completion: i64) -> Vec<u8> {
    json!({
        "id": "chatcmpl-m16-round-two",
        "object": "chat.completion",
        "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion}
    })
    .to_string()
    .into_bytes()
}

fn declared_completion(text: &str, completion: i64, reasoning: i64) -> Vec<u8> {
    declared_completion_for_model(KNOWN_MODEL, text, completion, reasoning)
}

fn declared_completion_for_model(
    model: &str,
    text: &str,
    completion: i64,
    reasoning: i64,
) -> Vec<u8> {
    let mut answer: Value = serde_json::from_slice(&raw_completion(model, text, 4, completion))
        .expect("declared completion");
    answer["usage"]["completion_tokens_details"] = json!({"reasoning_tokens": reasoning});
    answer.to_string().into_bytes()
}

fn raw_sse_event(choices: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "m16-round-two", "object": "chat.completion.chunk", "model": KNOWN_MODEL, "choices": choices})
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

fn raw_usage_value_chunk(usage: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"model": KNOWN_MODEL, "choices": [], "usage": usage})
    )
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn decoded_sse_events(body: &[u8]) -> Vec<Value> {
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

async fn stored_completion_tokens(pool: &Db, event_id: &str) -> i64 {
    let sql = pool.sql("SELECT completion_tokens FROM usage_events WHERE id = ?");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(event_id)
        .fetch_one(pool.pool())
        .await
        .expect("stored completion tokens")
        .get("completion_tokens")
}

async fn wait_reserved_tokens(pool: &Db, key_id: &str, expected: i64) {
    for _ in 0..100 {
        if reserved_tokens(pool, key_id).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(reserved_tokens(pool, key_id).await, expected);
}

async fn recount_summary_row(app: &axum::Router, token: &str, stack: &Stack, model: &str) -> Value {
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

async fn usage_window_tokens(app: &axum::Router, token: &str, stack: &Stack) -> Value {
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
    summary["totals"]["tokens"].clone()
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
    let state = tributary_gateway::state::AppState {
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
    tributary_gateway::build_app(state)
        .merge(tributary_control::router(control.clone()))
        .merge(tributary_gateway::m9_api::router(control))
}

async fn insert_usage_at(pool: &Db, stack: &Stack, id: &str, ts: i64, gateway: bool) {
    let sql = pool.sql(
        "INSERT INTO usage_events \
         (id, ts, pool_key_id, user_id, pool_id, provider_key_id, model, \
          prompt_tokens, completion_tokens, cost_micros, latency_ms, status, \
          depositor_id, bucket_provider, bucket_model_family, count_source, tokenizer_id, \
          gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .bind(ts)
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
        .bind(if gateway { "gateway" } else { "supplier" })
        .bind(if gateway { WORD_TOKENIZER_ID } else { "none" })
        .bind(gateway.then_some(4_i64))
        .bind(gateway.then_some(4_i64))
        .bind(Option::<i64>::None)
        .execute(pool.pool())
        .await
        .expect("historical usage row");
}

fn normalized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

fn copy_rules(dockerfile: &str) -> Vec<(PathBuf, PathBuf)> {
    dockerfile
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("COPY "))
        .filter_map(|line| {
            let parts = line
                .split_whitespace()
                .skip(1)
                .filter(|part| !part.starts_with("--"))
                .collect::<Vec<_>>();
            (parts.len() == 2).then(|| (PathBuf::from(parts[0]), PathBuf::from(parts[1])))
        })
        .collect()
}

fn startup_log(registry_path: &Path, expected_hash: &str) -> String {
    let dir = tempfile::tempdir().expect("startup tempdir");
    let database = dir.path().join("startup.db");
    std::fs::File::create(&database).expect("startup database");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tributary-gateway"))
        .arg("serve")
        .env(
            "TRIBUTARY_DATABASE_URL",
            format!("sqlite://{}", database.display()),
        )
        .env("TRIBUTARY_MASTER_KEY", common::TEST_MASTER_HEX)
        .env("TRIBUTARY_BIND", "127.0.0.1:0")
        .env("TRIBUTARY_TOKENIZER_REGISTRY", registry_path)
        .env("RUST_LOG", "info")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gateway");
    let captured = Arc::new(Mutex::new(String::new()));
    let stdout_capture = captured.clone();
    let mut stdout = child.stdout.take().expect("startup stdout");
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut stdout, &mut bytes).expect("read startup stdout");
        stdout_capture
            .lock()
            .expect("stdout capture")
            .push_str(&String::from_utf8_lossy(&bytes));
    });
    let stderr_capture = captured.clone();
    let mut stderr = child.stderr.take().expect("startup stderr");
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut stderr, &mut bytes).expect("read startup stderr");
        stderr_capture
            .lock()
            .expect("stderr capture")
            .push_str(&String::from_utf8_lossy(&bytes));
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !captured
        .lock()
        .expect("startup capture")
        .contains(expected_hash)
        && Instant::now() < deadline
        && child.try_wait().expect("startup status").is_none()
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    child.wait().expect("startup wait");
    stdout_reader.join().expect("stdout reader");
    stderr_reader.join().expect("stderr reader");
    captured.lock().expect("startup log").clone()
}

// --- rig for sentences 38 to 46 (founder rulings 2026-12-14) -----------------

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
    let state = tributary_gateway::state::AppState {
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
    tributary_gateway::build_app(state)
        .merge(tributary_control::router(control.clone()))
        .merge(tributary_gateway::m9_api::router(control))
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

async fn position_row(pool: &Db, pool_id: &str, depositor_id: &str) -> (i64, i64, i64) {
    let sql = pool.sql(
        "SELECT burned_micros, reserved_micros, settled_burn_micros \
         FROM depositor_bucket_positions WHERE pool_id = ? AND depositor_id = ?",
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(pool_id)
        .bind(depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("bucket position");
    (
        row.get("burned_micros"),
        row.get("reserved_micros"),
        row.get("settled_burn_micros"),
    )
}

async fn wait_position(
    pool: &Db,
    stack: &Stack,
    expected_burned: i64,
    expected_reserved: i64,
) -> (i64, i64, i64) {
    let mut position = position_row(pool, &stack.pool_id, &stack.depositor_id).await;
    for _ in 0..100 {
        if position.0 == expected_burned && position.1 == expected_reserved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        position = position_row(pool, &stack.pool_id, &stack.depositor_id).await;
    }
    position
}

async fn wait_lease_counts(pool: &Db, stack: &Stack, expected: (i64, i64)) -> (i64, i64) {
    let mut counts = lease_counts(pool, &stack.pool_id).await;
    for _ in 0..100 {
        if counts == expected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        counts = lease_counts(pool, &stack.pool_id).await;
    }
    counts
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

async fn drain_holding(response: axum::response::Response) -> (Vec<u8>, Body) {
    let mut body = response.into_body();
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
    (raw, body)
}

async fn read_until(response: axum::response::Response, marker: &str) -> (Vec<u8>, Body) {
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

async fn sweep_expired_at(pool: &Db, cutoff: i64) {
    db::release_expired_reservations(pool, cutoff)
        .await
        .expect("quota expiry sweep");
    tributary_gateway::depositor_mode::release_expired_capacity(pool, cutoff)
        .await
        .expect("capacity expiry sweep");
}

async fn set_lease_heartbeat(pool: &Db, stack: &Stack, at: i64) {
    let quota =
        pool.sql("UPDATE quota_reservation_leases SET last_renewed_at = ? WHERE subject_id = ?");
    sqlx::query(sqlx::AssertSqlSafe(quota.as_str()))
        .bind(at)
        .bind(&stack.key_id)
        .execute(pool.pool())
        .await
        .expect("age quota lease");
    let capacity =
        pool.sql("UPDATE depositor_reservation_leases SET last_renewed_at = ? WHERE pool_id = ?");
    sqlx::query(sqlx::AssertSqlSafe(capacity.as_str()))
        .bind(at)
        .bind(&stack.pool_id)
        .execute(pool.pool())
        .await
        .expect("age capacity lease");
}

fn pump_log(
    mut reader: impl std::io::Read + Send + 'static,
    sink: Arc<Mutex<String>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => sink
                    .lock()
                    .expect("log sink")
                    .push_str(&String::from_utf8_lossy(&buffer[..read])),
            }
        }
    })
}

/// A real `serve` boot against a file database (a second gateway on one database).
struct GatewayProcess {
    child: std::process::Child,
    log: Arc<Mutex<String>>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

impl GatewayProcess {
    fn boot(database: &Path, extra: &[(&str, &str)]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tributary-gateway"));
        command
            .arg("serve")
            .env(
                "TRIBUTARY_DATABASE_URL",
                format!("sqlite://{}", database.display()),
            )
            .env("TRIBUTARY_MASTER_KEY", common::TEST_MASTER_HEX)
            .env("TRIBUTARY_BIND", "127.0.0.1:0")
            .env("TRIBUTARY_TOKENIZER_REGISTRY", registry())
            .env("RUST_LOG", "info")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in extra {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("spawn gateway");
        let log = Arc::new(Mutex::new(String::new()));
        let readers = vec![
            pump_log(child.stdout.take().expect("gateway stdout"), log.clone()),
            pump_log(child.stderr.take().expect("gateway stderr"), log.clone()),
        ];
        Self {
            child,
            log,
            readers,
        }
    }

    fn log(&self) -> String {
        self.log.lock().expect("gateway log").clone()
    }

    fn wait_for(&mut self, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.log().contains(needle) {
                return true;
            }
            if self.child.try_wait().ok().flatten().is_some() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn wait_exit(&mut self, timeout: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait().expect("gateway status") {
                Some(status) => return Some(status),
                None if Instant::now() >= deadline => return None,
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn finish(mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for reader in std::mem::take(&mut self.readers) {
            let _ = reader.join();
        }
        self.log()
    }
}

// 1 R4a M16 RED on main at c000104: usage JSON has no count_source or tokenizer_id and every count is relayed supplier usage.
#[tokio::test]
async fn every_usage_row_says_who_counted_the_gateway_or_the_supplier_and_with_which_tokenizer() {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer("alpha beta gamma delta", 4, 4),
            answer("epsilon zeta", 8, 9),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL, UNKNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for model in [KNOWN_MODEL, UNKNOWN_MODEL] {
            let (status, body) = call(&app, chat_req(&stack.key_raw, &chat_body(model))).await;
            assert_eq!(status, StatusCode::OK, "chat: {body}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            if model == KNOWN_MODEL {
                assert_eq!(event["count_source"], "gateway", "{event}");
                assert_eq!(event["tokenizer_id"], WORD_TOKENIZER_ID, "{event}");
            } else {
                assert_eq!(event["count_source"], "supplier", "{event}");
                assert_eq!(event["tokenizer_id"], "none", "{event}");
            }
            assert_eq!(event["model"], model, "{event}");
        }
    }
}

// 2 R4a M16 RED on main at c000104: parse_nonstream_usage accepts the supplier's 99 and no gateway_completion_tokens exists.
#[tokio::test]
async fn the_gateway_counts_the_completion_tokens_itself_from_the_exact_text_it_returned_to_the_caller_with_the_tokenizer_named_for_that_model()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("alpha beta gamma delta", 4, 99)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "chat: {response}");
        let returned_text = response["choices"][0]["message"]["content"]
            .as_str()
            .expect("returned text");
        let expected = word_count(returned_text);
        assert_eq!(expected, 4);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["gateway_completion_tokens"], expected, "{event}");
        assert_eq!(event["completion_tokens"], expected, "{event}");
        assert_eq!(event["supplier_completion_tokens"], 99, "{event}");
        assert_eq!(event["tokenizer_id"], WORD_TOKENIZER_ID, "{event}");
    }
}

// 3 R4a M16 RED on main at c000104: quota uses chars/4 only for reserve and the persisted row has no content-only gateway prompt count.
#[tokio::test]
async fn the_gateway_counts_the_prompt_tokens_itself_from_the_text_of_the_messages_it_sent_as_a_content_only_count_with_no_chat_template()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("zeta", 7, 1)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let body = json!({
            "model": KNOWN_MODEL,
            "messages": [
                {"role": "system", "content": "alpha beta"},
                {"role": "user", "content": [
                    {"type": "text", "text": "gamma delta"},
                    {"type": "image_url", "image_url": {"url": "https://invalid.test/m16.png"}},
                    {"type": "text", "text": "epsilon"}
                ]},
                {"role": "assistant", "content": "zeta eta"}
            ]
        });
        let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(status, StatusCode::OK, "chat: {response}");
        let expected = body["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .map(message_word_count)
            .sum::<i64>();
        assert_eq!(expected, 7);
        {
            let captured = mock.captured.lock().expect("capture");
            assert_eq!(captured[0].body["messages"], body["messages"]);
        }
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["gateway_prompt_tokens"], expected, "{event}");
        assert_eq!(event["prompt_tokens"], expected, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], expected, "{event}");
    }
}

// 4 R4a M16 RED on main at c000104: a supplier prompt count of 1 is persisted as truth instead of the gateway's 4 with a prompt-undercount flag.
#[tokio::test]
async fn a_suppliers_prompt_count_below_the_gateways_content_only_count_is_a_lie_the_row_is_flagged_and_the_gateways_count_stands()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("alpha beta", 1, 2)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "chat: {response}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["prompt_tokens"], 4, "{event}");
        assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
        assert_eq!(event["supplier_prompt_tokens"], 1, "{event}");
        assert!(has_flag(&event, "supplier_prompt_undercount"), "{event}");
        assert!(!has_flag(&event, "supplier_completion_mismatch"), "{event}");
    }
}

// 5 R4a M16 RED on main at c000104: supplier completion counts 97 and 103 are persisted, with no gateway 100, absolute two-percent comparison, or mismatch flag.
#[tokio::test]
async fn a_suppliers_completion_count_that_differs_from_the_gateways_by_more_than_the_tolerance_is_flagged_and_the_gateways_count_is_the_one_that_counts()
 {
    for td in test_dbs().await {
        let text = repeated_words(100);
        let mock = spawn_scripted(vec![answer(&text, 4, 97), answer(&text, 4, 103)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        assert!(completion_is_outside_tolerance(100, 97));
        assert!(completion_is_outside_tolerance(100, 103));
        let mut seen = HashSet::new();
        for supplier_count in [97, 103] {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["completion_tokens"], 100, "{event}");
            assert_eq!(event["gateway_completion_tokens"], 100, "{event}");
            assert_eq!(
                event["supplier_completion_tokens"], supplier_count,
                "{event}"
            );
            assert!(has_flag(&event, "supplier_completion_mismatch"), "{event}");
        }
    }
}

// 6 R4a M16 RED on main at c000104: at the exact two-percent boundaries supplier counts 98 and 102 remain effective and no gateway count or empty flag set exists.
#[tokio::test]
async fn within_the_tolerance_the_row_keeps_the_gateways_count_and_carries_no_flag() {
    for td in test_dbs().await {
        let text = repeated_words(100);
        let mock = spawn_scripted(vec![answer(&text, 4, 98), answer(&text, 4, 102)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        assert!(!completion_is_outside_tolerance(100, 98));
        assert!(!completion_is_outside_tolerance(100, 102));
        let mut seen = HashSet::new();
        for supplier_count in [98, 102] {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["completion_tokens"], 100, "{event}");
            assert_eq!(event["gateway_completion_tokens"], 100, "{event}");
            assert_eq!(
                event["supplier_completion_tokens"], supplier_count,
                "{event}"
            );
            assert_eq!(event["recount_flags"], json!([]), "{event}");
        }
    }
}

// 7 R4a M16 RED on main at c000104: an unregistered model has no tokenizer metadata, so supplier provenance and null gateway counts cannot be distinguished from a recount.
#[tokio::test]
async fn a_model_with_no_known_tokenizer_is_never_silently_recounted_its_rows_say_tokenizer_none_and_count_source_supplier()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("epsilon zeta", 8, 9)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL]).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(UNKNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "chat: {response}");
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["count_source"], "supplier", "{event}");
        assert_eq!(event["tokenizer_id"], "none", "{event}");
        assert_eq!(event["gateway_prompt_tokens"], Value::Null, "{event}");
        assert_eq!(event["gateway_completion_tokens"], Value::Null, "{event}");
        assert_eq!(event["prompt_tokens"], 8, "{event}");
        assert_eq!(event["completion_tokens"], 9, "{event}");
        assert_eq!(event["recount_flags"], json!([]), "{event}");
    }
}

// 8 R4a M16 RED on main at c000104: no-usage non-streaming records 0/0 while the SSE fallback counts content deltas, not tokenizer counts.
#[tokio::test]
async fn a_streamed_answer_and_an_unstreamed_answer_with_the_same_text_get_the_same_gateway_count()
{
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            Answer::new("alpha beta gamma delta", None),
            Answer::new("alpha beta gamma delta", None),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        let mut gateway_counts = Vec::new();
        for stream in [false, true] {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["gateway_completion_tokens"], 4, "{event}");
            assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
            gateway_counts.push((
                event["gateway_prompt_tokens"].clone(),
                event["gateway_completion_tokens"].clone(),
            ));
        }
        assert_eq!(gateway_counts[0], gateway_counts[1]);
    }
}

// 9 R4a M16 RED on main at c000104: no tokenizer asset is loaded or hash-checked, so the corrupt model reaches upstream and returns 200; a registered model whose asset is missing is not served (director's correction of the kickoff's shape).
#[tokio::test]
async fn tokenizer_assets_are_pinned_by_hash_and_verified_when_loaded_a_model_whose_tokenizer_fails_verification_is_not_served()
 {
    let valid = registry_entry(KNOWN_MODEL);
    let corrupt = registry_entry(CORRUPT_MODEL);
    let missing = registry_entry(MISSING_MODEL);
    assert_eq!(asset_hash(&valid), registry_field(&valid, "asset_sha256"));
    assert_ne!(
        asset_hash(&corrupt),
        registry_field(&corrupt, "asset_sha256")
    );
    let missing_path = registry()
        .parent()
        .expect("registry parent")
        .join(registry_field(&missing, "asset_path"));
    assert!(!missing_path.exists());
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("alpha", 4, 1), answer("alpha", 4, 1)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let mut failures = Vec::new();
        for model in [CORRUPT_MODEL, MISSING_MODEL] {
            let stack = provision_root(&app, &token, &mock, &[model]).await;
            mock.captured.lock().expect("capture").clear();
            let (status, response) = call(&app, chat_req(&stack.key_raw, &chat_body(model))).await;
            if status.is_success() {
                failures.push(format!("{model} was served: {response}"));
            }
            let upstream_calls = mock.captured_count();
            if upstream_calls != 0 {
                failures.push(format!("{model} reached upstream {upstream_calls} times"));
            }
            let events = usage_events(&app, &token, &stack.pool_id).await;
            if !events.is_empty() {
                failures.push(format!("{model} wrote a usage row: {events:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

// 10 R4a M16 RED on main at c000104: bytes already pass first and the row already waits for stream end, but the final row has no gateway recount or provenance.
#[tokio::test]
async fn the_recount_never_delays_the_answer_the_callers_bytes_are_sent_first_and_the_row_is_written_when_the_text_and_the_suppliers_usage_are_both_known_as_today()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![answer("alpha beta", 4, 2).delayed_usage(500)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("stream response");
        assert_eq!(response.status(), StatusCode::OK);
        let mut body = response.into_body();
        let first = tokio::time::timeout(Duration::from_millis(200), body.frame())
            .await
            .expect("first content was delayed behind recount")
            .expect("first frame")
            .expect("first frame bytes");
        let first = first.into_data().expect("first data frame");
        assert!(String::from_utf8_lossy(&first).contains("alpha"));
        let second = tokio::time::timeout(Duration::from_millis(200), body.frame())
            .await
            .expect("second content was delayed behind recount")
            .expect("second frame")
            .expect("second frame bytes");
        let second = second.into_data().expect("second data frame");
        assert!(String::from_utf8_lossy(&second).contains("beta"));
        assert!(usage_events(&app, &token, &stack.pool_id).await.is_empty());
        let rest = body.collect().await.expect("remaining stream").to_bytes();
        assert!(String::from_utf8_lossy(&rest).contains("[DONE]"));
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["gateway_completion_tokens"], 2, "{event}");
        assert_eq!(event["supplier_completion_tokens"], 2, "{event}");
        assert_eq!(event["count_source"], "gateway", "{event}");
    }
}

// 11 R4a M16 RED on main at c000104: quota settles 17 supplier tokens rather than 14 gateway tokens, so the second request is denied and burn is 2550 per request; fixture: zero is refused since the ruling of 23 December; cap 1 instead of 0; day limit moved by 1 (20 to 21), billed numbers moved by 0.
#[tokio::test]
async fn the_quota_settle_and_the_ledgers_attributed_burn_use_the_gateways_count_whenever_there_is_one()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer(&repeated_words(10), 4, 13),
            answer(&repeated_words(10), 4, 13),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut body = chat_body(KNOWN_MODEL);
        body["max_tokens"] = json!(1);
        let (status, rule) = call(
            &app,
            api(
                "POST",
                "/api/v1/quota-rules",
                &token,
                Some(&json!({
                    "subject_kind": "pool_key",
                    "subject_id": stack.key_id,
                    "period": "day",
                    "limit_tokens": 21
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "quota rule: {rule}");
        let (status, first) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(status, StatusCode::OK, "first chat: {first}");
        let (status, second) = call(&app, chat_req(&stack.key_raw, &body)).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "gateway-count settle must admit the second request: {second}"
        );
        let expected_burn = 2 * (4 + 10) * PRICE_MICROS_PER_TOKEN;
        let rows = positions(&app, &token, &stack.pool_id).await;
        assert_eq!(
            position_sum(&rows, &stack.depositor_id, "burned_micros"),
            expected_burn
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "settle: {settlement}");
        assert_eq!(
            settlement["distributable_micros"], expected_burn,
            "{settlement}"
        );
        assert_eq!(settlement["fee_micros"], 336, "{settlement}");
        let ledger = SqlLedger::new(td.pool.clone());
        let claims = normal_balance(
            &ledger,
            AccountCode::ClaimsContributed,
            OwnerKind::Depositor,
            &stack.depositor_id,
        )
        .await;
        assert_eq!(claims, 1_000_000_000 - expected_burn);
    }
}

// 12 R4a M16 RED on main at c000104: /api/v1/usage/recount-summary is 404 and no per-key/per-model gateway share or flag count is exposed.
#[tokio::test]
async fn a_per_key_and_per_model_summary_shows_the_share_of_requests_counted_by_the_gateway_and_the_flags_through_the_api()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer("alpha beta gamma delta", 4, 4),
            answer("alpha beta gamma delta", 4, 6),
            answer("epsilon zeta", 8, 9),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL, UNKNOWN_MODEL]).await;
        let (other_key_id, other_key_raw, _) =
            issue_key(&app, &token, &stack.org_id, &stack.pool_id).await;
        for (key, model) in [
            (&stack.key_raw, KNOWN_MODEL),
            (&stack.key_raw, KNOWN_MODEL),
            (&other_key_raw, UNKNOWN_MODEL),
        ] {
            let (status, response) = call(&app, chat_req(key, &chat_body(model))).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
        }
        let (status, summary) = call(
            &app,
            api(
                "GET",
                &format!("/api/v1/usage/recount-summary?pool_id={}", stack.pool_id),
                &token,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "recount summary: {summary}");
        let rows = summary["rows"].as_array().expect("summary rows");
        for (key_id, model, requests, gateway_counted, share, flagged) in [
            (&stack.key_id, KNOWN_MODEL, 2, 2, 1_000_000, 1),
            (&other_key_id, UNKNOWN_MODEL, 1, 0, 0, 0),
        ] {
            let row = rows
                .iter()
                .find(|row| row["pool_key_id"] == json!(key_id) && row["model"] == json!(model))
                .unwrap_or_else(|| panic!("summary row for {key_id} {model}: {summary}"));
            assert_eq!(row["requests"], requests, "{row}");
            assert_eq!(row["gateway_counted_requests"], gateway_counted, "{row}");
            assert_eq!(row["gateway_counted_share_ppm"], share, "{row}");
            assert_eq!(row["flagged_requests"], flagged, "{row}");
        }
    }
}

// 13 R4a M16 RED on main at c000104: 13 supplier completions price 2550 instead of 2100, and missing usage falls back to the 39300-micro reserve estimate.
#[tokio::test]
async fn the_journey_passes_through_the_public_api_only_an_upstream_that_over_reports_its_completion_tokens_by_thirty_percent_yields_a_row_with_the_gateways_lower_count_the_flag_and_the_settled_amount_on_the_gateways_count_an_upstream_that_reports_no_usage_yields_a_row_with_the_gateways_counts_and_no_estimate()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer(&repeated_words(10), 4, 13),
            Answer::new(&repeated_words(10), None),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        let mut events = Vec::new();
        for _ in 0..2 {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            events.push(event);
        }
        let mut failures = Vec::new();
        let over = &events[0];
        record_mismatch(
            &mut failures,
            "over-report effective completion",
            &over["completion_tokens"],
            &json!(10),
        );
        record_mismatch(
            &mut failures,
            "over-report gateway completion",
            &over["gateway_completion_tokens"],
            &json!(10),
        );
        record_mismatch(
            &mut failures,
            "over-report supplier completion",
            &over["supplier_completion_tokens"],
            &json!(13),
        );
        record_mismatch(
            &mut failures,
            "over-report cost",
            &over["cost_micros"],
            &json!(2_100),
        );
        if !has_flag(over, "supplier_completion_mismatch") {
            failures.push(format!("over-report missing mismatch flag: {over}"));
        }
        let missing = &events[1];
        record_mismatch(
            &mut failures,
            "missing-usage effective prompt",
            &missing["prompt_tokens"],
            &json!(4),
        );
        record_mismatch(
            &mut failures,
            "missing-usage effective completion",
            &missing["completion_tokens"],
            &json!(10),
        );
        record_mismatch(
            &mut failures,
            "missing-usage gateway prompt",
            &missing["gateway_prompt_tokens"],
            &json!(4),
        );
        record_mismatch(
            &mut failures,
            "missing-usage gateway completion",
            &missing["gateway_completion_tokens"],
            &json!(10),
        );
        record_mismatch(
            &mut failures,
            "missing-usage cost is exact rather than estimated",
            &missing["cost_micros"],
            &json!(2_100),
        );
        let rows = positions(&app, &token, &stack.pool_id).await;
        record_mismatch(
            &mut failures,
            "attributed burn",
            &json!(position_sum(&rows, &stack.depositor_id, "burned_micros")),
            &json!(4_200),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "settle: {settlement}");
        record_mismatch(
            &mut failures,
            "settled amount",
            &settlement["distributable_micros"],
            &json!(4_200),
        );
        record_mismatch(
            &mut failures,
            "settled fee",
            &settlement["fee_micros"],
            &json!(336),
        );
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

// 15 R4a M16 RED on m16/implement at f1569b4: parse_nonstream_usage and the SSE meter read only message content and delta content, so a tool call counts 0, is flagged and bills zero completion tokens.
#[tokio::test]
async fn a_tool_calls_name_and_arguments_are_text_the_caller_received_the_gateway_counts_them_as_completion_tokens()
 {
    const TOOL_NAME: &str = "get_weather";
    const TOOL_ARGUMENTS: &str = "{\"city\":\"Da Nang\"}";
    const SECOND_TOOL_NAME: &str = "get_time";
    const SECOND_TOOL_ARGUMENTS: &str = "{\"zone\":\"Asia/Bangkok\"}";
    let counted_text = format!("{TOOL_NAME} {TOOL_ARGUMENTS}");
    let two_call_text =
        format!("{TOOL_NAME} {TOOL_ARGUMENTS} {SECOND_TOOL_NAME} {SECOND_TOOL_ARGUMENTS}");
    let registry = tributary_recount::TokenizerRegistry::open_default().expect("registry");
    let tokenizer = registry
        .prepare(KNOWN_MODEL)
        .expect("prepare")
        .expect("known model");
    let expected = tokenizer.count(&counted_text) as i64;
    let two_call_expected = tokenizer.count(&two_call_text) as i64;
    assert_eq!(expected, 7);
    assert_eq!(two_call_expected, 15);
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer("", 4, 7).with_tool_call(TOOL_NAME, TOOL_ARGUMENTS),
            answer("", 4, 5).with_tool_call(TOOL_NAME, TOOL_ARGUMENTS),
            answer("", 4, 7).with_tool_call(TOOL_NAME, TOOL_ARGUMENTS),
            answer("", 4, 5).with_tool_call(TOOL_NAME, TOOL_ARGUMENTS),
            answer("", 4, two_call_expected)
                .with_tool_call(TOOL_NAME, TOOL_ARGUMENTS)
                .with_tool_call(SECOND_TOOL_NAME, SECOND_TOOL_ARGUMENTS),
            answer("", 4, two_call_expected)
                .with_tool_call(TOOL_NAME, TOOL_ARGUMENTS)
                .with_tool_call(SECOND_TOOL_NAME, SECOND_TOOL_ARGUMENTS),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (stream, supplier_completion, mismatched) in [
            (false, 7, false),
            (false, 5, true),
            (true, 7, false),
            (true, 5, true),
        ] {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let received = response.to_string();
            assert!(received.contains("tool_calls"), "{received}");
            assert!(received.contains(TOOL_NAME), "{received}");
            if !stream {
                assert_eq!(
                    response["choices"][0]["message"]["content"],
                    Value::Null,
                    "{response}"
                );
                assert_eq!(
                    response["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"],
                    TOOL_ARGUMENTS,
                    "{response}"
                );
            }
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                completion_is_outside_tolerance(expected, supplier_completion),
                mismatched,
                "{event}"
            );
            assert_eq!(event["gateway_completion_tokens"], expected, "{event}");
            assert_eq!(event["completion_tokens"], expected, "{event}");
            assert_eq!(
                event["supplier_completion_tokens"], supplier_completion,
                "{event}"
            );
            assert_eq!(
                has_flag(&event, "supplier_completion_mismatch"),
                mismatched,
                "{event}"
            );
        }
        let mut two_call_counts = Vec::new();
        for stream in [false, true] {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let received = response.to_string();
            assert!(
                received.contains(TOOL_NAME) && received.contains(SECOND_TOOL_NAME),
                "{received}"
            );
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                event["gateway_completion_tokens"], two_call_expected,
                "{event}"
            );
            assert_eq!(event["completion_tokens"], two_call_expected, "{event}");
            two_call_counts.push(event["gateway_completion_tokens"].clone());
        }
        assert_eq!(two_call_counts[0], two_call_counts[1]);
    }
}

// 16 R4a M16 RED on m16/implement at f1569b4: usage carries no declared reasoning and the meter ignores reasoning_content, so (a) is flagged as a mismatch and billed 2 and (d) counts 1 and is flagged.
#[tokio::test]
async fn reasoning_tokens_the_supplier_declares_and_the_caller_never_saw_are_taken_on_trust_and_said_so_the_gateway_checks_the_visible_text_adds_the_declared_reasoning_to_its_own_count_for_the_comparison_and_the_bill_and_marks_the_row_reasoning_declared()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer("alpha beta", 4, 12).with_declared_reasoning(10),
            answer("alpha beta", 4, 30).with_declared_reasoning(10),
            answer("alpha beta", 4, 2).with_declared_reasoning(10),
            answer("alpha", 4, 3).with_reasoning_content("one two"),
            answer("alpha beta", 4, 12).with_declared_reasoning(10),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (stream, visible, declared, reported, effective, mismatched) in [
            (false, 2, 10, 12, 12, false),
            (false, 2, 10, 30, 12, true),
            (false, 2, 10, 2, 12, true),
            (true, 3, 0, 3, 3, false),
            (true, 2, 10, 12, 12, false),
        ] {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                completion_is_outside_tolerance(visible + declared, reported),
                mismatched,
                "{event}"
            );
            assert_eq!(event["gateway_completion_tokens"], visible, "{event}");
            assert_eq!(event["completion_tokens"], effective, "{event}");
            assert_eq!(event["supplier_completion_tokens"], reported, "{event}");
            assert_eq!(
                has_flag(&event, "reasoning_declared"),
                declared > 0,
                "{event}"
            );
            assert_eq!(
                has_flag(&event, "supplier_completion_mismatch"),
                mismatched,
                "{event}"
            );
            assert_eq!(
                event["cost_micros"],
                (4 + effective) * PRICE_MICROS_PER_TOKEN,
                "{event}"
            );
        }
    }
}

// 17 R17 A-109 RED at c4036ae: a supplier prompt count above the gateway's content-only count is replaced by the gateway's count instead of remaining the billed count.
#[tokio::test]
async fn the_gateways_prompt_count_is_a_floor_the_billed_prompt_count_is_the_suppliers_unless_it_is_below_the_gateways_content_only_count_which_then_stands_and_is_flagged()
 {
    for td in test_dbs().await {
        let mock = spawn_scripted(vec![
            answer("alpha beta", 12, 2),
            answer("alpha beta", 1, 2),
            answer("alpha beta", 60, 2),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut tools = chat_body(KNOWN_MODEL);
        tools["tools"] = json!([{
            "type": "function",
            "function": {
                "name": "lookup_weather",
                "description": "Read the weather for a named city",
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}
            }
        }]);
        let mut seen = HashSet::new();
        for (body, billed_prompt, undercounted) in [
            (chat_body(KNOWN_MODEL), 12, false),
            (chat_body(KNOWN_MODEL), 4, true),
            (tools, 60, false),
        ] {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["prompt_tokens"], billed_prompt, "{event}");
            assert_eq!(event["gateway_prompt_tokens"], 4, "{event}");
            assert_eq!(
                has_flag(&event, "supplier_prompt_undercount"),
                undercounted,
                "{event}"
            );
            assert_eq!(
                event["cost_micros"],
                (billed_prompt + 2) * PRICE_MICROS_PER_TOKEN,
                "{event}"
            );
        }
    }
}

// 18 R18 A-102 RED at c4036ae: declared reasoning is unbounded, the usage JSON hides both declaration and trusted amount, and a declared-only row is absent from flagged_requests.
#[tokio::test]
async fn declared_reasoning_is_bounded_by_the_callers_limit_accepted_up_to_max_tokens_minus_the_visible_count_and_up_to_4_096_when_the_request_sets_none_above_the_bound_it_is_cut_flagged_and_counted_in_the_summary_and_the_trusted_number_is_on_the_record()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(declared_completion("alpha beta", 10, 8)),
            RawAnswer::json(declared_completion("alpha beta", 12, 10)),
            RawAnswer::json(declared_completion("alpha beta", 5_002, 5_000)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (max_tokens, declared, trusted, effective, over_limit) in [
            (Some(12), 8, 8, 10, false),
            (Some(8), 10, 6, 8, true),
            (None, 5_000, 4_096, 4_098, true),
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            if let Some(limit) = max_tokens {
                body["max_tokens"] = json!(limit);
            }
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "chat: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(event["gateway_completion_tokens"], 2, "{event}");
            assert_eq!(event["completion_tokens"], effective, "{event}");
            assert_eq!(event["declared_reasoning_tokens"], declared, "{event}");
            assert_eq!(event["trusted_reasoning_tokens"], trusted, "{event}");
            assert!(has_flag(&event, "reasoning_declared"), "{event}");
            assert_eq!(
                has_flag(&event, "reasoning_declared_over_limit"),
                over_limit,
                "{event}"
            );
            assert_eq!(
                has_flag(&event, "supplier_completion_mismatch"),
                over_limit,
                "{event}"
            );
            assert_eq!(
                event["cost_micros"],
                (4 + effective) * PRICE_MICROS_PER_TOKEN,
                "{event}"
            );
        }
        let row = recount_summary_row(&app, &token, &stack, KNOWN_MODEL).await;
        assert_eq!(row["requests"], 3, "{row}");
        assert_eq!(row["flagged_requests"], 3, "{row}");
    }
}

// 19 R19 R24 A-106 A-107: invalid supplier counts fall back to the gateway's character count, never the reserve estimate.
#[tokio::test]
async fn a_supplier_count_that_is_negative_or_absurd_is_refused_as_evidence_it_counts_as_zero_and_is_flagged_and_the_billed_count_is_the_gateways_or_the_gateways_character_count_when_there_is_none()
 {
    for td in test_dbs().await {
        let negative_mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "alpha beta", 0, 10)),
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "alpha beta", 0, -150)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &negative_mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &negative_mock, &[UNKNOWN_MODEL]).await;
        let mut request = chat_body(UNKNOWN_MODEL);
        request["max_tokens"] = json!(8);
        let (status, response) = call(&app, chat_req(&stack.key_raw, &request)).await;
        assert_eq!(status, StatusCode::OK, "honest chat: {response}");
        let honest = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        let mut seen = HashSet::from([honest["id"].as_str().expect("honest id").to_string()]);
        let (status, response) = call(&app, chat_req(&stack.key_raw, &request)).await;
        assert_eq!(status, StatusCode::OK, "negative chat: {response}");
        let negative = wait_new_event(&app, &token, &stack, &seen).await;
        assert_eq!(negative["supplier_completion_tokens"], 0, "{negative}");
        assert_eq!(
            stored_completion_tokens(&td.pool, negative["id"].as_str().expect("negative id")).await,
            0
        );
        assert!(
            has_flag(&negative, "supplier_completion_invalid"),
            "{negative}"
        );
        assert_eq!(
            negative["cost_micros"],
            9 * PRICE_MICROS_PER_TOKEN,
            "{negative}"
        );
        assert_eq!(
            usage_window_tokens(&app, &token, &stack).await,
            json!(10 + 9)
        );
        seen.clear();

        let absurd_mock = spawn_raw(vec![RawAnswer::json(raw_completion(
            UNKNOWN_MODEL,
            "alpha beta",
            0,
            1_000_000_001,
        ))])
        .await;
        let absurd_app = test_app(td.pool.clone(), &absurd_mock).await;
        let absurd_stack =
            provision_root(&absurd_app, &token, &absurd_mock, &[UNKNOWN_MODEL]).await;
        let (status, response) = call(&absurd_app, chat_req(&absurd_stack.key_raw, &request)).await;
        assert_eq!(status, StatusCode::OK, "absurd chat: {response}");
        let absurd = wait_new_event(&absurd_app, &token, &absurd_stack, &seen).await;
        assert_eq!(absurd["supplier_completion_tokens"], 0, "{absurd}");
        assert_eq!(
            stored_completion_tokens(&td.pool, absurd["id"].as_str().expect("absurd id")).await,
            0
        );
        assert!(has_flag(&absurd, "supplier_completion_invalid"), "{absurd}");
        assert_eq!(
            absurd["cost_micros"],
            9 * PRICE_MICROS_PER_TOKEN,
            "{absurd}"
        );
        assert_eq!(
            usage_window_tokens(&absurd_app, &token, &absurd_stack).await,
            json!(9)
        );

        let known_mock = spawn_raw(vec![RawAnswer::json(raw_completion(
            KNOWN_MODEL,
            "alpha beta",
            4,
            -150,
        ))])
        .await;
        let known_app = test_app(td.pool.clone(), &known_mock).await;
        let known_stack = provision_root(&known_app, &token, &known_mock, &[KNOWN_MODEL]).await;
        let known_request = chat_body(KNOWN_MODEL);
        let (status, response) =
            call(&known_app, chat_req(&known_stack.key_raw, &known_request)).await;
        assert_eq!(status, StatusCode::OK, "known-model chat: {response}");
        let known = wait_new_event(&known_app, &token, &known_stack, &HashSet::new()).await;
        assert_eq!(known["supplier_completion_tokens"], 0, "{known}");
        assert_eq!(
            stored_completion_tokens(&td.pool, known["id"].as_str().expect("known id")).await,
            0
        );
        assert!(has_flag(&known, "supplier_completion_invalid"), "{known}");
        assert_eq!(known["completion_tokens"], 2, "{known}");
        assert_eq!(known["cost_micros"], 6 * PRICE_MICROS_PER_TOKEN, "{known}");
    }
}

// 20 R20 A-113 RED at c4036ae: upstream 429 and 500 responses write prompt-charged rows, consume the token window, and leave the estimate as attributed burn.
#[tokio::test]
async fn an_upstream_error_answer_burns_nothing_a_zero_cost_row_keeps_the_status_and_no_quota_is_consumed()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(br#"{"error":{"message":"rate limited"}}"#.to_vec())
                .with_status(StatusCode::TOO_MANY_REQUESTS),
            RawAnswer::json(br#"{"error":{"message":"upstream failed"}}"#.to_vec())
                .with_status(StatusCode::INTERNAL_SERVER_ERROR),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 10_000).await;
        let mut seen = HashSet::new();
        for upstream_status in [
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, upstream_status, "{response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            assert_eq!(
                event["status"],
                upstream_status.as_u16().to_string(),
                "{event}"
            );
            assert_eq!(event["cost_micros"], 0, "{event}");
            wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
        }
        assert_eq!(usage_window_tokens(&app, &token, &stack).await, 0);
        let rows = positions(&app, &token, &stack.pool_id).await;
        assert_eq!(position_sum(&rows, &stack.depositor_id, "burned_micros"), 0);
    }
}

// 21 R21 A-110 RED at c4036ae: no build-time verifier exists and neither the installed registry environment nor the registry/assets are shipped by the Dockerfile.
#[test]
fn the_shipped_image_carries_the_registry_and_every_registered_tokenizer_asset_verified_when_the_image_is_built()
 {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("deploy/verify-tokenizer-assets.sh");
    assert!(script.is_file(), "missing {}", script.display());
    let dockerfile = std::fs::read_to_string(root.join("deploy/Dockerfile")).expect("Dockerfile");
    let entrypoint =
        std::fs::read_to_string(root.join("deploy/entrypoint.sh")).expect("entrypoint");
    let installed = Path::new("/usr/share/tributary/tokenizers/tokenizers.toml");
    assert!(
        entrypoint.contains(&format!(
            "TRIBUTARY_TOKENIZER_REGISTRY:={}",
            installed.display()
        )) && entrypoint.contains("export TRIBUTARY_TOKENIZER_REGISTRY"),
        "entrypoint must export the installed registry"
    );
    let copies = copy_rules(&dockerfile);
    let registry_source = copies
        .iter()
        .find(|(_, destination)| normalized(destination) == installed)
        .map(|(source, _)| normalized(&root.join(source)))
        .unwrap_or_else(|| panic!("Dockerfile does not install {}", installed.display()));
    let registry_text = std::fs::read_to_string(&registry_source).expect("shipped registry");
    let registry_root = registry_source.parent().expect("registry source parent");
    let installed_root = installed.parent().expect("installed registry parent");
    for entry in registry_text.split("[[models]]").skip(1) {
        let model = registry_field(entry, "model_id");
        let asset = PathBuf::from(registry_field(entry, "asset_path"));
        let source = normalized(&registry_root.join(&asset));
        assert!(
            source.is_file(),
            "{model}: missing asset {}",
            source.display()
        );
        let installed_asset = normalized(&installed_root.join(&asset));
        assert!(
            copies.iter().any(|(from, to)| {
                let from = normalized(&root.join(from));
                source
                    .strip_prefix(&from)
                    .is_ok_and(|relative| normalized(&to.join(relative)) == installed_asset)
            }),
            "{model}: Dockerfile does not copy {} to {}",
            source.display(),
            installed_asset.display()
        );
    }
    assert!(
        copies
            .iter()
            .any(|(source, _)| source == Path::new("deploy/verify-tokenizer-assets.sh")),
        "the build verifier is not copied into the image"
    );
    assert!(
        dockerfile.lines().any(|line| {
            line.trim_start().starts_with("RUN ")
                && line.contains("verify-tokenizer-assets.sh")
                && line.contains(&installed.display().to_string())
        }),
        "the image build does not verify every installed registry asset"
    );

    let fixture = tempfile::tempdir().expect("verifier fixture");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    let corrupt = b"not the pinned tokenizer".to_vec();
    std::fs::write(fixture.path().join("good.json"), &good).expect("good asset");
    std::fs::write(fixture.path().join("corrupt.json"), &corrupt).expect("corrupt asset");
    let hash = format!("{:x}", Sha256::digest(&good));
    let entry = |model: &str, asset: &str| {
        format!(
            "[[models]]\nmodel_id = \"{model}\"\ntokenizer_id = \"{model}-v1\"\nasset_path = \"{asset}\"\nasset_sha256 = \"{hash}\"\n"
        )
    };
    let good_registry = fixture.path().join("good.toml");
    let corrupt_registry = fixture.path().join("corrupt.toml");
    std::fs::write(&good_registry, entry("good", "good.json")).expect("good registry");
    std::fs::write(
        &corrupt_registry,
        format!(
            "{}{}",
            entry("good", "good.json"),
            entry("corrupt", "corrupt.json")
        ),
    )
    .expect("corrupt registry");
    let verify = |registry: &Path| {
        Command::new("sh")
            .arg(&script)
            .arg(registry)
            .output()
            .expect("run verifier")
    };
    let accepted = verify(&good_registry);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    let refused = verify(&corrupt_registry);
    assert!(
        !refused.status.success(),
        "a corrupt asset passed the build verifier"
    );
}

// 22 A-097 A-098 A-099 A-100 A-101 A-111 RED at c4036ae: several readable fields count zero, split SSE events and lossy UTF-8 vanish, response wire mismatches count zero, and choices share one tool-call slot.
#[tokio::test]
async fn every_text_field_the_caller_can_read_is_counted_on_both_paths_by_one_extractor_content_as_a_string_or_as_text_parts_tool_calls_the_legacy_function_call_a_refusal_shown_reasoning_and_an_audio_transcript_a_streamed_event_split_over_several_lines_is_one_event_an_undecodable_byte_is_read_as_the_callers_read_it_and_the_wire_format_is_taken_from_the_response()
 {
    const TEXT: &str = "alpha beta gamma delta";
    for td in test_dbs().await {
        let fields = [
            (
                "content string",
                json!({"role": "assistant", "content": TEXT}),
                json!({"content": TEXT}),
            ),
            (
                "content text parts",
                json!({"role": "assistant", "content": [
                    {"type": "text", "text": "alpha beta"},
                    {"type": "text", "text": "gamma delta"}
                ]}),
                json!({"content": [
                    {"type": "text", "text": "alpha beta"},
                    {"type": "text", "text": "gamma delta"}
                ]}),
            ),
            (
                "tool calls",
                json!({"role": "assistant", "content": null, "tool_calls": [{
                    "id": "call-m16", "type": "function",
                    "function": {"name": "alpha", "arguments": "beta gamma delta"}
                }]}),
                json!({"tool_calls": [{
                    "index": 0, "id": "call-m16", "type": "function",
                    "function": {"name": "alpha", "arguments": "beta gamma delta"}
                }]}),
            ),
            (
                "legacy function call",
                json!({"role": "assistant", "content": null, "function_call": {
                    "name": "alpha", "arguments": "beta gamma delta"
                }}),
                json!({"function_call": {"name": "alpha", "arguments": "beta gamma delta"}}),
            ),
            (
                "refusal",
                json!({"role": "assistant", "content": null, "refusal": TEXT}),
                json!({"refusal": TEXT}),
            ),
            (
                "shown reasoning",
                json!({"role": "assistant", "content": null, "reasoning_content": TEXT}),
                json!({"reasoning_content": TEXT}),
            ),
            (
                "audio transcript",
                json!({"role": "assistant", "content": null, "audio": {
                    "id": "audio-m16", "data": "AAAA", "transcript": TEXT, "expires_at": 1
                }}),
                json!({"audio": {"transcript": TEXT}}),
            ),
        ];
        let mut legs = Vec::new();
        for (label, message, delta) in fields {
            let unstreamed = json!({
                "id": "chatcmpl-m16-fields", "object": "chat.completion", "model": KNOWN_MODEL,
                "choices": [{"index": 0, "message": message, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 4, "completion_tokens": 4}
            });
            legs.push((
                format!("{label} unstreamed"),
                false,
                RawAnswer::json(unstreamed.to_string().into_bytes()),
            ));
            legs.push((
                format!("{label} streamed"),
                true,
                RawAnswer::sse(
                    format!(
                        "{}{}{}",
                        raw_sse_event(json!([{"index": 0, "delta": delta}])),
                        raw_usage_chunk(4, 4),
                        "data: [DONE]\n\n"
                    )
                    .into_bytes(),
                ),
            ));
        }
        let split_payload = json!({
            "id": "m16-split", "object": "chat.completion.chunk", "model": KNOWN_MODEL,
            "choices": [{"index": 0, "delta": {"content": TEXT}}]
        })
        .to_string();
        let split_at = split_payload.find(",\"model\"").expect("split point");
        let (first, second) = split_payload.split_at(split_at);
        legs.push((
            "one event over two data lines".into(),
            true,
            RawAnswer::sse(
                format!(
                    "data: {first}\ndata: {second}\n\n{}{}",
                    raw_usage_chunk(4, 4),
                    "data: [DONE]\n\n"
                )
                .into_bytes(),
            ),
        ));
        let mut streamed_invalid =
            b"data: {\"id\":\"m16-invalid\",\"model\":\"m16-word\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"alpha bet"
                .to_vec();
        streamed_invalid.push(0xFF);
        streamed_invalid.extend_from_slice(
            format!(
                " gamma delta\"}}}}]}}\n\n{}{}",
                raw_usage_chunk(4, 4),
                "data: [DONE]\n\n"
            )
            .as_bytes(),
        );
        legs.push((
            "lossy UTF-8 streamed".into(),
            true,
            RawAnswer::sse(streamed_invalid),
        ));
        let mut buffered_invalid = br#"{"id":"m16-invalid","model":"m16-word","choices":[{"index":0,"message":{"role":"assistant","content":"alpha bet"#
            .to_vec();
        buffered_invalid.push(0xFF);
        buffered_invalid.extend_from_slice(
            br#" gamma delta"}}],"usage":{"prompt_tokens":4,"completion_tokens":4}}"#,
        );
        legs.push((
            "lossy UTF-8 unstreamed".into(),
            false,
            RawAnswer::json(buffered_invalid),
        ));
        legs.push((
            "string stream flag answered by SSE".into(),
            false,
            RawAnswer::sse(
                format!(
                    "{}{}{}",
                    raw_content_chunk(TEXT),
                    raw_usage_chunk(4, 4),
                    "data: [DONE]\n\n"
                )
                .into_bytes(),
            ),
        ));
        legs.push((
            "stream request answered by JSON".into(),
            true,
            RawAnswer::json(raw_completion(KNOWN_MODEL, TEXT, 4, 4)),
        ));
        let two_choice_call = |choice: usize, name: &str, arguments: &str| {
            raw_sse_event(json!([{"index": choice, "delta": {"tool_calls": [{
                "index": 0, "id": format!("call-{choice}"), "type": "function",
                "function": {"name": name, "arguments": arguments}
            }]}}]))
        };
        legs.push((
            "two choices share streamed tool index zero".into(),
            true,
            RawAnswer::sse(
                format!(
                    "{}{}{}{}",
                    two_choice_call(0, "alpha", "beta"),
                    two_choice_call(1, "gamma", "delta"),
                    raw_usage_chunk(4, 4),
                    "data: [DONE]\n\n"
                )
                .into_bytes(),
            ),
        ));
        legs.push((
            "two choices share unstreamed tool index zero".into(),
            false,
            RawAnswer::json(
                json!({
                    "id": "chatcmpl-m16-two-choice", "model": KNOWN_MODEL,
                    "choices": [
                        {"index": 0, "message": {"role": "assistant", "content": null, "tool_calls": [
                            {"id": "call-0", "type": "function", "function": {"name": "alpha", "arguments": "beta"}}
                        ]}},
                        {"index": 1, "message": {"role": "assistant", "content": null, "tool_calls": [
                            {"id": "call-1", "type": "function", "function": {"name": "gamma", "arguments": "delta"}}
                        ]}}
                    ],
                    "usage": {"prompt_tokens": 4, "completion_tokens": 4}
                })
                .to_string()
                .into_bytes(),
            ),
        ));
        let mock = spawn_raw(legs.iter().map(|(_, _, answer)| answer.clone()).collect()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, streamed, _) in legs {
            let mut body = chat_body(KNOWN_MODEL);
            if label == "string stream flag answered by SSE" {
                body["stream"] = Value::String("true".into());
            } else if streamed {
                body["stream"] = Value::Bool(true);
            }
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            let visible = String::from_utf8_lossy(&raw);
            assert!(
                visible.contains("alpha") && visible.contains("delta"),
                "{label}: {visible}"
            );
            if label == "one event over two data lines" {
                let decoded = decoded_sse_events(&raw);
                assert_eq!(decoded.len(), 1, "{label}: {visible}");
                assert_eq!(
                    decoded[0]
                        .pointer("/choices/0/delta/content")
                        .and_then(Value::as_str),
                    Some(TEXT)
                );
            }
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} gateway completion"),
                &event["gateway_completion_tokens"],
                &json!(4),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} effective completion"),
                &event["completion_tokens"],
                &json!(4),
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

// 23 A-103 A-104 A-105 RED at c4036ae: malformed stream_options panics after reserving, a metering panic pins both counters, and a broken buffered body releases only quota.
#[tokio::test]
async fn a_request_releases_both_reservations_on_every_exit_a_panic_included_and_a_malformed_field_is_refused_before_any_reserve()
 {
    for td in test_dbs().await {
        let whole = raw_completion(KNOWN_MODEL, "alpha beta", 4, 2);
        let broken = whole[..whole.len() / 2].to_vec();
        let mock = spawn_raw(vec![RawAnswer::json(broken).aborted()]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("gateway bind");
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().expect("gateway address")
        );
        tokio::spawn(axum::serve(listener, app.clone()).into_future());
        let mut malformed = stream_chat_body(KNOWN_MODEL);
        malformed["stream_options"] = Value::String("include_usage".into());
        let outcome = reqwest::Client::new()
            .post(url)
            .bearer_auth(&stack.key_raw)
            .json(&malformed)
            .send()
            .await;
        let status = outcome
            .map(|response| response.status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(status, StatusCode::BAD_REQUEST, "malformed stream_options");
        assert_eq!(mock.captured_count(), 0);
        wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
        let rows = positions(&app, &token, &stack.pool_id).await;
        assert_eq!(position_sum(&rows, &stack.depositor_id, "burned_micros"), 0);

        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{response}");
        wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
        let rows = positions(&app, &token, &stack.pool_id).await;
        assert_eq!(position_sum(&rows, &stack.depositor_id, "burned_micros"), 0);

        let dir = tempfile::tempdir().expect("panic registry tempdir");
        let panic_bytes = br#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"Whitespace"},"post_processor":{"type":"TemplateProcessing","single":[{"Sequence":{"id":"A","type_id":0}},{"Sequence":{"id":"B","type_id":0}}],"pair":[{"Sequence":{"id":"A","type_id":0}},{"Sequence":{"id":"B","type_id":0}}],"special_tokens":{}},"decoder":null,"model":{"type":"WordLevel","vocab":{"[UNK]":0,"alpha":1,"beta":2},"unk_token":"[UNK]"}}"#;
        std::fs::write(dir.path().join("panic.json"), panic_bytes).expect("panic asset");
        let registry = dir.path().join("tokenizers.toml");
        std::fs::write(
            &registry,
            format!(
                "[[models]]\nmodel_id = \"m16-panic\"\ntokenizer_id = \"m16-panic-v1\"\nasset_path = \"panic.json\"\nasset_sha256 = \"{:x}\"\n",
                Sha256::digest(panic_bytes)
            ),
        )
        .expect("panic registry");
        let opened = tributary_recount::TokenizerRegistry::open(&registry).expect("registry opens");
        let tokenizer = opened
            .prepare("m16-panic")
            .expect("panic tokenizer prepares")
            .expect("panic tokenizer registered");
        assert!(std::panic::catch_unwind(|| tokenizer.count("alpha beta")).is_err());
        let panic_mock = spawn_raw(vec![RawAnswer::json(raw_completion(
            "m16-panic",
            "alpha beta",
            2,
            2,
        ))])
        .await;
        let panic_app = app_with_registry(&td.pool, &registry).await;
        let panic_stack = provision_root(&panic_app, &token, &panic_mock, &["m16-panic"]).await;
        quota_rule(&panic_app, &token, &panic_stack.key_id, 1_000_000).await;
        let mut panic_request = chat_body("m16-panic");
        panic_request["messages"] = json!([{"role": "user", "content": "alpha beta"}]);
        let (status, response) =
            call(&panic_app, chat_req(&panic_stack.key_raw, &panic_request)).await;
        assert_eq!(status, StatusCode::OK, "panicking request: {response}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        wait_reserved_tokens(&td.pool, &panic_stack.key_id, 0).await;
        let rows = positions(&panic_app, &token, &panic_stack.pool_id).await;
        assert_eq!(
            position_sum(&rows, &panic_stack.depositor_id, "burned_micros"),
            0
        );
    }
}

// 24 A-108 RED at c4036ae: the response's foreign model name replaces the requested model on the row and becomes the summary's per-tokenizer attribution key.
#[tokio::test]
async fn a_row_keeps_the_model_that_was_requested_and_the_model_the_supplier_wrote_and_the_tokenizer_is_chosen_by_the_requested_model()
 {
    const CLAIMED_MODEL: &str = "Qwen/Qwen2.5-7B-Instruct";
    for td in test_dbs().await {
        let mock = spawn_raw(vec![RawAnswer::json(raw_completion(
            CLAIMED_MODEL,
            "alpha beta gamma delta",
            4,
            4,
        ))])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert_eq!(response["model"], CLAIMED_MODEL);
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        assert_eq!(event["model"], KNOWN_MODEL, "{event}");
        assert_eq!(event["supplier_model"], CLAIMED_MODEL, "{event}");
        assert_eq!(event["tokenizer_id"], WORD_TOKENIZER_ID, "{event}");
        assert_eq!(event["gateway_completion_tokens"], 4, "{event}");
        let row = recount_summary_row(&app, &token, &stack, KNOWN_MODEL).await;
        assert_eq!(row["requests"], 1, "{row}");
        assert_eq!(row["gateway_counted_requests"], 1, "{row}");
        assert_eq!(row["gateway_counted_share_ppm"], 1_000_000, "{row}");
    }
}

// 25 A-112 RED at c4036ae: recount-summary has no timestamp predicate, so a thirty-one-day-old row is grouped with the live thirty-day window.
#[tokio::test]
async fn the_summary_reads_a_bounded_window_of_thirty_days() {
    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let now = db::now_ms();
        insert_usage_at(
            &td.pool,
            &stack,
            &format!("m16-old-{}", db::new_id()),
            now - 31 * 86_400_000,
            false,
        )
        .await;
        insert_usage_at(
            &td.pool,
            &stack,
            &format!("m16-new-{}", db::new_id()),
            now - 29 * 86_400_000,
            true,
        )
        .await;
        let row = recount_summary_row(&app, &token, &stack, KNOWN_MODEL).await;
        assert_eq!(row["requests"], 1, "{row}");
        assert_eq!(row["gateway_counted_requests"], 1, "{row}");
        assert_eq!(row["gateway_counted_share_ppm"], 1_000_000, "{row}");
        assert_eq!(row["flagged_requests"], 0, "{row}");
    }
}

// 26 A-114 D52 RED at c4036ae: declared-only rows are not flagged in the summary and the registry hash is neither logged nor settled; buffered ordering and effective-count SQL are existing-behavior pins.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn four_pins_the_buffered_path_sends_the_callers_bytes_before_the_recount_the_effective_count_rule_holds_in_every_place_it_is_written_the_summary_counts_a_declared_reasoning_row_as_a_flag_and_the_registrys_hash_is_logged_at_startup_and_recorded_with_each_settled_root()
 {
    let registry_path = registry();
    let original_bytes = std::fs::read(&registry_path).expect("original registry");
    let original_hash = format!("{:x}", Sha256::digest(&original_bytes));
    let changed_dir = tempfile::tempdir().expect("changed registry tempdir");
    let changed_path = changed_dir.path().join("tokenizers.toml");
    let mut changed_bytes = original_bytes.clone();
    changed_bytes.extend_from_slice(b"\n# changed registry\n");
    std::fs::write(&changed_path, &changed_bytes).expect("changed registry");
    let changed_hash = format!("{:x}", Sha256::digest(&changed_bytes));
    assert_ne!(original_hash, changed_hash);
    let original_log = startup_log(&registry_path, &original_hash);
    let changed_log = startup_log(&changed_path, &changed_hash);
    let mut failures = Vec::new();
    for (label, log, expected) in [
        ("original startup", &original_log, &original_hash),
        ("changed startup", &changed_log, &changed_hash),
    ] {
        if !log.contains("tokenizer_registry") || !log.contains(expected) {
            failures.push(format!(
                "{label} did not log registry sha256 {expected}: {log}"
            ));
        }
    }

    for td in test_dbs().await {
        let default_registry =
            tributary_recount::TokenizerRegistry::open_default().expect("default registry");
        let tokenizer = default_registry
            .prepare(KNOWN_MODEL)
            .expect("prepare slow-pin tokenizer")
            .expect("known tokenizer");
        let mut words = 200_000;
        let (text, recount_time, expected_completion) = loop {
            let candidate = repeated_words(words);
            let started = Instant::now();
            let count = tokenizer.count(&candidate) as i64;
            let elapsed = started.elapsed();
            if elapsed >= Duration::from_millis(100) {
                break (candidate, elapsed, count);
            }
            words *= 2;
            assert!(
                words <= 1_600_000,
                "tokenizer was too fast to order the pin"
            );
        };
        let mock = spawn_scripted(vec![answer(&text, 4, expected_completion)]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL)))
            .await
            .expect("buffered response");
        assert_eq!(response.status(), StatusCode::OK);
        let mut body = response.into_body();
        let frame_budget = (recount_time / 3).max(Duration::from_millis(50));
        let first = tokio::time::timeout(frame_budget, body.frame())
            .await
            .expect("buffered bytes waited for the recount")
            .expect("buffered frame")
            .expect("buffered frame result");
        let first = first.into_data().expect("buffered data");
        assert!(String::from_utf8_lossy(&first).contains("alpha"));
        if !usage_events(&app, &token, &stack.pool_id).await.is_empty() {
            failures.push(format!(
                "{}: buffered row landed before the caller's bytes",
                td.name
            ));
        }
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        record_mismatch(
            &mut failures,
            "buffered recount after delivery",
            &event["gateway_completion_tokens"],
            &json!(expected_completion),
        );

        let effective_mock = spawn_raw(vec![RawAnswer::json(raw_completion(
            KNOWN_MODEL,
            &repeated_words(10),
            4,
            13,
        ))])
        .await;
        let effective_app = test_app(td.pool.clone(), &effective_mock).await;
        let effective_stack =
            provision_root(&effective_app, &token, &effective_mock, &[KNOWN_MODEL]).await;
        let mut effective_request = chat_body(KNOWN_MODEL);
        effective_request["max_tokens"] = json!(0);
        let (status, response) = call(
            &effective_app,
            chat_req(&effective_stack.key_raw, &effective_request),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "effective-count chat: {response}");
        let effective =
            wait_new_event(&effective_app, &token, &effective_stack, &HashSet::new()).await;
        assert_eq!(effective["completion_tokens"], 10, "{effective}");
        quota_rule(&effective_app, &token, &effective_stack.key_id, 15).await;
        let engine = tributary_gateway::quota::QuotaEngine::new();
        let subject = tributary_gateway::quota::QuotaSubject {
            pool_key_id: effective_stack.key_id.clone(),
            user_id: None,
            pool_id: effective_stack.pool_id.clone(),
        };
        match engine.check(&td.pool, &subject, db::now_ms()).await {
            Ok(tributary_gateway::quota::Decision::Allow) => {}
            other => failures.push(format!("{}: cheap quota check: {other:?}", td.name)),
        }
        match engine.reserve(&td.pool, &subject, 0, db::now_ms()).await {
            Ok(Ok(reservation)) => engine.release(&td.pool, &reservation).await,
            other => failures.push(format!("{}: quota reserve: {other:?}", td.name)),
        }
        record_mismatch(
            &mut failures,
            "daily effective total",
            &usage_window_tokens(&effective_app, &token, &effective_stack).await,
            &json!(14),
        );

        let declared_mock = spawn_raw(vec![RawAnswer::json(declared_completion(
            "alpha beta",
            10,
            8,
        ))])
        .await;
        let declared_app = test_app(td.pool.clone(), &declared_mock).await;
        let declared_stack =
            provision_root(&declared_app, &token, &declared_mock, &[KNOWN_MODEL]).await;
        let mut declared_request = chat_body(KNOWN_MODEL);
        declared_request["max_tokens"] = json!(12);
        let (status, response) = call(
            &declared_app,
            chat_req(&declared_stack.key_raw, &declared_request),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "declared-summary chat: {response}");
        let declared =
            wait_new_event(&declared_app, &token, &declared_stack, &HashSet::new()).await;
        assert!(
            !has_flag(&declared, "supplier_completion_mismatch"),
            "{declared}"
        );
        let summary =
            recount_summary_row(&declared_app, &token, &declared_stack, KNOWN_MODEL).await;
        record_mismatch(
            &mut failures,
            "declared row flagged in summary",
            &summary["flagged_requests"],
            &json!(1),
        );
        let (status, settlement) = settle(&declared_app, &token, &declared_stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "registry settle: {settlement}");
        record_mismatch(
            &mut failures,
            "settle response registry hash",
            &settlement["tokenizer_registry_sha256"],
            &json!(original_hash),
        );
        let sql = td.pool.sql(
            "SELECT response_json FROM settle_runs WHERE pool_id = ? ORDER BY created_at DESC LIMIT 1",
        );
        let root_record: String = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&declared_stack.pool_id)
            .fetch_one(td.pool.pool())
            .await
            .expect("settled root record")
            .get("response_json");
        let root_record: Value = serde_json::from_str(&root_record).expect("root record JSON");
        record_mismatch(
            &mut failures,
            "settled root registry hash",
            &root_record["tokenizer_registry_sha256"],
            &json!(original_hash),
        );

        let changed_app = app_with_registry(&td.pool, &changed_path).await;
        let changed_mock = spawn_raw(Vec::new()).await;
        let changed_stack =
            provision_root(&changed_app, &token, &changed_mock, &[KNOWN_MODEL]).await;
        let (status, changed_settlement) =
            settle(&changed_app, &token, &changed_stack.pool_id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "changed registry settle: {changed_settlement}"
        );
        record_mismatch(
            &mut failures,
            "changed settle response registry hash",
            &changed_settlement["tokenizer_registry_sha256"],
            &json!(changed_hash),
        );
        let changed_record: String = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&changed_stack.pool_id)
            .fetch_one(td.pool.pool())
            .await
            .expect("changed settled root record")
            .get("response_json");
        let changed_record: Value =
            serde_json::from_str(&changed_record).expect("changed root record JSON");
        record_mismatch(
            &mut failures,
            "changed settled root registry hash",
            &changed_record["tokenizer_registry_sha256"],
            &json!(changed_hash),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 27 R22 A-115 RED: a billion-token claim is billed without a ceiling or flag and tools are uncounted; the under-ceiling, image-allowance and R17-floor legs are already GREEN.
#[tokio::test]
async fn the_gateway_counts_every_text_it_forwards_tools_and_schemas_included_and_the_billed_prompt_is_the_suppliers_count_up_to_a_ceiling_the_gateways_count_plus_64_tokens_and_4_096_per_image_or_audio_part_above_the_ceiling_the_claim_is_cut_to_it_and_flagged_supplier_prompt_overcount()
 {
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 1_000_000_000, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 67, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 1_000_000_000, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4_000, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 1, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack =
            provision_root_with_contribution(&app, &token, &mock, &[KNOWN_MODEL], 400_000_000_000)
                .await;
        let tools = (0..8)
            .map(|index| {
                json!({
                    "type": "function",
                    "function": {
                        "name": format!("lookup_{index}"),
                        "description": repeated_words(20),
                        "parameters": {
                            "type": "object",
                            "properties": {"choice": {"type": "string", "enum": ["alpha beta gamma delta"]}}
                        }
                    }
                })
            })
            .collect::<Vec<_>>();
        let mut with_tools = chat_body(KNOWN_MODEL);
        with_tools["tools"] = json!(tools);
        let mut with_image = chat_body(KNOWN_MODEL);
        with_image["messages"] = json!([{
            "role": "user",
            "content": [
                {"type": "text", "text": "alpha beta gamma delta"},
                {"type": "image_url", "image_url": {"url": "https://invalid.test/m16.png"}}
            ]
        }]);
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, body, expected_prompt, overcount) in [
            ("above ceiling", chat_body(KNOWN_MODEL), 68, true),
            ("just under ceiling", chat_body(KNOWN_MODEL), 67, false),
            ("tools and schemas", with_tools, -1, true),
            ("one image allowance", with_image, 4_000, false),
            ("R17 floor", chat_body(KNOWN_MODEL), 4, false),
        ] {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            let gateway = event["forwarded_prompt_tokens"].as_i64().unwrap_or(0);
            let expected = if label == "tools and schemas" {
                if gateway < 196 {
                    failures.push(format!("{label}: gateway prompt {gateway} omits forwarded tool/schema text: {event}"));
                }
                gateway + 64
            } else {
                expected_prompt
            };
            record_mismatch(
                &mut failures,
                &format!("{label} billed prompt"),
                &event["prompt_tokens"],
                &json!(expected),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} cost"),
                &event["cost_micros"],
                &json!((expected + 2) * PRICE_MICROS_PER_TOKEN),
            );
            if has_flag(&event, "supplier_prompt_overcount") != overcount {
                failures.push(format!(
                    "{label}: overcount flag={} expected {overcount}: {event}",
                    !overcount
                ));
            }
            if label == "R17 floor" && !has_flag(&event, "supplier_prompt_undercount") {
                failures.push(format!("{label}: floor flag missing: {event}"));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 28 R23 A-119 A-126 A-127 A-128 RED: non-reasoning/multi-choice declarations are trusted, null/conflicting limits use the wrong bound, zero inflates billing, invalid limits are not 400s, and visible-over-limit metering panics; the within-bound leg is already GREEN.
#[tokio::test]
async fn declared_reasoning_is_trusted_only_for_a_model_the_registry_marks_as_a_reasoning_model_and_only_when_the_request_asks_for_one_choice_zero_means_none_a_null_limit_is_ignored_the_smaller_of_two_limits_wins_a_limit_outside_1_to_one_billion_is_refused_before_any_reserve_the_bound_is_never_negative_and_the_billed_completion_never_exceeds_the_visible_count_plus_the_bound()
 {
    for td in test_dbs().await {
        let two_choices = json!({
            "id": "m16-r23-n2", "object": "chat.completion", "model": KNOWN_MODEL,
            "choices": [
                {"index": 0, "message": {"role": "assistant", "content": "a b c d e f"}, "finish_reason": "stop"},
                {"index": 1, "message": {"role": "assistant", "content": "g h i j k l"}, "finish_reason": "stop"}
            ],
            "usage": {"prompt_tokens": 4, "completion_tokens": 16, "completion_tokens_details": {"reasoning_tokens": 4}}
        });
        let mock = spawn_raw(vec![
            RawAnswer::json(declared_completion("alpha beta", 10, 8)),
            RawAnswer::json(declared_completion_for_model(
                NON_REASONING_MODEL,
                "alpha beta",
                10,
                8,
            )),
            RawAnswer::json(declared_completion(&repeated_words(100), 102, 0)),
            RawAnswer::json(declared_completion("alpha beta", 12, 10)),
            RawAnswer::json(declared_completion("alpha beta", 22, 20)),
            RawAnswer::json(two_choices.to_string().into_bytes()),
            RawAnswer::json(declared_completion(&repeated_words(50), 102, 60)),
            RawAnswer::json(declared_completion("alpha beta", 2, 1_000_000_001)),
            RawAnswer::json(declared_completion("alpha beta gamma delta", 4, 0)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root_with_contribution(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, NON_REASONING_MODEL],
            4_000_000_000_000,
        )
        .await;
        let mut null_limit = chat_body(KNOWN_MODEL);
        null_limit["max_tokens"] = json!(10);
        null_limit["max_completion_tokens"] = Value::Null;
        let mut conflicting = chat_body(KNOWN_MODEL);
        conflicting["max_tokens"] = json!(10);
        conflicting["max_completion_tokens"] = json!(500);
        let mut several = chat_body(KNOWN_MODEL);
        several["n"] = json!(2);
        several["max_tokens"] = json!(100);
        let mut tolerance = chat_body(KNOWN_MODEL);
        tolerance["max_tokens"] = json!(100);
        let mut huge_declaration = chat_body(KNOWN_MODEL);
        huge_declaration["max_tokens"] = json!(1_000_000_000);
        let mut visible_over_limit = chat_body(KNOWN_MODEL);
        visible_over_limit["max_tokens"] = json!(1);
        let cases = vec![
            (
                "reasoning within bound",
                KNOWN_MODEL,
                chat_body(KNOWN_MODEL),
                8,
                10,
                false,
                false,
            ),
            (
                "non-reasoning model",
                NON_REASONING_MODEL,
                chat_body(NON_REASONING_MODEL),
                0,
                2,
                false,
                false,
            ),
            (
                "zero means none",
                KNOWN_MODEL,
                chat_body(KNOWN_MODEL),
                0,
                100,
                false,
                false,
            ),
            ("null ignored", KNOWN_MODEL, null_limit, 8, 10, true, false),
            (
                "smaller limit",
                KNOWN_MODEL,
                conflicting,
                8,
                10,
                true,
                false,
            ),
            ("several choices", KNOWN_MODEL, several, 0, 12, false, false),
            (
                "tolerance cannot exceed bound",
                KNOWN_MODEL,
                tolerance,
                50,
                100,
                true,
                false,
            ),
            (
                "declaration above one billion",
                KNOWN_MODEL,
                huge_declaration,
                0,
                2,
                false,
                true,
            ),
            (
                "visible above limit",
                KNOWN_MODEL,
                visible_over_limit,
                0,
                4,
                false,
                false,
            ),
        ];
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, _model, body, trusted, billed, over_limit, invalid) in cases {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event_opt(&app, &token, &stack, &seen, 100).await;
            let Some(event) = event else {
                failures.push(format!("{label}: no usage row; served request became free"));
                continue;
            };
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} trusted reasoning"),
                &json!(event["trusted_reasoning_tokens"].as_i64().unwrap_or(0)),
                &json!(trusted),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed completion"),
                &event["completion_tokens"],
                &json!(billed),
            );
            if matches!(
                label,
                "reasoning within bound"
                    | "null ignored"
                    | "smaller limit"
                    | "tolerance cannot exceed bound"
            ) && has_flag(&event, "reasoning_declared_over_limit") != over_limit
            {
                failures.push(format!("{label}: wrong over-limit flags: {event}"));
            }
            if matches!(label, "non-reasoning model" | "several choices")
                && event["recount_flags"].as_array().is_none_or(Vec::is_empty)
            {
                failures.push(format!(
                    "{label}: untrusted declaration was not flagged: {event}"
                ));
            }
            let has_invalid = event["recount_flags"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|flag| flag.as_str().is_some_and(|flag| flag.contains("invalid")));
            if invalid && !has_invalid {
                failures.push(format!("{label}: invalid-evidence flag missing: {event}"));
            }
            if label == "zero means none" || label == "visible above limit" {
                record_mismatch(
                    &mut failures,
                    &format!("{label} flags"),
                    &event["recount_flags"],
                    &json!([]),
                );
            }
        }

        let boundary_mock = spawn_raw(Vec::new()).await;
        let boundary_app = test_app(td.pool.clone(), &boundary_mock).await;
        let boundary_stack =
            provision_root(&boundary_app, &token, &boundary_mock, &[KNOWN_MODEL]).await;
        quota_rule(&boundary_app, &token, &boundary_stack.key_id, 1_000_000).await;
        let url = spawn_gateway(&boundary_app).await;
        for (field, value) in [
            ("max_tokens", json!(1_000_000_001_i64)),
            ("max_tokens", json!(i64::MAX)),
            ("max_tokens", json!(-1)),
            ("max_tokens", json!(1.5)),
            ("max_tokens", json!("10")),
            ("max_completion_tokens", json!(1_000_000_001_i64)),
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            body[field] = value;
            let before = boundary_mock.captured_count();
            let (status, response) = call_wire(&url, &boundary_stack.key_raw, &body).await;
            record_mismatch(
                &mut failures,
                &format!("{field}={} refusal", body[field]),
                &json!(status.as_u16()),
                &json!(400),
            );
            if status != StatusCode::BAD_REQUEST {
                failures.push(format!(
                    "{field}: expected 400 before reserve, got {response}"
                ));
            }
            record_mismatch(
                &mut failures,
                &format!("{field} upstream calls"),
                &json!(boundary_mock.captured_count()),
                &json!(before),
            );
            record_mismatch(
                &mut failures,
                &format!("{field} reservation"),
                &json!(reserved_tokens(&td.pool, &boundary_stack.key_id).await),
                &json!(0),
            );
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 29 R24 A-118 RED: zero/omitted/invalid usage and prompt-over-estimate fall back to the reserve (including completion -238) rather than bounded character counts; the honest supplier row is already GREEN.
#[tokio::test]
async fn without_a_tokenizer_the_gateway_still_counts_four_characters_per_token_one_per_character_of_a_script_written_in_single_characters_capped_by_the_reserve_estimate_the_estimate_is_never_a_bill_and_a_success_with_no_usage_is_flagged_supplier_usage_missing()
 {
    for td in test_dbs().await {
        let mut missing_usage: Value =
            serde_json::from_slice(&raw_completion(UNKNOWN_MODEL, "alpha beta", 0, 0))
                .expect("missing usage response");
        missing_usage
            .as_object_mut()
            .expect("object")
            .remove("usage");
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "alpha beta", 0, 0)),
            RawAnswer::json(missing_usage.to_string().into_bytes()),
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "alpha beta", 4, -1)),
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "alpha beta", 500, -1)),
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "天地玄黄", 0, 0)),
            RawAnswer::json(raw_completion(UNKNOWN_MODEL, "epsilon zeta", 8, 9)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL]).await;
        let mut capped = chat_body(UNKNOWN_MODEL);
        capped["max_tokens"] = json!(4_096);
        let mut above_estimate = chat_body(UNKNOWN_MODEL);
        above_estimate["max_tokens"] = json!(4_096);
        let mut negative_completion = chat_body(UNKNOWN_MODEL);
        negative_completion["max_tokens"] = Value::Null;
        let mut single_character = chat_body(UNKNOWN_MODEL);
        single_character["messages"] = json!([{"role": "user", "content": "天地玄黄宇宙洪荒"}]);
        single_character["max_tokens"] = json!(20);
        let cases = vec![
            ("zero usage", capped.clone(), 6, 3, 4_102),
            ("absent usage", capped, 6, 3, 4_102),
            ("invalid completion", above_estimate, 6, 3, 4_102),
            ("prompt above estimate", negative_completion, 70, 3, 262),
            ("single-character script", single_character, 8, 4, 26),
            ("honest supplier", chat_body(UNKNOWN_MODEL), 8, 9, 262),
        ];
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, body, prompt, completion, reserve_cap) in cases {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} prompt"),
                &event["prompt_tokens"],
                &json!(prompt),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} completion"),
                &event["completion_tokens"],
                &json!(completion),
            );
            if event["prompt_tokens"].as_i64().unwrap_or(0)
                + event["completion_tokens"].as_i64().unwrap_or(0)
                > reserve_cap
            {
                failures.push(format!(
                    "{label}: character bill exceeds reserve estimate {reserve_cap}: {event}"
                ));
            }
            if matches!(
                label,
                "zero usage" | "absent usage" | "single-character script"
            ) && !has_flag(&event, "supplier_usage_missing")
            {
                failures.push(format!("{label}: supplier_usage_missing absent: {event}"));
            }
            if label == "invalid completion" && !has_flag(&event, "supplier_completion_invalid") {
                failures.push(format!("{label}: invalid flag absent: {event}"));
            }
            if label == "prompt above estimate" && !has_flag(&event, "supplier_prompt_overcount") {
                failures.push(format!("{label}: overcount flag absent: {event}"));
            }
            if label == "honest supplier" {
                record_mismatch(
                    &mut failures,
                    "honest flags",
                    &event["recount_flags"],
                    &json!([]),
                );
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 30 R25 A-117 RED: disconnect/stall pins both reservations and settle pays the estimate, no 120-second idle end exists, and runtime shutdown leaves reservations behind; disconnect writes no usage row already.
#[tokio::test]
async fn a_stream_ends_when_the_client_disconnects_or_the_upstream_stays_silent_for_120_seconds_a_reservation_never_becomes_burn_without_a_usage_row_settle_pays_only_metered_burn_a_restart_releases_every_reservation_shutdown_waits_for_the_releases()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate.clone())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let mut body = stream_chat_body(KNOWN_MODEL);
        body["max_tokens"] = json!(1_000);
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &body))
            .await
            .expect("stalled stream headers");
        assert_eq!(response.status(), StatusCode::OK);
        drop(response);
        tokio::time::sleep(Duration::from_millis(250)).await;
        record_mismatch(
            &mut failures,
            "disconnect quota release",
            &json!(reserved_tokens(&td.pool, &stack.key_id).await),
            &json!(0),
        );
        let rows = positions(&app, &token, &stack.pool_id).await;
        record_mismatch(
            &mut failures,
            "disconnect bucket release",
            &json!(position_sum(&rows, &stack.depositor_id, "burned_micros")),
            &json!(0),
        );
        if !usage_events(&app, &token, &stack.pool_id).await.is_empty() {
            failures.push("disconnect wrote a usage row without metered content".to_string());
        }
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "disconnect settle: {settlement}");
        record_mismatch(
            &mut failures,
            "settle pays only metered burn",
            &settlement["distributable_micros"],
            &json!(0),
        );
        gate.notify_waiters();

        let idle_gate = Arc::new(Notify::new());
        let idle_mock = spawn_raw(vec![RawAnswer::stalled_sse(idle_gate.clone())]).await;
        let idle_app = test_app(td.pool.clone(), &idle_mock).await;
        let idle_stack = provision_root(&idle_app, &token, &idle_mock, &[KNOWN_MODEL]).await;
        quota_rule(&idle_app, &token, &idle_stack.key_id, 1_000_000).await;
        let idle = tokio::time::timeout(
            Duration::from_secs(121),
            call_bytes(
                &idle_app,
                chat_req(&idle_stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
            ),
        )
        .await;
        if idle.is_err() {
            failures.push("upstream silence for 120 seconds did not end the stream".to_string());
        }
        idle_gate.notify_waiters();
    }

    let dir = tempfile::tempdir().expect("shutdown database directory");
    let file = dir.path().join("shutdown.db");
    std::fs::File::create(&file).expect("shutdown database");
    let url = format!("sqlite://{}", file.display());
    let (key_id, pool_id, depositor_id) = tokio::task::spawn_blocking({
        let url = url.clone();
        move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("inner runtime");
            let result = runtime.block_on(async {
                let pool = Db::connect(&url).await.expect("shutdown connect");
                db::run_migrations(&pool)
                    .await
                    .expect("shutdown migrations");
                let gate = Arc::new(Notify::new());
                let mock = spawn_raw(vec![RawAnswer::stalled_sse(gate)]).await;
                let app = test_app(pool.clone(), &mock).await;
                let token = bootstrap_admin_and_login(&pool, &app).await;
                let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
                quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
                let mut body = stream_chat_body(KNOWN_MODEL);
                body["max_tokens"] = json!(1_000);
                let response = app
                    .clone()
                    .oneshot(chat_req(&stack.key_raw, &body))
                    .await
                    .expect("shutdown stream headers");
                assert_eq!(response.status(), StatusCode::OK);
                assert!(reserved_tokens(&pool, &stack.key_id).await > 0);
                (stack.key_id, stack.pool_id, stack.depositor_id)
            });
            runtime.shutdown_timeout(Duration::from_millis(50));
            result
        }
    })
    .await
    .expect("shutdown thread");
    let pool = Db::connect(&url).await.expect("restart connect");
    record_mismatch(
        &mut failures,
        "restart/shutdown quota release",
        &json!(reserved_tokens(&pool, &key_id).await),
        &json!(0),
    );
    let sql = pool.sql(
        "SELECT CAST(COALESCE(SUM(burned_micros), 0) AS BIGINT) AS b \
         FROM depositor_bucket_positions WHERE pool_id = ? AND depositor_id = ?",
    );
    let burned: i64 = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&pool_id)
        .bind(&depositor_id)
        .fetch_one(pool.pool())
        .await
        .expect("restart burned")
        .get("b");
    record_mismatch(
        &mut failures,
        "restart/shutdown bucket release",
        &json!(burned),
        &json!(0),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 31 R26 A-123 RED: summaries recompute legacy rows under the new rule, negative legacy declared reasoning is unclamped, and 0020 backfills nothing; list/cost and past-day request count already hold.
#[tokio::test]
async fn history_is_frozen_as_it_was_billed_rows_written_before_migration_0020_keep_billed_counts_that_match_their_stored_cost_and_a_past_days_totals_do_not_change_after_the_upgrade()
 {
    let insert_sql = |pool: &Db| {
        pool.sql(
            "INSERT INTO usage_events \
             (id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, \
              cost_micros, latency_ms, status, count_source, tokenizer_id, \
              gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 10, '200', ?, ?, ?, ?, ?)",
        )
    };
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let ts = db::now_ms() - 2 * 86_400_000;
        for (id, model, prompt, completion, cost, gateway_prompt, declared) in [
            (
                "m16-pre20-floor",
                KNOWN_MODEL,
                1_200_i64,
                2_i64,
                1_800_i64,
                10_i64,
                None,
            ),
            (
                "m16-pre20-negative",
                UNKNOWN_MODEL,
                4_i64,
                2_i64,
                900_i64,
                4_i64,
                Some(-500_i64),
            ),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(insert_sql(&td.pool).as_str()))
                .bind(format!("{id}-{}", db::new_id()))
                .bind(ts)
                .bind(&stack.key_id)
                .bind(&stack.pool_id)
                .bind(model)
                .bind(prompt)
                .bind(completion)
                .bind(cost)
                .bind("gateway")
                .bind("m16-word-v1")
                .bind(Some(gateway_prompt))
                .bind(Some(2_i64))
                .bind(declared)
                .execute(td.pool.pool())
                .await
                .expect("legacy usage row");
        }
        let events = usage_events(&app, &token, &stack.pool_id).await;
        let floor = events
            .iter()
            .find(|event| event["model"] == KNOWN_MODEL)
            .expect("floor row");
        record_mismatch(
            &mut failures,
            "legacy list prompt",
            &floor["prompt_tokens"],
            &json!(10),
        );
        record_mismatch(
            &mut failures,
            "legacy list completion",
            &floor["completion_tokens"],
            &json!(2),
        );
        record_mismatch(
            &mut failures,
            "legacy stored cost",
            &floor["cost_micros"],
            &json!(1_800),
        );
        let negative = events
            .iter()
            .find(|event| event["model"] == UNKNOWN_MODEL)
            .expect("negative row");
        record_mismatch(
            &mut failures,
            "legacy negative reasoning completion",
            &negative["completion_tokens"],
            &json!(2),
        );
        let (status, summary) = call(
            &app,
            api(
                "GET",
                &format!("/api/v1/usage/summary?pool_id={}&days=7", stack.pool_id),
                &token,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "history summary: {summary}");
        record_mismatch(
            &mut failures,
            "legacy summary total",
            &summary["totals"]["tokens"],
            &json!(18),
        );
        let day_start =
            tributary_common::time::period_start_ms(tributary_common::time::Period::Day, ts);
        let day = summary["days"]
            .as_array()
            .expect("history days")
            .iter()
            .find(|day| day["day_start_ms"] == json!(day_start))
            .expect("past day");
        record_mismatch(
            &mut failures,
            "legacy past-day tokens",
            &day["tokens"],
            &json!(18),
        );
        record_mismatch(
            &mut failures,
            "legacy past-day requests",
            &day["requests"],
            &json!(2),
        );
    }

    let dir = tempfile::tempdir().expect("legacy migration directory");
    let file = dir.path().join("legacy.db");
    std::fs::File::create(&file).expect("legacy database");
    let pool = Db::connect(&format!("sqlite://{}", file.display()))
        .await
        .expect("legacy connect");
    db::MIGRATIONS
        .run_to(19, pool.pool())
        .await
        .expect("migrate to 0019");
    let org_id = common::seed_org(&pool).await;
    let pool_id = common::seed_pool(&pool, &org_id, &[KNOWN_MODEL]).await;
    let (_raw, key_id) = common::seed_key(&pool, Some(&pool_id), "active", None, None).await;
    let ts = db::now_ms() - 2 * 86_400_000;
    sqlx::query(sqlx::AssertSqlSafe(insert_sql(&pool).as_str()))
        .bind(format!("m16-real-pre20-{}", db::new_id()))
        .bind(ts)
        .bind(&key_id)
        .bind(&pool_id)
        .bind(KNOWN_MODEL)
        .bind(1_200_i64)
        .bind(2_i64)
        .bind(1_800_i64)
        .bind("gateway")
        .bind("m16-word-v1")
        .bind(Some(10_i64))
        .bind(Some(2_i64))
        .bind(None::<i64>)
        .execute(pool.pool())
        .await
        .expect("real pre-0020 row");
    db::run_migrations(&pool)
        .await
        .expect("upgrade through 0020");
    let sql = pool.sql(
        "SELECT billed_prompt_tokens, billed_completion_tokens, cost_micros \
         FROM usage_events WHERE pool_key_id = ?",
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&key_id)
        .fetch_one(pool.pool())
        .await
        .expect("backfilled row");
    record_mismatch(
        &mut failures,
        "0020 backfill prompt",
        &json!(row.get::<Option<i64>, _>("billed_prompt_tokens")),
        &json!(Some(10)),
    );
    record_mismatch(
        &mut failures,
        "0020 backfill completion",
        &json!(row.get::<Option<i64>, _>("billed_completion_tokens")),
        &json!(Some(2)),
    );
    record_mismatch(
        &mut failures,
        "0020 preserves stored cost",
        &json!(row.get::<i64, _>("cost_micros")),
        &json!(1_800),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 32 R27 A-120 RED: upstream 500 consumes request quota and flags, 200 error/empty-choice bodies bill as success, and an aborted zero-token stream is a billed 200 rather than a free 502; the 500 zero-cost row is already GREEN.
#[tokio::test]
async fn a_2xx_answer_that_carries_an_error_object_or_no_choices_is_a_failure_and_burns_nothing_a_failed_request_does_not_count_against_a_request_limit_a_failed_row_carries_no_discrepancy_flags()
 {
    for td in test_dbs().await {
        let error = br#"{"error":{"message":"overloaded","type":"server_error"}}"#.to_vec();
        let empty = br#"{"id":"m16-empty","model":"m16-word","choices":[]}"#.to_vec();
        let mock = spawn_raw(vec![
            RawAnswer::json(error.clone()).with_status(StatusCode::INTERNAL_SERVER_ERROR),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::json(error),
            RawAnswer::json(empty),
            RawAnswer::sse(b": keep-alive\n\n".to_vec()).aborted(),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let (status, rule) = call(
            &app,
            api(
                "POST",
                "/api/v1/quota-rules",
                &token,
                Some(&json!({
                    "subject_kind": "pool_key", "subject_id": stack.key_id,
                    "period": "minute", "limit_requests": 1
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "request limit: {rule}");
        let mut failures = Vec::new();
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{response}");
        let failed = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        record_mismatch(&mut failures, "500 cost", &failed["cost_micros"], &json!(0));
        record_mismatch(
            &mut failures,
            "500 flags",
            &failed["recount_flags"],
            &json!([]),
        );
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        record_mismatch(
            &mut failures,
            "failed request does not consume limit_requests",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!("request after upstream 500 was denied: {response}"));
        }

        let stack2 = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (label, stream, expected_status) in [
            ("200 error object", false, 200),
            ("200 empty choices", false, 200),
            ("aborted before any token", true, 502),
        ] {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, raw) = call_bytes(&app, chat_req(&stack2.key_raw, &body)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} status"),
                &json!(status.as_u16()),
                &json!(expected_status),
            );
            assert!(!raw.is_empty(), "{label}: empty gateway response");
            if let Some(event) = wait_new_event_opt(&app, &token, &stack2, &seen, 100).await {
                seen.insert(event["id"].as_str().expect("event id").to_string());
                record_mismatch(
                    &mut failures,
                    &format!("{label} cost"),
                    &event["cost_micros"],
                    &json!(0),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} flags"),
                    &event["recount_flags"],
                    &json!([]),
                );
            }
        }
        let rows = positions(&app, &token, &stack2.pool_id).await;
        record_mismatch(
            &mut failures,
            "failed rows bucket burn",
            &json!(position_sum(&rows, &stack2.depositor_id, "burned_micros")),
            &json!(0),
        );
        record_mismatch(
            &mut failures,
            "failed rows token window",
            &usage_window_tokens(&app, &token, &stack2).await,
            &json!(0),
        );
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 33 R30 A-122 RED: no runtime verifier/derivation command or Dockerfile ENV exists, awk passes quoted-key corruption and rejects valid TOML, and the image registry is hand-written; corrupt/missing refusals pass only as unknown-command exits.
#[test]
fn the_build_verifier_is_the_gateway_itself_one_command_parses_the_registry_with_the_runtimes_parser_and_prepares_every_model_the_images_registry_is_derived_from_the_one_registry_with_the_test_fixtures_excluded_so_a_model_present_in_one_and_absent_from_the_other_cannot_exist()
 {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let binary = env!("CARGO_BIN_EXE_tributary-gateway");
    let dir = tempfile::tempdir().expect("runtime verifier fixtures");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    std::fs::write(dir.path().join("good.json"), &good).expect("good asset");
    std::fs::write(dir.path().join("corrupt.json"), b"corrupt").expect("corrupt asset");
    std::fs::create_dir(dir.path().join("sub dir")).expect("spaced directory");
    std::fs::write(dir.path().join("sub dir/good.json"), &good).expect("spaced asset");
    let hash = format!("{:x}", Sha256::digest(&good));
    let entry = |model: &str, asset: &str| {
        format!(
            "[[models]]\nmodel_id = \"{model}\"\ntokenizer_id = \"{model}-v1\"\nasset_path = \"{asset}\"\nasset_sha256 = \"{hash}\"\n"
        )
    };
    let verify = |path: &Path| {
        Command::new(binary)
            .arg("verify-tokenizers")
            .arg(path)
            .output()
            .expect("runtime verifier")
    };
    let mut failures = Vec::new();
    let quoted = dir.path().join("quoted.toml");
    std::fs::write(
        &quoted,
        format!(
            "{}\n[[models]]\nmodel_id = \"bad\"\ntokenizer_id = \"bad-v1\"\n\"asset_path\" = \"corrupt.json\"\n\"asset_sha256\" = \"{hash}\"\n",
            entry("good", "good.json")
        ),
    )
    .expect("quoted registry");
    assert!(
        tributary_recount::TokenizerRegistry::open(&quoted)
            .expect("quoted TOML")
            .prepare("bad")
            .is_err()
    );
    if verify(&quoted).status.success() {
        failures.push("runtime verifier accepted corrupt asset under quoted keys".to_string());
    }
    for (name, text) in [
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
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("valid registry");
        assert!(
            tributary_recount::TokenizerRegistry::open(&path)
                .expect(name)
                .prepare("good")
                .is_ok()
        );
        let output = verify(&path);
        if !output.status.success() {
            failures.push(format!(
                "{name}: runtime verifier refused valid TOML: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let missing = dir.path().join("missing.toml");
    std::fs::write(&missing, entry("missing", "missing.json")).expect("missing registry");
    if verify(&missing).status.success() {
        failures.push("runtime verifier accepted a missing asset".to_string());
    }

    let derived = dir.path().join("tokenizers.image.toml");
    let derive = Command::new(binary)
        .arg("verify-tokenizers")
        .arg(registry())
        .arg("--derive-image")
        .arg(&derived)
        .output()
        .expect("derive image registry");
    if !derive.status.success() {
        failures.push(format!(
            "image derivation failed: {}",
            String::from_utf8_lossy(&derive.stderr)
        ));
    }
    let derived_text = std::fs::read_to_string(&derived).unwrap_or_default();
    if derived_text.contains("m16-word")
        || derived_text.contains("m16-corrupt")
        || derived_text.contains("m16-missing")
    {
        failures.push("derived image registry contains a test fixture model".to_string());
    }
    if !derived_text.contains("Qwen/Qwen2.5-7B-Instruct") {
        failures.push("derived image registry omits the production model".to_string());
    }
    let dockerfile = std::fs::read_to_string(root.join("deploy/Dockerfile")).expect("Dockerfile");
    if !dockerfile.contains("ENV TRIBUTARY_TOKENIZER_REGISTRY") {
        failures.push("Dockerfile lacks ENV TRIBUTARY_TOKENIZER_REGISTRY".to_string());
    }
    if !dockerfile.contains("verify-tokenizers") || !dockerfile.contains("--derive-image") {
        failures
            .push("Dockerfile does not derive the image registry through the gateway".to_string());
    }
    let handwritten = root.join("crates/recount/tokenizers.image.toml");
    if handwritten.exists() {
        let text = std::fs::read_to_string(handwritten).expect("image registry");
        if !text.contains("GENERATED FROM tokenizers.toml") || text != derived_text {
            failures.push("a hand-written or stale second registry remains".to_string());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 34 R29 A-125 A-108 RED: date/case aliases fall back to supplier unflagged and model mismatches carry no flag; a declared alias returned for the canonical request is already counted without a mismatch.
#[tokio::test]
async fn the_registry_may_list_aliases_for_a_model_matched_without_regard_to_case_when_the_supplier_answers_as_a_model_that_is_neither_the_requested_one_nor_a_declared_alias_the_row_is_flagged_supplier_model_mismatch()
 {
    const DATE_ALIAS: &str = "m16-word-2026-12-11";
    const UPPER: &str = "M16-WORD";
    const UNDECLARED: &str = "m16-word-2026-12-12";
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(DATE_ALIAS, "alpha beta", 4, 1_000)),
            RawAnswer::json(raw_completion(UPPER, "alpha beta", 4, 1_000)),
            RawAnswer::json(raw_completion(UNDECLARED, "alpha beta", 4, 1_000)),
            RawAnswer::json(raw_completion("gpt-4o-mini", "alpha beta", 4, 2)),
            RawAnswer::json(raw_completion(DATE_ALIAS, "alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL, DATE_ALIAS, UPPER, UNDECLARED],
        )
        .await;
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, requested, source, completion, mismatch) in [
            ("declared date alias", DATE_ALIAS, "gateway", 2, false),
            ("case-insensitive canonical", UPPER, "gateway", 2, false),
            ("undeclared alias", UNDECLARED, "supplier", 1_000, false),
            ("foreign supplier model", KNOWN_MODEL, "gateway", 2, true),
            (
                "declared alias in response",
                KNOWN_MODEL,
                "gateway",
                2,
                false,
            ),
        ] {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(requested))).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} source"),
                &event["count_source"],
                &json!(source),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} completion"),
                &event["completion_tokens"],
                &json!(completion),
            );
            if has_flag(&event, "supplier_model_mismatch") != mismatch {
                failures.push(format!(
                    "{label}: supplier_model_mismatch expected {mismatch}: {event}"
                ));
            }
            if source == "gateway" {
                record_mismatch(
                    &mut failures,
                    &format!("{label} tokenizer"),
                    &event["tokenizer_id"],
                    &json!(WORD_TOKENIZER_ID),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} gateway count"),
                    &event["gateway_completion_tokens"],
                    &json!(2),
                );
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 35 R28 A-121 RED: object arguments/output_text/nested text/reasoning/empty names/bare CR/float indexes/lone surrogates and audio flags are mishandled; BOM, text/plain and split-multibyte forwarding/counting already hold.
#[tokio::test]
async fn the_extractor_reads_every_shape_a_caller_can_read_tool_arguments_sent_as_an_object_text_parts_of_any_type_and_nested_text_values_a_reasoning_field_an_emptied_streamed_tool_name_that_no_longer_wipes_the_name_carriage_return_line_endings_a_fractional_choice_index_and_a_lone_surrogate_escape_as_javascript_and_python_decode_it_a_byte_order_mark_or_a_stream_served_as_text_is_not_repaired_and_audio_without_a_transcript_is_flagged_answer_uncounted_and_never_guessed()
 {
    const TEXT: &str = "alpha beta gamma delta";
    let tokenizer = tributary_recount::TokenizerRegistry::open_default()
        .expect("registry")
        .prepare(KNOWN_MODEL)
        .expect("prepare")
        .expect("word tokenizer");
    let object_argument_tokens = tokenizer.count(r#"{"value":"alpha beta gamma delta"}"#);
    assert_eq!(object_argument_tokens, 8);
    for td in test_dbs().await {
        let message = |message: Value| {
            RawAnswer::json(
                json!({
                    "id": "m16-r28", "object": "chat.completion", "model": KNOWN_MODEL,
                    "choices": [{"index": 0, "message": message, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 4, "completion_tokens": 4}
                })
                .to_string()
                .into_bytes(),
            )
        };
        let streamed = |delta: Value| {
            RawAnswer::sse(
                format!(
                    "{}{}{}",
                    raw_sse_event(json!([{"index": 0, "delta": delta}])),
                    raw_usage_chunk(4, 4),
                    "data: [DONE]\n\n"
                )
                .into_bytes(),
            )
        };
        let object_args = json!({"value": TEXT});
        let empty_name = |index: usize, name: &str, arguments: &str| json!({"index": 0, "function": {"name": name, "arguments": arguments}, "id": format!("call-{index}"), "type": "function"});
        let float_messages = json!([
            {"index": 0.0, "message": {"role": "assistant", "content": null, "tool_calls": [
                {"index": 0, "function": {"name": "alpha", "arguments": "beta"}}
            ]}},
            {"index": 1.0, "message": {"role": "assistant", "content": null, "tool_calls": [
                {"index": 0, "function": {"name": "gamma", "arguments": "delta"}}
            ]}}
        ]);
        let float_json = json!({
            "id": "m16-float", "model": KNOWN_MODEL, "choices": float_messages,
            "usage": {"prompt_tokens": 4, "completion_tokens": 4}
        });
        let float_sse = format!(
            "{}{}{}{}",
            raw_sse_event(
                json!([{"index": 0.0, "delta": {"tool_calls": [{"index": 0, "function": {"name": "alpha", "arguments": "beta"}}]}}])
            ),
            raw_sse_event(
                json!([{"index": 1.0, "delta": {"tool_calls": [{"index": 0, "function": {"name": "gamma", "arguments": "delta"}}]}}])
            ),
            raw_usage_chunk(4, 4),
            "data: [DONE]\n\n"
        );
        let lone_json = format!(
            "{{\"id\":\"m16-lone\",\"object\":\"chat.completion\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"message\":{{\"role\":\"assistant\",\"content\":\"alpha beta gamma delta \\ud83d\"}},\"finish_reason\":\"stop\"}}],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}"
        );
        let lone_sse = format!(
            "data: {{\"id\":\"m16-lone\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta \\ud83d\"}}}}]}}\n\n{}data: [DONE]\n\n",
            raw_usage_chunk(4, 4)
        );
        let mut bom_json = vec![0xEF, 0xBB, 0xBF];
        bom_json.extend_from_slice(&raw_completion(KNOWN_MODEL, TEXT, 4, 4));
        let mut bom_sse = vec![0xEF, 0xBB, 0xBF];
        bom_sse.extend_from_slice(
            format!(
                "{}{}{}",
                raw_content_chunk(TEXT),
                raw_usage_chunk(4, 4),
                "data: [DONE]\n\n"
            )
            .as_bytes(),
        );
        let mut bom_sse_forwarded = vec![0xEF, 0xBB, 0xBF];
        bom_sse_forwarded.extend_from_slice(
            format!("{}{}", raw_content_chunk(TEXT), "data: [DONE]\n\n").as_bytes(),
        );
        let plain_sse = RawAnswer::sse(
            format!(
                "{}{}{}",
                raw_content_chunk(TEXT),
                raw_usage_chunk(4, 4),
                "data: [DONE]\n\n"
            )
            .into_bytes(),
        )
        .with_content_type("text/plain");
        let bare_cr = format!(
            "data: {{\"id\":\"m16-cr\",\"model\":\"{KNOWN_MODEL}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{TEXT}\"}}}}]}}\r\rdata: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\r\rdata: [DONE]\r\r"
        );
        let bare_cr_chunks = {
            let bytes = bare_cr.into_bytes();
            let split = bytes.len() / 2;
            vec![bytes[..split].to_vec(), bytes[split..].to_vec()]
        };
        let multibyte = format!(
            "{}{}{}",
            raw_content_chunk("alpha é beta gamma delta"),
            raw_usage_chunk(4, 5),
            "data: [DONE]\n\n"
        )
        .into_bytes();
        let multibyte_split = multibyte
            .windows(2)
            .position(|window| window == [0xC3, 0xA9])
            .expect("UTF-8 é")
            + 1;
        let multibyte_chunks = vec![
            multibyte[..multibyte_split].to_vec(),
            multibyte[multibyte_split..].to_vec(),
        ];
        let audio_message = json!({"role": "assistant", "content": "alpha beta", "audio": {"id": "a1", "data": "AAAA"}});
        let audio_delta = json!({"content": "alpha beta", "audio": {"id": "a1", "data": "AAAA"}});
        let mut legs = vec![
            ("object arguments buffered", false, message(json!({"role": "assistant", "content": null, "tool_calls": [{"index": 0, "function": {"arguments": object_args.clone()}}]})), object_argument_tokens, false, false),
            ("object arguments streamed", true, streamed(json!({"tool_calls": [{"index": 0, "function": {"arguments": object_args}}]})), object_argument_tokens, false, false),
            ("output_text buffered", false, message(json!({"role": "assistant", "content": [{"type": "output_text", "text": TEXT}]})), 4, false, false),
            ("output_text streamed", true, streamed(json!({"content": [{"type": "output_text", "text": TEXT}]})), 4, false, false),
            ("nested text buffered", false, message(json!({"role": "assistant", "content": [{"type": "text", "text": {"value": TEXT}}]})), 4, false, false),
            ("nested text streamed", true, streamed(json!({"content": [{"type": "text", "text": {"value": TEXT}}]})), 4, false, false),
            ("reasoning field buffered", false, message(json!({"role": "assistant", "content": null, "reasoning": TEXT})), 4, false, false),
            ("reasoning field streamed", true, streamed(json!({"reasoning": TEXT})), 4, false, false),
            ("empty tool name buffered", false, message(json!({"role": "assistant", "content": null, "tool_calls": [empty_name(0, "alpha beta gamma", ""), empty_name(1, "", "delta")]})), 4, false, false),
            ("empty tool name streamed", true, RawAnswer::sse(format!("{}{}{}{}", raw_sse_event(json!([{"index": 0, "delta": {"tool_calls": [empty_name(0, "alpha beta gamma", "")]}}])), raw_sse_event(json!([{"index": 0, "delta": {"tool_calls": [empty_name(1, "", "delta")]}}])), raw_usage_chunk(4, 4), "data: [DONE]\n\n").into_bytes()), 4, false, false),
            ("bare CR streamed", true, RawAnswer::chunked_sse(bare_cr_chunks), 4, false, false),
            ("multibyte split streamed", true, RawAnswer::chunked_sse(multibyte_chunks), 5, false, false),
            ("fractional choice buffered", false, RawAnswer::json(float_json.to_string().into_bytes()), 4, false, false),
            ("fractional choice streamed", true, RawAnswer::sse(float_sse.into_bytes()), 4, false, false),
            ("lone surrogate buffered", false, RawAnswer::json(lone_json.into_bytes()), 4, false, false),
            ("lone surrogate streamed", true, RawAnswer::sse(lone_sse.into_bytes()), 4, false, false),
            ("audio buffered", false, message(audio_message), 2, true, false),
            ("audio streamed", true, streamed(audio_delta), 2, true, false),
            ("BOM buffered", false, RawAnswer::json(bom_json), 0, false, true),
            ("BOM streamed", true, RawAnswer::sse(bom_sse), 0, false, true),
            ("text plain buffered request", false, plain_sse.clone(), 0, false, true),
            ("text plain streamed request", true, plain_sse, 0, false, true),
        ];
        let mock = spawn_raw(legs.iter().map(|leg| leg.2.clone()).collect()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for (label, stream, answer, expected, audio, exact_wire) in legs.drain(..) {
            let body = if stream {
                stream_chat_body(KNOWN_MODEL)
            } else {
                chat_body(KNOWN_MODEL)
            };
            let (status, raw) = call_bytes(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}");
            assert!(!raw.is_empty(), "{label}: empty response");
            let expected_wire = if label == "BOM streamed" {
                &bom_sse_forwarded
            } else {
                &answer.body
            };
            if exact_wire && raw != *expected_wire {
                failures.push(format!(
                    "{label}: gateway repaired or changed forwarded bytes"
                ));
            }
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} gateway completion"),
                &event["gateway_completion_tokens"],
                &json!(expected),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed completion"),
                &event["completion_tokens"],
                &json!(expected),
            );
            if audio && !has_flag(&event, "answer_uncounted") {
                failures.push(format!("{label}: answer_uncounted missing: {event}"));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 36 R23 A-116 A-119 A-126 A-128 RED: absurd limits overflow estimate_tokens, invalid shapes reach upstream, huge declarations are trusted, and visible-over-limit reconciliation panics; ruling of 23 December (R-a): zero refused.
#[tokio::test]
async fn the_boundaries_hold_a_limit_that_is_absurd_negative_fractional_or_not_a_number_is_refused_or_ignored_before_any_reserve_and_the_estimate_never_overflows_a_declared_reasoning_count_outside_0_to_one_billion_is_refused_as_evidence_a_visible_answer_longer_than_its_limit_never_panics_and_is_billed_at_the_gateways_count()
 {
    let shapes = [
        ("absent", Value::Null),
        ("null", Value::Null),
        ("negative", json!(-1)),
        ("zero", json!(0)),
        ("one billion", json!(1_000_000_000_i64)),
        ("one billion and one", json!(1_000_000_001_i64)),
        ("i64 max", json!(i64::MAX)),
        ("fractional", json!(1.5)),
        ("string", json!("10")),
        ("array", json!([])),
    ];
    let mut failures = Vec::new();
    for field in ["max_tokens", "max_completion_tokens"] {
        for (label, value) in &shapes {
            let mut body = chat_body(KNOWN_MODEL);
            if *label != "absent" {
                body[field] = value.clone();
            }
            if std::panic::catch_unwind(|| tributary_gateway::quota::estimate_tokens(&body))
                .is_err()
            {
                failures.push(format!("estimate_tokens panicked for {field} {label}"));
            }
        }
    }
    let visible = std::panic::catch_unwind(|| {
        tributary_recount::reconcile_counts(tributary_recount::RecountInput {
            supplier_prompt: 4,
            supplier_completion: 4,
            gateway_prompt: Some(4),
            gateway_completion: Some(4),
            declared_reasoning: Some(0),
            completion_limit: Some(1),
            estimate_tokens: 262,
            success: true,
        })
    });
    match visible {
        Ok(counts) => record_mismatch(
            &mut failures,
            "visible over limit billed completion",
            &json!(counts.billed_completion_tokens),
            &json!(4),
        ),
        Err(_) => {
            failures.push("visible answer over its limit panicked reconcile_counts".to_string())
        }
    }

    for td in test_dbs().await {
        let mock = spawn_raw(
            (0..20)
                .map(|_| RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root_with_contribution(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL],
            4_000_000_000_000,
        )
        .await;
        let url = spawn_gateway(&app).await;
        for field in ["max_tokens", "max_completion_tokens"] {
            for (label, value) in &shapes {
                let mut body = chat_body(KNOWN_MODEL);
                if *label != "absent" {
                    body[field] = value.clone();
                }
                let expected = if matches!(*label, "absent" | "null" | "one billion") {
                    200
                } else {
                    400
                };
                if *label == "zero" {
                    continue;
                }
                let before = mock.captured_count();
                let (status, response) = call_wire(&url, &stack.key_raw, &body).await;
                record_mismatch(
                    &mut failures,
                    &format!("{field} {label} status"),
                    &json!(status.as_u16()),
                    &json!(expected),
                );
                if expected == 400 {
                    record_mismatch(
                        &mut failures,
                        &format!("{field} {label} pre-reserve refusal"),
                        &json!(mock.captured_count()),
                        &json!(before),
                    );
                    record_mismatch(
                        &mut failures,
                        &format!("{field} {label} reservation"),
                        &json!(reserved_tokens(&td.pool, &stack.key_id).await),
                        &json!(0),
                    );
                }
                if status != StatusCode::OK && expected == 200 {
                    failures.push(format!(
                        "{field} {label}: expected served request, got {response}"
                    ));
                }
            }
        }
        let zero_stack = provision_root_with_contribution(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL],
            4_000_000_000_000,
        )
        .await;
        request_limit(&app, &token, &zero_stack.key_id, 1).await;
        for field in ["max_tokens", "max_completion_tokens"] {
            let mut body = chat_body(KNOWN_MODEL);
            body[field] = json!(0);
            let before = mock.captured_count();
            let (status, response) = call_wire(&url, &zero_stack.key_raw, &body).await;
            record_mismatch(
                &mut failures,
                &format!("{field} zero status"),
                &json!(status.as_u16()),
                &json!(400),
            );
            if !response.to_string().contains(field) {
                failures.push(format!(
                    "{field} zero error does not name the field: {response}"
                ));
            }
            record_mismatch(
                &mut failures,
                &format!("{field} zero pre-reserve refusal"),
                &json!(mock.captured_count()),
                &json!(before),
            );
            record_mismatch(
                &mut failures,
                &format!("{field} zero reservation"),
                &json!(reserved_tokens(&td.pool, &zero_stack.key_id).await),
                &json!(0),
            );
            let (_, reserved, _) =
                position_row(&td.pool, &zero_stack.pool_id, &zero_stack.depositor_id).await;
            record_mismatch(
                &mut failures,
                &format!("{field} zero bucket reservation"),
                &json!(reserved),
                &json!(0),
            );
        }
        let (status, next) = call_wire(&url, &zero_stack.key_raw, &chat_body(KNOWN_MODEL)).await;
        record_mismatch(
            &mut failures,
            "zero refusal consumes no request limit",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!("zero refusal consumed the request limit: {next}"));
        }
        let before = mock.captured_count();
        let raw = format!(
            "{{\"model\":\"{KNOWN_MODEL}\",\"messages\":[{{\"role\":\"user\",\"content\":\"alpha beta gamma delta\"}}],\"max_tokens\":10,\"max_tokens\":1000000001}}"
        );
        let repeated = reqwest::Client::new()
            .post(&url)
            .bearer_auth(&stack.key_raw)
            .header(header::CONTENT_TYPE, "application/json")
            .body(raw)
            .send()
            .await;
        let status = repeated
            .map(|response| response.status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        record_mismatch(
            &mut failures,
            "repeated limit status",
            &json!(status.as_u16()),
            &json!(400),
        );
        record_mismatch(
            &mut failures,
            "repeated limit pre-reserve refusal",
            &json!(mock.captured_count()),
            &json!(before),
        );

        let declaration_mock = spawn_raw(vec![
            RawAnswer::json(declared_completion("alpha beta", 2, -1)),
            RawAnswer::json(declared_completion("alpha beta", 2, 1_000_000_001)),
            RawAnswer::json(declared_completion("alpha beta", 2, i64::MAX)),
        ])
        .await;
        let declaration_app = test_app(td.pool.clone(), &declaration_mock).await;
        let declaration_stack =
            provision_root(&declaration_app, &token, &declaration_mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for label in [
            "negative reasoning",
            "above-billion reasoning",
            "i64-max reasoning",
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            body["max_tokens"] = json!(10);
            let (status, response) = call(
                &declaration_app,
                chat_req(&declaration_stack.key_raw, &body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&declaration_app, &token, &declaration_stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} trusted"),
                &json!(event["trusted_reasoning_tokens"].as_i64().unwrap_or(0)),
                &json!(0),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed"),
                &event["completion_tokens"],
                &json!(2),
            );
            let invalid = event["recount_flags"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|flag| flag.as_str().is_some_and(|flag| flag.contains("invalid")));
            if !invalid {
                failures.push(format!(
                    "{label}: declaration not refused as evidence: {event}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 37 A-124 pins M06 (prompt_valid=true), M07 (verifier skips missing assets), M11 (ignore max_completion_tokens), M12 (member cap uses raw counts): all four legs are GREEN on main and RED on their named mutants.
#[tokio::test]
async fn four_pins_a_negative_or_absurd_prompt_count_raises_supplier_prompt_invalid_the_verifier_refuses_a_missing_asset_file_max_completion_tokens_bounds_the_reasoning_and_the_member_cap_shown_by_get_api_v1_me_keys_uses_the_billed_counts()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", -1, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 1_000_000_001, 2)),
            RawAnswer::json(declared_completion("alpha beta", 12, 10)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, &repeated_words(10), 4, 13)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root_with_contribution(
            &app,
            &token,
            &mock,
            &[KNOWN_MODEL],
            4_000_000_000_000,
        )
        .await;
        let mut seen = HashSet::new();
        for label in ["negative prompt", "absurd prompt"] {
            let (status, response) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} supplier count"),
                &event["supplier_prompt_tokens"],
                &json!(0),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed count"),
                &event["prompt_tokens"],
                &json!(4),
            );
            if !has_flag(&event, "supplier_prompt_invalid") {
                failures.push(format!(
                    "{label}: supplier_prompt_invalid missing (M06): {event}"
                ));
            }
        }
        let mut bounded = chat_body(KNOWN_MODEL);
        bounded["max_completion_tokens"] = json!(8);
        let (status, response) = call(&app, chat_req(&stack.key_raw, &bounded)).await;
        assert_eq!(status, StatusCode::OK, "max_completion_tokens: {response}");
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(event["id"].as_str().expect("event id").to_string());
        record_mismatch(
            &mut failures,
            "M11 trusted reasoning",
            &event["trusted_reasoning_tokens"],
            &json!(6),
        );
        record_mismatch(
            &mut failures,
            "M11 billed completion",
            &event["completion_tokens"],
            &json!(8),
        );

        quota_rule(&app, &token, &stack.key_id, 1_000).await;
        let (status, response) =
            call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        assert_eq!(status, StatusCode::OK, "member cap chat: {response}");
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        record_mismatch(
            &mut failures,
            "member cap billed setup",
            &event["completion_tokens"],
            &json!(10),
        );
        let member = member_token_for_key(&td.pool, &app, &stack.key_id).await;
        let (status, keys) = call(&app, api("GET", "/api/v1/me/keys", &member, None)).await;
        assert_eq!(status, StatusCode::OK, "member keys: {keys}");
        let key = keys
            .as_array()
            .expect("member keys array")
            .iter()
            .find(|key| key["id"] == json!(stack.key_id))
            .expect("member key");
        record_mismatch(
            &mut failures,
            "M12 member cap used tokens",
            &key["cap"]["used_tokens"],
            &json!(38),
        );
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("deploy/verify-tokenizer-assets.sh");
    let dir = tempfile::tempdir().expect("missing asset pin");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    let missing = dir.path().join("missing.toml");
    std::fs::write(
        &missing,
        format!(
            "[[models]]\nmodel_id = \"missing\"\ntokenizer_id = \"missing-v1\"\nasset_path = \"missing.json\"\nasset_sha256 = \"{:x}\"\n",
            Sha256::digest(&good)
        ),
    )
    .expect("missing registry");
    let output = Command::new("sh")
        .arg(script)
        .arg(missing)
        .output()
        .expect("missing-asset verifier");
    if output.status.success() {
        failures.push("M07: verifier accepted a missing asset".to_string());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 38 R33 A-142 RED: a completed stream's response end steals the guard before the metering task settles, so burned and the settle payout are 0 while the row carries 300,600; the abandoned-stream leg is GREEN (sentence 30's rule).
#[tokio::test]
async fn the_metering_task_owns_a_streams_reservations_from_its_first_byte_to_its_settle_the_responses_end_can_only_signal_a_disconnect_and_never_releases_a_completed_stream_always_settles_so_the_buckets_burned_equals_its_usage_rows_cost_and_the_settle_pays_it()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let stream = format!(
            "{}{}data: [DONE]\n\n",
            raw_content_chunk(&repeated_words(2_000)),
            raw_usage_chunk(4, 2_000)
        );
        let mock = spawn_raw(vec![
            RawAnswer::sse(stream.into_bytes()),
            RawAnswer::stalled_sse(gate.clone()),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;

        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "completed stream status",
            &json!(status.as_u16()),
            &json!(200),
        );
        if !String::from_utf8_lossy(&raw).contains("alpha") {
            failures.push("completed stream did not deliver its answer".to_string());
        }
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        let cost = event["cost_micros"].as_i64().unwrap_or(0);
        record_mismatch(
            &mut failures,
            "completed stream row cost",
            &event["cost_micros"],
            &json!(2_004 * PRICE_MICROS_PER_TOKEN),
        );
        let mut burned = 0;
        for _ in 0..40 {
            burned = position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
                .await
                .0;
            if burned == cost {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        record_mismatch(
            &mut failures,
            "completed stream bucket burned",
            &json!(burned),
            &json!(cost),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "completed stream settle: {settlement}"
        );
        record_mismatch(
            &mut failures,
            "completed stream settle payout",
            &settlement["distributable_micros"],
            &json!(cost),
        );

        let before = usage_events(&app, &token, &stack.pool_id).await.len();
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("abandoned stream headers");
        record_mismatch(
            &mut failures,
            "abandoned stream status",
            &json!(response.status().as_u16()),
            &json!(200),
        );
        drop(response);
        tokio::time::sleep(Duration::from_millis(400)).await;
        let (quota_leases, capacity_leases) = lease_counts(&td.pool, &stack.pool_id).await;
        record_mismatch(
            &mut failures,
            "abandoned stream leases",
            &json!([quota_leases, capacity_leases]),
            &json!([0, 0]),
        );
        let (burned_after, reserved_after, _) =
            position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        record_mismatch(
            &mut failures,
            "abandoned stream reserved",
            &json!(reserved_after),
            &json!(0),
        );
        record_mismatch(
            &mut failures,
            "abandoned stream burned",
            &json!(burned_after),
            &json!(cost),
        );
        if usage_events(&app, &token, &stack.pool_id).await.len() != before {
            failures.push("an abandoned stream wrote a usage row".to_string());
        }
        gate.notify_one();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 39 R34 A-143 M04 RED: the estimate sits inside burned, so a live reservation shows as burned and a settling request is clipped by it (burned 61,600 and paid 61,600 instead of 75,600); the admission and the two-served-clip legs are GREEN.
#[tokio::test]
async fn the_estimate_never_enters_the_burned_number_a_request_is_admitted_only_when_burned_plus_reserved_plus_its_estimate_fits_the_contribution_the_burned_number_grows_only_by_metered_cost_and_when_two_served_requests_together_exceed_the_contribution_the_later_one_to_settle_is_clipped_to_what_remains()
 {
    let mut failures = Vec::new();
    let parts = json!({
        "model": KNOWN_MODEL,
        "max_tokens": 1,
        "messages": [{"role": "user", "content": [{"type": "text", "text": "alpha beta gamma delta"}]}]
    });
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![
            RawAnswer::stalled_sse(gate.clone()),
            RawAnswer::json(raw_completion(KNOWN_MODEL, &repeated_words(500), 4, 500)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack =
            provision_root_with_contribution(&app, &token, &mock, &[KNOWN_MODEL], 100_000).await;

        let mut stalled = stream_chat_body(KNOWN_MODEL);
        stalled["max_tokens"] = json!(250);
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stalled))
            .await
            .expect("stalled stream headers");
        record_mismatch(
            &mut failures,
            "stalled stream status",
            &json!(response.status().as_u16()),
            &json!(200),
        );
        let (live_burned, live_reserved, _) =
            position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        record_mismatch(
            &mut failures,
            "live reservation is not burn",
            &json!(live_burned),
            &json!(0),
        );
        record_mismatch(
            &mut failures,
            "live reservation held",
            &json!(live_reserved),
            &json!(38_400),
        );

        let dialed = mock.captured_count();
        let mut too_big = chat_body(KNOWN_MODEL);
        too_big["max_tokens"] = json!(466);
        let (status, refused) = call(&app, chat_req(&stack.key_raw, &too_big)).await;
        record_mismatch(
            &mut failures,
            "admission over burned plus reserved plus estimate",
            &json!(status.as_u16()),
            &json!(429),
        );
        record_mismatch(
            &mut failures,
            "refused request upstream calls",
            &json!(mock.captured_count()),
            &json!(dialed),
        );
        if status == StatusCode::OK {
            failures.push(format!(
                "a request beyond the contribution was served: {refused}"
            ));
        }

        let (status, served) = call(&app, chat_req(&stack.key_raw, &parts)).await;
        record_mismatch(
            &mut failures,
            "served request status",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!("the second request was refused: {served}"));
        }
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        record_mismatch(
            &mut failures,
            "served row cost",
            &event["cost_micros"],
            &json!(75_600),
        );
        drop(response);
        tokio::time::sleep(Duration::from_millis(200)).await;
        gate.notify_one();
        tokio::time::sleep(Duration::from_millis(400)).await;
        let (burned, reserved, _) =
            position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
        record_mismatch(
            &mut failures,
            "burned after the release",
            &json!(burned),
            &json!(75_600),
        );
        record_mismatch(
            &mut failures,
            "reserved after the release",
            &json!(reserved),
            &json!(0),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "settle after release: {settlement}");
        record_mismatch(
            &mut failures,
            "settle pays the metered burn",
            &settlement["distributable_micros"],
            &json!(75_600),
        );

        let clip_mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(KNOWN_MODEL, &repeated_words(500), 4, 500)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, &repeated_words(500), 4, 500)),
        ])
        .await;
        let clip_app = test_app(td.pool.clone(), &clip_mock).await;
        let clip_stack = provision_root_with_contribution(
            &clip_app,
            &token,
            &clip_mock,
            &[KNOWN_MODEL],
            100_000,
        )
        .await;
        let mut seen = HashSet::new();
        let mut costs = Vec::new();
        for index in 0..2 {
            let (status, _) = call(&clip_app, chat_req(&clip_stack.key_raw, &parts)).await;
            record_mismatch(
                &mut failures,
                &format!("two served request {index} status"),
                &json!(status.as_u16()),
                &json!(200),
            );
            let event = wait_new_event(&clip_app, &token, &clip_stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            costs.push(event["cost_micros"].clone());
        }
        record_mismatch(
            &mut failures,
            "two served rows keep their cost",
            &json!(costs),
            &json!([75_600, 75_600]),
        );
        let (clip_burned, clip_reserved, _) =
            position_row(&td.pool, &clip_stack.pool_id, &clip_stack.depositor_id).await;
        record_mismatch(
            &mut failures,
            "later settle clipped to what remains",
            &json!(clip_burned),
            &json!(100_000),
        );
        record_mismatch(
            &mut failures,
            "two served reserved",
            &json!(clip_reserved),
            &json!(0),
        );
        let (status, settlement) = settle(&clip_app, &token, &clip_stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "two served settle: {settlement}");
        record_mismatch(
            &mut failures,
            "two served settle payout",
            &settlement["distributable_micros"],
            &json!(100_000),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 40 R35 A-136 A-137 RED: a boot releases a live peer's leases by instance name and no lease ever expires, so a silent lease outlives every gateway; the dead-predecessor and the forwarding-renewal legs are GREEN. The expiry is TRIBUTARY_RESERVATION_EXPIRY_MS (default 150000).
#[tokio::test]
async fn a_reservation_expires_150_seconds_after_its_last_sign_of_life_a_forwarded_chunk_renews_it_any_gateway_may_release_an_expired_lease_and_a_restart_releases_expired_leases_and_its_own_predecessors_never_a_live_peers()
 {
    let mut failures = Vec::new();
    let dir = tempfile::tempdir().expect("lease database directory");
    let file = dir.path().join("leases.db");
    std::fs::File::create(&file).expect("lease database");
    let url = format!("sqlite://{}", file.display());
    let pool = Db::connect(&url).await.expect("lease connect");
    db::run_migrations(&pool).await.expect("lease migrations");
    let peer = app_for_instance(&pool, "m16-a6-peer").await;
    let token = bootstrap_admin_and_login(&pool, &peer).await;
    let mut body = stream_chat_body(KNOWN_MODEL);
    body["max_tokens"] = json!(100);

    let gate = Arc::new(Notify::new());
    let live_mock = spawn_raw(vec![RawAnswer::gated_sse(
        gate.clone(),
        format!(
            "{}{}data: [DONE]\n\n",
            raw_content_chunk("alpha beta"),
            raw_usage_chunk(4, 2)
        )
        .into_bytes(),
    )])
    .await;
    let live = provision_root(&peer, &token, &live_mock, &[KNOWN_MODEL]).await;
    quota_rule(&peer, &token, &live.key_id, 1_000_000).await;
    let response = peer
        .clone()
        .oneshot(chat_req(&live.key_raw, &body))
        .await
        .expect("live peer stream");
    record_mismatch(
        &mut failures,
        "live peer status",
        &json!(response.status().as_u16()),
        &json!(200),
    );
    let (quota_leases, capacity_leases) = lease_counts(&pool, &live.pool_id).await;
    record_mismatch(
        &mut failures,
        "live peer leases before the restart",
        &json!([quota_leases, capacity_leases]),
        &json!([1, 1]),
    );
    let mut newcomer = GatewayProcess::boot(&file, &[("TRIBUTARY_INSTANCE_ID", "m16-a6-peer")]);
    newcomer.wait_for("tokenizer registry loaded", Duration::from_secs(20));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let (quota_leases, capacity_leases) = lease_counts(&pool, &live.pool_id).await;
    record_mismatch(
        &mut failures,
        "live peer survives a restart under the same instance name",
        &json!([quota_leases, capacity_leases]),
        &json!([1, 1]),
    );
    gate.notify_one();
    let (raw, held) = drain_holding(response).await;
    if !String::from_utf8_lossy(&raw).contains("alpha beta") {
        failures.push("the live peer's answer was not delivered".to_string());
    }
    let event = wait_new_event(&peer, &token, &live, &HashSet::new()).await;
    record_mismatch(
        &mut failures,
        "live peer row cost",
        &event["cost_micros"],
        &json!(6 * PRICE_MICROS_PER_TOKEN),
    );
    drop(held);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let (burned, reserved, _) = position_row(&pool, &live.pool_id, &live.depositor_id).await;
    record_mismatch(
        &mut failures,
        "live peer request is paid",
        &json!([burned, reserved]),
        &json!([6 * PRICE_MICROS_PER_TOKEN, 0]),
    );
    let (status, settlement) = settle(&peer, &token, &live.pool_id).await;
    assert_eq!(status, StatusCode::OK, "live peer settle: {settlement}");
    record_mismatch(
        &mut failures,
        "live peer settle payout",
        &settlement["distributable_micros"],
        &json!(6 * PRICE_MICROS_PER_TOKEN),
    );
    newcomer.finish();

    let dead_gate = Arc::new(Notify::new());
    let dead_mock = spawn_raw(vec![RawAnswer::stalled_sse(dead_gate.clone())]).await;
    let dead = provision_root(&peer, &token, &dead_mock, &[KNOWN_MODEL]).await;
    quota_rule(&peer, &token, &dead.key_id, 1_000_000).await;
    let dead_response = peer
        .clone()
        .oneshot(chat_req(&dead.key_raw, &body))
        .await
        .expect("dead predecessor stream");
    let (quota_leases, capacity_leases) = lease_counts(&pool, &dead.pool_id).await;
    record_mismatch(
        &mut failures,
        "dead predecessor leases before the next boot",
        &json!([quota_leases, capacity_leases]),
        &json!([1, 1]),
    );
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let mut successor = GatewayProcess::boot(
        &file,
        &[
            ("TRIBUTARY_INSTANCE_ID", "m16-a6-peer"),
            ("TRIBUTARY_RESERVATION_EXPIRY_MS", "1000"),
        ],
    );
    successor.wait_for("tokenizer registry loaded", Duration::from_secs(20));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let (quota_leases, capacity_leases) = lease_counts(&pool, &dead.pool_id).await;
    record_mismatch(
        &mut failures,
        "the next boot of the same name releases a dead predecessor",
        &json!([quota_leases, capacity_leases]),
        &json!([0, 0]),
    );
    let (dead_burned, dead_reserved, _) =
        position_row(&pool, &dead.pool_id, &dead.depositor_id).await;
    record_mismatch(
        &mut failures,
        "dead predecessor position",
        &json!([dead_burned, dead_reserved]),
        &json!([0, 0]),
    );
    successor.finish();
    drop(dead_response);
    dead_gate.notify_one();

    let orphan_gate = Arc::new(Notify::new());
    let orphan_mock = spawn_raw(vec![RawAnswer::stalled_sse(orphan_gate.clone())]).await;
    let orphan = provision_root(&peer, &token, &orphan_mock, &[KNOWN_MODEL]).await;
    quota_rule(&peer, &token, &orphan.key_id, 1_000_000).await;
    let orphan_response = peer
        .clone()
        .oneshot(chat_req(&orphan.key_raw, &body))
        .await
        .expect("expired lease stream");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let mut other = GatewayProcess::boot(
        &file,
        &[
            ("TRIBUTARY_INSTANCE_ID", "m16-a6-other"),
            ("TRIBUTARY_RESERVATION_EXPIRY_MS", "1000"),
        ],
    );
    other.wait_for("tokenizer registry loaded", Duration::from_secs(20));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let (quota_leases, capacity_leases) = lease_counts(&pool, &orphan.pool_id).await;
    record_mismatch(
        &mut failures,
        "any gateway releases an expired lease whatever its name",
        &json!([quota_leases, capacity_leases]),
        &json!([0, 0]),
    );
    let (orphan_burned, orphan_reserved, _) =
        position_row(&pool, &orphan.pool_id, &orphan.depositor_id).await;
    record_mismatch(
        &mut failures,
        "expired lease position",
        &json!([orphan_burned, orphan_reserved]),
        &json!([0, 0]),
    );
    other.finish();
    drop(orphan_response);
    orphan_gate.notify_one();

    let mut chunks: Vec<Vec<u8>> = (0..12)
        .map(|_| raw_content_chunk("alpha ").into_bytes())
        .collect();
    chunks.push(raw_usage_chunk(4, 12).into_bytes());
    chunks.push(b"data: [DONE]\n\n".to_vec());
    let renew_mock = spawn_raw(vec![RawAnswer::chunked_sse_delayed(chunks, 300)]).await;
    let renew = provision_root(&peer, &token, &renew_mock, &[KNOWN_MODEL]).await;
    quota_rule(&peer, &token, &renew.key_id, 1_000_000).await;
    let renew_response = peer
        .clone()
        .oneshot(chat_req(&renew.key_raw, &body))
        .await
        .expect("forwarding stream");
    tokio::time::sleep(Duration::from_millis(700)).await;
    let mut sweeper = GatewayProcess::boot(
        &file,
        &[
            ("TRIBUTARY_INSTANCE_ID", "m16-a6-other"),
            ("TRIBUTARY_RESERVATION_EXPIRY_MS", "1000"),
        ],
    );
    sweeper.wait_for("tokenizer registry loaded", Duration::from_secs(20));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let (quota_leases, capacity_leases) = lease_counts(&pool, &renew.pool_id).await;
    record_mismatch(
        &mut failures,
        "a forwarding stream keeps its lease past the expiry",
        &json!([quota_leases, capacity_leases]),
        &json!([1, 1]),
    );
    sweeper.finish();
    let (_raw, held) = drain_holding(renew_response).await;
    let renew_event = wait_new_event(&peer, &token, &renew, &HashSet::new()).await;
    record_mismatch(
        &mut failures,
        "forwarding stream row cost",
        &renew_event["cost_micros"],
        &json!(16 * PRICE_MICROS_PER_TOKEN),
    );
    drop(held);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 41 R36 A-135 RED: serve starts on a registry with zero models and counts on the supplier's word, and the derive command leaves an empty file behind when it refuses; the missing-registry refusal and the healthy start are GREEN.
#[test]
fn a_registry_with_no_models_refuses_to_start_and_the_derive_command_leaves_no_file_behind_when_it_refuses()
 {
    let binary = env!("CARGO_BIN_EXE_tributary-gateway");
    let dir = tempfile::tempdir().expect("registry fixtures");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    std::fs::write(dir.path().join("good.json"), &good).expect("good asset");
    let hash = format!("{:x}", Sha256::digest(&good));
    let mut failures = Vec::new();

    let source = dir.path().join("only-fixtures.toml");
    std::fs::write(
        &source,
        format!(
            "[[models]]\nmodel_id = \"m16-word\"\ntokenizer_id = \"m16-word-v1\"\nasset_path = \"good.json\"\nasset_sha256 = \"{hash}\"\nfixture = true\n"
        ),
    )
    .expect("fixtures-only source");
    let derived = dir.path().join("derived.toml");
    let output = Command::new(binary)
        .arg("verify-tokenizers")
        .arg(&source)
        .arg("--derive-image")
        .arg(&derived)
        .output()
        .expect("derive image registry");
    if output.status.success() {
        failures.push("the derive command accepted a source holding only fixtures".to_string());
    }
    if derived.exists() {
        failures.push(format!(
            "the derive command left {} behind when it refused",
            derived.display()
        ));
    }

    let empty = dir.path().join("empty.toml");
    std::fs::write(&empty, "models = []\n").expect("empty registry");
    let database = dir.path().join("startup.db");
    std::fs::File::create(&database).expect("startup database");
    let mut process = GatewayProcess::boot(
        &database,
        &[(
            "TRIBUTARY_TOKENIZER_REGISTRY",
            empty.to_str().expect("utf8 registry path"),
        )],
    );
    let exited = process.wait_exit(Duration::from_secs(15));
    let log = process.log();
    match exited {
        Some(status) => {
            if status.success() {
                failures.push(format!(
                    "serve exited successfully on a registry with no models: {log}"
                ));
            }
            if !log.contains("registry") {
                failures.push(format!("the refusal does not name the registry: {log}"));
            }
        }
        None => failures.push(format!(
            "serve started with a registry of zero models and counts on the supplier's word: {log}"
        )),
    }
    process.finish();

    let mut missing = GatewayProcess::boot(
        &database,
        &[(
            "TRIBUTARY_TOKENIZER_REGISTRY",
            dir.path().join("absent.toml").to_str().expect("utf8 path"),
        )],
    );
    if missing
        .wait_exit(Duration::from_secs(15))
        .is_none_or(|status| status.success())
    {
        failures.push("a missing registry no longer refuses to start".to_string());
    }
    missing.finish();

    let mut healthy = GatewayProcess::boot(&database, &[]);
    if !healthy.wait_for("tokenizer registry loaded", Duration::from_secs(20)) {
        failures.push(format!(
            "a healthy registry no longer starts: {}",
            healthy.log()
        ));
    }
    healthy.finish();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 42 R27 A-132 A-133 RED: a CRLF multi-line event counts zero, a stream that sends its usage and then ends before any content token bills a 200 and eats a request limit, and a 200 SSE error object bills and flags.
#[tokio::test]
async fn an_event_whose_lines_end_with_crlf_is_one_event_even_across_several_lines_a_stream_that_sends_its_usage_and_then_ends_before_any_content_token_is_a_failure_that_burns_nothing_and_does_not_count_against_a_request_limit_a_200_stream_whose_event_carries_an_error_object_is_a_failure_in_the_same_way()
 {
    for td in test_dbs().await {
        let mut failures = Vec::new();
        let crlf = format!(
            "data: {{\"id\":\"m16\",\"object\":\"chat.completion.chunk\",\"model\":\"{KNOWN_MODEL}\",\r\ndata: \"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"alpha beta gamma delta\"}}}}]}}\r\n\r\ndata: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":4}}}}\r\n\r\ndata: [DONE]\r\n\r\n"
        );
        let crlf_mock = spawn_raw(vec![RawAnswer::sse(crlf.into_bytes())]).await;
        let crlf_app = test_app(td.pool.clone(), &crlf_mock).await;
        let crlf_token = bootstrap_admin_and_login(&td.pool, &crlf_app).await;
        let crlf_stack = provision_root(&crlf_app, &crlf_token, &crlf_mock, &[KNOWN_MODEL]).await;
        let (status, raw) = call_bytes(
            &crlf_app,
            chat_req(&crlf_stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "CRLF status",
            &json!(status.as_u16()),
            &json!(200),
        );
        if !String::from_utf8_lossy(&raw).contains("alpha beta gamma delta") {
            failures.push("the CRLF event did not reach the caller".to_string());
        }
        let event = wait_new_event(&crlf_app, &crlf_token, &crlf_stack, &HashSet::new()).await;
        record_mismatch(
            &mut failures,
            "CRLF gateway completion",
            &event["gateway_completion_tokens"],
            &json!(4),
        );
        record_mismatch(
            &mut failures,
            "CRLF billed completion",
            &event["completion_tokens"],
            &json!(4),
        );

        let usage_only = format!(
            "data: {{\"model\":\"{KNOWN_MODEL}\",\"choices\":[],\"usage\":{{\"prompt_tokens\":4,\"completion_tokens\":50}}}}\n\n"
        );
        let sse_error =
            b"data: {\"error\":{\"message\":\"overloaded\",\"type\":\"server_error\"}}\n\n"
                .to_vec();
        for (label, answer) in [
            (
                "usage then abort",
                RawAnswer::sse(usage_only.clone().into_bytes()).aborted(),
            ),
            (
                "usage then clean end",
                RawAnswer::sse(usage_only.clone().into_bytes()),
            ),
            ("200 error object", RawAnswer::sse(sse_error.clone())),
        ] {
            let mock = spawn_raw(vec![
                answer,
                RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
            ])
            .await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
            request_limit(&app, &token, &stack.key_id, 1).await;
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
                .await
                .expect("failed stream headers");
            record_mismatch(
                &mut failures,
                &format!("{label} status"),
                &json!(response.status().as_u16()),
                &json!(502),
            );
            let (_raw, held) = drain_holding(response).await;
            drop(held);
            if let Some(event) = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 40).await
            {
                record_mismatch(
                    &mut failures,
                    &format!("{label} cost"),
                    &event["cost_micros"],
                    &json!(0),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} flags"),
                    &event["recount_flags"],
                    &json!([]),
                );
                let row_status: i64 = event["status"]
                    .as_str()
                    .and_then(|status| status.parse().ok())
                    .unwrap_or(0);
                if (200..300).contains(&row_status) {
                    failures.push(format!("{label} row carries a 2xx status: {event}"));
                }
            }
            let (burned, reserved, _) =
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            record_mismatch(
                &mut failures,
                &format!("{label} bucket"),
                &json!([burned, reserved]),
                &json!([0, 0]),
            );
            let (status, next) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            record_mismatch(
                &mut failures,
                &format!("{label} does not count against a request limit"),
                &json!(status.as_u16()),
                &json!(200),
            );
            if status != StatusCode::OK {
                failures.push(format!("{label} consumed the request limit: {next}"));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 43 R24 A-134 RED: the reserve estimate reads string content only and counts UTF-8 bytes, so the character fallback is capped at 2 (parts) and 75 (single-character script) instead of 100; fixture: zero is refused since the ruling of 23 December; cap 1 instead of 0; billed numbers moved by 0.
#[tokio::test]
async fn the_reserve_estimate_uses_the_character_rule_of_r24_a_prompt_sent_as_parts_and_a_prompt_in_a_script_written_in_single_characters_are_estimated_by_their_characters_so_the_cap_of_the_character_fallback_is_never_far_below_the_real_size_of_the_texts()
 {
    for td in test_dbs().await {
        let mut failures = Vec::new();
        let mock = spawn_raw(
            (0..3)
                .map(|_| RawAnswer::json(raw_completion(UNKNOWN_MODEL, "", 0, 0)))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[UNKNOWN_MODEL]).await;
        let parts = json!({
            "model": UNKNOWN_MODEL,
            "max_tokens": 1,
            "messages": [{"role": "user", "content": [{"type": "text", "text": "a".repeat(400)}]}]
        });
        let single_character = json!({
            "model": UNKNOWN_MODEL,
            "max_tokens": 1,
            "messages": [{"role": "user", "content": "天".repeat(100)}]
        });
        let plain = json!({
            "model": UNKNOWN_MODEL,
            "max_tokens": 1,
            "messages": [{"role": "user", "content": "a".repeat(400)}]
        });
        record_mismatch(
            &mut failures,
            "a string prompt is estimated as before",
            &json!(tributary_gateway::quota::estimate_tokens(&plain)),
            &json!(101),
        );
        let mut seen = HashSet::new();
        for (label, body, prompt) in [
            ("text parts", parts, 100),
            ("single-character script", single_character, 100),
            ("string prompt", plain, 100),
        ] {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} prompt"),
                &event["prompt_tokens"],
                &json!(prompt),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} completion"),
                &event["completion_tokens"],
                &json!(0),
            );
            if !has_flag(&event, "supplier_usage_missing") {
                failures.push(format!("{label}: supplier_usage_missing absent: {event}"));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 44 R22 A-138 RED: the forwarded count omits the legacy functions array, a top-level response_schema and a file part, so an honest supplier is cut to 68 and flagged supplier_prompt_overcount; the tools control is GREEN.
#[tokio::test]
async fn the_forwarded_count_includes_the_legacy_functions_array_and_a_top_level_response_schema_and_a_file_part_receives_the_media_allowance_an_honest_supplier_that_reports_those_tokens_is_billed_as_said_and_not_flagged()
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
        let mut failures = Vec::new();
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(
                KNOWN_MODEL,
                "alpha beta",
                4 + functions_tokens,
                2,
            )),
            RawAnswer::json(raw_completion(
                KNOWN_MODEL,
                "alpha beta",
                4 + schema_tokens,
                2,
            )),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4_000, 2)),
            RawAnswer::json(raw_completion(
                KNOWN_MODEL,
                "alpha beta",
                4 + tools_tokens,
                2,
            )),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (label, body, honest) in [
            (
                "legacy functions",
                functions_body.clone(),
                4 + functions_tokens,
            ),
            (
                "top-level response_schema",
                schema_body.clone(),
                4 + schema_tokens,
            ),
            ("file part", file_body.clone(), 4_000),
            ("control: tools", tools_body.clone(), 4 + tools_tokens),
        ] {
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} supplier count"),
                &event["supplier_prompt_tokens"],
                &json!(honest),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed prompt"),
                &event["prompt_tokens"],
                &json!(honest),
            );
            if has_flag(&event, "supplier_prompt_overcount") {
                failures.push(format!(
                    "{label}: an honest supplier was flagged supplier_prompt_overcount: {event}"
                ));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 45 R23 A-139 RED: n null and n 1.0 read as "not one choice", so a reasoning model's declared reasoning is refused as untrusted; the absent, 1, 2, "2" and boolean legs are GREEN.
#[tokio::test]
async fn a_null_absent_1_or_1_0_n_is_one_answer_only_an_integer_above_one_or_an_n_that_is_not_a_number_leaves_declared_reasoning_untrusted()
 {
    for td in test_dbs().await {
        let mut failures = Vec::new();
        let mock = spawn_raw(
            (0..7)
                .map(|_| RawAnswer::json(declared_completion("alpha beta", 12, 10)))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();
        for (label, n, trusted, billed) in [
            ("absent", None, 10, 12),
            ("null", Some(Value::Null), 10, 12),
            ("integer one", Some(json!(1)), 10, 12),
            ("float one", Some(json!(1.0)), 10, 12),
            ("integer two", Some(json!(2)), 0, 2),
            ("string two", Some(json!("2")), 0, 2),
            ("boolean", Some(json!(true)), 0, 2),
        ] {
            let mut body = chat_body(KNOWN_MODEL);
            if let Some(n) = n {
                body["n"] = n;
            }
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            assert_eq!(status, StatusCode::OK, "{label}: {response}");
            let event = wait_new_event(&app, &token, &stack, &seen).await;
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} trusted reasoning"),
                &json!(event["trusted_reasoning_tokens"].as_i64().unwrap_or(0)),
                &json!(trusted),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed completion"),
                &event["completion_tokens"],
                &json!(billed),
            );
            if has_flag(&event, "reasoning_declared_untrusted") != (trusted == 0) {
                failures.push(format!(
                    "{label}: reasoning_declared_untrusted expected {}: {event}",
                    trusted == 0
                ));
            }
        }
        assert!(failures.is_empty(), "{}: {}", td.name, failures.join("\n"));
    }
}

// 46 R26 A-140 A-141 RED: 0023 freezes a legacy zero-declaration row at 100 against a stored cost for 102 and no later migration corrects it; the pins (M04 settle while a stream is live, M08 the derived registry is verified, M09 a valid surrogate pair, M10 a failed 200 row) are GREEN on main.
#[tokio::test]
async fn an_old_row_with_a_zero_reasoning_declaration_is_frozen_as_it_was_billed_and_four_pins_hold_the_settle_after_a_completed_stream_the_derived_registry_is_verified_a_valid_surrogate_pair_survives_the_reader_and_a_failed_200_carries_a_status_that_is_not_2xx_on_its_row()
 {
    let mut failures = Vec::new();
    let insert = |pool: &Db| {
        pool.sql(
            "INSERT INTO usage_events \
             (id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, \
              cost_micros, latency_ms, status, count_source, tokenizer_id, \
              gateway_prompt_tokens, gateway_completion_tokens, declared_reasoning_tokens) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 10, '200', 'gateway', 'm16-word-v1', ?, ?, ?)",
        )
    };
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
        .expect("legacy admin");
    let org_id = common::seed_org(&pool).await;
    let pool_id = common::seed_pool(&pool, &org_id, &[KNOWN_MODEL]).await;
    let (_raw, key_id) =
        common::seed_key(&pool, Some(&pool_id), "active", None, Some(&admin.id)).await;
    let ts =
        tributary_common::time::period_start_ms(tributary_common::time::Period::Day, db::now_ms())
            + 1_000;
    for (id, prompt, completion, cost, gateway_prompt, gateway_completion, declared) in [
        (
            "m16-zero-declaration",
            4_i64,
            102_i64,
            15_900_i64,
            4_i64,
            100_i64,
            Some(0_i64),
        ),
        (
            "m16-floor",
            1_200_i64,
            2_i64,
            1_800_i64,
            10_i64,
            2_i64,
            None,
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(insert(&pool).as_str()))
            .bind(format!("{id}-{}", db::new_id()))
            .bind(ts)
            .bind(&key_id)
            .bind(&pool_id)
            .bind(KNOWN_MODEL)
            .bind(prompt)
            .bind(completion)
            .bind(cost)
            .bind(Some(gateway_prompt))
            .bind(Some(gateway_completion))
            .bind(declared)
            .execute(pool.pool())
            .await
            .expect("legacy usage row");
    }
    db::run_migrations(&pool)
        .await
        .expect("upgrade through the last migration");
    let mock = spawn_raw(Vec::new()).await;
    let app = test_app(pool.clone(), &mock).await;
    let token = bootstrap_admin_and_login(&pool, &app).await;
    quota_rule(&app, &token, &key_id, 1_000).await;
    let events = usage_events(&app, &token, &pool_id).await;
    let zero = events
        .iter()
        .find(|event| event["supplier_completion_tokens"] == json!(102))
        .expect("zero-declaration row");
    record_mismatch(
        &mut failures,
        "zero-declaration row cost",
        &zero["cost_micros"],
        &json!(15_900),
    );
    record_mismatch(
        &mut failures,
        "zero-declaration row completion",
        &zero["completion_tokens"],
        &json!(102),
    );
    let (status, summary) = call(
        &app,
        api(
            "GET",
            &format!("/api/v1/usage/summary?pool_id={pool_id}&days=7"),
            &token,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "legacy summary: {summary}");
    record_mismatch(
        &mut failures,
        "zero-declaration summary total",
        &summary["totals"]["tokens"],
        &json!(118),
    );
    let member = member_token_for_key(&pool, &app, &key_id).await;
    let (status, keys) = call(&app, api("GET", "/api/v1/me/keys", &member, None)).await;
    assert_eq!(status, StatusCode::OK, "legacy member keys: {keys}");
    let cap = keys
        .as_array()
        .expect("member keys")
        .iter()
        .find(|key| key["id"] == json!(key_id))
        .and_then(|key| key["cap"].as_object())
        .expect("member cap");
    record_mismatch(
        &mut failures,
        "zero-declaration member cap",
        &cap["used_tokens"],
        &json!(118),
    );

    let frozen_file = dir.path().join("frozen.db");
    std::fs::File::create(&frozen_file).expect("frozen database");
    let frozen = Db::connect(&format!("sqlite://{}", frozen_file.display()))
        .await
        .expect("frozen connect");
    db::MIGRATIONS
        .run_to(23, frozen.pool())
        .await
        .expect("migrate to 0023");
    let frozen_admin =
        tributary_control::create_host_admin(&frozen, "root@tributary.dev", "hunter2hunter2")
            .await
            .expect("frozen admin");
    let frozen_org = common::seed_org(&frozen).await;
    let frozen_pool = common::seed_pool(&frozen, &frozen_org, &[KNOWN_MODEL]).await;
    let (_frozen_raw, frozen_key) = common::seed_key(
        &frozen,
        Some(&frozen_pool),
        "active",
        None,
        Some(&frozen_admin.id),
    )
    .await;
    let frozen_sql = frozen.sql(
        "INSERT INTO usage_events \
         (id, ts, pool_key_id, pool_id, model, prompt_tokens, completion_tokens, cost_micros, \
          latency_ms, status, count_source, tokenizer_id, gateway_prompt_tokens, \
          gateway_completion_tokens, declared_reasoning_tokens, billed_prompt_tokens, \
          billed_completion_tokens) \
         VALUES (?, ?, ?, ?, ?, 4, 102, 15900, 10, '200', 'gateway', 'm16-word-v1', 4, 100, 0, 4, 100)",
    );
    sqlx::query(sqlx::AssertSqlSafe(frozen_sql.as_str()))
        .bind(format!("m16-frozen-{}", db::new_id()))
        .bind(ts)
        .bind(&frozen_key)
        .bind(&frozen_pool)
        .bind(KNOWN_MODEL)
        .execute(frozen.pool())
        .await
        .expect("frozen row");
    db::run_migrations(&frozen)
        .await
        .expect("migrate beyond 0023");
    let sql = frozen.sql(
        "SELECT billed_completion_tokens, cost_micros FROM usage_events WHERE pool_key_id = ?",
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&frozen_key)
        .fetch_one(frozen.pool())
        .await
        .expect("corrected row");
    record_mismatch(
        &mut failures,
        "a later migration corrects the frozen row",
        &json!(row.get::<Option<i64>, _>("billed_completion_tokens")),
        &json!(Some(102)),
    );
    record_mismatch(
        &mut failures,
        "the correction touches no cost",
        &json!(row.get::<i64, _>("cost_micros")),
        &json!(15_900),
    );

    let pair = tributary_recount::parse_response_json(r#"{"t":"\ud83d\ude00"}"#).expect("pair");
    record_mismatch(
        &mut failures,
        "M09 valid surrogate pair",
        &pair["t"],
        &json!("😀"),
    );
    let upper = tributary_recount::parse_response_json(r#"{"t":"\uD83D\uDE00"}"#).expect("upper");
    record_mismatch(
        &mut failures,
        "M09 uppercase surrogate pair",
        &upper["t"],
        &json!("😀"),
    );

    let binary = env!("CARGO_BIN_EXE_tributary-gateway");
    let assets = tempfile::tempdir().expect("derive fixtures");
    let good = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/m16_word_tokenizer.json"),
    )
    .expect("good tokenizer");
    std::fs::write(assets.path().join("good.json"), &good).expect("good asset");
    std::fs::write(assets.path().join("corrupt.json"), b"corrupt").expect("corrupt asset");
    let hash = format!("{:x}", Sha256::digest(&good));
    let broken = assets.path().join("broken.toml");
    std::fs::write(
        &broken,
        format!(
            "[[models]]\nmodel_id = \"broken\"\ntokenizer_id = \"broken-v1\"\nasset_path = \"corrupt.json\"\nasset_sha256 = \"{hash}\"\n"
        ),
    )
    .expect("broken source registry");
    let derived = assets.path().join("derived.toml");
    let output = Command::new(binary)
        .arg("verify-tokenizers")
        .arg(&broken)
        .arg("--derive-image")
        .arg(&derived)
        .output()
        .expect("derive image registry");
    if output.status.success() {
        failures.push("M08: the derived registry was not verified".to_string());
    }

    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let pin_mock = spawn_raw(vec![
            RawAnswer::stalled_sse(gate.clone()),
            RawAnswer::json(br#"{"error":{"message":"overloaded"}}"#.to_vec()),
            RawAnswer::sse(
                format!(
                    "{}{}data: [DONE]\n\n",
                    raw_content_chunk("alpha beta"),
                    raw_usage_chunk(4, 2)
                )
                .into_bytes(),
            ),
        ])
        .await;
        let app = test_app(td.pool.clone(), &pin_mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &pin_mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;

        let mut body = stream_chat_body(KNOWN_MODEL);
        body["max_tokens"] = json!(100);
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &body))
            .await
            .expect("live stream headers");
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "M04 settle: {settlement}");
        record_mismatch(
            &mut failures,
            "M04 a settle while a stream is live pays only metered burn",
            &settlement["distributable_micros"],
            &json!(0),
        );
        drop(response);
        tokio::time::sleep(Duration::from_millis(200)).await;
        gate.notify_one();
        tokio::time::sleep(Duration::from_millis(300)).await;

        let (status, _) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        record_mismatch(
            &mut failures,
            "M10 failed 200 caller status",
            &json!(status.as_u16()),
            &json!(200),
        );
        let mut seen = HashSet::new();
        let failed = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(failed["id"].as_str().expect("event id").to_string());
        let row_status: i64 = failed["status"]
            .as_str()
            .and_then(|status| status.parse().ok())
            .unwrap_or(0);
        if (200..300).contains(&row_status) {
            failures.push(format!(
                "M10: a failed 200 carries a 2xx status on its row: {failed}"
            ));
        }
        record_mismatch(
            &mut failures,
            "M10 failed 200 cost",
            &failed["cost_micros"],
            &json!(0),
        );

        let (status, _) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "completed stream status",
            &json!(status.as_u16()),
            &json!(200),
        );
        let completed = wait_new_event(&app, &token, &stack, &seen).await;
        let cost = completed["cost_micros"].as_i64().unwrap_or(0);
        let mut burned = 0;
        for _ in 0..40 {
            burned = position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
                .await
                .0;
            if burned == cost {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        record_mismatch(
            &mut failures,
            "the settle after a completed stream pays the row's cost",
            &json!(burned),
            &json!(cost),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "completed settle: {settlement}");
        record_mismatch(
            &mut failures,
            "the settle after a completed stream",
            &settlement["distributable_micros"],
            &json!(cost),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 47 R25 R33 R34; ruling of 23 December: option 1: honest usage now bills the gateway's 500/75,600 in the real split-frame shape; 51 pins the coalesced supplier-510 override RED.
#[tokio::test]
async fn a_stream_the_client_abandons_after_content_reached_it_is_billed_for_the_content_that_was_forwarded_and_only_the_rest_of_its_reservation_is_released()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let content = format!("{} omega", repeated_words(499));
        let gates: Vec<_> = (0..4).map(|_| Arc::new(Notify::new())).collect();
        let mut split_event = raw_content_chunk(&content).into_bytes();
        let split_suffix = split_event.split_off(split_event.len() / 2);
        let split_answer = vec![split_event, split_suffix];
        let mock = spawn_raw(vec![
            RawAnswer::stalled_after_chunks(split_answer, 75, gates[0].clone()),
            RawAnswer::stalled_after_sse(
                gates[1].clone(),
                format!(
                    "{}{}",
                    raw_content_chunk(&content),
                    raw_usage_value_chunk(Value::Null)
                )
                .into_bytes(),
            ),
            RawAnswer::stalled_after_sse(
                gates[2].clone(),
                format!("{}{}", raw_content_chunk(&content), raw_usage_chunk(0, 0)).into_bytes(),
            ),
            RawAnswer::stalled_after_chunks(
                vec![
                    raw_content_chunk(&content).into_bytes(),
                    raw_usage_chunk(4, 510).into_bytes(),
                ],
                150,
                gates[3].clone(),
            ),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let mut seen = HashSet::new();
        let mut expected_total = 0;
        for (index, (label, expected_completion)) in [
            ("absent usage, split body and resume", 500),
            ("null usage", 500),
            ("zero usage", 500),
            ("honest usage", 500),
        ]
        .into_iter()
        .enumerate()
        {
            let before_burned = position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
                .await
                .0;
            let mut body = stream_chat_body(KNOWN_MODEL);
            body["max_tokens"] = json!(600);
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &body))
                .await
                .expect("abandoned content stream headers");
            record_mismatch(
                &mut failures,
                &format!("{label} stream status"),
                &json!(response.status().as_u16()),
                &json!(200),
            );
            let (_, live_reserved, _) =
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            if live_reserved <= 0 {
                failures.push(format!("{label} held no reservation before disconnect"));
            }
            let (raw, held) = read_until(response, "omega").await;
            if word_count(&String::from_utf8_lossy(&raw)) < 500 {
                failures.push(format!(
                    "{label} did not deliver all 500 words before disconnect"
                ));
            }
            if index == 3 {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            drop(held);
            let event = wait_new_event_opt(&app, &token, &stack, &seen, 100).await;
            let Some(event) = event else {
                failures.push(format!("{label} has no usage row for forwarded content"));
                record_mismatch(
                    &mut failures,
                    &format!("{label} forwarded gateway count"),
                    &Value::Null,
                    &json!(500),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} billed completion"),
                    &Value::Null,
                    &json!(expected_completion),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} cost"),
                    &Value::Null,
                    &json!((4 + expected_completion) * PRICE_MICROS_PER_TOKEN),
                );
                let expected_cost = (4 + expected_completion) * PRICE_MICROS_PER_TOKEN;
                expected_total += expected_cost;
                let position =
                    wait_position(&td.pool, &stack, before_burned + expected_cost, 0).await;
                record_mismatch(
                    &mut failures,
                    &format!("{label} bucket after disconnect"),
                    &json!([position.0 - before_burned, position.1]),
                    &json!([expected_cost, 0]),
                );
                let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
                record_mismatch(
                    &mut failures,
                    &format!("{label} leases"),
                    &json!([leases.0, leases.1]),
                    &json!([0, 0]),
                );
                wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
                gates[index].notify_one();
                continue;
            };
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} forwarded gateway count"),
                &event["gateway_completion_tokens"],
                &json!(500),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} billed completion"),
                &event["completion_tokens"],
                &json!(expected_completion),
            );
            let expected_cost = (4 + expected_completion) * PRICE_MICROS_PER_TOKEN;
            expected_total += expected_cost;
            record_mismatch(
                &mut failures,
                &format!("{label} cost"),
                &event["cost_micros"],
                &json!(expected_cost),
            );
            let position = wait_position(&td.pool, &stack, before_burned + expected_cost, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{label} bucket after disconnect"),
                &json!([position.0 - before_burned, position.1]),
                &json!([expected_cost, 0]),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} leases"),
                &json!([leases.0, leases.1]),
                &json!([0, 0]),
            );
            wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
            gates[index].notify_one();
        }
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "abandoned content settle: {settlement}"
        );
        record_mismatch(
            &mut failures,
            "all abandoned content is paid",
            &settlement["distributable_micros"],
            &json!(expected_total),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 48 R33 RED: EOF is gated after [DONE], so closing at the final client byte makes disconnect the only ready branch; today that branch releases instead of writing and settling the complete answer.
#[tokio::test]
async fn a_stream_that_delivered_its_whole_answer_is_settled_even_when_the_client_closes_right_after_the_last_byte()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let gate = Arc::new(Notify::new());
        let stream = format!(
            "{}{}data: [DONE]\n\n",
            raw_content_chunk("alpha beta gamma"),
            raw_usage_chunk(4, 3)
        );
        let mock = spawn_raw(vec![
            RawAnswer::sse(stream.clone().into_bytes()),
            RawAnswer::stalled_after_sse(gate.clone(), stream.into_bytes()),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let expected_cost = 7 * PRICE_MICROS_PER_TOKEN;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "read-to-end control status",
            &json!(status.as_u16()),
            &json!(200),
        );
        if !String::from_utf8_lossy(&raw).contains("[DONE]") {
            failures.push("read-to-end control missed the final byte".to_string());
        }
        let control = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        record_mismatch(
            &mut failures,
            "read-to-end control cost",
            &control["cost_micros"],
            &json!(expected_cost),
        );
        let position = wait_position(&td.pool, &stack, expected_cost, 0).await;
        record_mismatch(
            &mut failures,
            "read-to-end control bucket",
            &json!([position.0, position.1]),
            &json!([expected_cost, 0]),
        );
        let mut seen = HashSet::new();
        seen.insert(control["id"].as_str().expect("control id").to_string());

        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("closing stream headers");
        record_mismatch(
            &mut failures,
            "closing stream status",
            &json!(response.status().as_u16()),
            &json!(200),
        );
        let (raw, held) = read_until(response, "[DONE]").await;
        if !String::from_utf8_lossy(&raw).contains("alpha beta gamma") {
            failures.push("closing stream did not deliver its whole answer".to_string());
        }
        drop(held);
        let event = wait_new_event_opt(&app, &token, &stack, &seen, 100).await;
        let Some(event) = event else {
            failures.push("close after the final byte lost the usage row".to_string());
            record_mismatch(
                &mut failures,
                "close after the final byte cost",
                &Value::Null,
                &json!(expected_cost),
            );
            let position = wait_position(&td.pool, &stack, 2 * expected_cost, 0).await;
            record_mismatch(
                &mut failures,
                "close after the final byte bucket",
                &json!([position.0, position.1]),
                &json!([2 * expected_cost, 0]),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
            record_mismatch(
                &mut failures,
                "close after the final byte leases",
                &json!([leases.0, leases.1]),
                &json!([0, 0]),
            );
            let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "final-byte close settle: {settlement}"
            );
            record_mismatch(
                &mut failures,
                "close after the final byte payout",
                &settlement["distributable_micros"],
                &json!(2 * expected_cost),
            );
            gate.notify_one();
            continue;
        };
        seen.insert(event["id"].as_str().expect("event id").to_string());
        for (field, expected) in [
            ("gateway_completion_tokens", 3),
            ("prompt_tokens", 4),
            ("completion_tokens", 3),
            ("cost_micros", expected_cost),
        ] {
            record_mismatch(
                &mut failures,
                &format!("close after final byte {field}"),
                &event[field],
                &json!(expected),
            );
        }
        record_mismatch(
            &mut failures,
            "close and control row status agree",
            &event["status"],
            &control["status"],
        );
        let position = wait_position(&td.pool, &stack, 2 * expected_cost, 0).await;
        record_mismatch(
            &mut failures,
            "close after the final byte bucket",
            &json!([position.0, position.1]),
            &json!([2 * expected_cost, 0]),
        );
        let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
        record_mismatch(
            &mut failures,
            "close after the final byte leases",
            &json!([leases.0, leases.1]),
            &json!([0, 0]),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "final-byte close settle: {settlement}"
        );
        record_mismatch(
            &mut failures,
            "close after the final byte payout",
            &settlement["distributable_micros"],
            &json!(2 * expected_cost),
        );
        gate.notify_one();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 49 R33 R35 RED: with EOF held after [DONE], the real expiry sweep at equal/just-over cutoffs deletes the lease before settlement; the zero-row delete then returns early and never adds the served cost, while just-under stays live.
#[tokio::test]
async fn a_served_request_is_paid_even_when_its_lease_expired_while_its_answer_was_being_counted() {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let gates: Vec<_> = (0..3).map(|_| Arc::new(Notify::new())).collect();
        let stream = format!(
            "{}{}data: [DONE]\n\n",
            raw_content_chunk("alpha beta"),
            raw_usage_chunk(4, 2)
        );
        let mock = spawn_raw(
            gates
                .iter()
                .map(|gate| RawAnswer::gated_sse(gate.clone(), stream.clone().into_bytes()))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 1_000_000).await;
        let expected_cost = 6 * PRICE_MICROS_PER_TOKEN;
        let mut seen = HashSet::new();
        for (index, (label, offset)) in [
            ("equal to expiry", 0),
            ("just over expiry", -1),
            ("just under expiry", 1),
        ]
        .into_iter()
        .enumerate()
        {
            let before_burned = position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
                .await
                .0;
            let mut body = stream_chat_body(KNOWN_MODEL);
            body["max_tokens"] = json!(2);
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &body))
                .await
                .expect("expiry stream headers");
            record_mismatch(
                &mut failures,
                &format!("{label} stream status"),
                &json!(response.status().as_u16()),
                &json!(200),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (1, 1)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} admitted leases"),
                &json!([leases.0, leases.1]),
                &json!([1, 1]),
            );
            let (_, reserved_before, _) =
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            if reserved_before <= 0 {
                failures.push(format!("{label} held no reservation before the sweep"));
            }
            let cutoff = db::now_ms();
            set_lease_heartbeat(&td.pool, &stack, cutoff + offset).await;
            sweep_expired_at(&td.pool, cutoff).await;
            let expected_live = i64::from(offset > 0);
            let leases = wait_lease_counts(&td.pool, &stack, (expected_live, expected_live)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} sweep boundary"),
                &json!([leases.0, leases.1]),
                &json!([expected_live, expected_live]),
            );
            let (_, reserved, _) =
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            record_mismatch(
                &mut failures,
                &format!("{label} reservation after sweep"),
                &json!(reserved),
                &json!(expected_live * reserved_before),
            );
            gates[index].notify_one();
            let (raw, held) = drain_holding(response).await;
            if !String::from_utf8_lossy(&raw).contains("alpha beta") {
                failures.push(format!("{label} did not deliver the served content"));
            }
            drop(held);
            let event = wait_new_event_opt(&app, &token, &stack, &seen, 100).await;
            let Some(event) = event else {
                failures.push(format!("{label} served request has no usage row"));
                continue;
            };
            seen.insert(event["id"].as_str().expect("event id").to_string());
            record_mismatch(
                &mut failures,
                &format!("{label} served row cost"),
                &event["cost_micros"],
                &json!(expected_cost),
            );
            let position = wait_position(&td.pool, &stack, before_burned + expected_cost, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{label} served burn after lease expiry"),
                &json!([position.0 - before_burned, position.1]),
                &json!([expected_cost, 0]),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} no reservation remains"),
                &json!([leases.0, leases.1]),
                &json!([0, 0]),
            );
            let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
            assert_eq!(status, StatusCode::OK, "{label} settle: {settlement}");
            record_mismatch(
                &mut failures,
                &format!("{label} supplier payout"),
                &settlement["distributable_micros"],
                &json!(expected_cost),
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 50 R25 R27 RED: an error after content produces a failed but zero-cost row and releases all burn; the delivered prefix must be billed without later text, while a first-event error remains free and consumes no request limit.
#[tokio::test]
async fn content_delivered_before_an_error_event_is_billed_and_only_what_came_after_the_error_is_not()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let error = b"data: {\"error\":{\"message\":\"overloaded\",\"type\":\"server_error\"}}\n\n"
            .to_vec();
        let middle = vec![
            raw_content_chunk("alpha beta ").into_bytes(),
            error.clone(),
            raw_content_chunk("gamma delta").into_bytes(),
            raw_usage_chunk(4, 2).into_bytes(),
            b"data: [DONE]\n\n".to_vec(),
        ];
        let last = vec![raw_content_chunk("alpha beta").into_bytes(), error.clone()];
        for (label, answer, caller_status, expected_cost) in [
            ("error first", RawAnswer::sse(error.clone()), 502, 0),
            (
                "error in the middle",
                RawAnswer::chunked_sse(middle),
                200,
                900,
            ),
            (
                "error last without usage",
                RawAnswer::chunked_sse(last),
                200,
                900,
            ),
        ] {
            let mock = spawn_raw(vec![
                answer,
                RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
            ])
            .await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
            request_limit(&app, &token, &stack.key_id, 1).await;
            let (status, raw) = call_bytes(
                &app,
                chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
            )
            .await;
            record_mismatch(
                &mut failures,
                &format!("{label} caller status"),
                &json!(status.as_u16()),
                &json!(caller_status),
            );
            if expected_cost > 0 && !String::from_utf8_lossy(&raw).contains("alpha beta") {
                failures.push(format!("{label} did not deliver the billable prefix"));
            }
            if label == "error in the middle"
                && !String::from_utf8_lossy(&raw).contains("gamma delta")
            {
                failures.push("the middle-error leg did not deliver its suffix".to_string());
            }
            let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 100).await;
            if expected_cost > 0 && event.is_none() {
                failures.push(format!("{label} has no usage row for delivered content"));
            }
            if let Some(event) = event {
                record_mismatch(
                    &mut failures,
                    &format!("{label} failed row status"),
                    &event["status"],
                    &json!("502"),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} failed row flags"),
                    &event["recount_flags"],
                    &json!([]),
                );
                record_mismatch(
                    &mut failures,
                    &format!("{label} cost"),
                    &event["cost_micros"],
                    &json!(expected_cost),
                );
                if expected_cost > 0 {
                    for (field, expected) in [
                        ("gateway_completion_tokens", 2),
                        ("prompt_tokens", 4),
                        ("completion_tokens", 2),
                    ] {
                        record_mismatch(
                            &mut failures,
                            &format!("{label} {field} excludes the suffix"),
                            &event[field],
                            &json!(expected),
                        );
                    }
                }
            }
            let position = wait_position(&td.pool, &stack, expected_cost, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{label} bucket"),
                &json!([position.0, position.1]),
                &json!([expected_cost, 0]),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} leases"),
                &json!([leases.0, leases.1]),
                &json!([0, 0]),
            );
            let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
            assert_eq!(status, StatusCode::OK, "{label} settle: {settlement}");
            record_mismatch(
                &mut failures,
                &format!("{label} payout"),
                &settlement["distributable_micros"],
                &json!(expected_cost),
            );
            let (status, next) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            record_mismatch(
                &mut failures,
                &format!("{label} consumes no request limit"),
                &json!(status.as_u16()),
                &json!(200),
            );
            if status != StatusCode::OK {
                failures.push(format!("{label} consumed the request limit: {next}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 51 Ruling 1 A-144 M02 M13 RED: a close after [DONE] and a coalesced abandonment bill 510 today instead of the gateway's 500; split-frame abandonment and read-to-end are GREEN controls.
#[tokio::test]
async fn a_client_closed_stream_bills_the_gateways_count_whatever_the_supplier_declared_and_however_the_usage_was_framed()
 {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let content = format!("{} omega", repeated_words(499));
        let content_frame = raw_content_chunk(&content).into_bytes();
        let usage_frame = raw_usage_chunk(4, 510).into_bytes();
        let done = b"data: [DONE]\n\n".to_vec();
        let whole = concat(&[&content_frame, &usage_frame, &done]);
        let gates: Vec<_> = (0..3).map(|_| Arc::new(Notify::new())).collect();
        let mock = spawn_raw(vec![
            RawAnswer::sse(whole.clone()),
            RawAnswer::stalled_after_sse(gates[0].clone(), whole.clone()),
            RawAnswer::stalled_after_sse(gates[1].clone(), concat(&[&content_frame, &usage_frame])),
            RawAnswer::stalled_after_chunks(
                vec![content_frame.clone(), usage_frame.clone()],
                150,
                gates[2].clone(),
            ),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let mut seen = HashSet::new();

        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "read-to-end caller status",
            &json!(status.as_u16()),
            &json!(200),
        );
        if !String::from_utf8_lossy(&raw).contains("[DONE]") {
            failures.push("read-to-end control missed [DONE]".to_string());
        }
        let read_to_end = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(read_to_end["id"].as_str().expect("event id").to_string());

        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("close-after-done headers");
        let (_, held) = read_until(response, "[DONE]").await;
        drop(held);
        let closed = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(closed["id"].as_str().expect("event id").to_string());
        gates[0].notify_one();

        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("coalesced-abandonment headers");
        let (_, held) = read_until(response, "omega").await;
        drop(held);
        let coalesced = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(coalesced["id"].as_str().expect("event id").to_string());
        gates[1].notify_one();

        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("split-abandonment headers");
        let (_, held) = read_until(response, "omega").await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(held);
        let split = wait_new_event(&app, &token, &stack, &seen).await;
        seen.insert(split["id"].as_str().expect("event id").to_string());
        gates[2].notify_one();

        for (label, event) in [
            ("close after [DONE]", &closed),
            ("abandonment with coalesced usage", &coalesced),
            ("abandonment with split usage", &split),
            ("read-to-end control", &read_to_end),
        ] {
            for (field, expected) in [
                ("gateway_completion_tokens", 500),
                ("completion_tokens", 500),
                ("cost_micros", 75_600),
            ] {
                record_mismatch(
                    &mut failures,
                    &format!("{label} {field}"),
                    &event[field],
                    &json!(expected),
                );
            }
            record_mismatch(
                &mut failures,
                &format!("{label} row status"),
                &event["status"],
                &json!("200"),
            );
        }
        let position = wait_position(&td.pool, &stack, 4 * 75_600, 0).await;
        record_mismatch(
            &mut failures,
            "all four gateway-count rows burned",
            &json!([position.0, position.1]),
            &json!([4 * 75_600, 0]),
        );
        let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
        record_mismatch(
            &mut failures,
            "all four streams released their leases",
            &json!([leases.0, leases.1]),
            &json!([0, 0]),
        );
        let (status, settlement) = settle(&app, &token, &stack.pool_id).await;
        assert_eq!(status, StatusCode::OK, "gateway-count settle: {settlement}");
        record_mismatch(
            &mut failures,
            "all four gateway-count rows paid",
            &settlement["distributable_micros"],
            &json!(4 * 75_600),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 52 Ruling 2 A-145 RED: a BOM before a usage-only stream is a billed 200 with a supplier flag, leaked usage and request-limit use; the unmarked stream and BOM-alone controls pin the boundary.
#[tokio::test]
async fn a_byte_order_mark_before_a_usage_only_stream_is_a_free_failure() {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let bom = b"\xef\xbb\xbf".to_vec();
        let usage_done = concat(&[raw_usage_chunk(4, 7).as_bytes(), b"data: [DONE]\n\n"]);
        for (label, marked) in [("marked usage-only", true), ("unmarked usage-only", false)] {
            let gate = Arc::new(Notify::new());
            let body = if marked {
                concat(&[&bom, &usage_done])
            } else {
                usage_done.clone()
            };
            let mock = spawn_raw(vec![
                RawAnswer::stalled_after_sse(gate.clone(), body),
                RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
            ])
            .await;
            let app = test_app(td.pool.clone(), &mock).await;
            let token = bootstrap_admin_and_login(&td.pool, &app).await;
            let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
            request_limit(&app, &token, &stack.key_id, 1).await;
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
                .await
                .expect("usage-only headers");
            let status = response.status();
            if status == StatusCode::OK {
                let (raw, held) = read_until(response, "[DONE]").await;
                let text = String::from_utf8_lossy(&raw).to_string();
                if text.contains("\"usage\"") {
                    failures.push(format!("{label}: usage chunk leaked to the client: {text}"));
                }
                drop(held);
            } else {
                record_mismatch(
                    &mut failures,
                    &format!("{label} caller failure status"),
                    &json!(status.as_u16()),
                    &json!(502),
                );
                let _ = axum::body::to_bytes(response.into_body(), 1024 * 1024).await;
            }
            let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 100).await;
            record_free_failure(&mut failures, label, event.as_ref());
            gate.notify_one();
            let position = wait_position(&td.pool, &stack, 0, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{label} free bucket"),
                &json!([position.0, position.1]),
                &json!([0, 0]),
            );
            let leases = wait_lease_counts(&td.pool, &stack, (0, 0)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} leases"),
                &json!([leases.0, leases.1]),
                &json!([0, 0]),
            );
            let (status, next) =
                call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
            record_mismatch(
                &mut failures,
                &format!("{label} consumes no request limit"),
                &json!(status.as_u16()),
                &json!(200),
            );
            if status != StatusCode::OK {
                failures.push(format!("{label} consumed the request limit: {next}"));
            }
        }

        let mock = spawn_raw(vec![RawAnswer::sse(bom.clone())]).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        record_mismatch(
            &mut failures,
            "BOM alone at EOF caller status",
            &json!(status.as_u16()),
            &json!(200),
        );
        record_mismatch(
            &mut failures,
            "BOM alone at EOF bytes",
            &json!(raw),
            &json!(bom),
        );
        let event = wait_new_event(&app, &token, &stack, &HashSet::new()).await;
        record_mismatch(
            &mut failures,
            "BOM alone at EOF prompt cost",
            &event["cost_micros"],
            &json!(4 * PRICE_MICROS_PER_TOKEN),
        );
        if has_flag(&event, "supplier_completion_mismatch") {
            failures.push(format!("BOM alone at EOF was flagged: {event}"));
        }

        let gate = Arc::new(Notify::new());
        let mock = spawn_raw(vec![RawAnswer::stalled_after_sse(
            gate.clone(),
            bom.clone(),
        )])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        let response = app
            .clone()
            .oneshot(chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)))
            .await
            .expect("BOM-only disconnect headers");
        drop(response);
        let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 40).await;
        record_free_failure(&mut failures, "BOM alone on disconnect", event.as_ref());
        gate.notify_one();
        let position = wait_position(&td.pool, &stack, 0, 0).await;
        record_mismatch(
            &mut failures,
            "BOM alone on disconnect bucket",
            &json!([position.0, position.1]),
            &json!([0, 0]),
        );

        let mock = spawn_raw(vec![
            RawAnswer::sse(concat(&[&bom, &usage_done])),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let (status, raw) = call_bytes(
            &app,
            chat_req(&stack.key_raw, &stream_chat_body(KNOWN_MODEL)),
        )
        .await;
        if status != StatusCode::OK && status != StatusCode::BAD_GATEWAY {
            failures.push(format!("marked usage-only at EOF caller status {status}"));
        }
        if String::from_utf8_lossy(&raw).contains("\"usage\"") {
            failures.push("marked usage-only at EOF leaked its usage chunk".to_string());
        }
        let event = wait_new_event_opt(&app, &token, &stack, &HashSet::new(), 100).await;
        record_free_failure(&mut failures, "marked usage-only at EOF", event.as_ref());
        let position = wait_position(&td.pool, &stack, 0, 0).await;
        record_mismatch(
            &mut failures,
            "marked usage-only at EOF bucket",
            &json!([position.0, position.1]),
            &json!([0, 0]),
        );
        let (status, next) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        record_mismatch(
            &mut failures,
            "marked usage-only at EOF request limit",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!(
                "marked usage-only at EOF consumed the limit: {next}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 53 A-147 A-148 M04 M05: a pin, GREEN by design; its RED reason is the mutants it kills — a swept settle must not subtract twice or resurrect its lease beside two live neighbours.
#[tokio::test]
async fn a_swept_leases_settle_beside_a_live_reservation() {
    use tributary_gateway::depositor_mode as dm;
    use tributary_ledger::money::MicroUsd;
    use tributary_ledger::settle::Bucket;

    for td in test_dbs().await {
        let mock = spawn_raw(Vec::new()).await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        for (label, offset, swept) in [("equal", 0, true), ("over", -1, true), ("under", 1, false)]
        {
            let stack =
                provision_root_with_contribution(&app, &token, &mock, &[KNOWN_MODEL], 1_000_000)
                    .await;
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
                        "m16-a8-instance",
                        "m16-a8-owner",
                    )
                    .await
                    .expect("reserve")
                }
            };
            let swept_lease = reserve(100_000).await;
            let live = reserve(50_000).await;
            let third = reserve(20_000).await;
            assert_eq!(
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await,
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
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
                    .await
                    .1,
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
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await,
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
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await,
                (100_000, 0, 0),
                "{label}"
            );
            assert_eq!(lease_counts(&td.pool, &stack.pool_id).await.1, 0, "{label}");
            let clip = reserve(300_000).await;
            dm::settle_bucket_capacity_for(&td.pool, &clip, MicroUsd::new(950_000))
                .await
                .expect("settle past the contribution");
            assert_eq!(
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await,
                (1_000_000, 0, 0),
                "{label}: burned is clipped to the contribution, never above"
            );
        }
    }
}

// 54 Ruling 4 R-b A-134 RED: message-only estimation ignores tools, functions and response_schema, so a schema-bearing request that must exceed one cent is admitted; the schema-free control is served.
#[tokio::test]
async fn the_reservation_counts_the_tools() {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let mock = spawn_raw(
            (0..4)
                .map(|_| RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha", 4, 1)))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack =
            provision_root_with_contribution(&app, &token, &mock, &[KNOWN_MODEL], 10_000).await;
        let mut plain = chat_body(KNOWN_MODEL);
        plain["max_tokens"] = json!(1);
        let mut tools = plain.clone();
        tools["tools"] = json!([{
            "type": "function",
            "function": {
                "name": "lookup",
                "description": repeated_words(5_000),
                "parameters": {"type": "object", "properties": {}}
            }
        }]);
        let mut functions = plain.clone();
        functions["functions"] = json!([{
            "name": "lookup",
            "description": repeated_words(5_000),
            "parameters": {"type": "object", "properties": {}}
        }]);
        let mut response_schema = plain.clone();
        response_schema["response_schema"] = json!({
            "type": "object",
            "description": repeated_words(5_000),
            "properties": {}
        });
        let mut seen = HashSet::new();
        for (label, body) in [
            ("tools", tools),
            ("functions", functions),
            ("response_schema", response_schema),
        ] {
            let before = mock.captured_count();
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            record_mismatch(
                &mut failures,
                &format!("{label} refused at admission"),
                &json!(status.as_u16()),
                &json!(429),
            );
            record_mismatch(
                &mut failures,
                &format!("{label} never reaches upstream"),
                &json!(mock.captured_count()),
                &json!(before),
            );
            if status == StatusCode::OK {
                let event = wait_new_event(&app, &token, &stack, &seen).await;
                seen.insert(event["id"].as_str().expect("event id").to_string());
            }
            let position = wait_position(&td.pool, &stack, 0, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{label} refusal leaves money untouched"),
                &json!([position.0, position.1]),
                &json!([0, 0]),
            );
            if status != StatusCode::TOO_MANY_REQUESTS {
                failures.push(format!("{label} was served instead of refused: {response}"));
            }
        }
        let before_burned = position_row(&td.pool, &stack.pool_id, &stack.depositor_id)
            .await
            .0;
        let (status, response) = call(&app, chat_req(&stack.key_raw, &plain)).await;
        record_mismatch(
            &mut failures,
            "schema-free request admitted",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!("schema-free control was refused: {response}"));
        }
        let event = wait_new_event(&app, &token, &stack, &seen).await;
        record_mismatch(
            &mut failures,
            "schema-free control cost",
            &event["cost_micros"],
            &json!(5 * PRICE_MICROS_PER_TOKEN),
        );
        let position = wait_position(
            &td.pool,
            &stack,
            before_burned + 5 * PRICE_MICROS_PER_TOKEN,
            0,
        )
        .await;
        record_mismatch(
            &mut failures,
            "schema-free control settles",
            &json!([position.0 - before_burned, position.1]),
            &json!([5 * PRICE_MICROS_PER_TOKEN, 0]),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// 55 Ruling 3 R-a and Ruling 4 R-b RED: zero is served and two limits reserve the smaller; both zero fields must name their refusal and both orders must reserve 1000.
#[tokio::test]
async fn a_completion_limit_of_zero_is_refused_and_two_limits_reserve_the_larger() {
    let mut failures = Vec::new();
    for td in test_dbs().await {
        let mock = spawn_raw(vec![
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
            RawAnswer::json(raw_completion(KNOWN_MODEL, "alpha beta", 4, 2)),
        ])
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        request_limit(&app, &token, &stack.key_id, 1).await;
        let mut seen = HashSet::new();
        for field in ["max_tokens", "max_completion_tokens"] {
            let mut body = chat_body(KNOWN_MODEL);
            body[field] = json!(0);
            let before = mock.captured_count();
            let (status, response) = call(&app, chat_req(&stack.key_raw, &body)).await;
            record_mismatch(
                &mut failures,
                &format!("{field} zero refused"),
                &json!(status.as_u16()),
                &json!(400),
            );
            if !response.to_string().contains(field) {
                failures.push(format!(
                    "{field} zero error does not name the field: {response}"
                ));
            }
            record_mismatch(
                &mut failures,
                &format!("{field} zero refused before upstream"),
                &json!(mock.captured_count()),
                &json!(before),
            );
            record_mismatch(
                &mut failures,
                &format!("{field} zero leaves no token reservation"),
                &json!(reserved_tokens(&td.pool, &stack.key_id).await),
                &json!(0),
            );
            if let Some(event) = wait_new_event_opt(&app, &token, &stack, &seen, 100).await {
                seen.insert(event["id"].as_str().expect("event id").to_string());
                failures.push(format!("{field} zero was served and wrote a row: {event}"));
            }
            let position = wait_position(&td.pool, &stack, 0, 0).await;
            record_mismatch(
                &mut failures,
                &format!("{field} zero leaves no bucket reservation"),
                &json!([position.0, position.1]),
                &json!([0, 0]),
            );
        }
        let (status, next) = call(&app, chat_req(&stack.key_raw, &chat_body(KNOWN_MODEL))).await;
        record_mismatch(
            &mut failures,
            "zero-limit refusals consume no request limit",
            &json!(status.as_u16()),
            &json!(200),
        );
        if status != StatusCode::OK {
            failures.push(format!(
                "a zero-limit refusal consumed the request limit: {next}"
            ));
        }

        let gates: Vec<_> = (0..2).map(|_| Arc::new(Notify::new())).collect();
        let mock = spawn_raw(
            gates
                .iter()
                .map(|gate| RawAnswer::stalled_sse(gate.clone()))
                .collect(),
        )
        .await;
        let app = test_app(td.pool.clone(), &mock).await;
        let token = bootstrap_admin_and_login(&td.pool, &app).await;
        let stack = provision_root(&app, &token, &mock, &[KNOWN_MODEL]).await;
        quota_rule(&app, &token, &stack.key_id, 2_000).await;
        for (index, (older, newer)) in [(100, 1_000), (1_000, 100)].into_iter().enumerate() {
            let mut body = stream_chat_body(KNOWN_MODEL);
            body["max_tokens"] = json!(older);
            body["max_completion_tokens"] = json!(newer);
            record_mismatch(
                &mut failures,
                "two limits reserve the larger completion cap",
                &json!(tributary_gateway::quota::estimate_tokens(&body)),
                &json!(1_006),
            );
            let response = app
                .clone()
                .oneshot(chat_req(&stack.key_raw, &body))
                .await
                .expect("larger-limit reservation headers");
            record_mismatch(
                &mut failures,
                "larger-limit reservation status",
                &json!(response.status().as_u16()),
                &json!(200),
            );
            record_mismatch(
                &mut failures,
                "larger-limit quota reservation",
                &json!(reserved_tokens(&td.pool, &stack.key_id).await),
                &json!(1_006),
            );
            let (_, reserved, _) =
                position_row(&td.pool, &stack.pool_id, &stack.depositor_id).await;
            record_mismatch(
                &mut failures,
                "larger-limit bucket reservation",
                &json!(reserved),
                &json!(1_006 * PRICE_MICROS_PER_TOKEN),
            );
            drop(response);
            gates[index].notify_one();
            wait_reserved_tokens(&td.pool, &stack.key_id, 0).await;
            let position = wait_position(&td.pool, &stack, 0, 0).await;
            record_mismatch(
                &mut failures,
                "larger-limit reservation released",
                &json!([position.0, position.1]),
                &json!([0, 0]),
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
