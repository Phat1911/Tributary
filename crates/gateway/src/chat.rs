//! `POST /v1/chat/completions` — OpenAI-compatible proxy with metering.
//!
//! Full SPEC §5 lifecycle as of M2: (1) auth (pool-scoped key); (2) pool
//! house rules (status + model allowlist); (3) quota/rate check BEFORE any
//! upstream work (rule 4); (4) provider-key selection (first-available) +
//! per-use decrypt; (5) forward/stream with token extraction; (6) append
//! `usage_events` (now attributing pool + provider key); (7) health signals
//! (M4+).

use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::Response;
use futures_util::{FutureExt, StreamExt};
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use crate::classifier::{self, ScoreContext};
use crate::db::{self, UsageEvent};
use crate::depositor_mode::RoutingPolicy;
use crate::error::ApiError;
use crate::keys::AuthedKey;
use crate::quota::{Decision, QuotaSubject};
use crate::routing;
use crate::sse::{SseMeter, UsageOutcome};
use crate::state::AppState;
use tributary_ledger::money::MicroUsd;
use tributary_ledger::settle::Bucket;

/// Non-streaming calls may buffer; streaming calls must never hit it.
const NON_STREAM_TIMEOUT: Duration = Duration::from_secs(120);
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const RESERVATION_RENEWAL_INTERVAL: Duration = Duration::from_secs(1);

/// Everything resolved during admission (before any upstream call).
struct Admission {
    requested_model: String,
    prompt_body: Value,
    tokenizer: Option<tributary_recount::PreparedTokenizer>,
    strip_injected_usage: bool,
    estimate_tokens: i64,
    trust_declared_reasoning: bool,
    provider_key_id: String,
    subject: QuotaSubject,
    admitted_at: i64,
    /// M9 depositor mode (root pools only): the resolved bucket, the
    /// depositor whose key serves it, and the priced estimate reserved
    /// against their bucket capacity (A-020, bucket edition). `None` on
    /// V1 org pools — they never attribute and never reserve.
    root: Option<RootRouting>,
    renter_wallet: Option<String>,
}

/// The root-pool half of an admission: enough to settle the bucket
/// reservation at response end and to write attribution with the usage
/// row (attribution attaches at SETTLE — invariant 11).
#[derive(Clone)]
struct RootRouting {
    depositor_id: String,
    bucket: Bucket,
    reservation: crate::depositor_mode::CapacityReservation,
}

// A-103 A-104 A-105
struct ReservationGuard {
    state: AppState,
    reservation: Option<crate::quota::Reservation>,
    root: Option<RootRouting>,
}

impl ReservationGuard {
    fn new(state: AppState, reservation: crate::quota::Reservation) -> Self {
        Self {
            state,
            reservation: Some(reservation),
            root: None,
        }
    }

    fn attach_root(&mut self, root: RootRouting) {
        self.root = Some(root);
    }

    async fn release(mut self) {
        self.finish(None).await;
    }

    async fn settle(mut self, actual: MicroUsd) {
        self.finish(Some(actual)).await;
    }

    async fn finish(&mut self, actual: Option<MicroUsd>) {
        finish_reservations(
            self.state.clone(),
            self.reservation.clone(),
            self.root.clone(),
            actual,
        )
        .await;
        self.reservation = None;
        self.root = None;
    }

    async fn renew(&self) {
        if let Some(reservation) = &self.reservation {
            self.state.quota.renew(&self.state.db, reservation).await;
        }
        if let Some(root) = &self.root
            && let Err(err) = crate::depositor_mode::renew_bucket_capacity_for(
                &self.state.db,
                &root.reservation,
                db::now_ms(),
            )
            .await
        {
            tracing::warn!("bucket capacity renewal failed: {err:#}");
        }
    }
}

async fn finish_reservations(
    state: AppState,
    reservation: Option<crate::quota::Reservation>,
    root: Option<RootRouting>,
    actual: Option<MicroUsd>,
) {
    if let Some(ctx) = root {
        let result = match actual {
            Some(actual) => {
                crate::depositor_mode::settle_bucket_capacity_for(
                    &state.db,
                    &ctx.reservation,
                    actual,
                )
                .await
            }
            None => {
                crate::depositor_mode::release_bucket_capacity_for(&state.db, &ctx.reservation)
                    .await
            }
        };
        if let Err(err) = result {
            tracing::error!("bucket capacity finish failed: {err:#}");
            if actual.is_some() {
                let _ =
                    crate::depositor_mode::release_bucket_capacity_for(&state.db, &ctx.reservation)
                        .await;
            }
        }
    }
    if let Some(reservation) = reservation {
        state.quota.release(&state.db, &reservation).await;
    }
}

impl Drop for ReservationGuard {
    fn drop(&mut self) {
        let state = self.state.clone();
        let reservation = self.reservation.take();
        let root = self.root.take();
        if reservation.is_some() || root.is_some() {
            let postgres = state.db.postgres();
            if postgres && let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(finish_reservations(
                    state.clone(),
                    reservation.clone(),
                    root.clone(),
                    None,
                ));
            }
            // A-117: dropped guards finish on a runtime that outlives the request runtime.
            let cleanup = std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(runtime) = runtime {
                    runtime.block_on(finish_reservations(state, reservation, root, None));
                }
            });
            if postgres {
                drop(cleanup);
            } else if cleanup.join().is_err() {
                tracing::error!("reservation cleanup thread panicked");
            }
        }
    }
}

/// The model-not-allowed reject: one shared 400 for every locally denied
/// model (allowlist or otherwise).
fn model_not_allowed(model: &str) -> ApiError {
    ApiError::BadRequest(format!("Model '{model}' is not allowed for this pool."))
}

/// D37 allowlist: the fields each provider kind may have dropped before
/// forwarding, as `(provider_kind, field)` pairs. EXPLICIT by design —
/// no generic unknown-field stripping (that would be a converter, which
/// the product deliberately is not). Budget: ≤ 3 pairs per kind, forever.
const PROVIDER_FIELD_DROPS: &[(&str, &str)] = &[("gemini", "store")];

/// Applies the D37 per-kind field drops IN PLACE, negation-only: a field
/// is removed solely when its value is the literal `false`. A truthy
/// value stays in the payload and its upstream rejection (if any)
/// propagates as the honest signal — the gateway never guesses whether a
/// member MEANT the field.
fn apply_provider_field_drops(provider: &str, body: &mut Value) {
    for (kind, field) in PROVIDER_FIELD_DROPS {
        if provider == *kind && body.get(*field) == Some(&Value::Bool(false)) {
            // A chat body is always a JSON object (the handler parsed it
            // as one); as_object_mut is therefore infallible here.
            body.as_object_mut()
                .expect("chat body is a JSON object")
                .remove(*field);
        }
    }
}

pub async fn chat_completions(
    State(state): State<AppState>,
    auth: AuthedKey,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let mut request_body: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?;
    let is_stream = request_body
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if request_body
        .get("stream_options")
        .is_some_and(|options| !options.is_object())
    {
        return Err(ApiError::BadRequest(
            "stream_options must be an object".to_string(),
        ));
    }
    crate::quota::validate_completion_limits(&request_body).map_err(ApiError::BadRequest)?;

    // --- House rules: pool must be active, model must be allowed. --------
    let pool = routing::pool_info(&state.db, &auth.pool_id)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("pool lookup failed: {e}")))?
        .ok_or_else(|| ApiError::Unauthorized)?;
    if pool.status != "active" {
        return Err(ApiError::Forbidden("This pool is disabled.".to_string()));
    }
    let requested_model = request_body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();

    // Client source IP: used by the IP allowlist, the per-key IP
    // history, and (when geoip is compiled in) the travel check.
    let client_ip = tributary_common::net::client_ip(&headers);

    if !pool.allowlist.is_empty() && !pool.allowlist.iter().any(|m| m == &requested_model) {
        // House rule (SPEC §3.1 "model allowlists") — rejected locally,
        // upstream never sees the request.
        return Err(model_not_allowed(&requested_model));
    }
    let tokenizer = state.recount.prepare(&requested_model).map_err(|err| {
        tracing::error!("tokenizer verification failed for {requested_model}: {err}");
        ApiError::ServiceUnavailable(format!(
            "Model '{requested_model}' cannot be served without its verified tokenizer."
        ))
    })?;

    // --- M4 IP allowlist (SPEC §9): fail-closed CIDR matching. ------------
    let cidrs_raw = db::ip_allowlist_cidrs(&state.db, &auth.id)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("allowlist lookup failed: {e}")))?;
    let parsed_cidrs: Vec<_> = cidrs_raw
        .iter()
        .filter_map(|c| tributary_common::net::Cidr::parse(c))
        .collect();
    // Fail-CLOSED on corruption (final-scan 1.3): rows that exist but
    // cannot parse (bad restore, manual SQL) must DENY — a key with
    // unparseable pinning rows silently serving from anywhere is the
    // opposite of an allowlist. (Zero rows at all stays dormant by
    // design — pinning is opt-in.)
    let verdict = if !cidrs_raw.is_empty() && parsed_cidrs.is_empty() {
        tributary_common::net::AllowlistVerdict::Denied
    } else {
        tributary_common::net::evaluate_allowlist(&parsed_cidrs, &client_ip)
    };
    if let tributary_common::net::AllowlistVerdict::Denied = verdict {
        // Denied: audit row (the J4 proof) — the source IP is the whole
        // story, no queue/email spam (misconfigured clients are loud, not
        // malicious).
        tributary_control::audit::record(
            &state.db,
            tributary_control::audit::AuditEntry {
                org_id: Some(&pool.org_id),
                actor_id: "system",
                actor_email: "system@tributary.internal",
                action: "security.ip_allowlist_denied",
                target_kind: tributary_control::audit::TargetKind::PoolKey,
                target_id: &auth.id,
                before: None,
                after: Some(json!({
                    "key_prefix": auth.key_prefix,
                    "ip": client_ip,
                    "cidrs": cidrs_raw,
                })),
                ip: Some(&client_ip),
            },
        )
        .await;
        return Err(ApiError::Forbidden(
            "This key is restricted to configured IP ranges.".to_string(),
        ));
    }

    // --- Rule 4: quota + rate check BEFORE any upstream call. ------------
    let subject = QuotaSubject {
        pool_key_id: auth.id.clone(),
        user_id: auth.user_id.clone(),
        pool_id: auth.pool_id.clone(),
    };
    let now = db::now_ms();
    if let Decision::Deny {
        message,
        reset_at_ms,
    } = state
        .quota
        .check(&state.db, &subject, now)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("quota check failed: {e}")))?
    {
        return Err(
            quota_denied(&state, &pool, &auth, message, reset_at_ms, now, &client_ip).await,
        );
    }

    let estimate = crate::quota::estimate_tokens(&request_body);
    let renter_wallet = if pool.kind == "root" {
        let wallet = state.quota.wallet();
        if !wallet.has_chain() {
            return Err(ApiError::PaymentRequired {
                code: "insufficient_balance".into(),
                message: "this gateway has no chain door".into(),
            });
        }
        let balance = wallet
            .balance(&state.db, auth.user_id.as_deref().unwrap_or_default())
            .await
            .map_err(|_| {
                ApiError::ServiceUnavailable(
                    "the chain balance could not be read; the request was not served".into(),
                )
            })?;
        let estimate_micros = crate::depositor_mode::price_estimate(&request_body).micros();
        if estimate_micros > balance.spendable_micros {
            let wallet_name = balance.wallet.as_deref().unwrap_or("your bound wallet");
            return Err(ApiError::PaymentRequired {
                code: "insufficient_balance".into(),
                message: format!(
                    "Insufficient prepaid balance: top up wallet {wallet_name}; the request estimate is {estimate_micros} micro-USDC and spendable is {} micro-USDC.",
                    balance.spendable_micros
                ),
            });
        }
        balance.wallet
    } else {
        // rule 10
        None
    };

    // --- M4 per-key IP history + impossible travel (dormant default). ----
    // Country resolution only exists when a GeoLite2 db + the geoip feature
    // are both present; NoGeo keeps this a pure history write.
    let country = state.geo.country_of(&client_ip);
    let prior = db::prior_countries_for_key(&state.db, &auth.id, &client_ip)
        .await
        .unwrap_or_default();
    if let Err(err) =
        db::record_key_ip(&state.db, &auth.id, &client_ip, country.as_deref(), now).await
    {
        // History is telemetry, not metering — log and continue.
        tracing::warn!("key ip history write failed (continuing): {err:#}");
    }
    if crate::geo::travel_verdict(&prior, country.as_deref()) {
        tributary_control::security::detect(
            &state.db,
            state.config.smtp.as_ref(),
            &tributary_control::security::Detection {
                org_id: &pool.org_id,
                pool_id: Some(&auth.pool_id),
                pool_key_id: Some(&auth.id),
                user_id: auth.user_id.as_deref(),
                kind: tributary_control::security::DetectionKind::ImpossibleTravel,
                severity: None,
                score_bp: None,
                detail: json!({
                    "key_prefix": auth.key_prefix,
                    "ip": client_ip,
                    "country": country,
                    "prior_countries": prior,
                }),
                email: true,
            },
        )
        .await;
    }

    // --- D32: distinct-IP concurrency (alert-only). -------------------------
    // One key seen from ≥2 distinct shared networks (/24 v4, /64 v6)
    // inside the org's sliding window = the credential-sharing signal.
    // Runs AFTER this request's IP upsert so "now" counts; one row per
    // (key, ip) keeps the query the size of the active source set.
    // ALERT-ONLY by director directive: detection never denies here.
    // De-duplication (A-021) is a DB invariant — the partial unique index
    // on OPEN d32 flags (migration 0012) — not a count-then-insert race;
    // `detect` resolves staleness/superseding on its own.
    {
        let window_secs = state
            .org_settings
            .concurrency_window_secs(&state.db, &pool.org_id)
            .await;
        let window_ms = window_secs * 1000;
        let active = db::active_ips_for_key(&state.db, &auth.id, now - window_ms)
            .await
            .unwrap_or_default();
        // Collapse each source to its shared network; unparseable sources
        // ("local", garbage XFF) are skipped, never guessed.
        let mut networks: Vec<std::net::IpAddr> = active
            .iter()
            .filter_map(|ip| tributary_common::net::parse_shared_network(ip))
            .collect();
        networks.sort();
        networks.dedup();
        if networks.len() >= 2 {
            tributary_control::security::detect(
                &state.db,
                state.config.smtp.as_ref(),
                &tributary_control::security::Detection {
                    org_id: &pool.org_id,
                    pool_id: Some(&auth.pool_id),
                    pool_key_id: Some(&auth.id),
                    user_id: auth.user_id.as_deref(),
                    kind: tributary_control::security::DetectionKind::DistinctIpConcurrency,
                    severity: None,
                    score_bp: None,
                    detail: json!({
                        "key_prefix": auth.key_prefix,
                        "ip": client_ip,
                        "shared_networks": networks.iter()
                            .map(|n| n.to_string())
                            .collect::<Vec<_>>(),
                        "window_secs": window_secs,
                        "note": "same pool key used from multiple networks — likely credential sharing (alert-only)",
                    }),
                    email: true,
                },
            )
            .await;
        }
    }

    // --- M4 classifier scoring (D28): async off-hot-path. The spawn only ----
    // acts when the org configured a classifier; the prompt text leaves
    // this scope exclusively inside the scoring task (never stored).
    classifier::spawn_scoring(
        state.clone(),
        ScoreContext {
            org_id: pool.org_id.clone(),
            pool_id: auth.pool_id.clone(),
            pool_key_id: auth.id.clone(),
            key_prefix: auth.key_prefix.clone(),
            user_id: auth.user_id.clone(),
            model: requested_model.clone(),
            prompt_text: classifier::extract_prompt(&request_body),
        },
    );

    // --- A-020: reserve BEFORE any upstream work (reserve→settle→release).
    // `check` above is the cheap deny; this is the atomic one — a
    // concurrent burst cannot fit N× through a cap sized for one, because
    // each request's estimate is conditionally deducted from the window's
    // bucket BEFORE the upstream call, in one row-locked UPDATE.
    let reservation = match state
        .quota
        .reserve(&state.db, &subject, estimate, now)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("quota reserve failed: {e}")))?
    {
        Ok(reservation) => reservation,
        Err(decision) => {
            let Decision::Deny {
                message,
                reset_at_ms,
            } = decision
            else {
                unreachable!("reserve denies with Decision::Deny")
            };
            return Err(
                quota_denied(&state, &pool, &auth, message, reset_at_ms, now, &client_ip).await,
            );
        }
    };
    let mut reservation_guard = ReservationGuard::new(state.clone(), reservation);

    // --- Key selection + per-use decrypt (SPEC §5 steps 4–5). ------------
    // M9: root pools route through the depositor-mode registry (bucket
    // resolution → eligibility → weighted pick → bucket-capacity
    // reserve, ALL before any upstream call); org pools keep the V1
    // first-available selection, byte-identical (invariant 9).
    let mut root: Option<RootRouting> = None;
    let selected = if pool.kind == "root" {
        let (row, routing_ctx) =
            select_depositor_key(&state, &auth.pool_id, &requested_model, &request_body).await?;
        root = Some(routing_ctx);
        row
    } else {
        routing::select_provider_key(&state.db, &auth.pool_id)
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("provider key selection failed: {e}")))?
            .ok_or_else(|| {
                ApiError::ServiceUnavailable(
                    "No provider key is available for this pool.".to_string(),
                )
            })?
    };
    if let Some(ctx) = root.clone() {
        reservation_guard.attach_root(ctx);
    }
    let upstream_key = routing::decrypt_provider_key(&state.config.master_key, &selected)?;

    // --- D37: provider-kind field drops (negation-only). -------------------
    // Google's OpenAI-COMPATIBLE endpoint 400s on OpenAI's `store` field
    // ("Unknown name 'store': Cannot find field") instead of ignoring it —
    // proven live 2026-10-27 when a member agent sent `store:false` with
    // every request. The ruling (D37): the gateway may drop a BOUNDED,
    // EXPLICIT per-kind set of fields, NEGATION-ONLY (a literal `false`),
    // and never for other provider kinds — a compat affordance in the
    // same spirit as the stream_options injection below, NOT format
    // conversion. The budget is ≤ 3 fields per kind, forever; growing it
    // is a doctrine smell (converter drift) and goes to the director.
    apply_provider_field_drops(&selected.provider, &mut request_body);

    // Ask upstream for stream usage when the client didn't; remember whether
    // the resulting usage chunk must then be stripped downstream.
    let mut strip_injected_usage = false;
    if is_stream {
        let client_asked = request_body
            .pointer("/stream_options/include_usage")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !client_asked {
            request_body["stream_options"]["include_usage"] = Value::Bool(true);
            strip_injected_usage = true;
        }
    }

    let url = format!("{}/chat/completions", selected.base_url);
    let mut upstream = state
        .http
        .post(&url)
        .bearer_auth(upstream_key.as_str())
        .json(&request_body);
    if !is_stream {
        upstream = upstream.timeout(NON_STREAM_TIMEOUT);
    }
    let response = match upstream.send().await {
        Ok(response) => response,
        Err(e) => {
            tracing::warn!("upstream request failed: {e:#}");
            reservation_guard.release().await;
            return Err(ApiError::BadGateway("upstream request failed".to_string()));
        }
    };

    let one_answer = match request_body.get("n") {
        None | Some(Value::Null) => true,
        value => tributary_recount::choice_index(value) == Some(1),
    };
    let trust_declared_reasoning = tokenizer
        .as_ref()
        .is_some_and(tributary_recount::PreparedTokenizer::reasoning)
        && one_answer;
    let admission = Admission {
        requested_model,
        prompt_body: request_body.clone(),
        tokenizer,
        strip_injected_usage,
        estimate_tokens: estimate,
        trust_declared_reasoning,
        provider_key_id: selected.id,
        subject,
        admitted_at: now,
        root,
        renter_wallet,
    };

    let status = response.status();
    let response_is_stream = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("text/event-stream"))
        });
    if !status.is_success() || !response_is_stream {
        // Buffered path: non-streaming responses and upstream errors.
        buffered_response(state, auth, admission, response, started, reservation_guard).await
    } else {
        // Streaming success: SSE passthrough with metering.
        streaming_response(state, auth, admission, response, started, reservation_guard).await
    }
}

/// The rule-4 deny: 429 + `Retry-After` + the audit row that makes a cap
/// firing provable (M4 amended done-when, D31) — shared by the cheap
/// `check` deny and A-020's reserve deny so both leave the same trace.
async fn quota_denied(
    state: &crate::state::AppState,
    pool: &crate::routing::PoolInfo,
    auth: &AuthedKey,
    message: String,
    reset_at_ms: i64,
    now: i64,
    client_ip: &str,
) -> ApiError {
    let retry_after_secs = ((reset_at_ms - now) / 1000).max(1);
    // Audit row only: a cap firing is house rules working, not a leak
    // signal — no review flag, no email.
    tributary_control::audit::record(
        &state.db,
        tributary_control::audit::AuditEntry {
            org_id: Some(&pool.org_id),
            actor_id: "system",
            actor_email: "system@tributary.internal",
            action: "security.quota_denied",
            target_kind: tributary_control::audit::TargetKind::PoolKey,
            target_id: &auth.id,
            before: None,
            after: Some(json!({
                "key_prefix": auth.key_prefix,
                "message": message,
                "reset_at_ms": reset_at_ms,
            })),
            ip: Some(client_ip),
        },
    )
    .await;
    ApiError::TooManyRequests {
        message,
        retry_after_secs,
    }
}

/// M9 root-pool selection: bucket resolution → eligibility → weighted
/// pick (pro-rata by claims.contributed — D43's ROUTING half) →
/// bucket-capacity reserve (the A-020 reserve step, bucket edition).
/// Every refusal answers 429 in the OpenAI "no capacity" shape BEFORE
/// any upstream call (invariants 5 and 6); a misfit or revoked key is
/// never dialed, and an overdrawn bucket never leaks a request through.
///
/// A-052 fix (2026-11-19, founder-ruled in-doctrine): a pick whose
/// reserve is REFUSED falls back to the bucket's remaining candidates —
/// capacity that exists must be reachable. The request 429s only when
/// every candidate refused (or none was eligible): the refusal then
/// names real exhaustion, not a dead-weight pick.
async fn select_depositor_key(
    state: &AppState,
    pool_id: &str,
    model: &str,
    body: &Value,
) -> Result<(tributary_control::db::ProviderKeyRow, RootRouting), ApiError> {
    use crate::depositor_mode as dm;

    /// The 429 "no capacity" shape naming the bucket (the OpenAI
    /// convention for exhausted upstream capacity).
    fn no_capacity(note: String) -> ApiError {
        ApiError::TooManyRequests {
            message: format!("No depositor capacity available for this model: {note}"),
            retry_after_secs: 1,
        }
    }

    // Bucket fit: the registry decides which bucket serves this model.
    let bucket = dm::bucket_for_model(&state.db, pool_id, model)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("bucket resolution failed: {e}")))?
        .ok_or_else(|| no_capacity("no deposited key serves it in this pool".to_string()))?;
    // A-050: candidates per the serves-contract (a prefix-declaring key
    // is NOT exiled by a longer declaration elsewhere in the pool).
    let keys = dm::keys_for_model(&state.db, pool_id, model, &bucket)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("bucket registry read failed: {e}")))?;
    let eligible = dm::eligible_keys(&keys);
    if eligible.is_empty() {
        return Err(no_capacity(format!(
            "every key in bucket {}/{} is unhealthy or its contribution is exhausted",
            bucket.provider, bucket.model_family
        )));
    }
    // Weighted pick (weights ARE claims.contributed in the bucket), then
    // the capacity reserve. A-052: refusal excludes the key and re-picks
    // among the rest — members are served while ANY candidate can hold
    // the estimate. (`select` borrows an OWNED slice — the stub
    // contract's shape; cloning the handful of eligible keys is cheap
    // and carries no key material.)
    let mut candidates: Vec<dm::DepositorKey> = eligible.iter().map(|key| (*key).clone()).collect();
    let estimate = dm::price_estimate(body);
    // The fallback loop's answer: the first candidate whose reserve holds.
    let (picked, reservation) = loop {
        // Clone the pick out of the slice: the fallback below mutates the
        // candidate list, so nothing may hold a borrow across it.
        let candidate = dm::policy().select(&candidates, dm::next_draw()).cloned();
        let Some(candidate) = candidate else {
            return Err(no_capacity(
                "no eligible key carries routing weight".to_string(),
            ));
        };
        if let Ok(reservation) = dm::reserve_bucket_capacity_for(
            &state.db,
            &candidate.provider_key_id,
            &candidate.bucket,
            estimate,
            state.quota.instance(),
            state.quota.owner(),
        )
        .await
        {
            break (candidate, reservation);
        }
        // This candidate cannot hold the estimate: drop it (not the
        // request) and re-pick from the survivors.
        let refused_id = candidate.provider_key_id.clone();
        candidates.retain(|key| key.provider_key_id != refused_id);
        if candidates.is_empty() {
            return Err(ApiError::TooManyRequests {
                message: format!(
                    "bucket capacity exhausted: the estimated burn would exceed every depositor's contributed value in bucket {}/{}",
                    bucket.provider, bucket.model_family
                ),
                retry_after_secs: 1,
            });
        }
    };
    // The picked key's OWN declared family is the accounting bucket —
    // capacity, attribution, and earnings all book there (A-050).
    // Full key row only NOW, for the per-use decrypt — ciphertext never
    // came near any routing decision (secrets convention).
    let row =
        match tributary_control::db::provider_key_by_id(&state.db, &picked.provider_key_id).await {
            Ok(Some(row)) => row,
            Ok(None) => {
                let _ = dm::release_bucket_capacity_for(&state.db, &reservation).await;
                return Err(ApiError::ServiceUnavailable(
                    "The selected depositor key vanished before the call.".to_string(),
                ));
            }
            Err(err) => {
                let _ = dm::release_bucket_capacity_for(&state.db, &reservation).await;
                return Err(ApiError::Internal(anyhow::anyhow!(
                    "depositor key load failed: {err}"
                )));
            }
        };
    Ok((
        row,
        RootRouting {
            depositor_id: picked.depositor_id.clone(),
            bucket: picked.bucket.clone(),
            reservation,
        },
    ))
}

async fn buffered_response(
    state: AppState,
    auth: AuthedKey,
    admission: Admission,
    response: reqwest::Response,
    started: Instant,
    reservation_guard: ReservationGuard,
) -> Result<Response, ApiError> {
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => {
            reservation_guard.release().await;
            return Err(ApiError::BadGateway(format!(
                "upstream body read failed: {err}"
            )));
        }
    };
    let (mut outcome, completion_text, declared_reasoning_tokens, valid_answer, answer_uncounted) =
        parse_nonstream_usage(&bytes);
    let success = status.is_success() && valid_answer;
    let metered_status = if success {
        status.as_u16()
    } else if status.is_success() {
        502
    } else {
        status.as_u16()
    };
    let model = admission.requested_model.clone();
    let latency_ms = started.elapsed().as_millis().min(i64::MAX as u128) as i64;
    let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(1);
    tokio::spawn(async move {
        let _ = tx.send(Ok(bytes)).await;
        let (mut recount, mut bounds) = match recount_with_renewal(
            &reservation_guard,
            admission.tokenizer.clone(),
            admission.prompt_body.clone(),
            completion_text,
            declared_reasoning_tokens,
        )
        .await
        {
            Ok(recount) => recount,
            Err(err) => {
                tracing::error!("recount failed after buffered response: {err}");
                reservation_guard.release().await;
                return;
            }
        };
        bounds.answer_uncounted = answer_uncounted;
        reconcile_usage(
            &mut outcome,
            &mut recount,
            &admission.prompt_body,
            admission.estimate_tokens,
            success,
            admission.trust_declared_reasoning,
            &admission.requested_model,
            admission.tokenizer.as_ref(),
            bounds,
        );
        let cost_micros = usage_cost(admission.root.as_ref(), &recount);
        let event = UsageEvent {
            id: db::new_id(),
            ts: db::now_ms(),
            pool_key_id: auth.id,
            user_id: auth.user_id,
            pool_id: Some(auth.pool_id),
            provider_key_id: Some(admission.provider_key_id.clone()),
            model,
            prompt_tokens: outcome.prompt_tokens,
            completion_tokens: outcome.completion_tokens,
            cost_micros,
            latency_ms,
            status: metered_status.to_string(),
        };
        let attribution = admission.root.as_ref().map(|ctx| db::UsageAttribution {
            depositor_id: &ctx.depositor_id,
            bucket_provider: &ctx.bucket.provider,
            bucket_model_family: &ctx.bucket.model_family,
            renter_wallet: admission.renter_wallet.as_deref(),
        });
        if let Err(err) =
            db::insert_usage_event_with_recount(&state.db, &event, attribution, &recount).await
        {
            tracing::error!("usage insert failed after buffered response: {err}");
            reservation_guard.release().await;
            return;
        }
        if success {
            state
                .quota
                .record_request(&admission.subject, admission.admitted_at);
        }
        reservation_guard.settle(MicroUsd::new(cost_micros)).await;
    });
    let body_stream =
        futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|b| (b, rx)) });
    let mut response = Response::builder().status(StatusCode::from_u16(status.as_u16()).unwrap());
    if let Some(content_type) = content_type {
        response = response.header(header::CONTENT_TYPE, content_type);
    } else {
        response = response.header(header::CONTENT_TYPE, "application/json");
    }
    response
        .body(Body::from_stream(body_stream))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("response build failed: {e}")))
}

/// Success path for streaming: spawns the meter task, returns the passthrough
/// body immediately. The usage row is written when the upstream stream ends.
async fn streaming_response(
    state: AppState,
    auth: AuthedKey,
    admission: Admission,
    response: reqwest::Response,
    started: Instant,
    reservation_guard: ReservationGuard,
) -> Result<Response, ApiError> {
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| "text/event-stream".to_string());

    let mut upstream = response.bytes_stream();
    let strip_injected_usage = admission.strip_injected_usage;
    let mut meter = SseMeter::new(strip_injected_usage);
    let mut initial = Vec::new();
    let mut initial_raw = Vec::new();
    let mut received_bytes = false;
    let mut failed_before_token = false;
    let mut ended_clean = false;
    loop {
        let next = if received_bytes {
            match tokio::time::timeout(STREAM_IDLE_TIMEOUT, upstream.next()).await {
                Ok(next) => next,
                Err(_) => {
                    failed_before_token = true;
                    break;
                }
            }
        } else {
            let Some(next) = upstream.next().now_or_never() else {
                break;
            };
            next
        };
        match next {
            Some(Ok(bytes)) => {
                received_bytes = true;
                initial_raw.extend_from_slice(&bytes);
                initial.extend(meter.feed(&bytes));
                if !meter.counted_completion_text().is_empty() {
                    break;
                }
            }
            Some(Err(_)) => {
                failed_before_token = true;
                break;
            }
            None => {
                ended_clean = true;
                break;
            }
        }
    }
    if meter.has_error()
        || (!meter.has_byte_order_mark()
            && (failed_before_token || ended_clean)
            && meter.counted_completion_text().is_empty())
    {
        reservation_guard.release().await;
        return Err(ApiError::BadGateway(
            "upstream stream ended before its first token".to_string(),
        ));
    }

    let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(32);
    let db = state.db.clone();
    let pool_key_id = auth.id;
    let user_id = auth.user_id;
    let pool_id = auth.pool_id;
    let provider_key_id = admission.provider_key_id.clone();
    let requested_model = admission.requested_model;
    let prompt_body = admission.prompt_body;
    let estimate_tokens = admission.estimate_tokens;
    let tokenizer = admission.tokenizer;
    let trust_declared_reasoning = admission.trust_declared_reasoning;
    let subject = admission.subject;
    let admitted_at = admission.admitted_at;
    // M9: the root-pool routing context rides into the task so the
    // metering write can attribute and settle the bucket reservation.
    let root = admission.root;
    let renter_wallet = admission.renter_wallet;
    let mut last_renewal = Instant::now() - RESERVATION_RENEWAL_INTERVAL;
    let mut delivered = SseMeter::new(strip_injected_usage);
    let mut awaiting_delivery = Vec::new();
    let mut client_closed = false;
    tokio::spawn(async move {
        if !initial.is_empty() {
            if tx.send(Ok(Bytes::from(initial))).await.is_err() {
                client_closed = true;
            } else {
                delivered.feed(&initial_raw);
            }
        }
        while !client_closed {
            let next = tokio::select! {
                _ = tx.closed() => {
                    client_closed = true;
                    break;
                }
                next = tokio::time::timeout(STREAM_IDLE_TIMEOUT, upstream.next()) => next,
            };
            let bytes = match next {
                Ok(Some(Ok(bytes))) => bytes,
                Ok(Some(Err(_))) => {
                    tracing::warn!("upstream stream aborted");
                    break;
                }
                Ok(None) => break,
                Err(_) => break,
            };
            awaiting_delivery.extend_from_slice(&bytes);
            let forward = meter.feed(&bytes);
            let forwarded = !forward.is_empty();
            if forwarded && tx.send(Ok(Bytes::from(forward))).await.is_err() {
                client_closed = true;
                break;
            }
            if forwarded {
                delivered.feed(&awaiting_delivery);
                awaiting_delivery.clear();
            }
            if forwarded && last_renewal.elapsed() >= RESERVATION_RENEWAL_INTERVAL {
                reservation_guard.renew().await;
                last_renewal = Instant::now();
            }
        }
        if !client_closed {
            let tail = meter.finish();
            if !tail.is_empty() && tx.send(Ok(Bytes::from(tail))).await.is_err() {
                client_closed = true;
            }
        }
        drop(tx);

        let meter = if client_closed { delivered } else { meter };
        let failed = meter.has_error();
        let metered = !meter.usage_only()
            && (meter.has_byte_order_mark() || !meter.counted_completion_text().is_empty());
        if client_closed && !metered {
            reservation_guard.release().await;
            return;
        }
        let mut outcome: UsageOutcome = meter.outcome();
        let (mut recount, mut bounds) = match recount_with_renewal(
            &reservation_guard,
            tokenizer.clone(),
            prompt_body.clone(),
            meter.counted_completion_text(),
            meter.declared_reasoning_tokens(),
        )
        .await
        {
            Ok(recount) => recount,
            Err(err) => {
                tracing::error!("recount failed after stream: {err}");
                reservation_guard.release().await;
                return;
            }
        };
        bounds.answer_uncounted = meter.answer_uncounted();
        reconcile_usage(
            &mut outcome,
            &mut recount,
            &prompt_body,
            estimate_tokens,
            metered,
            trust_declared_reasoning,
            &requested_model,
            tokenizer.as_ref(),
            bounds,
        );
        if failed {
            recount.recount_flags_json = "[]".to_string();
        }
        // R27
        if client_closed && !outcome.exact {
            let mut flags: Vec<String> =
                serde_json::from_str(&recount.recount_flags_json).unwrap_or_default();
            flags.retain(|flag| flag != "supplier_prompt_undercount");
            recount.recount_flags_json =
                serde_json::to_string(&flags).unwrap_or_else(|_| "[]".to_string());
        }
        let cost_micros = if metered {
            usage_cost(root.as_ref(), &recount)
        } else {
            0
        };
        let event = UsageEvent {
            id: db::new_id(),
            ts: db::now_ms(),
            pool_key_id,
            user_id,
            pool_id: Some(pool_id),
            provider_key_id: Some(provider_key_id.clone()),
            model: requested_model,
            prompt_tokens: outcome.prompt_tokens,
            completion_tokens: outcome.completion_tokens,
            cost_micros,
            latency_ms: started.elapsed().as_millis().min(i64::MAX as u128) as i64,
            status: if failed || !metered { "502" } else { "200" }.to_string(),
        };
        let attribution = root.as_ref().map(|ctx| db::UsageAttribution {
            depositor_id: &ctx.depositor_id,
            bucket_provider: &ctx.bucket.provider,
            bucket_model_family: &ctx.bucket.model_family,
            renter_wallet: renter_wallet.as_deref(),
        });
        let mut reservation_guard = Some(reservation_guard);
        if !metered {
            reservation_guard
                .take()
                .expect("reservation guard present")
                .release()
                .await;
        }
        if let Err(err) =
            db::insert_usage_event_with_recount(&db, &event, attribution, &recount).await
        {
            tracing::error!("usage insert failed after stream: {err}");
            if let Some(reservation_guard) = reservation_guard {
                reservation_guard.release().await;
            }
            return;
        }
        if metered && !failed {
            state.quota.record_request(&subject, admitted_at);
        }
        if metered {
            reservation_guard
                .take()
                .expect("reservation guard present")
                .settle(MicroUsd::new(cost_micros))
                .await;
        }
    });

    let body_stream =
        futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|b| (b, rx)) });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from_stream(body_stream))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("response build failed: {e}")))
}

async fn recount_with_renewal(
    guard: &ReservationGuard,
    tokenizer: Option<tributary_recount::PreparedTokenizer>,
    prompt_body: Value,
    completion_text: String,
    declared_reasoning_tokens: Option<i64>,
) -> Result<(db::UsageRecount, tributary_recount::RecountBounds), String> {
    guard.renew().await;
    let mut count = tokio::task::spawn_blocking(move || {
        recount_usage(
            tokenizer.as_ref(),
            &prompt_body,
            &completion_text,
            declared_reasoning_tokens,
        )
        .map_err(|err| err.to_string())
    });
    let mut interval = tokio::time::interval(RESERVATION_RENEWAL_INTERVAL);
    interval.tick().await;
    loop {
        tokio::select! {
            result = &mut count => {
                return match result {
                    Ok(result) => result,
                    Err(err) => Err(format!("recount task failed: {err}")),
                };
            }
            _ = interval.tick() => guard.renew().await,
        }
    }
}

fn recount_usage(
    tokenizer: Option<&tributary_recount::PreparedTokenizer>,
    prompt_body: &Value,
    completion_text: &str,
    declared_reasoning_tokens: Option<i64>,
) -> Result<(db::UsageRecount, tributary_recount::RecountBounds), tributary_recount::TokenizerError>
{
    let Some(tokenizer) = tokenizer else {
        let forwarded = tributary_recount::character_count_forwarded_prompt(prompt_body);
        return Ok((
            db::UsageRecount {
                forwarded_prompt_tokens: Some(forwarded),
                declared_reasoning_tokens,
                ..db::UsageRecount::default()
            },
            tributary_recount::RecountBounds {
                forwarded_prompt: Some(forwarded),
                prompt_media_parts: tributary_recount::prompt_media_parts(prompt_body),
                character_prompt: Some(tributary_recount::character_count_prompt(prompt_body)),
                character_completion: Some(tributary_recount::character_count(completion_text)),
                answer_uncounted: false,
            },
        ));
    };
    let gateway_prompt = tributary_recount::try_count_prompt(tokenizer, prompt_body)?;
    let forwarded_prompt = tributary_recount::try_count_forwarded_prompt(tokenizer, prompt_body)?;
    let gateway_completion = tokenizer.try_count(completion_text)?;
    let forwarded_prompt = i64::try_from(forwarded_prompt).unwrap_or(i64::MAX);
    Ok((
        db::UsageRecount {
            count_source: "gateway".to_string(),
            tokenizer_id: tokenizer.tokenizer_id().to_string(),
            gateway_prompt_tokens: Some(i64::try_from(gateway_prompt).unwrap_or(i64::MAX)),
            forwarded_prompt_tokens: Some(forwarded_prompt),
            gateway_completion_tokens: Some(i64::try_from(gateway_completion).unwrap_or(i64::MAX)),
            declared_reasoning_tokens,
            ..db::UsageRecount::default()
        },
        tributary_recount::RecountBounds {
            forwarded_prompt: Some(forwarded_prompt),
            prompt_media_parts: tributary_recount::prompt_media_parts(prompt_body),
            character_prompt: None,
            character_completion: None,
            answer_uncounted: false,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn reconcile_usage(
    outcome: &mut UsageOutcome,
    recount: &mut db::UsageRecount,
    prompt_body: &Value,
    estimate_tokens: i64,
    success: bool,
    trust_declared_reasoning: bool,
    requested_model: &str,
    tokenizer: Option<&tributary_recount::PreparedTokenizer>,
    bounds: tributary_recount::RecountBounds,
) {
    let mut reconciled = tributary_recount::reconcile_counts_with_bounds(
        tributary_recount::RecountInput {
            supplier_prompt: outcome.prompt_tokens,
            supplier_completion: outcome.completion_tokens,
            gateway_prompt: recount.gateway_prompt_tokens,
            gateway_completion: recount.gateway_completion_tokens,
            declared_reasoning: recount.declared_reasoning_tokens,
            completion_limit: crate::quota::completion_limit(prompt_body),
            estimate_tokens,
            success,
        },
        trust_declared_reasoning,
        bounds,
    );
    if reconciled.used_character_estimate {
        recount.count_source = "estimate".to_string();
    }
    if success
        && outcome.model.as_deref().is_some_and(|supplier| {
            !supplier.eq_ignore_ascii_case(requested_model)
                && tokenizer.is_none_or(|tokenizer| !tokenizer.matches_model(supplier))
        })
    {
        reconciled.flags.push("supplier_model_mismatch".to_string());
    }
    outcome.prompt_tokens = reconciled.supplier_prompt_tokens;
    outcome.completion_tokens = reconciled.supplier_completion_tokens;
    recount.trusted_reasoning_tokens = reconciled.trusted_reasoning_tokens;
    recount.supplier_model = outcome.model.clone();
    recount.recount_flags_json =
        serde_json::to_string(&reconciled.flags).unwrap_or_else(|_| "[]".to_string());
    recount.billed_prompt_tokens = Some(reconciled.billed_prompt_tokens);
    recount.billed_completion_tokens = Some(reconciled.billed_completion_tokens);
}

fn usage_cost(root: Option<&RootRouting>, recount: &db::UsageRecount) -> i64 {
    let Some(_ctx) = root else {
        return 0;
    };
    crate::depositor_mode::price_tokens(
        recount.billed_prompt_tokens.unwrap_or(0),
        recount.billed_completion_tokens.unwrap_or(0),
    )
    .micros()
}

fn parse_nonstream_usage(bytes: &[u8]) -> (UsageOutcome, String, Option<i64>, bool, bool) {
    let text = String::from_utf8_lossy(bytes);
    let Ok(value) = tributary_recount::parse_response_json(&text) else {
        return (
            UsageOutcome {
                prompt_tokens: 0,
                completion_tokens: 0,
                model: None,
                exact: false,
            },
            String::new(),
            None,
            false,
            false,
        );
    };
    let mut extractor = tributary_recount::CompletionExtractor::default();
    for choice in value
        .get("choices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let choice_index = tributary_recount::choice_index(choice.get("index")).unwrap_or(0);
        if let Some(message) = choice.get("message") {
            extractor.ingest(choice_index, message);
        }
    }
    let completion_text = extractor.text();
    let declared_reasoning_tokens = value
        .get("usage")
        .and_then(tributary_recount::declared_reasoning_tokens);
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    let outcome = match value.get("usage").filter(|u| u.is_object()) {
        Some(usage) => UsageOutcome {
            prompt_tokens: usage
                .get("prompt_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            completion_tokens: usage
                .get("completion_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            model,
            exact: true,
        },
        None => UsageOutcome {
            prompt_tokens: 0,
            completion_tokens: 0,
            model,
            exact: false,
        },
    };
    let valid_answer = !value.get("error").is_some_and(Value::is_object)
        && value
            .get("choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| !choices.is_empty());
    (
        outcome,
        completion_text,
        declared_reasoning_tokens,
        valid_answer,
        extractor.answer_uncounted(),
    )
}
