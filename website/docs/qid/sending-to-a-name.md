# Sending to a name safely

A name is a convenience for people. Coins are never sent to a name: they are sent to the address the name resolves to at that moment. Everything on this page follows from that sentence.

## What happens when you type a name

1. The wallet checks that the text is a valid name. See [name rules]({{doc:qid-rules}}).
2. It looks the name up in the chain state it has verified, or asks a DNA and checks the answer against verified headers. DNA is what QUBIQOIN Network calls a node.
3. If the name is active, it gets the target address.
4. **It shows you that address** and asks for confirmation.
5. The transaction pays the address. The name does not appear in the payment.

## What a lookup can answer

| State | Meaning | What the wallet does |
|---|---|---|
| Active | Registered and not expired | Shows the target address |
| Grace | Expired, renewable by its owner only | Refuses to send: the name does not resolve |
| Available | Nobody holds it | Refuses to send |
| Opening soon | Names are not open yet on this network | Refuses to send |
| No answer | The DNA could not be reached | Refuses to send. It never guesses |

## The risks, and what covers each

**The name belongs to someone else now.** Names expire and are sold. `shop.q` this year may not be the `shop.q` of last year. Cover: the wallet resolves at the moment of sending and shows the address. If you saved the name with its address in your address book, the wallet can tell you when the address behind the name has changed, and you should ask why before paying.

**A look-alike name.** `examp1e.q` instead of `example.q`. Cover: read the name the first time, then use the address book. See [name rules and look-alike names]({{doc:qid-rules}}).

**A lying server.** A Light DNA asks someone else which address a name resolves to. Cover: how a Light DNA checks such an answer against headers it has verified itself, and what it cannot check, is specified in section 10 of the light-client protocol. Until an answer is verified, a wallet must say that it is not. See the [light-client protocol]({{doc:spec-light}}).

**The target changed between lookup and payment.** The owner may update the target at any time. Cover: the payment goes to the address you confirmed. A later change of the name does not redirect a transaction that is already signed.

**The owner made a mistake.** A name can point to any address, including one nobody can spend from. Cover: none. The sender cannot know.

## Rules for careful use

- **For a first payment, verify the address through a second channel**, as you would with a bank account number.
- **For large amounts, send a small payment first.**
- **Save recipients in the address book** with name and address together.
- **Do not publish a name as your permanent payment destination** unless you renew it reliably. If it lapses, someone else can register it and receive your payments.
- **Never treat a name as proof of identity.** Anyone can register any free name.

## Where a name is deliberately not accepted

- **As a miner's payout address.** The miner wants the address itself, because a name can be transferred and a miner must keep paying the address its operator chose.
- **Inside a policy.** Policies contain key ids, not names.
- **In a transaction.** Transactions contain commitments. The chain never stores "paid to alex.q".

## In the API

A lookup returns the state, the owner, the target and the expiry of a name, and the wallet daemon accepts a name wherever it accepts an address and returns the address it resolved to in its result, so that an integrator can record what was actually paid. See [RPC and REST for names]({{doc:qid-rpc}}).

## Related

- [Q-ID names]({{doc:qid}})
- [Expiry, grace and renewal]({{doc:qid-expiry}})
