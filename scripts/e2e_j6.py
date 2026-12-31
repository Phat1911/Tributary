#!/usr/bin/env python3
"""J6 (M5): browser-level E2E runner — boots the REAL stack, serves the
dashboard's static export from the gateway binary itself (exactly what
the container does), then hands the browser to Playwright.

Stack: scripts/manual_journey_m4.py's mock upstream + gateway on SQLite,
plus TRIBUTARY_STATIC_DIR=<the dashboard's out/ export>. The spec
(apps/dashboard/e2e/) drives Chromium against it.

Usage (repo root):
  python3 scripts/e2e_j6.py

Requires (dev box / CI): the static export built (pnpm -C apps/dashboard
build:export), @playwright/test in node_modules, and Chromium (installs
under target/pw-browsers when PLAYWRIGHT_BROWSERS_PATH is set — this
runner sets it). Exit code 0 = journey passed.
"""

import os
import secrets
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manual_journey_m4 as mj  # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main() -> None:
    mj.GATEWAY = mj.GATEWAY_DEFAULT
    print("J6: dashboard E2E (Playwright, Chromium, full static export)")
    export = os.path.join(REPO, "apps", "dashboard", "out")
    if not os.path.isfile(os.path.join(export, "index.html")):
        sys.exit("no static export — run: pnpm -C apps/dashboard build:export")

    mock_url, _ = mj.start_mocks()
    # start_server spawns `serve` from os.environ; add the static layer
    # the same way the container's entrypoint does.
    os.environ["TRIBUTARY_STATIC_DIR"] = export
    # ALWAYS keep the throwaway server's log (discarded unless a journey
    # fails — then the tail is printed below so the next flake names
    # itself instead of dying as "stack-boot race, reason unknown").
    server_log = os.path.join(REPO, "target", "e2e-server.log")
    os.environ["TRIBUTARY_JOURNEY_LOG"] = server_log
    proc = mj.start_server(mock_url)
    try:
        email = f"e2e-{secrets.token_hex(3)}@tributary.dev"
        password = "hunter2hunter2"
        mj._create_admin(email, password)
        # Prefer the workspace-pinned @playwright/test (declared devDep of
        # apps/dashboard — the SAME package the specs import) over npx:
        # one source of truth for the version, no npm-cache roundtrip.
        # npx stays as the fallback for environments that never ran
        # `pnpm install` (bare CI runners debugging the harness itself).
        pw_bin = os.path.join(
            REPO, "apps", "dashboard", "node_modules", ".bin",
            "playwright" + (".cmd" if os.name == "nt" else ""),
        )
        runner = (
            [pw_bin] if os.path.isfile(pw_bin)
            else ["npx", "-y", "playwright@1.56.1"]
        )
        r = subprocess.run(
            [
                *runner, "test",
                "--config", os.path.join("apps", "dashboard", "playwright.config.ts"),
                # Journey specs only: post_shots.spec.ts is a separate
                # rig with its own runner (scripts/post_shots.py) against
                # a STAGED stack — not this throwaway one.
                "j6-dashboard.spec.ts", "f1-budget-wire.spec.ts",
                "pg1-playground.spec.ts",
            ],
            cwd=REPO,
            env={
                **os.environ,
                "PLAYWRIGHT_BROWSERS_PATH": os.path.join(REPO, "target", "pw-browsers"),
                "E2E_BASE_URL": mj.GATEWAY,
                "E2E_ADMIN_EMAIL": email,
                "E2E_ADMIN_PASSWORD": password,
                # The in-process mock upstream: f1-budget-wire.spec.ts
                # points a "custom" provider key at it (base url is the
                # BARE url — the mock serves /models without /v1).
                "E2E_MOCK_URL": mock_url,
            },
        )
        if r.returncode != 0:
            # The next flake names itself: print the server's log tail so
            # the failure mode is visible in the Actions log, not just
            # "the E2E job went red".
            print("\n=== E2E failed — throwaway server log (last 60 lines) ===")
            try:
                with open(server_log, "r", errors="replace") as f:
                    print("".join(f.readlines()[-60:]), end="")
            except OSError as e:
                print(f"(no server log to dump: {e})")
            print("=== end server log ===")
        sys.exit(r.returncode)
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == "__main__":
    main()
