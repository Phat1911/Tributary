//! Portable database access (sqlx `Any` — one code path for SQLite and PostgreSQL).
//!
//! This module moved from `crates/gateway/src/db.rs` in M2 when the control
//! plane started sharing queries (M1 PLAN note: "revisit placement when the M2
//! control plane shares queries"). Per the AGENTS.md DB convention, the only
//! DB-specific SQL in the repo lives behind [`Db::sql`]: sqlx's Any driver
//! does not unify placeholder syntax (`?` vs `$n`), so SQL is written with
//! `?` and mechanically rewritten for Postgres here.

use rand::RngCore;
use sqlx::AnyPool;
use sqlx::any::{AnyPoolOptions, install_default_drivers};
use sqlx::migrate::Migrator;
use std::time::{SystemTime, UNIX_EPOCH};

/// Embedded migrations from the repo-root `migrations/` directory.
///
/// `sqlx::migrate!` is a proc-macro: it reads the directory at COMPILE time
/// and embeds the SQL into the binary, so releases never depend on the repo
/// checkout being present at runtime.
pub static MIGRATIONS: Migrator = sqlx::migrate!("../../migrations");

/// A connected database (SQLite or PostgreSQL) behind one portable API.
#[derive(Clone)]
pub struct Db {
    pool: AnyPool,
    postgres: bool,
    tokenizer_registry_sha256: std::sync::Arc<std::sync::RwLock<String>>,
}

impl Db {
    /// Connect using a URL (`sqlite://…` or `postgres://…`).
    ///
    /// SQLite connections pin `PRAGMA journal_mode=WAL` and
    /// `PRAGMA busy_timeout=5000` on every pooled connection so concurrent
    /// metering writers queue briefly instead of failing `SQLITE_BUSY` —
    /// a failed insert would be a silently unmetered request (director
    /// ruling 2026-10-16). sqlx 0.9's Any driver is URL-opaque (typed
    /// `SqliteConnectOptions` and pragma URL params cannot cross it), so
    /// the pragmas run in `after_connect`, once per new connection.
    /// WAL persists in the database file; busy_timeout is per-connection
    /// and therefore genuinely needs the hook.
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        install_default_drivers();
        let postgres = url.starts_with("postgres");
        let pool = if postgres {
            AnyPoolOptions::new()
                .max_connections(5)
                .connect(url)
                .await?
        } else {
            // M5 packaging fix (2026-10-24): sqlx defaults
            // create_if_missing=false — a fresh /data volume could never
            // create tributary.db, so the container would boot-loop on
            // "unable to open database file" (found live-testing the
            // compose deployment). connect_with takes an options object
            // (not a URL) so the flag can be set; in-memory DBs are
            // unaffected.
            // sqlx 0.9's Any layer takes URLs, not engine option
            // structs — create_if_missing rides as the standard
            // `mode=rwc` query parameter instead.
            let sqlite_url = if url.contains("mode=") {
                url.to_string()
            } else {
                format!("{url}{}mode=rwc", if url.contains('?') { '&' } else { '?' })
            };
            AnyPoolOptions::new()
                .max_connections(5)
                .after_connect(|conn, _| {
                    // Box::pin makes the returned future heap-allocated and
                    // 'static, which the connection hook's signature requires.
                    Box::pin(async move {
                        sqlx::query("PRAGMA journal_mode=WAL")
                            .fetch_all(&mut *conn)
                            .await?;
                        sqlx::query("PRAGMA busy_timeout=5000")
                            .fetch_all(&mut *conn)
                            .await?;
                        Ok(())
                    })
                })
                .connect(&sqlite_url)
                .await?
        };
        Ok(Self {
            pool,
            postgres,
            tokenizer_registry_sha256: std::sync::Arc::new(std::sync::RwLock::new(String::new())),
        })
    }

    /// The underlying pool (for migrations and test assertions).
    pub fn pool(&self) -> &AnyPool {
        &self.pool
    }

    /// Placeholder translation: SQL is written with `?`; Postgres needs `$n`.
    /// True when this connection is Postgres. Used ONLY to pick between
    /// equivalent portable statements where one engine needs an explicit
    /// lock (e.g. `FOR UPDATE`) the other lacks — never for divergent
    /// schemas or semantics (dual-DB rule).
    pub fn postgres(&self) -> bool {
        self.postgres
    }

    pub fn sql(&self, sql: &str) -> String {
        rewrite_placeholders(sql, self.postgres)
    }

    pub fn set_tokenizer_registry_sha256(&self, sha256: &str) {
        if let Ok(mut slot) = self.tokenizer_registry_sha256.write() {
            *slot = sha256.to_string();
        }
    }

    pub fn tokenizer_registry_sha256(&self) -> String {
        self.tokenizer_registry_sha256
            .read()
            .map(|slot| slot.clone())
            .unwrap_or_default()
    }
}

/// Mechanical `?` → `$1..$n` rewrite for Postgres (sqlx's Any driver does
/// not unify placeholder syntax). Only ever applied to module-owned literal
/// SQL — never to user input.
fn rewrite_placeholders(sql: &str, postgres: bool) -> String {
    if !postgres {
        return sql.to_string();
    }
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push_str(&format!("${n}"));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Single-connection in-memory SQLite pool. Used only by tests on Windows
/// (cargo-interop) where absolute paths cannot be expressed through the Any
/// driver's URL form; Linux/CI tests use real tempfiles. One connection
/// means one shared in-memory database, so idle/lifetime eviction is
/// disabled to keep the schema alive for the whole test.
pub async fn connect_sqlite_memory() -> anyhow::Result<Db> {
    install_default_drivers();
    let pool = AnyPoolOptions::new()
        .max_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect("sqlite::memory:")
        .await?;
    Ok(Db {
        pool,
        postgres: false,
        tokenizer_registry_sha256: std::sync::Arc::new(std::sync::RwLock::new(String::new())),
    })
}

/// Run embedded migrations (idempotent — safe on every start).
pub async fn run_migrations(db: &Db) -> anyhow::Result<()> {
    MIGRATIONS.run(db.pool()).await?;
    run_append_only_guards(db).await?;
    Ok(())
}

/// Engine-specific append-only guards (rule 3) for the two history tables:
/// `ledger_entries` (M7) and `audit_log` (v0.1.4 — makes the README's
/// "append-only audit log" claim literally true at the DB level).
///
/// Why this lives here and not in a migration file: sqlx applies every
/// migration file to BOTH engines, and the guards are inherently
/// engine-specific — SQLite needs `RAISE(ABORT, …)` trigger syntax that
/// Postgres cannot parse, Postgres needs role DDL that SQLite cannot parse.
/// `Db::sql`/engine branches in `common` are the sanctioned home for such
/// SQL (AGENTS.md), and hooking the guards into `run_migrations` means every
/// app start and every test harness arms them with zero call-site changes.
///
/// Honesty about failure: SQLite trigger DDL on our own database file has no
/// privilege failure mode — any error is fatal (real breakage). Postgres
/// `CREATE ROLE` requires privileges a managed-database app user may not
/// have; in that case the guard degrades to a loud warning instead of
/// bricking an upgrading V1 deployment (zero-V1-behavior-change constraint,
/// M7) — the role then becomes a documented deployment requirement
/// (deploy/README, "Append-only boundary").
///
/// Interaction with `scrub_legacy_approval_audit` (control crate): that
/// one-time A-010 privacy scrub REWRITES old `audit_log.after_json` rows
/// and runs at boot AFTER these guards arm. On any database that has
/// booted a released image (v0.1.0+) even once, the debt is already paid
/// — the scrub is a SELECT-only no-op there. The only theoretical loser
/// is a pre-release dev database that never booted v0.1.0+: its scrub
/// UPDATE is now refused (the scrub already tolerates per-row failure
/// silently), so the sealed-blob fields stay. Accepted deliberately:
/// the wall must not have a door, even for a good cause — A-046.
async fn run_append_only_guards(db: &Db) -> anyhow::Result<()> {
    // ONE transaction for the whole set: test harnesses share databases
    // between concurrently-booting apps, and separate autocommit statements
    // from two boots can interleave (DROP on one connection, CREATE on
    // another → "trigger already exists"). Inside a transaction the
    // engine's write lock serializes whole guard applications (found live
    // by the M4 journey suite, which boots one shared SQLite DB per test
    // binary in parallel).
    let mut tx = db.pool().begin().await?;
    if db.postgres() {
        // One statement at a time: sqlx executes exactly one statement per
        // query call (no multi-statement batching).
        for stmt in [
            // NOLOGIN: the role is a privilege identity assumed via SET ROLE
            // (or a future LOGIN grant by the operator), not a password
            // account. Idempotent creation — CREATE ROLE has no IF NOT
            // EXISTS in Postgres.
            "DO $$ BEGIN \
                 IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tributary_app') THEN \
                     CREATE ROLE tributary_app NOLOGIN; \
                 END IF; \
             END $$;",
            // The grant matrix: append + read everywhere; the balances CACHE
            // alone may be UPDATEd (it is a derivative, not truth). No
            // sequences exist to grant USAGE on — ids are TEXT minted in
            // Rust (house style), so there is nothing to grant.
            "GRANT SELECT, INSERT ON ledger_entries TO tributary_app",
            "GRANT SELECT, INSERT ON ledger_accounts TO tributary_app",
            "GRANT SELECT ON chart_of_accounts TO tributary_app",
            "GRANT SELECT, INSERT, UPDATE ON ledger_account_balances TO tributary_app",
            // audit_log joins the append-only set in v0.1.4: the app may
            // append rows and read them; history rewrite is not a grant it
            // ever holds. (A second UPDATE/DELETE-free table, same shape.)
            "GRANT SELECT, INSERT ON audit_log TO tributary_app",
            // Documentation of intent, NOT the enforcement: this role never
            // held UPDATE/DELETE (GRANT adds only what it names). Owners
            // bypass grants entirely — the ROLE SPLIT is the enforcement.
            // Kept so the invariant survives a future careless GRANT ALL.
            "REVOKE UPDATE, DELETE, TRUNCATE ON ledger_entries FROM tributary_app",
            "REVOKE UPDATE, DELETE ON ledger_accounts, ledger_account_balances FROM tributary_app",
            "REVOKE UPDATE, DELETE, TRUNCATE ON audit_log FROM tributary_app",
        ] {
            if let Err(err) = sqlx::query(stmt).execute(&mut *tx).await {
                // Roll back the partial guard set before continuing without
                // it (the transaction would otherwise be aborted for the
                // next user of this connection).
                drop(tx);
                // eprintln, not tracing: `common` deliberately has no
                // tracing dependency (step-10 discipline), and this runs
                // once at startup where container logs capture stdout/stderr.
                eprintln!(
                    "ledger append-only role guard NOT applied (Postgres): {err}\n  \
                     migrations ran, but the app role split is missing — see \
                     deploy/README 'Ledger append-only boundary'"
                );
                return Ok(());
            }
        }
    } else {
        // SQLite has no roles; BEFORE-row triggers are the wall. Drop-then-
        // create (not IF NOT EXISTS) so the triggers re-arm on EVERY start —
        // if a future migration rebuilds a guarded table, its triggers die
        // with the old table, and this step reinstalls them moments later.
        // One (trigger, table, verb) triple per wall: ledger_entries (M7)
        // and audit_log (v0.1.4) share the mechanism and the message shape.
        for (trigger, table, verb) in [
            ("ledger_entries_no_update", "ledger_entries", "UPDATE"),
            ("ledger_entries_no_delete", "ledger_entries", "DELETE"),
            ("audit_log_no_update", "audit_log", "UPDATE"),
            ("audit_log_no_delete", "audit_log", "DELETE"),
        ] {
            for stmt in [
                format!("DROP TRIGGER IF EXISTS {trigger}"),
                format!(
                    "CREATE TRIGGER {trigger} BEFORE {verb} ON {table} \
                     BEGIN SELECT RAISE(ABORT, '{table} is append-only'); END"
                ),
            ] {
                // No privilege mode can make trigger DDL on our own file
                // "optional" — a failure here is real breakage: fail the
                // start. AssertSqlSafe: sqlx::query wants a 'static string;
                // the wrapper hands over our owned, runtime-built SQL.
                sqlx::query(sqlx::AssertSqlSafe(stmt.as_str()))
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

// A-114 A-123 R26
pub const BILLED_PROMPT_TOKENS_SQL: &str = concat!(
    "COALESCE(billed_prompt_tokens, CASE WHEN count_source = 'gateway' THEN ",
    "CASE WHEN COALESCE(gateway_prompt_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_prompt_tokens, 0) END ",
    "ELSE CASE WHEN prompt_tokens < 0 THEN 0 ELSE prompt_tokens END END)"
);
pub const BILLED_COMPLETION_TOKENS_SQL: &str = concat!(
    "COALESCE(billed_completion_tokens, CASE WHEN count_source <> 'gateway' THEN ",
    "CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END ",
    "WHEN (trusted_reasoning_tokens IS NOT NULL OR declared_reasoning_tokens IS NOT NULL) ",
    "AND COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) >= 0 AND ABS(",
    "(CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END) - ",
    "((CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) + ",
    "(CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END))",
    ") * 100 <= ",
    "((CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) + ",
    "(CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END)) * 2 ",
    "THEN CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END ELSE ",
    "(CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) + ",
    "(CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END) END)"
);

/// Current time as unix epoch milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Random 128-bit id, hex-encoded (portable TEXT primary key).
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_32_hex_chars_and_unique() {
        let a = new_id();
        let b = new_id();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn placeholder_rewrite_only_for_postgres() {
        let sql = "INSERT INTO t (a, b) VALUES (?, ?)";
        assert_eq!(rewrite_placeholders(sql, false), sql);
        assert_eq!(
            rewrite_placeholders(sql, true),
            "INSERT INTO t (a, b) VALUES ($1, $2)"
        );
    }
}
