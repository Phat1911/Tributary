//! On-chain state for the root-pool custody program.
//!
//! The layout is deliberately minimal: ONE singleton config PDA, ONE USDC
//! vault token account (renter prepaid only — never depositor principal,
//! D40), ONE claim mint, ONE claim token account per depositor identity,
//! and ONE prepaid record per renter identity. Every record here mirrors a
//! row the internal ledger already keeps (see `lib.rs` module docs for the
//! exact correspondence) — reconciliation cheapness is a layout property,
//! so nothing on-chain carries a shape the books cannot answer with a
//! single query.

use anchor_lang::prelude::*;

/// Seed for the singleton `Pool` config PDA. The root pool is singular
/// (SPEC §3.2), so one fixed seed is the whole namespace — a second pool
/// cannot exist under this program, by construction.
pub const SEED_POOL: &[u8] = b"pool";

/// Seed suffix for the USDC escrow vault token account (owned by the `Pool`
/// PDA, so only this program can move custodial cash).
pub const SEED_VAULT: &[u8] = b"vault";

/// Seed suffix for the Token-2022 claim mint PDA (the claim registry).
pub const SEED_CLAIM_MINT: &[u8] = b"claim_mint";

/// Seed prefix for per-depositor claim token accounts:
/// `[SEED_CLAIM, depositor_pubkey]` — one stable account per depositor
/// identity, which is exactly the key M11's Merkle leaves will use.
pub const SEED_CLAIM: &[u8] = b"claim";

/// Seed prefix for per-renter prepaid records:
/// `[SEED_PREPAID, renter_pubkey]` — the on-chain twin of the renter's
/// `prepaid.renter` ledger row. Money-custody class: a bare u64 kept so a
/// refund can be bounded by the renter's OWN on-chain record (never an
/// operator-attested amount) — the M10 refund rail (D40 ruling, 2026-10-31).
pub const SEED_PREPAID: &[u8] = b"prepaid";

/// Both mints use 6 decimals: USDC natively, the claim mint by our choice.
/// 1 claim unit therefore equals exactly 1 micro-USD of contributed
/// principal — the same integer micro-unit the internal ledger's `MicroUsd`
/// newtype uses (SPEC §6, M7). No conversion, no rounding, no floats.
pub const DECIMALS: u8 = 6;

/// The singleton configuration account. Authority model:
/// * `admin_authority` — the Squads multisig vault PDA (devnet: 2-of-2
///   founder + teammate). It signs admin instructions only through a
///   multisig-executed transaction, so every admin action is a 2-of-2 vote.
///   On-chain this is just a pubkey: whoever can produce its signature
///   passes, and on devnet only the Squads program can (PDA signature).
/// * `backend_authority` — the operator's hot key. It signs
///   deposit/withdraw so members, renters and depositors NEVER need a
///   wallet (rule 10): the backend submits on their behalf, custodially.
#[account]
#[derive(InitSpace)]
pub struct Pool {
    /// Multisig vault PDA — pause/unpause, authority rotations.
    pub admin_authority: Pubkey,
    /// Operator backend hot key — signs deposit/withdraw (rule 10).
    pub backend_authority: Pubkey,
    /// The USDC mint this pool custodies (devnet faucet USDC; SPL Token v3).
    pub usdc_mint: Pubkey,
    /// The claim mint (Token-2022, NonTransferable — the claim registry).
    pub claim_mint: Pubkey,
    /// Cached vault address for cheap reads/mirroring (derivable from
    /// seeds; stored so external tooling reads ONE account to know everything).
    pub vault: Pubkey,
    /// Circuit breaker: when true, deposits, withdrawals, root posting and
    /// claims are refused. Dispute resolution and ruled slashes stay usable.
    /// Admin-only toggle — an operator incident response lever.
    pub paused: bool,
    /// Bump of the `Pool` PDA itself (needed to sign CPIs as the pool).
    pub bump: u8,
    /// Reserved, zero-filled. M11-A (2026-11-26) put settlement STATE in
    /// its own PDA family instead — `settlement.rs`: one root per window,
    /// one marker per leaf, one bond record — because 64 bytes on the
    /// singleton cannot hold a root per window. The challenge-window length
    /// is a published constant
    /// (`settlement::CHALLENGE_WINDOW_SLOTS`), not an argument. This space
    /// stays available for parameters a multisig vote would set. The Session D
    /// counters below are appended after every legacy field; upgrading an
    /// existing deployment still needs an explicit account-migration plan.
    ///
    /// Rule-8 guardrail (director-approved 2026-10-31): if the operator fee
    /// band ever goes on-chain, it lands HERE behind a multisig vote — and
    /// a vote alone still never satisfies rule 8: an on-chain band change
    /// additionally requires explicit user approval + a D-log entry.
    #[max_len(64)]
    pub reserved: [u8; 64],
    /// Micro-USDC still promised by Active or Challenged roots. Posting adds
    /// the declared total; each claim releases what it pays; a false ruling
    /// releases the unpaid remainder. Both refund doors preserve this amount.
    pub reserved_by_roots: u64,
    /// Micro-USDC of bond already ruled to ProvenFalse roots but not yet paid.
    /// A new false ruling is capped by `bond.amount - pending_slash`; executing
    /// a slash reduces the bond and this reservation by the same amount.
    pub pending_slash: u64,
    /// Sum of DECLARED totals for not-fully-paid Active and Challenged roots.
    /// Partial claims shrink only `reserved_by_roots`; the completing claim,
    /// a false ruling or expiry removes the root's whole declared total (R13).
    pub live_declared: u64,
    /// Total slots spent paused across all completed pauses. A root snapshots
    /// this value at posting so only later pauses extend its effective window.
    pub total_paused_slots: i64,
    /// Slot in which the current pause began, or zero while active. Resume
    /// adds `clock.slot - paused_at` to `total_paused_slots` and clears this.
    pub paused_at: i64,
}

/// Per-renter prepaid record — the on-chain twin of `prepaid.renter`.
///
/// This is the ONLY USDC-denominated record besides the vault itself, and
/// the two must always reconcile: `vault.amount == Σ prepaid.amount`
/// (the journey suite asserts it after every renter movement). Renter
/// money is a LIABILITY (rule 7), so its record is what bounds refunds:
/// `refund_renter` requires `amount ≤ this.amount` — an on-chain fact,
/// not an operator attestation.
#[account]
#[derive(InitSpace)]
pub struct RenterPrepaid {
    /// Micro-USDC prepaid and not yet refunded for this renter.
    pub amount: u64,
    /// Bump of this PDA (stored so refunds never re-derive it).
    pub bump: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_match_usdc_micro_units() {
        // The seam contract: on-chain minor units == ledger MicroUsd units.
        assert_eq!(DECIMALS, 6);
    }

    #[test]
    fn pool_space_fits_reserved_headroom() {
        // 8 = Anchor discriminator. If this stops holding, a serialized old
        // account would not fit a future realloc — fail loudly instead.
        // (`const { }` so clippy sees a compile-time assertion, not a
        // runtime one on constants.)
        const {
            assert!(8 + Pool::INIT_SPACE >= 8 + 32 * 5 + 1 + 1 + 64);
        }
    }

    #[test]
    fn seeds_are_distinct() {
        // Colliding seeds would alias PDAs; pin pairwise distinctness.
        let seeds = [
            SEED_POOL,
            SEED_VAULT,
            SEED_CLAIM_MINT,
            SEED_CLAIM,
            SEED_PREPAID,
        ];
        for (i, a) in seeds.iter().enumerate() {
            for (j, b) in seeds.iter().enumerate() {
                if i != j {
                    assert_ne!(a, b);
                }
            }
        }
    }

    #[test]
    fn renter_prepaid_space_is_tight() {
        // 8 = Anchor discriminator + amount + bump. A tight layout keeps
        // rent cheap and makes accidental field additions visible here.
        assert_eq!(8 + RenterPrepaid::INIT_SPACE, 8 + 8 + 1);
    }
}
