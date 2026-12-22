---
title: A spend guard for prepaid AI capacity: what the CoinGecko API and Solana taught me
published: true
tags: solana, coingecko, rust, ai
cover_image: https://raw.githubusercontent.com/Phat1911/Tributary/main/landing/slides-sctv/architecture.png
---

*Long Tail Bonus Bounty entry: the build story of Tributary's spend guard, the new feature with which Tributary was submitted to the Long Tail's AI Agents track (CoinGecko × Superteam, December 2026). Code: [github.com/Phat1911/Tributary](https://github.com/Phat1911/Tributary); the README's sections "How the CoinGecko API is used" and "How Solana is used" describe it.*

I am a second-year IT student in Da Nang, and for the last two months I have been building [Tributary](https://github.com/Phat1911/Tributary) alone: a self-hosted gateway that gives a team one AI key each, and prepaid AI capacity held in a USDC escrow on Solana and paid to suppliers by rule. This article is about the smallest feature I shipped for the Long Tail hackathon, the [spend guard](https://github.com/Phat1911/Tributary#what-exists-today), and what building it taught me about choosing tools. The CoinGecko API is one piece of a larger stack, but it is the piece that keeps the money honest, so it is where the story starts.

## What I built

Tributary has two halves. The first is boring and useful: a Rust gateway that sits between a team and its AI providers. Every member gets a key with a budget that cannot be overspent, every request is metered to the micro-unit, and an append-only ledger records who spent what. No wallet is needed for that half.

The second half is where Solana comes in. A buyer prepays USDC into an escrow that only a program can move. At settlement the operator posts one Merkle root of the payouts, anyone who deposited can challenge it inside a window, and a root ruled false costs the operator its bond. That program has run on devnet since the start of November, upgraded through a multisig, and every receipt is public.

The problem I ran into is simple once you see it. The escrow holds USDC, and the books are kept in micro-USD. The whole system quietly assumes that one USDC is one dollar. On the day that stops being true, every prepayment and every payout is wrong, and nobody gets an error. So I built a guard: before the operator's prepay and settle commands build any instruction, they check the price of USDC and refuse when it is off its peg or when no fresh price is available.

## The tools, and why I chose them

### The CoinGecko API, used in the most boring way possible

I use one endpoint: `simple/price`, for `usd-coin` and `solana`, in USD. That is the whole of it. The interesting decisions were about how to hold the answer.

**Integers, never floats.** Prices are integers in parts per million: 999,646 means 0.999646 US dollars. This is not a style preference. The project has one rule about money: integer micro-units only, and a float anywhere near money is a security finding. A stablecoin's price is money, so it gets the same treatment. To make that work I had to ask CoinGecko for a fixed number of decimals. My first attempt asked for full precision and the answer could not be converted to an integer exactly, so the guard treated it as unavailable and refused everything.

**A cache with an expiry.** Prices are cached for 60 seconds and refused when older than 300 seconds. The cache exists for two reasons: the public tier rate-limits by IP, and a price is an observation with a timestamp, not a fact that stays true.

**Fail closed.** If the price is missing, stale, or off the peg by more than 0.5%, the command refuses. There is an override mode for emergencies, and every recorded operation carries the price, its time and its source, so an override leaves a trail. A threshold is not a promise, and 0.5% is a number I chose; it is in the README so that anyone can disagree with it in public.

**A descriptive User-Agent.** CoinGecko's public host requires one, and returns 403 without it. I know because the first version of my code did not send it.

### Solana and Anchor

I chose Solana because the escrow needs a program that no single key can move, and because the multisig and the block explorer give me receipts I can show a stranger. Anchor was the obvious tool: the program has 17 instructions, and the framework keeps the account constraints where a reader can see them. I do not claim Solana is the right chain for everything. It is the right one for the one thing I could not do off-chain: holding money that belongs to someone else.

### Rust

Rust was not a careful decision. It was the language Anchor uses, so I learned it on this project, six hundred commits in two months. I stayed for the integers: the compiler will not let a micro-dollar become a float on the way to the ledger.

### AI models, with one rule

The part that surprises people is how the code got written. I direct AI models from different labs through a written specification: one model writes the sentences as failing tests, another implements them to green, and a third attacks the result. The rule that has held since November is simple: the model that writes code never audits it. The settlement program has been through four adversarial rounds like that, and every finding is kept as a test with a number.

## Three bugs that only a live test found

The guard passed its unit tests. Then I ran it against the real API, and it failed three times, for three different reasons.

1. I asked for full precision. The real answer was too precise to be an exact integer, so my own code refused it as unavailable. I now ask for six decimals, which is what a USDC price can actually have.
2. I sent no User-Agent and got a 403. The mock server in my tests had never cared.
3. I sampled the clock before the network call, so a fast response looked older than it was and a slow one looked fresher.

None of these were logic errors. They were all assumptions about the real service that the mock had silently agreed with. The lesson is now a rule in the repository: every integration ships a live test that the session actually runs, with the date and the values it saw, before anyone calls it done.

## What I would tell someone building something similar

**Decide what failure means before you write the happy path.** For a price feed, "no data" has to be a refusal, not a zero or a cached guess from last week. I spent more time on the refusal path than on the request, and it was the right way round.

**Count in integers, and say what your tolerance is.** The conversion from a decimal price to parts per million forced me to think about precision, rounding and what "off the peg" means. Writing the tolerance down (0.5%) made it a decision someone can argue with instead of a number hiding in code.

**Test against the real thing, and keep the receipt.** A mock proves you agree with yourself. One real call per session found three bugs that the unit tests could not.

**Do not let the thing that writes your code grade it.** I write AI-assisted code, and I would not trust it without a separate model attacking it. In four rounds, the auditor found a real hole in my Merkle proofs that I had looked at a hundred times.

**When a rule protects against too little, ask what it protects against too much.** My first recount of tokens was a floor: it caught suppliers who under-reported. It took an auditor to point out that a supplier could over-report a billion prompt tokens and get paid. The fix was a ceiling. A floor without a ceiling is half a rule.

## What is still not done

I want to be honest about the edges. The guard sits in the operator's command-line tools, so it does not protect a buyer who prepays straight from a wallet; that is the next milestone. It is off-chain: the chain does not know the price, only that the operator checked it. And Tributary has one supplier and one customer so far, both me. The second trade, between two people who do not know each other, is the one that would prove any of this matters.

If you are building something with a stablecoin in it, check whether your code knows what a dollar is. Mine did not, and it took a hackathon to notice.

---

**Links**

- Repository and README: https://github.com/Phat1911/Tributary
- The spend guard in the code: `crates/price`
- Devnet receipts, every transaction: https://github.com/Phat1911/Tributary/blob/main/docs/devnet-m11.md
- Questions judges asked, and the answers: https://tributary-landing-woad.vercel.app/faq/
- A 95-second demo of a request metered and a settle run: https://youtu.be/PArKVs8KR2Y

_Built with the CoinGecko API and Solana, for the Long Tail hackathon._
