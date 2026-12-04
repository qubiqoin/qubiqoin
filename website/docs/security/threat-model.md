# Threat model summary

A threat model names who might attack, what they want, and what stands in their way. This summary goes through the attackers one at a time and says for each what exists as a defence and where the gap is. DNA is what QUBIQOIN Network calls a node.

## What is worth protecting

| Asset | Held by | Lost if |
|---|---|---|
| Coins | Whoever can satisfy an output's policy | Keys are stolen, or a spend is forged |
| The supply | The consensus rules | Coins are created outside the schedule |
| The history | Accumulated proof of work | The chain is rewritten |
| Names | The owner's policy | The owner's keys are stolen, or the name lapses |
| A user's machine | The user | Malicious software is installed |
| Reachability | Every DNA | A DNA is isolated from the honest network |

## Someone who wants to forge a spend

**Wants:** to move coins without the keys.
**Stands in the way:** PQ-DUAL-v1. Both an ML-DSA-87 and an SLH-DSA-SHAKE-256s signature must verify over a message bound to the network, the transaction, the spent outputs, the branch and the complete key bundle.
**Gap:** a break of both algorithms, or a flaw in an implementation. Not independently audited. See [what PQ-DUAL does not protect]({{doc:pq-limits}}).

## Someone with a quantum computer

**Wants:** to derive private keys from public keys.
**Stands in the way:** neither signature algorithm is known to be vulnerable to quantum attacks, and they rest on different mathematics. Keys are hidden behind a hash until an address is first spent from.
**Gap:** "not known to be vulnerable" is not a proof. See [honest claims]({{doc:pq-claims}}).

## Someone who wants to create coins

**Wants:** inflation that nobody notices.
**Stands in the way:** amounts are public integers, and every Full DNA checks the supply invariant after every block before it commits the block.
**Gap:** a Light DNA does not check it and relies on the most-work chain. See [the supply invariant]({{doc:money-invariant}}).

## A miner with a large share of the hashrate

**Wants:** to reverse payments, censor transactions, or take more than its share of rewards.
**Stands in the way:** the cost of out-mining everyone else, and for rewards the rule that every DNA recomputes credits and payouts.
**Gap:** this is the largest open item.

- With a majority of the hashrate, payments can be reversed. That is true of every proof-of-work chain, and a new chain mined on rentable general-purpose hardware is more exposed than an old one.
- **The reward rule is not strategy-proof.** With the share inclusion window of {{spec:share_window}} blocks, the best share-timing strategy found in simulation earns about {{spec:measured_timing_pct}} percent more than its share (a lower bound, not measured on a live network), and a miner with 45 percent of the hashrate can make about 5 percent of the other miners' shares expire by leaving them out of its blocks. The upstream {{spec:share_window_upstream}}-block window allowed about {{spec:measured_timing_upstream_pct}} percent and let a large miner empty the pool in one block. See [measured reward economics]({{doc:mining-economics}}).

## Someone who controls your network connection

**Wants:** to isolate your DNA and show it a false chain, or to learn what you do.
**Stands in the way:** outbound connections the DNA chooses itself, a peer book that prefers peers it has verified, a limit per network group, partition detection, and encrypted transport.
**Gap:** the transport is not authenticated; an attacker on the path can delay or drop traffic, and can keep a DNA isolated while they control the path. Peers see your address. Tor support is planned and not built. See [partition detection]({{doc:dna-partitions}}) and [what peers can still see]({{doc:dna-privacy}}).

## Someone who floods the network

**Wants:** to exhaust DNA with garbage.
**Stands in the way:** size limits checked before memory is allocated, rate limits per peer, cheap checks before expensive ones, bounded signature verification, local bans.
**Gap:** not tested on a real network under real load.

## Someone who wants to ship you malicious software

**Wants:** to run their code on your machine.
**Stands in the way:** releases are signed with both algorithms; the updater verifies before parsing; rollback is refused.
**Gap:** the release key itself. Its holder can ship code to every wallet with automatic updates on, and a stolen key cannot be revoked. See [what the release key can and cannot do]({{doc:rel-key}}).

## Someone who wants your keys

**Wants:** your recovery phrase or wallet file.
**Stands in the way:** keys never leave your device, the wallet file is encrypted, and the miner never takes a key.
**Gap:** you. Phishing, a fake wallet, a photo of the phrase, malware. No protocol protects a phrase that has been given away. See [reporting and safety]({{doc:sec-report}}).

## Someone who abuses names

**Wants:** payments meant for another person.
**Stands in the way:** ASCII-only names with no look-alike scripts, commit and reveal, and wallets that show the resolved address.
**Gap:** look-alikes within ASCII, and names that lapse and are registered by someone else. See [sending to a name safely]({{doc:qid-send}}).

## The project itself

**Could:** publish a bad release, or abandon the project.
**Stands in the way:** no admin key in consensus, no premine, open source under MIT OR Apache-2.0, a specification that others can implement.
**Gap:** the release key, as above, and the fact that today there is one team and one implementation in use.

## What is out of scope

Physical coercion, a compromised operating system, hardware backdoors, and attacks on Bitcoin in a swap.

## Related

- [Review status]({{doc:sec-review}})
- [Known findings inherited from the reference]({{doc:sec-findings}})
