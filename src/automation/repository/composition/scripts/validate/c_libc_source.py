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
#   - Source-located admission checks for the version-one guest libc surface.
# - Must-Not:
#   - Guess calls with regex, resolve host libraries, or reject user functions.
# - Allows:
#   - Inputs: explicit guest C units, canonical libc data, and pinned Clang AST.
#   - Outputs: deterministic unavailable or forbidden routine diagnostics.
#   - Side effects: pinned Clang execution and tracked source reads only.
# - Split-When:
#   - Split when another library schema needs independent source diagnostics.
# - Merge-When:
#   - Merge when another preflight owns this exact guest-library admission rule.
# - Summary:
#   - Rejects unavailable and host-dependent libc routine uses before lowering.
# - Description:
#   - Uses Clang declaration references so user-defined unrelated calls survive.
# - Usage:
#   - Runs after ABI preflight and before clang-tidy for selected guest C units.
# - Defaults:
#   - Malformed AST evidence or wrong tool identity fails closed.
#

"""Source-level admission checks for malbolge-libc-v1 routine uses."""

from __future__ import annotations

import argparse
from contextlib import suppress
from dataclasses import dataclass
import io
import json
import os
from pathlib import Path
from stat import S_ISREG
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
from typing import override

if TYPE_CHECKING:
    from os import stat_result
    from typing import BinaryIO
    from typing import TextIO

if __package__ in {None, ""}:
    composition_root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(composition_root))

from scripts.repository_root import repository_root
from scripts.validate import c_abi
from scripts.validate import c_libc

ROOT = repository_root(Path(__file__))
PINNED_LLVM_VERSION = "22.1.8"
PINNED_CLANG = ROOT / ".dependencies/llvm/22.1.8/jig-bin/clang.bin"
DIAGNOSTIC_UNAVAILABLE = "MALBOLGE-LIBC-001"
DIAGNOSTIC_FORBIDDEN = "MALBOLGE-LIBC-002"
AST_DECL_REF = "DeclRefExpr"
AST_FUNCTION_DECL = "FunctionDecl"
AST_COMPOUND_STMT = "CompoundStmt"
AST_TRANSLATION_UNIT = "TranslationUnitDecl"
_NATIVE_JSON_SCALAR_TYPES = (str, int, bool, float, type(None))
_NATIVE_AST_JSON_DECODER = json.JSONDecoder


type JsonScalar = bool | int | float | str | None
type JsonValue = JsonScalar | list[JsonValue] | dict[str, JsonValue]
type JsonObject = dict[str, JsonValue]


@dataclass(frozen=True, slots=True)
class LibcDiagnostic:
    """One deterministic source-located guest libc rejection."""

    code: str
    column: int
    line: int
    message: str
    path: Path

    def render(self) -> str:
        """Render a stable Clang-style diagnostic line.

        Returns:
            Source-located error text.

        """
        return (
            f"{self.path}:{self.line}:{self.column}: error: "
            f"{self.code} {self.message}"
        )


@dataclass(frozen=True, slots=True)
class _SourceSnapshot:
    content: bytes
    identity: tuple[int, int, int, int, int]


class LibcSourceError(RuntimeError):
    """Pinned Clang or guest-libc source evidence is malformed."""


class _Arguments(argparse.Namespace):
    files: list[Path]
    clang: Path

    def __init__(self) -> None:
        """Initialize typed defaults for argparse mutation."""
        super().__init__()
        self.files = []
        self.clang = PINNED_CLANG


@dataclass(frozen=True, slots=True)
class _AstConfig:
    clang: Path
    abi: c_abi.CAbiProjection
    libc: c_libc.CLibcProjection


@dataclass(frozen=True, slots=True)
class _AnalysisContext:
    source: Path
    source_bytes: bytes
    libc: c_libc.CLibcProjection
    local_function_ids: frozenset[str]


def _fail(message: str) -> Never:
    raise LibcSourceError(message)


def _write_record(stream: TextIO, message: str) -> bool:
    """Admit only complete native CLI text delivery and a completed flush.

    Returns:
        Whether the requested record was fully written and flushed.

    """
    try:
        count = stream.write(message)
        if type(count) is not int or count != len(message):
            return False
        return stream.flush() is None
    except (
        AttributeError,
        IndexError,
        LookupError,
        OSError,
        OverflowError,
        RuntimeError,
        TypeError,
        ValueError,
    ):
        return False


def _require_diagnostic(stream: TextIO, message: str) -> None:
    if not _write_record(stream, message):
        _fail("guest libc source diagnostic output write or flush failed")


class _DeliveryParser(argparse.ArgumentParser):
    """Require complete help and argument-error text before process exit."""

    @override
    def _print_message(self, message: str, file: object = None) -> None:
        if message:
            stream = sys.stderr if file is None else cast("TextIO", file)
            _require_diagnostic(stream, message)


def _parser() -> argparse.ArgumentParser:
    parser = _DeliveryParser(
        description="Check named guest C files against malbolge-libc-v1.",
    )
    _ = parser.add_argument("files", nargs="+", type=Path, metavar="FILE")
    _ = parser.add_argument("--clang", type=Path, default=PINNED_CLANG)
    return parser


def _parse_arguments() -> _Arguments:
    arguments = _Arguments()
    _ = _parser().parse_args(namespace=arguments)
    return arguments


def _checked_clang_output(
    completed: sp.CompletedProcess[str], context: str, command: list[str]
) -> tuple[str, str]:
    """Reject fabricated success and malformed decoded Clang output receipts.

    Returns:
        Canonical version/AST stdout and stderr strings.

    """
    if type(completed) is not sp.CompletedProcess:
        _fail(f"malformed Clang {context} process receipt")
    if (
        type(completed.returncode) is not int
        or type(completed.stdout) is not str
        or type(completed.stderr) is not str
    ):
        _fail(f"malformed Clang {context} process receipt")
    _require_clang_command(cast("object", completed.args), context, command)
    return completed.stdout, completed.stderr


def _require_clang_command(
    args: object, context: str, command: list[str]
) -> None:
    if type(args) is not list:
        _fail(f"malformed Clang {context} process receipt")
    native_args = cast("list[object]", args)
    if len(native_args) != len(command):
        _fail(f"malformed Clang {context} process receipt")
    if any(type(arg) is not str for arg in native_args):
        _fail(f"malformed Clang {context} process receipt")
    if native_args != command:
        _fail(f"malformed Clang {context} process receipt")


def _clang_identity(clang: Path) -> str:
    command = [str(clang), "--version"]
    try:
        # jig-ignore-next-line: indivisible reviewed Ruff rule identifier
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = f"failed to execute Clang version query {clang}"
        raise LibcSourceError(message) from error
    stdout, stderr = _checked_clang_output(completed, "version", command)
    if completed.returncode != 0:
        _fail(f"Clang version query failed for {clang}")
    return stdout + chr(10) + stderr


def _ast_command(source: Path, config: _AstConfig) -> list[str]:
    return [
        str(config.clang),
        f"--target={config.abi.clang_target}",
        "-std=c23",
        "-ffreestanding",
        "-fno-builtin",
        "-pedantic-errors",
        "-Werror=implicit-function-declaration",
        f"-I{config.libc.include_root}",
        "-fsyntax-only",
        "-Xclang",
        "-ast-dump=json",
        str(source),
    ]


def _require_clang(clang: Path) -> None:
    try:
        available = clang.is_file()
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = f"Clang status failed for {clang}"
        raise LibcSourceError(message) from error
    if type(available) is not bool:
        _fail("Clang preflight requires native status receipt")
    if not available:
        _fail(f"pinned Clang not found: {clang}")
    expected = f"clang version {PINNED_LLVM_VERSION}"
    if expected not in _clang_identity(clang):
        _fail(f"Clang must report {expected}: {clang}")


def _unique_ast_fields(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """Keep independently parsed nested AST objects free of duplicate keys.

    Returns:
        One canonical mapping of AST field names to decoded JSON values.

    """
    result: dict[str, object] = {}
    for name, value in pairs:
        if name in result:
            _fail(f"duplicate Clang AST JSON key: {name}")
        result[name] = value
    return result


def _reject_nonfinite_ast_constant(value: str) -> Never:
    _fail(f"nonfinite Clang AST JSON number: {value}")


def _same_native_ast_mapping(received: object, original: object) -> bool:
    actual = cast("dict[object, object]", received)
    expected = cast("dict[object, object]", original)
    # A str subclass can have a colliding hash and hostile __eq__.
    # Reject it before any lookup involving original parser keys.
    if any(type(key) is not str for key in actual):
        _fail("Clang JSON decoder returned a non-native AST key")
    return len(actual) == len(expected) and all(
        key in actual and _same_native_ast(actual[key], value)
        for key, value in expected.items()
    )


def _same_native_ast_value(received: object, original: object) -> bool:
    kind = type(original)
    if kind is list:
        actual_items = cast("list[object]", received)
        expected_items = cast("list[object]", original)
        return len(actual_items) == len(expected_items) and all(
            map(_same_native_ast, actual_items, expected_items, strict=True)
        )
    return kind in _NATIVE_JSON_SCALAR_TYPES and received == original


def _same_native_ast(received: object, original: object) -> bool:
    """Compare AST evidence values without foreign key/equality hooks.

    Returns:
        Whether the complete recursively native JSON trees are identical.

    """
    kind = type(original)
    if type(received) is not kind:
        return False
    if kind is dict:
        return _same_native_ast_mapping(received, original)
    return _same_native_ast_value(received, original)


def _corroborate_ast_json(text: str, receipt: object, source: Path) -> object:
    """Corroborate Clang stdout against the import-bound JSON decoder.

    Returns:
        The independently decoded AST evidence.

    Raises:
        LibcSourceError: The decoder receipt does not match the source.

    """
    try:
        expected = cast(
            "object",
            _NATIVE_AST_JSON_DECODER(
                object_pairs_hook=_unique_ast_fields,
                parse_constant=_reject_nonfinite_ast_constant,
            ).decode(text),
        )
        if not _same_native_ast(receipt, expected):
            _fail(f"Clang AST JSON decoder differs from source: {source}")
    except LibcSourceError:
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
        message = f"invalid Clang AST JSON for {source}"
        raise LibcSourceError(message) from error
    # The adapter may retain a mutable alias. Only the independently parsed
    # source tree is admissible after a successful equivalence check.
    return expected


def _decode_public_ast(text: str, source: Path) -> object:
    if type(text) is not str:
        _fail("Clang AST JSON requires exact str text")
    # A substituted provider may restore the public loader during invocation.
    decoder = json.loads
    try:
        parsed = cast(
            "object",
            decoder(
                text,
                object_pairs_hook=_unique_ast_fields,
                parse_constant=_reject_nonfinite_ast_constant,
            ),
        )
    except LibcSourceError:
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
        message = f"invalid Clang AST JSON for {source}"
        raise LibcSourceError(message) from error
    if type(parsed) is not dict:
        _fail(f"Clang AST root must be an object for {source}")
    return cast("object", parsed)


def _require_translation_unit(root: JsonObject, source: Path) -> None:
    identifier = root.get("id")
    children = root.get("inner")
    valid_identity = (
        root.get("kind") == AST_TRANSLATION_UNIT
        and type(identifier) is str
        and bool(identifier)
    )
    if not valid_identity or not _nonempty_ast_children(children):
        message = "Clang AST root must describe a nonempty translation unit"
        _fail(f"{message}: {source}")


def _nonempty_ast_children(children: object) -> bool:
    if type(children) is not list:
        return False
    items = cast("list[object]", children)
    return bool(items) and all(type(child) is dict for child in items)


def _parse_ast(text: str, source: Path) -> JsonObject:
    parsed = _decode_public_ast(text, source)
    root = cast(
        "JsonObject",
        _corroborate_ast_json(text, parsed, source),
    )
    _require_translation_unit(root, source)
    return root


def _run_ast(source: Path, config: _AstConfig) -> JsonObject:
    _require_clang(config.clang)
    command = _ast_command(source, config)
    try:
        # jig-ignore-next-line: indivisible reviewed Ruff rule identifier
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = f"failed to execute Clang AST parse {config.clang}"
        raise LibcSourceError(message) from error
    stdout, stderr = _checked_clang_output(completed, "AST", command)
    if completed.returncode != 0:
        detail = stderr.strip()
        _fail(detail or f"Clang AST parse failed for {source}")
    return _parse_ast(stdout, source)


def _range_begin(node: JsonObject) -> JsonObject | None:
    raw_range = node.get("range")
    if not isinstance(raw_range, dict):
        return None
    begin = cast("JsonObject", raw_range).get("begin")
    return cast("JsonObject", begin) if isinstance(begin, dict) else None


def _location_candidate(node: JsonObject) -> JsonObject | None:
    location = node.get("loc")
    if isinstance(location, dict):
        return cast("JsonObject", location)
    return _range_begin(node)


def _macro_expansion_offset(
    node: JsonObject,
    source: Path,
    source_bytes: bytes,
) -> int | None:
    """Locate a macro-expanded reference at its source invocation site.

    Returns:
        The source offset, or None for a non-macro reference.

    """
    begin = _range_begin(node)
    expansion = None if begin is None else begin.get("expansionLoc")
    if not isinstance(expansion, dict):
        return None
    location = cast("JsonObject", expansion)
    offset = location.get("offset")
    explicit_file = location.get("file")
    if type(offset) is not int or not 0 <= offset < len(source_bytes):
        _fail("invalid Clang macro expansion source location")
    if explicit_file is not None and explicit_file != str(source):
        _fail("invalid Clang macro expansion source location")
    line, column = _line_column(source_bytes, offset)
    if any(
        field in location and location[field] != expected
        for field, expected in (("line", line), ("col", column))
    ):
        _fail("inconsistent Clang macro expansion source location")
    return offset


def _nonempty_string(value: JsonValue | None) -> str | None:
    return value if isinstance(value, str) and value else None


def _reference_identity(node: JsonObject) -> tuple[str, str] | None:
    result: tuple[str, str] | None = None
    referenced = node.get("referencedDecl")
    if node.get("kind") == AST_DECL_REF and isinstance(referenced, dict):
        declaration = cast("JsonObject", referenced)
        name = _nonempty_string(declaration.get("name"))
        identifier = _nonempty_string(declaration.get("id"))
        is_function = declaration.get("kind") == AST_FUNCTION_DECL
        if is_function and name is not None and identifier is not None:
            result = (name, identifier)
    return result


def _source_offset(
    node: JsonObject,
    name: str,
    source_bytes: bytes,
) -> int | None:
    result: int | None = None
    candidate = _location_candidate(node)
    raw_offset = None if candidate is None else candidate.get("offset")
    if type(raw_offset) is int:
        offset = raw_offset
        spelling = name.encode("utf-8")
        within_source = 0 <= offset <= len(source_bytes) - len(spelling)
        actual = source_bytes[offset : offset + len(spelling)]
        if within_source and actual == spelling:
            result = offset
    return result


def _has_compound_body(inner: JsonValue | None) -> bool:
    return isinstance(inner, list) and any(
        isinstance(item, dict) and item.get("kind") == AST_COMPOUND_STMT
        for item in inner
    )


def _local_definition_id(
    node: JsonObject,
    source_bytes: bytes,
) -> str | None:
    result: str | None = None
    name = _nonempty_string(node.get("name"))
    identifier = _nonempty_string(node.get("id"))
    if name is None or identifier is None:
        return None
    is_function = node.get("kind") == AST_FUNCTION_DECL
    has_body = _has_compound_body(node.get("inner"))
    source_local = _source_offset(node, name, source_bytes) is not None
    if is_function and has_body and source_local:
        result = identifier
    return result


def _collect_definition_items(
    values: list[JsonValue],
    source_bytes: bytes,
    result: set[str],
) -> None:
    for item in values:
        _collect_local_definition_ids(item, source_bytes, result)


def _collect_local_definition_ids(
    value: JsonValue,
    source_bytes: bytes,
    result: set[str],
) -> None:
    if isinstance(value, list):
        _collect_definition_items(value, source_bytes, result)
        return
    if not isinstance(value, dict):
        return
    node = cast("JsonObject", value)
    identifier = _local_definition_id(node, source_bytes)
    if identifier is not None:
        result.add(identifier)
    inner = node.get("inner")
    if isinstance(inner, (dict, list)):
        _collect_local_definition_ids(
            cast("JsonValue", inner),
            source_bytes,
            result,
        )


def _local_definition_ids(
    ast: JsonObject,
    source_bytes: bytes,
) -> frozenset[str]:
    result: set[str] = set()
    _collect_local_definition_ids(ast, source_bytes, result)
    return frozenset(result)


def _line_column(source_bytes: bytes, offset: int) -> tuple[int, int]:
    line = source_bytes.count(b"\n", 0, offset) + 1
    previous = source_bytes.rfind(b"\n", 0, offset)
    column = offset + 1 if previous < 0 else offset - previous
    return line, column


def _routine_rejection(
    name: str,
    libc: c_libc.CLibcProjection,
) -> tuple[str, str] | None:
    result: tuple[str, str] | None = None
    if name in libc.unavailable_routines:
        message = (
            f"{name} is contracted by {libc.libc_id} but unavailable until "
            "guest runtime implementation"
        )
        result = (DIAGNOSTIC_UNAVAILABLE, message)
    elif name in libc.forbidden_routines:
        message = (
            f"{name} requires host-dependent semantics forbidden by "
            f"{libc.libc_id}"
        )
        result = (DIAGNOSTIC_FORBIDDEN, message)
    return result


def _diagnostic_for_reference(
    node: JsonObject,
    context: _AnalysisContext,
) -> LibcDiagnostic | None:
    result: LibcDiagnostic | None = None
    identity = _reference_identity(node)
    name = None if identity is None else identity[0]
    is_local = (
        identity is not None and identity[1] in context.local_function_ids
    )
    rejection = (
        None
        if name is None or is_local
        else _routine_rejection(name, context.libc)
    )
    offset = None
    if rejection is not None and name is not None:
        offset = _macro_expansion_offset(
            node, context.source, context.source_bytes
        )
        if offset is None:
            offset = _source_offset(node, name, context.source_bytes)
    if rejection is not None and offset is not None:
        code, message = rejection
        line, column = _line_column(context.source_bytes, offset)
        result = LibcDiagnostic(
            code=code,
            column=column,
            line=line,
            message=message,
            path=context.source,
        )
    return result


def _walk_items(
    values: list[JsonValue],
    context: _AnalysisContext,
    diagnostics: list[LibcDiagnostic],
) -> None:
    for item in values:
        _walk(item, context, diagnostics)


def _walk(
    value: JsonValue,
    context: _AnalysisContext,
    diagnostics: list[LibcDiagnostic],
) -> None:
    if isinstance(value, list):
        _walk_items(value, context, diagnostics)
        return
    if not isinstance(value, dict):
        return
    node = cast("JsonObject", value)
    diagnostic = _diagnostic_for_reference(node, context)
    if diagnostic is not None:
        diagnostics.append(diagnostic)
    inner = node.get("inner")
    if isinstance(inner, (dict, list)):
        _walk(cast("JsonValue", inner), context, diagnostics)


def _deduplicate(
    diagnostics: list[LibcDiagnostic],
) -> tuple[LibcDiagnostic, ...]:
    unique = {
        (item.code, item.path, item.line, item.column, item.message): item
        for item in diagnostics
    }
    return tuple(
        sorted(
            unique.values(),
            key=lambda item: (
                item.path.as_posix(),
                item.line,
                item.column,
                item.code,
            ),
        )
    )


def _source_identity(status: object) -> tuple[int, int, int, int, int]:
    """Return stable regular-file identity and mutation evidence.

    Returns:
        Device, inode, size, mtime, and ctime.

    """
    if type(status) is not os.stat_result:
        _fail("guest C source requires native stat receipt")
    if not S_ISREG(status.st_mode):
        _fail("guest C source must be a regular file")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _source_descriptor(receipt: object) -> int:
    """Require a nonnegative native descriptor before stream ownership.

    Returns:
        The admitted native descriptor.

    """
    if type(receipt) is not int or receipt < 0:
        _fail("guest C source requires native descriptor")
    return receipt


def _snapshot_open_source(
    stream: BinaryIO,
    source: Path,
    admitted: stat_result,
) -> _SourceSnapshot:
    """Read one admitted source and detect concurrent replacement.

    Returns:
        Stable source bytes and file identity.

    """
    opened = os.fstat(_source_descriptor(stream.fileno()))
    identity = _source_identity(opened)
    if identity != _source_identity(admitted):
        _fail(f"guest C source changed before read: {source}")
    content = stream.read()
    if type(content) is not bytes:
        _fail("guest C source requires native byte receipt")
    _verify_source_snapshot(
        stream, source, identity, lengths=(len(content), opened.st_size)
    )
    return _SourceSnapshot(content=content, identity=identity)


def _verify_source_snapshot(
    stream: BinaryIO,
    source: Path,
    identity: tuple[int, int, int, int, int],
    *,
    lengths: tuple[int, int],
) -> None:
    after = os.fstat(_source_descriptor(stream.fileno()))
    visible = source.lstat()
    if identity != _source_identity(after):
        _fail(f"guest C source changed during read: {source}")
    if identity != _source_identity(visible):
        _fail(f"guest C source changed during read: {source}")
    if lengths[0] != lengths[1]:
        _fail(f"guest C source changed during read: {source}")


def _open_source_stream(source: Path) -> tuple[int, BinaryIO]:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    descriptor = _source_descriptor(os.open(source, flags))
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        # The descriptor stays owned by this reader until fdopen succeeds.
        with suppress(
            OSError, ValueError, RuntimeError, TypeError, AttributeError
        ):
            os.close(descriptor)
        raise
    return descriptor, stream


def _native_source_stream(stream: BinaryIO, descriptor: int) -> None:
    # A forged fdopen wrapper could report our descriptor while supplying
    # unrelated same-length C bytes. Authenticate both native stream layers.
    if type(stream) is not io.BufferedReader:
        with suppress(OSError):
            os.close(descriptor)
        _fail("guest C source requires native stream receipt")
    raw_stream = stream.raw
    if (
        not _raw_source_stream_matches(raw_stream, descriptor)
        or stream.fileno() != descriptor
    ):
        # The foreign wrapper may own another descriptor; close ours only.
        with suppress(OSError):
            os.close(descriptor)
        _fail("guest C source requires native stream receipt")


def _raw_source_stream_matches(raw_stream: object, descriptor: int) -> bool:
    if type(raw_stream) is not io.FileIO:
        return False
    name = cast("object", raw_stream.name)
    return (
        type(name) is int
        and name == descriptor
        and raw_stream.fileno() == descriptor
    )


def _read_source_snapshot(source: Path) -> _SourceSnapshot:
    admitted = source.lstat()
    _ = _source_identity(admitted)
    descriptor, stream = _open_source_stream(source)
    _native_source_stream(stream, descriptor)
    with stream:
        return _snapshot_open_source(stream, source, admitted)


def _source_snapshot(source: Path) -> _SourceSnapshot:
    """Read regular guest-C source bytes with no-follow descriptor admission.

    Returns:
        One stable input source snapshot.

    Raises:
        LibcSourceError: The source cannot be admitted or read.

    """
    try:
        return _read_source_snapshot(source)
    except LibcSourceError:
        raise
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = f"failed to read guest C source {source}"
        raise LibcSourceError(message) from error


def _resolve_analysis_path(path: Path, *, diagnostic: str) -> Path:
    try:
        return path.resolve()
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        raise LibcSourceError(diagnostic) from error


def _require_source_utf8(source_bytes: bytes, resolved: Path) -> None:
    try:
        _ = source_bytes.decode("utf-8")
    except UnicodeDecodeError as error:
        _fail(f"invalid guest-C UTF-8 in {resolved}: {error}")


def _collect_ast_diagnostics(
    ast: JsonObject,
    resolved: Path,
    source_bytes: bytes,
    *,
    active_libc: c_libc.CLibcProjection,
) -> tuple[LibcDiagnostic, ...]:
    try:
        context = _AnalysisContext(
            source=resolved,
            source_bytes=source_bytes,
            libc=active_libc,
            local_function_ids=_local_definition_ids(ast, source_bytes),
        )
        diagnostics: list[LibcDiagnostic] = []
        _walk(ast, context, diagnostics)
    except RecursionError as error:
        message = "Clang AST depth exceeds host traversal capacity"
        raise LibcSourceError(message) from error
    return _deduplicate(diagnostics)


def analyze_source(
    source: Path,
    *,
    clang: Path = PINNED_CLANG,
    abi: c_abi.CAbiProjection | None = None,
    libc: c_libc.CLibcProjection | None = None,
) -> tuple[LibcDiagnostic, ...]:
    """Analyze one explicit source against guest-libc routine availability.

    Returns:
        Stable source-located library diagnostics.

    """
    resolved = _resolve_analysis_path(
        source, diagnostic="failed to resolve guest C source"
    )
    active_abi = abi or c_abi.canonical_projection()
    active_libc = libc or c_libc.canonical_projection()
    snapshot = _source_snapshot(resolved)
    _require_source_utf8(snapshot.content, resolved)
    resolved_clang = _resolve_analysis_path(
        clang, diagnostic="failed to resolve guest C Clang"
    )
    config = _AstConfig(clang=resolved_clang, abi=active_abi, libc=active_libc)
    ast = _run_ast(resolved, config)
    if snapshot != _source_snapshot(resolved):
        _fail(f"guest C source changed during AST analysis: {resolved}")
    return _collect_ast_diagnostics(
        ast, resolved, snapshot.content, active_libc=active_libc
    )


def validate_source(
    source: Path,
    *,
    clang: Path = PINNED_CLANG,
    abi: c_abi.CAbiProjection | None = None,
    libc: c_libc.CLibcProjection | None = None,
) -> bool:
    """Print libc diagnostics for one source.

    Returns:
        Whether the source is admitted by the current guest libc contract.

    """
    diagnostics = analyze_source(source, clang=clang, abi=abi, libc=libc)
    for diagnostic in diagnostics:
        _require_diagnostic(sys.stderr, diagnostic.render() + chr(10))
    return not diagnostics


def main() -> int:
    """Validate explicitly named source files against malbolge-libc-v1.

    Returns:
        Zero for admitted sources, one for libc rejection, or two for errors.

    """
    try:
        arguments = _parse_arguments()
        abi = c_abi.canonical_projection()
        libc = c_libc.canonical_projection()
        results = tuple(
            validate_source(
                source,
                clang=arguments.clang,
                abi=abi,
                libc=libc,
            )
            for source in arguments.files
        )
        admitted = all(results)
    except (
        c_abi.CAbiValidationError,
        c_libc.CLibcValidationError,
        LibcSourceError,
    ) as error:
        native_errors = (
            c_abi.CAbiValidationError,
            c_libc.CLibcValidationError,
            LibcSourceError,
        )
        detail = (
            str(error) if type(error) in native_errors else type(error).__name__
        )
        _ = _write_record(sys.stderr, f"error: {detail}\n")
        return 2
    return 0 if admitted else 1


if __name__ == "__main__":
    raise SystemExit(main())
