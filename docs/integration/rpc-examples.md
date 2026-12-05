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
  "block_time_window": 43,
  "capabilities": [
    "full",
    "archive",
    "mining"
  ],
  "chain_id": "qubiqoin-devnet-1",
  "difficulty": "200",
  "genesis": "3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d",
  "hashrate": 0.1,
  "height": 44,
  "issued": 22000000000,
  "median_time": 1796344740,
  "mempool": {
    "bytes": 74447,
    "count": 2
  },
  "mode": "archive",
  "network": "devnet",
  "peers": 1,
  "pool": 20270173211,
  "prune_keep": null,
  "public_api": false,
  "qid_open_height": 5,
  "spender_index": true,
  "subsidy": 500000000,
  "synced": true,
  "tip": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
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
  "filter_hash": "c6357502615bad58c1f33b290ee6b447f17513cb36ca1c18f34e8455478140a0",
  "hash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
  "height": 44,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "mmr_root": "55519688701b8a67f2be6dc8288c6aef364a3ee958f13af0e396b1152571d95d",
  "nonce": "69",
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "prev": "a96ab9e3229297fbdd0ee1d08c53022644c2c320afa8ab217d3d22aa6cdc6ece",
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "timestamp": 1796345040,
  "tx_root": "ea59b5d4bcf3712cea320ee384c84f134e673a7baec40c61316224e2b737a879",
  "version": 1,
  "witness_root": "6a66807491242d3c44c5458f9cabe362c43ec9c1010420c270213025e7bccead",
  "work": "9000"
}
```

### `GET /v1/header/da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3`

Request: `GET /v1/header/da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3`

Response: `200`

```json
{
  "difficulty": "200",
  "filter_hash": "c6357502615bad58c1f33b290ee6b447f17513cb36ca1c18f34e8455478140a0",
  "hash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
  "height": 44,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "mmr_root": "55519688701b8a67f2be6dc8288c6aef364a3ee958f13af0e396b1152571d95d",
  "nonce": "69",
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "prev": "a96ab9e3229297fbdd0ee1d08c53022644c2c320afa8ab217d3d22aa6cdc6ece",
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "timestamp": 1796345040,
  "tx_root": "ea59b5d4bcf3712cea320ee384c84f134e673a7baec40c61316224e2b737a879",
  "version": 1,
  "witness_root": "6a66807491242d3c44c5458f9cabe362c43ec9c1010420c270213025e7bccead",
  "work": "9000"
}
```

### `GET /v1/headers?from=40&count=3`

Request: `GET /v1/headers?from=40&count=3`

Response: `200`

```json
{
  "count": 3,
  "first_hash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
  "from": 40,
  "headers": [
    "010000002800000000000000281700a6cd7d53fe728c6ce256f3db2b2c08ac21... (600 hex characters in all)",
    "01000000290000000000000098b9f250251da730d8bd435957d38b82069ab43e... (600 hex characters in all)",
    "010000002a000000000000009ce9bf0e52a32c37022e717547dfd0dc6bde9891... (600 hex characters in all)"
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
  "filter_hash": "fd246738e517f397d636f343e23be128163416f4e5bc39886aedc7d0f6623a4b",
  "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
  "height": 41,
  "in_main_chain": true,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "miner_address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "mmr_root": "6dc18b65237d60efd61d029a12c9d1b8360a68d4ce1096de22fe46022e6f0d1b",
  "nonce": "336",
  "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
  "payouts": [],
  "pool_after": 18902755565,
  "prev": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
  "share_miners": 0,
  "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
  "shares": 0,
  "size": 37556,
  "subsidy": 500000000,
  "timestamp": 1796344860,
  "tx_root": "b4e16842cbde40150e3d618d9ba529b3cf5ae9a6017cac83dd08b89f8c966733",
  "txs": [
    {
      "fee": 50000,
      "inputs": 1,
      "outputs": 2,
      "size": 37244,
      "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"
    }
  ],
  "version": 1,
  "witness_root": "263d75dcb41301669c36af85542e73d9f3ea3d16dab89d9b3d7955d36b31c431",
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
  "filter_hash": "63264529df5ca43f60f4decee23c87c87f44c3567d9198a18f7384cdc3b2f47b",
  "hash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
  "height": 40,
  "in_main_chain": true,
  "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
  "miner_address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "mmr_root": "466ac617eef042cc08e9f0b92899eb85c927c1e2ca44a38c212f318929224caa",
  "nonce": "94",
  "payout_digest": "d2f25ee6cfa97e498adcb2e42f60248f71a231a07f7a9c36ece2041d9f587ef6",
  "payouts": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "index": 0,
      "outpoint": "79bb3841a730e8d071f422620085626d06641c9c459321a2288cd377ab193693:0",
      "value": 345458635
    }
  ],
  "pool_after": 18476834018,
  "prev": "281700a6cd7d53fe728c6ce256f3db2b2c08ac21551fda90c4b005db93badbbb",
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
      "hash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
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
      "hash": "a96ab9e3229297fbdd0ee1d08c53022644c2c320afa8ab217d3d22aa6cdc6ece",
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
      "hash": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb",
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

### `GET /v1/tx/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Request: `GET /v1/tx/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Response: `200`

```json
{
  "block": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
  "confirmations": 4,
  "fee": 50000,
  "height": 41,
  "in_main_chain": true,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "pay",
      "reward": true,
      "signers": 1,
      "txid": "f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007f3d2e8ce",
      "value": 29144731
    }
  ],
  "outputs": [
    {
      "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "commit_hash": null,
      "data": null,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "salt": null,
      "spent": false,
      "spent_by": null,
      "target": null,
      "value": 5000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "commit_hash": null,
      "data": null,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "salt": null,
      "spent": false,
      "spent_by": "01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e",
      "target": null,
      "value": 24094731
    }
  ],
  "size": 37244,
  "spender_index": true,
  "status": "confirmed",
  "time": 1796344860,
  "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
  "wtxid": "9db7e4f322c4792ddae08e187ce5ac273d55c3c9e7a02c3acf2b106656717e1d"
}
```

### `GET /v1/tx/5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc`

Request: `GET /v1/tx/5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc`

Response: `200`

```json
{
  "block": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
  "confirmations": 1,
  "fee": 100100000,
  "height": 44,
  "in_main_chain": true,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "name_commit",
      "reward": false,
      "signers": 1,
      "txid": "2491c9ed062678ad77ff1734501380b2a57b5b92a99c9f94234f3823932ca0e0",
      "value": 1000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 0,
      "kind": "pay",
      "reward": true,
      "signers": 1,
      "txid": "602926e08058bc4a4705b63889e6ffa93571f6dee008b36ef54963ed0416012a",
      "value": 215182010
    }
  ],
  "outputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "commit_hash": null,
      "data": null,
      "index": 0,
      "kind": "name",
      "name": "alice",
      "op": "register",
      "salt": "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
      "spent": false,
      "spent_by": null,
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
      "value": 1000000
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "commit_hash": null,
      "data": null,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "salt": null,
      "spent": false,
      "spent_by": null,
      "target": null,
      "value": 115082010
    }
  ],
  "size": 74471,
  "spender_index": true,
  "status": "confirmed",
  "time": 1796345040,
  "txid": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc",
  "wtxid": "e01636db5af8a7e3b8a7f0f85d9e5d62ca8654619e1323795239ce6d3debb72e"
}
```

### `GET /v1/tx/01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e`

Request: `GET /v1/tx/01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e`

Response: `200`

```json
{
  "block": null,
  "confirmations": 0,
  "fee": 50000,
  "height": null,
  "in_main_chain": false,
  "inputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "branch": 0,
      "index": 1,
      "kind": "pay",
      "reward": false,
      "signers": 1,
      "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
      "value": 24094731
    }
  ],
  "outputs": [
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "commit_hash": null,
      "data": null,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "salt": null,
      "spent": false,
      "spent_by": null,
      "target": null,
      "value": 24044731
    }
  ],
  "size": 37203,
  "spender_index": true,
  "status": "mempool",
  "time": null,
  "txid": "01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e",
  "wtxid": "90074f9b17e4a1a89c2869e1d19c393ddebe0bc0b06d13085e5d57beac0fbe4b"
}
```

### `GET /v1/txproof/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Request: `GET /v1/txproof/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Response: `200`

```json
{
  "block": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
  "confirmations": 4,
  "height": 41,
  "index": 0,
  "proof": {
    "index": 0,
    "leaf_count": 1,
    "siblings": []
  },
  "tx": "01000100f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007... (74488 hex characters in all)",
  "tx_root": "b4e16842cbde40150e3d618d9ba529b3cf5ae9a6017cac83dd08b89f8c966733",
  "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
  "witness": {
    "index": 0,
    "leaf_count": 1,
    "siblings": []
  },
  "witness_root": "263d75dcb41301669c36af85542e73d9f3ea3d16dab89d9b3d7955d36b31c431"
}
```

### `GET /v1/rawtx/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Request: `GET /v1/rawtx/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9`

Response: `200`

```json
{
  "hex": "01000100f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007... (74488 hex characters in all)",
  "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"
}
```

### `POST /v1/tx`

Request: `POST /v1/tx`

```json
{
  "hex": "01000100f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007... (74488 hex characters in all)"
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
  "hex": "01000100fec493be0245ef5c034d3cda5d9353372a6dfee55cdd316eb18827f0... (74406 hex characters in all)"
}
```

Response: `200`

```json
{
  "txid": "af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a31"
}
```

### `GET /v1/utxo/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9/0`

Request: `GET /v1/utxo/eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9/0`

Response: `200`

```json
{
  "address": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
  "commit_hash": null,
  "confirmations": 4,
  "data": null,
  "height": 41,
  "index": 0,
  "kind": "pay",
  "name": null,
  "op": null,
  "reward": false,
  "salt": null,
  "spendable_height": 41,
  "target": null,
  "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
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
      "txid": "01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e"
    },
    {
      "added": 1798934400,
      "depth": 1,
      "fee": 50000,
      "fee_per_kb": 1343,
      "size": 37203,
      "txid": "af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a31"
    },
    {
      "added": 1798934400,
      "depth": 1,
      "fee": 50000,
      "fee_per_kb": 1342,
      "size": 37244,
      "txid": "678e07938bbfdd21d164a23ad8ce1345dc8511e763e33400a9a819bcd89a8cdc"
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
  "filter": "020000008749345c9f00",
  "filter_hash": "fd246738e517f397d636f343e23be128163416f4e5bc39886aedc7d0f6623a4b",
  "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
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
      "filter": "020000008749345c9f00",
      "filter_hash": "fd246738e517f397d636f343e23be128163416f4e5bc39886aedc7d0f6623a4b",
      "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
      "height": 41
    },
    {
      "filter": "0100000045ce90",
      "filter_hash": "d4a2801529f37cc41f7239d41fc93f90cc0471b89d577079ca70e018a02d1632",
      "hash": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb",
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
  "block": "3a71db2f1188e2f64d05f380d830d558a78dc2e1460a7d9bf1acc22dd88145e6",
  "height": 7,
  "leaf": "0c98ad61f8f04ed2d59fc38f53cda57fcf47b58d9da9493f5cdf04effce098c5c8000000000000000000000000000000",
  "proof": {
    "leaf_index": 7,
    "leaves": 44,
    "peak_index": 0,
    "peaks": [
      "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
      "0204425243360d17320eb86cfebce50610dffab041b1aa81a3250e09606e774540060000000000000000000000000000",
      "c1ad8c71f527b4f40a1c81f7013a08baae62dae921bdc976cd6274439633524520030000000000000000000000000000"
    ],
    "siblings": [
      "bb93d1f66a7169802efa026bfa249eaa495ef5cd5c54087f2fc38cc101fbd8aac8000000000000000000000000000000",
      "f9e3c6063bc3096eb292fe210483d71c8bc57eed20ec8e396fa73bfd6188c64a90010000000000000000000000000000",
      "593e7bc773ef992edda384fa8b0e5039ec51d6800c919518fdb227146136a77d20030000000000000000000000000000",
      "... 5 entries in all ..."
    ]
  },
  "root": "55519688701b8a67f2be6dc8288c6aef364a3ee958f13af0e396b1152571d95d",
  "tip": 44,
  "tip_hash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3"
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
      "nonce": "0",
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "e404a2480d8a0ccc3622831eb3248660d8729b6be34b16379f4a44c9056dbd8c",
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
      "mmr_root": "30eabd3998debf4160c4adac66225d9d2ca2c131f61c57be5ff63f41fd496c89",
      "nonce": "64",
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d",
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
      "mmr_root": "e90431c27826720b452cdc39dd14b3dbc17c3a34af7d82c7e18b6833c311063b",
      "nonce": "43",
      "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
      "prev": "c22a943c1d87382bb846357e82855caf1277c8e21d3373e97e861da92347aaec",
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
        "mmr_root": "26163869a24320645cf0320a33b32da18f7d0444c07249981777186e689dbb61",
        "nonce": "197",
        "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
        "prev": "f35d3a0fb98783967fb925099e30b49bfa5416ff9adc68dde29a7a15bf5678b6",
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
          "0204425243360d17320eb86cfebce50610dffab041b1aa81a3250e09606e774540060000000000000000000000000000",
          "c1ad8c71f527b4f40a1c81f7013a08baae62dae921bdc976cd6274439633524520030000000000000000000000000000"
        ],
        "siblings": [
          "cfabba329fc9bdafcd91ca10cdb33737f3f2646fc8298d8426ba052d0108253cc8000000000000000000000000000000",
          "c7c553007e108c56a2a98c8e7b9de6a9937d7d80c7c342d4ace7e83c8205f95b90010000000000000000000000000000",
          "ce90c8ef6a8766fd979f2a6a6bb50e87181f99cec523a9601dd4fcbdf48b3e4f20030000000000000000000000000000",
          "... 5 entries in all ..."
        ]
      }
    },
    {
      "header": {
        "difficulty": "200",
        "filter_hash": "1b9059c21c22f3fcecf9d538c826871728352a9a084df8adc0174cb2536da7c5",
        "height": 20,
        "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
        "mmr_root": "7a2ed69be0b92ea25307cfd69bb3c83811860e09af1fdd5df2a6b29170ff3320",
        "nonce": "54",
        "payout_digest": "b2816bfe67926748fae4eb86985879d3e077a06487c01b047162cd52388205f2",
        "prev": "085374125ce5aa7ea9a4e1ac6403fc03b82084f82818b8bd6c3967313205562f",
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
          "0204425243360d17320eb86cfebce50610dffab041b1aa81a3250e09606e774540060000000000000000000000000000",
          "c1ad8c71f527b4f40a1c81f7013a08baae62dae921bdc976cd6274439633524520030000000000000000000000000000"
        ],
        "siblings": [
          "f1e8355d0607a619da1f3d5e58d0185d4ff5e8cc57872afb4d0b1263f5359705c8000000000000000000000000000000",
          "0455a75193e137e3a8bfd31865ef4b7754fc5c543511b285846b1fe57dbaeb1790010000000000000000000000000000",
          "feac6c42ecc34cf9c6806886441de16f734e6afdbbb90862d08091a88a04d40620030000000000000000000000000000",
          "... 5 entries in all ..."
        ]
      }
    }
  ],
  "tip": {
    "difficulty": "200",
    "filter_hash": "c6357502615bad58c1f33b290ee6b447f17513cb36ca1c18f34e8455478140a0",
    "height": 44,
    "miner": "8802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a4",
    "mmr_root": "55519688701b8a67f2be6dc8288c6aef364a3ee958f13af0e396b1152571d95d",
    "nonce": "69",
    "payout_digest": "ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3db",
    "prev": "a96ab9e3229297fbdd0ee1d08c53022644c2c320afa8ab217d3d22aa6cdc6ece",
    "share_root": "c92dffa28383f2b9dd424a4cff39eecd6e0a62d45378dbacb23ab09a3079d7b2",
    "timestamp": 1796345040,
    "tx_root": "ea59b5d4bcf3712cea320ee384c84f134e673a7baec40c61316224e2b737a879",
    "version": 1,
    "witness_root": "6a66807491242d3c44c5458f9cabe362c43ec9c1010420c270213025e7bccead"
  },
  "tip_hash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3"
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
      "commit_hash": null,
      "confirmations": 10,
      "data": null,
      "height": 35,
      "index": 0,
      "kind": "pay",
      "name": null,
      "op": null,
      "reward": true,
      "salt": null,
      "spendable_height": 37,
      "target": null,
      "txid": "0ffb8264d59f5e7df72f6dbd4010cffd658063141a48e143e9232d9e4ef0de37",
      "value": 302880084
    },
    {
      "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "commit_hash": null,
      "confirmations": 3,
      "data": null,
      "height": 42,
      "index": 1,
      "kind": "pay",
      "name": null,
      "op": null,
      "reward": false,
      "salt": null,
      "spendable_height": 42,
      "target": null,
      "txid": "2491c9ed062678ad77ff1734501380b2a57b5b92a99c9f94234f3823932ca0e0",
      "value": 168978901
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
      "block": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
      "confirmations": 1,
      "height": 44,
      "kind": "tx",
      "received": 116082010,
      "sent": 216182010,
      "time": 1796345040,
      "txid": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc"
    },
    {
      "block": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb",
      "confirmations": 3,
      "height": 42,
      "kind": "tx",
      "received": 169978901,
      "sent": 170028901,
      "time": 1796344920,
      "txid": "2491c9ed062678ad77ff1734501380b2a57b5b92a99c9f94234f3823932ca0e0"
    },
    {
      "block": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
      "confirmations": 4,
      "height": 41,
      "kind": "tx",
      "received": 24094731,
      "sent": 29144731,
      "time": 1796344860,
      "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"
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
  "height": 44,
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
  "grace_end": 124,
  "name": "alice",
  "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
  "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
  "registered": 44,
  "registrable": false,
  "state": "active",
  "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
  "updated_height": 44
}
```

### `GET /v1/name/bob`

Request: `GET /v1/name/bob`

Response: `200`

```json
{
  "expiry": null,
  "fee_to_register": 5000000000,
  "grace_end": null,
  "name": "bob",
  "outpoint": null,
  "owner": null,
  "registered": null,
  "registrable": true,
  "state": "available",
  "target": null,
  "updated_height": null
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
      "txid": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc"
    }
  ],
  "name": "alice",
  "next": null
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
      "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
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
  "expires": 1796432508,
  "kind": "ask",
  "name": "alice",
  "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
  "payload": "00ff",
  "price": 150000000
}
```

Response: `200`

```json
{
  "accepted": true,
  "id": "71778a89fe134386bb48bead56853076ba02eea07a5cc1b4c119a5f8af8ff008"
}
```

### `GET /v1/names/market`

Request: `GET /v1/names/market`

Response: `200`

```json
{
  "listings": [
    {
      "expires": 1796432508,
      "id": "71778a89fe134386bb48bead56853076ba02eea07a5cc1b4c119a5f8af8ff008",
      "kind": "ask",
      "name": "alice",
      "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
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
  "age_ms": 0,
  "difficulty": "200",
  "epoch": 0,
  "header": "010000002d00000000000000da8a28ee7720ea0340f3a5f33dcb582a26d1fd52... (600 hex characters in all)",
  "height": 45,
  "job_id": 515651985094252,
  "max_age_ms": 10000,
  "prev": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
  "seed": "89400e7ab3a3fd0de2a2de64a7b630d5b32cb1c099cd2ebc40dba06f8a149b08",
  "share_difficulty": "6",
  "txs": 3
}
```

### `POST /v1/mining/submit`

Request: `POST /v1/mining/submit`

```json
{
  "job_id": 515651985094252,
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
  "job_id": 515651985094252,
  "nonce": "10"
}
```

Response: `200`

```json
{
  "accepted": true,
  "hash": "cd219b55f5b400efbe84d599ff9efcbeb03d6bcb88cf6c6e930007135e5135cd",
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
      "hash": "cd219b55f5b400efbe84d599ff9efcbeb03d6bcb88cf6c6e930007135e5135cd",
      "height": 45,
      "miner": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "share_difficulty": "6",
  "share_window": 4,
  "window": 60
}
```

### `GET /v1/peers`

Request: `GET /v1/peers`

Response: `200`

```json
{
  "count": 1,
  "inbound": 1,
  "outbound": 0,
  "peers": [
    {
      "capabilities": [
        "full",
        "mining"
      ],
      "connected_for": 0,
      "direction": "inbound",
      "height": 0,
      "id": "b337f96e",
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
  "at": 1796428800,
  "countries": [],
  "every_secs": 60,
  "geography": "none",
  "geography_attribution": null,
  "network": "devnet",
  "nodes": [
    {
      "capabilities": [
        "full",
        "mining"
      ],
      "country": null,
      "id": "f725958177cf81a50429e329a033d685",
      "kind": "full",
      "last_seen": 1796428800,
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
  "block_time_window": 43,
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
  "seeds": {
    "answers": 0,
    "configured": 0,
    "resolutions": 0,
    "state": "none"
  },
  "status": "warning",
  "thresholds": {
    "block_time_max": 120.0,
    "block_time_min": 30.0,
    "block_time_min_intervals": 20,
    "block_time_window_blocks": 90,
    "concentration_min_blocks": 20,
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
  "listen_port": 63255,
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
  "uptime": 2,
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
    "bestblockhash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
    "difficulty": "200",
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
  "result": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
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
  "result": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
  "id": 1
}
```

### `getblock ["9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "01000000290000000000000098b9f250251da730d8bd435957d38b82069ab43e... (75112 hex characters in all)",
  "id": 1
}
```

### `getblock ["9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "b4e16842cbde40150e3d618d9ba529b3cf5ae9a6017cac83dd08b89f8c966733",
    "witnessroot": "263d75dcb41301669c36af85542e73d9f3ea3d16dab89d9b3d7955d36b31c431",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": "336",
    "difficulty": "200",
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
    "nextblockhash": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb",
    "size": 37556,
    "nTx": 1,
    "tx": [
      "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"
    ],
    "shares": 0,
    "payouts": []
  },
  "id": 1
}
```

### `getblock ["9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",2]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    2
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "b4e16842cbde40150e3d618d9ba529b3cf5ae9a6017cac83dd08b89f8c966733",
    "witnessroot": "263d75dcb41301669c36af85542e73d9f3ea3d16dab89d9b3d7955d36b31c431",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": "336",
    "difficulty": "200",
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
    "nextblockhash": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb",
    "size": 37556,
    "nTx": 1,
    "tx": [
      {
        "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
        "hash": "9db7e4f322c4792ddae08e187ce5ac273d55c3c9e7a02c3acf2b106656717e1d",
        "version": 1,
        "size": 37244,
        "vin": [
          {
            "txid": "f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007f3d2e8ce",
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
  "result": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
  "id": 1
}
```

### `getblock ["98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",1]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblock",
  "params": [
    "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
    1
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
    "confirmations": 5,
    "height": 40,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f3018",
    "witnessroot": "5369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a46",
    "time": 1796344800,
    "mediantime": 1796344500,
    "nonce": "94",
    "difficulty": "200",
    "chainwork": "0000000000000000000000000000000000000000000000000000000000002008",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "281700a6cd7d53fe728c6ce256f3db2b2c08ac21551fda90c4b005db93badbbb",
    "nextblockhash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    "size": 308,
    "nTx": 0,
    "tx": [],
    "shares": 0,
    "payouts": [
      {
        "txid": "79bb3841a730e8d071f422620085626d06641c9c459321a2288cd377ab193693",
        "vout": 0,
        "address": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
        "value": 3.45458635
      }
    ]
  },
  "id": 1
}
```

### `getblockheader ["9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockheader",
  "params": [
    "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "hash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    "confirmations": 4,
    "height": 41,
    "version": 1,
    "versionHex": "00000001",
    "merkleroot": "b4e16842cbde40150e3d618d9ba529b3cf5ae9a6017cac83dd08b89f8c966733",
    "witnessroot": "263d75dcb41301669c36af85542e73d9f3ea3d16dab89d9b3d7955d36b31c431",
    "time": 1796344860,
    "mediantime": 1796344560,
    "nonce": "336",
    "difficulty": "200",
    "chainwork": "00000000000000000000000000000000000000000000000000000000000020d0",
    "miner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "previousblockhash": "98b9f250251da730d8bd435957d38b82069ab43e9ccf612d72087eab93b68a00",
    "nextblockhash": "b4776b249521f6b48e0f43e40762f08bb3527da224c78ab28bef3f4cec4db3eb"
  },
  "id": 1
}
```

### `getblockheader ["9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",false]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getblockheader",
  "params": [
    "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    false
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "01000000290000000000000098b9f250251da730d8bd435957d38b82069ab43e... (600 hex characters in all)",
  "id": 1
}
```

### `getrawtransaction ["eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "01000100f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007... (74488 hex characters in all)",
  "id": 1
}
```

### `getrawtransaction ["eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",true]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
    true
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "txid": "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
    "hash": "9db7e4f322c4792ddae08e187ce5ac273d55c3c9e7a02c3acf2b106656717e1d",
    "version": 1,
    "size": 37244,
    "vin": [
      {
        "txid": "f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007f3d2e8ce",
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
    "hex": "01000100f6cf6a2b54afa87103dac2e7b42106e3c6757c96a30c0ee4f5695007... (74488 hex characters in all)",
    "fee": 0.00050000,
    "blockhash": "9ce9bf0e52a32c37022e717547dfd0dc6bde9891a1dd0bbdde6fd40f59457570",
    "confirmations": 4,
    "time": 1796344860,
    "blocktime": 1796344860
  },
  "id": 1
}
```

### `getrawtransaction ["5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc",1]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "getrawtransaction",
  "params": [
    "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc",
    1
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "txid": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc",
    "hash": "e01636db5af8a7e3b8a7f0f85d9e5d62ca8654619e1323795239ce6d3debb72e",
    "version": 1,
    "size": 74471,
    "vin": [
      {
        "txid": "2491c9ed062678ad77ff1734501380b2a57b5b92a99c9f94234f3823932ca0e0",
        "vout": 0,
        "branch": 0,
        "signers": 1
      },
      {
        "txid": "602926e08058bc4a4705b63889e6ffa93571f6dee008b36ef54963ed0416012a",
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
    "hex": "010002002491c9ed062678ad77ff1734501380b2a57b5b92a99c9f94234f3823... (148942 hex characters in all)",
    "fee": 1.00100000,
    "blockhash": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
    "confirmations": 1,
    "time": 1796345040,
    "blocktime": 1796345040
  },
  "id": 1
}
```

### `sendrawtransaction ["01000100af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a3100000000010000cb4f6207000000008802619f541c9483414865454ff30f67d9ee5ece73b80cf3b51fee4c34be31a425000101000101cc3026d27dec54e8268206520aa770d99163aa309f824e3c155faefb01fa1cf90000010001016b8ac3dc94358cd806b47424f9d4cabc80554234fdebf6f216be021c313df417fc24dc51ff93917b798345f7da26c240bf39033f2f2cfccc70871cefd2478ce37f19965ef0288729e1889a48cf38f416e45236dc8dde8c9c22295b3518dbd5465761f3b7774b410195460bb4013376a7731be1dae97b7b527f423e1d569027acb016c869dd23995ce27d14c1ddb75a94eec9174a39a7c66d6e054711f120f6e5a9b067d224969200c9b5ba63ce7dc20853f02e369bc5be140ad3e3e30435af11dfc322783e9683bd23d7ded92ffebe27ae60c04a8e1d69c4a0d39b4912c7f05cbe5cc07dc86a0df8386879ac6767b450733cddffec3101bedf4f264fb36933a678ad41f3781a4913705a63986b84c9029173e8316b799a8cc0250f80b3f83a4b00d2e320575763a9a69cb028834655f552b9d520d7c34b90fc4a2f75a85c3454472a943dd295e1a9f431f99653fd3e6da5ea45c44b886adf8138546aba8786293dd376aaf647b3aebf502e472cd3989a2a60e3382c82c91b17c5facbde1e4abd3a7785767bb01548c52266b540906d744a8904c54a807e88258d8f6d187ce5b5238b15e53e927295999973397048e37f55729a6c6bcd0333cabd635319c76cb60814b802e5decb53bc70dcd38d4e92d6109cb60914c902df3e8ec444e9b4f02cfec1b9ef9d09624be5e9bfd37ee1f7878ec4dae10f3c0fb1e902cb7cbbe19d8545686247eaa5b1306b56d3593e1545bf3a6088d62946d726ddae89e107667c54fb75966af11b300391ca64ef29b5088429e413492d54833e895d04269b5e207bc0590f7b186e1e5b8ceea926f007a959917e66406defe80fda1c892e20b6ce0fa6da58013d63d8396d38146b37b40c8ea595e4fc6da53ca486fa812b28b1cfbc9b67bd940a3defd6acd58ca46064386a0e3cf5088180ef9e6d1897a3d4f1665cb3269d06fd0e8bff1a98ecf3040194c8150dfcb09cf98ef47c37ec2d099f666f8a149d06910d20c5cb6e9b7a56541724063bf25e347d970ced53e918c3b5384e0b32054bfbd59eb90fe279ed5e8c887d3ee2d9e2e624c947b3745288d25ca5965a1d9bfc5a22d1b5105a56bfe61f6e2c8e46b4410a8c89e08f18b7cab1839f33b3f61bc3d13f1004bc719602e6418c13a978242c28ffd87302e8a3b984ebedc4b05b63a694a2e7fb8c200cf0f706751e887aba7b00368dd916d6eb1458f8c5af6d93746bef1476b7d83d75458951f547643a6724f19de87f905d7dc44504ee88bb0b1283a487dff62c0ee5a992e04271fe4037722ae9d98324eb21efbfc9da4dff60cb5051fa3c531756ac4049c13f70347268e693f76eeeb8953515d51e18e9d4444f3914fbbfb137bf1c62e747e5652d48cb34aecaee4828224b70d14fe4718b34dc463e2c7515542dbfd7fd5ffd801e019ff68756c1276324d9bcc51c4c04cf90df84f5e6c46bb2dc854950952d51aa29a54b19dd586542aceacb5cef611b5a54a1b0de1744328a551ef46707fb5752779afa96fa207d2ae0ce9eb64a27c2b867178bcfe77cd6326d1be81692e4691ddad17d900a1ea5a26456e6743ffe0661b8be2a0dd1e2641619caa3d19067faa6106c2362aab388941b458cef382e864f9219ebdfe8675d3cf6517c0f57b86bb1b8fcde103d645a9128bcad90b482d014337c553c22283d8ee560152c86ce7e621f7403f3cbb1151b207cb48f3543b5b6e37b920acb6c5f4a6e6905dc7b7cac3ae4bc3debb50892809a62f87bd26b6cea2bbc749895f50fd2840cf7e36f0afba207f2f558a0d0e2419a9344a4822ad25663aba395494aa037a81ab22e7fb94300266369b147a6435022c130e38d381baeb4c8b15c5ed9eaa2a1216c3cbfca360e2a371c3417a459076d2e1aefebad0f6c6f6d1c5112e49704f321bd59ea6a6dea5a1a4dff8c691d0e805df719685c495918fd649703be8d7a61f0c88857c0c85aa1f0b2490bf9e5352e0125bfb604d1098d23ae48075bad140291de3c64219d629238183506ef8cf699d04a16a7c38307f10e70e47d531070efc971fd20816487327548eb88025836256aea79253646a09eea72e253025df79264dee9aca12a03ee917425008c93cadf0ed7b9a789eeb14ae15f3c46be45a93e9b5fd4210aa927c36438022501067850bb9cac94a0182087452a9fc3fc46ed4a8001d7a91eb3eaca1db64a9f6318bd70468e1b78bf8584d61905c520d7945c25bbb3554a40cb6683f370914e16fa834541ee8464e9515180c094a00e0d552378f456af69150189cc82a2799441f9348d149250196a7930fcaacf6f06090fbd51289a1554783ef894a0b4aee4fc0c3703bb1c559add8601df79212a444e30eb675d1c140cac1680229acecea213416a3af416ceee287e2eac3d7c291c8f3b125589b019903e788b8f9d7362ed1980fb4f2c014ebc699c7c576b4c77ec797d00f3e6f0eeae21c29c338210057094a4ce485ba6b4959220b9585643f2e169f8ee7be0e1c304f42c69d10f0808785cbee135c72aea085851ea94fb48ab3344b7c3834c38b95d15fc5751d3aa5a91bacdc042b03c908f613f5ddc8415617eeeb06afbc90a4c326f5057d7ae28f7236b219c74caab5bd1d49d31249985fc42926df6bd1afc547721b6c9b42d776201e09101b5d7233098a3fc797d390d281b2623f5489500ad211bf34f9377c1f9ffef41f31b68dbc430ab3c493e3617564c162207e9939b12565ff9f299729c27327b0619a7abfb5f1f9f0f19b9419086664444d7f303c7d75b57e50469b92da86d765cfaa1ec16b414144fffbd25658ae8904b747b08fa76754ee9d35ac338d89de77d84e2fcd359e8eba0d6071f32787fb119042abc9a7e04ec90dc4d4ce2d5f41b51cb8989cb1133b179ad1d7f865067a966882b0ed41e9c97e8e0c5d339fa11bd344e5c054080b2d74b6030142fa12843ca6f6fca3ad61d859bbc4da8fc76d73d3782c26056b59cbd170a261258e6595a123b986742e0a7f42bfdec50ff5c02f5c2b3f4703f900f3438af40869df61c3849a5a1c95c1b94a2e3c279af009eaec27cca586c0858d5bae4bd2718ed0c0b5bf91739c0a9a02cd8f353e8b3a64d57e21e57507f39370dd556537f23a95ebe0f45f0c33daed01b0502846607e2f938eac2d6e472c36654a385698fdeee9bdbb8750a90542413d4109e72541310036303f7825e048caab58ce668736a64bafb8973073e813ab9c75711d738982035bbb98661df10a28c591461ab01be7c7bca6186fbc15535f290475dc10f39be24b04fc15c9b84dca4d1fdc12110b514aef83d45db09bf717bb3f3631a6ae0bc1b1f90a39e395a536b1bc13ee502ffa7a326973cc8c620848fbc8cfbff6439136e019490e388a760eebd18e9feec6156144938492dcbf97ba0daa7f50b851ea108135e1205a7bce3eb31fc9886ec85d5c94e90c2c1d21d7b8e6e57496e0d7f8fe7da93fd84ace799940061a5fc1d138d0a780136a241caae8da21b257317c192956c109e0579902c0a117bd66bfe9251ecdcf5ae98e1db2492c03b091984d83dd524cce31bc9111581c56b37d950f0bbde5d891a9eb3aeac606a6a981c3670ddeb74307330671eb48275f139a6eba96eb17d379a33a6d27d5bdc525247c97b26f6bb1ae606a05e9549c2bd7aa95f29ffbeae7b2035d42ab3774cae8b7b586e2bc66e5862ad243b783c808ca7874f8f629c6e39834d0988b7e59d4a575c44baa1ed39dcfbe77f564bc96857b54144fc4599122818882ae97c973e482c49afc811492bd6a6f6111a8fe6860fa91378ab7ae5c93967d70a29aec8d10dd8e16a654f242744b3e0179ecbdeea9965e9fdea3791db5f5e90d8459e8871803c3aec6d7648a8cd871e2499104bb0489332b6b7f8c4edcf1cda599c2e14948f17fb221959162b0dadfd47d2c6b121ed8932eb4d7f417a34b7f455fc673015958ddcebc6e69ed74ad43e9c5b114fff6c323e1605ba912848b7023244c21a1c5dfe55ee001b9ff6979deb5689c8b28d5fb643720e720f4186e81f087a768e74170e4849e593edcbe6cede55ee85ea194f1ef5a4da0bbfeb9653f242b0309fc3d9d8b4c8c16c2f4b8e693dc50c9f63227cb8c443a3b77cb00a04ef32b5465b6a808985367aea730f64e8e6faee1a70c1f2735ebe571efd1789d1d2b257d60945e71b14bf93ede4587451dfc9b36c38c53ec255b77a9005be47de30098ae236650e91356a11bfef6dd114d24fb761e5036831ddc0553f6ca0486ffd84b6fab88e89b38c56c1ee9601612b2060cd30a026c0f97ae59e4ba0ce9fe05758db08630c708cb0dbc53a86918ab34501ee085b64665c523bd0a0aae6193ff41bb05dc9f973dc7d95b5ac2f6fcd75624eb8135ff85141eb1f56fe2e8358130fc29328d57c1a91d31d629bbc1418d66827f88f6765575ab4b42c30c90774ff0850517ce1699bf9637b206f97714879e2c5095d0192389b68593e6c9ca1328391f8b8c60d600d443052e5709d371ea2b0083227ad2cd0e3d6d1bd2ef51d5827114b58f4252e6720c559667005ea88a1ff47ba8044ec2dec45131c7daa007cb71d7d5fa10778f74210c431e11bcf7a8a08f4143a871124ac68c9a6472b48270827cb1d5cf5acf1435b56e9ee267afa62794c9d019b129cce5548ca623d826f2007aa26c7399df26c386c45ab266ef76cc509d6f546bc01516e21c38f83857b333d81380897794b9bab1ced899ecbd5033d713e491ea0137b9a9399513cc257799ae8f345b9fc17f03fa43eabb73df12e109a03433218f59dce3bed2e5af003ae8ade104af84ecccfee76efba36b622c3af5f170cf52fbeba11c72bb6e9cf447fd8e64022c729b9bd179a22fb64ffb975baf904016350a7c9abeb6eec21b423bf89fb3cf422e9a20a67d737eba190dbdd95ce643a9665216c046154a4379e91592b2b09ce9b394bfee92a603d1eb738ddfb3c84140bc448d496200a4c71b7b0f38cf7c0fbc2e740a44552991b5e00555dc6c3fdcc86f2ef3996a290f069160f5fbb5ef185f49938b7119ead587297c06ceaa9cd853088c93b16ccd3cbccd3ea6d11cd7ca272b97bd734e5819ef0d223389fb8c8cf50253398bd35c42dec798a9af6d4116f3d75232d9afbb1db1cbf47094917c12c416ae9ffb39efab40d72a75745f11cbaed5c35ab57a331db6c85ad4792a38ecd566040f0a7941887368d7ea0465a5a01b705ad873db522b89ea81db5f8f101c6d5b66a31d3acdcae939dbf098a4c54b75b91e1c66e273abc143e09664db070a38b89ffd399a9bd0201377e4c644ddf2c5e9a33c9af3cacf9255b76797d9ba5d6f4587bc922707f81ad312daaac66eca5553bae545f13547cb7e5bf0717f7c74573a2e5287a5e1d8637b1e21e3df2ebbee0779a58a7738c2ab3154c68c1617095bae0cd18d71ea485a207ee7fceae3ac9df48b91823c3e14038208ee1e0e20c7c6a713b9551a01aa00cd75532f7f1ab2e21f98d38d2e51acb73f6ad64359fddcdb954a3cb3bca2f65c33568a4d682ce7e8defd33d7784191b9868c7559abcfbb8851b2a6f1e9a5fc9c826cc50fb10adbcb6b7bca4c2ba5bdafb7ab72114aac2db5bc6cee9bab41094209e148101d1fe335fa830480387a87bab818f04371d54f296e279d95e1a96bd196d0bd546ab97efce9fcabbc1b470ca2404ca0a4ec33e3541b40a4cc330833acef10453239e28bd0786b126f59c5770153eb692271e79aaf387f6160f8ac2633668a9720c90c4f1817bdd84c563764b7a1085040cab557bf5b672b61439e3737d4a082f82fb2150e1188dee1f30bf49c6edb58ec93a253fd75179fdd6ee7010fafd323dd4ed6cecbb5368f06ba169f04bcd09aed32b63dba1ee3b8b69c355ef21546aef72225709a72958aac2146f7d641afe7c0d28afa489ab8ea108bb6eba828a9d233e4b9b4f3f8d4f21d13fbee4a0161a3c0a39b02b3b8f45ed9b43ddc2b18b7539c8817138808e097e8a5a3885c14ad112b9188b16dee5fb53860bf6bf67503efcfa051b48e44d805bf9ca0ec54571f5768ca30ff4f3ff706d4d368403f6d92025f73e5c522caf6d8ea2342708a222af70dd90eb503c4cf51cc750a9174c22a49e6ad39ac2e16d02153fa5bfb43703b9216c3d6ffe20a700c826b8eddc42fae696fa2d47ae4edf5109a2ff215b84c1b97c21d1140b25c3cd33dcd5d1207f11efa64e69926a0f4cc5dd6f623c7712ba9ff8c07fa1c755670bd63d8cb407e01bfece75f68ecead0d40bf2b37684dc446d7599cd51397c967265e93cf82f19402a0f1a34a628a20d918279adf30d2b52990f6bc133fb997c32c54e25e89d6de34cb1fb537bc6e35f41344e21e0f292816cb7f3cb4b7226949746ce1a47d4640900644e331207682fdf34ab6e8203670d2140fa37f56fb657179a28bf1eca3063ae80578f6f34517f5f9923eb1fccd23225a279b3868e6cfd4af25e84ca4b98482b08f118da6d329279295d73e364ef252ffcd9966b4d5a4446708887e44ae15d4168356916325f2696d0a38dc85eac72c33915da45b961384f83a94f64833c7550908644efc119a78105a211e1b04d2d466e700378a9c0bb1b9184c8b9d4935c3727c53c3764378636389f7efbbf9fe48d325d29683837247923271b2edabb93fb59a64f0a7fd3eebf9d7bca096e586421bd7d03edc40aa226c6bf9d64522d1f3efab90e48bf7e3a4d4926edc8b44fc7d87c3bfc94aebd0fc91b1d70d6e3b6498f63509baadb1f7be04e53400862a35517d87285369bde0ebbff4175af8c635d9ca9a697d61331767154a73723f40c0b6394f3aa9e20db91eb0db1ac1f28dc919a35bcb5b29eaef71cac322e5a6a8a02862852ac42eab57148457ac0a2bf03311747ef55f388767f9f0d151685dbef9ea36a7a112512fda97238fcee3ae0cf24baa0e5caa60887d74711403e61a36b1308ea2fe7728ffbd1ee378e1af4a4c1d614257e4b2b3095d24c32218a5c5ab9599607325fd250bb8b013262081351db7a4bf3fe22091e8cf1a6a4328f31b5fd0e060f3a3a70b742b181f47826c5a8b5c9ca6d7e4d2b3a6bb956f115cfc4bb502c9c1e00dec53351335094ae237296eff9488580818a4daf0d336859b08b8df15b450eb1149890c08e2d496a09c59e94b899812cc91ab0875e69d52f25a0e4162b49ef2ee2afbf30e8921bc81858438ee2fe21ff6f29e067ab25dea65da185b8ef776e0fd97e8e3413832e3bfd1c22ffdb2ff56ffb327c13238ef3d452a0c2e52985d3a15cf60e331fc8a9c7bc942a4ffed5d6d0a571b1252ec5fe9f793132ab4a7030823fdf095293c21beab36574ecdd160eabc1dfecf05b32a192ae16f581238183297febec4458ff49bddedd8eedd12947f5907dc569970ad549e77258df679023875eaa96c7099ea4718e0f1f54119cbd24f505bd9d834e298ea2fcc2223f6d5ee712691c9c11f6ed8a57c09817a0dac7732b0cbfbfda4b2056f4a8c557dcca7ad56e19c5b30aca0f1ab70627371c7c4d18fb837f81d6a6c203c867b33f36ee1fb67d415d60cf08b5eee65cf5c8c4f47cf476028e9ca021ac1cee9cb4a0b84ed40af040a1668b4ff24cdf7b2ffc5762406fb72b5778c0471c15f1ff8d5353ef21480524b2a21ebfc0a02a571f65b84e1ac6a602b56411c1072bf876bfe17111dcbd22a0ef861befb8fd4b080ad13a7e5bedfca2fe37cdc1a5665d1d8bdae9b2f8e9da624b57569e8b80d499a447208432e7274b126228846a60ac3ef62473695e10edf7cecf17a5a7589aaa384e77ba41e4da69751a4c72895dea9cf91bfdcf57c4dac02cace09cb8df0a8135e65c222115de97e9c5735f8ec2c3e2cfa2496589c2a899142def8e748c9017bcd81bb487cd392643e0f42278c2dda4164b2bc87f3d28572b456d2bec4db67bb21ced6582796a0b514a7359ad70ce7e572141b7f756a65e6653da30ab8134e8a3cc5bc1356c8e3047276e0a846b9111051f1b39b5e0d862e037e929854c94f815ddf1f011df19f956b9581c74281a5d180ba68bfb051ddc2417cab0157405bda238d730c814f80963cbe7404921aeabf1ee7c9006b4c4424eee9cdefa2fc739a774dba48d5b13c143096d2d0321fce2f519c5f11929abf366941f8daf2cfb6c80246bd0434efc686d3ee0557ea11106a018c1611d9459484ad2113ac8ee73e2cf3f31750ec45072b9614ea85f7dd6bb5fe2d57f83a4f89064a007ebbfa4d2e97302204af5cb76eec8df9e2e26a9bee966a37a84cb1c186708dec63c6865ea2dfbecc1ede4666687f35a0b829f2b2aa391795c3e10a76e7325694c3079f0e8e901f191f8e45633b23190a041fedf6bc3f4cd41e7285678afac20f49ee012c30547484c2da7008a1ff86260040633e54ce0619f2150a19e8f7572123810fa07617fb31bda031d74d56c9c7830da62441596680610407efefefe8189b523cf0156eb368610aa0ca19f311b3c3d73c469034b445db25a954650967566d68baa785e25fc73334ff4b780ab10a05d0e725750cf3a3bff32e66cc9362479148002dfe58711468ae54f5300c8ba919d3e558615943a971598f37d73d1c1a2a625f13a3622d890f53917073d69c89b36a007ed9b84ba422e4e5f6281715e1c6b9d1a746ad67517d09f006931a01bfebf2f53ebdfcd46bfc104a848386625c3bd644117fb75fc9c0731ef75ad0fddad42ff23311781d42b8e8b0e4f6ccbc4fff9c4bf7cd709a37620c51db22f2a9552192b2c4a9ad87b6a8401a57b48737025aecddab00140ba744640afa8c1b90ae39f38421eae2c0ec94ed7b210030b5bc1fb71014f7effef783701716e7e29d50357fd601ca13f89e1baf19899295b66e7f80e28750946e596aa37794ea35c5a0b82477697bb817f771808c85a9b44e5a4f61353dedf33abde77dc3364d96adefbfccda17ed3db36f1232107c01588ce8e2409351c53508343df43907db06223f6f5a47744d00baff8a13c35a603e0f6afaf636863ddbcd483ce162331a850bd32e15f64e4480e6d368ec6552c7b4c11d1a7bf21bd263affd079f105db392d05c8c6d0b7a18175dbb16fcf2432a5200895dcbcfbbb83e2b90d4360791f61229350cd964b1baa08a4991dcf2e128f20b66c47aacb46fef45bb0b2834937d6f9866d1de81398d121da851f94d85ec1203390ee180f15a5b1d6e495bddf5c8120598e31b647f240908f2272fafeace1d6965e9f2a95e949750ad8f14156548fb603ec3d689bf4deaa50f99fddae835ab26dc311d412f1e419cb8dba326db447b3989663ebb2c0a4271e8ada0a21a2a00414312e8b0913a72acd39b5de6935504eab2d32686c68365391df7405e1bd1200d2b41d0ed3db31306bd86ff94ab766d46778171337d2309181fd5ba382b10397feafeb61a867fd1c4adbfb5984f056e416f3c8417c37c64f351b3b672de9621c51095bed648aaef110e979c749cc5f8b2d7991fbdda2a0229d8ed2bac6afe6369686f45fbdbaa8ca2496fc089c25efacd74755377686061d29e480e039eb54c42f36baf1222c3da894e575a26e70339aaeb004e73532ccb7e1c7c3c898f8c7a93195ca8763fb4b801da55370f5354d0d157ce62eb0a3d709f7a8da4a749764ee718cf814d3745962794397730da1f41b006daf99f6e75f6f038b20a6ddd3d83e474222d73e2708b64a722aad58418d90a764c66aa2855c0bfca6ff65b2ca89379cd6e16d4ac85b29840776a678d8c38461e8c69a21bc3a45f31cfbb3a25e23e155a74466a9c8c3bd5aa0eacd036fb767c0ef32a9e5e27bf70e3a0a41853a8ffd60e4d5c880fdc271a3c8c175f87833edc137e1095375d18ee75ba1aa0a177014193395b31648222ba0bd80a9906dd93e688432aa0fff3d012b640228785bc02599ff2febd7fae0a52ad99b142ef83a2904eb802e4fa601c195e8d0c32234555ad9cff6caa32285a600c1f2be7c8af7103e3850db226b88bee30c86632dc7ac13f1bf16e5fe48a47c702c0794828f4f482a6e88c9cd09dcd44189cfd49781dd939a7875a0c96cebdc4c0b48135ff73dbd1c247a32f727a3273f203045b9c7f758d425ec0c094ad10e67d65739179545896b25da3acc8d6b821994538efb30b2b3c07c61905babff713fa16c6b0ccc5cf9909c8a632d1bd57b4ec48f25a72ccbc46fd10b2eb076d878a9299fe41607074758eb7c5d72e4b7081a9adb7c2d9fb1755161937535d9ca5df1823ab0d495f6596a2bfc9fb6c90baf7000000000000000000000000000000000000000000000007101a1c24273034014c565d792701ef44a3df5d485bb7b6b1686034f191f1c0f1e31e91e434e47c69edd98a76424bfb8b38bc5f02b3c8743175150f4f445fd8d4215b20019c06c66da2394f84d836d67aaa5d10a99ea9bd57765b624a1c67061a820679f75f935998e78d2925d07f7cabfa48b94eb68cdd79463fa8cea571e8c3c2180acf8b7c9040f42d7065e7f8e1992beb2b886af5e32fb54b882e524006047b9abea954c52756a6e4de0b4a7d6595b6941eb8c3bd5270b56ef63a09a96cb5a531be5324b4ac85641a0b67c684234652164c06eae9c4832fad8bd14ffbbb676b90806837e4dbe01718d5bf5ff06c840b7d4468b6a60226ffcb219ad2fd90b66d04160522b5678a96df14609b16a1d13f924b13bcd98941b51ab926a3be9f7b4c4b625445f1da27df75b3cf3557ec1b64d044f3b198d49cf72ea8dcdc75b5f07748c95c4c8bc04fffa964744569449241c090b05e1b7713a5db60a1002d4f5ed79732bd20639cd32de51bad9bfe1a6859c51eaa90d0732093892ba0614c2fc919cddb2e276db59755aec499a6eb00b949232949d90d2d6f27dbf07e3e8d5b092cea8dea5da724df88301bb05558742f53f480a29e4b33a5ec10d0ed60e5f72694091fdf8f4ad297f2aa4d9392cdd26e9c0e7bd6ad8d0448402217dad921f6b36d12699429a63a23fb64a37137dde2aae73e7f3a4ffd29696cb3c252327e2c93e52ed2b0de4651424add7e071a01190e4196a56b36a564ed47eb47569b36d8a4da5b68ea745275a0b879b8fef6263cc7fc0c3e3b9d7f8c8b961e110428858d99fd9daf8c4695750564d1eadbdbb88e160661c156cd6ee9958c9b5efaff4a7e00bc187174ddd3a7346f02f69dd761a18b0623ff35ea15f584456ec753d36d1f36135bdd514f5ea5e739b922886779841b77883a108def39c37658402a651bcf27b8a11d1c4d4645532b0cb997f6adf574be0668ee497f5303e105cb133e2f5491352394c546a1f843d58f9bb0ea91d9c350f95a4ab7523f4415d37fdd7997b42fab47bb6dd30bb2fc19b48388af5e6f0d5b7088f7cdc25f27ca0e4e05d9963940fd0b07ad4e74ff08e0a49a905fe312848f8bba4cf3d4ac601aee0f83d73578f780b3719e19e389e41e9cf45f3bf566323498c2a0968be5c9ac0c2e201c98b6a30d54c95ea1ecaf2252b22ef0f63ab232b062814b26294d3154e0f0de1cffdddb3bd21a7e85c7bc1315c94fabe4fdeadcb126093a3d4b3158ca405516374c245730b7285be74063b99a50adf6c0415635551f93f694d698165d6b6908fc8cb41e34538053eee185ee4c77625d1f31866a745d0f297c36770ed3a7202ec844a32c515b27f7c092b1e67685a692664d58fae88611089a3f492505d50e8991f06008f8fd52ec231db0823c5cceb4c3dbcc4b6947c4625a736b8f2f629a75e9f69075679ec3bbf81f4970658559a28484ce6e0b32bfd786429d1db1610441eefca7c6b96c37b8f107252a9dde498382315ea448c683fad807cec97dbd79556caa22d21745064eaaf1760a9ada3d2a1f8aa61184852a4fc82df7a11f190c8f9cc721273d410e4c013fe89ff86e406cb08f83a690225f9da9293a10a4554de56751176a3d207b305bb35242656e1216f32e2ae48ccbcd94553581370fed5d61d06f77024110524a0aebbc7068a2ae1d2eb12ee729df1c0e9db9a9acb54caeb689cb40a349e5c7d1d62fc6372b0673a539fefb480995d85c2e984b463c271426ad993415e4b20ca1ca233c4cd0f7f5d2bd505e5d805bb26cc99f27b671a18be10deaf34aa100d74908166968c85a1ada0e889e7f54c48e97ee12fbe60e4cfa73cea06c13f9406896a29b1a50c360ce4b580fc57b8ac91bcc720cda3ceb2126aad6f399fed16bbcb501f3852fc08ccbcfacf44609dda47431d95d38e23b19e3eecee908619bdc3429479207d8f82eb30b802f608e1a3ce2a668b2723f014abd715b693286b26a220ede018040e05b723cc35c4b1522d30287b188e7d465f93f21883fb7cc5af8adf7fc9a1b5ec9d79e6c6d87e36db0a7c55b19a28d5bdeacb2469a71cfb4dcaf1307f37f5d5ec06046b60eaefcbaf3eb606a5da9f212dfbfb28a2d1c035c209ecaebc819c346c3db792ef649cf1e8695ec5a94dda83368ecd8b7659d651c4fbe4eb4fa541f681e22b7d447d3151e439570d098299cb1584c16f5a2afeabde3950aa385a4ddfd765e7e675f1f32b08d33cc7bfed481a39106e2ad14692a3dcec921e8063ab80b21203e6b9f66d27a7db2360adef874df6d6fa551b3b4ffa32eabdb7e8350e64ae49423b1a4b38d3c6ff4e2bddd5c2dd062da1f3f5fa364aecbdb2fe02e941afb1b3752bd80ccb17f62646089a50bf53f8ea3c1c310f162fc2128e0de2a9553c11989fafc0fcef0c488f95781031b8431c15826a9c99c7eae753e9f47eaaece0224c9d2f304d56de254b99bf23c215ec8eb0d484741eefe9090f55894fd080ff39afb91e3df5a79e2efff89ba1f3c56b2f3894a02bf62d2183a57f50cabbb5da32936c9cc19e504015cff8a14ea2cb825efd79caf3ded9aa8e1eb5918ca51a31f8012894366ad771c20c4e8984dbd474e4d96032b63c87dfd0ae122d19cbe5388c700eb5baf92d20061b4608951ce484e5d1e9f7f933126c588e06ed0b6420960769601903685e24fb1e3f7d9cd055e73a05c93a610f0d17e6457ddbd17b1ba6b201dde0d4543d414244d3c3f1b271a06ef9043dc6aaf713f7c34cd842308c4644c57cfb8b14a04e0f88d4884dea85d6dcb2fa8957fccecb86b46da06f0c6679e255bf39b103f920dfd630d9206ebb7a2e1f9a1525b21498d36bdca98d4cf78a48dfef84f8abef69d0557105ee003c4606d1bc1f74986d9d4f4ed68c832b35a6308153f6809bac550ab6b34a60e6939bc9e3a716ebd6ef45fe5c8bc969024ecd328220947c4249a6bee0c686945b86321cd3f95125c1e3b954b20430a6bb927b05b624e2752fd4edc58a536ffdde355d02588dff6cd530cf424d06cb8a824ae3eda9cc514069a74b322ec7d065f914f6b61eabee2df769496328b2332c8251d71d7bb10e2f88fc95f21fbaadd9bee9eecf979a0c64260c7741ad24f9e229755e8f0a5285a4c37f1356fb5c51a389558e58e1f3bbfa23455d35a281e8b2eb6f3110ca63d17f6da0e02ce5223dbc5cd4fde39b7fbb6a054da03df5ada9eb5959bde1480eb379a62922efafcdc2a440a31df57f6da153923e0152f53f6237d01a1cebe0ec7c84ab5bbfa5ba41d13263c56177d4dd58beb0820651ff506c310f9437f57a0831a2a042a72d44b3e020a835f0674f4aded0e6336194b6af07bdbaa28c1c295b5c09d679365d528672ec351b3ca7f93f39991172d55d3f1df808e3bacf223a0d7dcee34fd88a7672ad5336732da23f867da84b6a01a0d2bf91ea98ded9d86525ab245de286dedf7dc0d75b6edee2df550dd870c0ec06524375e7a76f509eda4ee105846ca0114497ddcc22b8e8cac4c3cfed57772e28a7c200a8a302a44a6608d0a6023812c4812cf62ad69bc0b628ee4a3ba1a8bc91da25105dd672e6dc975815b07d6e32037686d35385e64b27506da80e3b573fcbaecc00add6700f32d142a3541f173dbf30332ef2c6a83d86855c94f9d8788daad97ee9f40accac73b8551461511a2fe322f07331fed728f6bcde02954e1f0bf92c334eff2e7084ad4988b156f05b56c864ab3588f60c51e2c831743b701b6998e74c350463e7677ab27a695879eda6a96f36f2a11e8953d1154129db840ecc84355f6045f3e3c9bb40b5ecdc3b71fcea1ab2acb42d991e17a74a58c85864adac1dc927f5afac75fa3fbb3263b26935301266adc0e88821b4e74167b6367f4548f3361a0ced641118f635a21764b67331b5c3a9ca662a14469f3fefeceacea3ddcd52a056b7f1f42726609e346c930fc255931c8478450ab4437cae11816e5ac4a855461a600db0f380397ee224c2b23d5baa4dc4483014f02124be96dcb2b073af3acbc5305c9cfafa4abb67a14c183790d992286a99ddaf64c92464486af288086d6946760b18019e085c131d76cdd4558f6506f482c6b5cd751f61d89f8a21c4984ccce97230dbee1a8150e59ff81baf09434b97341ea938f046ff270f074e2733455f436a8c825ffebafba463e816e480a114221eb6092708dbd3d61500ce1aeb202d400501f998dd67fccea6cf659de2581b071421c106e1318ac05f890e31c9b7a23321b939a6134c843fdd5453bc5695d0d8ff73738aef27af8ba37e6c8a72320ade7b69d161c0a52a020442e059a5d475c6b3778b014d784e941c0e8445d4e26baf4431d955bb632d6cc30bde23c08cd2ed7143e6b4adc96b092e0ba91779e7e37ae975436ad5db658650c6f0cd8eae5ffd40a2f56e677cdd868b60166e1fd610a6936d1b62f93780befe4ea09eaa1622a366ee53fd0d8ddaf9acfdb48b568c44530ac32bc78a834f5899bbef999990b052f76e36c4e5fb76707e5dcfb7ab7d2bdcfe1dc950481e4a83092e392f4053b975f23d1b7088ae0f44a89ed76d6964c69afec4b576f5a6c730c02b828468bed30a74e1b4c8f057c100c77c2477bdaf7cfa6d528edd026ffe274a83541c1cf85548c3d33583365a5c3eaf361ec745242434475d7009188601245562b95f40a7cee8a9e86107865cb3810bda15a6d36721349b0940238bf23e86848b8d5340a3e54ccf3e2838847e711f1e9a4f5e588c314541be7cbfde8bda3bb39f664efa85e8d88a88429731134030de325f25a7901fcc7aa35a24e8cd45a2895ed82b98c37549fd60f9717191db0ad8d08fc182740660c1138306b025ee46bc077bcba18cf56566fffa0a497469231b16a99381e23f713d5fc44cdb514731e3ce8b0d51c0f083195040c55b0e71965686fc19fcab6ba4db186208ba8fd8af911ff7aaf9dcd2dfdde5742efaadf537eab8a6b1560a3df4fdf599368d3366c1efe765a0147e0df1e5a5551d38d27ea2f5b59728ded5b058458636625576142103e8b70ff9c67b45d7882b76989e052d101e500a746d5bca0483336a3a0b443bc87c1b10dcc52047433429758b45dd72db0bfbd46ce6c3bf8290ba1f7c4c7cf29e68fe7aa30318a0f2ebf482546eea2a6392f6d49e1940912f60639deb5546f64057d4d09c4c3248f88d4d4699734bef903ab307f5fd915e8add54a325b7444ce3ba65e7ed759e2798ba826f9825a1c678f0d237d0d32d477c241747e42d6d99d05f3c5ff0ce8c71900bd298d815dde2fc353e40ba00f563ccf35f6ec3d21edbe24aa03a349f3fa37c291859faa2292ace44929aac1d506bbabf95b3caaff1684c1522795bf90e8b7f4a9fcf9025c638ef641d518efd3255e2491f7fda5a572bb6e2e1be7d7132e4f91e9d756a1724f53056961195e9ac4dd2d612b5669ea0f5773ee4bdda410550315da5bd71afa4f57108e9fdcc9ce91ebeca3dfa2ef2136732db81f5a109f177024603b60cbbca458c283bbe44ac13f5a8e4017198faabb39c706e98cc885fcc0ecc71b9f8d7efa96273e827cc5ca58571bf5b194bfe975ba8a9a5b5607abb346f90c4c9aaa8af951cc7891af28825017afea04591e8c24e31586c53134a768084e15c271184d9f7c5e15aa729d0f6609f1c9754a3aa38d4db1d82bc3d93f68cbe29f636c58b90960161e6891ec7cf84390214a3b371759914a421d4922039b04e7154a152e43e3edf426d8ac05f11c4fef2cd7aa402b7339f826106d9f5bbf1eba11f4a715668d5f29b0866088d34a71bd3a5e8aeb422a57123d42601b2ae2abebd82883e11543f0e1448f05cbfd8e92cd770ed9d488e266a5b0267e7ae604091c699f067ef7866669eef80fa978aed2fe6fb87b46145f4e0fef84c84c62cf9cef616f261c5601907f3a406e836305b79c24dafe86e3ac0a7e79fcdbcf74ce7c8b099086a75542be3fefc820edb27141056dcb8c831aa8c632d8d969a8281162695b618c24b8297b9a283af5a28b6fa120e78df7c599420b1c88dea33a3ab1df961138821a044c227f3e57947e0e4cae958bbc6c6e7d2c51c28e335898c7fbedae009f7b864a51016361ed74228ad68b57c6b16ee13ff5386fd15a3d9e7c4d81c55f746cbab7178adf073817e69bcf1b947a587787ae2c7cdcba3b474008aac48055ee89c0b12c274d454963b7e945f87dac511f91125cd491e8463aa3bfecb5a48ac789df71857f008dfce5cf3075ee477291ee0aa8c1f6d4cc732d7f23fc6534b9c835b3da48fc558da993c24afe6e1ffbe9c9162c6670630a6d9ff93d6d1c574ce053e10e73d8c76606ab6f819831c211001ecd1d57840fe7ef928cc5a3119d1dda1c60f02a9551a97bbb7f739c6f8ced05315b969f0829087b4808ca2c9485841d7bfd3cb1ad68ffc944530a87da135738dbe5e56564f71fdf4418532db89595eac1a1af313331b8eb9adcca380c43ad09568ede837032e11f56e103a5698db8f3fa021afe664b76e009db849a9f75844c68d7429d60cb1753475ded9e1753106976f4fa0e26535d4f136ca171d038f70fe8e622a0cb16e0b98e1d7e5980f435a48e40f24782797b21cd729885462c19aa14ae4853561016105dfa6de70e7880fcf26655b62517fc5d856d74178e4a38872ae35a96c2059017faebcc4847b678f86e2705fbe09829c414fe38c4e25e07a3e41e16f9d392eb12da979e3a5b40c23481fcc6e606392b7b51aca29425973e7de792cbb163e5dd29382e2a21e04e01604b7339e57ab8ee783407c0081a8632d3ffa078373525a8db6e1732bc312fde6358c39c16df0732c82db4888f55818aa99ec6b5a703fc54ddfb234ff1160a36877fe1192ba5bc8c33521b2b4fca1fdee0ab26f682b7fd7b59bf01bc0c5bd648c246b3fd73707a33888da3b4cb1b4adcdad7b761dcb9be1680a77826aca7c062060510a1e17ac69ac365d06496fdca028b00954e6ebdd1d2ec21b6820f253cd0285a0300bb75353c9eefb997b148c2c687cbb4e1c4c8c90b5c0e2d5dc301861cc5ae38a4e29ec1e7ed477b5db182ec46c26707743bcc23d1a2d20575b6d43e412ba8f6e345933290baa2d5ba1dfd5c33bed892e1d59e15dcfdf04e8f2ca6c072e71b6242e30e8d76de6b51536dafb2563ebd44bbe9bb2637e46521a86b7a42dca8ee1c38ec04c490f959c86c89599b7909424d73d0dff3f15806d30e442afcdb4c4d30382eccf418ec40f0dc9c1ed207169610b7c1df0bd082b4724958a781a844f52bb0e88f6fad385574cc12c8d6ef7088103b202befe9c0f07dd2dd7f964015e83dc016a1a7cfc70e97cece88d109fa2714ce26668179b5e8bdb424eef2237b21e21561905c7f8bc264d438a494096ff157cc838720f235356d0ef39c6a3767b4ca814d83f5dbbb467be40fcb5c0cf4c9379712dca7262eb04a6f850da9f9db5b7c85a05dd2730a8f6d876cce1d9fde997e2eb37b67c26fdfcbc7bc08991309b966e66bcd2c4b937876748b62c564031018b2936d6cf10c98e43782adecc9dda0a1d342fcda17f215d657c1be26c049398734673d1d9a8dd075c022f393f65cb104f58521ae99863c600f1a003b9ad23196538617f3bc422a1ce63dba45e7964a771c84c4157dfedd09cc42f7d53f8c8cc6dac5c26012298949f80ea0bd209e081cebca1a44f99b3b65a7f1eae66a60d5d9d6c1077c448c9498f8b86db8f73b58ed5f1b21d767f51ac8d7409e8a25fd11c0507b0cb2ce7d89e7c669e49d44dca7b2de60db159d0af4736c0356562561f9bdbe0c8e937b9b1e93a855a268e8a1adfe0d6c13ba9f72955e6e0c31e551d4390d2dc92ea189d84394c1d4dca39c8204e97af69c2cb33b53a9359eb4e187c9a13659ad1f39a08106d13de1c4077d659fff1019a64c03f86fa51148df67a9a1ab3e5a6c5211ba221779a5df966ffd5446daf1df107e2617dd1f48ece0b9c0def5ff6fc83e783a6e78b8025f2631439e0f237a46e46306ea94f59e60286733f8d2617c2bddbb7e975178bc318ce974364dccd04d4d99d3154a07a112339054c76adf91a5c41c626beccce3408ead21eed277e632a0b86f3f9ccf67872a64c0a00f80e1a61a1bbd6d92a96c48e0ac9a931e09cda971154c7533e48edce9f0811e771ebbd01199035cddadcbff7199afd97e3c3427f686ea5dcddc814773151c0076e6cfd8897589a3f1b4fe68f0d74f0f5e25c3065a7f5ca92c5537e6adb89c0d8ffb2b3d70f9c2c995835ecb17f50efc98548cf65692a058fac5f2b06ca340a8f13d82b19cfe134f78eeaad08e29341553baebfddcce5c1b2aec189a4ae5fd27ee2a91ac6df56f376baaf6b4432032887419ad099c7afc1fae9c9c891f10e67258d8c6eabec2cef015199e9787f5a6ac8d8a6665621053f8bb53c720fc83a9ca794b88557273336906e9c57f67e53efcdce76979f03dbff1122b32189a6eb08a816fbfbf3980f2f6c47282ba9b6894eccc286dcbdccb4e2019e62904ddc45234d930626179378ba26ea4f755317626f63a90686cf0e45ad559f1b5c25f211f475783c41b38a2d7ecf372e6aef59a355b66341565315dd9e4029585398019fecfd6b119083f567d765f4726df959ab8e255fddfb70078eecb561d954aa4c77d12b361a57f8d294cbfe87d82a2bdf573367fef9c2ace27bb8317c606fab636fa07779870363651606e3edbb040f1576140c2a302dba85d530faf33a7c2660646d2d9de618c5a09bd645c90d031ae3f5a03ae1b355c8c773b26b38f10073d584ef30093b8744865d1248729a20a03aeb3274f274af7fc09f811f2bee799a9e2e1a52e0cf070cc9058c6df3a3f515f8c1cca5bc5c60e7fb5fb221a118c7128d4677e08a398a977c6f48ae5756dc5d949c85b826a717e85c78f7026a575aa9c06232f60d806261a3ecb4bc977e7590e4f3300db6c1d7728b9b74b88066984b45bf5b7893abb9e9f6d453d4557cf3b292c6dcebd2e40b9edb602cfbdefcd4c2ccc3b0a8f6b80269d1a92f544ac44fa0c18622ddc9ac361e7747027216aac1c254ab1617c380bbd6796faf00ed637e818d7b28262de124780ed2c96f163c66888c4f6e54ac8bd8301fee25728b3baa22341825e2757e245261c5336e72924ee4590f692bcb51ffa327a8a861389b15a89bea1b2ec906f8677ecc5c8a6cbeafb39a554181a02d360c67f31756a8be3df26352e274e8f05b08d6c0b1a0fa93f673afd1bd7c6b11b96168e0f38b8097fe27d9d8e9fcdb3ce32a68a221c01f4094092bc15971b5b12a7d427cf5cddb8bdd11699c0888df943eb47b0f6c4014429259499a0d74681029c64d2f1bfc2f212382ad400cd497148dd0b549033f062642664d1aee59b363452a37e5ad619a6de78b310fee695bbb60a00da0effb9e4c92640834c007a13acc0c44dd567783f374d718ca674824af05938fdc19f0054dc33d8630db234bc78c3d515f01ba71119481c42029620594a0829d397759cd4020712ddb5ae913f7e781ad11acb0d5d1a952befcce03b16055dee39528208563040fdb06fcf41d25e49d97b04d8b79eb77c1671efa12f18feda9f945c7d581120886e8de0f678977682c13ed593f22ef0d65699bad832972974c60759062252f51b5b31396a65f3bdac8a19eb7b4c5ad66ddbbfe2bf5a780a4d137c9b782f67cfdf6f2c290c0ea8fda52e80e63d0add227958d9d88b99ce618f33d71061c8488cbc2314475a4da7f42c6a5798ce97e8b2e622f3bd2f7339341eb8700662cada38906779ca39245ad8af588e9c0dace395e68016cff42f47560cf008ffe789bde3271ea380bff569a2a93931f3a891dcc0900baedf2abe9f0b12108e70bbf91f65c6215ceee431024e80d60aac2b88cc2bfdc15d72eb027d146836636bf286d19b437e22f0419a7706d03fb406a78f009ee4149a8f1d2035bca5b675c81a9f8d6aec7e84ea55d50acb4c087a05237999bef5f7a5592c017adc8ed23341530d9eb3a0e93d8ef2f95662aac30b3a01361e20e0afde5940f81833f55126e10fad5d459b502c0ec7463bc423b763bc106c6ad79ef31d749690aca7c4747c7380f875cc0ba63ffb12e52642d4d9523d3071c0cc708d7cb7ef73300a4ff4dfde7d03c014dd4ae21b5e2b5fd1647235efb1f5e132131e0b4312e0b02fb43f595f9a9a98a8181d419c32a20e826059b7deb226630891cc6140d6d39493458b5970fdd57861173f35734f4b587fe6dd6e13c2e8bda4bd548f0f2a66dacc2d0d4b4bbbf12413f7ab32a94bd51465da757d854169839bd905c801654a4cb46a639b07046c070a592c3b4fb10453e86df791446ba1a0b935c546085bf8532247d1f14345fa7064f9e350719e4fd9ffb9a80e703c56e5acfc5ca75943ff90ee0a2c3cc4d10768b8fb99cb95ea094fbdd94f14df11155fe76d9f00210a1173b6e1472d08159ae85a4931113d68b7ef9b0b23cae797efa64aadd0292864495a0cfb5a21d1baf6c6bf5a3415f6cbec66aceac56072d726b281c21f72fce96b7a7743cf896f174cb9bc90b6ab4462ace541bedb2feba9ddedf0933149d4e0f3bf681df7089d6f516d45a32d253ee41e4f6fe704872cfffcfd07d3eb5f0cf57c0ac4fa898e736c54c2fa773cbe60b7a101f3f2f6a32aa236a21f2f544a108ad42ad7b0bf0e9c218fb1e4e4017f763a89152104cf0b38e640d940e35fe2758d4fd369305e27ac6a67685cadbec4b5797de705c237d5bb3a3f5514cf9f661f3f74162748df5a47b9107881d9b63d093d5fea966a9afdcd1cb8fe511e02fbe7a67f90b754f0dbce780e215739fb724c4763900247756fb1a84d8cdb3cec243bc820867c34aae9a571c12c95ab13335f23fc43c5765fcf8fa9373c3d1dd1f6ddd61e00a1ff5aac60aed76b0aba1ee998250f241bf08416a8ac3ec0aeb80044cc92674feb08728bf535011ca3339cdf53003714bf876ba595bbcf3633754795371a26910ff4fac7f80f556263bf5100eeeb20b491f13baf0ae095e62ab98ec93184ee7eb01430480b581151931a683707003ff43cdd696a4da97a8a37a7e07016692d1aecd799d2a573a757f1097927bb4779018d9620d30a4e835d646061b54f90427944c7efba89d4aca3240e82c44b109553bd5d1aabc1b10bbff87ce86b5b24b86a3306f875de2fb898acdd78cc592efde303369e5ca5897a703b5c4273b197eac5736eebcdc395c80a21658da2775a21a14897fe49000baa2e0e769364c326d6d52eca3899765bba938a4d4fac5f4534ae1b317439b9e6f681fbbcc2951891b49b516ff5ec28ce5cf759ee5606383a7605d9553363723d38949c35c88dc8938055ff075aeb6025fa411c06d1c36959e2cc4a99ac923be01f1380afef3f4289f47bfd20171aed33295f4cbec80a55bdd71ea45b29960984a958759772b9f67c4feabbb19a888971d4b68ab1a2aa8556749ed94ea838e3ef50cb2368cb099a9ad317a25bc6d466de884c7f0b4e5d9b29e3f6ba353bd10dd9b65bdb2a01f728ab02e927af9318c9289947b6857b3d019cc408e6d885e8d66ecb09c577057cfcb9e68afb247ef533b8393e5e22bc899fd29fe251c607520eeb7625ae277fef3b7a074729b1b0bd3ca9f381338adf7eafe23f790c90395d7bf3b449c562fde9dcc0efbc5047923c36c0e047d3268ce21fb761cae671bfa437201194a40e810d845e5088a70dca178007eb04a9d8ee4588983ab6773c69c11c522e307ad31bb240da407b4ae5aa3a7203c5c86b3a7378780b0b9c72cb7e0c504efbc412a4ab79f83e5b61ea010d7bee7732e0cefe99c9a51267d5b4ce6a2113fe08c90560bd0aac08b7a6fa7456efe2da8d96ea2835384f8e4091294c61a7a7a15533d7d0b718b4327fb0bada07a5e91585fd7ec936c154c4ea6c98926a7ae07af9abf5a3ec57d2a828680ae4866418e2e4d68d84c41a4693ee144247358798dffd9de0fce0249d6a8dc54edc2d8d7fc344d37596e08b3799c1eff60953571b0d28c8bd2271b9d17a314dd5d2059208306938810b94afdeb62b4b2b481820cdbbf7f8551c390b48dbfcf613703c7745b3383feff39d66488e2159eddb284a67bb9878cc16c3fdb9cc69fe7661b76bde79d07ff3884069187c29f7c3ad5c0cca8344277c3292042e516278f01a269fe540717b478df212fb80e32e050dfff4bc56f5294d39edae05ae3f1714dfb15391345a255aba0907dbe760cbfabbf4bd96953d12feb898f22a986f2904c003aa0a765c42b0b2c94c397ab411dbb3508cdccc712fe5a15b43cda0189d389b9a0cc1f3d703e9f24a2d68dda55bc425299a08a55de56836c63334bbab0038e494483f58088a4fe88790de350674a172d061a0124334a8c81466ec6d8c61c647209ecdb171f27b7bd5d273e34dfb6a8599dbb126140037c5efcfe2368767deca4e97773da897ea6c853c31570dd57c9762c50f1ce4d7f6f4f8700bf49cfaf9e0d36b27090f55b6bad9610d66cd1dd97fd700d56c400952eb3e68d05b55d64c7e7c2fd4eef6502093f619e5257427c18f52f3538614e7fd5cd90e735d38bdb7959af5b34413b95c304e2383a5d42b26cda933ef7a2152108e5dbee6bdb7b815a3c023eb0047d4c528b3cabed6e4223a71722bda7b4050395cbbaf753bef90f2127bf87b2981e4750081eed77f807dc00f83b9afabec8d9661da863b216d5e032ba8b55447476b6954f906e467df40db5edae4bfc6b7458c63e8561fbd85149263b84fb3c7e1e511e10d6c2625652fc7d95d3a37a030be62d510ed3d4364996dc7db614e58972bc91b82f7f273ec40c6891ab9274b6bdbd738d5e51215789833e3c6289b4c25772eff10ecf1e8ca5dfa9a3881f562f2f490e95b22a4c8bc8c5645ae54654b554b8637065cf8dd8f55b3f37b944adda54ff67f97ed6c6dd344f74b5902ae1b9ed4d23ba50569d411af745066cb0a73cb79ab1332b1731df92420ac15de04fa6ea1d6453db604868e00bd174f3302e6a5b647a1545652c473c4a1d94b9e73af108782a9d124cce6468873b1d949d5b3a486b39c86e913ff879f8c5787285469cfeace8b5165c154dd4b0be58e5ffdfd0a2784918091b6fb672198ccc03a8716e7e90a066ddf961acf6cc2e4d13cafcd08e7a7026c249e08eb8e97c252f116943478f8b0988f1d9d4b92d03aabf3ec179bd329c0e1f15a28ba83f3381d602ed4911b924fbbc3f88dd92beec9cc802132d43d82ff5de05abf7be8b88b95b3a60a66b89df2b8576a3076a5fd3c597da57f7018e9a7ee60005416474ee0c1cf2851b1fa04fbe8dd05c8c4138cdec8765281cca1770c8da2209e3e2ce0364c9c3e07f2c07b1e0a521a56f599477fe04fed687098d461ed09db4d396df30302038422361d0625871d847fceb7a2b5a390b56c508a4b91a653149b585c3b4a317acaea274546c5e654701403f48ab759f5bff05d50b300b7435c16993f506e43b3159a8ec9aa7bf1f7c9f6f14beea20319d744cd1e5fe4c1b0aa7bd8120250f44241496ff4edbfc1fd59782f48607fe83067da561ee9ee3a62cd049791bcea2100186322ed4ab02df97f671fef06e42086e005f07c4f4322036e51b8104f63046213d162e57500aa77badd47281c0a62792ea6044d9c992813913afd0c48b7ae048485df612027a619d2e51b05155486c703d43293581742fb28383234a89dada69f510c13fe873421772b72746f0e65adbbcc25f65ffa3d73bb855a4aa41f62e8356eb2cb9b3ff2e47f51db7e05d8db453de21448e363f2b41e48d041f69dd04fc6794d9770f1aa4e3c246745f8bb5892e5fbfc5305bd74175651b065c77f2e9f25575b358850fd4862a1576b161fe944887718528ab80373b7236e8280e3b5e83a8d55004b3defb2ea2ec4e60c140727be4a4caf3dec7f90cd403ec29b0d5d632feb56a49c192684656f9b4daa56a5f85e1f658bb2f1a696e0750b81129d77d0220aa6949c0a8a25555f73ce2d8293a79677c4bc9b35cd32eac84746535da8d62314f0f53f641cb45b1634b67475946546bd29afff2a232bd0dccd63a670165c9392ff3676aabb51f9d9208cf35d19271e2b2596f5ac2a3f1ad587d1dd8ec2323bedb09856dcc78d3ea6d9a8dcf524b0dc66f901cc45da0385fc2f00431f3eae0c22e78412e44b76d5f522b44b3c9069b8392b706fc5ceaf21c2164af4abca8938a5036f231f6137ed7889a3ff150ddf6a0bfa27262ebcf04dcad6e759930c598e38f9afb877bd66364c77b5c2c422855bb23bf5d548e3210ee2280a3a17594fd63013d97f087ea1c287159cd4f4fc1bd6a809cc62d48e29fcdf3ae127a4ce09291ce571a231666c285a1dce4b2b060f6d8b4e4f11bc5cd53ac3e7923d47f13c88e4d49bb63ed194f87dafdfe2dc8d5ac0f6202ee755ee26bd610c597c5fce445e87832c519f5bedb9b211cf34f30f36bf8733a1004e6ad53961af34332bdb561234f13d34275d2d7be76bb7ea9be2e0f8648c1c53377aec4a586eed75493b42dd20354ef6a84e1bc67802e0f173db10de6f701cbc17d5e4406d7a587f32e250dea65fa2beb8ce86312a72e32fb847f11e92c5caa2c24b6507e75b6550e9f3847ddcfed6882e29e884b919a51d9163f0ff3bb343be47455aae022902a4799ddaa11114308c3d94bdf009b84b11fc37d220e63e77461a05de5804b20b90d84114d0c419a8b5f2f77ca18fe93aa54a4f1d09c970352308bc173e9d4f15e051dbcd312c8d9e342b6b321088c95bb220d467308e3cf71c429250cd2d45fa949803db6848ee974c13a5b039172f32022a1b178e66151aa7011c5afeafe7c2ef1d5f0cda1ed71e52b5ba1555cfd90f65a46b8e92fece57935bd683c5de0e9b0a303a801fcbfd6e3c7530ff08eaabedd3ecf979e11a5e1877565f328b54091714b4247c5f4b94e377177356d236c7a8c3a4196cda9ab027e2286678972a18ebf8a590ee2276152440628493ae4bddf6e1bf656e9d0db203e75503ad4532756a74a7198ce75a003f671b884b59639efc386b8f2135c4c6a7137ff85ba56b6aaa16660bd18961ccdea20717d485072917859a2889cb963c36afbb12145696e5c4b7720d3a59acbebd6a5297fef3d2e560401a339d5ea452459635c08d09b724abf3467e13b0c952174ae16588f9718341ac2bbd3715b4e4a3d5e62d063ceb6d60a9d50e1b71ca5b0226d06005cc9565b9d051d772cf04c5eba4365faff0b6f0a2fab1059da6a3c36c02f31dfc8aa19944d165833c0fa510bea980326cf636335ec70996769f2a099716e78aecfaea32e7a8e705da85c842a58ba524cecd88f741d45afee34afcaa783b7b368a7c0f584e094a2c8863d73697dda109acc6ea86e7e4d5319942cd30da9b2c56962f07143a9dc3685cff0de2bc0eb7cfe025ab7a16af82f56e615a5026f2527163e39e97ba71a9eb641d61a3a72f5a1b059504ec00568c85b92f99ffa4d9923d1f6c6d58bee33cfdee16295fec3a79a19e4215992c093b3ff9768f3b262764f6b23100fa0d7f565c54f29d2ba694e17f799beeda01f22615fa9d49be9a64f6b1481e7bfc07be3097cb64b7d679e79ed202a00345e2a86c350caec9e737bc69a9fca2842fa686d6b9a3130f832d250e6a58e3cce506da6f0c6adfb0ebcbb30d65ab197da86c6a5ffb677b2db2e2b91809a5b90b72f7394e5078eba7aafb872864c2bdc1aa3f684b78d725b78c537152f093f75850271aa3ed11bacc515206bc22269a090c8eabb6970609e24a23a1f465c086c59eb9d53517f95146fb08050cd071fedc6ed1c3d494d20370ffde3a011ce02e6c919fb16c54ad03305e5dae40ee4208a91d9a612fe947b8a8810482e55ad1ff3c330c7bfa8af332d80609eea233458a4acf227cff10031bc0a4ffc5986dae126c559d805dc465c7d9a996de87063759115d3471838beb3ac1df8c77dd23ec5c18e504f5bacf9e3bdfc2a8b4643fa2526dc62d08f383d2dba76fadd2676dbcabe1e5f4c21d3ad4d1f40b7dd9d5bea5ba64ca410b0f011fb70c59e81f97b3874582bd35924b83c7234b6b70cf67c1f8ea61f93c423b521a238feeab70878f85f8c1caee5f3e74bee2beccaa5ece86719110bd1f07a6c37745c924da85c9f516b83ad08ed48dad06a9785010fc892ef12e8e47ea8dd5321aa7ca656193d071a87684cbb27bc05decaf2dc63d3cdbdffd1299956f7d791b4bb1a19b9c2ebadfe8b296e825c69b471264760f9b8c8270cd21d96efd4297be749749b25d28e8a6a32c7f8c24656d7de3c61c3c73a0886c7fc698162651468b16eae60430f2ee09b931ca277e6edc4d2af8531dd8ebf2b1979f482b1a34796d468f8ffa3d7c08219110c3510c4e333164c9752030a3df687aed0f51b9c3672a6b9726617f87c46a02889de9c2c625522bf17aa95a20bac908f89c9ef514b0bfd0c72d22c592638e1b5a37a2326aa01312ca0422d9d7d5ba0eecdc1b05c5b208164e0655ac4f5606c831fcac29874c75f4b59ff5b5cb121fc8d330687d9c093f8cd027ad32695dc44b13a37b89574f6e50f65509791a22a98254c7832d7e6b40b6bfa6fb45eafe24acba67cef696f8b64f558e99206d1897e9249445f249469c1de90b0ef1e8cfbcc202188b4408db8fcd802e5553202e15c54755368d60dda776c9a9af8bfffd42bc04d78ae6afb1028bf5ed2ab4f70fa736cf3d566a707cf48e5634297c2ff2d717f80191f130dbeea4a9c6f0eb0881ed6c4c0370195a7d79c4857c1f3457ed68c1d5c623fbfb049f1d7862f3587ca27d160248d355951a2daa70baafe9cf8ee0f66d4d22cb2e93025333bbf6f04efc8465c047ad4b35757cf118e2cd73311c93345925dc5ac258ab01714eb7afd92b5644b0852e14571e38320b38ab1244fbc485e7b78b28a5fab04e2affcfec818afc612b3e2533436767128d29fa43ec53e86bfac17125183be71ff5de58fc8dc36d335807a0ff1f0d7e9168241680e72928bd3ac98de49caaf96ee27578c3bdbb35c2523a125e95506eeb750065328dd006359277ac4f0a4bcec05eda0b0130900bc3a0dd7b6c4b470f6e65ef6ff7b2bc8a7d434e1a4f6a6fa0eece420d155df16c790e15ff8f895ee7c46f2e6ea9b5c6db7517b56226b47364e54ef12b0853f327b61a03c26ac5b52a0da6da68edca00cff6dbf0acc4d7928d23bd0717ed595dbdccff81b6d2eeb41e8aaf3e441bbd13a4ca7cdc9e9f874de71e24e4ca476097be3b198e90d509ad50095ee67ff92b45fff8a36eafdc20a8aed633709ca911b10086c72d10f4ef214e2c14dfb9ddde8e9e99b61146d4b626f7ccc55cc42b84ed3e5695c33c6388543c76cefe84a9a2491863c675b9e34cee3986586494feec0bfc6d262b8d2828f1da336c50224d74a57877e2a81d6c9542438e84867055ab285b6d6af09abb16a6744b33c06906981fdf9e878818a55d905cf1d6e4671f4cc76323e4c11e69e1d67dab2555b0fae06ea745dbda98f4503eb0c5fd17f89cc9c899dcbc01be6ee6a94c80e2953c438ca9d0133994ca750d500415d8f39ff3f376a451a4829612eb7ab7ec76e417e408a73c6911608444b8b770250d05d66f12035a53c72795e2095f795ed5fd6365859eec073e1fa37b9a83f5ff8915397e459e3adef1118836a65406e094a1e20a437571584be53efd307d874c5151c292fc0458bfd6ac37f5f5ea60a42934316fa00e1a98e4d054deb2204c3551117e8fe0a76ad4de736065c6a534d6487a93a27f87682f9209ef8b828ffd38115ba1da6dce6b23fdae63f8dafc8f0a4205f61793a2ab9af658c51acb0db128b27684010b04c049d7881119673f6baabb18decc5b39c79c222308651c131ab99f9388ea868ed3c069dba462dda0c1cbc3e5f94909da527136c0a864c976810f18a391c54d1931cb441bcde4719b512769d557e1127be009f73506eae640bb8ab854143ec9917a2c875878800d941e175530ec4b7ba0eaf1a2fd7fa972566e3bfd4fab2cfdfd7865518fa7fcf227e0ac715453d0a07e0c6fc2fd145c900d64b6e8efc663640579845539a56329f53a7680926ff5cabc6e2f4ca815cd2ef06f6c173b03e2b99f0729914c0a21e96071627e6ce0d41877d867ae6b93fd9fa416048df64f728379711a1fd7cc8d3f2b07e4355adb3cc4b0db25aebd56467eb0c8a990f0cc39cae7e39e5bd2cf8499a1e1a3da85eedcbc91e57d9a7560d4416270e7ef2c7cd8e316cd53cf0dc1645bca5794ac695cf76b359e8dcee193df04f5eb1d2a07ef6ac09df31a478fed95f7162bdd03f89a705c2c4609a48884976e1c35e0e7d07db69ce821a92d264c4bdb683656902929ed954ac4e308323ab4240efeb910b07393500bbfcb24819afc1e0effe6ff127c239a704011e7f9a28b96ae85ac5142734b19e50f8b8c5bb273ac92422d2b974162a68b02f8156a3924f17fdd2891b02beb2a8c08fbd1f367a7bd42bda9ac5bc1e1fac720d8195eeb8191b5549fb82994b45849ba24f03ad5940a5dd1d8d6a46f82788b3076d561777c37fb7dc9c49faa1f0371547e920f745ffaa644d5cde7d56eb885f046cc013bb4edd9eb51bf15d59450bf120ba27e09fb0a636aa74897235bee3e27b457d38666f1b8b7bd59e3122fe39d399038262a602a07070a9e31e5d9b716babefad1fc82266ae97f783c4dc805fe7ce62f4b861d801f8f489b8d8a21fd7e0d101b49563982a1d3738abe63102c86d013fd6580aec6b2e2b5e3c72df64ece07cdf429abe9b6a3321abe794198064b0a9df328c90b1f3d89862fa681ecfe82ced67ef6b66ede828adcb7260c36fcd92378cdc03eff07fd1f516b978f0fc7d6cb81a9714e539b552ba1131f7090ab367c74c2bc51d76c7aed9a6048e3d6aea96e50a3da7decca05fdb0e1d1dca3c2f43aadd0fd868230955c5f21115bf330b6f2fece06bc55993c706cd53a621a3a31fc4942378abe762d0101849833fcdd82a2a3622c457383e749087896e33abdd8c354ae69eb0dd102038bd85b8a7e8991e992f6714b61815da14e62ff4a447aaaab5db674f9796f64122e8ad56b2168ea708759df64cc819bb662ba51cfb8d14bb9491f88376643aecd4897a9e2f178ab4d9c1c3850821912af59c33423b4d24b6c025faea71a45fad44c685dbea82a92c178505cf0dadf4511fb07f172f0b8df01eae6d085874624e504c738d384ded0547dd4fcde342899e8a49d44b338353e76c271d3c34cfe5b071eb5e5f387c35127d8734d401e7233ef32469b059fff289ce8a3dca27be188724799c601bf00ebd42a99ec46e43043e855d871ccca8ca4ea98e0b5ee96c036ec8ce93b4b1839ec12f9614ecf1f3dcf2fe3364e7b3b7fe7faaf5c00dec56a434a4507d789ec09643a6d809a95288b26cfaff86a05d2114adbb57b5735338f99791cfb746379ac1ac334fb1f329c9516fe05101bf8774c5c35d78fdfcb2364db26f18c1eceeff15ee1c6ae095b26e764ebdc6c161a2442f4909f01c86659e8e388b6f586f7effc40ef4a96de8febe131f7fb508f2b5f83e06900d5b5b5e2cb7ffd532bf3de48ecd37bd55df3b0f830c076b2d0c5d6c0d0462b7087a343a57e3d9c315295f4f28caf4d8b047eac33421d0dbc323713ac649a507ee4fdd0816eee534bce0728bd4d01adfc8064c9933acf8d32c594113a460d0a6e8b0e0be2acff48f74bccae3ff6a2bdfa2264fe2cd69fdebf42d6d28adab30719fbdc3540e4616a0e377dfa4a355d2d6c9f42575d825bda9f0214b6f601d1b3342a2e09bed26f539d12662bec5df42d5c46c125238849c08975f86c310c5fd21ec299698cd1f8e5d873d40deac1c21a3bae5ed8a599bc8ce9c7d126c0b5a3036c6b17d36c63f34ae5c4db863433942897db7a62602f5af0ed3e178df31ba44963784343e4a4aa85a42f4f0754b7030780e7b43af962d3d2921c5093456d2f1313ef1b4ace2e08f6cbe8895663fbe191233ad447a4ec8571be8849f2f5661f46497d5a8ab37896bc317f694b12fd6b2b52da48f257094ced5e3ae9aba89a726e66dd880f585e3561fe83101b6e2f4fde6b0d07a1300b62cbbd7090215f4b5edcacb78fbac8397467a4d6d941df649510efcefdd0bfbfbf5314262b163a7b7636409ef3d151682e0606b548d328bed13155b246fe5a98b752b1178ecbdff47376eacce9aadb31d864fb81eb826fbb88fc5dbe03883ec98cdcc9c878a3f82923b95bea9f2d4818cc626a174b0f4f996644debfa937ad78d5f83c5738f3a75dcda5ddedad471a7b184b4ed06bef247f09c9493f8d57865ac579ae914baf41970f55d987747235959c4e018df380f241de3f8071a23efa62e0c0e9236215bd13b52d32442a7de6190f1a3ce56ba28ea0c30fb01f61462991bc1e34db2a99493f398529dbc73d32521eb515f6519d5eabbdde49684987cf81aa4d13b261a8938f875388ae804324a7a891edd949e2d346ec7e84a6f6cbb1e8cdad0fcfd2bc3b3041df09c2120623636dbebc6993848ffc5501deda3a5aae1c0cf226f5d99dc7536e303848a1cc69688d56fb4793a114c0de65c14552f982f25dfed93a4499249cccdb0278251ccc427642b33997e68fa20699ade2d4dbf3834234ac1c1cd31bca87bd1699e1c5e3c6ec15825f30335cf17cb649c401ceccd8fe19c065caa5571c738b1ddfad952a08a06ddc1ae83eb59c495440d0fd1890195b10aad019ebae7682859a6caffc2bde531d8d6ae617002b7a4c733d12b6ed0099476f48d822e8209873983ee4bc39010d60fadbadb1b3878235e5c8d26932f948de00b8ff8bce4e8f9198c41f68864f6c43179e677ec69e7e68fa84072892f2c4c2644d6d2151f78a89238688862c8938861930da679cd9bf3b25247526014bdf1414e29920e8064967a47ce7afd36891086b2885dffddb258b00a862412a2a83307334ab0f6075a848d1f7187de68ee044ed44a642e55f24f8570f5166c7f38b55731c7d88b8dcbf4fafbfbd32ff8577ba280d3d8f7f96927072f00c8371321ca9d63fffda16dcee042af9b56c80450e33bc6a67c54519cbe724ae1980a98bbcc165b5191116224e5018902d0f0ca9384e7964f4fd0fcec1d4a073ae13e3862b6de1c9b43c476b340c3839684f243380f054db488c4d2908827d40eb17940562ae086062fb641512c2560bf03c9a8f5c8f0e9730e4178748f506a18fa8081b7952f33a27607a3c367994aafee61c2c88696e7c96d4f5dec47b82db3e8ecc975e6d612f61bbac2d910e223b25099580b2084184ec927bcb4c51bf655d9ad181f66c007f16d53803b83476746cc314c7012f1feee50241fc67696516059b3dc3fd38d25029c483cde5dafb5a98619137f74bec21cd392d30a44a461f363795e0239fde4996f926248c87964a9c5303475dd8313f37965ec24318e9b5044c830786bc43bc0d79390afa44562a8b4be727f3def4535685fae8cc229d641eaa8ad7b50bd6f320511433c120caf4f3cd164d99017a9f0ca8026256a09e560c5019a3dff47d33840555927e273be249a5c3c5b6b8e80523aae0f6d81aea51cf06e5180ba8dbbd7bec05508b71c09a2dcda0b07bc894a3641df79eb7d4aa1f1b949c6ba41ed0cef1ae5eeb758c1c938a0e7eb894e3b226450a624c1d02917577c107260eb2d437d31e4cc7973763626a80f4a5edccdee7791d1cb9abfc73a2dfe3364f24d1edd8dab959385e34be9fa3b70e3c60c5204849e664d60d6f0b33140c83a224e4689a19f41a9b600a2c4a739d41777bd87502887cb154f51d46eeecfefc020898c8453cd1eb0ea4a15c1187b70e8edd26fa13a37ec9a7d1645ba9223e46a539acd78eae08a783ffe2df94be8eb751aac5362e1cc59bbb13b57801e83b166f4dc6f1b1cc2ffe126e090c6c919ba363bd970347866585ee6de68075b21d9c6425c5f29573910afb9a9786ba2e1097415af735fc52464484f4b1e159aafe04d980f556e69e194a2528e85fd96c66917c7651cb6b5aa9461fbd2a0e40d2483cdd2b33a67feb979267efd846e48c5f4d61eea1b90a555ea2b4c8c89edc8ec91d88c7b77c6b1af8d47b057910e2a7687688fec30cf82fd6a6aa03682d944624b30d9b27080aa000956894382fd1fa76864bff438e2a40d99f02efcb7a23c12c2c72e1a3a1e4271a808343002435c3816fffd88080eefab25d7ffdb0da81ea89efb5b3b1368b7f451263d60026e0c7152ce6035e6f0a5b9d3ced02d8e3741383297db8526d75e0ce9f2b8e2a088df636df0552c7ec51580d6e851c1a7c4950b2deea98cc185f92e9f95a4a802cd6c1c92a73fadee4c2bb1ce75b681184f5359e0aa027e3e1aebfb331e6831b6c740680b1975a697e5114168bd7bd01f04efdeb1ada5f0fbfbc003494c0ef3349aab637ebd1f6f8cf3ec106b19c79b79b7b32f450152480a10247d6670c05abc75743bcd183f9a2233cb6750dc73cd1ff3467ef96ece553440ed0112b0eb98664dca29d6a8f1731f77576bf0bc60a8c14a81a13d0c27cc317ba3ecc24c842f42263568ec2f80e86f0660666c0da6d5b9874db03312618b74a937149573851ddc3bca839e5710baaf525062517274632b09a2c4743670a4a2fa032d2dcb92c38be0f7a6f17808030af9d6dfba215fa6b1ce02c437f07bb12fee6472621836a20ee63d1a4d85c986afd27ef13a737e2027c6a0c0bd8bb16269d91b3bc9cb6be40c089504d6d00c301ff8bcf019f898408e612f01d8b086bf1672ff201d1398af0c3f9c571eb3501c7c66623e507625a03edc3d9c2095667684e685916c84c77442509c47885f711659e6a71a1cc378752ee32a47b9bd6e9de0a8e6e97ec0325d4147ab3c3613d98b9f6a2ca66201c0d5b98ccae195414781e8dc3833f300af8f40a9cd6d0f617a665605e8ea146a67b0e3bcccd2c0b7ca8210506e0a354beb4e8a96a634af175d8e77a2c025bdf2ea49bf5c752504ba81b97ee41f61983309d9f8c8d18a5a063fe58f875eac15827326cab5d8bc2128d3cdbdcf475ac67a80e559fc7372084f79098956056a1517d4444a1a7848d7c6657d7f1c0abc5c78a9131bba706410af543bda8956a8f03b09975323869f583cb0df3e5f617e2fc6500be33a9d088adb06f134b056805f4655f307d2901886890e8fbd0d78cfdd0af04ef479a358ce74c8945eb3f5042e66ac900fef992d7b65e5aa8d08aad3f69defe344d410583f02a8f523560b0daa84accfb6687ccf3f22739d5d0656666d3c8721dd734057f35702b98424419cd72eeeff38c05f57394ba954017523809594fe871c5b097c36228e54db48e0de51687b05b5062761268ff5a24d641432e7c7edef5e070034a07eacb593eff25d424234dfc6863b68bedbe34acf634f5ab888347c861fe57235d4e82b1c97d22797b172754621fe8ad9b2fc8306a7f82fddbae1884164db1d0a36b28d396bb94c1a429736475a350d5cc2b2d9eecf4a67a8f19b6a0789dfb7e9f834d91dff8d029c7a1e3f71c50b5bf78f461ba08fe2235d1a5a9d3691b6149d970ac1a3de31c5dd5ecc7c6091efa2bb5b2a15d7581349e81c56a77eec13308812e377ade0ed2821d8df099715f3fd2effcf5cca76debec3bc16b92bbed7330f3b743d868b4006079ea5e8bf5e6a4758a007cfed3fdfaf117dc42f41e00566503311921d93d34d901c29de3348e248e68cb2f3991c73be37de3d1292a6b09d4b2d0367b6e14ada5a350d24758b68e0900fa7f8ee47404141d4ea91c3e26a86b533bb18513b5089c30906360e6bb20d02e99b07868f5994c35db00dc9f7fefe247a673a02fa95de25f176e41ddb14e0f860933ea267e9435039e03195acb477299437a7047ba870ae1ff6adbe5318678fcaff6b58fbb1de8b49156167d6ed48afa7f5375191e32cc62095a6cc8f608783e25da385ae64d79cea7146ea561f45d1db33fa9f7619d7b2f477c104d356e3330bcb4b65cad622a9bc053c02053d8e3376f9f7f9377fba5e402d7ce4c130ede47da93844c21cb8c60805a1ff7c61d04b1b41de0196f7b960dd9038dd289468c4d4824a3c20ebcb98a352d45a1bf6ae5fdd6f40edb7824f376fa5c6c74ec6972ff24670612a0cd5d1b24c95ecbebede60f9e7a7805aa96b2412e1727b1645b7f7e87c38929683df22cbc30c90192bb9150a192d94c4b74fbc228bc11a195885f58809371c9cc38de952e28d69c48ab1ffa40bb7f8fa98527271a199f527b1641dbdf6ace9768ce98e8fbf6991073cc8576f008493fb7927bc0545fd83ec329e77ecaa87a9b907dfc2d902c8061159484909a66535d07776af176d791665218d21f051c01f49db8c4520bcde48d4762c66a9c9e7f0bd39edb45782f3695009159d8fb3d98c89bc9db45f6f0e525fcc4059d21ccd0c3d73eeddf6d0384f983173f6d26d6294f56d90defffee03770007a4923cad3c6de27e6fbcc56cf23a41505c4c847923a0d8e624288120165a9b01ef52ba4ca31b1cc4cd0a085f8b872e9cd91d8ba7140042b2278c325e5d9077f135b220c6ccc7d6103b57a719062bd7da59aa5d93e17a9b57d1d32f0640961c4acd9a5fb6f9d3b274f4066f06c574ca8ebe9da27bf9a6f9161c9c64eb6b4edb667d345ee72fb643f1b0ea4c794658f6bda609c128356a6b9d07dbee16063f51cd0eb975e61d53e18a745013e4ae5d983937fa3c18aebf8e49d49de4a2a55ab21ad749c84a425c64c46e3aac1517bc6717dd85037c5b142c7a1955a549c86ed58b377808feea8a076120278b632a7c16fb312b088fc878225d315c5da9b393ec9c6187141f29410d7e3d6a5350984a20f8f6c3cc15fc461b8babff201c8d1ab80af0eda56b611ed91079d0d8e6f770ac5aba7176da12fdbd0bd420aefd7f9161f2c2abc9df2d7cce4782cb51cc3dd997aece98ff284a4bbfa54012570afd76412a7150f5b78f5bd5ca52dc777333b560856b3a571fea76334289f1d95812e27d08aa59214a6058b85839066239e1037a0fb7eb168a6fd0f00e1353830d6b774ad2dadd24d4fd823e562299eca7880ef9ff125f6a6a28f9ad65285a860d3e9c315ad2f19e7923b56e5e6796df96d3257cf969496184996e086856ebec64452057ac77f7911cf3c69b924907c3829d772fa7664f5e9b1556e63403692ea04d2067cdcc5130f2a303cf339342a0541c8212c0da47c2991b25c747edbdba258f2146e70739f4d4107c0363b4133375a3848472a29bef427bcd8d8810159002b18ece865da67e99d7a4ae1917e45fc09f33dd60e53151b71b83d12d98a0a18cbe03260e6e930d8552bba24b201b6205bc11bfb4bee11c85cb6bd0e861d493b841d5db47aba74a641b79dd6c14ab03f8dab50dfa43973bbd92fe6d045e375b5fed62cf4ab59b824951a1c590ba17ae9c5e011bec0ccdb68f41c469ddd6f70a142c3b9e3cb1176c0e23dbc6aa8a2738f5a2fc84fa3136c4cc079f92dcae5083e5ceb5613f80c53260e95fd16f83b5332986e6e264cd424bff4963473ac8564a02a7872fd19a3d6d84d6930a6734c1a027c65c20f9777793e6ade9ffc23dabfd1bc76cfe95db2bd8a6205ee5407a010c1d90583ca0f9b6fb38767facbd25e257b6e3caa7cd4d333f818315b5bfc24de31a9ad905b094e8eb1b4fdbd5b79182d829cb232c4a7fe4ad476583cbe5aaea808d1e9578006728fdaf23d5f969778b19f953cddec136f5014f44c108abc92acc869b029d25ae78377f0eac3d87794e45c67cf0a9a82a218b95e67f260a8b9e01cbac39bf749a810d0f8abf1fe441e99418afac47435b8f05b45a64ec3dd00d331d1df32d208bc4e2351e43588bad20806498247f2a3a9be9696dd654b266a62c7fe6fc74d69b45e89b5ccb0cfaaf7cf2823a3673ccc75e08b25d751833749df82123aa0fbef0e7479ac2a775fb58062b1b94949aaf3551f39bd3d800e0c856d2c82e38eb9b9cda40a8f2921b26a0da6916252c910032b6adf58ec1e6e6861ff2cac91eb6703e283181f7a67b130aec4293f7e51c1cc78d01d61935becd4a4c406eeb111ffc6903b75f912e2adf79962ee01f012eacc4487ee59a693cbddacea10be4dbc88c94e8fb7b9164dda068b5d23a883e640ca2c7d8382bebcc360383556b8b7caa7b16d0a45f2c6a202f2607a7d0692d85c39151d3eecf98f9037ce55bf40949f1a422e1f4991a155e2d567bfbf81854ad303710f89d7263e6b981f14377097533362aa1cf55ab91950aaf9c61ec6ddb31a3078feb879917b2b06cd69f51c2a722e7bd85b92ad70b9acca7c88353d627d39e43c6fe225577cfe8d734fa582a7c3880cd20d1123a8462faf22f29541f5dbb23434b88614bbf715abf6d9d3076392367206c833c2995b0a28e895e4d5bd51e6d16746c6cab52bf93bca562a333d746b63fa5983cdac64670963aaec1a875612828dd0cbda4df7b4f815124ec4be41fe1b3d5620a07c0eecc01c7b7287ef2c735615ca5b25e04f64e518e13e8bce7b06bb4744062b4248bfa04ad80fe9ed182c6de2c0fce847ee9dfdf3a554a648523fa9b7837af09186ee32c0904234acd6feaa0bbe5203b54ebe6c1504c3ad6229c0798b738358a37d56f280589448e40f054d6fe6d1ad79f27aa758335364c3c3d20f0c6309b3a42e2a3fc085b8b50ce733aa50521259c32e7a6ce9efa9031c887ca726ae06db38c806035d574f04f065119d15a0122662b10a1ce2227e5d79e9651913bcd8f0f5a2d2f4406825f229705278da6e5eadbf89fa53448b86ac0c2285baa97ba6a306d920a74d8bc4a8c540484c337dafae0019e6c1a0163d48b51a913d57551a38665c204ce3eca1cc76177964bcc7d2adc1db2443cb18841f8ee1057e5b1620e3169e4f773bb37a052093bde1b3cc7200e7bce244ed32453b03cb47ca99e189f7da358e0eab371b59cd446b15ffb87fe930c620584c6ab90c50e90d1a385d544d8e3e2cb02aef0950f66c07eae62d52a01b97b0890d883f061ac10e915e11f0ba0efa95f7b5f8cde33358e39776e08126b27a3bba1835000bc7c0944f31ebae18fc637d1ac7b2c896e368e3c90a2cc94ecb8f26640ba66ce117e821254a4652b17ec84c6296a182a93ff8f5e460106163c6488144a6ddf841cdf8cb42713dd7b32ab9942eab5f8795a13d1e926ac01439ef9dc6426d8d6b7ad891fc9c9e1462750ba2e90a884cd2f848ba30e04ad60ac8b79cf59103d51e5c8cd6c8e15b39a20366e762efba14e0c24b3d0b0de76533709e3c2a3895fab3744c093e7a695cdfe0eb9c3ea181baa50c8d5cae9d732135e0dd640fda61ab53e4eee5cc33bee5457ef05f3c82ec0ba446cf199677c461eca964c5001b2d26544324372dc2717779404d9510d05f2f7e3350dbb2a3bbfcdd78f7aa72350484726da472b63dddd96d4dbd9b6480b8b5d73acc14216559e4ca15957047f0d8cbb8bef179d0e4c10c03bc3f4ae34c4b4afa9df3622e8ce5a5d816fcc07948497365e15ac619b9c3fd2abf78fa6341b2cd38e164f868780569ab88c6a1b1df7e6be60299609f4f16abeec5774e8151c015dd6f39a37577bcdab9ab6504a7b5c77cb1f2e1c2b54e68ef292ce13db4b2e97f404db5e28e282ac4dfbae4073fc99e26f2b503a9dd0e2db84fe13898525d1804568208f4bb2833c0695445f81637430aa0cc982bff3b0936b6b325d2d0d737a99d94bfa89bce526e02a9606c233da90b761aeb1d20a58026e0b7d732e67c5607d7bdee6531db0b6b3ee9622bf9567bdd3731530c71b0e1a1f5891bb6bd9f2c55800fc8bcbb2b943962ca51ffb09f4136fb9ea452d66d0ebb749390fbe68f515c774c60d11ab12b5753990cc88edbded3acab63eeea2e586cb19337cb49beb411caeb7622c1bd7039b7734906776e3a74604845ac0de6cb9a686dca38a5a9bca63caccad5123f2bd08f0cf89984910847322747dfff592c81ec7593615a608c447173c3bb20b988fa542b970682bc3f6c64c2f84849dbfeceaf123a24727403c530b281753a52ac3513ab3d2b426c024bc48b00ba809c6a15f50094599a951e640741b82b6138d3fc770842126a014507cd615f453bacd950091cd29b67184fa72f18bb83874bff7147b53e0e0a833963243a175bd3a779b1a47b923bc552287b66c5322a5c508c9614cc98cafd889b67d4607df79acc9c940c87e28b86eaa8fb7576f8e23f97385fdadddcc6b246a10122a67023366a71f7086a673794b789a96c0e4c79ad825133f9f12bdbf97eb1f851b94682d660405f02861e721838156e70ebbe39be1a59569be6d8088765c7a4b412255363e902aded5437fb0f2a0e517a8a0ef5f9ab97beb56891cbded901c006e07b6238aa6c53e89ca31b98c0ff9065f21fcb1e3ea15c5944e44d04e3251598c2d8b311aeb003b19096c6162a115c09c8c7e606030ffb4d3470a520e390ea67dbe4778f42ad0adc9f48f5cd628905d172fada92e2fd0db20c95161f2aed1380063143e430646d7e2b68e38249e664da0be5802abc92758faa3c4d3254ab3b31629aaab0f5721a5b6a9c0c27a68bad9a1d20439db7a698e7782a0ca63f21e840bb3b0653db0a5e372a8ce79e4bf187c8eab622fd6bb4f1d4549c9b0c941d95865bab94ac49c09b183852248e0e59a1f47d60769a6c3e18b69712f3cc7014ff1834de6e7df0daea89d570b4fdfa92d7010e1b07e5698ce7e08eaf97c79c893459bec8e4220df1ed392460e3867ebc3e5ca689c74d8f457d80948a639b3dabf1ee6beb485b98e9df54d3f6a1a3efbc099e6030cbc8ae368efed633951261bd44845fa37e57d023d0ceeed4ea55852eb614018d2329c55208d49ab6d024aa75e6d5478baff848432cd0351236c3174df01d81731b919e129c589d35f96acb14e199c0e66b5265bb6739c9e69f7333b5460f1b33761aafc667b72e53cda33c7d169fd1427166145abb519287d76591c75219b9bb729ca8d7afa5d657226f35141052ee9c5be6728e09ac6f995a29f0c7dbaf0560ea1588ee2219ba423bd8999a7b12f02f086cec1e9a0466f0127ba34bc047118bafdf6af6ddc3ebc0a91e588d93283740db11c9c7a04d706a67f64ef8fb2d0a759769647500367ac24f95eff7a14bf926b07be8f7bcf601850807e9ef312829b4428197d500639d89807d5495ee24bc6167d3dff6f8c730ad67b16984cfb47f00819d80aaf79fd9790b8f8b724d2cffc9866cf59eeb2adb3eb5baafe179f12d0d23b0f1a6752d05f1eef8e927cd396e5608f13c93789872d3180dcf9c9ccc1104c56594372bb98a0e7208b16e46f934a8b0f31c6ea291933353528078356483610db061b1777832c439cd925776971b3d8b86a29a7a6129b8c61792db6dff4866b896da1a426041b389507adc7310514ab93609f100a1367ba3615f14ca8a16e003b54e83176295bb2d9a4ddeb4098652086d0152cfd9c3d2311fdff558794a9a33917e02bdf00ae36996340c641eae3f6ca68159c92a66d485ecbf53c998a44ad225bc21668277f16a504e26f1b749bb7e85e0e8a0a7b5ed37de69007fd128ab673e2e217f577beee19f72e8151606315b71593bc7368a39df551a55d2fe2e445327e2ef0589b2eb7f54dac0327a9a350aac45545cca6878c2de0998f078065828b133444bad8cee9b3c4a47c96a9fd2713155055d81d8fe772fa2aea17ba1f3e720de9233bb48e8015b2279b0807cb14b360b018293818245d3de554b81bf471e8faa35c8f6628be4428a5163650a453295507ac4b1d94f18e41a539cf97962b8ba2f58412bed2f7e07848a06496261ad2a445bb1e229487918566d855521320541165299019c0f79117ac338766dd1578267a0c09957d418c10a61e995e9acbacfd17693de3250a57766316051b3f4da527bafd09af80874980089d5278bda6bea53d36cd43f9801cab070ff59dfb37dab3193f19c0423d96483b774f285cc9c8f10351cbf0f499b5c0ce429f7dd7808598cb0296a617751ce8cd8a2a667161149ec6c738dc18a954f168cb1feaf56f648a7b571c830454d2e12e8414787ffd503e6d384078789ce76f050a9707d014f70518ea5303801f8211818334d72fb17fc8c617f6b3d79df26fea066c6fead0ac7cadbd8476deb569d688ad4e7462f0f49e5d9066f5c794509a192518531bbd5be0eca4a43bed8b76a241359db1c43653a0e6744997dc3ebd42961ac9e430a0762b63c37f4af6e04a86732fa3111e9c61ad1bc399adb436ac325d721682d1532c7786a42bbb1e66354595f0d70861e281769602a589dbee01104252d92a1e160f62bc63e92469067506d156d0a498f02cc7d89bbdab418515f53f85ecfbb1e1a55cf48c52e98dca143ebcab60df9834e1e0c0dae15a9b87b980e62c2ce5aef81e6e0540cf71def597d1deb54743bf0ffe8143007c4abd69307941881f3376d25da585d2d83fcb2ef40fe7942506d69f34637864ed4c16fd5529fda353a53e0c3ddd7c93dd4652f906ed66598203afeb58eaddc2368353e857ae73654c977b2573a88d669c4a7b051c2e5499b22d813cca6eec2b0ac3ff1b374dce6176cd61505289729f11ee983357cfbebefaf77c063e438034dfe27481b7f57f8849b4cf3e2f6ce74057255d54eed806d1f36f5fd130ac00be59f8f19f174ea108883cc402017a3cf09b1eb916512a3bcdd597e0c9ceb84cf9a157f89468c82cc7c102b16cb32c9b44e12ae64d2cc94095a07fbf70527ff5738ba8558239a94c27c1fe4d4ff3de9d1169a87b8503f58a3dcea8ba6cf21758d8a8208cdaaa7d577d2616905d7590f4356430ef5725b45f55d25e799e498187f46d0197931a637d02caee72d0df1af3348c772abaa2a36a02c82fca525cea82ee836004ddc09090dcbd93ba8ed901616ece92fd23847d480a970afe62a11d723fd73694bd1fdb3cf1572531d7a870f6361b6e4c48763b6cf5dd0023fa675b13c17eb1815590dc4595d5c67629062de5cbab82540559433f7bca0bfb19d0bba5fd9efaa7354867601d9e5695ee7ecb0fb79d134730a062ba7edec9c16f246f3961f575ab7c7dc7a9a566c3fe5074c97ee551cbe15413e0cd6d4609877169c852b09508e53ce6abb462ec8462012b26f3c3d55b481dde755f8431a66cd556beea2155c4b493aa4994ce5d24f7ee57421d17bdebae2230868af0a65f39dc90ebd2d13569f44760bb05a847505af4253af91f824089560505ad548ff710bf19bb24e5be7ef593ee491807255acf2eca0ccc6c0a535523e6fdbc0d190fbb96802bb3acf951bc02d97f3b343d329015a0cb3258d75d116d1d3bd16c42559cc30866db605ee50430d9a85f714a1da7352fc5539e772b0d0902dfa3c906fd9042db1acf0d5486690866893552ce6f49e972a46c0d0823ca6f152e7112bb62fb0527726698437a1a09d03432fd7dc9de8c32cf7239a6cb9eb910ee092f025f6e47906ac1864e9b0ca0446ffe6661ccce88b7fb6b80ab9654cf7bf39efc0bdbbf69482c2cb20fd924de599643d7bf06fdc478e779fe495cae357d88ac9c9c9fedb97b5d656bb24fd52ee30979b1b378cfe9e6ca646a6be7cdc423b104448758f14726aae076db00bf0decc536f9ed7d3397b3426bad38644bb836bd4e287e3699aff937a00105f80fa0fc3fbd7b1da6d8a4c692aa1687cb266d844d4842c9643b9cab1a029c45c03bebbb81fc5ae199046b17b313baa4136999683de3717450e329fd1bd9930dfdb2c91085074af2bf8e98b2ab7a33544c9a4759f3119945c2f85a3d2a686b123a59b32fb77c56cc9ae17d719e4fa86e3ccb2fb216072ea10eed8d2a28508d51a31f0fed95c7008a35aa4e001361099657abb2ad36f2861b4a10f437f4dad0bb2c4a00e292bf6bd2eb929c43625cd4f599da5fc99d674f978cf53caa8e39564386db4ebd4428139aadf8204bcafd1cd1ec0dbe438bef3b0ea0e41247e37858c9ee6e7142a0e35ae179675a0ea788910ad122e0e8fcd1309dc6a7a97fa1313789f0843494a83f488336eb80965030d265d773bbe7ac79a30c5937a68c4665e5f263b851a93aa758e62129b88999a00a1c54fd130596e048977c89f1c04d1522afa7ff846f63914ab48805fad6d344d6e33506827dcbe1ce9540ba3f13b0d04406191e9e6f28dc98a3ac4b8ce9bcceb9e2ec54239a32e9d265b2a7d8ed1d1ec5e6a3ebf1b7aebfb29d3eb973758b860d87e54fb62d003b9acaac1187db6049d081298e82cf005393e1b701fb3d8c30c8509a0e2db8baa3212ce0f75ed00c007de221a770c2906150b00cb98555996e1b7dd8fd7716f70f09a1116453321322a1dff258bb52e6eb9460cb3fb009574522aa921c625601efa3c7e5ceeb264de5db7175e8d63af1e211c79d58942c1bd33036548c6065ce13d488f825fe5fb476f2b93a48658420bd551aa87511266870f85d10ee093a852967b856c190994949c23587867fa8c75832ca3384f9f4d20705e5fca94ccf1c8b31fddcae2bcb311f4a13c578d11684c1bda0ac43a0fc12c99da54092d5eef554ff6a4515bf052ce4894fca59c142290326987bccb7cb847a36f4e7e6bafa3f6087624c6ea9bbc491b25d0da423d9d85f1052d66cb2c0173383ddc1ff5c53364004422349c12ec016ab0a80cb5c05ff17389edefb7dcfe4f415dae305b8f45616d6de2ea2fe43ade2f5ec1a13e7241530149cffd170e467c9209cd12c43fed23e09cb974c78a7d49e3b083c00487ef250f50264ed2f44c0da335d80f5af6dd9bd3af06a489cbe9fff33f089338e63493bb23fe6f8afb2b15d7febc100c20efc59eab6bdcfe1017b12c16a04c3789fb7292bbf3df1e8a85ccc8e2bbc508bb7f2f0ac2f238bc76bc7d005fe431f4f1d5a47ed41e814845358bc76742116a90640c1fea6fbced55369b677d1176961f996788ba006c35f5a105f4da909b9901b9da06022b3bf849ee3010cfdd2ebd006b9002c2a3646b2498d5db24d34a3db4ad8ba4bcc5d9fdf75b6d86c87eb5fa5206ddfdbcdd105e890f37109fca848785dbc28ae4d55bec701ec88af6d2672e58ed71609af84c6025afd7e449fc4e37e414b5a760e821cea76da76045d3e3504da1289cd0dd57e8552fd9a71ba240b5b2bb8db44363d3695bbce1ffa0513585b6c6833e65d6062d1a8b9f4d32e64f564b461e9d642f8f2d36b80fa7c6835085333c76930a58ec67160c08a2b72e7a010d94d433d1d212704b4071f1e30692500f350564855d4d9f340f51c2ea6eb7b9239fdf78f3ad08cf7dfbd8c4b282cc356a645e3c0e52e0a64d21d0ddf61c582dce699b9a75a39d8d44da90c73bc6b351cd3fdb188fc5767bafb31111e7cfeb68a4014b12eaf5752e5f35c901b63787e8c343349bfa0b50a214336a6f3a4748294e6e79b1e41de86655a00d1d8812cde102f9f701a82ff23674fd78b2373d5da764673a9bf76fc77f95692cd33e3b73c2e3c3c79bf94a51d414bd9710290a4a42b1ea3560266bcb9027b4d763ac2079d58475ed2f14d01ff837ce3ee0734120df829cc61d1cf7391349dc84c2a7babd361adf3cc2ac646cb037a5c81ece3f3f7258db33ff899b4864589cef273bcbb2184e468229322d9cf9358c20b23f27598b4471c6ecc2f40727809c4d5079cd3d7c6fc0e2fe7514e41fdcfef6081363fb444a221a1680481bac4f4d6c2f6be2931f0d41d9671e74bfb7735de31f68b0f3bec00484a52314d7eb393f420f3311c2a1b3db24b0e92085913537d1028babbd3d19db3ef986f20575da59c3cf8b79710653a6ac2cb15206ac2b708e1d087d2c1999fc75f87a967289f3e6324e1665473ee5305bc34eea122627bbdb808f682aa3fc484ed2680b3b569db70071db93b5ebadc7e569c2dd41e64f43389c1ee03b11c55c6d88b2cd9ddda759f86d561cbba79b91355e0d1d275c916fddbecd6d5333a8fee89140b9d95dc04322d78fd41336fd22d9d5ff3731325d43cdc6db7a53b764103b7a867eb9da50c8ba222eecc1c0b8ef50a557f10de55d4e2f20daf7b952bc7e36bfc1f2b0d29f3e6ac406b1cd1bf74f72a42e414cf29b27b5904144bc4421d9ec73e4e6b723815c5628b891e1bfa877d2010ce9e2ff8479e4f2e9347dc5b0a9b379f7408dcea7fe918956dd89fa4ddde9cf0b6cbc44fb484b1e4b9e9d855cd3ea8c380eebde393e071feece73f00fa2e8cfb15ebaa3e48dd87ee78afee39b4cf8a052d590e11977a58c7f27b8240fa42294520ed9c430b42d5cf47b12ef2611bcf665b90a482d93cb3fbb3d7e7732081712393c8eac132a67e590bffca9172e16cba7625c4b43e1434fd8b0ab09080dad5652bb1eae86df3e96c7375e0eefe2ba74c0f425afc537c828df9d5a3b7c8f48599d3b8f97ffd72ef0ace7f3e3217fd0677d35de9a2798a8397d4c4f659c88af748bd27ecc49d24c2ad6b72682ea6b69ac66c4d89220f840634bc1b3f61be63e465e1e80117699fbff12d710d2412afda610d70ac3fe07c0736cfb24f30f03d78aee41b5ec7e8897c0d55a9cb294fa9ba2eaabc2f6ef02f4b318ea7b12046c3275cab2efa97ba06232f5831de1f8f91cd63904fe474bf7c0944386f7d53d366533ee70713577e634f9d5824f93d908d9ad90af5dc9a3d588e64897e54d91e0400a3d4948af09cd40e3495ab3c1a2ee37cc4c85e4dcc5c03fdb9c793e2e1d9858edd00b59ead82b0334a38658c0c7f9478d4ba4e4ecaef2dc3fbd9664c20158093b4e73e66e877beaaa5a65e380cc3dc4ec6fe36740a0bf6111e681d721d1c62806826880eb2b6284d032582276ed263bfbb67ef68a9c07290ed4f80fa30d4fe4245aad1225e411fda9dd8461230a6fda1f29db872bfc24a954ed85e70dbd00139f90baa0c4962ce3a47d1f02d7fde6e8de8bcbc8f50de6d38f2ff4b15a336e5568574276edff1725dc1557b0b095ad13538a08233627269d01afa953875c0b9aff92af39607bede3dd328b59c674d245a00e6a71591079244923ff3701d114e0bfb68bc6ad50cad3d36da4f34df7bab2829bb695ae15e7229c8613f3bb3e84b1e58276057488ef1b1764de16b767e58e9ba5f18e89a0f85e6f09bfba441bf8bfd8294de76287fbd9d571783e08bc5331efbb8eb2d67816a8636fe0acf31f8106e1016decc7ff0a3390f06bba89cccc9adb3bb86a19fb2808efc879af16b7fa92b7d6076fda07f301a96b21d77e8cd12b4a22435ccfe72011e7ffc72c0bd4dbe0109372026478df77bdd4ce9c05ebd23f7ecad67f5232a47cba1402ef508af6ae877e49f8185be9b0355febe82964922b7427e90efdba04be017c54eaae49d5914c39cd4d3ffe7cb0b87eb3d1551f905f97c41954eb8564837a96f52f0dc93bdcdb1a4554ca43c19822857c185f6228d67b35620d317d0d9ef43e6a4946824c5e4b8cd6d05e7deb7d2e32ff24f10c57defd59f18418f34a75018cc3df547835fcd00eb27d98728db7727539eaf020c14507051bb09b7a4fe9e7cef94854ac7fc8a10db3ee1bb27b7746915fcbf5dc531eab0640af1862c0a23b6d32565a4244e95c33f857bb2ae509ae9f5adacd7038e79c32cce34c28269ba9446fa34b0168c4028897f81cc78a9d4adefb27a3b0f65dbabe5aeb7b03627e15d81e406388b7ddf554f31052d589400c37f5ab41b8abd4304848d55871ae5551f3ff5b3408b891b596379b929aa6d1943039c0d8fd5d5e46190f4fa4d195f0ea19df805ffd4160dadc5b4a4123c7d05839bcef408d6cd7236900129e62237812043566bc0d2779df900fbb9dfbae970752be58735131ff4e1b4d4dcf1d3d00a8b2beaec12ae2a297791b6e467685bfae09d0329fae5aadaf39257d40d20617cb73ffda49e7a70a7c38dd3c52a2a40a648f468da7a468f758d0b3cb23d56c1847dd46fc89b549245db2a22ba3abea30d772b8edb2027c8c7c8b043039d81d5503da674b938d9fef1514d697cbf67f8ff4e11f96740f2da907720391dd9af955820ac05e441bdda6e54150f350b6fa2583a786a06dbf407b271ed93c9759ec50f3ff71cf7242cc69570b370bb0705a0817ce25d195ce7c00c64588c53f76f889dbd13c7858a489e8342db6c893bd30e37b5f7fbcc6516bd8ea9e4b60360b4fcca6df9577271ffa4db222eb39f5bfec37950f5940c25b7282cf5de36f379ac942aa2525ca2fafffdc7a078e0546927de57429004e9086a97e1d524137481775e94952da354643cca54e20c7720c7823e191d8bea66002a274275741ec1b776ec3ff6ca2e60765428a585ebeafe92aecd56e738a5afbb4818dbce2511d266fcd3cc28dfebcfdc8698590681c6452848cca3404a074a29b13a9f8360f0f98da1ad7620edc713d142d7f379308384570ca55714d3735e7356bd529638b75de95871f1cc2bce4af1b4aa8bad648fa5d73ec85fb52db1b9912d23c4f28915f94127783e8b1e6093aaf0b0f30db8c3a93c7157edb71db3ee4c98f0bfc113eb28f0c6e9e731b262a17932a7d1aef8672507c0512884f5cccac30cbdc367b36d5d7844f02ba854378961576c6cbf7f30c6fbcf01449829ac4020181b16d7c099204dac3afd0215e432ac99ec451ebd2ac54db05d7ef0a60585f7b81db3e0dd05cf50d0148f03a980fa14bdceb1a1c15c4841ac6d8dfde63b0e33278a7c52f87051c3c5c2784608f7b822c190f8f16b362d8c649d2a3cfbd8b87be4c96ca3e2abe3ed40c569e0ca4e4d04acde39530c25d09b9828f82a0f2de0f85db0a919bc3b4fa6de69d5f4d208d391ea8605ad2076bd0cf9564ac17c64a7878a703bed42bde26582eba5cef892f7f6deb05aaf4b39591df7d698e50b9620880e614822dc0b3e0035ab71b67ee6a1e3e8c63e51bc4bb89608b8c5af5ff9dcbfe29ab3ad6d2deafe8a221adbbbb2ecf613052156cc02a29ec4f7bdc98d65484e042d3d018fc1c68b8f1fb83779969fdcec2565b9cc16fbd171df0424bdbeac013dd39c3423c472fc2f965b9601f2bbf6569759c65c203522725a83b5004371eff7c93810507b177afbf717547ecc6b39c825c178cf333c895dd977d9c15ef8b484b35602a6b51c8977a98f173e07864a2a2edd624d6231f9c74780371dc2722e35be91618fe1cf9b40546daf508a70dc286365dd6915c434e6e8dd84cc39d463d3ebf2031f6a1c3f1eae53a640483cbafa11412e49d0a829bad1ef3392e7adc253ea502dbd7220b47b79f0ebdf23afe3ec52c3eef1aa35fd709646c154dc2bc44dbb34db0ea13f382c96a092f65d5d1c50aebbba8c481cd6970ba4d2c66ff0aa8bc94fb07d5df07acc0e2071b10b13df50d3cf641f4e5db598bf8ca396eac32be6c3061222de1e1aa2c28d6094a207d610982637f1dde47ecafc5ee91af47bb032269706f37745e691990c676d4ac345796304fff0efe2691f1ae09a92ee173f026b535d8fac63b71cdbdccd523b1d99ae131eda0ba944eed996a65a644427b880c938bcd461bed02f80693db59aa1dbfb309dabbc8613e1458404c7ec7c5857daf486500a3e743d0b522abc9eb8a285a3e221a9a4fc5d9ed2e2bf27a650a08326e94862f5312aa0f863a381771fbc4723fb780fdb0f4ae181c8d62c35686330bd9f74ec92d93339422cdc141ab14ea000b16ec367bc31294c64a921c1c5b7d5b7b0389b240f8c81d877e824c2f0f48043a818de71eb4c8a179dfae12d3a8c9992880d48efb140f5243b63fd728ce3ab0bbac1a804b9fd0b3cc1ba4ec152493dd705ba3c9052f240c90f9f7ae6da156d1b9db3afbc455c36b24153a13ba3bc9f4c49b7d0f72cc56ee121c450eb0c09dd9e93c42664cc18a84da9ca50f181724709cdd93f58819ea9f96544ddee499592bbefcc262fdc7e84249484ca9275523d11cdd06cf3f0c11404e05a3e20ab7044031b6b93b00bff0a7746934b8abcecfb4be199977667d0e59c4178f96c21c3355414db2672dfb810daf9525368aac5a8ffc4e5b1f7d6059fe47c24ba9b0bf9f896207570f5958886d010fc343d18207fe2e78cafda730b63a5d9787c634633632cf756c729a94c1e9c88a7bdc4ec29c00f547a40136d2f488a9daf2f512767749017792bbe27c9ef8c15eda74a2edea0612786aa8e9be2dc72d93e28a51d5e23522c14f5a62b1a017096fa0b0f6c11b12794532b5d816ade67f9693c32818ee6f431df9c265202d9ba9685971577350ccb835da93d8701ef11bc1abeecf91f4506b9d06612b86263dc992728832a0291a8d17e4e0ad0981917a5fbefa9a60500db8408c84cdc7b5677217637d266c5d2164d14b4d712e2ec13c7b11106212d1dd9e5924543dbf1022c8ede9d9ddfe9bacba6cae16d93d3e83085893a60e5023490fce7316dc19ba79ffdd8bb442a4460050a7f6e963a5c7b48e029b8b190bcbc045735b3033b24d2c509c43c5aad608095d8985f2a92c28b66f4cc5844e501fa9c5e73eae7542f49b63a3078891e2f525df7aea73a930fd7bf791d5e43fccb8ba2e98055e744d697f80f9c1861062ced504950cadb604b29f5b3b280e5d5068276e277e87d5a9eb662b0962d8ea03568fb2d8abe395bef72b38f1fde5b6d473229b7889861d00ebff481b990bb579ea615694b8880a9d772100871be749453b8883303a820c3e503607f42b52f4d1263442858b4a7df60633b43f2f6d4834a0d8d7af428f65c559be335d24556ae9ece45d7f0318105bcab6a3e0435f854925eca5c28f46ffd1e9f38b74ec9801aa881f6c5f9d977d8237ead6d9fcbabedcf65590cb565c288c4fd41a71b135b69b024a3edb62f7d1796a02b1ca88afc489252385ef98c36545f9633fcb0b25063659c2c97f649b7edc5108370e18f9917f6e8998d9404ec7ef91a00a3c4dba605248b2b36751b9b5340752d8c105b799d199e16a3dea15e917dc37a8144945c69ea5de577ca7f58f0971b8439b58e63f16127bc6c08734926bb5d8fe976fb92daff877240b3635573e24aa0fc67780de8d6713d6c24337a54e6d0b8dc2bfb1c1b8e8777aa5d21135bf199f5ca484b70d6041a8555d6413dbe7b4e13dda4bb2963362dc9d719e1ddf474a81c0f5468049edd86d95ca94dbd5f27acecf5d7f162b7bab8d61184d1730e2e8bdb048e1ad46ce43c73b5749f13fa164b81fd83673f5c299cff68466f97e272086e13743bab4383f7a10ce30c58c0cb082f24a3cf8ad00d47f331cc75a8d8855674152323341153b7fe68eae389d4593c8d56abd1ea5d3052a89a8bc35e174c2b64cc738a2df02c8e7e55b79d15d865751c43f364aabc6b7a6b222d9b34f2345173d8a36f53fc25a5955fb5562415a4b50a3c299f26e9a63f6cda2762e1e05482447ce157a2a7adedfbb09afe8512ba3c1a1cc4c93a1ce105ebf42f7ba36e1ee216b28c4ea9febf58c227731ec5c84e1ed6725f7e752f0e10b4c36844dbd7505d11234423bd497621f751bada446827c9efb7b9c70ac7f1615a0e1387b5f0db513f35c3fcb2ddeb08c95941390320794ab3c80166c5dc301eb23bde2191e5883e14219d7d889cdbfb8e9d41f696df099b802e04079329a8a0259306c3a309a97c11d5adca1c33a246263b074b8f83fbdf967a3de01386ab1820b93088efe403f570e270219d0a26b87d78eaa1a6b41f390278b3b2df7947b59cea4faabb625f8391994e228c68f7d5dc5bef30d436993259491a7d0d651f0265279c1fc780073288661dfde8aacac4f8e1bf255f41a678395a1aeaf17a73d7b6a8e528b4208a7c75bcaf1f5f1f09151e4b2910ca0ed99f9a99f718dba142029310210fee23be9f5d69f751ecb5b54e4a8d067dafabbc355aade46ab7afb8a749bb7e3ff41087a1819d14cd65b1636096b22baa2cb3493d6d612e3b54562f6447a28f30b9e9240459d4d41696377e2d319757d2c53f343768cc3abc43d3a2769af69563847336c7191e56d244c33b35071cb2b8b452e597bcdd1b44319d4d53b15219982d53b70005571b52f50424b3023c84319cc64f14c5ec24edefc830924c2bf0bfa5ecee8f418f528f3155a8f69a16923e5faa5f6cb08741d9339973f73d4d73bdeef51ffee67576b783d5c34d86af421fd17ff1be5df2d05e72005bfbabc18cab863317de679391d29d73bda3f621b70ef4b6b05c47668a96903b4e9f41568ee13367bf3b87c8b8156ebada27f83ff50b026ba96f8be166810eb94b0e3bb38ed1308dcbc8b1c71de30a193055f5174310695e95c7a7225389b1ca4ae800692d94beb39c090a56e29bab12a5856a4a75f1dfad3f8e77afa336360a9fac62061b9f2ec063fb0b30b3886cc5bed7332bcd062162902022b6c419d9850727261f8e7de37fedfe5888b7d33086a212f5060b7e16ceb97ca72e01893e9094aa12dfc0270f7732e0cb24ef9c38f0e03a689221ff286dfa9c1901c63ffa137787384ce911f3c2b22ee83c3475993d4f8db5b01c888441a0fd0bda0abe853a3b253753c4b450acb76203b2e2c71a11e8c126313fcd18867dcc50f28c945e2baafd770bf606532cea58e281844d42c714f7527f0961c4ff4dbe8bc85d8caa595e8b65395220ec2b5b6055b771d8abcd356ce0982534f08f9c9b4f264ec1e0c10cf51332fae4183055ed9872a66fc6b18768c8fd30cf3b5b57aa090008eeef82bf0dbbe0faa2a362507b08516ec3fdaf34b93468e5149fb8210537612e07b3b5d84c2e43762d0e438c1db1b8299c79f37b38b0fce4966ee7aaf40391f74425a76508d3eccdfaeec41a4c06670364806d7fa0cad0aa2e71a189cfc51e551299508273d64c71dad83f6646dc5cee1011a0b76a4780099a4e845a568783229eb8e3d410667dc393d388aa4e91b46d5e83057426b4faa02c52c8e1e43234059ba33f8065f3470a4612cc14584970dfd703487351a2554e8c054e610916039ab5c0bb4741948a1ea52814d3aabf18d50569db77d3295d46235ee5985763d8a3f79f5a89c9ddf6e74f5a59dac8ffdb6d7fc12a8355880ab5c395fc6f02e3061b2339f1f9c3c4e5b9df93dc08990121132b60178a73bfc8455013033ae9a98f2fb4c6b8f6d678f79dac1d887a2d0054e683213585614f13c8f84633dcb31e38bc1f835064425718e263eeaf3cc3a5bd6808426190452090e21a2990fad3b1080d76816bcd4a1d144c06b2f9e42a0af9276423e3b7a5a56b51fafca15a2fd14c689b2687dabb12580e4096a5142f7683eae82ab066b9b484bb6993fc89f61b6d1ed82f623cf212aedec919efd05dc08ed82741813808a1462f071e0c285c990c230072ea4d57376421651d2c9d967558af0dd669bbe0a74e056f45efe6a5f874204b79a0889351e56232dd27942a6e11f43d1308ca9e78949663fa81abbb4e73e6aa1b72268a1c12371a10487cb25d4903a5c972be826d0338180918cb3d3b1aa1f781ea419cc82bf496da0e1409c9a2de929e8fe131fd30de4b054e60dfe26be1fff9e3e08a3b0778d86823c90d474aa1566f92bf00ca57f114e2b5aa47fe19ccbcb87dfabb5e33d7971cf8f4336a87ac1d115f30357e248d3ecd8d85037c1d14aff66cebc46fc14196d6aa658ae35c34d7f00ab1b8afacaa2fa3adf43d63d0c2fbdab30a3f234bb32385b6acc6bade74fe41bbffa50bb7b80da6bac412c1c3c04d12f91e4e3b0074bae14f0bc8b5ff21d2fecf16fa1e6aaea164ccee413a845eefefe753351fb3de108287985769d3019bf8dd62f8d3ace147a89fb6a2183fd3671050cceb65aa9282e50511e98c2ba6fc328f17e8ae553c52dcc76e3dccaf26b4839dea3c54ef3bc558211ff445593af8cf558bd6f0cbb82db90506b042f063c168177a23c6139a17fa3851ec6dadcdc368e79dae0bd45a3552ba9d340d9d708cc9973cbc4717c0767aa0e305157fc0690ef7e34b83a058a0a0b745ebc8889c31d683ba98eea1fb2dd094cfb001fbf204c6024891fe0c0954eb1cbf5435d963ccaa1e98f839a33a4f0ebc696a5c2915f73fdccf474d2460f6e64148d119032a49ed96050f860c19e0042a60841bc67982fd93be15a636c521f23dd7cb9f377776ad7af3b54fa8e08e8b5a6d73a570d985a21130c9f33d72a21ed4d5201d06c0110885430a374453f3a6594316e4b947bf412d0fe38e25d1bd515d1128866812c9953d07eae021458a7d6d7f95"]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sendrawtransaction",
  "params": [
    "01000100af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b7... (74406 hex characters in all)"
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": "1d3d826c831bbf6f779132ebd6c4b79ca2879a5a80399060fcedc43ff361bdee",
  "id": 1
}
```

### `gettxout ["eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "gettxout",
  "params": [
    "eea2d691957b0e214408b6c4c91d7426edf430af372723e2ef46671f794ba6b9",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "bestblock": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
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

### `gettxout ["79bb3841a730e8d071f422620085626d06641c9c459321a2288cd377ab193693",0]`

Request: `POST /rpc`

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "gettxout",
  "params": [
    "79bb3841a730e8d071f422620085626d06641c9c459321a2288cd377ab193693",
    0
  ]
}
```

Response: `200`

```json
{
  "jsonrpc": "2.0",
  "result": {
    "bestblock": "da8a28ee7720ea0340f3a5f33dcb582a26d1fd5209e20ca8818a3bfc139adfd3",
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
    "01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e",
    "af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a31",
    "1d3d826c831bbf6f779132ebd6c4b79ca2879a5a80399060fcedc43ff361bdee",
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
    "01b0a60236f2814178e0168c5e0660ce108d77e7b16f4caa66bb909a4cbfe61e": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "90074f9b17e4a1a89c2869e1d19c393ddebe0bc0b06d13085e5d57beac0fbe4b",
      "bip125-replaceable": true
    },
    "af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a31": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "866ac056312270f0faa936bb389adb3b00b5e223ff87323630ac6bfe9b7b7b01",
      "bip125-replaceable": true
    },
    "1d3d826c831bbf6f779132ebd6c4b79ca2879a5a80399060fcedc43ff361bdee": {
      "vsize": 37203,
      "weight": 37203,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [
        "af1cd310c42056b2e89944b2dd0e3389bb3ae2b9afcdc623a978d2b71a346a31"
      ],
      "wtxid": "0db99a208560a0cb24b07646d236a6bdbd150561c3a31f03c02a077fa6ff8538",
      "bip125-replaceable": true
    },
    "678e07938bbfdd21d164a23ad8ce1345dc8511e763e33400a9a819bcd89a8cdc": {
      "vsize": 37244,
      "weight": 37244,
      "time": 1798934400,
      "fees": {
        "base": 0.00050000,
        "modified": 0.00050000
      },
      "depends": [],
      "wtxid": "cd7280d15fe38d2bdc5c5101675f51a747e5091a878db1140d9de60bc5bc4d15",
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
      "id": "b337f96e",
      "inbound": true,
      "subver": "qubiqoind/0.1.0",
      "services": "0000000000000021",
      "servicesnames": [
        "full",
        "mining"
      ],
      "conntime": 1796428800,
      "connected_for": 0,
      "pingtime_ms": null,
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
    "difficulty": "200",
    "networkhashps": 0.1,
    "pooledtx": 4,
    "chain": "devnet",
    "sharedifficulty": "6",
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
  "result": 2,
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
    "registrable": false,
    "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
    "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n",
    "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
    "registered": 44,
    "expiry": 104,
    "grace_end": 124,
    "updated_height": 44,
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
      "txid": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc"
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
      "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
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
      "outpoint": "5e965b967a19526891e6436d7b89ecfb710322a805512dc407ec9c78a7aab4dc:0",
      "owner": "dqbq1q3qpxr865rj2gxs2gv4z5luc0vlv7uhkwwwuqeua4rlhycd97xxjqt76dyj",
      "registered": 44,
      "state": "active",
      "target": "dqbq1qheys78hfz7geqyhdfmhpnchez9nqlc70lk3eqexu2y04nft3ap0qe7e72n"
    }
  ],
  "id": 1
}
```
