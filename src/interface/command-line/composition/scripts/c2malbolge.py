#!/usr/bin/env python3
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
#   - Ordered, source-bound native C frontend to verified Malbolge handoff.
# - Must-Not:
#   - Parse C, replace Clang, manufacture typed IR, or bypass guest
#     verification.
# - Allows:
#   - Inputs: explicit C file, source ID, and three trusted executable paths.
#   - Outputs: downstream verified .malbolge artifact or explicit failure.
#   - Side effects: bounded source reads and sequential child invocations.
# - Split-When:
#   - The native compiler CLI integrates source admission in one process.
# - Merge-When:
#   - This bridge becomes the standard native compiler frontend command.
# - Summary:
#   - Prevents producer failure and source/JSON mismatch from publishing code.
# - Description:
#   - The JSON adapter/layout backend retain typed and guest semantic authority.
# - Usage:
#   - python3 c2malbolge.py --frontend BIN --json-adapter BIN
#     --layout-backend BIN --guest-include DIR --resource-dir DIR
#     --source-id ID --output TARGET [--capsule] SOURCE.c
# - Defaults:
#   - Any failed stage or changed source rejects before the next stage.

"""Compose explicitly selected compiler stages without relaxing their checks."""

import argparse
from contextlib import suppress
from dataclasses import dataclass
from enum import StrEnum
import hashlib
import json
import os
from pathlib import Path
import signal
import stat

# This CLI intentionally composes explicitly selected compiler executables.
import subprocess  # ruff: ignore[suspicious-subprocess-import]
import sys
import tempfile
import threading
import time
from typing import BinaryIO
from typing import cast

MAX_WALL_SECONDS = 86_400
MIN_GUEST_BYTES = 2
POSIX_PLATFORM = "posix"
WINDOWS_PLATFORM = "nt"
MAX_SOURCE_BYTES = 64 * 1024 * 1024
MAX_JSON_BYTES = 1_048_576
CHUNK_BYTES = 64 * 1024
REPOSITORY_ROOT = Path(__file__).resolve().parents[5]
PINNED_LLVM_VERSION = "22.1.8"
PORTABLE_SOURCE_CHARACTERS = frozenset(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-"
)


@dataclass(frozen=True, slots=True)
class Arguments:
    """Fully typed command arguments after argparse admission."""

    frontend: str
    json_adapter: str
    layout_backend: str
    guest_include: str
    resource_dir: str
    source_id: str
    output: str
    capsule: bool
    source: str
    max_wall_seconds: int | None


class _Failure(StrEnum):
    """Stable diagnostic templates for refused compiler stages."""

    SOURCE_NOT_REGULAR = "source must be a regular file of at most 64 MiB"
    SOURCE_TOO_LARGE = "source exceeds the 64 MiB bound"
    SOURCE_READ = "cannot read stable source: {}"
    SOURCE_ACQUISITION_CHANGED = "source changed during acquisition"
    NORMALIZED_INVALID = "invalid normalized frontend JSON: {}"
    NORMALIZED_IDENTITY_MISSING = (
        "normalized frontend JSON lacks source identity"
    )
    NORMALIZED_IDENTITY_MISMATCH = (
        "normalized frontend source ID or SHA-256 mismatch"
    )
    DEADLINE = "compiler wall-time limit exceeded"
    FRONTEND_DEADLINE = "native C frontend wall-time limit exceeded"
    FRONTEND_READ = "cannot read native C frontend: {}"
    FRONTEND_STDOUT = "native C frontend stdout pipe is unavailable"
    FRONTEND_JSON_SIZE = "native C frontend JSON is empty or exceeds 1 MiB"
    FRONTEND_EXECUTION = "cannot execute native C frontend: {}"
    FRONTEND_STATUS = "native C frontend failed with status {}"
    PUBLICATION_NOT_DIRECTORY = "publication sync target is not a directory"
    PUBLICATION_SYNC = "cannot sync published output directory: {}"
    SOURCE_ID = "source ID must be a portable relative path"
    OUTPUT_EXISTS = "output path already exists (no-clobber)"
    SOURCE_FRONTEND_CHANGED = "source changed during frontend compilation"
    TARGET_STAGE = "cannot stage guest target: {}"
    ADAPTER_DEADLINE = "JSON-to-target adapter wall-time limit exceeded"
    ADAPTER_EXECUTION = "cannot execute JSON-to-target adapter: {}"
    ADAPTER_STATUS = "JSON-to-target adapter failed with status {}"
    TARGET_MISSING = "adapter did not publish a target: {}"
    TARGET_NOT_REGULAR = "adapter did not publish a regular Malbolge target"
    TARGET_CHANGED = "staged guest artifact changed before sync"
    TARGET_SYNC = "cannot sync staged guest artifact: {}"
    SOURCE_GUEST_CHANGED = "source changed during guest compilation"
    TARGET_PUBLISH = "cannot publish guest target: {}"


class PipelineError(Exception):
    """One stage could not establish the supported compiler contract."""

    def __init__(self, failure: _Failure, detail: object = None) -> None:
        """Render the stable refusal message with its optional diagnostic."""
        super().__init__(failure.value.format(detail))


@dataclass(frozen=True, slots=True)
class SourceFingerprint:
    """Content and stable inode metadata from one checked source acquisition."""

    sha256: str
    identity: tuple[int, int, int, int, int]


@dataclass(frozen=True, slots=True)
class _SourceRead:
    """Digest and physical metadata captured from the open source stream."""

    before: os.stat_result
    after: os.stat_result
    total: int
    sha256: str


def _source_identity(item: os.stat_result) -> tuple[int, int, int, int, int]:
    return (
        item.st_dev,
        item.st_ino,
        item.st_size,
        item.st_mtime_ns,
        item.st_ctime_ns,
    )


def _read_source(stream: BinaryIO) -> _SourceRead:
    before = os.fstat(stream.fileno())
    if not stat.S_ISREG(before.st_mode) or before.st_size > MAX_SOURCE_BYTES:
        raise PipelineError(_Failure.SOURCE_NOT_REGULAR)
    digest = hashlib.sha256()
    total = 0
    while chunk := stream.read(CHUNK_BYTES):
        total += len(chunk)
        if total > MAX_SOURCE_BYTES:
            raise PipelineError(_Failure.SOURCE_TOO_LARGE)
        digest.update(chunk)
    return _SourceRead(
        before, os.fstat(stream.fileno()), total, digest.hexdigest()
    )


def source_fingerprint(path: Path) -> SourceFingerprint:
    """Pin original source bytes and file identity across all compiler stages.

    Returns:
        The original source digest and file identity receipt.

    Raises:
        PipelineError: The file is unsuitable, unreadable, or changed.

    """
    flags = (
        os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_CLOEXEC", 0)
    )
    flags |= getattr(os, "O_BINARY", 0)
    try:
        descriptor = os.open(path, flags)
        with os.fdopen(descriptor, "rb") as stream:
            observed = _read_source(stream)
        named = path.stat()
    except OSError as error:
        raise PipelineError(_Failure.SOURCE_READ, error) from error
    identity = _source_identity(observed.before)
    if (
        not all(stat.S_ISREG(item.st_mode) for item in (observed.after, named))
        or not identity
        == _source_identity(observed.after)
        == _source_identity(named)
        or observed.total != observed.before.st_size
    ):
        raise PipelineError(_Failure.SOURCE_ACQUISITION_CHANGED)
    return SourceFingerprint(observed.sha256, identity)


def strict_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """Preserve JSON object fields while refusing duplicate names.

    Returns:
        The object with unique field names.

    Raises:
        ValueError: A normalized JSON object repeats a field.

    """
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            message = "duplicate normalized JSON field"
            raise ValueError(message)
        result[key] = value
    return result


def admit_source_identity(
    frontend_bytes: bytes, source_id: str, digest: str
) -> None:
    """Compare the normalized artifact to the actual source identity.

    Raises:
        PipelineError: JSON is malformed or its source identity differs.

    """
    try:
        parsed = cast(
            "object",
            json.loads(frontend_bytes, object_pairs_hook=strict_object),
        )
    except (RecursionError, UnicodeError, ValueError) as error:
        # A bounded byte stream can still exceed the JSON parser stack.
        raise PipelineError(_Failure.NORMALIZED_INVALID, error) from error
    if not isinstance(parsed, dict):
        raise PipelineError(_Failure.NORMALIZED_IDENTITY_MISSING)
    artifact = cast("dict[str, object]", parsed)
    reported_value = artifact.get("source")
    if not isinstance(reported_value, dict):
        raise PipelineError(_Failure.NORMALIZED_IDENTITY_MISSING)
    reported = cast("dict[str, object]", reported_value)
    if reported.get("id") != source_id or reported.get("sha256") != digest:
        raise PipelineError(_Failure.NORMALIZED_IDENTITY_MISMATCH)


def remaining_seconds(deadline: float | None) -> float | None:
    """Use one budget across both child stages; zero is never a new allowance.

    Returns:
        The remaining finite budget, or None for an unbounded deadline.

    Raises:
        PipelineError: The deadline has already expired.

    """
    if deadline is None:
        return None
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise PipelineError(_Failure.DEADLINE)
    return remaining


def terminate_child(child: subprocess.Popen[bytes]) -> None:
    """Reap our own child and its ordinary POSIX descendants after failure."""
    with suppress(ProcessLookupError):
        # The type checker narrows platform attributes from the literal.
        if os.name == "posix":  # ruff: ignore[magic-value-comparison]
            # The leader may have exited while a same-group descendant still
            # holds the frontend stdout pipe open. Kill the entire owned group.
            os.killpg(child.pid, signal.SIGKILL)
        elif child.poll() is None:
            child.kill()
    # A child that has escaped its process group cannot be reaped by
    # waiting forever. An ordinary child is always bounded here.
    with suppress(subprocess.TimeoutExpired):
        _ = child.wait(timeout=3)


def _join_frontend_reader(
    child: subprocess.Popen[bytes],
    reader: threading.Thread,
    deadline: float | None,
) -> None:
    try:
        reader.join(timeout=remaining_seconds(deadline))
    except PipelineError:
        terminate_child(child)
        raise
    if reader.is_alive():
        terminate_child(child)
        raise PipelineError(_Failure.FRONTEND_DEADLINE)


def _read_frontend(
    child: subprocess.Popen[bytes], deadline: float | None
) -> bytes:
    stdout = child.stdout
    if stdout is None:
        terminate_child(child)
        raise PipelineError(_Failure.FRONTEND_STDOUT)
    # A reader keeps the existing 1 MiB cap even when a frontend
    # stalls before EOF. Popen.communicate would buffer unlimited JSON.
    content: list[bytes] = []
    faults: list[OSError] = []

    def bounded_read() -> None:
        try:
            content.append(cast("bytes", stdout.read(MAX_JSON_BYTES + 1)))
        except OSError as error:
            faults.append(error)

    reader = threading.Thread(target=bounded_read, daemon=True)
    reader.start()
    _join_frontend_reader(child, reader, deadline)
    return _require_frontend_content(child, content, faults)


def _require_frontend_content(
    child: subprocess.Popen[bytes],
    content: list[bytes],
    faults: list[OSError],
) -> bytes:
    if faults:
        terminate_child(child)
        raise PipelineError(_Failure.FRONTEND_READ, faults[0])
    if not content or len(content[0]) > MAX_JSON_BYTES:
        terminate_child(child)
        raise PipelineError(_Failure.FRONTEND_JSON_SIZE)
    return content[0]


def _wait_frontend(
    child: subprocess.Popen[bytes], deadline: float | None
) -> int:
    try:
        return child.wait(timeout=remaining_seconds(deadline))
    except (subprocess.TimeoutExpired, PipelineError) as error:
        terminate_child(child)
        raise PipelineError(_Failure.FRONTEND_DEADLINE) from error


def run_frontend(arguments: Arguments, deadline: float | None) -> bytes:
    """Collect a bounded normalized artifact from the selected frontend.

    Returns:
        The nonempty normalized JSON bytes.

    Raises:
        PipelineError: The frontend cannot produce an admitted artifact.

    """
    command = [
        arguments.frontend,
        "--guest-include",
        arguments.guest_include,
        "--resource-dir",
        arguments.resource_dir,
        "--source-id",
        arguments.source_id,
        arguments.source,
    ]
    _ = remaining_seconds(deadline)
    try:
        # Tool selection belongs to the CLI contract; no shell is involved.
        # ruff: ignore[subprocess-without-shell-equals-true]
        with subprocess.Popen(
            command,
            shell=False,
            stdout=subprocess.PIPE,
            start_new_session=os.name == POSIX_PLATFORM,
        ) as child:
            data = _read_frontend(child, deadline)
            status = _wait_frontend(child, deadline)
    except OSError as error:
        raise PipelineError(_Failure.FRONTEND_EXECUTION, error) from error
    if status != 0:
        raise PipelineError(_Failure.FRONTEND_STATUS, status)
    if not data:
        raise PipelineError(_Failure.FRONTEND_JSON_SIZE)
    return data


def positive_wall_seconds(raw: str) -> int:
    """Parse the finite positive wall-time option.

    Returns:
        The admitted number of seconds.

    Raises:
        argparse.ArgumentTypeError: The limit is invalid.

    """
    try:
        seconds = int(raw)
    except ValueError as error:
        message = "wall limit must be an integer"
        raise argparse.ArgumentTypeError(message) from error
    if not 1 <= seconds <= MAX_WALL_SECONDS:
        message = "wall limit must be 1..86400 seconds"
        raise argparse.ArgumentTypeError(message)
    return seconds


def build_parser() -> argparse.ArgumentParser:
    """Define the compiler command-line interface.

    Returns:
        The configured argument parser.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    _ = parser.add_argument(
        "--max-wall-seconds",
        type=positive_wall_seconds,
        help="optional total wall-time budget for frontend and target lowering",
    )
    _ = parser.add_argument(
        "--repository-tools",
        action="store_true",
        help="use the built repository-pinned compiler tools and headers",
    )
    for flag in (
        "frontend",
        "json-adapter",
        "layout-backend",
        "guest-include",
        "resource-dir",
        "source-id",
    ):
        _ = parser.add_argument(f"--{flag}")
    _ = parser.add_argument("--output", required=True)
    _ = parser.add_argument("--capsule", action="store_true")
    _ = parser.add_argument("source", help="explicit C source file")
    return parser


def default_source_id(source: str) -> str:
    """Use the basename when portable, otherwise an unambiguous stable digest.

    Returns:
        The portable basename or the stable digest-derived C filename.

    """
    basename = Path(source).name
    if (
        basename
        and basename not in {".", ".."}
        and all(
            character in PORTABLE_SOURCE_CHARACTERS for character in basename
        )
    ):
        return basename
    return f"source-{hashlib.sha256(os.fsencode(basename)).hexdigest()}.c"


def portable_source_id(source_id: str) -> bool:
    """Mirror the native frontend's portable ASCII path-component grammar.

    Returns:
        Whether every component satisfies the native portable grammar.

    """
    return all(
        component not in {"", ".", ".."}
        and all(
            character in PORTABLE_SOURCE_CHARACTERS for character in component
        )
        for component in source_id.split("/")
    )


def _repository_tools(
    repository_root: Path, parser: argparse.ArgumentParser
) -> dict[str, str]:
    native_name = (
        "malbolge-c-frontend.exe"
        if os.name == WINDOWS_PLATFORM
        else "malbolge-c-frontend"
    )
    native = repository_root / (
        f".dependencies/compiler-c-frontend/{PINNED_LLVM_VERSION}"
        f"/bin/{native_name}"
    )
    rust_root = repository_root / ".cache/rust/target/debug"
    rust_suffix = ".exe" if os.name == WINDOWS_PLATFORM else ""
    configured = {
        "frontend": str(native),
        "json-adapter": str(rust_root / f"c2malbolge_json{rust_suffix}"),
        "layout-backend": str(rust_root / f"malbolge_layout{rust_suffix}"),
        "guest-include": str(
            repository_root / "src/runtime/guest-c-library/contract/include"
        ),
        "resource-dir": str(
            repository_root
            / f".dependencies/llvm/{PINNED_LLVM_VERSION}/lib/clang/22"
        ),
    }
    for flag in ("frontend", "json-adapter", "layout-backend"):
        binary = Path(configured[flag])
        if not binary.is_file() or not os.access(binary, os.X_OK):
            parser.error(
                f"repository-pinned {flag} executable is unavailable: {binary}"
            )
    for flag in ("guest-include", "resource-dir"):
        directory = Path(configured[flag])
        if not directory.is_dir():
            label = f"repository-pinned {flag} directory"
            parser.error(f"{label} is unavailable: {directory}")
    return configured


def _select_tools(
    configured: dict[str, str | None],
    parser: argparse.ArgumentParser,
    repository_root: Path,
    *,
    repository_tools: bool,
) -> dict[str, str | None]:
    if repository_tools:
        if overrides := [
            flag for flag, value in configured.items() if value is not None
        ]:
            parser.error(
                "--repository-tools cannot be mixed with explicit tool flags: "
                + ", ".join(f"--{flag}" for flag in overrides)
            )
        return dict(_repository_tools(repository_root, parser))
    if missing := [flag for flag, value in configured.items() if value is None]:
        parser.error(
            "explicit compiler tools required without --repository-tools: "
            + ", ".join(f"--{flag}" for flag in missing)
        )
    return configured


def parse_arguments(
    argv: list[str] | None = None, *, repository_root: Path = REPOSITORY_ROOT
) -> Arguments:
    """Select exactly one trusted tool mode before reading any source bytes.

    Returns:
        The parsed arguments with the selected trusted tool configuration.

    """
    parser = build_parser()
    parsed = parser.parse_args(argv)
    configured = {
        "frontend": cast("str | None", parsed.frontend),
        "json-adapter": cast("str | None", parsed.json_adapter),
        "layout-backend": cast("str | None", parsed.layout_backend),
        "guest-include": cast("str | None", parsed.guest_include),
        "resource-dir": cast("str | None", parsed.resource_dir),
    }
    source_id = cast("str | None", parsed.source_id)
    source = cast("str", parsed.source)
    repository_tools = cast("bool", parsed.repository_tools)
    configured = _select_tools(
        configured, parser, repository_root, repository_tools=repository_tools
    )
    if repository_tools and source_id is None:
        source_id = default_source_id(source)
    if source_id is None:
        parser.error("--source-id is required without --repository-tools")
    return Arguments(
        frontend=cast("str", configured["frontend"]),
        json_adapter=cast("str", configured["json-adapter"]),
        layout_backend=cast("str", configured["layout-backend"]),
        guest_include=cast("str", configured["guest-include"]),
        resource_dir=cast("str", configured["resource-dir"]),
        source_id=source_id,
        output=cast("str", parsed.output),
        capsule=cast("bool", parsed.capsule),
        source=source,
        max_wall_seconds=cast("int | None", parsed.max_wall_seconds),
    )


def _sync_directory_descriptor(descriptor: int) -> None:
    try:
        if not stat.S_ISDIR(os.fstat(descriptor).st_mode):
            raise PipelineError(_Failure.PUBLICATION_NOT_DIRECTORY)
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def sync_published_directory(target: Path) -> None:
    """Persist the final hard-link name before claiming compiler success.

    Raises:
        PipelineError: The publication directory cannot be synced.

    """
    if os.name != POSIX_PLATFORM:
        # Opening directories for fsync is not portable to Windows.
        return
    flags = os.O_RDONLY | getattr(os, "O_DIRECTORY", 0)
    flags |= getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_CLOEXEC", 0)
    try:
        descriptor = os.open(target.parent, flags)
        _sync_directory_descriptor(descriptor)
    except OSError as error:
        raise PipelineError(_Failure.PUBLICATION_SYNC, error) from error


def _create_stage(target: Path) -> tempfile.TemporaryDirectory[str]:
    try:
        return tempfile.TemporaryDirectory(
            prefix=".c2malbolge-", dir=target.parent
        )
    except OSError as error:
        raise PipelineError(_Failure.TARGET_STAGE, error) from error


def _communicate_adapter(
    child: subprocess.Popen[bytes], normalized: bytes, deadline: float | None
) -> int:
    try:
        _ = child.communicate(
            input=normalized, timeout=remaining_seconds(deadline)
        )
    except (subprocess.TimeoutExpired, PipelineError) as error:
        terminate_child(child)
        raise PipelineError(_Failure.ADAPTER_DEADLINE) from error
    return child.returncode


def _run_adapter(
    arguments: Arguments,
    staged: Path,
    normalized: bytes,
    *,
    deadline: float | None,
) -> None:
    command = [
        arguments.json_adapter,
        "--layout-backend",
        arguments.layout_backend,
        "--output",
        str(staged),
    ]
    # The JSON adapter needs the original lexer bytes to distinguish an
    # unsigned-byte cast from an equal-width forged signed cast.
    command.extend(("--source", arguments.source))
    if arguments.capsule:
        command.append("--capsule")
    _ = remaining_seconds(deadline)
    try:
        # Tool selection belongs to the CLI contract; no shell is involved.
        # ruff: ignore[subprocess-without-shell-equals-true]
        with subprocess.Popen(
            command,
            shell=False,
            stdin=subprocess.PIPE,
            start_new_session=os.name == POSIX_PLATFORM,
        ) as child:
            status = _communicate_adapter(child, normalized, deadline)
    except OSError as error:
        raise PipelineError(_Failure.ADAPTER_EXECUTION, error) from error
    if status != 0:
        raise PipelineError(_Failure.ADAPTER_STATUS, status)
    _ = remaining_seconds(deadline)


def _staged_identity(item: os.stat_result) -> tuple[int, int, int]:
    return item.st_dev, item.st_ino, item.st_size


def _sync_staged_target(staged: Path) -> None:
    try:
        published = staged.lstat()
    except OSError as error:
        raise PipelineError(_Failure.TARGET_MISSING, error) from error
    if (
        not stat.S_ISREG(published.st_mode)
        or published.st_size < MIN_GUEST_BYTES
    ):
        raise PipelineError(_Failure.TARGET_NOT_REGULAR)
    # A durable directory entry is insufficient if its file data was never
    # synced. Pin the published stage inode before exposing its new name.
    try:
        with staged.open("rb") as output:
            observed = os.fstat(output.fileno())
            if _staged_identity(observed) != _staged_identity(published):
                raise PipelineError(_Failure.TARGET_CHANGED)
            os.fsync(output.fileno())
    except OSError as error:
        raise PipelineError(_Failure.TARGET_SYNC, error) from error


def _publish_target(staged: Path, target: Path) -> None:
    try:
        # The link is atomic and fails if a peer occupied the target while
        # compilation ran; a rename would silently replace it on POSIX.
        os.link(staged, target)
    except FileExistsError as error:
        raise PipelineError(_Failure.OUTPUT_EXISTS) from error
    except OSError as error:
        raise PipelineError(_Failure.TARGET_PUBLISH, error) from error
    # Hard-link creation is atomic but not a directory durability barrier.
    # A sync failure is reported even though the new name may already exist.
    sync_published_directory(target)


def compile_source(arguments: Arguments) -> None:
    """Compile through the verified stages and publish without replacement.

    Raises:
        PipelineError: A stage or publication fails admission.

    """
    if not portable_source_id(arguments.source_id):
        raise PipelineError(_Failure.SOURCE_ID)
    if os.path.lexists(arguments.output):
        raise PipelineError(_Failure.OUTPUT_EXISTS)
    deadline = (
        time.monotonic() + arguments.max_wall_seconds
        if arguments.max_wall_seconds is not None
        else None
    )
    source = Path(arguments.source)
    expected = source_fingerprint(source)
    _ = remaining_seconds(deadline)
    normalized = run_frontend(arguments, deadline)
    admit_source_identity(normalized, arguments.source_id, expected.sha256)
    if source_fingerprint(source) != expected:
        raise PipelineError(_Failure.SOURCE_FRONTEND_CHANGED)
    target = Path(arguments.output)
    # The downstream layout publisher runs on a private path. Do not expose
    # its artifact until source identity and the final guest file are checked.
    with _create_stage(target) as directory:
        staged = Path(directory) / target.name
        _run_adapter(arguments, staged, normalized, deadline=deadline)
        _sync_staged_target(staged)
        # The stage sync is still part of guest compilation. Check the source
        # again afterward, immediately before exposing the verified artifact.
        if source_fingerprint(source) != expected:
            raise PipelineError(_Failure.SOURCE_GUEST_CHANGED)
        _ = remaining_seconds(deadline)
        _publish_target(staged, target)


def main() -> int:
    """Execute the compiler CLI and report refusal on standard error.

    Returns:
        The process status.

    """
    arguments = parse_arguments()
    try:
        compile_source(arguments)
    except PipelineError as error:
        _ = sys.stderr.write(f"c2malbolge: {error}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
