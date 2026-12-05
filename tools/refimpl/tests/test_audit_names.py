"""Security audit 2026-12-04, Q-ID names (section 9), at the level of the
specification as the reference implementation reads it.

``test_qbq_c_1_*`` demonstrates finding QBQ-C-1. It failed until the defect
was fixed (it was skipped unless ``QBQ_AUDIT_RUN_OPEN_FINDINGS`` was set) and
always runs since: the pre-commitment now binds the target and the
commitment of the NAME_COMMIT output as well (section 9.3, decision 0003).
The one change to it is the line that computes the victim's ``commit_hash``,
which now names her target and her committing commitment.

The same defect is demonstrated on real blocks with real signatures by
``crates/qubiqoin-core/tests/audit_names.rs``. That it shows here as well
means the defect is in the rule (section 9.3), not in one implementation.

The other tests confirm properties that hold and always run.
"""

from __future__ import annotations

import unittest

from qbqref.errors import ValidationError
from qbqref.names import SpentInput, apply_name_rules, commit_hash
from qbqref.params import DEVNET
from qbqref.synthetic import synth_hash
from qbqref.tx import OP_REGISTER, NameCommitOut, NameOut, PayOut

from tests.util import RefTestCase

VICTIM = synth_hash("audit/victim-owner")
ATTACKER = synth_hash("audit/attacker")
VICTIM_TARGET = synth_hash("audit/victim-target")
SALT = synth_hash("audit/salt")
NAME = b"alice"


def txid(label: str) -> bytes:
    return synth_hash("audit/txid/" + label)


class CommitCopy(RefTestCase):
    """What a third party can do with a ``commit_hash`` it merely copied."""

    def setUp(self) -> None:
        # The victim publishes this in a NAME_COMMIT output at height 8.
        self.published = commit_hash(NAME, SALT, VICTIM, VICTIM_TARGET, VICTIM)
        self.victim_commit = SpentInput((txid("victim-commit"), 0), NameCommitOut(1000, VICTIM, self.published), 8)
        # The attacker knows neither name nor salt. It repeats the 32 bytes
        # in a NAME_COMMIT output of its own, in the same block.
        self.copy = SpentInput((txid("attacker-commit"), 0), NameCommitOut(1000, ATTACKER, self.published), 8)

    def register(self, spent: SpentInput, owner: bytes, target: bytes):
        outputs = [NameOut(0, owner, OP_REGISTER, NAME, target, SALT)]
        return apply_name_rules({}, txid("register"), [spent], outputs, 10, DEVNET)

    def test_the_victims_registration_is_valid(self) -> None:
        state = self.register(self.victim_commit, VICTIM, VICTIM_TARGET)
        self.assertEqual(state[NAME].outpoint, (txid("register"), 0))

    def test_a_copied_commit_cannot_change_the_owner(self) -> None:
        self.assertRejects(
            "register-no-matching-commit", self.register, self.copy, ATTACKER, ATTACKER, exc=ValidationError
        )

    def test_a_copied_hash_in_a_pay_output_is_not_a_commit(self) -> None:
        fake = SpentInput((txid("fake"), 0), PayOut(1000, self.published), 8)
        self.assertRejects(
            "register-no-matching-commit", self.register, fake, VICTIM, ATTACKER, exc=ValidationError
        )

    def test_qbq_c_1_a_third_party_cannot_choose_the_target_of_someone_elses_registration(self) -> None:
        """Once the victim reveals name and salt, the holder of the copy must
        not be able to register the name with a target of its own.

        Before the fix nothing failed: the owner was the victim (as the hash
        demanded) and the target was the attacker's, so ``alice.q`` resolved
        to the attacker and the victim's own registration was rejected as
        ``register-name-live``.
        """
        with self.assertRaises(ValidationError):
            self.register(self.copy, VICTIM, ATTACKER)


if __name__ == "__main__":
    unittest.main()
