# M15 founder journey — the spend guard (no chain calls)

This is the UI-visible close-out script required by workflow step 12. Use a
throwaway deployment, never the protected founder/demo stacks on 8111/8112.
The mock source is explicit and offline; it proves presentation and ordering,
not a live CoinGecko answer or an on-chain send.

## A. In-band price line

1. Start the ordinary gateway/control binary with the normal required env plus:

   ```sh
   SPEND_GUARD_SOURCE=mock
   SPEND_GUARD_MOCK_USDC_PPM=999900
   SPEND_GUARD_MOCK_SOL_PPM=150250000
   SPEND_GUARD_MODE=enforce
   ```

2. Sign in and open **My keys & usage** (agent view), then **Organization**
   (pool-overview fallback).
3. Expect one line on each: `Prepaid balance: — USDC (about $0.9999 per USDC
   at HH:MM)`. The dash is deliberate: M10 has no renter-balance read API, so
   the dashboard must not invent zero. The time is the cached observation's.
4. Expect no settlement-pause banner.

## B. Drift banner and typed CLI refusal

1. Restart the throwaway control process with
   `SPEND_GUARD_MOCK_USDC_PPM=994999`, leaving the other variables unchanged.
2. Reload either view. Expect `Settlement paused: USDC is 0.5001% off its peg.`
3. Run the public ops surfaces without keys/RPC; both must exit non-zero with
   `PegDrift`, and neither path may create the redirected record:

   ```sh
   export SPEND_GUARD_SOURCE=mock SPEND_GUARD_MODE=enforce
   export SPEND_GUARD_MOCK_USDC_PPM=994999
   export SPEND_GUARD_MOCK_SOL_PPM=150250000
   export SPEND_GUARD_RECORD_PATH=/tmp/tributary-m15-record.json
   cargo run --manifest-path scripts/devnet-soak/Cargo.toml --bin m11_sync -- prepay 100000
   cargo run --manifest-path scripts/devnet-m11/Cargo.toml
   test ! -e /tmp/tributary-m15-record.json
   rm -f /tmp/tributary-m15-record.json
   ```

## C. Override provenance and teardown

1. Restart with `SPEND_GUARD_MODE=override` and the drift value. The operation
   is allowed by policy; the line identifies `override` when no observation
   exists, and operation stamps always say `source: "override"`, `mode:
   "override"`. Do not run an override leg against devnet for this journey.
2. Stop only the throwaway process and unset all six `SPEND_GUARD_*` variables.
   No container, chain write, or persistent test database is part of this script.

Live CoinGecko smoke (optional, outside CI; the key is never echoed):

```sh
COINGECKO_API_KEY=… cargo test -p tributary-price coingecko_live_smoke -- --ignored
```
