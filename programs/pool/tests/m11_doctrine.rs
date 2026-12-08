//! M11 DOCTRINE SUITE — Session A (doctrine-suite mode, workflow step 14),
//! 2026-11-26; revised at the GO gate the same day (rulings R1–R4, which
//! added sentences 11 and 12). TWELVE tests, one per doctrine sentence, each
//! NAMED as its sentence: the test names ARE the spec the founder and director read at
//! the GO gate, and Session B implements the stubs to green WITHOUT editing
//! a line of this file (a test that must change is a doctrine question and
//! routes back through the user — rule 6, extended).
//!
//! # The doctrine, restated
//!
//! | # | The sentence | What it means operationally |
//! |---|---|---|
//! | 1 | A root whose total payout exceeds the vault's USDC fails closed and moves nothing. | `post_root` checks `total_payout` against the vault balance BEFORE writing anything; over by one micro-unit ⇒ `RootExceedsVault`, no root account, no balance changed. |
//! | 2 | A claim whose inclusion proof does not verify against the published root is rejected. | Another leaf's proof, a tampered amount, a proof from another tree, a flipped byte — all ⇒ `InvalidProof`, nothing paid. |
//! | 3 | One leaf funds exactly one claim; a replayed claim is refused. | The claim marker is a plain-`init` PDA keyed by root + leaf index: born once, EVER, whichever door retries; and the proof is bound to its index, so a leaf cannot return through a fresh marker. |
//! | 4 | A payout reaches only the leaf's named depositor, through either door. | Backend (assisted) or the depositor's own key (direct) may open the door; the destination's owner is an ACCOUNT CONSTRAINT; the leaf hash binds the depositor's pubkey. |
//! | 5 | A challenge inside the window freezes that root's payouts until the multisig rules. | Any key challenges inside the window ⇒ status `Challenged` ⇒ `RootFrozen` for claims; only the admin resolves; "stands" unfreezes; after the window a challenge is `ChallengeWindowClosed`. |
//! | 6 | The bond slashes by exactly the ruled amount for a root proven false, and by nothing otherwise. | A `RootFalse` ruling records amount + victim; `slash_bond` moves EXACTLY that; every other state ⇒ `RootNotProvenFalse`; an overstated ruling ⇒ `SlashExceedsBond`. |
//! | 7 | A second root for the same window is refused; roots are append-only. | The root is a plain-`init` PDA keyed by window: a repost dies at account creation and the first root stays byte-identical; the next window appends. |
//! | 8 | Every state change is reconstructible from emitted events alone. | A subscriber fed ONLY decoded `Program data:` events ends with a mirror equal to the chain: vault, bond, every root field, every marker. |
//! | 9 | Settlement mints no transferable receipt. | Through the whole lifecycle: registry supply, the depositor's claim row and the USDC supply do not move; the claim mint stays NonTransferable; the payout is USDC, exactly. |
//! | 10 | No single key and no upgrade authority can move vault funds; only a satisfied program instruction can. | Raw transfers signed by the backend, the admin and the deployment (upgrade) authority key all refuse; no sweep instruction exists; a VALID claim is what moves the vault. |
//! | 11 | No payout leaves the vault before the challenge window has passed. | A claim succeeds iff the root is `Active` AND (the window has passed OR the multisig ruled it stands); inside the window on an Active root ⇒ `ChallengeWindowOpen`, nothing moves. *(GO-gate ruling.)* |
//! | 12 | A root never pays out more than its declared total. | The root carries `paid_out`; a claim needs `paid_out + amount ≤ total_payout`, else `PayoutExceedsTotal`. *(GO-gate ruling.)* |
//!
//! # Sentence 11 shapes the other tests too
//!
//! Before its first successful claim, each of tests 2, 3, 4, 7, 8, 9 and 10
//! moves the clock past the challenge window (one Fixture helper). Tests 5
//! and 8 also use the other door through the window: the multisig's "stands"
//! ruling, which waives the rest of it. Test 5's opening control IS the
//! refusal. Tests 1 and 6 make no claims. A root posted AFTER a clock move
//! starts a window of its own, so it can still be challenged.
//!
//! # RED for the right reason
//!
//! Every settlement handler is `todo!()` on this branch, so a test that
//! merely expected "it fails" would pass by accident. Nothing here does.
//! Each test pins outcomes: a step that MUST LAND (a success, or state only
//! a real instruction can produce) or an EXACT error code. A refusal the
//! program itself never answers cannot produce `Some(6012..=6018)`, and an
//! aborted stub cannot land a success. The settlement dependency chain
//! starts at `fund_bond` (a root needs a bond), so on the stub branch each
//! test goes red at its first "must land" settlement step — and the panic
//! message names the sentence and the step.
//!
//! # Two refusals are STRUCTURAL, on purpose
//!
//! Invariants 3 and 7 are enforced by ADDRESSES: a marker (or root) PDA
//! created with plain `init` cannot be created twice, so the refusal comes
//! from account creation — before any handler logic runs — and its error
//! code is the runtime's, not a named `PoolError`. Those legs pin the STATE
//! (exactly one payout; the first root byte-identical) and require the
//! refusal NOT to be one of the program's handler codes: a handler check is
//! a weaker guarantee than the sentence states.
//!
//! # The contract in one table (what Session B implements)
//!
//! | Instruction | Signer | Refuses with |
//! |---|---|---|
//! | `fund_bond(amount)` | backend | — |
//! | `post_root(window, merkle_root, total_payout)` | backend | `RootExceedsVault` (6012) |
//! | `claim(window, leaf_index, depositor, amount, proof)` | backend OR `depositor` | `WrongPayoutDestination` (6014, account constraint), `ExitAuthority` (6009), `InvalidProof` (6013), `RootFrozen` (6015), `ChallengeWindowOpen` (6019), `PayoutExceedsTotal` (6020) |
//! | `challenge(window, evidence)` | ANY key | `ChallengeWindowClosed` (6016) |
//! | `resolve_challenge(window, ruling)` | admin (multisig) | `SlashExceedsBond` (6018) |
//! | `slash_bond(window)` | none (cranks a ruling) | `RootNotProvenFalse` (6017) |
//!
//! Merkle recipe, seeds, account layouts and events: `programs/pool/src/
//! settlement.rs` (module docs). Instruction wire shapes and event layouts
//! are pinned on the host by that module's unit tests.

mod common;

use common::{addrs, events, ixs, merkle, start_with_context};
// A3 migration fixtures hand-build the legacy Anchor account bytes.
use anchor_lang::Discriminator;
use solana_account::{Account, AccountSharedData};
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_program_test::{BanksClient, BanksClientError, ProgramTestContext};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use std::future::Future;

// ---------------------------------------------------------------------------
// Constants — micro-USDC and the error codes this suite pins. The codes are
// LITERALS on purpose (house style: the suites pin Anchor's 6000 + variant
// index), and the const block ties each literal to its variant, so a
// reordered enum is a compile error here — never a silent shift.
// ---------------------------------------------------------------------------

/// One USDC, in integer micro-units (1 minor unit == 1 micro-USDC).
const USDC: u64 = 1_000_000;

const PAUSED: u32 = 6000;
const ZERO_AMOUNT: u32 = 6001;
const EXIT_AUTHORITY: u32 = 6009;
const WRONG_DESTINATION_OWNER: u32 = 6005;
const ROOT_EXCEEDS_VAULT: u32 = 6012;
const INVALID_PROOF: u32 = 6013;
const WRONG_PAYOUT_DESTINATION: u32 = 6014;
const ROOT_FROZEN: u32 = 6015;
const CHALLENGE_WINDOW_CLOSED: u32 = 6016;
const ROOT_NOT_PROVEN_FALSE: u32 = 6017;
const SLASH_EXCEEDS_BOND: u32 = 6018;
const CHALLENGE_WINDOW_OPEN: u32 = 6019;
const PAYOUT_EXCEEDS_TOTAL: u32 = 6020;
const BOND_BELOW_ROOT: u32 = 6021;
const OPERATOR_SELF_CHALLENGE: u32 = 6022;
const RESERVED_BY_ROOT: u32 = 6023;
const CHALLENGE_ALREADY_RULED: u32 = 6024;
const VICTIM_INVALID: u32 = 6025;
const ROOT_EXPIRED: u32 = 6026;
/// The highest `PoolError` code this branch declares.
const LAST_POOL_ERROR: u32 = ROOT_EXPIRED;

/// Anchor's framework code for an instruction name the dispatcher does not
/// know — a public constant of the `ErrorCode` enum.
const ANCHOR_INSTRUCTION_FALLBACK_NOT_FOUND: u32 = 101;
/// Anchor's existing authority mismatch code, also used by migration's admin.
const ANCHOR_CONSTRAINT_HAS_ONE: u32 = 2001;
/// Anchor's input-validation code — the one `migrate_v1` already returns for a
/// wrong-length root list, and the one A-087's duplicate refusal must use.
const ANCHOR_CONSTRAINT_RAW: u32 = 2003;
/// Anchor cannot deserialize a legacy account into the current layout.
const ANCHOR_ACCOUNT_DID_NOT_DESERIALIZE: u32 = 3003;
/// R7a fixes the grace at 432,000 slots for this round (about two days at
/// 400 ms per slot). It becomes a pool parameter before mainnet.
const CLAIM_GRACE_SLOTS: i64 = 432_000;
/// SPL Token's `TokenError::OwnerMismatch` — variant 4, a stable public
/// constant of the Token program (spl-token-interface 2.0.0 `error.rs`).
const TOKEN_OWNER_MISMATCH: u32 = 4;

const _: () = {
    use pool::PoolError as E;
    assert!(E::Paused as u32 + 6000 == PAUSED);
    assert!(E::ZeroAmount as u32 + 6000 == ZERO_AMOUNT);
    assert!(E::ExitAuthority as u32 + 6000 == EXIT_AUTHORITY);
    assert!(E::WrongDestinationOwner as u32 + 6000 == WRONG_DESTINATION_OWNER);
    assert!(E::RootExceedsVault as u32 + 6000 == ROOT_EXCEEDS_VAULT);
    assert!(E::InvalidProof as u32 + 6000 == INVALID_PROOF);
    assert!(E::WrongPayoutDestination as u32 + 6000 == WRONG_PAYOUT_DESTINATION);
    assert!(E::RootFrozen as u32 + 6000 == ROOT_FROZEN);
    assert!(E::ChallengeWindowClosed as u32 + 6000 == CHALLENGE_WINDOW_CLOSED);
    assert!(E::RootNotProvenFalse as u32 + 6000 == ROOT_NOT_PROVEN_FALSE);
    assert!(E::SlashExceedsBond as u32 + 6000 == SLASH_EXCEEDS_BOND);
    assert!(E::ChallengeWindowOpen as u32 + 6000 == CHALLENGE_WINDOW_OPEN);
    assert!(E::PayoutExceedsTotal as u32 + 6000 == PAYOUT_EXCEEDS_TOTAL);
    assert!(E::BondBelowRoot as u32 + 6000 == BOND_BELOW_ROOT);
    assert!(E::OperatorSelfChallenge as u32 + 6000 == OPERATOR_SELF_CHALLENGE);
    assert!(E::ReservedByRoot as u32 + 6000 == RESERVED_BY_ROOT);
    assert!(E::ChallengeAlreadyRuled as u32 + 6000 == CHALLENGE_ALREADY_RULED);
    assert!(E::VictimInvalid as u32 + 6000 == VICTIM_INVALID);
    assert!(E::RootExpired as u32 + 6000 == ROOT_EXPIRED);
};

// The Anchor framework codes this suite pins, tied to Anchor's own enum so a
// renumbering upstream is a compile error here rather than a silent shift.
const _: () = {
    use anchor_lang::error::ErrorCode as A;
    assert!(A::ConstraintHasOne as u32 == ANCHOR_CONSTRAINT_HAS_ONE);
    assert!(A::ConstraintRaw as u32 == ANCHOR_CONSTRAINT_RAW);
    assert!(A::AccountDidNotDeserialize as u32 == ANCHOR_ACCOUNT_DID_NOT_DESERIALIZE);
    assert!(A::InstructionFallbackNotFound as u32 == ANCHOR_INSTRUCTION_FALLBACK_NOT_FOUND);
};

// ---------------------------------------------------------------------------
// Outcome helpers — the two shapes every leg of every test takes.
// ---------------------------------------------------------------------------

/// A step that MUST LAND. On the stub branch this is where each test goes
/// red; the panic names the sentence and the step, so the CI log reads as
/// doctrine rather than as a stack trace.
async fn lands<T>(
    label: &str,
    step: &str,
    outcome: impl Future<Output = Result<T, BanksClientError>>,
) -> T {
    outcome
        .await
        .unwrap_or_else(|e| panic!("{label} — `{step}` must land: {e}"))
}

/// A step that MUST BE REFUSED; returns the bank's error so the caller can
/// pin WHICH refusal (an exact code, or — for the structural refusals —
/// "not one of the handler's").
async fn refused(
    label: &str,
    step: &str,
    outcome: impl Future<Output = Result<(), BanksClientError>>,
) -> BanksClientError {
    outcome
        .await
        .expect_err(&format!("{label} — `{step}` must be REFUSED"))
}

/// Pins a refusal to an EXACT custom error code.
fn assert_code(label: &str, step: &str, err: &BanksClientError, code: u32) {
    assert_eq!(
        common::custom_code(err),
        Some(code),
        "{label} — `{step}` must refuse with custom program error {code}"
    );
}

/// A refusal that must come from ACCOUNT CREATION — a plain-`init` PDA that
/// already exists. Its code is the runtime's, never one of the program's
/// handler checks: invariants 3 and 7 are guaranteed by an address, which
/// no handler logic can weaken.
fn assert_structural_refusal(label: &str, step: &str, err: &BanksClientError) {
    assert!(
        common::custom_code(err).is_none_or(|code| !(6000..=LAST_POOL_ERROR).contains(&code)),
        "{label} — `{step}` must be refused by ACCOUNT CREATION, not by a handler check (got {err})"
    );
}

// ---------------------------------------------------------------------------
// Fixture: one initialized pool and the identities the doctrine names.
// ---------------------------------------------------------------------------

/// An initialized pool with every identity the settlement doctrine needs.
/// The fixture uses ONLY M8 instructions, so building it never goes red on
/// the M11 stubs: each test's first settlement call is explicit.
struct Fixture {
    /// The validator context — kept whole for `warp_to_slot` (invariant 5).
    ctx: ProgramTestContext,
    /// The admin — the multisig's stand-in (a plain key in tests).
    admin: Keypair,
    /// The operator's hot key: bonds, posts roots, opens the assisted door.
    backend: Keypair,
    /// A key that never holds any role — the attacker, the challenger.
    rogue: Keypair,
    renter: Keypair,
    renter_source: Pubkey,
    /// Four depositor identities A..D. Leaf `i` of every tree below names
    /// `depositors[i]`.
    depositors: [Keypair; 4],
    /// A USDC wallet owned by each depositor — where payouts may land.
    dep_wallets: [Pubkey; 4],
    /// The operator's own USDC wallet (bond money comes from here).
    backend_wallet: Pubkey,
    /// A USDC wallet owned by the rogue — where payouts must never land.
    rogue_wallet: Pubkey,
    /// The identity a `RootFalse` ruling names as victim, and their wallet.
    victim: Keypair,
    victim_wallet: Pubkey,
    usdc_mint: Pubkey,
}

impl Fixture {
    fn banks(&self) -> &BanksClient {
        &self.ctx.banks_client
    }

    /// Sends ONE instruction as its own transaction (fee payer = the rig's
    /// funded key, which is also the claim-marker rent payer).
    async fn send(&self, ix: Instruction, signers: &[&Keypair]) -> Result<(), BanksClientError> {
        common::send(self.banks(), &self.ctx.payer, vec![ix], signers).await
    }

    /// Vault USDC.
    async fn vault(&self) -> u64 {
        common::token_balance(self.banks(), &addrs::vault()).await
    }

    /// USDC of any token account.
    async fn wallet(&self, account: &Pubkey) -> u64 {
        common::token_balance(self.banks(), account).await
    }

    /// The operator bond record.
    async fn bond(&self) -> u64 {
        common::bond_amount(self.banks()).await
    }

    /// A posted root, which must exist.
    async fn root(&self, window: u64) -> pool::SettlementRoot {
        common::settlement_root(self.banks(), window)
            .await
            .unwrap_or_else(|| panic!("root for window {window} must exist"))
    }

    /// Leaf `index` of a tree: it names depositor `index` and pays `amount`.
    fn leaf(&self, index: usize, amount: u64) -> merkle::Leaf {
        merkle::Leaf {
            depositor: self.depositors[index].pubkey(),
            amount,
        }
    }

    // ---- instruction builders (each mirrors its Accounts struct) --------

    /// `prepay_renter` — the ONLY USDC inflow (D40), an M8 instruction.
    fn prepay_ix(&self, amount: u64) -> Instruction {
        ixs::prepay_renter(
            &addrs::pool(),
            &self.backend.pubkey(),
            &self.renter.pubkey(),
            &self.renter_source,
            &addrs::vault(),
            &addrs::prepaid(&self.renter.pubkey()),
            &self.renter.pubkey(),
            amount,
        )
    }

    fn fund_bond_ix(&self, amount: u64) -> Instruction {
        ixs::fund_bond(
            &addrs::pool(),
            &self.backend.pubkey(),
            &self.backend_wallet,
            &self.usdc_mint,
            &addrs::bond_vault(),
            &addrs::bond(),
            amount,
        )
    }

    /// `post_root` carrying `declared_total` — what the OPERATOR attests the
    /// root pays. The honest figure is `tree.total()` (invariant 12 makes
    /// the declared total, not the leaves, the ceiling).
    fn post_root_ix(&self, window: u64, tree: &merkle::Tree, declared_total: u64) -> Instruction {
        ixs::post_root(
            &addrs::pool(),
            &self.backend.pubkey(),
            &addrs::root(window),
            &addrs::vault(),
            &addrs::bond(),
            window,
            tree.root(),
            declared_total,
            u32::try_from(tree.leaf_count()).expect("fixture leaf count fits u32"),
        )
    }

    /// The claim-marker rent payer is the rig's funded key, so the DIRECT
    /// door needs nothing from the depositor but a signature.
    #[allow(clippy::too_many_arguments)]
    fn claim_ix(
        &self,
        authority: &Pubkey,
        window: u64,
        leaf_index: u32,
        depositor: &Pubkey,
        destination: &Pubkey,
        amount: u64,
        proof: &[[u8; 32]],
    ) -> Instruction {
        ixs::claim(
            &addrs::pool(),
            authority,
            &addrs::root(window),
            destination,
            &addrs::vault(),
            &addrs::claim_marker(&addrs::root(window), leaf_index),
            &self.ctx.payer.pubkey(),
            window,
            leaf_index,
            depositor,
            amount,
            proof,
        )
    }

    /// Legacy R9 shape, kept green until D4; D4 is authorized to switch these
    /// call sites to the public builders. Sentences 1-25, 29 and 34-36 merely
    /// WALK a dispute and must stay green on main, whose program still declares
    /// the R9 accounts; the R10 legs (26-33) use `final_challenge_ix` instead.
    fn challenge_ix(&self, challenger: &Pubkey, window: u64, evidence: [u8; 32]) -> Instruction {
        let mut ix = self.final_challenge_ix(challenger, window, evidence);
        ix.accounts.push(AccountMeta::new_readonly(
            legacy_marker(&addrs::root(window), challenger),
            false,
        ));
        ix
    }

    /// Legacy R9 shape, kept green until D4 (see [`Fixture::challenge_ix`]).
    fn resolve_ix(&self, window: u64, ruling: ixs::Ruling<'_>) -> Instruction {
        self.legacy_resolve_for(&self.rogue.pubkey(), &self.victim_wallet, window, ruling)
    }

    fn slash_ix(&self, window: u64, destination: &Pubkey) -> Instruction {
        ixs::slash_bond(
            &addrs::pool(),
            &addrs::root(window),
            &addrs::bond_vault(),
            &addrs::bond(),
            destination,
            window,
        )
    }

    // ---- the raw results tests wrap in `lands` / `refused` --------------

    /// An HONEST claim: `tree`'s leaf `leaf`, its own proof and amount, the
    /// leaf's named depositor, opened by `authority` (either door).
    async fn claim(
        &self,
        authority: &Keypair,
        window: u64,
        tree: &merkle::Tree,
        leaf: usize,
        destination: &Pubkey,
    ) -> Result<(), BanksClientError> {
        let named = tree.leaf(leaf);
        self.claim_forged(
            authority,
            window,
            leaf as u32,
            &named.depositor,
            destination,
            named.amount,
            &tree.proof(leaf),
        )
        .await
    }

    /// A claim with EVERY argument chosen by the caller — the shape a
    /// forger uses, and the shape the honest path reduces to.
    #[allow(clippy::too_many_arguments)]
    async fn claim_forged(
        &self,
        authority: &Keypair,
        window: u64,
        leaf_index: u32,
        depositor: &Pubkey,
        destination: &Pubkey,
        amount: u64,
        proof: &[[u8; 32]],
    ) -> Result<(), BanksClientError> {
        self.send(
            self.claim_ix(
                &authority.pubkey(),
                window,
                leaf_index,
                depositor,
                destination,
                amount,
                proof,
            ),
            &[authority],
        )
        .await
    }

    /// `slash_bond(window)` paying `destination` — no signer: it cranks a
    /// ruling that already exists.
    async fn slash(&self, window: u64, destination: &Pubkey) -> Result<(), BanksClientError> {
        self.send(self.slash_ix(window, destination), &[]).await
    }

    // ---- "must land" compound steps ----

    /// Renter money into escrow — funds the vault the root will pay from.
    async fn prepay(&self, label: &str, amount: u64) {
        lands(
            label,
            &format!(
                "fixture: renter prepay of {} USDC (the only inflow)",
                amount / USDC
            ),
            self.send(self.prepay_ix(amount), &[&self.backend, &self.renter]),
        )
        .await;
    }

    /// Bonds `amount` from the operator's own wallet.
    async fn fund_bond(&self, label: &str, amount: u64) {
        lands(
            label,
            &format!(
                "fund_bond {} USDC (a bonded operator backs its roots)",
                amount / USDC
            ),
            self.send(self.fund_bond_ix(amount), &[&self.backend]),
        )
        .await;
    }

    /// Builds the tree over `leaves` and posts its root for `window`,
    /// declaring the honest sum as the total; the returned tree is where
    /// proofs come from.
    async fn post(&self, label: &str, window: u64, leaves: &[merkle::Leaf]) -> merkle::Tree {
        let tree = merkle::Tree::new(leaves);
        self.post_declaring(label, window, &tree, tree.total())
            .await;
        tree
    }

    /// Posts `tree`'s root for `window` while DECLARING `declared_total` as
    /// what it pays — for a root whose leaves sum past its own total
    /// (invariant 12).
    async fn post_declaring(
        &self,
        label: &str,
        window: u64,
        tree: &merkle::Tree,
        declared_total: u64,
    ) {
        lands(
            label,
            &format!(
                "post_root for window {window} ({} leaves summing to {} micro-USDC, declaring {})",
                tree.leaf_count(),
                tree.total(),
                declared_total
            ),
            self.send(
                self.post_root_ix(window, tree, declared_total),
                &[&self.backend],
            ),
        )
        .await;
    }

    /// Moves the clock PAST the challenge window of `window`'s root
    /// (invariant 11): from here on a claim against a root posted BEFORE
    /// this call may pay. Not a program instruction — a clock move the rig
    /// performs between steps.
    async fn pass_challenge_window(&mut self, window: u64) {
        let posted_at = self.root(window).await.posted_at;
        common::warp_past_window(&mut self.ctx, posted_at);
    }

    /// `challenge(window)` by ANY key, with a commitment to a fraud proof.
    async fn challenge(&self, label: &str, who: &Keypair, window: u64) {
        lands(
            label,
            &format!("challenge window {window} (inside the window)"),
            self.send(self.challenge_ix(&who.pubkey(), window, EVIDENCE), &[who]),
        )
        .await;
    }

    /// `resolve_challenge(window, ruling)` by the multisig.
    async fn resolve(&self, label: &str, step: &str, window: u64, ruling: ixs::Ruling<'_>) {
        lands(
            label,
            step,
            self.send(self.resolve_ix(window, ruling), &[&self.admin]),
        )
        .await;
    }
}

/// A challenger's commitment to their off-chain fraud proof — recorded on
/// the root and in the event, never verified on-chain (the chain cannot
/// read the books; the multisig does).
const EVIDENCE: [u8; 32] = [0xE7; 32];

async fn fixture() -> Fixture {
    let ctx = start_with_context().await;
    let banks = &ctx.banks_client;
    let payer = &ctx.payer;
    let usdc_mint = common::create_usdc_mint(banks, payer).await;
    let admin = Keypair::new();
    let backend = Keypair::new();
    let rogue = Keypair::new();
    let renter = Keypair::new();
    let renter_source =
        common::create_token_account(banks, payer, &renter.pubkey(), &usdc_mint).await;
    common::faucet_usdc(banks, payer, &usdc_mint, &renter_source, 500 * USDC).await;
    let depositors = [
        Keypair::new(),
        Keypair::new(),
        Keypair::new(),
        Keypair::new(),
    ];
    let mut dep_wallets = [Pubkey::default(); 4];
    for (index, depositor) in depositors.iter().enumerate() {
        dep_wallets[index] =
            common::create_token_account(banks, payer, &depositor.pubkey(), &usdc_mint).await;
    }
    let backend_wallet =
        common::create_token_account(banks, payer, &backend.pubkey(), &usdc_mint).await;
    common::faucet_usdc(banks, payer, &usdc_mint, &backend_wallet, 100 * USDC).await;
    let rogue_wallet =
        common::create_token_account(banks, payer, &rogue.pubkey(), &usdc_mint).await;
    let victim = Keypair::new();
    let victim_wallet =
        common::create_token_account(banks, payer, &victim.pubkey(), &usdc_mint).await;
    // The backend pays rent for the roots and the bond records.
    common::fund(banks, payer, &backend.pubkey(), 5_000_000_000).await;
    // A-041: initialize is co-signed by the rig's deployment authority.
    common::send(
        banks,
        payer,
        vec![ixs::initialize(
            payer,
            &usdc_mint,
            &admin.pubkey(),
            &backend.pubkey(),
        )],
        &[common::deploy_authority()],
    )
    .await
    .expect("fixture: initialize lands (M8, deployment-authority co-signed)");
    Fixture {
        ctx,
        admin,
        backend,
        rogue,
        renter,
        renter_source,
        depositors,
        dep_wallets,
        backend_wallet,
        rogue_wallet,
        victim,
        victim_wallet,
        usdc_mint,
    }
}

// ===========================================================================
// INVARIANT 1
// ===========================================================================

/// **A root whose total payout exceeds the vault's USDC fails closed and
/// moves nothing.**
///
/// The ceiling is the VAULT BALANCE — the only on-chain fact about what the
/// root can pay from. Over by ONE micro-unit: the program's own
/// `RootExceedsVault`, no root account born, no balance moved (vault, bond,
/// operator wallet). The boundary is strict — a root paying EXACTLY the
/// vault's USDC posts — and posting it moves nothing either.
#[tokio::test]
async fn root_whose_total_payout_exceeds_the_vaults_usdc_fails_closed_and_moves_nothing() {
    const LABEL: &str = "invariant 1";
    let f = fixture().await;
    f.prepay(LABEL, 5 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    // Over by one micro-unit.
    let over = merkle::Tree::new(&[f.leaf(0, 5 * USDC + 1)]);
    let step = "post_root whose total payout is 1 micro-USDC over the vault";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(1, &over, 5 * USDC + 1), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_EXCEEDS_VAULT);

    // "fails closed and moves nothing".
    assert!(
        common::settlement_root(f.banks(), 1).await.is_none(),
        "{LABEL} — a refused root must not exist"
    );
    assert_eq!(
        f.vault().await,
        5 * USDC,
        "{LABEL} — the vault did not move"
    );
    assert_eq!(f.bond().await, 10 * USDC, "{LABEL} — the bond did not move");
    assert_eq!(
        f.wallet(&f.backend_wallet).await,
        90 * USDC,
        "{LABEL} — the operator paid nothing beyond its bond"
    );

    // The boundary: exactly the vault's USDC.
    let exact = merkle::Tree::new(&[f.leaf(0, 5 * USDC)]);
    let step = "control: post_root whose total payout is EXACTLY the vault's USDC";
    lands(
        LABEL,
        step,
        f.send(f.post_root_ix(1, &exact, 5 * USDC), &[&f.backend]),
    )
    .await;
    let root = f.root(1).await;
    assert_eq!(
        root.total_payout,
        5 * USDC,
        "{LABEL} — the boundary root pays the vault exactly"
    );
    assert_eq!(
        root.merkle_root,
        exact.root(),
        "{LABEL} — the posted root is the tree's root"
    );
    assert_eq!(
        root.status,
        pool::RootStatus::Active,
        "{LABEL} — a fresh root is Active"
    );
    assert_eq!(
        f.vault().await,
        5 * USDC,
        "{LABEL} — posting a root moves nothing either"
    );
}

// ===========================================================================
// INVARIANT 2
// ===========================================================================

/// **A claim whose inclusion proof does not verify against the published
/// root is rejected.**
///
/// A VALID proof pays first — the control that makes every later refusal
/// mean something. Then four forgeries, each `InvalidProof`, each leaving
/// the vault and every wallet untouched: another leaf's proof, a tampered
/// amount (the leaf hashes it), a proof cut from a different tree, and the
/// right proof with one byte flipped.
#[tokio::test]
async fn claim_whose_inclusion_proof_does_not_verify_against_the_published_root_is_rejected() {
    const LABEL: &str = "invariant 2";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f
        .post(
            LABEL,
            1,
            &[
                f.leaf(0, 3 * USDC),
                f.leaf(1, 2 * USDC),
                f.leaf(2, USDC),
                f.leaf(3, 4 * USDC),
            ],
        )
        .await;
    // Invariant 11: nothing pays inside the window — the clock moves first.
    f.pass_challenge_window(1).await;
    let a = &f.depositors[0];
    let b = &f.depositors[1];
    let c = &f.depositors[2];

    // CONTROL: a valid proof pays.
    let step = "control: claim leaf 0 with ITS valid proof (direct door)";
    lands(LABEL, step, f.claim(a, 1, &tree, 0, &f.dep_wallets[0])).await;
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — the valid proof paid leaf 0"
    );

    // FORGERY 1 — another leaf's proof.
    let step = "claim leaf 1 with LEAF 0's proof";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            b,
            1,
            1,
            &b.pubkey(),
            &f.dep_wallets[1],
            2 * USDC,
            &tree.proof(0),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    // FORGERY 2 — the right proof, a tampered amount.
    let step = "claim leaf 1 with its own proof but 1 micro-USDC more than the leaf says";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            b,
            1,
            1,
            &b.pubkey(),
            &f.dep_wallets[1],
            2 * USDC + 1,
            &tree.proof(1),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    // FORGERY 3 — a proof cut from a DIFFERENT tree.
    let other = merkle::Tree::new(&[
        f.leaf(0, 9 * USDC),
        f.leaf(1, 8 * USDC),
        f.leaf(2, 7 * USDC),
        f.leaf(3, 6 * USDC),
    ]);
    let step = "claim leaf 2 with a proof cut from a different tree";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            c,
            1,
            2,
            &c.pubkey(),
            &f.dep_wallets[2],
            USDC,
            &other.proof(2),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    // FORGERY 4 — the right proof with ONE byte flipped.
    let mut flipped = tree.proof(2);
    flipped[0][31] ^= 0x01;
    let step = "claim leaf 2 with its own proof, one byte flipped";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(c, 1, 2, &c.pubkey(), &f.dep_wallets[2], USDC, &flipped),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    // Nothing paid but the control: the vault is down by leaf 0 alone, and
    // no refused claim left a marker behind.
    assert_eq!(
        f.vault().await,
        7 * USDC,
        "{LABEL} — only the valid claim was paid"
    );
    for index in 1..4 {
        assert_eq!(
            f.wallet(&f.dep_wallets[index]).await,
            0,
            "{LABEL} — depositor {index} was paid nothing"
        );
        assert!(
            common::claim_marker(f.banks(), &addrs::root(1), index as u32)
                .await
                .is_none(),
            "{LABEL} — a refused claim must leave no marker for leaf {index}"
        );
    }
}

// ===========================================================================
// INVARIANT 3
// ===========================================================================

/// **One leaf funds exactly one claim; a replayed claim is refused.**
///
/// The marker is an ADDRESS — `[claim_marker, root, leaf_index]`, plain
/// `init` — so it can be born once, ever. Leaf 0 is claimed through the
/// ASSISTED door and leaf 1 through the DIRECT door; every replay of
/// either leaf, through EITHER door, is refused by account creation,
/// before any handler logic runs. The address alone is not the whole
/// sentence, though: leaf 0's OWN valid proof, presented under ANOTHER
/// index whose marker does not exist yet, must fail the proof check
/// (`InvalidProof`) — the proof is bound to its position, or one leaf
/// would fund a second claim through a fresh marker. The proof of the
/// sentence is the state: each depositor holds exactly one payout, the
/// vault is down by exactly the two leaves, each leaf has exactly one
/// marker.
#[tokio::test]
async fn one_leaf_funds_exactly_one_claim_a_replayed_claim_is_refused() {
    const LABEL: &str = "invariant 3";
    let mut f = fixture().await;
    f.prepay(LABEL, 7 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f
        .post(LABEL, 1, &[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC)])
        .await;
    // Invariant 11: nothing pays inside the window — the clock moves first.
    f.pass_challenge_window(1).await;
    let a = &f.depositors[0];
    let b = &f.depositors[1];

    // Leaf 0, ASSISTED door: only the backend signs.
    lands(
        LABEL,
        "claim leaf 0 through the ASSISTED door (backend signs)",
        f.claim(&f.backend, 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — leaf 0 paid its depositor"
    );

    // Replays of leaf 0 — through BOTH doors.
    for (door, authority) in [("assisted", &f.backend), ("direct", a)] {
        let step = format!("REPLAY leaf 0 through the {door} door");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &tree, 0, &f.dep_wallets[0]),
        )
        .await;
        assert_structural_refusal(LABEL, &step, &err);
    }
    // THE POSITION-BINDING REPLAY: leaf 0's own leaf and its own VALID
    // proof, presented under ANOTHER index whose marker does not exist
    // yet. The proof must not verify there — otherwise one leaf would fund
    // a second claim through a fresh marker.
    let step = "REPLAY leaf 0's content under ANOTHER index (leaf 1's slot) with its own proof";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            &f.backend,
            1,
            1,
            &a.pubkey(),
            &f.dep_wallets[0],
            3 * USDC,
            &tree.proof(0),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — leaf 0 paid EXACTLY once"
    );
    assert_eq!(
        f.vault().await,
        4 * USDC,
        "{LABEL} — the vault paid leaf 0 once"
    );

    // Leaf 1, DIRECT door: only B's key is in the transaction.
    lands(
        LABEL,
        "claim leaf 1 through the DIRECT door (backend absent)",
        f.claim(b, 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;

    // Replays of leaf 1 — through BOTH doors, the other order.
    for (door, authority) in [("direct", b), ("assisted", &f.backend)] {
        let step = format!("REPLAY leaf 1 through the {door} door");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &tree, 1, &f.dep_wallets[1]),
        )
        .await;
        assert_structural_refusal(LABEL, &step, &err);
    }
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        2 * USDC,
        "{LABEL} — leaf 1 paid EXACTLY once"
    );

    // The markers: one per leaf, naming the leaf's depositor and amount.
    let root = addrs::root(1);
    let marker = common::claim_marker(f.banks(), &root, 0)
        .await
        .expect("leaf 0 has its marker");
    assert_eq!(
        (marker.depositor, marker.amount),
        (a.pubkey(), 3 * USDC),
        "{LABEL} — leaf 0's marker names A and 3 USDC"
    );
    let marker = common::claim_marker(f.banks(), &root, 1)
        .await
        .expect("leaf 1 has its marker");
    assert_eq!(
        (marker.depositor, marker.amount),
        (b.pubkey(), 2 * USDC),
        "{LABEL} — leaf 1's marker names B and 2 USDC"
    );
    assert_eq!(
        f.vault().await,
        2 * USDC,
        "{LABEL} — the vault paid exactly the two leaves, once each"
    );
}

// ===========================================================================
// INVARIANT 4
// ===========================================================================

/// **A payout reaches only the leaf's named depositor, through either
/// door.**
///
/// The two doors pay their named depositors first — the direct door with
/// the backend absent, the assisted door with the depositor absent. Then
/// four attacks on leaf 2, each with its exact refusal: the backend routes
/// to a wallet IT owns (`WrongPayoutDestination` — an account constraint),
/// the backend names itself the depositor (`InvalidProof` — the leaf
/// hashes the depositor's pubkey), a third key opens neither door
/// (`ExitAuthority`), and C's own key aims at a wallet C does not own.
#[tokio::test]
async fn payout_reaches_only_the_leafs_named_depositor_through_either_door() {
    const LABEL: &str = "invariant 4";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f
        .post(
            LABEL,
            1,
            &[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC), f.leaf(2, USDC)],
        )
        .await;
    // Invariant 11: nothing pays inside the window — the clock moves first.
    f.pass_challenge_window(1).await;
    let a = &f.depositors[0];
    let c = &f.depositors[2];
    let operator_before = f.wallet(&f.backend_wallet).await;

    // DIRECT door: only A's key is in the transaction.
    lands(
        LABEL,
        "DIRECT door: A claims leaf 0 with A's own key (backend absent)",
        f.claim(a, 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — the direct door paid A"
    );

    // ASSISTED door: only the backend is in the transaction.
    lands(
        LABEL,
        "ASSISTED door: the backend claims leaf 1 for B (B absent)",
        f.claim(&f.backend, 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        2 * USDC,
        "{LABEL} — the assisted door paid B, not the operator"
    );

    // ATTACK 1 — the backend routes C's leaf to a wallet the BACKEND owns.
    let step = "backend presents leaf 2 but pays a wallet the BACKEND owns";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            &f.backend,
            1,
            2,
            &c.pubkey(),
            &f.backend_wallet,
            USDC,
            &tree.proof(2),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, WRONG_PAYOUT_DESTINATION);

    // ATTACK 2 — the backend names ITSELF the depositor of C's leaf.
    let step = "backend presents leaf 2 naming ITSELF the depositor";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            &f.backend,
            1,
            2,
            &f.backend.pubkey(),
            &f.backend_wallet,
            USDC,
            &tree.proof(2),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);

    // ATTACK 3 — neither door.
    let step = "a third key claims leaf 2 for C";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            &f.rogue,
            1,
            2,
            &c.pubkey(),
            &f.dep_wallets[2],
            USDC,
            &tree.proof(2),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, EXIT_AUTHORITY);

    // ATTACK 4 — C's own key, a wallet C does not own.
    let step = "C's own key, but a wallet C does not own";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(c, 1, 2, &c.pubkey(), &f.rogue_wallet, USDC, &tree.proof(2)),
    )
    .await;
    assert_code(LABEL, step, &err, WRONG_PAYOUT_DESTINATION);

    // Nothing reached anyone but the two named depositors.
    assert_eq!(
        f.wallet(&f.dep_wallets[2]).await,
        0,
        "{LABEL} — C was paid nothing"
    );
    assert_eq!(
        f.wallet(&f.rogue_wallet).await,
        0,
        "{LABEL} — the rogue was paid nothing"
    );
    assert_eq!(
        f.wallet(&f.backend_wallet).await,
        operator_before,
        "{LABEL} — the operator's wallet did not grow"
    );
    assert_eq!(
        f.vault().await,
        5 * USDC,
        "{LABEL} — the vault paid the two named leaves only"
    );
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 2)
            .await
            .is_none(),
        "{LABEL} — a refused payout leaves no marker"
    );
}

// ===========================================================================
// INVARIANT 5
// ===========================================================================

/// **A challenge inside the window freezes that root's payouts until the
/// multisig rules.**
///
/// The opening control is now invariant 11's refusal: inside the window
/// nothing pays at all. Then ANY key challenges and the root turns
/// `Challenged` — B's claim is `RootFrozen` through both doors (a freeze,
/// not merely the window's delay), and neither the challenger nor the
/// operator can lift it. The admin's "stands" ruling returns the root to
/// `Active` AND puts the ruling on record — but ruling R3 (2026-12-05) keeps
/// the original window in force, so B's claim still refuses until it elapses
/// and pays afterwards. The complement closes it: on a second root the clock
/// is warped PAST the window, a challenge is `ChallengeWindowClosed`, and
/// that root pays.
#[tokio::test]
async fn challenge_inside_the_window_freezes_that_roots_payouts_until_the_multisig_rules() {
    const LABEL: &str = "invariant 5";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f
        .post(LABEL, 1, &[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC)])
        .await;
    let a = &f.depositors[0];
    let b = &f.depositors[1];

    // The opening control (invariant 11): inside the window nothing pays —
    // so every payment below is the freeze and the ruling at work, not time.
    let step = "control: A claims leaf 0 INSIDE the challenge window";
    let err = refused(LABEL, step, f.claim(a, 1, &tree, 0, &f.dep_wallets[0])).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        0,
        "{LABEL} — nothing was paid inside the window"
    );
    assert_eq!(
        f.vault().await,
        20 * USDC,
        "{LABEL} — nothing left the vault inside the window"
    );

    // Any key challenges, inside the window.
    f.challenge(LABEL, &f.rogue, 1).await;
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Challenged,
        "{LABEL} — a challenge freezes the root"
    );

    // Frozen through BOTH doors — a freeze, not merely the window's delay.
    for (door, authority) in [("direct", b), ("assisted", &f.backend)] {
        let step = format!("B claims leaf 1 through the {door} door while the root is challenged");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &tree, 1, &f.dep_wallets[1]),
        )
        .await;
        assert_code(LABEL, &step, &err, ROOT_FROZEN);
    }
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        0,
        "{LABEL} — a frozen root pays nobody"
    );
    assert_eq!(
        f.vault().await,
        20 * USDC,
        "{LABEL} — the vault did not move while frozen"
    );

    // Nobody but the multisig rules — not the challenger, not the operator.
    // (No code is pinned here: the refusal is Anchor's `has_one` gate on the
    // admin — a framework constant — and the state proof below is the pin.)
    //
    // The instruction names the ATTEMPTING key as `admin_authority` and that
    // key signs — otherwise the transaction needs the real admin's signature
    // and dies host-side at `Transaction::sign` before `has_one` can fire
    // (founder ruling 2026-11-27, AUDIT A-065).
    for who in [&f.rogue, &f.backend] {
        let step = "a non-multisig key tries to resolve the challenge";
        let ix = ixs::resolve_challenge(
            &addrs::pool(),
            &who.pubkey(), // not the admin: `has_one = admin_authority` must refuse this
            &addrs::root(1),
            &addrs::bond(),
            &f.victim_wallet,
            &f.rogue.pubkey(),
            &f.ctx.payer.pubkey(),
            1,
            ixs::Ruling::Stands,
        );
        refused(LABEL, step, f.send(ix, &[who])).await;
        assert_eq!(
            f.root(1).await.status,
            pool::RootStatus::Challenged,
            "{LABEL} — the freeze holds until the multisig rules"
        );
    }

    // The multisig rules: the root stands. The ruling is ON RECORD and
    // unfreezes the root, but ruling R3 (2026-12-05) keeps the ORIGINAL
    // challenge window in force — the clock has not moved.
    f.resolve(
        LABEL,
        "the multisig rules the root STANDS",
        1,
        ixs::Ruling::Stands,
    )
    .await;
    let root = f.root(1).await;
    assert_eq!(
        root.status,
        pool::RootStatus::Active,
        "{LABEL} — the ruling unfroze the root"
    );
    assert!(
        root.stands_ruled,
        "{LABEL} — the ruling is on record, without waiving the window"
    );
    let step = "B claims leaf 1 after the ruling, still INSIDE the original window";
    let err = refused(LABEL, step, f.claim(b, 1, &tree, 1, &f.dep_wallets[1])).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        0,
        "{LABEL} — stands did not waive the original window"
    );

    // Once the ORIGINAL window has passed, the unfrozen root pays. Rebind B
    // after the mutable clock borrow; the earlier direct-door borrow ends above.
    f.pass_challenge_window(1).await;
    let b = &f.depositors[1];
    lands(
        LABEL,
        "B claims leaf 1 after the original window (payouts resumed)",
        f.claim(b, 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        2 * USDC,
        "{LABEL} — the unfrozen root paid B after the window"
    );

    // The complement: AFTER the window, a challenge is refused.
    let later = f.post(LABEL, 2, &[f.leaf(3, 4 * USDC)]).await;
    f.pass_challenge_window(2).await;
    let step = "challenge window 2 AFTER its challenge window closed";
    let err = refused(
        LABEL,
        step,
        f.send(f.challenge_ix(&f.rogue.pubkey(), 2, EVIDENCE), &[&f.rogue]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_CLOSED);
    assert_eq!(
        f.root(2).await.status,
        pool::RootStatus::Active,
        "{LABEL} — a late challenge freezes nothing"
    );
    let d = &f.depositors[3];
    lands(
        LABEL,
        "D claims leaf 0 of window 2 after its window closed",
        f.claim(d, 2, &later, 0, &f.dep_wallets[3]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[3]).await,
        4 * USDC,
        "{LABEL} — the root past its window still pays"
    );
}

// ===========================================================================
// INVARIANT 6
// ===========================================================================

/// **The bond slashes by exactly the ruled amount for a root proven false,
/// and by nothing otherwise.**
///
/// EXACTLY: a ruling of 2 USDC moves 2 USDC — bond record, bond vault and
/// the victim's wallet agree to the micro-unit — and a second slash of the
/// same root is refused. OTHERWISE: a root never challenged, a root ruled
/// to stand, and a root still awaiting its ruling all refuse
/// (`RootNotProvenFalse`); a ruling larger than the bond refuses
/// (`SlashExceedsBond`) and changes nothing; and a crank aiming the slash
/// at anyone but the recorded victim is refused.
#[tokio::test]
async fn bond_slashes_by_exactly_the_ruled_amount_for_a_root_proven_false_and_by_nothing_otherwise()
{
    const LABEL: &str = "invariant 6";
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    // ---- A root proven false: EXACTLY the ruled amount.
    f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;
    f.resolve(
        LABEL,
        "the multisig rules the root FALSE: 2 USDC to the victim",
        1,
        ixs::Ruling::False {
            slash_amount: 2 * USDC,
            victim: &f.victim.pubkey(),
        },
    )
    .await;
    let root = f.root(1).await;
    assert_eq!(
        root.status,
        pool::RootStatus::ProvenFalse,
        "{LABEL} — a false ruling marks the root"
    );
    assert_eq!(
        root.ruled_slash,
        2 * USDC,
        "{LABEL} — the ruling records its exact amount"
    );
    assert_eq!(
        root.victim,
        f.victim.pubkey(),
        "{LABEL} — the ruling records its victim"
    );
    assert_eq!(
        f.bond().await,
        10 * USDC,
        "{LABEL} — a ruling alone slashes nothing"
    );

    lands(
        LABEL,
        "slash_bond executes the ruled 2 USDC (anyone may crank it)",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    assert_eq!(
        f.bond().await,
        8 * USDC,
        "{LABEL} — the bond fell by EXACTLY the ruled amount"
    );
    assert_eq!(
        f.wallet(&addrs::bond_vault()).await,
        8 * USDC,
        "{LABEL} — the bond vault agrees with the record"
    );
    assert_eq!(
        f.wallet(&f.victim_wallet).await,
        2 * USDC,
        "{LABEL} — the victim received EXACTLY the ruled amount"
    );
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Slashed,
        "{LABEL} — the slash executed once"
    );

    let step = "slash_bond a SECOND time on the same root";
    let err = refused(LABEL, step, f.slash(1, &f.victim_wallet)).await;
    assert_code(LABEL, step, &err, ROOT_NOT_PROVEN_FALSE);

    // ---- By nothing otherwise.
    let one = [f.leaf(0, USDC)];

    // (a) never challenged.
    f.post(LABEL, 2, &one).await;
    let step = "slash_bond a root that was never challenged";
    let err = refused(LABEL, step, f.slash(2, &f.victim_wallet)).await;
    assert_code(LABEL, step, &err, ROOT_NOT_PROVEN_FALSE);

    // (b) challenged, then ruled to stand.
    f.post(LABEL, 3, &one).await;
    f.challenge(LABEL, &f.rogue, 3).await;
    f.resolve(
        LABEL,
        "the multisig rules window 3 STANDS",
        3,
        ixs::Ruling::Stands,
    )
    .await;
    let step = "slash_bond a root the multisig ruled to stand";
    let err = refused(LABEL, step, f.slash(3, &f.victim_wallet)).await;
    assert_code(LABEL, step, &err, ROOT_NOT_PROVEN_FALSE);

    // (c) still challenged — no ruling yet.
    f.post(LABEL, 4, &one).await;
    f.challenge(LABEL, &f.rogue, 4).await;
    let step = "slash_bond a root still awaiting its ruling";
    let err = refused(LABEL, step, f.slash(4, &f.victim_wallet)).await;
    assert_code(LABEL, step, &err, ROOT_NOT_PROVEN_FALSE);
    assert_eq!(
        f.bond().await,
        8 * USDC,
        "{LABEL} — none of the three slashed anything"
    );

    // (d) a ruling may not exceed the bond backing the root.
    let step = "ruling a slash of 1 micro-USDC MORE than the bond";
    let err = refused(
        LABEL,
        step,
        f.send(
            f.resolve_ix(
                4,
                ixs::Ruling::False {
                    slash_amount: 8 * USDC + 1,
                    victim: &f.victim.pubkey(),
                },
            ),
            &[&f.admin],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, SLASH_EXCEEDS_BOND);
    let root = f.root(4).await;
    assert_eq!(
        root.status,
        pool::RootStatus::Challenged,
        "{LABEL} — a refused ruling changes nothing"
    );
    assert_eq!(root.ruled_slash, 0, "{LABEL} — no amount was recorded");

    // (e) The victim is RECORDED, never passed: a crank paying anyone else
    //     is refused, and the same crank then pays the victim.
    f.resolve(
        LABEL,
        "the multisig rules window 4 FALSE: 1 USDC to the victim",
        4,
        ixs::Ruling::False {
            slash_amount: USDC,
            victim: &f.victim.pubkey(),
        },
    )
    .await;
    let step = "slash_bond window 4 paying the ROGUE's wallet";
    let err = refused(LABEL, step, f.slash(4, &f.rogue_wallet)).await;
    assert_code(LABEL, step, &err, WRONG_DESTINATION_OWNER);
    assert_eq!(
        f.bond().await,
        8 * USDC,
        "{LABEL} — a misdirected crank slashed nothing"
    );
    lands(
        LABEL,
        "slash_bond window 4 paying the recorded victim",
        f.slash(4, &f.victim_wallet),
    )
    .await;
    assert_eq!(
        f.wallet(&f.rogue_wallet).await,
        0,
        "{LABEL} — the rogue received nothing"
    );

    // "exactly": the bond paid out precisely the two ruled amounts, and the
    // victim holds precisely them.
    assert_eq!(
        10 * USDC - f.bond().await,
        3 * USDC,
        "{LABEL} — the bond paid exactly 2 + 1 USDC"
    );
    assert_eq!(
        f.wallet(&f.victim_wallet).await,
        3 * USDC,
        "{LABEL} — the victim holds exactly 2 + 1 USDC"
    );
}

// ===========================================================================
// INVARIANT 7
// ===========================================================================

/// Every field of one root account, as one value — "append-only" means
/// every field, so every field is compared.
#[derive(Debug, PartialEq)]
struct RootSnapshot {
    pool: Pubkey,
    window: u64,
    merkle_root: [u8; 32],
    total_payout: u64,
    status: pool::RootStatus,
    posted_at: i64,
    bond: u64,
    challenger: Pubkey,
    evidence: [u8; 32],
    ruled_slash: u64,
    victim: Pubkey,
    stands_ruled: bool,
    paid_out: u64,
    bump: u8,
}

/// Reads a root, every field.
fn snapshot(root: &pool::SettlementRoot) -> RootSnapshot {
    RootSnapshot {
        pool: root.pool,
        window: root.window,
        merkle_root: root.merkle_root,
        total_payout: root.total_payout,
        status: root.status.clone(),
        posted_at: root.posted_at,
        bond: root.bond,
        challenger: root.challenger,
        evidence: root.evidence,
        ruled_slash: root.ruled_slash,
        victim: root.victim,
        stands_ruled: root.stands_ruled,
        paid_out: root.paid_out,
        bump: root.bump,
    }
}

/// **A second root for the same window is refused; roots are append-only.**
///
/// The root is an ADDRESS — `[settlement_root, window]`, plain `init`. A
/// different root for the same window, and the identical root again, both
/// die at account creation and the first root stays identical in every
/// field. The NEXT window appends, leaves the first untouched, and the
/// first root's proofs still pay — history is live, not merely stored.
#[tokio::test]
async fn second_root_for_the_same_window_is_refused_roots_are_append_only() {
    const LABEL: &str = "invariant 7";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    let first = f.post(LABEL, 7, &[f.leaf(0, 3 * USDC)]).await;
    let posted = f.root(7).await;

    // A DIFFERENT root for the same window.
    let replacement = merkle::Tree::new(&[f.leaf(1, 4 * USDC)]);
    let step = "post a DIFFERENT root for window 7";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(7, &replacement, 4 * USDC), &[&f.backend]),
    )
    .await;
    assert_structural_refusal(LABEL, step, &err);
    assert_eq!(
        snapshot(&f.root(7).await),
        snapshot(&posted),
        "{LABEL} — the refused replacement left window 7 identical"
    );

    // The IDENTICAL root again — a second post is a second post.
    let step = "post the IDENTICAL root for window 7 again";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(7, &first, 3 * USDC), &[&f.backend]),
    )
    .await;
    assert_structural_refusal(LABEL, step, &err);
    assert_eq!(
        snapshot(&f.root(7).await),
        snapshot(&posted),
        "{LABEL} — the refused replay left window 7 identical"
    );

    // Append-only: the NEXT window posts, and history is untouched.
    let next = f.post(LABEL, 8, &[f.leaf(2, 2 * USDC)]).await;
    let root = f.root(8).await;
    assert_eq!(
        root.merkle_root,
        next.root(),
        "{LABEL} — window 8 carries its own root"
    );
    assert_eq!(
        root.total_payout,
        2 * USDC,
        "{LABEL} — window 8 carries its own total"
    );
    assert_eq!(
        root.status,
        pool::RootStatus::Active,
        "{LABEL} — window 8 is live"
    );
    assert_eq!(
        snapshot(&f.root(7).await),
        snapshot(&posted),
        "{LABEL} — posting window 8 left window 7 identical"
    );

    // The first root is still LIVE: its proofs still pay — once its window
    // has passed (invariant 11). Window 8 was posted in the same slot, so
    // one clock move passes both.
    f.pass_challenge_window(7).await;
    let a = &f.depositors[0];
    lands(
        LABEL,
        "a claim against the FIRST root still pays after window 8 was posted",
        f.claim(a, 7, &first, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — the first root paid its leaf"
    );
}

// ===========================================================================
// INVARIANT 8
// ===========================================================================

/// One instruction, observed twice: SIMULATED first (the only path that
/// exposes logs), then EXECUTED. The subscriber sees the simulated events;
/// the chain keeps the executed state; invariant 8 is the claim that the
/// two end equal.
#[allow(clippy::too_many_arguments)]
async fn observed(
    f: &Fixture,
    label: &str,
    step: &str,
    ix: Instruction,
    signers: &[&Keypair],
    subscriber: &mut events::Subscriber,
    seen: &mut Vec<&'static str>,
) {
    let logs = common::simulate_logs(f.banks(), &f.ctx.payer, vec![ix.clone()], signers).await;
    let decoded = events::decode(&logs);
    assert!(
        !decoded.is_empty(),
        "{label} — `{step}` emitted NO event: every state change needs one"
    );
    for event in &decoded {
        subscriber.apply(event);
    }
    seen.extend(decoded.iter().map(|event| event.name));
    lands(label, step, f.send(ix, signers)).await;
}

/// **Every state change is reconstructible from emitted events alone.**
///
/// The whole settlement lifecycle runs one state change per step: bond
/// funded twice, vault funded, a root posted, challenged and ruled to
/// stand, the clock past its window, two leaves paid (one per door), a
/// second root posted, challenged, ruled false and slashed. A
/// subscriber that reads ONLY decoded `Program data:` events — never an
/// account — ends with a mirror that must equal the chain: the vault, the
/// bond (record and vault), every field of both roots, and every marker,
/// present and absent. An event census closes the loop: nothing emitted
/// twice, nothing emitted unnamed.
#[tokio::test]
async fn every_state_change_is_reconstructible_from_emitted_events_alone() {
    const LABEL: &str = "invariant 8";
    let mut f = fixture().await; // nothing has happened yet
    let mut subscriber = events::Subscriber::default();
    let mut seen: Vec<&'static str> = Vec::new();

    observed(
        &f,
        LABEL,
        "fund_bond 4 USDC",
        f.fund_bond_ix(4 * USDC),
        &[&f.backend],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "fund_bond 6 USDC more",
        f.fund_bond_ix(6 * USDC),
        &[&f.backend],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "renter prepay 10 USDC",
        f.prepay_ix(10 * USDC),
        &[&f.backend, &f.renter],
        &mut subscriber,
        &mut seen,
    )
    .await;

    let tree = merkle::Tree::new(&[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC), f.leaf(2, USDC)]);
    observed(
        &f,
        LABEL,
        "post_root window 1",
        f.post_root_ix(1, &tree, tree.total()),
        &[&f.backend],
        &mut subscriber,
        &mut seen,
    )
    .await;

    // Invariant 11: nothing pays inside the window. The lifecycle takes the
    // challenge-and-ruling path FIRST, then moves the clock.
    observed(
        &f,
        LABEL,
        "challenge window 1",
        f.challenge_ix(&f.rogue.pubkey(), 1, EVIDENCE),
        &[&f.rogue],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "resolve window 1: the root stands",
        f.resolve_ix(1, ixs::Ruling::Stands),
        &[&f.admin],
        &mut subscriber,
        &mut seen,
    )
    .await;

    // The clock passes the window. Not a program instruction: no event.
    f.pass_challenge_window(1).await;

    let a = &f.depositors[0];
    let b = &f.depositors[1];
    observed(
        &f,
        LABEL,
        "claim leaf 0 of window 1 (assisted door)",
        f.claim_ix(
            &f.backend.pubkey(),
            1,
            0,
            &a.pubkey(),
            &f.dep_wallets[0],
            3 * USDC,
            &tree.proof(0),
        ),
        &[&f.backend],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "claim leaf 1 of window 1 (direct door)",
        f.claim_ix(
            &b.pubkey(),
            1,
            1,
            &b.pubkey(),
            &f.dep_wallets[1],
            2 * USDC,
            &tree.proof(1),
        ),
        &[b],
        &mut subscriber,
        &mut seen,
    )
    .await;

    // Window 2 is posted AT the warped slot: a challenge window of its own.
    let later = merkle::Tree::new(&[f.leaf(3, USDC)]);
    observed(
        &f,
        LABEL,
        "post_root window 2",
        f.post_root_ix(2, &later, later.total()),
        &[&f.backend],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "challenge window 2",
        f.challenge_ix(&f.victim.pubkey(), 2, EVIDENCE),
        &[&f.victim],
        &mut subscriber,
        &mut seen,
    )
    .await;
    let victim = f.victim.pubkey();
    observed(
        &f,
        LABEL,
        "resolve window 2: false, 2 USDC to the victim",
        f.resolve_ix(
            2,
            ixs::Ruling::False {
                slash_amount: 2 * USDC,
                victim: &victim,
            },
        ),
        &[&f.admin],
        &mut subscriber,
        &mut seen,
    )
    .await;
    observed(
        &f,
        LABEL,
        "slash_bond window 2",
        f.slash_ix(2, &f.victim_wallet),
        &[],
        &mut subscriber,
        &mut seen,
    )
    .await;

    // ---- The mirror built from events ALONE, against the chain.
    assert_eq!(
        subscriber.vault,
        f.vault().await,
        "{LABEL} — the vault rebuilt from events equals the chain"
    );
    assert_eq!(
        subscriber.bond,
        f.bond().await,
        "{LABEL} — the bond record rebuilt from events equals the chain"
    );
    assert_eq!(
        subscriber.bond,
        f.wallet(&addrs::bond_vault()).await,
        "{LABEL} — the bond vault rebuilt from events equals the chain"
    );

    for window in [1u64, 2u64] {
        let chain = f.root(window).await;
        let mirror = subscriber
            .roots
            .get(&window)
            .unwrap_or_else(|| panic!("{LABEL} — the events never described window {window}"));
        assert_eq!(
            mirror.merkle_root, chain.merkle_root,
            "{LABEL} — window {window}: merkle_root"
        );
        assert_eq!(
            mirror.total_payout, chain.total_payout,
            "{LABEL} — window {window}: total_payout"
        );
        assert_eq!(
            mirror.posted_at, chain.posted_at,
            "{LABEL} — window {window}: posted_at"
        );
        assert_eq!(mirror.bond, chain.bond, "{LABEL} — window {window}: bond");
        assert_eq!(
            mirror.challenger, chain.challenger,
            "{LABEL} — window {window}: challenger"
        );
        assert_eq!(
            mirror.evidence, chain.evidence,
            "{LABEL} — window {window}: evidence"
        );
        assert_eq!(
            mirror.ruled_slash, chain.ruled_slash,
            "{LABEL} — window {window}: ruled_slash"
        );
        assert_eq!(
            mirror.victim, chain.victim,
            "{LABEL} — window {window}: victim"
        );
        assert_eq!(
            mirror.stands_ruled, chain.stands_ruled,
            "{LABEL} — window {window}: stands_ruled"
        );
        assert_eq!(
            mirror.paid_out, chain.paid_out,
            "{LABEL} — window {window}: paid_out"
        );
        assert_eq!(
            subscriber.status[&window], chain.status,
            "{LABEL} — window {window}: status"
        );
    }

    // Markers: every paid leaf, with its depositor and amount.
    for (window, leaf, depositor, amount) in [
        (1u64, 0u32, &f.depositors[0], 3 * USDC),
        (1, 1, &f.depositors[1], 2 * USDC),
    ] {
        let chain = common::claim_marker(f.banks(), &addrs::root(window), leaf)
            .await
            .unwrap_or_else(|| panic!("{LABEL} — leaf {leaf} of window {window} has a marker"));
        let mirror = subscriber.markers.get(&(window, leaf)).unwrap_or_else(|| {
            panic!("{LABEL} — the events never described leaf {leaf} of window {window}")
        });
        assert_eq!(
            (mirror.depositor, mirror.amount),
            (chain.depositor, chain.amount),
            "{LABEL} — marker for leaf {leaf} of window {window} rebuilt from events equals the chain"
        );
        assert_eq!(
            (chain.depositor, chain.amount),
            (depositor.pubkey(), amount),
            "{LABEL} — marker for leaf {leaf} of window {window} names the leaf"
        );
    }
    // Unpaid leaves: no marker on chain, none in the mirror.
    for (window, leaf) in [(1u64, 2u32), (2, 0)] {
        assert!(
            !subscriber.markers.contains_key(&(window, leaf)),
            "{LABEL} — no event paid leaf {leaf} of window {window}"
        );
        assert!(
            common::claim_marker(f.banks(), &addrs::root(window), leaf)
                .await
                .is_none(),
            "{LABEL} — leaf {leaf} of window {window} has no marker"
        );
    }
    assert_eq!(
        subscriber.markers.len(),
        2,
        "{LABEL} — exactly two leaves were paid"
    );

    // Event census: each state change emitted exactly its event.
    for (name, count) in [
        ("BondFunded", 2),
        ("PrepayRecorded", 1),
        ("RootPosted", 2),
        ("ClaimPaid", 2),
        ("RootChallenged", 2),
        ("ChallengeResolved", 2),
        ("BondSlashed", 1),
    ] {
        assert_eq!(
            seen.iter().filter(|seen_name| **seen_name == name).count(),
            count,
            "{LABEL} — `{name}` emitted exactly {count} time(s)"
        );
    }
    assert_eq!(
        seen.len(),
        12,
        "{LABEL} — twelve steps, twelve events, none unaccounted"
    );
}

// ===========================================================================
// INVARIANT 9
// ===========================================================================

/// What the TOKEN LAYER says about the registry and the money — the value
/// invariant 9 compares before and after the whole settlement lifecycle.
#[derive(Debug, PartialEq, Eq)]
struct Registry {
    /// Total supply of the claim mint (the registry's record).
    supply: u64,
    /// Depositor A's claim row.
    claim_row_a: u64,
    /// Rule 9 still ON: the Token-2022 NonTransferable extension.
    non_transferable: bool,
    /// The one mint authority the pool PDA holds still points at the pool.
    authority_is_pool: bool,
    /// Total supply of the USDC mint — nobody minted receipts as USDC.
    usdc_supply: u64,
}

async fn registry(f: &Fixture) -> Registry {
    use spl_token_2022_interface::extension::non_transferable::NonTransferable;
    use spl_token_2022_interface::extension::{BaseStateWithExtensions, StateWithExtensions};
    use spl_token_2022_interface::state as token22_state;

    let banks = f.banks();
    let mint_ai = f
        .banks()
        .get_account(addrs::claim_mint())
        .await
        .expect("bank answers")
        .expect("claim mint exists");
    let mint = StateWithExtensions::<token22_state::Mint>::unpack(&mint_ai.data)
        .expect("claim mint parses");
    Registry {
        supply: common::claim_supply(&mint_ai.data),
        claim_row_a: common::token_2022_balance(banks, &addrs::claim(&f.depositors[0].pubkey()))
            .await,
        non_transferable: mint.get_extension::<NonTransferable>().is_ok(),
        authority_is_pool: !mint.base.mint_authority.is_none()
            && mint.base.mint_authority.unwrap().as_ref() == addrs::pool().as_ref(),
        usdc_supply: common::v3_supply(
            &banks
                .get_account(f.usdc_mint)
                .await
                .expect("bank answers")
                .expect("usdc mint exists")
                .data,
        ),
    }
}

/// **Settlement mints no transferable receipt.**
///
/// A payout is MONEY, not a token: through post, claim, challenge, ruling
/// and slash, the registry's supply, the depositor's claim row and the
/// USDC supply do not move by a micro-unit, and the claim mint — the one
/// mint the pool controls — keeps its NonTransferable extension and its
/// authority. What the depositor receives is exactly the leaf's USDC. Two
/// roots carry the two paths: window 1 is claimed past its challenge window
/// (invariant 11); window 2 is posted at the warped slot, so it has a
/// window of its own to be challenged in, then ruled false and slashed.
#[tokio::test]
async fn settlement_mints_no_transferable_receipt() {
    const LABEL: &str = "invariant 9";
    let mut f = fixture().await;
    let a = &f.depositors[0];

    // A's registry row: a non-zero record whose survival is the point.
    lands(
        LABEL,
        "fixture: record A's 10 USDC contribution (M8 — a record, not money)",
        f.send(
            ixs::record_contribution(
                &addrs::pool(),
                &f.backend.pubkey(),
                &a.pubkey(),
                &addrs::claim_mint(),
                &addrs::claim(&a.pubkey()),
                10 * USDC,
            ),
            &[&f.backend],
        ),
    )
    .await;
    f.prepay(LABEL, 10 * USDC).await;
    let before = registry(&f).await;
    assert_eq!(
        before.supply,
        10 * USDC,
        "{LABEL} — the registry holds A's record"
    );
    assert!(
        before.non_transferable,
        "{LABEL} — the claim mint starts NonTransferable (rule 9)"
    );
    assert!(
        before.authority_is_pool,
        "{LABEL} — the pool PDA is the mint authority"
    );

    // The lifecycle, with the token layer compared after every instruction.
    f.fund_bond(LABEL, 10 * USDC).await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — bonding minted nothing"
    );

    // Window 1 — the CLAIM path: nothing pays before its window passes.
    let tree = f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — posting a root minted nothing"
    );
    f.pass_challenge_window(1).await;
    lands(
        LABEL,
        "A claims leaf 0",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — a payout minted nothing"
    );
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — the payout is USDC, exactly the leaf's amount"
    );

    // Window 2 — the CHALLENGE path: posted at the warped slot, so it sits
    // inside a challenge window of its own.
    f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — posting a second root minted nothing"
    );
    f.challenge(LABEL, &f.rogue, 2).await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — a challenge minted nothing"
    );
    f.resolve(
        LABEL,
        "the multisig rules window 2 FALSE: 1 USDC to the victim",
        2,
        ixs::Ruling::False {
            slash_amount: USDC,
            victim: &f.victim.pubkey(),
        },
    )
    .await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — a ruling minted nothing"
    );
    lands(LABEL, "slash_bond window 2", f.slash(2, &f.victim_wallet)).await;
    assert_eq!(
        registry(&f).await,
        before,
        "{LABEL} — a slash minted nothing"
    );
}

// ===========================================================================
// INVARIANT 10
// ===========================================================================

/// **No single key and no upgrade authority can move vault funds; only a
/// satisfied program instruction can.**
///
/// The structural fact first: the vault's token authority is the POOL PDA.
/// Then three single keys each try a RAW transfer out of the vault — the
/// backend, the admin, and the deployment (upgrade) authority itself —
/// and the Token program refuses each with `OwnerMismatch`. No backdoor
/// instruction answers either. The control is the other half of the
/// sentence: a VALID claim — a satisfied program instruction — is what
/// moves the vault, and it moves it exactly once, to the named depositor.
#[tokio::test]
async fn no_single_key_and_no_upgrade_authority_can_move_vault_funds_only_a_satisfied_program_instruction_can()
 {
    const LABEL: &str = "invariant 10";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;

    // The structural fact: no key signs for the vault.
    let vault_ai = f
        .banks()
        .get_account(addrs::vault())
        .await
        .expect("bank answers")
        .expect("vault exists");
    assert_eq!(
        common::v3_owner(&vault_ai.data),
        addrs::pool(),
        "{LABEL} — the vault's authority is the pool PDA, not any key"
    );

    // Three single keys, three raw transfers — all bypassing the program.
    for (who, authority) in [
        ("the backend key", &f.backend),
        ("the admin (multisig stand-in) key", &f.admin),
        (
            "the DEPLOYMENT (upgrade) authority key",
            common::deploy_authority(),
        ),
    ] {
        let step = format!("a raw Token transfer out of the vault signed by {who}");
        let err = refused(
            LABEL,
            &step,
            f.send(
                common::ixs::raw_v3_transfer(
                    &addrs::vault(),
                    &f.rogue_wallet,
                    &authority.pubkey(),
                    USDC,
                ),
                &[authority],
            ),
        )
        .await;
        assert_code(LABEL, &step, &err, TOKEN_OWNER_MISMATCH);
    }

    // No backdoor: the dispatcher does not know a `sweep_vault`.
    let hopeful = common::ix(
        "sweep_vault",
        (USDC,),
        vec![
            AccountMeta::new(addrs::pool(), false),
            AccountMeta::new_readonly(f.admin.pubkey(), true),
            AccountMeta::new(addrs::vault(), false),
            AccountMeta::new(f.rogue_wallet, false),
            AccountMeta::new_readonly(common::TOKEN_V3, false),
        ],
    );
    let step = "the admin calls a hopeful `sweep_vault` instruction";
    let err = refused(LABEL, step, f.send(hopeful, &[&f.admin])).await;
    assert_code(LABEL, step, &err, ANCHOR_INSTRUCTION_FALLBACK_NOT_FOUND);
    assert_eq!(
        f.vault().await,
        10 * USDC,
        "{LABEL} — no key and no backdoor moved the vault"
    );

    // The other half: ONLY a satisfied program instruction moves it.
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    assert_eq!(
        f.vault().await,
        10 * USDC,
        "{LABEL} — bonding and posting moved nothing"
    );
    // Invariant 11: nothing pays inside the window — the clock moves first.
    f.pass_challenge_window(1).await;
    let a = &f.depositors[0];
    lands(
        LABEL,
        "a SATISFIED instruction — a valid claim — moves vault funds",
        f.claim(a, 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.vault().await,
        7 * USDC,
        "{LABEL} — the claim moved exactly the leaf's amount"
    );
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — and it reached the named depositor"
    );
    assert_eq!(
        f.wallet(&f.rogue_wallet).await,
        0,
        "{LABEL} — nothing reached anyone else"
    );
}

// ===========================================================================
// INVARIANT 11  (GO-gate ruling, 2026-11-26)
// ===========================================================================

/// **No payout leaves the vault before the challenge window has passed.**
///
/// A root's payouts used to be live from posting. The GO gate closed that
/// door, and the reason is the rest of the design: the backend key posts
/// roots AND opens the assisted door, a leaf may name any pubkey, the only
/// ceiling is the vault, and the bond is unrelated to the vault — a
/// compromised backend could drain the vault before anyone could challenge.
/// So inside the window the claim refuses through BOTH doors with
/// `ChallengeWindowOpen` and moves nothing: no wallet, not the vault, no
/// marker, `paid_out` still zero. After the clock passes the window, the
/// SAME claim — same leaf, same proof, same door — pays. (The other way
/// through the window, the multisig ruling the root stands, is test 5.)
#[tokio::test]
async fn no_payout_leaves_the_vault_before_the_challenge_window_has_passed() {
    const LABEL: &str = "invariant 11";
    let mut f = fixture().await;
    f.prepay(LABEL, 5 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;

    // Inside the window: both doors refuse, and nothing moves.
    for (door, authority) in [("direct", &f.depositors[0]), ("assisted", &f.backend)] {
        let step = format!("A claims leaf 0 through the {door} door INSIDE the challenge window");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &tree, 0, &f.dep_wallets[0]),
        )
        .await;
        assert_code(LABEL, &step, &err, CHALLENGE_WINDOW_OPEN);
    }
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        0,
        "{LABEL} — nothing reached the depositor inside the window"
    );
    assert_eq!(
        f.vault().await,
        5 * USDC,
        "{LABEL} — nothing left the vault inside the window"
    );
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 0)
            .await
            .is_none(),
        "{LABEL} — a refused claim writes no marker"
    );
    let root = f.root(1).await;
    assert_eq!(
        (root.status, root.paid_out),
        (pool::RootStatus::Active, 0),
        "{LABEL} — the root is merely waiting; nothing was paid out"
    );

    // The clock passes the window: the SAME claim pays.
    f.pass_challenge_window(1).await;
    lands(
        LABEL,
        "the SAME claim after the challenge window has passed",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_wallets[0]).await,
        3 * USDC,
        "{LABEL} — once the window has passed, the claim pays"
    );
    assert_eq!(
        f.vault().await,
        2 * USDC,
        "{LABEL} — the vault paid exactly the leaf, and only now"
    );
    assert_eq!(
        f.root(1).await.paid_out,
        3 * USDC,
        "{LABEL} — the payout is on the root's record (invariant 12)"
    );
}

// ===========================================================================
// INVARIANT 12  (GO-gate ruling, 2026-11-26)
// ===========================================================================

/// **A root never pays out more than its declared total.**
///
/// The declared total is the operator's ATTESTATION; the leaves are what
/// claimants present, and only claims reveal any gap between them. A tree
/// whose leaves sum to 6 USDC is posted DECLARING 4 USDC: claims are valid
/// (right proof, right door, window passed) one by one until the root has
/// paid exactly its declared 4 — the leaf that would overshoot refuses with
/// `PayoutExceedsTotal` and moves nothing, a smaller leaf that fits still
/// pays, and once the total is reached every leaf refuses. The vault gave 4,
/// never 6.
#[tokio::test]
async fn a_root_never_pays_out_more_than_its_declared_total() {
    const LABEL: &str = "invariant 12";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    // Leaves sum to 6 USDC; the root DECLARES 4 USDC.
    let tree = merkle::Tree::new(&[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC), f.leaf(2, USDC)]);
    f.post_declaring(LABEL, 1, &tree, 4 * USDC).await;
    let root = f.root(1).await;
    assert_eq!(
        (root.total_payout, root.paid_out),
        (4 * USDC, 0),
        "{LABEL} — the root declares 4 USDC and has paid nothing"
    );
    f.pass_challenge_window(1).await;

    // 3 USDC fits (3 ≤ 4).
    lands(
        LABEL,
        "A claims leaf 0: 3 USDC of a declared 4",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(
        f.root(1).await.paid_out,
        3 * USDC,
        "{LABEL} — the payout is counted on the root"
    );

    // B's 2 USDC does NOT fit (3 + 2 > 4) — although B's leaf is in the
    // tree and B's proof is valid.
    let step = "B claims leaf 1: 2 USDC on top of 3 would pass the declared 4";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, PAYOUT_EXCEEDS_TOTAL);
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        0,
        "{LABEL} — the overshooting claim paid nothing"
    );
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 1)
            .await
            .is_none(),
        "{LABEL} — the overshooting claim wrote no marker"
    );
    assert_eq!(
        f.vault().await,
        7 * USDC,
        "{LABEL} — the refused claim moved nothing"
    );

    // C's 1 USDC fits exactly (3 + 1 = 4): the root has now paid EXACTLY
    // its declared total.
    lands(
        LABEL,
        "C claims leaf 2: 1 USDC completes the declared 4 exactly",
        f.claim(&f.depositors[2], 1, &tree, 2, &f.dep_wallets[2]),
    )
    .await;
    let root = f.root(1).await;
    assert_eq!(
        root.paid_out, root.total_payout,
        "{LABEL} — the root paid out EXACTLY its declared total"
    );
    assert_eq!(
        f.vault().await,
        6 * USDC,
        "{LABEL} — the vault gave exactly the declared total, although the leaves sum to 6"
    );

    // Past the total, every remaining leaf refuses.
    let step = "B claims leaf 1 again, on a root that has paid its declared total";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, PAYOUT_EXCEEDS_TOTAL);
    assert_eq!(
        f.wallet(&f.dep_wallets[1]).await,
        0,
        "{LABEL} — B was never paid"
    );
    assert_eq!(
        f.wallet(&f.dep_wallets[2]).await,
        USDC,
        "{LABEL} — C was paid once"
    );
}

// ===========================================================================
// SESSION A2 — the SAT-3 fixes as doctrine (2026-12-05)
// ===========================================================================

/// Additive A2 builders. They extend the existing fixture without changing
/// any of the twelve original tests or their helpers.
impl Fixture {
    /// A renter refund through either existing door, to the renter's own
    /// USDC source account. The root-reservation rule must hold on both.
    fn refund_ix(&self, authority: &Pubkey, amount: u64) -> Instruction {
        ixs::refund_renter(
            &addrs::pool(),
            authority,
            &self.renter_source,
            &addrs::vault(),
            &addrs::prepaid(&self.renter.pubkey()),
            &self.renter.pubkey(),
            amount,
        )
    }

    /// Sends the renter refund with whichever door `authority` opens.
    async fn refund(&self, authority: &Keypair, amount: u64) -> Result<(), BanksClientError> {
        self.send(self.refund_ix(&authority.pubkey(), amount), &[authority])
            .await
    }

    /// A false ruling carrying the victim's token account after the existing
    /// account list. This is the A-074/R6 input: the program can check that
    /// the account belongs to the named victim on the pool's USDC mint.
    ///
    /// Legacy R9 shape, kept green until D4 (see [`Fixture::challenge_ix`]).
    fn resolve_false_ix(
        &self,
        window: u64,
        slash_amount: u64,
        victim: &Pubkey,
        victim_token_account: &Pubkey,
    ) -> Instruction {
        self.legacy_resolve_for(
            &self.rogue.pubkey(),
            victim_token_account,
            window,
            ixs::Ruling::False {
                slash_amount,
                victim,
            },
        )
    }

    /// Sends a false ruling with its victim token account, signed by admin.
    async fn resolve_false(
        &self,
        window: u64,
        slash_amount: u64,
        victim: &Pubkey,
        victim_token_account: &Pubkey,
    ) -> Result<(), BanksClientError> {
        self.send(
            self.resolve_false_ix(window, slash_amount, victim, victim_token_account),
            &[&self.admin],
        )
        .await
    }
}

// ===========================================================================
// INVARIANT 13 — A-068
// ===========================================================================

/// Finding A-068; pure fix, no ruling required. **A leaf verifies at exactly
/// ONE index.** The root stores its leaf count at posting, so every index is
/// below that count and the proof walk consumes the index exactly. The honest
// index still pays; a one-leaf tree's empty proof pays once, not everywhere.
// RED on main at 1492a115: index 2^d+i pays the same leaf again, the odd
// tree's self-paired leaf pays at its phantom index, and an empty proof pays
// at u32::MAX; no leaf-count or consumed-index refusal exists.
#[tokio::test]
async fn a_leaf_verifies_at_exactly_one_index() {
    const LABEL: &str = "invariant 13 (A-068)";
    let mut f = fixture().await;
    f.prepay(LABEL, 40 * USDC).await;
    f.fund_bond(LABEL, 40 * USDC).await;

    // Extra declared headroom ensures the old program's missing index check,
    // not invariant 12's payout ceiling, is what these attack legs exercise.
    let two = merkle::Tree::new(&[f.leaf(0, USDC), f.leaf(1, 3 * USDC)]);
    f.post_declaring(LABEL, 1, &two, 8 * USDC).await;
    let five_leaves = [
        f.leaf(0, USDC),
        f.leaf(1, USDC),
        f.leaf(2, USDC),
        f.leaf(3, USDC),
        f.leaf(0, 2 * USDC),
    ];
    let five = merkle::Tree::new(&five_leaves);
    f.post_declaring(LABEL, 2, &five, 10 * USDC).await;
    let one = merkle::Tree::new(&[f.leaf(2, 2 * USDC)]);
    f.post_declaring(LABEL, 3, &one, 4 * USDC).await;
    assert_eq!(two.proof(0).len(), 1, "the two-leaf tree has depth 1");
    assert_eq!(five.proof(4).len(), 3, "the five-leaf tree has depth 3");
    assert_eq!(
        five.proof(4)[0],
        merkle::leaf_hash(&five_leaves[4]),
        "leaf 4 is self-paired"
    );
    assert!(one.proof(0).is_empty(), "a one-leaf proof is empty");
    // All three roots were posted in one program-test slot, so this passes
    // every window without making any challenged root payable.
    f.pass_challenge_window(1).await;

    let a = &f.depositors[0];
    lands(
        LABEL,
        "honest control: leaf 0 at its own index 0",
        f.claim(a, 1, &two, 0, &f.dep_wallets[0]),
    )
    .await;
    let step = "the SAME leaf and proof at index 2^1 + 0 = 2";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(a, 1, 2, &a.pubkey(), &f.dep_wallets[0], USDC, &two.proof(0)),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 2)
            .await
            .is_none(),
        "{LABEL} — the phantom index has no marker"
    );
    lands(
        LABEL,
        "the other honest leaf still pays at index 1",
        f.claim(&f.depositors[1], 1, &two, 1, &f.dep_wallets[1]),
    )
    .await;

    lands(
        LABEL,
        "honest control: the five-leaf tree's last leaf at index 4",
        f.claim(a, 2, &five, 4, &f.dep_wallets[0]),
    )
    .await;
    let step = "the self-paired leaf at phantom index 5 (below 2^3)";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            a,
            2,
            5,
            &a.pubkey(),
            &f.dep_wallets[0],
            2 * USDC,
            &five.proof(4),
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);
    assert!(
        common::claim_marker(f.banks(), &addrs::root(2), 5)
            .await
            .is_none(),
        "{LABEL} — a self-pair creates no sixth leaf"
    );

    let c = &f.depositors[2];
    lands(
        LABEL,
        "honest control: a one-leaf tree's EMPTY proof pays at index 0",
        f.claim(c, 3, &one, 0, &f.dep_wallets[2]),
    )
    .await;
    let step = "the one-leaf tree's empty proof at u32::MAX";
    let err = refused(
        LABEL,
        step,
        f.claim_forged(
            c,
            3,
            u32::MAX,
            &c.pubkey(),
            &f.dep_wallets[2],
            2 * USDC,
            &[],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, INVALID_PROOF);
    let step = "replay the one leaf at its honest index 0";
    let err = refused(LABEL, step, f.claim(c, 3, &one, 0, &f.dep_wallets[2])).await;
    assert_structural_refusal(LABEL, step, &err);
    assert_eq!(
        f.wallet(&f.dep_wallets[2]).await,
        2 * USDC,
        "{LABEL} — the one leaf paid exactly once"
    );
    assert_eq!(
        f.vault().await,
        32 * USDC,
        "{LABEL} — only the four honest leaves paid (1 + 3 + 2 + 2 USDC)"
    );
}

// ===========================================================================
// INVARIANT 14 — A-069 / R1
// ===========================================================================

/// Finding A-069, ruling R1. **A pause halts `post_root`, both `claim`
/// doors, `prepay_renter`, `refund_renter` and `fund_bond` with `Paused`;
/// `challenge`, `resolve_challenge` and `slash_bond` still land so a dispute
/// can be resolved during an incident.**
// RED on main at 1492a115: prepay, refund and fund_bond obey Paused, but a
// paused claim still pays and post_root still posts. Dispute calls land today.
#[tokio::test]
async fn a_pause_halts_money_movement_but_leaves_dispute_resolution_usable() {
    const LABEL: &str = "invariant 14 (A-069/R1)";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 20 * USDC).await;
    let claims = f
        .post(LABEL, 1, &[f.leaf(0, 2 * USDC), f.leaf(1, 2 * USDC)])
        .await;
    f.pass_challenge_window(1).await;
    // Posted after the warp: this root is inside its own window and can be
    // challenged, ruled and slashed while the pool is paused.
    f.post(LABEL, 2, &[f.leaf(2, USDC)]).await;
    lands(
        LABEL,
        "the admin pauses the pool",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;

    for (step, outcome) in [
        (
            "prepay_renter while paused",
            f.send(f.prepay_ix(USDC), &[&f.backend, &f.renter]),
        ),
        (
            "fund_bond while paused",
            f.send(f.fund_bond_ix(USDC), &[&f.backend]),
        ),
    ] {
        let err = refused(LABEL, step, outcome).await;
        assert_code(LABEL, step, &err, PAUSED);
    }
    let step = "refund_renter through the DIRECT door while paused";
    let err = refused(LABEL, step, f.refund(&f.renter, USDC)).await;
    assert_code(LABEL, step, &err, PAUSED);

    // The incident-response half remains usable, including the bond payout.
    f.challenge(LABEL, &f.rogue, 2).await;
    lands(
        LABEL,
        "resolve_challenge while paused",
        f.resolve_false(2, USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "slash_bond while paused",
        f.slash(2, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.bond().await, 19 * USDC, "the dispute slash executed");
    assert_eq!(f.wallet(&f.victim_wallet).await, USDC);

    for (door, authority, leaf, destination) in [
        ("direct", &f.depositors[0], 0, &f.dep_wallets[0]),
        ("assisted", &f.backend, 1, &f.dep_wallets[1]),
    ] {
        let step = format!("claim through the {door} door while paused");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &claims, leaf, destination),
        )
        .await;
        assert_code(LABEL, &step, &err, PAUSED);
    }
    let paused_post = merkle::Tree::new(&[f.leaf(3, USDC)]);
    let step = "post_root while paused";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(3, &paused_post, USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, PAUSED);
    assert!(
        common::settlement_root(f.banks(), 3).await.is_none(),
        "{LABEL} — a paused post creates no root"
    );
}

// ===========================================================================
// INVARIANT 15 — A-070 / R2
// ===========================================================================

/// Finding A-070, ruling R2. **A root whose declared total exceeds the bond
/// refuses at posting with `BondBelowRoot`; a zero bond refuses with
/// `ZeroAmount`.** The window-length parameter is separate pre-mainnet work.
// RED on main at 1492a115: a 1-USDC bond backs a 10-USDC root, and a real
// bond record reduced to zero by a full slash still backs another root.
#[tokio::test]
async fn a_root_may_not_exceed_its_bond_and_a_zero_bond_refuses() {
    const LABEL: &str = "invariant 15 (A-070/R2)";
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, USDC).await;
    let too_large = merkle::Tree::new(&[f.leaf(0, 10 * USDC)]);
    let step = "post a 10-USDC root over a 1-USDC bond";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(1, &too_large, 10 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);
    assert!(
        common::settlement_root(f.banks(), 1).await.is_none(),
        "{LABEL} — an underbonded root is not born"
    );

    let exact = merkle::Tree::new(&[f.leaf(0, USDC)]);
    lands(
        LABEL,
        "boundary control: declared total exactly equals the bond",
        f.send(f.post_root_ix(2, &exact, USDC), &[&f.backend]),
    )
    .await;

    // Make a REAL zero-bond record through the public instructions: fund 1,
    // post and rule a 1-USDC root false, then execute its full slash.
    let z = fixture().await;
    z.prepay(LABEL, 10 * USDC).await;
    z.fund_bond(LABEL, USDC).await;
    z.post(LABEL, 9, &[z.leaf(0, USDC)]).await;
    z.challenge(LABEL, &z.rogue, 9).await;
    lands(
        LABEL,
        "fixture: rule 1 USDC false so the whole bond can be slashed",
        z.resolve_false(9, USDC, &z.victim.pubkey(), &z.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "fixture: slash the whole bond, leaving a live record of ZERO",
        z.slash(9, &z.victim_wallet),
    )
    .await;
    assert_eq!(z.bond().await, 0, "the zero-bond record really exists");
    let tree = merkle::Tree::new(&[z.leaf(0, USDC)]);
    let step = "post a root with a ZERO bond";
    let err = refused(
        LABEL,
        step,
        z.send(z.post_root_ix(1, &tree, USDC), &[&z.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, ZERO_AMOUNT);
}

// ===========================================================================
// INVARIANT 16 — A-071 / R3
// ===========================================================================

/// Finding A-071, ruling R3. **A `RootStands` ruling unfreezes the root but
/// does NOT waive its original `posted_at + window`; the challenger is
/// recorded, and the backend may not challenge its own root.**
// RED on main at 1492a115: stands_ruled waives the window and pays at once;
// the backend's own challenge lands. The challenger is recorded today.
#[tokio::test]
async fn a_stands_ruling_unfreezes_without_waiving_the_window_and_the_backend_may_not_self_challenge()
 {
    const LABEL: &str = "invariant 16 (A-071/R3)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;
    assert_eq!(
        f.root(1).await.challenger,
        f.rogue.pubkey(),
        "{LABEL} — the challenger is recorded on the root"
    );
    f.resolve(
        LABEL,
        "the multisig rules the root STANDS",
        1,
        ixs::Ruling::Stands,
    )
    .await;
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Active,
        "{LABEL} — stands unfreezes the root"
    );

    let step = "claim after stands but still INSIDE the original window";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(f.vault().await, 10 * USDC, "no early payout leaked");
    f.pass_challenge_window(1).await;
    lands(
        LABEL,
        "the SAME claim after the original posted_at + window",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_wallets[0]).await, 3 * USDC);

    f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    let step = "the backend challenges its OWN root";
    let err = refused(
        LABEL,
        step,
        f.send(
            f.challenge_ix(&f.backend.pubkey(), 2, EVIDENCE),
            &[&f.backend],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, OPERATOR_SELF_CHALLENGE);
    assert_eq!(
        f.root(2).await.status,
        pool::RootStatus::Active,
        "{LABEL} — self-challenge does not freeze the root"
    );
}

// ===========================================================================
// INVARIANT 17 — A-072 / R4
// ===========================================================================

/// Finding A-072, ruling R4. **A root's unpaid declared total is reserved:
/// a refund may not take the vault below the sum reserved by all Active and
/// Challenged roots; money a root promised cannot be refunded.** Paying the
/// roots in full releases that reservation.
// RED on main at 1492a115: the breaching refund lands under one Active and
// one Challenged root; refunds consult only the renter's prepaid record.
#[tokio::test]
async fn money_a_root_has_promised_cannot_be_refunded() {
    const LABEL: &str = "invariant 17 (A-072/R4)";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 20 * USDC).await;
    let active = f.post(LABEL, 1, &[f.leaf(0, 6 * USDC)]).await;
    let challenged = f.post(LABEL, 2, &[f.leaf(1, 4 * USDC)]).await;
    f.challenge(LABEL, &f.rogue, 2).await;
    assert_eq!(
        (f.root(1).await.status, f.root(2).await.status),
        (pool::RootStatus::Active, pool::RootStatus::Challenged),
        "{LABEL} — the reservation covers BOTH live statuses"
    );

    lands(
        LABEL,
        "control: a 5-USDC refund leaves 15 >= the reserved 6 + 4",
        f.refund(&f.renter, 5 * USDC),
    )
    .await;
    let step = "refund 6 USDC: it would leave 9 below the reserved 10";
    let err = refused(LABEL, step, f.refund(&f.renter, 6 * USDC)).await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);
    assert_eq!(
        f.vault().await,
        15 * USDC,
        "the refused refund moved nothing"
    );

    f.pass_challenge_window(1).await;
    f.resolve(
        LABEL,
        "rule the second root stands after its window",
        2,
        ixs::Ruling::Stands,
    )
    .await;
    lands(
        LABEL,
        "pay the Active root in full (6 USDC)",
        f.claim(&f.depositors[0], 1, &active, 0, &f.dep_wallets[0]),
    )
    .await;
    lands(
        LABEL,
        "pay the formerly Challenged root in full (4 USDC)",
        f.claim(&f.depositors[1], 2, &challenged, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(f.root(1).await.paid_out, 6 * USDC);
    assert_eq!(f.root(2).await.paid_out, 4 * USDC);
    assert_eq!(f.vault().await, 5 * USDC);
    lands(
        LABEL,
        "with both roots paid in full the reservation is released: refund 5",
        f.refund(&f.backend, 5 * USDC),
    )
    .await;
    assert_eq!(f.vault().await, 0, "only the unreserved remainder refunded");
}

// ===========================================================================
// INVARIANT 18 — A-073 / R5
// ===========================================================================

/// Finding A-073, ruling R5. **One challenge per challenger per root: after
/// a `RootStands` ruling the same key's second challenge on that root refuses
/// with `ChallengeAlreadyRuled`; a first challenge lands, and no challenge
/// expires by the clock.**
// RED on main at 1492a115: stands resets Active and the same key immediately
// re-freezes the same root. An unanswered challenge already survives the clock.
#[tokio::test]
async fn one_challenge_per_challenger_per_root_and_no_challenge_expires_by_the_clock() {
    const LABEL: &str = "invariant 18 (A-073/R5)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;
    f.resolve(
        LABEL,
        "the multisig rules the first challenge STANDS",
        1,
        ixs::Ruling::Stands,
    )
    .await;
    let step = "the SAME challenger's SECOND challenge on the SAME root";
    let err = refused(
        LABEL,
        step,
        f.send(f.challenge_ix(&f.rogue.pubkey(), 1, EVIDENCE), &[&f.rogue]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_ALREADY_RULED);
    assert_eq!(f.root(1).await.status, pool::RootStatus::Active);

    // The same challenger has a FIRST challenge on a different root. A million
    // slots do not answer it, expire it, or make its claim payable.
    let later = f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    f.challenge(LABEL, &f.rogue, 2).await;
    let posted_at = f.root(2).await.posted_at;
    f.ctx
        .warp_to_slot(u64::try_from(posted_at + 1_000_000).expect("positive slot"))
        .expect("the clock warps far beyond the window");
    let step = "claim on an unanswered challenge a million slots later";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 2, &later, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);
    f.resolve(
        LABEL,
        "the multisig can still rule after a million slots",
        2,
        ixs::Ruling::Stands,
    )
    .await;
}

// ===========================================================================
// INVARIANT 19 — A-074 / R6
// ===========================================================================

/// Finding A-074, ruling R6. **At ruling time the victim may not be the
/// backend and must own a USDC token account on the pool's mint; the ruling
/// receives that account so its owner can be checked.** A stuck ProvenFalse
/// recovery instruction is follow-up work, not part of this sentence.
// RED on main at 1492a115: a valid extra token-account meta is ignored, and
// rulings naming the backend, an accountless key, or a foreign-mint account
// all land without a victim check.
#[tokio::test]
async fn a_rulings_victim_must_not_be_the_backend_and_must_own_a_pool_usdc_account() {
    const LABEL: &str = "invariant 19 (A-074/R6)";
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    for window in 1..=4 {
        f.post(LABEL, window, &[f.leaf(0, USDC)]).await;
        f.challenge(LABEL, &f.rogue, window).await;
    }

    lands(
        LABEL,
        "valid control: a false ruling naming the victim and ITS USDC account",
        f.resolve_false(1, USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "the valid ruling's slash pays that victim",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.wallet(&f.victim_wallet).await, USDC);

    let step = "a ruling naming the BACKEND as victim";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(2, USDC, &f.backend.pubkey(), &f.backend_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, VICTIM_INVALID);
    assert_eq!(f.root(2).await.status, pool::RootStatus::Challenged);

    // This fresh key owns no USDC account. Passing somebody else's account
    // must not manufacture the required ownership proof.
    let accountless = Keypair::new();
    let step = "a ruling whose victim owns NO USDC account on the pool mint";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(3, USDC, &accountless.pubkey(), &f.rogue_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, VICTIM_INVALID);
    assert_eq!(f.root(3).await.status, pool::RootStatus::Challenged);

    // Owner alone is insufficient: the account must also be on the POOL's
    // mint, not merely a same-decimals token account owned by the victim.
    let foreign_mint = common::create_usdc_mint(f.banks(), &f.ctx.payer).await;
    let foreign_wallet =
        common::create_token_account(f.banks(), &f.ctx.payer, &f.victim.pubkey(), &foreign_mint)
            .await;
    let step = "a ruling supplied with the victim's account on a FOREIGN mint";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(4, USDC, &f.victim.pubkey(), &foreign_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, VICTIM_INVALID);
    assert_eq!(f.root(4).await.status, pool::RootStatus::Challenged);
}

// ===========================================================================
// INVARIANT 20 — A-075
// ===========================================================================

/// Finding A-075; pure fix, no ruling required. **A ruling's slash amount is
/// checked against the LIVE bond, net of amounts already ruled on unexecuted
/// ProvenFalse roots; excess is `SlashExceedsBond`, and a ruling within it
/// lands.**
// RED on main at 1492a115: both roots read their stale 10-USDC snapshots, so
// a 6-USDC pending ruling followed by another 5-USDC ruling lands.
#[tokio::test]
async fn a_ruling_is_capped_by_live_bond_net_of_unexecuted_rulings() {
    const LABEL: &str = "invariant 20 (A-075)";
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    for window in 1..=2 {
        f.post(LABEL, window, &[f.leaf(0, USDC)]).await;
        f.challenge(LABEL, &f.rogue, window).await;
    }
    lands(
        LABEL,
        "rule window 1 false for 6 USDC (not executed yet)",
        f.resolve_false(1, 6 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    assert_eq!(f.bond().await, 10 * USDC, "a ruling alone moves no bond");

    let step = "rule window 2 false for 5: live 10 net of pending 6 leaves 4";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(2, 5 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, SLASH_EXCEEDS_BOND);
    assert_eq!(f.root(2).await.status, pool::RootStatus::Challenged);
    lands(
        LABEL,
        "boundary control: a 4-USDC ruling fits the unreserved live bond",
        f.resolve_false(2, 4 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "slash the 6-USDC ruling",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "slash the 4-USDC ruling",
        f.slash(2, &f.victim_wallet),
    )
    .await;
    assert_eq!(
        f.bond().await,
        0,
        "the two valid rulings total the live bond"
    );
    assert_eq!(f.wallet(&f.victim_wallet).await, 10 * USDC);
}

// ===========================================================================
// INVARIANT 21 — A-076
// ===========================================================================

/// Finding A-076; pure fix, no ruling required. **A zero-amount claim and a
/// zero-total root both refuse with `ZeroAmount`.**
// RED on main at 1492a115: the zero claim lands and writes a marker, and the
// zero-total root posts; neither handler has its ZeroAmount check.
#[tokio::test]
async fn a_zero_amount_claim_and_a_zero_total_root_refuse_with_zeroamount() {
    const LABEL: &str = "invariant 21 (A-076)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f.post(LABEL, 1, &[f.leaf(0, 0), f.leaf(1, USDC)]).await;
    f.pass_challenge_window(1).await;
    let step = "claim a zero-amount leaf";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_code(LABEL, step, &err, ZERO_AMOUNT);
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 0)
            .await
            .is_none(),
        "{LABEL} — zero writes no paid marker"
    );
    lands(
        LABEL,
        "honest control: the nonzero leaf still pays",
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;

    let hollow = merkle::Tree::new(&[f.leaf(2, 0)]);
    let step = "post a root whose declared total is ZERO";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(2, &hollow, 0), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, ZERO_AMOUNT);
    assert!(
        common::settlement_root(f.banks(), 2).await.is_none(),
        "{LABEL} — a zero-total root is not born"
    );
}

// ===========================================================================
// INVARIANT 22 — A-077 (the two moved regression pins)
// ===========================================================================

/// Finding A-077; pure suite pins. **A challenged root stays frozen after
/// its window until ruled; `resolve_challenge` on a non-challenged root
/// refuses with `RootFrozen`.** Both A-077 sentences move here unchanged in
/// substance from `m11_audit_c.rs`; that file's originals remain untouched.
// GREEN on main at 1492a115 BY DESIGN: these are regression pins, not new
// refusals. They are red respectively on SAT-3 mutants m1 and m3.
#[tokio::test]
async fn a_challenged_root_stays_frozen_until_ruled_and_resolve_challenge_requires_a_challenge() {
    const LABEL: &str = "invariant 22 (A-077 pins)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    // Pin 1: neither claim door opens merely because the window ended.
    let tree = f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;
    f.pass_challenge_window(1).await;
    for (door, authority) in [("direct", &f.depositors[0]), ("assisted", &f.backend)] {
        let step = format!("{door} claim on a challenged root AFTER its window");
        let err = refused(
            LABEL,
            &step,
            f.claim(authority, 1, &tree, 0, &f.dep_wallets[0]),
        )
        .await;
        assert_code(LABEL, &step, &err, ROOT_FROZEN);
    }
    assert_eq!(f.vault().await, 10 * USDC);
    f.resolve(
        LABEL,
        "a stands ruling still lands after the window",
        1,
        ixs::Ruling::Stands,
    )
    .await;
    lands(
        LABEL,
        "and the ruled root unfreezes",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;

    // The false-ruling half also survives the clock and executes normally.
    f.post(LABEL, 3, &[f.leaf(2, USDC)]).await;
    f.challenge(LABEL, &f.rogue, 3).await;
    f.pass_challenge_window(3).await;
    lands(
        LABEL,
        "a false ruling after the window",
        f.resolve_false(3, USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(LABEL, "and its slash", f.slash(3, &f.victim_wallet)).await;

    // Pin 2: an Active, never-challenged root has nothing to resolve. Neither
    // ruling may rewrite it or open its still-running challenge window.
    let unchallenged = f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    let step = "resolve STANDS on an Active root";
    let err = refused(
        LABEL,
        step,
        f.send(f.resolve_ix(2, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);
    let step = "resolve FALSE on an Active root";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(2, USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);
    let step = "claim after the refused rulings, still inside the window";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 2, &unchallenged, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    let root = f.root(2).await;
    assert_eq!(root.status, pool::RootStatus::Active);
    assert!(!root.stands_ruled, "no waiver leaked in");
    assert_eq!(root.ruled_slash, 0, "no slash was recorded");
}

// ===========================================================================
// SESSION A3 — the second round of fixes as doctrine (2026-12-06)
// SESSION A4 — the third round (R10-R13) amends 26, 27, 28, 30 and appends
// 31-36; the builders below carry BOTH account shapes the round straddles.
// ===========================================================================

/// The R9 marker address `[b"ruled", root, challenger]`, derived from the seed
/// LITERAL so this file keeps compiling after Session D4 removes `SEED_RULED`
/// and `RuledChallenger` from the program. R10 forbids the account; sentence
/// 26 asserts that no such account exists after a stands ruling.
fn legacy_marker(root: &Pubkey, challenger: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(
        &[b"ruled", root.as_ref(), challenger.as_ref()],
        &common::program_id(),
    )
    .0
}

/// A3/A4 fixture builders. Existing instruction shapes stay untouched; the two
/// challenge/ruling shapes below are the R10 final shape (public builders) and
/// the legacy R9 wrapper the unchanged sentences still need on main.
impl Fixture {
    /// `expire_root` is a permissionless crank: only the transaction fee payer
    /// signs, while the instruction itself names just the pool and root.
    async fn expire(&self, window: u64) -> Result<(), BanksClientError> {
        self.send(ixs::expire_root(&addrs::pool(), &addrs::root(window)), &[])
            .await
    }

    /// Reads the two accounting counters introduced by Session D.
    async fn reservation_counters(&self) -> (u64, u64) {
        let ai = self
            .banks()
            .get_account(addrs::pool())
            .await
            .expect("bank answers")
            .expect("pool exists");
        let pool: pool::Pool = anchor_lang::AccountDeserialize::try_deserialize(&mut &ai.data[..])
            .expect("pool deserializes");
        (pool.reserved_by_roots, pool.pending_slash)
    }

    /// The FINAL (R10) challenge shape: exactly what the public
    /// `ixs::challenge` builds — pool, challenger, root, clock. No marker.
    fn final_challenge_ix(&self, who: &Pubkey, window: u64, evidence: [u8; 32]) -> Instruction {
        ixs::challenge(&addrs::pool(), who, &addrs::root(window), window, evidence)
    }

    /// The FINAL (R10) ruling shape with an explicit victim token account:
    /// exactly what the public `ixs::resolve_challenge` builds — pool, admin,
    /// root, bond, victim token account. No marker, no payer, no system program.
    fn final_resolve_for(
        &self,
        victim_token_account: &Pubkey,
        window: u64,
        ruling: ixs::Ruling<'_>,
    ) -> Instruction {
        ixs::resolve_challenge(
            &addrs::pool(),
            &self.admin.pubkey(),
            &addrs::root(window),
            &addrs::bond(),
            victim_token_account,
            &self.rogue.pubkey(),
            &self.ctx.payer.pubkey(),
            window,
            ruling,
        )
    }

    /// The FINAL (R10) ruling shape with the fixture's own victim wallet.
    fn final_resolve_ix(&self, window: u64, ruling: ixs::Ruling<'_>) -> Instruction {
        self.final_resolve_for(&self.victim_wallet, window, ruling)
    }

    /// Legacy R9 shape, kept green until D4; D4 is authorized to switch these
    /// call sites to the public builders. It is the R10 ruling plus the three
    /// accounts main's program still declares: the recorded challenger's
    /// writable marker, a writable signer rent payer and the system program.
    fn legacy_resolve_for(
        &self,
        challenger: &Pubkey,
        victim_token_account: &Pubkey,
        window: u64,
        ruling: ixs::Ruling<'_>,
    ) -> Instruction {
        let mut ix = self.final_resolve_for(victim_token_account, window, ruling);
        ix.accounts.push(AccountMeta::new(
            legacy_marker(&addrs::root(window), challenger),
            false,
        ));
        ix.accounts
            .push(AccountMeta::new(self.ctx.payer.pubkey(), true));
        ix.accounts.push(AccountMeta::new_readonly(
            solana_system_interface::program::ID,
            false,
        ));
        ix
    }

    /// Raw account bytes for layout-sensitive migration and pause assertions.
    async fn account_data(&self, address: &Pubkey) -> Vec<u8> {
        self.banks()
            .get_account(*address)
            .await
            .expect("bank answers")
            .unwrap_or_else(|| panic!("account {address} exists"))
            .data
    }
}

// ===========================================================================
// INVARIANT 23 — A-080 (two moved regression pins)
// ===========================================================================

/// Finding A-080; pure suite pins. **A false ruling releases its root's
/// refund reservation, by balance; an executed slash frees its bond capacity
/// for the next ruling, by balance.** The two C2 pins run here without
/// changing their originals in `m11_audit_c.rs`.
// GREEN on main at 4f077d7 BY DESIGN: cc49476 already releases both counters.
// These sentences are red respectively on C2 mutants m4 and m6.
#[tokio::test]
async fn a_false_ruling_releases_refund_reservation_and_an_executed_slash_frees_ruling_capacity() {
    const LABEL: &str = "invariant 23 (A-080 pins)";

    // Pin 1: the whole vault is promised, then a false ruling frees it.
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f.post(LABEL, 1, &[f.leaf(0, 10 * USDC)]).await;
    let step = "refund while the whole vault is reserved by a live root";
    let err = refused(LABEL, step, f.refund(&f.renter, USDC)).await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);
    f.challenge(LABEL, &f.rogue, 1).await;
    lands(
        LABEL,
        "rule the root false for 2 USDC",
        f.resolve_false(1, 2 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    let renter_before = f.wallet(&f.renter_source).await;
    lands(
        LABEL,
        "the false ruling releases the reservation: refund the whole vault",
        f.refund(&f.renter, 10 * USDC),
    )
    .await;
    assert_eq!(f.wallet(&f.renter_source).await - renter_before, 10 * USDC);
    assert_eq!(f.vault().await, 0);
    assert_eq!(
        f.reservation_counters().await,
        (0, 2 * USDC),
        "the refund reservation is gone; the unexecuted slash remains pending"
    );
    lands(
        LABEL,
        "the false ruling still slashes",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.wallet(&f.victim_wallet).await, 2 * USDC);
    assert_eq!(f.reservation_counters().await, (0, 0));
    f.pass_challenge_window(1).await;
    let step = "a claim on the false root after its window";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);

    // Pin 2: an EXECUTED 6-USDC ruling leaves a live 4-USDC bond, all of
    // which the next ruling may use. A stale pending counter would refuse it.
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, USDC)]).await;
    f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;
    f.challenge(LABEL, &f.rogue, 2).await;
    lands(
        LABEL,
        "rule window 1 false for 6 USDC",
        f.resolve_false(1, 6 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    let step = "rule window 2 false for 5 USDC while 6 is pending";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(2, 5 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    assert_code(LABEL, step, &err, SLASH_EXCEEDS_BOND);
    lands(
        LABEL,
        "execute the 6-USDC slash",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.bond().await, 4 * USDC);
    assert_eq!(
        f.reservation_counters().await,
        (USDC, 0),
        "only window 2's live promise remains; no executed slash stays pending"
    );
    lands(
        LABEL,
        "the executed slash frees capacity: rule the whole live 4-USDC bond false",
        f.resolve_false(2, 4 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "execute the second slash",
        f.slash(2, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.bond().await, 0);
    assert_eq!(f.reservation_counters().await, (0, 0));
    assert_eq!(f.wallet(&f.victim_wallet).await, 10 * USDC);
}

// ===========================================================================
// INVARIANT 24 — A-079
// ===========================================================================

/// Posts the same deterministic tree at two leaf counts and observes only its
/// `RootPosted` event. The mirror receives decoded events, never root bytes.
async fn observed_leaf_count(leaf_count: u32) -> (Vec<u8>, u32, Option<u32>) {
    let f = fixture().await;
    f.prepay("invariant 24 fixture", 10 * USDC).await;
    f.fund_bond("invariant 24 fixture", 10 * USDC).await;
    let tree = merkle::Tree::new(&[
        merkle::Leaf {
            depositor: Pubkey::new_from_array([0x11; 32]),
            amount: USDC,
        },
        merkle::Leaf {
            depositor: Pubkey::new_from_array([0x22; 32]),
            amount: 3 * USDC,
        },
    ]);
    let ix = ixs::post_root(
        &addrs::pool(),
        &f.backend.pubkey(),
        &addrs::root(1),
        &addrs::vault(),
        &addrs::bond(),
        1,
        tree.root(),
        4 * USDC,
        leaf_count,
    );
    let logs =
        common::simulate_logs(f.banks(), &f.ctx.payer, vec![ix.clone()], &[&f.backend]).await;
    lands(
        "invariant 24 (A-079)",
        "post the observed root",
        f.send(ix, &[&f.backend]),
    )
    .await;
    let decoded = events::decode(&logs);
    let body = events::one(&decoded, "RootPosted").body.clone();
    let mut subscriber = events::Subscriber::default();
    for event in &decoded {
        subscriber.apply(event);
    }
    let mirrored = subscriber
        .roots
        .get(&1)
        .expect("RootPosted creates the events-only root mirror")
        .leaf_count;
    (body, f.root(1).await.leaf_count, mirrored)
}

/// Finding A-079; pure fix. **`RootPosted` carries `leaf_count`, so two roots
/// differing only in that count emit different bytes and the suite's
/// events-only mirror reconstructs the count.**
// RED on main at 4f077d7: both RootPosted bodies are 64 bytes and identical;
// the mirror's leaf_count is None because the event field does not exist.
#[tokio::test]
async fn root_posted_carries_leaf_count_and_the_events_only_mirror_rebuilds_it() {
    const LABEL: &str = "invariant 24 (A-079)";
    let (two_body, two_chain, two_mirror) = observed_leaf_count(2).await;
    let (nine_body, nine_chain, nine_mirror) = observed_leaf_count(9).await;
    assert_eq!(
        (two_chain, nine_chain),
        (2, 9),
        "two different chain states"
    );
    assert_eq!(
        two_body.len(),
        8 + 32 + 8 + 8 + 8 + 4,
        "{LABEL} — RootPosted appends the u32 leaf count"
    );
    assert_eq!(nine_body.len(), two_body.len());
    assert_eq!(
        &two_body[..64],
        &nine_body[..64],
        "every older field is identical"
    );
    assert_ne!(
        two_body, nine_body,
        "{LABEL} — different leaf counts must produce different event bytes"
    );
    assert_eq!(events::u32_at(&two_body, 64), 2);
    assert_eq!(events::u32_at(&nine_body, 64), 9);
    assert_eq!(
        two_mirror,
        Some(2),
        "the mirror rebuilds 2 from events alone"
    );
    assert_eq!(
        nine_mirror,
        Some(9),
        "the mirror rebuilds 9 from events alone"
    );
}

// ===========================================================================
// INVARIANT 25 — A-082
// ===========================================================================

/// Finding A-082; pure fix. **A ruling's victim must be an on-curve address:
/// an off-curve PDA refuses with `VictimInvalid` even when it owns a pool-USDC
/// account; the same ruling shape with an on-curve victim lands and slashes.**
// RED on main at 4f077d7: the off-curve PDA ruling lands because R6 checks
// only victim != backend and token-account owner/mint, not victim.is_on_curve().
#[tokio::test]
async fn a_rulings_victim_must_be_on_curve_even_when_a_pda_owns_a_pool_usdc_account() {
    const LABEL: &str = "invariant 25 (A-082)";
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, USDC)]).await;
    f.challenge(LABEL, &f.rogue, 1).await;

    let pda_victim = addrs::pool();
    assert!(!pda_victim.is_on_curve(), "the victim really is a PDA");
    let sink =
        common::create_token_account(f.banks(), &f.ctx.payer, &pda_victim, &f.usdc_mint).await;
    let step = "rule false with an OFF-CURVE victim that owns a pool-USDC account";
    let err = refused(
        LABEL,
        step,
        f.resolve_false(1, 4 * USDC, &pda_victim, &sink),
    )
    .await;
    assert_code(LABEL, step, &err, VICTIM_INVALID);
    assert_eq!(f.root(1).await.status, pool::RootStatus::Challenged);
    assert_eq!(f.wallet(&sink).await, 0, "no bond reaches the PDA");
    assert_eq!(f.bond().await, 10 * USDC, "a refused ruling moves no bond");

    lands(
        LABEL,
        "control: the SAME shape with an ON-CURVE victim lands",
        f.resolve_false(1, 4 * USDC, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    lands(
        LABEL,
        "and its slash pays that victim",
        f.slash(1, &f.victim_wallet),
    )
    .await;
    assert_eq!(f.wallet(&f.victim_wallet).await, 4 * USDC);
    assert_eq!(f.bond().await, 6 * USDC);
}

// ===========================================================================
// INVARIANT 26 — A-085 / R10 (Session A4 amendment; the R9 sentence it
// replaces is kept in the doc comment as history)
// ===========================================================================

/// Finding A-085, ruling R10. **Three stands rulings admit a root's disputes;
/// the root is then final and a fourth challenge by ANY key refuses with
/// `ChallengeAlreadyRuled`. The back-to-back refusal for the last ruled
/// challenger still holds, and a ruling creates NO account: the ruling's
/// account list is pool, admin, root, bond, victim token account — no marker,
/// no rent payer, no system program — and no marker address is ever born.**
///
/// The root's new byte: `ruled_rounds: u8` at offset 231, incremented by every
/// stands ruling; `challenged_at: i64` at offset 232 (0 until challenged).
/// Final layout: `SettlementRoot` = 248 bytes (231 + `ruled_rounds` + `challenged_at` + `lapse_extension`).
///
/// Check order, ruled by the founder 2026-12-07: the WINDOW is checked before
/// the ROUNDS. After the effective end every key — including the last ruled
/// challenger — refuses `ChallengeWindowClosed`, final root or not; before the
/// end, at three rounds, every key refuses `ChallengeAlreadyRuled`.
///
/// HISTORY — the R9 sentence this replaces (Session A3, 2026-12-06; re-ruled by
/// the founder 2026-12-06): "One challenge per challenger per root is made
/// true by a marker `[SEED_RULED, root, challenger]`, initialized by every
/// stands ruling. k1 and k2 may each challenge once; k1's later challenge is
/// `ChallengeAlreadyRuled`; a third key may challenge; after the effective
/// window every key is `ChallengeWindowClosed`." A-085 then showed the marker
/// itself is griefable — anyone can fund the PDA beforehand and make a stands
/// ruling impossible — so the founder dropped the account and capped the rounds.
// RED on main at fbf72bb: the program still requires the R9 accounts, so the
// R10 challenge shape is refused with Anchor 3005 (AccountNotEnoughKeys) at
// the FIRST challenge; the root is 231 bytes (no ruled_rounds, no
// challenged_at); and after three stands rulings a fourth challenge by a
// fresh key LANDS, because only the latest challenger is remembered.
#[tokio::test]
async fn three_stands_rulings_admit_a_roots_disputes_and_a_fourth_challenge_by_any_key_refuses() {
    const LABEL: &str = "invariant 26 (A-085/R10)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 3 * USDC)]).await;
    // A second root posted in the SAME slot and never challenged: the "not
    // final" half of the window-before-rounds order below.
    f.post(LABEL, 2, &[f.leaf(1, USDC)]).await;
    let posted_at = f.root(1).await.posted_at;
    assert_eq!(f.root(2).await.posted_at, posted_at);
    let (k1, k2, k3, k4) = (&f.rogue, &f.depositors[3], &f.victim, &f.depositors[2]);

    // The ruling's account list, pinned once: FIVE accounts — no marker, no
    // rent payer, no system program (R10).
    let ruling_ix = f.final_resolve_ix(1, ixs::Ruling::Stands);
    assert_eq!(
        ruling_ix.accounts.len(),
        5,
        "{LABEL} — a ruling names pool, admin, root, bond and the victim token account only"
    );
    assert_eq!(
        ruling_ix
            .accounts
            .iter()
            .map(|meta| meta.pubkey)
            .collect::<Vec<_>>(),
        vec![
            addrs::pool(),
            f.admin.pubkey(),
            addrs::root(1),
            addrs::bond(),
            f.victim_wallet
        ],
        "{LABEL} — the ruling's accounts carry no marker, payer or system program"
    );

    // Round 1 — k1 challenges, the multisig rules the dispute stands.
    lands(
        LABEL,
        "k1 challenges inside the window (R10 shape, four accounts)",
        f.send(f.final_challenge_ix(&k1.pubkey(), 1, EVIDENCE), &[k1]),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Challenged);
    lands(
        LABEL,
        "the multisig rules the first dispute stands",
        f.send(f.final_resolve_ix(1, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Active);
    let root_bytes = f.account_data(&addrs::root(1)).await;
    assert_eq!(
        root_bytes.len(),
        248,
        "{LABEL} — final root = 231 + ruled_rounds + challenged_at + lapse_extension"
    );
    assert_eq!(root_bytes[231], 1, "{LABEL} — one stands ruling so far");
    assert!(
        events::i64_at(&root_bytes, 232) > 0,
        "{LABEL} — the root records challenged_at"
    );
    assert_eq!(
        f.root(1).await.challenger,
        k1.pubkey(),
        "{LABEL} — the last ruled challenger is still on record"
    );

    // The back-to-back refusal survives R10: the last ruled challenger may not
    // re-open the dispute it has just lost, while the root is NOT yet final.
    let step = "k1 challenges again right after its own stands ruling";
    let err = refused(
        LABEL,
        step,
        f.send(f.final_challenge_ix(&k1.pubkey(), 1, EVIDENCE), &[k1]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_ALREADY_RULED);
    assert_eq!(f.root(1).await.status, pool::RootStatus::Active);
    assert_eq!(
        f.account_data(&addrs::root(1)).await[231],
        1,
        "{LABEL} — a refused challenge is not a round"
    );

    // Rounds 2 and 3 — two more keys, two more stands rulings.
    for (round, who) in [(2u8, k2), (3u8, k3)] {
        lands(
            LABEL,
            "a fresh key challenges inside the window",
            f.send(f.final_challenge_ix(&who.pubkey(), 1, EVIDENCE), &[who]),
        )
        .await;
        lands(
            LABEL,
            "the multisig rules that dispute stands",
            f.send(f.final_resolve_ix(1, ixs::Ruling::Stands), &[&f.admin]),
        )
        .await;
        assert_eq!(
            f.account_data(&addrs::root(1)).await[231],
            round,
            "{LABEL} — every stands ruling increments ruled_rounds"
        );
    }
    assert_eq!(f.root(1).await.challenger, k3.pubkey());

    // Three rounds: the root is FINAL. Every further challenge refuses,
    // whoever signs it — a key that was never ruled, and the keys that were.
    for who in [k4, k1, k2, k3] {
        let step = "a challenge after the third stands ruling";
        let err = refused(
            LABEL,
            step,
            f.send(f.final_challenge_ix(&who.pubkey(), 1, EVIDENCE), &[who]),
        )
        .await;
        assert_code(LABEL, step, &err, CHALLENGE_ALREADY_RULED);
    }
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Active,
        "{LABEL} — a refused challenge freezes nothing"
    );
    assert_eq!(
        f.root(1).await.challenger,
        k3.pubkey(),
        "{LABEL} — a refused challenge rewrites nothing"
    );
    assert_eq!(f.account_data(&addrs::root(1)).await[231], 3);

    // The WINDOW is checked before the ROUNDS (founder ruling 2026-12-07): at
    // and after the effective end every key — the last ruled challenger
    // included — refuses ChallengeWindowClosed, whether the root is final or
    // has no ruling at all.
    // (The warp goes through `f.ctx` directly: `k1..k4` borrow other fields.)
    f.ctx
        .warp_to_slot(
            u64::try_from(posted_at + pool::CHALLENGE_WINDOW_SLOTS).expect("a positive slot"),
        )
        .expect("warp to the exact effective window end");
    for who in [k1, k2, k3, k4] {
        let step = "any key challenges the FINAL root at the effective window end";
        let err = refused(
            LABEL,
            step,
            f.send(f.final_challenge_ix(&who.pubkey(), 1, EVIDENCE), &[who]),
        )
        .await;
        assert_code(LABEL, step, &err, CHALLENGE_WINDOW_CLOSED);
    }
    let step = "a key challenges the NEVER-RULED root at the same slot";
    let err = refused(
        LABEL,
        step,
        f.send(f.final_challenge_ix(&k4.pubkey(), 2, EVIDENCE), &[k4]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_CLOSED);
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Active,
        "{LABEL} — a late challenge freezes nothing"
    );
    assert_eq!(f.root(1).await.challenger, k3.pubkey());
    assert_eq!(
        f.account_data(&addrs::root(1)).await[231],
        3,
        "{LABEL} — a late challenge adds no round"
    );
    assert_eq!(f.root(2).await.status, pool::RootStatus::Active);

    // No account is created by a ruling: the R9 marker address stays vacant
    // for every challenger, and a challenge names four accounts only.
    for who in [k1, k2, k3, k4] {
        let marker = legacy_marker(&addrs::root(1), &who.pubkey());
        assert!(
            f.banks()
                .get_account(marker)
                .await
                .expect("bank answers")
                .is_none(),
            "{LABEL} — a ruling creates no marker account at {marker}"
        );
    }
    assert_eq!(
        f.final_challenge_ix(&k1.pubkey(), 1, EVIDENCE)
            .accounts
            .len(),
        4,
        "{LABEL} — a challenge names pool, challenger, root and clock only"
    );
}

/// Moves the rig to an absolute slot without posting a reservation-changing
// clock-probe root (the C2 rig note in AUDIT.md).
fn warp_a3(f: &mut Fixture, slot: i64) {
    f.ctx
        .warp_to_slot(u64::try_from(slot).expect("a positive slot"))
        .unwrap_or_else(|e| panic!("clock must warp forward to {slot}: {e}"));
}

/// R8's one clock formula, mirrored independently by the executable spec.
fn effective_window_end(posted_at: i64, paused_after_posting: i64) -> i64 {
    posted_at + pool::CHALLENGE_WINDOW_SLOTS + paused_after_posting
}

// ===========================================================================
// INVARIANT 27 — A-086 / R11 (Session A4 amendment; the R8 sentence it
// replaces is kept in the doc comment as history)
// ===========================================================================

/// Finding A-086, ruling R11. **One clock for every reader: the effective end
/// counts the pause IN PROGRESS as well as completed pauses. A pause that
/// started inside a root's window cannot close that window — a challenge by a
/// fresh key lands WHILE PAUSED; a claim refuses `Paused` while paused and
/// pays at the effective end after the resume; the root layout reads 248 bytes
/// with `ruled_rounds` at 231 and `challenged_at` at 232.**
///
/// The one clock (R11): `effective_end = posted_at + CHALLENGE_WINDOW_SLOTS +
/// (total_paused_slots - paused_before) + (if paused: now - paused_at)`.
/// Final layout pinned here: Pool stays 274 bytes; every root is 248 bytes
/// (231 + `ruled_rounds: u8` + `challenged_at: i64`). Existing pause/resume
/// account lists do not grow: their handlers read `Clock::get()`.
///
/// HISTORY — the R8 sentence this replaces (Session A3, 2026-12-06; re-ruled by
/// the founder 2026-12-06): "A pause freezes a root's challenge window. If a
/// root waited 10 active slots, then its pool paused for 1,000, a challenge
/// after resume still lands; another root posted at the same slot refuses a
/// claim with `ChallengeWindowOpen` before the effective end and pays at it.
/// Thus a long pause cannot make either pre-pause root unchallengeable."
/// A-086 then showed R8 froze the END of the window, not the CLOCK: during the
/// pause the window closed in real time and re-opened at the resume, and a
/// root could lapse during a pause (sentence 28).
// RED on main at fbf72bb: the root is 231 bytes — ruled_rounds (231) and
// challenged_at (232) do not exist; and the challenge a fresh key sends during
// the pause refuses ChallengeWindowClosed today (A-086; with the R10 shape this
// suite sends, it is refused earlier still, with Anchor 3005).
#[tokio::test]
async fn one_clock_counts_the_pause_in_progress_so_a_challenge_lands_while_paused() {
    const LABEL: &str = "invariant 27 (A-086/R11)";
    const PAUSED_SLOTS: i64 = 1_000;
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 2 * USDC)]).await;
    let payable = f.post(LABEL, 2, &[f.leaf(1, 3 * USDC)]).await;
    let posted_at = f.root(1).await.posted_at;
    assert_eq!(f.root(2).await.posted_at, posted_at);

    // The final root layout, read before anything else: 248 bytes, the round
    // count at 231, the challenge slot at 232, the lapse extension at 240 and
    // the pause snapshot at 223.
    for window in [1, 2] {
        let root_bytes = f.account_data(&addrs::root(window)).await;
        assert_eq!(
            root_bytes.len(),
            248,
            "{LABEL} — final root = 231 + ruled_rounds + challenged_at + lapse_extension"
        );
        assert_eq!(root_bytes[231], 0, "{LABEL} — no stands ruling yet");
        assert_eq!(
            events::i64_at(&root_bytes, 232),
            0,
            "{LABEL} — never challenged"
        );
        assert_eq!(
            events::i64_at(&root_bytes, 240),
            0,
            "{LABEL} — no ruling yet, so no lapse extension"
        );
        assert_eq!(
            events::i64_at(&root_bytes, 223),
            0,
            "{LABEL} — posted before any pause"
        );
    }

    // The pause starts INSIDE the window (the compromise response).
    let paused_from = posted_at + 10;
    warp_a3(&mut f, paused_from);
    lands(
        LABEL,
        "pause after only 10 active slots",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;

    // Raw time is already past the RAW window end, and the pause is still on.
    // The pause in progress is part of the effective clock, so the window is
    // open: the challenge lands and the root records the slot it froze at.
    let challenge_slot = posted_at + pool::CHALLENGE_WINDOW_SLOTS + 50;
    warp_a3(&mut f, challenge_slot);
    lands(
        LABEL,
        "a fresh key challenges WHILE PAUSED, inside the effective window",
        f.send(
            f.final_challenge_ix(&f.rogue.pubkey(), 1, EVIDENCE),
            &[&f.rogue],
        ),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Challenged);
    let root_bytes = f.account_data(&addrs::root(1)).await;
    assert_eq!(
        events::i64_at(&root_bytes, 232),
        challenge_slot,
        "{LABEL} — the root records challenged_at"
    );
    assert_eq!(
        root_bytes[231], 0,
        "{LABEL} — a challenge is not a stands ruling"
    );

    // R1's custody gate is untouched: nothing pays while the pool is paused.
    let step = "claim the sibling root while the pool is paused";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 2, &payable, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, PAUSED);
    assert_eq!(
        f.vault().await,
        10 * USDC,
        "no payout left during the pause"
    );

    // The resume books the completed pause once; the same effective end keeps
    // counting from there.
    warp_a3(&mut f, paused_from + PAUSED_SLOTS);
    lands(
        LABEL,
        "resume after a pause much longer than the raw window",
        f.send(
            ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    let pool_bytes = f.account_data(&addrs::pool()).await;
    assert_eq!(
        pool_bytes.len(),
        274,
        "final Pool = current 250 + live_declared + two i64"
    );
    assert_eq!(events::i64_at(&pool_bytes, 258), PAUSED_SLOTS);
    assert_eq!(
        events::i64_at(&pool_bytes, 266),
        0,
        "paused_at is zero after resume"
    );

    // The sibling root was never challenged. Raw time cannot pay it early.
    let effective_end = effective_window_end(posted_at, PAUSED_SLOTS);
    let step = "claim after resume but before the EFFECTIVE window end";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 2, &payable, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    warp_a3(&mut f, effective_end - 1);
    let step = "claim one slot before the EFFECTIVE boundary";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 2, &payable, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(
        f.vault().await,
        10 * USDC,
        "no early payout moved the vault"
    );

    warp_a3(&mut f, effective_end);
    lands(
        LABEL,
        "the same claim pays at the EFFECTIVE boundary",
        f.claim(&f.depositors[1], 2, &payable, 0, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_wallets[1]).await, 3 * USDC);
    assert_eq!(f.vault().await, 7 * USDC);
}

// ===========================================================================
// INVARIANT 28 — A-086 / R11 (Session A4 amendment; the R7a sentence it
// replaces is kept in the doc comment as history)
// ===========================================================================

/// Finding A-086, ruling R11. **`expire_root` refuses `Paused` while the pool
/// is paused, however far the raw clock has run; after the resume the lapse
/// follows the effective end, so expiry refuses `ChallengeWindowOpen` until
/// the effective lapse and lands at it. Nothing lapses during a pause.**
///
/// The pause here starts inside the window and runs 1,000 slots past the RAW
/// lapse (`posted_at + CHALLENGE_WINDOW_SLOTS + CLAIM_GRACE_SLOTS`). The
/// effective end counts that pause, so the whole grace is still ahead when the
/// pool resumes. `expire_root()` accounts are exactly writable pool, writable
/// root; it has no signer and reads `Clock::get()` directly.
///
/// HISTORY — the R7a sentence this replaces (Session A3, 2026-12-06; re-ruled
/// by the founder 2026-12-06): "At the effective window end plus
/// `CLAIM_GRACE_SLOTS` (432,000 for this round, about two days at 400 ms per
/// slot), permissionless `expire_root` releases the unpaid remainder. The
/// renter can refund it; an unclaimed leaf then refuses with `RootExpired`.
/// One slot before the grace boundary, expiry refuses with the existing
/// `ChallengeWindowOpen`; at the boundary it lands. A second expiry refuses
/// with `RootExpired`: expiry is terminal, so a repeat can never subtract the
/// same reservation twice." A-086 then showed the lapse clock ignored the
/// pause in progress: the same root could be expired DURING the pause, before
/// any depositor had one slot in which to claim.
// RED on main at fbf72bb: expire_root has no pause gate, so during the pause it
// LANDS at once — the root goes Expired and its whole unpaid reservation is
// released — instead of refusing Paused.
#[tokio::test]
async fn expire_root_refuses_paused_during_a_long_pause_and_lapses_only_at_the_effective_end() {
    const LABEL: &str = "invariant 28 (A-086/R11)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = merkle::Tree::new(&[f.leaf(0, 1), f.leaf(1, 2)]);
    f.post_declaring(LABEL, 1, &tree, 10 * USDC).await;
    let posted_at = f.root(1).await.posted_at;
    let raw_lapse = posted_at + pool::CHALLENGE_WINDOW_SLOTS + CLAIM_GRACE_SLOTS;

    // The pause starts inside the window and outlives the raw lapse.
    let paused_from = posted_at + 20;
    warp_a3(&mut f, paused_from);
    lands(
        LABEL,
        "pause 20 active slots after posting",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    warp_a3(&mut f, raw_lapse + 1_000);
    let step = "expire_root DURING the pause, 1,000 slots past the raw lapse";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, PAUSED);
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::Active,
        "{LABEL} — nothing lapses during a pause"
    );
    assert_eq!(
        f.reservation_counters().await,
        (10 * USDC, 0),
        "{LABEL} — the reservation survives the pause"
    );

    // The resume books the whole pause once; the effective lapse is a full
    // grace after the effective end.
    let paused_slots = (raw_lapse + 1_000) - paused_from;
    lands(
        LABEL,
        "resume after the long pause",
        f.send(
            ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::pool()).await, 258),
        paused_slots,
        "{LABEL} — the completed pause is booked once"
    );
    let effective_end = effective_window_end(posted_at, paused_slots);
    let lapse_at = effective_end + CLAIM_GRACE_SLOTS;

    let step = "expire_root right after the resume: the effective grace is whole";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(f.reservation_counters().await, (10 * USDC, 0));

    warp_a3(&mut f, effective_end);
    lands(
        LABEL,
        "before the lapse, a valid leaf still pays one micro-USDC",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.reservation_counters().await, (10 * USDC - 1, 0));
    warp_a3(&mut f, lapse_at - 1);
    let step = "expire_root ONE slot before effective end + grace";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    assert_eq!(f.vault().await, 10 * USDC - 1);

    warp_a3(&mut f, lapse_at);
    lands(
        LABEL,
        "permissionless expire_root at the exact effective grace boundary",
        f.expire(1),
    )
    .await;
    assert_eq!(
        f.reservation_counters().await,
        (0, 0),
        "expiry releases exactly the unpaid remainder"
    );
    let step = "an UNCLAIMED leaf on the expired root";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_EXPIRED);
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 1)
            .await
            .is_none(),
        "an expired claim writes no marker"
    );
    let renter_before = f.wallet(&f.renter_source).await;
    lands(
        LABEL,
        "the renter refunds the entire unclaimed vault remainder",
        f.refund(&f.renter, 10 * USDC - 1),
    )
    .await;
    assert_eq!(
        f.wallet(&f.renter_source).await - renter_before,
        10 * USDC - 1
    );
    assert_eq!(f.vault().await, 0);
    let step = "expire_root a SECOND time";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, ROOT_EXPIRED);
    assert_eq!(
        f.reservation_counters().await,
        (0, 0),
        "no double subtraction"
    );
    assert_eq!(f.vault().await, 0, "a repeat expiry moves nothing");
}

// ===========================================================================
// INVARIANT 29 — A-083 / R7b
// ===========================================================================

/// Finding A-083, ruling R7b. **A new root may declare no more than the vault
/// minus live reservations (`ReservedByRoot`), and the DECLARED totals of live
/// roots including the new one may not exceed the bond (`BondBelowRoot`). Both
/// exact boundaries land, and accepted reservations never exceed the vault.**
///
/// The bond leg pays part of an Active root before the next posting. Its full
/// DECLARED total still consumes bond capacity: an implementation that checks
/// only the shrinking unpaid reservation wrongly accepts the last root.
// RED on main at 4f077d7: a 5-USDC second root over a 10-USDC vault already
// holding a 6-USDC promise LANDS; posting reads neither the unreserved vault
// nor the other live root for its bond check.
#[tokio::test]
async fn a_new_root_fits_the_unreserved_vault_and_live_declared_totals_fit_the_bond() {
    const LABEL: &str = "invariant 29 (A-083/R7b)";

    // Vault reservation, isolated from bond scarcity by a 20-USDC bond.
    let f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 20 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 6 * USDC)]).await;
    let over = merkle::Tree::new(&[f.leaf(1, 5 * USDC)]);
    let step = "post 5 USDC when vault 10 minus live reservation 6 leaves 4";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(2, &over, 5 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);
    assert!(common::settlement_root(f.banks(), 2).await.is_none());
    assert_eq!(f.reservation_counters().await, (6 * USDC, 0));
    let exact = merkle::Tree::new(&[f.leaf(1, 4 * USDC)]);
    lands(
        LABEL,
        "boundary: exactly the 4-USDC unreserved vault balance posts",
        f.send(f.post_root_ix(2, &exact, 4 * USDC), &[&f.backend]),
    )
    .await;
    assert_eq!(f.reservation_counters().await, (10 * USDC, 0));
    assert!(f.reservation_counters().await.0 <= f.vault().await);
    let step = "one micro-USDC of refund under a fully reserved vault";
    let err = refused(LABEL, step, f.refund(&f.renter, 1)).await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);

    // Aggregate bond, including a PARTIALLY paid live root's declared total.
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let first = f
        .post(LABEL, 1, &[f.leaf(0, 2 * USDC), f.leaf(1, 4 * USDC)])
        .await;
    f.post(LABEL, 2, &[f.leaf(2, 4 * USDC)]).await;
    assert_eq!(f.reservation_counters().await, (10 * USDC, 0));
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC,
        "live_declared = the 6-USDC root plus the 4-USDC root"
    );
    f.pass_challenge_window(1).await;
    lands(
        LABEL,
        "pay 2 USDC of the first root's declared 6",
        f.claim(&f.depositors[0], 1, &first, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.reservation_counters().await, (8 * USDC, 0));
    assert!(f.reservation_counters().await.0 <= f.vault().await);
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC,
        "paying 2 USDC releases refund reservation but never declared bond capacity"
    );
    let third = merkle::Tree::new(&[f.leaf(3, USDC)]);
    let step = "post 1 USDC: live DECLARED totals become 6 + 4 + 1 > bond 10";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(3, &third, USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);
    assert!(common::settlement_root(f.banks(), 3).await.is_none());
    assert_eq!(f.reservation_counters().await, (8 * USDC, 0));
    assert!(f.reservation_counters().await.0 <= f.vault().await);
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC,
        "the refused post leaves live_declared unchanged"
    );
}

// ===========================================================================
// INVARIANT 30 — A-084 + A-087 (direct devnet-legacy -> final migration;
// Session A4 amendment: the 248-byte root and the list handling)
// ===========================================================================

// The devnet layout predates Session D. The migration must go straight to the
// A4 final layout, never through an intermediate program version.
const LEGACY_POOL_LEN: usize = 234; // 8 + 226: no counters or pause fields
const FINAL_POOL_LEN: usize = 274; // + three counters (24) + pause fields (16)
const LEGACY_ROOT_LEN: usize = 219; // 8 + 211: no leaf_count or paused_before
const FINAL_ROOT_LEN: usize = 248; // + leaf_count (4) + paused_before (8) + ruled_rounds (1) + challenged_at (8) + lapse_extension (8)
const ROOT_ACTIVE_WIRE: u8 = 0;
const ROOT_CHALLENGED_WIRE: u8 = 1;
const ROOT_PROVEN_FALSE_WIRE: u8 = 2;
const ROOT_SLASHED_WIRE: u8 = 3;

/// One legacy root and the operator-attested count supplied to migration.
#[derive(Clone, Copy)]
struct LegacyRootSpec {
    window: u64,
    merkle_root: [u8; 32],
    status: u8,
    total_payout: u64,
    paid_out: u64,
    ruled_slash: u64,
    leaf_count: u32,
}

/// Serializes the exact pre-cc49476 devnet Pool without constructing today's
// Rust struct, so this fixture remains source-compatible with D2's final one.
fn legacy_pool_bytes(f: &Fixture, bump: u8) -> Vec<u8> {
    let mut out = <pool::Pool as Discriminator>::DISCRIMINATOR.to_vec();
    for key in [
        f.admin.pubkey(),
        f.backend.pubkey(),
        f.usdc_mint,
        addrs::claim_mint(),
        addrs::vault(),
    ] {
        out.extend_from_slice(key.as_ref());
    }
    out.push(0); // paused = false
    out.push(bump);
    out.extend_from_slice(&[0u8; 64]); // reserved headroom
    assert_eq!(out.len(), LEGACY_POOL_LEN);
    out
}

/// Serializes one exact pre-cc49476 root; status is its borsh variant byte.
fn legacy_root_bytes(spec: &LegacyRootSpec, bump: u8) -> Vec<u8> {
    let mut out = <pool::SettlementRoot as Discriminator>::DISCRIMINATOR.to_vec();
    out.extend_from_slice(addrs::pool().as_ref());
    out.extend_from_slice(&spec.window.to_le_bytes());
    out.extend_from_slice(&spec.merkle_root);
    out.extend_from_slice(&spec.total_payout.to_le_bytes());
    out.push(spec.status);
    out.extend_from_slice(&1i64.to_le_bytes()); // posted_at: the rig's first slot
    out.extend_from_slice(&(10 * USDC).to_le_bytes()); // posting-time bond
    out.extend_from_slice(Pubkey::default().as_ref()); // challenger
    out.extend_from_slice(&[0u8; 32]); // evidence
    out.extend_from_slice(&spec.ruled_slash.to_le_bytes());
    out.extend_from_slice(Pubkey::default().as_ref()); // victim
    out.push(0); // stands_ruled = false
    out.extend_from_slice(&spec.paid_out.to_le_bytes());
    out.push(bump);
    assert_eq!(out.len(), LEGACY_ROOT_LEN);
    out
}

/// Plants program-owned bytes at a PDA, exactly as the C2 migration rig does.
async fn plant_a3(f: &mut Fixture, address: &Pubkey, data: Vec<u8>) {
    let rent = f.banks().get_rent().await.expect("bank answers");
    f.ctx.set_account(
        address,
        &AccountSharedData::from(Account {
            lamports: rent.minimum_balance(data.len()),
            data,
            owner: common::program_id(),
            executable: false,
            rent_epoch: u64::MAX,
        }),
    );
}

/// The rig's CURRENT slot, read from the Clock sysvar account (borsh: the
/// slot is its first u64). Program-test does not advance the clock between
/// transactions, so the value read right after an instruction is the slot that
/// instruction ran in.
async fn clock_slot(f: &Fixture) -> i64 {
    let ai = f
        .banks()
        .get_account(common::CLOCK_SYSVAR)
        .await
        .expect("bank answers")
        .expect("the clock sysvar account exists");
    i64::try_from(u64::from_le_bytes(
        ai.data[..8].try_into().expect("eight slot bytes"),
    ))
    .expect("a positive slot")
}

/// Re-plant a legacy (219-byte) root as CHALLENGED by `challenger` — the bytes
/// the devnet-v1 program wrote for an unanswered challenge. A real `challenge`
/// cannot run against a legacy-size root, so the legacy shape is what carries
/// the dispute into the migration.
async fn challenge_legacy_root(f: &mut Fixture, root: &Pubkey, challenger: &Pubkey) {
    let mut bytes = f.account_data(root).await;
    assert_eq!(bytes.len(), LEGACY_ROOT_LEN, "a legacy root is 219 bytes");
    bytes[88] = ROOT_CHALLENGED_WIRE; // status, right after the declared total
    bytes[105..137].copy_from_slice(challenger.as_ref());
    bytes[137..169].copy_from_slice(&EVIDENCE);
    plant_a3(f, root, bytes).await;
}

/// Lamports, bytes and owner together make the migration's no-op rerun visible.
async fn account_snapshot_a3(f: &Fixture, address: &Pubkey) -> (u64, Vec<u8>, Pubkey) {
    let ai = f
        .banks()
        .get_account(*address)
        .await
        .expect("bank answers")
        .expect("migrated account exists");
    (ai.lamports, ai.data, ai.owner)
}

/// A3 migration wire builder: fixed accounts, then one writable root per count.
fn migrate_ix(
    f: &Fixture,
    authority: &Pubkey,
    roots: &[Pubkey],
    leaf_counts: Vec<u32>,
) -> Instruction {
    ixs::migrate_v1(
        &addrs::pool(),
        authority,
        &f.ctx.payer.pubkey(),
        roots,
        leaf_counts,
    )
}

/// Finding A-084 (pure fix) and A-087 (the list handling the founder ruled on
/// 2026-12-06). **Admin `migrate_v1` takes devnet-legacy accounts directly to
/// the final layout. Before migration every existing instruction fails closed
/// (old-size Pool => Anchor 3003; re-initialize is structurally refused). After
/// migration a legacy Active root pays, refunds preserve the recomputed
/// reservation, live_declared is Σ declared totals over Active and Challenged
/// roots that are NOT fully paid (R13 reaches the migration: a root whose
/// `paid_out == total_payout` is out of the live set), the other counters equal
/// Σ(total − paid_out) over live roots and
/// Σ ruled_slash over unexecuted ProvenFalse roots, leaf counts come from
/// arguments, a non-admin gets existing Anchor `ConstraintHasOne` (2001), and
/// an identical rerun is a byte-for-byte no-op even if counts differ. The root
/// lands at 248 bytes with `ruled_rounds = 0` at 231, `challenged_at = 0` at 232
/// and `lapse_extension = 0` at 240
/// at 232. A root listed TWICE refuses and changes nothing; a rerun over a mix
/// of legacy-size and final-size roots migrates the legacy ones and skips the
/// final ones, by bytes — an incomplete first call is resumable.**
///
/// INSTRUCTION SHAPE (the exact D2/D4 contract): `migrate_v1(leaf_counts: Vec<u32>)`.
/// Fixed accounts, in order: (0) writable Pool (parsed manually from legacy
/// bytes), (1) readonly SIGNER admin_authority, (2) writable SIGNER realloc rent
/// payer, (3) readonly system program. Every following writable account is one
/// root in `ctx.remaining_accounts`; `leaf_counts[i]` belongs to root[i].
/// Lengths must match. Pool 234 -> 274 bytes appends reserved_by_roots,
/// pending_slash, live_declared=Σ declared totals over Active/Challenged roots,
/// total_paused_slots=0, paused_at=0. Each root 219 -> 248 bytes appends its
/// supplied leaf_count, paused_before=0, ruled_rounds=0 and challenged_at=0.
/// The migration recomputes counters from roots, never zeroes them, and runs
/// before any other new-program instruction. Realloc rent comes from the
/// explicit payer, not the multisig. A DUPLICATE key among the remaining
/// accounts refuses with Anchor's input-validation `ConstraintRaw` (2003) — the
/// code the instruction already uses for a wrong-length list — and writes
/// nothing. On the rerun a root of legacy size (219) is migrated with this
/// call's attested leaf count; a root already at the final size (248) is
/// skipped byte-for-byte, so a first call's attestations can never be rewritten.
/// Every successful `migrate_v1` emits exactly ONE `AccountsMigrated` event
/// (invariant 8). The event assertion is deliberately left to the re-attack.
///
/// R13 APPLIES TO THE MIGRATION'S RECOMPUTATION (founder ruling 2026-12-07):
/// `live_declared` counts a root's declared total only while it is live AND
/// unpaid. The recomputed counter therefore reads 9 USDC here (Active 5 +
/// Challenged 4; the fully paid Active window 82 is excluded), and paying
/// window 77's last leaf releases its 5 USDC at once, leaving 4 USDC — after
/// which a 6-USDC post lands (4 + 6 = 10) and a 7-USDC post refuses
/// `BondBelowRoot` (4 + 7 = 11).
///
/// HISTORY — the A-084 sentence as Session A3 wrote it (2026-12-06): "Admin
/// `migrate_v1` takes devnet-legacy accounts directly to the final layout …
/// and an identical rerun is a byte-for-byte no-op even if counts differ."
/// A-087 then showed the instruction trusts its list: a root listed twice is
/// counted twice for good, and an omitted root can never be migrated afterwards.
// RED on main at fbf72bb: the root migrates to 231 bytes, not 248; live_declared
// 10, not 9; a list containing the SAME root twice LANDS and double-counts it;
// and the rerun over a mix refuses with Anchor 3003
// (AccountDidNotDeserialize) because it accepts final-size roots only, so an
// incomplete first call can never be finished.
#[tokio::test]
async fn migrate_v1_reallocs_devnet_legacy_accounts_and_recomputes_counters_from_roots() {
    const LABEL: &str = "invariant 30 (A-084/A-087)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let (pool_key, pool_bump) =
        Pubkey::find_program_address(&[pool::SEED_POOL], &common::program_id());
    let legacy_pool = legacy_pool_bytes(&f, pool_bump);
    plant_a3(&mut f, &pool_key, legacy_pool.clone()).await;

    let active_tree = merkle::Tree::new(&[f.leaf(0, 5 * USDC)]);
    let specs = [
        LegacyRootSpec {
            window: 77,
            merkle_root: active_tree.root(),
            status: ROOT_ACTIVE_WIRE,
            total_payout: 5 * USDC,
            paid_out: 0,
            ruled_slash: 0,
            leaf_count: 1,
        },
        LegacyRootSpec {
            window: 78,
            merkle_root: active_tree.root(),
            status: ROOT_CHALLENGED_WIRE,
            total_payout: 4 * USDC,
            paid_out: USDC,
            ruled_slash: 0,
            leaf_count: 2,
        },
        LegacyRootSpec {
            window: 79,
            merkle_root: active_tree.root(),
            status: ROOT_PROVEN_FALSE_WIRE,
            total_payout: 2 * USDC,
            paid_out: USDC,
            ruled_slash: 2 * USDC,
            leaf_count: 3,
        },
        LegacyRootSpec {
            window: 80,
            merkle_root: active_tree.root(),
            status: ROOT_PROVEN_FALSE_WIRE,
            total_payout: USDC,
            paid_out: 0,
            ruled_slash: 3 * USDC,
            leaf_count: 4,
        },
        LegacyRootSpec {
            window: 81,
            merkle_root: active_tree.root(),
            status: ROOT_SLASHED_WIRE,
            total_payout: 7 * USDC,
            paid_out: USDC,
            ruled_slash: 7 * USDC, // executed: excluded from pending_slash
            leaf_count: 5,
        },
        LegacyRootSpec {
            window: 82,
            merkle_root: active_tree.root(),
            status: ROOT_ACTIVE_WIRE,
            total_payout: USDC,
            paid_out: USDC, // live status, but zero unpaid remainder
            ruled_slash: 0,
            leaf_count: 6,
        },
    ];
    let mut roots = Vec::new();
    let mut leaf_counts = Vec::new();
    for spec in &specs {
        let (root_key, root_bump) = Pubkey::find_program_address(
            &[pool::SEED_ROOT, &spec.window.to_le_bytes()],
            &common::program_id(),
        );
        plant_a3(&mut f, &root_key, legacy_root_bytes(spec, root_bump)).await;
        roots.push(root_key);
        leaf_counts.push(spec.leaf_count);
    }

    // Re-initialize already fails at plain init, independently of deserialization.
    let step = "initialize over an occupied legacy Pool PDA";
    let err = refused(
        LABEL,
        step,
        f.send(
            ixs::initialize(
                &f.ctx.payer,
                &f.usdc_mint,
                &f.admin.pubkey(),
                &f.backend.pubkey(),
            ),
            &[common::deploy_authority()],
        ),
    )
    .await;
    assert_structural_refusal(LABEL, step, &err);

    let depositor = f.depositors[0].pubkey();
    let post_tree = merkle::Tree::new(&[f.leaf(3, USDC)]);
    let attempts = vec![
        (
            "record_contribution",
            ixs::record_contribution(
                &addrs::pool(),
                &f.backend.pubkey(),
                &depositor,
                &addrs::claim_mint(),
                &addrs::claim(&depositor),
                USDC,
            ),
            vec![&f.backend],
        ),
        (
            "burn_claims",
            ixs::burn_claims(
                &addrs::pool(),
                &f.backend.pubkey(),
                &depositor,
                &addrs::claim_mint(),
                &addrs::claim(&depositor),
                USDC,
            ),
            vec![&f.backend],
        ),
        (
            "prepay_renter",
            f.prepay_ix(USDC),
            vec![&f.backend, &f.renter],
        ),
        (
            "refund_renter",
            f.refund_ix(&f.renter.pubkey(), USDC),
            vec![&f.renter],
        ),
        (
            "pause",
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            vec![&f.admin],
        ),
        (
            "resume",
            ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey()),
            vec![&f.admin],
        ),
        (
            "set_backend_authority",
            ixs::rotate(
                "set_backend_authority",
                &addrs::pool(),
                &f.admin.pubkey(),
                &f.rogue.pubkey(),
            ),
            vec![&f.admin],
        ),
        (
            "set_admin_authority",
            ixs::rotate(
                "set_admin_authority",
                &addrs::pool(),
                &f.admin.pubkey(),
                &f.rogue.pubkey(),
            ),
            vec![&f.admin],
        ),
        ("fund_bond", f.fund_bond_ix(USDC), vec![&f.backend]),
        (
            "post_root",
            f.post_root_ix(999, &post_tree, USDC),
            vec![&f.backend],
        ),
        (
            "claim",
            f.claim_ix(
                &depositor,
                77,
                0,
                &depositor,
                &f.dep_wallets[0],
                5 * USDC,
                &active_tree.proof(0),
            ),
            vec![&f.depositors[0]],
        ),
        (
            "challenge",
            f.challenge_ix(&f.rogue.pubkey(), 77, EVIDENCE),
            vec![&f.rogue],
        ),
        (
            "resolve_challenge",
            f.resolve_false_ix(77, USDC, &f.victim.pubkey(), &f.victim_wallet),
            vec![&f.admin],
        ),
        ("slash_bond", f.slash_ix(77, &f.victim_wallet), vec![]),
    ];
    for (name, ix, signers) in attempts {
        let err = refused(LABEL, name, f.send(ix, &signers)).await;
        assert_code(LABEL, name, &err, ANCHOR_ACCOUNT_DID_NOT_DESERIALIZE);
    }
    assert_eq!(f.account_data(&pool_key).await, legacy_pool);
    assert_eq!(f.vault().await, 10 * USDC, "every legacy refusal is atomic");

    // This is the first new-program instruction: it must accept the OLD pool.
    lands(
        LABEL,
        "admin migrate_v1 goes directly from devnet sizes to final sizes",
        f.send(
            migrate_ix(&f, &f.admin.pubkey(), &roots, leaf_counts.clone()),
            &[&f.admin],
        ),
    )
    .await;
    let pool_after = f.account_data(&pool_key).await;
    assert_eq!(pool_after.len(), FINAL_POOL_LEN);
    assert_eq!(
        (
            events::u64_at(&pool_after, 234),
            events::u64_at(&pool_after, 242)
        ),
        (8 * USDC, 5 * USDC),
        "reserved = (5-0)+(4-1)+(1-1); pending = 2+3, excluding Slashed"
    );
    assert_eq!(
        events::u64_at(&pool_after, 250),
        9 * USDC,
        "{LABEL} — live_declared = Active 5 + Challenged 4; the fully paid Active root is out (R13)"
    );
    assert_eq!(events::i64_at(&pool_after, 258), 0);
    assert_eq!(events::i64_at(&pool_after, 266), 0);
    // R14: a legacy root that was Challenged at the upgrade gets the migration
    // slot as its challenged_at.
    let migration_slot = clock_slot(&f).await;
    for (root, spec) in roots.iter().zip(&specs) {
        let bytes = f.account_data(root).await;
        assert_eq!(bytes.len(), FINAL_ROOT_LEN);
        if spec.status == ROOT_CHALLENGED_WIRE {
            assert_eq!(
                events::i64_at(&bytes, 232),
                migration_slot,
                "{LABEL} — a migrated Challenged root's challenged_at is the migration slot"
            );
        }
        assert_eq!(
            events::u32_at(&bytes, LEGACY_ROOT_LEN),
            spec.leaf_count,
            "the instruction argument supplies the legacy root's leaf_count"
        );
        assert_eq!(events::i64_at(&bytes, LEGACY_ROOT_LEN + 4), 0);
        assert_eq!(
            bytes[231], 0,
            "{LABEL} — a migrated root starts with ruled_rounds 0"
        );
        assert_eq!(
            events::i64_at(&bytes, 232),
            0,
            "{LABEL} — a migrated root starts with challenged_at 0"
        );
        assert_eq!(
            events::i64_at(&bytes, 240),
            0,
            "{LABEL} — a migrated root starts with lapse_extension 0"
        );
    }

    // A refund above the recomputed reservation refuses; the exact free 2 lands.
    let step = "refund 3 USDC against recomputed reservation 8";
    let err = refused(LABEL, step, f.refund(&f.renter, 3 * USDC)).await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);
    lands(
        LABEL,
        "refund exactly vault 10 minus reservation 8",
        f.refund(&f.renter, 2 * USDC),
    )
    .await;
    warp_a3(&mut f, 1 + pool::CHALLENGE_WINDOW_SLOTS);
    lands(
        LABEL,
        "a migrated Active root pays its leaf",
        f.claim(&f.depositors[0], 77, &active_tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_wallets[0]).await, 5 * USDC);
    assert_eq!(f.vault().await, 3 * USDC);
    assert_eq!(f.reservation_counters().await, (3 * USDC, 5 * USDC));
    // R13 on the CLAIM path too: window 77's last leaf paid, so its declared
    // 5 USDC leaves live_declared at once — 9 - 5 = 4.
    assert_eq!(
        events::u64_at(&f.account_data(&pool_key).await, 250),
        4 * USDC,
        "{LABEL} — the fully paid root releases its declared total at once (R13)"
    );
    let step = "refund past the reservation that remains after the migrated claim";
    let err = refused(LABEL, step, f.refund(&f.renter, 1)).await;
    assert_code(LABEL, step, &err, RESERVED_BY_ROOT);

    // R7b survives migration, and R13 is what makes room: live declared totals
    // are now the Challenged 4 only. The renter prepays so the VAULT is not what
    // the next two legs test — the BOND is. Both legs are measured against the
    // same 4-USDC base, so the 7-USDC refusal comes first (4 + 7 = 11) and the
    // 6-USDC post lands after it (4 + 6 = 10).
    f.prepay(LABEL, 10 * USDC).await;
    assert_eq!(f.reservation_counters().await, (3 * USDC, 5 * USDC));
    let seven = merkle::Tree::new(&[f.leaf(3, 7 * USDC)]);
    let step = "post 7 USDC: live declared totals would become 4 + 7 = 11 > bond 10";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(998, &seven, 7 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);
    assert!(common::settlement_root(f.banks(), 998).await.is_none());
    assert_eq!(f.reservation_counters().await, (3 * USDC, 5 * USDC));
    assert_eq!(
        events::u64_at(&f.account_data(&pool_key).await, 250),
        4 * USDC,
        "{LABEL} — the refused post leaves live_declared unchanged"
    );
    let six = merkle::Tree::new(&[f.leaf(3, 6 * USDC)]);
    lands(
        LABEL,
        "post 6 USDC: live declared totals become 4 + 6 = the 10-USDC bond",
        f.send(f.post_root_ix(999, &six, 6 * USDC), &[&f.backend]),
    )
    .await;
    assert_eq!(
        events::u64_at(&f.account_data(&pool_key).await, 250),
        10 * USDC,
        "{LABEL} — the new root holds the whole bond"
    );
    assert_eq!(f.reservation_counters().await, (9 * USDC, 5 * USDC));

    let before_non_admin = account_snapshot_a3(&f, &pool_key).await;
    let step = "non-admin migrate_v1";
    let err = refused(
        LABEL,
        step,
        f.send(
            migrate_ix(&f, &f.rogue.pubkey(), &roots, leaf_counts.clone()),
            &[&f.rogue],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, ANCHOR_CONSTRAINT_HAS_ONE);
    assert_eq!(account_snapshot_a3(&f, &pool_key).await, before_non_admin);

    // A rerun is harmless and may not rewrite first-run attestations. Claim and
    // refund history is already present, so this also proves counter stability.
    let mut before = vec![account_snapshot_a3(&f, &pool_key).await];
    for root in &roots {
        before.push(account_snapshot_a3(&f, root).await);
    }
    lands(
        LABEL,
        "second migrate_v1 is an idempotent no-op",
        f.send(
            migrate_ix(&f, &f.admin.pubkey(), &roots, vec![99; roots.len()]),
            &[&f.admin],
        ),
    )
    .await;
    let mut after = vec![account_snapshot_a3(&f, &pool_key).await];
    for root in &roots {
        after.push(account_snapshot_a3(&f, root).await);
    }
    assert_eq!(
        after, before,
        "second run changes neither lamports nor bytes"
    );

    // ---- A-087: the list is validated, and an incomplete first call is
    // resumable. A second, fresh deployment: three legacy roots, and the
    // operator's first call names only two of them.
    let mut g = fixture().await;
    g.prepay(LABEL, 10 * USDC).await;
    g.fund_bond(LABEL, 10 * USDC).await;
    let (g_pool, g_pool_bump) =
        Pubkey::find_program_address(&[pool::SEED_POOL], &common::program_id());
    let g_legacy_pool = legacy_pool_bytes(&g, g_pool_bump);
    plant_a3(&mut g, &g_pool, g_legacy_pool.clone()).await;
    let g_specs = [
        LegacyRootSpec {
            window: 91,
            merkle_root: active_tree.root(),
            status: ROOT_ACTIVE_WIRE,
            total_payout: 2 * USDC,
            paid_out: 0,
            ruled_slash: 0,
            leaf_count: 1,
        },
        LegacyRootSpec {
            window: 92,
            merkle_root: active_tree.root(),
            status: ROOT_ACTIVE_WIRE,
            total_payout: 3 * USDC,
            paid_out: USDC,
            ruled_slash: 0,
            leaf_count: 2,
        },
        LegacyRootSpec {
            window: 93,
            merkle_root: active_tree.root(),
            status: ROOT_ACTIVE_WIRE,
            total_payout: 4 * USDC,
            paid_out: 0,
            ruled_slash: 0,
            leaf_count: 3,
        },
    ];
    let mut g_roots = Vec::new();
    for spec in &g_specs {
        let (root_key, root_bump) = Pubkey::find_program_address(
            &[pool::SEED_ROOT, &spec.window.to_le_bytes()],
            &common::program_id(),
        );
        plant_a3(&mut g, &root_key, legacy_root_bytes(spec, root_bump)).await;
        g_roots.push(root_key);
    }

    // A duplicated root in the FIRST call refuses and writes nothing: counting
    // a root twice would strand its promise in both counters for good.
    let before_dup = vec![
        account_snapshot_a3(&g, &g_pool).await,
        account_snapshot_a3(&g, &g_roots[0]).await,
        account_snapshot_a3(&g, &g_roots[1]).await,
        account_snapshot_a3(&g, &g_roots[2]).await,
    ];
    let step = "migrate_v1 listing the SAME legacy root twice";
    let err = refused(
        LABEL,
        step,
        g.send(
            migrate_ix(
                &g,
                &g.admin.pubkey(),
                &[g_roots[0], g_roots[0], g_roots[1]],
                vec![1, 1, 2],
            ),
            &[&g.admin],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, ANCHOR_CONSTRAINT_RAW);
    assert_eq!(
        vec![
            account_snapshot_a3(&g, &g_pool).await,
            account_snapshot_a3(&g, &g_roots[0]).await,
            account_snapshot_a3(&g, &g_roots[1]).await,
            account_snapshot_a3(&g, &g_roots[2]).await,
        ],
        before_dup,
        "{LABEL} — a refused duplicate leaves every account untouched"
    );

    // The first call names two of the three roots and lands.
    lands(
        LABEL,
        "migrate_v1 over an INCOMPLETE list (two of three roots)",
        g.send(
            migrate_ix(&g, &g.admin.pubkey(), &[g_roots[0], g_roots[1]], vec![1, 2]),
            &[&g.admin],
        ),
    )
    .await;
    assert_eq!(g.account_data(&g_pool).await.len(), FINAL_POOL_LEN);
    assert_eq!(g.account_data(&g_roots[0]).await.len(), FINAL_ROOT_LEN);
    assert_eq!(g.account_data(&g_roots[1]).await.len(), FINAL_ROOT_LEN);
    assert_eq!(
        g.account_data(&g_roots[2]).await.len(),
        LEGACY_ROOT_LEN,
        "{LABEL} — the omitted root is still legacy-size"
    );

    // A duplicate is refused on the rerun path too.
    let before_dup_final = vec![
        account_snapshot_a3(&g, &g_pool).await,
        account_snapshot_a3(&g, &g_roots[0]).await,
        account_snapshot_a3(&g, &g_roots[1]).await,
        account_snapshot_a3(&g, &g_roots[2]).await,
    ];
    let step = "rerun migrate_v1 listing a final-size root twice";
    let err = refused(
        LABEL,
        step,
        g.send(
            migrate_ix(&g, &g.admin.pubkey(), &[g_roots[0], g_roots[0]], vec![1, 1]),
            &[&g.admin],
        ),
    )
    .await;
    assert_code(LABEL, step, &err, ANCHOR_CONSTRAINT_RAW);
    assert_eq!(
        vec![
            account_snapshot_a3(&g, &g_pool).await,
            account_snapshot_a3(&g, &g_roots[0]).await,
            account_snapshot_a3(&g, &g_roots[1]).await,
            account_snapshot_a3(&g, &g_roots[2]).await,
        ],
        before_dup_final,
        "{LABEL} — a refused duplicate on the rerun changes nothing"
    );

    // The resumable rerun: the two final-size roots are SKIPPED byte-for-byte
    // (their first-run leaf counts survive the different counts this call
    // supplies) and the omitted legacy root is migrated now.
    let before_rerun = vec![
        account_snapshot_a3(&g, &g_roots[0]).await,
        account_snapshot_a3(&g, &g_roots[1]).await,
    ];
    lands(
        LABEL,
        "rerun migrate_v1 over a MIX of final-size and legacy-size roots",
        g.send(
            migrate_ix(
                &g,
                &g.admin.pubkey(),
                &[g_roots[0], g_roots[1], g_roots[2]],
                vec![99, 99, 3],
            ),
            &[&g.admin],
        ),
    )
    .await;
    assert_eq!(
        vec![
            account_snapshot_a3(&g, &g_roots[0]).await,
            account_snapshot_a3(&g, &g_roots[1]).await,
        ],
        before_rerun,
        "{LABEL} — a final-size root is skipped: no byte, no lamport, no rewritten attestation"
    );
    let migrated_last = g.account_data(&g_roots[2]).await;
    assert_eq!(migrated_last.len(), FINAL_ROOT_LEN);
    assert_eq!(
        events::u32_at(&migrated_last, LEGACY_ROOT_LEN),
        3,
        "{LABEL} — the rerun's argument supplies the omitted root's leaf_count"
    );
    assert_eq!(migrated_last[231], 0);
    assert_eq!(events::i64_at(&migrated_last, 232), 0);
    assert_eq!(
        events::i64_at(&migrated_last, 240),
        0,
        "{LABEL} — the rerun's root starts with lapse_extension 0"
    );
    let g_pool_after = g.account_data(&g_pool).await;
    assert_eq!(
        (
            events::u64_at(&g_pool_after, 234),
            events::u64_at(&g_pool_after, 250)
        ),
        (8 * USDC, 9 * USDC),
        "{LABEL} — counters now cover all three roots: reserved = 2 + 2 + 4, live = 2 + 3 + 4"
    );

    // An all-final rerun stays a no-op.
    let before_all_final = vec![
        account_snapshot_a3(&g, &g_pool).await,
        account_snapshot_a3(&g, &g_roots[0]).await,
        account_snapshot_a3(&g, &g_roots[1]).await,
        account_snapshot_a3(&g, &g_roots[2]).await,
    ];
    lands(
        LABEL,
        "an all-final rerun is a no-op",
        g.send(
            migrate_ix(
                &g,
                &g.admin.pubkey(),
                &[g_roots[0], g_roots[1], g_roots[2]],
                vec![99; 3],
            ),
            &[&g.admin],
        ),
    )
    .await;
    assert_eq!(
        vec![
            account_snapshot_a3(&g, &g_pool).await,
            account_snapshot_a3(&g, &g_roots[0]).await,
            account_snapshot_a3(&g, &g_roots[1]).await,
            account_snapshot_a3(&g, &g_roots[2]).await,
        ],
        before_all_final,
        "{LABEL} — the all-final rerun changes neither lamports nor bytes"
    );
}

// ===========================================================================
// SESSION A4 — the third round as doctrine (2026-12-06): sentences 31-36.
// R10-R13 and the pure fixes; the builder each sentence uses is named in its
// doc comment (R10 legs use the public builders; the pins keep the legacy R9
// wrapper until D4).
// ===========================================================================

// ===========================================================================
// INVARIANT 31 — R12 (the fuse)
// ===========================================================================

/// Ruling R12 (C3 item X). **A stands ruling extends the root's lapse by the
/// slots its challenge was pending, so the depositors keep a full grace after
/// the ruling. A challenge in the window's LAST slot, ruled stands long after
/// the lapse time has passed: the depositors' leaves pay, and `expire_root`
/// refuses `ChallengeWindowOpen` until a fresh grace has passed after the
/// ruling.**
///
/// The root records `challenged_at` (offset 232) when it is challenged, and
/// R12's extension has its OWN field, `lapse_extension: i64` at offset 240
/// (director ruling 2026-12-07): 0 after posting, `ruling_slot - challenged_at`
/// after the first stands ruling, and the SUM of both pending intervals after a
/// second stands ruling on the same root. The new lapse is
/// `raw_lapse + lapse_extension`. The unanswered challenge is frozen, not
/// lapsed (R5): expiry and claims refuse `RootFrozen` until the multisig rules.
/// Builder: the public R10 builders (four-account challenge, five-account
/// ruling). This sentence therefore walks TWO rounds: an early one ruled inside
/// the window, and the fuse — a challenge in the window's LAST slot ruled long
/// after the lapse.
// RED on main at fbf72bb: the R10 challenge shape is refused with Anchor 3005
// (main still declares the R9 marker account); on the R9 shape the stands
// ruling returns the root to Active with its grace already gone, and one
// permissionless expire_root voids every leaf at once (C3 observation X); no
// challenged_at or lapse_extension byte exists.
#[tokio::test]
async fn a_stands_ruling_extends_the_lapse_by_the_slots_its_challenge_was_pending() {
    const LABEL: &str = "invariant 31 (R12, the fuse)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = merkle::Tree::new(&[f.leaf(0, USDC), f.leaf(1, 2 * USDC), f.leaf(2, 3 * USDC)]);
    f.post_declaring(LABEL, 1, &tree, 6 * USDC).await;
    let posted_at = f.root(1).await.posted_at;
    let window_end = posted_at + pool::CHALLENGE_WINDOW_SLOTS;
    let raw_lapse = window_end + CLAIM_GRACE_SLOTS;

    // R12's own field: nothing is extended until a stands ruling.
    let root_bytes = f.account_data(&addrs::root(1)).await;
    assert_eq!(
        root_bytes.len(),
        248,
        "{LABEL} — final root = 231 + ruled_rounds + challenged_at + lapse_extension"
    );
    assert_eq!(
        events::i64_at(&root_bytes, 240),
        0,
        "{LABEL} — lapse_extension is 0 after posting"
    );

    // Round 1 — an early dispute, ruled inside the window.
    let challenged_at_1 = posted_at + 10;
    warp_a3(&mut f, challenged_at_1);
    lands(
        LABEL,
        "an early challenge inside the window",
        f.send(
            f.final_challenge_ix(&f.rogue.pubkey(), 1, EVIDENCE),
            &[&f.rogue],
        ),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 232),
        challenged_at_1,
        "{LABEL} — the root records challenged_at"
    );
    let ruling_slot_1 = challenged_at_1 + 5;
    warp_a3(&mut f, ruling_slot_1);
    lands(
        LABEL,
        "the multisig rules the first dispute stands",
        f.send(f.final_resolve_ix(1, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 240),
        ruling_slot_1 - challenged_at_1,
        "{LABEL} — lapse_extension = the slots that challenge was pending"
    );
    assert_eq!(
        f.account_data(&addrs::root(1)).await[231],
        1,
        "{LABEL} — one stands ruling"
    );

    // Round 2 — the fuse: a challenge in the window's LAST slot, by another
    // key (the last ruled challenger may not re-open its own dispute).
    let challenged_at = window_end - 1;
    warp_a3(&mut f, challenged_at);
    lands(
        LABEL,
        "a challenge in the window's last slot",
        f.send(
            f.final_challenge_ix(&f.depositors[3].pubkey(), 1, EVIDENCE),
            &[&f.depositors[3]],
        ),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Challenged);
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 232),
        challenged_at,
        "{LABEL} — the root records challenged_at"
    );

    // While the challenge is unanswered nothing lapses (R5) — the controls.
    let ruling_slot = raw_lapse + 1_000;
    warp_a3(&mut f, ruling_slot);
    let step = "expire_root while the challenge is unanswered";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);
    let step = "a claim while the challenge is unanswered";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_FROZEN);
    assert_eq!(f.reservation_counters().await, (6 * USDC, 0));

    // The multisig rules it stands long after the raw lapse has passed.
    lands(
        LABEL,
        "the multisig rules the challenge stands after the lapse time has passed",
        f.send(f.final_resolve_ix(1, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Active);
    assert_eq!(
        f.account_data(&addrs::root(1)).await[231],
        2,
        "{LABEL} — two stands rulings"
    );
    let extension = (ruling_slot_1 - challenged_at_1) + (ruling_slot - challenged_at);
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 240),
        extension,
        "{LABEL} — lapse_extension is the SUM of both pending intervals"
    );

    // The fuse: the lapse moved by the slots the challenges were pending, so a
    // full grace lies ahead.
    let fresh_lapse = raw_lapse + extension;
    let step = "expire_root at once after the ruling";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);

    // The depositors' leaves pay inside the fresh grace.
    lands(
        LABEL,
        "leaf 0 pays after the ruling",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    lands(
        LABEL,
        "leaf 1 pays after the ruling",
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_wallets[0]).await, USDC);
    assert_eq!(f.wallet(&f.dep_wallets[1]).await, 2 * USDC);
    assert_eq!(f.reservation_counters().await, (3 * USDC, 0));

    warp_a3(&mut f, fresh_lapse - 1);
    let step = "expire_root ONE slot before the FRESH lapse";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);

    warp_a3(&mut f, fresh_lapse);
    lands(LABEL, "expire_root at the fresh lapse", f.expire(1)).await;
    assert_eq!(f.reservation_counters().await, (0, 0));
    let step = "the unpaid leaf on the expired root";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[2], 1, &tree, 2, &f.dep_wallets[2]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_EXPIRED);
    let step = "expire_root a SECOND time";
    let err = refused(LABEL, step, f.expire(1)).await;
    assert_code(LABEL, step, &err, ROOT_EXPIRED);
}

// ===========================================================================
// INVARIANT 32 — R13 (a fully paid root)
// ===========================================================================

/// Ruling R13 (C3 item Y). **A fully paid root releases `live_declared` at
/// once: the moment `paid_out` reaches `total_payout`, the root's declared
/// total leaves the live set, so a new root up to the whole bond posts.**
/// A PARTIAL payment still releases refund reservation only (R7b), never
/// declared bond capacity — the distinction this sentence pins.
// RED on main at fbf72bb: a fully paid root keeps its declared total in
// live_declared until it expires, so the next root refuses BondBelowRoot.
#[tokio::test]
async fn a_fully_paid_root_releases_its_declared_total_from_live_declared_at_once() {
    const LABEL: &str = "invariant 32 (R13)";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let tree = f
        .post(LABEL, 1, &[f.leaf(0, 4 * USDC), f.leaf(1, 6 * USDC)])
        .await;
    let other = merkle::Tree::new(&[f.leaf(2, 10 * USDC)]);

    // While the root is live, the whole bond is spoken for.
    let step = "post a second 10-USDC root while the first one is live";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC
    );

    // A partial payment releases refund reservation, never declared capacity.
    f.pass_challenge_window(1).await;
    lands(
        LABEL,
        "the first leaf pays 4 of the declared 10",
        f.claim(&f.depositors[0], 1, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.reservation_counters().await, (6 * USDC, 0));
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC,
        "{LABEL} — a partially paid root still holds its declared total"
    );

    // The last leaf: paid_out reaches total_payout and the declared total
    // leaves the live set AT ONCE.
    lands(
        LABEL,
        "the last leaf pays: paid_out reaches total_payout",
        f.claim(&f.depositors[1], 1, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_eq!(f.root(1).await.paid_out, 10 * USDC);
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        0,
        "{LABEL} — the fully paid root's declared total leaves live_declared at once"
    );
    assert_eq!(f.reservation_counters().await, (0, 0));

    // The whole bond is available to the next root.
    lands(
        LABEL,
        "the next root declares the WHOLE bond",
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        10 * USDC,
        "{LABEL} — the new root holds the whole bond"
    );
}

// ===========================================================================
// INVARIANT 33 — pure fix (no-op toggles)
// ===========================================================================

/// C3 observation W, pure fix. **A no-op `pause` (while paused) and a no-op
/// `resume` (while active) change no byte — not even `paused_at` — and emit no
/// event. The completed pause is booked exactly once.**
// RED on main at fbf72bb: both no-ops emit PauseToggled (the handler emits
// unconditionally), although they change no byte.
#[tokio::test]
async fn a_no_op_pause_and_a_no_op_resume_change_no_byte_and_emit_no_event() {
    const LABEL: &str = "invariant 33 (no-op toggles)";
    let mut f = fixture().await;

    // The real pause emits exactly one event.
    let pause_ix = ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey());
    let logs =
        common::simulate_logs(f.banks(), &f.ctx.payer, vec![pause_ix.clone()], &[&f.admin]).await;
    assert_eq!(
        events::decode(&logs)
            .iter()
            .filter(|event| event.name == "PauseToggled")
            .count(),
        1,
        "{LABEL} — the real pause emits one PauseToggled"
    );
    lands(LABEL, "pause", f.send(pause_ix.clone(), &[&f.admin])).await;
    let paused_at = events::i64_at(&f.account_data(&addrs::pool()).await, 266);
    assert!(paused_at > 0, "{LABEL} — the pause records its start slot");

    // A second pause 100 slots later is a NO-OP: no event, no byte, and
    // paused_at is not restarted.
    warp_a3(&mut f, paused_at + 100);
    let before_no_op_pause = account_snapshot_a3(&f, &addrs::pool()).await;
    let logs =
        common::simulate_logs(f.banks(), &f.ctx.payer, vec![pause_ix.clone()], &[&f.admin]).await;
    assert_eq!(
        events::decode(&logs)
            .iter()
            .filter(|event| event.name == "PauseToggled")
            .count(),
        0,
        "{LABEL} — a no-op pause emits NO event"
    );
    lands(
        LABEL,
        "pause while already paused",
        f.send(pause_ix, &[&f.admin]),
    )
    .await;
    assert_eq!(
        account_snapshot_a3(&f, &addrs::pool()).await,
        before_no_op_pause,
        "{LABEL} — a no-op pause changes neither lamports nor bytes"
    );

    // The resume books the pause exactly once: 200 slots, not 100, not 300.
    warp_a3(&mut f, paused_at + 200);
    let resume_ix = ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey());
    lands(LABEL, "resume", f.send(resume_ix.clone(), &[&f.admin])).await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::pool()).await, 258),
        200,
        "{LABEL} — the completed pause is booked exactly once"
    );

    // A second resume is a NO-OP too.
    let before_no_op_resume = account_snapshot_a3(&f, &addrs::pool()).await;
    let logs = common::simulate_logs(
        f.banks(),
        &f.ctx.payer,
        vec![resume_ix.clone()],
        &[&f.admin],
    )
    .await;
    assert_eq!(
        events::decode(&logs)
            .iter()
            .filter(|event| event.name == "PauseToggled")
            .count(),
        0,
        "{LABEL} — a no-op resume emits NO event"
    );
    lands(
        LABEL,
        "resume while already active",
        f.send(resume_ix, &[&f.admin]),
    )
    .await;
    assert_eq!(
        account_snapshot_a3(&f, &addrs::pool()).await,
        before_no_op_resume,
        "{LABEL} — a no-op resume changes neither lamports nor bytes"
    );
}

// ===========================================================================
// INVARIANTS 34, 35, 36 — A-088's three pins as sentences
// ===========================================================================

/// A-088 pin 1 as a sentence (red on C3 mutant m7). **An expired root frees its
/// DECLARED bond capacity for the next root.** D47 R7 says expiry "releases its
/// unpaid refund reservation and its declared bond capacity"; sentence 28
/// reads only `reserved_by_roots`, so this half is pinned here.
// GREEN on main at fbf72bb BY DESIGN: this is a regression pin, not a new
// refusal — `expire_root` already subtracts the root's declared total from
// live_declared. It is red on C3 mutant m7.
#[tokio::test]
async fn expiry_frees_the_declared_bond_capacity_for_the_next_root() {
    const LABEL: &str = "invariant 34 (A-088 pin 1, mutant m7)";
    let mut f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 10 * USDC)]).await;
    let posted_at = f.root(1).await.posted_at;
    let other = merkle::Tree::new(&[f.leaf(1, 10 * USDC)]);
    let step = "while the root is live, the bond is fully spoken for";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);

    // The lapse comes and nobody claims a micro-unit of the root.
    warp_a3(
        &mut f,
        posted_at + pool::CHALLENGE_WINDOW_SLOTS + CLAIM_GRACE_SLOTS,
    );
    lands(
        LABEL,
        "expire_root releases the whole unpaid root",
        f.expire(1),
    )
    .await;
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        0,
        "{LABEL} — the declared total left the live set"
    );
    lands(
        LABEL,
        "the SAME post lands at once: the expired root's capacity is free",
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
}

/// A-088 pin 2 as a sentence (red on C3 mutant m8). **A false ruling frees its
/// DECLARED bond capacity for the next root.** A root ruled false is no longer
/// a live promise, so its whole declared total stops consuming the bond — on
/// top of whatever the slash takes.
/// Builder: the legacy R9 wrapper for the dispute legs (see `challenge_ix`).
// GREEN on main at fbf72bb BY DESIGN: this is a regression pin, not a new
// refusal — a false ruling already releases live_declared. It is red on C3
// mutant m8.
#[tokio::test]
async fn a_false_ruling_frees_the_declared_bond_capacity_for_the_next_root() {
    const LABEL: &str = "invariant 35 (A-088 pin 2, mutant m8)";
    let f = fixture().await;
    f.prepay(LABEL, 20 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    f.post(LABEL, 1, &[f.leaf(0, 10 * USDC)]).await;
    let other = merkle::Tree::new(&[f.leaf(1, 10 * USDC)]);
    f.challenge(LABEL, &f.rogue, 1).await;
    let step = "before the ruling the bond is fully spoken for";
    let err = refused(
        LABEL,
        step,
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
    assert_code(LABEL, step, &err, BOND_BELOW_ROOT);
    lands(
        LABEL,
        "rule the root FALSE for zero, so the bond itself does not shrink",
        f.resolve_false(1, 0, &f.victim.pubkey(), &f.victim_wallet),
    )
    .await;
    assert_eq!(f.bond().await, 10 * USDC);
    assert_eq!(
        events::u64_at(&f.account_data(&addrs::pool()).await, 250),
        0,
        "{LABEL} — the false root's declared total left the live set"
    );
    lands(
        LABEL,
        "the next root takes the whole bond at once",
        f.send(f.post_root_ix(2, &other, 10 * USDC), &[&f.backend]),
    )
    .await;
}

/// A-088 pin 3 as a sentence (red on C3 mutant m9). **A pause COMPLETED before
/// a root is posted does not extend that root's window: the root snapshots the
/// pause history behind it.** Only pauses that begin after its posting count
/// (R8/R11).
/// Builder: the legacy R9 wrapper for the challenge legs (see `challenge_ix`).
// GREEN on main at fbf72bb BY DESIGN: this is a regression pin, not a new
// refusal — `post_root` already snapshots `paused_before`. It is red on C3
// mutant m9.
#[tokio::test]
async fn a_pause_completed_before_posting_does_not_extend_the_new_roots_window() {
    const LABEL: &str = "invariant 36 (A-088 pin 3, mutant m9)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    lands(
        LABEL,
        "pause before any root exists",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    let paused_at = events::i64_at(&f.account_data(&addrs::pool()).await, 266);
    warp_a3(&mut f, paused_at + 1_000);
    lands(
        LABEL,
        "resume after 1,000 paused slots",
        f.send(
            ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::pool()).await, 258),
        1_000
    );

    // Three roots posted AFTER the completed pause share one posting slot.
    let tree1 = f.post(LABEL, 1, &[f.leaf(0, 4 * USDC)]).await;
    f.post(LABEL, 2, &[f.leaf(1, 3 * USDC)]).await;
    f.post(LABEL, 3, &[f.leaf(2, 3 * USDC)]).await;
    let posted_at = f.root(1).await.posted_at;
    assert_eq!(
        f.root(1).await.paused_before,
        1_000,
        "{LABEL} — the new root snapshots the pause history behind it"
    );

    let raw_end = posted_at + pool::CHALLENGE_WINDOW_SLOTS;
    warp_a3(&mut f, raw_end - 1);
    lands(
        LABEL,
        "control: one slot before the raw end a challenge still lands",
        f.send(f.challenge_ix(&f.rogue.pubkey(), 3, EVIDENCE), &[&f.rogue]),
    )
    .await;
    warp_a3(&mut f, raw_end);
    lands(
        LABEL,
        "the first root pays at the RAW window end: the old pause does not count",
        f.claim(&f.depositors[0], 1, &tree1, 0, &f.dep_wallets[0]),
    )
    .await;
    let step = "and the window is shut at the raw end: no challenge attaches";
    let err = refused(
        LABEL,
        step,
        f.send(f.challenge_ix(&f.rogue.pubkey(), 2, EVIDENCE), &[&f.rogue]),
    )
    .await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_CLOSED);

    // R12's extension has its own field, so a stands ruling leaves the pause
    // snapshot alone: the ruled root still reads the history behind it. The
    // ruling comes FIVE slots after the challenge, so the pending interval is
    // not zero.
    warp_a3(&mut f, raw_end + 5);
    lands(
        LABEL,
        "the multisig rules window 3's challenge stands",
        f.send(f.resolve_ix(3, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(
        f.root(3).await.paused_before,
        1_000,
        "{LABEL} — a stands ruling leaves paused_before unchanged"
    );
}

// ===========================================================================
// INVARIANT 37 — R12's storage ruling (pure)
// ===========================================================================

/// Director ruling 2026-12-07, under R12. **A root's three fields keep one
/// meaning.** After a stands ruling on a root that was posted after a
/// completed pause, `paused_before` still reads the value it read at posting,
/// `challenged_at` still reads the slot of the challenge, and `ruled_slash`
/// still reads zero — R12's extension lives in its own `lapse_extension` field
/// (offset 240), so no other field is borrowed to carry it.
///
/// Setup: a 1,000-slot pause completes BEFORE the root is posted (so
/// `paused_before = 1_000`), the root is challenged 10 slots after posting and
/// ruled stands 20 slots later.
// RED on m11/fix3 at 83e0597: the three fields are borrowed to store R12, so
// after that stands ruling they read paused_before = 980 (1,000 minus the 20
// pending slots, expected 1,000), challenged_at = 21 (the 20-slot extension
// plus one, expected the challenge's slot) and ruled_slash = 0 (expected 0).
#[tokio::test]
async fn a_roots_paused_before_challenged_at_and_ruled_slash_keep_one_meaning_across_a_stands_ruling()
 {
    const LABEL: &str = "invariant 37 (R12's storage ruling)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;

    // A completed pause BEFORE the posting: the root snapshots 1,000 slots.
    lands(
        LABEL,
        "pause before the root exists",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    let paused_at = events::i64_at(&f.account_data(&addrs::pool()).await, 266);
    warp_a3(&mut f, paused_at + 1_000);
    lands(
        LABEL,
        "resume after 1,000 paused slots",
        f.send(
            ixs::toggle("resume", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::pool()).await, 258),
        1_000
    );

    f.post(LABEL, 1, &[f.leaf(0, 2 * USDC)]).await;
    let posted_at = f.root(1).await.posted_at;
    assert_eq!(
        f.root(1).await.paused_before,
        1_000,
        "{LABEL} — the root snapshots the pause history behind it"
    );

    // The dispute: challenged 10 slots after posting, ruled stands 20 later.
    let challenged_at = posted_at + 10;
    warp_a3(&mut f, challenged_at);
    lands(
        LABEL,
        "a challenge inside the window",
        f.send(
            f.final_challenge_ix(&f.rogue.pubkey(), 1, EVIDENCE),
            &[&f.rogue],
        ),
    )
    .await;
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 232),
        challenged_at,
        "{LABEL} — while challenged, challenged_at reads the slot of the challenge"
    );
    let ruling_slot = challenged_at + 20;
    warp_a3(&mut f, ruling_slot);
    lands(
        LABEL,
        "the multisig rules the dispute stands",
        f.send(f.final_resolve_ix(1, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(f.root(1).await.status, pool::RootStatus::Active);

    // The three fields keep one meaning across the ruling.
    let root = f.root(1).await;
    assert_eq!(
        root.paused_before, 1_000,
        "{LABEL} — paused_before still reads the value it read at posting"
    );
    assert_eq!(
        events::i64_at(&f.account_data(&addrs::root(1)).await, 232),
        challenged_at,
        "{LABEL} — challenged_at still reads the slot of the challenge"
    );
    assert_eq!(
        root.ruled_slash, 0,
        "{LABEL} — ruled_slash still reads zero"
    );
    // And the extension itself lives in its own field (offset 240 of the
    // 248-byte final root), so no other field was borrowed to carry it.
    let root_bytes = f.account_data(&addrs::root(1)).await;
    assert_eq!(
        root_bytes.len(),
        248,
        "{LABEL} — final root = 231 + ruled_rounds + challenged_at + lapse_extension"
    );
    assert_eq!(
        events::i64_at(&root_bytes, 240),
        ruling_slot - challenged_at,
        "{LABEL} — the extension lives in lapse_extension, and nowhere else"
    );
}

// ===========================================================================
// INVARIANT 38 — R14 (a legacy Challenged root survives the migration)
// ===========================================================================

/// Ruling R14 (2026-12-08). **`migrate_v1` stamps `challenged_at` = the slot it
/// ran in for a legacy root whose status is `Challenged`, so the multisig's
/// stands ruling on that root lands afterwards and `lapse_extension` equals
/// `ruling_slot - the migration slot`.** The depositor is paid after the
/// effective end, and expiry waits for the whole grace PLUS that extension.
///
/// The dispute arrives in the LEGACY shape: a real `challenge` cannot run
/// against a 219-byte root, so the challenged bytes the devnet-v1 program wrote
/// are re-planted (status, challenger, evidence) before the migration — the C4
/// PoC's `c4_challenge_legacy` shape.
// RED on m11/fix3 at 0cd55eb: the migration resizes the Challenged root with
// challenged_at = 0, and the stands branch opens with
// `require!(root.challenged_at > 0, PoolError::Overflow)`, so the ruling is
// refused with Overflow (6010) at `must land` — an honest root stays frozen
// and only a FALSE ruling can still land (A-090).
#[tokio::test]
async fn a_legacy_challenged_root_can_still_be_ruled_stands_after_the_migration() {
    const LABEL: &str = "invariant 38 (R14)";
    let mut f = fixture().await;
    f.prepay(LABEL, 10 * USDC).await;
    f.fund_bond(LABEL, 10 * USDC).await;
    let (pool_key, pool_bump) =
        Pubkey::find_program_address(&[pool::SEED_POOL], &common::program_id());
    let legacy_pool = legacy_pool_bytes(&f, pool_bump);
    plant_a3(&mut f, &pool_key, legacy_pool).await;

    let tree = merkle::Tree::new(&[f.leaf(0, 3 * USDC), f.leaf(1, 3 * USDC)]);
    let spec = LegacyRootSpec {
        window: 71,
        merkle_root: tree.root(),
        status: ROOT_ACTIVE_WIRE,
        total_payout: 6 * USDC,
        paid_out: 0,
        ruled_slash: 0,
        leaf_count: 2,
    };
    let (root_key, root_bump) = Pubkey::find_program_address(
        &[pool::SEED_ROOT, &71u64.to_le_bytes()],
        &common::program_id(),
    );
    plant_a3(&mut f, &root_key, legacy_root_bytes(&spec, root_bump)).await;

    // The unanswered challenge, in the legacy bytes.
    let challenger = f.rogue.pubkey();
    challenge_legacy_root(&mut f, &root_key, &challenger).await;

    // The upgrade path: migrate_v1 over the live roots, as the runbook runs it.
    let migration_slot = 1 + pool::CHALLENGE_WINDOW_SLOTS + 500;
    warp_a3(&mut f, migration_slot);
    lands(
        LABEL,
        "migrate_v1 over the challenged legacy root",
        f.send(
            migrate_ix(&f, &f.admin.pubkey(), &[root_key], vec![2]),
            &[&f.admin],
        ),
    )
    .await;
    assert_eq!(
        f.root(71).await.status,
        pool::RootStatus::Challenged,
        "{LABEL} — the dispute is imported"
    );
    assert_eq!(f.root(71).await.challenger, f.rogue.pubkey());

    // The multisig rules the migrated root stands, long after its window.
    let ruling_slot = migration_slot + 20;
    warp_a3(&mut f, ruling_slot);
    lands(
        LABEL,
        "the multisig rules the migrated root STANDS",
        f.send(f.final_resolve_ix(71, ixs::Ruling::Stands), &[&f.admin]),
    )
    .await;
    assert_eq!(f.root(71).await.status, pool::RootStatus::Active);
    let root_bytes = f.account_data(&root_key).await;
    assert_eq!(root_bytes.len(), FINAL_ROOT_LEN);
    assert_eq!(
        events::i64_at(&root_bytes, 232),
        migration_slot,
        "{LABEL} — challenged_at reads the migration slot"
    );
    assert_eq!(
        events::i64_at(&root_bytes, 240),
        ruling_slot - migration_slot,
        "{LABEL} — lapse_extension = the ruling slot minus the migration slot"
    );
    assert_eq!(
        f.account_data(&root_key).await[231],
        1,
        "{LABEL} — one stands ruling"
    );

    // The depositor is paid after the effective end (posted_at 1, no pauses).
    let effective_end = 1 + pool::CHALLENGE_WINDOW_SLOTS;
    assert!(ruling_slot >= effective_end);
    lands(
        LABEL,
        "the depositor's leaf pays after the effective end",
        f.claim(&f.depositors[0], 71, &tree, 0, &f.dep_wallets[0]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_wallets[0]).await, 3 * USDC);

    // Expiry waits for the whole grace PLUS the extension.
    let lapse_at = effective_end + CLAIM_GRACE_SLOTS + (ruling_slot - migration_slot);
    let step = "expire_root right after the ruling";
    let err = refused(LABEL, step, f.expire(71)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    warp_a3(&mut f, lapse_at - 1);
    let step = "expire_root ONE slot before effective end + grace + extension";
    let err = refused(LABEL, step, f.expire(71)).await;
    assert_code(LABEL, step, &err, CHALLENGE_WINDOW_OPEN);
    warp_a3(&mut f, lapse_at);
    lands(LABEL, "expire_root at the extended lapse", f.expire(71)).await;
    let step = "the unpaid leaf on the expired root";
    let err = refused(
        LABEL,
        step,
        f.claim(&f.depositors[1], 71, &tree, 1, &f.dep_wallets[1]),
    )
    .await;
    assert_code(LABEL, step, &err, ROOT_EXPIRED);
}
