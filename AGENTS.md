# AGENTS.md — Tributary working agreement

Read this before touching code. Sources of truth: **SPEC.md** (product & design),
this file (how we work), **PLAN.md** (status & log), **AUDIT.md** (security findings),
**DIRECTOR.md** (the director's handoff: standing instructions from the founder, the project's
state, the roadmap with what is wrong and how it is fixed or narrowed — *read first in a
director session; edited by the director session only*, workflow step 15),
**STRATEGY.md** (strategy context — *intentionally untracked*: read it freely, but NEVER
commit it or `git add -f` it; it is excluded in `.gitignore` by design).

## Project structure (target monorepo)

```
├── DIRECTOR.md        # the director's handoff — director-only edits (workflow step 15)
├── crates/
│   ├── gateway/        # data plane: axum OpenAI-compatible proxy, metering
│   ├── control/        # control plane: REST admin API, auth, sessions
│   ├── ledger/         # LedgerTrait, DB ledger, chart of accounts (M7+)
│   ├── crypto/         # envelope encryption, key vault (XChaCha20-Poly1305, RustCrypto — D30)
│   └── common/         # shared types, errors, config
├── apps/dashboard/     # Next.js + Tailwind + shadcn/ui (pnpm workspace)
├── programs/pool/      # Solana Anchor program (empty until M8)
├── migrations/         # sqlx migrations — must run on SQLite AND Postgres
├── scripts/            # price-table import, demo seed, git bootstrap
├── .github/workflows/  # CI/CD
└── deploy/             # Dockerfile, compose files, demo instance config
```

## Coding & testing conventions

- **Rust:** `cargo fmt` clean; `clippy -D warnings`; no `unsafe` without an AUDIT.md entry.
- **Comments: a budget, not a lesson (founder's rule, 2026-12-10; supersedes the teaching-comment convention of M2, which asked for a doc comment on every non-trivial function and an explanation on every attribute):** the code base has grown too large to carry prose. In product code, a `///` doc comment only on public items, at most two lines, and only for what the name cannot say; no comments on attributes or derives; no step-by-step narration inside functions. Where a check exists because of a ruling or a finding, cite the id in one line (`// D50`, `// A-043`), never re-explain it: SPEC.md, AUDIT.md and DIRECTOR.md hold the explanation once. In tests, one leading line per test with the sentence or finding id and (for a doctrine suite) the RED reason; no essays. Keep a comment only when it prevents a wrong removal (a check that looks redundant, a non-obvious ordering), at most three lines. Every session's report states the added comment lines against the added code lines; the target is one comment line per ten code lines or fewer.
- **DB:** sqlx only; every query works on **both SQLite and Postgres**; migrations run against both in CI; no DB-specific SQL outside `common` adapters.
- **Money:** integer micro-units (micro-USD) ONLY. A float used for money is a security finding.
- **Secrets:** never log/trace/print key material; display prefix + last-4 only; decrypt per-use via `crypto` crate wrapped in `Zeroizing`; never cache plaintext keys.
- **Ledger:** append-only; entries created only through posting-rule templates; balances are caches (drift ⇒ failing test + AUDIT.md entry).
- **API contract:** the OpenAI-compatible surface is a contract — CI tests it with the official `openai` Python and JS SDKs.
- **Tests:** unit tests next to code; integration under `tests/`; property tests for ledger invariants. A milestone is done only when its SPEC "done when" criteria pass.
- **TypeScript:** pnpm; `next lint`; `tsc --noEmit`; no committed `any`.
- **Commits:** conventional (`feat:`, `fix:`, `chore:`), one logical change each.

## Rules — security & economic constraints (from SPEC; non-negotiable — cite as "rule N")

**Security**
1. Path B only — deposits are API credits/keys; NEVER subscription logins or browser automation of consumer plans (SPEC §4.1).
2. Provider keys: envelope-encrypted at rest; master key from env/KMS, NEVER in the DB (§8).
3. Ledger is append-only, enforced at DB level (no UPDATE/DELETE grants on `ledger_entries`) (§6, M7).
4. Per-user keys; quota + rate-limit checks ALWAYS run at the gateway before any upstream call (§5, §9).
5. Canary detection stays in the free tier; response automation is paid. Free-vs-paid is a packaging split (public core vs licensed build), never a runtime flag (D17).
6. Never weaken a test or assertion to make CI pass — investigate instead.

**Economic**
7. Prepaid renter balances are LIABILITIES, never revenue. Nightly solvency check: `cash:escrow ≥ Σ payable + Σ prepaid` — a violation is a High finding (§11).
8. Operator fee stays within the 5–10% band (target 8%, D21). Changing it requires explicit user approval + a D-log entry.
9. No token sale/ICO — shares are ledger claims only (§4.4).
10. Chain-optional UX: org members never *need* a wallet; chain settlement is back-end only for them (§4.5). **Prepayment is wallet-only (SPEC D50, 2026-12-10): no renter money ever passes through the operator.** A renter prepays by calling `prepay_renter` from their own wallet, co-signed by the backend key for that renter only; the balance becomes spendable only when the on-chain record exists; refunds leave only via `refund_renter`. The custodial step of D44 is retired; the backend must never sign a prepayment whose paying key is not the renter's own (M10's door). Cite D50 when describing the renter side.

## Default workflow (cite items as "workflow step N", never "rule N")

1. Read `AGENTS.md`, `SPEC.md`, `PLAN.md`, and the current worktree before changing code.
2. Select only the next incomplete milestone; restate its scope and required verification (the SPEC "done when").
3. Implement the smallest coherent change — no unrelated refactoring, no silent specification changes (spec changes need explicit user approval and a SPEC edit in the same commit).
4. Format, compile, and run the milestone's required tests. Investigate failures instead of weakening assertions.
5. Update `PLAN.md` status + milestone log, and `AUDIT.md` with evidence for any security findings discovered while implementing, testing, and auditing.
6. Tick the milestone checkbox in `SPEC.md` §14 tracker and append the implementation location (`— implemented at <commit-shorthand> <paths>, <date>`).
7. Do not combine or skip core milestones unless the user explicitly asks. Stop and ask when an implementation choice would alter an approved rule (Rules above or SPEC §4).
8. Report changed files, test results, and known limitations. End every milestone report with a **fast jump** list — exact paths touched this milestone. Per the founder's standing instruction (2026-10-28), the report also lists each implemented item with where it lives in the codebase (one line per item: path + what it proves). The report MUST state the **push state of main** — `pushed` with the remote head SHA, or `not pushed` + why; a milestone is not handed off until it is on the remote. The report MUST also state the **CI verdict of the pushed head** — green, or red with the failing job, the failing test names, and the run link; local test results never substitute for it (lesson of 2026-11-01: two M8 pushes sat red on Actions while the report said 200/200 local).
9. *(Added)* New spec ambiguity discovered mid-work: record it in `AUDIT.md`; continue only if non-blocking, otherwise stop and ask.
10. *(Added)* Any new/changed dependency must be justified in the `PLAN.md` entry (supply-chain discipline; `cargo-deny` runs in CI).
11. *(Added)* **Parallelism policy:** sub-agents only for tasks that are large, have disjoint write-scopes, and share an interface that is fully agreed *before* the split. Scaffold/shared-config work and interface definition stay sequential. The milestone kickoff prompt names where parallelism is allowed.
12. *(Added, from the M3 retro 2026-10-18)* **Journey proof:** a milestone whose SPEC "done when" describes a user journey MUST include an automated test that walks that journey through the **public API surface only** — test setup may not seed entities directly into the DB for anything the product itself has a provisioning path for. UI-visible changes additionally ship a written manual journey script for the founder to execute before close-out. Director-side commitment: kickoff prompts enumerate the *journey* first, screens second. Browser-level E2E (Playwright) activates at M5.
13. *(Added, from the founder's M7-close observation 2026-10-28)* **Site restoration:** every session leaves the machine as it found it. At close, inventory and remove everything the session created outside the repo: throwaway containers, volumes, networks, test databases, bound ports, background processes, and generated artifacts (deliberate deliverables excepted). Protected assets are never touched: the founder's stack on 8111, the demo stack on 8112, named demo volumes, published images. The worktree is left clean (`git status`). Anything that cannot be removed (host-level or shared residue) is listed in the DONE report with the exact command that clears it — **the next worker must never inherit a surprise.** **Windows-side caches live on D only** (founder's standing machine rule, 2026-11-11): cargo target dirs go to `D:\trib-target` (`cargo.exe --target-dir 'D:\trib-target' …` — the flag beats `CARGO_TARGET_DIR`) and a target dir is NEVER created under `C:\Users` (the 24.8 GB C-drive cache was deleted when the drive hit 2.8 GB free). A first build after a cache wipe is just slow — re-run once on a vanished-cache error, never rebuild on C. **Disk hygiene (founder's rule, 2026-12-06: the machine's drives run low):** every session ends by deleting what it created and nobody needs: scratch worktrees and mutant build trees, scratch cargo and SBF target directories, temporary homes, diff and log files outside the repo's `target/`. Evidence logs kept under `target/` stay small (tens of megabytes, not gigabytes) unless the kickoff says otherwise. Build with the repo's own toolchain directories (the exports above), never in a fresh copy of a toolchain. The DONE report states the bytes reclaimed. The director repeats this line in every kickoff.
14. *(Added 2026-11-01, from the founder's proposal after the M8 doctrine audit — operationalizing the insight that tests authored alongside an implementation are self-consistent by construction)* **Doctrine-suite mode (off by default; the kickoff names when it's on):** for doctrine-heavy milestones the kickoff carries a **DOCTRINE INVARIANTS block** — numbered sentences in plain doctrine language, each sentence a future test name. Execution splits into two FRESH worker sessions. **Session A** restates the doctrine, then builds the suite FIRST: minimal `todo!()` stubs so the suite compiles, every test named as its ruling sentence, asserted RED; push and report. Founder + director review the suite at a **GO gate** — the test names ARE the spec, and a wrong mental model must be visible on that page before product code exists. **Session B** (fresh context, never the same session as A) implements to green and **never edits a test** — a test that must change is a doctrine question and routes back through the user (rule 6, extended to doctrine). The stub interface is the pre-agreed contract for the split (step 11 precedent). Docs-only work and chores skip this mode. **Session C — adversarial audit (fresh context, founder's proposal 2026-11-01):** after Session B is green, a third session — persona named per milestone by the director (e.g., web3 smart-contract security auditor; payment-fraud specialist; systems-accounting attacker) — attacks BOTH the implementation and the suite: exploit attempts through public surfaces and threat-model-driven internals, plus a recursive pass asking whether the suite actually encodes the doctrine. Rules of engagement: every finding ships as a **reproducible PoC** into AUDIT.md with severity (no PoC, no finding); the report also lists attack categories **attempted-clean**, so silence is documented, not assumed; it **never edits code or existing tests** — findings route back through the user to a fix session, and the loop closes when findings are fixed or formally accepted (rule 6, extended again).
15. *(Added 2026-11-30, at the founder's request after the Dev3pack hackathon)* **The director's handoff file:** `DIRECTOR.md` (tracked) carries what a new director must know: the standing instructions the founder has given (dated, with the lesson behind each), the project's verified state, the roadmap with every known weakness and whether it is fixable, only narrowable, or human, the kickoff structure, and environment facts. **Only the director session edits it** — a worker session never touches it, even to fix a typo; it reports, and the director writes. The director updates it at every milestone close, after every lesson, and whenever a standing instruction changes. A new director appends a row to its handoff log on its first day, after reading it, this file, `SPEC.md` §14, `PLAN.md` and `AUDIT.md` in full, and confirming the state against git and the chain before changing anything.

## Session protocol (director–worker model)

- Milestones execute in **dedicated worker sessions** (fresh context, workspace rooted at the repo). A long-lived **director session** (holds design memory) orchestrates across milestones.
- Before each milestone the director scans state (SPEC tracker, PLAN, AUDIT, git), recommends *new session vs. continue*, and issues a **kickoff prompt** the user pastes into the worker session.
- Worker sessions follow the Default workflow. Spec-change requests and rule questions route back through the user to the director.
- On completion the worker updates PLAN/AUDIT/SPEC; the user returns to the director, which **verifies** the files and runs a short retro before issuing the next kickoff. **Director verification depth (founder's standing instruction 2026-11-02): the director READS IN FULL the small, high-signal artifacts — Session A's test suite (the executable spec), Session C's PoCs, and Session D's fixes — before accepting any report about them; the large implementation (Session B) is verified by sampling plus the suite, CI, and Session C. Test and fix code are small and carry teaching comments; they are where weak assertions and quiet weakenings hide, and they are learnable in one sitting.**
- There is no cross-session telepathy: **the files are the only interface.** If it isn't in the files, it didn't happen.
- **Session language (founder standing instruction, 2026-11-08, reiterated 2026-11-11 after repeated drift):** all session communication with the user — director and workers alike — is in **English**, regardless of the language the user writes in. Exceptions: artifacts whose deliverable language is Vietnamese (demo scripts, stage materials) stay Vietnamese; code and docs stay in their natural language. A violation counts against the session like any other rule breach.
