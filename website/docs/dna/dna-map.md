# What the DNA Map shows and the no-IP rule

The DNA Map is the public picture of the network: which DNA one observer knows, of what kind, and whether they are connected. It is built so that it can never become a list of people's home addresses. DNA is what QUBIQOIN Network calls a node.

## The rule

{{include:docs/spec/node-records-and-network-map.md#6.1 Rule: no address is ever published}}

## What the map shows for each DNA

| Field | What it is |
|---|---|
| Id | A keyed identifier that is stable for the observer and useless for finding the machine |
| Kind | Full, Light, Archive or Relay, derived from the capabilities the DNA announces; "unknown" when it announced none |
| Capabilities | The capability names the DNA announces, such as `full`, `archive`, `mining` |
| Version | The software version string the DNA announces |
| Country | Empty. The DNA software (`qubiqoind`) never fills it; see below |
| Position | Empty, for the same reason. If an observer adds its own data, a latitude and longitude, **rounded** |
| State | Connected, stale or offline, as this observer sees it |
| Last seen | When this observer last heard from it, **rounded to the hour** |

## What it never shows

- An IP address, of any DNA, in any view, in any API response.
- A port.
- A precise location.
- Anything that links a DNA to a wallet, an address on the chain or a person.

The public API has no endpoint that returns peer addresses, and the page has nothing to hide because it never receives them.

## The public peer list and the observations

{{include:docs/spec/node-records-and-network-map.md#6.2 Public peer list}}

{{include:docs/spec/node-records-and-network-map.md#6.3 Network-map observations}}

## Three views of the same data

The network page of qubiqoin.com offers the map as a flat 2D map, a 3D globe and a table. All three are drawn from the same response.

- **2D** places a mark at each rounded position and a number where several DNA share one.
- **3D** places the same marks on a globe. DNA whose location is not known are drawn on a ring around the globe, not on a guessed spot.
- **Table** lists every observed DNA with the fields above. Nothing depends on seeing a picture.

The 3D view needs WebGL and is switched off when effects are reduced. Then the 2D map shows, and the table is always there.

## One observer is not the network

Everything on the map is what **one** DNA has seen or been told. Another observer sees another set. So:

- A count on the map is a count of observed DNA, not of all DNA.
- A DNA that does not accept inbound connections, or that is behind Tor in the future, may not appear at all.
- An empty map does not mean an empty network: it means that this observer publishes no positions.

The page says this above the map, every time.

## Where a location comes from

Today, from nowhere. The DNA software sends `country`, `lat` and `lon` as empty for every DNA: it holds no geolocation database, and looking a peer's address up at a third party would disclose that address to the third party. This was checked against a running development network: the answer of `GET /v1/netmap` carried an id, a kind, capabilities, a version, a state and an hour for each DNA, and nothing else.

So with the software as it is, the 2D view states that no DNA can be placed, the 3D view draws every DNA on the ring around the globe, and the table lists them all. The map does not pretend to know where anybody is.

An observer that wants a geographic map has to bring its own data for the DNA it is itself connected to. A position from such a source is coarse by design and can be wrong: a DNA behind a VPN appears where the VPN exits. A DNA with no usable position has none, and is shown as unknown rather than placed somewhere plausible.

## Honest notes on privacy

{{include:docs/spec/node-records-and-network-map.md#7. Honest notes on privacy}}

## Before launch

{{#prelaunch}}There is no network, so there is nothing to map. The page draws the empty world, says "Network data unavailable" and invents no DNA.{{/prelaunch}}{{#launched}}The map shows live data from one observer.{{/launched}}

## Related

- [What peers can still see]({{doc:dna-privacy}})
- [Node records and the network map]({{doc:spec-node-records}})
- [REST reference]({{doc:api-rest}})
