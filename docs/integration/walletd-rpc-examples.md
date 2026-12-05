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
        "url": "http://127.0.0.1:42761",
        "state": "in_use",
        "reason": null
      }
    ],
    "nodes_agreeing": 1,
    "last_error": null,
    "lookahead": 0,
    "addresses": {
      "handed_out": 0,
      "paid_up_to": 0,
      "longest_unpaid_run": 0
    },
    "first_scan": {
      "active": false,
      "waiting_for_keys": false
    },
    "unbroadcast": 0,
    "maxfeerate": 0.00010000,
    "warnings": []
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
    "unlocked_until": 1796418286,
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
        "url": "http://127.0.0.1:42761",
        "state": "in_use",
        "reason": null
      }
    ],
    "nodes_agreeing": 1,
    "last_error": null,
    "lookahead": 0,
    "addresses": {
      "handed_out": 0,
      "paid_up_to": 0,
      "longest_unpaid_run": 0
    },
    "first_scan": {
      "active": true,
      "waiting_for_keys": false
    },
    "unbroadcast": 0,
    "maxfeerate": 0.00010000,
    "warnings": []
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
        "confirmations": 3,
        "blockhash": "975bc056458119c8fab5aa108763bf00a6f6d69d08d5a20229b483fbe2d3049a",
        "blockheight": 9,
        "blocktime": 1796414689,
        "txid": "0b5584a30e9f724aac0de842f2111f5ab10c7b717e795713bf9d75615f9d5e94",
        "time": 1796414689,
        "timereceived": 1796414689
      },
      {
        "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
        "category": "receive",
        "amount": 1.00000001,
        "label": "user-2",
        "vout": 0,
        "confirmations": 1,
        "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
        "blockheight": 11,
        "blocktime": 1796414693,
        "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
        "time": 1796414693,
        "timereceived": 1796414693
      },
      {
        "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
        "category": "receive",
        "amount": 1.00000000,
        "label": "",
        "vout": 1,
        "confirmations": 1,
        "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
        "blockheight": 11,
        "blocktime": 1796414693,
        "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
        "time": 1796414693,
        "timereceived": 1796414693
      }
    ],
    "removed": [],
    "lastblock": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6"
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
    "99b4cd96d91abb9a86fc81fa706bc7336aa7586d9069aa614924733da544d728",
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
        "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
        "blockheight": 11,
        "blocktime": 1796414693,
        "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
        "time": 1796414693,
        "timereceived": 1796414693
      },
      {
        "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
        "category": "receive",
        "amount": 1.00000000,
        "label": "",
        "vout": 1,
        "confirmations": 1,
        "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
        "blockheight": 11,
        "blocktime": 1796414693,
        "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
        "time": 1796414693,
        "timereceived": 1796414693
      }
    ],
    "removed": [],
    "lastblock": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6"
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
      "confirmations": 3,
      "blockhash": "975bc056458119c8fab5aa108763bf00a6f6d69d08d5a20229b483fbe2d3049a",
      "blockheight": 9,
      "blocktime": 1796414689,
      "txid": "0b5584a30e9f724aac0de842f2111f5ab10c7b717e795713bf9d75615f9d5e94",
      "time": 1796414689,
      "timereceived": 1796414689
    },
    {
      "address": "dqbq1q2nhc67sxelskxrjd8rdkj4zyuvpgtjyrjdztvwt6xd9v77utze7qdlh0gl",
      "category": "receive",
      "amount": 1.00000001,
      "label": "user-2",
      "vout": 0,
      "confirmations": 1,
      "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
      "blockheight": 11,
      "blocktime": 1796414693,
      "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
      "time": 1796414693,
      "timereceived": 1796414693
    },
    {
      "address": "dqbq1qyjatvm6kdu4cgy0kmuq5gu7dppn5zpqx885q66ggzq6f2yeyv0tstcwqsw",
      "category": "receive",
      "amount": 1.00000000,
      "label": "",
      "vout": 1,
      "confirmations": 1,
      "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
      "blockheight": 11,
      "blocktime": 1796414693,
      "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
      "time": 1796414693,
      "timereceived": 1796414693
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
    "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 2.00000001,
    "confirmations": 1,
    "blockhash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
    "blockheight": 11,
    "blocktime": 1796414693,
    "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
    "time": 1796414693,
    "timereceived": 1796414693,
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
    "hex": "010001000b5584a30e9f724aac0de842f2111f5ab10c7b717e795713bf9d7561... (74570 characters)"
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
      "hash": "6506a3f7dcd6429f0629318436c8967f616f0d9c89dac2ea0a390e25fcfc82b6",
      "height": 11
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
      "txid": "0b5584a30e9f724aac0de842f2111f5ab10c7b717e795713bf9d75615f9d5e94",
      "vout": 0,
      "address": "dqbq1q2hjy3yy5t5n84yxhr7fypqy2uvvl5ct3qfwp7k7pxt0q4gcmshjqayu6eg",
      "label": "user-1",
      "scriptPubKey": "55e44890945d267a90d71f9240808ae319fa6171025c1f5bc132de0aa31b85e4",
      "amount": 1.00000000,
      "confirmations": 3,
      "spendable": true,
      "solvable": true,
      "safe": true
    },
    {
      "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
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
      "txid": "d89d1973446d7312326be461eed055a95e15857f0311a15db92735ddb433738f",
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
  "result": "4fa0f3094a968e5f013ce2de28076d35bc7a7a641dd280b11c2f524404b76657",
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
    "4fa0f3094a968e5f013ce2de28076d35bc7a7a641dd280b11c2f524404b76657"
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
    "broadcast": "accepted",
    "txid": "4fa0f3094a968e5f013ce2de28076d35bc7a7a641dd280b11c2f524404b76657",
    "time": 1796414696,
    "timereceived": 1796414696,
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
    "hex": "01000100d89d1973446d7312326be461eed055a95e15857f0311a15db92735dd... (74488 characters)"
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
  "result": "d81ea98fb40cdbdc8504453892e6cd40d706bff43eb229e19c5e98e227bb59e8",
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
  "result": "a080250e98750680d93c5cb70e9f8ec6a4b8f5fc519c56d9fed7ca1d9c72ee47",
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
    "psqt": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (380 characters)",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (380 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "ca0584d7f43e51f784c8ace539770e8d2348f4fbbf555bcd1e4ac71529e17bce",
    "network": "devnet",
    "inputs": [
      {
        "txid": "e18ea7d5049ad79097a0cde918ba1abd99178e5f498f724e4807a177d4205ee6",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (380 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "psqt": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (49820 characters)",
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
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (380 characters)",
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (49820 characters)"
    ]
  ]
}
```

Response: `200`

```json
{
  "result": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (49820 characters)",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (49820 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "hex": "01000100e18ea7d5049ad79097a0cde918ba1abd99178e5f498f724e4807a177... (74488 characters)",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7Vx8AAAAAQABAOGO... (49820 characters)",
    true,
    true
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "ca0584d7f43e51f784c8ace539770e8d2348f4fbbf555bcd1e4ac71529e17bce",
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
  "result": "a3d3c4d44fcebef23900933951a9693067bf670c4c180019727d4627d97e415b",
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
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAKPT... (49836 characters)",
      "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAKPT... (49836 characters)"
    ]
  ]
}
```

Response: `200`

```json
{
  "result": "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAKPT... (99276 characters)",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAKPT... (99276 characters)"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "decf340979976aa747bf784ce150ba80be72735cb554ef77d7e2f9e9ef31c724",
    "network": "devnet",
    "inputs": [
      {
        "txid": "a3d3c4d44fcebef23900933951a9693067bf670c4c180019727d4627d97e415b",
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
    "cHNxdP8BUpdnJlw8hmDF7EeNszdmIWZJ+NxMlGj9ZEC7F8MI7VxTAAAAAQABAKPT... (99276 characters)",
    true,
    true
  ]
}
```

Response: `200`

```json
{
  "result": {
    "txid": "decf340979976aa747bf784ce150ba80be72735cb554ef77d7e2f9e9ef31c724",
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
    "decf340979976aa747bf784ce150ba80be72735cb554ef77d7e2f9e9ef31c724"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 0.39925655,
    "confirmations": 1,
    "blockhash": "b8c8ece02b241a832136a52681ba4844389ce4f87fe31ec736e811bf75e8837d",
    "blockheight": 11,
    "blocktime": 1796414703,
    "txid": "decf340979976aa747bf784ce150ba80be72735cb554ef77d7e2f9e9ef31c724",
    "time": 1796414703,
    "timereceived": 1796414703,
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
    "hex": "01000100a3d3c4d44fcebef23900933951a9693067bf670c4c180019727d4627... (148690 characters)"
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
      "amount": 15.74722238,
      "label": "mining",
      "vout": 0,
      "confirmations": 1,
      "generated": true,
      "blockhash": "402f88fdadeaf1fc1b1199414140c9eb6344ba79aeb6cda38ed2d91610a6cdb9",
      "blockheight": 16,
      "blocktime": 1796414706,
      "txid": "67c96a05c6b4acd77825c6b055a333dec71a1f38bc3e4cc8ce4cbe839fcfc638",
      "time": 1796414706,
      "timereceived": 1796414706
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
    "67c96a05c6b4acd77825c6b055a333dec71a1f38bc3e4cc8ce4cbe839fcfc638"
  ]
}
```

Response: `200`

```json
{
  "result": {
    "amount": 15.74722238,
    "confirmations": 1,
    "generated": true,
    "blockhash": "402f88fdadeaf1fc1b1199414140c9eb6344ba79aeb6cda38ed2d91610a6cdb9",
    "blockheight": 16,
    "blocktime": 1796414706,
    "txid": "67c96a05c6b4acd77825c6b055a333dec71a1f38bc3e4cc8ce4cbe839fcfc638",
    "time": 1796414706,
    "timereceived": 1796414706,
    "details": [
      {
        "address": "dqbq1q04u6s028nkf57mp009tmzmv4la8sjuwwsurzxdv05y9nj6u8tcuske06h5",
        "category": "immature",
        "amount": 15.74722238,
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
    "commit_txid": "2b00377c53d4c3600c3633789b844a6e662b7a95772f28da0631d43efe5c9d38",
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
      "commit_txid": "2b00377c53d4c3600c3633789b844a6e662b7a95772f28da0631d43efe5c9d38",
      "commit_height": 11,
      "register_from_height": 13,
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
      "commit_txid": "2b00377c53d4c3600c3633789b844a6e662b7a95772f28da0631d43efe5c9d38",
      "commit_height": null,
      "register_from_height": null,
      "blocks_left": null,
      "register_txid": "7be0ba78803aea7edd18233ec17117f3fdd4035c56d3b1551aaca0ccde55ad55",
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
      "txid": "7be0ba78803aea7edd18233ec17117f3fdd4035c56d3b1551aaca0ccde55ad55",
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
  "result": "d739e7be4514b1fa2f46f223ed82fc29ad123239216708c0edbe59f5b5c7a22a",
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
    "txid": "4d2592d609cc0ecf1e1977adcfce5c44a0697d63d2dbca97eb909f96d6c96f55",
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
  "result": "6a70acbb4248967f8a41766afbfdb3ba12ef7811ca76927017749b54b331e3fb",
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
  "result": "9a06be797ae512c46b56731309330cb473cb19bcfdb5f1870b0656c8b1c1d518",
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
