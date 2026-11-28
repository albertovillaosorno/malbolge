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
POSIX_OS_NAME: Final = "posix"
CPIO_INCLUDE_PATTERN: Final = "usr/include/*"
# GNU RPM CPIO payloads also retain a leading ./ on installed Fedora packages.
CPIO_DOTTED_INCLUDE_PATTERN: Final = "./usr/include/*"
MAX_RPM_DOWNLOAD_BYTES: Final = 128 * 1024 * 1024
RPM_TOOL_TIMEOUT_SECONDS: Final = 120


class LlvmDevelopmentProvisionError(RuntimeError):
    """Pinned Linux LLVM development package lifecycle is invalid."""


class _StagingOwnershipChanged(LlvmDevelopmentProvisionError):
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


def validate_rpm_members(members: tuple[str, ...]) -> None:
    """Reject CPIO member names that can escape repository-local staging."""
    if not members:
        _fail("LLVM RPM payload contains no CPIO members")
    seen: set[PurePosixPath] = set()
    for member in members:
        if not member:
            _fail("LLVM RPM payload contains an empty CPIO member")
        if not member.isprintable():
            _fail("LLVM RPM CPIO member contains non-printable characters")
        normalized = _safe_member_path(member)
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
            if type(error) in (OSError, ValueError, TypeError, RuntimeError)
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
    _verify_staging_readback(rpm, descriptor, expected, opened)
    payload = _command_bytes(
        ["rpm2cpio", f"/proc/self/fd/{descriptor}"],
        pass_fds=(descriptor,),
    )
    _verify_staging_readback(rpm, descriptor, expected, opened)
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


def _physical_header_walk(
    root: Path,
) -> Iterator[tuple[Path, list[str], list[str]]]:
    """Crosscheck every walked child and visited directory against native names.

    Yields:
        The directory path and its native folder and file names.

    Raises:
        LlvmDevelopmentProvisionError: Physical header inventory inspection
            fails.

    """
    expected_directories = {root}
    visited: set[Path] = set()

    def fail_scan(error: OSError) -> Never:
        raise LlvmDevelopmentProvisionError(
            "LLVM RPM include walk scan failed"
        ) from error

    for directory, folders, files in root.walk(on_error=fail_scan):
        if (
            type(directory) is not type(root)
            or type(folders) is not list
            or type(files) is not list
            or directory not in expected_directories
            or directory in visited
            or any(type(name) is not str for name in (*folders, *files))
        ):
            _fail("LLVM RPM include walk inventory mismatch")
        try:
            physical_names = os.listdir(directory)
            if type(physical_names) is not list or any(
                type(name) is not str for name in physical_names
            ):
                _fail("LLVM RPM include walk requires native directory names")
            physical_folders: set[str] = set()
            physical_files: set[str] = set()
            for name in physical_names:
                status = (directory / name).lstat()
                if type(status) is not os.stat_result:
                    _fail(
                        "LLVM RPM include walk requires"
                        " native physical member status"
                    )
                if _native_directory_status(status):
                    physical_folders.add(name)
                else:
                    physical_files.add(name)
        except LlvmDevelopmentProvisionError:
            raise
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM RPM include walk physical scan failed"
            ) from error
        if (
            len(physical_names) != len(physical_folders | physical_files)
            or physical_folders != set(folders)
            or physical_files != set(files)
            or len(folders) != len(physical_folders)
            or len(files) != len(physical_files)
        ):
            _fail("LLVM RPM include walk inventory mismatch")
        visited.add(directory)
        expected_directories.update(
            directory / name for name in physical_folders
        )
        yield directory, folders, files
    if visited != expected_directories:
        _fail("LLVM RPM include walk skipped physical directories")


def _reject_include_symlinks(
    include_root: Path, *, require_single_link: bool = False
) -> None:
    """Reject redirected includes and externally writable staged files.

    Raises:
        LlvmDevelopmentProvisionError: A physical include member cannot be
            inspected.

    """
    _require_physical_directories(include_root, "staging")
    if not _preflight_path_status(include_root, include_root.is_dir, "staging"):
        _fail(f"LLVM RPM include root is not a directory: {include_root}")
    for directory, folders, files in _physical_header_walk(include_root):
        _require_physical_directories(directory, "staging")
        for name in (*folders, *files):
            candidate = directory / name
            linked = _preflight_path_status(
                candidate, candidate.is_symlink, "staging"
            )
            junction = _preflight_path_status(
                candidate, candidate.is_junction, "staging"
            )
            if linked or junction:
                _fail(
                    "LLVM RPM include tree contains a"
                    f" symlink or junction: {candidate}"
                )
            try:
                physical = candidate.lstat()
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM RPM include tree physical "
                    f"member status failed: {candidate}"
                ) from error
            if not (
                _native_regular_status(physical)
                or _native_directory_status(physical)
            ):
                _fail(
                    "LLVM RPM include tree requires"
                    f" physical member: {candidate}"
                )
            if (
                require_single_link
                and _native_regular_status(physical)
                and physical.st_nlink != 1
            ):
                _fail(
                    f"LLVM staged header has an external hardlink: {candidate}"
                )


def _open_staging_file(path: Path, flags: int) -> int:
    """Create a stage relative to its original physical parent on POSIX.

    Returns:
        The opened file descriptor, owned by the caller.

    Raises:
        LlvmDevelopmentProvisionError: Closing the physical staging parent
            fails.

    """
    if os.name != "posix":
        return os.open(path, flags, 0o600)
    parent_descriptor = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
        path, "staging"
    )
    descriptor: int | None = None
    try:
        descriptor = os.open(path.name, flags, 0o600, dir_fd=parent_descriptor)
        return descriptor
    finally:
        try:
            os.close(parent_descriptor)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            if type(descriptor) is int and descriptor >= 0:
                with suppress(OSError):
                    os.close(descriptor)
            raise LlvmDevelopmentProvisionError(
                "LLVM development staging parent "
                f"descriptor close failed: {path.name}"
            ) from error


def _write_verified_staging_bytes(path: Path, content: bytes) -> None:
    """Create a new physical staging file exclusively and write exact bytes.

    Raises:
        LlvmDevelopmentProvisionError: Exclusive file creation, write, or close
            fails.

    """
    if type(content) is not bytes:
        _fail(f"LLVM development staging requires native bytes: {path.name}")
    _require_physical_directories(path.parent, "staging")
    linked = _preflight_path_status(path, path.is_symlink, "staging")
    junction = _preflight_path_status(path, path.is_junction, "staging")
    if linked or junction:
        _fail(f"LLVM development staging file must not redirect: {path.name}")
    if _preflight_path_status(path, path.exists, "staging"):
        _fail(f"LLVM development staging file already exists: {path.name}")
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
    try:
        try:
            opened = os.fstat(descriptor)
            physical = path.lstat()
            if (
                not _native_regular_status(opened)
                or not _native_regular_status(physical)
                or opened.st_nlink != 1
                or physical.st_nlink != 1
                or opened.st_size != 0
                or physical.st_size != 0
                or (opened.st_dev, opened.st_ino)
                != (physical.st_dev, physical.st_ino)
            ):
                _fail(
                    f"LLVM development staging descriptor mismatch: {path.name}"
                )
            written = os.write(descriptor, content)
        except LlvmDevelopmentProvisionError:
            raise
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                f"LLVM development staging file write failed: {path.name}"
            ) from error
        if type(written) is not int or written != len(content):
            _fail(f"LLVM development staging write count mismatch: {path.name}")
        _verify_staging_readback(path, descriptor, content, opened)
    finally:
        try:
            os.close(descriptor)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                f"LLVM development staging file close failed: {path.name}"
            ) from error


def _verify_staging_readback(
    path: Path,
    descriptor: int,
    content: bytes,
    opened: os.stat_result,
) -> None:
    """Check staged bytes and ownership through the original write descriptor.

    Raises:
        LlvmDevelopmentProvisionError: Readback of the staged file fails.

    """
    try:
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
        after_opened = os.fstat(descriptor)
        after_physical = path.lstat()
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging file readback failed: {path.name}"
        ) from error
    if (
        not _native_regular_status(after_opened)
        or not _native_regular_status(after_physical)
        or after_opened.st_nlink != 1
        or after_physical.st_nlink != 1
        or after_opened.st_size != len(content)
        or after_physical.st_size != len(content)
        or (opened.st_dev, opened.st_ino)
        != (after_opened.st_dev, after_opened.st_ino)
        or (opened.st_dev, opened.st_ino)
        != (after_physical.st_dev, after_physical.st_ino)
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
    parent = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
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


def _read_physical_header_bytes(path: Path) -> bytes:
    """Read bounded exact header bytes from a pinned nonblocking descriptor.

    Returns:
        The bounded byte content of the admitted physical header.

    Raises:
        LlvmDevelopmentProvisionError: Reading a physical header fails.

    """
    try:
        admitted = path.lstat()
        if not _native_regular_status(admitted):
            _fail("LLVM RPM overlay source requires a physical regular header")
        if admitted.st_nlink != 1:
            _fail("LLVM RPM overlay source header has an external hardlink")
        if not 0 <= admitted.st_size <= MAX_RPM_DOWNLOAD_BYTES:
            _fail("LLVM RPM header exceeds bounded native extraction size")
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
        read_bytes = 0
        while True:
            chunk = os.read(descriptor, 1024 * 1024)
            if type(chunk) is not bytes:
                _fail("LLVM RPM header receipt requires native bytes")
            if not chunk:
                break
            read_bytes += len(chunk)
            if read_bytes > admitted.st_size:
                _fail("LLVM RPM header receipt content grew during read")
            digest.update(chunk)
            if chunks is not None:
                chunks.append(chunk)
        after = os.fstat(descriptor)
        named = path.lstat()
        if (
            not _native_regular_status(after)
            or not _native_regular_status(named)
            or read_bytes != admitted.st_size
            or _physical_header_identity(after)
            != _physical_header_identity(admitted)
            or _physical_header_identity(named)
            != _physical_header_identity(admitted)
        ):
            _fail("LLVM RPM header receipt identity changed during read")
        return digest.digest()
    finally:
        os.close(descriptor)


def _header_tree_receipt(
    root: Path,
) -> dict[Path, tuple[str, bytes | None, int, int]]:
    """Snapshot physical header members and their exact content identities.

    Returns:
        Physical member paths and their kind, digest, and identity receipts.

    Raises:
        LlvmDevelopmentProvisionError: The physical header copy receipt cannot
            be obtained.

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
            try:
                physical = member.lstat()
                if not (
                    _native_regular_status(physical)
                    or _native_directory_status(physical)
                ):
                    _fail(
                        "LLVM RPM header overlay copy "
                        "receipt has nonphysical member"
                    )
                digest: bytes | None = None
                kind = "directory"
                if _native_regular_status(physical):
                    if physical.st_nlink != 1 or not _direct_regular(member):
                        _fail(
                            "LLVM RPM header overlay copy"
                            " receipt has linked member"
                        )
                    kind = "file"
                    digest = _physical_header_digest(member, physical)
                receipt[relative] = (
                    kind,
                    digest,
                    physical.st_dev,
                    physical.st_ino,
                )
            except LlvmDevelopmentProvisionError:
                raise
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM RPM header overlay copy receipt failed"
                ) from error
    return receipt


def _copy_rpm_include_tree(
    include_root: Path, destination_include: Path
) -> None:
    """Allow shared headers only when source and destination receipts agree.

    Raises:
        LlvmDevelopmentProvisionError: Header overlay inspection or copy fails.

    """
    try:
        source_before = _header_tree_receipt(include_root)
        destination_before = _header_tree_receipt(destination_include)
        for relative, incoming in source_before.items():
            existing = destination_before.get(relative)
            if existing is not None and existing[:2] != incoming[:2]:
                _fail("LLVM RPM overlay has conflicting header bytes")
        _ = shutil.copytree(
            include_root,
            destination_include,
            dirs_exist_ok=True,
            symlinks=True,
            copy_function=_copy_header_no_replace,
        )
        source_after = _header_tree_receipt(include_root)
        destination_after = _header_tree_receipt(destination_include)
        if (
            source_after != source_before
            or not all(
                destination_after.get(relative) == previous
                for relative, previous in destination_before.items()
            )
            or destination_after.keys()
            != source_before.keys() | destination_before.keys()
            or any(
                destination_after[relative][:2] != incoming[:2]
                for relative, incoming in source_before.items()
            )
        ):
            _fail("LLVM RPM header overlay copy receipt mismatch")
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "LLVM RPM header overlay copy failed"
        raise LlvmDevelopmentProvisionError(detail) from error


def _detach_listed_cpio_hardlinks(
    include_root: Path, listed_members: frozenset[PurePosixPath]
) -> None:
    """Isolate archive-internal hardlinks before the single-link overlay gate.

    CPIO preserves linked header inodes. A complete, listed group can be
    materialized into independent staged files; a missing alias can point
    outside extraction and must instead fail closed.

    Raises:
        LlvmDevelopmentProvisionError: Archive hardlink detachment fails.

    """
    _reject_include_symlinks(include_root)
    groups: dict[tuple[int, int], list[Path]] = {}
    for directory, _folders, files in _physical_header_walk(include_root):
        for name in files:
            header = directory / name
            physical = header.lstat()
            if not _native_regular_status(physical):
                _fail("LLVM RPM extraction contains a nonphysical header")
            if physical.st_nlink <= 1:
                continue
            member = PurePosixPath("usr/include").joinpath(
                *header.relative_to(include_root).parts
            )
            if member not in listed_members:
                _fail("LLVM RPM extraction contains unlisted hardlink header")
            if not 0 <= physical.st_size <= MAX_RPM_DOWNLOAD_BYTES:
                _fail(
                    "LLVM RPM hardlink header exceeds bounded extraction size"
                )
            groups.setdefault((physical.st_dev, physical.st_ino), []).append(
                header
            )

    serial = 0
    for (device, inode), headers in groups.items():
        # Every link must be one of the inventoried, extracted headers. A link
        # to any unexamined path (even another path in the package) rejects.
        if any(
            (status := header.lstat()).st_nlink != len(headers)
            or (status.st_dev, status.st_ino) != (device, inode)
            for header in headers
        ):
            _fail("LLVM RPM header has an external hardlink")
        for offset, header in enumerate(headers[:-1]):
            admitted = header.lstat()
            if (
                not _native_regular_status(admitted)
                or (admitted.st_dev, admitted.st_ino) != (device, inode)
                or admitted.st_nlink != len(headers) - offset
            ):
                _fail("LLVM RPM hardlink group changed during detachment")
            chunks: list[bytes] = []
            _ = _physical_header_digest(
                header,
                admitted,
                chunks=chunks,
                expected_links=admitted.st_nlink,
            )
            detached = (
                include_root.parent.parent / f".cpio-detached-header-{serial}"
            )
            serial += 1
            _write_verified_staging_bytes(detached, b"".join(chunks))
            if _physical_header_identity(
                header.lstat()
            ) != _physical_header_identity(admitted):
                _fail("LLVM RPM hardlink group changed during detachment")
            try:
                Path(detached).replace(header)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM RPM hardlink header detachment failed"
                ) from error
        last = headers[-1].lstat()
        if (
            not _native_regular_status(last)
            or (last.st_dev, last.st_ino) != (device, inode)
            or last.st_nlink != 1
        ):
            _fail("LLVM RPM hardlink group changed during detachment")
    _reject_include_symlinks(include_root, require_single_link=True)


def _require_listed_extracted_headers(
    include_root: Path, listed_members: frozenset[PurePosixPath]
) -> None:
    """Admit listed CPIO members plus their implicit parent directories."""
    include_prefix = PurePosixPath("usr/include")
    allowed = set(listed_members)
    for member in listed_members:
        for parent in member.parents:
            if parent == include_prefix:
                break
            if parent.is_relative_to(include_prefix):
                allowed.add(parent)
    observed = {
        include_prefix.joinpath(*relative.parts)
        for relative in _header_tree_receipt(include_root)
    }
    if not observed.issubset(allowed):
        missing_listing = min(observed - allowed)
        _fail(
            "LLVM RPM extraction contains unlisted"
            f" header member: {missing_listing}"
        )
    listed_includes = {
        member
        for member in listed_members
        if member.is_relative_to(include_prefix) and member != include_prefix
    }
    if not listed_includes.issubset(observed):
        missing_extraction = min(listed_includes - observed)
        _fail(
            "LLVM RPM extraction is missing listed"
            f" header member: {missing_extraction}"
        )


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
    if os.name != "posix":
        try:
            package_staging.mkdir(parents=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development package stage creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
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
    parent_identity = _staging_directory_identity(staging)
    package_identity = _staging_directory_identity(package_staging)

    def require_owned_package() -> None:
        _assert_owned_staged_child(staging, parent_identity)
        _assert_owned_staged_child(package_staging, package_identity)
        _require_physical_directories(package_staging, "staging")

    require_owned_package()
    try:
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
        include_root = package_staging / "usr/include"
        if not _preflight_path_status(
            include_root, include_root.is_dir, "staging"
        ):
            _fail(f"LLVM development package has no /usr/include: {asset.name}")
        _detach_listed_cpio_hardlinks(include_root, listed_members)
        _require_listed_extracted_headers(include_root, listed_members)
        destination_include = destination / "include"
        _require_physical_directories(destination_include, "staging")
        if _preflight_path_status(
            destination_include, destination_include.is_dir, "staging"
        ):
            _reject_include_symlinks(
                destination_include, require_single_link=True
            )
        _copy_rpm_include_tree(include_root, destination_include)
        _reject_include_symlinks(include_root, require_single_link=True)
        _require_listed_extracted_headers(include_root, listed_members)
    finally:
        require_owned_package()
    try:
        shutil.rmtree(package_staging)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            "LLVM development package stage cleanup failed"
        ) from error


def _asset_url(
    identity: tidy_toolchain.ToolchainIdentity,
    asset: tidy_toolchain.DevelopmentAsset,
) -> str:
    if identity.platform_id != tidy_toolchain.LINUX_PLATFORM:
        _fail("LLVM development RPM provider supports only linux-x86_64")
    if identity.development_provider != LINUX_DEVELOPMENT_PROVIDER:
        _fail("LLVM Linux development provider is not the reviewed Fedora set")
    # A pathname basename alone does not reject URL query, fragment, encoded
    # separator, or control characters in a tracked RPM asset name.
    if (
        type(asset.name) is not str
        or not asset.name.isascii()
        or any(
            not (character.isalnum() or character in "-._+~")
            for character in asset.name
        )
    ):
        _fail("LLVM development asset name must be one RPM filename")
    native = Path(asset.name)
    windows = PureWindowsPath(asset.name)
    if (
        native.name != asset.name
        or windows.name != asset.name
        or bool(windows.drive or windows.root)
        or not asset.name.endswith(RPM_SUFFIX)
    ):
        _fail("LLVM development asset name must be one RPM filename")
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
            if type(error) in (OSError, ValueError, TypeError, RuntimeError)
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
    return type(mode) is int and 0 <= mode <= 0xFFFF_FFFF and S_ISREG(mode)


def _native_directory_status(value: object) -> bool:
    """Require a native physical directory lstat, never a path predicate alone.

    Returns:
        Whether metadata identifies a native bounded directory mode.

    """
    if type(value) is not os.stat_result:
        return False
    mode = value.st_mode
    return type(mode) is int and 0 <= mode <= 0xFFFF_FFFF and S_ISDIR(mode)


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
        if type(stream) is not io.BufferedReader:
            return False
        observed_fd = stream.fileno()
        if type(observed_fd) is not int or observed_fd != descriptor:
            return False
        before_stat = os.fstat(observed_fd)
        if not _native_regular_status(before_stat) or before_stat.st_nlink != 1:
            return False
        before = _marker_identity(before_stat)
        contents = stream.read(len(expected) + 1)
        if type(contents) is not bytes:
            return False
        observed_fd = stream.fileno()
        if type(observed_fd) is not int or observed_fd != descriptor:
            return False
        after_stat = os.fstat(observed_fd)
        if not _native_regular_status(after_stat) or after_stat.st_nlink != 1:
            return False
        after = _marker_identity(after_stat)
    return before == identity and after == identity and contents == expected


def _exact_marker_matches(marker: Path, expected: bytes) -> bool:
    """Compare a bounded, nonblocking marker snapshot to pinned identity.

    Returns:
        True only for a stable exact byte match from one physical marker.

    """
    if not _direct_regular(marker):
        return False
    try:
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
        return (
            _native_regular_status(final)
            and _marker_identity(final) == admitted
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def development_root_matches(
    identity: tidy_toolchain.ToolchainIdentity,
) -> bool:
    """Check whether local development state matches exact tracked identity.

    Returns:
        True for the exact marker, required files, and physical member tree.

    """
    marker = identity.development_root / LLVM_DEVELOPMENT_MARKER
    if not _exact_marker_matches(marker, _marker_bytes(identity)):
        return False
    if not all(
        _direct_regular(identity.development_root / relative)
        for relative in identity.required_development_files
    ):
        return False
    try:
        _reject_include_symlinks(
            identity.development_root, require_single_link=True
        )
    except (
        LlvmDevelopmentProvisionError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ):
        return False
    return True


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
            if type(error) in (OSError, ValueError, TypeError, RuntimeError)
            else _native_error_name(error)
        )
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} path status failed: {path}: {detail}"
        ) from error
    if type(observed) is not bool:
        _fail(f"LLVM development {label} path has invalid status: {path}")
    return observed


def _require_physical_directories(path: Path, label: str) -> None:
    """Admit only native physical directory ancestry before mutations.

    Raises:
        LlvmDevelopmentProvisionError: Physical ancestry inspection fails.

    """
    for component in (path, *path.parents):
        linked = _preflight_path_status(component, component.is_symlink, label)
        junction = _preflight_path_status(
            component, component.is_junction, label
        )
        if linked or junction:
            _fail(
                f"LLVM development {label} path must not redirect: {component}"
            )
        exists = _preflight_path_status(component, component.exists, label)
        if exists and not _preflight_path_status(
            component, component.is_dir, label
        ):
            _fail(f"LLVM {label} path must be a directory: {component}")
        try:
            physical = component.lstat()
        except FileNotFoundError as error:
            if type(error) is FileNotFoundError and not exists:
                continue
            raise LlvmDevelopmentProvisionError(
                f"LLVM development {label} physical "
                f"directory status failed: {component}"
            ) from error
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                f"LLVM development {label} physical "
                f"directory status failed: {component}"
            ) from error
        if not exists or not _native_directory_status(physical):
            _fail(
                f"LLVM development {label} requires"
                f" physical directory: {component}"
            )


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
    if os.name != "posix":
        try:
            staging.mkdir(parents=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development staging creation failed"
            ) from error
    else:
        parent_descriptor = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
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
        not _native_directory_status(physical)
        or type(physical.st_dev) is not int
        or type(physical.st_ino) is not int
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
        _StagingOwnershipChanged: A staged directory no longer belongs to this
            operation.

    """
    try:
        physical = path.lstat()
    except FileNotFoundError:
        if missing_ok:
            return
        raise _StagingOwnershipChanged(
            f"LLVM development staging child identity changed: {path}"
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development staging child identity check failed: {path}"
        ) from error
    if (
        not _native_directory_status(physical)
        or (physical.st_dev, physical.st_ino) != original
    ):
        raise _StagingOwnershipChanged(
            f"LLVM development staging child identity changed: {path}"
        )


def _open_physical_publication_parent(
    path: Path, label: str, *, create: bool = False
) -> int:
    # Inner host faults are normalized by the outer exception boundary.
    # ruff: ignore[docstring-missing-exception]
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
    descriptor: int | None = None
    admitted = False
    try:
        descriptor = os.open(parent.anchor, flags)
        if type(descriptor) is not int or descriptor < 0:
            _fail(
                f"LLVM development {label} parent returned invalid descriptor"
            )
        for component in parent.parts[1:]:
            try:
                child = os.open(component, flags, dir_fd=descriptor)
            except FileNotFoundError:
                if not create:
                    raise
                os.mkdir(component, mode=0o755, dir_fd=descriptor)
                child = os.open(component, flags, dir_fd=descriptor)
            if type(child) is not int or child < 0:
                _fail(
                    f"LLVM development {label} parent"
                    " returned invalid descriptor"
                )
            try:
                os.close(descriptor)
            except OSError, ValueError, TypeError, RuntimeError:
                # The new child is not yet owned by the outer cleanup block.
                with suppress(OSError):
                    os.close(child)
                raise
            descriptor = child
        opened = os.fstat(descriptor)
        physical = parent.lstat()
        if (
            not _native_directory_status(opened)
            or not _native_directory_status(physical)
            or type(opened.st_dev) is not int
            or type(opened.st_ino) is not int
            or type(physical.st_dev) is not int
            or type(physical.st_ino) is not int
            or (opened.st_dev, opened.st_ino)
            != (physical.st_dev, physical.st_ino)
        ):
            _fail(f"LLVM development {label} parent descriptor does not match")
        _require_physical_directories(parent, label)
        admitted = True
        return descriptor
    except LlvmDevelopmentProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmDevelopmentProvisionError(
            f"LLVM development {label} physical parent descriptor failed"
        ) from error
    finally:
        if not admitted and type(descriptor) is int and descriptor >= 0:
            with suppress(OSError):
                os.close(descriptor)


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
        raise LlvmDevelopmentProvisionError(
            "LLVM development publication requires"
            " native Linux no-replace rename"
        ) from error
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
            _fail(
                "LLVM development destination "
                "became occupied during publication"
            )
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
    if os.name != "posix":
        attest()
        try:
            _ = staged_root.replace(destination)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development destination publication failed"
            ) from error
        return
    source_parent = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
        staged_root, "staging"
    )
    try:
        target_parent = _open_physical_publication_parent(
            destination, "destination"
        )
        try:
            _assert_owned_staged_child(staged_root, child_identity)
            _require_development_destination(destination)
            source_status = os.stat(
                staged_root.name, dir_fd=source_parent, follow_symlinks=False
            )
            if (
                not _native_directory_status(source_status)
                or (source_status.st_dev, source_status.st_ino)
                != child_identity
            ):
                _fail("LLVM development staging source descriptor changed")
            try:
                _ = os.stat(
                    destination.name,
                    dir_fd=target_parent,
                    follow_symlinks=False,
                )
            except FileNotFoundError:
                pass
            else:
                _fail(
                    "LLVM development destination "
                    "became occupied before publication"
                )
            attest()
            _rename_linux_development_no_replace(
                staged_root.name,
                destination.name,
                src_dir_fd=source_parent,
                dst_dir_fd=target_parent,
            )
            published = os.stat(
                destination.name, dir_fd=target_parent, follow_symlinks=False
            )
            if (
                not _native_directory_status(published)
                or (published.st_dev, published.st_ino) != child_identity
            ):
                _fail(
                    "LLVM development destination publication identity changed"
                )
            _require_development_destination(destination)
            named = destination.lstat()
            if (
                not _native_directory_status(named)
                or (named.st_dev, named.st_ino) != child_identity
            ):
                _fail("LLVM development destination publication path changed")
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
        LlvmDevelopmentProvisionError: LLVM development provisioning fails.
        _StagingOwnershipChanged: A staged directory no longer belongs to this
            operation.

    """
    selected_root = Path(os.path.abspath(root))
    requested_destination = Path(os.path.abspath(identity.development_root))
    if not requested_destination.is_relative_to(selected_root):
        _fail(
            "LLVM development destination is outside the selected checkout root"
        )
    # Keep the selected destination stable if a provision callback changes cwd.
    identity = replace(identity, development_root=requested_destination)
    if development_root_matches(identity):
        return identity.development_root
    _require_development_destination(identity.development_root)
    if _preflight_path_status(
        identity.development_root,
        identity.development_root.exists,
        "destination",
    ):
        _fail("LLVM development root exists without the exact provision marker")
    staging = (
        selected_root
        / ".temp"
        / (f"llvm-development-provision-{identity.platform_id}")
    )
    staged_root = staging / "development"
    _prepare_staging(staging)
    staging_identity = _staging_directory_identity(staging)
    functions = _ProvisionFunctions(
        download=downloader,
        extract=extractor or _extract_rpm_headers,
    )
    child_identity: tuple[int, int] | None = None
    cleanup_permitted = True
    try:
        if os.name != "posix":
            try:
                staged_root.mkdir()
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development stage creation failed"
                ) from error
        else:
            parent_descriptor = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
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
        _assert_owned_staged_child(staging, staging_identity)
        child_identity = _staging_directory_identity(staged_root)
        _stage_development_assets(
            identity,
            staged_root,
            functions,
            package_staging=staging / "packages",
        )
        _assert_owned_staged_child(staged_root, child_identity)
        _require_physical_directories(staged_root, "staging")
        expected_headers = _header_tree_receipt(staged_root / "include")
        expected_marker = _marker_bytes(identity)
        _write_verified_staging_bytes(
            staged_root / LLVM_DEVELOPMENT_MARKER, expected_marker
        )

        def attest_stage() -> None:
            _attest_staged_development(
                staged_root, expected_headers, expected_marker
            )

        _require_development_destination(identity.development_root)
        if os.name != "posix":
            try:
                identity.development_root.parent.mkdir(
                    parents=True, exist_ok=True
                )
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development destination parent creation failed"
                ) from error
        else:
            parent_descriptor = _open_physical_publication_parent(  # pyright: ignore[reportUnreachable]
                identity.development_root, "destination", create=True
            )
            _close_physical_parent(parent_descriptor, "destination")
        _require_development_destination(identity.development_root)
        try:
            _ = identity.development_root.lstat()
        except FileNotFoundError:
            pass
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise LlvmDevelopmentProvisionError(
                "LLVM development destination occupancy check failed"
            ) from error
        else:
            _fail(
                "LLVM development destination "
                "became occupied before publication"
            )
        _assert_owned_staged_child(staged_root, child_identity)
        _require_physical_directories(staged_root, "staging")
        _reject_include_symlinks(
            staged_root / "include", require_single_link=True
        )
        _publish_development_root(
            staged_root,
            identity.development_root,
            child_identity,
            attest=attest_stage,
        )
    except _StagingOwnershipChanged:
        # The package stage can contain an attacker-replaced child. Leave the
        # staging tree intact rather than deleting that foreign directory.
        cleanup_permitted = False
        raise
    finally:
        if cleanup_permitted:
            _require_physical_directories(staging, "staging")
        if cleanup_permitted and _preflight_path_status(
            staging, staging.exists, "staging"
        ):
            if _staging_directory_identity(staging) != staging_identity:
                _fail(f"LLVM development staging ownership changed: {staging}")
            if child_identity is not None:
                _assert_owned_staged_child(
                    staged_root, child_identity, missing_ok=True
                )
            try:
                shutil.rmtree(staging)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise LlvmDevelopmentProvisionError(
                    "LLVM development staging cleanup failed"
                ) from error
    # The final rename and stage cleanup are host callbacks after the staged
    # receipt. Never report success based only on the pre-publication snapshot.
    if child_identity is None:
        _fail("LLVM development publication has no owned stage identity")
    _require_development_destination(identity.development_root)
    _assert_owned_staged_child(identity.development_root, child_identity)
    _attest_staged_development(
        identity.development_root, expected_headers, expected_marker
    )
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
