//! M15 public API journey for the dashboard's price line and pause banner.

mod harness;

use axum::http::StatusCode;
use harness::{get_json, send, test_dbs};
use tributary_price::{MockPriceSource, Prices, SpendGuard, SpendGuardMode, Utc};

/// A control router with deterministic prices; production construction is
/// unchanged and no network or chain client is involved in this test.
fn app_with(
    db: tributary_common::db::Db,
    source: MockPriceSource,
    mode: SpendGuardMode,
) -> axum::Router {
    let mut state = tributary_control::ControlState::new(
        db,
        reqwest::Client::new(),
        tributary_crypto::MasterKey::generate(),
        vec!["m-test".into()],
    );
    state.spend_guard = SpendGuard::mock(source, mode);
    tributary_control::router(state)
}

/// The requested unversioned path and the dashboard's versioned alias expose
/// exact integer status; drift is visible, unavailable is typed, and override
/// provenance can never be mistaken for a real observation.
#[tokio::test]
async fn price_status_public_api_covers_normal_drift_unavailable_and_override() {
    for database in test_dbs().await {
        let good = Prices {
            usdc_ppm: 999_900,
            sol_ppm: 150_250_000,
            fetched_at: Utc::now(),
        };
        let app = app_with(
            database.pool.clone(),
            MockPriceSource::new(good),
            SpendGuardMode::Enforce,
        );
        for path in ["/api/price-status", "/api/v1/price-status"] {
            let (status, body) = send(&app, get_json(path, None)).await;
            assert_eq!(status, StatusCode::OK, "{} {path}: {body}", database.name);
            assert_eq!(body["usdc_ppm"], 999_900);
            assert_eq!(body["sol_ppm"], 150_250_000);
            assert_eq!(body["source"], "mock");
            assert_eq!(body["mode"], "enforce");
            assert_eq!(body["within_band"], true);
            assert!(body["fetched_at"].is_string());
        }

        let drift = app_with(
            database.pool.clone(),
            MockPriceSource::new(Prices {
                usdc_ppm: 994_999,
                ..good
            }),
            SpendGuardMode::Enforce,
        );
        let (status, body) = send(&drift, get_json("/api/price-status", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["within_band"], false, "banner condition must be true");
        assert_eq!(body["usdc_ppm"], 994_999);

        let unavailable = app_with(
            database.pool.clone(),
            MockPriceSource::unavailable(),
            SpendGuardMode::Enforce,
        );
        let (status, body) = send(&unavailable, get_json("/api/price-status", None)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"]["code"], "price_unavailable");

        let override_app = app_with(
            database.pool.clone(),
            MockPriceSource::unavailable(),
            SpendGuardMode::Override,
        );
        let (status, body) = send(&override_app, get_json("/api/price-status", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["source"], "override");
        assert_eq!(body["mode"], "override");
        assert_eq!(body["usdc_ppm"], 0);
        assert_eq!(body["within_band"], false);
    }
}
