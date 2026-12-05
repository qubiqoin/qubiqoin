"""diffsim: a seeded simulator of the QUBIQOIN difficulty adjustment rule.

It was written to measure audit finding QBQ-C-2 (docs/audit/2026-12-04-core-and-crypto.md)
and to compare replacement rules for section 8.4 of docs/spec/consensus-v1.md
before the genesis block is frozen. Nothing here is consensus code and nothing
here changes a rule. Standard library only.

The current rule is not re-implemented: `diffsim.refrule` imports
`next_difficulty` and `median_time_past` from the Python reference
implementation in tools/refimpl/qbqref. Candidate rules live in
`diffsim.rules` behind the same interface.

See tools/sim/difficulty/README.md for the commands that regenerate every
table of docs/research/difficulty-adjustment.md.
"""

__all__ = ["consts", "refrule", "rules", "engine", "strategies", "auditmodel", "stats"]
