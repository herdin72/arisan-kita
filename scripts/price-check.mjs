import { rpc, Contract, TransactionBuilder, Networks, Account, scValToNative, xdr } from '@stellar/stellar-sdk';
const server = new rpc.Server('https://soroban-testnet.stellar.org');
const src = new Account('GCPJZMBDPN4BB5PRXMINDJNQO6Q57FCR4ICOYUAFZRQOQVJFODUBQCGX', '0');
const O='CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63';
for (const s of ['USDC','XLM']) {
  const tx = new TransactionBuilder(src,{fee:'100',networkPassphrase:Networks.TESTNET}).addOperation(new Contract(O).call('lastprice', xdr.ScVal.scvVec([xdr.ScVal.scvSymbol('Other'),xdr.ScVal.scvSymbol(s)]))).setTimeout(30).build();
  const sim = await server.simulateTransaction(tx); const v = scValToNative(sim.result.retval);
  console.log(s, Number(v.price)/1e14, 'age_s', Math.floor(Date.now()/1000)-Number(v.timestamp));
}
