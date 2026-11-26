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
#   - Validate research algorithm lifecycle evidence and decisions.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Validate research algorithm lifecycle evidence and decisions."""

from __future__ import annotations

from contextlib import suppress
from dataclasses import dataclass
from datetime import date
import io
import ntpath
import os
from pathlib import Path
from pathlib import PureWindowsPath
from stat import S_ISDIR
from stat import S_ISREG
import sys
import tomllib
from typing import Never
from typing import TYPE_CHECKING
from typing import cast

from scripts.repository_root import repository_root
from scripts.research_layout import research_algorithm_directories

if TYPE_CHECKING:
    from typing import BinaryIO
    from typing import TextIO

# The standard-library decoder selected at import is part of source admission.
_NATIVE_TOML_LOADS = tomllib.loads
ROOT = repository_root(Path(__file__))
SCHEMA_VERSION = 1
PARENT_SEGMENT = ".."
NUL = "\x00"
BACKSLASH = "\\"
LIFECYCLE_FILENAME = "lifecycle.toml"
MAX_LIFECYCLE_BYTES = 1024 * 1024
EXPERIMENTAL = "experimental"
PROMOTION_CANDIDATE = "promotion-candidate"
PROMOTED = "promoted"
REJECTED = "rejected"
RETIRED = "retired"
STATES = frozenset({
    EXPERIMENTAL,
    PROMOTION_CANDIDATE,
    PROMOTED,
    REJECTED,
    RETIRED,
})
PROMOTION_STATES = frozenset({PROMOTION_CANDIDATE, PROMOTED, RETIRED})
DECISION_STATES = frozenset({PROMOTED, REJECTED, RETIRED})
PROMOTION_FIELDS = (
    "correctness",
    "reproducibility",
    "maintainability",
    "portability",
    "measured_benefit",
)


class AlgorithmLifecycleError(ValueError):
    """Research algorithm lifecycle metadata violates promotion policy."""


@dataclass(frozen=True, slots=True)
class PromotionEvidence:
    """Durable evidence required before an algorithm can be promoted."""

    correctness: str
    maintainability: str
    measured_benefit: str
    portability: str
    reproducibility: str


@dataclass(frozen=True, slots=True)
class LifecycleDecision:
    """Durable decision metadata for promoted, rejected, or retired states."""

    decided_on: date
    evidence: str
    negative_results: str | None
    reason: str
    superseded_by: str | None


@dataclass(frozen=True, slots=True)
class AlgorithmLifecycle:
    """Validated static lifecycle state for one stable research algorithm ID."""

    experiment_manifest: str
    identifier: str
    promotion: PromotionEvidence | None
    decision: LifecycleDecision | None
    research_record: str
    state: str


def _fail(message: str) -> Never:
    raise AlgorithmLifecycleError(message)


NATIVE_HOST_ERRORS = (
    AlgorithmLifecycleError,
    OSError,
    ValueError,
    TypeError,
    RuntimeError,
)


def _host_error_detail(error: Exception) -> str:
    """Render only exact native host exception diagnostics.

    Returns:
        Built-in diagnostic text or a foreign exception's type name.

    """
    if type(error) in NATIVE_HOST_ERRORS:
        return str(error)
    return type(error).__name__


def _mapping(value: object, context: str) -> dict[str, object]:
    if type(value) is not dict:
        _fail(f"{context} must be an exact native table")
    raw = cast("dict[object, object]", value)
    result: dict[str, object] = {}
    for key, item in raw.items():
        if type(key) is not str:
            _fail(f"{context} contains a non-native string key")
        result[key] = item
    return result


def _table(document: dict[str, object], name: str) -> dict[str, object]:
    if name not in document:
        _fail(f"lifecycle.{name} table is required")
    return _mapping(document[name], f"lifecycle.{name}")


def _optional_table(
    document: dict[str, object],
    name: str,
) -> dict[str, object] | None:
    if name not in document:
        return None
    return _mapping(document[name], f"lifecycle.{name}")


def _string(table: dict[str, object], name: str, context: str) -> str:
    value = table.get(name)
    if type(value) is not str or not value:
        _fail(f"{context}.{name} must be a non-empty string")
    return value


def _optional_string(
    table: dict[str, object],
    name: str,
    context: str,
) -> str | None:
    value = table.get(name)
    if value is None:
        return None
    if type(value) is not str or not value:
        _fail(f"{context}.{name} must be a non-empty string when present")
    return value


def _relative_path(value: str, context: str) -> str:
    if NUL in value:
        _fail(f"{context} must not contain NUL")
    path = Path(value)
    if not path.parts:
        _fail(f"{context} must name a path below repository root")
    _require_relative_path(path, value, context)
    if BACKSLASH in value:
        _fail(f"{context} must use forward slashes")
    if ntpath.isreserved(value):
        _fail(f"{context} contains a Windows-reserved path component")
    return path.as_posix()


def _require_relative_path(path: Path, value: str, context: str) -> None:
    windows_path = PureWindowsPath(value)
    native_relative = (
        not path.is_absolute() and PARENT_SEGMENT not in path.parts
    )
    windows_relative = (
        not windows_path.drive
        and not windows_path.root
        and PARENT_SEGMENT not in windows_path.parts
    )
    if not native_relative or not windows_relative:
        _fail(f"{context} must be repository-relative: {value}")


def _evidence_path(table: dict[str, object], name: str, context: str) -> str:
    return _relative_path(_string(table, name, context), f"{context}.{name}")


def _parse_date(table: dict[str, object], name: str, context: str) -> date:
    value = table.get(name)
    if type(value) is date:
        return value
    _fail(f"{context}.{name} must be a TOML local date")


def _admit_source_text(text: str, *, byte_limit: int) -> None:
    """Require bounded exact UTF-8 text before the host TOML parser.

    Raises:
        AlgorithmLifecycleError: Source admission failed.

    """
    if type(text) is not str:
        _fail("TOML source requires exact str text")
    if len(text) > byte_limit:
        _fail("TOML source exceeds byte limit")
    try:
        encoded_size = len(text.encode("utf-8"))
    except UnicodeEncodeError as error:
        message = "TOML source requires strict UTF-8 text"
        raise AlgorithmLifecycleError(message) from error
    if encoded_size > byte_limit:
        _fail("TOML source exceeds byte limit")


def _parse_document(text: str) -> dict[str, object]:
    _admit_source_text(text, byte_limit=MAX_LIFECYCLE_BYTES)
    decoder = tomllib.loads
    try:
        parsed = cast("object", decoder(text))
    except tomllib.TOMLDecodeError as error:
        detail = (
            str(error)
            if type(error) is tomllib.TOMLDecodeError
            else type(error).__name__
        )
        raise AlgorithmLifecycleError(f"invalid TOML: {detail}") from error
    except (ValueError, RecursionError) as error:
        message = "invalid TOML exceeds host parser capacity"
        raise AlgorithmLifecycleError(message) from error
    except (TypeError, RuntimeError) as error:
        message = "invalid TOML host parser failure"
        raise AlgorithmLifecycleError(message) from error
    return _admit_lifecycle_document(parsed, decoder)


def _admit_lifecycle_document(
    parsed: object, decoder: object
) -> dict[str, object]:
    document = _mapping(parsed, "lifecycle")
    version = document.get("schema_version")
    if type(version) is not int or version != SCHEMA_VERSION:
        _fail(f"unsupported algorithm lifecycle schema: {version}")
    # Refuse a replaced decoder even if it forged valid native metadata.
    # Existing malformed mapping/provider diagnostics stay authoritative.
    if decoder is not _NATIVE_TOML_LOADS:
        _fail("algorithm lifecycle TOML decoder provider changed")
    return document


def _promotion(
    document: dict[str, object],
    state: str,
) -> PromotionEvidence | None:
    table = _optional_table(document, "promotion")
    if state not in PROMOTION_STATES:
        if table is not None:
            _fail(
                f"lifecycle state {state} must not contain promotion evidence"
            )
        return None
    if table is None:
        _fail(f"lifecycle state {state} requires promotion evidence")
    values = {
        field: _evidence_path(table, field, "lifecycle.promotion")
        for field in PROMOTION_FIELDS
    }
    return PromotionEvidence(
        correctness=values["correctness"],
        maintainability=values["maintainability"],
        measured_benefit=values["measured_benefit"],
        portability=values["portability"],
        reproducibility=values["reproducibility"],
    )


def _decision_optional_paths(
    table: dict[str, object],
) -> tuple[str | None, str | None]:
    negative_results = _optional_string(
        table,
        "negative_results",
        "lifecycle.decision",
    )
    superseded_by = _optional_string(
        table,
        "superseded_by",
        "lifecycle.decision",
    )
    if negative_results is not None:
        negative_results = _relative_path(
            negative_results,
            "lifecycle.decision.negative_results",
        )
    return (negative_results, superseded_by)


def _validate_decision_state(
    state: str,
    negative_results: str | None,
    superseded_by: str | None,
) -> None:
    if state == REJECTED and negative_results is None:
        _fail("rejected lifecycle state requires retained negative_results")
    if state == RETIRED and superseded_by is None:
        _fail("retired lifecycle state requires superseded_by")
    if state != RETIRED and superseded_by is not None:
        _fail("superseded_by is valid only for retired lifecycle state")


def _decision(
    document: dict[str, object],
    state: str,
) -> LifecycleDecision | None:
    table = _optional_table(document, "decision")
    if state not in DECISION_STATES:
        if table is not None:
            _fail(f"lifecycle state {state} must not contain a decision table")
        return None
    if table is None:
        _fail(f"lifecycle state {state} requires a decision table")
    negative_results, superseded_by = _decision_optional_paths(table)
    _validate_decision_state(state, negative_results, superseded_by)
    return LifecycleDecision(
        decided_on=_parse_date(table, "decided_on", "lifecycle.decision"),
        evidence=_evidence_path(table, "evidence", "lifecycle.decision"),
        negative_results=negative_results,
        reason=_string(table, "reason", "lifecycle.decision"),
        superseded_by=superseded_by,
    )


def parse_lifecycle(text: str) -> AlgorithmLifecycle:
    """Parse and validate one static research-algorithm lifecycle record.

    Returns:
        Immutable lifecycle state with state-specific evidence obligations.

    """
    document = _parse_document(text)
    algorithm = _table(document, "algorithm")
    state = _string(algorithm, "state", "lifecycle.algorithm")
    if state not in STATES:
        _fail(f"unsupported algorithm lifecycle state: {state}")
    return AlgorithmLifecycle(
        experiment_manifest=_relative_path(
            _string(algorithm, "experiment_manifest", "lifecycle.algorithm"),
            "lifecycle.algorithm.experiment_manifest",
        ),
        identifier=_string(algorithm, "id", "lifecycle.algorithm"),
        promotion=_promotion(document, state),
        decision=_decision(document, state),
        research_record=_relative_path(
            _string(algorithm, "research_record", "lifecycle.algorithm"),
            "lifecycle.algorithm.research_record",
        ),
        state=state,
    )


def _same_regular_file(first: object, second: object) -> bool:
    if type(first) is not os.stat_result or type(second) is not os.stat_result:
        _fail("algorithm lifecycle evidence requires native stat receipt")
    return (
        S_ISREG(first.st_mode)
        and S_ISREG(second.st_mode)
        and (
            first.st_dev,
            first.st_ino,
            first.st_size,
            first.st_mtime_ns,
            first.st_ctime_ns,
        )
        == (
            second.st_dev,
            second.st_ino,
            second.st_size,
            second.st_mtime_ns,
            second.st_ctime_ns,
        )
    )


def _evidence_fallback(parts: tuple[str, ...]) -> None:
    """Check link-free path components where dir_fd is unsupported."""
    current = ROOT
    for index, part in enumerate(parts):
        current /= part
        _require_evidence_component(current, leaf=index == len(parts) - 1)


def _require_evidence_component(current: Path, *, leaf: bool) -> None:
    status = current.lstat()
    if type(status) is not os.stat_result:
        _fail("algorithm lifecycle evidence requires native stat receipt")
    required = S_ISREG if leaf else S_ISDIR
    symlink = current.is_symlink()
    junction = current.is_junction()
    if type(symlink) is not bool or type(junction) is not bool:
        _fail("algorithm lifecycle evidence requires native redirect receipt")
    if symlink or junction:
        message = f"linked evidence component: {current}"
        raise OSError(message)
    if not required(status.st_mode):
        message = f"nonregular evidence component: {current}"
        raise OSError(message)


def _native_descriptor(value: object, context: str) -> int:
    """Reject unbound and caller-owned descriptor receipts before ownership.

    Returns:
        Validated native descriptor.

    """
    if type(value) is not int or value < 0:
        _fail(f"algorithm lifecycle {context} requires native descriptor")
    return value


def _next_directory_fd(current: int, part: str, flags: int) -> int:
    """Descend through one pinned, non-symlink directory.

    Returns:
        The opened child directory descriptor, replacing the caller's.

    """
    next_fd = _native_descriptor(
        os.open(part, flags, dir_fd=current), "directory"
    )
    os.close(current)
    return next_fd


def _check_evidence_leaf(directory: int, name: str) -> None:
    """Require a regular leaf still named by its pinned parent.

    Raises:
        OSError: The candidate is not a stable regular file.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    leaf = _native_descriptor(
        os.open(name, flags, dir_fd=directory), "evidence leaf"
    )
    try:
        opened = os.fstat(leaf)
        visible = os.stat(name, dir_fd=directory, follow_symlinks=False)
        if not _same_regular_file(opened, visible):
            message = f"unstable or nonregular evidence file: {name}"
            raise OSError(message)
    finally:
        os.close(leaf)


def _evidence_descriptor_walk(parts: tuple[str, ...]) -> None:
    """Pin each directory while admitting one regular evidence leaf."""
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    current = _native_descriptor(os.open(ROOT, flags), "evidence root")
    try:
        for part in parts[:-1]:
            current = _next_directory_fd(current, part, flags)
        _check_evidence_leaf(current, parts[-1])
    finally:
        os.close(current)


def _require_existing(relative: str, context: str) -> None:
    """Admit only repository-owned regular evidence, without link traversal.

    Raises:
        AlgorithmLifecycleError: Evidence admission failed.

    """
    relative = _relative_path(relative, f"{context} evidence")
    parts = Path(relative).parts
    if not parts:
        _fail(f"{context} evidence path is not a file: {relative}")
    try:
        if os.open in os.supports_dir_fd and hasattr(os, "O_NOFOLLOW"):
            _evidence_descriptor_walk(parts)
        else:
            _evidence_fallback(parts)
    except AlgorithmLifecycleError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        message = f"{context} evidence not admitted: {relative}: {detail}"
        raise AlgorithmLifecycleError(message) from error


def _validate_evidence_paths(record: AlgorithmLifecycle) -> None:
    _require_existing(record.experiment_manifest, "experiment manifest")
    _require_existing(record.research_record, "research record")
    if record.promotion is not None:
        promotion_paths = (
            ("correctness", record.promotion.correctness),
            ("reproducibility", record.promotion.reproducibility),
            ("maintainability", record.promotion.maintainability),
            ("portability", record.promotion.portability),
            ("measured_benefit", record.promotion.measured_benefit),
        )
        for field, evidence in promotion_paths:
            _require_existing(evidence, f"promotion {field}")
    if record.decision is not None:
        _require_existing(record.decision.evidence, "decision")
        if record.decision.negative_results is not None:
            _require_existing(
                record.decision.negative_results, "negative results"
            )


def _read_lifecycle_bytes(
    stream: BinaryIO,
    admitted: os.stat_result,
    path: Path,
) -> bytes:
    """Read one stable bounded regular descriptor.

    Returns:
        Lifecycle bytes, prior to strict UTF-8 decoding.

    """
    opened = os.fstat(_native_descriptor(stream.fileno(), "manifest stream"))
    if not _same_regular_file(admitted, opened):
        _fail(f"algorithm lifecycle manifest changed: {path}")
    if opened.st_size > MAX_LIFECYCLE_BYTES:
        _fail(f"algorithm lifecycle manifest exceeds size limit: {path}")
    raw = stream.read(MAX_LIFECYCLE_BYTES + 1)
    if type(raw) is not bytes:
        _fail("algorithm lifecycle requires native byte receipt")
    after = os.fstat(_native_descriptor(stream.fileno(), "manifest stream"))
    visible = path.lstat()
    if (
        len(raw) != opened.st_size
        or not _same_regular_file(opened, after)
        or not _same_regular_file(opened, visible)
    ):
        _fail(f"algorithm lifecycle manifest changed: {path}")
    return raw


def _read_lifecycle_file(path: Path) -> bytes:
    """Admit and read one lifecycle file without following its leaf.

    Returns:
        The bounded stable file contents.

    """
    admitted = path.lstat()
    if type(admitted) is not os.stat_result:
        _fail("algorithm lifecycle manifest requires native stat receipt")
    if not S_ISREG(admitted.st_mode):
        _fail(f"algorithm lifecycle manifest must be regular: {path}")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    descriptor = _native_descriptor(os.open(path, flags), "manifest")
    stream = _open_lifecycle_stream(descriptor)
    with stream:
        return _read_lifecycle_bytes(stream, admitted, path)


def _open_lifecycle_stream(descriptor: int) -> io.BufferedReader:
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        # Stream ownership starts only if wrapping the descriptor succeeds.
        with suppress(OSError):
            os.close(descriptor)
        raise
    # Reject foreign wrappers without touching caller-owned raw objects.
    if type(stream) is not io.BufferedReader:
        _reject_lifecycle_stream(descriptor)
    if not _stream_owns_descriptor(stream, descriptor):
        _reject_lifecycle_stream(descriptor)
    return stream


def _reject_lifecycle_stream(descriptor: int) -> Never:
    with suppress(OSError):
        os.close(descriptor)
    _fail("algorithm lifecycle manifest requires native stream receipt")


def _stream_owns_descriptor(stream: io.BufferedReader, descriptor: int) -> bool:
    raw = stream.raw
    if type(raw) is not io.FileIO:
        return False
    if type(raw.name) is not int or raw.name != descriptor:
        return False
    return raw.fileno() == descriptor and stream.fileno() == descriptor


def _read_utf8(path: Path) -> str:
    """Read a lifecycle manifest from a stable regular file.

    Returns:
        Decoded lifecycle text.

    Raises:
        AlgorithmLifecycleError: Manifest read or decoding failed.

    """
    try:
        raw = _read_lifecycle_file(path)
    except AlgorithmLifecycleError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise AlgorithmLifecycleError(
            f"algorithm lifecycle manifest cannot be read: {path}: {detail}"
        ) from error
    if type(raw) is not bytes:
        _fail("algorithm lifecycle requires native byte receipt")
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError as error:
        detail = (
            str(error)
            if type(error) is UnicodeDecodeError
            else "foreign Unicode decoder failure"
        )
        raise AlgorithmLifecycleError(
            f"invalid algorithm lifecycle UTF-8: {detail}"
        ) from error


def validate_repository_lifecycle(path: Path) -> AlgorithmLifecycle:
    """Validate one checked-in lifecycle record against mirror identity.

    Returns:
        Parsed lifecycle after repository identity/evidence checks.

    """
    algorithm_id = _registered_lifecycle_id(path)
    record = parse_lifecycle(_read_utf8(path))
    if record.identifier != algorithm_id:
        message = (
            "lifecycle algorithm ID does not match canonical directory: "
            f"{record.identifier} != {algorithm_id}"
        )
        _fail(message)
    expected_experiment = (
        (path.parent / "experiment.toml").relative_to(ROOT).as_posix()
    )
    expected_research = f"docs/research/algorithms/{algorithm_id}/research.md"
    if record.experiment_manifest != expected_experiment:
        _fail("lifecycle experiment manifest does not match mirror identity")
    if record.research_record != expected_research:
        _fail("lifecycle research record does not match mirror identity")
    _validate_evidence_paths(record)
    return record


def _registered_lifecycle_id(path: Path) -> str:
    if path.name != LIFECYCLE_FILENAME:
        _fail(f"lifecycle manifest must use canonical lifecycle.toml: {path}")
    directory_ids = {
        directory: identifier
        for identifier, directory in research_algorithm_directories(ROOT)
    }
    algorithm_id = directory_ids.get(path.parent)
    if algorithm_id is None:
        message = (
            "lifecycle manifest must belong to a registered research algorithm"
        )
        _fail(f"{message}: {path}")
    return algorithm_id


def validate_repository() -> tuple[AlgorithmLifecycle, ...]:
    """Validate lifecycle metadata for every research mirror experiment.

    Returns:
        Lifecycle records in stable algorithm-ID order.

    """
    records = [
        validate_repository_lifecycle(directory / "lifecycle.toml")
        for _identifier, directory in research_algorithm_directories(ROOT)
    ]
    if not records:
        _fail("repository contains no algorithm lifecycle records")
    return tuple(records)


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Require exact native text-write receipts and completed flush.

    Returns:
        Whether the complete CLI record was emitted.

    """
    try:
        written = stream.write(message)
        if type(written) is not int or written != len(message):
            return False
        return stream.flush() is None
    except (
        AttributeError,
        IndexError,
        OSError,
        OverflowError,
        RuntimeError,
        TypeError,
        ValueError,
    ):
        return False


def _lifecycle_summary(records: tuple[AlgorithmLifecycle, ...]) -> str:
    states: dict[str, int] = {}
    for record in records:
        states[record.state] = states.get(record.state, 0) + 1
    summary = ", ".join(f"{key}={states[key]}" for key in sorted(states))
    return f"algorithm lifecycle valid: {len(records)} ({summary})\n"


def main() -> int:
    """Validate repository algorithm lifecycle records and return status.

    Returns:
        Zero for valid lifecycle metadata and one for policy failure.

    """
    try:
        records = validate_repository()
        message = _lifecycle_summary(records)
        if not _write_cli_record(sys.stdout, message):
            _fail("algorithm lifecycle CLI output write or flush failed")
    except (AlgorithmLifecycleError, OSError) as error:
        _ = _write_cli_record(
            sys.stderr, f"error: {_host_error_detail(error)}\n"
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
