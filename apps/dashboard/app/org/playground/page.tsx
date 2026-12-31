"use client";

// Playground (PG1): a buyer sends one request to the gateway from the browser
// and sees the gateway count it. The key lives ONLY in this component's
// state and dies with the page or the Clear button (never storage or a log).

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { CheckCircle2, Eraser, KeyRound, Loader2, Send } from "lucide-react";
import { AppShell, PageHeader } from "@/components/app-shell";
import { Badge } from "@/components/ui/badge";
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
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import type { UsageEvent } from "@/lib/api";
import { formatMicroUsdExact, formatMicroUsdRaw, formatTokens } from "@/lib/format";
import {
  type ChatResult,
  awaitCountedRow,
  describeGatewayError,
  fetchModels,
  gatewayBaseUrl,
  maskKey,
  sendChat,
  usageIds,
} from "@/lib/playground";

const PROMPT_MAX = 4000;
const noopSubscribe = () => () => {};

type Counted =
  | { state: "idle" }
  | { state: "polling" }
  | { state: "counted"; row: UsageEvent }
  | { state: "missed" };

interface Answer {
  content: string;
  latencyMs: number;
  model: string;
}

export default function PlaygroundPage() {
  const baseUrl = useSyncExternalStore(noopSubscribe, gatewayBaseUrl, () => "");
  const [key, setKey] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [model, setModel] = useState("");
  const [loadingModels, setLoadingModels] = useState(false);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [prompt, setPrompt] = useState("");
  const [sending, setSending] = useState(false);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [sendError, setSendError] = useState<string | null>(null);
  const [counted, setCounted] = useState<Counted>({ state: "idle" });

  // A request or poll still in flight when the user navigates away must
  // not write into the unmounted page.
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  function changeKey(value: string) {
    setKey(value);
    // A model list belongs to the key that loaded it.
    setModels([]);
    setModel("");
    setModelsError(null);
  }

  function clearKey() {
    changeKey("");
    setPrompt("");
    setAnswer(null);
    setSendError(null);
    setCounted({ state: "idle" });
  }

  async function loadModels() {
    setLoadingModels(true);
    setModelsError(null);
    try {
      const list = await fetchModels(baseUrl, key);
      if (!alive.current) return;
      setModels(list);
      setModel((current) => (list.includes(current) ? current : (list[0] ?? "")));
    } catch (err) {
      if (alive.current) setModelsError(describeGatewayError(err));
    } finally {
      if (alive.current) setLoadingModels(false);
    }
  }

  async function send() {
    setSending(true);
    setSendError(null);
    setAnswer(null);
    setCounted({ state: "idle" });
    const keyPrefix = maskKey(key);
    const chosen = model;
    const known = await usageIds();
    const sentAt = Date.now();
    let result: ChatResult;
    try {
      result = await sendChat(baseUrl, key, chosen, prompt);
    } catch (err) {
      if (alive.current) {
        setSendError(describeGatewayError(err));
        setSending(false);
      }
      return;
    }
    if (!alive.current) return;
    setAnswer({ ...result, model: chosen });
    setSending(false);
    setCounted({ state: "polling" });
    const row = await awaitCountedRow(
      keyPrefix,
      chosen,
      known,
      sentAt,
      () => !alive.current,
    );
    if (!alive.current) return;
    setCounted(row ? { state: "counted", row } : { state: "missed" });
  }

  const canSend =
    !sending && key !== "" && model !== "" && prompt.trim() !== "";

  return (
    <AppShell>
      <PageHeader
        title="Playground"
        description="Send one request to the gateway exactly as your key would from any OpenAI-compatible client, then watch the gateway count it."
      />
      <p className="text-sm text-muted-foreground">
        Your key stays in this page&apos;s memory only: it is never saved in
        this browser, never written to a log, and it is cleared when you
        leave this page or press Clear.
      </p>

      <Card>
        <CardHeader>
          <CardTitle className="font-display text-base">Request</CardTitle>
          <CardDescription>
            The same fields any OpenAI-compatible client sends.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="space-y-2">
            <Label htmlFor="pg-base">Gateway base URL</Label>
            <Input id="pg-base" value={baseUrl} readOnly />
            <p className="text-xs text-muted-foreground">
              The gateway this dashboard is served from (read-only).
            </p>
          </div>

          <div className="space-y-2">
            <Label htmlFor="pg-key">Your API key</Label>
            <div className="flex gap-2">
              <Input
                id="pg-key"
                type="password"
                disabled={loadingModels || sending}
                autoComplete="off"
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
                placeholder="sk-pool-…"
                className="font-mono"
                value={key}
                onChange={(e) => changeKey(e.target.value)}
              />
              <Button
                variant="outline"
                className="whitespace-nowrap"
                onClick={loadModels}
                disabled={loadingModels || key === ""}
              >
                {loadingModels ? "Loading…" : "Load models"}
              </Button>
              <Button
                variant="ghost"
                className="whitespace-nowrap"
                onClick={clearKey}
                disabled={key === ""}
              >
                <Eraser aria-hidden />
                Clear
              </Button>
            </div>
            {models.length > 0 ? (
              <p className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
                <KeyRound className="size-3" aria-hidden />
                Using {maskKey(key)}
              </p>
            ) : null}
            {modelsError ? (
              <p role="alert" className="text-sm text-destructive">
                {modelsError}
              </p>
            ) : null}
          </div>

          <div className="space-y-2">
            <Label htmlFor="pg-model">Model</Label>
            <Select
              value={model}
              onValueChange={setModel}
              disabled={models.length === 0}
            >
              <SelectTrigger id="pg-model" className="w-full">
                <SelectValue
                  placeholder={
                    models.length === 0
                      ? "Load models with your key first"
                      : "Choose a model"
                  }
                />
              </SelectTrigger>
              <SelectContent>
                {models.map((id) => (
                  <SelectItem key={id} value={id}>
                    {id}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <Label htmlFor="pg-prompt">Prompt</Label>
              <span className="text-xs text-muted-foreground">
                {prompt.length} / {PROMPT_MAX}
              </span>
            </div>
            <Textarea
              id="pg-prompt"
              maxLength={PROMPT_MAX}
              placeholder="Ask something…"
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
            />
          </div>

          {sendError ? (
            <p role="alert" className="text-sm text-destructive">
              {sendError}
            </p>
          ) : null}

          <Button onClick={send} disabled={!canSend}>
            <Send aria-hidden />
            {sending ? "Sending…" : "Send"}
          </Button>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="font-display text-base">Answer</CardTitle>
          <CardDescription>
            {answer
              ? `${answer.model} · ${answer.latencyMs} ms`
              : "The model's reply appears here."}
          </CardDescription>
        </CardHeader>
        <CardContent>
          {answer ? (
            <p className="text-sm whitespace-pre-wrap">{answer.content}</p>
          ) : (
            <p className="text-sm text-muted-foreground">
              {sending ? "Waiting for the gateway…" : "No request yet."}
            </p>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="font-display text-base">Metering</CardTitle>
          <CardDescription>
            The newest usage row the gateway recorded for this key, read
            from your account&apos;s own records.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {counted.state === "idle" ? (
            <p className="text-sm text-muted-foreground">
              Send a request to see the gateway count it.
            </p>
          ) : null}
          {counted.state === "polling" ? (
            <p className="inline-flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="size-4 animate-spin" aria-hidden />
              Waiting for the usage row… (up to 10 s)
            </p>
          ) : null}
          {counted.state === "counted" ? (
            <div className="space-y-3">
              <p className="inline-flex items-center gap-2 text-sm font-medium text-emerald-600 dark:text-emerald-400">
                <CheckCircle2 className="size-4" aria-hidden />
                Counted by the gateway
              </p>
              <dl className="grid grid-cols-2 gap-4 sm:grid-cols-4">
                <div>
                  <dt className="text-xs text-muted-foreground">Prompt tokens</dt>
                  <dd className="font-mono text-lg">{formatTokens(counted.row.prompt_tokens)}</dd>
                </div>
                <div>
                  <dt className="text-xs text-muted-foreground">Completion tokens</dt>
                  <dd className="font-mono text-lg">{formatTokens(counted.row.completion_tokens)}</dd>
                </div>
                <div>
                  <dt className="text-xs text-muted-foreground">Cost</dt>
                  <dd className="font-mono text-lg" title={formatMicroUsdRaw(counted.row.cost_micros)}>
                    {formatMicroUsdExact(counted.row.cost_micros)}
                  </dd>
                </div>
                <div>
                  <dt className="text-xs text-muted-foreground">Gateway latency</dt>
                  <dd className="font-mono text-lg">{counted.row.latency_ms} ms</dd>
                </div>
              </dl>
              <div className="flex flex-wrap gap-2">
                <Badge variant="secondary">{counted.row.key_prefix}</Badge>
                <Badge variant="outline">{counted.row.status}</Badge>
              </div>
            </div>
          ) : null}
          {counted.state === "missed" ? (
            <p className="text-sm text-amber-600 dark:text-amber-400">
              No usage row appeared within 10 s. The request may have been
              refused before metering — see the error above, or My keys &
              usage.
            </p>
          ) : null}
        </CardContent>
      </Card>
    </AppShell>
  );
}
