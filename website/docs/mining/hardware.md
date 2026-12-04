# Hardware and drivers

What is known about mining hardware for QUBIQOIN, limited to what the specification fixes and what has been measured. Where something has not been measured, this page says so.

## Status first

The miner has been tested against a mock DNA that builds real templates and validates every submission with the consensus code. It has not yet been run against the real DNA software, and mainnet does not exist: the miner refuses a mainnet address. DNA is what QUBIQOIN Network calls a node.

## Three backends

| Backend | Runs on | Notes |
|---|---|---|
| `cpu` | Any 64-bit processor | Uses the threads you allow |
| `cuda` | NVIDIA graphics cards | Needs the NVIDIA driver |
| `opencl` | Graphics cards with an OpenCL driver, of any maker | Includes integrated graphics, which are slow |

All three compute the same function. The three backends were compared on one machine and produced identical hashes, and every solution a graphics card reports is recomputed on the processor before it is submitted.

With `--backend auto`, the default, the miner uses NVIDIA cards through CUDA if there are any, otherwise OpenCL cards, otherwise the processor. With `cuda` or `opencl` named explicitly it uses that backend or stops with an error. It never falls back to all processor cores when it was told to use a graphics card.

## Memory

The dataset is 2 GiB at launch and grows by 4 MiB per epoch of {{spec:epoch_length}} blocks, to a cap of 12 GiB. A graphics card must hold the dataset in its own memory, and a processor miner needs it in RAM. See [KryptoHash and its memory requirements]({{doc:mining-kryptohash}}).

## Listing devices

`qubiqoin-miner --list-devices` shows every device and whether it can mine. Listing compiles the mining kernel on each device, so a card that cannot mine says why.

{{include:docs/mining/README.md#Devices}}

## Measurements

These are the only hashrate figures the project has. Read the conditions before the numbers.

{{include:docs/mining/README.md#Measurements}}

## How to read those tables

- **One machine, one run per row.** No spread is known. Another card, driver, operating system or thermal situation gives other figures.
- **The machine was not idle.** That matters most for the processor rows.
- **Only the table for the standard parameters is relevant to testnet and mainnet.** The devnet dataset is 8 MiB and fits in caches; its figures are several times higher and say nothing about real mining.
- **Epoch 0 only.** The dataset grows, and later epochs were not measured.
- **No power draw was measured**, so nothing can be said about efficiency.
- **They are not a prediction for your hardware**, and the calculator does not use them.

## Several graphics cards

The miner runs the launches of several cards one after the other in one process, so several cards on one process do not add up. Run one process per card with `--devices`. This was not measured: the test machine has one discrete card.

## Drivers and operating systems

The miner is built for Windows and Linux, and Hive OS is the intended system for mining rigs. Which driver versions work beyond the one in the measurements has not been tested, so no list of supported drivers is published. The driver and operating system of the measured machine are stated with the measurements above.

## What you never need

The miner needs the address of a DNA's API and a payout address. It never needs, reads or accepts a private key or a recovery phrase. If something that calls itself a QUBIQOIN miner asks for one, it is not this program.

A Q-ID name is not accepted as a payout address, because a name can change owner.

## Not known yet

- Hashrates of any other device.
- Behaviour on AMD and Intel discrete graphics cards.
- Power draw and efficiency.
- A run against the real DNA software.

## Related

- [Miner reference]({{doc:miner-reference}}): every flag, state and event
- [The calculator's model and its limits]({{doc:mining-calculator}})
