# ArisanKita — design notes

## Problem
Arisan is an Indonesian rotating savings group: every member pays a fixed amount each period and one member takes the whole pot each round; the order is drawn by "kocok". It is used by families, offices, neighbourhood groups (RT/RW) and online WhatsApp groups.

Pain points:
- "Bandar arisan kabur" — the organiser holds everyone's money and disappears.
- Members who already got the pot stop paying ("nunggak").
- The draw can be rigged by the organiser; bookkeeping lives in a chat.

## Solution
A Soroban contract holds the money and enforces the rules; the organiser never touches funds.
- Contribution fixed in **Rupiah**, paid in **USDC or XLM** on Stellar. Token price from **Reflector**; IDR rate from a SEP-40 IDR feed (own adapter, since Reflector FX lacks IDR). Rate locked per round and staleness-checked.
- **On-chain kocok**: payout order drawn by the Soroban PRNG at start.
- **Collateral** = one contribution, locked on join; covers a missed payment after the deadline; defaults recorded on-chain (reputation).
- **Passkey login (Passkey Kit smart wallet)**: members sign with fingerprint/face — no seed phrase, no extension; fees sponsored by a relayer so members need no XLM.

## Ecosystem tools
| Tool | Use | Notes |
|---|---|---|
| Reflector oracle | token price (USDC/XLM in USD) | testnet CEX/DEX feed `CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63`, updates every ~5 min |
| IDR price | USD per IDR | Reflector testnet FX feed does **not** list IDR (checked 5 Dec 2026) → `idr-rate-adapter` with the same SEP-40 `lastprice/decimals` interface; updater posts the reference rate, max 5% jump per update; swap to Reflector FX when IDR is listed |
| Passkey Kit | smart wallet, biometric login | open source (kalepail/passkey-kit); fee relay via a testnet relayer or our own sponsor key (fee-bump) |

## Contract flow
1. Organiser deploys a group with members, Rupiah amount, round length, token and oracles.
2. Each member calls `join` → locks one round of collateral (token amount from `quote()`).
3. Organiser calls `start` → PRNG shuffles the payout order; round 1 opens with the rate locked.
4. Members call `contribute`.
5. Anyone calls `payout` once all paid, or after the deadline (missing shares come from the defaulter's collateral; if collateral is gone, the pot is short and the default is still recorded).
6. Repeat for each round; after the last round members call `withdraw_collateral`.

## Frontend plan
Vite + TypeScript, Indonesian UI, mobile-first:
1. "Masuk pakai sidik jari" → Passkey Kit creates a smart wallet (C… address).
2. Create arisan: name, members (invite link), Rupiah per round, round length.
3. Group page: status, kocok order, who paid this round, countdown, "Bayar Rp100.000 (≈ x USDC)" button, payout button.
4. Testnet faucet helper for the demo.
Hosted as a static site (GitHub Pages).

Later: factory contract so anyone can create groups from the web app; event indexing for the UI; optional single-member goal-savings mode.
