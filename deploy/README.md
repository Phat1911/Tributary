# Deploying Tributary

This directory packages the single-container Tributary deployment: the
Rust binary (`serve` + `migrate` + `create-admin`), the statically
exported dashboard, and SQLite on a `/data` volume — one Docker command,
no database server required.

The fastest path lives in the repo-root [`README.md`](../README.md)
("Deploy in one command"). This guide is the complete version: ports,
proxies, backups, admins, upgrades.

Onboarding a pilot org? [`docs/onboarding-org-admin.md`](../docs/onboarding-org-admin.md)
walks an admin's first day end-to-end (empty box → first request), and
[`docs/pilot-support.md`](../docs/pilot-support.md) is the
"it broke, over the phone" diagnostics runbook.

## What you need

- Docker Engine with the `docker compose` plugin (v2) — check with
  `docker compose version`; on Ubuntu that plugin is the
  `docker-compose-v2` package (`sudo apt install docker-compose-v2`).
- A machine you can leave running (a small VPS is plenty — SQLite has no
  separate server to feed).
- 10 minutes.

## One machine, one of each (read this if you use WSL or Docker Desktop)

Two shadowing rules, learned the hard way on real deployments:

1. **One Docker engine.** Run EITHER a native `dockerd` inside your
   Linux environment OR Docker Desktop's engine — never both fighting
   over the same `docker` command. Symptom of getting it wrong:
   `docker ps` in one terminal shows a container another terminal
   swears does not exist, and the same published port behaves
   differently depending on which side traffic enters from.
2. **One Tailscale.** Install it in your Linux environment *or* on
   the host OS — not both. Symptom of getting it wrong: the machine
   appears twice in the Tailscale admin console, and connections
   between the two instances hang (each is a peer the other cannot
   route to).

Already have both? Keep the one that owns the door you actually use,
remove the other (`sudo apt remove -y tailscale` on the Linux side,
or uninstall the host-side app), then remove the orphan node from the
[admin console](https://login.tailscale.com/admin/machines).

## Quick start

From a fresh clone:

```sh
cp deploy/.env.example .env
$EDITOR .env                # or: nano .env
# Inside .env, the ONLY mandatory edit:
#   TRIBUTARY_MASTER_KEY=<output of: openssl rand -hex 32>
docker compose up -d
```

Compose starts one service, `tributary`. **The prebuilt image is the
normal path**: the shipped `pull_policy: missing` makes a plain
`docker compose up -d` pull `ghcr.io/phat1911/tributary:latest` from the
registry on first run (~2 minutes to first login). Pass `--build` only
when you deliberately want to compile from [`deploy/Dockerfile`](Dockerfile)
instead (~10–15 min: cold Rust + dashboard build; the repo-root quickstart
in [`README.md`](../README.md) prefers the prebuilt path too). **Nothing
secret is baked into the image either way** — the master key and every
credential are read from the environment at run time.

### Ports — read this if you already run something on 8080

The compose file publishes **host port 8111 → container port 8080**.
Host 8080 is deliberately NOT used: it is the most commonly occupied port
on dev machines and homelabs, and port conflicts are the #1 "why won't
my container start" report. To change the host port, edit the
left side of `ports:` in [`docker-compose.yml`](../docker-compose.yml):

```yaml
    ports:
      - "8111:8080"   # host:container — container side stays 8080
```

Inside the container the gateway always binds `0.0.0.0:8080`
(`TRIBUTARY_BIND`, override only if you know why).

## Creating the first admin

The API refuses to serve admin traffic until a host admin exists, and the
first one is deliberately created out-of-band:

```sh
# -e needed: `docker exec` does NOT inherit env_file defaults — the
# entrypoint (which sets TRIBUTARY_DATABASE_URL) only runs for PID 1.
# The password rides the TRIBUTARY_ADMIN_PASSWORD env var — the
# documented path. (--password '<secret>' on the command line still
# works, but argv passwords land in your shell history; the env var
# keeps the secret out of it.)
docker exec -it \
    -e TRIBUTARY_DATABASE_URL=sqlite:///data/tributary.db \
    -e TRIBUTARY_ADMIN_PASSWORD='a-long-generated-password' \
    tributary tributary create-admin \
  --email you@example.com
```

(`docker exec` runs the command in the running container; the entrypoint
is not involved. Further users are created via the admin API.)

## Pointing the dashboard at it

The dashboard is baked into the image as static files
(`/usr/share/tributary/dashboard`, built by `pnpm build:export` in image
stage 1). It talks **same-origin** to `/api/v1` — there is no dashboard
URL to configure; whatever origin serves the API serves the UI:

- With the single container exposed directly: **http://localhost:8111**
- Behind your own reverse proxy: proxy `/api/v1/*` to the container and
  serve the static files from the same origin.

## Sharing ladder — who can reach your instance

Four rungs, smallest first. The container never changes — only the
network around it does. Climb as far as your group actually needs.

### Rung 1 — just this machine (localhost)

The default. `docker compose up -d`, then log in at
http://localhost:8111. Nothing to configure, nothing exposed.

### Rung 2 — your LAN

For a trusted local network (home, office):

1. Compose already publishes host port 8111 on every interface —
   nothing to change in the compose file.
2. Find the host's LAN address: `ip addr` on Linux (look for
   `192.168.x.x` / `10.x.x.x`), or the router's device list.
3. If the host runs a firewall, open the port:
   `sudo ufw allow 8111/tcp` (or your firewall's equivalent).
4. Everyone on the LAN uses `http://<that-address>:8111`.

   > **Dashboard logins need localhost or HTTPS — also on the LAN.** The
   > session cookie is `Secure`, and browsers refuse to store Secure
   > cookies on plain `http://` (except from `localhost`). So logging
   > into the *dashboard* at `http://<lan-address>:8111` from another
   > machine silently loops back to the login page. API-key traffic
   > (`sk-pool-…` keys against `/v1/*`) is NOT affected — it never uses
   > the cookie. Either log in from the host itself
   > (`http://localhost:8111`), or put TLS in front (rung 3's
   > `tailscale serve`, or rung 4's reverse proxy).

No proxy is involved, so leave `TRIBUTARY_TRUSTED_PROXIES` unset —
the socket address IS each client's real LAN address, which is exactly
what allowlists and sharing detection want to see.

### Rung 3 — your tailnet (Tailscale)

For a private group across the internet — **no public IP, no domain,
no TLS certificates**. [Tailscale](https://tailscale.com) builds a
private encrypted network (a "tailnet") over your existing internet;
devices see each other as if on one LAN. A free plan covers small
personal tailnets; you sign in with an existing account (Google,
GitHub, …) — no payment involved.

Never used Tailscale? The whole setup is about ten minutes:

> **WSL host? Stop — one thing first:** do steps 1–2 on the
> **Windows** side, not inside WSL (install the Windows app, then
> `tailscale serve` — full path in the WSL note at the end of this
> rung). Installing inside WSL builds the broken two-node topology.
> Everyone else: continue at step 1.

1. **Install it on the host** (the machine running Docker):
   Linux: `curl -fsSL https://tailscale.com/install.sh | sh` —
   macOS/Windows: the installer from
   [tailscale.com/download](https://tailscale.com/download).
2. **Bring it up**: `sudo tailscale up`, follow the printed link, sign
   in. Name the machine something findable, e.g. `tributary-box`.
3. **Let tailnet traffic reach port 8111** — only if the host already
   runs a firewall. Check with `sudo ufw status`; three outcomes:
   - `command not found` or `Status: inactive` → **no firewall is
     filtering — skip this step** (and do not install one just for
     this; a freshly enabled firewall can block Docker's ports).
   - `Status: active` → allow the Tailscale interface:
     `sudo ufw allow in on tailscale0`.
   - A different firewall (firewalld, Windows Defender, …) → allow
     inbound TCP 8111 on the `tailscale0` interface by its own means.
4. **Find the host's tailnet address**: in the admin console at
   [login.tailscale.com/admin/machines](https://login.tailscale.com/admin/machines)
   — every tailnet device gets a stable address in the `100.x.y.z`
   range. That address never changes; write it down.
5. **Install Tailscale on each member's device** and sign in. Either
   invite them to your tailnet (Users tab), or — better for a loose
   group — use **node sharing**: on the host's row in the admin
   console, "Share" → enter their address. Shared members can reach
   this one machine only, not your other devices.
6. **Use it**: with Tailscale connected, everyone opens
   `http://100.x.y.z:8111` — API clients, SDK base URLs, `curl`, all
   the same. Traffic is encrypted end-to-end (WireGuard) by Tailscale
   itself, so no certificates to buy or renew.

   > **Dashboard logins need localhost or HTTPS (one command):** the
   > session cookie is `Secure` (good hardening), and browsers refuse
   > to store Secure cookies on plain `http://` — **except on
   > `localhost`**. So: logging into the *dashboard* at
   > `http://100.x.y.z:8111` silently loops back to the login page.
   > API-key traffic (`sk-pool-…` keys against `/v1/*`) is NOT
   > affected — it never uses the cookie. Two ways to log in over the
   > tailnet:
   >
   > 1. Browse from the host itself at `http://localhost:8111`
   >    (localhost is exempt).
   > 2. `sudo tailscale serve --bg http://localhost:8111` — Tailscale
   >    issues the tailnet a real certificate and serves
   >    `https://<machine>.<tailnet>.ts.net` (needs MagicDNS + HTTPS
   >    certificates in the admin console; `tailscale serve` prints
   >    the toggle if it is off). Then the dashboard works from any
   >    tailnet device, cookie and all.
   >
   >    **With `serve`, you MUST also set `TRIBUTARY_TRUSTED_PROXIES` —
   >    without it, all members collapse to one IP and IP detection
   >    goes blind.** `serve` is a reverse proxy: every member now
   >    arrives at the container through the same local hop, and
   >    Tributary (correctly) ignores the `X-Forwarded-For` header it
   >    attaches unless the proxy is trusted — so allowlists and
   >    sharing detection would see ONE address for the whole group.
   >    The fix is one line in `.env` (the proxy's address, as the
   >    container sees it, is the Docker bridge network):
   >
   >    ```sh
   >    TRIBUTARY_TRUSTED_PROXIES=172.16.0.0/12   # or your compose
   >    # network's exact CIDR — `docker network inspect <name>` shows it
   >    ```
   >
   >    `tailscale serve` sets `X-Forwarded-For` to each member's real
   >    tailnet address (and discards spoofed incoming values), so with
   >    the proxy trusted, IP-derived controls see true per-member
   >    tailnet addresses again.

   > **WSL note — put Tailscale on the Windows side, not inside WSL.**
   > If the host runs Tributary inside WSL, do **not** run steps 1–2
   > inside WSL. Install the Windows Tailscale app
   > ([tailscale.com/download](https://tailscale.com/download)),
   > sign in, and expose the stack through it:
   >
   > 1. WSL already publishes the port to Windows as
   >    `localhost:8111` (WSL's own forwarding — nothing to set up).
   > 2. In PowerShell: `tailscale serve --bg http://localhost:8111`
   >    → `https://<machine>.<tailnet>.ts.net` — dashboard and API
   >    from any tailnet device, real TLS, login cookie included.
   > 3. Sanity check at any time, inside WSL:
   >    `curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8111/healthz`
   >    → `200` means the stack side is correct.
   >
   > Why not Tailscale inside WSL as well? Two nodes on one laptop
   > (WSL + Windows) cannot route to each other — peers' connections
   > to the WSL node hang — so you get duplicated doors and silent
   > timeouts. One machine, one Tailscale (the topology rule above).
   > Already installed it in WSL? `sudo tailscale down && sudo apt
   > remove -y tailscale`, then remove the WSL node from the admin
   > console.
   >
   > Trade-off: through the `serve` tunnel every member arrives via the
   > same proxy hop — which is exactly why the `serve` path REQUIRES
   > `TRIBUTARY_TRUSTED_PROXIES` (the note above applies to WSL in
   > full). With it set, members are told apart by their real tailnet
   > addresses; without it, IP-derived controls (allowlists, sharing
   > detection) cannot tell members apart — for a real member group
   > prefer a Linux-host or VPS deployment (this guide's
   > default topology).

**The trust note (read this):** for **direct** tailnet access — members
hitting `http://100.x.y.z:8111` with no proxy in the path — leave
`TRIBUTARY_TRUSTED_PROXIES` **unset**: the socket address is the
caller's real tailnet address, which is what IP-derived controls should
see. If you use `tailscale serve` (the HTTPS option above), you are
behind a proxy: set the DOCKER BRIDGE CIDR per that note instead. Do
**not** add `100.64.0.0/10` (the tailnet range) to the trusted list in
either case — that would tell the gateway to honor
`X-Forwarded-For` headers from any tailnet device, and any member
could then spoof their way past an IP allowlist with one header line.

**Doctrine (D35):** founder tailnets are never a production
dependency — this rung is a self-host option for a private group,
nothing more. Tributary itself runs identically on all four rungs.

### Rung 4 — a public VPS

The guide's default topology: a small VPS, ports published, and your
own reverse proxy with TLS in front (Caddy or nginx + a certificate).
The proxy changes what the gateway should trust — that is exactly
what the next section is about.

> **No cleartext on this rung — the warning, plainly.** Publishing port
> 8111 straight to the internet over plain `http://` is a double
> failure: dashboard logins die (the Secure cookie again — browsers
> refuse it on non-localhost `http://`), and every member's API key
> would cross the public internet unencrypted. This rung is
> TLS-via-reverse-proxy or nothing.

## Trusted proxies — the one security setting that matters

> **IP-derived controls (allowlists, sharing detection) are only sound
> when Tributary runs behind a reverse proxy you control AND
> `TRIBUTARY_TRUSTED_PROXIES` is set to that proxy's CIDR; without it,
> X-Forwarded-For is ignored and the socket address is used.**

Why: any client can *send* an `X-Forwarded-For` header. If the gateway
trusted it blindly, a member could spoof their way past an IP allowlist
with one header line. The rule (M5 hardening, AUDIT A-019): the header is
honored only when the direct peer is a listed trusted proxy; otherwise the
client IP is the raw socket address — which, exposed directly to the
internet, is also fine for allowlists (just don't put the container's
internal Docker-network CIDR in the list).

```sh
# In .env — e.g. your nginx container on the compose network:
TRIBUTARY_TRUSTED_PROXIES=172.18.0.0/16
```

## Leak signals — and the one false positive to know

Sharing detection (D32) flags one pool key used from **two distinct
networks** (different /24 v4 or /64 v6) inside a sliding window — the
classic credential-sharing shape. It is **alert-only**: the flag lands
in the dashboard's review queue; nothing is blocked or suspended
automatically, a human decides (Resolve: dismiss / revoke).

**Known false positive:** the same member using their own key from two
of their own devices on different networks — laptop on office Wi-Fi,
phone on mobile data — inside the window. That is one person with two
devices, not a leaked key. Dismiss the flag; if the pattern is chronic
and benign, tighten that member's quotas instead of treating it as a
leak. (Impossible-travel flags share the same discipline: they fire on
country jumps, and a member traveling with the key looks exactly like
one.)

## Backups — it's one file

Single-container SQLite means the entire deployment state (orgs, keys,
usage metering, audit log) is **one file: `/data/tributary.db`** (plus its
`-wal`/`-shm` siblings). Back it up and you can always restore.

Safe backup (quiesces writes — the honest way on a running gateway):

```sh
docker compose stop          # or schedule during a quiet window
docker cp tributary:/data/tributary.db ./tributary-$(date +%F).db
docker compose start
```

With a named volume (the compose default) the same works on the host side
via the volume mount point. Copying the live file mid-write can capture a
torn snapshot across the WAL — if you need hot backups, switch to the
Postgres deployment and use `pg_dump`.

**Store the backup and your `TRIBUTARY_MASTER_KEY` apart from each other.**
The database alone is useless without the key (provider keys are envelope-
encrypted under it); the key alone is useless without the database. An
attacker needs both.

## Upgrading

An upgrade replaces exactly one thing: **the container image**. The
`/data` volume (orgs, keys, usage, audit — everything), your `.env`, and
your `TRIBUTARY_MASTER_KEY` are untouched. Keep the master key exactly as
it is — changing it invalidates every stored provider key.

**What am I running?** `docker compose images` — the TAG column is the
release (`0.1.2`, `0.1.0`, …). There is no `--version` flag in the
container; this is the honest check.

### `docker compose pull` is REQUIRED — `up -d` alone never updates you

The shipped compose sets `pull_policy: missing`: if the image exists
locally, **`docker compose up -d` never consults the registry**. Whatever
image your tag resolved to at your *first* `up` is what every later plain
`up -d` keeps running — silently, forever, even after new releases ship.
(Verified live against a throwaway registry: moved the registry's `latest`
to a newer build, ran plain `up -d` — the container stayed on the old
image; then `pull && up -d` — it moved.)

The upgrade command is therefore always:

```sh
docker compose pull && docker compose up -d
```

`pull` fetches the newer image; `up -d` recreates the container onto it;
migrations run on every boot (the entrypoint runs `tributary migrate`
before `serve`) — no manual step.

### Pin the tag (recommended for pilots)

The shipped compose references `:latest`. For a deployment people depend
on, edit that one line to an explicit release tag:

```yaml
    image: ghcr.io/phat1911/tributary:0.1.2
```

The tradeoff, honestly:

- **Pinned (recommended):** upgrades happen when *you* say so, `docker
  compose images` answers "what are we running", and rollback is a
  one-line edit. Cost: you learn about releases manually (watch the
  repo's releases page).
- **`latest`:** nothing to edit on upgrade — `pull && up -d` always takes
  the newest release. Cost: silent drift — any `pull` (even an unrelated
  script's) can change what you run, and "which release is this?" stops
  having an answer.

### Worked example: v0.1.0 → v0.1.2

Starting from a pinned `0.1.0` (or an old `latest` — same steps, plus the
pin while you're in there):

```sh
# 1. (pin, if you haven't) edit docker-compose.yml:
#        image: ghcr.io/phat1911/tributary:0.1.2
# 2. Take the backup you can roll back to (see "Backups" above).
docker cp tributary:/data/tributary.db ./tributary-pre-upgrade.db
# 3. Upgrade:
docker compose pull && docker compose up -d
# 4. Confirm what you're on and that it's healthy:
docker compose images
curl -s http://localhost:8111/healthz   # → 200
```

Your orgs, members, keys, usage history, and audit log come through
untouched — the volume is the deployment.

### Rollback: one line

Edit the tag back to the previous release and recreate:

```sh
# image: ghcr.io/phat1911/tributary:0.1.2  →  :0.1.0
docker compose up -d
```

The old image is still in the local cache, so no pull is needed (add
`docker compose pull` if you had pruned it). Verified live on a
`0.1.2 → 0.1.0 → 0.1.2` round trip: boots healthy each flip, data intact
after every hop.

**One honest caveat:** `0.1.0` and `0.1.2` happen to carry identical
schemas, which is why that example round-trips cleanly. Rollback across a
release that **added** migrations is not supported — SQLite makes no
promises about downgrades — so in that case restore the pre-upgrade
database backup instead (stop, swap the file into the volume, start).
This is why step 2 takes the backup first.

## Postgres instead of SQLite

SQLite is the right default for one container. If you outgrow it
(concurrent writers), point `TRIBUTARY_DATABASE_URL` at Postgres in `.env`
and add a `postgres` service to your compose file; the binary and every
migration work identically on both (the repo's CI tests both on every
push).

## Append-only boundary (ledger + audit log)

Two history tables are append-only **at the database level**, with the
guard armed on every start:

1. the **double-entry ledger** (`chart_of_accounts`, `ledger_accounts`,
   `ledger_entries`, `ledger_account_balances`) — the accounting layer
   the root-pool/depositor surface (V2) settles on; the org-pool surface
   never touches it. Installed ahead of the features that use it.
2. the **audit log** (`audit_log`) — every admin action. Since v0.1.4
   the docs' "append-only audit log" claim is enforced, not aspirational:
   the application's own DB connection cannot rewrite or erase history.

- **SQLite** (the default): `BEFORE UPDATE` / `BEFORE DELETE` triggers on
  **both tables** abort with `<table> is append-only`. Any connection to
  the file gets this — the only way past it is dropping the triggers as
  the file owner.
- **Postgres**: migrations run as the table owner and create a
  **non-owner role `tributary_app`** holding exactly `SELECT` + `INSERT`
  on `ledger_entries` and `audit_log` (plus what the balances cache
  needs). An app connected *as that role* cannot UPDATE or DELETE history
  even if it tries — owners bypass grants, so the role split, not the
  REVOKE lines, is the enforcement. Today the binary still connects as
  the owner; the role exists, is CI-tested against (burglar-alarm tests
  attack both tables as that role on every run), and flips on when the
  ledger opens for business (M10).

**The honest boundary:** these guards bind the *application's connection*,
not the person who owns the file or the database. A file owner can drop
the triggers; a DBA can `SET ROLE` past the split; a compromised app can
still INSERT lying entries (INSERT is a legal operation — the database
cannot tell a lie from a transaction). The outer walls are file
permissions, operational access control, and the ledger's own alarms:
every transaction balances, balances reconcile against entries, and the
rule-7 solvency check (`cash:escrow ≥ Σ payable + Σ prepaid`) fails loud
on any violation. If your Postgres user cannot `CREATE ROLE` (some
managed databases), the startup log prints a warning and the role split
is simply absent — create `tributary_app` by hand as the DBA to arm it.

One deliberate consequence: even a well-meant rewrite is now refused.
The one-time privacy scrub of legacy audit rows (A-010, pre-v0.1.0 era)
can no longer rewrite them on a database that never booted a released
image; every real deployment scrubbed clean long before this wall went
up. The wall has no door — that is the point.

## Provider keys — OpenAI and Gemini

Pools hold **provider keys from any OpenAI-compatible endpoint**. In the
dashboard's *Add provider key* dialog: pick the provider, paste the key,
check the base URL.

| Provider | Key from | Base URL |
|---|---|---|
| OpenAI | platform.openai.com | `https://api.openai.com/v1` |
| Gemini | Google AI Studio (aistudio.google.com, free) | `https://generativelanguage.googleapis.com/v1beta/openai` |
| Custom | any OpenAI-compatible server (e.g. a local one) | its `/v1` root |

Errors and content pass through verbatim — free-tier keys reach only
free-tier models; enumerate what YOUR key serves with the models curl.

Gemini rides Google's **OpenAI-compatible endpoint**, so member traffic
is metered, quota-checked (reserve → settle → release), and
leak-watched (IP fingerprinting, D32 sharing flags) exactly like
OpenAI-routed traffic — provider-agnostic by construction. Two honest
boundaries:

- Tributary speaks **only** the OpenAI-compatible wire format. It is
  **not** a format converter; the native Gemini API shape is not
  translated. Point clients at the pool, and the pool at the compat
  endpoint.
- **Rate-limit honesty (read before demoing):** AI Studio's free tier
  is **rate-limited** (requests per minute and per day). Fine for demos
  and pilots — but under load the pool will surface upstream `429`s.
  You will not hit it with a curl demo; you may hit it pointing a whole
  team or an agent harness at one free key. That is Google's limit, not
  a Tributary bug.

**Model IDs drift — verify, never hardcode.** The free-tier flash model
was `2.0-flash`, then `3.8-flash`; names keep moving. Before relying on
an ID, enumerate what YOUR endpoint currently serves (this is the same
route the pool's key-health probe uses):

```sh
curl -s https://generativelanguage.googleapis.com/v1beta/openai/models \
  -H "Authorization: Bearer AIza…" | head -40
```

(The key is sent as a **Bearer header, never a `?key=` query param** —
keys in URLs leak into access logs; the pool itself only ever sends the
header.)

The model you find goes into the **pool's model allowlist** at pool
creation (or `TRIBUTARY_MODELS` as the default for new pools — see
`.env.example`). Matching is plain string equality: whatever the
endpoint reports works, `gemini-*` names included.

> **Verified on this deployment:** model id `gemini-2.5-flash`, verified
> live 2026-10-27 (founder J-E enumeration — the free-tier flash id the
> endpoint reported), endpoint
> `generativelanguage.googleapis.com/v1beta/openai`.

**Field drops (D37).** Google's compat endpoint 400s on OpenAI's `store`
field instead of ignoring it (found live 2026-10-27: some agents send
`store:false` with every request; it was the sole offender in a 39KB
payload). For **gemini-labeled** provider keys the gateway therefore
drops `store` — **negation-only**: `store:false` is removed before
forwarding; `store:true` is NEVER dropped and its upstream 400
propagates as the honest signal. Keys labeled anything else (openai,
custom) forward the field letter-for-letter — pinned by a permanent CI
non-interference test. The drop set is an explicit per-kind allowlist
(≤ 3 fields per kind, forever); the gateway does not strip unknown
fields generally — it is not a format converter.

## Quota behavior — how requests are counted

Tributary meters per-member usage with **reserve → settle → release**
semantics: before a request reaches the provider, the gateway RESERVES an
estimated token cost against the member's quota window; when the response
arrives it SETTLES the actual usage and RELEASES the overestimate.

The estimate (disclosed here per the product's no-surprises rule, A-020):

```
estimated_tokens = ceil(forwarded_prompt_characters / 4) + larger_completion_limit
```

- The limit comes from `max_tokens` or `max_completion_tokens`; when both are
  present, **the larger is reserved (R-b)**. If neither is declared, 256 is assumed.
- A member can be denied **at reserve time** (before any upstream call, so
  no provider cost) when the estimate alone exceeds the remaining budget.
  That 429 explains itself: it names the estimate, the formula, the
  remaining window, and says that the larger of two limits is reserved and
  both must be lowered to lower the estimate. This is deliberately DISTINCT from a usage-cap denial,
  which reads `Limit reached: …`.
- Settlement refunds the difference, so a conservative estimate never
  permanently consumes quota — only the actual usage is charged.

## Healthcheck

`docker-compose.yml` healthchecks `http://127.0.0.1:8080/healthz` inside
the container. `/healthz` is a DB-backed liveness probe — `200` while
the database answers, `503` when it does not — and has shipped in every
released image since v0.1.0. The healthcheck marks the container
`unhealthy` — it does not restart it (`restart: unless-stopped` handles
crashes).

## Packaging notes (M5)

The two original phase-2a gaps are closed:

1. The dashboard's one dynamic route (`/org/pools/[id]`) moved to a
   client-side query parameter (`/org/pools/?id=…`) so the static export
   (`output: "export"` + `trailingSlash`) succeeds — the page is a pure
   client of the control API either way.
2. The binary serves the export at `/` (via `TRIBUTARY_STATIC_DIR`, set
   by the container to `/usr/share/tributary/dashboard`) **and** answers
   `/healthz` (a DB-backed 200/503) — the compose healthcheck no longer
   needs a TCP fallback. SQLite also gained `create_if_missing` on
   connect, so a fresh `/data` volume boots without a pre-created
   database file.

## Manual `docker run` (no compose)

```sh
docker build -f deploy/Dockerfile -t tributary:local .
docker run -d --name tributary -p 8111:8080 \
  -e TRIBUTARY_MASTER_KEY=$(openssl rand -hex 32) \
  -v tributary-data:/data \
  --restart unless-stopped tributary:local
```
