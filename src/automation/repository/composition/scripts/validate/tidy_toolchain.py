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
#   - Exact local LLVM development identity used by native-analysis tooling.
# - Must-Not:
#   - Download toolchains or infer plugin ABI compatibility from host LLVM.
# - Allows:
#   - Inputs: tracked manifest and repository-local LLVM installation roots.
#   - Outputs: validated immutable toolchain identity and readiness evidence.
#   - Side effects: optional executable version probes and archive hashing.
# - Split-When:
#   - Split when another LLVM platform gains an independent artifact lifecycle.
# - Merge-When:
#   - Merge when project bootstrap owns identical native-toolchain validation.
# - Summary:
#   - Validate the pinned clang-tidy development toolchain.
# - Description:
#   - Binds plugin development to reviewed LLVM 22.1.8 platform artifacts.
# - Usage:
#   - Run as `python -m scripts.validate.tidy_toolchain` from the repository.
# - Defaults:
#   - Missing, drifted, or malformed toolchain evidence fails closed.
#

"""Validate the exact LLVM development kit used by Malbolge clang-tidy."""

from __future__ import annotations

import argparse
from contextlib import suppress
from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
from pathlib import PureWindowsPath
import platform
from stat import S_ISREG
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
from typing import Final
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
from typing import override

if TYPE_CHECKING:
    from typing import BinaryIO
    from typing import TextIO

if __package__ in {None, ""}:
    composition_root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(composition_root))


from scripts.repository_root import repository_root

ROOT: Final = repository_root(Path(__file__))
MANIFEST: Final = (
    ROOT
    / "src"
    / "tooling"
    / "native-analysis"
    / "contract"
    / "llvm-clang-tidy-toolchain.json"
)
SCHEMA_VERSION: Final = 2
MAX_MANIFEST_BYTES: Final = 1024 * 1024
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
ARCHIVE_HASH_CHUNK_BYTES: Final = 1024 * 1024
LLVM_VERSION: Final = "22.1.8"
RELEASE_TAG: Final = f"llvmorg-{LLVM_VERSION}"
WINDOWS_SYSTEM: Final = "windows"
LINUX_SYSTEM: Final = "linux"
WINDOWS_PLATFORM: Final = "windows-x86_64"
LINUX_PLATFORM: Final = "linux-x86_64"
PARENT_SEGMENT: Final = ".."
WINDOWS_SEPARATOR: Final = "\\"
WINDOWS_PLUGIN_STRATEGY: Final = "project-host-registry-bridge-v1"
LINUX_PLUGIN_STRATEGY: Final = "upstream-host-loadable-module-v1"
REGISTRY_BRIDGE_EXPORT: Final = "malbolge_tidy_register_node"
PLUGIN_CHECKS: Final = (
    "malbolge-abi-bit-field",
    "malbolge-abi-packed-layout",
    "malbolge-abi-pragma-pack",
    "malbolge-abi-over-alignment",
    "malbolge-abi-type-surface",
)
SHA256_HEX_LENGTH: Final = 64
LOWER_HEX: Final = frozenset("0123456789abcdef")
TOP_LEVEL_KEYS: Final = frozenset({
    "schema_version",
    "llvm_version",
    "release_tag",
    "runtime_root",
    "development_root",
    "plugin_output_root",
    "plugin_checks",
    "platforms",
})
PLATFORM_KEYS: Final = frozenset({
    "development_provider",
    "development_assets",
    "required_runtime_files",
    "required_development_files",
    "plugin_strategy",
    "registry_bridge_export",
    "clang",
    "clang_cl",
    "clang_tidy",
    "llvm_readobj",
    "plugin_host_root",
    "plugin_host",
    "plugin_library",
})
ASSET_KEYS: Final = frozenset({"name", "size_bytes", "sha256"})
PLUGIN_HOST_RUNTIME: Final = "runtime"
PLUGIN_HOST_OUTPUT: Final = "output"
PLUGIN_HOST_ROOTS: Final = frozenset({PLUGIN_HOST_RUNTIME, PLUGIN_HOST_OUTPUT})


class ToolchainError(RuntimeError):
    """Tracked LLVM development identity is malformed or unavailable."""


@dataclass(frozen=True, slots=True)
class DevelopmentAsset:
    """One exact immutable development-package byte identity."""

    name: str
    sha256: str
    size_bytes: int


@dataclass(frozen=True, slots=True)
class ToolchainIdentity:
    """Validated immutable LLVM/clang-tidy development identity."""

    asset_name: str
    asset_sha256: str
    asset_size_bytes: int
    development_assets: tuple[DevelopmentAsset, ...]
    development_provider: str
    development_root: Path
    llvm_version: str
    platform_id: str
    plugin_checks: tuple[str, ...]
    plugin_host_path: Path
    plugin_library_path: Path
    plugin_output_root: Path
    plugin_strategy: str
    registry_bridge_export: str | None
    release_tag: str
    required_development_files: tuple[Path, ...]
    required_runtime_files: tuple[Path, ...]
    runtime_clang: Path
    runtime_clang_cl: Path
    runtime_clang_tidy: Path
    runtime_llvm_readobj: Path | None
    runtime_root: Path

    @property
    def windows_plugin_strategy(self) -> str:
        """Legacy Windows strategy accessor retained for existing callers."""
        return self.plugin_strategy

    @property
    def clang(self) -> Path:
        """Pinned platform Clang frontend executable."""
        return self.runtime_clang

    @property
    def clang_cl(self) -> Path:
        """Pinned compiler executable used by the platform build."""
        return self.runtime_clang_cl

    @property
    def clang_tidy(self) -> Path:
        """Upstream pinned clang-tidy executable."""
        return self.runtime_clang_tidy

    @property
    def plugin_host(self) -> Path:
        """Canonical clang-tidy process used to load the project plugin."""
        return self.plugin_host_path

    @property
    def plugin_library(self) -> Path:
        """Canonical Malbolge clang-tidy plugin path."""
        return self.plugin_library_path

    @property
    def llvm_readobj(self) -> Path:
        """Pinned COFF inspection executable for the Windows plugin strategy."""
        if self.runtime_llvm_readobj is None:
            _fail("LLVM readobj is unavailable for this platform")
        return self.runtime_llvm_readobj


def _fail(message: str) -> Never:
    raise ToolchainError(message)


def _host_error_detail(error: Exception) -> str:
    """Use native host diagnostics without foreign exception formatter hooks.

    Returns:
        Trusted built-in exception text or the foreign exception type name.

    """
    if type(error) in {
        ToolchainError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        FileNotFoundError,
        PermissionError,
        FileExistsError,
        IsADirectoryError,
        NotADirectoryError,
        UnicodeDecodeError,
        json.JSONDecodeError,
    }:
        return str(error)
    return type(error).__name__


def _reject_duplicate_pairs(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    document: dict[str, object] = {}
    for key, value in pairs:
        if key in document:
            _fail(f"duplicate clang-tidy toolchain JSON key: {key}")
        document[key] = value
    return document


def _mapping(value: object, label: str) -> dict[str, object]:
    if not isinstance(value, dict):
        _fail(f"{label} must be an object")
    return cast("dict[str, object]", value)


def _regular_source_identity(
    status: object,
    label: str,
) -> tuple[int, int, int, int, int]:
    """Admit regular source evidence and capture file mutation identity.

    Returns:
        Device, inode, size, mtime and ctime of the regular file.

    """
    if type(status) is not os.stat_result:
        _fail(f"invalid {label} stat receipt")
    native = status
    if not S_ISREG(native.st_mode):
        _fail(f"{label} must be a regular file")
    return (
        native.st_dev,
        native.st_ino,
        native.st_size,
        native.st_mtime_ns,
        native.st_ctime_ns,
    )


def _reject_source_redirect(path: Path, label: str) -> None:
    """Require native symlink and junction decisions for evidence paths."""
    for name, probe in (
        ("symlink", path.is_symlink),
        ("junction", path.is_junction),
    ):
        redirect = probe()
        if type(redirect) is not bool:
            _fail(f"invalid {label} {name} receipt")
        if redirect:
            _fail(f"{label} path must not redirect")


def _check_source_parents(path: Path, label: str) -> None:
    """Reject alias directories rather than borrowing external evidence."""
    for parent in path.parents:
        _reject_source_redirect(parent, label)


def _opened_binary_stream(descriptor: int, label: str) -> io.BufferedReader:
    """Transfer an admitted descriptor only to a native buffered reader.

    Returns:
        The native source stream, responsible for closing its descriptor.

    Raises:
        ToolchainError: The OS wrapper failed or returned foreign evidence.

    """
    try:
        stream = os.fdopen(descriptor, "rb")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        # fdopen did not transfer ownership of the source descriptor.
        with suppress(OSError):
            os.close(descriptor)
        message = f"cannot read {label}: {_host_error_detail(error)}"
        raise ToolchainError(message) from error
    if type(stream) is not io.BufferedReader:
        with suppress(OSError):
            os.close(descriptor)
        _fail(f"invalid {label} stream wrapper receipt")
    return stream


def _open_regular_source(
    path: Path,
    label: str,
) -> tuple[BinaryIO, os.stat_result]:
    """Admit one physical source and open the exact no-follow descriptor.

    Returns:
        Open binary stream and admission metadata, owned by the caller.

    """
    _check_source_parents(path, label)
    admitted = path.lstat()
    expected = _regular_source_identity(admitted, label)
    _reject_source_redirect(path, label)
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if type(descriptor) is not int or descriptor < 0:
        _fail(f"invalid {label} open descriptor receipt")
    stream = _opened_binary_stream(descriptor, label)
    _require_opened_identity(stream, expected, label)
    return stream, admitted


def _require_opened_identity(
    stream: BinaryIO, expected: tuple[int, int, int, int, int], label: str
) -> None:
    try:
        opened = _regular_source_identity(os.fstat(stream.fileno()), label)
        if opened != expected:
            _fail(f"{label} changed before read")
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        with suppress(OSError):
            stream.close()
        if isinstance(error, ToolchainError):
            raise
        message = f"cannot read {label}: {_host_error_detail(error)}"
        raise ToolchainError(message) from error


def _check_source_after_read(
    stream: BinaryIO,
    path: Path,
    admitted: os.stat_result,
    *,
    label: str,
) -> None:
    """Reject replacement, mutation, or path redirect before admission."""
    expected = _regular_source_identity(admitted, label)
    opened = _regular_source_identity(os.fstat(stream.fileno()), label)
    named = _regular_source_identity(path.lstat(), label)
    if expected != opened or expected != named:
        _fail(f"{label} changed during read")
    _check_source_parents(path, label)


def _read_native_bytes(stream: BinaryIO, size: int, label: str) -> bytes:
    """Reject untrusted byte receipts before using their length or contents.

    Returns:
        Exact native source bytes.

    """
    raw = stream.read(size)
    if type(raw) is not bytes:
        _fail(f"invalid {label} read bytes receipt")
    return raw


def _read_manifest_bytes(path: Path) -> bytes:
    """Read only bounded regular toolchain JSON with stable source identity.

    Returns:
        Complete UTF-8-compatible bytes.

    """
    label = "clang-tidy toolchain manifest"
    stream, admitted = _open_regular_source(path, label)
    with stream:
        if admitted.st_size > MAX_MANIFEST_BYTES:
            _fail(f"{label} exceeds byte limit")
        raw = _read_native_bytes(stream, MAX_MANIFEST_BYTES + 1, label)
        if len(raw) != admitted.st_size:
            _fail(f"{label} changed during read or exceeds byte limit")
        _check_source_after_read(stream, path, admitted, label=label)
    return raw


def _same_native_json(actual: object, expected: object) -> bool:
    """Compare complete decoded JSON trees without foreign equality hooks.

    Returns:
        Whether the exact native types and values agree recursively.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    return _same_native_json_value(actual, expected, kind)


def _same_native_json_value(
    actual: object, expected: object, kind: type[object]
) -> bool:
    if kind is dict:
        return _same_native_json_mapping(
            cast("dict[object, object]", actual),
            cast("dict[object, object]", expected),
        )
    if kind is list:
        observed = cast("list[object]", actual)
        source = cast("list[object]", expected)
        return len(observed) == len(source) and all(
            map(_same_native_json, observed, source, strict=True)
        )
    return (
        any(kind is scalar for scalar in (bool, int, float, str, type(None)))
        and actual == expected
    )


def _same_native_json_mapping(
    observed: dict[object, object], source: dict[object, object]
) -> bool:
    # Require native keys before lookup to avoid colliding foreign __eq__.
    if any(type(key) is not str for key in observed):
        return False
    return len(observed) == len(source) and all(
        key in observed and _same_native_json(observed[key], value)
        for key, value in source.items()
    )


def _document(path: Path) -> dict[str, object]:
    label = "clang-tidy toolchain manifest"
    try:
        raw = _read_manifest_bytes(path)
        source_text = raw.decode("utf-8")
        parsed = _decode_native_json(source_text)
    except ToolchainError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = f"cannot read {label}: {_host_error_detail(error)}"
        raise ToolchainError(message) from error
    return _mapping(parsed, label)


def _decode_native_json(source_text: str) -> object:
    # Capture the provider before invocation: an injected decoder may
    # restore json.loads during the call to conceal a fabricated receipt.
    decoder = json.loads
    parsed = cast(
        "object",
        decoder(source_text, object_pairs_hook=_reject_duplicate_pairs),
    )
    # json.loads still delegates through the mutable public JSONDecoder.
    # Independently decode through the import-bound class on every call,
    # even when both public providers or their restoration are substituted.
    original = cast(
        "object",
        _NATIVE_JSON_DECODER(object_pairs_hook=_reject_duplicate_pairs).decode(
            source_text
        ),
    )
    if not _same_native_json(parsed, original):
        _fail("clang-tidy toolchain JSON decoder provider differs from source")
    # Keep only source-owned values, not an adapter's mutable aliases.
    return original


def _exact_keys(
    document: dict[str, object],
    expected: frozenset[str],
    label: str,
) -> None:
    observed = frozenset(document)
    if observed == expected:
        return
    missing = sorted(expected - observed)
    unknown = sorted(observed - expected)
    detail: list[str] = []
    if missing:
        detail.append("missing " + ", ".join(missing))
    if unknown:
        detail.append("unknown " + ", ".join(unknown))
    _fail(f"{label} keys are not closed: {"; ".join(detail)}")


def _string(document: dict[str, object], key: str, label: str) -> str:
    value = document.get(key)
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be a nonempty string")
    return value


def _optional_string(
    document: dict[str, object],
    key: str,
    label: str,
) -> str | None:
    value = document.get(key)
    if value is None:
        return None
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be null or a nonempty string")
    return value


def _positive_int(document: dict[str, object], key: str, label: str) -> int:
    value = document.get(key)
    if type(value) is not int or value <= 0:
        _fail(f"{label}.{key} must be a positive integer")
    return value


def _repository_path(value: str, label: str) -> Path:
    native = Path(value)
    windows = PureWindowsPath(value)
    native_escape = native.is_absolute() or PARENT_SEGMENT in native.parts
    windows_escape = bool(
        windows.drive or windows.root or PARENT_SEGMENT in windows.parts
    )
    if native_escape or windows_escape:
        _fail(f"{label} must stay within the repository")
    if WINDOWS_SEPARATOR in value:
        _fail(f"{label} must use forward slashes")
    return native


def _string_list(value: object, label: str) -> tuple[str, ...]:
    if not isinstance(value, list) or not value:
        _fail(f"{label} must be a nonempty list")
    items = cast("list[object]", value)
    if not all(isinstance(item, str) and item for item in items):
        _fail(f"{label} entries must be nonempty strings")
    result = tuple(cast("list[str]", items))
    if len(set(result)) != len(result):
        _fail(f"{label} must not contain duplicates")
    return result


def _relative_files(value: object, label: str) -> tuple[Path, ...]:
    return tuple(
        _repository_path(item, f"{label}[{index}]")
        for index, item in enumerate(_string_list(value, label))
    )


def _sha256(value: object, label: str) -> str:
    digest = "".join(_string_list(value, f"{label}.sha256"))
    if len(digest) != SHA256_HEX_LENGTH or any(
        character not in LOWER_HEX for character in digest
    ):
        _fail(f"{label}.sha256 must be lowercase SHA-256")
    return digest


def host_platform_id(
    *,
    system: str | None = None,
    machine: str | None = None,
) -> str:
    """Normalize the host identity used by this toolchain contract.

    Returns:
        Stable host platform identifier for manifest comparison.

    """
    observed_system = (system or platform.system()).strip().lower()
    observed_machine = (machine or platform.machine()).strip().lower()
    is_x86_64 = observed_machine in {"amd64", "x86_64"}
    if is_x86_64 and observed_system == WINDOWS_SYSTEM:
        return WINDOWS_PLATFORM
    if is_x86_64 and observed_system == LINUX_SYSTEM:
        return LINUX_PLATFORM
    return f"{observed_system or "unknown"}-{observed_machine or "unknown"}"


def _review_common_contract(document: dict[str, object]) -> None:
    if document.get("schema_version") != SCHEMA_VERSION:
        _fail("unsupported clang-tidy toolchain manifest schema")
    expected = (
        (
            "llvm_version",
            _string(document, "llvm_version", "toolchain"),
            LLVM_VERSION,
        ),
        (
            "release_tag",
            _string(document, "release_tag", "toolchain"),
            RELEASE_TAG,
        ),
    )
    for label, observed, required in expected:
        if observed != required:
            _fail(f"toolchain {label} must be {required}")
    checks = _string_list(document.get("plugin_checks"), "plugin_checks")
    if checks != PLUGIN_CHECKS:
        _fail("toolchain plugin_checks must match the reviewed v1 plugin set")


def _manifest_root(
    document: dict[str, object],
    key: str,
    root: Path,
) -> Path:
    relative = _repository_path(
        _string(document, key, "toolchain"),
        f"toolchain.{key}",
    )
    return root / relative


def _development_assets(value: object) -> tuple[DevelopmentAsset, ...]:
    if not isinstance(value, list) or not value:
        _fail("development_assets must be a nonempty list")
    assets: list[DevelopmentAsset] = []
    for index, item in enumerate(cast("list[object]", value)):
        label = f"development_assets[{index}]"
        asset = _mapping(item, label)
        _exact_keys(asset, ASSET_KEYS, label)
        assets.append(
            DevelopmentAsset(
                name=_string(asset, "name", label),
                sha256=_sha256(asset.get("sha256"), label),
                size_bytes=_positive_int(asset, "size_bytes", label),
            )
        )
    names = tuple(asset.name for asset in assets)
    if len(set(names)) != len(names):
        _fail("development_assets names must be unique")
    return tuple(assets)


def _selected_platform(
    document: dict[str, object],
    platform_id: str,
) -> dict[str, object]:
    platforms = _mapping(document.get("platforms"), "toolchain.platforms")
    entry = platforms.get(platform_id)
    if entry is None:
        _fail(f"unsupported clang-tidy toolchain platform: {platform_id}")
    selected = _mapping(entry, f"toolchain.platforms.{platform_id}")
    _exact_keys(selected, PLATFORM_KEYS, f"platform {platform_id}")
    return selected


def _runtime_path(
    entry: dict[str, object],
    key: str,
    runtime_root: Path,
) -> Path:
    relative = _repository_path(
        _string(entry, key, "platform"),
        f"platform.{key}",
    )
    return runtime_root / relative


def _optional_runtime_path(
    entry: dict[str, object],
    key: str,
    runtime_root: Path,
) -> Path | None:
    value = _optional_string(entry, key, "platform")
    if value is None:
        return None
    return runtime_root / _repository_path(value, f"platform.{key}")


def _plugin_host_path(
    entry: dict[str, object],
    runtime_root: Path,
    output_root: Path,
) -> Path:
    root_kind = _string(entry, "plugin_host_root", "platform")
    if root_kind not in PLUGIN_HOST_ROOTS:
        _fail("platform.plugin_host_root must be runtime or output")
    base = runtime_root if root_kind == PLUGIN_HOST_RUNTIME else output_root
    relative = _repository_path(
        _string(entry, "plugin_host", "platform"),
        "platform.plugin_host",
    )
    return base / relative


def load_identity(
    manifest: Path = MANIFEST,
    *,
    root: Path = ROOT,
    platform_id: str = WINDOWS_PLATFORM,
) -> ToolchainIdentity:
    """Load one close-validated clang-tidy platform identity.

    Returns:
        Immutable normalized identity rooted below ``root``.

    """
    document = _document(manifest)
    _exact_keys(document, TOP_LEVEL_KEYS, "clang-tidy toolchain manifest")
    _review_common_contract(document)
    entry = _selected_platform(document, platform_id)
    runtime_root = _manifest_root(document, "runtime_root", root)
    output_root = _manifest_root(document, "plugin_output_root", root)
    assets = _development_assets(entry.get("development_assets"))
    strategy = _string(entry, "plugin_strategy", "platform")
    if platform_id == WINDOWS_PLATFORM and strategy != WINDOWS_PLUGIN_STRATEGY:
        _fail(f"toolchain Windows strategy must be {WINDOWS_PLUGIN_STRATEGY}")
    if platform_id == LINUX_PLATFORM and strategy != LINUX_PLUGIN_STRATEGY:
        _fail(f"toolchain Linux strategy must be {LINUX_PLUGIN_STRATEGY}")
    bridge = _optional_string(entry, "registry_bridge_export", "platform")
    if platform_id == WINDOWS_PLATFORM and bridge != REGISTRY_BRIDGE_EXPORT:
        _fail(f"toolchain registry bridge must be {REGISTRY_BRIDGE_EXPORT}")
    if platform_id == LINUX_PLATFORM and bridge is not None:
        _fail("toolchain Linux registry bridge must be null")
    primary_asset = assets[0]
    return ToolchainIdentity(
        asset_name=primary_asset.name,
        asset_sha256=primary_asset.sha256,
        asset_size_bytes=primary_asset.size_bytes,
        development_assets=assets,
        development_provider=_string(entry, "development_provider", "platform"),
        development_root=_manifest_root(document, "development_root", root),
        llvm_version=LLVM_VERSION,
        platform_id=platform_id,
        plugin_checks=PLUGIN_CHECKS,
        plugin_host_path=_plugin_host_path(entry, runtime_root, output_root),
        plugin_library_path=output_root
        / _repository_path(
            _string(entry, "plugin_library", "platform"),
            "platform.plugin_library",
        ),
        plugin_output_root=output_root,
        plugin_strategy=strategy,
        registry_bridge_export=bridge,
        release_tag=RELEASE_TAG,
        required_development_files=_relative_files(
            entry.get("required_development_files"),
            "required_development_files",
        ),
        required_runtime_files=_relative_files(
            entry.get("required_runtime_files"),
            "required_runtime_files",
        ),
        runtime_clang=_runtime_path(entry, "clang", runtime_root),
        runtime_clang_cl=_runtime_path(entry, "clang_cl", runtime_root),
        runtime_clang_tidy=_runtime_path(entry, "clang_tidy", runtime_root),
        runtime_llvm_readobj=_optional_runtime_path(
            entry,
            "llvm_readobj",
            runtime_root,
        ),
        runtime_root=runtime_root,
    )


def _native_version_receipt(completed: object, argv: list[str]) -> bool:
    """Admit only native subprocess identity, exit, and decoded text evidence.

    Returns:
        Whether the process receipt is fully native.

    """
    if type(completed) is not sp.CompletedProcess:
        return False
    native = cast("sp.CompletedProcess[object]", completed)
    command = cast("object", native.args)
    if type(command) is not list:
        return False
    native_command = cast("list[object]", command)
    return (
        len(native_command) == len(argv)
        and all(type(part) is str for part in native_command)
        and native_command == argv
        and type(native.returncode) is int
        and type(native.stdout) is str
        and type(native.stderr) is str
    )


def _tool_output(path: Path) -> str:
    argv = [str(path), "--version"]
    try:
        # jig-ignore-next-line: indivisible reviewed Ruff rule identifier
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            argv.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
            timeout=15,
        )
    except (
        sp.TimeoutExpired,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        message = f"failed to execute LLVM version query {path}: "
        raise ToolchainError(message + _host_error_detail(error)) from error
    if not _native_version_receipt(completed, argv):
        _fail(f"invalid LLVM version query process receipt: {path}")
    if completed.returncode != 0:
        _fail(f"LLVM version query failed: {path}")
    return completed.stdout + chr(10) + completed.stderr


def _required_file_evidence(path: Path, label: str) -> bool:
    """Inspect native required-file state without coercing host receipts.

    Returns:
        Whether the required file is present and physically admitted.

    """
    present = path.is_file()
    if type(present) is not bool:
        _fail(f"invalid {label} file status receipt")
    if present:
        _check_source_parents(path, label)
        _reject_source_redirect(path, label)
        _ = _regular_source_identity(path.lstat(), label)
    return present


def _native_required_file(path: Path, label: str) -> bool:
    """Wrap required-file host faults without calling foreign formatters.

    Returns:
        Whether the required file is present and physically admitted.

    Raises:
        ToolchainError: Host evidence is redirected, malformed, or unreadable.

    """
    try:
        return _required_file_evidence(path, label)
    except ToolchainError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = f"cannot inspect {label}: {_host_error_detail(error)}"
        raise ToolchainError(message) from error


def _require_files(root: Path, files: tuple[Path, ...], label: str) -> None:
    missing = [
        str(path)
        for path in files
        if not _native_required_file(root / path, label)
    ]
    if missing:
        _fail(f"{label} is missing required files: {", ".join(missing)}")


def validate_installation(
    identity: ToolchainIdentity,
    *,
    observed_platform: str | None = None,
) -> None:
    """Require exact runtime and development files for one host."""
    current_platform = observed_platform or host_platform_id()
    if current_platform != identity.platform_id:
        message = f"toolchain targets {identity.platform_id}; host is "
        _fail(message + current_platform)
    _require_files(
        identity.runtime_root,
        identity.required_runtime_files,
        "LLVM runtime",
    )
    _require_files(
        identity.development_root,
        identity.required_development_files,
        "LLVM development kit",
    )
    clang_version = f"clang version {identity.llvm_version}"
    if clang_version not in _tool_output(identity.clang):
        _fail(f"Clang must report version {identity.llvm_version}")
    if f"LLVM version {identity.llvm_version}" not in _tool_output(
        identity.clang_tidy
    ):
        _fail(f"clang-tidy must report LLVM version {identity.llvm_version}")


def _hash_archive(path: Path, required_size: int) -> str:
    """Compute a stable archive digest without retaining all archive bytes.

    Returns:
        Complete SHA-256 digest of an unchanged file.

    """
    label = "LLVM development archive"
    stream, admitted = _open_regular_source(path, label)
    with stream:
        size = admitted.st_size
        if size != required_size:
            prefix = f"{label} size mismatch: expected "
            _fail(f"{prefix}{required_size}; observed {size}")
        digest = hashlib.sha256()
        consumed = 0
        while chunk := _read_native_bytes(
            stream, ARCHIVE_HASH_CHUNK_BYTES, label
        ):
            consumed += len(chunk)
            if consumed > size:
                _fail(f"{label} changed during read")
            digest.update(chunk)
        if consumed != size:
            _fail(f"{label} changed during read")
        _check_source_after_read(stream, path, admitted, label=label)
    return digest.hexdigest()


def verify_archive(path: Path, identity: ToolchainIdentity) -> None:
    """Hash only an unchanged, physically admitted development archive.

    Raises:
        ToolchainError: Source evidence is malformed, unavailable, or drifted.

    """
    label = "LLVM development archive"
    try:
        observed = _hash_archive(path, identity.asset_size_bytes)
    except ToolchainError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = f"cannot read {label}: {_host_error_detail(error)}"
        raise ToolchainError(message) from error
    if observed != identity.asset_sha256:
        prefix = f"{label} SHA-256 mismatch: expected "
        _fail(f"{prefix}{identity.asset_sha256}; observed {observed}")


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Admit only a complete native text write followed by a successful flush.

    Returns:
        Whether the entire CLI record was written and flushed.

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


class _ToolchainArgumentParser(argparse.ArgumentParser):
    """Apply the CLI delivery contract to argparse help and diagnostics."""

    @override
    def _print_message(self, message: str, file: object = None) -> None:
        if not message:
            return
        stream = sys.stderr if file is None else file
        if not _write_cli_record(cast("TextIO", stream), message):
            _fail("clang-tidy toolchain argument output write or flush failed")


def _arguments(argv: list[str] | None) -> Path | None:
    parser = _ToolchainArgumentParser(
        description="Validate the pinned clang-tidy development toolchain.",
    )
    _ = parser.add_argument(
        "--archive",
        type=Path,
        help="also verify one explicitly supplied LLVM development archive",
    )
    namespace = parser.parse_args(argv)
    value = vars(namespace).get("archive")
    return value if isinstance(value, Path) else None


def _verified_installation_message(argv: list[str] | None) -> str:
    """Verify the selected toolchain and build the deterministic status record.

    Returns:
        CLI readiness record for fully validated installation evidence.

    """
    archive = _arguments(argv)
    identity = load_identity()
    validate_installation(identity)
    if archive is not None:
        verify_archive(archive, identity)
    return (
        "clang-tidy development toolchain ready: LLVM "
        f"{identity.llvm_version} ({identity.platform_id})\n"
    )


def main(argv: list[str] | None = None) -> int:
    """Validate local clang-tidy development evidence.

    Returns:
        Process status for local identity and optional archive validation.

    """
    try:
        message = _verified_installation_message(argv)
        if not _write_cli_record(sys.stdout, message):
            _fail("clang-tidy toolchain output write or flush failed")
    except ToolchainError as error:
        diagnostic = f"error: {_host_error_detail(error)}\n"
        _ = _write_cli_record(sys.stderr, diagnostic)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
