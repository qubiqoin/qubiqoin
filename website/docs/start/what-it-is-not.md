# What QUBIQOIN is not

A project is easier to judge by what it refuses to be. Each line below is a deliberate limit, not a missing feature that is on its way.

## Not a privacy coin

QUBIQOIN is a transparent chain. Every amount and every address is public, permanently. There are no shielded transfers, no mixing and no hidden balances, and none are planned. If you need private payments, this is the wrong tool. See [the public ledger]({{doc:public-ledger}}).

## Not a platform

There are no tokens, no NFTs and no smart-contract platform. One coin exists: QBQ. Spending conditions are small typed policies: thresholds of signers, time locks and hash locks. A policy cannot loop, cannot read other outputs and cannot hold state. See [what QScript v1 deliberately cannot do]({{doc:c-limits}}).

## Not fast, and not small

Two post-quantum signatures make an ordinary single-signer authorization {{spec:auth_bytes}} bytes. A block of {{spec:block_bytes}} bytes holds at most {{spec:max_auths_per_block}} of them, once a minute. That is a small number of payments per second, and it will not become a large one without changing the rule that makes the coin quantum-resistant.

## Not proven safe forever

ML-DSA-87 and SLH-DSA-SHAKE-256s are NIST standards designed against the known quantum attacks. Neither is proven secure, and both are young. Requiring both narrows the risk. It does not remove it. See [honest claims]({{doc:pq-claims}}).

## Not audited

The protocol and the software are internally reviewed, not independently audited. No outside party has examined them. See [review status]({{doc:sec-review}}).

## Network status

{{#prelaunch}}The QUBIQOIN Network has not launched. No QBQ exists, nothing can be mined, bought or sold, and the consensus specification is a draft that is frozen only when the genesis block is built.{{/prelaunch}}{{#launched}}The network is running; its state is on the network page of qubiqoin.com.{{/launched}}

## Not an investment product

Nothing here promises a price, a listing or a return. [Exchanger]({{com}}/exchange/) displays locked quotes. Windows 1.3.16 blocks new market deposits. Existing deposits remain locked under their original terms. The [scheduled return]({{doc:wallet-handbook}}) requires a working wallet and network confirmation after maturity. Earlier reservations closed two matching listings without exchanging either asset. The earlier archive accepts only signed cancellations from participants. Swap contracts use test networks only. Mining earns QBQ according to the rules and the hashrate. The sites make no claim that mining covers its electricity costs.

## Not run by a company with a key

There is no admin key in consensus, no premine, no founder allocation and no developer tax. The one privileged key in the project signs software releases, and it cannot change what a valid block is. See [what the release key can and cannot do]({{doc:rel-key}}).

## Not a new invention from nothing

QUBIQOIN is derived from the open-source project Genoryn Krypton. Its proof of work, reward rules and emission schedule come from there; the signature scheme, the policy language and the networking were replaced or rewritten. See [derivation]({{doc:proj-derivation}}).
