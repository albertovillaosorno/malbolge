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
#   - Checkout initialization and local-toolchain diagnostics.
# - Must-Not:
#   - Claim unsupported CUDA/Linux or native toolchain support.
# - Allows:
#   - Inputs: repository root and explicit optional-component requirements.
#   - Outputs: local directories and component readiness diagnostics.
#   - Side effects: ignored local directories and pinned Python provisioning.
# - Split-When:
#   - Split when native downloads gain an independent manifest lifecycle.
# - Merge-When:
#   - Merge when another bootstrap owns this initialization contract.
# - Summary:
#   - Initialize a Malbolge development checkout.
# - Description:
#   - Prepares local state, Python validation, and tool diagnostics.
# - Usage:
#   - Run as `python -m scripts.bootstrap.project` from the repository root.
# - Defaults:
#   - Python is provisioned; native/CUDA components are diagnostic.
#

"""Initialize a Malbolge development checkout."""

from __future__ import annotations

import argparse
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass
from datetime import date
from datetime import datetime
from datetime import time
from enum import StrEnum
import hashlib
import io
from itertools import starmap
import json
from math import copysign
from math import isnan
import ntpath
import os
from pathlib import Path
from pathlib import PureWindowsPath
import platform
import re
import shlex
import shutil
from shutil import which
import stat

# jig-ignore-next-line: indivisible reviewed identifier
import subprocess  # ruff: ignore[suspicious-subprocess-import] - fixed Rustup argv.
import sys
import tomllib
from typing import BinaryIO
from typing import Final
from typing import Never
from typing import Protocol
from typing import cast

from scripts.bootstrap import cuda_validation
from scripts.bootstrap import llvm_development_validation
from scripts.bootstrap import llvm_validation
from scripts.bootstrap import python_validation
from scripts.repository_root import repository_root

ROOT: Final = repository_root(Path(__file__))
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
_NATIVE_TOML_LOADS: Final = tomllib.loads
REQUIRED_ROOT_FILES: Final = (
    "Cargo.toml",
    "LICENSE",
    ".jig/jig.toml",
    "malbolge.json",
    ".jig/version/rust-toolchain.toml",
)
DEPENDENCIES_DIRECTORY: Final = ".dependencies"
LOCAL_DIRECTORIES: Final = (".cache", DEPENDENCIES_DIRECTORY, ".logs", ".temp")
POSIX_OS_NAME: Final = "posix"
WINDOWS_SYSTEM: Final = "windows"
LINUX_SYSTEM: Final = "linux"
MACOS_SYSTEM: Final = "darwin"
X86_64_MACHINES: Final = frozenset(("amd64", "x86_64"))
AARCH64_MACHINES: Final = frozenset(("aarch64", "arm64"))
RUST_IMPORT_MARKER: Final = ".malbolge-rust-toolchain-import-v1"
RUST_NIGHTLY_CHANNEL: Final = "nightly-2026-07-14"
RUST_CLIPPY_TOOL: Final = "cargo-clippy"
RUST_LINUX_ADAPTER_MARKER: Final = ".malbolge-rust-linux-adapter-v1"
RUST_LINUX_ADAPTER_CONTENT: Final = b"malbolge-rust-linux-adapter/v1\n"
RUST_LINUX_ADAPTER_LINE_COUNT: Final = 2
GIT_IMPORT_MARKER: Final = ".malbolge-git-import-v1"
CARGO_HOME_RELATIVE: Final = Path(".dependencies/cargo-home")
UNKNOWN_PLATFORM: Final = "unknown"
PARENT_SEGMENT: Final = ".."
WINDOWS_SEPARATOR: Final = "\\"
PATH_SEPARATORS: Final = frozenset(("/", WINDOWS_SEPARATOR))
CUDA_TOOLCHAIN_MANIFEST: Final = (
    Path("src")
    / "optimization"
    / "accelerator"
    / "adapter-outbound"
    / "accelerator"
    / "cuda"
    / "toolchain.json"
)
CUDA_TOOLCHAIN_SCHEMA_VERSION: Final = 1
CUDA_TOOLCHAIN_INDEX: Final = CUDA_TOOLCHAIN_MANIFEST.with_name(
    "toolchain-manifests.json"
)
CUDA_TOOLCHAIN_INDEX_SCHEMA_VERSION: Final = 1
MAX_AUTHORITY_BYTES: Final = 1_048_576
SYSTEM_NAMES: Final = {
    WINDOWS_SYSTEM: WINDOWS_SYSTEM,
    LINUX_SYSTEM: LINUX_SYSTEM,
    MACOS_SYSTEM: "macos",
}
MACHINE_NAMES: Final = {
    **dict.fromkeys(X86_64_MACHINES, "x86_64"),
    **dict.fromkeys(AARCH64_MACHINES, "aarch64"),
}


class ComponentState(StrEnum):
    """Readiness state for one optional repository component."""

    MISSING = "missing"
    READY = "ready"
    UNSUPPORTED = "unsupported"


@dataclass(frozen=True, slots=True)
class ComponentStatus:
    """One deterministic local component readiness result."""

    detail: str
    name: str
    path: Path | None
    state: ComponentState


@dataclass(frozen=True, slots=True)
class GitHostObservation:
    """Native Git executable, version banner, and helper directory."""

    executable: Path
    exec_path: Path
    version_line: str


@dataclass(frozen=True, slots=True)
class ProjectInitializationReport:
    """Complete initialized checkout and optional-component report."""

    cuda: ComponentStatus
    directories: tuple[Path, ...]
    jig: ComponentStatus
    llvm: ComponentStatus
    llvm_development: ComponentStatus
    platform_id: str
    python_environment: Path
    python_provisioned: bool
    rust: ComponentStatus


@dataclass(frozen=True, slots=True)
class ProvisionRequests:
    """Explicit optional repository package provisioning requests."""

    cuda: bool = False
    llvm_development: bool = False


NO_PROVISION_REQUESTS: Final = ProvisionRequests()


class InitializationError(RuntimeError):
    """Deterministic project initialization failure."""


def _fail(message: str) -> Never:
    raise InitializationError(message)


class _NativeExceptionArgsDescriptor(Protocol):
    """Typed view of CPython's built-in BaseException args descriptor."""

    def __get__(
        self, instance: BaseException, owner: type[BaseException]
    ) -> object: ...


def _native_exception_detail(error: BaseException) -> str:
    """Describe a host failure without dispatching an exception formatter.

    Returns:
        A native message string when available, otherwise the exception type
        name.

    """
    descriptor = cast(
        "_NativeExceptionArgsDescriptor", cast("object", BaseException.args)
    )
    native_args = descriptor.__get__(error, BaseException)
    if type(native_args) is tuple:
        arguments = cast("tuple[object, ...]", native_args)
        if len(arguments) == 1 and type(arguments[0]) is str:
            return arguments[0]
    return cast(
        "str",
        type.__getattribute__(  # ruff: ignore[unnecessary-dunder-call]
            type(error), "__name__"
        ),
    )


def _mapping(value: object, label: str) -> dict[str, object]:
    if not isinstance(value, dict):
        _fail(f"{label} must be an object")
    return cast("dict[str, object]", value)


def _required_string(document: dict[str, object], key: str, label: str) -> str:
    value = document.get(key)
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be a nonempty string")
    return value


def validate_repository(root: Path = ROOT) -> None:
    """Reject a path that is not the expected repository root."""
    missing = tuple(
        name for name in REQUIRED_ROOT_FILES if not (root / name).is_file()
    )
    if missing:
        missing_text = ", ".join(missing)
        _fail(f"repository root is missing: {missing_text}")


def initialize_local_directories(root: Path = ROOT) -> tuple[Path, ...]:
    """Create the ignored repository-local state directories.

    Returns:
        Created or already-existing directory paths in stable order.

    Invalid local state paths fail closed with an InitializationError.

    """
    root_identity: tuple[int, int] | None = None
    if _supports_pinned_local_state_directories():
        _admit_local_directory(root)
        opened_root = root.lstat()
        if type(opened_root) is not os.stat_result:
            _fail("local state directory root requires native file status")
        root_identity = opened_root.st_dev, opened_root.st_ino
    directories = tuple(root / name for name in LOCAL_DIRECTORIES)
    state_paths = (*directories, root / CARGO_HOME_RELATIVE)
    for directory in state_paths:
        _admit_local_directory(directory)
    if _supports_pinned_local_state_directories():
        _initialize_pinned_directories(root, root_identity)
    else:
        _initialize_portable_directories(state_paths)
    return directories


def _initialize_portable_directories(state_paths: tuple[Path, ...]) -> None:
    for directory in state_paths:
        try:
            directory.mkdir(parents=True, exist_ok=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise InitializationError(
                "cannot create local state directory"
            ) from error
        _admit_local_directory(directory)


def _initialize_pinned_directories(
    root: Path, root_identity: tuple[int, int] | None
) -> None:
    root_descriptor = _open_local_state_parent(
        root, expected_identity=root_identity
    )
    try:
        dependencies_identity = _initialize_pinned_root_children(
            root, root_descriptor
        )
        _initialize_pinned_cargo_home(root, dependencies_identity)
    finally:
        _close_local_state_parent(root_descriptor)


def _initialize_pinned_root_children(
    root: Path, descriptor: int
) -> tuple[int, int]:
    dependencies_identity: tuple[int, int] | None = None
    for name in LOCAL_DIRECTORIES:
        identity = _create_local_state_child(root, descriptor, name)
        if name == DEPENDENCIES_DIRECTORY:
            dependencies_identity = identity
    if dependencies_identity is None:
        _fail("local state directory has no dependencies identity")
    return dependencies_identity


def _initialize_pinned_cargo_home(
    root: Path, dependencies_identity: tuple[int, int]
) -> None:
    dependencies = root / DEPENDENCIES_DIRECTORY
    child_descriptor = _open_local_state_parent(
        dependencies, expected_identity=dependencies_identity
    )
    try:
        _ = _create_local_state_child(
            dependencies, child_descriptor, "cargo-home"
        )
    finally:
        _close_local_state_parent(child_descriptor)


def _platform_family(platform_id: str, system: str) -> bool:
    """Require an exact operating-system token before its architecture suffix.

    Returns:
        Whether the identifier starts with the exact system token and separator.

    """
    return type(platform_id) is str and platform_id.startswith(f"{system}-")


def _host_identity_token(observed: object) -> str:
    """Reject foreign or whitespace-padded host identity observations.

    Returns:
        A normalized host token or the unknown-platform sentinel.

    """
    if type(observed) is not str:
        return UNKNOWN_PLATFORM
    if (
        not observed
        or not observed.isprintable()
        or observed != observed.strip()
    ):
        return UNKNOWN_PLATFORM
    return observed.lower()


def host_platform_id(
    *,
    system: str | None = None,
    machine: str | None = None,
) -> str:
    """Return the normalized host platform identity used by tool manifests.

    Returns:
        Lowercase operating-system and architecture identity.

    """
    observed_system = _host_identity_token(
        platform.system() if system is None else system
    )
    observed_machine = _host_identity_token(
        platform.machine() if machine is None else machine
    )
    operating_system = SYSTEM_NAMES.get(
        observed_system,
        observed_system or UNKNOWN_PLATFORM,
    )
    architecture = MACHINE_NAMES.get(
        observed_machine,
        observed_machine or UNKNOWN_PLATFORM,
    )
    return f"{operating_system}-{architecture}"


def _path_segment(value: str, label: str) -> str:
    windows_path = PureWindowsPath(value)
    reserved = value in {".", PARENT_SEGMENT}
    has_separator = any(separator in value for separator in PATH_SEPARATORS)
    windows_invalid = bool(windows_path.drive or windows_path.root)
    windows_invalid = windows_invalid or ntpath.isreserved(value)
    if reserved or has_separator or windows_invalid:
        _fail(f"{label} must be one repository-local path segment")
    return value


def _repository_relative_path(value: str, label: str) -> Path:
    path = Path(value)
    windows_path = PureWindowsPath(value)
    native_relative = (
        not path.is_absolute() and PARENT_SEGMENT not in path.parts
    )
    windows_relative = (
        not windows_path.drive
        and not windows_path.root
        and PARENT_SEGMENT not in windows_path.parts
    )
    if not native_relative or not windows_relative or ntpath.isreserved(value):
        _fail(f"{label} must stay within the repository")
    if WINDOWS_SEPARATOR in value:
        _fail(f"{label} must use forward slashes")
    if any(segment in {"", "."} for segment in value.split("/")):
        _fail(f"{label} must stay within the repository")
    return path


def _reject_duplicate_pairs(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    document: dict[str, object] = {}
    for key, value in pairs:
        if key in document:
            _fail(f"duplicate bootstrap JSON key: {key}")
        document[key] = value
    return document


def _reject_authority_parent_redirects(path: Path) -> None:
    for parent in path.parents:
        _reject_authority_parent_redirect(parent)


def _reject_authority_parent_redirect(parent: Path) -> None:
    if parent.is_symlink() or parent.is_junction():
        _fail("bootstrap authority parent path must not redirect")
    try:
        physical = parent.lstat()
    except FileNotFoundError:
        return
    if type(physical) is not os.stat_result:
        _fail("bootstrap authority parent requires native file status")
    if not stat.S_ISDIR(physical.st_mode):
        _fail("bootstrap authority parent path must not redirect")


def _admit_local_directory(directory: Path) -> None:
    """Admit absent or physical checkout-local directories, never aliases.

    Raises:
        InitializationError: A local state path cannot be admitted.

    """
    _admit_local_directory_parents(directory)
    try:
        physical = directory.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot inspect local state directory"
        ) from error
    if type(physical) is not os.stat_result or not stat.S_ISDIR(
        physical.st_mode
    ):
        _fail(f"local state directory must be physical: {directory}")


def _admit_local_directory_parents(directory: Path) -> None:
    try:
        _reject_authority_parent_redirects(directory)
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot inspect local state directory"
        ) from error


def _supports_pinned_local_state_directories() -> bool:
    """Use descriptor-relative directory creation on POSIX hosts.

    Returns:
        Whether the host is POSIX.

    """
    return os.name == POSIX_OS_NAME


def _require_local_state_parent_identity(parent: Path, descriptor: int) -> None:
    """Ensure a pinned state parent still has its physical checkout name.

    Raises:
        InitializationError: The parent identity cannot be verified.

    """
    try:
        _admit_local_directory(parent)
        opened = os.fstat(descriptor)
        named = parent.lstat()
        if not _same_local_state_directory(opened, named):
            _fail("local state directory parent changed during creation")
    except InitializationError as error:
        raise InitializationError(
            "local state directory parent changed during creation"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot inspect local state directory"
        ) from error


def _same_local_state_directory(opened: object, named: object) -> bool:
    if type(opened) is not os.stat_result or type(named) is not os.stat_result:
        return False
    return (
        stat.S_ISDIR(opened.st_mode)
        and stat.S_ISDIR(named.st_mode)
        and (opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino)
    )


def _open_local_state_parent(
    parent: Path, *, expected_identity: tuple[int, int] | None = None
) -> int:
    """Pin a physical directory before any child creation.

    Returns:
        The admitted open directory descriptor.

    Raises:
        InitializationError: The local state parent cannot be opened.

    """
    try:
        _admit_local_directory(parent)
        flags = (
            os.O_RDONLY
            | getattr(os, "O_DIRECTORY", 0)
            | getattr(os, "O_NOFOLLOW", 0)
        )
        descriptor = os.open(parent, flags)
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot open local state directory parent"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("local state directory parent requires native descriptor")
    try:
        _verify_local_state_parent_open(parent, descriptor, expected_identity)
    except BaseException:
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            os.close(descriptor)
        raise
    return descriptor


def _verify_local_state_parent_open(
    parent: Path, descriptor: int, expected_identity: tuple[int, int] | None
) -> None:
    _require_local_state_parent_identity(parent, descriptor)
    if expected_identity is not None:
        opened = os.fstat(descriptor)
        if (
            type(opened) is not os.stat_result
            or (opened.st_dev, opened.st_ino) != expected_identity
        ):
            _fail("local state directory parent changed before opening")


def _close_local_state_parent(descriptor: int) -> None:
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot close local state directory parent"
        ) from error


def _create_local_state_child(
    parent: Path, descriptor: int, name: str
) -> tuple[int, int]:
    """Create or inspect a state child relative to its pinned physical parent.

    Returns:
        The child directory device and inode.

    Raises:
        InitializationError: The child cannot be created or inspected.

    """
    try:
        identity = _create_local_state_child_at(parent, descriptor, name)
    except InitializationError as error:
        raise InitializationError(
            "local state directory changed during creation"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot create local state directory"
        ) from error
    else:
        return identity


def _create_local_state_child_at(
    parent: Path, descriptor: int, name: str
) -> tuple[int, int]:
    child = parent / name
    _require_local_state_parent_identity(parent, descriptor)
    with suppress(FileExistsError):
        os.mkdir(name, dir_fd=descriptor)
    observed = os.stat(name, dir_fd=descriptor, follow_symlinks=False)
    if type(observed) is not os.stat_result or not stat.S_ISDIR(
        observed.st_mode
    ):
        _fail("local state directory must be physical")
    _require_local_state_parent_identity(parent, descriptor)
    _admit_local_directory(child)
    named = child.lstat()
    if type(named) is not os.stat_result or (named.st_dev, named.st_ino) != (
        observed.st_dev,
        observed.st_ino,
    ):
        _fail("local state directory changed during creation")
    return observed.st_dev, observed.st_ino


def _authority_present(path: Path) -> bool:
    """Distinguish genuinely absent authority from invalid existing input.

    Returns:
        False only when the authority leaf does not exist.

    """
    _reject_authority_parent_redirects(path)
    try:
        _ = path.lstat()
    except FileNotFoundError:
        return False
    return True


def _authority_identity(status: object) -> tuple[int, ...]:
    """Admit a regular authority file and capture its stable identity.

    Returns:
        Device/inode, size and mutation-sensitive timestamps.

    """
    if type(status) is not os.stat_result:
        _fail("bootstrap authority requires native file status")
    if not stat.S_ISREG(status.st_mode):
        _fail("bootstrap authority must be a regular file")
    if status.st_nlink != 1:
        _fail("bootstrap authority must be single-linked")
    if status.st_size > MAX_AUTHORITY_BYTES:
        _fail("bootstrap authority exceeds byte limit")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _open_authority_stream(descriptor: int) -> BinaryIO:
    """Transfer ownership of an opened authority descriptor to a stream.

    Returns:
        The binary stream owning the descriptor.

    Raises:
        InitializationError: The host cannot wrap the descriptor as a stream.

    """
    opened = _wrap_authority_stream(descriptor)
    if (
        type(opened) is not io.BufferedReader
        or type(opened.raw) is not io.FileIO
    ):
        with suppress(OSError):
            os.close(descriptor)
        _fail("bootstrap authority requires native buffered stream")
    try:
        wrapped_descriptor = opened.fileno()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        with suppress(OSError):
            os.close(descriptor)
        raise InitializationError(
            "cannot inspect native stream descriptor"
        ) from error
    if type(wrapped_descriptor) is not int or wrapped_descriptor != descriptor:
        with suppress(OSError):
            os.close(descriptor)
        _fail("bootstrap authority requires matching native stream descriptor")
    return cast("BinaryIO", opened)


def _wrap_authority_stream(descriptor: int) -> BinaryIO:
    try:
        opened = os.fdopen(descriptor, "rb")
    except BaseException as error:
        with suppress(OSError):
            os.close(descriptor)
        if isinstance(error, (OSError, ValueError, TypeError, RuntimeError)):
            message = "cannot open bootstrap authority stream"
            raise InitializationError(message) from error
        raise
    return opened


def _read_authority_bytes(path: Path) -> bytes:
    """Read bounded nonredirected authority bytes from one stable inode.

    Returns:
        Exact physical authority content, or a typed rejection.

    Invalid authority input fails closed with an InitializationError.

    """
    _reject_authority_parent_redirects(path)
    admitted = path.lstat()
    expected = _authority_identity(admitted)
    if path.is_symlink() or path.is_junction():
        _fail("bootstrap authority path must not redirect")
    descriptor = _open_authority_descriptor(path)
    failures: list[Exception] = []
    with _open_authority_stream(descriptor) as stream:
        try:
            content = _read_stable_authority_stream(
                path, stream, admitted_size=admitted.st_size, expected=expected
            )
        except Exception as error:
            # A foreign context exit must not suppress a rejected read.
            failures.append(error)
            raise
    if failures:
        raise failures[0]
    _reject_authority_parent_redirects(path)
    return content


def _open_authority_descriptor(path: Path) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        descriptor = os.open(path, flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("cannot open bootstrap authority") from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("bootstrap authority requires native descriptor")
    return descriptor


def _read_stable_authority_stream(
    path: Path,
    stream: BinaryIO,
    *,
    admitted_size: int,
    expected: tuple[int, ...],
) -> bytes:
    if _authority_identity(os.fstat(stream.fileno())) != expected:
        _fail("bootstrap authority changed before read")
    try:
        content = stream.read(MAX_AUTHORITY_BYTES + 1)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("cannot read bootstrap authority") from error
    if type(content) is not bytes:
        _fail("bootstrap authority stream must return native bytes")
    if (
        len(content) != admitted_size
        or _authority_identity(os.fstat(stream.fileno())) != expected
        or _authority_identity(path.lstat()) != expected
    ):
        _fail("bootstrap authority changed during read")
    return content


def _same_native_authority(actual: object, source: object) -> bool:
    """Compare original JSON/TOML authority values without foreign hooks.

    Returns:
        True if all source-derived values are exact native equivalents.

    """
    kind = type(source)
    if type(actual) is not kind:
        return False
    return _same_native_authority_value(actual, source, kind)


def _same_native_authority_value(
    actual: object, source: object, kind: type[object]
) -> bool:
    if kind is dict:
        result = _same_native_authority_mapping(
            cast("dict[object, object]", actual),
            cast("dict[object, object]", source),
        )
    elif kind is list:
        result = _same_native_authority_list(
            cast("list[object]", actual), cast("list[object]", source)
        )
    elif kind is float:
        result = _same_native_authority_float(
            cast("float", actual), cast("float", source)
        )
    else:
        result = (
            any(
                kind is allowed
                for allowed in (
                    str,
                    int,
                    bool,
                    type(None),
                    date,
                    time,
                    datetime,
                )
            )
            and actual == source
        )
    return result


def _same_native_authority_mapping(
    received: dict[object, object], original: dict[object, object]
) -> bool:
    # Check every key before lookup: a str subclass can override equality.
    if any(type(key) is not str for key in received):
        _fail("bootstrap decoder returned non-native authority key")
    return len(received) == len(original) and all(
        key in received and _same_native_authority(received[key], value)
        for key, value in original.items()
    )


def _same_native_authority_list(
    received: list[object], original: list[object]
) -> bool:
    return len(received) == len(original) and all(
        map(_same_native_authority, received, original, strict=True)
    )


def _same_native_authority_float(actual: float, source: float) -> bool:
    if isnan(source):
        return isnan(actual)
    # Exact equality and sign are both required, including signed zero.
    return source == actual and (copysign(1.0, source) == copysign(1.0, actual))


def _json_document(path: Path, label: str) -> dict[str, object]:
    try:
        text = _read_authority_bytes(path).decode("utf-8")
        parsed = _decode_json_authority(text, label)
    except InitializationError:
        raise
    except (
        AttributeError,
        LookupError,
        OSError,
        OverflowError,
        RecursionError,
        RuntimeError,
        TypeError,
        ValueError,
    ) as error:
        raise InitializationError(f"cannot read {label}") from error
    return _mapping(parsed, label)


def _decode_json_authority(text: str, label: str) -> object:
    # A substituted provider may restore its public module entry mid-call.
    decoder = json.loads
    parsed = cast(
        "object", decoder(text, object_pairs_hook=_reject_duplicate_pairs)
    )
    # Even the import-bound json.loads consults the public JSONDecoder
    # attribute. Independently decode every source using the bound class:
    # a replaced or self-restoring public provider cannot forge authority.
    source = cast(
        "object",
        _NATIVE_JSON_DECODER(object_pairs_hook=_reject_duplicate_pairs).decode(
            text
        ),
    )
    if not _same_native_authority(parsed, source):
        _fail(f"bootstrap JSON decoder differs from source: {label}")
    # Return source-owned values, never a mutable public loader alias.
    return source


def _toml_document(path: Path, label: str) -> dict[str, object]:
    try:
        text = _read_authority_bytes(path).decode("utf-8")
        parsed = _decode_toml_authority(text, label)
    except InitializationError:
        raise
    except (
        AttributeError,
        LookupError,
        OSError,
        OverflowError,
        RecursionError,
        RuntimeError,
        TypeError,
        ValueError,
        tomllib.TOMLDecodeError,
    ) as error:
        raise InitializationError(f"cannot read {label}") from error
    return _mapping(parsed, label)


def _decode_toml_authority(text: str, label: str) -> object:
    decoder = tomllib.loads
    parsed = cast("object", decoder(text))
    if decoder is not _NATIVE_TOML_LOADS:
        source = cast("object", _NATIVE_TOML_LOADS(text))
        if not _same_native_authority(parsed, source):
            _fail(f"bootstrap TOML decoder differs from source: {label}")
        parsed = source
    return parsed


def cuda_toolchain_manifest_path(
    root: Path,
    platform_id: str,
) -> Path | None:
    """Select the tracked CUDA package manifest for one normalized platform.

    Returns:
        Platform manifest path, or ``None`` when the index has no such host.

    """
    index_path = root / CUDA_TOOLCHAIN_INDEX
    if not _authority_present(index_path):
        return root / CUDA_TOOLCHAIN_MANIFEST
    document = _json_document(index_path, "CUDA toolchain manifest index")
    schema_version = document.get("schema_version")
    if (
        type(schema_version) is not int
        or schema_version != CUDA_TOOLCHAIN_INDEX_SCHEMA_VERSION
    ):
        _fail("unsupported CUDA toolchain manifest index schema")
    platforms = _mapping(
        document.get("platforms"),
        "CUDA toolchain manifest index.platforms",
    )
    selected = platforms.get(platform_id)
    if selected is None:
        return None
    entry = _mapping(
        selected,
        f"CUDA toolchain manifest index.platforms.{platform_id}",
    )
    manifest_name = _path_segment(
        _required_string(
            entry,
            "manifest",
            f"CUDA toolchain manifest index.platforms.{platform_id}",
        ),
        f"CUDA toolchain manifest index.platforms.{platform_id}.manifest",
    )
    return index_path.parent / manifest_name


def cuda_toolchain_nvrtc_relative_path(
    root: Path,
    platform_id: str,
) -> Path | None:
    """Return indexed NVRTC path relative to the selected toolkit root.

    Returns:
        Relative NVRTC path, or ``None`` for legacy direct-manifest fixtures.

    """
    index_path = root / CUDA_TOOLCHAIN_INDEX
    if not _authority_present(index_path):
        return None
    document = _json_document(index_path, "CUDA toolchain manifest index")
    platforms = _mapping(
        document.get("platforms"),
        "CUDA toolchain manifest index.platforms",
    )
    selected = platforms.get(platform_id)
    if selected is None:
        return None
    entry = _mapping(
        selected,
        f"CUDA toolchain manifest index.platforms.{platform_id}",
    )
    relative = _required_string(
        entry,
        "nvrtc_library",
        f"CUDA toolchain manifest index.platforms.{platform_id}",
    )
    return _repository_relative_path(relative, "CUDA indexed NVRTC library")


def _cuda_bundle_state(
    root: Path,
    toolkit_path: Path,
    platform_id: str,
) -> tuple[str, ComponentState]:
    if not toolkit_path.is_dir():
        return (
            "matching hermetic CUDA bundle has not been installed",
            ComponentState.MISSING,
        )
    _admit_cuda_toolkit_root(toolkit_path)
    nvrtc_relative = cuda_toolchain_nvrtc_relative_path(root, platform_id)
    if nvrtc_relative is not None and not _cuda_nvrtc_ready(
        toolkit_path, toolkit_path / nvrtc_relative
    ):
        return (
            "matching hermetic CUDA NVRTC library is absent",
            ComponentState.MISSING,
        )
    return "matching hermetic CUDA bundle is present", ComponentState.READY


def _admit_cuda_toolkit_root(toolkit_path: Path) -> None:
    try:
        _reject_authority_parent_redirects(toolkit_path)
        physical = toolkit_path.lstat()
    except (
        InitializationError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        raise InitializationError("cannot inspect CUDA toolkit root") from error
    if type(physical) is not os.stat_result or not stat.S_ISDIR(
        physical.st_mode
    ):
        _fail("CUDA toolkit root must be a physical directory")


def _cuda_nvrtc_ready(toolkit_path: Path, nvrtc: Path) -> bool:
    try:
        resolved = nvrtc.resolve(strict=True)
        in_toolkit = resolved.is_relative_to(toolkit_path.resolve(strict=True))
        native_library = resolved.is_file()
    except OSError, ValueError, TypeError, RuntimeError:
        return False
    return in_toolkit and native_library


def _inspect_cuda_manifest(
    root: Path,
    manifest_path: Path,
    platform_id: str,
) -> ComponentStatus:
    path = manifest_path
    if not _authority_present(manifest_path):
        detail = "tracked CUDA toolchain manifest is absent"
        state = ComponentState.MISSING
    else:
        document = _json_document(manifest_path, "CUDA toolchain manifest")
        schema_version = document.get("schema_version")
        if (
            type(schema_version) is not int
            or schema_version != CUDA_TOOLCHAIN_SCHEMA_VERSION
        ):
            _fail("unsupported CUDA toolchain manifest schema")
        manifest_platform = _required_string(
            document,
            "platform",
            "CUDA manifest",
        )
        toolkit_root = _required_string(
            document,
            "toolkit_root",
            "CUDA manifest",
        )
        path = root / _repository_relative_path(
            toolkit_root,
            "CUDA manifest.toolkit_root",
        )
        if manifest_platform != platform_id:
            detail = (
                f"manifest targets {manifest_platform}; host is {platform_id}"
            )
            state = ComponentState.UNSUPPORTED
        else:
            detail, state = _cuda_bundle_state(root, path, platform_id)
    return ComponentStatus(
        detail=detail,
        name="cuda",
        path=path,
        state=state,
    )


def inspect_cuda(root: Path, platform_id: str) -> ComponentStatus:
    """Inspect the tracked hermetic CUDA manifest for this host.

    Returns:
        Ready, missing, or unsupported CUDA bundle status.

    """
    manifest_path = cuda_toolchain_manifest_path(root, platform_id)
    if manifest_path is None:
        return ComponentStatus(
            detail=f"no tracked CUDA toolchain manifest for {platform_id}",
            name="cuda",
            path=None,
            state=ComponentState.UNSUPPORTED,
        )
    return _inspect_cuda_manifest(root, manifest_path, platform_id)


def _verified_import_file_digest(
    source: Path | str,
    admitted: os.stat_result,
    *,
    source_fd: int | None = None,
) -> bytes:
    """Hash original physical file bytes through one nonfollowing native handle.

    Returns:
        The digest bytes computed from the admitted source.

    Raises:
        InitializationError: Physical source hashing or inspection fails.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor: int | None = None
    closed_receipt: os.stat_result | None = None
    try:
        descriptor = os.open(source, flags, dir_fd=source_fd)
        _admit_import_digest_descriptor(descriptor, admitted)
        digest = _read_import_file_digest(descriptor, admitted.st_size)
        closed_receipt = _verify_import_digest_open(
            source, descriptor, admitted, source_fd=source_fd
        )
        return digest.digest()
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import physical file digest failed"
        ) from error
    finally:
        if type(descriptor) is int and descriptor >= 0:
            _close_import_digest_descriptor(descriptor)
            if closed_receipt is not None:
                _verify_import_digest_closed(
                    source, admitted, closed_receipt, source_fd=source_fd
                )


def _import_file_core_receipt(status: os.stat_result) -> tuple[int, ...]:
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
    )


def _import_digest_receipt_matches(
    observed: object, admitted: os.stat_result
) -> bool:
    if type(observed) is not os.stat_result:
        return False
    return (
        stat.S_ISREG(observed.st_mode)
        and _import_file_core_receipt(observed)
        == _import_file_core_receipt(admitted)
        and stat.S_IMODE(observed.st_mode) == stat.S_IMODE(admitted.st_mode)
    )


def _admit_import_digest_descriptor(
    descriptor: int, admitted: os.stat_result
) -> None:
    if type(descriptor) is not int or descriptor < 0:
        _fail("import physical file digest requires native descriptor")
    if not _import_digest_receipt_matches(os.fstat(descriptor), admitted):
        _fail("import physical file changed before digest")


class _ImportDigest(Protocol):
    """Incremental import digest finalized after receipt admission."""

    def digest(self) -> bytes: ...


def _read_import_file_digest(descriptor: int, size: int) -> _ImportDigest:
    digest = hashlib.sha256()
    remaining = size
    while remaining:
        chunk = os.read(descriptor, min(remaining, 1_048_576))
        if type(chunk) is not bytes or not chunk:
            _fail("import physical file digest is incomplete")
        digest.update(chunk)
        remaining -= len(chunk)
    final_byte = os.read(descriptor, 1)
    if type(final_byte) is not bytes or final_byte:
        _fail("import physical file digest changed size")
    return digest


def _verify_import_digest_open(
    source: Path | str,
    descriptor: int,
    admitted: os.stat_result,
    *,
    source_fd: int | None,
) -> os.stat_result:
    named = os.stat(source, dir_fd=source_fd, follow_symlinks=False)
    opened = os.fstat(descriptor)
    if not _import_digest_receipt_matches(
        opened, admitted
    ) or not _import_digest_receipt_matches(named, admitted):
        _fail("import physical file changed during digest")
    if (
        opened.st_ctime_ns != named.st_ctime_ns
        or opened.st_nlink != named.st_nlink
    ):
        _fail("import physical file changed during digest")
    return opened


def _close_import_digest_descriptor(descriptor: int) -> None:
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import physical file digest close failed"
        ) from error


def _verify_import_digest_closed(
    source: Path | str,
    admitted: os.stat_result,
    closed_receipt: os.stat_result,
    *,
    source_fd: int | None,
) -> None:
    try:
        after_close = os.stat(source, dir_fd=source_fd, follow_symlinks=False)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import physical file post-close status failed"
        ) from error
    if (
        not _import_digest_receipt_matches(after_close, admitted)
        or after_close.st_ctime_ns != closed_receipt.st_ctime_ns
        or after_close.st_nlink != closed_receipt.st_nlink
    ):
        _fail("import physical file changed after descriptor close")


def _link_or_copy(source: str, destination: str) -> str:
    """Import a physical host file with checked hardlink receipts.

    Returns:
        The destination spelling after a verified import.

    Raises:
        InitializationError: Host file import or receipt verification fails.

    """
    admitted = _admit_import_copy_source(source)
    plan = _ImportCopyPlan(
        source=source,
        destination=destination,
        admitted=admitted,
        pinned_digest=_verified_import_file_digest(source, admitted),
    )
    try:
        os.link(source, destination)
    except FileExistsError as error:
        raise InitializationError(
            f"import target already exists: {destination}"
        ) from error
    except OSError:
        _copy_import_file(plan)
    else:
        _verify_import_hardlink(plan)
    return destination


@dataclass(frozen=True, slots=True)
class _ImportCopyPlan:
    """One physical source snapshot and its requested import destination."""

    source: str
    destination: str
    admitted: os.stat_result
    pinned_digest: bytes


def _admit_import_copy_source(source: str) -> os.stat_result:
    try:
        admitted = Path(source).lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("import copy source status failed") from error
    if type(admitted) is not os.stat_result or not stat.S_ISREG(
        admitted.st_mode
    ):
        _fail("import copy source must be physical regular file")
    return admitted


def _copy_import_file(plan: _ImportCopyPlan) -> None:
    try:
        _copy_import_file_at(plan)
    except FileExistsError as error:
        raise InitializationError(
            f"import target already exists: {plan.destination}"
        ) from error
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("import copy fallback failed") from error


def _copy_import_file_at(plan: _ImportCopyPlan) -> None:
    source_complete = False
    with Path(plan.source).open("rb") as input_stream:
        original = os.fstat(input_stream.fileno())
        if not _copy_input_receipt_matches(original, plan.admitted):
            _fail("import copy source changed before transfer")
        finished = _copy_import_output(input_stream, plan.destination, original)
        _verify_copied_import_file(plan, finished)
        source_complete = True
    if not source_complete:
        _fail("import copy fallback source verification was interrupted")


def _copy_input_receipt_matches(
    observed: object, original: os.stat_result
) -> bool:
    if type(observed) is not os.stat_result:
        return False
    return (
        stat.S_ISREG(observed.st_mode)
        and _import_file_core_receipt(observed)
        == _import_file_core_receipt(original)
        and observed.st_ctime_ns == original.st_ctime_ns
    )


def _copy_import_output(
    input_stream: BinaryIO, destination: str, original: os.stat_result
) -> os.stat_result:
    transfer_complete = False
    with Path(destination).open("xb") as output_stream:
        _admit_import_copy_output(destination, output_stream)
        _write_import_file_payload(
            input_stream.fileno(), output_stream.fileno()
        )
        os.fchmod(output_stream.fileno(), stat.S_IMODE(original.st_mode))
        finished = os.fstat(output_stream.fileno())
        if (
            type(finished) is not os.stat_result
            or finished.st_size != original.st_size
        ):
            _fail("import copy fallback content length mismatch")
        current = os.fstat(input_stream.fileno())
        if not _copy_input_receipt_matches(current, original) or (
            stat.S_IMODE(current.st_mode) != stat.S_IMODE(original.st_mode)
        ):
            _fail("import copy source changed during transfer")
        transfer_complete = True
    if not transfer_complete:
        _fail("import copy fallback transfer was interrupted")
    return finished


def _admit_import_copy_output(
    destination: str, output_stream: BinaryIO
) -> None:
    try:
        named_before = Path(destination).lstat()
        opened_before = os.fstat(output_stream.fileno())
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import copy fallback output preflight failed"
        ) from error
    if not _import_copy_output_receipts_match(named_before, opened_before):
        _fail("import copy fallback output descriptor mismatch")


def _import_copy_output_receipts_match(named: object, opened: object) -> bool:
    if type(named) is not os.stat_result or type(opened) is not os.stat_result:
        return False
    if not stat.S_ISREG(named.st_mode) or not stat.S_ISREG(opened.st_mode):
        return False
    return (
        named.st_size == 0
        and opened.st_size == 0
        and (named.st_dev, named.st_ino) == (opened.st_dev, opened.st_ino)
    )


def _verify_copied_import_file(
    plan: _ImportCopyPlan, finished: os.stat_result
) -> None:
    try:
        named_output = Path(plan.destination).lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import copy fallback output receipt failed"
        ) from error
    if not _import_digest_receipt_matches(named_output, finished):
        _fail("import copy fallback output changed after write")
    if (
        _verified_import_file_digest(plan.destination, named_output)
        != plan.pinned_digest
        or _verified_import_file_digest(plan.source, plan.admitted)
        != plan.pinned_digest
    ):
        _fail("import copy fallback content changed after write")


def _verify_import_hardlink(plan: _ImportCopyPlan) -> None:
    try:
        copied_source = Path(plan.source).lstat()
        linked = Path(plan.destination).lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("import link receipt failed") from error
    for observed in (copied_source, linked):
        if not _import_digest_receipt_matches(observed, plan.admitted):
            _fail("import link receipt changed source or destination")
    if (
        _verified_import_file_digest(plan.source, plan.admitted)
        != plan.pinned_digest
    ):
        _fail("import link receipt changed source or destination content")


type GitVersionRunner = Callable[[Path], str | None]
type GitExecPathRunner = Callable[[Path], Path | None]


def _optional_host_command_output(command: list[str]) -> str | None:
    """Admit bounded native evidence from an optional Git/Rustup probe.

    Returns:
        Captured nonempty native output only for the exact successful argv.

    """
    try:
        # jig-ignore-next-line: reviewed subprocess suppression is indivisible
        completed = subprocess.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            check=False,
            capture_output=True,
            shell=False,
            text=True,
            timeout=15,
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        subprocess.TimeoutExpired,
    ):
        return None
    return _admit_optional_host_command_output(completed, command)


def _admit_optional_host_command_output(
    completed: object, command: list[str]
) -> str | None:
    if type(completed) is not subprocess.CompletedProcess:
        return None
    native = cast("subprocess.CompletedProcess[object]", completed)
    if not _host_command_matches(cast("object", native.args), command):
        return None
    return _native_host_command_stdout(native)


def _host_command_matches(received: object, command: list[str]) -> bool:
    if type(received) is not list:
        return False
    arguments = cast("list[object]", received)
    return (
        len(arguments) == len(command)
        and all(type(argument) is str for argument in arguments)
        and arguments == command
    )


def _native_host_command_stdout(
    native: subprocess.CompletedProcess[object],
) -> str | None:
    if type(native.returncode) is not int or native.returncode != 0:
        return None
    if type(native.stdout) is not str or type(native.stderr) is not str:
        return None
    admitted = not native.stderr and (
        max(len(native.stdout), len(native.stderr)) <= MAX_AUTHORITY_BYTES
    )
    return _strip_host_command_line(native.stdout) if admitted else None


def _strip_host_command_line(output: str) -> str | None:
    if output.endswith("\r\n"):
        output = output[:-2]
    elif output.endswith("\n"):
        output = output[:-1]
    return output or None


def _run_git_version(git: Path) -> str | None:
    return _optional_host_command_output([str(git), "--version"])


def _run_git_exec_path(git: Path) -> Path | None:
    output = _optional_host_command_output([str(git), "--exec-path"])
    if output is None or not output.isprintable():
        return None
    return _existing_absolute_directory(Path(output))


def _existing_absolute_directory(path: Path) -> Path | None:
    if not path.is_absolute():
        return None
    try:
        directory = path.is_dir()
    except OSError, ValueError, TypeError, RuntimeError:
        return None
    return path if type(directory) is bool and directory else None


def _configured_git_version(root: Path) -> str:
    path = root / ".jig/settings/versions.toml"
    document = _toml_document(path, "version authority")
    authority = _mapping(
        document.get("authority"),
        "version authority.authority",
    )
    git = _mapping(authority.get("git"), "version authority.authority.git")
    return _path_segment(
        _required_string(
            git,
            "current",
            "version authority.authority.git",
        ),
        "version authority.authority.git.current",
    )


def git_version_line_matches(required: str, version_line: str) -> bool:
    """Match exact upstream Git identity with an optional distribution suffix.

    Returns:
        True for the exact version or a dot-suffixed distribution build.

    """
    prefix = "git version "
    if not version_line.startswith(prefix):
        return False
    observed = version_line.removeprefix(prefix)
    return observed == required or _git_distribution_version_matches(
        required, observed
    )


def _git_distribution_version_matches(required: str, observed: str) -> bool:
    distribution_prefix = f"{required}.windows."
    if not observed.startswith(distribution_prefix):
        return False
    suffix = observed.removeprefix(distribution_prefix)
    return re.fullmatch(r"[1-9][0-9]*", suffix) is not None


def _import_completion_marker_matches(marker: Path, expected: bytes) -> bool:
    """Read an exact owned regular marker, never a symlink or a FIFO.

    Returns:
        True only for bounded, unchanged completion bytes from one inode.

    """
    try:
        observed = marker.lstat()
        if not _import_marker_initial_status_matches(observed, len(expected)):
            return False
        identity = _authority_identity(observed)
        matches = _read_authority_bytes(marker) == expected
        current = marker.lstat()
        return (
            matches
            and type(current) is os.stat_result
            and current.st_nlink == 1
            and _authority_identity(current) == identity
        )
    except OSError, ValueError, RuntimeError:
        return False


def _import_marker_initial_status_matches(
    observed: object, expected_size: int
) -> bool:
    if type(observed) is not os.stat_result:
        return False
    return (
        stat.S_ISREG(observed.st_mode)
        and observed.st_nlink == 1
        and observed.st_size == expected_size
    )


def _git_helper_tree_ready(git_root: Path) -> bool:
    """Require the completed helper tree to remain physical and in place.

    Returns:
        Whether the helper tree root remains a physical directory.

    """
    helpers = git_root / "libexec/git-core"
    try:
        _reject_authority_parent_redirects(helpers)
        observed = helpers.lstat()
    except InitializationError, OSError, ValueError, TypeError, RuntimeError:
        return False
    return type(observed) is os.stat_result and stat.S_ISDIR(observed.st_mode)


def git_import_complete(git_root: Path) -> bool:
    """Return whether one imported Git installation reached its final marker.

    Returns:
        True only when a stable, unlinked marker has exact expected bytes.

    """
    return _import_completion_marker_matches(
        git_root / GIT_IMPORT_MARKER,
        b"malbolge-git-import/v1\n",
    )


def _open_import_marker_parent(marker: Path) -> int:
    """Pin an existing physical marker parent before exclusive creation.

    Returns:
        An open directory descriptor bound to the marker parent.

    Raises:
        InitializationError: The marker parent cannot be opened.

    """
    parent = marker.parent
    try:
        _reject_authority_parent_redirects(marker)
        before = parent.lstat()
        if type(before) is not os.stat_result or not stat.S_ISDIR(
            before.st_mode
        ):
            _fail("import marker parent must be a physical directory")
        return _open_local_state_parent(
            parent, expected_identity=(before.st_dev, before.st_ino)
        )
    except InitializationError as error:
        raise InitializationError(
            "import marker parent changed before creation"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("cannot open import marker parent") from error


def _require_import_marker_parent(marker: Path, descriptor: int) -> None:
    """Recheck the opened parent identity, not just its pathname.

    Raises:
        InitializationError: The opened parent cannot be reattested.

    """
    try:
        _require_local_state_parent_identity(marker.parent, descriptor)
    except InitializationError as error:
        raise InitializationError(
            "import marker parent changed during creation"
        ) from error


def _import_marker_leaf_status(
    marker: Path, parent_fd: int | None
) -> os.stat_result:
    if parent_fd is None:
        return marker.lstat()
    return os.stat(marker.name, dir_fd=parent_fd, follow_symlinks=False)


def _write_import_completion_marker(marker: Path, content: str) -> None:
    """Create a complete physical import marker without following a linked leaf.

    Failed creation or attestation raises an InitializationError.

    """
    parent_fd = (
        _open_import_marker_parent(marker) if os.name == POSIX_OS_NAME else None
    )
    try:
        _write_import_completion_marker_at_parent(marker, content, parent_fd)
    except BaseException:
        if parent_fd is not None:
            with suppress(OSError, ValueError, TypeError, RuntimeError):
                os.close(parent_fd)
        raise
    _close_import_marker_parent(parent_fd)
    if not _import_completion_marker_matches(marker, content.encode("ascii")):
        _fail("import marker changed after parent close")


def _close_import_marker_parent(parent_fd: int | None) -> None:
    if parent_fd is None:
        return
    try:
        os.close(parent_fd)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import marker parent close failed"
        ) from error


@dataclass(slots=True)
class _ImportMarkerPublication:
    """Owned marker descriptor and publication/cleanup state."""

    marker: Path
    parent_fd: int | None
    descriptor: int
    payload: bytes
    executable: bool
    owned: tuple[int, int] | None = None
    complete: bool = False


def _write_import_completion_marker_at_parent(
    marker: Path,
    content: str,
    parent_fd: int | None,
    *,
    executable: bool = False,
) -> None:
    """Publish marker bytes using the owned parent descriptor when possible."""
    _reject_authority_parent_redirects(marker)
    payload = _encode_import_marker(content)
    _require_absent_import_marker(marker)
    descriptor = _open_import_marker_leaf(marker, parent_fd)
    publication = _ImportMarkerPublication(
        marker=marker,
        parent_fd=parent_fd,
        descriptor=descriptor,
        payload=payload,
        executable=executable,
    )
    try:
        _publish_open_import_marker(publication)
    finally:
        _close_import_marker_publication(publication)


def _encode_import_marker(content: str) -> bytes:
    if type(content) is not str:
        _fail("import marker requires native text")
    try:
        return content.encode("ascii")
    except UnicodeEncodeError as error:
        raise InitializationError(
            "import marker requires ASCII text"
        ) from error


def _require_absent_import_marker(marker: Path) -> None:
    try:
        _ = marker.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("cannot inspect import marker") from error
    _fail("import marker already exists")


def _open_import_marker_leaf(marker: Path, parent_fd: int | None) -> int:
    flags = (
        os.O_WRONLY
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        if parent_fd is None:
            descriptor = os.open(marker, flags, 0o600)
        else:
            _require_import_marker_parent(marker, parent_fd)
            descriptor = os.open(marker.name, flags, 0o600, dir_fd=parent_fd)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("import marker creation failed") from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("import marker returned invalid descriptor")
    return descriptor


def _publish_open_import_marker(publication: _ImportMarkerPublication) -> None:
    try:
        publication.owned = _admit_open_import_marker(publication)
        _write_open_import_marker(publication)
        _verify_written_import_marker(publication)
        publication.complete = True
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("import marker write failed") from error


def _admit_open_import_marker(
    publication: _ImportMarkerPublication,
) -> tuple[int, int]:
    opened = os.fstat(publication.descriptor)
    physical = _import_marker_leaf_status(
        publication.marker, publication.parent_fd
    )
    if not _import_marker_descriptor_owns_leaf(opened, physical):
        _fail("import marker descriptor does not own physical leaf")
    return opened.st_dev, opened.st_ino


def _import_marker_descriptor_owns_leaf(
    opened: object, physical: object
) -> bool:
    if (
        type(opened) is not os.stat_result
        or type(physical) is not os.stat_result
    ):
        return False
    if not stat.S_ISREG(opened.st_mode) or not stat.S_ISREG(physical.st_mode):
        return False
    return (
        opened.st_nlink == 1
        and opened.st_size == physical.st_size == 0
        and (opened.st_dev, opened.st_ino) == (physical.st_dev, physical.st_ino)
    )


def _recheck_import_marker_parent(
    publication: _ImportMarkerPublication,
) -> None:
    if publication.parent_fd is not None:
        _require_import_marker_parent(publication.marker, publication.parent_fd)


def _write_open_import_marker(publication: _ImportMarkerPublication) -> None:
    _recheck_import_marker_parent(publication)
    if publication.executable:
        os.fchmod(publication.descriptor, 0o700)
    written = os.write(publication.descriptor, publication.payload)
    if type(written) is not int or written != len(publication.payload):
        _fail("import marker short or invalid byte count")


def _verify_written_import_marker(
    publication: _ImportMarkerPublication,
) -> None:
    finished = os.fstat(publication.descriptor)
    published = _import_marker_leaf_status(
        publication.marker, publication.parent_fd
    )
    if not _import_marker_written_receipts_match(
        publication, finished, published
    ):
        _fail("import marker changed during publication")
    _recheck_import_marker_parent(publication)
    if _read_authority_bytes(publication.marker) != publication.payload:
        _fail("import marker content mismatch")
    _recheck_import_marker_parent(publication)


def _import_marker_written_receipts_match(
    publication: _ImportMarkerPublication, finished: object, published: object
) -> bool:
    if (
        type(finished) is not os.stat_result
        or type(published) is not os.stat_result
    ):
        return False
    if (
        not stat.S_ISREG(published.st_mode)
        or finished.st_nlink != 1
        or finished.st_size != len(publication.payload)
    ):
        return False
    executable = not publication.executable or bool(
        finished.st_mode & stat.S_IXUSR
    )
    return executable and (
        (finished.st_dev, finished.st_ino) == publication.owned
        and (published.st_dev, published.st_ino) == publication.owned
    )


def _close_import_marker_publication(
    publication: _ImportMarkerPublication,
) -> None:
    try:
        os.close(publication.descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        publication.complete = False
        raise InitializationError("import marker close failed") from error
    finally:
        if not publication.complete and publication.owned is not None:
            _remove_owned_import_marker(publication)


def _remove_owned_import_marker(publication: _ImportMarkerPublication) -> None:
    marker = publication.marker
    parent_fd = publication.parent_fd
    with suppress(OSError, ValueError, TypeError, RuntimeError):
        physical = _import_marker_leaf_status(marker, parent_fd)
        if (
            type(physical) is not os.stat_result
            or (physical.st_dev, physical.st_ino) != publication.owned
        ):
            return
        if parent_fd is None:
            marker.unlink()
        else:
            os.unlink(marker.name, dir_fd=parent_fd)


def _admit_import_destination(destination: Path, component: str) -> None:
    """Require a physically absent import root under nonredirected parents."""
    _reject_authority_parent_redirects(destination)
    try:
        physical = destination.lstat()
    except FileNotFoundError:
        return
    if type(physical) is not os.stat_result:
        _fail(f"{component} import destination requires native file status")
    _fail(f"{component} import destination already exists: {destination}")


def _find_physical_import_ancestor(
    parent: Path,
) -> tuple[Path, list[Path], tuple[int, int]]:
    """Find the first physical ancestor and the absent children below it.

    Returns:
        Ancestor path, absent descendant paths and native directory identity.

    """
    absent: list[Path] = []
    while True:
        try:
            observed = parent.lstat()
        except FileNotFoundError:
            absent.append(parent)
            parent = parent.parent
            continue
        if type(observed) is not os.stat_result or not stat.S_ISDIR(
            observed.st_mode
        ):
            _fail("import destination ancestor must be a physical directory")
        return parent, absent, (observed.st_dev, observed.st_ino)


def _create_posix_import_root(destination: Path, component: str) -> int:
    """Create an absent root via the originally opened physical ancestor.

    Returns:
        Descriptor of the newly created directory, owned by the caller.

    """
    _reject_authority_parent_redirects(destination)
    ancestor, absent, identity = _find_physical_import_ancestor(
        destination.parent
    )
    parent_fd = _open_local_state_parent(ancestor, expected_identity=identity)
    try:
        _admit_import_destination(destination, component)
        for child in reversed(absent):
            _require_local_state_parent_identity(ancestor, parent_fd)
            os.mkdir(child.name, dir_fd=parent_fd)
            _require_local_state_parent_identity(ancestor, parent_fd)
            nested_fd = _open_local_state_parent(child)
            previous_fd = parent_fd
            parent_fd = nested_fd
            _close_local_state_parent(previous_fd)
            ancestor = child
        _require_local_state_parent_identity(ancestor, parent_fd)
        os.mkdir(destination.name, dir_fd=parent_fd)
        _require_local_state_parent_identity(ancestor, parent_fd)
        return _open_local_state_parent(destination)
    finally:
        _close_local_state_parent(parent_fd)


def _pinned_import_root_identity(descriptor: int) -> tuple[int, int]:
    """Retain the physical import root identity across its final close.

    Returns:
        The device and inode of the admitted import root.

    Raises:
        InitializationError: The physical import root cannot be attested.

    """
    try:
        opened = os.fstat(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "import root descriptor status failed"
        ) from error
    if type(opened) is not os.stat_result or not stat.S_ISDIR(opened.st_mode):
        _fail("import root descriptor must be a native directory")
    return opened.st_dev, opened.st_ino


def _require_import_root_after_close(
    destination: Path, expected: tuple[int, int]
) -> None:
    """Prevent replacement roots from inheriting the completion marker.

    Raises:
        InitializationError: The import root changes or cannot be inspected.

    """
    try:
        _reject_authority_parent_redirects(destination)
        current = destination.lstat()
    except (
        InitializationError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        raise InitializationError(
            "import root changed after directory close"
        ) from error
    if (
        type(current) is not os.stat_result
        or not stat.S_ISDIR(current.st_mode)
        or (current.st_dev, current.st_ino) != expected
    ):
        _fail("import root changed after directory close")


type ImportToolReceipt = tuple[
    tuple[int, int], tuple[int, int], int, int, bytes
]


def _imported_tool_output_receipt(path: Path) -> ImportToolReceipt:
    """Attest an imported executable under its physical directory handle.

    Returns:
        The parent identity, file identity, size, mode, and digest of the
        imported tool.

    Raises:
        InitializationError: The imported tool cannot be attested.

    """
    _reject_authority_parent_redirects(path)
    try:
        parent = path.parent.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("imported tool parent missing") from error
    if type(parent) is not os.stat_result or not stat.S_ISDIR(parent.st_mode):
        _fail("imported tool parent must be physical")
    parent_id = parent.st_dev, parent.st_ino
    parent_fd = _open_local_state_parent(
        path.parent, expected_identity=parent_id
    )
    try:
        try:
            observed = os.stat(
                path.name, dir_fd=parent_fd, follow_symlinks=False
            )
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise InitializationError("imported tool status failed") from error
        if type(observed) is not os.stat_result or not stat.S_ISREG(
            observed.st_mode
        ):
            _fail("imported tool must remain physical")
        digest = _verified_import_file_digest(
            path.name, observed, source_fd=parent_fd
        )
        _require_local_state_parent_identity(path.parent, parent_fd)
        return (
            parent_id,
            (observed.st_dev, observed.st_ino),
            observed.st_size,
            stat.S_IMODE(observed.st_mode),
            digest,
        )
    finally:
        _close_local_state_parent(parent_fd)


def _require_imported_tool_outputs_unchanged(
    receipts: tuple[tuple[Path, ImportToolReceipt], ...],
    marker: Path,
    marker_owner: tuple[int, int],
    *,
    expected_root: tuple[int, int],
) -> None:
    """Invalidate only the owned marker when late tool bytes have changed."""
    try:
        stable = all(
            _imported_tool_output_receipt(path) == receipt
            for path, receipt in receipts
        )
    except InitializationError:
        stable = False
    if not stable:
        _retire_owned_local_marker(marker, marker_owner, expected_root)
        _fail("imported tool changed after root close")


def _write_import_file_payload(input_fd: int, output_fd: int) -> None:
    """Write all source bytes to the opened destination descriptor."""
    while content := os.read(input_fd, 1_048_576):
        remaining = memoryview(content)
        while remaining:
            written = os.write(output_fd, remaining)
            if type(written) is not int or written <= 0:
                _fail("import file copy byte count invalid")
            remaining = remaining[written:]


def _open_verified_import_input(
    source: Path | str, source_fd: int | None, original: os.stat_result
) -> int:
    """Open the same physical regular file observed before hardlink failure.

    Returns:
        File descriptor whose ownership transfers to the caller.

    """
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    input_fd = os.open(source, flags, dir_fd=source_fd)
    try:
        opened = os.fstat(input_fd)
        if type(opened) is not os.stat_result or not stat.S_ISREG(
            opened.st_mode
        ):
            _fail("import source changed before copy")
        if (opened.st_dev, opened.st_ino) != (original.st_dev, original.st_ino):
            _fail("import source changed before copy")
    except BaseException:
        os.close(input_fd)
        raise
    return input_fd


def _copy_import_file_contents(
    input_fd: int, destination: Path, parent_fd: int
) -> tuple[int, int]:
    """Copy opened file bytes to a pinned destination descriptor.

    Returns:
        Native identity of the newly written destination file.

    """
    opened = os.fstat(input_fd)
    output_fd = os.open(
        destination.name,
        os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0),
        0o600,
        dir_fd=parent_fd,
    )
    try:
        _write_import_file_payload(input_fd, output_fd)
        os.fchmod(output_fd, stat.S_IMODE(opened.st_mode))
        copied = os.fstat(output_fd)
        if type(copied) is not os.stat_result:
            _fail("import file copy size mismatch")
        if copied.st_size != opened.st_size:
            _fail("import file copy size mismatch")
        return copied.st_dev, copied.st_ino
    finally:
        os.close(output_fd)


def _verify_import_source_unchanged(
    source: Path | str,
    source_fd: int | None,
    original: os.stat_result,
    *,
    hardlinked: bool,
) -> os.stat_result:
    """Return verified host source status, allowing a hardlink's ctime update.

    Returns:
        The rechecked native source metadata.

    """
    current = os.stat(source, dir_fd=source_fd, follow_symlinks=False)
    if not _import_digest_receipt_matches(current, original):
        _fail("import file changed during copy")
    if not hardlinked and current.st_ctime_ns != original.st_ctime_ns:
        _fail("import file changed during copy")
    return current


def _verify_import_destination_unchanged(
    destination: Path,
    parent_fd: int,
    original: os.stat_result,
    *,
    copied_inode: tuple[int, int],
) -> None:
    """Reject an import target whose identity or size changed after copying."""
    observed = os.stat(
        destination.name, dir_fd=parent_fd, follow_symlinks=False
    )
    if type(observed) is not os.stat_result or not stat.S_ISREG(
        observed.st_mode
    ):
        _fail("import file changed during copy")
    if (observed.st_dev, observed.st_ino) != copied_inode:
        _fail("import file changed during copy")
    if observed.st_size != original.st_size:
        _fail("import file changed during copy")


def _link_or_copy_import_file(
    source: Path | str,
    destination: Path,
    parent_fd: int,
    *,
    source_fd: int | None,
) -> None:
    """Copy a regular host file with identity checks on both physical roots."""
    _require_local_state_parent_identity(destination.parent, parent_fd)
    original = os.stat(source, dir_fd=source_fd, follow_symlinks=False)
    if type(original) is not os.stat_result or not stat.S_ISREG(
        original.st_mode
    ):
        _fail("import source file must be physical")
    pinned_digest = _verified_import_file_digest(
        source, original, source_fd=source_fd
    )
    copied_inode = original.st_dev, original.st_ino
    hardlinked = True
    try:
        os.link(
            source,
            destination.name,
            src_dir_fd=source_fd,
            dst_dir_fd=parent_fd,
            follow_symlinks=False,
        )
    except OSError:
        hardlinked = False
        input_fd = _open_verified_import_input(source, source_fd, original)
        try:
            copied_inode = _copy_import_file_contents(
                input_fd, destination, parent_fd
            )
        finally:
            os.close(input_fd)
    _ = _verify_import_source_unchanged(
        source, source_fd, original, hardlinked=hardlinked
    )
    _verify_import_destination_unchanged(
        destination, parent_fd, original, copied_inode=copied_inode
    )
    if (
        _verified_import_file_digest(source, original, source_fd=source_fd)
        != pinned_digest
    ):
        _fail("import file changed during copy")
    if not hardlinked:
        _verify_copied_import_payload(
            destination,
            parent_fd,
            copied_inode=copied_inode,
            pinned_digest=pinned_digest,
        )
    _require_local_state_parent_identity(destination.parent, parent_fd)


def _verify_copied_import_payload(
    destination: Path,
    parent_fd: int,
    *,
    copied_inode: tuple[int, int],
    pinned_digest: bytes,
) -> None:
    copied = os.stat(destination.name, dir_fd=parent_fd, follow_symlinks=False)
    if (
        type(copied) is not os.stat_result
        or (copied.st_dev, copied.st_ino) != copied_inode
        or _verified_import_file_digest(
            destination.name, copied, source_fd=parent_fd
        )
        != pinned_digest
    ):
        _fail("import file changed during copy")


def _copy_import_file_at_parent(
    source: Path | str,
    destination: Path,
    parent_fd: int,
    *,
    source_fd: int | None = None,
) -> None:
    """Copy or hardlink a regular host file into a pinned physical directory.

    Raises:
        InitializationError: If the source or destination ceases to be owned.

    """
    try:
        _link_or_copy_import_file(
            source, destination, parent_fd, source_fd=source_fd
        )
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "import file copy failed"
        raise InitializationError(detail) from error


def _copy_import_tree_at_parent(
    source: Path, destination: Path, destination_fd: int
) -> None:
    """Copy a tree through an anchored import root descriptor.

    Raises:
        InitializationError: If the source cannot be opened as a directory.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        # The source root may be a legitimate host-managed directory alias.
        source_fd = os.open(source, flags & ~getattr(os, "O_NOFOLLOW", 0))
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "cannot open physical import source tree"
        raise InitializationError(detail) from error
    try:
        _copy_import_members_at_parent(source_fd, destination, destination_fd)
    finally:
        _close_local_state_parent(source_fd)


def _open_posix_import_child(parent: Path, descriptor: int, name: str) -> int:
    """Create and open a new import child through the original parent.

    Returns:
        Native descriptor of the newly created directory.

    """
    _require_local_state_parent_identity(parent, descriptor)
    os.mkdir(name, dir_fd=descriptor)
    _require_local_state_parent_identity(parent, descriptor)
    return _open_local_state_parent(parent / name)


def _copy_import_directory_member(
    source_fd: int,
    destination_fd: int,
    *,
    target: Path,
    original: os.stat_result,
) -> None:
    """Recurse into an identity-checked physical source directory."""
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    os.mkdir(target.name, 0o700, dir_fd=destination_fd)
    nested_source_fd = os.open(target.name, flags, dir_fd=source_fd)
    try:
        nested_destination_fd = _open_local_state_parent(target)
        try:
            actual = os.fstat(nested_source_fd)
            if type(actual) is not os.stat_result or (
                actual.st_dev,
                actual.st_ino,
            ) != (original.st_dev, original.st_ino):
                _fail("import source directory changed")
            _copy_import_members_at_parent(
                nested_source_fd, target, nested_destination_fd
            )
            os.fchmod(nested_destination_fd, stat.S_IMODE(original.st_mode))
        finally:
            _close_local_state_parent(nested_destination_fd)
    finally:
        _close_local_state_parent(nested_source_fd)


def _copy_import_symlink_member(
    source_fd: int,
    destination_fd: int,
    *,
    target: Path,
    original: os.stat_result,
) -> None:
    """Preserve a host symlink only while its source identity is unchanged."""
    link = os.readlink(target.name, dir_fd=source_fd)
    if type(link) is not str:
        _fail("import source link requires native target")
    current = os.stat(target.name, dir_fd=source_fd, follow_symlinks=False)
    if type(current) is not os.stat_result or (
        current.st_dev,
        current.st_ino,
    ) != (original.st_dev, original.st_ino):
        _fail("import source link changed during copy")
    os.symlink(link, target.name, dir_fd=destination_fd)


def _copy_import_tree_member(
    source_fd: int,
    destination_fd: int,
    *,
    target: Path,
    original: os.stat_result,
) -> None:
    """Import one source member without following its destination pathname."""
    if stat.S_ISDIR(original.st_mode):
        _copy_import_directory_member(
            source_fd, destination_fd, target=target, original=original
        )
    elif stat.S_ISLNK(original.st_mode):
        _copy_import_symlink_member(
            source_fd, destination_fd, target=target, original=original
        )
    elif stat.S_ISREG(original.st_mode):
        _copy_import_file_at_parent(
            target.name, target, destination_fd, source_fd=source_fd
        )
    else:
        _fail("import source tree requires regular files and links")


def _copy_scanned_import_member(
    source_fd: int,
    destination: Path,
    destination_fd: int,
    *,
    member: os.DirEntry[str],
) -> None:
    """Validate and copy one native directory entry into an anchored root."""
    if type(member) is not os.DirEntry or type(member.name) is not str:
        _fail("import source requires native directory members")
    name = member.name
    if not name or name in {".", ".."} or os.sep in name:
        _fail("import source has invalid member name")
    original = os.stat(name, dir_fd=source_fd, follow_symlinks=False)
    if type(original) is not os.stat_result:
        _fail("import source requires native member status")
    _require_local_state_parent_identity(destination, destination_fd)
    _copy_import_tree_member(
        source_fd, destination_fd, target=destination / name, original=original
    )
    _require_local_state_parent_identity(destination, destination_fd)


def _copy_import_members_at_parent(
    source_fd: int, destination: Path, destination_fd: int
) -> None:
    """Recurse through descriptor-relative source and destination members.

    Raises:
        InitializationError: If a directory or member changes during copying.

    """
    try:
        _require_local_state_parent_identity(destination, destination_fd)
        _scan_import_members_at_parent(source_fd, destination, destination_fd)
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "import source tree copy failed"
        raise InitializationError(detail) from error


def _scan_import_members_at_parent(
    source_fd: int, destination: Path, destination_fd: int
) -> None:
    complete = False
    with os.scandir(source_fd) as members:
        for member in members:
            _copy_scanned_import_member(
                source_fd, destination, destination_fd, member=member
            )
        # A substituted scan context may suppress a mid-copy failure.
        # A partial source inventory cannot certify import completion.
        complete = True
    if not complete:
        _fail("import source tree scan was suppressed")


def _copy_posix_git_binary(
    git: Path, destination: Path, root_fd: int, *, windows: bool
) -> None:
    """Populate Git bin via the descriptor-bound physical root."""
    bin_fd = _open_posix_import_child(destination, root_fd, "bin")
    try:
        native_name = "git.exe" if windows else "git"
        native = destination / "bin" / native_name
        _copy_import_file_at_parent(git, native, bin_fd)
        _copy_import_file_at_parent(
            native.name, destination / "bin/git.bin", bin_fd, source_fd=bin_fd
        )
    finally:
        _close_local_state_parent(bin_fd)


def _copy_posix_git_helpers(
    exec_path: Path, destination: Path, root_fd: int
) -> None:
    """Populate Git helper tree without following an exchanged root path."""
    libexec = destination / "libexec"
    libexec_fd = _open_posix_import_child(destination, root_fd, "libexec")
    try:
        git_core_fd = _open_posix_import_child(libexec, libexec_fd, "git-core")
    finally:
        _close_local_state_parent(libexec_fd)
    try:
        _copy_import_tree_at_parent(
            exec_path, libexec / "git-core", git_core_fd
        )
    finally:
        _close_local_state_parent(git_core_fd)


def _import_posix_git_installation(
    git: Path, exec_path: Path, destination: Path, *, windows: bool
) -> None:
    """Use one pinned POSIX destination root for the full Git import."""
    root_fd = _create_posix_import_root(destination, "Git")
    try:
        expected_root = _pinned_import_root_identity(root_fd)
        _copy_posix_git_binary(git, destination, root_fd, windows=windows)
        _copy_posix_git_helpers(exec_path, destination, root_fd)
        marker = destination / GIT_IMPORT_MARKER
        _write_import_completion_marker_at_parent(
            marker, "malbolge-git-import/v1\n", root_fd
        )
        marker_owner = _owned_import_file_identity(marker, root_fd)
        tools = (destination / "bin/git", destination / "bin/git.bin")
        if windows:
            tools = (destination / "bin/git.exe", destination / "bin/git.bin")
        receipts = tuple(
            (tool, _imported_tool_output_receipt(tool)) for tool in tools
        )
    finally:
        _close_local_state_parent(root_fd)
    _require_import_root_after_close(destination, expected_root)
    _require_imported_tool_outputs_unchanged(
        receipts, marker, marker_owner, expected_root=expected_root
    )


def _import_portable_git_installation(
    git: Path, exec_path: Path, destination: Path, *, windows: bool
) -> None:
    """Preserve the non-POSIX Git import fallback."""
    _admit_import_destination(destination, "Git")
    destination.mkdir(parents=True, exist_ok=False)
    native_name = "git.exe" if windows else "git"
    native = destination / "bin" / native_name
    native.parent.mkdir(parents=True)
    _ = _link_or_copy(str(git), str(native))
    _ = _link_or_copy(str(native), str(destination / "bin/git.bin"))
    _ = shutil.copytree(
        exec_path,
        destination / "libexec" / "git-core",
        copy_function=_link_or_copy,
        symlinks=True,
    )
    _write_import_completion_marker(
        destination / GIT_IMPORT_MARKER,
        "malbolge-git-import/v1\n",
    )


def import_git_installation(
    git: Path,
    exec_path: Path,
    destination: Path,
    *,
    windows: bool,
) -> Path:
    """Import native Git runtime state and add one neutral Jig alias.

    Returns:
        Repository-local platform-neutral Git executable alias.

    """
    if _supports_pinned_local_state_directories():
        _import_posix_git_installation(
            git, exec_path, destination, windows=windows
        )
    else:
        _import_portable_git_installation(
            git, exec_path, destination, windows=windows
        )
    if not git_import_complete(destination):
        _fail("Git import marker changed after root close")
    return destination / "bin/git.bin"


def _optional_host_executable(executable_name: str) -> Path | None:
    """Admit only a native nonempty PATH resolver result.

    Returns:
        An absolute executable path or None if discovery is not admitted.

    """
    try:
        resolved = which(executable_name)
    except OSError, ValueError, TypeError, RuntimeError:
        return None
    if type(resolved) is not str or not resolved or not resolved.isprintable():
        return None
    executable = Path(resolved)
    return executable if executable.is_absolute() else None


def observe_host_git(platform_id: str) -> GitHostObservation | None:
    """Observe one native Git installation without making it authority.

    Returns:
        Complete host Git observation, otherwise None.

    """
    windows = _platform_family(platform_id, WINDOWS_SYSTEM)
    executable_name = "git.exe" if windows else "git"
    executable = _optional_host_executable(executable_name)
    if executable is None:
        return None
    version_line = _run_git_version(executable)
    exec_path = _run_git_exec_path(executable)
    if version_line is None or exec_path is None:
        return None
    return GitHostObservation(executable, exec_path, version_line)


def import_host_git(
    root: Path,
    platform_id: str,
    observation: GitHostObservation,
) -> Path | None:
    """Import matching observed Git into one repository-local portable layout.

    Returns:
        Neutral Git alias when admitted and imported, otherwise None.

    """
    required = _configured_git_version(root)
    destination = root / ".dependencies" / "git" / required
    alias = destination / "bin" / "git.bin"
    if (
        git_import_complete(destination)
        and _imported_binary_alias_ready(
            alias, windows=_platform_family(platform_id, WINDOWS_SYSTEM)
        )
        and _git_helper_tree_ready(destination)
    ):
        return alias
    if destination.exists():
        _fail(f"incomplete Git import already exists: {destination}")
    admitted = (
        git_version_line_matches(required, observation.version_line)
        and observation.exec_path.is_dir()
    )
    if not admitted:
        return None
    windows = _platform_family(platform_id, WINDOWS_SYSTEM)
    return import_git_installation(
        observation.executable,
        observation.exec_path,
        destination,
        windows=windows,
    )


def rust_toolchain_import_complete(toolchain_root: Path) -> bool:
    """Return whether one imported toolchain reached its final marker.

    Returns:
        True only when a stable, unlinked marker has exact expected bytes.

    """
    return _import_completion_marker_matches(
        toolchain_root / RUST_IMPORT_MARKER,
        b"malbolge-rust-toolchain-import/v1\n",
    )


def _rust_linux_linker_environment(platform_id: str) -> str | None:
    variables = {
        "linux-x86_64": "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER",
        "linux-aarch64": "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER",
    }
    return variables.get(platform_id)


def _rust_validation_tool_ids(toolchain_root: Path) -> tuple[str, ...]:
    if toolchain_root.name == RUST_NIGHTLY_CHANNEL:
        return (RUST_CLIPPY_TOOL, "cargo-fmt")
    return ("cargo",)


class _RustAdapterLeafKind(StrEnum):
    """Publication policy for an owned adapter marker, script or alias."""

    MARKER = "marker"
    SCRIPT = "script"
    ALIAS = "alias"


def _publish_rust_adapter_file_at_parent(
    path: Path,
    payload: bytes,
    parent_fd: int,
    *,
    kind: _RustAdapterLeafKind,
) -> None:
    """Replace an admitted adapter leaf through its original physical parent.

    Raises:
        InitializationError: Physical adapter publication fails.

    """
    try:
        _prepare_rust_adapter_leaf(path, parent_fd, kind)
        _write_import_completion_marker_at_parent(
            path,
            payload.decode("ascii"),
            parent_fd,
            executable=kind is not _RustAdapterLeafKind.MARKER,
        )
        _require_local_state_parent_identity(path.parent, parent_fd)
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError("Rust adapter publication failed") from error


def _prepare_rust_adapter_leaf(
    path: Path, parent_fd: int, kind: _RustAdapterLeafKind
) -> None:
    _require_local_state_parent_identity(path.parent, parent_fd)
    _admit_rust_adapter_write_target(
        path, allow_hardlink=kind is _RustAdapterLeafKind.ALIAS
    )
    with suppress(FileNotFoundError):
        os.unlink(path.name, dir_fd=parent_fd)
    _require_local_state_parent_identity(path.parent, parent_fd)


def _write_verified_rust_adapter_script(
    path: Path,
    script: str,
    *,
    parent_fd: int | None = None,
    allow_hardlink: bool = False,
) -> None:
    """Reject incomplete generated Rust wrapper source writes."""
    if parent_fd is not None:
        _publish_rust_adapter_file_at_parent(
            path,
            script.encode("ascii"),
            parent_fd,
            kind=(
                _RustAdapterLeafKind.ALIAS
                if allow_hardlink
                else _RustAdapterLeafKind.SCRIPT
            ),
        )
        return
    written = path.write_text(
        script,
        encoding="ascii",
        newline="\n",
    )
    complete_count = type(written) is int and written == len(script)
    if complete_count and _read_rust_adapter_leaf(path) == script.encode(
        "ascii"
    ):
        return
    message = (
        "Rust adapter script content mismatch"
        if complete_count
        else "Rust adapter short or invalid character count"
    )
    _discard_incomplete_rust_adapter(path, message)


def _read_rust_adapter_leaf(path: Path) -> bytes | None:
    try:
        return _read_authority_bytes(path)
    except (
        InitializationError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ):
        return None


def _discard_incomplete_rust_adapter(path: Path, message: str) -> Never:
    try:
        path.unlink(missing_ok=True)
    except OSError as error:
        _fail(f"{message}; {error}")
    _fail(message)


def _rust_validation_alias_script(tool_id: str, linker_environment: str) -> str:
    """Construct the deterministic Linux Cargo validation wrapper.

    Returns:
        The exact shell source for the requested tool.

    """
    directory = "tool_dir=${0%/*}"
    environment: tuple[str, ...] = ()
    if tool_id == RUST_CLIPPY_TOOL:
        # Clippy uses a different compiler ABI from product Cargo. Override
        # its repository config and isolate both Cargo artifact directories.
        directory = 'tool_dir=$(CDPATH= cd "${0%/*}" && pwd -P) || exit 1'
        environment = (
            'export CARGO="$tool_dir/cargo"',
            'export RUSTC="$tool_dir/rustc"',
            (
                'export CARGO_TARGET_DIR="$tool_dir/../../../../'
                '.cache/rust/nightly-clippy"'
            ),
            'export CARGO_BUILD_BUILD_DIR="$CARGO_TARGET_DIR"',
        )
    return (
        "\n".join((
            "#!/bin/sh",
            directory,
            f'export {linker_environment}="$tool_dir/cc"',
            *environment,
            f'exec "$tool_dir/{tool_id}" "$@"',
        ))
        + "\n"
    )


def _write_rust_validation_alias(
    toolchain_root: Path,
    tool_id: str,
    linker_environment: str,
    *,
    parent_fd: int | None = None,
) -> Path:
    native = toolchain_root / "bin" / tool_id
    if not native.is_file():
        _fail(f"imported Rust validation tool is missing: {native}")
    alias = toolchain_root / "bin" / f"{tool_id}.bin"
    if parent_fd is None:
        alias.unlink(missing_ok=True)
    else:
        _require_local_state_parent_identity(alias.parent, parent_fd)
    script = _rust_validation_alias_script(tool_id, linker_environment)
    _write_verified_rust_adapter_script(
        alias, script, parent_fd=parent_fd, allow_hardlink=True
    )
    if parent_fd is None:
        alias.chmod(alias.stat().st_mode | stat.S_IXUSR)
    return alias


def _admit_rust_adapter_write_target(
    path: Path, *, allow_hardlink: bool = False
) -> None:
    _reject_authority_parent_redirects(path)
    if path.is_symlink() or path.is_junction():
        _fail(f"Rust adapter write target must not redirect: {path}")
    try:
        metadata = path.lstat()
    except FileNotFoundError:
        return
    _admit_rust_adapter_leaf_status(
        path, metadata, allow_hardlink=allow_hardlink
    )


def _admit_rust_adapter_leaf_status(
    path: Path, metadata: object, *, allow_hardlink: bool
) -> None:
    if type(metadata) is not os.stat_result:
        _fail(f"Rust adapter write target requires native file status: {path}")
    if not stat.S_ISREG(metadata.st_mode):
        _fail(f"Rust adapter write target must be regular: {path}")
    if not allow_hardlink and metadata.st_nlink != 1:
        _fail(f"Rust adapter write target must not be hardlinked: {path}")


def _write_verified_rust_adapter_marker(
    marker: Path, *, parent_fd: int | None = None
) -> None:
    """Reject incomplete Linux Rust adapter readiness metadata."""
    if parent_fd is not None:
        _publish_rust_adapter_file_at_parent(
            marker,
            RUST_LINUX_ADAPTER_CONTENT,
            parent_fd,
            kind=_RustAdapterLeafKind.MARKER,
        )
        return
    written = marker.write_bytes(RUST_LINUX_ADAPTER_CONTENT)
    complete_count = type(written) is int and written == len(
        RUST_LINUX_ADAPTER_CONTENT
    )
    if (
        complete_count
        and _read_rust_adapter_leaf(marker) == RUST_LINUX_ADAPTER_CONTENT
    ):
        return
    message = (
        "Rust adapter marker content mismatch"
        if complete_count
        else "Rust adapter marker short or invalid byte count"
    )
    _discard_incomplete_rust_adapter(marker, message)


def _rust_adapter_parent_identity(parent: Path) -> tuple[int, int]:
    """Capture an admitted physical toolchain directory before leaf validation.

    Returns:
        The admitted toolchain directory device and inode.

    Raises:
        InitializationError: Toolchain parent inspection fails.

    """
    try:
        _admit_local_directory(parent)
        observed = parent.lstat()
    except InitializationError as error:
        raise InitializationError(
            "Rust adapter parent must not redirect"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "cannot inspect Rust adapter parent"
        ) from error
    if type(observed) is not os.stat_result or not stat.S_ISDIR(
        observed.st_mode
    ):
        _fail("Rust adapter parent must be physical")
    return observed.st_dev, observed.st_ino


def _owned_import_file_identity(
    leaf: Path, parent_fd: int | None
) -> tuple[int, int]:
    """Capture a publisher-owned regular inode before closing its parent.

    Returns:
        The device and inode of the publisher-owned regular file.

    Raises:
        InitializationError: The owned file cannot be attested.

    """
    try:
        observed = _import_marker_leaf_status(leaf, parent_fd)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "Rust adapter published leaf missing"
        ) from error
    if (
        type(observed) is not os.stat_result
        or not stat.S_ISREG(observed.st_mode)
        or observed.st_nlink != 1
    ):
        _fail("Rust adapter published leaf changed during creation")
    return observed.st_dev, observed.st_ino


def _rust_adapter_outputs_ready(
    marker: Path,
    owned_marker: tuple[int, int],
    generated: tuple[tuple[Path, bytes, tuple[int, int]], ...],
) -> bool:
    """Reattest owned script inodes and bytes after closing both parents.

    Returns:
        Whether both owned adapter scripts retain their identities and bytes.

    """
    if (
        not _import_completion_marker_matches(
            marker, RUST_LINUX_ADAPTER_CONTENT
        )
        or _owned_import_file_identity(marker, None) != owned_marker
    ):
        return False
    return all(starmap(_rust_adapter_output_ready, generated))


def _rust_adapter_output_ready(
    script: Path, payload: bytes, owned: tuple[int, int]
) -> bool:
    if not _import_completion_marker_matches(script, payload):
        return False
    try:
        observed = script.lstat()
        return (
            type(observed) is os.stat_result
            and bool(observed.st_mode & stat.S_IXUSR)
            and (observed.st_dev, observed.st_ino) == owned
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _retire_owned_local_marker(
    marker: Path,
    owned: tuple[int, int],
    root_identity: tuple[int, int] | None,
) -> None:
    """Invalidate only the original marker, never a swapped foreign leaf."""
    with suppress(
        InitializationError, OSError, ValueError, TypeError, RuntimeError
    ):
        parent_fd = (
            _open_local_state_parent(
                marker.parent, expected_identity=root_identity
            )
            if root_identity is not None
            else None
        )
        try:
            _retire_owned_local_marker_at_parent(marker, owned, parent_fd)
        finally:
            if parent_fd is not None:
                _close_local_state_parent(parent_fd)


def _retire_owned_local_marker_at_parent(
    marker: Path, owned: tuple[int, int], parent_fd: int | None
) -> None:
    if parent_fd is not None:
        _require_local_state_parent_identity(marker.parent, parent_fd)
    current = _import_marker_leaf_status(marker, parent_fd)
    if not _owned_single_link_file_matches(current, owned):
        return
    if parent_fd is None:
        marker.unlink()
    else:
        os.unlink(marker.name, dir_fd=parent_fd)


def _owned_single_link_file_matches(
    status: object, owned: tuple[int, int]
) -> bool:
    if type(status) is not os.stat_result:
        return False
    return (
        stat.S_ISREG(status.st_mode)
        and status.st_nlink == 1
        and (status.st_dev, status.st_ino) == owned
    )


@dataclass(frozen=True)
class _RustAdapterPlan:
    root: Path
    adapter: Path
    marker: Path
    tool_ids: tuple[str, ...]
    linker_environment: str
    adapter_script: str
    generated: tuple[tuple[Path, bytes], ...]
    root_identity: tuple[int, int] | None
    bin_identity: tuple[int, int] | None


def _plan_rust_linker_adapters(
    toolchain_root: Path, linker_path: str, linker_environment: str
) -> _RustAdapterPlan:
    adapter = toolchain_root / "bin" / "cc"
    marker = toolchain_root / RUST_LINUX_ADAPTER_MARKER
    tool_ids = _rust_validation_tool_ids(toolchain_root)
    aliases = tuple(
        toolchain_root / "bin" / f"{tool_id}.bin" for tool_id in tool_ids
    )
    adapter_script = f'#!/bin/sh\nexec {linker_path} "$@"\n'
    generated = (
        (adapter, adapter_script.encode("ascii")),
        *(
            (
                alias,
                _rust_validation_alias_script(
                    tool_id, linker_environment
                ).encode("ascii"),
            )
            for tool_id, alias in zip(tool_ids, aliases, strict=True)
        ),
    )
    root_identity = (
        _rust_adapter_parent_identity(toolchain_root)
        if os.name == POSIX_OS_NAME
        else None
    )
    bin_identity = (
        _rust_adapter_parent_identity(adapter.parent)
        if os.name == POSIX_OS_NAME
        else None
    )
    _admit_rust_adapter_write_target(adapter)
    _admit_rust_adapter_write_target(marker)
    for alias in aliases:
        # Unlink neutral aliases before writing: their native source may
        # share the original hardlinked inode.
        _admit_rust_adapter_write_target(alias, allow_hardlink=True)
    return _RustAdapterPlan(
        root=toolchain_root,
        adapter=adapter,
        marker=marker,
        tool_ids=tool_ids,
        linker_environment=linker_environment,
        adapter_script=adapter_script,
        generated=generated,
        root_identity=root_identity,
        bin_identity=bin_identity,
    )


def _recheck_rust_adapter_root(root: Path, root_fd: int | None) -> None:
    if root_fd is not None:
        _require_local_state_parent_identity(root, root_fd)


def _write_rust_adapter_outputs(
    plan: _RustAdapterPlan, root_fd: int | None, bin_fd: int | None
) -> tuple[list[tuple[int, int]], tuple[int, int]]:
    generated_identities: list[tuple[int, int]] = []
    _recheck_rust_adapter_root(plan.root, root_fd)
    _write_verified_rust_adapter_script(
        plan.adapter, plan.adapter_script, parent_fd=bin_fd
    )
    if bin_fd is None:
        plan.adapter.chmod(plan.adapter.stat().st_mode | stat.S_IXUSR)
    generated_identities.append(
        _owned_import_file_identity(plan.adapter, bin_fd)
    )
    for tool_id in plan.tool_ids:
        _recheck_rust_adapter_root(plan.root, root_fd)
        alias = _write_rust_validation_alias(
            plan.root, tool_id, plan.linker_environment, parent_fd=bin_fd
        )
        generated_identities.append(_owned_import_file_identity(alias, bin_fd))
    _recheck_rust_adapter_root(plan.root, root_fd)
    _write_verified_rust_adapter_marker(plan.marker, parent_fd=root_fd)
    return generated_identities, _owned_import_file_identity(
        plan.marker, root_fd
    )


def _publish_rust_adapter_plan(
    plan: _RustAdapterPlan,
) -> tuple[list[tuple[int, int]], tuple[int, int]]:
    # Pin both original directories through every publication.
    root_fd = (
        _open_local_state_parent(
            plan.root, expected_identity=plan.root_identity
        )
        if plan.root_identity is not None
        else None
    )
    try:
        bin_fd = (
            _open_local_state_parent(
                plan.adapter.parent, expected_identity=plan.bin_identity
            )
            if plan.bin_identity is not None
            else None
        )
        try:
            return _write_rust_adapter_outputs(plan, root_fd, bin_fd)
        finally:
            if bin_fd is not None:
                _close_local_state_parent(bin_fd)
    finally:
        if root_fd is not None:
            _close_local_state_parent(root_fd)


def _reattest_rust_adapter_plan(
    plan: _RustAdapterPlan,
    generated_identities: list[tuple[int, int]],
    owned_marker: tuple[int, int],
) -> None:
    receipts = tuple(
        (leaf, payload, owned)
        for (leaf, payload), owned in zip(
            plan.generated, generated_identities, strict=True
        )
    )
    stable = _rust_adapter_outputs_ready(plan.marker, owned_marker, receipts)
    if plan.root_identity is not None:
        try:
            _require_import_root_after_close(plan.root, plan.root_identity)
            if plan.bin_identity is not None:
                _require_import_root_after_close(
                    plan.adapter.parent, plan.bin_identity
                )
        except InitializationError:
            stable = False
    if not stable:
        _retire_owned_local_marker(
            plan.marker, owned_marker, plan.root_identity
        )
        _fail("Rust adapter generated outputs changed after parent close")


def _write_rust_toolchain_linker_adapters(
    toolchain_root: Path,
    linker_path: str,
    linker_environment: str,
) -> Path:
    plan = _plan_rust_linker_adapters(
        toolchain_root, linker_path, linker_environment
    )
    generated_identities, owned_marker = _publish_rust_adapter_plan(plan)
    _reattest_rust_adapter_plan(plan, generated_identities, owned_marker)
    return plan.adapter


def write_rust_linker_adapters(
    toolchain_roots: tuple[Path, ...],
    platform_id: str,
    *,
    linker: Path | None = None,
) -> tuple[Path, ...]:
    """Bind imported Linux Rust validation to one explicit host linker.

    Returns:
        Repository-local linker adapter paths, or empty outside Linux.

    """
    linker_environment = _rust_linux_linker_environment(platform_id)
    if linker_environment is None:
        return ()
    selected = linker
    if selected is None:
        resolved = which("cc")
        if resolved is None:
            return ()
        selected = Path(resolved)
    linker_path = shlex.quote(str(selected.resolve()))
    return tuple(
        _write_rust_toolchain_linker_adapters(
            root,
            linker_path,
            linker_environment,
        )
        for root in toolchain_roots
    )


_RUST_TOOL_ID_SEGMENT_ERROR: Final = (
    "imported Rust tool ID must be one repository-local path segment"
)


def _admit_rust_import_tool_ids(tool_ids: tuple[str, ...]) -> None:
    """Keep neutral Rust alias names to one unambiguous local path segment."""
    if type(tool_ids) is not tuple:
        _fail("imported Rust tool IDs must be a native tuple")
    for tool_id in tool_ids:
        if type(tool_id) is not str or not tool_id:
            _fail(_RUST_TOOL_ID_SEGMENT_ERROR)
        _ = _path_segment(tool_id, "imported Rust tool ID")


def _rust_import_alias_status(
    path: Path, parent_fd: int | None
) -> os.stat_result:
    if parent_fd is None:
        return path.lstat()
    return os.stat(path.name, dir_fd=parent_fd, follow_symlinks=False)


@dataclass
class _RustAliasPublication:
    native: Path
    alias: Path
    parent_fd: int
    native_status: os.stat_result
    expected: tuple[int, int]
    created: tuple[int, int] | None = None
    complete: bool = False


def _rust_regular_receipt_matches(
    observed: object, expected: tuple[int, int] | None
) -> bool:
    return (
        type(observed) is os.stat_result
        and stat.S_ISREG(observed.st_mode)
        and (observed.st_dev, observed.st_ino) == expected
    )


def _write_rust_alias_payload(source_fd: int, target_fd: int) -> None:
    while content := os.read(source_fd, 1_048_576):
        remaining = memoryview(content)
        while remaining:
            written = os.write(target_fd, remaining)
            if type(written) is not int or written <= 0:
                _fail("imported Rust alias short or invalid byte count")
            remaining = remaining[written:]


def _write_rust_alias_copy(
    publication: _RustAliasPublication,
    source_fd: int,
    opened: os.stat_result,
) -> None:
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    target_fd = os.open(
        publication.alias.name, flags, 0o600, dir_fd=publication.parent_fd
    )
    try:
        status = os.fstat(target_fd)
        publication.created = status.st_dev, status.st_ino
        _write_rust_alias_payload(source_fd, target_fd)
        os.fchmod(target_fd, opened.st_mode & 0o777)
        finished = os.fstat(target_fd)
        if (
            type(finished) is not os.stat_result
            or finished.st_size != opened.st_size
        ):
            _fail("imported Rust alias content length mismatch")
    finally:
        os.close(target_fd)


_RUST_ALIAS_SOURCE_CHANGED: Final = (
    "imported Rust native tool changed during alias creation"
)


def _copy_rust_alias(publication: _RustAliasPublication) -> None:
    source_fd = os.open(
        publication.native.name,
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0),
        dir_fd=publication.parent_fd,
    )
    try:
        opened = os.fstat(source_fd)
        if not _rust_regular_receipt_matches(opened, publication.expected):
            _fail(_RUST_ALIAS_SOURCE_CHANGED)
        _write_rust_alias_copy(publication, source_fd, opened)
        after_source = os.fstat(source_fd)
        if (
            type(after_source) is not os.stat_result
            or (after_source.st_dev, after_source.st_ino)
            != publication.expected
            or after_source.st_size != opened.st_size
        ):
            _fail(_RUST_ALIAS_SOURCE_CHANGED)
    finally:
        os.close(source_fd)


def _materialize_rust_alias(
    publication: _RustAliasPublication,
) -> os.stat_result:
    try:
        os.link(
            publication.native.name,
            publication.alias.name,
            src_dir_fd=publication.parent_fd,
            dst_dir_fd=publication.parent_fd,
            follow_symlinks=False,
        )
        source_status = _verify_import_source_unchanged(
            publication.native.name,
            publication.parent_fd,
            publication.native_status,
            hardlinked=True,
        )
    except FileExistsError as error:
        raise InitializationError(
            "imported Rust alias appeared during creation"
        ) from error
    except OSError:
        _copy_rust_alias(publication)
        source_status = publication.native_status
    if publication.created is None:
        linked = _rust_import_alias_status(
            publication.alias, publication.parent_fd
        )
        if not _rust_regular_receipt_matches(linked, publication.expected):
            _fail("imported Rust alias changed after hardlink creation")
        publication.created = linked.st_dev, linked.st_ino
    return source_status


def _verify_rust_alias_publication(
    publication: _RustAliasPublication,
    source_status: os.stat_result,
    pinned_digest: bytes,
) -> None:
    _require_local_state_parent_identity(
        publication.native.parent, publication.parent_fd
    )
    observed = _rust_import_alias_status(
        publication.alias, publication.parent_fd
    )
    current = _rust_import_alias_status(
        publication.native, publication.parent_fd
    )
    if not (
        _rust_regular_receipt_matches(observed, publication.created)
        and _rust_regular_receipt_matches(current, publication.expected)
    ):
        _fail("imported Rust alias changed during creation")
    source_status = _verify_import_source_unchanged(
        publication.native.name,
        publication.parent_fd,
        source_status,
        hardlinked=False,
    )
    if (
        _verified_import_file_digest(
            publication.native.name,
            source_status,
            source_fd=publication.parent_fd,
        )
        != pinned_digest
        or _verified_import_file_digest(
            publication.alias.name, observed, source_fd=publication.parent_fd
        )
        != pinned_digest
    ):
        _fail("imported Rust alias content changed during creation")


def _retire_failed_rust_alias(publication: _RustAliasPublication) -> None:
    if publication.complete or publication.created is None:
        return
    with suppress(OSError, ValueError, TypeError, RuntimeError):
        observed = _rust_import_alias_status(
            publication.alias, publication.parent_fd
        )
        if (observed.st_dev, observed.st_ino) == publication.created:
            os.unlink(publication.alias.name, dir_fd=publication.parent_fd)


def _create_rust_import_alias_at_parent(
    native: Path, alias: Path, parent_fd: int, *, native_status: os.stat_result
) -> None:
    """Create an alias inside the original physical imported bin directory.

    Raises:
        InitializationError: Physical alias creation fails.

    """
    _require_local_state_parent_identity(native.parent, parent_fd)
    publication = _RustAliasPublication(
        native=native,
        alias=alias,
        parent_fd=parent_fd,
        native_status=native_status,
        expected=(native_status.st_dev, native_status.st_ino),
    )
    try:
        pinned_digest = _verified_import_file_digest(
            native.name, native_status, source_fd=parent_fd
        )
        source_status = _materialize_rust_alias(publication)
        _verify_rust_alias_publication(
            publication, source_status, pinned_digest
        )
        publication.complete = True
    except InitializationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise InitializationError(
            "imported Rust alias creation failed"
        ) from error
    finally:
        _retire_failed_rust_alias(publication)


@dataclass(frozen=True, slots=True)
class _RustAliasPolicy:
    expected_bin_identity: tuple[int, int] | None = None
    require_absent: bool = False


_DEFAULT_RUST_ALIAS_POLICY: Final = _RustAliasPolicy()


def _ensure_rust_toolchain_aliases(
    toolchain_root: Path,
    tool_ids: tuple[str, ...],
    *,
    windows: bool,
    policy: _RustAliasPolicy = _DEFAULT_RUST_ALIAS_POLICY,
) -> tuple[Path, ...]:
    """Materialize neutral executable aliases for imported Rust tools.

    Returns:
        Alias paths inside the imported native toolchain `bin` directory.

    """
    _admit_rust_import_tool_ids(tool_ids)
    suffix = ".exe" if windows else ""
    parent = toolchain_root / "bin"
    expected = (
        policy.expected_bin_identity or _rust_adapter_parent_identity(parent)
        if _supports_pinned_local_state_directories()
        else None
    )
    parent_fd = (
        _open_local_state_parent(parent, expected_identity=expected)
        if expected is not None
        else None
    )
    try:
        return tuple(
            _ensure_rust_toolchain_alias(
                parent / f"{tool_id}{suffix}",
                parent / f"{tool_id}.bin",
                parent_fd,
                require_absent=policy.require_absent,
            )
            for tool_id in tool_ids
        )
    finally:
        if parent_fd is not None:
            _close_local_state_parent(parent_fd)


def _rust_native_alias_source(
    native: Path, parent_fd: int | None
) -> os.stat_result:
    _reject_authority_parent_redirects(native)
    if parent_fd is not None:
        _require_local_state_parent_identity(native.parent, parent_fd)
    try:
        native_status = _rust_import_alias_status(native, parent_fd)
    except FileNotFoundError:
        _fail(f"imported Rust tool is missing: {native}")
    if type(native_status) is not os.stat_result or not stat.S_ISREG(
        native_status.st_mode
    ):
        _fail(f"imported Rust tool must be physical: {native}")
    return native_status


def _publish_missing_rust_alias(
    native: Path,
    alias: Path,
    parent_fd: int | None,
    *,
    native_status: os.stat_result,
) -> None:
    if parent_fd is not None:
        _create_rust_import_alias_at_parent(
            native, alias, parent_fd, native_status=native_status
        )
    else:
        _ = _link_or_copy(str(native), str(alias))


def _ensure_rust_toolchain_alias(
    native: Path, alias: Path, parent_fd: int | None, *, require_absent: bool
) -> Path:
    native_status = _rust_native_alias_source(native, parent_fd)
    try:
        alias_status = _rust_import_alias_status(alias, parent_fd)
    except FileNotFoundError:
        _publish_missing_rust_alias(
            native, alias, parent_fd, native_status=native_status
        )
        alias_status = _rust_import_alias_status(alias, parent_fd)
    else:
        if require_absent:
            _fail(f"imported Rust alias already exists: {alias}")
    _require_rust_alias_leaf(alias, alias_status, parent_fd)
    return alias


def _require_rust_alias_leaf(
    alias: Path, alias_status: object, parent_fd: int | None
) -> None:
    if type(alias_status) is not os.stat_result or not stat.S_ISREG(
        alias_status.st_mode
    ):
        _fail(f"imported Rust alias must be physical: {alias}")
    if parent_fd is not None:
        _require_local_state_parent_identity(alias.parent, parent_fd)


def _pinned_rust_bin_identity(root_fd: int) -> tuple[int, int]:
    try:
        bin_status = os.stat("bin", dir_fd=root_fd, follow_symlinks=False)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = "imported Rust bin missing"
        raise InitializationError(detail) from error
    if type(bin_status) is not os.stat_result or not stat.S_ISDIR(
        bin_status.st_mode
    ):
        _fail("imported Rust bin must be a physical directory")
    return bin_status.st_dev, bin_status.st_ino


def _rust_tool_output_receipts(
    destination: Path,
    tool_ids: tuple[str, ...],
    aliases: tuple[Path, ...],
    *,
    windows: bool,
) -> tuple[tuple[Path, ImportToolReceipt], ...]:
    suffix = ".exe" if windows else ""
    native_tools = tuple(
        destination / "bin" / f"{tool_id}{suffix}" for tool_id in tool_ids
    )
    return tuple(
        (tool, _imported_tool_output_receipt(tool))
        for tool in (*native_tools, *aliases)
    )


def _import_posix_rust_toolchain(
    source: Path,
    destination: Path,
    *,
    tool_ids: tuple[str, ...],
    windows: bool,
) -> tuple[Path, ...]:
    root_fd = _create_posix_import_root(destination, "Rust")
    try:
        expected_root = _pinned_import_root_identity(root_fd)
        _copy_import_tree_at_parent(source, destination, root_fd)
        aliases = _ensure_rust_toolchain_aliases(
            destination,
            tool_ids,
            windows=windows,
            policy=_RustAliasPolicy(
                expected_bin_identity=_pinned_rust_bin_identity(root_fd),
                require_absent=True,
            ),
        )
        marker = destination / RUST_IMPORT_MARKER
        _write_import_completion_marker_at_parent(
            marker, "malbolge-rust-toolchain-import/v1\n", root_fd
        )
        marker_owner = _owned_import_file_identity(marker, root_fd)
        receipts = _rust_tool_output_receipts(
            destination, tool_ids, aliases, windows=windows
        )
    finally:
        _close_local_state_parent(root_fd)
    _require_import_root_after_close(destination, expected_root)
    _require_imported_tool_outputs_unchanged(
        receipts, marker, marker_owner, expected_root=expected_root
    )
    return aliases


def _import_portable_rust_toolchain(
    source: Path,
    destination: Path,
    *,
    tool_ids: tuple[str, ...],
    windows: bool,
) -> tuple[Path, ...]:
    _admit_import_destination(destination, "Rust")
    _ = shutil.copytree(
        source, destination, copy_function=_link_or_copy, symlinks=True
    )
    aliases = _ensure_rust_toolchain_aliases(
        destination,
        tool_ids,
        windows=windows,
        policy=_RustAliasPolicy(require_absent=True),
    )
    _write_import_completion_marker(
        destination / RUST_IMPORT_MARKER,
        "malbolge-rust-toolchain-import/v1\n",
    )
    return aliases


def import_rust_toolchain(
    source: Path,
    destination: Path,
    *,
    tool_ids: tuple[str, ...],
    windows: bool,
) -> tuple[Path, ...]:
    """Import one host Rust tree and add platform-neutral Jig aliases.

    Returns:
        Alias paths inside the imported native toolchain `bin` directory.

    """
    _admit_rust_import_tool_ids(tool_ids)
    importer = (
        _import_posix_rust_toolchain
        if _supports_pinned_local_state_directories()
        else _import_portable_rust_toolchain
    )
    aliases = importer(source, destination, tool_ids=tool_ids, windows=windows)
    if not rust_toolchain_import_complete(destination):
        _fail("Rust import marker changed after root close")
    return aliases


type RustToolchainResolver = Callable[[str], Path | None]
type RustupWhichRunner = Callable[[Path, str], str | None]
type RustupListRunner = Callable[[Path], tuple[str, ...]]


def _run_rustup_list(rustup: Path) -> tuple[str, ...]:
    output = _optional_host_command_output([str(rustup), "toolchain", "list"])
    if output is None:
        return ()
    return _parse_rustup_list(output)


_CARRIAGE_RETURN: Final = "\r"
_RUST_BIN_NAME: Final = "bin"


def _parse_rustup_list(output: str) -> tuple[str, ...]:
    normalized = output.replace("\r\n", "\n")
    if _CARRIAGE_RETURN in normalized:
        return ()
    lines = normalized.split("\n")
    if any(
        not line or not line.isprintable() or line != line.strip()
        for line in lines
    ):
        return ()
    return tuple(line.split(maxsplit=1)[0] for line in lines)


def rustup_channel_is_installed(
    channel: str,
    installed: tuple[str, ...],
) -> bool:
    """Match a pinned channel against installed host-qualified forms.

    Returns:
        True when the exact channel or one host-qualified form is installed.

    """
    if (
        type(channel) is not str
        or type(installed) is not tuple
        or not all(type(item) is str for item in installed)
    ):
        return False
    prefix = f"{channel}-"
    return any(item == channel or item.startswith(prefix) for item in installed)


def _run_rustup_which(rustup: Path, channel: str) -> str | None:
    return _optional_host_command_output([
        str(rustup),
        "which",
        "--toolchain",
        channel,
        "cargo",
    ])


def rustup_toolchain_root(
    rustup: Path,
    channel: str,
    *,
    runner: RustupWhichRunner = _run_rustup_which,
) -> Path | None:
    """Resolve one installed Rustup channel to its native toolchain root.

    Returns:
        Existing toolchain root containing Cargo, otherwise None.

    """
    try:
        raw = runner(rustup, channel)
    except OSError, ValueError, TypeError, RuntimeError:
        return None
    if type(raw) is not str or not raw or not raw.isprintable():
        return None
    return _rustup_root_from_cargo(Path(raw))


def _rustup_root_from_cargo(cargo: Path) -> Path | None:
    if (
        not cargo.is_absolute()
        or cargo.parent.name != _RUST_BIN_NAME
        or cargo.name not in {"cargo", "cargo.exe"}
    ):
        return None
    try:
        _reject_authority_parent_redirects(cargo)
        regular_file = cargo.is_file()
        physical = cargo.lstat()
    except InitializationError, OSError, ValueError, TypeError, RuntimeError:
        return None
    admitted = type(regular_file) is bool and regular_file
    physical_file = (
        (type(physical) is os.stat_result and stat.S_ISREG(physical.st_mode))
        if admitted
        else False
    )
    return cargo.parent.parent if physical_file else None


def rustup_toolchain_resolver(
    rustup: Path,
    *,
    list_runner: RustupListRunner = _run_rustup_list,
    which_runner: RustupWhichRunner = _run_rustup_which,
) -> RustToolchainResolver:
    """Build a resolver that never queries an uninstalled Rustup channel.

    Returns:
        Stable resolver over one local installed-toolchain snapshot.

    """
    try:
        installed = list_runner(rustup)
    except OSError, ValueError, TypeError, RuntimeError:
        installed = ()

    def resolve(channel: str) -> Path | None:
        if not rustup_channel_is_installed(channel, installed):
            return None
        return rustup_toolchain_root(
            rustup,
            channel,
            runner=which_runner,
        )

    return resolve


def rustup_executable(
    platform_id: str,
    *,
    home: Path | None = None,
    search_path: bool = True,
) -> Path | None:
    """Locate Rustup without requiring Cargo home on ambient PATH.

    Returns:
        Explicit Rustup path when installed, otherwise None.

    """
    windows = _platform_family(platform_id, WINDOWS_SYSTEM)
    executable = "rustup.exe" if windows else "rustup"
    cargo_home = (
        (home or Path.home()).absolute() / ".cargo" / "bin" / executable
    )
    try:
        present = cargo_home.is_file()
    except OSError, ValueError, TypeError, RuntimeError:
        present = False
    if type(present) is bool and present:
        return cargo_home
    if search_path:
        return _optional_host_executable(executable)
    return None


def _rust_channel(root: Path) -> str:
    toolchain_path = root / ".jig/version/rust-toolchain.toml"
    document = _toml_document(toolchain_path, "Rust toolchain manifest")
    toolchain = _mapping(document.get("toolchain"), "rust-toolchain.toolchain")
    return _path_segment(
        _required_string(toolchain, "channel", "rust-toolchain.toolchain"),
        "rust-toolchain.toolchain.channel",
    )


def _rust_lints_channel(root: Path) -> str:
    """Return the stable Rust channel reserved for lint validation.

    Returns:
        The admitted stable lint toolchain channel token.

    """
    path = root / ".jig/settings/versions.toml"
    document = _toml_document(path, "version authority")
    authority = _mapping(
        document.get("authority"),
        "version authority.authority",
    )
    lints = _mapping(
        authority.get("rustc-lints"),
        "version authority.authority.rustc-lints",
    )
    label = "version authority.authority.rustc-lints"
    _ = _path_segment(
        _required_string(lints, "current", label),
        f"{label}.current",
    )
    return _path_segment(
        _required_string(lints, "stable", label),
        f"{label}.stable",
    )


def _requested_rust_toolchains(
    root: Path,
) -> list[tuple[str, tuple[str, ...]]]:
    stable_channel = _rust_channel(root)
    lints_channel = _rust_lints_channel(root)
    requests: list[tuple[str, tuple[str, ...]]] = [
        (stable_channel, ("cargo", "rustc")),
    ]
    if lints_channel not in {stable_channel, RUST_NIGHTLY_CHANNEL}:
        requests.append((lints_channel, ("cargo",)))
    nightly_tools = ("cargo-clippy", "cargo-fmt")
    if lints_channel == RUST_NIGHTLY_CHANNEL:
        nightly_tools = ("cargo", *nightly_tools)
    requests.append((RUST_NIGHTLY_CHANNEL, nightly_tools))
    return requests


def import_installed_rust_toolchains(
    root: Path,
    platform_id: str,
    *,
    resolver: RustToolchainResolver,
) -> tuple[Path, ...]:
    """Import pinned product, lint-validation, and nightly Rust trees.

    Returns:
        Completed repository-local toolchain roots in stable order.

    """
    windows = _platform_family(platform_id, WINDOWS_SYSTEM)
    requests = _requested_rust_toolchains(root)
    imported: list[Path] = []
    for channel, tool_ids in requests:
        destination = root / ".dependencies" / "rust" / channel
        if rust_toolchain_import_complete(destination):
            _ = _ensure_rust_toolchain_aliases(
                destination,
                tool_ids,
                windows=windows,
            )
            imported.append(destination)
            continue
        if destination.exists():
            _fail(f"incomplete Rust import already exists: {destination}")
        source = resolver(channel)
        if source is None:
            continue
        _ = import_rust_toolchain(
            source,
            destination,
            tool_ids=tool_ids,
            windows=windows,
        )
        imported.append(destination)
    return tuple(imported)


def import_host_rust_toolchains(
    root: Path,
    platform_id: str,
) -> tuple[Path, ...]:
    """Import pinned product, lint, and nightly Rustup channels locally.

    Returns:
        Completed repository-local imports, or empty when Rustup is absent.

    """
    rustup = rustup_executable(platform_id)
    if rustup is None:
        return ()
    imported = import_installed_rust_toolchains(
        root,
        platform_id,
        resolver=rustup_toolchain_resolver(rustup),
    )
    _ = write_rust_linker_adapters(imported, platform_id)
    return imported


def _imported_cargo(root: Path, channel: str) -> Path:
    return root / ".dependencies" / "rust" / channel / "bin" / "cargo.bin"


def _imported_binary_alias_ready(alias: Path, *, windows: bool) -> bool:
    """Require a physical and, on POSIX, executable Git/Rust alias.

    Returns:
        False for missing, linked, nonregular, or nonexecutable paths.

    """
    try:
        _reject_authority_parent_redirects(alias)
        physical = alias.lstat()
        return _imported_alias_permissions_ready(
            alias, physical, windows=windows
        )
    except InitializationError, OSError, ValueError, TypeError, RuntimeError:
        return False


def _imported_alias_permissions_ready(
    alias: Path, physical: object, *, windows: bool
) -> bool:
    if type(physical) is not os.stat_result or not stat.S_ISREG(
        physical.st_mode
    ):
        return False
    if windows:
        return True
    return _physical_alias_executable(alias, physical)


def _physical_alias_executable(alias: Path, physical: os.stat_result) -> bool:
    if not physical.st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH):
        return False
    executable = os.access(alias, os.X_OK)
    return type(executable) is bool and executable


def _canonical_linux_linker_script(content: bytes) -> bool:
    """Require the exact safe shell spelling generated for one absolute linker.

    Returns:
        Whether the script has the exact shell-quoted absolute linker token.

    """
    prefix = b"#!/bin/sh\nexec "
    suffix = b' "$@"\n'
    if (
        not content.startswith(prefix)
        or not content.endswith(suffix)
        or content.count(b"\n") != RUST_LINUX_ADAPTER_LINE_COUNT
    ):
        return False
    try:
        word = content[len(prefix) : -len(suffix)].decode("ascii")
        tokens = shlex.split(word, posix=True)
    except UnicodeDecodeError, ValueError:
        return False
    return (
        len(tokens) == 1
        and Path(tokens[0]).is_absolute()
        and shlex.quote(tokens[0]) == word
    )


def _linux_adapter_script_ready(linker: Path) -> bool:
    """Validate one stable, physical and executable Linux linker shim.

    Returns:
        Whether the saved script has the generated direct-exec structure.

    """
    try:
        receipt = _linux_adapter_script_receipt(linker)
    except InitializationError, OSError, ValueError, TypeError, RuntimeError:
        return False
    if receipt is None:
        return False
    content, current, executable = receipt
    return (
        _canonical_linux_linker_script(content)
        and bool(current.st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH))
        and type(executable) is bool
        and executable
    )


def _linux_adapter_script_receipt(
    linker: Path,
) -> tuple[bytes, os.stat_result, object] | None:
    physical = linker.lstat()
    if (
        type(physical) is not os.stat_result
        or not stat.S_ISREG(physical.st_mode)
        or physical.st_nlink != 1
    ):
        return None
    identity = _authority_identity(physical)
    content = _read_authority_bytes(linker)
    current = linker.lstat()
    if (
        type(current) is not os.stat_result
        or current.st_nlink != 1
        or _authority_identity(current) != identity
    ):
        return None
    return content, current, os.access(linker, os.X_OK)


def _rust_validation_adapter_ready(
    toolchain_root: Path,
    platform_id: str,
) -> bool:
    if not _platform_family(platform_id, LINUX_SYSTEM):
        return True
    linker_environment = _rust_linux_linker_environment(platform_id)
    if linker_environment is None:
        return False
    return _linux_rust_validation_adapter_ready(
        toolchain_root, linker_environment
    )


def _linux_rust_validation_adapter_ready(
    toolchain_root: Path, linker_environment: str
) -> bool:
    linker = toolchain_root / "bin" / "cc"
    marker = toolchain_root / RUST_LINUX_ADAPTER_MARKER
    if not (
        _import_completion_marker_matches(marker, RUST_LINUX_ADAPTER_CONTENT)
        and _linux_adapter_script_ready(linker)
    ):
        return False
    return all(
        _rust_validation_alias_ready(
            toolchain_root, tool_id, linker_environment
        )
        for tool_id in _rust_validation_tool_ids(toolchain_root)
    )


def _rust_validation_alias_ready(
    toolchain_root: Path, tool_id: str, linker_environment: str
) -> bool:
    alias = toolchain_root / "bin" / f"{tool_id}.bin"
    expected = _rust_validation_alias_script(tool_id, linker_environment)
    return _import_completion_marker_matches(
        alias, expected.encode("ascii")
    ) and _imported_binary_alias_ready(alias, windows=False)


def inspect_rust(root: Path, platform_id: str) -> ComponentStatus:
    """Inspect the pinned Rust channel and imported neutral Cargo alias.

    Returns:
        Ready only for a completed repository-local imported toolchain.

    """
    toolchain_path = root / ".jig/version/rust-toolchain.toml"
    channel = _rust_channel(root)
    cargo = _imported_cargo(root, channel)
    imported_root = cargo.parent.parent
    imported = _imported_binary_alias_ready(
        cargo, windows=_platform_family(platform_id, WINDOWS_SYSTEM)
    ) and rust_toolchain_import_complete(imported_root)
    linker_ready = _rust_validation_adapter_ready(
        imported_root,
        platform_id,
    )
    if imported and linker_ready:
        path: Path | None = cargo
        detail = f"pinned Cargo for {channel} is present"
        state = ComponentState.READY
    else:
        path = toolchain_path
        detail = f"Cargo/linker for pinned channel {channel} is absent"
        state = ComponentState.MISSING
    return ComponentStatus(
        detail=detail,
        name="rust",
        path=path,
        state=state,
    )


def inspect_jig(root: Path, platform_id: str) -> ComponentStatus:
    """Inspect the standalone Jig launcher resolved from PATH.

    Returns:
        Ready or missing repository governance tool status.

    """
    del root
    executable = (
        "jig.cmd" if _platform_family(platform_id, WINDOWS_SYSTEM) else "jig"
    )
    try:
        resolved = which(executable)
    except OSError, ValueError, TypeError, RuntimeError:
        resolved = None
    if type(resolved) is str and resolved.isprintable():
        path = Path(resolved)
        if path.is_absolute():
            return ComponentStatus(
                detail="standalone Jig launcher is present on PATH",
                name="jig",
                path=path,
                state=ComponentState.READY,
            )
    return ComponentStatus(
        detail="standalone Jig launcher is unavailable on PATH",
        name="jig",
        path=None,
        state=ComponentState.MISSING,
    )


def _llvm_status(root: Path, platform_id: str) -> ComponentStatus:
    observed = llvm_validation.inspect_llvm(root, platform_id)
    return ComponentStatus(
        detail=observed.detail,
        name="llvm",
        path=observed.path,
        state=(
            ComponentState.READY if observed.ready else ComponentState.MISSING
        ),
    )


def _prepare_linux_llvm(
    root: Path,
    linux_observer: (
        Callable[[], llvm_validation.LlvmHostObservation | None] | None
    ),
) -> None:
    observe = linux_observer or llvm_validation.observe_linux_llvm_host
    observation = observe()
    if observation is not None:
        _ = llvm_validation.import_linux_llvm(root, observation)


def _prepare_windows_llvm(root: Path) -> None:
    llvm_root = root / llvm_validation.LLVM_ROOT
    if (llvm_root / "bin/clang.exe").is_file():
        _ = llvm_validation.write_windows_llvm_aliases(llvm_root)


def _prepare_llvm_platform(
    root: Path,
    platform_id: str,
    linux_observer: (
        Callable[[], llvm_validation.LlvmHostObservation | None] | None
    ),
) -> None:
    if platform_id == llvm_validation.LINUX_PLATFORM:
        _prepare_linux_llvm(root, linux_observer)
    elif platform_id == llvm_validation.WINDOWS_PLATFORM:
        _prepare_windows_llvm(root)


def prepare_llvm(
    root: Path,
    platform_id: str,
    *,
    linux_observer: (
        Callable[[], llvm_validation.LlvmHostObservation | None] | None
    ) = None,
) -> ComponentStatus:
    """Prepare exact neutral LLVM aliases when an admitted host is available.

    Returns:
        Repository-local LLVM readiness after optional exact host import.

    """
    try:
        _prepare_llvm_platform(root, platform_id, linux_observer)
    except llvm_validation.LlvmImportError as error:
        return ComponentStatus(
            detail="exact LLVM import failed: "
            + _native_exception_detail(error),
            name="llvm",
            path=root / llvm_validation.LLVM_ROOT,
            state=ComponentState.MISSING,
        )
    return _llvm_status(root, platform_id)


def inspect_llvm_development(
    root: Path,
    platform_id: str,
) -> ComponentStatus:
    """Inspect exact Linux native-analysis development package readiness.

    Returns:
        Ready, missing, or unsupported development-kit status.

    """
    if platform_id != llvm_validation.LINUX_PLATFORM:
        return ComponentStatus(
            detail="exact LLVM development provisioning is Linux x86-64 only",
            name="llvm-development",
            path=None,
            state=ComponentState.UNSUPPORTED,
        )
    path = llvm_development_validation.linux_development_root(root)
    ready = llvm_development_validation.linux_development_ready(root)
    return ComponentStatus(
        detail=(
            "exact LLVM development kit is present"
            if ready
            else "exact LLVM development kit is absent"
        ),
        name="llvm-development",
        path=path,
        state=ComponentState.READY if ready else ComponentState.MISSING,
    )


def provision_llvm_development_if_requested(
    root: Path,
    platform_id: str,
    *,
    requested: bool,
    provisioner: Callable[[Path], Path] | None = None,
) -> Path | None:
    """Provision exact Linux LLVM development packages only after opt-in.

    Returns:
        Exact development root, or ``None`` when provisioning was not asked.

    Raises:
        InitializationError: Requested LLVM provisioning fails.

    """
    if not requested:
        return None
    if platform_id != llvm_validation.LINUX_PLATFORM:
        _fail("LLVM development provisioning supports only linux-x86_64")
    selected = (
        provisioner or llvm_development_validation.provision_linux_development
    )
    try:
        return selected(root)
    except llvm_development_validation.LlvmDevelopmentProvisionError as error:
        message = "cannot provision LLVM development kit: "
        raise InitializationError(
            message + _native_exception_detail(error)
        ) from error


def provision_cuda_if_requested(
    root: Path,
    platform_id: str,
    *,
    requested: bool,
    provisioner: Callable[[Path, Path, str], Path] | None = None,
) -> Path | None:
    """Provision the selected CUDA manifest only after explicit opt-in.

    Returns:
        Provisioned toolkit root, or ``None`` when provisioning was not asked.

    Raises:
        InitializationError: Requested CUDA provisioning fails.

    """
    if not requested:
        return None
    manifest_path = cuda_toolchain_manifest_path(root, platform_id)
    if manifest_path is None:
        _fail(f"no tracked CUDA toolchain manifest for {platform_id}")
    selected = provisioner or cuda_validation.provision_cuda_manifest
    try:
        return selected(root, manifest_path, platform_id)
    except cuda_validation.CudaProvisionError as error:
        raise InitializationError(
            f"cannot provision CUDA: {_native_exception_detail(error)}"
        ) from error


@dataclass(frozen=True, slots=True)
class _ProjectComponents:
    rust: ComponentStatus
    jig: ComponentStatus
    llvm: ComponentStatus
    llvm_development: ComponentStatus


def _inspect_project_components(
    root: Path, platform_id: str
) -> _ProjectComponents:
    return _ProjectComponents(
        rust=inspect_rust(root, platform_id),
        jig=inspect_jig(root, platform_id),
        llvm=prepare_llvm(root, platform_id),
        llvm_development=inspect_llvm_development(root, platform_id),
    )


def initialize_project(
    root: Path = ROOT,
    *,
    provision_python: bool = True,
    require_cuda: bool = False,
    provisions: ProvisionRequests = NO_PROVISION_REQUESTS,
) -> ProjectInitializationReport:
    """Initialize local state and report optional toolchain readiness.

    Returns:
        Complete checkout initialization report.

    """
    # Pin the selected checkout before any provisioner can change process cwd.
    root = root.absolute()
    validate_repository(root)
    directories = initialize_local_directories(root)
    layout = (
        python_validation.initialize(root)
        if provision_python
        else python_validation.validation_layout(root)
    )
    platform_id = host_platform_id()
    _ = provision_llvm_development_if_requested(
        root,
        platform_id,
        requested=provisions.llvm_development,
    )
    _ = provision_cuda_if_requested(
        root,
        platform_id,
        requested=provisions.cuda,
    )
    observation = observe_host_git(platform_id)
    if observation is not None:
        _ = import_host_git(root, platform_id, observation)
    _ = import_host_rust_toolchains(root, platform_id)
    cuda = inspect_cuda(root, platform_id)
    components = _inspect_project_components(root, platform_id)
    if require_cuda and cuda.state is not ComponentState.READY:
        _fail(f"CUDA is required but {cuda.state}: {cuda.detail}")
    return ProjectInitializationReport(
        cuda=cuda,
        directories=directories,
        jig=components.jig,
        llvm=components.llvm,
        llvm_development=components.llvm_development,
        platform_id=platform_id,
        python_environment=layout.environment,
        python_provisioned=provision_python,
        rust=components.rust,
    )


def render_report(report: ProjectInitializationReport) -> str:
    """Render a stable human-readable initialization report.

    Returns:
        Newline-terminated report text.

    """
    python_state = (
        "ready"
        if report.python_provisioned
        else "skipped (--skip-python; not verified)"
    )
    lines = [
        f"project initialized for {report.platform_id}",
        f"python: {python_state} ({report.python_environment})",
    ]
    for component in (
        report.rust,
        report.jig,
        report.llvm,
        report.llvm_development,
        report.cuda,
    ):
        location = "" if component.path is None else f" ({component.path})"
        line = f"{component.name}: {component.state} - "
        line += f"{component.detail}{location}"
        lines.append(line)
    return "\n".join((*lines, ""))


def _boolean_argument(values: dict[str, object], key: str) -> bool:
    value = values.get(key)
    if type(value) is not bool:
        _fail("bootstrap arguments did not resolve to booleans")
    return value


def _arguments(argv: list[str] | None) -> tuple[bool, bool, bool, bool]:
    parser = argparse.ArgumentParser(
        description="Initialize repository-local Malbolge development state.",
    )
    _ = parser.add_argument(
        "--skip-python",
        action="store_true",
        help=(
            "report paths without installing the pinned Python validation tools"
        ),
    )
    _ = parser.add_argument(
        "--require-cuda",
        action="store_true",
        help="fail unless a matching hermetic CUDA bundle is present",
    )
    _ = parser.add_argument(
        "--provision-cuda",
        action="store_true",
        help="download and provision exact tracked CUDA packages for this host",
    )
    _ = parser.add_argument(
        "--provision-llvm-development",
        action="store_true",
        help="download exact tracked Linux LLVM development packages",
    )
    namespace = parser.parse_args(argv)
    values = cast("dict[str, object]", vars(namespace))
    return (
        _boolean_argument(values, "skip_python"),
        _boolean_argument(values, "require_cuda"),
        _boolean_argument(values, "provision_cuda"),
        _boolean_argument(values, "provision_llvm_development"),
    )


def main(argv: list[str] | None = None) -> int:
    """Initialize the current checkout and print component readiness.

    Returns:
        Zero after successful initialization, otherwise one.

    """
    (
        skip_python,
        require_cuda,
        provision_cuda,
        provision_llvm_development,
    ) = _arguments(argv)
    try:
        report = initialize_project(
            provision_python=not skip_python,
            require_cuda=require_cuda,
            provisions=ProvisionRequests(
                cuda=provision_cuda,
                llvm_development=provision_llvm_development,
            ),
        )
    except (
        InitializationError,
        OSError,
        python_validation.ProvisionError,
    ) as error:
        _ = sys.stderr.write(f"error: {_native_exception_detail(error)}\n")
        return 1
    report_text = render_report(report)
    error_text = _write_bootstrap_report(report_text)
    if error_text is not None:
        _ = sys.stderr.write(error_text)
        return 1
    return 0


def _write_bootstrap_report(report_text: str) -> str | None:
    try:
        written = sys.stdout.write(report_text)
        if type(written) is not int or written != len(report_text):
            return "error: incomplete bootstrap report output\n"
        _ = sys.stdout.flush()
    except OSError, ValueError, TypeError, RuntimeError:
        return "error: cannot write bootstrap report\n"
    return None


if __name__ == "__main__":
    raise SystemExit(main())
