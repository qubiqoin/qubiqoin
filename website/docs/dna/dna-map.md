# What the DNA Map shows and the no-IP rule

The DNA Map is the public picture of the network: which DNA one observer knows, of what kind, and whether they are connected. It is built so that it can never become a list of people's home addresses. DNA is what QUBIQOIN Network calls a node.

## The rule

{{include:docs/spec/node-records-and-network-map.md#6.1 Rule: no address is ever published}}

## What the map shows for each DNA

| Field | What it is |
|---|---|
| Id | A hash of the node ID, shared across observers. The public peer list uses a different, temporary identifier. |
| Kind | Full, Light, Archive or Relay, derived from the capabilities the DNA announces; "unknown" when it announced none |
| Capabilities | The capability names the DNA announces, such as `full`, `archive`, `mining` |
| Version | The software version string the DNA announces |
| Country | Always empty for an individual DNA. Country totals are separate. |
| Position | Always empty for an individual DNA. Only an aggregate can have a position. |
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

- **2D** draws each available count at the centre of the corresponding country. The flags and country list show the same totals.
- **3D** places the same marks on a globe. The outer ring represents observations without a known country.
- **Table** lists the first 500 observations and shows country totals separately. The API can return up to 1,000 individual observations. The table remains available without the globe.

The 3D view needs WebGL and is switched off when effects are reduced. Then the 2D map shows, and the table is always there.

## One observer is not the network

Everything on the map is what **one** DNA has seen or been told. Another observer sees another set. So:

- A count on the map is a count of observed DNA, not of all DNA.
- A DNA that does not accept inbound connections, or that is behind Tor in the future, may not appear at all.
- An empty map does not mean an empty network: it means that this observer publishes no positions.

The page says this above the map, every time.

## Where country totals come from

An operator can start `qubiqoind` with `--geo-db` and a local table of IP ranges. The node looks up countries on that machine without sending peer addresses to an external geolocation service. The reference packages include DB-IP’s IP to Country Lite table.

`GET /v1/netmap` carries a separate `countries` list. Its counts cover all observations with a known country, including observations beyond the individual record limit. Each row contains a two-letter country code, a count and, when available, the centre of the country in whole degrees. An observer without a table reports `geography` as `none` and leaves the list empty.

The local wallet can also receive `peer_countries`, which counts current connections by country. In public mode this field is empty. A country assignment can be wrong. A VPN exit or a hosting provider may be in a different country from the operator.

## Honest notes on privacy

{{include:docs/spec/node-records-and-network-map.md#7. Honest notes on privacy}}

## Check the observer

{{#prelaunch}}There is no network, so there is nothing to map. The page draws the empty world, says "Network data unavailable" and invents no DNA.{{/prelaunch}}{{#launched}}The map shows live data from one observer.{{/launched}}

## Related

- [What peers can still see]({{doc:dna-privacy}})
- [Node records and the network map]({{doc:spec-node-records}})
- [REST reference]({{doc:api-rest}})
