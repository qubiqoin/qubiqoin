# Reconnection and backoff

Connections drop. Peers restart, routers reboot, cables are pulled. A DNA has to replace lost peers quickly without hammering addresses that are gone, and without all DNA retrying in the same second. DNA is what QUBIQOIN Network calls a node.

## The connection manager

{{include:docs/spec/peer-discovery-and-reconnection.md#8.1 Outbound}}

Inbound connections are handled separately:

{{include:docs/spec/peer-discovery-and-reconnection.md#8.2 Inbound}}

## Noticing a dead peer

{{include:docs/spec/peer-discovery-and-reconnection.md#8.3 Heartbeat and unresponsive peers}}

## Backoff

{{include:docs/spec/peer-discovery-and-reconnection.md#8.4 Reconnection backoff}}

## In plain numbers

The wait before the next attempt to the same address doubles with every failure:

| Failed attempts in a row | Wait before the next, without jitter |
|---:|---:|
| 1 | 5 seconds |
| 2 | 10 seconds |
| 3 | 20 seconds |
| 4 | 40 seconds |
| 5 | 80 seconds |
| 8 | about 11 minutes |
| 10 | about 43 minutes |
| 11 and more | 1 hour, the cap |

Each wait is then varied at random by up to 20 percent in either direction.

## Why each part is there

**Doubling** keeps a DNA from wasting effort, and other people's bandwidth, on an address that is gone, while still finding it again if it comes back.

**The cap of one hour** means an address is never given up for good because of a long outage. A peer that was offline for a week is tried again within the hour it returns.

**Jitter** prevents a thundering herd. If a well-connected DNA restarts, thousands of peers lose it at the same moment. Without jitter they would all retry at exactly 5, 10 and 20 seconds, and a DNA that is just coming back would be hit by waves. With jitter the retries spread out.

**Per address, not global.** Backoff slows retries to one address. It does not slow the DNA: while one address waits, the DNA fills the slot from other addresses in its book at once.

## A reset on success

A successful connection clears the failure count of that address and moves it into the `tried` table. Failures are remembered per address in the peer book, across restarts.

## What it looks like from outside

- A DNA that loses one peer has a replacement within seconds if its book has other addresses.
- A DNA that loses its internet connection keeps trying, at a falling rate, and recovers by itself when the connection returns. Nobody has to restart it.
- A DNA that sees all its peers disappear at once treats that as a possible partition. See [partition detection and healing]({{doc:dna-partitions}}).

## What was tested

In the loopback test with 40 DNA, stopping the one DNA every other knew made all 39 refill their eight outbound connections within about two seconds. Long outages, real packet loss and flapping connections have not been tested on a real network.

## For operators

There is nothing to tune in normal operation. The limits are constants, listed with their place in the code:

{{include:docs/spec/peer-discovery-and-reconnection.md#13. Limits and their place in the code}}

## Related

- [How DNA find each other]({{doc:dna-peers}})
- [Local-only reputation]({{doc:dna-reputation}})
