# The supply invariant

QUBIQOIN has one equation that must hold after every block. If it does not, the block is invalid. It is the reason anyone can know how many coins exist without trusting anyone.

## The equation

After the block at height `h`:

```
unspent outputs  +  reward pool  +  unpaid credits  =  sum of subsidies from block 1 to h
```

All four quantities are integers in qubit.

- **Unspent outputs:** every coin that someone can spend, or will be able to once it matures.
- **Reward pool:** subsidy and fees that consensus holds and has not yet credited to anyone.
- **Unpaid credits:** what has been credited to mining accounts and not yet paid out as reward outputs.
- **Sum of subsidies:** what the schedule has issued so far. See [supply schedule]({{doc:money-schedule}}).

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#10.2 Supply invariant}}

## Why every movement keeps it

| Event | Effect on the left side |
|---|---|
| A block adds its subsidy to the pool | Pool rises by the subsidy; the right side rises by the same amount |
| A transaction pays a fee | Unspent outputs fall by the fee; the pool rises by it |
| A share is credited | The pool falls; unpaid credits rise by the same amount |
| An account is paid | Unpaid credits fall; unspent outputs rise by the same amount |
| An ordinary payment | Unspent outputs are replaced by others of the same total, minus the fee |
| A name is registered | A fee, as above. Name outputs are counted with the unspent outputs |

Nothing in the rules creates or destroys a coin apart from the subsidy. There is no burn.

## Why a public ledger makes this checkable

Because amounts are plain integers on a transparent chain, the left side is an addition. No proof system has to be trusted to believe that hidden amounts sum correctly. This is the main thing the project accepts the lack of privacy for. See [the public ledger]({{doc:public-ledger}}).

## How a DNA enforces it

A DNA keeps running totals in its store and commits them in the same database transaction as the block. Before the commit it compares the totals with the equation, and a block that breaks the equation is rejected like any other invalid block. The store can also recompute the totals from its tables at any time, which is what its tests do after every block. DNA is what QUBIQOIN Network calls a node.

Tests run so far: the invariant was checked after every block of a randomized chain of more than 300 blocks in the consensus tests, and from the tables after every block in the store tests, including across reorganizations. In the reward simulation no coin was created or lost in any run.

## What it does not tell you

- It does not say who owns what, only how much there is.
- It does not make coins recoverable. Coins sent to a policy nobody can satisfy still count as unspent outputs, and stay there.
- It holds for the chain a DNA has verified. A Light DNA that has not verified every block relies on the proof of work behind the headers for this. See [verification levels]({{doc:light-levels}}).

## Related

- [Specification: rewards and supply]({{doc:spec-rewards}})
- [Chain store]({{doc:spec-store}})
