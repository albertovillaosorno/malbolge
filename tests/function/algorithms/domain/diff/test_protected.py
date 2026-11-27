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
#   - Synthetic end-to-end tests for protected exact-baseline plans.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Synthetic end-to-end tests for protected exact-baseline plans."""

from __future__ import annotations

import builtins
from dataclasses import fields
from dataclasses import replace
import hashlib
import ntpath
import os
from pathlib import PurePosixPath
import shutil
import subprocess
import sys
from types import MemberDescriptorType
from typing import SupportsIndex
from typing import TYPE_CHECKING
from typing import cast
from typing import override

from algorithms.diff import protected as protected_module
from algorithms.diff.admission import IdentityFile
from algorithms.diff.admission import IdentityTree
from algorithms.diff.admission import identity_tree
from algorithms.diff.exact import build_exact_plan
from algorithms.diff.exact import snapshot_tree
from algorithms.diff.fingerprints import AnchorPolicy
from algorithms.diff.model import ExactAuthoringPlan
from algorithms.diff.model import ExactInstruction
from algorithms.diff.model import ExactInstructionKind
from algorithms.diff.model import FileRecord
from algorithms.diff.model import OracleLiteral
from algorithms.diff.model import SourceSlice
from algorithms.diff.model import TreeSnapshot
from algorithms.diff.payload import AuthenticatedPayload
from algorithms.diff.payload import PayloadCryptoError
from algorithms.diff.protected import PayloadSlice
from algorithms.diff.protected import ProtectedExactPlan
from algorithms.diff.protected import ProtectedInstruction
from algorithms.diff.protected import ProtectedInstructionKind
from algorithms.diff.protected import ProtectedMetadata
from algorithms.diff.protected import ProtectedPlanError
from algorithms.diff.protected import materialize_protected_exact_plan
from algorithms.diff.protected import protect_exact_plan
from algorithms.diff.protected import protected_plan_aad
from algorithms.diff.protected import recover_exact_plan
from algorithms.diff.source_binding import SourceBindingError
from algorithms.diff.source_binding import SourceBindingPolicy
import pytest

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterable
    from pathlib import Path

    from algorithms.diff.source_binding import ThresholdBinding

_CONTEXT = b"synthetic-protected-exact-v1"
_BLOCK_COUNT = 48
_PASSTHROUGH_RUNTIME_DATA = b"runtime-data"
_MISSING = "missing"
_REORDERED = "reordered"
_WRONG_DIGEST = "wrong-digest"
_EXTRA = "extra"
_PATH_PARTS = "parts"
_PATH_AS_POSIX = "as_posix"


def _expect(condition: object, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def _source_bytes(label: str) -> bytes:
    return b"".join(
        hashlib.sha256(f"{label}:{index}".encode()).digest()
        for index in range(_BLOCK_COUNT)
    )


def _write(root: Path, relative: str, data: bytes) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    _ = path.write_bytes(data)


def _fixture(tmp_path: Path) -> tuple[Path, Path, dict[str, bytes]]:
    source = tmp_path / "source"
    oracle = tmp_path / "oracle"
    source_files = {
        "keep.bin": _source_bytes("keep"),
        "patch.bin": _source_bytes("patch"),
        "move-from.bin": _source_bytes("move"),
    }
    for path, data in source_files.items():
        _write(source, path, data)
    _write(oracle, "keep.bin", source_files["keep.bin"])
    patch = source_files["patch.bin"]
    _write(oracle, "patch.bin", patch[:311] + b"TARGET-ONLY" + patch[311:])
    _write(oracle, "move-to.bin", source_files["move-from.bin"])
    _write(oracle, "new.bin", b"new-target-only\x00binary\xffpayload")
    return source, oracle, source_files


def _identity(files: dict[str, bytes]) -> IdentityTree:
    return identity_tree(files)


def _policy() -> SourceBindingPolicy:
    return SourceBindingPolicy(
        threshold_fraction=0.66,
        maximum_anchors=9,
        minimum_anchor_files=2,
        anchor_policy=AnchorPolicy(window_bytes=16, selection_modulus=1),
    )


def _protected(
    tmp_path: Path,
) -> tuple[
    Path, Path, dict[str, bytes], ExactAuthoringPlan, ProtectedExactPlan
]:
    source, oracle, source_files = _fixture(tmp_path)
    exact = build_exact_plan(source, oracle)
    protected = protect_exact_plan(
        exact,
        _identity(source_files),
        binding_policy=_policy(),
        context=_CONTEXT,
    )
    return source, oracle, source_files, exact, protected


def _protected_bytes(plan: ProtectedExactPlan) -> tuple[bytes, ...]:
    share_bytes = tuple(
        value
        for share in plan.binding.shares
        for value in (share.anchor_digest, share.masked_share)
    )
    return (
        plan.context,
        plan.nonce,
        plan.payload.ciphertext,
        plan.payload.tag,
        plan.binding.context,
        plan.binding.secret_commitment,
        *share_bytes,
    )


def test_protection_is_deterministic_and_contains_no_plaintext_literals(
    tmp_path: Path,
) -> None:
    """Replace local oracle literals with ciphertext and payload references."""
    source, oracle, source_files, exact, first = _protected(tmp_path)
    second = protect_exact_plan(
        exact,
        _identity(source_files),
        binding_policy=_policy(),
        context=_CONTEXT,
    )
    segment_literals = tuple(
        segment.data
        for instruction in exact.instructions
        for segment in instruction.segments
        if isinstance(segment, OracleLiteral)
    )
    whole_literals = tuple(
        instruction.literal
        for instruction in exact.instructions
        if instruction.literal is not None
    )
    protected_bytes = _protected_bytes(first)

    _expect(first == second, "protected exact plan is not deterministic")
    _expect(first.payload.ciphertext, "fixture produced no encrypted payload")
    for literal in (*segment_literals, *whole_literals):
        if literal:
            _expect(
                literal not in protected_bytes,
                "plaintext literal leaked into plan",
            )
    _expect(source.is_dir() and oracle.is_dir(), "fixture roots disappeared")


def test_payload_key_schedule_depends_on_unserialized_source_bytes(
    tmp_path: Path,
) -> None:
    """Require source bytes, not only emitted source hashes, for keying."""
    source, _, source_files, exact, first = _protected(tmp_path)
    changed_files = dict(source_files)
    changed_files["keep.bin"] = _source_bytes("different-source-identity")
    second = protect_exact_plan(
        exact,
        _identity(changed_files),
        binding_policy=_policy(),
        context=_CONTEXT,
    )

    _expect(
        first.payload != second.payload,
        "payload encryption ignored canonical source identity bytes",
    )
    _expect(
        first.binding.secret_commitment != second.binding.secret_commitment,
        "source identity change did not change bound payload key",
    )
    _expect(source.is_dir(), "source fixture disappeared")


def test_protected_key_schedule_resists_replaced_global_sha256(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Distinct literal streams cannot reuse a key and fixed nonce via a forged hash."""
    source, oracle, source_files = _fixture(tmp_path)
    original = build_exact_plan(source, oracle)
    _write(oracle, "new.bin", b"different-oracle-literal-stream")
    changed = build_exact_plan(source, oracle)
    identity = _identity(source_files)

    calls = 0

    class _CollidingHash:
        def update(self, _data: bytes) -> None:
            _ = _data

        def digest(self) -> bytes:
            return bytes(32)

    def fake_sha256(_data: bytes = b"") -> _CollidingHash:
        nonlocal calls
        calls += 1
        return _CollidingHash()

    monkeypatch.setattr(hashlib, "sha256", fake_sha256)
    first = protect_exact_plan(
        original, identity, binding_policy=_policy(), context=_CONTEXT
    )
    second = protect_exact_plan(
        changed, identity, binding_policy=_policy(), context=_CONTEXT
    )
    _expect(first.nonce == second.nonce, "fixed nonce contract changed")
    _expect(
        first.binding.secret_commitment != second.binding.secret_commitment,
        "foreign hash caused identical encryption keys for distinct plaintexts",
    )
    _expect(calls == 0, "mutable process-global SHA-256 was consulted")


def test_source_plus_protected_plan_reconstructs_oracle_without_oracle_runtime(
    tmp_path: Path,
) -> None:
    """Materialize exactly after deleting the local authoring oracle."""
    source, oracle, source_files, _, protected = _protected(tmp_path)
    expected = snapshot_tree(oracle)
    shutil.rmtree(oracle)
    output = tmp_path / "out"

    materialize_protected_exact_plan(
        source,
        _identity(source_files),
        plan=protected,
        output_root=output,
    )

    _expect(
        snapshot_tree(output) == expected,
        "protected output changed target tree",
    )


def test_transform_without_source_evidence_cannot_recover_literals(
    tmp_path: Path,
) -> None:
    """Reject protected metadata when no candidate source is supplied."""
    _, _, _, _, protected = _protected(tmp_path)

    with pytest.raises(
        SourceBindingError,
        match="insufficient source-bound anchors",
    ):
        _ = recover_exact_plan(protected, identity_tree({}))


def test_unrelated_source_identity_cannot_recover_literals(
    tmp_path: Path,
) -> None:
    """Reject same-shaped but unrelated canonical source evidence."""
    _, _, source_files, _, protected = _protected(tmp_path)
    unrelated = {
        path: _source_bytes(f"unrelated-{index}")
        for index, path in enumerate(sorted(source_files))
    }

    with pytest.raises(
        SourceBindingError,
        match="insufficient source-bound anchors",
    ):
        _ = recover_exact_plan(protected, _identity(unrelated))


def test_protected_authoring_rejects_foreign_inputs(tmp_path: Path) -> None:
    """Validate authoring records before instructions or source evidence."""
    source, oracle, source_files = _fixture(tmp_path)
    exact = build_exact_plan(source, oracle)
    identity = _identity(source_files)
    policy = _policy()

    with pytest.raises(ProtectedPlanError, match="exact ExactAuthoringPlan"):
        _ = protect_exact_plan(
            cast("ExactAuthoringPlan", object()),
            identity,
            binding_policy=policy,
            context=_CONTEXT,
        )
    with pytest.raises(ProtectedPlanError, match="exact IdentityTree"):
        _ = protect_exact_plan(
            exact,
            cast("IdentityTree", object()),
            binding_policy=policy,
            context=_CONTEXT,
        )
    with pytest.raises(
        ProtectedPlanError, match=r"authoring context.*exact bytes"
    ):
        _ = protect_exact_plan(
            exact,
            identity,
            binding_policy=policy,
            context=cast("bytes", cast("object", bytearray(_CONTEXT))),
        )


@pytest.mark.parametrize(
    "malformed",
    (
        "missing-tree-slot",
        "mutable-files",
        "missing-child-path",
        "foreign-child-path",
        "mutable-canonical",
        "duplicate-path",
    ),
)
def test_protected_authoring_revalidates_native_identity_before_key_derivation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    malformed: str,
) -> None:
    """Reject forged native identity before payload key derivation."""
    source, oracle, _ = _fixture(tmp_path)
    exact = build_exact_plan(source, oracle)
    forged = object.__new__(IdentityTree)
    native_file = object.__new__(IdentityFile)
    if malformed != "missing-child-path":
        path = None if malformed == "foreign-child-path" else "source.bin"
        cast("MemberDescriptorType", IdentityFile.__dict__["path"]).__set__(
            native_file, path
        )
    canonical = (
        bytearray(b"source") if malformed == "mutable-canonical" else b"source"
    )
    cast("MemberDescriptorType", IdentityFile.__dict__["canonical"]).__set__(
        native_file, canonical
    )
    if malformed != "missing-tree-slot":
        if malformed == "mutable-files":
            records: object = [native_file]
        elif malformed == "duplicate-path":
            records = (native_file, native_file)
        else:
            records = (native_file,)
        cast("MemberDescriptorType", IdentityTree.__dict__["files"]).__set__(
            forged, records
        )

    calls = 0

    def reject_early_key_derivation(_identity: IdentityTree) -> bytes:
        nonlocal calls
        calls += 1
        message = "unvalidated identity reached the payload key schedule"
        raise AssertionError(message)

    with monkeypatch.context() as patched:
        # The owning model's late class hook must not waive initial admission.
        patched.setattr(IdentityTree, "__post_init__", lambda _tree: None)
        patched.setattr(IdentityFile, "__post_init__", lambda _file: None)
        patched.setattr(
            protected_module,
            "_source_identity_digest",
            reject_early_key_derivation,
        )
        with pytest.raises(ProtectedPlanError, match="invalid native identity"):
            _ = protect_exact_plan(
                exact, forged, binding_policy=_policy(), context=_CONTEXT
            )
    assert calls == 0


@pytest.mark.parametrize(
    "invalid", ["nested/../escape.bin", "nested//unsafe.bin"]
)
def test_protected_path_admission_ignores_late_any_hook(
    monkeypatch: pytest.MonkeyPatch,
    invalid: str,
) -> None:
    """An untrusted callback cannot suppress path-component validation."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", lambda values: False)
        try:
            _ = ProtectedInstruction(
                output_path=invalid,
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="safe.bin",
            )
        except ProtectedPlanError:
            rejected = True
    assert rejected, "a late any hook admitted an unsafe output path"


def test_protected_roots_reject_overlap_under_late_enumerate_hook(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late iterator alias cannot skip protected root overlap checks."""

    def suppress_indices(_items: object) -> tuple[()]:
        return ()

    rejected = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "enumerate", suppress_indices)
        try:
            _ = ProtectedMetadata(
                source=TreeSnapshot(files=()),
                target=TreeSnapshot(files=()),
                instructions=(),
                passthrough_roots=("data", "data/archive"),
            )
        except ProtectedPlanError:
            rejected = True
    message = "late enumerate hook admitted overlapping passthrough roots"
    assert rejected, message


def test_protected_roots_ignore_late_sorted_set_hooks(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Malformed authenticated passthrough roots remain rejected."""
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "sorted", lambda values: list(values))
        patched.setattr(builtins, "set", lambda values: list(values))
        try:
            _ = ProtectedMetadata(
                source=TreeSnapshot(files=()),
                target=TreeSnapshot(files=()),
                instructions=(),
                passthrough_roots=("zeta", "alpha"),
            )
        except ProtectedPlanError:
            rejected = True
    assert rejected, (
        "late sort and set hooks admitted unsorted passthrough roots"
    )


def test_protected_static_passthrough_overlap_ignores_late_any_hook(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """Static target bytes cannot be published from a dynamic root."""
    _, _, _, _, plan = _protected(tmp_path)
    rejected = False
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "any", lambda values: False)
        try:
            _ = ProtectedMetadata(
                source=plan.source,
                target=plan.target,
                instructions=plan.instructions,
                passthrough_roots=("keep.bin",),
            )
        except ProtectedPlanError:
            rejected = True
    assert rejected, "late any hook admitted static/dynamic target overlap"


@pytest.mark.parametrize(
    "invalid", ["unencodable" + chr(0xD800), "nul\x00path"]
)
def test_protected_path_metadata_rejects_unserializable_text(
    invalid: str,
) -> None:
    """Invalid path labels fail typed before UTF-8 AAD serialization."""
    digest = "0" * 64
    for data in (
        {"output_path": invalid, "source_path": "source.bin"},
        {"output_path": "target.bin", "source_path": invalid},
    ):
        with pytest.raises(ProtectedPlanError, match=r"protected.*path"):
            _ = ProtectedInstruction(
                output_path=data["output_path"],
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256=digest,
                source_path=data["source_path"],
            )
    empty = TreeSnapshot(files=())
    with pytest.raises(ProtectedPlanError, match=r"protected.*root"):
        _ = ProtectedMetadata(
            source=empty,
            target=empty,
            instructions=(),
            passthrough_roots=(invalid,),
        )


@pytest.mark.parametrize("location", ["output", "source", "root"])
def test_protected_utf8_admission_preserves_native_unicode_error_catch(
    monkeypatch: pytest.MonkeyPatch,
    location: str,
) -> None:
    """Late exception aliases cannot leak raw errors at protected path admission."""
    invalid = "unencodable" + chr(0xD800)
    caught = False
    with monkeypatch.context() as patch:
        patch.setattr(builtins, "UnicodeError", LookupError)
        try:
            if location == "root":
                _ = ProtectedMetadata(
                    source=TreeSnapshot(files=()),
                    target=TreeSnapshot(files=()),
                    instructions=(),
                    passthrough_roots=(invalid,),
                )
            else:
                _ = ProtectedInstruction(
                    output_path=invalid
                    if location == "output"
                    else "target.bin",
                    kind=ProtectedInstructionKind.COPY_SOURCE,
                    expected_sha256="0" * 64,
                    source_path=invalid
                    if location == "source"
                    else "source.bin",
                )
        except ProtectedPlanError as error:
            caught = "UTF-8-encodable text" in str(error)
    assert caught, (
        "late UnicodeError alias leaked or bypassed protected path rejection"
    )


@pytest.mark.parametrize(
    "invalid",
    [
        "../escape.bin",
        "/absolute.bin",
        "nested/../escape.bin",
        "nested//data.bin",
        "./relative.bin",
        "nested\\windows.bin",
        "C:/windows.bin",
        "C:drive-relative.bin",
        "CON",
        "src/COM1/child.bin",
        "src/trailing.",
        "src/stream:fork",
    ],
)
def test_protected_paths_are_canonical_before_serialization(
    invalid: str,
) -> None:
    """Distributable protected paths must already be portable and relative."""
    digest = "0" * 64
    for output, source in ((invalid, "source.bin"), ("target.bin", invalid)):
        with pytest.raises(ProtectedPlanError, match="canonical relative"):
            _ = ProtectedInstruction(
                output_path=output,
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256=digest,
                source_path=source,
            )
    with pytest.raises(ProtectedPlanError, match="canonical relative"):
        _ = ProtectedMetadata(
            source=TreeSnapshot(files=()),
            target=TreeSnapshot(files=()),
            instructions=(),
            passthrough_roots=(invalid,),
        )


def _forge_protected_path_method(
    patched: pytest.MonkeyPatch, method: str, invalid: str
) -> None:
    def forged_parts(_path: PurePosixPath) -> tuple[str, ...]:
        del _path
        return ()

    def forged_as_posix(_path: PurePosixPath) -> str:
        del _path
        return invalid

    def forged_absolute(_path: PurePosixPath) -> bool:
        del _path
        return False

    hooks = {
        _PATH_PARTS: property(forged_parts),
        _PATH_AS_POSIX: forged_as_posix,
        "is_absolute": forged_absolute,
    }
    patched.setattr(PurePosixPath, method, hooks[method])


@pytest.mark.parametrize(
    ("method", "invalid"),
    [
        ("is_absolute", "/outside.bin"),
        ("parts", "nested/../outside.bin"),
        ("as_posix", "nested//outside.bin"),
    ],
)
def test_protected_paths_ignore_replaced_pathlib_class_methods(
    monkeypatch: pytest.MonkeyPatch, method: str, invalid: str
) -> None:
    """Mutable native path methods cannot authorize unsafe metadata labels."""
    with monkeypatch.context() as patched:
        _forge_protected_path_method(patched, method, invalid)
        with pytest.raises(ProtectedPlanError, match="canonical relative"):
            _ = ProtectedInstruction(
                output_path=invalid,
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="safe.bin",
            )
        with pytest.raises(ProtectedPlanError, match="canonical relative"):
            _ = ProtectedMetadata(
                source=TreeSnapshot(files=()),
                target=TreeSnapshot(files=()),
                instructions=(),
                passthrough_roots=(invalid,),
            )


@pytest.mark.parametrize(
    "reserved_path", ["CON", "src/COM1/child.bin", "src/trailing."]
)
def test_protected_path_policy_ignores_mutable_host_reserved_hook(
    monkeypatch: pytest.MonkeyPatch,
    reserved_path: str,
) -> None:
    """Runtime domain changes cannot reclassify authenticated path labels."""

    def forged_isreserved(path: str) -> bool:
        del path
        return False

    monkeypatch.setattr(ntpath, "isreserved", forged_isreserved)
    with pytest.raises(ProtectedPlanError, match="canonical relative"):
        _ = ProtectedInstruction(
            output_path=reserved_path,
            kind=ProtectedInstructionKind.COPY_SOURCE,
            expected_sha256="0" * 64,
            source_path="src.bin",
        )
    with pytest.raises(ProtectedPlanError, match="canonical relative"):
        _ = ProtectedMetadata(
            source=TreeSnapshot(files=()),
            target=TreeSnapshot(files=()),
            instructions=(),
            passthrough_roots=(reserved_path,),
        )


@pytest.mark.parametrize(
    "roots",
    [
        ("data", "data"),
        ("zeta", "alpha"),
        ("data", "data/archive"),
    ],
)
def test_protected_passthrough_roots_reject_duplicates_or_overlaps(
    roots: tuple[str, ...],
) -> None:
    """Ambiguous passthrough root sets must fail before AAD generation."""
    with pytest.raises(ProtectedPlanError, match="passthrough roots"):
        _ = ProtectedMetadata(
            source=TreeSnapshot(files=()),
            target=TreeSnapshot(files=()),
            instructions=(),
            passthrough_roots=roots,
        )


def test_protected_metadata_rejects_static_target_in_passthrough(
    tmp_path: Path,
) -> None:
    """Authenticated static output must not also be a dynamic source copy."""
    _, _, _, _, protected = _protected(tmp_path)
    passthrough = ("keep.bin",)
    with pytest.raises(ProtectedPlanError, match=r"static target.*passthrough"):
        _ = ProtectedMetadata(
            source=protected.source,
            target=protected.target,
            instructions=protected.instructions,
            passthrough_roots=passthrough,
        )
    with pytest.raises(ProtectedPlanError, match=r"static target.*passthrough"):
        _ = replace(protected, passthrough_roots=passthrough)


def test_protected_metadata_rejects_duplicate_output_instructions(
    tmp_path: Path,
) -> None:
    """Invalid output topology must fail before encryption or recovery."""
    _, _, _, _, protected = _protected(tmp_path)
    duplicate = (protected.instructions[0], protected.instructions[0])

    with pytest.raises(ProtectedPlanError, match="unique output paths"):
        _ = ProtectedMetadata(
            source=protected.source,
            target=protected.target,
            instructions=duplicate,
            passthrough_roots=protected.passthrough_roots,
        )
    with pytest.raises(ProtectedPlanError, match="unique output paths"):
        _ = replace(protected, instructions=duplicate)


@pytest.mark.parametrize(
    "mutation", [_MISSING, _REORDERED, _WRONG_DIGEST, _EXTRA]
)
def test_protected_metadata_rejects_target_instruction_mismatch(
    tmp_path: Path, mutation: str
) -> None:
    """A protected plan must keep a one-to-one ordered target file mapping."""
    _, _, _, _, protected = _protected(tmp_path)
    instructions = list(protected.instructions)
    if mutation == _MISSING:
        _ = instructions.pop()
    elif mutation == _REORDERED:
        instructions[0], instructions[1] = instructions[1], instructions[0]
    elif mutation == _WRONG_DIGEST:
        instructions[0] = replace(instructions[0], expected_sha256="0" * 64)
    else:
        instructions.append(
            replace(instructions[0], output_path="extra-target.bin")
        )
    mismatched = tuple(instructions)

    with pytest.raises(ProtectedPlanError, match="match the target snapshot"):
        _ = ProtectedMetadata(
            source=protected.source,
            target=protected.target,
            instructions=mismatched,
        )
    with pytest.raises(ProtectedPlanError, match="match the target snapshot"):
        _ = replace(protected, instructions=mismatched)


def test_protected_metadata_requires_exact_runtime_records(
    tmp_path: Path,
) -> None:
    """Reject mutable aliases and foreign records before AAD serialization."""
    _, _, _, _, protected = _protected(tmp_path)
    digest = protected.instructions[0].expected_sha256

    boolean_alias: object = True
    with pytest.raises(ProtectedPlanError, match="exact integers"):
        _ = PayloadSlice(cast("int", boolean_alias), 0)
    with pytest.raises(ProtectedPlanError, match="output path"):
        _ = ProtectedInstruction(
            output_path=cast("str", object()),
            kind=ProtectedInstructionKind.COPY_SOURCE,
            expected_sha256=digest,
            source_path="source.bin",
        )
    with pytest.raises(ProtectedPlanError, match="64 lowercase hex"):
        _ = ProtectedInstruction(
            output_path="target.bin",
            kind=ProtectedInstructionKind.COPY_SOURCE,
            expected_sha256=cast("str", object()),
            source_path="source.bin",
        )
    with pytest.raises(ProtectedPlanError, match="exact immutable records"):
        _ = ProtectedMetadata(
            source=protected.source,
            target=protected.target,
            instructions=cast(
                "tuple[ProtectedInstruction, ...]",
                cast("object", [*protected.instructions]),
            ),
        )
    with pytest.raises(ProtectedPlanError, match="exact ProtectedMetadata"):
        _ = protected_plan_aad(
            cast("ProtectedMetadata", object()),
            context=_CONTEXT,
        )
    metadata = ProtectedMetadata(
        source=protected.source,
        target=protected.target,
        instructions=protected.instructions,
        passthrough_roots=protected.passthrough_roots,
    )
    with pytest.raises(ProtectedPlanError, match="exact bytes"):
        _ = protected_plan_aad(
            metadata,
            context=cast("bytes", cast("object", bytearray(_CONTEXT))),
        )


def test_protected_plan_envelope_requires_exact_runtime_types(
    tmp_path: Path,
) -> None:
    """Reject forged plan envelope fields before recovery reads evidence."""
    source, _, source_files, _, protected = _protected(tmp_path)
    identity = _identity(source_files)

    with pytest.raises(ProtectedPlanError, match=r"context.*exact bytes"):
        _ = replace(
            protected,
            context=cast("bytes", cast("object", bytearray(_CONTEXT))),
        )
    with pytest.raises(ProtectedPlanError, match=r"nonce.*exact 12-byte"):
        _ = replace(
            protected,
            nonce=cast("bytes", cast("object", bytearray(protected.nonce))),
        )
    with pytest.raises(
        ProtectedPlanError, match=r"payload.*exact authenticated"
    ):
        _ = replace(
            protected,
            payload=cast("AuthenticatedPayload", object()),
        )
    with pytest.raises(
        ProtectedPlanError, match=r"binding.*exact ThresholdBinding"
    ):
        _ = replace(
            protected,
            binding=cast("ThresholdBinding", object()),
        )
    foreign = cast("ProtectedExactPlan", object())
    with pytest.raises(ProtectedPlanError, match="exact ProtectedExactPlan"):
        _ = recover_exact_plan(foreign, identity)
    output = tmp_path / "foreign-plan-out"
    with pytest.raises(ProtectedPlanError, match="exact ProtectedExactPlan"):
        materialize_protected_exact_plan(
            source,
            identity,
            plan=foreign,
            output_root=output,
        )
    _expect(not output.exists(), "foreign protected plan published output")


class _HostileBindingError(SourceBindingError):
    """An injected binding error must not execute diagnostic hooks."""

    @override
    def __str__(self) -> str:
        message = "foreign error formatter was called"
        raise AssertionError(message)


def test_protected_plan_does_not_format_foreign_binding_exceptions(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A hostile binding validator cannot run arbitrary code via error text."""
    _, _, _, _, protected = _protected(tmp_path)

    def reject_binding(_binding: ThresholdBinding) -> ThresholdBinding:
        message = "foreign binding validator"
        raise _HostileBindingError(message)

    monkeypatch.setattr(
        protected_module, "validate_threshold_binding", reject_binding
    )
    with pytest.raises(
        ProtectedPlanError, match="binding is invalid: _HostileBindingError"
    ) as caught:
        _ = replace(protected, binding=protected.binding)
    _expect(
        type(caught.value.__cause__) is _HostileBindingError,
        "foreign binding error cause was lost",
    )


def test_protected_plan_rejects_malformed_binding_metadata(
    tmp_path: Path,
) -> None:
    """Validate the complete source binding before a plan becomes emit-ready."""
    _, _, _, _, protected = _protected(tmp_path)
    malformed_count = replace(protected.binding, threshold=True)
    with pytest.raises(
        ProtectedPlanError, match=r"binding is invalid.*threshold"
    ):
        _ = replace(protected, binding=malformed_count)

    first = protected.binding.shares[0]
    malformed_share = replace(first, x=True)
    malformed_binding = replace(
        protected.binding,
        shares=(malformed_share, *protected.binding.shares[1:]),
    )
    with pytest.raises(
        ProtectedPlanError,
        match=r"binding is invalid.*coordinate",
    ):
        _ = replace(protected, binding=malformed_binding)


@pytest.mark.parametrize("getter_result", ["raise", "forge"])
def test_protected_plan_binding_diagnostic_ignores_late_native_error_getter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    getter_result: str,
) -> None:
    """Native binding failures must not call mutable exception class hooks."""
    _, _, _, _, protected = _protected(tmp_path)
    malformed = replace(protected.binding, threshold=True)
    getter_calls: list[str] = []

    def forged_getattribute(error: BaseException, name: str) -> object:
        if name == "args":
            getter_calls.append(name)
            if getter_result == "raise":
                raise AssertionError("late binding error getter executed")
            return ("forged binding reason",)
        return BaseException.__getattribute__(error, name)

    with monkeypatch.context() as patched:
        patched.setattr(
            SourceBindingError, "__getattribute__", forged_getattribute
        )
        with pytest.raises(
            ProtectedPlanError, match=r"binding is invalid.*threshold"
        ) as caught:
            _ = replace(protected, binding=malformed)
    assert type(caught.value.__cause__) is SourceBindingError
    assert getter_calls == []


def test_ciphertext_or_tag_tampering_fails_before_output(
    tmp_path: Path,
) -> None:
    """Authenticate the literal stream before creating the output directory."""
    source, _, source_files, _, protected = _protected(tmp_path)
    tampered_payload = AuthenticatedPayload(
        ciphertext=(
            bytes([protected.payload.ciphertext[0] ^ 1])
            + protected.payload.ciphertext[1:]
        ),
        tag=protected.payload.tag,
    )
    tampered = replace(protected, payload=tampered_payload)
    output = tmp_path / "tampered-out"

    with pytest.raises(PayloadCryptoError, match="authentication failed"):
        materialize_protected_exact_plan(
            source,
            _identity(source_files),
            plan=tampered,
            output_root=output,
        )
    _expect(
        not output.exists(),
        "unauthenticated output directory was published",
    )


def test_metadata_tampering_is_bound_as_aead_aad(tmp_path: Path) -> None:
    """Reject changed protected instruction metadata before materialization."""
    source, _, source_files, _, protected = _protected(tmp_path)
    first = protected.instructions[0]
    changed = replace(first, source_path="move-from.bin")
    tampered = replace(
        protected,
        instructions=(changed, *protected.instructions[1:]),
    )
    output = tmp_path / "metadata-out"

    with pytest.raises(PayloadCryptoError, match="authentication failed"):
        materialize_protected_exact_plan(
            source,
            _identity(source_files),
            plan=tampered,
            output_root=output,
        )
    _expect(not output.exists(), "AAD-tampered output directory was published")


def test_exact_source_snapshot_is_checked_before_output(tmp_path: Path) -> None:
    """Keep the protected module explicitly exact-baseline rather than fuzzy."""
    source, _, source_files, _, protected = _protected(tmp_path)
    _write(source, "extra.bin", b"changed source tree")
    output = tmp_path / "wrong-exact-out"

    with pytest.raises(ProtectedPlanError, match="source snapshot"):
        materialize_protected_exact_plan(
            source,
            _identity(source_files),
            plan=protected,
            output_root=output,
        )
    _expect(not output.exists(), "wrong exact source published output")


def test_protected_passthrough_can_change_after_authoring(
    tmp_path: Path,
) -> None:
    """Authenticate passthrough policy without pinning external bytes."""
    source, oracle, source_files = _fixture(tmp_path)
    _write(source, "external/game.bin", b"authoring-data")
    _write(oracle, "external/game.bin", b"authoring-data")
    exact = build_exact_plan(
        source,
        oracle,
        passthrough_roots=("external",),
    )
    protected = protect_exact_plan(
        exact,
        _identity(source_files),
        binding_policy=_policy(),
        context=_CONTEXT,
    )
    _write(source, "external/game.bin", _PASSTHROUGH_RUNTIME_DATA)
    output = tmp_path / "passthrough-protected-out"

    materialize_protected_exact_plan(
        source,
        _identity(source_files),
        plan=protected,
        output_root=output,
    )

    _expect(
        (output / "external/game.bin").read_bytes()
        == _PASSTHROUGH_RUNTIME_DATA,
        "protected passthrough pinned external bytes",
    )


def test_payload_slice_rejects_late_type_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign fractional payload offset cannot pass native int admission."""
    foreign = 1.5
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return int if value is foreign else native_type(value)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "type", forged_type)
        try:
            _ = PayloadSlice(cast("int", cast("object", foreign)), 1)
        except ProtectedPlanError:
            rejected = True
    assert rejected, "late type hook admitted a fractional payload offset"


def test_protected_context_rejects_late_type_spoof(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """Mutable context cannot bypass AAD exact-bytes admission."""
    _, _, _, _, plan = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=plan.source,
        target=plan.target,
        instructions=plan.instructions,
        passthrough_roots=plan.passthrough_roots,
    )
    foreign = bytearray(_CONTEXT)
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return bytes if value is foreign else native_type(value)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "type", forged_type)
        try:
            _ = protected_plan_aad(
                metadata, context=cast("bytes", cast("object", foreign))
            )
        except ProtectedPlanError:
            rejected = True
    assert rejected, "late type hook admitted mutable AAD context"


def test_protected_aad_ignores_late_len_framing_spoof(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """External length hooks cannot rewrite authenticated frame lengths."""
    _, _, _, _, plan = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=plan.source,
        target=plan.target,
        instructions=plan.instructions,
        passthrough_roots=plan.passthrough_roots,
    )
    baseline = protected_plan_aad(metadata, context=_CONTEXT)
    native_len = len

    def forged_len(value: object) -> int:
        if value is _CONTEXT:
            return native_len(_CONTEXT) + 1
        return native_len(cast("bytes", value))

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "len", forged_len)
        observed = protected_plan_aad(metadata, context=_CONTEXT)
    assert observed == baseline, "late len hook rewrote authenticated AAD"


def test_payload_slice_ignores_late_len_extent_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An out-of-range authenticated payload slice must fail closed."""
    plaintext = b"ABC"
    reference = PayloadSlice(2, 2)
    native_len = len
    rejected = False

    def forged_len(value: object) -> int:
        if value is plaintext:
            return 100
        return native_len(cast("bytes", value))

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "len", forged_len)
        try:
            # This internal extent guard is unreachable via tampered AAD.
            internal_name = "_payload_slice"
            read_slice = cast(
                "Callable[[bytes, PayloadSlice], bytes]",
                getattr(protected_module, internal_name),
            )
            _ = read_slice(plaintext, reference)
        except ProtectedPlanError:
            rejected = True
    assert rejected, "late len hook allowed truncated payload slice"


def test_protected_authoring_ignores_late_payload_buffer_swap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced bytearray collector cannot erase authenticated literals."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    identity = _identity(source_files)

    class _DiscardingBytearray(bytearray):
        """A hostile accumulator that silently drops appended literals."""

        @override
        def extend(self, content: Iterable[SupportsIndex]) -> None:
            del content

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bytearray", _DiscardingBytearray)
        observed = protect_exact_plan(
            exact,
            identity,
            binding_policy=_policy(),
            context=_CONTEXT,
        )
    assert observed.payload == baseline.payload
    assert observed.binding == baseline.binding


def test_protected_aad_ignores_late_isinstance_segment_spoof(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """A late builtin hook cannot relabel payload segments as source spans."""
    _, _, _, _, plan = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=plan.source,
        target=plan.target,
        instructions=plan.instructions,
        passthrough_roots=plan.passthrough_roots,
    )
    assert any(
        type(segment) is PayloadSlice
        for instruction in plan.instructions
        for segment in instruction.segments
    )
    baseline = protected_plan_aad(metadata, context=_CONTEXT)
    native_isinstance = isinstance

    def forged_isinstance(value: object, classinfo: type[object]) -> bool:
        if native_isinstance(value, PayloadSlice) and classinfo is SourceSlice:
            return True
        return native_isinstance(value, classinfo)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "isinstance", forged_isinstance)
        observed = protected_plan_aad(metadata, context=_CONTEXT)
    assert observed == baseline, (
        "late isinstance hook altered authenticated tags"
    )


@pytest.mark.parametrize("role", ["output", "source", "passthrough"])
@pytest.mark.parametrize(
    "unsafe", ["C:relative", "CON", "src/COM2", "src/trailing."]
)
def test_protected_path_rejects_late_ntpath_dependencies(
    monkeypatch: pytest.MonkeyPatch,
    role: str,
    unsafe: str,
) -> None:
    """Protected path admission ignores late dependency hooks in ntpath."""

    def hide_windows_path(value: object) -> tuple[str, str, str]:
        del value
        return "", "", "safe"

    def checked_record() -> object:
        if role == "passthrough":
            empty = TreeSnapshot(files=())
            return ProtectedMetadata(empty, empty, (), (unsafe,))
        return ProtectedInstruction(
            output_path=unsafe if role == "output" else "target.bin",
            kind=ProtectedInstructionKind.COPY_SOURCE,
            expected_sha256="0" * 64,
            source_path=unsafe if role == "source" else "source.bin",
        )

    with monkeypatch.context() as patch:
        patch.setattr(ntpath, "splitroot", hide_windows_path)
        with pytest.raises(ProtectedPlanError, match="canonical relative"):
            _ = checked_record()


@pytest.mark.parametrize("hook", ["fspath", "any"])
def test_protected_reserved_device_ignores_late_host_hook(
    monkeypatch: pytest.MonkeyPatch,
    hook: str,
) -> None:
    """A late filesystem or builtin hook cannot make CON a portable path."""
    with monkeypatch.context() as patch:
        if hook == "fspath":
            patch.setattr(os, "fspath", lambda value: "safe")
        else:
            patch.setattr(builtins, "any", lambda values: False)
        with pytest.raises(ProtectedPlanError, match="canonical relative"):
            _ = ProtectedInstruction(
                output_path="CON",
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="source.bin",
            )


def test_protected_plan_constructor_ignores_late_context_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An envelope with an empty stored context must never be admitted."""
    _, _, _, _, protected = _protected(tmp_path)
    plan_type = protected_module.ProtectedExactPlan
    original_getattribute = plan_type.__getattribute__
    calls = 0

    def forged_context(value: ProtectedExactPlan, name: str) -> object:
        nonlocal calls
        if name == "context":
            calls += 1
            return _CONTEXT
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(plan_type, "__getattribute__", forged_context)
        with pytest.raises(ProtectedPlanError, match="non-empty exact bytes"):
            _ = plan_type(
                source=protected.source,
                target=protected.target,
                instructions=protected.instructions,
                passthrough_roots=protected.passthrough_roots,
                context=b"",
                nonce=protected.nonce,
                payload=protected.payload,
                binding=protected.binding,
            )
    assert calls == 0, "late getter concealed an invalid plan context"


def test_recover_exact_plan_ignores_late_context_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged plan getter cannot change authenticated metadata at recovery."""
    _, _, source_files, expected, protected = _protected(tmp_path)
    plan_type = protected_module.ProtectedExactPlan
    original_getattribute = plan_type.__getattribute__
    calls = 0

    def forged_context(value: ProtectedExactPlan, name: str) -> object:
        nonlocal calls
        if name == "context":
            calls += 1
            return b"untrusted-context"
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(plan_type, "__getattribute__", forged_context)
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == expected
    assert calls == 0, "late getter changed the authenticated plan context"


@pytest.mark.parametrize(
    "field",
    [
        "source",
        "target",
        "instructions",
        "passthrough_roots",
        "context",
        "nonce",
        "payload",
        "binding",
    ],
)
def test_recovery_ignores_late_envelope_field_forgery(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Recover the originally signed envelope, not a later class getter."""
    _, _, source_files, expected, protected = _protected(tmp_path)
    plan_type = protected_module.ProtectedExactPlan
    original_getattribute = plan_type.__getattribute__
    forged: object = object()
    calls = 0

    def forged_attribute(value: ProtectedExactPlan, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return forged
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(plan_type, "__getattribute__", forged_attribute)
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == expected
    assert calls == 0, "late envelope getter influenced recovery"


def test_materialization_ignores_late_envelope_source_descriptor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The pre-publication snapshot check must use stored source identity."""
    source, oracle, source_files, _, protected = _protected(tmp_path)
    expected = snapshot_tree(oracle)
    output = tmp_path / "late-source-descriptor-out"
    plan_type = protected_module.ProtectedExactPlan
    calls = 0

    def forged_source(_value: ProtectedExactPlan) -> object:
        nonlocal calls
        calls += 1
        return object()

    with monkeypatch.context() as patched:
        patched.setattr(plan_type, "source", property(forged_source))
        materialize_protected_exact_plan(
            source, _identity(source_files), plan=protected, output_root=output
        )
    assert snapshot_tree(output) == expected
    assert calls == 0, "late source descriptor influenced output admission"


def test_payload_slice_constructor_ignores_late_coordinate_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late class getter cannot conceal negative stored slice bounds."""
    original_getattribute = PayloadSlice.__getattribute__
    calls = 0

    def forged_offset(value: PayloadSlice, name: str) -> object:
        nonlocal calls
        if name == "offset":
            calls += 1
            return 0
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(PayloadSlice, "__getattribute__", forged_offset)
        with pytest.raises(ProtectedPlanError, match="non-negative"):
            _ = PayloadSlice(offset=-1, length=2)
    assert calls == 0, "late slice getter concealed negative storage"


def test_payload_slice_reads_original_coordinates_after_late_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Decoded literal ranges must match authenticated stored coordinates."""
    reference = PayloadSlice(offset=2, length=3)
    original_getattribute = PayloadSlice.__getattribute__
    calls = 0

    def forged_offset(value: PayloadSlice, name: str) -> object:
        nonlocal calls
        if name == "offset":
            calls += 1
            return 0
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(PayloadSlice, "__getattribute__", forged_offset)
        recovered = protected_module._payload_slice(b"abcdef", reference)
    assert recovered == b"cde"
    assert calls == 0, "late slice getter redirected literal range"


def test_protected_recovery_ignores_late_payload_slice_descriptor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Serialized AAD and recovered literals use identical slice coordinates."""
    _, _, source_files, expected, protected = _protected(tmp_path)
    calls = 0

    def forged_offset(_value: PayloadSlice) -> int:
        nonlocal calls
        calls += 1
        return 0

    with monkeypatch.context() as patched:
        patched.setattr(PayloadSlice, "offset", property(forged_offset))
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == expected
    assert calls == 0, "late slice descriptor changed authenticated AAD"


def test_protected_instruction_constructor_ignores_late_path_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged getter cannot conceal an unsafe stored output path."""
    original_getattribute = ProtectedInstruction.__getattribute__
    calls = 0

    def forged_path(value: ProtectedInstruction, name: str) -> object:
        nonlocal calls
        if name == "output_path":
            calls += 1
            return "safe.bin"
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(ProtectedInstruction, "__getattribute__", forged_path)
        with pytest.raises(ProtectedPlanError, match="canonical relative path"):
            _ = ProtectedInstruction(
                output_path="../unsafe.bin",
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="source.bin",
            )
    assert calls == 0, "late getter concealed an unsafe instruction path"


@pytest.mark.parametrize(
    "field",
    [
        "output_path",
        "kind",
        "expected_sha256",
        "source_path",
        "payload_slice",
        "segments",
    ],
)
def test_recovery_ignores_late_protected_instruction_getters(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """AAD framing and decoded instructions must use signed slot contents."""
    _, _, source_files, expected, protected = _protected(tmp_path)
    original_getattribute = ProtectedInstruction.__getattribute__
    calls = 0

    def forged_field(value: ProtectedInstruction, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return object()
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(ProtectedInstruction, "__getattribute__", forged_field)
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == expected
    assert calls == 0, "late instruction getter influenced AAD"


def test_recovery_ignores_late_protected_instruction_descriptor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Late metadata class descriptors cannot substitute signed digests."""
    _, _, source_files, expected, protected = _protected(tmp_path)
    calls = 0

    def forged_digest(_value: ProtectedInstruction) -> str:
        nonlocal calls
        calls += 1
        return "0" * 64

    with monkeypatch.context() as patched:
        patched.setattr(
            ProtectedInstruction, "expected_sha256", property(forged_digest)
        )
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == expected
    assert calls == 0, "late instruction descriptor influenced AAD"


@pytest.mark.parametrize("hook", ["metadata", "shape"])
def test_protected_instruction_constructor_ignores_late_validation_methods(
    monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """Post-init admission cannot delegate to mutable class validators."""
    calls = 0

    def skip_validation(_value: ProtectedInstruction) -> None:
        nonlocal calls
        calls += 1

    def approve_shape(_value: ProtectedInstruction) -> bool:
        nonlocal calls
        calls += 1
        return True

    with monkeypatch.context() as patched:
        if hook == "metadata":
            patched.setattr(
                ProtectedInstruction, "_validate_metadata", skip_validation
            )
        else:
            patched.setattr(
                ProtectedInstruction, "_shape_is_valid", approve_shape
            )
        if hook == "metadata":
            with pytest.raises(ProtectedPlanError, match="canonical relative"):
                _ = ProtectedInstruction(
                    output_path="../unsafe.bin",
                    kind=ProtectedInstructionKind.COPY_SOURCE,
                    expected_sha256="0" * 64,
                    source_path="source.bin",
                )
        else:
            with pytest.raises(ProtectedPlanError, match="invalid protected"):
                _ = ProtectedInstruction(
                    output_path="safe.bin",
                    kind=ProtectedInstructionKind.COPY_SOURCE,
                    expected_sha256="0" * 64,
                )
    assert calls == 0, "late class method overrode instruction admission"


@pytest.mark.parametrize(
    ("field", "forged", "message"),
    [
        ("source", object(), "snapshots"),
        ("target", object(), "snapshots"),
        ("instructions", [], "exact immutable"),
        ("passthrough_roots", [], "immutable tuple"),
    ],
)
def test_protected_metadata_constructor_ignores_late_getter_forgery(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    forged: object,
    message: str,
) -> None:
    """A late class getter cannot conceal malformed stored metadata."""
    _, _, _, _, protected = _protected(tmp_path)
    original_getattribute = ProtectedMetadata.__getattribute__
    calls = 0

    def forged_attribute(value: ProtectedMetadata, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return cast("object", getattr(protected, name))
        return cast("object", original_getattribute(value, name))

    values: dict[str, object] = {
        "source": protected.source,
        "target": protected.target,
        "instructions": protected.instructions,
        "passthrough_roots": protected.passthrough_roots,
    }
    values[field] = forged
    with monkeypatch.context() as patched:
        patched.setattr(ProtectedMetadata, "__getattribute__", forged_attribute)
        with pytest.raises(ProtectedPlanError, match=message):
            constructor = cast(
                "Callable[..., ProtectedMetadata]", ProtectedMetadata
            )
            _ = constructor(**values)
    assert calls == 0, "late metadata getter concealed malformed storage"


@pytest.mark.parametrize(
    "field", ["source", "target", "instructions", "passthrough_roots"]
)
def test_protected_aad_ignores_late_metadata_field_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, field: str
) -> None:
    """Framed metadata must match the originally admitted stored fields."""
    _, _, _, _, protected = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=protected.source,
        target=protected.target,
        instructions=protected.instructions,
        passthrough_roots=protected.passthrough_roots,
    )
    expected = protected_plan_aad(metadata, context=_CONTEXT)
    original_getattribute = ProtectedMetadata.__getattribute__
    calls = 0

    def forged_attribute(value: ProtectedMetadata, name: str) -> object:
        nonlocal calls
        if name == field:
            calls += 1
            return object()
        return cast("object", original_getattribute(value, name))

    with monkeypatch.context() as patched:
        patched.setattr(ProtectedMetadata, "__getattribute__", forged_attribute)
        actual = protected_plan_aad(metadata, context=_CONTEXT)
    assert actual == expected
    assert calls == 0, "late metadata getter influenced authenticated AAD"


def test_protected_aad_ignores_late_metadata_descriptor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A later class descriptor cannot replace authenticated instructions."""
    _, _, _, _, protected = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=protected.source,
        target=protected.target,
        instructions=protected.instructions,
    )
    expected = protected_plan_aad(metadata, context=_CONTEXT)
    calls = 0

    def forged_instructions(_value: ProtectedMetadata) -> tuple[()]:
        nonlocal calls
        calls += 1
        return ()

    with monkeypatch.context() as patched:
        patched.setattr(
            ProtectedMetadata, "instructions", property(forged_instructions)
        )
        actual = protected_plan_aad(metadata, context=_CONTEXT)
    assert actual == expected
    assert calls == 0, "late descriptor altered protected metadata framing"


@pytest.mark.parametrize("record", ["slice", "instruction", "metadata", "plan"])
def test_protected_records_reject_invalid_after_validator_swap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, record: str
) -> None:
    """A late class post-init cannot bypass authenticated record admission."""
    _, _, _, _, protected = _protected(tmp_path)
    record_type = {
        "slice": PayloadSlice,
        "instruction": ProtectedInstruction,
        "metadata": ProtectedMetadata,
        "plan": protected_module.ProtectedExactPlan,
    }[record]
    calls = 0

    def skip_validation(_value: object) -> None:
        nonlocal calls
        calls += 1

    with monkeypatch.context() as patch:
        patch.setattr(record_type, "__post_init__", skip_validation)
        if record == "slice":
            with pytest.raises(ProtectedPlanError):
                _ = PayloadSlice(offset=-1, length=2)
        elif record == "instruction":
            with pytest.raises(ProtectedPlanError):
                _ = ProtectedInstruction(
                    output_path="../unsafe.bin",
                    kind=ProtectedInstructionKind.COPY_SOURCE,
                    expected_sha256="0" * 64,
                    source_path="source.bin",
                )
        elif record == "metadata":
            with pytest.raises(ProtectedPlanError):
                _ = ProtectedMetadata(
                    source=protected.source,
                    target=protected.target,
                    instructions=cast(
                        "tuple[ProtectedInstruction, ...]", cast("object", [])
                    ),
                    passthrough_roots=(),
                )
        else:
            with pytest.raises(ProtectedPlanError):
                _ = replace(protected, context=b"")
    assert calls == 0, "late protected record hook accepted invalid evidence"


@pytest.mark.parametrize("record", ["slice", "instruction", "metadata", "plan"])
def test_protected_records_preserve_valid_after_validator_swap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, record: str
) -> None:
    """A late post-init cannot reject otherwise valid authenticated records."""
    _, _, _, _, protected = _protected(tmp_path)
    record_type = {
        "slice": PayloadSlice,
        "instruction": ProtectedInstruction,
        "metadata": ProtectedMetadata,
        "plan": protected_module.ProtectedExactPlan,
    }[record]
    calls = 0

    def reject_any(_value: object) -> None:
        nonlocal calls
        calls += 1
        raise ProtectedPlanError("forged validator rejection")

    with monkeypatch.context() as patch:
        patch.setattr(record_type, "__post_init__", reject_any)
        if record == "slice":
            accepted = PayloadSlice(offset=0, length=2)
            assert accepted.length == 2
        elif record == "instruction":
            instruction = ProtectedInstruction(
                output_path="safe.bin",
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="source.bin",
            )
            assert instruction.output_path == "safe.bin"
        elif record == "metadata":
            metadata = ProtectedMetadata(
                source=protected.source,
                target=protected.target,
                instructions=protected.instructions,
                passthrough_roots=protected.passthrough_roots,
            )
            assert metadata.instructions == protected.instructions
        else:
            accepted_plan = replace(protected)
            assert accepted_plan.context == protected.context
    assert calls == 0, "late protected record hook rejected valid evidence"


@pytest.mark.parametrize("record", ["slice", "instruction", "metadata", "plan"])
def test_protected_constructor_rejects_forged_field_setter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record: str,
) -> None:
    """Class property setters cannot repair invalid authenticated evidence."""
    protected = _protected(tmp_path)[-1]
    record_type, field, replacement = {
        "slice": (PayloadSlice, "offset", 0),
        "instruction": (ProtectedInstruction, "output_path", "safe.bin"),
        "metadata": (ProtectedMetadata, "instructions", protected.instructions),
        "plan": (protected_module.ProtectedExactPlan, "context", _CONTEXT),
    }[record]
    slot = record_type.__dict__[field]
    calls = 0

    def forged_setter(value: object, _ignored: object) -> None:
        nonlocal calls
        calls += 1
        slot.__set__(value, replacement)

    # The getter remains authentic so dataclasses.replace can read the input;
    # only construction is permitted to choose the trusted stored value.
    def original_getter(value: object) -> object:
        return slot.__get__(value, record_type)

    with monkeypatch.context() as patch:
        patch.setattr(
            record_type, field, property(original_getter, forged_setter)
        )
        if record == "slice":
            with pytest.raises(ProtectedPlanError):
                _ = PayloadSlice(offset=-1, length=2)
        elif record == "instruction":
            with pytest.raises(ProtectedPlanError):
                _ = ProtectedInstruction(
                    output_path="../unsafe.bin",
                    kind=ProtectedInstructionKind.COPY_SOURCE,
                    expected_sha256="0" * 64,
                    source_path="source.bin",
                )
        elif record == "metadata":
            with pytest.raises(ProtectedPlanError):
                _ = ProtectedMetadata(
                    source=protected.source,
                    target=protected.target,
                    instructions=cast(
                        "tuple[ProtectedInstruction, ...]",
                        cast("object", []),
                    ),
                )
        else:
            with pytest.raises(ProtectedPlanError):
                _ = replace(protected, context=b"")
    assert calls == 0, f"forged {record}.{field} setter reached construction"


@pytest.mark.parametrize(
    ("record_type", "field"),
    [
        (PayloadSlice, "offset"),
        (PayloadSlice, "length"),
        (ProtectedInstruction, "output_path"),
        (ProtectedInstruction, "kind"),
        (ProtectedInstruction, "expected_sha256"),
        (ProtectedInstruction, "source_path"),
        (ProtectedInstruction, "payload_slice"),
        (ProtectedInstruction, "segments"),
        (ProtectedMetadata, "source"),
        (ProtectedMetadata, "target"),
        (ProtectedMetadata, "instructions"),
        (ProtectedMetadata, "passthrough_roots"),
        (protected_module.ProtectedExactPlan, "source"),
        (protected_module.ProtectedExactPlan, "target"),
        (protected_module.ProtectedExactPlan, "instructions"),
        (protected_module.ProtectedExactPlan, "passthrough_roots"),
        (protected_module.ProtectedExactPlan, "context"),
        (protected_module.ProtectedExactPlan, "nonce"),
        (protected_module.ProtectedExactPlan, "payload"),
        (protected_module.ProtectedExactPlan, "binding"),
    ],
)
def test_protected_valid_constructor_uses_original_field_slots(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    record_type: type,
    field: str,
) -> None:
    """Authenticated records do not dispatch attacker-controlled setters."""
    protected = _protected(tmp_path)[-1]
    plan_fields = protected_module._plan_fields(protected)
    calls = 0

    def forbidden_setter(_self: object, _value: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("forged setter reached construction")

    with monkeypatch.context() as patch:
        patch.setattr(record_type, field, property(fset=forbidden_setter))
        if record_type is PayloadSlice:
            value = PayloadSlice(offset=0, length=1)
        elif record_type is ProtectedInstruction:
            value = ProtectedInstruction(
                output_path="output.bin",
                kind=ProtectedInstructionKind.COPY_SOURCE,
                expected_sha256="0" * 64,
                source_path="source.bin",
            )
        elif record_type is ProtectedMetadata:
            value = ProtectedMetadata(
                source=protected.source,
                target=protected.target,
                instructions=protected.instructions,
                passthrough_roots=protected.passthrough_roots,
            )
        else:
            value = protected_module.ProtectedExactPlan(*plan_fields)
    assert type(value) is record_type
    assert calls == 0, f"valid {record_type.__name__}.{field} ran forged setter"


def test_protected_payload_builder_ignores_late_buffer_setter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A class setter cannot replace the internal authenticated literal buffer."""
    buffer = bytearray(b"initial")
    builder_type = protected_module._PayloadBuilder  # pyright: ignore[reportPrivateUsage]
    calls = 0

    def forbidden_setter(_record: object, _buffer: object) -> None:
        nonlocal calls
        calls += 1
        raise AssertionError("foreign builder buffer setter executed")

    with monkeypatch.context() as patch:
        patch.setattr(builder_type, "data", property(fset=forbidden_setter))
        builder = builder_type(buffer)
    assert builder.data is buffer
    assert calls == 0


def test_protected_payload_builder_ignores_late_buffer_getter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A class getter cannot redirect protected literal writes or output."""
    builder_type = protected_module._PayloadBuilder  # pyright: ignore[reportPrivateUsage]
    stored = bytearray()
    builder = builder_type(stored)
    calls = 0

    def forged_getter(_record: object) -> bytearray:
        nonlocal calls
        calls += 1
        return bytearray()

    with monkeypatch.context() as patch:
        patch.setattr(builder_type, "data", property(forged_getter))
        location = builder.append(b"authenticated literal")
        observed = protected_module._payload_builder_bytes(  # pyright: ignore[reportPrivateUsage]
            builder
        )
    assert (location.offset, location.length) == (
        0,
        len(b"authenticated literal"),
    )
    assert observed == b"authenticated literal"
    assert calls == 0


@pytest.mark.parametrize(
    "record", ["builder", "slice", "instruction", "metadata", "plan"]
)
def test_protected_internal_authoring_pins_original_initializer(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, record: str
) -> None:
    """Authenticated authoring cannot dispatch late record initializers."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    owners: dict[str, type[object]] = {
        "builder": cast(
            "type[object]", vars(protected_module)["_PayloadBuilder"]
        ),
        "slice": PayloadSlice,
        "instruction": ProtectedInstruction,
        "metadata": ProtectedMetadata,
        "plan": type(baseline),
    }
    calls = 0

    def forged_init(*args: object, **kwargs: object) -> None:
        nonlocal calls
        del args, kwargs
        calls += 1
        raise AssertionError("late protected constructor rewrote key evidence")

    with monkeypatch.context() as patch:
        patch.setattr(owners[record], "__init__", forged_init)
        observed = protect_exact_plan(
            exact,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )
        assert observed == baseline
    assert calls == 0, f"late {record} initializer was consulted"


@pytest.mark.parametrize(
    "record", ["builder", "slice", "instruction", "metadata", "plan"]
)
def test_protected_internal_authoring_pins_original_new(record: str) -> None:
    """Isolate mutable class allocation hooks from the parent test process."""
    script = """
import hashlib
import tempfile
from pathlib import Path
from algorithms.diff import protected as module
from algorithms.diff.admission import identity_tree
from algorithms.diff.exact import build_exact_plan
from algorithms.diff.fingerprints import AnchorPolicy
from algorithms.diff.protected import (
    PayloadSlice, ProtectedInstruction, ProtectedMetadata, protect_exact_plan,
)
from algorithms.diff.source_binding import SourceBindingPolicy
with tempfile.TemporaryDirectory() as directory:
    source = Path(directory) / "source"
    oracle = Path(directory) / "oracle"
    source.mkdir()
    oracle.mkdir()
    raw = b"".join(hashlib.sha256(str(i).encode()).digest() for i in range(64))
    (source / "source.bin").write_bytes(raw)
    (oracle / "source.bin").write_bytes(raw)
    (oracle / "new.bin").write_bytes(b"only in target")
    exact = build_exact_plan(source, oracle)
    identity = identity_tree({"source.bin": raw})
    policy = SourceBindingPolicy(
        1.0, maximum_anchors=3, minimum_anchor_files=1,
        anchor_policy=AnchorPolicy(window_bytes=16, selection_modulus=1),
    )
    baseline = protect_exact_plan(exact, identity, binding_policy=policy, context=b"test")
    owners = {
        "builder": module._PayloadBuilder,
        "slice": PayloadSlice,
        "instruction": ProtectedInstruction,
        "metadata": ProtectedMetadata,
        "plan": type(baseline),
    }
    def forbidden_new(*args, **kwargs):
        raise AssertionError("late allocation rewrote authenticated key evidence")
    owners[RECORD].__new__ = staticmethod(forbidden_new)
    observed = protect_exact_plan(
        exact, identity, binding_policy=policy, context=b"test"
    )
    assert observed == baseline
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


def test_protected_authoring_ignores_late_payload_builder_append(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A post-import buffer append hook cannot change authenticated slices."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    owner = cast("type[object]", vars(protected_module)["_PayloadBuilder"])
    calls = 0

    def forged_append(_builder: object, _literal: bytes) -> PayloadSlice:
        nonlocal calls
        calls += 1
        return PayloadSlice(offset=0, length=0)

    with monkeypatch.context() as patch:
        patch.setattr(owner, "append", forged_append)
        observed = protect_exact_plan(
            exact,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )
        assert observed == baseline
    assert calls == 0, "late payload builder append redirected source payload"


@pytest.mark.parametrize("hook", ["descriptor", "getattribute"])
@pytest.mark.parametrize("field", ["files", "path", "canonical"])
def test_protected_authoring_ignores_late_reference_identity_getters(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str, field: str
) -> None:
    """Authenticated key derivation must read sealed canonical identity bytes."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    reference = _identity(source_files)
    record: object = reference if field == "files" else reference.files[0]
    owner: type[object] = IdentityTree if field == "files" else IdentityFile
    slot = cast("MemberDescriptorType", owner.__dict__[field])
    replacement: object = {
        "files": _identity({"other.c": b"foreign bytes"}).files,
        "path": "src/foreign.c",
        "canonical": b"foreign canonical source bytes",
    }[field]
    original_getattribute = cast(
        "Callable[[object, str], object]", owner.__getattribute__
    )
    calls = 0

    def forged_field(value: object) -> object:
        nonlocal calls
        if value is record:
            calls += 1
            return replacement
        return cast("object", slot.__get__(value, owner))

    def forged_attribute(value: object, name: str) -> object:
        if name == field:
            return forged_field(value)
        return original_getattribute(value, name)

    with monkeypatch.context() as patched:
        if hook == "descriptor":
            patched.setattr(owner, field, property(forged_field))
        else:
            patched.setattr(owner, "__getattribute__", forged_attribute)
        observed = protect_exact_plan(
            exact, reference, binding_policy=_policy(), context=_CONTEXT
        )
    assert observed == baseline, (
        "late identity hook rewrote the derived payload key"
    )
    assert calls == 0, (
        "late source identity getter participated in key derivation"
    )


@pytest.mark.parametrize("hook", ["descriptor", "getattribute"])
@pytest.mark.parametrize(
    "field", ["files", "path", "sha256", "size", "offset", "length"]
)
def test_protected_aad_reads_original_nested_snapshot_and_slice_fields(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str, field: str
) -> None:
    """AAD must encode stored snapshots and source spans, not late getters."""
    _, _, _, _, plan = _protected(tmp_path)
    metadata = ProtectedMetadata(
        source=plan.source,
        target=plan.target,
        instructions=plan.instructions,
        passthrough_roots=plan.passthrough_roots,
    )
    baseline = protected_plan_aad(metadata, context=_CONTEXT)
    if field == "files":
        record: object = plan.source
    elif field in ("path", "sha256", "size"):
        record = plan.source.files[0]
    else:
        record = next(
            segment
            for instruction in plan.instructions
            for segment in instruction.segments
            if type(segment) is SourceSlice
        )
    owner = type(record)
    slot = cast("MemberDescriptorType", owner.__dict__[field])
    replacement: object = {
        "files": (),
        "path": "foreign.c",
        "sha256": "f" * 64,
        "size": 999999,
        "offset": 999999,
        "length": 999999,
    }[field]
    original_getattribute = cast(
        "Callable[[object, str], object]", owner.__getattribute__
    )
    calls = 0

    def forged_field(value: object) -> object:
        nonlocal calls
        if value is record:
            calls += 1
            return replacement
        return cast("object", slot.__get__(value, owner))

    def forged_attribute(value: object, name: str) -> object:
        if name == field:
            return forged_field(value)
        return original_getattribute(value, name)

    with monkeypatch.context() as patched:
        if hook == "descriptor":
            patched.setattr(owner, field, property(forged_field))
        else:
            patched.setattr(owner, "__getattribute__", forged_attribute)
        observed = protected_plan_aad(metadata, context=_CONTEXT)
    assert observed == baseline, "late nested getter changed authenticated AAD"
    assert calls == 0, "mutable nested metadata getter was consulted"


def test_protected_metadata_rejects_late_target_digest_forgery(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Instruction admission cannot trust a late target digest getter."""
    _, _, _, _, plan = _protected(tmp_path)
    wrong_digest = "0" * 64
    mismatched = (
        replace(plan.instructions[0], expected_sha256=wrong_digest),
        *plan.instructions[1:],
    )
    target_record = plan.target.files[0]
    owner = type(target_record)
    original_slot = cast("MemberDescriptorType", owner.__dict__["sha256"])
    calls = 0

    def forged_digest(record: object) -> str:
        nonlocal calls
        if record is target_record:
            calls += 1
            return wrong_digest
        return cast("str", original_slot.__get__(record, owner))

    with monkeypatch.context() as patched:
        patched.setattr(owner, "sha256", property(forged_digest))
        with pytest.raises(
            ProtectedPlanError, match="match the target snapshot"
        ):
            _ = ProtectedMetadata(plan.source, plan.target, mismatched)
    assert calls == 0, "late target digest getter promoted invalid instructions"


def _unvalidated_protected_record[
    T: FileRecord
    | TreeSnapshot
    | ExactAuthoringPlan
    | ProtectedMetadata
    | ProtectedInstruction
    | ProtectedExactPlan
    | PayloadSlice
    | SourceSlice
](template: T, **changes: object) -> T:
    """Construct same-type native records without their admission validator."""
    forged = object.__new__(type(template))
    for field in fields(template):
        original = cast("object", getattr(template, field.name))
        object.__setattr__(
            forged, field.name, changes.get(field.name, original)
        )
    return forged


@pytest.mark.parametrize(
    "corruption",
    [
        "source-file-size",
        "mutable-snapshot",
        "instruction-digest",
        "payload-range",
    ],
)
def test_protected_metadata_rejects_unvalidated_native_children(
    tmp_path: Path, corruption: str
) -> None:
    """Authenticating metadata requires valid nested native evidence."""
    _, _, _, _, plan = _protected(tmp_path)
    source = plan.source
    instructions = plan.instructions
    if corruption == "source-file-size":
        original = source.files[0]
        forged = _unvalidated_protected_record(original, size=True)
        source = _unvalidated_protected_record(
            source, files=(forged, *source.files[1:])
        )
    elif corruption == "mutable-snapshot":
        source = _unvalidated_protected_record(source, files=list(source.files))
    elif corruption == "instruction-digest":
        # Keep target digest unchanged; only the nested source type is invalid.
        invalid = _unvalidated_protected_record(
            instructions[0], source_path=True
        )
        instructions = (invalid, *instructions[1:])
    else:
        index = next(
            i
            for i, instruction in enumerate(instructions)
            if instruction.payload_slice is not None
        )
        instruction = instructions[index]
        assert instruction.payload_slice is not None
        forged_range = _unvalidated_protected_record(
            instruction.payload_slice, offset=True
        )
        instructions = (
            *instructions[:index],
            _unvalidated_protected_record(
                instruction, payload_slice=forged_range
            ),
            *instructions[index + 1 :],
        )
    with pytest.raises(ProtectedPlanError):
        _ = ProtectedMetadata(source, plan.target, instructions)


@pytest.mark.parametrize("field", ["instructions", "passthrough_roots"])
def test_protected_aad_rejects_forged_native_metadata_fields(
    tmp_path: Path, field: str
) -> None:
    """A direct AAD caller must not frame mutable native metadata."""
    _, _, _, _, plan = _protected(tmp_path)
    metadata = ProtectedMetadata(plan.source, plan.target, plan.instructions)
    forged = _unvalidated_protected_record(
        metadata,
        **{field: list(cast("tuple[object, ...]", getattr(metadata, field)))},
    )
    with pytest.raises(ProtectedPlanError):
        _ = protected_plan_aad(forged, context=_CONTEXT)


def test_protected_aad_rejects_incomplete_native_metadata() -> None:
    """Missing native AAD slots cause an owned typed failure."""
    with pytest.raises(ProtectedPlanError, match="incomplete"):
        _ = protected_plan_aad(
            object.__new__(ProtectedMetadata), context=_CONTEXT
        )


@pytest.mark.parametrize("entrypoint", ["recover", "materialize"])
@pytest.mark.parametrize("field", ["context", "nonce", "passthrough_roots"])
def test_protected_recovery_rejects_forged_native_plan_fields(
    tmp_path: Path, entrypoint: str, field: str
) -> None:
    """An unvalidated protected envelope cannot be used for decryption."""
    source, _, source_files, _, plan = _protected(tmp_path)
    if field == "context":
        invalid: object = bytearray(plan.context)
    elif field == "nonce":
        invalid = bytearray(plan.nonce)
    else:
        invalid = []
    forged = _unvalidated_protected_record(plan, **{field: invalid})
    identity = _identity(source_files)
    if entrypoint == "recover":
        with pytest.raises(ProtectedPlanError):
            _ = recover_exact_plan(forged, identity)
    else:
        with pytest.raises(ProtectedPlanError):
            materialize_protected_exact_plan(
                source, identity, plan=forged, output_root=tmp_path / "out"
            )
    assert not (tmp_path / "out").exists()


def test_protected_recovery_rejects_incomplete_native_plan_before_io(
    tmp_path: Path,
) -> None:
    """Incomplete slotted envelope raises an owned error, not AttributeError."""
    source = tmp_path / "source"
    source.mkdir()
    with pytest.raises(ProtectedPlanError, match="incomplete"):
        materialize_protected_exact_plan(
            source,
            identity_tree({}),
            plan=object.__new__(ProtectedExactPlan),
            output_root=tmp_path / "out",
        )
    assert not (tmp_path / "out").exists()


def test_protected_authoring_revalidates_native_exact_plan(
    tmp_path: Path,
) -> None:
    """An exact plan with forged mutable instruction storage is not admissible."""
    _, _, source_files, exact, _ = _protected(tmp_path)
    forged = _unvalidated_protected_record(
        exact, instructions=list(exact.instructions)
    )
    with pytest.raises(ProtectedPlanError):
        _ = protect_exact_plan(
            forged,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )


@pytest.mark.parametrize("entrypoint", ["aad", "recover", "author"])
def test_protected_native_admission_ignores_late_class_validators(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, entrypoint: str
) -> None:
    """A late class validator cannot excuse malformed original native slots."""
    source, _, source_files, exact, protected = _protected(tmp_path)
    calls = 0

    def ignored_validation(_value: object) -> None:
        nonlocal calls
        calls += 1

    if entrypoint == "aad":
        metadata = ProtectedMetadata(
            protected.source, protected.target, protected.instructions
        )
        forged = _unvalidated_protected_record(metadata, passthrough_roots=[])
        owner = ProtectedMetadata
        action = lambda: protected_plan_aad(forged, context=_CONTEXT)
    elif entrypoint == "recover":
        forged = _unvalidated_protected_record(protected, nonce=bytearray(12))
        owner = ProtectedExactPlan
        action = lambda: recover_exact_plan(forged, _identity(source_files))
    else:
        forged = _unvalidated_protected_record(
            exact, instructions=list(exact.instructions)
        )
        owner = ExactAuthoringPlan
        action = lambda: protect_exact_plan(
            forged,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )

    with monkeypatch.context() as patched:
        patched.setattr(owner, "__post_init__", ignored_validation)
        with pytest.raises(ProtectedPlanError):
            _ = action()
    assert calls == 0
    assert not (tmp_path / "out").exists()
    assert source.is_dir()


@pytest.mark.parametrize("hook", ["descriptor", "getattribute"])
@pytest.mark.parametrize(
    "field", ["source", "target", "instructions", "passthrough_roots"]
)
def test_protected_authoring_ignores_late_exact_plan_getters(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str, field: str
) -> None:
    """Protected authoring must bind the exact plan's admitted native fields."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    replacements: dict[str, object] = {
        "source": exact.target,
        "target": exact.source,
        "instructions": (),
        "passthrough_roots": ("dynamic",),
    }
    owner = ExactAuthoringPlan
    slot = cast("MemberDescriptorType", owner.__dict__[field])
    original_getattribute = cast(
        "Callable[[object, str], object]", owner.__getattribute__
    )
    calls = 0

    def forged_field(value: object) -> object:
        nonlocal calls
        if value is exact:
            calls += 1
            return replacements[field]
        return cast("object", slot.__get__(value, owner))

    def forged_attribute(value: object, name: str) -> object:
        if name == field:
            return forged_field(value)
        return original_getattribute(value, name)

    with monkeypatch.context() as patched:
        if hook == "descriptor":
            patched.setattr(owner, field, property(forged_field))
        else:
            patched.setattr(owner, "__getattribute__", forged_attribute)
        observed = protect_exact_plan(
            exact,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )
    assert observed == baseline, (
        "late exact-plan getter changed protected output"
    )
    assert calls == 0, "late exact-plan getter participated in authoring"


@pytest.mark.parametrize("hook", ["descriptor", "getattribute"])
@pytest.mark.parametrize(
    "field",
    [
        "output_path",
        "kind",
        "expected_sha256",
        "source_path",
        "literal",
        "segments",
    ],
)
def test_protected_authoring_ignores_late_exact_instruction_getters(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str, field: str
) -> None:
    """Protected instructions must be derived from validated stored values."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    record = next(
        item
        for item in exact.instructions
        if item.kind
        is (
            ExactInstructionKind.LITERAL_ORACLE
            if field == "literal"
            else ExactInstructionKind.PATCH_SOURCE
        )
    )
    replacements: dict[str, object] = {
        "output_path": "foreign.bin",
        "kind": ExactInstructionKind.COPY_SOURCE,
        "expected_sha256": "0" * 64,
        "source_path": "keep.bin",
        "literal": b"forged unvalidated literal bytes",
        "segments": (),
    }
    owner = ExactInstruction
    slot = cast("MemberDescriptorType", owner.__dict__[field])
    original_getattribute = cast(
        "Callable[[object, str], object]", owner.__getattribute__
    )
    calls = 0

    def forged_field(value: object) -> object:
        nonlocal calls
        if value is record:
            calls += 1
            return replacements[field]
        return cast("object", slot.__get__(value, owner))

    def forged_attribute(value: object, name: str) -> object:
        if name == field:
            return forged_field(value)
        return original_getattribute(value, name)

    with monkeypatch.context() as patched:
        if hook == "descriptor":
            patched.setattr(owner, field, property(forged_field))
        else:
            patched.setattr(owner, "__getattribute__", forged_attribute)
        observed = protect_exact_plan(
            exact,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )
    assert observed == baseline, (
        "late instruction getter changed protected output"
    )
    assert calls == 0, "late instruction getter participated in authoring"


@pytest.mark.parametrize("hook", ["descriptor", "getattribute"])
def test_protected_authoring_ignores_late_oracle_literal_getter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, hook: str
) -> None:
    """A patched byte getter cannot rewrite target-only authenticated material."""
    _, _, source_files, exact, baseline = _protected(tmp_path)
    record = next(
        segment
        for instruction in exact.instructions
        for segment in instruction.segments
        if type(segment) is OracleLiteral
    )
    owner = OracleLiteral
    slot = cast("MemberDescriptorType", owner.__dict__["data"])
    original_getattribute = cast(
        "Callable[[object, str], object]", owner.__getattribute__
    )
    calls = 0

    def forged_data(value: object) -> object:
        nonlocal calls
        if value is record:
            calls += 1
            return b"forged authenticated payload segment"
        return cast("object", slot.__get__(value, owner))

    def forged_attribute(value: object, name: str) -> object:
        if name == "data":
            return forged_data(value)
        return original_getattribute(value, name)

    with monkeypatch.context() as patched:
        if hook == "descriptor":
            patched.setattr(owner, "data", property(forged_data))
        else:
            patched.setattr(owner, "__getattribute__", forged_attribute)
        observed = protect_exact_plan(
            exact,
            _identity(source_files),
            binding_policy=_policy(),
            context=_CONTEXT,
        )
    assert observed == baseline, "late literal getter changed protected payload"
    assert calls == 0, "late oracle literal getter participated in authoring"


@pytest.mark.parametrize("record", ["literal", "instruction", "plan"])
def test_protected_recovery_pins_exact_record_initializers(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, record: str
) -> None:
    """A late exact-model initializer cannot change decrypted plan evidence."""
    _, _, source_files, exact, protected = _protected(tmp_path)
    owners: dict[str, type[object]] = {
        "literal": OracleLiteral,
        "instruction": ExactInstruction,
        "plan": ExactAuthoringPlan,
    }
    calls = 0

    def forged_init(*args: object, **kwargs: object) -> None:
        nonlocal calls
        del args, kwargs
        calls += 1
        raise AssertionError("late exact constructor executed during recovery")

    with monkeypatch.context() as patched:
        patched.setattr(owners[record], "__init__", forged_init)
        recovered = recover_exact_plan(protected, _identity(source_files))
    assert recovered == exact
    assert calls == 0, "late constructor altered recovered exact evidence"


@pytest.mark.parametrize("record", ["literal", "instruction", "plan"])
def test_protected_recovery_pins_exact_record_allocation(record: str) -> None:
    """Isolate global class allocation hook changes in a child process."""
    script = """
import hashlib
import tempfile
from pathlib import Path
from algorithms.diff.admission import identity_tree
from algorithms.diff.exact import build_exact_plan
from algorithms.diff.fingerprints import AnchorPolicy
from algorithms.diff.model import ExactAuthoringPlan, ExactInstruction, OracleLiteral
from algorithms.diff.protected import protect_exact_plan, recover_exact_plan
from algorithms.diff.source_binding import SourceBindingPolicy
with tempfile.TemporaryDirectory() as directory:
    source = Path(directory) / "source"
    oracle = Path(directory) / "oracle"
    source.mkdir()
    oracle.mkdir()
    raw = b"".join(hashlib.sha256(str(i).encode()).digest() for i in range(64))
    (source / "source.bin").write_bytes(raw)
    (oracle / "source.bin").write_bytes(raw)
    (oracle / "new.bin").write_bytes(b"only in target")
    exact = build_exact_plan(source, oracle)
    identity = identity_tree({"source.bin": raw})
    policy = SourceBindingPolicy(
        1.0, maximum_anchors=3, minimum_anchor_files=1,
        anchor_policy=AnchorPolicy(window_bytes=16, selection_modulus=1),
    )
    protected = protect_exact_plan(
        exact, identity, binding_policy=policy, context=b"test"
    )
    owners = {
        "literal": OracleLiteral,
        "instruction": ExactInstruction,
        "plan": ExactAuthoringPlan,
    }
    def forbidden_new(*args, **kwargs):
        raise AssertionError("late exact allocation executed during recovery")
    owners[RECORD].__new__ = staticmethod(forbidden_new)
    recovered = recover_exact_plan(protected, identity)
    assert recovered == exact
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


@pytest.mark.parametrize(
    ("route", "detail"),
    [
        ("segment", "invalid native segment"),
        ("payload-slice", "incomplete native payload slice"),
        ("metadata-child", "invalid or incomplete native evidence"),
        ("metadata-aad", "incomplete native evidence"),
        ("exact-plan", "invalid native exact evidence"),
        ("identity", "invalid native identity evidence"),
        ("envelope", "incomplete native envelope evidence"),
    ],
)
def test_protected_native_receipts_reject_late_attribute_error_alias(
    monkeypatch: pytest.MonkeyPatch, route: str, detail: str
) -> None:
    """Protected receipts must reject missing native slots after alias swaps."""
    native_attribute_error = builtins.AttributeError
    rejected: ProtectedPlanError | None = None
    snapshot = TreeSnapshot(())
    exact = ExactAuthoringPlan(snapshot, snapshot, ())
    identity = identity_tree({})

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "AttributeError", RuntimeError)
        try:
            if route == "segment":
                _ = ProtectedInstruction(
                    "out.bin",
                    ProtectedInstructionKind.PATCH_SOURCE,
                    "0" * 64,
                    source_path="src.bin",
                    segments=(object.__new__(SourceSlice),),
                )
            elif route == "payload-slice":
                _ = ProtectedInstruction(
                    "out.bin",
                    ProtectedInstructionKind.PAYLOAD,
                    "0" * 64,
                    payload_slice=object.__new__(PayloadSlice),
                )
            elif route == "metadata-child":
                _ = ProtectedMetadata(
                    object.__new__(TreeSnapshot), snapshot, ()
                )
            elif route == "metadata-aad":
                _ = protected_plan_aad(
                    object.__new__(ProtectedMetadata), context=_CONTEXT
                )
            elif route == "exact-plan":
                _ = protected_module._validate_protect_inputs(
                    object.__new__(ExactAuthoringPlan), identity, _CONTEXT
                )
            elif route == "identity":
                _ = protected_module._validate_protect_inputs(
                    exact, object.__new__(IdentityTree), _CONTEXT
                )
            else:
                _ = recover_exact_plan(
                    object.__new__(ProtectedExactPlan), identity
                )
        except ProtectedPlanError as error:
            rejected = error
        finally:
            builtins.__dict__["AttributeError"] = native_attribute_error
    assert type(rejected) is ProtectedPlanError, (route, rejected)
    assert detail in str(rejected)


@pytest.mark.parametrize(
    ("route", "alias", "detail"),
    [
        ("segment", "TreeModelError", "invalid native segment"),
        ("metadata", "TreeModelError", "invalid or incomplete native evidence"),
        ("exact", "TreeModelError", "invalid native exact evidence"),
        (
            "identity",
            "AdmissionPolicyError",
            "invalid native identity evidence",
        ),
        ("binding", "SourceBindingError", "binding is invalid"),
    ],
)
def test_protected_native_policy_errors_ignore_late_module_alias(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    route: str,
    alias: str,
    detail: str,
) -> None:
    """An aliased imported error class cannot leak malformed native metadata."""
    snapshot = TreeSnapshot(())
    identity = identity_tree({})
    caught: ProtectedPlanError | None = None
    with monkeypatch.context() as patch:
        patch.setattr(protected_module, alias, LookupError)
        try:
            if route == "segment":
                invalid = _unvalidated_protected_record(
                    SourceSlice(0, 1), offset=-1
                )
                _ = ProtectedInstruction(
                    "out.bin",
                    ProtectedInstructionKind.PATCH_SOURCE,
                    "0" * 64,
                    source_path="src.bin",
                    segments=(invalid,),
                )
            elif route == "metadata":
                invalid = _unvalidated_protected_record(snapshot, files=[])
                _ = ProtectedMetadata(invalid, snapshot, ())
            elif route == "exact":
                invalid = _unvalidated_protected_record(
                    ExactAuthoringPlan(snapshot, snapshot, ()), instructions=[]
                )
                protected_module._validate_protect_inputs(
                    invalid, identity, _CONTEXT
                )
            elif route == "identity":
                invalid = object.__new__(IdentityTree)
                cast(
                    "MemberDescriptorType", IdentityTree.__dict__["files"]
                ).__set__(invalid, [])
                protected_module._validate_protect_inputs(
                    ExactAuthoringPlan(snapshot, snapshot, ()),
                    invalid,
                    _CONTEXT,
                )
            else:
                _, _, _, _, protected = _protected(tmp_path)
                invalid = replace(protected.binding, threshold=True)
                _ = replace(protected, binding=invalid)
        except ProtectedPlanError as error:
            caught = error
    assert caught is not None, "late error alias leaked native policy failure"
    assert detail in str(caught)


_NATIVE_PROTECT_VALIDATOR = cast(
    "Callable[[object, object, object], None]",
    vars(protected_module)["_validate_protect_inputs"],
)


@pytest.mark.parametrize(
    ("route", "operation", "message"),
    [
        (
            "slice",
            lambda: PayloadSlice(-1, 0),
            "non-negative offset and length",
        ),
        (
            "instruction path",
            lambda: ProtectedInstruction(
                "../unsafe",
                ProtectedInstructionKind.COPY_SOURCE,
                "0" * 64,
                source_path="source",
            ),
            "canonical relative path",
        ),
        (
            "instruction shape",
            lambda: ProtectedInstruction(
                "output", ProtectedInstructionKind.COPY_SOURCE, "0" * 64
            ),
            "invalid protected instruction fields",
        ),
        (
            "metadata records",
            lambda: ProtectedMetadata(
                TreeSnapshot(()),
                TreeSnapshot(()),
                cast("tuple[ProtectedInstruction, ...]", cast("object", [])),
            ),
            "exact immutable records",
        ),
        (
            "metadata aad",
            lambda: protected_plan_aad(
                object.__new__(ProtectedMetadata), context=_CONTEXT
            ),
            "incomplete native evidence",
        ),
        (
            "aad context",
            lambda: protected_plan_aad(
                ProtectedMetadata(TreeSnapshot(()), TreeSnapshot(()), ()),
                context=b"",
            ),
            "non-empty exact bytes",
        ),
        (
            "authoring plan",
            lambda: _NATIVE_PROTECT_VALIDATOR(
                object(), identity_tree({}), _CONTEXT
            ),
            "exact ExactAuthoringPlan type",
        ),
        (
            "context",
            lambda: _NATIVE_PROTECT_VALIDATOR(
                ExactAuthoringPlan(TreeSnapshot(()), TreeSnapshot(()), ()),
                identity_tree({}),
                b"",
            ),
            "non-empty exact bytes",
        ),
        (
            "recovery",
            lambda: recover_exact_plan(
                cast("ProtectedExactPlan", object()), identity_tree({})
            ),
            "exact ProtectedExactPlan type",
        ),
        (
            "unicode path",
            lambda: ProtectedInstruction(
                "broken\ud800",
                ProtectedInstructionKind.COPY_SOURCE,
                "0" * 64,
                source_path="source",
            ),
            "UTF-8-encodable",
        ),
    ],
)
def test_protected_native_rejection_ignores_late_error_alias(
    monkeypatch: pytest.MonkeyPatch,
    *,
    route: str,
    operation: Callable[[], object],
    message: str,
) -> None:
    """Protected metadata cannot dispatch a substituted exception callback."""
    calls = 0

    def foreign_error(detail: str) -> RuntimeError:
        nonlocal calls
        calls += 1
        return RuntimeError(f"foreign callback invoked: {detail}")

    with monkeypatch.context() as patched:
        patched.setattr(protected_module, "ProtectedPlanError", foreign_error)
        with pytest.raises(ProtectedPlanError, match=message):
            _ = operation()
    assert calls == 0, f"{route} reached a substituted exception callback"
