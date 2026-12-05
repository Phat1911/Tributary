//! M11 SAT-3 — Session C adversarial audit of the Merkle settlement AND its
//! suite (doctrine-suite mode, AGENTS.md workflow step 14; 2026-12-05).
//!
//! Auditor persona: web3 smart-contract security auditor + payment-fraud
//! specialist. **Model: GLM 5.4** (M11-B was implemented by Kimi K3.1 Pro —
//! a different model, as the kickoff requires).
//!
//! # How to read this file
//!
//! * `poc_aNNN_*` — a FINDING. The test PASSES when the flaw reproduces on
//!   the real compiled program (`target/deploy/pool.so`, the bytes devnet
//!   runs). Its leading comment carries the sentence, the severity and the
//!   fix direction. The number is the AUDIT.md row (A-068 upward).
//! * `sat3_pin_*` — a regression pin for a SUITE GAP: green on the real
//!   program, deliberately red on a named mutant of it (A-077).
//! * `clean_*` — an attack that came back CLEAN: attempted-clean evidence,
//!   executable.
//! * `k_*`, `i_*` — the kickoff's items K (role concentration) and I (the
//!   `sol_sha256` syscall address): a demonstration and a control.
//!
//! No product code and no existing test is edited by this audit. Every test
//! goes through the public instruction surface only (`tests/common`).

mod common;

use common::{addrs, events, ixs, merkle, start_with_context};
use solana_commitment_config::CommitmentLevel;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_message::Message;
use solana_program_test::{BanksClient, BanksClientError, ProgramTestContext};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::Transaction;
use std::future::Future;

// ---------------------------------------------------------------------------
// Constants — micro-USDC and the codes this file pins. LITERALS on purpose
// (house style: the suites pin Anchor's 6000 + variant index); the const
// block ties each literal to its `PoolError` variant, so a reordered enum is
// a compile error here, never a silent shift.
// ---------------------------------------------------------------------------

/// One USDC, in integer micro-units (1 base unit == 1 micro-USD).
const USDC: u64 = 1_000_000;

const PAUSED: u32 = 6000;
const ZERO_AMOUNT: u32 = 6001;
const WRONG_DESTINATION_OWNER: u32 = 6005;
const EXIT_AUTHORITY: u32 = 6009;
const ROOT_EXCEEDS_VAULT: u32 = 6012;
const INVALID_PROOF: u32 = 6013;
const WRONG_PAYOUT_DESTINATION: u32 = 6014;
const ROOT_FROZEN: u32 = 6015;
const CHALLENGE_WINDOW_CLOSED: u32 = 6016;
const ROOT_NOT_PROVEN_FALSE: u32 = 6017;
const SLASH_EXCEEDS_BOND: u32 = 6018;
const CHALLENGE_WINDOW_OPEN: u32 = 6019;
const PAYOUT_EXCEEDS_TOTAL: u32 = 6020;
/// The highest `PoolError` code this branch declares.
const LAST_POOL_ERROR: u32 = PAYOUT_EXCEEDS_TOTAL;
/// SPL Token `TokenError` variants, by index (spl-token-interface 2.0.0):
/// 1 = `InsufficientFunds`, 4 = `OwnerMismatch` (the doctrine suite pins 4).
const TOKEN_INSUFFICIENT_FUNDS: u32 = 1;
const TOKEN_OWNER_MISMATCH: u32 = 4;
/// Anchor's framework code for an instruction the dispatcher does not know.
const ANCHOR_INSTRUCTION_FALLBACK_NOT_FOUND: u32 = 101;

const _: () = {
    use pool::PoolError as E;
    assert!(E::Paused as u32 + 6000 == PAUSED);
    assert!(E::ZeroAmount as u32 + 6000 == ZERO_AMOUNT);
    assert!(E::WrongDestinationOwner as u32 + 6000 == WRONG_DESTINATION_OWNER);
    assert!(E::ExitAuthority as u32 + 6000 == EXIT_AUTHORITY);
    assert!(E::RootExceedsVault as u32 + 6000 == ROOT_EXCEEDS_VAULT);
    assert!(E::InvalidProof as u32 + 6000 == INVALID_PROOF);
    assert!(E::WrongPayoutDestination as u32 + 6000 == WRONG_PAYOUT_DESTINATION);
    assert!(E::RootFrozen as u32 + 6000 == ROOT_FROZEN);
    assert!(E::ChallengeWindowClosed as u32 + 6000 == CHALLENGE_WINDOW_CLOSED);
    assert!(E::RootNotProvenFalse as u32 + 6000 == ROOT_NOT_PROVEN_FALSE);
    assert!(E::SlashExceedsBond as u32 + 6000 == SLASH_EXCEEDS_BOND);
    assert!(E::ChallengeWindowOpen as u32 + 6000 == CHALLENGE_WINDOW_OPEN);
    assert!(E::PayoutExceedsTotal as u32 + 6000 == PAYOUT_EXCEEDS_TOTAL);
};

/// A challenger's commitment to an off-chain fraud proof (recorded, never
/// verified — the chain cannot read the books).
const EVIDENCE: [u8; 32] = [0xC3; 32];

// ---------------------------------------------------------------------------
// Outcome helpers — the three shapes every leg of every test takes.
// ---------------------------------------------------------------------------

/// A step that MUST LAND; the panic names the step.
async fn lands<T>(step: &str, outcome: impl Future<Output = Result<T, BanksClientError>>) -> T {
    outcome
        .await
        .unwrap_or_else(|e| panic!("`{step}` must land: {e}"))
}

/// A step that MUST BE REFUSED; returns the bank's error so the caller can
/// pin WHICH refusal.
async fn refused(
    step: &str,
    outcome: impl Future<Output = Result<(), BanksClientError>>,
) -> BanksClientError {
    outcome
        .await
        .expect_err(&format!("`{step}` must be REFUSED"))
}

/// Pins a refusal to an EXACT custom error code.
fn code(step: &str, err: &BanksClientError, expected: u32) {
    assert_eq!(
        common::custom_code(err),
        Some(expected),
        "`{step}` must refuse with custom program error {expected}"
    );
}

/// A refusal that must NOT be one of the program's own handler checks — the
/// runtime, the Token program or Anchor's framework refused instead.
fn code_not_pool_error(step: &str, err: &BanksClientError) {
    assert!(
        common::custom_code(err).is_none_or(|c| !(6000..=LAST_POOL_ERROR).contains(&c)),
        "`{step}` must be refused OUTSIDE the pool program's handler codes (got {err})"
    );
}

// ---------------------------------------------------------------------------
// Fixture: one initialized pool and the identities the attacks need.
// Built with M8 instructions ONLY, so nothing here depends on M11.
// ---------------------------------------------------------------------------

struct F {
    /// The validator context — kept whole for `warp_to_slot` (clock moves).
    ctx: ProgramTestContext,
    /// The admin — the multisig's stand-in (a plain key in tests).
    admin: Keypair,
    /// The operator's hot key: bonds, posts roots, opens the assisted door.
    backend: Keypair,
    /// A key that never holds any role — the attacker, the challenger.
    rogue: Keypair,
    renter: Keypair,
    renter_source: Pubkey,
    /// Four depositor identities A..D; `leaf(i, ..)` names `deps[i]`.
    deps: [Keypair; 4],
    /// A USDC wallet owned by each depositor — where payouts may land.
    dep_w: [Pubkey; 4],
    /// The operator's own USDC wallet (bond money comes from here).
    backend_w: Pubkey,
    /// The identity a `RootFalse` ruling names as victim, and their wallet.
    victim: Keypair,
    victim_w: Pubkey,
    usdc: Pubkey,
    /// Counter for the throwaway windows `probe_slot` burns.
    probe: u64,
}

impl F {
    fn banks(&self) -> &BanksClient {
        &self.ctx.banks_client
    }

    /// Sends ONE instruction as its own transaction (fee payer = the rig's
    /// funded key, which is also the claim-marker rent payer).
    async fn send(&self, ix: Instruction, signers: &[&Keypair]) -> Result<(), BanksClientError> {
        common::send(self.banks(), &self.ctx.payer, vec![ix], signers).await
    }

    /// Sends ONE instruction with `who` as fee payer AND the only signer —
    /// the exact shape of a lone attacker's transaction, so its cost can be
    /// measured on `who`'s own balance.
    async fn send_as(&self, who: &Keypair, ix: Instruction) -> Result<(), BanksClientError> {
        let blockhash = self
            .banks()
            .get_latest_blockhash()
            .await
            .expect("bank answers");
        let mut tx = Transaction::new_unsigned(Message::new(&[ix], Some(&who.pubkey())));
        tx.sign(&[who], blockhash);
        self.banks()
            .process_transaction_with_commitment(tx, CommitmentLevel::Processed)
            .await
    }

    async fn lamports(&self, of: &Pubkey) -> u64 {
        self.banks().get_balance(*of).await.expect("bank answers")
    }

    // ---- reads ------------------------------------------------------------

    async fn vault(&self) -> u64 {
        common::token_balance(self.banks(), &addrs::vault()).await
    }

    async fn wallet(&self, account: &Pubkey) -> u64 {
        common::token_balance(self.banks(), account).await
    }

    async fn bond(&self) -> u64 {
        common::bond_amount(self.banks()).await
    }

    /// A posted root, which must exist.
    async fn root(&self, window: u64) -> pool::SettlementRoot {
        common::settlement_root(self.banks(), window)
            .await
            .unwrap_or_else(|| panic!("root for window {window} must exist"))
    }

    async fn paused(&self) -> bool {
        let ai = self
            .banks()
            .get_account(addrs::pool())
            .await
            .expect("bank answers")
            .expect("the pool exists");
        let pool: pool::Pool = anchor_lang::AccountDeserialize::try_deserialize(&mut &ai.data[..])
            .expect("the pool parses");
        pool.paused
    }

    // ---- instruction builders (each mirrors its Accounts struct) ----------

    fn prepay_ix(&self, renter: &Keypair, source: &Pubkey, amount: u64) -> Instruction {
        ixs::prepay_renter(
            &addrs::pool(),
            &self.backend.pubkey(),
            &renter.pubkey(),
            source,
            &addrs::vault(),
            &addrs::prepaid(&renter.pubkey()),
            &renter.pubkey(),
            amount,
        )
    }

    /// `refund_renter` — `authority` is whichever door the caller picks.
    fn refund_ix(
        &self,
        authority: &Pubkey,
        renter: &Pubkey,
        destination: &Pubkey,
        amount: u64,
    ) -> Instruction {
        ixs::refund_renter(
            &addrs::pool(),
            authority,
            destination,
            &addrs::vault(),
            &addrs::prepaid(renter),
            renter,
            amount,
        )
    }

    fn fund_bond_ix(&self, amount: u64) -> Instruction {
        ixs::fund_bond(
            &addrs::pool(),
            &self.backend.pubkey(),
            &self.backend_w,
            &self.usdc,
            &addrs::bond_vault(),
            &addrs::bond(),
            amount,
        )
    }

    fn post_ix(
        &self,
        window: u64,
        root: [u8; 32],
        declared_total: u64,
        leaf_count: u32,
    ) -> Instruction {
        ixs::post_root(
            &addrs::pool(),
            &self.backend.pubkey(),
            &addrs::root(window),
            &addrs::vault(),
            &addrs::bond(),
            window,
            root,
            declared_total,
            leaf_count,
        )
    }

    /// `claim` with EVERY argument chosen by the caller — the forger's shape;
    /// the honest path reduces to it.
    #[allow(clippy::too_many_arguments)]
    fn claim_at_ix(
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

    #[allow(clippy::too_many_arguments)]
    async fn claim_at(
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
            self.claim_at_ix(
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

    /// A claim by depositor `dep` through the DIRECT door, into the
    /// depositor's own wallet, with the index, amount and proof chosen by
    /// the caller.
    async fn claim_as(
        &self,
        dep: usize,
        window: u64,
        leaf_index: u32,
        amount: u64,
        proof: &[[u8; 32]],
    ) -> Result<(), BanksClientError> {
        self.claim_at(
            &self.deps[dep],
            window,
            leaf_index,
            &self.deps[dep].pubkey(),
            &self.dep_w[dep],
            amount,
            proof,
        )
        .await
    }

    /// The refusal `claim_as` must produce.
    async fn refusal(
        &self,
        step: &str,
        dep: usize,
        window: u64,
        leaf_index: u32,
        amount: u64,
        proof: &[[u8; 32]],
    ) -> BanksClientError {
        refused(step, self.claim_as(dep, window, leaf_index, amount, proof)).await
    }

    fn challenge_ix(&self, who: &Pubkey, window: u64) -> Instruction {
        ixs::challenge(&addrs::pool(), who, &addrs::root(window), window, EVIDENCE)
    }

    fn resolve_ix(&self, window: u64, ruling: ixs::Ruling<'_>) -> Instruction {
        ixs::resolve_challenge(
            &addrs::pool(),
            &self.admin.pubkey(),
            &addrs::root(window),
            &addrs::bond(),
            &self.victim_w,
            window,
            ruling,
        )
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

    // ---- "must land" compound steps ----------------------------------------

    /// Renter money into escrow — funds the vault the roots pay from.
    async fn prepay(&self, step: &str, amount: u64) {
        lands(
            step,
            self.send(
                self.prepay_ix(&self.renter, &self.renter_source, amount),
                &[&self.backend, &self.renter],
            ),
        )
        .await;
    }

    /// Bonds `amount` micro-USDC from the operator's own wallet.
    async fn fund_bond(&self, step: &str, amount: u64) {
        lands(step, self.send(self.fund_bond_ix(amount), &[&self.backend])).await;
    }

    /// Builds the tree over `leaves`, posts its root for `window` and returns
    /// the tree (where proofs come from). `declared_total` is what the
    /// OPERATOR attests — the honest figure is the leaves' sum.
    async fn post_tree(
        &self,
        step: &str,
        window: u64,
        leaves: &[merkle::Leaf],
        declared_total: u64,
    ) -> merkle::Tree {
        let tree = merkle::Tree::new(leaves);
        lands(
            step,
            self.send(
                self.post_ix(
                    window,
                    tree.root(),
                    declared_total,
                    u32::try_from(tree.leaf_count()).expect("fixture leaf count fits u32"),
                ),
                &[&self.backend],
            ),
        )
        .await;
        tree
    }

    /// An HONEST claim: `tree`'s leaf `leaf`, its own proof and amount and
    /// depositor, opened by `authority` (either door), into `destination`.
    async fn claim(
        &self,
        authority: &Keypair,
        window: u64,
        tree: &merkle::Tree,
        leaf: u32,
        destination: &Pubkey,
    ) -> Result<(), BanksClientError> {
        let named = tree.leaf(leaf as usize);
        self.claim_at(
            authority,
            window,
            leaf,
            &named.depositor,
            destination,
            named.amount,
            &tree.proof(leaf as usize),
        )
        .await
    }

    async fn challenge(&self, who: &Keypair, window: u64) -> Result<(), BanksClientError> {
        self.send(self.challenge_ix(&who.pubkey(), window), &[who])
            .await
    }

    async fn resolve(&self, window: u64, ruling: ixs::Ruling<'_>) -> Result<(), BanksClientError> {
        self.send(self.resolve_ix(window, ruling), &[&self.admin])
            .await
    }

    async fn slash(&self, window: u64, destination: &Pubkey) -> Result<(), BanksClientError> {
        self.send(self.slash_ix(window, destination), &[]).await
    }

    // ---- clock moves -------------------------------------------------------

    /// Moves the clock to `posted_at + offset`.
    async fn warp(&mut self, posted_at: i64, offset: i64) {
        let target = u64::try_from(posted_at + offset).expect("a positive slot");
        self.ctx.warp_to_slot(target).expect("the clock must warp");
    }

    async fn posted_at(&self, window: u64) -> i64 {
        self.root(window).await.posted_at
    }

    /// Moves the clock PAST the challenge window of `window`'s root.
    async fn past_window(&mut self, window: u64) {
        let posted_at = self.posted_at(window).await;
        // The rig keeps ONE slot until a warp, so two roots posted back to
        // back share it: never warp onto (or behind) the slot already reached.
        let now = self.probe_slot().await;
        let target = (posted_at + pool::CHALLENGE_WINDOW_SLOTS + 1).max(now + 1);
        self.ctx
            .warp_to_slot(target as u64)
            .expect("the clock must warp");
    }

    /// Reads the chain's clock WITHOUT a bank API: posts a one-leaf, one-unit
    /// throwaway root (nonzero as A-076 now requires) and returns `posted_at`.
    async fn probe_slot(&mut self) -> i64 {
        self.probe += 1;
        let window = 9_000_000_000_000 + self.probe;
        let tree = merkle::Tree::new(&[self.leaf(3, 1)]);
        lands(
            "clock probe: post a throwaway root",
            self.send(self.post_ix(window, tree.root(), 1, 1), &[&self.backend]),
        )
        .await;
        self.posted_at(window).await
    }

    // ---- leaves ------------------------------------------------------------

    /// Leaf naming depositor `index` at `amount` micro-USDC.
    fn leaf(&self, index: usize, amount: u64) -> merkle::Leaf {
        merkle::Leaf {
            depositor: self.deps[index].pubkey(),
            amount,
        }
    }

    /// A leaf naming the OPERATOR itself — the liar's shape: on-chain, a
    /// leaf may name any pubkey, the operator's own key included.
    fn op_leaf(&self, amount: u64) -> merkle::Leaf {
        merkle::Leaf {
            depositor: self.backend.pubkey(),
            amount,
        }
    }
}

/// An initialized pool whose admin and backend keys come from `keys()` —
/// called twice, so a test may hand the SAME key both roles (item K).
async fn fixture_with(keys: impl Fn() -> Keypair) -> F {
    let ctx = start_with_context().await;
    let banks = &ctx.banks_client;
    let payer = &ctx.payer;
    let usdc = common::create_usdc_mint(banks, payer).await;
    let admin = keys();
    let backend = keys();
    let rogue = Keypair::new();
    let renter = Keypair::new();
    let renter_source = common::create_token_account(banks, payer, &renter.pubkey(), &usdc).await;
    common::faucet_usdc(banks, payer, &usdc, &renter_source, 1_000 * USDC).await;
    let deps = [
        Keypair::new(),
        Keypair::new(),
        Keypair::new(),
        Keypair::new(),
    ];
    let mut dep_w = [Pubkey::default(); 4];
    for (index, depositor) in deps.iter().enumerate() {
        dep_w[index] = common::create_token_account(banks, payer, &depositor.pubkey(), &usdc).await;
    }
    let backend_w = common::create_token_account(banks, payer, &backend.pubkey(), &usdc).await;
    common::faucet_usdc(banks, payer, &usdc, &backend_w, 1_000 * USDC).await;
    let victim = Keypair::new();
    let victim_w = common::create_token_account(banks, payer, &victim.pubkey(), &usdc).await;
    // The backend pays rent for the roots and the bond records. The attacker
    // and the depositors pay their OWN fees where a test has them stand alone.
    common::fund(banks, payer, &backend.pubkey(), 5_000_000_000).await;
    for key in [&rogue, &deps[0], &deps[1], &deps[2], &deps[3]] {
        common::fund(banks, payer, &key.pubkey(), 100_000_000).await;
    }
    common::send(
        banks,
        payer,
        vec![ixs::initialize(
            payer,
            &usdc,
            &admin.pubkey(),
            &backend.pubkey(),
        )],
        &[common::deploy_authority()],
    )
    .await
    .expect("fixture: initialize lands (M8, deployment-authority co-signed)");
    F {
        ctx,
        admin,
        backend,
        rogue,
        renter,
        renter_source,
        deps,
        dep_w,
        backend_w,
        victim,
        victim_w,
        usdc,
        probe: 0,
    }
}

/// The default fixture: unrelated keys in every seat.
async fn fixture() -> F {
    fixture_with(Keypair::new).await
}

// ===========================================================================
// A-068 — HIGH — the Merkle proof is bound to the leaf index only MODULO the
// tree depth, so one leaf funds many claims.
// ===========================================================================

/// **A-068 (HIGH): a proof verifies at EVERY index that shares its low
/// `depth` bits — `verify_proof` walks the low bits of `leaf_index` and never
/// checks that the index was consumed (nor that a leaf exists there). The
/// claim marker is keyed by the INDEX, so ONE leaf funds as many claims as
/// there are such indices: a depositor takes the whole root total and its
/// co-depositors get nothing.**
///
/// * Where: `settlement::verify_proof` (`for sibling in proof { .. at >>= 1 }`
///   then `h == root` — `at` is never checked afterwards) and `claim`, whose
///   marker PDA is `[claim_marker, root, leaf_index]`.
/// * Arithmetic: a depth-`d` tree verifies leaf `i` at every `u32` index
///   `= i (mod 2^d)` — `2^(32-d)` indices per leaf. For the devnet shape, a
///   ONE-leaf tree, the proof is EMPTY and every one of the 2^32 indices
///   verifies. Invariant 12 caps the theft at the root's DECLARED total, so
///   depositor X's take is `floor(total / x) * x` (its own leaf included):
///   any depositor whose leaf is at least half the total takes all of it.
/// * Who: ANY depositor named in a window (direct door, own signature) — no
///   key compromise needed. When: after the window, when no challenge can
///   freeze the root any more — the victims have no on-chain recourse.
/// * Why the suite is green: test 3's position-binding replay tries only
///   index 1 (which flips the parity), and in its tree a second claim does
///   not fit the declared total either (leg 3 below shows both facts).
/// * Fix: store the leaf count on `SettlementRoot` at posting and require
///   `leaf_index < leaf_count`; require the walk to consume the index as
///   well (`at == 0`, proof length == depth); add the sentence "a leaf
///   verifies at exactly ONE index" with indices `2^d + i`, the odd tree's
///   phantom index and `u32::MAX`. The count is the load-bearing half: leg
///   4 shows an odd tree's self-paired last leaf verifying at the NEXT index
///   too — below `2^depth`, where a consumed-index check alone would pass it.
#[tokio::test]
async fn poc_a068_high_one_leaf_verifies_at_every_index_sharing_its_low_bits_so_it_funds_many_claims()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 20 USDC", 20 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let honest = f
        .post_tree(
            "window 1: leaves [A 1, B 3], honestly declared 4 USDC",
            1,
            &[f.leaf(0, USDC), f.leaf(1, 3 * USDC)],
            4 * USDC,
        )
        .await;
    f.past_window(1).await;
    let a = &f.deps[0];
    let a_key = a.pubkey();
    let aw = f.dep_w[0];
    let bw = f.dep_w[1];

    // The honest claim first.
    lands(
        "A claims its leaf at index 0",
        f.claim(a, 1, &honest, 0, &aw),
    )
    .await;
    // A's OWN leaf, A's OWN valid proof, presented at indices 2, 4 and 8
    // (binary 10, 100, 1000 — the same low TWO bits as index 0). Each is
    // born at a fresh marker address, one transaction each.
    for index in [2u32, 4, 8] {
        lands(
            &format!("A claims the SAME leaf and proof at index {index}"),
            f.claim_at(a, 1, index, &a_key, &aw, USDC, &honest.proof(0)),
        )
        .await;
    }
    assert_eq!(
        f.wallet(&aw).await,
        4 * USDC,
        "A was paid four times for one leaf"
    );
    assert_eq!(
        f.wallet(&bw).await,
        0,
        "B, whose leaf says 3 USDC, was paid nothing"
    );
    assert_eq!(
        f.vault().await,
        16 * USDC,
        "the vault paid the whole root total — to A alone"
    );
    assert_eq!(
        f.root(1).await.paid_out,
        4 * USDC,
        "invariant 12's ledger agrees"
    );
    for index in [0u32, 2, 4, 8] {
        let marker = common::claim_marker(f.banks(), &addrs::root(1), index)
            .await
            .unwrap_or_else(|| panic!("index {index} must have a marker"));
        assert_eq!(
            (marker.depositor, marker.amount),
            (a_key, USDC),
            "marker {index} names A and 1 USDC"
        );
    }
    assert!(
        common::claim_marker(f.banks(), &addrs::root(1), 1)
            .await
            .is_none(),
        "B's leaf has no marker — it was never paid"
    );
    // B has a VALID proof and the direct door, and still cannot be paid.
    code(
        "B's own honest claim, after A drained the root",
        &f.refusal("B claims leaf 1", 1, 1, 1, 3 * USDC, &honest.proof(1))
            .await,
        PAYOUT_EXCEEDS_TOTAL,
    );
    // And B has no recourse: past the window nothing can freeze the root.
    code(
        "B tries to challenge the root that took B's payout",
        &refused("B challenges window 1", f.challenge(&f.deps[1], 1)).await,
        CHALLENGE_WINDOW_CLOSED,
    );

    // ---- The devnet shape: a ONE-leaf tree, where the proof is EMPTY. ----
    let one = f
        .post_tree(
            "window 2: ONE leaf [C 2 USDC], declared 4 USDC",
            2,
            &[f.leaf(2, 2 * USDC)],
            4 * USDC,
        )
        .await;
    assert_eq!(one.proof(0).len(), 0, "a one-leaf tree's proof is empty");
    f.past_window(2).await;
    lands(
        "C claims at index 0",
        f.claim(&f.deps[2], 2, &one, 0, &f.dep_w[2]),
    )
    .await;
    lands(
        "C claims the same empty-proof leaf at index u32::MAX",
        f.claim_as(2, 2, u32::MAX, 2 * USDC, &[]),
    )
    .await;
    assert_eq!(
        f.wallet(&f.dep_w[2]).await,
        4 * USDC,
        "C was paid twice for one leaf"
    );

    // ---- Why the doctrine suite is blind: its own test-3 tree. ----
    let suite = f
        .post_tree(
            "window 3: the doctrine suite's test-3 tree [A 3, B 2], declared 5",
            3,
            &[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC)],
            5 * USDC,
        )
        .await;
    f.past_window(3).await;
    lands(
        "A claims leaf 0 of window 3",
        f.claim(&f.deps[0], 3, &suite, 0, &aw),
    )
    .await;
    // The proof DOES verify at index 2 here as well — only invariant 12's
    // ceiling (3 + 3 > 5) stops the second payout in a tree of this shape.
    code(
        "A again at index 2: the proof passes, the declared total refuses",
        &f.refusal(
            "A claims leaf 0's content at index 2",
            0,
            3,
            2,
            3 * USDC,
            &suite.proof(0),
        )
        .await,
        PAYOUT_EXCEEDS_TOTAL,
    );

    // ---- Why "the index must be fully consumed" is NOT enough of a fix. ----
    // A FIVE-leaf tree (depth 3) pairs its last leaf with itself. That leaf
    // then verifies at index 4 AND at index 5 — an index BELOW 2^3 that a
    // consumed-index check would accept. Only a leaf COUNT on the root
    // refuses it.
    let five = [
        f.leaf(0, USDC),
        f.leaf(1, USDC),
        f.leaf(2, USDC),
        f.leaf(3, USDC),
        f.leaf(0, 2 * USDC),
    ];
    let t5 = f
        .post_tree("window 4: FIVE leaves, declared 6 USDC", 4, &five, 6 * USDC)
        .await;
    assert_eq!(
        t5.proof(4)[0],
        merkle::leaf_hash(&five[4]),
        "the last leaf is its own sibling"
    );
    f.past_window(4).await;
    lands(
        "leaf 4 of the five-leaf tree pays at index 4",
        f.claim(&f.deps[0], 4, &t5, 4, &aw),
    )
    .await;
    let a_key = f.deps[0].pubkey();
    lands(
        "leaf 4 pays AGAIN at index 5 — below 2^3, so a consumed-index check would pass it",
        f.claim_at(&f.deps[0], 4, 5, &a_key, &aw, 2 * USDC, &t5.proof(4)),
    )
    .await;
    for index in [4u32, 5] {
        let marker = common::claim_marker(f.banks(), &addrs::root(4), index)
            .await
            .unwrap_or_else(|| panic!("index {index} must have a marker"));
        assert_eq!(
            (marker.depositor, marker.amount),
            (a_key, 2 * USDC),
            "marker {index}"
        );
    }
    assert_eq!(
        f.vault().await,
        5 * USDC,
        "the self-paired leaf was paid twice"
    );
}

// ===========================================================================
// A-069 — MEDIUM — the pause switch halts the M8 rails but not the
// settlement rail: a paused pool still pays out of its vault.
// ===========================================================================

/// **A-069 (MEDIUM): `pause` gates `fund_bond` only. While the pool is
/// paused, the backend can still `post_root`, a root can be `challenge`d and
/// ruled, `slash_bond` still moves the bond vault, and — the part that
/// matters — `claim` still PAYS OUT OF THE VAULT.**
///
/// * Where: the six M11 handlers in `lib.rs` — only `fund_bond` carries
///   `require!(!pool.paused)`. `errors.rs` says of `Paused`: "all registry
///   and custody movements are disabled by admin"; `state.rs` says the flag
///   is "the same lever M11's challenge window will use during disputes";
///   README says pause halts "every movement of funds". None is true of the
///   settlement rail.
/// * Impact: the documented compromise response (A-039: "multisig pause +
///   rotation") does not stop a rogue backend's fastest drain. Worse, the
///   pause buys false time: a root posted DURING the pause keeps counting
///   its 100-slot window, so by the time the admin resumes, the root is past
///   its window and pays at once.
/// * Doctrine or finding: a FINDING as long as those three sentences stand
///   (the code's own contract is violated, with a workaround: challenge each
///   root within 100 slots). If the director rules "pause never covered
///   settlement", the three sentences must change instead.
/// * Fix: `require!(!pool.paused)` in `post_root`, `claim`, `challenge`,
///   `resolve_challenge` and `slash_bond` (or name in SPEC §12 exactly which
///   settlement steps a pause spares, and add one sentence per choice to the
///   doctrine suite).
#[tokio::test]
async fn poc_a069_med_pause_halts_the_m8_rails_but_a_paused_pool_still_pays_out_of_its_vault() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    lands(
        "the admin pauses the pool",
        f.send(
            ixs::toggle("pause", &addrs::pool(), &f.admin.pubkey()),
            &[&f.admin],
        ),
    )
    .await;
    assert!(f.paused().await, "the pool is paused");

    // Controls — the M8 rails obey the switch.
    code(
        "control: fund_bond while paused",
        &refused(
            "fund_bond while paused",
            f.send(f.fund_bond_ix(USDC), &[&f.backend]),
        )
        .await,
        PAUSED,
    );
    code(
        "control: refund_renter while paused",
        &refused(
            "refund_renter while paused",
            f.send(
                f.refund_ix(
                    &f.backend.pubkey(),
                    &f.renter.pubkey(),
                    &f.renter_source,
                    USDC,
                ),
                &[&f.backend],
            ),
        )
        .await,
        PAUSED,
    );

    // The settlement rail does not.
    let liar = f
        .post_tree(
            "post_root while PAUSED: a leaf naming the operator, 4 USDC",
            1,
            &[f.op_leaf(4 * USDC)],
            4 * USDC,
        )
        .await;
    code(
        "control: inside the window nothing pays, paused or not",
        &refused(
            "claim inside the window while paused",
            f.claim(&f.backend, 1, &liar, 0, &f.backend_w),
        )
        .await,
        CHALLENGE_WINDOW_OPEN,
    );
    f.past_window(1).await;
    let before = f.wallet(&f.backend_w).await;
    lands(
        "claim while the pool is STILL paused: 4 USDC leave the vault",
        f.claim(&f.backend, 1, &liar, 0, &f.backend_w),
    )
    .await;
    assert!(f.paused().await, "the pool was never resumed");
    assert_eq!(
        f.wallet(&f.backend_w).await - before,
        4 * USDC,
        "the paused vault paid"
    );
    assert_eq!(f.vault().await, 6 * USDC, "the paused vault lost 4 USDC");

    // The rest of the rail runs while paused too — posting, challenging,
    // ruling, and the bond vault's own payout.
    f.post_tree("post_root W2 while paused", 2, &[f.leaf(0, USDC)], USDC)
        .await;
    lands("challenge while paused", f.challenge(&f.rogue, 2)).await;
    let victim = f.victim.pubkey();
    lands(
        "a false ruling while paused",
        f.resolve(
            2,
            ixs::Ruling::False {
                slash_amount: USDC,
                victim: &victim,
            },
        ),
    )
    .await;
    lands("slash_bond while paused", f.slash(2, &f.victim_w)).await;
    assert_eq!(
        f.wallet(&f.victim_w).await,
        USDC,
        "the bond vault paid while paused"
    );
    assert!(f.paused().await);
}

// ===========================================================================
// A-070 — MEDIUM — the liar's arithmetic: the bond need not cover the root,
// and a claim that paid is final.
// ===========================================================================

/// **A-070 (MEDIUM): `post_root` checks the root total against the VAULT
/// only — never against the bond — so a ONE-micro-USDC bond backs a root
/// that pays the whole vault. A lie that is caught costs at most the bond
/// (the operator's own choice); a lie that is not challenged inside 100
/// slots is irreversible.**
///
/// The arithmetic, per window (V = vault, B = bond, G = the root's total):
/// * Gain: `G <= V` (invariant 1) — for a single-leaf root naming the
///   operator, `G = V`: the whole escrow, which is renters' prepaid USDC.
/// * Penalty when caught: `slash <= B` (the posting-time snapshot), and
///   `B` is whatever the operator bonded — this PoC uses B = 1 micro-USDC
///   against G = 10 USDC, a 10,000,000 : 1 ratio. Nothing on chain requires
///   `B >= G`.
/// * Detection budget: 100 slots, about 40 s at 400 ms per slot. A challenge
///   must LAND inside it; that is a watcher bot's job, not a human's.
/// * After the window: `challenge` is `ChallengeWindowClosed`, so no ruling
///   and no slash can ever attach to the root. Nothing reverses a paid claim.
/// * Expected value for a rational liar: `G - P(caught in 40 s) * B`.
///
/// README's answer to "how can the program prove the provider did not lie"
/// says the lie is made "small ... slow ... expensive (the bond)". On chain
/// the lie is as large as the vault, as slow as 40 s, and as expensive as
/// the liar chooses. Fix: require `bond >= total_payout` at posting (and
/// reject a zero bond), or state the ratio as a doctrine sentence; treat the
/// window as a parameter (D45 already says so) before any mainnet use.
#[tokio::test]
async fn poc_a070_med_the_liars_arithmetic_a_one_micro_bond_backs_a_whole_vault_root_and_a_paid_claim_is_final()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("the operator bonds ONE micro-USDC", 1).await;
    assert_eq!(
        f.bond().await,
        1,
        "the whole punishment budget is 1 micro-USDC"
    );
    let uncaught = f
        .post_tree(
            "W1: the operator names ITSELF, total = the whole vault (10 USDC)",
            1,
            &[f.op_leaf(10 * USDC)],
            10 * USDC,
        )
        .await;
    f.post_tree("W2: the same lie", 2, &[f.op_leaf(10 * USDC)], 10 * USDC)
        .await;
    assert_eq!(
        f.root(1).await.bond,
        1,
        "the root is backed by a 1-micro-USDC bond — and posts"
    );

    // ---- Caught: the largest slash the bond permits is one micro-USDC. ----
    lands(
        "a watcher catches W2 inside the window",
        f.challenge(&f.rogue, 2),
    )
    .await;
    let victim = f.victim.pubkey();
    code(
        "the multisig rules the lie FALSE with a 2 USDC slash",
        &refused(
            "rule W2 false, 2 USDC",
            f.resolve(
                2,
                ixs::Ruling::False {
                    slash_amount: 2 * USDC,
                    victim: &victim,
                },
            ),
        )
        .await,
        SLASH_EXCEEDS_BOND,
    );
    lands(
        "the largest slash the bond permits: 1 micro-USDC",
        f.resolve(
            2,
            ixs::Ruling::False {
                slash_amount: 1,
                victim: &victim,
            },
        ),
    )
    .await;
    lands("slash W2", f.slash(2, &f.victim_w)).await;
    assert_eq!(
        f.wallet(&f.victim_w).await,
        1,
        "the caught liar paid exactly one micro-USDC"
    );

    // ---- Uncaught: the operator takes the vault, and it is final. ----
    f.past_window(1).await;
    let before = f.wallet(&f.backend_w).await;
    lands(
        "W1 went unchallenged: the operator claims the whole vault",
        f.claim(&f.backend, 1, &uncaught, 0, &f.backend_w),
    )
    .await;
    assert_eq!(
        f.wallet(&f.backend_w).await - before,
        10 * USDC,
        "gain: 10,000,000 micro-USDC against a 1-micro-USDC bond"
    );
    assert_eq!(f.vault().await, 0, "the escrow is empty");
    code(
        "too late to challenge",
        &refused("challenge W1 after its window", f.challenge(&f.rogue, 1)).await,
        CHALLENGE_WINDOW_CLOSED,
    );
    code(
        "no ruling can be asked for",
        &refused("rule W1 false", f.resolve(1, ixs::Ruling::Stands)).await,
        ROOT_FROZEN,
    );
    code(
        "nothing to slash",
        &refused("slash W1", f.slash(1, &f.victim_w)).await,
        ROOT_NOT_PROVEN_FALSE,
    );
    // Gain 10 USDC (10,000,000 micro-units) against a penalty of 1 micro-unit.
    assert_eq!(
        10 * USDC,
        10_000_000,
        "the gain-to-penalty ratio is 10,000,000 : 1"
    );
}

// ===========================================================================
// A-071 — MEDIUM — a `RootStands` ruling waives the window, so the window
// lasts exactly as long as the multisig takes to say "stands".
// ===========================================================================

/// **A-071 (MEDIUM): `stands_ruled` lets a claim pay at once, and nothing
/// stops the OPERATOR from challenging its own root. A liar posts, challenges
/// itself (one fee), and is paid the moment the multisig — told the
/// challenge is frivolous — rules "stands": the 100-slot window collapses to
/// the multisig's reaction time.**
///
/// * Where: `challenge` takes ANY signer; `resolve_challenge` with
///   `Ruling::RootStands` sets `stands_ruled = true`; `claim` accepts the
///   window as passed when it is set (invariant 11's documented waiver,
///   D45). Each piece is doctrine; together they hand the liar a way to
///   shorten its own window.
/// * Slots a human has: `W' = (slots until the ruling lands) + 1` — here
///   four transactions (post, self-challenge, ruling, claim) instead of 100
///   slots. The ruling is the ONLY human step left, and it now has to happen
///   under pressure, with the operator's own challenge as the prompt.
/// * Fix (a doctrine question, routed to the director): a `stands` ruling
///   should waive the window only when the challenge came from someone other
///   than the backend (e.g. record `challenger != backend_authority`, or
///   require a challenger bond), or `stands` should only UN-freeZE — leaving
///   the original window in force (`stands_ruled` separate from "window
///   passed").
#[tokio::test]
async fn poc_a071_med_a_stands_ruling_waives_the_window_a_liar_can_challenge_its_own_root_and_be_paid_at_once()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let liar = f
        .post_tree(
            "W1: a leaf naming the operator, 4 USDC",
            1,
            &[f.op_leaf(4 * USDC)],
            4 * USDC,
        )
        .await;
    f.post_tree(
        "W2: an untouched sibling posted in the same slot — the clock witness",
        2,
        &[f.leaf(0, USDC)],
        USDC,
    )
    .await;
    let posted_at = f.posted_at(1).await;
    assert_eq!(f.posted_at(2).await, posted_at, "W1 and W2 share one slot");

    lands(
        "the operator's OWN key challenges its own root",
        f.challenge(&f.backend, 1),
    )
    .await;
    lands(
        "the multisig, told the challenge is frivolous, rules STANDS",
        f.resolve(1, ixs::Ruling::Stands),
    )
    .await;
    let before = f.wallet(&f.backend_w).await;
    lands(
        "claim — NO clock move has happened",
        f.claim(&f.backend, 1, &liar, 0, &f.backend_w),
    )
    .await;
    assert_eq!(
        f.wallet(&f.backend_w).await - before,
        4 * USDC,
        "the liar was paid inside its own challenge window"
    );
    assert!(
        f.root(1).await.stands_ruled,
        "the ruling, not the clock, opened the door"
    );

    // Proof that the clock never passed the window: the same-slot sibling
    // is still inside ITS window, so a challenge against it lands.
    lands(
        "the same-slot sibling can still be challenged — the window is open",
        f.challenge(&f.rogue, 2),
    )
    .await;
    let now = f.probe_slot().await;
    eprintln!(
        "SAT-3 A-071: the liar was paid at most {} slots after posting; the window is {} slots",
        now - posted_at,
        pool::CHALLENGE_WINDOW_SLOTS
    );
    assert!(
        now - posted_at < pool::CHALLENGE_WINDOW_SLOTS,
        "the payout landed inside the challenge window"
    );
}

// ===========================================================================
// A-072 — MEDIUM — invariant 1 is a posting-time check: a renter refund
// after posting empties the vault under a posted root.
// ===========================================================================

/// **A-072 (MEDIUM, a doctrine gap): `post_root` measures the vault ONCE.
/// `refund_renter` is bounded by the renter's prepaid record, which a posted
/// root never touches — so after a root honestly promises the whole vault, a
/// renter (either door) can still refund every micro-USDC of it, and the
/// root's valid claims then fail at the TOKEN program.**
///
/// * Fail-closed for the chain (no over-payment, the transfer simply fails),
///   but the depositor's "check" — a posted root — is void, and past the
///   window the hollow root cannot even be frozen. A self-custody renter can
///   consume service off-chain and take the prepayment back on-chain before
///   settlement pays: service for free, paid for by the depositors.
/// * Related, not the same: A-059 records that the prepaid record is
///   "deposited, never net of consumption". This PoC shows the money-side
///   consequence on the settlement rail.
/// * Fix (a doctrine question): settlement must escrow what it promises —
///   either `post_root` decrements the renter records by the window's
///   consumption (so refunds stop at the unspent remainder), or a root
///   reserves `total_payout` against refunds until it is paid or ruled
///   false. Add the sentence either way: "money a root has promised cannot be
///   refunded".
#[tokio::test]
async fn poc_a072_med_invariant_1_is_a_posting_time_check_a_renter_refund_empties_the_vault_under_a_posted_root()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree(
            "W1 honestly declares the whole vault: 10 USDC to A",
            1,
            &[f.leaf(0, 10 * USDC)],
            10 * USDC,
        )
        .await;
    assert_eq!(
        common::prepaid_amount(f.banks(), &f.renter.pubkey()).await,
        10 * USDC,
        "posting a root does not touch the refundable record"
    );
    lands(
        "the renter refunds the WHOLE prepayment through the DIRECT door",
        f.send(
            f.refund_ix(
                &f.renter.pubkey(),
                &f.renter.pubkey(),
                &f.renter_source,
                10 * USDC,
            ),
            &[&f.renter],
        ),
    )
    .await;
    assert_eq!(f.vault().await, 0, "the vault is empty under a live root");
    let root = f.root(1).await;
    assert_eq!(
        root.status,
        pool::RootStatus::Active,
        "the root is still live"
    );
    assert_eq!(root.total_payout, 10 * USDC, "and still promises 10 USDC");
    f.past_window(1).await;
    code(
        "A's VALID claim",
        &f.refusal(
            "A claims a leaf the vault can no longer pay",
            0,
            1,
            0,
            10 * USDC,
            &tree.proof(0),
        )
        .await,
        TOKEN_INSUFFICIENT_FUNDS,
    );
    assert_eq!(f.wallet(&f.dep_w[0]).await, 0, "A was paid nothing");
    code(
        "the hollow root cannot even be frozen",
        &refused("challenge the hollow root", f.challenge(&f.rogue, 1)).await,
        CHALLENGE_WINDOW_CLOSED,
    );
}

// ===========================================================================
// A-073 — LOW — what one key pays to freeze a root, and what a victim loses.
// ===========================================================================

/// **A-073 (LOW, known and now measured): `challenge` is permissionless,
/// creates no account and takes no bond. One transaction fee freezes a
/// root's payouts for as long as the multisig takes to rule — and after an
/// in-window `stands` ruling, one more fee freezes it again.**
///
/// * Attacker's cost per freeze: ONE signature fee (measured below; no
///   rent — `challenge` writes the root only), per root, inside its window.
///   Freezing every root of a deployment is therefore `N * fee` for N roots.
/// * Protocol's cost per freeze: one 2-of-2 multisig proposal (on devnet
///   four transactions: create, two approvals, execute).
/// * Victim's loss per frozen window: TIME, not principal — the payout is
///   delayed until the ruling and is paid in full afterwards. The delay is
///   unbounded (nothing expires a challenge).
/// * Fix direction (director's call): a challenger bond slashed when a
///   `stands` ruling lands; or an expiry after which an unanswered challenge
///   lapses (careful: that reopens A-070's door).
#[tokio::test]
async fn poc_a073_low_any_key_freezes_a_root_for_one_transaction_fee_for_as_long_as_the_multisig_waits()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree("W1: A's leaf, 3 USDC", 1, &[f.leaf(0, 3 * USDC)], 3 * USDC)
        .await;
    let posted_at = f.posted_at(1).await;

    // The attacker pays its own way — fee payer and only signer.
    let before = f.lamports(&f.rogue.pubkey()).await;
    lands(
        "the lone key challenges, paying its own fee",
        f.send_as(&f.rogue, f.challenge_ix(&f.rogue.pubkey(), 1)),
    )
    .await;
    let fee = before - f.lamports(&f.rogue.pubkey()).await;
    eprintln!("SAT-3 A-073: freezing one root cost the attacker {fee} lamports — no rent, no bond");
    assert!(
        fee <= 10_000,
        "a freeze must cost about one signature fee (got {fee} lamports)"
    );

    // The freeze outlives any window: only the admin lifts it.
    for offset in [1i64, 1_000, 1_000_000] {
        f.warp(posted_at, offset).await;
        code(
            &format!("A's claim, {offset} slots after the freeze"),
            &f.refusal("A claims while frozen", 0, 1, 0, 3 * USDC, &tree.proof(0))
                .await,
            ROOT_FROZEN,
        );
    }
    assert_eq!(f.vault().await, 10 * USDC, "frozen: nothing left the vault");
    lands(
        "only the admin lifts the freeze",
        f.resolve(1, ixs::Ruling::Stands),
    )
    .await;
    lands(
        "A is paid after the ruling",
        f.claim(&f.deps[0], 1, &tree, 0, &f.dep_w[0]),
    )
    .await;

    // Inside a window, each `stands` ruling buys the attacker another freeze.
    f.post_tree(
        "W2, posted at the warped slot — a window of its own",
        2,
        &[f.leaf(1, USDC)],
        USDC,
    )
    .await;
    for round in [1, 2] {
        lands(
            &format!("challenge W2, round {round}"),
            f.challenge(&f.rogue, 2),
        )
        .await;
        lands(
            &format!("the multisig rules W2 stands, round {round}"),
            f.resolve(2, ixs::Ruling::Stands),
        )
        .await;
    }
    lands(
        "challenge W2 a THIRD time — still inside the same window",
        f.challenge(&f.rogue, 2),
    )
    .await;
    assert_eq!(
        f.root(2).await.status,
        pool::RootStatus::Challenged,
        "two rulings later, the root is frozen again — for one more fee"
    );
}

// ===========================================================================
// A-074 — LOW — a `RootFalse` ruling is validated at neither end: the
// victim may be unpayable (A-066, proven) or the operator itself.
// ===========================================================================

/// **A-074 (LOW): `resolve_challenge` checks only `slash_amount <= bond`. It
/// can name a victim no slash can pay (A-066 — the stuck state is proven
/// here), a stranger can then "finish" that stuck slash into a black-hole
/// account, and it can name the OPERATOR ITSELF — handing the liar back its
/// own bond.**
///
/// * (a) victim = a token-account address: the ruling LANDS; every
///   `slash_bond` is `WrongDestinationOwner`; no second ruling (the root is
///   no longer `Challenged`), no fresh challenge (it is not `Active`). The
///   root is `ProvenFalse` for good and the bond sits in the bond vault.
/// * (b) the black hole: token-program `InitializeAccount3` takes ANY
///   address as an owner, so a stranger can create a USDC account owned by
///   that address and crank the slash into it. The root turns `Slashed`, the
///   victim still has nothing, and the bond is sunk where nobody can sign
///   for it (here the harness dropped the throwaway keypair; on devnet an
///   ATA is a PDA).
/// * (c) victim = the backend key: the slash pays the liar's own wallet.
///   "Proven fraud slashes the operator's bond to the victim" (SPEC §11
///   roadmap) becomes a refund.
/// * Reach: a 2-of-2 multisig error or collusion only — hence LOW.
/// * Fix: validate at RULING time — the victim must already own a USDC
///   token account on the pool's mint, must not be the backend, and
///   `slash_amount` must be coverable by the bond that exists NOW
///   (see A-075); and give a `ProvenFalse` root a way out (`expire`/re-rule).
#[tokio::test]
async fn poc_a074_low_a_false_ruling_may_name_a_victim_no_slash_can_pay_or_the_operator_itself() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;

    // ---- (a) A-066: the ruling names a TOKEN ACCOUNT as the victim. ----
    f.post_tree("W1: A's leaf", 1, &[f.leaf(0, USDC)], USDC)
        .await;
    lands("challenge W1", f.challenge(&f.rogue, 1)).await;
    let token_account_as_victim = f.victim_w;
    lands(
        "rule W1 FALSE: 2 USDC to a token-ACCOUNT address — nothing refuses",
        f.resolve(
            1,
            ixs::Ruling::False {
                slash_amount: 2 * USDC,
                victim: &token_account_as_victim,
            },
        ),
    )
    .await;
    code(
        "slash paying that token account itself",
        &refused(
            "slash W1 to the named address",
            f.slash(1, &token_account_as_victim),
        )
        .await,
        WRONG_DESTINATION_OWNER,
    );
    code(
        "slash paying the victim's real wallet",
        &refused("slash W1 to the victim's wallet", f.slash(1, &f.victim_w)).await,
        WRONG_DESTINATION_OWNER,
    );
    let rogue_w =
        common::create_token_account(f.banks(), &f.ctx.payer, &f.rogue.pubkey(), &f.usdc).await;
    code(
        "slash paying anyone else",
        &refused("slash W1 to the rogue", f.slash(1, &rogue_w)).await,
        WRONG_DESTINATION_OWNER,
    );
    // The stuck state: no second ruling, no fresh challenge, however long.
    code(
        "a second, corrected ruling",
        &refused("re-rule W1", f.resolve(1, ixs::Ruling::Stands)).await,
        ROOT_FROZEN,
    );
    code(
        "a fresh challenge",
        &refused("re-challenge W1", f.challenge(&f.rogue, 1)).await,
        ROOT_FROZEN,
    );
    let posted = f.posted_at(1).await;
    f.warp(posted, 10_000).await;
    assert_eq!(
        f.root(1).await.status,
        pool::RootStatus::ProvenFalse,
        "ten thousand slots later the root is still ProvenFalse"
    );
    assert_eq!(
        f.bond().await,
        10 * USDC,
        "and the bond is still locked in its vault"
    );

    // ---- (b) The black hole: a stranger finishes what the ruling broke. ----
    let black_hole =
        common::create_token_account(f.banks(), &f.ctx.payer, &token_account_as_victim, &f.usdc)
            .await;
    lands(
        "slash W1 into a token account OWNED by the named address",
        f.slash(1, &black_hole),
    )
    .await;
    assert_eq!(
        f.wallet(&black_hole).await,
        2 * USDC,
        "2 USDC sank where nobody can sign"
    );
    assert_eq!(
        f.wallet(&f.victim_w).await,
        0,
        "the victim received nothing"
    );
    assert_eq!(f.root(1).await.status, pool::RootStatus::Slashed);

    // ---- (c) victim = the operator: the liar's bond comes home. ----
    f.post_tree(
        "W2: a leaf naming the operator",
        2,
        &[f.op_leaf(USDC)],
        USDC,
    )
    .await;
    lands("challenge W2", f.challenge(&f.rogue, 2)).await;
    let operator = f.backend.pubkey();
    lands(
        "rule W2 FALSE: 2 USDC to the OPERATOR — nothing refuses",
        f.resolve(
            2,
            ixs::Ruling::False {
                slash_amount: 2 * USDC,
                victim: &operator,
            },
        ),
    )
    .await;
    let before = f.wallet(&f.backend_w).await;
    lands("slash W2", f.slash(2, &f.backend_w)).await;
    assert_eq!(
        f.wallet(&f.backend_w).await - before,
        2 * USDC,
        "the 'penalty' returned the liar's own bond to the liar"
    );
    assert_eq!(f.root(2).await.status, pool::RootStatus::Slashed);
}

// ===========================================================================
// A-075 — LOW — the snapshot problem: two roots over one bond.
// ===========================================================================

/// **A-075 (LOW): `SlashExceedsBond` reads the bond as it stood WHEN THE
/// ROOT WAS POSTED (`root.bond`), never the bond that exists now. Two roots
/// posted over one bond can each be ruled false for the FULL bond; the first
/// slash is paid, the second can never be — its root stays `ProvenFalse`
/// until the operator volunteers more bond.**
///
/// * README names "a slash waits if the bond vault holds less than the
///   ruling" as a gap; this is its PoC, and the part the README does not
///   say: the ruling that cannot be paid is ACCEPTED, so the multisig
///   spends a 2-of-2 proposal on a slash that is dead on arrival, and the
///   victim of the second false root has no claim on the bond at all.
/// * Fix: in `resolve_challenge`, check `slash_amount` against the bond that
///   exists now, net of amounts already ruled on other `ProvenFalse` roots
///   (`min(root.bond, bond.amount - Σ unexecuted ruled_slash)`); refuse with
///   `SlashExceedsBond` so the multisig learns at ruling time.
#[tokio::test]
async fn poc_a075_low_two_roots_over_one_bond_the_second_false_ruling_passes_but_its_slash_is_stuck()
 {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    f.post_tree("W1: A's leaf", 1, &[f.leaf(0, USDC)], USDC)
        .await;
    f.post_tree(
        "W2: B's leaf — posted BEFORE any slash",
        2,
        &[f.leaf(1, USDC)],
        USDC,
    )
    .await;
    assert_eq!(
        (f.root(1).await.bond, f.root(2).await.bond),
        (10 * USDC, 10 * USDC),
        "both roots snapshot the SAME 10 USDC bond"
    );
    lands("challenge W1", f.challenge(&f.rogue, 1)).await;
    lands("challenge W2", f.challenge(&f.rogue, 2)).await;
    let victim = f.victim.pubkey();
    let full = ixs::Ruling::False {
        slash_amount: 10 * USDC,
        victim: &victim,
    };
    lands("rule W1 false for the whole bond", f.resolve(1, full)).await;
    lands(
        "rule W2 false for the SAME whole bond — only the stale snapshot is consulted",
        f.resolve(2, full),
    )
    .await;
    lands("slash W1", f.slash(1, &f.victim_w)).await;
    assert_eq!(f.bond().await, 0, "the first slash took the whole bond");
    code(
        "slash W2",
        &refused("slash W2", f.slash(2, &f.victim_w)).await,
        TOKEN_INSUFFICIENT_FUNDS,
    );
    // Stuck: no corrected ruling, no fresh challenge, any number of slots.
    code(
        "re-rule W2",
        &refused("re-rule W2", f.resolve(2, ixs::Ruling::Stands)).await,
        ROOT_FROZEN,
    );
    code(
        "re-challenge W2",
        &refused("re-challenge W2", f.challenge(&f.rogue, 2)).await,
        ROOT_FROZEN,
    );
    let posted = f.posted_at(2).await;
    f.warp(posted, 1_000_000).await;
    code(
        "slash W2 a million slots later",
        &refused("slash W2 much later", f.slash(2, &f.victim_w)).await,
        TOKEN_INSUFFICIENT_FUNDS,
    );
    assert_eq!(f.root(2).await.status, pool::RootStatus::ProvenFalse);
    assert_eq!(
        f.wallet(&f.victim_w).await,
        10 * USDC,
        "one false root compensated, one not"
    );
    // Only the operator can unstick it — by bonding more, which a liar will not.
    f.fund_bond("the operator bonds 10 USDC more", 10 * USDC)
        .await;
    lands("slash W2 now lands", f.slash(2, &f.victim_w)).await;
    assert_eq!(f.wallet(&f.victim_w).await, 20 * USDC);
}

// ===========================================================================
// A-076 — LOW — a zero-amount leaf claims "successfully".
// ===========================================================================

/// **A-076 (LOW): `claim` has no `ZeroAmount` check and `post_root` accepts a
/// root whose total is 0. A zero-amount leaf therefore claims "successfully":
/// it writes a claim marker, emits `ClaimPaid` for 0 USDC and counts a
/// depositor as paid — noise that every M8 rail refuses with `ZeroAmount`.**
///
/// * No money moves, so LOW. The cost is truth: a verifier counting
///   `ClaimPaid` events or markers as "depositors paid" is misled, and a
///   marker (rent paid by whoever submits) is burned on a nothing.
/// * Fix: `require!(amount > 0, PoolError::ZeroAmount)` in `claim`, and
///   `require!(total_payout > 0)` in `post_root` (or state why a hollow root
///   is allowed).
#[tokio::test]
async fn poc_a076_low_claim_accepts_a_zero_amount_leaf_writing_a_marker_and_a_claimpaid_event() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree(
            "W1: leaves [A 0, B 1 USDC], declared 1 USDC",
            1,
            &[f.leaf(0, 0), f.leaf(1, USDC)],
            USDC,
        )
        .await;
    let hollow = f
        .post_tree(
            "W2: a root whose declared total is ZERO",
            2,
            &[f.leaf(2, 0)],
            0,
        )
        .await;
    assert_eq!(f.root(2).await.total_payout, 0, "a zero-total root posts");
    f.past_window(1).await;
    f.past_window(2).await;

    let ix = f.claim_at_ix(
        &f.deps[0].pubkey(),
        1,
        0,
        &f.deps[0].pubkey(),
        &f.dep_w[0],
        0,
        &tree.proof(0),
    );
    let logs =
        common::simulate_logs(f.banks(), &f.ctx.payer, vec![ix.clone()], &[&f.deps[0]]).await;
    let decoded = events::decode(&logs);
    let paid = events::one(&decoded, "ClaimPaid");
    assert_eq!(
        events::u64_at(&paid.body, 44),
        0,
        "the program announces a ClaimPaid event for 0 USDC"
    );
    lands("A claims a 0 USDC leaf", f.send(ix, &[&f.deps[0]])).await;
    let marker = common::claim_marker(f.banks(), &addrs::root(1), 0)
        .await
        .expect("a marker was written for a zero-amount claim");
    assert_eq!(marker.amount, 0);
    assert_eq!(f.root(1).await.paid_out, 0, "and counted nothing");
    assert_eq!(f.vault().await, 10 * USDC, "no money moved");
    lands(
        "a zero-total root pays a zero leaf too",
        f.claim(&f.deps[2], 2, &hollow, 0, &f.dep_w[2]),
    )
    .await;
    lands(
        "B's real leaf still pays",
        f.claim(&f.deps[1], 1, &tree, 1, &f.dep_w[1]),
    )
    .await;
    assert_eq!(f.wallet(&f.dep_w[1]).await, USDC);
}

// ===========================================================================
// A-077 — the suite itself: two mutants of the program pass all twelve
// doctrine tests. The two pins below go RED on them.
// ===========================================================================

/// **A-077 (MEDIUM, suite gap — invariant 5): no doctrine test claims on a
/// CHALLENGED root AFTER its window has closed, so "freezes that root's
/// payouts until the multisig rules" is only pinned for the window's
/// duration.**
///
/// Mutant `m1` (a scratch COPY of the program, built under gitignored
/// `target/sat3-mutants/`): `claim`'s status check passes whenever the
/// window has elapsed. Against `m1` the doctrine suite is **12/12 green**
/// (run with `POOL_ELF=target/sat3-mutants/elf-m1/pool.so cargo test -p
/// pool --test m11_doctrine`), and THIS test goes red at its first refusal.
/// The fix belongs in the doctrine suite (a new sentence, routed through the
/// director): "a challenge freezes a root for good, window or no window".
#[tokio::test]
async fn sat3_pin_a_challenged_root_stays_frozen_after_its_window_until_the_multisig_rules() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree("W1: A's leaf, 3 USDC", 1, &[f.leaf(0, 3 * USDC)], 3 * USDC)
        .await;
    lands("challenge W1 inside the window", f.challenge(&f.rogue, 1)).await;
    f.past_window(1).await;
    code(
        "the DIRECT door on a challenged root past its window",
        &refused(
            "A claims on the frozen root",
            f.claim(&f.deps[0], 1, &tree, 0, &f.dep_w[0]),
        )
        .await,
        ROOT_FROZEN,
    );
    code(
        "the ASSISTED door on the same root",
        &refused(
            "the backend claims on the frozen root",
            f.claim(&f.backend, 1, &tree, 0, &f.dep_w[0]),
        )
        .await,
        ROOT_FROZEN,
    );
    assert_eq!(f.vault().await, 10 * USDC, "still frozen after the window");
    lands(
        "a ruling still lands after the window",
        f.resolve(1, ixs::Ruling::Stands),
    )
    .await;
    lands(
        "and unfreezes it",
        f.claim(&f.deps[0], 1, &tree, 0, &f.dep_w[0]),
    )
    .await;

    // The other ruling does not expire with the window either.
    f.post_tree("W2: B's leaf, 1 USDC", 2, &[f.leaf(1, USDC)], USDC)
        .await;
    lands("challenge W2", f.challenge(&f.rogue, 2)).await;
    f.past_window(2).await;
    let victim = f.victim.pubkey();
    lands(
        "rule W2 false after its window",
        f.resolve(
            2,
            ixs::Ruling::False {
                slash_amount: USDC,
                victim: &victim,
            },
        ),
    )
    .await;
    lands("slash W2", f.slash(2, &f.victim_w)).await;
}

/// **A-077 (MEDIUM, suite gap — the gate README names as unpinned):
/// `resolve_challenge` on a root that is NOT `Challenged` must refuse.**
///
/// Mutant `m3`: the `require!(status == Challenged)` line is deleted. The
/// doctrine suite is **12/12 green** against it (`POOL_ELF=…/elf-m3/pool.so`),
/// while invariant 11 is broken in the worst way: a "stands" ruling on an
/// UNCHALLENGED root sets `stands_ruled` and waives its whole window. This
/// test goes red on `m3` at its first refusal.
#[tokio::test]
async fn sat3_pin_resolve_challenge_refuses_a_root_that_is_not_challenged() {
    let f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree(
            "W1: A's leaf, 3 USDC — never challenged",
            1,
            &[f.leaf(0, 3 * USDC)],
            3 * USDC,
        )
        .await;
    code(
        "rule an UNCHALLENGED root stands",
        &refused(
            "resolve stands on an active root",
            f.resolve(1, ixs::Ruling::Stands),
        )
        .await,
        ROOT_FROZEN,
    );
    code(
        "rule an UNCHALLENGED root false",
        &refused(
            "resolve false on an active root",
            f.resolve(
                1,
                ixs::Ruling::False {
                    slash_amount: USDC,
                    victim: &f.victim.pubkey(),
                },
            ),
        )
        .await,
        ROOT_FROZEN,
    );
    code(
        "the window was not waived",
        &refused(
            "claim inside the window after the refused rulings",
            f.claim(&f.backend, 1, &tree, 0, &f.dep_w[0]),
        )
        .await,
        CHALLENGE_WINDOW_OPEN,
    );
    let root = f.root(1).await;
    assert_eq!(root.status, pool::RootStatus::Active);
    assert!(!root.stands_ruled, "no waiver leaked in");
    assert_eq!(root.ruled_slash, 0, "no slash was recorded");
}

// ===========================================================================
// ATTEMPTED CLEAN — attacks that came back clean, kept as executable
// evidence (the report's "attempted clean" list).
// ===========================================================================

/// **CLEAN (A): second-preimage, wrong-depth, trailing-node and wrong-index
/// proofs are all `InvalidProof`, and deep/odd trees pay honestly at their
/// own indices.** A leaf hash offered where an interior node belongs fails
/// (the 40- and 64-byte preimages cannot stand in for each other); a proof
/// that is too short, too long, or another leaf's fails; the one gap is the
/// index binding of A-068 (same low bits), which this test deliberately
/// does NOT exercise.
#[tokio::test]
async fn clean_merkle_second_preimage_wrong_depth_trailing_and_wrong_index_proofs_are_refused() {
    let mut f = fixture().await;
    f.prepay("renter prepays 60 USDC", 60 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    let leaves = [
        f.leaf(0, USDC),
        f.leaf(1, 2 * USDC),
        f.leaf(2, 3 * USDC),
        f.leaf(3, 4 * USDC),
    ];
    let tree = merkle::Tree::new(&leaves);
    f.post_tree("W1: four leaves, depth 2", 1, &leaves, 10 * USDC)
        .await;
    f.past_window(1).await;
    let (l0, l1, l2) = (
        merkle::leaf_hash(&leaves[0]),
        merkle::leaf_hash(&leaves[1]),
        merkle::leaf_hash(&leaves[2]),
    );
    let n23 = merkle::node_hash(l2, merkle::leaf_hash(&leaves[3]));
    code(
        "a LEAF hash where an interior node is expected",
        &f.refusal("leaf offered as a node", 0, 1, 0, USDC, &[l1, l2])
            .await,
        INVALID_PROOF,
    );
    code(
        "too short (wrong depth)",
        &f.refusal("one sibling for a depth-2 tree", 0, 1, 0, USDC, &[l1])
            .await,
        INVALID_PROOF,
    );
    code(
        "no proof at all",
        &f.refusal("empty proof for a depth-2 tree", 0, 1, 0, USDC, &[])
            .await,
        INVALID_PROOF,
    );
    code(
        "a trailing node appended to a valid proof",
        &f.refusal(
            "valid proof plus one more node",
            0,
            1,
            0,
            USDC,
            &[l1, n23, tree.root()],
        )
        .await,
        INVALID_PROOF,
    );
    code(
        "another leaf's proof",
        &f.refusal(
            "leaf 1 with leaf 0's proof",
            1,
            1,
            1,
            2 * USDC,
            &tree.proof(0),
        )
        .await,
        INVALID_PROOF,
    );
    code(
        "the right proof under a wrong index of the OTHER parity",
        &f.refusal(
            "leaf 2's proof at index 3",
            2,
            1,
            3,
            3 * USDC,
            &tree.proof(2),
        )
        .await,
        INVALID_PROOF,
    );
    code(
        "a tampered amount",
        &f.refusal(
            "one micro-USDC more than the leaf says",
            0,
            1,
            0,
            USDC + 1,
            &tree.proof(0),
        )
        .await,
        INVALID_PROOF,
    );
    assert_eq!(f.vault().await, 60 * USDC, "no forgery was paid");
    let _ = l0;

    // Deep and odd trees pay honestly — including the self-paired last leaf.
    let five = [
        f.leaf(0, USDC),
        f.leaf(1, 2 * USDC),
        f.leaf(2, 3 * USDC),
        f.leaf(3, 4 * USDC),
        f.leaf(0, 5 * USDC),
    ];
    let t5 = f
        .post_tree(
            "W2: five leaves — odd, the last pairs with itself",
            2,
            &five,
            15 * USDC,
        )
        .await;
    assert_eq!(t5.proof(4).len(), 3, "five leaves make a depth-3 tree");
    f.past_window(2).await;
    for leaf in 0..5u32 {
        let dep = leaf as usize % 4;
        lands(
            &format!("leaf {leaf} of the five-leaf tree pays at its own index"),
            f.claim(&f.deps[dep], 2, &t5, leaf, &f.dep_w[dep]),
        )
        .await;
    }
    let six = [
        f.leaf(0, USDC),
        f.leaf(1, 2 * USDC),
        f.leaf(2, 3 * USDC),
        f.leaf(3, 4 * USDC),
        f.leaf(0, 5 * USDC),
        f.leaf(1, 6 * USDC),
    ];
    let t6 = f
        .post_tree("W3: six leaves, depth 3", 3, &six, 21 * USDC)
        .await;
    f.past_window(3).await;
    for leaf in 0..6u32 {
        let dep = leaf as usize % 4;
        lands(
            &format!("leaf {leaf} of the six-leaf tree pays"),
            f.claim(&f.deps[dep], 3, &t6, leaf, &f.dep_w[dep]),
        )
        .await;
    }
    assert_eq!(
        f.wallet(&f.dep_w[0]).await,
        12 * USDC,
        "A was paid exactly its four honest leaves (1 + 5, twice)"
    );
    assert_eq!(f.vault().await, 60 * USDC - 15 * USDC - 21 * USDC);
}

/// **CLEAN (B, F): the window's exact boundary holds for claim and
/// challenge; a spoofed clock account cannot post a root or pay a claim;
/// the direct and assisted doors are refused on a `ProvenFalse` and on a
/// `Slashed` root (the direct door on a slashed root never ran on devnet);
/// a non-admin cannot rule.**
#[tokio::test]
async fn clean_clock_boundary_a_spoofed_clock_and_the_slashed_root_gates() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;

    // The boundary, to the slot.
    let t1 = f
        .post_tree("W1: A's leaf, 3 USDC", 1, &[f.leaf(0, 3 * USDC)], 3 * USDC)
        .await;
    let p1 = f.posted_at(1).await;
    f.warp(p1, 99).await;
    code(
        "claim at posted_at + 99",
        &f.refusal("claim one slot early", 0, 1, 0, 3 * USDC, &t1.proof(0))
            .await,
        CHALLENGE_WINDOW_OPEN,
    );
    f.warp(p1, 100).await;
    lands(
        "claim at posted_at + 100",
        f.claim(&f.deps[0], 1, &t1, 0, &f.dep_w[0]),
    )
    .await;
    f.post_tree("W2: B's leaf", 2, &[f.leaf(1, USDC)], USDC)
        .await;
    let p2 = f.posted_at(2).await;
    f.warp(p2, 100).await;
    code(
        "challenge at posted_at + 100",
        &refused("challenge one slot late", f.challenge(&f.rogue, 2)).await,
        CHALLENGE_WINDOW_CLOSED,
    );

    // A spoofed clock: Anchor checks the sysvar ADDRESS, so neither an
    // all-zero stand-in (which would read as slot 0) nor a missing account
    // can post a back-dated root or pay inside the window.
    let fake = Keypair::new();
    let rent = f.banks().get_rent().await.expect("bank answers");
    let create = solana_system_interface::instruction::create_account(
        &f.ctx.payer.pubkey(),
        &fake.pubkey(),
        rent.minimum_balance(40),
        40,
        &solana_system_interface::program::ID,
    );
    lands(
        "create a zero-filled stand-in for the clock",
        f.send(create, &[&fake]),
    )
    .await;
    let mut spoofed = f.post_ix(3, t1.root(), 0, 1);
    spoofed.accounts[6] = AccountMeta::new_readonly(fake.pubkey(), false);
    let err = refused(
        "post_root with a spoofed clock",
        f.send(spoofed, &[&f.backend]),
    )
    .await;
    code_not_pool_error("post_root with a spoofed clock", &err);
    assert!(
        common::settlement_root(f.banks(), 3).await.is_none(),
        "no back-dated root was born"
    );
    let t3 = f
        .post_tree(
            "W3: C's leaf, inside its window",
            3,
            &[f.leaf(2, USDC)],
            USDC,
        )
        .await;
    let mut spoofed = f.claim_at_ix(
        &f.deps[2].pubkey(),
        3,
        0,
        &f.deps[2].pubkey(),
        &f.dep_w[2],
        USDC,
        &t3.proof(0),
    );
    spoofed.accounts[7] = AccountMeta::new_readonly(fake.pubkey(), false);
    code_not_pool_error(
        "claim with a spoofed clock",
        &refused(
            "claim with the stand-in clock",
            f.send(spoofed, &[&f.deps[2]]),
        )
        .await,
    );
    let mut missing = f.claim_at_ix(
        &f.deps[2].pubkey(),
        3,
        0,
        &f.deps[2].pubkey(),
        &f.dep_w[2],
        USDC,
        &t3.proof(0),
    );
    missing.accounts[7] = AccountMeta::new_readonly(Keypair::new().pubkey(), false);
    code_not_pool_error(
        "claim with a nonexistent clock account",
        &refused("claim with no clock", f.send(missing, &[&f.deps[2]])).await,
    );
    assert_eq!(
        f.vault().await,
        7 * USDC,
        "nothing paid through a spoofed clock"
    );

    // The slashed root, both doors, before and after the slash.
    let t4 = f
        .post_tree("W4: D's leaf", 4, &[f.leaf(3, USDC)], USDC)
        .await;
    lands("challenge W4", f.challenge(&f.rogue, 4)).await;
    lands(
        "rule W4 false",
        f.resolve(
            4,
            ixs::Ruling::False {
                slash_amount: USDC,
                victim: &f.victim.pubkey(),
            },
        ),
    )
    .await;
    code(
        "the direct door on a ProvenFalse root",
        &f.refusal(
            "D claims on a proven-false root",
            3,
            4,
            0,
            USDC,
            &t4.proof(0),
        )
        .await,
        ROOT_FROZEN,
    );
    lands("slash W4", f.slash(4, &f.victim_w)).await;
    code(
        "the direct door on a SLASHED root",
        &f.refusal("D claims on a slashed root", 3, 4, 0, USDC, &t4.proof(0))
            .await,
        ROOT_FROZEN,
    );
    code(
        "the assisted door on the slashed root",
        &refused(
            "the backend claims on a slashed root",
            f.claim(&f.backend, 4, &t4, 0, &f.dep_w[3]),
        )
        .await,
        ROOT_FROZEN,
    );
    // Nobody but the admin rules — the attempting key is NAMED and SIGNS,
    // so the refusal is the program's `has_one` gate (the A-065 shape).
    for who in [&f.rogue, &f.backend] {
        let ix = ixs::resolve_challenge(
            &addrs::pool(),
            &who.pubkey(),
            &addrs::root(4),
            &addrs::bond(),
            &f.victim_w,
            4,
            ixs::Ruling::Stands,
        );
        refused("a non-admin rules", f.send(ix, &[who])).await;
    }
    assert_eq!(f.root(4).await.status, pool::RootStatus::Slashed);
}

/// **CLEAN (C, F): the money arithmetic and the bond's doors.** `u64::MAX`
/// refuses on both sides (over the vault; past the declared total); the
/// vault-plus-one refuses; `fund_bond(0)` is `ZeroAmount`; a stranger cannot
/// bond; the backend's own signature cannot move the bond vault; no unbond
/// instruction exists; a slash executes exactly once; the next root
/// snapshots the reduced bond.
#[tokio::test]
async fn clean_numbers_bond_doors_and_the_absent_unbond_instruction() {
    let mut f = fixture().await;
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("operator bonds 10 USDC", 10 * USDC).await;
    code(
        "fund_bond(0)",
        &refused("fund_bond(0)", f.send(f.fund_bond_ix(0), &[&f.backend])).await,
        ZERO_AMOUNT,
    );
    refused(
        "a stranger bonds",
        f.send(
            ixs::fund_bond(
                &addrs::pool(),
                &f.rogue.pubkey(),
                &f.backend_w,
                &f.usdc,
                &addrs::bond_vault(),
                &addrs::bond(),
                USDC,
            ),
            &[&f.rogue],
        ),
    )
    .await;
    code(
        "the backend's own signature on a raw transfer out of the bond vault",
        &refused(
            "raw transfer from the bond vault",
            f.send(
                ixs::raw_v3_transfer(
                    &addrs::bond_vault(),
                    &f.backend_w,
                    &f.backend.pubkey(),
                    USDC,
                ),
                &[&f.backend],
            ),
        )
        .await,
        TOKEN_OWNER_MISMATCH,
    );
    for name in ["unbond", "withdraw_bond", "claim_bond"] {
        let hopeful = common::ix(
            name,
            (),
            vec![
                AccountMeta::new(addrs::pool(), false),
                AccountMeta::new(addrs::bond_vault(), false),
                AccountMeta::new(f.backend_w, false),
                AccountMeta::new_readonly(f.backend.pubkey(), true),
                AccountMeta::new_readonly(common::TOKEN_V3, false),
            ],
        );
        code(
            &format!("a hopeful `{name}` instruction"),
            &refused(name, f.send(hopeful, &[&f.backend])).await,
            ANCHOR_INSTRUCTION_FALLBACK_NOT_FOUND,
        );
    }
    assert_eq!(f.bond().await, 10 * USDC, "the bond did not move");

    let max_leaf = [merkle::Leaf {
        depositor: f.deps[0].pubkey(),
        amount: u64::MAX,
    }];
    let t1 = f
        .post_tree(
            "W1: one leaf of u64::MAX micro-USDC, declared 1",
            1,
            &max_leaf,
            1,
        )
        .await;
    code(
        "declare u64::MAX",
        &refused(
            "post u64::MAX",
            f.send(f.post_ix(2, t1.root(), u64::MAX, 1), &[&f.backend]),
        )
        .await,
        ROOT_EXCEEDS_VAULT,
    );
    code(
        "declare the vault plus one",
        &refused(
            "post vault + 1",
            f.send(f.post_ix(2, t1.root(), 10 * USDC + 1, 1), &[&f.backend]),
        )
        .await,
        ROOT_EXCEEDS_VAULT,
    );
    f.past_window(1).await;
    code(
        "claim u64::MAX against a declared total of 1",
        &f.refusal("claim u64::MAX", 0, 1, 0, u64::MAX, &t1.proof(0))
            .await,
        PAYOUT_EXCEEDS_TOTAL,
    );

    // Exactly once — proven here, as the kickoff asked.
    f.post_tree("W2: A's leaf", 2, &[f.leaf(0, USDC)], USDC)
        .await;
    lands("challenge W2", f.challenge(&f.rogue, 2)).await;
    lands(
        "rule W2 false, 1 USDC",
        f.resolve(
            2,
            ixs::Ruling::False {
                slash_amount: USDC,
                victim: &f.victim.pubkey(),
            },
        ),
    )
    .await;
    lands("slash W2", f.slash(2, &f.victim_w)).await;
    code(
        "slash W2 a second time",
        &refused("second slash", f.slash(2, &f.victim_w)).await,
        ROOT_NOT_PROVEN_FALSE,
    );
    assert_eq!(
        (f.bond().await, f.wallet(&addrs::bond_vault()).await),
        (9 * USDC, 9 * USDC),
        "record and vault agree to the micro-unit"
    );
    f.post_tree("W3: B's leaf", 3, &[f.leaf(1, USDC)], USDC)
        .await;
    assert_eq!(
        f.root(3).await.bond,
        9 * USDC,
        "the next root snapshots the reduced bond"
    );
}

// ---------------------------------------------------------------------------
// Events (invariant 8) on paths the doctrine suite never walks.
// ---------------------------------------------------------------------------

/// Runs ONE instruction twice: SIMULATED first (the only path that exposes
/// logs), then EXECUTED — feeding the events-only subscriber on the way.
#[allow(clippy::too_many_arguments)]
async fn observed(
    f: &F,
    step: &str,
    ix: Instruction,
    signers: &[&Keypair],
    subscriber: &mut events::Subscriber,
    names: &mut Vec<&'static str>,
) {
    let logs = common::simulate_logs(f.banks(), &f.ctx.payer, vec![ix.clone()], signers).await;
    let decoded = events::decode(&logs);
    assert_eq!(
        decoded.len(),
        1,
        "`{step}` must emit exactly ONE event (got {:?})",
        decoded.iter().map(|d| d.name).collect::<Vec<_>>()
    );
    subscriber.apply(&decoded[0]);
    names.push(decoded[0].name);
    lands(step, f.send(ix, signers)).await;
}

/// **CLEAN (G): every state change on the unwalked paths emits exactly one
/// event, and an events-only subscriber ends equal to the chain.** The
/// paths: a RE-challenge after an in-window `stands` ruling (two rulings on
/// one root), a claim paid inside the window on the ruling's waiver, and a
/// `RootFalse` ruling of ZERO. No missing event, no wrong field.
#[tokio::test]
async fn clean_events_rebuild_the_state_on_paths_the_doctrine_suite_never_walks() {
    let f = fixture().await;
    let mut sub = events::Subscriber::default();
    let mut names: Vec<&'static str> = Vec::new();
    observed(
        &f,
        "fund_bond 10 USDC",
        f.fund_bond_ix(10 * USDC),
        &[&f.backend],
        &mut sub,
        &mut names,
    )
    .await;
    observed(
        &f,
        "prepay 10 USDC",
        f.prepay_ix(&f.renter, &f.renter_source, 10 * USDC),
        &[&f.backend, &f.renter],
        &mut sub,
        &mut names,
    )
    .await;
    let w1 = merkle::Tree::new(&[f.leaf(0, 3 * USDC), f.leaf(1, 2 * USDC)]);
    observed(
        &f,
        "post W1",
        f.post_ix(1, w1.root(), 5 * USDC, 2),
        &[&f.backend],
        &mut sub,
        &mut names,
    )
    .await;
    for _ in 0..2 {
        observed(
            &f,
            "challenge W1 (a re-challenge after a stands ruling the second time)",
            f.challenge_ix(&f.rogue.pubkey(), 1),
            &[&f.rogue],
            &mut sub,
            &mut names,
        )
        .await;
        observed(
            &f,
            "rule W1 stands",
            f.resolve_ix(1, ixs::Ruling::Stands),
            &[&f.admin],
            &mut sub,
            &mut names,
        )
        .await;
    }
    observed(
        &f,
        "A claims INSIDE the window on the ruling's waiver",
        f.claim_at_ix(
            &f.deps[0].pubkey(),
            1,
            0,
            &f.deps[0].pubkey(),
            &f.dep_w[0],
            3 * USDC,
            &w1.proof(0),
        ),
        &[&f.deps[0]],
        &mut sub,
        &mut names,
    )
    .await;
    let w2 = merkle::Tree::new(&[f.leaf(2, USDC)]);
    observed(
        &f,
        "post W2",
        f.post_ix(2, w2.root(), USDC, 1),
        &[&f.backend],
        &mut sub,
        &mut names,
    )
    .await;
    observed(
        &f,
        "challenge W2",
        f.challenge_ix(&f.rogue.pubkey(), 2),
        &[&f.rogue],
        &mut sub,
        &mut names,
    )
    .await;
    let victim = f.victim.pubkey();
    observed(
        &f,
        "rule W2 FALSE with a slash of zero",
        f.resolve_ix(
            2,
            ixs::Ruling::False {
                slash_amount: 0,
                victim: &victim,
            },
        ),
        &[&f.admin],
        &mut sub,
        &mut names,
    )
    .await;
    observed(
        &f,
        "slash W2 (zero)",
        f.slash_ix(2, &f.victim_w),
        &[],
        &mut sub,
        &mut names,
    )
    .await;

    // The mirror built from events ALONE, against the chain.
    assert_eq!(sub.vault, f.vault().await, "the vault rebuilt from events");
    assert_eq!(sub.bond, f.bond().await, "the bond rebuilt from events");
    for window in [1u64, 2u64] {
        let chain = f.root(window).await;
        let mirror = sub
            .roots
            .get(&window)
            .unwrap_or_else(|| panic!("the events never described window {window}"));
        assert_eq!(
            (
                mirror.merkle_root,
                mirror.total_payout,
                mirror.posted_at,
                mirror.bond
            ),
            (
                chain.merkle_root,
                chain.total_payout,
                chain.posted_at,
                chain.bond
            ),
            "window {window}: the root's write-once fields"
        );
        assert_eq!(
            (
                mirror.challenger,
                mirror.evidence,
                mirror.ruled_slash,
                mirror.victim
            ),
            (
                chain.challenger,
                chain.evidence,
                chain.ruled_slash,
                chain.victim
            ),
            "window {window}: the dispute fields"
        );
        assert_eq!(
            (mirror.stands_ruled, mirror.paid_out),
            (chain.stands_ruled, chain.paid_out),
            "window {window}: the waiver and the payout ledger"
        );
        assert_eq!(sub.status[&window], chain.status, "window {window}: status");
    }
    let paid = sub
        .markers
        .get(&(1, 0))
        .expect("the events paid leaf 0 of window 1");
    assert_eq!(
        (paid.depositor, paid.amount),
        (f.deps[0].pubkey(), 3 * USDC)
    );
    assert_eq!(
        names.len(),
        12,
        "twelve steps, twelve events, none unaccounted"
    );
    assert_eq!(names.iter().filter(|n| **n == "RootChallenged").count(), 3);
    assert_eq!(
        names.iter().filter(|n| **n == "ChallengeResolved").count(),
        3
    );
}

// ===========================================================================
// K — role concentration: what "one key in every seat" really means.
// ===========================================================================

/// **K (demonstration, not a finding): one key holding the backend key, a
/// depositor key and the admin (both multisig keys) passes every identity
/// check in the settlement rail and is paid inside its own window.**
///
/// With K in every seat the following checks become VACUOUS:
/// `has_one = backend_authority` (post_root, fund_bond, prepay);
/// `require_exit_authority` (both claim doors are K);
/// `destination.owner == depositor` (K names K); `has_one = admin_authority`
/// (K rules on K's own challenge — so `RootStands`'s window waiver is K's to
/// grant, and a `RootFalse` ruling can name K as victim); the `challenge`
/// signer (K challenges K). What still binds K is only arithmetic and
/// structure: invariants 1, 2 (modulo A-068), 3, 7, 9, 10, 11 and 12.
/// Instructions one key could then run: ALL fifteen — initialize (if it also
/// holds the upgrade authority), record_contribution, burn_claims, prepay_renter,
/// refund_renter, pause, resume, both rotations, fund_bond, post_root, claim,
/// challenge, resolve_challenge, slash_bond.
#[tokio::test]
async fn k_one_key_in_every_seat_passes_every_identity_check_and_is_paid_inside_its_own_window() {
    let f = fixture_with({
        // One throwaway seed, re-used for both seats.
        let seed = [0x5A; 32];
        move || Keypair::new_from_array(seed)
    })
    .await;
    assert_eq!(
        f.admin.pubkey(),
        f.backend.pubkey(),
        "one key holds both seats"
    );
    f.prepay("renter prepays 10 USDC", 10 * USDC).await;
    f.fund_bond("K bonds 10 USDC", 10 * USDC).await;
    let tree = f
        .post_tree(
            "K posts a root naming K: 4 USDC",
            1,
            &[f.op_leaf(4 * USDC)],
            4 * USDC,
        )
        .await;
    lands("K challenges its own root", f.challenge(&f.backend, 1)).await;
    lands(
        "K, as the multisig, rules its own challenge STANDS",
        f.resolve(1, ixs::Ruling::Stands),
    )
    .await;
    let before = f.wallet(&f.backend_w).await;
    lands(
        "K, as the named depositor, claims through the DIRECT door inside the window",
        f.claim(&f.backend, 1, &tree, 0, &f.backend_w),
    )
    .await;
    assert_eq!(
        f.wallet(&f.backend_w).await - before,
        4 * USDC,
        "K paid K, at once"
    );
    lands(
        "K rotates the backend key — to K's other key — itself",
        f.send(
            ixs::rotate(
                "set_backend_authority",
                &addrs::pool(),
                &f.admin.pubkey(),
                &f.rogue.pubkey(),
            ),
            &[&f.admin],
        ),
    )
    .await;
    for name in ["pause", "resume"] {
        lands(
            &format!("K toggles the circuit breaker itself: {name}"),
            f.send(
                ixs::toggle(name, &addrs::pool(), &f.admin.pubkey()),
                &[&f.admin],
            ),
        )
        .await;
    }
}

// ===========================================================================
// I — the `sol_sha256` syscall address (AUDIT A-063), recomputed.
// ===========================================================================

/// **I (control): the murmur3 arithmetic `settlement.rs` transmutes into a
/// function pointer reproduces the VM's published syscall addresses.** A
/// verbatim COPY of the program's private `const fn` (the program's is not
/// `pub`); `sol_log_` = 0x207559bd is the VM's long-documented static
/// syscall address, so the algorithm is checked against something outside
/// this repo, and `sol_sha256` = 0x11f49d86 is A-063's figure. The soundness
/// argument holds for every REACHABLE length by construction: `sha256` has
/// exactly two call sites (`leaf_hash`, a fixed 40-byte stack array, and
/// `node_hash`, a fixed 64-byte one) — empty input and "near the buffer
/// bound" are unreachable, and both reachable lengths are checked bit for
/// bit against the host `sha2` by every Merkle test in this file.
#[test]
fn i_sol_sha256_syscall_address_is_the_vm_registry_key() {
    const fn murmur3_32(buf: &[u8], seed: u32) -> u32 {
        const fn pre_mix(buf: [u8; 4]) -> u32 {
            u32::from_le_bytes(buf)
                .wrapping_mul(0xcc9e2d51)
                .rotate_left(15)
                .wrapping_mul(0x1b873593)
        }
        let mut hash = seed;
        let mut i = 0;
        while i < buf.len() / 4 {
            let buf = [buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]];
            hash ^= pre_mix(buf);
            hash = hash.rotate_left(13);
            hash = hash.wrapping_mul(5).wrapping_add(0xe6546b64);
            i += 1;
        }
        match buf.len() % 4 {
            0 => {}
            1 => hash ^= pre_mix([buf[i * 4], 0, 0, 0]),
            2 => hash ^= pre_mix([buf[i * 4], buf[i * 4 + 1], 0, 0]),
            3 => hash ^= pre_mix([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], 0]),
            _ => {}
        }
        hash ^= buf.len() as u32;
        hash ^= hash.wrapping_shr(16);
        hash = hash.wrapping_mul(0x85ebca6b);
        hash ^= hash.wrapping_shr(13);
        hash = hash.wrapping_mul(0xc2b2ae35);
        hash ^= hash.wrapping_shr(16);
        hash
    }
    assert_eq!(
        murmur3_32(b"sol_log_", 0),
        0x2075_59bd,
        "the VM's published sol_log_ address"
    );
    assert_eq!(
        murmur3_32(b"sol_sha256", 0),
        0x11f4_9d86,
        "sol_sha256's address — the constant settlement.rs calls (A-063)"
    );
}
