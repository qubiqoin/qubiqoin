# Name rules and look-alike names

A Q-ID name is deliberately plain. The rules for what a name may contain are short, and they exist to make one kind of fraud impossible: a name that looks like another name.

## The rules

{{include:docs/spec/consensus-v1.md#9.1 Names}}

In short:

| Rule | Valid | Invalid |
|---|---|---|
| {{spec:name_min}} to {{spec:name_max}} characters | `abc`, `my-shop-2026` | `ab` |
| Only `a-z`, `0-9` and `-` | `alex`, `node7` | `Alex`, `alex_1`, `alex.eth`, `álex` |
| No hyphen at the start or end | `a-b` | `-ab`, `ab-` |
| No two hyphens in a row | `a-b-c` | `a--b` |

The `.q` at the end is how a name is displayed. It is not part of the name on the chain.

## Why no upper case and no Unicode

In many naming systems `paypal` and `paypaI`, with a capital i, are two names that look identical in most fonts. With Unicode it is worse: Cyrillic `а` and Latin `a` are different characters and the same shape.

QUBIQOIN removes the whole class by removing the characters:

- **One case.** There is no upper case, so there is nothing to fold and no way to disagree about how.
- **One script.** Only ASCII letters and digits. No character has a twin in another alphabet.
- **No normalization.** Two names are the same name if and only if their bytes are equal. Software never has to guess.

The cost is real: names cannot be written in Georgian, Chinese, Arabic or any script other than basic Latin. The project chose the safety of every user who reads a name over that.

## Look-alikes that remain

Removing Unicode does not remove every confusion. These are still different names that a hurried reader can mix up:

| Pair | Why they are confused |
|---|---|
| `0` and `o` | Zero and the letter o |
| `1` and `l` | One and lower-case L |
| `rn` and `m` | Two letters that join into one |
| `vv` and `w` | The same effect |
| `shop` and `sh0p`, `my-shop` and `myshop` | A substitution or a missing hyphen |

Nothing in consensus stops someone from registering `examp1e` next to `example`. A name is first come, first served.

## What a wallet does about it

- It shows the **address** a name resolved to, and asks for confirmation before sending. See [sending to a name safely]({{doc:qid-send}}).
- It can warn when a name differs by one confusable character from a name in the user's address book. That is a wallet feature, not a rule.
- It never accepts a name with characters outside the allowed set, and never "corrects" one.

## What a careful person does

- Get a name from its owner directly, not from a search result or a message.
- Read a name character by character the first time, then save it in the address book.
- Prefer names without digits that stand in for letters when choosing your own.

## Short names cost more

A 3-character name costs {{spec:name_fee_qbq.3}} QBQ, a 4-character name {{spec:name_fee_qbq.4}} QBQ, and longer names {{spec:name_fee_qbq.5}} QBQ, to register and again to renew. See [name fees and why they exist]({{doc:qid-fees}}).

## Related

- [Q-ID names]({{doc:qid}})
- [Specification: Q-ID names]({{doc:spec-qid}})
