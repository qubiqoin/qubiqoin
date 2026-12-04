# Compact block filters

A light wallet has to find the blocks that contain its transactions. The naive way is to send its addresses to a server and ask. Compact filters turn the question around: the wallet downloads a small summary of every block and decides for itself, so nobody learns which addresses it is interested in.

## The idea

For each block, a DNA builds a filter: a compressed set of the items that appear in the block. A wallet tests its own items against the filter. DNA is what QUBIQOIN Network calls a node.

- If the filter says **no**, the block certainly contains nothing for the wallet.
- If the filter says **maybe**, the wallet downloads that block and looks.

A filter can say "maybe" when the answer is no. It never says "no" when the answer is yes. So a wallet downloads a few blocks it did not need and misses none.

## The construction, from the specification

{{include:docs/spec/consensus-v1.md#11. Compact block filter}}

## The filter is committed in the header

The hash of a block's filter is a field of the block header:

```
filter_hash = H("Qubiqoin/filter/v1", filter)
```

This is the difference from Bitcoin, where filters are served by peers and a client must compare several of them to detect a false one. In QUBIQOIN a filter that does not match its header's `filter_hash` is simply wrong, and a block whose header commits to a wrong filter is an invalid block that every Full DNA rejects. A light wallet checks a filter against a header it has already verified.

A server can still refuse to send a filter. It cannot send a false one unnoticed.

## How a light wallet uses them

{{include:docs/spec/light-client.md#6. Compact filters}}

## What it costs

- **Download.** One filter per block. A filter is far smaller than its block, because a block is mostly signatures and a filter holds only short hashes of the items.
- **False positives.** A small, known fraction of blocks is downloaded without need.
- **Whole blocks, when there is a match.** A QUBIQOIN block can be up to {{spec:block_bytes}} bytes. A wallet with many active addresses downloads more.

## What a server still learns

- That a wallet at this network address downloads filters: it is a QUBIQOIN light wallet.
- **Which blocks the wallet then downloads.** A wallet that fetches one particular block shortly after a filter shows that something in that block matters to it. Fetching blocks from different sources, or fetching a few extra blocks, blurs this. It does not remove it.
- Nothing about which item in the block matched.

That is much less than naming one's addresses, and it is not nothing.

## What a filter is not

- **Not a proof of validity.** A filter says what a block contains, not that the block's transactions are valid.
- **Not a proof of absence from the chain** unless the wallet has the filter of every block in the range, each checked against its header.
- **Not private against a global observer.** See [what peers can still see]({{doc:dna-privacy}}).

## For implementers

The reference implementation and the independent implementation agree on a file of filter test vectors, `ref-filter.json`. A wallet's matcher should be run against it. See [test vectors]({{doc:vectors}}).

## Related

- [What a Light DNA verifies]({{doc:light}})
- [Specification: compact block filter]({{doc:spec-filters}})
