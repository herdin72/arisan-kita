// Read-only: simulate Reflector FX oracle calls on Stellar testnet.
import { rpc, Contract, TransactionBuilder, Networks, Account, nativeToScVal, scValToNative, xdr } from '@stellar/stellar-sdk';
const server = new rpc.Server('https://soroban-testnet.stellar.org');
const ORACLE = process.argv[2] || 'CCSSOHTBL3LEWUCBBEB5NJFC2OKFRC74OWEIJIZLRJBGAAU4VMU5NV4W';
const src = new Account('GCPJZMBDPN4BB5PRXMINDJNQO6Q57FCR4ICOYUAFZRQOQVJFODUBQCGX', '0');
async function call(fn, ...args) {
  const tx = new TransactionBuilder(src, { fee: '100', networkPassphrase: Networks.TESTNET })
    .addOperation(new Contract(ORACLE).call(fn, ...args)).setTimeout(30).build();
  const sim = await server.simulateTransaction(tx);
  if (sim.error) return 'ERR ' + sim.error.slice(0, 200);
  return scValToNative(sim.result.retval);
}
const other = s => xdr.ScVal.scvVec([xdr.ScVal.scvSymbol('Other'), xdr.ScVal.scvSymbol(s)]);
const j = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x);
console.log('decimals', j(await call('decimals')));
console.log('base', j(await call('base')));
const assets = await call('assets'); console.log('assets', j(assets));
console.log('IDR', j(await call('lastprice', other('IDR'))));
console.log('now', Math.floor(Date.now()/1000));
