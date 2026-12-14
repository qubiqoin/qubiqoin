# Template: single owner

The ordinary wallet address. One person, one key bundle, no conditions. Almost every output on the chain will be of this kind.

{{diagram:single-owner}}

## Exact policy

```
Policy  = version 1 || n_branches 1 || Branch
Branch  = flags 0x00 || k 1 || n 1 || key_id
```

One branch, a threshold of 1 of 1, no locks. The policy is 37 bytes. Its descriptor is `single(K)`, where `K` is the owner's key id: the hash of the complete key bundle.

## Spend paths

| Path | Needs | Available |
|---|---|---|
| Owner | Both signatures of the owner's key bundle | At any time |

There is one path. If the owner's keys are lost, nothing else can spend the output.

## Sizes and fees

| | Bytes |
|---|---:|
| Policy | 37 |
| Witness of one input | 37,120 |
| A payment with one input and two outputs | 37,244 |
| Each additional input | 37,156 |

The inputs account for most of the signed bytes. For the 37,244-byte payment above, Economy costs 38 qubits, Standard costs 373 and Compatible costs 37,244. Each fee rounds up to a whole qubit. The two lower rates require upgraded relays and miners with room in the queue. See [how to compare payment fees]({{doc:wallet-handbook}}).

Signing takes about two seconds per input on a desktop processor.

## What to back up

**The recovery phrase, once.** It restores the keys and every single-owner output of every address derived from it. Nothing else is needed for this template: the wallet finds its own addresses again by deriving them.

- Write it on paper. Do not photograph it, do not store it in a cloud note, do not type it into a website.
- If the wallet uses an extra passphrase, the phrase alone restores nothing. Both are needed.

## Failure cases

- **Lost phrase and lost device.** The coins are unspendable, permanently. No DNA and no maintainer can help. DNA is what QUBIQOIN Network calls a node.
- **Phrase seen by someone else.** They can spend everything, immediately. Move the coins to a wallet with a new phrase before they do.
- **Many small outputs.** Each one costs a full authorization to spend. An address that received a thousand tiny payments needs a thousand inputs of 37 kB to empty, spread over many transactions of at most 28 inputs. Dust can cost more to spend than it holds.
- **Address reuse.** After the first spend the key bundle is public. See [addresses]({{doc:tx-addresses}}).
- **Wrong network.** A testnet address is not a mainnet address. Wallets refuse the mismatch.

## When to use something else

- Two or more people must agree, or you want a second device to confirm: [multisig]({{doc:c-multisig}}).
- Coins should be untouchable until a date: [timelocked savings]({{doc:c-timelock}}).
- Someone should be able to recover the coins if you cannot: [inheritance]({{doc:c-inheritance}}).

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [Wallet keys]({{doc:spec-wallet-keys}})
