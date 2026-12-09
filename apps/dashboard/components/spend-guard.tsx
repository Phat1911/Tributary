// M15: one existing-view status line and, only while enforcement refuses,
// one pause warning. No balance is invented: M10's renter balance is not wired.
"use client";

import type { PriceStatus } from "@/lib/api";
import {
  formatMicroUsdExact,
  formatPegDriftPercent,
  formatTime,
} from "@/lib/format";
import { useApi } from "@/lib/use-api";

/** The current cached USDC price plus the guard's visible refusal state.
 *  A 503 PriceUnavailable is a real fail-closed state; a network error is not
 *  mislabeled as a peg refusal because the server may not be reachable. */
export function SpendGuardStatus() {
  const status = useApi<PriceStatus>("/price-status");
  const data = status.data;
  const unavailable = status.error?.code === "price_unavailable";
  const refusing = unavailable || (data?.mode === "enforce" && !data.within_band);

  return (
    <div className="space-y-2" aria-live="polite">
      {refusing ? (
        <div
          role="alert"
          className="rounded-lg border border-amber-500/50 bg-amber-500/5 px-4 py-3 text-sm text-amber-700 dark:text-amber-400"
        >
          {data
            ? `Settlement paused: USDC is ${formatPegDriftPercent(data.usdc_ppm)} off its peg.`
            : "Settlement paused: no fresh USDC price is available."}
        </div>
      ) : null}
      {data ? (
        <p
          className="text-sm text-muted-foreground"
          title="M10 keeps renter prepaid balances out of this dashboard for now; no zero balance is inferred. The dollar figure is the guard's last cached USDC/USD observation."
        >
          Prepaid balance: — USDC{" "}
          {data.usdc_ppm > 0 ? (
            <>
              (about {formatMicroUsdExact(data.usdc_ppm)} per USDC at{" "}
              {formatTime(Date.parse(data.fetched_at))})
            </>
          ) : (
            <>(price not observed; source: {data.source})</>
          )}
          {data.mode === "override" ? " · override mode" : ""}
        </p>
      ) : null}
    </div>
  );
}
