# The public ledger

QUBIQOIN keeps one public ledger of unspent outputs. Anyone can read all of it, and that is a property the design relies on, not a side effect.

## What everyone can see

- Every transaction: which outputs it spends and which it creates.
- Every amount, in qubit. One QBQ is {{spec:qubit_per_qbq}} qubit.
- Every address that received coins, and when it spent them.
- Every reward payout, and to which address consensus paid it.
- Every Q-ID name: its owner commitment, the address it resolves to and its expiry height.
- Every DATA output: up to {{spec:data_bytes}} bytes that the sender chose to publish.

Open [QBQ Explorer]({{com}}/explorer/) and enter a block height, hash, transaction ID, address or Q-ID name. Press **/** to focus the search box. The explorer reads public records. Never enter a recovery phrase or private key.

## Read the miner rankings

The overview shows the five payout addresses that found the most blocks among the latest 100. Open [Top miners]({{com}}/explorer/#/miners) to see all addresses in the last 25, 100 or 200 blocks. A young chain may have fewer blocks. The count excludes genesis.

**Block share** divides the number of blocks each address found by the number in the selected window. For example, 3 of 25 blocks gives 12%. When counts tie, the address with the newest block appears first. **Last seen** links to that block. Choose an address to inspect its mining account.

One operator may use several addresses, and several miners may share an address. A block can also record work from miners other than the one that found its header. To understand payouts, follow [a mining credit from share to maturity]({{doc:visual-mining}}).

## What that buys

**The supply can be checked by addition.** Because amounts are plain numbers, every DNA adds them up: coins in existence plus the reward pool plus unpaid credits must equal everything issued so far. A DNA refuses a block that breaks this sum, and anyone can repeat the check. See [the supply invariant]({{doc:money-invariant}}).

**Nothing has to be taken on trust.** There is no proof system whose soundness a user must believe in order to know that no coins were created in secret.

**Payments are provable.** A payer can point to a transaction, and the recipient or a third party can verify it against the chain.

## What it costs

**No financial privacy.** Addresses are pseudonyms, not anonymity. Once an address is linked to a person, by an exchange, a shop or a careless post, its whole history and its balance are linked too, backwards and forwards in time.

**Linking is easier than it looks.** Spending several outputs in one transaction shows that one party controlled them. Change outputs, timing and amounts give more hints. Reusing an address makes it trivial.

**It is permanent.** What is written to the chain cannot be removed by anyone.

## Sensible habits

- Use a new address for each incoming payment. A wallet derives as many as needed from one recovery phrase.
- Do not publish an address next to your name unless you mean to publish its history.
- Treat a DATA output as a public notice board. Never put personal data in one.
- Remember that a Q-ID name is public by design: it exists so that people can find the address behind it.

## What the network layer adds, and what it does not

The ledger is public, but the network does not publish who runs which DNA. No IP address appears in the DNA Map or in the public API. That protects operators from being listed. It does not hide a transaction's content, and the peers a DNA connects to still see its address. See [what peers can still see]({{doc:dna-privacy}}).
