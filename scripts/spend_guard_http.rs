//! M15 transport adapter shared by both standalone Solana 1.x ops crates.
//! The price logic lives in `crates/price`; this file only supplies the
//! reqwest 0.11 client already pinned in those standalone lockfiles.

use tributary_price::{HttpFuture, HttpGet, PriceError, SpendGuard};

/// Local transport type; no Debug implementation, so headers cannot be leaked
/// through accidental structural logging.
pub struct OpsHttp(reqwest::Client);

impl HttpGet for OpsHttp {
    /// Performs a bounded GET with an optional authentication header. Error
    /// strings carry reqwest's status/URL, never the header value or body.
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

/// Reads mock/enforce/override/CoinGecko env through the shared policy crate.
pub fn guard_from_env() -> Result<SpendGuard, PriceError> {
    SpendGuard::from_http(OpsHttp(reqwest::Client::new()))
}
