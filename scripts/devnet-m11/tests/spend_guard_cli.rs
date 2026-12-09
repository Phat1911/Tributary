//! M15 public-CLI journey for the settlement pipeline. Drift is rejected
//! before required key/payout inputs, proving no RPC or chain send is reached.

use std::process::Command;

#[test]
fn settlement_cli_refuses_drift_before_rpc_or_an_operation_record() {
    let directory =
        std::env::temp_dir().join(format!("tributary-sg1-devnet-m11-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("scratch directory");
    let record = directory.join("record.json");
    let output = Command::new(env!("CARGO_BIN_EXE_devnet-m11"))
        .env("SPEND_GUARD_SOURCE", "mock")
        // Default mode is enforce: deliberately do not set SPEND_GUARD_MODE.
        .env_remove("SPEND_GUARD_MODE")
        .env("SPEND_GUARD_MOCK_USDC_PPM", "1005001")
        .env("SPEND_GUARD_MOCK_SOL_PPM", "150250000")
        .env("SPEND_GUARD_RECORD_PATH", &record)
        // No keypair/payout/RPC settings: reaching any of them fails this
        // journey with a different error instead of the required PegDrift.
        .env_remove("M11_BACKEND_KEYPAIR")
        .env_remove("M11_PAYOUTS")
        .env_remove("M11_RPC")
        .env_remove("COINGECKO_API_KEY")
        .output()
        .expect("run devnet-m11");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(stderr.contains("PegDrift"), "{stderr}");
    assert!(stderr.contains("usdc_ppm=1005001"), "{stderr}");
    assert!(!record.exists(), "a refusal wrote an operation record");
    std::fs::remove_dir_all(directory).expect("remove scratch directory");
}
