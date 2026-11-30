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
#   - Exact repository-local Linux LLVM development package provisioning.
# - Must-Not:
#   - Install RPMs, use ambient development headers, or provision implicitly.
# - Allows:
#   - Inputs: tracked Linux native-analysis identity and exact Fedora RPM bytes.
#   - Outputs: repository-local development headers and completion marker.
#   - Side effects: explicit Fedora HTTPS reads and repository-local staging.
# - Split-When:
#   - Another development provider needs independent extraction semantics.
# - Merge-When:
#   - LLVM runtime bootstrap owns this exact development-package lifecycle.
# - Summary:
#   - Provision exact Linux LLVM development headers from tracked RPM bytes.
# - Description:
#   - Verify bytes, validate CPIO paths, extract headers, and publish
#     atomically.
# - Usage:
#   - Called only by explicit Linux LLVM development provisioning.
# - Defaults:
#   - No implicit download; partial, drifting, or escaping packages fail closed.
#

"""Provision exact repository-local Linux LLVM development headers."""

from __future__ import annotations

from contextlib import suppress
import ctypes
from dataclasses import dataclass
from dataclasses import replace
import errno
import hashlib
import http.client
import io
import json
import os
from pathlib import Path
from pathlib import PurePosixPath
from pathlib import PureWindowsPath
import shutil
from stat import S_ISDIR
from stat import S_ISREG
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
from typing import Final
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
import urllib.error
import urllib.request

from scripts.validate import tidy_toolchain

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterator
    from typing import BinaryIO

FEDORA_UPDATES_PACKAGE_BASE: Final = (
    "https://download.fedoraproject.org/pub/fedora/linux/updates/44/"
    "Everything/x86_64/Packages/"
)
LINUX_DEVELOPMENT_PROVIDER: Final = "fedora-rpm-set-v1"
LLVM_DEVELOPMENT_MARKER: Final = ".malbolge-llvm-development-provision-v1.json"
LLVM_DEVELOPMENT_MARKER_SCHEMA: Final = 1
_NATIVE_JSON_ENCODER: Final = json.JSONEncoder
PARENT_SEGMENT: Final = ".."
RPM_SUFFIX: Final = ".rpm"
RPM_FILENAME_PUNCTUATION: Final = "-._+~"
MAX_NATIVE_FILE_MODE: Final = 0xFFFF_FFFF
POSIX_OS_NAME: Final = "posix"
CPIO_INCLUDE_PATTERN: Final = "usr/include/*"
# GNU RPM CPIO payloads also retain a leading ./ on installed Fedora packages.
CPIO_DOTTED_INCLUDE_PATTERN: Final = "./usr/include/*"
MAX_RPM_DOWNLOAD_BYTES: Final = 128 * 1024 * 1024
RPM_TOOL_TIMEOUT_SECONDS: Final = 120


class LlvmDevelopmentProvisionError(RuntimeError):
    """Pinned Linux LLVM development package lifecycle is invalid."""


class _StagingOwnershipChangedError(LlvmDevelopmentProvisionError):
    """A foreign staging replacement must never be recursively removed."""


@dataclass(frozen=True, slots=True)
class _ProvisionFunctions:
    download: Callable[[str], bytes] | None
    extract: Callable[..., None]


def _fail(message: str) -> Never:
    raise LlvmDevelopmentProvisionError(message)


def _native_error_name(error: BaseException) -> str:
    """Read an exception class name without invoking foreign metaclass hooks.

    Returns:
        The native exception class name.

    """
    return cast(
        "str",
        type.__getattribute__(  # ruff: ignore[unnecessary-dunder-call]
            type(error), "__name__"
        ),
    )


def verify_development_asset(
    data: bytes,
    asset: tidy_toolchain.DevelopmentAsset,
) -> None:
    """Reject RPM bytes that drift from exact tracked size or SHA-256."""
    if type(data) is not bytes:
        _fail("LLVM development package requires native bytes")
    if len(data) != asset.size_bytes:
        _fail(
            "".join((
                "LLVM development package size mismatch: expected ",
                f"{asset.size_bytes}; got {len(data)}",
            ))
        )
    observed = hashlib.sha256(data).hexdigest()
    if observed != asset.sha256:
        _fail(
            "".join((
                "LLVM development package SHA-256 mismatch: expected ",
                f"{asset.sha256}; got {observed}",
            ))
        )


def _member_path_escapes(
    posix: PurePosixPath,
    windows: PureWindowsPath,
) -> bool:
    anchored = posix.is_absolute() or bool(windows.drive or windows.root)
    parent = PARENT_SEGMENT in posix.parts or PARENT_SEGMENT in windows.parts
    return anchored or parent


def _safe_member_path(value: str) -> PurePosixPath:
    posix = PurePosixPath(value)
    windows = PureWindowsPath(value)
    if _member_path_escapes(posix, windows):
        _fail(f"LLVM RPM member escapes package root: {value}")
    return posix


def _normalized_member(member: str) -> PurePosixPath:
    if not member:
        _fail("LLVM RPM payload contains an empty CPIO member")
    if not member.isprintable():
        _fail("LLVM RPM CPIO member contains non-printable characters")
    return _safe_member_path(member)


def validate_rpm_members(members: tuple[str, ...]) -> None:
    """Reject CPIO member names that can escape repository-local staging."""
    if not members:
        _fail("LLVM RPM payload contains no CPIO members")
    seen: set[PurePosixPath] = set()
    for member in members:
        normalized = _normalized_member(member)
        if normalized in seen:
            _fail("LLVM RPM CPIO member resolves to a duplicate destination")
        seen.add(normalized)


def _native_rpm_process_receipt(value: object, arguments: list[str]) -> bool:
    """Admit only exact native process and argument receipts.

    Returns:
        Whether the process receipt contains the exact native arguments, status,
        and byte streams.

    """
    if type(value) is not sp.CompletedProcess:
        return False
    completed = cast("sp.CompletedProcess[object]", value)
    command = cast("object", completed.args)
    if type(command) is not list:
        return False
    received = cast("list[object]", command)
    return (
        len(received) == len(arguments)
        and all(type(argument) is str for argument in received)
        and received == arguments
        and type(completed.returncode) is int
        and type(completed.stdout) is bytes
        and type(completed.stderr) is bytes
    )


def _command_bytes(
    arguments: list[str],
    *,
    cwd: Path | None = None,
    stdin: bytes | None = None,
    pass_fds: tuple[int, ...] = (),
) -> bytes:
    try:
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            arguments.copy(),
            cwd=cwd,
            input=stdin,
            check=False,
            capture_output=True,
            shell=False,
            timeout=RPM_TOOL_TIMEOUT_SECONDS,
            pass_fds=pass_fds,
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        sp.SubprocessError,
    ) as error:
        # A foreign exception subclass may execute arbitrary formatting hooks.
        detail = (
            str(error)
            if any(
                type(error) is kind
                for kind in (OSError, ValueError, TypeError, RuntimeError)
            )
            else _native_error_name(error)
        )
        raise LlvmDevelopmentProvisionError(
            f"failed to execute LLVM RPM tool {arguments[0]}: {detail}"
        ) from error
    if not _native_rpm_process_receipt(completed, arguments):
        _fail(f"invalid LLVM RPM tool process receipt: {arguments[0]}")
    if completed.returncode != 0:
        detail = completed.stderr.decode("utf-8", errors="replace").strip()
        _fail(f"LLVM RPM tool failed: {arguments[0]}: {detail}")
    if completed.stderr:
        _fail(f"LLVM RPM tool emitted diagnostics: {arguments[0]}")
    return completed.stdout


def _open_rpm_source(rpm: Path) -> int:
    """Open a staged RPM through its original physical parent.

    Returns:
        An owned native descriptor for the staged RPM.

    Raises:
        LlvmDevelopmentProvisionError: If the source cannot be pinned.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        descriptor = _open_staging_file(rpm, flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "LLVM RPM source descriptor open failed"
        raise LlvmDevelopmentProvisionError(detail) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("LLVM RPM source descriptor must be native")
    return descriptor


def _decode_rpm_source(rpm: Path, descriptor: int, expected: bytes) -> bytes:
    """Decode original and byte-exact staged RPM descriptor.

    Returns:
        The decoded CPIO payload.

    Raises:
        LlvmDevelopmentProvisionError: If the original source drifted.

    """
    try:
        opened = os.fstat(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "LLVM RPM source descriptor verification failed"
        raise LlvmDevelopmentProvisionError(detail) from error
    _verify_staging_readback(rpm, descriptor, expected, opened=opened)
    payload = _command_bytes(
        ["rpm2cpio", f"/proc/self/fd/{descriptor}"],
        pass_fds=(descriptor,),
    )
    _verify_staging_readback(rpm, descriptor, expected, opened=opened)
    return payload


def _close_rpm_source(descriptor: int) -> None:
    """Close the pinned RPM source without leaking raw host failures.

    Raises:
        LlvmDevelopmentProvisionError: If descriptor close fails.

    """
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "LLVM RPM source descriptor close failed"
        raise LlvmDevelopmentProvisionError(detail) from error


def _cpio_payload(rpm: Path, expected: bytes) -> bytes:
    """Decode verified RPM bytes through the original staged file inode.

    Returns:
        Decoded CPIO bytes from the exact pinned RPM input.

    """
    if type(expected) is not bytes:
        _fail("LLVM RPM source requires native bytes")
    if os.name != POSIX_OS_NAME:
        return _command_bytes(["rpm2cpio", str(rpm)])
    descriptor = _open_rpm_source(rpm)
    try:
        payload = _decode_rpm_source(rpm, descriptor, expected)
    finally:
        _close_rpm_source(descriptor)
    return payload


def _cpio_members(payload: bytes) -> tuple[str, ...]:
    # GNU CPIO's --null makes listing unambiguous for embedded newlines.
    listing = _command_bytes(
        ["cpio", "-it", "--quiet", "--null"], stdin=payload
    )
    if not listing:
        _fail("LLVM RPM payload contains no CPIO members")
    if not listing.endswith(b"\0"):
        _fail("LLVM RPM CPIO listing is missing its NUL terminator")
    try:
        members = tuple(listing[:-1].decode("utf-8").split("\0"))
    except UnicodeDecodeError as error:
        _fail(f"LLVM RPM CPIO member names are not UTF-8: {error}")
    validate_rpm_members(members)
    return members


def _native_header_children(
    directory: Path,
) -> tuple[list[str], set[str], set[str]]:
    # Keep native enumeration independent of Path.walk. Both inventories
    # must agree even if either omits physical children.
    names = os.listdir(directory)
    if type(names) is not list or any(type(name) is not str for name in names):
        _fail("LLVM RPM include walk requires native directory names")
    folders: set[str] = set()
    files: set[str] = set()
    for name in names:
        status = (directory / name).lstat()
        if type(status) is not os.stat_result:
            _fail(
                "LLVM RPM include walk requires native physical member status"
            )
        if _native_directory_status(status):
            folders.add(name)
        else:
            files.add(name)
    return names, folders, files


def _scan_header_children(
    directory: Path,
) -> tuple[list[str], set[str], set[str]]:
    try:
        return _native_header_children(directory)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM include walk physical scan failed"
        ) from error


def _require_walk_entry_types(
    root: Path, directory: Path, *, folders: list[str], files: list[str]
) -> None:
    if (
        type(directory) is not type(root)
        or type(folders) is not list
        or type(files) is not list
    ):
        _fail("LLVM RPM include walk inventory mismatch")


def _require_walk_inventory(
    walked: tuple[list[str], list[str]],
    physical: tuple[list[str], set[str], set[str]],
) -> None:
    folders, files = walked
    physical_names, physical_folders, physical_files = physical
    if len(physical_names) != len(physical_folders | physical_files):
        _fail("LLVM RPM include walk inventory mismatch")
    if physical_folders != set(folders) or physical_files != set(files):
        _fail("LLVM RPM include walk inventory mismatch")
    if len(folders) != len(physical_folders) or len(files) != len(
        physical_files
    ):
        _fail("LLVM RPM include walk inventory mismatch")


def _physical_header_walk(
    root: Path,
) -> Iterator[tuple[Path, list[str], list[str]]]:
    """Crosscheck every walked child and visited directory against native names.

    Yields:
        The directory path and its native folder and file names.

    """
    expected_directories = {root}
    visited: set[Path] = set()

    def fail_scan(error: OSError) -> Never:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM include walk scan failed"
        ) from error

    for directory, folders, files in root.walk(on_error=fail_scan):
        _require_walk_entry_types(root, directory, folders=folders, files=files)
        if (
            directory not in expected_directories
            or directory in visited
            or any(type(name) is not str for name in (*folders, *files))
        ):
            _fail("LLVM RPM include walk inventory mismatch")
        physical = _scan_header_children(directory)
        _require_walk_inventory((folders, files), physical)
        visited.add(directory)
        expected_directories.update(directory / name for name in physical[1])
        yield directory, folders, files
    if visited != expected_directories:
        _fail("LLVM RPM include walk skipped physical directories")


def _require_physical_include_member(
    candidate: Path, *, require_single_link: bool
) -> None:
    linked = _preflight_path_status(candidate, candidate.is_symlink, "staging")
    junction = _preflight_path_status(
        candidate, candidate.is_junction, "staging"
    )
    if linked or junction:
        _fail(
            f"LLVM RPM include tree contains a symlink or junction: {candidate}"
        )
    try:
        physical = candidate.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM RPM include tree physical member status failed: {candidate}"
        ) from error
    if not (
        _native_regular_status(physical) or _native_directory_status(physical)
    ):
        _fail(f"LLVM RPM include tree requires physical member: {candidate}")
    if (
        require_single_link
        and _native_regular_status(physical)
        and physical.st_nlink != 1
    ):
        _fail(f"LLVM staged header has an external hardlink: {candidate}")


def _reject_include_symlinks(
    include_root: Path, *, require_single_link: bool = False
) -> None:
    """Reject redirected includes and externally writable staged files."""
    _require_physical_directories(include_root, "staging")
    if not _preflight_path_status(include_root, include_root.is_dir, "staging"):
        _fail(f"LLVM RPM include root is not a directory: {include_root}")
    for directory, folders, files in _physical_header_walk(include_root):
        _require_physical_directories(directory, "staging")
        for name in (*folders, *files):
            _require_physical_include_member(
                directory / name, require_single_link=require_single_link
            )


def _close_staging_parent(
    path: Path, parent_descriptor: int, descriptor: int | None
) -> None:
    try:
        os.close(parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        if type(descriptor) is int and descriptor >= 0:
            with suppress(OSError):
                os.close(descriptor)
        raise LlvmDevelopmentProvisionError(
            "LLVM development staging parent descriptor close failed: "
            + path.name
        ) from error


def _open_staging_file(path: Path, flags: int) -> int:
    """Create a stage relative to its original physical parent on POSIX.

    Returns:
        The opened file descriptor, owned by the caller.

    """
    if os.name != POSIX_OS_NAME:
        return os.open(path, flags, 0o600)
    parent_descriptor = _open_physical_publication_parent(path, "staging")
    descriptor: int | None = None
    try:
        descriptor = os.open(path.name, flags, 0o600, dir_fd=parent_descriptor)
        return descriptor
    finally:
        _close_staging_parent(path, parent_descriptor, descriptor)


def _require_new_staging_file(path: Path, content: bytes) -> None:
    if type(content) is not bytes:
        _fail(f"LLVM development staging requires native bytes: {path.name}")
    _require_physical_directories(path.parent, "staging")
    linked = _preflight_path_status(path, path.is_symlink, "staging")
    junction = _preflight_path_status(path, path.is_junction, "staging")
    if linked or junction:
        _fail(f"LLVM development staging file must not redirect: {path.name}")
    if _preflight_path_status(path, path.exists, "staging"):
        _fail(f"LLVM development staging file already exists: {path.name}")


def _create_staging_descriptor(path: Path, content: bytes) -> int:
    _require_new_staging_file(path, content)
    flags = (
        os.O_RDWR
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        descriptor = _open_staging_file(path, flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging file creation failed: {path.name}"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail(
            f"LLVM development staging returned invalid descriptor: {path.name}"
        )
    return descriptor


def _matching_staged_file(
    status: os.stat_result, original: os.stat_result, size: int
) -> bool:
    return status.st_size == size and (status.st_dev, status.st_ino) == (
        original.st_dev,
        original.st_ino,
    )


def _single_link_regular_pair(
    first: os.stat_result, second: os.stat_result
) -> bool:
    if not _native_regular_status(first) or not _native_regular_status(second):
        return False
    return first.st_nlink == 1 and second.st_nlink == 1


def _write_staging_content(
    path: Path, descriptor: int, content: bytes
) -> os.stat_result:
    try:
        opened = os.fstat(descriptor)
        physical = path.lstat()
        if (
            not _single_link_regular_pair(opened, physical)
            or opened.st_size != 0
            or not _matching_staged_file(physical, opened, 0)
        ):
            _fail(f"LLVM development staging descriptor mismatch: {path.name}")
        written = os.write(descriptor, content)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging file write failed: {path.name}"
        ) from error
    if type(written) is not int or written != len(content):
        _fail(f"LLVM development staging write count mismatch: {path.name}")
    return opened


def _write_verified_staging_bytes(path: Path, content: bytes) -> None:
    """Create a new physical staging file exclusively and write exact bytes.

    Raises:
        LlvmDevelopmentProvisionError: Exclusive file creation, write, or close
            fails.

    """
    descriptor = _create_staging_descriptor(path, content)
    try:
        opened = _write_staging_content(path, descriptor, content)
        _verify_staging_readback(path, descriptor, content, opened=opened)
    finally:
        try:
            os.close(descriptor)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                f"LLVM development staging file close failed: {path.name}"
            ) from error


def _read_exact_staging_content(
    path: Path, descriptor: int, content: bytes
) -> None:
    offset = os.lseek(descriptor, 0, os.SEEK_SET)
    if type(offset) is not int or offset != 0:
        _fail(f"LLVM development staging content mismatch: {path.name}")
    for start in range(0, len(content), 1024 * 1024):
        expected = content[start : start + 1024 * 1024]
        observed = os.read(descriptor, len(expected))
        if type(observed) is not bytes or observed != expected:
            _fail(f"LLVM development staging content mismatch: {path.name}")
    tail = os.read(descriptor, 1)
    if type(tail) is not bytes or tail:
        _fail(f"LLVM development staging content mismatch: {path.name}")


def _verify_staging_readback(
    path: Path,
    descriptor: int,
    content: bytes,
    *,
    opened: os.stat_result,
) -> None:
    """Check staged bytes and ownership through the original write descriptor.

    Raises:
        LlvmDevelopmentProvisionError: Readback of the staged file fails.

    """
    try:
        _read_exact_staging_content(path, descriptor, content)
        after_opened = os.fstat(descriptor)
        after_physical = path.lstat()
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging file readback failed: {path.name}"
        ) from error
    if (
        not _single_link_regular_pair(after_opened, after_physical)
        or not _matching_staged_file(after_opened, opened, len(content))
        or not _matching_staged_file(after_physical, opened, len(content))
    ):
        _fail(f"LLVM development staging content mismatch: {path.name}")


def _extract_cpio_headers(payload: bytes, package_staging: Path) -> None:
    """Run CPIO in the original physical package directory, not its alias."""
    command = [
        "cpio",
        "-idm",
        "--quiet",
        "--no-absolute-filenames",
        CPIO_INCLUDE_PATTERN,
        CPIO_DOTTED_INCLUDE_PATTERN,
    ]
    if os.name != POSIX_OS_NAME:
        result = _command_bytes(command, cwd=package_staging, stdin=payload)
        if result:
            _fail("LLVM RPM CPIO extraction returned unexpected stdout")
        return
    # The POSIX provider is Linux-only. /proc/self/fd remains bound to the
    # opened directory even if an ancestor is exchanged before child chdir.
    parent = _open_physical_publication_parent(
        package_staging / ".cpio-stage", "staging"
    )
    try:
        result = _command_bytes(
            command,
            cwd=Path(f"/proc/self/fd/{parent}"),
            stdin=payload,
            pass_fds=(parent,),
        )
        if result:
            _fail("LLVM RPM CPIO extraction returned unexpected stdout")
    finally:
        _close_physical_parent(parent, "CPIO")


def _admit_overlay_header(path: Path) -> os.stat_result:
    admitted = path.lstat()
    if not _native_regular_status(admitted):
        _fail("LLVM RPM overlay source requires a physical regular header")
    if admitted.st_nlink != 1:
        _fail("LLVM RPM overlay source header has an external hardlink")
    if not 0 <= admitted.st_size <= MAX_RPM_DOWNLOAD_BYTES:
        _fail("LLVM RPM header exceeds bounded native extraction size")
    return admitted


def _read_physical_header_bytes(path: Path) -> bytes:
    """Read bounded exact header bytes from a pinned nonblocking descriptor.

    Returns:
        The bounded byte content of the admitted physical header.

    Raises:
        LlvmDevelopmentProvisionError: Reading a physical header fails.

    """
    try:
        admitted = _admit_overlay_header(path)
        chunks: list[bytes] = []
        _ = _physical_header_digest(path, admitted, chunks=chunks)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM overlay physical header read failed"
        ) from error
    return b"".join(chunks)


def _same_header_bytes(source: Path, destination: Path) -> bool:
    """Compare byte-exact physically pinned source and destination headers.

    Returns:
        Whether the two admitted headers contain identical bytes.

    """
    return _read_physical_header_bytes(source) == _read_physical_header_bytes(
        destination
    )


def _copy_header_no_replace(source: str, destination: str) -> str:
    """Keep an existing header immutable and create new ones exclusively.

    Returns:
        The destination spelling after exclusive copy or verified reuse.

    """
    target = Path(destination)
    if _preflight_path_status(
        target, target.is_symlink, "staging"
    ) or _preflight_path_status(target, target.is_junction, "staging"):
        _fail("LLVM RPM overlay has conflicting header bytes")
    if _preflight_path_status(target, target.exists, "staging"):
        if not _direct_regular(target) or not _same_header_bytes(
            Path(source), target
        ):
            _fail("LLVM RPM overlay has conflicting header bytes")
    else:
        content = _read_physical_header_bytes(Path(source))
        _write_verified_staging_bytes(target, content)
    return destination


def _physical_header_identity(status: os.stat_result) -> tuple[int, ...]:
    """Exclude read-mutated atime while preserving all header identity guards.

    Returns:
        The device, inode, link count, size, mode, and mutation timestamps.

    """
    return (
        status.st_dev,
        status.st_ino,
        status.st_nlink,
        status.st_size,
        status.st_mode,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _native_header_chunk(descriptor: int) -> bytes:
    chunk = os.read(descriptor, 1024 * 1024)
    if type(chunk) is not bytes:
        _fail("LLVM RPM header receipt requires native bytes")
    return chunk


def _read_header_content(
    descriptor: int,
    expected_size: int,
    update: Callable[[bytes], None],
    *,
    chunks: list[bytes] | None,
) -> int:
    read_bytes = 0
    while True:
        chunk = _native_header_chunk(descriptor)
        if not chunk:
            break
        read_bytes += len(chunk)
        if read_bytes > expected_size:
            _fail("LLVM RPM header receipt content grew during read")
        update(chunk)
        if chunks is not None:
            chunks.append(chunk)
    return read_bytes


def _require_unchanged_header(
    path: Path,
    descriptor: int,
    admitted: os.stat_result,
    *,
    read_bytes: int,
) -> None:
    after = os.fstat(descriptor)
    named = path.lstat()
    if not _native_regular_status(after) or not _native_regular_status(named):
        _fail("LLVM RPM header receipt identity changed during read")
    identity = _physical_header_identity(admitted)
    if (
        read_bytes != admitted.st_size
        or _physical_header_identity(after) != identity
        or _physical_header_identity(named) != identity
    ):
        _fail("LLVM RPM header receipt identity changed during read")


def _physical_header_digest(
    path: Path,
    admitted: os.stat_result,
    *,
    chunks: list[bytes] | None = None,
    expected_links: int = 1,
) -> bytes:
    """Hash one pinned physical header without opening a late FIFO or symlink.

    Returns:
        Digest bytes for the admitted physical header.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if type(descriptor) is not int or descriptor < 0:
        _fail("LLVM RPM header receipt requires native file descriptor")

    try:
        opened = os.fstat(descriptor)
        if (
            not _native_regular_status(opened)
            or opened.st_nlink != expected_links
            or _physical_header_identity(opened)
            != _physical_header_identity(admitted)
        ):
            _fail("LLVM RPM header receipt descriptor identity changed")
        digest = hashlib.sha256()
        read_bytes = _read_header_content(
            descriptor, admitted.st_size, digest.update, chunks=chunks
        )
        _require_unchanged_header(
            path, descriptor, admitted, read_bytes=read_bytes
        )
        return digest.digest()
    finally:
        os.close(descriptor)


def _header_member_receipt(
    member: Path,
) -> tuple[str, bytes | None, int, int]:
    physical = member.lstat()
    if not (
        _native_regular_status(physical) or _native_directory_status(physical)
    ):
        _fail("LLVM RPM header overlay copy receipt has nonphysical member")
    digest: bytes | None = None
    kind = "directory"
    if _native_regular_status(physical):
        if physical.st_nlink != 1 or not _direct_regular(member):
            _fail("LLVM RPM header overlay copy receipt has linked member")
        kind = "file"
        digest = _physical_header_digest(member, physical)
    return kind, digest, physical.st_dev, physical.st_ino


def _checked_header_member_receipt(
    member: Path,
) -> tuple[str, bytes | None, int, int]:
    try:
        return _header_member_receipt(member)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM header overlay copy receipt failed"
        ) from error


def _header_tree_receipt(
    root: Path,
) -> dict[Path, tuple[str, bytes | None, int, int]]:
    """Snapshot physical header members and their exact content identities.

    Returns:
        Physical member paths and their kind, digest, and identity receipts.

    """
    _require_physical_directories(root.parent, "staging")
    if _preflight_path_status(
        root, root.is_symlink, "staging"
    ) or _preflight_path_status(root, root.is_junction, "staging"):
        _fail("LLVM RPM header overlay copy receipt contains a redirected root")
    if not _preflight_path_status(root, root.exists, "staging"):
        return {}
    _reject_include_symlinks(root, require_single_link=True)
    receipt: dict[Path, tuple[str, bytes | None, int, int]] = {}

    for directory, folders, files in _physical_header_walk(root):
        for name in (*folders, *files):
            member = directory / name
            relative = member.relative_to(root)
            receipt[relative] = _checked_header_member_receipt(member)
    return receipt


type _HeaderTreeReceipt = dict[Path, tuple[str, bytes | None, int, int]]


def _require_compatible_headers(
    source: _HeaderTreeReceipt, destination: _HeaderTreeReceipt
) -> None:
    for relative, incoming in source.items():
        existing = destination.get(relative)
        if existing is not None and existing[:2] != incoming[:2]:
            _fail("LLVM RPM overlay has conflicting header bytes")


def _require_overlay_receipts(
    source_before: _HeaderTreeReceipt,
    destination_before: _HeaderTreeReceipt,
    *,
    source_after: _HeaderTreeReceipt,
    destination_after: _HeaderTreeReceipt,
) -> None:
    if source_after != source_before or not all(
        destination_after.get(relative) == previous
        for relative, previous in destination_before.items()
    ):
        _fail("LLVM RPM header overlay copy receipt mismatch")
    if (
        destination_after.keys()
        != source_before.keys() | destination_before.keys()
    ):
        _fail("LLVM RPM header overlay copy receipt mismatch")
    if any(
        destination_after[relative][:2] != incoming[:2]
        for relative, incoming in source_before.items()
    ):
        _fail("LLVM RPM header overlay copy receipt mismatch")


def _perform_header_overlay(
    include_root: Path, destination_include: Path
) -> None:
    source_before = _header_tree_receipt(include_root)
    destination_before = _header_tree_receipt(destination_include)
    _require_compatible_headers(source_before, destination_before)
    _ = shutil.copytree(
        include_root,
        destination_include,
        dirs_exist_ok=True,
        symlinks=True,
        copy_function=_copy_header_no_replace,
    )
    source_after = _header_tree_receipt(include_root)
    destination_after = _header_tree_receipt(destination_include)
    _require_overlay_receipts(
        source_before,
        destination_before,
        source_after=source_after,
        destination_after=destination_after,
    )


def _copy_rpm_include_tree(
    include_root: Path, destination_include: Path
) -> None:
    """Allow shared headers only when source and destination receipts agree.

    Raises:
        LlvmDevelopmentProvisionError: Header overlay inspection or copy fails.

    """
    try:
        _perform_header_overlay(include_root, destination_include)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "LLVM RPM header overlay copy failed"
        raise LlvmDevelopmentProvisionError(detail) from error


def _listed_hardlink_status(
    header: Path, include_root: Path, listed_members: frozenset[PurePosixPath]
) -> os.stat_result | None:
    physical = header.lstat()
    if not _native_regular_status(physical):
        _fail("LLVM RPM extraction contains a nonphysical header")
    if physical.st_nlink <= 1:
        return None
    member = PurePosixPath("usr/include").joinpath(
        *header.relative_to(include_root).parts
    )
    if member not in listed_members:
        _fail("LLVM RPM extraction contains unlisted hardlink header")
    if not 0 <= physical.st_size <= MAX_RPM_DOWNLOAD_BYTES:
        _fail("LLVM RPM hardlink header exceeds bounded extraction size")
    return physical


def _listed_hardlink_groups(
    include_root: Path, listed_members: frozenset[PurePosixPath]
) -> dict[tuple[int, int], list[Path]]:
    groups: dict[tuple[int, int], list[Path]] = {}
    for directory, _, files in _physical_header_walk(include_root):
        for name in files:
            header = directory / name
            physical = _listed_hardlink_status(
                header, include_root, listed_members
            )
            if physical is not None:
                groups.setdefault(
                    (physical.st_dev, physical.st_ino), []
                ).append(header)
    return groups


def _require_hardlink_status(
    header: Path, identity: tuple[int, int], links: int
) -> os.stat_result:
    status = header.lstat()
    if (
        not _native_regular_status(status)
        or (status.st_dev, status.st_ino) != identity
        or status.st_nlink != links
    ):
        _fail("LLVM RPM hardlink group changed during detachment")
    return status


def _detach_header_link(
    header: Path, admitted: os.stat_result, detached: Path
) -> None:
    chunks: list[bytes] = []
    _ = _physical_header_digest(
        header,
        admitted,
        chunks=chunks,
        expected_links=admitted.st_nlink,
    )
    _write_verified_staging_bytes(detached, b"".join(chunks))
    if _physical_header_identity(header.lstat()) != _physical_header_identity(
        admitted
    ):
        _fail("LLVM RPM hardlink group changed during detachment")
    try:
        _ = Path(detached).replace(header)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM hardlink header detachment failed"
        ) from error


def _detach_hardlink_group(
    include_root: Path,
    identity: tuple[int, int],
    headers: list[Path],
    *,
    serial: int,
) -> int:
    # Every link must be one of the inventoried, extracted headers. A link
    # to any unexamined path (even another path in the package) rejects.
    if any(
        (status := header.lstat()).st_nlink != len(headers)
        or (status.st_dev, status.st_ino) != identity
        for header in headers
    ):
        _fail("LLVM RPM header has an external hardlink")
    for offset, header in enumerate(headers[:-1]):
        admitted = _require_hardlink_status(
            header, identity, len(headers) - offset
        )
        detached = (
            include_root.parent.parent / f".cpio-detached-header-{serial}"
        )
        serial += 1
        _detach_header_link(header, admitted, detached)
    _ = _require_hardlink_status(headers[-1], identity, 1)
    return serial


def _detach_listed_cpio_hardlinks(
    include_root: Path, listed_members: frozenset[PurePosixPath]
) -> None:
    """Isolate archive-internal hardlinks before the single-link overlay gate.

    CPIO preserves linked header inodes. A complete, listed group can be
    materialized into independent staged files; a missing alias can point
    outside extraction and must instead fail closed.

    """
    _reject_include_symlinks(include_root)
    groups = _listed_hardlink_groups(include_root, listed_members)
    serial = 0
    for identity, headers in groups.items():
        serial = _detach_hardlink_group(
            include_root, identity, headers, serial=serial
        )
    _reject_include_symlinks(include_root, require_single_link=True)


def _listed_header_ancestors(
    listed_members: frozenset[PurePosixPath], include_prefix: PurePosixPath
) -> set[PurePosixPath]:
    allowed = set(listed_members)
    for member in listed_members:
        for parent in member.parents:
            if parent == include_prefix:
                break
            if parent.is_relative_to(include_prefix):
                allowed.add(parent)
    return allowed


def _require_listed_extracted_headers(
    include_root: Path, listed_members: frozenset[PurePosixPath]
) -> None:
    """Admit listed CPIO members plus their implicit parent directories."""
    include_prefix = PurePosixPath("usr/include")
    allowed = _listed_header_ancestors(listed_members, include_prefix)
    observed = {
        include_prefix.joinpath(*relative.parts)
        for relative in _header_tree_receipt(include_root)
    }
    if not observed.issubset(allowed):
        missing_listing = min(observed - allowed)
        _fail(
            "LLVM RPM extraction contains unlisted header member: "
            + str(missing_listing)
        )
    listed_includes = {
        member
        for member in listed_members
        if member.is_relative_to(include_prefix) and member != include_prefix
    }
    if not listed_includes.issubset(observed):
        missing_extraction = min(listed_includes - observed)
        _fail(
            "LLVM RPM extraction is missing listed header member: "
            + str(missing_extraction)
        )


def _create_package_stage(package_staging: Path) -> None:
    if os.name != POSIX_OS_NAME:
        try:
            package_staging.mkdir(parents=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development package stage creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(
            package_staging, "staging", create=True
        )
        try:
            try:
                os.mkdir(package_staging.name, dir_fd=parent_descriptor)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development package stage creation failed"
                ) from error
        finally:
            _close_physical_parent(parent_descriptor, "package")


def _decode_package_members(
    data: bytes,
    asset: tidy_toolchain.DevelopmentAsset,
    package_staging: Path,
    *,
    require_owned_package: Callable[[], None],
) -> frozenset[PurePosixPath]:
    rpm_path = package_staging / asset.name
    _write_verified_staging_bytes(rpm_path, data)
    payload = _cpio_payload(rpm_path, data)
    require_owned_package()
    listed_members = frozenset(
        _safe_member_path(member) for member in _cpio_members(payload)
    )
    require_owned_package()
    _extract_cpio_headers(payload, package_staging)
    require_owned_package()
    return listed_members


def _overlay_package_members(
    package_staging: Path,
    destination: Path,
    asset: tidy_toolchain.DevelopmentAsset,
    *,
    listed_members: frozenset[PurePosixPath],
) -> None:
    include_root = package_staging / "usr/include"
    if not _preflight_path_status(include_root, include_root.is_dir, "staging"):
        _fail(f"LLVM development package has no /usr/include: {asset.name}")
    _detach_listed_cpio_hardlinks(include_root, listed_members)
    _require_listed_extracted_headers(include_root, listed_members)
    destination_include = destination / "include"
    _require_physical_directories(destination_include, "staging")
    if _preflight_path_status(
        destination_include, destination_include.is_dir, "staging"
    ):
        _reject_include_symlinks(destination_include, require_single_link=True)
    _copy_rpm_include_tree(include_root, destination_include)
    _reject_include_symlinks(include_root, require_single_link=True)
    _require_listed_extracted_headers(include_root, listed_members)


def _extract_rpm_headers(
    data: bytes,
    asset: tidy_toolchain.DevelopmentAsset,
    destination: Path,
    *,
    staging: Path,
) -> None:
    verify_development_asset(data, asset)
    _require_physical_directories(staging, "staging")
    package_staging = staging / asset.name.removesuffix(RPM_SUFFIX)
    _create_package_stage(package_staging)
    parent_identity = _staging_directory_identity(staging)
    package_identity = _staging_directory_identity(package_staging)

    def require_owned_package() -> None:
        _assert_owned_staged_child(staging, parent_identity)
        _assert_owned_staged_child(package_staging, package_identity)
        _require_physical_directories(package_staging, "staging")

    require_owned_package()
    try:
        listed_members = _decode_package_members(
            data,
            asset,
            package_staging,
            require_owned_package=require_owned_package,
        )
        _overlay_package_members(
            package_staging, destination, asset, listed_members=listed_members
        )
    finally:
        require_owned_package()
    try:
        shutil.rmtree(package_staging)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM development package stage cleanup failed"
        ) from error


def _require_asset_filename(name: str) -> None:
    # A pathname basename alone does not reject URL query, fragment, encoded
    # separator, or control characters in a tracked RPM asset name.
    if (
        type(name) is not str
        or not name.isascii()
        or any(
            not (character.isalnum() or character in RPM_FILENAME_PUNCTUATION)
            for character in name
        )
    ):
        _fail("LLVM development asset name must be one RPM filename")
    native = Path(name)
    windows = PureWindowsPath(name)
    if (
        native.name != name
        or windows.name != name
        or bool(windows.drive or windows.root)
    ):
        _fail("LLVM development asset name must be one RPM filename")
    if not name.endswith(RPM_SUFFIX):
        _fail("LLVM development asset name must be one RPM filename")


def _asset_url(
    identity: tidy_toolchain.ToolchainIdentity,
    asset: tidy_toolchain.DevelopmentAsset,
) -> str:
    if identity.platform_id != tidy_toolchain.LINUX_PLATFORM:
        _fail("LLVM development RPM provider supports only linux-x86_64")
    if identity.development_provider != LINUX_DEVELOPMENT_PROVIDER:
        _fail("LLVM Linux development provider is not the reviewed Fedora set")
    _require_asset_filename(asset.name)
    package_bucket = asset.name[0].lower()
    if not package_bucket.isascii() or not package_bucket.isalpha():
        _fail("LLVM development asset name has no Fedora package bucket")
    return FEDORA_UPDATES_PACKAGE_BASE + package_bucket + "/" + asset.name


def _download_asset(url: str, *, expected_size_bytes: int) -> bytes:
    """Bound HTTP response memory to the pinned RPM size plus one byte.

    Returns:
        The bounded response bytes for the pinned asset.

    Raises:
        LlvmDevelopmentProvisionError: Downloading the pinned RPM fails.

    """
    if (
        type(expected_size_bytes) is not int
        or not 0 < expected_size_bytes <= MAX_RPM_DOWNLOAD_BYTES
    ):
        _fail("invalid pinned LLVM development package download size")
    request = urllib.request.Request(  # ruff: ignore[suspicious-url-open-usage]
        url,
        headers={"User-Agent": "malbolge-bootstrap/1"},
    )
    try:
        response = cast(
            "BinaryIO",
            urllib.request.urlopen(  # ruff: ignore[suspicious-url-open-usage]
                request,
                timeout=120,
            ),
        )
        with response:
            data = response.read(expected_size_bytes + 1)
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        urllib.error.URLError,
        http.client.HTTPException,
    ) as error:
        detail = (
            str(error)
            if any(
                type(error) is kind
                for kind in (OSError, ValueError, TypeError, RuntimeError)
            )
            else _native_error_name(error)
        )
        raise LlvmDevelopmentProvisionError(
            f"cannot download pinned LLVM development package: {detail}"
        ) from error
    if type(data) is not bytes:
        _fail("invalid LLVM development package download receipt")
    if len(data) > expected_size_bytes:
        _fail("LLVM development package download exceeds pinned size")
    return data


def _marker_bytes(identity: tidy_toolchain.ToolchainIdentity) -> bytes:
    document = {
        "schema_version": LLVM_DEVELOPMENT_MARKER_SCHEMA,
        "llvm_version": identity.llvm_version,
        "platform": identity.platform_id,
        "provider": identity.development_provider,
        "assets": [
            {
                "name": asset.name,
                "sha256": asset.sha256,
                "size": asset.size_bytes,
            }
            for asset in identity.development_assets
        ],
    }
    try:
        # Public json.dumps resolves a replaceable JSONEncoder at call time.
        source_text = _NATIVE_JSON_ENCODER(
            sort_keys=True,
            separators=(",", ":"),
        ).encode(document)
        observed = json.dumps(document, sort_keys=True, separators=(",", ":"))
    except Exception as error:
        message = (
            f"completion marker JSON writer failed: {type(error).__name__}"
        )
        raise LlvmDevelopmentProvisionError(message) from error
    if (
        type(source_text) is not str
        or type(observed) is not str
        or observed != source_text
    ):
        _fail("completion marker JSON writer disagrees with source")
    return (source_text + "\n").encode("utf-8")


def _native_regular_status(value: object) -> bool:
    """Accept only an exact native regular-file stat with a bounded mode.

    Returns:
        Whether metadata identifies a native bounded regular-file mode.

    """
    if type(value) is not os.stat_result:
        return False
    mode = value.st_mode
    return (
        type(mode) is int
        and 0 <= mode <= MAX_NATIVE_FILE_MODE
        and S_ISREG(mode)
    )


def _native_directory_status(value: object) -> bool:
    """Require a native physical directory lstat, never a path predicate alone.

    Returns:
        Whether metadata identifies a native bounded directory mode.

    """
    if type(value) is not os.stat_result:
        return False
    mode = value.st_mode
    return (
        type(mode) is int
        and 0 <= mode <= MAX_NATIVE_FILE_MODE
        and S_ISDIR(mode)
    )


def _unlinked_component(path: Path) -> bool:
    """Require native symlink and junction decisions for one path component.

    Returns:
        Whether both native link checks exclude redirection.

    """
    linked = path.is_symlink()
    junction = path.is_junction()
    return (
        type(linked) is bool
        and type(junction) is bool
        and not linked
        and not junction
    )


def _direct_regular(path: Path) -> bool:
    """Check physical regular-file readiness without following links.

    Returns:
        True only for an unlinked leaf with nonredirecting ancestors.

    """
    try:
        if not _unlinked_component(path):
            return False
        physical = path.lstat()
        return (
            _native_regular_status(physical)
            and physical.st_nlink == 1
            and all(
                _unlinked_component(parent)
                and _native_directory_status(parent.lstat())
                for parent in path.parents
            )
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _marker_identity(status: os.stat_result) -> tuple[int, ...]:
    """Capture the exact marker inode and mutation-sensitive metadata.

    Returns:
        Device, inode, link count, size, and modification metadata.

    """
    return (
        status.st_dev,
        status.st_ino,
        status.st_nlink,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _marker_stream_identity(
    stream: BinaryIO, descriptor: int
) -> tuple[int, ...] | None:
    observed_fd = stream.fileno()
    if type(observed_fd) is not int or observed_fd != descriptor:
        return None
    status = os.fstat(observed_fd)
    if not _native_regular_status(status) or status.st_nlink != 1:
        return None
    return _marker_identity(status)


def _marker_stream_snapshot(
    stream: BinaryIO, descriptor: int, expected_size: int
) -> tuple[tuple[int, ...], bytes, tuple[int, ...]] | None:
    if (
        type(stream) is not io.BufferedReader
        or (before := _marker_stream_identity(stream, descriptor)) is None
    ):
        return None
    contents = stream.read(expected_size + 1)
    if type(contents) is not bytes:
        return None
    after = _marker_stream_identity(stream, descriptor)
    return (before, contents, after) if after is not None else None


def _marker_descriptor_matches(
    path: Path,
    identity: tuple[int, ...],
    expected: bytes,
) -> bool:
    """Read only the exact expected marker length from one stable inode.

    Returns:
        True only when the opened descriptor yields unchanged pinned bytes.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if type(descriptor) is not int or descriptor < 0:
        return False
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        with suppress(OSError):
            os.close(descriptor)
        raise
    with stream:
        observed = _marker_stream_snapshot(stream, descriptor, len(expected))
    return observed == (identity, expected, identity)


def _physical_marker_matches(marker: Path, expected: bytes) -> bool:
    initial = marker.lstat()
    if not _native_regular_status(initial) or initial.st_nlink != 1:
        return False
    admitted = _marker_identity(initial)
    if (
        initial.st_size != len(expected)
        or not _marker_descriptor_matches(marker, admitted, expected)
        or not _direct_regular(marker)
    ):
        return False
    final = marker.lstat()
    return _native_regular_status(final) and _marker_identity(final) == admitted


def _exact_marker_matches(marker: Path, expected: bytes) -> bool:
    """Compare a bounded, nonblocking marker snapshot to pinned identity.

    Returns:
        True only for a stable exact byte match from one physical marker.

    """
    if not _direct_regular(marker):
        return False
    try:
        return _physical_marker_matches(marker, expected)
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _physical_development_tree_matches(root: Path) -> bool:
    try:
        _reject_include_symlinks(root, require_single_link=True)
    except (
        LlvmDevelopmentProvisionError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ):
        return False
    return True


def development_root_matches(
    identity: tidy_toolchain.ToolchainIdentity,
) -> bool:
    """Check whether local development state matches exact tracked identity.

    Returns:
        True for the exact marker, required files, and physical member tree.

    """
    marker = identity.development_root / LLVM_DEVELOPMENT_MARKER
    return (
        _exact_marker_matches(marker, _marker_bytes(identity))
        and all(
            _direct_regular(identity.development_root / relative)
            for relative in identity.required_development_files
        )
        and _physical_development_tree_matches(identity.development_root)
    )


def _preflight_path_status(
    path: Path,
    observation: Callable[[], bool],
    label: str,
) -> bool:
    """Require an exact native path decision before provisioning writes.

    Returns:
        The admitted native path predicate result.

    Raises:
        LlvmDevelopmentProvisionError: The path cannot be inspected.

    """
    try:
        observed = observation()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = (
            str(error)
            if any(
                type(error) is kind
                for kind in (OSError, ValueError, TypeError, RuntimeError)
            )
            else _native_error_name(error)
        )
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} path status failed: {path}: {detail}"
        ) from error
    if type(observed) is not bool:
        _fail(f"LLVM development {label} path has invalid status: {path}")
    return observed


def _physical_directory_presence(component: Path, label: str) -> bool:
    linked = _preflight_path_status(component, component.is_symlink, label)
    junction = _preflight_path_status(component, component.is_junction, label)
    if linked or junction:
        _fail(f"LLVM development {label} path must not redirect: {component}")
    exists = _preflight_path_status(component, component.exists, label)
    if exists and not _preflight_path_status(
        component, component.is_dir, label
    ):
        _fail(f"LLVM {label} path must be a directory: {component}")
    return exists


def _require_physical_directory(component: Path, label: str) -> None:
    exists = _physical_directory_presence(component, label)
    try:
        physical = component.lstat()
    except FileNotFoundError as error:
        if type(error) is FileNotFoundError and not exists:
            return
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} physical directory status failed: "
            + str(component)
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} physical directory status failed: "
            + str(component)
        ) from error
    if not exists or not _native_directory_status(physical):
        _fail(
            f"LLVM development {label} requires physical directory: "
            + str(component)
        )


def _require_physical_directories(path: Path, label: str) -> None:
    """Admit only native physical directory ancestry before mutations."""
    for component in (path, *path.parents):
        _require_physical_directory(component, label)


def _require_development_destination(path: Path) -> None:
    """Forbid redirected ancestors or a redirected development root leaf."""
    _require_physical_directories(path.parent, "destination")
    linked = _preflight_path_status(path, path.is_symlink, "destination")
    junction = _preflight_path_status(path, path.is_junction, "destination")
    if linked or junction:
        _fail(f"LLVM development destination must not redirect: {path}")


def _prepare_staging(staging: Path) -> None:
    _require_physical_directories(staging, "staging")
    if _preflight_path_status(staging, staging.exists, "staging"):
        _fail(f"LLVM development staging already exists: {staging}")
    if os.name != POSIX_OS_NAME:
        try:
            staging.mkdir(parents=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development staging creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(
            staging, "staging", create=True
        )
        try:
            try:
                os.mkdir(staging.name, dir_fd=parent_descriptor)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development staging creation failed"
                ) from error
        finally:
            _close_physical_parent(parent_descriptor, "staging")
    _require_physical_directories(staging, "staging")


def _native_directory_coordinates(status: os.stat_result) -> bool:
    return (
        _native_directory_status(status)
        and type(status.st_dev) is int
        and type(status.st_ino) is int
    )


def _staging_directory_identity(staging: Path) -> tuple[int, int]:
    """Snapshot the native directory device and inode before cleanup.

    Returns:
        The device and inode of the physical staging directory.

    Raises:
        LlvmDevelopmentProvisionError: The staging directory cannot be attested.

    """
    try:
        physical = staging.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging ownership check failed: {staging}"
        ) from error
    if (
        not _native_directory_coordinates(physical)
        or physical.st_dev < 0
        or physical.st_ino < 0
    ):
        _fail(f"LLVM development staging requires native ownership: {staging}")
    return physical.st_dev, physical.st_ino


def _assert_owned_staged_child(
    path: Path,
    original: tuple[int, int],
    *,
    missing_ok: bool = False,
) -> None:
    """Keep a substituted child directory out of publication and cleanup.

    Raises:
        LlvmDevelopmentProvisionError: Staging child identity inspection fails.
        _StagingOwnershipChangedError: A staged directory no longer belongs
            to this operation.

    """
    try:
        physical = path.lstat()
    except FileNotFoundError as error:
        if missing_ok:
            return
        raise _StagingOwnershipChangedError(
            f"LLVM development staging child identity changed: {path}"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging child identity check failed: {path}"
        ) from error
    if (
        not _native_directory_status(physical)
        or (physical.st_dev, physical.st_ino) != original
    ):
        raise _StagingOwnershipChangedError(
            f"LLVM development staging child identity changed: {path}"
        )


def _require_native_parent_descriptor(descriptor: int, label: str) -> None:
    if type(descriptor) is not int or descriptor < 0:
        _fail(f"LLVM development {label} parent returned invalid descriptor")


@dataclass(frozen=True, slots=True)
class _PhysicalParentPolicy:
    flags: int
    label: str
    create: bool


def _open_next_physical_parent(
    component: str, descriptor: int, policy: _PhysicalParentPolicy
) -> int:
    try:
        child = os.open(component, policy.flags, dir_fd=descriptor)
    except FileNotFoundError:
        if not policy.create:
            raise
        os.mkdir(component, mode=0o755, dir_fd=descriptor)
        child = os.open(component, policy.flags, dir_fd=descriptor)
    _require_native_parent_descriptor(child, policy.label)
    try:
        os.close(descriptor)
    except OSError, ValueError, TypeError, RuntimeError:
        # The new child is not yet owned by the outer cleanup block.
        with suppress(OSError):
            os.close(child)
        raise
    return child


def _attest_physical_parent(parent: Path, descriptor: int, label: str) -> None:
    opened = os.fstat(descriptor)
    physical = parent.lstat()
    if (
        not _native_directory_coordinates(opened)
        or not _native_directory_coordinates(physical)
        or (opened.st_dev, opened.st_ino) != (physical.st_dev, physical.st_ino)
    ):
        _fail(f"LLVM development {label} parent descriptor does not match")
    _require_physical_directories(parent, label)


def _close_unadmitted_parent(descriptor: int | None, *, admitted: bool) -> None:
    if not admitted and type(descriptor) is int and descriptor >= 0:
        with suppress(OSError):
            os.close(descriptor)


def _open_physical_publication_parent(
    path: Path, label: str, *, create: bool = False
) -> int:
    """Pin every POSIX parent component and attest the final native inode.

    Returns:
        An owned descriptor that the caller must close after publication.

    Raises:
        LlvmDevelopmentProvisionError: Physical parent acquisition fails.

    """
    parent = path.parent.absolute()
    _require_physical_directories(parent, label)
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    policy = _PhysicalParentPolicy(flags, label, create=create)
    descriptor: int | None = None
    admitted = False
    try:
        descriptor = os.open(parent.anchor, flags)
        _require_native_parent_descriptor(descriptor, label)
        for component in parent.parts[1:]:
            descriptor = _open_next_physical_parent(
                component, descriptor, policy
            )
        _attest_physical_parent(parent, descriptor, label)
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} physical parent descriptor failed"
        ) from error
    else:
        admitted = True
        return descriptor
    finally:
        _close_unadmitted_parent(descriptor, admitted=admitted)


def _close_physical_parent(descriptor: int, label: str) -> None:
    """Close an owned parent handle without exposing untyped host faults.

    Raises:
        LlvmDevelopmentProvisionError: Closing the physical parent fails.

    """
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} parent descriptor close failed"
        ) from error


def _rename_linux_development_no_replace(
    source: str, destination: str, *, src_dir_fd: int, dst_dir_fd: int
) -> None:
    """Publish through pinned Linux parents without replacing a late occupant.

    Raises:
        LlvmDevelopmentProvisionError: Native no-replace publication is
            unavailable.
        OSError: The native no-replace rename fails.

    """
    try:
        libc = ctypes.CDLL(None, use_errno=True)
        renameat2 = libc.renameat2
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        AttributeError,
    ) as error:
        prefix = "LLVM development publication requires"
        detail = f"{prefix} native Linux no-replace rename"
        raise LlvmDevelopmentProvisionError(detail) from error
    renameat2.argtypes = (
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_uint,
    )
    renameat2.restype = ctypes.c_int
    result = cast(
        "object",
        renameat2(
            src_dir_fd,
            os.fsencode(source),
            dst_dir_fd,
            os.fsencode(destination),
            1,
        ),
    )
    if type(result) is not int:
        _fail("LLVM development publication rename receipt must be native")
    if result != 0:
        error_number = ctypes.get_errno()
        if error_number == errno.EEXIST:
            prefix = "LLVM development destination became occupied"
            _fail(f"{prefix} during publication")
        raise OSError(error_number, "LLVM development no-replace rename failed")


def _attest_staged_development(
    staged_root: Path,
    headers: dict[Path, tuple[str, bytes | None, int, int]],
    marker: bytes,
) -> None:
    """Reject changed staged member bytes or marker before the final rename."""
    if _header_tree_receipt(staged_root / "include") != headers:
        _fail("LLVM development staged headers changed before publication")
    if not _exact_marker_matches(staged_root / LLVM_DEVELOPMENT_MARKER, marker):
        _fail("LLVM development staged marker changed before publication")


@dataclass(frozen=True, slots=True)
class _DevelopmentPublication:
    staged_root: Path
    destination: Path
    child_identity: tuple[int, int]
    attest: Callable[[], None]


def _directory_has_identity(
    status: os.stat_result, identity: tuple[int, int]
) -> bool:
    return (
        _native_directory_status(status)
        and (status.st_dev, status.st_ino) == identity
    )


def _require_absent_publication_leaf(
    destination: Path, target_parent: int
) -> None:
    try:
        _ = os.stat(
            destination.name,
            dir_fd=target_parent,
            follow_symlinks=False,
        )
    except FileNotFoundError:
        return
    _fail("LLVM development destination became occupied before publication")


def _publish_at_physical_parents(
    publication: _DevelopmentPublication, source_parent: int, target_parent: int
) -> None:
    staged_root = publication.staged_root
    destination = publication.destination
    child_identity = publication.child_identity
    _assert_owned_staged_child(staged_root, child_identity)
    _require_development_destination(destination)
    source_status = os.stat(
        staged_root.name, dir_fd=source_parent, follow_symlinks=False
    )
    if not _directory_has_identity(source_status, child_identity):
        _fail("LLVM development staging source descriptor changed")
    _require_absent_publication_leaf(destination, target_parent)
    publication.attest()
    _rename_linux_development_no_replace(
        staged_root.name,
        destination.name,
        src_dir_fd=source_parent,
        dst_dir_fd=target_parent,
    )
    published = os.stat(
        destination.name, dir_fd=target_parent, follow_symlinks=False
    )
    if not _directory_has_identity(published, child_identity):
        _fail("LLVM development destination publication identity changed")
    _require_development_destination(destination)
    named = destination.lstat()
    if not _directory_has_identity(named, child_identity):
        _fail("LLVM development destination publication path changed")


def _publish_using_parents(publication: _DevelopmentPublication) -> None:
    source_parent = _open_physical_publication_parent(
        publication.staged_root, "staging"
    )
    try:
        target_parent = _open_physical_publication_parent(
            publication.destination, "destination"
        )
        try:
            _publish_at_physical_parents(
                publication, source_parent, target_parent
            )
        except LlvmDevelopmentProvisionError:
            raise
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development destination publication failed"
            ) from error
        finally:
            _close_physical_parent(target_parent, "destination")
    finally:
        _close_physical_parent(source_parent, "staging")


def _publish_development_root(
    staged_root: Path,
    destination: Path,
    child_identity: tuple[int, int],
    *,
    attest: Callable[[], None],
) -> None:
    """Move only the owned stage through pinned physical POSIX directories.

    Raises:
        LlvmDevelopmentProvisionError: Publication through physical parents
            fails.

    """
    if os.name != POSIX_OS_NAME:
        attest()
        try:
            _ = staged_root.replace(destination)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development destination publication failed"
            ) from error
        return
    _publish_using_parents(
        _DevelopmentPublication(
            staged_root, destination, child_identity, attest
        )
    )


def _stage_development_assets(
    identity: tidy_toolchain.ToolchainIdentity,
    staged_root: Path,
    functions: _ProvisionFunctions,
    *,
    package_staging: Path,
) -> None:
    for asset in identity.development_assets:
        _require_physical_directories(package_staging, "staging")
        url = _asset_url(identity, asset)
        data = (
            functions.download(url)
            if functions.download is not None
            else _download_asset(url, expected_size_bytes=asset.size_bytes)
        )
        _require_physical_directories(package_staging, "staging")
        verify_development_asset(data, asset)
        functions.extract(
            data,
            asset,
            staged_root,
            staging=package_staging,
        )
        _require_physical_directories(package_staging, "staging")
        _require_physical_directories(staged_root, "staging")
    _require_physical_directories(staged_root, "staging")
    missing = tuple(
        relative
        for relative in identity.required_development_files
        if not _direct_regular(staged_root / relative)
    )
    if missing:
        joined = ", ".join(path.as_posix() for path in missing)
        _fail(f"LLVM development publication is missing: {joined}")
    _reject_include_symlinks(staged_root / "include", require_single_link=True)


def _lexical_absolute_path(path: Path) -> Path:
    # Preserve lexical normalization: Path.resolve would follow symlinks
    # before the physical admission checks can reject them.
    return Path(os.path.abspath(path))


def _bind_development_destination(
    selected_root: Path, identity: tidy_toolchain.ToolchainIdentity
) -> tidy_toolchain.ToolchainIdentity:
    requested_destination = _lexical_absolute_path(identity.development_root)
    if not requested_destination.is_relative_to(selected_root):
        _fail(
            "LLVM development destination is outside the selected checkout root"
        )
    # Keep the selected destination stable if a provision callback changes cwd.
    return replace(identity, development_root=requested_destination)


def _require_unused_development_root(destination: Path) -> None:
    _require_development_destination(destination)
    if _preflight_path_status(destination, destination.exists, "destination"):
        _fail("LLVM development root exists without the exact provision marker")


@dataclass(slots=True)
class _DevelopmentStage:
    staging: Path
    staged_root: Path
    staging_identity: tuple[int, int]
    child_identity: tuple[int, int] | None = None


@dataclass(frozen=True, slots=True)
class _DevelopmentStageReceipt:
    headers: _HeaderTreeReceipt
    marker: bytes


def _prepare_development_stage(
    selected_root: Path, platform_id: str
) -> _DevelopmentStage:
    staging = (
        selected_root / ".temp" / (f"llvm-development-provision-{platform_id}")
    )
    staged_root = staging / "development"
    _prepare_staging(staging)
    staging_identity = _staging_directory_identity(staging)
    return _DevelopmentStage(staging, staged_root, staging_identity)


def _create_development_stage_root(staged_root: Path) -> None:
    if os.name != POSIX_OS_NAME:
        try:
            staged_root.mkdir()
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development stage creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(
            staged_root, "staging"
        )
        try:
            try:
                os.mkdir(staged_root.name, dir_fd=parent_descriptor)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development stage creation failed"
                ) from error
        finally:
            _close_physical_parent(parent_descriptor, "staging")


def _build_development_stage(
    stage: _DevelopmentStage,
    identity: tidy_toolchain.ToolchainIdentity,
    functions: _ProvisionFunctions,
) -> _DevelopmentStageReceipt:
    staged_root = stage.staged_root
    _create_development_stage_root(staged_root)
    _assert_owned_staged_child(stage.staging, stage.staging_identity)
    child_identity = _staging_directory_identity(staged_root)
    stage.child_identity = child_identity
    _stage_development_assets(
        identity,
        staged_root,
        functions,
        package_staging=stage.staging / "packages",
    )
    _assert_owned_staged_child(staged_root, child_identity)
    _require_physical_directories(staged_root, "staging")
    expected_headers = _header_tree_receipt(staged_root / "include")
    expected_marker = _marker_bytes(identity)
    _write_verified_staging_bytes(
        staged_root / LLVM_DEVELOPMENT_MARKER, expected_marker
    )
    return _DevelopmentStageReceipt(expected_headers, expected_marker)


def _prepare_development_publication(destination: Path) -> None:
    _require_development_destination(destination)
    if os.name != POSIX_OS_NAME:
        try:
            destination.parent.mkdir(parents=True, exist_ok=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development destination parent creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(
            destination, "destination", create=True
        )
        _close_physical_parent(parent_descriptor, "destination")
    _require_development_destination(destination)
    try:
        _ = destination.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM development destination occupancy check failed"
        ) from error
    _fail("LLVM development destination became occupied before publication")


def _publish_development_stage(
    stage: _DevelopmentStage,
    destination: Path,
    receipt: _DevelopmentStageReceipt,
) -> None:
    staged_root = stage.staged_root
    child_identity = stage.child_identity
    if child_identity is None:
        _fail("LLVM development publication has no owned stage identity")

    def attest_stage() -> None:
        _attest_staged_development(staged_root, receipt.headers, receipt.marker)

    _prepare_development_publication(destination)
    _assert_owned_staged_child(staged_root, child_identity)
    _require_physical_directories(staged_root, "staging")
    _reject_include_symlinks(staged_root / "include", require_single_link=True)
    _publish_development_root(
        staged_root,
        destination,
        child_identity,
        attest=attest_stage,
    )


def _cleanup_development_stage(stage: _DevelopmentStage) -> None:
    staging = stage.staging
    _require_physical_directories(staging, "staging")
    if not _preflight_path_status(staging, staging.exists, "staging"):
        return
    if _staging_directory_identity(staging) != stage.staging_identity:
        _fail(f"LLVM development staging ownership changed: {staging}")
    if stage.child_identity is not None:
        _assert_owned_staged_child(
            stage.staged_root, stage.child_identity, missing_ok=True
        )
    try:
        shutil.rmtree(staging)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM development staging cleanup failed"
        ) from error


def _attest_published_development(
    stage: _DevelopmentStage,
    destination: Path,
    receipt: _DevelopmentStageReceipt,
) -> None:
    # The final rename and stage cleanup are host callbacks after the staged
    # receipt. Never report success based only on the pre-publication snapshot.
    child_identity = stage.child_identity
    if child_identity is None:
        _fail("LLVM development publication has no owned stage identity")
    _require_development_destination(destination)
    _assert_owned_staged_child(destination, child_identity)
    _attest_staged_development(destination, receipt.headers, receipt.marker)


def provision_development_identity(
    root: Path,
    identity: tidy_toolchain.ToolchainIdentity,
    *,
    downloader: Callable[[str], bytes] | None = None,
    extractor: Callable[..., None] | None = None,
) -> Path:
    """Provision one exact Linux LLVM development identity.

    Returns:
        Repository-local development root after atomic publication or reuse.

    Raises:
        _StagingOwnershipChangedError: A staged directory no longer belongs
            to this operation.

    """
    selected_root = _lexical_absolute_path(root)
    identity = _bind_development_destination(selected_root, identity)
    if development_root_matches(identity):
        return identity.development_root
    _require_unused_development_root(identity.development_root)
    stage = _prepare_development_stage(selected_root, identity.platform_id)
    functions = _ProvisionFunctions(
        download=downloader,
        extract=extractor or _extract_rpm_headers,
    )
    cleanup_permitted = True
    try:
        receipt = _build_development_stage(stage, identity, functions)
        _publish_development_stage(stage, identity.development_root, receipt)
    except _StagingOwnershipChangedError:
        # Leave foreign replacement directories intact.
        cleanup_permitted = False
        raise
    finally:
        if cleanup_permitted:
            _cleanup_development_stage(stage)
    _attest_published_development(stage, identity.development_root, receipt)
    return identity.development_root


def linux_development_root(root: Path) -> Path:
    """Resolve the tracked Linux native-analysis development root.

    Returns:
        Repository-local exact Linux development destination.

    """
    identity = tidy_toolchain.load_identity(
        root=root,
        platform_id=tidy_toolchain.LINUX_PLATFORM,
    )
    return identity.development_root


def linux_development_ready(root: Path) -> bool:
    """Check the exact marker and required files for the Linux development kit.

    Returns:
        True only for the exact tracked Linux development identity.

    """
    identity = tidy_toolchain.load_identity(
        root=root,
        platform_id=tidy_toolchain.LINUX_PLATFORM,
    )
    return development_root_matches(identity)


def provision_linux_development(root: Path) -> Path:
    """Provision the tracked Linux x86-64 native-analysis development kit.

    Returns:
        Repository-local exact Linux development root.

    """
    identity = tidy_toolchain.load_identity(
        root=root,
        platform_id=tidy_toolchain.LINUX_PLATFORM,
    )
    return provision_development_identity(root, identity)
