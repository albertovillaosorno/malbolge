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
#   - Exact tracked CUDA platform-toolchain selection.
# - Must-Not:
#   - Load native libraries, download packages, or consult ambient CUDA paths.
# - Allows:
#   - Inputs: repository root, normalized platform ID, tracked JSON manifests.
#   - Outputs: immutable loader/library/toolkit selection.
#   - Side effects: tracked manifest reads only.
# - Split-When:
#   - Package provisioning or runtime library loading needs independent policy.
# - Merge-When:
#   - Another adapter module owns the exact same platform-manifest boundary.
# - Summary:
#   - Selects exact Windows or Linux CUDA runtime metadata from tracked files.
# - Description:
#   - Validates manifest containment, loader identity, and platform agreement.
# - Usage:
#   - Consumed by the CUDA runtime before any native library load.
# - Defaults:
#   - Unknown or malformed platform identity fails closed.
#

"""Exact tracked CUDA platform-toolchain selection."""

from __future__ import annotations

from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
from pathlib import PureWindowsPath
from stat import S_ISREG
from typing import Final
from typing import Never
from typing import cast

CUDA_TOOLCHAIN_INDEX: Final = (
    Path("src")
    / "optimization"
    / "accelerator"
    / "adapter-outbound"
    / "accelerator"
    / "cuda"
    / "toolchain-manifests.json"
)
_INDEX_SCHEMA_VERSION: Final = 1
_MAX_DOCUMENT_BYTES: Final = 1024 * 1024
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
_MANIFEST_SCHEMA_VERSION: Final = 1
_ALLOWED_LOADERS: Final = frozenset(("windll", "cdll"))
_PATH_SEPARATORS: Final = frozenset(("/", "\\"))
_PARENT_SEGMENT: Final = ".."


class CudaToolchainSelectionError(RuntimeError):
    """Tracked CUDA platform/toolchain authority is invalid or unavailable."""


@dataclass(frozen=True, slots=True)
class CudaToolchainSelection:
    """Immutable selected CUDA runtime/toolkit identity."""

    platform_id: str
    manifest_path: Path
    manifest_sha256: str
    toolkit_root: Path
    loader_kind: str
    driver_library: str
    nvrtc_library: Path
    preload_libraries: tuple[Path, ...]


def _fail(detail: str) -> Never:
    raise CudaToolchainSelectionError(detail)


def _reject_duplicate_pairs(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    document: dict[str, object] = {}
    for key, value in pairs:
        if key in document:
            _fail(f"duplicate CUDA toolchain JSON key: {key}")
        document[key] = value
    return document


def _mapping(value: object, label: str) -> dict[str, object]:
    if not isinstance(value, dict):
        _fail(f"{label} must be an object")
    return cast("dict[str, object]", value)


def _source_identity(status: os.stat_result, label: str) -> tuple[int, ...]:
    """Record regular-file identity and mutation-sensitive timestamps.

    Returns:
        Device, inode, size and mutation-sensitive timestamps.

    """
    if not S_ISREG(status.st_mode):
        _fail(f"{label} must be a regular file")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _check_source_parents(path: Path, label: str) -> None:
    """Reject directory aliases in a tracked manifest authority path."""
    for parent in path.parents:
        if parent.is_symlink() or parent.is_junction():
            _fail(f"{label} path must not redirect")


def _read_regular_document(path: Path, label: str) -> bytes:
    """Read bounded source bytes from one stable, nonredirected regular file.

    Returns:
        The complete unchanged physical source bytes.

    """
    _check_source_parents(path, label)
    admitted = path.lstat()
    expected = _source_identity(admitted, label)
    if admitted.st_size > _MAX_DOCUMENT_BYTES:
        _fail(f"{label} exceeds byte limit")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    with os.fdopen(descriptor, "rb") as stream:
        if _source_identity(os.fstat(stream.fileno()), label) != expected:
            _fail(f"{label} changed before read")
        raw = stream.read(_MAX_DOCUMENT_BYTES + 1)
        if len(raw) != admitted.st_size:
            _fail(f"{label} changed during read or exceeds byte limit")
        opened = _source_identity(os.fstat(stream.fileno()), label)
        named = _source_identity(path.lstat(), label)
        if opened != expected or named != expected:
            _fail(f"{label} changed during read")
        _check_source_parents(path, label)
        return raw


def _same_native_json(actual: object, source: object) -> bool:
    """Compare complete source JSON without calling foreign equality hooks.

    Returns:
        Whether the provider tree matches the native source tree.

    """
    kind = type(source)
    if type(actual) is not kind:
        return False
    if kind is dict:
        return _same_json_mapping(actual, source)
    return _same_json_nonmapping(actual, source, kind)


def _same_json_mapping(actual: object, source: object) -> bool:
    received = cast("dict[object, object]", actual)
    original = cast("dict[object, object]", source)
    if any(type(key) is not str for key in received):
        return False
    return len(received) == len(original) and all(
        key in received and _same_native_json(received[key], value)
        for key, value in original.items()
    )


def _same_json_nonmapping(actual: object, source: object, kind: type) -> bool:
    if kind is list:
        received_items = cast("list[object]", actual)
        original_items = cast("list[object]", source)
        return len(received_items) == len(original_items) and all(
            map(_same_native_json, received_items, original_items, strict=True)
        )
    return kind in {str, int, float, bool, type(None)} and actual == source


def _decode_source_document(text: str, label: str) -> object:
    parsed = cast(
        "object", json.loads(text, object_pairs_hook=_reject_duplicate_pairs)
    )
    # json.loads consults the mutable public JSONDecoder class even when
    # the function itself is import-bound. Decode the original file bytes
    # with the class bound at import, then reject every forged nested value.
    original = cast(
        "object",
        _NATIVE_JSON_DECODER(object_pairs_hook=_reject_duplicate_pairs).decode(
            text
        ),
    )
    if not _same_native_json(parsed, original):
        _fail(f"CUDA toolchain JSON decoder differs from source: {label}")
    return original


def _read_document_and_bytes(
    path: Path,
    label: str,
) -> tuple[dict[str, object], bytes]:
    """Parse JSON and retain exactly the bytes admitted from the same file.

    Returns:
        Validated object and its unchanged source byte snapshot.

    Raises:
        CudaToolchainSelectionError: The source cannot be admitted.

    """
    try:
        source = _read_regular_document(path, label)
        text = source.decode("utf-8")
        original = _decode_source_document(text, label)
    except CudaToolchainSelectionError:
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
        # Do not invoke formatter hooks of foreign host exception subclasses.
        message = f"cannot read {label}: {type(error).__name__}"
        raise CudaToolchainSelectionError(message) from error
    # Only the independent source tree is admitted, never a public parser alias.
    return _mapping(original, label), source


def _read_document(path: Path, label: str) -> dict[str, object]:
    """Parse a single tracked JSON document through physical file admission.

    Returns:
        The validated JSON object.

    """
    parsed, _ = _read_document_and_bytes(path, label)
    return parsed


def _required_string(
    document: dict[str, object],
    key: str,
    label: str,
) -> str:
    value = document.get(key)
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be a nonempty string")
    return value


def _schema(document: dict[str, object], expected: int, label: str) -> None:
    value = document.get("schema_version")
    if type(value) is not int or value != expected:
        _fail(f"unsupported {label} schema")


def _windows_anchored(value: str) -> bool:
    windows = PureWindowsPath(value)
    return bool(windows.drive or windows.root)


def _local_filename(value: str, label: str) -> str:
    reserved = value in {".", _PARENT_SEGMENT}
    separated = any(separator in value for separator in _PATH_SEPARATORS)
    if reserved or separated or _windows_anchored(value):
        _fail(f"{label} must be one local filename")
    return value


def _repository_relative(value: str, label: str) -> Path:
    native = Path(value)
    windows = PureWindowsPath(value)
    contains_parent = _PARENT_SEGMENT in {*native.parts, *windows.parts}
    if native.is_absolute() or _windows_anchored(value) or contains_parent:
        _fail(f"{label} must stay within the repository")
    return native


def _repository_relative_paths(
    value: object,
    label: str,
) -> tuple[Path, ...]:
    if not isinstance(value, list):
        _fail(f"{label} must be an array")
    result: list[Path] = []
    for index, candidate in enumerate(cast("list[object]", value)):
        if not isinstance(candidate, str) or not candidate:
            _fail(f"{label}[{index}] must be a nonempty string")
        result.append(_repository_relative(candidate, f"{label}[{index}]"))
    return tuple(result)


def _loader_kind(value: str) -> str:
    if value not in _ALLOWED_LOADERS:
        _fail(f"unsupported CUDA loader kind: {value}")
    return value


def _selected_entry(
    root: Path,
    platform_id: str,
) -> tuple[dict[str, object], Path]:
    index_path = root / CUDA_TOOLCHAIN_INDEX
    index = _read_document(index_path, "CUDA toolchain manifest index")
    _schema(index, _INDEX_SCHEMA_VERSION, "CUDA toolchain manifest index")
    platforms = _mapping(index.get("platforms"), "CUDA manifest platforms")
    candidate = platforms.get(platform_id)
    if candidate is None:
        _fail(f"unsupported CUDA platform: {platform_id}")
    return _mapping(candidate, f"CUDA platform {platform_id}"), index_path


def _selected_manifest(
    root: Path,
    platform_id: str,
) -> tuple[dict[str, object], Path, dict[str, object], str]:
    entry, index_path = _selected_entry(root, platform_id)
    manifest_name = _local_filename(
        _required_string(entry, "manifest", "CUDA platform"),
        "manifest",
    )
    manifest_path = index_path.parent / manifest_name
    manifest, admitted_bytes = _read_document_and_bytes(
        manifest_path, "CUDA platform manifest"
    )
    _schema(manifest, _MANIFEST_SCHEMA_VERSION, "CUDA platform manifest")
    manifest_platform = _required_string(
        manifest,
        "platform",
        "CUDA platform manifest",
    )
    if manifest_platform != platform_id:
        _fail("selected manifest platform mismatch")
    return entry, manifest_path, manifest, sha256(admitted_bytes).hexdigest()


def _runtime_selection_fields(
    root: Path,
    entry: dict[str, object],
    manifest: dict[str, object],
) -> tuple[Path, str, str, Path]:
    toolkit_relative = _repository_relative(
        _required_string(
            manifest,
            "toolkit_root",
            "CUDA platform manifest",
        ),
        "CUDA platform manifest.toolkit_root",
    )
    toolkit_root = root / toolkit_relative
    loader_kind = _loader_kind(
        _required_string(entry, "loader", "CUDA platform")
    )
    driver_library = _local_filename(
        _required_string(entry, "driver_library", "CUDA platform"),
        "driver_library",
    )
    nvrtc_relative = _repository_relative(
        _required_string(entry, "nvrtc_library", "CUDA platform"),
        "nvrtc_library",
    )
    return toolkit_root, loader_kind, driver_library, nvrtc_relative


def select_cuda_toolchain(
    root: Path,
    platform_id: str,
) -> CudaToolchainSelection:
    """Select one exact tracked CUDA runtime/toolchain for a normalized host.

    Returns:
        Immutable platform loader, libraries, manifest, and toolkit paths.

    """
    entry, manifest_path, manifest, manifest_sha256 = _selected_manifest(
        root, platform_id
    )
    fields = _runtime_selection_fields(root, entry, manifest)
    toolkit_root, loader_kind, driver_library, nvrtc_relative = fields
    preload_relatives = _repository_relative_paths(
        entry.get("preload_libraries"),
        "CUDA platform.preload_libraries",
    )
    return CudaToolchainSelection(
        platform_id=platform_id,
        manifest_path=manifest_path,
        manifest_sha256=manifest_sha256,
        toolkit_root=toolkit_root,
        loader_kind=loader_kind,
        driver_library=driver_library,
        nvrtc_library=toolkit_root / nvrtc_relative,
        preload_libraries=tuple(
            toolkit_root / relative for relative in preload_relatives
        ),
    )
