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
#   - Validate bibliography taxonomy and source-record provenance.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Validate bibliography taxonomy and source-record provenance."""

from __future__ import annotations

from contextlib import suppress
from dataclasses import dataclass
from datetime import date
import io
import os
from pathlib import Path
import re
from stat import S_ISDIR
from stat import S_ISLNK
from stat import S_ISREG
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
from urllib.parse import urlsplit
from urllib.parse import urlunsplit

if TYPE_CHECKING:
    from collections.abc import Iterator
    from os import stat_result
    from typing import BinaryIO
    from typing import TextIO

from scripts.repository_root import repository_root

ROOT = repository_root(Path(__file__))
BIBLIOGRAPHY_ROOT = ROOT / "docs" / "bibliography"
_TEMPLATE_NAME = "template.md"
_PARENT_NAMES = (".", "..")
_NUL = "\x00"
_FENCE_INDENT_LIMIT = 3
_RECORD_PAIR_LENGTH = 2
_WEB_SCHEMES = ("http", "https")
VALIDATION_REQUIREMENTS_FILE = ROOT / (
    "src/automation/repository/composition/scripts/bootstrap/"
    "python-validation-requirements.txt"
)
CANONICAL_TEMPLATE = (
    BIBLIOGRAPHY_ROOT / "provenance-and-methodology" / "template.md"
)
CATEGORIES = (
    "languages",
    "legal-and-regulatory",
    "libraries",
    "organizations-and-projects",
    "platforms-and-runtimes",
    "provenance-and-methodology",
    "publications",
    "specifications-and-standards",
    "tooling",
)
REQUIRED_HEADINGS = (
    "## Status",
    "## Subject",
    "## Repository Use",
    "## Provenance",
    "## Identity And Version",
    "## License Or Terms",
    "## Evidence",
    "## Sources",
)
NONEMPTY_SECTION_HEADINGS = (
    "## Status",
    "## Subject",
    "## Repository Use",
    "## Provenance",
    "## License Or Terms",
)
BASELINE_RECORDS = (
    "languages/c.md",
    "languages/python.md",
    "languages/rust.md",
    "libraries/colorama.md",
    "libraries/iniconfig.md",
    "libraries/nodejs-wheel-binaries.md",
    "libraries/packaging.md",
    "libraries/pluggy.md",
    "libraries/pygments.md",
    "platforms-and-runtimes/aarch64.md",
    "platforms-and-runtimes/nodejs-24-19-0.md",
    "platforms-and-runtimes/rust-toolchain-1-98-1.md",
    "platforms-and-runtimes/accelerators/nvidia-cuda.md",
    "platforms-and-runtimes/accelerators/pytorch.md",
    "platforms-and-runtimes/compiler/clang-libtooling.md",
    "platforms-and-runtimes/compiler/llvm-ir.md",
    "platforms-and-runtimes/rocm.md",
    "platforms-and-runtimes/x86-64.md",
    "provenance-and-methodology/research/acm-artifact-evaluation.md",
    "provenance-and-methodology/research/acm-sigsoft-empirical-standards.md",
    "publications/superoptimization/egg.md",
    "publications/superoptimization/souper.md",
    "publications/superoptimization/stoke.md",
    "publications/verification/alive2.md",
    "specifications-and-standards/citation-file-format.md",
    "specifications-and-standards/commonmark.md",
    "specifications-and-standards/malbolge/malbolge-1998.md",
    "specifications-and-standards/toml.md",
    "tooling/basedpyright.md",
    "tooling/clang-tidy.md",
    "tooling/git.md",
    "tooling/latex.md",
    "tooling/uv.md",
    "tooling/pytest.md",
    "tooling/ruff.md",
    "organizations-and-projects/andrew-cooke-malbolge.md",
    "organizations-and-projects/github-linguist.md",
    "organizations-and-projects/internet-archive-wayback-machine.md",
    "organizations-and-projects/nagoya-malbolge-project.md",
    "organizations-and-projects/ninety-nine-bottles-of-beer.md",
    "specifications-and-standards/json-schema-store.md",
    "tooling/cspell.md",
    "tooling/markdownlint-cli2.md",
    "tooling/textmate-language-grammar.md",
)
VALIDATION_REQUIREMENT_RECORDS = (
    ("basedpyright==1.40.1", "tooling/basedpyright.md"),
    ("colorama==0.4.6 ; sys_platform == 'win32'", "libraries/colorama.md"),
    ("iniconfig==2.3.0", "libraries/iniconfig.md"),
    (
        "nodejs-wheel-binaries==24.19.0",
        "libraries/nodejs-wheel-binaries.md",
    ),
    ("packaging==26.3", "libraries/packaging.md"),
    ("pluggy==1.6.0", "libraries/pluggy.md"),
    ("pygments==2.21.0", "libraries/pygments.md"),
    ("pytest==9.1.1", "tooling/pytest.md"),
    ("ruff==0.16.9", "tooling/ruff.md"),
)
URL_PATTERN = re.compile(r"https?://[^\s<>\"'`]+")
DURABLE_REFERENCE_SUFFIXES = frozenset((
    ".c",
    ".cff",
    ".cmd",
    ".h",
    ".json",
    ".jsonc",
    ".md",
    ".mdc",
    ".py",
    ".rs",
    ".sh",
    ".toml",
    ".yaml",
    ".yml",
))
DURABLE_REFERENCE_EXCLUDED_PARTS = frozenset((
    ".cache",
    ".dependencies",
    ".git",
    ".pytest_cache",
    ".logs",
    ".temp",
    "target",
))
DURABLE_REFERENCE_EXCLUDED_PREFIXES = (
    "docs/bibliography/",
    "docs/todo/open/",
    "tests/",
)
SELF_OWNED_URLS = frozenset(("https://github.com/albertovillaosorno/malbolge",))
DATE_PATTERN = re.compile(r"20\d{2}-\d{2}-\d{2}")
PLACEHOLDERS = (
    "{required}",
    "Open; evidence unverified.",
)
ADR_DIR = "adr"
UNRESOLVED_HEADING = "### Unresolved"
BASELINE_COVERAGE_HEADING = "### Baseline Coverage"
SPECIAL_FILES = frozenset({"README.md", "disclaimer.md", "template.md"})
SOURCE_RECORD_SUFFIX = ".md"
MAX_EVIDENCE_BYTES = 16 * 1024 * 1024


class BibliographyValidationError(ValueError):
    """Bibliography topology or source provenance violates the contract."""


@dataclass(frozen=True, slots=True)
class BibliographyReport:
    """Validated bibliography coverage summary."""

    categories: tuple[str, ...]
    record_count: int
    required_baseline_count: int
    required_validation_package_count: int
    covered_external_reference_count: int


def _fail(message: str) -> Never:
    raise BibliographyValidationError(message)


def _host_error_detail(error: Exception) -> str:
    """Keep native errors useful without invoking foreign exception hooks.

    Returns:
        Trusted built-in error text or an external exception type label.

    """
    native_errors = (
        BibliographyValidationError,
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
    )
    if type(error) in native_errors:
        return str(error)
    return type(error).__name__


def _relative(path: Path) -> str:
    return path.relative_to(BIBLIOGRAPHY_ROOT).as_posix()


def _raise_walk_error(error: OSError) -> Never:
    _ = error
    _fail("bibliography filesystem traversal failed")


def _path_status(path: Path) -> stat_result | None:
    try:
        status = path.lstat()
    except FileNotFoundError:
        return None
    except OSError, ValueError, TypeError, RuntimeError:
        _fail("bibliography filesystem traversal failed")
    if type(status) is not os.stat_result:
        _fail("bibliography filesystem requires native stat receipt")
    if S_ISLNK(status.st_mode):
        _fail("bibliography paths must not redirect")
    _require_not_junction(path)
    return status


def _require_not_junction(path: Path) -> None:
    try:
        junction = path.is_junction()
    except OSError, ValueError, TypeError, RuntimeError:
        _fail("bibliography filesystem traversal failed")
    if type(junction) is not bool:
        _fail("bibliography filesystem requires native junction receipt")
    if junction:
        _fail("bibliography paths must not redirect")


def _is_regular_file(path: Path) -> bool:
    status = _path_status(path)
    return status is not None and S_ISREG(status.st_mode)


def _same_regular_status(first: object, second: object) -> bool:
    if type(first) is not os.stat_result or type(second) is not os.stat_result:
        _fail("bibliography evidence requires native stat receipt")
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


def _verify_evidence_finish(
    stream: BinaryIO,
    opened: stat_result,
    path: Path,
    *,
    content: bytes,
) -> None:
    """Reject a changed descriptor, pathname, or byte extent."""
    after = os.fstat(_stream_descriptor(stream))
    visible = _path_status(path)
    _require_unlinked_path(path)
    if not _same_regular_status(opened, after):
        _fail(f"bibliography evidence changed: {path}")
    if visible is None or not _same_regular_status(opened, visible):
        _fail(f"bibliography evidence changed: {path}")
    if len(content) != opened.st_size:
        _fail(f"bibliography evidence changed: {path}")


def _stream_descriptor(stream: BinaryIO) -> int:
    """Admit a native descriptor before requesting its status.

    Returns:
        The validated native file descriptor.

    """
    descriptor = stream.fileno()
    if type(descriptor) is not int or descriptor < 0:
        _fail("bibliography evidence requires native file descriptor")
    return descriptor


def _read_open_evidence(
    stream: BinaryIO,
    admitted: stat_result,
    path: Path,
) -> bytes:
    """Verify and consume one stable regular-file descriptor.

    Returns:
        Evidence bytes from the admitted inode.

    """
    opened = os.fstat(_stream_descriptor(stream))
    if not _same_regular_status(admitted, opened):
        _fail(f"bibliography evidence changed: {path}")
    if opened.st_size > MAX_EVIDENCE_BYTES:
        _fail(f"bibliography evidence exceeds size limit: {path}")
    content = stream.read(MAX_EVIDENCE_BYTES + 1)
    if type(content) is not bytes:
        _fail("bibliography evidence requires native byte receipt")
    _verify_evidence_finish(stream, opened, path, content=content)
    return content


def _require_unlinked_path(path: Path) -> None:
    """Reject evidence paths redirected through directory links.

    Raises:
        BibliographyValidationError: Physical path resolution failed.

    """
    try:
        physical = path.resolve(strict=True)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise BibliographyValidationError(
            f"bibliography evidence resolution failed: {path}: {detail}"
        ) from error
    if physical != path:
        _fail(f"bibliography evidence path redirects: {path}")


def _read_regular_bytes(path: Path) -> bytes:
    """Read a stable bounded bibliography evidence descriptor.

    Returns:
        File content without following a redirected leaf.

    Raises:
        BibliographyValidationError: Evidence could not be read.

    """
    _require_unlinked_path(path)
    admitted = _path_status(path)
    if admitted is None or not S_ISREG(admitted.st_mode):
        _fail(f"bibliography evidence must be regular: {path}")
    try:
        return _read_admitted_evidence(path, admitted)
    except BibliographyValidationError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise BibliographyValidationError(
            f"bibliography evidence read failed: {path}: {detail}"
        ) from error


def _read_admitted_evidence(path: Path, admitted: stat_result) -> bytes:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    descriptor = os.open(path, flags)
    if type(descriptor) is not int or descriptor < 0:
        _fail("bibliography evidence requires native file descriptor")
    stream = _open_evidence_stream(descriptor)
    with stream:
        return _read_open_evidence(stream, admitted, path)


def _open_evidence_stream(descriptor: int) -> io.BufferedReader:
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        # The descriptor still belongs to us if stream wrapping fails.
        with suppress(OSError):
            os.close(descriptor)
        raise
    if type(stream) is not io.BufferedReader:
        _reject_evidence_stream(descriptor)
    if not _evidence_stream_owns_descriptor(stream, descriptor):
        _reject_evidence_stream(descriptor)
    return stream


def _reject_evidence_stream(descriptor: int) -> Never:
    # Never close a foreign raw stream; only our opened descriptor.
    with suppress(OSError):
        os.close(descriptor)
    _fail("bibliography evidence requires native stream receipt")


def _evidence_stream_owns_descriptor(
    stream: io.BufferedReader, descriptor: int
) -> bool:
    raw = stream.raw
    if type(raw) is not io.FileIO:
        return False
    if type(raw.name) is not int or raw.name != descriptor:
        return False
    return raw.fileno() == descriptor and stream.fileno() == descriptor


def _read_regular_text(path: Path) -> str:
    """Decode stable bibliography evidence as UTF-8.

    Returns:
        Strictly decoded evidence text.

    Raises:
        BibliographyValidationError: Evidence is not strict UTF-8.

    """
    content = _read_regular_bytes(path)
    if type(content) is not bytes:
        _fail("bibliography evidence requires native byte receipt")
    try:
        return content.decode("utf-8")
    except UnicodeDecodeError as error:
        detail = (
            str(error)
            if type(error) is UnicodeDecodeError
            else "foreign Unicode decoder failure"
        )
        raise BibliographyValidationError(
            f"bibliography evidence invalid UTF-8: {path}: {detail}"
        ) from error


def _is_directory(path: Path) -> bool:
    status = _path_status(path)
    return status is not None and S_ISDIR(status.st_mode)


def _path_exists(path: Path) -> bool:
    return _path_status(path) is not None


def _native_child_name(name: object) -> str:
    if type(name) is not str or not name or name in _PARENT_NAMES:
        _fail("bibliography walk requires native child names")
    if os.sep in name or bool(os.altsep and os.altsep in name) or _NUL in name:
        _fail("bibliography walk requires native child names")
    return name


def _require_child_entries(
    directories: list[str], filenames: list[str]
) -> None:
    if type(directories) is not list or type(filenames) is not list:
        _fail("bibliography walk requires native entry lists")
    seen: set[str] = set()
    for entries in (directories, filenames):
        for item in entries:
            name = _native_child_name(item)
            if name in seen:
                _fail("bibliography walk returned duplicate child name")
            seen.add(name)


def _checked_walk(root: Path) -> Iterator[tuple[Path, list[str], list[str]]]:
    """Admit native, nonrepeated entries under their enumerated parent.

    Yields:
        Admitted directory, child-directory names and file names.

    """
    pending = {root}
    for directory, directories, filenames in root.walk(
        on_error=_raise_walk_error
    ):
        if type(directory) is not type(root) or directory not in pending:
            _fail("bibliography walk returned unadmitted directory")
        pending.remove(directory)
        _require_child_entries(directories, filenames)
        yield directory, directories, filenames
        pending.update(directory / name for name in directories)
    if pending:
        _fail("bibliography walk omitted admitted child directory")


def _walk_paths(root: Path) -> tuple[Path, ...]:
    paths: list[Path] = []
    for directory, directories, filenames in _checked_walk(root):
        paths.extend(directory / name for name in directories)
        paths.extend(directory / name for name in filenames)
    return tuple(paths)


def _source_record_paths() -> tuple[Path, ...]:
    records: list[Path] = []
    for path in _walk_paths(BIBLIOGRAPHY_ROOT):
        if path.suffix != SOURCE_RECORD_SUFFIX or not _is_regular_file(path):
            continue
        relative = path.relative_to(BIBLIOGRAPHY_ROOT)
        if path.name in SPECIAL_FILES or ADR_DIR in relative.parts:
            continue
        records.append(path)
    return tuple(sorted(records))


def _validate_first_level_taxonomy() -> None:
    expected = frozenset((*CATEGORIES, ADR_DIR))
    actual: set[str] = set()
    seen: set[str] = set()
    for path in BIBLIOGRAPHY_ROOT.iterdir():
        name = _taxonomy_child_name(path, seen)
        if _is_directory(path):
            actual.add(name)
    if frozenset(actual) != expected:
        _fail(f"bibliography first-level taxonomy mismatch: {sorted(actual)}")


def _taxonomy_child_name(path: Path, seen: set[str]) -> str:
    if (
        type(path) is not type(BIBLIOGRAPHY_ROOT)
        or path.parent != BIBLIOGRAPHY_ROOT
    ):
        _fail("bibliography taxonomy requires native immediate-child paths")
    name = path.name
    if name in seen:
        _fail("bibliography taxonomy returned duplicate child path")
    seen.add(name)
    return name


def _validate_directory_catalogs() -> None:
    directories = (
        BIBLIOGRAPHY_ROOT,
        *sorted(
            path
            for path in _walk_paths(BIBLIOGRAPHY_ROOT)
            if _is_directory(path)
        ),
    )
    for directory in directories:
        if not _is_regular_file(directory / "README.md"):
            relative = _relative(directory)
            _fail(f"bibliography directory lacks README.md: {relative}")


def _validate_templates() -> None:
    if not _is_regular_file(CANONICAL_TEMPLATE):
        _fail("canonical bibliography source template is missing")
    if _path_exists(BIBLIOGRAPHY_ROOT / "template.md"):
        _fail("duplicate root bibliography template is forbidden")
    allowed_templates = (
        CANONICAL_TEMPLATE,
        BIBLIOGRAPHY_ROOT / ADR_DIR / "template.md",
    )
    for path in _walk_paths(BIBLIOGRAPHY_ROOT):
        if path.name == _TEMPLATE_NAME and path not in allowed_templates:
            message = "duplicate bibliography template is forbidden"
            _fail(f"{message}: {_relative(path)}")


def _validate_topology() -> None:
    _validate_first_level_taxonomy()
    _validate_directory_catalogs()
    _validate_templates()


@dataclass(slots=True)
class _MarkdownVisibility:
    fence_character: str | None = None
    fence_width: int = 0
    in_comment: bool = False

    def _close_fence(self, line: str) -> None:
        candidate = line.lstrip(" ")
        if len(line) - len(candidate) <= _FENCE_INDENT_LIMIT:
            marker = candidate.rstrip(" \t")
            if len(marker) >= self.fence_width and all(
                character == self.fence_character for character in marker
            ):
                self.fence_character = None

    def _literal_line(self, line: str) -> bool:
        if self.in_comment:
            return False
        if line.startswith(("    ", "\t")):
            return True
        return self._observe_opening_fence(line)

    def _observe_opening_fence(self, line: str) -> bool:
        marker = re.match(r" {0,3}(`{3,}|~{3,})", line)
        if marker is None:
            return False
        self.fence_character = marker.group(1)[0]
        self.fence_width = len(marker.group(1))
        return True

    def _comment_free_line(self, line: str) -> str:
        pieces: list[str] = []
        cursor = 0
        while cursor < len(line):
            if self.in_comment:
                end = line.find("-->", cursor)
                if end < 0:
                    break
                # Preserve the boundary so deletion cannot create a marker.
                pieces.append(" ")
                self.in_comment = False
                cursor = end + 3
            else:
                start = line.find("<!--", cursor)
                if start < 0:
                    pieces.append(line[cursor:])
                    break
                pieces.extend((line[cursor:start], " "))
                self.in_comment = True
                cursor = start + 4
        return "".join(pieces)

    def visible_line(self, line: str) -> str:
        if self.fence_character is not None:
            self._close_fence(line)
            return ""
        if self._literal_line(line):
            return ""
        return self._comment_free_line(line)


def _visible_source_text(text: str) -> str:
    """Exclude Markdown literal blocks from source-record evidence markers.

    Returns:
        Line-preserving text with fenced, indented and commented text hidden.

    """
    visibility = _MarkdownVisibility()
    return "\n".join(
        visibility.visible_line(line) for line in text.splitlines()
    )


def _heading_positions(text: str, label: str) -> tuple[int, ...]:
    lines = text.splitlines()
    positions: list[int] = []
    for heading in REQUIRED_HEADINGS:
        matches = [index for index, line in enumerate(lines) if line == heading]
        if not matches:
            _fail(f"{label} missing required heading: {heading}")
        if len(matches) != 1:
            _fail(f"{label} duplicate required heading: {heading}")
        positions.append(matches[0])
    if positions != sorted(positions):
        _fail(f"{label} bibliography headings are out of order")
    return tuple(positions)


def _section(text: str, heading: str) -> str:
    lines = text.splitlines()
    try:
        start = lines.index(heading)
    except ValueError:
        return ""
    stop = next(
        (
            index
            for index in range(start + 1, len(lines))
            if lines[index].startswith("## ")
        ),
        len(lines),
    )
    content = "\n".join(lines[start + 1 : stop])
    # Preserve indentation on the first substantive line. Full .strip()
    # manufactures an apparent flush-left source bullet from indented text.
    return content.strip("\n") if content.strip() else ""


def _validate_placeholders(text: str, label: str) -> None:
    for placeholder in PLACEHOLDERS:
        if placeholder in text:
            message = f"{label} retains unresolved template placeholder"
            _fail(f"{message}: {placeholder}")


def _is_calendar_date(value: str) -> bool:
    try:
        _ = date.fromisoformat(value)
    except ValueError:
        return False
    return True


def _has_calendar_date(text: str) -> bool:
    return any(
        _is_calendar_date(match.group())
        for match in DATE_PATTERN.finditer(text)
    )


def _validate_dated_uncertainty(text: str, label: str) -> None:
    provenance_sections = ("## Status", "## Provenance", "## Sources")
    if not any(
        _has_calendar_date(_section(text, heading))
        for heading in provenance_sections
    ):
        _fail(f"{label} lacks a dated retrieval/review provenance marker")
    evidence = _section(text, "## Evidence")
    if evidence.splitlines().count(UNRESOLVED_HEADING) != 1:
        _fail(f"{label} lacks explicit unresolved/uncertainty evidence")


def _validate_source_entries(text: str, label: str) -> None:
    sources = _section(text, "## Sources")
    source_lines = sources.splitlines()
    if not sources or not any(
        line.startswith("- ") and line[2:].strip() for line in source_lines
    ):
        _fail(f"{label} Sources section contains no source entries")
    if not _section(text, "## Identity And Version"):
        _fail(f"{label} Identity And Version section is empty")


def validate_source_text(text: str, label: str = "source record") -> None:
    """Validate one bibliography source-record body."""
    if type(text) is not str or type(label) is not str:
        _fail("bibliography source record requires native text and label")
    visible = _visible_source_text(text)
    _ = _heading_positions(visible, label)
    for heading in NONEMPTY_SECTION_HEADINGS:
        if not _section(visible, heading):
            _fail(f"{label} {heading.removeprefix("## ")} section is empty")
    _validate_placeholders(text, label)
    _validate_dated_uncertainty(visible, label)
    _validate_source_entries(visible, label)


def _stable_identifier(text: str, label: str) -> str:
    section = _section(_visible_source_text(text), "## Identity And Version")
    prefix = "- Stable identifier: "
    identifiers = tuple(
        line.removeprefix(prefix).strip()
        for line in section.splitlines()
        if line.startswith(prefix)
    )
    if len(identifiers) != 1 or not identifiers[0]:
        _fail(f"{label} must declare exactly one stable identifier")
    return identifiers[0]


def validate_unique_stable_identifiers(
    records: tuple[tuple[str, str], ...],
) -> None:
    """Reject duplicate canonical source identities across records."""
    if type(records) is not tuple:
        _fail("bibliography identities require a native source record tuple")
    seen: dict[str, str] = {}
    for record in records:
        label, text = _native_source_record(record)
        identifier = _stable_identifier(text, label)
        previous = seen.get(identifier)
        if previous is not None:
            _fail(
                "".join((
                    f"duplicate stable identifier {identifier!r}: ",
                    f"{previous} and {label}",
                ))
            )
        seen[identifier] = label


def _native_source_record(record: object) -> tuple[str, str]:
    if type(record) is not tuple:
        _fail("bibliography identities require a native source record entry")
    members = cast("tuple[object, ...]", record)
    if len(members) != _RECORD_PAIR_LENGTH:
        _fail("bibliography identities require a native source record entry")
    label, text = members
    if type(label) is not str or type(text) is not str:
        _fail("bibliography identities require a native source record entry")
    return label, text


def _validate_records() -> int:
    paths = _source_record_paths()
    if not paths:
        _fail("bibliography contains no source records")
    records = tuple(
        (_relative(path), _read_regular_text(path)) for path in paths
    )
    for label, text in records:
        validate_source_text(text, label)
    validate_unique_stable_identifiers(records)
    return len(records)


def _validate_baseline() -> None:
    for relative in BASELINE_RECORDS:
        if not _is_regular_file(BIBLIOGRAPHY_ROOT / relative):
            _fail(f"required bibliography baseline record missing: {relative}")
    ledger = (
        BIBLIOGRAPHY_ROOT
        / "provenance-and-methodology"
        / "repository"
        / "repository-source-verification.md"
    )
    text = _read_regular_text(ledger)
    if BASELINE_COVERAGE_HEADING not in text:
        _fail("repository source ledger lacks baseline coverage report")


def validate_validation_requirements_text(text: str) -> None:
    """Validate the exact pinned Python validation dependency set."""
    if type(text) is not str:
        _fail("bibliography dependency pins require native text")
    actual = tuple(line.strip() for line in text.splitlines() if line.strip())
    expected = tuple(
        requirement for requirement, _record in VALIDATION_REQUIREMENT_RECORDS
    )
    if actual != expected:
        _fail(
            "".join((
                (
                    "Python validation requirements mismatch canonical "
                    "bibliography coverage: "
                ),
                f"{actual}",
            ))
        )


def _validation_requirement_pin(requirement: str) -> str:
    return requirement.partition(" ; ")[0]


def _validate_validation_requirements() -> None:
    requirements_text = _read_regular_text(VALIDATION_REQUIREMENTS_FILE)
    validate_validation_requirements_text(requirements_text)
    for requirement, relative in VALIDATION_REQUIREMENT_RECORDS:
        path = BIBLIOGRAPHY_ROOT / relative
        if not _is_regular_file(path):
            _fail(
                "".join((
                    "validation dependency lacks bibliography record: ",
                    f"{requirement} -> {relative}",
                ))
            )
        record = _read_regular_text(path)
        pin = _validation_requirement_pin(requirement)
        if f"`{pin}`" not in record:
            _fail(
                "".join((
                    "validation dependency record lacks exact pin: ",
                    f"{requirement} -> {relative}",
                ))
            )


def _normalized_url(value: str) -> str:
    cleaned = value.rstrip(".,;:)}")
    # A closing IPv6 authority bracket is structural, not Markdown punctuation.
    while cleaned.endswith("]") and cleaned.count("]") > cleaned.count("["):
        cleaned = cleaned[:-1]
    try:
        parts = urlsplit(cleaned)
        hostname = parts.hostname
        _ = parts.port
    except ValueError as error:
        raise BibliographyValidationError(
            "invalid external reference URL"
        ) from error
    if parts.scheme.lower() not in _WEB_SCHEMES or not hostname:
        _fail("invalid external reference URL")
    path = parts.path.rstrip("/").removesuffix(".git")
    return urlunsplit((
        parts.scheme.lower(),
        parts.netloc.lower(),
        path,
        parts.query,
        "",
    ))


def _urls_from_text(text: str) -> tuple[str, ...]:
    return tuple(
        _normalized_url(match.group(0)) for match in URL_PATTERN.finditer(text)
    )


def validate_external_reference_coverage(
    references: tuple[str, ...],
    source_urls: tuple[str, ...],
) -> int:
    """Reject durable external references without a canonical source record.

    Returns:
        Count of distinct covered external references.

    """
    for label, urls in (
        ("references", references),
        ("source URLs", source_urls),
    ):
        if type(urls) is not tuple:
            _fail(f"bibliography {label} require a native URL tuple")
        if any(type(url) is not str for url in urls):
            _fail(f"bibliography {label} contain a non-native URL")
    normalized_sources = frozenset(_normalized_url(url) for url in source_urls)
    self_owned = frozenset(_normalized_url(url) for url in SELF_OWNED_URLS)
    normalized_references = (
        frozenset(_normalized_url(url) for url in references) - self_owned
    )
    missing = tuple(sorted(normalized_references - normalized_sources))
    if missing:
        _fail(
            "".join((
                "durable external references lack bibliography coverage: ",
                f"{missing}",
            ))
        )
    return len(normalized_references)


def _is_excluded_relative_path(relative: Path) -> bool:
    if any(part in DURABLE_REFERENCE_EXCLUDED_PARTS for part in relative.parts):
        return True
    value = relative.as_posix()
    return any(
        value == prefix.removesuffix("/") or value.startswith(prefix)
        for prefix in DURABLE_REFERENCE_EXCLUDED_PREFIXES
    )


def _is_durable_reference_path(path: Path) -> bool:
    relative = path.relative_to(ROOT)
    return (
        not _is_excluded_relative_path(relative)
        and path.suffix in DURABLE_REFERENCE_SUFFIXES
    )


def _durable_reference_paths() -> tuple[Path, ...]:
    paths: list[Path] = []
    for directory, directories, filenames in _checked_walk(ROOT):
        directories[:] = [
            name
            for name in directories
            if not _is_excluded_relative_path(
                (directory / name).relative_to(ROOT)
            )
        ]
        paths.extend(
            path
            for name in filenames
            if _is_durable_reference_path(path := directory / name)
        )
    return tuple(sorted(paths))


def _durable_external_references() -> tuple[str, ...]:
    references: set[str] = set()
    for path in _durable_reference_paths():
        references.update(_urls_from_text(_read_regular_text(path)))
    return tuple(sorted(references))


def _bibliography_source_urls() -> tuple[str, ...]:
    urls: set[str] = set()
    for path in _source_record_paths():
        urls.update(
            _urls_from_text(_visible_source_text(_read_regular_text(path)))
        )
    return tuple(sorted(urls))


def _validate_external_references() -> int:
    return validate_external_reference_coverage(
        _durable_external_references(),
        _bibliography_source_urls(),
    )


def validate_repository() -> BibliographyReport:
    """Validate bibliography topology, record schema, and baseline coverage.

    Returns:
        Stable coverage summary for the checked-in bibliography.

    """
    _validate_topology()
    count = _validate_records()
    _validate_baseline()
    _validate_validation_requirements()
    covered_external_reference_count = _validate_external_references()
    return BibliographyReport(
        categories=CATEGORIES,
        record_count=count,
        required_baseline_count=len(BASELINE_RECORDS),
        required_validation_package_count=len(VALIDATION_REQUIREMENT_RECORDS),
        covered_external_reference_count=covered_external_reference_count,
    )


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Require the exact native output length and completed flush.

    Returns:
        Whether the complete record was delivered.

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


def main() -> int:
    """Validate the bibliography and return process status.

    Returns:
        Zero only after verified complete CLI output, or one on failure.

    """
    try:
        report = validate_repository()
        message = "".join((
            f"bibliography valid: {report.record_count} records, ",
            f"{report.required_baseline_count} baseline records, ",
            f"{report.required_validation_package_count} validation packages, ",
            f"{report.covered_external_reference_count} durable references\n",
        ))
        if not _write_cli_record(sys.stdout, message):
            _fail("bibliography CLI output write or flush failed")
    except (
        AttributeError,
        BibliographyValidationError,
        IndexError,
        OSError,
        OverflowError,
        RuntimeError,
        TypeError,
        ValueError,
    ) as error:
        _ = _write_cli_record(
            sys.stderr, f"error: {_host_error_detail(error)}\n"
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
