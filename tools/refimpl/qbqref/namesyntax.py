"""Q-ID name syntax (section 9.1).

A name is 3 to 32 bytes from ``a-z``, ``0-9`` and ``-``; the first and last
byte are not ``-``; ``--`` does not occur. Nothing else is a name.

Kept in its own module so that both the transaction decoder (section 5) and
the name state rules (section 9) can use it.
"""

from __future__ import annotations

from typing import Optional

from .params import NAME_MAX_LEN, NAME_MIN_LEN

_ALLOWED = frozenset(b"abcdefghijklmnopqrstuvwxyz0123456789-")
_HYPHEN = 0x2D


def name_syntax_error(name: bytes) -> Optional[str]:
    """Return ``None`` for a well-formed name, else the code of the violated rule."""
    name = bytes(name)
    if len(name) < NAME_MIN_LEN:
        return "name-too-short"
    if len(name) > NAME_MAX_LEN:
        return "name-too-long"
    for ch in name:
        if ch not in _ALLOWED:
            return "name-bad-character"
    if name[0] == _HYPHEN:
        return "name-leading-hyphen"
    if name[-1] == _HYPHEN:
        return "name-trailing-hyphen"
    if b"--" in name:
        return "name-double-hyphen"
    return None


def is_valid_name(name: bytes) -> bool:
    """Section 9.1: is ``name`` a well-formed Q-ID name."""
    return name_syntax_error(name) is None


def display_name(name: bytes) -> str:
    """Section 9.1: the displayed form appends ``.q``."""
    if not is_valid_name(name):
        raise ValueError("not a well-formed name")
    return bytes(name).decode("ascii") + ".q"
