# Wallet daemon examples

This file is generated. Every request below was sent to a running `qubiqoin-walletd` on the development network (loopback, cookie authentication) by the test `daemon` of `apps/qubiqoin-walletd`, with a real `qubiqoind` and the real miner behind it, and every response is what the daemon returned. Nothing here was typed by hand. To regenerate:

```
cargo build --release -p qubiqoind -p qubiqoin-miner
$env:QUBIQOIN_WRITE_WALLETD_EXAMPLES = "1"
cargo test --release -p qubiqoin-walletd --test daemon
```

Requests are shown as the JSON-RPC body that was posted to `http://127.0.0.1:<rpcport>/` with HTTP Basic authentication. The wallet passphrase is replaced by a placeholder and the cookie is never shown. Responses are re-indented without changing a token: amounts are decimal QBQ with exactly eight fractional digits, as the daemon wrote them. Two things are shortened, and marked where it happens: strings longer than 96 characters (transactions, PSQTs) and arrays longer than three entries. Development network addresses start with `dqbq1`. The examples come from three separate development chains (one per group of methods), so heights and balances do not carry over from one section to another. The contract is `docs/spec/api.md` section 4; the guide is `docs/integration/walletd.md`.

## Before the first unlock

### `getwalletinfo`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getwalletinfo",
  "params": []
}
```

Response: `200`

```json
{
  "result": {
    "walletname": "hot.qbq",
    "walletversion": 1,
    "format": "qubiqoin-wallet",
    "network": "devnet",
    "txcount": 0,
    "keypoolsize": 0,
    "keypoolsize_hd_internal": 0,
    "unlocked_until": 0,
    "paytxfee": 0.00000000,
    "private_keys_enabled": true,
    "avoid_reuse": false,
    "scanning": false,
    "descriptors": false,
    "initialized": false,
    "lastprocessedblock": null,
    "mode": "local_full_node",
    "verified_height": 8,
    "nodes": [
      {
        "url": "http://127.0.0.1:42661",
        "state": "in_use",
        "reason": null
      }
    ],
    "nodes_agreeing": 1,
    "last_error": null
  },
  "error": null,
  "id": 1
}
```

### `getnewaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getnewaddress",
  "params": []
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -12,
    "message": "Error: Keypool ran out, please call walletpassphrase first (the daemon has no key list yet)"
  },
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
    0.1
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -13,
    "message": "Error: Please enter the wallet passphrase with walletpassphrase first."
  },
  "id": 1
}
```

## Unlocking

### `walletpassphrase`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "walletpassphrase",
  "params": [
    "<the wallet passphrase>",
    3600
  ]
}
```

Response: `200`

```json
{
  "result": null,
  "error": null,
  "id": 1
}
```

### `getwalletinfo`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getwalletinfo",
  "params": []
}
```

Response: `200`

```json
{
  "result": {
    "walletname": "hot.qbq",
    "walletversion": 1,
    "format": "qubiqoin-wallet",
    "network": "devnet",
    "txcount": 0,
    "keypoolsize": 6,
    "keypoolsize_hd_internal": 6,
    "unlocked_until": 1796394913,
    "paytxfee": 0.00000000,
    "private_keys_enabled": true,
    "avoid_reuse": false,
    "scanning": {
      "duration": 0,
      "scanned_height": 0,
      "target_height": 8
    },
    "descriptors": false,
    "initialized": true,
    "lastprocessedblock": null,
    "mode": "local_full_node",
    "verified_height": 8,
    "nodes": [
      {
        "url": "http://127.0.0.1:42661",
        "state": "in_use",
        "reason": null
      }
    ],
    "nodes_agreeing": 1,
    "last_error": null
  },
  "error": null,
  "id": 1
}
```

## Addresses

### `getnewaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getnewaddress",
  "params": [
    "user-1"
  ]
}
```

Response: `200`

```json
{
  "result": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
  "error": null,
  "id": 1
}
```

### `getaddressinfo`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getaddressinfo",
  "params": [
    "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "address": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
    "scriptPubKey": "55e44890945d267a90d71f9240808ae319fa6171025c1f5bc132de0aa31b85e4",
    "ismine": true,
    "iswatchonly": false,
    "solvable": true,
    "isscript": false,
    "ischange": false,
    "label": "user-1",
    "labels": [
      "user-1"
    ],
    "purpose": "receive",
    "hdkeypath": "m/0'/0'/0'"
  },
  "error": null,
  "id": 1
}
```

### `getaddressinfo`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getaddressinfo",
  "params": [
    "not-an-address"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -5,
    "message": "Invalid address"
  },
  "id": 1
}
```

## An empty wallet

### `getbalance`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getbalance",
  "params": []
}
```

Response: `200`

```json
{
  "result": 0.00000000,
  "error": null,
  "id": 1
}
```

## Deposits

### `listsinceblock`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listsinceblock",
  "params": []
}
```

Response: `200`

```json
{
  "result": {
    "transactions": [
      {
        "address": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
        "category": "receive",
        "amount": 1.00000000,
        "label": "user-1",
        "vout": 0,
        "confirmations": 2,
        "blockhash": "35ac84fddd4625c12b39a999330b278894d3db87624cb02cb0d1add71a5301d3",
        "blockheight": 9,
        "blocktime": 1796391317,
        "txid": "6b716f23fec837d0e3947f491b5ada08aa2ba23e045f1dc1dac12f508e467b64",
        "time": 1796391317,
        "timereceived": 1796391317
      },
      {
        "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
        "category": "receive",
        "amount": 1.00000001,
        "label": "user-2",
        "vout": 0,
        "confirmations": 1,
        "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
        "blockheight": 10,
        "blocktime": 1796391322,
        "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
        "time": 1796391322,
        "timereceived": 1796391322
      },
      {
        "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
        "category": "receive",
        "amount": 1.00000000,
        "label": "",
        "vout": 1,
        "confirmations": 1,
        "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
        "blockheight": 10,
        "blocktime": 1796391322,
        "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
        "time": 1796391322,
        "timereceived": 1796391322
      }
    ],
    "removed": [],
    "lastblock": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070"
  },
  "error": null,
  "id": 1
}
```

### `listsinceblock`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listsinceblock",
  "params": [
    "35ac84fddd4625c12b39a999330b278894d3db87624cb02cb0d1add71a5301d3",
    1
  ]
}
```

Response: `200`

```json
{
  "result": {
    "transactions": [
      {
        "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
        "category": "receive",
        "amount": 1.00000001,
        "label": "user-2",
        "vout": 0,
        "confirmations": 1,
        "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
        "blockheight": 10,
        "blocktime": 1796391322,
        "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
        "time": 1796391322,
        "timereceived": 1796391322
      },
      {
        "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
        "category": "receive",
        "amount": 1.00000000,
        "label": "",
        "vout": 1,
        "confirmations": 1,
        "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
        "blockheight": 10,
        "blocktime": 1796391322,
        "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
        "time": 1796391322,
        "timereceived": 1796391322
      }
    ],
    "removed": [],
    "lastblock": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070"
  },
  "error": null,
  "id": 1
}
```

### `listsinceblock`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listsinceblock",
  "params": [
    "1111111111111111111111111111111111111111111111111111111111111111"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -5,
    "message": "Block not found"
  },
  "id": 1
}
```

### `listtransactions`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listtransactions",
  "params": [
    "*",
    10,
    0
  ]
}
```

Response: `200`

```json
{
  "result": [
    {
      "address": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
      "category": "receive",
      "amount": 1.00000000,
      "label": "user-1",
      "vout": 0,
      "confirmations": 2,
      "blockhash": "35ac84fddd4625c12b39a999330b278894d3db87624cb02cb0d1add71a5301d3",
      "blockheight": 9,
      "blocktime": 1796391317,
      "txid": "6b716f23fec837d0e3947f491b5ada08aa2ba23e045f1dc1dac12f508e467b64",
      "time": 1796391317,
      "timereceived": 1796391317
    },
    {
      "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
      "category": "receive",
      "amount": 1.00000001,
      "label": "user-2",
      "vout": 0,
      "confirmations": 1,
      "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
      "blockheight": 10,
      "blocktime": 1796391322,
      "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
      "time": 1796391322,
      "timereceived": 1796391322
    },
    {
      "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
      "category": "receive",
      "amount": 1.00000000,
      "label": "",
      "vout": 1,
      "confirmations": 1,
      "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
      "blockheight": 10,
      "blocktime": 1796391322,
      "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
      "time": 1796391322,
      "timereceived": 1796391322
    }
  ],
  "error": null,
  "id": 1
}
```

### `gettransaction`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "gettransaction",
  "params": [
    "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 2.00000001,
    "confirmations": 1,
    "blockhash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
    "blockheight": 10,
    "blocktime": 1796391322,
    "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
    "time": 1796391322,
    "timereceived": 1796391322,
    "details": [
      {
        "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
        "category": "receive",
        "amount": 1.00000001,
        "label": "user-2",
        "vout": 0
      },
      {
        "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
        "category": "receive",
        "amount": 1.00000000,
        "label": "",
        "vout": 1
      }
    ],
    "size": 37285,
    "inputs": 1,
    "hex": "010001006b716f23fec837d0e3947f491b5ada08aa2ba23e045f1dc1dac12f50... (74570 characters)"
  },
  "error": null,
  "id": 1
}
```

### `gettransaction`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "gettransaction",
  "params": [
    "2222222222222222222222222222222222222222222222222222222222222222"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -5,
    "message": "Invalid or non-wallet transaction id"
  },
  "id": 1
}
```

## Balances

### `getbalance`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getbalance",
  "params": []
}
```

Response: `200`

```json
{
  "result": 3.00000001,
  "error": null,
  "id": 1
}
```

### `getbalances`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getbalances",
  "params": []
}
```

Response: `200`

```json
{
  "result": {
    "mine": {
      "trusted": 3.00000001,
      "untrusted_pending": 0.00000000,
      "immature": 0.00000000,
      "names": 0.00000000
    },
    "lastprocessedblock": {
      "hash": "dd2d942ea9de9bad05759924658191c579d9739f5617ce24d850b12e9d435070",
      "height": 10
    }
  },
  "error": null,
  "id": 1
}
```

### `listunspent`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listunspent",
  "params": []
}
```

Response: `200`

```json
{
  "result": [
    {
      "txid": "6b716f23fec837d0e3947f491b5ada08aa2ba23e045f1dc1dac12f508e467b64",
      "vout": 0,
      "address": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
      "label": "user-1",
      "scriptPubKey": "55e44890945d267a90d71f9240808ae319fa6171025c1f5bc132de0aa31b85e4",
      "amount": 1.00000000,
      "confirmations": 2,
      "spendable": true,
      "solvable": true,
      "safe": true
    },
    {
      "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
      "vout": 0,
      "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
      "label": "user-2",
      "scriptPubKey": "54ef8d7a06cfe1630e4d38db695444e30285c8839344b6397a334acf7b8b167c",
      "amount": 1.00000001,
      "confirmations": 1,
      "spendable": true,
      "solvable": true,
      "safe": true
    },
    {
      "txid": "dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc049f0058c",
      "vout": 1,
      "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
      "label": "",
      "scriptPubKey": "24bab66f566f2b8411f6df014473cd086741040639e80d6908103495132463d7",
      "amount": 1.00000000,
      "confirmations": 1,
      "spendable": true,
      "solvable": true,
      "safe": true
    }
  ],
  "error": null,
  "id": 1
}
```

## Fees

### `settxfee`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "settxfee",
  "params": [
    0.00002
  ]
}
```

Response: `200`

```json
{
  "result": true,
  "error": null,
  "id": 1
}
```

### `settxfee`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "settxfee",
  "params": [
    "0.00000001"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -8,
    "message": "txfee cannot be less than min relay tx fee (0.00001000)"
  },
  "id": 1
}
```

## Sending

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
    "20000000"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -6,
    "message": "Insufficient funds (insufficient funds: 2000000000111515 qubit needed, 300000001 qubit available)"
  },
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "no-such-name.q",
    1
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -5,
    "message": "Invalid address: the name no-such-name.q does not resolve: it is not registered"
  },
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
    0.5,
    "withdrawal 1",
    "... (4 entries in all)"
  ]
}
```

Response: `200`

```json
{
  "result": "0c9ee7d513ab56822c92aeef6b6832a4c5f6e48d8f92b717fdbb51d48cdc7221",
  "error": null,
  "id": 1
}
```

### `gettransaction`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "gettransaction",
  "params": [
    "0c9ee7d513ab56822c92aeef6b6832a4c5f6e48d8f92b717fdbb51d48cdc7221"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": -0.50000000,
    "fee": -0.00037244,
    "confirmations": 0,
    "txid": "0c9ee7d513ab56822c92aeef6b6832a4c5f6e48d8f92b717fdbb51d48cdc7221",
    "time": 1796391326,
    "timereceived": 1796391326,
    "comment": "withdrawal 1",
    "to": "customer 22",
    "details": [
      {
        "address": "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
        "category": "send",
        "amount": -0.50000000,
        "label": "",
        "vout": 0,
        "fee": -0.00037244,
        "abandoned": false
      }
    ],
    "size": 37244,
    "inputs": 1,
    "hex": "01000100dfc095b59d68c1699c95182b4ed252efd3bcc67d4f76bd74bade8fc0... (74488 characters)"
  },
  "error": null,
  "id": 1
}
```

### `sendmany`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendmany",
  "params": [
    "",
    {
      "dqbq1qcppzznetvxemqs5l0jfggllqx3azdn098w4jwyayj2da090mucqqjyvnuu": 0.35,
      "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc": 0.25
    },
    1,
    "... (4 entries in all)"
  ]
}
```

Response: `200`

```json
{
  "result": "645179104a1932ba62ed4404017c84f5f1a47831f5f9774e570c114c222f1306",
  "error": null,
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
    0.3,
    "",
    "... (5 entries in all)"
  ]
}
```

Response: `200`

```json
{
  "result": "a925420a38043051874eabf733a3608507537ab1d8b0efd119359975dbd6ca4b",
  "error": null,
  "id": 1
}
```

## Locking

### `walletlock`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "walletlock",
  "params": []
}
```

Response: `200`

```json
{
  "result": null,
  "error": null,
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1qcuqs3l9qrnqznwrn6kx5gx3v2vt3q43nmjlrp7u749ut3we69qxs22a9lc",
    0.1
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -13,
    "message": "Error: Please enter the wallet passphrase with walletpassphrase first."
  },
  "id": 1
}
```

## Partially signed transactions

### `walletcreatefundedpsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "walletcreatefundedpsqt",
  "params": [
    [],
    [
      {
        "dqbq1qavnd9nmnkjtm2przgpe3u306rf3juw8vurxgafddr6uxd57ksw6s493trg": 0.2
      }
    ]
  ]
}
```

Response: `200`

```json
{
  "result": {
    "psqt": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (380 characters)",
    "fee": 0.00037244,
    "changepos": 1
  },
  "error": null,
  "id": 1
}
```

### `decodepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "decodepsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (380 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "5fc8308061570050dcdfc361ca409ac450151a24d628ea20b36dae2f7bf4d521",
    "network": "devnet",
    "inputs": [
      {
        "txid": "1e1fdd6c09036e9d4bebc7ee295944b6d1b9b3d25b5ca037b190bec3ba0cd232",
        "vout": 0,
        "amount": 1.00000000,
        "address": "dqbq1qldnvrkx3e6hkwxl22kkjj6xexqyxcwemrc0annmlxdus8xfyr4aql6mncf",
        "generated": false,
        "height": 9,
        "policy_known": true,
        "branch": 0,
        "required": 1,
        "keys": 1,
        "signers": [],
        "complete": false,
        "sighash": 1,
        "after_height": null,
        "after_time": null,
        "older": null,
        "needs_preimage": false,
        "has_preimage": false
      }
    ],
    "outputs": [
      {
        "n": 0,
        "type": "policy",
        "amount": 0.20000000,
        "address": "dqbq1qavnd9nmnkjtm2przgpe3u306rf3juw8vurxgafddr6uxd57ksw6s493trg",
        "name": null,
        "name_op": null,
        "target": null,
        "data": null
      },
      {
        "n": 1,
        "type": "policy",
        "amount": 0.79962756,
        "address": "dqbq1q5yzjrnrtwtp78kcr36tagscmhkacfg9x0f5p9dxqrdy7aypgzwrsf7p37u",
        "name": null,
        "name_op": null,
        "target": null,
        "data": null
      }
    ],
    "total_in": 1.00000000,
    "total_out": 0.99962756,
    "fee": 0.00037244,
    "name_fee": 0.00000000,
    "size": 37244,
    "complete": false
  },
  "error": null,
  "id": 1
}
```

### `walletprocesspsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "walletprocesspsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (380 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "psqt": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (49820 characters)",
    "complete": true
  },
  "error": null,
  "id": 1
}
```

### `combinepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "combinepsqt",
  "params": [
    [
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (380 characters)",
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (49820 characters)"
    ]
  ]
}
```

Response: `200`

```json
{
  "result": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (49820 characters)",
  "error": null,
  "id": 1
}
```

### `decodepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "decodepsqt",
  "params": [
    "not a psqt"
  ]
}
```

Response: `500`

```json
{
  "result": null,
  "error": {
    "code": -22,
    "message": "PSQT decode failed: psqt: not a PSQT"
  },
  "id": 1
}
```

### `finalizepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "finalizepsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (49820 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "hex": "010001001e1fdd6c09036e9d4bebc7ee295944b6d1b9b3d25b5ca037b190bec3... (74488 characters)",
    "complete": true
  },
  "error": null,
  "id": 1
}
```

### `finalizepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "finalizepsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAB4f... (49820 characters)",
    true,
    true
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "5fc8308061570050dcdfc361ca409ac450151a24d628ea20b36dae2f7bf4d521",
    "complete": true
  },
  "error": null,
  "id": 1
}
```

## Hot and cold

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "dqbq1q2ztzfk6nzjhc2feycf9za064p0k0590gpj5h9gq5ml5w4qas8rhqmmxeyk",
    0.4,
    "to cold storage"
  ]
}
```

Response: `200`

```json
{
  "result": "09d8879399fb03c171a87fb687d0683d25753b64e71673683637f070b76601a5",
  "error": null,
  "id": 1
}
```

### `combinepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "combinepsqt",
  "params": [
    [
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAAnY... (49836 characters)",
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAAnY... (49836 characters)"
    ]
  ]
}
```

Response: `200`

```json
{
  "result": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAAnY... (99276 characters)",
  "error": null,
  "id": 1
}
```

### `decodepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "decodepsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAAnY... (99276 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "98e1b7363d07b6691b0a386110859004b5d3a3168bb63b2456ca2babf0cdce36",
    "network": "devnet",
    "inputs": [
      {
        "txid": "09d8879399fb03c171a87fb687d0683d25753b64e71673683637f070b76601a5",
        "vout": 0,
        "amount": 0.40000000,
        "address": "dqbq1q2ztzfk6nzjhc2feycf9za064p0k0590gpj5h9gq5ml5w4qas8rhqmmxeyk",
        "generated": false,
        "height": 10,
        "policy_known": true,
        "branch": 0,
        "required": 2,
        "keys": 3,
        "signers": [
          {
            "key_index": 0,
            "state": "complete"
          },
          {
            "key_index": 1,
            "state": "complete"
          }
        ],
        "complete": true,
        "sighash": 1,
        "after_height": null,
        "after_time": null,
        "older": null,
        "needs_preimage": false,
        "has_preimage": false
      }
    ],
    "outputs": [
      {
        "n": 0,
        "type": "policy",
        "amount": 0.39925655,
        "address": "dqbq1qydt92f5u5gct2ujr4j9hhuqj3qxnhu7gwkmhkwj00088lt4590mse3yyzj",
        "name": null,
        "name_op": null,
        "target": null,
        "data": null
      }
    ],
    "total_in": 0.40000000,
    "total_out": 0.39925655,
    "fee": 0.00074345,
    "name_fee": 0.00000000,
    "size": 74345,
    "complete": true
  },
  "error": null,
  "id": 1
}
```

### `finalizepsqt`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "finalizepsqt",
  "params": [
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAAnY... (99276 characters)",
    true,
    true
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "98e1b7363d07b6691b0a386110859004b5d3a3168bb63b2456ca2babf0cdce36",
    "complete": true
  },
  "error": null,
  "id": 1
}
```

### `gettransaction`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "gettransaction",
  "params": [
    "98e1b7363d07b6691b0a386110859004b5d3a3168bb63b2456ca2babf0cdce36"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 0.39925655,
    "confirmations": 1,
    "blockhash": "2a61c607b64e3ce023e986b24ea9e13236fa9c4bb9d1283bdc2144b4ef99129f",
    "blockheight": 11,
    "blocktime": 1796391334,
    "txid": "98e1b7363d07b6691b0a386110859004b5d3a3168bb63b2456ca2babf0cdce36",
    "time": 1796391334,
    "timereceived": 1796391334,
    "details": [
      {
        "address": "dqbq1qydt92f5u5gct2ujr4j9hhuqj3qxnhu7gwkmhkwj00088lt4590mse3yyzj",
        "category": "receive",
        "amount": 0.39925655,
        "label": "from-cold",
        "vout": 0
      }
    ],
    "size": 74345,
    "inputs": 1,
    "hex": "0100010009d8879399fb03c171a87fb687d0683d25753b64e71673683637f070... (148690 characters)"
  },
  "error": null,
  "id": 1
}
```

## Mining rewards

### `listtransactions`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "listtransactions",
  "params": [
    "mining",
    50
  ]
}
```

Response: `200`

```json
{
  "result": [
    {
      "address": "dqbq1q04u6s028nkf57mp009tmzmv4la8sjuwwsurzxdv05y9nj6u8tcuske06h5",
      "category": "immature",
      "amount": 12.95020643,
      "label": "mining",
      "vout": 0,
      "confirmations": 1,
      "generated": true,
      "blockhash": "26fb768bd679f2f5a73b286a2a362afbd757af3f719f706221f5f84d9694687e",
      "blockheight": 16,
      "blocktime": 1796391337,
      "txid": "a7bde46349968c73a6605e1d46f688f54fa4ac7c60f27c2c61dd819a6c31b7b3",
      "time": 1796391337,
      "timereceived": 1796391337
    }
  ],
  "error": null,
  "id": 1
}
```

### `gettransaction`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "gettransaction",
  "params": [
    "a7bde46349968c73a6605e1d46f688f54fa4ac7c60f27c2c61dd819a6c31b7b3"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 12.95020643,
    "confirmations": 1,
    "generated": true,
    "blockhash": "26fb768bd679f2f5a73b286a2a362afbd757af3f719f706221f5f84d9694687e",
    "blockheight": 16,
    "blocktime": 1796391337,
    "txid": "a7bde46349968c73a6605e1d46f688f54fa4ac7c60f27c2c61dd819a6c31b7b3",
    "time": 1796391337,
    "timereceived": 1796391337,
    "details": [
      {
        "address": "dqbq1q04u6s028nkf57mp009tmzmv4la8sjuwwsurzxdv05y9nj6u8tcuske06h5",
        "category": "immature",
        "amount": 12.95020643,
        "label": "mining",
        "vout": 0
      }
    ]
  },
  "error": null,
  "id": 1
}
```

## Q-ID

### `name_register`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_register",
  "params": [
    "exchange-hot"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "name": "exchange-hot.q",
    "stage": "commit_broadcast",
    "commit_txid": "b79605b78a471f8f3a4950ca27e4f1d7a95f897e0b6f6542529e1745d2deaa9d",
    "commit_height": null,
    "register_from_height": null,
    "blocks_left": null,
    "register_txid": null,
    "target": null,
    "waiting": null,
    "error": null
  },
  "error": null,
  "id": 1
}
```

### `name_pending`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_pending",
  "params": []
}
```

Response: `200`

```json
{
  "result": [
    {
      "name": "exchange-hot.q",
      "stage": "waiting_for_maturity",
      "commit_txid": "b79605b78a471f8f3a4950ca27e4f1d7a95f897e0b6f6542529e1745d2deaa9d",
      "commit_height": 12,
      "register_from_height": 14,
      "blocks_left": 1,
      "register_txid": null,
      "target": null,
      "waiting": null,
      "error": null
    }
  ],
  "error": null,
  "id": 1
}
```

### `name_pending`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_pending",
  "params": []
}
```

Response: `200`

```json
{
  "result": [
    {
      "name": "exchange-hot.q",
      "stage": "registered",
      "commit_txid": "b79605b78a471f8f3a4950ca27e4f1d7a95f897e0b6f6542529e1745d2deaa9d",
      "commit_height": null,
      "register_from_height": null,
      "blocks_left": null,
      "register_txid": "d687b68d4ca25fe2a8e6c9b659f787a96f967f7081944e7b820088456f20eeda",
      "target": null,
      "waiting": null,
      "error": null
    }
  ],
  "error": null,
  "id": 1
}
```

### `name_list`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_list",
  "params": []
}
```

Response: `200`

```json
{
  "result": [
    {
      "name": "exchange-hot.q",
      "address": "dqbq1quhhq7fnzhxsjnkyk343pmcls553306zcmzpwxpeuvkdgnc4q75xsngs2fe",
      "target": "dqbq1quhhq7fnzhxsjnkyk343pmcls553306zcmzpwxpeuvkdgnc4q75xsngs2fe",
      "amount": 0.01000000,
      "txid": "d687b68d4ca25fe2a8e6c9b659f787a96f967f7081944e7b820088456f20eeda",
      "vout": 0,
      "registered": 14,
      "expiry": 74,
      "state": "active",
      "verified": true
    }
  ],
  "error": null,
  "id": 1
}
```

### `name_update`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_update",
  "params": [
    "exchange-hot",
    "dqbq1qgtx6c0uem4jk8t7jx48a0tlpvc23vq3q75g4a85pxy8tqhnvpk6s97698v"
  ]
}
```

Response: `200`

```json
{
  "result": "fca2f9832fa71636fe5e68f16e0d55077d81fbabc82484231537f7f612a35aea",
  "error": null,
  "id": 1
}
```

### `getaddressinfo`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "getaddressinfo",
  "params": [
    "exchange-hot.q"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "address": "dqbq1qgtx6c0uem4jk8t7jx48a0tlpvc23vq3q75g4a85pxy8tqhnvpk6s97698v",
    "scriptPubKey": "42cdac3f99dd6563afd2354fd7afe16615160220f5115e9e81310eb05e6c0db5",
    "ismine": true,
    "iswatchonly": false,
    "solvable": true,
    "isscript": false,
    "ischange": false,
    "label": "names-1",
    "labels": [
      "names-1"
    ],
    "purpose": "receive",
    "hdkeypath": "m/0'/0'/0'",
    "name": "exchange-hot.q"
  },
  "error": null,
  "id": 1
}
```

### `sendtoaddress`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "sendtoaddress",
  "params": [
    "exchange-hot.q",
    0.15
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "739e697ad14165d4ec9b8d3d49e2902820908da80f3621a022af303922bc85e9",
    "name": "exchange-hot.q",
    "address": "dqbq1qgtx6c0uem4jk8t7jx48a0tlpvc23vq3q75g4a85pxy8tqhnvpk6s97698v"
  },
  "error": null,
  "id": 1
}
```

### `name_renew`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_renew",
  "params": [
    "exchange-hot"
  ]
}
```

Response: `200`

```json
{
  "result": "b97efde30ee2185d6b180f95c32be4070f9c69bf74c7090754e9f44b0f5c42da",
  "error": null,
  "id": 1
}
```

### `name_transfer`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "name_transfer",
  "params": [
    "exchange-hot",
    "dqbq1qwec6ejz8rrj08t7a57durm29ayu3lpp030s6ug3593m66vn8tqpqecmr67"
  ]
}
```

Response: `200`

```json
{
  "result": "1fc14c9710c593ffbc5365f764260b11aba3ca206f77073fcdfab5ff5015b57b",
  "error": null,
  "id": 1
}
```

## Backup

### `backupwallet`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "backupwallet",
  "params": [
    "/path/to/hot-backup.qbq"
  ]
}
```

Response: `200`

```json
{
  "result": null,
  "error": null,
  "id": 1
}
```

## Help

### `help`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "help",
  "params": [
    "getbalance"
  ]
}
```

Response: `200`

```json
{
  "result": "getbalance ( \"*\" minconf )\n\nThe spendable balance in QBQ. With minconf 0 (the default) it includes the change of the wallet's own unconfirmed transactions; with minconf n only outputs with at least n confirmations. Rewards count once they are mature.",
  "error": null,
  "id": 1
}
```

## Stopping

### `stop`

Request:

```json
{
  "id": 1,
  "jsonrpc": "1.0",
  "method": "stop",
  "params": []
}
```

Response: `200`

```json
{
  "result": "QUBIQOIN wallet daemon stopping",
  "error": null,
  "id": 1
}
```
