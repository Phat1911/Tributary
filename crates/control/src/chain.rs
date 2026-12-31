//! The chain as the control plane uses it (D50): a reader and a signer. No Solana
//! type crosses this line; Session B supplies the implementation (AGENTS.md step 14).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub mod http;

/// Boxed, Send future shared by every object-safe chain call.
pub type ChainFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A renter's confirmed prepaid record (`[prepaid, renter]`), micro-USDC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepaidRecord {
    pub renter: String,
    pub amount_micros: i64,
}

/// A transaction the backend key signed, opaque to the product.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedTransaction {
    pub transaction: String,
    pub signature: String,
}

/// The prepay the backend is asked to co-sign: `renter` owns the record, `renter_key` owns the paying account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepayIntent {
    pub renter: String,
    pub renter_key: String,
    pub amount_micros: i64,
}

/// The assisted refund the backend is asked to send (D50: `destination` is the renter's own wallet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundIntent {
    pub renter: String,
    pub destination: String,
    pub amount_micros: i64,
}

/// What the chain answered when it refused: the program's error name, or the client's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainError(pub String);

impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChainError {}

/// The chain's read side: the only thing the product may believe about a renter's money.
pub trait ChainReader: Send + Sync {
    /// The confirmed record for `renter`; `None` when no record account exists.
    fn prepaid_record(
        &self,
        renter: &str,
    ) -> ChainFuture<'_, Result<Option<PrepaidRecord>, ChainError>>;
}

/// The backend key's side: it co-signs, it sends an assisted refund, it checks a wallet's signature.
pub trait ChainSigner: Send + Sync {
    /// Co-signs a prepay; the door, not the key, decides whose prepay that may be (A-043).
    fn sign_prepay(
        &self,
        intent: &PrepayIntent,
    ) -> ChainFuture<'_, Result<SignedTransaction, ChainError>>;

    /// Builds, signs and sends an assisted refund; answers with the transaction signature.
    fn send_refund(&self, intent: &RefundIntent) -> ChainFuture<'_, Result<String, ChainError>>;

    /// Whether `signature` is `wallet`'s signature over `message`.
    fn verify_wallet_signature(&self, wallet: &str, message: &str, signature: &str) -> bool;
}

/// Reader and signer as one operator wires them into a process.
#[derive(Clone)]
pub struct ChainDoor {
    pub reader: Arc<dyn ChainReader>,
    pub signer: Arc<dyn ChainSigner>,
}
