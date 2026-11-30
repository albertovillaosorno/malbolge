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
#   - Exact repository-local CUDA redistributable provisioning.
# - Must-Not:
#   - Use ambient CUDA toolkits, install host drivers, or weaken package
#     identity.
# - Allows:
#   - Inputs: tracked CUDA manifest, explicit platform, official package bytes.
#   - Outputs: verified repository-local toolkit files and exact completion
#     marker.
#   - Side effects: explicit NVIDIA HTTPS reads and repository-local
#     staging/publication only.
# - Split-When:
#   - Driver installation or another package source needs independent policy.
# - Merge-When:
#   - Another bootstrap module owns this exact CUDA redistributable lifecycle.
# - Summary:
#   - Provision exact CUDA packages from tracked NVIDIA package identity.
# - Description:
#   - Verify size/SHA, extract safely, and publish toolkit state atomically.
# - Usage:
#   - Called only by explicit project bootstrap CUDA provisioning.
# - Defaults:
#   - No implicit download; malformed, mismatched, or partial state fails
#     closed.
#

"""Provision exact repository-local CUDA redistributable packages."""

from __future__ import annotations

from compression import zstd
from contextlib import suppress
import ctypes
from dataclasses import dataclass
import errno
import hashlib
import http.client
import io
import json
import lzma
import ntpath
import os
from pathlib import Path
from pathlib import PurePosixPath
from pathlib import PureWindowsPath
import shutil
from stat import S_IFDIR
from stat import S_IFMT
from stat import S_IFREG
from stat import S_ISDIR
from stat import S_ISLNK
from stat import S_ISREG
import string
import sys
import tarfile
from typing import Final
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
import unicodedata
import urllib.request
import zipfile
import zlib

if TYPE_CHECKING:
    from collections.abc import Callable
    from typing import BinaryIO
    from typing import IO

NVIDIA_CUDA_REDIST_BASE: Final = (
    "https://developer.download.nvidia.com/compute/cuda/redist/"
)
CUDA_PROVISION_MARKER: Final = ".malbolge-cuda-toolkit-provision-v1.json"
CUDA_PROVISION_SCHEMA_VERSION: Final = 1
CUDA_TOOLCHAIN_SCHEMA_VERSION: Final = 1
_MAX_MANIFEST_BYTES: Final = 1024 * 1024
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
_NATIVE_JSON_ENCODER: Final = json.JSONEncoder
_MAX_MARKER_BYTES: Final = 16 * 1024
_INODE_IDENTITY_LENGTH: Final = 2
_MAX_CUDA_DOWNLOAD_BYTES: Final = 512 * 1024 * 1024
_MAX_CUDA_ARCHIVE_MEMBER_BYTES: Final = 512 * 1024 * 1024
_MAX_CUDA_EXTRACTED_BYTES: Final = 1024 * 1024 * 1024
_MAX_CUDA_ARCHIVE_MEMBERS: Final = 100_000
SHA256_HEX_LENGTH: Final = 64
LOWER_HEX_DIGITS: Final = frozenset("0123456789abcdef")
PARENT_SEGMENT: Final = ".."
BACKSLASH: Final = "\\"
POSIX_OS_NAME: Final = "posix"
LINUX_PLATFORM: Final = "linux"
DARWIN_PLATFORM: Final = "darwin"
_LINUX_RENAME_SYMBOL: Final = "renameat2"
ZIP_UNIX_SYSTEM: Final = 3
URL_SUFFIX_MARKERS: Final = frozenset(("?", "#"))
URL_UNRESERVED_CHARACTERS: Final = frozenset(
    string.ascii_letters + string.digits + "-._~"
)
MIN_PACKAGE_PATH_PARTS: Final = 3
_ALLOWED_ARCHIVE_SUFFIXES: Final = (".tar.xz", ".zip")


class CudaProvisionError(RuntimeError):
    """Pinned CUDA package identity or local publication is invalid."""


@dataclass(frozen=True, slots=True)
class CudaPackageArtifact:
    """One exact NVIDIA CUDA redistributable archive identity."""

    name: str
    version: str
    relative_path: str
    sha256: str
    size: int


@dataclass(frozen=True, slots=True)
class CudaProvisionManifest:
    """Exact selected CUDA platform package and destination identity."""

    manifest_path: Path
    manifest_sha256: str
    platform_id: str
    toolkit_root: Path
    packages: tuple[CudaPackageArtifact, ...]
    base_url: str


def _fail(message: str) -> Never:
    raise CudaProvisionError(message)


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


def _reject_duplicate_pairs(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    document: dict[str, object] = {}
    for key, value in pairs:
        if key in document:
            _fail(f"duplicate CUDA provision JSON key: {key}")
        document[key] = value
    return document


def _mapping(value: object, label: str) -> dict[str, object]:
    if not isinstance(value, dict):
        _fail(f"{label} must be an object")
    return cast("dict[str, object]", value)


def _required_string(
    document: dict[str, object],
    key: str,
    label: str,
) -> str:
    value = document.get(key)
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be a nonempty string")
    return value


def _manifest_identity(status: object, label: str) -> tuple[int, ...]:
    """Admit a physical regular file with a stable identity.

    Returns:
        The device, inode, size, and mutation-sensitive timestamps.

    """
    if type(status) is not os.stat_result:
        _fail(f"{label} must provide native file status")
    if not S_ISREG(status.st_mode):
        _fail(f"{label} must be a regular file")
    if status.st_nlink != 1:
        _fail(f"{label} must remain singly linked")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _check_manifest_parents(path: Path, label: str) -> None:
    """Admit only physically verified authority-file ancestry."""
    _require_physical_directories(path.parent, label.removeprefix("CUDA "))


def _discard_foreign_manifest_stream(stream: BinaryIO, descriptor: int) -> None:
    with (
        suppress(OSError, ValueError, TypeError, RuntimeError, AttributeError),
        stream,
    ):
        pass
    with suppress(OSError):
        os.close(descriptor)


def _close_manifest_stream(stream: BinaryIO, descriptor: int) -> None:
    with suppress(OSError):
        stream.close()
    with suppress(OSError):
        os.close(descriptor)


def _native_matching_descriptor(value: object, descriptor: int) -> bool:
    return type(value) is int and value == descriptor


def _require_manifest_stream_descriptor(
    stream: io.BufferedReader, descriptor: int, label: str
) -> None:
    try:
        stream_fd = stream.fileno()
        raw = stream.raw
        raw_fd = raw.fileno() if type(raw) is io.FileIO else None
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        _close_manifest_stream(stream, descriptor)
        raise CudaProvisionError(
            f"{label} requires native stream descriptor"
        ) from error
    stream_matches = _native_matching_descriptor(stream_fd, descriptor)
    raw_matches = _native_matching_descriptor(raw_fd, descriptor)
    if not (stream_matches and raw_matches):
        _close_manifest_stream(stream, descriptor)
        _fail(f"{label} requires matching native stream descriptor")


def _open_owned_manifest_stream(descriptor: int, label: str) -> BinaryIO:
    """Admit only the native binary stream owning the opened file descriptor.

    Returns:
        An authenticated buffered reader over the original descriptor.

    Raises:
        CudaProvisionError: The host cannot wrap the source descriptor.

    """
    try:
        stream = os.fdopen(descriptor, "rb")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        with suppress(OSError):
            os.close(descriptor)
        raise CudaProvisionError(
            f"cannot read {label}: host stream wrapper failed"
        ) from error
    if type(stream) is not io.BufferedReader:
        _discard_foreign_manifest_stream(stream, descriptor)
        _fail(f"{label} requires native buffered stream")
    _require_manifest_stream_descriptor(stream, descriptor, label)
    return cast("BinaryIO", stream)


def _read_source_bytes(stream: BinaryIO, limit: int) -> bytes:
    """Read one bounded descriptor-backed CUDA authority snapshot.

    Returns:
        The bytes read from the admitted native stream.

    """
    return stream.read(limit + 1)


def _source_path_status(path: Path, label: str) -> os.stat_result:
    """Return native source-path metadata or a typed host-status failure.

    Returns:
        The native metadata for the named source path.

    Raises:
        CudaProvisionError: Native source-path inspection fails.

    """
    try:
        return path.lstat()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = _native_error_name(error)
        raise CudaProvisionError(
            f"cannot read {label}: host status failed ({detail})"
        ) from error


def _source_descriptor_status(stream: BinaryIO, label: str) -> os.stat_result:
    """Return descriptor metadata without exposing raw host adapter faults.

    Returns:
        The native metadata for the open source descriptor.

    Raises:
        CudaProvisionError: Native descriptor inspection fails.

    """
    try:
        return os.fstat(stream.fileno())
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = _native_error_name(error)
        raise CudaProvisionError(
            f"cannot read {label}: host status failed ({detail})"
        ) from error


@dataclass(frozen=True, slots=True)
class _ManifestSourceReceipt:
    path: Path
    label: str
    identity: tuple[int, ...]
    size: int
    limit: int


def _admit_manifest_source(
    path: Path, label: str, max_bytes: int
) -> _ManifestSourceReceipt:
    _check_manifest_parents(path, label)
    admitted = _source_path_status(path, label)
    expected = _manifest_identity(admitted, label)
    if admitted.st_size > max_bytes:
        _fail(f"{label} exceeds byte limit")
    return _ManifestSourceReceipt(
        path, label, expected, admitted.st_size, max_bytes
    )


def _open_manifest_descriptor(path: Path, label: str) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        descriptor = os.open(path, flags)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = _native_error_name(error)
        raise CudaProvisionError(
            f"cannot read {label}: host open failed ({detail})"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail(f"{label} must open a native descriptor")
    return descriptor


def _read_manifest_payload(
    stream: BinaryIO, receipt: _ManifestSourceReceipt
) -> bytes:
    label = receipt.label
    try:
        payload = _read_source_bytes(stream, receipt.limit)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = _native_error_name(error)
        raise CudaProvisionError(
            f"cannot read {label}: host read failed ({detail})"
        ) from error
    if type(payload) is not bytes:
        _fail(f"{label} must return native bytes")
    if len(payload) != receipt.size:
        _fail(f"{label} changed during read or exceeds byte limit")
    return payload


def _manifest_path_matches(receipt: _ManifestSourceReceipt) -> bool:
    return (
        _manifest_identity(
            _source_path_status(receipt.path, receipt.label), receipt.label
        )
        == receipt.identity
    )


def _manifest_descriptor_matches(
    stream: BinaryIO, receipt: _ManifestSourceReceipt
) -> bool:
    return (
        _manifest_identity(
            _source_descriptor_status(stream, receipt.label), receipt.label
        )
        == receipt.identity
    )


def _read_owned_manifest_payload(
    stream: BinaryIO, receipt: _ManifestSourceReceipt
) -> bytes:
    label = receipt.label
    if not _manifest_descriptor_matches(stream, receipt):
        _fail(f"{label} changed before read")
    payload = _read_manifest_payload(stream, receipt)
    if not _manifest_descriptor_matches(
        stream, receipt
    ) or not _manifest_path_matches(receipt):
        _fail(f"{label} changed during read")
    _check_manifest_parents(receipt.path, label)
    return payload


def _read_manifest_source(
    path: Path,
    label: str,
    *,
    max_bytes: int = _MAX_MANIFEST_BYTES,
) -> bytes:
    """Read exact bounded bytes from one stable physical authority file.

    Returns:
        Bytes whose named inode and timestamps are unchanged after read.

    Raises:
        CudaProvisionError: Source acquisition, read, or close fails.

    """
    receipt = _admit_manifest_source(path, label, max_bytes)
    descriptor = _open_manifest_descriptor(path, label)
    try:
        with _open_owned_manifest_stream(descriptor, label) as stream:
            payload = _read_owned_manifest_payload(stream, receipt)
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            f"cannot read {label}: source stream close failed"
        ) from error
    # Context-manager exit closes the native stream and can invoke host
    # callbacks after the final descriptor/path receipt above. A late source
    # rewrite or same-byte inode replacement cannot certify stale bytes.
    if not _manifest_path_matches(receipt):
        _fail(f"{label} changed after source stream close")
    _check_manifest_parents(path, label)
    return payload


def _cuda_same_native_mapping(actual: object, expected: object) -> bool:
    observed = cast("dict[object, object]", actual)
    source = cast("dict[object, object]", expected)
    # Native keys must be admitted before a colliding lookup.
    if any(type(key) is not str for key in observed):
        return False
    return len(observed) == len(source) and all(
        key in observed and _cuda_same_native_json(observed[key], value)
        for key, value in source.items()
    )


def _cuda_same_native_array(actual: object, expected: object) -> bool:
    observed = cast("list[object]", actual)
    source = cast("list[object]", expected)
    return len(observed) == len(source) and all(
        map(_cuda_same_native_json, observed, source, strict=True)
    )


def _cuda_same_native_json(actual: object, expected: object) -> bool:
    """Corroborate complete manifest JSON without foreign key equality hooks.

    Returns:
        Whether the values have matching native JSON types, structure, and
        content.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    if kind is dict:
        result = _cuda_same_native_mapping(actual, expected)
    elif kind is list:
        result = _cuda_same_native_array(actual, expected)
    else:
        result = (
            any(
                kind is native for native in (bool, int, float, str, type(None))
            )
            and actual == expected
        )
    return result


def _decode_manifest_document(source_text: str) -> object:
    # Capture the provider before call: an injected decoder can restore
    # json.loads while returning an unrelated native-looking package tree.
    decoder = json.loads
    parsed = cast(
        "object",
        decoder(source_text, object_pairs_hook=_reject_duplicate_pairs),
    )
    # json.loads still resolves the public JSONDecoder attribute at call
    # time. Independently decode the exact source with the import-bound
    # class to detect joint substitutions and mid-call restoration.
    original = cast(
        "object",
        _NATIVE_JSON_DECODER(object_pairs_hook=_reject_duplicate_pairs).decode(
            source_text
        ),
    )
    if not _cuda_same_native_json(parsed, original):
        _fail("CUDA JSON decoder provider differs from source")
    # Retain source-owned data, never a public decoder's mutable alias.
    return original


def _read_document(path: Path, label: str) -> tuple[dict[str, object], bytes]:
    payload = _read_manifest_source(path, label)
    try:
        parsed = _decode_manifest_document(payload.decode("utf-8"))
    except CudaProvisionError:
        raise
    except (
        UnicodeDecodeError,
        json.JSONDecodeError,
        OSError,
        TypeError,
        ValueError,
        RuntimeError,
    ) as error:
        raise CudaProvisionError(
            f"cannot read {label}: {_native_error_name(error)}"
        ) from error
    return _mapping(parsed, label), payload


def _windows_anchored(value: str) -> bool:
    windows = PureWindowsPath(value)
    return bool(windows.drive or windows.root)


def _contains_parent(*parts: tuple[str, ...]) -> bool:
    return PARENT_SEGMENT in {item for group in parts for item in group}


def _repository_relative_path(value: str, label: str) -> Path:
    native = Path(value)
    windows = PureWindowsPath(value)
    contains_parent = _contains_parent(native.parts, windows.parts)
    if native.is_absolute() or _windows_anchored(value) or contains_parent:
        _fail(f"{label} must stay within the repository")
    if BACKSLASH in value:
        _fail(f"{label} must use forward slashes")
    if ntpath.isreserved(value):
        _fail(f"{label} contains a Windows-reserved path component")
    return native


def _admit_archive_url_path(value: str) -> PurePosixPath:
    posix = PurePosixPath(value)
    windows = PureWindowsPath(value)
    anchored = posix.is_absolute() or _windows_anchored(value)
    contains_parent = _contains_parent(posix.parts, windows.parts)
    if anchored or contains_parent:
        _fail("CUDA package relative_path must stay below the NVIDIA root")
    if BACKSLASH in value:
        _fail("CUDA package relative_path must use forward slashes")
    if ntpath.isreserved(value):
        label = "CUDA package relative_path"
        _fail(f"{label} contains a Windows-reserved path component")
    if any(marker in value for marker in URL_SUFFIX_MARKERS):
        _fail("CUDA package relative_path cannot contain URL suffix authority")
    return posix


def _archive_relative_path(
    value: str, package_name: str, platform_id: str
) -> str:
    posix = _admit_archive_url_path(value)
    package_prefix = (package_name, platform_id)
    if (
        len(posix.parts) < MIN_PACKAGE_PATH_PARTS
        or posix.parts[:2] != package_prefix
    ):
        _fail("CUDA package relative_path must bind package and platform")
    if not value.endswith(_ALLOWED_ARCHIVE_SUFFIXES):
        _fail("CUDA package relative_path uses an unsupported archive format")
    # The complete download URL is constructed by concatenation. Reject encoded
    # separators, URI parameters, and noncanonical paths before they can acquire
    # a different identity under a URL parser, proxy, or host filesystem.
    if value != posix.as_posix() or any(
        not part
        or any(character not in URL_UNRESERVED_CHARACTERS for character in part)
        for part in value.split("/")
    ):
        _fail("CUDA package relative_path must be a canonical URL path")
    return value


def _sha256(value: object, label: str) -> str:
    if not isinstance(value, str):
        _fail(f"{label} must be lowercase SHA-256")
    if len(value) != SHA256_HEX_LENGTH or any(
        character not in LOWER_HEX_DIGITS for character in value
    ):
        _fail(f"{label} must be lowercase SHA-256")
    return value


def _positive_int(value: object, label: str) -> int:
    if type(value) is not int or value <= 0:
        _fail(f"{label} must be a positive exact integer")
    return value


def _package_artifact(
    value: object,
    platform_id: str,
    index: int,
) -> CudaPackageArtifact:
    label = f"CUDA manifest.packages[{index}]"
    document = _mapping(value, label)
    name = _required_string(document, "name", label)
    version = _required_string(document, "version", label)
    relative_path = _archive_relative_path(
        _required_string(document, "relative_path", label),
        name,
        platform_id,
    )
    size = _positive_int(document.get("size"), f"{label}.size")
    if size > _MAX_CUDA_DOWNLOAD_BYTES:
        _fail(f"{label}.size exceeds CUDA package byte limit")
    return CudaPackageArtifact(
        name=name,
        version=version,
        relative_path=relative_path,
        sha256=_sha256(document.get("sha256"), f"{label}.sha256"),
        size=size,
    )


def _packages(
    document: dict[str, object],
    platform_id: str,
) -> tuple[CudaPackageArtifact, ...]:
    value = document.get("packages")
    if not isinstance(value, list) or not value:
        _fail("CUDA manifest.packages must be a nonempty array")
    raw = cast("list[object]", value)
    packages = tuple(
        _package_artifact(candidate, platform_id, index)
        for index, candidate in enumerate(raw)
    )
    names = tuple(package.name for package in packages)
    if len(set(names)) != len(names):
        _fail("CUDA manifest package names must be unique")
    return packages


def load_cuda_provision_manifest(
    root: Path,
    manifest_path: Path,
    platform_id: str,
) -> CudaProvisionManifest:
    """Load one exact platform CUDA provisioning authority.

    Returns:
        Validated platform package identities and repository-local toolkit root.

    """
    # Preserve the selected physical spelling and its original cwd anchor,
    # without resolving away symlinks before manifest path admission.
    root = root.absolute()
    manifest_path = manifest_path.absolute()
    document, payload = _read_document(manifest_path, "CUDA provision manifest")
    schema = document.get("schema_version")
    if type(schema) is not int or schema != CUDA_TOOLCHAIN_SCHEMA_VERSION:
        _fail("unsupported CUDA provision manifest schema")
    manifest_platform = _required_string(document, "platform", "CUDA manifest")
    if manifest_platform != platform_id:
        _fail("CUDA provision manifest platform mismatch")
    base_url = _required_string(document, "redistrib_base_url", "CUDA manifest")
    if base_url != NVIDIA_CUDA_REDIST_BASE:
        _fail("CUDA manifest redistrib_base_url must use the NVIDIA authority")
    toolkit_relative = _repository_relative_path(
        _required_string(document, "toolkit_root", "CUDA manifest"),
        "CUDA manifest.toolkit_root",
    )
    return CudaProvisionManifest(
        manifest_path=manifest_path,
        manifest_sha256=hashlib.sha256(payload).hexdigest(),
        platform_id=platform_id,
        toolkit_root=root / toolkit_relative,
        packages=_packages(document, platform_id),
        base_url=base_url,
    )


def verify_cuda_package(data: bytes, package: CudaPackageArtifact) -> None:
    """Reject package bytes that drift from tracked size or SHA-256 identity."""
    if type(data) is not bytes:
        _fail("CUDA package must be native bytes")
    if len(data) != package.size:
        _fail(
            "".join((
                "CUDA package size mismatch: ",
                f"expected {package.size}; got {len(data)}",
            ))
        )
    observed = hashlib.sha256(data).hexdigest()
    if observed != package.sha256:
        _fail(
            "".join((
                "CUDA package SHA-256 mismatch: ",
                f"expected {package.sha256}; got {observed}",
            ))
        )


def _archive_member_path(value: str) -> PurePosixPath:
    path = PurePosixPath(value)
    windows = PureWindowsPath(value)
    anchored = path.is_absolute() or bool(windows.drive or windows.root)
    if anchored or PARENT_SEGMENT in path.parts:
        _fail(f"CUDA archive member escapes package root: {value}")
    if BACKSLASH in value:
        _fail("CUDA archive member must use forward slashes")
    if ntpath.isreserved(value):
        _fail("CUDA archive member contains a Windows-reserved path component")
    if not path.parts:
        _fail("CUDA archive member path is empty")
    return path


def _portable_archive_member_identity(name: str) -> str:
    """Normalize archive member names across supported host filesystems.

    Returns:
        The normalized case-folded archive member path.

    """
    return unicodedata.normalize(
        "NFC",
        _archive_member_path(name).as_posix().casefold(),
    )


def _common_archive_root(names: tuple[str, ...]) -> str:
    paths = tuple(_archive_member_path(name) for name in names if name)
    if not paths:
        _fail("CUDA archive contains no members")
    roots = {path.parts[0] for path in paths}
    if len(roots) != 1:
        _fail("CUDA archive must contain one package root")
    return roots.pop()


def _validate_cuda_archive_expansion(sizes: tuple[int, ...]) -> None:
    """Bound archive member count and expanded bytes before extraction."""
    if len(sizes) > _MAX_CUDA_ARCHIVE_MEMBERS:
        _fail("CUDA archive member count exceeds limit")
    total = 0
    for size in sizes:
        if (
            type(size) is not int
            or size < 0
            or size > _MAX_CUDA_ARCHIVE_MEMBER_BYTES
        ):
            _fail("CUDA archive member byte limit exceeded")
        total += size
        if total > _MAX_CUDA_EXTRACTED_BYTES:
            _fail("CUDA archive expanded byte limit exceeded")


def _read_bounded_archive_member(stream: IO[bytes], size: int) -> bytes:
    """Reject a decoded member larger than its declared, bounded byte count.

    Returns:
        The decoded member bytes within the admitted size bound.

    Raises:
        CudaProvisionError: Reading the archive member fails.

    """
    try:
        data = stream.read(size + 1)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError("CUDA archive member read failed") from error
    if type(data) is not bytes or len(data) != size:
        _fail("CUDA archive member length mismatch")
    return data


def _tar_prior_regular_member(
    member: tarfile.TarInfo,
    previous: dict[str, tarfile.TarInfo],
    resolved: dict[tarfile.TarInfo, tarfile.TarInfo],
) -> tarfile.TarInfo:
    # TarFile resolves a hardlink against the last matching prior member.
    target = previous.get(os.path.normpath(member.linkname))
    if target is None:
        _fail("CUDA archive hard link target missing")
    regular = resolved.get(target)
    if regular is None:
        _fail("CUDA archive hard link does not target a regular member")
    return regular


def _tar_resolved_files(
    members: tuple[tarfile.TarInfo, ...],
) -> dict[tarfile.TarInfo, tarfile.TarInfo]:
    """Resolve preceding TAR hardlinks once, with bounded expansion accounting.

    Returns:
        The regular source member for each regular file or hardlink.

    """
    previous: dict[str, tarfile.TarInfo] = {}
    resolved: dict[tarfile.TarInfo, tarfile.TarInfo] = {}
    sizes: list[int] = []
    for member in members:
        if member.islnk():
            regular = _tar_prior_regular_member(member, previous, resolved)
            resolved[member] = regular
            sizes.append(regular.size)
        elif member.isreg():
            resolved[member] = member
            sizes.append(member.size)
        else:
            sizes.append(0)
        previous[os.path.normpath(member.name)] = member
    _validate_cuda_archive_expansion(tuple(sizes))
    return resolved


def _require_tar_link_root(member: tarfile.TarInfo, root_name: str) -> None:
    if _archive_member_path(member.linkname).parts[0] != root_name:
        _fail("CUDA archive hard link outside package root")


def _admit_tar_member_paths(
    members: tuple[tarfile.TarInfo, ...], root_name: str
) -> None:
    seen_paths: set[str] = set()
    for member in members:
        portable_name = _portable_archive_member_identity(member.name)
        if portable_name in seen_paths:
            _fail("CUDA TAR member path alias is ambiguous across platforms")
        seen_paths.add(portable_name)
        if member.isdev() or member.isfifo():
            _fail("CUDA archive contains an unsupported special member")
        if member.islnk():
            _require_tar_link_root(member, root_name)


def _require_tar_inventory(
    archive: tarfile.TarFile, members: tuple[tarfile.TarInfo, ...]
) -> None:
    # A replaced TarFile.__iter__ can omit members or redirect the scan.
    # Require native EOF and exact opened-archive member object identity;
    # do not let an injected iterator's apparent exhaustion certify success.
    cached = cast("object", getattr(archive, "members", None))
    if archive.next() is not None or type(cached) is not list:
        _fail("CUDA TAR member inventory does not match opened archive")
    native_cache = cast("list[object]", cached)
    if len(members) != len(native_cache) or any(
        observed is not recorded
        for observed, recorded in zip(members, native_cache, strict=True)
    ):
        _fail("CUDA TAR member inventory does not match opened archive")


def _tar_members(
    archive: tarfile.TarFile,
) -> tuple[
    str, tuple[tarfile.TarInfo, ...], dict[tarfile.TarInfo, tarfile.TarInfo]
]:
    # TarFile.getmembers() reads the entire inventory before returning. Stop
    # while scanning instead so an oversized archive cannot exhaust memory
    # before the member-count admission check.
    admitted: list[tarfile.TarInfo] = []
    for member in archive:
        if len(admitted) >= _MAX_CUDA_ARCHIVE_MEMBERS:
            _fail("CUDA archive member count exceeds limit")
        admitted.append(member)
    members = tuple(admitted)
    names = tuple(member.name for member in members)
    root_name = _common_archive_root(names)
    _admit_tar_member_paths(members, root_name)
    resolved = _tar_resolved_files(members)
    _require_tar_inventory(archive, members)
    return root_name, members, resolved


def _write_verified_bytes(path: Path, payload: bytes) -> None:
    """Create one exclusive, descriptor-verified archive member."""
    _ = _write_staged_file_exclusively(path, payload, "CUDA staging payload")


def _close_failed_archive_resource(
    resource: IO[bytes] | tarfile.TarFile | zipfile.ZipFile,
    primary: BaseException,
    label: str,
) -> None:
    try:
        receipt = cast("object", resource.close())
    except Exception as error:  # ruff: ignore[blind-except]
        BaseException.add_note(
            primary, f"{label} close also failed: " + type(error).__name__
        )
    else:
        if receipt is not None:
            BaseException.add_note(primary, f"{label} close receipt invalid")


def _close_archive_resource(
    resource: IO[bytes] | tarfile.TarFile | zipfile.ZipFile, label: str
) -> None:
    try:
        receipt = cast("object", resource.close())
    except Exception as error:
        raise CudaProvisionError(f"{label} close failed") from error
    if receipt is not None:
        _fail(f"{label} close receipt must be native")


def _write_archive_member_from_stream(
    source: IO[bytes],
    destination: Path,
    size: int,
) -> None:
    """Write one member without delegating rejection to exit hooks."""
    try:
        _write_verified_bytes(
            destination, _read_bounded_archive_member(source, size)
        )
    except BaseException as primary:
        _close_failed_archive_resource(source, primary, "CUDA archive member")
        raise
    _close_archive_resource(source, "CUDA archive member")


def _native_stat_matches(first: os.stat_result, second: os.stat_result) -> bool:
    return (
        type(first) is os.stat_result
        and type(second) is os.stat_result
        and (first.st_dev, first.st_ino) == (second.st_dev, second.st_ino)
    )


def _create_unpinned_archive_symlink(
    destination: Path, target: str
) -> tuple[os.stat_result, str]:
    try:
        destination.symlink_to(target)
        status = destination.lstat()
        observed = os.readlink(destination)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA archive symlink status failed"
        ) from error
    return status, observed


def _create_archive_symlink_at_parent(
    destination: Path, target: str, parent_descriptor: int
) -> tuple[os.stat_result, str]:
    _ = _require_staging_parent_unchanged(destination.parent, parent_descriptor)
    try:
        os.symlink(target, destination.name, dir_fd=parent_descriptor)
        _ = _require_staging_parent_unchanged(
            destination.parent, parent_descriptor
        )
        status = os.stat(
            destination.name, dir_fd=parent_descriptor, follow_symlinks=False
        )
        named = destination.lstat()
        observed = os.readlink(destination.name, dir_fd=parent_descriptor)
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA archive symlink status failed"
        ) from error
    if not _native_stat_matches(named, status):
        _fail("CUDA archive symlink parent receipt mismatch")
    _ = _require_staging_parent_unchanged(destination.parent, parent_descriptor)
    return status, observed


def _close_cuda_descriptor(descriptor: int, label: str) -> None:
    try:
        os.close(descriptor)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(f"{label} close failed") from error


def _create_pinned_archive_symlink(
    destination: Path, target: str
) -> tuple[os.stat_result, str]:
    parent_descriptor = _open_staging_parent(destination.parent)
    if parent_descriptor is None:
        _fail("CUDA archive symlink requires native parent descriptor")
    try:
        return _create_archive_symlink_at_parent(
            destination, target, parent_descriptor
        )
    finally:
        _close_cuda_descriptor(parent_descriptor, "CUDA archive symlink parent")


def _require_archive_symlink_receipt(
    status: os.stat_result, observed: str, target: str
) -> None:
    native_link = (
        type(status) is os.stat_result
        and S_ISLNK(status.st_mode)
        and status.st_nlink == 1
    )
    native_target = type(observed) is str and observed == target
    if not (native_link and native_target):
        _fail("CUDA archive symlink changed during staging")


def _write_tar_symlink(member: tarfile.TarInfo, destination: Path) -> None:
    target = _archive_member_path(member.linkname).as_posix()
    if os.name != POSIX_OS_NAME:
        status, observed = _create_unpinned_archive_symlink(destination, target)
    else:
        status, observed = _create_pinned_archive_symlink(destination, target)
    _require_archive_symlink_receipt(status, observed, target)


def _write_tar_member(
    archive: tarfile.TarFile,
    member: tarfile.TarInfo,
    staging: Path,
    *,
    resolved: dict[tarfile.TarInfo, tarfile.TarInfo],
) -> None:
    destination = staging.joinpath(*_archive_member_path(member.name).parts)
    if member.isdir():
        _ensure_toolkit_destination_parent(destination)
        return
    _ensure_toolkit_destination_parent(destination.parent)
    if member.issym():
        _write_tar_symlink(member, destination)
        return
    if not (member.isreg() or member.islnk()):
        _fail("CUDA archive contains an unsupported member type")
    source_member = resolved[member]
    source = archive.extractfile(source_member)
    if source is None:
        _fail(f"CUDA archive member is not readable: {member.name}")
    _write_archive_member_from_stream(source, destination, source_member.size)


def _extract_tar_archive(archive: tarfile.TarFile, staging: Path) -> Path:
    root_name, members, resolved = _tar_members(archive)
    for member in members:
        _write_tar_member(archive, member, staging, resolved=resolved)
    extracted = staging / root_name
    if not extracted.is_dir():
        _fail("CUDA archive package root is not a directory")
    return extracted


def _extract_with_archive_close(
    archive: tarfile.TarFile | zipfile.ZipFile,
    extraction: Callable[[], Path],
) -> Path:
    """Extract from one opened archive without replaceable context hooks.

    Returns:
        The extracted staging path after the archive is closed.

    """
    try:
        extracted = extraction()
    except BaseException as primary:
        _close_failed_archive_resource(archive, primary, "CUDA archive")
        raise
    _close_archive_resource(archive, "CUDA archive")
    return extracted


def _safe_tar_extract(data: bytes, staging: Path) -> Path:
    try:
        archive = tarfile.open(  # ruff: ignore[open-file-with-context-handler]
            fileobj=io.BytesIO(data), mode="r:xz"
        )
        return _extract_with_archive_close(
            archive, lambda: _extract_tar_archive(archive, staging)
        )
    except CudaProvisionError:
        raise
    except KeyError as error:
        raise CudaProvisionError(
            "cannot resolve CUDA tar archive hard link"
        ) from error
    except (
        OSError,
        EOFError,
        lzma.LZMAError,
        tarfile.TarError,
        TypeError,
        ValueError,
        RuntimeError,
    ) as error:
        raise CudaProvisionError(
            f"cannot extract CUDA tar archive: {_native_error_name(error)}"
        ) from error


def _admit_unix_zip_member_type(
    info: zipfile.ZipInfo, *, is_directory: bool
) -> None:
    kind = S_IFMT(info.external_attr >> 16)
    if kind not in {0, S_IFDIR, S_IFREG}:
        _fail("CUDA ZIP member type is unsupported")
    if kind == S_IFDIR and not is_directory:
        _fail("CUDA ZIP member type contradicts its pathname")
    if kind == S_IFREG and is_directory:
        _fail("CUDA ZIP member type contradicts its pathname")


def _admit_zip_member_type(info: zipfile.ZipInfo) -> None:
    """Reject ZIP metadata that signals unsupported file types."""
    is_directory = info.is_dir()
    if info.create_system == ZIP_UNIX_SYSTEM:
        _admit_unix_zip_member_type(info, is_directory=is_directory)
    if info.external_attr & 0x10 and not is_directory:
        _fail("CUDA ZIP member type contradicts its DOS directory attribute")
    if info.external_attr & 0x08:
        _fail("CUDA ZIP member type must not be a DOS volume label")


def _admit_zip_inventory(
    archive: zipfile.ZipFile,
) -> tuple[zipfile.ZipInfo, ...]:
    # Do not materialize an arbitrary host iterator before count admission.
    reported = archive.infolist()
    if type(reported) is not list or type(archive.filelist) is not list:
        _fail("CUDA ZIP member inventory must be a native list")
    if (
        len(reported) > _MAX_CUDA_ARCHIVE_MEMBERS
        or len(archive.filelist) > _MAX_CUDA_ARCHIVE_MEMBERS
    ):
        _fail("CUDA archive member count exceeds limit")
    infos = tuple(reported)
    _validate_cuda_archive_expansion(
        tuple(info.file_size if not info.is_dir() else 0 for info in infos)
    )
    # infolist() may be substituted independently of the actual ZIP filelist.
    if len(infos) != len(archive.filelist) or any(
        observed is not recorded
        for observed, recorded in zip(infos, archive.filelist, strict=True)
    ):
        _fail("CUDA ZIP member inventory does not match opened archive")
    return infos


def _admit_zip_member_paths(infos: tuple[zipfile.ZipInfo, ...]) -> None:
    seen_paths: set[str] = set()
    for info in infos:
        _admit_zip_member_type(info)
        portable_name = _portable_archive_member_identity(info.filename)
        if portable_name in seen_paths:
            _fail("CUDA ZIP member path alias is ambiguous across platforms")
        seen_paths.add(portable_name)


def _write_zip_members(
    archive: zipfile.ZipFile, staging: Path, infos: tuple[zipfile.ZipInfo, ...]
) -> None:
    for info in infos:
        relative = _archive_member_path(info.filename)
        destination = staging.joinpath(*relative.parts)
        if info.is_dir():
            _ensure_toolkit_destination_parent(destination)
            continue
        _ensure_toolkit_destination_parent(destination.parent)
        source = archive.open(info)
        _write_archive_member_from_stream(source, destination, info.file_size)


def _extract_zip_archive(archive: zipfile.ZipFile, staging: Path) -> Path:
    infos = _admit_zip_inventory(archive)
    root_name = _common_archive_root(tuple(info.filename for info in infos))
    _admit_zip_member_paths(infos)
    _write_zip_members(archive, staging, infos)
    extracted = staging / root_name
    if not extracted.is_dir():
        _fail("CUDA archive package root is not a directory")
    return extracted


def _safe_zip_extract(data: bytes, staging: Path) -> Path:
    try:
        archive = zipfile.ZipFile(io.BytesIO(data))
        return _extract_with_archive_close(
            archive, lambda: _extract_zip_archive(archive, staging)
        )
    except CudaProvisionError:
        raise
    except (
        OSError,
        EOFError,
        lzma.LZMAError,
        zipfile.BadZipFile,
        zlib.error,
        zstd.ZstdError,
        TypeError,
        ValueError,
        RuntimeError,
    ) as error:
        raise CudaProvisionError(
            f"cannot extract CUDA zip archive: {_native_error_name(error)}"
        ) from error


def _physical_directory_status(
    component: Path, label: str
) -> os.stat_result | None:
    try:
        status = component.lstat()
    except FileNotFoundError:
        return None
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            f"CUDA {label} path status failed: {_native_error_name(error)}"
        ) from error
    if type(status) is not os.stat_result:
        _fail(f"CUDA {label} path requires native status: {component}")
    return status


def _physical_directory_junction(component: Path, label: str) -> bool:
    try:
        junction = component.is_junction()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            f"CUDA {label} junction status failed: {_native_error_name(error)}"
        ) from error
    if type(junction) is not bool:
        _fail(f"CUDA {label} path requires native junction status: {component}")
    return junction


def _require_physical_directory(component: Path, label: str) -> None:
    status = _physical_directory_status(component, label)
    if status is None:
        return
    junction = _physical_directory_junction(component, label)
    if S_ISLNK(status.st_mode) or junction:
        _fail(f"CUDA {label} path must not redirect: {component}")
    if not S_ISDIR(status.st_mode):
        _fail(f"CUDA {label} path must be a directory: {component}")


def _require_physical_directories(path: Path, label: str) -> None:
    """Require native directory metadata for every existing ancestor."""
    for component in (path, *path.parents):
        _require_physical_directory(component, label)


def _require_toolkit_destination(path: Path) -> None:
    _require_physical_directories(path, "toolkit destination")


def _require_unoccupied_toolkit_destination(path: Path) -> None:
    """Reject a newly occupied destination, including empty directories.

    Raises:
        CudaProvisionError: Destination status inspection fails.

    """
    _require_toolkit_destination(path.parent)
    try:
        _ = path.lstat()
    except FileNotFoundError:
        return
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit destination status failed"
        ) from error
    _fail("CUDA toolkit destination already occupied")


def _create_unpinned_stage(path: Path) -> None:
    try:
        path.mkdir(parents=True)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staging directory creation failed"
        ) from error
    _require_physical_directories(path, "staging")


def _require_staging_ancestor(
    status: os.stat_result, *, root_occupied: bool
) -> None:
    if root_occupied:
        _fail("CUDA staging directory already occupied")
    if type(status) is not os.stat_result or not S_ISDIR(status.st_mode):
        _fail("CUDA staging ancestor requires native directory status")


def _missing_staging_components(path: Path) -> list[Path]:
    missing: list[Path] = []
    component = path
    while True:
        try:
            status = component.lstat()
        except FileNotFoundError:
            missing.append(component)
            component = component.parent
        except (OSError, TypeError, ValueError, RuntimeError) as error:
            raise CudaProvisionError(
                "CUDA staging directory status failed"
            ) from error
        else:
            _require_staging_ancestor(status, root_occupied=component == path)
            return missing


def _create_staging_directory_at_parent(
    directory: Path, parent_descriptor: int
) -> None:
    try:
        os.mkdir(directory.name, dir_fd=parent_descriptor)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staging directory creation failed"
        ) from error
    _ = _require_staging_parent_unchanged(directory.parent, parent_descriptor)
    _require_physical_directories(directory, "staging")
    _require_created_staging_directory(directory, parent_descriptor)


def _require_created_staging_directory(
    directory: Path, parent_descriptor: int
) -> None:
    try:
        created = os.stat(
            directory.name, dir_fd=parent_descriptor, follow_symlinks=False
        )
        named = directory.lstat()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staging directory receipt failed"
        ) from error
    if not _native_stat_matches(created, named) or not S_ISDIR(created.st_mode):
        _fail("CUDA staging directory creation receipt mismatch")


def _create_pinned_staging_directory(directory: Path) -> None:
    _require_physical_directories(directory.parent, "staging")
    parent_descriptor = _open_staging_parent(directory.parent)
    if parent_descriptor is None:
        _fail("CUDA staging creation requires a physical parent descriptor")
    try:
        _create_staging_directory_at_parent(directory, parent_descriptor)
    finally:
        _close_cuda_descriptor(parent_descriptor, "CUDA staging parent")


def _prepare_staging(path: Path) -> None:
    """Create an exclusive stage without redirectable parent-path writes."""
    _require_physical_directories(path, "staging")
    if os.name != POSIX_OS_NAME:
        _create_unpinned_stage(path)
        return
    for directory in reversed(_missing_staging_components(path)):
        _create_pinned_staging_directory(directory)
    _require_physical_directories(path, "staging")


def _owned_staging_identity(path: Path) -> tuple[int, int]:
    """Admit the native inode of the provision-owned staging root.

    Returns:
        The device and inode of the admitted staging directory.

    Raises:
        CudaProvisionError: The staging directory cannot be inspected.

    """
    _require_physical_directories(path, "staging")
    try:
        status = path.lstat()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staging directory status failed"
        ) from error
    if type(status) is not os.stat_result or not S_ISDIR(status.st_mode):
        _fail("CUDA staging directory requires native directory status")
    return status.st_dev, status.st_ino


def _require_owned_staging(path: Path, identity: tuple[int, int]) -> None:
    """Reject a staging root replaced after this provisioning run created it."""
    if _owned_staging_identity(path) != identity:
        _fail("CUDA staging directory changed during provisioning")


def _cleanup_owned_staging(path: Path, identity: tuple[int, int]) -> None:
    """Reject an exchanged root and type failures from safe recursive cleanup.

    Raises:
        CudaProvisionError: Owned stage removal or its receipt fails.

    """
    _require_owned_staging(path, identity)
    try:
        shutil.rmtree(path)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError("CUDA owned staging cleanup failed") from error
    try:
        _ = path.lstat()
    except FileNotFoundError:
        return
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA owned staging cleanup receipt failed"
        ) from error
    _fail("CUDA owned staging cleanup did not remove the named directory")


_OVERLAY_MEMBER_LABEL: Final = "CUDA staged overlay member"


@dataclass(frozen=True, slots=True)
class _OverlayMemberReceipt:
    parent_descriptor: int
    name: str
    identity: tuple[int, ...]
    size: int
    max_bytes: int


def _open_overlay_member(
    parent_descriptor: int,
    name: str,
    *,
    max_bytes: int,
    expected_inode: tuple[int, int] | None,
) -> tuple[int, _OverlayMemberReceipt]:
    try:
        named = os.stat(name, dir_fd=parent_descriptor, follow_symlinks=False)
        expected = _manifest_identity(named, _OVERLAY_MEMBER_LABEL)
        _admit_overlay_member(named, max_bytes, expected_inode)
        flags = (
            os.O_RDONLY
            | getattr(os, "O_NOFOLLOW", 0)
            | getattr(os, "O_NONBLOCK", 0)
        )
        descriptor = os.open(name, flags, dir_fd=parent_descriptor)
    except CudaProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay member open failed"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("CUDA staged overlay member requires native descriptor")
    return descriptor, _OverlayMemberReceipt(
        parent_descriptor, name, expected, named.st_size, max_bytes
    )


def _admit_overlay_member(
    named: os.stat_result,
    max_bytes: int,
    expected_inode: tuple[int, int] | None,
) -> None:
    if (
        expected_inode is not None
        and (named.st_dev, named.st_ino) != expected_inode
    ):
        _fail("CUDA staged overlay member source changed before read")
    if named.st_size > max_bytes:
        _fail(f"{_OVERLAY_MEMBER_LABEL} exceeds byte limit")


def _overlay_member_named_identity(
    receipt: _OverlayMemberReceipt, *, closed: bool
) -> tuple[int, ...]:
    try:
        status = os.stat(
            receipt.name,
            dir_fd=receipt.parent_descriptor,
            follow_symlinks=False,
        )
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        message = "close receipt" if closed else "status"
        raise CudaProvisionError(
            f"CUDA staged overlay member {message} failed"
        ) from error
    return _manifest_identity(status, _OVERLAY_MEMBER_LABEL)


def _overlay_member_descriptor_identity(stream: BinaryIO) -> tuple[int, ...]:
    return _manifest_identity(
        _source_descriptor_status(stream, _OVERLAY_MEMBER_LABEL),
        _OVERLAY_MEMBER_LABEL,
    )


def _read_overlay_member_content(
    stream: BinaryIO, receipt: _OverlayMemberReceipt
) -> bytes:
    if _overlay_member_descriptor_identity(stream) != receipt.identity:
        _fail("CUDA staged overlay member changed before read")
    try:
        content = _read_source_bytes(stream, receipt.max_bytes)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay member read failed"
        ) from error
    if type(content) is not bytes or len(content) != receipt.size:
        _fail("CUDA staged overlay member changed during read")
    if (
        _overlay_member_named_identity(receipt, closed=False)
        != receipt.identity
        or _overlay_member_descriptor_identity(stream) != receipt.identity
    ):
        _fail("CUDA staged overlay member changed during read")
    return content


def _read_cuda_overlay_file(
    parent_descriptor: int,
    name: str,
    *,
    max_bytes: int = _MAX_CUDA_DOWNLOAD_BYTES,
    expected_inode: tuple[int, int] | None = None,
) -> bytes:
    """Read an overlay member through its admitted source/destination directory.

    Returns:
        The admitted overlay file bytes.

    Raises:
        CudaProvisionError: Overlay source acquisition or close fails.

    """
    descriptor, receipt = _open_overlay_member(
        parent_descriptor,
        name,
        max_bytes=max_bytes,
        expected_inode=expected_inode,
    )
    try:
        with _open_owned_manifest_stream(
            descriptor, _OVERLAY_MEMBER_LABEL
        ) as stream:
            content = _read_overlay_member_content(stream, receipt)
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay member source stream close failed"
        ) from error
    if _overlay_member_named_identity(receipt, closed=True) != receipt.identity:
        _fail("CUDA staged overlay member changed after stream close")
    return content


type _OverlayDestinationMember = tuple[int, int, int, bytes | str | None]


def _overlay_destination_entries(folder: Path) -> tuple[Path, ...]:
    _require_physical_directories(folder, "staged overlay destination")
    try:
        return tuple(folder.iterdir())
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay destination scan failed"
        ) from error


def _admit_overlay_destination_child(
    child: Path, folder: Path, destination: Path
) -> tuple[Path, os.stat_result]:
    if (
        type(child) is not type(destination)
        or child.parent != folder
        or child.name in {".", ".."}
    ):
        _fail("CUDA staged overlay destination enumeration escaped root")
    try:
        relative = child.relative_to(destination)
        status = child.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay destination member status failed"
        ) from error
    if (
        type(status) is not os.stat_result
        or relative.is_absolute()
        or PARENT_SEGMENT in relative.parts
    ):
        _fail("CUDA staged overlay destination member has unsafe status")
    return relative, status


def _overlay_prior_link(child: Path) -> str:
    try:
        content = os.readlink(child)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay prior package link read failed"
        ) from error
    if type(content) is not str:
        _fail("CUDA staged overlay prior package link requires text")
    _ = _archive_member_path(content)
    return content


def _overlay_destination_member_receipt(
    child: Path, status: os.stat_result, pending: list[Path]
) -> _OverlayDestinationMember:
    kind = S_IFMT(status.st_mode)
    content: bytes | str | None = None
    if S_ISDIR(status.st_mode):
        pending.append(child)
    elif S_ISREG(status.st_mode):
        content = hashlib.sha256(
            _read_manifest_source(
                child,
                "CUDA staged overlay prior package member",
                max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
            )
        ).digest()
    elif S_ISLNK(status.st_mode):
        content = _overlay_prior_link(child)
    else:
        _fail("CUDA staged overlay destination has special member")
    return status.st_dev, status.st_ino, kind, content


def _list_pinned_overlay_folder(folder: Path) -> list[str]:
    descriptor = _open_staging_parent(folder)
    if descriptor is None:
        _fail("CUDA staged overlay scan requires native directory descriptor")
    try:
        names = os.listdir(descriptor)
        _ = _require_staging_parent_unchanged(folder, descriptor)
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay physical member scan failed"
        ) from error
    finally:
        _close_cuda_descriptor(
            descriptor, "CUDA staged overlay scan descriptor"
        )
    return names


def _list_overlay_folder(folder: Path) -> list[str]:
    if os.name == POSIX_OS_NAME:
        return _list_pinned_overlay_folder(folder)
    try:
        return os.listdir(folder)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay physical member scan failed"
        ) from error


def _require_overlay_folder_inventory(
    folder: Path, entries: tuple[Path, ...]
) -> None:
    # Path iteration may omit a child. Independently attest native names.
    names = _list_overlay_folder(folder)
    if type(names) is not list or any(type(name) is not str for name in names):
        _fail("CUDA staged overlay destination enumeration mismatch")
    if len(names) != len(entries) or set(names) != {
        child.name for child in entries
    }:
        _fail("CUDA staged overlay destination enumeration mismatch")


def _cuda_overlay_destination_members(
    destination: Path,
) -> dict[Path, _OverlayDestinationMember]:
    """Attest both membership and prior-package bytes across a copy.

    Returns:
        The destination member paths with metadata and content receipts.

    """
    known: dict[Path, _OverlayDestinationMember] = {}
    pending = [destination]
    while pending:
        folder = pending.pop()
        entries = _overlay_destination_entries(folder)
        for child in entries:
            relative, status = _admit_overlay_destination_child(
                child, folder, destination
            )
            known[relative] = _overlay_destination_member_receipt(
                child, status, pending
            )
        _require_overlay_folder_inventory(folder, entries)
    return known


type _UnpinnedSourceMember = tuple[int, int, int, int, int, int, int, str]


def _read_unpinned_source_link(path: Path) -> str:
    target = os.readlink(path)
    if type(target) is not str:
        _fail("CUDA staged overlay source member link requires text")
    try:
        _ = _archive_member_path(target)
    except CudaProvisionError as error:
        raise CudaProvisionError(
            "CUDA staged overlay source member link is unsafe"
        ) from error
    return target


def _unpinned_source_member_target(
    path: Path, status: os.stat_result, *, directory: bool
) -> str:
    target = ""
    if S_ISLNK(status.st_mode):
        target = _read_unpinned_source_link(path)
    elif directory:
        if not S_ISDIR(status.st_mode):
            _fail("CUDA staged overlay source member is not a directory")
    elif not S_ISREG(status.st_mode) or status.st_nlink != 1:
        _fail("CUDA staged overlay source member must be singly linked")
    return target


def _admit_unpinned_source_member(
    path: Path, *, directory: bool
) -> _UnpinnedSourceMember:
    # copytree(symlinks=True) can copy a substituted source link even
    # when the corresponding destination did not exist at preflight.
    status = path.lstat()
    if type(status) is not os.stat_result:
        _fail("CUDA staged overlay source member requires native status")
    target = _unpinned_source_member_target(path, status, directory=directory)
    return (
        status.st_dev,
        status.st_ino,
        status.st_mode,
        status.st_nlink,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
        target,
    )


def _fail_overlay_source_scan(error: OSError) -> Never:
    raise CudaProvisionError(
        "CUDA staged overlay source tree scan failed"
    ) from error


def _admit_overlay_walk_directory(source: Path, directory: Path) -> Path:
    if type(directory) is not type(source):
        _fail("CUDA staged overlay source enumeration has foreign paths")
    try:
        relative = directory.relative_to(source)
    except ValueError as error:
        raise CudaProvisionError(
            "CUDA staged overlay source enumeration escaped root"
        ) from error
    if PARENT_SEGMENT in relative.parts:
        _fail("CUDA staged overlay source enumeration escaped root")
    return relative


def _admit_overlay_walk_member(
    source: Path, directory: Path, name: str
) -> Path:
    if type(name) is not str or not name or name in {".", ".."}:
        _fail("CUDA staged overlay source enumeration has unsafe names")
    if any(separator in name for separator in ("/", BACKSLASH)):
        _fail("CUDA staged overlay source enumeration has unsafe names")
    member = directory / name
    if member.parent != directory:
        _fail("CUDA staged overlay source enumeration escaped parent")
    _ = _admit_overlay_walk_directory(source, member)
    return member


def _require_existing_unpinned_overlay_file(
    target: Path, status: os.stat_result, payload: bytes
) -> None:
    if type(status) is not os.stat_result or not S_ISREG(status.st_mode):
        _fail("CUDA staged overlay member collision")
    if (
        status.st_nlink != 1
        or _read_manifest_source(
            target,
            "CUDA staged overlay destination",
            max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
        )
        != payload
    ):
        _fail("CUDA staged overlay member collision")


def _copy_unpinned_overlay_member(
    source_name: str | os.PathLike[str],
    target_name: str | os.PathLike[str],
) -> str:
    source_file = Path(source_name)
    target_file = Path(target_name)
    _require_physical_directories(source_file.parent, "staged overlay source")
    _require_physical_directories(
        target_file.parent, "staged overlay destination"
    )
    payload = _read_manifest_source(
        source_file,
        "CUDA staged overlay source",
        max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
    )
    try:
        existing_status = target_file.lstat()
    except FileNotFoundError:
        _ = _write_staged_file_exclusively(
            target_file, payload, "CUDA staged overlay member"
        )
    else:
        _require_existing_unpinned_overlay_file(
            target_file, existing_status, payload
        )
    _require_physical_directories(
        target_file.parent, "staged overlay destination"
    )
    return os.fspath(target_name)


def _preflight_unpinned_overlay_member(source: Path, target: Path) -> None:
    try:
        status = target.lstat()
    except FileNotFoundError:
        return
    if type(status) is not os.stat_result or not S_ISREG(status.st_mode):
        _fail("CUDA staged overlay member collision")
    original = _read_manifest_source(
        source,
        "CUDA staged overlay source",
        max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
    )
    existing = _read_manifest_source(
        target,
        "CUDA staged overlay destination",
        max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
    )
    if original != existing:
        _fail("CUDA staged overlay member collision")


def _preflight_unpinned_overlay_directory(
    source: Path,
    destination: Path,
    source_dir: Path,
    *,
    names: tuple[list[str], list[str]],
) -> dict[Path, _UnpinnedSourceMember]:
    dirnames, filenames = names
    inventory: dict[Path, _UnpinnedSourceMember] = {}
    relative_dir = _admit_overlay_walk_directory(source, source_dir)
    _require_physical_directories(source_dir, "staged overlay source")
    target_dir = destination / relative_dir
    _require_physical_directories(target_dir, "staged overlay destination")
    for name in dirnames:
        member = _admit_overlay_walk_member(source, source_dir, name)
        inventory[member.relative_to(source)] = _admit_unpinned_source_member(
            member, directory=True
        )
    for name in filenames:
        member = _admit_overlay_walk_member(source, source_dir, name)
        inventory[member.relative_to(source)] = _admit_unpinned_source_member(
            member, directory=False
        )
        _preflight_unpinned_overlay_member(source_dir / name, target_dir / name)
    return inventory


def _preflight_unpinned_overlay(
    source: Path, destination: Path
) -> dict[Path, _UnpinnedSourceMember]:
    source_inventory: dict[Path, _UnpinnedSourceMember] = {}
    try:
        for source_dir, dirnames, filenames in source.walk(
            follow_symlinks=False, on_error=_fail_overlay_source_scan
        ):
            source_inventory.update(
                _preflight_unpinned_overlay_directory(
                    source,
                    destination,
                    source_dir,
                    names=(dirnames, filenames),
                )
            )
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = (
            f"CUDA staged overlay preflight failed: {_native_error_name(error)}"
        )
        raise CudaProvisionError(detail) from error

    return source_inventory


def _perform_unpinned_overlay_copy(source: Path, destination: Path) -> None:
    try:
        _ = shutil.copytree(
            source,
            destination,
            dirs_exist_ok=True,
            symlinks=True,
            copy_function=_copy_unpinned_overlay_member,
        )
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        detail = f"CUDA staged overlay copy failed: {_native_error_name(error)}"
        raise CudaProvisionError(detail) from error


def _observe_unpinned_overlay_directory(
    source: Path,
    source_dir: Path,
    *,
    dirnames: list[str],
    filenames: list[str],
) -> dict[Path, _UnpinnedSourceMember]:
    inventory: dict[Path, _UnpinnedSourceMember] = {}
    _ = _admit_overlay_walk_directory(source, source_dir)
    _require_physical_directories(source_dir, "staged overlay source")
    for name in dirnames:
        member = _admit_overlay_walk_member(source, source_dir, name)
        inventory[member.relative_to(source)] = _admit_unpinned_source_member(
            member, directory=True
        )
    for name in filenames:
        member = _admit_overlay_walk_member(source, source_dir, name)
        inventory[member.relative_to(source)] = _admit_unpinned_source_member(
            member, directory=False
        )
    return inventory


def _observe_unpinned_overlay_source(
    source: Path,
) -> dict[Path, _UnpinnedSourceMember]:
    # The copytree implementation can observe a different source after
    # preflight, including a newly substituted symlink that bypasses the
    # regular-file copy callback. Compare exact native member receipts.
    observed_inventory: dict[Path, _UnpinnedSourceMember] = {}
    try:
        for source_dir, dirnames, filenames in source.walk(
            follow_symlinks=False, on_error=_fail_overlay_source_scan
        ):
            observed_inventory.update(
                _observe_unpinned_overlay_directory(
                    source,
                    source_dir,
                    dirnames=dirnames,
                    filenames=filenames,
                )
            )
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay source member recheck failed"
        ) from error
    return observed_inventory


def _require_unpinned_source_inventory(
    source: Path,
    source_identity: tuple[int, int],
    source_inventory: dict[Path, _UnpinnedSourceMember],
) -> None:
    observed_inventory = _observe_unpinned_overlay_source(source)
    if observed_inventory != source_inventory:
        _fail("CUDA staged overlay source members changed during copy")
    # A forged source walk can omit the same subtree in both inventory
    # passes while copytree also omits it. A separate physical inventory
    # must still contain exactly the original source-member names.
    if (
        _cuda_overlay_destination_members(source).keys()
        != source_inventory.keys()
    ):
        _fail("CUDA staged overlay source physical members were omitted")
    _require_owned_staging(source, source_identity)


def _require_unpinned_destination_inventory(
    destination: Path,
    destination_before: dict[Path, _OverlayDestinationMember],
    source_inventory: dict[Path, _UnpinnedSourceMember],
) -> None:
    _require_physical_directories(destination, "staged overlay destination")
    destination_after = _cuda_overlay_destination_members(destination)
    unexpected = (
        destination_after.keys()
        - destination_before.keys()
        - source_inventory.keys()
    )
    if unexpected:
        _fail("CUDA staged overlay has unexpected destination member")
    if any(
        destination_after.get(relative) != receipt
        for relative, receipt in destination_before.items()
    ):
        _fail("CUDA staged overlay prior package member changed during copy")


def _unpinned_target_status(target: Path) -> os.stat_result:
    try:
        status = target.lstat()
    except FileNotFoundError as error:
        raise CudaProvisionError(
            "CUDA staged overlay destination copy receipt missing"
        ) from error
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay destination copy receipt failed"
        ) from error
    if type(status) is not os.stat_result:
        _fail("CUDA staged overlay destination requires native copy receipt")
    return status


def _require_unpinned_link_receipt(
    target: Path, status: os.stat_result, expected_target: str
) -> None:
    try:
        observed_link = os.readlink(target)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay destination link receipt failed"
        ) from error
    if not S_ISLNK(status.st_mode) or status.st_nlink != 1:
        _fail("CUDA staged overlay destination copy receipt mismatch")
    if type(observed_link) is not str or observed_link != expected_target:
        _fail("CUDA staged overlay destination copy receipt mismatch")


def _require_unpinned_copy_receipt(
    source: Path,
    destination: Path,
    *,
    relative: Path,
    expected: _UnpinnedSourceMember,
) -> None:
    if relative.is_absolute() or PARENT_SEGMENT in relative.parts:
        _fail("CUDA staged overlay source member escaped copy root")
    target = destination / relative
    _require_physical_directories(target.parent, "staged overlay destination")
    status = _unpinned_target_status(target)
    if S_ISDIR(expected[2]):
        _require_physical_directories(target, "staged overlay destination")
    elif S_ISLNK(expected[2]):
        _require_unpinned_link_receipt(target, status, expected[-1])
    elif (
        not S_ISREG(status.st_mode)
        or status.st_nlink != 1
        or (
            _read_manifest_source(
                source / relative,
                "CUDA staged overlay source",
                max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
            )
            != _read_manifest_source(
                target,
                "CUDA staged overlay destination",
                max_bytes=_MAX_CUDA_ARCHIVE_MEMBER_BYTES,
            )
        )
    ):
        _fail("CUDA staged overlay destination copy receipt mismatch")


def _copy_unpinned_cuda_overlay(
    source: Path, destination: Path, source_identity: tuple[int, int]
) -> None:
    # copytree("dirs_exist_ok") follows preexisting destination links
    # and overwrites conflicting files. Reject those paths before invoking
    # the Windows fallback; POSIX uses descriptor-relative writes below.
    _require_owned_staging(source, source_identity)
    _require_physical_directories(destination, "staged overlay destination")

    source_inventory = _preflight_unpinned_overlay(source, destination)
    destination_before = _cuda_overlay_destination_members(destination)
    _perform_unpinned_overlay_copy(source, destination)
    _require_unpinned_source_inventory(
        source, source_identity, source_inventory
    )
    _require_unpinned_destination_inventory(
        destination, destination_before, source_inventory
    )
    # A successful copytree receipt alone does not prove member contents.
    for relative, expected in source_inventory.items():
        _require_unpinned_copy_receipt(
            source, destination, relative=relative, expected=expected
        )


@dataclass(frozen=True, slots=True)
class _PinnedOverlayDirectory:
    source: Path
    destination: Path
    source_descriptor: int
    destination_descriptor: int


@dataclass(frozen=True, slots=True)
class _PinnedOverlayTraversal:
    source_root: Path
    copied_members: set[Path]
    flags: int


def _pinned_overlay_member_is_direct(member: Path, directory: Path) -> bool:
    return (
        type(member) is type(directory)
        and member.name not in {".", ".."}
        and member.parent == directory
        and member == directory / member.name
    )


def _pinned_overlay_members(
    directory: _PinnedOverlayDirectory,
) -> tuple[Path, ...]:
    src = directory.source
    descriptor = directory.source_descriptor
    _ = _require_staging_parent_unchanged(src, descriptor)
    try:
        members = tuple(src.iterdir())
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay traversal failed"
        ) from error
    # A path listing must describe direct children of the pinned directory.
    if not all(
        _pinned_overlay_member_is_direct(member, src) for member in members
    ):
        _fail("CUDA staged overlay enumeration escaped source directory")
    _ = _require_staging_parent_unchanged(src, descriptor)
    return members


def _pinned_overlay_member_status(
    member: Path, directory: _PinnedOverlayDirectory
) -> os.stat_result:
    try:
        status = os.stat(
            member.name,
            dir_fd=directory.source_descriptor,
            follow_symlinks=False,
        )
        named = member.lstat()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay member status failed"
        ) from error
    if not _native_stat_matches(status, named):
        _fail("CUDA staged overlay member source identity mismatch")
    _ = _require_staging_parent_unchanged(
        directory.source, directory.source_descriptor
    )
    return status


def _open_pinned_overlay_source_directory(
    member: Path, directory: _PinnedOverlayDirectory, flags: int
) -> int:
    try:
        descriptor = os.open(
            member.name, flags, dir_fd=directory.source_descriptor
        )
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay source directory open failed"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("CUDA staged overlay source directory requires native descriptor")
    return descriptor


def _create_pinned_overlay_child_directory(
    member: Path, directory: _PinnedOverlayDirectory, flags: int
) -> int:
    try:
        # Existing directories still require descriptor and inode admission.
        with suppress(FileExistsError):
            os.mkdir(member.name, dir_fd=directory.destination_descriptor)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay directory creation failed"
        ) from error
    try:
        descriptor = os.open(
            member.name, flags, dir_fd=directory.destination_descriptor
        )
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay directory open failed"
        ) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("CUDA staged overlay directory requires native descriptor")
    return descriptor


def _require_pinned_overlay_source_directory(
    member: Path, descriptor: int, status: os.stat_result
) -> None:
    opened = os.fstat(descriptor)
    if not _native_stat_matches(opened, status) or not S_ISDIR(opened.st_mode):
        _fail("CUDA staged overlay source directory receipt mismatch")
    _ = _require_staging_parent_unchanged(member, descriptor)


def _pinned_overlay_target_directory_receipt(
    member: Path, descriptor: int, parent_descriptor: int
) -> os.stat_result:
    opened = os.fstat(descriptor)
    named = os.stat(
        member.name, dir_fd=parent_descriptor, follow_symlinks=False
    )
    if not _native_stat_matches(opened, named) or not S_ISDIR(opened.st_mode):
        _fail("CUDA staged overlay directory receipt mismatch")
    return opened


def _copy_pinned_overlay_child_directory(
    member: Path,
    directory: _PinnedOverlayDirectory,
    *,
    src_child: int,
    traversal: _PinnedOverlayTraversal,
) -> None:
    child = _create_pinned_overlay_child_directory(
        member, directory, traversal.flags
    )
    try:
        opened = _pinned_overlay_target_directory_receipt(
            member, child, directory.destination_descriptor
        )
        _copy_pinned_overlay_directory(
            _PinnedOverlayDirectory(
                member, directory.destination / member.name, src_child, child
            ),
            traversal,
        )
        observed = os.stat(
            member.name,
            dir_fd=directory.destination_descriptor,
            follow_symlinks=False,
        )
        if not _native_stat_matches(observed, opened):
            _fail("CUDA staged overlay directory changed during copy")
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay directory receipt failed"
        ) from error
    finally:
        _close_cuda_descriptor(child, "CUDA staged overlay descriptor")


def _copy_pinned_overlay_subdirectory(
    member: Path,
    directory: _PinnedOverlayDirectory,
    *,
    status: os.stat_result,
    traversal: _PinnedOverlayTraversal,
) -> None:
    src_child = _open_pinned_overlay_source_directory(
        member, directory, traversal.flags
    )
    try:
        _require_pinned_overlay_source_directory(member, src_child, status)
        _copy_pinned_overlay_child_directory(
            member, directory, src_child=src_child, traversal=traversal
        )
    finally:
        _close_cuda_descriptor(
            src_child, "CUDA staged overlay source descriptor"
        )


def _pinned_overlay_source_link(
    member: Path, directory: _PinnedOverlayDirectory, status: os.stat_result
) -> str:
    src_descriptor = directory.source_descriptor
    link_target = os.readlink(member.name, dir_fd=src_descriptor)
    if type(link_target) is not str:
        _fail("CUDA staged overlay symlink must have native target")
    _ = _archive_member_path(link_target)
    source_link = os.stat(
        member.name, dir_fd=src_descriptor, follow_symlinks=False
    )
    if not _native_stat_matches(source_link, status) or not S_ISLNK(
        source_link.st_mode
    ):
        _fail("CUDA staged overlay source symlink changed")
    _ = _require_staging_parent_unchanged(directory.source, src_descriptor)
    return link_target


def _copy_pinned_overlay_symlink(
    member: Path, directory: _PinnedOverlayDirectory, status: os.stat_result
) -> None:
    dst_descriptor = directory.destination_descriptor
    try:
        link_target = _pinned_overlay_source_link(member, directory, status)
        os.symlink(link_target, member.name, dir_fd=dst_descriptor)
        observed = os.stat(
            member.name, dir_fd=dst_descriptor, follow_symlinks=False
        )
        recorded = os.readlink(member.name, dir_fd=dst_descriptor)
    except CudaProvisionError:
        raise
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay symlink creation failed"
        ) from error
    if type(observed) is not os.stat_result or not S_ISLNK(observed.st_mode):
        _fail("CUDA staged overlay symlink receipt mismatch")
    if type(recorded) is not str or recorded != link_target:
        _fail("CUDA staged overlay symlink receipt mismatch")


def _require_existing_pinned_overlay_file(
    member: Path, descriptor: int, *, existing: os.stat_result, content: bytes
) -> None:
    if type(existing) is not os.stat_result or not S_ISREG(existing.st_mode):
        _fail("CUDA staged overlay member collision")
    if (
        existing.st_nlink != 1
        or _read_cuda_overlay_file(descriptor, member.name) != content
    ):
        _fail("CUDA staged overlay member collision")


def _copy_pinned_overlay_file(
    member: Path, directory: _PinnedOverlayDirectory, status: os.stat_result
) -> None:
    src_descriptor = directory.source_descriptor
    dst_descriptor = directory.destination_descriptor
    content = _read_cuda_overlay_file(
        src_descriptor,
        member.name,
        expected_inode=(status.st_dev, status.st_ino),
    )
    _ = _require_staging_parent_unchanged(directory.source, src_descriptor)
    try:
        existing = os.stat(
            member.name, dir_fd=dst_descriptor, follow_symlinks=False
        )
    except FileNotFoundError:
        _ = _write_staged_file_at_parent(
            directory.destination / member.name,
            content,
            "CUDA staged overlay member",
            parent_descriptor=dst_descriptor,
        )
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA staged overlay file status failed"
        ) from error
    else:
        _require_existing_pinned_overlay_file(
            member, dst_descriptor, existing=existing, content=content
        )


def _recheck_pinned_overlay_directory(
    directory: _PinnedOverlayDirectory,
) -> None:
    _ = _require_staging_parent_unchanged(
        directory.source, directory.source_descriptor
    )
    _ = _require_staging_parent_unchanged(
        directory.destination, directory.destination_descriptor
    )


def _copy_pinned_overlay_member(
    member: Path,
    directory: _PinnedOverlayDirectory,
    traversal: _PinnedOverlayTraversal,
) -> None:
    status = _pinned_overlay_member_status(member, directory)
    relative = member.relative_to(traversal.source_root)
    if relative.is_absolute() or PARENT_SEGMENT in relative.parts:
        _fail("CUDA staged overlay member escaped source root")
    traversal.copied_members.add(relative)
    if S_ISDIR(status.st_mode):
        _copy_pinned_overlay_subdirectory(
            member, directory, status=status, traversal=traversal
        )
    elif S_ISLNK(status.st_mode):
        _copy_pinned_overlay_symlink(member, directory, status)
    elif S_ISREG(status.st_mode):
        _copy_pinned_overlay_file(member, directory, status)
    else:
        _fail("CUDA staged overlay has unsupported member type")
    _recheck_pinned_overlay_directory(directory)


def _copy_pinned_overlay_directory(
    directory: _PinnedOverlayDirectory, traversal: _PinnedOverlayTraversal
) -> None:
    for member in _pinned_overlay_members(directory):
        _copy_pinned_overlay_member(member, directory, traversal)
    _recheck_pinned_overlay_directory(directory)


def _require_pinned_overlay_inventory(
    source: Path,
    destination: Path,
    *,
    destination_before: dict[Path, _OverlayDestinationMember],
    copied_members: set[Path],
) -> None:
    source_after = _cuda_overlay_destination_members(source)
    destination_after = _cuda_overlay_destination_members(destination)
    if source_after.keys() != copied_members:
        _fail("CUDA staged overlay source members omitted during copy")
    if any(
        destination_after.get(relative) is None
        or destination_after[relative][2:] != source_receipt[2:]
        for relative, source_receipt in source_after.items()
    ):
        _fail("CUDA staged overlay copied member changed before publication")
    unexpected = (
        destination_after.keys() - destination_before.keys() - copied_members
    )
    if unexpected:
        _fail("CUDA staged overlay has unexpected destination member")
    if any(
        destination_after.get(relative) != receipt
        for relative, receipt in destination_before.items()
    ):
        _fail("CUDA staged overlay prior package member changed during copy")


def _copy_pinned_overlay_root(
    source: Path,
    destination: Path,
    *,
    source_descriptor: int,
    destination_before: dict[Path, _OverlayDestinationMember],
) -> None:
    traversal = _PinnedOverlayTraversal(
        source,
        set(),
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0),
    )
    descriptor = _open_staging_parent(destination)
    if descriptor is None:
        _fail("CUDA staged overlay requires native destination descriptor")
    try:
        _copy_pinned_overlay_directory(
            _PinnedOverlayDirectory(
                source, destination, source_descriptor, descriptor
            ),
            traversal,
        )
        _require_pinned_overlay_inventory(
            source,
            destination,
            destination_before=destination_before,
            copied_members=traversal.copied_members,
        )
    finally:
        _close_cuda_descriptor(descriptor, "CUDA staged overlay descriptor")


def _copy_pinned_cuda_overlay(
    source: Path, destination: Path, source_identity: tuple[int, int]
) -> None:
    # Attest the source and copied destination after the descriptor copy.
    destination_before = _cuda_overlay_destination_members(destination)
    source_descriptor = _open_staging_parent(source)
    if source_descriptor is None:
        _fail("CUDA staged overlay requires native source descriptor")
    try:
        if (
            _require_staging_parent_unchanged(source, source_descriptor)
            != source_identity
        ):
            _fail("CUDA staged overlay source changed before copy")
        _copy_pinned_overlay_root(
            source,
            destination,
            source_descriptor=source_descriptor,
            destination_before=destination_before,
        )
    finally:
        _close_cuda_descriptor(
            source_descriptor, "CUDA staged overlay source descriptor"
        )


def _copy_cuda_overlay(
    source: Path, destination: Path, source_identity: tuple[int, int]
) -> None:
    """Copy verified members through the host-specific admitted path."""
    if os.name == POSIX_OS_NAME:
        _copy_pinned_cuda_overlay(source, destination, source_identity)
    else:
        _copy_unpinned_cuda_overlay(source, destination, source_identity)


def _extract_and_overlay_cuda_package(
    data: bytes,
    package: CudaPackageArtifact,
    destination: Path,
    *,
    package_staging: Path,
) -> None:
    if package.relative_path.endswith(".zip"):
        extracted = _safe_zip_extract(data, package_staging)
    else:
        extracted = _safe_tar_extract(data, package_staging)
    extracted_identity = _owned_staging_identity(extracted)
    _require_toolkit_destination(destination)
    _ensure_toolkit_destination_parent(destination)
    _require_toolkit_destination(destination)
    _copy_cuda_overlay(extracted, destination, extracted_identity)


def _require_empty_stage_removed(package_staging: Path) -> None:
    try:
        _ = package_staging.lstat()
    except FileNotFoundError:
        return
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA empty package staging receipt failed"
        ) from error
    _fail("CUDA empty package staging cleanup did not remove stage")


def _cleanup_empty_package_stage(
    package_staging: Path, package_staging_identity: tuple[int, int]
) -> None:
    # Failed extraction may contain a foreign directory. Discard only an empty
    # stage still owned by the current invocation.
    _require_owned_staging(package_staging, package_staging_identity)
    try:
        package_staging.rmdir()
    except OSError as error:
        if error.errno not in {errno.ENOTEMPTY, errno.EEXIST}:
            raise CudaProvisionError(
                "CUDA empty package staging cleanup failed"
            ) from error
    except (TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA empty package staging cleanup failed"
        ) from error
    else:
        _require_empty_stage_removed(package_staging)


def extract_cuda_package(
    data: bytes,
    package: CudaPackageArtifact,
    destination: Path,
    *,
    staging: Path,
) -> None:
    """Overlay one verified CUDA package into a staged toolkit directory.

    Raises:
        CudaProvisionError: Package extraction or stage cleanup fails.

    """
    verify_cuda_package(data, package)
    _require_toolkit_destination(destination)
    package_staging = staging / package.name
    _prepare_staging(package_staging)
    package_staging_identity = _owned_staging_identity(package_staging)
    try:
        _extract_and_overlay_cuda_package(
            data, package, destination, package_staging=package_staging
        )
    except CudaProvisionError:
        _cleanup_empty_package_stage(package_staging, package_staging_identity)
        raise
    _cleanup_owned_staging(package_staging, package_staging_identity)


def _open_cuda_response(url: str) -> BinaryIO:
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
    except (
        OSError,
        http.client.HTTPException,
        TypeError,
        ValueError,
        RuntimeError,
    ) as error:
        raise CudaProvisionError(
            f"cannot download pinned CUDA package: {_native_error_name(error)}"
        ) from error
    return response


def _read_cuda_response(response: BinaryIO, max_bytes: int) -> bytes:
    try:
        data = response.read(max_bytes + 1)
    except (
        OSError,
        http.client.HTTPException,
        TypeError,
        ValueError,
        RuntimeError,
    ) as error:
        raise CudaProvisionError(
            f"cannot download pinned CUDA package: {_native_error_name(error)}"
        ) from error
    if type(data) is not bytes:
        _fail("CUDA network response must contain native bytes")
    if len(data) > max_bytes:
        _fail("CUDA network response exceeds pinned byte limit")
    return data


def _download_cuda_package(
    url: str, *, max_bytes: int = _MAX_CUDA_DOWNLOAD_BYTES
) -> bytes:
    if (
        type(max_bytes) is not int
        or not 0 < max_bytes <= _MAX_CUDA_DOWNLOAD_BYTES
    ):
        _fail("CUDA network package exceeds pinned byte limit")
    response = _open_cuda_response(url)
    # A substituted response __exit__ can swallow a read failure. Close
    # explicitly, preserving the primary read rejection.
    try:
        data = _read_cuda_response(response, max_bytes)
    except BaseException as primary:
        _close_failed_archive_resource(
            response, primary, "CUDA network response"
        )
        raise
    _close_archive_resource(response, "CUDA network response")
    return data


def _marker_bytes(manifest: CudaProvisionManifest) -> bytes:
    document = {
        "schema_version": CUDA_PROVISION_SCHEMA_VERSION,
        "manifest_sha256": manifest.manifest_sha256,
        "platform": manifest.platform_id,
        "packages": [
            {
                "name": package.name,
                "sha256": package.sha256,
                "size": package.size,
                "version": package.version,
            }
            for package in manifest.packages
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
        raise CudaProvisionError(message) from error
    if (
        type(source_text) is not str
        or type(observed) is not str
        or observed != source_text
    ):
        _fail("completion marker JSON writer disagrees with source")
    return (source_text + "\n").encode("utf-8")


def _completed_toolkit_matches(manifest: CudaProvisionManifest) -> bool:
    marker = manifest.toolkit_root / CUDA_PROVISION_MARKER
    try:
        observed = _read_manifest_source(
            marker, "CUDA provision marker", max_bytes=_MAX_MARKER_BYTES
        )
    except OSError, CudaProvisionError:
        return False
    return observed == _marker_bytes(manifest)


def _require_new_completion_marker(path: Path) -> None:
    """Keep the provision marker independent from archive-owned file entries.

    Raises:
        CudaProvisionError: The completion marker cannot be inspected.

    """
    _require_physical_directories(path.parent, "completion marker")
    try:
        _ = path.lstat()
    except FileNotFoundError:
        return
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "cannot inspect CUDA completion marker"
        ) from error
    _fail(f"CUDA completion marker already supplied by a package: {path}")


def _completion_marker_identity(path: Path) -> tuple[int, ...]:
    """Admit an unshared physical completion marker, never an outside alias.

    Returns:
        The native identity receipt of the physical completion marker.

    Raises:
        CudaProvisionError: Completion marker status inspection fails.

    """
    try:
        status = path.lstat()
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA completion marker status failed"
        ) from error
    identity = _manifest_identity(status, "CUDA completion marker")
    if status.st_nlink != 1:
        _fail("CUDA completion marker must remain singly linked")
    return identity


def _require_staging_parent_unchanged(
    path: Path, descriptor: int
) -> tuple[int, int]:
    """Recheck the pinned directory and return its native inode identity.

    Returns:
        The device and inode of the rechecked open staging parent.

    Raises:
        CudaProvisionError: The parent descriptor cannot be inspected.

    """
    _require_physical_directories(path, "staging")
    try:
        opened = os.fstat(descriptor)
        named = path.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError("CUDA staging parent status failed") from error
    if not _native_stat_matches(opened, named) or not S_ISDIR(opened.st_mode):
        _fail("CUDA staging parent descriptor mismatch")
    return opened.st_dev, opened.st_ino


def _open_native_staging_parent(path: Path) -> tuple[int, os.stat_result]:
    try:
        before = path.lstat()
        if type(before) is not os.stat_result or not S_ISDIR(before.st_mode):
            _fail("CUDA staging parent requires native directory status")
        flags = (
            os.O_RDONLY
            | getattr(os, "O_DIRECTORY", 0)
            | getattr(os, "O_NOFOLLOW", 0)
        )
        descriptor = os.open(path, flags)
    except CudaProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError("CUDA staging parent open failed") from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("CUDA staging parent requires native descriptor")
    return descriptor, before


def _attest_open_staging_parent(
    path: Path, descriptor: int, before: os.stat_result
) -> None:
    try:
        if (before.st_dev, before.st_ino) != _require_staging_parent_unchanged(
            path, descriptor
        ):
            _fail("CUDA staging parent changed during open")
    except CudaProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError("CUDA staging parent status failed") from error


def _open_staging_parent(path: Path) -> int | None:
    """Pin the admitted staging directory for descriptor-relative writes.

    Returns:
        An open directory descriptor on supported hosts, otherwise None.

    """
    if os.name != POSIX_OS_NAME:
        return None
    descriptor, before = _open_native_staging_parent(path)
    accepted = False
    try:
        _attest_open_staging_parent(path, descriptor, before)
        accepted = True
    finally:
        if not accepted:
            _close_cuda_descriptor(descriptor, "CUDA staging parent")
    return descriptor


def _create_unpinned_toolkit_parent(path: Path) -> None:
    try:
        path.mkdir(parents=True, exist_ok=True)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent creation failed"
        ) from error
    _require_toolkit_destination(path)


def _toolkit_parent_identity(status: object) -> tuple[int, int]:
    if type(status) is not os.stat_result or not S_ISDIR(status.st_mode):
        _fail("CUDA toolkit destination parent requires native directory")
    return status.st_dev, status.st_ino


def _missing_toolkit_ancestors(
    path: Path,
) -> tuple[list[Path], tuple[int, int]]:
    missing: list[Path] = []
    component = path
    while True:
        try:
            status = component.lstat()
        except FileNotFoundError:
            missing.append(component)
            component = component.parent
        except (OSError, TypeError, ValueError, RuntimeError) as error:
            raise CudaProvisionError(
                "CUDA toolkit destination parent status failed"
            ) from error
        else:
            return missing, _toolkit_parent_identity(status)


def _open_toolkit_ancestor_parent(parent: Path) -> int:
    _require_toolkit_destination(parent)
    try:
        descriptor = _open_staging_parent(parent)
    except CudaProvisionError as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent open failed"
        ) from error
    if descriptor is None:
        _fail("CUDA toolkit destination parent requires native descriptor")
    return descriptor


def _require_toolkit_ancestor_anchor(
    parent: Path, descriptor: int, anchored_identity: tuple[int, int]
) -> None:
    try:
        admitted = _require_staging_parent_unchanged(parent, descriptor)
    except CudaProvisionError as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent changed before creation"
        ) from error
    if admitted != anchored_identity:
        _fail("CUDA toolkit destination parent changed before creation")


def _create_toolkit_ancestor_at_parent(
    directory: Path, descriptor: int
) -> None:
    try:
        os.mkdir(directory.name, dir_fd=descriptor)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent creation failed"
        ) from error


def _toolkit_ancestor_receipt(
    directory: Path, descriptor: int
) -> tuple[int, int]:
    try:
        _ = _require_staging_parent_unchanged(directory.parent, descriptor)
        _require_toolkit_destination(directory)
        created = os.stat(
            directory.name, dir_fd=descriptor, follow_symlinks=False
        )
        named = directory.lstat()
    except CudaProvisionError as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent changed during creation"
        ) from error
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit destination parent receipt failed"
        ) from error
    if not _native_stat_matches(created, named) or not S_ISDIR(created.st_mode):
        _fail("CUDA toolkit destination parent creation receipt mismatch")
    return created.st_dev, created.st_ino


def _create_pinned_toolkit_ancestor(
    directory: Path, anchored_identity: tuple[int, int]
) -> tuple[int, int]:
    parent = directory.parent
    descriptor = _open_toolkit_ancestor_parent(parent)
    try:
        _require_toolkit_ancestor_anchor(parent, descriptor, anchored_identity)
        _create_toolkit_ancestor_at_parent(directory, descriptor)
        return _toolkit_ancestor_receipt(directory, descriptor)
    finally:
        _close_cuda_descriptor(descriptor, "CUDA toolkit destination parent")


def _ensure_toolkit_destination_parent(path: Path) -> None:
    """Create absent toolkit ancestors through pinned physical handles."""
    _require_toolkit_destination(path)
    if os.name != POSIX_OS_NAME:
        _create_unpinned_toolkit_parent(path)
        return
    missing, anchored_identity = _missing_toolkit_ancestors(path)
    for directory in reversed(missing):
        anchored_identity = _create_pinned_toolkit_ancestor(
            directory, anchored_identity
        )
    _require_toolkit_destination(path)


def _write_staged_file_exclusively(
    path: Path, payload: bytes, label: str
) -> tuple[int, int]:
    """Create an owned staged file and return its native inode identity.

    Returns:
        The device and inode of the exclusively created file.

    Raises:
        CudaProvisionError: Closing the staged file parent fails.

    """
    _require_physical_directories(path.parent, "staging")
    parent_descriptor = _open_staging_parent(path.parent)
    try:
        return _write_staged_file_at_parent(
            path, payload, label, parent_descriptor=parent_descriptor
        )
    finally:
        if parent_descriptor is not None:
            try:
                os.close(parent_descriptor)
            except (OSError, ValueError, TypeError, RuntimeError) as error:
                raise CudaProvisionError(
                    "CUDA staging parent close failed"
                ) from error


@dataclass(frozen=True, slots=True)
class _StagedFile:
    path: Path
    label: str
    parent_descriptor: int | None
    descriptor: int


def _open_exclusive_staged_file(
    path: Path, label: str, parent_descriptor: int | None
) -> _StagedFile:
    flags = (
        os.O_WRONLY
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        if parent_descriptor is None:
            descriptor = os.open(path, flags, 0o600)
        else:
            descriptor = os.open(
                path.name, flags, 0o600, dir_fd=parent_descriptor
            )
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(f"cannot create exclusive {label}") from error
    if type(descriptor) is not int or descriptor < 0:
        _fail(f"{label} requires native descriptor")
    return _StagedFile(path, label, parent_descriptor, descriptor)


def _recheck_staged_file_parent(staged: _StagedFile) -> None:
    if staged.parent_descriptor is not None:
        _ = _require_staging_parent_unchanged(
            staged.path.parent, staged.parent_descriptor
        )


def _admit_empty_staged_file(staged: _StagedFile) -> tuple[int, int]:
    _recheck_staged_file_parent(staged)
    admitted = staged.path.lstat()
    receipt = os.fstat(staged.descriptor)
    if (
        _manifest_identity(admitted, staged.label)
        != _manifest_identity(receipt, staged.label)
        or admitted.st_nlink != 1
        or admitted.st_size != 0
    ):
        _fail(f"{staged.label} requires owned empty regular file")
    return admitted.st_dev, admitted.st_ino


def _write_staged_payload(staged: _StagedFile, payload: bytes) -> None:
    try:
        written = os.write(staged.descriptor, payload)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise CudaProvisionError(f"cannot write {staged.label}") from error
    if type(written) is not int or written != len(payload):
        _fail(f"CUDA staging write count mismatch: {staged.path.name}")


def _require_staged_write_receipt(
    staged: _StagedFile, payload: bytes, identity: tuple[int, int]
) -> None:
    after_fd = os.fstat(staged.descriptor)
    after_path = staged.path.lstat()
    if _manifest_identity(after_fd, staged.label) != _manifest_identity(
        after_path, staged.label
    ):
        _fail(f"{staged.label} changed during write")
    if (
        (after_fd.st_dev, after_fd.st_ino) != identity
        or after_fd.st_nlink != 1
        or after_fd.st_size != len(payload)
    ):
        _fail(f"{staged.label} changed during write")
    _recheck_staged_file_parent(staged)
    if (
        _read_manifest_source(staged.path, staged.label, max_bytes=len(payload))
        != payload
    ):
        _fail(f"CUDA staging content mismatch: {staged.path.name}")


def _staged_file_named_status(staged: _StagedFile) -> os.stat_result:
    if staged.parent_descriptor is None:
        return staged.path.lstat()
    return os.stat(
        staged.path.name,
        dir_fd=staged.parent_descriptor,
        follow_symlinks=False,
    )


def _staged_file_still_owned(
    observed: os.stat_result, identity: tuple[int, int]
) -> bool:
    if type(observed) is not os.stat_result or not S_ISREG(observed.st_mode):
        return False
    return (
        observed.st_dev,
        observed.st_ino,
    ) == identity and observed.st_nlink == 1


def _remove_failed_staged_file(
    staged: _StagedFile, identity: tuple[int, int]
) -> None:
    with suppress(OSError):
        observed = _staged_file_named_status(staged)
        if not _staged_file_still_owned(observed, identity):
            return
        if staged.parent_descriptor is None:
            staged.path.unlink()
        else:
            os.unlink(staged.path.name, dir_fd=staged.parent_descriptor)


def _close_staged_write(staged: _StagedFile) -> Exception | None:
    try:
        os.close(staged.descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        return error
    return None


def _write_staged_file_at_parent(
    path: Path, payload: bytes, label: str, *, parent_descriptor: int | None
) -> tuple[int, int]:
    """Write through the pinned staging parent, if supported by the host.

    Returns:
        The native identity of the newly written staged file.

    Raises:
        CudaProvisionError: Exclusive creation, writing, or close fails.

    """
    staged = _open_exclusive_staged_file(path, label, parent_descriptor)
    identity: tuple[int, int] | None = None
    completed = False
    try:
        identity = _admit_empty_staged_file(staged)
        _write_staged_payload(staged, payload)
        _require_staged_write_receipt(staged, payload, identity)
        completed = True
    finally:
        close_failure = _close_staged_write(staged)
        # Failed close invalidates an otherwise verified writable stage.
        if (
            not completed or close_failure is not None
        ) and identity is not None:
            _remove_failed_staged_file(staged, identity)
    if close_failure is not None:
        raise CudaProvisionError(f"{label} close failed") from close_failure
    if identity is None:
        _fail(f"{label} lacks owned staging identity")
    return identity


def _cuda_no_replace_primitive(platform: str) -> tuple[str, int]:
    if platform == LINUX_PLATFORM:
        return _LINUX_RENAME_SYMBOL, 1  # Linux RENAME_NOREPLACE
    if platform == DARWIN_PLATFORM:
        return "renameatx_np", 4  # Darwin RENAME_EXCL
    _fail("CUDA toolkit publication requires native POSIX no-replace rename")


def _require_native_rename_result(result: object) -> None:
    if type(result) is not int:
        _fail("CUDA toolkit publication rename requires native receipt")
    if result != 0:
        error_number = ctypes.get_errno()
        if error_number == errno.EEXIST:
            _fail("CUDA toolkit destination became occupied during publication")
        raise OSError(error_number, "CUDA toolkit no-replace rename failed")


def _rename_cuda_toolkit_no_replace(
    source: str, destination: str, *, src_dir_fd: int, dst_dir_fd: int
) -> None:
    """Publish atomically on Linux and Darwin without replacement.

    Raises:
        CudaProvisionError: No native no-replace operation is available.

    """
    symbol, flag = _cuda_no_replace_primitive(sys.platform)
    try:
        libc = ctypes.CDLL(None, use_errno=True)
        rename = (
            libc.renameat2
            if symbol == _LINUX_RENAME_SYMBOL
            else libc.renameatx_np
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        AttributeError,
    ) as error:
        raise CudaProvisionError(
            "CUDA toolkit publication requires native POSIX no-replace rename"
        ) from error
    rename.argtypes = (
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_uint,
    )
    rename.restype = ctypes.c_int
    result = cast(
        "object",
        rename(
            src_dir_fd,
            os.fsencode(source),
            dst_dir_fd,
            os.fsencode(destination),
            flag,
        ),
    )
    _require_native_rename_result(result)


@dataclass(frozen=True, slots=True)
class _ToolkitPublication:
    staged: Path
    destination: Path
    staged_identity: tuple[int, int]
    expected_members: dict[Path, _OverlayDestinationMember] | None


def _require_publication_inventory(publication: _ToolkitPublication) -> None:
    if (
        publication.expected_members is not None
        and _cuda_overlay_destination_members(publication.staged)
        != publication.expected_members
    ):
        _fail("CUDA staged toolkit changed immediately before publication")


def _require_unpinned_publication_source_removed(staged: Path) -> None:
    try:
        _ = staged.lstat()
    except FileNotFoundError:
        return
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit publication source receipt failed"
        ) from error
    _fail("CUDA toolkit publication receipt retained staging source")


def _publish_unpinned_cuda_toolkit(publication: _ToolkitPublication) -> None:
    staged = publication.staged
    destination = publication.destination
    _require_unoccupied_toolkit_destination(destination)
    _require_publication_inventory(publication)
    # Windows rename fails rather than replacing an existing destination.
    try:
        _ = staged.rename(destination)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit publication rename failed"
        ) from error
    try:
        published_identity = _owned_staging_identity(destination)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA toolkit publication receipt failed"
        ) from error
    _require_unpinned_publication_source_removed(staged)
    if published_identity != publication.staged_identity:
        _fail("CUDA toolkit publication receipt changed staged inode")


def _open_toolkit_publication_parent(parent: Path) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    try:
        descriptor = os.open(parent, flags)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        name = _native_error_name(error)
        detail = f"CUDA toolkit destination parent open failed: {name}"
        raise CudaProvisionError(detail) from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("CUDA toolkit destination parent requires native descriptor")
    return descriptor


def _admit_toolkit_publication_parent(
    parent: Path, descriptor: int
) -> os.stat_result:
    opened = os.fstat(descriptor)
    named = parent.lstat()
    if not _native_stat_matches(opened, named) or not S_ISDIR(opened.st_mode):
        _fail("CUDA toolkit destination parent descriptor mismatch")
    _require_physical_directories(parent, "toolkit destination")
    return opened


def _require_unoccupied_pinned_publication(
    destination: Path, descriptor: int
) -> None:
    try:
        _ = os.stat(destination.name, dir_fd=descriptor, follow_symlinks=False)
    except FileNotFoundError:
        return
    _fail("CUDA toolkit destination became occupied before publication")


def _matches_directory_identity(
    status: os.stat_result, identity: tuple[int, int]
) -> bool:
    return (
        type(status) is os.stat_result
        and S_ISDIR(status.st_mode)
        and (status.st_dev, status.st_ino) == identity
    )


def _publish_pinned_toolkit_source(
    publication: _ToolkitPublication, descriptor: int
) -> None:
    staged = publication.staged
    source_parent = _open_staging_parent(staged.parent)
    if source_parent is None:
        _fail("CUDA toolkit staging source requires native parent")
    try:
        source_status = os.stat(
            staged.name, dir_fd=source_parent, follow_symlinks=False
        )
        if not _matches_directory_identity(
            source_status, publication.staged_identity
        ):
            _fail("CUDA toolkit staging source changed before publication")
        # Opening the pinned source may not establish a new inventory baseline.
        _require_publication_inventory(publication)
        _rename_cuda_toolkit_no_replace(
            staged.name,
            publication.destination.name,
            src_dir_fd=source_parent,
            dst_dir_fd=descriptor,
        )
        _ = _require_staging_parent_unchanged(staged.parent, source_parent)
    finally:
        _close_cuda_descriptor(
            source_parent, "CUDA toolkit staging source parent"
        )


def _require_pinned_publication_receipt(
    publication: _ToolkitPublication, descriptor: int, opened: os.stat_result
) -> None:
    destination = publication.destination
    received = os.stat(
        destination.name, dir_fd=descriptor, follow_symlinks=False
    )
    if not _matches_directory_identity(received, publication.staged_identity):
        _fail("CUDA toolkit destination publication receipt mismatch")
    parent = destination.parent
    _require_physical_directories(parent, "toolkit destination")
    named = parent.lstat()
    if not _native_stat_matches(opened, named):
        _fail("CUDA toolkit destination parent changed during publication")


def _publish_pinned_cuda_toolkit(publication: _ToolkitPublication) -> None:
    parent = publication.destination.parent
    descriptor = _open_toolkit_publication_parent(parent)
    try:
        opened = _admit_toolkit_publication_parent(parent, descriptor)
        _require_unoccupied_pinned_publication(
            publication.destination, descriptor
        )
        _publish_pinned_toolkit_source(publication, descriptor)
        _require_pinned_publication_receipt(publication, descriptor, opened)
    except CudaProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        name = _native_error_name(error)
        detail = f"CUDA toolkit destination publication failed: {name}"
        raise CudaProvisionError(detail) from error
    finally:
        _close_cuda_descriptor(descriptor, "CUDA toolkit destination parent")


def _publish_cuda_toolkit(
    staged: Path,
    destination: Path,
    *,
    expected_members: dict[Path, _OverlayDestinationMember] | None = None,
) -> None:
    """Pin a POSIX destination directory across the final toolkit rename."""
    _require_physical_directories(destination.parent, "toolkit destination")
    _require_unoccupied_toolkit_destination(destination)
    if os.name != POSIX_OS_NAME:
        publication = _ToolkitPublication(
            staged,
            destination,
            _owned_staging_identity(staged),
            expected_members,
        )
        _publish_unpinned_cuda_toolkit(publication)
        return
    publication = _ToolkitPublication(
        staged, destination, _owned_staging_identity(staged), expected_members
    )
    _publish_pinned_cuda_toolkit(publication)


def _published_marker_status(marker: Path, descriptor: int | None) -> object:
    if descriptor is None:
        return marker.lstat()
    return os.stat(marker.name, dir_fd=descriptor, follow_symlinks=False)


def _observe_revocable_marker(
    marker: Path, descriptor: int | None
) -> os.stat_result | None:
    try:
        observed = _published_marker_status(marker, descriptor)
    except FileNotFoundError:
        return None
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA published toolkit marker revocation status failed"
        ) from error
    if type(observed) is not os.stat_result:
        _fail("CUDA published toolkit marker changed before revocation")
    return observed


def _revoke_published_marker(marker: Path, descriptor: int | None) -> None:
    try:
        if descriptor is None:
            marker.unlink()
        else:
            _ = _require_staging_parent_unchanged(marker.parent, descriptor)
            os.unlink(marker.name, dir_fd=descriptor)
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA published toolkit marker revocation failed"
        ) from error


def _require_marker_revocation_receipt(
    marker: Path, descriptor: int | None
) -> None:
    try:
        _ = _published_marker_status(marker, descriptor)
    except FileNotFoundError:
        return
    except (OSError, TypeError, ValueError, RuntimeError) as error:
        raise CudaProvisionError(
            "CUDA published toolkit marker revocation receipt failed"
        ) from error
    _fail("CUDA published toolkit marker revocation did not remove marker")


def _invalidate_published_cuda_marker(
    toolkit: Path,
    toolkit_identity: tuple[int, int],
    marker_identity: tuple[int, int],
) -> None:
    """Revoke the original marker after a failed published-tree receipt."""
    _require_owned_staging(toolkit, toolkit_identity)
    marker = toolkit / CUDA_PROVISION_MARKER
    descriptor = _open_staging_parent(toolkit)
    try:
        _require_owned_staging(toolkit, toolkit_identity)
        observed = _observe_revocable_marker(marker, descriptor)
        if observed is None:
            return
        if not _staged_file_still_owned(observed, marker_identity):
            _fail("CUDA published toolkit marker changed before revocation")
        _revoke_published_marker(marker, descriptor)
        _require_marker_revocation_receipt(marker, descriptor)
    finally:
        if descriptor is not None:
            _close_cuda_descriptor(
                descriptor, "CUDA published toolkit marker parent"
            )


@dataclass(frozen=True, slots=True)
class _ProvisionStage:
    root: Path
    identity: tuple[int, int]
    toolkit: Path
    packages: Path


@dataclass(frozen=True, slots=True)
class _ToolkitPublicationReceipt:
    toolkit_identity: tuple[int, int]
    marker_identity: tuple[int, int]
    members: dict[Path, _OverlayDestinationMember]


def _prepare_provision_stage(root: Path, platform_id: str) -> _ProvisionStage:
    staging = root / ".temp" / f"cuda-provision-{platform_id}"
    toolkit = staging / "toolkit"
    _prepare_staging(staging)
    identity = _owned_staging_identity(staging)
    return _ProvisionStage(staging, identity, toolkit, staging / "packages")


@dataclass(frozen=True, slots=True)
class _ProvisionInputs:
    manifest: CudaProvisionManifest
    downloader: Callable[[str], bytes] | None


def _overlay_provision_package(
    inputs: _ProvisionInputs,
    stage: _ProvisionStage,
    package: CudaPackageArtifact,
    *,
    verified_toolkit: dict[Path, _OverlayDestinationMember] | None,
) -> dict[Path, _OverlayDestinationMember]:
    _require_owned_staging(stage.root, stage.identity)
    url = inputs.manifest.base_url + package.relative_path
    data = (
        _download_cuda_package(url, max_bytes=package.size)
        if inputs.downloader is None
        else inputs.downloader(url)
    )
    # Downloads cannot establish a new baseline for earlier packages.
    if (
        verified_toolkit is not None
        and _cuda_overlay_destination_members(stage.toolkit) != verified_toolkit
    ):
        _fail("CUDA staged toolkit changed during package download")
    extract_cuda_package(data, package, stage.toolkit, staging=stage.packages)
    observed = _cuda_overlay_destination_members(stage.toolkit)
    if verified_toolkit is not None and any(
        observed.get(member) != receipt
        for member, receipt in verified_toolkit.items()
    ):
        _fail("CUDA staged toolkit prior package changed during overlay")
    return observed


def _overlay_manifest_packages(
    manifest: CudaProvisionManifest,
    stage: _ProvisionStage,
    downloader: Callable[[str], bytes] | None,
) -> dict[Path, _OverlayDestinationMember] | None:
    inputs = _ProvisionInputs(manifest, downloader)
    verified: dict[Path, _OverlayDestinationMember] | None = None
    for package in manifest.packages:
        verified = _overlay_provision_package(
            inputs,
            stage,
            package,
            verified_toolkit=verified,
        )
    return verified


def _native_marker_write_identity(value: object) -> tuple[int, int]:
    if type(value) is not tuple:
        _fail("CUDA completion marker requires native write receipt")
    parts = cast("tuple[object, ...]", value)
    if len(parts) != _INODE_IDENTITY_LENGTH or any(
        type(part) is not int for part in parts
    ):
        _fail("CUDA completion marker requires native write receipt")
    return cast("tuple[int, int]", parts)


def _require_completion_marker_receipt(
    marker: Path, content: bytes, written: tuple[int, int]
) -> None:
    identity = _completion_marker_identity(marker)
    if identity[:2] != written:
        _fail("CUDA completion marker changed inode after staging write")
    if (
        _read_manifest_source(
            marker, "CUDA completion marker", max_bytes=_MAX_MARKER_BYTES
        )
        != content
        or _completion_marker_identity(marker) != identity
    ):
        _fail("CUDA completion marker changed before publication")


def _require_marker_inventory(
    toolkit: Path, before: dict[Path, _OverlayDestinationMember]
) -> dict[Path, _OverlayDestinationMember]:
    full = _cuda_overlay_destination_members(toolkit)
    after = full.copy()
    if after.pop(Path(CUDA_PROVISION_MARKER), None) is None or after != before:
        _fail("CUDA staged toolkit members changed during marker publication")
    return full


def _stage_completion_marker(
    stage: _ProvisionStage,
    marker_content: bytes,
    verified: dict[Path, _OverlayDestinationMember] | None,
) -> _ToolkitPublicationReceipt:
    _require_owned_staging(stage.root, stage.identity)
    toolkit_identity = _owned_staging_identity(stage.toolkit)
    # Maintain the verified overlay receipt across the marker-write callback.
    before = _cuda_overlay_destination_members(stage.toolkit)
    if before != verified:
        _fail("CUDA staged toolkit changed after package verification")
    marker = stage.toolkit / CUDA_PROVISION_MARKER
    _require_new_completion_marker(marker)
    written = _native_marker_write_identity(
        _write_staged_file_exclusively(
            marker, marker_content, "CUDA completion marker"
        )
    )
    _require_owned_staging(stage.root, stage.identity)
    _require_owned_staging(stage.toolkit, toolkit_identity)
    _require_completion_marker_receipt(marker, marker_content, written)
    full = _require_marker_inventory(stage.toolkit, before)
    return _ToolkitPublicationReceipt(toolkit_identity, written, full)


def _publish_provisioned_stage(
    destination: Path,
    stage: _ProvisionStage,
    receipt: _ToolkitPublicationReceipt,
) -> None:
    _require_toolkit_destination(destination)
    _ensure_toolkit_destination_parent(destination.parent)
    _require_toolkit_destination(destination)
    if _cuda_overlay_destination_members(stage.toolkit) != receipt.members:
        _fail("CUDA staged toolkit changed while preparing publication")
    _publish_cuda_toolkit(
        stage.toolkit, destination, expected_members=receipt.members
    )


def _attest_publication_after_cleanup(
    toolkit: Path, receipt: _ToolkitPublicationReceipt
) -> None:
    # Cleanup is itself a host callback after the final atomic rename. Never
    # return a marker that certifies changed bytes or additional members.
    try:
        published = _cuda_overlay_destination_members(toolkit)
    except CudaProvisionError:
        _invalidate_published_cuda_marker(
            toolkit, receipt.toolkit_identity, receipt.marker_identity
        )
        raise
    if published != receipt.members:
        _invalidate_published_cuda_marker(
            toolkit, receipt.toolkit_identity, receipt.marker_identity
        )
        _fail("CUDA published toolkit changed during cleanup")


def provision_cuda_manifest(
    root: Path,
    manifest_path: Path,
    platform_id: str,
    *,
    downloader: Callable[[str], bytes] | None = None,
) -> Path:
    """Provision one selected CUDA toolkit only from exact tracked packages.

    Returns:
        Repository-local toolkit root after exact publication or reuse.

    """
    # Network and extraction callbacks may change the process working directory.
    root = root.absolute()
    manifest_path = manifest_path.absolute()
    manifest = load_cuda_provision_manifest(root, manifest_path, platform_id)
    marker_content = _marker_bytes(manifest)
    if len(marker_content) > _MAX_MARKER_BYTES:
        _fail("CUDA completion marker exceeds byte limit")
    if _completed_toolkit_matches(manifest):
        return manifest.toolkit_root
    if manifest.toolkit_root.exists():
        _fail("CUDA toolkit exists without the exact provision marker")
    _require_toolkit_destination(manifest.toolkit_root)
    stage = _prepare_provision_stage(root, platform_id)
    try:
        verified = _overlay_manifest_packages(manifest, stage, downloader)
        receipt = _stage_completion_marker(stage, marker_content, verified)
        _publish_provisioned_stage(manifest.toolkit_root, stage, receipt)
    finally:
        _cleanup_owned_staging(stage.root, stage.identity)
    _attest_publication_after_cleanup(manifest.toolkit_root, receipt)
    return manifest.toolkit_root
