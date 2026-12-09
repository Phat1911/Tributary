//! M15 read-only price status for the existing agent/pool dashboard views.
//! No key material or operation secrets cross this public, price-only API.

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use tributary_price::{PriceStamp, SpendGuardError, SpendGuardMode, within_band};

use crate::ControlState;
use crate::error::{ApiResult, ControlError};

/// GET /api/price-status response. Every price is an integer ppm; timestamp
/// is RFC 3339. In override with no observation, zero means "not observed".
#[derive(Serialize)] // serde: this typed view → the dashboard's JSON contract.
pub struct PriceStatusResponse {
    pub usdc_ppm: u32,
    pub sol_ppm: u64,
    pub fetched_at: String,
    pub source: String,
    pub mode: SpendGuardMode,
    pub within_band: bool,
}

/// Serves the shared cache/source without hiding a drift refusal. A drifted
/// observation is still useful status data, so it returns 200 with false;
/// enforce + no fresh observation is the typed PriceUnavailable 503.
pub async fn price_status(
    State(state): State<ControlState>,
) -> ApiResult<Json<PriceStatusResponse>> {
    let guard = state.spend_guard;
    let mode = guard.mode();
    match guard.check().await {
        Ok(decision) => Ok(Json(response(decision.stamp, mode))),
        Err(SpendGuardError::PegDrift {
            usdc_ppm,
            fetched_at,
        }) => {
            let cached = guard.last_cached().ok_or(ControlError::PriceUnavailable)?;
            Ok(Json(PriceStatusResponse {
                usdc_ppm,
                sol_ppm: cached.sol_ppm,
                fetched_at: fetched_at.to_rfc3339(),
                source: guard.source_name().to_string(),
                mode,
                within_band: false,
            }))
        }
        Err(SpendGuardError::PriceUnavailable) => Err(ControlError::PriceUnavailable),
    }
}

/// Converts a successful/override decision to the common status wire shape.
fn response(stamp: PriceStamp, mode: SpendGuardMode) -> PriceStatusResponse {
    PriceStatusResponse {
        usdc_ppm: stamp.usdc_ppm,
        sol_ppm: stamp.sol_ppm,
        fetched_at: stamp.fetched_at.to_rfc3339(),
        source: stamp.source,
        mode,
        within_band: stamp.usdc_ppm != 0 && within_band(stamp.usdc_ppm),
    }
}
