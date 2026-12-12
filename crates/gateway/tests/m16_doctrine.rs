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
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tower::ServiceExt;
use tributary_gateway::db::{self, Db};
use tributary_ledger::chart::{AccountCode, OwnerKind};
use tributary_ledger::{Ledger, SqlLedger};

/// The supplier completion-count mismatch tolerance defaults to two percent.
const DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT: i64 = 2;
const WORD_TOKENIZER_ID: &str = "m16-word-v1";
const KNOWN_MODEL: &str = "m16-word";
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
                "contributed_micros": 1_000_000_000_i64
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
    for _ in 0..100 {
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

#[derive(Clone)]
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
                                tokio::time::sleep(Duration::from_millis(100)).await;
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

async fn call_bytes(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024 * 1024)
        .await
        .expect("response body");
    (status, bytes.to_vec())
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
    let mut answer: Value =
        serde_json::from_slice(&raw_completion(KNOWN_MODEL, text, 4, completion))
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

// 11 R4a M16 RED on main at c000104: quota settles 17 supplier tokens rather than 14 gateway tokens, so the second request is denied and burn is 2550 per request.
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
        body["max_tokens"] = json!(0);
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
                    "limit_tokens": 20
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
            answer("alpha beta", 1_200, 2),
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
            (tools, 1_200, false),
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

// 19 R19 A-106 A-107 RED at c4036ae: negative and above-one-billion supplier counts remain evidence, can drive the window negative, and are not replaced by an estimate or gateway count.
#[tokio::test]
async fn a_supplier_count_that_is_negative_or_absurd_is_refused_as_evidence_it_counts_as_zero_and_is_flagged_and_the_billed_count_is_the_gateways_or_the_estimate_when_there_is_none()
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
        let estimate = tributary_gateway::quota::estimate_tokens(&request);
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
            estimate * PRICE_MICROS_PER_TOKEN,
            "{negative}"
        );
        assert_eq!(
            usage_window_tokens(&app, &token, &stack).await,
            json!(10 + estimate)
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
            estimate * PRICE_MICROS_PER_TOKEN,
            "{absurd}"
        );
        assert_eq!(
            usage_window_tokens(&absurd_app, &token, &absurd_stack).await,
            json!(estimate)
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
