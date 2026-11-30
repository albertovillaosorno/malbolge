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
#   - Provision the repository-local Python validation environment.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Provision the repository-local Python validation environment."""

from __future__ import annotations

from compression import zstd
from contextlib import suppress
from dataclasses import dataclass
import hashlib
import http.client
import io
import json
import lzma
import ntpath
import os
from pathlib import Path
from pathlib import PureWindowsPath
import platform
import stat
import string

# jig-ignore-next-line: indivisible reviewed identifier
import subprocess  # ruff: ignore[suspicious-subprocess-import] - fixed repository-local argv.
import sys
import tarfile
import tempfile
from typing import BinaryIO
from typing import Final
from typing import Never
from typing import Protocol
from typing import TYPE_CHECKING
from typing import cast
import urllib.request
import venv
import zipfile
import zlib

from scripts.repository_root import repository_root

if TYPE_CHECKING:
    from types import TracebackType

ROOT: Final = repository_root(Path(__file__))
PYTHON_VERSION: Final = (3, 14, 7)
BOOTSTRAP_ROOT: Final = (
    ROOT / "src/automation/repository/composition/scripts/bootstrap"
)
REQUIREMENTS: Final = BOOTSTRAP_ROOT / "python-validation-requirements.txt"
UV_MANIFEST: Final = BOOTSTRAP_ROOT / "uv-toolchain.json"
WINDOWS_OS_NAME: Final = "nt"
POSIX_OS_NAME: Final = "posix"
WINDOWS: Final = os.name == WINDOWS_OS_NAME
SYSTEM_NAMES: Final = {
    "darwin": "macos",
    "linux": "linux",
    "windows": "windows",
}
MACHINE_NAMES: Final = {
    "aarch64": "aarch64",
    "amd64": "x86_64",
    "arm64": "aarch64",
    "x86_64": "x86_64",
}
SHA256_HEX_LENGTH: Final = 64
LOWER_HEX_DIGITS: Final = frozenset("0123456789abcdef")
PARENT_SEGMENT: Final = ".."
PATH_SEPARATORS: Final = frozenset(("/", "\\"))
UV_RELEASE_BASE: Final = "https://github.com/astral-sh/uv/releases/download/"
UV_SCHEMA_VERSION: Final = 1
MAX_UV_MANIFEST_BYTES: Final = 1_048_576
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
MAX_UV_ARCHIVE_BYTES: Final = 128 * 1024 * 1024
MAX_UV_BINARY_BYTES: Final = 128 * 1024 * 1024
MAX_UV_ARCHIVE_MEMBERS: Final = 4096
MAX_JIG_TOOL_BINARY_BYTES: Final = 256 * 1024 * 1024
UV_BINARY_MODE: Final = 0o755
UV_PUBLICATION_LINK_COUNT: Final = 2
JIG_BINARY_MODE: Final = 0o755
BINARY_READ_MODE: Final = "rb"
NATIVE_STREAM_ERROR: Final = (
    "bootstrap requires native buffered binary stream on owned descriptor"
)
URL_SUFFIX_MARKERS: Final = frozenset(("?", "#"))
URL_UNRESERVED_CHARACTERS: Final = frozenset(
    string.ascii_letters + string.digits + "-._~"
)
BASEDPYRIGHT_TOOL_ID: Final = "basedpyright"
PYTEST_TOOL_ID: Final = "pytest"
JIG_FAST_VERSION_TOOL_IDS: Final = frozenset((
    BASEDPYRIGHT_TOOL_ID,
    PYTEST_TOOL_ID,
))
SHELL_UNSAFE_VERSION_CHARACTERS: Final = frozenset(("'", "\n", "\r"))
VERSION_PROBE_ARGUMENTS: Final = ("--version",)


@dataclass(frozen=True, slots=True)
class UvArtifact:
    """One pinned standalone uv release artifact."""

    asset: str
    base_url: str
    member: str
    platform_id: str
    sha256: str
    version: str


@dataclass(frozen=True, slots=True)
class ValidationEnvironmentLayout:
    """Paths for one platform-specific repository validation environment."""

    environment: Path
    expected_tools: tuple[tuple[str, str], ...]
    pytest: Path
    pytest_launcher: Path
    python: Path
    python_launcher: Path
    scripts: Path


class ProvisionError(RuntimeError):
    """Deterministic local Python provisioning failure."""


def _native_error_name(error: BaseException) -> str:
    """Read the real class name without foreign metaclass hooks.

    Returns:
        Native exception class name.

    """
    return cast(
        "str",
        type.__getattribute__(  # ruff: ignore[unnecessary-dunder-call]
            type(error), "__name__"
        ),
    )


def uv_platform_id(
    *,
    system: str | None = None,
    machine: str | None = None,
) -> str:
    """Return the normalized platform key used by the uv manifest.

    Returns:
        Supported operating-system and architecture identity.

    """
    observed_system = (system or platform.system()).strip().lower()
    observed_machine = (machine or platform.machine()).strip().lower()
    operating_system = SYSTEM_NAMES.get(observed_system)
    architecture = MACHINE_NAMES.get(observed_machine)
    if operating_system is None or architecture is None:
        _fail(
            "".join((
                "unsupported uv bootstrap platform: ",
                f"{observed_system}-{observed_machine}",
            ))
        )
    return f"{operating_system}-{architecture}"


def _required_string(
    document: dict[str, object],
    key: str,
    label: str,
) -> str:
    value = document.get(key)
    if not isinstance(value, str) or not value:
        _fail(f"{label}.{key} must be a nonempty string")
    return value


def _required_path_segment(
    document: dict[str, object],
    key: str,
    label: str,
) -> str:
    value = _required_string(document, key, label)
    windows_path = PureWindowsPath(value)
    reserved = value in {".", PARENT_SEGMENT}
    has_separator = any(separator in value for separator in PATH_SEPARATORS)
    windows_invalid = bool(windows_path.drive or windows_path.root)
    windows_invalid = windows_invalid or ntpath.isreserved(value)
    # Release URL segments must not carry delimiters, escapes, or bidi text.
    safe_url_segment = all(
        character in URL_UNRESERVED_CHARACTERS for character in value
    )
    unsafe_path = reserved or has_separator or windows_invalid
    if unsafe_path or not safe_url_segment:
        _fail(f"{label}.{key} must be one repository-local path segment")
    return value


def _required_url_asset(
    document: dict[str, object],
    platform_id: str,
) -> str:
    value = _required_string(document, "asset", platform_id)
    if any(marker in value for marker in URL_SUFFIX_MARKERS):
        _fail(f"{platform_id}.asset must be one URL path segment")
    return _required_path_segment(document, "asset", platform_id)


def _reject_duplicate_pairs(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    document: dict[str, object] = {}
    for key, value in pairs:
        if key in document:
            _fail(f"duplicate uv manifest JSON key: {key}")
        document[key] = value
    return document


def _uv_manifest_redirect(path: Path, *, label: str) -> bool:
    """Require native link-status observations for a manifest path component.

    Returns:
        Whether the path component is a symlink or junction.

    """
    symlink = path.is_symlink()
    junction = path.is_junction()
    if type(symlink) is not bool or type(junction) is not bool:
        _fail(f"uv toolchain manifest {label} redirect status must be native")
    return symlink or junction


def _reject_uv_parent_redirects(path: Path) -> None:
    for parent in path.parents:
        redirected = _uv_manifest_redirect(parent, label="parent")
        status = parent.lstat()
        if (
            type(status) is not os.stat_result
            or type(status.st_mode) is not int
        ):
            _fail("uv toolchain manifest parent requires native file status")
        if redirected or not stat.S_ISDIR(status.st_mode):
            _fail("uv toolchain manifest parent path must not redirect")


def _uv_manifest_identity(status: os.stat_result) -> tuple[int, ...]:
    """Admit only a bounded physical uv manifest.

    Returns:
        File device/inode, length, and modification metadata.

    """
    if type(status) is not os.stat_result or any(
        type(field) is not int
        for field in (
            status.st_mode,
            status.st_nlink,
            status.st_dev,
            status.st_ino,
            status.st_size,
            status.st_mtime_ns,
            status.st_ctime_ns,
        )
    ):
        _fail("uv toolchain manifest requires native file status")
    if not stat.S_ISREG(status.st_mode):
        _fail("uv toolchain manifest must be a regular file")
    if status.st_nlink != 1:
        _fail("uv toolchain manifest must be single-link")
    if status.st_size < 0 or status.st_size > MAX_UV_MANIFEST_BYTES:
        _fail("uv toolchain manifest exceeds byte limit")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _read_open_uv_manifest(
    stream: BinaryIO,
    path: Path,
    expected: tuple[int, ...],
) -> bytes:
    if _uv_manifest_identity(os.fstat(stream.fileno())) != expected:
        _fail("uv toolchain manifest changed before read")
    content = stream.read(MAX_UV_MANIFEST_BYTES + 1)
    if type(content) is not bytes:
        _fail("uv toolchain manifest stream must return native bytes")
    if (
        len(content) != expected[2]
        or _uv_manifest_identity(os.fstat(stream.fileno())) != expected
        or _uv_manifest_identity(path.lstat()) != expected
    ):
        _fail("uv toolchain manifest changed during read")
    return content


def _read_uv_manifest_bytes(path: Path) -> bytes:
    """Read bounded uv manifest bytes from the admitted, stable file.

    Returns:
        Exact verified physical manifest contents.

    """
    _reject_uv_parent_redirects(path)
    admitted = path.lstat()
    expected = _uv_manifest_identity(admitted)
    if _uv_manifest_redirect(path, label="leaf"):
        _fail("uv toolchain manifest path must not redirect")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    stream = _open_owned_binary_stream(descriptor)
    read_completed = False
    with stream:
        content = _read_open_uv_manifest(stream, path, expected)
        read_completed = True
    if not read_completed:
        _fail("uv toolchain manifest read was suppressed")
    _reject_uv_parent_redirects(path)
    return content


def _uv_same_native_json_mapping(
    observed: dict[object, object], source: dict[object, object]
) -> bool:
    # Native string keys must be confirmed before a colliding lookup.
    if any(type(key) is not str for key in observed):
        return False
    return len(observed) == len(source) and all(
        key in observed and _uv_same_native_json(observed[key], value)
        for key, value in source.items()
    )


def _uv_same_native_json_sequence(
    observed: list[object], source: list[object]
) -> bool:
    return len(observed) == len(source) and all(
        map(_uv_same_native_json, observed, source, strict=True)
    )


def _uv_same_native_json(actual: object, expected: object) -> bool:
    """Corroborate complete source JSON without foreign key equality hooks.

    Returns:
        Whether the values have identical native JSON types, structure, and
        content.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    if kind is dict:
        matches = _uv_same_native_json_mapping(
            cast("dict[object, object]", actual),
            cast("dict[object, object]", expected),
        )
    elif kind is list:
        matches = _uv_same_native_json_sequence(
            cast("list[object]", actual),
            cast("list[object]", expected),
        )
    else:
        native_scalar = any(
            kind is scalar for scalar in (bool, int, float, str, type(None))
        )
        matches = native_scalar and actual == expected
    return matches


def _decode_uv_manifest(source_text: str) -> object:
    # Bind the provider before invocation: an injected loader can restore
    # the public module entry mid-call and conceal fabricated evidence.
    decoder = json.loads
    parsed = cast(
        "object",
        decoder(source_text, object_pairs_hook=_reject_duplicate_pairs),
    )
    # The public json.loads delegates through mutable json.JSONDecoder.
    # Decode through the import-bound class even if public providers are
    # jointly replaced or restore their names while returning forged data.
    original = cast(
        "object",
        _NATIVE_JSON_DECODER(object_pairs_hook=_reject_duplicate_pairs).decode(
            source_text
        ),
    )
    if not _uv_same_native_json(parsed, original):
        _fail("uv JSON decoder provider differs from source")
    # Retain independently decoded source data, never a mutable alias.
    return original


def _uv_manifest_document(manifest_path: Path) -> dict[str, object]:
    try:
        source_text = _read_uv_manifest_bytes(manifest_path).decode("utf-8")
        parsed = _decode_uv_manifest(source_text)
    except ProvisionError:
        raise
    except (
        json.JSONDecodeError,
        OSError,
        ValueError,
        UnicodeDecodeError,
        RecursionError,
        TypeError,
        RuntimeError,
    ) as error:
        message = (
            f"cannot read uv toolchain manifest: {_native_error_name(error)}"
        )
        raise ProvisionError(message) from error
    if not isinstance(parsed, dict):
        _fail("uv toolchain manifest must be an object")
    return cast("dict[str, object]", parsed)


def _uv_artifact_document(
    document: dict[str, object],
    platform_id: str,
) -> dict[str, object]:
    artifacts = document.get("artifacts")
    if not isinstance(artifacts, dict):
        _fail("uv manifest.artifacts must be an object")
    artifact_value = cast("dict[str, object]", artifacts).get(platform_id)
    if not isinstance(artifact_value, dict):
        _fail(f"uv manifest has no artifact for {platform_id}")
    return cast("dict[str, object]", artifact_value)


def _validated_uv_sha256(
    artifact: dict[str, object],
    platform_id: str,
) -> str:
    value = artifact.get("sha256")
    if not isinstance(value, list) or not value:
        _fail(f"{platform_id}.sha256 must be a nonempty chunk list")
    raw_chunks = cast("list[object]", value)
    if not all(isinstance(chunk, str) and chunk for chunk in raw_chunks):
        _fail(f"{platform_id}.sha256 chunks must be nonempty strings")
    chunks = cast("list[str]", raw_chunks)
    sha256 = "".join(chunks)
    if len(sha256) != SHA256_HEX_LENGTH or any(
        character not in LOWER_HEX_DIGITS for character in sha256
    ):
        _fail(f"{platform_id}.sha256 must be lowercase SHA-256")
    return sha256


def uv_artifact(
    platform_id: str,
    manifest_path: Path = UV_MANIFEST,
) -> UvArtifact:
    """Load one pinned uv artifact from the tracked manifest.

    Returns:
        Verified platform artifact identity and archive metadata.

    """
    document = _uv_manifest_document(manifest_path)
    schema_version = document.get("schema_version")
    if type(schema_version) is not int or schema_version != UV_SCHEMA_VERSION:
        _fail("unsupported uv toolchain manifest schema")
    version = _required_path_segment(document, "version", "uv manifest")
    base_url = _required_string(document, "base_url", "uv manifest")
    expected_base_url = f"{UV_RELEASE_BASE}{version}/"
    if base_url != expected_base_url:
        _fail("uv manifest.base_url must match the pinned release version")
    artifact = _uv_artifact_document(document, platform_id)
    return UvArtifact(
        asset=_required_url_asset(artifact, platform_id),
        base_url=base_url,
        member=_required_string(artifact, "member", platform_id),
        platform_id=platform_id,
        sha256=_validated_uv_sha256(artifact, platform_id),
        version=version,
    )


def uv_executable(
    artifact: UvArtifact,
    root: Path = ROOT,
) -> Path:
    """Resolve the repository-local executable path for one uv artifact.

    Returns:
        Exact repository-local standalone executable path.

    """
    suffix = ".exe" if artifact.platform_id.startswith("windows-") else ""
    return (
        root / ".dependencies" / "uv" / artifact.version / "bin" / f"uv{suffix}"
    )


def verify_uv_archive(data: bytes, expected_sha256: str) -> None:
    """Require native uv archive bytes with the exact tracked SHA-256."""
    if type(data) is not bytes:
        _fail("uv archive must contain native bytes")
    if len(data) > MAX_UV_ARCHIVE_BYTES:
        _fail("uv archive exceeds byte limit")
    observed = hashlib.sha256(data).hexdigest()
    if observed != expected_sha256:
        _fail(
            "".join((
                f"uv archive SHA-256 mismatch: expected {expected_sha256}; ",
                f"got {observed}",
            ))
        )


class _UvDownloadResponse(Protocol):
    """Readable response with potentially suppressing context exit."""

    def read(self, size: int, /) -> bytes: ...

    def __enter__(self) -> object: ...

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
        /,
    ) -> bool | None: ...


def _read_uv_download_response(response: _UvDownloadResponse) -> bytes:
    read_failures: list[Exception] = []
    read_completed = False
    with response:
        try:
            data = response.read(MAX_UV_ARCHIVE_BYTES + 1)
        except (
            OSError,
            http.client.HTTPException,
            ValueError,
            TypeError,
            RuntimeError,
        ) as error:
            read_failures.append(error)
            raise
        read_completed = True
    # A foreign response context may suppress its body's read failure.
    # Re-raise the original fault so the outer boundary keeps its cause.
    if read_failures:
        raise read_failures[0]
    if not read_completed:
        _fail("uv download response read was suppressed")
    return data


def _download_uv_archive(artifact: UvArtifact) -> bytes:
    url = f"{artifact.base_url}{artifact.asset}"
    # The manifest restricts this request to the official HTTPS release root.
    request = urllib.request.Request(  # ruff: ignore[suspicious-url-open-usage]
        url,
        headers={"User-Agent": "malbolge-bootstrap/1"},
    )
    try:
        response = cast(
            "_UvDownloadResponse",
            # The request URL was validated against the fixed release root.
            urllib.request.urlopen(  # ruff: ignore[suspicious-url-open-usage]
                request,
                timeout=120,
            ),
        )
        data = _read_uv_download_response(response)
    except ProvisionError:
        raise
    except (
        OSError,
        http.client.HTTPException,
        ValueError,
        TypeError,
        RuntimeError,
    ) as error:
        message = (
            f"cannot download pinned uv artifact: {_native_error_name(error)}"
        )
        raise ProvisionError(message) from error
    verify_uv_archive(data, artifact.sha256)
    return data


def _bounded_uv_member_bytes(content: bytes) -> bytes:
    """Require a physical-size bound on one extracted uv executable.

    Returns:
        The admitted extracted executable bytes.

    """
    if type(content) is not bytes:
        _fail("uv extracted member requires native bytes")
    if len(content) > MAX_UV_BINARY_BYTES:
        _fail("uv extracted member exceeds byte limit")
    return content


def _uv_zip_inventory(archive: zipfile.ZipFile) -> list[zipfile.ZipInfo]:
    # Inspect the parsed inventory owned by the opened archive. A
    # substitute infolist/getinfo method must not hide or redirect names.
    inventory = archive.filelist
    if type(inventory) is not list:
        _fail("uv zip archive requires native member inventory")
    if len(inventory) > MAX_UV_ARCHIVE_MEMBERS:
        _fail("uv archive exceeds member limit")
    if any(type(item) is not zipfile.ZipInfo for item in inventory):
        _fail("uv zip inventory requires native entry metadata")
    return inventory


def _select_uv_zip_member(
    archive: zipfile.ZipFile, member: str
) -> zipfile.ZipInfo:
    selected = [
        item for item in _uv_zip_inventory(archive) if item.filename == member
    ]
    if not selected:
        raise KeyError(member)
    if len(selected) != 1:
        _fail("duplicate uv zip member name")
    return selected[0]


def _admit_uv_zip_member(info: zipfile.ZipInfo) -> None:
    if (
        type(info) is not zipfile.ZipInfo
        or type(info.file_size) is not int
        or type(info.external_attr) is not int
    ):
        _fail("uv zip member requires native size and type metadata")
    unix_type = stat.S_IFMT(info.external_attr >> 16)
    dos_nonfile = bool(info.external_attr & 0x18)
    if info.is_dir() or dos_nonfile or unix_type not in {0, stat.S_IFREG}:
        _fail("uv zip member must be a regular file")
    if info.file_size < 0 or info.file_size > MAX_UV_BINARY_BYTES:
        _fail("uv extracted member exceeds byte limit")


def _read_uv_zip_member(
    archive: zipfile.ZipFile, info: zipfile.ZipInfo
) -> bytes:
    member_read = False
    stream = archive.open(info)
    with stream:
        content = _bounded_uv_member_bytes(stream.read(MAX_UV_BINARY_BYTES + 1))
        member_read = True
    if not member_read:
        _fail("uv zip member read was suppressed")
    if len(content) != info.file_size:
        _fail("uv zip member length differs from declared size")
    return content


def _zip_member_bytes(data: bytes, member: str) -> bytes:
    archive_completed = False
    archive = zipfile.ZipFile(io.BytesIO(data))
    # Keep using the opened object, not a substituted __enter__ return.
    with archive:
        info = _select_uv_zip_member(archive, member)
        _admit_uv_zip_member(info)
        content = _read_uv_zip_member(archive, info)
        archive_completed = True
    if not archive_completed:
        _fail("uv zip archive validation was suppressed")
    return content


def _admit_uv_tar_metadata(candidate: tarfile.TarInfo) -> None:
    # Reject foreign objects before evaluating their member name.
    if (
        type(candidate) is not tarfile.TarInfo
        or type(candidate.size) is not int
    ):
        _fail("uv tar member requires native size metadata")


def _consider_uv_tar_member(
    candidate: tarfile.TarInfo,
    selected: tarfile.TarInfo | None,
    member_name: str,
) -> tarfile.TarInfo | None:
    _admit_uv_tar_metadata(candidate)
    if candidate.name != member_name and (
        candidate.size < 0 or candidate.size > MAX_UV_BINARY_BYTES
    ):
        _fail("uv archive member exceeds byte limit")
    if candidate.name == member_name:
        if selected is not None:
            _fail("duplicate uv tar member name")
        return candidate
    return selected


def _select_uv_tar_member(
    archive: tarfile.TarFile, member_name: str
) -> tarfile.TarInfo:
    selected: tarfile.TarInfo | None = None
    for index in range(MAX_UV_ARCHIVE_MEMBERS + 1):
        candidate = archive.next()
        if candidate is None:
            break
        if index == MAX_UV_ARCHIVE_MEMBERS:
            _fail("uv archive exceeds member limit")
        selected = _consider_uv_tar_member(candidate, selected, member_name)
    if selected is None:
        raise KeyError(member_name)
    return selected


def _admit_uv_tar_member(info: tarfile.TarInfo, member_name: str) -> None:
    _admit_uv_tar_metadata(info)
    if not info.isfile():
        _fail(f"uv archive member is not a file: {member_name}")
    if info.size < 0 or info.size > MAX_UV_BINARY_BYTES:
        _fail("uv extracted member exceeds byte limit")


def _read_uv_tar_member(
    archive: tarfile.TarFile, info: tarfile.TarInfo, member_name: str
) -> bytes:
    member = archive.extractfile(info)
    if member is None:
        _fail(f"uv archive member is not a file: {member_name}")
    member_read = False
    with member:
        content = _bounded_uv_member_bytes(member.read(MAX_UV_BINARY_BYTES + 1))
        member_read = True
    if not member_read:
        _fail("uv tar member read was suppressed")
    if len(content) != info.size:
        _fail("uv tar member length differs from declared size")
    return content


def _tar_member_bytes(data: bytes, member_name: str) -> bytes:
    archive_completed = False
    archive = tarfile.open(  # ruff: ignore[open-file-with-context-handler] - close the pinned object below.
        fileobj=io.BytesIO(data), mode="r:gz"
    )
    with archive:
        info = _select_uv_tar_member(archive, member_name)
        _admit_uv_tar_member(info, member_name)
        content = _read_uv_tar_member(archive, info, member_name)
        archive_completed = True
    if not archive_completed:
        _fail("uv tar archive validation was suppressed")
    return content


def _extract_uv_member(data: bytes, artifact: UvArtifact) -> bytes:
    try:
        if artifact.asset.endswith(".zip"):
            return _zip_member_bytes(data, artifact.member)
        return _tar_member_bytes(data, artifact.member)
    except ProvisionError:
        raise
    except (
        EOFError,
        KeyError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        tarfile.TarError,
        zipfile.BadZipFile,
        lzma.LZMAError,
        zlib.error,
        zstd.ZstdError,
    ) as error:
        message = (
            f"cannot extract pinned uv artifact: {_native_error_name(error)}"
        )
        raise ProvisionError(message) from error


def _uv_member_bytes(data: bytes, artifact: UvArtifact) -> bytes:
    if type(data) is not bytes:
        _fail("uv compressed archive requires native bytes")
    if len(data) > MAX_UV_ARCHIVE_BYTES:
        _fail("uv archive exceeds byte limit")
    return _extract_uv_member(data, artifact)


def _uv_asset_target(asset: str) -> str:
    if asset.startswith("uv-"):
        for extension in (".tar.gz", ".zip"):
            if asset.endswith(extension):
                return asset[3 : -len(extension)]
    return ""


def _uv_version_matches(output: str, artifact: UvArtifact) -> bool:
    """Admit only the exact pinned uv banner and its artifact target triple.

    Returns:
        Whether the observed banner identifies the pinned uv version and target.

    """
    if type(output) is not str:
        return False
    expected = f"uv {artifact.version}"
    if output == expected:
        return True
    target = _uv_asset_target(artifact.asset)
    return bool(target) and output == f"{expected} ({target})"


def _reject_uv_provision_redirect(path: Path) -> None:
    try:
        symlink = path.is_symlink()
        junction = path.is_junction()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "cannot inspect uv provision path link status"
        raise ProvisionError(message) from error
    if type(symlink) is not bool or type(junction) is not bool:
        _fail(f"uv provision link status must be native: {path}")
    if symlink or junction:
        _fail(f"uv provision path must not redirect: {path}")


def _has_native_file_status(status: os.stat_result) -> bool:
    return type(status) is os.stat_result and all(
        type(field) is int
        for field in (
            status.st_mode,
            status.st_nlink,
            status.st_dev,
            status.st_ino,
            status.st_size,
        )
    )


def _has_native_file_timestamps(status: os.stat_result) -> bool:
    return _has_native_file_status(status) and (
        type(status.st_mtime_ns) is int and type(status.st_ctime_ns) is int
    )


def _uv_physical_provision_status(
    path: Path,
    *,
    required: bool,
) -> os.stat_result | None:
    """Admit native host link and physical-file observations for a uv path.

    Returns:
        Admitted physical metadata, or None for an absent leaf.

    Raises:
        ProvisionError: Physical path inspection fails.

    """
    _reject_uv_provision_redirect(path)
    try:
        status = path.lstat()
    except FileNotFoundError:
        if required:
            _fail(f"uv provision path disappeared: {path}")
        return None
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "cannot inspect uv provision path file status"
        raise ProvisionError(message) from error
    if not _has_native_file_status(status):
        _fail(f"uv provision file status must be native: {path}")
    return status


def _admit_uv_directory(
    path: Path,
    *,
    required: bool = False,
) -> os.stat_result | None:
    """Require a physical uv provisioning directory if present.

    Returns:
        Physical directory metadata, or None for an optional missing path.

    """
    status = _uv_physical_provision_status(path, required=required)
    if status is None:
        return None
    if not stat.S_ISDIR(status.st_mode):
        _fail(f"uv provision parent must be a directory: {path}")
    return status


def _uv_leaf_status(
    path: Path,
    *,
    required: bool,
) -> os.stat_result | None:
    """Read one physical uv leaf without following redirected names.

    Returns:
        Physical leaf status, or None when an optional leaf is missing.

    """
    return _uv_physical_provision_status(path, required=required)


def _admit_uv_regular_file(
    path: Path,
    *,
    required: bool,
) -> os.stat_result | None:
    """Require a single-link physical regular uv executable or stage.

    Returns:
        Physical regular file status, or None for an optional missing file.

    """
    status = _uv_leaf_status(path, required=required)
    if status is None:
        return None
    if not stat.S_ISREG(status.st_mode):
        _fail(f"uv provision file must be physical and regular: {path}")
    if status.st_nlink != 1:
        _fail(f"uv provision file must not have multiple links: {path}")
    return status


def _admit_uv_provision_path(
    path: Path,
    *,
    directory: bool = False,
    required: bool = False,
) -> os.stat_result | None:
    """Admit physical provisioning ancestry and a single-link target leaf.

    Returns:
        The leaf status, or None when an optional leaf is absent.

    """
    for parent in reversed(path.parents):
        _ = _admit_uv_directory(parent)
    if directory:
        return _admit_uv_directory(path, required=required)
    return _admit_uv_regular_file(path, required=required)


def _is_posix_host() -> bool:
    return os.name == POSIX_OS_NAME


def _require_uv_parent_handle(descriptor: int) -> int:
    if type(descriptor) is not int or descriptor < 0:
        _fail("uv parent descriptor requires native handle")
    return descriptor


def _open_uv_child_parent(
    component: str,
    descriptor: int,
    flags: int,
    *,
    create: bool,
) -> int:
    try:
        child = os.open(component, flags, dir_fd=descriptor)
    except FileNotFoundError:
        if not create:
            raise
        os.mkdir(component, mode=0o755, dir_fd=descriptor)
        child = os.open(component, flags, dir_fd=descriptor)
    child = _require_uv_parent_handle(child)
    try:
        os.close(descriptor)
    except OSError, ValueError, TypeError, RuntimeError:
        # The next component was opened already; it is not the
        # descriptor that the failure path normally closes.
        with suppress(OSError):
            os.close(child)
        raise
    return child


def _native_uv_parent_status(status: os.stat_result) -> bool:
    return type(status) is os.stat_result and all(
        type(field) is int
        for field in (status.st_mode, status.st_dev, status.st_ino)
    )


def _admit_open_uv_parent(parent: Path, descriptor: int) -> None:
    opened = os.fstat(descriptor)
    named = parent.lstat()
    if not all(map(_native_uv_parent_status, (opened, named))):
        _fail("uv parent descriptor does not match physical directory")
    if not stat.S_ISDIR(opened.st_mode) or (opened.st_dev, opened.st_ino) != (
        named.st_dev,
        named.st_ino,
    ):
        _fail("uv parent descriptor does not match physical directory")
    _ = _admit_uv_provision_path(parent, directory=True, required=True)


def _close_incomplete_uv_parent(
    descriptor: int | None, *, complete: bool
) -> None:
    if not complete and type(descriptor) is int and descriptor >= 0:
        with suppress(OSError):
            os.close(descriptor)


def _open_uv_posix_parent(parent: Path, *, create: bool) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_DIRECTORY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    descriptor: int | None = None
    complete = False
    try:
        descriptor = _require_uv_parent_handle(os.open(parent.anchor, flags))
        for component in parent.parts[1:]:
            descriptor = _open_uv_child_parent(
                component, descriptor, flags, create=create
            )
        _admit_open_uv_parent(parent, descriptor)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv parent physical descriptor admission failed"
        raise ProvisionError(message) from error
    else:
        complete = True
        return descriptor
    finally:
        _close_incomplete_uv_parent(descriptor, complete=complete)


def _open_uv_physical_parent(path: Path, *, create: bool = False) -> int | None:
    """Pin each POSIX directory component without following ancestor aliases.

    Physical parent acquisition failures retain typed provisioning errors.

    Returns:
        Owned physical parent descriptor on POSIX, or None on Windows.

    """
    parent = path.parent.absolute()
    if not _is_posix_host():
        _ = _admit_uv_provision_path(parent, directory=True, required=True)
        return None
    return _open_uv_posix_parent(parent, create=create)


def _close_uv_parent_descriptor(descriptor: int, *, context: str) -> None:
    """Keep descriptor-close faults within the typed uv trust boundary.

    Raises:
        ProvisionError: Closing the owned parent fails.

    """
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = f"uv {context} parent descriptor close failed"
        raise ProvisionError(message) from error


def _single_link_inode_matches(
    status: os.stat_result, identity: tuple[int, int]
) -> bool:
    return (
        stat.S_ISREG(status.st_mode)
        and status.st_nlink == 1
        and (status.st_dev, status.st_ino) == identity
    )


def _private_file_matches(
    status: os.stat_result,
    identity: tuple[int, int],
    *,
    expected_size: int | None,
) -> bool:
    return (
        _has_native_file_status(status)
        and _single_link_inode_matches(status, identity)
        and (expected_size is None or status.st_size == expected_size)
    )


def _uv_stage_is_owned(
    temporary: Path,
    identity: tuple[int, int],
    *,
    expected_size: int | None = None,
) -> bool:
    """Verify a stage still names its original single-link regular inode.

    Returns:
        Whether the stage still has the required private identity and size.

    """
    try:
        status = temporary.lstat()
    except OSError, ValueError, TypeError, RuntimeError:
        return False
    return _private_file_matches(status, identity, expected_size=expected_size)


def _cleanup_uv_empty_stage(temporary: Path, descriptor: int) -> None:
    # A failed parent close must not leak an already-created stage.
    try:
        with suppress(OSError, ValueError, TypeError, RuntimeError):
            opened = os.fstat(descriptor)
            native_identity = (
                type(opened) is os.stat_result
                and type(opened.st_dev) is int
                and type(opened.st_ino) is int
            )
            if native_identity and _uv_stage_is_owned(
                temporary,
                (opened.st_dev, opened.st_ino),
                expected_size=0,
            ):
                temporary.unlink()
    finally:
        with suppress(OSError):
            os.close(descriptor)


def _close_uv_stage_parent(
    temporary: Path, parent_descriptor: int, descriptor: int | None
) -> None:
    try:
        _close_uv_parent_descriptor(parent_descriptor, context="staging")
    except ProvisionError:
        # Exclusive creation may already have opened a new stage.
        if type(descriptor) is int and descriptor >= 0:
            _cleanup_uv_empty_stage(temporary, descriptor)
        raise


def _open_exclusive_uv_stage(temporary: Path) -> int:
    flags = (
        os.O_RDWR
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_BINARY", 0)
    )
    parent_descriptor = _open_uv_physical_parent(temporary)
    descriptor: int | None = None
    try:
        if parent_descriptor is None:
            descriptor = os.open(temporary, flags, 0o600)
        else:
            descriptor = os.open(
                temporary.name, flags, 0o600, dir_fd=parent_descriptor
            )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv staging descriptor creation failed"
        raise ProvisionError(message) from error
    finally:
        if parent_descriptor is not None:
            _close_uv_stage_parent(temporary, parent_descriptor, descriptor)
    if type(descriptor) is not int or descriptor < 0:
        _fail("uv staging descriptor must be native")
    return descriptor


def _admit_empty_uv_stage(descriptor: int) -> tuple[int, int]:
    try:
        status = os.fstat(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        with suppress(OSError):
            os.close(descriptor)
        message = "uv staging descriptor inspection failed"
        raise ProvisionError(message) from error
    if not _has_native_file_status(status):
        valid = False
    else:
        valid = (
            stat.S_ISREG(status.st_mode)
            and status.st_nlink == 1
            and status.st_size == 0
        )
    if not valid:
        with suppress(OSError):
            os.close(descriptor)
        _fail("uv staging descriptor requires native empty regular file status")
    return status.st_dev, status.st_ino


def _create_uv_stage(temporary: Path) -> tuple[int, tuple[int, int]]:
    """Create a private uv staging descriptor using exclusive file creation.

    Returns:
        Open descriptor and device/inode identity of the created stage.

    """
    if _admit_uv_provision_path(temporary) is not None:
        _fail(f"uv staging path already exists: {temporary}")
    descriptor = _open_exclusive_uv_stage(temporary)
    return descriptor, _admit_empty_uv_stage(descriptor)


def _uv_stage_descriptor_is_owned(
    status: os.stat_result, identity: tuple[int, int], size: int
) -> bool:
    """Require native, stable descriptor metadata for a private uv stage.

    Returns:
        Whether the descriptor retains the private stage identity and size.

    """
    return (
        _has_native_file_timestamps(status)
        and _single_link_inode_matches(status, identity)
        and status.st_size == size
    )


def _compare_uv_stage_bytes(descriptor: int, binary: bytes) -> None:
    offset = os.lseek(descriptor, 0, os.SEEK_SET)
    if type(offset) is not int or offset != 0:
        _fail("uv staging descriptor seek must return native zero")
    while offset < len(binary):
        observed = os.read(descriptor, min(1_048_576, len(binary) - offset))
        if (
            type(observed) is not bytes
            or not observed
            or observed != binary[offset : offset + len(observed)]
        ):
            _fail("uv staging bytes differ from pinned executable")
        offset += len(observed)
    terminator = os.read(descriptor, 1)
    if type(terminator) is not bytes or terminator:
        _fail("uv staging bytes exceed pinned executable")


def _verify_uv_stage_descriptor_bytes(
    temporary: Path,
    descriptor: int,
    identity: tuple[int, int],
    *,
    binary: bytes,
) -> None:
    """Read back actual bytes from the same admitted physical stage inode."""
    if not _uv_stage_is_owned(temporary, identity, expected_size=len(binary)):
        _fail("uv staging changed before byte verification")
    initial = os.fstat(descriptor)
    if not _uv_stage_descriptor_is_owned(initial, identity, len(binary)):
        _fail("uv staging descriptor changed before byte verification")
    _compare_uv_stage_bytes(descriptor, binary)
    if not _uv_stage_is_owned(temporary, identity, expected_size=len(binary)):
        _fail("uv staging changed during byte verification")
    final = os.fstat(descriptor)
    if not _uv_stage_descriptor_is_owned(final, identity, len(binary)) or (
        final.st_mtime_ns,
        final.st_ctime_ns,
    ) != (initial.st_mtime_ns, initial.st_ctime_ns):
        _fail("uv staging descriptor changed during byte verification")


def _write_uv_stage_descriptor(
    temporary: Path,
    stage: tuple[int, tuple[int, int]],
    binary: bytes,
    *,
    windows: bool,
) -> None:
    """Write and mark only the original uv staging descriptor executable."""
    descriptor, identity = stage
    if not _uv_stage_is_owned(temporary, identity, expected_size=0):
        _fail("uv staging descriptor does not match a private file")
    written = os.write(descriptor, binary)
    if type(written) is not int or written != len(binary):
        _fail("uv staging short or invalid byte count")
    if not windows:
        os.fchmod(descriptor, UV_BINARY_MODE)
    if not _uv_stage_is_owned(temporary, identity, expected_size=len(binary)):
        _fail("uv staging changed during descriptor write")
    _verify_uv_stage_descriptor_bytes(
        temporary, descriptor, identity, binary=binary
    )


def _close_uv_stage_after_write(
    temporary: Path,
    stage: tuple[int, tuple[int, int]],
    *,
    complete: bool,
) -> None:
    descriptor, identity = stage
    try:
        os.close(descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        complete = False
        raise ProvisionError("uv staging descriptor close failed") from error
    finally:
        if not complete and _uv_stage_is_owned(temporary, identity):
            with suppress(OSError):
                temporary.unlink()


def _admit_uv_executable_payload(binary: bytes) -> None:
    if type(binary) is not bytes:
        _fail("uv executable payload requires native bytes")
    if len(binary) > MAX_UV_BINARY_BYTES:
        _fail("uv executable payload exceeds byte limit")


def _write_verified_uv_binary(
    temporary: Path,
    binary: bytes,
    *,
    windows: bool = WINDOWS,
) -> tuple[int, int]:
    """Write pinned uv bytes through one exclusively created owned descriptor.

    Returns:
        Device and inode identity for the private stage before publication.

    Raises:
        ProvisionError: A stage write or physical identity cannot be admitted.

    """
    _admit_uv_executable_payload(binary)
    descriptor, identity = _create_uv_stage(temporary)
    complete = False
    try:
        _write_uv_stage_descriptor(
            temporary, (descriptor, identity), binary, windows=windows
        )
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv staging descriptor write failed"
        raise ProvisionError(message) from error
    else:
        complete = True
        return identity
    finally:
        _close_uv_stage_after_write(
            temporary, (descriptor, identity), complete=complete
        )


def _require_uv_destination_absent(executable: Path) -> None:
    """Reject a destination created by another process during provisioning."""
    if _admit_uv_provision_path(executable) is not None:
        _fail(f"uv executable appeared during provisioning: {executable}")


def _uv_linked_stage_is_owned(
    temporary: Path,
    executable: Path,
    identity: tuple[int, int],
    *,
    size: int,
) -> bool:
    """Require both names of a pending hardlink publication to be private.

    Returns:
        Whether both names identify the same expected two-link inode and size.

    """
    try:
        stage = temporary.lstat()
        destination = executable.lstat()
    except OSError, ValueError, TypeError, RuntimeError:
        return False
    return all(
        type(status) is os.stat_result
        and all(
            type(field) is int
            for field in (
                status.st_mode,
                status.st_nlink,
                status.st_dev,
                status.st_ino,
                status.st_size,
            )
        )
        and stat.S_ISREG(status.st_mode)
        and status.st_nlink == UV_PUBLICATION_LINK_COUNT
        and (status.st_dev, status.st_ino) == identity
        and status.st_size == size
        for status in (stage, destination)
    )


@dataclass(frozen=True, slots=True)
class _UvStagePublication:
    """Frozen paths, inode, and readback data for one uv publication."""

    temporary: Path
    executable: Path
    identity: tuple[int, int]
    binary: bytes
    read_flags: int


def _verify_open_uv_publication(
    publication: _UvStagePublication, descriptor: int, *, published: bool
) -> None:
    if type(descriptor) is not int or descriptor < 0:
        context = "published" if published else "staging"
        _fail(f"uv {context} read descriptor must be native")
    path = publication.executable if published else publication.temporary
    try:
        _verify_uv_stage_descriptor_bytes(
            path, descriptor, publication.identity, binary=publication.binary
        )
    finally:
        os.close(descriptor)


def _verify_uv_stage_before_publication(
    publication: _UvStagePublication,
) -> None:
    try:
        descriptor = os.open(publication.temporary, publication.read_flags)
        _verify_open_uv_publication(publication, descriptor, published=False)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv staging publication verification failed"
        raise ProvisionError(message) from error


def _link_uv_stage(
    publication: _UvStagePublication, parent_descriptor: int | None
) -> None:
    temporary, executable = publication.temporary, publication.executable
    try:
        if parent_descriptor is None:
            os.link(temporary, executable, follow_symlinks=False)
        else:
            os.link(
                temporary.name,
                executable.name,
                src_dir_fd=parent_descriptor,
                dst_dir_fd=parent_descriptor,
                follow_symlinks=False,
            )
    except FileExistsError as error:
        message = f"uv executable appeared during provisioning: {executable}"
        raise ProvisionError(message) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv staging publication link failed"
        raise ProvisionError(message) from error


def _remove_uv_linked_stage(
    temporary: Path, parent_descriptor: int | None
) -> None:
    try:
        if parent_descriptor is None:
            temporary.unlink()
        else:
            os.unlink(temporary.name, dir_fd=parent_descriptor)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv staging source removal failed"
        raise ProvisionError(message) from error


def _admit_published_uv_identity(
    publication: _UvStagePublication, *, verified: bool
) -> os.stat_result:
    status = _admit_uv_provision_path(publication.executable, required=True)
    if status is None or (status.st_dev, status.st_ino) != publication.identity:
        message = (
            "uv published executable changed during verification"
            if verified
            else "uv executable changed during publication"
        )
        _fail(message)
    return status


def _verify_uv_published_bytes(
    publication: _UvStagePublication, parent_descriptor: int | None
) -> None:
    executable, flags = publication.executable, publication.read_flags
    try:
        if parent_descriptor is None:
            descriptor = os.open(executable, flags)
        else:
            descriptor = os.open(
                executable.name, flags, dir_fd=parent_descriptor
            )
        _verify_open_uv_publication(publication, descriptor, published=True)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "uv published executable byte verification failed"
        raise ProvisionError(message) from error


def _publish_uv_stage_in_parent(
    publication: _UvStagePublication, parent_descriptor: int | None
) -> tuple[int, ...]:
    _link_uv_stage(publication, parent_descriptor)
    if not _uv_linked_stage_is_owned(
        publication.temporary,
        publication.executable,
        publication.identity,
        size=len(publication.binary),
    ):
        _fail("uv linked stage changed during publication")
    _remove_uv_linked_stage(publication.temporary, parent_descriptor)
    _ = _admit_published_uv_identity(publication, verified=False)
    _verify_uv_published_bytes(publication, parent_descriptor)
    final_status = _admit_published_uv_identity(publication, verified=True)
    return _uv_executable_identity(final_status)


def _publish_uv_stage(
    temporary: Path,
    executable: Path,
    identity: tuple[int, int],
    *,
    binary: bytes,
) -> None:
    """Publish only a byte-attested private stage into a physical destination.

    Physical publication failures retain typed provisioning errors.
    """
    _ = _admit_uv_provision_path(
        executable.parent, directory=True, required=True
    )
    _require_uv_destination_absent(executable)
    if not _uv_stage_is_owned(temporary, identity, expected_size=len(binary)):
        _fail("uv staging changed before publication")
    publication = _UvStagePublication(
        temporary=temporary,
        executable=executable,
        identity=identity,
        binary=binary,
        read_flags=(
            os.O_RDONLY
            | getattr(os, "O_NOFOLLOW", 0)
            | getattr(os, "O_NONBLOCK", 0)
            | getattr(os, "O_BINARY", 0)
        ),
    )
    _verify_uv_stage_before_publication(publication)
    # A rename overwrites a late competing destination. Linking is atomic
    # no-replace publication, pinned to one physical POSIX directory.
    parent_descriptor = _open_uv_physical_parent(executable)
    try:
        published_receipt = _publish_uv_stage_in_parent(
            publication, parent_descriptor
        )
    finally:
        if parent_descriptor is not None:
            _close_uv_parent_descriptor(
                parent_descriptor, context="publication"
            )
    # Closing the pinned parent may execute host callbacks. Do not trust a
    # receipt taken before that final callback when choosing a binary to run.
    post_close_status = _admit_uv_provision_path(executable, required=True)
    if (
        post_close_status is None
        or _uv_executable_identity(post_close_status) != published_receipt
    ):
        _fail("uv published executable changed after parent close")


def _provision_uv_binary(
    executable: Path,
    binary: bytes,
    *,
    windows: bool,
) -> None:
    """Provision one new uv executable without following staging aliases."""
    _ = _admit_uv_provision_path(executable.parent, directory=True)
    if _is_posix_host():
        parent_descriptor = _open_uv_physical_parent(executable, create=True)
        if parent_descriptor is None:
            _fail("uv provisioning parent requires native descriptor")
        _close_uv_parent_descriptor(parent_descriptor, context="provisioning")
    else:
        executable.parent.mkdir(parents=True, exist_ok=True)
    _ = _admit_uv_provision_path(
        executable.parent, directory=True, required=True
    )
    _require_uv_destination_absent(executable)
    temporary = executable.with_name(f"{executable.name}.tmp")
    identity = _write_verified_uv_binary(temporary, binary, windows=windows)
    try:
        _publish_uv_stage(temporary, executable, identity, binary=binary)
    finally:
        if _uv_stage_is_owned(temporary, identity):
            temporary.unlink(missing_ok=True)


def _uv_executable_identity(status: os.stat_result) -> tuple[int, ...]:
    """Bind version probes to native executable identity and mutation state.

    Returns:
        The native executable mode, link count, identity, size, and timestamps.

    """
    if type(status) is not os.stat_result or any(
        type(field) is not int
        for field in (
            status.st_mode,
            status.st_nlink,
            status.st_dev,
            status.st_ino,
            status.st_size,
            status.st_mtime_ns,
            status.st_ctime_ns,
        )
    ):
        _fail("uv executable requires native file status")
    return (
        status.st_mode,
        status.st_nlink,
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _probe_uv_executable(executable: Path, installed: os.stat_result) -> str:
    original = _uv_executable_identity(installed)
    output = _run([str(executable), "--version"])
    checked = _admit_uv_provision_path(executable, required=True)
    if checked is None or _uv_executable_identity(checked) != original:
        _fail("uv executable changed during version probe")
    return output


def ensure_uv(
    root: Path = ROOT,
    *,
    platform_id: str | None = None,
) -> Path:
    """Provision and verify the pinned standalone uv executable.

    Returns:
        Verified repository-local uv executable.

    """
    # Freeze relative checkout identity before download or version callbacks.
    # absolute() does not resolve aliases; path admission still rejects them.
    selected_root = root.absolute()
    selected = platform_id or uv_platform_id()
    artifact = uv_artifact(selected)
    executable = uv_executable(artifact, selected_root)
    installed = _admit_uv_provision_path(executable)
    if installed is not None:
        output = _probe_uv_executable(executable, installed)
        if _uv_version_matches(output, artifact):
            return executable
        _fail(f"unexpected uv version at {executable}: {output!r}")
    data = _download_uv_archive(artifact)
    binary = _uv_member_bytes(data, artifact)
    _provision_uv_binary(
        executable, binary, windows=selected.startswith("windows-")
    )
    installed = _admit_uv_provision_path(executable, required=True)
    if installed is None:
        _fail("uv executable disappeared before version probe")
    output = _probe_uv_executable(executable, installed)
    if not _uv_version_matches(output, artifact):
        _fail(f"unexpected provisioned uv version: {output!r}")
    return executable


def validation_layout(
    root: Path = ROOT,
    *,
    windows: bool = WINDOWS,
) -> ValidationEnvironmentLayout:
    """Resolve repository-local validation paths for one host family.

    Returns:
        Exact environment, interpreter, launcher, and tool paths.

    """
    # Anchor all tool and interpreter paths without dereferencing aliases.
    selected_root = root.absolute()
    environment = selected_root / ".dependencies" / "python" / "3.14.7"
    scripts = environment / ("Scripts" if windows else "bin")
    executable_suffix = ".exe" if windows else ""
    launcher_suffix = ".cmd" if windows else ""
    return ValidationEnvironmentLayout(
        environment=environment,
        expected_tools=(
            (f"basedpyright{executable_suffix}", "basedpyright 1.40.1"),
            (f"pytest{executable_suffix}", "pytest 9.1.1"),
            (f"python-jig{launcher_suffix}", "Python 3.14.7"),
            (f"ruff{executable_suffix}", "ruff 0.16.9"),
        ),
        pytest=scripts / f"pytest{executable_suffix}",
        pytest_launcher=scripts / f"pytest-jig{launcher_suffix}",
        python=scripts / ("python.exe" if windows else "python"),
        python_launcher=scripts / f"python-jig{launcher_suffix}",
        scripts=scripts,
    )


LAYOUT: Final = validation_layout()
ENVIRONMENT: Final = LAYOUT.environment
SCRIPTS: Final = LAYOUT.scripts
PYTHON: Final = LAYOUT.python
PYTEST: Final = LAYOUT.pytest
PYTEST_JIG: Final = LAYOUT.pytest_launcher
PYTHON_JIG: Final = LAYOUT.python_launcher
EXPECTED_TOOLS: Final = dict(LAYOUT.expected_tools)


def _fail(message: str) -> Never:
    raise ProvisionError(message)


def _check_host_python() -> None:
    observed = sys.version_info[:3]
    if observed != PYTHON_VERSION:
        expected_text = ".".join(str(part) for part in PYTHON_VERSION)
        observed_text = ".".join(str(part) for part in observed)
        _fail(f"bootstrap requires Python {expected_text}; got {observed_text}")


def _bootstrap_process_failure_detail(error: BaseException) -> str:
    native_types = {
        OSError,
        FileNotFoundError,
        PermissionError,
        ValueError,
        TypeError,
        RuntimeError,
    }
    detail = (
        str(error) if type(error) in native_types else _native_error_name(error)
    )
    if (
        type(error) is subprocess.CalledProcessError
        and type(error.returncode) is int
    ):
        detail = f"exit status {error.returncode}"
    return detail


def _admit_bootstrap_process_arguments(
    observed: object, command: list[str]
) -> None:
    if type(observed) is not list:
        _fail("invalid Python bootstrap process receipt")
    arguments = cast("list[object]", observed)
    if (
        len(arguments) != len(command)
        or any(type(argument) is not str for argument in arguments)
        or arguments != command
    ):
        _fail("invalid Python bootstrap process receipt")


def _admit_bootstrap_process_receipt(
    completed: subprocess.CompletedProcess[str], command: list[str]
) -> None:
    if type(completed) is not subprocess.CompletedProcess:
        _fail("invalid Python bootstrap process receipt")
    _admit_bootstrap_process_arguments(cast("object", completed.args), command)
    if type(completed.returncode) is not int or completed.returncode != 0:
        _fail("invalid Python bootstrap process receipt")
    if type(completed.stdout) is not str or type(completed.stderr) is not str:
        _fail("invalid Python bootstrap process receipt")


def _bootstrap_version_output(
    completed: subprocess.CompletedProcess[str],
) -> str:
    if completed.stderr:
        _fail("Python bootstrap version probe emitted stderr diagnostics")
    if completed.stdout.endswith("\r\n"):
        version_output = completed.stdout[:-2]
    else:
        version_output = completed.stdout.removesuffix("\n")
    if version_output != version_output.strip():
        _fail("Python bootstrap version probe stdout is not canonical")
    return version_output


def _run(command: list[str]) -> str:
    """Return exact native output from one authenticated bootstrap command.

    Returns:
        The admitted stripped command output or verified version output.

    Raises:
        ProvisionError: Native command execution or output admission fails.

    """
    try:
        # jig-ignore-next-line: indivisible reviewed identifier
        completed = subprocess.run(  # ruff: ignore[subprocess-without-shell-equals-true] - fixed repository-local argv.
            command.copy(),
            cwd=ROOT,
            check=True,
            capture_output=True,
            shell=False,
            text=True,
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        subprocess.SubprocessError,
    ) as error:
        detail = _bootstrap_process_failure_detail(error)
        raise ProvisionError(
            f"Python bootstrap command failed: {detail}"
        ) from error
    _admit_bootstrap_process_receipt(completed, command)
    if tuple(command[1:]) == VERSION_PROBE_ARGUMENTS:
        return _bootstrap_version_output(completed)
    return completed.stdout.strip()


def _windows_cache_line() -> str:
    return r'set "PYTHONPYCACHEPREFIX=%~dp0..\..\..\..\.cache\python\pycache"'


def _windows_launcher_text(*, pytest: bool) -> str:
    cache_line = _windows_cache_line()
    invocation = (
        '"%~dp0python.exe" -m pytest %*' if pytest else '"%~dp0python.exe" %*'
    )
    return f"@echo off\r\n{cache_line}\r\n{invocation}\r\n"


def _posix_script_directory_text() -> str:
    return (
        'case "$0" in\n'
        "    */*) SCRIPT_DIR=${0%/*} ;;\n"
        "    *) SCRIPT_DIR=. ;;\n"
        "esac\n"
        'SCRIPT_DIR=$(CDPATH= cd -- "$SCRIPT_DIR" && pwd)\n'
    )


def _posix_launcher_text(*, pytest: bool) -> str:
    invocation = (
        'exec "$SCRIPT_DIR/python" -m pytest "$@"'
        if pytest
        else 'exec "$SCRIPT_DIR/python" "$@"'
    )
    cache = (
        'export PYTHONPYCACHEPREFIX="'
        '$SCRIPT_DIR/../../../../.cache/python/pycache"'
    )
    return (
        "#!/bin/sh\n"
        "set -eu\n"
        f"{_posix_script_directory_text()}"
        f"{cache}\n"
        f"{invocation}\n"
    )


def _posix_jig_tool_alias_text(
    tool_id: str,
    version_line: str,
) -> str:
    native_nonblank = type(version_line) is str and bool(version_line.strip())
    printable_ascii = (
        native_nonblank
        and version_line == version_line.strip()
        and version_line.isascii()
        and version_line.isprintable()
    )
    if not printable_ascii or any(
        character in version_line
        for character in SHELL_UNSAFE_VERSION_CHARACTERS
    ):
        _fail("Jig tool version line is not shell-literal safe")
    if tool_id == PYTEST_TOOL_ID:
        cache = (
            'export PYTHONPYCACHEPREFIX="'
            '$SCRIPT_DIR/../../../../.cache/python/pycache"\n'
        )
        invocation = 'exec "$SCRIPT_DIR/../bin/python" -m pytest "$@"'
    elif tool_id == BASEDPYRIGHT_TOOL_ID:
        cache = ""
        invocation = 'exec "$SCRIPT_DIR/../bin/basedpyright" "$@"'
    else:
        _fail(f"unsupported POSIX Jig tool alias: {tool_id}")
    return (
        "#!/bin/sh\n"
        "set -eu\n"
        'if [ "$#" -eq 1 ] && [ "$1" = "--version" ]; then\n'
        f"    printf '%s\\n' '{version_line}'\n"
        "    exit 0\n"
        "fi\n"
        f"{_posix_script_directory_text()}"
        f"{cache}"
        f"{invocation}\n"
    )


def write_launchers(
    layout: ValidationEnvironmentLayout = LAYOUT,
    *,
    windows: bool = WINDOWS,
) -> None:
    """Publish physical Python and pytest launchers without following links."""
    scripts = layout.scripts
    _ = _check_jig_alias_path(scripts, directory=True, required=True)
    launchers = (layout.python_launcher, layout.pytest_launcher)
    for target in launchers:
        _ = _check_jig_alias_path(target, directory=False, required=False)
    texts = (
        _windows_launcher_text(pytest=False)
        if windows
        else _posix_launcher_text(pytest=False),
        _windows_launcher_text(pytest=True)
        if windows
        else _posix_launcher_text(pytest=True),
    )
    for target, source in zip(launchers, texts, strict=True):
        _publish_jig_tool_alias(target, source.encode("ascii"), windows=windows)


def _expected_jig_tool_version_line(
    layout: ValidationEnvironmentLayout,
    executable: str,
) -> str:
    matches = [
        version_line
        for candidate, version_line in layout.expected_tools
        if candidate == executable
    ]
    if len(matches) != 1:
        _fail(f"Jig tool alias requires one version authority: {executable}")
    return matches[0]


def _jig_alias_reports_redirect(path: Path) -> bool:
    try:
        symlink = path.is_symlink()
        junction = path.is_junction()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError("cannot inspect Jig alias link status") from error
    if type(symlink) is not bool or type(junction) is not bool:
        _fail(f"Jig alias link status must be native: {path}")
    return symlink or junction


def _admit_jig_alias_status(
    path: Path, observed: os.stat_result, *, redirected: bool
) -> None:
    if not _has_native_file_timestamps(observed):
        _fail(f"Jig alias file status must be native: {path}")
    if redirected or stat.S_ISLNK(observed.st_mode):
        _fail(f"Jig alias path must not redirect: {path}")


def _jig_alias_physical_status(
    path: Path, *, required: bool
) -> os.stat_result | None:
    """Require native, nonredirected host status for a Jig alias component.

    Returns:
        Admitted physical metadata, or None when the leaf is absent.

    Raises:
        ProvisionError: Alias path inspection fails.

    """
    redirected = _jig_alias_reports_redirect(path)
    try:
        observed = path.lstat()
    except FileNotFoundError:
        if required:
            _fail(f"missing provisioned tool for Jig alias: {path}")
        return None
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError("cannot inspect Jig alias file status") from error
    _admit_jig_alias_status(path, observed, redirected=redirected)
    return observed


def _check_jig_alias_parents(path: Path) -> None:
    """Reject a redirected or non-directory ancestor of a Jig alias."""
    for parent in reversed(path.parents):
        observed = _jig_alias_physical_status(parent, required=False)
        if observed is not None and not stat.S_ISDIR(observed.st_mode):
            _fail(f"Jig alias parent must be a directory: {parent}")


def _check_jig_alias_path(
    path: Path,
    *,
    directory: bool,
    required: bool,
) -> os.stat_result | None:
    """Admit native physical Jig alias ancestry and leaf status.

    Returns:
        The admitted physical leaf metadata, or None for an absent leaf.

    """
    _check_jig_alias_parents(path)
    observed = _jig_alias_physical_status(path, required=required)
    if observed is not None:
        expected_type = stat.S_ISDIR if directory else stat.S_ISREG
        if not expected_type(observed.st_mode):
            _fail(f"Jig alias path must be a physical regular artifact: {path}")
    return observed


def _jig_source_identity(source: Path) -> tuple[int, int, int, int, int]:
    """Require one bounded physical source and return its stable identity.

    Returns:
        Device, inode, size and modification/change times.

    """
    status = _check_jig_alias_path(source, directory=False, required=True)
    if status is None:
        _fail(f"missing provisioned tool for Jig alias: {source}")
    if status.st_nlink != 1:
        _fail("Jig alias source must be single-link")
    if status.st_size < 0 or status.st_size > MAX_JIG_TOOL_BINARY_BYTES:
        _fail(f"Jig alias source exceeds byte limit: {source}")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _jig_file_identity(
    status: os.stat_result,
) -> tuple[int, int, int, int, int]:
    """Return descriptor identity for a source already checked as regular.

    Returns:
        Device, inode, size and mutation timestamps.

    """
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _open_owned_binary_stream(
    descriptor: int, *, mode: str = BINARY_READ_MODE
) -> BinaryIO:
    """Transfer an owned descriptor to a stream without leaking on failure.

    Returns:
        A binary stream owning the admitted native descriptor.

    Raises:
        OSError: The host rejects stream creation.
        ValueError: The host rejects descriptor arguments.
        TypeError: The host stream adapter rejects an argument type.
        RuntimeError: The host stream adapter cannot create a stream.

    """
    if type(descriptor) is not int or descriptor < 0:
        _fail(
            "bootstrap binary descriptor must be a native nonnegative integer"
        )
    try:
        stream = os.fdopen(descriptor, mode)
    except OSError, ValueError, TypeError, RuntimeError:
        with suppress(OSError):
            os.close(descriptor)
        raise
    required_stream_type = (
        io.BufferedReader if mode == BINARY_READ_MODE else io.BufferedWriter
    )
    if not (
        type(stream) is required_stream_type
        and type(stream.raw) is io.FileIO
        and stream.fileno() == descriptor
        and stream.raw.fileno() == descriptor
    ):
        with suppress(OSError):
            os.close(descriptor)
        _fail(NATIVE_STREAM_ERROR)
    return cast("BinaryIO", stream)


def _admit_open_jig_source(
    observed: os.stat_result,
    expected: tuple[int, int, int, int, int],
) -> None:
    if not stat.S_ISREG(observed.st_mode):
        _fail("Jig alias source must be a regular file")
    if observed.st_nlink != 1:
        _fail("Jig alias source descriptor must be single-link")
    if _jig_file_identity(observed) != expected:
        _fail("Jig alias source changed before read")


def _read_jig_source_stream(
    stream: BinaryIO, expected: tuple[int, int, int, int, int]
) -> bytes:
    _admit_open_jig_source(os.fstat(stream.fileno()), expected)
    data = stream.read(MAX_JIG_TOOL_BINARY_BYTES + 1)
    if type(data) is not bytes:
        _fail("Jig alias source read requires native bytes")
    if (
        len(data) != expected[2]
        or _jig_file_identity(os.fstat(stream.fileno())) != expected
    ):
        _fail("Jig alias source changed during read")
    return data


def _read_open_jig_binary(
    source: Path,
    expected: tuple[int, int, int, int, int],
) -> bytes:
    """Read a bounded source descriptor while requiring stable metadata.

    Returns:
        Exact physical tool binary bytes.

    """
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(source, flags)
    stream = _open_owned_binary_stream(descriptor)
    read_completed = False
    with stream:
        data = _read_jig_source_stream(stream, expected)
        read_completed = True
    if not read_completed:
        _fail("Jig alias source read was suppressed")
    return data


def _read_jig_binary_source(source: Path) -> bytes:
    """Copy only exact bounded native executable bytes.

    Returns:
        Stable physical source snapshot, excluding replacement and mutation.

    Raises:
        ProvisionError: Tool bytes, host I/O or source identity are invalid.

    """
    expected = _jig_source_identity(source)
    try:
        data = _read_open_jig_binary(source, expected)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = (
            "Jig alias source read failed: "
            f"{source}: {_native_error_name(error)}"
        )
        raise ProvisionError(message) from error
    if type(data) is not bytes:
        _fail("Jig alias source read must return native bytes")
    if _jig_source_identity(source) != expected:
        _fail("Jig alias source changed during read")
    return data


def _admit_jig_alias_temporary_name(
    temporary_name: object, *, alias_root: Path, prefix: str
) -> Path:
    if type(temporary_name) is not str:
        _fail("Jig alias temporary receipt must be a native pathname")
    temporary = Path(temporary_name)
    name = temporary.name
    valid_name = name.startswith(prefix) and name != prefix
    valid_location = temporary == alias_root.resolve() / name
    if not all((valid_name, valid_location, temporary_name == str(temporary))):
        _fail("Jig alias temporary receipt is outside the requested directory")
    return temporary


def _jig_alias_temporary_identity(
    temporary: Path, descriptor: int
) -> tuple[int, int]:
    try:
        descriptor_status = os.fstat(descriptor)
        pathname_status = temporary.lstat()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "Jig alias temporary receipt cannot be verified"
        raise ProvisionError(message) from error
    if not all(
        map(_has_native_file_status, (descriptor_status, pathname_status))
    ):
        _fail("Jig alias temporary requires native file status")
    regular = stat.S_ISREG(descriptor_status.st_mode) and stat.S_ISREG(
        pathname_status.st_mode
    )
    same_inode = (descriptor_status.st_dev, descriptor_status.st_ino) == (
        pathname_status.st_dev,
        pathname_status.st_ino,
    )
    single_link = descriptor_status.st_nlink == pathname_status.st_nlink == 1
    if not all((regular, same_inode, single_link)):
        _fail("Jig alias temporary receipt does not match its descriptor")
    return descriptor_status.st_dev, descriptor_status.st_ino


def _admit_jig_alias_temporary(
    descriptor: int,
    temporary_name: object,
    *,
    alias_root: Path,
    prefix: str,
) -> tuple[Path, tuple[int, int]]:
    """Bind one mkstemp pathname to its descriptor and requested directory.

    Returns:
        The admitted native staging name and descriptor inode identity.

    """
    if type(descriptor) is not int or descriptor < 0:
        _fail("Jig alias temporary descriptor must be native and nonnegative")
    temporary = _admit_jig_alias_temporary_name(
        temporary_name, alias_root=alias_root, prefix=prefix
    )
    return temporary, _jig_alias_temporary_identity(temporary, descriptor)


def _jig_alias_stage_is_owned(
    temporary: Path,
    identity: tuple[int, int],
    *,
    expected_size: int | None = None,
) -> bool:
    """Check one still-private stage without following linked names.

    Returns:
        Whether the path still names the original single-link inode.

    """
    try:
        status = temporary.lstat()
    except OSError, ValueError, TypeError, RuntimeError:
        return False
    return _private_file_matches(status, identity, expected_size=expected_size)


def _open_jig_alias_write_stream(descriptor: int) -> BinaryIO:
    """Transfer a private alias descriptor to a typed writable stream.

    Returns:
        A writable stream owning the unique stage descriptor.

    Raises:
        ProvisionError: Host stream wrapping failed after descriptor creation.

    """
    try:
        return _open_owned_binary_stream(descriptor, mode="wb")
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = (
            f"Jig alias temporary stream failed: {_native_error_name(error)}"
        )
        raise ProvisionError(message) from error


def _jig_stage_descriptor_identity(
    status: os.stat_result, identity: tuple[int, int], size: int
) -> tuple[int, int]:
    """Admit stable native physical metadata for a staged Jig alias.

    Returns:
        The native mutation timestamps of the admitted staged alias.

    """
    if not (
        _has_native_file_timestamps(status)
        and _single_link_inode_matches(status, identity)
        and status.st_size == size
    ):
        _fail("Jig alias stage requires stable native descriptor metadata")
    return status.st_mtime_ns, status.st_ctime_ns


def _compare_jig_alias_payload(descriptor: int, payload: bytes) -> None:
    offset = 0
    while offset < len(payload):
        chunk = os.read(descriptor, min(1_048_576, len(payload) - offset))
        if (
            type(chunk) is not bytes
            or not chunk
            or chunk != payload[offset : offset + len(chunk)]
        ):
            _fail("Jig alias staged bytes differ from payload")
        offset += len(chunk)
    terminator = os.read(descriptor, 1)
    if type(terminator) is not bytes or terminator:
        _fail("Jig alias staged bytes exceed payload")


def _readback_open_jig_alias(
    descriptor: int, identity: tuple[int, int], payload: bytes
) -> tuple[int, int]:
    initial = _jig_stage_descriptor_identity(
        os.fstat(descriptor), identity, len(payload)
    )
    _compare_jig_alias_payload(descriptor, payload)
    final = _jig_stage_descriptor_identity(
        os.fstat(descriptor), identity, len(payload)
    )
    if final != initial:
        _fail("Jig alias stage metadata changed during byte verification")
    return final


def _readback_owned_jig_alias_descriptor(
    descriptor: int, identity: tuple[int, int], payload: bytes
) -> tuple[int, int]:
    if type(descriptor) is not int or descriptor < 0:
        _fail("Jig alias stage read descriptor must be native")
    try:
        return _readback_open_jig_alias(descriptor, identity, payload)
    finally:
        os.close(descriptor)


def _readback_jig_alias_stage(
    temporary: Path, identity: tuple[int, int], payload: bytes
) -> tuple[int, int]:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    try:
        descriptor = os.open(temporary, flags)
        return _readback_owned_jig_alias_descriptor(
            descriptor, identity, payload
        )
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = "Jig alias staged bytes verification failed"
        raise ProvisionError(message) from error


def _jig_alias_post_close_identity(
    temporary: Path, identity: tuple[int, int], size: int
) -> tuple[int, int]:
    try:
        return _jig_stage_descriptor_identity(temporary.lstat(), identity, size)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError("Jig alias post-close status failed") from error


def _verify_jig_alias_stage_bytes(
    temporary: Path, identity: tuple[int, int], payload: bytes
) -> None:
    """Require the final private stage bytes to equal the selected alias.

    Readback or identity failures retain typed provisioning errors.
    """
    if not _jig_alias_stage_is_owned(
        temporary, identity, expected_size=len(payload)
    ):
        _fail("Jig alias stage changed before byte verification")
    final = _readback_jig_alias_stage(temporary, identity, payload)
    if not _jig_alias_stage_is_owned(
        temporary, identity, expected_size=len(payload)
    ):
        _fail("Jig alias stage changed during byte verification")
    # The final descriptor close may execute host callbacks that rewrite the
    # same inode. Require its named mutation timestamps to match the bytes
    # observed before close, even if the original mtime was restored.
    named = _jig_alias_post_close_identity(temporary, identity, len(payload))
    if named != final:
        _fail("Jig alias stage metadata changed after byte verification")


def _replace_pinned_jig_stage(
    stage: tuple[Path, tuple[int, int]],
    target: Path,
    parent_descriptor: int,
    *,
    size: int,
) -> None:
    temporary, identity = stage
    observed = os.stat(
        temporary.name, dir_fd=parent_descriptor, follow_symlinks=False
    )
    if not _private_file_matches(observed, identity, expected_size=size):
        _fail("Jig alias stage changed before pinned replacement")
    os.replace(
        temporary.name,
        target.name,
        src_dir_fd=parent_descriptor,
        dst_dir_fd=parent_descriptor,
    )


def _replace_posix_jig_alias_stage(
    stage: tuple[Path, tuple[int, int]], target: Path, *, size: int
) -> None:
    temporary, _ = stage
    if temporary.parent != target.parent:
        _fail("Jig alias stage and target require one physical parent")
    # Reuse the descriptor-by-component traversal used by uv publication.
    parent_descriptor = _open_uv_physical_parent(target)
    if parent_descriptor is None:
        _fail("Jig alias publication requires a POSIX parent descriptor")
    try:
        _replace_pinned_jig_stage(stage, target, parent_descriptor, size=size)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError("Jig alias pinned replacement failed") from error
    finally:
        _close_uv_parent_descriptor(parent_descriptor, context="Jig alias")


def _replace_jig_alias_stage(
    stage: tuple[Path, tuple[int, int]],
    target: Path,
    *,
    size: int,
    windows: bool,
) -> None:
    """Replace within the pinned POSIX parent, never a late path redirect."""
    if windows or not _is_posix_host():
        temporary, _ = stage
        _ = temporary.replace(target)
        return
    _replace_posix_jig_alias_stage(stage, target, size=size)


def _write_jig_alias_stream(
    stream: BinaryIO, payload: bytes, *, windows: bool
) -> None:
    written = stream.write(payload)
    if type(written) is not int or written != len(payload):
        _fail("Jig alias temporary write count mismatch")
    if not windows:
        os.fchmod(stream.fileno(), JIG_BINARY_MODE)


def _write_jig_alias_stage_payload(
    descriptor: int, payload: bytes, *, windows: bool
) -> None:
    stream = _open_jig_alias_write_stream(descriptor)
    write_completed = False
    with stream:
        _write_jig_alias_stream(stream, payload, windows=windows)
        write_completed = True
    if not write_completed:
        _fail("Jig alias staged write was suppressed")


def _write_owned_jig_alias_stage(
    descriptor: int, payload: bytes, *, windows: bool
) -> None:
    try:
        _write_jig_alias_stage_payload(descriptor, payload, windows=windows)
    except ProvisionError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError(
            "Jig alias staged write or close failed"
        ) from error


def _publish_owned_jig_alias_stage(
    stage_receipt: tuple[Path, int, tuple[int, int]],
    target: Path,
    *,
    payload: bytes,
    windows: bool,
) -> None:
    """Write and promote only the descriptor-bound private staging inode."""
    temporary, descriptor, identity = stage_receipt
    _write_owned_jig_alias_stage(descriptor, payload, windows=windows)
    _ = _check_jig_alias_path(target.parent, directory=True, required=True)
    _ = _check_jig_alias_path(target, directory=False, required=False)
    if not _jig_alias_stage_is_owned(
        temporary, identity, expected_size=len(payload)
    ):
        _fail("Jig alias temporary changed before publication")
    _verify_jig_alias_stage_bytes(temporary, identity, payload)
    _replace_jig_alias_stage(
        (temporary, identity), target, size=len(payload), windows=windows
    )
    _ = _check_jig_alias_path(target, directory=False, required=True)
    _verify_jig_alias_stage_bytes(target, identity, payload)


def _create_jig_alias_stage(target: Path) -> tuple[Path, int, tuple[int, int]]:
    alias_root = target.parent
    _ = _check_jig_alias_path(alias_root, directory=True, required=True)
    _ = _check_jig_alias_path(target, directory=False, required=False)
    prefix = f".{target.name}."
    try:
        descriptor, temporary_name = tempfile.mkstemp(
            prefix=prefix, dir=alias_root
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise ProvisionError("Jig alias temporary creation failed") from error
    if type(descriptor) is not int or descriptor < 0:
        _fail("Jig alias temporary descriptor must be native and nonnegative")
    try:
        temporary, identity = _admit_jig_alias_temporary(
            descriptor,
            temporary_name,
            alias_root=alias_root,
            prefix=prefix,
        )
    except Exception:
        with suppress(OSError):
            os.close(descriptor)
        raise
    return temporary, descriptor, identity


def _cleanup_jig_alias_stage(
    temporary: Path, identity: tuple[int, int]
) -> None:
    if _jig_alias_stage_is_owned(temporary, identity):
        try:
            temporary.unlink(missing_ok=True)
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            raise ProvisionError("Jig alias stage cleanup failed") from error


def _publish_jig_tool_alias(
    target: Path,
    payload: bytes,
    *,
    windows: bool,
) -> None:
    """Atomically replace an admitted alias instead of following its leaf.

    Physical staging, publication, and cleanup retain typed errors.
    """
    if type(payload) is not bytes:
        _fail("Jig alias payload requires native bytes")
    if len(payload) > MAX_JIG_TOOL_BINARY_BYTES:
        _fail("Jig alias payload exceeds byte limit")
    temporary, descriptor, identity = _create_jig_alias_stage(target)
    try:
        _publish_owned_jig_alias_stage(
            (temporary, descriptor, identity),
            target,
            payload=payload,
            windows=windows,
        )
    finally:
        _cleanup_jig_alias_stage(temporary, identity)
    # The final owned-stage cleanup may run filesystem callbacks after the
    # previous readback. Admit the published name again before returning.
    _ = _check_jig_alias_path(target, directory=False, required=True)
    _verify_jig_alias_stage_bytes(target, identity, payload)


def _jig_alias_source_and_target(
    layout: ValidationEnvironmentLayout,
    tool_id: str,
    *,
    windows: bool,
) -> tuple[Path, Path]:
    """Map one selected native tool to its neutral Jig alias.

    Returns:
        Native executable and repository-local neutral alias paths.

    """
    suffix = ".exe" if windows else ""
    return (
        layout.scripts / f"{tool_id}{suffix}",
        layout.environment / "jig-bin" / f"{tool_id}.bin",
    )


def _write_jig_tool_alias(
    layout: ValidationEnvironmentLayout,
    tool_id: str,
    *,
    windows: bool,
) -> Path:
    source, target = _jig_alias_source_and_target(
        layout, tool_id, windows=windows
    )
    if windows or tool_id not in JIG_FAST_VERSION_TOOL_IDS:
        payload = _read_jig_binary_source(source)
    else:
        version_line = _expected_jig_tool_version_line(layout, tool_id)
        _ = _jig_source_identity(source)
        payload = _posix_jig_tool_alias_text(tool_id, version_line).encode(
            "ascii"
        )
    _publish_jig_tool_alias(target, payload, windows=windows)
    return target


def write_jig_tool_aliases(
    layout: ValidationEnvironmentLayout = LAYOUT,
    *,
    windows: bool = WINDOWS,
) -> tuple[tuple[str, Path], ...]:
    """Publish physical, stable, neutral Jig executable aliases.

    Returns:
        Stable tool-ID and repository-local alias pairs.

    """
    tool_ids = ("basedpyright", "pytest", "ruff")
    alias_root = layout.environment / "jig-bin"
    _ = _check_jig_alias_path(alias_root, directory=True, required=False)
    for tool_id in tool_ids:
        source, target = _jig_alias_source_and_target(
            layout, tool_id, windows=windows
        )
        _ = _jig_source_identity(source)
        _ = _check_jig_alias_path(target, directory=False, required=False)
    alias_root.mkdir(parents=True, exist_ok=True)
    _ = _check_jig_alias_path(alias_root, directory=True, required=True)
    aliases: list[tuple[str, Path]] = []
    for tool_id in tool_ids:
        target = _write_jig_tool_alias(layout, tool_id, windows=windows)
        aliases.append((tool_id, target))
    return tuple(aliases)


def _require_python_interpreter_identity(
    path: Path,
    expected: os.stat_result | None,
    *,
    context: str,
) -> os.stat_result | None:
    """Recheck one Python target before following it in a new process.

    Returns:
        Current native interpreter status or None for an absent target.

    """
    observed = _check_jig_alias_path(path, directory=False, required=False)
    if expected is None:
        if observed is not None:
            _fail(f"Python interpreter appeared during {context}")
    elif (
        observed is None
        or observed.st_nlink != 1
        or _jig_file_identity(observed) != _jig_file_identity(expected)
    ):
        _fail(f"Python interpreter changed during {context}")
    return observed


def _python_requirements_identity() -> tuple[int, int, int, int, int]:
    """Require one bounded physical, single-link validation requirements file.

    Returns:
        Original source identity for checks around external pip execution.

    """
    identity = _jig_source_identity(REQUIREMENTS)
    if identity[2] <= 0 or identity[2] > MAX_UV_MANIFEST_BYTES:
        _fail("Python validation requirements exceed supported byte limits")
    return identity


def _admit_python_provision_layout(
    layout: ValidationEnvironmentLayout, selected_root: Path
) -> os.stat_result | None:
    if type(
        layout
    ) is not ValidationEnvironmentLayout or layout != validation_layout(
        selected_root
    ):
        _fail("Python provisioning layout must match the selected checkout")
    # uv pip sync can modify the selected Python interpreter and environment.
    # Refuse redirected ancestors, foreign leaves, and externally linked inodes
    # before executing the provisioner or creating a virtual environment.
    _ = _check_jig_alias_path(
        layout.environment, directory=True, required=False
    )
    python_status = _check_jig_alias_path(
        layout.python, directory=False, required=False
    )
    if python_status is not None and python_status.st_nlink != 1:
        _fail("Python provisioned interpreter must be single-link")
    return python_status


def _prepare_python_sync_target(
    layout: ValidationEnvironmentLayout, python_status: os.stat_result | None
) -> os.stat_result:
    # Reject a post-uv redirect or inode substitution before running pip.
    _ = _require_python_interpreter_identity(
        layout.python, python_status, context="uv bootstrap"
    )
    if python_status is None:
        builder = venv.EnvBuilder(with_pip=False, clear=False)
        builder.create(layout.environment)
    # A new venv Python must exist and be physical/private before subprocess
    # use.
    sync_target = _check_jig_alias_path(
        layout.python, directory=False, required=True
    )
    if sync_target is None:
        _fail("Python provisioned interpreter missing before pip sync")
    if sync_target.st_nlink != 1:
        _fail("Python provisioned interpreter must be single-link")
    return sync_target


def _sync_python_requirements(
    layout: ValidationEnvironmentLayout,
    uv: Path,
    sync_target: os.stat_result,
    *,
    requirements_identity: tuple[int, int, int, int, int],
) -> None:
    if _python_requirements_identity() != requirements_identity:
        _fail("Python validation requirements changed before pip sync")
    _ = _run([
        str(uv),
        "pip",
        "sync",
        "--no-config",
        "--no-progress",
        "--python",
        str(layout.python),
        str(REQUIREMENTS),
    ])
    _ = _require_python_interpreter_identity(
        layout.python, sync_target, context="pip sync"
    )
    if _python_requirements_identity() != requirements_identity:
        _fail("Python validation requirements changed during pip sync")
    _ = _run([
        str(uv),
        "pip",
        "uninstall",
        "--no-config",
        "--python",
        str(layout.python),
        "pip",
    ])
    _ = _require_python_interpreter_identity(
        layout.python, sync_target, context="pip uninstall"
    )


def _provision(
    layout: ValidationEnvironmentLayout,
    *,
    root: Path = ROOT,
) -> None:
    selected_root = root.absolute()
    python_status = _admit_python_provision_layout(layout, selected_root)
    requirements_identity = _python_requirements_identity()
    uv = ensure_uv(selected_root)
    sync_target = _prepare_python_sync_target(layout, python_status)
    _sync_python_requirements(
        layout, uv, sync_target, requirements_identity=requirements_identity
    )
    write_launchers(layout, windows=WINDOWS)
    _ = _require_python_interpreter_identity(
        layout.python, sync_target, context="launcher publication"
    )
    _ = write_jig_tool_aliases(layout, windows=WINDOWS)
    _ = _require_python_interpreter_identity(
        layout.python, sync_target, context="Jig alias publication"
    )


def _verify_tool(
    layout: ValidationEnvironmentLayout,
    executable: str,
    expected: str,
) -> None:
    path = layout.scripts / executable
    if not path.is_file():
        _fail(f"missing provisioned tool: {path}")
    original = _jig_source_identity(path)
    output = _run([str(path), "--version"])
    if _jig_source_identity(path) != original:
        _fail(f"provisioned tool changed during version probe: {path}")
    first_line = output.partition("\n")[0]
    if not first_line.isprintable() or (
        first_line != expected and not first_line.startswith(f"{expected} ")
    ):
        _fail(f"unexpected {executable} version: {first_line!r}")


def _verify(layout: ValidationEnvironmentLayout) -> None:
    for executable, expected in layout.expected_tools:
        _verify_tool(layout, executable, expected)


def initialize(root: Path = ROOT) -> ValidationEnvironmentLayout:
    """Provision and verify the exact Python tool set for one checkout.

    Returns:
        Platform-native environment layout after successful verification.

    """
    _check_host_python()
    selected_root = root.absolute()
    layout = (
        LAYOUT if selected_root == ROOT else validation_layout(selected_root)
    )
    _provision(layout, root=selected_root)
    _verify(layout)
    return layout


class _NativeExceptionArgsDescriptor(Protocol):
    """View CPython's base exception arguments without subclass dispatch."""

    def __get__(
        self, instance: BaseException, owner: type[BaseException]
    ) -> object: ...


def _native_exception_detail(error: BaseException) -> str:
    """Read a single native string error without invoking host hooks.

    Returns:
        A native message string when available, otherwise the exception class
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
    return _native_error_name(error)


def _write_python_bootstrap_report(report_text: str) -> str | None:
    written = sys.stdout.write(report_text)
    if type(written) is not int or written != len(report_text):
        return "error: incomplete Python bootstrap report output\n"
    _ = sys.stdout.flush()
    return None


def main() -> int:
    """Provision and verify the exact repository-local Python tool set.

    Returns:
        Zero after successful provisioning, otherwise one.

    """
    try:
        layout = initialize()
    except (OSError, ProvisionError, subprocess.SubprocessError) as error:
        _ = sys.stderr.write(f"error: {_native_exception_detail(error)}\n")
        return 1
    report_text = f"python validation environment ready: {layout.environment}\n"
    try:
        error_text = _write_python_bootstrap_report(report_text)
    except OSError, ValueError, TypeError, RuntimeError:
        error_text = "error: cannot write Python bootstrap report\n"
    if error_text is not None:
        _ = sys.stderr.write(error_text)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
