"""qbqref: independent Python reference implementation of the byte-level rules
of the QUBIQOIN consensus specification, version 1 (docs/spec/consensus-v1.md).

This package is written from the specification text. It is a cross-check for
the production implementation, not a node. See tools/refimpl/README.md for the
independence rule and the list of limitations.

Post-quantum signature verification is out of scope: public keys and
signatures are opaque byte strings of the specified lengths.
"""

SPEC_NAME = "consensus-v1"
__all__ = ["SPEC_NAME"]
