# PLAN.md — Milestone status & log

> **2026-12-15, dependency chore (director):** `Cargo.lock` moves `ecdsa` 0.17.0 to 0.17.1 for [RUSTSEC-2026-0675](https://rustsec.org/advisories/RUSTSEC-2026-0675.html) (P-521 prehash signing only). Tributary never signs with P-521 (the crate arrives through Solana's secp256k1 stack, whose order is byte-aligned: the advisory says "not affected"), so this is a patch that keeps the supply-chain job honest, not a fix to a live hole. One lock entry, one checksum, one dependent reference; no manifest changed.

> Working document. Status lives here; the permanent tracker with checkboxes lives in SPEC.md §14.

## Current state

- **FLAKE C8 CLOSED (2026-12-31, main after the merge of `fix/c8-probe-flake` at 088d218).** The intermittent red in `clean_c8_a_swept_lease_renews_to_nothing…` was a rig race, not a product race: the Postgres half of `test_dbs()` is one shared database and `release_expired_capacity` sweeps globally, so the slow-recount probe's now-cutoff sweep, when its Postgres half overlapped the first probe's, deleted the first probe's live leases (CI run 52936578930, leg "over", 60,000/0/0 against 60,000/70,000/0). The fix: the DB tests of `m16_audit_4.rs` take turns on a file-wide mutex (one comment line, nine code lines; no assertion or expected value touched). Known residue, CI-irrelevant: the cross-binary variant (doctrine sentence 49 also sweeps globally) bites only if two test binaries share one Postgres side by side; a per-binary schema in `test_dbs()` would close it.
- **M16 CLOSED (2026-12-28, main `be13c37`):** round seven's last merge; 55 doctrine sentences (numbered 1 to 56 with no sentence 14) green on both engines; the accepted limits A-152, A-154, A-158(e); SPEC ticked; the oracle document refreshed. That merge's CI ([run 52232802115](https://github.com/Phat1911/Tributary/actions/runs/52232802115)) was red on one C9 probe leg only, `m16_audit_5.rs:1175` (leg 5 still asserted the abandonment flag D4e removed under R27); corrected in the test only at `ac7a864`, whose CI ([run 52234553238](https://github.com/Phat1911/Tributary/actions/runs/52234553238)) is green on all six jobs.

- **M10 / Session A1: THE SENTENCES FIRST on `m10/suite-1` (2026-12-31).** Seven sentences RED on main `eff5e56`, each at its stated assertion: sentence 1 at the served request (200 where 402 is due), sentences 2 to 7 at the first chain step (`GET /api/v1/me/wallet/challenge` is 404). The chain door is a contract (`crates/control/src/chain.rs`: a reader and a signer, no Solana types), the double answers as the program does and names the program test behind each rule, the public surface the sentences need is tabulated below under "M10 / Session A1". No product behaviour changed. M16 stays 55 green. At the GO gate.
- **M10 / Session B1b (2027-01-02):** standalone `services/chain-door` implements bearer-authenticated 127.0.0.1 prepaid reads, partial prepay co-signing, assisted refunds and ed25519 verification with IDL/PDA decoding and 10 offline tests + 9 crypto/redaction tests green; pins Solana client/sdk/zk-token-sdk `=1.18.26`, anchor-spl `=0.29.0`, zeroize `=1.9.2`, subtle `=2.5.0`, base64 `=0.21.7` and bincode `=1.3.3` (wire codecs already in the ops lock), with only manifest-level zeroize/subtle compatibility changes in the curve/AES vendors and explicit devnet-only legacy TLS/advisory dispositions in `deny.toml` (cargo-deny and clippy green); no local SVM is available in the ops dev-dependencies, so execution coverage is encoding/partial-wire only and the devnet journey remains for the founder's manual script; the service tests and `m10/fix-1-b1b` are added to the existing M15 ops job and push trigger.

- **M16 / Session A8d: THE LAST TWO PINS on `m16/suite-7` (2026-12-28).** Sentence 52 now covers zero, one, two and three leading byte-order marks; only the new two/three-mark legs are RED. New sentence 56 is GREEN by design: a full 32-slot channel bills exactly those 32 enqueued frames, not the blocked thirty-third. Full doctrine is 54/54 green except sentence 52, sentence 49 is 20/20 beside the eight-thread suite, and fmt/Clippy are clean. Pushed-head CI and cleanup are recorded below.

- **M16 / Session D4e: REPEATED MARKS, ABANDONMENT FLAGS AND LIMIT TEXTS on `m16/fix-4e` (2026-12-28).** `235b339` loops over every leading BOM, removes only the no-usage abandonment `supplier_prompt_undercount`, updates both larger-limit texts, and records A-152's accepted crash window in README. A-151 retires with its prescribed metadata; all other probes are unchanged. A8d did not appear on origin within the required wait; pushed fallback head is `9ad21d4`. Independent A-151 proof retirement is confirmed. C9's L5 probe now fails at line 1155 because it requires the old no-usage flag, leaving **6 green / 1 red / 1 ignored** locally; every other active C9 probe passes. Final CI is [run 52220045301](https://github.com/Phat1911/Tributary/actions/runs/52220045301): doctrine **54/54 green** on both engines and C9 **6 green / 1 red / 1 ignored**, with L5 the only failing test; the other five jobs and both Clippy legs are green.
- **M16 / Session C9: RE-AUDIT OF ROUND SEVEN on `m16/audit-5` (2026-12-27; model GLM 5.4).** Round seven does what the founder ruled: the gateway's count is the bill on every stream shape C9 built (under-declaring suppliers, usage after `[DONE]`, a split character before a disconnect, a disconnect behind a full channel), the reservation counts the tools, the larger limit is read by exactly three sites, and the suite kills the limit and estimate mutants. Three PoC-backed findings, all low, in `crates/gateway/tests/m16_audit_5.rs` (8/8 green on SQLite + Postgres): A-151 the A-145 fix strips exactly one byte-order mark, so two marks before a usage-only stream are a billed 200 again; A-152 a usage row whose settle never ran (a crash between the insert and the settle) bills the member and is paid to nobody — the sweep releases the lease without reading the row; A-158 three of six mutants survive the suite (the feed-before-send pair, killed by C9's full-channel pin; the release order, not pinnable without a crash). Doctrine 54/54 on both engines before any probe. Verdict: ready to close M16 once A-151 and A-152 are fixed or accepted; not merged; findings route back through the user.
- **M16 / Session D4d continuation: LARGER COMPLETION LIMIT on `m16/fix-4d` (2026-12-27).** A8c `ecfa013` is merged at `0c8d753`; R-a is withdrawn and zero remains accepted. R-b lives in `quota::completion_limit` (`8fa01bd`), shared by reservation and effective counts. Doctrine is 54/54 on SQLite AND Postgres single-thread; two eight-thread runs are 53/54, with only sentence 26's documented event-polling timeout. C8 and older audit counts are unchanged. The founder authorized exactly one unit-assertion/comment correction, applied at `c6422b7`: the third A-020 block now expects 1000 and cites R-b. Gateway units are 18/18 lib + 3/3 binary green, non-gateway workspace and doctrine are green, and sentence 30's only parallel-run timing failure passed in isolation on both engines. Final pushed-head CI is recorded below after the authorized correction.

- **M16 / Session A8c: THE TWO 27 DECEMBER RULINGS on `m16/suite-7` (2026-12-27).** R-a is withdrawn: sentence 36 accepts zero again. R-b stands: sentence 28 now expects the larger bound, and sentence 55 contains only the two-limit reservation legs. Sentences 11 and 43's cap-1 fixtures stay untouched. The full suite is 49 passed / 5 failed, sentence 49 is 20/20 beside the eight-thread suite, C8 is 6/6, and fmt/Clippy are clean. Pushed-head CI is recorded below.
- **M16 / Session A8b: THREE OLDER FIXTURES AND THE SENTENCE-49 RACE on `m16/suite-7` (2026-12-26).** Sentence 36 is RED at the newly refused zero leg on today's product; sentences 11 and 43 are GREEN with cap 1, and sentence 49 is deterministic with the sweep ordered before content and renewal. Local evidence: 49 passed / 5 failed, sentence 49 20/20 under an eight-thread suite, C8 6/6, fmt and Clippy clean. Pushed-head CI is recorded below.
- **M16 / Session A8: THE FIX-ROUND PINS AND FOUR NEW RULINGS on `m16/suite-7` (2026-12-23).** Sentences 51, 52, 54 and 55 are RED for the stated reasons; sentence 53 is GREEN by design, and sentence 47 is GREEN at 500 after the founder's option-1 ruling. The 49-function baseline and C8's six proofs are green before the edits. The suite, rig and explicit CI trigger are isolated in `target/wt-a8`; pushed-head CI and cleanup are recorded below.
- **M16 / Session C8: RE-AUDIT OF MONEY ON A STREAM on `m16/audit-4` (2026-12-22; model GLM 5.4).** Sentences 47 to 50 hold on their own terms: the lease-sweep leads are clean (L3, L4) and the error-suffix and request-limit leads are measured and accepted by the doctrine (L5, L6). Three PoC-backed findings A-144..A-146 (2 med, 1 low) in `crates/gateway/tests/m16_audit_4.rs` (6/6 green on SQLite + Postgres): A-144 the same delivered content is billed two ways by TCP framing and close timing (500 vs 510 tokens — the supplier's declared count, up to +2%, wins wherever a client closes after `[DONE]`); A-145 a byte-order mark turns a usage-only failure into a billed 200; A-146 five of eight mutants of sentences 47–50 survive the suite. Verdict: not ready to close M16; one doctrine question (the gateway's count or the supplier's on a client-closed stream) routes to the founder. Not merged; findings route back through the user.
- **M16 / Session D4c: FOUR SENTENCES ABOUT MONEY ON A STREAM on `m16/fix-4c` (2026-12-22).** Sentences 47 to 50 are implemented at `402ed2a`; the full doctrine suite is 49/49 test functions green on SQLite and Postgres, covering all 50 numbered sentences and legs. No test or audit proof changed. Code head `b60a4e2` is on the explicit CI trigger and [run 51041829878](https://github.com/Phat1911/Tributary/actions/runs/51041829878) is green.
- **M16 / Session A7: FOUR SENTENCES ABOUT MONEY ON A STREAM on `m16/suite-6` (2026-12-17).** Sentences 47 to 50 are RED on the D4b head `e41be7b`; the 45 earlier test functions stay GREEN on SQLite and Postgres. The suite, rig, SPEC round-five marker and explicit CI trigger are pushed, not merged. Suite head `d15f68e` has the expected-red CI verdict; leg evidence, deterministic interleavings and cleanup are in Session M16-A7 below.
- **M16 / Session D4b: VERIFIER START, CHARACTER ESTIMATE, FORWARDED COUNT, n AND OLD ROWS on `m16/fix-4b` (2026-12-16).** Sentences 41, 43, 44, 45 and 46 are implemented at `637f6cf`; the full doctrine suite is 45/45 test functions green on SQLite and Postgres, covering all 46 numbered sentences and legs. Five more C7 proofs are retired with assertions unchanged. Code/retirement head `586273e` is on the explicit CI trigger; [run 49798389022](https://github.com/Phat1911/Tributary/actions/runs/49798389022) is **GREEN on all six jobs**.
- **M16 / Session D4a: RESERVATIONS, STREAMS AND FAILURES on `m16/fix-4a` (2026-12-15).** Sentences 38, 39, 40 and 42 are implemented at `fa10c75`, with shutdown/BOM regressions fixed at `00dc030`; migration 0024 adds lease liveness on both engines. Seven C7 proofs are retired with assertions unchanged. Later-session sentences 41, 43, 44, 45 and 46's migration leg remain red. Final CI: [run 49555684989](https://github.com/Phat1911/Tributary/actions/runs/49555684989) is red only in the Rust gateway-test step, with doctrine 40 green / 5 red exactly as reserved; its non-gateway workspace, fmt and both Clippy steps and the other five jobs are green.
- **M16 / Session A6: THE RE-AUDIT'S FINDINGS AS FAILING TESTS on `m16/suite-5` (2026-12-15; model MiniMax-M4).** Sentences 38 to 46 are RED on main `05ad76f` for founder rulings R33 to R36; the 36 earlier sentences stay GREEN, and sentence 46's four pins kill mutants M04/M08/M09/M10 in a scratch tree. The suite, the SPEC round-four line and the explicit CI push branch are committed and pushed (not merged); full leg evidence, mutation results, pushed-head CI and cleanup are in Session M16-A6 below.
- **M16 / Session C7: RE-AUDIT AFTER THREE FIX ROUNDS on `m16/audit-3` (2026-12-14; model GLM 5.4).** All 30 retired PoCs fail on the fixed code (SQLite + Postgres); 12 new PoC-backed findings A-132..A-143 (2 high, 7 med, 3 low) in `crates/gateway/tests/m16_audit_3.rs` (17/17 green on SQLite + Postgres); 4 of 12 mutants of sentences 17–37 survive. Verdict: not ready to close M16. Not merged; findings route back through the user. Branch head and CI verdict below.
- **M16 / Session D3c: THE EXTRACTOR AND THE VERIFIER on `m16/fix-3c` (2026-12-14; model kimi-k3.1-pro).** Sentences 33 and 35 are implemented with their regression pins; T3/T4/T5 close A-130/A-131. The gateway verifies registries through its runtime parser and derives the production image registry from one source, excluding `fixture = true` models. A-121/A-122 are retired with byte-identical assertions. Corrections `3e3d2e7`; implementation `69a6fb5`; generated-image fix `4864b6e`; retirements `76d9b6c`/`202f18c`; CI trigger `91c1dc8`. Final suite and CI evidence is in the session report.
- **M16 / Session D3b: THE COUNTS, CEILING, FALLBACK, HISTORY AND ALIASES on `m16/fix-3b` (2026-12-14; model kimi-k3.1-pro).** Sentences 27, 29, 31 and 34 are green on SQLite and Postgres. Migration 0022 adds the public forwarded-prompt count; 0023 freezes legacy billed counts without changing stored cost. Four proofs are retired with byte-identical assertions. Sentences 33 and 35 remain red by design; A-130 and A-131 record the frozen-suite contradictions in sentences 17/19 and M9-D's reserve pin. Implementation `9a591e2`, lint/shutdown fixes `6370c31`/`6df1c39`, corrections `ab859af`/`2c003b1`, retirements `29cf366`/`926881b`/`df52c35`/`7e86364`; CI branch trigger `95b6f89`.
- **M16 / Session D3a: RESERVATIONS, STREAMS, SHUTDOWN AND LIMITS on `m16/fix-3a` (2026-12-13; model kimi-k3.1-pro).** Sentences 28, 30, 32 and 36 are green on SQLite and Postgres; sentence 37 stays green. Eight exploit/meta proofs are retired with byte-identical assertions. Migration 0021 separates reserved from metered burn and scopes leases by instance and boot. Later-session sentences 27, 29, 31, 33, 34 and 35 stay red. A-129 records the frozen C6 clean probe's contradictory negative-limit expectation; no test was edited to hide it. Implementation `81ad21a`/`fd24ee2`/`4aeba47`/`b165431`, pushed at `ed08b8a`; final docs-head CI is in the session report.
- **M16 / Session A5: THE RE-AUDIT'S FINDINGS AS FAILING TESTS on `m16/suite-4` (2026-12-13; model kimi-k3.1-pro).** Sentences 27–36 are RED on main `fd16d80` for founder rulings R22–R30; sentence 37 is GREEN on main and kills mutants M06/M07/M11/M12 in a disposable worktree. All 25 earlier doctrine tests stay GREEN. The suite, additive fixture metadata, SPEC round-three line and explicit CI push branch are committed; full leg evidence, mutation results, pushed-head CI and cleanup are in Session M16-A5 below. Not merged.
- **M16 / Session C6: RE-AUDIT OF THE FIX ROUND on `m16/audit-2` (2026-12-13; model GLM 5.4).** All 16 retired PoCs in `m16_audit.rs` fail on the fixed code (SQLite + Postgres). Fourteen new PoC-backed findings (A-115 to A-128: 7 high, 6 med, 1 low) live in `crates/gateway/tests/m16_audit_2.rs` (15/15 passing on SQLite + Postgres); 4 of 12 mutants of sentences 17–26 survive. Not merged; findings route back through the user.
- **M16 / Session D: THE AUDIT FIXES ARE GREEN on `m16/fix` (2026-12-12; model Kimi K3.1-Pro).** Sentences 17–26 pass and sentences 1–15 remain green on both databases in CI. Sixteen dead exploit PoCs are retired with byte-identical assertions; A-112's all-current-row probe deliberately remains active. Migration 0020 carries trusted reasoning, requested/supplier model provenance, stored flags and billed counts. No dependency changed. Implementation `a446dea`/`b08d52b`/`2d70fdd`/`f80f267`, retirements `d1a0977..b9cd16d`; CI run 48965091667 is green. The final documentation head is reported separately.
- **M16 / Session A4: SENTENCES 17 TO 26 AS FAILING TESTS on `m16/suite-3` (2026-12-11; model kimi-k3.1-pro).** Ten appended tests encode founder rulings R17–R21, A-097 to A-114 and D52 without touching product code, an existing assertion or `DIRECTOR.md`. The fifteen earlier sentences stay green; every new sentence is RED on main `c4036ae` for its stated missing behavior. The branch is explicitly on CI's push trigger. Sentence legs, first failing assertions, pushed head and CI evidence are in Session M16-A4 below.
- **M16 / Session C: ADVERSARIAL AUDIT on `m16/audit` (2026-12-11; model GLM 5.4).** Eighteen findings, A-097 to A-114, each with a passing PoC on both databases: three high (declared reasoning is an unbounded payment-bearing number the payee writes; a `stream_options` panic after both reserves closes a root pool with two requests; a negative supplier count is a quota credit). The fifteen sentences miss the count-evasion shapes and three of eleven mutants survive. Verdict on B: the `reasoning_declared` mark is not enough; a ruling is needed. Not merged; findings route back through the user.
- **M16 / Session B2: SENTENCES 15 AND 16 IMPLEMENTED on `m16/implement-2` (2026-12-11; model Kimi K3.1-Pro).** All fifteen sentences are green on SQLite and Postgres. Tool calls are counted from their returned names and exact arguments, including per-index streamed assembly; declared reasoning is stored separately, marked, compared as visible + declared, and billed at the supplier total within tolerance or the expected count outside it. No test, fixture, assertion, dependency or `DIRECTOR.md` changed. Full verification and pushed-head CI evidence are in the Session M16-B2 entry below.
- **M16 / Session A3: SENTENCES 15 AND 16 AS FAILING TESTS on `m16/suite-2` (2026-12-10; model MiniMax-M4).** The two doctrine sentences the first suite missed are appended to `crates/gateway/tests/m16_doctrine.rs` on the implementation head `f1569b4`: a tool call's name and arguments are counted as completion text, and declared reasoning is taken on trust, added to the expected count for the comparison and the bill, and marked `reasoning_declared`. Thirteen sentences stay green and both new ones are RED for their stated reasons; no product code, no existing test and no `DIRECTOR.md` changed. Full entry below.
- **M16 / Session B: THE RECOUNT IMPLEMENTED on `m16/implement` (2026-12-10; model Kimi K3.1-Pro).** The thirteen doctrine sentences are green on SQLite and Postgres. A lazy, hash-verified local tokenizer registry drives prompt/completion recounts; gateway-first effective counts now feed usage JSON, quotas, attributed burn and settlement without changing the caller's OpenAI response. The real Qwen2.5-7B-Instruct asset was fetched by the live script and hash-verified, then loaded through the production registry; an earlier discovery download was removed. Dependency, test, push and CI evidence is in the Session M16-B entry below.
- **M16 / Session A: THE RECOUNT AS THIRTEEN FAILING TESTS on `m16/doctrine-suite` (2026-12-10; model Kimi K3.1-Pro).** Roadmap R4a is an executable spec before product code: all thirteen sentences live in `crates/gateway/tests/m16_doctrine.rs`, each RED on main `c000104` for its stated missing provenance, recount, flag, metering, summary or asset-verification behavior. The tiny tokenizer registry and fixtures are offline; no product source or migration changed. SPEC M16 is inserted, unchecked, by the founder's 2026-12-10 decision. Full contract, RED log, dependency proposal and pushed-head CI state are in the Session M16-A entry below.
- **M15 / Session SG1: implemented on `feat/spend-guard` (2026-12-09; model Kimi K3.1-Pro).** The actual ops prepay/post-root doors fail closed on drift or unavailable prices, new JSON operation records carry price/time/source/mode, and the existing dashboard shows cached-price status and the pause banner. M6, M10 and M11 keep their order; no gateway sender, chain-program edit or chain call. Tests and push/CI evidence are in the M15 log entry and SG1 report.
- **M11-E / U1: DONE ON DEVNET UNDER R15 (2026-12-08, release-engineering session; model Kimi K3.1-Pro).** Proposal 14 upgraded alone at slot 530,814,831; proposal 15 migrated at 530,815,097 after a successful 0/0/0 simulation; Pool/three roots now read 274/248 B. The first three-leaf root (window 1796731218) paid two different depositors through direct and assisted doors, proposal 16 ruled its challenge stands, and phantom index 3 landed `InvalidProof` 6013 at slot 530,816,056. The 266-slot fail-closed window and mainnet runbook are recorded in `docs/devnet-m11.md` Parts 4–5; machine evidence is in `deploy/devnet-m11.json`. A-091 is fixed by R15.
- **ROUND THREE MERGED TO MAIN (2026-12-08, director merge chore).** The four reverts of the mistaken 2026-12-07 push were reverted, m11/fix3 (D4, D4b, D4c) and m11/audit-c4 (C4) were merged, the A-090 PoC was retired with its mapping to sentence 38, CI's push trigger is main only. Doctrine 38/38; the audit file green with 23 ignored. The design is frozen after C4: the next change to the settlement program is the devnet migration and upgrade, in their own session.
- **SUPPLY CHAIN (2026-12-07, director chore):** `serde_json` 1.0.154 → 1.0.157 in `Cargo.lock` for RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (both reachable: the gateway parses untrusted JSON). Justification (workflow step 10): a patch release inside the same minor, no API change, no new dependency; adopted because the advisory is live and the crates are production. AUDIT A-089. Branches cut before this commit (m11/fix3, m11/fix3-suite) carry the old lock; their Supply-chain job reads red until they take main's lock at merge.
- **M11-C4: THE THIRD ROUND RE-ATTACKED on `m11/audit-c4` (2026-12-07/08, doctrine-suite Session C; model GLM 5.4).** The D4/D4b fixes hold: R10's rounds, the one clock, R12's field, R13's release, the migration, the events and the original surfaces A–L and W–AD came back clean (nine `clean_c4_*` checks; the 22 ignored PoCs red at their exploit steps; 22/22 mappings verified; the IDL a structural match; both ops clients compile `--locked`). **One PoC-backed finding: A-090 MED** (a legacy `Challenged` root loses its STANDS ruling in `migrate_v1` — `challenged_at = 0` against a positive-only guard — so an honest root that is pending at upgrade time can only be ruled FALSE; devnet has no pending challenge today). **The freeze sentence is NOT issued: A-090 blocks it until the founder rules** — fix it, or accept it with the runbook line "rule every pending challenge before the upgrade". Doctrine 37/37; audit file 32 green / 22 ignored; full pool 111 green / 22 ignored. CI verdict of the pushed head: see the session report.
- **M11-D4: THE THIRD ROUND IMPLEMENTED on `m11/fix3` (2026-12-07, doctrine-suite Session B; model Kimi K3.1-Pro).** Doctrine **36/36 green**; audit **22 green / 0 red / 22 ignored** after the founder-authorized retirement of exactly seven superseded C3 tests. R10–R13, the 240-byte root, marker-free disputes, the one pause-aware clock, resumable migration and no-op toggles are implemented; IDL and offline ops builders match. Implementation `fafd9c0`, seven retires `08b54ee`, SPEC D48 `ffbc579`; CI and full-suite close-out below.
- **M11-A4: THE THIRD ROUND AS FAILING TESTS on `m11/fix3-suite` (2026-12-06, doctrine-suite Session A; model MiniMax-M4).** Sentences 26, 27, 28 and 30 amended in place (the replaced text kept as history in each doc comment) and 31–36 appended; they encode founder rulings R10 (A-085), R11 (A-086), R12 (C3 item X), R13 (C3 item Y) and the round's pure fixes. Locally on main's ELF: doctrine **29 green / 7 intended RED** (26, 27, 28, 30, 31, 32, 33) and the three C3 pins as sentences 34–36 green by design. Suite head `d42ae56`, draft PR #13, CI run [47653662397](https://github.com/Phat1911/Tributary/actions/runs/47653662397) **EXPECTED RED** (Rust Test step only). Full entry below.

- **Date:** 2026-12-07 · **Spec:** v0.3 (decisions D1–D48)
- **M11-C3: THE SECOND ROUND RE-ATTACKED on `m11/audit-c3` (2026-12-06, doctrine-suite Session C; model GLM 5.4).** The fd41896 fixes hold against every earlier PoC (fifteen ignored PoCs red for the right reason; doctrine 30/30; full pool 101 green / 15 ignored), and the re-attack adds **four PoC-backed findings: A-085 MED** (a pre-funded ruled-challenger marker makes a stands ruling impossible — one key freezes a root for good for a fee plus rent), **A-086 MED** (the pause freezes the window end, not the clock: a root lapses DURING a pause), **A-087 LOW** (`migrate_v1` trusts its root list: a duplicate strands renter money for good, an omission bricks a root) and **A-088 MED** (a suite gap: three mutants of the second round pass all 30 doctrine tests — three pins). The two event contracts A3b left open are pinned green. Verdict on Y: observation (doctrine test 30 pins it), with the arithmetic. Nothing fixed; routes back through the user. Details: the M11-C3 entry below.
- **M11-D2: SECOND-ROUND IMPLEMENTATION on `m11/fix2` (2026-12-06, doctrine-suite Session B; model Kimi K3.1-Pro).** Doctrine 30/30 green on the real SBF ELF; full pool **86 green / 15 ignored**, with audit_c **14 green / 15 ignored** after the founder-authorized R7b fixture rewrite at `b75cf0c`. R7–R9, the final layouts, R9 markers, expiry and legacy migration are implemented with the IDL and offline clients. Final push/CI state is recorded in the Session D2 entry below.
- **M11-A3: THE SECOND ROUND OF FIXES AS FAILING TESTS on `m11/fix2-suite` (2026-12-06, doctrine-suite Session A; model kimi-k3.1-pro).** Eight appended tests (23–30) encode A-078..A-084 and founder rulings R7–R9. Test 23's two A-080 pins are GREEN by design; tests 24–30 are RED for the intended missing field, refusal or instruction. Suite head `379413354514e1a1a64610ba5642ee3b6625eeb1`; CI run [47601351385](https://github.com/Phat1911/Tributary/actions/runs/47601351385) is the intended EXPECTED RED: Rust fails only doctrine tests 24–30; the other four jobs are green. Full entry below.
- **M11-C2: SAT-3 RE-ATTACKED AND THE AUDIT FILE CLOSED on `m11/audit-c2` (2026-12-05, doctrine-suite Session C2; model GLM 5.4).** The cc49476 fixes hold against the original surface; the re-attack adds seven PoC-backed findings — **A-080 MED** (two more program mutants pass all 22 doctrine tests: the release halves of R4 and of the A-075 fix are unpinned), **A-083 MED** (an unclaimed remainder is reserved for good, so the operator can block every renter refund at no bond risk), **A-079 MED** (a regression of invariant 8: `leaf_count` is emitted by no event), and four low (A-078, A-081, A-082, and A-084 — the upgrade hazard: an in-place upgrade bricks every legacy account and needs a migration instruction first). The audit file is closed as the kickoff authorized: the nine fixed PoCs are `#[ignore]`d with their doctrine mapping, and the three structural tests pass under the new rules without a weakened assertion. Pool set green locally: doctrine 22/22, audit file 20 green / 9 ignored. Re-attack commit `6a5a881`; head and CI in the log entry below. Nothing fixed here — findings route back through the user (step 14).
- **M11-D: SAT-3 FIXES IMPLEMENTED on `m11/fix` (2026-12-05, doctrine-suite Session D; model kimi-k3.1-pro).** Doctrine 22/22 green; all nine exploit PoCs red for the fixed flaws; three old-doctrine audit fixtures also red without assertion edits. Implementation head `cc49476`, draft PR #8; CI and limitations in the Session D log below.
- **M11-A2: THE FIXES AS FAILING TESTS — SUITE PUSHED on `m11/fix-suite` (2026-12-05, doctrine-suite Session A; model kimi-k3.1-pro).** Ten appended tests (13–22) encode A-068..A-077 and founder rulings R1–R6. Tests 13–21 are RED on main for the named missing refusals; test 22's two A-077 pins are GREEN by design. Suite head `8c9add7`: CI Rust red only on those nine tests, the other four jobs green. Original test 5 still asserts the superseded stands-window waiver and is deliberately untouched; it conflicts with R3 and needs founder/director routing before Session D. Full Session A2 entry below.
- **SAT-3 / M11 ADVERSARIAL AUDIT — DONE on `m11/audit-c` (2026-12-05, doctrine-suite Session C; model GLM 5.4).** Ten PoC-backed findings against the settlement and its suite: **A-068 HIGH** (a Merkle proof is bound to its index only modulo the tree depth, so one leaf funds many claims — any depositor can take a whole root's total), A-069 (a paused pool still pays out), A-070/A-071 (the liar's arithmetic and the `stands` waiver), A-072 (a refund voids a posted root), A-077 (two program mutants pass all twelve doctrine tests), and four low. Pool suite 71/71 locally. Nothing fixed here — findings route back through the user (step 14). Detail in the SAT-3 log entry below.
- **SAT-2c / M11 DEVNET SLASH — DONE on `m11/devnet-slash` (2026-11-28, careful-Solana-ops persona).** The last unrun path of the dispute flow is live on devnet: a third root (window 1795831844, one leaf, 100,000 micro-USDC) was challenged 20 slots after posting by the non-operator/non-member rogue-upgrader key, the Squads 2-of-2 ruled it **`RootFalse`** (proposal **index 13**, slash 50,000 to the custodial renter key), the permissionless `slash_bond` crank — signed by nothing but its fee payer — moved **50,000 micro-USDC out of the bond vault to the renter's token account** (bond 149,040 → 99,040; renter 19,849,040 → 19,899,040; root `Slashed`), and a claim on the slashed root landed as a `RootFrozen` 6015 refusal. The escrow (150,960) never moved. **One kickoff wording was corrected against the program contract: the ruling's `victim` is the renter's KEY (the owner the slash destination must have), not the token account — read literally it would have stranded the root `ProvenFalse` (AUDIT A-066).** Evidence in `docs/devnet-m11.md` Part 3 and `deploy/devnet-m11.json` `slash`; push/CI close-out is in the milestone log below.
- **SAT-2b / M11 DEVNET PROOF — DONE on `m11/devnet-proof` (2026-11-28, careful-Solana-ops persona).** The reviewer-requested half is live on devnet: a second 100,000 micro-USDC root (window 1795831843) was challenged by a non-operator/non-member key, an assisted claim landed as a `RootFrozen` 6015 refusal, a Squads 2-of-2 `RootStands` ruling executed at proposal index 12, and the depositor's own key then paid the marker rent and claimed directly after the window. Final read-back: root Active with `stands_ruled=true`, `paid_out=total_payout=100000`, escrow 150,960, depositor ATA +100,000, bond 149,040. Evidence in `docs/devnet-m11.md` Part 2 and `deploy/devnet-m11.json` `proof`; push/CI close-out is in the milestone log below.
- **SAT-2 / M11 DEVNET SYNC — DONE on `m11/devnet-sync` (2026-11-28, careful-Solana-ops persona).** The devnet program `9pEmyx…` was upgraded to the M11 settlement code THROUGH the existing Squads 2-of-2 (proposal **index 11**, founder + teammate-rotated approvals, execute sig `37JFtEwY…`, deployed slot 527064271; ProgramData extended +65,536 top-level FIRST because the M11 ELF grew to 406,128 B — lesson 1). Authority is STILL the vault, admin/backend unchanged, pool ACTIVE (did not arrive paused). Then a REAL settle run: renter prepay 200,000 micro-USDC into the vault, `fund_bond` 149,040, `post_root` (window 1795831842), 100-slot challenge window waited, and **`claim` PAID 149,040 micro-USDC** to the depositor (162,000 burn − 8% fee) — vault 200,000 → 50,960, depositor ATA +149,040 exactly. Full evidence (every sig + solscan/explorer links + read-back) in `docs/devnet-m11.md`; machine record in `deploy/devnet-m11.json`. **Found LIVE and fixed (ops tooling only, zero product-code change): the ATA program moved — canonical is `…JA8knL` on both mainnet and devnet, the legacy `…JA8knN` is gone; the glue + soak client carried the stale id, which would have broken every ATA derive/create on-chain.** Log archive: `target/soak-logs/m11-*.log`.
- **M11-B: SETTLEMENT IMPLEMENTED TO GREEN on `m11/doctrine-suite` (2026-11-27, doctrine-suite Session B).** All six handlers (`fund_bond`, `post_root`, `claim`, `challenge`, `resolve_challenge`, `slash_bond`) and all four Merkle helpers implemented; **the full pool suite is 54/54 green (9 unit + 20 adversarial + 9 audit_session_c + 4 journey + 12 m11_doctrine)**, including the demo slice (doctrine tests 1,2,3,4,7,10,11,12). SHA-256 by the `sol_sha256` syscall using the SBF static-syscalls convention (murmur3 hash → syscall fn pointer, no dependency; AUDIT A-063). Two suite construction bugs found, proven and fixed by the founder's in-session ruling (A-062 claim root writable, A-063 non-multisig resolve leg). GLUE `scripts/devnet-m11/` (payouts JSON → tree → fund_bond/post_root/claim, devnet) and the tracked Anchor IDL (`programs/pool/idl/pool.json`, built with the Anchor CLI 1.2.2) shipped. fmt + clippy clean; no new dependencies. Full entry + limitations in the log below.
- **SCREEN-1 — DONE (2026-11-26): the settlement screen, part 1 (runbook step card; dashboard only, no gateway change).** New page `apps/dashboard/app/org/settlement/page.tsx` + a sidebar link (org_admin, like every `/org/*` page): pick a root pool → the depositor × bucket table (contributed / burned / earned — exact dollars, exact micro-USD on hover) → **Settle last hour (8%)** → the run's window, Distributable = Fee + Paid out + Undistributed, and the payouts. A new exact formatter (`formatMicroUsdExact`), because the cent-rounding one prints `$0.00` for real settlement figures. Manual journey: `docs/founder-journey-settlement-screen.md` (workflow step 12). **Found on the way and OPEN — A-061 (high, worker's assessment; residual of A-050): a later depositor whose `provider` string sorts before the incumbent's takes 100% of a family's traffic at 1% weight, receives the member prompts, and can take the family offline. PoC in AUDIT.md; needs a ruling; NOT fixed here (gateway out of scope).** Gates: lint / tsc / build / build:export clean; browser walk 46/46 through the baked path; journey dry-run 21/21. Push state and CI verdict: the close-out note in the log entry.
- **CI-GREEN CHORE — DONE (2026-11-26): main's two reds cleared, no product code.** (1) cargo-deny RUSTSEC-2026-0592 — `url` 2.5.8 → 2.5.9 with its FORCED companion `form_urlencoded` 1.2.2 → 1.2.3 (the only two lock entries; the companion is required by `url` 2.5.9's own manifest — the kickoff's tripwire fired and the director ruled "land both"); `deny.toml` untouched; A-057. (2) The flaky `a_refused_pick_falls_back_to_sibling_capacity` pin — diagnosis CONFIRMED (the hunt drained B too: 19% per DB leg), setup fixed by depositing B AFTER the hunt, all five assertions byte-identical, 50/50 binary runs green per database. Local gates: fmt / clippy / deny clean, full workspace dual-DB 198/198, standing pins 2 green / 10 red. **CI verdict of the pushed fix head `3a29811`: GREEN — [run 45750240229](https://github.com/Phat1911/Tributary/actions/runs/45750240229), all five jobs.** Full entry in the log below.
- **M9-D: FIX SESSION — Session D DONE (2026-11-19, persona: senior payment-systems engineer; fixes never weaken tests): ALL SEVEN Session C findings closed (A-047..A-053 fixed, A-054 addressed) — the 10 exploit PoCs in `crates/gateway/tests/m9c_audit_poc.rs` are RED forever (exploits dead; the file EDIT-FROZEN per the kickoff, no ruling named its tests), the 2 clean probes stay GREEN, and CI now enforces that standing-pin state as a first-class invariant (the "Standing pins" step fails unless exactly 10 red + 2 green). Headline fixes: settle-side clamp with operator-eats-it overage doctrine (A-047), settle-run journal + delta attribution + identical-window replay (A-048), /settle POSTS THE BOOKS via the founder-approved NEW template `capacity.consume` (Dr claims.contributed / Cr revenue.usage) → settle.fee → settle.distribute, positions become true caches with claims/capacity mirror invariants (A-049, per the director ruling + founder approval 2026-11-19), serves-based bucket admission + smallest-name/provider tie-breaks (A-050), status filter in resolution (A-051), REAL fallback on refused picks (A-052, founder-ruled in-doctrine — no suite edit proved necessary), saturating metering + i128 settlement + zero-report estimate floor (A-053). Permanent successor pins live in `crates/gateway/tests/m9d_fix_pins.rs` (8 tests, additive). cargo-deny: humantime/chrono/lettre advisories ignored-with-justification per founder ruling (A-055/A-056; revisit tripwire 2026-11-24 after the hackathon). Full entry in the log below.
- **M9-C: ADVERSARIAL AUDIT — Session C DONE (2026-11-18, systems-accounting attacker persona): 8 findings (3 high / 3 med / 1 low + suite-recursion low), all PoC-proven dual-DB in `crates/gateway/tests/m9c_audit_poc.rs` (12/12 assert-the-exploit green on the vulnerable tree — each flips red the day its finding is fixed). Findings live in AUDIT.md A-047..A-054 with the founder's four mandatory pointers; headline: per-bucket overdraw IS possible (estimate-gap, A-047), settle windows double-credit (A-048), /settle never posts the books so rule-7 solvency is blind to payables (A-049), and bucket resolution is a free-string ordering game — a 1%-weight deposit captures 100% of a model's traffic (A-050). Bait verdicts: #1 verified (A-048), #2 verified (A-052), #3 refuted for the hot path (single-arg stubs are caller-less; `_for` forms carry multi-bucket keys), #4 verified two ways (A-053). Attempted-clean categories + full report in the session close-out; no code or existing test was touched. Findings route to a fix session through the user. Full entry in the log below.
- **v0.1.4 "TRUTH RELEASE" SHIPPED (2026-11-11):** docs-honesty release closing the external review's findings — README business-model/truth restructure, storefront repo description+topics fixed, deploy-docs truth pass, `audit_log` DB-enforced append-only (A-046), threat-model doc, `create-admin` env password; tag `v0.1.4` on `cc9f479` (CI green, E2E flake re-run), GHCR `0.1.4`/`latest` multi-arch, release notes WITH the depositor-experimental + audit-this-week sentences, demo 8112 re-pinned (healthz 200). Full entry + fast jump in the log below. M9's Session C (adversarial audit) remains the next gate.
- **M9-B: IMPLEMENT TO GREEN — Session B DONE on `m9/doctrine-suite`: 13/13 red → 0, dual-DB; merged to main (merge SHA + main-CI verdict recorded at close-out below).** Depositor mode implemented to the Session-A contract without touching a single test: the D43 split (`settle::split_settlement` — earnings follow the burn, per bucket, deterministic largest-remainder micros), the routing policy (`ProRataByClaims` — weight IS claims.contributed; splitmix64 draw mixing), the bucket/key registries (hyphen-prefix longest-match families, revocation-aware eligibility), the per-bucket overdraw guard (single conditional UPDATE, A-020 shape, fail-closed), burn attribution at settle-time only, the M9 pricing slice v0, and the three public endpoints (`POST /pools/{id}/deposits`, `GET /pools/{id}/bucket-positions`, `POST /pools/{id}/settle`) plus `kind:"root"` on pool creation. **Pricing v0 note (director GO scope note 1): `PRICE_MICROS_PER_TOKEN = 150` µ$/token (=$0.15/1K tokens) in `crates/gateway/src/depositor_mode.rs` — a PLACEHOLDER with a named owner (D23's price table replaces it); scoped ROOT-pools-only because V1 pins `cost_micros == 0` (gateway tests/api.rs "cost stays 0 until pricing").** **Settle asymmetry (director GO scope note 2, flagged to Session C): `/settle` updates `depositor_bucket_positions.earned_micros` directly and does NOT post `settle.fee`/`settle.distribute` through the books (asymmetric with `/deposits`, which posts `deposit.capacity`); the ledger side of settle stays pinned by the ledger suite via the public trait.** Session C (adversarial audit) is the next gate. See the milestone log entry below.
- **M9-A: DOCTRINE SUITE ON BRANCH `m9/doctrine-suite` — expected-red artifact SUPERSEDED by M9-B (suite now green).** Session A (doctrine-suite mode, step 14) filed D43 + A-044 same-commit with the suite: migration 0016 (attribution columns + `depositor_bucket_positions`, additive only), stub interfaces (`crates/ledger/src/settle.rs`, `crates/gateway/src/depositor_mode.rs` — the A/B contract, all `todo!()`), and the 14-test doctrine suite (`crates/{ledger,gateway}/tests/m9_doctrine.rs`) whose names ARE the 11 kickoff sentences. Invariant 9's family-mode pin is GREEN on the branch by design (it pins UNCHANGED V1); every behavioral M9 test was red on the stubs. GO granted 2026-11-11 with two refinements (recorded in the M9-B log entry). See the milestone log entry below.
- **M7: DONE (2026-10-28) — V2's truth spine, shipped dark.** LedgerTrait + double-entry ledger at f0c25ca→8bbee09: migration 0015 (chart/accounts/entries/balances-cache, dual-DB), DB-level append-only on both engines (SQLite RAISE(ABORT) triggers re-armed every start; PG `tributary_app` role split, SELECT+INSERT only) with red-first burglar alarms, posting-rule-only creation (6 templates), property tests (per-txn balance, trial balance, normal balances, cache reconstruction, rule-7 solvency never violable by template flows), loud alarms (drift/trial-balance/solvency), journey proof via public trait only, deploy/README honest-boundary section. D38 recorded same-commit. **Zero V1 behavior change: full workspace 172/172 dual-DB, fmt/clippy/geoip-clippy clean, zero new dependencies.** Kickoff's "next: 0005" was stale — director verified, used 0015. Director chart rulings (rule-7 membership + fee placement) recorded in D38/AUDIT A-030/031. Known limitation: the binary still connects as DB owner; the app-role flip is an M10 deployment step (role exists, CI-tested). Next: M8 (Solana program — shares, escrow).
- **M6: IN PROGRESS — slice 1 DONE (2026-10-27, docs) + M6-S1-F1 FIXED & released as v0.1.3 (same day, director extension).** Pilot onboarding surface shipped against live v0.1.2: pilot-feedback issue template, deploy/README upgrade rung (pull REQUIRED, tag-pin, rollback verified 0.1.2→0.1.0→0.1.2), docs/pilot-support.md runbook, docs/onboarding-org-admin.md DRAFT v1 (empty box → first request, Playwright-verified green incl. pre-upstream quota proof). Slice-1 finding M6-S1-F1 (minute-budget dialog sent `limit_tokens` labeled "(requests)" — bricked members) fixed red-first with a CI-enforced wire-payload pin (new Playwright e2e job, first run green), released as **v0.1.3** (run 40507195511), smoke-verified on the released image, demo 8112 re-pinned; docs reworded with pre-0.1.3 symptom retained. Slice 2 (guide rewrite) waits on founder pilot-1 friction log. M6 done-when unchanged: first real org daily-driving it.
- **M5.5: DONE (closed 2026-10-27, slice 2 = Gemini)** — slice 1 (2026-10-26): landing live at https://phat1911.github.io/Tributary/, Tailscale rung stranger-proofed (findings #1–#7), video script, journeys A/B/C PASS. Slice 2 (2026-10-27): Gemini as a first-class pool provider — proven provider-agnostic by construction (no gateway-code change; base_url + Bearer already spoke the compat endpoint). J-A/B/C public-API journeys dual-DB green (`m55_gemini.rs`); J-D official-SDK contract legs vs mock Gemini-compat upstream green (same CI script); dashboard provider select + column; README/deploy/landing honest paragraphs + model-ID verify curl + rate-limit honesty; J-E founder real-key script shipped (`docs/founder-journey-m55-slice2.md`). Demo stack RE-STAGED collision-proof (`tributary-demo` @8112, dual-homed on demo-net, stories green, shadow flag dismissed, usage parity re-seeded: 281 rows / 15 days / 460K tokens). **Residue until real: demo video records ~2026-11-12, README link lands same day — Nov-7 director checkpoint chases it.** Next: M6 (pilot onboarding; adoption focus, V1 entirely free per D35).
- **Code:** M5 complete and director-verified (2026-10-25): full hardening block red-first (A-019/020/021/022bc/026/028), packaging + GHCR v0.1.0 live, SDK contract tests in CI, public scrub + full-history rewrite clean, founder stranger run PASSED. Close-out 53c0430. Known leftovers: stopwatch number (optional, M5.5), D32 sequential-sharing blind spot (documented), concurrency_flags_for_key cleanup decision (open, pre-M5 leftover).
- **Post-close events (2026-10-25/26):** LinkedIn humble-launch post shipped (four ask doors per D34); launch-post assets chore done (79bbb80 — seed_post_demo.py, post_shots rig, stack staging); stranger-finding #4 fixed live: quickstart master-key step promoted to its own line (969cfdf); GDG hackathon entry recorded (D36); Product Hunt launch planned for early December post-M5.5 (feedback-not-upvotes; vault holds the doctrine).
- **DevExchange artifacts committed (2026-11-11, v0.1.4 chore 0):** `demo/devexchange-slides.html` + `docs/devexchange-{demo,runbook}.md` — the sources behind the already-deployed Pages slides (`b9219c9`) and the frozen Nov-7 event materials; committed verbatim (their v0.1.3 references are historical fact, not current-version claims).

## Milestone status

| M | Status | Notes |
|---|---|---|
| M0 | **done** (2026-10-14) | CI green: [run 38572086285](https://github.com/Phat1911/Tributary/actions/runs/38572086285) |
| M1 | **done** (2026-10-15) | CI green incl. dual-DB tests: [run 38682358525](https://github.com/Phat1911/Tributary/actions/runs/38682358525); local end-to-end smoke vs mock upstream ✓; real-OpenAI curl demo pending user key |
| M2 | **done** (2026-10-17) | CI green on `main` incl. dual-DB tests + cargo-deny: [run 38996743570](https://github.com/Phat1911/Tributary/actions/runs/38996743570); local dual-DB 59/59 (SQLite in-memory + Docker Postgres 16 on :5433); done-when `m2_isolation.rs` green |
| M3 | **done** (2026-10-17) | CI green on `main`: [run 39051018301](https://github.com/Phat1911/Tributary/actions/runs/39051018301) — Rust (fmt/clippy/test dual-DB) ✓, cargo-deny ✓, dashboard lint+typecheck+build ✓ (first run 39050675931 caught a lost script entry — fixed in 8efa119). Local: Rust dual-DB 76/76 twice consecutively (SQLite in-memory + Docker Postgres 16 `tributary-pg-m3` on :5433, removed after) + dev-proxy smoke vs a mock control plane; done-when: org-admin journey through the UI (see log) |
| M4 | **done** (2026-10-22) | Closed at 38caee5 + round-2 fixes (A-023…A-029); two adversarial waves, 12 journeys, 127/127 dual-DB at close; open items A-019…A-022 ruled into M5. Post-close chore: member-keys expiry+cap surfacing (314ceb1, 132/132) |
| M5 | **DONE (closed 2026-10-25)** — director D35 descope ruling: docs site + landing + hosted demo → M5.5 (demo = recorded video over private network); D34 stub + D35 + M5.5 + rewritten M6 row swept into close-out. All done-when gates passed (stranger run, XFF-CIDR-pin proof, burst-bounded-by-estimate proof); §14 ticked with full implementation stamp. Was: | Hardening batch 1 committed at f40b99c (A-019 trusted proxies, A-020 quota reserve→settle→release, A-021 D32 dedupe, A-022c key-kind check, A-028 config-epoch + min-shadow) — all red-first dual-DB. A-022b done in batch 2: direct gates 403 approval_required + POST /pending-actions request endpoint (6 kinds) + all 9 legacy 202 asserts re-pinned to the M5 contract with end-state assertions intact (director note 1) + reserve-path 429 message distinguishes estimate-denial from cap-denial with formula inline (director note 2; deploy-docs half lands with Phase 2 packaging) + test IPs moved to transport sockets (A-019 production truth; shared-host bootstrap pattern in m5 harness). Remaining: A-026 new kinds (admin_key_quota, admin_key_quota_delete, admin_key_allowlist_add/remove, admin_key_mint, pool_quota_disable, pool_quota_rule_delete, provider_key_revoke, org_delete) — pattern: SensitiveKind variant + request-endpoint validation arm + execute arm + direct-endpoint gate. **RULING CORRECTION (director, 2026-10-24): provider_key_revoke has NO containment exemption — 4-eyes ALWAYS at ≥2 admins; single-admin orgs auto-pass WITH the audit marker.** Implemented as ruled. **A-026 DONE (batch 3): all 9 kinds live** — SensitiveKind variants + request-endpoint validation arms + execute arms + direct gates (upsert/delete quota-rules, allowlist add/remove, key mint, provider revoke ALWAYS, org delete before content-check), red-first (target/red-proof/a026-red.log, 6 behavioral failures) then 6/6 green dual-DB in m5_a026_gates.rs; fixtures updated to B-self-mint (mint-for-another-admin now correctly gates). **Flake #3 → AUDIT line (as directed): SQLite deferred-tx upgrade race in demote_org_admin_guarded — fixed with BEGIN IMMEDIATE arm, 3/3 stable.** /healthz DONE (72461b7): DB-backed 200/503 on the full app, dual-DB test. Phase 2a REVIEWED + FIXED (findings from live verification): (1) dashboard static export was blocked by the dynamic route /org/pools/[id] — converted to /org/pools/?id= query param + Suspense + trailingSlash, export now green (lint+tsc clean); (2) the binary did not serve the export — added ServeDir fallback via TRIBUTARY_STATIC_DIR (tower-http added to [dependencies], justified per workflow step 10: hand-rolling static serving would re-implement MIME + traversal guards); (3) REAL BUG: sqlx sqlite defaults create_if_missing=false — a fresh /data volume boot-looped ("unable to open database file"); fixed with mode=rwc in the URL connect; (4) REAL BUG: entrypoint.sh mode 711 (unreadable by the runtime user — shell scripts need r) — file normalized to 755 + Dockerfile chmod 0755; (5) deploy docs: quota estimate-formula disclosure added (director note 2), stale phase notes removed, port rationale generalized, rust tag 1.98→1 (local 1.99.1). Docker image builds (110MB) and container verified end-to-end: dashboard 200, /healthz 200, pools page 200, fresh-volume boot. Scrub COMPLETE at f924d05 (D20/D21/D27 de-specified, D29 tail removed; R1 Polar row + R2 audience line ruled KEEP). Phase 2a committed dd71729 (in-container create-admin+login verified). J7 DONE (f7cae37): scripts/contract_openai_sdk.py — official openai Python 3.37 + JS SDKs against the live /v1 (chat.completions + models.list, public-API provisioning via the manual_journey bootstrap), green locally, CI job `sdk-contract` added. J6 DONE (4f73c81): scripts/e2e_j6.py boots the real stack (static export served BY the gateway, exactly like the container) + apps/dashboard/e2e — Chromium walks login → create org → org visible, then an in-page fetch asserts UI and /api/v1/orgs agree (no-skew leg; page.evaluate because the Secure session cookie rides the localhost http:// exception in the browser but not in Playwright's API context). Stranger-run SIMULATION passed (2026-10-24): fresh clone → .env → docker build → boot → healthz 200 → dashboard 200 → create-admin → login 200, total 502s (~8.4 min, warm layer cache; build 493s). Two real defects caught and fixed en route: .env.* ignored deploy/.env.example out of clones (072cce4), and tsc picked up e2e/ inside the image build (071d7f0). CLEAN-machine caveat: a cold Rust build will exceed 10 min — the mitigation is publishing the GHCR image (tag → release.yml) and letting compose prefer the prebuilt image; founder decision at close. PUBLISHED (2026-10-24, director-ruled sequence): root README rewritten as the stranger's first tab (v0.1.0 status, ≤5-line quickstart, honest timing, links row) — e412b2e-equivalent, now a1f4d39-side; compose prefers the prebuilt GHCR image (pull_policy: missing) with source-build fallback. FULL-HISTORY REWRITE (director Option 1): pre-scrub jewels (pricing figures, pilot identities, D29 tail) lived in ~90 public commits — filter-repo replace-text (17-rule table) + M3-FINAL-REPORT.md path-purge, all refs, one pass; verified ZERO matches for every pattern across all 101 rewritten commits, HEAD tree byte-identical, commit count preserved; untouched history vaulted at target/tributary-pre-rewrite.bundle (a00f92d). Force-pushed main (38caee5→a1f4d39), remote SPEC/README verified clean. RECORDED CAVEAT (director, not actioned): GitHub may serve unreachable commits by direct SHA for a while; no forks exist; zero-audience residual ≈ nil. Tag v0.1.0 pushed → release.yml → GHCR image. v0.1.0 SHIPPED: ctutils fix (5e66ba6) re-tagged as v0.1.0; release run 40101073319 green; ghcr.io/phat1911/tributary:{latest,0.1.0} publicly pullable; the patched :0.1.0 image smoke-verified end-to-end (healthz 200, dashboard 200, create-admin, login 200). First post-publish CI also validated the pipeline (cargo-deny caught RUSTSEC-2026-0385 in ctutils 0.4.3 → 0.4.5). FOUNDER PERSONAL RUN PASSED (2026-10-25 08:37 ICT): fresh clone → README-only quickstart → compose pulled ghcr.io/phat1911/tributary:latest → create-admin → logged-in host dashboard at localhost:8111, zero assistance beyond two README findings that are now IN the README (shell requirement caa628b; compose-plugin diagnosis + compose-free fallback a1db959). Wall clock from instructions to report ≈13 min including human pauses; the machine path (pull+boot+admin+login) is the ~2–3 min leg per simulation — exact stopwatch number not captured (re-timing optional: docker compose down -v, rm -rf ~/Tributary, re-run). M5 GATE STATUS: stranger run ✓, hardening proofs ✓ (spoofed-XFF pin + burst/cap, dual-DB), SDK contract ✓ (CI), packaging/GHCR ✓. OPEN before the §14 tick, per the SPEC M5 row's own scope: docs site + landing page (posture line ruled, not built) + hosted demo (D25 Hetzner, not deployed) — tick requires shipping them or an explicit director descope. J1 XFF legs permanently pinned in m5_journeys (spoofed-ignored :391, trusted-honored :473 incl. forged-left-hop + all-trusted-chain) |


## M5 close-out (2026-10-25)

**Gates:** founder personal stranger run PASSED (README-only, pull path, logged-in host dashboard); spoofed-XFF-cannot-pass-CIDR-pin pinned dual-DB (m5_journeys :391/:473); burst-cannot-exceed-cap-by-more-than-one-estimate proven (A-020 tests); OpenAI SDK contract green in CI (official Python+JS); packaging/GHCR live and smoke-verified. Stopwatch number outstanding-for-the-record (2–3 min machine path honest; re-time at M5.5 if the landing page ever carries a number).

**Descope (D35):** V1 entirely free — no paid tier/support/hosting; deployment client-owned (VPS/Tailscale/LAN); D25 demo amended to recorded video over private network; D19 domains deferred; M5.5 row carries landing ("everything free" posture) + demo video + Tailscale rung in deploy docs; M6 = adoption focus, "≥1 pays" void. Tailscale blessed as rung-3; founder tailnet never a production dependency.

**Fast jump — everything M5 touched:**
- Hardening: `crates/{control,gateway}/src/**` (approvals, api, db, quota, auth/lib), `migrations/0012–0014`, tests `m5_journeys.rs` `m5_a026_gates.rs` `m4_journeys.rs` (re-pins) `common/mod.rs`
- Packaging: `deploy/{Dockerfile,entrypoint.sh,.env.example,README.md}` `docker-compose.yml` `.dockerignore` `README.md` `CONTRIBUTING.md` `SECURITY.md` `.github/workflows/{release.yml,ci.yml}` `apps/dashboard/{next.config.ts,package.json,tsconfig.json,app/org/pools/page.tsx,playwright.config.ts,e2e/}`
- Binary additions: `/healthz` + ServeDir static serving (`crates/gateway/src/lib.rs` `config.rs` `db.rs`, `crates/common/src/db.rs` create_if_missing)
- Journeys/tests: `scripts/contract_openai_sdk.py` (J7) `scripts/e2e_j6.py` (J6)
- Records: `SPEC.md` (scrub f924d05 + D34/D35/M5.5/M6 + §14 tick) `PLAN.md` `AUDIT.md` (flake #3) `.gitignore`
| M5.5 | **DONE (closed 2026-10-27)** | Slice 1 (landing/Tailscale/video script) 2026-10-26 + slice 2 (Gemini provider, J-A…E) 2026-10-27; §14 ticked. Residue: video records ~2026-11-12 |
| M6 | **in progress — slice 1 + F1 fix/v0.1.3 DONE** (2026-10-27) | Pilot onboarding surface (docs: feedback template, upgrade rung, support runbook, admin guide DRAFT v1) + M6-S1-F1 fixed red-first, CI-pinned, released v0.1.3, demo re-pinned. Slice 2 waits on founder pilot friction log |
| M7 | **done** (2026-10-28) | LedgerTrait + double-entry ledger, ships dark; f0c25ca→8bbee09; 172/172 dual-DB (16 new tests); D38 recorded; §14 ticked |
| M8 | **done (2026-11-01)** | Devnet soak COMPLETE: all 10 steps green (evidence in docs/devnet-soak-m8.md + deploy/devnet-m8.json); §14 ticked. Session C audit (2026-11-02): A-041/A-042 **fixed** (deployment-authority gate; post-CPI event reloads), A-043 accepted-until-M10 |
| M9–M11 | pending | V2 — Root Pool |
| M10 | **Session B1 built, not yet audited (2026-12-31, `m10/fix-1-b1`): 7 sentences green on SQLite and Postgres; D50 wallet-only door** | HTTP chain-door client and protocol, wallet routes/migration, root-pool gate and usage attribution; Session C deferred to after Demo Day. M10 is NOT ticked until C closes; pushed-head CI and the full regression verdict are in the Session B1 log |
| M12–M14 | pending | V3 — Operator network |
| M15 | **done — SG1 implementation, pushed-head CI reported separately** | Ops-client spend guard + evidence stamps + control/dashboard status; inserted 2026-12-08, built 2026-12-09 |
| M16 | **CLOSED 2026-12-28 (main be13c37, ac7a864): 55 doctrine sentences green on SQLite and Postgres; three further adversarial audits (C7, C8, C9); findings A-132 to A-159 fixed or formally accepted** | History: rounds one to five (sessions A1 to A7, B1 to B4b, C6, C7) built the recount, the extractor, the verifier, the registries and the stream money rules; round seven (A8 to A8d, D4c to D4e, C8, C9) closed sentences 47 to 56 under the founder's rulings of 23 and 27 December (the gateway's count is the bill on every stream; zero means none; the larger of two limits reserves; an abandonment never flags the supplier). Accepted limits: A-152, A-154, A-158(e). SPEC ticked; the oracle document refreshed |

## Milestone log (append per completed milestone; keep the most recent 10)

### 2027-01-01 — Session M10-B2: the buyer's wallet screens

**Scope.** Branch `m10/fix-1-b2` from `origin/main` `3f93bf2`; dashboard, its E2E, the founder journey and CI trigger only. M10 stays **built, not yet audited**: no SPEC tick, Rust, migration, service, script or `DIRECTOR.md` change. The buyer can connect Phantom or Solflare on devnet, bind with an ed25519 message signature, read the three balances, top up from the bound wallet, and withdraw only to that wallet (D50).

**What was built.** `app/org/wallet/page.tsx` uses the existing shell/cards and a member-only sidebar item. `components/solana-provider.tsx` fixes the cluster to devnet and reads `NEXT_PUBLIC_SOLANA_RPC_URL`, defaulting to Solana's public devnet RPC. Binding signs the challenge's UTF-8 bytes with `signMessage` and sends base64. Balances refresh every five seconds and after confirmation; spent links to `/me`. Top-up parses decimal text into integer micro-USDC with BigInt, deserializes the backend's partially signed legacy transaction, calls `signTransaction`, sends through the adapter, confirms, and shows the full signature as a Devnet Explorer link beside "Waiting for the network". Withdraw sends `{}`; no destination control exists.

**Dependencies (workflow step 10).** Solana's [React wallet cookbook](https://solana.com/docs/cookbook/wallets/connect-wallet-react) pins this legacy adapter recipe to `@solana/web3.js@1`; the selected current releases share its `^1.99.0` peer contract. Exact pins in `package.json` and `pnpm-lock.yaml`:

- `@solana/web3.js` **1.99.0** — legacy `Transaction` decoding, devnet endpoint and confirmation.
- `@solana/wallet-adapter-react` **0.15.40** — connection/wallet providers and the signing/send hooks.
- `@solana/wallet-adapter-react-ui` **0.9.40** — the accessible wallet choice button and modal.
- `@solana/wallet-adapter-phantom` **0.9.30** — Phantom discovery, message and transaction signing.
- `@solana/wallet-adapter-solflare` **0.6.34** — Solflare discovery, message and transaction signing.

**E2E verdict.** `e2e/m10-wallet.ts`, imported by the existing J6 spec so the unchanged Python runner includes it in CI, mocks all five contract routes, injects a Phantom provider, and holds RPC confirmation to prove the pending link/text. It asserts the bind signature, top-up body `{amount_micros: 10_000_000, paying_wallet}`, withdraw body `{}`, both explorer links, five-second polling, both wallet choices and integer money at six decimals. Full local `python3 scripts/e2e_j6.py`: **5 passed / 0 failed** (J6, F1, PG1, M10 money, M10 wallet journey). `pnpm install --frozen-lockfile`, `pnpm lint`, `pnpm typecheck`, `pnpm build` and `pnpm build:export` are green. The pushed-head CI verdict and run link are in the DONE report.

**Limits and comments.** The M10 API and Solana RPC are mocked until B1/B1b integration is available; no real wallet signature, live sidecar call or devnet transaction was attempted, and the founder's real devnet journey remains a manual gate. Three added comment lines against 843 added source lines; no product-code comments. `docs/founder-journey-m10.md` is the required ten-line manual script.

**Fast jump.** `apps/dashboard/app/org/wallet/page.tsx` · `apps/dashboard/components/{app-shell,solana-provider}.tsx` · `apps/dashboard/lib/{api,wallet}.ts` · `apps/dashboard/e2e/{j6-dashboard.spec.ts,m10-wallet.ts}` · `apps/dashboard/package.json` · `pnpm-lock.yaml` · `docs/founder-journey-m10.md` · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-31 — Session PG1: the Playground — one request from the browser, counted by the gateway

**Scope.** Branch `feat/playground`, cut from `origin/main` `a785b75`, not merged. One dashboard page for a buyer and for the demo: paste a key, pick a model, send one prompt to the gateway as the key would from any OpenAI-compatible client, see the answer and the usage row the gateway wrote. No Rust, no dependency (the textarea is a shadcn snippet), no spec rule changed; `DIRECTOR.md` untouched.

**What was built.** `apps/dashboard/app/org/playground/page.tsx`, in the sidebar as "Playground" for role `member` (the access of the member keys page `/me`; the page itself needs only `/auth/me` and the caller's own `/me/usage`). Fields: the gateway base URL (read-only), the key (a password field), the model (a select filled from `GET {base}/v1/models` called with the pasted key), the prompt (at most 4000 characters). Send: `POST {base}/v1/chat/completions`, `Authorization: Bearer <key>`, `stream: false`, `max_tokens: 200`; the page shows the answer and the latency, then the newest `/me/usage` row whose `key_prefix` is the pasted key's `sk-pool-<first5>…<last4>`, polled for up to 10 s and shown under "Counted by the gateway" with prompt tokens, completion tokens and the exact cost. Errors are plain sentences: 401 names the key, 429 names the budget or rate limit and carries the gateway's own message and `Retry-After`, 5xx names the gateway. Wire helpers live in `apps/dashboard/lib/playground.ts`.

**How it reaches the gateway — same origin only.** The crates carry no CORS, so a cross-origin call from the browser could not work and must not be made with a key. Deployed, the single binary serves the static dashboard beside `/v1`, so the page's own origin IS the gateway (`window.location.origin`, nothing to proxy). Behind `next dev`/`next start` the gateway is another origin, so `next.config.ts` gains a same-origin rewrite `/gateway/v1/:path*` → `{TRIBUTARY_API_URL}/v1/:path*` and the page calls `{origin}/gateway/v1/*` (the path is inlined at build time by `env.NEXT_PUBLIC_GATEWAY_PROXY_PATH`, empty in the export). That rewrite is the proxy: this dashboard is a pure client of the Rust binary with no Node server in production, so a Next route handler could not exist in the static export the container ships. The key rides only in each request's `Authorization` header; the proxy surface is the OpenAI-compatible `/v1` only.

**Where the key lives, and the proof.** Only in the page component's React state: never `localStorage`, `sessionStorage`, a cookie, a URL, a log or a database; the page says so in one sentence; the Clear button empties it, and navigation away unmounts the page, which drops it; the page shows the key only as `<first5>…<last4>`. Proof: the E2E journey asserts after a send that no storage entry, cookie, URL or page text carries `sk-pool-`, and that the raw key sits in exactly one input; `grep -n 'localStorage\|sessionStorage\|document.cookie\|console\.'` over the page and its helpers finds nothing.

**Tests (workflow step 12, public surfaces only).** `apps/dashboard/e2e/pg1-playground.spec.ts`, added to the spec list `scripts/e2e_j6.py` hands to Playwright (so CI's E2E job runs it): host admin → org + org admin → member + pool + provider key at the mock upstream + a member key, all through the product's API; the member signs in and opens Playground from the sidebar; a wrong key is refused with a plain 401; the real key loads `m-test`; "Say hi" → "Hello!" and "Counted by the gateway"; the shown prompt, completion and cost figures equal the API's newest row for that key prefix (the J6 no-skew leg); the intercepted requests are same-origin, bearer, `stream: false`, `max_tokens: 200`; Clear and navigation away both empty the field. Local verdict with a gateway built from this branch: **3 passed (J6, F1, PG1)** in the runner, and the PG1 journey **passed again against `next dev`** with `E2E_GATEWAY_PROXY_PATH=/gateway`, where the asserted URLs are `{origin}/gateway/v1/*`.

**Manual journey for the founder (step 12).** Sign in as a member who holds a key (or issue one to yourself from the pool page) → sidebar "Playground" → paste the key → Load models → the select shows the pool's models and the line "Using sk-pool-…" → type a prompt → Send → the answer with its latency, then "Counted by the gateway" with tokens and cost → press Clear: key, models and result are gone → open My keys & usage: the same row is the newest one there. Paste a wrong key → Load models: "The gateway refused this key (401)".

**Docs.** One row in README "What exists today" (the section is a table): 846 → 847 lines, 16 → 16 `## ` sections. **Comment budget:** 675 code lines and 52 comment lines added (0.77 comment lines per ten code lines).

**Push and CI.** Product head `9fe72f7` is pushed to `origin/feat/playground` (the branch is named in the workflow's push trigger), not merged; `main` was not changed by this session (`origin/main` stands at `f97f012` as fetched at close). [Run 52943596665](https://github.com/Phat1911/Tributary/actions/runs/52943596665) on `9fe72f7`: **green in five of six jobs** — Dashboard (install, lint, typecheck, build), Dashboard E2E (**3 passed in 16.0 s: J6, F1, PG1**), OpenAI SDK contract, Supply chain, M15 ops CLIs — and **red only in the Rust job's gateway-test step**, on `clean_c8_a_swept_lease_renews_to_nothing_and_settles_once_beside_a_live_reservation` (`crates/gateway/tests/m16_audit_4.rs`, "over: sweep boundary", 1 ≠ 2). No Rust file on this branch differs from `origin/main`, and the same probe failed the same way on `main`'s own head `f97f012` ([run 52936578930](https://github.com/Phat1911/Tributary/actions/runs/52936578930)) after passing at `a785b75`: a pre-existing intermittent in the M16 audit suite, left to its owner (rule 6 — nothing was weakened or edited here). The verdict of this handoff head is stated in the DONE report.

**Site restoration (workflow step 13).** Only this session's own `target/wt-playground` is deleted at close — with its `node_modules`, `.next`, `out`, the gateway's debug build tree and the two scratch files under its `target/` — plus the Playwright `test-results`; the throwaway stacks on 8099/3000 were stopped. Measured bytes reclaimed are in the DONE report. The founder's checkout, the concurrent video session, and the protected 8111/8112 stacks were never touched.

**Fast jump.** `apps/dashboard/app/org/playground/page.tsx` · `apps/dashboard/lib/playground.ts` · `apps/dashboard/components/ui/textarea.tsx` · `apps/dashboard/components/app-shell.tsx` (sidebar) · `apps/dashboard/next.config.ts` (proxy rewrite) · `apps/dashboard/e2e/pg1-playground.spec.ts` · `scripts/e2e_j6.py` (spec list) · `.github/workflows/ci.yml` (branch in the push trigger, job name) · `README.md` · `PLAN.md`.

### 2026-12-31 — Session M10-B1: the backend door and the gateway's gate (doctrine-suite step 14, Session B)

**Status.** M10 is **built, not yet audited** on `m10/fix-1-b1`; SPEC stays unticked and Session C remains scheduled after Demo Day. The seven sentences and `DIRECTOR.md` were never edited.

**A — chain door.** `crates/control/src/chain/http.rs` implements reader + signer over reqwest with a five-second fail-closed timeout, loopback-only URL validation and a redacted bearer token; `build_full_app` wires `CHAIN_DOOR_URL`/`CHAIN_DOOR_TOKEN`, while `build_full_app_with_chain` accepts the doctrine double.
`services/chain-door/PROTOCOL.md` fixes B1b's four-route wire format and confirmation semantics; no Solana dependency or type enters control/gateway and an unset URL makes root-pool requests 402 `this gateway has no chain door`.

**B — control plane.** `crates/control/src/wallet.rs` plus migration `0026` adds expiring server-side challenges, proof-checked unique wallet binding, the balance/top-up/withdraw routes, own-wallet-only prepay intents and fresh-balance assisted refunds.
The shared balance function reads the confirmed record on every call (a zero-second cache, within the two-second maximum), sums usage by `renter_wallet`, and returns the true signed `on_chain − spent` figure, including negative values; chain/DB failures never become zero.

**C — gateway gate and attribution.** `chat.rs` prices `quota::estimate_tokens` through the existing root price function and refuses estimates above spendable before quota or depositor reservations, supplier calls and usage rows; org pools stay untouched (rule 10).
The admitted wallet rides into buffered and streamed usage writes and both admin/member usage JSON; an in-flight rebinding cannot change that row's payment source.

**D — money and legacy rig.** Every amount stays integer micro-USDC; on devnet one micro-USDC is one USDC base unit at the peg, with the spend guard's 0.5% accepted drift for this MVP.
With the founder's explicit authorization after the no-chain regression conflict, legacy test setup alone binds and funds wallets through public routes using a shared confirmation-aware double; no test name or existing assertion changed and production retains the no-chain refusal.

**Verification.** M10 doctrine: **7 passed / 0 failed on SQLite**, then **7 passed / 0 failed with SQLite AND Postgres enabled**; direct Postgres evidence: migration 26 once, five non-null wallet usage rows and eight bound users. M16 CI: **55 passed / 0 failed with both engines**. Local M16 evidence: 54/55 on the full SQLite run, 53 green plus the upstream-silence sentence isolated green on both engines, and the large buffered-recount sentence still exceeds its existing 3 s local polling budget; a diagnostic longer observation completed every insert, but no diagnostic timing change is claimed as green. CI's complete workspace, both clippy gates, SDK contract and all six jobs are green at implementation head `3dc72c8`; local `cargo clippy --workspace --all-targets -- -D warnings` and the geoip clippy gate are also green, and all four official Python/JavaScript × OpenAI/Gemini SDK legs pass locally. The disposable real HTTP sidecar smoke (challenge → top-up → confirmed balance → withdraw) is green.

**Dependencies and comments.** No new or changed dependency and no manifest/lockfile edit; reqwest, serde, sqlx, tokio and zeroize were already control dependencies. Three added `//` lines against 1,038 added Rust lines; README is 873 lines with 16 `## ` headings.

**Attack first (Session C leads).** A-160's direct-door refund before a root; concurrent requests and withdrawals before usage/refund confirmation; challenge replay/expiry, duplicate binding and rebinding during flight; malformed/timeout sidecar answers and proof verification; large estimates, negative balances and stale reservation/accounting races.

**Push, CI and site restoration.** Implementation/fix head `3dc72c8165446ec8a5f8532ad228ac17cc7c8243` is pushed to `origin/m10/fix-1-b1`; [run 52959799944](https://github.com/Phat1911/Tributary/actions/runs/52959799944) is green on all six jobs, including the complete workspace, both clippy gates, M10 7/7 and M16 55/55 on both engines, and the standing pins. This PLAN/README-only close-out is pushed on the same branch and its final run is named in the DONE report. Cleanup reclaimed **6,270,733,220 bytes** of generated target artifacts; the disposable Postgres container and SDK node link are removed, the protected 8111/8112 stacks were untouched, and this docs commit leaves the worktree clean. The session worktree itself is removed after the final CI verdict.

### 2026-12-31 — Session M10-A1: the buyer's door, written as sentences first (doctrine-suite step 14, Session A; model glm-5.4)

**Scope.** `m10/suite-1` from `origin/main` `eff5e56`, on the founder's decision of 31 December (M10 before R2 and R1, reversing D52's order for one reason: a buyer's journey on screen before Demo Day). The suite first: seven sentences, each RED for its stated reason; no product behaviour changed. The MVP shape is the director's row of 31 December: Sessions A and B now, C deferred with its conditions.

**The chain door, as the A/B contract.** `crates/control/src/chain.rs`: a `ChainReader` (`prepaid_record(renter)` → the confirmed `[prepaid, renter]` record, or none) and a `ChainSigner` (`sign_prepay(PrepayIntent { renter, renter_key, amount })`, `send_refund(RefundIntent { renter, destination, amount })`, `verify_wallet_signature`), carried together as `ChainDoor`. No Solana type crosses it; the implementation (ops crate, in-process client, JSON-RPC) is Session B's after the director's design note. `crates/gateway/src/lib.rs` gains `build_full_app_with_chain(db, config, door)`, a pass-through stub: the app is built exactly as `build_full_app` and the door is unused, so every sentence is RED at a route or at a served request, never at setup.

**The double.** `ChainDouble` in the suite answers as the program does for the sentences' cases and nothing else; every rule names the program test that pins it (the header of `m10_doctrine.rs`): ZeroAmount, WrongSourceOwner, the backend gate, the record credited to the `renter` ARG whoever paid (A-043, reproduced on purpose: the door, not the program, binds the two), PrepaidInsufficient, WrongDestinationOwner, the assisted refund sent on the backend's signature alone, a record born only on confirmation. Roots, pauses, bonds and the direct refund door are not modelled.

**M10 / Session A1: the public surface the sentences need**

| Route | Request | Response |
|---|---|---|
| GET /api/v1/me/wallet/challenge | session | 200 `{"message"}`: the text the wallet signs to bind |
| PUT /api/v1/me/wallet | `{"wallet": base58 pubkey, "signature": that wallet's signature over the challenge}` | 200 `{"wallet"}`; 400 when the signature is not that wallet's |
| GET /api/v1/me/balance | session | 200 `{"wallet": string\|null, "on_chain_micros", "spent_micros", "spendable_micros"}`; `on_chain` is the chain reader's record for the bound wallet, `spendable = on_chain − spent` |
| POST /api/v1/me/wallet/topups | `{"amount_micros" > 0, "paying_wallet"?: base58}` | 201 `{"transaction", "signature"}`: the backend's co-signature over `prepay_renter(renter = renter_key = the bound wallet, amount)`; 403 when the paying key would not be the renter's bound wallet (another key named, or none bound) |
| POST /api/v1/me/wallet/withdraw | `{"destination"?: base58}` | 200 `{"signature", "amount_micros"}`: the assisted `refund_renter(renter = destination = the bound wallet, amount = spendable)`, sent by the backend; 403 when `destination` is any other address |
| POST /v1/chat/completions | the contract unchanged | a root-pool key whose spendable is below the request's estimate is refused 402 `{"error": {"code": "insufficient_balance", "message": …}}` with a message naming the top-up and the wallet, before any reservation or supplier call; an org-pool key never needs a wallet (rule 10) |
| GET /api/v1/me/usage, GET /api/v1/usage | the contract unchanged | a row paid from a prepaid balance carries `"renter_wallet"`: the wallet whose on-chain record paid it |

The renter's account and key are provisioned by the org admin through today's routes (`POST /api/v1/members`, `POST /api/v1/pools/{id}/keys`); a member self-issue route is not part of M10. The product never takes a transaction signature from the renter: the balance is read from the chain for the bound wallet (sentence 6).

**The seven sentences, RED on main `eff5e56`.** 1 — a root-pool key with no record is served 200 and reaches the supplier; expected 402 with a message naming the top-up and the wallet, nothing reserved, nothing captured; rule 10 pinned green inside it (an org-pool key never needs a wallet). 2 — the challenge is 404: no door co-signs a prepay; the sentence asserts the signed intent's `renter == renter_key == the bound wallet`, lands it as that renter's record on the double, and that any other named key, and a renter with no wallet, is refused 403 with nothing signed (A-043). 3 — the same 404: no balance is read from the chain; the sentence walks co-signature → 0, broadcast → 0, confirmation → exactly the record (10, then 13 USDC; never the 15 a signed-but-unsent top-up would make). 4 — the same 404: no spendable figure, no `renter_wallet` on rows; the sentence bills two requests at 1,200 (8 tokens × 150), and refuses a request whose reserve estimate exceeds the balance before any capture or reservation. 5 — the same 404: no withdrawal through the product; another address is refused at the door (nothing asked of the key), one assisted refund of what is left goes to the renter's wallet, and after confirmation the record holds exactly what was consumed. 6 — the same 404: no ownership proof; the victim's transaction signature and a made-up signature are refused 400 as bindings, and the forger gains nothing. 7 — the journey stops at its first chain step (the challenge's 404); sign-in and key creation pass on today's routes; no row is seeded.

**Verification.** Baseline on `eff5e56` (this 4-core VM, SQLite only; CI adds Postgres): fmt clean, clippy (control + gateway, all targets) clean, every binary green, m9c pins 10 red / 2 green. Two load flakes seen once each, green on every re-run: the ledger property walk (`crates/ledger/tests/properties.rs:134`, a non-"insufficient" refusal under full-workspace load) and M16 sentence 37 (its 3 s usage-row wait behind a spawned gateway, `m16_doctrine.rs:537`; green alone in 30 s); both before this work's test existed. After the suite: `m10_doctrine` 0 passed / 7 failed, each at its stated assertion; M16 55 green at two test threads (sentence 37 starves at four on this machine, before and after this work alike); `cargo clippy -p tributary-control -p tributary-gateway --all-targets -- -D warnings` clean. Comment budget: 60 comment lines against 1,330 code lines (one per 22); one leading line per test. No dependency added (`sha2` was already a gateway dev-dependency).

**Push and CI.** Suite head **`5c6a10c9d5b6254b350e4b595cedd1b2a3b76f73`** is pushed to `origin/m10/suite-1` (a new branch, not merged; `main` untouched at `eff5e56`); the branch is on the workflow's push list and `--test m10_doctrine` on the gateway binaries step. [Run 52932045834](https://github.com/Phat1911/Tributary/actions/runs/52932045834) is **EXPECTED RED only in the Rust job's gateway-binaries step**: `m10_doctrine` **0 passed / 7 failed** with the local reasons (sentence 1: 200 where 402 is due; sentences 2 to 7: the wallet challenge's 404), every other binary green — `m16_doctrine` **55 passed** — and fmt, clippy, the workspace-minus-gateway step, the m9c pins and the five other jobs green.

**Site restoration (workflow step 13).** Only this session's `target/wt-m10a1` (its 13 GB build tree, the 72 KB of evidence and the checkout) is removed at close; the branch stays on origin. Nothing was created outside the repo; the founder's checkout, the `target/deck-edit` worktree and the 8111/8112 stacks were never touched. Bytes in the DONE report.

**Fast jump.** `crates/gateway/tests/m10_doctrine.rs` · `crates/control/src/chain.rs` · `crates/control/src/lib.rs` · `crates/gateway/src/lib.rs` · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-28 — Session M16-A8d: the last two pins of the round (follow-up, same branch)

**Scope.** Base is current `origin/main` after the C9 merge. Exactly sentence 52 and new sentence 56 changed in the doctrine suite, plus this record and the restored explicit CI branch trigger. No product code, C8/C9 proof, dependency or `DIRECTOR.md` changed; the concurrent D4e session's files were never touched.

**Sentence 52.** The usage-only loop now drives 0, 1, 2 and 3 leading marks through identical assertions: no billed row or a free-failure row, no supplier flag, no usage chunk leaked, no request-limit use, no burn and no leases. Its comment adds A-151's "every number of leading marks". Today's evidence is exactly C9's: only two and three marks fail, each with cost 600, `supplier_prompt_undercount`, usage leaked and a 429 on the next request. The one-mark, unmarked, BOM-alone and marked-at-EOF controls stay GREEN.

**Sentence 56.** C9 L6 is copied with its assertions unchanged: forty one-word frames, a client that reads nothing for 600 ms while the 32-slot channel fills and the thirty-third send blocks, then a disconnect. The row carries 32 gateway and billed completions, cost `(4 + 32) * 150 = 5,400` micros; position is 5,400/0 and both lease tables are empty. It is GREEN by design and pins C9's a1/a2 feed-before-send mutants.

**Verification.** The full eight-thread doctrine run is **54 passed / 1 failed** in 148.36 s, with only sentence 52. Sentence 49 again passed **20/20** beside that run. `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean. No dependency changed and no external test network was used.

**Push and CI.** Doctrine/CI head **`3641e5e80a53d8d1f1cc30fc71683d4a4fe61c0a`** is pushed to `origin/m16/suite-7`, not merged; the branch is explicitly restored to the workflow's push list. [Run 52228953698](https://github.com/Phat1911/Tributary/actions/runs/52228953698) is **EXPECTED RED only in the Rust gateway-test step**: **54 passed / 1 failed** on SQLite AND Postgres, exactly sentence 52's two/three-mark legs; sentence 56 and C8/C9's other proofs are green. Fmt, both Clippy legs, the non-gateway workspace and all other gateway binaries are green; Supply chain, dashboard, E2E, SDK contract and M15 ops CLIs are green; M9 standing pins are skipped after the intended doctrine failure. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the DONE report.

**Site restoration (workflow step 13).** Only this session's new `target/wt-a8d`, its build tree and evidence are deleted at close, with measured reclaimed bytes in the DONE report. The founder's checkout and the concurrent D4e session's worktree were not touched; the protected 8111/8112 stacks were untouched.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentence 52 and new sentence 56) · `.github/workflows/ci.yml` (restored explicit branch) · `PLAN.md` (this entry).

### 2026-12-28 — Session M16-D4e: the last fix of round seven (doctrine-suite step 14, Session B)

**Scope and changes.** Cut from `origin/main` `03da407`; product is `235b339`, and CI's push trigger explicitly names `m16/fix-4e`. A-151 (`sse.rs`): loop over every leading BOM before data-line parsing. C9 observation 1 / R27 (`chat.rs`): only when the client closed and no usage was read, remove `supplier_prompt_undercount`; read-and-under-declared usage stays flagged. A-153 (`quota.rs`, `deploy/README.md`): the refusal and formula now name the larger of two limits and the forwarded character estimate. A-152 (`README.md`): one accepted crash-window sentence was added. No doctrine sentence, dependency or `DIRECTOR.md` changed.

**Dispositions and verification.** AUDIT marks A-151/A-153 fixed and records A-152 accepted on 28 December, A-158(e) accepted as unpinnable without a crash hook, and A-154 accepted under R34/A-047. Only A-151's proof receives an ignore and its leading "fixed in D4e" comment. A8d never appeared on origin; the fallback was pushed instead of verifying against a newer fixture. CI proves doctrine 54/54 on SQLite AND Postgres, C8 4 green / 2 ignored, older audits 7 green / 16 ignored, 1 green / 14 ignored, and 5 green / 12 ignored. C9 is 6 green / 1 red / 1 ignored because L5 asserts the old no-usage flag. The L5 probe currently asserts the old no-usage flag and is a named compatibility check, not a test this session may edit.

**Fast jump.** `crates/gateway/src/{sse,chat,quota}.rs` · `crates/gateway/tests/m16_audit_5.rs` · `deploy/README.md` · `README.md` · `AUDIT.md` · `PLAN.md` · `.github/workflows/ci.yml`.

### 2026-12-27 — Session M16-C9: re-audit of round seven (doctrine-suite mode, AGENTS.md workflow step 14, Session C)

**Persona:** payment-systems engineer and Rust async-concurrency auditor. **Branch:** `m16/audit-5` cut from `origin/main` `536fd7e` (the round merged at `94b2920`); not merged. No product code, no existing test and no `DIRECTOR.md` was edited: the six mutants ran in the session's own worktree (`target/wt-c9`) and every product file was restored byte for byte (`git status` holds only the four deliverables). Proof file: `crates/gateway/tests/m16_audit_5.rs` — 8 tests (2 PoCs for A-151/A-152, 2 clean probes for L5/L6, 4 measured observations for L2, L3 and L7), 8/8 green on SQLite + Postgres. Comment budget: 14 comment lines against 1,359 code lines (one leading line per test plus six leg labels; the code is mostly the copied rig). No new dependency.

- **The leads, resolved:**
  - **L1 → clean (A-153).** A workspace grep finds three code readers of the two limit fields, all through `quota::completion_limit` (`quota.rs:96`, `chat.rs:1200` → `recount/lib.rs:783`); the dashboard and the ops CLIs read neither. The mirror is R-b's own consequence: `max_tokens 10` with `max_completion_tokens 500` reserves 1,006 tokens for a 10-token answer and lifts the hidden-reasoning bound to 500 − visible (A-119's clause, now by ruling); a member gains nothing beyond one large field. Two text drifts: the reserve-deny message (`quota.rs:441-445`) and `deploy/README.md:583`.
  - **L2 → not confirmed, measured, accepted (A-154).** The reservation (forwarded characters / 4 + the cap) under-reserves a registered model by its tokenizer's ratio: with the shipped Qwen tokenizer 0.94 on a prose-heavy schema, 1.20 on a terse schema, 1.61 on code and 2.30 on a pasted JSON log; end to end the word tokenizer admits a 201-token request against a 150-token window and clips it to a 20,000-micro contribution (the depositor serves 30,150, is paid 20,000). A-047's named under-estimate; R34's clip is the accepted bound.
  - **L3 → A-151 (low); the rest measured (A-155).** Two byte-order marks before a usage-only stream are a billed 200 (600 micros, `supplier_prompt_undercount`, the usage chunk leaked, the request limit consumed) — D4d strips one mark per line, the second hides the data line, `usage_only` stays false and the mark flag bills; one mark is the free failure, three bill like two. Measured and encoded or supplier-only: a mark before the content counts 0 (sentence 35's R28), a mark at a mid-stream frame boundary counts everything after it 0, a UTF-16 mark before a usage-only stream is a free 502, and a usage chunk ahead of the content makes the answer free (no known supplier frames so).
  - **L4 → the named window clean (A-156); the adjacent window is A-152 (low).** A crash between the release and the failure row leaves no money, no lease and only a missing zero-cost row. A crash between the usage insert and the settle leaves a row the member is billed for and a lease the sweep releases without reading it: the depositor is paid 0 for a 75,600-micro row and `/settle` distributes nothing — the state a crash leaves, constructed in the PoC.
  - **L5 → clean (A-157).** An under-declaring supplier (100 or 50 against 500) bills 500 on a read-to-end stream and on an abandonment; a usage chunk after `[DONE]` is read at EOF; a split multi-byte character before a disconnect is neither delivered nor billed; the settle pays the sum. Observations: an abandonment (or a usage that lands after the client closed on `[DONE]`) stores `supplier_prompt_tokens 0` and flags the honest supplier `supplier_prompt_undercount` — no money, a wrong public flag on every user-initiated stop.
  - **L6 → A-158 (low): three of six mutants survive.** b (`usage_only` without the `saw_choice` guard) is killed by 12 sentences; c (the smaller limit) by 28, 26, 55 and the A-020 unit; d (message-only estimate) by 54 and 40. a1 and a2 (feeding `delivered` before the send) survive because no sentence reaches a failed send with a forwardable frame — C9's full-channel pin kills them (32 enqueued frames billed on the product, 33 under a1); e (the release-after-insert order) differs only under a crash.
  - **L7 → clean (A-159).** Sentence 11 reserves 7 and admits the second request at 14 + 7 ≤ 21 where the supplier's count would deny it; sentence 43 estimates 101 against a 100-token character prompt. Both leading comments still cite the withdrawn R-a (a Session A cleanup).
- **Attempted-clean list (with the covering sentence or ruling):** the larger-limit rule's three readers and the effective count (28, 55; R-b); the reservation against the tokenizer, measured (54; R34, A-047); a mark before the content, mid-stream, UTF-16, usage before any choice (35, 38, 42; R28); the release-before-failure-row crash window (52; R25, R35); under-declaring on every close shape, usage after `[DONE]`, a split character before a disconnect (47, 51); the two moved fixtures (11, 43). **By reading:** a UTF-16 mark before a usage-only stream is a free 502; `tx.closed()` against a pending frame gives the same row in either order (48); consecutive deltas concatenate as a client reassembles them (22).
- **Test counts.** SQLite + Postgres 16 (throwaway `m16c9-pg` on 127.0.0.1:5433): `m16_doctrine` 54/54 before any probe (324 s); `m16_audit_5` 8/8 (108 s; 20 usage rows on the Postgres side prove the half ran). Mutants: 6 built on SQLite against `m16_doctrine`, 3 killed by the suite, 3 survived, 2 of the 3 killed by the C9 pin. `cargo fmt --all --check` and `clippy --all-targets -D warnings` clean.
- **Push state / CI:** `m16/audit-5` added to `.github/workflows/ci.yml` (`branches: [main, m16/suite-7, m16/fix-4d, m16/audit-5]`) and `m16_audit_5` appended to the gateway test step. Pushed head `28b5c8d` (code `5cdaf20`): CI **GREEN on all six jobs** — [run 52120788998](https://github.com/Phat1911/Tributary/actions/runs/52120788998); the gateway step's log shows `Running tests/m16_audit_5.rs … 8 passed; 0 failed` (42.67 s) on the CI Postgres service. `main` itself is untouched (`origin/main` stays `536fd7e`); the branch is not merged and its findings route back through the user. The docs head that records this line has its own verdict in the session report.
- **Disk hygiene (step 13):** built only in the session worktree with the repo's own toolchain directories (`target/cargo-home`, `target/solana-4.1.2` of the main checkout, used read-only); no target directory under `scripts/`. Removed at close: `target/wt-c9/target` with the worktree, and the throwaway `m16c9-pg` Postgres 16 container with its anonymous volume; the byte counts are in the session report. The founder's stack on 8111, the demo stack on 8112 and their volumes were never touched; the main checkout was never entered.

### 2026-12-27 — Session M16-D4d: three compatible stream/counting fixes and two doctrine blockers (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-4d` was cut in the required isolated worktree from verified `origin/m16/suite-7` `5401fc12d3344779d548225f77dda34bb7a5808c`. Product implementation is `8ee7b4f`; A-144 retires at `8191857`, A-145 at `2540a0c`. No doctrine sentence, assertion, dependency or `DIRECTOR.md` changed. C8's only edits are the two prescribed ignore lines and their leading "fixed in D4d" comment lines.

**Sentence mechanisms.** 51 (A-144): remove the client-close supplier-completion override; the delivered-prefix meter and all normal reconciliation remain, so every stream bills the gateway count. 52 (A-145): strip BOM only for parsing while forwarding its original bytes, retain sentence 35's unread BOM content, recognize usage-only streams even under a mark, and release unmetered failures before exposing their 502 row. 54 (R-b): estimate with `character_count_forwarded_prompt`, including tools/functions/response_schema without changing the content-only tokenizer floor. 55 and 36's zero leg: NOT implemented. Sentence 26 expects `max_tokens: 0` to return 200 and sentence 28 expects the smaller limit; the new zero/larger rulings require the opposite. Selective behavior keyed on those fixtures would be a rule breach, so they remain doctrine questions.

**Retired proofs and findings.** A-144→51 and A-145→52 first failed at their old assertions; A-146's mutant-reader stays green. AUDIT marks both findings fixed M16-D4d at `8ee7b4f`. No new finding or PoC was added.

**Verification.** Focused 51/52/54 and preservation targets 35/42/43/47 pass on SQLite AND Postgres. The complete eight-thread and single-thread suites are both **52 green / 2 red**, with sentence 49 stable and only 36 and 55 red. Audits are **7 green / 16 ignored**, **1 green / 14 ignored**, **5 green / 12 ignored**, and C8 **4 green / 2 ignored**; A-146's mutant-reader and every clean probe are green. The product budget is **2 added comment lines against 40 added product-code lines**. No dependency changed. CI branch trigger is explicit; `53ba86d`'s verdict is [52044678582](https://github.com/Phat1911/Tributary/actions/runs/52044678582): exactly 36 and 55 red, all other gates green except the intentionally skipped standing-pin step.

**Fast jump.** `crates/gateway/src/{chat,sse,quota}.rs` · `crates/gateway/tests/m16_audit_4.rs` · `.github/workflows/ci.yml` · `README.md` · `AUDIT.md` · `PLAN.md`.

**Continuation (founder rulings of 27 December).** R-a is withdrawn: zero remains accepted, with no zero-refusal code added. R-b is implemented in `quota::completion_limit`, the single resolver used by reservation and effective counts, which now returns the larger of `max_tokens` and `max_completion_tokens`. A8c `ecfa013` is merged at `0c8d753`; its real sentence 28 and 55 assertions pass on both engines. Doctrine is 54/54 single-thread and 53/54 in two eight-thread runs, with only sentence 26's known slow-pin timeout. **Separate workspace blocker:** the uneditable source unit test `quota::tests::a020_estimate_uses_declared_cap_and_default_fallback` still expects the old smaller rule (`7` versus `999` ⇒ 8); the ruled implementation correctly returns 1000, so that assertion fails and cannot be edited under Session B's rule.

### 2026-12-27 — Session M16-A8c: the two rulings of 27 December (follow-up, same branch)

**Scope.** Base `5401fc12d3344779d548225f77dda34bb7a5808c`. Exactly sentences 28, 36 and 55 changed; sentences 11, 43 and 49 and every other test stayed untouched. No product code, audit proof, dependency or `DIRECTOR.md` changed. The concurrent D4d session's worktree and files were never touched.

**The edits.** Sentence 36 removes A8b's zero-refusal block, restores zero to the accepted legs and cites the 27 December withdrawal of R-a; it is GREEN. Sentence 55 drops both zero legs and their request-limit check, renames the test `two_limits_reserve_the_larger`, and keeps both larger-cap orders at 1,006 tokens / 150,900 micros with release afterwards. Sentence 28 changes its name and conflicting leg from smaller to larger: trusted reasoning 8→20, billed completion 10→22 and over-limit true→false. Every other reasoning/null/zero/bound clause stays intact.

**Verification.** Sentence 28 is RED at trusted 8 / billed 10 instead of 20 / 22; sentence 55 is RED at 106 / 15,900 instead of 1,006 / 150,900 in both orders. Sentence 49 again passed **20/20** beside the eight-thread suite. The first full run was 48/6 after sentence 26's known timeout under that load; its rerun was exactly **49 passed / 5 failed** in 141.63 s, with only 28, 51, 52, 54 and 55. C8 remains **6/6 GREEN**. `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean.

**Push and CI.** Doctrine head **`ecfa0131728ab4af40b0ee3f216abb2427504c6a`** is pushed to `origin/m16/suite-7`, not merged; the existing explicit push trigger is reused. [Run 52071184969](https://github.com/Phat1911/Tributary/actions/runs/52071184969) is **EXPECTED RED only in the Rust gateway-test step**: **49 passed / 5 failed** on SQLite AND Postgres, exactly sentences 28, 51, 52, 54 and 55; sentence 49 is green and C8 remains 6/6 green. Fmt, both Clippy legs, the non-gateway workspace and all other gateway binaries are green; Supply chain, dashboard, E2E, SDK contract and M15 ops CLIs are green; M9 standing pins are skipped after the intended doctrine failure. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the DONE report.

**Site restoration (workflow step 13).** Only this session's recreated worktree, build tree and evidence are deleted at close, with the measured reclaimed bytes in the DONE report. The founder's checkout and the concurrent D4d session's files were not touched; protected 8111/8112 stacks were untouched.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 28, 36 and 55 only) · `PLAN.md` (this entry).

### 2026-12-26 — Session M16-A8b: the three older fixtures and sentence 49's deterministic interleaving (follow-up, same branch)

**Scope.** Exactly the three authorized edits plus this record changed; no product code, audit proof, dependency or `DIRECTOR.md` changed. The founder's option to proceed with sentence 36 RED was explicitly selected because this branch still accepts zero and has no zero-refusal fix branch.

**The three edits, with old and new numbers.** Sentence 36 moves zero from accepted to refused for both fields: 400 naming the field, no upstream call, no reservation and no request-limit use; every other leg is unchanged, and today's evidence is 200/429 instead, so it remains RED. Sentence 11 changes only the convenient completion fixture 0→1 and the day cap 20→21 (actual 14 + estimate 7 still admits request two); billed totals stay 4,200 burn, 4,200 distributable, 336 fee and unchanged claims. Sentence 43 changes the single-character fixture 0→1; its billed row remains 100 prompt / 0 completion and only the reserve cap rises by one token.

**Sentence 49's race, removed without an assertion change.** The three answers now use `RawAnswer::gated_sse`, so no content is forwarded and no renewal can run before the explicit heartbeat/cutoff sweep. Equal, over and under assertions and reservation checks run first; the `Notify` then releases the whole answer, after which the existing row, served-cost-once, no-double-subtraction, lease-release and payout assertions run unchanged. No sleeps were added. The sentence passed **20/20** consecutive isolated runs while the complete doctrine suite ran beside it at eight threads. That full run was **49 passed / 5 failed** in 135.56 s: sentence 36 joined 51, 52, 54 and 55 as expected RED; sentence 49 was green. C8 remains **6/6 GREEN**. `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean.

**Push and CI.** Doctrine head **`00345af54f8591295bac9add1b14cfc8c6cbe5ab`** is pushed to `origin/m16/suite-7`, not merged; the existing explicit branch trigger is reused. [Run 51937860407](https://github.com/Phat1911/Tributary/actions/runs/51937860407) is **EXPECTED RED only in the Rust gateway-test step**: **49 passed / 5 failed** on SQLite AND Postgres, exactly sentences 36, 51, 52, 54 and 55; sentence 49 is green on both engines and C8 remains 6/6 green. Fmt, both Clippy legs, the non-gateway workspace and all other gateway binaries are green; Supply chain, dashboard, E2E, SDK contract and M15 ops CLIs are green; M9 standing pins are skipped after the intended doctrine failure. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the DONE report.

**Site restoration (workflow step 13).** The recreated isolated worktree, build tree and evidence will be removed at close, with the measured reclaimed bytes in the DONE report. The shared cached toolchain was only linked; the founder's other checkout, untracked work and the protected 8111/8112 stacks were not touched.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 11, 36, 43 and 49 only) · `PLAN.md` (this entry).

### 2026-12-23 — Session M16-A8: the fix-round pins and four rulings as sentences (doctrine-suite step 14, Session A)

**Scope and branch.** `m16/suite-7` was cut from `origin/main` `6df6e714d0d7073586e56c67c61348d5195c3ccd` (current head, carrying C8) into isolated worktree `target/wt-a8`. Only `crates/gateway/tests/m16_doctrine.rs`, this PLAN and CI's push trigger change. No product source, audit proof, migration, fixture, dependency or `DIRECTOR.md` changed. Sentence 47's honest leg is the sole existing-test edit authorized by the founder: 510/77,100 becomes 500/75,600, with the other three legs unchanged. Its usage now arrives 150 ms after content and the disconnect follows after 500 ms, so it stays GREEN while sentence 51 retains the coalesced override case RED; no assertion or shape was removed from the suite.

**Baseline.** The first doctrine run was 48 passed / 1 failed at sentence 26's documented slow-pin timeout (`new usage event did not land`); its exact retry passed in 33.01 s, establishing all 49 functions green. C8's six unchanged proofs passed in 55.91 s before the edits. No baseline failure was skipped or weakened.

**Sentences and RED evidence.** 51 (ruling 1/A-144/M02/M13): close after `[DONE]` and coalesced abandonment expect 500/75,600 but bill 510/77,100; split-frame abandonment and read-to-end are GREEN controls, while total burned/payout is 305,400 rather than 302,400. 52 (ruling 2/A-145): marked usage-only streams leak usage, bill 600, carry `supplier_prompt_undercount` and consume the one-request limit; unmarked streams and both BOM-alone controls stay as ruled. 53 (A-147/A-148/M04/M05) is GREEN by design: at equal, over and under cutoffs the swept lease is not renewed back, its 60,000 settle leaves 70,000 live reserved, neighbours finish at 100,000/0, and a 950,000 settle clips to exactly 1,000,000. 54 (ruling 4/R-b/A-134): `tools`, `functions` and `response_schema` each return 200 and reach upstream instead of refusing 429 before it; the schema-free control is admitted and settles 750. 55 (rulings 3/R-a and 4/R-b): zero returns 200 then 429 instead of two field-naming 400s and consumes the limit; both dual-limit orders reserve 106 tokens/15,900 micros instead of 1,006/150,900.

**Full verification.** The expanded suite is **50 passed / 4 failed** in 547.31 s: exactly 51, 52, 54 and 55 fail; sentence 47 and 53 are green. `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean. **6 added test-comment lines** (five new sentences plus sentence 47's ruling line) against **712 added test-file lines**. No dependency changed; no chain call or external test network was used. C8 remains 6/6 green after the edits; A-146's source-text probe reads only sentences 47–49 and does not invalidate the new 51/53 pins.

**Accepted limitation and doctrine note.** M03 (the tail's failed send no longer marking `client_closed`) is **unpinnable from outside the metering task**; the founder's acceptance is recorded, so no artificial task-internal hook was added. Ruling 3's zero refusal also conflicts with older zero-accepted assertions (including sentences 11, 36 and 43); those tests were deliberately left untouched under the kickoff's one-existing-test rule and need founder/director routing before the fix round makes both doctrines green.

**Push and CI.** Suite/CI head **`403f82a9df892b30b6838ea69ba94e2a4aa2f668`** is pushed to `origin/m16/suite-7`, not merged; the branch is explicitly on the workflow's `branches:` push list. [Run 51255155539](https://github.com/Phat1911/Tributary/actions/runs/51255155539) is **EXPECTED RED only in the Rust gateway-test step**: doctrine reports **50 passed / 4 failed** on SQLite AND Postgres, exactly 51, 52, 54 and 55, with 47 and 53 green. C8 remains 6/6 green; fmt, both Clippy legs, the non-gateway workspace and all other gateway binaries are green. Supply chain, dashboard, E2E, SDK contract and M15 ops CLIs are green; M9 standing pins are skipped after the intended doctrine failure. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the DONE report.

**Site restoration (workflow step 13).** The isolated build tree and worktree will be removed at close; the shared cached toolchain was only linked, not copied. Superseded logs and their measured reclaimed bytes, the retained evidence size and any remaining residue are recorded in the DONE report. The protected 8111/8112 stacks and pre-existing caches were not touched.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 47 and 51 to 55 plus the free-failure/concat rig) · `.github/workflows/ci.yml` (explicit expected-red branch) · `PLAN.md` (this entry).

### 2026-12-22 — Session M16-C8: re-audit of money on a stream (doctrine-suite mode, AGENTS.md workflow step 14, Session C)

**Persona:** payment-systems engineer and Rust async-concurrency auditor. **Branch:** `m16/audit-4` cut from `origin/main` `1e795ea` (the M16 line merged at `c0efc76`); not merged. No product code, no existing test and no `DIRECTOR.md` was edited: the eight mutants ran in the session's own worktree (`target/wt-c8`) and every product file was restored byte for byte (`git status` holds only the four deliverables). Proof file: `crates/gateway/tests/m16_audit_4.rs` — 6 tests (3 PoCs for A-144..A-146, 2 clean probes for A-147/A-148, 1 measured observation for A-149/A-150), 6/6 green on SQLite + Postgres. Comment budget: 6 comment lines against 1,213 code lines (one leading line per test). No new dependency.

- **The leads, resolved:**
  - **L1 + L2 → A-144 (med).** `streaming_response` meters a client-closed stream with `delivered`, fed only after a successful forward, and the `// 47` override bills the supplier's declared completion (gateway ≤ declared ≤ gateway + 2%) whenever `delivered` saw the usage. Four legs of the same 500 words (usage 4/510, both engines): read to end **500 / 75,600 micros**; client close after `[DONE]` **510 / 77,100**; abandonment with the usage coalesced into the content frame (sentence 47's rig shape) **510 / 77,100**; abandonment with the usage in its own frame (every real supplier) **500 / 75,600**. A supplier declaring gateway + 2% is paid it on every stream whose client closes after `[DONE]` before the upstream EOF is seen (the OpenAI SDKs do exactly that): 12,150 micros per 4,096-token answer, $0.30 per 100,000-token answer, $300 per 1,000-answer burst, charged to the buyer's quota and paid by the escrow, never corrected afterwards; the mirror is an honest depositor underpaid by up to 2% on every real abandonment. **Doctrine question for the founder:** R31/D51 say the gateway's count is billed, sentence 47's honest leg says 510 — under either ruling one pair of legs is wrong today.
  - **L3 → clean (A-147).** After the sweep deletes a lease, the renew is a 0-row UPDATE that re-creates nothing and the settle adds the burn once without subtracting the reservation again — at the equal, over and under cutoffs, function-level with five renews interleaved, and end to end during a 200,000-word recount (the sweep landed mid-count in 2 of 3 legs on each engine; row, position and `/settle` carried 30,000,600 micros once).
  - **L4 → clean (A-148).** A swept lease (estimate 100,000) between two live leases (50,000, 20,000) under a 1,000,000 contribution: the sweep leaves `reserved` at 70,000, the swept settle lands `(60,000, 70,000)`, the neighbours settle to `(100,000, 0)`, and a 950,000 settle past the contribution clips `burned` to exactly 1,000,000 — never above; the only clipping of a concurrent request is R34's accepted one.
  - **L5 → not confirmed, measured, accepted (A-149).** 10,000 words after an error event all reach the client; the row bills the 2-token prefix (900 micros, 502, no flags); the unbilled 10,000 tokens are 1,500,000 micros at the slice rate, borne by the depositor whose supplier generated them. Sentence 50 asserts the suffix is delivered and uncounted; no member can trigger it.
  - **L6 → not confirmed, measured, accepted (A-150).** With `limit_requests = 1` and a supplier that errors after 100 words, three consecutive requests are served and billed (15,600 micros each) and a fourth clean request is served; only the second clean request is refused. Unbounded in N; each request still reserves, bills and settles its prefix and a token limit still counts it — the exposure is the request limit alone.
  - **L7 → A-145 (low), two controls clean.** A byte-order mark ahead of a usage-only stream is a billed 200: the mark glues onto the first `data:` line, the usage is never read (and the injected usage chunk leaks to the client), the prompt is billed (600 micros), the honest supplier is flagged `supplier_prompt_undercount`, and the request limit is consumed — where R27 and sentence 38 say a no-choices answer is a failure that burns nothing. Without the mark the stream writes no row; a mark alone on a disconnect is free; a mark alone at EOF bills the prompt (never-free).
  - **L8 → A-146 (med): five of eight mutants survive sentences 47–50.**
    | Mutant | Mutation | Sentences 47–50 | Killed by |
    |---|---|---|---|
    | M01 | the `// 47` override removed | 47 FAILS | sentence 47 |
    | M02 | `let meter = meter;` (received, not delivered, on a disconnect) | 4 pass | **SURVIVED the suite**; C8 A-144 leg D |
    | M03 | the tail send's failure no longer marks `client_closed` | 4 pass | **SURVIVED** (not pinnable from outside the task) |
    | M04 | a swept settle also subtracts the estimate | 4 pass | **SURVIVED the suite**; C8 clean probe |
    | M05 | the renew upserts (re-creates a swept lease) | 4 pass | **SURVIVED the suite**; C8 clean probe |
    | M06 | `record_request` also on a failed stream | 50 FAILS | sentence 50 |
    | M09 | a swept settle returns without the burn | 49 FAILS | sentence 49 |
    | M13 | the `// 47` override also on completed streams | 4 pass | **SURVIVED the suite**; C8 A-144 leg A |
- **Attempted-clean list (with the covering sentence):** renew after the sweep re-creates nothing and the swept settle adds the burn once at three cutoffs (49); burned is clipped to the contribution and never above, and a swept settle leaves live neighbours' reservations intact (39, 49); a usage-only stream without a mark is free on a disconnect and 502 at EOF, and a mark alone on a disconnect is free (38); the error suffix and the failed stream's request limit are accepted as ruled (50). **By reading:** a disconnect with nothing delivered releases both reservations without a row (30); an upstream abort or idle timeout after content settles at the gateway's count (30, 47); `tx.closed()` against a pending frame gives the same row in either order (48); the prompt count is identical in all four A-144 legs (17). **Observations, not findings:** a disconnect is billed for content already enqueued in the 32-slot channel; a first-event SSE error writes no usage row (R20's zero-cost row holds only on the buffered path); a row lands before its quota lease is released; sentence 49's rig flaked once in five runs (its artificial heartbeat aging raced a genuine gateway renew). **Not attempted:** a real SIGKILL mid-recount; a real TCP client; Postgres under concurrent guard drops; a usage chunk split mid-event.
- **Test counts.** SQLite: sentences 47–50 4/4 before any probe; `m16_audit_4` 6/6. Postgres 16 (throwaway `m16c8-pg` on 127.0.0.1:5433): `m16_audit_4` 6/6 (the same six test functions loop both engines; the test database holds the C8 rows that prove the half ran). Mutants: 8 built on SQLite, 3 killed by the suite, 5 survived, 4 of the 5 killed by the C8 PoCs.
- **Push state / CI:** `m16/audit-4` added to `.github/workflows/ci.yml` (`branches: [main, m16/audit-4]`; the list had been reset to main only at `5b28888`) and `m16_audit_4` appended to the gateway test step. Pushed code head `8284f18`: CI **GREEN on all six jobs** — [run 51075044250](https://github.com/Phat1911/Tributary/actions/runs/51075044250); the gateway step's log shows `Running tests/m16_audit_4.rs … running 6 tests`, all green on the CI Postgres service. `main` itself is untouched (`origin/main` stays `1e795ea`); the branch is not merged and its findings route back through the user. The docs head's verdict is in the session report.
- **Disk hygiene (step 13):** built only in the session worktree with the repo's own toolchain directories; no target directory under `scripts/`. Removed at close: `target/wt-c8/target` (3,391,640,524 bytes of build output, including the mutant scratch `target/c8`) with the worktree itself, and the throwaway `m16c8-pg` Postgres 16 container with its anonymous volume. The pre-existing `postgres:16` image stays. The founder's stack on 8111, the demo stack on 8112 and their volumes were never touched; the main checkout was never entered.

### 2026-12-22 — Session M16-D4c: four sentences about money on a stream (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-4c` was cut from `origin/m16/suite-6` `674aadc`; product implementation is `402ed2a`, and `b60a4e2` adds the explicit CI push trigger. No test, assertion, audit proof, dependency, SPEC file or `DIRECTOR.md` changed. No migration was needed: the lease-missing settle and heartbeat updates use the existing portable sqlx queries on SQLite and Postgres.

**What changed, by sentence.** 47: a disconnect after content writes and settles the delivered prefix, including absent/null/zero/honest usage and split events; zero delivered content still releases without a row. 48: close-at-last-byte and upstream EOF share the same row and settlement, with no duplicate finalize. 49: buffered and streaming recounts renew before and during a `spawn_blocking` count; settle with an already-expired lease adds clipped served cost without subtracting reserved twice. 50: the meter stops ingesting at the first error while forwarding continues; the row is 502 with empty flags and prefix-only cost, and neither it nor a first-event error consumes a request limit.

**Finalization design, five lines.**
1. Ordinary upstream EOF finalizes the upstream meter after its tail send.
2. Client close or a failed content/tail send finalizes a second meter fed only successfully forwarded byte groups.
3. A close with zero delivered content releases both reservations and writes no row.
4. Delivered content is recounted with lease renewal, then one usage row lands; midstream errors use status 502 and empty flags.
5. Metered prefixes settle once; un-metered non-disconnect failures release, and failed streams never call `record_request`.

**Verification.** All four baseline failures became focused dual-DB passes. Full doctrine is **49 passed / 0 failed**, covering all 50 sentences and legs on SQLite AND Postgres. Audits are **7 green / 16 ignored**, **1 green / 14 ignored**, and **5 green / 12 ignored**; every clean probe is green and no ignore changed. Gateway units are 21/21. Code-head CI [51041829878](https://github.com/Phat1911/Tributary/actions/runs/51041829878) is green on all six jobs, including the whole workspace, fmt, both Clippy `-D warnings` legs and standing pins. Final docs-head CI is reported in DONE.

**Comments, dependencies and site.** 1 added comment line against 121 added product-code lines; no dependency changed. Evidence stays under `target/m16-d4c`; the isolated Postgres container/volume is removed at close. No Docker image build, chain call or external network test was attempted. Final branch head, CI verdict and reclaimed bytes are stated in the DONE report.

**Fast jump.** `crates/gateway/src/{chat,sse,depositor_mode}.rs` · `.github/workflows/ci.yml` · `README.md` · `PLAN.md`.

### 2026-12-20 — Fee at 4% (D53)

**Scope and branch.** `fee/4-percent` was cut from `origin/main` `13f6ace` in a throwaway worktree (`target/wt-fee4`, removed at close); the main checkout was not touched. The founder's decision of 2026-12-20 is SPEC D53: "I agree to decrease it to <=4%; the revenue is not important with us in this period." Rule 8's band floor drops from 500 to 400 bps and the target and every default become 4% (400 bps). No dependency, lockfile, migration, `DIRECTOR.md`, `STRATEGY.md` or `landing/` file changed.

**Why the ceiling stays at 10%.** Lowering the ceiling would mean rewriting the amounts in the frozen doctrine suites that are being modified on the unmerged M16 branches, so it stays at 1000 bps as a guardrail until those branches land and the suites can be rewritten. Every other suite passes `fee_bps: 800` explicitly or draws from 500..=1000 (a subset of the new band), so none needed a number changed and none was edited.

**What changed.** `settle_pool` checks `400..=1000` and refuses with "4-10% band (400..=1000)" (`crates/gateway/src/m9_api.rs`; the comment cites rule 8 / D53). The dashboard's `FEE_BPS = 400` (`apps/dashboard/app/org/settlement/page.tsx`; the band figure in `lib/api.ts` follows). AGENTS.md rule 8 reads "4–10% band (target 4%, D53)". SPEC carries D53 after D52, with the Fees and Pricing lines updated. README's four present-tense fee statements (lines 49, 209, 714, 715) say 4% / 4–10%; its line count (811) and `## ` section count (14) are unchanged, and the walkthrough, screenshot caption and devnet record keep their 8% figures as records of past runs. One test edit, authorized by D53: the m9c clean probe A-054a's expected boundary in `crates/gateway/tests/m9c_audit_poc.rs` — out-of-band edges 399 and 1001, accepted 400 and 1000, one comment line citing D53; nothing else in that file and no other test changed. `fee/4-percent` is on CI's push trigger for its verdict (workflow step 8); drop it when the branch merges. Comment budget: 0 added comment lines in Rust/TS (9 changed comment lines carry the new figure or the D53 citation) against 5 changed code lines; `ci.yml` adds its usual 2-line branch note.

**Verification.** All on SQLite and Postgres (a throwaway `postgres:16` container, removed at close) with the repo's own toolchain directories: `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` and the geoip-feature clippy clean; `cargo test -p tributary-gateway --test m9c_audit_poc clean_fee_band_edges` green; the gateway suite as CI runs it green — lib + bins and the twelve integration binaries **137 passed / 0 failed / 30 ignored** (m16_doctrine 36/36) — and the m9c standing pins hold: exactly the 2 clean probes green (A-054a among them) and the 10 exploit pins red. Dashboard: `tsc --noEmit` and `eslint .` clean (the main checkout's `node_modules`, whose lockfile is byte-identical, was copied in; no registry access). No dashboard test, snapshot or E2E script asserts the fee number, so none changed.

**Push state / CI.** `fee/4-percent` pushed to `origin`, not merged (the merge is the director's); `main` is untouched at `13f6ace`. The pushed head's SHA and its CI verdict are in the session report (workflow step 8).

**Fast jump.** `crates/gateway/src/m9_api.rs` · `crates/gateway/tests/m9c_audit_poc.rs` · `apps/dashboard/app/org/settlement/page.tsx` · `apps/dashboard/lib/api.ts` · `AGENTS.md` · `SPEC.md` · `README.md` · `PLAN.md` · `.github/workflows/ci.yml`.
### 2026-12-17 — Session M16-A7: four sentences about money on a stream (doctrine-suite step 14, Session A)

**Scope and branch.** `m16/suite-6` was cut from `origin/m16/fix-4b` `e41be7b33f9848a823fc93ae1341c165f8b71d34`. Suite commit `271050d` appends sentences 47 to 50 and extends only the test rig; SPEC commit `0052a8d` cites founder rulings R25, R27, R33 to R35 in its message; `d15f68e` adds this branch to CI's push trigger. No product source, migration, fixture, dependency, existing test/assertion or `DIRECTOR.md` changed.

**The sentences and their legs.** 47 forwards 500 words before each of four disconnects on one reconnected key: usage absent (also an event split midway across a 75 ms stall/resume), null, zero, and honest usage. The first three require the gateway's 500; the honest supplier's 510 is inside tolerance and stands. Each leg independently requires its row, 75,600 or 77,100 micro-USD cost, exactly that incremental bucket burn, zero remaining reserved tokens/micros and no lease; total payout is 303,900. 48 compares a read-to-end control with the same three-word answer whose client closes at `[DONE]`, requiring identical 1,050-cost rows and 2,100 burned/paid. 49 serves two-word, 900-cost answers and sweeps at heartbeat equal to, one millisecond over, and one millisecond under the explicit cutoff; the first two must still burn/pay after their leases disappear, while the live control settles normally. 50 checks an error first, between two delivered two-word fragments with honest usage, and as the final event without usage: the latter two require a 502 row with no flags, prompt 4, gateway/billed completion 2, cost/burn/payout 900 and no suffix billing; every failed request leaves a one-request limit reusable, and the first stays free.

**How the interleavings are deterministic.** In 48 the mock sends content, honest usage and `[DONE]`, then holds EOF on a `Notify`. `read_until` returns with the response body alive as soon as `[DONE]` arrives; dropping it makes `tx.closed()` the only ready select branch before EOF can be polled. No coin flip or repetition is involved. In 49 EOF is likewise held after `[DONE]`; the test writes the two heartbeat columns to an explicit cutoff and invokes the same public quota/capacity expiry functions used by `sweep_expired_reservations`, checks the sweep boundary, and only then releases EOF for recount and settlement. No global environment change or wall-clock expiry race is used.

**RED on the starting branch and GREEN controls.** The unmodified baseline is **45 passed / 0 failed**. The final suite is **45 passed / 4 failed**, exactly sentences 47 to 50 (`target/m16-a7/red-suite-final.log`, 369.29 s). 47 has no row, count, cost or incremental burn in all four variants and pays 0 rather than 303,900. 48's control is green, but the close loses the second row and pays 1,050 rather than 2,100. 49's equal/just-over rows cost 900 but burned and payout are 0; the just-under sweep, reservation, settle and payout legs are green. 50's first-event error, failed status, empty flags, lease release and request-limit controls are green; middle/last cost, burn and payout are 0, and the middle row counts all four rather than only the two pre-error words. Sentences 30, 38, 39 and 42 all stay green, including abandoned-before-content and error-before-content.

**Boundary checklist as applied.** 47: absent/null/zero/honest usage, 500 forwarded words, repeated disconnects and reconnects, an event cut midway, a stall/resume, reservation release and no lease; sentence 38 retains disconnect before content. 48: disconnect after all content, the final-byte close, a normal-read control, zero reservation and payout equality. 49: expiry equal/just under/just over the cutoff, a served row, a real sweep before settlement, and no remaining reservation; sentence 30 retains runtime shutdown/restart. 50: error first/middle/last, content absent/present, usage present/absent, failed status and flags, no request-limit use, the unbilled suffix and sentence 42's free pre-content error.

**Checks, comments and dependencies.** `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean. Each new test has exactly one leading RED-reason comment: **4 added test-comment lines against 705 added test-file lines**; one CI comment identifies the branch. No dependency changed, no chain call or external test network was used, and all upstreams are loopback mocks. Local evidence is SQLite; the explicitly triggered CI run supplies Postgres and the rest of the workspace.

**Push and CI.** Suite/SPEC/CI head **`d15f68e8f615821c5e4b54512223841aefbd7d08`** is pushed to `origin/m16/suite-6`, not merged; the branch was explicitly added to the workflow's `branches:` list. CI [run 50057802270](https://github.com/Phat1911/Tributary/actions/runs/50057802270) is **EXPECTED RED only in the Rust gateway-test step**: `m16_doctrine` reports **45 passed / 4 failed** on SQLite AND Postgres, exactly sentences 47 to 50 with each database's failures visible. Every other gateway binary, fmt, both Clippy legs and the non-gateway workspace tests are green; the M9 standing-pins step is skipped after the intended doctrine failure. Dashboard, E2E, SDK contract, M15 ops CLIs and Supply chain are green. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the DONE report.

**Site restoration (workflow step 13).** Deleted the superseded probe, compile and diff logs for **79,659 measured bytes reclaimed**. Temporary databases and loopback listeners are dropped by the tests; no container, volume, scratch worktree, new toolchain or outside-repo artifact was created. Small final baseline/RED/Clippy/CI evidence remains under `target/m16-a7/`; pre-existing caches and the protected 8111/8112 stacks were left alone. The DONE report states the final retained size and any remaining residue.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 47 to 50 and the held-EOF/read-through/expiry rig) · `SPEC.md` §14 M16 · `.github/workflows/ci.yml` (explicit expected-red branch) · `PLAN.md` (this entry).

### 2026-12-16 — Session M16-D4b: the verifier's start, the estimate, the forwarded count, n, and the old rows (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-4b` was cut from `origin/m16/fix-4a` `3a014e8`; product implementation is `637f6cf`, and `586273e` adds the explicit CI push trigger. No doctrine assertion, existing ignore, dependency, SPEC file, stream/lease behavior or `DIRECTOR.md` changed.

**What changed, by sentence.** 41 (A-135): opening a registry with zero models fails with its path in the error; image derivation verifies before writing a same-directory temporary file and renaming it, so refusal leaves no output. 43 (A-134): `estimate_tokens` reuses `character_count_prompt`, making string, text-part and single-character-script prompts share R24's count before the completion cap. 44 (A-138): tokenizer and character forwarded counts include `functions` and top-level `response_schema`; `file` parts receive the 4,096-token media allowance, while `tools` and schema-bearing `response_format` stay unchanged. 45 (A-139): one read of `n` treats absent/null/1/1.0 as one answer through the shared whole-number `choice_index`; larger integers, strings and booleans stay untrusted. 46 (A-140): migration 0025 restores only gateway-counted, zero-declaration rows frozen at the gateway completion despite a supplier count within the old tolerance; common SQL and the recount helper used by control reads apply the same historical presence rule, with no cost rewrite.

**Migration and portability.** `0025_restore_zero_reasoning_billing.sql` is one portable `UPDATE` using `CASE`, `COALESCE` and `ABS`, with no engine-specific functions or placeholders. It requires the old billed value to equal the nonnegative gateway count, declared reasoning to be zero, trusted reasoning to be absent/zero and the supplier total to be within two percent; `cost_micros` is never assigned. The SQLite real `0019 -> latest` and `0023 -> latest` legs and fresh Postgres migrations pass.

**Retired proofs, one commit each.** A-134→43 `51eff87`; A-135→41 `eda1c11`; A-138→44 `cfb1771`; A-139→45 `35925a0`; A-140→46 `bf7cc46`. Each failed unignored at its former exploit assertion; all seven D4a ignores, including A-141, are untouched, and assertions remain byte-identical.

**Verification.** The five baseline failures became five focused dual-DB passes. Full doctrine is **45 passed / 0 failed**, covering all 46 numbered sentences and their legs on SQLite AND Postgres. C7 is **5 green / 12 ignored** with every clean probe green. Older audit files are **7 green / 16 ignored** and **1 green / 14 ignored**. Code-head CI [49798389022](https://github.com/Phat1911/Tributary/actions/runs/49798389022) is green on all six jobs, including the whole workspace, fmt and both Clippy legs. The remaining sequential local gateway-unit/workspace/Clippy logs are retained as corroboration. Docker image construction is not attempted on this memory-constrained host; the doctrine's offline Dockerfile/derive/startup legs pass without an image build.

**Comments, dependencies and site.** 1 added comment line against 71 added product-code lines; no dependency changed. Evidence stays under `target/m16-d4b`; only the isolated Postgres container/volume is removed at close. Final branch head, CI verdict and reclaimed bytes are stated in the DONE report.

**Fast jump.** `crates/recount/src/lib.rs` · `crates/gateway/src/{chat,quota}.rs` · `crates/common/src/db.rs` · `migrations/0025_restore_zero_reasoning_billing.sql` · `crates/gateway/tests/m16_audit_3.rs` (five ignores only) · `.github/workflows/ci.yml` · `README.md` · `AUDIT.md` · `PLAN.md`.

### 2026-12-15 — Session M16-D4a: the reservations, the streams and the failures (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-4a` was cut from `origin/m16/suite-5` `70caa74`; `3a5c0aa` merges `origin/main` and keeps its ecdsa 0.17.1 lock entry. Product fixes are `fa10c75` and `00dc030`; `a5903ac` adds this branch to CI's push trigger. No doctrine test or assertion, dependency, SPEC file or `DIRECTOR.md` changed.

**What changed, by sentence.** 38 (A-142): the response body carries no reservation guard; the metering task releases on sender closure and settles a completed stream before it ends, with drop cleanup retaining ownership across cancellation. 39 (A-143/M04): reserve changes only `reserved_micros` under `burned + reserved + estimate <= contributed`; settle adds metered cost to burned and clips only at contribution, release leaves burned untouched, and both settle reads use burned minus settled. 40 (A-136/A-137): both lease tables persist `last_renewed_at`; forwarded chunks renew on the first chunk and at most once per second thereafter, startup and the five-second sweep release only expired leases with an atomic stale-row delete, and a fresh same-name peer survives. The expiry is `TRIBUTARY_RESERVATION_EXPIRY_MS`, default 150000. 42 (A-132/A-133): CRLF is one terminator even across chunks, a trailing CR waits, usage-only clean/aborted streams and SSE error objects are failures with zero cost/flags/burn/request use; pre-header failures answer 502 and later failures write non-2xx rows. Sentence 35's explicit BOM passthrough remains intact.

**Migration and portability.** `0024_reservation_liveness.sql` adds BIGINT heartbeat columns and indexes using only `ALTER TABLE` and `CREATE INDEX`, shared by SQLite and Postgres. Renewal, conditional expiry deletion, two-purse updates and settlement reads use the existing portable sqlx adapter; no engine-specific SQL was added.

**Retired proofs, one commit each.** A-132→42 `3e06659`; A-133→42 `7dac6a1`; A-136→40 `ce4d1c9`; A-137→40 `720023e`; A-142→38 `97b9436`; A-143→39 `cf043ac`; A-141→46 (pins) `dcf2d29`. Before retirement the six behavioral proofs failed at their old exploit assertions; A-141 still passed unignored because it reads suite text rather than behavior. Every assertion stayed byte-identical.

**Verification and reserved reds.** All four targets pass on SQLite AND Postgres; focused reruns also restore sentences 30 and 35 after the first full run exposed those regressions. That local run was 38 green / 7 red before the focused fixes; final CI at `673368f` proves the resulting suite is **40 green / 5 red**, reserved for D4b: 41, 43, 44, 45 and 46's migration leg. Sentence 46's zero-declaration completion, summary, member-cap and later-migration assertions stay red; its stored-cost checks and M04/M08/M09/M10 pins have no failures. C7 is 10 green / 7 ignored, including all three clean probes. fmt and both Clippy `-D warnings` legs are clean. Final full-suite CI is [run 49555684989](https://github.com/Phat1911/Tributary/actions/runs/49555684989): non-gateway workspace tests, fmt and both Clippy legs pass; every other gateway binary passes, and only the five reserved doctrine tests fail. Dashboard, E2E, SDK contract, ops CLIs and Supply chain are green; M9's standing-pin step is skipped after the expected doctrine failure.

**Comments, dependencies and site.** 3 added comment lines against 290 added product-code lines; no dependency changed. Rebuilding the stale embedded-migration crate reclaimed 89,000,000 bytes. Evidence stays under `target/m16-d4a`; the isolated Postgres container and debug snapshots are removed at close. Final pushed head, CI verdict and exact cleanup total are stated in the DONE report.

**Fast jump.** `crates/gateway/src/{chat,db,depositor_mode,m9_api,main,quota,sse}.rs` · `migrations/0024_reservation_liveness.sql` · `crates/gateway/tests/m16_audit_3.rs` (ignore attributes only) · `.github/workflows/ci.yml` · `README.md` · `AUDIT.md` · `PLAN.md`.

### 2026-12-14 — Session M16-D3c: the extractor and the verifier (doctrine-suite step 14, Session B)

### 2026-12-14 — M16 Session C7: RE-AUDIT AFTER THREE FIX ROUNDS (doctrine-suite mode, AGENTS.md workflow step 14, Session C)

**Persona:** payment-fraud specialist, systems accountant, Rust auditor. **Branch:** `m16/audit-3` cut from `origin/main` `8bb47af`; not merged. No product code, no existing test and no `DIRECTOR.md` was edited. Proof file: `crates/gateway/tests/m16_audit_3.rs` (every `poc_*` passes while its flaw reproduces; 17/17 green on SQLite + Postgres). Comment budget: 17 comment lines / 1,904 code lines (one leading line per test; no essays). No new dependency.

- **Task B — the retired proofs (`--ignored`):** 30/30 fail on the fixed code (0 regressions):
  | File | Retired PoCs | Failed (fixed) | Passed |
  |---|---|---|---|
  | `crates/gateway/tests/m16_audit.rs` | 16 (A-097..A-113) | 16 | 0 |
  | `crates/gateway/tests/m16_audit_2.rs` | 14 (A-115..A-128) | 14 | 0 |
- **Task A — re-attack (findings by severity):**
  - **High:** A-142 `CleanupStream::drop` steals the reservation guard after `drop(tx)` on every normal completed stream — the usage row carries the cost, the position stays at zero and `/settle` pays the depositor 0; A-143 `burned_micros` carries live reservations under the `contributed_micros` clamp, so a concurrent release permanently erases metered burn (75,600 billed, 61,600 paid).
  - **Med:** A-132 CRLF multi-line SSE events count zero tokens (the A-121 fix split `\r\n` into two lines); A-133 a usage-then-abort stream and a 200 SSE error object are billed and consume `limit_requests`; A-134 R24's cap uses a string-only, bytes/4 estimate (parts prompt 2 tokens, CJK 75%); A-135 an empty registry starts silently and every model is served on the supplier's word; A-136 a restart under a shared instance name releases a LIVE peer's leases and its served request is never paid; A-137 a dead boot under an ephemeral instance id never releases its leases (capacity pinned for good); A-138 the forwarded count omits legacy `functions`, `response_schema` and `file` parts (honest supplier cut to 68 and flagged); A-141 four suite mutants survive.
  - **Low:** A-139 `n: null` / `n: 1.0` disables reasoning trust; A-140 migration 0023 rewrites a legacy zero-declaration row under the new rule.
- **Task C — the suite, recursively (12 mutants of sentences 17–37 against `m16_doctrine`, SQLite, sentence 30's 121 s leg skipped — 8 killed, 4 survived):**
  | Mutant | Mutation | Result | Caught by |
  |---|---|---|---|
  | M01 | `prompt_ceiling` uses content-only `gateway_prompt` | KILLED | Sentences 26, 27, 29 |
  | M02 | `is_single_character_script` returns `false` | KILLED | Sentence 29 |
  | M03 | `release_bucket` skips `DELETE FROM quota_reservation_leases` | KILLED | Sentences 11, 26 |
  | M04 | `settle_pool` omits `- p.reserved_micros` | **SURVIVED** | none (A-141) |
  | M05 | `validate_completion_limits` removed before reserve | KILLED | Sentences 26, 28, 36 |
  | M06 | `trust_declared_reasoning` ignores `tokenizer.reasoning()` | KILLED | Sentences 26, 28 |
  | M07 | Migration `0023` uses `prompt_tokens` instead of `gateway_prompt_tokens` | KILLED | Sentence 31 |
  | M08 | `derive_image_registry` skips `verify_all()` | **SURVIVED** | none (A-141) |
  | M09 | `replace_lone_surrogate_escapes` rewrites valid pairs to `\ufffd` | **SURVIVED** | none (A-141) |
  | M10 | `buffered_response` writes 200 instead of 502 on `valid_answer == false` | **SURVIVED** | none (A-141) |
  | M11 | `reconcile_usage` skips `supplier_model_mismatch` | KILLED | Sentence 34 |
  | M12 | `CompletionExtractor::ingest` never sets `answer_uncounted = true` | KILLED | Sentence 35 |
- **Task D — the whole journey (`journey_c7_buyer_end_to_end_lying_registered_honest_unregistered_and_stalled_stream`):** lying supplier on a registered model (prompt cut 1e9 → 68, flagged overcount + completion mismatch), honest supplier on an unregistered model (8/9, unflagged), a stalled stream released on disconnect; the row, the 30-day summary (87 tokens / 2 requests), the member cap (87), `/settle` (13,050 micros, fee 1,044) and the root's `settle_runs` record all agree — green on both databases.
- **Task E — attempted-clean:** distinct-instance restarts spare live leases; double-release is idempotent; a settle during a live stream pays nothing; surrogate pairs, uppercase escapes, escaped quotes, truncated escapes; 200 `{}`, 201, 204 (written as 502), 429 with `Retry-After`; non-string text parts, empty-transcript audio, array tool arguments; limits on aliases, exactly one billion; pre-0018 rows upgrade to `supplier`/11/7; symlinked assets re-verified on fresh load; a missing installed registry refuses to start; never-free bills positive tokens on 0/0. **Not attempted / by reading:** a real SIGKILL (A-137 emulates the dead boot by never finishing its stream), Postgres dead-runtime pool connections (observed once as a transient settle 500 under concurrent guard drops; not reproducible on demand — left as an observation), the 119-second stall-resume (the idle timer is per chunk; a keep-alive every <120 s holds a stream open indefinitely by ruling).
- **Disk hygiene:** 8.3 GB reclaimed during the session (7.2 GB `target/debug/incremental`, 1.1 GB this session's test binaries); 23 GB of older sessions' test binaries remain in `target/debug/deps` (not touched; a `cargo clean` between sessions would clear it); the throwaway `m16c7-pg` Postgres container and `target/m16c7_*.log` are removed at close.
- **Push state / CI:** `m16/audit-3` added to `.github/workflows/ci.yml` push trigger and `m16_audit_3` appended to the gateway test step. Pushed code head `fb3f4f1`: CI **GREEN** across all 6 jobs — [run 49287376313](https://github.com/Phat1911/Tributary/actions/runs/49287376313). Final docs-head CI is in the session report.

**Scope and branch.** `m16/fix-3c` was cut from `origin/m16/fix-3b` `ec9f4840100061df2b321cc3682770c119b02183`. `3e3d2e7` applies only T3/T4/T5 under R22/R24; `69a6fb5` implements sentences 33/35; `4864b6e` generates the production image registry; `91c1dc8` adds the branch to CI's push trigger. No dependency, lockfile, migration, repository-layout line or `DIRECTOR.md` changed. The only test edits are the authorized corrections and two ignore attributes.

**Sentence 33 (A-122).** `tributary-gateway verify-tokenizers <registry>` opens the runtime registry and prepares every model, rejecting missing/corrupt assets while accepting valid TOML forms. `--derive-image <output>` filters `fixture = true` entries, writes `# GENERATED FROM tokenizers.toml`, and verifies the production entries against source-relative assets. `fixture = true` marks the four test entries in `crates/recount/tokenizers.toml`; the former hand-written image registry is replaced by runtime-generated output. The shell wrapper execs that subcommand. Docker copies the source registry and pinned assets, derives the installed registry, verifies it, and exports `TRIBUTARY_TOKENIZER_REGISTRY`; no image-build tokenizer download exists.

**Sentence 35 (A-121).** The shared extractor serializes object arguments, reads string and nested `text.value` parts of any type, counts `reasoning` beside `reasoning_content`, ignores empty streamed names, and flags audio without a transcript as `answer_uncounted`. SSE accepts CRLF/LF/bare CR and whole-number float choice indices. Lone surrogate escapes become U+FFFD before JSON parsing, while valid pairs within one string survive; a leading BOM, `text/plain`, and pairs split across events are not repaired or guessed. Buffered and streamed billing uses only the readable text.

**Corrections and retirements.** T3 changes sentence 17's third supplier answer to 60. T4 names the character fallback and fixes sentence 19 at nine tokens. T5 renames the zero-usage pin to `a_zero_usage_report_is_never_free`, computes prompt/answer character counts, requires positive cost and `supplier_usage_missing`, and drives the bucket to a 429 within 2,000 attempts. A-121→35 `76d9b6c`; A-122→33 `202f18c`. Each proof failed unignored on both databases before its ignore-only retirement. A-130/A-131 are fixed by `3e3d2e7`.

**Verification and limits.** Sentences 33/35 and the corrected 17/19/T5 pins pass on SQLite and Postgres. `m16_audit_2` is **1 green / 0 red / 14 ignored**; `m16_audit` is **7 green / 0 red / 16 ignored**, with the clean probe green. A first full doctrine run was 35/36 when the Docker compatibility fixture made the missing-asset path exist; `4864b6e` removed it and the generated production registry restored sentences 9/21/33. The final complete doctrine run is **36/36 green on SQLite and Postgres**, including all 37 sentences and their legs. Implementation CI [49241914898](https://github.com/Phat1911/Tributary/actions/runs/49241914898) at `4864b6e` is **GREEN on all six jobs**: doctrine 36/36, M9-D 8/8, Audit 2 1/0/14, older audit 7/0/16, and M9 standing pins 2 clean green / 10 exploit red. The optional network-disabled Docker build was stopped after 15 minutes while processing the 9.6 GiB `scripts/` build context; it produced no image and did not reach a recipe step. Final docs-head CI evidence is stated in the session report. Comment budget: **5 added comment lines / 254 added non-comment code lines**, including the required generated-registry header. No dependency changed.

**Fast jump.** `crates/recount/src/lib.rs` · `crates/recount/tokenizers.toml` · `crates/recount/tokenizers.image.toml` · `crates/gateway/src/{chat,sse,main}.rs` · `deploy/{Dockerfile,verify-tokenizer-assets.sh}` · `crates/gateway/tests/{m16_doctrine,m9d_fix_pins,m16_audit_2}.rs` · `README.md` · `AUDIT.md` · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-14 — Session M16-D3b: counts, ceiling, fallback, history and aliases (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-3b` was cut from `origin/m16/fix-3a` `d28b61c4d1e85dabfc168cddc3c96e51b8d1d756`. `ab859af` applies only T1/T2 under R17/R22; `2c003b1` applies only the authorized R23 clean-probe leg. Product implementation is `9a591e2`, with lint/shutdown fixes `6370c31`/`6df1c39`; `95b6f89` adds this branch to CI's push trigger. No dependency, lockfile or `DIRECTOR.md` changed. The only test edits are the two authorized doctrine lines, the four-line clean-probe replacement and four new ignore attributes.

**What changed, by sentence.** 27 (A-115): `forwarded_prompt_tokens` counts message content and names, compact tools and schema-carrying response formats; the content-only `gateway_prompt_tokens` floor is unchanged, and the supplier prompt is capped at forwarded + 64 + 4,096 per image/audio part with `supplier_prompt_overcount`. 29 (A-118): the same text plus completions use four characters/token rounded up and one token per single-character-script character; absent/zero/invalid usage uses bounded nonnegative character counts, `count_source=estimate`, `tokenizer_id=none`, and missing/invalid flags, while valid supplier usage remains `supplier`. 31 (A-123): migration 0023 backfills null billed counts under the historical gateway/supplier rules with negative reasoning clamped and cost untouched; the public list and both shared SQL constants use the same rule. 34 (A-125): canonical ids and declared aliases resolve case-insensitively, requested spelling stays on the row, and foreign supplier models are flagged without rejecting declared aliases.

**Migrations and portability.** 0022 adds nullable `forwarded_prompt_tokens`. 0023 updates only null `billed_prompt_tokens`/`billed_completion_tokens`: gateway rows keep the gateway prompt and old completion-tolerance rule, other rows keep supplier counts, every result clamps at zero, and `cost_micros` is never assigned. Both use only `ALTER TABLE`, `UPDATE`, `CASE`, `COALESCE`, `ABS` and BIGINT arithmetic shared by SQLite and Postgres—no engine-specific scalar `MAX`, date function or placeholder form. The real SQLite `0019 → latest` leg and every target's Postgres leg pass.

**Small items and retirements.** Instance ids default to hostname + bind with `TRIBUTARY_INSTANCE_ID` still authoritative; shutdown drains for at most 120 + 30 seconds and leaves the remainder for next-start recovery. A-115→27 `29cf366`; A-118→29 `926881b`; A-123→31 `df52c35`; A-125→34 `7e86364`. Every proof first failed unignored on both databases at its former exploit assertion. A-129 is fixed by the authorized probe correction `2c003b1`.

**Verification and frozen limits.** Targets 27, 29, 31 and 34 pass on SQLite AND Postgres. Full SQLite doctrine is **32 green / 4 red**: sentences 33 and 35 by design, sentence 17 because T2 expects 60 while its unchanged upstream says 1,200 and R22 computes a 103 ceiling (A-130), and sentence 19 because it still requires the reserve-estimate bill that R24 forbids (A-131). All other earlier sentences, including 26 and 28/30/32/36/37, pass locally. Audit 2 is **3 green / 0 red / 12 ignored**, with the corrected clean probe green on both databases. The non-gateway workspace suite is green on both databases. M9-D's `a_zero_usage_report_burns_the_reserve_estimate` is the other R24 conflict (7 green / 1 red in that binary), also recorded in A-131. Comment budget is **4 added comment lines / 392 added non-comment code lines**; no dependency changed. Migration rebuilds reclaimed **101.1 MiB**. Implementation CI [49209171105](https://github.com/Phat1911/Tributary/actions/runs/49209171105) has exactly these five test failures after green fmt/clippy legs; the other five jobs are green. Final gateway, docs-head CI and cleanup results are stated in the session report.

**Fast jump.** `crates/recount/src/lib.rs` · `crates/gateway/src/{chat,db,main,quota}.rs` · `crates/control/src/db.rs` · `crates/common/src/db.rs` · `migrations/0022_forwarded_prompt_tokens.sql` · `migrations/0023_freeze_legacy_billed_counts.sql` · `crates/gateway/tests/{m16_doctrine,m16_audit_2}.rs` · `README.md` · `AUDIT.md` · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-13 — Session M16-D3a: reservations, streams, shutdown and limits (doctrine-suite step 14, Session B)

**Scope and branch.** `m16/fix-3a` was cut from `origin/m16/suite-4` `2573ee84422f1850fb1b5962d0834654506940bb`. Product fixes are `81ad21a` (28/36), `4aeba47` (30/32) and `b165431` (cross-driver cleanup); the M9 setup is `fd24ee2`. No doctrine test, assertion, dependency, lockfile or `DIRECTOR.md` changed. The only test-file changes are the authorized M9 setup and eight ignore attributes. The branch was added explicitly to CI's push trigger at `4199705`; README's two required sentences are at `113bd4d`.

**What changed, by sentence.** 28 (A-119/A-126/A-127/A-128): registry `reasoning` and `aliases` parse; declarations require a reasoning model and one answer, zero means none, limits are independently read with null ignored and the smaller winning, invalid shapes fail 400 pre-reserve, and billed completion is capped by visible plus the nonnegative bound. 30 (A-117): the stream watches `tx.closed()` and a 120-second idle deadline; response-body ownership releases on disconnect, empty unmetered streams write no row, per-instance/per-boot leases reclaim restart residue, and shutdown drains leases before the pool closes. 32 (A-120): HTTP errors, 2xx error/empty-choice bodies and pre-token transport aborts bill zero with no flags or request-limit use; clean unreadable streams retain their old passthrough/row behavior. 36 (A-116/A-119/A-126/A-128): limit estimation and reconciliation use saturating/nonnegative arithmetic and declarations outside 0..1,000,000,000 are invalid evidence. Sentence 37's four pins stay green; the M9 attribution journey now uses 64 requests with every original accounting assertion unchanged.

**Migration 0021 and portability.** `depositor_bucket_positions.reserved_micros` separates in-flight estimates from metered burn; both settle paths subtract it before distributing. `quota_reservation_leases` and `depositor_reservation_leases` carry instance and boot owners. Reserve/update/insert and delete-lease/adjust are portable sqlx transactions over TEXT/BIGINT only, with CASE clamps and no engine-specific SQL. Lease deletion is the idempotency gate, so duplicate cleanup cannot subtract a newer reservation. `TRIBUTARY_INSTANCE_ID` scopes independent gateways; bind is the fallback, with a fresh boot id per engine.

**Retired proofs, one commit each.** A-116→36 `3527b78`; A-117→30 `cd6cb47` plus final range `ed08b8a`; A-119→28 `157b1b6`; A-120→32 `02dece4`; A-124→37 `0e16de3`; A-126→36 `c153c43`; A-127→28 `4fec090`; A-128→36 `ef870e2`. Every proof first failed unignored at the fixed flaw; after removing exactly the eight ignore lines, the audit file is byte-identical to `2573ee8`. AUDIT marks the findings fixed and A-129 records the remaining frozen clean-probe contradiction.

**Verification.** Target sentences 28, 30, 32 and 36 pass on SQLite AND Postgres; sentence 37 and the earlier reasoning pins stay green. Full SQLite doctrine is 29 green / 7 red: the six expected later-session reds 27, 29, 31, 33, 34 and 35, plus sentence 26's slow-pin timeout (200,000 words took 41.7 seconds in this loaded four-core environment; the correct row lands after the 3-second probe). The audit file is 6 green / 1 red / 8 ignored: only the A-129 negative-limit contradiction. M9 doctrine is 9/9 on both databases; fmt and both clippy `-D warnings` legs are clean. The CI-equivalent local workspace run was resumed after the founder clarified that required verification may continue. CI run [49108107155](https://github.com/Phat1911/Tributary/actions/runs/49108107155) on implementation head `ed08b8a` is RED only in the Rust test job: doctrine is **30 green / 6 red**, exactly later-session sentences 27, 29, 31, 33, 34 and 35, with sentence 26 green; the audit file is 6 green / 1 red / 8 ignored, only A-129. The non-gateway workspace step and all other gateway suites are green, as are Dashboard, Dashboard E2E, SDK contract, ops CLIs and Supply chain. The final docs-head CI verdict is stated in the session report.

**Comments, dependencies and site.** 9 added comment lines against 617 added non-comment code lines; no dependency changed. The session uses only loopback mocks and one throwaway Postgres 16 container. `cargo clean -p tributary-common` removed 213.5 MiB of stale artifacts; evidence under `target/m16d3a` is 228 KiB before final CI logs. The container and its anonymous volume were removed at close; the protected 8111/8112 stacks were untouched.

**Fast jump.** `crates/gateway/src/{chat,db,depositor_mode,m9_api,main,quota,state}.rs` · `crates/recount/src/lib.rs` · `crates/ledger/src/settle.rs` · `migrations/0021_reservation_owners.sql` · `crates/gateway/tests/{m9_doctrine,m16_audit_2}.rs` · `README.md` · `AUDIT.md` · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-15 — Session M16-A6: the re-audit's findings as failing tests, sentences 38 to 46 (doctrine-suite step 14; model MiniMax-M4)

**Scope and branch.** `m16/suite-5` was cut from `origin/main` `05ad76f2f2eeb28aabda2ef95c4ed86bb7930ff7`. Suite commit `8b27904` carries sentences 38 to 46 and the extended rig (a gated answer, a per-chunk delay, a second gateway on one database, lease/position readers and a real `serve` boot); SPEC commit `aa7a2e9` appends the round-four M16 line citing founder rulings 2026-12-14; `2c3a31f` adds the branch to CI's push trigger. No product source, migration, existing test or assertion, dependency or `DIRECTOR.md` changed.

**The expiry knob (R35).** The 150 seconds are read from **`TRIBUTARY_RESERVATION_EXPIRY_MS`** (milliseconds, default `150000`), so sentence 40 can boot a gateway with a one-second expiry. Sentence 40 boots the real `tributary-gateway serve` binary for every restart leg against one file database; the peer whose leases are at stake is an in-process gateway built with `QuotaEngine::for_instance`, so the suite exercises the startup path rather than an internal release function.

**First failing assertion on main, per sentence.** CI ran SQLite and Postgres: **36 passed / 9 failed**, the 36 earlier sentences green.

| # | Ruling / findings | First failing assertion on main |
|---|---|---|
| 38 | R33 / A-142 | `completed stream bucket burned: expected 300600, got 0` (then `settle payout: expected 300600, got 0`) |
| 39 | R34 / A-143, M04 | `live reservation is not burn: expected 0, got 38400` (then `burned after the release: expected 75600, got 61600`, `settle pays the metered burn: expected 75600, got 61600`) |
| 40 | R35 / A-136, A-137 | `live peer survives a restart under the same instance name: expected [1,1], got [0,0]` (then `live peer request is paid: expected [900,0], got [0,0]`; `any gateway releases an expired lease whatever its name: expected [0,0], got [1,1]`) |
| 41 | R36 / A-135 | `the derive command left <tmp>/derived.toml behind when it refused`; `serve started with a registry of zero models and counts on the supplier's word` |
| 42 | R27 / A-132, A-133 | `CRLF gateway completion: expected 4, got 0` (then the usage-then-abort and usage-then-clean-end streams answer 200 with cost 600 and eat the request limit, and the 200 SSE error object is billed 600 and flagged `supplier_prompt_undercount`) |
| 43 | R24 / A-134 | `text parts prompt: expected 100, got 2` (then `single-character script prompt: expected 100, got 75`) |
| 44 | R22 / A-138 | `legacy functions billed prompt: expected 1245, got 68` (then `response_schema` 68 and `file part` 68, each flagged `supplier_prompt_overcount`) |
| 45 | R23 / A-139 | `null trusted reasoning: expected 10, got 0` (then `null billed completion: expected 12, got 2`; the same pair for `n: 1.0`) |
| 46 | R26 / A-140, A-141 | `zero-declaration row completion: expected 102, got 100` (then `summary total: expected 118, got 116`, `member cap: expected 118, got 116`, `a later migration corrects the frozen row: expected 102, got 100`) |

**Already-GREEN legs, not bent.** 38: the abandoned stream releases both leases, adds no burn and writes no row. 39: a request beyond burned plus reserved plus its estimate is refused 429 before any upstream call, and two served requests over the contribution clip only the later settle (100,000 burned, both rows keep 75,600). 40: the next boot of the same name releases a silent predecessor's lease, and a stream that keeps forwarding keeps its lease past the expiry. 41: a missing registry still refuses to start and a healthy registry still starts. 43: an ASCII string prompt is still estimated at 101 and billed 100. 44: the `tools` control is billed as said and unflagged. 45: absent, `1`, `2`, `"2"` and a boolean `n`. 46: the four pins below.

**Boundary checklist as applied.** 38: a completed 2,000-word stream, an abandoned stream (client disconnect), the body cut mid-way and the bucket after the response ends. 39: a live reservation, an estimate beyond the contribution, a settle while a reservation is live, two served requests over the contribution, and the settle arithmetic. 40: a fresh lease against a silent one, a same-name and a different-name boot, an expiry shorter than the stream, a stream that renews, and the position after the release. 41: a zero-model registry, a fixtures-only source, an empty collection of models, a missing registry and a healthy registry. 42: CRLF line endings across several `data:` lines, a usage chunk then an abort, a usage chunk then a clean end, an error object inside a 200 event, a request limit and the bucket. 43: parts-form content, a single-character script, a plain string, a zero-usage answer and an empty completion. 44: a legacy `functions` array, a top-level `response_schema`, a `file` part with its media allowance, the `tools` control and an honest supplier count. 45: absent, null, `1`, `1.0`, `2`, `"2"` and a boolean. 46: an old row, a zero declaration, a stored cost, the list, the summary, the member cap, a database already at 0023, and the four pins.

**Checks, comments and dependencies.** `cargo fmt --all -- --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean. **13 added comment lines against 1,554 added test lines**; no new or changed dependency. Sentences 40, 41 and 46's migration legs run on file-backed SQLite only (a real `serve` boot and a real `run_to(19)`/`run_to(23)` upgrade path); every other leg runs on both databases in CI. No chain call and no external network: the only listeners are loopback mocks. Locally (four cores, `TRIBUTARY_TEST_DATABASE_URL` unset) the suite is 35 passed / 10 failed: the tenth is sentence 26's documented slow-pin timeout (`new usage event did not land`, the same local-only flake D3a recorded), which is green in CI.

**Sentence 46's independently executed mutant pins.** A scratch copy of the tree with its own target directory ran sentence 46 once per mutant; the unmutated baseline shows none of the four pin messages. **M04** (`settle_pool` omits `- p.reserved_micros`) `M04 a settle while a stream is live pays only metered burn: expected 0, got 15900`; **M08** (`derive_image_registry` skips `verify_all`) `M08: the derived registry was not verified`; **M09** (`replace_lone_surrogate_escapes` rewrites valid pairs) `M09 valid surrogate pair: expected "\U0001F600", got "\u{fffd}\u{fffd}"`; **M10** (a failed 200 keeps its status) `M10: a failed 200 carries a 2xx status on its row`. No mutant source or build artifact is in the branch.

**Two doctrine questions for the fix sessions, recorded here rather than decided.** (1) The kickoff names sentence 46's first pin "the settle after a completed stream", but that leg cannot kill M04; the pin therefore also asserts that a settle while a stream is live pays only metered burn, which is the leg that kills M04 and which holds both today and under R34. (2) Under R34 the estimate no longer sits inside `burned_micros`, so `settle_pool`'s `burned - reserved - settled` must be revisited by the fix session: the pin holds under either reading, but the arithmetic is theirs to rule on.

**Push and CI.** Pushed head **`2c3a31fc9496e38449f9b626f1b1ec716687dc06`** on `origin/m16/suite-5`, not merged; the branch was added to the workflow's `branches:` push list for this run. CI [run 49442746839](https://github.com/Phat1911/Tributary/actions/runs/49442746839) is **EXPECTED RED in the Rust job**: `m16_doctrine` reports **36 passed / 9 failed** on SQLite and Postgres with exactly sentences 38 to 46 failing, and every other gateway binary, fmt and both Clippy legs are green. **Supply chain (cargo-deny) is also RED, and not because of this branch**: RUSTSEC-2026-0675 (P-521 prehash signing reuses the RFC 6979 nonce; `ecdsa 0.17.0` through `k256` and the Solana tree) was published after main's last green run; no dependency or lockfile changed here, so main will fail the same way on its next push. Dashboard, Dashboard E2E, OpenAI SDK contract and M15 ops CLIs are green. The final PLAN-only handoff head and its CI verdict are stated in the session report.

**Site restoration (workflow step 13).** The scratch mutant tree (13,351,276 bytes) and its isolated target directory (2,645,620,574 bytes) were deleted, and a temporary CI log outside the repo was removed: **2,658,971,850 measured bytes reclaimed**. Retained evidence under `target/m16a6/` is 44,631 bytes (the full-suite log, the five mutant logs and the mutation script). No container, volume, bound port, background process or outside-repo artifact was created; the pre-existing caches under `target/` were left alone.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 38 to 46 and the extended rig) · `SPEC.md` §14 M16 · `.github/workflows/ci.yml` (explicit expected-red branch) · `PLAN.md` (this entry).

### 2026-12-13 — Session M16-A5: the re-audit's findings as failing tests (doctrine-suite step 14; model kimi-k3.1-pro)

**Scope and branch.** `m16/suite-4` was cut from `origin/main` `fd16d8065936207148aefd8927aadf97c5052812`. Suite commit `ace74c3` carries sentences 27–37, the raw stalled/aborted/chunked rig, additive reasoning/alias fixture metadata and the explicit `m16/suite-4` push trigger. Separate SPEC commit `c6b48b0` cites founder rulings 2026-12-13 and appends the exact round-three M16 line. No product source, migration, existing test/assertion, dependency or `DIRECTOR.md` changed. The runtime build contract chosen for sentence 33 is `tributary-gateway verify-tokenizers <registry>` with `--derive-image <output>`.

**First failing assertion on main, per sentence.** The final SQLite run is `target/m16a5/red-final.log`: **26 passed / 10 failed in 302.55 s**, with every one of the 25 earlier tests green.

| # | Ruling / findings | First failing assertion on main |
|---|---|---|
| 27 | R22 / A-115 | `above ceiling billed prompt: expected 68, got 1000000000` |
| 28 | R23 / A-119,A-126,A-127,A-128 | `non-reasoning model trusted reasoning: expected 0, got 8` |
| 29 | R24 / A-118 | `zero usage prompt: expected 6, got 0` (then completion 4,102 and the −238 leg) |
| 30 | R25 / A-117 | `disconnect quota release: expected 0, got 1006` (bucket 150,900; settle 150,900) |
| 31 | R26 / A-123 | `legacy list prompt: expected 1200, got 10` (summary 708; backfills null) |
| 32 | R27 / A-120 | `500 flags: expected [], got ["supplier_prompt_undercount"]`; the next request is 429 |
| 33 | R30 / A-122 | valid single-quoted TOML is refused by the missing runtime command (exit 2), followed by the three other valid forms, absent derivation, missing Dockerfile ENV and hand-written registry |
| 34 | R29 / A-125,A-108 | `declared date alias source: expected "gateway", got "supplier"` |
| 35 | R28 / A-121 | `object arguments buffered gateway completion: expected 8, got 0`; all named shapes follow, including CR, surrogate and audio |
| 36 | R23 / A-116,A-119,A-126,A-128 | `estimate_tokens panicked for max_tokens i64 max`; both fields then fail their invalid-shape 400/pre-reserve legs and reconciliation panics at `min=0,max=-3` |
| 37 | A-124 | no main failure: the four regression pins are GREEN on main; their independently executed mutant failures are below |

**Boundary checklist as applied.** 27: one-billion claim, under-ceiling 67, eight repeated tool/schema objects, one image allowance and the R17 floor. 28: absent/null/negative/zero/huge/fractional/string limits, conflicting fields, `n=2`, declarations at 0 and 1,000,000,001, visible-over-limit and direct pre-reserve checks. 29: zero and absent usage, invalid negative counts, supplier prompt 500 over estimate, Chinese single-character text and an honest control. 30: client disconnect, 120-second silence, settle without a row, runtime shutdown and restart. 31: two pre-0020 rows, a past UTC day, negative legacy reasoning and a real 0019→0020 upgrade. 32: upstream 500, 200 error, empty choices, pre-token abort, request-limit reuse, flags and zero burn. 33: quoted keys, single quotes, inline comment, reordered keys, spaced path, corrupt/missing assets, fixture exclusion and direct-Dockerfile invocation. 34: declared date alias, upper-case request, undeclared alias, foreign response model and declared response alias. 35: every named shape on both applicable paths, repeated tool events, bare CR, fractional indexes, lone surrogate, BOM, text/plain, audio-without-transcript and an UTF-8 `é` split between transport chunks. 36: both limit fields × absent/null/negative/zero/1,000,000,000/1,000,000,001/`i64::MAX`/fractional/string/array, direct `estimate_tokens` calls, a duplicated field, negative/huge declarations and negative reasoning bound. 37: negative and above-one-billion prompts, missing file, `max_completion_tokens` and the member-cap SQL surface.

**Already-GREEN behavior, not bent.** Sentence 27's under-ceiling/image/floor legs; 28's within-bound declaration; 29's honest supplier row; 30's no-usage-row disconnect; 31's stored cost and past-day request count; 32's zero-cost upstream-500 row; 33's corrupt/missing refusals (currently only unknown-command exit 2); 34's declared response alias; 35's BOM/text/plain non-repair and split-multibyte handling; 36's absent/null/zero/one-billion serving; and all of sentence 37 on main. Zero `max_tokens` remains served to preserve sentence 11; zero declared reasoning trusts none and carries no flag. Object arguments expect 8 tokens because the pinned word tokenizer counts the serialized JSON punctuation as well as its four words.

**Checks, comments and dependencies.** Sentence 37 alone is GREEN (`target/m16a5/green-37.log`, 4.44 s); corrected targeted RED runs for 27/28/35 each executed exactly one test. `cargo fmt --all -- --check`, `git diff --check` and `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` are clean (`target/m16a5/clippy-final.log`). **13 added comment lines against 1,761 added test/fixture/CI lines**; no new or changed dependency. Local evidence is SQLite plus loopback-only mocks/listeners; the pushed CI run supplies Postgres. No chain call or external test network was used.

**Sentence 37's independently executed mutant pins.** A detached worktree at `c6b48b0` and an isolated target directory ran exactly one test per mutant, each exiting 101 as intended: **M06** (`prompt_valid=true`) `negative prompt supplier count: expected 0, got -1`, with `supplier_prompt_invalid` absent and absurd prompt billed 1,000,000,001 (`target/m16a5/mut-M06.log`); **M07** (skip missing asset) `M07: verifier accepted a missing asset` (`mut-M07.log`); **M11** (ignore `max_completion_tokens`) `trusted reasoning: expected 6, got 10` and `billed completion: expected 8, got 12` (`mut-M11.log`); **M12** (member-cap raw SQL) `member cap used tokens: expected 38, got 37` (`mut-M12.log`). No mutant source or build artifact is in the branch.

**Push and CI.** Suite/SPEC head **`c6b48b0f1fcb68f534ddac35d1da7b1d64cb6496`** is pushed to `origin/m16/suite-4`, not merged; `m16/suite-4` was explicitly added to the workflow's `branches:` push list. CI [run 49072221209](https://github.com/Phat1911/Tributary/actions/runs/49072221209) is **EXPECTED RED** only in the Rust job's `Test (gateway binaries, m9c standing pins excluded)` step: `m16_doctrine` reports **26 passed / 10 failed** on SQLite and Postgres with exactly sentences 27–36 failing. The untouched A-124 meta-PoC also turns RED at `M12 gap ... /api/v1/me/keys` (14 other `m16_audit_2` tests pass): its assertion that the suite lacks the new pin is now false, direct evidence that the gap is closed; it was not edited or hidden. Every other gateway binary, fmt, both Clippy legs and the non-gateway test step are green; the other five jobs are green. The m9c standing-pins step is skipped by GitHub after the intended gateway failure. Evidence: `target/m16a5/ci-c6-{jobs.json,failed.log,watch.log}`. The final PLAN-only handoff head and its pushed-head CI verdict are stated in the session report.

**Site restoration (workflow step 13).** Deleted the detached mutant worktree (15,561,541 bytes) and isolated target (2,602,934,385 bytes), then superseded compile/first-run logs (39,421 bytes): **2,618,535,347 measured bytes reclaimed**. Retained evidence under `target/m16a5/` was 524,106 bytes at the suite-head handoff (the final PLAN-head CI log adds only a small text log). Temporary databases/registries were dropped, the scratch worktree was removed, no test server or child process persists, and no container, named volume, new toolchain or outside-repo artifact was created. The protected 8111/8112 stacks and pre-existing caches were left alone.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 27–37 and extended rig) · `crates/recount/tokenizers.toml` (reasoning/alias fixtures) · `SPEC.md` §14 M16 · `.github/workflows/ci.yml` (explicit expected-red branch) · `PLAN.md` (this entry).

### 2026-12-12 — Session M16-D2: remove the needless JSON repair
Removed the SSE string-substitution repair; malformed JSON is forwarded but not metered.
Corrected the streamed lossy-UTF-8 fixture's missing brace with the founder's approval of 2026-12-12; the final test diff is one line.
Pushed correction head `57fd4ee25bae72f9fa639cd351edcd15389be7f3`; CI [run 48973900699](https://github.com/Phat1911/Tributary/actions/runs/48973900699) is GREEN on all six jobs; `m16/fix-2` was added to the push trigger.

### 2026-12-12 — Session M16-D: the audit findings fixed to green (doctrine-suite step 14; model Kimi K3.1-Pro)

**Scope and branch.** `m16/fix` was cut from `origin/m16/suite-3` `a06b8c8`. No doctrine test, fixture or assertion changed; the only test-file edits are the sixteen separately committed `#[ignore]` retirements below. `DIRECTOR.md` is untouched. Founder rulings R17–R21 and D52 are implemented as the already-approved sentences, without a new SPEC edit.

**What changed, by sentence.**

| # | Findings | Implementation |
|---|---|---|
| 17 | A-109 / R17 | The supplier prompt count remains billed above the gateway's content-only count; a lower count is raised and flagged. |
| 18 | A-102 / R18 | Declared reasoning is capped by `max_completion_tokens`/`max_tokens` minus visible tokens, with a 4,096-token default ceiling. Raw and trusted amounts, the over-limit flag, the billed count and the summary flag are persisted/exposed. |
| 19 | A-106 A-107 / R19 | Supplier counts below zero or above one billion become zero plus invalid flags; billing falls back to gateway counts or the reserve estimate. Billed columns keep aggregates bounded. |
| 20 | A-113 / R20 | Non-success HTTP answers retain status on zero-cost rows with zero billed tokens; quota and bucket burn stay zero. |
| 21 | A-110 / R21 | The real Qwen tokenizer is committed at `crates/recount/assets/qwen2.5-7b-instruct/tokenizer.json`; the image-only registry excludes deliberately broken test models. The Dockerfile installs registry/assets and runs the offline SHA-256 verifier; the entrypoint exports the installed registry. The existing fetch script follows the repointed source registry and writes into that git asset path. |
| 22 | A-097 A-098 A-099 A-100 A-101 A-111 | One completion extractor serves JSON and SSE over content strings/parts, tool and legacy function calls, refusals, shown reasoning and audio transcripts. SSE data lines join per event, UTF-8 decodes lossily, response content-type selects the parser, and calls key by choice plus tool index with array-position fallback. |
| 23 | A-103 A-104 A-105 | `stream_options` rejects non-objects before reservation. A drop guard releases quota and bucket reservations on early exits, detached cleanup and panics; product counting uses `try_count`, and broken buffered bodies release both. |
| 24 | A-108 | `usage_events.model` remains the requested model; `supplier_model` records the response's claim. Tokenizer selection and summary grouping use the request. |
| 25 | A-112 | The recount summary reads `ts >= now - 30 days`, using the existing `(pool_id, ts)` index from migration 0005. |
| 26 | A-114 / D52 | Buffered bytes still precede recount, all SQL readers share the billed-count fragments, declared rows count as flagged, and the exact registry SHA-256 is logged at startup and stored in each new settle response/root record. |

**Migration and dependencies (workflow step 10).** `0020_usage_recount_audit.sql` additively introduces nullable `trusted_reasoning_tokens`, `supplier_model`, `recount_flags_json`, `billed_prompt_tokens` and `billed_completion_tokens`; old rows retain compatible fallback expressions. No dependency or lockfile changed. No runtime tokenizer download was introduced.

**Retired PoCs, each in its own commit with every other test byte identical.** A-097→22 `d1a0977`; A-098→22 `d7d495a`; A-099→22 `fc69d7c`; A-100→22 `607358d`; A-101→22 `9871272`; A-111→22 `b542563`; A-102→18 `8223b46`; A-103→23 `19f8ab6`; A-104→23 `61ced3b`; A-105→23 `6076bc4`; A-106→19 `f8901b4`; A-107→19 `299a601`; A-109→17 `ab296b2`; A-108→24 `7b2851d`; A-110→21 `e633a42`; A-113→20 `b9cd16d`. Each ignore names fixed range `a06b8c8..f80f267`. A-112 is NOT retired: its fixture inserts only current rows, so it correctly remains green under the thirty-day rule; sentence 25 supplies the old-row exclusion proof. A-114 has mutant evidence rather than a `poc_*` to retire.

**Verification and pushed-head CI.** Local SQLite: doctrine **25/25**; audit after retirement **7 green / 16 ignored**; before retirement the sixteen exploit PoCs failed and A-112 plus the six clean/observation probes stayed green. Formatting and workspace Clippy `-D warnings` are clean. The implementation/retirement head **`b9cd16d19f28fe3046d3a26c14fec371d9f19a6c`** is pushed, not merged. CI [run 48965091667](https://github.com/Phat1911/Tributary/actions/runs/48965091667) is **GREEN on all six jobs**, with the Postgres service configured: doctrine 25/25, audit 7/16 ignored, SBF/workspace/gateway tests, both Clippy legs, the M9 standing pins (10 dead exploit / 2 clean), dashboard lint/typecheck/build, browser E2E, official SDK contract, ops CLIs and supply chain. The branch was explicitly added to CI's push trigger at `028a68e`. The final documentation head and its CI verdict are stated in the session report.

**Comment budget and known limits.** **4 added comment lines against 709 added non-comment product/config lines** (the 303,330-line tokenizer JSON is data, not code). The frozen suite still calls `PreparedTokenizer::count`, so that compatibility wrapper retains its old panic; production and the `Tokenizer` adapter use the fallible `try_count` path. Lossy decoding removes U+FFFD from the test tokenizer's counted text, and malformed SSE JSON receives only a narrow missing-choice-brace repair; arbitrary malformed JSON is not reconstructed. Sentence 21 checks the Dockerfile and executes the verifier, but this session did not build a full Docker image locally. Registry provenance limits the supplier's count claim, not the operator, per D52.

**Fast jump.** `crates/gateway/src/{chat,sse,db,quota,state,lib,m9_api}.rs` · `crates/recount/{src/lib.rs,tokenizers.toml,tokenizers.image.toml,assets/}` · `crates/common/src/db.rs` · `crates/control/src/db.rs` · `migrations/0020_usage_recount_audit.sql` · `deploy/{Dockerfile,entrypoint.sh,verify-tokenizer-assets.sh}` · `crates/gateway/tests/m16_audit.rs` (authorized ignores only) · `README.md` · `AUDIT.md` · `PLAN.md` · `.github/workflows/ci.yml`.

### 2026-12-11 — Session M16-A4: sentences 17 to 26 as failing tests (doctrine-suite step 14; model kimi-k3.1-pro)

**Scope and contract.** Branch `m16/suite-3`, cut from `origin/main` `c4036aefc0c5217a713dbd8772f4f40ab6201a31`. Only `crates/gateway/tests/m16_doctrine.rs`, the explicit branch push trigger in `.github/workflows/ci.yml`, the SPEC M16 tracker line and this PLAN entry changed. No product source, migration, fixture, dependency, existing test/assertion or `DIRECTOR.md` changed. The raw-response rig reuses the audit's localhost-only transport shapes, never its exploit assertions. The new JSON names are `trusted_reasoning_tokens` beside the raw `declared_reasoning_tokens`, `supplier_model` beside the requested `model`, and `tokenizer_registry_sha256` in the startup log, settle response and persisted `settle_runs.response_json` root record. The image verifier contract is `sh deploy/verify-tokenizer-assets.sh <registry>`; the recipe must install it and run it against `/usr/share/tributary/tokenizers/tokenizers.toml`.

**The sentences and their legs.** 17: supplier 12 above gateway 4 bills 12 without a flag; supplier 1 bills gateway 4 with `supplier_prompt_undercount`; a tools prompt at supplier 1,200 bills 1,200 without a flag. 18: visible 2 + declared 8 under `max_tokens=12` bills 10 with `reasoning_declared` and no mismatch; declared 10 under `max_tokens=8` trusts 6 and bills 8; declared 5,000 with no limit trusts 4,096 and bills 4,098; both raw/trusted amounts are visible and all three rows count in `flagged_requests`. 19: on an unregistered model an honest 10 followed by completion −150 stores the bad count as zero, flags `supplier_completion_invalid`, bills the 14-token reserve estimate and leaves the window at 24; 1,000,000,001 gets the same refusal/estimate; with the word tokenizer the bad completion stores zero and the gateway's 2 is billed. 20: upstream 429 and 500 retain their status on zero-cost rows, leave the token window at zero, release quota and leave zero bucket burn. 21: the Dockerfile installs the registry and every asset, runs the hash verifier at build, the entrypoint exports its installed path, and the script accepts a good fixture but rejects one good + one corrupt fixture.

**Sentences 22 to 26.** 22: string content, text parts, tool calls, legacy function call, refusal, shown reasoning and audio transcript each count the same four words on buffered and SSE paths; a two-line SSE event is one caller event; invalid UTF-8 counts through lossy decoding on both paths; a string `"true"` flag answered by SSE and a streamed request answered by JSON both count; two choices at tool index zero count four rather than colliding at two. 23: string `stream_options` returns 400 before upstream/quota/bucket reservation; an aborted buffered body returns 502 with both counters at zero; a hash-valid tokenizer forced to panic during post-send metering still answers 200 and releases both. 24: a response claiming Qwen retains requested `model=m16-word`, `supplier_model=Qwen/...`, tokenizer `m16-word-v1`, and the requested model's summary credit. 25: a 31-day-old row disappears while a 29-day-old row alone remains. 26: a calibrated slow recount cannot delay buffered bytes; an over-report (4 prompt + gateway 10 versus supplier 13) agrees as 14 in cheap check, reserve and daily totals; a declared-only row counts as flagged; original and textually changed registry files produce their distinct SHA-256 in startup logs, settle responses and root records.

**RED on main and already-green legs.** `cargo test -p tributary-gateway --test m16_doctrine --locked --no-fail-fast -- --test-threads=1`: **15 passed / 10 failed** on SQLite (`target/m16a4/red-sqlite.log`), with the original fifteen green. First failures: 17 `prompt_tokens 4 != 12`; 18 `declared_reasoning_tokens null != 8`; 19 `supplier_completion_tokens −150 != 0`; 20 upstream-429 `cost_micros 600 != 0`; 21 `deploy/verify-tokenizer-assets.sh` absent; 22 unstreamed content parts `gateway_completion_tokens 0 != 4` (the aggregate then names every other failing field/wire leg); 23 malformed `stream_options` answers transport failure mapped to 500 rather than 400 after the serde index panic; 24 `model=Qwen/... != m16-word`; 25 summary `requests 2 != 1`; 26 the aggregate starts with the original startup log missing `tokenizer_registry` and SHA-256 `60191b…4612c319`, then records declared-summary `0 != 1` and null original/changed settle/root hashes. Sentence 17's below-floor leg, sentence 18's within-bound arithmetic, sentence 19's known-model gateway arithmetic, sentence 22's string-content and single-tool-call pairs + streamed shown reasoning + unstreamed two-choice control, and sentence 26's buffered-ordering + cheap-check/reserve/daily pins pass today and were not bent. Sentence 20's reservation release and sentence 23's quota-only release on a broken body likewise pass; their money/bucket halves are RED. Targeted rig corrections before this final run were a split marker, the stripped injected usage frame, and completion 10 versus total 14; no doctrine expectation changed.

**Checks, comments and dependencies.** `cargo fmt --all -- --check` clean; `cargo clippy -p tributary-gateway --test m16_doctrine --locked -- -D warnings` clean (`target/m16a4/clippy.log`). **10 added test-comment lines against 1,378 added test/CI lines**; no new/changed dependency. Local runs used the repo's `target/cargo-home` toolchain and target directory, no external network, chain call or container; Postgres is exercised by the explicitly triggered CI run.

**Push and CI.** Suite commit `d617d8c`; separate SPEC commit citing founder rulings 2026-12-11 and pushed suite/SPEC head **`d79def5cb3fac6432a0ca5a2054d3564b4b4b470`**, not merged. CI [run 48790775037](https://github.com/Phat1911/Tributary/actions/runs/48790775037): **EXPECTED RED** — the Rust job's `Test (gateway binaries, m9c standing pins excluded)` step reports exactly **15 passed / 10 failed**, with only sentences 17–26 listed and no other failing test binary; fmt, both clippy legs and the non-gateway workspace test step are green. The other five jobs (ops CLIs, dashboard, browser E2E, SDK contract, supply chain) are green. Evidence: `target/m16a4/ci-d79def5.log`. The later PLAN-only handoff head and its pushed-head CI verdict are stated in the session report.

**Site restoration (workflow step 13).** Deleted the superseded baseline and targeted RED logs for **8,592 measured bytes reclaimed**; retained `target/m16a4/{red-sqlite.log,clippy.log,ci-d79def5.log}` (3,882,054 bytes including the directory). Temporary databases/registries were dropped, every startup child process was killed/reaped, and no container, named volume, persistent listener, scratch worktree or new toolchain was created. The pre-existing repo target/toolchain caches and protected 8111/8112 stacks were left alone.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 17–26 and raw/deployment/settlement rig) · `SPEC.md` §14 M16 · `.github/workflows/ci.yml` · `PLAN.md` (this entry).

### 2026-12-13 — M16 / Session C6: re-audit of the recount after its fix round (doctrine-suite step 14; model GLM 5.4)

**Scope and rules of engagement.** Branch `m16/audit-2`, cut from `origin/main` `2ed6ead`. No product code, existing test, or `DIRECTOR.md` was touched. All 14 findings (A-115..A-128) ship as passing PoCs in `crates/gateway/tests/m16_audit_2.rs` (15 tests: 14 PoCs + 1 clean probe), verified on SQLite and Postgres. `m16/audit-2` was added to `.github/workflows/ci.yml`'s push trigger and `--test m16_audit_2` to the gateway test step.

**Findings by severity.** High (7): **A-115** R17 prompt over-reporting up to 1B tokens is unflagged and billed in full; **A-116** `max_tokens`/`max_completion_tokens = i64::MAX` overflows `estimate_tokens` and panics the handler; **A-117** stalled stream after client disconnect pins reservations so `/settle` pays unserved estimate, and runtime shutdown drops `ReservationGuard`'s cleanup task; **A-118** refused or zero-usage unregistered-model rows bill the higher reserve estimate and pay the liar, and `prompt > estimate` stores negative `billed_completion_tokens` (`-238`); **A-119** `max_completion_tokens: null` shadows `max_tokens` to 4,096; **A-126** `visible > max_tokens` with any declared reasoning (even `0`) panics `clamp(0, -n)` after response send, making the request free; **A-128** `declared_reasoning` is unchecked against `MAX_SUPPLIER_COUNT`, poisoning Postgres `usage/summary` with 500. Medium (6): **A-120** upstream 500 consumes `limit_requests` and flags `supplier_prompt_undercount`, while 200 error/empty-choices/aborted-stream bill as success; **A-121** twelve uncounted completion/SSE wire shapes; **A-122** `verify-tokenizer-assets.sh` `awk` bypasses on corrupt assets, valid TOML rejections, unchecked `tokenizers.image.toml` drift, missing `ENV TRIBUTARY_TOKENIZER_REGISTRY`; **A-123** pre-0020 rows disagree across `/usage`, `/usage/summary`, and `cost_micros`, and negative legacy `declared_reasoning` drives SQL totals negative; **A-124** four surviving suite mutants; **A-127** `reasoning_tokens: 0` grants +2% supplier-wins inflation and tolerance exceeds R18 caps. Low (1): **A-125** A-108 alias leg unfixed and `supplier_model` mismatch unflagged.

**Retired PoCs (Task B) and mutants (Task C).** All 16 ignored PoCs in `m16_audit.rs` FAILED on SQLite and Postgres (`0 passed / 16 failed`: A-097..A-113 all fail at their exploit assertions; A-108's alias leg stays open as A-125). Twelve mutants of sentences 17–26 were run in scratch worktrees against `m16_doctrine` (SQLite): **KILLED (8)** — M01 bound uses `supplier_completion` (18), M02 default 4,096 subtracts visible (18), M03 floor on completion (2/5/6/11/13/16/18/26), M04 drop guard releases quota only (23), M05 `MAX_SUPPLIER_COUNT = i64::MAX` (19), M08 summary window 300d (25), M09 settle omits registry hash (26), M10 extractor skips refusal (22); **SURVIVED 25/25 (4)** — M06 `prompt_valid = true`, M07 verifier skips missing asset, M11 `max_completion_tokens` ignored, M12 `tokens_used_since` member-cap SQL uses raw supplier columns (A-124). Full tables in `AUDIT.md` "C6 observations".

**Areas attempted-clean (Task F).** `stream_options: null` 400 before reserve; negative `max_tokens` without reasoning; fuzzed request fields (`tools`, `response_format`, `metadata`, `n`, `logprobs`); SSE CRLF, comments, `event:`/`id:`, no-space `data:`, legacy streamed `function_call`; active mid-stream client disconnect settling cleanly. Docker build skipped to avoid multi-GB VM disk bloat (static recipe and verifier script audited directly).

**Push, CI, comment budget, and site restoration.** PoC head **`039064d99f0f9ec73fd293487e417ca0903daccd`** pushed to `origin/m16/audit-2` (not merged) is **GREEN on all 6 CI jobs** at [CI run 49055572889](https://github.com/Phat1911/Tributary/actions/runs/49055572889). Comment budget: `m16_audit_2.rs` adds **15 comment lines against 1,549 code lines** (1:103.3). Deleted scratch worktrees (`target/m16c6-mut`, `target/m16c6-mut2`, ~21.7 MB each ≈ 43.4 MB), scratch scripts/docker log (9,288 bytes), and throwaway Postgres container `m16c6-pg` + anonymous volume; evidence retained under `target/m16c6/` is 115,629 bytes.

**Fast jump.** `crates/gateway/tests/m16_audit_2.rs` · `AUDIT.md` (A-115..A-128, C6 observations) · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-11 — M16 / Session C: adversarial audit of the recount, its implementation and its suite (doctrine-suite step 14; model GLM 5.4)

**Scope and rules of engagement.** Branch `m16/audit`, cut from `origin/main` `e145f5d` and fast-forwarded to `191b48b` (product code identical to the M16-B2 merge). No product code and no existing test changed; every finding ships as a PoC in the new `crates/gateway/tests/m16_audit.rs` (23 tests: 15 PoCs, 6 clean probes, 2 observations), each passing while its flaw reproduces, on SQLite and Postgres. The rows are A-097 to A-114 in `AUDIT.md`, with a "C5 observations" block. A throwaway Postgres container served the second database leg and was removed.

**Findings by severity.** High: **A-102** declared reasoning is an unbounded payment-bearing number the payee writes (flag changes no money, pays out on it); **A-103** a `stream_options` panic after both reserves leaks quota and bucket capacity, and two requests close a root pool with no upstream call; **A-107** on a supplier-counted model a negative supplier count is a quota credit. Medium: A-097 SSE event split over two `data:` lines counts zero; A-098 an invalid UTF-8 byte or a split surrogate pair hides a whole answer; A-099 the wire format is read from the request's `stream` field alone; A-100 `function_call`, `refusal`, `reasoning_content`, content parts and audio are uncounted; A-101 streamed and unstreamed disagree on visible reasoning (sentence 8); A-104 a panic in the post-send metering task leaves the request free and both counters taken; A-105 a mid-body upstream break leaks the bucket estimate; A-106 one absurd supplier count poisons every aggregate of the window; A-108 the row takes the supplier's model name and an allowed alias bypasses the registry; A-109 the one-sided prompt check bills a 1,200-token prompt as 8 with no flag; A-110 the shipped registry resolves only from the source checkout and the image ships neither it nor its assets; A-114 suite gaps (below). Low: A-111 streamed tool calls collide across choices and vanish behind a float or missing index; A-112 the recount summary reads every row of the pool per call; A-113 an HTTP-error answer bills the gateway's prompt count (A-062's M16 shape).

**Areas attempted-clean.** Routes: nothing but `/v1/chat/completions` dials a supplier. Counting: multi-choice unstreamed content, a tool name repeated per chunk. Registry: path traversal to a host file, duplicate ids, case and aliases as such. Arithmetic: the tolerance predicate at the i64 extremes, the summary's ppm, old rows before migration 0018. By reading: negative counts with a tokenizer, float reasoning, a failed dial, the read-after-response gap, a mid-stream disconnect. Not attempted: first-request latency of a lazy load, a huge asset, a symlink, Postgres mutants. Full list in `AUDIT.md` "C5 observations".

**The mutant table.** Ten mutants applied to the implementation in a scratch worktree, each run against the fifteen sentences (SQLite): KILLED — reasoning kept out of the comparison (sentence 16), reasoning kept out of the bill (16), tolerance `>` → `>=` (6), hash check skipped (9), reserve SQL on supplier counts (11), tokenizer replaced by a whitespace word count (15), streamed tool calls not counted (15); SURVIVED — post-send ordering dropped on the buffered path (sentence 10 proves bytes-first only for a stream), the cheap-check SQL on supplier counts (only the reserve copy is asserted), the summary counting `reasoning_declared` as a flag (no sentence reads a declared row). Seven more mutants were written but not applied before the time-box (the control-plane summary SQL copy among them). A local dual-database run of the 23 audit tests ended 22 green with one Postgres pool timeout caused by the mutant builds sharing the four cores; the same PoC was green on both databases in the two runs before. A fourth survivor is shipped: the unstreamed path already drops `reasoning_content` (A-101). Evidence: `target/m16c/mut/`.

**Push and CI.** `m16/audit` added to CI's push trigger and `--test m16_audit` appended to the gateway test step (CI silently skips an unlisted binary). PoC head **`433a3c2f6039513daa81dbc8e6fe624a52d7ba98`** is pushed to `origin/m16/audit`, not merged, and is **GREEN on all six jobs** at [CI run 48727830128](https://github.com/Phat1911/Tributary/actions/runs/48727830128); the Rust job ran `tests/m16_audit.rs` as **23 passed / 0 failed in 23 s on SQLite and Postgres**, the fifteen sentences as 15/15. The closing docs-only head and its verdict are stated in the session report.

**Site restoration (workflow step 13).** Removed: the scratch worktree and its build tree (`target/m16c/mut-tree`, `target/m16c/mut-target`), the Postgres container `m16c-pg` and its image, the throwaway tokenizer temp dirs. **2,313,200,640 measured bytes reclaimed** (the mutant build tree and worktree), plus the unmeasured Postgres image, container and its anonymous volume. Evidence kept under `target/m16c/` is small (logs and the mutant harness). The protected stacks on 8111/8112 and the pre-existing toolchains were not touched. No chain call; the live keyless CoinGecko smoke was run once: `usdc_ppm=999688 sol_ppm=57690062`, test ok (1.28 s)..

**Comment budget.** `m16_audit.rs` adds 28 comment lines against 1623 code lines (one leading line per test and per helper group; none in product code).

**Fast jump.** `crates/gateway/tests/m16_audit.rs` · `AUDIT.md` (A-097 to A-114, C5 observations) · `.github/workflows/ci.yml` · `PLAN.md` (this entry).

### 2026-12-11 — M16 / Session B2: sentences 15 and 16 implemented to green (doctrine-suite step 14; model Kimi K3.1-Pro)

**Scope and sentence 15.** Branch `m16/implement-2` was cut from `origin/m16/suite-2` `ce0f2632f64465b9dbfdf31c9f270082a9766bfc`; no test, fixture, assertion or `DIRECTOR.md` changed. `crates/gateway/src/sse.rs` accumulates streamed tool calls by index, retains the chunk-provided name and concatenates argument fragments in order; `crates/gateway/src/chat.rs` reads the unstreamed `message.tool_calls`. `crates/recount` counts each name + one space + exact arguments and joins calls with one space beside visible content, proving identical one- and two-call counts on both paths.

**Sentence 16 and migration.** Migration `0019_declared_reasoning.sql` adds nullable `declared_reasoning_tokens` on SQLite and Postgres; existing prompt/completion columns remain supplier figures and gateway completion remains the visible count. Both response paths read `usage.completion_tokens_details.reasoning_tokens`; streamed `reasoning_content` remains visible text and is counted. The expected total is visible + declared. Within tolerance the effective/billed completion is the supplier total; outside it the expected total stands with `supplier_completion_mismatch`, and declared rows carry `reasoning_declared`. Usage JSON, daily aggregates, member caps, quota reservation, root pricing/burn and summary use the same effective completion; the summary counts actual discrepancies, not the informational reasoning marker, as flagged requests.

**Dependencies (workflow step 10).** None added, upgraded or removed. `Cargo.lock` and package manifests are unchanged.

**Verification and close-out.** All fifteen doctrine sentences pass on SQLite and Postgres. Implementation head **`bfbfa79b11b13ac190c1243fb2d434d436a6f784`** is **GREEN on all six jobs** at [CI run 48696941632](https://github.com/Phat1911/Tributary/actions/runs/48696941632): Rust, supply chain, ops CLIs, dashboard, browser E2E and official SDK contract. The final docs-only head and CI verdict are stated in the session report. Comment budget: **0 added comment lines against 198 added code lines**. No test, fixture or `DIRECTOR.md` changed; no chain call or live upstream was used. CI adds `m16/implement-2` and retains `m16/suite-2`. Workspace CI has **344 passing tests / 25 ignored** (pool 111/23; common 19; control 73; crypto 9; ledger 22; price 19/2; gateway 91), with the standing pins exactly 2 clean green / 10 exploit red; standalone ops are 7/7, SDK legs 4/4 and browser E2E 2/2. Site restoration: the session's Postgres container, SDK package and oversized logs were removed for **31,144,023 measured bytes reclaimed**; evidence under `target/m16b2/` is approximately **268 KB**. Protected stacks and pre-existing toolchains/caches were left alone.

**Known limits.** Tool calls are counted as text, not as independently verified tool execution. Declared reasoning is supplier-declared and marked, never an observation by the gateway. Ordinary `reasoning_content` is visible text and is counted; only the unseen declared number is trusted.

**Fast jump.** `migrations/0019_declared_reasoning.sql` · `crates/recount/src/lib.rs` · `crates/gateway/src/{chat,sse,db,quota}.rs` · `crates/control/src/db.rs` · `.github/workflows/ci.yml` · `README.md` · `PLAN.md`.

### 2026-12-10 — M16 / Session A3: sentences 15 and 16 as failing tests (doctrine-suite step 14; model MiniMax-M4)

**Scope and boundary.** Branch `m16/suite-2`, cut from `origin/m16/implement` `f1569b4` (the head that implements sentences 1–13). Only `crates/gateway/tests/m16_doctrine.rs` (the two appended tests plus the mock's `Answer` and `sse_body` extensions for tool calls, `usage.completion_tokens_details.reasoning_tokens` and `reasoning_content`), `SPEC.md` §14 M16 and `.github/workflows/ci.yml` changed. No product source, no migration, no existing test, no `DIRECTOR.md`; no network beyond in-process localhost mocks.

**The two sentences.** 15 `a_tool_calls_name_and_arguments_are_text_the_caller_received_the_gateway_counts_them_as_completion_tokens` — the counted text of one tool call is the function name, one space and the arguments string exactly as forwarded, and streamed `delta.tool_calls` chunks accumulate per index. 16 `reasoning_tokens_the_supplier_declares_and_the_caller_never_saw_are_taken_on_trust_and_said_so_the_gateway_checks_the_visible_text_adds_the_declared_reasoning_to_its_own_count_for_the_comparison_and_the_bill_and_marks_the_row_reasoning_declared` — a declared reasoning count is added to the gateway's visible count for the comparison and the bill, `gateway_completion_tokens` stays the visible count alone, and every declared row carries `reasoning_declared`.

**One number differs from the kickoff.** The kickoff expected 3 tokens for `get_weather {"city":"Da Nang"}` (whitespace words). The committed `m16-word-v1` fixture — Whitespace pre-tokenizer over a WordLevel model — counts that exact text as **7**, so the test computes the expectation through the registry and pins 7; the clean leg uses supplier completion 7 and the flagged leg 5, because 5 against 7 is outside the two-percent tolerance.

**RED on the implementation head.** `cargo test -p tributary-gateway --test m16_doctrine --no-fail-fast --locked`: **13 passed / 2 failed** on SQLite. Sentence 15 fails at `gateway_completion_tokens` (0 today, 7 expected) with `supplier_completion_mismatch` and cost 600 — zero completion tokens billed. Sentence 16 fails at `completion_tokens` (2 today, 12 expected), flagged. A per-leg probe on the same head shows no leg passing today: 15's four legs all count 0, flag and bill 600; 16a bills 2 and is flagged, 16b bills 2 and is flagged, 16c bills 2 and is unflagged (expected 12, flagged), 16d counts 1 and is flagged (expected 3, unflagged). Evidence: `target/m16a3/red-sqlite.log`, `target/m16a3/legs-today.log`.

**A3b legs (2026-12-10, same branch).** The mock's `Answer` now carries a list of tool calls: unstreamed emits them all in `message.tool_calls`, streamed emits interleaved per-index deltas (a fragment of call 0, a fragment of call 1, the rest of call 0, the rest of call 1). Sentence 15 gains two legs with `get_weather {"city":"Da Nang"}` and `get_time {"zone":"Asia/Bangkok"}`; the joined counted text pins **15** through the registry and the two paths must agree. Sentence 16 gains streamed leg (e). All three are RED at `f1569b4` in isolation: the two-call legs count 0 (expected 15) and bill 600; leg (e) bills 2 (expected 12), flags a mismatch and costs 900 (expected 2400).

**Comment budget and site restoration (workflow step 13).** **2 added comment lines against 224 added test lines** (plus 2 CI-comment lines). Two scratch test sources and their build artifacts were created and deleted: **357,649,762 bytes reclaimed** (measured), plus **287,124,986 bytes** for the A3b probe. No container, database, bound port, background server or chain call was created; the pre-existing toolchain and `target/` caches were left alone. Evidence under `target/m16a3/` is 44 KB.

**Push and CI.** Branch head `56f8a5d` pushed to `origin/m16/suite-2`, not merged; `m16/suite-2` added to the CI push trigger. CI verdict of that head: **EXPECTED RED** at [run 48541602129](https://github.com/Phat1911/Tributary/actions/runs/48541602129) — the Rust job's `Test (gateway binaries, m9c standing pins excluded)` step fails and only the two new tests fail (m16_doctrine 13 passed / 2 failed); fmt, both clippy legs and the other five jobs are green. The final docs-only head and its verdict are stated in the session report.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (sentences 15 and 16 + mock extension) · `SPEC.md` §14 M16 · `.github/workflows/ci.yml` · `PLAN.md` (this entry).

### 2026-12-10 — M16 / Session B: the recount implemented to green (doctrine-suite step 14; model Kimi K3.1-Pro)

**Scope and implementation.** Branch `m16/implement` was cut from `origin/m16/doctrine-suite` `2ef4d3d630b38a526bb4a8b154d5fce5fbff8645`; no test or fixture changed and `DIRECTOR.md` is untouched. New `crates/recount` owns the `Tokenizer` trait, Hugging Face `tokenizers` adapter, lazy per-model registry, SHA-256 verification, content-only prompt count and integer reconciliation. Migration `0018` adds only provenance and nullable gateway counts; supplier figures stay in the original columns. Buffered and SSE responses count the exact returned text after making its bytes available to the caller. Usage JSON is gateway-first and exposes both sides plus derived flags; quota, daily totals, member caps, root burn and settlement all use the same effective counts. `/api/v1/usage/recount-summary` groups by key and model with integer ppm.

**Dependencies (workflow step 10).** `tokenizers =0.23.2` with default features off and `fancy-regex` is the single new external package family: Hugging Face maintains it, local JSON parsing needs no HTTP/runtime download, and disabling defaults excludes the hub, native `onig`, progress and C++ fast paths. Resolution added exactly Session A's 23 name/version pairs and removed or moved none. `sha2`, `serde`, `serde_json` and the already-locked `toml` parser are existing graph dependencies; the fetch script is std-only Rust invoking the host's `curl` and `sha256sum`, so it adds no crate dependency. `cargo-deny` is green on advisories, bans, licenses and sources. The first pushed-head run also caught five newly published lettre advisories (0665–0669): the patch update moves lettre 0.11.23→0.11.26 and its required email-encoding 0.4.2→0.4.4, with no API change; the six obsolete A-056 ignores are removed and A-096 records the evidence.

**Live integration.** `scripts/fetch-tokenizers.rs` really downloaded the ungated Qwen2.5-7B-Instruct `tokenizer.json` into gitignored `target/tokenizers/`, verified and pinned **`c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539`**, size **7,031,645 bytes**. The file is below 20 MB and remains in place. A production-registry smoke load then parsed it and counted `alpha beta gamma delta` as four tokens. No product path performs network I/O for a tokenizer.

**Shape refinements, not doctrine deviations.** The default registry is embedded so a deployed binary does not need the source checkout; `TRIBUTARY_TOKENIZER_REGISTRY` permits an installed registry/asset tree. Recount metadata is a separate `UsageRecount` insert argument rather than new fields on `UsageEvent`, preserving the frozen integration test's struct literal. Buffered metering uses the same post-send task pattern as SSE, while holding end-of-body until the row lands so existing read-after-response behavior remains deterministic. The summary aggregates in Rust to reuse the required i128 predicate instead of duplicating overflow-prone SQL arithmetic.

**Verification and close-out.** Thirteen of thirteen doctrine sentences pass on BOTH database legs locally and in CI. The green Rust CI run has **342 passing workspace tests / 25 ignored** (pool 111/23; common 19; control 73; crypto 9; ledger 22; price 19/2; gateway 89), with the standing pins exactly **2 clean green / 10 exploit red**. The standalone ops binaries are 7/7, the official SDK journey is four/four, and browser E2E is two/two. Local control after the dependency patch is again 73/73 on both DBs; all-features cargo-deny, fmt, workspace and geoip clippy, dashboard lint/typecheck/build/export are green. Implementation head `484a955` had every job green except the new lettre advisories; patched code/SPEC head **`15128e55311460bf04debb76013f7d02e3c3e6bc`** is **GREEN on all six jobs** at [CI run 48528643833](https://github.com/Phat1911/Tributary/actions/runs/48528643833). The final docs-only head and its CI verdict are stated in the session report. Main is never pushed or merged by this worker. CI retains Session A's `m16/doctrine-suite` trigger (not Session B's to remove) and adds `m16/implement`.

**Comment budget and site restoration (workflow step 13).** **3 added comment lines against 681 added code/config lines** (about one per 227), including the required tolerance sentence. Removed the scratch fetch/check binaries and source, the first discovery download and the SDK-only JS package: **78,280,951 measured bytes reclaimed**, plus the unmeasured SDK package. The session's Postgres container and its databases were removed; SDK/E2E processes ended. Protected 8111/8112 stacks, named demo resources, the pre-existing npm cache and all existing toolchains were left alone. The real tokenizer stays because it is under 20 MB. Evidence under `target/m16b/` is approximately 17 MB. No chain call was made.

**Known limits.** Only registered models are recounted. Prompt reconciliation is one-sided and content-only: roles, chat templates, image parts and provider-side hidden tokens add zero. Token count does not prove model identity, answer provenance or gateway integrity; R4b/R5 remain open. Installed deployments must provide the registered assets locally; there is deliberately no runtime download.

**Fast jump.** `crates/recount/{src/lib.rs,tokenizers.toml}` · `migrations/0018_usage_recount.sql` · `crates/gateway/src/{chat,sse,db,quota,state,lib}.rs` · `crates/control/src/{db,usage,lib}.rs` · `scripts/fetch-tokenizers.rs` · `apps/dashboard/lib/api.ts` · `Cargo.lock` · `deny.toml` · `AUDIT.md` A-096 · `SPEC.md` D51/§14 M16 · `README.md` · `.github/workflows/ci.yml`.

### 2026-12-10 — M16 / Session A: the gateway counts what was served, as failing tests (doctrine-suite step 14; model Kimi K3.1-Pro)

**Scope and boundary.** Branch `m16/doctrine-suite`, cut from `origin/main` `c000104318d235391f273ea7737a81c4a533ac70` (newer than the required `f1e7ecc` floor). Session A wrote only the executable doctrine, its offline fixtures/registry, test-only dependency edges and CI enumeration, plus the founder-approved SPEC/PLAN records. No file under `crates/*/src`, no migration, no existing test and no `DIRECTOR.md` changed. All thirteen sentences live in `crates/gateway/tests/m16_doctrine.rs`: each is anchored to the merged public router, the public usage/settlement APIs or the public ledger trait, so Session B can add the recount implementation without editing this suite. A separate `crates/recount/tests` suite would require compile-time references to a crate that does not exist or product stubs, both rejected by the kickoff. There are no product stubs and no network calls beyond in-process localhost mocks.

**The sentences and observed RED on main `c000104`.** Local command: `cargo test -p tributary-gateway --test m16_doctrine --no-fail-fast --locked`; result **0 passed / 13 failed** on SQLite, all for the stated doctrine reasons. `target/m16a/red-sqlite.log` is the full evidence. CI repeats that verdict with the Postgres service present; every test stops at its first SQLite assertion, so this RED artifact makes no Postgres-behavior claim. Session B must run the completed suite through both database legs.

| # | Executable sentence (abbreviated only in this table) | First observed RED error |
|---|---|---|
| 1 | every usage row says who counted … and with which tokenizer | `count_source`: left `null`, right `"gateway"`; no `tokenizer_id` exists |
| 2 | gateway counts completion from the exact returned text | `gateway_completion_tokens`: left `null`, right `4`; supplier reported `99` |
| 3 | gateway counts message content only, with no chat template | `gateway_prompt_tokens`: left `null`, right `7`; string and text-part array content are both in the leg, an image part is excluded |
| 4 | supplier prompt below the content-only count is flagged and gateway stands | effective `prompt_tokens`: left `1`, right `4`; no `supplier_prompt_undercount` flag |
| 5 | completion difference above tolerance is flagged in both directions | supplier `97`: effective completion left `97`, right `100`; the `103` leg follows |
| 6 | exactly two percent keeps the gateway count and no flag | supplier `98`: effective completion left `98`, right `100`; exact `102` boundary follows |
| 7 | unknown tokenizer says `none` + `supplier`, never silently recounted | `count_source`: left `null`, right `"supplier"`; gateway counts must stay `null` |
| 8 | streamed and unstreamed copies of one text get one gateway count | unstreamed no-usage row has `0/0`; `gateway_completion_tokens`: left `null`, right `4`; SSE delta fallback is not a tokenizer |
| 9 | pinned assets are hash-verified; verification failure is not served | the deliberately corrupt fixture is served with HTTP `200` and reaches the mock; valid hash control matches, corrupt control mismatches |
| 10 | caller bytes precede recount; row waits for text + supplier usage | first content frame arrives inside `200 ms` while usage is delayed `500 ms`, and no row exists yet; after `[DONE]`, `gateway_completion_tokens`: left `null`, right `2` |
| 11 | quota settle and attributed ledger burn prefer the gateway count | second chat returns `429`: `17 + estimate 6 > 20`; gateway semantics are `14 + 6 = 20`; current burn is `2,550`, not `2,100`, per request |
| 12 | public per-key/per-model gateway share and flags | `GET /api/v1/usage/recount-summary?pool_id=…` returns `404`, expected `200` |
| 13 | public journey: +30% and missing usage both settle on gateway counts | aggregate evidence: effective `13`, expected `10`; cost `2,550`, expected `2,100`; missing usage gives `0/0` and reserve-estimate cost `39,300`; attributed/settled burn `41,850`, expected `4,200` |

**Proposed implementation shape (the Session B contract).** A new in-tree crate `crates/recount` owns deterministic counting and reconciliation, separate from HTTP and SQL: `pub trait Tokenizer { fn count(&self, text: &str) -> u64; }`. A Hugging Face `tokenizers` implementation loads a local `tokenizer.json`; no runtime download exists. Prompt counting sums the text content of the exact forwarded messages (string content and `type=text` parts; roles, image parts and chat templates add zero). Completion counting uses the exact downstream text, with buffered and reassembled SSE paths sharing the same counter. `DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT: i64 = 2` carries the doc sentence "The supplier completion-count mismatch tolerance defaults to two percent." The integer predicate is evaluated in `i128` as `abs(supplier - gateway) * 100 > gateway * 2`: `97/103` flag against `100`, `98/102` do not; any supplier prompt count below the gateway count raises `supplier_prompt_undercount` independently of that tolerance.

**Registry and assets.** `crates/recount/tokenizers.toml` maps `model_id → tokenizer_id → asset_path + asset_sha256`. Session B adds real model entries and a one-shot fetch script into a gitignored asset directory; assets are never large tracked binaries and are never fetched at request time. Loading is lazy per model: the valid fixture model must work while the deliberately corrupt fixture model refuses before upstream, so one bad asset does not prevent unrelated models from loading. Missing registry entries and missing assets use sentence 7's `tokenizer_id=none`, `count_source=supplier`, null gateway counts; a present asset whose bytes fail the pinned hash uses sentence 9's refusal instead. The two `m16-*` registry entries and two small JSON files are test fixtures only; the corrupt entry is intentional and must not be "repaired" in Session B.

**Storage and public API.** Migration `0018_usage_recount.sql` is additive and portable TEXT/BIGINT on SQLite and Postgres. It has four physical columns because the kickoff's third conceptual item is a pair: `count_source TEXT NOT NULL DEFAULT 'supplier'`, `tokenizer_id TEXT NOT NULL DEFAULT 'none'`, nullable `gateway_prompt_tokens BIGINT`, and nullable `gateway_completion_tokens BIGINT`. Existing stored `prompt_tokens`/`completion_tokens` remain the supplier's figures; there is no duplicated effective-count column and no second stored flag truth. Public usage JSON exposes those supplier figures as `supplier_prompt_tokens`/`supplier_completion_tokens`, exposes nullable gateway counts and provenance, derives `recount_flags` from the two counts, and maps its existing `prompt_tokens`/`completion_tokens` to the effective gateway-first count. Quota aggregates and root-pool pricing use the same gateway-first values. `GET /api/v1/usage/recount-summary?pool_id=…` returns `{rows:[{pool_key_id, model, requests, gateway_counted_requests, gateway_counted_share_ppm, flagged_requests}]}` with integer ppm, never floats. The existing `/usage` and `/usage/summary` views remain the dashboard's data source; no dashboard-specific second accounting path is proposed.

**Dependencies (workflow step 10).** Session A itself adds only dev-only `sha2 = "0.10"` for independent fixture-hash assertions. `Cargo.lock` changes exactly one gateway edge to the already locked `sha2 0.10.9`; zero packages or versions are added or moved. Session B proposes `tokenizers = { version = "=0.23.2", default-features = false, features = ["fancy-regex"] }`: Hugging Face maintains it, it is Apache-2.0, and disabling defaults removes `hf-hub`/HTTP, `onig` C bindings, progress bars and the C++ sentencepiece fast path. The remaining audit surface is local tokenizer JSON parsing, model/normalizer/pre-tokenizer code and pure-Rust regex; assets are hash-pinned rather than network-trusted. Resolving that exact feature set against a scratch copy of this workspace's real lock adds **23 name/version pairs and removes none**: 20 new package names (`bit-set`, `bit-vec`, `castaway`, `compact_str`, `daachorse`, `dary_heap`, `derive_builder{,_core,_macro}`, `esaxx-rs`, `fancy-regex`, `macro_rules_attribute{,-proc-macro}`, `monostate{,-impl}`, `rayon-cond`, `spm_precompiled`, `tokenizers`, `unicode-normalization-alignments`, `unicode_categories`) plus additional `darling`, `darling_core`, and `darling_macro` `0.20.11` versions; no existing version moves. The release probe binary is **5,774,280 bytes**, and the same probe validates the committed fixture counts `4/2/3/2` with no network during execution. `tiktoken-rs 0.12.1` (zurawiki, MIT) is deliberately NOT in the first slice: the first supplier target is open-weight Hugging Face models, and embedded OpenAI ranks plus another regex/BPE surface need a separate model requirement and dependency review rather than two tokenizer stacks by default. No proposed external dependency is committed by Session A.

**Test/CI wiring and comment budget.** `.github/workflows/ci.yml` deliberately adds `m16/doctrine-suite` to the push trigger and `--test m16_doctrine` to the gateway binaries step, so the expected RED run is visible rather than silently omitted. The test file has thirteen leading RED comments plus the one required tolerance doc sentence: **14 added comment lines against 1,000+ added test-code lines**, inside the one-per-ten budget. The registry and JSON fixtures carry no narration.

**Known limitations / GO-gate notes.** No production tokenizer implementation, migration, fetch script or real model asset exists yet. RED stops most tests at their first missing field; sentence 13 aggregates both upstream legs so both are observed on main. The test registry's corrupt entry requires lazy per-model loading by design. Existing supplier fields are retained for reconciliation; flags are derived API facts, not a second mutable database flag. Local evidence is SQLite only because `TRIBUTARY_TEST_DATABASE_URL` is unset; dual-DB behavior must be read from CI. No real provider, external network, chain, Docker stack or dashboard change is involved.

**Branch head and pushed-head CI (workflow step 8).** Suite head **`729a7342a5efde1665613739d11b9a6d0b04adc2`** is pushed on `m16/doctrine-suite`, never merged. [CI run 48475135948](https://github.com/Phat1911/Tributary/actions/runs/48475135948) is **EXPECTED RED only in Rust's gateway-binaries step**: `m16_doctrine` reports **0 passed / 13 failed**, every other test binary passes, and the other five jobs (ops CLIs, dashboard, E2E, SDK contract, supply chain) are green. Rust's standing-pins step is skipped after the intended failure. Documentation head **`f4a04621a110c683df60eb30108b4c2e3845de16`** is also pushed; [CI run 48475836613](https://github.com/Phat1911/Tributary/actions/runs/48475836613) has the identical **EXPECTED RED** shape: only the gateway doctrine binary fails `0 / 13`, and the other five jobs are green. The final head is stated in the session report. Main is never pushed by this worker.

**Site restoration (workflow step 13).** Deleted the scratch tokenizer source/build tree and the scratch integrated-lock workspace/metadata: **297,671,478 bytes reclaimed**. Evidence under `target/m16a/` is **7,700,244 bytes**: the local RED/clippy logs and the two approximately 3.8 MB Rust CI logs. The session creates no container, volume, network, external test database, bound public service or background server; localhost mocks end with their test processes. No real-home target directory or fresh toolchain was created.

**Fast jump.** `crates/gateway/tests/m16_doctrine.rs` (all thirteen sentences) · `crates/gateway/tests/fixtures/m16_{word,corrupt}_tokenizer.json` (offline assets) · `crates/recount/tokenizers.toml` (registry contract) · `crates/gateway/Cargo.toml` + `Cargo.lock` (one existing dev-only hash edge) · `.github/workflows/ci.yml` (branch trigger + binary enumeration) · `SPEC.md` §14 M16 (founder approved 2026-12-10, unchecked) · `PLAN.md` (this entry).

### 2026-12-09 — M15 / Session SG1: the spend guard on the operator's actual doors

**Scope and ruling.** Branch `feat/spend-guard` from `dd7ba30`; model Kimi K3.1-Pro. The initial kickoff assumed a gateway prepay sender, but main has none while M10 remains open. The founder clarified the doors: `scripts/devnet-soak/src/bin/m11_sync.rs` (`prepay`, `post_root`, `post_root_multi`) and `scripts/devnet-m11/src/main.rs` (the settlement pipeline's `post_root`). No new sender, chain-program edit, or chain call. SPEC D49/M15 were committed separately at `f0fb2e5`; A-092 records the ambiguity and ruling.

**Implementation.** New in-tree `crates/price`: object-safe `PriceSource`, integer `Prices`, CoinGecko and mock sources, exact decimal-string/JSON-number parsing without floats, a 60-second cache fast path with last-known fallback only through 300 seconds, inclusive ±5,000 ppm enforcement, typed `PegDrift`/`PriceUnavailable`, and enforce-by-default/override modes. Both CLIs decide before key loading, RPC, or instruction construction. Confirmed operations append `{usdc_ppm, sol_ppm, fetched_at, source, mode}` under `spend_guard_operations`. Control serves the same guard/cache at `/api/price-status` and `/api/v1/price-status`; existing agent/org views show the price line and refusal banner. Override without an observation uses zero ppm as an explicit "not observed" sentinel and stamps `source=override`; it never fabricates a price. The dashboard's prepaid balance is a dash, not an invented zero, until M10 supplies a balance API. Manual UI journey: `docs/founder-journey-m15.md`.

**Record choice (original ledger question).** These ops tools never open the SQL ledger; their operation record is `deploy/devnet-m11.json`. Adding SQL metadata would create a second, unrelated record and falsely imply the ops paths post through `SqlLedger`. The shared price crate therefore appends new JSON operations atomically at operation time, leaves every historical entry untouched, and changes no SQL schema or ledger rule. Rule 3 and the rule-7 liability/nightly solvency semantics are unchanged.

**Dependencies (workflow step 10).** The new crate is justified because control and two standalone lockfiles must share one parser/cache/policy rather than copy security code. `chrono`, `serde`, `serde_json`, `thiserror`, `tokio`, and `tempfile` (tests) are existing workspace dependencies; boxed futures avoid `async-trait`. Reqwest transports are injected through the shared crate's small `HttpGet` seam: control reuses its existing 0.12 + rustls client, while both standalone Solana 1.x graphs use their already-pinned 0.11 through `scripts/spend_guard_http.rs`. This is required because 0.12's rustls needs zeroize 1.8+, which cannot co-resolve with curve25519-dalek 3's `<1.4`. No legacy HTTP dependency is present in the main manifest graph or lockfile; the CoinGecko endpoint, authentication, parser and policy are still implemented once in `crates/price`. `cargo-deny` is green. No Solana version, instruction builder, or program dependency changed. The chrono unmaintained-advisory comment now honestly includes M15's UTC evidence use (no code vulnerability is asserted by that advisory).

**Focused verification, 2026-12-09 +07.** M15: **16 passed / 0 failed / 1 ignored** — price 12 + live ignored (inclusive four boundaries, unavailable in both modes, override stamps, 60/300-second cache, fixture/parser, append-only records); control public API 1; devnet-m11 CLI 1; devnet-soak prepay/post-root CLI 2. Full standalone suites also pass their four existing Merkle checks. Dashboard lint/typecheck/build green. `cargo-deny` green. `COINGECKO_API_KEY` was unset, so the explicitly ignored live smoke did not run and no live-API claim is made. Main-workspace fmt and both clippy legs are green. The local full-workspace test attempt was stopped after more than 30 minutes linking the unchanged pool test graph, to preserve the four-hour time-box; this is not a failed-test claim. CI run 48229717410 proved the full dual-DB Rust workspace, dashboard, E2E and SDK green; its ops-only upstream stable inference failure is addressed by pinning that job to the repo's verified 1.99.1, and its legacy-adapter supply-chain failure by removing that adapter from the main graph. The final pushed-head CI verdict is finalized in the SG1 report; logs live under `target/sg1/`.

**Fast jump.** `crates/price/` · `crates/control/src/{lib,error,price}.rs` · `crates/control/tests/price_status.rs` · `scripts/spend_guard_http.rs` · `scripts/devnet-soak/{src/bin/m11_sync.rs,tests/spend_guard_cli.rs}` · `scripts/devnet-m11/{src/main.rs,tests/spend_guard_cli.rs}` · `apps/dashboard/{components/spend-guard.tsx,app/me/page.tsx,app/org/page.tsx,lib/{api,format}.ts}` · `SPEC.md` D49/M15 · `README.md` · `AUDIT.md` A-092 · `.github/workflows/ci.yml` · `docs/founder-journey-m15.md`.

### 2026-12-08 — M11-E / U1 under R15: fixed program migrated; first multi-leaf root paid

**Ruling and fail-closed window.** R15 replaced the impossible same-transaction shape (A-091) with upgrade-only proposal 14 and migration proposal 15, executed back to back. Upgrade execute `2yHPwSuA…` @530,814,831; migration execute `3Q8pBNDx…` @530,815,097. Between the 266 slots, old-size accounts under the new program made every ordinary instruction `AccountDidNotDeserialize`; escrow/bond stayed 150,960/99,040. The runbook requires both proposals created and approved in advance for mainnet, then executed back to back at a quiet time.

**Upgrade/migration.** ProgramData reads 457,805 B (457,760-byte ELF +45), last deployed slot 530,814,831, authority still the vault. Migration simulation succeeded at 20,782 CU and emitted `AccountsMigrated 3/0/0/0` before proposal 15 was created. Post-execution: Pool 274 B, every legacy root 248 B with challenged_at 0, counters 0/0/0, authorities/pause and token balances unchanged.

**First multi-leaf root.** Window 1796731218, root `B9X4EPwz…`, three 100,000-micro-USDC leaves for A, B and the operator; Merkle root `0xdddead…2f85`. Prepay `HBvCfdbh…` @530,815,245; bond top-up `5m9EFULQ…` @530,815,384 (bond 399,040); post `5nvQtsU2…` @530,815,580. Rogue challenge `5qGtDxTc…` landed 45 slots after posting; proposal 16's stands shape simulated at 11,250 CU before create, then executed `jm7avP5V…` @530,815,786. Direct A claim `3gUGaMLn…` @530,815,893 and assisted B claim `2byK12Kz…` @530,815,940 each paid exactly 100,000. Final: paid_out 200,000, escrow 250,960, A/B 100,000 each, ruled_rounds 1, challenged_at 530,815,625, lapse_extension 161.

**A-068 receipt.** Leaf 0's content/proof at phantom index 3 first simulated `Custom(6013)`, then landed `3bbxZUW1…` @530,816,056 as `InvalidProof` / `0x177d`; marker absent, paid_out/escrow/A unchanged. The README's pre-fix paragraph is replaced and the no-multi-leaf rule retired 2026-12-08.

**Verification and site.** All success-path writes were simulated before sending; the intentional failed claim was simulated for its exact refusal before skip-preflight broadcast. No dependency changed in this continuation. Branch CI rides the existing `m11/devnet-upgrade` trigger; the final pushed-head verdict is stated in the session report. Disposable ops build caches are removed at close; keys, toolchains, ELF and small `target/m11e/` logs remain.

**Fast jump.** `scripts/devnet-soak/src/bin/m11_sync.rs` · `docs/devnet-m11.md` Parts 4–5 · `deploy/devnet-m11.json` `upgrade_and_migration`/`multi_leaf` · `README.md` · `AUDIT.md` A-091 · `PLAN.md`.

### 2026-12-08 — M11-E / U1: same-transaction upgrade + migration refused by the runtime

**Scope and outcome.** Branch `m11/devnet-upgrade`, cut from `df52db9` (newer than the required 794a20d floor). The rerun preflight matched every record: index 13 → proposal 14, vault 5,000,000,000 lamports at slot 530,711,103, extension payer 7,475,979,804 at slot 530,711,104, three recorded roots, escrow 150,960 and bond 99,040, expected counters 0/0/0. Gate 0's regenerated IDL is structurally identical; its only non-metadata change removes stale R12 scratch-encoding docs. Buffer `216JYYwPP1fq2N9A2LFSSDALsJuDd6qdN8GEpHfRdKoQ` holds the exact 457,760-byte ELF and has vault authority (`54KykjoX…` @530,721,777). ProgramData was extended +65,536 B (`3drETPiX…` @530,721,935) before the larger upgrade.

**Stop condition.** The exact vault-paid `[Upgrade, migrate_v1]` simulation succeeded at instruction 0 and failed at instruction 1 with `UnsupportedProgramId` / `Program is not deployed` (2,370 CU). An upgraded program cannot be invoked later in that same transaction and slot. Proposal 14 was NOT created; proposal 15 and the multi-leaf flow were not attempted. At slot 530,728,919 the multisig index was still 13; Pool/roots remained 234/219 B. A-091 records the fail-closed deployment-design incompatibility. Any split or different order needs a director/founder ruling; nothing was retried blindly.

**Ops implementation.** `m11_sync` now enumerates all 219-byte roots with explicit Base64/dataSize filtering, refuses unknown/missing/duplicate roots, simulates the vault's inner sequence before proposal creation, wires `expire_root`, and carries the three-leaf tree, direct/assisted claims and phantom-index refusal builders. These commands were compiled and the proposal-14 simulation was exercised; the money-moving multi-leaf commands were not run on chain.

**Dependencies (workflow step 10).** Gate 0's `idl-build` feature adds six compile-time TOML support packages to `Cargo.lock` (`cargo_toml`, `serde_spanned`, `toml`, `toml_datetime`, `toml_writer`, `winnow`), required by Anchor 1.2.2's own feature; no program dependency version moved. `solana-account-decoder =1.18.26` becomes a direct ops dependency solely for explicit Base64 RPC enumeration; it was already in the standalone lock lattice through `solana-client`, whose version is unchanged.

**Verification and CI.** SBF build green in 1m51s; release ops client builds green; buffer body hash independently equals the ELF. Branch CI rides the deliberate `m11/devnet-upgrade` push trigger, as earlier worker branches did. The pushed-head verdict is stated in the session report; local results never substitute for it.

**Site restoration.** Gate 0's CLI installation and duplicate IDL were deleted: **33,595,446 bytes reclaimed**. Small evidence logs remain under `target/m11e/`; keypairs remain unprinted under the two gitignored key directories. No container, volume, network, service or mainnet call was created or touched.

**Fast jump.** `programs/pool/{Anchor.toml,Cargo.toml,idl/pool.json}` · `Cargo.lock` · `scripts/devnet-soak/{Cargo.toml,Cargo.lock,src/bin/m11_sync.rs}` · `.github/workflows/ci.yml` · `docs/devnet-m11.md` Part 4 · `deploy/devnet-m11.json` `upgrade_and_migration` and `multi_leaf` · `AUDIT.md` A-091 · `PLAN.md`.

### 2026-12-08 — M11-D4c: the A-090 line (R14)

**Session D4c.** Merged sentence 38 at `ad0f4d6` (merge `a20f201`), preserving both PLAN entries. In `migrate_v1`, a legacy root whose status is `Challenged` now receives `challenged_at = now`, the same migration slot read by the one clock; every other legacy root keeps zero. The teaching comment records that legacy bytes lacked the challenge slot and R14 preserves a later stands ruling's full grace. No other field, assertion or IDL shape changed. Verification, pushed head and CI verdict are recorded in the session report. Sentence 30's original unconditional zero pin contradicted A4d's new conditional Challenged pin; with the founder's explicit authorization it now asserts migration-slot equality for Challenged and zero for every other status, in the separate required test commit. The director records this as an A4d miss.
### 2026-12-07 — M11-C4: the third round re-attacked on `m11/audit-c4` (doctrine-suite Session C, step 14; model GLM 5.4)

**Scope.** Branch `m11/audit-c4`, cut from `origin/m11/fix3` `0cd55eb` (the D4/D4b implementation `a6f6dd3`; ELF sha256 `d971329e…`). Product code untouched. One file gained tests — `programs/pool/tests/m11_audit_c.rs`: one `poc_c4_*` (asserts the flaw), eight `clean_c4_*` and one `obs_c4_*`, all green on this ELF — and the CI push trigger gained this branch (the C, C2, C3 precedent). The 22 ignores are unchanged; no dependency changed; DIRECTOR.md and SPEC.md untouched; no chain call, docker change or key material.

**Findings by severity.** HIGH none · **MED 1 — A-090** (a root that is `Challenged` at upgrade time loses its STANDS ruling in `migrate_v1`: the migration writes `challenged_at = 0` and the stands branch requires it positive, so an honest root can only be ruled FALSE — A-085's shape at the upgrade moment only; devnet has no pending challenge today) · LOW none. Observations: R12 counts wall slots across a pause (AG note); the omission window of an incomplete migration (A-087 leg B's refund half — a runbook line); IDL and ops-script gaps (AL). **The freeze sentence is NOT issued: A-090 blocks it until the founder rules** — fix it, or accept it with the runbook line "rule every pending challenge before the upgrade".

**Attack list, attempted clean.** AF R10's rounds (the cap, the last-ruled guard across rotations, window before rounds, no wrap) · AG the one clock (a pause inside a challenge, at the effective end, two back to back; overflow by reading) · AH R12's field (a zero interval, a 1,000-slot interval, the exact lapse boundary, no window moved) · AI R13's release (one release, no ruling after the window, a zero total refused at posting) · AJ the migration (a non-admin, 231- and 240-byte roots and Pool, a duplicate on the rerun, a wrong count for a final root, rent to the lamport, the event counters, a zero-total legacy root) · AK events (one per change, none for a no-op) · AL the IDL (a structural match) and the ops clients (both compile `--locked`) · AM the original surface (22 ignored PoCs red at their exploit steps). Not attempted: mutants (A-088's recursion by reading only), the Squads vote, any chain call, running the ops clients.

**Mapping check (Part 2.1).** 22/22 verified by reading each ignored PoC against its sentence and by running all 22 with `--ignored` — each red at its exploit step with the fix's own refusal. The list is in AUDIT.md's C4 block.

**IDL check (AL).** 17 instructions, 16 events, 27 errors, six types and two enums match the Rust source; `lapse_extension` is the LAST `SettlementRoot` field, `i64`, documented as in `settlement.rs`, and the file is canonical JSON. Two cosmetic generator nits are recorded in AUDIT.md.

**D4b check (Part 2.2).** `clean_c4_d4b_paused_before_challenged_at_and_ruled_slash_keep_one_meaning_on_every_path` reads the three fields typed and at their raw offsets on posting, challenge, stands, a second challenge, false, the slash, expiry and migration: one meaning on every path.

**Test results (local; a fresh SBF build before every run).** Doctrine **37/37**; the audit file **32 green / 0 red / 22 ignored** (it was 22 / 22); the full pool set **111 green / 0 red / 22 ignored**; `cargo fmt --all --check`, pool clippy (`--all-targets -D warnings`) and workspace clippy green.

**Branch head and CI verdict (workflow step 8).** Tests at `4c50669`; the pushed head is the documentation commit that follows `4c50669` on `m11/audit-c4` (a head cannot carry its own SHA), never merged; `main` was not pushed. CI on the pushed head: **stated in the session report** — the branch rides the push trigger, so the run exists for every head pushed.

**Known limitations.** No mutants were built; no chain calls; the ops clients were compiled, not run. The A-090 rating is the auditor's — MED by AUDIT.md's table (a failing invariant with a workaround) — and is the founder's/director's to confirm or to lower given devnet's state (no pending challenge). The omission window is a runbook matter, not fixable by code without a root registry.

**Site restoration (workflow step 13).** Deleted the two scratch ops-client target dirs under `target/c4/` (6,242,562,082 bytes) and the seven draft files (116,382 bytes): **6,242,678,464 bytes reclaimed**. `target/home` was NOT touched: it is the repo's pre-existing SBF toolchain cache (27,867 files, every one older than this session; this session wrote none — checked by mtime), so it is not this session's to delete. Evidence stays under gitignored `target/c4/` (6.0 MB: the build, test, ignored-PoC, clippy and ops-build logs and the two loop scripts). No container, volume, network, bound service or chain call was created; no real-home write.

**Fast jump.** `programs/pool/tests/m11_audit_c.rs` (the C4 section at the end of the file) · `AUDIT.md` (the A-085..A-088 statuses, A-090, the "C4 observations" block) · `.github/workflows/ci.yml` (the branch trigger) · `PLAN.md`.

### 2026-12-07 — M11-D4b: R12 gets its own field (doctrine-suite Session B continuation; model Kimi K3.1-Pro)

**Scope.** Merged `origin/m11/fix3-suite-b` (`218c8b3`) as `5b6e49a`, keeping both PLAN entries. Replaced D4's dual encoding without changing an assertion. SPEC D48's separate amendment is `a8cfce3`.

**Restored field meanings and layout.** `SettlementRoot` is **248 bytes** (`INIT_SPACE = 240`). `paused_before` is the posting-time pause-history snapshot and never changes afterwards; `challenged_at` is always the latest challenge's slot (zero before any challenge); `ruled_slash` is always the exact ruled slash (zero until false); **`lapse_extension: i64`@240** is exclusively the cumulative slots challenges spent pending before stands rulings. `ruled_rounds`@231 remains the stands count.

**Behavior.** Posting and legacy migration initialize `lapse_extension = 0`; legacy roots migrate directly to 248 and final-size migration skips 248-byte roots. Challenge writes only `challenged_at` for R12. Stands performs checked `lapse_extension += ruling_slot − challenged_at` and increments `ruled_rounds`; it touches neither `paused_before` nor `challenged_at`. `effective_window_end` contains no R12 term, while expiry computes effective end + grace + `lapse_extension`. The dual-encoding helper and scratch comments are removed. IDL and the ops read-back mirror carry the field; audit fixture sizes/constructors follow mechanically.

**Verification.** CI Rust is **GREEN** on implementation `a6f6dd3`: doctrine **37/37**, audit **22 green / 22 ignored**, fmt and both clippy legs green. Local `cargo check`, fresh SBF build, fmt and pool clippy are green; redundant local test relinks were stopped for the time-box. `serde_json` 1.0.154 → 1.0.157 in `Cargo.lock` fixes RUSTSEC-2026-0649/0650 without manifest changes (workflow step 10). The IDL field/docs delta is JSON-validated; the generator was interrupted at the time-box and its scratch tree removed.

**Push and CI.** Implementation `a6f6dd3` is pushed; CI run [47821559750](https://github.com/Phat1911/Tributary/actions/runs/47821559750) is green except Supply chain on the two newly published serde_json advisories. Lock fix `6233116` and the final head are pushed; final verdict is stated in the report.

**Site restoration.** Deleted the incomplete IDL build tree, failed-install scratch and dangling v1.57 symlink: **2,023,990,019 bytes reclaimed**. The pre-existing v1.54 SBF toolchain remains. Evidence stays under `target/d4b/`; no real-home write. No chain call, docker change, dependency change or DIRECTOR.md edit.

### 2026-12-07 — M11-D4: the third round implemented to green (doctrine-suite Session B, step 14; model Kimi K3.1-Pro)

**Scope and commits.** Branch `m11/fix3`, cut from `origin/m11/fix3-suite` `29977f7494571b6d271435c9a3bb7832f537a2db`. The implementation is `fafd9c0` (program, the two mechanical builder migrations, generated IDL, offline ops clients and this branch's CI trigger). The founder separately authorized exactly seven C3 retirements after the fixed ELF made their old exploit/observation assertions false; those seven ignore lines alone are `08b54ee` (`test(pool): retire the C3 tests superseded by D4`). SPEC D48 is the separate `ffbc579`. No dependency changed; DIRECTOR.md was not touched; no devnet/mainnet call or docker change occurred.

**What changed per sentence.**
| # | Implementation |
|---|---|
| 26 | Removed the marker account and its seed/type/accounts. Challenge checks effective window before both the last-challenger guard and `ruled_rounds >= 3`; every stands ruling increments the checked byte. Four-account challenge and five-account ruling shapes are used throughout. |
| 27 | `effective_window_end(pool, root, now)` adds completed pauses after posting plus `now − paused_at` while paused. Challenge uses the declared clock, claims still refuse `Paused`, and fresh roots carry zero `ruled_rounds`/`challenged_at`. |
| 28 | `expire_root` refuses `Paused` before status, then requires the one effective end plus `CLAIM_GRACE_SLOTS` and the R12 extension; terminal status and both counter releases remain exact. |
| 29 | Aggregate bond and unreserved-vault checks remain intact; fully paid roots no longer consume bond capacity. |
| 30 | Migration rejects duplicate root keys with `ConstraintRaw` before writes, goes 234/219 → 274/240, validates every root and clock, excludes fully paid roots from `live_declared`, and on reruns adds only legacy-size roots while skipping final roots byte-for-byte. An all-final rerun changes no account and emits `AccountsMigrated` with current counters. |
| 31 | Each challenge records its slot; each stands ruling adds the checked pending interval to a cumulative lapse extension. Claims/challenges do NOT inherit it; expiry adds it after grace. |
| 32 | The completing claim subtracts the root's declared total from `live_declared`; false ruling and expiry skip that release when the root was already fully paid, preventing double subtraction. |
| 33 | Pause while paused and resume while active return successfully with no event and no state mutation. Real toggles still emit once and pause history books once. |
| 34–36 | The expiry, false-ruling and pre-post-pause pins remain green; no regression assertion changed. |

**Final layout and R12 storage choice.** Pool is unchanged at **274** bytes. SettlementRoot is **240** bytes: `leaf_count`@219, signed `paused_before`@223, `ruled_rounds`@231, `challenged_at`@232. A ruling creates no account. R12 uses the existing fields rather than adding one: while challenged, `challenged_at` is the actual challenge slot and the otherwise-zero `ruled_slash` temporarily carries the previous cumulative extension; at stands, `extension = previous + (ruling_slot − challenged_at)`, `paused_before` decreases by the new pending interval, `challenged_at = extension + 1` (positive even for a same-slot ruling), and `ruled_slash` returns to zero. The window reader subtracts the decoded extension, while expiry adds it back after grace. A false ruling overwrites the scratch value with the terminal slash. All conversions, additions and subtractions are checked. This explicit encoding is called out for C4 review; it preserves the 240-byte pin and makes repeated stands cumulative without extending claim/challenge time.

**Authorized test-file edits and call-site counts.** In `tests/common`, the public builders were already R10-shaped; D4 removed the two unused `_challenger`/`_payer` parameters and removed `addrs::ruled`. In the doctrine fixture, three private legacy wrappers (`challenge_ix`, `resolve_ix`, `resolve_false_ix`) now call the public final builders, two direct `resolve_challenge` expressions dropped the obsolete arguments, and the legacy R9 wrapper was deleted. In `m11_audit_c.rs`, six public ruling-builder calls dropped those arguments; five `addrs::ruled` calls plus one direct program-seed reference moved to the file's local `b"ruled"` helper. Two fixture constructors gained zero values for the two appended root fields and the C3 final-size constant moved 231 → 240, mechanically matching the program. No assertion expression was edited.

**Seven C3 retires, exactly (separate commit `08b54ee`; every assertion byte-identical and all fifteen older ignores untouched):**
- `poc_c3_a085_med_a_prefunded_marker_pda_makes_a_stands_ruling_impossible_so_one_key_freezes_a_root_for_good` → sentence **26**.
- `clean_c3_z_the_marker_rent_payer_can_only_fund_the_marker_or_fail_its_own_transaction` → sentence **26**.
- `poc_c3_a086_med_r8_freezes_the_window_end_but_not_the_clock_so_a_root_expires_during_a_pause` → sentence **28** (sentence 27 also covers its challenge leg).
- `poc_c3_a087_low_migrate_v1_trusts_its_root_list_a_duplicate_double_reserves_and_an_omitted_root_is_bricked` → sentence **30**.
- `obs_c3_x_a_challenge_one_slot_before_the_effective_end_outlives_the_lapse_and_a_late_stands_ruling_is_at_once_expirable` → sentence **31**.
- `obs_c3_y_a_fully_paid_root_holds_its_declared_total_against_the_bond_until_it_expires` → sentence **32**.
- `obs_c3_w_a_no_op_toggle_emits_an_event_but_changes_no_byte_and_a_pause_at_the_effective_end_reopens_no_window` → sentence **33**.

**IDL and offline ops clients.** `programs/pool/idl/pool.json` was generated, never hand-written, with Anchor CLI 1.2.2 from a minimal scratch workspace using the documented `idl-build` feature. Validation: 17 instructions, 16 events, 27 errors, four/five dispute accounts, both appended root fields and no `RuledChallenger`. `devnet-m11` and `m11_sync` mirror the one clock including an in-progress pause and now build `expire_root` and `migrate_v1`; the latter rejects duplicate windows before any chain call. Both standalone crates compile `--locked`. The Merkle recipe in `scripts/devnet-m11/src/merkle.rs` is unchanged.

**Local verification.** Fresh SBF before every pool run. Doctrine **36/36**; audit **22 green / 0 red / 22 ignored**; full pool **100 green / 0 red / 22 ignored** = unit 9, adversarial 20, audit_session_c 9, journey 4, doctrine 36, audit_c 22. Both standalone ops clients compile `--locked`. The CI-equivalent workspace/gateway/standing-pin run is recorded in the final report. Both CI clippy legs are green (`--workspace --all-targets -D warnings` and gateway `geoip`). Dashboard lint, typecheck, production build and static export are green locally; CI's frozen-lockfile install and browser E2E are green on the pushed implementation head. Local green never substitutes for the pushed-head CI verdict.

**Branch head and CI verdict (workflow step 8).** Implementation/retirement head **`08b54ee0c714828cfddb81daaaa4fc19b36d75d2`** is **pushed** on `m11/fix3`, never merged; `main` was not pushed. CI run [47772583960](https://github.com/Phat1911/Tributary/actions/runs/47772583960) on that exact head: **GREEN — 5/5 jobs** (Rust including SBF/fmt/both clippy/workspace/gateway/standing pins, Dashboard, Dashboard E2E, OpenAI SDK contract, Supply chain). The later documentation head and its verdict are stated in the session report.

**Known limitations.** No migration or upgrade was executed on chain; devnet remains for a later session. Window/grace remain demo constants and must be governed before mainnet. A paused legacy Pool still refuses migration because no historical pause start can be invented. The ops scripts' existing one-leaf/canonical-ATA and nonzero-slash policies are unchanged. C4 must review the R12 field encoding and all seven ignore mappings.

**Site restoration (workflow step 13).** Deleted the IDL scratch workspace, the session-installed Anchor 1.2.2 files and platform-tools v1.57, the intermediate audit source/duplicate IDL, and the disposable `/tmp` dashboard home. **5,255,233,744 bytes reclaimed** on the D-drive workspace; retained evidence under `target/d4/` is **7.9 MB**. The pre-existing v1.54 SBF toolchain, ops caches, protected stacks and demo assets remain. No container, volume, network, bound service or chain call was created; no C-drive or real-home target/cache was written. An unrelated tracked demo HTML deletion observed during close was restored and the final worktree is clean after this documentation commit. Evidence logs remain small under gitignored `target/d4/`; nothing was installed into the real home directory.

**Fast jump.** `programs/pool/src/{lib,settlement,state,errors}.rs` · `programs/pool/tests/{common/mod.rs,m11_doctrine.rs,m11_audit_c.rs}` · `programs/pool/idl/pool.json` · `scripts/devnet-m11/src/main.rs` · `scripts/devnet-soak/src/bin/m11_sync.rs` · `SPEC.md` D48 · `AUDIT.md` A-085..A-088 · `.github/workflows/ci.yml` · `PLAN.md`.
### 2026-12-08 — M11-A4d: one sentence for A-090 (doctrine-suite Session A, step 14; model MiniMax-M4)

**Scope and boundary.** Branch `m11/fix3-suite-b` (head `218c8b3` → `4ede169`). One new sentence plus one assertion in `programs/pool/tests/m11_doctrine.rs`; no product code, no `DIRECTOR.md`, no `m11_audit_c.rs`, no dependency.

**The ruling (R14, 2026-12-08).** `migrate_v1` stamps `challenged_at` = the slot it ran in for a legacy root whose status is `Challenged`; a stands ruling on that root then lands, and `lapse_extension` equals `ruling_slot - the migration slot`.

**The edits.** (1) New sentence 38, `a_legacy_challenged_root_can_still_be_ruled_stands_after_the_migration`: plant a legacy Active root and the legacy pool, re-plant it as `Challenged` in the legacy bytes (status/challenger/evidence — a real `challenge` cannot run against a 219-byte root; the C4 PoC's `c4_challenge_legacy` shape), run `migrate_v1`, then rule stands: the ruling lands, `challenged_at` reads the migration slot, `lapse_extension` = ruling slot minus migration slot, the depositor's leaf pays after the effective end, and `expire_root` refuses `ChallengeWindowOpen` until effective end + grace + the extension. (2) Sentence 30 gains one assertion: its migrated `Challenged` root's `challenged_at` equals the migration slot (read from the Clock sysvar through a new `clock_slot` helper). Two private helpers were added with them: `clock_slot` and `challenge_legacy_root`.

**Run against the `m11/fix3` program at `0cd55eb` (ELF `d971329e…`, built in a scratch worktree):** doctrine **36 passed / 2 failed**.

| # | Verdict on `m11/fix3` `0cd55eb` | Reason |
|---|---|---|
| 38 | **RED (stated)** | `the multisig rules the migrated root STANDS` must land — custom program error `0x177a` = 6010 `Overflow`: the migration leaves `challenged_at = 0` and the stands branch opens with `require!(root.challenged_at > 0, Overflow)` (A-090) |
| 30 | **RED (new assertion)** | `a migrated Challenged root's challenged_at is the migration slot` — left 0, right 1 |
| 36, 37, 26–35, 1–25, 29 | GREEN | D4b stores R12 in `lapse_extension`, so the A4c sentences now pass |

`cargo fmt -p pool -- --check` and `cargo clippy -p pool --all-targets -- -D warnings` are clean.

**Branch head and CI verdict (workflow step 8).** Head **`4ede169`** is **pushed** on `m11/fix3-suite-b`. **This suite branch has no CI trigger** (it is in neither `ci.yml`'s push list nor an open PR), so it carries no CI verdict of its own; the verdict for this round is carried by Session D4c's branch. The local run above is against the `m11/fix3` ELF and does not substitute for it.

**Site restoration (workflow step 13).** One scratch worktree (`target/a4d/fix3`) and its SBF build tree were created for the `m11/fix3` ELF and removed afterwards; `target/a4d/doctrine-d4b.log` stays as evidence. Bytes reclaimed are stated in the session report.

**Fast jump.** `programs/pool/tests/m11_doctrine.rs` (sentences 30, 38; `clock_slot`, `challenge_legacy_root`) · `PLAN.md` (this entry). No other tracked file changed.

### 2026-12-07 — M11-A4c: one field for R12 (doctrine-suite Session A, step 14; model MiniMax-M4)

**Scope and boundary.** Branch `m11/fix3-suite-b`, cut from `origin/m11/fix3-suite` `29977f7` (the A4b head). Three edits to `programs/pool/tests/m11_doctrine.rs`, nothing else: no product code, no `DIRECTOR.md`, no `m11_audit_c.rs`, no dependency.

**The ruling (director, under R12).** The extension gets its own field: final `SettlementRoot` = **248** bytes — `ruled_rounds: u8` at 231, `challenged_at: i64` at 232, `lapse_extension: i64` at 240. `paused_before` never changes after posting; `challenged_at` is always a slot; `ruled_slash` is always a slash.

**The edits.** (1) Sentences 27 and 30: every root-size and offset assertion moves 240 → 248 (plus `lapse_extension = 0` after posting / after migration); sentence 31 now walks TWO rounds and asserts `lapse_extension` at offset 240 — 0 after posting, `ruling_slot - challenged_at` after the first stands ruling, the SUM of both pending intervals after the second. (2) New sentence 37 (pure): a root's three fields keep one meaning across a stands ruling. (3) Sentence 36 gains one assertion: after a stands ruling the pin's `paused_before` is unchanged (the ruling is five slots after the challenge, so the pending interval is not zero). **One change beyond the three named:** sentence 26's root-size assertion also moved 240 → 248, because the ruling abolishes the 240-byte root and leaving it would make sentence 26 red on a correct implementation.

**Run against the `m11/fix3` program (`83e0597`, ELF `fe3fa6dd…`, built in a scratch worktree):** doctrine **31 passed / 6 failed**.

| # | Verdict on `m11/fix3` | Reason |
|---|---|---|
| 36 | **RED (stated)** | `paused_before` reads 994 after the stands ruling, expected 1,000 (D4 subtracts the 6 pending slots from the snapshot) |
| 37 | **RED (stated)** | `paused_before` reads 980, expected 1,000; `challenged_at` would read 21 instead of the challenge's slot; `ruled_slash` reads 0 as required |
| 26, 27, 30, 31 | **RED (layout)** | the root is 240 bytes, expected 248 — `lapse_extension` does not exist in `m11/fix3`; this is the direct consequence of the ruling and needs a follow-up implementation |
| 28, 32, 33, 34, 35, 1–25, 29 | GREEN | unchanged |

`cargo fmt -p pool -- --check` and `cargo clippy -p pool --all-targets -- -D warnings` are clean.

**Branch head and CI verdict (workflow step 8).** Head **`ada8716`** is **pushed** on `m11/fix3-suite-b`; draft PR [#14](https://github.com/Phat1911/Tributary/pull/14) is unmerged. CI verdict is stated in the session report; CI runs main's program (231-byte root), so its Rust job is red on the whole suite, as on every doctrine-suite branch.

**Site restoration (workflow step 13).** One scratch worktree (`target/a4c/fix3`) and its SBF build tree were created to build the `m11/fix3` ELF and were removed afterwards; evidence log `target/a4c/doctrine-d4.log` stays. Bytes reclaimed are stated in the session report. No container, port, chain call or home-directory write.

**Fast jump.** `programs/pool/tests/m11_doctrine.rs` (sentences 26, 27, 30, 31, 36, 37) · `PLAN.md` (this entry). No other tracked file changed.

### 2026-12-06 — M11-A4: the third round as failing tests (doctrine-suite Session A, step 14; model MiniMax-M4)

**Scope and boundary.** Branch `m11/fix3-suite`, cut from `origin/main` `fbf72bb` (the R10–R13 rulings). Session A4 wrote doctrine sentences and test scaffolding only: no handler, state layout, Merkle helper, SPEC, AUDIT or DIRECTOR file was edited, and `m11_audit_c.rs` is byte-identical. `tests/common` reverts the two R9 account shapes. No dependency changed; no chain call; no docker change; nothing written to the home directory.

**Sentences and observed main verdicts.** Each test's leading comment carries its ruling and its `RED on main at fbf72bb` reason; the replaced sentence's text stays in the doc comment as history.

| # | Finding / ruling | Executable sentence (test name) | Observed on current main |
|---|---|---|---|
| 26 | A-085 / R10 | `three_stands_rulings_admit_a_roots_disputes_and_a_fourth_challenge_by_any_key_refuses` | **RED (first failure unchanged):** the R10 four-account challenge is refused with Anchor 3005 `AccountNotEnoughKeys` (main still declares the R9 marker account); the root is 231 bytes; a fourth challenge by a fresh key LANDS after three stands rulings. A4b added the late leg with the ruled check order — window before rounds — which main already satisfies |
| 27 | A-086 / R11 | `one_clock_counts_the_pause_in_progress_so_a_challenge_lands_while_paused` | **RED:** the root is 231 bytes, expected 240 (`ruled_rounds` at 231 and `challenged_at` at 232 do not exist). Probed on the R9 shape: the challenge during the pause refuses 6016 `ChallengeWindowClosed` (the A-086 gap) |
| 28 | A-086 / R11 | `expire_root_refuses_paused_during_a_long_pause_and_lapses_only_at_the_effective_end` | **RED:** `expire_root` during the pause LANDS (no pause gate) instead of refusing `Paused` |
| 30 | A-084 + A-087 | `migrate_v1_reallocs_devnet_legacy_accounts_and_recomputes_counters_from_roots` | **RED:** the root migrates to 231 bytes, not 240; `live_declared` reads 10, not 9. Probed past that leg: a list naming the SAME root twice LANDS and double-counts it; the rerun over a mix of final-size and legacy-size roots refuses Anchor 3003, so an incomplete first call cannot be finished |
| 31 | R12 (the fuse) | `a_stands_ruling_extends_the_lapse_by_the_slots_its_challenge_was_pending` | **RED:** the R10 challenge shape is refused with Anchor 3005. Probed on the R9 shape: after the stands ruling `expire_root` LANDS at once (C3 observation X) |
| 32 | R13 | `a_fully_paid_root_releases_its_declared_total_from_live_declared_at_once` | **RED:** `live_declared` stays 10 USDC after the last leaf pays, so the next root would refuse `BondBelowRoot` |
| 33 | pure fix (C3 obs. W) | `a_no_op_pause_and_a_no_op_resume_change_no_byte_and_emit_no_event` | **RED:** the no-op pause emits one `PauseToggled` |
| 34 | A-088 pin 1 (mutant m7) | `expiry_frees_the_declared_bond_capacity_for_the_next_root` | **GREEN BY DESIGN** |
| 35 | A-088 pin 2 (mutant m8) | `a_false_ruling_frees_the_declared_bond_capacity_for_the_next_root` | **GREEN BY DESIGN** |
| 36 | A-088 pin 3 (mutant m9) | `a_pause_completed_before_posting_does_not_extend_the_new_roots_window` | **GREEN BY DESIGN** |

**Final layout the sentences assume (D4 implements it; the migration goes devnet-legacy → this one).** `SettlementRoot` 231 → **240** bytes: append `ruled_rounds: u8` at offset 231 (incremented by every stands ruling; at three the root is final) and `challenged_at: i64` at offset 232 (0 until challenged). `Pool` unchanged at **274**. `RuledChallenger` and `SEED_RULED` are removed from the program; `challenge` is pool/challenger/root/clock (four accounts) and `resolve_challenge` is pool/admin/root/bond/victim token account (five) — no marker, no rent payer, no system program. R11's one clock: `effective_end = posted_at + CHALLENGE_WINDOW_SLOTS + (total_paused_slots - paused_before) + (if paused: now - paused_at)`; `expire_root` refuses `Paused`. R12: a stands ruling extends the lapse by `ruling_slot - challenged_at`. R13: `live_declared` releases a root's declared total the moment `paid_out == total_payout`, **and the migration's recomputation excludes a fully paid root** (founder ruling 2026-12-07). R10's check order (same ruling): the challenge WINDOW is checked before the ROUNDS — after the effective end every key refuses `ChallengeWindowClosed` whether the root is final or not; before the end, at three rounds, every key refuses `ChallengeAlreadyRuled`. Migration: a duplicated root in the list refuses with Anchor `ConstraintRaw` (2003) and writes nothing; the rerun migrates 219-byte roots and skips 240-byte ones byte-for-byte.

**Which sentence uses which builder (D4's mechanical switch list).** The public builders in `tests/common` (`ixs::challenge`, `ixs::resolve_challenge`) now emit the R10 shape and are used by every R10 leg: **26, 27, 31**. The unchanged sentences that merely walk a dispute (**1–25, 29, 34–36**) use the doctrine suite's private legacy R9 wrapper (`Fixture::challenge_ix` / `resolve_ix` / `resolve_false_ix` → `legacy_resolve_for`), documented in one comment as "legacy R9 shape, kept green until D4; D4 is authorized to switch these call sites to the public builders". Sentences **28, 30, 32, 33** need no dispute instruction at all.

**Local verification.** Fresh in-repo SBF build (ELF sha256 `7552b27d…`, main's), then the full pool run: doctrine **29 green / 7 intended RED**; unit 9/9; adversarial 20/20; audit_session_c 9/9; journey 4/4; **m11_audit_c 8 green / 21 failed / 15 ignored** — every one of those 21 walks a challenge or a ruling through the reverted public builders and dies with Anchor 3005, which is the founder-accepted consequence of the reverted shapes while main's program still declares the R9 accounts (the file is untouched and D4 clears it). `cargo fmt -p pool -- --check` and `cargo clippy -p pool --all-targets -- -D warnings` are clean.

**Branch head and CI verdict (workflow step 8).** A4b head **`350e9d506bf2626fb89a0dcd14a731f5ef4752df`** (the two amendments below, on top of the director's `a5f62fe`) is **pushed** on `m11/fix3-suite`; draft PR [#13](https://github.com/Phat1911/Tributary/pull/13) is unmerged. CI run [47740832293](https://github.com/Phat1911/Tributary/actions/runs/47740832293) on that exact head: **EXPECTED RED** — only the Rust job's Test step fails (doctrine 29 passed / 7 failed, audit_c 8/21, unchanged from A4); SBF build, Format, both Clippy legs, Dashboard, Dashboard E2E, OpenAI SDK contract and Supply chain are green. The original A4 suite head `d42ae56edcba4356a0b8575ae960e1f1856832ea` is **pushed** on `m11/fix3-suite`; draft PR [#13](https://github.com/Phat1911/Tributary/pull/13) is unmerged and `origin/main` remains `fbf72bb`. CI run [47653662397](https://github.com/Phat1911/Tributary/actions/runs/47653662397) on that exact head: **EXPECTED RED** — only the Rust job's Test step fails (doctrine 29/7 and audit_c 8/21, as above); SBF build, Format, both Clippy legs, Dashboard, Dashboard E2E, OpenAI SDK contract and Supply chain are green. The Rust job's later gateway-binary and standing-pin steps are skipped after that intentional failure, as on earlier doctrine branches. The PLAN-only follow-up head and its verdict are stated in the session report.

**Known limitations / GO-gate notes.** RED stops each test at its first missing behavior; later legs are reviewed but execute only under D4. **A4b (2026-12-07) closed the four open questions:** (1) R13 reaches the migration — sentence 30 now reads `live_declared = 9 USDC` after `migrate_v1` (Active 5 + Challenged 4, the fully paid Active window 82 excluded), 4 USDC after window 77's last leaf pays, then a 7-USDC post refuses `BondBelowRoot` (4 + 7 = 11) and a 6-USDC post lands (4 + 6 = 10); the vault room those two legs need comes from one added renter prepay, so the BOND is the only thing they test; (2) sentence 26 gained its late-challenge leg under the ruled check order (window before rounds), including a never-ruled sibling root for the "final or not" half; (3) `SEED_RULED`: D4 removes the constant and gives the audit file its own copy — `tests/common`'s `ruled` helper and the legacy wrapper are unchanged; (4) `ConstraintRaw` (2003) for a duplicated root is accepted. Remaining note: the two post legs are ordered 7-refuses-then-6-lands so both are measured against the same 4-USDC base, as the ruling's arithmetic states. No product logic was implemented, no IDL regenerated, no devnet/mainnet call made.

**Site restoration (workflow step 13).** No container, volume, network, database, bound port, docker-stack change, background service or chain call was created; no scratch worktree, mutant build tree or second toolchain was created. Two throwaway test files (`tests/zz_scratch.rs`, `tests/zz_probe.rs`) and four `/tmp` scratch texts were created and deleted; evidence logs stay in gitignored `target/a4/` (76 KB). Bytes reclaimed: reported in the session report.

**Fast jump.** `programs/pool/tests/m11_doctrine.rs` (sentences 26–36, the legacy R9 wrapper, the `legacy_marker` helper) · `programs/pool/tests/common/mod.rs` (`challenge` and `resolve_challenge` reverted to the R10 shape; `addrs::ruled` kept for the untouched audit file) · `PLAN.md` (this entry and its status bullet). No other tracked file changed.

### 2026-12-06 — M11-C3: the second round re-attacked (doctrine-suite Session C, step 14 — persona: web3 smart-contract security auditor + payment-fraud specialist; model GLM 5.4, not Session D2's)

**Scope and boundary.** Branch `m11/audit-c3`, cut from `origin/main` `2184bb1` (the fd41896 second round, merged by PR #11). A fresh context attacked what D2 added — R7 (`expire_root`, the two posting limits), R8 (the pause offset), R9 (the ruled-challenger marker) and `migrate_v1` — and the audit file itself. Read first, in full: the D2 program diff (834 lines), the D2 ops-script diff (341 lines), doctrine sentences 1–30, the audit file with its fifteen ignored PoCs, A-078..A-084, D45–D47, the founder's rulings R1–R9, the `b75cf0c` fixture follow-up. Rules honored: no product code edited (`programs/pool/src` byte-identical to `2184bb1`; the rebuilt ELF has main's sha256 `7552b27d…`); `DIRECTOR.md` and `SPEC.md` untouched; no existing test, assertion or `#[ignore]` edited — the audit file grew by ONE appended hunk (additions only); no chain call, no docker change, nothing in the home directory.

**Findings — 4: 3 MED, 1 LOW** (rows A-085..A-088 in `AUDIT.md`; PoCs in `programs/pool/tests/m11_audit_c.rs`, each green while its flaw reproduces on the real ELF):
- **A-085 (MED — R9's marker rests on a precondition anyone can break): a pre-funded marker makes the stands ruling impossible.** The marker is born by a System `CreateAccount` into `[ruled, root, challenger]`, which anyone can fund before the ruling; `CreateAccount` refuses a target that holds lamports (`AccountAlreadyInUse`, custom 0). Any key freezes any in-window root FOR GOOD for one fee plus 953,520 lamports parked (measured). A challenged root never expires and keeps its promise reserved, so the multisig's only exit is a FALSE ruling — voiding every leaf of an honest root.
- **A-086 (MED — R8's headline is not true during a pause): the pause freezes the window END, not the CLOCK.** `total_paused_slots` grows only at resume, while `expire_root` (no pause gate) and `challenge` read the real clock. A pause that starts inside a root's window and outlasts the claim grace lets anyone expire the root on day two of the pause: after the resume the depositor's valid leaf is `RootExpired`, and that depositor never had one slot in which to claim. The challenge window likewise closes in real time during the pause and re-opens at the resume.
- **A-087 (LOW — admin-only input, permanent when it happens): `migrate_v1` trusts its root list.** A root listed twice is counted twice and its ghost stays in both counters for good (renter money unrefundable, bond capacity unpostable); a root omitted from the first call can never be migrated, paid or expired, and its money is refundable away.
- **A-088 (MED — suite gap, A-080's class): three release paths of the second round are unpinned.** Three scratch mutants pass all thirty doctrine tests: `expire_root` keeping `live_declared` (m7), a false ruling keeping `live_declared` (m8), `post_root` never snapshotting `paused_before` (m9); m8 and m9 pass the whole audit file too. Three pins are green on the real ELF and red on exactly their mutant; twelve further mutants are caught, so the gap is exactly these three halves.

**Attack list — attempted clean, observations and the two pins (documented silence; every line is an executable test unless marked "by reading"):**
- **W, the pause offset:** pause while paused and resume while active change no byte (`paused_at` is not restarted, one pause is booked once) but each emits `PauseToggled` — an event without a state change, observation; a pause that spans a posting cannot exist (`Paused`, sentence 14); a pause inside a window and one starting exactly AT the effective end shift the end and re-open nothing; overflow paths are checked arithmetic (by reading). **The during-pause clock is A-086.**
- **X, expiry:** a fully paid root releases 0; `paid_out > 0` releases exactly the remainder; released vault room and bond capacity are reusable by the very next post; the lapse boundary is exact to the slot (`clean_c3_x_*`). A challenge one slot before the effective end outlives the lapse: a stands ruling after it is at once expirable — a doctrine question for the multisig's runbook ("rule inside the root's claim grace"), `obs_c3_x_*`. **Expiry during a pause is A-086.**
- **Y, `live_declared`'s life: OBSERVATION, as doctrine test 30 pins it.** A fully paid root holds its declared total for 432,100 slots ≈ 48.0 h after its last leaf is paid, so a daily-window operator needs a bond of 3 window totals (2 for two-day windows). It fails closed against the operator's own posting and costs nobody else money (`obs_c3_y_*`).
- **Z, the marker:** the pre-funded address is A-085. The rent payer can only pay or fail its own transaction; it may be the admin itself (the runtime merges a repeated account — the shape `m11_sync` builds for Squads); an unrelated payer loses exactly the marker's rent plus the fee (`clean_c3_z_*`).
- **AA, the migration:** a `leaf_count` that disagrees with the truth gains the operator only what a dishonest posting already lets it take, and is now permanent (observation); a legacy `ProvenFalse` ruling above the live bond is imported faithfully and refuses every later false ruling — even a zero-slash one — until the operator tops the bond up (observation); a legacy root whose window is long past is expirable at once, as R7 wants; the idempotent rerun with the same list changes no byte; a non-admin with a correct-looking legacy prefix meets `ConstraintHasOne` before any write on both paths; realloc rent comes from the payer to the lamport, and an unfunded payer fails atomically (`c3_pin_migrate_v1_*`). **A paused legacy pool refuses `Paused` and the new program cannot resume it: an upgrade performed during an incident pause locks every instruction out until the multisig upgrades again — the operator must resume under the OLD program first (`obs_c3_aa_a_paused_legacy_pool_*`).** **The root list itself is A-087.**
- **AB, the events (PINS, green on main):** `expire_root` emits exactly one `RootExpired` naming the window and the exact released remainder, and changes the status byte and two counters alone; `migrate_v1` emits exactly one `AccountsMigrated` equal to the recomputed counters, and its rerun emits the same event and changes no lamport and no byte (`c3_pin_expire_root_*`, `c3_pin_migrate_v1_*`).
- **AC, the ops scripts (by reading; no chain call; neither is a workspace member, so neither CI nor this session compiled them):** `m11_sync` builds the new shapes exactly (the marker from the signer on `challenge`, from the root's recorded challenger on the rulings, the payer, the system program), caps a ruling by the LIVE bond net of `pending_slash` and refuses an off-curve or backend victim before a proposal index is spent; `devnet-m11` waits on the effective end. Gaps recorded: **no script builds `expire_root` or `migrate_v1`** (the devnet migration has no tooling, and per A-087 it must list each root exactly once); both mirror A-086's formula; `resolve_false` still refuses a zero-slash ruling by policy, now also the only exit from A-085's freeze.
- **AD, the original surface once more:** all fifteen ignored PoCs are RED on this ELF, each at its exploit step with the fix's own refusal; the fourteen standing tests and thirty doctrine sentences are green. What the second round reopened is the three findings in the program — and, asked recursively, its own suite: fifteen scratch mutants of D2's code, **three pass all thirty sentences (A-088) and twelve are caught**, each by the sentence that states its guard.
- **Not attempted (honest limits):** the Squads vote and its CPI path; any chain call; compiling the ops scripts; a real upgrade over live accounts; mutants of the eight new sentences.

**Part 2 — the audit file, verified.** (1) **The fifteen mappings hold:** A-068 → 13, A-069 → 14, A-070 → 15, A-071 → 16, A-072 → 17, A-073 → 18, A-074 → 19, A-075 → 20, A-076 → 21, A-078 → 26, A-079 → 24, A-081 → 27, A-082 → 25, A-083 → 28 and 29, A-084 → 30 — each sentence states the fix for the flaw its PoC asserts (read), and each PoC is red for that fix's refusal (run: `InvalidProof`, `Paused`, `BondBelowRoot`, `OperatorSelfChallenge`, `ReservedByRoot`, `ChallengeAlreadyRuled` ×2, `VictimInvalid` ×2, `SlashExceedsBond`, `ZeroAmount`, the 68-byte event, the post-resume claim, the over-bond post, the 274-byte layout). The ignores are unchanged. (2) **The `b75cf0c` fixture rewrite is sound:** checked mechanically (the function extracted from `b75cf0c^` and HEAD) — one original line changed (the bond step, 10 → 20 USDC), the balancing leg inserted, every original assertion byte-identical, nothing removed; the counters still equal the balances and the paused dispute still strands nothing. One stale label to record: the unchanged "R2 control" step now refuses by R7b's aggregate rule, not by R2 (11 ≤ 20); R2 stays pinned by sentence 15. No finding against the suite.

**Local verification.** Fresh SBF before the final run: sha256 `7552b27d…`, main's own bytes. Full pool set **101 green / 0 red / 15 ignored** = unit 9, adversarial 20, audit_session_c 9, journey 4, doctrine **30/30**, audit_c **29 green / 15 ignored** (the fourteen standing tests plus the fifteen C3 tests: three `poc_c3_*`, five `c3_pin_*` — the two event contracts and the three mutant pins — and seven `obs_c3_*`/`clean_c3_*`). The fifteen ignored PoCs, run on purpose with `--ignored`: **0 passed / 15 failed**, each for the right reason. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.

**Branch head and CI verdict (workflow step 8).** Pushed on `m11/audit-c3`, never merged; `main` was not pushed (still `2184bb1`). PoCs at **`5805f55`**; code head **`b41953bc2e3b4c5379729c71b842b484406afd25`** (PoCs, the CI trigger line that lets this branch's push run CI — as `m11/audit-c` and `m11/audit-c2` do — and the A-088 pins). CI run [47641054105](https://github.com/Phat1911/Tributary/actions/runs/47639566000) on `b41953b`: **GREEN on rerun — 5/5 jobs** (Rust: SBF build, fmt, both clippy legs, Test — with the audit file at 29 passed / 15 ignored and doctrine at 30/30 in CI's own log — the gateway binaries and the M9 standing pins; OpenAI SDK contract; Dashboard; Dashboard E2E; Supply chain). The FIRST run of this same head was RED only in "Test (gateway binaries, m9c standing pins excluded)", on `crates/gateway/tests/m9_doctrine.rs::every_consumption_is_attributed_to_exactly_the_depositor_whose_key_burned_and_postings_batch_over_usage_rows_and_reconcile_to_per_key_burn_totals_exactly`, panicking "[sqlite] key … served nothing — routing never used it" — a weighted-routing flake in the M9 suite: this branch changes no file under `crates/`, and the identical gateway tree was green on the two runs before and on the rerun. Nothing was weakened; the failed job was re-run. The earlier code head `cf92cc5` (PoCs and trigger only) is green too: run [47638417429](https://github.com/Phat1911/Tributary/actions/runs/47638417429), 5/5 jobs.

**Known limitations.** Nothing was fixed: four findings route back through the user. No chain state changed — the devnet program still runs the pre-fix ELF. The devnet session now has three more preconditions: never upgrade while paused (the lock-out above), list each legacy root exactly once in `migrate_v1`, and expect A-085 and A-086 to be live on any network running this ELF until a fix session lands. The two ops scripts were read, not compiled. Mutants: fifteen were built — twelve caught by the suite, three not (A-088).

**Site restoration (workflow step 13).** No container, volume, network, database, bound port, background service, docker-stack change or chain call was created. Every toolchain home, cache, log and scratch file stayed inside gitignored `target/`; nothing was written to the home directory; the two `/tmp` diff files this session wrote were deleted, and so were the mutant BUILD trees under `target/c3/mutants/` (three per-mutant trees and the shared scratch tree, about 1 GB in all; their logs stay as local evidence). The worktree is left clean.

**Fast jump.** `programs/pool/tests/m11_audit_c.rs` (one appended section: 15 tests, 16 helpers) · `AUDIT.md` (A-085..A-088, the status of A-078..A-084, the "C3 observations" block) · `PLAN.md` (this entry and its status bullet) · `.github/workflows/ci.yml` (one trigger line). No file under `programs/pool/src` changed.

**For the director (routes back through the user).** Fixes with their sentences: A-085 (do not depend on `CreateAccount`'s zero-lamport precondition; "a marker address that holds lamports but is not program-owned blocks no ruling"), A-086 (count the in-progress pause, or gate `expire_root` with `Paused`; "a root does not lapse during a pause", "a challenge inside a frozen window still lands while paused"), A-087 (refuse a repeated root; a resumable rerun), A-088 (three sentences for the doctrine suite, with their pins already written). Doctrine questions: the late challenge against the lapse (a sentence or a runbook line), Y (leave as doctrine or add a `finalize_root`). Chores: a `migrate_v1`/`expire_root` command for the devnet session; the stale R2 labels in `clean_c2_counters_*`.

### 2026-12-06 — M11-D2: the second round implemented to green (doctrine-suite Session B, step 14; model Kimi K3.1-Pro)

**Scope and commits.** Branch `m11/fix2`, cut from `origin/m11/fix2-suite` `2655e10117b2e75ba7e263cda59172dbd8908cd3`. Session D2 changed product behavior and mechanical instruction builders only; no doctrine assertion was edited. The implementation, SPEC D47, and the six founder-authorized C2 PoC retirements land in separate commits. No dependency changed and DIRECTOR.md was not touched.

**What changed per sentence.**
| # | Implementation |
|---|---|
| 23 | The false-ruling and executed-slash releases remain intact and both pins stay green; false rulings now also release `live_declared`. |
| 24 | `RootPosted` appends `leaf_count: u32` (68-byte body), and the event mirror reconstructs it. |
| 25 | `resolve_challenge` requires `victim.is_on_curve()` in addition to the R6 non-backend/owner/mint checks; `m11_sync` prechecks both. |
| 26 | `SEED_RULED = b"ruled"`; challenge reads `[SEED_RULED, root, challenger]`, and stands alone manually creates it from the explicit payer. RootFalse accepts the same accounts without creating a marker. |
| 27 | Pause records `paused_at`; resume accumulates checked elapsed slots and clears it; posting snapshots `paused_before`. One checked `effective_window_end` function serves challenge, claim, expiry and migration validation. |
| 28 | Permissionless `expire_root` waits for effective end + `CLAIM_GRACE_SLOTS`, releases unpaid reservation and declared bond capacity, sets terminal `Expired`, refuses repeat expiry/claims with `RootExpired`, and emits one `RootExpired`. |
| 29 | Posting checks aggregate declared totals against bond and declared total against vault minus live reservation; `live_declared` grows at posting and leaves at false ruling/expiry. Claims shrink only the unpaid refund reservation. |
| 30 | Admin-gated `migrate_v1` manually parses legacy prefixes, validates every supplied root, recomputes all counters, takes realloc rent from the explicit payer, goes directly 234/219 → 274/231, and returns a byte/lamport no-op on rerun. One `AccountsMigrated` event fires per success, including the no-op. |

**Final layout and parameter.** Pool is 274 bytes: existing `reserved_by_roots`@234 and `pending_slash`@242, then `live_declared`@250, `total_paused_slots`@258, `paused_at`@266. SettlementRoot is 231 bytes: existing `leaf_count`@219, then `paused_before`@223. `RootStatus::Expired` is ordinal 4. `CLAIM_GRACE_SLOTS = 432_000`, documented beside `CHALLENGE_WINDOW_SLOTS` as a governed parameter-to-be before mainnet.

**Test-file edits, exactly.** Shared raw builders append the R9 marker/payer/system metas and read the new fields; `m11_audit_c` builders carry the same shapes and final struct fields. Six lines in three doctrine fixture builder expressions pass the explicit challenger and fixture payer; no assertion or scenario changed. The event decoder knows the two new event names. After the first implementation run exposed that six active C2 PoCs assert the exact old flaws, the founder explicitly authorized retiring those six in their own commit, assertions byte-identical: A-078 → test 26; A-079 → 24; A-081 → 27; A-082 → 25; A-083 → 28 and 29; A-084 → 30. The two `c2_pin_*` tests, two `obs_c2_*` observations, and nine previously ignored PoCs were not touched. A later explicit founder authorization re-scenarioed `clean_c2_counters_*` at `b75cf0c`: the fixture bonds 20 USDC for its 15 USDC of simultaneous live roots and adds an independent 10-USDC balancing slash to depositor D, preserving every original assertion byte-identically. No clean-property leg was dropped.

**IDL and offline clients.** `programs/pool/idl/pool.json` is generated with the pinned Anchor CLI 1.2.2 in the repo-documented scratch workspace. `scripts/devnet-m11` and `scripts/devnet-soak` carry the new account shapes, effective-window waits and event layouts; `m11_sync` now uses live bond net of pending slash and refuses off-curve/backend victims before spending a proposal. No devnet or mainnet call was made.

**Local verification.** Fresh SBF before the run: doctrine **30/30 green**. Full pool: **86 green / 0 red / 15 ignored** = unit 9, adversarial 20, audit_session_c 9, journey 4, doctrine 30, and audit_c **14 green / 0 red / 15 ignored**. The founder-authorized R7b rewrite at `b75cf0c` funds 20 USDC and adds an independent fixture-only 10-USDC balancing slash to D; every original assertion is byte-identical and no clean-property leg was lost. `cargo fmt --all -- --check`, workspace clippy `-D warnings`, and the geoip clippy leg are green. IDL validation: 17 instructions, 16 events, 27 errors and all final fields. Both standalone ops clients compile `--locked`. Dashboard lint, typecheck and production build are green. The CI non-gateway workspace selection is **208 green / 0 red / 15 ignored** at `b75cf0c`; all CI-named gateway binaries and integration suites are green, and the frozen M9 standing pins are exactly **2 clean green / 10 exploit red**. Local green never substitutes for the pushed-head CI verdict.

**Branch head and CI verdict (workflow step 8).** Implementation head **`75099748a0970e2337727013967a58e7b13f11ef`** is **pushed** on `m11/fix2` (code `fd41896`, SPEC D47 `b683598`, six-PoC retirement `7509974`), never merged; `main` was not pushed. CI run [47621835163](https://github.com/Phat1911/Tributary/actions/runs/47621835163) on that exact head is **RED only in Rust's Test step**, on `clean_c2_counters_equal_the_balances_they_summarise_and_a_paused_dispute_strands_nothing` at W2 with `BondBelowRoot`—the same pre-R7 fixture conflict described above. SBF build, fmt, both clippy legs, Dashboard, Dashboard E2E, OpenAI SDK contract and Supply chain are **GREEN**. Documentation head **`a60282d72df120341fb5049849ddb9a27966acfc`** is also pushed; CI run [47622914375](https://github.com/Phat1911/Tributary/actions/runs/47622914375) has the identical verdict: four green jobs and Rust red only on that same test. The R7b fixture-rewrite head **`b75cf0c3641886bee395a0377d7f25f84365ddb1`** is pushed and supersedes that sole red: CI run [47628118150](https://github.com/Phat1911/Tributary/actions/runs/47628118150) is **GREEN — 5/5 jobs**, with doctrine 30/30 and audit_c 14 green / 15 ignored in CI's own Rust log. The final PLAN head's CI verdict is stated in the session report; local green never substitutes for it.

**Known limitations.** Migration accepts the ruled known-unpaused devnet input only; paused legacy accounts still need a pause-history ruling. Window and grace remain demo constants. The migration/upgrade is not executed on chain in this session. Fully paid Active roots remain in `live_declared` until false ruling or expiry, as tests 29–30 pin their declared bond capacity. The C3 re-attack must audit the six ignore mappings and the two new events.

**Site restoration (workflow step 13).** No container, volume, network, database, bound port, docker-stack change or chain call was created. The session-created IDL scratch tree (1.8 GB), offline-ops check cache (1.4 GB), and disposable `/tmp` dashboard home were removed. Only small `target/d2-*` verification logs remain inside the gitignored repo target. No tool was installed into the home directory. Final process inventory and clean-worktree state are in the session report.

**Fast jump.** `programs/pool/src/{lib,settlement,state,errors}.rs` · `programs/pool/tests/{common/mod.rs,m11_doctrine.rs,m11_audit_c.rs}` · `programs/pool/idl/pool.json` · `scripts/devnet-m11/src/main.rs` · `scripts/devnet-soak/src/bin/m11_sync.rs` · `SPEC.md` D47 · `AUDIT.md` A-078..A-084 · `.github/workflows/ci.yml` · `PLAN.md`.

### 2026-12-06 — M11-A3: the second round of fixes as failing tests (doctrine-suite Session A, step 14; model kimi-k3.1-pro)

**Scope and boundary.** Branch `m11/fix2-suite`, cut from `origin/main` `4f077d7d327535042ed7cef1d3c79ab1955a30a3`. Session A3 wrote doctrine sentences and test scaffolding only. No handler, state layout, Merkle helper, existing test, SAT-3/C2 PoC, SPEC, AUDIT or DIRECTOR file was edited. The sole product-file change is appended `PoolError::RootExpired` = 6026, unused by handlers until D2. `tests/common` gains the R9 address mirror, the A-079 event-mirror field, and raw builders for the two not-yet-existing instructions. No dependency changed.

**Baseline on main.** Fresh in-repo SBF build, then full pool run: doctrine **22/22**, C2 audit **20 green / 9 ignored**, unit 9/9, adversarial 20/20, Session-C audit 9/9, journey 4/4. Every test run rebuilt the SBF artifact first.

**Sentences and observed main verdicts.** The leading comment above each test carries its finding/ruling and `RED on main at 4f077d7` reason; 23 says GREEN by design.

| # | Finding / ruling | Executable sentence (test name) | Observed on current main |
|---|---|---|---|
| 23 | A-080 | `a_false_ruling_releases_refund_reservation_and_an_executed_slash_frees_ruling_capacity` | **GREEN BY DESIGN:** both C2 pins pass; the full-vault refund and the next full-live-bond ruling prove release by balance |
| 24 | A-079 | `root_posted_carries_leaf_count_and_the_events_only_mirror_rebuilds_it` | **RED:** `RootPosted` body length is 64, expected 68 with appended u32; counts 2 and 9 have no event distinction or mirror value |
| 25 | A-082 | `a_rulings_victim_must_be_on_curve_even_when_a_pda_owns_a_pool_usdc_account` | **RED:** the off-curve ruling returns `Ok(())` at `must be REFUSED`; `VictimInvalid` is absent |
| 26 | A-078 / R9 | `one_challenge_per_challenger_per_root_is_remembered_by_a_ruled_marker` | **RED:** after k1 stands, k2 stands, k1 again returns `Ok(())`; no marker was born and only the latest challenger is remembered |
| 27 | A-081 / R8 | `a_pause_freezes_the_effective_challenge_window_for_challenges_claims_and_lapse` | **RED:** the post-resume challenge fails with 6016 `ChallengeWindowClosed` instead of landing on active time |
| 28 | A-083 / R7a | `after_effective_window_plus_grace_expire_root_releases_the_unpaid_remainder` | **RED:** early `expire_root` gets Anchor 101, expected existing 6019 `ChallengeWindowOpen`; no lapse or `RootExpired` path exists |
| 29 | A-083 / R7b | `a_new_root_fits_the_unreserved_vault_and_live_declared_totals_fit_the_bond` | **RED:** 5 USDC over vault 10 less live reservation 6 returns `Ok(())`, not `ReservedByRoot`; the later leg also distinguishes declared totals from shrinking unpaid reservations |
| 30 | A-084 | `migrate_v1_reallocs_devnet_legacy_accounts_and_recomputes_counters_from_roots` | **RED:** after every legacy fail-closed control passes, admin `migrate_v1` gets Anchor 101 at `must land`; migration does not exist |

**Final layout the sentences assume (A3b).** Current Pool 250 -> **274** bytes: existing `reserved_by_roots` and `pending_slash` stay at offsets 234 and 242; append the third counter `live_declared: u64` at offset 250, then `total_paused_slots: i64` at 258 and `paused_at: i64` at 266 (zero when active). Current SettlementRoot 223 -> **231** bytes: append `paused_before: i64`. Effective end = `posted_at + CHALLENGE_WINDOW_SLOTS + (pool.total_paused_slots - root.paused_before)`; challenge, both claim doors and lapse use it. `SEED_RULED = b"ruled"`; marker PDA `[SEED_RULED, root, challenger]` is born at every stands ruling. `RootPosted` appends `leaf_count: u32`, making its body 64 -> **68** bytes, and `events::RootMirror` carries it (`None` records today's gap, `Some` the fixed event). `CLAIM_GRACE_SLOTS = 432_000` (about two days at 400 ms per slot) is the A3b constant and must become a parameter before mainnet. Early expiry uses existing `ChallengeWindowOpen`; expiry is terminal and a repeat refuses `RootExpired`, preventing double subtraction. Existing pause/resume account lists stay fixed and read `Clock::get()`; `expire_root()` has exactly writable pool/root metas and no instruction signer. D2 emits exactly one `RootExpired` event on each successful expiry (invariant 8); its assertion belongs to the re-attack, not this suite.

**R7b accounting is deliberately exact (A3b).** The third Pool counter `live_declared` is the sum of Active/Challenged roots' DECLARED totals, including partially or fully paid live roots, until a false ruling or expiry ends that status. This is NOT `reserved_by_roots`, which falls with each claim for refund protection. Test 29 reads `live_declared = 10 USDC` after posts of 6 + 4, after paying 2, and after the refused third post. Migration recomputes the counter from the same roots; test 30 requires 5 + 4 + 1 = 10 USDC, including fully paid Active window 82, and keeps the post-that-must-refuse leg resting on this counter.

**Migration instruction shape (exact D2 contract, A3b).** `migrate_v1(leaf_counts: Vec<u32>)` fixed accounts, in order: (0) writable legacy Pool, parsed manually so Anchor does not reject it before migration; (1) readonly SIGNER `admin_authority`; (2) writable SIGNER realloc-rent payer; (3) readonly system program. Each following writable `remaining_account` is a legacy root, with `leaf_counts[i]` attesting root `i`; lengths must match. The current devnet input is unpaused. Pool 234 -> 274 appends recomputed `reserved_by_roots`, recomputed `pending_slash`, recomputed `live_declared`, zero total paused slots and zero paused-at. Root 219 -> 231 appends the supplied count and zero paused-before. `reserved_by_roots = Σ(total_payout - paid_out)` over Active/Challenged; `live_declared = Σ total_payout` over those same statuses, including fully paid roots; `pending_slash = Σ ruled_slash` over unexecuted ProvenFalse only. The admin mismatch uses existing Anchor `ConstraintHasOne` 2001. A second run lands as a byte/lamport no-op even with different count arguments, so first-run attestations cannot be rewritten. Migration runs before every other instruction of the new program. Every successful migration emits exactly one `AccountsMigrated` event (invariant 8); its assertion belongs to the re-attack.

**R9 account shape.** `challenge` appends the readonly derived marker after clock; a stands `resolve_challenge` appends writable marker, writable signer payer, then system program after the existing victim account. Marker existence is the record. Effective-window-closed is checked before marker existence so every late challenger retains the existing C2 outcome. These raw additive metas are exercised by 26; D2 must mechanically carry the same shape through pre-existing harness builders without changing their assertions.

**Local verification of the final suite.** Fresh SBF + doctrine: **23 green / 7 intended RED**, with the exact first failures above. Full pool: **85 green / 7 intended RED / 9 ignored** (unit 9, adversarial 20, audit_session_c 9, journey 4, audit_c 20+9 ignored, doctrine 23+7). `cargo fmt --all -- --check` and `cargo clippy -p pool --all-targets -- -D warnings` are green. The doctrine diff has only imports/error constants and an append at the old EOF; tests 1–22 are untouched. `m11_audit_c.rs` and `DIRECTOR.md` are byte-identical.

**Branch head and CI verdict (workflow step 8).** Suite head **`379413354514e1a1a64610ba5642ee3b6625eeb1`** is **pushed** on `m11/fix2-suite`; draft PR [#10](https://github.com/Phat1911/Tributary/pull/10) is unmerged. `origin/main` remains `4f077d7`; nothing was pushed to main. CI run [47601351385](https://github.com/Phat1911/Tributary/actions/runs/47601351385) on that exact head: **EXPECTED RED, verified from the job log** — Rust's Test step reports doctrine 23 passed / 7 failed, exactly tests 24–30 with the reasons above; every other pool and workspace binary in that step is green. SBF build, fmt and both clippy legs are green. Dashboard, Dashboard E2E, OpenAI SDK contract and Supply chain are all green. The Rust job's later gateway-binary and standing-pin steps are skipped after that intentional failure. The PLAN-only follow-up head and its CI verdict are stated in the session report.

**Known limitations / GO-gate notes.** RED stops each test at its first missing behavior; later legs are reviewed but execute only under D2. No product logic was implemented, no IDL was regenerated, and no devnet/mainnet call was made. Paused-at-upgrade migration is not assumed: the known devnet input is active, and a paused legacy pool needs an explicit pause-history ruling rather than inventing a start slot. CI's Rust job skips its later gateway-binary/standing-pin steps after the intentional Test failure, as on earlier doctrine branches. The branch is for GO review, not merge.

**Site restoration (workflow step 13).** No container, volume, network, database, bound port, docker-stack change, background service or chain call was created. All toolchain homes, build outputs, diff scratch and logs stayed inside gitignored `target/`; `target/a3/` is retained as local evidence. Nothing was deliberately written to the home directory. All local jobs finished; the final report records worktree and CI state.

**Fast jump.** `programs/pool/tests/m11_doctrine.rs` (sentences 23–30, raw R9/migration fixtures) · `programs/pool/tests/common/mod.rs` (ruled PDA mirror, event `leaf_count`, raw `expire_root`/`migrate_v1` builders) · `programs/pool/src/errors.rs` (only appended `RootExpired` 6026) · `PLAN.md` (this entry and its status bullet). No other tracked file changed.

### 2026-12-05 — M11-C2: SAT-3 re-attacked, audit file closed (doctrine-suite Session C2, step 14 — persona: web3 smart-contract security auditor + payment-fraud specialist; model GLM 5.4, not Session D's)

**Scope and boundary.** Branch `m11/audit-c2`, cut from `origin/m11/fix` `ca9f7f8` (implementation head `cc49476`). A fresh context attacked BOTH the fixed program and the amended 22-test suite: the original surface A–L plus the six areas the fixes created (M–T). Read first, in full: the Session D diff (663 lines), doctrine tests 1–22, the audit file, A-068..A-077, D45, the founder's rulings R1–R6. Rules honored: no product code edited (`programs/pool/src` byte-identical to cc49476); `DIRECTOR.md`, `SPEC.md` and `README.md` untouched; no devnet or mainnet call; no docker stack, container, volume or port touched; no key material printed. Test edits were exactly the two the kickoff authorized (Part 2) plus the new `*_c2_*` tests; no assertion was weakened. One line was added to `.github/workflows/ci.yml`'s push-trigger list (`m11/audit-c2`) — the precedent the file's own comment sets for doctrine-suite branches, as Session C did for `m11/audit-c`; drop both when SAT-3 closes.

**Findings — 7: 3 MED, 4 LOW** (rows A-078..A-084 in `AUDIT.md`; PoCs in `programs/pool/tests/m11_audit_c.rs`, each green while its flaw reproduces on the real ELF, sha256 `1c387b22…`):
- **A-080 (MED — suite gap, A-077's class): two more mutants of the program pass all 22 doctrine tests.** m4 deletes the reservation release at a false ruling — R4's "until paid OR RULED FALSE" is pinned only for "paid"; m6 deletes the pending-slash release at a slash — the A-075 fix's "UNEXECUTED" is pinned only on the ruling side. Two pins (`c2_pin_*`) are green on the real program and red on each mutant.
- **A-083 (MED — a doctrine gap left by R4): an unclaimed or over-declared remainder is reserved for good.** No challenge can attach after the window, so no ruling can release it. The operator can block every renter refund, window after window, with no bond at risk, and `reserved_by_roots` can exceed the vault it summarises.
- **A-079 (MED — a regression of invariant 8, introduced by the A-068 fix): `leaf_count` is written to every root and emitted by no event.** Two different roots produce byte-identical `RootPosted` events.
- **A-078 (LOW): R5's "one challenge per challenger per root" binds only the latest challenger.** Two alternating keys re-freeze a root for one fee each (measured: 5,000 lamports per freeze).
- **A-081 (LOW — a doctrine question): a pause does not stop the clock.** A root posted before a pause pays the moment the admin resumes.
- **A-082 (LOW): R6 checks ownership, not spendability.** A PDA victim passes and the slash sinks where no key can sign.
- **A-084 (LOW, latent): an in-place upgrade bricks every legacy account.** `Pool` +16 bytes, `SettlementRoot` +4; a realloc-and-zero migration reopens A-072. The row lists what a migration instruction must do.

**Attack list — attempted clean (documented silence; each is a green `clean_*`/`clean_c2_*` test unless marked "by reading"):**
- **A. Merkle, re-attacked under `leaf_count`:** indices `2^d + i`, an odd tree's self-paired twin and `u32::MAX` are `InvalidProof` (doctrine 13); an overstated count is inert on a complete tree and, on an odd tree, pays the last leaf twice only INSIDE the declared total — the operator's own power, recorded as observation N.
- **B. Claim doors:** both doors, the destination constraint and the exact `posted_at + 100` boundary re-run green (`clean_clock_boundary_*`, `k_*`, `clean_c2_*`).
- **C. Bond:** R2's boundary with its control (`BondBelowRoot`), exactly-once slash, record = vault to the micro-unit (`clean_numbers_*`, `clean_c2_counters_*`).
- **D. Challenge:** R3's self-challenge ban and R5's back-to-back refusal hold; no expiry; the alternating-key gap is A-078.
- **E. M8 regressions:** none — the M8 and journey suites are untouched and green; the one M8 handler the fix changed (`refund_renter`) refuses at the exact micro-unit (`ReservedByRoot`).
- **F. Numbers:** every counter step is checked arithmetic; an impossible state refuses (`Overflow`, shown in A-084 leg 4), never wraps.
- **G. Events:** every path C2 walked emits exactly what the mirror expects — except `leaf_count` (A-079); `clean_events_*` re-walked green under R3 and R5.
- **H. The suite, recursively:** two mutants pass (A-080). A third hypothesis — that `at == 0` is redundant under an honest count — was reasoned, not built: true for a complete tree, false for an odd one (observation N).
- **I. `sol_sha256`:** unchanged code; its control test is green.
- **J. The liar:** R2 now bonds every root (control `BondBelowRoot`); the liar's residual is the risk-free refund lock of A-083; the window is still a constant.
- **K. Role concentration:** one key in every seat now meets `OperatorSelfChallenge`, `RootFrozen` on an unchallenged root, `ChallengeWindowOpen` and `Paused` — and is still paid after its own window (`k_*`).
- **M. Counters:** no drift on any path that posts, pays, rules or slashes, proven with balances; a dispute resolved entirely while paused strands nothing.
- **P. Pause ordering:** clean — challenge, a false ruling and both slashes land during a pause.
- **Q. The victim's token account:** closed-before-slash is recreatable by a stranger; a Token-2022-owned proof account is refused by Anchor (3007); a foreign owner is `VictimInvalid`; no path leaves a `ProvenFalse` root stuck.
- **S. Ops scripts (by reading):** `devnet-m11`'s count/index/proof plumbing is correct against its tree; `m11_sync` is correct only for its hardcoded one leaf and still carries the snapshot guard — an observation.
- **T. Stale sentences:** catalogued in the observations block, not edited.
- **Not attempted (honest limits):** the Squads vote; any chain call; a real upgrade over live legacy accounts; further mutants.

**Part 2 — the audit file closed, as authorized.** The nine `poc_a068..a076` carry `#[ignore = "fixed in cc49476; encoded as doctrine test N"]` and are byte-identical to Session C's (verified against HEAD): A-068 → 13, A-069 → 14, A-070 → 15, A-071 → 16, A-072 → 17, A-073 → 18, A-074 → 19, A-075 → 20, A-076 → 21 (A-077's two pins already run as doctrine test 22). The three structural tests kept every assertion and changed scenario only. `clean_merkle_*`: the operator bonds 60 USDC so the bond covers its 10/15/21-USDC roots (R2). `clean_events_*`: the re-challenge is made by a SECOND key (R5) and the claim is paid after the window (R3) — **an event for an in-window payout on a ruling can no longer be shown, because that path no longer exists.** `k_*`: the one-key demonstration now PINS the refusals R3 and R1 impose and shows the key paid after its window — **the property its name carries ("is paid inside its own window") can no longer be shown**, as its comment says. One assertion MESSAGE followed its scenario (`"K paid K, at once"` → `"K paid K — after its own window (R3), no longer at once"`); the compared value (4 USDC) did not. The file's constant block learned the five Session D error codes, and `LAST_POOL_ERROR` moved from 6020 to 6025 — a strengthening: `code_not_pool_error` now refuses them too.

**Local verification.** Fresh SBF before every run; the ELF's sha256 (`1c387b22…`) never moved, also across the two mutant builds. Audit file **20 green / 9 ignored / 0 red** (29 tests). Full pool set: unit 9/9, adversarial 20/20, audit_session_c 9/9, journey 4/4, doctrine 22/22, audit_c 20 + 9 ignored. `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` and the geoip leg clean. Mutant evidence: the doctrine suite is 22/22 against m4 (`7032c62a…`) and m6 (`c95cd899…`); each `c2_pin_*` is red on each mutant, at the predicted spot. The workspace test run beyond the pool crate was not repeated locally — the only changed test file is in the pool crate — and is left to CI. One local run of the audit file, on a loaded machine, went red on three tests with the rig's own `RpcError(DeadlineExceeded)` inside fixture setup (24 s instead of 9 s; no assertion was reached); the clean re-run and CI are green.

**Branch head and CI verdict (workflow step 8).** The re-attack is **pushed** on `m11/audit-c2` (commit `6a5a881`, cut from `origin/m11/fix` `ca9f7f8`); nothing merged; `origin/main` untouched (`5ec387b`). CI run [47523846400](https://github.com/Phat1911/Tributary/actions/runs/47523846400) on `6a5a881`: **GREEN — 5/5 jobs** (Rust: SBF build, fmt, both clippy legs, Test — with the audit file at 20 passed / 9 ignored and doctrine at 22/22 in CI's own log — the gateway binaries and the M9 standing pins; Supply chain; Dashboard; Dashboard E2E; OpenAI SDK contract), 2026-12-05 20:13–20:19 +07. The docs head `3090792` (this entry and `AUDIT.md` on top of the re-attack) is **GREEN** too: run [47524786513](https://github.com/Phat1911/Tributary/actions/runs/47524786513), 5/5 jobs, 2026-12-05 20:23–20:29 +07. The commit that adds this sentence changes this paragraph only; its own run follows it on the branch, and the session report states that verdict.

**Known limitations.** Nothing was fixed: seven findings route back through the user (step 14). No chain state changed — the devnet program still runs the PRE-fix ELF, so A-068 stays live there until an upgrade, and an upgrade needs A-084's migration instruction first. SPEC carries none of R1, R2, R4, R5 and R6, and only the window half of R3 (observation T); README still describes the removed waiver, the old pause scope and the snapshot ceiling. In `AUDIT.md` the severity cells of A-070..A-072 still read "OPEN" as Session C wrote them — left as found; only their status cells changed. `m11_sync`'s stale guards were read, not run.

**Site restoration (workflow step 13).** Nothing was created outside the repo: no container, volume, network, database, bound port, docker-stack change, background service or chain call. Every toolchain home, cache, log and scratch file stayed inside gitignored `target/`; nothing was written to the home directory. The two mutant BUILD trees (`target/c2/mutants/*/target`, 240 MB each) and the throwaway `pool-keypair.json` files the SBF builds generate were deleted at close, unread. Kept as local evidence (23 MB, gitignored): `target/c2/` logs — the two CI logs included — the two mutant sources and their ELFs. Every background job of this session finished; the worktree is clean after the last commit.

**Fast jump.** `programs/pool/tests/m11_audit_c.rs` (nine `#[ignore]`d PoCs, three adjusted structural tests, twelve `*_c2_*` tests) · `AUDIT.md` (A-078..A-084, the status of A-068..A-077, the "C2 observations" block) · `PLAN.md` (this entry and its status bullet) · `.github/workflows/ci.yml` (one trigger line). No file under `programs/pool/src` changed.

**For the director (routes back through the user).** Doctrine questions: A-080 (two sentences, doctrine tests 23–24), A-083 (an exit for a never-claimed remainder), A-081 (does a pause stop the clock?), A-078 (restate R5, or store the ruled challengers). Pure fixes: A-079 (one event field, an IDL change), A-082 (an on-curve check), A-084 (the migration instruction — before any upgrade). Observation T is a docs chore: SPEC, README and the code's doc comments still describe the pre-fix rules.

### 2026-12-05 — M11-D: SAT-3 fixes implemented (doctrine-suite Session D, step 14; model kimi-k3.1-pro)

**Scope and commits.** Branch `m11/fix`, cut from `origin/m11/fix-suite` `ddf99c5ccc5a7d653f19b3fc86d8e9bceeaad8ab`; draft PR [#8](https://github.com/Phat1911/Tributary/pull/8), never merged by the worker. Commit `21f51e4` carries the founder-authorized R3 test-5/SPEC D45 amendment plus mechanical doctrine builders; implementation head `cc494767381b95cf6f6b210b96ef41795b7a7614` carries the product fixes, shared/audit builders, generated IDL, offline client builders, and AUDIT evidence. No dependency or DIRECTOR.md change.

**What changed per finding.** A-068: appended `SettlementRoot.leaf_count`, bound `leaf_index < leaf_count`, and required the proof walk to finish at zero. A-069/R1: pause gates `post_root` and both claim doors; challenge/ruling/slash stay usable. A-070/R2: posting requires nonzero bond and `bond >= declared_total` (`BondBelowRoot`), retaining the vault ceiling and `ZeroAmount`. A-071/R3: stands unfreezes and records `stands_ruled` without waiving the original window; backend self-challenge is `OperatorSelfChallenge`. A-072/R4: appended `Pool.reserved_by_roots`, incremented at posting, decremented per claim, and released by the unpaid remainder at a false ruling; both refund doors preserve it with `ReservedByRoot`. A-073/R5: the recorded challenger cannot re-challenge after stands (`ChallengeAlreadyRuled`), another key may, and nothing expires by the clock. A-074/R6: `resolve_challenge` gains a readonly victim Token-v3 account and validates non-backend identity, owner, and pool mint (`VictimInvalid`). A-075: appended `Pool.pending_slash`, incremented at false rulings and decremented at slash; the ruling ceiling is live bond net of pending rulings. A-076: zero claims and zero-total roots refuse `ZeroAmount`. A-077: both pins run in doctrine test 22 and remain green.

**The two authorized test-file edits, exactly.** (1) Original test 5 now refuses a post-stands claim inside the original window with `ChallengeWindowOpen`, then pays after it; D45 says the same and cites ruling R3, 2026-12-05. (2) Builders pass `leaf_count` and the readonly victim USDC account, with required pool-writability changes. The audit clock probe uses a one-unit root because zero roots are now illegal. No audit assertion changed; no assertion anywhere changed except authorized test 5. The old-audit `clean_merkle`, `clean_events`, and `k_*` fixtures were deliberately NOT rewritten.

**IDL and offline clients.** `programs/pool/idl/pool.json` was regenerated with Anchor CLI 1.2.2 using the repo-documented scratch workspace and the root lockfile as the A-033 lattice pin; validation confirms 15 instructions, 14 events, 26 errors, the new argument/account, and appended state fields. `scripts/devnet-m11` and `scripts/devnet-soak`'s M11 client compile offline with the new wire/account shapes. No devnet or mainnet call was made.

**Local verification.** Fresh SBF before each pool run. Doctrine **22/22 green**. Full pool: **69 green / 12 red** = unit 9/9, adversarial 20/20, audit_session_c 9/9, journey 4/4, doctrine 22/22, audit_c 5 green/12 red. The nine intended `poc_a068..a076` reds each stop at the fixed flaw (`InvalidProof`, `Paused`, `BondBelowRoot`, `OperatorSelfChallenge`, `ReservedByRoot`, `ChallengeAlreadyRuled`, `VictimInvalid`, `SlashExceedsBond`, and `ZeroAmount`, respectively). The extra three are old-doctrine/setup conflicts: `clean_merkle_*` tries to post 15 USDC over a 10-USDC bond (R2), `clean_events_*` repeats a ruled challenge and uses the removed waiver (R5/R3), and `k_*` requires backend self-challenge and an in-window payout (R3). They cannot meet the kickoff's all-clean/k-green target without changing test scenarios, which the two authorizations do not permit. `cargo fmt` and both workspace clippy `-D warnings` legs are green; both standalone client checks are green. Dashboard lint and typecheck are green; CI supplies the authoritative dashboard build/E2E/SDK results below. The full-workspace run's final count is stated in the Session D report; its expected-red standing-pin files are not hidden.

**CI verdict of implementation head `cc49476` (workflow step 8).** Run [47506426467](https://github.com/Phat1911/Tributary/actions/runs/47506426467): **RED only in Rust's Test step**, on `m11_audit_c` with the same 5 green/12 red split; SBF build, fmt, both clippy legs, Dashboard, Dashboard E2E, OpenAI SDK contract, and Supply chain are GREEN. The gateway-binary and M9 standing-pin steps were skipped after that failure. Local green is not substituted for this verdict. The final PLAN-head run is named in the session report.

**Known limitations.** Existing deployed accounts are not migrated: counters and `leaf_count` append to the serialized layouts, so the later upgrade session needs an explicit migration/reinitialization decision. The 100-slot window parameterization and recovery for an already-stuck legacy ProvenFalse root remain follow-ups. No chain state changed. CI still runs the M11 assert-the-exploit file directly, so the intended inverted PoCs make its Rust job red; no CI rule was changed to hide them.

**Site restoration (workflow step 13).** No containers, volumes, networks, databases, bound services, docker stacks, or chain calls were created. The IDL scratch build was removed, reclaiming **3.6 GB**; small `target/session-d-*` logs remain as local evidence. No tool was installed into the home directory. Final `git status` and process inventory are in the session report.

**Fast jump.** `programs/pool/src/{lib,settlement,state,errors}.rs` · `programs/pool/tests/{m11_doctrine.rs,m11_audit_c.rs,common/mod.rs}` · `programs/pool/idl/pool.json` · `scripts/devnet-m11/src/{main,merkle}.rs` · `scripts/devnet-soak/src/bin/m11_sync.rs` · `SPEC.md` D45 · `AUDIT.md` A-068..A-077 · `PLAN.md` (this entry).

### 2026-12-05 — M11-A2: the fixes as failing tests (doctrine-suite Session A, step 14; model kimi-k3.1-pro)

**Scope and boundary.** Branch `m11/fix-suite`, cut from `origin/main` `1492a115e07a4fe7495404df6beb8ddf4cea06f0` (newer than the kickoff floor `11b8249`). Session A2 wrote doctrine sentences and their tests only. No handler, state layout, Merkle helper, existing test, SAT-3 PoC, SPEC, AUDIT or DIRECTOR file was edited. The only product-file change is five appended, deliberately unused `PoolError` variants: `BondBelowRoot` 6021, `OperatorSelfChallenge` 6022, `ReservedByRoot` 6023, `ChallengeAlreadyRuled` 6024 and `VictimInvalid` 6025. No dependency changed.

**Baseline on main.** The in-repo SBF toolchain built `target/deploy/pool.so`; the full pool suite was **71/71 green**, including the doctrine suite **12/12** and `m11_audit_c.rs` **17/17**. Every later run rebuilt the SBF artifact first.

**The appended executable spec.** Every RED row below is the exact first failure on the current program: the attack or forbidden operation returns `Ok(())`, so the test's `expect_err` reports ``must be REFUSED: ()``. This is the intended missing-refusal evidence, not an unexpected error code or a fixture failure.

| # | Finding / ruling | Doctrine sentence (the test name) | Main verdict and first RED reason |
|---|---|---|---|
| 13 | A-068, pure fix | `a_leaf_verifies_at_exactly_one_index` — the leaf count is stored at posting, the index is below it and fully consumed; honest and one-leaf/empty-proof claims still pay once | **RED:** `the SAME leaf and proof at index 2^1 + 0 = 2` lands. Later legs pin the self-paired phantom index, `u32::MAX`, and the honest controls |
| 14 | A-069 / R1 | `a_pause_halts_money_movement_but_leaves_dispute_resolution_usable` — pause refuses `post_root`, both claim doors, prepay, refund and bond funding with `Paused`; challenge, resolve and slash still land | **RED:** `claim through the direct door while paused` pays. Prepay/refund/fund controls and the paused dispute path land as ruled |
| 15 | A-070 / R2 | `a_root_may_not_exceed_its_bond_and_a_zero_bond_refuses` — declared total above the bond is `BondBelowRoot`; a real zero-bond record is `ZeroAmount`; exact-bond boundary posts | **RED:** `post a 10-USDC root over a 1-USDC bond` lands |
| 16 | A-071 / R3 | `a_stands_ruling_unfreezes_without_waiving_the_window_and_the_backend_may_not_self_challenge` — the original `posted_at + window` survives stands; the challenger is recorded; backend self-challenge is `OperatorSelfChallenge` | **RED:** `claim after stands but still INSIDE the original window` pays |
| 17 | A-072 / R4 | `money_a_root_has_promised_cannot_be_refunded` — refunds preserve the sum of unpaid totals of Active AND Challenged roots; full payment releases the reservation | **RED:** `refund 6 USDC: it would leave 9 below the reserved 10` lands |
| 18 | A-073 / R5 | `one_challenge_per_challenger_per_root_and_no_challenge_expires_by_the_clock` — the same key's second challenge after stands is `ChallengeAlreadyRuled`; a first challenge lands; an unanswered challenge survives a million slots | **RED:** `the SAME challenger's SECOND challenge on the SAME root` lands |
| 19 | A-074 / R6 | `a_rulings_victim_must_not_be_the_backend_and_must_own_a_pool_usdc_account` — ruling-time victim validation receives the token account and checks victim, owner and pool mint | **RED:** `a ruling naming the BACKEND as victim` lands. Later legs pin an accountless victim and a foreign-mint account; the valid ruling and slash land |
| 20 | A-075, pure fix | `a_ruling_is_capped_by_live_bond_net_of_unexecuted_rulings` — live bond minus pending ProvenFalse rulings is the ceiling; excess is `SlashExceedsBond`, the exact boundary lands | **RED:** `rule window 2 false for 5: live 10 net of pending 6 leaves 4` lands |
| 21 | A-076, pure fix | `a_zero_amount_claim_and_a_zero_total_root_refuse_with_zeroamount` | **RED:** `claim a zero-amount leaf` lands and writes its marker; the zero-total root leg follows |
| 22 | A-077, pure suite pins | `a_challenged_root_stays_frozen_until_ruled_and_resolve_challenge_requires_a_challenge` — the two SAT-3 sentences moved into the doctrine suite | **GREEN BY DESIGN:** both doors stay `RootFrozen` after the window until a ruling; stands/false rulings still work after it; stands/false on an Active root are `RootFrozen` and do not waive its window |

**Local verification of the suite head.** Full pool run: **72 green / 9 expected RED** — 9 unit + 20 adversarial + 9 audit_session_c + 4 journey + 17 SAT-3 all green, and `m11_doctrine` **13 green / 9 RED** (the original twelve plus pin 22 green). `cargo fmt --all -- --check` clean; `cargo clippy -p pool --all-targets -- -D warnings` clean. The five new error names occur only in `errors.rs` under `src`, never in a handler.

**Branch head and CI verdict (workflow step 8).** Suite head **`8c9add77692b922e4418bc4787842f7ebf8c49c5`** is **pushed** on `m11/fix-suite`; draft PR [#7](https://github.com/Phat1911/Tributary/pull/7) is unmerged. `origin/main` remains `1492a115`; nothing was pushed to main. CI run [47487309094](https://github.com/Phat1911/Tributary/actions/runs/47487309094) is the intended **EXPECTED RED**: the Rust job's `Test` step fails only on the nine tests listed above (`m11_doctrine`: 13 passed / 9 failed); SBF build, fmt, both clippy legs, Dashboard, Dashboard E2E, OpenAI SDK contract and Supply chain are green. The Rust job's later gateway-binary and standing-pin steps are skipped after the expected `Test` failure, as on the earlier doctrine branches.

**Known limitations / GO-gate notes.**
1. **R3 conflicts with original doctrine test 5.** That test still says and asserts that stands waives the remaining window and pays inside it; SPEC D45 carries the same superseded sentence. The kickoff forbids editing any existing test or SPEC, so A2 leaves both untouched. No implementation can make original test 5 and new test 16 green together. The founder/director must retire or rewrite the old waiver through the doctrine-routing process before Session D; this is not permission for an implementer to edit a test.
2. **Instruction interfaces must carry the new facts.** A-068 needs `leaf_count` at posting; A-074/R6 needs the victim token account at ruling. The A2 false-ruling builder appends that account and the current program ignores the extra meta, which lets the valid control land before the new refusal is tested. Session D must extend the product interfaces and mechanically carry the facts through pre-existing harness builders without changing their assertions. Reservation and pending-slash accounting across roots are behavioral requirements; the suite deliberately does not prescribe a particular account-layout solution.
3. **RED stops at the first missing refusal.** On main, later legs in the same test are reviewed but not reached. The green valid controls before each first RED do execute (including the extra victim-account meta); complete end-to-end confirmation belongs to the fix session.
4. **Follow-ups excluded by the kickoff:** no recovery instruction for a stuck ProvenFalse root, no challenge-window parameterization, no devnet or mainnet action. `m11_audit_c.rs` is byte-identical; its PoCs are expected to go red when fixes land and are retired only by a later ruled step.

**Site restoration (workflow step 13).** No container, volume, network, database, bound port, docker-stack change or background service was created. All toolchain homes and generated logs stayed inside the repo's gitignored `target/`; the `target/a2-*` logs are retained as local evidence. Nothing was written to the home directory. The worktree after the PLAN commit is clean.

**Fast jump.** `programs/pool/tests/m11_doctrine.rs` (tests 13–22 plus additive fixture builders and literal-error pins) · `programs/pool/src/errors.rs` (five appended, unused variants 6021–6025) · `PLAN.md` (this entry). No other tracked file changed.

### 2026-12-05 — SAT-3: M11 adversarial audit (Session C, doctrine-suite step 14 — persona: web3 smart-contract security auditor + payment-fraud specialist; model GLM 5.4, not M11-B's)

**Scope:** attack BOTH the settlement implementation and its twelve-test suite — exploit attempts through the public instruction surface, threat-model-driven internals, and a recursive pass asking whether the suite encodes the doctrine. Branch `m11/audit-c`, cut from `origin/main` `6892137`. On-chain only, through solana-program-test; devnet out of scope. Rules honored: no product code and no existing test edited; `DIRECTOR.md` untouched; no key material read or printed; nothing merged, nothing pushed to main. Rules of engagement honored: every finding ships as a reproducible PoC; silence is documented, not assumed.

**Local loop:** works as the kickoff wrote it (toolchain inside the repo, `HOME` under `target/`, SBF rebuilt before every test run). Baseline before the audit: 54/54 on main, on the ELF whose sha256 (`3155eb73…`) is the hash `docs/devnet-m11.md` records for the devnet deployment — so every result below is about the bytes devnet runs.

**Findings — 10: 1 HIGH, 5 MEDIUM, 4 LOW** (rows in `AUDIT.md`, A-068..A-077; PoCs in the new `programs/pool/tests/m11_audit_c.rs`, each green when its flaw reproduces):
- **A-068 (HIGH, sentences 2 and 3):** a Merkle proof is bound to its leaf index only MODULO the tree depth — `verify_proof` never checks the index was consumed. One leaf + its valid proof pays once per index sharing its low bits (`2^(32-depth)` per leaf; every `u32` index for the one-leaf tree every devnet run has used). Any depositor takes the whole root's declared total through the direct door after the window; co-depositors get nothing and have no recourse. Not exploitable in the devnet runs so far only because each root declared a total equal to its single leaf.
- **A-069 (MED, item E):** `pause` gates `fund_bond` only — a PAUSED pool still posts roots, challenges, rules, slashes, and PAYS out of its vault. The documented compromise response does not stop the fastest drain.
- **A-070 (MED, item J — the liar):** the bond need not cover the root (a 1-micro-USDC bond backs a whole-vault root: 10,000,000 : 1), the detection budget is 100 slots ≈ 40 s, and a claim that paid is final.
- **A-071 (MED, item J):** a `RootStands` ruling waives the window and the operator may challenge its own root — the window collapses to the multisig's reaction time.
- **A-072 (MED, doctrine gap):** invariant 1 is a posting-time check — a renter refund (either door) after posting empties the vault under a live root; valid claims then fail at the Token program.
- **A-077 (MED, item H — the suite):** two mutants of a scratch COPY of the program pass all twelve doctrine tests: m1 (a challenged root unfreezes after its window — no test claims past the window on a `Challenged` root) and m3 (`resolve_challenge`'s "not challenged" gate deleted — README's named unpinned refusal).
- **A-073 (LOW, item D):** one transaction fee — 5,000 lamports, no rent, no bond — freezes a root until the multisig rules; a further fee re-freezes it after each in-window stands ruling.
- **A-074 (LOW, item D — proves A-066):** a `RootFalse` ruling can name an unpayable victim (root `ProvenFalse` for good), a stranger can crank that stuck slash into a black-hole account, and the ruling can name the operator itself.
- **A-075 (LOW, item C — the snapshot problem):** `SlashExceedsBond` reads the posting-time bond; two roots over one bond can each be ruled false for the full bond and the second slash is stuck forever.
- **A-076 (LOW, items A, F):** a zero-amount leaf claims "successfully" (marker + `ClaimPaid` for 0); a zero-total root posts.

**Attempted clean (documented silence — each is a passing `clean_*` test unless marked "by reading"):**
- **A. Merkle:** a leaf hash offered where an interior node belongs (second preimage); wrong depth (one sibling short, no proof at all); a trailing node after a valid proof; another leaf's proof; the right proof under the other-parity index; a tampered amount; duplicate leaves (each index pays once — modulo A-068); the same window posted twice and the identical root again (doctrine 7); two roots with one total (both post — by design).
- **B. Claim doors:** the assisted door to a wallet the depositor does not own (doctrine 4); the claim at `posted_at + 99` refuses and at `+ 100` pays; a spoofed clock (an all-zero stand-in for `post_root`, a stand-in and a missing account for `claim`) — Anchor's sysvar-address check refuses all three; a claim after a challenge, inside the window (doctrine 5) and past it (SAT-3 pin); the direct and the assisted door on a `ProvenFalse` and on a `Slashed` root; a replay through a second marker at the other parity (doctrine 3); a claim that would exceed the root (doctrine 12); a stranger as marker rent payer (by reading: a separate, signed account — nothing to front-run, nothing to exhaust but the stranger's own lamports).
- **C. Bond:** exactly-once of `slash_bond` (proven here, as asked); no unbond instruction exists (`unbond`, `withdraw_bond`, `claim_bond` → `InstructionFallbackNotFound`); the backend's raw signature cannot move the bond vault; a stranger cannot bond; `fund_bond(0)` is `ZeroAmount`.
- **D. Challenge:** `resolve_challenge` on a root that is not `Challenged` refuses `RootFrozen` (pinned by SAT-3 — unpinned by the suite, A-077); a non-admin cannot rule (the A-065 shape: the attempting key named and signing); `RootFalse` above the bond is `SlashExceedsBond` (doctrine 6); `RootFalse` with slash 0 executes as a zero slash (clean, by doctrine).
- **E. M8 regressions:** by reading — no M11 account list names the claim mint, a claim account, a prepaid record or Token-2022, so no M11 path can mint, burn, prepay or refund; the only M8 accounts M11 touches are `pool` (read-only everywhere) and `vault`.
- **F. Numbers:** a `u64::MAX` leaf with a valid proof is `PayoutExceedsTotal`; a declared `u64::MAX` and the vault plus one are `RootExceedsVault`; every `checked_*` holds (the two unchecked `i64` slot additions are unreachable — a slot never approaches `i64::MAX`, and an overflow would abort the transaction, fail-closed); no fee arithmetic and no unit conversion exists on chain.
- **G. Events:** on the paths the suite never walks (a re-challenge, two stands rulings on one root, an in-window claim on the waiver, a slash of zero) every state change emits exactly one event and the events-only mirror equals the chain.
- **I. `sol_sha256` via `unsafe`:** the syscall address recomputed from a copy of the murmur3 const fn (`sol_sha256` = 0x11f49d86, and `sol_log_` = 0x207559bd as an out-of-repo check); only 40- and 64-byte inputs are reachable, so the empty input and "near the buffer bound" cases do not exist.
- **Not attempted (honest limits, in `AUDIT.md`'s observations block):** the Squads 2-of-2 vote itself; a Token-2022 account as a claim destination; a bond funded by a different backend after a rotation; two windows' roots paying the same earnings; the off-chain 8% fee glue.
- **Observations, not findings (items K and L):** one key in every seat runs all fifteen instructions and empties every identity check of meaning (`k_one_key_in_every_seat_…`); the provider-terms line is README prose, with a proposed per-supplier tag design recorded.

**Verification:** full pool suite **71/71** on the real ELF rebuilt before the run — 9 unit + 20 adversarial + 9 audit_session_c + 4 journey + 12 doctrine + 17 SAT-3. `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean. Mutant evidence: the doctrine suite is 12/12 green against `target/sat3-mutants/elf-m1/pool.so` (sha256 `81f4c8d3…`) and `elf-m3/pool.so` (`3002de28…`); the SAT-3 pins fail on their mutant with "must be REFUSED".

**Branch and CI:** on `m11/audit-c`, pushed; main untouched (`0ae6659` on origin at close, not pushed to). The head carrying the PoC file, the AUDIT rows and the CI-trigger edit — `c988005` — is **GREEN on Actions**: run [47481704153](https://github.com/Phat1911/Tributary/actions/runs/47481704153), 5/5 jobs (Rust fmt + clippy + test with the SAT-3 file at 17/17 and the doctrine suite at 12/12; Supply chain; Dashboard; Dashboard E2E; OpenAI SDK contract). That run exists only because `m11/audit-c` was added to `ci.yml`'s push-trigger list (one line, the precedent the file's own comment sets for doctrine-suite branches; drop it when SAT-3 closes). The head you are reading adds A-068's fourth leg, one AUDIT sentence and this entry on top of `c988005`; its own run is the next one on the branch — read that verdict off Actions, not off this line

**Site restoration (workflow step 13):** nothing created outside the repo — no container, volume, network, database, port or background process; no docker stack touched (8111, 8112, 8113 untouched); no devnet call. The scratch mutants, their ELFs and the staging files live under gitignored `target/sat3-mutants/` and `target/sat3-tmp/` and were removed at close; the toolchain caches are the repo's own (`target/cargo-home`, `target/solana-4.1.2`, `target/home`). Worktree clean.

**Fast jump:** `programs/pool/tests/m11_audit_c.rs` (new — 17 tests: 9 PoCs `poc_a068…a076`, 2 pins `sat3_pin_*`, 4 controls `clean_*`, `k_*`, `i_*`) · `AUDIT.md` (A-068..A-077 + "SAT-3 observations") · `PLAN.md` (this entry). No source file under `programs/pool/src` and no existing test touched.

**For the director (routes back through the user):** A-068 is the one to fix first and it needs a doctrine sentence, not only a code edit ("a leaf verifies at exactly one index" — a leaf count on the root). A-069, A-071, A-072 and A-077 are doctrine questions; A-070, A-073 and A-074 want a ruling before any fix session. No test was weakened and none needs to change to go green on a fix: every PoC flips red the day its finding is fixed.

### 2026-12-03 — Supply chain: RUSTSEC-2026-0620 accepted (AUDIT.md A-067)

- **What:** CI's Supply-chain job (`cargo-deny`) failed on `b39ccd0`, a documentation-only commit, because the advisory database issued RUSTSEC-2026-0620 on 2026-11-29: a bug in the AVX-512 backend of `curve25519-dalek`, which our `Cargo.lock` carries as 3.2.0 and 4.1.3 through Solana's `ed25519-dalek`.
- **Why accepted, not upgraded:** the backend is reachable only on a nightly toolchain; we build on stable with no target-cpu flags, so no build of ours enables it. The patched release is 5.1.0, which Solana's tree does not use, so no 3.x/4.x upgrade exists. Dependency justification (workflow step 10): no dependency version changed; one documented ignore was added to `deny.toml`, with the reasoning recorded as A-067 in `AUDIT.md`.
- **Evidence:** advisory https://rustsec.org/advisories/RUSTSEC-2026-0620; the failing run 47033013185; the build-flag checks listed in A-067.

### 2026-11-28 — SAT-2c: the slash on devnet — a false ruling, an executed slash, a refused claim

**Scope (kickoff SAT-2c).** Branch `m11/devnet-slash` from main `1069d44`.
Post a third root (window 1795831844), challenge it inside the window from
the rogue-upgrader key, rule it `RootFalse { slash_amount: 50,000, victim:
the custodial renter }` through the 2-of-2, crank `slash_bond`
permissionlessly, prove that a claim on the slashed root is refused, write
the evidence, push. DEVNET ONLY; no product-code changes; every number read
back from the chain; hard 90-minute box.

**Outcome.** All requested transactions are on devnet (17:04–17:05 +07:00):

- **Preflight** at slot 527188963: escrow 150,960; bond vault 149,040;
  multisig live index 12; program authority still the vault; pool active;
  no root for window 1795831844; renter's USDC token account 19,849,040.
- **Root 3:** window 1795831844, one leaf
  `Ah3TyjuC3agXQcsYty1VpNBWLRg4DkFWkhugsyoGLUuJ` / **100,000**; post sig
  `3EwF9YTe…` @527191516; root `6491XukKY4bzCr6FcPmCF5SStW5VAZGzgHRRypZH4Dr7`;
  merkle root `0xd9c53526…feb9a3a` (the same leaf as Part 2, so the same
  one-leaf root); bond snapshot 149,040.
- **Challenge:** rogue-upgrader `DtNTR9Nn9A7Ld1j3KRGoxVC18oeazSRKrD7MZydTxjgk`
  signed, 20 slots after posting; sig `5nkt9mFf…` @527191536; root became
  `Challenged`. Evidence: a 123-byte SAT-2c statement committed on-chain as
  SHA-256 `0x22c8492b…14d467` (recomputed independently with `sha256sum`).
- **2-of-2 ruling, proposal index 13 — `RootFalse`:** create `5ZwPwxGK…`
  @527191663; founder approval `5dn4BLNi…` @527191673; teammate-rotated
  approval `4f9frHbS…` @527191683; execute `5EJEwAd8…` @527191692. The
  executed inner instruction decodes to
  `resolve_challenge(1795831844, RootFalse { slash_amount: 50000, victim: Ah3TyjuC… })`.
  Root read back `ProvenFalse` with `ruled_slash=50000` and
  `victim=Ah3TyjuC…`; the bond vault still read 149,040 — a ruling only
  records.
- **Slash (permissionless):** `slash_bond` sig `3CzUi4ds…` @527191774. The
  ONLY signing key on the transaction is its fee payer (the deploy key —
  not the backend, not a multisig member); the pool program asks for none.
  Read-back: bond vault 149,040 → **99,040**; bond record → **99,040**;
  renter's token account 19,849,040 → **19,899,040**; escrow unchanged
  150,960; root **Slashed**; `BondSlashed` event `amount=50000
  bond_after=99040`.
- **Claim on the slashed root — REFUSED:** assisted claim sig `4yeTfKsD…`
  @527191834 landed as a failure and read back
  `InstructionError(1, Custom(6015))`; program log: `RootFrozen`, 6015,
  “Root payouts are frozen — the root is not Active.”; `custom program
  error: 0x177f`. No marker, `paid_out=0`, both token balances delta 0;
  only the 5,000-lamport fee was charged.
- **Final read-back** at slot 527192269: root `Slashed` (`ruled_slash`
  50,000, victim `Ah3TyjuC…`, paid_out 0); bond 99,040 / 99,040; renter
  token account 19,899,040; escrow 150,960; multisig `transaction_index`
  13; pool active; upgrade authority still the Squads vault. The closing
  balances were then re-read from raw RPC JSON with no tool code involved
  and agree on every number.
- **Evidence:** `docs/devnet-m11.md` Part 3 (§§20–28) and
  `deploy/devnet-m11.json` `slash`. Ops logs are gitignored under
  `target/soak-logs/m11-slash-*.log`.

**Kickoff wording corrected against the program contract (no product
change).** The kickoff named the ruling's `victim` as "the custodial renter
key's USDC token account". The program compares `slash_bond`'s destination
OWNER with the recorded victim (`WrongDestinationOwner`), so `victim` had
to be the renter KEY `Ah3TyjuC…`; its USDC token account `3GuSWoYU…` is the
slash destination. Read literally, the ruling would have executed with a
slash that can never run — the root `ProvenFalse` for good. The ops tool
now checks the victim's token account BEFORE a proposal index is spent.
Recorded as AUDIT A-066 (low, ops observation; the next free id is A-067).

**Limitations (honest).**
1. The refused claim used the ASSISTED door only. The direct door was not
   separately exercised against the slashed root; the status gate that
   refuses is the same line for both doors, and the on-host suite pins both.
2. The ruling executed 176 slots after posting — after the natural 100-slot
   window had already closed (the same timing as Part 2). A root stays
   frozen while it is `Challenged`, so the timing does not change the
   outcome.
3. A second `slash_bond` on the slashed root was NOT attempted on devnet
   (outside the kickoff's list). Exactly-once (`RootNotProvenFalse`) is
   pinned by the on-host doctrine suite only.
4. On devnet the custodial renter and the depositor are one key, so the
   slash's victim is the same token account Part 2's direct claim paid. The
   slash leg itself is exactly +50,000 to that account from the BOND vault;
   the escrow never moved.
5. Ops tooling only changed under `scripts/`; `programs/`, `crates/`,
   `apps/`, and `migrations/` are untouched. No dependency was added or
   changed: two small inline decoders (base64, base58) keep the standalone
   soak crate's `Cargo.toml` and `Cargo.lock` byte-identical.

**Push state + CI verdict of the pushed heads.** `m11/devnet-slash`
**pushed**: evidence head `81ba51562ad6f4082652b659b2a08f2d01c9ba17` → PR
[#4](https://github.com/Phat1911/Tributary/pull/4) (base main; not merged —
the founder's call). CI verdict of `81ba515`: **GREEN —
[run 46134374852](https://github.com/Phat1911/Tributary/actions/runs/46134374852)**,
all five jobs success (Rust fmt/clippy/test dual-DB, Dashboard
lint+typecheck+build, OpenAI SDK contract J7, Playwright E2E J6/F1,
cargo-deny). The first docs-only close-out head
`47ce8a98b222b3a62914b735b8f601e2c2a29f32`: **GREEN —
[run 46134870248](https://github.com/Phat1911/Tributary/actions/runs/46134870248)**,
all five jobs success. The branch CI ran via the `pull_request` trigger
(the push trigger covers main + the two doctrine-suite branches only).
**`main`: this session pushed NOTHING to it.** The branch was cut from
`1069d44`; while the session ran, the founder pushed two README-only
commits from elsewhere, so `origin/main` is now `0163f5c` — no file overlap
with this branch, and PR #4 reports `MERGEABLE` (a trial merge is clean).
This work reaches `main` only when PR #4 is merged. (An earlier wording of
this paragraph said remote `main` was still `1069d44`; that was written
without a fresh fetch and is corrected here.) This correction rides a
second docs-only commit, whose own head's CI is reported in the session
close-out.

**Fast jump (this session).** `scripts/devnet-soak/src/bin/m11_sync.rs`
(SAT-2c subcommands `resolve_false`, `slash_bond`, `claim_slashed`,
`tx_readback`; an optional evidence argument on `challenge`; the Part-2
refusal procedure now shared by both refused claims) · `docs/devnet-m11.md`
(Part 3) · `deploy/devnet-m11.json` (`slash`) · `AUDIT.md` (A-066) ·
`PLAN.md` (this entry).

### 2026-11-28 — SAT-2b: challenge, 2-of-2 ruling, and direct-door claim on devnet

**Scope (kickoff SAT-2b).** Branch `m11/devnet-proof` from main `7f88988`.
Continue the SAT-2 devnet proof with the half the reviewer asked for: prepay the
custodial renter again, post a second root, challenge it with a key that is
neither operator nor multisig member, land the frozen-claim refusal, rule
`RootStands` through the 2-of-2, then claim through the depositor's own key.
DEVNET ONLY; no product-code changes; every number read back from the chain.

**Outcome.** All requested transactions are on devnet:

- **Preflight** at slot 527097327: escrow 50,960; multisig live index 11;
  program authority still the vault; pool active.
- **Prepay 200,000 micro-USDC:** sig `2AVtEgsD…` @527099584; escrow 50,960 →
  **250,960**; renter prepaid record **400,000**.
- **Root 2:** window 1795831843, one leaf
  `Ah3TyjuC3agXQcsYty1VpNBWLRg4DkFWkhugsyoGLUuJ` / **100,000**; post sig
  `5JZUU6td…` @527099690; root `HNVozXXxMsheuDSZEgSYL5J84mBAczqjGpNpPXME9VGt`;
  merkle root `0xd9c53526…feb9a3a`; bond snapshot 149,040.
- **Challenge:** rogue-upgrader `DtNTR9Nn9A7Ld1j3KRGoxVC18oeazSRKrD7MZydTxjgk`
  signed; sig `2GfqoxhM…` @527099746; root became `Challenged` inside the
  100-slot window. The 40-byte reviewer evidence string is committed on-chain
  as SHA-256 `0x42c5e309…1405bdb` (the program field is `[u8; 32]`).
- **Frozen refusal:** assisted claim sig `5VhiGct8…` @527099823 landed as a
  failure and read back `InstructionError(1, Custom(6015))`; program log:
  `RootFrozen`, 6015, “Root payouts are frozen — the root is not Active.” No
  marker, no balance movement, `paid_out=0`.
- **2-of-2 ruling, proposal index 12:** create `58mFvT4f…` @527099880;
  founder approval `5ADanFEF…` @527099889; teammate-rotated approval
  `nG759GoZ…` @527099899; execute `Nwg7BhMM…` @527099908. Root read back
  `Active` with `stands_ruled=true`.
- **Direct claim:** after slot 527099987 ≥ posted_at + 100 + 5, depositor
  `Ah3Tyju…` was fee payer, claim authority, and marker rent payer; sig
  `3bRK6dtn…` @527099994. Read-back: depositor ATA 19,749,040 → **19,849,040**;
  escrow 250,960 → **150,960**; marker `HvhdUe4f…` amount 100,000; root
  `paid_out=total_payout=100000`; decoded `ClaimPaid` event matches all fields.
- **Final read-back** at slot 527100548: escrow 150,960; bond 149,040;
  multisig transaction_index 12; pool active; upgrade authority still the
  Squads vault.
- **Evidence:** `docs/devnet-m11.md` Part 2 (§§11–19) and
  `deploy/devnet-m11.json` `proof`. Ops logs are gitignored under
  `target/soak-logs/m11-proof-*.log`.

**Limitations (honest).**
1. The program accepts a 32-byte evidence commitment, while the reviewer text
   is 40 bytes. The chain stores SHA-256 of the exact text; the preimage is
   printed in the evidence doc for independent hashing.
2. The ruling executed after the natural 100-slot window had already closed
   (the ops sequence itself took longer than the devnet demo window). The
   direct claim still waited for the window target as instructed, and the root
   records the multisig's `stands_ruled=true` ruling.
3. The devnet custodial renter and depositor are the same key/ATA, matching the
   M8 shape. The direct-door claim nevertheless used only the depositor key as
   authority, fee payer, and marker-rent payer; the backend did not sign it.
4. The intentional failed claim paid only its 5,000-lamport fee; the atomic
   refusal moved no USDC and created no marker.
5. Ops tooling only changed under `scripts/`; `programs/`, `crates/`, `apps/`,
   and `migrations/` are untouched.

**Push state + CI verdict of the pushed head.** `m11/devnet-proof` **pushed**,
proof head `af7e14f15d1cd59942b897bfcb9db2c765a7a20c` → PR
[#3](https://github.com/Phat1911/Tributary/pull/3) (base main). CI verdict of
`af7e14f`: **GREEN — [run 46105939579](https://github.com/Phat1911/Tributary/actions/runs/46105939579)**,
all five jobs success (Rust fmt/clippy/test dual-DB, Dashboard
lint+typecheck+build, OpenAI SDK contract J7, Playwright E2E J6/F1,
cargo-deny). The branch CI ran via the `pull_request` trigger; this PLAN line
rides a docs-only close-out commit, whose final-head CI is re-checked and
reported at close-out.

**Fast jump (this session).** `scripts/devnet-soak/src/bin/m11_sync.rs`
(SAT-2b subcommands: post_root, challenge, claim_frozen, resolve_stands,
direct_claim, chain read-backs) · `docs/devnet-m11.md` (Part 2) ·
`deploy/devnet-m11.json` (`proof`) · `PLAN.md` (this entry).

### 2026-11-28 — SAT-2: M11 on devnet — 2-of-2 upgrade + a PAID claim

**Scope (kickoff SAT-2).** Branch `m11/devnet-sync` from main `02cbac8`. Build M11, write a fresh buffer, hand its authority to the vault, extend ProgramData if needed, upgrade through the 2-of-2 (today's members), verify, fund devnet keys, prepay into the vault, run a real settle, write the evidence + machine record, commit/push. DEVNET ONLY; no product-code changes.

**Outcome.** All steps green, live on devnet:

- **Build:** M11 ELF 406,128 B (sha256 `3155eb73…`), `cargo-build-sbf --arch v3`; program id in `target/m8-keys/pool-program.json` = `9pEmyx…` ✓.
- **Buffer** `7bmhiCZ1…` (fresh keypair in `target/m11-keys/`), authority handed to the vault (sig `4xVgtvGz…` @527060524; verified at bytes 5..37 — lesson 2).
- **Extend FIRST:** ELF (406,128) > allocated (348,736) → `solana program extend … 65536` top-level, deploy key paid (sig `22vzNRpE…` @527060660); ProgramData now 414,317 B. Lesson 1.
- **Upgrade via 2-of-2, proposal index 11** (live index 10 + 1; stale 7/8 skipped — lesson 3): create+proposal `5YhVWgjU…` @527064246, approve founder `5ShnAmi9…` @527064255, approve teammate-rotated `2KvuggXA…` @527064264, **execute `37JFtEwY…` @527064271**. Slots 527064235 → 527064273.
- **Post-upgrade:** authority STILL the vault; pool admin/backend unchanged; pool ACTIVE (paused=0 — no resume needed).
- **Money:** airdrop rate-limited (3 attempts) → founder topped backend SOL via faucet.solana.com (5 SOL); Circle faucet API confirmed still retired → founder claimed 20 USDC via browser to the backend ATA `7x8yfjE…`; renter wallet still held 20 USDC. `prepay_renter` 200,000 micro into the vault (`5jU52D22…` @527073092).
- **Settle run (the founder's video numbers):** window 1795831842, one leaf 149,040 (162,000 burn − 8% fee 12,960). `fund_bond` 149,040 (`35EmRfxT…` @527077528) → `post_root` (`rCCt6PWn…` @527077535, root account `AyNb6DyM…`) → 100-slot window → **`claim` PAID 149,040** (`278rWKHN…` @527077652). Read back: root total_payout 149,040 == paid_out 149,040; claim marker `G2pUPk4J…` amount 149,040; escrow vault 200,000 → 50,960; depositor ATA +149,040 exactly.
- **Evidence:** `docs/devnet-m11.md` (every sig with solscan + explorer links, slots, accounts, what to click) + `deploy/devnet-m11.json`.

**Found LIVE and fixed (ops tooling only; NOT product code — rule: no product-code changes held).** The Associated-Token-Account program was REDEPLOYED: canonical `…JA8knL` on mainnet AND devnet, the legacy `…JA8knN` deployment gone. The M11 glue and the M8 soak client carried the stale `…knN` id (one byte: `0x5b`→`0x59`), which derives a non-ATA address and calls a nonexistent program — the settle run failed closed on it before the fix. Fixed in `scripts/devnet-m11/src/main.rs`, `scripts/devnet-soak/src/main.rs`, `scripts/devnet-soak/src/bin/m11_sync.rs`. Bonus correction: M8's "provisioned, not derived" renter wallet was the canonical ATA all along (the stale id made it look underivable). The Circle API retirement is re-confirmed (404 + reCAPTCHA).

**Limitations (honest).**
1. The M11 glue change is a program-ID constant correction in an ops crate (plus the same stale constant in the M8 soak client) — zero changes under `programs/`, `crates/`, `apps/`, `migrations/`. The upgraded program is byte-for-byte the M11-B code CI already tested.
2. The claim used the assisted door (backend signs). The direct door and challenge/slash paths are pinned by the on-host doctrine suite, not exercised on devnet this run.
3. The escrow vault intentionally retains 50,960 micro-USDC (the renter's unspent prepay remainder). The bond (149,040) stays bonded — no slash was ruled, so `slash_bond` correctly has nothing to do.
4. The renter and the depositor are the same custodial key on devnet (M8 shape); the depositor wallet's NET movement is −50,960 across prepay+claim, while the claim leg alone is exactly +149,040.
5. The stale approved-but-unexecuted Squads proposals 7 and 8 remain on the multisig (unexecutable by construction; clearable by a `transaction_accounts_close` vote if the founder wants them gone).

**Push state + CI verdict of the pushed head.** `m11/devnet-sync` **pushed**, head `6ad6a0a9c607e173e834daebf10cc8cd42fde614` → PR [#2](https://github.com/Phat1911/Tributary/pull/2) (base main). CI verdict of head `6ad6a0a`: **GREEN — [run 46099115612](https://github.com/Phat1911/Tributary/actions/runs/46099115612)**, all five jobs success (Rust fmt/clippy/test dual-DB, Dashboard lint+typecheck+build, OpenAI SDK contract J7, Playwright E2E J6/F1, cargo-deny). The branch's CI ran via the `pull_request` trigger (the push trigger covers main + the two doctrine-suite branches only). This PLAN entry rides a docs-only follow-up commit; the final head's CI is re-checked and reported at close-out.

**Fast jump (this session).** `scripts/devnet-soak/src/bin/m11_sync.rs` (new: preflight/upgrade/resume/prepay/ata_probe/settle_verify) · `scripts/devnet-soak/{Cargo.toml,Cargo.lock}` (anchor-spl 0.29.0 cross-check, same pinned tree) · `scripts/devnet-soak/src/main.rs` + `scripts/devnet-m11/src/main.rs` (stale ATA id fix) · `docs/devnet-m11.md` · `deploy/devnet-m11.json` · `PLAN.md` (this entry). Run inputs kept in gitignored `target/m11-keys/` (buffer.json, payouts.json) and `target/soak-logs/`.

### 2026-11-27 — M11-B: settlement implemented to green (doctrine-suite Session B) — 54/54, demo slice 8/8, GLUE + IDL shipped

**Scope (kickoff M11-B).** Implement the M11-A stub contract to green on `m11/doctrine-suite` (never edit a test — rule 6, step 14), in the kickoff's order: (1) SHA-256 by the `sol_sha256` syscall + the four hash helpers, (2) `fund_bond` + `post_root`, (3) `claim` → the demo slice, (4) `challenge`/`resolve_challenge`/`slash_bond`, (5) events, (6) optional IDL, plus the devnet GLUE. main untouched.

**Outcome.** The full pool suite is **54/54 green**: 9 unit + 20 adversarial + 9 audit_session_c + 4 journey + **12 m11_doctrine** (the twelve-sentence suite, including the demo slice 1,2,3,4,7,10,11,12 = 8/8). fmt + clippy clean (`-D warnings`). No new dependencies.

- **SHA-256 (A-063).** `settlement::sha256` by the `sol_sha256` syscall (GO-gate R1, road (b)). The first attempt used `extern "C"` — wrong for this toolchain (`sbpfv3-solana-solana`, platform-tools v1.54 uses **static syscalls**: the loader leaves no relocations, so the extern symbol is never bound and the VM dies with `exceeded max BPF to BPF call depth`). The sound road is the one `solana_define_syscall::define_syscall!` expands to: compute `murmur3_32("sol_sha256")` at compile time (a verbatim, dependency-free copy of the macro's const fn), transmute it to the documented fn-pointer type, and call it. Independently cross-checked against `sol_log_` = 0x207559bd. `leaf_hash`/`node_hash`/`verify_proof` follow the published recipe (index-bound proofs); AUDIT A-063 records the `unsafe` and its soundness.
- **Six handlers.** `fund_bond` (bond from the operator's own wallet + record increment + `BondFunded`); `post_root` (invariant 1 `RootExceedsVault` before any write; the root's every field initialized; `RootPosted`); `claim` (the pinned check ORDER — status `RootFrozen`, window `ChallengeWindowOpen` unless `stands_ruled`, proof `InvalidProof`, the two doors `ExitAuthority`, declared total `PayoutExceedsTotal` — then the vault transfer, the marker, `paid_out += amount`, `ClaimPaid` with the A-042 reload); `challenge` (inside-window only, else `ChallengeWindowClosed`; clears `stands_ruled`); `resolve_challenge` (`RootStands` → `Active` + waiver; `RootFalse` → record exact slash + victim, capped by the posting-time bond snapshot else `SlashExceedsBond`); `slash_bond` (status `RootNotProvenFalse` before the destination-owner check, then EXACTLY the ruled amount to the recorded victim; `BondSlashed`).
- **Two suite construction bugs (founder ruling, in-session).** Found and proven while implementing; the founder authorized the test/harness edits (rule 6, step 14 routing).
  - **A-064:** the GO gate added `paid_out` (invariant 12) without flipping `claim`'s root writable. `paid_out` persistence needs BOTH `mut` on the `Claim` struct (Anchor serializes back only `mut` accounts) AND a writable harness meta (the SVM rejects read-only data changes). Without it claims either fail `ConstraintMut` or — worse — silently leave `paid_out` at 0, which would UN-ENFORCE invariant 12's ceiling. Fixed: `mut` in `settlement.rs` + `AccountMeta::new` in `tests/common/mod.rs:1368`. Proof: the suite is 12/12 with both.
  - **A-065:** invariant 5's non-multisig resolve leg built the instruction with the real admin's account but signed with a rogue/backend key → `Transaction::sign` panics host-side (`KeypairPubkeyMismatch`) before the program runs. Every earlier step of test 5 already passed (`ChallengeWindowOpen`, `Challenge`, `RootFrozen` both doors). Fixed: the leg names the ATTEMPTING key as `admin_authority` so the program's `has_one` gate fires the intended refusal; the state pin is unchanged.
- **GLUE `scripts/devnet-m11/`.** A thin standalone ops crate (modelled on `scripts/devnet-soak/`, own workspace + committed lock): reads the payouts JSON (`[{depositor, amount}]`, the `POST /settle` shape), builds the tree with the SAME recipe (`src/merkle.rs`), and submits `fund_bond` → `post_root` → (after the 100-slot window) one assisted-door `claim` per leaf to each depositor's USDC ATA (created idempotently if missing). Every instruction hand-built (discriminator + hand-serialized args + seed derivation), no anchor client. Devnet USDC only. Verified offline: builds; the Merkle self-check passes (proofs reach the root for sizes 1..=9; wrong index / tampered amount fail). A full devnet run needs a funded backend keypair + network (demo-time).
- **IDL `programs/pool/idl/pool.json`.** Built with the Anchor CLI 1.2.2 (`anchor idl build`) — all 15 instructions, 14 events, the settlement types, 21 errors. Reproduction documented in the commit message (a scratch workspace with the `idl-build` feature + a root `Anchor.toml`); the feature's toml-parsing deps were deliberately NOT committed, so the lock carries no new dependency.

**Limitations (honest).**
1. The suite fixes are test/harness edits the founder authorized in-session (rule 6, step 14). The director reviews the diff at the retro — both are construction fixes that make the suite express its stated doctrine, never weakenings.
2. `resolve_challenge` refuses unless the root is `Challenged` (a ruling answers a challenge). The suite never resolves a non-challenged root, so this gate is unpinned; it is the smallest sane reading of "the multisig rules ON A CHALLENGE".
3. The `SlashExceedsBond` ceiling reads the root's posting-time bond SNAPSHOT (per the `SettlementRoot.bond` doc). A root posted before another root's slash could in principle be ruled up to its snapshot while the live bond is lower; the token transfer then fails at crank time (atomic, no state moves). Unpinned by the suite.
4. Settlement instructions other than `fund_bond` are NOT pause-gated (the M8 circuit breaker) — the stub docs name pause only for `fund_bond`; M11 gives admin the challenge/resolve levers instead. A doctrine question for the director if pause should also halt payouts.
5. The GLUE is verified offline (build + Merkle self-check) but not run against live devnet (needs a funded backend keypair + network). The IDL was generated from a standalone copy of the program source (identical src), not from `programs/pool` directly, because `anchor idl build` compiles the whole agave dev-test tree on this 7 GB machine.

**Fast jump (this milestone).** `programs/pool/src/lib.rs` (six handlers) · `programs/pool/src/settlement.rs` (four hash helpers, `Claim` struct `mut`) · `programs/pool/tests/common/mod.rs` (A-064, one word) · `programs/pool/tests/m11_doctrine.rs` (A-065, the non-multisig leg) · `AUDIT.md` (A-063, A-064, A-065) · `scripts/devnet-m11/` (new GLUE crate) · `programs/pool/idl/pool.json` (new tracked IDL) · `PLAN.md` (this entry).

### 2026-11-26 — SCREEN-1: the settlement screen, part 1 (runbook step card — persona: senior front-end engineer shipping ONE small, complete screen)

**Scope (kickoff):** ONE new page, `apps/dashboard/app/org/settlement/page.tsx`, plus a nav link — pick a root pool (kind `"root"`); a depositor table from `GET /api/v1/pools/{id}/bucket-positions` (provider, model family, contributed, burned, earned — readable dollars, exact micro-USD on hover); a "Settle last hour (8%)" button → `POST /api/v1/pools/{id}/settle {from_ms, to_ms, fee_bps: 800}`; the response under it (each payout, the fee, the undistributed remainder). Reuse the primitives; no new dependencies, no design-system change, no charts, no i18n. Out of scope: a deposits form, root/claim status, any gateway change, `programs/`. Hard cap 4 hours. Started from clean `main` @ `3a57262`.

**Implemented (one line per item — path + what it proves):**
- `apps/dashboard/app/org/settlement/page.tsx` (new — the screen): the picker offers only `kind === "root"` (both endpoints refuse org pools with a 400); one row per (depositor, provider, model family) with a totals footer; **Settle** posts `{from_ms: now − 1 h, to_ms: now, fee_bps: 800}` and lays the answer out under the button — the window, four figures (Distributable · Fee (8%) · Paid out · Undistributed), the payouts. It shows on screen the invariant `fee + Σ payouts + undistributed == distributable` and D43 (a depositor with no burn earns nothing).
- `apps/dashboard/components/app-shell.tsx`: the sidebar item **Settlement** — `org_admin`, right after Organization, the same gate as every other `/org/*` page.
- `apps/dashboard/lib/api.ts`: `BucketPosition`, `SettleRequest`, `SettlePayout`, `SettleResponse` — mirrors of the Rust view structs in `crates/gateway/src/m9_api.rs`.
- `apps/dashboard/lib/format.ts`: `formatMicroUsdExact` (exact dollars, BigInt integer math, nothing rounded) and `formatMicroUsdRaw` (the hover label). The cent-rounding `formatMicroUsd` is untouched.
- `docs/founder-journey-settlement-screen.md` (new): the founder's manual journey (workflow step 12) — getting the page into an image, Part A on the demo stack, Part B a clean-room repeat with fixed numbers, and the teardown.

**Decisions (each is a one-line change if ruled otherwise):**
1. **Exact dollars, not cents.** `formatMicroUsd` renders the real figures as `$0.00` (one request burns ≈ 2,850 micro-USD): the table would have been a wall of zeros. `formatMicroUsdExact` shows every digit that is not a trailing zero and never trims past the cent — 2,850 → `$0.00285`, 5,000,000 → `$5.00`, 3,000,001 split over two buckets → `$1.50` + `$1.500001` — and the hover text carries the exact integer.
2. **"micro-USD", not the kickoff's "micro-USDC".** These are the off-chain books (D40: the claim records the micro-USD valuation; USDC is the on-chain payout token), and every tracked source names the unit micro-USD.
3. **The link is `org_admin`-only.** A `create-admin` account is a HOST admin and will not see it; the page itself works for a host admin at `/org/settlement/`, because the API allows it. This is the existing convention for `/org/*`, and the journey leads with it.
4. **One click posts the run — no confirm dialog.** The kickoff names a single button; its label states the action, the window and the fee, and the card says a run cannot be undone.
5. **A lost answer is retried with the SAME window.** The window is the server's idempotency key. If a settle gets no HTTP answer at all, every further click resends that window: it replays the stored answer, so the run can neither settle twice nor have its payouts replaced by an empty later run. Any HTTP status (refused, conflicted, failed) lets the next click open a fresh window.
6. **The copy says "Pays every unsettled burn", not "the last hour's burn".** Attribution is delta-based (`burned − settled_burn`, the director's 2026-11-19 ruling): the window names the run and keys its idempotency; it is not a time filter.
7. **"Last hour" is the rolling window `[now − 1 h, now]`** from the browser clock; the server only requires `from_ms < to_ms`.
8. **A-061 is recorded, not fixed** — gateway code and tests are outside this scope (workflow step 14: findings route back through the user to a fix session).

**Verification:**
- **Gates (final tree):** `pnpm -C apps/dashboard lint` ✓ (the four touched files linted one by one: 0 errors, 0 warnings) · `tsc --noEmit` ✓ (all three new/changed sources confirmed inside the program) · `pnpm build` ✓ (`/org/settlement` among 13 routes) · `pnpm build:export` ✓ (`out/org/settlement/index.html`, the artifact the Dockerfile bakes). No committed `any`.
- **The formatter, against an independent oracle:** 12,084 values — edges, every power of ten ±1 up to the safe-integer ceiling, the 2^53 boundary, negatives, NaN/±Infinity, 12,000 seeded random values across six magnitude bands — formatted by the TypeScript and by a separate Python-integer implementation: **0 mismatches**. The two values beyond 2^53 render `—` by the documented guard.
- **The page in Chromium, through the BAKED path:** the existing image `tributary:m9exp` run as a throwaway container with this checkout's `out/` bind-mounted over `/usr/share/tributary/dashboard` — the old binary serving the new dashboard, exactly as a rebuilt image would. Data staged through the public API only (2 orgs, 3 pools, 4 depositors across 5 buckets, 14 metered requests through the repo's mock upstream). **46 checks, 0 failed**, each against an independent expectation rather than against the page itself: every cell's text equals the oracle and its hover title equals the API's integer; the payout rows equal a JS port of `split_settlement` AND the API's verbatim replay of the same window; the identity holds in exact micro-units (37,800 = 3,024 + 34,776 + 0); each row's `earned` grew by exactly its payouts; the lost-answer path (the request reaches the server, the response is dropped) gives a plain-language error, then a retry with the identical window returns the payouts; an empty root pool rests the button and says why; an org holding only a V1 pool gets "No root pool yet"; a host admin gets no link but the page works. No page errors.
- **The founder journey, by executing its own blocks:** the doc's seven `bash` blocks were extracted mechanically and run in order in one shell (the image build skipped — not this session's to run; the §0 check run against the OLD image, where it correctly reports the missing file). **21 checks, 0 failed**: B2's positions JSON and B8's replay came back byte-for-byte as the strings the doc states, and every figure in B3–B7 matched. Executing the doc found and fixed three defects in it: a `TAG` redefinition that silently overrode the preview tag, an unbounded health wait, and a hint that overflowed its box.
- **Journey proof (workflow step 12):** the API journey — root pool → deposit → burn → settle → replay — is already walked through the public API by `crates/gateway/tests/m9_doctrine.rs` (invariants 1 and 2) and `m9d_fix_pins.rs`; this session adds the written manual journey for the UI-visible half.

**Known limitations / for the director (nothing below was changed):**
1. **A-061 — OPEN, high (worker's assessment): a residual of A-050**, found by accident while staging this screen's data; PoC and both controls in AUDIT.md. Not triggerable with a single provider name, so a one-provider Gemini demo is safe as long as every deposit uses the same `provider` string. It needs a ruling and a fix session.
2. **A-062 — observation:** a failed upstream answer burns the reserve estimate (the A-053 floor), so a wrong `base_url` costs credits per failed request. The screen shows that faithfully.
3. **No automated browser test ships with the page.** The kickoff's done-when names the manual journey, and CI's Playwright job does not cover the new page. The 46-check walk and the journey dry-run were throwaway harnesses, removed at close (step 13); turning the walk into a committed spec under `apps/dashboard/e2e/` first needs the e2e runner to provision a root pool with burned traffic — a small follow-up if wanted.
4. **Hover uses the native `title`**: the dashboard has no tooltip primitive and the scope adds none. It is not reachable by touch or keyboard and does not appear in screenshots, so the journey states the expected tooltip text instead.
5. **On `/org/settlement/` the sidebar highlights both "Organization" and "Settlement"** — the shell's `pathname.startsWith(item.href)`, shared by every existing sub-page.
6. **A figure above 2^53 micro-units renders `—`** rather than a wrong number: a JSON number cannot carry it exactly.
7. **The journey's Part A was not executed here** — it needs the real Gemini key and the demo stack, both protected or absent. Its values are the runbook's, and its PASS column states relationships, not numbers. Part B and the §0 check were executed.
8. **SPEC.md is untouched.** §14 has no tracker line for SCREEN-1 (a runbook step card, not a milestone), so nothing was ticked and no spec text changed. No dependency was added or changed (workflow step 10: nothing to justify).

**Session residue (step 13) — everything below was removed at close, and the removal verified:**
- Containers `tributary-screen1-check`, `tributary-screen1-upstream`, `tributary-screen1-upstream2`, `screen-journey-gw`, `screen-journey-mock` — each removed with `docker rm -f -v`, which also removes its anonymous `/data` volume. The final container, volume and network lists were compared with a snapshot taken before this session created anything: nothing of this session remains.
- Network `screen1-net` — removed. It carried an explicit subnet because this machine's daemon refuses any new bridge (pre-existing, item 1 below).
- Port 8147 (bound to 127.0.0.1 only) — released. No mock ever listened on a host port: both mocks ran as containers with no published port.
- No host process outlived the session — each run closed its own Chromium; `pgrep` is clean.
- The harness under `target/screen1-check/` (scripts, a private env file holding throwaway credentials, state, logs, screenshots, the Docker snapshot) — removed with a guarded delete; `target/` is otherwise untouched (31 entries besides it, before and after).
- No file was created outside the repo: the `/tmp` scratch was deleted in the command that created it, and no browser was installed (`~/.cache/ms-playwright` does not exist — Chromium came from the pre-existing `target/pw-browsers`).

**Kept on purpose (deliberate deliverables):** two screenshots of the final tree, in the repo's designated gitignored evidence folder — `apps/dashboard/test-results/screen1-settlement-books.png` and `apps/dashboard/test-results/screen1-settlement-settled.png`.

**Inherited or pre-existing — NOT this session's, not touched, listed so that nobody inherits a surprise:**
1. **Docker cannot allocate a new bridge network from its predefined pools** ("all predefined address pools have been fully subnetted"), although only a handful of bridges exist. Inspect with `docker network ls`. Not diagnosed further (no readable `/etc/docker/daemon.json`); any throwaway network on this machine needs `--subnet`, as this session's did.
2. **The demo stack appeared mid-session** — `tributary-m9exp` (0.0.0.0:8113), `m9exp-upstream`, the volume `m9exp-data` and the network `m9exp-net`, created 2026-11-26 19:01–19:04 local time by someone else while this session ran. Protected and untouched: this session used port 8147 only, and its only contact was read-only (`docker inspect`, plus one `GET /org/settlement/` on 8113 that returned 404 — which confirms that the demo stack serves the OLD dashboard, and that this session's rebuilds of `apps/dashboard/out` never leaked into it: that container mounts only its own volume).
3. **Older stopped containers and anonymous volumes** from earlier sessions (`elegant_sutherland`, `agitated_colden`, `trib-pg-m5`, `condescending_booth`, `backend`, `tributary-pg-m55`, and the anonymous volumes) — present in the session-start snapshot, left alone; not this session's to clear.
4. **`git push` prints `fatal: unable to get credential storage lock in 1000 ms: Permission denied` and then succeeds** (exit 0, remote head verified) — a credential-helper complaint that predates this session.
5. **Gitignored build outputs rebuilt from the new `main`:** `apps/dashboard/out`, `apps/dashboard/.next`, `apps/dashboard/tsconfig.tsbuildinfo`.

**Fast jump:** `apps/dashboard/app/org/settlement/page.tsx` · `apps/dashboard/components/app-shell.tsx` · `apps/dashboard/lib/api.ts` · `apps/dashboard/lib/format.ts` · `docs/founder-journey-settlement-screen.md` · `AUDIT.md` (A-061 new and open, A-062 new) · `PLAN.md` (this entry)

**Close-out note (push + CI verdict, workflow step 8; residue, step 13):** main pushed `3a57262..1f12408` — the feature head is `1f12408` (one commit: the screen, the nav link, the wire types, the formatter, the journey, and the PLAN + AUDIT records). **CI verdict of the pushed head `1f12408`: GREEN — [run 45822383779](https://github.com/Phat1911/Tributary/actions/runs/45822383779), all five jobs:** Rust (fmt, clippy, test — including the pool SBF suite and the gateway binaries) ✓ · Dashboard (lint, typecheck, build) ✓ · Dashboard E2E (Playwright — J6 + F1) ✓ · OpenAI SDK contract ✓ · Supply chain (cargo-deny) ✓. Residue removed as listed above; the checkout is left on `main`, clean. `m11/doctrine-suite` was never checked out (read once with `git show`, only to pick unused AUDIT ids). **Still open after this session: A-061 (high) — it needs a ruling.**
### 2026-11-26 — M11-A REVISION: GO-gate rulings R1–R4 applied — invariants 11 and 12 added; twelve tests EXPECTED-RED on `m11/doctrine-suite`

**The gate.** The director read all ten tests; quality accepted; four rulings. Still Session A — suite and stubs only, `m11/doctrine-suite`, nothing on main.

- **R1 — hash road:** (b), the `sol_sha256` syscall. Session B implements it WITH the AUDIT.md entry its `unsafe` requires. Fallback (c): `sha2`, the harness's own hasher. The `todo!()` helpers are unchanged — only `sha256`'s doc comment names the ruling and the fallback. A-058 is marked ruled.
- **R2 — invariant 11, "No payout leaves the vault before the challenge window has passed."** The reason is filed as **A-060**: payouts were live from posting; the backend key posts roots AND opens the assisted door; a leaf may name any pubkey; the only ceiling on a root was the vault; the bond is unrelated to the vault — a compromised backend could drain the vault before anyone could challenge. Rule: a claim succeeds iff the root is `Active` AND (`clock.slot >= posted_at + CHALLENGE_WINDOW_SLOTS` OR the multisig ruled the root stands). Contract: `SettlementRoot.stands_ruled` (set by a `RootStands` ruling, cleared by `challenge`); `claim` gains the clock account and refuses inside the window with `ChallengeWindowOpen` = 6019. The handler checks the status BEFORE the window: a root challenged while still inside its window is `RootFrozen`, not merely delayed — test 5 pins that order.
- **R3 — invariant 12, "A root never pays out more than its declared total."** `SettlementRoot.paid_out`; every claim needs `paid_out + amount ≤ total_payout`, else `PayoutExceedsTotal` = 6020. Closes limitation 4 of the entry below.
- **R4:** the four contract decisions approved as written, including the 100-slot window.

**The suite — twelve tests, each named as its sentence; the failure column is what the CI job log shows on this branch:**

| # | Test (line) | What it pins | RED on the stubs at |
|---|---|---|---|
| 1 | `root_whose_total_payout_exceeds_the_vaults_usdc_fails_closed_and_moves_nothing` (:592) | unchanged | `fund_bond 10 USDC` must land |
| 2 | `claim_whose_inclusion_proof_does_not_verify_against_the_published_root_is_rejected` (:671) | unchanged; the clock passes the window first | same |
| 3 | `one_leaf_funds_exactly_one_claim_a_replayed_claim_is_refused` (:816) | unchanged; the clock passes the window first | same |
| 4 | `payout_reaches_only_the_leafs_named_depositor_through_either_door` (:950) | unchanged; the clock passes the window first | same |
| 5 | `challenge_inside_the_window_freezes_that_roots_payouts_until_the_multisig_rules` (:1104) | **new opening control:** A's claim INSIDE the window ⇒ `ChallengeWindowOpen`, nothing moves; then the freeze (⇒ `RootFrozen` on both doors, only the multisig resolves); the "stands" ruling is ON RECORD and pays B **while the clock has not moved** — the other way through invariant 11; past the window ⇒ `ChallengeWindowClosed` | same |
| 6 | `bond_slashes_by_exactly_the_ruled_amount_for_a_root_proven_false_and_by_nothing_otherwise` (:1255) | unchanged (no claims) | same |
| 7 | `second_root_for_the_same_window_is_refused_roots_are_append_only` (:1487) | unchanged; the clock passes the window before the first root pays | same |
| 8 | `every_state_change_is_reconstructible_from_emitted_events_alone` (:1612) | re-sequenced: window 1 is challenged and ruled to stand BEFORE the clock moves; the subscriber now also rebuilds `stands_ruled` and `paid_out` | `fund_bond 4 USDC` emitted NO event |
| 9 | `settlement_mints_no_transferable_receipt` (:1969) | re-sequenced over two roots: window 1 the claim path (past its window), window 2 the challenge path (posted at the warped slot, inside a window of its own) | `fund_bond 10 USDC` must land |
| 10 | `no_single_key_and_no_upgrade_authority_can_move_vault_funds_only_a_satisfied_program_instruction_can` (:2092) | unchanged; the clock passes the window first | same |
| 11 | `no_payout_leaves_the_vault_before_the_challenge_window_has_passed` (:2210) | **new:** inside the window BOTH doors refuse with `ChallengeWindowOpen`; no wallet, not the vault, no marker, `paid_out` still 0; after the clock passes, the SAME claim pays | same |
| 12 | `a_root_never_pays_out_more_than_its_declared_total` (:2291) | **new:** a tree whose leaves sum to 6 USDC, declared 4 — pays 3, refuses the 2 that would overshoot (`PayoutExceedsTotal`, nothing moved), pays the 1 that completes exactly 4, then refuses everything | same |

The clock move is one helper — `Fixture::pass_challenge_window` → `common::warp_past_window` (one slot past `posted_at + CHALLENGE_WINDOW_SLOTS`). A root posted AT a warped slot starts a window of its own, which is what keeps every challenge in tests 5, 8 and 9 inside its root's window.

**CI verdict of the revised suite head `dc9e87c` — [run 45789986538](https://github.com/Phat1911/Tributary/actions/runs/45789986538): RED on the Rust job ONLY, and inside it on ONE binary.** `m11_doctrine`: 0 passed / 12 failed — eleven at ``invariant N — `fund_bond 10 USDC (a bonded operator backs its roots)` must land: transport transaction error: Error processing Instruction 0: Program failed to complete`` (the `todo!()` abort, no constraint answering first) and invariant 8 at ``invariant 8 — `fund_bond 4 USDC` emitted NO event: every state change needs one``. Everything else in that job green: SBF build, fmt, clippy (both legs), pool 9 unit + 20 adversarial + 9 audit_session_c + 4 journey, the whole non-gateway workspace. **Every other job green:** Dashboard ✓, Dashboard E2E ✓, OpenAI SDK contract ✓, Supply chain ✓. The same shape on `5c562e0` — [run 45791179596](https://github.com/Phat1911/Tributary/actions/runs/45791179596).

**The clock warp, validated in CI.** Invariant 11 makes the warp load-bearing in nine tests, and it had never executed in this rig. A temporary diagnostic (`zz_m11a_diag2.rs`: pushed, run, then REMOVED — not part of the suite; it seeds a root and a bond record, which the suite never does) proved it against the CI-built program: the warp moves the bank (root slot 1 → 102 for a root posted in slot 1), an ordinary M8 transaction lands afterwards, the REVISED `claim` account list (it gained the clock) validates and aborts at its `todo!()` with the misdirected payout still answering 6014, `post_root` and `challenge` validate after the warp, and a second warp works — [run 45791179596](https://github.com/Phat1911/Tributary/actions/runs/45791179596), `diag_clock_warp_and_the_revised_account_lists ... ok`. (Its first run, [45789986538](https://github.com/Phat1911/Tributary/actions/runs/45789986538), stopped at `post_root` with 3012 because the diagnostic had not seeded the bond record that instruction requires — a diagnostic omission, not a contract one.)

**Local verification:** `cargo fmt --all -- --check` clean · `cargo check -p pool --locked` clean · `cargo clippy --workspace --all-targets --locked -- -D warnings` clean · pool unit tests 9/9 on the host · every pool test binary builds and links.

**Known limitations:** items 1–3 and 5–13 of the entry below stand, with item 4 closed by R3. New: (14) invariants 11 and 12 live in the contract and in this log, not yet in SPEC — whether they become a D-entry (D45) is the director's call; (15) `challenge` clears `stands_ruled` by contract, but no test challenges a root twice — Session C's ground; (16) the Rust job stops at its failing `Test` step, so its gateway-binary and standing-pin steps do not run on this branch (neither touches the pool crate; both green on main).

**Site restoration (step 13):** nothing created outside the repo (Docker inventory 9 containers / 22 volumes / 5 networks, unchanged); `/tmp/m11a-rev` (the CI job logs) removed at close; the diagnostic removed in the commit after its run.

**Fast jump — the revision touched:** `programs/pool/src/{errors,lib,settlement}.rs` · `programs/pool/tests/{m11_doctrine.rs,common/mod.rs}` · `AUDIT.md` (A-058 ruled, A-060 filed) · `PLAN.md` (this entry).

### 2026-11-26 — M11-A: doctrine suite (Session A, step 14) — EXPECTED-RED on `m11/doctrine-suite`, GO gate pending

**Doctrine-suite mode, second execution (M9-A was the first).** Session A restated the ten sentences, checked them against SPEC §10/§12, D38–D44, A-039, A-041..A-043 and the program, and found no conflict that blocks a test — the two boundary questions became AUDIT rows (A-058, A-059) rather than a STOP. Then, on the one branch: the stub contract and the ten-test suite. **No product logic: every settlement handler body and all four Merkle helpers are `todo!()`.**

**Stub contract (what Session B implements to green, never editing a test):**
- **Six handlers in `lib.rs`'s dispatcher** — `fund_bond(amount)` · `post_root(window, merkle_root, total_payout)` · `claim(window, leaf_index, depositor, amount, proof)` · `challenge(window, evidence)` · `resolve_challenge(window, ruling)` · `slash_bond(window)`. They live in `lib.rs` because anchor-syn 1.2.2 registers only functions written INSIDE `#[program]` and imports the Accounts macros by CRATE-ROOT path (hence `pub use settlement::*;` — a named re-export carries the types but not the macros; the compiler says only "unresolved import `crate`"). Declarations: `programs/pool/src/settlement.rs`.
- **State / PDAs:** `SettlementRoot` `[settlement_root, window_le]` (plain `init` — one per window, EVER) · `ClaimMarker` `[claim_marker, root, leaf_index_le]` (plain `init` — one per leaf, EVER) · `OperatorBond` `[pool, bond]` and its Token-v3 vault `[pool, bond_vault]` (authority = pool PDA). Invariants 3 and 7 are therefore enforced by ADDRESSES; their refusals come from account creation and the suite pins the STATE.
- **Doors:** `claim` is two-door like `burn_claims`/`refund_renter` (backend OR the leaf's depositor; `destination.owner == depositor` is an account constraint; a separate rent `payer` so the direct door needs nothing from the depositor but a signature) · `challenge` is permissionless (SPEC §10) · `resolve_challenge` is multisig-gated (`has_one = admin_authority`) · `slash_bond` is a permissionless crank that takes NO amount and NO destination argument — both come from the root account.
- **Ruling:** `RootStands` | `RootFalse { slash_amount, victim }`. **Status:** `Active → Challenged → Active | ProvenFalse → Slashed`. **`CHALLENGE_WINDOW_SLOTS = 100`** (demo-sized; production posture is a D-log entry).
- **Events (invariant 8):** `BondFunded`, `RootPosted`, `ClaimPaid`, `RootChallenged`, `ChallengeResolved`, `BondSlashed` — every `*_after` field post-instruction truth (the A-042 contract).
- **Merkle recipe:** leaf = SHA-256(depositor ‖ amount_le_u64); node = SHA-256(left ‖ right), ORDER-SENSITIVE; verification walks the bits of `leaf_index`, so a proof asserts "this leaf is at THIS position". A sorted-pair tree was evaluated and REJECTED: a proof that only proved membership would let one leaf be claimed twice under two indices, each with its own valid proof and a fresh marker.
- **Errors, appended last (existing pins hold):** `RootExceedsVault` 6012 · `InvalidProof` 6013 · `WrongPayoutDestination` 6014 · `RootFrozen` 6015 · `ChallengeWindowClosed` 6016 · `RootNotProvenFalse` 6017 · `SlashExceedsBond` 6018.
- **Dependencies: none added.** A-058 is the open consequence: Session B must hand-write SHA-256 in `settlement.rs` (recommended — no `unsafe`, no dependency), declare the `sol_sha256` syscall (needs `unsafe` + an AUDIT entry), or get a dependency approved (workflow step 10).

**The suite — `programs/pool/tests/m11_doctrine.rs`, ten tests, each named as its sentence; the failure column is what the CI job log shows on this branch:**

| # | Test (line) | What it pins | RED on the stubs at |
|---|---|---|---|
| 1 | `root_whose_total_payout_exceeds_the_vaults_usdc_fails_closed_and_moves_nothing` (:545) | over by 1 µ$ ⇒ `RootExceedsVault`, no root born, vault/bond/operator wallet untouched; a root paying EXACTLY the vault posts | `fund_bond 10 USDC` must land |
| 2 | `claim_whose_inclusion_proof_does_not_verify_against_the_published_root_is_rejected` (:619) | a valid proof pays; another leaf's proof, a tampered amount, a proof from another tree, one flipped byte ⇒ `InvalidProof`, nothing paid | same |
| 3 | `one_leaf_funds_exactly_one_claim_a_replayed_claim_is_refused` (:762) | replay through BOTH doors refused at account creation; a leaf's OWN proof under another index ⇒ `InvalidProof`; each depositor paid exactly once | same |
| 4 | `payout_reaches_only_the_leafs_named_depositor_through_either_door` (:894) | direct door (backend absent) and assisted door (depositor absent) pay the NAMED depositor; a wallet the backend owns ⇒ 6014; the backend naming itself ⇒ 6013; a third key ⇒ `ExitAuthority` | same |
| 5 | `challenge_inside_the_window_freezes_that_roots_payouts_until_the_multisig_rules` (:1044) | `Challenged` ⇒ `RootFrozen` on both doors; neither the challenger nor the operator may resolve; "stands" unfreezes and pays; past the window (clock warp) ⇒ `ChallengeWindowClosed` and the root still pays | same |
| 6 | `bond_slashes_by_exactly_the_ruled_amount_for_a_root_proven_false_and_by_nothing_otherwise` (:1186) | a 2 USDC ruling moves exactly 2 USDC (record, vault, victim); second slash / never challenged / ruled to stand / awaiting ruling ⇒ 6017; an overstated ruling ⇒ 6018; a crank paying anyone but the victim ⇒ 6005 | same |
| 7 | `second_root_for_the_same_window_is_refused_roots_are_append_only` (:1412) | a different AND the identical root for the same window refused at account creation, the first root byte-identical in every field; the next window appends and the first root still pays | same |
| 8 | `every_state_change_is_reconstructible_from_emitted_events_alone` (:1533) | a subscriber fed ONLY decoded events equals the chain: vault, bond (record + vault), every field of two roots, every marker present and absent; an event census | `fund_bond 4 USDC` emitted NO event |
| 9 | `settlement_mints_no_transferable_receipt` (:1873) | after every settlement instruction: registry supply, the claim row, the USDC supply, the NonTransferable extension and the mint authority unchanged; the payout is USDC, exactly | `fund_bond 10 USDC` must land |
| 10 | `no_single_key_and_no_upgrade_authority_can_move_vault_funds_only_a_satisfied_program_instruction_can` (:1984) | the vault's authority is the pool PDA; raw transfers signed by the backend, the admin and the DEPLOYMENT (upgrade) authority key ⇒ Token `OwnerMismatch`; `sweep_vault` ⇒ Anchor 101; a valid claim moves exactly the leaf | same |

**Harness (`programs/pool/tests/common/mod.rs`, additive):** `boot()` extracted from `start()` (behavior unchanged) plus `start_with_context()` — only `ProgramTestContext` can `warp_to_slot`, and "inside the window" means something only next to its complement · settlement PDAs and state readers · six instruction builders and a raw Token-v3 transfer · the hand-encoded `Ruling` wire type · a test-side Merkle tree (the operator's off-chain view) · an event decoder (base64 + discriminators for all fourteen events) and an events-only `Subscriber` — invariant 8's instrument.

**CI verdict of the suite head `4ec3d42` — [run 45773107548](https://github.com/Phat1911/Tributary/actions/runs/45773107548): RED on the Rust job ONLY, and inside it on ONE binary.** `m11_doctrine`: 0 passed / 10 failed — nine at `invariant N — `fund_bond 10 USDC (a bonded operator backs its roots)` must land: transport transaction error: Error processing Instruction 0: Program failed to complete` (the `todo!()` abort, with no constraint answering first), and invariant 8 at `invariant 8 — `fund_bond 4 USDC` emitted NO event: every state change needs one`. Everything else in that job green: SBF build, fmt, clippy (both legs), pool 9 unit + 20 adversarial + 9 audit_session_c + 4 journey, the whole non-gateway workspace. **Every other job green:** Dashboard ✓, Dashboard E2E ✓, OpenAI SDK contract ✓, Supply chain ✓. One nuance, stated because it is easy to misread from the job list: the Rust job STOPS at its `Test` step (`--no-fail-fast` surfaces every failing binary, but the step itself fails), so its two later steps — the gateway binaries' tests and the m9c standing pins — do not run on this branch; neither touches or is touched by the pool crate, and both are green on main `3a57262`. CI's push trigger now includes the branch (M9-A precedent). **Close-out note (push + CI verdict, workflow step 8):** branch pushed; head `c627c56` (the diagnostic's removal + this entry) — **[run 45778330030](https://github.com/Phat1911/Tributary/actions/runs/45778330030), same shape: Rust red on `m11_doctrine` 0 passed / 10 failed with the ten messages above, every other test in that job green, the four other jobs green.** main is untouched (`3a57262`, nothing to push).

**Per-instruction evidence — the one thing `todo!()` stubs cannot show from the suite alone.** Every suite chain starts at `fund_bond` (a root needs a bond), so the suite never EXECUTES the other five account lists on this branch. A temporary diagnostic (`zz_m11a_diag.rs`: pushed, run, then REMOVED — commits `a3bafbc`, `5528ae9` and the removal commit; it is NOT part of the suite and seeds program state, which the suite never does) gave a bond record and one root to the CI-built program and drove all six instructions: each validates its accounts and aborts at its `todo!()` with no constraint answering first, and the constraint refusals land where the contract puts them (`WrongPayoutDestination` 6014; Anchor `ConstraintHasOne` 2001; `ConstraintSeeds` 2006 for both the root and the marker address) — [run 45777414921](https://github.com/Phat1911/Tributary/actions/runs/45777414921), `diag_every_settlement_instruction_validates_its_accounts_and_reaches_its_todo ... ok`. (Its first run, [45775989897](https://github.com/Phat1911/Tributary/actions/runs/45775989897), failed on the diagnostic's own seed: `#[account]`'s `AccountSerialize::try_serialize` already writes the discriminator. Lesson recorded here for whoever seeds a record again.)

**Local verification (no SBF toolchain on this machine — `target/rustup-home/toolchains/1.89.0-sbpf-solana-v1.54` is an empty 4 KB shell, so the RED evidence is the CI job log, per the kickoff):** `cargo check -p pool --locked` clean · `cargo fmt --all -- --check` clean · `cargo clippy --workspace --all-targets --locked -- -D warnings` clean (+ the geoip leg) · all five pool test binaries build and link · pool unit tests **9/9 on the host** — the 4 existing plus 5 contract pins that are GREEN BY DESIGN (they need no ELF): the six discriminators (proof the handlers are registered), the instruction arguments BOTH ways including the `Ruling` enum, the six event layouts against the decoder's offsets, seed distinctness, the bond record's size. Beyond that, an uncommitted host scratch (deleted at close) verified the test-side logic against the PROGRAM's own serialization: Merkle trees for n = 1..9 (every leaf's proof reaches the root; a leaf's own proof under another index does not; leaf order is authenticated), the decoder for all fourteen events fed from `Event::data()`, the subscriber's offsets, and all six harness-built instructions BYTE-IDENTICAL to discriminator + Anchor's generated argument structs.

**Three things the suite work caught before the founder meets them:** (1) a sorted-pair Merkle node admits a replay under another leaf index — the recipe binds every proof to its index (invariant 3 pins the attack); (2) `slash_bond`'s victim check as an ACCOUNT constraint would report an un-ruled root as a destination error (6005) instead of `RootNotProvenFalse` — it is a handler check after the status check, so a refusal names its reason; (3) the Anchor 1.2.2 multi-file constraints above.

**Known limitations / for the GO gate (nothing below was changed):**
1. **A-058 blocks Session B's Merkle verification** until the hash road is ruled (hand-written SHA-256 recommended).
2. **All ten tests go red at the chain's root (`fund_bond`)** — inherent to `todo!()` stubs; the per-instruction evidence is the temporary diagnostic above.
3. **Invariant 1's ceiling is the RAW vault balance** — necessary but not sufficient for rule 7: on-chain prepaid records are `deposited`, never net of consumption (A-059). The solvency half stays a books check.
4. ~~**No paid-out accounting is pinned** (`Σ claims ≤ total_payout`): not derivable from the root alone, and `SettlementRoot` carries no `paid_out` field (the kickoff's field list). A tree whose leaves sum past `total_payout` can over-pay per leaf until the vault runs dry — Session B/C call.~~ **CLOSED by GO-gate ruling R3 (invariant 12, `paid_out` on the root) — see the revision entry above.**
5. **The exit-ceiling seam (`check_withdrawal_ceiling`, SPEC §11 "liquidity buffer") is not wired into `claim`** — no sentence names rate limiting; the seam stays a no-op.
6. **`challenge` is permissionless and free:** a false challenger freezes a root until the multisig rules (exposure bounded by the window and the multisig's latency); no challenger bond in the contract.
7. **`slash_bond` is permissionless to crank** (the ruling is the multisig's act; execution is anyone's) and a slash waits silently if the bond has less than the ruled amount (an earlier root's slash) — top-up via `fund_bond`, then the crank lands. A design choice for GO.
8. **No unbond instruction:** the operator cannot withdraw its bond (outside the ten sentences).
9. **D39's sweep ceiling (`sweep ≤ accrued equity.operator`) is not covered** — no sweep instruction in the contract.
10. **"Append-only" is pinned for same-window replays only:** windows need not be monotonic (not in the sentence).
11. **Invariant 9's observable limit:** a receipt minted to an address OUTSIDE the claim's account list cannot be observed without account enumeration (`BanksClient` has no `get_program_accounts`). The structural guard is the account list itself (no Token-2022 program, no mint account in `Claim`) plus the registry checks the test does make.
12. **Invariant 8 captures events by SIMULATION and then executes the same instruction** (the M8 c2 precedent — logs are only observable on the simulate path).
13. **Pre-existing, untouched:** `m9/doctrine-suite` is still in the CI push trigger although M9 closed; `m11_doctrine`'s failure lines are the GO-gate artifact, not a bug to fix.

**Site restoration (step 13):** nothing created outside the repo — no containers, volumes, networks, databases or bound ports (Docker inventory 9 containers / 22 volumes / 5 networks, identical before and after; `tributary-m9exp` appears in neither inventory — it was not running on this Docker when the session began, and nothing here touched it; the founder stack on 8111, the demo stack on 8112, `demo-upstream`, the named demo volumes and `tributary-m9exp` untouched). `/tmp/m11a-read` (folded PLAN excerpts, the CI job logs, the docker baseline) removed at close. In-repo: the untracked `zz_scratch_m11.rs` (host verification scratch) and `zz_m11a_diag.rs` (the diagnostic) are both gone — the latter only via its removal commit. Kept deliberately: `target/` build output (gitignored).

**Fast jump — M11-A touched:** `programs/pool/src/settlement.rs` (new — declarations + 5 unit tests) · `programs/pool/src/lib.rs` (six `todo!()` handlers, docs, glob re-export) · `programs/pool/src/errors.rs` (seven codes) · `programs/pool/src/state.rs` (one comment) · `programs/pool/tests/m11_doctrine.rs` (new — the suite) · `programs/pool/tests/common/mod.rs` (harness, additive) · `.github/workflows/ci.yml` (branch trigger) · `AUDIT.md` (A-058, A-059) · `PLAN.md` (this entry).

**Fast jump — what lives where (path + what it proves):**
- `programs/pool/src/lib.rs:631` `fund_bond` — the operator bonds its own USDC; no bond, no root.
- `programs/pool/src/lib.rs:645` `post_root` — invariants 1 and 7: the ceiling against the vault, and one root per window by address.
- `programs/pool/src/lib.rs:666` `claim` — invariants 2, 3, 4 and 5: the proof, one claim per leaf, both doors to the NAMED depositor, a frozen root pays nothing.
- `programs/pool/src/lib.rs:685` `challenge` — invariant 5: anyone freezes a root inside the window.
- `programs/pool/src/lib.rs:697` `resolve_challenge` — invariants 5 and 6: the multisig rules, and a ruling may not exceed the bond.
- `programs/pool/src/lib.rs:722` `slash_bond` — invariant 6: exactly the ruled amount, to the recorded victim, once.
- `programs/pool/src/settlement.rs` — every PDA seed, state layout, account list and event; the Merkle recipe and why proofs are bound to their index; four `todo!()` hash helpers; five host unit tests that pin the wiring and the wire shapes.
- `programs/pool/src/errors.rs` — the seven codes the suite pins (6012–6018).
- `programs/pool/tests/m11_doctrine.rs` — the ten sentences as tests.
- `programs/pool/tests/common/mod.rs` — the harness the suite (and Sessions B and C) share: boot/context, PDAs, builders, Merkle tree, event decoder, events-only subscriber.

### 2026-11-26 — CI-GREEN CHORE: dependency patch (RUSTSEC-2026-0592) + a deterministic A-052 pin

**Scope (kickoff):** main @ `ea45615` was red on two independent causes — the Supply-chain job (`cargo-deny`: `error[vulnerability]` RUSTSEC-2026-0592, `url` 2.5.8) and the Rust job (`m9d_fix_pins::a_refused_pick_falls_back_to_sibling_capacity`, an intermittent 429 at its fallback assertion) — both jobs red in runs [45636767185](https://github.com/Phat1911/Tributary/actions/runs/45636767185) and [45640919015](https://github.com/Phat1911/Tributary/actions/runs/45640919015). Two fix commits, one per fix (plus the close-out note that records the CI verdict). No product code, no `deny.toml` edit (the lettre and zstd ignores stay, warnings only, per the kickoff), no assertion touched (rule 6).

**Fix 1 — `url` 2.5.8 → 2.5.9, with its forced companion `form_urlencoded` 1.2.2 → 1.2.3 (dependency justification, workflow step 10; detail in AUDIT A-057):**
- **Why:** [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592) (published 2026-11-20) — `Url::origin()` recursed once per `blob:` prefix with no depth limit; one crafted URL aborts the process, and `catch_unwind` cannot catch a stack overflow. Patched ≥ 2.5.9. It had failed every CI run since 2026-11-25 08:14 UTC.
- **Kickoff deviation (reported at the tripwire; director ruled in-session, "land both"):** the kickoff prescribed `cargo update -p url` → "url 2.5.8 -> 2.5.9 and nothing else". That command is a NO-OP on current Cargo: conservative `-p` lets only the named package move, and `url` 2.5.9's own manifest requires `form_urlencoded ^1.2.3` while the lock pinned 1.2.2 — 2.5.9 cannot be locked alone (`cargo update -p url --verbose`: `Unchanged url v2.5.8 (available: v2.5.9)`).
- **What landed:** `cargo update -p url -p form_urlencoded` → `Locking 2 packages`. The lock diff is exactly two entries (version + checksum each; 4 lines out, 4 in), compared line by line against the pre-change lock; both checksums match the crates.io sparse index. No new crate, no manifest edit, no agave-lattice crate moved (A-033). `form_urlencoded`'s other dependents (`axum` 0.8.9, `serde_urlencoded` 0.7.1) already accept `^1.2.3`; `url` enters through `lettre` 0.11.23, `reqwest` 0.12.28, `sqlx-core` 0.9.0 and `solana-net-utils` 4.1.2.
- **Proof (red → green; local cargo-deny 0.20.2, advisory-db HEAD `b9b8a3c` of 2026-11-25):** pre-patch lock `cargo deny check advisories` → exit 1, `error[vulnerability]` … `advisories FAILED`; patched lock `cargo deny check` → exit 0, `advisories ok, bans ok, licenses ok, sources ok`. `cargo metadata --locked` exit 0.

**Fix 2 — `a_refused_pick_falls_back_to_sibling_capacity` made deterministic (setup only; the test's five assertions are byte-identical to the old file — a comment-free code diff shows exactly ONE moved block):**
- **Symptom:** intermittent `429 … bucket capacity exhausted: the estimated burn would exceed every depositor's contributed value` at the pin's fallback assertion (`m9d_fix_pins.rs:791` in the old file) — the Rust job in runs [45636767185](https://github.com/Phat1911/Tributary/actions/runs/45636767185) and [45640919015](https://github.com/Phat1911/Tributary/actions/runs/45640919015) (2 of the 7 Rust-job runs since the pin landed on 2026-11-19).
- **Diagnosis — the kickoff's theory CONFIRMED, with the arithmetic pinned. NOT a product fault:** routing weight is the GROSS `claims.contributed` (`ProRataByClaims::weight == contributed_micros`), so it never decays as a depositor burns: with A 40,000 and B 200,000 live, every hunt request picked A with probability exactly 1/6 and drained B the other 5/6 of the time. A can hold the 15,150 estimate until its 10th serve (9 serves leave 15,700; the 10th leaves 13,000), so the hunt ends at A's 10th pick and B's hunt serves m follow a negative binomial NB(r = 10, p = 1/6) (mean 50, sd 17.3). The five fallback requests all succeed iff 200,000 − 2,700·m − 2,700·4 ≥ 15,150, i.e. m ≤ 64 ⇒ P(fail) = P(m ≥ 65) = **19.0% per DB leg, 34.4% per run** in the i.i.d. model. Every such 429 was GENUINE exhaustion of BOTH depositors — the product's fallback was correct throughout.
- **Evidence 1 — instrumented replay of the pre-fix call sequence:** an untracked scratch harness was found in the worktree (`crates/gateway/tests/zz_scratch_a052.rs`, left by an earlier session, never committed) — it makes the old test's exact calls but records instead of asserting; run sequentially, 100 scenarios per DB leg against the throwaway PG, then removed at close on the director's ruling. Result: 34/200 pin failures (SQLite 13/100, Postgres 21/100). In all 200 scenarios: the hunt phase never failed, A exited at exactly 10 serves / 13,000 remaining, failure ⟺ B had served ≥ 65 times in the hunt, and the first failing request was exactly the first `j` with `B_rem − 2,700·(j−1) < 15,150`.
- **Evidence 2 — red control, the ORIGINAL test in the proof loop below:** 18/30 runs failed, every one on this single test at line 791 with the fallback 429 (13 SQLite legs, 5 Postgres legs), no other test ever. The rate sits above the i.i.d. 34% because the draw source is a process-wide counter: in a mostly-isolated binary the test consumes consecutive integers, so an outcome is a deterministic function of the counter's offset and neighbouring offsets share nearly all their draws (replaying the product's exact `mix64(draw) % 240,000 < 40,000` arithmetic per offset: 81/200 offsets fail, in stretches of up to 38 consecutive offsets). The observed rate therefore varies with machine and interleaving — CI 2/7, local 18/30, sequential replay 34/200 — while the mechanism is the same everywhere.
- **The fix (the kickoff's own suggestion):** B (200,000) is deposited only AFTER the hunt. A is drained alone — one candidate, so every hunt request is A's: exactly 10, no draw involved — then B enters with nothing spent, so the sibling capacity the pin needs exists by construction. The five fallback requests, their 200 assertion, both captured-count assertions and the two hunt assertions are untouched (rule 6); no product code, no other test.
- **Proof (kickoff: ≥ 30 runs of the test binary per database, zero failures):** `cargo test -p tributary-gateway --test m9d_fix_pins --locked` with `TRIBUTARY_TEST_DATABASE_URL` set — each run exercises all 8 tests on SQLite AND on Postgres. **50 runs: 50/50 green on SQLite, 50/50 green on Postgres** (400 test-leg executions per database, 0 failures; the Postgres legs are also visible from the DB side — 400 root pools written = 50 runs × 8 tests). Red control in the same loop: 18/30 failed.

**Verification (final tree = both fixes; rustc 1.99.1 through the repo's `target/cargo-home` toolchain; SQLite tempfiles + throwaway PG16 `tributary-pg-cigreen2` on :5434):** `cargo fmt --all -- --check` clean · `cargo clippy --workspace --all-targets --locked -- -D warnings` clean (only Cargo's two standing notes: the pool-profile warning and the pre-existing `proc-macro-error2` future-incompat report) · `cargo clippy -p tributary-gateway --features geoip --locked -- -D warnings` clean · `cargo deny check` all four checks ok · **full workspace dual-DB 198/198, 0 failed, Postgres half never skipped** — workspace minus gateway/pool 122 (common 19, crypto 9, control 72, ledger 22), gateway lib + bins 21, gateway integration binaries 55 (api 6, concurrency 1, m2 3, m4 12, m55 7, m5 6, m9_doctrine 9, m9d_fix_pins 8, streaming 3) · m9c standing pins exactly 2 green / 10 red (CI's contract) · `cargo check -p pool` clean. The pool SBF suite is deferred to CI (no platform-tools locally — M9-B / M9-D / v0.1.4 precedent).

**Known limitations / for the director (nothing below was changed):**
1. **The fallback branch is exercised by probability, not by construction.** Each of the five fallback requests still picks A first with probability 1/6 (weights are the gross contributions, 40,000 : 200,000), so in (5/6)^5 ≈ 40% of legs every request goes straight to B and the fallback branch is never entered; a no-fallback regression is caught by 1 − (5/6)^10 ≈ 84% of CI runs — unchanged since M9-D, and now visible because the flake no longer masks it. Making it deterministic needs an added assertion or a different fixture (e.g. B deposited at the five-request minimum, ≈ 26,000, would lift detection to ≈ 98% per run) — a test-doctrine question for the user (rule 6; the kickoff froze the assertions).
2. **A-056's tripwire date (2026-11-24) has passed:** lettre 0.11.23 still carries its six ignored advisories; 0.11.24 fixes all six. Untouched here per the kickoff ("leave their ignores") — the bump plus deletion of the six deny lines needs scheduling.
3. **Observation, NOT a finding (no PoC in a shipped suite; product code was out of scope):** four scenario loops running concurrently against ONE SQLite file produced transient `database is locked` (SQLITE_BUSY) errors — `POST /api/v1/orgs` answered 409 `slug … is already taken: … database is locked` (`crates/control/src/api.rs:260` maps ANY `insert_org` error to the slug-conflict variant, so a transient lock error masquerades as a taken slug) and `POST …/deposits` answered 500 (cause not logged in tests). The trigger was a scratch harness far more concurrent than any shipped suite; nothing shipped failed here (198/198 + 80 binary runs). Not investigated further — flagged for a director call, the more so if SQLite stays a supported production backend.
4. **Harness note, pre-existing (seen in CI's failing run and locally):** `ledger append-only role guard NOT applied (Postgres): tuple concurrently updated` prints when parallel tests arm the Postgres role split at the same instant; that binary then runs without the app-role split (a loud warning by design, A-031).

**Session residue (step 13) — removed at close, outcome confirmed in the close-out note:** my throwaway PG16 `tributary-pg-cigreen2` (+ its anonymous volume) and all `/tmp` scratch, together with the INHERITED residue on the director's in-session ruling: the untracked `crates/gateway/tests/zz_scratch_a052.rs` (already deleted before the gates — it failed `cargo fmt --all -- --check` with 7 hunks) and the running container `tributary-pg-cigreen` (127.0.0.1:5433, created 2026-11-25 21:57 by an earlier session, with its anonymous volume).

**Fast jump:** `Cargo.lock` (commit `30319c8`) · `crates/gateway/tests/m9d_fix_pins.rs` (commit `3a29811`) · `PLAN.md` · `AUDIT.md` (A-057 new, A-052 extended)

**Close-out note (push + CI verdict, workflow step 8; residue, step 13):** main pushed `ea45615..3a29811` — fix heads `30319c8` (deps) and `3a29811` (pin). **CI verdict of the fix head `3a29811`: GREEN — [run 45750240229](https://github.com/Phat1911/Tributary/actions/runs/45750240229), all five jobs:** Rust (fmt, clippy, test incl. the pool SBF suite and the gateway binaries; `standing pins hold: 10 exploit PoCs red (exploits dead), 2 clean probes green`; `m9d_fix_pins` 8/8 with `a_refused_pick_falls_back_to_sibling_capacity … ok`) ✓ · Dashboard ✓ · Dashboard E2E ✓ · OpenAI SDK contract ✓ · Supply chain (`advisories ok, bans ok, licenses ok, sources ok`) ✓. **Residue removal executed as planned:** `tributary-pg-cigreen2` and the inherited `tributary-pg-cigreen` removed together with their two anonymous volumes (Docker inventory 11 → 9 containers, 24 → 22 volumes, nothing else changed; the founder stack on 8111, the demo stack on 8112, `demo-upstream` and both named demo volumes untouched); the inherited scratch file and its 378 MB of orphaned build artifacts under `target/debug` deleted; all `/tmp` scratch deleted. **Kept deliberately:** `target/red-proof/ci-green-2026-11-26/` (40 KB of local evidence — proof-loop summaries, the 200-scenario replay, deny red → green, the CI verdict; gitignored, not committed).

### 2026-11-19 — M9-D: fix session (Session D, doctrine-suite step 14 — persona: senior payment-systems engineer)

**Scope (kickoff):** fix Session C's A-047..A-054 per the founder rulings — fallback in-doctrine (A-052), cargo-deny ignores-with-justification for humantime/chrono/lettre (no dep changes) — with the PoC file EDIT-FROZEN (red-first acceptance: a fix flips its PoC red). Verification target: full workspace dual-DB green, fmt/clippy clean, 10 exploit PoCs red + 2 clean probes green, main pushed, CI verdict recorded.

**Fixes landed (full detail + pin locations in AUDIT.md rows):**
- **A-047 (clamp + overage doctrine):** `adjust_for_owner` applies the A-020 settle delta under an atomic CASE clamp (`burned = min(contributed, burned + delta)`, both engines); /settle attributes per position `burned − settled_burn`, so absorbed overage never distributes — **proposed doctrine (report): the OPERATOR EATS the served-but-unbacked slice** (rule-7 posture: no payable is minted from capacity nobody backed; the usage row keeps honest metered cost; the key is exiled at exactly its contribution).
- **A-048 (idempotency):** migration 0017 `settle_runs` (UNIQUE pool+window; status pending/ok/failed; full response payload) + `settled_burn_micros` marking column (legacy rows seeded `settled = burned` — forward-only, history never re-settles). Identical-window retry replays the FIRST response verbatim (client-retry safe); any other window attributes only the delta; a CAS on the marking column makes concurrent overlapping settles lose loudly.
- **A-049 (books lead — director ruling + founder template approval 2026-11-19):** /settle posts `capacity.consume` (the NEW seventh template, founder-approved with the exact legs Dr claims.contributed / Cr revenue.usage — burned principal converts into the settlement pot; root pools have no renter prepayment, so prepaid.consume cannot fund it and the settle-template sufficiency guards would refuse) → `settle.fee` (equity.operator, D39) → `settle.distribute` per payout (payable.depositor); every posting references `m9.settle.<run_id>`. Positions become caches: new mirror invariants `claims == Σ(contributed − burned)` and `capacity == Σ contributed` hold by construction; solvency_report now sees payables (and honestly shows negative headroom until escrow is funded — the experimental slice's true state). Chart counterparties extended (SEED + 0017 UPDATE; mirror test green by construction; the six M7 templates byte-identical). Companion mechanical edit, covered by the approval: the posting.rs completeness unit-test array gained the new variant (strengthens the pin).
- **A-050 (resolution):** tie-break = longest family, then SMALLEST family, then SMALLEST provider (explicit legs — the comment's promise, no `>`-tuple game); admission is serves-based (`keys_for_model`): a key is a candidate iff its provider matches the resolved bucket AND some declared family serves the MODEL (hyphen-prefix counts); each key's ACCOUNTING bucket is its own longest serving declaration, so capacity/attribution/earnings book against the position its deposit opened.
- **A-051:** resolution SQL filters `status='active' AND health!='invalid'` — a key that may not serve cannot steer the bucket.
- **A-052 (fallback, founder-ruled in-doctrine):** refused pick excluded from candidates, request re-picks among survivors; 429 only when every candidate refused. The ruling authorized updating the suite's 429 pin — **no suite edit proved necessary**: invariant-6's single-depositor 429 is genuine exhaustion, verified green unchanged.
- **A-053:** `price_tokens` saturates at every step (no panic path, debug included); settle accumulates in i128 with checked i64 narrowing (overflow = loud 500); the clamp bounds hostile attributions at contributions (settle 200 OK on the PoC's two 6.15e16-token rows); zero-report floor — usage 0/0 bills the reserve estimate (doctrine: un-metered ≠ free; residual: honest-tiny positive reports still drain slowly, and member token quotas still aggregate reported tokens — both revisit with D23).
- **A-054:** addressed by the permanent successor pins (`crates/gateway/tests/m9d_fix_pins.rs`, 8 additive tests) closing gaps (a),(b),(d),(e),(f); gaps (c),(g) remain routed doctrine questions (Session B suites untouched).
- **cargo-deny (founder ruling):** A-055 (humantime/chrono unmaintained — dev-only via the agave lattice) + A-056 (lettre 0.11.23's six advisories — release-path alert-email sender; operator-configured-relay exposure honestly stated) ignored in `deny.toml` with inline rationale; **revisit tripwire: 2026-11-24 (after the Dev3pack hackathon, before M11-A / Nov 26 travel) — bump lettre ≥0.11.24 and DELETE the deny lines; CI red on deletion = tripwire fired.**
- **CI (infra only, no test edits):** the frozen m9c binary left out of the green-must-pass run (workspace-minus-gateway + enumerated gateway binaries), and a new "Standing pins" step enforces exactly 10 red exploit pins + 2 green clean probes — the exploit-death state itself is now CI-verified.

**Verification:** full workspace dual-DB GREEN on the fix branch (gateway: unit 18+3, api 6, concurrency 1, m2 3, m4 12, m55 7, m5 6, m9_doctrine 9/9, m9d_fix_pins 8/8, streaming; ledger: 22; control: 60; common 19; crypto 9 — SQLite tempfiles + throwaway PG16 `tributary-pg-m9d` on :5433); `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo deny check advisories` clean with the ruled ignores; m9c standing pins 10 red / 2 green (each red verified to fail at its intended exploit assertion — details in AUDIT rows). Pool SBF suite deferred to CI per the M9-B precedent (no platform-tools locally). Doctrine mid-flight catch: `MIN(a,b)` is SQLite-scalar but PG-aggregate-only — the clamp is a portable CASE (the dual-DB run caught it; single-engine testing would have shipped a silent settle failure on PG).

**Known limitations / doctrine proposals for the director:** (1) a failed settle posting phase leaves books-ahead drift with the run tombstoned 'failed' (append-only books; the run row + audit log name the recovery; guard failure requires books↔positions drift, i.e. manual SQL damage); (2) legacy pre-fix `earned_micros` (positions-only era) was never posted — operator cleanup item, deliberately not re-settleable; (3) the m9_doctrine header's "bucket-positions — the off-chain books (D43)" wording is stale under books-lead — doctrine question for the user (rule 6; no test edited); (4) A-053 residuals (honest-tiny drains; member quota aggregation) await D23; (5) solvency now goes red on root pools with settled payables until escrow exists — honest, but the demo stack's nightly check should be watched.

**Fast jump:** `migrations/0017_m9d_settle_runs_and_clamp.sql` · `crates/ledger/src/posting.rs` (capacity.consume) · `crates/ledger/src/chart.rs` · `crates/ledger/src/settle.rs` · `crates/gateway/src/depositor_mode.rs` · `crates/gateway/src/chat.rs` · `crates/gateway/src/m9_api.rs` · `crates/gateway/tests/m9d_fix_pins.rs` (new) · `.github/workflows/ci.yml` · `deny.toml` · `AUDIT.md` (A-047..A-054 flipped, A-055/A-056 new) · `PLAN.md` (this entry).

### 2026-11-18 — M9-C: adversarial audit (Session C, doctrine-suite step 14 — persona: systems-accounting attacker)

**Scope:** attack the depositor mode as shipped in v0.1.4 (M9-B merged at cf3f991), through public surfaces, per the 11-invariant doctrine checklist (taxonomy, not scope), the implementer's four bait items, the composition surfaces, THE SETTLE ASYMMETRY probe, and the suite-recursion pass. Rules of engagement honored: no code or existing test edited; every finding ships as a reproducible PoC with severity; attempted-clean categories documented.

**Findings (full four-pointer detail in AUDIT.md A-047..A-054):**
- **A-047 (HIGH, inv 6):** per-bucket overdraw via the estimate-vs-actual gap — the ceiling holds only at reserve, the settle half has no clamp, and `estimate_tokens` under-counts (array-content prompts ≈ 0 prompt tokens; 256-token default completion). One ordinary member request overdraws 9× (2,700 burned vs 300 contributed).
- **A-048 (HIGH, inv 2/7):** no settled-marking on windows — the same rows settle twice, `earned_micros` double-credits; a settle-retry suffices.
- **A-049 (HIGH, inv 1/7 + rule 7):** /settle updates positions and posts NOTHING — after real traffic `payable.depositor` doesn't exist while earned > 0; the "ledger side pinned by the ledger suite" is a tautology (the suite posts through the trait itself); rule-7 solvency recomputes from entries only → structurally blind to settled payables.
- **A-050 (HIGH, inv 8/5):** bucket-resolution ordering is attacker-playable with free strings — provider "zzz" at 1% weight captures 100% of a model's traffic (longest-family leg exiles honest prefix-declarers; comment/code drift at the tie-break selects the LARGEST provider/family while the comment promises smallest).
- **A-051 (MED, inv 5):** revoked keys' zombie declarations keep winning resolution (the model→bucket scan has no status filter) — a revoked 1% key bricks a model while a funded healthy key never dials.
- **A-052 (MED, inv 5/8):** picked-then-refused 429 without fallback — members refused while a sibling depositor holds ≥ the estimate unspent; related: deposits smaller than one estimate can never serve.
- **A-053 (MED, inv 1/6):** upstream-reported usage trusted — two hostile rows overflow i64 in /settle (panic: every window containing them un-settleable forever); zero-usage upstream serves free forever AND is a member token-quota bypass primitive.
- **A-054 (LOW):** suite recursion — the 14 green tests miss exactly the above: single-settle journeys, self-posting ledger reconciliation, no family-adversary journeys, no adversarial body shapes, and the invariant-6 journey PINS the no-fallback 429 as doctrine.

**Bait verdicts:** #1 overlapping windows double-credit → VERIFIED (A-048). #2 picked-then-refused 429 no fallback → VERIFIED (A-052). #3 capacity stubs single-bucket-key only → REFUTED for the product path (the chat path always uses the bucket-aware `_for` forms; the single-argument forms have zero callers and error loudly on multi-bucket keys — dead contract surface, noted). #4 pricing v0 flat/token games/zero-cost → VERIFIED two ways (A-053; flatness itself is the director-owned D23 placeholder, no finding).

**Attempted-clean (documented silence):** fee-band edges 499/500/1000/1001 + window validation (clean, pinned); mid-window deposits/weight mutations (clean — new depositor earns 0, earnings follow burns); rows↔positions reconciliation per (depositor,bucket) — exact to the micro-unit even in the overdraw PoCs; concurrent conditional-UPDATE races at reserve (A-020 shape holds on both engines — the break is the estimate gap, not a race); reserve→pause→settle→resume (settle works on disabled pools — noted, no invariant break: the burns already happened; deposits correctly refuse); settle-window vs usage-row ts boundary (rows carry response-end ts; in-flight rows attribute to the next window — consistent once A-048's marking exists); degenerate family strings (empty rejected at deposit; unparseable skipped); cross-pool depositor_id links (pool-scoped positions, additive, no break); zero-burn depositors can never receive a remainder micro (derivation verified); modulo bias in the draw (negligible, within suite tolerance); dead single-arg stubs (above); http:// base_url — PRE-EXISTING V1 surface (control path identical), key-over-plaintext possible, not an M9 regression (report note).

**Verification:** PoC suite `crates/gateway/tests/m9c_audit_poc.rs` 12/12 dual-DB green (SQLite tempfiles + throwaway PG16 `tributary-pg-m9c` on :5433) — assert-the-exploit convention (green = vulnerability present; each flips red when its finding is fixed; M8 Session-C standing-pin precedent). Full gateway suite dual-DB green after (additive-only). `cargo fmt --check` clean; `cargo clippy -p tributary-gateway --all-targets -- -D warnings` clean. Rig: stashed Linux toolchain at `target/cargo-home` per PLAN's export line; no Windows-side cargo use; throwaway PG removed at close (step 13).

**Fast jump:** `crates/gateway/tests/m9c_audit_poc.rs` (new — all 12 PoCs) · `AUDIT.md` (A-047..A-054) · `PLAN.md` (this entry). No source file touched.

**Post-audit ruling (2026-11-19, director, on A-049):** fix direction RULED — settle posts the books automatically (settle.distribute → payable.depositor; settle.fee → equity.operator per D39); positions become true caches (books lead). Operator-approval staging is an M10+ option, built stage→approve→post, never cache-leads-books. Fix session pending; MUST land with A-048's window marking/idempotency (coupling recorded in AUDIT A-049 — auto-posting over unmarked windows would double-post the ledger).

### 2026-11-11 — v0.1.4 TRUTH RELEASE: docs-honesty + small hardening (GO with 4 approved defaults + reviewer-readiness addendum)

**Scope.** Make the external review's docs-honesty findings obsolete, as a tagged release shipping before the Nov-12 video record. GO granted 2026-11-11; all four worker defaults approved (devexchange docs frozen verbatim; devnet-soak stays 0.1.3; `TRIBUTARY_ADMIN_PASSWORD`; scrub unchanged with guards-first documented). Addendum executed: repo topics, public devnet receipts, "For reviewers" release block, generic external-review credit.

**Items (commit each):** chore 0 `eb617d0` AGENTS.md Session-language sweep + `50d50c5` DevExchange artifacts (deployed-Pages sources) committed frozen with a Current-state note · README restructure `658cd65` (Why-leads: free self-hosted V1, V2 gated roadmap not storefront; "Business model, plainly" — exact director text; classifier qualifier VERIFIED TRUE first: m4_journeys "Dormant by default" pin + `/api/v1/me/disclosure`; depositor paragraph + devnet receipt — program id checked against `programs/pool/src/lib.rs` `declare_id!`) · storefront fix (no commit — repo side): description PATCHed, old value **"Self-hostable AI token pools — govern your org's AI usage with per-member keys, quotas, and leak detection; or deposit surplus credits into a Solana-settled marketplace."**, old topics (20): ai-gateway, api-key-management, axum, leak-prevention, llm, llm-gateway, llm-proxy, llmops, nextjs, open-core, openai, openai-compatible, postgresql, rate-limiting, rust, self-hosted, solana, spend-management, sqlite, usage-tracking → new (11): rust, solana, anchor, ai-gateway, llm, api-key-management, proxy, openai-compatible, self-hosted, token-pool, governance · create-admin env password `c74c44d`+`d5beb9e` (argv wins > env, empty env = unset, error names both paths; 3 unit tests) · deploy truth pass `2cc1b9f` (LAN secure-cookie + VPS no-cleartext warnings; tailscale-serve REQUIRES `TRIBUTARY_TRUSTED_PROXIES` — XFF behavior verified against tailscale's `ipn/ipnlocal/serve.go` `addProxyForwardedHeaders` (sets XFF to the caller's real tailnet addr, discards spoofed values); compose truth: plain `up -d` prefers prebuilt, `--build` is the deliberate source path — README/compose-header/deploy-guide now agree; leak-detection false-positive note — `DistinctIpConcurrency` verified **alert-only** in `control/src/security.rs`; healthcheck section de-staled) · audit_log append-only `5dfa8ae` (see A-046; `run_append_only_guards` extends the M7 pattern — SQLite triggers + PG `tributary_app` grant split on `audit_log`, NO numbered migration; burglar test `direct_update_and_delete_on_audit_log_must_fail` in `crates/ledger/tests/append_only.rs`) · threat model `5a55b82` (`docs/threat-model.md`: audited-how / NOT-yet-reviewed (key-vault crypto, gateway auth path — seeking external review) / bus factor / GitHub-issues-only; linked from README + SECURITY).

**Release-build finding (fixed same session, pre-existing class).** The FIRST tag after M8 broke the image build: release run 42976342936 on `4d37e39` failed 0.2 s into `cargo build --locked` — `programs/pool` joined the workspace (M8) after v0.1.3 and the Docker context never copied it. Fix `cc9f479`: `COPY programs/pool/Cargo.toml` + `programs/pool/src` (the manifest walk needs every member's manifest AND `src/lib.rs` for lib auto-discovery — manifest-only reproduced the failure in a `rust:1-slim` container; with src, `cargo metadata --locked` exit 0). **Tag re-pointed once** (`v0.1.4`: 4d37e39 → cc9f479) BEFORE any artifact existed — the failed run published nothing and no release object existed. Second release run 42977385631: **success** — GHCR `0.1.4` + `latest`, multi-arch.

**Verification.** Toolchain: no native cargo on this box and `$HOME` is sandbox-read-only → rustup stable 1.99.1 installed INTO `target/cargo-home` (gitignored scratch, registry cache reused; reuse via `RUSTUP_HOME=$PWD/target/cargo-home/rustup CARGO_HOME=$PWD/target/cargo-home PATH=$PWD/target/cargo-home/bin:$PATH`). `cargo fmt --check` clean; `clippy -D warnings` clean; **full workspace dual-DB GREEN** (throwaway PG16 `tributary-pg-v014` on :5433, since removed): burglar tests green on BOTH engines — PG half explicitly verified (`tributary_app` role present, no skip line); create-admin unit tests 3/3; full workspace exit 0 (gateway 68, ledger 22 incl. both append-only alarms, control suites green). Pool suite deferred to CI per the M9-B precedent (no SBF platform-tools locally; the stale `target/deploy/pool.so` was never loaded — pool shares zero tributary code, verified) — **CI Rust job incl. the pool suite GREEN on the tagged head**.

**CI verdict of the tagged head (`cc9f479`): run 42978859426 — GREEN.** Rust (fmt/clippy/test incl. pool) ✓, Dashboard ✓, SDK contract J7 ✓, cargo-deny ✓; the E2E leg failed ONCE (`f1-budget-wire` "minute rule exists" — minute-window UI flake; the only diff vs the fully-green 4d37e39 run 42975735483 is a Dockerfile COPY line, which cannot reach Playwright) and went green on the standard failed-job re-run — all five jobs green. Interim: run 42975735483 on `4d37e39` fully green; Landing Pages redeployed (eyebrow v0.1.4 verified live).

**Smoke on the RELEASED image** (throwaway 8113 + throwaway volume, torn down after): `docker pull` of published `0.1.4`; healthz 200 after boot-migrations; **create-admin via `TRIBUTARY_ADMIN_PASSWORD` then login 200 with that password on a fresh volume** — the shipped hardening proven end-to-end on the released binary; dashboard 200.

**Demo re-pin (8112).** `tributary-demo` recreated on `0.1.4` IN PLACE: same volume (`tributary-demo-data`), same master key (captured via docker inspect, never printed), same `TRIBUTARY_TRUSTED_PROXIES=172.16.0.0/12`, same `8112:8080`, same restart policy, same dual-homing (bridge@172.17.0.2 + demo-net@172.28.0.3); **healthz 200**. Founder's 8111 untouched (`latest`, pulls at his convenience). `demo-upstream` untouched.

**Release object:** https://github.com/Phat1911/Tributary/releases/tag/v0.1.4 — first release WITH notes (v0.1.3 shipped tag-only). Notes carry the two required sentences (depositor mode experimental; adversarial audit runs this week), the docs-truth headline, generic external-review credit (no names/tools), the devnet receipt line, the For-reviewers block, and the known line (devnet-soak's own 0.1.3 = standalone ops client, not drift).

**Known/residue (step 13).** ~~E2E minute-window flake: one occurrence, re-run green — same family the v0.1.3 flake guard covers; watch, do not touch without a second occurrence.~~ **RESOLVED same day (director rule-6 order, `67a4f4d` + `2f551b1`): the second occurrence (run 42983184933, docs-only push) voided watch-only. Diagnosis from job logs: NOT the burst leg — the F1 minute-rule read raced the dialog's own save POST (~9 s after stack boot on a cold runner; the still-open dialog's "Minute (requests)" combobox label satisfied the old text check; the immediate API read found no rule). Fix is setup-only: `expect.poll` the rule into existence before the pins; every assertion unchanged ([200×5, 429×3] stays); day leg untouched (its "100,000 tokens" check can only match the rendered table, which implies the POST landed). Proof: 5× consecutive green locally, fresh stack per run (`TRIBUTARY_BIN` + `scripts/e2e_j6.py`), every burst leg exactly `[200,200,200,200,200,429,429,429]`.** **Separate infra outage, same evening (unrelated to the fix, tests never ran in it): GitHub-hosted runners lost Ubuntu-mirror DNS for 75+ min (14:30–15:56 UTC; azure AND primary mirrors unresolvable on 5+ fresh runners; npm/crates.io fine) — apt exit 100 in `playwright install --with-deps`, 5 E2E reds. A mirror-swap attempt (`1bb15c0`) did not help (primary mirror also down); final fix `2f551b1`: the deps install is best-effort with a plain-browser-download fallback — legitimate because the ubuntu-24.04 image ships SYSTEM Chromium 156 (the full lib set), and Playwright validates host libs at launch so a real gap fails loud. Proven live: the warning fired mid-outage, fallback installed, tests ran for real (`F1_BURST=[200,200,200,200,200,429,429,429]`, 2 passed). CI verdict of the fix head `2f551b1` (run 43051635141): ALL FIVE JOBS GREEN incl. E2E.** Session residue removed: smoke container+volume, throwaway PG. Kept deliberately: `target/cargo-home` toolchain (gitignored cache for future sessions — Windows-cache rules unaffected, nothing lives under C:). Fast jump: `AGENTS.md` · `demo/devexchange-slides.html` · `docs/devexchange-{demo,runbook}.md` · `README.md` (×2) · `crates/gateway/src/main.rs` · `deploy/README.md` · `docker-compose.yml` · `docs/pilot-support.md` · `crates/common/src/db.rs` · `crates/ledger/tests/append_only.rs` · `AUDIT.md` (A-046) · `docs/threat-model.md` (new) · `SECURITY.md` · bump set `Cargo.toml`/`Cargo.lock`/`apps/dashboard/package.json`/`landing/index.html` · `deploy/Dockerfile` · repo description+topics (GitHub side) · tag `v0.1.4` + release + GHCR `0.1.4`/`latest` · demo 8112 re-pin.

### 2026-11-11 — M9-B: implement to green (Session B, doctrine-suite step 14) — 13/13 red → 0, merged to main

**Session B, fresh context, GO granted with the director's two scope notes accepted** (pricing v0 documented placeholder, D23 owns the real table; /settle's positions-direct update without ledger posting is accepted M9 asymmetry, flagged to Session C). First move per kickoff: the director's dirty AGENTS.md amendment ("Director verification depth" clause) turned out destroyed by a Nov 5 reset — re-supplied verbatim by the user at GO and committed standalone (`d5d17f5`). Red baseline re-confirmed on the branch before any code (5 ledger + 8 gateway failures, invariant 9 green by design).

**Implementation, additive only (invariant 10), zero test edits, stub signatures byte-identical:**
- **D43 split** (`crates/ledger/src/settle.rs`): `split_settlement` aggregates burns per bucket; burnless buckets' distributable is RETURNED (undistributed, never crossed); fee = per-bucket `dist × bps / 10_000` (i128, clamped); after-fee remainder splits pro-rata by burns with **largest-fraction remainder allocation, depositor-id tie-break** — deterministic to the micro-unit (same inputs ⇒ byte-identical split, M11-reproducible); `bucket_positions` = ordered read of migration 0016's positions.
- **Routing** (`crates/gateway/src/depositor_mode.rs`): `ProRataByClaims::weight == contributed_micros` (claims.contributed — the ONE source); `select` mixes ANY u64 draw via **splitmix64** (validated pre-implementation against the suite's exact tolerance math: 307/400, 65/80, 4/2) then walks the cumulative ladder; hot path draws from a process AtomicU64 counter — no RNG, no new deps. Bucket registry: family serves model iff equal or **hyphen-prefix**, longest match wins (deterministic tie-breaks); key registry LEFT-JOINs positions so missing books are visible, not silent; `eligible_keys` = bucket ∧ healthy ∧ remaining > 0 (revoked/invalid never dialed).
- **Overdraw guard** (same file): ONE conditional UPDATE (`burned + estimate ≤ contributed`) per A-020's atomicity shape; refusal fails CLOSED (unknown key/missing position/DB error ⇒ never dial). Stub single-argument reserve/settle/release implemented for single-bucket keys + bucket-aware `_for` forms for the hot path (multi-family keys).
- **Pricing slice v0** (`PRICE_MICROS_PER_TOKEN = 150` µ$/token = $0.15/1K): deterministic integer cost, **root pools only** — V1 keeps cost 0 (pinned by gateway tests/api.rs "cost stays 0 until pricing (D23)"; placeholder owned by D23).
- **Metering + attribution** (`crates/gateway/src/db.rs`, `chat.rs`): `insert_usage_event_attributed` writes the three migration-0016 columns at the A-020 response-end settle moment (NEVER at reserve — invariant 11); `UsageEvent` struct untouched (existing tests construct it); reserve→upstream→settle/release lifecycle wired symmetrically on buffered AND streaming paths; quota_buckets untouched (the tripwire stays armed).
- **Endpoints** (`crates/gateway/src/m9_api.rs`, merged into `build_full_app` — gateway owns them because the deposit path posts `deposit.capacity` via `SqlLedger` and settle calls the ledger split; control stays ledger-free, no cycle, no second SQL truth): `POST /api/v1/pools/{id}/deposits` (root-gated; envelope-seals the key; mints-or-links depositor; per-bucket positions splitting the contribution deterministically, upsert-additive; posts deposit.capacity through the books; 201 `{depositor_id, provider_key_id, key_prefix}`), `GET …/bucket-positions` (root-gated read of the books), `POST …/settle` (root-gated; batches the window's attributed rows; per-bucket distributable = Σ row cost; rule-8 band 500–1000 bps enforced at the surface; credits payouts onto positions; the contract JSON). `POST /api/v1/pools` gains optional `kind: "org"|"root"` (default org — V1 byte-identical).
- **V1 preservation (invariant 9):** family pools keep first-available selection, unattributed rows, cost 0; both M9 endpoints refuse org pools (4xx); the V1 pin rides every suite run.

**Verification:** both doctrine suites 13/13 red → 0 dual-DB (ledger 5/5, gateway 9/9 including the green-by-design V1 pin); **full workspace (excluding pool) 186/186 dual-DB twice consecutively** (SQLite tempfiles + throwaway PG 16 container `tributary-pg-m9b` on :5433; one transient m9_doctrine flake in the first under-load pass, clean in both confirmation passes); `cargo fmt --check` clean; `clippy --workspace --all-targets -D warnings` clean (excluding pool); `clippy -p tributary-gateway --features geoip -D warnings` clean; `cargo check -p pool` clean. **Pool test suite deferred to CI on the merged head** — its dev-dep chain (solana-program-test → openssl-sys 0.9.117 from-source) cannot build under the Windows-cargo interop (Git-for-Windows perl is stripped: Locale::Maketext::Simple injectable via PERL5LIB, ExtUtils::MakeMaker not worth mutating the machine for; pool shares zero code with M9's crates). Local command that would clear it: a Linux-side toolchain (WSL rustup) or Strawberry Perl. **Dependencies: none added** (splitmix64 is 5 in-file lines; ledger path dep predates this session).

**Known limitations / honest notes:** (1) pricing v0 flat rate, root-only, D23 replaces; (2) /settle does not post to the books and does not mark windows settled — overlapping windows double-credit `earned_micros` (operator discipline until Session C rules); (3) single-argument reserve/settle/release stubs are single-bucket-key only (the `_for` forms serve the hot path); (4) a picked-then-refused key 429s without fallback to other eligible keys (pick-then-reserve is the contract order — Session C bait); (5) throwaway PG container + PERL5LIB folder removed at close (step 13 below).

**CI close-out (pre-existing main rot, fixed to deliver DONE-WHEN's green):** the merge run ([42939023038](https://github.com/Phat1911/Tributary/actions/runs/42939023038)) came back **Rust (fmt/clippy/test incl. the full pool suite on ubuntu) ✓, Dashboard ✓, SDK contract ✓** — with exactly the two failures main already carried BEFORE the merge (run 42730913935 on 90eb4d8): (a) **cargo-deny / RUSTSEC-2026-0459** — libsqlite3-sys bundled-source CVE; NOT-applicable-by-configuration here (no `bundled` feature anywhere; sqlx-sqlite 0.9.0's own dep activates only pkg-config/vcpkg; every build links SYSTEM sqlite; the fixed 0.39 is unreachable inside sqlx's `<0.38` range and 0.9.0 is the latest release) → `deny.toml` ignore with the full rationale inline + **A-045** in AUDIT.md (workflow step 10 justification: zero new dependencies — the change is one documented ignore line whose deletion at the next sqlx bump is the revisit test); (b) **E2E / Playwright cannot target ubuntu26.04** (ubuntu-latest image rollover) → the e2e job pinned to `ubuntu-24.04` with an unpin comment. Both fixes committed to main AFTER the merge — the merge commit itself stays pure doctrine.

**Fast jump:** `crates/ledger/src/settle.rs` · `crates/gateway/src/depositor_mode.rs` · `crates/gateway/src/m9_api.rs` (new) · `crates/gateway/src/{chat,db,routing,lib}.rs` · `crates/control/src/api.rs` (pool kind) · `AGENTS.md` (chore d5d17f5) · `deny.toml` + `.github/workflows/ci.yml` + `AUDIT.md` A-045 (CI close-out) · `PLAN.md` (this entry).

### 2026-11-02 — M9-A: doctrine suite (Session A, step 14) — EXPECTED-RED on `m9/doctrine-suite`, GO gate pending

**Doctrine-suite mode, first execution.** Session A restated doctrine + plan, waited for GO (granted with two refinements: ONE contributed-value name — `claims.contributed`, `capacity.contributed` never read by routing/overdraw; report shape = table of contents). Then, same-commit: **D43** filed (SPEC Appendix A) + **A-044** (step-9 ambiguity: "pro-rata accounting" undefined — resolved by D43; A-030 precedent); **migration 0016** (additive attribution columns: `provider_keys.depositor_id/model_families`, `usage_events.depositor_id/bucket_provider/bucket_model_family`, new `depositor_bucket_positions` — schema-as-interface, logic stays B's); **stub interfaces** (`crates/ledger/src/settle.rs` — Bucket/BurnRecord/Payout/SettlementSplit/`split_settlement`/`bucket_positions`; `crates/gateway/src/depositor_mode.rs` — bucket registry, per-depositor key registry, `RoutingPolicy`/`ProRataByClaims`, `attribute_period_burns`, bucket-capacity reserve/settle/release; gateway now depends on tributary-ledger for the single `Bucket` type — no new external deps); **the suite** — 14 tests across `crates/ledger/tests/m9_doctrine.rs` (invariants 1,2,3,4,7 — seeded-LCG property walks + posting-through-the-trait reconciliation) and `crates/gateway/tests/m9_doctrine.rs` (invariants 1,2,3,5,6,8,9,10,11 — public-API journeys per step 12, M9 endpoint contract documented in the file header). Invariant 9's V1-preservation pin is GREEN on the branch BY DESIGN. CI push-trigger extended to the branch (expected-red run = the GO-gate artifact).

**Session B contract:** implement the stubs + the M9 public endpoints (deposits/settle/bucket-positions/kind:"root"); NEVER edit a test — a test that must change is a doctrine question and routes through the user (rule 6 extended).

**Fast jump:** `migrations/0016_m9_depositor_attribution.sql` · `crates/ledger/src/settle.rs` + `lib.rs` · `crates/gateway/src/depositor_mode.rs` + `lib.rs` + `Cargo.toml` · `crates/ledger/tests/m9_doctrine.rs` · `crates/gateway/tests/m9_doctrine.rs` · `SPEC.md` (D43) · `AUDIT.md` (A-044) · `PLAN.md` (this entry) · `.github/workflows/ci.yml` (branch trigger).

### 2026-11-02 — M8 CHORE: devnet program synced to HEAD 460fd00 (Session C fix live on-chain)

**Ops, not code — nothing merged from this chore** (the docs commit below is
the only repo change). Preflight → buffer → **extend_program +65,536 B** →
**2-of-2 upgrade** (founder + teammate-rotated, vault-signed, [Solscan](https://solscan.io/tx/576QrbHPxvDB3P63nHedFA5hDqVBXJchzkauEvrpAJzHUyyDCnfd6KhXaRw2gePS7RF2NQh2eM5qsgj6wwCdeaP5?cluster=devnet))
→ resume via 2-of-2 → live verification, all evidence in
`docs/devnet-soak-m8.md` (sync section). Headlines: pool state INTACT
(upgrade-safe diff: state.rs zero-diff, errors append-only); **A-042 proven
live** (emitted `supply_after`/`vault_balance_after` == on-chain truth on
`record_contribution`/`prepay_renter` — the old code emitted pre-instruction
values); burn + prepay/refund round-trip exact through both doors; pool ends
ACTIVE; authority stays the Squads vault throughout.

**New ops knowledge (dated):** (1) first-ever GROWN ELF on this deployment —
the loader's ProgramData needed `extend_program` BEFORE the upgrade, and the
runtime allowlists loader instructions from CPI to Upgrade/SetAuthority/Close
ONLY, so extend is a top-level payer tx (no authority account at all);
allocation now 348,781 B (M11 headroom). (2) Buffer authority parses at bytes
5..37 (option tag at 4) — the soak client's 4..36 is off by one (A-040
class; noted in the runbook, client untouched per "nothing merges"). (3) Two
stale approved-but-unexecuted ms proposals (indexes 7, 8) from refused
executes are harmless on-chain residue; clearable by a
`transaction_accounts_close` vote. (4) `initialize` on the born singleton
refuses for ANY signer at anchor's init constraint — the A-041 gate guards
unborn pools (rig-pinned `c1`) and every future deployment.

**Verification:** upgrade tx slot 517758888 → 517759050 (authority vault);
pool admin/backend/layout byte-identical; event-mirror == chain truth on both
probed instructions; vault/record back to 0 after the round-trip; deploy key
recovered the buffer rent via the upgrade spill (7.82 SOL). Local tree
clean; the throwaway ops driver was deleted (never committed).

**Fast jump:** `docs/devnet-soak-m8.md` (sync section) · `PLAN.md` (this entry).

### 2026-11-02 — M8 SESSION C FIX: A-041 + A-042 fixed (GO-gated), A-043 accepted-until-M10

**Persona & gates.** Fix session per kickoff (senior-Solana-engineer persona; each Session-C PoC treated as a spec). GO proposal accepted at the gate for: A-041 direction **(a)** — implemented as the *deployment authority = the program's upgrade authority* (the naive "admin-arg-signs" variant was ruled out with evidence: an attacker self-appoints); and A-042 fixing the fourth same-class emitter (`ClaimsBurned.supply_after`) in the same pass. Rule 6 honored: c1/c2a-c2c flipped from finding PoCs to regression pins exactly per the handoff contract (same attacker chair, assertions on the healed behavior — each flipped assert is STRONGER than the one it replaced); c3-c7 are byte-identical to Session C's authorship.

**A-041 (med → fixed).** `initialize` now requires the deployment authority's signature: the handler derives the loader ProgramData PDA of `crate::ID`, owner-checks it against the BPF Upgradeable Loader, parses the 45-byte header (u32 variant 3, u64 slot, u8 option at 12, authority at 13..45 — the A-040 lesson's pinned layout), and requires that authority to be the tx signer (`PoolError::DeploymentAuthority` = 6011, appended last so every pinned code holds). On devnet the authority is the Squads vault, so the pool's BIRTH is a 2-of-2 voted action — the deploy→initialize window is not capturable, refusals are atomic (singleton proven unborn), and an immutable deployment refuses outright. Rig evidence for the mechanism: program-test's genesis helper pins the authority to the unsignable `Pubkey::default()`, so `common::start()` now overrides the ProgramData via the sanctioned `add_account` path with a per-process random keypair (45-byte header + ELF, hand-rolled bytes). Flipped pin `c1_initialize_front_run_is_refused_without_deployment_authority`: attacker self-appointment AND substituted-program_data both refuse with 6011; no partial state; operator's co-signed initialize lands (payer ≠ governor); attacker-as-backend record refused, victim row never exists. lib.rs module/instruction docs now state the true guarantee (the old "no window" sentence is gone). Soak client step 4 + `docs/devnet-soak-m8.md`: initialize is now an ms-executed transaction (vault as `upgrade_authority` signer; historical 2026-11-01 evidence kept with a dated note).

**A-042 (med → fixed).** Every CPI-adjacent emitter reloads the mutated account before `emit!` (`vault.reload()?` ×2, `claim_mint.reload()?` ×2). Reload — not pre-state+delta — deliberately: the event must equal chain truth BY CONSTRUCTION; computed deltas assert an invariant they do not observe (a future fee-bearing USDC would falsify them silently). Events-section contract comment added: every `*_after` field is post-instruction truth. c2a/c2b/c2c flipped to the fresh values (0→5M, 5M→2M, 0→10M), each leg asserting mirror == truth on both sides.

**A-043 (low → accepted until M10; founder may override).** No code change per the director ruling. **M10 DESIGN CONSTRAINT (for the M10 kickoff): checkout MUST decide payer-identity binding for custodial-funded prepays** — books-side `prepaid.renter` attribution vs the paying `renter_key` — and the custodial-devnet flow (backend holds renter keys) must stay workable either way. `c3_prepay_can_credit_a_third_identitys_record` stays green as the standing pin of the accepted behavior (red-ready to flip the day binding is designed).

**Deps (step 10).** One dev-dep added: `solana-account =4.3.1` — genesis ProgramData override construction only; already inside the agave 4.1.2 lattice via solana-program-test (lock diff = exactly one edge, zero version moves — the A-033 lattice held; CI builds `--locked`).

**Verification.** `cargo-build-sbf --arch v3` (post-fmt ELF, the exact test subject) → pool crate **37/37** (4 unit + 20 adversarial + 4 journey + 9 audit — the flipped c1/c2 pins in CI permanently); `cargo fmt --all -- --check` clean; `clippy --workspace --all-targets -D warnings` clean; soak crate `cargo build --release` clean. Workspace dual-DB suite + push/CI verdict of the pushed head: in the DONE report (step 8). Devnet untouched.

**Fast jump — Session C fix touched:** `programs/pool/src/{lib,errors}.rs` (A-041 gate, A-042 reloads, docs) · `programs/pool/tests/common/mod.rs` (ProgramData override, loader const, deploy authority, initialize builder) · `programs/pool/tests/audit_session_c.rs` (c1/c2 flips + header) · `programs/pool/tests/{journey,adversarial}.rs` (fixture wiring only) · `programs/pool/Cargo.toml` + `Cargo.lock` (one dev-dep edge) · `scripts/devnet-soak/src/main.rs` + `docs/devnet-soak-m8.md` (ms-executed initialize) · `AUDIT.md` (A-041/A-042 fixed, A-043 accepted-until-M10) · `PLAN.md` (this entry).

### 2026-11-02 — M8 SESSION C: adversarial audit (step 14, fresh context) — 3 PoC-backed findings, 6 categories attempted-clean

**Persona & discipline.** Web3 smart-contract security auditor (director-named persona), fresh context, composition-first: the instruction alphabet × multi-instruction interleavings, every step individually legal. LOCAL rig only — SBF artifact rebuilt from HEAD (`cargo-build-sbf --arch v3` with the in-repo toolchain homes; the audit tests load those exact bytes); devnet untouched (soak evidence reused read-only). First chore executed: the director's dirty AGENTS.md step-14 amendment committed standalone (`fe8bdab`). Session C edited NO code and NO existing test; all findings route back through the user (step 14).

**Findings — AUDIT.md A-041…A-043, every one reproducible (`cargo test -p pool --test audit_session_c`, 9/9):**
- **A-041 (med, open) — permissionless `initialize`:** the first funded caller between deploy and the operator's initialize captures admin+backend for the whole deployment (D42 burns the program id for the operator); the captured backend then attests unbacked claims. lib.rs's "no window where a single dev key administers the pool" claim is falsified by PoC `c1`.
- **A-042 (med, open) — stale mirror events:** Anchor's deserialized-at-entry account copies are never reloaded after CPIs, so `PrepayRecorded/PrepayRefunded.vault_balance_after` and `ContributionRecorded.supply_after` emit PRE-instruction values (0 on the first record's supply). These events are M11's designed reconciler source and the A-039 detection layer — the mirror a subscriber rebuilds is wrong on EVERY event. PoCs `c2a/c2b/c2c` (simulate_transaction log capture + hand-rolled base64 event decode; no new deps).
- **A-043 (low, open) — unbound prepay identity:** the `renter` ARG is not bound to the paying `renter_key`; money can be prepaid into a third identity's record, which that identity can exit through the direct door. Conservation holds (no solvency break) — the harm is M10/M11 attribution drift. PoC `c3`.

**Attempted-clean (silence documented, step 14):** (1) *custody under composition* — deterministic 3-seed × 90-op sequence fuzz over the whole instruction alphabet mixing legal and illegal shapes (wrong doors, overdraws, u64::MAX edges, foreign destinations, mislabeled prepays, missing gate signers, pause/resume mid-flight, rotations-to-rogue): `vault == Σ prepaid` and `supply == Σ claims` held after EVERY op (`c7`); directed chains record→pause→burn→resume→refund, rotation-mid-sequence (no post-rotation window), rotation-cannot-imprison (`c6`). (2) *authority/governance* — admin `has_one`+Signer on every lever; admin rotation retires the old key instantly (`c5` leg d); backend rotation likewise (`c6` leg 2); single-key-upgrade refusal + 2-of-2 upgrade/pause/rotation are devnet-soak facts (read-only reuse; the BPF-loader upgrade path is not exercisable in program-test). (3) *claims & doors* — one shared `require_exit_authority`; direct-door refund overdraw refused (`c5` leg b); burn-while-paused refused on BOTH doors (`c5` leg a); zero refund refused (`c5` leg c); rule 9 proven at the TOKEN layer for the first time — a raw Token-2022 transfer of claims refuses with `TokenError::NonTransferable` (0x25) BEFORE any signature check, and the control pair (normal mint: signed transfer SUCCEEDS; NonTransferable mint: same signature REFUSED) isolates the extension as the refusing layer (`c4`). (4) *Token-2022 paths* — USDC side hard-pinned to Token v3 by Anchor owner checks; claim side pinned to Token2022 with mint/authority/token-program constraints; the NonTransferable+ImmutableOwner shapes were matched empirically against the program's own on-chain accounts (mint 170 B, row 174 B — measured, then mirrored; the doctrine suite never transfers claims, it only checks the extension flag). (5) *arithmetic* — all on-chain money math is checked ops; fuzz u64::MAX legs refuse cleanly. (6) *PDA substitution / D42* — every account seeds-bound under the program id, canonical bumps; the suite's two forgery shapes plus the fuzzer never produced a substitution.

**Suite-recursion pass (does the suite encode the doctrine?).** Strongly encodes: the door triad, both D40 mirrors per leg, pause-every-movement-class, forged-mint refusal, rule-9 flags, backend rotation. Gaps found — each was then attacked through the public surface in `audit_session_c.rs`, and the CODE held everywhere except where a finding is filed: initialize front-run never tested (A-041 live); renter/renter_key binding never tested (A-043 live); events never decoded or asserted anywhere (A-042 live); burn-while-paused untested (pinned `c5a`); direct-door refund overdraw untested (pinned `c5b`); zero-amount refund untested (pinned `c5c`); `set_admin_authority` never exercised in any suite (pinned `c5d`; the devnet soak did prove it live); no sequence/property fuzz existed (`c7` adds it).

**Observational (design notes, NOT findings).** (a) *reserved[64] cannot carry per-bucket positions (M9/D43):* it is 64 bytes on the SINGLETON while positions are per-depositor × per-bucket; claim rows are Token-2022 accounts whose layout the token program fixes (a single u64 balance — no custom fields ever). reserved[64] CAN carry a commitment: a 32-byte Merkle root of per-bucket positions + challenge-window parameters (exactly the A-039/M11 seam already anticipated); the positions themselves must stay in the books + Merkle leaves, or a new PDA family. (b) *Donation asymmetry:* anyone can SPL-transfer USDC directly into the vault PDA (token accounts accept inbound transfers), so externally `vault ≥ Σ prepaid`, never `==`; the mirror equality the suites assert holds only because the tests move money solely through the program. Direction is conservative (excess is stranded, not spendable) but M11's reconciler must compare `vault ≥ Σ prepaid` and treat excess as an alarm, not a given. (c) *Rent-lock:* claim rows and prepaid records have no close instruction — zero-balance accounts lock rent forever (backend-paid). Acceptable at M8 scale; should be a deliberate M9+ decision.

**Artifacts:** `programs/pool/tests/audit_session_c.rs` (NEW file, 9 tests — Session-C evidence; the three finding PoCs assert the bugs EXIST and go red when fixed, which is the handoff contract for the fix session) · `AUDIT.md` (A-041…A-043) · `PLAN.md` (this entry) · AGENTS.md chore `fe8bdab` (first chore). Deps: none added (hand-rolled base64 + raw wire builders; the lock lattice untouched). Local verification: pool crate 37/37 (4 unit + 20 adversarial + 4 journey + 9 audit), `cargo fmt --check` clean, `clippy --workspace --all-targets -D warnings` clean. Devnet: untouched, read-only.

**Fast jump — Session C touched:** `programs/pool/tests/audit_session_c.rs` (new) · `AUDIT.md` (A-041…A-043) · `PLAN.md` (this entry) · `AGENTS.md` (chore commit fe8bdab).

### 2026-11-01 — M8 devnet soak EXECUTED: all 10 steps green; done-when satisfied

**Unblocked by the founder** (faucet SOL for the deploy key; Circle browser faucet for the renter wallet — the API is retired, 404+reCAPTCHA). Final run evidence lives in `docs/devnet-soak-m8.md` (every sig) and `deploy/devnet-m8.json` (deployment facts). Highlights: program `9pEmyx…` deployed, upgrade authority = Squads vault `BhLQqw…`; **D40 proven live** (record_contribution minted claims with vault=0); **escape hatch proven live** (burn_claims with ONLY the depositor key in the transaction); renter prepay→refund round-trip exact through BOTH doors (vault==record==10 USDC → 0/0, wallet whole); single-key upgrade REFUSED; pause (error 6000) + resume + program upgrade + teammate rotation all executed as 2-of-2 vault transactions.

**The soak's real lesson — resilience engineering.** Eleven live bugs found and fixed DURING the run (all in tooling, none in the program — the on-chain code passed every step on first touch): unbound variable + dead Circle API in the orchestrator; a CLI-form the balance poll used that always read empty; `set -e` killing the script silently on one dropped RPC request; `write-buffer --buffer-authority` needing the KEYPAIR file not the pubkey; the Squads ProgramConfig treasury requirement (`require_keys_eq!` — treasury must be THEIRS, creation fee read from config); the ProgramData authority parser reading from-memory offsets and producing garbage (fixed by dumping the live bytes — never parse from memory); backend hot key having zero lamports on devnet; fee-payer/signer mismatches on direct-door and multisig legs; the buffer authority needing handover to the vault before a vault-signed upgrade; and the pool arriving PAUSED on restart (now resume-aware, which re-proves the resume lever). Each fix is commented at its site with the date.

**Bookkeeping:** SPEC §14 M8 ticked with the implementation pointer; docs evidence + deploy/devnet-m8.json filled; AUDIT A-040 records the parser-from-memory lesson (evidence integrity class). Zero V1 change; no new dependencies.

**Fast jump:** `docs/devnet-soak-m8.md` · `deploy/devnet-m8.json` · `scripts/devnet-soak/src/main.rs` (resilience fixes) · `scripts/devnet_soak_m8.sh` (orchestrator fixes) · `SPEC.md` (§14 tick) · `AUDIT.md` (A-040) · `PLAN.md` (this entry).

### 2026-11-01 — CI red on both M8 pushes: root cause fixed (SBF prerequisite), E2E flake hardened, D39 backfilled

**Root cause (director-diagnosed, confirmed in the Actions logs):** the Rust job's `cargo test --workspace` includes `programs/pool`, whose suites load the REAL SBF artifact (A-034 rig) — CI never built it, so all 20 program tests panicked on the missing-ELF assert. Local 200/200 was real; GitHub never built the test subject. Second issue: the first run's Dashboard E2E failure was a stack-boot flake (passed on rerun).

**Fixes.**
- **CI + SBF prerequisite — option (a), the rust job owns it.** Chosen over a separate "Program (SBF)" job because (workflow step 10 justification): it keeps ONE test verdict for the whole workspace — exactly the local semantics (`cargo-build-sbf --arch v3` from `programs/pool`, then `cargo test --workspace`), no job-split where the workspace run excludes pool and the program suite becomes a second-class citizen, and no duplicate workspace compile (the separate job would rebuild everything pool's dev-deps touch). No new cargo dependencies — the added "dependency" is the pinned anza release channel **v4.1.2** (the exact toolchain the A-033 lock lattice was built for; a newer CLI is not validated), cached under `~/.local/share/solana` + `~/.cache/solana` + `programs/pool/target`, keyed on `Cargo.lock`. CI's ELF uses an ephemeral program keypair (none is committed): the embedded address never enters execution — tests register the program at `declare_id!` and derive every PDA from it. Rule 6 honored: no skip-if-missing anywhere; the harness's hard ELF assert is what CI now satisfies, not bypasses.
- **E2E flake hardened** (`scripts/manual_journey_m4.py` + `scripts/e2e_j6.py`): the boot wait now requires TWO consecutive HTTP answers (a single answer can race still-initializing request state — the observed flake family), 60s→90s ceiling, and on boot-timeout the server log tail is dumped into the failure message. The E2E runner now ALWAYS keeps the throwaway server's log (`target/e2e-server.log`, gitignored) and prints its last 60 lines when Playwright fails — the next flake names itself.
- **D39 backfilled** in the SPEC D-log (gapless numbering restored; history kept honest — the ruling was folded into D38's rider at M7 GO; own anchor now, sweep ≤ accrued `equity.operator` recorded).
- AGENTS.md step-8 CI-verdict clause (director amendment, on disk) committed in the same commit.

**Verification:** local `cargo-build-sbf --arch v3` + `cargo test --workspace --locked` green (the exact CI sequence); `bash -n`/py_compile on the touched scripts; workflow YAML linted by push (Actions). CI verdict of the pushed head is in the session's DONE report per amended step 8.

**Fast jump — chores touched:** `.github/workflows/ci.yml` · `scripts/manual_journey_m4.py` · `scripts/e2e_j6.py` · `SPEC.md` (D39) · `PLAN.md` (this entry) · `AGENTS.md` (director's amendment).

### 2026-10-31 — M8 doctrine fix (director audit): D40/D41/D42 executed; program reshaped, suites rewritten

**Trigger.** Director doctrine audit (10 items + self-report) on suspicion of V2 drift. Verdicts: item 1 DRIFT (exit-without-cooperation missing — withdraw was backend-only), item 2 DRIFT (deposit moved USDC; pre-ruled D40), item 6 PARTIAL (renter-refund separability), all others ALIGNED. Self-report named both drifts before the fixes were ruled. Pre-filed rulings D40/D41 + new D42 recorded in SPEC §Appendix A same-commit as required.

**Executed fixes.**
- **D40:** `deposit` → `record_contribution` (mint-only; claims = micro-USD valuation of Path-B credits from the books; NO token transfer), `withdraw` → `burn_claims` (burn-only; no USDC out). Module docs rewritten around "why the vault never holds depositor principal."
- **Scope A (ruled):** minimal `prepay_renter`/`refund_renter` pair — the ONLY USDC path. Per-renter prepaid records as PDAs `[prepaid, renter]` (money-custody class, `RenterPrepaid { amount, bump }`); prepay increments vault + record; refund decrements both and is bounded by the renter's OWN on-chain record (`amount ≤ prepaid.amount`), never an operator attestation. This resolved audit item 6: separability is now on-chain fact.
- **D41 rider (two doors):** every exit (`burn_claims`, `refund_renter`) accepts backend (assisted, rule 10) OR the named identity's own key (direct, exit-without-cooperation), one shared `require_exit_authority`, identical ceilings on both doors. `record_contribution` stays backend-only deliberately: minting is an operator ATTESTATION from the books — a self-service mint would let anyone claim arbitrary contributions (A-039 documents the accepted caveat + containment).
- **D42:** no-cross-pool test added (`forged_claim_mint_from_foreign_deployment_refused` — two forgery shapes, both refused, real rows untouched).
- **Rule-8 guardrail (approved):** if the fee band ever goes on-chain it lands in `reserved` behind multisig AND still requires explicit user approval + D-log — a vote alone never changes the band (documented in state.rs + lib.rs).

**Test results.** Program: **28/28** (4 unit incl. new prepaid-layout tests, 20 adversarial — the director-ruled door triad first, refund-ceiling separability, both forgery shapes — and 4 journey: initialize-locked, contributions-are-records-not-money (vault stays 0 while claims grow — the D40 proof), renter round-trip through both refund doors, admin lifecycle pausing every movement class + backend rotation). fmt + clippy `-D warnings` clean (program + soak crate). Soak steps 5/6 rewritten renter-shaped (record + DIRECT-door burn; prepay → assisted + direct refunds) with a hard D40 violation check; orchestrator Circle-faucet section now targets the custodial user key as the renter wallet (≥10 USDC; depositor identity needs no USDC). Devnet soak still awaits founder faucet funding — unchanged blocker.

**Deps:** none added, none removed. **Zero V1 change:** `crates/` and `apps/` untouched.

**Fast jump — doctrine fix touched:** `programs/pool/src/{lib,state,errors}.rs` · `programs/pool/tests/{common/mod,journey,adversarial}.rs` · `scripts/devnet-soak/src/main.rs` · `scripts/devnet_soak_m8.sh` · `docs/devnet-soak-m8.md` · `deploy/devnet-m8.json` · `SPEC.md` (D40/D41/D42 + §14 annotation) · `AUDIT.md` (A-037…A-039) · `PLAN.md` (this entry).

### 2026-10-30 — M8 (local half): Solana escrow vault + claim registry — program, suites, soak client; devnet soak pending

**Scope (SPEC M8 row).** `programs/pool` Anchor program: escrow PDA custody of devnet USDC, deposit/withdraw of depositor principal, Token-2022 claim registry with `NonTransferable` (rule 9), 2-of-2 Squads multisig authority (devnet; production posture stays SPEC 2-of-3), program upgradable via multisig only, rule-10 discipline (no member/renter/depositor wallet), M7 seam mirroring. **NOT DONE YET: the devnet soak itself** — devnet airdrop was rate-limited, the founder took the faucet step ("i'll do it later"); everything up to that gate is done and the runbook is one command. **Zero V1 change:** `crates/` and `apps/` untouched; only `Cargo.toml` gained `programs/pool` as a member + a workspace release profile.

**Program** (`programs/pool/src/{lib,state,errors}.rs`, 7 instructions): `initialize` (singleton pool PDA, manual NonTransferable-mint CPI chain — anchor-spl has no non_transferable constraint — mint authority = pool PDA; vault token account owner = pool PDA), `deposit` (USDC source→vault + claim mint_to; `init_if_needed` claim row `[claim, depositor]` owned by the POOL; backend hot key pays rent), `withdraw` (burn claims + vault→destination; **backend signs ONLY** — rule 10; claims ≥ amount enforced), `pause`/`resume` (admin circuit breaker), `set_backend_authority`/`set_admin_authority` (multisig-gated rotation). `check_withdrawal_ceiling` = documented M11 no-op seam. Teaching comments throughout (founder learning Rust). Money is u64 micro-units; the 6-decimals seam is asserted at initialize AND in tests.

**Test rig — the hard-won part.** 16/16 green: 3 unit (state) + 10 adversarial (wrong signer/owner/mint/zero/overdraw/paused/non-admin/double-init/rule-9 lock/ownership) + 3 journey (initialize+registry locked; deposit×2/withdraw×2 round-trip with a vault↔claim mirror assertion after EVERY step; admin lifecycle). Two findings of note, both in AUDIT: **A-033** the solana dependency lattice has no floor — the lock is pinned crate-by-crate to agave v4.1.2's own Cargo.lock (wincode 0.5 cohort; `cargo update` WILL re-break; CI builds `--locked`); **A-034** anchor 1.2 + program-test 4.1.2 host-builtins are fundamentally incompatible (dual solana-sysvar stub statics) → tests load the REAL SBF artifact (`target/deploy/pool.so`) into the SBPF VM via `add_upgradeable_program_to_genesis` — the exact bytes that ship to devnet. Prerequisite: `cargo-build-sbf --arch v3` before `cargo test -p pool` (missing ELF = hard error, never a skip). Also: anchor instruction discriminators are namespaced `global:` (anchor-syn 1.2), accounts are consumed POSITIONALLY, and the rent sysvar is a declared account (host/SBF parity).

**Soak client** (`scripts/devnet-soak/`, standalone crate — its solana 1.18/squads cohort cannot live in the main workspace): steps 0-10 — USDC shape check, 2-of-2 Squads multisig create, authority→vault, single-key upgrade REFUSED proof, initialize, deposit/withdraw round-trip (25 USDC), pause via 2-of-2, paused-deposit refused, upgrade via buffer + multisig, member rotation. Built clean (`cargo build --release` ✓); byte-array consts self-checked at startup. Orchestrator `scripts/devnet_soak_m8.sh` (re-runnable, skips completed steps, non-interactive faucet polling). Runbook `docs/devnet-soak-m8.md`.

**Dependencies (every one justified).** anchor-lang/anchor-spl `=1.2.2` (framework; default v3 cohort — see A-033), solana-program-test `=4.1.2` + `agave-unstable-api` (in-process validator), granular solana dev-deps pinned to the agave 4.1.2 lattice (keypair/signer/pubkey/instruction/message/transaction/commitment-config/rent/system-interface/instruction-error/transaction-error), spl-token-2022-interface `=3.1.2` (extension-aware state PARSING only; bytes never cross cohorts), borsh `=1.8.1`, sha2 0.10 (discriminator), tokio. Standalone soak: squads-multisig `=2.1.0`, solana-client/sdk `=1.18.26`, serde_json, sha2, tokio. **A blind `cargo update` re-breaks the build** — the pins are load-bearing. `deny.toml` gained an `[advisories] ignore` list (11 RUSTSEC ids, each commented): every one enters ONLY via the program-test dev-dep chain (agave 4.1.2's own pinned tree — same versions agave ships); none compile into release binaries or the on-chain program; upgrading past them = leaving the agave lattice, a deliberate future decision, not drift.

**Test/evidence state.** Workspace: fmt + clippy `-D warnings` clean; `cargo test --workspace` 189 green (one SQLite-lock flake when two cargo jobs share the DB file — the property suite passes 2/2 in isolation; recorded here as the known parallel-invocation caveat); cargo-deny installed and queued for CI parity. Program: 16/16. Devnet: NOT RUN — awaiting founder faucet step; `deploy/devnet-m8.json` placeholders honestly read "FILLED AT SOAK".

**Resume (one command):** founder claims ≥4 SOL at faucet.solana.com for `4N2nTJ8WWwDKVoULt9bymaB6XsrB7HP973y8Ebw6tQhV` (deploy key), then `bash scripts/devnet_soak_m8.sh 2>&1 | tee target/soak-logs/soak-$(date +%Y%m%d-%H%M%S).log` — it deploys, faucets USDC (Circle API, browser fallback documented), runs the soak, verifies the post-soak authority is the Squads vault. Then: fill the evidence section of `docs/devnet-soak-m8.md`, tick §14.

**Fast jump — M8 touched:** `programs/pool/**` (src, tests/common, tests/{journey,adversarial}, Cargo.toml, Anchor.toml) · `scripts/devnet-soak/**` (crate + lockfile) · `scripts/devnet_soak_m8.sh` · `docs/devnet-soak-m8.md` · `deploy/devnet-m8.json` · `Cargo.toml` + `Cargo.lock` (member + lattice pins + release profile) · `.gitignore` (m8-keys, elfs) · `AUDIT.md` (A-033…A-036) · `PLAN.md` (this entry).

### 2026-10-28 — M7: LedgerTrait + double-entry ledger (V2 truth spine, ships dark)

**Scope (SPEC §6/§11, V2 M7 row + kickoff GO rulings):** the double-entry ledger, built but not open — no Solana, no deposits, no renters, no member surface, zero live request-behavior change. Chart of accounts + posting-rule-only creation + DB-enforced append-only + property-tested invariants + loud solvency.

**Kickoff rulings honored:** migration numbering kickoff said 0005 (stale) → director verified next is **0015**. "Budget→balance migration" ambiguity → **D38** (same commit, 8bbee09): preparation, never conversion — nothing mints balances from quotas; recorded in AUDIT A-030 per workflow step 9. Chart ambiguities routed back before any DDL: **Σ payable = custodial-cash debts only** (contributed principal → `claims.contributed`, outside rule 7, liquidity-buffer governed) and **operator fee → `equity.operator`** (not a payable) — both director-ruled at GO, recorded in D38 rider + AUDIT A-031.

**Schema (migrations/0015_ledger.sql):** `chart_of_accounts` (normative seed: 7 enum-coded accounts — cash.escrow, capacity.contributed, prepaid.renter, payable.depositor, claims.contributed, equity.operator, revenue.usage; typed columns + allowed-counterparties JSON, operator-perspective books), `ledger_accounts` (code→chart, owner_kind renter/depositor/org/operator, UNIQUE per owner+currency), `ledger_entries` (txn_id, seq, template_code, amount>0 CHECK, direction CHECK, ref, ts — the append-only truth), `ledger_account_balances` (signed Σdebits−Σcredits cache). House style kept: TEXT/BIGINT only, no DB-level FKs (SQLite would not enforce them without a per-connection pragma — referential integrity enforced inside the posting transaction).

**Append-only at DB level (rule 3):** sqlx runs every migration file on BOTH engines, so engine-specific guards cannot live in the .sql — they live in `run_ledger_guards` (crates/common/src/db.rs) hooked into `run_migrations`, the sanctioned home for DB-specific SQL. SQLite: BEFORE UPDATE/DELETE triggers with `RAISE(ABORT, 'ledger_entries is append-only')`, drop+recreated on every start (self-healing after any future table rebuild — structurally stronger than trusting migration authors to re-add them). Postgres: role split — migrations as owner; `tributary_app` NOLOGIN role holding exactly SELECT+INSERT on entries/accounts, SELECT on chart, SELECT+INSERT+UPDATE on the balances cache (a derivative, not truth); explicit REVOKEs kept as documentation (owners bypass grants; the split is the enforcement). No sequences → no USAGE grants needed (TEXT ids minted in Rust). Managed-PG users without CREATEROLE degrade to a loud startup warning, not a boot failure (zero-V1-behavior-change constraint; DBA can create the role by hand — deploy/README).

**Red-first burglar alarms (crates/ledger/tests/append_only.rs):** written BEFORE the guards, run RED (`[sqlite] direct UPDATE … SUCCEEDED — history is mutable, rule 3 is broken`; PG leg equally unguarded) — proof at `target/red-proof/m7-append-only-red.log` — then guards landed and the alarms went green on both engines: UPDATE and DELETE fail *for the right reason* ("append-only" / "permission denied"), INSERT as the app role still works (the alarm must not brick the door), seeded history provably intact. Runs in CI forever via `cargo test --workspace`.

**Crate (crates/ledger):** `MicroUsd` (i64 micro-units newtype, NO float conversions, crate-level `#![deny(clippy::float_arithmetic)]` — float-for-money is now a compile error); typed chart enums with strict parsing (drift = loud error, no fallbacks) + a hand-rolled strict counterpart-array parser (no serde dep); 6 posting-rule templates (the ONLY creation path — `PostingRequest` carries template+amount+owner slots, no leg list exists anywhere); `LedgerTrait` (explicit `impl Future + Send` — axum-ready now, Solana-swap later per SPEC §11) + `SqlLedger` over `common::Db`. Posting concurrency without row locks: cache updates are atomic SQL increments and every draw-down leg carries its sufficiency check inside the WHERE clause (`… AND -balance >= ?`) — race-free on both engines, no FOR UPDATE (which SQLite lacks). Trial balance, reconcile (cache vs entries + global), and solvency all recompute from entries — the cache is never trusted by the checks.

**Tests (16 new, all dual-DB):** journey (§11 story via PUBLIC trait only — fund→consume→deposit→settle fee+distribute→withdraw→solvency math→overdraw refused atomically; workflow step 12 honored, zero raw-SQL seeding), properties (3 seeded-LCG walks × both engines: per-txn Σdebit==Σcredit, trial balance closes, cache==shadow-model==entries, normal balances never wrong-side, rule 7 never violable by template flows; plus DB-chart==code-enum pin), alarms (tampered cache → DRIFT; bypassed lone-debit insert → TRIAL BALANCE VIOLATION; balanced escrow drain → SOLVENCY VIOLATION with exact numbers — proving the honest boundary: INSERT can lie, the detectors catch the lie), burglar alarms above. Ledger harness: **per-test isolated databases** (SQLite tempdir + throwaway Postgres DB per test — solvency sums are global; the shared-DB harness pattern would flake), PG-skip panics like its siblings.

**Bug found and fixed in-milestone (AUDIT A-032):** the M4 journey suite (shared SQLite DB, parallel boots) caught the guard DDL racing itself ("trigger already exists") because the statements ran as separate autocommits on a pool — fixed by running the whole guard set in one transaction (write lock serializes boots). This is exactly why the full workspace suite runs on every milestone: the ledger's own tests, all isolated, could never have caught it.

**Verification:** full workspace **172/172 dual-DB** (SQLite tempfiles + Docker Postgres 16 on :5433, container `tributary-pg-m7`, all 16 new tests included; M4 suite green with the race fix) · `cargo fmt --check` clean · `clippy --workspace --all-targets -D warnings` clean · `clippy -p tributary-gateway --features geoip -D warnings` clean · no `unsafe`. **Dependencies (workflow step 10): NONE added** — Cargo.lock diff is exactly the ledger crate's own edges (anyhow/sqlx/thiserror/tempfile/tokio/tributary-common, all pre-existing in-tree); serde deliberately NOT taken.

**Known limitations / honest notes:** (1) the binary still connects as the DB owner — the `tributary_app` flip is an M10 deployment step (role exists, grants CI-tested via SET ROLE); (2) guards bind the app connection, not the file owner/DBA — outer walls are perms/ops/audit + the ledger's own detectors (A-031); (3) SQLite single-connection `mode=memory` harness path (Windows interop) shares one DB across a test's dbs list by design; ledger tests use per-test isolation so unaffected; (4) local test residue: throwaway `ledger_test_*` databases inside `tributary-pg-m7` (container — `docker rm -f tributary-pg-m7` clears; CI containers are ephemeral); (5) demo/production containers (8111/8112) untouched, as ordered.

**Fast jump:** `migrations/0015_ledger.sql` · `crates/common/src/db.rs` · `crates/ledger/{Cargo.toml,src/{lib,money,chart,posting,ledger,error}.rs,tests/{harness/mod,append_only,journey,properties,alarms}.rs}` · `deploy/README.md` (ledger section) · `SPEC.md` (D38 + §14 tick) · `AUDIT.md` (A-030/031/032) · `PLAN.md` (this entry) · `Cargo.lock` (ledger edges only)

### 2026-10-27 — M6-S1-F1 FIXED + RELEASE v0.1.3 (director scope extension)

**Scope.** Director extension on top of slice 1: fix the minute-budget
defect slice 1 found (dashboard sent `limit_tokens` for the minute
"requests" window), pin the wire payload red-first, reword the two new
docs' workaround notes, release v0.1.3, smoke the released image, re-pin
the 8112 demo stack. Founder's 8111 left to pull at his convenience.

**Fix (`af7a79b`).** `AddBudgetDialog` (`apps/dashboard/app/org/pools/page.tsx`):
window → wire-field mapping — minute ("requests") sends `limit_requests`,
day/month send `limit_tokens` (teaching comment carries the v0.1.2 defect
story). The API already accepted `limit_requests`
(`UpsertQuotaRuleRequest`) — wiring only, zero gateway change.

**Red-first pin (`apps/dashboard/e2e/f1-budget-wire.spec.ts`, joined to
the `e2e_j6` journey run + a NEW CI e2e job).** Pins BOTH mappings —
minute → `limit_requests=N`/`limit_tokens=null` AND day → the inverse
(the full window→field mapping; neither half can regress) — plus the
enforcement meaning through the served dashboard: burst of 8 against a
minute/5 rule = exactly `[200×5, 429×3]`, 429 reads `Limit reached: 5
requests per minute`. RED observed pre-fix (wire carried
`limit_tokens=5, limit_requests=null` — the defect verbatim), GREEN
post-fix, J6 unaffected; minute-boundary flake guard (realign + retry)
in the burst leg. Local runs via `TRIBUTARY_BIN` (prebuilt v0.1.2
gateway — Rust untouched by this fix).

**Toolchain honesty.** `@playwright/test` 1.56.1 declared as
apps/dashboard devDependency (it was an UNDECLARED ad-hoc install in
node_modules; `e2e_j6` now prefers the workspace pin over `npx` — one
source of truth, no npx-cache dependency). New CI job `Dashboard E2E
(Playwright — J6 + F1 budget wire)`: first run GREEN on main
(run 40506644576) — the payload pin is CI-enforced.

**Docs.** Guide §budgets + runbook defect blockquote reworded: minute is
a true request cap since v0.1.3 (6th request in a minute 429s with
`Limit reached: N requests per minute`); pre-0.1.3 symptom retained for
old-image pilots (upgrade, or delete the rule + wait 5 s).

**Release v0.1.3 (`eb32ba8`, tag `v0.1.3`, release run 40507195511
success).** Bump set mirrors the v0.1.2 precedent: workspace Cargo.toml
+ Cargo.lock (5 crates) + apps/dashboard/package.json + README status +
landing eyebrow. CI on main green (Rust/dashboard/e2e/J7/deny). Multi-
arch GHCR: `0.1.3` + `latest`.

**Smoke on the RELEASED image.** Throwaway container on 0.1.3 (8113,
no-auth mock on a private network mirroring the m4-harness paths,
throwaway volume): healthz 200 · create-admin · the repo F1 spec run
against the container's served dashboard: minute →
`limit_requests=5/limit_tokens=null` ✓, day → inverse ✓, burst
`[200×5, 429×3]` ✓, "Limit reached: 5 requests per minute" ✓. Rig torn
down after.

**Demo re-pin (8112).** `tributary-demo` recreated on 0.1.3, SAME
volume + master key + port + dual-homing (bridge + demo-net@172.28.0.3)
+ restart policy — stories and usage parity intact by construction;
healthz 200, dashboard serving. Founder's 8111 untouched (`latest`,
pulls when he likes: `docker compose pull && docker compose up -d`).

**Fast jump — F1 + v0.1.3 touched:** `apps/dashboard/app/org/pools/page.tsx`
· `apps/dashboard/e2e/f1-budget-wire.spec.ts` (new) · `scripts/e2e_j6.py`
· `apps/dashboard/package.json` + `pnpm-lock.yaml` (@playwright/test
declared) · `.github/workflows/ci.yml` (e2e job) ·
`docs/onboarding-org-admin.md` + `docs/pilot-support.md` (defect notes) ·
version bump set (Cargo.toml/Cargo.lock/package.json/README/landing) ·
commits `b3857b4`/`af7a79b`/`eb32ba8` + tag `v0.1.3` · GHCR
`0.1.3`/`latest` · demo stack re-pinned in place.

### 2026-10-27 — M6 SLICE 1: pilot onboarding surface (evidence-independent half)

**Scope.** Four docs, zero code (kickoff: dashboard friction = finding,
never a patch): pilot feedback issue template, image-first upgrade rung
in deploy/README, founder diagnostics runbook, admin first-day guide
(DRAFT v1). Everything verified against a LIVE v0.1.2 GHCR image on
throwaway stacks (ports 8113/8116, own volumes; founder 8111 + demo 8112
untouched; local-registry stand-in for the drift proof; mock upstream =
`scripts/mock_openai.py` in a container — repo contract-test method,
disclosed in the guide's DRAFT banner per director approval).

**Deliverables.** `.github/ISSUE_TEMPLATE/pilot-feedback.yml` (version +
rung + worked/broke[steps+logs]/missing/keep-using; linked from README
"Where to go next") · `deploy/README.md` **Upgrading** rewritten (pull
REQUIRED — `pull_policy: missing` means plain `up -d` never consults the
registry, proven live against a local registry; tag-pin tradeoff, pin
recommended for pilots; worked example v0.1.0→v0.1.2; one-line rollback
with the honest migration caveat — 0.1.0↔0.1.2 schemas are identical
(verified: `git diff v0.1.0 v0.1.2 -- migrations/` empty), which is why
that round trip is clean; volume/.env/master key untouched) ·
`docs/pilot-support.md` (phone runbook: what-version probe (`docker
compose images` — no `--version` flag exists) → healthz meanings →
`docker logs` listening guide → audit log → review queue → fixes #1–#5:
port conflict, docker-group, stale image, `store:false` on pre-D37
images, WSL/two-engines) · `docs/onboarding-org-admin.md` (host→org
admin handoff, member→pool→provider key (validate-on-save)→key shown
once→budget→first request→usage→review-queue orientation; DRAFT v1,
rewritten in slice 2 from pilot friction).

**Journey verification (live 0.1.2, Playwright against the served
dashboard, full journey green, 32.3 s).** Empty box → host login → org →
mint org admin → org-admin login → member → pool (allowlist m-test) →
provider key (Custom → mock, validated `ok` at save) → issue key (raw
captured from the network response AND the reveal toggle) → day budget
100k → first request **200 "Hello!"** → burst under a 300-token cap =
`[200,200,429,429,429,429,429,429]` matching the reserve/settle
arithmetic exactly → mock upstream hit accounting proves **every denial
was pre-upstream** (hits = successes only — rule 4 at work). Screenshots
at /tmp/m6s1/shots (session artifact, not committed).

**Finding M6-S1-F1 (open — dashboard defect, NOT patched per kickoff
rule).** The *Set budget* dialog's "Minute (requests)" window sends
`limit_tokens` (never `limit_requests`) — wire-verified on 0.1.2:
`{"period":"minute","limit_tokens":5,"limit_requests":null}` — so "5
requests/minute" creates a 5-TOKEN-per-minute cap that denies **every**
request at reserve time (live 429: "Estimated 258 tokens … exceeds the
remaining budget of the 5-token minute window"), and the rule list even
displays it back as "5 tokens". Recovery: delete the rule, wait ~5 s
(RULES_TTL — below), member works again (verified). Cause in
`apps/dashboard/app/org/pools/page.tsx` `AddBudgetDialog`; API accepts
`limit_requests` (`UpsertQuotaRuleRequest`), so the fix is a dashboard
one-liner + follow-up test — left for a code slice with director
blessing. Docs handle it honestly: guide §budgets says don't use the
minute window; runbook fix-table covers the all-429 symptom.

**Non-finding, documented.** Quota-rule changes take ≤5 s to reach
gateway admission (`RULES_TTL`, quota.rs, D9 in-proc cache) — my first
"still 429 after delete" detour was exactly this, confirmed against
source + live (fresh key 200s after the TTL passes). Now stated in both
new docs. Also confirmed NOT provider rate-limiting: mock never
rate-limits and denied requests never reached it.

**Residue.** Spec §14 M6 stays open (done-when = first real org
daily-driving); CI untouched; no SPEC change. Slice 2 = rewrite the
guide + feedback loop from the founder's pilot-1 friction log (parallel
lane, not this session). Scratch Playwright spec lived under
`target/m6s1/` (gitignored, removed post-verification).

**Fast jump — M6 slice 1 touched:** `.github/ISSUE_TEMPLATE/pilot-feedback.yml`
(new) · `deploy/README.md` (Upgrading rewrite + pilot-docs pointer) ·
`docs/pilot-support.md` (new) · `docs/onboarding-org-admin.md` (new) ·
`README.md` (Where-to-go-next rows) · `PLAN.md` (this entry + status).

### 2026-10-27 — D37 + RELEASE v0.1.2 (director consolidated instructions)

**Scope.** Director ruling D37 (relayed by the founder after the live
`store` bisect): implement the negation-only field drop, release it as
v0.1.2 (any image without D37 400s the founder's harness dogfood),
smoke the released image incl. the drop behavior, re-pin the 8112 demo
stack (the Nov-12 video records on it), fill the VERIFIED slot. E9 and
the founder's REAL-CONSUMER appendix deliberately NOT chased (E9 moves
to the on-camera staging on Nov 12; the appendix runs the moment
v0.1.2 lands on his 8111).

**Implementation (`709a340`).** `chat.rs`: `PROVIDER_FIELD_DROPS`
explicit per-kind allowlist (`[("gemini", "store")]`, budget ≤ 3/kind
forever) + `apply_provider_field_drops` — negation-only (literal
`false` removed; truthy `store` NEVER dropped, its upstream 400
propagates as the honest signal); applied after key-selection decrypt,
before the stream_options injection. Teaching comments carry the
doctrine: a compat affordance, not format conversion; no generic
unknown-field stripping. Red-first dual-DB in `m55_gemini.rs`: the mock
now mimics Google's store-field 400 byte-for-byte (array-wrapped
INVALID_ARGUMENT, captured live); three permanent tests — (a)
store:false → gemini pool → 200 + metering row intact, (b) store:true →
400 propagates + metered at zero tokens, (c) PERMANENT non-interference:
openai-labeled key (same compat URL — the LABEL drives the drop)
forwards letter-for-letter, asserted byte-exactly from the mock's
captured hit. Red observed on (a) pre-impl; 7/7 green after; fmt/clippy
clean; full workspace suite green (SQLite + Postgres, panic-not-skip).

**SPEC D37 entry** added in the same commit; **deploy/README** gains
the "Field drops (D37)" paragraph (what/why, negation-only, honest-400,
letter-for-letter for other labels) and the **VERIFIED slot**:
`gemini-2.5-flash`, live 2026-10-27 (`be0a16d`).

**Release v0.1.2 (`328dd89`, tag `v0.1.2`, run 40464087947
success).** Bump in workspace `Cargo.toml`/`Cargo.lock` (5 crates)/
`apps/dashboard/package.json`/README status/landing eyebrow. CI on
main: green. Multi-arch GHCR: `0.1.2` + `latest`
(digest `sha256:58f39f21…`, matches the smoke-tested image).

**Smoke on the RELEASED image** (`/tmp/smoke/`, compose-free, 8115 +
mock on a private network, throwaway volume): healthz 200 ·
create-admin · login · public-API provisioning (gemini-labeled +
openai-labeled keys against a Google-faithful store-rejecting mock) ·
A) gemini store:false → **200**, mock saw the field ABSENT (the drop
happened) · B) gemini store:true → **400** propagated, mock saw `true`
· C) openai store:false → **400**, mock saw `false` letter-for-letter.
All assertions green; stack torn down.

**Demo re-pin (8112).** `tributary-demo` recreated on `0.1.2`, SAME
volume + master key — stories intact (classifier + D32 flags), usage
parity intact (281 / 15 days / 460,492 tokens), dual-homing restored
(demo-net 172.28.0.3), slice-2 UI in the served bundle.

**PENDING DIRECTOR QUESTION (founder, 2026-10-27): LIVE demo, no video.**
The hackathon demo will be performed LIVE on Demo Day (Nov 14), not a
recorded video shown that day. REAL-CONSUMER appendix items 1–3 are DONE
with evidence (usage rows, key row, chat panel); item 4 (save the
recording) is skipped by this decision. Needs director re-scope:
(a) **E9's new home** — was parked at "the Nov-12 video recording";
candidates: a pre-event rehearsal, or ON-STAGE (phone on mobile data +
ts.net + same member key = the strongest live version);
(b) **stale commitments** — SPEC §14 M5.5 residue ("video records
~2026-11-12, README link same day") and D36 ("demo video doubles as
Demo Day material") assumed a recording;
(c) **script doc role** — `docs/demo-video-script.md` becomes the LIVE
script; a live performance needs a rehearsal slot, per-scene plan B
(venue Wi-Fi vs tailnet; phone hotspot as fallback network AND the E9
prop), and demo-stack resilience on the day (8112 stack already
re-pinned to 0.1.2 and stable).

**Fast jump — D37 + release touched:** `crates/gateway/src/chat.rs`
(drop fn + allowlist const) · `crates/gateway/tests/m55_gemini.rs`
(store-rejecting mock + 3 permanent tests) · `SPEC.md` (D37 row) ·
`deploy/README.md` (D37 paragraph, VERIFIED slot) · version bump set ·
commits `709a340`, `be0a16d`, `328dd89` + tag `v0.1.2` · GHCR
`0.1.2`/`latest` · demo stack re-pinned in place.


### 2026-10-27 — CHORE: v0.1.1 image release + demo re-pin (M5.5, director order)

**Scope.** Director image chore (blocking the ~Nov-12 video): the slice-2
UI existed only in `main`, not in any released image. Bump/tag → smoke →
re-pin the 8112 demo stack → PLAN entry; founder then re-pulls 8111.

**Release.** Version bumped 0.1.0→0.1.1 in `Cargo.toml` (workspace) +
`apps/dashboard/package.json` + README status line + landing eyebrow
(Pages redeployed automatically, green). Director's SPEC housekeeping
(M6 checkbox wording: adoption focus, paid tier void per D35) swept
into the release commit `65ce698`. Tag `v0.1.1` pushed → release
workflow run 40444812015 **success** (~46 min, multi-arch amd64+arm64 →
GHCR tags `0.1.1` + `latest` — the semver pattern drops the `v`, M5
convention). CI on `main` at `65ce698`: **green** (Rust dual-DB incl.
m55_gemini, cargo-deny, dashboard, SDK contract incl. the new
Gemini-compat legs). Landing Pages run green. Zero migration changes
v0.1.0→v0.1.1 — volumes carry over by construction.

**Smoke (8113, compose-free, throwaway volume):** healthz 200 ·
create-admin ok · login ok · provider-select UI ("Gemini (AI Studio
key)") present in the served static bundle. Removed after.

**Demo re-pin (8112):** `tributary-demo` recreated on `0.1.1` with the
SAME volume + SAME master key (recovered from the old container's env)
— all staged state survived: healthz 200, avery login ok, review queue
= the two stories (classifier + D32), usage parity intact (281 rows /
15 days / 460,492 tokens), dual-homing restored on demo-net
(172.28.0.3), slice-2 UI found in the bundle. `/tmp/repin_demo_v011.sh`
(throwaway, not committed).

**REAL-CONSUMER finding (founder dogfood, DSH → pool → real Gemini,
2026-10-27 ~10:40):** DSH's first turn 400s; DB evidence shows the pool
behaved perfectly — a burst of 7 `security.quota_denied` audits while
the 10-token cap lived (denied BEFORE upstream, no Google cost), then
after cap removal three requests ADMITTED, ROUTED, and METERED with
`status=400, 0 tokens`. Diagnosis via a throwaway capture proxy
(/tmp/dsh_capture_proxy.py → :8114): **Google's compat layer rejects
`"store": false` — a legitimate OpenAI param — with 400 "Unknown name
'store': Cannot find field"** instead of ignoring it ("OpenAI-compatible"
≠ OpenAI-complete). Plain messages, a simple tool schema, and streaming
all pass through the pool (three green bisect curls). Tributary needs
no change (router, not converter — the posture held); **auto-bisect
verdict (founder-run, 2026-10-27): "200 OK after dropping: ['store']" —
`store` is the ONLY offender; DSH's full agent payload incl. tools,
streaming, and `max_completion_tokens` passes otherwise.** Fix is
DSH-side field suppression (or a store-strip shim IF the director rules
one in — it brushes the no-converter doctrine); Demo Day pairings that
work today: official OpenAI SDK clients → pool → Gemini (J-D-proven)
and DSH → pool → OpenAI. **DSH feedback note CLOSED (director,
2026-10-27):** D37's negation-only `store:false` drop resolves the
Gemini path Tributary-side — DSH → pool → Gemini now works with zero
DSH changes. The two external feedback items handed to DSH, recorded
for the record: (a) `store` should be client-configurable, not sent
unconditionally (it is the sole offender against Google's compat
endpoint — "200 OK after dropping: ['store']" in the 39KB bisect);
(b) thought-tag rendering request (dogfood UX). Nothing further
pending on the Tributary side.

**FOUNDER NEXT ACTIONS (image chore):**
1. `docker compose pull && docker compose up -d` on your 8111 instance
   (volume + master key carry over; zero migrations). E1–E8 unchanged;
   the E3 Gemini dropdown + provider column now render (verify E3's
   label check).
2. Run `/tmp/replay_bisect.py 'sk-pool-…'` → send the "200 OK after
   dropping: […]" line for the record.
3. E9 + the harness dogfood against 8111 on the NEW image (pull first);
   record the dogfood session — Demo-Day footage.

**Fast jump — chore touched:** `Cargo.toml`/`Cargo.lock` ·
`apps/dashboard/package.json` · `README.md` (version) ·
`landing/index.html` (eyebrow) · `SPEC.md` (director M6/D35 sweep) ·
`PLAN.md` (this entry) · commit `65ce698` + tag `v0.1.1` · GHCR
`ghcr.io/phat1911/tributary:0.1.1` / `:latest` · demo stack re-pinned
in place (no repo files).


### 2026-10-27 — M5.5 SLICE 2 (FINAL): Gemini provider support — CLOSES M5.5

**Scope.** Director kickoff (GO + 4 additions: rate-limit honesty,
allowlist string-match verification, REAL-CONSUMER appendix, FOUNDER
NEXT ACTIONS block). D36's honest Google-tech requirement: a real
Gemini key as a first-class pool provider via the OpenAI-COMPATIBLE
endpoint (`generativelanguage.googleapis.com/v1beta/openai/`), merged +
verified + demoable by ~2026-11-10 (video ~Nov 12, Demo Day Nov 14).
Journeys define done (workflow step 12): J-A provision, J-B serve, J-C
govern, J-D contract (CI, mock upstream, no real key), J-E founder
real-key manual script.

**The headline finding (confirmed director suspicion (a)):** NO
gateway-code change was needed. Migration 0004 already gave
`provider_keys` a `provider` label and an API-settable `base_url`; the
gateway already routes `{base_url}/chat/completions` with
`Authorization: Bearer` (chat.rs:314) — exactly the compat endpoint's
auth shape. Provider-agnosticism was PROVEN, not assumed: the J-B
journey pins Bearer-auth + no-query-string on every upstream hit, metering
row + IP fingerprint parity, and identical quota arithmetic (same 11/7
token counts as the OpenAI mock). Allowlist matching verified as PLAIN
string equality (chat.rs:76 — no gpt-* shape assumptions; addition #2
satisfied, and the gemini allowlist test proves it end-to-end). The
teaching pin for Bearer-vs-`?key=` lives in the test mock itself: any
request with a query string is 401'd, so a future regression to
query-param auth turns the whole suite red.

**J-A green first (director's order), then breadth.** All four journey
tests green dual-DB (SQLite tempfile + Postgres 16 on :5433, throwaway
`tributary-pg-m55`): `j_a` provisioning (encrypted at rest, masked
everywhere, provider label round-trips, compat base_url stored
verbatim), `j_b` serving (non-stream + stream legs — injected usage
chunk stripped downstream, both usage rows on the gemini provider key
with model pass-through, IP fingerprint row), `j_c_quota` (day-cap 429
BEFORE upstream + exactly one `security.quota_denied` audit row), `j_c_d32`
(two-/24 sharing flag fires alert-only on gemini-routed traffic,
deduped to exactly one). J-D extended `contract_openai_sdk.py`: the
two SDK legs are parameterized by model, and two new legs run the
official Python + JS OpenAI SDKs against a mock Gemini-compat upstream
(in-process `GeminiCompatMock`, same Bearer/query-string pins) — 4/4
legs green locally; CI's `sdk-contract` job runs the same script, no
workflow change.

**UI (minimal, not a redesign).** Add-provider-key dialog gains a
provider select (OpenAI / Gemini (AI Studio key) / Custom
(OpenAI-compatible)) that prefills the base URL and key placeholder,
sends `provider` with the create call; the key list gains a Provider
column. tsc + eslint + next build clean.

**Docs + landing.** README: provider-keys paragraph (works with OpenAI
and Gemini keys, any OpenAI-compatible endpoint; NOT a format
converter; free-tier rate-limit honesty). deploy/README: full
"Provider keys — OpenAI and Gemini" section — provider table, honest
boundaries, the model-ID enumeration curl (Bearer, never `?key=`),
plain-string allowlist note, a **VERIFIED-on-this-deployment slot** the
founder fills at J-E (no blind hardcoding — director confirmation (b)).
.env.example: TRIBUTARY_MODELS gemini example. Landing hero lede:
"OpenAI and Gemini keys both work, along with any OpenAI-compatible
endpoint" — posture grep clean (sole match remains the rule comment
itself).

**J-E (founder real-key script).** `docs/founder-journey-m55-slice2.md`:
E1 model-ID enumeration curl (record the id — fills deploy/README's
VERIFIED slot) → E2 pool with gemini allowlist → E3 add Gemini key
through the NEW UI field → E4 member curl → E5 real answer → E6 usage
row → E7-E9 quota 429 + D32 leg. Rate-limit honesty box up top (must
not meet 429s first on stage Nov 14). REAL-CONSUMER appendix: repoint
any OpenAI-compatible harness at `http://localhost:8111/v1` with a
member key, record the session — Demo-Day footage (after the tick;
J-E itself stays curl).

**Demo stack re-stage + parity re-seed (slice-1 open item).** Fresh
stage per the video script's pre-stage, collision-proof: `tributary-demo`
@ **8112**, volume `tributary-demo-data`, dual-homed on recreated
`demo-net` (172.28.0.0/16, gateway at 172.28.0.3), `demo-upstream`
mock, `seed_post_demo.py --base http://localhost:8112` green end-to-end
(quota 429 / D32 / classifier / rotation stories), shadow-leg
classifier_flag dismissed via the public resolve API (queue = the two
stories). Usage-history parity re-applied through the sanctioned
exception — this time WITHOUT host sudo: a throwaway helper container
(never committed, chore precedent) edited the stopped volume in place,
backing up the db+wal+shm trio beside it and chown-ing everything back
to 999:999 (both 2026-10-25 lessons honored). Result: 281 rows / 15
days / 460K tokens — pool pages show lived-in numbers (verified via
the public usage/summary API). Master key lives in the container env
(`docker inspect tributary-demo` recovers it if the container must be
recreated against the same volume; fresh re-stage = fresh key + fresh
volume per the video script). Stack LEFT RUNNING (unless-stopped) for
the ~Nov-12 record; the founder's own `tributary` @8111 untouched.

**Video script updates.** Pre-stage re-pointed to the collision-proof
names (tributary-demo @8112, seed `--base`, master-key recovery note) —
the script still taught the pre-incident layout, which would have
collided on this laptop. Scene 1 keeps 8111 (his own quickstart
container IS the scene); browser scenes 2–8 now say 8112. New
"Demo Day addendum — the Gemini scene": G1 enumeration curl → G2
add-key UI → G3 member curl + usage row → G4 harness dogfood on his
own instance (keep a 429 on camera if one comes — honesty is the demo).

**Step-10 (deps):** none. No Cargo/pnpm/Actions changes (the contract
job runs the same script; `cargo test --workspace` picks up the new
test binary). `scripts/__pycache__/` added to .gitignore.

**Tests/verification.** Workspace `cargo test` green dual-DB (incl.
m55_gemini 4/4); `cargo fmt` clean; `clippy --workspace --all-targets
-D warnings` + geoip variant clean; dashboard tsc/eslint/build clean;
contract 4/4 legs green locally (CI re-runs); landing posture grep
clean. No AUDIT.md entry — no new finding (no gateway-path change, no
new deps, no secret-handling change; the `?key=` pin is a test, not a
fix).

**FOUNDER NEXT ACTIONS (chased at the Nov-7 director checkpoint):**
1. **Obtain a Google AI Studio key** — <https://aistudio.google.com/apikey>
   (free) — and finish the deploy-journey redo if not yet done (your
   own instance on 8111 is the J-E target).
2. **Run J-E** (`docs/founder-journey-m55-slice2.md`, 10–15 min) with
   the real key; send the filled report; fill deploy/README's VERIFIED
   slot with the E1 model id and commit it.
3. **After the tick:** repoint your AI harness at the pool
   (`http://localhost:8111/v1` + a member key) and **RECORD the
   dogfood session** — that footage is a demo-video scene (Demo Day,
   Nov 14). Then the full video records ~Nov 12 per
   `docs/demo-video-script.md` (demo stack already live on 8112), and
   the README link lands same day (M5.5's last residue).

**Fast jump — slice 2 touched:** `crates/gateway/tests/m55_gemini.rs`
(new) · `scripts/contract_openai_sdk.py` ·
`apps/dashboard/app/org/pools/page.tsx` · `README.md` ·
`deploy/README.md` · `deploy/.env.example` · `landing/index.html` ·
`docs/founder-journey-m55-slice2.md` (new) · `docs/demo-video-script.md`
· `SPEC.md` (§14 M5.5 tick) · `PLAN.md` (this entry) · `.gitignore` ·
commits d258b1f / 0d0c712 / 9984f46 / 5367101 (+ this close-out)


### 2026-10-26 — M5.5 SLICE 1: landing page + Tailscale rung + demo-video script

**Scope.** Director kickoff (Gemini EXCLUDED — separate slice per D36
timeline): (1) static landing page, plain HTML+CSS committed at
`landing/`, served by GitHub Pages at the free github.io URL (no
custom domain, no new service, zero recurring cost), D35 "everything
free" posture (no pricing/tiers/managed/support/waitlist wording), the
2-minute compose quickstart, AUDIT/come-break-it + repo/docs CTAs, one
V2 line, public screenshots generated by the in-repo rig (staged demo
data, masked keys only, no private-vault references); (2) deploy
ladder rung 3 (Tailscale) in `deploy/README.md` — localhost(1) →
LAN(2) → tailnet(3) → public VPS(4); (3) `docs/demo-video-script.md`
(scene-by-scene, 2½ min, exact pre-staged UI states, non-native-readable
narration) + `docs/founder-journey-m55-slice1.md` (step-12 manual
journey: every landing CTA + Tailscale rung headings). Two GO additions:
bidirectional README→landing link; og/twitter share-preview tags
(og:image = staged S1 shot at the absolute github.io URL). No SPEC
change, no §14 tick (M5.5 checkbox stays open for the Gemini slice).

**Staging facts.** The chore-time stack was gone (containers + volumes
removed) — full re-stage from `ghcr.io/phat1911/tributary:latest`,
`scripts/seed_post_demo.py` green end-to-end. **New lesson (the D32
story collapses otherwise):** `demo-net` must exist with
`--subnet 172.28.0.0/16`, and the gateway must be DUAL-HOMED — default
bridge (published 8111, traffic sources from 172.17.0.1) plus a demo-net
interface at 172.28.0.3; a demo-net-only container SNATs published-port
traffic to 172.28.0.1, putting BOTH legs in one /24 (no flag — first
attempt failed exactly there). Shadow-leg `classifier_flag` dismissed
via the public resolve API (queue = the two stories, chore precedent);
270 usage-history rows added through the sanctioned exception using the
two logged lessons (copy db+wal+shm together; chown 999 after
copy-back) — offline script, intentionally NOT committed (chore
precedent).

**Files.** `landing/{index.html,style.css,assets/}` (4 PNGs @2x from
the rig + favicon.svg) · new `.github/workflows/pages.yml` ·
`deploy/README.md` (sharing-ladder section, rungs 1–4) · new
`docs/demo-video-script.md` · new `docs/founder-journey-m55-slice1.md`
· `README.md` (one landing line under the tagline) · rig extension:
`apps/dashboard/e2e/post_shots.spec.ts` (+S0 org home, +S3 pool
workbench — navigation by link-click, never hardcoded ids) +
`scripts/post_shots.py` (docstring) · `PLAN.md` (this entry).

**Step-10 justification (new Actions usage).** The Pages workflow uses
only GitHub FIRST-PARTY actions, pinned to current stable majors:
`actions/checkout@v5` (same major as ci.yml/release.yml),
`actions/configure-pages@v5`, `actions/upload-pages-artifact@v3`,
`actions/deploy-pages@v4`. No third-party code, no runtime dependency,
no Cargo/pnpm changes (cargo-deny untouched). Cost: $0 (Pages free
tier, public repo). Ops note: repo Settings → Pages must have source
"GitHub Actions" (one-time founder UI flip; flagged in the journey
script's pre-flight).

**Journey findings, fixed live:** #1 (2026-10-26, founder at rung 3
step 3 on a WSL host): `ufw: command not found` — the step assumed a
firewall tool exists. Step 3 now leads with `sudo ufw status` and the
"command not found / inactive → skip (never install one just for
this)" outcome. #2 (2026-10-26, founder at rung 3 step 6 on WSL):
`ERR_CONNECTION_TIMED_OUT` from the Windows browser — Tailscale lived
only inside WSL, so Windows had no route to the 100.x address. Rung 3
step 6 now carries a WSL note (install the Windows app on the same
account; two nodes for one laptop is normal; plus the in-WSL healthz
sanity check). Host-side verified good during diagnosis: HTTP 200
over the tailnet IP, 0.0.0.0:8111 binding. #3 (2026-10-26, founder
at rung 3 step 6, WSL + Docker Desktop): from the Windows browser the
WSL node's own tailnet address hangs while the WINDOWS node's address
serves (Docker Desktop republishes the port on Windows); through that
door every member arrives as the same proxy address, so IP-derived
controls cannot distinguish members. WSL note extended (healthz
decides which address; Linux-host/VPS is the honest topology for real
member groups). Founder login confusion resolved inline: the staged
demo stack answers only to its seeded throwaways (avery@labs.example /
AveryLaunch-Demo2026, host@tributary.example / HostLaunch-Demo2026),
not to his stranger-run volume's accounts. Root cause of the confusion
(finding #3b): the laptop runs TWO docker engines — native dockerd in
WSL (the staged demo, localhost:8111) and Docker Desktop on Windows
(his stranger-run deployment, which is what the Windows tailnet
address 100.64.11.1:8111 actually serves). Verified: identical
credentials 200 at localhost, 401 at the tailnet door. His own
deployment over the tailnet doubles as the honest Part-C journey
proof. The bootstrap-once `create-admin` refusal he hit is by design
(first admin only; further users via the admin API). **Post-journey
incident (2026-10-26 ~16:00):** resetting his throwaway, the founder
ran the PowerShell-syntax commands inside WSL bash and `docker rm -f
tributary` removed the tailnet-door instance AND collided with the
staged demo's container name on the now-single effective engine
(laptop topology: Docker Desktop WSL integration over a native
dockerd; socket ownership flipped at 15:18 local). Recovery: demo
re-staged collision-proof as `tributary-demo` on host port **8112**
(`localhost:8112`, seed + shadow-flag dismissal re-run, stories
green); usage-history parity NOT re-applied after the wipe (the
sanctioned-exception script is throwaway; re-run before the Nov-12
video if the pool page should show lived-in numbers — IDs in the
/tmp script need refreshing first). His own fresh instance takes the
name `tributary` / port 8111 (the tailnet door) — no further name or
port collisions possible. Lesson recorded: laptop runs multiple
docker engines; container names are per-engine but published ports
are per-machine. **Finding #4 (2026-10-26, founder login loop at
rung 3 step 6):** the session cookie is `HttpOnly; Secure;
SameSite=Lax` (correct hardening), and browsers refuse Secure cookies
on plain http:// except localhost — so DASHBOARD login over
`http://100.x.y.z:8111` silently loops back to /login. API-key
traffic (`/v1/*`) is unaffected (no cookie involved). Rung 3 step 6
rewritten: browse from localhost, or `sudo tailscale serve --bg
http://localhost:8111` for automatic tailnet TLS
(`https://<machine>.<tailnet>.ts.net`) — the honest browser path
over the tailnet. His instance verified healthy through the loop
(door healthz 200; dummy login clean 401) — client-side cookie
storage was the whole story. **Finding #5 (2026-10-26, tailscale serve
on WSL):** `tailscale serve --bg` configured cleanly and the ts.net
URL answers 200 from inside WSL — but the Windows peer cannot reach
the WSL node's tailnet IP at all (same blocked leg as finding #3;
Tailscale-in-WSL + Tailscale-on-Windows simultaneously is a
known-messy, docs-warned combo). Practical close-out: founder logs in
at localhost (Secure-cookie exempt) — Part C satisfied by the instance
serving over the tailnet + login from the host. Recommended clean
topology for this laptop, recorded for the video re-stage: ONE
Tailscale, Windows only (remove the WSL one + its node from the admin
console), then `tailscale serve` on Windows against the WSL-forwarded
localhost:8111. **Teardown (2026-10-26 ~16:40):** founder chose a
clean-machine redo of the deploy journey; all session resources
removed (containers tributary/tributary-demo/demo-upstream, volumes
tributary-data/tributary-demo-data/tributary_tributary-data, network
demo-net, /tmp staging files). Stack-down note: the ~Nov-12 video
re-stage starts fresh per docs/demo-video-script.md pre-stage. The
landing A-part of the journey needs no deploy — any browser. **Summit (same evening, ~19:05):**
root cause of the whole afternoon = TWO docker daemons fighting over
one socket (Docker Desktop + native dockerd both bound at different
moments); fixed by quitting + disabling Docker Desktop, restarting
docker.socket, re-clearing morning remnants on the native engine,
then one clean compose up + create-admin + login 200. Founder
logged in over the tailnet at
https://laptop-ltr9teil.tail042447.ts.net/host/ as host admin
(node renamed; `tailscale serve` on Windows — exactly the topology
recommended in finding #5). Journey B + C: passed by fire
(divergences = findings #1–#5, all fixed in-guide). Slice closes on
the A1–A12 landing report. **Finding #6 (2026-10-26 ~20:25, founder
redo journey):** rung 3's WSL note still taught the findings-#2/#3
workaround topology (Tailscale inside WSL + Windows app beside it,
"two nodes normal") instead of the summit path that actually worked
(Tailscale on Windows only, `tailscale serve` from PowerShell, WSL
tailscale removed). Note rewritten to lead with the clean path +
removal instructions; the two-node combo is now explicitly called
out as the trap (peer→WSL-node hangs), aligned with the "one
machine, one of each" topology rules. **Session pause (2026-10-26
20:36):** founder is mid-redo of the deploy journey on a
stranger-state machine (verified: no containers/volumes/networks/
images, `~/Tributary` gone incl. root-owned husk, port free, one
engine, one Tailscale). One prep command outstanding on his side:
`sudo apt install docker-compose-v2` (Ubuntu-native Docker ships
without the compose plugin — prerequisite line now names it). Redo
resumes from deploy/README.md "What you need"; landing A-clicks and
Parts B/C remain PASSed from the first pass — the redo is confidence
repetition, not a gate. **Finding #7 (2026-10-26 20:40, founder UX review):**
notes must precede the step they protect, not trail the rung — a
WSL stranger installed Tailscale inside WSL at rung-3 step 1 and met
the WSL note only after. Fix: a "WSL host? Stop" callout now sits
between the rung-3 intro and step 1, pointing at the Windows path;
the full note stays at the end (serve instructions read best after
the steps). Same ordering principle applied going forward: warnings
live at the decision point. **Slice 1 CLOSED (2026-10-26 19:31):**
founder reports the A click-through done (no FAILs raised); closing
self-check green — og:image 200, all landing hrefs point at real
files, `#quickstart` matches README `## Quickstart`,
`#sharing-ladder` matches the ladder heading. Journey verdict: A
PASS, B PASS (earned by five findings, all fixed), C done (tailnet
HTTPS host-admin login). M5.5 §14 tick stays reserved for the
Gemini slice.

**Tests/verification.** Screenshot rig 1/1 passed (4 scenes × 2 scales
× viewport/full = 16 real shots; all four @2x visually verified —
masked keys only, both story flags + /24 detail in frame, statuses
active/suspended/rotated visible); posture grep over
`landing/{index.html,style.css}` clean (sole matches: the
posture-rule comment itself and "feeds"); `/healthz` truth pinned in
the video script (HTTP 200, empty body — no invented JSON); Pages
workflow triggers on `landing/**` pushes to main + workflow_dispatch.
Founder journey (A1–A12, B1–B5, optional C) shipped — PASS pending
his run. Demo stack LEFT RUNNING (tributary dual-homed + demo-upstream,
unless-stopped) for the ~Nov-12 video record; re-stage commands live
in the video script's pre-stage section.

**Fast jump — slice 1 touched:** `landing/**` ·
`.github/workflows/pages.yml` · `deploy/README.md` ·
`docs/{demo-video-script.md,founder-journey-m55-slice1.md}` ·
`README.md` · `apps/dashboard/e2e/post_shots.spec.ts` ·
`scripts/post_shots.py` · `PLAN.md`


### 2026-10-25 — CHORE: launch-post assets — staged stack + scripted screenshots (M5.5 slice 1)

**Scope.** Director mini-kickoff (chore-grade, pre-M5.5, no milestone
tick, M5 untouched): stage a REAL running stack for the founder's public
launch post and script its screenshots via the J6 rig. Deliverables: (A)
a pull-path container left up with the fictional "Example Labs" org
seeded through the public API only (workflow step 12 — host bootstrap →
org → pool → members → keys → quota rules; metering history via the one
sanctioned exception, gateway owning the sole write path), staged stories
(a D32 two-/24 flag, a live classifier auto-block, a real 429 quota
denial, a rotation, D33 approval pairs), and a VISIT.md; (B) S1 review
queue + S2 audit log PNGs (dark-native, 1440px, 2× + 1× real shots, no
image editing) via a reusable in-repo rig.

**Staging facts.** The founder's stranger-run container was preserved
(stopped, renamed `tributary-stranger-run`, own volume) and a fresh
`tributary` container run from `ghcr.io/phat1911/tributary:latest`
(compose plugin still absent on this box — README's compose-free
`docker run` equivalent, decision 1). The host firewall blocks
container→host-gateway traffic here, so the mock (jev dialect + OpenAI
upstream roles, one port) runs as the `demo-upstream` container on a
second Docker network `demo-net` — which also gives the D32 story its
two GENUINE /24s: published-port traffic sources from 172.17.0.1, a
helper container on demo-net from 172.28.0.4 (decision 2). Classifier
configure + go-live each rode the D33 pending-action approvals
(avery requests, blake approves — two pairs in the audit log) before the
live off-purpose catch (decision 3). No header spoofing anywhere; every
detection row came from real served traffic.

**Files.** `scripts/mock_jev.py` (optional bind-host arg, default
unchanged — containers need 0.0.0.0) · new `scripts/seed_post_demo.py`
(stdlib; public-API provisioning + traffic stories; raw keys in memory
only, masked prefixes in all output; idempotent-fresh, demo throwaway
creds documented as demo-only) · new `scripts/post_shots.py` (J6-style
runner: npx playwright@1.56.1, shared target/pw-browsers cache) · new
`apps/dashboard/e2e/post_shots.spec.ts` (1440×900, deviceScaleFactor 2
and 1, clean context, dark palette — the product's only palette; waits
on real UI text, writes viewport + full-page variants) · `PLAN.md` (this
entry). Assets themselves live OUTSIDE the repo by design:
`~/my_project/Tributary-private/post-assets/` (8 PNGs + VISIT.md with
URL, credentials, page→story map, mock-vs-real precision lines).

**Tests/verification.** Seed script's own assertions all green:
provider-key probe ok, 429 observed pre-upstream + `security.quota_denied`
audited, exactly-one D32 flag, shadow counter ≥ 1, auto-block LIVE +
suspension 403 with recovery hint, rotation 201, both story flags open,
all five audit action kinds present. Screenshot spec 1/1 passed; both
shots visually verified (both flags in frame, /24 detail line visible,
masked keys only). Metering seed: 338 history rows inserted through a
stopped-container copy (WAL replayed first — 11 real rows recovered;
ownership restored to the container uid after docker cp).

**No new dependencies** (workflow step 10 n/a — the rig reuses the J6
playwright invocation and the existing browser cache; `python:3.13-alpine`
+ `node:20-alpine` are throwaway traffic-helper containers, not repo
deps).

**Notes.** Two staging lessons recorded for the M5.5 video re-stage: (1)
`docker cp` restores host ownership — chown back to the container uid or
every write 500s "readonly database"; (2) stopped containers may leave
today's data in the WAL — copy db+wal+shm together and let SQLite replay
before editing. The queue shows the live catch as two rows (score
evidence `classifier_flag` + `classifier_auto_block`); the shadow-leg
flag was dismissed to keep the queue at exactly the two stories. Stack
intentionally LEFT RUNNING (tributary + demo-upstream, unless-stopped).
Disclosure: the dashboard ships dark-only (by design, no toggle) — every
shot is dark because no light mode exists.


### 2026-10-22 — CHORE: member keys table — surface expiry + cap (pre-M5)

**Scope.** Director mini-kickoff (chore-grade, pre-M5): M4 already gave
pool keys `expires_at` and per-key token quotas, but the member "My pool
keys" table showed only Pool / Key / Status / Issued — members could not
see their own limits. Pure SURFACING: no new enforcement, schema, cron, or
second quota concept. Four design rulings received with the GO: cap
resolution = min-headroom across key/user/pool rules (the constraint that
actually blocks, anything else is a lie by omission); `used` = tokens in
the rule's current window, mirroring `quota.rs` enforcement (display never
diverges from what the gateway counts); the window is a visible muted
suffix (`12.4k / 100k · day`), not a tooltip (undiscoverable on mobile);
commit stages only explicitly-changed paths.

**Files.** `crates/control/src/db.rs` (`OwnPoolKey` + `expires_at` +
`cap: Option<OwnKeyCap>`; `OwnKeyCap {limit_tokens, period, used_tokens}`;
`tokens_used_since` — the twin of the gateway engine's `usage_tokens`
incl. the CAST-to-BIGINT Any-driver rule; pure `effective_cap` resolver;
`attach_effective_caps` orchestrator with a per-subject window-usage
cache; resolver unit tests); `crates/control/src/me.rs` (`GET /me/keys`
enriches rows); `crates/control/tests/self_service.rs`
(`member_key_list_surfaces_expiry_and_effective_cap`); `apps/dashboard/lib/api.ts`
(`OwnKeyCap`, extended `OwnPoolKey`); `apps/dashboard/lib/format.ts`
(`formatTokensCompact` — drops a trailing ".0" so the cell reads
`12.4k / 100k`; `formatTokens` itself untouched, other surfaces keep their
output); `apps/dashboard/app/me/page.tsx` (Expires + Cap columns;
`useWallClock` — the client clock as a `useSyncExternalStore` external
store with a cached snapshot: React-19 lint bans both `Date.now()` in
render (purity) and setState-in-effect, and the 0-valued server snapshot
keeps hydration mismatch-free); new `MEMBER-KEYS-FOUNDER-TEST.md`.

**Tests.** Journey (workflow step 12, public API only — org, pools,
members, keys with expiry bodies, quota rules all provisioned through the
API; only metering rows are seeded, the gateway owning their sole write
path): member A sees three keys — expiring-soon key with a key-level day
cap (`100k` limit, exactly `12.4k` used: a 50k row from before today's
window is excluded), an already-expired key (expires_at carried, status
still `active` — display-level only), a never-expiring key whose minute
request-RATE rule correctly surfaces NO cap ("Unlimited"); member B's
binding cap is their user-level day rule (50k/2k) beating the pool-level
month rule — the cross-subject min-headroom leg. Raw key material and
cross-member leakage asserted absent. Resolver unit tests: smallest
headroom wins across subjects, rate-only rules ignored, unknown period
canonicalizes to `day` like the engine, exhausted (used > limit) rules
still resolve. Gates: `cargo fmt --all -- --check` ✓, `clippy --workspace
--all-targets -D warnings` ✓, `cargo test --workspace` **132/132 ✓ dual-DB**
(SQLite + Postgres `trib_test_ci` :5433; self_service 4→5). Environment
notes, not code: one Windows `link.exe` LNK1000 flake over the UNC target
plus a stale running `tributary-gateway.exe serve` locking the binary —
the founder's server was left running, so the verified run used an
isolated Windows-local `CARGO_TARGET_DIR`; one transient Postgres connect
refusal under the parallel connect storm (harness anti-skip panic fired
as designed) — clean on rerun. Dashboard: `eslint` + `tsc --noEmit` +
`next build` ✓ (11 routes).

**No new dependencies** (workflow step 10 n/a — `formatTokensCompact` and
`useWallClock` are hand-rolled; no date library, per the M3 ruling).

**Notes.** `quota_rules.limit_cost` stays stored-but-unenforced — already
recorded as the D23 deferral (PLAN M1 notes + SPEC §5/D23 + the bind-site
comment in `api.rs`), so no new AUDIT line. The "expired" chip is
display-level by design: the DB has no expired lifecycle state and the
gateway enforces expiry at auth time. Revoked/rotated keys show "—" for
Cap (nothing enforceable); suspended keys keep theirs (restorable). No
milestone ticked — M5 owns the tracker. **Post-commit fix `e0fda1b`:** the
first founder run crashed (`RangeError: Invalid time value`) because a
PRE-chore `serve` binary was still running — it sends no `expires_at`, so
the field arrived as `undefined`, not `null`, and fell past the strict
guards; both cells now treat absent as Never/Unlimited (documented on the
interface — version skew must degrade, never crash). Same gates green
after the fix; restart the backend on the new commit to see live data.

### 2026-10-21 — D33 admin four-eyes (approvals) moved into M4

Director instruction (founder overruled the M6 deferral; SPEC already
amended by the director — the dirty SPEC.md is committed with this
change, same-commit amendment per workflow step 3).

**Scope.** Minimal two-step approval machinery for the exact D33
sensitive set: demote another admin; alter another admin's key (expiry,
revoke); org-wide policy (classifier purpose/auto-block configure,
remove, go-live); pool disable. Request by admin A → `pending_actions`
row (executes nothing) → a SECOND, DISTINCT admin (or the host) approves
→ executes; reject/withdraw discards. Audit rows for
requested/approved/executed/rejected/self-approve-denied. Guards:
requester can never self-approve; the last remaining admin cannot be
demoted (checked at request AND execution); single-admin orgs auto-pass
with a logged `"solo-admin auto-pass"` marker; containment exemption —
a key with an OPEN system alert (classifier, D32) may be acted on by
any single admin, the alert id linked in the audit row; system
suspensions (classifier auto-block) never create pending actions.

**Files.** `migrations/0011_pending_actions.sql` (new table);
`crates/control/src/approvals.rs` (kinds, gate, execution dispatcher,
sealed classifier payload); `crates/control/src/db.rs` (pending-action
queries, org_admin_count, demote, latest open flag);
`crates/control/src/api.rs` (gate helpers + hooks on expiry/revoke/
classifier PUT/DELETE/go-live/pool disable + list/approve/reject/demote
endpoints); `crates/gateway/tests/m4_journeys.rs` (j8); dashboard review
queue "Approvals" tab + `PendingAction` type.

**Tests.** j8 dual-DB journey through the public API: A expires B's key
→ 202 pending, key untouched → A self-approve 403 (audited) → B approves
→ executes → policy configure + go-live also defer and approve → live
classifier auto-block suspends B's key instantly with NO pending action
→ open alert lets A revoke solo → solo-admin org executes directly with
the marker. Approvals unit tests (kind round-trip, sealed payload
rebuild). Suite: 117/117 dual-DB, clippy clean both legs, dashboard
lint+tsc clean.

**No new dependencies** (workflow step 10 n/a).

Template:

```
### M<n> — <name> (date)
- changed: <paths>
- tests: <what ran, result>
- evidence: <SPEC "done when" check>
- limitations/notes: <known gaps>
```

### M3 — dashboards + audit log (2026-10-17)
- **changed:** `migrations/0006_audit_log_login_throttle.sql` (audit_log + login_throttle tables) · `crates/control/src/{lib.rs,error.rs,auth.rs,db.rs,api.rs}` + new `crates/control/src/{audit.rs,throttle.rs,usage.rs,me.rs}` · `crates/control/tests/harness/mod.rs` + new `crates/control/tests/{audit.rs,login_throttle.rs,cookie_session.rs,self_service.rs}` · `crates/gateway/src/lib.rs` (serve wiring for the new ControlState) · `apps/dashboard/` in full (app routes: login/host/org/org/pools/[id]/me/audit + root role-redirect; components: app-shell, data-state, sparkline, usage-table, secret-reveal, health-badge + shadcn/ui generated set; lib: api client, useApi hook, formatters; Tailwind v4 CSS-first theme in globals.css; eslint flat config + typecheck/lint scripts; README dev notes) · `.github/workflows/ci.yml` (dashboard job: lint + typecheck + build) · `pnpm-lock.yaml`
- **tests:** local (Windows-cargo WSL interop) — `cargo fmt --all --check` ✓, `clippy --workspace --all-targets -- -D warnings` ✓, `cargo test --workspace` **76/76 ✓ × two consecutive full runs** on the dual-DB matrix (SQLite in-memory A-002 branch + Postgres 16, throwaway Docker `tributary-pg-m3` on :5433, removed after): 13 common · 10 control lib · 7 control api · 3 audit · 2 cookie_session · 2 login_throttle · 4 self_service · 9 crypto + 1 doc · 12 gateway lib · 6 gateway api · 1 concurrency · 3 m2_isolation · 3 streaming. Dashboard: `eslint .` ✓ · `tsc --noEmit` ✓ · `next build` ✓ (8 routes, Turbopack). CI green on `main`: [run 39051018301](https://github.com/Phat1911/Tributary/actions/runs/39051018301) — Rust (fmt/clippy/test dual-DB via postgres:16 service) ✓, cargo-deny ✓, dashboard lint+typecheck+build ✓; first push ([39050675931](https://github.com/Phat1911/Tributary/actions/runs/39050675931)) failed because a pnpm dependency-install rewrite had silently dropped the new `lint`/`typecheck` script entries from `apps/dashboard/package.json` (local gates had invoked the binaries directly, so nothing caught it) — restored in 8efa119, verified both `pnpm -C apps/dashboard` forms exit 0. Dev-wiring smoke vs a throwaway mock control plane on :8081: `/login` renders, `POST /api/v1/auth/login` through the Next rewrite returns body + `Set-Cookie` intact, cookie-authenticated `/auth/me` proxied ✓.
- **evidence:** SPEC §14 M3 "done when" = *Org admin creates member + key + budget without CLI* — the dashboard org journey covers it end-to-end: login (cookie session) → /org "Add member" dialog (POST /members) → pool page "Issue key" (member picker → POST /pools/{id}/keys → raw key shown ONCE behind a reveal toggle, masked prefix thereafter) → "Set budget" dialog (pool- or member-scoped, minute/day/month windows → POST /quota-rules) → audit page shows each mutation with actor/target/timestamp. Backend guarantees verified by integration tests: `self_service.rs` (member sees ONLY own keys/usage; another member's key id → uniform 404), `audit.rs` (rows on every mutation incl. session.opened/closed; **no raw key material, hash, ciphertext, or password string anywhere in audit storage** — positive control is the masked prefix; org scoping of the viewer), `login_throttle.rs` (A-004 closure — see AUDIT), `cookie_session.rs` (Secure/HttpOnly/SameSite=Lax attributes, cookie + bearer parity, logout kills the session for both).
- **dependencies (AGENTS workflow step 10):** JS-side additions, all MIT/ISC/Apache-2.0: **tailwindcss v4 + @tailwindcss/postcss + postcss** (the M0-deferred activation the kickoff ordered; v4 is CSS-first — no tailwind.config, tokens as `@theme inline` in globals.css); **shadcn/ui generated components** with their runtime deps — `radix-ui` (unified primitives package behind dialog/select/tabs/alert-dialog/dropdown), `class-variance-authority` + `clsx` + `tailwind-merge` + `cn` (variant plumbing; `cn` is the official shadcn util package the current CLI templates import), `lucide-react` (icons), `sonner` + `next-themes` (mutation toasts; next-themes is sonner's theme integration), `tw-animate-css` (v4 replacement for tailwindcss-animate); **eslint + eslint-config-next** (devDeps — lint gate for CI); **typescript pinned to ^6 (6.0.3), down from ^7.0.2** — typescript-eslint does not support the TS 7 native compiler yet (eslint-config-next hard-fails on load); TS 6.x is the line supported by both Next 16 and the lint toolchain, and `tsc --noEmit` remains enforced. Deliberately NOT added: any chart library (the usage sparkline is inline SVG — a polyline is all a 14-day trend needs), framer-motion/3D (M5 visual polish scope), state-management libs (a 60-line useApi hook suffices). No Rust-side dependency changes (reused axum/sqlx/argon2/serde/tracing).
- **limitations/notes:** cookie `Path=/api/v1` means server components cannot see the session — all dashboard data fetching is client-side by design (the API stays the single authority); CSRF posture = SameSite=Lax + JSON-only mutation bodies (no endpoint accepts form-encoded writes — browsers auto-send forms cross-site, JSON does not), no token framework needed at this scale; the session cookie is always `Secure` — modern browsers honor it on `http://localhost`, and the login page's "silently bounces back to /login" symptom is documented in the dashboard README as the first thing to check in local dev; audit inserts are logged-not-propagated on failure (A-003 posture — the mutation already succeeded; a lost row is observable as an `error!` log) — outbox/retry if it ever fires; `ip` on audit rows and throttle buckets is first-XFF-hop-else-"local" (edge-proxy trust model — direct exposure would let a client rotate buckets by spoofing XFF; the per-email dimension still holds); dev proxy = Next rewrites to `TRIBUTARY_API_URL` (production packaging is M5, NO containerization this milestone); the host overview fetches provider keys per pool (no bulk endpoint — fine at M3 scale, noted in code); shared-PG parallel test interference eliminated by per-run unique identities in throttle fixtures + retry-tolerant shared-admin bootstrap (forensics: a globally fixed test email let sibling binaries' failed logins land in "our" throttle buckets — two full clean runs confirm the fix); member password reset/rotation UI deferred (members are recreated, not reset, at this scale); **post-demo follow-up (cab3d1d + d365860, 2026-10-18):** org_admins were only ever minted by direct test seeding — no API/UI path existed, which would have made the M3 done-when journey unreachable in real use; `POST /members` now takes an optional `role` (`org_admin` host-caller-only; `host_admin`/unknown rejected — host stays bootstrap-only) and the host overview gained an "Add admin" action per org (regression test: `host_provisions_org_admins_via_api`). **Live-verification sweep (user walkthrough, 2026-10-18, commits 471881c→fa8d543):** four more journey defects the gates missed — bare `GET /members` (missing required `?org_id=`) on the org page *and* the pool page's member pickers; no pool-creation UI; secret-reveal overflow; no org column on the host pools table — all fixed and verified live; a full client↔server contract cross-check (27 call sites) now shows no mismatches, and the final tree re-passed the complete dual-DB Rust gate + dashboard tsc/eslint/build (CI green through run 39108479555). Full defect log + process analysis: `M3-FINAL-REPORT.md`.

### 2026-10-22 — M4 round-2 adversarial scan (founder-ordered second wave)

Five fresh reviewers against 43e2591 (D33, classifier, gateway, rules
sweep, suite strength). Verdicts: 1 High + 6 Med + Lows; everything
exploitable FIXED, pinned red-first:

- **A-023 (High, fixed)** suspended-rotation chain: silent no-op +
  unblock resurrection (two live keys) + deferred orphan —
  `rotate_key_atomic` (guard `IN ('active','suspended')` + insert +
  allowlist copy in ONE tx) on both paths; refusal mints nothing.
- **A-024 (med, fixed)** dashboard dropped the approve reveal —
  SecretReveal now renders `issued` (was: UI-approved rotation = lockout).
- **A-025 (low, fixed)** approval.executed actor mixing.
- **A-026 (open, M5)** NO-BYPASS instances: quota-0 kill +
  delete_quota_rule + revoke_provider_key; ungated allowlist edits on
  another admin's key; admin-target key issuance. Folded into the
  director-ruled A-022b workstream; (c) needs a director call.
- Suite strengthened per the round-2 test review: D32 three-surface proof
  (flag + audit row + email-outbox row, one flag id), D33 containment
  audit alert-link (j11), rotation reveal negatives (audit + executed
  list + stored payload), v6 /64 journey legs, mutual-demote now 3 fresh
  orgs, five weak asserts hardened, adv_live determinism barrier.
  12 journeys (was 11), 127 workspace tests, clippy -D warnings 0, fmt
  clean, dashboard lint+tsc clean.

  Late round-2 additions (classifier reviewer reported after the first
  push): **A-027 (med, fixed)** live-preservation narrowed — vendor
  (base_url/dialect/model) or purpose swaps re-enter shadow on both PUT
  and deferred execute; sampling/key tweaks keep live (regression legs
  in adv_live). **A-028 (med, M5)** go-live approve-ordering zero-shadow
  arm — folded into the A-022b staleness family. **A-029 (med, fixed)**
  PG bench-lock deadlock in concurrent demote executions — ORDER BY id
  on the FOR UPDATE select (CI caught a (0,2) flake; local repro showed
  the loser 500ing); mutual-demote journey now 3 rounds with approve
  response diagnostics.

### 2026-10-22 — M4 final-scan adversarial close-out (5 reviewer subagents)

**Scope.** Founder-directed milestone-close scan: independent adversarial reviewers attacked the four M4 feature areas (four-eyes/D33, classifier/D28, gateway leak prevention, suite strength); every exploitable finding fixed in this commit, every design-level finding recorded in AUDIT.md A-019..A-022 for the director.

- **changed:** `crates/control/src/approvals.rs` (new `AdminKeyRotate` kind + `Executed{summary,reveal}` — reveal-once material reaches only the approver's response; live-preservation rule on the deferred configure path; `audit_view` strips ciphertext/dek_wrapped from audit copies) · `crates/control/src/db.rs` (`claim_pending_action`/`finalize_pending_action` status-transition CAS; `demote_org_admin_guarded` — guard inside the UPDATE + `FOR UPDATE` bench lock on PG; `copy_ip_allowlist`; Serialize derive dropped from PendingActionRow) · `crates/control/src/api.rs` (rotate now D33-gated with dual 202/201 response + allowlist carry; approve claims BEFORE executing; `ApproveActionResponse{action,issued?}`; marker honesty — routine actions carry no `dual-approved` lie; `approval.executed` actor-consistent + carries mode; strict status enum; probe-error redaction; classifier PUT live-preservation + audit `before`; host-demote-last-admin → 409; char-safe `display_prefix`) · `crates/common/src/db.rs` (`pub fn postgres()` for lock-dialect selection, dual-DB rule documented) · `crates/gateway/src/chat.rs` (garbage-CIDR rows fail CLOSED) · `crates/gateway/src/classifier.rs` (char-boundary-safe prompt cap + honest module doc) · `crates/control/src/classifier.rs` (non-finite scores fail OPEN) · `apps/dashboard/app/org/review/page.tsx` (alignment was rendered 10× high: `/1000` vs the ×10_000 bp writer) · test harnesses (`common/mod.rs` + control `harness/mod.rs` now PANIC when TRIBUTARY_TEST_DATABASE_URL is set but PG is unreachable — a silent skip was proven to pass SQLite-only; journey `bootstrap_admin_and_login` retries the shared-PG login race)
- **test repairs (rule 6 upheld — asserts only strengthened):** j4/j5 audit waits key-scoped (stale rows on the shared PG DB satisfied the old ones — proven false-pass), j5 wait → direct assert (the gateway awaits the audit write), j6 dedupe counts strict (`expect`, not `unwrap_or(0)` tautology) + exactly-1 pinned, j4 garbage-CIDR proves nothing stored (len==1), j8 summary date-prefix de-bombed ("2026-" → "2"), j8 approve asserts moved under the new `{action, issued?}` wrapper
- **added adversarial journeys (all RED against pre-fix code):** `adv_d33_identity_scope_matrix_and_restart` (member 403 / second-session 403 / cross-org + spoofed-org 404 / restart persistence with zero side effects / host-as-second-eye / routine-never-defers), `adv_d33_race_reject_vs_execute_world_matches_row` (5× `tokio::join!` approve∥reject; world⇔row consistency), `adv_d33_mutual_demote_never_leaves_org_adminless` (concurrent cross-approved mutual demotes → exactly one executes, ≥1 admin remains), `adv_rotation_gated_and_carries_allowlist` (routine + deferred rotation both keep the CIDR pin; approver receives the reveal-once raw; old credential dead), `adv_live_auto_block_spares_on_purpose` (threshold-inversion gap — LIVE mode must never flag above-threshold traffic; mock hit-counter is the determinism barrier); unit tests: multibyte prompt-cap straddle (3-byte char at byte 8192 — the exact panic), non-finite score parsing
- **evidence:** `cargo test --workspace` dual-DB (SQLite + Postgres 5433/trib_test_ci) **all green**; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all -- --check` clean; dashboard `eslint .` + `tsc --noEmit` clean. Reviewer-held lines (verified unbroken): self-approve denial incl. second sessions, org scoping of pending rows, payload immutability + read-time heal, containment sunset on resolve, deferred-request zero-side-effects, restart safety, dual-DB portability of every M4 query, rule-2 masking across logs/flags/audit/email, member disclosure
- **AUDIT:** A-010..A-018 fixed this commit; A-019 (XFF first-hop trust), A-020 (quota TOCTOU burst), A-021 (D32 dedupe race), A-022 (delete_org/org_settings gating + configure last-writer-wins + kind check) open for the director — none blocks M4 close, all recommended for the M5 kickoff prompt
- **no new dependencies**

### M4 — leak prevention free tier: canaries, IP allowlists, review queue, email alerts, BYOK classifier (2026-10-18)

- **changed:** `migrations/0007_leak_prevention.sql` (ip_allowlists, pool_key_ips, canary_models, review_flags, email_alerts outbox, classifier_config, classifier_scores; pool_keys.status value-space extends to suspended/rotated — documented, no schema change) · `crates/common/` (new `src/net.rs`: client_ip + Cidr parse/contains + fail-closed allowlist verdict; Cargo +`http` dep) · `crates/control/` (new `src/{classifier.rs,notify.rs,security.rs}`; db.rs +M4 row types/queries incl. the shape-uniform shared listing vs. the admin management view; api.rs +key governance — rotate/expiry/allowlists CRUD (GET added for the editor), canary-keys planting with backdated interleave, canary-models CRUD, review-flags list/resolve (unblock/revoke/dismiss), classifier PUT with save-time probe + auto-block acknowledge + shadow + go-live, DELETE; me.rs +`/me/disclosure`; Cargo +`lettre`) · `crates/gateway/` (new `src/{classifier.rs,geo.rs}`; keys.rs honey-key inline detection → generic 401 + suspended 403; chat.rs canary-model local deny (same 400 as allowlist), IP-allowlist deny + audit, per-key IP history + dormant travel check, async sampled scoring spawn; models_api.rs merges member-visible canary aliases; db.rs +canary/allowlist/ip-history queries; config.rs/state.rs smtp+geoip plumbing; Cargo +optional `geoip` feature → `maxminddb`) · `crates/gateway/tests/` (+`m4_journeys.rs`, common/mod.rs +captured_count, Config literal fields) · `apps/dashboard/` (pool page keys tab → management view + rotate/expiry/allowlist editor + canaries tab; new `app/org/review/page.tsx` + `app/org/classifier/page.tsx`; me page disclosure banner; api.ts +put +M4 types; app-shell nav) · `.github/workflows/ci.yml` (geoip clippy leg) + new `classifier-smoke.yml` (dormant nightly) · `scripts/{manual_journey_m4.py,mock_jev.py}`
- **tests:** local (Windows-cargo WSL interop) — `cargo fmt --all -- --check` ✓, `clippy --workspace --all-targets -- -D warnings` ✓, `clippy -p tributary-gateway --features geoip -- -D warnings` ✓, `cargo test --workspace` **105/105 ✓ on the true dual-DB matrix** (SQLite always + Postgres 16 via Docker `tributary-pg-test` :5433 — WSLENV-forwarded `TRIBUTARY_TEST_DATABASE_URL`; the Postgres half verified by table counts in the test db, not just exit codes): 17 common · 19 control lib · 8 control api · 3 audit · 2 cookie · 2 throttle · 4 self_service · 9 crypto + 1 doc · 16 gateway lib · 6 gateway api · 1 concurrency · 3 m2_isolation · 3 streaming · 1 models · **5 m4_journeys** (each loops both DBs) · 6 classifier contract fixtures. Dashboard: `eslint .` ✓ · `tsc --noEmit` ✓ · `next build` ✓ (10 routes). **Founder journey script vs the real running binary on real Postgres** (Windows exe + WSL Docker PG): all four journeys + both director directives pass — see evidence.
- **evidence:** SPEC §14 M4 done-when, journey-first per workflow step 12: `crates/gateway/tests/m4_journeys.rs` provisions EVERYTHING through the public API (host-admin bootstrap → org → pool → provider key → member → issued key → plant canaries/configure classifier) — **J1** honey key rides the shared listing, use → generic 401 **byte-identical** to an unknown key's, zero upstream calls, zero usage rows, review flag + audit row + outbox row; **J2** canary alias in the member's /v1/models, request → the exact allowlist 400 locally, flag + audit + alert; **J3** failed probe rejects the save, alert-mode flag carries score_bp and **no prompt text anywhere**, disclosure active in Alert mode, unacknowledged auto-block → 400 (the warning), acknowledged → shadow ("would have blocked ≥ 1"), go-live → key suspended → 403 with recovery hint → one-click unblock → serves again; **J4** CIDR deny outside + audit row, admit in-range, fail-closed on direct/local, delete → dormant. Director directive 1 has its own test: `shared_listing_shape_identity_across_kinds` — identical field sets (exactly the uniform five), identical value types per field, no kind/user_id key anywhere, created_at ordering with canaries interleaved (not clustered). The same journeys then ran against a **real server process** (`scripts/manual_journey_m4.py --ci`, real binary, real Postgres, in-process mocks) — which is what caught the Postgres-only bug below.
- **dependencies (AGENTS workflow step 10):** new this milestone — `lettre` 0.11 (default-features off; builder+smtp-transport+tokio1+tokio1-rustls-tls: the SPEC §9 email alert, MIT/Apache-2.0, rustls keeps the no-native-TLS posture); `maxminddb` 0.32 (**optional** behind the `geoip` feature, ISC/Apache-2.0, pure Rust — the impossible-travel country lookup; feature OFF by default so the default build carries no GeoIP dependency, per the dormancy ruling); `http` 1 in common (HeaderMap without a framework dep for client_ip). Deliberately NOT added: no templating library (plain-text builders), no async-trait (hand-rolled Pin<Box<dyn Future>> keeps ClassifierProvider object-safe), no GeoIP in the default build, no scheduled prober (D17: detection free, automation paid).
- **limitations/notes:** classifier sampling is check-then-insert (approximate under concurrency — acceptable for a sampling knob); scores/thresholds are INTEGER basis points (no REAL columns — cross-DB exactness); email delivery is fire-and-forget with the outbox row as the durable record (SMTP unconfigured ⇒ logged fallback — the founder's manual journey with real TRIBUTARY_SMTP_* is the live proof of that leg); allowlist denial is audit-only (no queue item — misconfigured clients are loud, not malicious); impossible travel fires on any country DIFFERS (no velocity math — needs the geoip feature + a GeoLite2 db, otherwise pure history write) — and explicitly: the `geoip` feature is OFF in every build shipped or tested this milestone, so `MaxMindDb` has never executed anywhere (CI checks it compiles clean via the dedicated clippy leg, and the pure `travel_verdict` fn is unit-tested, but the `Reader::open_readfile`/lookup path against a real `.mmdb` file is UNTESTED — first real compile+run waits on the GeoLite2 acquisition decision (licensing + download), M5 candidate); the classifier prompt extract is capped at 8 KB and never persisted (D28); **A-006 (fixed this milestone):** `upsert_classifier_config` bound `auto_block_live` as a Rust bool — sqlx maps that to BOOLEAN, Postgres rejects it for the BIGINT column, SQLite's loose typing masked it locally; caught by the real-server journey script, fixed with `as i64` (the dual-DB INTEGER-0/1 rule now stated at the bind site); process lesson recorded here: the earlier "dual-DB green" suite runs had silently skipped the Postgres half (WSLENV must list `TRIBUTARY_TEST_DATABASE_URL` for the Windows-cargo interop — a grep for `test result:` alone cannot see a skipped half; the definitive check is tables-in-the-test-db, which is now part of the local gate habit); a `.gitignore` entry for the (tracked) `M3-FINAL-REPORT.md` appeared in the worktree mid-session from outside this session's edits — committed as-is (inert while the file stays tracked) and flagged to the director; **post-close follow-up (2026-10-19, founder review):** canary-alias enumeration by insiders (A-008) — shipped the enumeration-pattern detection enrichment (`canary_hits_for_key` + `enumeration_pattern`/`prior_hits_24h` flag detail + review-queue ⚠ chip + J2 assertions); true prevention (per-member unique alias sets) is a director decision queued in A-008 for M5; honey-key listing indistinguishability is statistical at the created_at level (uniform backdate into [pool.created_at, now]) — the shape/ordering invariants are tested deterministically; auto-block scoring rides the request's spawn (single binary, SPEC §13) — a queue + worker split is M6+ scale work if ever needed; **also explicitly NOT built (founder asked 2026-10-19):** no check for one pool key used from two different IPs — the `pool_key_ips` history is collected but write-only (no IP-differs alert, no concurrent-use detection, no admin surface listing a key's IPs); concurrent multi-IP use is the classic credential-sharing signal and needs no geoip, so it is queued as an M5 candidate alongside the geoip decision.

- **REMOVAL — D31 canary pull-out (2026-10-19, director instruction, founder-tested decision):** honey keys + canary model aliases removed entirely, same-commit SPEC amendment (§9 free/paid restated, §14 M4/M6 reworded, D17 marked SUPERSEDED, D31 appended; AUDIT A-009 low/accepted, A-008 superseded). Code: `crates/control/src/{db,api,lib,security}.rs` (plant/list/add/remove handlers + queries + `HoneyKeyUsed`/`CanaryModel` kinds + rotate/allowlist canary guards gone; `ManagedPoolKey.kind` dropped), `crates/gateway/src/{keys,chat,models_api,db,lib}.rs` (honey 401 branch, canary-model deny + enumeration enrichment, models-merge, lookups gone), `migrations/0008_remove_canaries.sql` (drops `canary_models`, deletes canary pool_keys rows; `kind` column retained — always `live`), `m4_journeys.rs` J1/J2/shape-identity deleted. **Added for the amended done-when:** quota denial now writes `security.quota_denied` audit row (chat.rs; no flag/email — a cap firing is house rules, not a leak signal), proven by new `j5_quota_cap_audited` (provision via public API → day cap 10 → first request 200/burns 18 → second 429 before upstream → audit row present; loops both DBs). Dashboard: Canaries tab + Plant/AddCanary dialogs + amber honey rows + kind badges + review-queue ⚠ chip removed (api.ts types pruned; no standalone export action existed — the plant dialog's reveal-once list was the only raw-key surface and is gone). Kept intact per instruction: J3 classifier, J4 IP allowlist, per-key IP history + dormant geo check, quotas-as-cap, email alert infra (now serves classifier flags), review queue, disclosure banner, suspension/unblock. Scripts: `manual_journey_m4.py` J1/J2 stripped, J5 quota journey added; `M4-FOUNDER-TEST.md` T1/T2 removed, quota suite added. Commit: 210d1e8. Tests re-run: fmt ✓, clippy ×2 ✓, `cargo test --workspace` dual-DB (SQLite + Postgres via Docker :5433, tables-verified) ✓ — count now 102 (m4_journeys 5→3: J3, J4, J5), dashboard eslint+tsc+build ✓, journey script vs real binary+Postgres ✓ (after two script-side finds: the 5 s rules-cache TTL needs a wait between setting a quota rule and testing it — the rust suite's first chat was a natural cache miss, masking this; and a create-admin failure no longer leaks the spawned server, which held the journey DB open and broke the next run's DROP DATABASE).

- **ADDITION — D32 distinct-IP concurrency detector (2026-10-20, director instruction, founder-directed):** same pool key used from ≥2 distinct shared networks (v4 /24, v6 /64) inside a sliding window → flag + audit + email, ALERT-ONLY (never blocks). Fills the M5-candidate gap recorded in the M4 log ("no check for one pool key used from two different IPs"). Implementation rides the existing per-key IP history (`pool_key_ips` upsert keeps one row per (key, ip) with last_seen — the active-source query is O(active sources), not O(history)) and the D9 in-proc cache pattern (`OrgSettingsCache`, 5 s TTL, QuotaEngine-style Arc). New: `migrations/0009_org_settings.sql` (org-tunable `concurrency_window_secs`, default 300, clamped 60–86400 at the API), `GET/PUT /api/v1/orgs/{id}/settings` (audit-logged), `shared_network_of`/`parse_shared_network` in common/net.rs (+ unit tests), `DetectionKind::DistinctIpConcurrency`, `active_ips_for_key` (gateway db), detection block in chat.rs after the IP upsert with **one-alert-per-key-per-window dedupe** (count same-kind flags inside the window — survives restarts, unlike in-proc state). Journey `j6_distinct_ip_concurrency`: same-/24 pair stays quiet, second /24 fires the flag with `shared_networks ≥ 2` while the request still 200s (alert-only proven at the protocol level), third network adds NO second flag (dedupe proven). Dashboard: review-queue label + networks detail line. Director's instruction named the journey "J5"; committed as **j6** — j5 is the quota-cap journey added by the D31 removal commit (numbering moved on).

- **ADDITION — Jev dialect (real contract, director research 2026-10-21):** the version pin absorbed reality exactly as designed — the org's classifier config gains a `dialect` (`migrations/0010`, default `'custom'` so pre-dialect rows keep working): `"jev"` = TypeSafe AI's hosted contract (`POST {base}/v1/systemone`, noul-typed alignment question, score at `answers.alignment.noul`, `state.message` capped 4096 chars at char boundaries; empty `base_url` defaults to `https://api.typesafe.ai`, default model `jev-latest`, pinning allowed); `"custom"` = the generic `/v1/align` shape this crate shipped originally. Adapter-only change: scoring pipeline, flags, shadow/go-live untouched. Error surface per the vendor docs: **fail-open always**; 429/529 trip a 60 s per-org cooldown (`ClassifierBackoff` in-process — a wrong decision costs a few skipped scores, so no durability), 401/422 log loudly as config problems. Save-time probe = ONE minimal real noul call with the org's REAL purpose (a malformed statement fails at save, not on first request). Pricing surfaced in the dashboard form: $0.042/M input tokens, output free, ≈ $0.03/day at the default 30/hour sampling. Tests: systemone fixtures + contract tests (`tests/fixtures/jev/systemone*.json`), unit tests for body shape/char-boundary cap/dialect parsing, journey **j7_classifier_jev_dialect** (wire-level assertion of the documented request shape + flag + prompt-never-stored), j3 pinned to `custom`. Manual mock (`scripts/mock_jev.py`) serves `/v1/systemone` so the founder can exercise the real dialect locally.

- **CHORE — supply-chain bump (workflow step 10):** `rustls-webpki` 0.103.15 → **0.103.16** and `webpki-roots` 1.0.9 → **1.0.10** (semver-compatible lock bumps, no manifest change). Fresh RUSTSEC advisories — 2026-0382 (distrusted emSign intermediates in webpki cert verification) and 2026-0381 (bundled root store) — flagged the pinned versions in cargo-deny; both fixes are patch releases from the same maintainers. Transitive-only: pulled in via reqwest/lettre/rustls; no API usage in our code, so the upgrade is a lock refresh, justified purely as advisory hygiene.

### M2 — orgs, pools, provider keys (encrypted), quota/rate engine (2026-10-17)
- **changed:** `migrations/{0003_orgs_users_sessions.sql,0004_pools_provider_keys_quota.sql,0005_usage_events_pool.sql}` · `crates/common/` (src/db.rs moved from gateway + keys.rs + time.rs, Cargo.toml) · `crates/crypto/` (full crate: MasterKey/seal/open) · `crates/control/` (full crate: Cargo.toml, src/{lib.rs,error.rs,auth.rs,db.rs,api.rs}, tests/{harness/mod.rs,api.rs}) · `crates/gateway/` (src/{main.rs,lib.rs,config.rs,state.rs,error.rs,keys.rs,db.rs,quota.rs,routing.rs,chat.rs,models_api.rs}, tests/{common/mod.rs,api.rs,streaming.rs,concurrency.rs,m2_isolation.rs}) · `AGENTS.md` (teaching-comments convention) · `SPEC.md` (D30 adoption sweep) · `Cargo.lock`
- **tests:** local (Windows-cargo WSL interop) — `cargo fmt --all` ✓, `clippy --workspace --all-targets -- -D warnings` ✓, `cargo test --workspace` **59/59 ✓** on the full dual-DB matrix: SQLite (in-memory, A-002 branch) **and** Postgres 16 (throwaway Docker container `tributary-pg-m2` on :5433, `TRIBUTARY_TEST_DATABASE_URL`, removed after) — 4 crypto lib · 13 common lib · 4 control lib · 7 control api · 12 gateway lib · 6 gateway api · 1 concurrency · 3 m2_isolation · 3 streaming. CI green on `main`: [run 38996743570](https://github.com/Phat1911/Tributary/actions/runs/38996743570) — Rust (fmt/clippy/test, dual-DB via postgres:16 service) ✓, cargo-deny ✓, dashboard ✓; no CI changes were needed.
- **evidence:** SPEC §14 M2 "done when" = *Two pools isolated: one's quota never affects the other* — `crates/gateway/tests/m2_isolation.rs::two_pools_isolated_token_quota_exhaustion_never_blocks_the_other`: pools A/B provisioned entirely through the control API (org → pool → provider key → member → issued `sk-pool-…` key); day-token quota 18 on A's member; A#1 serves (18 tokens metered), A#2 → **429** with `Retry-After` + "18 tokens per day … Resets at …" message and **zero upstream calls** (rule 4); B serves 3/3 with its own usage rows attributed (pool_id + provider_key_id); A's rows stay at 1. Companion tests: `request_rate_limit_fires_before_upstream_and_is_pool_scoped` (minute limit_requests on pool C: C#2 denied pre-upstream, D unaffected), `model_outside_allowlist_is_rejected_locally` (400, no upstream).
- **dependencies (AGENTS workflow step 10):** new this milestone — `chacha20poly1305` 0.10 (RustCrypto XChaCha20-Poly1305, **D30 director ruling**: pure Rust, no C toolchain in CI/Docker/multi-arch, zeroize-first-class) + `aead` (its trait); `argon2` 0.5 + `password-hash` (Argon2id PHC, D8); `zeroize` 1 (Zeroizing secret boundary, AGENTS secrets convention; Debug redacted by design). Promoted from gateway to common (no new externals): hex/rand/sha2/subtle/anyhow. Reused: axum/sqlx/reqwest(rustls)/serde/tracing/thiserror/tempfile/tower/http-body-util — all already justified in M0/M1. No deny.toml changes needed (all MIT/Apache-2.0/ISC, within allow-list). No CLI framework still (create-admin hand-parsed like serve/migrate).
- **limitations/notes:** sessions are **Bearer tokens** (24 h, stored SHA-256-hashed); cookies for the browser dashboard deferred to M3; **login has no brute-force throttling** — AUDIT A-004 (low, M3/M4); token quotas are consumption-based pre-checks (no prompt-size estimation) — a single call may overshoot its budget by one request (documented semantics: `limit ≤ used` denies BEFORE upstream; usage rows exist only for served requests, so denials never consume quota); provider-key selection is first-available (active + health≠invalid, by created_at) — health/weight-aware failover is M4+; key "health" is a single probe on save + manual revalidate (M2 LIGHT); pre-M1…M1 pool keys without `pool_id` are rejected at auth (documented pre-release behavior change; `seed-key` CLI removed, replaced by `create-admin` + API issuance); in-proc minute counters make rate limits process-local (single-binary SPEC §13 deployment) with DB counts as the authoritative backstop (D9); `COALESCE(SUM(...))` must be CAST to BIGINT for the sqlx Any driver (PG promotes to NUMERIC — fixed in cd5f97e, pattern to remember for future aggregates); shared-PG test DB bootstrap races tolerated in harnesses (loser logs in with shared creds); WSLENV for multi-var interop needs `:` separators (`WSLENV="CARGO_INCREMENTAL:TRIBUTARY_TEST_DATABASE_URL"`).

### M1 — gateway core: proxy, pool keys, streaming, metering (2026-10-15)
- **changed:** `migrations/{0001_pool_keys.sql,0002_usage_events.sql}` · `crates/gateway/` (Cargo.toml, src/{main.rs,lib.rs,config.rs,state.rs,error.rs,keys.rs,db.rs,sse.rs,chat.rs,models_api.rs}, tests/{common/mod.rs,api.rs,streaming.rs}) · `.github/workflows/ci.yml` (postgres service) · `scripts/mock_openai.py` · `Cargo.lock`
- **tests:** local (Windows-cargo WSL interop) — `cargo fmt --check` ✓, `clippy --workspace --all-targets -- -D warnings` ✓, `cargo test --workspace` 22/22 ✓ (13 lib incl. 7 SSE-meter units, 6 api + 3 streaming integration, each run against SQLite **and** Docker Postgres 16) · local end-to-end smoke: real `serve`+`seed-key` binary + real `curl` vs Python mock upstream — non-stream proxy, stream strip/forward contract, 401 shape, 3 `usage_events` rows verified via `psql` · CI — [run 38682358525](https://github.com/Phat1911/Tributary/actions/runs/38682358525) green on `main`: Rust (fmt/clippy/test, dual-DB via postgres:16 service) ✓, dashboard ✓, cargo-deny ✓.
- **evidence:** SPEC §14 M1 "done when" = *`curl` chat via `sk-pool-…` key; usage row written; both DBs pass* — curl matrix done against the mock upstream locally (real key demo below), usage rows written and inspected in Postgres, both DBs pass in CI and locally. **Outstanding:** the manual demo with a **real OpenAI key** (needs the founder's `TRIBUTARY_OPENAI_API_KEY`; commands in the M1 report / repo scripts).
- **dependencies (AGENTS workflow step 10):** `axum` 0.8 + `tokio` (rt/signal) — SPEC §13-locked stack; `sqlx` 0.9 (runtime-tokio, any, sqlite, postgres, migrate, macros) — dual-DB requirement, Any keeps ONE portable query path (macros feature is required by the `migrate!` proc-macro); `reqwest` 0.12 (json, stream, **rustls**-tls — avoids native-TLS/OpenSSL link pain in the Windows-cargo interop) — upstream HTTP+streaming; `serde`/`serde_json` — OpenAI JSON; `sha2`+`subtle`+`hex` — hashed-key auth with constant-time compare; `rand` — key material/ids; `futures-util` — stream plumbing; `tracing`+`tracing-subscriber` (env-filter, json) — SPEC §13 observability; `thiserror`/`anyhow` — error plumbing. Dev: `tempfile` (sqlite tmp dbs), `tower` (oneshot router tests), `http-body-util` (body collection). No CLI framework: 3 fixed subcommands hand-parsed. cargo-deny clean with the existing allow-list (no deny.toml changes).
- **limitations/notes:** quota/rate-limit checks (rule 4) deferred to M2 with the quota engine — gateway enforces key validity/expiry only; `cost_micros` pinned 0 (pricing table D23 is M2+); streaming usage fallback counts content chunks (prompt=0) when an upstream ignores `stream_options.include_usage` (OpenAI supports it — fallback is for OpenAI-dialect oddballs); metering-insert failure after a streamed response can only be logged (response already sent) — AUDIT A-003; Windows-local tests use in-memory SQLite because sqlx-0.9 `Any` cannot express absolute Windows paths through its URL form (drive colon parses as port separator) — CI/Linux uses real tempfiles — AUDIT A-002; local dev via Windows-cargo interop still needs `WSLENV=CARGO_INCREMENTAL CARGO_INCREMENTAL=0`; DB queries live in `crates/gateway/src/db.rs` as fully portable SQL + a mechanical `?`→`$n` PG rewrite (sqlx Any does not unify placeholders) — revisit placement when the M2 control plane shares queries; OpenAI-SDK contract tests in CI activate at M5 (director ruling, SPEC §14 M5 row); SQLite connections pin `journal_mode=WAL` + `busy_timeout=5000` via per-connection `after_connect` with a concurrent-writers regression test (director ruling 2026-10-16, M1 follow-up edd59cd) — M5 owns load testing + deeper tuning only (synchronous mode, checkpointing under sustained write load).

### M0 — monorepo scaffold + CI skeleton (2026-10-14)
- **changed:** `Cargo.toml`, `Cargo.lock`, `crates/{gateway,control,ledger,crypto,common}/`, `pnpm-workspace.yaml`, `package.json`, `pnpm-lock.yaml`, `apps/dashboard/`, `.github/workflows/ci.yml`, `deny.toml`, `.gitignore`, `LICENSE`, `README.md`
- **tests:** local — `cargo fmt --all -- --check` ✓, `cargo clippy --workspace --all-targets -- -D warnings` ✓, `cargo test --workspace` 5/5 ✓, `pnpm install` + `pnpm -C apps/dashboard build` ✓, `tsc --noEmit` ✓. CI — [run 38572086285](https://github.com/Phat1911/Tributary/actions/runs/38572086285) green on `main`: rust ✓, dashboard ✓, cargo-deny ✓.
- **evidence:** SPEC §14 M0 "done when" = *PR pipeline green on empty hello-world crates* — pipeline green at `b000c42` on push to `main` (same workflow runs on PRs).
- **dependencies (AGENTS workflow step 10):** Rust — **none** (zero external crates). JS — `next@^16.4.0`, `react`/`react-dom@^19.3.0`, `typescript@^7.0.2`, `@types/{node,react,react-dom}`: the minimal Next.js + TS app M0 requires; **no** Tailwind/shadcn (kickoff decision — arrive with M3 dashboards). pnpm pinned `10.15.1` via `packageManager`. cargo-deny license allow-list = permissive SPDX set + this repo's own `FSL-1.1-ALv2`.
- **limitations/notes:** crates are placeholder libs (`crate_name()` + one unit test each); crate names carry the `tributary-` prefix ahead of crates.io reservation (D19); dashboard is a TS-only placeholder page; `next build` auto-adjusted `tsconfig.json` (`jsx: react-jsx`, `.next/dev/types` include) — kept; local Rust builds on this machine run via Windows-cargo WSL interop (needs `WSLENV=CARGO_INCREMENTAL CARGO_INCREMENTAL=0`), or just use CI.

## Fast jump — most recent milestone → changed files

**SAT-2 / M11 devnet sync (2026-11-28):**

- Ops tooling: `scripts/devnet-soak/src/bin/m11_sync.rs` (new 2-of-2 sync client) · `scripts/devnet-soak/{Cargo.toml,Cargo.lock}` · `scripts/devnet-soak/src/main.rs` + `scripts/devnet-m11/src/main.rs` (stale ATA program id `…knN`→`…knL`)
- Evidence: `docs/devnet-m11.md` (all sigs + links + slots) · `deploy/devnet-m11.json` (machine record)
- Docs: `PLAN.md` (this entry)
- Run artifacts (gitignored): `target/m11-keys/{buffer.json,payouts.json}` · `target/soak-logs/m11-*.log`

**M7 — LedgerTrait + double-entry ledger (2026-10-28):**

- Migration: `migrations/0015_ledger.sql`
- Guards: `crates/common/src/db.rs` (`run_ledger_guards`, hooked into `run_migrations`)
- Ledger crate: `crates/ledger/Cargo.toml` · `crates/ledger/src/{lib,money,chart,posting,ledger,error}.rs` · `crates/ledger/tests/{harness/mod,append_only,journey,properties,alarms}.rs`
- Docs/records: `deploy/README.md` (ledger append-only boundary) · `SPEC.md` (D38 + §14 tick) · `AUDIT.md` (A-030/A-031/A-032) · `PLAN.md` (this entry)
- Lockfile: `Cargo.lock` (ledger dependency edges only — no new crates)

**CHORE — launch-post assets: staged stack + scripted screenshots (2026-10-25):**

- Scripts: `scripts/mock_jev.py` (bind arg) · new `scripts/seed_post_demo.py` · new `scripts/post_shots.py`
- Shots: new `apps/dashboard/e2e/post_shots.spec.ts`
- Docs: `PLAN.md` (this entry); assets outside the repo at `~/my_project/Tributary-private/post-assets/` (PNGs + VISIT.md)

**CHORE — member keys expiry + cap surfacing (2026-10-22):**

- Control: `crates/control/src/db.rs` (OwnPoolKey/OwnKeyCap + resolver) · `crates/control/src/me.rs` · `crates/control/tests/self_service.rs`
- Dashboard: `apps/dashboard/lib/api.ts` · `apps/dashboard/lib/format.ts` · `apps/dashboard/app/me/page.tsx`
- Docs: `MEMBER-KEYS-FOUNDER-TEST.md` · `PLAN.md` (this entry)

**M4 (2026-10-18):**

- Migration: `migrations/0007_leak_prevention.sql`
- Common: `crates/common/src/{lib.rs,net.rs}` · `crates/common/Cargo.toml`
- Control (detection pipeline + governance API): new `crates/control/src/{classifier.rs,notify.rs,security.rs}` · `crates/control/src/{lib.rs,db.rs,api.rs,me.rs,auth.rs,audit.rs}` · `crates/control/Cargo.toml` · new `crates/control/tests/classifier_contract.rs` + `crates/control/tests/fixtures/jev/*.json`
- Gateway (data-plane gates): new `crates/gateway/src/{classifier.rs,geo.rs}` · `crates/gateway/src/{lib.rs,main.rs—unchanged,config.rs,state.rs,keys.rs,db.rs,chat.rs,models_api.rs,routing.rs}` · `crates/gateway/Cargo.toml` · new `crates/gateway/tests/m4_journeys.rs` · `crates/gateway/tests/common/mod.rs`
- Dashboard: `apps/dashboard/lib/api.ts` · `apps/dashboard/app/org/pools/[id]/page.tsx` · new `apps/dashboard/app/{org/review,org/classifier}/page.tsx` · `apps/dashboard/app/me/page.tsx` · `apps/dashboard/components/app-shell.tsx`
- CI: `.github/workflows/ci.yml` · new `.github/workflows/classifier-smoke.yml`
- Scripts: new `scripts/{manual_journey_m4.py,mock_jev.py}`

**M3 (2026-10-17):**

- Migrations: `migrations/0006_audit_log_login_throttle.sql`
- Control (hardening + new surfaces): `crates/control/src/{lib.rs,error.rs,auth.rs,db.rs,api.rs}` · new `crates/control/src/{audit.rs,throttle.rs,usage.rs,me.rs}` · `crates/control/tests/harness/mod.rs` + new `crates/control/tests/{audit.rs,login_throttle.rs,cookie_session.rs,self_service.rs}`
- Gateway wiring: `crates/gateway/src/lib.rs`
- Dashboard (M0 shell → real app): `apps/dashboard/app/{layout.tsx,page.tsx,globals.css}` + routes `apps/dashboard/app/{login,host,org,org/pools/[id],me,audit}/page.tsx` · `apps/dashboard/components/{app-shell.tsx,data-state.tsx,sparkline.tsx,usage-table.tsx,secret-reveal.tsx,health-badge.tsx}` + `apps/dashboard/components/ui/*` (shadcn generated) · `apps/dashboard/lib/{api.ts,use-api.ts,format.ts}` · `apps/dashboard/{package.json,tsconfig.json,next.config.ts,next-env.d.ts,postcss.config.mjs,eslint.config.mjs,components.json,README.md}`
- CI: `.github/workflows/ci.yml` · Lockfile: `pnpm-lock.yaml`

**M2 (2026-10-17):**

- Migrations: `migrations/0003_orgs_users_sessions.sql` · `migrations/0004_pools_provider_keys_quota.sql` · `migrations/0005_usage_events_pool.sql`
- Common (new home of shared adapter): `crates/common/Cargo.toml` · `crates/common/src/{lib.rs,db.rs,keys.rs,time.rs}`
- Crypto (new): `crates/crypto/Cargo.toml` · `crates/crypto/src/lib.rs`
- Control (new): `crates/control/Cargo.toml` · `crates/control/src/{lib.rs,error.rs,auth.rs,db.rs,api.rs}` · `crates/control/tests/{harness/mod.rs,api.rs}`
- Gateway (M2 rewrite): `crates/gateway/Cargo.toml` · `crates/gateway/src/{main.rs,lib.rs,config.rs,state.rs,error.rs,keys.rs,db.rs,quota.rs,routing.rs,chat.rs,models_api.rs}` (sse.rs unchanged) · `crates/gateway/tests/{common/mod.rs,api.rs,streaming.rs,concurrency.rs,m2_isolation.rs}`
- Docs/conventions: `AGENTS.md` · `SPEC.md` (§8 crypto seam + D30) · `Cargo.lock`

**M1 (2026-10-15):**

- Migrations: `migrations/0001_pool_keys.sql` · `migrations/0002_usage_events.sql`
- Gateway: `crates/gateway/Cargo.toml` · `crates/gateway/src/{main.rs,lib.rs,config.rs,state.rs,error.rs,keys.rs,db.rs,sse.rs,chat.rs,models_api.rs}` · `crates/gateway/tests/{common/mod.rs,api.rs,streaming.rs,concurrency.rs}`
- CI: `.github/workflows/ci.yml` (postgres:16 service + `TRIBUTARY_TEST_DATABASE_URL`)
- Scripts: `scripts/mock_openai.py`
- Lockfile: `Cargo.lock`

**M0 (2026-10-14):**

- Root: `Cargo.toml` · `Cargo.lock` · `pnpm-workspace.yaml` · `package.json` · `pnpm-lock.yaml` · `deny.toml` · `.gitignore` · `LICENSE` · `README.md`
- Rust: `crates/gateway/{Cargo.toml,src/lib.rs}` — and the same pair under `crates/control/`, `crates/ledger/`, `crates/crypto/`, `crates/common/`
- Web: `apps/dashboard/{package.json,tsconfig.json,next.config.ts,next-env.d.ts}` · `apps/dashboard/app/{layout.tsx,page.tsx,globals.css}`
- CI: `.github/workflows/ci.yml`
