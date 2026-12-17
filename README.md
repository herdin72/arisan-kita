# ArisanKita — trustless arisan on Stellar

**ArisanKita** brings the Indonesian *arisan* (a rotating savings group) on-chain with **Soroban** smart contracts.
Built for the **Build Your Bridge** hackathon (Rise In × Stellar), **DeFi & Savings** track.

> Status: smart contracts working and deployed on **Stellar testnet**, plus a simple read-only
> web page ([`docs/index.html`](docs/index.html), live at https://herdin72.github.io/arisan-kita/)
> that shows the demo group’s live testnet state.
> Passkey login and transacting from the web UI are roadmap, not built yet.
>
> **Demo video (2:32, full cycle on testnet):** https://youtu.be/IdHczyyOeUQ

## The problem

Tens of millions of Indonesians join an arisan — with family, colleagues, neighbours or online WhatsApp groups.
Every member pays a fixed amount each period and one member takes the whole pot each round. It works on trust, and trust breaks:

- **"Bandar arisan kabur"** — the organiser holds everyone's money and disappears. Online arisan fraud is a recurring news story.
- **Members stop paying** after they already received the pot ("nunggak").
- **The draw ("kocok") can be rigged**, and the bookkeeping lives in a chat thread.

## The solution

A Soroban contract holds the money and enforces the rules. The organiser never touches the funds.

| Feature | How it works |
|---|---|
| Contribution in **Rupiah** | Each round's dues are fixed in IDR and paid in a Stellar token (USDC or XLM). The token amount is computed from oracle prices and locked when the round opens, with a staleness check. |
| **On-chain kocok** | The payout order is shuffled with the Soroban PRNG when the group starts, so nobody can rig it. |
| **Collateral** | Every member locks one round of dues when joining. If someone misses a payment, anyone can trigger the payout after the deadline and the missing share is taken from that member's collateral. |
| **On-chain reputation** | Defaults are recorded per member. |
| **No bandar** | Funds only move by contract rules: contribute → payout to the round winner → collateral returned after the last round. |
| **Passkey login** *(roadmap)* | Planned: members sign with fingerprint/face through a Passkey Kit smart wallet — no seed phrase, no browser extension. Not built yet; the web page labels it roadmap instead of faking a button. |

## Stellar ecosystem tools

- **Reflector oracle** — USD price of the payment token (USDC or XLM), from the Reflector testnet CEX/DEX feed `CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63`.
- **Passkey Kit** — biometric smart-wallet login, planned for the web app (roadmap, not integrated yet).

### Honest note about the IDR price

Reflector's FX feed on testnet **does not list IDR** (checked 5 Dec 2026: it has EUR, GBP, CHF, CAD, MXN, ARS, BRL, THB, XAU).
So ArisanKita uses a small **`idr-rate-adapter`** contract that exposes the **same SEP-40 interface** as Reflector (`lastprice`, `decimals`, `base`).
An updater posts the reference USD/IDR rate, and each update may move the price by at most **5%** to guard against mistakes or a compromised updater.
The arisan contract only depends on the SEP-40 interface, so the adapter can be swapped for Reflector FX as soon as IDR is listed — no contract change needed.

## Contracts

### `arisan-contract`
One contract instance = one arisan group.

- `__constructor(organizer, token, token_symbol, fx_oracle, price_oracle, members, contribution_idr, period, max_price_age)`
- `quote() -> i128` — token amount for one contribution right now
- `join(member)` — locks collateral
- `start()` — organiser only; requires everyone joined; draws the payout order on-chain
- `contribute(member)` — pay this round's dues
- `payout()` — anyone; when everyone paid, or after the deadline (missing shares covered from collateral)
- `withdraw_collateral(member)` — after the last round
- views: `config`, `status`, `order`, `round_info`, `collateral`, `defaults`

### `idr-rate-adapter`
SEP-40 compatible USD-per-IDR feed (14 decimals) with an authorised updater and a 5% max jump per update.

## Testnet deployment

Deployed 8 Dec 2026 with [`scripts/deploy-testnet.mjs`](scripts/deploy-testnet.mjs). Details in [`deployments/testnet.json`](deployments/testnet.json).

| Contract | Testnet ID |
|---|---|
| `idr-rate-adapter` | [`CACRJAIYEN6E6CEYRVKPLGVNDJMCU7HPE7SYPQXWI4QKG74SAR4PC6Z4`](https://stellar.expert/explorer/testnet/contract/CACRJAIYEN6E6CEYRVKPLGVNDJMCU7HPE7SYPQXWI4QKG74SAR4PC6Z4) |
| `arisan-contract` (first demo group: 3 members, Rp100.000/round, paid in XLM, 1-week rounds) | [`CAOK3IFC66P6RLKQZ7RESM7LMUTBBGAMEPC5KJRWVWFQD5HJJ2ZK5Q4Q`](https://stellar.expert/explorer/testnet/contract/CAOK3IFC66P6RLKQZ7RESM7LMUTBBGAMEPC5KJRWVWFQD5HJJ2ZK5Q4Q) |
| `arisan-contract` (completed demo group, 16 Dec 2026: full 3-round cycle, status `Done`) | [`CCRFOP4FDAVKXSNC3NY4IKL5JQ6JTUGNE53HNJM6OUBOSBXKG6PBAV25`](https://stellar.expert/explorer/testnet/contract/CCRFOP4FDAVKXSNC3NY4IKL5JQ6JTUGNE53HNJM6OUBOSBXKG6PBAV25) |

Right after deployment, `quote()` on the demo group returned `488587376` stroops (≈ 48.86 XLM for Rp100.000), reading the live Reflector XLM price and the adapter's IDR rate.
Note: the adapter's price is a manually posted reference rate; `quote()` rejects it once it is older than `max_price_age` (1 hour in the demo).

On 16 Dec 2026 a second demo group ran the **full cycle live on testnet** (3 members,
Rp100.000/round, 75-second rounds, ≈46.18 XLM per contribution): everyone joined with
collateral, the kocok order was drawn on-chain, round 1 paid out, in round 2 one member
skipped and the payout was covered from that member's collateral (default recorded
on-chain), round 3 completed with status `Done`, and the other members withdrew their
collateral in full. The demo video above shows this run.

## Web UI

[`docs/index.html`](docs/index.html) is a single static page (vanilla HTML/CSS/JS, no build step),
ready for GitHub Pages from the `docs/` folder. It explains the problem and the flow, and reads the
demo group’s state (`status`, `config`, `order`, per-member `collateral`, `quote`) live from the
Soroban testnet RPC using read-only simulation — nothing is signed or submitted.

Honesty rules built into the page:

- If the RPC or the Stellar SDK CDN is unreachable, it falls back to the 8 Dec 2026 deployment
  figures and labels them **historical**, never live.
- `quote()` rejects the manually posted IDR rate once it is older than one hour, so outside that
  window the page shows the historical deployment quote (≈ 48.86 XLM) and says why, including the
  last posted rate and date.
- Join/pay/create-group actions are disabled buttons labelled **roadmap**. The page does not
  pretend passkey login or in-page transactions exist.

To publish it: GitHub repo **Settings → Pages → Deploy from a branch → `main` / `docs`**, then the
page is served at `https://herdin72.github.io/arisan-kita/`. It also works opened as a local file,
except the live testnet read needs internet access.

## Build & test

Requirements: Rust (with the `wasm32v1-none` target) and [stellar-cli](https://developers.stellar.org/docs/tools/cli) (built and tested with v30.0.1, soroban-sdk 30).

```bash
cargo test                 # 11 tests: 10 arisan-contract + 1 idr-rate-adapter
stellar contract build     # -> target/wasm32v1-none/release/*.wasm
```

Tests use a mock Reflector oracle and a Stellar Asset Contract and cover: a full cycle where everyone pays, a default covered by collateral, a short pot when collateral is exhausted, paying in XLM via the Reflector XLM price, organiser auth, non-member / double-action guards, and stale or missing prices.

### Scripts (`scripts/`, Node 18+, `npm install`)
- `reflector-check.mjs` — read-only: lists the assets of a Reflector feed and checks for IDR.
- `price-check.mjs` — read-only: current USDC and XLM prices from Reflector testnet.
- `deploy-testnet.mjs` — deploys both contracts to testnet. The deployer secret is read from stdin: `stellar keys show <identity> | node scripts/deploy-testnet.mjs`.

## Roadmap (hackathon period, 8–20 Dec 2026)

- [x] Arisan contract + IDR adapter, tests
- [x] Testnet deployment
- [x] Simple web page (read-only): problem, flow, live demo-group state from testnet RPC, explorer links
- [ ] Web app transactions: create group, invite link, join/pay/payout from the UI
- [ ] Passkey Kit login with sponsored fees (members need no XLM)
- [ ] Factory contract so anyone can create a group from the web app
- [x] Demo video (https://youtu.be/IdHczyyOeUQ)

More design notes: [`docs/DESIGN.md`](docs/DESIGN.md).

## Author

Herdin Mursyidan ([@herdin72](https://github.com/herdin72)) — Indonesia.
