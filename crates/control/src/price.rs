//! M15 read-only price status for the existing agent/pool dashboard views.
//! No key material or operation secrets cross this public, price-only API.

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use tributary_price::{
    HttpFuture, HttpGet, PriceError, PriceStamp, SpendGuard, SpendGuardError, SpendGuardMode,
    within_band,
};

use crate::ControlState;
use crate::error::{ApiResult, ControlError};

/// Local newtype permits implementing the price crate's transport trait for
/// control's existing reqwest 0.12 client (Rust's orphan rule).
pub struct ControlPriceHttp(reqwest::Client);

impl HttpGet for ControlPriceHttp {
    /// Performs a ten-second GET with an optional header and no secret logging.
    fn get_text<'a>(&'a self, url: &'a str, header: Option<(&'a str, &'a str)>) -> HttpFuture<'a> {
        Box::pin(async move {
            let mut request = self.0.get(url).timeout(std::time::Duration::from_secs(10));
            if let Some((name, value)) = header {
                request = request.header(name, value);
            }
            request
                .send()
                .await
                .map_err(|err| PriceError::Http(err.to_string()))?
                .error_for_status()
                .map_err(|err| PriceError::Http(err.to_string()))?
                .text()
                .await
                .map_err(|err| PriceError::Http(err.to_string()))
        })
    }
}

/// Builds the production guard over control's existing HTTP client.
pub fn guard_from_http(http: &reqwest::Client) -> Result<SpendGuard, PriceError> {
    SpendGuard::from_http(ControlPriceHttp(http.clone()))
}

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
