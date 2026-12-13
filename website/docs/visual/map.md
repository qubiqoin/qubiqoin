# Read the live DNA Map

{{visual:map}}

Open the [DNA Map]({{com}}/network/#map) to see which nodes one observer knows about and how many it currently sees connected. DNA is what QUBIQOIN Network calls a node. The node serving the website may have a different set of peers from the one running on your computer.

## Read the three numbers together

The illustration uses a sample snapshot. The figures on the live map can change between visits.

| Figure | Meaning in this example |
|---|---|
| 64 online | The observer lists 64 nodes with the state `connected`. |
| 77 observed | Its records cover 77 nodes in total, including those currently connected. |
| 16 countries | The observer can group the records with known countries into 16 country totals. |

The difference is 13 nodes. In this complete example, those 13 are marked stale or offline by this observer. Another node may still have a connection to one of them. Adding 64 to 77 would count the connected nodes twice.

Now suppose the country rows add up to 72. Five observed nodes lack a country assignment. They still count towards the total of 77. A country row counts observed nodes across connection states, so you cannot use the row to say how many nodes are online in that country.

## Switch views

1. Choose **2D**. Read the country code, flag and count together. A larger mark means a larger observed count. On a small screen, use the country list when neighbouring labels are too close.
2. Choose **3D** if available. Drag the globe or use the arrow keys to rotate it. The outer ring represents observations without a known country. If WebGL is unavailable, use 2D or the table.
3. Choose **Table** to inspect reported kinds, versions, connection states and last-seen times. Times are rounded to the hour. Country totals are separate from individual records, so a table row has no matching location pin.

The website draws lines between country centres and the seed serving the page. Pulses indicate that the page saw a new block or new waiting transactions. A pulse cannot tell you where a payment started or whether your invoice was paid. Check your transaction ID and confirmations in **History**.

## Compare the wallet and Chrome

Open **Network map** in the desktop wallet. Check the **DNA activity** and **By country** panels. When the observer supplies current peer countries, the wallet can highlight them. The public observer omits this peer breakdown. In the Chrome companion, select **Network** and use the refresh button to request a new view.

Compare the source, network and time before comparing numbers. The API lists up to 1,000 individual observations. Country totals can include additional records beyond that limit. If the website says **at least**, it has counted connections in a partial list.

## If the map looks empty

| What you see | What to check |
|---|---|
| A block height but no flags | The observer may lack a country database or have no known country for its observations. Check the table. |
| A country in the list without a dot | The observer has a count but no centre coordinates for that country. |
| Network data unavailable | Retry after checking the connection. An unanswered request gives no node count. |
| The local and public counts differ | Compare which observer each view uses. A local node may have just started or connected to different peers. |

**A flag represents an aggregate.** The public map shows country centres in whole degrees and excludes peer IP addresses and ports. A VPN exit or hosting provider can affect the country assignment. Read [the map’s data rules]({{doc:dna-map}}) for the underlying fields.
