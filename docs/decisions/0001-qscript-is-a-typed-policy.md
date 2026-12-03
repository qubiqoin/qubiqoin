# 0001: QScript v1 is a typed policy, not a stack machine

Status: accepted for the v1 draft specification. Date: 2026-12-04.

## Context

The original engineering brief describes QScript as a bounded, Bitcoin-style
stack language with opcodes (`IF`/`ELSE`, stack operations, hash opcodes,
`CHECKSIG`-style operations), and separately requires:

- a typed authorization-policy model bound to the spent output and the
  selected branch;
- that no executed path can skip the paired post-quantum authorization;
- that a bare hash lock or an always-true script can never be spendable.

The owner later narrowed the contract scope: only Bitcoin-style contracts
(payment, multisig, timelock, hash timelock for BTC swaps, data output) and,
at most, inheritance. No general-purpose contracts.

## Decision

QScript v1 is a declarative policy: one to eight branches, each branch a
k-of-n signature threshold (k >= 1) plus optional hash lock, absolute
height, absolute time and relative height conditions. See
`docs/spec/consensus-v1.md` section 4.

There is no interpreter, no opcodes, no stack.

## Why

1. **The safety property becomes structural.** With opcodes, "every successful
   execution verified both signatures of the right participant for the right
   branch" has to be proven about an interpreter. With a typed policy the
   encoding simply has no way to write a branch without a threshold, so the
   property holds by construction and is checked by a decoder.
2. **It covers exactly the requested templates.** Single owner, multisig,
   timelocked savings, inheritance, 2-of-3 escrow and HTLC are each one small
   policy. Nothing the owner asked for needs an opcode.
3. **Smaller attack surface for a chain that launches without an independent
   audit.** Script interpreters are a classic source of consensus bugs
   (numeric encodings, conditional parsing, resource accounting of skipped
   branches). None of that exists here.
4. **Resource bounds are trivial.** A witness carries exactly `k` paired
   authorizations of fixed size, so the block size limit alone bounds
   verification work. No signature-operation budget is needed.
5. **One canonical encoding.** Keys and branches are strictly ordered, so a
   policy has one byte string and one commitment. Wallets and counterparties
   cannot disagree about the address of the same contract.

## Consequences

- Arbitrary scripts cannot be written. That is intended.
- Covenants, vaults that restrict destinations, and anything needing state are
  not expressible. The brief already listed those as out of scope or as
  "mark not launch-ready".
- A future stack language, if ever wanted, would be a new policy version
  activated by miner signalling (spec section 12). Existing outputs would keep
  their v1 policies.
- Relative time locks use a plain `u32` block count measured from the height
  at which the spent output was created, not Bitcoin's 16-bit `nSequence`
  encoding, so multi-year inheritance delays are expressible.
- There is no transaction-level lock time or sequence number. Replacement of
  unconfirmed transactions is relay policy.

## What this is not

It is not a claim that the policy model is proven secure. It is a claim that
the set of things that must be reviewed is small enough to review.
