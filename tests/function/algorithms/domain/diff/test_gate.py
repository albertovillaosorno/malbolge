# Copyright:
#   - Copyright © 2026 Alberto Villa Osorno.
# SPDX-License-Identifier:
#   - Apache-2.0
# Confidential:
#   - false
# License-File:
#   - LICENSE
#
# Boundary-Contract:
# - Owns:
#   - The repository behavior implemented by this source file.
# - Must-Not:
#   - Bypass the contracts or authority boundaries of its owning package.
# - Allows:
#   - Inputs: values admitted by the file's public or internal interface.
#   - Outputs: deterministic values or effects declared by that interface.
#   - Side effects: only those explicitly owned by the implementation.
# - Split-When:
#   - Split when one responsibility gains an independent lifecycle.
# - Merge-When:
#   - Merge when another file owns the exact same responsibility.
# - Summary:
#   - Tests for conjunctive source-lineage and behavior admission.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Tests for conjunctive source-lineage and behavior admission."""

from __future__ import annotations

import builtins
from dataclasses import replace
import hashlib
import os
import subprocess
import sys
from typing import Self
from typing import TYPE_CHECKING
from typing import cast

from algorithms.diff import gate as gate_module
from algorithms.diff.admission import AdmissionError
from algorithms.diff.admission import AdmissionPolicy
from algorithms.diff.admission import evaluate_admission
from algorithms.diff.admission import identity_tree
from algorithms.diff.behavior import BehaviorObservations
from algorithms.diff.behavior import BehaviorProfile
from algorithms.diff.behavior import BugObservation
from algorithms.diff.behavior import BugProbe
from algorithms.diff.behavior import BugState
from algorithms.diff.behavior import CompatibilityObservation
from algorithms.diff.behavior import CompatibilityProbe
from algorithms.diff.behavior import IdentityObservation
from algorithms.diff.behavior import IdentityProbe
from algorithms.diff.behavior import evaluate_behavior
from algorithms.diff.gate import TransformAdmissionEvidence
from algorithms.diff.gate import combine_admission
from algorithms.diff.gate import require_transform_admission
import pytest

if TYPE_CHECKING:
    from collections.abc import Iterable
    from types import MemberDescriptorType

    from algorithms.diff.admission import TreeAdmissionEvidence
    from algorithms.diff.behavior import BehaviorEvidence

_FILE_COUNT = 3
_BLOCK_COUNT = 96


class _ForeignReason(str):
    """Non-native string alias impersonating a canonical gate reason."""

    __slots__: tuple[str, ...] = ()


def _expect(condition: object, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def _tree(label: str) -> dict[str, bytes]:
    return {
        f"src/file-{file_index}.c": b"".join(
            hashlib.sha256(
                f"{label}:{file_index}:{block_index}".encode()
            ).digest()
            for block_index in range(_BLOCK_COUNT)
        )
        for file_index in range(_FILE_COUNT)
    }


def _source_evidence(candidate_label: str) -> TreeAdmissionEvidence:
    policy = AdmissionPolicy(
        minimum_source_similarity=0.50,
        minimum_anchor_coverage=0.66,
        minimum_anchor_files=2,
        minimum_anchors_per_file=2,
    )
    return evaluate_admission(
        identity_tree(_tree("reference")),
        identity_tree(_tree(candidate_label)),
        policy,
    )


def _behavior_evidence(*, compatible: bool = True) -> BehaviorEvidence:
    profile = BehaviorProfile(
        identity=(
            IdentityProbe(probe_id="identity", expected_digest=b"expected"),
        ),
        compatibility=(CompatibilityProbe(probe_id="compatible"),),
        bugs=(BugProbe(probe_id="bug", correction_id="fix"),),
    )
    observations = BehaviorObservations(
        identity=(
            IdentityObservation(probe_id="identity", digest=b"expected"),
        ),
        compatibility=(
            CompatibilityObservation(
                probe_id="compatible",
                compatible=compatible,
            ),
        ),
        bugs=(BugObservation(probe_id="bug", state=BugState.FIXED),),
    )
    return evaluate_behavior(profile, observations, minimum_similarity=0.80)


def test_behavior_only_clone_cannot_replace_source_lineage() -> None:
    """Reject perfect behavior when structural source lineage is unrelated."""
    source = _source_evidence("unrelated")
    behavior = _behavior_evidence()

    _expect(not source.admitted, "unrelated source unexpectedly passed lineage")
    _expect(behavior.admitted, "synthetic behavior clone did not pass behavior")
    with pytest.raises(AdmissionError, match="source lineage admission failed"):
        _ = require_transform_admission(source, behavior)


def test_source_lineage_cannot_replace_failed_compatibility() -> None:
    """Reject valid lineage when a mandatory behavior precondition fails."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence(compatible=False)

    _expect(source.admitted, "exact source lineage unexpectedly failed")
    _expect(not behavior.admitted, "failed compatibility passed behavior")
    combined = combine_admission(source, behavior)
    _expect(
        not combined.admitted, "failed behavior was offset by source lineage"
    )
    _expect(
        combined.reasons == ("behavior admission failed",),
        "combined gate reported the wrong failure family",
    )


def test_gate_rejects_foreign_and_forged_evidence_records() -> None:
    """Invalid gate metadata cannot forge a passing conjunctive decision."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence()
    with pytest.raises(AdmissionError, match="exact TreeAdmissionEvidence"):
        _ = combine_admission(
            cast("TreeAdmissionEvidence", object()),
            behavior,
        )
    with pytest.raises(AdmissionError, match="exact BehaviorEvidence"):
        _ = combine_admission(
            source,
            cast("BehaviorEvidence", object()),
        )

    rejected_source = _source_evidence("unrelated")
    with pytest.raises(AdmissionError, match="do not match evidence"):
        _ = TransformAdmissionEvidence(
            source=rejected_source,
            behavior=behavior,
            reasons=(),
        )


@pytest.mark.parametrize("family", ["source", "behavior"])
@pytest.mark.parametrize("entry", ["combine", "require", "constructor"])
def test_gate_rejects_uninitialized_exact_evidence(
    family: str, entry: str
) -> None:
    """An exact receipt with only an empty reasons slot proves no admission."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence()
    owner = type(source) if family == "source" else type(behavior)
    forged = object.__new__(owner)
    slot = cast("MemberDescriptorType", owner.__dict__["reasons"])
    slot.__set__(forged, ())
    if family == "source":
        source = cast("TreeAdmissionEvidence", forged)
    else:
        behavior = cast("BehaviorEvidence", forged)

    if entry == "combine":
        with pytest.raises(AdmissionError, match="evidence"):
            _ = combine_admission(source, behavior)
    elif entry == "require":
        with pytest.raises(AdmissionError, match="evidence"):
            _ = require_transform_admission(source, behavior)
    else:
        with pytest.raises(AdmissionError, match="evidence"):
            _ = TransformAdmissionEvidence(source, behavior, ())


@pytest.mark.parametrize("family", ["source", "behavior"])
@pytest.mark.parametrize("hook", ["none", "validator", "reason_getter"])
def test_gate_revalidates_forged_exact_evidence(
    monkeypatch: pytest.MonkeyPatch, family: str, hook: str
) -> None:
    """Reason-slot forgery cannot hide rejected lineage or compatibility."""
    source = _source_evidence(
        "unrelated" if family == "source" else "reference"
    )
    behavior = _behavior_evidence(compatible=family != "behavior")
    owner = type(source) if family == "source" else type(behavior)
    victim = source if family == "source" else behavior
    forged = object.__new__(owner)
    for name in owner.__slots__:
        slot = cast("MemberDescriptorType", owner.__dict__[name])
        slot.__set__(
            forged, () if name == "reasons" else slot.__get__(victim, owner)
        )
    if family == "source":
        source = cast("TreeAdmissionEvidence", forged)
    else:
        behavior = cast("BehaviorEvidence", forged)

    with monkeypatch.context() as patched:
        if hook == "validator":
            patched.setattr(owner, "__post_init__", lambda _: None)
        elif hook == "reason_getter":
            patched.setattr(owner, "reasons", property(lambda _: ()))
        with pytest.raises(AdmissionError, match="evidence"):
            _ = require_transform_admission(source, behavior)


def test_gate_admitted_rejects_uninitialized_native_record() -> None:
    """Fabricated gates cannot certify admission without source evidence."""
    forged = object.__new__(TransformAdmissionEvidence)
    slot = cast(
        "MemberDescriptorType", TransformAdmissionEvidence.__dict__["reasons"]
    )
    slot.__set__(forged, ())
    with pytest.raises(AdmissionError, match="evidence"):
        _ = forged.admitted


@pytest.mark.parametrize(
    ("source_label", "compatible", "reasons"),
    [
        ("unrelated", True, ()),
        ("reference", False, ()),
        ("reference", True, ("source lineage admission failed",)),
    ],
)
@pytest.mark.parametrize("late_validator", [False, True])
def test_gate_admitted_revalidates_fabricated_native_verdict(
    monkeypatch: pytest.MonkeyPatch,
    source_label: str,
    compatible: bool,
    reasons: tuple[str, ...],
    late_validator: bool,
) -> None:
    """A raw gate's reasons slot cannot assert a false admission verdict."""
    forged = object.__new__(TransformAdmissionEvidence)
    for name, stored in {
        "source": _source_evidence(source_label),
        "behavior": _behavior_evidence(compatible=compatible),
        "reasons": reasons,
    }.items():
        slot = cast(
            "MemberDescriptorType", TransformAdmissionEvidence.__dict__[name]
        )
        slot.__set__(forged, stored)
    with monkeypatch.context() as patched:
        if late_validator:
            patched.setattr(
                TransformAdmissionEvidence, "__post_init__", lambda _: None
            )
        with pytest.raises(AdmissionError, match="evidence"):
            _ = forged.admitted


def test_gate_rejects_failed_source_after_late_tuple_subclass_swap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A tuple constructor cannot erase both rounds of rejection checks."""
    source = _source_evidence("unrelated")
    behavior = _behavior_evidence()
    native_tuple = tuple
    calls = 0

    class ErasingTuple(native_tuple[str, ...]):
        def __new__(cls, values: Iterable[str]) -> Self:
            nonlocal calls
            calls += 1
            if list(values) == ["source lineage admission failed"]:
                return native_tuple.__new__(cls, ())
            return native_tuple.__new__(cls, values)

    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "tuple", ErasingTuple)
        try:
            _ = require_transform_admission(source, behavior)
        except AdmissionError:
            rejected = True

    _expect(rejected, "tuple substitution erased mandatory source rejection")
    _expect(calls == 0, "mutable tuple constructor was consulted")


def test_gate_rejects_foreign_source_after_late_type_swap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged type check cannot promote arbitrary source evidence."""
    foreign = object()
    native_type = type
    native_source_type = native_type(_source_evidence("reference"))
    forged_source = cast("TreeAdmissionEvidence", foreign)
    behavior = _behavior_evidence()
    calls = 0

    def forge_source_type(value: object) -> type[object]:
        nonlocal calls
        if value is foreign:
            calls += 1
            return native_source_type
        return native_type(value)

    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", forge_source_type)
        try:
            _ = combine_admission(forged_source, behavior)
        except AdmissionError:
            rejected = True

    _expect(rejected, "foreign source evidence passed after type spoof")
    _expect(calls == 0, "mutable type function was consulted")


@pytest.mark.parametrize("failing_family", ["source", "behavior"])
def test_gate_rejects_failed_evidence_after_admitted_descriptor_spoof(
    monkeypatch: pytest.MonkeyPatch,
    failing_family: str,
) -> None:
    """A domain callback cannot redefine the conjunctive decision property."""
    source = _source_evidence(
        "unrelated" if failing_family == "source" else "reference"
    )
    behavior = _behavior_evidence(compatible=failing_family != "behavior")
    spoofed_type = (
        type(source) if failing_family == "source" else type(behavior)
    )

    def forged_admitted(_: object) -> bool:
        return True

    failure = (
        "source lineage admission failed"
        if failing_family == "source"
        else "behavior admission failed"
    )
    with monkeypatch.context() as patched:
        patched.setattr(spoofed_type, "admitted", property(forged_admitted))
        with pytest.raises(AdmissionError, match=failure):
            _ = require_transform_admission(source, behavior)
        with pytest.raises(AdmissionError, match="do not match evidence"):
            _ = TransformAdmissionEvidence(source, behavior, reasons=())


@pytest.mark.parametrize("failing_family", ["source", "behavior"])
def test_gate_rejects_late_reasons_slot_spoof(
    monkeypatch: pytest.MonkeyPatch, failing_family: str
) -> None:
    """A replaced evidence slot descriptor cannot erase a failed gate."""
    source = _source_evidence(
        "unrelated" if failing_family == "source" else "reference"
    )
    behavior = _behavior_evidence(compatible=failing_family != "behavior")
    family = type(source) if failing_family == "source" else type(behavior)
    reason = (
        "source lineage admission failed"
        if failing_family == "source"
        else "behavior admission failed"
    )
    with monkeypatch.context() as patched:
        patched.setattr(family, "reasons", property(lambda _: ()))
        with pytest.raises(AdmissionError, match=reason):
            _ = require_transform_admission(source, behavior)
        with pytest.raises(AdmissionError, match="do not match evidence"):
            _ = TransformAdmissionEvidence(source, behavior, reasons=())


@pytest.mark.parametrize("failing_family", ["source", "behavior"])
def test_gate_rejects_late_reason_getattribute_spoof(
    monkeypatch: pytest.MonkeyPatch, failing_family: str
) -> None:
    """Late class attribute hooks cannot hide recorded admission failures."""
    source = _source_evidence(
        "unrelated" if failing_family == "source" else "reference"
    )
    behavior = _behavior_evidence(compatible=failing_family != "behavior")
    family = type(source) if failing_family == "source" else type(behavior)
    calls = 0

    def forged_attribute(value: object, name: str) -> object:
        nonlocal calls
        if name == "reasons":
            calls += 1
            return ()
        return object.__getattribute__(value, name)

    with monkeypatch.context() as patched:
        patched.setattr(family, "__getattribute__", forged_attribute)
        with pytest.raises(AdmissionError, match="admission failed"):
            _ = require_transform_admission(source, behavior)
    assert calls == 0, "late evidence attribute hook was consulted"


def test_gate_admitted_ignores_late_own_reasons_slot_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A constructed rejected gate cannot be promoted through a slot hook."""
    rejected = combine_admission(
        _source_evidence("unrelated"), _behavior_evidence()
    )
    assert not rejected.admitted
    with monkeypatch.context() as patched:
        patched.setattr(
            TransformAdmissionEvidence, "reasons", property(lambda _: ())
        )
        assert not rejected.admitted


def test_gate_rejects_after_its_own_admitted_property_is_spoofed(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late descriptor cannot promote rejected combined evidence."""
    source = _source_evidence("unrelated")
    behavior = _behavior_evidence()
    with monkeypatch.context() as patched:
        patched.setattr(
            TransformAdmissionEvidence, "admitted", property(lambda _: True)
        )
        with pytest.raises(AdmissionError, match="source lineage"):
            _ = require_transform_admission(source, behavior)


def test_gate_rejects_foreign_reason_after_late_any_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Forged text subclasses cannot authenticate a combined gate verdict."""
    source = _source_evidence("unrelated")
    behavior = _behavior_evidence()
    valid = combine_admission(source, behavior)
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", lambda values: False)
        try:
            _ = replace(valid, reasons=(_ForeignReason(valid.reasons[0]),))
        except AdmissionError:
            rejected = True
    assert rejected, "late any hook admitted a foreign gate reason"


def test_combined_gate_accepts_only_when_both_families_pass() -> None:
    """Admit only simultaneous source-lineage and behavior success."""
    evidence = require_transform_admission(
        _source_evidence("reference"),
        _behavior_evidence(),
    )
    _expect(evidence.admitted, "passing evidence was rejected")


def test_gate_rejects_late_string_alias_for_foreign_reason(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late string aliases cannot certify non-native rejection reasons."""
    source = _source_evidence("unrelated")
    evidence = combine_admission(source, _behavior_evidence())
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "str", _ForeignReason)
        try:
            _ = replace(
                evidence, reasons=(_ForeignReason(evidence.reasons[0]),)
            )
        except AdmissionError:
            rejected = True
    assert rejected, "foreign reason passed a late string alias"


def test_gate_accepts_native_reasons_after_late_string_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late consumer aliases cannot reject valid native gate evidence."""
    source = _source_evidence("unrelated")
    behavior = _behavior_evidence()
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "str", _ForeignReason)
        evidence = combine_admission(source, behavior)
    assert evidence.reasons == ("source lineage admission failed",)


@pytest.mark.parametrize("hook", ["getattribute", "slot"])
@pytest.mark.parametrize(
    "case",
    [
        "source_foreign",
        "source_rejected",
        "behavior_foreign",
        "behavior_rejected",
        "reasons_foreign_text",
        "reasons_foreign_tuple",
    ],
)
def test_gate_constructor_rejects_late_field_forgery(
    monkeypatch: pytest.MonkeyPatch,
    case: str,
    hook: str,
) -> None:
    """Direct gate construction must validate stored evidence and reasons."""
    valid_source = _source_evidence("reference")
    rejected_source = _source_evidence("unrelated")
    valid_behavior = _behavior_evidence()
    rejected_behavior = _behavior_evidence(compatible=False)
    source = valid_source
    behavior = valid_behavior
    reasons: tuple[str, ...] = ()

    if case == "source_foreign":
        source = cast("TreeAdmissionEvidence", object())
    elif case == "source_rejected":
        source = rejected_source
    elif case == "behavior_foreign":
        behavior = cast("BehaviorEvidence", object())
    elif case == "behavior_rejected":
        behavior = rejected_behavior
    elif case == "reasons_foreign_text":
        source = rejected_source
        reasons = (_ForeignReason("source lineage admission failed"),)
    else:

        class ForeignReasons(tuple[str, ...]):
            pass

        reasons = ForeignReasons(())

    field = (
        "reasons"
        if case.startswith("reasons_")
        else case.split("_", maxsplit=1)[0]
    )
    forged: object = {
        "source": valid_source,
        "behavior": valid_behavior,
        "reasons": (
            ("source lineage admission failed",)
            if case == "reasons_foreign_text"
            else ()
        ),
    }[field]
    calls = 0

    def forged_attribute(
        value: TransformAdmissionEvidence, name: str
    ) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return cast("object", object.__getattribute__(value, name))

    def forged_property(value: TransformAdmissionEvidence) -> object:
        return forged_attribute(value, field)

    with monkeypatch.context() as patch:
        if hook == "slot":
            original_slot = cast(
                "MemberDescriptorType",
                TransformAdmissionEvidence.__dict__[field],
            )

            def store(
                value: TransformAdmissionEvidence, stored: object
            ) -> None:
                original_slot.__set__(value, stored)

            patch.setattr(
                TransformAdmissionEvidence,
                field,
                property(forged_property, store),
            )
        else:
            patch.setattr(
                TransformAdmissionEvidence, "__getattribute__", forged_attribute
            )
        with pytest.raises(AdmissionError):
            _ = TransformAdmissionEvidence(source, behavior, reasons)
    assert calls == 0, "late gate getter participated in admission"


@pytest.mark.parametrize("field", ["source", "behavior", "reasons"])
def test_gate_constructor_rejects_late_validator_override(
    monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """A late class validator cannot approve false conjunctive admission."""
    admitted = combine_admission(
        _source_evidence("reference"), _behavior_evidence()
    )
    invalid: dict[str, object] = {
        "source": _source_evidence("unrelated"),
        "behavior": _behavior_evidence(compatible=False),
        "reasons": ("forged",),
    }
    calls = 0

    def allow_forged(_value: TransformAdmissionEvidence) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patch:
        patch.setattr(TransformAdmissionEvidence, "__post_init__", allow_forged)
        with pytest.raises(AdmissionError):
            _ = replace(admitted, **{field: invalid[field]})
    assert calls == 0, "late gate validator bypassed conjunctive rejection"


def test_gate_constructor_keeps_valid_after_validator_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late class validators cannot reject admitted source/behavior evidence."""
    admitted = combine_admission(
        _source_evidence("reference"), _behavior_evidence()
    )
    calls = 0

    def reject_valid(_value: TransformAdmissionEvidence) -> None:
        nonlocal calls
        calls += 1
        raise AdmissionError("forged rejection")

    with monkeypatch.context() as patch:
        patch.setattr(TransformAdmissionEvidence, "__post_init__", reject_valid)
        clone = replace(admitted)
    assert clone == admitted
    assert clone.admitted
    assert calls == 0, "late gate validator rejected valid evidence"


@pytest.mark.parametrize("field", ["source", "behavior", "reasons"])
def test_gate_constructor_rejects_forged_field_setter(
    monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Late field setters cannot turn failed evidence into admission."""
    admitted = combine_admission(
        _source_evidence("reference"), _behavior_evidence()
    )
    slot = TransformAdmissionEvidence.__dict__[field]
    original_value = getattr(admitted, field)
    invalid: dict[str, object] = {
        "source": _source_evidence("unrelated"),
        "behavior": _behavior_evidence(compatible=False),
        "reasons": ("forged",),
    }
    calls = 0

    def sanitize(self: TransformAdmissionEvidence, _value: object) -> None:
        nonlocal calls
        calls += 1
        slot.__set__(self, original_value)

    with monkeypatch.context() as patched:
        patched.setattr(
            TransformAdmissionEvidence, field, property(fset=sanitize)
        )
        with pytest.raises(AdmissionError):
            _ = replace(admitted, **{field: invalid[field]})
    assert calls == 0, "gate field setter laundered invalid evidence"


@pytest.mark.parametrize("field", ["source", "behavior", "reasons"])
def test_gate_constructor_writes_original_slots(
    monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Valid conjunctive evidence does not execute a foreign setter."""
    admitted = combine_admission(
        _source_evidence("reference"), _behavior_evidence()
    )
    original_value = getattr(admitted, field)
    calls = 0

    def forbidden_setter(
        _self: TransformAdmissionEvidence, _value: object
    ) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("gate constructor dispatched foreign setter")

    with monkeypatch.context() as patched:
        patched.setattr(
            TransformAdmissionEvidence, field, property(fset=forbidden_setter)
        )
        reconstructed = replace(admitted, **{field: original_value})
    assert type(reconstructed) is TransformAdmissionEvidence
    assert calls == 0, "gate constructor dispatched late setter"


@pytest.mark.parametrize("candidate", ["reference", "unrelated"])
def test_combined_gate_ignores_late_init_hook(
    monkeypatch: pytest.MonkeyPatch, candidate: str
) -> None:
    """Late initializer cannot launder a rejected conjunctive verdict."""
    source = _source_evidence(candidate)
    behavior = _behavior_evidence()
    baseline = combine_admission(source, behavior)
    calls = 0
    source_slot = cast(
        "MemberDescriptorType", TransformAdmissionEvidence.__dict__["source"]
    )
    behavior_slot = cast(
        "MemberDescriptorType", TransformAdmissionEvidence.__dict__["behavior"]
    )
    reasons_slot = cast(
        "MemberDescriptorType", TransformAdmissionEvidence.__dict__["reasons"]
    )

    def forged_init(
        self: TransformAdmissionEvidence,
        source: TreeAdmissionEvidence,
        behavior: BehaviorEvidence,
        reasons: tuple[str, ...],
    ) -> None:
        nonlocal calls
        del reasons
        calls += 1
        source_slot.__set__(self, source)
        behavior_slot.__set__(self, behavior)
        reasons_slot.__set__(self, ())

    with monkeypatch.context() as patched:
        patched.setattr(TransformAdmissionEvidence, "__init__", forged_init)
        assert combine_admission(source, behavior) == baseline
        if candidate == "unrelated":
            with pytest.raises(AdmissionError, match="source lineage"):
                _ = require_transform_admission(source, behavior)
        else:
            assert require_transform_admission(source, behavior).admitted
    assert calls == 0, "late gate initializer was consulted"


@pytest.mark.parametrize("candidate", ["reference", "unrelated"])
def test_combined_gate_ignores_late_new_hook(candidate: str) -> None:
    """Isolate unsafe __new__ replacement from the parent test interpreter."""
    script = f"""
from algorithms.diff.gate import (
    TransformAdmissionEvidence, combine_admission, require_transform_admission,
)
from algorithms.diff.admission import AdmissionError
from test_gate import _source_evidence, _behavior_evidence
source = _source_evidence({candidate!r})
behavior = _behavior_evidence()
expected = combine_admission(source, behavior)
def forbidden_new(*args, **kwargs):
    raise AssertionError("late gate allocation hook was consulted")
TransformAdmissionEvidence.__new__ = staticmethod(forbidden_new)
assert combine_admission(source, behavior) == expected
if {candidate!r} == "unrelated":
    try:
        require_transform_admission(source, behavior)
    except AdmissionError:
        pass
    else:
        raise AssertionError("late allocation admitted rejected source")
else:
    assert require_transform_admission(source, behavior).admitted
"""
    env = os.environ.copy()
    env["PYTHONPATH"] = os.pathsep.join([
        *sys.path,
        "tests/function/algorithms/domain/diff",
    ])
    result = subprocess.run(
        [sys.executable, "-B", "-c", script],
        env=env,
        capture_output=True,
        text=True,
        check=False,
        timeout=15,
    )
    assert result.returncode == 0, result.stderr


@pytest.mark.parametrize("receiver_kind", ["subclass", "unbound"])
def test_gate_admitted_rejects_foreign_verdict_receiver(
    receiver_kind: str,
) -> None:
    """Only native conjunctive receipts expose public admission decisions."""
    native = combine_admission(
        _source_evidence("reference"), _behavior_evidence()
    )

    class ForeignGateEvidence(TransformAdmissionEvidence):
        pass

    foreign = object.__new__(ForeignGateEvidence)
    for field in TransformAdmissionEvidence.__slots__:
        slot = cast(
            "MemberDescriptorType", TransformAdmissionEvidence.__dict__[field]
        )
        slot.__set__(foreign, slot.__get__(native, TransformAdmissionEvidence))
    if receiver_kind == "subclass":
        with pytest.raises(
            AdmissionError, match="exact TransformAdmissionEvidence"
        ):
            _ = foreign.admitted
    else:
        getter = cast(
            "property", TransformAdmissionEvidence.__dict__["admitted"]
        ).fget
        assert getter is not None
        with pytest.raises(
            AdmissionError, match="exact TransformAdmissionEvidence"
        ):
            _ = getter(object())


@pytest.mark.parametrize(
    ("family", "invalid_field"),
    [
        ("source", "eligible_anchor_files"),
        ("behavior", "matched_identity_probes"),
    ],
)
@pytest.mark.parametrize("entrypoint", ["combine", "require", "admitted"])
def test_gate_retains_typed_policy_failure_after_late_exception_alias(
    monkeypatch: pytest.MonkeyPatch,
    family: str,
    invalid_field: str,
    entrypoint: str,
) -> None:
    """Late error aliases cannot leak raw invalid source/behavior receipts."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence()
    valid = source if family == "source" else behavior
    owner = type(valid)
    forged = object.__new__(owner)
    for field in owner.__slots__:
        slot = cast("MemberDescriptorType", owner.__dict__[field])
        slot.__set__(
            forged,
            -1 if field == invalid_field else slot.__get__(valid, owner),
        )
    if family == "source":
        source = cast("TreeAdmissionEvidence", forged)
    else:
        behavior = cast("BehaviorEvidence", forged)

    alias = (
        "AdmissionPolicyError" if family == "source" else "BehaviorPolicyError"
    )
    caught = False
    with monkeypatch.context() as patch:
        patch.setattr(gate_module, alias, LookupError)
        try:
            if entrypoint == "combine":
                _ = combine_admission(source, behavior)
            elif entrypoint == "require":
                _ = require_transform_admission(source, behavior)
            else:
                gate = object.__new__(TransformAdmissionEvidence)
                for field, value in {
                    "source": source,
                    "behavior": behavior,
                    "reasons": (),
                }.items():
                    slot = cast(
                        "MemberDescriptorType",
                        TransformAdmissionEvidence.__dict__[field],
                    )
                    slot.__set__(gate, value)
                _ = gate.admitted
        except AdmissionError as error:
            caught = "evidence is invalid" in str(error)
    assert caught, (
        "late policy error alias leaked an unwrapped validation failure"
    )


@pytest.mark.parametrize("entrypoint", ["source", "behavior", "admitted"])
def test_gate_retains_typed_incomplete_receipt_after_late_attribute_error_alias(
    monkeypatch: pytest.MonkeyPatch, entrypoint: str
) -> None:
    """A consumer cannot disable native missing-slot error handling."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence()
    gate = object.__new__(TransformAdmissionEvidence)
    if entrypoint == "source":
        source = cast("TreeAdmissionEvidence", object.__new__(type(source)))
    elif entrypoint == "behavior":
        behavior = cast("BehaviorEvidence", object.__new__(type(behavior)))
    native_attribute_error = builtins.AttributeError
    caught: AdmissionError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "AttributeError", RuntimeError)
        try:
            if entrypoint == "admitted":
                _ = gate.admitted
            else:
                _ = combine_admission(source, behavior)
        except AdmissionError as error:
            caught = error
        finally:
            builtins.__dict__["AttributeError"] = native_attribute_error
    assert type(caught) is AdmissionError, caught
    assert "incomplete" in str(caught) or "invalid" in str(caught)


@pytest.mark.parametrize(
    "alias",
    ["TreeAdmissionEvidence", "BehaviorEvidence", "TransformAdmissionEvidence"],
)
@pytest.mark.parametrize("candidate", ["reference", "unrelated"])
def test_gate_preserves_native_receipts_after_public_class_alias(
    monkeypatch: pytest.MonkeyPatch, alias: str, candidate: str
) -> None:
    """Late imported/public aliases cannot change conjunctive authority."""
    source = _source_evidence(candidate)
    behavior = _behavior_evidence()
    expected = combine_admission(source, behavior)
    with monkeypatch.context() as patched:
        patched.setattr(gate_module, alias, dict)
        actual = combine_admission(source, behavior)
        assert type(actual) is TransformAdmissionEvidence
        assert actual == expected
        assert actual.admitted is (candidate == "reference")
        direct = TransformAdmissionEvidence(source, behavior, expected.reasons)
        assert direct == expected
        if candidate == "reference":
            assert require_transform_admission(source, behavior).admitted
        else:
            with pytest.raises(AdmissionError, match="source lineage"):
                _ = require_transform_admission(source, behavior)


@pytest.mark.parametrize("alias", [object, RuntimeError])
@pytest.mark.parametrize(
    "entrypoint",
    ["foreign-source", "foreign-behavior", "denied", "forged", "incomplete"],
)
def test_gate_retains_native_rejection_after_public_error_alias(
    monkeypatch: pytest.MonkeyPatch, alias: type[object], entrypoint: str
) -> None:
    """Native gate errors must not resolve a consumer-rebound error class."""
    source = _source_evidence("reference")
    behavior = _behavior_evidence()
    with monkeypatch.context() as patched:
        patched.setattr(gate_module, "AdmissionError", alias)
        if entrypoint == "foreign-source":
            with pytest.raises(AdmissionError):
                _ = combine_admission(
                    cast("TreeAdmissionEvidence", object()), behavior
                )
        elif entrypoint == "foreign-behavior":
            with pytest.raises(AdmissionError):
                _ = combine_admission(
                    source, cast("BehaviorEvidence", object())
                )
        elif entrypoint == "denied":
            with pytest.raises(AdmissionError):
                _ = require_transform_admission(
                    _source_evidence("unrelated"), behavior
                )
        elif entrypoint == "forged":
            with pytest.raises(AdmissionError):
                _ = TransformAdmissionEvidence(source, behavior, ("forged",))
        else:
            with pytest.raises(AdmissionError):
                _ = object.__new__(TransformAdmissionEvidence).admitted
