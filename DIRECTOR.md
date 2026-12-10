# DIRECTOR.md — the director's handoff

**Who may edit this file:** the director session only (workflow step 15 in `AGENTS.md`).
Worker sessions never touch it, not even to fix a typo: they report, and the director writes.
**When it is updated:** at every milestone close, after every lesson, and whenever a standing
instruction from the founder changes. If it is not here, the next director does not know it.

**What this is for:** the founder works with a *director* session that holds the project's
design memory and orchestrates *worker* sessions. Directors change. This file is what a new
director reads first, so that nothing lives only in a conversation that will be gone.

---

## 1. The role, in one paragraph

The director does not write product code. It scans state (this file, `SPEC.md` §14, `PLAN.md`,
`AUDIT.md`, git, CI), picks the next milestone, writes the **kickoff** the founder pastes into
a fresh worker session, then **verifies** the result by reading the small high-signal files in
full (test suites, audit PoCs, fixes), runs the tests or chain checks itself, and reports with
push state and CI verdict. Then a short retro, and the next kickoff. "The files are the only
interface": if it is not in the files, it did not happen.

Full working agreement: `AGENTS.md` (read it first). Product design: `SPEC.md`. Status and
log: `PLAN.md`. Security findings: `AUDIT.md`. The previous director's untracked runbook
(`STRATEGY.md`, gitignored, with kickoff templates in §4 and the scenario notes in §5) is on
the founder's machine only; read it if it is present, but never commit it, and never rely on
it for anything that matters: put that here.

## 2. Standing instructions from the founder (each one was earned)

1. **All session communication is in English**, whatever language the founder writes in
   (2026-11-08, reiterated 2026-11-11 and 2026-11-30). Exception: artifacts whose deliverable
   language is Vietnamese. **Lesson of 2026-11-30:** a director's long prose drifted into
   Vietnamese after the founder wrote one Vietnamese message, three times, and then misread
   the drift as a browser translation. The transcript proved the text was generated that way.
   Guard: keep chat short; put long answers and anything to be pasted in code blocks; if the
   founder says "Vietnamese", rewrite in English first and do nothing else.
2. **Honest evaluations, no bias.** Say "can be fixed", "can only be narrowed", "cannot be
   fixed by code" precisely; never promise a timeline the method cannot keep (2026-11-30).
3. **The founder tests personally** before a UI-visible milestone closes (journey script).
4. **Never the same model writes and audits** (rule behind workflow step 14).
5. **Never type a signature or an address from memory.** Read it from the record
   (`deploy/devnet-m11.json`, `docs/devnet-m11.md`). A hand-typed signature reached the README
   once and a judge persona caught it; a second one was only caught by link *length* (2026-11-28).
   Check every transaction link on a page by record **and by length** (87–88 base58 chars).
6. **README edits:** assert line and `## ` section counts before and after every change; a
   slice edit once deleted six sections (2026-11-28).
7. **Deck edits:** the live deck is `landing/slides-dev3pack/index.html`. Edit it from a copy
   synced with `origin/main`, and grep the live page for the video links after every deck
   commit; a stale local copy reverted a link twice (2026-11-29).
8. **Only one session in the checkout at a time.** When a worker is active, the director edits
   through a detached worktree (`git worktree add --detach target/wt-<name> origin/main`,
   push `HEAD:main`, remove the worktree).
9. **Reports must state the push state of main and the CI verdict of the pushed head** (workflow
   step 8). Local green is never a substitute (lesson of 2026-11-01).
10. **Site restoration** (workflow step 13): the founder's stack on port 8111 and the demo stack
    on 8112 are protected; the A-takes stack on 8113 is a deliberate deliverable; nothing is
    written to the home directory; Windows caches live on D only.
11. **Deadlines beat polish.** When the clock is close, ship what is verified and say what is
    not; the founder decides, with the trade-off stated in one line.
15. **Long English texts go through one file (founder's rule, 2026-12-09):** the director's message body has drifted into Vietnamese on long code blocks several times. Any long English text for the founder (a kickoff, slide wording, a narration) is written to `target/speak.txt` (ONE file, overwritten each time; the previous content is not kept), read back once to verify it is English, and handed over as a file card with one short English line of prose. Never accumulate such files under `target/` (the folder grows; the founder's D drive carries the VM). Strengthened the same day at the founder's request after two more Vietnamese messages: EVERY substantive answer goes through the file, and the chat carries one short English line pointing at it; no exceptions.
14. **Director pushes (lesson of 2026-12-07):** commit and push to `main` only from a checkout that is ON `main` (assert `git branch --show-current` says so) or from a detached worktree on `origin/main`; never `git push origin HEAD:main` from a checkout that sits on a worker or suite branch, because a suite branch based on main's head fast-forwards main through the whole suite. Before every push to main, run `git log --oneline origin/main..HEAD` and expect exactly the director's own commits. On 2026-12-07 a `HEAD:main` push from the `m11/fix3-suite` checkout put the round-three suite (seven RED sentences) on main for about two minutes; it was undone with four revert commits, never a force-push (main 1420296), and the tree was verified identical to the pre-suite tree apart from this file.
**Before merging `m11/fix3` (Session D4's branch) into main: revert the four reverts first** (`git revert` of 61c7295, 4dfb0bc, cb90475, 1420296), so main carries the suite again and the merge sees the branch's base unchanged; then merge the D4 PR. Never skip this step: merging over the reverts would silently drop the suite.
13. **Disk hygiene (2026-12-06):** the founder's drives run low. Every kickoff carries the line: "Delete what you created and nobody needs before you report: scratch worktrees, mutant build trees, scratch toolchains and target directories, temporary homes, diff and log files outside target/; evidence logs under target/ stay in the tens of megabytes; report the bytes reclaimed." The director checks the repo's own `target/` between sessions (108 GB on 2026-12-06, `target/debug` 96 GB of it) and proposes a clean at a quiet moment, never while a session is building. **Fact (2026-12-08): this machine is a VM whose disk image lives on the founder's D drive (205 GB, 9 GB free that day).** Freeing space inside the VM only helps the D drive after `sudo fstrim -av` in the VM (the founder's password) and a compaction of the image on the host. Tier-A cleanup done 2026-12-08 (subagent + director): SBF caches (target/solana-home/.cache, target/home/.cache: rebuilt at the next SBF build, 15–25 min), ~/.gradle, the npm cache, docker build cache, eight stopped containers, target/rustup-home, target/video/takes and the old cuts: 79.9 GB → 57.9 GB used. Kept: toolchains (cargo-home, solana-4.1.2, pnpm-home, pw-browsers), keys, deploy, video finals, evidence, ~/miniforge3 (the VM's python3), ~/.npm-global (DSH), the running stacks.
12. **Outside contacts:** design happens in public (GitHub discussions/issues), contributions
    come as pull requests under `AGENTS.md`, no access or secrets are shared with strangers,
    and the spec stays with the project (2026-11-29).

## 3. Where the project stands (as of 2026-12-08, main `8261230`, CI green)

- **What Tributary is:** self-hosted AI-key governance (V1, in daily use by the founder's team)
  plus prepaid AI capacity settled on Solana. Framing since 2026-11-28: *prepaid capacity, held
  in an escrow no operator can touch, paid to suppliers by rule, with a receipt for every
  request.* Provider-policy boundary, by policy and by design: no key or granted credit is
  shared or resold; capacity comes from a supplier's own provider accounts; serving unknown
  buyers waits for provider/reseller agreements.
- **On-chain (Solana devnet, all chain-verified by the director on 2026-12-08):** pool program
  `9pEmyxftdRUZV2iw6ZzCNgZz9QygG53i7APNaWcEHvjX`, **the FIXED build since slot 530814831**
  (proposal 14; ELF sha256 f30adef9…, 457,760 bytes; programdata 457,805 bytes; upgrade
  authority = the multisig vault), **migrated since slot 530815097** (proposal 15: Pool 274
  bytes, three legacy roots 248 bytes, counters 0/0/0). 17 instructions (the M11 settlement
  handlers `fund_bond`, `post_root`, `claim`, `challenge`, `resolve_challenge`, `slash_bond`,
  plus `expire_root` and `migrate_v1`; `CHALLENGE_WINDOW_SLOTS = 100`,
  `CLAIM_GRACE_SLOTS = 432_000`). Escrow vault `Dhp3t3vL6crixL1AzmXEFFa1bfMZ4KsaxEaSyZjFYksd`
  holds 250,960 micro-USDC (100,000 of it reserved for the operator's unclaimed leaf); bond
  vault `DoyipWb8ZqbaAgarN2Qdhp2tu9HbUNPVM1eHDtP548cG` holds 399,040. Squads 2-of-2 multisig
  `GuSeFfFkdKtjkubeLUEeBHW5pfHSJctGnz8AFk7xrCk5` (vault
  `BhLQqw5rkr3otQoXvJSRjiaNHTgdcgXVkqXv8mwEhhJq`; next proposal index **17**; both member
  keys the founder's). **The first multi-leaf root** (window 1796731218, three leaves of
  100,000, leaf_count 3) paid leaf 0 through the direct door and leaf 1 through the assisted
  door after a rogue challenge ruled stands (proposal 16); **A-068's phantom-index attack
  was refused on devnet with InvalidProof** (slot 530816056). Not yet run there: `expire_root`,
  the two authority rotations. The rule "no multi-leaf root on any network" is retired.
  Records: `deploy/devnet-m11.json`, `docs/devnet-m11.md` Parts 1–5. Keys are gitignored
  under `target/m8-keys/` and `target/m11-keys/` and are never printed. Upgrade procedure
  (R15, A-091): two proposals back to back with a simulation between; the window is fail-closed.
- **Tests:** 38 doctrine sentences in `programs/pool/tests/m11_doctrine.rs` (written before the
  code, doctrine-suite mode), the audit file `programs/pool/tests/m11_audit_c.rs` with 23
  retired PoCs mapped to their sentences; the audit loop ran four adversarial rounds
  (A-068 HIGH fixed; A-069 to A-091 fixed or recorded) and the design is frozen until Demo
  Day. CI has five jobs on push to `main`.
- **Hackathon:** Dev3pack × DSUC Build Station (Da Nang, 27–29 Nov 2026) submitted on Sunday
  29 Nov. A Solana-hackathon judge persona scored the README **8/10** on `523e329` after a
  4→5→6→7→8 climb; its one remaining ask was real multi-leaf Merkle proofs from a live settle
  run. Pitch video (2:55, captions): https://youtu.be/kILn3WWyJtI. Demo (1:35):
  https://youtu.be/PArKVs8KR2Y. Landing and deck: https://tributary-landing-woad.vercel.app
  and `/slides-dev3pack/`; a second deck route `/slides-sctv/` (2026-12-03, same slides, its own title kicker; the founder to define the SCTV label). A deck route is three files: `index.html`, `architecture.png`, `qr-demo.png` (the first clone of slides-sctv forgot the QR; the live page showed a broken image, 2026-12-03). Both decks are **12 slides** since 2026-12-05 (a title-only 'Who it is for' slide sits after 'See it work'; its narration is c2-s7b in the runbook). They were 11 slides from 2026-12-03: the architecture diagram is its own slide after solution 2, with the spoken line c2-s5b in the runbook; GitHub Pages mirror under `landing/`. Logo and banner sources:
  `target/video/submission/` (not tracked).
- **January 2027, two programs at once:** (1) Superteam VN Build Station Winter Challenge,
  1 Dec 2026 – 16 Jan 2027, Demo Day in person on 16 Jan (registered). (2) **The Bridge**,
  Dev3pack's accelerator for first-time and underrepresented founders on Solana: on 2 Dec the
  founder was invited as a **top-two VN team** (fast track, start in January, eight weeks).
  The two run concurrently. One roadmap serves both: the audit and M10 before Demo Day, then
  R1/R2 and the written mainnet-readiness path through the rest of the Bridge. The founder's
  weekly hours decide how much of R1/R2 lands before 16 Jan.
- **Contacts:** Liam, the founder's Dev3pack mentor (advice below). Chaintail Labs
  (`@mcorrig4`, `@chaintail`, `@claude-do` on GitHub): a Solana professional who asked the
  oracle question and offered help with on-chain proof verification; the design thread is
  https://github.com/Phat1911/Tributary/discussions/5 (Discussions were enabled for it).

## 4. What is wrong, what is missing, what is right (the assessment of 2026-11-30)

Sources: the oracle question from Chaintail Labs; the design suggestions from Liam (role
split, privacy layer, the token question, "are you continuing?"); the judge persona's
remaining ask; the director's own reading. The founder called this advice gold; treat it as
the roadmap's anchor.

**Wrong today (would not survive a real user)**

| # | Weakness | Fix or narrowing | Kind |
|---|---|---|---|
| W1 | The program trusts the meter. Inference is off-chain, the gateway is the operator's, and the root commits payouts, not the usage rows, so an operator can restate what it metered. | R1: commit the hash of the usage rows with the root. R2: signed per-request receipts (request id, usage, price, key id). R4: an attested gateway (TEE) or a second gateway sampling requests. R5 later: verifiable inference per provider. End state is "checkable and costly to lie", never trustless. | Narrow only |
| W2 | The challenge window is a constant: 100 slots, about 40 s. Nobody can challenge in time. | A per-deployment parameter (days for real money) plus a watcher that tells depositors a root posted. | Fixable + operational |
| W3 | A challenge's evidence is a 32-byte hash; no evidence package is defined, so a multisig cannot rule on what it cannot read. | Define the package: which logs, how hashed, how a verifier checks them, what the multisig reads. | Fixable |
| W4 | On devnet one party holds every role: gateway, operator, both multisig keys. The mechanics ran; the independence did not. | Independent multisig members (2-of-3) and a gateway the supplier does not run. | Human, not code |
| W5 | (Ruled 2026-12-10, D50: prepayment is wallet-only; the custodial step is retired, so the operator-held window is gone by construction.) What remains: the program cannot tell whose key paid, and nothing yet stops the backend from serving before the prepayment exists or from signing a prepayment for a key that is not the renter's own. | M10 (wallet only): the backend door that co-signs only a renter's own `prepay_renter`, marks the balance spendable only on the on-chain record, and the end-to-end journey on devnet with receipts. | Fixable; still the largest open piece |
| W6 | The operator reports token counts the buyer cannot independently check today; the gateway's own estimate (chars/4 + completion cap) is a reserve guard, not evidence. | **R7, buyer-side recount (founder's idea, 2026-12-03):** the buyer holds both texts, and a tokenizer is deterministic, so the buyer recomputes prompt and completion tokens from the request and the response with the model's public tokenizer and compares with the reported usage. Receipts (R2) carry the tokenizer id and retry flags; a disclosed margin covers framing and any prepended system prompt; reasoning models' hidden tokens are excluded and marked. The challenge evidence package (W3) becomes receipts + recount + tokenizer id, verified mechanically by the multisig. Heuristic fallback (chars/4) where no tokenizer is public, marked as such. Place right after R2. |
| W6b | On-chain, nobody can recompute a token count today, so a dispute needs a human ruling even when the evidence is mechanical. | **R8, provable recount (founder's idea, 2026-12-03): the on-chain form of R7.** Not the tokenizer itself on-chain (a transaction carries ~1,230 bytes; BPE over a real prompt exceeds the compute budget) but a verifier for an off-chain zero-knowledge proof that "text with hash H under tokenizer T is N tokens", produced only when a request is disputed. Needs per-request request/response commitments in receipts, a committed vocabulary hash per model, the circuit, and the verifier (~200–300k CU). Turns this class of lie into an automatic, rule-based ruling; reasoning tokens and retries stay outside. The concrete item to bring to Chaintail Labs. First step: time one proof for one 2,000-token request. |
| W6c | R4 was one item; the founder's question ("if R4 is possible, is R5 needed?") split it. | **R4a (now, cheap):** the gateway counts tokens itself with the model's public tokenizer, records model id and tokenizer id on every row, and reports that count rather than relaying the provider's usage field (kept alongside for reconciliation). Makes the reported count reproducible by the buyer today. **R4b (months):** the attested enclave around that code. **R5 stays** for what R4 cannot reach: model identity behind a URL, a rewritten upstream on a supplier's own server, hidden reasoning tokens (visible to nobody), and the automatic ruling without a multisig. One line: R4 makes the gateway's counting honest and checkable; R5 makes the model run provable. |
| W7 | The pool can rewrite the model's answer (truncate, substitute, edit): the gateway sits between buyer and provider. | R4 (attested gateway forwards verbatim; or a second gateway sampling), canaries (fixed prompts, known answers, published on a schedule), R5 for open weights. For closed providers the buyer cannot prove it today; said so in the README and the landing. |
| W8 | The pool can serve a cheaper model under a premium name and charge the premium rate. | **Corrected 2026-12-03 (founder):** the recount (R7) checks the count, not the model; the operator writes the receipt, so a swap that recounts under the claimed tokenizer is invisible. What narrows it: R4b with in-enclave TLS (the request provably reached the AI provider's real endpoint; what runs behind it is the provider's word), canaries (crude swaps), R5 for open weights on the supplier's own machine (commits to the weights; the only full answer), audit rights over per-model logs in every provider agreement. Receipts still carry model id and tokenizer id, for the count check, not for identity. |

**The founder's rulings on the SAT-3 findings (2026-12-05; agreed in full; Session A2 encodes them as tests 13–22):**

| Ruling | Decision |
|---|---|
| R1 (A-069) | A pause halts post_root, both claim doors, prepay, refund and fund_bond with Paused; challenge, resolve_challenge and slash_bond stay usable during a pause. |
| R2 (A-070) | post_root refuses when the bond is below the root's declared total, and refuses a zero bond. The window length becomes a parameter before any mainnet use. |
| R3 (A-071) | A RootStands ruling unfreezes but does not waive the window; the challenger is recorded and the backend may not challenge its own root. |
| R4 (A-072) | A root's unpaid declared total is reserved against refunds until paid or ruled false. |
| R5 (A-073) | One challenge per challenger per root; after a stands ruling a second challenge refuses; no challenge expiry. |
| R6 (A-074) | At ruling time the victim may not be the backend and must own a USDC account on the pool's mint; a stuck ProvenFalse root gets no new instruction yet (follow-up). |
| Pure fixes | A-068 leaf count on the root and a consumed-index check; A-075 slash against the live bond net of ruled amounts; A-076 zero checks; A-077 the two pins into the suite. |
| R7 (A-083, agreed 2026-12-06) | (a) A root's unpaid remainder lapses: after the effective window end plus CLAIM_GRACE_SLOTS a permissionless expire_root releases it to the refundable pool, and later claims refuse with RootExpired. (b) A new root may not exceed the vault minus the live reservation (ReservedByRoot), and live promises may not exceed the bond (BondBelowRoot). |
| R8 (A-081, agreed 2026-12-06) | A pause freezes the challenge window: effective end = posted_at + window + (total_paused_slots − root.paused_before). Challenge, claim, lapse and expiry all use it. |
| R9 (A-078, agreed 2026-12-06) | One challenge per challenger per root: a stands ruling creates a ruled-challenger marker; the same key's next challenge on that root refuses with ChallengeAlreadyRuled. |
| R10 (A-085, agreed 2026-12-06) | The per-challenger marker account is dropped. The root keeps its last-ruled-challenger field and gains one byte, ruled_rounds: each stands ruling increments it; at three the root is final and every further challenge refuses with ChallengeAlreadyRuled, whoever signs it. (The 33-byte array was considered and declined: exactness is not needed, the cap is.) |
| R11 (A-086, agreed 2026-12-06) | One clock for every reader: the effective end counts the pause in progress as well as completed pauses; expire_root refuses Paused; nothing lapses during a pause. |
| R12 (C3 item X, agreed 2026-12-06) | A stands ruling extends the root's lapse by the slots its challenge was pending (the root records challenged_at). |
| R13 (C3 item Y, agreed 2026-12-06) | A root leaves the live set when fully paid: live_declared releases its declared total the moment paid_out reaches total_payout. |
| R14 (A-090, agreed 2026-12-08 by proceeding with the fix) | A Challenged legacy root is migrated with challenged_at = the migration slot, so its stands ruling lands and its lapse extension counts from the upgrade. Runbook: rule every pending challenge before an upgrade when possible. |
| R15 (A-091, director ruling 2026-12-08, founder agreed) | An upgrade and its migration are two proposals executed back to back, never one transaction: Solana refuses to call a program in the transaction that upgrades it. Sequence: upgrade (14) → simulate the migration against the live new program → migrate (15). The window between is fail-closed (every instruction refuses with AccountDidNotDeserialize; no funds move); for mainnet, create and approve both in advance and execute back to back at a quiet time. |
| Pure fixes, round three | migrate_v1 refuses a duplicated root and its rerun migrates legacy-size roots and skips final-size ones (resumable); a no-op pause or resume emits no event; C3's three pins become sentences; the ops scripts learn expire_root and migrate_v1 and the one clock. |

**Missing, on the roadmap:** multi-leaf Merkle proofs from a live settle run (SAT-2d kickoff in
the runbook §4i); mainnet parameters (real USDC escrow, fee, window); authority rotations and
a direct-door claim against a slashed root, neither ever run on devnet; the adversarial audit
of the settlement code (SAT-3, never run); the ruled fixes A-061 and A-062.

**Supply, the weakness that matters most (added 2026-12-02; a judge called the project's feasibility
low because no supplier exists; a tough-host drill the same day confirmed it):**

| Step | What | Done when |
|---|---|---|
| S1 | Supplier #1 is the founder: an open-weight model (Qwen/Llama via vLLM or Ollama) behind an OpenAI-compatible endpoint on hardware he controls. No provider to violate. | The gateway routes to it, meters it, and the settlement screen shows his supplier balance. Depends on M10. |
| S2 | Buyer #1 is someone else: a classmate's agent that prepays devnet USDC with its own key and is served by S1. | Prepayment, served requests, root and claim all linked on devnet; the README's "one key in both roles" limit is removed. |
| S3 | **Demand before supply, in this order:** the founder's own team (real spend, really saved, today, by moving open-weight workloads onto the pool), then the cohort (student teams building agents need capped capacity), then a supplier who sees that volume. | A cohort team buys; a second team with a GPU supplies; the founder operates only: buyer, supplier and operator are three different people, on devnet, before Demo Day (16 Jan). Report it as kept or missed. |
| S4 | Terms before promises: read the terms of five inference providers, record the exact clause for each in the repo, ask three for a prepaid rate below list. Never quote a clause that has not been read. | A quote from an email on Demo Day, or the honest statement that none came. |
| S5 | The supplier value proposition (the cost math): committed prepaid demand without holding float; suppliers that cannot be listed on a router (the gate is SUPPLY: OpenRouter's intake needs an NDA, a security questionnaire and monthly invoicing; NOT the buyer's payment: OpenRouter accepts cards, AliPay and USDC, 5% crypto fee); billing never built; bounded spend for agents. Not for OpenAI: their terms forbid resale. For mid-size inference companies and GPU owners whose terms allow building on their API. | The proof is one supplier offering a lower prepaid rate through Tributary than its pay-as-you-go price. Real money only after the mainnet gate. |


**Two items the second tough-host drill added (2026-12-03; scores 6/5/5/7, overall 5: "your answers are better than your facts")**

| Item | What | Why it matters |
|---|---|---|
| T1 | **The liar test.** An end-to-end staged lie, as a test or a devnet run: the operator posts a false root; the victim's own log becomes a challenge that freezes the root; a multisig the operator does not hold rules it false and slashes the bond. No test so far had a liar in it. | Until it exists, the challenge window and the bond are mechanics, not protection. The three-people transaction (S3) is its devnet form. |
| P1 | **Policy in code.** The provider-terms line (no prepaid stranger reaches a provider endpoint without an agreement on file) is in the README, not the program. Make the gateway enforce it: a supplier's upstream is tagged open-weight or agreement-backed, with the agreement recorded, and prepaid renters are routed only to tagged capacity. | A line in a README protects nobody; the host's sharpest point. |

**What the host wanted to hear, in the past tense:** "A supplier I do not control served a buyer I have never met, and the only key I held was the operator's." Every item above exists to make that sentence true.

**The honest line for judges:** the team's own saving comes from self-hosting and needs no chain; the chain earns its place when the seats are different people and the money is real; until then it is a rehearsal with receipts.

**Right, do not change:** the escrow rules (only the program moves it, caps at declared total and
vault balance, refunds only to the renter who prepaid), the operator bond, no token (rule 9;
unit is USDC; gateway operators can earn a share of the settlement fee), chain-optional UX with
prepaid balances funded from the renter's own wallet into the escrow (D50; rule 10 as amended), and the provider-policy boundary.

**Order:** the audit first (kickoff SAT-3, revised 2026-12-05, in the runbook §4h': four-hour box, PoCs in `programs/pool/tests/m11_audit_c.rs`, ids from A-068, attacks J–L added) (it may add to this list and reorder it), then A-061/A-062, then R1
and R2, then M10, then the window parameter and the evidence package, with an independent
multisig as soon as real people exist to hold it. Verifiable inference is a research watch.

## 5. How to write a kickoff (the director's main artifact)

A kickoff is a complete, self-contained prompt for a fresh session that shares nothing with
this one. It contains, in this order: the **persona** the worker adopts; the **scope** (one
milestone, restated with its SPEC "done when"); **read first** (exact files, in full for the
small high-signal ones); the **toolchain** (below); **the goal as numbered steps**; **rules**
(cite AGENTS rules and workflow steps; never weaken a test; devnet only; stop and report if the
program refuses what the doctrine allows); **site restoration**; a **time-box**; **done when**;
and, in doctrine-suite mode, the **DOCTRINE INVARIANTS block** (numbered sentences that become
test names). Templates for every past kickoff are in the untracked runbook §4; the pattern is
visible in `PLAN.md`'s milestone log.

**Verification depth (non-negotiable):** read Session A's suite, Session C's PoCs and Session
D's fixes in full before accepting any report about them; verify chain claims by RPC yourself;
run the README's judge commands yourself.

## 6. Environment facts a director needs

- **Local toolchain, nothing in home** (each line separate):
  `export CARGO_HOME="$PWD/target/cargo-home"`,
  `export RUSTUP_HOME="$PWD/target/cargo-home/rustup"`,
  `export PATH="$PWD/target/solana-4.1.2/bin:$PWD/target/cargo-home/bin:$PATH"`.
  SBF build: `cd programs/pool && HOME="$PWD/../../target/home" cargo-build-sbf --arch v3`
  (only for that command; it crashes the headless browser). Tests load `target/deploy/pool.so`:
  **rebuild before every test run** (a stale ELF was loaded once). Anchor CLI is not installed;
  the IDL was generated by a session through a scratch workspace.
- **Docker stacks:** 8111 the founder's (protected), 8112 the demo (protected), 8113 the
  A-takes stack (deliverable). Workers touch 8113 only when a kickoff says so.
- **Video pipeline (if needed again):** ffmpeg; headless Chromium at
  `target/pw-browsers/chromium_headless_shell-1194/chrome-linux/headless_shell` (flags in the
  runbook); slides rendered from the deck with `?clean=1#/N`; captions via
  `target/video/captions.py`; `zoompan` needs a single input frame; read durations from the
  timeline JSON of the clip in use, never from an older one.
- **GitHub:** `gh` is authenticated as the founder. `gh api graphql` takes raw strings with
  `-f`; `createDiscussion` uses `categoryId`, `updateDiscussion` uses `discussionId`; read the
  live page after posting. The Pages workflow triggers only on `landing/` changes; never
  re-run its failed deploy job (it stacks duplicate artifacts); start a fresh run instead.

## 6b. The model roster (who may run what)

Rule behind it: never the same model writes and audits (AGENTS.md, workflow step 14). The founder chooses the model per session; the director records which model did what.

| Model | Known here from | Fit |
|---|---|---|
| Kimi K3.1-Pro | wrote M11-B (the settlement implementation) and ran the SAT-2c slash session (precise, honest, clean English) | workers on code-heavy milestones; a director candidate (passed the slash session's discipline); **never the auditor of M11-B** |
| GLM-5.4 | the founding director; strong on code-adjacent writing; its prose drifted into Vietnamese three times on 2026-11-30 | director; kickoff writing; reviewing suites; may audit M11-B (different family from Kimi); keep its chat short |
| DeepSeek V4.1 Flash | the harness's own family; a speed tier | workers on mechanical milestones; the judge persona that re-reads documents; not the director (depth over speed for verification) |
| MiniMax M4 | released 2026-12-03 (MiniMax); 2.74T total / 66B active MoE; natively multimodal; 1M context; $0.80/$3.10 per M; open weights promised, API only. Vendor-reported: leads Chinese open models on most rows, 25–31 points behind the closed frontier on long-horizon coding; Artificial Analysis: intelligence 47, slow first token, the most verbose tier. **Tested here, Session A4 (2026-12-06, suite author): passed.** Precise sentences, RED for the right reasons with legacy-shape probes, the replaced sentences kept as history, four open doctrine questions escalated instead of guessed, terse when told, disk hygiene honored and quantified. | Use for suite and review work (and multimodal review of screenshots). Not for: time-boxed interactive drills (slow first token) or anything that must stay short without an explicit instruction to be terse. Still untested on implementation and on long toolchains. |

## 7. Handoff log

| Date | From → to | Note |
|---|---|---|
| 2026-11-30 | Founding director (glm-5.4 via DeepSeek Harness) → next | File created at the founder's request after the Dev3pack submission and the design conversation with Liam and Chaintail Labs. State: `main` `e6bda7a`, CI green, roadmap in §4. |
| 2026-11-30 | Second director session opened by the founder; the first stays active | Reason: the first director's prose drifted into Vietnamese repeatedly (standing instruction 1). Coordination rule while two directors exist: **only one session edits the checkout at a time** — ask the founder which session is active before any edit, build or commit; the other reads, plans and writes kickoffs, and commits only through a detached worktree after that confirmation. |
| 2026-12-02 | State change (first director writes) | The founder was invited to The Bridge accelerator as a top-two VN team (fast track, January, eight weeks), concurrent with the Winter Challenge (Demo Day 16 Jan). §3 updated; §4 order unchanged: audit and M10 first, R1/R2 and the mainnet-readiness path after. |
| 2026-12-02 | Drill (first director) | A tough-host role-play (subagent) attacked supply. Outcome: S1–S5 added to §4; the Demo Day target is now one devnet transaction with buyer, supplier and operator as three different people; terms of five providers to be read and recorded before any claim. |
| 2026-12-03 | Drill 2 (first director) | Four judged questions (token, oracle, supplier, policy): 6/5/5/7, overall 5. Added T1 (the liar test) and P1 (policy in code) to §4. README/landing update of the four answers is drafted and awaits the founder's agreement. |
| 2026-12-03 | Design note (first director) | R7 buyer-side recount added (§4, W6): the founder's idea that a buyer can recount both sides of a request with the public tokenizer, turning "reported usage far above the buyer's own count" into mechanically verifiable evidence. |
| 2026-12-03 | Deck (first director) | Solution slides 4–5 now name the supplier; go-to-market slide carries 'And who is the first supplier, if no AI provider has joined?'; new route /slides-sctv/. Narration line c3-s7b added to the scenario (runbook §5i); the Dev3pack video stays as submitted. |
| 2026-12-05 | Drill 3 (first director) | The Winter Challenge scenario, judged by a fresh tough host: 24/50 → 32/50 (honesty 9/10). Verdict: an honest engineer with a working mechanism and no market yet. Final script and Q&A prep in the runbook §5k; slide 8 retitled 'For the pairs where the card path fails.' The problem is a hypothesis until the cohort pair (S3) runs. |
| 2026-12-05 | Evidence (first director) | OpenRouter's public pages now anchor the problem: 15M+ developers, 100+ providers (so the category is real); its provider intake (company email, NDA, security review, monthly invoicing) documents that a one-GPU lab cannot list; its FAQ documents that the deposit is the operator's (24-hour refund window, never in crypto, may expire after a year). Judge re-score with these: 37/50, honesty 9. Lesson: the judge fetched the pages and found two of my numbers wrong (10M/80+ were stale; 'ten trillion' was mine) — always quote a number from the page you fetched, with its date. **Corrected 2026-12-07 (drill 4):** the same FAQ says "We accept all major credit cards, AliPay and cryptocurrency payments in USDC" (5% crypto fee, never refundable): so the buyer's payment is NOT the gate; a USDC-holding buyer can pay OpenRouter today. The gate is supply. Never use the cardless-buyer framing. |
| 2026-12-05 | Demand, stated honestly (first director; founder's clause, checked against sources) | The escrow demand is unproven and blurred, but not absent: it is vocal at the margin (credit expiry, 24-hour refund window, suspensions), revealed as a preference (BYOK, 72 of 92 providers), and blocked upstream because no router lets a stranger supply. Added to README ('Is the demand for an escrow proven?'), the landing FAQ, and slide 8's narration. The second trade remains the proof. |
| 2026-12-05 | SAT-3 DONE (first director verifies) | Audit merged by PR #6 (main 5ee7181): 10 findings with PoCs, A-068 HIGH (Merkle index binding; in the devnet bytes; not exploitable so far only because every root had one leaf). Director read all 2,664 lines of the PoC file and checked each finding against the source. README discloses it under 'Security and known limits'. NEXT, in order: the founder's rulings on the doctrine questions (A-069 pause scope, A-070 bond ≥ total, A-071 stands-waiver and self-challenge, A-072 refund reservation, A-073 challenger cost, A-074 victim validation), then Session A2 (the sentences as failing tests, plus the two A-077 pins moved into the doctrine suite), then Session D on Kimi (the auditor was GLM), then Session C2. Rule until fixed: no multi-leaf root on any network. |
| 2026-12-06 | SAT-3 loop closed for A-068..A-077 (first director verifies) | A2 (Kimi) wrote sentences 13–22; D (Kimi) implemented to green at cc49476 with the two authorized test-file edits; C2 (GLM) re-attacked at 6a5a881: the fixes hold, seven new findings A-078..A-084 (3 med, 4 low) with PoCs. Merged by PR #9 (main 2e6d907), CI green. Director read both PoC files in full (2,664 + 1,960 lines). SPEC D46 records the six rulings. OPEN: doctrine questions A-078 (one challenge per challenger: marker PDA or restate), A-081 (pause and the clock: freeze windows via a pause offset, or a runbook rule), A-083 (unclaimed remainder: a lapse after the window plus netting at posting); pure fixes A-079 (leaf_count in RootPosted), A-080 (two pins into the suite), A-082 (on-curve victim), A-084 (migration instruction: realloc Pool and live roots, set counters from the roots, leaf_count from the operator; admin-gated, idempotent). GATE: no devnet upgrade before A-084. Devnet still runs the pre-fix ELF: no multi-leaf root anywhere. |
| 2026-12-06 | SAT-3 round two implemented (first director verifies) | A3/A3b (Kimi): sentences 23–30, amended at the GO gate (third Pool counter live_declared; grace 432,000 slots; two event contracts). D2 (Kimi): fixes at fd41896 (leaf_count in RootPosted, on-curve victim, ruled-challenger marker, pause-frozen effective window, expire_root, unreserved-vault and aggregate-bond limits, migrate_v1 234/219→274/231). SPEC D47. Merged by PR #11 (main 8a6d64d), CI green. Director read the A3 suite (1,220 lines), the A3b diff and the D2 diff (834 lines). OPEN: the C3 re-attack (kickoff in the runbook; it must weigh live_declared on a fully paid root and the pre-funded marker PDA); then the devnet session: migrate_v1 on the real Pool and the three terminal roots (leaf_count 1 each, from the records), the multisig upgrade, fresh receipts. Devnet still pre-fix: no multi-leaf root anywhere. |
| 2026-12-06 | C3 re-attack merged (first director verifies) | PR #12, main 964d3f9, CI green. Four findings: A-085 MED (a pre-funded marker PDA makes a stands ruling impossible: the per-challenger PDA design is griefable), A-086 MED (R8 froze the window end, not the lapse clock: a root can be expired during a long pause before its depositors could claim; the challenge window closes and re-opens around a pause because total_paused_slots is only updated at resume), A-087 LOW (migrate_v1 trusts its root list: duplicates strand money; an omitted root is bricked), A-088 MED (three D2 mutants pass the suite; pins written). Y ruled an observation: a fully paid root keeps bond capacity for 48 h after its last leaf; a daily-window operator bonds three window totals. Disk-hygiene rule added (AGENTS step 13, standing instruction 13). |
| 2026-12-07 | Session A4 at the GO gate (first director verifies) | MiniMax M4 wrote sentences 26–33 and the three C3 pins as 34–36 on m11/fix3-suite (c4d38d7): accepted with three amendments (A4b): R13 reaches the migration (live_declared 9 then 4; the bond leg posts 6 and 7); sentence 26 regains its late-challenge leg with the window checked before the rounds; SEED_RULED is removed by D4, which may give the audit file its own seed constant (mechanical only). The builders: public ones reverted to the R10 shape; a private legacy R9 wrapper keeps 1–25, 29, 34–36 green on main until D4 switches them (authorized). Duplicate root in migrate_v1: ConstraintRaw. Rulings R10–R13 recorded above. NEXT: A4b, then D4 (Kimi), then C4 (GLM), then the design freezes and the devnet session runs. |
| 2026-12-07 | GO gate closed for round three (first director) | A4b (MiniMax M4) amended sentences 26 and 30 as ruled; verified by diff. The suite on m11/fix3-suite at 29977f7 (suite 350e9d5) is D4's spec: 36 sentences, 26–33 RED by design. D4 kickoff handed to the founder (Kimi, fresh session, 5-hour box). After D4: C4 (GLM), then the design freezes and the devnet session runs. |
| 2026-12-07 | Director error on main, corrected (first director) | A `HEAD:main` push from the suite checkout fast-forwarded main through the A4 and A4b suite commits (RED by design). Undone with four reverts (61c7295, 4dfb0bc, cb90475, 1420296; main 1420296); tree verified identical to fbf72bb apart from DIRECTOR.md. Standing instruction 14 added. BEFORE MERGING m11/fix3: revert the four reverts on main first. The suite branch m11/fix3-suite (29977f7) and the D4 kickoff are unaffected. |
| 2026-12-07 | Drill 4 (first director): 'Web2 solved it / Grab' | A fresh tough host scored the Web2 question 27/50 (clarity 7, honesty 8, evidence 2, counter-example 5, close 5), down from 37: the cardless-buyer premise is false (OpenRouter takes USDC), and 'no window and no ticket' outran the README (a posted root reserves its total; a challenge needs the window and the multisig rules; today both keys are the founder's). What survives: the SUPPLIER gate (intake: NDA, security questionnaire, monthly invoicing, company email); the oracle problem stated plainly (tokens: a buyer-side recount with a public tokenizer, R4a, next gateway item; model identity: not provable today; R5 open). The host's one change: run the second trade for real with a non-founder ruler and a disputed root, receipt by receipt. Deck fixes pending the founder's ok: slide 8's tagline, and slide 11 replaced by 'Why use Tributary when OpenRouter is already performing well?'. |
| 2026-12-07 | Drill 4b (first director): the same question, restructured | 31/50 (clarity 8, honesty 9, evidence 3, counter-example 5, close 6): the structural fixes (open on the fact that holds; one concession then stand; README-only sentences; a dated sequence; end with the ask; flip Grab early) bought +4 without new evidence; the rest is evidence only. TWO CATCHES THAT CHANGE THINGS: (1) the multisig ask was wrong by arithmetic: one added member beside two founder keys is still the founder (2-of-3 quorum); a ruler who can outvote the founder needs ONE founder key and TWO outside keys (W4 restated: 1-of-mine + 2-of-theirs, or two outside members); (2) the model spot check forks: public weights need no lab, a private fine-tune's reference comes from the accused; the pitch must carry that limit. The host's one change: show ONE trade (a named unlistable lab, a named buyer team, a real small prepayment, a dispute the buyer raises, ruled by signers who can outvote the founder). |
| 2026-12-07 | Deck edited on the founder's ok (first director) | Both routes (landing/slides-dev3pack, landing/slides-sctv): slide 8 now 'For the pairs where the supplier can't be listed.'; slide 11 ('Why now') replaced by a title-only slide 'Why use Tributary when OpenRouter is already performing well?' main 8ca53cc; Pages deploy success (run 47794370297); verified live on vercel and github.io (new title 1, gate 1, 'Why now' 0). Scenario v6 (twelve lines, the five Q&A safe answers) is in the runbook §5m; §5k superseded. Video: re-render s08 and s11 before the next assembly. |
| 2026-12-07 | D4 read in full; R12's storage refused; A4c done (first director) | D4 (Kimi) implemented sentences 26–33 green on m11/fix3 (83e0597, CI green) but stored R12's extension by borrowing three fields (paused_before decreased per ruling, challenged_at = extension+1, ruled_slash as scratch, cancelled inside the one clock). Not merged: one meaning per field is doctrine. Ruling: a real field lapse_extension: i64 at offset 240; root 248 bytes. A4c (MiniMax M4) amended sentences 26, 27, 30, 31, 36 and added sentence 37 (one meaning per field) on m11/fix3-suite-b (218c8b3), verified by diff. NEXT: D4b (same Kimi session: the field, the encoding removed, merge the suite branch for CI), then C4 (GLM), then merge (revert the four reverts first), then the devnet session. Supply chain: serde_json 1.0.157 (A-089). |
| 2026-12-08 | D4b verified; C4 re-attack read (first director) | D4b (lapse_extension field, 248-byte root) CI green at 0cd55eb; the hand-applied IDL checked structurally (a true regeneration is the devnet session's first gate). C4 (GLM) on m11/audit-c4 (5064974, CI green): A-090 MED (a Challenged legacy root migrated with challenged_at = 0 loses its stands ruling: only FALSE lands); all else clean; 22 mappings verified. R14 proposed: stamp challenged_at = the migration slot. NEXT: A4d (sentence 38) + D4c (one line), then the design freezes; then the merge chore (revert the four reverts on main first; merge m11/fix3 and m11/audit-c4; README 17 instructions / 38 sentences; drop the audit-branch CI triggers); then the devnet session (anchor build regenerates the IDL: diff and commit; migrate_v1 over the Pool and every legacy root from the records; the multisig upgrade; fresh receipts). |
| 2026-12-08 | Round three merged; the design frozen (first director) | A4d (sentence 38) + D4c (challenged_at = the migration slot; CI green at 904cfa7). Merge chore on main: the four reverts reverted (PLAN.md conflict resolved, both kept), m11/fix3 and m11/audit-c4 merged (AUDIT: fix3's and C4's statuses kept, A-089 before A-090), the A-090 PoC retired with its mapping to sentence 38 (its own commit), A-090 marked fixed, README's audit section rewritten (four rounds, 38 sentences, frozen), CI trigger main only. Pool tests on merged main: doctrine 38/38, audit 32 green / 23 ignored. NEXT: the devnet session (kickoff in the runbook): anchor build regenerates the IDL (diff and commit), migrate_v1 over the real Pool and every legacy root from the records, the multisig upgrade (proposal 14), fresh receipts, then the README's 'no multi-leaf root' rule retires. |
| 2026-12-08 | Long Tail hackathon + the spend guard (first director) | The founder entered Tributary in CoinGecko/Superteam's Long Tail (1–15 Dec; AI Agents track; existing projects need a new feature built after 1 Dec that uses CoinGecko data and Solana; the form is editable until the deadline; an accidental early submit stands until updated). Agreed feature, registered as MILESTONE M15 (the spend guard; M12–M14 are operator registry, routing, track-record explorer), built by Session SG1: the gateway fetches CoinGecko's USDC/USD and SOL/USD as ppm integers, refuses the custodial prepay and the settle run while USDC is more than 0.5% off its peg (typed errors PegDrift, PriceUnavailable; SPEND_GUARD_MODE enforce/override with every row stamped), stamps every prepayment and settle run with the price, time and source, and shows one dashboard line and one warning. Limits stated in the README: off-chain, operator doors only, a threshold not a promise. Kickoff in the runbook §4p and target/kickoff-spend-guard.txt (it adds M15 to SPEC §14 with its done-when, D49, and ticks the box at implementation); paste after U1 reports. ORDER: M15 is built out of the roadmap's order by the founder's explicit decision (workflow step 7's exception, one deadline); after U1 the roadmap resumes with M10, then M12; the tracker line says so. Lesson: a new feature is a milestone in SPEC §14 first, a kickoff second. U1 (Kimi) stopped correctly at Step 1: the multisig vault held 0 lamports; the founder funds it (0.2 SOL) and the extension payer; preflight otherwise matched the records (three legacy roots, ELF 457,760 B > program area, extension required). |
| 2026-12-08 | Video: real screens + synthesized voice (first director) | The founder chose a synthesized narration for the Winter Challenge video with the rule that every screen shown is real (live dashboard, real devnet transactions); voice chosen by ear: en-US-AndrewNeural via edge-tts (client under target/pylib, no home writes; four samples produced, each generated in 1–2 s). Plan and pipeline in the runbook §5n; production after U1's receipts exist. |
| 2026-12-08 | U1 stopped safely at proposal 14 (first director) | Gate 0 passed (IDL regenerated, identical; Anchor.toml one-member workspace + idl-build feature). Buffer written with the vault as authority; programdata extended +65,536 B (now 479,853 B); preflight matched the records; vault funded (5 SOL). The atomic [upgrade, migrate_v1] transaction is impossible (A-091: 'Program is not deployed' on instruction 1), so no proposal was created. The director's atomicity requirement was wrong. R15 proposed (two proposals back to back with a simulation between); continuation prompt given to the founder. U1's branch m11/devnet-upgrade (76654e9), CI green; target/ cleaned to ~16 GB. |
| 2026-12-08 | THE FIXED PROGRAM IS ON DEVNET; the first multi-leaf root paid (first director verifies) | U1 (Kimi) under R15: proposal 14 upgrade (slot 530814831), proposal 15 migration (530815097; counters 0/0/0), the first three-leaf root 1796731218 (direct and assisted claims, rogue challenge, proposal 16 stands; lapse_extension 161 read back), the A-068 phantom-index refusal with InvalidProof (slot 530816056). Director verified all 22 signatures by public RPC at their recorded slots, the Pool at 274 bytes, the root at 248, programdata's last deploy slot and the vault as authority. Merged by merge commit 8261230 (branch m11/devnet-upgrade, CI green at 5ff4458); CI trigger back to main only. README: the pre-fix paragraph replaced by the devnet receipts; the one-leaf rule retired. Honest limits kept: every key is the founder's; a dispute between strangers has not happened; expire_root not yet run. NEXT: SG1 (M15, the spend guard), then the Long Tail demo video (real screens, Andrew's voice), the Winter Challenge video v6. |
| 2026-12-08 | VM disk: Tier-A cleanup (first director, subagent disk-cleanup) | 22 GB freed inside the VM (79.9 → 57.9 GB used); the two items outside the repo were deleted by the director with the founder's approval. Pending on the founder: `sudo fstrim -av`, then compaction of the VM image on the host (hypervisor to be named). Tier B (unused docker images, foundry, jdk17, tools, unused volumes) awaits his choice. |
| 2026-12-09 | SG1 (M15, the spend guard) read; one defect before merge (first director) | SG1 (Kimi) built M15 on feat/spend-guard (f286aeb, CI green, 16 tests): crates/price (exact integer ppm, floats denied at compile time, 60/300 s cache, enforce/override), guards in the ops clients BEFORE key loading (prepay, post_root, post_root_multi; devnet-m11's pipeline), records appended to deploy/devnet-m11.json, control GET /api/price-status (public, cached), dashboard line + banner; A-092 recorded the kickoff's wrong placement (the doors are the ops CLIs, not the gateway). Director read crates/price in full and checked the LIVE endpoint: with precision=full CoinGecko returns 16 decimals, which the strict parser refuses, so production would have refused EVERY operation; the fixture hid it. SG1b handed over: request precision=6, two tests, a real fixture, A-093. Lesson: a fixture comes from the live service, with its date (standing instruction 2's rule applied to tests). Follow-up recorded: chrono (RUSTSEC-2026-0543 unmaintained) is now a production dependency for timestamps only; replace with std/time later. |
| 2026-12-09 | M15 MERGED (first director) | SG1b fixed the precision defect (precision=6; the director's full-precision answer is a refusing test; a real six-decimal fixture; A-093), CI green at 602918b. Merged into main (48f69f7); CI trigger back to main only. M15 is on main: crates/price, guards in the ops clients, records in deploy/devnet-m11.json, GET /api/price-status, the dashboard line and banner. PENDING: the founder's personal test (docs/founder-journey-m15.md) and the live smoke with his key; then the Long Tail demo video (real screens; en-US-AndrewNeural), the form update; then the Winter Challenge video v6. Open follow-ups: chrono in production (RUSTSEC-2026-0543 unmaintained; timestamps only); the public price-status route exposes the mode (accepted); expire_root unrun on devnet; Tier B disk items declined. |
| 2026-12-09 | Video production started; a second live-only defect found (first director) | Receipts recorded through the Windows-side Chrome over CDP (the VM's Chromium SIGTRAPs; Solana Explorer/Solscan sit behind checkpoints; SolanaFM lacks these devnet txs), rendered from the live devnet RPC answer (getTransaction: status, instruction names, decoded USDC movements, the program's own log lines); terminal refusals captured verbatim with timing (no pty in this shell: replay, captioned). Native throwaway stack on 127.0.0.1:8113 (real binaries, real public CoinGecko endpoint, no key). Its first live price read FAILED: CoinGecko's public host returns 403 'Please add a descriptive User-Agent' and no transport sets one (the keyed smoke passed because the Pro host did not enforce it). SG1c handed over: USER_AGENT in the crate, header list in the transport trait, a keyless live test against the public endpoint (so a missing UA can never hide behind a key again), A-094. LESSON (standing): every integration ships a keyless live test against the real service that the session RUNS before reporting; mocks and fixtures never substitute. |
| 2026-12-09 | The Long Tail demo video, first cut (first director) | SG1c (User-Agent, A-094) and SG1d (clock-order defect, A-095: the guard validated a fresh answer against a clock sampled before the fetch) merged (main db56197); the throwaway stack then returned the live price through the full guard path. Video target/video/lt/longtail-demo-v4.mp4 (1:57, 1920×1080, 30 fps): real dashboard (cropped price line), terminal replay (captioned as a replay), five devnet RPC receipts, synthesized narration (Andrew), captions. Lessons: narration must be placed at the SEGMENTS' starts (a 4 s audio offset cost an hour of measurement); render segments with exact frame counts (N = d × 30), then concat. Site: throwaway stack stopped, its db/keys/password deleted, headless Chrome closed via CDP; LEFT for the founder: the Windows temp profile %LOCALAPPDATA%\Temp\lt-chrome-profile (40 locked files; Remove-Item -Recurse -Force from PowerShell). target/debug (12 GB) kept for the Winter Challenge recording, to delete after. Pending: the founder's watch; upload unlisted; the Long Tail form (video link + the CoinGecko paragraph now true); then the Winter Challenge video on the same pipeline. |
| 2026-12-09 | Slide 6 (the oracle) in both decks; Long Tail video v6 (first director) | SG1c/SG1d merged (main db56197): the guard returns live prices on the real server. Long Tail video v6 at target/video/lt/longtail-demo-v6.mp4 (2:23): limits with captions and the honest wording, then 'What comes next' (tokenizer recount, attested image, verifiable inference; labelled designed, not built). Awaiting the founder's watch, then an unlisted upload and the form. Deck: slide 6 'The oracle problem, answered in three layers.' (supplier commits · gateway counts · model proves itself) inserted after Solution 2 in both routes (main cb72766; Pages deploy 48323414574 success; verified live on vercel and github.io, 13 slides); the founder ruled its narration presents the design, not a status report; scenario v7 in the runbook §5o. Naming collision noted: the roadmap's R1–R8 (oracle track, §4) vs the audit rulings R1–R15 (SPEC D46–D48); always say 'roadmap R4' or 'ruling R4'. Standing instruction 15 added (one speak file). |
| 2026-12-10 | Long Tail submitted; next is the docs chore (first director) | The founder uploaded longtail-demo-v6 (2:23) to the Long Tail form (results 22 Dec). DECISIONS: the Winter Challenge video is skipped for now (so the 12 GB debug build and the Windows temp profile stay until a next recording); nobody can collaborate with him yet, so the README will state it plainly (solo student, built from scratch, friends who do not know blockchain well enough, the first stranger pair is an open ask, the multisig needs two outside members); the docs chore CH1 is next: tick M11 in SPEC §14 with its locations (2e6d907, 8a6d64d, 8261230), two new README answers ('Who built this, and who is with you?', 'What does the spend guard do?'), and the tagline 'verifiable rules instead of trust' → 'rules instead of trust' in README and landing/index.html only. Kickoff in target/speak.txt. Standing instruction 15 strengthened: every substantive answer through the one file. |
| 2026-12-10 | CH1 merged; M11 closed on paper (first director) | CH1 (DeepSeek V4.1 Flash): SPEC §14 M11 ticked with its locations (2e6d907, 8a6d64d, 8261230); README gains 'Who built this, and who is with you?' (the solo story, stated plainly) and 'What does the spend guard do?'; CI green at a74f5c3; the tagline 'verifiable rules instead of trust' was NOT in README or landing/index.html (0 replacements): it lives in the decks' closing slide, landing/slides, and the Dev3pack demo docs; retiring it there awaits the founder's ok. Merged by e6aa69c; CI trigger main only; the section intro now says 'Eight questions' (d271c14 + this row). |
| 2026-12-10 | D50: prepayment is wallet-only (founder ruling) | The founder found that M10 still described the custodial model (renter pays the operator, who funds the escrow) and ruled it out: 'wallet only'. Recorded as SPEC D50, amending D44, D24's custodial cap, D10's checkout plan and rule 10's renter half; SPEC §4.5, §11, the payments and risk tables, the M10 tracker line and roadmap row rewritten; AGENTS rule 10 rewritten; README's two passages updated; W5 restated. No code changed. CONSEQUENCES: M10 = the wallet door end to end (backend co-signs only a renter's own prepay; spendable only on the on-chain record; refunds via the program); no Polar checkout, no $50 custodial cap; a buyer without a wallet cannot prepay (stated plainly). A-043 stays open until M10. NEXT: M10 in doctrine-suite mode (Session A: the sentences; GO gate with the founder; B; C). |
| 2026-12-03 | Published (first director) | With the founder's agreement: README 'Questions we were asked' (section 14) and the landing FAQ reframed from the old granted-credits resale story to prepaid capacity, plus the four answers. Lesson: the landing had kept the pre-pivot framing for five days while the README moved; grep every public page for 'surplus', 'gift-card', 'grants', 'prizes' after any framing change. |

A new director appends a row here on its first day, after reading this file, `AGENTS.md`,
`SPEC.md` §14, `PLAN.md` and `AUDIT.md` in full, and confirms the state in §3 against git and
the chain before changing anything. **When more than one director session exists,** the
founder names the active one; the others do not edit the checkout, run builds, or touch the
docker stacks until told.
