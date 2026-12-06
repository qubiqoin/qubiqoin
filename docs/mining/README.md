# Mining QUBIQOIN

`qubiqoin-miner` mines on the CPU or on GPUs (NVIDIA through CUDA, any GPU
through OpenCL). It is derived from Genoryn Krypton's `krypton-miner`.

Everything in this document that looks like program output is program
output, copied from the build described under "Measurements". Nothing here is
an estimate.

**Status.** The miner has been tested against a mock node that builds real
devnet templates and validates every submission with the consensus code
(`apps/qubiqoin-miner/tests`). **It has not yet been run against the real
node daemon (`qubiqoind`)**, which was not finished when this was written.
Mainnet does not exist yet (its genesis is not frozen): the miner refuses a
mainnet address.

## What the miner needs, and what it never needs

It needs two things: the URL of a node's API, and the address to pay.

**It never needs, reads or accepts a private key or a recovery phrase.**
Rewards are credited by consensus to the address inside the mined header;
nothing is signed while mining. There is no flag, environment variable or
file for a key. If something calling itself a QUBIQOIN miner asks for one, it
is not this program. Input that is not an address is refused without being
repeated on screen or in a log.

The payout address is a full QUBIQOIN address: `qbq1...` on mainnet,
`tqbq1...` on testnet, `dqbq1...` on devnet. **A Q-ID name (`name.q`) is not
accepted**: a name can be transferred, and a miner must keep paying the
address its operator chose, not whoever owns the name later.

## Quick start

    qubiqoin-miner --node http://127.0.0.1:42334 --address dqbq1...

The default node is `http://127.0.0.1:40334`, the mainnet API port on the
same computer (testnet 41334, devnet 42334).

## Command line

Output of `qubiqoin-miner --help`:

```text
QUBIQOIN miner (CPU or GPU). Needs a node and a payout address; never a key.

Usage: qubiqoin-miner.exe [OPTIONS]

Options:
      --node <NODE>
          Node API URL
          
          [env: QUBIQOIN_NODE=]
          [default: http://127.0.0.1:40334]

      --address <ADDRESS>
          Payout address: a QUBIQOIN address (qbq1... on mainnet, tqbq1... on testnet, dqbq1... on devnet). Not a Q-ID name
          
          [env: QUBIQOIN_MINER_ADDRESS=]

      --address-file <ADDRESS_FILE>
          Read the payout address from a file (one address, nothing else)

      --backend <BACKEND>
          Where to mine. With `auto` a GPU that cannot be used is skipped and the CPU is the last resort; with `cuda` or `opencl` the miner stops with an error instead of using the CPU

          Possible values:
          - auto:   Use every NVIDIA GPU (CUDA), else OpenCL GPUs, else the CPU
          - cpu:    Mine on the CPU only
          - cuda:   Mine on NVIDIA GPUs through CUDA only; never fall back to the CPU
          - opencl: Mine on GPUs through OpenCL only; never fall back to the CPU
          
          [default: auto]

      --threads <THREADS>
          CPU threads (default: from --max-cpu)

      --max-cpu <MAX_CPU>
          Upper bound on CPU usage in percent when mining on the CPU
          
          [default: 100]

      --devices <DEVICES>
          GPU device indices (default: all)

      --batch <BATCH>
          Nonces per GPU launch, at least 256 (auto-tuned on CUDA when omitted)

      --json
          Print machine-readable JSON event lines on standard output

      --list-devices
          List devices and exit

      --stdin-control
          End cleanly when the line `stop` arrives on standard input: the search ends after the launch that is running and the graphics card is released in order (the wallet stops its miner this way). `pause` and `resume` are understood too

      --report-interval <SECONDS>
          Seconds between hashrate reports
          
          [default: 10]

      --no-gpu-telemetry
          Do not read the temperature, power, fan and clocks of NVIDIA cards. They are read through the driver's NVML, read-only, every report interval, and reported in `telemetry` events; nothing is ever set

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version

The miner never needs, reads or accepts a private key or a recovery phrase.
It is given a payout address and nothing else: there is no flag, environment
variable or file for a key, and a miner that asks for one is not this program.
A Q-ID name (name.q) is not accepted as a payout address either: a name can
change owner. Pass the address itself.

With --stdin-control the lines `stop`, `pause` and `resume` on standard input
control the miner; `stop` ends it in order with exit status 0.
```

Differences from upstream's flags: the names and environment variables
(`QUBIQOIN_NODE`, `QUBIQOIN_MINER_ADDRESS`), the default node port, no short
addresses, and two additions, `--report-interval` and (from 1.0.2)
`--no-gpu-telemetry`.

Exit status: 0 after `stop`; 1 after a fatal error (for example a GPU backend
that was asked for and cannot mine); 2 for a command line that cannot be used
(no address, a name instead of an address, a mainnet address, an unknown
flag).

## Devices

Output of `qubiqoin-miner --list-devices` on the machine of the measurements
below:

```text
CPU: 32 logical cores
CUDA 0: NVIDIA GeForce RTX 4090 (24563 MiB) - usable
OpenCL 0: NVIDIA GeForce RTX 4090 (24563 MiB) - usable
OpenCL 1: Intel(R) UHD Graphics 770 (30207 MiB) - usable
```

and of `qubiqoin-miner --list-devices --json`:

```json
{"cpu_threads":32,"gpus":[{"backend":"cuda","error":null,"index":0,"memory_mib":24563,"name":"NVIDIA GeForce RTX 4090","usable":true},{"backend":"opencl","error":null,"index":0,"memory_mib":24563,"name":"NVIDIA GeForce RTX 4090","usable":true},{"backend":"opencl","error":null,"index":1,"memory_mib":30207,"name":"Intel(R) UHD Graphics 770","usable":true}],"notes":[]}
```

Listing a device compiles the mining kernel on it, so a device that cannot
mine says why (`NOT usable: ...`). The same physical card appears once per
backend that can drive it; an index is an index within its backend.

### Which backend is used

- `--backend auto` (the default): every usable NVIDIA GPU through CUDA; if
  there is none, every usable GPU through OpenCL; if there is none, the CPU.
  When it ends up on the CPU it says so and why.
- `--backend cpu`: the CPU, with `--threads` threads or the share of the
  logical cores `--max-cpu` allows.
- `--backend cuda` or `--backend opencl`: that backend **or nothing**. If no
  device can mine, or one fails while mining, the miner stops with an error
  and exit status 1. It never starts using all CPU cores in place of the GPU
  it was told to use. A fallback happens only where `auto` allowed it.

Things to know, kept from upstream:

- With several GPUs the launches run one device after the other, not at the
  same time. Several cards on one miner process therefore do not add up;
  run one process per card with `--devices`. (Not measured here: this
  machine has one discrete GPU.)
- `--backend opencl` without `--devices` uses every OpenCL GPU, including an
  integrated one, and by the previous point a slow device slows the whole
  process. On the machine above, `--backend opencl --devices 0` is the RTX
  4090 alone.
- On CUDA the number of nonces per launch is tuned while mining so that a
  launch takes about 0.1 s. On OpenCL it is fixed at 2,097,152 unless
  `--batch` is given.
- Every solution a GPU reports is recomputed on the CPU before it is
  submitted. A GPU that reports a wrong one is a fatal error (or, with
  `auto`, a fallback to the CPU).

## What the miner checks about the node's work

The work protocol is the one of `docs/spec/api.md`:

    POST /v1/mining/template  {"address": "<payout address>"}
      -> {job_id, header (hex, nonce zero), height, difficulty,
          share_difficulty, epoch, seed}
    POST /v1/mining/submit    {"job_id": <as received>, "nonce": <u64>}
      -> {accepted: true, kind: "share" | "block", hash}  or the rejection reason

The miner derives the network, its genesis block and the commitment to be
paid from the payout address alone. A template is mined only if:

- `header` is the hex of exactly 300 bytes that decode as a block header;
- the header's `miner` field is the commitment of the payout address. Work
  that pays anyone else is refused. Since `miner` is inside the
  proof-of-work input, work done for this header cannot be credited to
  anyone else afterwards;
- height is at least 1 and one the network can have reached, nonce is zero,
  difficulty is at least 1;
- `height`, `difficulty`, `share_difficulty` and `epoch` say what the header
  says, and `seed` is the epoch seed of the miner's own genesis block (a node
  on another chain has another seed).

Work that fails a check is never hashed. The miner reports why
(`waiting_for_work` with a `code`) and asks again later.

A job id may be a number or a string; it is sent back as it came. A
rejection is understood in both forms the API allows (`{"accepted": false,
"reason": ...}` or an HTTP error with `{"error": {"code", "message"}}`); a
reason or code containing `stale`, a reason containing `unknown job` or
`expired job`, or the codes `unknown_job` and `job_not_found`, count as stale.
An answer of HTTP 429 or 503 (the node's codes `rate_limited` and `busy`)
decides nothing about a solution: it is sent again after 0.5, 1 and 2
seconds, and if the node still does not take it the miner reports a
non-fatal `submit_failed` error; it is not counted as rejected.

These forms are the ones `apps/qubiqoind/src/mining.rs` produces, compared by
reading its source once it had mining routes. The template fields and types
(`job_id` a number, `difficulty` and `share_difficulty` decimal strings) are
the ones the miner expects. That is a reading, not a run.

A running search asks the node every 2 seconds whether there is newer work.
It switches at once when the tip has moved, and to a newer template for the
same tip once the one at hand is 30 seconds old.

## States and events

Without `--json` the miner writes lines for a person to standard error. With
`--json` it writes one JSON object per line to standard output, and nothing
else there.

The miner is always in exactly one state, and says so:

| `state` | Meaning | Extra fields |
|---|---|---|
| `checking_node` | No answer from the node yet, or it stopped answering. Retried after 1, 2, 4, 8 and then every 15 seconds | `attempt`, `retry_in_ms`, `code`, `reason` |
| `waiting_for_work` | The node answers, but not with work this miner accepts (it is syncing, it is on another network, its work pays someone else). Retried with the same waits | `attempt`, `retry_in_ms`, `code`, `reason` |
| `preparing_dataset` | Building the epoch's cache and dataset. Nothing is hashed | `epoch`, `backend` |
| `mining` | Searching | `height`, `difficulty`, `share_difficulty`, `epoch`, `job_id` |
| `paused` | Asked to pause on standard input | |
| `stopped` | Ended in order | |
| `error` | Ended by a fatal error | |

**There is no hashrate while the miner is not searching.** A `hashrate`
event is written only for time spent in the search loop, and its rate is the
hashes counted there divided by that time. While the node is being checked or
a dataset is being prepared no `hashrate` event appears at all.

Events (`"event"` is in every object):

| `event` | Fields |
|---|---|
| `started` | `version`, `node`, `address`, `network`, `backend` (as requested), `pid` |
| `device` | one per device in use: `backend` (`cpu`, `cuda`, `opencl`), `index`, `name`, `memory_mib` (CUDA), `threads` (CPU) |
| `state` | `state` and the fields of that state (table above) |
| `dataset` | `epoch`, `backend`, `seconds` (cache and dataset together), `dataset_bytes` |
| `hashrate` | `hashrate_hs`, `interval_hashes`, `interval_mining_secs`, `interval_secs`, `device`, the totals, and from the node `network_hashrate_hs`, `network_fraction`, `unpaid` (null when the node does not say) |
| `share` | `result`: `accepted` (with `hash`), `stale` or `rejected` (with `reason`); `height` |
| `block` | `height`, `hash`: the submission was a block |
| `telemetry` | `source` (`nvml`), `gpus`: one object per NVIDIA card, every report interval (section "GPU telemetry"); never written without the NVIDIA driver or with `--no-gpu-telemetry` |
| `error` | `fatal`, `code`, `message`; `fallback` when the miner continues on another backend |
| `stopped` | `reason` (`stop` or `error`), `clean`, the totals |

The totals are `hashes`, `mining_secs`, `uptime_secs`, `height`,
`accepted_shares` (shares and blocks), `blocks`, `stale_shares`,
`rejected_shares`, `last_share_at`. Amounts are in qubit. `difficulty` and
`share_difficulty` are decimal strings (they are 128-bit numbers).

Error codes: `bad_address`, `bad_node_url`, `no_usable_device`,
`mining_failed` (fatal); `gpu_unavailable`, `gpu_failed` (with
`"fallback":"cpu"`), `submit_failed`, `epoch_out_of_order`, and the reasons
work is refused: `work_pays_another_address`, `malformed_template`,
`inconsistent_template`, `wrong_network`, `implausible_height`.

Real lines, from the test runs on DEVNET parameters (addresses and hashes are
those of the tests):

```json
{"address":"dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk","backend":"cpu","event":"started","network":"devnet","node":"http://127.0.0.1:59202","pid":47456,"version":"0.1.0"}
{"backend":"cpu","event":"device","index":0,"memory_mib":null,"name":"32 logical cores","threads":2}
{"attempt":0,"event":"state","node":"http://127.0.0.1:59202","state":"checking_node"}
{"backend":"cpu","epoch":0,"event":"state","state":"preparing_dataset"}
{"backend":"cpu","dataset_bytes":8388608,"epoch":0,"event":"dataset","seconds":0.1317864}
{"difficulty":"200","epoch":0,"event":"state","height":1,"job_id":1,"share_difficulty":"6","state":"mining"}
{"event":"share","hash":"ebfb15c9826d4dff87a1a949135ff4fe1d0662799297ac994603b84ad63205b4","height":1,"result":"accepted"}
{"event":"block","hash":"28a0038a0e233cf1140d8e4bf4af07d32aa9baa595de7cd343c773b2ce666f7f","height":1}
{"event":"state","state":"stopped"}
{"accepted_shares":12,"blocks":2,"clean":true,"event":"stopped","hashes":24,"height":3,"last_share_at":1796346962,"mining_secs":0.178181,"reason":"stop","rejected_shares":0,"stale_shares":0,"uptime_secs":0}
```

A hashrate report (from a run on work no share could meet, two CPU threads):

```json
{"accepted_shares":0,"blocks":0,"device":"CPU x2 threads","event":"hashrate","hashes":409600,"hashrate_hs":490902.2486103488,"height":1,"interval_hashes":409600,"interval_mining_secs":0.834382,"interval_secs":1.0007135,"last_share_at":0,"mining_secs":0.834382,"network_fraction":1.0,"network_hashrate_hs":1000.0,"rejected_shares":0,"stale_shares":0,"unpaid":0,"uptime_secs":1}
```

A node that cannot be reached, a node whose work pays someone else, a stale
share, and the two ways a missing GPU is reported:

```json
{"attempt":2,"code":"node_unreachable","event":"state","reason":"the node cannot be reached: connection failed: client error (Connect): tcp connect error: No connection could be made because the target machine actively refused it. (os error 10061)","retry_in_ms":2000,"state":"checking_node"}
{"code":"work_pays_another_address","event":"error","fatal":false,"message":"the node's work pays another address: refusing to mine it"}
{"attempt":1,"code":"work_pays_another_address","event":"state","reason":"the node's work pays another address: refusing to mine it","retry_in_ms":1000,"state":"waiting_for_work"}
{"event":"share","height":1,"reason":"stale","result":"stale"}
{"code":"no_usable_device","event":"error","fatal":true,"message":"no usable NVIDIA GPU found: CUDA: no NVIDIA GPU has one of the indices given with --devices"}
{"code":"gpu_unavailable","event":"error","fallback":"cpu","fatal":false,"message":"no GPU could mine, using the CPU (--backend auto): CUDA: no NVIDIA GPU has one of the indices given with --devices; OpenCL: no GPU has one of the indices given with --devices"}
```

On a development network a share is found within the first few nonces, so a
round ends before the CPU search has counted anything (it counts in steps):
the `hashes` total of such a run is far below what was computed, and
`hashrate` events are rare. This affects only development networks.

## GPU telemetry

From release 1.0.2 the miner reads what the NVIDIA driver's management
library (NVML) says about every NVIDIA card and writes it as a `telemetry`
event every report interval, whatever the backend. It is **read-only**: no
clock, fan, power limit or any other setting is ever changed, and the
functions that could change one are not even looked up. NVML is loaded at
runtime, like the CUDA driver: on Windows `nvml.dll` from the system
directory only (or the driver's own `NVIDIA Corporation\NVSMI` folder), never
from the miner's folder; on Linux `libnvidia-ml.so.1`. Without it (no NVIDIA
driver, an AMD or Intel card, a driver without NVML) there is simply no
`telemetry` event: nothing fails and nothing is reported in its place. AMD
and Intel cards have no telemetry.

A card in `gpus`:

| Field | |
|---|---|
| `index` | NVML's index (PCI order; it can differ from the CUDA index) |
| `name` | as the driver names the card |
| `pci_bus_id` | `00000000:01:00.0`, as `nvidia-smi` prints it |
| `mining` | `true` when this miner mines on the card, `false` when it does not (another card, or the CPU backend), `null` when that cannot be told (OpenCL) |
| `cuda_index` | the CUDA device index this miner uses for the card, or `null` |
| `temperature_c` | GPU core temperature, °C |
| `power_w`, `power_limit_w` | power draw and the enforced power limit, watts |
| `fan_percent` | fan speed, percent of maximum |
| `clock_sm_mhz`, `clock_mem_mhz` | current SM and memory clocks |
| `utilization_gpu_percent`, `utilization_mem_percent` | share of the last sample period the GPU and its memory were busy |
| `memory_used_mib`, `memory_total_mib` | graphics memory |

A reading the card or the driver does not give, or gives out of any
plausible range, is `null`. A real line, from the machine of the
measurements below (2026-12-06), written by a miner on the CPU backend while
another program mined on the RTX 4090 (so `mining` is `false`); the values
agree with `nvidia-smi` read at the same moment:

```json
{"event":"telemetry","gpus":[{"clock_mem_mhz":10501,"clock_sm_mhz":2670,"cuda_index":null,"fan_percent":38,"index":0,"memory_total_mib":24564,"memory_used_mib":4688,"mining":false,"name":"NVIDIA GeForce RTX 4090","pci_bus_id":"00000000:01:00.0","power_limit_w":450.0,"power_w":202.8,"temperature_c":63,"utilization_gpu_percent":99,"utilization_mem_percent":34}],"source":"nvml"}
```

The readings are written in every state, also while the miner waits for its
node. To print them once without a miner:
`cargo run --release -p qubiqoin-pow --features nvml --example nvml`.

## Stopping, pausing

With `--stdin-control` the miner reads lines from standard input:

- `stop`: the search ends after the GPU launch that is running, the devices
  are released in order, a `stopped` event with `"clean":true` is written and
  the process ends with status 0. This is how the wallet stops its miner; it
  avoids killing a process in the middle of a GPU launch.
- `pause`: the search stops; devices and dataset are kept; the node is not
  asked for work. `resume` continues.
- Anything else is ignored. The end of the input is not a stop.

If the miner cannot come back to its loop within 3 seconds of a `stop`
(it is waiting for a node that does not answer, or building a dataset on the
CPU), the process ends anyway with status 0 and `"clean":false`. A device
that is busy is waited for up to 10 seconds.

Without `--stdin-control` the miner does not read standard input, and is
stopped by ending the process.

## Measurements

One machine, one run per row. They are what this build did on this machine on
the day, not a specification and not a prediction for other hardware.

- CPU: 13th Gen Intel Core i9-13900K, 32 logical cores; 64 GiB RAM
- GPU: NVIDIA GeForce RTX 4090, 24 GiB, driver 581.80; also the CPU's
  integrated Intel UHD Graphics 770 (OpenCL only)
- Windows 11 Pro 10.0.26300; `qubiqoin-miner 0.1.0`, release build, Rust 1.98.0
- 2026-12-04. The machine was not idle: other compilations were running
  during the measurements, which matters most for the CPU rows.

Method (`apps/qubiqoin-miner/tests/measure.rs`): the real miner binary runs
against the mock node, which serves a real template of the network with a
difficulty no share meets in the time of the run, so the miner does nothing
but search. Read from the miner's own `hashrate` events at 5-second
intervals: the first report is left out, the rate is the hashes of the next
3 (DEVNET) or 4 (STANDARD) reports over the search time they cover. "Dataset"
is the `seconds` of the `dataset` event: building the epoch cache on the CPU
and then the dataset on the device.

To repeat:

    cargo test --release -p qubiqoin-miner --test measure -- --ignored --nocapture --test-threads=1

### DEVNET parameters (8 MiB dataset)

**These are not mainnet numbers.** The devnet dataset is 8 MiB and fits in
the caches of the CPU and the GPU; the real dataset is 2 GiB and every hash
makes 64 random reads into it. The STANDARD table below is the relevant one.

| Backend | Device | Hashrate | Search time measured | Dataset |
|---|---|---:|---:|---:|
| `cpu` | i9-13900K, 32 threads | 8.354 MH/s | 15.1 s | 0.15 s |
| `cuda` | RTX 4090 | 229.357 MH/s | 14.6 s | under 0.01 s |
| `opencl` | RTX 4090 | 78.613 MH/s | 14.6 s | under 0.01 s |
| `opencl` | Intel UHD Graphics 770 | 1.221 MH/s | 15.5 s | 0.31 s |

### STANDARD parameters (the real 2 GiB dataset of epoch 0)

Testnet and mainnet use these parameters. The run was made with a testnet
address against a mock testnet node (real testnet genesis, so the real epoch
seed and dataset); no testnet or mainnet node was involved.

| Backend | Device | Hashrate | Search time measured | Dataset (2048 MiB) |
|---|---|---:|---:|---:|
| `cuda` | RTX 4090 | 33.762 MH/s | 20.0 s | 0.49 s |
| `opencl` | RTX 4090 | 21.511 MH/s | 19.5 s | 0.97 s |
| `cpu` | i9-13900K, 32 threads | 1.739 MH/s | 20.1 s | 8.19 s |

Not measured: other thread counts, other `--batch` values (the OpenCL figure
is with the fixed default launch size), later epochs (the dataset grows by
4 MiB per epoch up to 12 GiB), more than one GPU, power draw, and anything
on another machine. Each row is a single run; no spread is known.

## Not done

- A run against the real `qubiqoind`. Only the mock node was used.
- Running several GPUs at the same time in one process (upstream does not
  either).
- A handler for Ctrl-C: without `--stdin-control` the process is ended by
  the operating system, as upstream.
