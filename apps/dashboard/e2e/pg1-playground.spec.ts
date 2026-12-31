// PG1: the Playground journey, driven by a real browser through the public
// surfaces only — the dashboard's own pages and the /api/v1 + /v1 routes the
// product ships (no DB seeding). A member pastes a key, loads the models,
// sends one prompt, sees the answer and the row the gateway counted; a wrong
// key is refused plainly; the key never reaches storage, a cookie or a URL.
//
// Env (set by scripts/e2e_j6.py): E2E_BASE_URL, E2E_ADMIN_EMAIL,
// E2E_ADMIN_PASSWORD, E2E_MOCK_URL (the in-process mock upstream, bare url).
// E2E_GATEWAY_PROXY_PATH is empty in the deployed form (the binary serves
// the dashboard beside /v1); set it to "/gateway" to run this same journey
// against `next dev`, where the rewrite is the same-origin proxy.
import { expect, test } from "@playwright/test";

const MEMBER_EMAIL = "pg1-member@tributary.dev";
const MASKED = "sk-pool-";
const GATEWAY = `${process.env.E2E_GATEWAY_PROXY_PATH ?? ""}/v1`;

type UsageRow = {
  id: string;
  key_prefix: string;
  model: string;
  prompt_tokens: number;
  completion_tokens: number;
  cost_micros: number;
};

function maskKey(raw: string): string {
  const body = raw.startsWith(MASKED) ? raw.slice(MASKED.length) : raw;
  return `${MASKED}${body.slice(0, 5)}…${body.slice(-4)}`;
}

// The dashboard's display formatters, mirrored so the UI's figures are
// compared with what /me/usage returns (UI and API agree — the J6 skew leg).
function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}
function rawMicros(n: number): string {
  return `${String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",")} micro-USD`;
}

test("PG1: a member sends one request from the browser and sees the gateway count it", async ({
  page,
}) => {
  test.setTimeout(120_000);

  // ---- Setup: the product's own provisioning path, via its public API.
  // Host admin (runner) → org + org admin; org admin → member, pool,
  // provider key at the mock upstream, and a member key shown once.
  const login = async (email: string, password: string, lands: RegExp) => {
    await page.context().clearCookies();
    await page.goto("/login");
    await page.locator("#email").fill(email);
    await page.locator("#password").fill(password);
    await page.getByRole("button", { name: /sign in/i }).click();
    await expect(page).toHaveURL(lands, { timeout: 15_000 });
  };

  const stamp = Date.now();
  const pilot = { email: `pg1-${stamp}@tributary.dev`, pw: "pg1-pilot-pass-9" };
  await login(process.env.E2E_ADMIN_EMAIL!, process.env.E2E_ADMIN_PASSWORD!, /\/host/);
  const { orgId } = await page.evaluate(
    async ({ stamp, pilot }) => {
      const post = async (path: string, body: unknown) => {
        const r = await fetch(`/api/v1${path}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });
        if (!r.ok)
          throw new Error(`POST ${path} -> ${r.status}: ${await r.text()}`);
        return r.json();
      };
      const org = await post("/orgs", {
        name: `PG1 Org ${stamp}`,
        slug: `pg1-${stamp}`,
      });
      await post("/members", {
        org_id: org.id,
        email: pilot.email,
        password: pilot.pw,
        role: "org_admin",
      });
      return { orgId: org.id as string };
    },
    { stamp, pilot },
  );

  await login(pilot.email, pilot.pw, /\/org/);
  const mockUrl = process.env.E2E_MOCK_URL!;
  const { rawKey } = await page.evaluate(
    async ({ orgId, mockUrl, stamp, memberEmail }) => {
      const post = async (path: string, body: unknown) => {
        const r = await fetch(`/api/v1${path}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });
        if (!r.ok)
          throw new Error(`POST ${path} -> ${r.status}: ${await r.text()}`);
        return r.json();
      };
      const member = await post("/members", {
        org_id: orgId,
        email: memberEmail,
        password: "pg1-member-pw-9",
      });
      const pool = await post("/pools", {
        org_id: orgId,
        name: `pg1-pool-${stamp}`,
        model_allowlist: ["m-test"],
      });
      await post(`/pools/${pool.id}/provider-keys`, {
        provider: "custom",
        key: "sk-pg1-mock-upstream",
        base_url: mockUrl,
      });
      const key = await post(`/pools/${pool.id}/keys`, { user_id: member.id });
      return { rawKey: key.raw as string };
    },
    { orgId, mockUrl, stamp, memberEmail: MEMBER_EMAIL },
  );

  // ---- The member (the buyer) signs in and opens the Playground.
  await login(MEMBER_EMAIL, "pg1-member-pw-9", /\/me/);
  await page.getByRole("link", { name: "Playground" }).click();
  await expect(page).toHaveURL(/\/org\/playground/);
  const origin = new URL(page.url()).origin;

  // The gateway calls are same-origin and carry the pasted key as a bearer.
  const seen: { url: string; auth: string | undefined; body: unknown }[] = [];
  await page.route("**/v1/models", async (route) => {
    seen.push({ url: route.request().url(), auth: route.request().headers()["authorization"], body: null });
    await route.continue();
  });
  await page.route("**/v1/chat/completions", async (route) => {
    seen.push({ url: route.request().url(), auth: route.request().headers()["authorization"], body: route.request().postDataJSON() });
    await route.continue();
  });

  // ---- A wrong key is refused plainly (401 names the key).
  await page.locator("#pg-key").fill(`${MASKED}${"0".repeat(64)}`);
  await page.getByRole("button", { name: /load models/i }).click();
  const refusal = page.getByRole("alert").first();
  await expect(refusal).toContainText("401", { timeout: 15_000 });
  await expect(refusal).toContainText("refused this key");

  // ---- Paste the key, load the models, send one prompt.
  await page.locator("#pg-key").fill(rawKey);
  await page.getByRole("button", { name: /load models/i }).click();
  await expect(page.locator("#pg-model")).toContainText("m-test", { timeout: 15_000 });
  await expect(page.getByText(`Using ${maskKey(rawKey)}`)).toBeVisible();
  await page.locator("#pg-prompt").fill("Say hi");
  await page.getByRole("button", { name: /^send$/i }).click();

  // The mock upstream answers "Hello!"; the gateway counts it.
  await expect(page.getByText("Hello!", { exact: true })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByText("Counted by the gateway")).toBeVisible({ timeout: 15_000 });

  // ---- The counted row is the API's newest row for this key, figure for figure.
  const meter = (label: string) =>
    page.locator("dl > div").filter({ hasText: label }).locator("dd");
  const newest = await page.evaluate(async () => {
    const list = (await (await fetch("/api/v1/me/usage?limit=1")).json()) as { events: UsageRow[] };
    return list.events[0];
  });
  expect(newest.key_prefix, "the newest usage row is this key's").toBe(maskKey(rawKey));
  expect(newest.model).toBe("m-test");
  await expect(meter("Prompt tokens")).toHaveText(formatTokens(newest.prompt_tokens));
  await expect(meter("Completion tokens")).toHaveText(formatTokens(newest.completion_tokens));
  await expect(meter("Cost")).toHaveAttribute("title", rawMicros(newest.cost_micros));
  await expect(page.getByText(maskKey(rawKey), { exact: true })).toBeVisible();

  // ---- The request the browser sent: same-origin, bearer, non-streaming,
  // max_tokens 200 — the buyer's key used as any OpenAI client would.
  expect(seen.map((s) => s.url)).toEqual([
    `${origin}${GATEWAY}/models`,
    `${origin}${GATEWAY}/models`,
    `${origin}${GATEWAY}/chat/completions`,
  ]);
  expect(seen[1].auth).toBe(`Bearer ${rawKey}`);
  expect(seen[2].auth).toBe(`Bearer ${rawKey}`);
  expect(seen[2].body).toEqual({
    model: "m-test",
    messages: [{ role: "user", content: "Say hi" }],
    stream: false,
    max_tokens: 200,
  });

  // ---- The key lives in memory only: no storage surface, no URL, no text
  // outside the password field carries it; Clear empties the field.
  const leaks = await page.evaluate(
    ({ rawKey, prefix }) => {
      const stores = [localStorage, sessionStorage].flatMap((store) =>
        Object.keys(store).map((k) => `${k}=${store.getItem(k)}`),
      );
      const surfaces = { url: location.href, cookie: document.cookie, stores };
      const text = document.body.innerText;
      const inputs = Array.from(document.querySelectorAll<HTMLInputElement>("input, textarea"))
        .map((el) => el.value)
        .filter((v) => v.includes(rawKey));
      return {
        ...Object.fromEntries(
          Object.entries(surfaces).map(([k, v]) => [k, JSON.stringify(v).includes(prefix)]),
        ),
        pageText: text.includes(rawKey),
        keyInputs: inputs.length,
      };
    },
    { rawKey, prefix: MASKED },
  );
  expect(leaks).toEqual({ url: false, cookie: false, stores: false, pageText: false, keyInputs: 1 });

  await page.getByRole("button", { name: /^clear$/i }).click();
  await expect(page.locator("#pg-key")).toHaveValue("");
  await expect(page.locator("#pg-model")).toContainText("Load models with your key first");
  await expect(page.getByText("Counted by the gateway")).toHaveCount(0);

  // ---- Navigation away clears it too: coming back, the field is empty.
  await page.locator("#pg-key").fill(rawKey);
  await page.getByRole("link", { name: "My keys & usage" }).click();
  await expect(page).toHaveURL(/\/me/);
  await page.getByRole("link", { name: "Playground" }).click();
  await expect(page.locator("#pg-key")).toHaveValue("");
});
