# Security policy

## Status

QUBIQOIN is under active development. Nothing in this repository has been
independently audited. Internal review reports are published under
`docs/audit/` as they are written and are labelled as internal.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability that could put funds or
the network at risk.

Use GitHub's private reporting instead:
<https://github.com/qubiqoin/qubiqoin/security/advisories/new>

Include, where you can:

- the affected component and commit,
- how to reproduce it,
- what an attacker gains.

You will get an acknowledgement, and the fix and advisory will credit you
unless you ask otherwise.

## Never share

No maintainer will ever ask for a recovery phrase, wallet password, private
key or wallet file. Do not paste them into an issue, a chat or a website.

## Scope notes

- The post-quantum authorization requirement (PQ-DUAL-v1: ML-DSA-87 **and**
  SLH-DSA-SHAKE-256s) is a consensus rule. Any path that lets a spend succeed
  with fewer than both signatures is a critical vulnerability.
- BTC/QBQ atomic swaps involve the Bitcoin network. Bitcoin outputs are
  protected by Bitcoin's own rules, not by QUBIQOIN's post-quantum signatures.
