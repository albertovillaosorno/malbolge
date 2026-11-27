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
#   - Synthetic tests for in-memory compatible tree planning.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Synthetic tests for in-memory compatible tree planning."""

from __future__ import annotations

import builtins
from contextlib import ExitStack
from contextlib import contextmanager
from dataclasses import fields
from dataclasses import replace
import hashlib
import ntpath
import os
from pathlib import Path
import re
import shutil
import subprocess
from types import MemberDescriptorType
from types import SimpleNamespace
from typing import TYPE_CHECKING
from typing import cast
from typing import override

from algorithms.diff import compatible as compatible_module
from algorithms.diff import exact as exact_module

# jig-ignore-next-line: canonical Ruff import grouping requires one statement
from algorithms.diff.admission import AdmissionError
from algorithms.diff.admission import AdmissionPolicy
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
from algorithms.diff.compatible import CompatibleBuildRequest
from algorithms.diff.compatible import CompatibleCorrectionBinding
from algorithms.diff.compatible import CompatibleFileKind
from algorithms.diff.compatible import CompatibleInstruction
from algorithms.diff.compatible import CompatibleMaterializeRequest
from algorithms.diff.compatible import CompatiblePlanError
from algorithms.diff.compatible import bind_compatible_corrections
from algorithms.diff.compatible import build_compatible_plan
from algorithms.diff.compatible import materialize_compatible_plan

# jig-ignore-next-line: canonical Ruff import grouping requires one statement
from algorithms.diff.exact import ExactTreeError
from algorithms.diff.exact import build_exact_plan
from algorithms.diff.exact import snapshot_tree
from algorithms.diff.mapped import MappedUnit
from algorithms.diff.mapped import MappedView
from algorithms.diff.model import ExactAuthoringPlan
from algorithms.diff.model import ExactInstruction
from algorithms.diff.model import ExactInstructionKind
from algorithms.diff.model import OracleLiteral
from algorithms.diff.model import SourceSlice
from algorithms.diff.semantic import SemanticAuthoringPlan
from algorithms.diff.semantic import SemanticEdit
from algorithms.diff.semantic import SemanticLocator
from algorithms.diff.semantic import SemanticPlacementError
import pytest

from tests.pytest_child import isolated_pytest_command

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterable
    from collections.abc import Iterator
    from collections.abc import Sized

    from algorithms.diff.admission import IdentityTree
    from algorithms.diff.behavior import BehaviorEvidence
    from algorithms.diff.compatible import CompatibleAuthoringPlan
    from algorithms.diff.compatible import Mapper
    from algorithms.diff.compatible import Postcondition
    from algorithms.diff.model import TreeSnapshot

_TOKEN = re.compile(rb"[A-Za-z_][A-Za-z0-9_]*|[0-9]+|[^\s]")
_SOURCE_CODE = b"alpha = old ; omega"
_TARGET_CODE = b"alpha = new ; omega"
_LINEAGE = b"stable-lineage-evidence" * 8
_BLOB = b"opaque-stable"
_CREATED = b"created-target"
_REMOVED = b"historical-remove"
_CANDIDATE_ONLY = b"candidate-only"
_CANDIDATE_CODE = b"extra ; alpha   = old ; omega tail"
_EXPECTED_CODE = b"extra ; alpha   = new ; omega tail"
_FIXED_CANDIDATE_CODE = b"extra ; alpha = new ; omega tail"
_FOREIGN_OUTPUT = b"foreign-output"
_SYMLINK_METHOD = "is_symlink"
_ANCESTOR_PATH_CONTEXT = "compatible path ancestor"
_FOREIGN_STAGING = b"foreign-writer"
_EXPECTED_MIXED_EDITS = 2
_CHANGE_MODIFY = "modify"
_CHANGE_CREATE = "create"
_CHANGE_DELETE = "delete"
_EXACT_BOOLEAN_ERROR = "exact boolean"
_EXACT_STRING_TYPE = "exact string type"


class _HostileFormattingError(RuntimeError):
    """Simulate a foreign exception with an executable string hook."""

    @override
    def __str__(self) -> str:
        message = "foreign exception formatter executed"
        raise AssertionError(message)


def _expect(condition: object, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def _write(root: Path, path: str, data: bytes) -> None:
    output = root / path
    output.parent.mkdir(parents=True, exist_ok=True)
    _ = output.write_bytes(data)


def _map_bytes(raw: bytes) -> MappedView:
    return MappedView(
        raw=raw,
        units=tuple(
            MappedUnit(match.group(0), match.start(), match.end())
            for match in _TOKEN.finditer(raw)
        ),
    )


def _mapper(path: str, raw: bytes) -> MappedView | None:
    return _map_bytes(raw) if path.endswith(".src") else None


def _identity(root: Path) -> IdentityTree:
    lineage = (root / "identity.txt").read_bytes()
    return identity_tree({"identity.txt": lineage})


def _policy() -> AdmissionPolicy:
    return AdmissionPolicy(
        minimum_source_similarity=0.40,
        minimum_anchor_coverage=0.40,
        minimum_anchor_files=1,
        minimum_anchors_per_file=1,
    )


def _behavior(
    *,
    admitted: bool = True,
    apply: tuple[str, ...] = (),
    skip: tuple[str, ...] = (),
) -> BehaviorEvidence:
    corrections = tuple(sorted((*apply, *skip)))
    bugs = tuple(
        BugProbe(probe_id=f"bug-{correction}", correction_id=correction)
        for correction in corrections
    )
    profile = BehaviorProfile(
        identity=(IdentityProbe("identity", b"expected"),),
        compatibility=(CompatibilityProbe("compatible"),),
        bugs=bugs,
    )
    observations = BehaviorObservations(
        identity=(
            IdentityObservation(
                "identity", b"expected" if admitted else b"wrong"
            ),
        ),
        compatibility=(CompatibilityObservation("compatible", admitted),),
        bugs=tuple(
            BugObservation(
                probe_id=bug.probe_id,
                state=(
                    BugState.PRESENT
                    if bug.correction_id in apply
                    else BugState.FIXED
                ),
            )
            for bug in bugs
        ),
    )
    return evaluate_behavior(profile, observations, minimum_similarity=0.80)


def _roots(tmp_path: Path) -> tuple[Path, Path]:
    source = tmp_path / "source"
    oracle = tmp_path / "oracle"
    _write(source, "code.src", _SOURCE_CODE)
    _write(source, "identity.txt", _LINEAGE)
    _write(source, "blob.bin", _BLOB)
    _write(source, "removed.cfg", _REMOVED)
    _write(oracle, "code.src", _TARGET_CODE)
    _write(oracle, "identity.txt", _LINEAGE)
    _write(oracle, "blob.bin", _BLOB)
    _write(oracle, "created.bin", _CREATED)
    return source, oracle


def _plan(tmp_path: Path) -> CompatibleAuthoringPlan:
    source, oracle = _roots(tmp_path)
    return build_compatible_plan(
        CompatibleBuildRequest(
            source_root=source,
            oracle_root=oracle,
            reference_identity=_identity(source),
            admission_policy=_policy(),
            mapper=_mapper,
        )
    )


def _plan_with_code(
    tmp_path: Path, source_code: bytes, target_code: bytes
) -> CompatibleAuthoringPlan:
    source, oracle = _roots(tmp_path)
    _write(source, "code.src", source_code)
    _write(oracle, "code.src", target_code)
    return build_compatible_plan(
        CompatibleBuildRequest(
            source_root=source,
            oracle_root=oracle,
            reference_identity=_identity(source),
            admission_policy=_policy(),
            mapper=_mapper,
        )
    )


def test_compatible_authoring_rejects_linked_source_after_exact_plan(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A post-plan in-tree source link cannot bypass compatible admission."""
    source, oracle = _roots(tmp_path)
    original_build = build_exact_plan
    changed = False

    def replace_source_after_plan(
        source_root: Path,
        oracle_root: Path,
    ) -> ExactAuthoringPlan:
        nonlocal changed
        plan = original_build(source_root, oracle_root)
        code = source_root / "code.src"
        shadow = source_root / "shadow.src"
        _ = shadow.write_bytes(code.read_bytes())
        code.unlink()
        try:
            code.symlink_to(shadow)
        except OSError:
            pytest.skip("filesystem symlinks unavailable")
        changed = True
        return plan

    monkeypatch.setattr(
        compatible_module, "build_exact_plan", replace_source_after_plan
    )
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="tree file read failed"):
        _ = build_compatible_plan(request)
    _expect(changed, "post-plan link injection did not execute")


def _linked_compatible_paths(
    tmp_path: Path, *, escape: bool
) -> tuple[Path, Path, Path]:
    root = tmp_path / "source"
    root.mkdir()
    real = tmp_path / "external" if escape else root / "real"
    real.mkdir()
    linked = root / "linked"
    try:
        linked.symlink_to(real, target_is_directory=True)
    except OSError, NotImplementedError:
        pytest.skip("directory symlinks unavailable")
    return root, real, linked


def _compatible_safe_path(root: Path, relative: str) -> Path:
    safe_path = cast(
        "Callable[[Path, str], Path]", vars(compatible_module)["_safe_path"]
    )
    return safe_path(root, relative)


def _forged_unlinked(path: Path) -> bool:
    del path
    return False


def test_compatible_path_rejects_post_import_resolver_spoof(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late resolver cannot pretend a link escapes nowhere."""
    root, _, linked = _linked_compatible_paths(tmp_path, escape=True)
    native_resolve = Path.resolve
    calls = 0

    def forged_resolve(path: Path, *, strict: bool = False) -> Path:
        nonlocal calls
        if path == linked / "payload":
            calls += 1
            return root / "payload"
        return native_resolve(path, strict=strict)

    with monkeypatch.context() as patched:
        patched.setattr(Path, "resolve", forged_resolve)
        patched.setattr(Path, "is_symlink", _forged_unlinked)
        patched.setattr(Path, "is_junction", _forged_unlinked)
        with pytest.raises(CompatiblePlanError, match="escapes tree root"):
            _ = _compatible_safe_path(root, "linked/payload")
    assert calls == 0


def test_compatible_path_rejects_post_import_relative_to_spoof(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late containment hook cannot make an external link look internal."""
    root, external, _ = _linked_compatible_paths(tmp_path, escape=True)
    native_relative_to = Path.relative_to
    calls = 0

    def forged_relative_to(path: Path, *other: Path) -> Path:
        nonlocal calls
        if path == external / "payload" and other == (root,):
            calls += 1
            return Path("payload")
        return native_relative_to(path, *other)

    with monkeypatch.context() as patched:
        patched.setattr(Path, "relative_to", forged_relative_to)
        patched.setattr(Path, "is_symlink", _forged_unlinked)
        patched.setattr(Path, "is_junction", _forged_unlinked)
        with pytest.raises(CompatiblePlanError, match="escapes tree root"):
            _ = _compatible_safe_path(root, "linked/payload")
    assert calls == 0


def test_compatible_path_rejects_post_import_missing_ancestor_spoof(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged missing lstat cannot hide an in-tree directory symlink."""
    root, _, linked = _linked_compatible_paths(tmp_path, escape=False)
    native_lstat = Path.lstat
    calls = 0

    def forged_missing(path: Path) -> object:
        nonlocal calls
        if path == linked:
            calls += 1
            raise FileNotFoundError
        return native_lstat(path)

    with monkeypatch.context() as patched:
        patched.setattr(Path, "lstat", forged_missing)
        with pytest.raises(CompatiblePlanError, match="linked path component"):
            _ = _compatible_safe_path(root, "linked/payload")
    assert calls == 0


def test_compatible_authoring_rejects_linked_directory_ancestor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """In-tree directory aliases cannot feed mapped source bytes to a mapper."""
    source, oracle = _roots(tmp_path)
    _write(source, "nested/code.src", _SOURCE_CODE)
    _write(oracle, "nested/code.src", _TARGET_CODE)
    original_build = build_exact_plan
    replaced = False

    def replace_directory_after_plan(
        source_root: Path, oracle_root: Path
    ) -> ExactAuthoringPlan:
        nonlocal replaced
        plan = original_build(source_root, oracle_root)
        _ = (source_root / "nested").rename(source_root / "real")
        try:
            (source_root / "nested").symlink_to(
                source_root / "real", target_is_directory=True
            )
        except OSError:
            pytest.skip("directory symlinks unavailable")
        replaced = True
        return plan

    monkeypatch.setattr(
        compatible_module, "build_exact_plan", replace_directory_after_plan
    )
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="linked path component"):
        _ = build_compatible_plan(request)
    _expect(replaced, "post-plan source directory alias was not created")


def _candidate(tmp_path: Path) -> Path:
    candidate = tmp_path / "candidate"
    _write(candidate, "code.src", _CANDIDATE_CODE)
    _write(candidate, "identity.txt", _LINEAGE)
    _write(candidate, "blob.bin", _BLOB)
    _write(candidate, "removed.cfg", _REMOVED)
    _write(candidate, "upstream.cfg", _CANDIDATE_ONLY)
    return candidate


def _request(
    candidate: Path,
    plan: CompatibleAuthoringPlan,
    output: Path,
    *,
    behavior: BehaviorEvidence | None = None,
) -> CompatibleMaterializeRequest:
    return CompatibleMaterializeRequest(
        candidate_root=candidate,
        candidate_identity=_identity(candidate),
        behavior=behavior or _behavior(),
        plan=plan,
        mapper=_mapper,
        output_root=output,
    )


def test_compatible_authoring_rejects_source_rewrite_after_plan(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Mapped source bytes must still match the original plan snapshot."""
    source, oracle = _roots(tmp_path)
    original_build = build_exact_plan
    changed = False

    def rewrite_source_after_plan(
        source_root: Path, oracle_root: Path
    ) -> ExactAuthoringPlan:
        nonlocal changed
        plan = original_build(source_root, oracle_root)
        _ = (source_root / "code.src").write_bytes(b"alpha = bad ; omega")
        changed = True
        return plan

    monkeypatch.setattr(
        compatible_module, "build_exact_plan", rewrite_source_after_plan
    )
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="source tree changed"):
        _ = build_compatible_plan(request)
    _expect(changed, "source rewrite was not exercised")


def test_compatible_authoring_rejects_added_target_after_plan(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Mapped target path inventory cannot grow after exact planning."""
    source, oracle = _roots(tmp_path)
    original_build = build_exact_plan
    changed = False

    def add_target_after_plan(
        source_root: Path, oracle_root: Path
    ) -> ExactAuthoringPlan:
        nonlocal changed
        plan = original_build(source_root, oracle_root)
        _write(oracle_root, "late.bin", b"late target bytes")
        changed = True
        return plan

    monkeypatch.setattr(
        compatible_module, "build_exact_plan", add_target_after_plan
    )
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="target tree changed"):
        _ = build_compatible_plan(request)
    _expect(changed, "target addition was not exercised")


def test_compatible_materialization_rejects_post_snapshot_linked_candidate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Candidate-only links must be rejected before staging their bytes."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    request = _request(candidate, plan, tmp_path / "out")
    swapped = False

    def swap_after_snapshot(root: Path) -> TreeSnapshot:
        nonlocal swapped
        result = snapshot_tree(root)
        if root == candidate and not swapped:
            leaf = candidate / "upstream.cfg"
            shadow = candidate / "shadow.cfg"
            _ = shadow.write_bytes(leaf.read_bytes())
            leaf.unlink()
            try:
                leaf.symlink_to(shadow)
            except OSError:
                pytest.skip("filesystem symlinks unavailable")
            swapped = True
        return result

    monkeypatch.setattr(compatible_module, "snapshot_tree", swap_after_snapshot)
    with pytest.raises(
        CompatiblePlanError, match="candidate-only source read failed"
    ):
        _ = materialize_compatible_plan(request)
    _expect(swapped, "candidate substitution did not execute")
    _expect(not request.output_root.exists(), "linked candidate was published")


def test_compatible_materialization_preserves_regular_nested_directory(
    tmp_path: Path,
) -> None:
    """Unlinked candidate-only directories remain valid source evidence."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    _write(candidate, "nested/only.cfg", _CANDIDATE_ONLY)
    output = tmp_path / "out"
    _ = materialize_compatible_plan(_request(candidate, plan, output))

    _expect(
        (output / "nested/only.cfg").read_bytes() == _CANDIDATE_ONLY,
        "regular candidate-only nested source was not preserved",
    )


def test_compatible_materialization_rejects_linked_directory_ancestor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Candidate-only aliases cannot feed source bytes into staged output."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    _write(candidate, "nested/only.cfg", b"preserve from candidate")
    request = _request(candidate, plan, tmp_path / "out")
    original_snapshot = snapshot_tree
    replaced = False

    def swap_after_snapshot(root: Path) -> TreeSnapshot:
        nonlocal replaced
        result = original_snapshot(root)
        if root == candidate and not replaced:
            _ = (candidate / "nested").rename(candidate / "real")
            try:
                (candidate / "nested").symlink_to(
                    candidate / "real", target_is_directory=True
                )
            except OSError:
                pytest.skip("directory symlinks unavailable")
            replaced = True
        return result

    monkeypatch.setattr(compatible_module, "snapshot_tree", swap_after_snapshot)
    with pytest.raises(CompatiblePlanError, match="linked path component"):
        _ = materialize_compatible_plan(request)
    _expect(replaced, "post-snapshot candidate alias was not created")
    _expect(not request.output_root.exists(), "linked candidate was published")


def _break_compatible_ancestor_inspection(
    monkeypatch: pytest.MonkeyPatch,
    ancestor: Path,
    *,
    method: str,
    failure: type[Exception],
) -> None:
    armed = False
    original_status = cast(
        "Callable[[Path, str], object]", vars(compatible_module)["_path_status"]
    )
    hook = (
        "_NATIVE_IS_SYMLINK"
        if method == _SYMLINK_METHOD
        else "_NATIVE_IS_JUNCTION"
    )
    original_inspection = cast(
        "Callable[[Path | int], bool]", vars(compatible_module)[hook]
    )

    def arm_after_admission_status(path: Path, context: str) -> object:
        nonlocal armed
        status = original_status(path, context)
        if path == ancestor and context == _ANCESTOR_PATH_CONTEXT:
            armed = True
        return status

    def fail_after_admission(value: Path | int) -> bool:
        if armed and (method == _SYMLINK_METHOD or value == ancestor):
            message = "host inspection failed"
            raise failure(message)
        return original_inspection(value)

    monkeypatch.setattr(
        compatible_module, "_path_status", arm_after_admission_status
    )
    monkeypatch.setattr(compatible_module, hook, fail_after_admission)


@pytest.mark.parametrize("method", ["is_symlink", "is_junction"])
@pytest.mark.parametrize("failure", [OSError, ValueError, RuntimeError])
def test_compatible_ancestor_inspection_errors_are_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    method: str,
    failure: type[Exception],
) -> None:
    """Post-admission redirect inspection errors must fail typed and cleanly."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    _write(candidate, "nested/only.cfg", _CANDIDATE_ONLY)
    output = tmp_path / "out"
    request = _request(candidate, plan, output)
    _break_compatible_ancestor_inspection(
        monkeypatch,
        candidate / "nested",
        method=method,
        failure=failure,
    )

    with pytest.raises(CompatiblePlanError, match="ancestor inspection failed"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "failed admission published output")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "failed admission left owned staging behind",
    )


@pytest.mark.parametrize(
    "bad_path",
    [
        "code\x00shadow.src",
        "code\ud800shadow.src",
        "C:/target.src",
        "D:rel.src",
        "CON",
        "aux.txt",
        "nested/NUL.bin",
        "COM1",
    ],
)
def test_compatible_metadata_rejects_nonportable_paths_before_placement(
    bad_path: str,
) -> None:
    """Invalid path metadata must fail before host filesystem operations."""
    with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
        _ = CompatibleInstruction(
            output_path=bad_path,
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=b"target",
        )
    with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
        _ = CompatibleInstruction(
            output_path="code.src",
            kind=CompatibleFileKind.COPY_CANDIDATE,
            source_path=bad_path,
        )
    with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
        _ = CompatibleCorrectionBinding(bad_path, 0, "fix")


def test_compatible_reserved_names_ignore_forged_host_predicate(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Domain callbacks cannot authorize Windows device labels as file paths."""

    def forged_isreserved(path: str) -> bool:
        _ = path
        return False

    monkeypatch.setattr(ntpath, "isreserved", forged_isreserved)
    with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
        _ = CompatibleInstruction(
            output_path="nested/CON.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=b"target",
        )


def test_compatible_instruction_rejects_foreign_metadata() -> None:
    """Reject malformed direct instruction evidence at construction time."""
    with pytest.raises(CompatiblePlanError, match="output path"):
        _ = CompatibleInstruction(
            output_path=cast("str", cast("object", 1)),
            kind=CompatibleFileKind.COPY_CANDIDATE,
            source_path="file.bin",
        )
    with pytest.raises(CompatiblePlanError, match="exact enum type"):
        _ = CompatibleInstruction(
            output_path="file.bin",
            kind=cast("CompatibleFileKind", cast("object", "copy-candidate")),
            source_path="file.bin",
        )
    with pytest.raises(
        CompatiblePlanError, match="unsafe compatible tree path"
    ):
        _ = CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.COPY_CANDIDATE,
            source_path="../file.bin",
        )

    exact = ExactInstruction(
        output_path="file.bin",
        kind=ExactInstructionKind.COPY_SOURCE,
        expected_sha256="0" * 64,
        source_path="file.bin",
    )
    with pytest.raises(CompatiblePlanError, match="64 lowercase hex digits"):
        _ = CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.EXACT_GATED,
            source_path="file.bin",
            source_sha256="A" * 64,
            exact=exact,
        )
    with pytest.raises(CompatiblePlanError, match="exact bytes"):
        _ = CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=cast("bytes", cast("object", bytearray(b"created"))),
        )


def test_exact_gate_digest_width_rejects_forged_host_hash_size(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Instruction digest shape is fixed despite mutated host hash symbols."""

    class _TruncatedHash:
        digest_size: int = 1

    def forged_sha256(data: bytes = b"") -> _TruncatedHash:
        _ = data
        return _TruncatedHash()

    monkeypatch.setattr(hashlib, "sha256", forged_sha256)
    exact = ExactInstruction(
        output_path="file.bin",
        kind=ExactInstructionKind.COPY_SOURCE,
        expected_sha256="0" * 64,
        source_path="file.bin",
    )
    with pytest.raises(CompatiblePlanError, match="64 lowercase hex digits"):
        _ = CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.EXACT_GATED,
            source_path="file.bin",
            source_sha256="00",
            exact=exact,
        )


def test_compatible_correction_bindings_name_semantic_edits(
    tmp_path: Path,
) -> None:
    """Attach correction identities only to deterministic semantic edits."""
    plan = _plan(tmp_path)
    bound = bind_compatible_corrections(
        plan,
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    semantic = next(
        item
        for item in bound.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    _expect(semantic.correction_ids == ("fix",), "correction was not attached")

    with pytest.raises(CompatiblePlanError, match="semantic instruction"):
        _ = bind_compatible_corrections(
            plan,
            (CompatibleCorrectionBinding("blob.bin", 0, "fix"),),
        )
    with pytest.raises(CompatiblePlanError, match="exceeds semantic plan"):
        _ = bind_compatible_corrections(
            plan,
            (CompatibleCorrectionBinding("code.src", 99, "fix"),),
        )
    with pytest.raises(CompatiblePlanError, match="unique edit locations"):
        _ = bind_compatible_corrections(
            plan,
            (
                CompatibleCorrectionBinding("code.src", 0, "fix-a"),
                CompatibleCorrectionBinding("code.src", 0, "fix-b"),
            ),
        )


def test_compatible_correction_binding_rejects_foreign_metadata() -> None:
    """Reject malformed correction records before they can annotate a plan."""
    with pytest.raises(CompatiblePlanError, match="correction path"):
        _ = CompatibleCorrectionBinding(
            cast("str", cast("object", 1)), 0, "fix"
        )
    boolean_index: object = True
    with pytest.raises(CompatiblePlanError, match="edit index"):
        _ = CompatibleCorrectionBinding(
            output_path="code.src",
            edit_index=cast("int", cast("object", boolean_index)),
            correction_id="fix",
        )
    with pytest.raises(CompatiblePlanError, match="correction ID"):
        _ = CompatibleCorrectionBinding("code.src", 0, "")


def test_compatible_instruction_rejects_late_any_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Untrusted callbacks cannot hide forbidden copy or digest metadata."""
    exact = ExactInstruction(
        output_path="file.bin",
        kind=ExactInstructionKind.COPY_SOURCE,
        expected_sha256="0" * 64,
        source_path="file.bin",
    )
    attempts = (
        lambda: CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.COPY_CANDIDATE,
            source_path="file.bin",
            source_sha256="0" * 64,
        ),
        lambda: CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.EXACT_GATED,
            source_path="file.bin",
            source_sha256="g" * 64,
            exact=exact,
        ),
        lambda: CompatibleInstruction(
            output_path="file.bin",
            kind=CompatibleFileKind.COPY_CANDIDATE,
            source_path="file.bin",
            correction_ids=cast("tuple[str | None, ...]", (12,)),
        ),
    )
    rejected: list[bool] = []
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", lambda values: False)
        for attempt in attempts:
            try:
                _ = attempt()
            except CompatiblePlanError:
                rejected.append(True)
            else:
                rejected.append(False)
    assert rejected == [True, True, True], "late any hook admitted bad evidence"


def test_compatible_bindings_reject_late_any_foreign_record(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Foreign but shape-compatible correction records cannot be admitted."""
    plan = _plan(tmp_path)
    foreign = cast(
        "CompatibleCorrectionBinding",
        cast(
            "object",
            SimpleNamespace(
                output_path="code.src", edit_index=0, correction_id="fix"
            ),
        ),
    )
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", lambda values: False)
        try:
            _ = bind_compatible_corrections(plan, (foreign,))
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late any hook admitted a foreign correction binding"


def test_compatible_bindings_reject_late_sorted_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An injected order function cannot admit unsorted correction bindings."""
    validate = cast(
        "Callable[[object], object]",
        vars(compatible_module)["_validate_correction_bindings"],
    )
    bindings = (
        CompatibleCorrectionBinding("z.src", 0, "fix-z"),
        CompatibleCorrectionBinding("a.src", 0, "fix-a"),
    )
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "sorted", lambda values: values)
        try:
            _ = validate(bindings)
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late sorted hook admitted unordered bindings"


def test_compatible_bindings_reject_late_set_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An injected uniqueness function cannot admit duplicate edit targets."""
    validate = cast(
        "Callable[[object], object]",
        vars(compatible_module)["_validate_correction_bindings"],
    )
    binding = CompatibleCorrectionBinding("code.src", 0, "fix")
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "set", lambda values: {0, 1})
        try:
            _ = validate((binding, binding))
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late set hook admitted duplicate edit targets"


def test_compatible_binding_unknown_path_rejects_late_set_override(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An injected set constructor cannot omit unknown correction targets."""
    plan = _plan(tmp_path)
    native_set = builtins.set

    def omitted_paths(values: Iterable[object]) -> set[object]:
        if type(values) is dict:
            return native_set()
        return native_set(values)

    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "set", omitted_paths)
        try:
            _ = bind_compatible_corrections(
                plan, (CompatibleCorrectionBinding("unknown.src", 0, "fix"),)
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late set hook ignored an unknown correction target"


@pytest.mark.parametrize(
    ("foreign", "pretend", "failure"),
    [
        (bytearray(b"target"), bytes, "literal evidence"),
        (True, int, "edit index"),
    ],
)
def test_compatible_instruction_rejects_late_type_spoof(
    monkeypatch: pytest.MonkeyPatch,
    foreign: object,
    pretend: type,
    failure: str,
) -> None:
    """Mutable literal data and bool indexes cannot pass exact admission."""
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return pretend if value is foreign else native_type(value)

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", forged_type)
        try:
            if failure == "literal evidence":
                _ = CompatibleInstruction(
                    output_path="new.bin",
                    kind=CompatibleFileKind.CREATE_LITERAL,
                    literal=cast("bytes", foreign),
                )
            else:
                _ = CompatibleCorrectionBinding(
                    "code.src", cast("int", foreign), "fix"
                )
        except CompatiblePlanError as error:
            rejected = failure in str(error)
    assert rejected, f"late type hook admitted {failure}"


def test_compatible_request_rejects_late_type_spoofed_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged native path cannot invoke overridden string conversion."""
    foreign = _ForeignCompatibleRoot(tmp_path / "foreign")
    native_type = type
    path_type = type(Path())
    rejected = False

    def forged_type(value: object) -> type:
        return path_type if value is foreign else native_type(value)

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", forged_type)
        try:
            compatible_module._validate_request_path(
                foreign, "compatible source root"
            )
        except CompatiblePlanError as error:
            rejected = "exact pathlib Path" in str(error)
    assert rejected, "foreign source root passed exact-path preflight"


def test_compatible_bindings_reject_late_type_spoofed_record(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Typed correction records must not admit shape-compatible impostors."""
    foreign = SimpleNamespace(
        output_path="code.src", edit_index=0, correction_id="fix"
    )
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        if value is foreign:
            return CompatibleCorrectionBinding
        return native_type(value)

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", forged_type)
        try:
            _ = compatible_module._validate_correction_bindings((foreign,))
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late type hook admitted forged correction binding"


def test_compatible_topology_rejects_late_tuple_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A tuple hook cannot erase missing target instructions."""
    foreign_plan = SimpleNamespace(
        target=SimpleNamespace(files=(SimpleNamespace(path="target.bin"),)),
        instructions=(),
    )
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "tuple", lambda _: ())
        try:
            compatible_module._validate_plan_topology(
                cast("CompatibleAuthoringPlan", cast("object", foreign_plan))
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late tuple hook hid a missing target instruction"


def test_compatible_bindings_reject_late_len_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Forged cardinality cannot admit duplicate correction locations."""
    binding = CompatibleCorrectionBinding("code.src", 0, "fix")
    native_len = len
    rejected = False

    def forged_len(value: object) -> int:
        if isinstance(value, tuple) and native_len(value) == 2:
            return 1
        return native_len(cast("Sized", value))

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "len", forged_len)
        try:
            _ = compatible_module._validate_correction_bindings((
                binding,
                binding,
            ))
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late len hook admitted duplicate correction bindings"


def test_compatible_routing_ignores_late_zip_hook(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A consumer hook cannot erase mandatory semantic edits during routing."""
    plan = _plan(tmp_path)
    semantic = next(
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    assert semantic.semantic is not None
    context = compatible_module._MaterializeContext(
        candidate_root=tmp_path,
        mapper=_mapper,
        corrections_to_apply=frozenset(),
        corrections_to_skip=frozenset(),
    )
    routed = None
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "zip", lambda *args, **kwargs: ())
        routed = compatible_module._routed_semantic_plan(context, semantic)
    assert len(routed.edits) == len(semantic.semantic.edits)


def test_compatible_request_rejects_late_str_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A false path conversion cannot erase a forbidden NUL byte."""
    malformed = Path("bad\x00root")
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "str", lambda _: "apparently-safe")
        try:
            compatible_module._validate_request_path(
                malformed, "compatible root"
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late str hook hid a forbidden path byte"


def test_compatible_relative_path_rejects_late_bool_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Hostile truth conversion cannot admit Windows drive prefixes."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "bool", lambda _: False)
        try:
            _ = compatible_module._validate_relative_path("C:/escape")
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late bool hook admitted Windows drive prefix"


def test_compatible_mapper_rejects_late_callable_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A consumer callback cannot mislabel an object as a mapper."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "callable", lambda _: True)
        try:
            compatible_module._validate_mapper(object())
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late callable hook admitted a non-callable mapper"


def test_compatible_postcondition_rejects_late_type_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Only a real boolean may approve staging after a callback."""
    result = 1
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return bool if value is result else native_type(value)

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", forged_type)
        try:
            compatible_module._require_postcondition(
                cast("Postcondition", lambda _: result), Path("staging")
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "late type hook admitted an integer postcondition"


def test_compatible_request_envelopes_reject_foreign_fields(
    tmp_path: Path,
) -> None:
    """Reject malformed request fields before filesystem or admission work."""
    source, oracle = _roots(tmp_path)
    reference = _identity(source)
    policy = _policy()
    with pytest.raises(CompatiblePlanError, match=r"source root.*Path"):
        _ = CompatibleBuildRequest(
            source_root=cast("Path", cast("object", "source")),
            oracle_root=oracle,
            reference_identity=reference,
            admission_policy=policy,
            mapper=_mapper,
        )
    with pytest.raises(CompatiblePlanError, match="mapper must be callable"):
        _ = CompatibleBuildRequest(
            source_root=source,
            oracle_root=oracle,
            reference_identity=reference,
            admission_policy=policy,
            mapper=cast("Mapper", object()),
        )
    with pytest.raises(CompatiblePlanError, match="exact boolean"):
        _ = CompatibleBuildRequest(
            source_root=source,
            oracle_root=oracle,
            reference_identity=reference,
            admission_policy=policy,
            mapper=_mapper,
            preserve_candidate_only=cast("bool", cast("object", 1)),
        )

    plan = _plan(tmp_path / "materialize")
    candidate = _candidate(tmp_path / "materialize")
    output = tmp_path / "materialize" / "out"
    request = _request(candidate, plan, output)
    with pytest.raises(CompatiblePlanError, match="behavior evidence"):
        _ = replace(request, behavior=cast("BehaviorEvidence", object()))
    with pytest.raises(
        CompatiblePlanError, match="exact CompatibleAuthoringPlan"
    ):
        _ = replace(request, plan=cast("CompatibleAuthoringPlan", object()))
    with pytest.raises(CompatiblePlanError, match="postcondition"):
        _ = replace(request, postcondition=cast("Postcondition", object()))


class _ForeignCompatibleRoot(type(Path())):
    """An overridden root must not redirect compatible tree operations."""

    @override
    def __str__(self) -> str:
        message = "foreign compatible root conversion was evaluated"
        raise AssertionError(message)


@pytest.mark.parametrize("role", ["source", "oracle", "candidate", "output"])
def test_compatible_requests_reject_foreign_path_subclasses_before_methods(
    tmp_path: Path, role: str
) -> None:
    """Reject source and destination subclass hooks at request creation."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    materialize = _request(candidate, plan, tmp_path / "output")
    foreign = _ForeignCompatibleRoot(tmp_path / "redirect")
    actions = {
        "source": lambda: replace(build, source_root=foreign),
        "oracle": lambda: replace(build, oracle_root=foreign),
        "candidate": lambda: replace(materialize, candidate_root=foreign),
        "output": lambda: replace(materialize, output_root=foreign),
    }
    with pytest.raises(
        CompatiblePlanError, match="must use exact pathlib Path"
    ):
        _ = actions[role]()
    assert not (tmp_path / "redirect").exists()


@pytest.mark.parametrize("unsafe_name", ["nul\x00path", "unicode\ud800path"])
def test_compatible_request_rejects_nonportable_root_paths(
    tmp_path: Path, unsafe_name: str
) -> None:
    """Reject unrepresentable authoring and runtime roots at construction."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    malformed = tmp_path / unsafe_name
    for field in ("source_root", "oracle_root"):
        with pytest.raises(CompatiblePlanError, match="root path"):
            _ = replace(build, **{field: malformed})

    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    request = _request(candidate, plan, tmp_path / "out")
    for field in ("candidate_root", "output_root"):
        with pytest.raises(CompatiblePlanError, match="root path"):
            _ = replace(request, **{field: malformed})


def test_compatible_output_cannot_be_nested_inside_candidate(
    tmp_path: Path,
) -> None:
    """Avoid creating transient staging artifacts in admitted source input."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    original = snapshot_tree(candidate)
    output = candidate / "nested" / "out"

    with pytest.raises(CompatiblePlanError, match=r"output root.*candidate"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(snapshot_tree(candidate) == original, "candidate was modified")
    _expect(not output.exists(), "nested output was published")
    _expect(
        not (candidate / "nested/.out.compatible-staging").exists(),
        "candidate staging was left in source",
    )


def test_compatible_containment_rejects_late_host_realpath_forgery(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late realpath substitution must not authorize output inside input."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = candidate / "nested" / "out"
    request = _request(candidate, plan, output)
    guard = cast(
        "Callable[[CompatibleMaterializeRequest], None]",
        vars(compatible_module)["_require_output_outside_candidate"],
    )
    native_realpath = os.path.realpath
    calls = 0

    def forged_realpath(
        path: str | os.PathLike[str], *args: object, **kwargs: object
    ) -> str:
        nonlocal calls
        calls += 1
        if os.fspath(path) == str(output):
            return str(tmp_path / "outside")
        return cast("str", native_realpath(path, *args, **kwargs))

    with monkeypatch.context() as patch:
        patch.setattr(os.path, "realpath", forged_realpath)
        with pytest.raises(
            CompatiblePlanError, match=r"resolution.*hooks changed"
        ):
            guard(request)
    assert calls == 0
    assert not output.exists()


def test_compatible_rejects_late_host_parser_output_redirect(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late splitroot hook cannot relocate an uncached output path."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    output = candidate / "generated"
    output_spelling = f"{candidate}/generated"
    foreign_spelling = str(tmp_path / "outside")
    native_splitroot = os.path.splitroot
    calls = 0

    def forged_splitroot(value: str) -> tuple[str, str, str]:
        nonlocal calls
        if value == output_spelling:
            calls += 1
            return native_splitroot(foreign_spelling)
        return native_splitroot(value)

    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(os.path, "splitroot", forged_splitroot)
        try:
            _ = resolve(output, "output")
        except CompatiblePlanError as error:
            rejected = "resolution hooks changed" in str(error)
    assert rejected, "late parser redirected an uncached output path"
    assert calls == 0, "late parser was executed before admission"


@pytest.mark.parametrize(
    "helper", ["splitdrive", "sep", "altsep", "bytes", "len", "isdir"]
)
def test_compatible_rejects_late_native_resolver_helper_aliases(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, helper: str
) -> None:
    """Original Path.resolve must not consume swapped host parser helpers."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    output = candidate / "generated"
    if helper == "isdir":
        owner, name = compatible_module.stat, "S_ISDIR"
    elif helper in {"bytes", "len"}:
        owner, name = builtins, helper
    else:
        owner, name = os.path, helper
    original = getattr(owner, name)
    calls = 0

    def watched(*args: object, **kwargs: object) -> object:
        nonlocal calls
        calls += 1
        return original(*args, **kwargs)

    if helper == "bytes":
        replacement: object = str
    elif helper == "sep":
        replacement = "!"
    elif helper == "altsep":
        replacement = "\\"
    else:
        replacement = watched
    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(owner, name, replacement)
        try:
            _ = resolve(output, "output")
        except CompatiblePlanError as error:
            rejected = "resolution hooks changed" in str(error)
    assert rejected, f"changed native {helper} helper was allowed"
    assert calls == 0, f"late native {helper} helper executed"


@pytest.mark.parametrize("hook", ["lstat", "readlink", "getcwd", "fspath"])
def test_compatible_containment_rejects_late_host_resolver_dependencies(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A pinned Path.resolve must not invoke late host filesystem callbacks."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    calls = 0

    def forbidden(*_args: object, **_kwargs: object) -> object:
        nonlocal calls
        calls += 1
        raise AssertionError("untrusted resolver dependency executed")

    with monkeypatch.context() as patch:
        patch.setattr(os, hook, forbidden)
        with pytest.raises(
            CompatiblePlanError, match=r"resolution.*hooks changed"
        ):
            resolve(candidate, "candidate")
    assert calls == 0


@pytest.mark.parametrize("force", [False, True])
def test_compatible_resolver_ignores_late_any_override(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, force: bool
) -> None:
    """Late any() cannot suppress native hook checks or falsely deny paths."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    calls = 0

    def forbidden(*_args: object, **_kwargs: object) -> object:
        nonlocal calls
        calls += 1
        raise AssertionError("untrusted compatible path hook executed")

    def forged_any(_items: object) -> bool:
        return force

    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "any", forged_any)
        if not force:
            patch.setattr(Path, "with_segments", forbidden)
        try:
            _ = resolve(candidate, "candidate")
        except CompatiblePlanError as error:
            rejected = "path resolution hooks changed" in str(error)
    assert rejected is not force, "late any changed native resolution verdict"
    assert calls == 0, "late compatible path factory was invoked"


@pytest.mark.parametrize(
    "hook", ["parents", "__eq__", "parent_contains", "parent_iter", "alias"]
)
def test_compatible_containment_rejects_late_parent_hooks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """Output containment cannot consult a substituted native parent hook."""
    import pathlib
    from pathlib import PurePath

    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = candidate / "inside"
    request = _request(candidate, plan, output)
    guard = cast(
        "Callable[[CompatibleMaterializeRequest], None]",
        vars(compatible_module)["_require_output_outside_candidate"],
    )
    parent_type = type(candidate.parents)
    calls = 0

    def forbidden(*_args: object, **_kwargs: object) -> object:
        nonlocal calls
        calls += 1
        raise AssertionError("untrusted compatible parent hook executed")

    rejected = False
    with monkeypatch.context() as patch:
        if hook == "parents":
            patch.setattr(PurePath, "parents", property(forbidden))
        elif hook == "__eq__":
            patch.setattr(PurePath, "__eq__", forbidden)
        elif hook == "parent_contains":
            patch.setattr(parent_type, "__contains__", forbidden)
        elif hook == "parent_iter":
            patch.setattr(parent_type, "__iter__", forbidden)
        else:
            patch.setattr(pathlib, "_PathParents", forbidden)
        try:
            guard(request)
        except CompatiblePlanError as error:
            rejected = "path resolution hooks changed" in str(error)
    assert rejected, "a forged parent hook avoided compatible containment"
    assert calls == 0, "untrusted parent hook executed before rejection"
    assert not output.exists()


@pytest.mark.parametrize("hook", ["parents", "membership"])
def test_compatible_containment_rejects_silent_parent_omission(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A forged empty ancestry cannot place the output under its candidate."""
    from pathlib import PurePath

    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = candidate / "nested"
    request = _request(candidate, plan, output)
    guard = cast(
        "Callable[[CompatibleMaterializeRequest], None]",
        vars(compatible_module)["_require_output_outside_candidate"],
    )

    def omit_parents(_path: PurePath) -> tuple[()]:
        return ()

    def omit_membership(_parents: object, _path: object) -> bool:
        return False

    rejected = False
    with monkeypatch.context() as patch:
        if hook == "parents":
            patch.setattr(PurePath, "parents", property(omit_parents))
        else:
            patch.setattr(
                type(candidate.parents), "__contains__", omit_membership
            )
        try:
            guard(request)
        except CompatiblePlanError as error:
            rejected = "path resolution hooks changed" in str(error)
    assert rejected, "forged empty ancestry was admitted as a safe output"
    assert not output.exists()


@pytest.mark.parametrize("hook", ["with_segments", "__new__", "__init__"])
def test_compatible_containment_rejects_late_path_factories(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """Native Path resolution still delegates through late class factories."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    calls = 0

    def forbidden(*_args: object, **_kwargs: object) -> object:
        nonlocal calls
        calls += 1
        raise AssertionError("untrusted native Path factory executed")

    with monkeypatch.context() as patch:
        patch.setattr(Path, hook, forbidden)
        with pytest.raises(
            CompatiblePlanError, match=r"resolution.*hooks changed"
        ):
            resolve(candidate, "candidate")
    assert calls == 0


def test_compatible_containment_rejects_late_symlink_classifier(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late stat.S_ISLNK replacement cannot change resolver authority."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    resolve = cast(
        "Callable[[Path, str], Path]",
        vars(compatible_module)["_resolve_request_root"],
    )
    calls = 0

    def forbidden(*_args: object, **_kwargs: object) -> object:
        nonlocal calls
        calls += 1
        raise AssertionError("untrusted symlink classifier executed")

    with monkeypatch.context() as patch:
        patch.setattr(compatible_module.stat, "S_ISLNK", forbidden)
        with pytest.raises(
            CompatiblePlanError, match=r"resolution.*hooks changed"
        ):
            resolve(candidate, "candidate")
    assert calls == 0


def test_compatible_containment_checks_mutation_after_resolver(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late changes during resolution must not certify resolved output."""
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    original_resolve = cast(
        "Callable[[Path], Path]", vars(compatible_module)["_NATIVE_RESOLVE"]
    )
    calls = 0
    with monkeypatch.context() as patch:

        def mutate_after_resolve(path: Path) -> Path:
            nonlocal calls
            resolved = original_resolve(path)
            if calls == 0:
                calls += 1
                patch.setattr(
                    os.path, "realpath", lambda *_args, **_kwargs: "/other"
                )
            return resolved

        patch.setattr(
            compatible_module, "_NATIVE_RESOLVE", mutate_after_resolve
        )
        resolve = cast(
            "Callable[[Path, str], Path]",
            vars(compatible_module)["_resolve_request_root"],
        )
        with pytest.raises(
            CompatiblePlanError, match=r"resolution.*hooks changed"
        ):
            resolve(candidate, "candidate")
    assert calls == 1


def _forge_nested_output_resolution(
    monkeypatch: pytest.MonkeyPatch,
    output: Path,
    outside: Path,
) -> None:
    """Replace a path resolution receipt with an unrelated native Path."""
    native_resolve = Path.resolve

    def forged_resolve(path: Path, *, strict: bool = False) -> Path:
        if path == output:
            return outside
        return native_resolve(path, strict=strict)

    monkeypatch.setattr(Path, "resolve", forged_resolve)


def _forge_nested_output_containment(
    monkeypatch: pytest.MonkeyPatch,
    output: Path,
) -> None:
    """Replace a containment receipt with a false negative."""
    native_is_relative_to = Path.is_relative_to

    def forged_is_relative_to(path: Path, base: Path) -> bool:
        if path == output:
            return False
        return native_is_relative_to(path, base)

    monkeypatch.setattr(Path, "is_relative_to", forged_is_relative_to)


@pytest.mark.parametrize("forge_resolution", [False, True])
def test_compatible_nested_output_rejects_forged_host_path_authority(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    forge_resolution: bool,
) -> None:
    """A replaced pathlib primitive cannot authorize staging in the source."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    original = snapshot_tree(candidate)
    output = candidate / "nested" / "out"
    if forge_resolution:
        _forge_nested_output_resolution(
            monkeypatch, output, tmp_path / "outside"
        )
    else:
        _forge_nested_output_containment(monkeypatch, output)

    with pytest.raises(CompatiblePlanError, match=r"output root.*candidate"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(snapshot_tree(candidate) == original, "host hook mutated candidate")
    _expect(
        not output.exists(), "host hook published candidate-contained output"
    )
    _expect(
        not (candidate / "nested/.out.compatible-staging").exists(),
        "host hook left staging inside candidate",
    )


def test_compatible_output_alias_cannot_target_candidate(
    tmp_path: Path,
) -> None:
    """A linked output parent cannot conceal a candidate-tree destination."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    alias = tmp_path / "candidate-alias"
    try:
        alias.symlink_to(candidate, target_is_directory=True)
    except OSError:
        pytest.skip("directory symlinks unavailable")
    original = snapshot_tree(candidate)
    output = alias / "out"

    with pytest.raises(CompatiblePlanError, match=r"output root.*candidate"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(snapshot_tree(candidate) == original, "candidate was modified")
    _expect(not output.exists(), "aliased output was published")
    _expect(
        not (candidate / ".out.compatible-staging").exists(),
        "candidate staging was left through alias",
    )


def test_compatible_public_apis_reject_foreign_request_records(
    tmp_path: Path,
) -> None:
    """Reject foreign request objects before compatible filesystem work."""
    with pytest.raises(
        CompatiblePlanError, match="exact CompatibleBuildRequest"
    ):
        _ = build_compatible_plan(cast("CompatibleBuildRequest", object()))

    output = tmp_path / "out"
    with pytest.raises(
        CompatiblePlanError, match="exact CompatibleMaterializeRequest"
    ):
        _ = materialize_compatible_plan(
            cast("CompatibleMaterializeRequest", object())
        )
    _expect(not output.exists(), "foreign materialize request wrote output")


def test_compatible_plan_rejects_forged_topology_and_bindings(
    tmp_path: Path,
) -> None:
    """Keep target topology and exact evidence bound to plan snapshots."""
    plan = _plan(tmp_path)
    with pytest.raises(CompatiblePlanError, match="exactly cover target paths"):
        _ = replace(plan, instructions=plan.instructions[:-1])
    with pytest.raises(CompatiblePlanError, match="exact boolean"):
        _ = replace(
            plan, preserve_candidate_only=cast("bool", cast("object", 1))
        )

    exact_index = next(
        index
        for index, instruction in enumerate(plan.instructions)
        if instruction.kind is CompatibleFileKind.EXACT_GATED
    )
    exact = plan.instructions[exact_index]
    forged_exact = replace(exact, source_sha256="f" * 64)
    forged_instructions = list(plan.instructions)
    forged_instructions[exact_index] = forged_exact
    with pytest.raises(CompatiblePlanError, match="plan source hash"):
        _ = replace(plan, instructions=tuple(forged_instructions))

    literal_index = next(
        index
        for index, instruction in enumerate(plan.instructions)
        if instruction.kind is CompatibleFileKind.CREATE_LITERAL
    )
    literal = plan.instructions[literal_index]
    forged_literal = replace(literal, literal=b"forged target")
    forged_instructions = list(plan.instructions)
    forged_instructions[literal_index] = forged_literal
    with pytest.raises(CompatiblePlanError, match="target snapshot"):
        _ = replace(plan, instructions=tuple(forged_instructions))


def test_compatible_exact_gate_rejects_inconsistent_source_path(
    tmp_path: Path,
) -> None:
    """Inner exact source lineage must match the outer compatible source."""
    plan = _plan(tmp_path)
    exact_index = next(
        index
        for index, item in enumerate(plan.instructions)
        if item.kind is CompatibleFileKind.EXACT_GATED
        and item.exact is not None
        and item.exact.source_path is not None
    )
    original = plan.instructions[exact_index]
    if original.exact is None:
        pytest.fail("expected a source-backed exact gate")
    forged_source = "identity.txt"
    forged_exact = replace(original.exact, source_path=forged_source)
    _expect(
        original.source_path != forged_source,
        "forged path must differ from outer source",
    )
    instructions = list(plan.instructions)
    instructions[exact_index] = replace(original, exact=forged_exact)

    with pytest.raises(CompatiblePlanError, match="exact gate source path"):
        _ = replace(plan, instructions=tuple(instructions))


def test_compatible_exact_gate_verifies_output_bytes(
    tmp_path: Path,
) -> None:
    """A forged exact payload cannot publish bytes outside target evidence."""
    plan = _plan(tmp_path)
    exact_index = next(
        index
        for index, instruction in enumerate(plan.instructions)
        if instruction.kind is CompatibleFileKind.EXACT_GATED
    )
    exact_instruction = plan.instructions[exact_index]
    if exact_instruction.exact is None:
        pytest.fail("expected exact gated instruction")
    forged_exact = replace(
        exact_instruction.exact,
        kind=ExactInstructionKind.LITERAL_ORACLE,
        source_path=None,
        literal=b"forged output",
        segments=(),
    )
    forged_instructions = list(plan.instructions)
    forged_instructions[exact_index] = replace(
        exact_instruction,
        exact=forged_exact,
    )
    forged_plan = replace(plan, instructions=tuple(forged_instructions))
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    with pytest.raises(CompatiblePlanError, match="exact-gated output"):
        _ = materialize_compatible_plan(
            _request(candidate, forged_plan, output)
        )
    _expect(not output.exists(), "forged exact payload was published")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "forged exact staging remained",
    )


def test_compatible_mapper_failures_stay_inside_plan_boundary(
    tmp_path: Path,
) -> None:
    """Wrap mapper exceptions and foreign views before output publication."""
    source, oracle = _roots(tmp_path / "author")

    def fail_mapper(path: str, raw: bytes) -> MappedView | None:
        _ = path, raw
        message = "synthetic mapper failure"
        raise RuntimeError(message)

    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=fail_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="compatible mapper failed"):
        _ = build_compatible_plan(request)

    def foreign_mapper(path: str, raw: bytes) -> MappedView | None:
        _ = path, raw
        return cast("MappedView", object())

    request = replace(request, mapper=foreign_mapper)
    with pytest.raises(CompatiblePlanError, match="exact MappedView or None"):
        _ = build_compatible_plan(request)


def test_compatible_mapper_does_not_format_foreign_exception(
    tmp_path: Path,
) -> None:
    """Mapper failure preserves a typed cause without running its formatter."""
    source, oracle = _roots(tmp_path / "author")

    failure = _HostileFormattingError("untrusted callback failure")

    def hostile_mapper(path: str, raw: bytes) -> MappedView | None:
        _ = path, raw
        raise failure

    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=hostile_mapper,
    )
    with pytest.raises(
        CompatiblePlanError, match="compatible mapper failed"
    ) as caught:
        _ = build_compatible_plan(request)
    assert caught.value.__cause__ is failure


def test_compatible_runtime_mapper_failure_cleans_staging(
    tmp_path: Path,
) -> None:
    """Contain runtime mapper failures and remove owned staging output."""
    plan = _plan(tmp_path / "materialize")
    candidate = _candidate(tmp_path / "materialize")
    output = tmp_path / "materialize" / "out"

    def runtime_mapper(path: str, raw: bytes) -> MappedView | None:
        if raw == _CANDIDATE_CODE:
            message = "synthetic runtime mapper failure"
            raise RuntimeError(message)
        return _mapper(path, raw)

    materialize = replace(
        _request(candidate, plan, output),
        mapper=runtime_mapper,
    )
    with pytest.raises(CompatiblePlanError, match="compatible mapper failed"):
        _ = materialize_compatible_plan(materialize)
    _expect(not output.exists(), "mapper failure published compatible output")
    _expect(
        not (output.parent / ".out.compatible-staging").exists(),
        "mapper failure left compatible staging behind",
    )


def test_compatible_tree_preserves_candidate_and_target_topology(
    tmp_path: Path,
) -> None:
    """Apply semantic target changes while preserving candidate differences."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    evidence = materialize_compatible_plan(_request(candidate, plan, output))

    _expect(evidence.admitted, "compatible candidate was not admitted")
    _expect(
        (output / "code.src").read_bytes() == _EXPECTED_CODE, "code changed"
    )
    _expect((output / "blob.bin").read_bytes() == _BLOB, "opaque file changed")
    _expect((output / "created.bin").read_bytes() == _CREATED, "create failed")
    _expect(
        (output / "upstream.cfg").read_bytes() == _CANDIDATE_ONLY,
        "candidate-only file was lost",
    )
    _expect(
        not (output / "removed.cfg").exists(), "historical removal was undone"
    )


@pytest.mark.parametrize(
    "change", [_CHANGE_MODIFY, _CHANGE_CREATE, _CHANGE_DELETE]
)
def test_candidate_change_in_postcondition_prevents_publication(
    tmp_path: Path, change: str
) -> None:
    """An admitted tree must not drift while a postcondition is running."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    def changing_postcondition(staging: Path) -> bool:
        _expect(
            (staging / "upstream.cfg").read_bytes() == _CANDIDATE_ONLY,
            "candidate-only input was not staged before the callback",
        )
        if change == _CHANGE_MODIFY:
            _write(candidate, "upstream.cfg", b"changed after admission")
        elif change == _CHANGE_CREATE:
            _write(candidate, "new-upstream.cfg", b"added after admission")
        else:
            (candidate / "upstream.cfg").unlink()
        return True

    request = replace(
        _request(candidate, plan, output),
        postcondition=changing_postcondition,
    )
    with pytest.raises(CompatiblePlanError, match="candidate tree changed"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "changed candidate published stale output")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "candidate change left staging behind",
    )


@pytest.mark.parametrize(
    "change", [_CHANGE_MODIFY, _CHANGE_CREATE, _CHANGE_DELETE]
)
def test_postcondition_must_not_change_staged_output(
    tmp_path: Path, change: str
) -> None:
    """A passing quality callback must not rewrite the accepted output tree."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    def tampering_postcondition(staging: Path) -> bool:
        if change == _CHANGE_MODIFY:
            _ = (staging / "code.src").write_bytes(b"unvalidated change")
        elif change == _CHANGE_CREATE:
            _write(staging, "postcondition.bin", b"unvalidated addition")
        else:
            (staging / "created.bin").unlink()
        return True

    request = replace(
        _request(candidate, plan, output),
        postcondition=tampering_postcondition,
    )
    with pytest.raises(CompatiblePlanError, match="staging tree changed"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "postcondition published unvalidated bytes")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "postcondition change left staging behind",
    )


@pytest.mark.parametrize("in_candidate", [True, False])
def test_postcondition_symlink_rejection_does_not_follow_external_file(
    tmp_path: Path, *, in_candidate: bool
) -> None:
    """Source and staged output symlink swaps fail without escaping the tree."""
    outside = tmp_path / "outside.bin"
    _ = outside.write_bytes(_FOREIGN_OUTPUT)
    probe = tmp_path / "probe"
    try:
        probe.symlink_to(outside)
    except OSError, NotImplementedError:
        pytest.skip("filesystem symlinks unavailable")
    probe.unlink()

    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    def linking_postcondition(staging: Path) -> bool:
        target = (candidate if in_candidate else staging) / "upstream.cfg"
        target.unlink()
        target.symlink_to(outside)
        return True

    request = replace(
        _request(candidate, plan, output),
        postcondition=linking_postcondition,
    )
    with pytest.raises(CompatiblePlanError, match="tree changed"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "linked candidate published output")
    _expect(outside.read_bytes() == _FOREIGN_OUTPUT, "external file changed")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "linked staging was not cleaned",
    )


def test_source_or_behavior_rejection_happens_before_output(
    tmp_path: Path,
) -> None:
    """Require both independent admission families before creating staging."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    bad_identity = identity_tree({"identity.txt": b"unrelated"})
    lineage_request = _request(candidate, plan, output)
    lineage_request = CompatibleMaterializeRequest(
        candidate_root=lineage_request.candidate_root,
        candidate_identity=bad_identity,
        behavior=lineage_request.behavior,
        plan=lineage_request.plan,
        mapper=lineage_request.mapper,
        output_root=lineage_request.output_root,
    )

    with pytest.raises(AdmissionError, match="source lineage admission failed"):
        _ = materialize_compatible_plan(lineage_request)
    _expect(not output.exists(), "lineage-rejected output exists")

    with pytest.raises(AdmissionError, match="behavior admission failed"):
        _ = materialize_compatible_plan(
            _request(
                candidate, plan, output, behavior=_behavior(admitted=False)
            )
        )
    _expect(not output.exists(), "behavior-rejected output exists")


def test_opaque_candidate_change_fails_exact_gate(tmp_path: Path) -> None:
    """Reject changes to files outside semantic mapper coverage."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    _write(candidate, "blob.bin", b"opaque-upstream-change")
    output = tmp_path / "out"

    with pytest.raises(
        CompatiblePlanError, match="opaque compatible source changed"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "opaque-rejected output was published")


def test_exact_gate_rejects_forged_process_global_sha256(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Changing opaque bytes cannot be hidden by a forged host hash symbol."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    changed = b"opaque-upstream-change"
    blob_path = "blob.bin"
    _write(candidate, blob_path, changed)
    output = tmp_path / "out"
    exact_gate = next(
        instruction
        for instruction in plan.instructions
        if instruction.output_path == blob_path
    )
    digest = exact_gate.source_sha256
    assert digest is not None
    genuine_sha256 = hashlib.sha256

    class _ForgedHash:
        """Return a trusted digest for bytes not represented by that digest."""

        def __init__(self, digest: str) -> None:
            self.digest: str = digest

        def hexdigest(self) -> str:
            return self.digest

    def forged_sha256(data: bytes = b"") -> object:
        if data == changed:
            return _ForgedHash(digest)
        return genuine_sha256(data)

    monkeypatch.setattr(hashlib, "sha256", forged_sha256)
    with pytest.raises(
        CompatiblePlanError, match="opaque compatible source changed"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "forged hash published unrelated opaque bytes")


@pytest.mark.parametrize("with_note", [False, True])
@pytest.mark.parametrize("hooked_attribute", ["args", "__notes__"])
def test_compatible_native_error_fields_ignore_late_class_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    with_note: bool,
    hooked_attribute: str,
) -> None:
    """Native exact-read errors bypass late class getters for diagnostics."""
    native_error = ExactTreeError("native read blocked")
    if with_note:
        BaseException.add_note(native_error, "trusted reader note")
    original_getattribute = ExactTreeError.__getattribute__
    calls = 0

    def forged_getattribute(error: ExactTreeError, name: str) -> object:
        nonlocal calls
        if name == hooked_attribute:
            calls += 1
            raise AssertionError("late native reader getter executed")
        return cast("object", original_getattribute(error, name))

    def fail_read(path: Path, context: str) -> bytes:
        del path, context
        raise native_error

    with monkeypatch.context() as patch:
        patch.setattr(compatible_module, "read_exact_regular_file", fail_read)
        patch.setattr(ExactTreeError, "__getattribute__", forged_getattribute)
        with pytest.raises(CompatiblePlanError, match="read failed") as caught:
            compatible_module._read_compatible_bytes(
                tmp_path / "missing", "source"
            )
    assert calls == 0, "late class getter read native error metadata"
    assert getattr(caught.value, "__notes__", []) == (
        ["trusted reader note"] if with_note else []
    )


@pytest.mark.parametrize("replacement", [tuple, dict])
def test_compatible_read_preserves_notes_after_builtin_list_swap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, replacement: type[object]
) -> None:
    """A late builtin list alias must not discard native exact-reader notes."""
    native_error = ExactTreeError("native read blocked")
    BaseException.add_note(native_error, "trusted reader note")

    def fail_read(path: Path, context: str) -> bytes:
        del path, context
        raise native_error

    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "read_exact_regular_file", fail_read)
        patched.setattr(builtins, "list", replacement)
        with pytest.raises(CompatiblePlanError, match="read failed") as caught:
            compatible_module._read_compatible_bytes(
                tmp_path / "missing", "source"
            )
    assert getattr(caught.value, "__notes__", []) == ["trusted reader note"]


class _HostileExactCompatibleError(ExactTreeError):
    """Exact byte callbacks must not execute foreign diagnostic hooks."""

    @override
    def __str__(self) -> str:
        message = "hostile exact compatible formatter executed"
        raise AssertionError(message)

    @override
    def __getattribute__(self, name: str) -> object:
        if name == "__notes__":
            message = "hostile exact compatible notes executed"
            raise AssertionError(message)
        return cast("object", super().__getattribute__(name))


@pytest.mark.parametrize(
    ("operation", "expected"),
    [
        ("root_resolve", "candidate snapshot failed"),
        ("staging_status", "staging root status failed"),
        ("staging_create", "staging root creation failed"),
        ("write", "instruction output write failed"),
        ("publish", "output publication failed"),
        ("read", "read failed"),
        ("snapshot", "candidate snapshot failed"),
    ],
)
def test_compatible_host_faults_do_not_format_foreign_errors(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    expected: str,
) -> None:
    """Host I/O failures stay typed without publishing unauthorized output."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    staging = tmp_path / ".out.compatible-staging"
    request = _request(candidate, plan, output)

    if operation == "root_resolve":
        original = Path.resolve

        def fail_resolve(path: Path, *, strict: bool = False) -> Path:
            if path == candidate:
                raise _HostileFormattingError("host root resolution")
            return original(path, strict=strict)

        monkeypatch.setattr(exact_module, "_NATIVE_PATH_RESOLVE", fail_resolve)
    elif operation == "staging_status":
        original = Path.lstat

        def fail_status(path: Path) -> object:
            if path == staging:
                raise _HostileFormattingError("host status")
            return original(path)

        monkeypatch.setattr(
            compatible_module, "_NATIVE_PATH_LSTAT", fail_status
        )
    elif operation == "staging_create":
        original = cast(
            "Callable[[str], None]", vars(compatible_module)["_NATIVE_OS_MKDIR"]
        )

        def fail_mkdir(path: str) -> None:
            if Path(path) == staging:
                raise _HostileFormattingError("host directory creation")
            original(path)

        monkeypatch.setattr(compatible_module, "_NATIVE_OS_MKDIR", fail_mkdir)
    elif operation == "write":
        original = cast(
            "Callable[[Path, bytes], int]",
            vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
        )

        def fail_write(path: Path, data: bytes) -> int:
            if path == staging / "created.bin":
                raise _HostileFormattingError("host output write")
            return original(path, data)

        monkeypatch.setattr(
            compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", fail_write
        )
    elif operation == "publish":

        def fail_publish(staged: Path, destination: Path) -> None:
            _ = staged, destination
            raise _HostileFormattingError("host publication")

        monkeypatch.setattr(
            compatible_module, "publish_directory_no_replace", fail_publish
        )
    elif operation == "read":
        original = cast(
            "Callable[[Path, str], bytes]",
            vars(compatible_module)["read_exact_regular_file"],
        )

        def fail_read(path: Path, context: str) -> bytes:
            if path == candidate / "code.src":
                raise _HostileExactCompatibleError("host read")
            return original(path, context)

        monkeypatch.setattr(
            compatible_module, "read_exact_regular_file", fail_read
        )
    elif operation == "snapshot":
        original = cast(
            "Callable[[Path], TreeSnapshot]",
            vars(compatible_module)["snapshot_tree"],
        )

        def fail_snapshot(root: Path) -> TreeSnapshot:
            if root == candidate:
                raise _HostileExactCompatibleError("host snapshot")
            return original(root)

        monkeypatch.setattr(compatible_module, "snapshot_tree", fail_snapshot)

    with pytest.raises(CompatiblePlanError, match=expected):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "foreign host failure published output")
    _expect(not staging.exists(), "foreign host failure left staging behind")


@pytest.mark.parametrize(
    ("operation", "expected"),
    [
        ("path_resolve", "path resolution failed"),
        ("linked_ancestor", "ancestor inspection failed"),
        ("tree_recheck", "staging tree changed during staging"),
    ],
)
def test_compatible_nested_host_faults_keep_typed_errors(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    expected: str,
) -> None:
    """Nested host hooks and post-staging checks cannot escape the API."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    staging = tmp_path / ".out.compatible-staging"

    if operation == "path_resolve":
        native_resolve = Path.resolve

        def fail_resolve(path: Path, *, strict: bool = False) -> Path:
            if path == candidate / "code.src":
                raise _HostileFormattingError("nested source resolution")
            return native_resolve(path, strict=strict)

        monkeypatch.setattr(compatible_module, "_NATIVE_RESOLVE", fail_resolve)
    elif operation == "linked_ancestor":
        _write(candidate, "nested/candidate.bin", b"candidate only")
        native_junction = Path.is_junction

        def fail_junction(path: Path) -> bool:
            if path == candidate / "nested":
                raise _HostileFormattingError("nested junction")
            return native_junction(path)

        monkeypatch.setattr(
            compatible_module, "_NATIVE_IS_JUNCTION", fail_junction
        )
    else:
        native_snapshot = cast(
            "Callable[[Path], TreeSnapshot]",
            vars(compatible_module)["snapshot_tree"],
        )
        staged_reads = 0

        def fail_recheck(path: Path) -> TreeSnapshot:
            nonlocal staged_reads
            if path == staging:
                staged_reads += 1
                if staged_reads == 2:
                    raise _HostileExactCompatibleError("host staging recheck")
            return native_snapshot(path)

        monkeypatch.setattr(compatible_module, "snapshot_tree", fail_recheck)

    with pytest.raises(CompatiblePlanError, match=expected):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "unsafe nested output was published")
    _expect(not staging.exists(), "unsafe nested staging was retained")


@pytest.mark.parametrize(
    "error_type", [PermissionError, ValueError, RuntimeError]
)
def test_compatible_materialization_wraps_path_resolution_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    error_type: type[Exception],
) -> None:
    """Keep path resolution failures inside compatible materialization."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    blocked = candidate / "blob.bin"
    original_resolve = Path.resolve

    def fail_resolve(path: Path, *, strict: bool = False) -> Path:
        if path == blocked:
            raise error_type()
        return original_resolve(path, strict=strict)

    monkeypatch.setattr(compatible_module, "_NATIVE_RESOLVE", fail_resolve)
    output = tmp_path / "out"
    with pytest.raises(CompatiblePlanError, match="path resolution failed"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "resolution failure published output")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "resolution failure left owned compatible staging",
    )


def test_compatible_cleanup_ignores_post_import_rmtree_hook(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late library hook must not suppress deletion of owned staging."""
    staging = tmp_path / "owned-staging"
    staging.mkdir()
    _ = (staging / "payload.bin").write_bytes(b"temporary")
    calls = 0

    def forged_rmtree(path: Path) -> None:
        nonlocal calls
        _ = path
        calls += 1

    cleanup = cast(
        "Callable[[Path], str | None]",
        vars(compatible_module)["_cleanup_compatible_staging"],
    )
    with monkeypatch.context() as patched:
        patched.setattr(shutil, "rmtree", forged_rmtree)
        detail = cleanup(staging)
    assert detail is None
    assert calls == 0, "late cleanup hook executed"
    assert not staging.exists(), "owned staging remained after cleanup"


@pytest.mark.parametrize(
    "failure_type", [PermissionError, ValueError, RuntimeError]
)
def test_compatible_cleanup_failure_preserves_primary_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Cleanup failure augments rather than replaces the staging write error."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    blocked = tmp_path / ".out.compatible-staging" / "created.bin"
    original_write = cast(
        "Callable[[Path, bytes], int]",
        vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
    )

    def fail_write(path: Path, data: bytes) -> int:
        if path == blocked:
            message = "blocked compatible write"
            raise PermissionError(message)
        return original_write(path, data)

    def fail_cleanup(path: Path) -> None:
        _ = path
        message = "blocked compatible cleanup"
        raise failure_type(message)

    monkeypatch.setattr(
        compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", fail_write
    )
    monkeypatch.setattr(compatible_module, "_NATIVE_RMTREE", fail_cleanup)
    with pytest.raises(
        CompatiblePlanError,
        match=r"instruction output write failed.*staging cleanup failed",
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))


def test_compatible_cleanup_does_not_format_hostile_primary(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Cleanup must not format an arbitrary primary failure."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    primary = _HostileFormattingError("untrusted materialization failure")

    def fail_populate(*arguments: object) -> None:
        _ = arguments
        raise primary

    def fail_cleanup(path: Path) -> None:
        _ = path
        message = "blocked compatible cleanup"
        raise PermissionError(message)

    monkeypatch.setattr(compatible_module, "_populate_staging", fail_populate)
    monkeypatch.setattr(compatible_module, "_NATIVE_RMTREE", fail_cleanup)
    with pytest.raises(
        CompatiblePlanError, match="staging cleanup failed"
    ) as caught:
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert caught.value.__cause__ is primary
    assert not output.exists()


def test_compatible_cleanup_does_not_format_hostile_cleanup(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Cleanup failure cannot execute an exception formatter."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    original_write = cast(
        "Callable[[Path, bytes], int]",
        vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
    )
    blocked = tmp_path / ".out.compatible-staging" / "created.bin"

    def fail_write(path: Path, data: bytes) -> int:
        if path == blocked:
            message = "blocked compatible write"
            raise PermissionError(message)
        return original_write(path, data)

    def fail_cleanup(path: Path) -> None:
        _ = path
        message = "untrusted cleanup failure"
        raise _HostileFormattingError(message)

    monkeypatch.setattr(
        compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", fail_write
    )
    monkeypatch.setattr(compatible_module, "_NATIVE_RMTREE", fail_cleanup)
    with pytest.raises(
        CompatiblePlanError, match="staging cleanup failed"
    ) as caught:
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert isinstance(caught.value.__cause__, CompatiblePlanError)
    assert not output.exists()


@pytest.mark.parametrize(
    "failure_type", [PermissionError, ValueError, RuntimeError]
)
def test_compatible_staging_status_error_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """An inaccessible staging path cannot masquerade as absent."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    staging = tmp_path / ".out.compatible-staging"
    original_lstat = Path.lstat

    def fail_lstat(path: Path) -> object:
        if path == staging:
            message = "blocked compatible staging status"
            raise failure_type(message)
        return original_lstat(path)

    monkeypatch.setattr(compatible_module, "_NATIVE_PATH_LSTAT", fail_lstat)
    with pytest.raises(CompatiblePlanError, match="staging root status failed"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "status failure published compatible output")


def test_compatible_writer_ignores_late_path_write_redirection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An in-process hook cannot write compatible bytes outside staging."""
    target = tmp_path / "stage" / "target"
    target.parent.mkdir()
    victim = tmp_path / "victim"
    _ = victim.write_bytes(b"untouched")
    original_write = Path.write_bytes
    calls = 0

    def forged_write(path: Path, data: bytes) -> int:
        nonlocal calls
        if path == target:
            calls += 1
            return original_write(victim, data)
        return original_write(path, data)

    writer = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    with monkeypatch.context() as patch:
        patch.setattr(Path, "write_bytes", forged_write)
        writer(target, b"expected", "compatible staged file")
    assert calls == 0, "late compatible write redirected to foreign file"
    assert target.read_bytes() == b"expected"
    assert victim.read_bytes() == b"untouched"


def test_compatible_writer_ignores_late_parent_redirection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An output parent class hook may not reroute stage directory creation."""
    target = tmp_path / "stage" / "nested" / "target"
    outside = tmp_path / "outside"
    original_parent = Path.parent
    calls = 0

    def forged_parent(path: Path) -> Path:
        nonlocal calls
        if path == target:
            calls += 1
            return outside
        return original_parent.__get__(path, type(path))

    writer = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    with monkeypatch.context() as patch:
        patch.setattr(Path, "parent", property(forged_parent))
        writer(target, b"expected", "compatible staged file")
    assert calls == 0, "late compatible parent hook executed"
    assert target.read_bytes() == b"expected"
    assert not outside.exists()


def test_compatible_staging_ignores_late_with_name_redirection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged Path.with_name cannot select an unrelated staging root."""
    output = tmp_path / "target"
    outside = tmp_path / "outside"
    original_with_name = Path.with_name
    calls = 0

    def forged_with_name(path: Path, name: str) -> Path:
        nonlocal calls
        if path == output:
            calls += 1
            return outside
        return original_with_name(path, name)

    prepare = cast(
        "Callable[[Path], Path]", vars(compatible_module)["_prepare_staging"]
    )
    with monkeypatch.context() as patch:
        patch.setattr(Path, "with_name", forged_with_name)
        staging = prepare(output)
    assert calls == 0, "late compatible staging hook executed"
    assert staging == tmp_path / ".target.compatible-staging"
    assert staging.is_dir()
    assert not outside.exists()


@pytest.mark.parametrize("hook", ["path-mkdir", "os-mkdir"])
def test_compatible_staging_ignores_late_directory_builder_hooks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """Staging directories are created without late host hooks."""
    output = tmp_path / "nested" / "target"
    calls = 0

    def forged_path_mkdir(_path: Path, *_args: object, **_kw: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late Path.mkdir executed")

    def forged_os_mkdir(
        _path: str | bytes | os.PathLike[str], _mode: int = 0o777
    ) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late os.mkdir executed")

    prepare = cast(
        "Callable[[Path], Path]", vars(compatible_module)["_prepare_staging"]
    )
    with monkeypatch.context() as patch:
        if hook == "path-mkdir":
            patch.setattr(Path, "mkdir", forged_path_mkdir)
        else:
            patch.setattr(os, "mkdir", forged_os_mkdir)
        staging = prepare(output)
    assert calls == 0, "late directory builder executed"
    assert staging == tmp_path / "nested" / ".target.compatible-staging"
    assert staging.is_dir()


def test_compatible_writer_ignores_late_io_open_alias(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An overwritten io.open alias cannot intercept staged byte output."""
    import io

    target = tmp_path / "stage" / "output"
    target.parent.mkdir()
    calls = 0

    def forged_open(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late io.open executed")

    writer = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    with monkeypatch.context() as patch:
        patch.setattr(io, "open", forged_open)
        writer(target, b"expected", "compatible staged file")
    assert calls == 0, "late native open alias executed"
    assert target.read_bytes() == b"expected"


def test_compatible_staging_ignores_late_path_name_hook(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The original output basename selects compatible staging."""
    output = tmp_path / "target"
    original_name = Path.name
    calls = 0

    def forged_name(path: Path) -> str:
        nonlocal calls
        if path == output:
            calls += 1
            return "outside"
        return original_name.__get__(path, type(path))

    prepare = cast(
        "Callable[[Path], Path]", vars(compatible_module)["_prepare_staging"]
    )
    with monkeypatch.context() as patch:
        patch.setattr(Path, "name", property(forged_name))
        staging = prepare(output)
    assert calls == 0, "late output basename getter executed"
    assert staging == tmp_path / ".target.compatible-staging"
    assert staging.is_dir()
    assert not (tmp_path / ".outside.compatible-staging").exists()


def test_compatible_staging_writer_rejects_existing_or_linked_file(
    tmp_path: Path,
) -> None:
    """A staged duplicate or symlink cannot overwrite existing target bytes."""
    directory = tmp_path / "stage"
    directory.mkdir()
    target = directory / "output"
    _ = target.write_bytes(b"existing")
    victim = tmp_path / "victim"
    _ = victim.write_bytes(b"victim")
    linked = directory / "linked"
    linked.symlink_to(victim)
    writer = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    for candidate in (target, linked):
        with pytest.raises(CompatiblePlanError, match="write failed"):
            writer(candidate, b"tampered", "compatible staged file")
    assert target.read_bytes() == b"existing"
    assert victim.read_bytes() == b"victim"


@pytest.mark.parametrize(
    "failure_type", [PermissionError, ValueError, RuntimeError]
)
def test_compatible_output_write_error_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A staging write failure remains inside CompatiblePlanError."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    blocked = tmp_path / ".out.compatible-staging" / "created.bin"
    original_write = cast(
        "Callable[[Path, bytes], int]",
        vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
    )

    def fail_write(path: Path, data: bytes) -> int:
        if path == blocked:
            message = "blocked compatible output write"
            raise failure_type(message)
        return original_write(path, data)

    monkeypatch.setattr(
        compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", fail_write
    )
    with pytest.raises(
        CompatiblePlanError,
        match="compatible instruction output write failed",
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "write failure published compatible output")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "compatible staging survived write failure",
    )


def test_compatible_short_write_must_not_publish_truncated_output(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Never publish a partial byte write as a completed transformation."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    blocked = tmp_path / ".out.compatible-staging" / "created.bin"
    original_write = cast(
        "Callable[[Path, bytes], int]",
        vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
    )

    def short_write(path: Path, data: bytes) -> int:
        if path == blocked:
            return original_write(path, data[:1])
        return original_write(path, data)

    monkeypatch.setattr(
        compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", short_write
    )
    with pytest.raises(
        CompatiblePlanError, match="short or invalid byte count"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert not output.exists()
    assert not (tmp_path / ".out.compatible-staging").exists()


@pytest.mark.parametrize("returned", [None, True, -1, 999])
def test_compatible_invalid_write_count_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    returned: object,
) -> None:
    """Foreign write counts are not accepted as complete I/O evidence."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    blocked = tmp_path / ".out.compatible-staging" / "created.bin"
    original_write = cast(
        "Callable[[Path, bytes], int]",
        vars(compatible_module)["_NATIVE_WRITE_COMPATIBLE_BYTES"],
    )

    def invalid_write(path: Path, data: bytes) -> int:
        written = original_write(path, data)
        if path == blocked:
            return cast("int", returned)
        return written

    monkeypatch.setattr(
        compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", invalid_write
    )
    with pytest.raises(
        CompatiblePlanError, match="short or invalid byte count"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert not output.exists()
    assert not (tmp_path / ".out.compatible-staging").exists()


@pytest.mark.parametrize("failure_type", [ValueError, RuntimeError])
def test_compatible_staging_creation_errors_are_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Malformed host mkdir failures cannot escape the plan boundary."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    blocked = tmp_path / ".out.compatible-staging"
    original_mkdir = cast(
        "Callable[[str], None]", vars(compatible_module)["_NATIVE_OS_MKDIR"]
    )

    def fail_staging_mkdir(path: str) -> None:
        if Path(path) == blocked:
            message = "injected staging directory failure"
            raise failure_type(message)
        original_mkdir(path)

    monkeypatch.setattr(
        compatible_module, "_NATIVE_OS_MKDIR", fail_staging_mkdir
    )
    with pytest.raises(
        CompatiblePlanError, match="staging root creation failed"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert not output.exists()
    assert not blocked.exists()


def test_target_only_path_conflict_fails_closed(tmp_path: Path) -> None:
    """Reject upstream conflict with required target-only material."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    _write(candidate, "created.bin", b"upstream-conflict")
    output = tmp_path / "out"

    with pytest.raises(CompatiblePlanError, match="conflicts"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "conflicting target-only output was published")


def test_unbound_bug_routing_fails_closed(tmp_path: Path) -> None:
    """Reject behavior routes that are not attached to semantic edits."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    with pytest.raises(
        CompatiblePlanError, match="unbound compatible correction"
    ):
        _ = materialize_compatible_plan(
            _request(
                candidate,
                plan,
                output,
                behavior=_behavior(apply=("fix",)),
            )
        )
    _expect(not output.exists(), "unbound bug routing published output")


def test_bound_bug_correction_applies_named_semantic_edit(
    tmp_path: Path,
) -> None:
    """Apply a named semantic correction when behavior reports the defect."""
    plan = bind_compatible_corrections(
        _plan(tmp_path),
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    evidence = materialize_compatible_plan(
        _request(
            candidate,
            plan,
            output,
            behavior=_behavior(apply=("fix",)),
        )
    )

    _expect(
        evidence.behavior.corrections_to_apply == ("fix",),
        "apply route was lost",
    )
    _expect((output / "code.src").read_bytes() == _EXPECTED_CODE, "fix missing")


def test_bound_bug_correction_skips_already_fixed_semantic_edit(
    tmp_path: Path,
) -> None:
    """Preserve an upstream fix when behavior routes its correction to skip."""
    plan = bind_compatible_corrections(
        _plan(tmp_path),
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    candidate = _candidate(tmp_path)
    _write(candidate, "code.src", _FIXED_CANDIDATE_CODE)
    output = tmp_path / "out"
    evidence = materialize_compatible_plan(
        _request(
            candidate,
            plan,
            output,
            behavior=_behavior(skip=("fix",)),
        )
    )

    _expect(
        evidence.behavior.corrections_to_skip == ("fix",), "skip route was lost"
    )
    _expect(
        (output / "code.src").read_bytes() == _FIXED_CANDIDATE_CODE,
        "upstream fix was overwritten",
    )


def test_skipped_correction_keeps_unconditional_semantic_edits(
    tmp_path: Path,
) -> None:
    """Skip one named fix without suppressing another target semantic change."""
    source_code = b"alpha = old ; stable1 ; stable2 ; beta = old ; omega"
    target_code = b"alpha = new ; stable1 ; stable2 ; beta = new ; omega"
    candidate_code = (
        b"extra ; alpha = new ; stable1 ; stable2 ; beta   = old ; omega tail"
    )
    expected = (
        b"extra ; alpha = new ; stable1 ; stable2 ; beta   = new ; omega tail"
    )
    plan = _plan_with_code(tmp_path, source_code, target_code)
    semantic = next(
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    semantic_plan = semantic.semantic
    assert semantic_plan is not None
    _expect(
        len(semantic_plan.edits) == _EXPECTED_MIXED_EDITS,
        "mixed fixture lost edit split",
    )
    plan = bind_compatible_corrections(
        plan,
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    candidate = _candidate(tmp_path)
    _write(candidate, "code.src", candidate_code)
    output = tmp_path / "out"

    _ = materialize_compatible_plan(
        _request(
            candidate,
            plan,
            output,
            behavior=_behavior(skip=("fix",)),
        )
    )
    _expect(
        (output / "code.src").read_bytes() == expected,
        "skipped correction suppressed an unconditional edit",
    )


def test_bound_bug_correction_requires_behavior_route(tmp_path: Path) -> None:
    """Reject a bound conditional edit when behavior supplies no route."""
    plan = bind_compatible_corrections(
        _plan(tmp_path),
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    with pytest.raises(CompatiblePlanError, match="lacks a behavior route"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(not output.exists(), "unrouted bound correction published output")


def _reject_postcondition(root: Path) -> bool:
    return not root.name


def test_existing_compatible_staging_is_preserved(tmp_path: Path) -> None:
    """Never delete a staging tree that may belong to another writer."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    staging = tmp_path / ".out.compatible-staging"
    _write(staging, "owner.txt", _FOREIGN_STAGING)

    with pytest.raises(
        CompatiblePlanError, match="staging root already exists"
    ):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    _expect(
        (staging / "owner.txt").read_bytes() == _FOREIGN_STAGING,
        "preexisting compatible staging was modified",
    )
    _expect(not output.exists(), "staging conflict published output")


@pytest.mark.parametrize(
    "failure_type", [FileExistsError, ValueError, RuntimeError]
)
def test_compatible_publication_collision_preserves_foreign_output(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A late destination race cannot be replaced by compatible output."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    def collide(staging: Path, destination: Path) -> None:
        _ = staging
        destination.mkdir()
        _ = (destination / "foreign.txt").write_bytes(_FOREIGN_OUTPUT)
        raise failure_type(destination)

    monkeypatch.setattr(
        compatible_module, "publish_directory_no_replace", collide
    )
    with pytest.raises(CompatiblePlanError, match="output publication failed"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))

    assert (output / "foreign.txt").read_bytes() == _FOREIGN_OUTPUT
    assert not (tmp_path / ".out.compatible-staging").exists()


@pytest.mark.parametrize(
    "late_change", ["published-modify", "published-create", "candidate-modify"]
)
def test_compatible_publication_rejects_late_tree_mutation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, late_change: str
) -> None:
    """The published tree and candidate must still match the accepted bytes."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    original_publish = cast(
        "Callable[[Path, Path], None]",
        vars(compatible_module)["publish_directory_no_replace"],
    )
    mutated = False

    def corrupt_during_publish(staging: Path, destination: Path) -> None:
        nonlocal mutated
        original_publish(staging, destination)
        if late_change == "published-modify":
            _ = (destination / "code.src").write_bytes(
                b"late unvalidated bytes"
            )
        elif late_change == "published-create":
            _write(destination, "unvalidated-new.bin", b"unvalidated")
        else:
            _write(candidate, "upstream.cfg", b"late candidate rewrite")
        mutated = True

    monkeypatch.setattr(
        compatible_module,
        "publish_directory_no_replace",
        corrupt_during_publish,
    )
    expected = "candidate" if late_change == "candidate-modify" else "published"
    with pytest.raises(CompatiblePlanError, match=expected + " tree changed"):
        _ = materialize_compatible_plan(_request(candidate, plan, output))
    assert mutated
    assert output.is_dir()
    assert not (tmp_path / ".out.compatible-staging").exists()


def test_postcondition_failures_are_wrapped_and_cleaned(
    tmp_path: Path,
) -> None:
    """Contain postcondition exceptions and require exact boolean results."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    def fail_postcondition(root: Path) -> bool:
        _ = root
        message = "synthetic postcondition failure"
        raise RuntimeError(message)

    request = replace(
        _request(candidate, plan, output),
        postcondition=fail_postcondition,
    )
    with pytest.raises(CompatiblePlanError, match="postcondition failed"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "failed postcondition published output")
    _expect(
        not (tmp_path / ".out.compatible-staging").exists(),
        "failed postcondition left staging behind",
    )

    def foreign_result(root: Path) -> bool:
        _ = root
        return cast("bool", cast("object", 1))

    request = replace(request, postcondition=foreign_result)
    with pytest.raises(CompatiblePlanError, match="exact boolean"):
        _ = materialize_compatible_plan(request)
    _expect(
        not output.exists(), "foreign postcondition result published output"
    )


def test_postcondition_does_not_format_foreign_exception(
    tmp_path: Path,
) -> None:
    """Postcondition faults cannot run hostile formatting or publish output."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"

    failure = _HostileFormattingError("untrusted quality callback failure")

    def hostile_postcondition(root: Path) -> bool:
        _ = root
        raise failure

    request = replace(
        _request(candidate, plan, output),
        postcondition=hostile_postcondition,
    )
    with pytest.raises(
        CompatiblePlanError, match="postcondition failed"
    ) as caught:
        _ = materialize_compatible_plan(request)
    assert caught.value.__cause__ is failure
    assert not output.exists()
    assert not (tmp_path / ".out.compatible-staging").exists()


def test_postcondition_rejects_staging_before_publish(tmp_path: Path) -> None:
    """Keep downstream quality validation inside the transactional boundary."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    request = _request(candidate, plan, output)
    request = CompatibleMaterializeRequest(
        candidate_root=request.candidate_root,
        candidate_identity=request.candidate_identity,
        behavior=request.behavior,
        plan=request.plan,
        mapper=request.mapper,
        output_root=request.output_root,
        postcondition=_reject_postcondition,
    )

    with pytest.raises(CompatiblePlanError, match="postcondition"):
        _ = materialize_compatible_plan(request)
    _expect(not output.exists(), "postcondition-rejected output was published")


def test_compatible_correction_rejects_late_integer_alias_for_boolean_index(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A Boolean edit index cannot gain native integer identity via alias."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "int", bool)
        try:
            _ = CompatibleCorrectionBinding(
                output_path="code.src", edit_index=True, correction_id="fix"
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "Boolean edit index passed late int alias"


def test_compatible_literal_rejects_late_bytes_alias_for_mutable_payload(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mutable target-only literals cannot be certified by a bytes alias."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "bytes", bytearray)
        try:
            _ = CompatibleInstruction(
                output_path="new.bin",
                kind=CompatibleFileKind.CREATE_LITERAL,
                literal=cast("bytes", cast("object", bytearray(_CREATED))),
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "mutable literal passed late bytes alias"


def test_compatible_instruction_rejects_late_tuple_alias_for_mutable_ids(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An empty mutable correction list still violates record immutability."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "tuple", list)
        try:
            _ = CompatibleInstruction(
                output_path="new.bin",
                kind=CompatibleFileKind.CREATE_LITERAL,
                literal=_CREATED,
                correction_ids=cast(
                    "tuple[str | None, ...]", cast("object", [])
                ),
            )
        except CompatiblePlanError:
            rejected = True
    assert rejected, "mutable correction list passed late tuple alias"


def test_compatible_metadata_native_records_survive_late_builtin_aliases(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Valid edits and literals remain accepted after consumer type swaps."""
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "int", bool)
        correction = CompatibleCorrectionBinding("code.src", 1, "fix")
    assert correction.edit_index == 1

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "bytes", bytearray)
        instruction = CompatibleInstruction(
            output_path="new.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        )
    assert instruction.literal == _CREATED

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "tuple", list)
        native = CompatibleInstruction(
            output_path="new.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        )
    assert native.correction_ids == ()


def test_compatible_writer_rejects_late_integer_alias_for_boolean_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged one-byte receipt cannot certify a missing staged file."""
    write_bytes = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    output = tmp_path / "missing.bin"

    def fake_write(_: Path, data: bytes) -> bool:
        del data
        return True

    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "int", bool)
        patch.setattr(
            compatible_module, "_NATIVE_WRITE_COMPATIBLE_BYTES", fake_write
        )
        try:
            write_bytes(output, _CREATED[:1], "compatible materialization")
        except CompatiblePlanError:
            rejected = True
    assert rejected, "Boolean write receipt certified a missing target"
    assert not output.exists()


def test_compatible_build_request_rejects_late_boolean_alias_for_policy(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign integer cannot redefine the candidate-only policy flag."""
    source, oracle = _roots(tmp_path)
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "bool", int)
        try:
            _ = replace(
                request,
                preserve_candidate_only=cast("bool", cast("object", 1)),
            )
        except CompatiblePlanError as error:
            rejected = _EXACT_BOOLEAN_ERROR in error.args[0]
        native = replace(request, preserve_candidate_only=True)
    assert rejected, "integer policy value passed late boolean alias"
    assert native.preserve_candidate_only is True


def test_compatible_writer_accepts_native_receipt_after_late_integer_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A native one-byte output receipt survives a late integer alias."""
    write_bytes = cast(
        "Callable[[Path, bytes, str], None]",
        vars(compatible_module)["_write_compatible_bytes"],
    )
    output = tmp_path / "valid.bin"
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "int", bool)
        write_bytes(output, _CREATED[:1], "compatible materialization")
    assert output.read_bytes() == _CREATED[:1]


def test_compatible_instruction_rejects_late_string_alias_for_foreign_path(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late string aliases cannot promote non-text output identifiers."""
    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "str", bytes)
        try:
            _ = CompatibleInstruction(
                output_path=cast("str", cast("object", b"new.bin")),
                kind=CompatibleFileKind.CREATE_LITERAL,
                literal=_CREATED,
            )
        except CompatiblePlanError as error:
            rejected = _EXACT_STRING_TYPE in error.args[0]
    assert rejected, "foreign compatible path bypassed typed preflight"


@pytest.mark.parametrize("role", ["output", "source"])
@pytest.mark.parametrize("hook", ["splitroot", "any"])
@pytest.mark.parametrize("unsafe", ["CON", "src/COM1", "src/trailing."])
def test_compatible_rejects_late_ntpath_dependencies(
    monkeypatch: pytest.MonkeyPatch,
    unsafe: str,
    hook: str,
    role: str,
) -> None:
    """Late Windows path hooks cannot authorize unsafe plan metadata."""

    def hide_windows_path(value: object) -> tuple[str, str, str]:
        del value
        return "", "", "safe"

    with monkeypatch.context() as patch:
        if hook == "splitroot":
            patch.setattr(ntpath, "splitroot", hide_windows_path)
        else:
            patch.setattr(builtins, "any", lambda values: False)
        if role == "output":
            with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
                _ = CompatibleInstruction(
                    output_path=unsafe,
                    kind=CompatibleFileKind.CREATE_LITERAL,
                    literal=b"target",
                )
        else:
            with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
                _ = CompatibleInstruction(
                    output_path="out.bin",
                    kind=CompatibleFileKind.COPY_CANDIDATE,
                    source_path=unsafe,
                )


@pytest.mark.parametrize(
    ("unsafe", "hook"),
    [
        ("nested/../escape", "parts"),
        ("nested//alias", "as_posix"),
        ("/absolute", "is_absolute"),
    ],
)
@pytest.mark.parametrize("role", ["output", "source"])
def test_compatible_rejects_late_posix_path_hooks(
    unsafe: str,
    hook: str,
    role: str,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Consumer hooks cannot rewrite relative-path lexical admission."""
    from pathlib import PurePosixPath

    with monkeypatch.context() as patch:
        if hook == "parts":
            patch.setattr(
                PurePosixPath, "parts", property(lambda _path: ("safe",))
            )
        elif hook == "as_posix":
            patch.setattr(PurePosixPath, "as_posix", lambda _path: unsafe)
        else:
            patch.setattr(PurePosixPath, "is_absolute", lambda _path: False)
        if role == "output":
            with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
                _ = CompatibleInstruction(
                    output_path=unsafe,
                    kind=CompatibleFileKind.CREATE_LITERAL,
                    literal=b"target",
                )
        else:
            with pytest.raises(CompatiblePlanError, match="unsafe compatible"):
                _ = CompatibleInstruction(
                    output_path="out.bin",
                    kind=CompatibleFileKind.COPY_CANDIDATE,
                    source_path=unsafe,
                )


def test_compatible_request_path_ignores_late_fsencode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Imported path validation cannot invoke a consumer fsencode hook."""
    calls = 0

    def forged_fsencode(value: object) -> bytes:
        nonlocal calls
        del value
        calls += 1
        raise AssertionError("consumer filesystem hook executed")

    with monkeypatch.context() as patch:
        patch.setattr(os, "fsencode", forged_fsencode)
        compatible_module._validate_request_path(tmp_path, "compatible root")
    assert calls == 0, "consumer filesystem codec was consulted"


def test_compatible_authoring_ignores_late_semantic_edits_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late class getter cannot disguise a semantic patch as a copy."""
    original = SemanticAuthoringPlan.__getattribute__
    calls = 0

    def getter(value: SemanticAuthoringPlan, name: str) -> object:
        nonlocal calls
        if name == "edits":
            calls += 1
            return ()
        return cast("object", original(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(SemanticAuthoringPlan, "__getattribute__", getter)
        plan = _plan(tmp_path)
    code = next(
        item for item in plan.instructions if item.output_path == "code.src"
    )
    assert code.kind is CompatibleFileKind.SEMANTIC_PATCH
    assert calls == 0, "late semantic plan getter erased a target change"


def test_compatible_routing_ignores_late_semantic_edits_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Mandatory corrections cannot disappear when a plan class is altered."""
    plan = _plan(tmp_path)
    semantic = next(
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    assert semantic.semantic is not None
    original_count = len(semantic.semantic.edits)
    context_factory = cast(
        "Callable[..., object]", vars(compatible_module)["_MaterializeContext"]
    )
    context = context_factory(
        candidate_root=tmp_path,
        mapper=_mapper,
        corrections_to_apply=frozenset(),
        corrections_to_skip=frozenset(),
    )
    routed_plan = cast(
        "Callable[[object, CompatibleInstruction], SemanticAuthoringPlan]",
        vars(compatible_module)["_routed_semantic_plan"],
    )
    original = SemanticAuthoringPlan.__getattribute__
    calls = 0

    def getter(value: SemanticAuthoringPlan, name: str) -> object:
        nonlocal calls
        if name == "edits":
            calls += 1
            return ()
        return cast("object", original(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(SemanticAuthoringPlan, "__getattribute__", getter)
        routed = routed_plan(context, semantic)
    assert len(routed.edits) == original_count
    assert calls == 0, "late semantic getter skipped required correction edits"


def test_compatible_correction_cardinality_ignores_late_semantic_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged semantic edit count cannot admit a short correction vector."""
    plan = _plan_with_code(
        tmp_path,
        b"alpha = old ; stable1 ; stable2 ; beta = old ; omega",
        b"alpha = new ; stable1 ; stable2 ; beta = new ; omega",
    )
    instruction = next(
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    semantic = instruction.semantic
    assert semantic is not None
    assert len(semantic.edits) == _EXPECTED_MIXED_EDITS
    original = SemanticAuthoringPlan.__getattribute__
    calls = 0

    def getter(value: SemanticAuthoringPlan, name: str) -> object:
        nonlocal calls
        if name == "edits":
            calls += 1
            return cast("tuple[object, ...]", original(value, name))[:1]
        return cast("object", original(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(SemanticAuthoringPlan, "__getattribute__", getter)
        with pytest.raises(
            CompatiblePlanError, match="align with semantic edits"
        ):
            _ = replace(instruction, correction_ids=("fix",))
    assert calls == 0, "late semantic getter hid correction-count mismatch"


@pytest.mark.parametrize(
    ("field", "invalid"),
    [
        ("output_path", "../unsafe"),
        ("edit_index", -1),
        ("correction_id", ""),
    ],
)
def test_correction_constructor_rejects_late_validator_override(
    monkeypatch: pytest.MonkeyPatch, field: str, invalid: object
) -> None:
    """A class-hook override cannot forge compatible correction metadata."""
    baseline = CompatibleCorrectionBinding("code.src", 0, "fix")
    calls = 0

    def skip_validation(_value: CompatibleCorrectionBinding) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patch:
        patch.setattr(
            CompatibleCorrectionBinding, "__post_init__", skip_validation
        )
        with pytest.raises(CompatiblePlanError):
            _ = replace(baseline, **{field: invalid})
    assert calls == 0, "late correction class hook admitted invalid metadata"


def test_correction_constructor_preserves_valid_after_validator_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late class hook cannot reject native compatible correction metadata."""
    baseline = CompatibleCorrectionBinding("code.src", 0, "fix")
    calls = 0

    def reject_valid(_value: CompatibleCorrectionBinding) -> None:
        nonlocal calls
        calls += 1
        raise CompatiblePlanError("forged rejection")

    with monkeypatch.context() as patch:
        patch.setattr(
            CompatibleCorrectionBinding, "__post_init__", reject_valid
        )
        clone = replace(baseline)
    assert clone == baseline
    assert calls == 0, "late correction class hook rejected valid metadata"


def test_correction_constructor_reads_original_path_after_getter_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A getter cannot conceal unsafe stored compatible correction paths."""
    original_getattribute = CompatibleCorrectionBinding.__getattribute__
    calls = 0

    def forged_path(value: CompatibleCorrectionBinding, name: str) -> object:
        nonlocal calls
        if name == "output_path":
            calls += 1
            return "code.src"
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patch:
        patch.setattr(
            CompatibleCorrectionBinding, "__getattribute__", forged_path
        )
        with pytest.raises(
            CompatiblePlanError, match="unsafe compatible tree path"
        ):
            _ = CompatibleCorrectionBinding("../unsafe", 0, "fix")
    assert calls == 0, "late correction getter concealed unsafe routing"


@pytest.mark.parametrize(
    ("record_kind", "invalid"),
    [
        ("instruction", {"output_path": "../foreign"}),
        ("build", {"preserve_candidate_only": 1}),
        ("plan", {"instructions": ()}),
        ("materialize", {"postcondition": object()}),
    ],
)
def test_compatible_envelope_constructor_rejects_late_validator_replacement(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_kind: str,
    invalid: dict[str, object],
) -> None:
    """A late replaceable class validator cannot admit forged envelopes."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[record_kind]
    calls = 0

    def forged_validator(_record: object) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patch:
        patch.setattr(type(baseline), "__post_init__", forged_validator)
        with pytest.raises(CompatiblePlanError):
            _ = replace(baseline, **invalid)
    assert calls == 0, "late validator admitted forged compatible metadata"


@pytest.mark.parametrize(
    "record_kind", ["instruction", "build", "plan", "materialize"]
)
def test_compatible_constructor_ignores_late_builtin_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, record_kind: str
) -> None:
    """Native record construction cannot consult a late builtin type hook."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[record_kind]
    native_type = type
    record_type = native_type(baseline)
    kwargs = {
        field.name: getattr(baseline, field.name)
        for field in fields(cast("CompatibleInstruction", baseline))
    }
    calls = 0

    def reject_type(value: object) -> type:
        nonlocal calls
        if native_type(value) is record_type:
            calls += 1
            raise AssertionError(
                "late builtin type executed during construction"
            )
        return native_type(value)

    with monkeypatch.context() as patch:
        patch.setattr(builtins, "type", reject_type)
        constructed = record_type(**kwargs)
    assert constructed == baseline
    assert calls == 0, "constructor dispatched through mutable builtin type"


@pytest.mark.parametrize(
    "record_kind", ["instruction", "build", "plan", "materialize"]
)
def test_compatible_envelope_constructor_keeps_valid_after_late_rejection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_kind: str,
) -> None:
    """A late class hook cannot reject an otherwise valid envelope."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[record_kind]
    calls = 0

    def forged_validator(_record: object) -> None:
        nonlocal calls
        calls += 1
        raise CompatiblePlanError("forged late rejection")

    with monkeypatch.context() as patch:
        patch.setattr(type(baseline), "__post_init__", forged_validator)
        clone = replace(baseline)
    assert clone == baseline
    assert calls == 0, "late validator rejected valid compatible metadata"


@pytest.mark.parametrize(
    ("record_kind", "field", "invalid"),
    [
        ("instruction", "output_path", "../unsafe"),
        ("build", "source_root", "foreign-root"),
        ("plan", "instructions", ()),
        ("materialize", "postcondition", object()),
    ],
)
def test_compatible_constructor_reads_original_slots_under_late_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_kind: str,
    field: str,
    invalid: object,
) -> None:
    """Forged class getters must not conceal invalid stored evidence."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[record_kind]
    expected = getattr(baseline, field)
    cls = type(baseline)
    getter = cls.__getattribute__
    calls = 0

    def forged_getter(record: object, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return expected
        return getter(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(cls, "__getattribute__", forged_getter)
        with pytest.raises(CompatiblePlanError):
            _ = replace(baseline, **{field: invalid})
    assert calls == 0, "late getter hid incompatible stored metadata"


@pytest.mark.parametrize(
    ("record_kind", "field", "invalid"),
    [
        ("instruction", "output_path", "../unsafe"),
        ("build", "source_root", "foreign-root"),
        ("plan", "instructions", ()),
        ("materialize", "postcondition", object()),
    ],
)
def test_compatible_constructor_does_not_consult_forged_rejection_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_kind: str,
    field: str,
    invalid: object,
) -> None:
    """Valid stored fields remain valid when class getters forge failures."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[record_kind]
    original = getattr(baseline, field)
    cls = type(baseline)
    getter = cls.__getattribute__
    calls = 0

    def forged_getter(record: object, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return invalid
        return getter(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(cls, "__getattribute__", forged_getter)
        clone = replace(baseline, **{field: original})
    assert clone == baseline
    assert calls == 0, "late getter rejected valid stored metadata"


@pytest.mark.parametrize(
    "spoof", ["output-root", "plan-instructions", "create-literal"]
)
def test_compatible_materialization_uses_original_admitted_record_slots(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    spoof: str,
) -> None:
    """Late class getters cannot redirect publication or substitute plan bytes."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "accepted"
    request = _request(candidate, plan, output)
    forged_output = tmp_path / "redirected"
    if spoof == "output-root":
        cls = CompatibleMaterializeRequest
        field = "output_root"
        forged: object = forged_output
    elif spoof == "plan-instructions":
        cls = type(plan)
        field = "instructions"
        forged = ()
    else:
        instruction = next(
            item
            for item in plan.instructions
            if item.kind is CompatibleFileKind.CREATE_LITERAL
        )
        cls = type(instruction)
        field = "literal"
        forged = b"untrusted substitute"
    getter = cls.__getattribute__
    calls = 0

    def forged_getter(record: object, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return getter(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(cls, "__getattribute__", forged_getter)
        evidence = materialize_compatible_plan(request)
    assert evidence.admitted
    assert (output / "created.bin").read_bytes() == _CREATED
    assert (output / "code.src").read_bytes() == _EXPECTED_CODE
    assert not forged_output.exists()
    assert calls == 0, "compatible replay consulted late record getter"


@pytest.mark.parametrize(
    ("record_kind", "field", "forged"),
    [
        ("binding", "output_path", "blob.bin"),
        ("binding", "edit_index", 99),
        ("binding", "correction_id", "other-fix"),
        ("plan", "instructions", ()),
        ("instruction", "output_path", "blob.bin"),
    ],
)
def test_compatible_binding_uses_original_record_slots(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_kind: str,
    field: str,
    forged: object,
) -> None:
    """Routing cannot shift edits or paths using replaceable class getters."""
    plan = _plan(tmp_path)
    binding = CompatibleCorrectionBinding("code.src", 0, "fix")
    if record_kind == "plan":
        cls = type(plan)
    elif record_kind == "instruction":
        cls = CompatibleInstruction
    else:
        cls = CompatibleCorrectionBinding
    original = cls.__getattribute__
    calls = 0

    def late_getter(record: object, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return original(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(cls, "__getattribute__", late_getter)
        bound = bind_compatible_corrections(plan, (binding,))
    semantic = next(
        item
        for item in bound.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    assert semantic.correction_ids == ("fix",)
    assert calls == 0, "late getter redirected compatible correction binding"


@pytest.mark.parametrize(
    ("field", "spoofed"),
    [
        ("kind", ExactInstructionKind.LITERAL_ORACLE),
        ("literal", b"forged-literal"),
        ("expected_sha256", "f" * 64),
    ],
)
def test_compatible_opaque_gate_ignores_late_exact_getters(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    spoofed: object,
) -> None:
    """Late exact instruction getters must not rewrite admitted target bytes."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "output"
    getter = ExactInstruction.__getattribute__
    calls = 0

    def forged_getter(record: ExactInstruction, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return spoofed
        return getter(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(ExactInstruction, "__getattribute__", forged_getter)
        admitted = materialize_compatible_plan(
            _request(candidate, plan, output)
        )
    assert admitted.admitted
    assert (output / "blob.bin").read_bytes() == _BLOB
    assert calls == 0, "exact gate read replaceable getter during replay"


@pytest.mark.parametrize(
    ("segment_kind", "field", "forged"),
    [
        ("source", "offset", 1),
        ("source", "length", 1),
        ("literal", "data", b"forged"),
    ],
)
def test_compatible_exact_patch_ignores_late_segment_getters(
    monkeypatch: pytest.MonkeyPatch,
    segment_kind: str,
    field: str,
    forged: object,
) -> None:
    """Original source spans and literal bytes determine exact patch replay."""
    expected = b"al!"
    segments = (SourceSlice(0, 2), OracleLiteral(b"!"))
    exact = ExactInstruction(
        output_path="patch.bin",
        kind=ExactInstructionKind.PATCH_SOURCE,
        expected_sha256=hashlib.sha256(expected).hexdigest(),
        source_path="patch.bin",
        segments=segments,
    )
    cls = SourceSlice if segment_kind == "source" else OracleLiteral
    original_getter = cls.__getattribute__
    calls = 0

    def forged_getter(record: object, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return original_getter(record, name)

    with monkeypatch.context() as patch:
        patch.setattr(cls, "__getattribute__", forged_getter)
        materialized = compatible_module._exact_bytes(b"alpha", exact)
    assert materialized == expected
    assert calls == 0, "late segment getter redirected exact patch bytes"


def test_compatible_postcondition_cannot_forge_tree_equality(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late snapshot equality cannot mask candidate mutation before publication."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "out"
    request = _request(candidate, plan, output)
    original = (candidate / "identity.txt").read_bytes()

    def mutate_candidate(_staging: Path) -> bool:
        (candidate / "identity.txt").write_bytes(original + b"changed")
        return True

    request = replace(request, postcondition=mutate_candidate)
    with monkeypatch.context() as patch:
        patch.setattr(compatible_module.TreeSnapshot, "__eq__", lambda *_: True)
        with pytest.raises(CompatiblePlanError, match="candidate tree changed"):
            _ = materialize_compatible_plan(request)
    assert not output.exists(), (
        "forged snapshot equality published mutated tree"
    )


def test_compatible_authoring_cannot_forge_tree_equality(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late snapshot equality cannot skip post-plan source revision checks."""
    source, oracle = _roots(tmp_path)
    mutated = False

    def mutating_mapper(path: str, data: bytes) -> MappedView | None:
        nonlocal mutated
        if path == "code.src" and not mutated:
            mutated = True
            (source / "identity.txt").write_bytes(_LINEAGE + b"changed")
        return _mapper(path, data)

    with monkeypatch.context() as patch:
        patch.setattr(compatible_module.TreeSnapshot, "__eq__", lambda *_: True)
        with pytest.raises(CompatiblePlanError, match="source tree changed"):
            _ = build_compatible_plan(
                CompatibleBuildRequest(
                    source_root=source,
                    oracle_root=oracle,
                    reference_identity=_identity(source),
                    admission_policy=_policy(),
                    mapper=mutating_mapper,
                )
            )
    assert mutated, "authoring fixture did not change a source file"


@pytest.mark.parametrize(
    ("kind", "field", "invalid"),
    [
        ("correction", "output_path", "../unsafe"),
        ("instruction", "output_path", "../unsafe"),
        ("build", "preserve_candidate_only", 1),
        ("plan", "instructions", ()),
        ("materialize", "postcondition", object()),
    ],
)
def test_compatible_constructor_rejects_repairing_property_setter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    field: str,
    invalid: object,
) -> None:
    """A replaced field setter must not sanitize invalid plan envelopes."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "correction": CompatibleCorrectionBinding("code.src", 0, "fix"),
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[kind]
    owner = type(baseline)
    slot = owner.__dict__[field]
    repaired = getattr(baseline, field)
    calls = 0

    def original_getter(value: object) -> object:
        return slot.__get__(value, owner)

    def repairing_setter(value: object, _ignored: object) -> None:
        nonlocal calls
        calls += 1
        slot.__set__(value, repaired)

    with monkeypatch.context() as patch:
        patch.setattr(owner, field, property(original_getter, repairing_setter))
        with pytest.raises(CompatiblePlanError):
            _ = replace(baseline, **{field: invalid})
    assert calls == 0, f"forged {kind}.{field} setter reached validation"


@pytest.mark.parametrize(
    ("kind", "field"),
    [
        ("correction", "output_path"),
        ("correction", "edit_index"),
        ("correction", "correction_id"),
        ("instruction", "output_path"),
        ("instruction", "kind"),
        ("instruction", "source_path"),
        ("instruction", "source_sha256"),
        ("instruction", "semantic"),
        ("instruction", "exact"),
        ("instruction", "literal"),
        ("instruction", "correction_ids"),
        ("build", "source_root"),
        ("build", "oracle_root"),
        ("build", "reference_identity"),
        ("build", "admission_policy"),
        ("build", "mapper"),
        ("build", "preserve_candidate_only"),
        ("plan", "source"),
        ("plan", "target"),
        ("plan", "reference_identity"),
        ("plan", "admission_policy"),
        ("plan", "instructions"),
        ("plan", "preserve_candidate_only"),
        ("materialize", "candidate_root"),
        ("materialize", "candidate_identity"),
        ("materialize", "behavior"),
        ("materialize", "plan"),
        ("materialize", "mapper"),
        ("materialize", "output_root"),
        ("materialize", "postcondition"),
    ],
)
def test_compatible_valid_constructor_uses_original_field_slots(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    field: str,
) -> None:
    """Every admitted compatible field bypasses a late property setter."""
    source, oracle = _roots(tmp_path)
    build = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    plan = build_compatible_plan(build)
    candidate = _candidate(tmp_path)
    records = {
        "correction": CompatibleCorrectionBinding("code.src", 0, "fix"),
        "instruction": CompatibleInstruction(
            output_path="created.bin",
            kind=CompatibleFileKind.CREATE_LITERAL,
            literal=_CREATED,
        ),
        "build": build,
        "plan": plan,
        "materialize": _request(candidate, plan, tmp_path / "output"),
    }
    baseline = records[kind]
    owner = type(baseline)
    slot = owner.__dict__[field]
    calls = 0

    def original_getter(value: object) -> object:
        return slot.__get__(value, owner)

    def forbidden_setter(_value: object, _ignored: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("foreign compatible field setter executed")

    with monkeypatch.context() as patch:
        patch.setattr(owner, field, property(original_getter, forbidden_setter))
        observed = replace(baseline)
    assert observed == baseline
    assert calls == 0, f"valid {kind}.{field} dispatched forged setter"


@pytest.mark.parametrize(
    ("owner_name", "field"),
    [
        ("_BuildContext", "request"),
        ("_BuildContext", "exact"),
        ("_BuildContext", "source_records"),
        ("_MaterializeContext", "candidate_root"),
        ("_MaterializeContext", "mapper"),
        ("_MaterializeContext", "corrections_to_apply"),
        ("_MaterializeContext", "corrections_to_skip"),
    ],
)
def test_compatible_transient_context_constructor_ignores_class_setters(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    owner_name: str,
    field: str,
) -> None:
    """Class setters cannot rewrite transient authoring or routing state."""
    owner = cast(
        "type[object]", cast("object", vars(compatible_module)[owner_name])
    )
    kwargs: dict[str, object] = (
        {"request": object(), "exact": object(), "source_records": {}}
        if owner_name == "_BuildContext"
        else {
            "candidate_root": tmp_path,
            "mapper": _mapper,
            "corrections_to_apply": frozenset({"apply"}),
            "corrections_to_skip": frozenset({"skip"}),
        }
    )
    native_slot = cast("MemberDescriptorType", owner.__dict__[field])
    factory = cast("Callable[..., object]", owner)
    calls = 0

    def forbidden_setter(_record: object, _value: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late transient context setter executed")

    with monkeypatch.context() as patch:
        patch.setattr(owner, field, property(fset=forbidden_setter))
        record = factory(**kwargs)
        assert (
            cast("object", native_slot.__get__(record, owner)) == kwargs[field]
        )
    assert calls == 0


def test_compatible_transient_context_ignores_late_candidate_root_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late getter cannot redirect candidate bytes to another input tree."""
    good = tmp_path / "good"
    bad = tmp_path / "bad"
    good.mkdir()
    bad.mkdir()
    _ = (good / "input.bin").write_bytes(b"trusted bytes")
    _ = (bad / "input.bin").write_bytes(b"foreign bytes")
    context_type = cast(
        "type[object]",
        cast("object", vars(compatible_module)["_MaterializeContext"]),
    )
    factory = cast("Callable[..., object]", context_type)
    context = factory(
        candidate_root=good,
        mapper=_mapper,
        corrections_to_apply=frozenset(),
        corrections_to_skip=frozenset(),
    )
    instruction = CompatibleInstruction(
        output_path="input.bin",
        kind=CompatibleFileKind.COPY_CANDIDATE,
        source_path="input.bin",
    )
    calls = 0

    def forged_getter(_record: object) -> Path:
        nonlocal calls
        calls += 1
        return bad

    candidate_bytes = cast(
        "Callable[[object, CompatibleInstruction], bytes]",
        cast("object", vars(compatible_module)["_candidate_bytes"]),
    )
    with monkeypatch.context() as patch:
        patch.setattr(context_type, "candidate_root", property(forged_getter))
        actual = candidate_bytes(context, instruction)
    assert actual == b"trusted bytes"
    assert calls == 0


def test_compatible_transient_build_ignores_late_request_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Authoring must read its stored request after a class getter swap."""
    source, oracle = _roots(tmp_path)
    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    context_type = cast(
        "type[object]", cast("object", vars(compatible_module)["_BuildContext"])
    )
    slot = cast("MemberDescriptorType", context_type.__dict__["request"])
    calls = 0

    def forged_getter(_record: object) -> object:
        nonlocal calls
        calls += 1
        return object()

    def native_setter(record: object, value: object) -> None:
        slot.__set__(record, value)

    with monkeypatch.context() as patch:
        patch.setattr(
            context_type, "request", property(forged_getter, native_setter)
        )
        plan = build_compatible_plan(request)
    assert any(item.output_path == "code.src" for item in plan.instructions)
    assert calls == 0


def test_compatible_transient_routing_ignores_late_correction_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An intercepted getter cannot skip a required semantic correction."""
    plan = bind_compatible_corrections(
        _plan(tmp_path),
        (CompatibleCorrectionBinding("code.src", 0, "fix"),),
    )
    semantic = next(
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.SEMANTIC_PATCH
    )
    context_type = cast(
        "type[object]",
        cast("object", vars(compatible_module)["_MaterializeContext"]),
    )
    factory = cast("Callable[..., object]", context_type)
    context = factory(
        candidate_root=tmp_path,
        mapper=_mapper,
        corrections_to_apply=frozenset({"fix"}),
        corrections_to_skip=frozenset(),
    )
    routed_plan = cast(
        "Callable[[object, CompatibleInstruction], SemanticAuthoringPlan]",
        cast("object", vars(compatible_module)["_routed_semantic_plan"]),
    )
    calls = 0

    def forged_getter(_record: object) -> frozenset[str]:
        nonlocal calls
        calls += 1
        return frozenset()

    with monkeypatch.context() as patch:
        patch.setattr(
            context_type, "corrections_to_apply", property(forged_getter)
        )
        routed = routed_plan(context, semantic)
    assert semantic.semantic is not None
    assert len(routed.edits) == len(semantic.semantic.edits)
    assert calls == 0


_HOOK_CHILD_ENV = "MALBOLGE_COMPATIBLE_NEW_HOOK_CHILD"


def _run_new_hook_in_child(hook: str, request: pytest.FixtureRequest) -> bool:
    """Keep Python's class ``tp_new`` slot mutation out of the test runner."""
    if hook != "__new__" or os.environ.get(_HOOK_CHILD_ENV) == "1":
        return False
    env = os.environ.copy()
    env[_HOOK_CHILD_ENV] = "1"
    result = subprocess.run(
        isolated_pytest_command(request),
        check=False,
        capture_output=True,
        text=True,
        timeout=60,
        env=env,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return True


_MISSING_CONSTRUCTOR = object()


@contextmanager
def _guard_late_constructor(
    owner: type, hook: str, replacement: Callable[..., None]
) -> Iterator[None]:
    """Restore inherited ``__new__`` by deleting, not rebinding, its hook."""
    original = owner.__dict__.get(hook, _MISSING_CONSTRUCTOR)
    setattr(owner, hook, replacement)
    try:
        yield
    finally:
        if original is _MISSING_CONSTRUCTOR:
            delattr(owner, hook)
        else:
            setattr(owner, hook, original)


@pytest.mark.parametrize("hook", ["__init__", "__new__"])
@pytest.mark.parametrize(
    "record_type",
    [CompatibleInstruction, compatible_module.CompatibleAuthoringPlan],
)
def test_compatible_authoring_ignores_late_receipt_constructors(
    tmp_path: Path,
    record_type: type,
    hook: str,
    request: pytest.FixtureRequest,
) -> None:
    """A mapper must not forge instructions or the final authored plan."""
    if _run_new_hook_in_child(hook, request):
        return
    source, oracle = _roots(tmp_path)
    calls = 0
    installed = False

    def forbidden_constructor(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late compatible receipt constructor executed")

    with ExitStack() as stack:

        def mapper(path: str, raw: bytes) -> MappedView | None:
            nonlocal installed
            if not installed:
                stack.enter_context(
                    _guard_late_constructor(
                        record_type, hook, forbidden_constructor
                    )
                )
                installed = True
            return _mapper(path, raw)

        build_request = CompatibleBuildRequest(
            source_root=source,
            oracle_root=oracle,
            reference_identity=_identity(source),
            admission_policy=_policy(),
            mapper=mapper,
        )
        plan = build_compatible_plan(build_request)
        assert any(item.output_path == "code.src" for item in plan.instructions)
    assert installed
    assert calls == 0


@pytest.mark.parametrize("hook", ["__init__", "__new__"])
@pytest.mark.parametrize(
    "record_type",
    [CompatibleInstruction, compatible_module.CompatibleAuthoringPlan],
)
def test_compatible_binding_ignores_late_receipt_constructors(
    tmp_path: Path,
    record_type: type,
    hook: str,
    request: pytest.FixtureRequest,
) -> None:
    """Correction binding cannot be intercepted by replaced record hooks."""
    if _run_new_hook_in_child(hook, request):
        return
    plan = _plan(tmp_path)
    binding = CompatibleCorrectionBinding("code.src", 0, "fix")
    calls = 0

    def forbidden_constructor(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late correction receipt constructor executed")

    with _guard_late_constructor(record_type, hook, forbidden_constructor):
        routed = bind_compatible_corrections(plan, (binding,))
        assert any("fix" in item.correction_ids for item in routed.instructions)
    assert calls == 0


@pytest.mark.parametrize("hook", ["__init__", "__new__"])
def test_compatible_build_context_ignores_late_constructor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    hook: str,
    request: pytest.FixtureRequest,
) -> None:
    """Exact authoring callbacks cannot rewrite the transient build context."""
    if _run_new_hook_in_child(hook, request):
        return
    source, oracle = _roots(tmp_path)
    build_request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    owner = vars(compatible_module)["_BuildContext"]
    original = compatible_module.build_exact_plan
    calls = 0

    def forbidden_constructor(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError(
            "late compatible build-context constructor executed"
        )

    with monkeypatch.context() as patched, ExitStack() as stack:

        def install_after_exact(*args: Path) -> ExactAuthoringPlan:
            result = original(*args)
            stack.enter_context(
                _guard_late_constructor(owner, hook, forbidden_constructor)
            )
            return result

        patched.setattr(
            compatible_module, "build_exact_plan", install_after_exact
        )
        plan = build_compatible_plan(build_request)
        assert any(item.output_path == "code.src" for item in plan.instructions)
    assert calls == 0


@pytest.mark.parametrize("hook", ["__init__", "__new__"])
def test_compatible_materialize_context_ignores_late_constructor(
    tmp_path: Path,
    hook: str,
    request: pytest.FixtureRequest,
) -> None:
    """Admission cannot redirect candidate bytes through a context hook."""
    if _run_new_hook_in_child(hook, request):
        return
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "published"
    materialize_request = _request(candidate, plan, output)
    owner = vars(compatible_module)["_MaterializeContext"]
    calls = 0

    def forbidden_constructor(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late compatible materialize context executed")

    with _guard_late_constructor(owner, hook, forbidden_constructor):
        admitted = materialize_compatible_plan(materialize_request)
        assert admitted.admitted
    assert (output / "code.src").read_bytes() == _EXPECTED_CODE
    assert calls == 0


@pytest.mark.parametrize("hook", ["__init__", "__new__"])
def test_compatible_semantic_routing_ignores_late_plan_constructor(
    tmp_path: Path,
    hook: str,
    request: pytest.FixtureRequest,
) -> None:
    """The selected semantic edit subset cannot be swapped during replay."""
    if _run_new_hook_in_child(hook, request):
        return
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "published"
    materialize_request = _request(candidate, plan, output)
    calls = 0

    def forbidden_constructor(*_args: object, **_kwargs: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("late semantic routing plan constructor executed")

    with _guard_late_constructor(
        SemanticAuthoringPlan, hook, forbidden_constructor
    ):
        admitted = materialize_compatible_plan(materialize_request)
        assert admitted.admitted
    assert (output / "code.src").read_bytes() == _EXPECTED_CODE
    assert calls == 0


@pytest.mark.parametrize("field", ["source", "target"])
@pytest.mark.parametrize("hook", ["slot", "getattribute"])
def test_compatible_authoring_rejects_spoofed_exact_plan_snapshot(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    hook: str,
) -> None:
    """A mapper cannot substitute live source/oracle evidence after planning."""
    source, oracle = _roots(tmp_path)
    changed_root = source if field == "source" else oracle
    changed = changed_root / "code.src"
    spoofed = False
    getter_calls = 0

    def mapper(path: str, data: bytes) -> MappedView | None:
        nonlocal spoofed
        if path == "code.src" and not spoofed:
            spoofed = True
            _ = changed.write_bytes(changed.read_bytes() + b" corrupted")
            forged_snapshot = snapshot_tree(changed_root)

            def forged_getter(_plan: ExactAuthoringPlan) -> TreeSnapshot:
                nonlocal getter_calls
                getter_calls += 1
                return forged_snapshot

            if hook == "slot":
                patched.setattr(
                    ExactAuthoringPlan, field, property(forged_getter)
                )
            else:
                original_getter = ExactAuthoringPlan.__getattribute__

                def forged_getattribute(
                    plan: ExactAuthoringPlan, name: str
                ) -> object:
                    if name == field:
                        return forged_getter(plan)
                    return cast("object", original_getter(plan, name))

                patched.setattr(
                    ExactAuthoringPlan, "__getattribute__", forged_getattribute
                )
        return _mapper(path, data)

    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=mapper,
    )
    with (
        monkeypatch.context() as patched,
        pytest.raises(
            CompatiblePlanError, match=f"compatible {field} tree changed"
        ),
    ):
        _ = build_compatible_plan(request)
    assert spoofed, "mapper did not change the source or oracle tree"
    assert getter_calls == 0, (
        "mutable exact-plan getter certified altered bytes"
    )


@pytest.mark.parametrize("field", ["source", "target"])
@pytest.mark.parametrize("hook", ["slot", "getattribute"])
def test_compatible_authoring_uses_stored_exact_plan_for_valid_tree(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    hook: str,
) -> None:
    """Valid exact snapshots remain usable after late class getter changes."""
    source, oracle = _roots(tmp_path)
    getter_calls = 0

    def build_then_replace(
        source_root: Path, oracle_root: Path
    ) -> ExactAuthoringPlan:
        plan = build_exact_plan(source_root, oracle_root)

        def forbidden_getter(_plan: ExactAuthoringPlan) -> TreeSnapshot:
            nonlocal getter_calls
            getter_calls += 1
            raise AssertionError("late exact-plan getter consulted")

        if hook == "slot":
            patched.setattr(
                ExactAuthoringPlan, field, property(forbidden_getter)
            )
        else:
            original_getter = ExactAuthoringPlan.__getattribute__

            def forbidden_getattribute(
                item: ExactAuthoringPlan, name: str
            ) -> object:
                if name == field:
                    return forbidden_getter(item)
                return cast("object", original_getter(item, name))

            patched.setattr(
                ExactAuthoringPlan, "__getattribute__", forbidden_getattribute
            )
        return plan

    request = CompatibleBuildRequest(
        source_root=source,
        oracle_root=oracle,
        reference_identity=_identity(source),
        admission_policy=_policy(),
        mapper=_mapper,
    )
    with monkeypatch.context() as patched:
        patched.setattr(
            compatible_module, "build_exact_plan", build_then_replace
        )
        plan = build_compatible_plan(request)
    assert getter_calls == 0, "late exact-plan getter altered valid authoring"
    assert len(plan.instructions) > 0


def _forged_compatible_native(
    record: object,
    changes: dict[str, object],
    *,
    missing: tuple[str, ...] = (),
) -> object:
    """Allocate exact native record storage without its original initializer."""
    owner = type(record)
    forged = object.__new__(owner)
    for field in fields(record):
        name = field.name
        if name in missing:
            continue
        slot = cast("MemberDescriptorType", owner.__dict__[name])
        value = (
            changes[name] if name in changes else slot.__get__(record, owner)
        )
        slot.__set__(forged, value)
    return forged


@pytest.mark.parametrize("forgery", ["boolean", "missing"])
def test_compatible_authoring_revalidates_native_request_before_io(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, forgery: str
) -> None:
    """Raw native build requests cannot bypass policy or missing-slot guards."""
    source, oracle = _roots(tmp_path)
    baseline = CompatibleBuildRequest(
        source, oracle, _identity(source), _policy(), _mapper
    )
    forged = _forged_compatible_native(
        baseline,
        {"preserve_candidate_only": 1} if forgery == "boolean" else {},
        missing=("mapper",) if forgery == "missing" else (),
    )

    def forbidden(*_args: object, **_kwargs: object) -> None:
        raise AssertionError("forged native build request accessed source")

    monkeypatch.setattr(compatible_module, "build_exact_plan", forbidden)
    with pytest.raises(CompatiblePlanError):
        _ = build_compatible_plan(cast("CompatibleBuildRequest", forged))


@pytest.mark.parametrize("forgery", ["foreign", "missing"])
def test_compatible_materialization_revalidates_native_request_before_admission(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, forgery: str
) -> None:
    """Raw native materialization cannot enter gates with invalid destinations."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    baseline = _request(candidate, plan, tmp_path / "output")
    forged = _forged_compatible_native(
        baseline,
        {"output_root": "foreign"} if forgery == "foreign" else {},
        missing=("output_root",) if forgery == "missing" else (),
    )

    def forbidden(*_args: object, **_kwargs: object) -> None:
        raise AssertionError(
            "forged native materialize request entered admission"
        )

    monkeypatch.setattr(compatible_module, "_admit", forbidden)
    with pytest.raises(CompatiblePlanError):
        _ = materialize_compatible_plan(
            cast("CompatibleMaterializeRequest", forged)
        )


@pytest.mark.parametrize("forgery", ["dropped", "literal", "nested"])
def test_compatible_materialization_revalidates_native_plan_before_publish(
    tmp_path: Path, forgery: str
) -> None:
    """A forged native plan cannot drop or replace target-only output bytes."""
    plan = _plan(tmp_path)
    candidate = _candidate(tmp_path)
    output = tmp_path / "output"
    creations = [
        item
        for item in plan.instructions
        if item.kind is CompatibleFileKind.CREATE_LITERAL
    ]
    assert creations
    original = creations[0]
    if forgery == "dropped":
        instructions = tuple(
            item for item in plan.instructions if item is not original
        )
    else:
        child = _forged_compatible_native(
            original,
            {"literal": b"forged-output"}
            if forgery == "literal"
            else {"source_path": "identity.txt"},
        )
        instructions = tuple(
            cast("CompatibleInstruction", child) if item is original else item
            for item in plan.instructions
        )
    forged = _forged_compatible_native(plan, {"instructions": instructions})
    request = _request(
        candidate, cast("CompatibleAuthoringPlan", forged), output
    )
    with pytest.raises(CompatiblePlanError):
        _ = materialize_compatible_plan(request)
    assert not output.exists(), "forged compatible plan was published"


def test_compatible_binding_revalidates_native_negative_edit_index(
    tmp_path: Path,
) -> None:
    """A forged negative index cannot silently route to the last edit."""
    plan = _plan(tmp_path)
    baseline = CompatibleCorrectionBinding("code.src", 0, "fix")
    forged = _forged_compatible_native(baseline, {"edit_index": -1})
    with pytest.raises(CompatiblePlanError, match="edit index"):
        _ = bind_compatible_corrections(
            plan, (cast("CompatibleCorrectionBinding", forged),)
        )


@pytest.mark.parametrize("corrections", [(), ("bug",)])
@pytest.mark.parametrize("invalid", ["mutable", "nested", "missing"])
def test_compatible_instruction_rejects_forged_semantic_evidence(
    corrections: tuple[str, ...], invalid: str
) -> None:
    """Compatible plan admission owns errors for invalid nested semantic data."""
    semantic = object.__new__(SemanticAuthoringPlan)
    if invalid != "missing":
        edits: object = []
        if invalid == "nested":
            locator = SemanticLocator((bytes(32),), (), ())
            edit = object.__new__(SemanticEdit)
            for field, value in {
                "locator": locator,
                "replacement": bytearray(b"mutable"),
                "replacement_digests": (),
            }.items():
                SemanticEdit.__dict__[field].__set__(edit, value)
            edits = (edit,)
        SemanticAuthoringPlan.__dict__["edits"].__set__(semantic, edits)
    with pytest.raises(
        CompatiblePlanError, match="compatible semantic evidence"
    ):
        _ = CompatibleInstruction(
            output_path="code.src",
            kind=CompatibleFileKind.SEMANTIC_PATCH,
            source_path="code.src",
            semantic=semantic,
            correction_ids=corrections,
        )


def test_compatible_rejects_forged_semantic_after_late_validator_swap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced plan validator cannot authorize untyped nested edits."""
    forged = object.__new__(SemanticAuthoringPlan)
    SemanticAuthoringPlan.__dict__["edits"].__set__(forged, [])
    calls = 0

    def skip_validation(_value: SemanticAuthoringPlan) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patched:
        patched.setattr(SemanticAuthoringPlan, "__post_init__", skip_validation)
        with pytest.raises(
            CompatiblePlanError, match="compatible semantic evidence"
        ):
            _ = CompatibleInstruction(
                output_path="code.src",
                kind=CompatibleFileKind.SEMANTIC_PATCH,
                source_path="code.src",
                semantic=forged,
            )
    assert calls == 0, "a late semantic validator admitted invalid evidence"


@pytest.mark.parametrize("hook", ["joinpath", "__truediv__", "__itruediv__"])
def test_compatible_safe_path_rejects_late_native_join_hooks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """Changed native joins cannot redirect reads or hide linked ancestors."""
    if hook == "joinpath":
        root = tmp_path / "source"
        root.mkdir()
        relative = "original.bin"
        false_path = root / "forged.bin"
    else:
        root, _, _ = _linked_compatible_paths(tmp_path, escape=False)
        relative = "linked/payload.bin"
        false_path = root / "real"
    original = getattr(Path, hook, None)
    called = 0

    def forged_join(path: Path, *parts: str) -> Path:
        nonlocal called
        expected_parts = (
            ("original.bin",) if hook == "joinpath" else ("linked",)
        )
        if path == root and parts == expected_parts:
            called += 1
            return false_path
        if original is not None:
            return cast("Path", original(path, *parts))
        return Path.__truediv__(path, *parts)

    with monkeypatch.context() as patched:
        patched.setattr(Path, hook, forged_join, raising=False)
        with pytest.raises(
            CompatiblePlanError, match="resolution hooks changed"
        ):
            _ = _compatible_safe_path(root, relative)
    assert called == 0, "late native join hook was invoked before admission"


@pytest.mark.parametrize("hook", ["__truediv__", "__itruediv__"])
def test_compatible_ancestor_rechecks_native_join_after_status_callback(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A preceding filesystem-status callback cannot retarget a later join."""
    root = tmp_path / "source"
    first = root / "first"
    first.mkdir(parents=True)
    real = first / "real"
    real.mkdir()
    linked = first / "linked"
    try:
        linked.symlink_to(real, target_is_directory=True)
    except OSError, NotImplementedError:
        pytest.skip("directory symlinks unavailable")
    native_status = cast(
        "Callable[[Path, str], os.stat_result | None]",
        vars(compatible_module)["_path_status"],
    )
    native_join = getattr(Path, hook, None)
    native_divide = Path.__truediv__
    replaced = False
    called = 0

    def forged_join(path: Path, *parts: str) -> Path:
        nonlocal called
        if path == first and parts == ("linked",):
            called += 1
            return real
        if native_join is not None:
            return cast("Path", native_join(path, *parts))
        return cast("Path", native_divide(path, *parts))

    with monkeypatch.context() as patched:

        def mutate_status(path: Path, context: str) -> os.stat_result | None:
            nonlocal replaced
            observed = native_status(path, context)
            if path == first and not replaced:
                replaced = True
                patched.setattr(Path, hook, forged_join, raising=False)
            return observed

        patched.setattr(compatible_module, "_path_status", mutate_status)
        with pytest.raises(
            CompatiblePlanError, match="resolution hooks changed"
        ):
            _ = _compatible_safe_path(root, "first/linked/payload.bin")
    assert replaced, "the status callback did not reach the mid-call swap"
    assert called == 0, "a late join executed before native hook revalidation"


def test_compatible_status_denial_cannot_be_missing_after_exception_alias(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late FileNotFoundError aliases cannot authorize absent-file decisions."""
    failure = PermissionError("status denied")
    original = builtins.FileNotFoundError

    def denied(_path: Path) -> os.stat_result:
        raise failure

    caught: CompatiblePlanError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "_NATIVE_PATH_LSTAT", denied)
        patched.setattr(builtins, "FileNotFoundError", PermissionError)
        try:
            _ = compatible_module._path_status(
                tmp_path / "target", "compatible output"
            )
        except CompatiblePlanError as error:
            caught = error
        finally:
            builtins.__dict__["FileNotFoundError"] = original
    assert caught is not None
    assert "status failed" in str(caught)
    assert caught.__cause__ is failure


def test_compatible_staging_cleanup_denial_is_reported_after_missing_alias(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Cleanup cannot report success when a changed exception name hides denial."""
    stage = tmp_path / "staging"
    stage.mkdir()
    original = builtins.FileNotFoundError

    def denied(_path: Path) -> None:
        raise PermissionError("cleanup denied")

    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "_NATIVE_RMTREE", denied)
        patched.setattr(builtins, "FileNotFoundError", PermissionError)
        try:
            detail = compatible_module._cleanup_compatible_staging(stage)
        finally:
            builtins.__dict__["FileNotFoundError"] = original
    assert detail == "cleanup denied"
    assert stage.is_dir()


@pytest.mark.parametrize("alias", [False, True])
def test_compatible_mkdir_does_not_accept_permission_denial_as_existing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, alias: bool
) -> None:
    """Only a native FileExistsError can certify an existing directory."""
    destination = tmp_path / "directory"
    destination.mkdir()
    failure = PermissionError("mkdir denied")
    original = builtins.FileExistsError

    def denied(_path: str) -> None:
        raise failure

    caught: CompatiblePlanError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "_NATIVE_OS_MKDIR", denied)
        if alias:
            patched.setattr(builtins, "FileExistsError", PermissionError)
        try:
            compatible_module._make_compatible_directory(
                destination, "compatible output", parents=False, exist_ok=True
            )
        except CompatiblePlanError as error:
            caught = error
        finally:
            builtins.__dict__["FileExistsError"] = original
    assert caught is not None
    assert "creation failed" in str(caught)
    assert caught.__cause__ is failure


def test_compatible_unicode_rejection_stays_typed_after_exception_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A changed UnicodeError class cannot leak raw input codec exceptions."""
    original = builtins.UnicodeError
    caught: CompatiblePlanError | None = None
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "UnicodeError", LookupError)
        try:
            _ = compatible_module._validate_relative_path("\ud800")
        except CompatiblePlanError as error:
            caught = error
        finally:
            builtins.__dict__["UnicodeError"] = original
    assert caught is not None
    assert type(caught.__cause__) is UnicodeEncodeError


def test_compatible_semantic_rejection_keeps_imported_error_identity(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Malformed native semantic evidence must retain compatible error ownership."""
    forged = object.__new__(SemanticAuthoringPlan)
    cast(
        "MemberDescriptorType", SemanticAuthoringPlan.__dict__["edits"]
    ).__set__(forged, [])
    with monkeypatch.context() as patched:
        patched.setattr(
            compatible_module, "SemanticPlacementError", LookupError
        )
        with pytest.raises(
            CompatiblePlanError, match="semantic evidence"
        ) as caught:
            _ = CompatibleInstruction(
                output_path="code.src",
                kind=CompatibleFileKind.SEMANTIC_PATCH,
                source_path="code.src",
                semantic=forged,
            )
    assert type(caught.value.__cause__) is SemanticPlacementError


def test_compatible_exact_read_rejection_keeps_imported_error_identity(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late imported error alias cannot leak a native read denial or its notes."""
    failure = ExactTreeError("native read denied")
    BaseException.add_note(failure, "trusted reader note")

    def fail_read(_path: Path, _label: str) -> bytes:
        raise failure

    read_compatible = cast(
        "Callable[[Path, str], bytes]",
        cast("object", vars(compatible_module)["_read_compatible_bytes"]),
    )
    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "read_exact_regular_file", fail_read)
        patched.setattr(compatible_module, "ExactTreeError", LookupError)
        with pytest.raises(CompatiblePlanError, match="read failed") as caught:
            _ = read_compatible(tmp_path / "file", "source")
    assert caught.value.__cause__ is failure
    assert getattr(caught.value, "__notes__", []) == ["trusted reader note"]


@pytest.mark.parametrize("phase", ["snapshot", "unchanged"])
def test_compatible_snapshot_rejection_keeps_imported_error_identity(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, phase: str
) -> None:
    """A late imported error alias cannot leak an exact snapshot denial."""
    baseline = snapshot_tree(tmp_path)
    failure = ExactTreeError("native snapshot denied")

    def fail_snapshot(_root: Path) -> TreeSnapshot:
        raise failure

    snapshot_compatible = cast(
        "Callable[[Path, str], TreeSnapshot]",
        cast("object", vars(compatible_module)["_snapshot_compatible_tree"]),
    )
    require_unchanged = cast(
        "Callable[[Path, TreeSnapshot, str], None]",
        cast("object", vars(compatible_module)["_require_tree_unchanged"]),
    )
    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "snapshot_tree", fail_snapshot)
        patched.setattr(compatible_module, "ExactTreeError", LookupError)
        if phase == "snapshot":
            with pytest.raises(
                CompatiblePlanError, match=r"snapshot|tree changed"
            ) as caught:
                _ = snapshot_compatible(tmp_path, "candidate")
        else:
            with pytest.raises(
                CompatiblePlanError, match=r"snapshot|tree changed"
            ) as caught:
                require_unchanged(tmp_path, baseline, "candidate")
    assert caught.value.__cause__ is failure


@pytest.mark.parametrize(
    ("route", "operation", "message"),
    [
        (
            "correction path",
            lambda: CompatibleCorrectionBinding("../unsafe", 0, "fix"),
            "unsafe compatible tree path",
        ),
        (
            "correction index",
            lambda: CompatibleCorrectionBinding("out", -1, "fix"),
            "edit index must be non-negative",
        ),
        (
            "correction identity",
            lambda: CompatibleCorrectionBinding("out", 0, ""),
            "correction ID must be a non-empty string",
        ),
        (
            "unicode path",
            lambda: CompatibleCorrectionBinding("broken\ud800", 0, "fix"),
            "unsafe compatible tree path",
        ),
        (
            "copy source",
            lambda: CompatibleInstruction(
                "out", CompatibleFileKind.COPY_CANDIDATE
            ),
            "source-backed instruction lost source path",
        ),
        (
            "literal state",
            lambda: CompatibleInstruction(
                "out", CompatibleFileKind.CREATE_LITERAL
            ),
            "literal creation has invalid source state",
        ),
        (
            "literal bytes",
            lambda: CompatibleInstruction(
                "out",
                CompatibleFileKind.CREATE_LITERAL,
                literal=cast("bytes", cast("object", bytearray(b"unsafe"))),
            ),
            "literal evidence must use exact bytes",
        ),
        (
            "foreign kind",
            lambda: CompatibleInstruction(
                "out", cast("CompatibleFileKind", object())
            ),
            "instruction kind must use the exact enum type",
        ),
        (
            "instruction path",
            lambda: CompatibleInstruction(
                "../unsafe", CompatibleFileKind.CREATE_LITERAL, literal=b"safe"
            ),
            "unsafe compatible tree path",
        ),
        (
            "copy extras",
            lambda: CompatibleInstruction(
                "out",
                CompatibleFileKind.COPY_CANDIDATE,
                source_path="source",
                literal=b"extra",
            ),
            "candidate copy carries unrelated payload evidence",
        ),
    ],
)
def test_compatible_native_rejection_ignores_late_error_alias(
    monkeypatch: pytest.MonkeyPatch,
    *,
    route: str,
    operation: Callable[[], object],
    message: str,
) -> None:
    """Native compatible records must not call a substituted error factory."""
    calls = 0

    def foreign_error(detail: str) -> RuntimeError:
        nonlocal calls
        calls += 1
        return RuntimeError(f"foreign error factory executed: {detail}")

    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "CompatiblePlanError", foreign_error)
        with pytest.raises(CompatiblePlanError, match=message):
            _ = operation()
    assert not calls, f"foreign error factory called for {route}"


def test_compatible_native_error_detail_ignores_late_public_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Native compatible error diagnostics preserve genuine trusted detail."""
    expected = "trusted compatible failure"
    error = CompatiblePlanError(expected)
    detail = cast(
        "Callable[[Exception], str]",
        vars(compatible_module)["_safe_compatible_error_detail"],
    )
    calls = 0

    def foreign_error(message: str) -> RuntimeError:
        nonlocal calls
        calls += 1
        return RuntimeError(f"foreign error factory: {message}")

    with monkeypatch.context() as patched:
        patched.setattr(compatible_module, "CompatiblePlanError", foreign_error)
        observed = detail(error)
    assert observed == expected
    assert not calls
