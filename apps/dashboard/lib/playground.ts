// Playground wire helpers (PG1): the browser calls the gateway with a key it
// holds only in memory; nothing here stores, logs or returns the raw key
// beyond the request it builds (AGENTS secrets rule; rule 4).
import { api, type UsageEvent, type UsageList } from "@/lib/api";

/** The page's own origin: deployed, the binary serves `/v1` beside the
 *  dashboard; behind `next dev` the `/gateway/v1` rewrite is the proxy. */
export function gatewayBaseUrl(): string {
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  return `${origin}${process.env.NEXT_PUBLIC_GATEWAY_PROXY_PATH ?? ""}`;
}

/** The only form of a key this page ever shows: `sk-pool-<first5>…<last4>`,
 *  identical to the `key_prefix` the control plane writes on usage rows. */
export function maskKey(raw: string): string {
  const body = raw.startsWith("sk-pool-") ? raw.slice("sk-pool-".length) : raw;
  return body.length >= 9
    ? `sk-pool-${body.slice(0, 5)}…${body.slice(-4)}`
    : "sk-pool-…";
}

export class GatewayError extends Error {
  constructor(
    public status: number,
    public retryAfterSeconds: number | null,
    message: string,
  ) {
    super(message);
  }
}

async function readError(response: Response): Promise<GatewayError> {
  const body: { error?: { message?: string } } | null = await response
    .json()
    .catch(() => null);
  const retryAfter = Number(response.headers.get("retry-after"));
  return new GatewayError(
    response.status,
    Number.isFinite(retryAfter) && retryAfter > 0 ? retryAfter : null,
    body?.error?.message ?? response.statusText,
  );
}

/** Plain-language text for a refused request: 401 names the key, 429 names
 *  the budget or rate limit with the gateway's own message, 5xx the gateway. */
export function describeGatewayError(err: unknown): string {
  if (err instanceof GatewayError) {
    const retry = err.retryAfterSeconds
      ? ` Retry after ${err.retryAfterSeconds} s.`
      : "";
    if (err.status === 401) return `The gateway refused this key (401): ${err.message}`;
    if (err.status === 429)
      return `Budget or rate limit reached (429): ${err.message}.${retry}`;
    if (err.status >= 500)
      return `The gateway failed (${err.status}): ${err.message}`;
    return `The gateway answered ${err.status}: ${err.message}`;
  }
  return "Could not reach the gateway. Check that it is running and try again.";
}

export async function fetchModels(
  baseUrl: string,
  key: string,
): Promise<string[]> {
  const response = await fetch(`${baseUrl}/v1/models`, {
    cache: "no-store",
    headers: { Authorization: `Bearer ${key}` },
  });
  if (!response.ok) throw await readError(response);
  const body: { data?: { id: string }[] } = await response.json();
  return (body.data ?? []).map((model) => model.id);
}

export interface ChatResult {
  content: string;
  latencyMs: number;
}

export async function sendChat(
  baseUrl: string,
  key: string,
  model: string,
  prompt: string,
): Promise<ChatResult> {
  const started = performance.now();
  const response = await fetch(`${baseUrl}/v1/chat/completions`, {
    method: "POST",
    cache: "no-store",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${key}`,
    },
    body: JSON.stringify({
      model,
      messages: [{ role: "user", content: prompt }],
      stream: false,
      max_tokens: 200,
    }),
  });
  if (!response.ok) throw await readError(response);
  const body: { choices?: { message?: { content?: string } }[] } =
    await response.json();
  return {
    content: body.choices?.[0]?.message?.content ?? "",
    latencyMs: Math.round(performance.now() - started),
  };
}

/** Snapshot of the caller's newest usage rows, taken before a send. */
export async function usageIds(): Promise<Set<string> | null> {
  try {
    const list = await api.get<UsageList>("/me/usage?limit=20");
    return new Set(list.events.map((event) => event.id));
  } catch {
    return null;
  }
}

const POLL_INTERVAL_MS = 500;
const POLL_DEADLINE_MS = 10_000;
const CLOCK_SLACK_MS = 60_000;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** Polls the signed-in user's own rows until the one this key just produced
 *  appears (up to ten seconds); without a pre-send snapshot, only new rows. */
export async function awaitCountedRow(
  keyPrefix: string,
  model: string,
  known: Set<string> | null,
  sentAtMs: number,
  cancelled: () => boolean,
): Promise<UsageEvent | null> {
  const deadline = Date.now() + POLL_DEADLINE_MS;
  while (!cancelled() && Date.now() <= deadline) {
    const rows = await api
      .get<UsageList>("/me/usage?limit=20")
      .then((list) => list.events)
      .catch(() => [] as UsageEvent[]);
    const hit = rows.find(
      (event) =>
        event.key_prefix === keyPrefix &&
        event.model === model &&
        !known?.has(event.id) &&
        (known !== null || event.ts >= sentAtMs - CLOCK_SLACK_MS),
    );
    if (hit) return hit;
    await sleep(POLL_INTERVAL_MS);
  }
  return null;
}
