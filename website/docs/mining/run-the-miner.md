# Run the miner: qubiqoin-miner against your own DNA

`qubiqoin-miner` searches for shares and blocks on a CPU or a graphics card. It needs two things: the API address of a DNA and the address to pay. DNA is what QUBIQOIN Network calls a node; the program's own text says "node", and so does this page where it quotes it.

It never needs, reads or accepts a private key or a recovery phrase. Rewards are credited by consensus to the address inside the mined header, and nothing is signed while mining. Something that calls itself a QUBIQOIN miner and asks for a key is not this program.

**Nothing can be mined today.** The QUBIQOIN Network has not launched, no release of the miner has been published, and the run on this page is a development network on one machine: test coins without value. The miner exists as source code; see [building from source]({{doc:dev-build}}). This page makes no statement about whether mining pays for its electricity.

## Every option, from the program itself

The output of `qubiqoin-miner --help`, unchanged:

{{help:qubiqoin-miner}}

## 1. A DNA to mine against

The miner does not talk to the network. It asks one DNA for work over its API and hands the result back to it. Start a DNA first: [Run a Full DNA]({{doc:run-dna}}). Mine against your own DNA on the same computer. A DNA's API hands out work for any payout address, but the miner checks that the work it receives pays the address it was started with, and refuses work that does not.

## 2. Which devices it sees

{{recorded:miner-list-devices}}

That is the machine these pages were recorded on. `--backend auto` uses every NVIDIA card through CUDA, else OpenCL cards, else the CPU. With `--backend cuda` or `--backend opencl` the miner stops with an error instead of falling back to the CPU. The recorded run below uses `--backend cpu`.

## 3. A payout address

A payout address is an ordinary QUBIQOIN address: `qbq1...` on mainnet, `tqbq1...` on testnet, `dqbq1...` on devnet. A Q-ID name is not accepted, because a name can change owner. The command-line wallet prints the address it keeps for mining with `mining-address`; see [the command-line wallet]({{doc:cli-wallet}}).

## 4. A recorded run

The command, and the first events the miner printed with `--json`: one JSON object per line. Recorded on 2026-12-04 against a development-network DNA.

{{recorded:miner-events}}

In order:

1. `started` repeats what the miner was given: the DNA, the address, the network the DNA reported.
2. `device` names what it mines on: here six CPU threads.
3. `checking_node`: the first request to the DNA. If the DNA does not answer, the miner stays in this state and tries again after 1, 2, 4, 8 and then every 15 seconds.
4. `preparing_dataset` and `dataset`: the memory the proof of work reads from is built before anything is hashed. On devnet it is 8 MiB. On the real parameters it starts at 2 GiB; see [KryptoHash]({{doc:mining-kryptohash}}).
5. `mining` carries the height, the block difficulty and the share difficulty, which is one thirty-second of it.
6. `share` with `"result":"accepted"`: the DNA checked the share and took it.
7. `hashrate`: the hashes counted in the search loop, divided by the time spent there. There is no hashrate event while the miner is not searching.
8. `block`: a share that also met the block's difficulty.

Every state, event and error code is listed in the [miner reference]({{doc:miner-reference}}).

## 5. What happens to a share

A share is credited when a block records it, and a block may record it only within the inclusion window of {{spec:share_window}} blocks: the block at the share's own height and the next three. The miner hands every share to its DNA at once, and the DNA relays it. A share that reaches no block in time is lost.

That is why the connection matters more here than in the upstream project. In the project's simulation a miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent of its income, and at {{spec:measured_very_slow_link_seconds}} seconds it loses {{spec:measured_very_slow_link_loss_pct}} percent. Rewards are proportional when miners follow the reference software; what share timing can still earn is on [measured reward economics]({{doc:mining-economics}}).

Credits become coins later, in three stages counted in blocks: [eligibility, payout queue and maturity]({{doc:mining-timeline}}).

## 6. Stopping

`Ctrl-C` ends the miner in order. A program that starts the miner, as the wallet does, uses `--stdin-control` and writes `stop` to its standard input: the search ends after the batch that is running, a graphics card is released in order, and the exit status is 0. The lines `pause` and `resume` are understood too. The miner that produced the events above was stopped this way several times during the work on these pages, each time with exit status 0.

## What was not run for this page

- Mining on a graphics card. The devices were listed; the recorded run used the CPU. Measurements with CUDA and OpenCL on this machine are in the [miner reference]({{doc:miner-reference}}).
- The real proof-of-work parameters with their 2 GiB dataset, and any network but a development network.
- A miner on another machine than its DNA.

## Related

- [Miner reference]({{doc:miner-reference}})
- [How mining rewards work]({{doc:rewards}})
- [Hardware and drivers]({{doc:mining-hardware}})
- [The calculator's model and its limits]({{doc:mining-calculator}})
