# The three differences from Bitcoin an integrator must know

QUBIQOIN is a UTXO chain with a Bitcoin-Core-style JSON-RPC, so most of an existing integration carries over: addresses, confirmations, a wallet daemon, `sendtoaddress`. Three things do not, and each breaks an assumption that is usually hard-coded.

## 1. Transactions are about 37 kB per input

A single-signer input is {{spec:auth_bytes}} bytes of key and signature material. An ordinary payment with one input and two outputs is 37,244 bytes. In Bitcoin the same payment is a few hundred bytes.

**What breaks:**

- **Fee logic.** A fee computed per byte is a hundred times larger per payment. Budget per input, not per transaction.
- **Limits you did not know you had.** Message queues, database columns, HTTP body limits and log lines that assume a transaction fits in a few kilobytes. A transaction can be up to {{spec:tx_bytes}} bytes, and a raw transaction in hexadecimal is twice that.
- **Consolidation.** A transaction holds at most 28 single-signer inputs. Sweeping ten thousand small deposits takes hundreds of transactions and real fees. Design deposits so that there are fewer, larger outputs, and consolidate when fees are low.
- **Throughput.** A block holds at most {{spec:max_auths_per_block}} authorizations. Batch withdrawals: outputs are 41 bytes each, so one transaction that pays a hundred users costs little more than one that pays a single user.

## 2. There is no coinbase transaction

Mining rewards are not transactions. Consensus creates reward outputs when an account is paid, and they have no transaction that a block explorer or an RPC call could return in the usual way.

**What breaks:**

- **Code that reads the first transaction of a block as the coinbase.** The first transaction of a QUBIQOIN block is an ordinary transaction, or the block has none.
- **Code that credits miners by parsing coinbase outputs.** Payouts are listed per block as reward outputs, with their own identifiers.
- **Maturity rules keyed to "coinbase".** Reward outputs mature after {{spec:maturity.mainnet}} blocks on mainnet. The API marks them, and a wallet daemon reports them as immature until then.
- **A deposit address that receives mining payouts.** It will show immature balance. Do not credit a customer before maturity.

## 3. Signing takes about two seconds per input

Producing the pair of signatures for one input was measured at about 1.7 seconds on a fast desktop core. Verifying takes a few milliseconds.

**What breaks:**

- **RPC timeouts.** `sendtoaddress` with ten inputs signs for about twenty seconds. A client that gives up after five reports a failure for a payment that is then sent. Raise the timeout, and make withdrawals idempotent on your side.
- **Hot wallet throughput.** Signing is the bottleneck, not the network. Fewer inputs per withdrawal means faster withdrawals, which is another reason to consolidate in quiet hours.
- **Hardware security modules.** A module must implement ML-DSA-87 and SLH-DSA-SHAKE-256s. Check that yours does before planning cold storage around it.

## What the guide in the repository says

The integration guide summarises the differences on one page:

{{include:docs/integration/exchanges.md#1. What is different from Bitcoin, in one page}}

## What stays the same

- A UTXO model: outputs, inputs, change.
- Addresses in Bech32m, with a prefix per network.
- Confirmations and reorganizations work as in any proof-of-work chain.
- JSON-RPC method names, parameter order and result fields follow Bitcoin Core wherever the meaning is the same.
- Amounts in JSON-RPC are decimal with eight fractional digits.

## Smaller differences worth a line

- **No transaction-level lock time or sequence numbers.** Time conditions are in policies.
- **No script.** `scriptPubKey.type` is `policy`, `name_commit`, `name` or `nulldata`.
- **Names.** The wallet daemon accepts a Q-ID name wherever it accepts an address and returns the address it resolved to. Store the address.
- **60-second blocks.** Ten times as many blocks per hour. Translate your confirmation counts; do not copy them.

## Related

- [Exchange integration guide]({{doc:exchanges}})
- [Amounts, precision and confirmations]({{doc:int-amounts}})
- [Sizes and measured costs]({{doc:pq-costs}})
