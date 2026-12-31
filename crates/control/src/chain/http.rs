use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{
    ChainDoor, ChainError, ChainFuture, ChainReader, ChainSigner, PrepaidRecord, PrepayIntent,
    RefundIntent, SignedTransaction,
};

#[derive(Clone)]
pub struct HttpChain {
    client: reqwest::Client,
    base_url: String,
    token: std::sync::Arc<Zeroizing<String>>,
}

impl HttpChain {
    pub fn new(base_url: &str, token: String) -> anyhow::Result<Self> {
        let parsed = reqwest::Url::parse(base_url)?;
        let loopback = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if parsed.scheme() != "http"
            || !loopback
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            anyhow::bail!("CHAIN_DOOR_URL must be a credential-free loopback http URL");
        }
        if token.is_empty() {
            anyhow::bail!("CHAIN_DOOR_TOKEN is empty");
        }
        Ok(Self {
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(5))
                .build()?,
            base_url: base_url.trim_end_matches('/').to_string(),
            token: std::sync::Arc::new(Zeroizing::new(token)),
        })
    }

    pub fn door(self: std::sync::Arc<Self>) -> ChainDoor {
        ChainDoor {
            reader: self.clone(),
            signer: self,
        }
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, ChainError> {
        let response = self
            .client
            .post(format!("{}{}", self.base_url, path))
            .bearer_auth(self.token.as_str())
            .json(&body)
            .send()
            .await
            .map_err(transport_error)?;
        decode(response).await
    }

    async fn verify(
        &self,
        wallet: &str,
        message: &str,
        signature: &str,
    ) -> Result<bool, ChainError> {
        let value = self
            .post(
                "/verify-signature",
                json!({"wallet": wallet, "message": message, "signature": signature}),
            )
            .await?;
        value
            .get("valid")
            .and_then(Value::as_bool)
            .ok_or_else(|| ChainError("InvalidChainDoorResponse".into()))
    }
}

pub fn from_env() -> anyhow::Result<Option<ChainDoor>> {
    let url = std::env::var("CHAIN_DOOR_URL").ok();
    let token = std::env::var("CHAIN_DOOR_TOKEN").ok();
    let Some(url) = url else {
        if token.is_some() {
            anyhow::bail!("CHAIN_DOOR_TOKEN requires CHAIN_DOOR_URL");
        }
        return Ok(None);
    };
    let token = token.ok_or_else(|| anyhow::anyhow!("CHAIN_DOOR_URL requires CHAIN_DOOR_TOKEN"))?;
    let chain = std::sync::Arc::new(HttpChain::new(&url, token)?);
    Ok(Some(chain.door()))
}

impl ChainReader for HttpChain {
    fn prepaid_record(
        &self,
        renter: &str,
    ) -> ChainFuture<'_, Result<Option<PrepaidRecord>, ChainError>> {
        let renter = renter.to_string();
        Box::pin(async move {
            let response = self
                .client
                .get(format!("{}/prepaid", self.base_url))
                .bearer_auth(self.token.as_str())
                .query(&[("renter", renter.as_str())])
                .send()
                .await
                .map_err(transport_error)?;
            let value = decode(response).await?;
            let Some(amount) = value.get("amount_micros") else {
                return Err(ChainError("InvalidChainDoorResponse".into()));
            };
            if amount.is_null() {
                return Ok(None);
            }
            let amount_micros = amount
                .as_i64()
                .filter(|amount| *amount >= 0)
                .ok_or_else(|| ChainError("InvalidChainDoorResponse".into()))?;
            Ok(Some(PrepaidRecord {
                renter,
                amount_micros,
            }))
        })
    }
}

impl ChainSigner for HttpChain {
    fn sign_prepay(
        &self,
        intent: &PrepayIntent,
    ) -> ChainFuture<'_, Result<SignedTransaction, ChainError>> {
        let intent = intent.clone();
        Box::pin(async move {
            let value = self
                .post(
                    "/sign-prepay",
                    json!({
                        "renter": intent.renter,
                        "renter_key": intent.renter_key,
                        "amount_micros": intent.amount_micros,
                    }),
                )
                .await?;
            let response: SignedPrepay = serde_json::from_value(value)
                .map_err(|_| ChainError("InvalidChainDoorResponse".into()))?;
            Ok(SignedTransaction {
                transaction: response.transaction,
                signature: response.backend_signature,
            })
        })
    }

    fn send_refund(&self, intent: &RefundIntent) -> ChainFuture<'_, Result<String, ChainError>> {
        let intent = intent.clone();
        Box::pin(async move {
            let value = self
                .post(
                    "/refund",
                    json!({
                        "renter": intent.renter,
                        "destination": intent.destination,
                        "amount_micros": intent.amount_micros,
                    }),
                )
                .await?;
            value
                .get("signature")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| ChainError("InvalidChainDoorResponse".into()))
        })
    }

    fn verify_wallet_signature(&self, wallet: &str, message: &str, signature: &str) -> bool {
        let this = self.clone();
        let wallet = wallet.to_string();
        let message = message.to_string();
        let signature = signature.to_string();
        std::thread::Builder::new()
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return false;
                };
                runtime
                    .block_on(this.verify(&wallet, &message, &signature))
                    .unwrap_or(false)
            })
            .is_ok_and(|worker| worker.join().unwrap_or(false))
    }
}

#[derive(Deserialize)]
struct SignedPrepay {
    transaction: String,
    backend_signature: String,
}

fn transport_error(error: reqwest::Error) -> ChainError {
    ChainError(if error.is_timeout() {
        "ChainDoorTimeout".into()
    } else {
        "ChainDoorUnavailable".into()
    })
}

async fn decode(response: reqwest::Response) -> Result<Value, ChainError> {
    let status = response.status();
    let bytes = response.bytes().await.map_err(transport_error)?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ChainError("InvalidChainDoorResponse".into()))?;
    if !status.is_success() {
        let name = value
            .get("error")
            .and_then(|error| error.as_str().or_else(|| error.get("code")?.as_str()))
            .unwrap_or("ChainDoorRefused");
        return Err(ChainError(name.to_string()));
    }
    Ok(value)
}
