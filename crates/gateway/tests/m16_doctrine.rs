mod common;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::{Captured, MockUpstream, TEST_UPSTREAM_KEY, test_app, test_dbs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;
use tributary_gateway::db;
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
