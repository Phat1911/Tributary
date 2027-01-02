use std::str::FromStr;
use std::sync::Arc;

use base64::Engine as _;
use sha2::{Digest, Sha256};
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_client::rpc_config::RpcSimulateTransactionConfig;
use solana_sdk::account::Account;
use solana_sdk::hash::Hash;
use solana_sdk::instruction::{AccountMeta, Instruction};
use solana_sdk::message::Message;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::{Keypair, Signature, Signer};
use solana_sdk::transaction::Transaction;
use tributary_control::chain::{
    ChainDoor, ChainError, ChainFuture, ChainReader, ChainSigner, PrepaidRecord, PrepayIntent,
    RefundIntent, SignedTransaction,
};

pub const SEED_POOL: &[u8] = b"pool";
pub const SEED_VAULT: &[u8] = b"vault";
pub const SEED_PREPAID: &[u8] = b"prepaid";
pub const PREPAID_ACCOUNT_LEN: usize = 17;
const TOKEN_V3_BYTES: [u8; 32] = [
    0x06, 0xdd, 0xf6, 0xe1, 0xd7, 0x65, 0xa1, 0x93, 0xd9, 0xcb, 0xe1, 0x46, 0xce, 0xeb, 0x79, 0xac,
    0x1c, 0xb4, 0x85, 0xed, 0x5f, 0x5b, 0x37, 0x91, 0x3a, 0x8c, 0xf5, 0x85, 0x7e, 0xff, 0x00, 0xa9,
];

#[derive(Debug)]
pub struct DoorError {
    pub status: u16,
    pub name: String,
}

impl DoorError {
    pub fn config(name: &str) -> Self {
        Self {
            status: 500,
            name: name.into(),
        }
    }

    pub(crate) fn bad_request(name: &str) -> Self {
        Self {
            status: 400,
            name: name.into(),
        }
    }

    fn forbidden(name: &str) -> Self {
        Self {
            status: 403,
            name: name.into(),
        }
    }

    fn rpc(name: &str) -> Self {
        Self {
            status: 502,
            name: name.into(),
        }
    }

    fn into_chain(self) -> ChainError {
        ChainError(self.name)
    }
}

pub trait DoorRpc: Send + Sync {
    fn account(&self, key: Pubkey) -> ChainFuture<'_, Result<Option<Account>, DoorError>>;
    fn latest_blockhash(&self) -> ChainFuture<'_, Result<Hash, DoorError>>;
    fn simulate(&self, transaction: Transaction) -> ChainFuture<'_, Result<(), DoorError>>;
    fn send(&self, transaction: Transaction) -> ChainFuture<'_, Result<Signature, DoorError>>;
}

impl DoorRpc for RpcClient {
    fn account(&self, key: Pubkey) -> ChainFuture<'_, Result<Option<Account>, DoorError>> {
        Box::pin(async move {
            self.get_account_with_commitment(&key, self.commitment())
                .await
                .map_err(|_| DoorError::rpc("RpcUnavailable"))
                .map(|response| response.value)
        })
    }

    fn latest_blockhash(&self) -> ChainFuture<'_, Result<Hash, DoorError>> {
        Box::pin(async {
            self.get_latest_blockhash()
                .await
                .map_err(|_| DoorError::rpc("RpcUnavailable"))
        })
    }

    fn simulate(&self, transaction: Transaction) -> ChainFuture<'_, Result<(), DoorError>> {
        Box::pin(async move {
            let config = RpcSimulateTransactionConfig {
                sig_verify: false,
                replace_recent_blockhash: true,
                ..RpcSimulateTransactionConfig::default()
            };
            let result = self
                .simulate_transaction_with_config(&transaction, config)
                .await
                .map_err(|error| program_failure(error.to_string()))?;
            if let Some(error) = result.value.err {
                return Err(program_failure(error.to_string()));
            }
            Ok(())
        })
    }

    fn send(&self, transaction: Transaction) -> ChainFuture<'_, Result<Signature, DoorError>> {
        Box::pin(async move {
            self.send_and_confirm_transaction(&transaction)
                .await
                .map_err(|error| program_failure(error.to_string()))
        })
    }
}

pub struct SolanaDoor {
    rpc: Arc<dyn DoorRpc>,
    backend: Arc<Keypair>,
    program_id: Pubkey,
    pool: Pubkey,
}

impl SolanaDoor {
    pub fn new(rpc: RpcClient, program_id: Pubkey, pool: Pubkey, backend: Arc<Keypair>) -> Self {
        Self {
            rpc: Arc::new(rpc),
            backend,
            program_id,
            pool,
        }
    }

    #[cfg(test)]
    fn with_rpc(
        rpc: Arc<dyn DoorRpc>,
        program_id: Pubkey,
        pool: Pubkey,
        backend: Arc<Keypair>,
    ) -> Self {
        Self {
            rpc,
            backend,
            program_id,
            pool,
        }
    }

    pub fn chain_door(self: Arc<Self>) -> ChainDoor {
        ChainDoor {
            reader: self.clone(),
            signer: self,
        }
    }

    pub async fn read_prepaid(&self, renter: &str) -> Result<Option<PrepaidRecord>, DoorError> {
        let renter_key = parse_wallet(renter)?;
        let pda = prepaid_pda(&self.program_id, &renter_key);
        let Some(account) = self.rpc.account(pda).await? else {
            return Ok(None);
        };
        let amount_micros = decode_prepaid(&self.program_id, &account)?;
        let amount_micros =
            i64::try_from(amount_micros).map_err(|_| DoorError::rpc("AmountOverflow"))?;
        Ok(Some(PrepaidRecord {
            renter: renter.to_string(),
            amount_micros,
        }))
    }

    pub async fn sign_prepay(&self, intent: &PrepayIntent) -> Result<SignedTransaction, DoorError> {
        // A-043 D50
        let (renter, amount) = parse_prepay(intent)?;
        let state = self.pool_state().await?;
        let source =
            anchor_spl::associated_token::get_associated_token_address(&renter, &state.mint);
        let instruction = prepay_instruction(
            &self.program_id,
            &self.pool,
            &self.backend.pubkey(),
            &renter,
            &source,
            &state.vault,
            amount,
        );
        let blockhash = self.rpc.latest_blockhash().await?;
        let mut transaction =
            Transaction::new_unsigned(Message::new(&[instruction], Some(&renter)));
        transaction.partial_sign(&[&*self.backend], blockhash);
        self.rpc.simulate(transaction.clone()).await?;
        let backend_signature = signature_for(&transaction, &self.backend.pubkey())?;
        let wire =
            bincode::serialize(&transaction).map_err(|_| DoorError::rpc("TransactionEncoding"))?;
        Ok(SignedTransaction {
            transaction: base64::engine::general_purpose::STANDARD.encode(wire),
            signature: base64::engine::general_purpose::STANDARD.encode(backend_signature),
        })
    }

    pub async fn send_refund(&self, intent: &RefundIntent) -> Result<String, DoorError> {
        if intent.destination != intent.renter {
            return Err(DoorError::forbidden("WrongDestinationOwner"));
        }
        let (renter, amount) = parse_prepay(&PrepayIntent {
            renter: intent.renter.clone(),
            renter_key: intent.destination.clone(),
            amount_micros: intent.amount_micros,
        })?;
        let state = self.pool_state().await?;
        let destination =
            anchor_spl::associated_token::get_associated_token_address(&renter, &state.mint);
        let instruction = refund_instruction(
            &self.program_id,
            &self.pool,
            &self.backend.pubkey(),
            &renter,
            &destination,
            &state.vault,
            amount,
        );
        let blockhash = self.rpc.latest_blockhash().await?;
        let payer = self.backend.pubkey();
        let mut transaction = Transaction::new_unsigned(Message::new(&[instruction], Some(&payer)));
        transaction.partial_sign(&[&*self.backend], blockhash);
        self.rpc.simulate(transaction.clone()).await?;
        let signature = self.rpc.send(transaction).await?;
        Ok(signature.to_string())
    }

    async fn pool_state(&self) -> Result<PoolState, DoorError> {
        let account = self
            .rpc
            .account(self.pool)
            .await?
            .ok_or_else(|| DoorError::rpc("PoolNotFound"))?;
        if account.owner != self.program_id
            || account.data.len() < 170
            || account.data[..8] != account_discriminator("Pool")
            || Pubkey::find_program_address(&[SEED_POOL], &self.program_id).0 != self.pool
        {
            return Err(DoorError::rpc("InvalidPoolAccount"));
        }
        let backend = Pubkey::new_from_array(account.data[40..72].try_into().expect("backend key"));
        if backend != self.backend.pubkey() {
            return Err(DoorError::rpc("WrongBackendAuthority"));
        }
        let vault = Pubkey::new_from_array(account.data[136..168].try_into().expect("vault key"));
        if Pubkey::find_program_address(&[SEED_POOL, SEED_VAULT], &self.program_id).0 != vault {
            return Err(DoorError::rpc("InvalidPoolAccount"));
        }
        Ok(PoolState {
            mint: Pubkey::new_from_array(account.data[72..104].try_into().expect("mint key")),
            vault,
        })
    }
}

impl ChainReader for SolanaDoor {
    fn prepaid_record(
        &self,
        renter: &str,
    ) -> ChainFuture<'_, Result<Option<PrepaidRecord>, ChainError>> {
        let renter = renter.to_string();
        Box::pin(async move {
            self.read_prepaid(&renter)
                .await
                .map_err(DoorError::into_chain)
        })
    }
}

impl ChainSigner for SolanaDoor {
    fn sign_prepay(
        &self,
        intent: &PrepayIntent,
    ) -> ChainFuture<'_, Result<SignedTransaction, ChainError>> {
        let intent = intent.clone();
        Box::pin(async move {
            self.sign_prepay(&intent)
                .await
                .map_err(DoorError::into_chain)
        })
    }

    fn send_refund(&self, intent: &RefundIntent) -> ChainFuture<'_, Result<String, ChainError>> {
        let intent = intent.clone();
        Box::pin(async move {
            self.send_refund(&intent)
                .await
                .map_err(DoorError::into_chain)
        })
    }

    fn verify_wallet_signature(&self, wallet: &str, message: &str, signature: &str) -> bool {
        verify_wallet_signature(wallet, message, signature)
    }
}

struct PoolState {
    mint: Pubkey,
    vault: Pubkey,
}

pub fn prepaid_pda(program_id: &Pubkey, renter: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[SEED_PREPAID, renter.as_ref()], program_id).0
}

pub fn decode_prepaid(program_id: &Pubkey, account: &Account) -> Result<u64, DoorError> {
    if account.owner != *program_id
        || account.data.len() != PREPAID_ACCOUNT_LEN
        || account.data[..8] != account_discriminator("RenterPrepaid")
    {
        return Err(DoorError::rpc("InvalidPrepaidAccount"));
    }
    Ok(u64::from_le_bytes(
        account.data[8..16].try_into().expect("prepaid amount"),
    ))
}

pub fn prepay_instruction(
    program_id: &Pubkey,
    pool: &Pubkey,
    backend: &Pubkey,
    renter: &Pubkey,
    source: &Pubkey,
    vault: &Pubkey,
    amount: u64,
) -> Instruction {
    let mut data = instruction_discriminator("prepay_renter").to_vec();
    data.extend_from_slice(renter.as_ref());
    data.extend_from_slice(&amount.to_le_bytes());
    Instruction {
        program_id: *program_id,
        accounts: vec![
            AccountMeta::new_readonly(*pool, false),
            AccountMeta::new(*backend, true),
            AccountMeta::new_readonly(*renter, true),
            AccountMeta::new(*source, false),
            AccountMeta::new(*vault, false),
            AccountMeta::new(prepaid_pda(program_id, renter), false),
            AccountMeta::new_readonly(Pubkey::new_from_array(TOKEN_V3_BYTES), false),
            AccountMeta::new_readonly(solana_sdk::system_program::ID, false),
        ],
        data,
    }
}

pub fn refund_instruction(
    program_id: &Pubkey,
    pool: &Pubkey,
    backend: &Pubkey,
    renter: &Pubkey,
    destination: &Pubkey,
    vault: &Pubkey,
    amount: u64,
) -> Instruction {
    let mut data = instruction_discriminator("refund_renter").to_vec();
    data.extend_from_slice(renter.as_ref());
    data.extend_from_slice(&amount.to_le_bytes());
    Instruction {
        program_id: *program_id,
        accounts: vec![
            AccountMeta::new_readonly(*pool, false),
            AccountMeta::new_readonly(*backend, true),
            AccountMeta::new(*destination, false),
            AccountMeta::new(*vault, false),
            AccountMeta::new(prepaid_pda(program_id, renter), false),
            AccountMeta::new_readonly(Pubkey::new_from_array(TOKEN_V3_BYTES), false),
        ],
        data,
    }
}

pub fn verify_wallet_signature(wallet: &str, message: &str, signature: &str) -> bool {
    let Ok(wallet) = Pubkey::from_str(wallet) else {
        return false;
    };
    let signature = Signature::from_str(signature).ok().or_else(|| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(signature)
            .ok()?;
        Signature::try_from(bytes.as_slice()).ok()
    });
    signature.is_some_and(|signature| signature.verify(wallet.as_ref(), message.as_bytes()))
}

fn parse_prepay(intent: &PrepayIntent) -> Result<(Pubkey, u64), DoorError> {
    if intent.renter != intent.renter_key {
        return Err(DoorError::forbidden("WrongSourceOwner"));
    }
    if intent.amount_micros <= 0 {
        return Err(DoorError::bad_request("ZeroAmount"));
    }
    let wallet = parse_wallet(&intent.renter)?;
    Ok((wallet, intent.amount_micros as u64))
}

fn parse_wallet(value: &str) -> Result<Pubkey, DoorError> {
    Pubkey::from_str(value).map_err(|_| DoorError::bad_request("InvalidPublicKey"))
}

fn signature_for(transaction: &Transaction, backend: &Pubkey) -> Result<Signature, DoorError> {
    let index = transaction
        .message
        .account_keys
        .iter()
        .position(|key| key == backend)
        .ok_or_else(|| DoorError::rpc("BackendSignatureMissing"))?;
    let signature = transaction
        .signatures
        .get(index)
        .copied()
        .ok_or_else(|| DoorError::rpc("BackendSignatureMissing"))?;
    if signature == Signature::default() {
        return Err(DoorError::rpc("BackendSignatureMissing"));
    }
    Ok(signature)
}

fn instruction_discriminator(name: &str) -> [u8; 8] {
    let mut output = [0u8; 8];
    output.copy_from_slice(&Sha256::digest(format!("global:{name}").as_bytes())[..8]);
    output
}

fn account_discriminator(name: &str) -> [u8; 8] {
    let mut output = [0u8; 8];
    output.copy_from_slice(&Sha256::digest(format!("account:{name}").as_bytes())[..8]);
    output
}

fn program_failure(text: String) -> DoorError {
    for name in [
        "ZeroAmount",
        "WrongSourceOwner",
        "WrongSourceMint",
        "PrepaidInsufficient",
        "WrongDestinationOwner",
        "WrongDestinationMint",
        "ReservedByRoot",
        "Paused",
        "Overflow",
    ] {
        if text.contains(name) {
            return DoorError::bad_request(name);
        }
    }
    DoorError::rpc("ChainTransactionFailed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockRpc {
        account_key: Pubkey,
        account: Option<Account>,
        simulations: Mutex<usize>,
        sends: Mutex<usize>,
    }

    impl DoorRpc for MockRpc {
        fn account(&self, _key: Pubkey) -> ChainFuture<'_, Result<Option<Account>, DoorError>> {
            let account = (_key == self.account_key)
                .then(|| self.account.clone())
                .flatten();
            Box::pin(async move { Ok(account) })
        }

        fn latest_blockhash(&self) -> ChainFuture<'_, Result<Hash, DoorError>> {
            Box::pin(async { Ok(Hash::new_unique()) })
        }

        fn simulate(&self, _transaction: Transaction) -> ChainFuture<'_, Result<(), DoorError>> {
            *self.simulations.lock().unwrap() += 1;
            Box::pin(async { Ok(()) })
        }

        fn send(&self, transaction: Transaction) -> ChainFuture<'_, Result<Signature, DoorError>> {
            *self.sends.lock().unwrap() += 1;
            let signature = transaction.signatures[0];
            Box::pin(async move { Ok(signature) })
        }
    }

    fn door() -> (Arc<SolanaDoor>, Arc<Keypair>, Arc<MockRpc>) {
        let backend = Arc::new(Keypair::new());
        let program_id = Pubkey::new_unique();
        let pool = Pubkey::find_program_address(&[SEED_POOL], &program_id).0;
        let vault = Pubkey::find_program_address(&[SEED_POOL, SEED_VAULT], &program_id).0;
        let mut data = account_discriminator("Pool").to_vec();
        data.resize(170, 0);
        data[40..72].copy_from_slice(backend.pubkey().as_ref());
        data[72..104].copy_from_slice(Pubkey::new_unique().as_ref());
        data[136..168].copy_from_slice(vault.as_ref());
        let rpc = Arc::new(MockRpc {
            account_key: pool,
            account: Some(Account {
                lamports: 1,
                data,
                owner: program_id,
                executable: false,
                rent_epoch: 0,
            }),
            ..MockRpc::default()
        });
        (
            Arc::new(SolanaDoor::with_rpc(
                rpc.clone(),
                program_id,
                pool,
                backend.clone(),
            )),
            backend,
            rpc,
        )
    }

    #[test]
    fn discriminators_match_the_program_idl() {
        assert_eq!(
            instruction_discriminator("prepay_renter"),
            [174, 206, 69, 23, 164, 163, 112, 162]
        );
        assert_eq!(
            instruction_discriminator("refund_renter"),
            [44, 79, 36, 228, 135, 21, 119, 18]
        );
    }

    #[test]
    fn instruction_encoding_and_pda_match_the_program_shape() {
        let program = Pubkey::new_unique();
        let pool = Pubkey::new_unique();
        let backend = Pubkey::new_unique();
        let renter = Pubkey::new_unique();
        let source = Pubkey::new_unique();
        let vault = Pubkey::new_unique();
        let ix = prepay_instruction(&program, &pool, &backend, &renter, &source, &vault, 42);
        assert_eq!(ix.data.len(), 48);
        assert_eq!(&ix.data[8..40], renter.as_ref());
        assert_eq!(&ix.data[40..48], &42_u64.to_le_bytes());
        assert_eq!(ix.accounts.len(), 8);
        assert!(ix.accounts[1].is_signer && ix.accounts[1].is_writable);
        assert!(ix.accounts[2].is_signer && !ix.accounts[2].is_writable);
        assert_eq!(ix.accounts[5].pubkey, prepaid_pda(&program, &renter));
        assert_eq!(
            prepaid_pda(&program, &renter),
            Pubkey::find_program_address(&[SEED_PREPAID, renter.as_ref()], &program).0
        );
        let refund = refund_instruction(&program, &pool, &backend, &renter, &source, &vault, 42);
        assert_eq!(refund.accounts.len(), 6);
        assert_eq!(refund.data.len(), 48);
        assert_eq!(&refund.data[8..40], renter.as_ref());
        assert_eq!(&refund.data[40..48], &42_u64.to_le_bytes());
    }

    #[test]
    fn prepaid_decode_rejects_wrong_owner_discriminator_and_length() {
        let program = Pubkey::new_unique();
        let mut account = Account {
            lamports: 1,
            data: account_discriminator("RenterPrepaid").to_vec(),
            owner: program,
            executable: false,
            rent_epoch: 0,
        };
        account.data.extend_from_slice(&77_u64.to_le_bytes());
        account.data.push(9);
        assert_eq!(decode_prepaid(&program, &account).unwrap(), 77);
        account.owner = Pubkey::new_unique();
        assert!(decode_prepaid(&program, &account).is_err());
        account.owner = program;
        account.data[0] ^= 1;
        assert!(decode_prepaid(&program, &account).is_err());
        account.data.truncate(16);
        assert!(decode_prepaid(&program, &account).is_err());
    }

    #[test]
    fn signature_verifier_accepts_both_codecs_and_rejects_bad_proofs() {
        let wallet = Keypair::new();
        let message = "Tributary wallet binding\nuser: test";
        let signature = wallet.sign_message(message.as_bytes());
        assert!(verify_wallet_signature(
            &wallet.pubkey().to_string(),
            message,
            &signature.to_string()
        ));
        let base64 = base64::engine::general_purpose::STANDARD.encode(signature);
        assert!(verify_wallet_signature(
            &wallet.pubkey().to_string(),
            message,
            &base64
        ));
        assert!(!verify_wallet_signature(
            &wallet.pubkey().to_string(),
            message,
            &Keypair::new().sign_message(message.as_bytes()).to_string()
        ));
        assert!(!verify_wallet_signature("not a wallet", message, &base64));
        assert!(!verify_wallet_signature(
            &wallet.pubkey().to_string(),
            message,
            "bad"
        ));
    }

    #[tokio::test]
    async fn identity_and_destination_refusals_happen_before_rpc() {
        let (door, _, rpc) = door();
        let wallet = Pubkey::new_unique().to_string();
        let other = Pubkey::new_unique().to_string();
        let error = door
            .sign_prepay(&PrepayIntent {
                renter: wallet.clone(),
                renter_key: other.clone(),
                amount_micros: 1,
            })
            .await
            .unwrap_err();
        assert_eq!(error.status, 403);
        let error = door
            .send_refund(&RefundIntent {
                renter: wallet.clone(),
                destination: other,
                amount_micros: 1,
            })
            .await
            .unwrap_err();
        assert_eq!(error.status, 403);
        assert_eq!(*rpc.simulations.lock().unwrap(), 0);
        assert_eq!(*rpc.sends.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn partial_wire_leaves_renter_unsigned_and_backend_signed() {
        let (door, backend, rpc) = door();
        let renter = Keypair::new();
        let signed = door
            .sign_prepay(&PrepayIntent {
                renter: renter.pubkey().to_string(),
                renter_key: renter.pubkey().to_string(),
                amount_micros: 42,
            })
            .await
            .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(signed.transaction)
            .unwrap();
        let transaction: Transaction = bincode::deserialize(&bytes).unwrap();
        assert_eq!(transaction.message.account_keys[0], renter.pubkey());
        let backend_index = transaction
            .message
            .account_keys
            .iter()
            .position(|key| key == &backend.pubkey())
            .unwrap();
        assert_ne!(transaction.signatures[backend_index], Signature::default());
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(transaction.signatures[backend_index]),
            signed.signature
        );
        assert!(transaction.signatures[..backend_index]
            .iter()
            .any(|signature| *signature == Signature::default()));
        assert_eq!(*rpc.simulations.lock().unwrap(), 1);
        assert_eq!(*rpc.sends.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn reader_distinguishes_missing_record_from_zero() {
        let (door, _, _) = door();
        assert!(door
            .read_prepaid(&Pubkey::new_unique().to_string())
            .await
            .unwrap()
            .is_none());
    }
}
