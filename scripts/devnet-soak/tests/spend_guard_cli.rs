//! M15 public-CLI journey: a drift refusal happens before key loading, RPC,
//! instruction construction, or an operation-record write.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Minimal scratch directory with deterministic cleanup; no new test crate.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("tributary-sg1-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("scratch directory");
        Self(path)
    }

    fn record(&self) -> PathBuf {
        self.0.join("record.json")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs one guarded m11_sync subcommand entirely offline under mock drift.
fn refused(command: &str, args: &[&str], record: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_m11_sync"))
        .arg(command)
        .args(args)
        .env("SPEND_GUARD_SOURCE", "mock")
        .env("SPEND_GUARD_MODE", "enforce")
        .env("SPEND_GUARD_MOCK_USDC_PPM", "994999")
        .env("SPEND_GUARD_MOCK_SOL_PPM", "150250000")
        .env("SPEND_GUARD_RECORD_PATH", record)
        // If guard ordering regresses, missing keys make the test fail loudly
        // before any RPC configuration can be used.
        .env("M11_KEYS_DIR", record.with_extension("missing-keys"))
        .env_remove("COINGECKO_API_KEY")
        .output()
        .expect("run m11_sync")
}

#[test]
fn prepay_cli_refuses_drift_before_sending_or_writing_a_record() {
    let scratch = Scratch::new("prepay");
    let output = refused("prepay", &["100000"], &scratch.record());
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(stderr.contains("PegDrift"), "{stderr}");
    assert!(stderr.contains("usdc_ppm=994999"), "{stderr}");
    assert!(!scratch.record().exists(), "a refusal wrote a record");
}

#[test]
fn post_root_cli_refuses_drift_before_sending_or_writing_a_record() {
    let scratch = Scratch::new("post-root");
    let output = refused("post_root", &["42", "100000"], &scratch.record());
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(stderr.contains("PegDrift"), "{stderr}");
    assert!(!scratch.record().exists(), "a refusal wrote a record");
}
