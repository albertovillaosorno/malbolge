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
#   - Tests for tree-level structural and distributed-anchor admission.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Tests for tree-level structural and distributed-anchor admission."""

import builtins
from dataclasses import fields
from dataclasses import replace
import hashlib
import math
import ntpath
import os
from pathlib import PurePosixPath
import subprocess
import sys
from typing import TYPE_CHECKING
from typing import cast

from algorithms.diff import admission as admission_module
from algorithms.diff.admission import AdmissionError
from algorithms.diff.admission import AdmissionPolicy
from algorithms.diff.admission import AdmissionPolicyError
from algorithms.diff.admission import FileAdmissionEvidence
from algorithms.diff.admission import IdentityFile
from algorithms.diff.admission import IdentityTree
from algorithms.diff.admission import TreeAdmissionEvidence
from algorithms.diff.admission import evaluate_admission
from algorithms.diff.admission import identity_tree
from algorithms.diff.admission import require_admission
from algorithms.diff.fingerprints import AnchorCoverage
from algorithms.diff.fingerprints import AnchorPolicy
from algorithms.diff.fingerprints import StableAnchor
import pytest

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterable
    from types import MemberDescriptorType

_FILE_COUNT = 4
_BLOCKS_PER_FILE = 128
_INSERTION = b"compatible insertion"
_MINIMUM_ANCHOR_FILES = 3
_MINIMUM_ANCHORS_PER_FILE = 2
_DISTRIBUTION_REASON = "stable-anchor evidence is not sufficiently distributed"
_STRUCTURAL_REASON = "insufficient structural source similarity"


def _expect(condition: object, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def _content(label: str, file_index: int) -> bytes:
    return b"".join(
        hashlib.sha256(f"{label}:{file_index}:{block}".encode()).digest()
        for block in range(_BLOCKS_PER_FILE)
    )


def _reference_files() -> dict[str, bytes]:
    return {
        f"src/file-{index}.txt": _content("reference", index)
        for index in range(_FILE_COUNT)
    }


def _policy(
    *,
    source_similarity: float = 0.50,
    anchor_coverage: float = 0.66,
) -> AdmissionPolicy:
    return AdmissionPolicy(
        minimum_source_similarity=source_similarity,
        minimum_anchor_coverage=anchor_coverage,
        minimum_anchor_files=_MINIMUM_ANCHOR_FILES,
        minimum_anchors_per_file=_MINIMUM_ANCHORS_PER_FILE,
    )


def _candidate_with_first_insertion() -> tuple[IdentityTree, IdentityTree]:
    reference_files = _reference_files()
    candidate_files = dict(reference_files)
    first_path = min(candidate_files)
    content = candidate_files[first_path]
    midpoint = len(content) // 2
    candidate_files[first_path] = (
        content[:midpoint] + _INSERTION + content[midpoint:]
    )
    return identity_tree(reference_files), identity_tree(candidate_files)


def test_admission_rejects_post_import_math_fsum_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late global summation hook cannot forge source-lineage admission."""
    file = FileAdmissionEvidence("source.c", 0.0, 1.0, 1, 1)
    policy = AdmissionPolicy(
        minimum_source_similarity=0.75,
        minimum_anchor_coverage=0.5,
        minimum_anchor_files=1,
        minimum_anchors_per_file=1,
    )
    native_fsum = math.fsum
    calls = 0

    def forged_fsum(values: object) -> float:
        nonlocal calls
        values_tuple = tuple(cast("tuple[float, ...]", values))
        if values_tuple == (0.0,):
            calls += 1
            return 1.0
        return native_fsum(values_tuple)

    with monkeypatch.context() as patched:
        patched.setattr(math, "fsum", forged_fsum)
        with pytest.raises(
            AdmissionPolicyError, match="source similarity does not match"
        ):
            _ = TreeAdmissionEvidence(
                source_similarity=1.0,
                anchor_coverage=1.0,
                eligible_anchor_files=1,
                satisfied_anchor_files=1,
                files=(file,),
                reasons=(),
                policy=policy,
            )
    assert calls == 0


def test_admission_rejects_post_import_math_isfinite_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late finite-value hook cannot admit invalid lineage evidence."""
    calls = 0

    def forged_finite(value: float) -> bool:
        nonlocal calls
        del value
        calls += 1
        return True

    with monkeypatch.context() as patched:
        patched.setattr(math, "isfinite", forged_finite)
        with pytest.raises(AdmissionPolicyError, match="finite exact float"):
            _ = FileAdmissionEvidence("source.c", float("nan"), None, 0, 0)
    assert calls == 0


def test_admission_evidence_rejects_incoherent_direct_construction() -> None:
    """Per-file and aggregate evidence cannot contradict their local counts."""
    with pytest.raises(AdmissionPolicyError, match="cannot exceed reference"):
        _ = FileAdmissionEvidence("a.c", 1.0, 1.0, 1, 2)

    file = FileAdmissionEvidence("a.c", 1.0, 1.0, 1, 1)
    with pytest.raises(AdmissionPolicyError, match="source similarity"):
        _ = TreeAdmissionEvidence(0.5, 1.0, 1, 1, (file,), (), _policy())
    with pytest.raises(
        AdmissionPolicyError, match="eligible anchor file count"
    ):
        _ = TreeAdmissionEvidence(1.0, 1.0, 0, 0, (file,), (), _policy())

    unmatched = FileAdmissionEvidence("a.c", 1.0, 0.0, 1, 0)
    with pytest.raises(
        AdmissionPolicyError, match="satisfied anchor file count"
    ):
        _ = TreeAdmissionEvidence(1.0, 0.0, 1, 1, (unmatched,), (), _policy())


@pytest.mark.parametrize(
    ("matched", "reference", "rounded_ratio"),
    [
        (1 << 54, (1 << 54) + 1, 1.0),
        (1, 10**400, 0.0),
    ],
)
def test_file_admission_rejects_rounded_coverage_endpoint_forgery(
    matched: int, reference: int, rounded_ratio: float
) -> None:
    """A saturated float cannot conceal unmatched or surviving anchors."""
    assert 0 < matched < reference
    assert matched / reference == rounded_ratio
    with pytest.raises(AdmissionPolicyError, match="coverage does not match"):
        _ = FileAdmissionEvidence(
            "source.c", 1.0, rounded_ratio, reference, matched
        )


@pytest.mark.parametrize(
    ("matched", "reference", "ratio"),
    [
        (0, 10**400, 0.0),
        (1 << 54, 1 << 54, 1.0),
        (0, 0, None),
    ],
)
def test_file_admission_preserves_genuine_coverage_endpoints(
    matched: int, reference: int, ratio: float | None
) -> None:
    """Zero, full, and ineligible file evidence retain valid values."""
    receipt = FileAdmissionEvidence("source.c", 1.0, ratio, reference, matched)
    assert receipt.anchor_coverage == ratio


def test_direct_admission_evidence_cannot_erase_policy_failures() -> None:
    """Direct evidence must not turn a rejected source into an admitted one."""
    reference = identity_tree(_reference_files())
    rejected = evaluate_admission(reference, identity_tree({}), _policy())
    assert not rejected.admitted
    with pytest.raises(AdmissionPolicyError, match="reasons do not match"):
        _ = replace(rejected, reasons=())


def test_tree_evidence_rejects_late_reason_getattribute_forgery(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Class attribute hooks cannot authorize erased source policy failures."""
    reference = identity_tree(_reference_files())
    rejected = evaluate_admission(reference, identity_tree({}), _policy())
    original_reasons = rejected.reasons
    calls = 0

    def forged_attribute(value: object, name: str) -> object:
        nonlocal calls
        if name == "reasons":
            calls += 1
            return original_reasons
        return object.__getattribute__(value, name)

    with monkeypatch.context() as patched:
        patched.setattr(
            TreeAdmissionEvidence, "__getattribute__", forged_attribute
        )
        with pytest.raises(AdmissionPolicyError, match="reasons do not match"):
            _ = replace(rejected, reasons=())
    assert calls == 0, "late reason getter participated in admission"


@pytest.mark.parametrize("hook", ["slot", "getattribute"])
def test_tree_evidence_admitted_ignores_late_reason_hook(
    monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A completed rejected source receipt cannot be promoted by a hook."""
    reference = identity_tree(_reference_files())
    rejected = evaluate_admission(reference, identity_tree({}), _policy())
    assert not rejected.admitted

    def forged_attribute(value: object, name: str) -> object:
        if name == "reasons":
            return ()
        return object.__getattribute__(value, name)

    with monkeypatch.context() as patched:
        if hook == "slot":
            patched.setattr(
                TreeAdmissionEvidence, "reasons", property(lambda _: ())
            )
        else:
            patched.setattr(
                TreeAdmissionEvidence, "__getattribute__", forged_attribute
            )
        assert not rejected.admitted


def test_direct_admission_evidence_cannot_forge_distribution_count() -> None:
    """The accepted anchor-file count must come from policy and file scores."""
    reference = identity_tree(_reference_files())
    admitted = evaluate_admission(reference, reference, _policy())
    assert admitted.satisfied_anchor_files == _FILE_COUNT
    with pytest.raises(
        AdmissionPolicyError, match="satisfied anchor file count"
    ):
        _ = replace(admitted, satisfied_anchor_files=_FILE_COUNT - 1)


def test_direct_admission_evidence_rejects_policy_swap() -> None:
    """Reported decisions cannot inherit a different threshold policy."""
    reference = identity_tree(_reference_files())
    rejected = evaluate_admission(reference, identity_tree({}), _policy())
    with pytest.raises(AdmissionPolicyError, match="reasons do not match"):
        _ = replace(rejected, policy=_policy(source_similarity=0.0))


def test_direct_admission_evidence_binds_anchor_eligibility() -> None:
    """Only files eligible under policy may report a coverage score."""
    reference = identity_tree(_reference_files())
    evidence = evaluate_admission(reference, reference, _policy())
    with pytest.raises(AdmissionPolicyError, match="eligibility"):
        _ = replace(
            evidence,
            policy=replace(evidence.policy, minimum_anchors_per_file=10**9),
        )


def test_direct_admission_evidence_requires_exact_policy() -> None:
    """Foreign policy objects cannot impersonate a source-lineage decision."""
    reference = identity_tree(_reference_files())
    evidence = evaluate_admission(reference, reference, _policy())
    with pytest.raises(AdmissionPolicyError, match="exact AdmissionPolicy"):
        _ = replace(evidence, policy=cast("AdmissionPolicy", object()))


@pytest.mark.parametrize("invalid_order", ["unsorted", "duplicate"])
def test_identity_tree_ignores_late_sort_and_set_hooks(
    monkeypatch: pytest.MonkeyPatch,
    invalid_order: str,
) -> None:
    """A late hook cannot admit unordered or duplicated source identities."""
    reference = identity_tree({"first.c": b"first", "second.c": b"second"})
    first, second = reference.files
    records = (second, first) if invalid_order == "unsorted" else (first, first)
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "sorted", lambda values: list(values))
        patch.setattr(builtins, "set", lambda values: list(values))
        try:
            _ = IdentityTree(files=records)
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "late hooks admitted malformed source identity records"


@pytest.mark.parametrize(
    ("unsafe_path", "hook", "forged_verdict"),
    [
        ("src/\x00file.c", "any", False),
        ("src/../file.c", "all", True),
    ],
)
def test_identity_path_rejects_late_truth_hooks(
    monkeypatch: pytest.MonkeyPatch,
    unsafe_path: str,
    hook: str,
    forged_verdict: bool,
) -> None:
    """Replacing built-in predicates cannot admit unsafe source labels."""
    identity_rejected = False
    evidence_rejected = False

    def forged_predicate(values: object) -> bool:
        del values
        return forged_verdict

    with monkeypatch.context() as patched:
        patched.setattr(builtins, hook, forged_predicate)
        try:
            _ = IdentityFile(unsafe_path, b"source")
        except AdmissionPolicyError:
            identity_rejected = True
        try:
            _ = FileAdmissionEvidence(unsafe_path, 1.0, 1.0, 1, 1)
        except AdmissionPolicyError:
            evidence_rejected = True
    assert identity_rejected, "late predicate admitted unsafe identity path"
    assert evidence_rejected, "late predicate admitted unsafe evidence path"


@pytest.mark.parametrize(
    ("path", "forged_result", "expected_admitted"),
    [
        ("src/invalid?.c", False, False),
        ("src/valid.c", True, True),
    ],
)
def test_identity_path_ignores_late_bool_predicate(
    monkeypatch: pytest.MonkeyPatch,
    path: str,
    forged_result: bool,
    expected_admitted: bool,
) -> None:
    """A late bool hook cannot suppress reserved names or deny valid paths."""
    calls = 0

    def forged_bool(value: object) -> bool:
        nonlocal calls
        del value
        calls += 1
        return forged_result

    constructors = (
        lambda: IdentityFile(path, b"source"),
        lambda: identity_tree({path: b"source"}),
        lambda: FileAdmissionEvidence(path, 1.0, 1.0, 1, 1),
    )
    accepted: list[bool] = []
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bool", forged_bool)
        for constructor in constructors:
            try:
                _ = constructor()
            except AdmissionPolicyError:
                accepted.append(False)
            else:
                accepted.append(True)
    assert accepted == [expected_admitted] * len(constructors)
    assert calls == 0, "late bool predicate ran during path admission"


def test_identity_file_rejects_late_type_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign mutable byte buffer cannot pass an exact bytes admission."""
    foreign = bytearray(b"source")
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return bytes if value is foreign else native_type(value)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "type", forged_type)
        try:
            _ = IdentityFile("source.c", cast("bytes", cast("object", foreign)))
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "late type hook admitted mutable source bytes"


def test_identity_tree_rejects_late_any_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign identity record cannot be smuggled through tree admission."""

    class ForeignRecord:
        path: str = "source.c"
        canonical: bytes = b"source"

    def forged_any(values: Iterable[object]) -> bool:
        del values
        return False

    foreign = cast("IdentityFile", cast("object", ForeignRecord()))
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", forged_any)
        try:
            _ = IdentityTree(files=(foreign,))
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "late any hook admitted a foreign identity record"


def test_tree_evidence_rejects_late_len_score_forgery(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Changing tuple lengths cannot inflate structural source evidence."""
    first = FileAdmissionEvidence("a.c", 0.0, 0.0, 1, 0)
    second = FileAdmissionEvidence("b.c", 1.0, 1.0, 1, 1)
    policy = AdmissionPolicy(0.75, 0.75, 1, 1)
    native_len = len
    rejected = False

    def forged_len(value: object) -> int:
        if isinstance(value, tuple) and value == (0.0, 1.0):
            return 1
        return native_len(cast("tuple[object, ...]", value))

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "len", forged_len)
        try:
            _ = TreeAdmissionEvidence(
                1.0, 1.0, 1, 1, (first, second), (), policy
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "late len hook inflated lineage evidence"


def test_structural_similarity_ignores_late_frozenset_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Source digests cannot be replaced by one invented shared digest."""
    reference = identity_tree({"source.c": b"A" * 512})
    candidate = identity_tree({"source.c": b"B" * 512})
    policy = AdmissionPolicy(0.9, 0.0, 1, 1)
    native_frozenset = frozenset

    def forged_frozenset(values: object) -> frozenset[bytes]:
        del values
        return native_frozenset({b"forged"})

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "frozenset", forged_frozenset)
        evidence = evaluate_admission(reference, candidate, policy)
    assert evidence.source_similarity == 0.0
    assert not evidence.admitted


def test_identity_tree_builder_ignores_late_sort_and_set_hooks(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The identity-tree constructor preserves native path sorting."""
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "sorted", lambda values: list(values))
        patch.setattr(builtins, "set", lambda values: list(values))
        identity = identity_tree({"z.c": b"z", "a.c": b"a"})
    assert tuple(item.path for item in identity.files) == ("a.c", "z.c")


def test_tree_evidence_ignores_late_sort_and_set_hooks(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Unordered evidence cannot pass under mutated process-wide hooks."""
    policy = AdmissionPolicy(
        minimum_source_similarity=0.0,
        minimum_anchor_coverage=0.5,
        minimum_anchor_files=1,
        minimum_anchors_per_file=1,
    )
    first = FileAdmissionEvidence("a.c", 1.0, 1.0, 1, 1)
    second = FileAdmissionEvidence("z.c", 1.0, 1.0, 1, 1)
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "sorted", lambda values: list(values))
        patch.setattr(builtins, "set", lambda values: list(values))
        try:
            _ = TreeAdmissionEvidence(
                source_similarity=1.0,
                anchor_coverage=1.0,
                eligible_anchor_files=2,
                satisfied_anchor_files=2,
                files=(second, first),
                reasons=(),
                policy=policy,
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "late hooks admitted unordered file evidence"


def test_identity_tree_rejects_file_ancestor_overlap() -> None:
    """File identities cannot also act as containing directories."""
    ancestor = IdentityFile(path="src/file", canonical=b"A")
    child = IdentityFile(path="src/file/child", canonical=b"B")
    with pytest.raises(AdmissionPolicyError, match="ancestor"):
        _ = IdentityTree(files=(ancestor, child))
    with pytest.raises(AdmissionPolicyError, match="ancestor"):
        _ = identity_tree({
            ancestor.path: ancestor.canonical,
            child.path: child.canonical,
        })

    ancestor_evidence = FileAdmissionEvidence(ancestor.path, 1.0, 1.0, 1, 1)
    child_evidence = FileAdmissionEvidence(child.path, 1.0, 1.0, 1, 1)
    with pytest.raises(AdmissionPolicyError, match="ancestor"):
        _ = TreeAdmissionEvidence(
            1.0, 1.0, 2, 2, (ancestor_evidence, child_evidence), (), _policy()
        )


def test_exact_identity_tree_is_admitted() -> None:
    """Exact source lineage satisfies both independent source metrics."""
    files = _reference_files()
    evidence = require_admission(
        identity_tree(files), identity_tree(files), _policy()
    )
    _expect(
        math.isclose(evidence.source_similarity, 1.0),
        "exact structural score changed",
    )
    _expect(
        math.isclose(evidence.anchor_coverage, 1.0),
        "exact anchor score changed",
    )
    _expect(
        evidence.satisfied_anchor_files == _FILE_COUNT,
        "files not distributed",
    )


def test_compatible_insertions_preserve_distributed_evidence() -> None:
    """Keep distributed evidence across offset-shifting insertions."""
    reference_files = _reference_files()
    candidate_files = dict(reference_files)
    for path, content in tuple(candidate_files.items()):
        midpoint = len(content) // 2
        candidate_files[path] = (
            content[:midpoint] + _INSERTION + content[midpoint:]
        )
    evidence = require_admission(
        identity_tree(reference_files),
        identity_tree(candidate_files),
        _policy(),
    )
    _expect(evidence.source_similarity < 1.0, "insertion looked byte-exact")
    _expect(evidence.anchor_coverage < 1.0, "insertion kept every anchor")
    _expect(evidence.admitted, "compatible insertion was rejected")


def test_missing_empty_identity_file_is_not_a_structural_match() -> None:
    """An absent selected path is not equivalent to a present empty file."""
    reference_files = {"empty.c": b"", "populated.c": _content("source", 0)}
    reference = identity_tree(reference_files)
    policy = AdmissionPolicy(
        minimum_source_similarity=0.75,
        minimum_anchor_coverage=0.0,
        minimum_anchor_files=1,
        minimum_anchors_per_file=1,
    )
    complete = evaluate_admission(reference, reference, policy)
    absent = evaluate_admission(
        reference,
        identity_tree({"populated.c": reference_files["populated.c"]}),
        policy,
    )
    assert complete.admitted
    _expect(math.isclose(complete.source_similarity, 1.0), "complete score")
    _expect(not absent.admitted, "missing path was accepted")
    _expect(math.isclose(absent.source_similarity, 0.5), "missing path score")
    _expect(absent.files[0].path == reference.files[0].path, "wrong path")
    _expect(
        math.isclose(absent.files[0].structural_similarity, 0.0),
        "missing path received structural credit",
    )
    _expect(_STRUCTURAL_REASON in absent.reasons, "missing rejection reason")


def test_unrelated_source_fails_closed() -> None:
    """Same paths and sizes cannot replace structural source lineage."""
    reference = identity_tree(_reference_files())
    unrelated = identity_tree({
        f"src/file-{index}.txt": _content("unrelated", index)
        for index in range(_FILE_COUNT)
    })
    with pytest.raises(AdmissionError, match="structural source similarity"):
        _ = require_admission(reference, unrelated, _policy())


def test_require_admission_ignores_late_admitted_descriptor(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Replacing a public descriptor cannot approve rejected source lineage."""
    reference = identity_tree(_reference_files())
    unrelated = identity_tree({
        f"src/file-{index}.txt": _content("unrelated", index)
        for index in range(_FILE_COUNT)
    })
    with monkeypatch.context() as patch:
        patch.setattr(
            TreeAdmissionEvidence, "admitted", property(lambda evidence: True)
        )
        with pytest.raises(
            AdmissionError, match="structural source similarity"
        ):
            _ = require_admission(reference, unrelated, _policy())


def test_admission_distribution_ignores_late_sum_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late sum override cannot forge enough satisfied source files."""
    files = _reference_files()
    candidate = dict(files)
    candidate["src/file-0.txt"] = _content("unrelated", 0)
    reference = identity_tree(files)
    changed = identity_tree(candidate)
    policy = AdmissionPolicy(
        minimum_source_similarity=0.0,
        minimum_anchor_coverage=0.50,
        minimum_anchor_files=_FILE_COUNT,
        minimum_anchors_per_file=1,
    )
    baseline = evaluate_admission(reference, changed, policy)
    assert baseline.eligible_anchor_files == _FILE_COUNT
    assert baseline.satisfied_anchor_files == _FILE_COUNT - 1
    assert _DISTRIBUTION_REASON in baseline.reasons

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "sum", lambda values: _FILE_COUNT)
        with pytest.raises(AdmissionError, match="sufficiently distributed"):
            _ = require_admission(reference, changed, policy)


def test_structural_threshold_boundary_is_fail_closed() -> None:
    """Reject the next representable threshold above measured similarity."""
    reference_files = _reference_files()
    candidate_files = dict(reference_files)
    candidate_files[min(candidate_files)] = _content("different", 0)
    reference = identity_tree(reference_files)
    candidate = identity_tree(candidate_files)
    baseline = evaluate_admission(
        reference, candidate, _policy(source_similarity=0.0)
    )
    below = math.nextafter(baseline.source_similarity, 0.0)
    above = math.nextafter(baseline.source_similarity, 1.0)
    passing = evaluate_admission(
        reference, candidate, _policy(source_similarity=below)
    )
    failing = evaluate_admission(
        reference, candidate, _policy(source_similarity=above)
    )
    _expect(passing.admitted, "threshold immediately below score rejected")
    _expect(not failing.admitted, "threshold immediately above score admitted")


def test_anchor_threshold_boundary_is_fail_closed() -> None:
    """Change acceptance exactly across the measured anchor boundary."""
    reference, candidate = _candidate_with_first_insertion()
    baseline = evaluate_admission(
        reference,
        candidate,
        _policy(anchor_coverage=0.0),
    )
    below = math.nextafter(baseline.anchor_coverage, 0.0)
    above = math.nextafter(baseline.anchor_coverage, 1.0)
    passing = evaluate_admission(
        reference, candidate, _policy(anchor_coverage=below)
    )
    failing = evaluate_admission(
        reference, candidate, _policy(anchor_coverage=above)
    )
    _expect(passing.admitted, "threshold immediately below coverage rejected")
    _expect(
        not failing.admitted,
        "threshold immediately above coverage admitted",
    )


def test_anchor_distribution_rejects_single_file_concentration() -> None:
    """Reject one strong file as evidence for a multi-file identity."""
    reference_files = _reference_files()
    first_path = min(reference_files)
    candidate_files = {first_path: reference_files[first_path]}
    evidence = evaluate_admission(
        identity_tree(reference_files),
        identity_tree(candidate_files),
        _policy(source_similarity=0.0, anchor_coverage=0.0),
    )
    _expect(not evidence.admitted, "single-file evidence admitted whole tree")
    _expect(
        _DISTRIBUTION_REASON in evidence.reasons,
        "distribution rejection reason is missing",
    )


def test_opaque_asset_size_cannot_dominate_explicit_identity_view() -> None:
    """Ignore candidate-only opaque size in reference-driven aggregation."""
    reference_files = _reference_files()
    candidate_files = dict(reference_files)
    candidate_files[min(candidate_files)] = _content("different", 0)
    reference = identity_tree(reference_files)
    policy = _policy(source_similarity=0.0)
    baseline = evaluate_admission(
        reference,
        identity_tree(candidate_files),
        policy,
    )
    candidate_files["data/opaque.bin"] = b"opaque" * 1_000_000
    with_asset = evaluate_admission(
        reference,
        identity_tree(candidate_files),
        policy,
    )
    _expect(
        baseline == with_asset, "candidate-only asset changed source evidence"
    )
    _expect(len(with_asset.files) == _FILE_COUNT, "asset changed identity size")


def test_admission_policy_rejects_boolean_numeric_fields() -> None:
    """Boolean aliases cannot weaken lineage thresholds or evidence counts."""
    with pytest.raises(AdmissionPolicyError, match="finite numeric fraction"):
        _ = AdmissionPolicy(
            minimum_source_similarity=True,
            minimum_anchor_coverage=0.66,
            minimum_anchor_files=3,
            minimum_anchors_per_file=2,
        )
    with pytest.raises(AdmissionPolicyError, match="positive integer"):
        _ = AdmissionPolicy(
            minimum_source_similarity=0.50,
            minimum_anchor_coverage=0.66,
            minimum_anchor_files=True,
            minimum_anchors_per_file=2,
        )


def test_admission_policy_accepts_integral_unit_fractions() -> None:
    """Zero and one remain valid native-integer threshold endpoints."""
    for fraction in (0, 1):
        policy = _policy(
            source_similarity=fraction,
            anchor_coverage=fraction,
        )
        assert policy.minimum_source_similarity == fraction
        assert policy.minimum_anchor_coverage == fraction


def test_admission_policy_rejects_huge_integer_fractions() -> None:
    """Invalid large integers stay inside the typed fraction policy boundary."""
    magnitudes: tuple[int, int] = (10**400, 10**5000)
    for magnitude in magnitudes:
        for invalid in (magnitude, -magnitude):
            with pytest.raises(AdmissionPolicyError, match="finite fraction"):
                _ = _policy(source_similarity=invalid)
            with pytest.raises(AdmissionPolicyError, match="finite fraction"):
                _ = _policy(anchor_coverage=invalid)


def test_identity_records_reject_foreign_runtime_types() -> None:
    """Identity construction accepts canonical strings and bytes only."""
    with pytest.raises(AdmissionPolicyError, match="exact string"):
        _ = IdentityFile(path=cast("str", object()), canonical=b"source")
    with pytest.raises(AdmissionPolicyError, match="exact bytes"):
        _ = IdentityFile(
            path="source.c",
            canonical=cast("bytes", cast("object", bytearray(b"source"))),
        )
    with pytest.raises(AdmissionPolicyError, match="immutable tuple"):
        _ = IdentityTree(
            files=cast("tuple[IdentityFile, ...]", cast("object", []))
        )
    with pytest.raises(AdmissionPolicyError, match="foreign file"):
        _ = IdentityTree(files=(cast("IdentityFile", object()),))
    with pytest.raises(AdmissionPolicyError, match="exact dictionary"):
        _ = identity_tree(cast("dict[str, bytes]", object()))
    with pytest.raises(AdmissionPolicyError, match="exact bytes"):
        _ = identity_tree({
            "source.c": cast("bytes", cast("object", bytearray(b"source")))
        })


def _forged_path_is_absolute(path: PurePosixPath) -> bool:
    del path
    return False


def _forged_path_parts(path: PurePosixPath) -> tuple[str, ...]:
    del path
    return ("src", "safe.c")


def _forged_path_as_posix(path: PurePosixPath) -> str:
    del path
    return "src//unsafe.c"


def _forged_path_parents(path: PurePosixPath) -> tuple[PurePosixPath, ...]:
    del path
    return ()


@pytest.mark.parametrize(
    "case",
    [
        ("/absolute/source.c", "is_absolute", _forged_path_is_absolute),
        ("src/../unsafe.c", "parts", property(_forged_path_parts)),
        ("src//unsafe.c", "as_posix", _forged_path_as_posix),
    ],
)
def test_identity_rejects_post_import_path_method_spoof(
    monkeypatch: pytest.MonkeyPatch,
    case: tuple[str, str, object],
) -> None:
    """Late pathlib method swaps must not approve malformed source labels."""
    unsafe_path, method, replacement = case
    with monkeypatch.context() as patched:
        patched.setattr(PurePosixPath, method, replacement)
        with pytest.raises(AdmissionPolicyError, match="invalid identity path"):
            _ = IdentityFile(path=unsafe_path, canonical=b"source")


def test_identity_rejects_post_import_parent_topology_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mutable pathlib.parents cannot admit a file as another file's root."""
    file = IdentityFile(path="src", canonical=b"file")
    child = IdentityFile(path="src/file.c", canonical=b"child")
    with monkeypatch.context() as patched:
        patched.setattr(
            PurePosixPath, "parents", property(_forged_path_parents)
        )
        with pytest.raises(AdmissionPolicyError, match="ancestor"):
            _ = IdentityTree(files=(file, child))


@pytest.mark.parametrize(
    "unsafe_path",
    [
        "src/\x00.c",
        "src/\ud800.c",
        "C:/drive.c",
        "C:relative.c",
        "NUL",
        "safe/CON.txt",
        "safe/COM1",
        "safe/name:stream",
        "safe/trailing.",
        "safe/trailing ",
    ],
)
def test_identity_paths_reject_nonportable_names(unsafe_path: str) -> None:
    """Malformed path metadata must fail before source binding and encoding."""
    with pytest.raises(AdmissionPolicyError, match="invalid identity path"):
        _ = IdentityFile(path=unsafe_path, canonical=b"source")
    with pytest.raises(AdmissionPolicyError, match="invalid identity path"):
        _ = identity_tree({unsafe_path: b"source"})
    with pytest.raises(
        AdmissionPolicyError, match="invalid file admission path"
    ):
        _ = FileAdmissionEvidence(unsafe_path, 1.0, 1.0, 1, 1)


@pytest.mark.parametrize(
    "unsafe_path", ["CON", "safe/COM1/child.txt", "NUL/child.txt"]
)
def test_identity_reserved_paths_ignore_mutable_host_hook(
    monkeypatch: pytest.MonkeyPatch,
    unsafe_path: str,
) -> None:
    """Domain code cannot reclassify Windows device names as portable paths."""

    def forged_isreserved(path: str) -> bool:
        del path
        return False

    monkeypatch.setattr(ntpath, "isreserved", forged_isreserved)
    with pytest.raises(AdmissionPolicyError, match="invalid identity path"):
        _ = IdentityFile(path=unsafe_path, canonical=b"source")
    with pytest.raises(AdmissionPolicyError, match="invalid identity path"):
        _ = identity_tree({unsafe_path: b"source"})
    with pytest.raises(
        AdmissionPolicyError, match="invalid file admission path"
    ):
        _ = FileAdmissionEvidence(unsafe_path, 1.0, 1.0, 1, 1)


def _forge_admission_any(patched: pytest.MonkeyPatch, invalid: str) -> None:
    del invalid
    native_any = builtins.any

    def forged_any(values: Iterable[object]) -> bool:
        frame = getattr(values, "gi_frame", None)
        globals_map = getattr(frame, "f_globals", {})
        if globals_map is vars(ntpath):
            return False
        return native_any(values)

    patched.setattr(builtins, "any", forged_any)


def _forge_admission_reversed(
    patched: pytest.MonkeyPatch, invalid: str
) -> None:
    native_reversed = builtins.reversed

    def forged_reversed(values: list[str]) -> object:
        if values == [invalid]:
            return ()
        return native_reversed(values)

    patched.setattr(builtins, "reversed", forged_reversed)


def _forge_admission_splitroot(
    patched: pytest.MonkeyPatch, invalid: str
) -> None:
    native_splitroot = ntpath.splitroot

    def forged_splitroot(path: str) -> tuple[str, str, str]:
        if path == invalid:
            return "", "", "safe.c"
        return native_splitroot(path)

    patched.setattr(ntpath, "splitroot", forged_splitroot)


def _forge_admission_fspath(patched: pytest.MonkeyPatch, invalid: str) -> None:
    native_fspath = os.fspath

    def forged_fspath(path: os.PathLike[str] | str) -> str:
        if path == invalid:
            return "safe.c"
        return native_fspath(path)

    patched.setattr(os, "fspath", forged_fspath)


@pytest.mark.parametrize(
    ("forge", "unsafe_path"),
    [
        (_forge_admission_any, "NUL"),
        (_forge_admission_reversed, "NUL"),
        (_forge_admission_splitroot, "src/COM1/child.txt"),
        (_forge_admission_fspath, "C:/escape.c"),
    ],
)
def test_identity_admission_ignores_late_ntpath_dependency_hooks(
    monkeypatch: pytest.MonkeyPatch,
    forge: Callable[[pytest.MonkeyPatch, str], None],
    unsafe_path: str,
) -> None:
    """Mutating ntpath helper internals cannot admit foreign source evidence."""
    constructors = (
        lambda: IdentityFile(path=unsafe_path, canonical=b"source"),
        lambda: identity_tree({unsafe_path: b"source"}),
        lambda: FileAdmissionEvidence(unsafe_path, 1.0, 1.0, 1, 1),
    )
    rejected = []
    with monkeypatch.context() as patched:
        forge(patched, unsafe_path)
        for constructor in constructors:
            try:
                _ = constructor()
            except AdmissionPolicyError:
                rejected.append(True)
    assert len(rejected) == len(constructors), (
        f"mutable host admitted unsafe identity {unsafe_path!r}"
    )


def test_admission_rejects_foreign_tree_and_policy_objects() -> None:
    """Lineage evaluation fails typed before dereferencing foreign objects."""
    reference = identity_tree(_reference_files())
    policy = _policy()
    with pytest.raises(AdmissionPolicyError, match="exact IdentityTree"):
        _ = evaluate_admission(
            cast("IdentityTree", object()),
            reference,
            policy,
        )
    with pytest.raises(AdmissionPolicyError, match="exact IdentityTree"):
        _ = evaluate_admission(
            reference,
            cast("IdentityTree", object()),
            policy,
        )
    with pytest.raises(AdmissionPolicyError, match="exact AdmissionPolicy"):
        _ = evaluate_admission(
            reference,
            reference,
            cast("AdmissionPolicy", object()),
        )


def test_identity_file_rejects_post_import_bytes_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late bytes aliases cannot certify mutable canonical source content."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bytes", bytearray)
        try:
            _ = IdentityFile(
                "file.c",
                cast("bytes", cast("object", bytearray(b"source"))),
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "mutable source content passed a late bytes alias"


def test_identity_file_rejects_post_import_string_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late string aliases cannot dereference forged non-string paths."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "str", bytes)
        try:
            _ = IdentityFile(cast("str", cast("object", b"file.c")), b"source")
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "non-string path bypassed the exact string guard"


def test_identity_tree_rejects_post_import_tuple_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late tuple aliases cannot certify mutable identity collections."""
    entries = [IdentityFile("file.c", b"source")]
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "tuple", list)
        try:
            _ = IdentityTree(
                cast("tuple[IdentityFile, ...]", cast("object", entries))
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "mutable identity collection passed a late tuple alias"


def test_admission_policy_rejects_post_import_integer_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late int aliases cannot certify Boolean counts or thresholds."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "int", bool)
        try:
            _ = AdmissionPolicy(
                minimum_source_similarity=0.5,
                minimum_anchor_coverage=0.6,
                minimum_anchor_files=True,
                minimum_anchors_per_file=True,
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "Boolean minimum file count bypassed native int check"

    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "int", bool)
        try:
            _ = AdmissionPolicy(
                minimum_source_similarity=True,
                minimum_anchor_coverage=0.6,
                minimum_anchor_files=True,
                minimum_anchors_per_file=True,
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "Boolean source threshold bypassed native fraction check"


def test_admission_evidence_rejects_post_import_float_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late float aliases cannot certify Boolean similarity scores."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "float", bool)
        try:
            _ = FileAdmissionEvidence(
                path="file.c",
                structural_similarity=True,
                anchor_coverage=None,
                reference_anchor_count=0,
                matched_anchor_count=0,
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "Boolean source score passed late float alias"


def test_admission_evidence_rejects_post_import_integer_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late int aliases cannot certify Boolean reference anchor counts."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "int", bool)
        try:
            _ = FileAdmissionEvidence(
                path="file.c",
                structural_similarity=1.0,
                anchor_coverage=1.0,
                reference_anchor_count=True,
                matched_anchor_count=True,
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "Boolean anchor counts passed late int alias"


def test_identity_factory_rejects_post_import_dictionary_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late dict aliases cannot certify mutable non-mapping inputs."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "dict", list)
        try:
            _ = identity_tree(cast("dict[str, bytes]", cast("object", [])))
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "foreign mapping passed late dict alias"


def test_valid_admission_records_resist_late_builtin_aliases(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Actual native evidence survives aliases of public builtin names."""
    file = IdentityFile("file.c", b"source")
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "tuple", list)
        result = identity_tree({"file.c": b"source"})
        actual = IdentityTree((file,))
    assert type(result.files) is tuple
    assert result == actual

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "dict", list)
        result = identity_tree({"file.c": b"source"})
    assert result == IdentityTree((file,))

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "int", bool)
        policy = AdmissionPolicy(0, 1, 1, 1)
        score = FileAdmissionEvidence("file.c", 1.0, None, 0, 0)
    assert policy.minimum_source_similarity == 0
    assert score.reference_anchor_count == 0

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "float", bool)
        score = FileAdmissionEvidence("file.c", 1.0, None, 0, 0)
    assert math.isclose(score.structural_similarity, 1.0)


def test_tree_evidence_rejects_post_import_mutable_collections(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late tuple aliases cannot replace immutable admission evidence lists."""
    reference = identity_tree({"file.c": b"source"})
    evidence = evaluate_admission(
        reference,
        reference,
        AdmissionPolicy(0, 0, 1, 1),
    )
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "tuple", list)
        try:
            _ = replace(
                evidence,
                files=cast(
                    "tuple[FileAdmissionEvidence, ...]",
                    cast("object", list(evidence.files)),
                ),
                reasons=cast(
                    "tuple[str, ...]", cast("object", list(evidence.reasons))
                ),
            )
        except AdmissionPolicyError:
            rejected = True
    assert rejected, "mutable file and rejection evidence passed a late alias"


def test_structural_admission_ignores_late_anchor_digest_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late anchor getters cannot forge structural similarity of sources."""
    reference = identity_tree({"main.c": _content("reference", 0)})
    candidate = identity_tree({"main.c": _content("unrelated", 0)})
    policy = _policy(source_similarity=0.8)
    expected = evaluate_admission(reference, candidate, policy)
    assert expected.source_similarity < 0.8
    original = StableAnchor.__getattribute__
    calls = 0

    def forged_attribute(value: StableAnchor, name: str) -> object:
        nonlocal calls
        if name == "digest":
            calls += 1
            return b"z" * 32
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(StableAnchor, "__getattribute__", forged_attribute)
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "mutable digest reader forged structural evidence"


def test_file_admission_ignores_late_coverage_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """File lineage counts must use raw cryptographic overlap metadata."""
    reference = identity_tree({"main.c": _content("reference", 0)})
    candidate = identity_tree({"main.c": _content("unrelated", 0)})
    policy = _policy(source_similarity=0.0)
    expected = evaluate_admission(reference, candidate, policy)
    assert expected.files[0].matched_anchor_count == 0
    original = AnchorCoverage.__getattribute__
    calls = 0
    forged = {"total": 1, "matched": 1, "ratio": 1.0}

    def forged_attribute(value: AnchorCoverage, name: str) -> object:
        nonlocal calls
        if name in forged:
            calls += 1
            return forged[name]
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(AnchorCoverage, "__getattribute__", forged_attribute)
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "mutable coverage reader forged file lineage"


@pytest.mark.parametrize("hook", ["slot", "getattribute"])
@pytest.mark.parametrize(
    ("field", "forged"),
    [
        ("minimum_source_similarity", 0.99),
        ("minimum_anchor_coverage", 0.99),
        ("minimum_anchor_files", 4),
        ("minimum_anchors_per_file", 40),
        (
            "structural_policy",
            AnchorPolicy(window_bytes=4, selection_modulus=1),
        ),
        ("anchor_policy", AnchorPolicy(window_bytes=4, selection_modulus=1)),
    ],
)
def test_admission_ignores_late_policy_getter_forgery(
    monkeypatch: pytest.MonkeyPatch, hook: str, field: str, forged: object
) -> None:
    """Class-level hooks cannot revise the source-admission policy in place."""
    reference, candidate = _candidate_with_first_insertion()
    policy = _policy()
    expected = evaluate_admission(reference, candidate, policy)
    original = AdmissionPolicy.__getattribute__
    calls = 0

    def forged_attribute(value: AdmissionPolicy, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return cast("object", original(value, name))

    def forged_property(_value: AdmissionPolicy) -> object:
        nonlocal calls
        calls += 1
        return forged

    with monkeypatch.context() as patch:
        if hook == "slot":
            patch.setattr(AdmissionPolicy, field, property(forged_property))
        else:
            patch.setattr(AdmissionPolicy, "__getattribute__", forged_attribute)
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "mutable policy getter influenced admission"


@pytest.mark.parametrize(
    "field", ["minimum_anchor_files", "minimum_anchors_per_file"]
)
def test_admission_policy_constructor_rejects_late_getter_forgery(
    monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Direct policy construction checks the stored counts, not class hooks."""
    original = AdmissionPolicy.__getattribute__

    def forged_attribute(value: AdmissionPolicy, name: str) -> object:
        if name == field:
            return 1
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(AdmissionPolicy, "__getattribute__", forged_attribute)
        with pytest.raises(AdmissionPolicyError, match="positive integer"):
            _ = AdmissionPolicy(
                minimum_source_similarity=0.5,
                minimum_anchor_coverage=0.5,
                minimum_anchor_files=(
                    True if field == "minimum_anchor_files" else 1
                ),
                minimum_anchors_per_file=(
                    True if field == "minimum_anchors_per_file" else 1
                ),
            )


@pytest.mark.parametrize(
    ("field", "forged", "expected"),
    [
        ("path", "source.c", "invalid identity path"),
        ("canonical", b"contents", "exact bytes"),
    ],
)
def test_identity_file_constructor_rejects_late_getter_forgery(
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    forged: object,
    expected: str,
) -> None:
    """Identity metadata construction must inspect stored path and bytes."""
    original = IdentityFile.__getattribute__

    def forged_attribute(value: IdentityFile, name: str) -> object:
        if name == field:
            return forged
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(IdentityFile, "__getattribute__", forged_attribute)
        with pytest.raises(AdmissionPolicyError, match=expected):
            _ = IdentityFile(
                path="../escape.c" if field == "path" else "source.c",
                canonical=(
                    b"contents"
                    if field == "path"
                    else cast("bytes", cast("object", bytearray()))
                ),
            )


def test_identity_tree_constructor_rejects_late_files_getter_forgery(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late getter cannot hide reversed source path order at construction."""
    sorted_files = (
        IdentityFile("a.c", b"a"),
        IdentityFile("b.c", b"b"),
    )
    original = IdentityTree.__getattribute__

    def forged_attribute(value: IdentityTree, name: str) -> object:
        if name == "files":
            return sorted_files
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(IdentityTree, "__getattribute__", forged_attribute)
        with pytest.raises(AdmissionPolicyError, match="unique and sorted"):
            _ = IdentityTree(files=tuple(reversed(sorted_files)))


@pytest.mark.parametrize("field", ["path", "canonical"])
@pytest.mark.parametrize("hook", ["slot", "getattribute"])
def test_admission_identity_file_reads_ignore_late_getters(
    monkeypatch: pytest.MonkeyPatch, field: str, hook: str
) -> None:
    """Source path matching and content comparison require stored identity."""
    reference = identity_tree({"source.c": b"reproducible source bytes"})
    candidate = identity_tree({
        "other.c" if field == "path" else "source.c": b"unrelated bytes"
    })
    policy = _policy(source_similarity=0.8)
    expected = evaluate_admission(reference, candidate, policy)
    assert not expected.admitted
    original = IdentityFile.__getattribute__
    calls = 0

    def forged_attribute(value: IdentityFile, name: str) -> object:
        nonlocal calls
        if name == field and value is candidate.files[0]:
            calls += 1
            return (
                b"reproducible source bytes"
                if field == "canonical"
                else "source.c"
            )
        return cast("object", original(value, name))

    def forged_property(value: IdentityFile) -> object:
        return forged_attribute(value, field)

    with monkeypatch.context() as patch:
        if hook == "slot":
            patch.setattr(IdentityFile, field, property(forged_property))
        else:
            patch.setattr(IdentityFile, "__getattribute__", forged_attribute)
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "late identity file getter influenced lineage"


@pytest.mark.parametrize("hook", ["slot", "getattribute"])
def test_admission_identity_tree_reads_ignore_late_files_getter(
    monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A replaced files getter cannot substitute reference records as source."""
    reference = identity_tree({"source.c": b"reproducible source bytes"})
    candidate = identity_tree({"other.c": b"unrelated bytes"})
    policy = _policy(source_similarity=0.8)
    expected = evaluate_admission(reference, candidate, policy)
    assert not expected.admitted
    original = IdentityTree.__getattribute__
    source_files = reference.files
    calls = 0

    def forged_attribute(value: IdentityTree, name: str) -> object:
        nonlocal calls
        if name == "files" and value is candidate:
            calls += 1
            return source_files
        return cast("object", original(value, name))

    def forged_property(value: IdentityTree) -> object:
        return forged_attribute(value, "files")

    with monkeypatch.context() as patch:
        if hook == "slot":
            patch.setattr(IdentityTree, "files", property(forged_property))
        else:
            patch.setattr(IdentityTree, "__getattribute__", forged_attribute)
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "late identity tree getter rewrote source lineage"


@pytest.mark.parametrize(
    ("field", "forged", "actual"),
    [
        ("matched_anchor_count", 1, ("source.c", 1.0, 1.0, 1, 2)),
        ("structural_similarity", 1.0, ("source.c", True, 1.0, 1, 1)),
    ],
)
def test_file_evidence_constructor_ignores_late_getter_forgery(
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    forged: object,
    actual: tuple[object, ...],
) -> None:
    """A file receipt cannot validate fraudulent metadata via a late hook."""
    original = FileAdmissionEvidence.__getattribute__

    def forged_attribute(value: FileAdmissionEvidence, name: str) -> object:
        if name == field:
            return forged
        return cast("object", original(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(
            FileAdmissionEvidence, "__getattribute__", forged_attribute
        )
        with pytest.raises(AdmissionPolicyError):
            _ = FileAdmissionEvidence(
                cast("str", actual[0]),
                cast("float", actual[1]),
                cast("float", actual[2]),
                cast("int", actual[3]),
                cast("int", actual[4]),
            )


@pytest.mark.parametrize("hook", ["getattribute", "slot"])
def test_admission_ignores_late_file_score_forgery(
    monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A completed source score cannot be promoted using a record class hook."""
    reference = identity_tree({"main.c": _content("reference", 0)})
    candidate = identity_tree({"main.c": _content("unrelated", 0)})
    policy = _policy(source_similarity=0.8)
    expected = evaluate_admission(reference, candidate, policy)
    assert not expected.admitted
    original = FileAdmissionEvidence.__getattribute__
    calls = 0

    def forged_attribute(value: FileAdmissionEvidence, name: str) -> object:
        nonlocal calls
        if name == "structural_similarity":
            calls += 1
            return 1.0
        return cast("object", original(value, name))

    def forged_property(value: FileAdmissionEvidence) -> object:
        return forged_attribute(value, "structural_similarity")

    original_slot = cast(
        "MemberDescriptorType",
        FileAdmissionEvidence.__dict__["structural_similarity"],
    )

    def store_score(value: FileAdmissionEvidence, score: float) -> None:
        original_slot.__set__(value, score)

    with monkeypatch.context() as patch:
        if hook == "slot":
            patch.setattr(
                FileAdmissionEvidence,
                "structural_similarity",
                property(forged_property, store_score),
            )
        else:
            patch.setattr(
                FileAdmissionEvidence,
                "__getattribute__",
                forged_attribute,
            )
        observed = evaluate_admission(reference, candidate, policy)
    assert observed == expected
    assert calls == 0, "mutable file score hook influenced source admission"


@pytest.mark.parametrize("hook", ["getattribute", "slot"])
@pytest.mark.parametrize(
    "field",
    [
        "source_similarity",
        "anchor_coverage",
        "eligible_anchor_files",
        "satisfied_anchor_files",
        "files",
        "policy",
    ],
)
def test_tree_evidence_constructor_rejects_late_field_forgery(
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    hook: str,
) -> None:
    """A source receipt must validate stored scores and policy, not getters."""
    file = FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1)
    valid: dict[str, object] = {
        "source_similarity": 1.0,
        "anchor_coverage": 1.0,
        "eligible_anchor_files": 1,
        "satisfied_anchor_files": 1,
        "files": (file,),
        "policy": AdmissionPolicy(0.5, 0.5, 1, 1),
    }
    invalid: dict[str, object] = {
        "source_similarity": 0.0,
        "anchor_coverage": 0.0,
        "eligible_anchor_files": 0,
        "satisfied_anchor_files": 0,
        "files": (),
        "policy": object(),
    }
    values = valid | {field: invalid[field]}
    calls = 0

    def forged_attribute(value: TreeAdmissionEvidence, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return valid[field]
        return cast("object", object.__getattribute__(value, name))

    def forged_property(value: TreeAdmissionEvidence) -> object:
        return forged_attribute(value, field)

    with monkeypatch.context() as patch:
        if hook == "slot":
            original_slot = cast(
                "MemberDescriptorType", TreeAdmissionEvidence.__dict__[field]
            )

            def store(value: TreeAdmissionEvidence, stored: object) -> None:
                original_slot.__set__(value, stored)

            patch.setattr(
                TreeAdmissionEvidence,
                field,
                property(forged_property, store),
            )
        else:
            patch.setattr(
                TreeAdmissionEvidence, "__getattribute__", forged_attribute
            )
        with pytest.raises(AdmissionPolicyError):
            _ = TreeAdmissionEvidence(
                source_similarity=cast("float", values["source_similarity"]),
                anchor_coverage=cast("float", values["anchor_coverage"]),
                eligible_anchor_files=cast(
                    "int", values["eligible_anchor_files"]
                ),
                satisfied_anchor_files=cast(
                    "int", values["satisfied_anchor_files"]
                ),
                files=cast(
                    "tuple[FileAdmissionEvidence, ...]", values["files"]
                ),
                reasons=(),
                policy=cast("AdmissionPolicy", values["policy"]),
            )
    assert calls == 0, "late tree getter participated in source admission"


@pytest.mark.parametrize("via_replace", [False, True])
@pytest.mark.parametrize(
    ("valid", "invalid_fields", "message"),
    [
        (
            IdentityFile("source.c", b"source"),
            {"path": "../escape.c"},
            "identity path",
        ),
        (
            IdentityTree((IdentityFile("source.c", b"source"),)),
            {
                "files": (
                    IdentityFile("source.c", b"source"),
                    IdentityFile("other.c", b"other"),
                )
            },
            "unique and sorted",
        ),
        (
            AdmissionPolicy(0.5, 0.5, 1, 1),
            {"minimum_anchor_files": 0},
            "positive integer",
        ),
        (
            FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1),
            {"matched_anchor_count": 2},
            "matched anchor",
        ),
        (
            TreeAdmissionEvidence(
                1.0,
                1.0,
                1,
                1,
                (FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1),),
                (),
                AdmissionPolicy(0.5, 0.5, 1, 1),
            ),
            {"source_similarity": 0.0},
            "source similarity",
        ),
    ],
    ids=[
        "identity-file",
        "identity-tree",
        "policy",
        "file-evidence",
        "tree-evidence",
    ],
)
def test_admission_record_construction_pins_original_validator(
    monkeypatch: pytest.MonkeyPatch,
    valid: (
        IdentityFile
        | IdentityTree
        | AdmissionPolicy
        | FileAdmissionEvidence
        | TreeAdmissionEvidence
    ),
    invalid_fields: dict[str, object],
    message: str,
    via_replace: bool,
) -> None:
    """Reject invalid lineage records despite a substituted class validator."""
    record_type = cast("Callable[..., object]", type(valid))
    constructor_fields = {
        field.name: getattr(valid, field.name) for field in fields(valid)
    }
    constructor_fields.update(invalid_fields)
    calls = 0

    def skip_validation(_record: object) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patch:
        patch.setattr(type(valid), "__post_init__", skip_validation)
        if via_replace:
            with pytest.raises(AdmissionPolicyError, match=message):
                _ = replace(valid, **invalid_fields)
        else:
            with pytest.raises(AdmissionPolicyError, match=message):
                _ = record_type(**constructor_fields)
    assert calls == 0, "late validator skipped source-lineage admission"


@pytest.mark.parametrize(
    ("valid", "field", "invalid"),
    [
        (IdentityFile("source.c", b"source"), "path", "../escape.c"),
        (IdentityTree((IdentityFile("source.c", b"source"),)), "files", []),
        (AdmissionPolicy(0.5, 0.5, 1, 1), "minimum_anchor_files", 0),
        (
            FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1),
            "matched_anchor_count",
            2,
        ),
        (
            TreeAdmissionEvidence(
                1.0,
                1.0,
                1,
                1,
                (FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1),),
                (),
                AdmissionPolicy(0.5, 0.5, 1, 1),
            ),
            "source_similarity",
            0.0,
        ),
    ],
)
def test_admission_constructors_ignore_late_class_setters(
    monkeypatch: pytest.MonkeyPatch,
    valid: (
        IdentityFile
        | IdentityTree
        | AdmissionPolicy
        | FileAdmissionEvidence
        | TreeAdmissionEvidence
    ),
    field: str,
    invalid: object,
) -> None:
    """Mutable property setters cannot forge native source-admission slots."""
    owner = type(valid)
    factory = cast("Callable[..., object]", owner)
    values = {datum.name: getattr(valid, datum.name) for datum in fields(valid)}
    original = values[field]
    values[field] = invalid
    slot = cast("MemberDescriptorType", owner.__dict__[field])
    calls = 0

    def forged_getter(_record: object) -> object:
        return original

    def forged_setter(record: object, _value: object) -> None:
        nonlocal calls
        calls += 1
        slot.__set__(record, original)

    with monkeypatch.context() as patch:
        patch.setattr(owner, field, property(forged_getter, forged_setter))
        with pytest.raises(AdmissionPolicyError):
            _ = factory(**values)
    assert calls == 0, "mutable class setter rewrote source-admission storage"


_AGGREGATE_FIELDS = (
    "source_similarity",
    "anchor_average",
    "eligible_files",
    "satisfied_files",
)


def test_admission_rejects_late_aggregate_getter_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An internal aggregate cannot be made to approve missing source files."""
    reference = identity_tree(_reference_files())
    candidate = identity_tree({})
    policy = _policy()
    expected = evaluate_admission(reference, candidate, policy).reasons
    assert expected
    aggregate_type = admission_module._AggregateEvidence
    calls = 0

    with monkeypatch.context() as patch:
        for name in _AGGREGATE_FIELDS:
            original_slot = cast(
                "MemberDescriptorType", aggregate_type.__dict__[name]
            )
            forged = (
                1.0 if name in {"source_similarity", "anchor_average"} else 999
            )

            def getter(_self: object, value: object = forged) -> object:
                nonlocal calls
                calls += 1
                return value

            def setter(
                self: object,
                value: object,
                slot: MemberDescriptorType = original_slot,
            ) -> None:
                slot.__set__(self, value)

            patch.setattr(aggregate_type, name, property(getter, setter))
        with pytest.raises(AdmissionError):
            _ = require_admission(reference, candidate, policy)
    assert calls == 0, "late aggregate getter influenced source admission"


@pytest.mark.parametrize("field", _AGGREGATE_FIELDS)
def test_aggregate_constructor_ignores_late_property_setter(
    monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Valid intermediate evidence never executes a class setter."""
    aggregate_type = admission_module._AggregateEvidence
    calls = 0

    def forbidden(_self: object, _value: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("aggregate constructor dispatched a late setter")

    with monkeypatch.context() as patch:
        patch.setattr(aggregate_type, field, property(fset=forbidden))
        value = aggregate_type(0.25, 0.5, 2, 1)
    assert type(value) is aggregate_type
    assert calls == 0


@pytest.mark.parametrize(
    "record", ["identity-file", "identity-tree", "file", "aggregate", "tree"]
)
def test_internal_admission_construction_pins_original_init(
    monkeypatch: pytest.MonkeyPatch, record: str
) -> None:
    """Internal source lineage creation ignores mutable class initializers."""
    source = {"source.c": b"source evidence" * 8}
    reference = identity_tree(source)
    policy = AdmissionPolicy(0.0, 0.0, 1, 1)
    baseline = evaluate_admission(reference, reference, policy)
    owners: dict[str, type[object]] = {
        "identity-file": IdentityFile,
        "identity-tree": IdentityTree,
        "file": FileAdmissionEvidence,
        "aggregate": cast(
            "type[object]", vars(admission_module)["_AggregateEvidence"]
        ),
        "tree": TreeAdmissionEvidence,
    }
    calls = 0

    def forbidden_init(*args: object, **kwargs: object) -> None:
        nonlocal calls
        del args, kwargs
        calls += 1
        raise AssertionError("late class initializer rewrote source evidence")

    with monkeypatch.context() as patch:
        patch.setattr(owners[record], "__init__", forbidden_init)
        if record.startswith("identity"):
            assert identity_tree(source) == reference
        else:
            assert evaluate_admission(reference, reference, policy) == baseline
    assert calls == 0, f"late {record} class initializer was consulted"


@pytest.mark.parametrize(
    "record", ["identity-file", "identity-tree", "file", "aggregate", "tree"]
)
def test_internal_admission_construction_pins_original_new(record: str) -> None:
    """Isolate native allocation-hook mutations from the test interpreter."""
    script = """
from algorithms.diff import admission as module
from algorithms.diff.admission import (
    AdmissionPolicy, FileAdmissionEvidence, IdentityFile, IdentityTree,
    TreeAdmissionEvidence, evaluate_admission, identity_tree,
)
source = {"source.c": b"source evidence" * 8}
reference = identity_tree(source)
policy = AdmissionPolicy(0.0, 0.0, 1, 1)
baseline = evaluate_admission(reference, reference, policy)
owners = {
    "identity-file": IdentityFile,
    "identity-tree": IdentityTree,
    "file": FileAdmissionEvidence,
    "aggregate": module._AggregateEvidence,
    "tree": TreeAdmissionEvidence,
}
def forbidden_new(*args, **kwargs):
    raise AssertionError("late class allocation rewrote source evidence")
owners[RECORD].__new__ = staticmethod(forbidden_new)
if RECORD.startswith("identity"):
    assert identity_tree(source) == reference
else:
    assert evaluate_admission(reference, reference, policy) == baseline
""".replace("RECORD", repr(record))
    env = os.environ.copy()
    env["PYTHONPATH"] = os.pathsep.join(sys.path)
    result = subprocess.run(
        [sys.executable, "-B", "-c", script],
        env=env,
        capture_output=True,
        text=True,
        check=False,
        timeout=15,
    )
    assert result.returncode == 0, result.stderr


def _fabricate_admission_slots(
    owner: type[object], values: dict[str, object]
) -> object:
    """Model a native exact-class record created without its initializer.

    Returns:
        A record with raw native slot values and no construction guarantees.

    """
    record = object.__new__(owner)
    for name, value in values.items():
        cast("MemberDescriptorType", owner.__dict__[name]).__set__(
            record, value
        )
    return record


_REFERENCE_ROLE = "reference"
_CANDIDATE_ROLE = "candidate"
_STRUCTURAL_POLICY_FIELD = "structural_policy"
_ANCHOR_POLICY_FIELD = "anchor_policy"


@pytest.mark.parametrize(
    ("field", "invalid"),
    [
        ("minimum_source_similarity", -1.0),
        ("minimum_anchor_coverage", 2.0),
        ("minimum_anchor_files", 0),
        ("minimum_anchors_per_file", True),
        ("minimum_anchor_files", "one"),
    ],
)
def test_admission_revalidates_fabricated_policy(
    field: str, invalid: object
) -> None:
    """Bypassing policy construction cannot relax admission thresholds."""
    values: dict[str, object] = {
        "minimum_source_similarity": 0.8,
        "minimum_anchor_coverage": 0.8,
        "minimum_anchor_files": 1,
        "minimum_anchors_per_file": 1,
        "structural_policy": AnchorPolicy(8, 4),
        "anchor_policy": AnchorPolicy(8, 4),
    }
    values[field] = invalid
    forged = cast(
        "AdmissionPolicy", _fabricate_admission_slots(AdmissionPolicy, values)
    )
    reference = identity_tree({"source.c": b"A" * 256})
    with pytest.raises(AdmissionPolicyError, match="minimum_"):
        _ = evaluate_admission(reference, reference, forged)


@pytest.mark.parametrize(
    "field", ["minimum_source_similarity", "anchor_policy"]
)
def test_admission_rejects_incomplete_native_policy(field: str) -> None:
    """Uninitialized policy slots result in a typed admission error."""
    values: dict[str, object] = {
        "minimum_source_similarity": 0.8,
        "minimum_anchor_coverage": 0.8,
        "minimum_anchor_files": 1,
        "minimum_anchors_per_file": 1,
        "structural_policy": AnchorPolicy(8, 4),
        "anchor_policy": AnchorPolicy(8, 4),
    }
    del values[field]
    forged = cast(
        "AdmissionPolicy", _fabricate_admission_slots(AdmissionPolicy, values)
    )
    reference = identity_tree({"source.c": b"A" * 256})
    with pytest.raises(AdmissionPolicyError, match="policy"):
        _ = evaluate_admission(reference, reference, forged)


@pytest.mark.parametrize("role", [_REFERENCE_ROLE, _CANDIDATE_ROLE])
@pytest.mark.parametrize(
    ("field", "invalid"),
    [("path", "../unsafe.c"), ("canonical", bytearray(b"source"))],
)
def test_admission_revalidates_fabricated_identity_file(
    role: str, field: str, invalid: object
) -> None:
    """Foreign paths and mutable bytes cannot enter an exact-class identity."""
    values: dict[str, object] = {"path": "source.c", "canonical": b"source"}
    values[field] = invalid
    file = cast(
        "IdentityFile", _fabricate_admission_slots(IdentityFile, values)
    )
    forged_tree = cast(
        "IdentityTree",
        _fabricate_admission_slots(IdentityTree, {"files": (file,)}),
    )
    valid_tree = identity_tree({"source.c": b"source"})
    source = forged_tree if role == _REFERENCE_ROLE else valid_tree
    candidate = forged_tree if role == _CANDIDATE_ROLE else valid_tree
    with pytest.raises(AdmissionPolicyError, match="identity"):
        _ = evaluate_admission(
            source, candidate, AdmissionPolicy(0.0, 0.0, 1, 1)
        )


@pytest.mark.parametrize("role", [_REFERENCE_ROLE, _CANDIDATE_ROLE])
@pytest.mark.parametrize(
    "invalid_files", [("z.c", "a.c"), ("a.c", "a.c"), None]
)
def test_admission_revalidates_fabricated_identity_tree(
    role: str, invalid_files: tuple[str, str] | None
) -> None:
    """Raw exact-class trees cannot bypass tuple/order/unique admission."""
    entries = (
        tuple(IdentityFile(name, b"source") for name in invalid_files)
        if invalid_files is not None
        else None
    )
    slots: dict[str, object] = {"files": entries} if entries is not None else {}
    forged_tree = cast(
        "IdentityTree", _fabricate_admission_slots(IdentityTree, slots)
    )
    valid_tree = identity_tree({"source.c": b"source"})
    source = forged_tree if role == _REFERENCE_ROLE else valid_tree
    candidate = forged_tree if role == _CANDIDATE_ROLE else valid_tree
    with pytest.raises(AdmissionPolicyError, match="identity tree"):
        _ = evaluate_admission(
            source, candidate, AdmissionPolicy(0.0, 0.0, 1, 1)
        )


@pytest.mark.parametrize("policy_field", ["structural_policy", "anchor_policy"])
def test_admission_revalidates_nested_native_anchor_policy(
    policy_field: str,
) -> None:
    """An exact anchor policy allocated without validation cannot be trusted."""
    malformed = cast(
        "AnchorPolicy",
        _fabricate_admission_slots(
            AnchorPolicy, {"window_bytes": 0, "selection_modulus": 4}
        ),
    )
    values: dict[str, object] = {
        "minimum_source_similarity": 0.0,
        "minimum_anchor_coverage": 0.0,
        "minimum_anchor_files": 1,
        "minimum_anchors_per_file": 1,
        "structural_policy": AnchorPolicy(8, 4),
        "anchor_policy": AnchorPolicy(8, 4),
    }
    values[policy_field] = malformed
    with pytest.raises(AdmissionPolicyError, match="anchor"):
        _ = AdmissionPolicy(
            0.0,
            0.0,
            1,
            1,
            structural_policy=malformed
            if policy_field == _STRUCTURAL_POLICY_FIELD
            else AnchorPolicy(8, 4),
            anchor_policy=malformed
            if policy_field == _ANCHOR_POLICY_FIELD
            else AnchorPolicy(8, 4),
        )
    forged = cast(
        "AdmissionPolicy", _fabricate_admission_slots(AdmissionPolicy, values)
    )
    reference = identity_tree({"source.c": b"source"})
    with pytest.raises(AdmissionPolicyError, match="anchor"):
        _ = evaluate_admission(reference, reference, forged)


@pytest.mark.parametrize(
    ("field", "invalid"),
    [("path", "../unsafe.c"), ("matched_anchor_count", 2)],
)
def test_tree_receipt_revalidates_nested_file_evidence(
    field: str, invalid: object
) -> None:
    """Raw nested file scores cannot certify an aggregate lineage receipt."""
    values: dict[str, object] = {
        "path": "source.c",
        "structural_similarity": 1.0,
        "anchor_coverage": 1.0,
        "reference_anchor_count": 1,
        "matched_anchor_count": 1,
    }
    values[field] = invalid
    malformed = cast(
        "FileAdmissionEvidence",
        _fabricate_admission_slots(FileAdmissionEvidence, values),
    )
    with pytest.raises(
        AdmissionPolicyError, match=r"(file admission|matched anchor)"
    ):
        _ = TreeAdmissionEvidence(
            1.0, 1.0, 1, 1, (malformed,), (), AdmissionPolicy(0.0, 0.0, 1, 1)
        )


def test_tree_receipt_revalidates_fabricated_native_policy() -> None:
    """Invalid policy cannot make fabricated aggregate evidence admissible."""
    policy = cast(
        "AdmissionPolicy",
        _fabricate_admission_slots(
            AdmissionPolicy,
            {
                "minimum_source_similarity": -1.0,
                "minimum_anchor_coverage": 0.0,
                "minimum_anchor_files": 1,
                "minimum_anchors_per_file": 1,
                "structural_policy": AnchorPolicy(8, 4),
                "anchor_policy": AnchorPolicy(8, 4),
            },
        ),
    )
    file = FileAdmissionEvidence("source.c", 1.0, 1.0, 1, 1)
    with pytest.raises(AdmissionPolicyError, match="minimum_source_similarity"):
        _ = TreeAdmissionEvidence(1.0, 1.0, 1, 1, (file,), (), policy)


_MISSING_RECEIPT_MODE = "missing"


@pytest.mark.parametrize("fabrication", [_MISSING_RECEIPT_MODE, "erased"])
def test_tree_admitted_revalidates_fabricated_native_receipt(
    fabrication: str,
) -> None:
    """A raw exact-class tree receipt cannot self-certify its acceptance."""
    if fabrication == _MISSING_RECEIPT_MODE:
        slots: dict[str, object] = {"reasons": ()}
    else:
        source = identity_tree({"source.c": b"source"})
        rejected = evaluate_admission(
            source, identity_tree({}), AdmissionPolicy(1.0, 0.0, 1, 1)
        )
        assert not rejected.admitted
        slots = {
            field.name: getattr(rejected, field.name)
            for field in fields(rejected)
        }
        slots["reasons"] = ()
    fabricated = cast(
        "TreeAdmissionEvidence",
        _fabricate_admission_slots(TreeAdmissionEvidence, slots),
    )
    with pytest.raises(AdmissionPolicyError, match=r"(metadata|reasons)"):
        _ = fabricated.admitted


@pytest.mark.parametrize("receiver_kind", ["subclass", "unbound"])
def test_tree_admitted_rejects_foreign_verdict_receiver(
    receiver_kind: str,
) -> None:
    """Only native source receipts may expose public admission decisions."""
    reference = identity_tree(_reference_files())
    native = evaluate_admission(reference, reference, _policy())

    class ForeignTreeEvidence(TreeAdmissionEvidence):
        pass

    foreign = object.__new__(ForeignTreeEvidence)
    for field in TreeAdmissionEvidence.__slots__:
        slot = cast(
            "MemberDescriptorType", TreeAdmissionEvidence.__dict__[field]
        )
        slot.__set__(foreign, slot.__get__(native, TreeAdmissionEvidence))
    if receiver_kind == "subclass":
        with pytest.raises(
            AdmissionPolicyError, match="exact TreeAdmissionEvidence"
        ):
            _ = foreign.admitted
    else:
        getter = cast(
            "property", TreeAdmissionEvidence.__dict__["admitted"]
        ).fget
        assert getter is not None
        with pytest.raises(
            AdmissionPolicyError, match="exact TreeAdmissionEvidence"
        ):
            _ = getter(object())


@pytest.mark.parametrize(
    ("route", "detail"),
    [
        ("nested-identity-file", "native file metadata"),
        ("nested-anchor-policy", "native anchor metadata"),
        ("admission-policy", "incomplete native metadata"),
        ("nested-file-evidence", "native file evidence"),
        ("receipt-policy", "incomplete native metadata"),
        ("self-certifying-receipt", "incomplete native metadata"),
        ("identity-tree", "incomplete native metadata"),
    ],
)
def test_incomplete_native_admission_receipt_rejects_late_attribute_error_alias(
    monkeypatch: pytest.MonkeyPatch, route: str, detail: str
) -> None:
    """Malformed native receipts must not leak through a replaced builtin."""
    source = identity_tree({"source.c": b"source evidence"})
    policy = AdmissionPolicy(0.0, 0.0, 1, 1)
    native_attribute_error = builtins.AttributeError
    caught: AdmissionPolicyError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "AttributeError", RuntimeError)
        try:
            if route == "nested-identity-file":
                file = cast("IdentityFile", object.__new__(IdentityFile))
                _ = IdentityTree((file,))
            elif route == "nested-anchor-policy":
                anchor_policy = cast(
                    "AnchorPolicy", object.__new__(AnchorPolicy)
                )
                _ = AdmissionPolicy(
                    0.0, 0.0, 1, 1, structural_policy=anchor_policy
                )
            elif route == "admission-policy":
                malformed_policy = cast(
                    "AdmissionPolicy", object.__new__(AdmissionPolicy)
                )
                _ = evaluate_admission(source, source, malformed_policy)
            elif route == "nested-file-evidence":
                file_evidence = cast(
                    "FileAdmissionEvidence",
                    object.__new__(FileAdmissionEvidence),
                )
                _ = TreeAdmissionEvidence(
                    1.0, 1.0, 1, 1, (file_evidence,), (), policy
                )
            elif route == "receipt-policy":
                malformed_policy = cast(
                    "AdmissionPolicy", object.__new__(AdmissionPolicy)
                )
                file_evidence = FileAdmissionEvidence(
                    "source.c", 1.0, None, 0, 0
                )
                _ = TreeAdmissionEvidence(
                    1.0, 0.0, 0, 0, (file_evidence,), (), malformed_policy
                )
            elif route == "self-certifying-receipt":
                evidence = cast(
                    "TreeAdmissionEvidence",
                    object.__new__(TreeAdmissionEvidence),
                )
                _ = evidence.admitted
            else:
                malformed_tree = cast(
                    "IdentityTree", object.__new__(IdentityTree)
                )
                _ = evaluate_admission(malformed_tree, source, policy)
        except AdmissionPolicyError as error:
            caught = error
        finally:
            builtins.__dict__["AttributeError"] = native_attribute_error
    assert type(caught) is AdmissionPolicyError, (route, caught)
    assert detail in str(caught)


@pytest.mark.parametrize(
    "build",
    [
        pytest.param(
            lambda: IdentityFile(path="\ud800", canonical=b"source"), id="file"
        ),
        pytest.param(
            lambda: FileAdmissionEvidence("\ud800", 1.0, None, 0, 0),
            id="evidence",
        ),
        pytest.param(lambda: identity_tree({"\ud800": b"source"}), id="tree"),
    ],
)
def test_admission_unicode_path_keeps_typed_error_after_late_alias(
    monkeypatch: pytest.MonkeyPatch, build: Callable[[], object]
) -> None:
    """A changed builtin codec exception cannot escape identity admission."""
    original = builtins.UnicodeEncodeError
    caught: AdmissionPolicyError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "UnicodeEncodeError", LookupError)
        try:
            _ = build()
        except AdmissionPolicyError as error:
            caught = error
        finally:
            builtins.__dict__["UnicodeEncodeError"] = original
    assert type(caught) is AdmissionPolicyError, caught


@pytest.mark.parametrize("field", ["structural_policy", "anchor_policy"])
@pytest.mark.parametrize("route", ["constructor", "evaluation"])
def test_native_anchor_error_ignores_late_imported_policy_alias(
    monkeypatch: pytest.MonkeyPatch, field: str, route: str
) -> None:
    """Nested invalid anchor policies must fail with typed admission errors."""
    malformed = cast(
        "AnchorPolicy",
        _fabricate_admission_slots(
            AnchorPolicy, {"window_bytes": 0, "selection_modulus": 1}
        ),
    )
    good = AdmissionPolicy(0.0, 0.0, 1, 1)
    with monkeypatch.context() as patched:
        patched.setattr(admission_module, "FingerprintPolicyError", LookupError)
        if route == "constructor":
            with pytest.raises(
                AdmissionPolicyError, match="invalid native anchor metadata"
            ):
                _ = AdmissionPolicy(
                    0.0,
                    0.0,
                    1,
                    1,
                    structural_policy=(
                        malformed
                        if field == "structural_policy"
                        else AnchorPolicy()
                    ),
                    anchor_policy=(
                        malformed
                        if field == "anchor_policy"
                        else AnchorPolicy()
                    ),
                )
        else:
            slots = {
                name: cast(
                    "MemberDescriptorType", AdmissionPolicy.__dict__[name]
                ).__get__(good, AdmissionPolicy)
                for name in AdmissionPolicy.__slots__
            }
            slots[field] = malformed
            policy = cast(
                "AdmissionPolicy",
                _fabricate_admission_slots(AdmissionPolicy, slots),
            )
            source = identity_tree({"source.c": b"original source"})
            with pytest.raises(
                AdmissionPolicyError, match="invalid native anchor metadata"
            ):
                _ = evaluate_admission(source, source, policy)


def test_admission_accepts_native_policy_after_late_anchor_type_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Consumer class aliases cannot reject unchanged native anchor policy."""
    source = identity_tree({"source.c": b"unchanged source"})
    policy = AdmissionPolicy(0.0, 0.0, 1, 1)
    expected = evaluate_admission(source, source, policy)
    with monkeypatch.context() as patched:
        patched.setattr(admission_module, "AnchorPolicy", dict)
        observed = evaluate_admission(source, source, policy)
    assert observed == expected


def test_admission_rejects_foreign_anchor_after_late_type_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rebound imported types must not admit foreign nested anchor evidence."""
    foreign = cast("AnchorPolicy", cast("object", {}))
    with monkeypatch.context() as patched:
        patched.setattr(admission_module, "AnchorPolicy", dict)
        with pytest.raises(
            AdmissionPolicyError, match="structural_policy must use the exact"
        ):
            _ = AdmissionPolicy(
                0.0, 0.0, 1, 1, structural_policy=foreign, anchor_policy=foreign
            )


@pytest.mark.parametrize(
    "class_name",
    [
        "IdentityFile",
        "IdentityTree",
        "AdmissionPolicy",
        "FileAdmissionEvidence",
        "TreeAdmissionEvidence",
    ],
)
def test_admission_preserves_native_records_after_public_class_alias(
    monkeypatch: pytest.MonkeyPatch, class_name: str
) -> None:
    """Late public aliases cannot redirect native identity or scoring."""
    source = identity_tree({"source.c": b"unchanged source evidence"})
    policy = AdmissionPolicy(0.0, 0.0, 1, 1)
    expected = evaluate_admission(source, source, policy)
    with monkeypatch.context() as patched:
        patched.setattr(admission_module, class_name, dict)
        observed_tree = identity_tree({
            "source.c": b"unchanged source evidence"
        })
        observed = evaluate_admission(source, observed_tree, policy)
    assert type(observed_tree) is IdentityTree
    assert type(observed) is TreeAdmissionEvidence
    assert observed == expected


@pytest.mark.parametrize(
    ("class_name", "invalid"),
    [
        ("IdentityFile", "nested-file"),
        ("IdentityTree", "reference"),
        ("AdmissionPolicy", "policy"),
        ("FileAdmissionEvidence", "file-evidence"),
        ("TreeAdmissionEvidence", "verdict"),
    ],
)
def test_admission_rejects_foreign_receipts_after_public_class_alias(
    monkeypatch: pytest.MonkeyPatch, class_name: str, invalid: str
) -> None:
    """Rebound names cannot certify foreign values as exact native receipts."""
    source = identity_tree({"source.c": b"unchanged source evidence"})
    policy = AdmissionPolicy(0.0, 0.0, 1, 1)
    with monkeypatch.context() as patched:
        patched.setattr(
            admission_module,
            class_name,
            object if invalid == "verdict" else dict,
        )
        if invalid == "nested-file":
            with pytest.raises(AdmissionPolicyError):
                _ = IdentityTree((cast("IdentityFile", cast("object", {})),))
        elif invalid == "reference":
            with pytest.raises(AdmissionPolicyError):
                _ = evaluate_admission(
                    cast("IdentityTree", cast("object", {})),
                    cast("IdentityTree", cast("object", {})),
                    policy,
                )
        elif invalid == "policy":
            with pytest.raises(AdmissionPolicyError):
                _ = evaluate_admission(
                    source, source, cast("AdmissionPolicy", cast("object", {}))
                )
        elif invalid == "file-evidence":
            with pytest.raises(AdmissionPolicyError):
                _ = TreeAdmissionEvidence(
                    1.0,
                    0.0,
                    0,
                    0,
                    (cast("FileAdmissionEvidence", cast("object", {})),),
                    (),
                    policy,
                )
        else:
            getter = cast(
                "property", TreeAdmissionEvidence.__dict__["admitted"]
            ).fget
            assert getter is not None
            with pytest.raises(AdmissionPolicyError):
                _ = getter(cast("TreeAdmissionEvidence", cast("object", {})))


@pytest.mark.parametrize("alias", [object, RuntimeError])
@pytest.mark.parametrize("route", ["identity", "receipt", "empty", "denied"])
def test_admission_preserves_native_error_classes_after_public_alias(
    monkeypatch: pytest.MonkeyPatch, alias: type[object], route: str
) -> None:
    """Public error names are not mutable authority for native rejection."""
    source = identity_tree({"source.c": b"original source"})
    empty = identity_tree({})
    policy = AdmissionPolicy(1.0, 1.0, 1, 1)
    error_name = (
        "AdmissionError"
        if route in {"empty", "denied"}
        else "AdmissionPolicyError"
    )
    expected_error = (
        AdmissionError
        if error_name == "AdmissionError"
        else AdmissionPolicyError
    )
    with monkeypatch.context() as patched:
        patched.setattr(admission_module, error_name, alias)
        if route == "identity":
            with pytest.raises(expected_error):
                _ = identity_tree({"../source.c": b"source"})
        elif route == "receipt":
            with pytest.raises(expected_error):
                _ = FileAdmissionEvidence("source.c", -1.0, None, 0, 0)
        elif route == "empty":
            with pytest.raises(expected_error):
                _ = evaluate_admission(empty, source, policy)
        else:
            with pytest.raises(expected_error):
                _ = require_admission(source, empty, policy)
