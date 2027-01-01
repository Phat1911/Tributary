import { expect, test, type Route } from "@playwright/test";
import { Keypair, SystemProgram, Transaction } from "@solana/web3.js";
import { formatMicroUsdc, parseUsdcMicros } from "../lib/wallet";

const BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const CHALLENGE = "Bind this wallet to your Tributary buyer account.";

function base58(bytes: Uint8Array): string {
  let value = BigInt(0);
  for (const byte of bytes) value = value * BigInt(256) + BigInt(byte);
  let encoded = "";
  while (value > BigInt(0)) {
    encoded = BASE58[Number(value % BigInt(58))] + encoded;
    value /= BigInt(58);
  }
  for (const byte of bytes) {
    if (byte !== 0) break;
    encoded = `1${encoded}`;
  }
  return encoded;
}

function transactionFixture() {
  const buyer = Keypair.generate();
  const backend = Keypair.generate();
  const transaction = new Transaction({
    feePayer: backend.publicKey,
    recentBlockhash: Keypair.generate().publicKey.toBase58(),
  }).add(
    SystemProgram.transfer({
      fromPubkey: buyer.publicKey,
      toPubkey: backend.publicKey,
      lamports: 1,
    }),
  );
  transaction.partialSign(backend);
  const wire = transaction
    .serialize({ requireAllSignatures: false })
    .toString("base64");
  const backendSignature = transaction.signatures.find((entry) =>
    entry.publicKey.equals(backend.publicKey),
  )!.signature!;
  transaction.partialSign(buyer);
  const buyerSignature = transaction.signatures.find((entry) =>
    entry.publicKey.equals(buyer.publicKey),
  )!.signature!;
  const transactionSignature = transaction.signatures[0].signature!;
  return {
    buyer,
    wire,
    backendSignature,
    buyerSignature,
    signature: base58(transactionSignature),
  };
}

function json(route: Route, status: number, body: unknown) {
  return route.fulfill({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
  });
}

// Money parsing and display keep the sixth decimal without float arithmetic.
test("M10: micro-USDC parsing and formatting stay exact", () => {
  expect(parseUsdcMicros("10.123456")).toBe(10_123_456);
  expect(parseUsdcMicros("0.000001")).toBe(1);
  expect(parseUsdcMicros("10.")).toBe(10_000_000);
  expect(() => parseUsdcMicros("0")).toThrow("more than zero");
  expect(() => parseUsdcMicros("0.0000001")).toThrow("six decimal places");
  expect(() => parseUsdcMicros("1e2")).toThrow("six decimal places");
  expect(formatMicroUsdc(10_123_456)).toBe("10.123456 USDC");
  expect(formatMicroUsdc(1)).toBe("0.000001 USDC");
  expect(formatMicroUsdc(1_000_000)).toBe("1 USDC");
});

// The buyer journey uses mocked public API answers, a mock wallet and no chain.
test("M10: a member binds, reads balances, tops up and withdraws with a mock wallet", async ({
  page,
}) => {
  test.setTimeout(60_000);
  const topUpFixture = transactionFixture();
  const withdrawFixture = transactionFixture();
  const topUpSignature = topUpFixture.signature;
  const withdrawSignature = withdrawFixture.signature;
  expect(topUpSignature.length).toBeGreaterThanOrEqual(87);
  expect(topUpSignature.length).toBeLessThanOrEqual(88);
  const wallet = topUpFixture.buyer.publicKey.toBase58();

  await page.addInitScript(
    ({ publicKey, buyerSignature, signature }) => {
      const calls = {
        signMessage: 0,
        signTransaction: 0,
        signAndSendTransaction: 0,
      };
      Object.assign(window, { __m10Calls: calls, isPhantomInstalled: true });
      const provider = {
        isPhantom: true,
        isConnected: false,
        publicKey: null as { toBytes(): Uint8Array } | null,
        on() {
          return provider;
        },
        off() {
          return provider;
        },
        emit() {
          return true;
        },
        async connect() {
          provider.isConnected = true;
          provider.publicKey = {
            toBytes: () => Uint8Array.from(publicKey),
          };
        },
        async disconnect() {
          provider.isConnected = false;
          provider.publicKey = null;
        },
        async signMessage(message: Uint8Array) {
          calls.signMessage += 1;
          Object.assign(window, { __m10Message: Array.from(message) });
          return { signature: new Uint8Array(64).fill(7) };
        },
        async signTransaction<T extends {
          signatures: { signature: Uint8Array | null }[];
        }>(transaction: T): Promise<T> {
          calls.signTransaction += 1;
          const missing = transaction.signatures.find(
            (entry) => entry.signature === null,
          );
          if (!missing) throw new Error("Expected the buyer signature to be missing");
          missing.signature = Uint8Array.from(buyerSignature);
          return transaction;
        },
        async signAllTransactions<T>(transactions: T[]): Promise<T[]> {
          return transactions;
        },
        async signAndSendTransaction() {
          calls.signAndSendTransaction += 1;
          return { signature };
        },
      };
      Object.assign(window, { phantom: { solana: provider } });
    },
    {
      publicKey: Array.from(topUpFixture.buyer.publicKey.toBytes()),
      buyerSignature: Array.from(topUpFixture.buyerSignature),
      signature: topUpSignature,
    },
  );

  await page.route("**/api/v1/auth/me", (route) =>
    json(route, 200, {
      id: "member-1",
      email: "buyer@example.test",
      role: "member",
      org_id: "org-1",
      created_at: 0,
    }),
  );

  let boundWallet: string | null = null;
  let onChain = 0;
  let balanceCalls = 0;
  const putBodies: unknown[] = [];
  const topUpBodies: unknown[] = [];
  const withdrawBodies: unknown[] = [];

  await page.route("**/api/v1/me/wallet/challenge", (route) => {
    expect(route.request().method()).toBe("GET");
    return json(route, 200, { message: CHALLENGE });
  });
  await page.route("**/api/v1/me/wallet", async (route) => {
    expect(route.request().method()).toBe("PUT");
    const body = route.request().postDataJSON() as unknown;
    putBodies.push(body);
    boundWallet = wallet;
    onChain = 12_000_000;
    return json(route, 200, { wallet });
  });
  await page.route("**/api/v1/me/balance", (route) => {
    expect(route.request().method()).toBe("GET");
    balanceCalls += 1;
    const spent = boundWallet ? 2_000_000 : 0;
    return json(route, 200, {
      wallet: boundWallet,
      on_chain_micros: onChain,
      spent_micros: spent,
      spendable_micros: onChain - spent,
    });
  });
  await page.route("**/api/v1/me/wallet/topups", (route) => {
    expect(route.request().method()).toBe("POST");
    topUpBodies.push(route.request().postDataJSON() as unknown);
    onChain = 22_000_000;
    return json(route, 201, {
      transaction: topUpFixture.wire,
      backend_signature: Buffer.from(topUpFixture.backendSignature).toString("base64"),
    });
  });
  await page.route("**/api/v1/me/wallet/withdraw", (route) => {
    expect(route.request().method()).toBe("POST");
    withdrawBodies.push(route.request().postDataJSON() as unknown);
    onChain = 2_000_000;
    return json(route, 200, {
      signature: withdrawSignature,
      amount_micros: 20_000_000,
    });
  });

  let confirmationStarted = () => {};
  const confirmationPending = new Promise<void>((resolve) => {
    confirmationStarted = resolve;
  });
  let releaseConfirmation = () => {};
  const confirmationGate = new Promise<void>((resolve) => {
    releaseConfirmation = resolve;
  });
  await page.route("**://api.devnet.solana.com/**", async (route) => {
    const request = route.request().postDataJSON() as {
      id?: string | number;
      method?: string;
    };
    if (request.method === "getSignatureStatuses") {
      confirmationStarted();
      await confirmationGate;
      return json(route, 200, {
        jsonrpc: "2.0",
        id: request.id,
        result: {
          context: { slot: 1 },
          value: [
            {
              slot: 1,
              confirmations: 1,
              confirmationStatus: "confirmed",
              err: null,
              status: { Ok: null },
            },
          ],
        },
      });
    }
    throw new Error(`Unexpected Solana RPC method: ${request.method}`);
  });

  await page.goto("/org/wallet/");
  await expect(page.getByRole("heading", { name: "Wallet", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Wallet", exact: true })).toBeVisible();
  await expect(page.getByText("Devnet · fake USDC", { exact: true })).toBeVisible();
  await expect(page.getByText("0 USDC", { exact: true }).first()).toBeVisible();
  const initialBalanceCalls = balanceCalls;
  await expect
    .poll(() => balanceCalls, { timeout: 7_000 })
    .toBeGreaterThan(initialBalanceCalls);
  await expect(page.getByRole("link", { name: "See usage" })).toHaveAttribute("href", /^\/me\/?$/);
  await expect(page.getByText("Counted by the gateway", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: /select wallet/i }).click();
  await expect(page.getByRole("button", { name: /Solflare/ })).toBeVisible();
  await page.getByRole("button", { name: /Phantom/ }).click();
  await page.getByRole("button", { name: /Connect$/ }).click();
  await expect(page.getByRole("button", { name: "Bind this wallet" })).toBeEnabled();
  await page.getByRole("button", { name: "Bind this wallet" }).click();
  await expect(page.getByText("This wallet is bound to your account.")).toBeVisible();
  await expect(page.getByText("10 USDC", { exact: true })).toBeVisible();
  await expect(page.getByText("12 USDC", { exact: true })).toBeVisible();
  expect(putBodies).toHaveLength(1);
  const put = putBodies[0] as { wallet?: string; signature?: string };
  expect(put.wallet).toBe(wallet);
  expect(Buffer.from(put.signature!, "base64")).toHaveLength(64);
  const signedMessage = await page.evaluate(() => {
    const bytes = (window as unknown as { __m10Message: number[] }).__m10Message;
    return new TextDecoder().decode(Uint8Array.from(bytes));
  });
  expect(signedMessage).toBe(CHALLENGE);

  await expect(page.locator("#topup-amount")).toHaveValue("10");
  await page.getByRole("button", { name: "Top up", exact: true }).click();
  await confirmationPending;
  const topUpLink = page.locator(`a[href="https://explorer.solana.com/tx/${topUpSignature}?cluster=devnet"]`);
  await expect(topUpLink).toBeVisible();
  await expect(topUpLink).toHaveText(topUpSignature);
  await expect(page.getByText("Waiting for the network", { exact: true })).toBeVisible();
  expect(topUpBodies).toEqual([{ amount_micros: 10_000_000, paying_wallet: wallet }]);
  releaseConfirmation();
  await expect(page.getByText("Top-up confirmed on Devnet.")).toBeVisible();
  await expect(page.getByText("20 USDC", { exact: true })).toBeVisible();
  const calls = await page.evaluate(
    () =>
      (window as unknown as {
        __m10Calls: {
          signMessage: number;
          signTransaction: number;
          signAndSendTransaction: number;
        };
      }).__m10Calls,
  );
  expect(calls).toEqual({
    signMessage: 1,
    signTransaction: 1,
    signAndSendTransaction: 1,
  });

  await page.getByRole("button", { name: "Withdraw what is left" }).click();
  const withdrawLink = page.locator(`a[href="https://explorer.solana.com/tx/${withdrawSignature}?cluster=devnet"]`);
  await expect(withdrawLink).toBeVisible();
  await expect(withdrawLink).toHaveText(withdrawSignature);
  await expect(page.getByText("20 USDC is returning to your bound wallet.")).toBeVisible();
  expect(withdrawBodies).toEqual([{}]);
  await expect(page.getByText("0 USDC", { exact: true }).first()).toBeVisible();
  await expect(page.getByLabel(/destination/i)).toHaveCount(0);
});
