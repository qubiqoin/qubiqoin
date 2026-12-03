"""Error types shared by all modules.

Every rejection carries a short, stable, machine-readable ``code`` (for
example ``"trailing-bytes"``) so tests and vector files can state *why* an
object is rejected, not only that it is.
"""

from __future__ import annotations


class SpecError(Exception):
    """Base class: an object or state transition violates the specification."""

    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code: str = code
        self.detail: str = detail


class DecodeError(SpecError):
    """A byte string is not the canonical encoding of an object (section 1)."""


class ValidationError(SpecError):
    """A well-formed object breaks a contextual consensus rule."""
