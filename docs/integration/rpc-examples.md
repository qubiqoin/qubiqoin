# Node API examples

This file is generated. Every request below was sent to a running `qubiqoind` development-network node (devnet, loopback, `--mode archive`) by the test `api::the_api_contract` of `apps/qubiqoind`, and every response is what that node returned. Nothing here was typed by hand. To regenerate:

```
$env:QUBIQOIN_WRITE_RPC_EXAMPLES = "1"
cargo test --release -p qubiqoind --test node -- api::the_api_contract
```

The node held a chain of 44 blocks: 40 empty blocks mined to one address (payouts every 4 blocks, mature after 2), a payment, the pre-commitment and the registration of the name `alice`, and two unconfirmed transactions in the mempool. A second node was connected to it.

Responses are re-indented without changing any token: numbers appear digit for digit as the node wrote them (amounts in JSON-RPC have exactly eight fractional digits). Two things are shortened for reading, and marked where it happens: hex strings longer than 96 characters, and arrays longer than three entries. Development network addresses start with `dqbq1`. Timestamps of this run are far from the wall clock because the test clock is.

REST amounts are integers in qubit; JSON-RPC amounts are decimal QBQ. The contract is `docs/spec/api.md`.

## REST

### `GET /v1/info`

Request: `GET /v1/info`

Response: `200`

```json
{
  "best_peer_height": 0,
  "block_time_avg": 60.0,
  "capabilities": [
    "full",
    "archive",
    "mining"
  ],
  "chain_id": "qubiqoin-devnet-1",
  "difficulty": "200",
  "genesis": "d9de70f5641d2ea7cf2e376616bba32320a142cb72159b2c61de7ed9c1baf77c",
  "hashrate": 0.1,
  "height": 44,
  "issued": 22000000000,
  "median_time": 1796344740,
  "mempool": {
    "bytes": 74447,
    "count": 2
  },
  "network": "devnet",
  "peers": 1,
  "pool": 20270173211,
  "qid_open_height": 5,
  "subsidy": 500000000,
  "synced": true,
  "tip": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
  "version": "qubiqoind/0.1.0"
}
```

### `GET /v1/supply`

Request: `GET /v1/supply`

Response: `200`

```json
{
  "height": 44,
  "immature_rewards": 0,
  "issued": 22000000000,
  "max_supply": 2100000000000000,
  "next_halving_height": 2100001,
  "pool": 20270173211,
  "subsidy": 500000000,
  "unpaid_credits": 306860807,
  "utxo_total": 1422965982
}
```

### `GET /v1/header/44`

Request: `GET /v1/header/44`

Response: `200`

```json
{
  "difficulty": "200",
  "filter_hash": "701f36a3bf7af7f170ddff5cbf96ae85add46217de2837ac316b92078040587d",
  "hash": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
  "height": 44,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "mmr_root": "f8d5abd5ac92bdae8591208c4e5eadf17763477c32cce8531d655a340da0e141",
  "nonce": 70,
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "prev": "bc2ed77aada8b65da17795f30a3f8e0a5c8a484eeb2427d9e666aa2e77bfc026",
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "timestamp": 1796345040,
  "tx_root": "28d7a3eb16526fcd7491631a5eed34b7f44b6f6f8144be49578001a4271b00f3",
  "version": 1,
  "witness_root": "c265102e82665d170de78fbdf3b2eb641457d5aadd54a454e622ab03c21cc8f6",
  "work": "9000"
}
```

### `GET /v1/header/7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6`

Request: `GET /v1/header/7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6`

Response: `200`

```json
{
  "difficulty": "200",
  "filter_hash": "701f36a3bf7af7f170ddff5cbf96ae85add46217de2837ac316b92078040587d",
  "hash": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
  "height": 44,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "mmr_root": "f8d5abd5ac92bdae8591208c4e5eadf17763477c32cce8531d655a340da0e141",
  "nonce": 70,
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "prev": "bc2ed77aada8b65da17795f30a3f8e0a5c8a484eeb2427d9e666aa2e77bfc026",
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "timestamp": 1796345040,
  "tx_root": "28d7a3eb16526fcd7491631a5eed34b7f44b6f6f8144be49578001a4271b00f3",
  "version": 1,
  "witness_root": "c265102e82665d170de78fbdf3b2eb641457d5aadd54a454e622ab03c21cc8f6",
  "work": "9000"
}
```

### `GET /v1/headers?from=40&count=3`

Request: `GET /v1/headers?from=40&count=3`

Response: `200`

```json
{
  "count": 3,
  "from": 40,
  "headers": [
    "0100000028000000000000009b1aba98cdfe9413bc047937be9575f420913add... (600 hex characters in all)",
    "010000002900000000000000da5b912726536e9ccb8002c7a66e781c77e961f7... (600 hex characters in all)",
    "010000002a00000000000000af1af7fe0ec393ae051851a0fce77aa173db79ee... (600 hex characters in all)"
  ]
}
```

### `GET /v1/block/41`

Request: `GET /v1/block/41`

Response: `200`

```json
{
  "confirmations": 4,
  "difficulty": "200",
  "fees": 50000,
  "filter_hash": "e8694d5507bc95ba504aad76e29be02fb8f0943bb8e8d417603885dc26a98812",
  "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
  "height": 41,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "miner_address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "mmr_root": "96ce48c2cb16f69d0555578c940ba6b586c0fcdad9f83926d29330144cf353b6",
  "nonce": 61,
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "payouts": [],
  "pool_after": 18902755565,
  "prev": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
  "share_miners": 0,
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "shares": 0,
  "size": 37556,
  "subsidy": 500000000,
  "timestamp": 1796344860,
  "tx_root": "e52b341bade00bf3ff535e0a09123f6156d3f722d7ca026674b15157990a4fc5",
  "txs": [
    {
      "fee": 50000,
      "inputs": 1,
      "outputs": 2,
      "size": 37244,
      "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"
    }
  ],
  "version": 1,
  "witness_root": "cd1de065a5f7256671ca801b2deb73a46da4ca550add65cb8e73f2ab21fc4d22",
  "work": "8400"
}
```

### `GET /v1/block/40`

Request: `GET /v1/block/40`

Response: `200`

```json
{
  "confirmations": 5,
  "difficulty": "200",
  "fees": 0,
  "filter_hash": "f99fe98344400f00c35f1a2bbe4ea315c80daf8f736bf6e69ce83014c7efd52e",
  "hash": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
  "height": 40,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "miner_address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "mmr_root": "c81e1548586eef223b2705e374e8c0b796db8bdfb10fdf7e5b333f5d67e7f7fb",
  "nonce": 84,
  "payout_digest": "d2f25ee6cfa97e498adcb2e42f60248f71a231a07f7a9c36ece2041d9f587ef6",
  "payouts": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "index": 0,
      "outpoint": "a14312e3009613133e09d853b7d6d173791528a6fa7fa8adfbfb8f82b7dfec89:0",
      "value": 345458635
    }
  ],
  "pool_after": 18476834018,
  "prev": "9b1aba98cdfe9413bc047937be9575f420913add36da5ccb866f81213b327f88",
  "share_miners": 0,
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "shares": 0,
  "size": 308,
  "subsidy": 500000000,
  "timestamp": 1796344800,
  "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
  "txs": [],
  "version": 1,
  "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46",
  "work": "8200"
}
```

### `GET /v1/rawblock/41`

Request: `GET /v1/rawblock/41`

Response: `200`

```
(37556 bytes, application/octet-stream)
```

### `GET /v1/blocks?limit=3`

Request: `GET /v1/blocks?limit=3`

Response: `200`

```json
{
  "blocks": [
    {
      "difficulty": "200",
      "fees": 100100000,
      "hash": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
      "height": 44,
      "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "shares": 0,
      "size": 74783,
      "subsidy": 500000000,
      "time": 1796345040,
      "txs": 1
    },
    {
      "difficulty": "200",
      "fees": 0,
      "hash": "bc2ed77aada8b65da17795f30a3f8e0a5c8a484eeb2427d9e666aa2e77bfc026",
      "height": 43,
      "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "shares": 0,
      "size": 308,
      "subsidy": 500000000,
      "time": 1796344980,
      "txs": 0
    },
    {
      "difficulty": "200",
      "fees": 50000,
      "hash": "e5f45f357108ad9934bc283fa3d7892c29cfb89f5b0380c3646bed66a19c029f",
      "height": 42,
      "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "shares": 0,
      "size": 37588,
      "subsidy": 500000000,
      "time": 1796344920,
      "txs": 1
    }
  ],
  "next": 42
}
```

### `GET /v1/tx/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e`

Request: `GET /v1/tx/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e`

Response: `200`

```json
{
  "block": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
  "confirmations": 4,
  "fee": 50000,
  "height": 41,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "pay",
      "reward": true,
      "signers": 1,
      "txid": "77050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b48e0cd4b",
      "value": 29144731
    }
  ],
  "outputs": [
    {
      "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "data": null,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "spent_by": null,
      "target": null,
      "value": 5000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "data": null,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "spent_by": "188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445",
      "target": null,
      "value": 24094731
    }
  ],
  "size": 37244,
  "status": "confirmed",
  "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
  "wtxid": "327b8fa6194063a546fdb5f0b607e1f58fa27b3b19a0230634eb4be834e3b5c0"
}
```

### `GET /v1/tx/ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9`

Request: `GET /v1/tx/ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9`

Response: `200`

```json
{
  "block": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
  "confirmations": 1,
  "fee": 100100000,
  "height": 44,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "name_commit",
      "reward": false,
      "signers": 1,
      "txid": "b9047c6e1a1c05afb5f0a85f9e51477db7dd0b8826bbd3e6be2f9bd4111d5f16",
      "value": 1000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "pay",
      "reward": true,
      "signers": 1,
      "txid": "a5c4e94b06ed2bb6743c1a2d7a0b8e357cd43c7c1d74310f48b0ae1ff2fde7eb",
      "value": 215182010
    }
  ],
  "outputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "data": null,
      "index": 0,
      "kind": "name",
      "name": "alice",
      "op": "register",
      "spent_by": null,
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "value": 1000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "data": null,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "spent_by": null,
      "target": null,
      "value": 115082010
    }
  ],
  "size": 74471,
  "status": "confirmed",
  "txid": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9",
  "wtxid": "03a4a23c589f5cb82623632aa7f10b2022e3a76dbafbc5bf4e71a0021a72d950"
}
```

### `GET /v1/tx/188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445`

Request: `GET /v1/tx/188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445`

Response: `200`

```json
{
  "block": null,
  "confirmations": 0,
  "fee": 50000,
  "height": null,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 1,
      "kind": "pay",
      "reward": false,
      "signers": 1,
      "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
      "value": 24094731
    }
  ],
  "outputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "data": null,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "spent_by": null,
      "target": null,
      "value": 24044731
    }
  ],
  "size": 37203,
  "status": "mempool",
  "txid": "188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445",
  "wtxid": "e3c8e7972b5f93d7086a4a6627c02df7583303bbbdbe2d7526c92917f4eb1a1c"
}
```

### `GET /v1/rawtx/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e`

Request: `GET /v1/rawtx/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e`

Response: `200`

```json
{
  "hex": "0100010077050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b... (74488 hex characters in all)",
  "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"
}
```

### `POST /v1/tx`

Request: `POST /v1/tx`

```json
{
  "hex": "0100010077050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b... (74488 hex characters in all)"
}
```

Response: `400`

```json
{
  "error": {
    "code": "already_confirmed",
    "message": "transaction is already in a block"
  }
}
```

### `POST /v1/tx`

Request: `POST /v1/tx`

```json
{
  "hex": "010001007752015c7468d4e83d97f5b439dd986e0fa4254d19280dc82ab0969c... (74406 hex characters in all)"
}
```

Response: `200`

```json
{
  "txid": "0eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c040244"
}
```

### `GET /v1/utxo/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e/0`

Request: `GET /v1/utxo/2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e/0`

Response: `200`

```json
{
  "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
  "confirmations": 4,
  "data": null,
  "height": 41,
  "index": 0,
  "kind": "pay",
  "name": null,
  "op": null,
  "reward": false,
  "spendable_height": 41,
  "target": null,
  "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
  "value": 5000000
}
```

### `GET /v1/mempool`

Request: `GET /v1/mempool`

Response: `200`

```json
{
  "bytes": 111650,
  "count": 3,
  "txs": [
    {
      "added": 1798934400,
      "depth": 1,
      "fee": 50000,
      "fee_per_kb": 1343,
      "size": 37203,
      "txid": "188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445"
    },
    {
      "added": 1798934400,
      "depth": 1,
      "fee": 50000,
      "fee_per_kb": 1343,
      "size": 37203,
      "txid": "0eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c040244"
    },
    {
      "added": 1798934400,
      "depth": 1,
      "fee": 50000,
      "fee_per_kb": 1342,
      "size": 37244,
      "txid": "f01a21a5b097453f2e8b1eb07669b8d0dae8dd85ddda0930f612afe733c55ef6"
    }
  ]
}
```

### `GET /v1/fee`

Request: `GET /v1/fee`

Response: `200`

```json
{
  "dust_threshold": 111468,
  "estimates": {
    "day": 1000,
    "next": 1000,
    "six": 1000
  },
  "min_relay": 1000
}
```

### `GET /v1/filter/41`

Request: `GET /v1/filter/41`

Response: `200`

```json
{
  "filter": "020000008b733cc85c00",
  "filter_hash": "e8694d5507bc95ba504aad76e29be02fb8f0943bb8e8d417603885dc26a98812",
  "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
  "height": 41
}
```

### `GET /v1/filters?from=41&count=2`

Request: `GET /v1/filters?from=41&count=2`

Response: `200`

```json
{
  "count": 2,
  "filters": [
    {
      "filter": "020000008b733cc85c00",
      "filter_hash": "e8694d5507bc95ba504aad76e29be02fb8f0943bb8e8d417603885dc26a98812",
      "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
      "height": 41
    },
    {
      "filter": "01000000450750",
      "filter_hash": "0110ba82c76000e06d0fcc73dcb95f20e9e9bebd0f50ee50ebf5521bd8879685",
      "hash": "e5f45f357108ad9934bc283fa3d7892c29cfb89f5b0380c3646bed66a19c029f",
      "height": 42
    }
  ],
  "from": 41
}
```

### `GET /v1/mmrproof?height=7&tip=44`

Request: `GET /v1/mmrproof?height=7&tip=44`

Response: `200`

```json
{
  "block": "5ad70e045e2887320015f41189f8c6419b4dfcb9614cf704587573abb888c66f",
  "height": 7,
  "leaf": "be9f250a1df6efe4cfd21260adc35e652252f3b9e5341322c5477d942f92af00c8000000000000000000000000000000",
  "proof": {
    "leaf_index": 7,
    "leaves": 44,
    "peak_index": 0,
    "peaks": [
      "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
      "9b1b3f2f42612a920ee0397db47e3592e4f7ac9b5f19f827061247c028b604d040060000000000000000000000000000",
      "f13faf1d822125111e58e80cb915075e8a760bede565f09084819adfb810532f20030000000000000000000000000000"
    ],
    "siblings": [
      "6cb5ebcbe354afbefff95252150981840ac370d35ad78fb0b330bab85d37529ec8000000000000000000000000000000",
      "23098f46c0179a97cf1d5e772b9b02e392603b988b88c5abcc61b7b87954778d90010000000000000000000000000000",
      "5f9f6ff45f36c74b0906e208efb01d9f532014a698cc4fb7677f6cb1e4d3111020030000000000000000000000000000",
      "... 5 entries in all ..."
    ]
  },
  "root": "f8d5abd5ac92bdae8591208c4e5eadf17763477c32cce8531d655a340da0e141",
  "tip": 44
}
```

### `GET /v1/flyclient?heights=3,20`

Request: `GET /v1/flyclient?heights=3,20`

Response: `200`

```json
{
  "recent": [
    {
      "difficulty": "200",
      "filter_hash": "f994a53b38fea7be05ed4dbbf19aa7a196f8219c2310331d279add006d97f4a9",
      "height": 0,
      "miner": "0000000000000000000000000000000000000000000000000000000000000000",
      "mmr_root": "27ac109f88d292f2365d4ebd996d65ec0015503a9b2ffe9faf927352f0a309c7",
      "nonce": 0,
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "049c8a3c54b7d74285d9128f69e8763661bcd641c1a053e937588620c01ff184",
      "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
      "timestamp": 1796342400,
      "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
      "version": 1,
      "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46"
    },
    {
      "difficulty": "200",
      "filter_hash": "f994a53b38fea7be05ed4dbbf19aa7a196f8219c2310331d279add006d97f4a9",
      "height": 1,
      "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
      "mmr_root": "04ef10b70b58f7db666bcc3c41e34a9f34d67dd8d6fd21a3b856519b4a16375e",
      "nonce": 429,
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "d9de70f5641d2ea7cf2e376616bba32320a142cb72159b2c61de7ed9c1baf77c",
      "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
      "timestamp": 1796342460,
      "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
      "version": 1,
      "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46"
    },
    {
      "difficulty": "200",
      "filter_hash": "f994a53b38fea7be05ed4dbbf19aa7a196f8219c2310331d279add006d97f4a9",
      "height": 2,
      "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
      "mmr_root": "c26204bb4542f09f11e88af6cbbec7cd8b97ca46dfa193876b0d3189c8e127b4",
      "nonce": 302,
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "8827e0092a6f7da568d62fde8d515605a5b554f23d29eb2348b97416aa262184",
      "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
      "timestamp": 1796342520,
      "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
      "version": 1,
      "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46"
    },
    "... 44 entries in all ..."
  ],
  "samples": [
    {
      "header": {
        "difficulty": "200",
        "filter_hash": "f994a53b38fea7be05ed4dbbf19aa7a196f8219c2310331d279add006d97f4a9",
        "height": 3,
        "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
        "mmr_root": "a81b3f450f2ed5ae51dc7c5ce60ff822fe5066692460afe5c0bfaf8d0872fd25",
        "nonce": 123,
        "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
        "prev": "6d9f78bcc9146eb78c50952384625cbe87876ccb831dec44567446cb3e43aa98",
        "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
        "timestamp": 1796342580,
        "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
        "version": 1,
        "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46"
      },
      "proof": {
        "leaf_index": 3,
        "leaves": 44,
        "peak_index": 0,
        "peaks": [
          "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
          "9b1b3f2f42612a920ee0397db47e3592e4f7ac9b5f19f827061247c028b604d040060000000000000000000000000000",
          "f13faf1d822125111e58e80cb915075e8a760bede565f09084819adfb810532f20030000000000000000000000000000"
        ],
        "siblings": [
          "853c157dccd3648a50e092c84cd8a78a2cba43c3bb7d96e4cecd86de6122f7e6c8000000000000000000000000000000",
          "f8ea4b656dd46f6497413429ded4bca441c25f686eaa24c138c85585228a54ec90010000000000000000000000000000",
          "655def5316596a1dfafd3933c5f88240952d0ab11ca303b3ea5ff9e50827d64620030000000000000000000000000000",
          "... 5 entries in all ..."
        ]
      }
    },
    {
      "header": {
        "difficulty": "200",
        "filter_hash": "5446a80a664398b61198ea9613aad7f6b02417380e8eb4ea31cef06ca18f8292",
        "height": 20,
        "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
        "mmr_root": "94a2283c35329c5f456a781a1f67539a18faffcd01f4e763408a875f38c7aa18",
        "nonce": 22,
        "payout_digest": "b2816bfe67926748fae4eb86985879d3e077a06487c01b047162cd52388205f2",
        "prev": "e451abf00e2057777e6a25bf1111992a118a78dad2a39ca11a8874bc94ad29df",
        "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
        "timestamp": 1796343600,
        "tx_root": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
        "version": 1,
        "witness_root": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46"
      },
      "proof": {
        "leaf_index": 20,
        "leaves": 44,
        "peak_index": 0,
        "peaks": [
          "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
          "9b1b3f2f42612a920ee0397db47e3592e4f7ac9b5f19f827061247c028b604d040060000000000000000000000000000",
          "f13faf1d822125111e58e80cb915075e8a760bede565f09084819adfb810532f20030000000000000000000000000000"
        ],
        "siblings": [
          "60113a153ac499d2edfba7987c16cab7ce931091d1944bfaec4b2ead67dcde85c8000000000000000000000000000000",
          "f9eca531a0cee24d803841909119965347f892580c3a5189498474023b327bdd90010000000000000000000000000000",
          "10d001489a30c792d0a542a32fbc91d47ee2cec25fa45ca4183b2b56c394a5ff20030000000000000000000000000000",
          "... 5 entries in all ..."
        ]
      }
    }
  ],
  "tip": {
    "difficulty": "200",
    "filter_hash": "701f36a3bf7af7f170ddff5cbf96ae85add46217de2837ac316b92078040587d",
    "height": 44,
    "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
    "mmr_root": "f8d5abd5ac92bdae8591208c4e5eadf17763477c32cce8531d655a340da0e141",
    "nonce": 70,
    "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
    "prev": "bc2ed77aada8b65da17795f30a3f8e0a5c8a484eeb2427d9e666aa2e77bfc026",
    "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
    "timestamp": 1796345040,
    "tx_root": "28d7a3eb16526fcd7491631a5eed34b7f44b6f6f8144be49578001a4271b00f3",
    "version": 1,
    "witness_root": "c265102e82665d170de78fbdf3b2eb641457d5aadd54a454e622ab03c21cc8f6"
  }
}
```

### `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Request: `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Response: `200`

```json
{
  "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "balance": {
    "confirmed": 1417965982,
    "immature": 0,
    "unconfirmed": -5150000
  },
  "commitment": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "first_seen_height": 5,
  "mining": {
    "next_payout_height": 45,
    "since": 41,
    "unpaid": 306860807
  },
  "names": 1,
  "tx_count": 11,
  "utxo_count": 9
}
```

### `GET /v1/address/dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n`

Request: `GET /v1/address/dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n`

Response: `200`

```json
{
  "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
  "balance": {
    "confirmed": 5000000,
    "immature": 0,
    "unconfirmed": 0
  },
  "commitment": "be490f1ee917919012ed4eee19e2f911660fe3cffda39064dc511f59a571e85e",
  "first_seen_height": 41,
  "mining": null,
  "names": 0,
  "tx_count": 1,
  "utxo_count": 1
}
```

### `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj/utxos?limit=2`

Request: `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj/utxos?limit=2`

Response: `200`

```json
{
  "next": "2",
  "utxos": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "confirmations": 4,
      "data": null,
      "height": 41,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "reward": false,
      "spendable_height": 41,
      "target": null,
      "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
      "value": 24094731
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "confirmations": 30,
      "data": null,
      "height": 15,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "reward": true,
      "spendable_height": 17,
      "target": null,
      "txid": "7752015c7468d4e83d97f5b439dd986e0fa4254d19280dc82ab0969c99daf5b5",
      "value": 123983467
    }
  ]
}
```

### `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj/txs?limit=3`

Request: `GET /v1/address/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj/txs?limit=3`

Response: `200`

```json
{
  "next": "3",
  "txs": [
    {
      "confirmations": 1,
      "height": 44,
      "kind": "tx",
      "received": 116082010,
      "sent": 216182010,
      "txid": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9"
    },
    {
      "confirmations": 3,
      "height": 42,
      "kind": "tx",
      "received": 169978901,
      "sent": 170028901,
      "txid": "b9047c6e1a1c05afb5f0a85f9e51477db7dd0b8826bbd3e6be2f9bd4111d5f16"
    },
    {
      "confirmations": 4,
      "height": 41,
      "kind": "tx",
      "received": 24094731,
      "sent": 29144731,
      "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"
    }
  ]
}
```

### `GET /v1/validate/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Request: `GET /v1/validate/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Response: `200`

```json
{
  "commitment": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "network": "devnet",
  "valid": true
}
```

### `GET /v1/richlist?limit=2`

Request: `GET /v1/richlist?limit=2`

Response: `200`

```json
{
  "entries": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "balance": 1417965982,
      "rank": 1,
      "share_ppm": 64452
    },
    {
      "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "balance": 5000000,
      "rank": 2,
      "share_ppm": 227
    }
  ],
  "next": null
}
```

### `GET /v1/distribution`

Request: `GET /v1/distribution`

Response: `200`

```json
{
  "bands": [
    {
      "addresses": 0,
      "max": 999999,
      "min": 0,
      "total": 0
    },
    {
      "addresses": 1,
      "max": 9999999,
      "min": 1000000,
      "total": 5000000
    },
    {
      "addresses": 0,
      "max": 99999999,
      "min": 10000000,
      "total": 0
    },
    "... 10 entries in all ..."
  ],
  "immature_rewards": 0,
  "pool": 20270173211,
  "unpaid_credits": 306860807
}
```

### `GET /v1/name/alice`

Request: `GET /v1/name/alice`

Response: `200`

```json
{
  "expiry": 104,
  "fee_to_register": 100000000,
  "name": "alice",
  "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
  "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "registered": 44,
  "state": "active",
  "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
}
```

### `GET /v1/name/bob`

Request: `GET /v1/name/bob`

Response: `200`

```json
{
  "expiry": null,
  "fee_to_register": 5000000000,
  "name": "bob",
  "outpoint": null,
  "owner": null,
  "registered": null,
  "state": "available",
  "target": null
}
```

### `GET /v1/name/alice/history`

Request: `GET /v1/name/alice/history`

Response: `200`

```json
{
  "history": [
    {
      "height": 44,
      "op": "register",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "txid": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9"
    }
  ],
  "name": "alice"
}
```

### `GET /v1/names?owner=dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Request: `GET /v1/names?owner=dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Response: `200`

```json
{
  "names": [
    {
      "expiry": 104,
      "name": "alice",
      "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "registered": 44,
      "state": "active",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "next": null
}
```

### `POST /v1/names/market`

Request: `POST /v1/names/market`

```json
{
  "expires": 1796350527,
  "kind": "ask",
  "name": "alice",
  "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
  "payload": "00ff",
  "price": 150000000
}
```

Response: `200`

```json
{
  "accepted": true,
  "id": "656ee110314bbe977bd182ee1e26ffa9df50720128acfa2d8dc178c73417bdbc"
}
```

### `GET /v1/names/market`

Request: `GET /v1/names/market`

Response: `200`

```json
{
  "listings": [
    {
      "expires": 1796350527,
      "id": "656ee110314bbe977bd182ee1e26ffa9df50720128acfa2d8dc178c73417bdbc",
      "kind": "ask",
      "name": "alice",
      "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
      "price": 150000000,
      "psqt": "00ff",
      "verified": false
    }
  ]
}
```

### `GET /v1/names/sales`

Request: `GET /v1/names/sales`

Response: `200`

```json
{
  "next": null,
  "sales": []
}
```

### `POST /v1/mining/template`

Request: `POST /v1/mining/template`

```json
{
  "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
}
```

Response: `200`

```json
{
  "difficulty": "200",
  "epoch": 0,
  "header": "010000002d000000000000007ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99... (600 hex characters in all)",
  "height": 45,
  "job_id": 3014222387609777,
  "seed": "01108a7027c06abed85cfa46d75f787d577ec9434c9aed06287780663443cfd2",
  "share_difficulty": "6"
}
```

### `POST /v1/mining/submit`

Request: `POST /v1/mining/submit`

```json
{
  "job_id": 3014222387609777,
  "nonce": 1
}
```

Response: `200`

```json
{
  "accepted": false,
  "reason": "solution does not meet the share target"
}
```

### `POST /v1/mining/submit`

Request: `POST /v1/mining/submit`

```json
{
  "job_id": 3014222387609777,
  "nonce": 4
}
```

Response: `200`

```json
{
  "accepted": true,
  "hash": "95c3901aaf28b8cf9b1fda4b2873c400ec052d1ef6dfd5125328e66b015e3d75",
  "height": 45,
  "kind": "share"
}
```

### `GET /v1/miner/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Request: `GET /v1/miner/dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj`

Response: `200`

```json
{
  "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "estimated_share_ppm": 1000000,
  "next_payout_height": 45,
  "recent_blocks": 44,
  "recent_shares": 44,
  "since": 41,
  "unpaid": 306860807,
  "window": 720
}
```

### `GET /v1/shares`

Request: `GET /v1/shares`

Response: `200`

```json
{
  "accepted_since_start": 1,
  "miners_last_blocks": 1,
  "pending": 1,
  "recent": [
    {
      "hash": "95c3901aaf28b8cf9b1fda4b2873c400ec052d1ef6dfd5125328e66b015e3d75",
      "height": 45,
      "miner": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "share_difficulty": "6",
  "share_window": 32,
  "window": 60
}
```

### `GET /v1/peers`

Request: `GET /v1/peers`

Response: `200`

```json
{
  "peers": [
    {
      "capabilities": [
        "full",
        "mining"
      ],
      "connected_for": 0,
      "direction": "inbound",
      "height": 0,
      "id": "b796077d",
      "latency_ms": null,
      "user_agent": "qubiqoind/0.1.0"
    }
  ]
}
```

### `GET /v1/netmap`

Request: `GET /v1/netmap`

Response: `200`

```json
{
  "at": 1796346000,
  "every_secs": 60,
  "network": "devnet",
  "nodes": [
    {
      "capabilities": [
        "full",
        "mining"
      ],
      "country": null,
      "id": "b21d2c85ecbb94d29c7817ba1c273377",
      "kind": "full",
      "last_seen": 1796346000,
      "lat": null,
      "lon": null,
      "state": "connected",
      "version": "qubiqoind/0.1.0"
    }
  ],
  "nodes_total": 1,
  "observer": "What one node observes from its own connections and the signed node records it holds. It is not a census of the network, and it contains no address."
}
```

### `GET /v1/stats?range=1h`

Request: `GET /v1/stats?range=1h`

Response: `200`

```json
{
  "points": [
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 2,
      "issued": 1000000000,
      "miners": 1,
      "pool": 994148255,
      "shares": 1,
      "time": 1796342520,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 3,
      "issued": 1500000000,
      "miners": 1,
      "pool": 1488311739,
      "shares": 1,
      "time": 1796342580,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 4,
      "issued": 2000000000,
      "miners": 1,
      "pool": 1980544897,
      "shares": 1,
      "time": 1796342640,
      "txs": 0
    },
    "... 43 entries in all ..."
  ],
  "range": "1h"
}
```

### `GET /v1/stats?range=24h`

Request: `GET /v1/stats?range=24h`

Response: `200`

```json
{
  "points": [
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 2,
      "issued": 1000000000,
      "miners": 1,
      "pool": 994148255,
      "shares": 1,
      "time": 1796342520,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 3,
      "issued": 1500000000,
      "miners": 1,
      "pool": 1488311739,
      "shares": 1,
      "time": 1796342580,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 4,
      "issued": 2000000000,
      "miners": 1,
      "pool": 1980544897,
      "shares": 1,
      "time": 1796342640,
      "txs": 0
    },
    "... 43 entries in all ..."
  ],
  "range": "24h"
}
```

### `GET /v1/stats?range=7d`

Request: `GET /v1/stats?range=7d`

Response: `200`

```json
{
  "points": [
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 2,
      "issued": 1000000000,
      "miners": 1,
      "pool": 994148255,
      "shares": 1,
      "time": 1796342520,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 3,
      "issued": 1500000000,
      "miners": 1,
      "pool": 1488311739,
      "shares": 1,
      "time": 1796342580,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 4,
      "issued": 2000000000,
      "miners": 1,
      "pool": 1980544897,
      "shares": 1,
      "time": 1796342640,
      "txs": 0
    },
    "... 43 entries in all ..."
  ],
  "range": "7d"
}
```

### `GET /v1/stats?range=30d`

Request: `GET /v1/stats?range=30d`

Response: `200`

```json
{
  "points": [
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 2,
      "issued": 1000000000,
      "miners": 1,
      "pool": 994148255,
      "shares": 1,
      "time": 1796342520,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 3,
      "issued": 1500000000,
      "miners": 1,
      "pool": 1488311739,
      "shares": 1,
      "time": 1796342580,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 4,
      "issued": 2000000000,
      "miners": 1,
      "pool": 1980544897,
      "shares": 1,
      "time": 1796342640,
      "txs": 0
    },
    "... 43 entries in all ..."
  ],
  "range": "30d"
}
```

### `GET /v1/stats?range=all`

Request: `GET /v1/stats?range=all`

Response: `200`

```json
{
  "points": [
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 2,
      "issued": 1000000000,
      "miners": 1,
      "pool": 994148255,
      "shares": 1,
      "time": 1796342520,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 3,
      "issued": 1500000000,
      "miners": 1,
      "pool": 1488311739,
      "shares": 1,
      "time": 1796342580,
      "txs": 0
    },
    {
      "block_time": 60.0,
      "difficulty": "200",
      "fees": 0,
      "hashrate": 0.1,
      "height": 4,
      "issued": 2000000000,
      "miners": 1,
      "pool": 1980544897,
      "shares": 1,
      "time": 1796342640,
      "txs": 0
    },
    "... 43 entries in all ..."
  ],
  "range": "all"
}
```

### `GET /v1/health`

Request: `GET /v1/health`

Response: `200`

```json
{
  "block_time_avg": 60.0,
  "hashrate": 0.1,
  "hashrate_change_24h_ppm": null,
  "height": 44,
  "nodes_observed": 1,
  "peers": 1,
  "reasons": [
    "one payout address was credited with 1000000 ppm of the work of the last 720 blocks"
  ],
  "reorgs_24h": {
    "count": 0,
    "max_depth": 0
  },
  "seed_resolutions": 0,
  "seeds": [],
  "status": "warning",
  "thresholds": {
    "block_time_max": 120.0,
    "block_time_min": 30.0,
    "concentration_window_blocks": 720,
    "hashrate_change_24h_degraded_ppm": -500000,
    "hashrate_window_blocks": 60,
    "peers_min": 1,
    "reorg_degraded_depth": 3,
    "reorg_warning_depth": 6,
    "top1_share_degraded_ppm": 333334,
    "top1_share_warning_ppm": 500000,
    "top3_share_degraded_ppm": 750000
  },
  "top1_share_ppm": 1000000,
  "top3_share_ppm": 1000000,
  "versions": {
    "qubiqoind/0.1.0": 1
  }
}
```

### `GET /v1/node/self`

Request: `GET /v1/node/self`

Response: `200`

```json
{
  "advertised_endpoints": 1,
  "dht_nodes": 1,
  "inbound": 1,
  "listen_port": 52652,
  "listening": true,
  "local_bans": 0,
  "mode": "archive",
  "outbound": 0,
  "partition_suspected_since": null,
  "peer_book": {
    "fixed": 0,
    "new": 1,
    "saves": 0,
    "tried": 0
  },
  "portmap": null,
  "prune_keep": null,
  "state": "Degraded",
  "uptime": 4,
  "user_agent": "qubiqoind/0.1.0"
}
```

## JSON-RPC

### `getblockchaininfo []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockchaininfo",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "chain": "devnet",
    "blocks": 44,
    "headers": 44,
    "bestblockhash": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
    "difficulty": 200,
    "time": 1796345040,
    "mediantime": 1796344740,
    "verificationprogress": 1.0,
    "initialblockdownload": false,
    "chainwork": "0000000000000000000000000000000000000000000000000000000000002328",
    "pruned": false,
    "warnings": ""
  },
  "id": 1
}
```

### `getblockcount []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockcount",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": 44,
  "id": 1
}
```

### `getbestblockhash []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getbestblockhash",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
  "id": 1
}
```

### `getblockhash [41]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockhash",
  "params": [
    41
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
  "id": 1
}
```

### `getblock ["af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "010000002900000000000000da5b912726536e9ccb8002c7a66e781c77e961f7... (75112 hex characters in all)",
  "id": 1
}
```

### `getblock ["af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "e52b341bade00bf3ff535e0a09123f6156d3f722d7ca026674b15157990a4fc5",
    "witnessroot": "cd1de065a5f7256671ca801b2deb73a46da4ca550add65cb8e73f2ab21fc4d22",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": 61,
    "difficulty": 200,
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
    "nextblockhash": "e5f45f357108ad9934bc283fa3d7892c29cfb89f5b0380c3646bed66a19c029f",
    "size": 37556,
    "nTx": 1,
    "tx": [
      "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"
    ],
    "shares": 0,
    "payouts": []
  },
  "id": 1
}
```

### `getblock ["af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",2]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    2
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "e52b341bade00bf3ff535e0a09123f6156d3f722d7ca026674b15157990a4fc5",
    "witnessroot": "cd1de065a5f7256671ca801b2deb73a46da4ca550add65cb8e73f2ab21fc4d22",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": 61,
    "difficulty": 200,
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
    "nextblockhash": "e5f45f357108ad9934bc283fa3d7892c29cfb89f5b0380c3646bed66a19c029f",
    "size": 37556,
    "nTx": 1,
    "tx": [
      {
        "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
        "hash": "327b8fa6194063a546fdb5f0b607e1f58fa27b3b19a0230634eb4be834e3b5c0",
        "version": 1,
        "size": 37244,
        "vin": [
          {
            "txid": "77050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b48e0cd4b",
            "vout": 0,
            "branch": 0,
            "signers": 1
          }
        ],
        "vout": [
          {
            "value": 0.05000000,
            "n": 0,
            "scriptPubKey": {
              "type": "policy",
              "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
              "hex": "be490f1ee917919012ed4eee19e2f911660fe3cffda39064dc511f59a571e85e"
            }
          },
          {
            "value": 0.24094731,
            "n": 1,
            "scriptPubKey": {
              "type": "policy",
              "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
              "hex": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4"
            }
          }
        ],
        "fee": 0.00050000
      }
    ],
    "shares": 0,
    "payouts": []
  },
  "id": 1
}
```

### `getblockhash [40]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockhash",
  "params": [
    40
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
  "id": 1
}
```

### `getblock ["da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",1]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
    1
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
    "confirmations": 5,
    "height": 40,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
    "witnessroot": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46",
    "time": 1796344800,
    "mediantime": 1796344500,
    "nonce": 84,
    "difficulty": 200,
    "chainwork": "0000000000000000000000000000000000000000000000000000000000002008",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "9b1aba98cdfe9413bc047937be9575f420913add36da5ccb866f81213b327f88",
    "nextblockhash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    "size": 308,
    "nTx": 0,
    "tx": [],
    "shares": 0,
    "payouts": [
      {
        "txid": "a14312e3009613133e09d853b7d6d173791528a6fa7fa8adfbfb8f82b7dfec89",
        "vout": 0,
        "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
        "value": 3.45458635
      }
    ]
  },
  "id": 1
}
```

### `getblockheader ["af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockheader",
  "params": [
    "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "e52b341bade00bf3ff535e0a09123f6156d3f722d7ca026674b15157990a4fc5",
    "witnessroot": "cd1de065a5f7256671ca801b2deb73a46da4ca550add65cb8e73f2ab21fc4d22",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": 61,
    "difficulty": 200,
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "da5b912726536e9ccb8002c7a66e781c77e961f7cecb7e0bdbfbd622cbd606e3",
    "nextblockhash": "e5f45f357108ad9934bc283fa3d7892c29cfb89f5b0380c3646bed66a19c029f"
  },
  "id": 1
}
```

### `getblockheader ["af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",false]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockheader",
  "params": [
    "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    false
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "010000002900000000000000da5b912726536e9ccb8002c7a66e781c77e961f7... (600 hex characters in all)",
  "id": 1
}
```

### `getrawtransaction ["2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "0100010077050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b... (74488 hex characters in all)",
  "id": 1
}
```

### `getrawtransaction ["2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",true]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
    true
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "txid": "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
    "hash": "327b8fa6194063a546fdb5f0b607e1f58fa27b3b19a0230634eb4be834e3b5c0",
    "version": 1,
    "size": 37244,
    "vin": [
      {
        "txid": "77050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b48e0cd4b",
        "vout": 0,
        "branch": 0,
        "signers": 1
      }
    ],
    "vout": [
      {
        "value": 0.05000000,
        "n": 0,
        "scriptPubKey": {
          "type": "policy",
          "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
          "hex": "be490f1ee917919012ed4eee19e2f911660fe3cffda39064dc511f59a571e85e"
        }
      },
      {
        "value": 0.24094731,
        "n": 1,
        "scriptPubKey": {
          "type": "policy",
          "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
          "hex": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4"
        }
      }
    ],
    "hex": "0100010077050b92b7583523e8bf99b2f416a3fe5c6903bb9e2cc6aba813fb0b... (74488 hex characters in all)",
    "fee": 0.00050000,
    "blockhash": "af1af7fe0ec393ae051851a0fce77aa173db79eec3f22203c4842a21bc4bcd79",
    "confirmations": 4,
    "time": 1796344860,
    "blocktime": 1796344860
  },
  "id": 1
}
```

### `getrawtransaction ["ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9",1]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9",
    1
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "txid": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9",
    "hash": "03a4a23c589f5cb82623632aa7f10b2022e3a76dbafbc5bf4e71a0021a72d950",
    "version": 1,
    "size": 74471,
    "vin": [
      {
        "txid": "b9047c6e1a1c05afb5f0a85f9e51477db7dd0b8826bbd3e6be2f9bd4111d5f16",
        "vout": 0,
        "branch": 0,
        "signers": 1
      },
      {
        "txid": "a5c4e94b06ed2bb6743c1a2d7a0b8e357cd43c7c1d74310f48b0ae1ff2fde7eb",
        "vout": 0,
        "branch": 0,
        "signers": 1
      }
    ],
    "vout": [
      {
        "value": 0.01000000,
        "n": 0,
        "scriptPubKey": {
          "type": "name",
          "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
          "hex": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4"
        }
      },
      {
        "value": 1.15082010,
        "n": 1,
        "scriptPubKey": {
          "type": "policy",
          "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
          "hex": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4"
        }
      }
    ],
    "hex": "01000200b9047c6e1a1c05afb5f0a85f9e51477db7dd0b8826bbd3e6be2f9bd4... (148942 hex characters in all)",
    "fee": 1.00100000,
    "blockhash": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
    "confirmations": 1,
    "time": 1796345040,
    "blocktime": 1796345040
  },
  "id": 1
}
```

### `sendrawtransaction ["010001000eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c04024400000000010000cb4f6207000000008802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a425000101000101cc3026d27dec54e8268206520aa770d99163aa309f824e3c155faefb01fa1cf90000010001016b8ac3dc94358cd806b47424f9d4cabc80554234fdebf6f216be021c313df417fc24dc51ff93917b798345f7da26c240bf39033f2f2cfccc70871cefd2478ce37f19965ef0288729e1889a48cf38f416e45236dc8dde8c9c22295b3518dbd5465761f3b7774b410195460bb4013376a7731be1dae97b7b527f423e1d569027acb016c869dd23995ce27d14c1ddb75a94eec9174a39a7c66d6e054711f120f6e5a9b067d224969200c9b5ba63ce7dc20853f02e369bc5be140ad3e3e30435af11dfc322783e9683bd23d7ded92ffebe27ae60c04a8e1d69c4a0d39b4912c7f05cbe5cc07dc86a0df8386879ac6767b450733cddffec3101bedf4f264fb36933a678ad41f3781a4913705a63986b84c9029173e8316b799a8cc0250f80b3f83a4b00d2e320575763a9a69cb028834655f552b9d520d7c34b90fc4a2f75a85c3454472a943dd295e1a9f431f99653fd3e6da5ea45c44b886adf8138546aba8786293dd376aaf647b3aebf502e472cd3989a2a60e3382c82c91b17c5facbde1e4abd3a7785767bb01548c52266b540906d744a8904c54a807e88258d8f6d187ce5b5238b15e53e927295999973397048e37f55729a6c6bcd0333cabd635319c76cb60814b802e5decb53bc70dcd38d4e92d6109cb60914c902df3e8ec444e9b4f02cfec1b9ef9d09624be5e9bfd37ee1f7878ec4dae10f3c0fb1e902cb7cbbe19d8545686247eaa5b1306b56d3593e1545bf3a6088d62946d726ddae89e107667c54fb75966af11b300391ca64ef29b5088429e413492d54833e895d04269b5e207bc0590f7b186e1e5b8ceea926f007a959917e66406defe80fda1c892e20b6ce0fa6da58013d63d8396d38146b37b40c8ea595e4fc6da53ca486fa812b28b1cfbc9b67bd940a3defd6acd58ca46064386a0e3cf5088180ef9e6d1897a3d4f1665cb3269d06fd0e8bff1a98ecf3040194c8150dfcb09cf98ef47c37ec2d099f666f8a149d06910d20c5cb6e9b7a56541724063bf25e347d970ced53e918c3b5384e0b32054bfbd59eb90fe279ed5e8c887d3ee2d9e2e624c947b3745288d25ca5965a1d9bfc5a22d1b5105a56bfe61f6e2c8e46b4410a8c89e08f18b7cab1839f33b3f61bc3d13f1004bc719602e6418c13a978242c28ffd87302e8a3b984ebedc4b05b63a694a2e7fb8c200cf0f706751e887aba7b00368dd916d6eb1458f8c5af6d93746bef1476b7d83d75458951f547643a6724f19de87f905d7dc44504ee88bb0b1283a487dff62c0ee5a992e04271fe4037722ae9d98324eb21efbfc9da4dff60cb5051fa3c531756ac4049c13f70347268e693f76eeeb8953515d51e18e9d4444f3914fbbfb137bf1c62e747e5652d48cb34aecaee4828224b70d14fe4718b34dc463e2c7515542dbfd7fd5ffd801e019ff68756c1276324d9bcc51c4c04cf90df84f5e6c46bb2dc854950952d51aa29a54b19dd586542aceacb5cef611b5a54a1b0de1744328a551ef46707fb5752779afa96fa207d2ae0ce9eb64a27c2b867178bcfe77cd6326d1be81692e4691ddad17d900a1ea5a26456e6743ffe0661b8be2a0dd1e2641619caa3d19067faa6106c2362aab388941b458cef382e864f9219ebdfe8675d3cf6517c0f57b86bb1b8fcde103d645a9128bcad90b482d014337c553c22283d8ee560152c86ce7e621f7403f3cbb1151b207cb48f3543b5b6e37b920acb6c5f4a6e6905dc7b7cac3ae4bc3debb50892809a62f87bd26b6cea2bbc749895f50fd2840cf7e36f0afba207f2f558a0d0e2419a9344a4822ad25663aba395494aa037a81ab22e7fb94300266369b147a6435022c130e38d381baeb4c8b15c5ed9eaa2a1216c3cbfca360e2a371c3417a459076d2e1aefebad0f6c6f6d1c5112e49704f321bd59ea6a6dea5a1a4dff8c691d0e805df719685c495918fd649703be8d7a61f0c88857c0c85aa1f0b2490bf9e5352e0125bfb604d1098d23ae48075bad140291de3c64219d629238183506ef8cf699d04a16a7c38307f10e70e47d531070efc971fd20816487327548eb88025836256aea79253646a09eea72e253025df79264dee9aca12a03ee917425008c93cadf0ed7b9a789eeb14ae15f3c46be45a93e9b5fd4210aa927c36438022501067850bb9cac94a0182087452a9fc3fc46ed4a8001d7a91eb3eaca1db64a9f6318bd70468e1b78bf8584d61905c520d7945c25bbb3554a40cb6683f370914e16fa834541ee8464e9515180c094a00e0d552378f456af69150189cc82a2799441f9348d149250196a7930fcaacf6f06090fbd51289a1554783ef894a0b4aee4fc0c3703bb1c559add8601df79212a444e30eb675d1c140cac1680229acecea213416a3af416ceee287e2eac3d7c291c8f3b125589b019903e788b8f9d7362ed1980fb4f2c014ebc699c7c576b4c77ec797d00f3e6f0eeae21c29c338210057094a4ce485ba6b4959220b9585643f2e169f8ee7be0e1c304f42c69d10f0808785cbee135c72aea085851ea94fb48ab3344b7c3834c38b95d15fc5751d3aa5a91bacdc042b03c908f613f5ddc8415617eeeb06afbc90a4c326f5057d7ae28f7236b219c74caab5bd1d49d31249985fc42926df6bd1afc547721b6c9b42d776201e09101b5d7233098a3fc797d390d281b2623f5489500ad211bf34f9377c1f9ffef41f31b68dbc430ab3c493e3617564c162207e9939b12565ff9f299729c27327b0619a7abfb5f1f9f0f19b9419086664444d7f303c7d75b57e50469b92da86d765cfaa1ec16b414144fffbd25658ae8904b747b08fa76754ee9d35ac338d89de77d84e2fcd359e8eba0d6071f32787fb119042abc9a7e04ec90dc4d4ce2d5f41b51cb8989cb1133b179ad1d7f865067a966882b0ed41e9c97e8e0c5d339fa11bd344e5c054080b2d74b6030142fa12843ca6f6fca3ad61d859bbc4da8fc76d73d3782c26056b59cbd170a261258e6595a123b986742e0a7f42bfdec50ff5c02f5c2b3f4703f900f3438af40869df61c3849a5a1c95c1b94a2e3c279af009eaec27cca586c0858d5bae4bd2718ed0c0b5bf91739c0a9a02cd8f353e8b3a64d57e21e57507f39370dd556537f23a95ebe0f45f0c33daed01b0502846607e2f938eac2d6e472c36654a385698fdeee9bdbb8750a90542413d4109e72541310036303f7825e048caab58ce668736a64bafb8973073e813ab9c75711d738982035bbb98661df10a28c591461ab01be7c7bca6186fbc15535f290475dc10f39be24b04fc15c9b84dca4d1fdc12110b514aef83d45db09bf717bb3f3631a6ae0bc1b1f90a39e395a536b1bc13ee502ffa7a326973cc8c620848fbc8cfbff6439136e019490e388a760eebd18e9feec6156144938492dcbf97ba0daa7f50b851ea108135e1205a7bce3eb31fc9886ec85d5c94e90c2c1d21d7b8e6e57496e0d7f8fe7da93fd84ace799940061a5fc1d138d0a780136a241caae8da21b257317c192956c109e0579902c0a117bd66bfe9251ecdcf5ae98e1db2492c03b091984d83dd524cce31bc9111581c56b37d950f0bbde5d891a9eb3aeac606a6a981c3670ddeb74307330671eb48275f139a6eba96eb17d379a33a6d27d5bdc525247c97b26f6bb1ae606a05e9549c2bd7aa95f29ffbeae7b2035d42ab3774cae8b7b586e2bc66e5862ad243b783c808ca7874f8f629c6e39834d0988b7e59d4a575c44baa1ed39dcfbe77f564bc96857b5f3e5949e2a492596e730058f786b9a8612ea4e6e567aab1e97888f54e5952feebca0ee7fe615078ce8a1c1ff6fe4bdc790418149f17c5f6de16a2bc2c629316a911bab40199ccc5cf2f1b59391d7bf2728675397bb29f2a77649320f193ad92007b00ff1b153982da3881ba016b307053c5f3bf1a791d9d615dceb48fb81cb5358c2e2b03825986f5659b9cccd6ee56497753c9ee3c38476c4b431a41d0dd12d398714b4123cc7dfc2fe0ff3629c3b283fceb58fe864b00690d39830ba01dfed389376df0afd06a59476966a740ee27e575fea38dc51204ced8bd96c83bb7ab44a5600bfee6725b30134ddf8d85db927b103d3280cb9368e06a6ba1a9a528852d10638da7dd9398dc8140fd3adef6e21320c502b786f39983fadc422b4b69556c47e773782db68d05c955f9b678648bdc88d30c6a11abe4e4a3fa5c658790ff2e85eef0016a93a47a68bad22c8b65f7f0041f0d16d523bb1cde62a6bc762eb91fb03eb09b20005cf72cace9f36ea118b91ccd193fb73787d89eac177ccfaf4bb3bc0192a3e1864de20873bddd3d07e9cc27f5fce1dda6123804e5cb6188d59a8c4e39622db318651a996ab6fd8b493b67cab40dae25d4132007842782bbf22a7838bd52af84be8e82c6cd003746ee321dbc993bf54eec9da3ce8f0dc61b5f081aba9d3d0b7b1cdd0200fdb1c70c09db758dc52de7f843fa68e317dee6a35d29e872c61e856cff4a89e0f879930f65d20512e560c6b2d0f093db48610716504e7fd09a4a85162ebdf903f9be906c82e8f9308173ee7ebab13b409b53a7163a989982e2df3a7b7aff5d6519621e53c12576ddef7c261718da9c8b2c893b96a5ed417f2bf8c97bf1e9a310f3625f61c816818cf67d5c3526900f76ccb070ad3ea766025d7bcf659b1c4734b27b042da649a9eca829b23ea972f9ced415257f7ea4287ffd1253515093683a64a1b5f6860ac2d134af3c49628d46fdad1420905489f3c0e45e4a039455072e7e2b095d38fcd431326144dcadd33c0a759cf76b0a628f3eb52822837c1599a54a580b72de3a4208fb794290b1b0d5433d3419e983996c6619cd8d38360129792357f7c06c8e9362b4593efa7e5a122b64a71b9e2125b1b433010bea3ff9b2c4a9d77372acbd5d378f3412621636c4ec484e8e946ac9782a9f88fcc9088fca2ee2a8178b752a5e4b1202a97696a3eb9b962419c167f4e31b5b8d40e78531998e5c587e31f25c938f6f9f423136c144334916bc3ea15011e7f50b3a3ae124bc3de4038282182fbf0403e474bc65703feca7644f50456877c1df91ab84fae80d1eab7fd11bb273249a5ede2f78ef12b049b3f0c4741d315c0f71f6dd4f556c340119eab591664a6f101dd2f3ef0146eaa5eda0166a4bede9781633157807228623518ff72b66243b9ec3c015d068f99e55836b523528849dd26ab06e7543de8b68d579cb19f14fd27a8a1793985426a537987cd6f982e9160b0e781664d49bc23a62149d90ee6494737bc6534517c29aeec6d5589e867332aec7d2c6e83957b4b932b7a736a9198babbfd7a71b13a77ad18f7418ba6d6edd4ef751c7b939f65eb7a1c6fcd7feeb29f782fb28c1022499e681821a19a8bda81a2b9e11ce938449e110e8f597fdc400567db9ca7f47c9fd37f0f0c7f6bd9f50a7cfbc5af70d192fce058fea5612b90ff81aef077e87cac74960da1af0b5a9beca2baea8e0bcc69b2c6ecd3f5da6b7f8b72d991d020acc9972753e8318e0f7a02fdcd1add6c278483c800cc13722199228067f586df9f7ec12e59e2dc8af9b2eebd721ef57506a23971c2603b8c0c52ac08a2cbbd84293e285c1f059ea6a50798974b5c685416f0db1f5b33d59fade278ad2b3da60010244f30a7efe0069a2bde5c728711021d3b795dae583d2d5d47477b0b6faf30c93430adb4386a810870e7fdbe2fed307c2f9bd88a89864b1136c91b1d2ecbaebc26a9aa5b99563a99470727b3df7ebf0255af9538f893a1e599d6ac1f75a34372cd342482c5368bfd3597f5be0c839eb53c4c721340f8832503e12e0c1200e602d7648d5e00af6c55424bd8aae3e98f1559b64895c20d7f05fc7c5d88109610fa32fb8eb95df3bc9201e78a4ba26dc720e90489c453bcca49b30608a9fdaf2e601676695f3e5657a3867346a124cee2ec23fead074d414051c00c519658ccb493d5eaf3ea380cd25e9b87957f4464af9152948bb268dc2fa390bdc29539aedd325a6f575ab4f23565e0347190263f7c1b50e16e89bc43f5a158ef44102f4c657354464cc86db195af00ff4b05e65f1ab2fdf1948218ec0027885c4b3b2827e7a653602a4750197674173357cdc3d0d6c2fc508ff94403f66b3743d50b376ea7535e05bb539a062ecf711fca6601b29ffc75385b557259cffb3a10037bbfcc1d9127be7c75405d874608c8a04e93f3d4dbfdcdc6a1a5bf303a7435356f9a6c0fbf38906d8885d5d1b200d52bf215c3c44e12813c0f6df61bbc24cef5a42ad7be20b5b94f20f5f91a29f10546b2a689d66e5c7ce49793dbfb69ac97ebe21e6e23e43b82f7116c131ba67cf3eacda49c4282c566ec7b61111a6547f11e66a2cab83ecac4c815e09bd78026d9d2485b5e57fc3c0098e8ca04ef377e5400254e0ac820efc5b57add304b51fb2cfd02fe918eae41317e825b42c0ba0fda0975ebbd759842f925fa623a04dcc80888744095d466599184c6317e716642b7672342ab9408c791473a72cad82e81a22926b892e00851a467a15a70f5310ca08ee01addf034c572dc854ce2659cecb39c7909f0ef488c9b4d4ee5b0139725944ea43aea9e0688ee50eb56c07a2c151f6f6a84be4b6b0bca70a39ac2b1abd885be12c77eb03d8154db705b470f2a307def160a2f0dc1386c794797a34307bfb41435d764182bda3e0ccd3f3e1951f2a0bffc2e9c6fe6c32a411cf0ab0eeca654d7409eaba22035e591c6a9d7f616cd7490a00e4e363633889b04e967a2a9625577ece48bb830336c225c7da91d8bc209f57ce1ce21e67866b3589608f22ff665176d3b965df282d422695e7eda86e948b29a8464f1bcef31aee62048c98221b3ece89808090eae34e6f9e8f3aeef5f6be98a7299f214520b9b8f6b44d5611d5141f8acb5332a47b4fc7b7a8699f5a1cfa30460e4fbb5803ebdb77e9c05a5446dc3e2be30578b5ce463d470d20de82be7af4ba0048e2c9dcf78d8d3ab422c7c222c8a54a451da1de28fbe597b41ad233116558a148d9c77ac01b2bf307dc60ac3c32c764fa13daacdc310270c58009a7d4a3f272f4f736695d868dc99272b40c58ac9dac4d4a1d35c49d5fd20e15bae27c3045d767d2cbb1ebc54cc9149d08a1d4673c790be406df7fb8f78815a547a09eb364bbdef58d5efad5f1621dd2d29cd595639b2abe952fb65ce82d98db1ab176f1458b25e9457caaed7fff343fcb01a98ce75e5e39b5cd9015435bf41ea78170b2e84d01005434108ef95e347d4af2e89dd4b69ab28da8c109025c1d5911ebe23866d432a3ada015caed081835073b249760a16b2314c535c8a2253e87d53965938acd22d46b20943e9d4bc70af21cd6953eb0cc09932ad74dd49c465447483b5c689d54cc074e3a32210d67e0fa5884e8c8892b928d413e924f2332e4438a5b1998c1fd1bffaa1587a3c9de7465381f0fd0622ebfe549301935a56afcf02bd07bf4a0e04c22adcaa1a9d01cd0bacf2873023c4f9077d6ab3512353b623a63a4a6d233dd136447b1adf98466b3f627fd854de5f62170e44ce4e8afe5121c26ce70d0024375511b4964fbff9cf71f93b0cb729b35c2c03c66466649ee024896d7e3a16a05ed328c5a1e8fe48ea1db679826820b8f5f2c8aafaec12c2199cfc749a1c13f304aba0de662a80acd14b69b5a1639653f0e763d1f7714c0107d2aa64d4921f487363864db5ccffe1f0e95cd5114e1a7e112f53674fb6ef3e79c8e35cab4848afde5908af0ba8af11012256fb46662ed35914b57ba678ea2e91a18c57412866cd6f685011946b6bc9906db7d667597b162c8808749dc0477b719656ce383de3f5235d1b97d377a1dcd82dae2f5ee59ecef03163d115cfefa471d9f896fc00b6ada062d441468522b9e174d7d700016a70e8af012adef912583d1d658627cf420ff0ccba6114f8ba984dfcc0977130fc137b1e1aa3a4c09120d5bc17b5fb18c11bdf5235196b7f3558b9d921277e03e71352929b7565eea5b173b415d909e1c32d60c86f6fdb801ec55e2fcc2aa48532ef2951eeadbade0e04949233750230d808241e1db204b6cb2dbedcb40d6296560241d804acbf287ff07b3c8ac6cf027dc52cdd5e887f4569812379174eaba3de9756b67c0342ba77d20284b9112e9dcaa4b5a4d037c6ea2d6f2ad53c3f9a67d680927e4b6da162e3b1cfd02fa210c0ab0545536678b92f15612af73beee8facb4290ecf7acaf92efdec3ef6d2bb620d44d205780e2ddfb83de9c7e4a114cfb64cd603ebe61931fa172f833b62818daefc78f2d19041ebf7be8bfb186513fb317dbfc07d3cf357f4e2e3802ced4e99af8051103c7983de788f2f504dd08ce7407dc530cd470d2707ba1a0eec2d9de98081847d41dee5a8a775a795250a74a42ca32de3410472ba4dcc5a561960d4a3a7338a423d5ab4562fd23a8ea81dc883ce649139ac028c025758fb6e082a6ce32ec27cf32ae0c9efa71eb0cf1ac69ac2d0df6eb6712b9de4cc8528bbb7d57184ec29ffb125f56fd918818d987380fa11ac8a48e3299627f7d0b3c6008a1edaa84b1262321ff0c7b643760c155571cffaa70b3c2f7d771d30e15206df17e60978eecdb3217863a9ae4cc1751c537ff4979756cd0e409a688aa5a6b53c92ec9a8bf2a968917689eb945f10de4dab8e2651cb2a5da403a199390cc08a90764aa73717bde6d54ee92f4893dc2e29b65babbac20b4d543310bdabe8f28baf7bbe671c740cb46eacf51959e3d17eafbe6761bda0a60279e366e09686499f16aaab0a8c54f7d50fb5d70d8c41f711a605b69f1d6c118a79a936eea5af5af674c18392329a758822ddfe031a82475d7c4d2c6ebd28799f70569bea6f700edd52946340583a54fa64bc0af8e253bfbec23024bb84aad2db48962fcaf8478861ed23c6ea140b8a170c7496a461bf686d35500b58ff0aa6ef95ad8e2a3c421a84828ee0932933d8a1e83ec1463cb9c3fac8fbd4a370277b002c40d260fc06568eec4bab011e9796e20588353e885bf81914edd9510770f914a1b49cdc7d57e8b06612c9f8e45d778748e5fbba2e211cb326891c21177562fc88c14a9e2a07e2b39f66313ed3072f86da823536a148640849b084ff2b3e6d8a1287e012986197b0053c909fffee9c02740f817bf08ea9ce7181d551de5a0a9e0687881698fbd4e0dc0c55722344c76e983af714c929b38fafcbd7660251d29988a040dc8c95e9f6f34613056079608670e77f9da215ac2689d641799379dd965c58f3371f9bab27266234f86b499c1fe98bb9f0d8608ae16b0602349d9fb0f10ac80f63de8b4a863794066e33600a60f66f7001fa018a103b2acaff5d6076873321283643d61d6eccdab2232d734620810e6ca36d77e536405a7ab371440e2a8b9aaaa8b002ecf50cb599cc323547aa697e05b2041268ac4e78ebcef586a0c20955fa68a189b852a98a9306b130c3693a9e7f9718d7334bdcd97654204f0526da4c419e61ea00da074efac37e4edf83bf8e958fe31be2155f5215386cfc103a7faec2cd6b35541679c13e15a932f115f06823e52e187fe21fbb1589ce6e8258c62b69448e37644743a848448582015a697e9dda1d7686627d28d95b6d048fc025b1148f9482522e47546a6267883c679d52cba08d3b5ee816b7eb1f99147b69d3764dc9bb2e55a7270676a01d16f240d8218043ff6a61da34b9805adcecd0a389442a326ff1acfc0f14b8928c1f65b9c50392968a90434db53239fe7f7d9bbe57126db6e9e7e83767b0402099dc247f6fb1ed3238af042d06208698ab42ad423cdef843ca9b372dd7cc43f2d7ea000edd9917474e6967dd1a4034bf6ad7c73e84e6ee7413e8758e31fdbcdeb106a899dafce3bf9c2b088f63106a4a8a76ffef08d092f46bf829606940efd976ddee36d308fc8dd90d44914dc664ec89c60e3241ed9d7ca4f8aef18f19fae889ff0a8b67be7c49b8bfb194ba7e6996ed1376d1c97037df51ddb833790d86d387a997dbf51fb0c035975d098b7823b2bb5bf3b2148cfc55fb00be988969aaa3bcd18a05fdc62333bd5a05224885e0d463b47a9166409e5b66d6604272ae00a66908425b46b2c8a0f047b9c2f1109a887ac0a8a1389139bead0b03f60a4b78492e077a0e25266d4169f8ad164fc6ad061db9c3824604c7d88d72a7b9aac961c436ec8d1d5dee5f904a9b1000b1b25365b22292c31556067b0e0244d607d9fa4aae9f7293a6b708aec20252d3e6f9ee4f40311374d6e88bed20000000000000000000000000000000000090c121b242a323a529255024212b806e8a5e15819abed1ce1f0421a011de156356cc1791f409a170a2eed2fdd245c69c42904ce92c1fde034b6304fe486ad1452fefc342808d8cefaf202b699b0d235cd2c44af888646a22efea87fa615e41a9fbf490f65c4db74d99290e5d3a3000e85939d4c36f32f3811d54e05fbe49bc4a4c4a638d583b600062a2004b24bc099bf708206428276e3d90ce5307b4b4b058850a1f9410b7054408b9988649754fa881e668b6a4625c7aeaa9ab54d716fdb68d12b2f111cca56f0c0c21354f78f76325d9c5cb656d0429fb9468c44a0727142d6ded6cb4706760b5f46ba1fa9e99ba89153eaa67dbaddace249d720782457c306dce46ecbc70bbb75e21416c8564916695db0c11f82f5018913e1161fb058d91edcd5c5b8071e0a1fbbdb0a14a1bc481ab711a28fa270e5f48516339f8c3d4fdfb8e97296871263eb5162300724f0f625d33c3a21f56386ad1fbd7f56a8edc2986a0bc3bf9546a692aea525b7b7447230c1d317fa19c768d7097297d8c3017b083b6fa44252c1319f99f065fa06d71e0149e598bb72568899642cc1bd180bbeb1477a33f4c41e91032a2aa2daf15587869d26609df823c8e4f086ef3f1a4de952c876fe614e700285d22db8715b8644832f48336ffd52ec6ad1c828271dca368ceb8d1a212203b08de510ea5de5b99edf6aba76e71e645fad1af59ba3aa0822ae8a668d2756d33f96c48ba19c0c48da944e3b578135ebfea11fcca38d63bd7b814563d37e8c20fde04310d4612bcda2c91aaac88f41a9329b0583c38d4917fd2f6fb5e7b0223d8953a0b1890fddb87d36616e8e18e500c1909cf0f92e8b8b13b4e936c4509f986494fefad2b90f765e41365f97ce39f68049b9e625fe06a6685984ce6c5e12c1540906e3cd95553e2e547c2f2c25ae2e6a66f4a07d68fb980577a517c38d98110a6f4fb2c6b6091d6c3981ff9dbea4c0e7f3faff74dca5ef2cef3400ddf13bf5e2c8275559c05ca33c4f3fbdea8e075626e775989c306a2400bb1b7ad241120c23731b35e6a737dadaa01889bbe04630454cd9163e47619d21ba1938fa8e17388ad2020b4af376de1c9675016ecce307dda78d3ea9fd7536f728111437110513f6dd55adb1755f327ecf2464a5681356e464b61f78cd4909494a74fb44da11d5d2dae0532e8209d5335a7c762d3179e5c96eb31d86bd2720cc7ceb52d531c2f6b02cfbc297574582a3f5f0f25436da948f92819dfe78a25706634cda5f3c3e018aa18f6640111f708ca98da3fb3313dbc59259c2114c9c0403b547b4543eb2c501c09405885330685cfe81b7c1a806e7ead462ed585cc307fd9f4decfa4a2537ad770310beec91b179e2277ba68c277fdadccaecfd0873b69f252d51cbc7a4a14098a06570b5ab9e142bc31331b9368feba01730307bc900c4979bf4fdfd0ba763a46c254678c8142fe78650377fe078e8e82725862b6720ac121ab89f05f87481b12832478d152e574a9592ff93a5464efa166dd3447c48cb7ca86a42cf5267442d13384dc523c5a0638a2ac69b65319f2bd9e1388a017ee288fb78acd3bb8ca764caf0a16f5aa2eedb79520af8c2499cc7e93a3969010b5d4e4c4eff63cbfc2c119b1805b0fdbb85a80c46bfce9f8887e1059ffcbb81fc28f32401712bc4e744f979aa9d84b651ee5077a67278c6aa890a7c40392ae09a0cbefc450f7c18f837a40b1d28bc39965b1492d4baa0f186ddb5c94672b1ff9bdd8e7da79000c6d8fd8d5b9b5013f23cbdfa1cf1df3e9f32f380dcb4c9f99fc5712579e0856ea0736ad4134cba5ee49f21ac2adf236c23c822f463ef549f3471553ca481d189f9df6f163d9791469672de4f8aa8457e9ad55f55a30892d8548bb0f9dc1000d1961055898a4593f068f8ea4bf4f001b4cea1bc8fde502d3fef5bcf18823a961bac1dee0670402747eaced2b00c58da2aebc3824331d3a8a2f866ee7d9a1e9faafc69f1168be2d172b14fd5be0c101154bb132471cbf1556f576451e1814410890635a15fad0ff448610b2ff20022d811ed65eb5db239a7ef3da863e078b0c0e7a9df3230c526ecfccae8aeeba75cdc6e8795e39b613e0b9c019624e4ba635aa2a9eb94b3d3d67bccbfcccce3cf6ff8638e308cab7a0f3c1608cf76b9afdfc06cbf67ecfbb7a19ad6543cadce16426c2974dd18b1b767b94e0ac197d9e41c1c90051f6f6de7bdded1e49c6e9c51c5edbbf4b3c889abbba573b11e84889aaab761b73909577d416d3dedbb473e07a8f61bb64653941894fde89c13620b91dd0f0d6ef4e285eb4978b5828ea73169b21511180482e80143e34164fdf82473c37334ef680c77473b1cfe0a3023f0d0db68251ef098fb9656550f9e29b39e9bcb782691e96a6cb39ebcf82c83fe62a0d838cc5608b5328d07d80d11f6b450fcd3267a867c48c69bd9bfbdbefef0440716cdadbe34deb831906a07755c26712eddfcd7259af2a2caa4c46134973014f0ce6e00d37350080296aa498998fea58c7d8d674cc2163e219fb6531fb7dab78844030638c4651b350568329df61223eb5991a5c17505a69ced5649d5970b330487b9acaa2de037c78e0856a35ed7a836b5d0ce69d5067fe214b86778ce2e05f91f02e69e0a6d912bedaf3ee3d62977bf9d90e35cd94882013a237c54f9548cffbcaeeb2d21ceaca2936f78667321acc2fb9674d6ea12622a5074faac8d14cb360a9dfec617988a24194c65fc0aa9311204155a6bffbc3c3c039edd6722fc93521b1af6d6ed170905a1fb13246c8ff136ee20c35c9fbb0b0e4c473a41a172ff8d48f1ac2bdaecf6bc8b56dde0e51278e81ae5f52726ab8f39a4316b99c45650ecfe5644d04a5c0e22d74570315e6c79a090d2e97e535ddd9f25b9d48a69903a7dc88345a418c0b87af65a64043135fd8a18464b99ccf4e71c9a96b7318b2d175ae3e13bf22506ac38c843d907af0b3fd3fdb041523e5aa30dccf92ba08e2c9b13c1b5191ea509ef1972ec02b4fbb1e16e29ed2d7544471bfb809493dc29c399f215741bac421f599414445c4ef1cf92f0fdb3657f039a0d31271d730de64e31049c3a4c32db8fc282cc15271892b97ba12f1eb90a5c24f153ab2437d53531a997f972b73504fcac87535c71990c688fddcd92b200b082abb1c6eda33533119820895754b97739d2b8a77297c81ff8eb9e206c2a7d7ea95d68f8b090a81dba13f21e6d307c9dc0aa60f8ceef93bf270ecc02fd0748ceb189289eb736340aa30e65950d6ff7266eec16022b8ac654a080eb3c7f92de8a18f12f6fcc3a1716aba3a76ba1b93a179aa66ed95887a7bb9e7328def9fe62af502d0fc1fdab005fd441fd8aedf1ad49d89af4b6244561077c39ee0028ad6df74b90361d8aea7dd9f49bf5328ac0d46049d60ae7dc37f0274532c4ac53dcc02333fe19c8406757796eb927bd2dcaa1f560969ec38279a2c490813ad928033e7dea8b28584ead362ce8c82fd8074b76c07731890c097f6d14a0d3f52fe266aafec37543460cb69aada878468b4872f1e433b5cd9145453b647bc81124ad283dc2955a9d34b5708253d35625a9bffeb0651384a35a5474cc2739e24d3c9602dbc972ac0e323d35a974a87e63bae9e3100f45d3f57051f8c49540ac030f6ea9a9a98dcd31a30b2bac638f9999add97eae21785fdd5f4b6d579fb25ce554c97fe5fbf39585d1448b2bb2f3b2c1c88d7b42845bf294de5eac806f2a1dae42ed7b2e1023a433484e6c2cac4937815567df0015ccf973d20184c19d06cecef7667c9c9783bd195ef03f095743c878d77c846d280199715da71f0a8bb6c209ac960526358c2ecba7e1a01e9a8b5244de2b39fc5d3622bfddaa4e5ebf8aab7ead3fe9b6ab8b3c7a6e7a2e26b35a30e314faf3d90ddb0851db5a0965e96e346bbc0dcb1b89a042c2d67793a6dd09f8e711c502f9efbc46804c974a8d95b44c0ebae366909f8d5ec3a7da4e4b0323040b46d3b325e3edab903b31d4d4084a4d79e2a5debaf99f9373f83d534956038d1178f7d147e6a1af5b3ccfa8ce19d1c493717d9c6a5ea46e6631a99c3904f897337f9e113054261dcbbf670901a7f55b11636f724643e092e0431d3289546b00b04b52b4a5a7eccca9a6d1531ee453b99d6eb9701ba35c9b5eb52e4261742499ab266d76e536264833d291516958cd96a193ed1edd83f9e6176359a227df1b3d9d73dbf1caa35992ad6713640e1fc74adb0b1e4a66861b2c9100442d9e324cf1c4f32c1810f8cdf643f8730b0fffbed4c5af7842baca2f33fe2848ada3512f0c05e27ecaa0a8049e755dcf823aa449bfeff0d19fe444906846a2b9154f18dcaa7ba9c5094b593b3bce206c6b1dda85b1102058db2fe588e9d5555898fa2c604834e30c6578338d15fb858468b35749bd9f50d8f944d0a6cca8f549fde3a9b3f9ca76fc13980c4a36b35bccd56c406d9e9462955e62845953ea2d2bdab8f5971b33cc1b34ebbb3d92242913942f079ca960ad75103e19340ec829da2fa789578701857b84968fa1c51918fcb9ef3d96c262d02a9705fec0d3202fd3f8dbb45c4573e0356a93c34abf6e9a7c7584055be6a887a23accdc783f7792a03df56fdfdc382c49af73f4f0c9b9d2c7d263594c6eed87e26e4ab7352a491d6c6090b342bf865460bbf4e23df005c94ab570ccace80254365a0affc0d49ff5ec1964d980d2a39e7ac68a73b90cd71719e12c558302ef7d04f21f0e19b2e6752765fae3fb108588dc5bd8ef4fb51dcb6118d2b7016f34265a211706a4b3d66fbe01ad2f1d4e4454f80e44dfcb05e395e7345e842f732035e6cac2570b09b7fd23fde38e411c038bc5e9ea653524dfe702f51b08842eda15d2c9370a724d0e69e3f5d0ad94e9a82d639f9820967eaa6e8a998c66c723f12d4ca28613b82800fb9e87547ac77687db3637235640d78243a55e7acf4a1cecbab2e81679aff8e3c4d2cf469d55cd509273499fd4b6516e74762e7dbfe9d78c784c9cc256f61d926ec484f219c311cbdfd8d29e61661ad3b09d5f397d2ed9246f0f9aa4d89e258ab27da03e987103bdc39c1a81000f9f6aa2ec73b27bfe35a118d54bfd025be4dd48924f7ed1e15a219bc0a8aedabf1c9dc13e51bbe0a06032f548531be7160196639bbc3c6dfc8c83aceafd1956c2f35fdb96250db34b8cc459258c2e3277b7e1466f0185a0cf1df7b2c239d115c4c3018dfa60a1565a21cd4363e3626976ea5562dc15f26747ea7edf144295bb20305cb2097f3459e7d93261aa1c6724c8a0083105a038f52fc938569ee5c2a90d0d2f97dc184e5f2a161617e644b9986bc72de404f2aa62a9be4b76d8380faadb6a928e59d804ee7b2329f4b8fbb5194124526e462aefff21eb689bf0907c266e0a857146e8d0270499418acc62f4baefea93dbe015eba4f26e0588c299616b2a8d3f87e38d6ce51f6e17275af64a9786d8d92816d5d907868e5e551bc365a062cdd0fc709b5a00e84899efd147aba7be7749414323f9f44adfc993cd0f577658194edb81d988054cb2cc2274daa80458888228ab99e9aa2040a11c1dc4099ee55fa695986f53647d9be9dde399fc698d7408e2c5f4737d77fb38f540c0970078a17ee15f5f2468699132b2c8e6c1f68176c62ff2095c935eae8e89b161f59833a1e920b429fa8aa555885024eb03e3444907c85ea27072de97c45d8851b726d16b1a2fc8ad0715c39df9461a19af7f88d7cee8036fca3c432d1bf772fc109a64d57049c7dade4bddac78f3c5b9516979de5b520f988decabdf51ee6acd1cc412fd9da89ec0e42cd1aad8cc48496f1c697066369cf4408f092a63fb0cdee88de8c4ed772788ef995281f4a498734a23190423b3446b83589d72a1fc2eed12afc01984add9940304b0863144ece00652b5474968e4a83ab6affc25985a60988dbac395b9c731b0267b046588f6f966e7cd67453f13c0ae955a57d07f859b65c41ecad19ea734c669d89e1fc82f87178cf20565591f5c9adea1c3fa8a94b50829dc3397c50349b599c41d2382e9c67f03f7294d33d535c2cc5c85ede01c7c0ce1ba6d7f1bb06671cd9e7735e2afc5454ab6072eecf29d49c838dc927d98e76e8b55c253dab5ee56dde6b266520f43bcc93aae81048a3f0ca5200dafd5b97019033ba15a02acac944ac96620f4d66eddce2d87d35175ab1e50667b88411c4ee6b1dde4f04cd64528b0fbeb9ee655ff28019e5edb50bbf32a1777f0f9abe32a82d16174629438153f5a62bba152e780ed354e82e764489e3f4c26beca74e8b0806ba7449daed95e64dcb3a2e278a845c892a9ed5133954ccbc4f077f8d28e283767adde1a1c75c4bc80cdd22cb43afd8f54b74c4063b55dce1a6658eb631821ec46df8a8b95fb45ea491eb3b04a632149447b0e085ba2519e38ccd77cc9dd43bf68db89314ef48481dd88fa8efda2185cbb99824960c96408eb0010e181049bb9f65b0ee6ad6805ca6304451047a898c4e81739d9b61906cdf8eeb0345633ab2f0bec4d2abb94f9c89029f90dde31ce0cd987767f813ef6d72a0029917225c8e84ec4bb23b94442373462eb60698b99cf73f10c745a4547e5eac530a2f6dec7d4134aa65041e91e11e90eacc2e74841a3a01de9faa2312cdc39d3b84dac6bce247501be38175806313e67873c6a2ff193a31591178669e2be2b0007eb89f87f3a941a511d5bd013ed9e7bbb78f88977dcd6bfebc2e77662077ca77ae832bff13a1cb35841f230e519c47bd4795aa6a906cddf69c82120dbd4b584782034560c29544bcdafb5f2f3ac37174853e52ab1218a6a9f609d19e20fc9bddd7b6a3764ffeb1b89cd6064eaf3054cf1a83ac973aac61900608a334b9458543a68d922036cd460bfd981a483d45197008e4c159f2fa95623e34b7648885e6236d84fc85e3116f2b22ec9f318656803735488b973b743f07abcc9bfe522f218121ae72588120c992746596f90f9756b12af57866dd7a2d7fe45690e008269aebed2babb446e09cd52c7e5e0e3f1d34e7aedaa32b4c766d81a1ddd373d54cee3ae46f794c6c426710486c8e2ed0d25fd57278669e3cb9461585bf43b989490db2a1a617d53cceb0f3a033114bcb8365eb36bb0c3fdc75538e0d4ce40b07dae373e656cdc63289acbef4d73f3bf1a23a38fc6db07f30fdcffa1136cffb76f1ea46822ae1fb3ab8ab2fad16967f1786b1859d2cc859976bcec9772e93685c37c9dcd1ae514904f0a5175e763519bfa49fa4899759354c84989df40cf0b2657dfbbd3ae46e5225f666bd9ad0a24dbaa30f0c005a4de8b57b20dda53c4506d1e23770bf4a86be9382215a123a81b2de1b04935625b2edb6203d38ca585d92d6133a8f6213cd9f795a1f3c8987c6161f86df2a94ddd2bcbd6d6085408c7b1f625c2d6f976dd79a506b616f1fd4b61982f472ba2d7cd3e7b6972605bf32cfde35441168f06a1836c5b3f1f9df16243f66a0b47132b2fbf8a2480c7c1af0909ac1560663342b55ead2a03e576f6b5a72aabf0d1dd404c047518dc52247cac2065262e8ca0a1b5c11a909ffbfcf4c8f73fb3d4ec223df63d16bd202b71bd749d4daff739155e826e4eec4f2f72629f50e6965b011f7774883ecd93a12ddb23c21919a24754597ab43e007bd52265fb740d8edbd37a26717584fce46b3d14b53e12bd4e1c86e697444da70ac48a7cae443ba0e702ba72f27af33a1c43a9933ef9d2688cb483010fb147125de18b104415a6fea9e23f2555ae5b37fce80ae4d4dd861354ec6379cc16a595cd577881e61916385f92ac34a819af45a5e3af283499fe2714350caef819b12d6c257463147b128a3fdcc4df8713caed730fb812e61a0692ad68ecd9fbfe83742f09f27b0448542ae56fcb5ac02395d8a06fe01bc0dd6e0e8a7dbe16a9c3cdcc77bbf4ef3acd145e6e2e2dc679535020b275b54c3b66c29de357fcbadf8ef308d337d14543ae73571cba90dc9e9a3a6b03a5dcfab214616b6be2be4c8960571d51dfd2dd362ee4d907fca0888620c97f811634e70a332a4407bcee27b2a90c9e486805053dac632b0e43af300760a1aee35b32cdda92846bfaa3021c01f97eadf0bb4064a3d154c82af0689caa31af875847a611ed68624b4beb4c0a0d11938651eedbd5c9d60345915053184ac31304225100ca948ae0663909be348c1b3350fca7ac23c01dbd11aa1c3ce024fba596b550091c62662ae07074fced2931979d7e722de42550e5f392fed5d8945754a10ed4454f7115eee2cc604b2acbcc8a3041d6cf481b14396cc29d4167fbd2e7fe1d120c536e724d5a24080bba3c49d43df952ae68e97da53e00578f95d7b9dba92fd21d64f5bd6d67ee0ded8f4c7f4a503c5c338acdbf63ea7c69d96e0f4f8d690818a0798190cacaa936933fa11038edf6086f75241ef24769632c5e1a7b1ac97eca881813c6ec5b9b915b78ff788599a58a26b4e1b447bde274a5d13123c7eae4f6c59ec8cce0690ff4c3231f273278ac38f3c0215dac74aaa989f83d63c5d9534d2f5411092344489d0449115f6e845c48bd46cc87843cb623f63a380223e36fa2257d197a1268bfe3b1dcdb1ce4030d687f987f4edd6a59060ab6e1b9dbb76e243062e1b7678c7da3d1a484d0296aeb3a2ef2bb57af4207882ba91ef1ad71646e5704a80f555a63ed51f096687b88f2ddfb94cbbfc379c298fbdcd0f54226affa84e1fb98d568edacefa2df06b9c96616a137a855d94c577cd40b2c8da6d8066ad18254049f8cc0a5264cda8048178bb50d5460e057c8a7e8c423bce6b75cdbf326af0e9ec8bbf47ce00e640c664df7f682a55e9439ba99f59a59ce8acbd18837dc1186f66096facc664bb68c01d4ce0acdc48ca6f01a3add82c70257c80b0fdea923c2232cf4dd75e168d32ef85be1740a5f9db4e6b9c956250a6877f024005d4202177aa961f9a38a4d40393fca11a3b3aa7b0246cb8049ba3bcf7f96702777459813990affc56b94a4663dc345a4bc5444e9a236696a1539466958c45d1a39be972b53f33ffeaf98bc306bd60330555fb90a0d2ad8e5256e729245ca294de0322729205e9a1027419005a9dffae36256d899bb901fbb9f41a5be6d4f45fc50b855a95e0eb9f223b681bbf6dab36dd8b7df01ebd86faa4ef768894d5ab6b93c4e05e7a9233ae53219f6280e7784eb6cd45adffc9338949d701d1ef35daf0eb550f93c2950f7e01f80e7c4ba063cb6d5e6cf0787abd78d35ece7557afcb75c6150aa7dac7f7ea640f0c08eff117f3abb9337e205618551efb9e974f668f8075b53915231aa02ab2d147524a90b12334d0a084c4b28566e54c89c3139268901838cd58c94d76e5054763b66f134bc37e3bd0a58704f0a270772d5d65aae71e0a5eefec31363ca0499077b51426910ada70ebc0e0df3bba388d560452202eec60b02d563a1703d4e4e32c9e8a119bb703b3c13a8c6ab8a5dbab7a695b70cf0f4e5deca1adda360a897da1082d4ac4d33fa48190104c3c59b6c063563974cfdb275bc91fafa678205ba41c8bd91f9d85a0b0ce80f8529f7ed2fb78b186456c4ad9cfb1b41b1236cda977518a38b3302846e0c17a58468a91eadff122a6dd3b420c9caf69739d8115bc0950d29d84c1a124062631ad868dbeb5fe9bdc61172ce293451986d1e695fbfb7440dfd5e1753a71bf3aecf2bf924c18d57955df8de6b789fef57ee9d361c15f042f13d1a5db54022afaf903750db0921a941a84c882cb357c9ddaea4cf8fb338692efbe8255c5358591194449c8b2defcf1f56b6467db826dbf561606de9621ec6208337dcec7994910708f153434edf176421464808d7957cc6bf8afe9759ffb2991e878272980295db9dd1271a7853073bedc908692c7957c7d691dc7f904838c481271b676f8456139f1c6abd13f6b9fcdd7f195708836dcb8de96dcc0cfefa64fc50d97bf6fd8748fe1dc885beff75bd657d218852f7590f9d9d50ed5f36d89a71704f2766639fd99858dd8bac6b276ab3ccf32d17a8acde86bd35ddd5145f5687ecf86d80ebba4db8c9ca87b9bd64ba82e9c4587e1e962fac0b5faadfdc55706a2353cf1eccb6c2bdc612fb2829f0a314fc6b4a41f9d1096f759f6f9b0518a2867e56e63debd0f5b61a520c38f65e0fb7cf8566e10c72b70ecbb6fc91e556cf9092ad5e94679766884923f6a50e8c5f13539291389580018688f5f04e9e8a64a4f8c23ba693945e86a2b521ae8dbc5a941bbefde55453a0c505e4146f0df02a3c09a9f7797ab89001d82721ebe86a8359ae3d5a8c6bd164ea220248a7ca693e70436f6536c27f5c01f016076d2d9114d3e1fbfc585f5beac4d65e844f121cec3b54bcb6465703618bd05c51171421c8462c5aa02063ae9e37b619335048414ca88283ac54a5bb4845d514d264f624ee4351e0bebc715833de26b91f6bae669b2b2b38931f5e7b5d47e49785dea801ffd0471bed832ba31cb8d7fadf569fd207fb9eca07a4c0b3ef001f97a78a8e895dbb2e3fbff7aea934b098ce69eab0133853ade360307e57df377e8bca724b36c0f3b38fc78ec3a8ce7d48016018074e935c71add796d05d08242e582a5906004ff1f4154b762e4f51477f7f68be85b6d63650fd25eb31a8f248c3b8b657a7c8a2508c34e2fe4dfc79bb22f159f14a8eba547baadf9f93ffc16dd72b57e0128652b06f1506a7bc37b39f5f207b16679374a53f54ab00ed42e72a9d378dde70ae011f813f14260d0594d17738f21fe88d974998491a565fd466af78af757e02879471aea4a83556c4210af104ec17c4058b8ccacb63986cca2828373ed43ece9180d674be317b6fa92ca3b30a46d061ac5fb4f28c925589afc91e056a8b9cd472eda0b3e3262a79f0da32aa5584ddc2774344481014d5645f79c1e173e1672a365ba782fda44adba14e65c6b8adb7dd80abb81eac44823cb3ccf7391c49e1905a4d9c749395b0b9fe4ba1ff64c15c9b816ddc2b7e041a1b8ad393cec34921b1f26ab2e173c5375a851838ddf3f2437427b9c77c03f4e07fd955123c3b686391f6014b3ff639ee659bc84a110e6e71884e7c480fac9e55c2646db51dc6b9211079742725eecde94325d0bfc0bdd33b899641d8dd4343c891fd8fe6dce1def3b228cdd1f157263651c6aec571c1954040961084b5e510553ae7d60e3a7b46028d275c169f1648d44fa55c745f6f061132e7130122f10e749422293d9f402697574bcaffe546c8a2f709b2040f8092afb4641cf905a08028ab57f8f23bed4d7784064a693b3c340e81442cfe094068f42e9cda9f12beaf816f2e2b146c7f981302f539f7a2cb023dce302e5c48ead06b55fd63cbb8776b4c43f41ef1b5547d7e0026721b8fbb130003794a0e9a4ceb3575b67818632f8ab335bc610a446aadabbaa4303b2180b7f62134f0d09b1554f594f6b25bff6b96eed5fd73334e5d3129faad006d00080a92f86d6f12d2066a0ff80b8d42510be3d54d488e38ba3a38665813b0ee1b7791ef8a3e3547047d2d809c9b384badc99a4f832d1c34f8083aa5cbc093a3a39dec5082c23d70f00aea683dd670e9856fbf52f97ef4674ba6aba5176c7f2396f8ec04edbd83db13a90a4c252b20ddb8a70bf6913bcba1146fe329ffffe2b9924dd8f1af032570ea93452ccdefab3169ed01937a1f0ec5781c03ea47ab0a7962bdf5746cd84f3c0087338ca4f777a8c5c202358628600ca189441fb99a51bad5610acba88c927ab0a046c9cbc32f95969a5bc1e59c46f1e10cd93f7deb26a597ccb5c91479b4bfb1623847a316fbee2dbfa98ce4798382cc23a61f4e58a34fb1ee90b4af033752265809d4117b33fe0c4bd8c8c4782b256b19846a6fde2095e85ce655d5a5b1b3e26a1177a6be4466bc21a601b57ff42f30b9b5657b92991e414f7b96e765be5913e6a79eccf4187e7e5ec0a36f4eb6ede131370f74629946a226fd19d76aef09b083d61259d01dd194ed6f347a4ea058f75298e2b5a45a600f2a65c1676c447c015062864055505d96c1a3bee1afd964630fc3f5bc9dcb29127be3c2321e143824bd4f61463401114be26c9205faa41c6f2cc35a5318b6840596540cfdef3842d3f86d1826cb99e9d07021c3a6e13f131211fe4780ae2eee663a8cb08565981044a2b9c4ea82908d359a713b66bf8aa68a7a480dd8d634f689c0baf9f4c337598d6bbf5b8a2b53ec365aa58c9fd2430625b544f8806bbab8fa8ca0eeb5150efc6064f9842451f18266c18231e32cb8918b6d41ac88cb6da484c05a2bac0fbd4c37ee509255f4fe96317128de261ba55cf7fcf10f6ecc9f0b28a0ddd12eea5a066ba6bfed3c6b5dff61efef4a0d9fde3d13f42dfe4f2c1feff3410147dbfdfb18c3a40ed9cdf6f5463bba0d0c6f92d13b5eaf94fda5693101d279c18c4a6035ab038d4df0f4fd8f4dd05d382bc03d13ef1fae5c8f53df763fe55dee8c942733d64029217b0631df7ab55ed51193201d805fee1321e5e9555e8c6440ae6f456a9847278945fcaadc6bbfc261d69c69d5eed1ed076eb98703ca7815b8202c952f599d68becc76d98212bc84c4b9e3ffd168c276377c07900cacd4e26ef2762a4e3d8d5e3e5214c1622b80bc28c8dbe11dc2889f1f7a22b9b20ab65f42010357983d066cc4ee4943cce78567de3674688458797e942605500d0b5e02ff3efc560793870967d0244823a4bb15ea1370d2d0408f0232e9d021757d991afbfa2af75d7446634a7ea6f3d4ae55f00bcd80f83495a1cfbdf467334387c3c410c62bc9b0560b4f3697aff29f93a7df1cd0aa57854422c896d66e720f9523221faa634ca9c543831efdd31c3ce970c9036cb6dd94ba964da5dc665376a9d047285deedca1191ee2633bfc7dfb2be97345212e6304b5e9893d810883cbc4f8fe6e083c4882bc5b8778cabcd248fd404f2544436cec49dfe48d37155cc7a79ae9b953218feaf9c6219f0159360de69b6545a70117db724f867e76d77fefc54587f44d3ba7d4336666d3e5750cc45d13b2ac94c52caedf1ff3f30af1dd6a8c3800655352f6f55ba6395aa40a7823cd8cdda03b8b9cbb6299545678efab8dda0725df71759456588802c9b10198b5b871a64416fc3f3f0501f41e124fde31b66d25730c0df324640d164e27bc7b495e23ee03ca306838b24d690b4c09fad706b122d933d328e0e8fd28da8ec7c97192c76dae2e36bd571f26f9b37990a8b6cef84ba08f07608f4904fb82b6a129407b2c6ddab8bd20d6b11cacade6bb141ccf4c862a3309817d0124b9582ff334883c780db7307a65eb36ef462b774ca5713e29fdf2f0476da9d101ee59fa6a3ec30ea8761461d152ba2e6d7688c83764ab565a7ee6ab987f7339ed7d44633232dbb24a572e7efcb4d5d384d0d7aa6bee77cb5e383bd1941500da6013d6a4560eddffc9c5a1ce552ac91db57302d010975bb128d301364032a4572cb78db2a811b60f50ab4b428557fd2e3cbc4e1dc2a5f9a72918ffa28ad8b0af20f84e54a1e412074199d438f26e0507e4728c5205aeda6f259856fba5661f8ccec776d3305add701327b3322b73963ef4dc288deee76835ba442a11afc2030c57f360f6054a5c1000984b33e42d579cdddc137097696cd7ecc6897741de117dbe9f0267b3f5a3953dfc9e6f2c7899dc1bc023457cd90a054167ba0778d062ee66ac71e3c405b0dfd69faf44fcd247988fc7f8f40916c1e0ecbe83c906435f07f3480837f88a33a2f3d102f0e59721969fcc9310194fdcc9f1f7cbc5670690f52b0da5b78ae73be30463bfa8d360bb73b5de9025556ed08f2dd8838051207fe9ff994e37c1fb5add183703b66653a6377f6a82ae35b1bf360110918f00876e744e7d42ed70e86fb71ad9faa7b3aefef93d54d5f48118e9faf2fcd7684299db6a89016e6a9f5af1bc5dc618d530b1883c6205304bbc9e53703caa9072918fb9174473549e55b0071e24fc85db78392bd3fce356fbdbcb409f87bb3352f30a813a2582115ad01a605b89779791a8345fdaa975acd6f27e13f39167e149b37a624345b1a74d4290b16070a45c9a6ee950c5dbb6965ce7865528f0ac4824f85c208b7a13dd20edf51a8e35ee834bb95f3fbc58b4ee1f17354fa620c74a23639eb04f05dd99f89d2f3893e9dde433b8a47def828c457c22ba502abdb00ceaa09e5c0e820463cd57efc85b32edb1e333447c23a04fb611feb1976a2b1aa7698787ab0ddf62022520254bfe9a08c9d220bd9d44a7dcbc7e4ea603120c7010cbe533c9da7943a4bfb4300190505e260ba282689a53167c0b20a5b9c2753c892dc21188d2d1814856336440ddd83c412f9c77a05a330c0c6c7926a1e35acde141cedab84ebf640d4cbcc3b9b341c7b9a755528892cc1adcf8924ffbf2f4057d8e9d461aa7050b5e6298a769c231bc55a2f2bc01df0ffd4de43a60146415dc2646e8d31a6f1c6f2d7af783e021fb04c48893d7ac77ae00073e01a957d5e964ff6b3cc07ca7bc9236ae6e5baaec8741bb48d63187b5ff5b8ad877eced05d61180fe1671a803df5fea0b772d26e5a649a939f21520f14bf4ca1689fb176f9d4b433b6d5fd1f7d2b2e240025cd9030d98da284f1306d06037b0ed6a7d965effa75a09f18f506eab1a3857f90391f27f30904d1aa12cf5945c0cc312fd8345c629de07cd313099ac5043c8fc6256747da8f7f8f905526973c70f7ab51a53f39e96bfb7292154988f279d2d85184133894d8105c9e29aeec50ec1be7cc74eee9ba7d6a13dc639d45894073f54e90d23680e82a27738e5d53029bb95a3e7752d756b6a4988226264e4abb8bc506cbbbb09689459cc8502ca5f6a7a0193f2349aea2110bb5ba993533b58c195863a15f0043389106d464308e049da832b756992c2775e63c67894474aa3f3516428b16a5c95cef0c67233cf38dbad4f3d314c06f67278fa72814bdf9f7debebb78d3d08b3d3de6a3657ea30001497aa3733ccf3853a76e40c213f5c264f86abcc8551b9f72e3341b31f13dbbc19bbe280b6cb281744f2e367cb197806ebfb7e8c5e57753b423f749f456198d4d7465a9e97c8beb58f01b5f6fdaa308d5306daa361f9bf7d45b227f4963462a0cd37fc98e5df3d2ec6e1a2386dfe189575023fbf280feb50c5b1f770d121543da07258e18cad0fc014b17e7c23771e0bb8a95cfdcf37736ccf436be60455b737b494e952403571093fd61a310e0e0ee89cce91044dbfdad2610509d9bb8c8b7a42f8e3977e9a1af67d5b65295ab32a396831fc521b6ea0fc1bf11ac8ad5481378f846be119c4768380308a9681c1b324d90ce4c3cf6e861b13d1363c34b78b62f49f3cbbb788f5d6736dcde41cafa23af3243a59c3939472783ee4e804c05c704e2979618d4c8b7d77f0f4f77f55b1d0115f1a74bc6897228b20716bb61cd79604d8da0dd086b5aa62e19741774248ef1cc70030d2f2d79ac556a5b63cd2fc5ed8af7af1553b6c0f91e1403d9c6349302dd0774a1397c4751fa1f2fd7292934377c59f32eb3a2760467971e0f6e51f8dca2a99529f0df024905da576b098c2eeffb1265d746f24de06a10724b1d834a342842b18876b7201125ebc380b94d9a0ecb45fb8e002548f474054dd75ff6bf2c13a0c5af67d741f24b4b04cb91dcc75e5db2ed90054c00aa7598776bd8a8209e2d38d65fdb9202ba50e272bcf4ff4d0e90efcb7743d57879fee757106bd17802e00cd7e86dff2b15e3601deb660f3fb15380ab0fbe3cdbeacae37a4e8eac12eb47ed6465c20556d758de5d738cfd9e29e78ae8adbe3b7bfda3d8a22392724b5b32d8d6ba088becf2c581724a0f9fb67a5355d8ad21ab1736954fed590f3f6661315e2ad209a5605c78c01e5460f617a2e6e2f3c204ba5c94b7e3e80827b54450e60cfc0359b2b38d273fdb9b254fc7ad0074571ad2600f1d54a67aadfb29757edd9a3a6e35dfd2c4efd1c6191ebeb16f09dfaf0ac5ce9b45aafa304783dccf09adcea658428d432a2b25b729ae8293200a0634e6ac28c69d7f17ca2d43f69119497df3ff20ad0b75da26f52c52bb9635bd659d9577c6cf7ff5a28474af3f88df4effe4248917dbbfa4656e50c738847c3fb86784e2233d72e387c1b50af241b9c65fb28272e5dbae5be413ea020ef31c83b970b66b9c205e3a7e8278aa6cdd5dc2139db26a2968601f122ea24762b37a14db379d8ad04503eb168dda248b1189fc3350bb54358911f15a9a65becd6e16775d2e286ec3615372584b9e49612c3bca967bfc72dab22df45856a0e33181a97a790dc57a29fc8f9f3a2751df201da5587875ebe45db1e0130b458f430a46d902a88b9a07aad923d6a41e007a53d22ee90dfad63ac129f6a88ebff19af4c95721145d663c4c29e685cf121689b8e209967aa964c0ad41cc8b2b9b4cc877a3bafd264e966e226d01a06946e19e7517496475d62f511864d361763ed11866278c0df55688fd8a070dc5bc0bb74a0868bb905b3cbcece679c8d12172389eaace04b1b8494a7e46aef0cccbfb02382af8590ec08b964111ec82c8ca6e3daa541a7def3d4ea542b8acbebb414ec434af3a26b6eb48ed63c5f6c427ed827dcf6ff386c207de34a06e4f66c9a6383829b4cede4a2931c2826b0d8dc2f87a22229b5f8f76c79378afe19e25a5b0f46663ae268947bedbbcd19e815f827e7b57f24cd2feb8f8cd5a7341cbd81d284685b8d88fff51aeab3beab283dc815c71f5a0c8561cbe3bcc2fa9bea7a326d6ebb09993ecd23d290319a7040204fb71d7b21e1c0be9f25f09b9d531d17d057614a7304871bd61ef63f93e118f1a15b2d927266a7cc9c2451748f57e8b95fb2b578061d26c71469011529531dc560d5ddc7f0fc93be3311383cb29f88c7cc283be22971cfc49449845000cd4c5c979bde3554f5e5ece009a44339727d94b05c351dcb3c79467cd090df390903bc1685877b792cdf657bab34ff0f7245dc232ba8195b937fef2baff802cb6c93180ece9fcb21d220ccad5fa983b1f77b88748852f96afd78c8d9f18643c4bb20c463eca4b6a553139dacc30a53c104bc78ac6bf8abfac914e0064b757b24af9c4aab13f413da7561a57852c4e8c69ecb517f6d742e136aab67258aa7b776f7c718b1d92303c2d92cd7e5b6ef780c95c75100c777ed18224d964d7c0cd60cd4d3c793b9077a7fe64aa2b959c43db041940a9572fc1514d27eedb1069262435aed548c25622605bbbc73a2e0ea794183648b74a7e4da42c6b16f6b4e3ca649248cf75d44a6a07dd003a5d9952fc1fb48d54e926a940c3f7302817241d6b825b6ed7578d6e82f975eb0fc911ab57782d89ec5e04621aa8933f43a363f9d0038678f555fb0554679784c4d3a039ceca63e49fb6cee101c96036932f06959b2690704d216bbd6a0242ab151dd8027eeef6986cca61068257c4fcf44fe30a1f48a8a2f46d43bb12ab526d22e37bcfee7c427f3db69a2833627318b9cb95b151901ebb81b1122ea0ef48f4c2e48d8f742e388748a6760cd538642b4b6ca02978b065c435df45b0676a3b84623ea4999e6d1344efee0d05b99ca08b3e9f83389b4abc55565e91f4a9638a7a8deff819fa858e3601cf9d2b129c73e4e98e8d4703580bf7fdbb40431b9bcb54b19de8dbaf9b1d876ef3c5b6c86c1cefa82ff3f8a95eb23da149181bc2084e34588c684362abfbee458873982468e9fe38a5b19d4742ea3b679bbd1512ae7cd9da67c5563700cc8ccb4d3c8fc9da35313583bb2d0d5e247b4344557764d04b842af87f6122af611cfd0b630c79d5da31776c735bd484a1f103c27c0647eb56bc5d6307a385d303a83dfcbdcb4d6cdc0f0d935943dcd521be9fa52b044365f38d36970d9f89effebdb1fa20a41e8f8514e0fe4186ffe479282b3803b3e5db249b467a6268668f2d26e21bd6463daebc76eeac16beceb33702bff99b052fe71aa6daa7c662e277ae062b8438c4e4e07541b6ced9c1f97d966151047e9af34b9cd847b07f3f58c073ed03d2cf70fb2ebae40611df7c5d79ec002ece8a63766117f47b665fc8c3e99b8a3143c76f81a57d5b71d7e2c54d83c272bde204afcd2d104c1302340411acb6762832a3b05bc12f08792f987e3e563def5bdb8ac4801a091f03da8f9703ee67fe73abe5d8eb0526d923388c2ddc84e1d9f328f57c84f1afcfd2782768b1619304dcaa2e58b29e58030bff1306782364c95160b8168afdba919ed9655c13098c6c286e90239f933affda15402573a88e32daf74257b77b386feb07530b442a70b593f60d56765faea52cc86f53293e67f66b77cd5b90ec1e1901d2002f96e55097513886422675223e22e2bd5ced2b09d8ddfce6287158ba7d42e6b1b7cc921b4dee989a0337263aa6e79a50708e5fc07fe5e343dd07b8a568979f6288d2f53303b99ca84cd403c1fcf27603cff05184f1b5390ac6af21eaebd64e1bd04bce1c4744e8d3133f05cc497507496ddcee4ede65b934fdbe1006c3ec9e404ea10cabae65b0885f8a87bdb2759101ce05ab08ae989f74b60987775c52fade95262c149a7f77f493e578d3b5ab89b8c6c47251af3c5dd34cebd55acef6084d10737d30474288aa61677ea1ce8f35006b4ab28f6c418ebb0363f37078297b3eed18f16c27e98777811254b9c475ed77f77a182fc6f7a6e4c0eafb8baa0d70a95a9028be4986a000813027f64ea0f056bfb6a74d18b3dc4a5abb8105848f54af661b04bc362a99d7a8b37159524b2854c1c354dc17a8f1f7403cf638742a9d72989bec3cfd642ea7dade9976c56744bb946e00dd66da2968a321b7169f583fca683975d5c13b17a0920e7ad7bbe02567d10d9d07c2fb2d08ae2a9725486ba4e5be52e77e2f09a7f01915968b096a3751aa07bd2bcd7c0562781eeb9da19c610109cfe955829fb9364040f3ad9c2c823a8f5514a83876dba3c7c37451cd3843ba7a8e3462dfca336b4180fe7c73c01b04f6ad731d4bb0aedabd6bb48a26e318dc163768e353047e7dbb55fca0bc6fd2a342cf391c03ad03b9f1e2f5743d2e6501d6fbd41d4f452301b09c1eb2433648bed0b01c2e1ca9d3d7bb2f419ee9ecb4f9f71ef1e8262964afff6b57b51d80555543a7a86b323d8a28dbafaab2c8d0c2785e5f613e196637179559c22860d393979ac218b0dff3a26da1f351048155ac8a1d4a2994d5b3d0a7f832d97bc914f748395431838070ce4b8f552cf891d0d5ee4d7b2e962e33d6ce841828b0fbdb98c5207e1f58b60f8a5ce90f4e66851e65a40e8c8098c8efd6901eaea7926bd39a6eb5a23573bfae64e7a5064dd026b03750876590b31e255b3e1cff623994f7e22137aa30acc8206b4abc643e0d0ccd0ebd04a6b12bb31794812522ab7ebc966e1bc791b9e810e17d25f4bc44323a9327e74ff1a47b779ecd8a40d1e9497f28734379730816024470952cd29037dd1bc309ca500e4f48a1117917c17bce8ee55048bca4e5d554246b5653d7696bd77e11028fb0063dccd9aba6792bcac6fb92e0de84a0a47b0bc6bf01355587fcf2398c912ed70ec6e9f9be7962c9681a524539f324a2e8e7a77f20f0fafd61038ed1c87533ecd5e56a565dd585971f30ae28a42ac2df430ec44dfed596456a047a1c96f6df2a970166fbf04a9b98762f29c0450dd51ba0238cb33c85f516cd9c40c08f2b5cb40e4735f248f4572a6bb1297dc675d50add89093d775f81d5e3854c98a1adf93e4c8ca6f45830f55cc810397dddb00f05cc54faff800b416723673abb8786328bca40e49e008f0728b6a77ca5fcc0b24fa2bd6ccf4c79edfce2e99e49788c3fcdadc33277c5c36f18986a3a578e16c0895e62bba7e74881c47da3a74aeb44af00680059987326b97bcec2c01482bfc4e0993bb30ba800b00342c5159ff6e108061308d503c5bb87fcb2ead776d64055908a0fde5981b8653b53b43f7024a6ee6f01ba5352ac14259c0471680ddfe2bc401ce5ae855a24370ac5da8e9a81c2916d9f69acffce84d099645e5aadfdeb474f8e152a2e0f07ab54a60e802f57e4efa57ff579228776df6d9492b762bff59b5f1ce93693b34e27813d74ac5310fb4b32d3affa93c361d540ca7afb6af113063df3dfe8ca1af1f00f008cc2478e8fb7f7f2f7356aacc076311c8a098308175f05c5e73be26a7c827ae37e9203dde5a2d6007cb037c980653b4fbb618a76faa89948e06d6f363665ba77fda6621ec36341b5a05fff1c030ff398bbf4f24df5c05ac65f34e5691f6c43c8c0ef252df32f4c8b62ce8b8bfea34fef175ba0a919606fecea7b78ca015d0c8c7b588002b4fa586ab1f769739c74414a91567de77ea1e23da4ec5b1051f20ee98318f280258df898f9d2b1ab9805abb7861e3e7a6529fb1d6c14bf3ba52935cef1fab87382195b8e984399741b24867d8f57811877f3a9d6cb67884254d6bb146d4ce93d133edb665c2ded01c94313ceb4162d6433324d4c983f8f7218c39257a1ebc582c70977f388f17d88a371d2c5526dc293d7b15f028bf429a4b4193e7afde9e1c137a48c6ae235162e11e1201e3611c4dfb39ebd66554d44835043d1301ca11eceeafec211d497c895d04e618193daa9780f6cef6d01f77feac7d35f9954ce6d2b88beacb7627b78d2e677ee21d4c2716f3384665b3d70cf55a59679a3d93dcc2a3c1006ef0011713ec2ceeb301ba27070cf7c824efb1c2a49d9603b0620242d03aa0a185577ae08563432f8240a0a2635633f55d2396e751543349ceda4b66f0b79152263c0ee812eb66581d58dd0dd9ec03fa5afcad2411c75fc7bd7d3d2c53e1879efc354f70d25a69ba2a5701191ce875aa21ac66b8b6955f76a5ee75cd0b3cd4f67171392d5da8050c5de3a0ba675819605e3d8ede33d54c88a4468cf6dce37d469ee6355433cc3b127955702b6991e86ddb5be869a202f7cb75c45f4466fa68f5c8403e07a1c6f75ff3d431c3f45be784d9915ceaf24db9273b76717662a1ee9cca37a6d4d8716c147cb0b880c453067c1986fdbeb8bc08459c8de9db8294d17bf40f4531238fadb662ecae3fb6ce2f30cbc3ed0713e6170b1b48ac18f503514d2dd3ea43a9a04d5e9db47e25f0961b061a1a6c95f8ab248b1c9f259fc5f65df0a66c6f138e38725c20310a38ca4bfdc04ca7f3dc3c87584ce4e385a067f8cbd2ce50f8ea9421955a1e3f3dd665c0daceb7266e656454503997042a1e500c4c0929e1e2196ec40ecd39dbb8f505dcf784ad386bfc5c33003d22e371c6dc122bc43f57a04b5a401135c2b1dc4adf9fa302f6e3f31f6e588e3bf44dfd526b122c977b7c39b0735800912345e58160d4f1ac81e4cd5b1b04d27f7c1ec3748d63e73c3e226d79a1f6332639e0a0f75636537c4f87b34b89e148c6a212592dbe08715ae3395c092a63febf908d0b7dc9349f21d2aace5d206cc312637fdfcfcc19691004de9267a62d442924ea1e097fe9207dac732e64e940ed2254876f4537ababd677491d9c449334d9435836ce146286a7cc2fa005594c8efa992d85f9469d7e6954b71d61d49a8241d42a35afffa034083e02f91994e92ca7afc7690e35106b227a94c67b3f33d38e3e7fe2452443b6e04ed1f6a3e1625a4cc6dcf7993f05cf0850b14fc3458b1a9d5faac1ff04576909f9058e989248eb19a0a0400a94fd881652e76cdf5cf1749d8e65c01a14e37d5d020bae27e378246881f70a10d76d884393f1efd2679d8cbfcee4ddbd6e6365be0fe8cc509d65d7b94a5f09cd45ed8805b7899220d42d7402037604bb2ea875addde32304a75fbdaddbe7661e49d70b8668c025e61b606fb8d144ac688c86f2c45fa681b823e864beede02a470bcd3c05067dbee306e3f53b5d201bdeea4daebced0ce2e17d45d3914621ac80d7f8ca78c51fd9c44f10df3598ada219c04513928e4f687d66c0eb5f22f9984c12d5b969d562af7ba736fab42566812bd6da72f3f85806edfe8c663bd477f0d73c6067d1e3c8ef5e94373ace89561de4254fe619281677a77ce473a0ff7f657ac0cd5405ccecc316c90a8771af416401ad2d7c783f993573e6c8104d560d68659d107e8daafe4445c3bb7557bdbf18066e04ed39bea15f105c295bc449f9dd3eece7e81b09f4372283f19ed747c7e53d9b5aa70efc0336830f4dee1e60cac0a0c213fe326ffdcf31331375bdd4b5a42500db04fc136d1f5c3908eb9c4f4ee29904dcf86105a98ce55645bf2d76380228ec28a464e9451b4d35773475cc40b1646b458bbf8648ee7815f0cfec5a0901dc5433147993a9f8f9fcb6b0abee849ec5a14fa9230366ba03ed509f43cf95c45a072aa6d3c05cd0c5016fa28afe8bf036e871cb8acb61cacfbda64cbdff932bc99981dd3647a214106aa3d36e098e138933931e9ce7cfe61f7e0aeb3577a7f40a5a37f5d7409c044321c98c663f9631aac9cb3f8d1048d1c9632a23dff810fca6199263c05049fffe8b7d288fa48cfcac1d2bc2f7f3115a5dea1ecbbd76090f6e00b5955f2ff855f27dfd95fa5aab14509d81045c97cc69e886cf7c7b8b2978966ad129de2e074aa2a45d757bf8f671bae7e81f30d7e40464ae7596c2753c1c840cf2a50e686f61e5df2e4cfc79716a51396e7f3bc5af9c3b25fefe5f4cdad6dfd3c2d9e4e10a9bf0720eef72aa1ee37981cd7e1eb7f7977dcea133e821966cdeb5183bbb864ee919ec1454e0a634e467e0670839e4ba8d217687bc8a8496ee3c3932b74135cec041a148c4f04e871f432b95ffd759d3add8d3e9df7d169f203d3bc639cf4dbda339cafa37ffe0afab7cbeb3ddbd65c0470660246ebe231d26974aa1b7126f171b13d91b74128f9f6a03e7274fbf1e68dde2a9d5a4a6b5618cafc9e970d2b1d455145cfabe3ade20ae3a61d88233e95a4f917d173d1a5ea8984d01d8ffcd9fc3ac89b9d8baff6541d6b1b599b3256fd986f71850d2dc4d963d80928b2de3307d4065786e84e89d42a2edf7a1518fdaf2698efede8b655064ef4232991ef7f1ad7ed780f1ae87505117d62a1ef0370fac15ae8b74a45cca679b3fd977f88b56aedc43e27f695d36937c4e245b14652ecf7b5a73acd3d74faff4321ad1bc3553feae3ac51841b597ce48fe08e3ff107190350ad284a9658290f2da72ccad4211bd2e6c4ae5edde8e4447559803ec37ba99b68ab99489719c69b0f48392104c62ad303ede87d2bc490352ca01b09c307dff32f731f3ce785efa435263cee4d28bd29b4ac050fd22400c20f13cea6f615fcfc3453a3ffa3896667d41264d0bf39a35aa31a82e268f57936f4bcaffe0955191333b5a04891856949e3c605b938cf08ae89021688d1025f1050dc1e9078fc33cdd77630e7f2fcaca8c8d2660c128f0c8df7cff830e9055e842eabd334616e5a889985736571750148917afc078822e979aa1dc928c34b85921c10075ef949e44205f1e8f6e4219f933a1c78358249ae47408f4ae1c28330bc90bf3207929c0a963e190bee00c8e7674a5118694a237c4ba3062cbf22a2f794c2f38b4a85a2217e8f873870b25575219db3f490b3adbf2b394dfc220df35630e810a38226facd35561a8be025da078fb8c7d5ba39c73f825c784f4116279af4660bca8a432389735ae210655e9e2438e5648b9206cadef387e1a33b8d25434f54c913222a34f9ae0ff560a113b8a9a3a0438d6fa6a9f561f24271f2bd5e1ab370c0c2da2864cbc9d6ed0440bc7f6652870fd5b45a7d63366089fc1963d000e089853752aea181892406d9e4296fa01ab9f7248711ca8c9740d79329b469809dc9ba1149d14b669ac581824dc7f6f6f4be71336ef63afcddec83f6ab4af5bc8bee42c4767bcbea7f3efaeff5292e1f6d70e593156ac91305a34051f016a49c48466a8a2c327fa23a352a6a99830166e1944ebfb024fc655dbfb036322c7f6c8a569de5613c9d561cccbddbfd431fdf6f51d0d7355febeeade68918f3405e130a2a0e99ec7296df96a34437484f31c72ac7ffd35ad0e2ce949fd84040a1f56dd7ac692a79e04b0056f486e586dbf0cb747a5337310793c76643716ba50f38154184924a237abc43a5212b6dfd248fdbf0fcb48ccb8d0b95bec4e3690f3eadebf4c7f6ba913977168e9869cfea4dc0569831c0c30c0aa79ec013412cf0562ad6e67533c8f8e3aed15215532f708084d57ab14201458cd043a3ecc1647b80fe36c1fa88f876b03756e4fbdc7ecab0325e3ea5e8d90740be7e2211e2dd405dca1008c19a8d3eba8bc9e6833d2541e7dd804374efed136bdfe8b6c12fefe22e1395fadb0f7fdacd8153c035e6d7de575323df7cfacea0712c7e2924217acc66657dd920d83dbb9371014f17bb6ef206bddd7c1e8c3e3d6c400e69dbbb81b9b2feaf1c1cf687f94cc8944a171bd4765a84fff9d62e125cc6da6176b4f00346644ba05835346d4ac1a7176318130bb01e8c858b82baa74a867691a11285224193864fb969d2b4e96e33d1c2a9d41cbfa763a44933b1b37d78671f979bcacf3c8ac4be22dc1ec35d0e8d24c1d012ce0d84f36229b7eea6b9c54d006d156535c2af160dc01543cb38c02872012c62e44b6a32559a8ca0045a873145e2a2de0d562c3cc2952a6f8b07bb9a6c4a5b5c212ce30b759d0bc2f04b44e455d78b433eb54ae7090d99e19db6d923dd9cf4947b468219faa9bfcac1f71bf2c33dd9ec00b9ab547e4b4c368dc85c5c9f24f3f9ba3d612ae03626073dc966859a49449f4b7da087acb18268ead4182b400e3b64c6f0696baef98db261c1d545db93fa76d5228d7342f2e2bdd27c2f26df4451dbdb3e45c7818c21c7737aff9d4e6aca8db10c64d77b326cd769a95ea714941f50ae125a9c3dc062bd9e4173f0ff97015869bb5f92bf89b63d68ee166ca16c39646fdce93f3240d418842323c8e7c062ce3597de29be5294f7a685ed76c446c598924c8b3cd5a981b7be3eb017f503c8a915318e8f55b296494ea9515aa262bc052cb5f417b5c2c223a1c54a5c473974af87514dab01e01ba91c5397ffc2781ed7b98ce6364077aa51c9140cca41ccf08f7c0298303b7c1f77f9cc987ffa3a2370fb9c6bc1f85970f484c9414141a56e236dd6229f4d00ccef78b9409db3cb72796a49d63d59f5513ef7526bb79ac344b42bee00a0dd19bf88fd8e4eb138a2c43c914aec2a52cbbf50b443f4917b5799d8dd58207808508965783039fdc9b94faccef478c1ae10e2f6311a2418ed7578693df9fdbb3975dc37152e4fc2d659cd68dffa39a6228663757a728d6627218317bf70b884ae22f64187f00f6387939551586822e82008d1842fe45e24aafbb368495a3548309d4b3f8fcb4cebe4cb75ea1f12e24045dc3e8ad8b5a9495284f5c1b10a0f05f6967f264889953db451e6fcfdedf019f39bcdad4ecb03fa0ecb5beed6e8986ad203d323f6a0e8edbc64e9d1053246f7e0f844e47a55f23d89dfd29762cb6940e744b57bb66f5598a7d29013d8f47798cb0e12be8faeb7c540bd425b0e9b6febb45c61ad980333207e65a2d5b96de1f08b257c5a7c8c214f96fa554ecf9475f8f24359785031dabba39dbad0a3749ff2e650ce53c9907d710be47c136a00d4a6bdc775d897c6f6370741d685d82a7f227e0bfa369f58f2fa5ea8ddc2441ddf038236b848ee47eab7b3bc9a90829f0ad24d9a59b288be309782d33c6f65c14b7ed779d235c37749564f4bef5ded3a87eec4cebfd9f262531b131ccd5b6e58a3fbc1470bc609e2e383a151f3e5ec3b22b9900f2285fbf322b693bb81eae7e476e390ee043931fac1fcbb9affbd3dc42609be282c42529b1d2a9723696125d24f9cb7340241a75ae48b34a41c21e9af930369a1bc0907dba6d9d76758a6add52377abddad06b23ea32d741df8930faa85b9d8e30c2c2c54a139f2aa0e84fc8ec2b1591420454d0f7e65f88e24e3fefbcbc57e29fe6f1453ab9dff3bca4f405534cc54d73a60fd3bdd20661de355020cd270adad3e31906417072b4cbe495287002fd370fd7d9d9a769cd778219873b929fc671b637fdcb4ffea600e2c3920c5d64f70ecd1b1c0a49e9cfe956621116495d7dec5291be18290d52ac2216ff6098d31ace8c5b2420e42136e62895d991ffa8ee93244881392d3ba500a6f1cffb65b018b79d7648ce03048db070033cd09d6ef93a7b0edf4d58c3d663e3e80356c5a66b2872537549a11cb12e0846a1ab79290029ecf6e597a6175b7fc8463a2e6d4f9c45b88b0e49233c0761c4a72dd858bdf262b0ef693ea010e16477a2f559e51960db5ce35586a97c3b606cbe9fbdbc928001e327447afb91474fc74bed0321cc872f7354536fefd78531e5717c9433035e9bbb0e8520fb70377932e1c105c923c4167f9651b9d264f6b6a989293c4f8e33e76097cbbf14779b93caa825450d72b8e0a23aee15e914a113047322c13f61fc58e3a5298408203784c66b6f9b70539a29c5a0547d511560c2826c951acde7cf1d9d61feda71533f14133712b6b722a6932c5c64555a838e007c711058a5504283a29f5bc4ac95e547b499dc2ecb747efa20e76ec1a42115d6cf46def4b2d307b0c6e4d60b3132953b8653b7e8094819964e782267f4d735525a5a73935fb05c840455292d1e719d6cc5b4e4117e896e290a6f1a67bcc7ef7600e1a59b8f9391fa210c81f07a6b5d08e3c76d63184b120daa31c28324f53432b75fb1c3cd335a93501f6fe597db02ea12aa760841b227352b6d78ade87c895250c2f9b400ebae9b2aaf29704598e244863f3cc187c1f69b85232ebe3a9f8c4e3046d333b39e4ac700edb94c18262ebda6d909dc83f855a3fe03e0566ec4f1f8e2d1c5deea2a1e7e433638b49a3dfbeaaa9e699ae7d70b5aa12be9ccb38967b0ed4dfbcb92144bf5cda78ec1876165752126d8c2064561dc67e29e4d339d9da0eed4853ec9a3e92e6190ce9b9013bd90237e4e64d1464997a9dd421dac11f7dc7482d4aed19bb9a3f7fe9954a664e0f1007b3f66cd8ec7f455c243e786de8da73eb0757889553d40e731128c94921a22eb9e3d5b428f67a3391e73bd8644476c1b5f8901054c03c9489c3675c310e3d9bbd9a6e9556e26353e3f5f661b366afcf510f7ca43a9c5b3a40a8031558251397bae83648fbec1c3c45822eaac78f722037934d7f8dd0c26eb88979570fa7de59e78fc412e94a57258b6476c2a34b483c23d4c52da11bd71d02c7afa40d8e8dd60f2abd2533a602e341e95f9998228246400f3e7861fb5735ac018c7251c43f6edd34efcd35199ffc1a7e184226760779adcfe6c469c4c37c9af3113bbd2f219587433b8b9945ea6361c10627752b234ca67e5f2cc7d5eef47af9b5bbc3245729b534459cdf0a740acaf11d25c45231bf37e8ad0dce14511f78725d06fc9b37b7c423d3011712eb28aa91c26230b9ef56fb53537810f6c33c653f7b2fd2f6114acca27ae6122438c8879a5003a6c6157c32439bbb41513f0a0b1ff8df8fcb84ab17d4deeb566e64015f206f01c949d7c9ea593df6a6837acf309f6a572a512b3255f8924a83363404820c93b68f28e3ee28d084b87b479464086123ebda9eec6bdd58cdb068fdb99cbb44363ec323d797daa2a2e77217f00a41d96bd8cbdd4e3fa20d42f61cdd3db4b9dad210a067a68190f539b259294c11462d63134db08462d3b7ce9af19c154313b41123e4762a37d03e004d33d8a674f2f61543c19bd4442bb70dce9add47c3a86d56e94c8f13a228eff2c7ddbb5344cb088e35eafdb7e77dab6015200ab2b4f07872725bb6579ec24b8b491462ef739f58283c755aec48f57a17eae105101bae4e12c57ef1b75b55158bf28ca7e666b60e046a1971ce53fdffb8ffb7ee6738c796988a377f75a4ef0339c758e7925e417beea160b3b87320988f76e2542855e30c5c3e66182811d524d71b54cdffbb8ca6fa194203d9d4afbb3ab8b7b5118db50701849a152538e76a20c69fb5fee3822d0f8aaf690ab18135d7fac3a54d2ae44db8518b1c40bbef37f734418041c0d433956503f1083d378ffae6e36b3af6bc612ddc36107497aba9f044be80cb3dd3891197b78c0b5f732729d2dcc12a4c3ba3003289194bea53314740c5a1e30b43515dfdb9bad26ad85a239df38b2801e5b90f641f038acaa660454270f8333ac3dd1035c46124f54af101f8000535e891c6af7467a8c280f0cfffed1816946aeeaeb8f4f6609b448ce8ea238d3e7e27b25abc35266540fd23ae7bf075b6c8550b51ed148c2ef04077e0c05ae2a5a46f7a2ddd406ea169741c64be3c597f3c9b0bea56973b64dbc6dc3ee54b5ce79bdff02f32e128a545bf44529b96281001073b98d70947a25ad9ffdb6ea30f9ae10be91048cef71ad10782d89bf64216869e8b8ee62525d3a75b45f3245765e3129b48ce97cda14e18ce8d71ff0a732d55ea771948fa1ce2efb7ab8754eb0b754a7067484e044faefe1c12cdb9554712fb903afbdf99caed47bb77c0f22fcbc8bf1d7f31f6c7e0b32572adefaa30855dadac79a55589ea8b1e5aa9b8084198eff1278630a8b2f04398200723050b79dd351d63d96c294afe4081927e0afdc2a94070e4e7938e3ec7b001e99f89d24c0ac9333e45e35db5ddc3611c7f2479868ad426484fb12d2829122729250c321c604193fd46373d3fd5f81684b53aaced7bb5397ed8295bfec6bd507f9c95255f9928d964038e04ae749c71ac230cab522c3df586b9a9c9f4f827da498c9dbba50f63d1455affe87f5ff0228bdf551041a729e566bb0290f7874d3be1dfb47bde59c43c688facbf59676eacb65922db6cc80e416a9e8549fbcaccb72fa88a96e33b25af225289112e69e8fe2c8a1ae084efa8352ad1b6eaae66fa64ada39a7ba27d00e1e8153e1602b8bdf0b4f0b27b3ca29ebbb280d0ef486a9dcaa69f7860e0fae598e38c3023fb2fa1738d244b4f7affe39fb2216915bdea0c7c61d43a5e55ccb6420c4e4788d559dbb1ae51422e65e5811adc57e93b1812ec165e86d527ac06bc767916e5a4a47a0c89219992b714a371aef9b439ab791ae0b62583cef95828435752c8fbe81808844e977a405e912cd3d7346eebf2bd2f64764f54c6ecd36fd4c0f4f2ac903e77baa676afa2f6bb890fbcfafd5f330c9d3f426b61de7de5fbf2ad86628685b552d2851a2aedfad9e8a72a5fb51a23ff70e7552b9f70921732e7807de32ec4b7ae4da4d5dbc37870a5eb9b645ecedf088dbf5852362dc1a824f33b058b9f35843af92bb18a5d26414c3a343a1c8cd33a96041ec711d1053bfe190099da44244b0100094cb9a4b23cdb46299bac0930181a4ca5944b94f6c2555002dbaf213e6dcfd36a7b7a9ac19d53362213063b55c36c130f2ac1833dce5719be87cabb6f9c13e8404c041697521a7cb297266a29975074fed7b0ec2042b5ebbd44e13f70100d8789ca6cce1832015998e9fb3fff45a955c172f47b717fbb1f6b763d0c81315d6c49d6265ad724a3f1d8c2f43c98d42ff6f8b3f1ee3e00727fe02e163bbd2fef7aefc46bf5302953b0290d30b8b84df4c6b53598f9ca37bdc87ac3a99fede46162fbbe28b904b17918cb947ec2907df2e81d8937e81178d675b0f1530667558aeab84761a7c797ca89188f0cde7d3fc5225c0be4a45573d1462412fd2b9cda1707c064e966146d392ca72c70fb35ccdd9204c4f017971bedff251d3ea80734e4b318f54fc070786fde9de6bacf53486ffca4a6426f22b9b108b71f1af286c98e7a019c2c19520b1f091d60ebb8799106479abdc4cec9bde88e8a97497b91e5a819dcbe29890b93b81df97ecb553162744f7123533b4e684dad2e4b6d924b72add89698ebb13929efa543ff00da368c731066c15b2b154817917431f98ca003b31e53001604c74d98d8c08be6645a97fb73f1c08d210db0b4575453b9dc17a01e3fec89a25a5aecf765d90cd3cd3a9722b6ab8f434d7deabec9106fb2dfc0b84053461a80fcb05c33514e7f6a53ec2a57a9d9a9d043c6f09e9a6b9bd321c166a9aab6ac83bf77db2d088c7d7fe06014d9d681898f68afcb7b9f0b0b9d547d503f110cc164bff4e9bb47371637b7339731deff78f3099f95eb6b75bafb2c5694f8716570ebb914c528a0a32c5cbfbf1eb972bec02cafda1e2884548145f7905fd22f15ed21e64b0daffdb9fc428df2b31a2495437f26e6c4729de49c0b64efda26d046f51abd9ce3bf3d87956c9819ca0d0f927685d5c17ea034e1f2619db6109707d188744d7ccbf60a8c6332666f9a33a8b08df912452ea54a946082bd028c564b7411eae6161f2cc93de80697ab038cb00f4e5a0847357e164e302467e4066f67e0133a6a869227828efd3f218d484c9e87dc4af0423e06f093b32437727be7b8f4e4bbf457e1993920529b4ddea40379cd4eed03461b0c3245de23015a097686afc91f3256f2ca7851fe7a7a97ddc0c5ee52a929d98d21476734651a422158a8e24a485f95d3e9dcd406d0806e6c0df8c746dcbed2dbd3e373d9ce77d923bd0159f99cc277b2e59730c726aa96d6a11ddbc31689d7b1fce8af9a3aae7e29d6328b2389f729ca7749e16069af1cbbe0b6f08c5247aa69133302bb7ef26807f0eb0e2bc551083fe1fe4c34c8ea665c6c2dae72a066d20932d17cd333b510f44d23ac8e2ad5f0a2a77b502f68f3b5f753148a1c2a745622a5c4bf581f904fb5ab200832a6b4e6f2b833ad77abc90310a24fa7794f2c60480d1b5d2324b227b27c6ec57d600751bc28742fc76bc12627d19df3ba5f25ea047608baa1d8cfa7c73d979a7deef8b4c122eb4a9887e1bfe76478aa5d3103ca985d7b5165e6c5044b7a330713b4c07c5f09ec25c8679c43c3badf4575aec994706ed5925c71f0d39e6e049b504c6d200a7f5ffbee0a1c98625a433ebc9fd216c3313ebbb55f723e79c8801285440c48e22bdee4fc97a2cb76c4a544f9e45a9b3e56146efb0c179852e529173ca4537879a574a2e201020b3956b05e378cc980bd54cf3ac2aaff6db5451e3797b93bb4b8eb38a245f9c727666c72cdcbae901ab52409cadc674d6bb5407f34bd55968c4619bc3b63b18c0737bc0f657aabb04f1a2c1a3fc00918800192af677b3194528a63ca026fcae275ce60a8e8a888874d9fecb640ac4eeba8afb3bda43e7ede64bf95f7128bb4885be9002f37971d05ab0bc2eec6f10409bc7fd7f32ca9cfebfc0439e55b9de4d938f18ffad7c0a21d1cd2a1fc459b4b68df4d3aff8069900320ff7ddaad72fcfac16f34ebe43b52f5907ab14e9e972d9e5245cf273f40eead0287e095fd4cd64554ca7998b43b01fdd46082296646c01611e85c65e6713e1566695c1a9eaaa9a730b2d54ca50a06998942828490ff9f58be24a8743d03477776a48687cf4446363725f21dc1b36975b73b10fd5dbf973d7fdaa23f10a121b9340a5d44642685fc22c204e4147e7a0305108cb2305da7d333627a851db9a2198549eae027eab78e5d6b7b4206e8d7eaed49d81ff468e70aa7ae18fefe7c2651ba70552c06f45cb63b74fcd99fac4c6f81964be981a63da067febe14488f1cf88fc7aab2b92cfbdbec118202221b28a30832e012a39e0a7acaa5404e5659f41be7636d90f2399282e8dd7681e556006757ccbd50de63fc77683c5b18d584cfc06801b59e92c114a317ebce30157af13ce706fce9e89ff2ab49286333a0a73db34fcc8a7da1e2e12f82f972e9787f547ac9b92a2299d3bf118292e0b48ae7547ab1cdf2901ebd98cd46e3ea436f7718ac98dd797fa22803c45f3ff91165728228fde51a841b3fa10279a45c763fdb102b04369238de17dda5eb06b387db5ffd5bea8c33b6c7ae0d6e6b48a89c212c7754de6644dfedab76d62bc6cc1cdcf53ac7f84f28e2b84ee3b3c3ba51f3626014f57bed3dbabce345e36d73afb323f6bd9f7e56116669f6b7c8c17d114cb97a193e3a304cf4562540a398536004edfdb0f96c807e1b673c49220bafa4b0635455a6a00025815f6724578ce199a2baf7945b49da5e112b1d72c6c9307df1f356fef444165ae7672edc36c6773c8f56bd83a0d575a9a52e512c201fa46bc986048f04087cb580c48b3be25357a8f7d3552f40d51988bbf05b150b8d4be60cc5de591b7920be757200d44c0d03fe67a22d021454503be62ba82a3f1f4e2e649509a23b8abe1b4f44a74fc135ab414ddf6a0312aeb694a846e746709bd661f3cad6343eb45850b4d892cdaff796abf5dcf3bac1fa69dfe9ce34013746d282136e3a49fb387bfe9b457e2129597c6eb12378325acada5878d1966d0a8f17a89a16fda7304d8e343d2d63884cd6a9ad5efe18efd009d6a8dd64995071b443d440ed8812247cf9cd789113bda90f5d50cf299dc76af1bbaf10926ecfac30308acc5016701f1b194565429ec4b88c5fbd4689ba416792a0d7fab735d88910a8304961b27254586274321d679d337dd53157304c8e200df71680d5e39297e0b5f45f113c3724a7fa26242d51d32d6e9b2a8c81fc6522844be3901c7122aee55c36c1d19597caec8a12113feed7c0203e7450b8d72d3b8945438387742a52fae75b0b06f0ea0501f5fa28dd0609d8e08a6e79ca5a3cfca47a1114b46e4efdd81373695354769122a1722c7595e49ea7f4490bc6677e509d6d78640a13ba0eb23aa53975e5a9b00db60d44a29eef62b0381927cc9dbb03ca087997640eba8fe29b74589da8d84b08363e2f1a693237a85bcd640fb96d3642e5b3354ba490222c02730b3bb517dc4f4c912093e19ce6c6efbfa29cd2c261751d86173582235cdae005326ceb0a8a7153476fbabb1e2f06cea6f330739b7793a24bb3b232ca55365b177da1d326c8b19f86838bf2ce34073c4afb40e6dcb54c8d35ab8e2b767261151ca8e8f7f2046c681f3eb80033e4927f6df38c635a4be847b25394f42a9514cb1fce2d692eadbfb27255999e8083221c8e00e8e1b964af5fca96b4d2f02e9b1d2d26aec302b7ab99c7ef23931d3d3a05fe261d3aa4f90a0265608edd9b6dff439bacd9648109176877a109446aab9bcf445d1092e0e94964d853218fde263c2460c319e022a18208ca22f69b6db04a8735b3980cd2e7202f3c8649b0836932438e65bb09a6233bd0e61ffff863062b891c37b9b94efb8773db3ebf21006ee1e9bdb9f4b5a4679ed43992a89c5342cd044365c6a13cccf1b8c1231af6f3243b2fb6706975e3a84779e128ee08428d56fd17c3a31fce760a3b9d933c5def5aba59b3b56b950e7f6252266aead54342f6a528807720e1454a9181cb54438f1ac076d63a952f1c8aa2465282eaa4c591a520c71d9d0ba4b7aee9b5b0aac0075033b15ca8591b9652caf2d1f31b19460bfc2f6084a34376bcdbc76c496f361b65d80b0d3d67410f93d69ce6661d2311a076876919cefdd7c739ca6175d6c4e5546d7381073ebda58a8ae85d9a2ed961660d7075c405ee97629037d376eff7f7ae4b76225a33b573123ff3da7b533b5bdb351303298badeaeee1dac1eaa657e84d83a0b254c33c793994e90c7a4bc8a5e4961db4a8295ee85bb3cad3de6dd31dfe78ff056c5e72ce02f94562361b1e9e6aa906d26b111cc08dde576ea565b58b041fb16fca12c247712a321ecb62ec4801d31c16fe1d3a4a497f358cb7b651db2a3906b6eea313cfb45a8b0dc62161affaa378d5d09943d4660176cb4d23c50e9b8d76afbc9d8f79043eb97b60871a2d38b2c0480656181213b9622d657965a03f61164062d6e9e3c990008e6ac5564c64a36910e5b2dd59dbba81690ef2e7e93aa31f19e8398f356452c69643665106eed3832465a5457eacf69da3feaa8bcc3f4ad203c2a33a3ba4ccea7c93e9aa65caaee4fb37dde5f7e0b2ad757efcaf873d1f747270c791504ea55b3fd8eacfe05e1b2e8c3f66ec6491036d35087275028119ca7f3e53e31e54ce33c011f234daee8d029ca83f7ae607d0a3d2eb745c296c3e1c99d46aefa82c134f18b99f69fe4de86e4ca63134feb1f166c90dacd1dc655f5af44ab0dfa8ee8d1555ead2a93e044355f0d0fded3dcffefd1e60aba391517cf727f3cbe247f2eea9dd679164b3d5c6cb5bf09fd9cfc36fb3a556a9d0f997c4460bb03ba334f0e00a14dd5720b302c49ba470e157559f4aad004d50015469b12f534dd092d70042d2585d351dbf4010db7f20e1bb02f2e24f2ef90f4c8dfa8619b94dcb7674c16797fd187dcc1d866f7061ca0d2175f3adef228609a491bca359c64db186893e5d71d4a5ae576153a01638afc80a79bf81656a432c710328e686a9aa5ff1ce6d0e3876213db1d4eddff37b4ff2558dc846fe4214530738f3962110826e7211d55a6ba33ff09ca46183e490648ce412bd977925f8b206a0ce590819763baa0733288d2fa8f63008a996046a34cda8d36c84f29c1ffe02498a90dae16fa7351289b1b785dedc6926e8a43bca2f913c6e2fc8babc0c2fa2f210c27b05697c6963885d7b6bd8c3dd491c8e05baba228656a8f530875f6db964321ea224db8fdc14ff4c7f3b6a6caa5b8c058bf8fdf8a928eda7da34a8f606a50ac81e241c62d0e5cc7a6df6b99b5b652504fa51b4bda27e2ac2a7531a6a52dcd3fe9b359318f11685998a67014608813ec824ed2853c82c575a7ae7ba6fa7ee2b1f6b1ee355cae141ad52c572f4734d0f9dbee1d05288730718cd4ef8ca9823497032c81bf915de6dc4f17db41b66453241d85d5696abb2e77babac6d6d964adbf1de499e0427f4b81ea3ed79cd7ce59cff230c84f8f094a71d37e79f87d184eff486b9cd06c1aa1571ea5a86dcf5393c6ce4f8365d386fcadf2c27fd2f82ee012ed596357140f2d5f6612342b42bcc08e15775a1efb5b70dcb5285a6e6f5a06fce43ea939a6784346ef0a357aa7e563621cf884ca092a9810c97f742000ba0add8d3874a8b87c90c938452feefe1488b68a316ed10569d1b269d5f56eb8869d0a97c411c03db1fa6d354f79b8e2fadba07175579e06db6c7a671c0e85c89214f206c13cd071aa81949757b90b8d1e2b7c0b56c2888fdc0978be57c8495f794591b1cb6cbf7702f460dbe8735c244fa68e72e79febac04aa44ac338f000324e32bbe9e1612b8188e2ba072adba5671009636d3fc8a2c07b03450a087070411528dac6e8a3c78f7c48f0d93575f6f303667e20541f905dabc7895eef3c3ca42d58526f6c40d883a73c19cae7acf6b325c9cf963352678ea427e54123351abd74a4708b604392d4595cf9a9645791586c2c164b8041a5931d7aeb29c14caf7137e9ed542c77073a788e58bedeb71c2b38ba5d5f26e12cfc523b9272822d9b54a26a55615e1a373c1639e3c0c8e0cbc5fe61f7dceb8046daed06f10c150bd4791f54047f4e75ab2e98cfbcde417a75ddf0ffe3349d688582d40ab8e83d00e1e97d92ba7252dce557b10cdbf38685ba3750a1beb7398644ea92776f48061bc0d50cebb2f79b4ac4d7dc962572a5a3f18af8ca562522ad4cc1f6591e2285c06a0157abb67e6c9f2529e0e8c387d9878adaec9de7133a7d964951109db80216dc42bb87c4f231b278c14d382cfcb4b3f8a1b2b7959ad73fe9d4fcbabececee6dcfee81a8948058243e4016fca5faf4ec38b2ea288af3de462613b038bea2ec6b32ff0497c1fca82ea7c21f7bbb03269ec4f22a137a60e891921d6b6b7e2126a908975b2c14463564b515a8979b1721caa5021d3ce976fcf9270eab275367adb38a52924d5d56b5cf37eb944f322b53a1fc93839c268d7741aa7c5a95fb54b4fe26729e11eac12a211341f841f94eec55d96a05a95e3a3e034ae3398075646f1bffacc7b8a970f10d8d963419a8180799551f01357b8898a1e936181a859260e748fab2ef066695987fae3105f749784e9870b0f2d505486316aa65510d320d1e0ee8756ebe1c7436ad1ff84336a05faa1162687f85940d5af681afc0d4a96e7b4b3655e15429863535292ca8048d1479e90455e9d3045bcf9d9d01aea53128bc4b60819d746ef1d3d75e3b1e9dffdfd528ed816d4e49fbebf401e833ea012fea2c102a8bacd9a56de4c8a4278bcfa7edca7cef3aadb6759b8077470b5163e9d82ca275067b34fd98876e5220bb00598c27e33057aaf3b02539fc753c20b5590e1aa714c0c718e234443d93553e87ce46878444cbcc80961e766079a81ada17aab8b70fe142a976298d6ff6e041b868a519c6250ff89696cbea14eb58edc2f7bc96199af9594cc513fdcce42f544b802e26a6a2022e070c31bc20d0c7ed1f409e2671007ad09897b9e89ab0129b42dc9db80382aeb0c28e3bfd192956600038169a913b38d75b6cebfe7b9d1cc56d0c56901904d6ed165284c698b67e296900fcdaa58d9e7c3a8d48042c448ef0f252170cea2995cab781bfb436386aae291726e56290cde2fd3373fa85039bd071b9a99b09eaa629b2bd769559fd3e4cb38e8a682f2ad3d67f2192d6fada775106e6bdbb1bb9c0017d6f9428075548ee7c7622911255e259f32dd2f939c3e8796502a8d66d062d027656c53061b6a48fb127cd49bbf0f6849684b36af1b17201dd443592170ef8e50a454cd67f237a0af3a05bba235999fd2cee42fed9391fda8a8ba1796e741af22147d74bedd651bc94efc56836560734f6264849190e028c58bcd9c4154de499e119207faa61d57007061dc49cb9bfa42986185c6a24583a04ee910b0efdeabe1d5058388d5757b0fcbe1cc37043aef5f9d5486b495f86a8a444d75cdad477ba0b9a4b31b3d3a7e8d03b3bcde4e91a0a4029a66b7c4179f202c6a62da6b4d9e414de2385ead75aeb6277ee92c3e2e50d9b92107d012ec3aa0afce8832c489eb6172998f58ede30e3c8c077bbc179b8aff5035bdc980c6e452916238675883e0d8d562bd50709c1c6c036403b2418341d34240439fcaa58b9e75234f99cab1d3157cf62205271b5e21f504a283c03d6ac8c97f62b07bfb81609bf8c3ef570306e7f9cd412710a569841de54ae38875990095fbc7546d6f897b98a51952bb47b20260c3a06cc5fc0d2bdb14c92be118103f637db545d834c13bc29f6d8648afaa3ca8374a5bd1c4c61fdb068f3be3bbedebbc8a03dfeedbf1028f9720aafc57fbae8c7311f19cac1b0ac78171248076c0de404cb7779cfda12797c3bbca1158a95aac6bdde0d8f5b9a7765edd1d85ac72a095c9f90605a098393158a38b776ee55f631eebc9545514ae8149fa2c363d9a9ea3598d106ce3cddf5081e158044f5f61fd5b330d49392ab327099a9e02b5017b6a0ba40c79bc0efddea8b985088f49bc25809e410f77cc793d11ebf172b3498f99782b63d3e4d1284f24a49b049d2a0dc84c1e450faeb21439dbac51ece4310ab3a467dc467b8ae7289ea72e63823bb7548a3f62b1a60347eb783276ac6aab4cd30a3ac6b9a5898e178efa6a231c19f10a020b86fcd3c5918da426f8d12d5f3179c1d0f387c11f076524901b2de7dab38334e0556824dc2dcc5b002a3bc35102d7065ee51646a888219b8d1b8f8da1da61054dfe6b8894db07aa6ece11bdd1b73a37d7525f65fb442ed3dad732b00fbe347cb834076e6dc4ef8c17363ea4ecbff1bbf52e3f0edf8e36df151f71e97e569b66d289d1153b814c4fb11053ba5e7b43627f0648e31ff9fd86f91165cb3e21f8f7f22803a5f080694328c337869aad27cb665cbdb0f4e3b8c439fbaa1d2e307bf37fe00893dbcf3a61bd73f678744deddd79d78ce731eba24c2f00e9bc1f026f5c6c1911eecedd1e8571eef748424d90dc53fede92c1d3bbe10fe09a33a53380ac16e78611f500170df4147b88409ce860c3c312efd187739029bc4f7334bf7fe34801f690e0228c0bd04ac8a85dc03bae903e22ff9d806048ea2a6f2da11d6df0ddd6b639007e70604e314ac7f3f4f8b95a61306bda628330db6a7015015e752a92ba78159931f54fb9a085bf843095fddf85c01d3e69b6998c30b69193e9ef68ce407ed33776d59024547d1d91e25f94e44a7fa4f1e12116fab20c9354c6ad3a77afb23ab51304705efdaa28e864555ca965c21f860358691605ad03d8ed2d11bcf4b61561982fb9b930a83344d462d2716e16711b89f79ff06b5296083926d7f41f1959446cba5ff0b8d78519418974a45d233e736dfeae1ae486f92547f9f2c9c9eca7d8b612360bbddee8ddd3545ae8563796b99b3b64312642708d44f8b97f8223705ec505da69e246765e3da3236828564e0cbb427ecf9d24132e8f17e77d67f5518528dcbe5cc1ec69f1d720a3c4d27f049c65ac1e231e4fb416be8b7869024fe1e96f6b9cc1e101aafce0a57c5484134577d69646dafac08f8d6a1e31c3b48054ac950e162241fe09182561a70a9ef0f3a47292c55c991401a142a0d31082a7c95cbb9b118bcb5bc4bea972ea47fa28dc9c27bf0ddf9da38716adf228a42df66f583ca75041f21a022d74f340245733d596ee1ce166e2945d058b119189bd84101ab280dd3f0f53387ea8d9882f6006ac14914ff5460ee915cd442bf25831a1f5ac9e3c38285cd2a20f90237312e53b0ccb2122268770fda818c69b14a141326032e52e193b3e1e025430b5ef84206fde2c07c0bb586fd6136e99333dd29ccb9ef7b64159ab72d05ea4c39c6666b162f948d8d31750ceee964ef23390cfccf986d7c3297322084515d00a890d68c2505484e3fdaeab28c7b1e9896fafc1251ac6476f87be717f80ed35145fcd701fd8abbebcff77ea2d49f64ee7dba796f610f78d427be6644a796d99fd8f397b4cf730a53aae7ec75d4c3ed885ec80a67756bc1538a5a7027d3f0f44220bfcaf713e55f0ffe7b3b5c7e2e3e1db0648e47ec32f2f0b9ce93f797a76cfcf3513703705fa453bdaac7a84ae8b60f9daa7c33ff8e37620354f304548010637c236e0dd5ee51dd553110034fd1608b203499f1aeda209dd16438f54f2bd20a873cb83b2d84f2a9cf961fa51305f497e2cf8150a5a5d96959359adb6db9e9d892582904a46ffbce91c7a4340aca4e00fb67ef5b8c438932fd0a27525a90bbb4e426e51094c00134147715f2427e968f3910942b49cd05a3386735f93db11f3a506d500cee264fabbc297ba4766103b774be12fa08bea4f2e7803e738e38fd2254ad0710b49da5eee3269e822569175f06524885aa53f5d61de794102c8db7960e865e7ed29ef71fbfcf451c300e2577c9a8c90052a1c59b273c1ca4a56db6aba48ccb8a97d7ab534408865b44b66350f3062d3cf0d1a1bbd8620324050a16f844c1d20b15c42730ce1e218d7a86bb2e9a3e6eb50f59aff3201d717cabdf8256115eb9702a65eee03066de02854d75529a918489ed8b3308d80b293c17e325e7f34b570d0a8000711fe2655cd966af5e72a640351282b8511d7b7e5805e3b88d5cc0f038aa37cbf88abeb2a77900a655a5c517c2365a5d12913eae47abba632a6e5d77912ec03ecb41789b860643eb8fab994f90a03fb2ab13661f2473d082461ae165f25b6e42a7582dd4b0ee966cb8881c91150b3b852ae8cdb2aa3daf2e1b610d960a08299c9c1a30030337eb28ece02206dedde0ed36e4d2b1548f98f0016c40874c57fb100f082d7a7405553bdcb83631e47a6261bb587e05cfff1485089e780f7bd51e71c9e06613392daea3caab952b7918db8440ffc638f54b194693617b3137de49cc8d78a5d281e48dc0915ac04c493caa0044210bb68f6d953ddb1924dd10558e4fb7f88de8dcb6257eea3a2726010934ce45a73e7c3c3474da8d07c831a1d8bddc15df028d2edecd44c6df0f2175a0569fd9a822d5d0396fc5936af283b11e7e77b534953989331d95dada6b67a249749302540d4ccc78a8e4aa475cfdf0162ab5d6d442e03064d9b64bc4f287ba75de722d234fda0a333f6365fbef5315d1e49cd0d219ae2d102896d7c1877c17901caa65c5364647b6c58ef13071fdfa022a20c88681ee1e9301ab19478babee05333059b87b956b5beae8229c790911449ddc98b77ce7dbec0208364eb7b0c9aee1d9e9b3c8d5ce6647c10820f4f48c4f2d4b0a58b601abbd5a3512875e47c13c424fda1f9126b2b5f13661df87ce532d540ddaec51b574c9dea8e86f06140cf6b98ca6a06bd556d018e682e0d791f0d9220b43a999563695f916475f4237f57fb0450a4beb1b516e1747e0fb3cd1a51e46fbdafbe1afc83877ff03c3c12b60e9ab65f851699c4733e92ecfe6c94b741735a5d396a0db43b651e1bbf2d5fd6e3ebadfa88f8caa4b968ae717aa0694504a3e7f177c449f992886300a224e516a4aeb9ddb1ec4901a3666920c709125cb8db4c14fbe4c02a051f1222174733c41646f5baee10db00e3c36c922138e956709b645b752ab26002eba94f067384ef471b0c38e79b3d1ae7e46fb0c01b553f1ac860b8f1bc6d2152795747ae5590e2402d8c8da926964ef39aedece7e740aebcbd97be7b72430c598d559f4116ac33e2466b091bb45bba2d5739472c220e95e4d06456259bb2d673242e69da8e89a41159f98aa21a1dc2b3d1620193c3c29cab172c9880492f264c637d86210bd19db167b8ec8924634fdbd75403afe98799b96f9195dac9650f751d100fff3a997a06a6105238d177308210740a42c10c80c1769fe0cd0b12b5aa64e861dc359b6aa641ccf3e3b7d9ec5504511ad4670f4d677ecb1e2d693bd53372b6341938803d7fee2523267df8509c9b69ac5b717437a542f470bfc92123deb89a8e8f3041e36bbbab547d8547c0ff2ac03f142acc0564577131ef9eed466038f59283b533a8e421e50a3da7cfeb319a777a36496c59df27cc2cb9028a1aede72aab87fe119c480a36ecd88e6121c4aa3795cf3f3ba455a7fcefe7c6ebd5b19ddb1c35fa8b8c572fd894769790ec839d647d7e00075ade17edbcc2e4d5f68002d12005e88b848c7abef8d900255343a345caf5ad05d58687bd7e24a2c5dafbbe262515933ae1824b7270247180032a728d8316eceaf193d46024e7ef949f25fe8a217c1a1ba82a40c7cdf7d73c582c8554cb54c84239a408234be262fdd06dd08a4c5cf7121485237c5b8e2e9d06be7140ccbd3d0f696c08441a5e49262e45406309efbee92521b2257f036dd6be95f83465915c3d96896c9755ffeba0af90f78c294d24b794da6638e49620f5b47aecdd7c06fb256261ca85ea8a281943cfb54d791d092802d4a6b3e414bae0833252f93dcd4239f50ae6007c33cc3bbaa490762e11ccab9cc9c261181677270efca3439844ec88706ede614d9ff8c23305535636c3a121547f821206dd2c53653b652f1047035a605e4a1d086055446d40bb5735a46583df14373d9c9d36b455199518fcc7093c3b7bded659fc8462de8aa0dda87c58864cc008cb61e988bf478a451881c8d4bc2869bb8173ab3af66e82801c14656693a88d09caa897349ddfee9463266d342258066323ff8a87eca584d1debad375bc87eda5636980fedd5aa7d9b9995fa6a76f183b95f8c18006254b2d621a4ee10c1ead9118fe790876c30448c3be10e4b8e1e1092f4081bd289afc59085b61b6b4f9bf74bd6b74d585bba7334cf6b163ca3bcbc2b0b4c2a78af83df3bcfdf1f45a8f50f02f64152b79f31a817aa4ecc878d5fa230b07ec8883f47cd2fddce071b46b1d1f9bbcadfc2bdc91907f36965fa966450af76c8f039b9e70bf110a34e54303f8b0f9e4117c6b82bab02f6c731d9701c6f0d638fdccce9073819bdba6e2506417b2294f386f42d2216c81a587deb25b98ba4873acfc31ced4beb05c621ac098d4e0ee20fb4ad13be421df00d59b6c7ce34fa48b4bc949f5321777dbd98cc809f701f08ecb136f41b77582abde0098dbf4a752401d65acf771e92f8c0f4a3e762053ad882469289f7a4afb15798871bef514ed2524f85ceda3304fe2599cbc420189974b6ccbc82c69c068bfa99c5a2a8c615b01d3bf62f003f7408112928d181f83bafd54ac40f8d75cfc0cfc031d6107128ab7d3b428f79755f7660f0913b69acba39757eeb15afdc07eda6e32ac92448e8d16934e4b947bf412d0fe38e25d1bd515d1128866812c9953d07eae021458a7d6d7f95"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sendrawtransaction",
  "params": [
    "010001000eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed88728844... (74406 hex characters in all)"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "0f854c74d342127e98f090d3204d800c7e2892b1ac65005f1727c01efe52b15e",
  "id": 1
}
```

### `gettxout ["2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "gettxout",
  "params": [
    "2625f32a9088df0e265fd150c48b65762e9a0b1df0db5a4f599dc83a0f5eca8e",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "bestblock": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
    "confirmations": 4,
    "value": 0.05000000,
    "scriptPubKey": {
      "type": "policy",
      "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "hex": "be490f1ee917919012ed4eee19e2f911660fe3cffda39064dc511f59a571e85e"
    },
    "coinbase": false
  },
  "id": 1
}
```

### `gettxout ["a14312e3009613133e09d853b7d6d173791528a6fa7fa8adfbfb8f82b7dfec89",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "gettxout",
  "params": [
    "a14312e3009613133e09d853b7d6d173791528a6fa7fa8adfbfb8f82b7dfec89",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "bestblock": "7ad0e8f1bd9baae59f53c52ca639bdaa7d2c5f99c0564ee8e62c036e2dd4dea6",
    "confirmations": 5,
    "value": 3.45458635,
    "scriptPubKey": {
      "type": "policy",
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "hex": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4"
    },
    "coinbase": true
  },
  "id": 1
}
```

### `getmempoolinfo []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getmempoolinfo",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "loaded": true,
    "size": 4,
    "bytes": 148853,
    "usage": 148853,
    "total_fee": 0.00200000,
    "maxmempool": 268435456,
    "mempoolminfee": 0.00001000,
    "minrelaytxfee": 0.00001000,
    "incrementalrelayfee": 0.00001000,
    "unbroadcastcount": 0,
    "fullrbf": true
  },
  "id": 1
}
```

### `getrawmempool []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawmempool",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": [
    "188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445",
    "0eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c040244",
    "0f854c74d342127e98f090d3204d800c7e2892b1ac65005f1727c01efe52b15e",
    "... 4 entries in all ..."
  ],
  "id": 1
}
```

### `getrawmempool [true]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawmempool",
  "params": [
    true
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "188d7e621baab982dca5ee9c3d55f05eeb4f890a27f9f60264a68b1ae0b19445": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "e3c8e7972b5f93d7086a4a6627c02df7583303bbbdbe2d7526c92917f4eb1a1c",
      "bip125-replaceable": true
    },
    "0eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c040244": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "17b190db4b8c4b3136d7864488f2553dcd0bd6c29472296353be163ee9a0dca4",
      "bip125-replaceable": true
    },
    "0f854c74d342127e98f090d3204d800c7e2892b1ac65005f1727c01efe52b15e": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [
        "0eb14ac1d576973f84fb7c336da11f2c21ad5b43ce8085ed887288441c040244"
      ],
      "wtxid": "51bed9b4cc0b282a2753309fcf21865fb6b8187d2bcf0cba5e5ac596fd8a7554",
      "bip125-replaceable": true
    },
    "f01a21a5b097453f2e8b1eb07669b8d0dae8dd85ddda0930f612afe733c55ef6": {
      "vsize": 37244,
      "weight": 37244,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "fd77f0c58c66ecde08e2d9ec1194f25898f16591aef578217fd8f97cd98ce376",
      "bip125-replaceable": true
    }
  },
  "id": 1
}
```

### `estimatesmartfee [6]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "estimatesmartfee",
  "params": [
    6
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "feerate": 0.00001000,
    "blocks": 6
  },
  "id": 1
}
```

### `validateaddress ["dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "validateaddress",
  "params": [
    "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "isvalid": true,
    "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "scriptPubKey": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
    "isscript": false,
    "iswitness": false
  },
  "id": 1
}
```

### `getnetworkinfo []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getnetworkinfo",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "version": 100,
    "subversion": "/qubiqoind:0.1.0/",
    "protocolversion": 2,
    "localservices": "0000000000000023",
    "localservicesnames": [
      "full",
      "archive",
      "mining"
    ],
    "localrelay": true,
    "timeoffset": 0,
    "networkactive": true,
    "connections": 1,
    "connections_in": 1,
    "connections_out": 0,
    "relayfee": 0.00001000,
    "incrementalfee": 0.00001000,
    "localaddresses": [],
    "warnings": ""
  },
  "id": 1
}
```

### `getpeerinfo []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getpeerinfo",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": [
    {
      "id": "b796077d",
      "inbound": true,
      "subver": "qubiqoind/0.1.0",
      "services": "0000000000000021",
      "servicesnames": [
        "full",
        "mining"
      ],
      "conntime": 1796346000,
      "connected_for": 0,
      "startingheight": 0,
      "synced_blocks": 0,
      "connection_type": "inbound"
    }
  ],
  "id": 1
}
```

### `getconnectioncount []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getconnectioncount",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": 1,
  "id": 1
}
```

### `getmininginfo []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getmininginfo",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "blocks": 44,
    "difficulty": 200,
    "networkhashps": 0.1,
    "pooledtx": 4,
    "chain": "devnet",
    "sharedifficulty": 6,
    "pendingshares": 1,
    "rewardpool": 202.70173211,
    "subsidy": 5.00000000,
    "warnings": ""
  },
  "id": 1
}
```

### `getnetworkhashps []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getnetworkhashps",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": 0.1,
  "id": 1
}
```

### `getnetworkhashps [20]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getnetworkhashps",
  "params": [
    20
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": 0.1,
  "id": 1
}
```

### `uptime []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "uptime",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": 4,
  "id": 1
}
```

### `help []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "help",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "== Blockchain, mempool, network, mining, names ==\ngetblockchaininfo\ngetblockcount\ngetbestblockhash\ngetblockhash\ngetblock\ngetblockheader\ngetrawtransaction\nsendrawtransaction\ngettxout\ngetmempoolinfo\ngetrawmempool\nestimatesmartfee\nvalidateaddress\ngetnetworkinfo\ngetpeerinfo\ngetconnectioncount\ngetmininginfo\ngetnetworkhashps\nuptime\nhelp\nname_resolve\nname_info\nname_history\nname_list\n",
  "id": 1
}
```

### `help ["getblock"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "help",
  "params": [
    "getblock"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "getblock \"blockhash\" ( verbosity )\nverbosity 0: the block as hex. 1: an object with the transaction ids. 2: an object with the decoded transactions. Amounts are in QBQ.",
  "id": 1
}
```

### `name_resolve ["alice"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "name_resolve",
  "params": [
    "alice"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
  "id": 1
}
```

### `name_info ["alice.q"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "name_info",
  "params": [
    "alice.q"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "name": "alice",
    "state": "active",
    "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
    "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
    "registered": 44,
    "expiry": 104,
    "fee_to_register": 1.00000000
  },
  "id": 1
}
```

### `name_history ["alice"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "name_history",
  "params": [
    "alice"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": [
    {
      "height": 44,
      "op": "register",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "txid": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9"
    }
  ],
  "id": 1
}
```

### `name_list []`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "name_list",
  "params": []
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": [
    {
      "expiry": 104,
      "name": "alice",
      "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "registered": 44,
      "state": "active",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "id": 1
}
```

### `name_list ["dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "name_list",
  "params": [
    "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": [
    {
      "expiry": 104,
      "name": "alice",
      "outpoint": "ea404a5de83836dccffe5bdec70cb5d56c28c7342c3a1c6890ee93d2bfb211b9:0",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "registered": 44,
      "state": "active",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "id": 1
}
```
