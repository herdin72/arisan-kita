// Deploy ArisanKita contracts to Stellar TESTNET with the JS SDK.
// (The stellar CLI's RPC calls fail behind some proxies; this script is the workaround.)
//
// Usage (secret key is read from stdin, never from argv/env/files):
//   stellar keys show <testnet-identity> | node scripts/deploy-testnet.mjs
//
// Deploys:
//   1. idr-rate-adapter  (updater = deployer, initial price = USD per 1 IDR, 14 decimals)
//   2. arisan-contract   demo group: pays in native XLM (Stellar Asset Contract),
//      Reflector testnet CEX/DEX feed for XLM/USD, the adapter above for IDR/USD.
import { readFileSync, writeFileSync } from 'node:fs';
import { rpc, Keypair, Networks, Operation, TransactionBuilder, Address, Asset, nativeToScVal, xdr, StrKey } from '@stellar/stellar-sdk';
import { randomBytes } from 'node:crypto';

const RPC = 'https://soroban-testnet.stellar.org';
const REFLECTOR_CEX_DEX = 'CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63';
const WASM_DIR = new URL('../target/wasm32v1-none/release/', import.meta.url);
const server = new rpc.Server(RPC);
const passphrase = Networks.TESTNET;

const secret = readFileSync(0, 'utf8').trim();
const kp = Keypair.fromSecret(secret);
const me = kp.publicKey();

async function send(op) {
  const acct = await server.getAccount(me);
  let tx = new TransactionBuilder(acct, { fee: '1000000', networkPassphrase: passphrase })
    .addOperation(op).setTimeout(120).build();
  tx = await server.prepareTransaction(tx);
  tx.sign(kp);
  const res = await server.sendTransaction(tx);
  if (res.status === 'ERROR') throw new Error('send failed: ' + JSON.stringify(res.errorResult));
  for (let i = 0; i < 40; i++) {
    const r = await server.getTransaction(res.hash);
    if (r.status === 'SUCCESS') return { hash: res.hash, r };
    if (r.status === 'FAILED') throw new Error('tx failed ' + res.hash);
    await new Promise(s => setTimeout(s, 1500));
  }
  throw new Error('timeout ' + res.hash);
}

async function upload(name) {
  const wasm = readFileSync(new URL(name, WASM_DIR));
  const { hash, r } = await send(Operation.uploadContractWasm({ wasm }));
  const wasmHash = r.returnValue.bytes();
  console.log(`uploaded ${name} wasm=${wasmHash.toString('hex')} tx=${hash}`);
  return wasmHash;
}

async function create(wasmHash, args) {
  const { hash, r } = await send(Operation.createCustomContract({
    address: new Address(me), wasmHash, salt: randomBytes(32), constructorArgs: args,
  }));
  const id = Address.fromScVal(r.returnValue).toString();
  console.log(`created ${id} tx=${hash}`);
  return { id, hash };
}

const out = { network: 'testnet', deployer: me, deployedAt: new Date().toISOString() };

// 1. IDR adapter. USD per 1 IDR ~ 1/16,600 = 0.0000602 -> 14 decimals = 6_020_000_000
const adapterWasm = await upload('idr_rate_adapter.wasm');
const initialPrice = 6_020_000_000n;
const adapter = await create(adapterWasm, [new Address(me).toScVal(), nativeToScVal(initialPrice, { type: 'i128' })]);
out.idrRateAdapter = { ...adapter, wasmHash: adapterWasm.toString('hex'), initialPrice: initialPrice.toString() };

// 2. ArisanKita demo group (3 members: deployer + 2 fresh testnet addresses)
const arisanWasm = await upload('arisan_contract.wasm');
const xlmSac = Asset.native().contractId(passphrase);
const m2 = Keypair.random().publicKey();
const m3 = Keypair.random().publicKey();
const members = xdr.ScVal.scvVec([me, m2, m3].map(a => new Address(a).toScVal()));
const arisan = await create(arisanWasm, [
  new Address(me).toScVal(),                       // organizer
  new Address(xlmSac).toScVal(),                    // token (native XLM SAC)
  xdr.ScVal.scvSymbol('XLM'),                       // Reflector symbol
  new Address(adapter.id).toScVal(),                // fx_oracle (IDR)
  new Address(REFLECTOR_CEX_DEX).toScVal(),         // price_oracle (XLM)
  members,
  nativeToScVal(100000n, { type: 'i128' }),         // Rp100.000 per round
  nativeToScVal(7n * 24n * 3600n, { type: 'u64' }), // 1 week
  nativeToScVal(3600n, { type: 'u64' }),            // max price age 1h
]);
out.arisanDemo = { ...arisan, wasmHash: arisanWasm.toString('hex'), token: xlmSac, members: [me, m2, m3], contributionIdr: 100000 };

writeFileSync(new URL('../deployments/testnet.json', import.meta.url), JSON.stringify(out, null, 2) + '\n');
console.log(JSON.stringify(out, null, 2));
