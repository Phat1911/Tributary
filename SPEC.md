# Tributary — Complete Specification

| | |
|---|---|
| **Project** | **Tributary** — AI token pools · *"Small streams. Pooled power."* |
| **Version** | 0.3 — open questions resolved (D20–D26); lifecycle docs added |
| **Date** | 2026-10-14 (v0.1: 2026-10-13) |
| **Author** | Tran Dinh Hong Phat — Project founder (solo, CS student, Vietnam) + AI co-designer |
| **License** | FSL-1.1-ALv2 (SPDX; Future License: Apache-2.0 after 2 years) |
| **Status** | Decisions D1–D30 locked (Appendix A). Dev lifecycle: AGENTS.md (workflow), PLAN.md (status/log), AUDIT.md (security findings) |
| **One-liner** | Self-hostable AI token pools — govern your org's AI usage with per-member keys, quotas, and leak detection; or deposit surplus credits into a Solana-settled marketplace. |

---

## 1. Vision

Premium AI capacity is bought monthly and wasted monthly. Most plans and prepaid
API credits go partially unused; most students and small teams cannot afford
their own. **Tributary** is a source-available platform that turns surplus AI
capacity into shared, governed, rentable pools — packaged as simply as Docker
packaged containers:

> *Spin up a pool, hand out keys, meter the usage, settle the bill.*

Two products, one engine:

1. **Org Pools (V1, revenue engine)** — organizations fund isolated pools with
   their own AI credits and govern how members consume them.
2. **Root Pool (V2+, network moonshot)** — a marketplace where depositors
   contribute surplus API credits, earn pro-rata yield, and renters buy cheap
   AI access; settled transparently, eventually on Solana.

**Business posture:** open-core, self-host-first, built to earn revenue and
serve industry. If it fails commercially it remains a flagship Rust/Solana
portfolio project. It must fail upward.

**Elevator paragraph (README/landing):** Tributary turns surplus AI capacity
into shared, governed pools — packaged as simply as Docker packaged containers.
Organizations run private pools funded by their own provider keys: members get
per-user keys, budgets, rate limits, and leak detection behind one
OpenAI-compatible endpoint. Leftover credits can flow into the root pool — a
marketplace where depositors earn pro-rata yield and renters pay less for
metered AI access, with settlement moving on-chain to Solana as the network
grows. One binary, one database, one Docker command.

---

## 2. Glossary — the building metaphor

The project's shared language, used throughout this spec:

| Building world | Platform concept |
|---|---|
| Building | A deployed instance of the gateway (self-hosted or hosted) |
| Host / landlord | The operator running the instance |
| Apartment | A **pool** — an isolated, governable unit of AI credit |
| Renting out | Granting access to a pool with quota, term, and limits |
| Keys to the apartment | Pool API keys issued to members (provider keys never visible) |
| Electricity & water | Underlying AI capacity: provider API keys/credits |
| Electricity meter | Per-pool/per-member usage metering |
| Walls | Hard isolation: spend caps, quotas, rate limits |
| Tenant's family | Members invited into an org pool, with sub-limits |
| House rules | Model allowlists, content policy, audit logging |
| Furnished vs. empty | Host-funded pools vs. BYOK (bring-your-own-key) |
| Subletting | Nested pools (member carves quota into sub-allocations) |
| Owner-occupied floor | **Org Pool** — org supplies its own electricity |
| Rental apartments | **Root Pool** — depositors' electricity, renters pay |

---

## 3. Product surface

### 3.1 Org Pools (V1 — "owner-occupied floors")

**Who:** companies, university clubs, communities, friend groups.
**What they get:**

- An isolated pool they fund with **their own** provider API keys (BYOK).
- Per-member keys (`sk-pool-…`) — members never see provider keys.
- Budgets & quotas per member (daily/monthly token or currency caps).
- Rate limiting (requests/minute, tokens/minute) per member and per pool.
- Model allowlists ("only gpt-4o-mini and claude-haiku for interns").
- Usage dashboards: per member, per model, per day; cost attribution.
- Audit log of admin actions and anomalous events.
- OpenAI-compatible endpoint: members point existing SDKs at the pool URL.

**Leak prevention** (the differentiating wedge — see §9): stop and detect
members sharing their pool key with outsiders.

**Why orgs buy:** central procurement, no employee-owned keys, spend visibility,
compliance trail. Competitors (LiteLLM, Portkey, Helicone) sell the gateway;
almost none lead with credential-abuse prevention.

### 3.2 Root Pool (V2 — "rental apartments")

**Supply side — depositors:** contribute API credits (purchased, pay-as-you-go
keys — **never** subscription logins, see §4). Each contribution mints **shares**
proportional to contributed capacity (LP-token model). Depositors earn pro-rata
revenue as renters consume. Depositors may withdraw their stake.

**Demand side — renters:** students, small teams, indie hackers buy usage at
below-retail prices, throttled by rate limits. Prepaid balance, pay-per-token.

**Platform:** takes a spread (operator fee %) on every rental. Aggregates many
small surpluses into reliable supply; routes each request to a healthy
depositor key; meters everything; settles pro-rata by share.

### 3.3 The bridge (V3 — flywheel)

Org pools accumulate funded-but-unused balance at period end. Orgs may
(optionally, compliance-permitting) sweep surplus into the root pool and earn
yield. **Org service = supply funnel for the marketplace.** This is optional,
per-org, off by default.

---

## 4. Guardrails & non-negotiables

1. **No subscription harvesting.** Deposits are API credits/keys only — never
   personal plan logins (ChatGPT Plus, Claude Pro, etc.). Reselling consumer
   subscriptions violates provider ToS, gets accounts banned, wipes depositor
   stakes, and requires brittle browser automation. **Path B only.**
2. **Depositor keys are consented.** Root-pool depositors explicitly agree
   their keys are used by strangers within configured limits.
3. **Not "trustless."** All marketing/docs describe *minimally trusted with
   verifiable accounting*. The chain settles payments; it cannot verify
   off-chain routing truth (see §10).
4. **No token sale.** The protocol is source-available; no ICO/token launch. Shares
   are ledger claims, not investments sold to the public. (Regulatory posture;
   revisit with counsel before V2 public launch.)
5. **Chain-optional UX, with one exception.** Org members never *need* a
   wallet in V1/V2: keys, usage and budgets work without one, and on-chain
   settlement is an operator/back-end concern for them. **A renter who
   prepays needs a wallet (D50):** prepayment is wallet-only. The renter's
   own key calls `prepay_renter`, co-signed by the backend key for that
   renter only, so USDC moves from the renter's wallet into the program
   escrow. The spendable balance is bounded by the on-chain record, refunds
   leave through `refund_renter`, and **no renter money ever passes through
   the operator.** (Spelled out in §11.)

---

## 5. System architecture

```mermaid
flowchart LR
  subgraph Clients
    M[Member SDK / app]
    D[Org Admin / Host Dashboard<br/>Next.js]
  end
  subgraph Building["The Building (single Rust binary)"]
    GW[Gateway / data plane<br/>axum: OpenAI-compatible API]
    CP[Control plane<br/>REST admin API + sessions]
    RL[Rate limiter & quota engine<br/>in-proc cache → DB]
    KS[Key selector<br/>health, weight, budget]
    MET[Metering<br/>token count + price table]
    CR[Crypto: envelope encrypt/decrypt]
  end
  subgraph State
    DB[(SQLite or PostgreSQL<br/>via sqlx)]
    CFG[(Config / master key<br/>env or KMS)]
  end
  P[Providers<br/>OpenAI, Anthropic, Gemini, …]
  OBS[Prometheus /metrics<br/>JSON logs]

  M -->|Bearer sk-pool-…| GW --> P
  GW --> RL --> DB
  GW --> KS --> CR --> DB
  GW --> MET --> DB
  GW --> OBS
  D --> CP --> DB
  CP --> OBS
  CFG -.-> CR
```

**Request lifecycle (member → provider):**

1. `POST /v1/chat/completions` with `Authorization: Bearer sk-pool-…`.
2. Key lookup (hashed) → resolve member, pool, rules. Reject if revoked/expired.
3. Rate-limit & budget check: in-process counter cache (1–5s TTL), authoritative
   row in DB. Over budget → `429` with reset hint.
4. Key selection among the pool's healthy provider keys (weighted, respecting
   remaining upstream quota, least-recently-used tiebreak).
5. Decrypt provider key (envelope), forward request, **stream response back**
   (SSE passthrough), count tokens from the stream.
6. Price the call from the model price table; append `usage_event`; update
   counters async (write-behind, flush ≤1s).
7. Record provider-key health signals (429/5xx → cooldown backoff).

**Latency budget:** added overhead target < 50 ms p95 per non-streaming request
excluding provider time; streaming first-byte overhead < 20 ms.

---

## 6. Data model (core)

| Table | Purpose / key columns |
|---|---|
| `organizations` | id, name, slug, settings(json), created_at |
| `users` | id, email, password_hash(argon2), role (host_admin / org_admin / member), org_id? |
| `pools` | id, org_id, name, kind (`org` \| `root`), model_allowlist(json), status, currency |
| `provider_keys` | id, pool_id, provider, base_url, ciphertext, key_prefix(**** last4), weight, health, status |
| `pool_keys` | id, pool_id, user_id, kind (always `live` since D31), key_hash, key_prefix, scopes, limits(json), expires_at, last_used_at, status |
| `quota_rules` | id, subject (pool_key/user/pool), period (minute/hour/day/month), limit_tokens, limit_requests, limit_cost |
| `usage_events` | id, ts, pool_id, pool_key_id, user_id, provider_key_id, model, prompt_tokens, completion_tokens, cost_micros, latency_ms, status |
| `usage_rollups` | period, pool_id, user_id, model → totals (hourly/daily) |
| `chart_of_accounts` | code (enum), account_type (asset/liability/equity/revenue/expense), definition, allowed counterparties — normative seed, versioned in repo; books kept from platform-operator perspective |
| `ledger_accounts` | id, code → chart_of_accounts, owner_kind (renter/depositor/org/operator), owner_id, currency — no freeform names |
| `ledger_entries` | txn_id, template_code, account_id, amount (int micro-units), direction (debit/credit), ref, ts — append-only; legs valid only via posting-rule templates |
| `audit_log` | actor, action, target, before/after(json), ip, ts |
| `ip_allowlists` | pool_key_id, cidr, note |

Provider keys: ciphertext only; never logged; UI shows prefix + last 4 only.
Price table: `model_prices` (model, provider, in_per_1k, out_per_1k, refreshed).

---

## 7. API surface

**Data plane (OpenAI-compatible):**
- `POST /v1/chat/completions` (streaming & non-streaming)
- `GET /v1/models` (filtered by pool allowlist)
- Later: `/v1/embeddings`, `/v1/completions`

**Control plane (REST, session or service token):**
- `/api/v1/orgs`, `/api/v1/pools`, `/api/v1/pools/{id}/keys`,
  `/api/v1/pools/{id}/provider-keys`, `/api/v1/members`, `/api/v1/usage`,
  `/api/v1/audit`, `/api/v1/quota-rules`
- Auth: session cookie (dashboard) — argon2 + secure HttpOnly; API: bearer
  service keys with scopes. SSO/SAML arrives only in the paid tier (M6+).

**Versioning:** path-versioned; OpenAI surface tracks upstream shapes.

---

## 8. Security & key custody

- **Envelope encryption:** master key from env/KMS (32 bytes); per-provider-key
  random data key; XChaCha20-Poly1305 (libsodium or audited pure-Rust
  equivalent — implementation: RustCrypto `chacha20poly1305`, D30). Master key
  never in DB.
- **At rest:** SQLite file or PG volume is not enough to steal keys.
- **In transit:** TLS terminates at the deployment edge (reverse proxy in
  compose).
- **Key display:** prefix + last-4 only, everywhere, forever.
- **Secrets hygiene:** no secrets in logs/tracing; `cargo-deny` + secret
  scanning in CI.
- **Threat model (V1):** curious member, leaked DB dump, rogue org admin
  (audit-logged), outsider with a stolen pool key (§9).
- **Canary tokens:** REMOVED post-M4 founder testing (D31) — low-yield
  tripwires; detection now rests on quota caps, impossible travel, and the
  purpose classifier (§9).

## 9. Leak prevention (the wedge)

Honest scope: a determined insider can always proxy their own traffic. Goal =
**detect + attribute + cap damage**, never "impossible."

**Free tier (M4):**
- Per-user keys (baseline — kills casual sharing)
- Per-user rate limits & quotas (blast-radius cap)
- IP/CIDR allowlists per key
- Key expiry & rotation; instant revocation
- Concurrent-connection limits; impossible-travel IP checks (simple)
- **Detection = quota caps (every cap firing writes an audit row) + impossible travel (geo-dormant) + classifier flags + distinct-IP concurrency alert (D32: same key from ≥2 distinct /24-collapsed source networks within a sliding window — default 5 min, org-tunable; ALERT-ONLY, never blocks).** Honey keys and canary model aliases were REMOVED post-M4 founder testing (2026-10-19, D31): low-yield tripwires
- **Purpose-alignment signals (BYOK classifier, D28):** org pastes a third-party classifier API key (e.g., Jev) in settings — **no key configured ⇒ feature stays dormant**; the settings page probes the API at save-time (validates key, shows served model — model id lives in org config, never code); **member disclosure banner mandatory** (covert scoring banned); scores feed the admin review queue; classifier key stored under existing envelope encryption; setup guide in docs
- **Purpose-alignment enforcement modes (D28, free tier):** *Alert* (default) — org-tunable threshold (recommended: flag below **0.5** alignment); admin reviews flags and manually blocks/unblocks/bans. *Auto-block* (explicit opt-in + warning) — recommended conservative threshold **0.15** alignment; **shadow mode first** (1–2 weeks showing "would have blocked N requests from M members" before going live); auto-block **only suspends the member's pool key pending review** (one-click unblock, full audit trail) — **never auto-bans people**; disclosure banner strengthens to "off-purpose requests may be blocked" when active

**Paid tier (M6+):**
- mTLS client certificates / device binding
- Behavioral anomaly detection (volume spikes, odd hours, new-ASN bursts) — covers leaks static rules miss
- Alert integrations (Slack/webhook/PagerDuty), audit export (CSV/JSON)
- SSO/SAML (SAML-OIDC bridge or vendor lib — build vs. buy at M6)

*(Split rationale: detection is the aha-moment/demo engine → free; response automation + coverage of the careful minority → paid anchor. Free-vs-paid is a packaging split — which code ships in the public core vs. the license-key gated build — not a runtime flag.)*

---

## 10. Trust model — operator accountability

The operator (host) holds provider keys, prepaid balances, and metering truth.
The chain cannot see off-chain routing; hence staged trust:

- **V1 — one trusted operator** (the founder): full audit logs; orgs' data in
  orgs' own infra (self-host) — the operator trust is *per-building*, and orgs
  can self-host so trust reduces to software audit.
- **V2 — bonded operators, verifiable books:** operators post periodic Merkle
  roots of usage/settlement state on-chain; challenge window lets anyone submit
  fraud proofs; proven fraud slashes the operator's bond to the victim.
- **V3 — competitive operator network:** on-chain registry (bond size, fee,
  uptime, integrity record = **track record**); renters/depositors choose like
  validators. Mitigate centralization drift via routing preferences for smaller
  operators / bond caps (design lever, revisit at V3).

---

## 11. Root pool economics (V2)

- **Deposit:** depositor contributes provider key(s) with credited capacity
  value → `ledger_entries` credit depositor account; mints **shares** =
  contributed / total pool (DB ledger first; SPL token in V2).
- **Consumption:** renter prepays from their own wallet (D50) → each request
  debits renter, credits the pool revenue account.
- **Prepayment is wallet-only (D50, 2026-12-10):** the renter calls
  `prepay_renter` from their own wallet, co-signed by the backend key, which
  the product gives only to the authenticated renter for their own payment;
  USDC moves from the renter's wallet into the program escrow. **Only when
  the on-chain record exists does the backend mark the balance spendable**:
  the `prepaid.fund` posting is made against the on-chain record, never
  ahead of it. `refund_renter` bounds refunds to `deposited − consumed`
  (`prepaid ≤ Σ on-chain renter prepaid`; rule 7). **The operator never
  holds renter money.** The custodial step of D44 (an off-chain payment to
  the operator, who then funds the escrow on the renter's behalf) is
  retired, so the window it exposed is gone by construction. The program
  cannot tell whose key paid, so the rule lives in the backend: it must
  never sign a prepayment whose paying key is not the renter's own. M10
  builds that door; until then the audit keeps A-043 open.
- **Settlement (periodic):** revenue − operator fee = distributable; per
  depositor payout = distributable × share. DB double-entry ledger with clean
  `LedgerTrait` interface so the backend swaps to Solana without touching
  metering.
- **Fees:** operator fee % per transaction (parameter); target 4%, band 4–10% (D53).
- **Withdrawal:** depositor redeems shares for unpaid principal+earnings;
  rate-limited to preserve pool solvency (liquidity buffer parameter).
- **Key invalidation:** if a depositor key dies (revoked, exhausted), shares
  stop earning; principal marked down transparently; notification.

### The spend guard (M15, D49)

The escrow's unit is USDC while the books are micro-USD. The operator's
`prepay_renter` and `post_root` command-line tools therefore fetch CoinGecko's
USDC/USD and SOL/USD prices before building an instruction. They refuse when
USDC is more than 0.5% from one dollar or no fresh price is available, unless
the explicit override mode is set. Every recorded operation carries the integer
parts-per-million prices, their fetch time, their source and the mode used.
This is an off-chain operator control, not a chain rule: a wallet renter calling
`prepay_renter` directly does not pass through it. Prepaid balances remain
liabilities under rule 7 and the nightly solvency check is unchanged.

## 12. On-chain design (Solana, V2 milestones)

- **Program (Anchor/Rust):** share mint (SPL), deposit/withdraw, renter escrow
  (USDC), settlement from operator-posted Merkle roots, challenge window +
  fraud proof handler, operator bond + slash. *(The challenge window comes BEFORE payouts, and a root cannot pay beyond its declared total — D45.)*
- **Chain does money; servers do speed.** No request ever routes on-chain.
- **Upgrade authority policy:** program deployed once; authority = Squads
  multisig (2-of-3); mandatory devnet soak; authority may be renounced
  (frozen) after the program is battle-tested. *(No EVM proxy patterns —
  Solana programs are natively upgradeable via upgrade authority.)*
- **Renter UX:** the renter prepays from their own wallet into the program
  escrow (D50); chain settlement stays back-end for org members. *(History:
  D44 of 2026-11-25 kept a custodial step for wallet-free renters; D50 of
  2026-12-10 retired it: no renter money passes through the operator.)*

---

## 13. Tech stack (locked — Appendix A decision log)

| Layer | Decision | Notes |
|---|---|---|
| Gateway / data plane | **Rust** — axum + tokio | Career synergy with Solana; one heavy language |
| Control plane | Same binary (modular monolith) | Split only if forced |
| Database | **SQLite (single-container) + PostgreSQL (compose)** via sqlx | No DB-specific SQL in hot path |
| Cache / rate limits | In-process TTL cache → DB; Redis at scale milestone | Zero extra containers for installers |
| Auth | Built-in: argon2, session cookies, scoped API keys | SSO/SAML = paid tier |
| Frontend | **Next.js (App Router) + TS + Tailwind + shadcn/ui** | pnpm workspace |
| Repo | Monorepo: cargo workspace + pnpm workspace; GitHub Actions | |
| Key vault | App-level envelope encryption, XChaCha20-Poly1305 (RustCrypto, D30) | No Vault dependency |
| Metering store | `usage_events` in main DB + rollups; ClickHouse only if needed | |
| Observability | Baked-in minimal: Prometheus `/metrics`, health, JSON logs (tracing) | Grafana optional in compose |
| CI/CD | GitHub Actions: fmt/clippy/test (SQLite+PG via testcontainers)/pnpm build/cargo-deny; tag → multi-arch image → GHCR | Free on public repo |
| License | **FSL-1.1-ALv2** (SPDX; was informally "FSL-1.1-Apache-2.0" — corrected per AUDIT A-001) | Internal use free; no competing service; → Apache-2.0 in 2y |
| Payments | **No payment is taken by the operator for prepayments (D50): renters pay the escrow from their own wallets.** Manual invoices only for hosted support in pilots | Polar and Stripe are not used for prepayments |
| Monetization | Open-core: self-host free; paid = mTLS, anomaly, SSO, support | Hosted SaaS deferred |
| On-chain (V2) | Anchor on Solana; upgrade authority → Squads multisig → optional freeze | |

**Assumed defaults:** OpenAI-compatible API is table stakes; VPS deploy target
for any hosted demo (Hetzner-class, student budget); English docs first.

---

## 14. Milestones

### Milestone tracker

*Agents: tick the box on completion and append `— implemented at <commit-shorthand> <paths>, <date>`.*

- [x] **M0** — monorepo scaffold + CI skeleton — implemented at b000c42 `Cargo.toml` `crates/` `pnpm-workspace.yaml` `apps/dashboard/` `.github/workflows/ci.yml` `deny.toml` `LICENSE` `README.md` `.gitignore`, 2026-10-14
- [x] **M1** — gateway core: proxy, pool keys, streaming, metering — implemented at 2e9359e `migrations/` `crates/gateway/` `.github/workflows/ci.yml` `scripts/mock_openai.py`, 2026-10-15
- [x] **M2** — orgs, pools, provider keys (encrypted), quota/rate engine — implemented at cd5f97e (feat chain 8207e38→2fead3d) `migrations/` `crates/{common,crypto,control,gateway}/` `AGENTS.md`, 2026-10-17
- [x] **M3** — dashboards + audit log — implemented at 9d2ec2f→ba9ca28 `migrations/0006_audit_log_login_throttle.sql` `crates/{control,gateway}/` `apps/dashboard/` `.github/workflows/ci.yml`, 2026-10-17
- [x] **M4** — leak prevention free tier (+ BYOK purpose classifier + auto-block; canaries added then REMOVED by founder-tested decision D31) — implemented at 8613fab/4b2cea6/287b29d/215fdb4 (migrations/0007 + crates/{common,control,gateway} + apps/dashboard + scripts/manual_journey_m4.py), 2026-10-18; amended done-when satisfied at 210d1e8 (migrations/0008 + crates/{control,gateway} + apps/dashboard + scripts/manual_journey_m4.py + m4_journeys.rs j5), 2026-10-19; closed — implemented at 38caee5, 2026-10-22
- [x] **M5** — hardening + public packaging (docs site/landing/hosted demo descoped to M5.5 per D35) — implemented at f40b99c→66a1fe6→a09a9ad (hardening batches 1–3: A-019/A-020/A-021/A-022b/c/A-026/A-028 + migrations/0012–0014 + m5_journeys/m5_a026_gates), 72461b7 (/healthz), dd71729 (packaging: Dockerfile/compose/entrypoint + dashboard static export served by the binary), f7cae37 (J7 SDK contract + CI), 4f73c81 (J6 Playwright), f924d05 (public scrub), a1f4d39 (full-history jewel rewrite + force-push; v0.1.0 → GHCR), 5e66ba6 (RUSTSEC ctutils fix, re-tagged v0.1.0), caa628b/a1db959 (README stranger-run findings), closed — founder stranger run PASSED at eb28da3, 2026-10-25
- [x] **M5.5** — landing + demo video + Tailscale rung + Gemini provider (D35/D36) — slice 1 (landing via Pages CI, Tailscale rung stranger-proofed by founder findings #1–#7, video script, journey A/B/C PASS) 4f563c0→594032e, 2026-10-26; slice 2 (Gemini, closes M5.5) d258b1f/0d0c712/9984f46/5367101 — `crates/gateway/tests/m55_gemini.rs` (J-A/B/C public-API journeys dual-DB: provisioning encrypted+masked, compat-endpoint serving with metering/IP-fingerprint parity, quota denial before upstream, D32 on Gemini-routed traffic), `scripts/contract_openai_sdk.py` (J-D: official Python+JS SDK legs vs a mock Gemini-compat upstream, Bearer-only tripwire), `apps/dashboard/app/org/pools/page.tsx` (provider select + provider column), `README.md`/`deploy/README.md`/`deploy/.env.example` (provider paragraph, model-ID verify curl + VERIFIED slot, rate-limit honesty), `landing/index.html` (hero line), `docs/founder-journey-m55-slice2.md` (J-E real-key script + REAL-CONSUMER appendix), demo stack re-staged collision-proof @8112 + usage-history parity re-seeded, 2026-10-27. No gateway-code change needed: routing was already base_url + Bearer (provider-agnostic by construction — proven, not assumed). **Residue until real: demo video records ~2026-11-12; README link lands same day** (director's Nov-7 checkpoint chases it; stopwatch-number precedent)
- [ ] **M6** — pilot orgs (D20), adoption focus (V1 entirely free per D35; paid tier void)
- [x] **M7** — `LedgerTrait` + double-entry ledger — implemented at f0c25ca→8bbee09 (migrations/0015_ledger.sql + guards in crates/common/src/db.rs; crates/ledger/{src/{money,chart,posting,ledger,error}.rs,tests/{harness,append_only,journey,properties,alarms}}; deploy/README.md ledger boundary; SPEC D38 same-commit; dual-DB 172/172 incl. 16 new tests, red-first burglar alarms), 2026-10-28
- [x] **M8** — Solana program: shares, escrow *(D40/D41/D42 doctrine fix applied 2026-10-31; 28/28 program tests + CI green with the SBF prerequisite; **devnet soak COMPLETE 2026-11-01**: program deployed under the 2-of-2 Squads vault, renter round-trip proven through BOTH doors, D40 invariant live (vault untouched by contributions), registry NonTransferable-locked, pause/resume/upgrade/rotation all executed via 2-of-2 votes — evidence sigs in docs/devnet-soak-m8.md)* — implemented at d194d0f→7ccb844→c845b83+ `programs/pool/` + `scripts/devnet-soak/` + `scripts/devnet_soak_m8.sh` + `docs/devnet-soak-m8.md`, 2026-11-01
- [x] **M9** — depositor mode: multi-key routing, pro-rata *(doctrine-suite A/B/C/D complete: 13/13 red→green at merge cf3f991; Session C audit A-047..A-054 with 12 dual-DB PoCs; Session D fix 7400f40 closed all seven findings — settle posts the books via the 7th template `capacity.consume` (founder-approved, A-049 ruling: books lead, positions are caches), settle idempotent via `settle_runs`, burn clamped at settle, serves-based bucket admission, in-doctrine fallback, hostile-usage hardening; exploit-death enforced in CI by the Standing-pins step: 10 red / 2 green exactly; shipped in v0.1.4 as experimental)* — implemented at 1ed4ac0 (B) + audit/m9c-session-c (C, ff-merged) + 7400f40 (D) `crates/gateway/src/{depositor_mode,m9_api,chat}.rs` + `crates/ledger/src/{posting,chart,settle}.rs` + `migrations/0016..0017` + `crates/gateway/tests/{m9_doctrine,m9d_fix_pins,m9c_audit_poc}.rs`, 2026-11-19
- [ ] **M10** — renter self-serve, wallet only *(D50: the renter's own key calls `prepay_renter` from their wallet, co-signed by the backend key for that renter only; the backend marks the balance spendable only when the on-chain record exists; refunds leave through `refund_renter` via the product; no checkout, no custodial step. The program side exists from M8 and is devnet-proven; M10 builds the backend door, the wallet flow in the dashboard, and the end-to-end journey on devnet with receipts.)*
- [x] **M11** — Merkle settlement + challenge window + bonds — implemented at 2e6d907 (round one), 8a6d64d (round two) and 8261230 (the devnet upgrade and migration), 2026-12-03 to 2026-12-08: `programs/pool/src/lib.rs`, `programs/pool/src/settlement.rs`, the 38-sentence suite `programs/pool/tests/m11_doctrine.rs`, the audit file `programs/pool/tests/m11_audit_c.rs` and `AUDIT.md` (A-068 to A-091 fixed or recorded), the devnet receipts `docs/devnet-m11.md` (Parts 1 to 5) and `deploy/devnet-m11.json`.
- [ ] **M12** — operator registry on-chain
- [ ] **M13** — multi-operator routing & discovery
- [ ] **M14** — track-record explorer, org-surplus bridge
- [x] **M15** — spend guard: peg check and price stamps on the custodial prepay and the settle run *(inserted 2026-12-08 by the founder's decision for the Long Tail hackathon, out of the roadmap's order; M6, M10 and M11 remain open and keep their order)* — done when the ops clients' prepay and post-root commands refuse under a peg drift or without a price, every recorded operation carries the price and its source, the control plane exposes the price status and the dashboard shows the line and the banner, and the tests above pass — implemented at eb84cd1 + 7e7791f `crates/price` `crates/control` `scripts/devnet-soak` `scripts/devnet-m11` `apps/dashboard` `docs/founder-journey-m15.md`, 2026-12-09.
- [x] **M16** — the gateway counts what was served: a public tokenizer per model, provenance on every usage row, the supplier's figure checked against the gateway's *(inserted 2026-12-10 by the founder's decision, before M10, so the money door opens on a trustworthy count)* — done when every usage row states who counted and with which tokenizer, the gateway's own prompt and completion counts exist for every model with a known tokenizer, a supplier count outside the tolerance is flagged with the gateway's count standing, a model without a tokenizer says so, and the journey test passes through the public API — implemented at 484a955 `crates/recount` `migrations/0018_usage_recount.sql` `crates/gateway/src/{chat,sse,db,quota,state}.rs` `crates/control/src/{db,usage,lib}.rs` `crates/gateway/tests/m16_doctrine.rs`, 2026-12-10. *(sentences 15 and 16 added 2026-12-10: tool calls are counted; declared reasoning is taken on trust and marked)* *(round two: the audit of 2026-12-11 found eighteen flaws; sentences 17 to 26 under rulings R17 to R21 and D52; the box is ticked again when the re-audit closes)* *(round three: the re-audit of 2026-12-13 found fourteen flaws; sentences 27 to 37 under rulings R22 to R30)* *(round four: the re-audit of 2026-12-14 found twelve flaws; sentences 38 to 46 under rulings R33 to R36)* *(round five: four sentences about money on a stream, 47 to 50)* — round seven closed at be13c37, 2026-12-28: 55 doctrine sentences (numbered 1 to 56 with no sentence 14) in `crates/gateway/tests/m16_doctrine.rs`, all green on SQLite and Postgres, three adversarial audits (C7 in `crates/gateway/tests/m16_audit_3.rs`, C8 in `m16_audit_4.rs`, C9 in `m16_audit_5.rs`), findings A-132 to A-159 fixed or formally accepted (A-152, the crash window between a usage row and its settle, accepted by the founder 2026-12-28 as a known limit; A-154 under R34; A-158's third mutant unpinnable), the stream money rules of sentences 47 to 52 and 56 and the reservation rules of 53 to 55 in `crates/gateway/src/{chat,sse,quota,depositor_mode}.rs`.

### V1 — Gateway + Org Pools (revenue engine)

| M | Scope | Done when |
|---|---|---|
| **M0** | Monorepo scaffold (cargo + pnpm), CI skeleton, this SPEC committed | PR pipeline green on empty hello-world crates |
| **M1** | Gateway core: proxy 1 provider (OpenAI), pool keys, streaming passthrough, token counting, `usage_events` | `curl` chat via `sk-pool-…` key; usage row written; both DBs pass |
| **M2** | Orgs, members, pools, provider keys (encrypted), quota/rate engine, key health | Two pools isolated: one's quota never affects the other |
| **M3** | Dashboards (host + org admin + member usage), audit log | Org admin creates member + key + budget without CLI |
| **M4** | Leak prevention free tier: IP allowlist, expiry/rotation, per-user caps (audited on every 429), impossible-travel flag, purpose-alignment BYOK classifier (dormant without org key, member disclosure, Alert + Auto-block modes per D28), distinct-IP concurrency detector (D32), admin 4-eyes (D33). Honey keys + canary aliases removed post-testing (D31) | Off-purpose flag visible in admin queue when a classifier key is configured; quota cap demonstrated in audit log; D33 journey — sensitive action by admin A on admin B requires B-independent second approval, containment-with-alert passes solo and auto-flags |
| **M5** | **Hardening block first** (director rulings 2026-10-22 on A-019/A-020/A-021/A-022): trusted client IP — `TRIBUTARY_TRUSTED_PROXIES` list, XFF parsed only from trusted proxies taking the rightmost untrusted hop, no proxy ⇒ socket addr (A-019); quota reserve→settle→release — atomic conditional reservation before upstream, settle at response end, release on error/cancel, TTL sweep for crashes (A-020); D32 flag dedupe via partial unique index, migration 0012 (A-021); D33 no-bypass — sensitive fields on direct endpoints 403 approval-required once org has ≥2 admins, enforced as the A-026 **class rule** (any admin-target action; pool disable by any mechanism; non-containment provider-key revoke) (A-022b+A-026); `AuthedKey` kind check (A-022c); classifier approvals bind to a **config epoch** — a stale (epoch-bumped) approval 409s and arms nothing (A-028). Then packaging: one-command compose + single-container SQLite image, GHCR releases, docs site, landing page, **OpenAI-SDK contract tests in CI (official Python + JS SDKs — activated here per director ruling 2026-10-15, deferred from M1)**; docs site + landing page + hosted demo descoped to M5.5 (D35 — demo becomes a recorded video over a private network; no servers, no domains) | Stranger deploys in <10 min from README; hardening proofs — spoofed XFF cannot pass a CIDR pin behind a trusted proxy, and a concurrent burst cannot exceed a cap by more than one request's estimate |
| **M5.5** | Landing page ("everything free" posture per D35) + demo video recorded over Tailscale/private network + Tailscale rung in the deploy docs ladder + **Gemini provider support** (OpenAI-compatible endpoint: config, docs, contract test — built at the GDG hackathon 2026-11-14; doubles as the honest Google-tech requirement for the entry, D36) | Landing + video linked from README; Gemini pool demoable live; zero recurring cost |
| **M6** | Pilot org onboarded; adoption focus — V1 entirely free per **D35**: no pricing derivation, no paid tier, no paid support offer; monetization deferred to V2 (operator fee, rule 8 band) | First real org daily-driving it |

### V2 — Root Pool (settlement layer)

| M | Scope |
|---|---|
| **M7** | `LedgerTrait` + double-entry ledger: normative chart-of-accounts (enum codes + typed columns + posting-rule templates, never freeform names); invariants as property tests (trial balance, normal balances, solvency); integer micro-units only — never floats; append-only enforced at DB level (no UPDATE/DELETE grants on `ledger_entries`); balances are cache, entries are truth (drift ⇒ alarm); budget→balance migration |
| **M8** | Solana program: share mint, deposit/withdraw, USDC escrow (devnet soak, multisig authority) |
| **M9** | Depositor mode: multi-key routing across depositor keys, pro-rata accounting |
| **M10** | Renter self-serve, wallet only (D50): the renter's wallet → escrow → spendable balance; refunds through the program |
| **M11** | Merkle settlement + challenge window; operator bond |

### V3 — Operator network

| M | Scope |
|---|---|
| **M12** | Operator registry on-chain (bond, fees, track record) |
| **M13** | Multi-operator routing & discovery |
| **M14** | Track-record explorer, anti-centralization routing preferences, org-surplus bridge |
| **M15** | Spend guard: CoinGecko peg checks and price stamps on the operator's custodial-prepay and post-root commands; control-plane status and dashboard warning (inserted 2026-12-08, founder approved, out of roadmap order) |

**Milestone discipline:** every M ships deployable, demoable, tagged. No
"massive version" branches.

---

## 15. Non-functional requirements

- Single-container image < 100 MB; runs in 512 MB RAM (SQLite mode).
- p95 gateway overhead < 50 ms (non-streaming, excl. provider).
- Zero-downtime config reload for key rotation (SIGHUP / admin API).
- Backups: single SQLite file copy path documented; PG: standard dump jobs.
- Both DBs bit-identical behavior covered by one test suite (testcontainers).
- Docs: README quickstart ≤ 10 minutes to first proxied request.
- **Extensibility (feature growth, D29 companion principle):** the project will grow many features beyond today's set — new capabilities attach via trait seams + config (e.g., `LedgerTrait`, `ClassifierProvider`), never core surgery; migrations stay additive; provider/model identities live in config/DB, never code.

---

## 16. Risks & mitigations

| Risk | Severity | Mitigation |
|---|---|---|
| Provider ToS on key pooling | High | V1 is BYOK (orgs' own keys — normal gateway use); root pool = consented depositors; pursue reseller agreements as OpenRouter did |
| Root pool ≈ investment scheme (regulatory) | High | No token sale; source-available protocol; jurisdiction review before V2 public launch; prepayments are wallet-only and never operator-held (D50) |
| Trust asymmetry (operator holds truth) | Medium | Merkle settlement + challenges + bonds (V2); self-host option always available |
| Solo-founder scope death | Medium | Milestone discipline; ship-fast posture; libraries over NIH except core value |
| Competition (LiteLLM et al.) | Medium | Wedge = leak prevention; unique = pool economics + Solana settlement |
| Centralization drift in V3 | Low now | Bond caps / routing preferences designed at M12 |
| Crypto UX friction | Low in V1 | Chain-optional: wallets never required for members/renters |

## 17. Resolved decisions (formerly open questions)

| # | Question | Resolution |
|---|---|---|
| 1 | Name/branding | **Tributary** (D19) — GitHub repo claimed (`Phat1911/Tributary`); still to claim before M5: crates.io crate name, `tributary.dev`/`.ai` |
| 2 | First pilot orgs | Pilot outreach plan exists (D20); identities and terms private. Founder drafts outreach at M5. |
| 3 | Pricing | **PROVISIONAL (D27)** — pilots via manual invoice; root-pool operator fee stays inside the 4–10% band, target 4% (§11, D53). **Final pricing is derived at M6 implementation time** from actual delivery cost per org + pilot willingness-to-pay + competitor scan (D27); tier candidates re-derived under D29's cost-mirror rule. |
| 4 | Provider priority | D22: OpenAI (M1) → Anthropic → Gemini native adapters; **OpenRouter-as-upstream immediately after** (one OpenAI-dialect adapter → 100+ models); vLLM/Ollama self-host upstreams arrive free via the same dialect. |
| 5 | Model price table | D23: import script against LiteLLM's community-maintained `model_prices_and_context_window.json` + repo-owned `price_overrides.json` for corrections; refreshed per release; the price used is snapshotted into `usage_events` for auditability. |
| 6 | Individual renter identity | D50 (2026-12-10) made prepayment wallet-only, so D24's custodial cap and manual review no longer apply to prepayments; screening of renters' wallets is a V2 legal-review item. Former rule, kept for history: custodial prepaid only, **hard balance cap $50** initially + manual AML red-flag review; KYC-lite deferred to V2 public-launch legal review; caps raised case-by-case. |
| 7 | Hosted demo | D25: one Hetzner CX22 (~€4/mo) deployed **at M5**, SQLite single-container with seeded demo data, nightly reset; explicitly demo-only — not production SaaS. |

---

## Appendix A — Decision log (design interview, 2026-10-13)

| # | Decision | Choice |
|---|---|---|
| D1 | Team | Solo founder |
| D2 | Existing skills | Rust, TypeScript/JS, Python |
| D3 | Gateway language | Rust (axum) |
| D4 | Database shape | SQLite + Postgres dual |
| D5 | Frontend | Next.js + Tailwind + shadcn/ui |
| D6 | V1 priority | Ship to pilot orgs fast |
| D7 | Monetization | Self-host + paid features (open-core) |
| D8 | Auth | Built-in lightweight |
| D9 | Rate-limit hot path | Postgres + in-process cache |
| D10 | Payments | Manual invoices → Polar (Vietnam-verified) *(superseded for prepayments by D50, 2026-12-10: wallet-only) |
| D11 | License | FSL-1.1-ALv2 (SPDX id corrected per AUDIT A-001; informally "FSL-1.1-Apache-2.0") |
| D12 | Observability | Baked-in minimal |
| D13 | Program upgrades | Solana upgrade authority → multisig → optional freeze (no EVM proxies) |
| D14 | CI/CD | GitHub Actions from M0; GHCR releases from M5 |
| D15 | Roadmap shape | Milestones per version; no monolith versions |
| D16 | Spec artifact | This file, SPEC.md |
| D17 | Canary tiering (post-spec amendment) — **SUPERSEDED by D31** | Detection free (honey keys, canary aliases, email alert, manual revoke); response automation + anomaly coverage paid |
| D18 | Ledger semantics (post-spec amendment) | Machine-enforced, not name-based: enum account codes + typed columns (account_type/owner_kind/owner_id) + normative chart-of-accounts seed + posting-rule templates; invariants as property tests |
| D19 | Project name (2026-10-14) | **Tributary** — tagline "Small streams. Pooled power."; collision scan clean (only an unrelated water-tech startup); claim GitHub org / crates.io / domain before M5 |
| D20 | Pilot orgs (2026-10-14) | Pilot outreach plan exists; identities and terms private |
| D21 | Pricing (2026-10-14) | Pilots: manual invoices. Self-serve paid tier: structure derived at M6; root-pool operator fee stays inside the 5–10% band (rule 8) |
| D22 | Provider priority (2026-10-14) | OpenAI → Anthropic → Gemini; OpenRouter-as-upstream adapter next; vLLM/Ollama via OpenAI dialect |
| D23 | Model price table (2026-10-14) | Import LiteLLM community JSON + repo-owned `price_overrides.json`; snapshot price into `usage_events` |
| D24 | Renter identity (2026-10-14) | Custodial prepaid, $50 hard cap, manual AML red flags; KYC-lite deferred to V2 legal review *(its custodial cap no longer applies to prepayments: D50, 2026-12-10) |
| D25 | Hosted demo (2026-10-14) | Hetzner CX22 at M5; seeded SQLite, nightly reset; demo-only |
| D26 | Dev lifecycle (2026-10-14) | AGENTS.md (conventions/rules/workflow), PLAN.md (status + milestone log + fast-jump), AUDIT.md (security findings); SPEC §14 milestone checkboxes ticked with implementation location |
| D27 | Pricing provisional (2026-10-14, founder) | Current pricing figures are placeholders, not commitments; final pricing set at M6 implementation from actual delivery-cost data + pilot willingness-to-pay + competitor scan; regional pricing remains an open option |
| D28 | Purpose-alignment signals (2026-10-15, founder-directed; amended same day) | **Free tier (M4), BYOK-only:** org supplies third-party classifier API key (e.g., Jev) via settings; no key ⇒ feature dormant; member disclosure banner mandatory; key under envelope encryption; `ClassifierProvider` adapter with churn defenses — raw HTTP version-pinned (no vendor SDKs), save-time key+model probe (model id in org config, never code), fixture contract tests, weekly live smoke job in CI, tolerant parsing, fail-open auxiliary path. **Enforcement modes (free per D29 cost-mirror rule):** Alert (default, threshold rec. 0.5 alignment, manual block/ban/unblock) and Auto-block (opt-in + warning, threshold rec. 0.15, shadow mode 1–2 weeks first, suspends pool key pending review only — never auto-bans; stronger member disclosure when active) |
| D29 | Paywall mirrors cost (2026-10-15, founder principle) | Gate a feature behind the paid tier ONLY when it carries real per-org cost to us — hosted/managed infra, third-party licenses we must buy, heavy support load. Code shipping in the self-hosted binary defaults to **free** (runs on the org's machine, $0 marginal cost). Existing tier assignments (D17 canary response automation; D21 mTLS/anomaly/SSO) re-derived at M6 alongside D27; SSO stays paid only if we license a vendor component. Durable paid anchors now: support + genuinely costed integrations; **hosted/managed stays deferred** (original trigger: ≥3 pilot orgs asking). Goal: minimize client price — adoption first; until then this rule governs. |
| D30 | Crypto implementation (2026-10-17, director ruling at M2) | Envelope encryption uses RustCrypto `chacha20poly1305` (XChaCha20Poly1305, pure Rust) instead of libsodium bindings — no C toolchain in CI/Docker/multi-arch cross-compiles (D14), audited, zeroize-first-class. The spec invariant is the algorithm + envelope format + AD binding (table:id), not the library; crypto crate remains the seam (§15). |
| D31 | Canary removal (2026-10-19, director — founder-tested decision) | Honey keys + canary aliases removed post-M4 founder testing (2026-10-19): low-yield tripwires; rogue-admin handled by audit accountability (§8); raw-key export removed with them, shrinking attack surface. |
| D32 | Distinct-IP concurrency detector (2026-10-20, founder-directed) | Same pool key actively used from ≥2 distinct /24-collapsed (v6: /64) source IPs within a sliding window (default 5 min, org-tunable via `org_settings`) → review-queue flag + audit row + email alert. ALERT-ONLY, never blocks. Replaces the removed canary detection (D31) as the credential-sharing tripwire. Known blind spot: sequential sharing (hand the key over, never use simultaneously) stays invisible — travel/behavioral later. |
| D33 | Admin separation of duties (2026-10-21, founder-directed; shaped by director; deferral to M6 overruled by founder same day) | Four-eyes for admin power, containment stays fast. ROUTINE ops (own members/keys/budgets) = single admin + audit. SENSITIVE = **2 distinct admins** (actor + approver, never the same person): removing/demoting another admin, altering another admin's credentials (expiry, revoke), org-wide policy (purpose statement, auto-block config, pool deletion). Guard: the last remaining admin cannot be removed/demoted. EMERGENCY containment (suspend/revoke a key with a **linked system alert** — D32, classifier suspension) = any single admin, instantly, auto-flagged to the review queue; the audit row must link the alert ID — a solo suspension without a linked alert is a detectable policy violation. Single-admin orgs auto-pass with a logged marker (never deadlocks). **Implemented at M4** — deterministic access control is fully testable with a seeded 2-admin org; no real-multi-admin trigger needed. **Addendum (2026-10-22, A-022 rulings):** `delete_org` joins the SENSITIVE set (strictly more destructive than pool deletion). **NO-BYPASS rule:** once an org has ≥2 admins, every SENSITIVE action via any *direct* endpoint returns 403 approval-required — the approval flow is the only write path; a generic settings PUT must not last-writer-win its way past the gate (fix scheduled M5 hardening). **Addendum 2 (2026-10-22, A-026 rulings — class-based, kills bypass whack-a-mole):** admin keys/accounts are a protected CLASS — ANY action targeting another admin's key or account (issuance, quota, allowlist, expiry, revoke, rotate) is SENSITIVE; org-wide impact actions (pool disable by any mechanism incl. quota-0 side effects; non-containment provider-key revoke) join pool deletion in the SENSITIVE set; quota-0 on *members* stays routine; admin-target key mints are gated, not forbidden; containment exemption unchanged — alert-linked provider-key revocation stays solo + flagged. |
| D34 | *(recorded privately — marketing/ops doctrine; held by the director)* | — |
| D35 | V1 ships entirely free (2026-10-25, founder strategy) | **No paid tier, no paid support offer, no hosted anything in V1.** Deployment is client-owned (VPS / Tailscale / LAN) — Tributary's obligation ends at documentation, guides, and video. Monetization is a V2 matter (Solana root pool; operator fee stays within rule 8's 5–10% band). D25's hosted-VPS demo is amended to a **recorded video over a private network**; D19 domain claims deferred as optional. Supersedes the V1 pricing-derivation intent of D27/D29 (the cost-mirror doctrine survives for V2 decisions). M6's "≥1 pays" gate is void — V1 success = real orgs daily-driving it. |
| D36 | GDG DevFest MienTrung 2026 mini hackathon entry (2026-10-26, founder-directed) | Tributary V1 enters as a **pre-built project** per the organizers' rule (submit current state + next build direction); V2 (Solana settlement) and V3 (operator network) presented as **roadmap only — no V2 work during the event**. Google-tech requirement satisfied HONESTLY (founder ruling after rejecting a faked claim): a real **Gemini provider** integration (OpenAI-compatible endpoint) built at the hackathon as the visible work item, plus Antigravity as build environment. Team = founder + 1 teammate. Track: An ninh mạng (primary) / tiện ích doanh nghiệp (secondary). The M5.5 demo video doubles as Demo Day material. Deadline: register ≤ 2026-11-05; event 2026-11-14 (Đà Nẵng). |
| D37 | Gemini-compat field drops: bounded, negation-only (2026-10-27, director ruling relayed by the founder after a live bisect) | Google's OpenAI-compatible endpoint 400s on OpenAI's `store` field ("Unknown name 'store': Cannot find field") instead of ignoring it — proven live 2026-10-27: an agent client sent `store:false` unconditionally and a field-by-field auto-bisect returned "200 OK after dropping: ['store']" (sole offender in a 39KB payload). Ruling: the gateway MAY drop an **explicit per-provider-kind allowlist** of request fields, **negation-only** — `store:false` is dropped for gemini-labeled keys; a truthy `store` is NEVER dropped, its upstream 400 propagates as the honest signal. Budget **≤ 3 fields per kind, forever**; **no generic unknown-field stripping** (that is a converter — do-not-chase list). Keys labeled otherwise (openai, custom) forward **letter-for-letter**, pinned by a PERMANENT non-interference test. A compat affordance, not format conversion — same spirit as the existing `stream_options.include_usage` injection/strip. |
| D38 | M7 ships the preparation, never the conversion (2026-10-28, director ruling at M7 GO) | **M7 ships the preparation, never the conversion — chart, posting rules, schema land now; money-denominated balances are born only when real value enters (M10+). V1 budgets remain quotas (behavior control). Nothing mints balances from quotas.** Resolves the SPEC M7-row "budget→balance migration" ambiguity (recorded per workflow step 9, AUDIT A-030). Companion chart rulings from the same GO, both pinning rule 7: Σ payable = **custodial-cash debts only** (settled depositor earnings + renter prepaid; contributed principal rides in `claims.contributed` OUTSIDE the equation, governed by the §11 withdrawal liquidity buffer), and the operator fee credits **equity.operator** — the operator is the accounting entity and does not owe itself custordial debt. |
| D39 | Operator fee credits equity.operator; Σ payable = custodial-cash debts only; sweep ≤ accrued equity.operator (ruled at M7 GO 2026-10-28; folded into D38's row at the time — this entry restores gapless numbering and gives the ruling its own anchor) | **Operator fee credits `equity.operator` (the operator is the accounting entity and does not owe itself custodial debt); Σ payable = custodial-cash debts only (settled depositor earnings + renter prepaid; contributed principal rides in `claims.contributed`, outside rule 7). Sweep ceiling for M11: sweep ≤ accrued `equity.operator`.** Backfiled 2026-11-01 by the director's instruction after the M8 doctrine audit noticed the D-log jumped D38→D40; history kept honest: the ruling itself is from M7 GO and lives verbatim in D38's rider. |
| D40 | Depositor principal is CREDITS, never USDC (2026-10-31, director doctrine audit on M8; executed same session) | **Depositor principal is CREDITS, never USDC (rule 1). On-chain deposit mints claims only — the claim records the micro-USD valuation of contributed credits from the operator's books; no token transfer. USDC enters the protocol exclusively as renter prepayment (M10); depositor-bound USDC only flows OUT via settle payouts (M11). No instruction may ever accept depositor USDC as principal.** Executed: `deposit` -> `record_contribution` (claim-mint-only, no CPI token transfer), `withdraw` -> `burn_claims` (burn-only, no USDC out); minimal `prepay_renter`/`refund_renter` pair added (scope A) with per-renter prepaid PDA records bounding refunds — an on-chain fact, never an operator attestation; vault custody proven renter-shaped on devnet. Post-fix mirrors: `claim_supply == Σ recorded contributions` AND `vault == Σ renter prepaid`. |
| D41 | Utility marketplace, never a lending protocol; yield is pool-scoped; exits are two-door (2026-10-31, director doctrine audit on M8; executed same session) | **Tributary is a utility marketplace, never a lending protocol. Yield is pool-scoped: a depositor earns ONLY from real consumption of their contributed credits inside the pool they chose — pro-rata within that pool (M9). There is no global yield, no protocol-wide blending, no interest, no borrowing, no collateral anywhere. The claim mint is per-pool; claims of pool A can never draw on pool B's escrow. A depositor diversifies by depositing into multiple pools themselves — the protocol never blends for them.** Enforced structurally: every PDA derives from the single deployment's program id (adversarial `forged_claim_mint_from_foreign_deployment_refused`), no lending vocabulary exists in the program. Companion ruling from the same audit: every exit is TWO-DOOR — backend (assisted, rule 10) OR the named identity's own key (direct; exit-without-cooperation). Both doors share every ceiling; neither door can skip one. |
| D42 | A pool is one program deployment per operator (2026-10-31, director doctrine audit on M8) | **A pool is ONE program deployment per operator — the singleton is by construction, and it is doctrine: the protocol is code + standards, never a shared place. Each operator's pool runs under their own multisig; there is no shared program authority, no protocol-level kill switch, and cross-pool drawing is structurally impossible. M12's registry indexes deployments — a phone book, never a bank.** |
| D43 | M9 doctrine: pro-rata is routing-only; buckets are the off-chain accounting dimension (2026-11-01 founder rulings; recorded 2026-11-02 at the M9 doctrine-suite GO) | **M9 doctrine: pro-rata applies to ROUTING WEIGHTS, never to earnings attribution — earnings follow the burn; a depositor earns nothing in a period where their credits burned nothing. Buckets are the accounting dimension (provider + model family): attribution, routing fairness, and exhaustion are per-bucket; earnings never cross buckets. Buckets live OFF-CHAIN — in the M7 books and M11 Merkle leaves; the on-chain claim registry stays the aggregate per-depositor record. (Founder rulings 2026-11-01.)** Companion naming ruling (M9-A GO, 2026-11-02): the single contributed-value source is `claims.contributed` (per-depositor) — `capacity.contributed` is only the `deposit.capacity` posting's asset leg; routing and overdraw logic never read it. Recorded same-commit as the M9 doctrine suite (branch `m9/doctrine-suite`). |
| D44 | Renter prepayments rest in escrow; wallet-free is the custodial step, never operator-held funds (2026-11-25, founder ruling after a director drift) *(the custodial step was retired by D50 on 2026-12-10; the escrow rule stands) | **Every spendable renter balance is backed by the on-chain escrow before it is spendable.** A wallet-free renter pays the operator off-chain (D24 cap + review); the operator must call `prepay_renter` for them, and only the on-chain record makes the balance spendable. A renter with a wallet calls `prepay_renter` directly and has no custodial step. Refunds leave only through `refund_renter`, bounded `deposited − consumed`. **Why recorded:** §4 rule 5 and §12 said "wallet-free / custodial prepaid" without stating the step in between, and the director repeatedly described renter prepayments as held by the operator with the escrow as a separate pot — which is not the design (D40: USDC enters the protocol exclusively as renter prepayment; `prepay_renter`/`refund_renter` exist and were proven on devnet in M8). This entry makes the step explicit so it cannot be lost again. Companion decisions from the same sitting: x402 (pay-per-request) evaluated and **declined for the renter door**. Its `upto` scheme on Solana does metered billing, but funds rest in the payment-channels program and pay out to a wallet rather than entering through `prepay_renter`, so no per-renter on-chain record would exist. Each request also needs a wallet signature and two confirmed transactions, and streaming is out of scope. Possible later as a separate door for machine-paying strangers; not a replacement for escrow prepay. *(Corrected same day with founder approval: the first version of this note gave three reasons, two of which were false for `upto`.)* Rule 10 (AGENTS numbering; §4 rule 5) wording updated in the commit that introduced this entry (77ccd74), with founder approval. |
| D45 | M11 doctrine: payouts wait for the challenge window; a root never pays more than it declares (2026-11-26, GO-gate rulings R2-R4 on the M11 suite; founder-approved) | **No payout leaves the vault before the challenge window has passed: a claim succeeds only when the root is Active and `posted_at + CHALLENGE_WINDOW_SLOTS` has elapsed; a `RootStands` ruling unfreezes the root and records `stands_ruled`, but never waives that original window (ruling R3, 2026-12-05); a new challenge cancels an earlier "stands"; a challenged root refuses with `RootFrozen` before any window check.** **A root never pays out more than its declared total: the root carries `paid_out`, and every claim requires `paid_out + amount <= total_payout`.** Companion rulings from the same gate: a Merkle proof is bound to its leaf index; `slash_bond` moves only what a `RootFalse` ruling recorded and is permissionless to crank; the challenge window is a demo-sized constant (100 slots) and must become a parameter before any mainnet use; on-chain hashing uses the `sol_sha256` syscall (an AUDIT entry is required for its `unsafe`). The sentence-form tests are `programs/pool/tests/m11_doctrine.rs` (invariants 11 and 12). §12's "challenge window" is read with this entry. |
| D46 | SAT-3 rulings on the adversarial audit: pause scope, bond coverage, the stands ruling, refund reservation, challenge cost, the ruling's victim (2026-12-05, founder agreed in full; implemented at cc49476, re-attacked at 6a5a881) | **R1:** a pause halts prepay, refund, fund_bond, post_root and both claim doors; challenge, resolve_challenge and slash_bond stay usable during a pause. **R2:** a root may not declare more than the live bond, and a zero bond posts nothing. **R3:** a stands ruling unfreezes a root and never waives its original window; the backend may not challenge its own root. **R4:** a root's unpaid declared total is reserved against refunds until it is paid or ruled false: money a root has promised cannot be refunded. **R5:** a challenger whose challenge was ruled stands may not challenge the same root again; no challenge expires by the clock. **R6:** a false ruling's victim may not be the backend and must own a USDC token account on the pool's mint, passed to the ruling as an account. *Open after the re-attack (C2): A-078, A-081, A-083 are doctrine questions awaiting rulings; A-079, A-080, A-082 and the migration (A-084) are fixes.* |
| D47 | Second SAT-3 rulings: unclaimed remainders, pause-adjusted time, durable ruled challengers and the claim grace (founder agreed 2026-12-06) | **R7:** after a root's effective window plus `CLAIM_GRACE_SLOTS`, permissionless `expire_root` releases its unpaid refund reservation and its declared bond capacity, marks it `Expired`, and makes later claims and repeat expiry refuse `RootExpired`; posting requires the declared total to fit vault minus `reserved_by_roots` (`ReservedByRoot`) and live declared totals including the new root to fit the bond (`BondBelowRoot`). **R8:** a pause freezes settlement time: effective window end = `posted_at + CHALLENGE_WINDOW_SLOTS + (pool.total_paused_slots - root.paused_before)`; challenge, claim, expiry and migration share that computation. Pause records `paused_at`; resume accumulates elapsed slots and clears it; posting snapshots `paused_before`. **R9:** a `RootStands` ruling creates `[SEED_RULED, root, challenger]`; that key's later challenge on the root refuses `ChallengeAlreadyRuled`, while a false ruling creates no marker. `CLAIM_GRACE_SLOTS = 432_000` (about two days at 400 ms/slot) is a demo constant beside the 100-slot window and must become a governed parameter before mainnet. A-084's admin-gated, payer-funded, size-idempotent migration goes directly from legacy Pool/root sizes 234/219 to 274/231, attests leaf counts by argument, and recomputes all three counters from the supplied roots. |
| D48 | Third SAT-3 rulings: marker-free disputes, one pause-aware clock, dispute-time lapse extension and fully paid capacity (founder agreed 2026-12-06) | **R10 (A-085):** drop `RuledChallenger`, `SEED_RULED` and every marker/rent-payer/system account from disputes. A challenge names pool, challenger, root and clock; a ruling names pool, admin, root, bond and victim token account. Each stands ruling increments `ruled_rounds`; the last ruled challenger cannot replay, and at three rounds every further in-window challenge refuses `ChallengeAlreadyRuled`. The window check precedes the rounds check, so every late challenge is `ChallengeWindowClosed`. **R11 (A-086):** `effective_window_end(pool, root, now) = posted_at + CHALLENGE_WINDOW_SLOTS + (total_paused_slots − paused_before) + (paused ? now − paused_at : 0)` is the one clock for challenge, claim, expiry and migration; expiry refuses `Paused`, so nothing lapses during a pause. **R12 (C3 X):** a challenge records `challenged_at`; each stands ruling adds `ruling_slot − challenged_at` to the root's lapse, preserving claim grace after the ruling. **R13 (C3 Y):** when `paid_out` reaches `total_payout`, claim releases that root's declared total from `live_declared`; migration likewise excludes fully paid Active/Challenged roots. The final Pool remains 274 bytes and SettlementRoot is 248 bytes, with `ruled_rounds` at 231, `challenged_at` at 232 and `lapse_extension` at 240. R12 is stored in lapse_extension; one field, one meaning. Pure fixes: migration refuses duplicate roots with `ConstraintRaw`, resumes 219-byte roots while skipping 240-byte roots byte-for-byte, and an all-final rerun stays a no-op that emits `AccountsMigrated`; no-op pause/resume changes no byte and emits no event; A-088's three release/clock pins join the doctrine suite as sentences 34–36. |
| D49 | The spend guard: the gateway refuses to escrow or settle while USDC is more than 0.5% off its peg, and stamps every prepayment and settle run with the price and its source (founder approved 2026-12-08; ops-client placement clarified 2026-12-09) | **The operator's `prepay_renter` and `post_root` commands check CoinGecko's integer-ppm USDC price before instruction construction and fail closed on drift or an unavailable/stale price. `SPEND_GUARD_MODE=override` permits the operation and every recorded operation says so. The stamp is `{usdc_ppm, sol_ppm, fetched_at, source}` plus the mode; records are written only at operation time, never rewritten.** The placement clarification is explicit: these doors are `scripts/devnet-soak` and `scripts/devnet-m11`; no new M10 gateway sender or spendable off-chain balance is created. The control plane serves the cached price to the existing dashboard. This guard is off-chain and cannot bind a wallet renter's direct call; 0.5% is a refusal threshold, not a peg guarantee. |
| D50 | Prepayment is wallet-only: the renter's own key pays the escrow (founder ruling 2026-12-10, amending D44, D24's custodial cap, D10's checkout plan and rule 10's renter half) | **No renter money ever passes through the operator.** A renter prepays by calling `prepay_renter` from their own wallet, co-signed by the backend key, which the product gives only to the authenticated renter for their own payment; the backend marks the balance spendable only when the on-chain record exists; refunds leave only through `refund_renter`, to that renter. The custodial step of D44 (an off-chain payment to the operator who funds the escrow on the renter's behalf) is retired from the product: no checkout, no operator-held window, and D24's $50 cap and manual review no longer apply to prepayments. Chain-optional UX now means: org members never need a wallet (keys and usage); a renter who prepays needs one, by design. M10 becomes: the wallet door built end to end. Cost, stated plainly: a buyer without a wallet cannot prepay; the drills showed the operator (OpenRouter) serves that buyer well. |
| D51 | The gateway recount is the billed count (roadmap R4a, founder's choice 2026-12-10) | **The gateway counts what was served: a public tokenizer per model; provenance on every usage row; the supplier's figure checked against the gateway's; the gateway's count is the billed count.** Registered assets are hash-pinned and verified before serving; unregistered models say so rather than silently recounting. |
| D52 | The recount bounds the supplier, not the operator (founder ruling 2026-12-11, after his question on the threat model) | **The gateway recount (D51) removes one lie: a supplier's token count in its response. It does not constrain the operator**, on whose machine the recount runs and who chooses the inputs: which endpoint answers, which tokenizer counts (the registry), which usage rows reach the ledger and the root, what a renter's key is debited for, and the environment around the binary. The operator is bounded by four things, in order: signed per-request receipts the buyer holds; the usage rows committed with the root, so a missing row is detectable; an attested gateway image with a pinned registry, proving which code ran; and a check the buyer can run. Which model answered remains unbounded until verifiable inference. No slide, README sentence or pitch may claim more. Roadmap consequence: receipts and row commitments come BEFORE the buyer's wallet door (M10), because a stranger who can pay must be able to prove what they were served. |
| D53 | Operator fee at 4% (2026-12-20, founder's decision) | The operator fee's target and every default become 4% (400 bps); rule 8's band floor drops from 5% to 4%, its ceiling stays at 10% as a guardrail until the frozen suites on the M16 branches can be rewritten; revenue is explicitly not the goal in this period. Founder's words: "I agree to decrease it to <=4%; the revenue is not important with us in this period." |

