use std::sync::Arc;

use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::Keypair;

use crate::door::{DoorError, SolanaDoor};

pub struct ServiceConfig {
    pub door: Arc<SolanaDoor>,
    pub token: String,
    pub port: u16,
    pub cluster: &'static str,
}

pub fn from_env() -> Result<ServiceConfig, DoorError> {
    let rpc_url = required("RPC_URL")?;
    let cluster = cluster_allowed(
        &rpc_url,
        std::env::var("ALLOW_MAINNET").as_deref() == Ok("1"),
    )?;
    let program_id = parse_pubkey(&required("PROGRAM_ID")?)?;
    let pool = parse_pubkey(&required("POOL")?)?;
    let backend = Arc::new(load_keypair(&required("BACKEND_KEYPAIR_PATH")?)?);
    let token = required("DOOR_TOKEN")?;
    let port = std::env::var("DOOR_PORT")
        .unwrap_or_else(|_| "8081".into())
        .parse::<u16>()
        .map_err(|_| DoorError::config("InvalidPort"))?;
    let rpc = RpcClient::new_with_timeout_and_commitment(
        rpc_url,
        std::time::Duration::from_secs(5),
        solana_sdk::commitment_config::CommitmentConfig::confirmed(),
    );
    Ok(ServiceConfig {
        door: Arc::new(SolanaDoor::new(rpc, program_id, pool, backend)),
        token,
        port,
        cluster,
    })
}

pub fn cluster_allowed(rpc_url: &str, allow_mainnet: bool) -> Result<&'static str, DoorError> {
    if !(rpc_url.starts_with("http://") || rpc_url.starts_with("https://")) || rpc_url.contains('@')
    {
        return Err(DoorError::config("InvalidRpcUrl"));
    }
    if rpc_url.to_ascii_lowercase().contains("devnet") {
        return Ok("devnet");
    }
    if allow_mainnet {
        Ok("mainnet")
    } else {
        Err(DoorError::config("MainnetRefused"))
    }
}

fn required(name: &str) -> Result<String, DoorError> {
    let value = std::env::var(name).map_err(|_| DoorError::config("MissingEnvironment"))?;
    if value.is_empty() {
        return Err(DoorError::config("EmptyEnvironment"));
    }
    Ok(value)
}

fn parse_pubkey(value: &str) -> Result<Pubkey, DoorError> {
    value
        .parse()
        .map_err(|_| DoorError::config("InvalidPublicKey"))
}

fn load_keypair(path: &str) -> Result<Keypair, DoorError> {
    let raw = std::fs::read_to_string(path).map_err(|_| DoorError::config("KeypairUnreadable"))?;
    let bytes: Vec<u8> =
        serde_json::from_str(&raw).map_err(|_| DoorError::config("KeypairInvalid"))?;
    if bytes.len() != 64 {
        return Err(DoorError::config("KeypairInvalid"));
    }
    let mut array = [0u8; 64];
    array.copy_from_slice(&bytes);
    Keypair::from_bytes(&array).map_err(|_| DoorError::config("KeypairInvalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mainnet_requires_an_explicit_override() {
        assert!(cluster_allowed("https://api.mainnet-beta.solana.com", false).is_err());
        assert_eq!(
            cluster_allowed("https://api.mainnet-beta.solana.com", true).unwrap(),
            "mainnet"
        );
        assert_eq!(
            cluster_allowed("https://api.devnet.solana.com", false).unwrap(),
            "devnet"
        );
    }
}
