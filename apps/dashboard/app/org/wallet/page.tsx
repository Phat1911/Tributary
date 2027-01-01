"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { useConnection, useWallet } from "@solana/wallet-adapter-react";
import { WalletMultiButton } from "@solana/wallet-adapter-react-ui";
import { Transaction } from "@solana/web3.js";
import { AppShell, PageHeader } from "@/components/app-shell";
import { CardsSkeleton, ErrorState } from "@/components/data-state";
import { SolanaProvider, SOLANA_CLUSTER } from "@/components/solana-provider";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  api,
  ApiError,
  type WalletBalance,
  type WalletChallenge,
  type WalletTopUp,
  type WalletWithdrawal,
} from "@/lib/api";
import { useApi } from "@/lib/use-api";
import {
  base58FromBytes,
  base64FromBytes,
  bytesFromBase64,
  devnetExplorerUrl,
  formatMicroUsdc,
  parseUsdcMicros,
} from "@/lib/wallet";

interface TopUpState {
  wallet: string;
  signature: string | null;
  waiting: boolean;
  confirmed: boolean;
  error: string | null;
}

interface WithdrawalState {
  wallet: string;
  signature: string;
  amountMicros: number;
}

function ExplorerSignature({ signature }: { signature: string }) {
  return (
    <a
      href={devnetExplorerUrl(signature)}
      target="_blank"
      rel="noreferrer"
      className="break-all font-mono text-xs text-primary hover:underline"
    >
      {signature}
    </a>
  );
}

function WalletScreen() {
  const { connection } = useConnection();
  const {
    publicKey,
    signMessage,
    signTransaction,
    sendTransaction,
  } = useWallet();
  const balance = useApi<WalletBalance>("/me/balance");
  const [amount, setAmount] = useState("10");
  const [busy, setBusy] = useState<"bind" | "topup" | "withdraw" | null>(null);
  const [bindOutcome, setBindOutcome] = useState<{
    wallet: string;
    message: string;
    error: boolean;
  } | null>(null);
  const [topUp, setTopUp] = useState<TopUpState | null>(null);
  const [withdrawal, setWithdrawal] = useState<WithdrawalState | null>(null);
  const [withdrawError, setWithdrawError] = useState<string | null>(null);

  useEffect(() => {
    const timer = setInterval(balance.reload, 5_000);
    return () => clearInterval(timer);
  }, [balance.reload]);

  const walletAddress = publicKey?.toBase58() ?? null;
  const boundToThisWallet =
    walletAddress !== null && balance.data?.wallet === walletAddress;
  const activeBindOutcome =
    bindOutcome?.wallet === walletAddress ? bindOutcome : null;
  const activeTopUp = topUp?.wallet === walletAddress ? topUp : null;
  const activeWithdrawal =
    withdrawal?.wallet === walletAddress ? withdrawal : null;

  async function bind() {
    if (!publicKey || !signMessage) return;
    const wallet = publicKey.toBase58();
    setBusy("bind");
    setBindOutcome(null);
    try {
      const challenge = await api.get<WalletChallenge>("/me/wallet/challenge");
      const signature = await signMessage(
        new TextEncoder().encode(challenge.message),
      );
      await api.put("/me/wallet", {
        wallet,
        signature: base64FromBytes(signature),
      });
      setBindOutcome({
        wallet,
        message: "This wallet is bound to your account.",
        error: false,
      });
      balance.reload();
    } catch (error) {
      setBindOutcome({
        wallet,
        message:
          error instanceof ApiError && error.status === 400
            ? "That signature does not belong to this wallet."
            : error instanceof Error
              ? error.message
              : "The wallet could not be bound.",
        error: true,
      });
    } finally {
      setBusy(null);
    }
  }

  async function topUpBalance() {
    if (!publicKey || !signTransaction || !boundToThisWallet) return;
    const wallet = publicKey.toBase58();
    setBusy("topup");
    setTopUp({
      wallet,
      signature: null,
      waiting: false,
      confirmed: false,
      error: null,
    });
    try {
      const amountMicros = parseUsdcMicros(amount);
      const prepared = await api.post<WalletTopUp>("/me/wallet/topups", {
        amount_micros: amountMicros,
        paying_wallet: wallet,
      });
      const transaction = Transaction.from(bytesFromBase64(prepared.transaction));
      const signed = await signTransaction(transaction);
      if (signed.signatures.some((entry) => entry.signature === null)) {
        throw new Error("The wallet did not sign every required signature.");
      }
      const signatureBytes = signed.signatures[0]?.signature;
      if (!signatureBytes) throw new Error("The wallet did not sign the top-up.");
      const expectedSignature = base58FromBytes(signatureBytes);
      setTopUp({
        wallet,
        signature: expectedSignature,
        waiting: true,
        confirmed: false,
        error: null,
      });
      const signature = await sendTransaction(signed, connection, {
        preflightCommitment: "confirmed",
      });
      if (signature !== expectedSignature) {
        throw new Error("The network returned a different transaction signature.");
      }
      const confirmation = await connection.confirmTransaction(
        signature,
        "confirmed",
      );
      if (confirmation.value.err) {
        throw new Error("The network could not confirm this top-up.");
      }
      setTopUp({
        wallet,
        signature,
        waiting: false,
        confirmed: true,
        error: null,
      });
      balance.reload();
    } catch (error) {
      setTopUp((current) => ({
        wallet,
        signature: current?.signature ?? null,
        waiting: false,
        confirmed: false,
        error:
          error instanceof Error ? error.message : "The top-up did not complete.",
      }));
    } finally {
      setBusy(null);
    }
  }

  async function withdraw() {
    if (!publicKey || !boundToThisWallet) return;
    const wallet = publicKey.toBase58();
    setBusy("withdraw");
    setWithdrawal(null);
    setWithdrawError(null);
    try {
      const result = await api.post<WalletWithdrawal>("/me/wallet/withdraw", {});
      setWithdrawal({
        wallet,
        signature: result.signature,
        amountMicros: result.amount_micros,
      });
      balance.reload();
    } catch (error) {
      setWithdrawError(
        error instanceof Error ? error.message : "The withdrawal did not complete.",
      );
    } finally {
      setBusy(null);
    }
  }

  return (
    <>
      <PageHeader
        title="Wallet"
        description={`${SOLANA_CLUSTER === "devnet" ? "Devnet" : SOLANA_CLUSTER} · fake USDC`}
      />

      <Card>
        <CardHeader>
          <CardTitle className="font-display text-base">Connect</CardTitle>
          <CardDescription>
            Use Phantom or Solflare. Your wallet keeps its keys.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <WalletMultiButton />
          {walletAddress ? (
            <p className="break-all font-mono text-xs text-muted-foreground">
              {walletAddress}
            </p>
          ) : null}
          <div>
            <Button
              onClick={bind}
              disabled={!publicKey || !signMessage || busy !== null}
            >
              {busy === "bind" ? "Binding…" : "Bind this wallet"}
            </Button>
          </div>
          {activeBindOutcome ? (
            <p
              role={activeBindOutcome.error ? "alert" : "status"}
              className={`text-sm ${activeBindOutcome.error ? "text-destructive" : "text-emerald-600 dark:text-emerald-400"}`}
            >
              {activeBindOutcome.message}
            </p>
          ) : null}
          {balance.data?.wallet && !boundToThisWallet ? (
            <p className="text-sm text-amber-600 dark:text-amber-400">
              Your account is bound to a different wallet. Bind this one to continue.
            </p>
          ) : null}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="font-display text-base">Balance</CardTitle>
          <CardDescription>
            Refreshes every five seconds while this page is open.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {balance.loading && !balance.data ? (
            <CardsSkeleton />
          ) : balance.error && !balance.data ? (
            <ErrorState message={balance.error.message} onRetry={balance.reload} />
          ) : balance.data ? (
            <dl className="grid gap-4 sm:grid-cols-3">
              <div>
                <dt className="text-xs text-muted-foreground">On chain</dt>
                <dd className="mt-1 font-display text-xl font-semibold">
                  {formatMicroUsdc(balance.data.on_chain_micros)}
                </dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">
                  Counted by the gateway
                </dt>
                <dd className="mt-1 font-display text-xl font-semibold">
                  {formatMicroUsdc(balance.data.spent_micros)}
                </dd>
                <dd className="mt-1 text-xs text-muted-foreground">
                  Spent · <Link href="/me" className="text-primary hover:underline">See usage</Link>
                </dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">Spendable</dt>
                <dd className="mt-1 font-display text-xl font-semibold">
                  {formatMicroUsdc(balance.data.spendable_micros)}
                </dd>
              </div>
            </dl>
          ) : null}
        </CardContent>
      </Card>

      <div className="grid gap-6 md:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="font-display text-base">Top up</CardTitle>
            <CardDescription>
              Pay from the bound wallet into the escrow.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="space-y-2">
              <Label htmlFor="topup-amount">Amount in USDC</Label>
              <Input
                id="topup-amount"
                inputMode="decimal"
                value={amount}
                onChange={(event) => setAmount(event.target.value)}
                disabled={busy !== null}
              />
            </div>
            <Button
              onClick={topUpBalance}
              disabled={!boundToThisWallet || !signTransaction || busy !== null}
            >
              {busy === "topup" ? "Topping up…" : "Top up"}
            </Button>
            <div aria-live="polite" className="space-y-2">
              {activeTopUp?.signature ? (
                <ExplorerSignature signature={activeTopUp.signature} />
              ) : null}
              {activeTopUp?.waiting ? (
                <p className="text-sm text-muted-foreground">Waiting for the network</p>
              ) : null}
              {activeTopUp?.confirmed ? (
                <p className="text-sm text-emerald-600 dark:text-emerald-400">
                  Top-up confirmed on Devnet.
                </p>
              ) : null}
              {activeTopUp?.error ? (
                <p role="alert" className="text-sm text-destructive">
                  {activeTopUp.error}
                </p>
              ) : null}
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="font-display text-base">Withdraw</CardTitle>
            <CardDescription>
              Money returns only to your bound wallet. No other address is accepted.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <Button
              variant="outline"
              onClick={withdraw}
              disabled={!boundToThisWallet || busy !== null}
            >
              {busy === "withdraw" ? "Withdrawing…" : "Withdraw what is left"}
            </Button>
            {activeWithdrawal ? (
              <div className="space-y-2" aria-live="polite">
                <p className="text-sm">
                  {formatMicroUsdc(activeWithdrawal.amountMicros)} is returning to your bound wallet.
                </p>
                <ExplorerSignature signature={activeWithdrawal.signature} />
              </div>
            ) : null}
            {withdrawError ? (
              <p role="alert" className="text-sm text-destructive">
                {withdrawError}
              </p>
            ) : null}
          </CardContent>
        </Card>
      </div>
    </>
  );
}

export default function WalletPage() {
  return (
    <SolanaProvider>
      <AppShell>
        <WalletScreen />
      </AppShell>
    </SolanaProvider>
  );
}
