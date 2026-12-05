# RPC and REST for names

Everything about Q-ID that software can ask or do, in one place. The routes and methods are those of the draft API contract; the full references are linked at the end.

## REST: reading names

| Route | Returns | Needs |
|---|---|---|
| `GET /v1/name/{name}` | `name`, `state`, `registrable`, `owner`, `target`, `outpoint`, `registered`, `updated_height`, `expiry`, `grace_end`, `fee_to_register` | Any DNA (full node) |
| `GET /v1/name/{name}/history` | Operations, newest first, paginated (`next`): `height`, `txid`, `op`, `owner`, `target` | Archive |
| `GET /v1/names?owner=` | The records of one owner, paginated | Archive |
| `GET /v1/names/market` | Listings and offers known to this DNA | Any |
| `POST /v1/names/market` | Publishes a listing or offer | Any |
| `GET /v1/names/sales` | Confirmed sales: `name`, `height`, `txid`, `price` | Archive |

DNA is what QUBIQOIN Network calls a node. "Archive" means a DNA that keeps the indexes for history; a DNA reports its capabilities in `GET /v1/info`.

## The states a lookup returns

| `state` | Meaning |
|---|---|
| `available` | Never registered. The name can be registered |
| `active` | Registered and not expired. `target` is where it resolves |
| `grace` | Expired; only its owner can renew it, until `grace_end`. It does not resolve |
| `expired` | The grace period is over; anyone can register it. The record fields hold the last record. It does not resolve |
| `opening_soon` | The network has not reached the height at which names open |

`registrable` is `true` when a registration would be accepted in the next block as far as the name's state goes; the registration still needs a pre-commitment of the required age.

## JSON-RPC on the DNA

| Method | Result |
|---|---|
| `name_resolve name` | The target address of an active name |
| `name_info name` | The record of a name |
| `name_history name` | Its operations |
| `name_list [owner]` | Records, optionally of one owner |

## JSON-RPC on the wallet daemon

The wallet daemon holds keys and listens on loopback only.

| Method | Does |
|---|---|
| `name_register name [target]` | Registers a name: the commit, then the reveal. The target is fixed by the commit; to point the name elsewhere afterwards, use `name_update` |
| `name_update name target` | Points the name at another address |
| `name_transfer name address` | Makes another address the owner |
| `name_renew name` | Extends the expiry by one period |
| `name_list` | The wallet's own names |

**A name is accepted wherever an address is.** The daemon resolves it against the chain it has verified and returns the resolved address in the result. An integrator should store that address with the payment, because the name can point elsewhere tomorrow.

## In transaction output

In decoded transactions, the type of an output's `scriptPubKey` is `policy` for a PAY output, `name_commit`, `name`, or `nulldata` for a DATA output. A NAME output shows its `name`, `op` and `target`. On REST, a NAME output that registers also shows the `salt` it reveals, and a NAME_COMMIT output its `commit_hash`.

## Recorded examples

Real requests and responses, including the registration of a name on a development network, are on [REST examples]({{doc:rest-examples}}) and [JSON-RPC examples]({{doc:rpc-examples}}). They were written by a test from a running DNA, not typed by hand.

## Things an integrator should handle

- **Validate the name before asking.** {{spec:name_min}} to {{spec:name_max}} characters of `a-z`, `0-9` and single inner hyphens. Strip a trailing `.q`. Reject everything else locally, and never lower-case user input silently and proceed: show the user what you will look up.
- **Treat every string from the API as untrusted text.** Names are constrained by consensus, but owners choose targets and anyone can write DATA payloads. Escape before display.
- **Expect `opening_soon`** on a network that has not reached the opening height: {{spec:qid_open.mainnet}} on mainnet.
- **Do not cache a resolution.** Resolve at the moment of payment.
- **Registration is not instant.** It takes two transactions at least {{spec:commit_min}} blocks apart. The second step can fail if someone else registered the name first.
- **Amounts** are integers in qubit on REST and decimal QBQ with eight fractional digits on JSON-RPC. See [amounts and confirmations]({{doc:int-amounts}}).

## Status

The API contract is a draft and the software is not released. Names and fields can still change before the first release.

## Related

- [REST reference]({{doc:api-rest}})
- [JSON-RPC reference]({{doc:api-rpc}})
- [Sending to a name safely]({{doc:qid-send}})
