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
#   - Exact repository-local LLVM 22.1.8 validation-toolchain import.
# - Must-Not:
#   - Install system packages, download LLVM, or accept a version mismatch.
# - Allows:
#   - Inputs: exact host LLVM observation or an existing Windows LLVM bundle.
#   - Outputs: local LLVM runtime/resources and neutral validation aliases.
#   - Side effects: repository-local staging and hardlink/copy import only.
# - Split-When:
#   - LLVM downloading or additional platform packaging needs independent
#     policy.
# - Merge-When:
#   - Another bootstrap module owns the exact LLVM validation lifecycle.
# - Summary:
#   - Import exact host LLVM into one platform-neutral repository-local surface.
# - Description:
#   - Preserve Windows PE bytes and construct Linux wrappers around local ELF.
# - Usage:
#   - Called by project bootstrap before C/LLVM validation.
# - Defaults:
#   - Missing or wrong-version LLVM remains unavailable.
#

"""Import exact LLVM validation tooling into repository-local state."""

from __future__ import annotations

from contextlib import suppress
import ctypes
from dataclasses import dataclass
from dataclasses import replace
import errno
import hashlib
from io import BufferedRandom
from io import BufferedReader
from itertools import starmap
import os
from pathlib import Path
import re
import shutil
from stat import S_IMODE
from stat import S_ISDIR
from stat import S_ISLNK
from stat import S_ISREG
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
from typing import Final
from typing import Never
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterator
    from typing import Protocol

    class _CleanupScanner(Protocol):
        def close(self) -> object: ...


LLVM_VERSION: Final = "22.1.8"
LLVM_ROOT: Final = Path(".dependencies/llvm") / LLVM_VERSION
LLVM_IMPORT_MARKER: Final = ".malbolge-llvm-import-v1"
LINUX_PLATFORM: Final = "linux-x86_64"
WINDOWS_PLATFORM: Final = "windows-x86_64"
_TOOL_NAMES: Final = ("clang", "clang-tidy", "clang-format")
_LLVM_LIBRARY_NAMES: Final = ("libLLVM.so.22.1", "libclang-cpp.so.22.1")
_HOST_CAPTURE_TIMEOUT_SECONDS: Final = 15
_HOST_MAX_CAPTURE_CHARS: Final = 16_384
_TIDY_BANNER_HEADER: Final = "LLVM (http://llvm.org/):"
_TIDY_REQUIRED_LINES: Final = 2
_TIDY_BUILD_MODE_LINES: Final = 3
_ONE_ARGUMENT_COMMAND_LENGTH: Final = 2
_TWO_ARGUMENT_COMMAND_LENGTH: Final = 3
_LOADER_TOOL: Final = "ldd"
_LOADER_OUTPUT_WHITESPACE: Final = "\n\t"
_LINUX_RENAME_NOREPLACE: Final = 1
_MKDIR_SUPPORTS_DIR_FD: Final = os.mkdir in os.supports_dir_fd
_POSIX_HOST: Final = "posix"
_EMPTY_BYTES: Final = b""
_HARDLINK_MINIMUM: Final = 2
_WRAPPER_MODE: Final = 0o755
_PARENT_PATH_PART: Final = ".."
_PATH_SEPARATORS: Final = ("/", "\\")


class LlvmImportError(RuntimeError):
    """Exact host LLVM cannot be admitted into repository-local validation."""


@dataclass(frozen=True, slots=True)
class LlvmHostObservation:
    """Exact host LLVM binaries, runtime libraries, and resource directory."""

    clang: Path
    clang_format: Path
    clang_tidy: Path
    clang_cpp: Path
    llvm: Path
    resource_dir: Path
    version: str


@dataclass(frozen=True, slots=True)
class LlvmReadiness:
    """Repository-local LLVM readiness without project bootstrap coupling."""

    ready: bool
    path: Path
    detail: str


@dataclass(frozen=True, slots=True)
class _LinuxStagingReceipt:
    """Immutable member and content evidence captured before publication."""

    members: tuple[tuple[Path, tuple[int, ...]], ...]
    files: tuple[tuple[Path, tuple[int, int, int, int, bytes]], ...]


def _fail(message: str) -> Never:
    raise LlvmImportError(message)


def _native_banner_lines(version_text: str) -> list[str]:
    if type(version_text) is not str:
        return []
    # Reject control/invisible characters without hiding malformed lines.
    normalized = version_text.replace("\r\n", "\n")
    return (
        normalized.splitlines()
        if all(line.isprintable() for line in normalized.split("\n"))
        else []
    )


def llvm_version_matches(version_text: str) -> bool:
    """Match a native Clang/LLVM tool banner against the pinned release.

    Returns:
        Whether the primary version banner identifies the pinned release.

    """
    lines = _native_banner_lines(version_text)
    if not lines:
        return False
    # Clang and clang-format have a one-line release followed by optional
    # ordered target/runtime metadata. The version alone cannot authorize
    # unrecognized diagnostics appended to an otherwise valid first line.
    version = re.escape(LLVM_VERSION)
    release_banner = (
        r"(?:(?:Ubuntu|Debian|Apple) )?clang(?:-format)? version "
        + version
        + r"(?: \([^()\r\n]{1,256}\))?"
    )
    if re.fullmatch(release_banner, lines[0]) is not None:
        return _clang_version_metadata_matches(lines[1:])
    return _tidy_version_banner_matches(lines)


def _clang_version_metadata_matches(lines: list[str]) -> bool:
    allowed = (
        ("Target: ", r"[A-Za-z0-9_.+-]{1,128}"),
        ("Thread model: ", r"[A-Za-z0-9_.+-]{1,64}"),
        ("InstalledDir: ", r"[^\x00-\x1f\x7f]{1,512}"),
    )
    last_index = -1
    for line in lines:
        index = next(
            (
                i
                for i, (prefix, expression) in enumerate(allowed)
                if line.startswith(prefix)
                and re.fullmatch(prefix + expression, line) is not None
            ),
            -1,
        )
        if index <= last_index:
            return False
        last_index = index
    return True


def _tidy_version_banner_matches(lines: list[str]) -> bool:
    # clang-tidy prints the LLVM banner and at most its native build mode.
    if (
        lines[0] != _TIDY_BANNER_HEADER
        or len(lines) not in {_TIDY_REQUIRED_LINES, _TIDY_BUILD_MODE_LINES}
        or lines[1] != f"  LLVM version {LLVM_VERSION}"
    ):
        return False
    return len(lines) == _TIDY_REQUIRED_LINES or lines[2] in {
        "  Optimized build.",
        "  Debug build.",
    }


def _unlinked_part(part: Path) -> bool:
    linked = part.is_symlink()
    junction = part.is_junction()
    if type(linked) is not bool or type(junction) is not bool:
        return False
    status = part.lstat()
    if type(cast("object", status)) is not os.stat_result:
        return False
    return not (S_ISLNK(status.st_mode) or linked or junction)


def _unlinked_path(path: Path) -> bool:
    try:
        return all(_unlinked_part(part) for part in (path, *path.parents))
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _anchor_llvm_path(path: Path) -> Path:
    """Pin relative paths without resolving symlinked ancestor names.

    Returns:
        An absolute path preserving the original ancestor spelling.

    Raises:
        LlvmImportError: Native path anchoring fails.

    """
    try:
        return path if path.is_absolute() else Path.cwd() / path
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM import path anchoring failed: {type(error).__name__}"
        ) from error


def _physical_file(path: Path) -> bool:
    try:
        if not _unlinked_path(path):
            return False
        status = path.lstat()
        return type(cast("object", status)) is os.stat_result and S_ISREG(
            status.st_mode
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _physical_directory(path: Path) -> bool:
    try:
        if not _unlinked_path(path):
            return False
        status = path.lstat()
        return type(cast("object", status)) is os.stat_result and S_ISDIR(
            status.st_mode
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _marker_bytes(platform_id: str) -> bytes:
    return f"llvm={LLVM_VERSION}\nplatform={platform_id}\n".encode()


def _marker_identity(status: os.stat_result) -> tuple[int, ...]:
    if type(cast("object", status)) is not os.stat_result:
        raise TypeError("LLVM import marker requires native stat evidence")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_nlink,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _close_marker_descriptor(descriptor: int) -> None:
    with suppress(OSError, ValueError, TypeError, RuntimeError):
        os.close(descriptor)


def _open_marker_stream(descriptor: int) -> BufferedReader:
    try:
        return os.fdopen(descriptor, "rb")
    except OSError, ValueError, TypeError, RuntimeError:
        # The raw fd remains owned by this caller if wrapping fails.
        _close_marker_descriptor(descriptor)
        raise


def _dispose_foreign_marker_stream(
    stream: BufferedReader, descriptor: int
) -> None:
    try:
        # Foreign stream wrappers may own the original descriptor.
        with stream:
            pass
    except OSError, ValueError, TypeError, RuntimeError, AttributeError:
        # A non-context object never acquired descriptor ownership.
        _close_marker_descriptor(descriptor)


def _marker_stream_matches(
    stream: BufferedReader,
    descriptor: int,
    admitted: tuple[int, ...],
    *,
    expected: bytes,
) -> bool:
    with stream:
        stream_fd = stream.fileno()
        native_fd = type(cast("object", stream_fd)) is int
        if not native_fd or stream_fd != descriptor:
            # The substitute native stream does not own the original fd.
            _close_marker_descriptor(descriptor)
            return False
        before = _marker_identity(os.fstat(stream_fd))
        content = stream.read(len(expected) + 1)
        after = _marker_identity(os.fstat(stream_fd))
    return (
        before == admitted
        and after == admitted
        and type(content) is bytes
        and content == expected
    )


def _stable_marker_descriptor(
    path: Path,
    admitted: tuple[int, ...],
    expected: bytes,
) -> bool:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        return False
    stream = _open_marker_stream(descriptor)
    if type(cast("object", stream)) is not BufferedReader:
        _dispose_foreign_marker_stream(stream, descriptor)
        return False
    return _marker_stream_matches(
        stream, descriptor, admitted, expected=expected
    )


def _valid_marker(root: Path, platform_id: str) -> bool:
    marker = root / LLVM_IMPORT_MARKER
    if not _physical_file(marker):
        return False
    expected = _marker_bytes(platform_id)
    try:
        initial = marker.lstat()
        admitted = _marker_identity(initial)
        return (
            type(initial.st_nlink) is int
            and initial.st_nlink == 1
            and initial.st_size == len(expected)
            and _stable_marker_descriptor(marker, admitted, expected)
            and _physical_file(marker)
            and _marker_identity(marker.lstat()) == admitted
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _runtime_files(root: Path, platform_id: str) -> tuple[Path, ...]:
    if platform_id == LINUX_PLATFORM:
        binaries = tuple(root / "bin" / tool for tool in _TOOL_NAMES)
        libraries = tuple(root / "lib" / name for name in _LLVM_LIBRARY_NAMES)
        return (*binaries, *libraries)
    return tuple(root / "bin" / f"{tool}.exe" for tool in _TOOL_NAMES)


def _linux_runtime_ready(root: Path) -> bool:
    # The marker alone cannot authorize changed header-tree members.
    try:
        _ = _require_physical_resources(root / "lib/clang/22")
    except LlvmImportError:
        return False
    return all(
        _valid_linux_wrapper(root / "jig-bin" / f"{tool}.bin", tool)
        for tool in _TOOL_NAMES
    )


def _runtime_ready(root: Path, platform_id: str) -> bool:
    if (
        platform_id not in {LINUX_PLATFORM, WINDOWS_PLATFORM}
        or not _valid_marker(root, platform_id)
        or not all(
            _physical_file(path) for path in _runtime_files(root, platform_id)
        )
    ):
        return False
    if platform_id == LINUX_PLATFORM:
        return _linux_runtime_ready(root)
    return all(
        _windows_alias_ready(
            root / "bin" / f"{tool}.exe", root / "jig-bin" / f"{tool}.bin"
        )
        for tool in _TOOL_NAMES
    )


def _matches_open_import_file(
    path: Path, descriptor: int, size: int, *, single_link: bool = False
) -> bool:
    """Attest a physical named file against an open descriptor and exact size.

    Returns:
        Whether the named file and descriptor retain the admitted identity,
        size, and link count.

    """
    try:
        opened = os.fstat(descriptor)
        named = path.lstat()
        return (
            _physical_file(path)
            and type(opened) is os.stat_result
            and type(named) is os.stat_result
            and S_ISREG(opened.st_mode)
            and opened.st_size == size
            and (not single_link or opened.st_nlink == 1)
            and _marker_identity(opened) == _marker_identity(named)
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _matching_hardlink_status(
    source_status: os.stat_result, destination_status: os.stat_result
) -> bool:
    native = (
        type(source_status) is os.stat_result
        and type(destination_status) is os.stat_result
    )
    if not native:
        return False
    regular = S_ISREG(source_status.st_mode) and S_ISREG(
        destination_status.st_mode
    )
    return (
        regular
        and source_status.st_nlink >= _HARDLINK_MINIMUM
        and _marker_identity(source_status)
        == _marker_identity(destination_status)
    )


def _attest_import_hardlink(source: Path, destination: Path) -> None:
    """Admit a native hardlink only when both physical names share one inode.

    Raises:
        LlvmImportError: Hardlink identity verification fails.

    """
    try:
        source_status = source.lstat()
        destination_status = destination.lstat()
        physical_paths = _physical_file(source) and _physical_file(destination)
        if not physical_paths or not _matching_hardlink_status(
            source_status, destination_status
        ):
            _fail("LLVM import hardlink identity did not match the source")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM import hardlink status failed: {type(error).__name__}"
        ) from error


def _exclusive_import_target(
    destination: Path, parent_descriptor: int | None
) -> BufferedRandom:
    """Open a new destination below a pinned parent without path redirection.

    Returns:
        An exclusively created binary read/write stream owned by the caller.

    Destination admission and exclusive creation errors propagate.

    """
    if parent_descriptor is None:
        return destination.open("x+b")
    flags = os.O_RDWR | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    descriptor = os.open(
        destination.name, flags, 0o600, dir_fd=parent_descriptor
    )
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail("LLVM import fallback destination descriptor must be native")
    stream = _wrap_exclusive_target(descriptor)
    _admit_exclusive_target(stream, descriptor)
    return stream


def _wrap_exclusive_target(descriptor: int) -> BufferedRandom:
    try:
        return os.fdopen(descriptor, "w+b")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        # A failing fdopen wrapper may have already released its raw fd.
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            os.close(descriptor)
        error_type = type(error).__name__
        message = f"LLVM fallback destination stream wrap failed: {error_type}"
        raise LlvmImportError(message) from error


def _admit_exclusive_target(stream: BufferedRandom, descriptor: int) -> None:
    try:
        if type(cast("object", stream)) is not BufferedRandom:
            _fail("LLVM import fallback destination stream must be native")
        stream_fd: object = stream.fileno()
        if type(stream_fd) is not int or stream_fd != descriptor:
            _fail("LLVM import fallback destination stream descriptor differs")
    except (
        LlvmImportError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        AttributeError,
    ) as error:
        close_faults = (
            OSError,
            ValueError,
            TypeError,
            RuntimeError,
            AttributeError,
        )
        with suppress(*close_faults):
            stream.close()
        # A substituted wrapper may own a different fd or no fd at all.
        # Explicitly release the raw fd opened by this function as well.
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            os.close(descriptor)
        if isinstance(error, LlvmImportError):
            raise
        error_type = type(error).__name__
        message = f"LLVM fallback destination stream failed: {error_type}"
        raise LlvmImportError(message) from error


def _open_pinned_import_source(path: Path) -> BufferedReader:
    """Open a physical source without following or blocking on late redirects.

    Returns:
        An open binary reader bound to the admitted source inode.

    Raises:
        AttributeError: The host stream lacks a required attribute.
        OSError: Source acquisition or inspection fails.
        RuntimeError: Host stream setup fails.
        TypeError: Host stream setup receives invalid types.
        ValueError: Host stream setup receives invalid values.

    """
    if not _physical_file(path):
        _fail("LLVM import fallback source is not physical")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail("LLVM import fallback source descriptor must be native")
    try:
        return _admit_pinned_import_source(path, descriptor)
    except OSError, ValueError, TypeError, RuntimeError, AttributeError:
        # fdopen may fail without assuming ownership; never leak the raw fd.
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            os.close(descriptor)
        raise


def _admit_pinned_import_source(path: Path, descriptor: int) -> BufferedReader:
    opened = os.fstat(descriptor)
    if (
        type(opened) is not os.stat_result
        or not S_ISREG(opened.st_mode)
        or not _matches_open_import_file(path, descriptor, opened.st_size)
    ):
        _fail("LLVM import fallback source descriptor differs from path")
    stream = os.fdopen(descriptor, "rb")
    if (
        type(cast("object", stream)) is not BufferedReader
        or type(stream.fileno()) is not int
        or stream.fileno() != descriptor
    ):
        with suppress(
            OSError, ValueError, TypeError, RuntimeError, AttributeError
        ):
            stream.close()
        _fail("LLVM import fallback source stream is not native")
    return stream


def _link_or_copy(
    source: str,
    destination: str,
    *,
    expected_parent_inode: tuple[int, int] | None = None,
) -> str:
    """Import a new file without overwriting a raced destination link.

    Returns:
        The destination spelling after a verified import.

    Admission and completion errors from the import helpers propagate.

    """
    source_path = Path(source)
    destination_path = Path(destination)
    parent_descriptor = _open_import_destination_parent(
        destination_path.parent, expected_parent_inode
    )
    try:
        _verify_open_destination_parent(
            parent_descriptor, expected_parent_inode
        )
        result = _link_or_copy_in_parent(
            source_path, destination_path, parent_descriptor
        )
        published_identity = _destination_preclose_identity(destination_path)
    finally:
        _close_destination_parent(parent_descriptor)
    _require_postclose_destination(destination_path, published_identity)
    return result


def _open_import_destination_parent(
    parent: Path, expected_parent_inode: tuple[int, int] | None
) -> int | None:
    if not _physical_directory(parent):
        _fail("LLVM import destination parent must be physical")
    if (
        expected_parent_inode is not None
        and _native_directory_inode(parent) != expected_parent_inode
    ):
        _fail("LLVM import destination parent changed before opening")
    return (
        _open_physical_import_parent(parent, "LLVM import destination")
        if os.name == _POSIX_HOST
        else None
    )


def _verify_open_destination_parent(
    parent_descriptor: int | None, expected_parent_inode: tuple[int, int] | None
) -> None:
    if expected_parent_inode is None or parent_descriptor is None:
        return
    try:
        opened_parent = os.fstat(parent_descriptor)
        if (
            type(opened_parent) is not os.stat_result
            or (opened_parent.st_dev, opened_parent.st_ino)
            != expected_parent_inode
        ):
            _fail("LLVM import destination parent changed during opening")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination parent status failed: {error_type}"
        ) from error


def _destination_preclose_identity(destination: Path) -> tuple[int, ...]:
    try:
        named = destination.lstat()
        if type(named) is not os.stat_result or not _physical_file(destination):
            _fail(
                "LLVM import destination must be physical before parent close"
            )
        return _marker_identity(named)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination preclose check failed: {error_type}"
        ) from error


def _close_destination_parent(parent_descriptor: int | None) -> None:
    if parent_descriptor is None:
        return
    try:
        os.close(parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination parent close failed: {error_type}"
        ) from error


def _require_postclose_destination(
    destination: Path, published_identity: tuple[int, ...]
) -> None:
    try:
        if (
            not _physical_file(destination)
            or _marker_identity(destination.lstat()) != published_identity
        ):
            _fail("LLVM import destination changed after parent close")
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination postclose check failed: {error_type}"
        ) from error


def _link_or_copy_in_parent(
    source_path: Path, destination_path: Path, parent_descriptor: int | None
) -> str:
    """Write under an admitted parent and recheck its physical identity.

    Returns:
        The destination spelling after import under the pinned parent.

    Copying and parent-identity errors from the helpers propagate.

    """
    source, destination = str(source_path), str(destination_path)
    try:
        linked = (
            os.link(source, destination_path.name, dst_dir_fd=parent_descriptor)
            if parent_descriptor is not None
            else os.link(source, destination)
        )
    except OSError:
        _copy_import_fallback(source_path, destination_path, parent_descriptor)
    else:
        if linked is not None:
            _fail(
                "LLVM import hardlink returned a nonnative completion receipt"
            )
        _attest_import_hardlink(source_path, destination_path)
    _verify_import_parent_identity(destination_path.parent, parent_descriptor)
    return destination


def _verify_import_parent_identity(
    parent: Path, parent_descriptor: int | None
) -> None:
    if parent_descriptor is None:
        return
    try:
        opened_parent = os.fstat(parent_descriptor)
        if (
            type(opened_parent) is not os.stat_result
            or not S_ISDIR(opened_parent.st_mode)
            or _native_directory_inode(parent)
            != (opened_parent.st_dev, opened_parent.st_ino)
        ):
            _fail("LLVM import destination parent identity changed")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination parent status failed: {error_type}"
        ) from error


def _copy_import_fallback(
    source_path: Path, destination_path: Path, parent_descriptor: int | None
) -> None:
    owned_inode: tuple[int, int] | None = None
    try:
        with _exclusive_import_target(
            destination_path, parent_descriptor
        ) as target:
            target_fd, owned_inode = _owned_target_inode(
                destination_path, target
            )
            _copy_open_import_source(
                source_path, destination_path, target, target_fd=target_fd
            )
    except (
        LlvmImportError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        if owned_inode is not None:
            with suppress(OSError, ValueError, TypeError, RuntimeError):
                _discard_owned_file(destination_path, owned_inode)
        raise LlvmImportError(
            f"LLVM import fallback copy failed: {type(error).__name__}"
        ) from error


def _owned_target_inode(
    destination: Path, target: BufferedRandom
) -> tuple[int, tuple[int, int]]:
    target_fd = target.fileno()
    if type(target_fd) is not int or not _owned_exclusive_descriptor(
        destination, target_fd
    ):
        _fail("LLVM import fallback copy destination is not owned")
    target_stat = os.fstat(target_fd)
    if type(target_stat) is not os.stat_result:
        _fail("LLVM import fallback copy destination status is not native")
    return target_fd, (target_stat.st_dev, target_stat.st_ino)


def _copy_open_import_source(
    source: Path, destination: Path, target: BufferedRandom, *, target_fd: int
) -> None:
    with _open_pinned_import_source(source) as original:
        source_fd = original.fileno()
        source_stat = os.fstat(source_fd)
        if (
            type(source_fd) is not int
            or type(source_stat) is not os.stat_result
            or not _matches_open_import_file(
                source, source_fd, source_stat.st_size
            )
        ):
            _fail("LLVM import fallback copy source is not physical")
        admitted_source = _marker_identity(source_stat)
        _copy_source_bytes(original, target)
        if (
            _marker_identity(os.fstat(source_fd)) != admitted_source
            or not _matches_open_import_file(
                source, source_fd, source_stat.st_size
            )
            or not _matches_open_import_file(
                destination, target_fd, source_stat.st_size, single_link=True
            )
        ):
            _fail("LLVM import fallback copy identity changed")
        _apply_owned_copy_mode(destination, target_fd, source_stat)


def _copy_source_bytes(
    original: BufferedReader, target: BufferedRandom
) -> None:
    shutil.copyfileobj(original, target)
    target.flush()
    _ = original.seek(0)
    _ = target.seek(0)
    while True:
        source_chunk = original.read(65536)
        if type(source_chunk) is not bytes:
            _fail("LLVM import fallback copy source bytes are not native")
        if not source_chunk:
            break
        target_chunk = target.read(len(source_chunk))
        if type(target_chunk) is not bytes or target_chunk != source_chunk:
            _fail("LLVM import fallback copy bytes differ from source")
    _require_copy_eof(target)


def _require_copy_eof(target: BufferedRandom) -> None:
    if target.read(1) != _EMPTY_BYTES:
        _fail("LLVM import fallback copy has trailing bytes")


def _apply_owned_copy_mode(
    destination: Path, target_fd: int, source_stat: os.stat_result
) -> None:
    # Never apply metadata through a replaceable destination path.
    os.fchmod(target_fd, S_IMODE(source_stat.st_mode))
    if not _matches_open_import_file(
        destination, target_fd, source_stat.st_size, single_link=True
    ):
        _fail("LLVM import fallback copy identity changed after chmod")


def _import_source_identity(path: Path) -> tuple[int, int, int, int, bytes]:
    """Pin source inode and bytes across link or fallback copy.

    Link creation changes st_nlink and ctime, so those cannot serve as
    stable cross-link identities. A digest detects writes followed by an
    explicit restoration of the original mtime and size.

    Returns:
        Native file identity and its pinned SHA-256 content digest.

    Raises:
        LlvmImportError: If the host source changes or is not physical.

    """
    if not _physical_file(path):
        _fail("LLVM import source file must be physical")
    try:
        status = _native_import_source_status(path)
        digest = _read_import_source_digest(path, status)
        _verify_source_after_close(path, status)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = f"LLVM import source digest failed: {type(error).__name__}"
        raise LlvmImportError(message) from error
    else:
        return (
            status.st_dev,
            status.st_ino,
            status.st_size,
            status.st_mtime_ns,
            digest,
        )


def _native_import_source_status(path: Path) -> os.stat_result:
    status = path.lstat()
    if type(status) is not os.stat_result or not S_ISREG(status.st_mode):
        _fail("LLVM import source status must be a native regular file")
    return status


def _verify_source_after_close(path: Path, status: os.stat_result) -> None:
    # Closing a file descriptor may invoke a host callback. An unchanged
    # digest sampled before that close cannot certify a later rewrite.
    if not _physical_file(path) or _marker_identity(
        path.lstat()
    ) != _marker_identity(status):
        _fail("LLVM import source changed after digest stream close")


def _read_import_source_digest(path: Path, status: os.stat_result) -> bytes:
    with _open_pinned_import_source(path) as stream:
        descriptor = stream.fileno()
        if _marker_identity(os.fstat(descriptor)) != _marker_identity(status):
            _fail("LLVM import source changed before digest read")
        digest = _digest_source_bytes(descriptor, status.st_size)
        trailing = os.read(descriptor, 1)
        if type(trailing) is not bytes or trailing != _EMPTY_BYTES:
            _fail("LLVM import source changed during digest read")
        if not _matches_open_import_file(
            path, descriptor, status.st_size
        ) or _marker_identity(path.lstat()) != _marker_identity(status):
            _fail("LLVM import source changed during digest read")
    return digest


def _digest_source_bytes(descriptor: int, remaining: int) -> bytes:
    digest = hashlib.sha256()
    while remaining:
        chunk = os.read(descriptor, min(65536, remaining))
        if type(chunk) is not bytes or not chunk or len(chunk) > remaining:
            _fail("LLVM import source digest read was truncated or nonnative")
        digest.update(chunk)
        remaining -= len(chunk)
    return digest.digest()


def _copy_file(
    source: Path,
    destination: Path,
    *,
    expected_parent_inode: tuple[int, int] | None = None,
) -> None:
    """Create one import file under the originally admitted physical parent."""
    source_identity = _import_source_identity(source)
    parent_inode = _prepare_import_file_parent(
        destination.parent, expected_parent_inode
    )
    _ = _link_or_copy(
        str(source), str(destination), expected_parent_inode=parent_inode
    )
    if _import_source_identity(source) != source_identity:
        _fail("LLVM import source file changed during copying")
    # A cross-device fallback may change only the copied output after its
    # descriptor or parent closes; source attestation alone is insufficient.
    copied_identity = _import_source_identity(destination)
    if (
        copied_identity[2] != source_identity[2]
        or copied_identity[-1] != source_identity[-1]
    ):
        _fail("LLVM import destination bytes changed during copying")


def _prepare_import_file_parent(
    parent: Path, expected_parent_inode: tuple[int, int] | None
) -> tuple[int, int]:
    original_parent_inode = _native_directory_inode(parent)
    if (
        expected_parent_inode is not None
        and original_parent_inode != expected_parent_inode
    ):
        _fail("LLVM import file parent changed before creation")
    ancestor_inode = _native_directory_inode(parent.parent)
    if ancestor_inode is None:
        _fail("LLVM import file parent ancestor must be physical")
    _create_physical_import_directory(
        parent,
        label="LLVM import file parent",
        expected_parent_inode=ancestor_inode,
        exist_ok=True,
    )
    parent_inode = _native_directory_inode(parent)
    if parent_inode is None or (
        original_parent_inode is not None
        and parent_inode != original_parent_inode
    ):
        _fail("LLVM import destination parent changed during mkdir")
    return parent_inode


def _resource_member_receipt(path: Path) -> tuple[int, ...]:
    """Attest physical member identity without hardlink-sensitive ctime.

    Returns:
        A tagged directory or regular-file receipt containing its native
        identity and applicable metadata.

    """
    status = path.lstat()
    if type(status) is not os.stat_result:
        _fail("host LLVM resource member status must be native")
    if S_ISDIR(status.st_mode):
        return (1, status.st_dev, status.st_ino, status.st_mtime_ns)
    if S_ISREG(status.st_mode):
        return (
            0,
            status.st_dev,
            status.st_ino,
            status.st_size,
            status.st_mtime_ns,
            S_IMODE(status.st_mode),
        )
    _fail("host LLVM resource member must be a physical file or directory")


def _require_physical_resources(root: Path) -> dict[Path, tuple[int, ...]]:
    """Attest the full physical header inventory with native scan failures.

    Returns:
        The admitted member paths and their physical identity receipts.

    Raises:
        LlvmImportError: Resource inventory inspection fails.

    """
    if not _physical_directory(root):
        _fail("host LLVM resource directory must not redirect")

    def fail_scan(error: OSError) -> Never:
        raise LlvmImportError(
            f"host LLVM resource traversal failed: {type(error).__name__}"
        ) from error

    try:
        return _scan_resource_inventory(root, on_error=fail_scan)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"host LLVM resource traversal failed: {type(error).__name__}"
        ) from error


@dataclass(slots=True)
class _ResourceInventory:
    root: Path
    members: dict[Path, tuple[int, ...]]
    expected_directories: set[Path]
    visited_directories: set[Path]


def _scan_resource_inventory(
    root: Path, *, on_error: Callable[[OSError], Never]
) -> dict[Path, tuple[int, ...]]:
    inventory = _ResourceInventory(
        root, {Path(): _resource_member_receipt(root)}, {root}, set()
    )
    # Path.rglob silently suppresses scandir failures; reject incomplete walks.
    for directory, folders, files in root.walk(on_error=on_error):
        _admit_walk_directory(inventory, directory)
        walked = _admit_direct_members(directory, folders, files)
        _record_walk_members(inventory, directory, walked)
    if inventory.visited_directories != inventory.expected_directories:
        _fail("host LLVM resource directory traversal omitted a member")
    return inventory.members


def _admit_walk_directory(
    inventory: _ResourceInventory, directory: Path
) -> None:
    root = inventory.root
    if type(directory) is not type(root) or not directory.is_relative_to(root):
        _fail("host LLVM resource member directory must be physical")
    if _PARENT_PATH_PART in directory.relative_to(
        root
    ).parts or not _physical_directory(directory):
        _fail("host LLVM resource member directory must be physical")
    if (
        directory not in inventory.expected_directories
        or directory in inventory.visited_directories
    ):
        _fail("host LLVM resource directory traversal is not complete")
    inventory.visited_directories.add(directory)


def _native_direct_member(member: Path, directory: Path) -> bool:
    return (
        type(member) is type(directory)
        and member.parent == directory
        and member.name not in {"", ".", ".."}
    )


@dataclass(frozen=True, slots=True)
class _WalkMembers:
    names: tuple[str, ...]
    folders: set[str]
    files: set[str]


def _admit_direct_members(
    directory: Path, folders: list[str], files: list[str]
) -> _WalkMembers:
    # Path.walk and Path.iterdir share scandir; native listdir independently
    # attests every direct child name.
    direct_members = tuple(directory.iterdir())
    if any(
        not _native_direct_member(member, directory)
        for member in direct_members
    ):
        _fail("host LLVM resource member enumeration is not physical")
    native_names = os.listdir(directory)
    if type(native_names) is not list or any(
        type(name) is not str for name in native_names
    ):
        _fail("host LLVM resource native enumeration is not physical")
    walked_names = (*folders, *files)
    folder_names, file_names = set(folders), set(files)
    direct_names = tuple(member.name for member in direct_members)
    if len(folder_names) + len(file_names) != len(walked_names):
        _fail("host LLVM resource member enumeration is incomplete")
    _admit_matching_names(direct_names, native_names, folder_names | file_names)
    return _WalkMembers(walked_names, folder_names, file_names)


def _admit_matching_names(
    direct_names: tuple[str, ...],
    native_names: list[str],
    walked_names: set[str],
) -> None:
    if len(set(direct_names)) != len(direct_names) or len(
        set(native_names)
    ) != len(native_names):
        _fail("host LLVM resource member enumeration is incomplete")
    if set(native_names) != set(direct_names) or walked_names != set(
        native_names
    ):
        _fail("host LLVM resource member enumeration is incomplete")


def _native_child_name(name: str) -> bool:
    if type(name) is not str or not name or name in {".", ".."}:
        return False
    return not any(separator in name for separator in _PATH_SEPARATORS)


def _admit_walk_member(directory: Path, name: str) -> Path:
    if not _native_child_name(name):
        _fail("host LLVM resource member must be a direct native child")
    member = directory / name
    if member.parent != directory or not (
        _physical_file(member) or _physical_directory(member)
    ):
        _fail(f"host LLVM resource member must be physical: {member}")
    return member


def _record_walk_members(
    inventory: _ResourceInventory,
    directory: Path,
    walked: _WalkMembers,
) -> None:
    for name in walked.names:
        member = _admit_walk_member(directory, name)
        _verify_walk_member_category(member, name, walked)
        if name in walked.folders:
            inventory.expected_directories.add(member)
        relative = member.relative_to(inventory.root)
        if relative in inventory.members:
            _fail("host LLVM resource member enumeration is duplicate")
        inventory.members[relative] = _resource_member_receipt(member)


def _verify_walk_member_category(
    member: Path, name: str, walked: _WalkMembers
) -> None:
    if name in walked.folders and not _physical_directory(member):
        _fail("host LLVM resource member walk category is incorrect")
    if name in walked.files and not _physical_file(member):
        _fail("host LLVM resource member walk category is incorrect")


def _require_matching_resource_bytes(
    source: Path,
    destination: Path,
    *,
    source_receipt: tuple[int, ...],
    destination_receipt: tuple[int, ...],
) -> None:
    """Compare staged resource bytes with their original physical source.

    Raises:
        LlvmImportError: Physical resource verification fails.

    """
    pair = _ResourceCopyPair(
        source,
        destination,
        source_receipt,
        destination_receipt,
        source_receipt[3],
    )
    _admit_resource_pair(pair)
    descriptors: list[int] = []
    try:
        _open_resource_pair(pair, descriptors)
        admitted = _verify_resource_pair(pair, descriptors)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM resource copy byte verification failed: {error_type}"
        ) from error
    finally:
        _close_resource_descriptors(descriptors)
    _verify_resource_postclose(pair, admitted)


@dataclass(frozen=True, slots=True)
class _ResourceCopyPair:
    source: Path
    destination: Path
    source_receipt: tuple[int, ...]
    destination_receipt: tuple[int, ...]

    size: int


def _admit_resource_pair(pair: _ResourceCopyPair) -> None:
    if pair.source_receipt[0] != 0 or pair.destination_receipt[0] != 0:
        _fail("LLVM resource copy changed before byte verification")
    if (
        _resource_member_receipt(pair.source) != pair.source_receipt
        or _resource_member_receipt(pair.destination)
        != pair.destination_receipt
    ):
        _fail("LLVM resource copy changed before byte verification")


def _open_resource_pair(
    pair: _ResourceCopyPair, descriptors: list[int]
) -> None:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    for path in (pair.source, pair.destination):
        descriptor = os.open(path, flags)
        if type(cast("object", descriptor)) is not int or descriptor < 0:
            _fail("LLVM resource copy descriptor must be native")
        descriptors.append(descriptor)


def _open_resource_pair_matches(
    pair: _ResourceCopyPair, original: int, imported: int
) -> bool:
    return _matches_open_import_file(
        pair.source, original, pair.size
    ) and _matches_open_import_file(pair.destination, imported, pair.size)


def _resource_receipts_match(pair: _ResourceCopyPair) -> bool:
    return (
        _resource_member_receipt(pair.source) == pair.source_receipt
        and _resource_member_receipt(pair.destination)
        == pair.destination_receipt
    )


def _verify_resource_pair(
    pair: _ResourceCopyPair, descriptors: list[int]
) -> tuple[tuple[int, ...], tuple[int, ...]]:
    original, imported = descriptors
    if not _open_resource_pair_matches(pair, original, imported):
        _fail("LLVM resource copy opened a substituted file")
    # Pin identity before comparison, including subsequent receipt callbacks.
    admitted_source = _marker_identity(os.fstat(original))
    admitted_destination = _marker_identity(os.fstat(imported))
    _compare_resource_contents(original, imported, pair.size)
    if not (
        _open_resource_pair_matches(pair, original, imported)
        and _resource_receipts_match(pair)
        and _resource_descriptor_matches(original, admitted_source)
        and _resource_descriptor_matches(imported, admitted_destination)
    ):
        _fail("LLVM resource copy changed during byte verification")
    return admitted_source, admitted_destination


def _resource_descriptor_matches(
    descriptor: int, admitted: tuple[int, ...]
) -> bool:
    return _marker_identity(os.fstat(descriptor)) == admitted


def _read_exact_resource(descriptor: int, count: int) -> bytes:
    content = bytearray()
    while len(content) < count:
        chunk = os.read(descriptor, count - len(content))
        if type(chunk) is not bytes or not chunk:
            _fail("LLVM resource copy read was truncated or nonnative")
        content.extend(chunk)
    return bytes(content)


def _compare_resource_contents(
    original: int, imported: int, remaining: int
) -> None:
    while remaining:
        count = min(65536, remaining)
        if _read_exact_resource(original, count) != _read_exact_resource(
            imported, count
        ):
            _fail("LLVM resource copy bytes differ from original source")
        remaining -= count
    if (
        os.read(original, 1) != _EMPTY_BYTES
        or os.read(imported, 1) != _EMPTY_BYTES
    ):
        _fail("LLVM resource copy contains unexpected trailing bytes")


def _close_resource_descriptors(descriptors: list[int]) -> None:
    for descriptor in descriptors:
        try:
            os.close(descriptor)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            error_type = type(error).__name__
            raise LlvmImportError(
                f"LLVM resource copy descriptor close failed: {error_type}"
            ) from error


def _verify_resource_postclose(
    pair: _ResourceCopyPair, admitted: tuple[tuple[int, ...], tuple[int, ...]]
) -> None:
    admitted_source, admitted_destination = admitted
    try:
        if not _physical_file(pair.source) or not _physical_file(
            pair.destination
        ):
            _fail("LLVM resource copy changed after descriptor close")
        if (
            _marker_identity(pair.source.lstat()) != admitted_source
            or _marker_identity(pair.destination.lstat())
            != admitted_destination
        ):
            _fail("LLVM resource copy changed after descriptor close")
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM resource copy postclose check failed: {type(error).__name__}"
        ) from error


def _copy_resource_tree(source: Path, destination: Path) -> None:
    """Copy LLVM resources without creating through replaceable parent names."""
    source_inode = _native_directory_inode(source)
    if source_inode is None:
        _fail("host LLVM resource root must be physical")
    expected_resources = _require_physical_resources(source)
    if _native_directory_inode(source) != source_inode:
        _fail("host LLVM resource root changed during preflight")
    parent_inode = _prepare_resource_parent(destination.parent)
    _copy_resource_directory(
        source,
        destination,
        expected_source_inode=source_inode,
        expected_parent_inode=parent_inode,
    )
    _verify_copied_resource_tree(source, destination, expected_resources)


def _prepare_resource_parent(parent: Path) -> tuple[int, int]:
    ancestor_inode = _native_directory_inode(parent.parent)
    if ancestor_inode is None:
        _fail("LLVM resource destination ancestor must be physical")
    _create_physical_import_directory(
        parent,
        label="LLVM resource destination parent",
        expected_parent_inode=ancestor_inode,
        exist_ok=True,
    )
    parent_inode = _native_directory_inode(parent)
    if parent_inode is None:
        _fail("LLVM resource destination parent must be physical")
    return parent_inode


def _copy_resource_directory(
    source: Path,
    destination: Path,
    *,
    expected_source_inode: tuple[int, int],
    expected_parent_inode: tuple[int, int],
) -> None:
    if _native_directory_inode(source) != expected_source_inode:
        _fail("host LLVM resource directory changed before copying")
    _create_physical_import_directory(
        destination,
        label="LLVM resource member directory",
        expected_parent_inode=expected_parent_inode,
    )
    owned_inode = _native_directory_inode(destination)
    if owned_inode is None:
        _fail("LLVM resource member directory must be physical")
    _copy_resource_members(
        source,
        destination,
        expected_source_inode=expected_source_inode,
        owned_inode=owned_inode,
    )
    if _native_directory_inode(source) != expected_source_inode:
        _fail("host LLVM resource directory changed after copying")
    if _native_directory_inode(destination) != owned_inode:
        _fail("LLVM resource destination directory changed during copy")


def _copy_resource_members(
    source: Path,
    destination: Path,
    *,
    expected_source_inode: tuple[int, int],
    owned_inode: tuple[int, int],
) -> None:
    try:
        _copy_directory_members(
            source,
            destination,
            expected_source_inode=expected_source_inode,
            owned_inode=owned_inode,
        )
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"host LLVM resource traversal failed: {type(error).__name__}"
        ) from error


def _copy_directory_members(
    source: Path,
    destination: Path,
    *,
    expected_source_inode: tuple[int, int],
    owned_inode: tuple[int, int],
) -> None:
    for member in source.iterdir():
        if _native_directory_inode(source) != expected_source_inode:
            _fail("host LLVM resource directory changed during copying")
        if not _native_direct_member(member, source) or not _native_child_name(
            member.name
        ):
            _fail("host LLVM resource member must be a direct native child")
        _copy_directory_member(member, destination / member.name, owned_inode)


def _copy_directory_member(
    member: Path, target: Path, owned_inode: tuple[int, int]
) -> None:
    if _physical_directory(member):
        child_inode = _native_directory_inode(member)
        if child_inode is None:
            _fail("host LLVM resource child directory must be physical")
        _copy_resource_directory(
            member,
            target,
            expected_source_inode=child_inode,
            expected_parent_inode=owned_inode,
        )
    elif _physical_file(member):
        identity = _import_source_identity(member)
        _ = _link_or_copy(
            str(member), str(target), expected_parent_inode=owned_inode
        )
        if _import_source_identity(member) != identity:
            _fail("host LLVM resource file changed during copying")
    else:
        _fail(f"host LLVM resource member must be physical: {member}")


def _verify_copied_resource_tree(
    source: Path,
    destination: Path,
    expected_resources: dict[Path, tuple[int, ...]],
) -> None:
    if _require_physical_resources(source) != expected_resources:
        _fail("host LLVM resource inventory changed during copying")
    copied_resources = _require_physical_resources(destination)
    if expected_resources.keys() != copied_resources.keys() or any(
        expected_resources[name][0] != copied_resources[name][0]
        for name in expected_resources
    ):
        _fail("LLVM resource destination inventory differs from the source")
    for name, source_receipt in expected_resources.items():
        if source_receipt[0] == 0:
            _require_matching_resource_bytes(
                source / name,
                destination / name,
                source_receipt=source_receipt,
                destination_receipt=copied_resources[name],
            )


def _linux_wrapper(tool: str) -> str:
    return "\n".join((
        "#!/bin/sh",
        'ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)',
        'export LD_LIBRARY_PATH="$ROOT/lib"',
        f'exec "$ROOT/bin/{tool}" "$@"',
        "",
    ))


def _valid_linux_wrapper(path: Path, tool: str) -> bool:
    """Require the exact executable wrapper bytes on one stable local inode.

    Returns:
        Whether the wrapper has the required bytes, executable mode, and
        unchanged inode.

    """
    if not _physical_file(path):
        return False
    expected = _linux_wrapper(tool).encode("utf-8")
    try:
        return _valid_wrapper_contents(path, expected)
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _admitted_wrapper_status(status: os.stat_result, size: int) -> bool:
    if type(cast("object", status)) is not os.stat_result:
        return False
    return (
        status.st_nlink == 1
        and S_IMODE(status.st_mode) == _WRAPPER_MODE
        and status.st_size == size
    )


def _valid_wrapper_contents(path: Path, expected: bytes) -> bool:
    admitted = path.lstat()
    identity = _marker_identity(admitted)
    if (
        not _admitted_wrapper_status(admitted, len(expected))
        or not _stable_marker_descriptor(path, identity, expected)
        or not _physical_file(path)
    ):
        return False
    current = path.lstat()
    return (
        type(current) is os.stat_result
        and S_IMODE(current.st_mode) == _WRAPPER_MODE
        and _marker_identity(current) == identity
    )


def _owned_exclusive_descriptor(path: Path, descriptor: int) -> bool:
    """Attest a newly created empty regular inode at an exact leaf.

    Returns:
        Whether the descriptor and name identify the same empty, singly linked
        regular inode.

    """
    try:
        opened = os.fstat(descriptor)
        named = path.lstat()
        return (
            type(opened) is os.stat_result
            and type(named) is os.stat_result
            and S_ISREG(opened.st_mode)
            and S_ISREG(named.st_mode)
            and opened.st_dev == named.st_dev
            and opened.st_ino == named.st_ino
            and opened.st_nlink == named.st_nlink == 1
            and opened.st_size == named.st_size == 0
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _verify_linux_alias_bytes(
    path: Path, descriptor: int, content: bytes
) -> None:
    """Recheck the owned wrapper inode and its exact on-disk bytes."""
    opened = os.fstat(descriptor)
    named = path.lstat()
    if not _physical_file(path) or not _same_wrapper_inode(opened, named):
        _fail("LLVM wrapper identity changed during publication")
    if opened.st_size != len(content):
        _fail("LLVM wrapper content length does not match the intended script")
    admitted = _marker_identity(opened)
    _verify_wrapper_content_read(descriptor, content)
    if (
        not _physical_file(path)
        or _marker_identity(os.fstat(descriptor)) != admitted
        or _marker_identity(path.lstat()) != admitted
    ):
        _fail("LLVM wrapper identity changed during content verification")


def _same_wrapper_inode(opened: os.stat_result, named: os.stat_result) -> bool:
    if (
        type(cast("object", opened)) is not os.stat_result
        or type(cast("object", named)) is not os.stat_result
    ):
        return False
    return (
        S_ISREG(opened.st_mode)
        and _marker_identity(opened) == _marker_identity(named)
        and opened.st_nlink == 1
    )


def _verify_wrapper_content_read(descriptor: int, content: bytes) -> None:
    offset = os.lseek(descriptor, 0, os.SEEK_SET)
    if type(offset) is not int or offset != 0:
        _fail("LLVM wrapper content read offset is not native")
    if _read_wrapper_content(descriptor, len(content)) != content:
        _fail("LLVM wrapper content does not match the intended script")


def _read_wrapper_content(descriptor: int, expected_size: int) -> bytes:
    observed = bytearray()
    while len(observed) <= expected_size:
        chunk = os.read(descriptor, expected_size + 1 - len(observed))
        if type(chunk) is not bytes:
            _fail("LLVM wrapper content read receipt is not native")
        if not chunk:
            break
        observed.extend(chunk)
    return bytes(observed)


def _write_linux_alias(
    path: Path,
    text: str,
    *,
    expected_parent_inode: tuple[int, int] | None = None,
) -> None:
    """Publish an executable wrapper against its original physical parent.

    Raises:
        LlvmImportError: Publishing the physical wrapper fails.

    """
    initial_parent = _wrapper_parent_status(path.parent, expected_parent_inode)
    content = text.encode("utf-8")
    parent_descriptor = _open_wrapper_parent(path.parent)
    try:
        _verify_wrapper_parent(
            path.parent,
            parent_descriptor,
            initial_parent,
            expected_parent_inode=expected_parent_inode,
        )
        _publish_wrapper_leaf(path, parent_descriptor, content)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper parent status failed: {type(error).__name__}"
        ) from error
    finally:
        _close_wrapper_parent(parent_descriptor)
    _verify_wrapper_postclose(path, content)


def _wrapper_parent_status(
    parent: Path, expected_parent_inode: tuple[int, int] | None
) -> os.stat_result:
    if not _physical_directory(parent):
        _fail("LLVM wrapper parent must be a physical directory")
    try:
        initial_parent = parent.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper parent status failed: {type(error).__name__}"
        ) from error
    if type(initial_parent) is not os.stat_result or not S_ISDIR(
        initial_parent.st_mode
    ):
        _fail("LLVM wrapper parent status must be native")
    if (
        expected_parent_inode is not None
        and (initial_parent.st_dev, initial_parent.st_ino)
        != expected_parent_inode
    ):
        _fail("LLVM wrapper parent changed before publication")
    return initial_parent


def _open_wrapper_parent(parent: Path) -> int:
    parent_flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        parent_descriptor = os.open(parent, parent_flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper parent open failed: {type(error).__name__}"
        ) from error
    if (
        type(cast("object", parent_descriptor)) is not int
        or parent_descriptor < 0
    ):
        _fail("LLVM wrapper parent descriptor must be native")
    return parent_descriptor


def _parent_receipts_match(
    opened: os.stat_result, named: os.stat_result, initial: os.stat_result
) -> bool:
    if (
        type(cast("object", opened)) is not os.stat_result
        or type(cast("object", named)) is not os.stat_result
    ):
        return False
    return (
        S_ISDIR(opened.st_mode)
        and (opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino)
        and (opened.st_dev, opened.st_ino) == (initial.st_dev, initial.st_ino)
    )


def _verify_wrapper_parent(
    parent: Path,
    descriptor: int,
    initial: os.stat_result,
    *,
    expected_parent_inode: tuple[int, int] | None,
) -> None:
    opened = os.fstat(descriptor)
    named = parent.lstat()
    if not _physical_directory(parent) or not _parent_receipts_match(
        opened, named, initial
    ):
        _fail("LLVM wrapper parent descriptor does not match the path")
    if (
        expected_parent_inode is not None
        and (opened.st_dev, opened.st_ino) != expected_parent_inode
    ):
        _fail("LLVM wrapper parent descriptor does not match the path")


def _publish_wrapper_leaf(
    path: Path, parent_descriptor: int, content: bytes
) -> None:
    flags = os.O_RDWR | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    try:
        descriptor = os.open(path.name, flags, 0o600, dir_fd=parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM wrapper exclusive creation failed: {error_type}"
        ) from error
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail("LLVM wrapper descriptor must be a native nonnegative integer")
    try:
        try:
            _write_owned_wrapper(path, descriptor, content)
        finally:
            os.close(descriptor)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper write failed: {type(error).__name__}"
        ) from error


def _write_owned_wrapper(path: Path, descriptor: int, content: bytes) -> None:
    if not _owned_exclusive_descriptor(path, descriptor):
        _fail("LLVM wrapper descriptor does not own the physical leaf")
    written = os.write(descriptor, content)
    if type(written) is not int or written != len(content):
        _fail(f"LLVM wrapper write count mismatch: {path.name}")
    _verify_linux_alias_bytes(path, descriptor, content)
    # A path chmod would follow an alias swapped after publication.
    os.fchmod(descriptor, _WRAPPER_MODE)
    _verify_linux_alias_bytes(path, descriptor, content)


def _close_wrapper_parent(parent_descriptor: int) -> None:
    try:
        os.close(parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper parent close failed: {type(error).__name__}"
        ) from error


def _verify_wrapper_postclose(path: Path, content: bytes) -> None:
    try:
        closed = path.lstat()
        if not _physical_file(path) or not _admitted_wrapper_status(
            closed, len(content)
        ):
            _fail("LLVM wrapper changed after parent close")
        if not _stable_marker_descriptor(
            path, _marker_identity(closed), content
        ) or _marker_identity(path.lstat()) != _marker_identity(closed):
            _fail("LLVM wrapper changed after parent close")
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM wrapper postclose status failed: {type(error).__name__}"
        ) from error


def _existing_import_marker(root: Path, platform_id: str) -> bool:
    """Admit only an exact, singly linked marker or a truly absent leaf.

    Returns:
        True for an admitted existing marker and false for an absent marker.

    Raises:
        LlvmImportError: Existing marker inspection or admission fails.

    """
    marker = root / LLVM_IMPORT_MARKER
    try:
        _ = marker.lstat()
    except FileNotFoundError:
        return False
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM import marker status failed: {type(error).__name__}"
        ) from error
    if not _valid_marker(root, platform_id):
        _fail(
            "LLVM import marker already exists without exact physical identity"
        )
    return True


def _discard_owned_file(marker: Path, inode: tuple[int, int]) -> None:
    """Unlink only the same unique file inode opened by this writer."""
    try:
        current = marker.lstat()
    except FileNotFoundError:
        return
    if (
        _status_matches_inode(current, inode)
        and S_ISREG(current.st_mode)
        and current.st_nlink == 1
    ):
        marker.unlink()


def _open_physical_import_parent(root: Path, label: str) -> int:
    """Pin a native physical parent before publishing an import file.

    Returns:
        An open directory descriptor owned by the caller.

    """
    if not _physical_directory(root):
        _fail(f"{label} parent must be physical")
    initial, descriptor = _open_import_parent_descriptor(root, label)
    _verify_import_parent_descriptor(
        root, label, initial, descriptor=descriptor
    )
    return descriptor


def _open_import_parent_descriptor(
    root: Path, label: str
) -> tuple[os.stat_result, int]:
    try:
        initial = root.lstat()
        if type(initial) is not os.stat_result or not S_ISDIR(initial.st_mode):
            _fail(f"{label} parent status must be native")
        flags = (
            os.O_RDONLY
            | getattr(os, "O_DIRECTORY", 0)
            | getattr(os, "O_NOFOLLOW", 0)
        )
        descriptor = os.open(root, flags)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"{label} parent open failed: {type(error).__name__}"
        ) from error
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail(f"{label} parent descriptor must be native")
    return initial, descriptor


def _verify_import_parent_descriptor(
    root: Path, label: str, initial: os.stat_result, *, descriptor: int
) -> None:
    try:
        opened = os.fstat(descriptor)
        named = root.lstat()
        if not _physical_directory(root) or not _parent_receipts_match(
            opened, named, initial
        ):
            _fail(f"{label} parent descriptor does not match the path")
    except (
        LlvmImportError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            os.close(descriptor)
        if isinstance(error, LlvmImportError):
            raise
        raise LlvmImportError(
            f"{label} parent status failed: {type(error).__name__}"
        ) from error


def _write_import_marker(
    root: Path,
    platform_id: str,
    *,
    expected_parent_inode: tuple[int, int] | None = None,
) -> None:
    """Publish an exclusive marker inside the original physical stage.

    Marker publication and verification helper errors propagate.

    """
    _require_marker_parent(
        root, expected_parent_inode, phase="before publication"
    )
    if _existing_import_marker(root, platform_id):
        _require_marker_parent(
            root, expected_parent_inode, phase="during reuse"
        )
        return
    marker = root / LLVM_IMPORT_MARKER
    content = _marker_bytes(platform_id)
    original_parent = _native_directory_inode(root)
    if original_parent is None:
        _fail("LLVM import marker parent must be physical")
    parent_descriptor = (
        _open_physical_import_parent(root, "LLVM import marker")
        if os.name == _POSIX_HOST
        else None
    )
    try:
        _verify_marker_parent(root, parent_descriptor, expected_parent_inode)
        receipt = _publish_marker_leaf(marker, content, parent_descriptor)
        _verify_published_marker(root, platform_id, receipt)
    finally:
        _close_marker_parent(parent_descriptor)
    _verify_marker_postclose(
        root, platform_id, original_parent, receipt=receipt
    )


def _require_marker_parent(
    root: Path, expected: tuple[int, int] | None, *, phase: str
) -> None:
    if expected is not None and _native_directory_inode(root) != expected:
        _fail(f"LLVM import marker parent changed {phase}")


def _verify_marker_parent(
    root: Path, descriptor: int | None, expected: tuple[int, int] | None
) -> None:
    if expected is None:
        return
    if descriptor is None:
        # Non-POSIX hosts still require the original pathname parent.
        _require_marker_parent(root, expected, phase="before creation")
        return
    _verify_marker_descriptor_parent(root, descriptor, expected)


def _verify_marker_descriptor_parent(
    root: Path, descriptor: int, expected: tuple[int, int]
) -> None:
    try:
        parent_status = os.fstat(descriptor)
        if (
            not _status_matches_inode(parent_status, expected)
            or _native_directory_inode(root) != expected
        ):
            _fail("LLVM import marker parent changed before exclusive creation")
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import marker parent status failed: {error_type}"
        ) from error


def _open_exclusive_marker(marker: Path, parent_descriptor: int | None) -> int:
    flags = os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_BINARY", 0)
    try:
        descriptor = (
            os.open(marker.name, flags, 0o600, dir_fd=parent_descriptor)
            if parent_descriptor is not None
            else os.open(marker, flags, 0o600)
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import marker exclusive creation failed: {error_type}"
        ) from error
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail("LLVM import marker descriptor must be a native integer")
    return descriptor


def _owned_marker_inode(marker: Path, descriptor: int) -> tuple[int, int]:
    if not _owned_exclusive_descriptor(marker, descriptor):
        _fail("LLVM import marker descriptor does not own its physical leaf")
    opened = os.fstat(descriptor)
    if type(cast("object", opened)) is not os.stat_result:
        _fail("LLVM import marker descriptor status must be native")
    return opened.st_dev, opened.st_ino


@dataclass(frozen=True, slots=True)
class _MarkerWriteReceipt:
    inode: tuple[int, int] | None
    written: int
    expected_size: int


def _publish_marker_leaf(
    marker: Path, content: bytes, parent_descriptor: int | None
) -> _MarkerWriteReceipt:
    descriptor = _open_exclusive_marker(marker, parent_descriptor)
    progress = _MarkerWriteProgress()
    try:
        written = _write_and_close_marker(
            marker, descriptor, content, progress=progress
        )
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        _discard_failed_marker_write(marker, progress.inode)
        raise LlvmImportError(
            f"LLVM import marker write failed: {type(error).__name__}"
        ) from error
    return _MarkerWriteReceipt(progress.inode, written, len(content))


@dataclass(slots=True)
class _MarkerWriteProgress:
    inode: tuple[int, int] | None = None


def _write_and_close_marker(
    marker: Path,
    descriptor: int,
    content: bytes,
    *,
    progress: _MarkerWriteProgress,
) -> int:
    try:
        progress.inode = _owned_marker_inode(marker, descriptor)
        return os.write(descriptor, content)
    finally:
        os.close(descriptor)


def _discard_failed_marker_write(
    marker: Path, owned_inode: tuple[int, int] | None
) -> None:
    if owned_inode is not None:
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            _discard_owned_file(marker, owned_inode)


def _verify_published_marker(
    root: Path, platform_id: str, receipt: _MarkerWriteReceipt
) -> None:
    if (
        type(receipt.written) is int
        and receipt.written == receipt.expected_size
        and _valid_marker(root, platform_id)
    ):
        return
    if receipt.inode is not None:
        try:
            _discard_owned_file(root / LLVM_IMPORT_MARKER, receipt.inode)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            error_type = type(error).__name__
            reason = "LLVM marker write count mismatch; cleanup failed"
            raise LlvmImportError(f"{reason}: {error_type}") from error
    _fail("LLVM marker write count or content verification mismatch")


def _close_marker_parent(parent_descriptor: int | None) -> None:
    if parent_descriptor is None:
        return
    try:
        os.close(parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import marker parent close failed: {error_type}"
        ) from error


def _verify_marker_postclose(
    root: Path,
    platform_id: str,
    original_parent: tuple[int, int],
    *,
    receipt: _MarkerWriteReceipt,
) -> None:
    if _native_directory_inode(root) == original_parent and _valid_marker(
        root, platform_id
    ):
        return
    # Retire only the originally opened, unique leaf on postclose mutation.
    if (
        receipt.inode is not None
        and _native_directory_inode(root) == original_parent
    ):
        try:
            _discard_owned_file(root / LLVM_IMPORT_MARKER, receipt.inode)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            error_type = type(error).__name__
            raise LlvmImportError(
                f"LLVM marker postclose cleanup failed: {error_type}"
            ) from error
    _fail("LLVM import marker changed after parent close")


def _write_linux_aliases(root: Path) -> tuple[Path, ...]:
    aliases: list[Path] = []
    alias_root = root / "jig-bin"
    _create_physical_import_directory(
        alias_root, label="LLVM import staging aliases"
    )
    alias_inode = _native_directory_inode(alias_root)
    if alias_inode is None:
        _fail("LLVM wrapper alias parent must be physical")
    for tool in _TOOL_NAMES:
        alias = alias_root / f"{tool}.bin"
        _write_linux_alias(
            alias, _linux_wrapper(tool), expected_parent_inode=alias_inode
        )
        aliases.append(alias)
    return tuple(aliases)


def _validate_observation(observation: LlvmHostObservation) -> None:
    if observation.version != LLVM_VERSION:
        _fail(
            "".join((
                "host LLVM version mismatch: ",
                f"{observation.version} != {LLVM_VERSION}",
            ))
        )
    files = (
        observation.clang,
        observation.clang_tidy,
        observation.clang_format,
        observation.clang_cpp,
        observation.llvm,
    )
    if not all(_physical_file(path) for path in files):
        _fail("host LLVM observation has a missing or redirected tool")
    _ = _require_physical_resources(observation.resource_dir)


def _stage_linux_llvm(
    staged: Path,
    observation: LlvmHostObservation,
    *,
    expected_staged_inode: tuple[int, int] | None = None,
) -> None:
    tool_sources = (
        (Path("bin/clang"), observation.clang),
        (Path("bin/clang-tidy"), observation.clang_tidy),
        (Path("bin/clang-format"), observation.clang_format),
        (Path("lib/libLLVM.so.22.1"), observation.llvm),
        (Path("lib/libclang-cpp.so.22.1"), observation.clang_cpp),
    )
    source_resource_members = _require_physical_resources(
        observation.resource_dir
    )
    sources = dict(tool_sources)
    for relative, receipt in source_resource_members.items():
        if receipt[0] == 0:
            sources[Path("lib/clang/22") / relative] = (
                observation.resource_dir / relative
            )
    source_identities = {
        member: _import_source_identity(source)
        for member, source in sources.items()
    }
    for member, source in tool_sources:
        _copy_file(source, staged / member)
    _copy_resource_tree(
        observation.resource_dir,
        staged / "lib" / "clang" / "22",
    )
    _ = _write_linux_aliases(staged)
    _write_import_marker(
        staged, LINUX_PLATFORM, expected_parent_inode=expected_staged_inode
    )
    _verify_staged_linux_sources(
        staged,
        observation,
        _LinuxSourceInventory(
            source_resource_members, sources, source_identities
        ),
    )


@dataclass(frozen=True, slots=True)
class _LinuxSourceInventory:
    resource_members: dict[Path, tuple[int, ...]]
    sources: dict[Path, Path]
    source_identities: dict[Path, tuple[int, int, int, int, bytes]]


def _verify_staged_linux_sources(
    staged: Path,
    observation: LlvmHostObservation,
    inventory: _LinuxSourceInventory,
) -> None:
    # A late wrapper or marker callback must not establish a trusted stage
    # baseline merely because its modified bytes were captured in the digest.
    if not _valid_marker(staged, LINUX_PLATFORM) or not all(
        _valid_linux_wrapper(staged / "jig-bin" / f"{tool}.bin", tool)
        for tool in _TOOL_NAMES
    ):
        _fail("LLVM staged wrapper or marker changed during publication")
    # A marker callback can still change an earlier hardlinked source or
    # independently copied stage member. Recheck the original source bytes,
    # the published member bytes, and the complete resource inventories.
    _verify_staged_linux_inventory(
        staged, observation.resource_dir, inventory.resource_members
    )
    for member, source in inventory.sources.items():
        expected = inventory.source_identities[member]
        if (
            _import_source_identity(source) != expected
            or _import_source_identity(staged / member)[-1] != expected[-1]
        ):
            _fail(
                "LLVM staged source or destination changed before publication"
            )


def _verify_staged_linux_inventory(
    staged: Path, source: Path, expected: dict[Path, tuple[int, ...]]
) -> None:
    if _require_physical_resources(source) != expected:
        _fail("LLVM source resource inventory changed before publication")
    observed = _require_physical_resources(staged / "lib/clang/22")
    if expected.keys() != observed.keys() or any(
        expected[member][0] != observed[member][0] for member in expected
    ):
        _fail("LLVM staged resource inventory changed before publication")


def _linux_staging_receipt(staged: Path) -> _LinuxStagingReceipt:
    """Pin complete stage membership and byte digests across destination setup.

    Returns:
        The ordered staged membership and exact file receipts.

    """
    members = _require_physical_resources(staged)
    files = tuple(
        sorted(
            (relative, _import_source_identity(staged / relative))
            for relative, status in members.items()
            if status[0] == 0
        )
    )
    if _require_physical_resources(staged) != members:
        _fail("LLVM staged member inventory changed while taking byte receipt")
    return _LinuxStagingReceipt(tuple(sorted(members.items())), files)


def _admit_linux_import_staging(root: Path, staging: Path) -> None:
    """Fail closed before cleanup or writes through redirected staging paths."""
    _admit_linux_temporary_root(root)
    if staging.is_symlink() or staging.is_junction():
        _fail("LLVM import staging directory must not redirect")
    if staging.exists() and not _physical_directory(staging):
        _fail("LLVM import staging directory must be physical")


def _admit_linux_temporary_root(root: Path) -> None:
    root_inode = _native_directory_inode(root)
    if root_inode is None:
        _fail("LLVM import staging repository root must be physical")
    temporary_root = root / ".temp"
    if temporary_root.is_symlink() or temporary_root.is_junction():
        _fail("LLVM import staging root must not redirect")
    if not temporary_root.exists():
        _create_linux_temporary_root(temporary_root, root_inode)
    if not _physical_directory(temporary_root):
        _fail("LLVM import staging root must be a physical directory")


def _create_linux_temporary_root(
    temporary_root: Path, root_inode: tuple[int, int]
) -> None:
    try:
        _create_physical_import_directory(
            temporary_root,
            label="LLVM import staging root",
            expected_parent_inode=root_inode,
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import staging root creation failed: {error_type}"
        ) from error


@dataclass(frozen=True, slots=True)
class _DirectoryCreation:
    path: Path
    label: str
    expected_parent_inode: tuple[int, int] | None
    exist_ok: bool


def _create_physical_import_directory(
    path: Path,
    *,
    label: str,
    expected_parent_inode: tuple[int, int] | None = None,
    exist_ok: bool = False,
) -> None:
    """Create or admit a directory under its original pinned physical parent.

    Raises:
        LlvmImportError: Physical directory creation fails.

    """
    creation = _DirectoryCreation(path, label, expected_parent_inode, exist_ok)
    if not _MKDIR_SUPPORTS_DIR_FD:
        _mkdir_path_fallback(creation)
        return
    parent_descriptor = _open_physical_import_parent(path.parent, label)
    try:
        _mkdir_pinned_parent(creation, parent_descriptor)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"{label} directory creation failed: {type(error).__name__}"
        ) from error
    finally:
        _close_import_directory_parent(parent_descriptor, label)


def _mkdir_path_fallback(creation: _DirectoryCreation) -> None:
    path, label = creation.path, creation.label
    if os.supports_dir_fd:
        _fail(f"{label} requires native directory-descriptor mkdir support")
    # Windows has no dir_fd support; Linux stages require pinned parents.
    try:
        path.mkdir(exist_ok=creation.exist_ok)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"{label} directory creation failed: {type(error).__name__}"
        ) from error
    _verify_created_directory(path, label, creation.expected_parent_inode)


def _mkdir_pinned_parent(
    creation: _DirectoryCreation, parent_descriptor: int
) -> None:
    path, label = creation.path, creation.label
    opened = os.fstat(parent_descriptor)
    if type(opened) is not os.stat_result or not S_ISDIR(opened.st_mode):
        _fail(f"{label} parent descriptor status must be native")
    opened_inode = (opened.st_dev, opened.st_ino)
    if (
        creation.expected_parent_inode is not None
        and opened_inode != creation.expected_parent_inode
    ):
        _fail(f"{label} parent changed before directory creation")
    _mkdir_leaf(path, parent_descriptor, exist_ok=creation.exist_ok)
    _verify_created_directory(path, label, opened_inode)


def _mkdir_leaf(path: Path, parent_descriptor: int, *, exist_ok: bool) -> None:
    try:
        os.mkdir(path.name, dir_fd=parent_descriptor)
    except FileExistsError:
        if not exist_ok:
            raise


def _verify_created_directory(
    path: Path, label: str, expected_parent_inode: tuple[int, int] | None
) -> None:
    if (
        expected_parent_inode is not None
        and _native_directory_inode(path.parent) != expected_parent_inode
    ):
        _fail(f"{label} parent changed during directory creation")
    if _native_directory_inode(path) is None:
        _fail(f"{label} created directory must be physical")


def _close_import_directory_parent(parent_descriptor: int, label: str) -> None:
    try:
        os.close(parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"{label} parent close failed: {type(error).__name__}"
        ) from error


def _native_directory_inode(path: Path) -> tuple[int, int] | None:
    """Observe a real physical directory, or refuse an untrusted path.

    Returns:
        The native device and inode pair, or None for an inadmissible path.

    """
    try:
        if not _physical_directory(path):
            return None
        status = path.lstat()
    except OSError, ValueError, TypeError, RuntimeError:
        return None
    else:
        return (
            (status.st_dev, status.st_ino)
            if type(status) is os.stat_result and S_ISDIR(status.st_mode)
            else None
        )


def _owned_staging_safe_to_clean(
    staging: Path,
    staged: Path,
    owned_staging: tuple[int, int],
    *,
    owned_child: tuple[int, int] | None,
) -> bool:
    """Avoid recursively deleting an unowned substitute in the stage tree.

    Returns:
        Whether the stage tree still belongs to this provision operation.

    """
    return _native_directory_inode(staging) == owned_staging and (
        _owned_child_safe_to_clean(staged, owned_child)
    )


def _owned_child_safe_to_clean(
    staged: Path, owned_child: tuple[int, int] | None
) -> bool:
    try:
        _ = staged.lstat()
    except FileNotFoundError:
        return True
    except OSError, ValueError, TypeError, RuntimeError:
        return False
    return (
        owned_child is not None
        and _native_directory_inode(staged) == owned_child
    )


def _remove_pinned_import_contents(parent_fd: int) -> None:
    """Delete staged members only under physically pinned directory handles."""
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    # Do not trust replaceable scanner context hooks: an __exit__ returning
    # True can suppress an invalid staged-member rejection mid-cleanup.
    members = os.scandir(parent_fd)
    try:
        _remove_scanned_import_members(members, parent_fd, flags)
    except BaseException as primary:
        _close_failed_cleanup_scan(members, primary)
        raise
    else:
        _close_completed_cleanup_scan(members)


def _close_failed_cleanup_scan(
    members: _CleanupScanner, primary: BaseException
) -> None:
    try:
        receipt = members.close()
    except Exception as cleanup:  # ruff: ignore[blind-except]
        # A substituted scanner may fail with any ordinary host error;
        # preserve the original member rejection without formatting it.
        BaseException.add_note(
            primary,
            "LLVM staging cleanup scan close also failed: "
            + type(cleanup).__name__,
        )
    else:
        if receipt is not None:
            BaseException.add_note(
                primary, "LLVM staging cleanup scan close receipt invalid"
            )


def _close_completed_cleanup_scan(members: _CleanupScanner) -> None:
    try:
        receipt = members.close()
    except Exception as error:
        raise LlvmImportError(
            "LLVM staging cleanup scan close failed"
        ) from error
    if receipt is not None:
        _fail("LLVM staging cleanup scan close receipt must be native")


def _remove_scanned_import_members(
    members: Iterator[os.DirEntry[str]], parent_fd: int, flags: int
) -> None:
    # Drive the scanner's next method, not a substitute __iter__ hook.
    while True:
        try:
            member = next(members)
        except StopIteration:
            break
        _remove_import_member(member, parent_fd, flags)


def _remove_import_member(
    member: os.DirEntry[str], parent_fd: int, flags: int
) -> None:
    admitted = _admit_cleanup_member(member)
    expected_inode = admitted.st_dev, admitted.st_ino
    if S_ISDIR(admitted.st_mode):
        _remove_import_directory(
            member.name, parent_fd, flags, expected_inode=expected_inode
        )
    elif S_ISREG(admitted.st_mode):
        _remove_import_file(member.name, parent_fd, expected_inode)
    else:
        _reject_nonphysical_cleanup_member()


def _admit_cleanup_member(member: os.DirEntry[str]) -> os.stat_result:
    if type(cast("object", member)) is not os.DirEntry:
        _fail("LLVM staging cleanup member receipt must be native")
    name = member.name
    if not _native_child_name(name) or Path(name).name != name:
        _fail("LLVM staging cleanup member name must be a single leaf")
    admitted = member.stat(follow_symlinks=False)
    if type(admitted) is not os.stat_result:
        _fail("LLVM staging cleanup member status must be native")
    return admitted


def _reject_nonphysical_cleanup_member() -> Never:
    message = "LLVM staging cleanup member must be a physical file or directory"
    _fail(message)


def _status_matches_inode(
    status: os.stat_result, expected_inode: tuple[int, int] | None
) -> bool:
    return (
        type(cast("object", status)) is os.stat_result
        and (status.st_dev, status.st_ino) == expected_inode
    )


def _directory_matches_inode(
    status: os.stat_result, expected_inode: tuple[int, int] | None
) -> bool:
    return (
        type(cast("object", status)) is os.stat_result
        and S_ISDIR(status.st_mode)
        and (status.st_dev, status.st_ino) == expected_inode
    )


def _remove_import_directory(
    name: str, parent_fd: int, flags: int, *, expected_inode: tuple[int, int]
) -> None:
    child_fd: int | None = None
    try:
        child_fd = os.open(name, flags, dir_fd=parent_fd)
        if type(cast("object", child_fd)) is not int or child_fd < 0:
            _fail("LLVM staging cleanup member descriptor must be native")
        opened = os.fstat(child_fd)
        if not _directory_matches_inode(opened, expected_inode):
            _fail("LLVM staging cleanup member changed before recursion")
        _remove_pinned_import_contents(child_fd)
        _remove_owned_import_directory(name, parent_fd, expected_inode)
    finally:
        if type(child_fd) is int and child_fd >= 0:
            os.close(child_fd)


def _remove_owned_import_directory(
    name: str, parent_fd: int, expected_inode: tuple[int, int]
) -> None:
    named = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
    if not _directory_matches_inode(named, expected_inode):
        _fail("LLVM staging cleanup member changed before removal")
    receipt = os.rmdir(name, dir_fd=parent_fd)
    if receipt is not None:
        _fail("LLVM staging cleanup member removal receipt must be native")


def _remove_import_file(
    name: str, parent_fd: int, expected_inode: tuple[int, int]
) -> None:
    named = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
    if not _status_matches_inode(named, expected_inode) or not S_ISREG(
        named.st_mode
    ):
        _fail("LLVM staging cleanup file changed before unlink")
    receipt = os.unlink(name, dir_fd=parent_fd)
    if receipt is not None:
        _fail("LLVM staging cleanup unlink receipt must be native")


@dataclass(slots=True)
class _StagingCleanup:
    staging: Path
    staged: Path
    owned_staging: tuple[int, int]
    owned_child: tuple[int, int] | None
    descriptors: list[int]


def _cleanup_owned_linux_staging(
    staging: Path,
    staged: Path,
    owned_staging: tuple[int, int],
    *,
    owned_child: tuple[int, int] | None,
) -> None:
    """Remove only the owned staging tree through pinned directory handles.

    Raises:
        LlvmImportError: Owned stage cleanup fails.

    """
    if cast("str", os.name) != _POSIX_HOST:
        # Linux import is used on Linux; keep legacy simulation support on
        # hosts without descriptor-relative directory operations.
        shutil.rmtree(staging)
        return
    cleanup = _StagingCleanup(staging, staged, owned_staging, owned_child, [])
    try:
        _cleanup_pinned_stage(cleanup)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM staging cleanup failed: {type(error).__name__}"
        ) from error
    finally:
        _close_cleanup_descriptors(cleanup.descriptors)


def _cleanup_pinned_stage(cleanup: _StagingCleanup) -> None:
    parent_fd = _open_physical_import_parent(
        cleanup.staging.parent, "LLVM staging cleanup"
    )
    cleanup.descriptors.append(parent_fd)
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    staging_fd = _open_cleanup_stage(cleanup, parent_fd, flags)
    _cleanup_staged_child(cleanup, staging_fd, flags)
    _remove_cleanup_stage(cleanup, parent_fd)


def _open_cleanup_stage(
    cleanup: _StagingCleanup, parent_fd: int, flags: int
) -> int:
    staging_fd = os.open(cleanup.staging.name, flags, dir_fd=parent_fd)
    cleanup.descriptors.append(staging_fd)
    if type(cast("object", staging_fd)) is not int or staging_fd < 0:
        _fail("LLVM staging cleanup directory descriptor must be native")
    opened = os.fstat(staging_fd)
    if (
        not _directory_matches_inode(opened, cleanup.owned_staging)
        or _native_directory_inode(cleanup.staging) != cleanup.owned_staging
    ):
        _fail("LLVM staging cleanup directory identity changed")
    return staging_fd


def _cleanup_staged_child(
    cleanup: _StagingCleanup, staging_fd: int, flags: int
) -> None:
    name = cleanup.staged.name
    try:
        child = os.stat(name, dir_fd=staging_fd, follow_symlinks=False)
    except FileNotFoundError:
        return
    if not _directory_matches_inode(child, cleanup.owned_child):
        _fail("LLVM staging cleanup child identity changed")
    child_fd = _open_cleanup_child(cleanup, staging_fd, flags)
    _remove_pinned_import_contents(child_fd)
    _remove_cleanup_child(cleanup, staging_fd)


def _open_cleanup_child(
    cleanup: _StagingCleanup, staging_fd: int, flags: int
) -> int:
    child_fd = os.open(cleanup.staged.name, flags, dir_fd=staging_fd)
    cleanup.descriptors.append(child_fd)
    if type(cast("object", child_fd)) is not int or child_fd < 0:
        _fail("LLVM staging cleanup child descriptor must be native")
    opened_child = os.fstat(child_fd)
    if not _directory_matches_inode(opened_child, cleanup.owned_child):
        _fail("LLVM staging cleanup child descriptor identity changed")
    return child_fd


def _remove_cleanup_child(cleanup: _StagingCleanup, staging_fd: int) -> None:
    name = cleanup.staged.name
    named_child = os.stat(name, dir_fd=staging_fd, follow_symlinks=False)
    if not _status_matches_inode(named_child, cleanup.owned_child):
        _fail("LLVM staging cleanup child changed during removal")
    child_receipt = os.rmdir(name, dir_fd=staging_fd)
    if child_receipt is not None:
        _fail("LLVM staging cleanup child removal receipt must be native")


def _remove_cleanup_stage(cleanup: _StagingCleanup, parent_fd: int) -> None:
    if _native_directory_inode(cleanup.staging) != cleanup.owned_staging:
        _fail("LLVM staging cleanup directory changed before removal")
    name = cleanup.staging.name
    final_status = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
    if not _status_matches_inode(final_status, cleanup.owned_staging):
        _fail("LLVM staging cleanup original directory was replaced")
    receipt = os.rmdir(name, dir_fd=parent_fd)
    if receipt is not None:
        _fail("LLVM staging cleanup removal receipt must be native")
    try:
        _ = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
    except FileNotFoundError:
        return
    _fail("LLVM staging cleanup did not remove the owned directory")


def _close_cleanup_descriptors(descriptors: list[int]) -> None:
    for descriptor in reversed(descriptors):
        if type(descriptor) is int and descriptor >= 0:
            try:
                os.close(descriptor)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                error_type = type(error).__name__
                raise LlvmImportError(
                    f"LLVM staging cleanup close failed: {error_type}"
                ) from error


def _require_absent_import_destination(destination: Path) -> None:
    """Reject late occupancy using native leaf status before publication.

    Raises:
        LlvmImportError: Destination absence cannot be established.

    """
    try:
        _ = destination.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM import destination status failed: {type(error).__name__}"
        ) from error
    _fail("LLVM import destination became occupied before publication")


def _ensure_physical_import_parent(root: Path) -> Path:
    """Create and admit the final destination without following parent aliases.

    Returns:
        The admitted physical destination parent.

    """
    parent_inode = _native_directory_inode(root)
    if parent_inode is None:
        _fail("LLVM import destination repository root must be physical")
    parent = root
    for component in (".dependencies", "llvm"):
        child = parent / component
        _create_physical_import_directory(
            child,
            label="LLVM import destination parent",
            expected_parent_inode=parent_inode,
            exist_ok=True,
        )
        child_inode = _native_directory_inode(child)
        if child_inode is None:
            _fail("LLVM import destination parent must be physical")
        parent, parent_inode = child, child_inode
    return parent


def _rename_linux_import_no_replace(
    source: Path, destination: str, *, src_dir_fd: int, dst_dir_fd: int
) -> None:
    """Atomically move a Linux import without replacing an occupied leaf.

    Linux renameat2 with RENAME_NOREPLACE is required: os.replace can erase a
    concurrently inserted empty directory after our last absence check.

    Raises:
        LlvmImportError: Native no-replace publication is unavailable.

    """
    _verify_rename_source_parent(source, src_dir_fd)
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
        raise LlvmImportError(
            "LLVM import requires native Linux no-replace directory rename"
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
            os.fsencode(source.name),
            dst_dir_fd,
            os.fsencode(destination),
            _LINUX_RENAME_NOREPLACE,
        ),
    )
    _verify_rename_result(result)


def _verify_rename_source_parent(source: Path, descriptor: int) -> None:
    opened_source_parent = os.fstat(descriptor)
    if type(
        opened_source_parent
    ) is not os.stat_result or _native_directory_inode(source.parent) != (
        opened_source_parent.st_dev,
        opened_source_parent.st_ino,
    ):
        _fail("LLVM import staging source parent changed before rename")


def _verify_rename_result(result: object) -> None:
    if type(result) is not int:
        _fail("LLVM import rename receipt must be a native integer")
    if result != 0:
        error_number = ctypes.get_errno()
        if error_number == errno.EEXIST:
            _fail("LLVM import destination became occupied during publication")
        raise OSError(
            error_number, "LLVM import no-replace directory rename failed"
        )


@dataclass(frozen=True, slots=True)
class _LinuxPublication:
    parent: Path
    staged: Path
    destination: Path
    expected_stage_receipt: _LinuxStagingReceipt | None


def _publish_linux_import(
    root: Path,
    staged: Path,
    destination: Path,
    *,
    expected_stage_receipt: _LinuxStagingReceipt | None = None,
) -> None:
    """Pin destination and reattest production staging before final rename.

    Raises:
        LlvmImportError: Physical import publication fails.

    """
    parent = _ensure_physical_import_parent(root)
    plan = _LinuxPublication(
        parent, staged, destination, expected_stage_receipt
    )
    descriptor = _open_publication_parent(parent)
    try:
        _publish_pinned_linux_import(plan, descriptor)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination publication failed: {error_type}"
        ) from error
    finally:
        _close_publication_descriptor(
            descriptor, "LLVM import destination parent"
        )


def _open_publication_parent(parent: Path) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        descriptor = os.open(parent, flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import destination parent open failed: {error_type}"
        ) from error
    if type(cast("object", descriptor)) is not int or descriptor < 0:
        _fail("LLVM import destination parent descriptor must be native")
    return descriptor


def _publish_pinned_linux_import(
    plan: _LinuxPublication, descriptor: int
) -> None:
    opened_inode = _verify_publication_parent(plan.parent, descriptor)
    _require_absent_import_destination(plan.destination)
    _require_absent_pinned_destination(plan.destination, descriptor)
    staged_inode = _native_directory_inode(plan.staged)
    if staged_inode is None:
        _fail("LLVM import staging source must be physical")
    published = _publish_pinned_stage(plan, descriptor, staged_inode)
    if _native_directory_inode(plan.parent) != opened_inode:
        _fail("LLVM import destination parent changed during publication")
    if (
        published is not None
        or _native_directory_inode(plan.destination) != staged_inode
        or _native_directory_inode(plan.staged) is not None
    ):
        _fail("LLVM import destination publication did not move staged inode")


def _verify_publication_parent(
    parent: Path, descriptor: int
) -> tuple[int, int]:
    opened = os.fstat(descriptor)
    named = parent.lstat()
    if not _physical_directory(parent) or not _same_publication_parent(
        opened, named
    ):
        _fail("LLVM import destination parent descriptor mismatch")
    return opened.st_dev, opened.st_ino


def _same_publication_parent(
    opened: os.stat_result, named: os.stat_result
) -> bool:
    if (
        type(cast("object", opened)) is not os.stat_result
        or type(cast("object", named)) is not os.stat_result
    ):
        return False
    return S_ISDIR(opened.st_mode) and (opened.st_dev, opened.st_ino) == (
        named.st_dev,
        named.st_ino,
    )


def _require_absent_pinned_destination(
    destination: Path, descriptor: int
) -> None:
    try:
        _ = os.stat(destination.name, dir_fd=descriptor, follow_symlinks=False)
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM import destination status failed: {type(error).__name__}"
        ) from error
    _fail("LLVM import destination became occupied before publication")


def _publish_pinned_stage(
    plan: _LinuxPublication, descriptor: int, staged_inode: tuple[int, int]
) -> object:
    source_parent_fd = _open_physical_import_parent(
        plan.staged.parent, "LLVM import staging source"
    )
    try:
        _verify_pinned_publication_source(plan, source_parent_fd, staged_inode)
        return _rename_linux_import_no_replace(
            plan.staged,
            plan.destination.name,
            src_dir_fd=source_parent_fd,
            dst_dir_fd=descriptor,
        )
    finally:
        _close_publication_descriptor(
            source_parent_fd, "LLVM import staging source parent"
        )


def _verify_pinned_publication_source(
    plan: _LinuxPublication,
    source_parent_fd: int,
    staged_inode: tuple[int, int],
) -> None:
    source_status = os.stat(
        plan.staged.name, dir_fd=source_parent_fd, follow_symlinks=False
    )
    if not _directory_matches_inode(source_status, staged_inode):
        _fail("LLVM import staging source changed before rename")
    if (
        plan.expected_stage_receipt is not None
        and _linux_staging_receipt(plan.staged) != plan.expected_stage_receipt
    ):
        _fail("LLVM staged contents changed before publication")


def _close_publication_descriptor(descriptor: int, label: str) -> None:
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(f"{label} close failed: {error_type}") from error


def _revoke_owned_linux_import_marker(
    destination: Path,
    expected_directory: tuple[int, int],
    expected_marker: tuple[int, int],
) -> None:
    """Revoke our published marker without unlinking a substituted file.

    Raises:
        LlvmImportError: Owned marker revocation fails.

    """
    if _native_directory_inode(destination) != expected_directory:
        return
    descriptor = _open_physical_import_parent(
        destination, "LLVM published marker revocation"
    )
    try:
        _verify_revocation_parent(destination, descriptor, expected_directory)
        _revoke_pinned_marker(descriptor, expected_marker)
    except LlvmImportError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"LLVM published marker revocation failed: {type(error).__name__}"
        ) from error
    finally:
        _close_publication_descriptor(
            descriptor, "LLVM published marker revocation"
        )


def _verify_revocation_parent(
    destination: Path, descriptor: int, expected_directory: tuple[int, int]
) -> None:
    opened = os.fstat(descriptor)
    if (
        not _status_matches_inode(opened, expected_directory)
        or _native_directory_inode(destination) != expected_directory
    ):
        _fail("LLVM published marker parent changed before revocation")


def _revoke_pinned_marker(
    descriptor: int, expected_marker: tuple[int, int]
) -> None:
    name = LLVM_IMPORT_MARKER
    try:
        current = os.stat(name, dir_fd=descriptor, follow_symlinks=False)
    except FileNotFoundError:
        return
    if (
        not _status_matches_inode(current, expected_marker)
        or not S_ISREG(current.st_mode)
        or current.st_nlink != 1
    ):
        return
    result = os.unlink(name, dir_fd=descriptor)
    if result is not None:
        _fail("LLVM published marker revocation returned nonnative receipt")
    _verify_marker_revocation(name, descriptor, expected_marker)


def _verify_marker_revocation(
    name: str, descriptor: int, expected_marker: tuple[int, int]
) -> None:
    try:
        remaining = os.stat(name, dir_fd=descriptor, follow_symlinks=False)
    except FileNotFoundError:
        return
    if _status_matches_inode(remaining, expected_marker):
        _fail("LLVM published marker revocation did not remove owned file")


def _reattest_published_linux_import(
    destination: Path,
    expected_directory: tuple[int, int],
    expected_receipt: _LinuxStagingReceipt,
) -> None:
    """Check all published member bytes after final cleanup callbacks.

    Raises:
        LlvmImportError: Published resource verification fails.

    """
    marker_receipts = tuple(
        receipt
        for relative, receipt in expected_receipt.members
        if relative == Path(LLVM_IMPORT_MARKER)
    )
    if len(marker_receipts) != 1 or marker_receipts[0][0] != 0:
        _fail("LLVM published marker was not included in staging receipt")
    marker = marker_receipts[0]
    try:
        if (
            _native_directory_inode(destination) != expected_directory
            or _linux_staging_receipt(destination) != expected_receipt
        ):
            _fail("LLVM published contents drifted after staging cleanup")
    except LlvmImportError as error:
        _revoke_owned_linux_import_marker(
            destination, expected_directory, (marker[1], marker[2])
        )
        raise LlvmImportError(
            "LLVM published contents drifted after staging cleanup"
        ) from error


def import_linux_llvm(root: Path, observation: LlvmHostObservation) -> Path:
    """Import one exact Linux LLVM runtime into repository-local state.

    Returns:
        Repository-local LLVM root after atomic import or exact reuse.

    Raises:
        LlvmImportError: LLVM runtime import or publication fails.

    """
    root = _anchor_llvm_path(root)
    observation = _anchor_linux_observation(observation)
    _validate_observation(observation)
    destination = root / LLVM_ROOT
    if _runtime_ready(destination, LINUX_PLATFORM):
        return destination
    if (
        destination.exists()
        or destination.is_symlink()
        or destination.is_junction()
    ):
        raise LlvmImportError(
            "repository-local LLVM exists without the exact import marker"
        )
    staging = _prepare_linux_import_staging(root)
    progress = _LinuxImportProgress(staging, staging / "llvm", destination)
    try:
        _create_linux_import_stage(progress, observation)
        _publish_linux_import_stage(root, progress)
    finally:
        _finalize_linux_import(progress)
    return destination


def _anchor_linux_observation(
    observation: LlvmHostObservation,
) -> LlvmHostObservation:
    # An admitted host observation may also have been supplied relative to
    # the caller's cwd. Pin its files before filesystem/probe callbacks run.
    return replace(
        observation,
        clang=_anchor_llvm_path(observation.clang),
        clang_tidy=_anchor_llvm_path(observation.clang_tidy),
        clang_format=_anchor_llvm_path(observation.clang_format),
        clang_cpp=_anchor_llvm_path(observation.clang_cpp),
        llvm=_anchor_llvm_path(observation.llvm),
        resource_dir=_anchor_llvm_path(observation.resource_dir),
    )


def _prepare_linux_import_staging(root: Path) -> Path:
    staging = root / ".temp" / "llvm-import-linux-x86_64"
    _admit_linux_import_staging(root, staging)
    _require_absent_linux_staging(staging)
    _admit_linux_import_staging(root, staging)
    return staging


def _require_absent_linux_staging(staging: Path) -> None:
    try:
        _ = staging.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"LLVM import staging occupancy status failed: {error_type}"
        ) from error
    _fail("LLVM import staging is occupied without an ownership receipt")


@dataclass(slots=True)
class _LinuxImportProgress:
    staging: Path
    staged: Path
    destination: Path
    owned_staging: tuple[int, int] | None = None
    owned_child: tuple[int, int] | None = None
    published_receipt: _LinuxStagingReceipt | None = None


def _create_linux_import_stage(
    progress: _LinuxImportProgress, observation: LlvmHostObservation
) -> None:
    _create_physical_import_directory(
        progress.staging, label="LLVM import staging exclusive creation"
    )
    progress.owned_staging = _native_directory_inode(progress.staging)
    if progress.owned_staging is None:
        _fail("LLVM import staging directory must be physical")
    _create_physical_import_directory(
        progress.staged, label="LLVM import staging child"
    )
    progress.owned_child = _native_directory_inode(progress.staged)
    if progress.owned_child is None:
        _fail("LLVM import staging child must be physical")
    _stage_linux_llvm(
        progress.staged, observation, expected_staged_inode=progress.owned_child
    )


def _verify_linux_stage_identity(
    progress: _LinuxImportProgress, phase: str
) -> None:
    if (
        _native_directory_inode(progress.staging) != progress.owned_staging
        or _native_directory_inode(progress.staged) != progress.owned_child
    ):
        _fail(f"LLVM import staging identity changed before {phase}")


def _publish_linux_import_stage(
    root: Path, progress: _LinuxImportProgress
) -> None:
    _verify_linux_stage_identity(progress, "receipt")
    staged_receipt = _linux_staging_receipt(progress.staged)
    _admit_linux_import_staging(root, progress.staging)
    _verify_linux_stage_identity(progress, "publication")
    _publish_linux_import(
        root,
        progress.staged,
        progress.destination,
        expected_stage_receipt=staged_receipt,
    )
    progress.published_receipt = staged_receipt


def _finalize_linux_import(progress: _LinuxImportProgress) -> None:
    try:
        if progress.owned_staging is not None and _owned_staging_safe_to_clean(
            progress.staging,
            progress.staged,
            progress.owned_staging,
            owned_child=progress.owned_child,
        ):
            _cleanup_owned_linux_staging(
                progress.staging,
                progress.staged,
                progress.owned_staging,
                owned_child=progress.owned_child,
            )
    finally:
        if (
            progress.published_receipt is not None
            and progress.owned_child is not None
        ):
            _reattest_published_linux_import(
                progress.destination,
                progress.owned_child,
                progress.published_receipt,
            )


def _windows_alias_ready(source: Path, alias: Path) -> bool:
    """Reject a copied PE alias that no longer matches its physical source.

    Returns:
        Whether the alias and source still have matching bytes and physical
        identities.

    """
    if not _physical_file(source) or not _physical_file(alias):
        return False
    try:
        return _compare_windows_alias(source, alias)
    except LlvmImportError, OSError, ValueError, TypeError, RuntimeError:
        return False


def _compare_windows_alias(source: Path, alias: Path) -> bool:
    source_stat = source.lstat()
    alias_stat = alias.lstat()
    source_id = _marker_identity(source_stat)
    alias_id = _marker_identity(alias_stat)
    same_inode = (source_stat.st_dev, source_stat.st_ino) == (
        alias_stat.st_dev,
        alias_stat.st_ino,
    )
    expected_links = 2 if same_inode else 1
    if (
        source_stat.st_size != alias_stat.st_size
        or source_stat.st_nlink != expected_links
        or alias_stat.st_nlink != expected_links
    ):
        return False
    if not same_inode:
        # Buffered Path.open follows a late FIFO or redirection and can
        # block indefinitely. Reuse bounded no-follow/nonblocking native
        # descriptors and attest their named physical identities.
        _require_matching_resource_bytes(
            source,
            alias,
            source_receipt=_resource_member_receipt(source),
            destination_receipt=_resource_member_receipt(alias),
        )
    return (
        _physical_file(source)
        and _physical_file(alias)
        and _marker_identity(source.lstat()) == source_id
        and _marker_identity(alias.lstat()) == alias_id
    )


def _require_matching_windows_alias(source: Path, alias: Path) -> None:
    if not _windows_alias_ready(source, alias):
        reason = "Windows LLVM alias mismatch or borrowed physical identity"
        _fail(f"{reason}: {alias}")


def _admit_windows_alias(source: Path, alias: Path) -> bool:
    """Require a physical matching alias, or prove its leaf truly absent.

    Returns:
        True for a matching existing alias and false for an absent leaf.

    Raises:
        LlvmImportError: Windows alias inspection or admission fails.

    """
    if not _physical_file(source):
        _fail(f"Windows LLVM source tool must be physical: {source}")
    try:
        status = alias.lstat()
    except FileNotFoundError:
        return False
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise LlvmImportError(
            f"Windows LLVM alias status failed: {type(error).__name__}"
        ) from error
    if type(status) is not os.stat_result:
        _fail("Windows LLVM alias status must be native")
    _require_matching_windows_alias(source, alias)
    return True


def _windows_alias_directory(root: Path) -> Path:
    """Verify Windows root and alias directory without following redirects.

    Returns:
        Physical or truly absent directory intended for neutral aliases.

    Raises:
        LlvmImportError: Windows alias directory admission fails.

    """
    if not _physical_directory(root):
        _fail("Windows LLVM bundle root must be physical")
    alias_root = root / "jig-bin"
    try:
        status = alias_root.lstat()
    except FileNotFoundError:
        return alias_root
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        error_type = type(error).__name__
        raise LlvmImportError(
            f"Windows LLVM alias directory status failed: {error_type}"
        ) from error
    if type(status) is not os.stat_result or not _physical_directory(
        alias_root
    ):
        _fail("Windows LLVM alias directory must not redirect")
    return alias_root


def write_windows_llvm_aliases(root: Path) -> tuple[Path, ...]:
    """Create neutral aliases from an existing exact Windows LLVM bundle.

    Returns:
        Neutral aliases containing the exact existing Windows PE bytes.

    """
    root = _anchor_llvm_path(root)
    plan = _prepare_windows_aliases(root)
    alias_inode = _create_windows_alias_directory(plan)
    _copy_windows_aliases(plan, alias_inode)
    _verify_windows_aliases_before_marker(plan)
    _write_import_marker(
        root, WINDOWS_PLATFORM, expected_parent_inode=plan.root_inode
    )
    _verify_windows_aliases_after_marker(plan, alias_inode)
    return tuple(alias for _, alias in plan.pairs)


@dataclass(frozen=True, slots=True)
class _WindowsAliasPlan:
    root: Path
    alias_root: Path
    root_inode: tuple[int, int]
    existing_alias_inode: tuple[int, int] | None
    pairs: tuple[tuple[Path, Path], ...]
    existing: tuple[bool, ...]
    source_identities: tuple[tuple[int, int, int, int, bytes], ...]


def _prepare_windows_aliases(root: Path) -> _WindowsAliasPlan:
    alias_root = _windows_alias_directory(root)
    root_inode = _native_directory_inode(root)
    if root_inode is None:
        _fail("Windows LLVM bundle root must be physical")
    existing_alias_inode = _native_directory_inode(alias_root)
    pairs = tuple(
        (
            root / "bin" / f"{tool}.exe",
            alias_root / f"{tool}.bin",
        )
        for tool in _TOOL_NAMES
    )
    # Check existing markers and aliases before publishing any new aliases.
    _ = _existing_import_marker(root, WINDOWS_PLATFORM)
    existing = tuple(starmap(_admit_windows_alias, pairs))
    # Alias-directory setup and each copy are untrusted callbacks. Pin the
    # original PE content before either phase, not just before marker writes.
    source_identities = tuple(
        _import_source_identity(source) for source, _ in pairs
    )
    return _WindowsAliasPlan(
        root,
        alias_root,
        root_inode,
        existing_alias_inode,
        pairs,
        existing,
        source_identities,
    )


def _create_windows_alias_directory(plan: _WindowsAliasPlan) -> tuple[int, int]:
    _create_physical_import_directory(
        plan.alias_root,
        label="Windows LLVM alias directory",
        expected_parent_inode=plan.root_inode,
        exist_ok=plan.existing_alias_inode is not None,
    )
    alias_inode = _native_directory_inode(plan.alias_root)
    if alias_inode is None or (
        plan.existing_alias_inode is not None
        and alias_inode != plan.existing_alias_inode
    ):
        _fail("Windows LLVM alias directory changed during creation")
    return alias_inode


def _copy_windows_aliases(
    plan: _WindowsAliasPlan, alias_inode: tuple[int, int]
) -> None:
    for (source, alias), present in zip(plan.pairs, plan.existing, strict=True):
        if _native_directory_inode(plan.root) != plan.root_inode:
            _fail("Windows LLVM bundle root changed during alias publication")
        if not present:
            _copy_file(source, alias, expected_parent_inode=alias_inode)


def _windows_sources_unchanged(plan: _WindowsAliasPlan) -> bool:
    return not any(
        _import_source_identity(source) != admitted
        for (source, _), admitted in zip(
            plan.pairs, plan.source_identities, strict=True
        )
    )


def _verify_windows_aliases_before_marker(plan: _WindowsAliasPlan) -> None:
    if not all(starmap(_windows_alias_ready, plan.pairs)):
        _fail("Windows LLVM alias evidence changed before marker publication")
    if _native_directory_inode(plan.root) != plan.root_inode:
        _fail("Windows LLVM bundle root changed before marker publication")
    # Hardlinked aliases may share a mutated source inode and still agree
    # byte-for-byte. Recheck the original pinned PE receipts before the marker.
    if not _windows_sources_unchanged(plan):
        _fail("Windows LLVM original source changed during alias publication")


def _windows_alias_marker_paths_match(
    plan: _WindowsAliasPlan, alias_inode: tuple[int, int]
) -> bool:
    return (
        _native_directory_inode(plan.root) == plan.root_inode
        and _native_directory_inode(plan.alias_root) == alias_inode
        and _valid_marker(plan.root, WINDOWS_PLATFORM)
    )


def _verify_windows_aliases_after_marker(
    plan: _WindowsAliasPlan, alias_inode: tuple[int, int]
) -> None:
    if (
        not _windows_alias_marker_paths_match(plan, alias_inode)
        or not all(starmap(_windows_alias_ready, plan.pairs))
        or not _windows_sources_unchanged(plan)
    ):
        _fail(
            "Windows LLVM alias, source, or marker changed during publication"
        )


def inspect_llvm(root: Path, platform_id: str) -> LlvmReadiness:
    """Inspect neutral LLVM validation aliases for one supported host.

    Returns:
        Readiness plus the canonical neutral Clang alias path.

    """
    root = _anchor_llvm_path(root)
    llvm_root = root / LLVM_ROOT
    alias_root = llvm_root / "jig-bin"
    clang = alias_root / "clang.bin"
    ready = _runtime_ready(llvm_root, platform_id)
    detail = (
        "exact neutral LLVM 22.1.8 aliases are present"
        if ready
        else "exact neutral LLVM 22.1.8 aliases are absent"
    )
    return LlvmReadiness(ready=ready, path=clang, detail=detail)


def _capture(arguments: list[str]) -> str | None:
    """Observe a native host tool only through its exact process receipt.

    Returns:
        Nonempty admitted command output, or None if discovery fails.

    """
    try:
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            arguments.copy(),
            check=False,
            capture_output=True,
            shell=False,
            text=True,
            timeout=_HOST_CAPTURE_TIMEOUT_SECONDS,
        )
    except OSError, ValueError, TypeError, RuntimeError, sp.TimeoutExpired:
        return None
    if not _capture_receipt_matches(completed, arguments):
        return None
    output = (
        completed.stdout
        if _capture_preserves_text(arguments)
        else completed.stdout.strip()
    )
    return output or None


def _capture_receipt_matches(
    completed: sp.CompletedProcess[str], arguments: list[str]
) -> bool:
    if type(completed) is not sp.CompletedProcess:
        return False
    if not _capture_arguments_match(cast("object", completed.args), arguments):
        return False
    return (
        _capture_successful_text(completed)
        and max(len(completed.stdout), len(completed.stderr))
        <= _HOST_MAX_CAPTURE_CHARS
    )


def _capture_arguments_match(
    receipt_args: object, arguments: list[str]
) -> bool:
    if type(receipt_args) is not list:
        return False
    argv = cast("list[object]", receipt_args)
    return (
        len(argv) == len(arguments)
        and all(type(argument) is str for argument in argv)
        and argv == arguments
    )


def _capture_successful_text(completed: sp.CompletedProcess[str]) -> bool:
    if (
        type(completed.returncode) is not int
        or type(completed.stdout) is not str
        or type(completed.stderr) is not str
    ):
        return False
    return completed.returncode == 0 and not completed.stderr


def _capture_preserves_text(arguments: list[str]) -> bool:
    # Host version, resource-root, and loader receipts are authority evidence;
    # trimming could silently erase malformed padding or control separators.
    exact_options = ("--version", "-print-resource-dir")
    if len(arguments) == _ONE_ARGUMENT_COMMAND_LENGTH:
        return arguments[1] in exact_options or arguments[0] == _LOADER_TOOL
    return len(arguments) == _TWO_ARGUMENT_COMMAND_LENGTH and arguments[1:] == [
        "--no-default-config",
        "--version",
    ]


def _resolve_observed_file(reported: str) -> Path | None:
    try:
        path = Path(reported)
        if not path.is_absolute():
            return None
        resolved = path.resolve(strict=True)
        return (
            resolved
            if str(resolved).isprintable() and _physical_file(resolved)
            else None
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return None


def _observed_tool(name: str) -> Path | None:
    """Return a native physical host tool or mark optional discovery absent.

    Returns:
        An admitted physical executable path, or None when unavailable.

    """
    try:
        resolved = shutil.which(name)
        return (
            _resolve_observed_file(resolved)
            if type(resolved) is str and resolved and resolved.isprintable()
            else None
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return None


def _loader_mapping_path(output: str, soname: str) -> str | None:
    # GNU ldd emits printable text, indentation tabs, and line feeds. Reject
    # other separators rather than letting splitlines hide a forged record.
    output = output.replace("\r\n", "\n")
    if any(
        not character.isprintable()
        and character not in _LOADER_OUTPUT_WHITESPACE
        for character in output
    ):
        return None
    prefix = f"{soname} => "
    # Detect noncanonical whitespace variants as duplicate mappings.
    mapping_prefix = re.compile(rf"^{re.escape(soname)}[ \t]*=>")
    stripped_lines = (line.strip() for line in output.splitlines())
    matches = [line for line in stripped_lines if mapping_prefix.match(line)]
    if len(matches) != 1 or not matches[0].startswith(prefix):
        return None
    mapping = matches[0].removeprefix(prefix)
    # Require the address trailer; keep legitimate parenthesized paths.
    parsed = re.fullmatch(r"(/.+) \(0x[0-9a-fA-F]+\)", mapping)
    return parsed.group(1) if parsed is not None else None


def _ldd_library(executable: Path, soname: str) -> Path | None:
    output = _capture(["ldd", str(executable)])
    if output is None:
        return None
    reported = _loader_mapping_path(output, soname)
    return (
        _resolve_observed_file(reported)
        if reported is not None and reported.isprintable()
        else None
    )


def _linux_tool_paths() -> tuple[Path, Path, Path] | None:
    clang = _observed_tool("clang")
    clang_tidy = _observed_tool("clang-tidy")
    clang_format = _observed_tool("clang-format")
    if clang is None or clang_tidy is None or clang_format is None:
        return None
    return clang, clang_tidy, clang_format


def _linux_tool_versions_match(tools: tuple[Path, Path, Path]) -> bool:
    clang, clang_tidy, clang_format = tools
    # Fedora's Clang --version appends a host configuration-file location.
    # Probe with default config disabled instead of admitting unverified
    # appended banner lines. Other LLVM tools do not accept that Clang flag.
    commands = (
        [str(clang), "--no-default-config", "--version"],
        [str(clang_tidy), "--version"],
        [str(clang_format), "--version"],
    )
    return all(
        (version := _capture(command)) is not None
        and llvm_version_matches(version)
        for command in commands
    )


def _linux_resource_path(resource_text: str) -> Path | None:
    # Admit one absolute path with an optional final native line ending.
    if resource_text.endswith("\r\n"):
        resource_text = resource_text[:-2]
    elif resource_text.endswith("\n"):
        resource_text = resource_text[:-1]
    if (
        not resource_text
        or resource_text != resource_text.strip()
        or not resource_text.isprintable()
    ):
        return None
    return _resolve_resource_directory(resource_text)


def _resolve_resource_directory(resource_text: str) -> Path | None:
    try:
        reported = Path(resource_text)
        if not reported.is_absolute():
            return None
        resource_dir = reported.resolve(strict=True)
    except OSError, ValueError, TypeError, RuntimeError:
        return None
    return resource_dir if _physical_directory(resource_dir) else None


def _linux_runtime_paths(clang: Path) -> tuple[Path, Path, Path] | None:
    resource_text = _capture([str(clang), "-print-resource-dir"])
    clang_cpp = _ldd_library(clang, _LLVM_LIBRARY_NAMES[1])
    llvm = _ldd_library(clang, _LLVM_LIBRARY_NAMES[0])
    if resource_text is None or clang_cpp is None or llvm is None:
        return None
    resource_dir = _linux_resource_path(resource_text)
    return (resource_dir, clang_cpp, llvm) if resource_dir is not None else None


def observe_linux_llvm_host() -> LlvmHostObservation | None:
    """Observe an already-installed exact Linux LLVM without installing it.

    Returns:
        Exact host observation, or ``None`` when any pinned input is absent.

    """
    tools = _linux_tool_paths()
    if tools is None or not _linux_tool_versions_match(tools):
        return None
    clang, clang_tidy, clang_format = tools
    runtime = _linux_runtime_paths(clang)
    if runtime is None:
        return None
    resource_dir, clang_cpp, llvm = runtime
    return LlvmHostObservation(
        clang=clang,
        clang_format=clang_format,
        clang_tidy=clang_tidy,
        clang_cpp=clang_cpp,
        llvm=llvm,
        resource_dir=resource_dir,
        version=LLVM_VERSION,
    )
