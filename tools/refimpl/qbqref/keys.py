"""PQ-DUAL-v1 key bundle and key id (section 3.1).

    KeyBundle = profile u8 (= 0x01) || ml_pk [2592] || slh_pk [64]     (2657 bytes)
    key_id    = H("Qubiqoin/keybundle/v1", KeyBundle)

The public keys are opaque here: no ML-DSA or SLH-DSA key validation is done.
"""

from __future__ import annotations

from dataclasses import dataclass

from .codec import require_bytes
from .errors import DecodeError, SpecError
from .hashes import H

PROFILE_PQ_DUAL_V1 = 0x01
ML_PK_LEN = 2592
SLH_PK_LEN = 64
KEY_BUNDLE_LEN = 1 + ML_PK_LEN + SLH_PK_LEN  # 2657
ML_SIG_LEN = 4627
SLH_SIG_LEN = 29792
KEY_ID_LEN = 32

# Section 3.2 context strings (used only by real signers and verifiers).
CTX_ML = b"Qubiqoin/pqdual-v1/ml-dsa-87"
CTX_SLH = b"Qubiqoin/pqdual-v1/slh-dsa-shake-256s"

TAG_KEYBUNDLE = "Qubiqoin/keybundle/v1"


@dataclass(frozen=True)
class KeyBundle:
    """Section 3.1 key bundle. ``profile`` is always 0x01 for a valid bundle."""

    ml_pk: bytes
    slh_pk: bytes
    profile: int = PROFILE_PQ_DUAL_V1

    def check(self) -> None:
        """Raise unless this is a valid profile-0x01 bundle (section 3.1)."""
        if self.profile != PROFILE_PQ_DUAL_V1:
            raise SpecError("bad-key-profile", f"profile 0x{self.profile:02x}")
        require_bytes(self.ml_pk, ML_PK_LEN, "ml_pk")
        require_bytes(self.slh_pk, SLH_PK_LEN, "slh_pk")

    def encode(self) -> bytes:
        """Canonical 2657-byte encoding (section 3.1)."""
        self.check()
        return bytes([self.profile]) + bytes(self.ml_pk) + bytes(self.slh_pk)

    def key_id(self) -> bytes:
        """Section 3.1: ``H("Qubiqoin/keybundle/v1", KeyBundle)``."""
        return key_id(self.encode())


def decode_key_bundle(data: bytes) -> KeyBundle:
    """Strictly decode a key bundle: exactly 2657 bytes, profile 0x01 (section 3.1)."""
    data = bytes(data)
    if len(data) < KEY_BUNDLE_LEN:
        raise DecodeError("truncated", f"key bundle is {len(data)} bytes, need {KEY_BUNDLE_LEN}")
    if len(data) > KEY_BUNDLE_LEN:
        raise DecodeError("trailing-bytes", f"key bundle is {len(data)} bytes, need {KEY_BUNDLE_LEN}")
    if data[0] != PROFILE_PQ_DUAL_V1:
        raise DecodeError("bad-key-profile", f"profile 0x{data[0]:02x}")
    return KeyBundle(ml_pk=data[1 : 1 + ML_PK_LEN], slh_pk=data[1 + ML_PK_LEN :])


def key_id(bundle_bytes: bytes) -> bytes:
    """Section 3.1: key id of an encoded bundle.

    The hash is defined over the raw 2657 bytes; a bundle whose profile is not
    0x01 never verifies (section 3.1), which callers enforce separately.
    """
    return H(TAG_KEYBUNDLE, require_bytes(bundle_bytes, KEY_BUNDLE_LEN, "KeyBundle"))
