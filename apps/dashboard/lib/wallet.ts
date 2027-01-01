const BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const MICROS = BigInt(1_000_000);

export function formatMicroUsdc(micros: number): string {
  if (!Number.isSafeInteger(micros)) return "—";
  const digits = BigInt(Math.abs(micros)).toString().padStart(7, "0");
  const whole = digits.slice(0, -6).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const fraction = digits.slice(-6).replace(/0+$/, "");
  return `${micros < 0 ? "-" : ""}${whole}${fraction ? `.${fraction}` : ""} USDC`;
}

export function parseUsdcMicros(input: string): number {
  const value = input.trim();
  if (!/^\d+(?:\.\d{0,6})?$/.test(value)) {
    throw new Error("Enter an amount with no more than six decimal places.");
  }
  const [whole, fraction = ""] = value.split(".");
  const micros =
    BigInt(whole) * MICROS + BigInt(fraction.padEnd(6, "0") || "0");
  if (micros <= BigInt(0)) throw new Error("Enter more than zero USDC.");
  if (micros > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw new Error("That amount is too large.");
  }
  return Number(micros);
}

export function bytesFromBase64(value: string): Uint8Array {
  const binary = atob(value);
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

export function base64FromBytes(bytes: Uint8Array): string {
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 32_768) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 32_768));
  }
  return btoa(binary);
}

export function base58FromBytes(bytes: Uint8Array): string {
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

export function devnetExplorerUrl(signature: string): string {
  return `https://explorer.solana.com/tx/${encodeURIComponent(signature)}?cluster=devnet`;
}
