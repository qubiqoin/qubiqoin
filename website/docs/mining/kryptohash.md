# KryptoHash and its memory requirements

KryptoHash is the proof of work of QUBIQOIN. It is memory-hard: every hash reads from a large dataset at unpredictable positions, so mining speed depends on memory bandwidth as much as on arithmetic. It runs on processors and on graphics cards.

## Where it comes from

KryptoHash v1 is taken unchanged from the upstream project, Genoryn Krypton. QUBIQOIN did not design it and did not modify it: the reference implementation reproduces the upstream implementation's outputs on test vectors that span an epoch boundary, on CPU, CUDA and OpenCL.

## The definition, from the specification

{{include:docs/spec/consensus-v1.md#8.3 Proof of work}}

## The dataset grows

The dataset is rebuilt every epoch of {{spec:epoch_length}} blocks, about 11.4 days at the target block time, and it grows.

| Epoch | Approximate time after launch | Dataset on testnet and mainnet |
|---:|---|---:|
| 0 | Launch | 2,048 MiB |
| 32 | 1 year | 2,176 MiB |
| 128 | 4 years | 2,560 MiB |
| 512 | 16 years | 4,096 MiB |
| 2,560 and later | 80 years | 12,288 MiB, the cap |

It grows by 4 MiB per epoch until it reaches 12 GiB and then stays there.

## What that means for hardware

- **A graphics card needs more memory than the dataset.** The dataset must fit in the card's memory together with the miner's working buffers. At launch that means a card with clearly more than 2 GiB; the requirement rises slowly with the epochs.
- **A processor needs the dataset in RAM.** A machine that mines on the CPU needs free memory for the dataset on top of what the system uses.
- **Building the dataset takes time at every epoch change.** On the one machine measured, building the epoch 0 dataset took under a second on a graphics card and about 8 seconds on the processor. During that time nothing is hashed.
- **Verifying is cheap.** A DNA does not need the dataset to check a block: it uses a 16 MiB cache and computes only the 64 dataset items one hash touches. Every DNA, including a Light DNA, verifies proof of work itself. DNA is what QUBIQOIN Network calls a node.

## Why memory-hard

A function that needs a large memory with random access gains less from special-purpose chips than a function made only of arithmetic, because memory costs about the same for everyone. The design goal is that ordinary computers remain useful miners.

That is a goal, not a guarantee. Nothing prevents someone from building dedicated hardware for any algorithm if the reward justifies it, and graphics cards already out-mine processors by a wide margin on the one machine measured.

## Difficulty and validity

A hash is valid for difficulty `d` when `hash * d < 2^256`, reading the 32 hash bytes as a little-endian integer. The difficulty is recomputed for every block from its parent's difficulty and the parent's solve time, steering towards {{spec:target_spacing}} seconds; see [difficulty and block times]({{doc:mining-difficulty}}). A share uses the same test with a difficulty {{spec:share_ratio}} times lower. See [shares and the reward pool]({{doc:mining-shares}}).

## Development networks use a small dataset

Devnet uses an 8 MiB dataset so that tests run quickly. Hashrates measured on devnet parameters say nothing about mainnet: the small dataset fits in processor caches. Compare only figures measured with the standard parameters. See [hardware and drivers]({{doc:mining-hardware}}).

## What is not known

- No analysis of KryptoHash by outside cryptographers is known to the project.
- Only one machine has been measured.
- How the balance between processors and graphics cards shifts as the dataset grows has not been measured.

## Related

- [Specification: proof of work]({{doc:spec-pow}})
- [Difficulty and block times]({{doc:mining-difficulty}})
- [Specification: difficulty]({{doc:spec-difficulty}})
- [Miner reference]({{doc:miner-reference}})
