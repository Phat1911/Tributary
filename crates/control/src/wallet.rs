use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use tributary_common::db::Db;

use crate::ControlState;
use crate::auth::AuthedUser;
use crate::chain::{ChainDoor, ChainError, ChainSigner, PrepayIntent, RefundIntent};
use crate::error::{ApiResult, ControlError};

const CHALLENGE_TTL_MS: i64 = 5 * 60 * 1000;
#[derive(Debug, thiserror::Error)]
pub enum WalletError {
    #[error("this gateway has no chain door")]
    NoChainDoor,
    #[error("{0}")]
    Chain(ChainError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

impl From<ChainError> for WalletError {
    fn from(error: ChainError) -> Self {
        Self::Chain(error)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Balance {
    pub wallet: Option<String>,
    pub on_chain_micros: i64,
    pub spent_micros: i64,
    pub spendable_micros: i64,
}

#[derive(Clone, Default)]
pub struct WalletService {
    chain: Option<ChainDoor>,
}

impl WalletService {
    pub fn new(chain: ChainDoor) -> Self {
        Self { chain: Some(chain) }
    }

    pub fn has_chain(&self) -> bool {
        self.chain.is_some()
    }

    pub fn signer(&self) -> Result<&Arc<dyn ChainSigner>, WalletError> {
        self.chain
            .as_ref()
            .map(|chain| &chain.signer)
            .ok_or(WalletError::NoChainDoor)
    }

    pub async fn balance(&self, db: &Db, user_id: &str) -> Result<Balance, WalletError> {
        self.balance_inner(db, user_id).await
    }

    pub async fn balance_fresh(&self, db: &Db, user_id: &str) -> Result<Balance, WalletError> {
        self.balance_inner(db, user_id).await
    }

    async fn balance_inner(&self, db: &Db, user_id: &str) -> Result<Balance, WalletError> {
        let wallet = bound_wallet(db, user_id).await?;
        let Some(wallet) = wallet else {
            return Ok(Balance {
                wallet: None,
                on_chain_micros: 0,
                spent_micros: 0,
                spendable_micros: 0,
            });
        };
        let chain = self.chain.as_ref().ok_or(WalletError::NoChainDoor)?;
        let on_chain_micros = chain
            .reader
            .prepaid_record(&wallet)
            .await?
            .map(|record| record.amount_micros)
            .unwrap_or(0);
        let sql = db.sql("SELECT CAST(COALESCE(SUM(cost_micros), 0) AS BIGINT) AS spent FROM usage_events WHERE renter_wallet = ?");
        let spent_micros = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&wallet)
            .fetch_one(db.pool())
            .await?
            .get("spent");
        Ok(Balance {
            wallet: Some(wallet),
            on_chain_micros,
            spent_micros,
            spendable_micros: on_chain_micros.saturating_sub(spent_micros),
        })
    }
}

pub async fn challenge(
    State(state): State<ControlState>,
    user: AuthedUser,
) -> ApiResult<Json<Value>> {
    state.wallet.signer().map_err(chain_unavailable)?;
    let now = tributary_common::db::now_ms();
    let expires_at = now.saturating_add(CHALLENGE_TTL_MS);
    let message = format!(
        "Tributary wallet binding\nuser_id: {}\nexpires_at: {}\nnonce: {}",
        user.user_id,
        expires_at,
        tributary_common::db::new_id()
    );
    let sql = state.db.sql(
        "INSERT INTO wallet_challenges (user_id, message, expires_at) VALUES (?, ?, ?) \
         ON CONFLICT (user_id) DO UPDATE SET message = excluded.message, expires_at = excluded.expires_at",
    );
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&user.user_id)
        .bind(&message)
        .bind(expires_at)
        .execute(state.db.pool())
        .await
        .map_err(|error| ControlError::Internal(error.into()))?;
    Ok(Json(json!({"message": message})))
}

#[derive(Deserialize)]
pub struct BindRequest {
    wallet: String,
    signature: String,
}

pub async fn bind(
    State(state): State<ControlState>,
    user: AuthedUser,
    Json(request): Json<BindRequest>,
) -> ApiResult<Json<Value>> {
    let sql = state
        .db
        .sql("SELECT message, expires_at FROM wallet_challenges WHERE user_id = ?");
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&user.user_id)
        .fetch_optional(state.db.pool())
        .await
        .map_err(|error| ControlError::Internal(error.into()))?;
    let now = tributary_common::db::now_ms();
    let Some(row) = row else {
        return Err(ControlError::BadRequest(
            "wallet challenge is missing or expired".into(),
        ));
    };
    let message: String = row.get("message");
    let expires_at: i64 = row.get("expires_at");
    if challenge_expired(expires_at, now) {
        return Err(ControlError::BadRequest(
            "wallet challenge is missing or expired".into(),
        ));
    }
    let valid = state
        .wallet
        .signer()
        .map_err(chain_unavailable)?
        .verify_wallet_signature(&request.wallet, &message, &request.signature);
    if !valid {
        return Err(ControlError::BadRequest(
            "wallet ownership proof is invalid".into(),
        ));
    }
    let mut tx = state
        .db
        .pool()
        .begin()
        .await
        .map_err(|error| ControlError::Internal(error.into()))?;
    let sql = state
        .db
        .sql("UPDATE users SET renter_wallet = ? WHERE id = ?");
    let result = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&request.wallet)
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await;
    if let Err(error) = result {
        if error.to_string().to_lowercase().contains("unique") {
            return Err(ControlError::Conflict(
                "wallet is already bound to a user".into(),
            ));
        }
        return Err(ControlError::Internal(error.into()));
    }
    let sql = state
        .db
        .sql("DELETE FROM wallet_challenges WHERE user_id = ?");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| ControlError::Internal(error.into()))?;
    tx.commit()
        .await
        .map_err(|error| ControlError::Internal(error.into()))?;
    Ok(Json(json!({"wallet": request.wallet})))
}

pub async fn balance(
    State(state): State<ControlState>,
    user: AuthedUser,
) -> ApiResult<Json<Balance>> {
    let balance = state
        .wallet
        .balance(&state.db, &user.user_id)
        .await
        .map_err(balance_error)?;
    Ok(Json(balance))
}

#[derive(Deserialize)]
pub struct TopupRequest {
    amount_micros: i64,
    paying_wallet: Option<String>,
}

pub async fn topup(
    State(state): State<ControlState>,
    user: AuthedUser,
    Json(request): Json<TopupRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if request.amount_micros <= 0 {
        return Err(ControlError::BadRequest(
            "amount_micros must be greater than zero".into(),
        ));
    }
    let Some(wallet) = bound_wallet(&state.db, &user.user_id)
        .await
        .map_err(|error| ControlError::Internal(error.into()))?
    else {
        return Err(ControlError::Forbidden);
    };
    if request
        .paying_wallet
        .as_deref()
        .is_some_and(|paying| paying != wallet)
    {
        return Err(ControlError::Forbidden);
    }
    // D50 A-043
    let intent = PrepayIntent {
        renter: wallet.clone(),
        renter_key: wallet,
        amount_micros: request.amount_micros,
    };
    let signed = state
        .wallet
        .signer()
        .map_err(chain_unavailable)?
        .sign_prepay(&intent)
        .await
        .map_err(|error| ControlError::Conflict(error.0))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"transaction": signed.transaction, "signature": signed.signature})),
    ))
}

#[derive(Deserialize)]
pub struct WithdrawRequest {
    destination: Option<String>,
}

pub async fn withdraw(
    State(state): State<ControlState>,
    user: AuthedUser,
    Json(request): Json<WithdrawRequest>,
) -> ApiResult<Json<Value>> {
    let Some(wallet) = bound_wallet(&state.db, &user.user_id)
        .await
        .map_err(|error| ControlError::Internal(error.into()))?
    else {
        return Err(ControlError::Forbidden);
    };
    if request
        .destination
        .as_deref()
        .is_some_and(|destination| destination != wallet)
    {
        return Err(ControlError::Forbidden);
    }
    let balance = state
        .wallet
        .balance_fresh(&state.db, &user.user_id)
        .await
        .map_err(balance_error)?;
    if balance.spendable_micros <= 0 {
        return Err(ControlError::BadRequest(
            "no spendable balance to withdraw".into(),
        ));
    }
    // D50
    let intent = RefundIntent {
        renter: wallet.clone(),
        destination: wallet,
        amount_micros: balance.spendable_micros,
    };
    let signature = state
        .wallet
        .signer()
        .map_err(chain_unavailable)?
        .send_refund(&intent)
        .await
        .map_err(|error| ControlError::Conflict(error.0))?;
    Ok(Json(
        json!({"signature": signature, "amount_micros": intent.amount_micros}),
    ))
}

async fn bound_wallet(db: &Db, user_id: &str) -> Result<Option<String>, sqlx::Error> {
    let sql = db.sql("SELECT renter_wallet FROM users WHERE id = ?");
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(user_id)
        .fetch_optional(db.pool())
        .await?
        .and_then(|row| row.get("renter_wallet")))
}

fn challenge_expired(expires_at: i64, now: i64) -> bool {
    expires_at <= now
}

fn chain_unavailable(error: WalletError) -> ControlError {
    match error {
        WalletError::NoChainDoor => {
            ControlError::ServiceUnavailable("this gateway has no chain door".into())
        }
        WalletError::Chain(error) => ControlError::ServiceUnavailable(error.0),
        WalletError::Db(error) => ControlError::Internal(error.into()),
    }
}

fn balance_error(error: WalletError) -> ControlError {
    chain_unavailable(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_expiry_is_checked_at_the_boundary() {
        assert!(!challenge_expired(10, 9));
        assert!(challenge_expired(10, 10));
        assert!(challenge_expired(10, 11));
    }
}
