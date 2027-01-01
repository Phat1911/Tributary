# Chain-door HTTP protocol (M10, devnet only)

The sidecar listens on loopback and requires `Authorization: Bearer <CHAIN_DOOR_TOKEN>` on every request. The gateway sets `CHAIN_DOOR_URL` to its loopback base URL and `CHAIN_DOOR_TOKEN` to the same token. Neither value is logged. All amounts are integer micro-USDC; on devnet one micro-USDC is one USDC base unit at the accepted 0.5% spend-guard drift. The sidecar and its RPC configuration must target Solana devnet and fake USDC, never mainnet.

JSON requests use `Content-Type: application/json`. A successful response is HTTP 200 with the JSON shown below. A refused operation is 4xx with `{"error":"<ProgramErrorName>"}`; malformed success responses, transport failures, and timeouts are errors, never a zero balance or a successful signature. The client timeout is five seconds.

| Request | Success response |
|---|---|
| `GET /prepaid?renter=<base58>` | `{"amount_micros": n}` for the confirmed `[prepaid, renter]` record, or `{"amount_micros": null}` when no record exists |
| `POST /sign-prepay` with `{"renter":"<base58>","renter_key":"<base58>","amount_micros":n}` | `{"transaction":"<base64 partially signed transaction>","backend_signature":"<base64 backend signature>"}`; the sidecar must refuse unless `renter == renter_key` and `amount_micros > 0` |
| `POST /refund` with `{"renter":"<base58>","destination":"<base58>","amount_micros":n}` | `{"signature":"<base58 transaction signature>"}` after the assisted `refund_renter` is sent; the sidecar must require `destination == renter` |
| `POST /verify-signature` with `{"wallet":"<base58>","message":"<challenge text>","signature":"<wallet signature>"}` | `{"valid":true}` or `{"valid":false}` |

The prepay response is not confirmation: the wallet still signs and broadcasts the partially signed transaction. The reader exposes only confirmed records. A sent refund likewise becomes visible through `/prepaid` only after confirmation.
