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
#   - Optional run-manifest and retained-path identity preflight for arena.
# - Must-Not:
#   - Treat checked paths as certified measurements or independent verification.
# - Allows:
#   - Inputs: admitted arena JSON and repository-local manifest/raw paths.
#   - Outputs: identity cross-check summary and offline capacity analysis.
#   - Side effects: read local files; optional bounded host oracle subprocesses.
# - Split-When:
#   - Verifier replay or content-digest admission gains an owned lifecycle.
# - Merge-When:
#   - The experiment manifest validator owns these cross-record obligations.
# - Summary:
#   - Binds reported trial metadata to existing manifest parser authority.
# - Description:
#   - Checks linked run identity without certifying the reported trial outcome.
# - Usage:
#   - `python -B -m benchmarks.arena.evidence study.json --root .`.
# - Defaults:
#   - Missing, inconsistent, external, or linked files fail closed.
#

"""Cross-check arena observations against repository experiment run records."""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
from hashlib import sha256
import io
import ntpath
import os
from pathlib import Path
import stat
import sys
from typing import Any
from typing import Never
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from typing import IO

from benchmarks.arena import analyze
from benchmarks.arena import budget_links
from benchmarks.arena import challenge_bundles
from benchmarks.arena import host_c_oracle
from benchmarks.arena import raw_samples
from benchmarks.arena import report_output
from benchmarks.arena import trial_runs
from scripts.validate import experiment_manifest

# Retain the native source-digest provider across public alias substitutions.
_NATIVE_SHA256 = sha256
_NATIVE_WINDOWS_RESERVED = ntpath.isreserved

MAX_MANIFEST_BYTES = 1 * 1024 * 1024
MAX_EVIDENCE_BYTES = analyze.MAX_INPUT_BYTES
MAX_NATIVE_DESCRIPTOR = 2**31 - 1
# Local read/descriptor admission must not follow mutable reporting aliases.
_SOURCE_MAX_EVIDENCE_BYTES = MAX_EVIDENCE_BYTES
_SOURCE_MAX_NATIVE_DESCRIPTOR = MAX_NATIVE_DESCRIPTOR
BUNDLE_FILE_LIMITS = {
    "program.c": challenge_bundles.MAX_SOURCE_BYTES,
    "oracle.bin": challenge_bundles.ORACLE_BYTES,
    "manifest.json": challenge_bundles.MAX_MANIFEST_BYTES,
}
# Per-file provenance caps stay fixed even when public aliases are rebound.
_SOURCE_MAX_MANIFEST_BYTES = MAX_MANIFEST_BYTES
_SOURCE_BUNDLE_FILE_LIMITS = BUNDLE_FILE_LIMITS.copy()
# Cross-module challenge replay policy is fixed at import, not caller-writable.
_SOURCE_MAX_BUNDLE_CASES = challenge_bundles.MAX_BUNDLE_CASES
_SOURCE_MAX_BUNDLE_NODES = challenge_bundles.MAX_BUNDLE_NODES
_SOURCE_MAX_BUNDLE_VERSION_BITS = challenge_bundles.MAX_BUNDLE_VERSION_BITS
_SOURCE_BUNDLE_FILES = challenge_bundles.BUNDLE_FILES
# Replay caps are resource policy, not mutable cross-module reporting hints.
_SOURCE_HOST_C_MAX_REPLAY_CASES = host_c_oracle.MAX_REPLAY_CASES
_SOURCE_HOST_C_MAX_REPLAY_NODES = host_c_oracle.MAX_REPLAY_NODES
RUN_RECORD_KIND = experiment_manifest.RUN_RECORD_KIND
RUN_OUTCOMES = {
    "verified": "success",
    "verifier_rejected": "candidate-invalid",
    "no_solution": "no-solution",
    "resource_exhausted": "resource-exhausted",
    "tool_failed": "tool-failure",
}


class EvidenceError(ValueError):
    """Missing or inconsistent reported research evidence link."""


# Reject with the original evidence class, including while classifying cleanup
# failures and rendering trusted nested diagnostics after consumer rebinding.
_SOURCE_EVIDENCE_ERROR = EvidenceError
# Filesystem and stream admission must not accept late-rebound public stdlib
# type or mode classifiers as native source evidence.
_SOURCE_TYPE = type
_SOURCE_INT = int
_SOURCE_STR = str
_SOURCE_PATH_TYPE = _SOURCE_TYPE(Path())
_SOURCE_ISSUBCLASS = issubclass
_SOURCE_STAT_RESULT = os.stat_result
_SOURCE_ISLNK = stat.S_ISLNK
_SOURCE_ISREG = stat.S_ISREG
_SOURCE_ISDIR = stat.S_ISDIR
_SOURCE_BUFFERED_READER = io.BufferedReader
_SOURCE_FILE_IO = io.FileIO


def _source_error(error: Exception) -> bool:
    # A foreign exception can spoof __class__, and a late rebound public
    # isinstance() can classify a foreign fault as a trusted evidence error.
    # Inspect the actual class ancestry while preserving derived native errors.
    return _SOURCE_ISSUBCLASS(_SOURCE_TYPE(error), _SOURCE_EVIDENCE_ERROR)


def _fail(message: str) -> Never:
    raise _SOURCE_EVIDENCE_ERROR(message)


def _native_error_detail(error: Exception, *trusted: type[Exception]) -> str:
    """Use only exact native exception types with one literal text argument.

    Returns:
        A native exception message, errno detail, or type name.

    """
    if type(error) in trusted:
        arguments = error.args
        if len(arguments) == 1 and type(arguments[0]) is str:
            return arguments[0]
        if (
            type(error) in (OSError, FileNotFoundError, PermissionError)
            and len(arguments) == 2
            and type(arguments[0]) is int
            and type(arguments[1]) is str
        ):
            return (
                f"{type(error).__name__}: [Errno {arguments[0]}] {arguments[1]}"
            )
    return type(error).__name__


def _segments(relative: str) -> list[str]:
    if _SOURCE_TYPE(relative) is not _SOURCE_STR or not relative:
        _fail("evidence requires a canonical relative path")
    # Path syntax is an evidence security boundary, not a mutable analyzer
    # policy. Replacements of public schema aliases cannot permit traversal.
    if relative.startswith(("/", "\\")):
        _fail("evidence requires a canonical relative path")
    if "\\" in relative or ":" in relative or "\x00" in relative:
        _fail("evidence requires a canonical relative path")
    parts = relative.split("/")
    if any(part in {"", ".", ".."} for part in parts):
        _fail("evidence requires a canonical relative path")
    # Evidence paths must remain portable across Windows and POSIX. Bind the
    # native reserved-name predicate before callers can replace it at runtime.
    if any(_NATIVE_WINDOWS_RESERVED(part) for part in parts):
        _fail("evidence requires a canonical relative path")
    if any(0xD800 <= ord(character) <= 0xDFFF for character in relative):
        _fail("evidence requires a canonical relative path")
    return parts


def _admit_descriptor(receipt: object, *, source: str) -> int:
    """Refuse forged OS descriptor receipts before filesystem operations.

    Returns:
        The admitted native file descriptor.

    """
    if (
        _SOURCE_TYPE(receipt) is not _SOURCE_INT
        or not 0 <= receipt <= _SOURCE_MAX_NATIVE_DESCRIPTOR
    ):
        _fail(f"evidence {source} descriptor is not a native OS integer")
    return receipt


def _admit_byte_limit(limit: int) -> None:
    if (
        _SOURCE_TYPE(limit) is not _SOURCE_INT
        or not 1 <= limit <= _SOURCE_MAX_EVIDENCE_BYTES
    ):
        _fail(
            "evidence byte limit must be an exact positive integer up to 16 MiB"
        )


def _admit_root(root: Path) -> None:
    if _SOURCE_TYPE(root) is not _SOURCE_PATH_TYPE:
        _fail("evidence root requires an exact native Path")


def _native_stat(details: os.stat_result) -> os.stat_result:
    """Require native metadata before consulting identity or size fields.

    Returns:
        The original native filesystem metadata.

    """
    if _SOURCE_TYPE(details) is not _SOURCE_STAT_RESULT:
        _fail("evidence returned invalid filesystem metadata")
    return details


def _path_lstat(path: Path, relative: str) -> os.stat_result:
    """Return a physical path receipt through the evidence error boundary.

    Returns:
        Admitted metadata for the named physical path.

    Raises:
        FileNotFoundError: The named path does not exist.

    """
    try:
        details = path.lstat()
    except FileNotFoundError as error:
        # Historical importers rely on the native missing-file signal, not
        # subclasses from an untrusted host dependency.
        if type(error) is FileNotFoundError:
            raise
        message = f"evidence path inspection failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    except Exception as error:
        message = f"evidence path inspection failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    return _native_stat(details)


def regular_path(
    root: Path,
    relative: str,
    *,
    limit: int | None = None,
) -> Path:
    """Admit only an existing nonempty ordinary file without symlink hops.

    Returns:
        A canonical file path entirely inside the caller-supplied root.

    Raises:
        FileNotFoundError: The root or a named file component does not exist.

    """
    if limit is not None:
        _admit_byte_limit(limit)
    _admit_root(root)
    # Reject foreign or escaping path text before consulting the filesystem.
    segments = _segments(relative)
    try:
        current = root.resolve(strict=True)
    except FileNotFoundError as error:
        if type(error) is FileNotFoundError:
            raise
        message = f"evidence path inspection failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    except Exception as error:
        message = f"evidence path inspection failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    # A native input Path is not sufficient when an injected resolver
    # returns a subclass with foreign join or filesystem behavior.
    # Reject its receipt before following any segment outside the root.
    if _SOURCE_TYPE(current) is not _SOURCE_PATH_TYPE:
        _fail("evidence resolved path requires an exact native Path")
    for segment in segments:
        current /= segment
        mode = _path_lstat(current, relative).st_mode
        if _SOURCE_ISLNK(mode):
            _fail(f"evidence symlink is not admitted: {relative}")
    details = _path_lstat(current, relative)
    if not _SOURCE_ISREG(details.st_mode) or details.st_size == 0:
        _fail(f"evidence must be a nonempty ordinary file: {relative}")
    if limit is not None and details.st_size > limit:
        _fail(f"evidence exceeds byte limit: {relative}")
    return current


def _file_identity(details: os.stat_result) -> tuple[int, int, int, int, int]:
    details = _native_stat(details)
    return (
        details.st_dev,
        details.st_ino,
        details.st_size,
        details.st_mtime_ns,
        details.st_ctime_ns,
    )


def _parent_identity(path: Path, relative: str) -> tuple[int, int]:
    """Bind the actual source directory, not just a hardlinked child inode.

    Returns:
        The physical parent device and inode.

    """
    message = f"evidence parent directory changed during read: {relative}"
    try:
        parent = _native_stat(path.parent.stat())
    except Exception as error:
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    if not _SOURCE_ISDIR(parent.st_mode):
        _fail(message)
    return parent.st_dev, parent.st_ino


def _cleanup_note(prefix: str, error: Exception) -> str:
    """Render only native string arguments from exact host error classes.

    A foreign exception may override string conversion, and even an exact
    native exception may contain an object with a hostile __str__ method.

    Returns:
        A safe cleanup diagnostic without inspecting foreign objects.

    """
    if type(error) in (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ):
        arguments = error.args
        if len(arguments) == 1 and type(arguments[0]) is str:
            return f"{prefix}: {arguments[0]}"
    return prefix


def _open_evidence(path: Path) -> IO[bytes]:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_BINARY", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        receipt = os.open(path, flags)
    except Exception as error:
        message = f"evidence file could not open safely: {path}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    # Invalid raw returns cannot enter procfs, fdopen or os.close (bools
    # would otherwise target stdin/stdout descriptors on POSIX).
    descriptor = _admit_descriptor(receipt, source="raw")
    try:
        # O_NOFOLLOW only protects the leaf. A parent directory may be
        # exchanged for a symlink after the component-by-component lstat,
        # then restored before the post-read pathname check. On Linux the
        # descriptor's actual pathname exposes that redirected open even when
        # the outside target is a hard link to the admitted inode.
        if sys.platform == "linux":
            actual_path = os.readlink(f"/proc/self/fd/{descriptor}")
            # A foreign str subclass can forge inequality against the
            # admitted path. Require the kernel's native text receipt.
            if type(actual_path) is not str or actual_path != os.fspath(path):
                _fail(f"evidence opened path changed: {path}")
        stream = os.fdopen(descriptor, "rb")
        # The original raw descriptor must own the actual native file read.
        # A foreign stream can report its inode yet fabricate returned bytes;
        # even a native buffer may wrap a substituted raw source or handle.
        if (
            _SOURCE_TYPE(stream) is not _SOURCE_BUFFERED_READER
            or _SOURCE_TYPE(stream.raw) is not _SOURCE_FILE_IO
        ):
            _fail(f"evidence stream is not a native buffered file: {path}")
        if _admit_descriptor(stream.fileno(), source="stream") != descriptor:
            _fail(
                f"evidence stream descriptor differs from opened descriptor: {path}"
            )
        return stream
    except Exception as error:
        # Stream construction/path admission failed before stream ownership.
        # An unsuccessful close must not erase the original admission failure.
        try:
            os.close(descriptor)
        except Exception as close_error:
            BaseException.add_note(
                error,
                _cleanup_note(
                    "evidence descriptor cleanup also failed", close_error
                ),
            )
        if _source_error(error):
            raise error  # ruff: ignore[verbose-raise]
        message = f"evidence stream could not open: {path}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error


def _read_complete(stream: IO[bytes], *, size: int, relative: str) -> bytes:
    # Ruff does not resolve the captured exception class alias.
    # ruff: ignore[docstring-extraneous-exception]
    """Consume the exact admitted inode length across bounded short reads.

    Returns:
        Complete admitted evidence bytes.

    Raises:
        EvidenceError: Incomplete or invalid read bytes or stream failure.

    """
    data = bytearray()
    while len(data) < size:
        requested = min(size - len(data), 1024 * 1024)
        try:
            chunk = stream.read(requested)
        except Exception as error:
            message = f"evidence read failed: {relative}"
            raise _SOURCE_EVIDENCE_ERROR(message) from error
        if type(chunk) is not bytes or len(chunk) > requested:
            _fail(f"evidence read returned invalid bytes: {relative}")
        if not chunk:
            _fail(f"evidence read ended before admitted size: {relative}")
        data.extend(chunk)
    return bytes(data)


def read_bounded_regular(root: Path, relative: str, *, limit: int) -> bytes:
    """Read bounded ordinary evidence with before/after file identity checks.

    Returns:
        Source bytes from one matching opened descriptor and retained path.

    """
    _admit_byte_limit(limit)
    path = regular_path(root, relative, limit=limit)
    original = _path_lstat(path, relative)
    original_parent = _parent_identity(path, relative)
    primary: Exception | None = None
    try:
        with _open_evidence(path) as stream:
            try:
                opened_fd = _admit_descriptor(stream.fileno(), source="stream")
                opened = _native_stat(os.fstat(opened_fd))
                if not _SOURCE_ISREG(opened.st_mode) or (
                    _file_identity(original) != _file_identity(opened)
                ):
                    _fail(
                        "evidence opened file changed "
                        f"after path admission: {relative}"
                    )
                data = _read_complete(
                    stream, size=opened.st_size, relative=relative
                )
                completed_fd = _admit_descriptor(
                    stream.fileno(), source="stream"
                )
                if completed_fd != opened_fd:
                    _fail(
                        f"evidence stream descriptor changed during read: {relative}"
                    )
                completed = _native_stat(os.fstat(completed_fd))
                if _file_identity(completed) != _file_identity(opened):
                    _fail(f"evidence file changed during read: {relative}")
                # The context manager catches close exceptions but does not
                # expose non-None completion receipts. Verify the stream's
                # close after its final descriptor identity check.
                try:
                    close_receipt: object = stream.close()
                except Exception as error:
                    message = f"evidence stream close failed: {relative}"
                    raise _SOURCE_EVIDENCE_ERROR(message) from error
                if close_receipt is not None:
                    _fail(
                        "evidence stream close completion was not native None: "
                        f"{relative}"
                    )
            except Exception as error:
                primary = error
                raise
    except Exception as error:
        if primary is not None and error is not primary:
            # The stream's close error must not replace a rejected read.
            BaseException.add_note(
                primary,
                _cleanup_note("evidence stream cleanup also failed", error),
            )
            error = primary
        if _source_error(error):
            # It may be the earlier body exception, not the active close error.
            raise error  # ruff: ignore[verbose-raise]
        message = f"evidence stream access failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    # A substituted context manager can suppress the body's raised error by
    # returning True from __exit__. Never publish previously read bytes (or
    # access uninitialized read state) after such a suppressed rejection.
    if primary is not None:
        if _source_error(primary):
            raise primary
        message = f"evidence stream access failed: {relative}"
        raise _SOURCE_EVIDENCE_ERROR(message) from primary
    final_path = regular_path(root, relative, limit=limit)
    # A rebound root alias can resolve to a distinct hard link of the same
    # inode. File metadata alone cannot certify the original source path.
    if final_path != path:
        _fail(f"evidence canonical path changed during read: {relative}")
    if _parent_identity(final_path, relative) != original_parent:
        _fail(f"evidence parent directory changed during read: {relative}")
    if _file_identity(_path_lstat(final_path, relative)) != _file_identity(
        opened
    ):
        _fail(f"evidence path changed during read: {relative}")
    if len(data) > limit:
        _fail(f"evidence exceeds byte limit: {relative}")
    return data


def _read_admitted(root: Path, relative: str, *, limit: int) -> bytes:
    """Reject substituted reader receipts before parsing or hashing bytes.

    Returns:
        The original native reader bytes.

    """
    data = read_bounded_regular(root, relative, limit=limit)
    if type(data) is not bytes or not data or len(data) > limit:
        _fail(f"evidence invalid reader bytes: {relative}")
    return data


def _checked_sha256(raw: bytes) -> str:
    """Bind a hash receipt to exact bytes through a separate stdlib entrypoint.

    Returns:
        The corroborated lowercase digest string.

    """
    if type(raw) is not bytes:
        _fail("evidence SHA-256 requires exact native bytes")
    try:
        reported = sha256(raw).hexdigest()
        independent = hashlib.new("sha256", raw).hexdigest()
        source_bound = _NATIVE_SHA256(raw).hexdigest()
    except Exception as error:
        message = "evidence SHA-256 dependency failed"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    if (
        type(reported) is not str
        or type(independent) is not str
        or type(source_bound) is not str
        or len(source_bound) != analyze.SHA256_HEX_LENGTH
        or len(reported) != analyze.SHA256_HEX_LENGTH
        or len(independent) != analyze.SHA256_HEX_LENGTH
        or not set(reported) <= analyze.SHA256_ALPHABET
        or not set(independent) <= analyze.SHA256_ALPHABET
        or reported != source_bound
        or independent != source_bound
    ):
        _fail("evidence SHA-256 receipt differs from source bytes")
    return reported


def _manifest(
    root: Path,
    relative: str,
    *,
    require_trial: bool,
    require_budgets: bool,
) -> _ManifestLink:
    data = _read_admitted(root, relative, limit=_SOURCE_MAX_MANIFEST_BYTES)
    text = data.decode("utf-8")
    return _ManifestLink(
        source_sha256=_checked_sha256(data),
        manifest=experiment_manifest.parse_manifest(text),
        trial=(trial_runs.parse_trial_run(text) if require_trial else None),
        budgets=(
            budget_links.parse_run_budgets(text) if require_budgets else None
        ),
    )


def _compare_identity(
    row: dict[str, Any],
    study: dict[str, Any],
    manifest: experiment_manifest.ExperimentManifest,
) -> None:
    case = row["case"]
    run = manifest.run
    if manifest.record_kind != RUN_RECORD_KIND or run is None:
        _fail("arena evidence requires an experiment run, not a plan")
    if manifest.identifier != row["algorithm"]:
        _fail("experiment ID does not match arena algorithm")
    _compare_case(case, manifest)
    if manifest.target_profile != study["target_profile"]:
        _fail("experiment target profile does not match arena study")
    if manifest.oracle != row["verifier"]:
        _fail("experiment oracle identity does not match reported verifier")
    _compare_run(row, study, run)


def _compare_case(
    case: dict[str, Any],
    manifest: experiment_manifest.ExperimentManifest,
) -> None:
    if manifest.challenge_family != case["family"]:
        _fail("experiment challenge family does not match arena case")
    if (
        manifest.difficulty != case["difficulty"]
        or manifest.seed != case["seed"]
    ):
        _fail("experiment challenge seed/difficulty does not match arena case")


def _compare_run(
    row: dict[str, Any],
    study: dict[str, Any],
    run: experiment_manifest.RunIdentity,
) -> None:
    if run.workload_sha256 != row["case"]["workload_sha256"]:
        _fail("experiment workload digest does not match arena case")
    if run.raw_output != row["raw_sample"]:
        _fail("experiment raw output does not match arena reference")
    if run.host != study["host"] or run.toolchain != study["toolchain"]:
        _fail("experiment host/toolchain does not match arena study")
    if run.outcome != RUN_OUTCOMES[row["outcome"]]:
        _fail("experiment run outcome does not match arena trial")


@dataclass(frozen=True, slots=True)
class _ManifestLink:
    source_sha256: str
    manifest: experiment_manifest.ExperimentManifest
    trial: trial_runs.TrialRun | None
    budgets: budget_links.RunBudgets | None


@dataclass(frozen=True, slots=True)
class EvidencePolicy:
    """Optional source-reported evidence checks, defaulting to identity only."""

    require_raw_rows: bool = False
    require_trial_run_identity: bool = False
    require_budget_agreement: bool = False
    challenge_root: str | None = None
    require_matched_accelerator: bool = False
    require_host_c_challenge_oracle: bool = False


DEFAULT_EVIDENCE_POLICY = EvidencePolicy()


def _admit_policy(policy: EvidencePolicy) -> None:
    if type(policy) is not EvidencePolicy:
        _fail("evidence requires an exact EvidencePolicy")
    if any(
        type(value) is not bool
        for value in (
            policy.require_raw_rows,
            policy.require_trial_run_identity,
            policy.require_budget_agreement,
            policy.require_matched_accelerator,
            policy.require_host_c_challenge_oracle,
        )
    ):
        _fail("evidence policy flags require exact booleans")
    if policy.challenge_root is not None:
        if type(policy.challenge_root) is not str:
            _fail("evidence challenge root must be a canonical relative path")
        try:
            _ = _segments(policy.challenge_root)
        except _SOURCE_EVIDENCE_ERROR as error:
            message = (
                "evidence challenge root must be a canonical relative path"
            )
            raise _SOURCE_EVIDENCE_ERROR(message) from error


@dataclass(slots=True)
class _EvidenceContext:
    root: Path
    study: dict[str, Any]
    manifests: dict[str, _ManifestLink]
    samples: set[str]
    claimed_trial_manifests: set[str]
    policy: EvidencePolicy


def _admit_observation(row: dict[str, Any], context: _EvidenceContext) -> None:
    manifest_path = row["experiment_manifest"]
    if manifest_path not in context.manifests:
        context.manifests[manifest_path] = _manifest(
            context.root,
            manifest_path,
            require_trial=context.policy.require_trial_run_identity,
            require_budgets=context.policy.require_budget_agreement,
        )
    link = context.manifests[manifest_path]
    _compare_identity(row, context.study, link.manifest)
    if context.policy.require_trial_run_identity:
        _compare_trial(row, manifest_path, link, context=context)
    if context.policy.require_budget_agreement:
        _compare_budgets(link, context.study)
    sample = row["raw_sample"]
    _ = regular_path(context.root, sample)
    context.samples.add(sample)


def _compare_trial(
    row: dict[str, Any],
    path: str,
    link: _ManifestLink,
    *,
    context: _EvidenceContext,
) -> None:
    if path in context.claimed_trial_manifests:
        _fail(f"arena_trial manifest cited for multiple trials: {path}")
    if link.trial is None or link.trial.trial != row["trial"]:
        _fail(f"arena_trial repetition differs from reported trial: {path}")
    context.claimed_trial_manifests.add(path)


def _compare_budgets(
    link: _ManifestLink,
    study: dict[str, Any],
) -> None:
    if link.budgets is None:
        _fail("experiment run budget agreement was not loaded")
    if (
        link.budgets.time_ns != study["budget"]["time_ns"]
        or link.budgets.memory_bytes != study["budget"]["memory_bytes"]
    ):
        _fail("experiment run declared budget differs from arena study")


def _trial_digests(
    context: _EvidenceContext,
    contents: dict[str, str],
    document: dict[str, Any],
) -> None:
    for row in document["observations"]:
        trial = context.manifests[row["experiment_manifest"]].trial
        if trial is None or trial.raw_sha256 != contents[row["raw_sample"]]:
            _fail("arena_trial retained raw SHA-256 differs from run manifest")


def _raw_contents(
    document: dict[str, Any],
    root: Path,
) -> dict[str, str]:
    groups: dict[str, list[dict[str, Any]]] = {}
    for row in document["observations"]:
        groups.setdefault(row["raw_sample"], []).append(row)
    contents = {}
    for relative, rows in sorted(groups.items()):
        raw = _read_admitted(
            root,
            relative,
            limit=raw_samples.MAX_RAW_BYTES,
        )
        contents[relative] = raw_samples.check_rows(raw, rows, relative)
    return contents


def _checked_contents(
    document: dict[str, Any],
    context: _EvidenceContext,
) -> dict[str, str] | None:
    if not (
        context.policy.require_raw_rows
        or context.policy.require_trial_run_identity
    ):
        return None
    contents = _raw_contents(document, context.root)
    if context.policy.require_trial_run_identity:
        _trial_digests(context, contents, document)
    return contents


def _recheck_retained_links(
    context: _EvidenceContext,
    contents: dict[str, str] | None,
) -> None:
    # The parsed run manifest remains authoritative only while its retained
    # bytes agree with admission, including after optional host-C execution.
    for relative, link in sorted(context.manifests.items()):
        now = _read_admitted(
            context.root, relative, limit=_SOURCE_MAX_MANIFEST_BYTES
        )
        if _checked_sha256(now) != link.source_sha256:
            _fail(f"run manifest changed after admission: {relative}")

    if contents is None:
        # Default mode claims presence, not raw content, so preserve that
        # weaker contract while rejecting late disappearance or symlinks.
        for relative in sorted(context.samples):
            _ = regular_path(context.root, relative)
        return

    # Strict mode reports and optionally links these exact source-byte hashes.
    for relative, expected in sorted(contents.items()):
        now = _read_admitted(
            context.root, relative, limit=raw_samples.MAX_RAW_BYTES
        )
        if _checked_sha256(now) != expected:
            _fail(f"raw CSV changed after row admission: {relative}")


def _bundle_source(
    root: Path,
    relative: str,
    *,
    limit: int,
) -> bytes:
    return _read_admitted(root, relative, limit=limit)


def _bundle_directory(case: dict[str, Any], relative_root: str) -> str:
    if case["version"].bit_length() > _SOURCE_MAX_BUNDLE_VERSION_BITS:
        _fail("challenge bundle version exceeds bounded identity limit")
    if case["difficulty"] > _SOURCE_MAX_BUNDLE_NODES:
        _fail("challenge replay exceeds 4096-node preflight limit")
    return (
        f"{relative_root}/{case["family"]}/v{case["version"]}/"
        f"seed-{case["seed"]}/nodes-{case["difficulty"]}"
    )


@dataclass(frozen=True, slots=True)
class _BundleInspection:
    sources: dict[str, str]
    retained_sha256: dict[str, str]


def _bundle_inspection(
    document: dict[str, Any],
    root: Path,
    relative_root: str,
) -> _BundleInspection:
    _ = _segments(relative_root)
    results: dict[str, str] = {}
    retained_sha256: dict[str, str] = {}
    cases: set[tuple[str, int, int, int]] = set()
    for row in document["observations"]:
        case = row["case"]
        key = (
            case["family"],
            case["version"],
            case["seed"],
            case["difficulty"],
        )
        directory = _bundle_directory(case, relative_root)
        if key in cases:
            if results[directory] != case["workload_sha256"]:
                _fail("repeated challenge case has different workload digest")
            continue
        cases.add(key)
        if len(cases) > _SOURCE_MAX_BUNDLE_CASES:
            _fail("too many distinct challenge bundles for replay")
        files = {
            name: _bundle_source(
                root,
                f"{directory}/{name}",
                limit=_SOURCE_BUNDLE_FILE_LIMITS[name],
            )
            for name in _SOURCE_BUNDLE_FILES
        }
        regenerated = challenge_bundles.verify_bundle(
            case,
            document["study"]["target_profile"],
            files,
        )
        # A replay dependency is not allowed to substitute a different source
        # digest or invoke a foreign string subclass's equality hooks.
        if (
            type(regenerated) is not str
            or regenerated != case["workload_sha256"]
        ):
            _fail(
                "challenge replay source hash receipt differs from "
                "admitted workload"
            )
        results[directory] = regenerated
        for name, contents in files.items():
            retained_sha256[f"{directory}/{name}"] = _checked_sha256(contents)
    return _BundleInspection(results, retained_sha256)


def _recheck_bundle_files(root: Path, inspection: _BundleInspection) -> None:
    # Reopen all three original names after subsequent oracle/report work.
    # Metadata consistency during an individual read cannot rule out a later
    # same-length replacement or a rewrite between distinct pipeline stages.
    for relative, expected in inspection.retained_sha256.items():
        name = relative.rsplit("/", 1)[1]
        current = _bundle_source(
            root, relative, limit=_SOURCE_BUNDLE_FILE_LIMITS[name]
        )
        if _checked_sha256(current) != expected:
            _fail(f"challenge bundle changed after replay: {relative}")


def _replay_host_c_challenges(
    document: dict[str, Any],
    bundle_hashes: dict[str, str],
    relative_root: str,
) -> dict[str, str]:
    cases = {
        _bundle_directory(row["case"], relative_root): row["case"]
        for row in document["observations"]
    }
    if len(cases) > _SOURCE_HOST_C_MAX_REPLAY_CASES:
        _fail("host-C challenge replay exceeds 16 distinct cases")
    if any(
        case["difficulty"] > _SOURCE_HOST_C_MAX_REPLAY_NODES
        for case in cases.values()
    ):
        _fail("host-C challenge replay exceeds 512 nodes")
    checked: dict[str, str] = {}
    for key, case in sorted(cases.items()):
        source_hash = bundle_hashes[key]
        replayed = host_c_oracle.replay_one(
            case,
            document["study"]["target_profile"],
            source_hash,
        )
        # Only the same native source identity admitted by deterministic
        # bundle replay may be reported as independently run through host C.
        if type(replayed) is not str or replayed != source_hash:
            _fail(
                "host-C replay source hash receipt differs from admitted bundle"
            )
        checked[key] = replayed
    return checked


def _matched_accelerators(
    context: _EvidenceContext,
) -> dict[str, str] | None:
    if not context.policy.require_matched_accelerator:
        return None
    declared = {}
    for path, link in sorted(context.manifests.items()):
        run = link.manifest.run
        if run is None:
            _fail("accelerator comparison requires a recorded experiment run")
        declared[path] = run.accelerator
    if len(set(declared.values())) != 1:
        _fail("comparison runs declare different accelerator identities")
    return declared


def _report_accelerators(
    report: dict[str, Any],
    accelerators: dict[str, str] | None,
) -> None:
    if accelerators is not None:
        report["declared_run_accelerators"] = accelerators
        report["scope"] += (
            " Reported accelerator identities agree across run manifests; "
            "no physical device attestation."
        )


@dataclass(frozen=True, slots=True)
class _BundleReports:
    source_hashes: dict[str, str] | None
    host_c_hashes: dict[str, str] | None


def _report_bundle_sources(
    report: dict[str, Any],
    bundle: _BundleReports,
) -> None:
    if bundle.source_hashes is not None:
        report["regenerated_challenge_bundles"] = len(bundle.source_hashes)
        report["challenge_source_sha256"] = bundle.source_hashes
        if bundle.host_c_hashes is None:
            report["scope"] += (
                " Deterministic challenge bundle replay succeeded; "
                "no compiler execution or verifier replay."
            )
        else:
            report["scope"] += (
                " Deterministic challenge bundle replay succeeded before "
                "optional host-C source execution."
            )
    if bundle.host_c_hashes is not None:
        report["host_c_challenge_oracles_replayed"] = len(bundle.host_c_hashes)
        report["host_c_replay_modes"] = ["O0", "O2"]
        report["host_c_replay_source_sha256"] = bundle.host_c_hashes
        report["scope"] += (
            " Pinned host C compiler executed canonical generator C at O0/O2 "
            "and matched the generated oracle; no candidate compiler output "
            "was executed or independently certified."
        )


def _report_links(
    context: _EvidenceContext,
    document: dict[str, Any],
    contents: dict[str, str] | None,
    *,
    bundle: _BundleReports,
) -> dict[str, Any]:
    accelerators = _matched_accelerators(context)
    report = {
        "manifest_links_checked": len(context.manifests),
        "raw_sample_paths_checked": len(context.samples),
        "reported_trials_checked": len(document["observations"]),
        "scope": (
            "Linked run identity and nonempty raw-file presence only; "
            "no content digest verification or semantic oracle replay."
        ),
    }
    if contents is not None:
        report["raw_file_sha256"] = contents
        report["raw_rows_matched"] = len(document["observations"])
        report["scope"] = (
            "Reported raw CSV identity and metrics match; no provenance "
            "authentication or independent semantic oracle replay."
        )
    if context.policy.require_trial_run_identity:
        report["trial_run_links_checked"] = len(context.claimed_trial_manifests)
        report["scope"] = (
            "Versioned per-trial run identity, matching retained CSV rows, "
            "and source-reported raw-byte hashes; no verifier replay or "
            "independent measurement authentication."
        )
    if context.policy.require_budget_agreement:
        report["run_budget_links_checked"] = len(context.manifests)
        report["scope"] += (
            " Exact declared run time/memory budgets agree with study; "
            "no physical budget enforcement."
        )
    _report_accelerators(report, accelerators)
    _report_bundle_sources(report, bundle)
    return report


@dataclass(frozen=True, slots=True)
class EvidenceSnapshot:
    """Snapshot of exact linked input bytes for a final read-only recheck."""

    context: _EvidenceContext
    contents: dict[str, str] | None
    bundle: _BundleInspection | None


def _admit_snapshot(snapshot: EvidenceSnapshot) -> None:
    """Refuse foreign record hooks before any retained-evidence recheck."""
    if type(snapshot) is not EvidenceSnapshot:
        _fail("evidence snapshot requires an exact native record")
    context = snapshot.context
    if (
        type(context) is not _EvidenceContext
        or type(context.root) is not type(Path())
        or type(context.manifests) is not dict
        or type(context.samples) is not set
        or type(context.claimed_trial_manifests) is not set
        or type(context.study) is not dict
        or type(context.policy) is not EvidencePolicy
    ):
        _fail("evidence snapshot requires a native evidence context")
    if any(
        type(name) is not str
        or type(link) is not _ManifestLink
        or type(link.source_sha256) is not str
        for name, link in context.manifests.items()
    ) or any(
        type(name) is not str
        for names in (context.samples, context.claimed_trial_manifests)
        for name in names
    ):
        _fail("evidence snapshot requires native retained link identities")
    contents = snapshot.contents
    if contents is not None and (
        type(contents) is not dict
        or any(
            type(name) is not str or type(digest) is not str
            for name, digest in contents.items()
        )
    ):
        _fail("evidence snapshot requires native raw-content fingerprints")
    bundle = snapshot.bundle
    if bundle is not None and (
        type(bundle) is not _BundleInspection
        or type(bundle.sources) is not dict
        or type(bundle.retained_sha256) is not dict
        or any(
            type(name) is not str or type(digest) is not str
            for records in (bundle.sources, bundle.retained_sha256)
            for name, digest in records.items()
        )
        or any(
            name.rsplit("/", 1)[-1] not in _SOURCE_BUNDLE_FILE_LIMITS
            for name in bundle.retained_sha256
        )
    ):
        _fail("evidence snapshot requires native bundle fingerprints")


def recheck_evidence_snapshot(snapshot: EvidenceSnapshot) -> None:
    """Reject observed retained-input drift without foreign record hooks."""
    _admit_snapshot(snapshot)
    if snapshot.bundle is not None:
        _recheck_bundle_files(snapshot.context.root, snapshot.bundle)
    _recheck_retained_links(snapshot.context, snapshot.contents)


def validate_links(
    document: dict[str, Any],
    root: Path,
    *,
    policy: EvidencePolicy = DEFAULT_EVIDENCE_POLICY,
    _snapshot_out: list[EvidenceSnapshot] | None = None,
) -> dict[str, Any]:
    # Ruff does not resolve the captured exception class alias.
    # ruff: ignore[docstring-extraneous-exception]
    """Cross-check reported trials with bounded canonical run files.

    Returns:
        Counts of checked links without claiming semantic certification.

    Raises:
        EvidenceError: A linked identity or retained file is inadmissible.

    """
    if _snapshot_out is not None and type(_snapshot_out) is not list:
        _fail("evidence snapshot output requires an exact native list")
    _admit_root(root)
    _admit_policy(policy)
    if policy.require_host_c_challenge_oracle and policy.challenge_root is None:
        _fail("host-C oracle replay requires --challenge-root")
    try:
        document = analyze.admit_document(document)
    except Exception as error:
        # Preserve typed preflight admission for unexpected dependency faults.
        detail = _native_error_detail(error, analyze.ArenaError)
        message = f"linked arena evidence invalid: {detail}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    context = _EvidenceContext(
        root,
        document["study"],
        {},
        set(),
        set(),
        policy,
    )
    try:
        for row in document["observations"]:
            _admit_observation(row, context)
        contents = _checked_contents(document, context)
        bundle_inspection = (
            _bundle_inspection(document, root, policy.challenge_root)
            if policy.challenge_root is not None
            else None
        )
        bundle_sources = (
            bundle_inspection.sources if bundle_inspection is not None else None
        )
        host_c_sources = (
            _replay_host_c_challenges(
                document, bundle_sources, policy.challenge_root
            )
            if policy.require_host_c_challenge_oracle
            and bundle_sources is not None
            and policy.challenge_root is not None
            else None
        )
        report = _report_links(
            context,
            document,
            contents,
            bundle=_BundleReports(bundle_sources, host_c_sources),
        )
        snapshot = EvidenceSnapshot(context, contents, bundle_inspection)
        recheck_evidence_snapshot(snapshot)
    except Exception as error:
        # Foreign parser/checker faults must not escape the evidence boundary.
        detail = _native_error_detail(
            error,
            _SOURCE_EVIDENCE_ERROR,
            OSError,
            FileNotFoundError,
            PermissionError,
            UnicodeError,
            UnicodeDecodeError,
            UnicodeEncodeError,
            RuntimeError,
            experiment_manifest.ExperimentManifestError,
            raw_samples.RawSampleError,
            trial_runs.TrialRunError,
            budget_links.BudgetLinkError,
            challenge_bundles.ChallengeBundleError,
            host_c_oracle.HostOracleError,
        )
        message = f"linked arena evidence invalid: {detail}"
        raise _SOURCE_EVIDENCE_ERROR(message) from error
    if _snapshot_out is not None:
        _snapshot_out.append(snapshot)
    return report


def _publish_cli_report(
    report: dict[str, Any],
    parser: argparse.ArgumentParser,
) -> None:
    try:
        report_output.publish(report, sys.stdout)
    except Exception as error:
        # Unexpected publisher faults cannot override the operator exit status.
        detail = _native_error_detail(error, report_output.ReportOutputError)
        parser.exit(2, f"arena evidence: {detail}\n")


def main() -> int:
    """Analyze a study only after its local evidence identity preflight.

    Returns:
        Zero after cross-checking all links; two on invalid input.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("--root", type=Path, default=Path(__file__).parents[2])
    parser.add_argument("--require-raw-rows", action="store_true")
    parser.add_argument("--require-trial-run-identity", action="store_true")
    parser.add_argument("--require-budget-agreement", action="store_true")
    parser.add_argument("--challenge-root")
    parser.add_argument("--require-matched-accelerator", action="store_true")
    parser.add_argument(
        "--require-host-c-challenge-oracle", action="store_true"
    )
    parser.add_argument("--median-intervals-95", action="store_true")
    parser.add_argument("--paired-exact-tests", action="store_true")
    parser.add_argument("--adjust-paired-tests", action="store_true")
    parser.add_argument("--success-intervals-95", action="store_true")
    args = parser.parse_args()
    try:
        source = analyze.read_input(args.study)
        document = analyze.parse_document(source)
        snapshots: list[EvidenceSnapshot] = []
        checked = validate_links(
            document,
            args.root,
            policy=EvidencePolicy(
                require_raw_rows=args.require_raw_rows,
                require_trial_run_identity=args.require_trial_run_identity,
                require_budget_agreement=args.require_budget_agreement,
                challenge_root=args.challenge_root,
                require_matched_accelerator=args.require_matched_accelerator,
                require_host_c_challenge_oracle=(
                    args.require_host_c_challenge_oracle
                ),
            ),
            _snapshot_out=snapshots,
        )
        report = analyze.analyze(
            document,
            median_intervals_95=args.median_intervals_95,
            paired_exact_tests_enabled=args.paired_exact_tests,
            adjust_paired_tests=args.adjust_paired_tests,
        )
        if args.success_intervals_95:
            analyze.annotate_success_intervals(report)
        analyze.require_unchanged_study_input(args.study, source)
        if len(snapshots) != 1:
            _fail("evidence preflight did not retain an input snapshot")
        recheck_evidence_snapshot(snapshots[0])
    except Exception as error:
        # Operator failures are typed and never render foreign exception hooks.
        detail = _native_error_detail(
            error,
            analyze.ArenaError,
            _SOURCE_EVIDENCE_ERROR,
            OSError,
            FileNotFoundError,
            PermissionError,
            IsADirectoryError,
            NotADirectoryError,
            UnicodeError,
            UnicodeDecodeError,
            UnicodeEncodeError,
        )
        parser.exit(2, f"arena evidence: {detail}\n")
    report["evidence_preflight"] = checked
    _publish_cli_report(report, parser)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
