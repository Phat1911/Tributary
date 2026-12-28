# The oracle problem, and how Tributary answers it

*A plain-language account of the mechanisms behind the three claims on our oracle slide: the count is the count, the code is the published code, and the model is the model on the label. Written for judges and mentors; every "built" below can be checked in this repository.*

Status on 28 December 2026:

| Claim | Mechanism | Status |
|---|---|---|
| "The count on the bill is the count of the text, not the supplier's number." | **R4a**, the gateway recount | Built, on `main`, and closed on 28 December 2026 after three further adversarial audits: 55 doctrine sentences (numbered 1 to 56 with no sentence 14), green on both engines; every finding fixed or formally accepted; the accepted limits are named below |
| "Our gateway runs the code that is published on GitHub." | **R4b**, the attested gateway | Designed; not built |
| "The model that answered is the model on the label." | **R5**, verifiable inference (open weights only) | Research, with a first step chosen |

*Why read a document about a system with a long audit trail?* Because the order is the claim. The count is built and attacked, five audits deep; every finding is fixed or formally accepted, and no stranger's money has gone behind it yet. Receipts and row commitments come next, then the buyer's payment door. This document says which layer is where.

*The actors.* A **buyer** pays for AI answers. A **supplier** serves them, with its own keys or its own machines. The **operator** runs the gateway that sits between them and meters every request. The **escrow program** on Solana holds the buyer's prepayment and pays the supplier by rule. So far the founder has been all three: supplier, operator and buyer. Nobody outside him has prepaid or been served, and the whole design is about the day that changes.

*A note on names.* The R-numbers here are the items of our oracle track (R1 usage rows committed with the root, R2 signed receipts, R4a, R4b, R5, R7 the buyer's own recount, R8 an on-chain recount). They are not the audit rulings of the same number in `AUDIT.md`.

---

## The problem, in one example

A marketplace for AI inference has a witness problem. When you buy an answer, somebody has to say how much was served. That somebody is the seller. **The accused is the witness.**

The seller writes a number into its own response (`usage.prompt_tokens`, `usage.completion_tokens`), and the bill is drawn from that number. A seller who wants more money has one easy move: write a bigger number.

This is not a theoretical worry for us. It is what our own audits found, in this repository, with proofs you can run:

- a supplier that reports a **billion prompt tokens for a four-word prompt** is paid for a billion (finding A-115);
- a supplier that reports **two words and a million hidden "reasoning tokens"** is paid for a million and two (A-102);
- a supplier that **omits its usage entirely**, on a model the gateway could not count, was billed the gateway's worst-case reserve: 683 times an honest answer (A-118).

Each was found by a test, and each is fixed, with its proof retired and marked. The rest of this document is the mechanism, layer by layer: what each layer removes, how you can check it, and what it still does not see.

---

## R4a: the gateway counts

> **The claim:** the completion you are billed for is counted by the gateway, from the text that was actually returned, with a tokenizer anyone can download and hash. The prompt count is the supplier's, held between the gateway's floor and its ceiling; both are built.

### The problem it removes

Before R4a, the gateway relayed the supplier's `usage` field into the bill. The gateway's own estimate (about four characters per token, plus the completion cap) was a reserve guard, never evidence. A supplier's number was the only number.

### How it works

**One reader for both paths.** Answers arrive in two shapes: one JSON object, or a stream of events. Both go through one extractor. It reads the fields the callers' SDKs read: the content (a string, or an array of text parts), tool calls (the function's name and its arguments string), the legacy function call, a refusal, reasoning the supplier chose to show, and an audio transcript. The second audit found twelve further shapes it mishandled (A-121); all twelve are fixed and pinned by sentence 35. Two stay uncounted by design and are forwarded as they came, a byte-order mark before the content and a stream served as plain text (R28), and audio without a transcript is flagged, never guessed. In a stream, tool calls are assembled per choice and per index; an event split over several `data:` lines is one event; a byte that cannot be decoded is read the way the official SDKs read it.

**A public tokenizer per model.** Counting means cutting text into the pieces you pay for. The tokenizer is the model's own, published by the model's authors. We keep a small registry, `crates/recount/tokenizers.toml`:

```toml
[[models]]
model_id = "Qwen/Qwen2.5-7B-Instruct"
tokenizer_id = "qwen2.5-7b-instruct-v1"
source_url = "https://huggingface.co/Qwen/Qwen2.5-7B-Instruct/resolve/main/tokenizer.json"
asset_path = "assets/qwen2.5-7b-instruct/tokenizer.json"
asset_sha256 = "c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539"
```

The tokenizer file itself is in the repository (7,031,645 bytes for Qwen), so every clone and every image has the same bytes. When the gateway loads a tokenizer, it checks the file's SHA-256 against the registry. A registered model whose file is missing or corrupt is **not served**: the gateway refuses rather than counting with a dictionary it cannot vouch for. The image recipe on `main` ships the registry and the files and runs the verifier at build (a corrupted file fails the build); the published release image (v0.1.4) predates the recount. The registry's own hash is logged at startup and written into every settle record (off-chain today; putting it on-chain is part of committing the usage rows). The build verifier is the gateway's own registry reader, because the audit found the old text parser could be fooled (A-122).

A model that is not in the registry is served, but its rows say so: `count_source = supplier`, `tokenizer_id = none`.

**What every row keeps.** Each request writes a usage row with both sides of the story:

| Field | What it is |
|---|---|
| `model` / `supplier_model` | the model you asked for, and the model the supplier claims answered |
| `tokenizer_id` / `count_source` | which dictionary counted, and who counted (`gateway` or `supplier`) |
| `supplier_prompt_tokens` / `supplier_completion_tokens` | what the supplier said (an invalid value, negative or above one billion, is recorded as zero, with a flag) |
| `gateway_prompt_tokens` / `gateway_completion_tokens` | what the gateway counted |
| `declared_reasoning_tokens` / `trusted_reasoning_tokens` | hidden reasoning the supplier declared, and how much of it was believed |
| `billed_prompt_tokens` / `billed_completion_tokens` | what you were charged for (in the public API these two appear as `prompt_tokens` and `completion_tokens`) |
| `recount_flags` | what was wrong, in words |

**The rules that turn two counts into one bill.** They are plain sentences, each one a test (the "doctrine suite", `crates/gateway/tests/m16_doctrine.rs`: fifty-five sentences, green on SQLite and Postgres). Every rule below is on `main`:

- *Completion (built):* the gateway's count of the returned text is billed. The supplier's figure sits beside it for reconciliation. If the two differ by more than two percent, the row is flagged and the gateway's count stands.
- *Prompt (built):* the gateway counts every text it forwards (the messages, `tools` with their schemas, the legacy `functions`, a `response_schema`), and the supplier's count is believed only between the gateway's floor and that ceiling: a figure outside the band is flagged, and the gateway's count stands (above the ceiling, cut to it). With two completion limit fields (`max_tokens` and `max_completion_tokens`) the larger is reserved, and the effective count follows the same bound.
- *Hidden reasoning:* some models think before they answer and do not show it. The gateway cannot count what it cannot see, so a declaration of hidden reasoning is **bounded trust**, never observation: believed only up to the caller's own completion limit (4,096 when the request sets none), with the number that was believed written on the row, only for a model the registry marks as a reasoning model, and only for a request that asks for one answer. The three bypasses of this bound the second audit found (A-119, A-127, A-128) are closed.
- *Refused evidence (built):* a count that is negative or absurd (above one billion) is not evidence. It becomes zero and a flag, and the bill falls back to a count the gateway can make.
- *Errors (built):* an upstream error answer burns nothing. A row keeps the status; the cost is zero. A 2xx body that carries an error object or no choices is a failure too, and a failed request consumes no request limit (R27). A stream that carries usage but no content is a free failure, whatever byte-order marks precede it (sentence 52). Content delivered before an error event is billed, and only what came after it is not (sentence 50).
- *Failures of the gateway itself (built for the exits the suite covers):* both reservations (the key's quota and the supplier's bucket) are released on errors and panics, on a stream that stalls after the client disconnects, and at shutdown (A-117, closed). A stream the client abandons is billed for exactly the frames that were enqueued (sentences 47 and 56); a close after the last byte settles as a completed stream (48); a served request is paid even when its lease expired while the answer was counted (49); and the gateway's count is the bill on every stream, closed or not (51).

The flags on a row: `supplier_prompt_undercount`, `supplier_prompt_overcount`, `supplier_prompt_invalid`, `supplier_completion_mismatch`, `supplier_completion_invalid`, `supplier_model_mismatch`, `supplier_usage_missing`, `reasoning_declared`, `reasoning_declared_invalid`, `reasoning_declared_over_limit`, `reasoning_declared_untrusted`, `answer_uncounted`.

**A summary the pool's admins can read.** `GET /api/v1/usage/recount-summary?pool_id=…` returns, per key and model: how many requests the gateway counted, its share in parts per million, and how many rows are flagged, over the last thirty days.

### How you, the buyer, check it

You hold two things the gateway cannot change after the fact: the prompt you sent and the answer you received. Take the tokenizer named on the row (`tokenizer_id`), the public file with the published hash, and count them yourself. Your number for the completion must match `gateway_completion_tokens`. The tokenizer is a deterministic function of the text; to land on the same number you also apply the gateway's reading rules, which are public code (which fields are joined, and with what separators).

### What it proves, and what it does not

**It establishes**, for a model in the registry, that the supplier's written completion count is not what you pay: you pay the gateway's count of the returned text, on every stream, closed or not. It does not close every way around that: the limits we have accepted are named just below.

**The limits we have accepted, named plainly.** If the process dies between writing a request's usage row and settling the depositor, the member is billed and the depositor is not paid for that one request, and nothing reconciles it today (A-152, accepted 28 December 2026). The reservation is a character estimate, so it under-reserves for a tokenizer denser than one token per four characters; the clip to the contribution is its bound (A-154, under R34). And an abandonment no longer flags the supplier: a user's stop is not the supplier's misconduct (ruling of 27 December).

**It does not constrain the operator**, and we say this everywhere we can. The recount runs on the operator's machine, on inputs the operator chooses: which endpoint answers, which tokenizer counts, which rows reach the ledger and the root, what a renter's key is debited for. Those are closed by other layers: usage rows committed with the root (R1), signed receipts you hold (R2), an attested gateway with a pinned registry (R4b), and a check you can run yourself (R7).

**It does not tell you which model answered.** A count is a count of words, not of identity.

### Where to look

- The counting crate: `crates/recount/src/lib.rs` (the extractor, the rules, the registry).
- The gateway's two paths: `crates/gateway/src/chat.rs` and `crates/gateway/src/sse.rs`.
- The sentences, as tests: `crates/gateway/tests/m16_doctrine.rs`.
- The audits' proofs: `crates/gateway/tests/m16_audit.rs`, `m16_audit_2.rs`, `m16_audit_3.rs`, `m16_audit_4.rs` and `m16_audit_5.rs`; the findings in `AUDIT.md` from A-097 to A-159.
- The image: `deploy/Dockerfile`, `deploy/verify-tokenizer-assets.sh`.

---

## R4b: the attested gateway

> **The claim:** our gateway runs the code that is published on GitHub.

Status: **designed, not built.** What exists today is the published source, an image built by CI from it, and a settlement program whose upgrade authority is a multisig. What follows is the model we will build.

### The problem it removes

R4a makes the gateway honest *if the gateway is the published code*. But the gateway runs on the operator's server. An operator can run a modified binary: one that counts with a different dictionary, or writes a different row. Nothing in R4a can tell. So the next claim to establish is about the **code**, before any count: *the program that counted this request is the official one, byte for byte.*

### The whole model, for one claim

**Short version:**

```
check Verify_pk_vendor(A)  ·  (X in A) = (pinned X)  ·  nonce fresh
```

Read it as three questions about the attestation document `A`, asked in order.

**1. `Verify_pk_vendor(A)`: "is this document really from the chip?"**
`A` carries a signature made with a chip-level key. Verifying it means: the hardware produced `A`; nobody forged it.

**2. `(X in A) = (pinned X)`: "is the program inside that chip the official one?"**
`A` contains a measurement of the running image: a hash the chip computed at boot, over the exact bytes. This compares it with the official hash that was pinned on-chain. Equal means: the box runs the official image, byte for byte.

**3. `nonce fresh`: "is this document about now, and about this request?"**
Before asking for an attestation, the verifier hands out a random number `N`. The box must put `N` inside `A`. That means `A` was produced for this exchange, not copied from an old registration or from another operator.

### The parties

| Party | Who |
|---|---|
| **Enclave** | the box on the operator's server; the official gateway runs inside it. The host system around it can only relay bytes. |
| **Vendor** | the chip maker (AMD, Intel, or a cloud provider's enclave service); its key signs attestations. |
| **K** | the key service (or the CPU's sealing): releases the signing key only to the official image. |
| **V** | the verifier: checks attestations and publishes short signed statements. Its code is public; anyone can re-run it. |
| **The multisig** | the people who pin what "official" means. Today the program's upgrade authority is a 2-of-2 multisig and both keys are the founder's. Before any mainnet use it must be 2-of-3, with two keys outside him, so the founder can neither pin an image nor upgrade the program alone. |

### The flow, from source to a buyer's check

**A. Make the source a public fact**
1. Tag the release on GitHub: commit `C` (the tree under `crates/gateway` and the `deploy/` image recipe).
2. Build twice, independently: our CI, and a second builder on another machine, run the same pinned, deterministic build (fixed toolchain, `SOURCE_DATE_EPOCH`, no timestamps or paths). Both produce an image with the same hash.
3. Package it as an enclave image, with the tokenizer registry and its files baked in. The tool prints the measurement `X`: the hash the chip will compute at boot. Both builders get the same `X`. (Baking the registry in is what makes "which tokenizer counts" part of the claim: a registry loaded from a file on the host could be swapped without changing `X`.)

→ *Fact established:* "the official image is the one with hash `X`, built from commit `C`", and anyone can re-derive it.

**B. Pin it, by people who are not the operator**
4. A multisig proposal sets the program's configuration: `official_measurement = X` for hardware family `H`. The members approve.

→ *Fact established:* "`X` is what the project calls official", decided independently of whoever runs the server. *(Designed: the pool program has no such configuration field today.)*

**C. Run it, and let the chip vouch**
5. On the operator's server we launch the image inside an enclave. The chip measures it. For everything the boot measurement covers, it cannot be anything but `X`: same bytes, same hash. The host can only relay bytes in and out.
6. Inside the box, the gateway asks the chip for an attestation document `A = (X, nonce N, public key pk, time)`, signed by the vendor's key.

**D. Get the signing key, which only that image can hold**
7. *Key-service form:* the gateway sends `A` to `K`. `K` checks the vendor's signature on `A`, that `X` in `A` equals the pinned `X`, and that `N` is fresh. Only then does it release `sk` into the box.
   *Sealing form:* the gateway generates `(sk, pk)` itself and asks the CPU to seal `sk` to `X`; on every reboot the CPU unseals it only inside a box measured as `X`.

→ *Fact established* (given non-exportable keys, and a measurement that covers the code holding `sk`): "`sk` exists only inside a box measured as `X`." A modified gateway never gets it.

**E. Register the key, so the program and buyers know it**
8. The gateway (or anyone) forwards `A` to `V`. `V` checks the same three things, then signs `S = Sign_skV("pk belongs to an enclave running X on H, valid until T")`.
9. The registration transaction carries `pk` and `S` to the program. The program verifies `V`'s signature, that `X` equals its pinned value, and the validity window; it stores `pk` on the pool account.

→ *Fact established:* "`pk` is the key of the official gateway, until `T`", in a place anyone can read.

**F. Serve, and sign every receipt**
10. A buyer's request arrives at the gateway. The gateway meters it (counting tokens itself with the public tokenizer), streams the answer, and returns a receipt `r = (request id, prompt hash, answer hash, counts, price, model id, tokenizer id, registry hash, time)` with `σ = Sign_sk(H(r))`. *(This is R2, signed receipts: the next milestone after the recount's audit closes, and before the buyer's wallet door.)*

**G. The buyer's check, with no trust in our word**
11. From the chain: read `pk` and `V`'s statement `S`. Check `V`'s signature; check `X` equals the pin; check the time is within validity.
12. Check the receipt: `Verify_pk(H(r), σ)`.
13. Recount: tokenize the prompt and the answer with the named tokenizer; compare with the counts in `r`.

All three pass, and the buyer has established, from public facts, that the gateway which served this request ran the image measured as `X`, built from the code published on GitHub (A to E), that this receipt was signed by the key released to that image (F), and that the count is the count of the texts the buyer holds (G).

### How verification actually works

A real attestation document is not signed directly by "the vendor" with one key. It is signed by a chip-level key, which is certified by an intermediate key, which is certified by the vendor's root. The document carries that chain of certificates. The verifier walks the chain upward, checking each signature, until it reaches the root, and then checks that the root is the one it already knows. That is exactly how a browser checks a website's HTTPS certificate.

### Why the operator's forged key fails

The operator can put its own public key into a document and call it "the vendor's". The verifier will not use it: it compares the chain against the root it already has. The operator's key does not chain to that root, and making it chain would require a signature from the vendor's root private key, which never leaves the vendor's custody. So a forged key produces a document whose chain ends somewhere the verifier never trusted.

### What each artifact proves

| Artifact | What it proves |
|---|---|
| Commit `C` | what the code says |
| Image hash `X` | what that code is, as bytes (re-derivable by anyone) |
| Attestation `A` | that those bytes are running, now, in a box (vendor-signed) |
| `V`'s statement `S` | that `A` was checked against the pin (independent check) |
| Receipt `(r, σ)` | that this exact request was handled by the key of that box |
| Recount | that the count in `r` is the count of the texts the buyer holds |

### The trust assumptions, each named

- **The vendor's chip tells the truth and its box holds.** This is the serious-if-broken risk. It is bounded by short validity windows and by the layers that do not depend on it (the root, the bond, the challenge window).
- **`V` checks honestly.** Its code is public and `A` is published, so anyone can re-run `V` on the same `A` and see whether it was right. A public instruction to challenge a registration is not designed yet: today a bad registration is undone by a multisig vote, which is one more reason the multisig must not be one person. Still, one verifier is a bridge, not the destination: before mainnet, a single `V` must become a quorum of verifiers, or the program itself must check the attestation (costly in compute today, which is why we start with `V`).
- **`K` keeps `sk` to the official image.** In the key-service form, a broken `K` leaks the signing key; the sealing form removes that party, and short validity windows bound the damage either way.
- **The multisig pins the right `X`.** Independent builders confirm the hash; two keys must be outside the operator.
- **What the measurement covers.** An attestation proves the code measured at boot, inside the boundary the hardware defines. It proves nothing about code outside that boundary, and nothing about whether the code is correct. The keys must be non-exportable, the nonce must be bound to this exchange, and the validity short.
- **The audited code is the code at commit `C`.** The audit is separate, and must come first. For us it has: four adversarial rounds on the settlement program, five on the recount.

### What this model does not claim

- **That the code is correct.** Attestation says *which* code, not whether it is good.
- **That the model behind the gateway's route is the one on the label.** That is R5.
- **That the gateway's inputs were honest.** A request to a lying upstream still comes back as a lying answer, faithfully metered.

One more thing R4b adds in practice: with the TLS connection made *inside* the enclave, the gateway can prove the request reached a provider's real endpoint, so the label on a receipt becomes as good as your own direct call to that provider. What the provider runs behind its own endpoint remains its word, for everyone.

---

## R5: the model proves itself

> **The claim:** the model that answered is the model on the label. For open weights, served on a machine we can put inside a measured boundary. For closed models behind a company's API: an outsider cannot verify it from the text alone, unless the provider cooperates; we do not claim it.

Status: **research, with a first step chosen.**

### The problem it removes

R4a counts words. R4b proves which gateway ran. Neither can tell a large model from a small one wearing its name. If a supplier serves a cheap model under a premium name and charges the premium rate, the count is honest and the trade is still a lie.

For a closed model this is unfixable from outside: the weights are the company's secret, and no receipt or count can tell which model produced a text. The honest claim is the split: for closed providers, provable *delivery* to their endpoint (R4b) and statistical detection of a crude swap; for open weights, a real proof.

### Three ways, from cheapest to hardest

**1. Canaries: a crude swap becomes visible.**
Run fixed prompts with known answers on a schedule, publish the answers, and compare. A seven-billion-parameter model replaced by a one-billion one fails often enough to be seen. This catches laziness, not a determined liar: a supplier could route the canaries to the real model and the customers to the cheap one. It is a tripwire, not a proof. It is cheap, and it is the first thing to add.

**2. An attested inference host: the weights join the measurement.**
This extends R4b's idea from the gateway to the machine that runs the model. Where the hardware offers a confidential-computing boundary (AMD SEV-SNP and Intel TDX for processors; recent NVIDIA GPUs have a confidential-computing mode), the serving process can run inside it, and its attestation can cover not only the program but **the weights file it loaded**.

The claim then becomes a chain you can walk:

- the model's authors publish the weights with a hash `W` (open weights are public files; their hash is a public fact);
- the inference host boots inside the measured boundary, loads the weights, and asks the chip for an attestation that binds `W` to its own key;
- `V` checks it and publishes a statement: "key `pk2` belongs to a host running server image `Y` with weights `W`";
- the gateway, itself inside its own attested boundary, will only talk to a host whose statement names the weights the request asked for, over a channel bound to that attested key;
- the receipt says: model `M`, weights `W`, gateway image `X`, signed by `sk`.

A buyer checks: the receipt's key belongs to the attested gateway; that gateway only forwards to hosts attested for the named weights; therefore the answer was produced inside a boundary that loaded `W`. (This requires the inference process itself to run inside the measured boundary and sign its outputs there. An attestation of a file on disk proves loading, not execution.) What is still the operator's word: that the weights file with hash `W` really is the model called `M`. That last step is a public fact too, if the model's authors publish the hash, and anyone can check it.

This is the step we would build first once inference runs on hardware with a confidential-computing boundary, for a plain reason: **our planned first supply is an open-weight model the founder controls, not a closed API**, so it is the one case where the weights can be measured at all. The founder's own development machine has no such hardware; there we start with canaries, and the first attested inference host would be a rented one.

**3. Cryptographic proofs of inference: research.**
A proof that a specific input produced a specific output under specific weights exists in principle (zkML, or re-execution with deterministic sampling). We believe it is far too expensive for interactive use at the sizes we serve today; we have not measured it. We watch it, and we do not promise a date.

### What it never covers

A closed model behind a company's API. For those, the best available is the split above, plus one thing outside software: every provider or reseller agreement must carry audit rights over per-model logs, which no gateway can forge.

### The trust assumptions, each named

- The hardware's confidential-computing boundary holds (the same risk as R4b, extended to the inference machine).
- The model's authors published the weights and their hash truthfully.
- The gateway forwards only to attested hosts: this is code at commit `C`, and it is audited.
- For canaries only: that a liar does not route canaries separately. That is why canaries are a tripwire, not the proof.

---

## The layers together

| The lie | What catches it | Who checks | Status |
|---|---|---|---|
| "I served more tokens than I did." | R4a: the gateway recounts the returned text with a public tokenizer | The buyer, with the same tokenizer | Built and closed 28 December 2026 |
| "The prompt was bigger than it was." | R4a: the floor and the ceiling around the supplier's prompt count | The buyer, from the request they hold | Built: the floor and the ceiling |
| "I thought for a million hidden tokens." | R4a: bounded trust, written on the row | The buyer, reading the row | Built: the bound, narrowed to reasoning models and one answer; its three bypasses closed |
| "The gateway was the official one." (said by an operator running a modified binary) | R4b: the chip's measurement against the multisig's pin | The verifier, and anyone who re-runs it | Designed |
| "The rows are all the rows." | R1: the hash of the usage rows committed with the root; R2: a signed receipt per request | Anyone who holds a receipt that is not in the tree | Next, after this audit closes |
| "The model on the label answered." | R5: the weights join the attestation; canaries as a tripwire | The buyer, walking the chain | Research; first step chosen |
| "The root is honest." | The bond and the challenge window on-chain: a false root, challenged within the window and ruled false by the multisig, can have its bond slashed (a chosen amount, not an automatic one). The window is a constant of 100 slots, about forty seconds, today; it is ruled to become a parameter before any mainnet use | Any depositor, during the window | Built; on devnet since November 2026 |

No single row is "trustless". Each row moves a claim from *take our word for it* to *check it yourself*, and names what is left to trust. The end state we work toward is **checkable, and costly to lie**, never trustless.

## Questions we expect, and our answers

**"Didn't you move the oracle problem from the operator to your verifier, and to yourself?"**
Partly, and we name it. The verifier `V` is one party today, and the multisig is 2-of-2 with both keys the founder's. Both are bridges with a stated end: `V`'s input is public, so anyone can re-run it and see whether it was right (a public challenge of registrations is not designed yet; today the multisig undoes a bad one), and before mainnet `V` becomes a quorum or an on-chain check; the multisig becomes 2-of-3 with two keys outside the founder, so he can neither pin an image nor upgrade the program alone. The end state is checkable and costly to lie, never trustless.

**"Your own audits found flaws in the count. Why call it closed?"**
Closed is a statement about the loop, not about perfection. Five adversarial audits did, and every finding is fixed, or formally accepted and named in this document (A-152, A-154, and the one mutant no test can pin). The fixed ones are pinned by sentences in the doctrine suite, and most of their proofs are retired and marked `ignore`. The milestone box in `SPEC.md` is ticked. No stranger's money has gone behind the count yet; receipts and row commitments come before the buyer's payment door.

**"Your first step for R5 needs confidential-computing hardware. Does your machine have it?"**
No. The founder's development machine has none. On it, only the recount and canaries run. The first attested inference host would be a rented machine with that hardware, and that is the honest reason R5 is called research with a first step, not a feature.

## How to check this document's claims yourself

- **Run the sentences:** `cargo test -p tributary-gateway --test m16_doctrine` (fifty-five pass today).
- **Run the audits' proofs:** `cargo test -p tributary-gateway --test m16_audit`, then `m16_audit_2`, `m16_audit_3`, `m16_audit_4` and `m16_audit_5` (each proof passes while its flaw reproduces; the fixed ones are marked `ignore` with the sentence that closed them, and reproduce their flaws only at the revisions recorded there).
- **Read the findings:** `AUDIT.md`, from A-097.
- **Hash the tokenizer yourself:** `sha256sum crates/recount/assets/qwen2.5-7b-instruct/tokenizer.json`, and compare with the registry.
- **Read the rules as sentences:** `SPEC.md` D51 and D52; the handoff's rulings in `DIRECTOR.md`.
- **The settlement side:** `docs/devnet-m11.md` has every devnet transaction: a phantom-index claim refused on-chain with `InvalidProof`; a root that stood after a challenge; and a false root ruled false by the multisig whose bond was then slashed by 50,000 units.

## What we do not claim

- That the recount makes the operator honest. It bounds the supplier. The operator is bounded by receipts, commitments, attestation and the buyer's own check (D52).
- That closed means finished. The recount is on `main` and it is not production-ready: its audit findings are fixed or formally accepted, the accepted limits are named above, and the buyer's payment door stays closed until receipts and row commitments are built.
- That any attested gateway exists yet. It is designed, with its trust assumptions named.
- That we can prove which model answered for a closed model. An outsider cannot, from the text alone, unless the provider cooperates.
- That the count is flawless. It was audited five times, and every finding is fixed or formally accepted; the accepted limits are named above, and the trail is in `AUDIT.md` from A-097.

---

*Founding engineer: Tran Dinh Hong Phat. The code, the sentences, the audits and every devnet receipt are public at <https://github.com/Phat1911/Tributary>.*
