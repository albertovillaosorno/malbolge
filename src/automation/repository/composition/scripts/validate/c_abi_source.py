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
#   - ABI-only source preflight against the canonical deterministic guest-C ABI.
# - Must-Not:
#   - Replace the full tools/tidy lowerability contract or infer host ABI rules.
# - Allows:
#   - Inputs: explicitly selected C translation units and pinned Clang AST JSON.
#   - Outputs: deterministic source-located malbolge-abi diagnostics.
#   - Side effects: one pinned Clang parse per explicitly selected source file.
# - Split-When:
#   - Split when an ABI rule requires independent semantic analysis ownership.
# - Merge-When:
#   - Merge when the clang-tidy plugin owns these exact checks through one API.
# - Summary:
#   - Enforces v1 layout exclusions before the clang-tidy plugin is complete.
# - Description:
#   - Uses Clang only for syntax/type/source-location evidence; policy is local.
# - Usage:
#   - Called by manual guest-C validation and ABI fixture regression tests.
# - Defaults:
#   - Parse failures and malformed required AST evidence fail closed.
#

"""Emit source-located ABI diagnostics from pinned Clang AST evidence."""

from __future__ import annotations

import argparse
from contextlib import suppress
from dataclasses import dataclass
import io
import json
from math import isfinite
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

ROOT = repository_root(Path(__file__))
_NATIVE_AST_JSON_DECODER = json.JSONDecoder
_NATIVE_JSON_SCALAR_TYPES = (bool, int, float, str, type(None))
AST_TRANSLATION_UNIT = "TranslationUnitDecl"
PINNED_LLVM_VERSION = "22.1.8"
PINNED_CLANG = ROOT / ".dependencies/llvm/22.1.8/jig-bin/clang.bin"
GUEST_LIBC_INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
DIAGNOSTIC_BIT_FIELD = "MALBOLGE-ABI-001"
DIAGNOSTIC_PACKED = "MALBOLGE-ABI-002"
DIAGNOSTIC_PRAGMA_PACK = "MALBOLGE-ABI-003"
DIAGNOSTIC_ALIGNMENT = "MALBOLGE-ABI-004"
DIAGNOSTIC_BIT_INT = "MALBOLGE-ABI-005"
DIAGNOSTIC_INT128 = "MALBOLGE-ABI-006"
DIAGNOSTIC_VECTOR = "MALBOLGE-ABI-007"
DIAGNOSTIC_ADDRESS_SPACE = "MALBOLGE-ABI-008"
AST_FIELD_DECL = "FieldDecl"
AST_PACKED_ATTR = "PackedAttr"
AST_PACK_ALIGNMENT_ATTR = "MaxFieldAlignmentAttr"
AST_ALIGNED_ATTR = "AlignedAttr"
TYPE_BIT_INT = "_BitInt("
TYPE_INT128 = "__int128"
TYPE_VECTOR_SIZE = "__vector_size__"
TYPE_EXT_VECTOR = "ext_vector_type"
TYPE_ADDRESS_SPACE = "address_space("


type JsonScalar = bool | int | float | str | None
type JsonValue = JsonScalar | list[JsonValue] | dict[str, JsonValue]
type JsonObject = dict[str, JsonValue]


@dataclass(frozen=True, slots=True)
class AbiDiagnostic:
    """One deterministic source-located guest ABI rejection."""

    code: str
    column: int
    line: int
    message: str
    path: Path

    def render(self) -> str:
        """Render one Clang-style deterministic diagnostic line.

        Returns:
            A stable source-located diagnostic string.

        """
        location = f"{self.path}:{self.line}:{self.column}"
        return f"{location}: error: {self.code} {self.message}"


@dataclass(frozen=True, slots=True)
class _Location:
    path: Path
    line: int
    column: int
    offset: int | None


@dataclass(frozen=True, slots=True)
class _AnalysisContext:
    source: Path
    source_bytes: bytes


@dataclass(frozen=True, slots=True)
class _SourceSnapshot:
    content: bytes
    identity: tuple[int, int, int, int, int]


class SourceAnalysisError(RuntimeError):
    """Pinned Clang could not provide valid AST evidence."""


def _safe_error_detail(error: Exception) -> str:
    """Preserve native diagnostics without invoking foreign formatters.

    Returns:
        A trusted built-in error message or the foreign exception type name.

    """
    native_errors = (
        OSError,
        FileNotFoundError,
        PermissionError,
        IsADirectoryError,
        NotADirectoryError,
        ValueError,
        TypeError,
        RuntimeError,
        SourceAnalysisError,
        c_abi.CAbiValidationError,
    )
    if type(error) in native_errors:
        return str(error)
    return type(error).__name__


class _Arguments(argparse.Namespace):
    files: list[Path]
    clang: Path

    def __init__(self) -> None:
        """Initialize typed defaults before argparse mutates this namespace."""
        super().__init__()
        self.files = []
        self.clang = PINNED_CLANG


def _fail(message: str) -> Never:
    raise SourceAnalysisError(message)


def _write_record(stream: TextIO, message: str) -> bool:
    """Require native full-length text delivery and a successful flush.

    Returns:
        Whether the entire message was written and flushed.

    """
    try:
        written = stream.write(message)
        if type(written) is not int or written != len(message):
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
        _fail("guest ABI source diagnostic output write or flush failed")


class _DeliveryParser(argparse.ArgumentParser):
    """Authenticate help and argument-error output before claiming delivery."""

    @override
    def _print_message(self, message: str, file: object = None) -> None:
        if message:
            stream = sys.stderr if file is None else cast("TextIO", file)
            _require_diagnostic(stream, message)


def _parser() -> argparse.ArgumentParser:
    parser = _DeliveryParser(
        description=(
            "Check explicitly named C files for malbolge-c32-v1 ABI exclusions."
        )
    )
    _ = parser.add_argument("files", nargs="+", type=Path, metavar="FILE")
    _ = parser.add_argument("--clang", type=Path, default=PINNED_CLANG)
    return parser


def _parse_arguments() -> _Arguments:
    arguments = _Arguments()
    _ = _parser().parse_args(namespace=arguments)
    return arguments


def _ast_command(source: Path, clang: Path, target: str) -> list[str]:
    return [
        str(clang),
        f"--target={target}",
        "-std=c23",
        "-ffreestanding",
        "-fno-builtin",
        "-pedantic-errors",
        "-Werror=implicit-function-declaration",
        "-Werror=incompatible-pointer-types",
        "-Werror=int-conversion",
        "-Werror=return-type",
        "-Werror=uninitialized",
        f"-I{GUEST_LIBC_INCLUDE}",
        "-fsyntax-only",
        "-Xclang",
        "-ast-dump=json",
        str(source),
    ]


def _checked_clang_output(
    completed: sp.CompletedProcess[str],
    context: str,
    command: list[str],
) -> tuple[str, str]:
    """Admit only a decoded, integer-exit Clang process receipt.

    Returns:
        Stdout and stderr from one valid subprocess receipt.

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
    arguments: object, context: str, command: list[str]
) -> None:
    if type(arguments) is not list:
        _fail(f"malformed Clang {context} process receipt")
    native_argv = cast("list[object]", arguments)
    if len(native_argv) != len(command):
        _fail(f"malformed Clang {context} process receipt")
    if any(type(arg) is not str for arg in native_argv):
        _fail(f"malformed Clang {context} process receipt")
    if native_argv != command:
        _fail(f"malformed Clang {context} process receipt")


def _clang_identity(clang: Path) -> str:
    command = [str(clang), "--version"]
    try:
        # jig-ignore-next-line: indivisible reviewed identifier
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _safe_error_detail(error)
        message = f"failed to execute Clang version query {clang}: {detail}"
        raise SourceAnalysisError(message) from error
    stdout, stderr = _checked_clang_output(completed, "version", command)
    if completed.returncode != 0:
        _fail(f"Clang version query failed for {clang}")
    return stdout + chr(10) + stderr


def _require_clang_input(clang: Path) -> None:
    try:
        clang_is_file = clang.is_file()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = (
            f"Clang status failed for {clang}: {_safe_error_detail(error)}"
        )
        raise SourceAnalysisError(message) from error
    if type(clang_is_file) is not bool:
        _fail("Clang file check requires native status receipt")
    if not clang_is_file:
        _fail(f"pinned Clang not found: {clang}")
    expected = f"clang version {PINNED_LLVM_VERSION}"
    if expected not in _clang_identity(clang):
        _fail(f"Clang must report {expected}: {clang}")


def _require_source_input(source: Path) -> None:
    try:
        source_is_file = source.is_file()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        message = (
            f"source status failed for {source}: {_safe_error_detail(error)}"
        )
        raise SourceAnalysisError(message) from error
    if type(source_is_file) is not bool:
        _fail("guest source file check requires native status receipt")
    if not source_is_file:
        _fail(f"source is not a regular file: {source}")


def _require_ast_inputs(source: Path, clang: Path) -> None:
    _require_clang_input(clang)
    _require_source_input(source)


def _unique_ast_fields(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """Reject ambiguous duplicate names in any Clang AST JSON object.

    Returns:
        One canonical mapping of JSON object fields.

    """
    result: dict[str, object] = {}
    for name, value in pairs:
        if name in result:
            _fail(f"duplicate Clang AST JSON key: {name}")
        result[name] = value
    return result


def _reject_nonfinite_ast_constant(value: str) -> Never:
    _fail(f"nonfinite Clang AST JSON number: {value}")


def _finite_ast_float(value: str) -> float:
    """Reject exponent overflow before a JSON float becomes nonfinite.

    Returns:
        A finite native JSON floating value.

    """
    result = float(value)
    if not isfinite(result):
        _fail(f"nonfinite Clang AST JSON number: {value}")
    return result


def _same_native_ast_mapping(actual: object, expected: object) -> bool:
    observed = cast("dict[object, object]", actual)
    original = cast("dict[object, object]", expected)
    # Do not probe native keys while a foreign subclass could collide.
    if any(type(key) is not str for key in observed):
        _fail("Clang AST JSON contains a non-native string key")
    return len(observed) == len(original) and all(
        key in observed and _same_native_ast_json(observed[key], value)
        for key, value in original.items()
    )


def _same_native_ast_value(actual: object, expected: object) -> bool:
    kind = type(expected)
    if kind is list:
        observed = cast("list[object]", actual)
        original = cast("list[object]", expected)
        return len(observed) == len(original) and all(
            map(_same_native_ast_json, observed, original, strict=True)
        )
    return kind in _NATIVE_JSON_SCALAR_TYPES and actual == expected


def _same_native_ast_json(actual: object, expected: object) -> bool:
    """Compare native AST values without invoking foreign object hooks.

    Returns:
        Whether the independently admitted native trees match.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    if kind is dict:
        return _same_native_ast_mapping(actual, expected)
    return _same_native_ast_value(actual, expected)


def _decode_public_ast(text: str, source: Path) -> object:
    if type(text) is not str:
        _fail("Clang AST JSON requires exact native text")
    # Capture before invocation: a substitute can restore json.loads within
    # its own callback and hide a fabricated AST receipt.
    decoder = json.loads
    try:
        parsed = cast(
            "object",
            decoder(
                text,
                object_pairs_hook=_unique_ast_fields,
                parse_constant=_reject_nonfinite_ast_constant,
                parse_float=_finite_ast_float,
            ),
        )
    except SourceAnalysisError:
        raise
    except (TypeError, ValueError, RuntimeError, RecursionError) as error:
        message = f"invalid Clang AST JSON for {source}"
        raise SourceAnalysisError(message) from error
    return parsed


def _decode_native_ast(text: str, source: Path, parsed: object) -> object:
    # The bound json.loads still reads the public JSONDecoder at call time.
    # Compare every AST receipt to independently decoded stdout using the
    # import-bound class so replacing both providers cannot conceal nodes.
    try:
        original = cast(
            "object",
            _NATIVE_AST_JSON_DECODER(
                object_pairs_hook=_unique_ast_fields,
                parse_constant=_reject_nonfinite_ast_constant,
                parse_float=_finite_ast_float,
            ).decode(text),
        )
        equivalent = _same_native_ast_json(parsed, original)
    except SourceAnalysisError:
        raise
    except json.JSONDecodeError as error:
        raise SourceAnalysisError(
            f"invalid Clang AST JSON for {source}"
        ) from error
    except (TypeError, ValueError, RuntimeError, RecursionError) as error:
        raise SourceAnalysisError(
            f"Clang AST JSON decoder provider differs from source: {source}"
        ) from error
    if not equivalent:
        _fail(f"Clang AST JSON decoder provider differs from source: {source}")
    return original


def _nonempty_ast_children(children: object) -> bool:
    if type(children) is not list:
        return False
    items = cast("list[object]", children)
    return bool(items) and all(type(child) is dict for child in items)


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


def _parse_ast_output(text: str, source: Path) -> JsonObject:
    parsed = _decode_public_ast(text, source)
    original = _decode_native_ast(text, source, parsed)
    # Do not return an adapter-owned tree that can change after validation.
    if type(original) is not dict:
        _fail(f"Clang AST root must be an object for {source}")
    root = cast("JsonObject", original)
    _require_translation_unit(root, source)
    return root


def _run_ast(source: Path, clang: Path, target: str) -> JsonObject:
    _require_ast_inputs(source, clang)
    command = _ast_command(source, clang, target)
    try:
        # jig-ignore-next-line: indivisible reviewed identifier
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _safe_error_detail(error)
        message = f"failed to execute Clang AST parse {clang}: {detail}"
        raise SourceAnalysisError(message) from error
    stdout, stderr = _checked_clang_output(completed, "AST", command)
    if completed.returncode != 0:
        detail = stderr.strip()
        _fail(detail or f"Clang AST parse failed for {source}")
    return _parse_ast_output(stdout, source)


def _line_column_from_offset(
    source_bytes: bytes,
    offset: int,
) -> tuple[int, int]:
    if offset < 0 or offset > len(source_bytes):
        _fail(f"Clang AST offset is outside source extent: {offset}")
    line = source_bytes.count(b"\n", 0, offset) + 1
    previous_newline = source_bytes.rfind(b"\n", 0, offset)
    column = offset + 1 if previous_newline < 0 else offset - previous_newline
    return line, column


def _location_mapping(value: JsonValue | None) -> JsonObject | None:
    return value if isinstance(value, dict) else None


def _location_candidates(node: JsonObject) -> tuple[JsonObject, ...]:
    result: list[JsonObject] = []
    direct = _location_mapping(node.get("loc"))
    if direct is not None:
        result.append(direct)
    raw_range = _location_mapping(node.get("range"))
    begin = (
        None if raw_range is None else _location_mapping(raw_range.get("begin"))
    )
    if begin is not None:
        result.append(begin)
    return tuple(result)


def _optional_int(value: JsonValue | None) -> int | None:
    return value if type(value) is int else None


def _candidate_path(
    candidate: JsonObject,
    context: _AnalysisContext,
    inherited: _Location | None,
) -> Path:
    file_value = candidate.get("file")
    if isinstance(file_value, str):
        path = Path(file_value)
        return path if path.is_absolute() else (ROOT / path).resolve()
    return inherited.path if inherited is not None else context.source


def _invalid_source_offset(
    context: _AnalysisContext,
    path: Path,
    offset: int | None,
) -> bool:
    return (
        path == context.source
        and offset is not None
        and (offset < 0 or offset > len(context.source_bytes))
    )


def _candidate_line_column(
    candidate: JsonObject,
    context: _AnalysisContext,
    path: Path,
    *,
    inherited: _Location | None,
) -> tuple[int | None, int | None, int | None]:
    offset = _optional_int(candidate.get("offset"))
    line = _optional_int(candidate.get("line"))
    column = _optional_int(candidate.get("col"))
    derived_column: int | None = None
    if _invalid_source_offset(context, path, offset):
        return None, None, offset
    if line is None and offset is not None and path == context.source:
        line, derived_column = _line_column_from_offset(
            context.source_bytes, offset
        )
    if column is None:
        column = derived_column
    if inherited is not None:
        line = line if line is not None else inherited.line
        column = column if column is not None else inherited.column
    return line, column, offset


def _candidate_location(
    candidate: JsonObject,
    context: _AnalysisContext,
    inherited: _Location | None,
) -> _Location | None:
    path = _candidate_path(candidate, context, inherited)
    line, column, offset = _candidate_line_column(
        candidate,
        context,
        path,
        inherited=inherited,
    )
    if line is None or column is None:
        return None
    return _Location(path=path, line=line, column=column, offset=offset)


def _node_location(
    node: JsonObject,
    context: _AnalysisContext,
    inherited: _Location | None,
) -> _Location | None:
    candidates = _location_candidates(node)
    for candidate in candidates:
        location = _candidate_location(candidate, context, inherited)
        if location is not None:
            return location
    return inherited if not candidates else None


def _decimal_value(node: JsonObject) -> int | None:
    raw = node.get("value")
    if not isinstance(raw, str) or not raw.isdecimal():
        return None
    return int(raw, 10)


def _aligned_value(node: JsonObject) -> int | None:
    inner = node.get("inner")
    if not isinstance(inner, list):
        return None
    for candidate in inner:
        if isinstance(candidate, dict):
            value = _decimal_value(candidate)
            if value is not None:
                return value
    return None


def _diagnostic(
    *,
    code: str,
    location: _Location | None,
    message: str,
    source: Path,
) -> AbiDiagnostic:
    if location is None:
        _fail(f"Clang AST omitted a source location for {code} in {source}")
    return AbiDiagnostic(
        code=code,
        column=location.column,
        line=location.line,
        message=message,
        path=location.path,
    )


def _bit_field_diagnostic(
    node: JsonObject,
    location: _Location | None,
    source: Path,
) -> AbiDiagnostic | None:
    if node.get("kind") != AST_FIELD_DECL or node.get("isBitfield") is not True:
        return None
    return _diagnostic(
        code=DIAGNOSTIC_BIT_FIELD,
        location=location,
        message="bit-fields are outside malbolge-c32-v1 object layout",
        source=source,
    )


def _attribute_diagnostic(
    node: JsonObject,
    location: _Location | None,
    source: Path,
) -> AbiDiagnostic | None:
    rules = {
        AST_PACKED_ATTR: (
            DIAGNOSTIC_PACKED,
            "packed record layout is outside malbolge-c32-v1",
        ),
        AST_PACK_ALIGNMENT_ATTR: (
            DIAGNOSTIC_PRAGMA_PACK,
            "#pragma pack is outside malbolge-c32-v1",
        ),
    }
    kind = node.get("kind")
    rule = rules.get(kind) if isinstance(kind, str) else None
    if rule is None:
        return None
    code, message = rule
    return _diagnostic(
        code=code,
        location=location,
        message=message,
        source=source,
    )


def _alignment_diagnostic(
    node: JsonObject,
    location: _Location | None,
    source: Path,
) -> AbiDiagnostic | None:
    if node.get("kind") != AST_ALIGNED_ATTR:
        return None
    alignment = _aligned_value(node)
    if alignment is None or alignment <= c_abi.MAX_ALIGNMENT:
        return None
    return _diagnostic(
        code=DIAGNOSTIC_ALIGNMENT,
        location=location,
        message=(
            f"requested alignment {alignment} exceeds "
            f"malbolge-c32-v1 maximum {c_abi.MAX_ALIGNMENT}"
        ),
        source=source,
    )


def _type_text(node: JsonObject) -> str:
    raw_type = node.get("type")
    if not isinstance(raw_type, dict):
        return ""
    desugared = raw_type.get("desugaredQualType")
    if isinstance(desugared, str):
        return desugared
    qualified = raw_type.get("qualType")
    return qualified if isinstance(qualified, str) else ""


def _type_diagnostics(
    node: JsonObject,
    location: _Location | None,
    source: Path,
) -> list[AbiDiagnostic]:
    if location is None:
        return []
    type_text = _type_text(node)
    rules = (
        (
            (TYPE_BIT_INT,),
            DIAGNOSTIC_BIT_INT,
            "bit-precise integers are outside malbolge-c32-v1",
        ),
        (
            (TYPE_INT128,),
            DIAGNOSTIC_INT128,
            "128-bit integer extensions are outside malbolge-c32-v1",
        ),
        (
            (TYPE_VECTOR_SIZE, TYPE_EXT_VECTOR),
            DIAGNOSTIC_VECTOR,
            "compiler vector types are outside malbolge-c32-v1",
        ),
        (
            (TYPE_ADDRESS_SPACE,),
            DIAGNOSTIC_ADDRESS_SPACE,
            "non-default address spaces are outside malbolge-c32-v1",
        ),
    )
    result: list[AbiDiagnostic] = []
    for markers, code, message in rules:
        if any(marker in type_text for marker in markers):
            result.append(
                _diagnostic(
                    code=code,
                    location=location,
                    message=message,
                    source=source,
                )
            )
    return result


def _node_diagnostics(
    node: JsonObject,
    location: _Location | None,
    source: Path,
) -> list[AbiDiagnostic]:
    if node.get("isImplicit") is True:
        return []
    result = _type_diagnostics(node, location, source)
    for diagnostic in (
        _bit_field_diagnostic(node, location, source),
        _attribute_diagnostic(node, location, source),
        _alignment_diagnostic(node, location, source),
    ):
        if diagnostic is not None:
            result.append(diagnostic)
    return result


def _walk_ast_items(
    values: list[JsonValue],
    context: _AnalysisContext,
    *,
    inherited: _Location | None,
    diagnostics: list[AbiDiagnostic],
) -> None:
    for item in values:
        _walk_ast(
            item,
            context,
            inherited=inherited,
            diagnostics=diagnostics,
        )


def _walk_ast(
    value: JsonValue,
    context: _AnalysisContext,
    *,
    inherited: _Location | None,
    diagnostics: list[AbiDiagnostic],
) -> None:
    if isinstance(value, list):
        _walk_ast_items(
            value,
            context,
            inherited=inherited,
            diagnostics=diagnostics,
        )
        return
    if not isinstance(value, dict):
        return
    location = _node_location(value, context, inherited)
    if location is not None and location.path == context.source:
        diagnostics.extend(_node_diagnostics(value, location, context.source))
    inner = value.get("inner")
    if isinstance(inner, (dict, list)):
        _walk_ast(
            inner,
            context,
            inherited=location,
            diagnostics=diagnostics,
        )


def _deduplicate(diagnostics: list[AbiDiagnostic]) -> tuple[AbiDiagnostic, ...]:
    seen: set[tuple[str, Path, int, int]] = set()
    result: list[AbiDiagnostic] = []
    for diagnostic in diagnostics:
        key = (
            diagnostic.code,
            diagnostic.path,
            diagnostic.line,
            diagnostic.column,
        )
        if key in seen:
            continue
        seen.add(key)
        result.append(diagnostic)
    result.sort(
        key=lambda item: (
            item.path.as_posix(),
            item.line,
            item.column,
            item.code,
        )
    )
    return tuple(result)


def _source_identity(status: object) -> tuple[int, int, int, int, int]:
    """Return stable regular-file identity and mutation evidence.

    Returns:
        Device, inode, size, mtime, and ctime.

    """
    if type(status) is not os.stat_result:
        _fail("invalid guest C source status receipt")
    if not S_ISREG(status.st_mode):
        _fail("guest C source must be a regular file")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _snapshot_open_source(
    stream: BinaryIO,
    source: Path,
    admitted: stat_result,
) -> _SourceSnapshot:
    """Read one admitted source and detect concurrent replacement.

    Returns:
        Stable source bytes and file identity.

    """
    descriptor = stream.fileno()
    if type(descriptor) is not int or descriptor < 0:
        _fail("invalid guest C source stream descriptor receipt")
    opened = os.fstat(descriptor)
    identity = _source_identity(opened)
    if identity != _source_identity(admitted):
        _fail(f"guest C source changed before read: {source}")
    content = stream.read()
    if type(content) is not bytes:
        _fail("invalid guest C source bytes receipt")
    _verify_source_snapshot(
        source, descriptor, identity, lengths=(len(content), opened.st_size)
    )
    return _SourceSnapshot(content=content, identity=identity)


def _verify_source_snapshot(
    source: Path,
    descriptor: int,
    identity: tuple[int, int, int, int, int],
    *,
    lengths: tuple[int, int],
) -> None:
    after = os.fstat(descriptor)
    visible = source.lstat()
    if identity != _source_identity(after):
        _fail(f"guest C source changed during read: {source}")
    if identity != _source_identity(visible):
        _fail(f"guest C source changed during read: {source}")
    if lengths[0] != lengths[1]:
        _fail(f"guest C source changed during read: {source}")


def _open_source_stream(source: Path) -> BinaryIO:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    descriptor = os.open(source, flags)
    if type(descriptor) is not int or descriptor < 0:
        _fail("invalid guest C source descriptor receipt")
    try:
        stream = os.fdopen(descriptor, "rb")
        if type(stream) is not io.BufferedReader:
            _fail("invalid guest C source stream receipt")
    except BaseException:
        # A failed stream wrapper has not taken ownership of this fd.
        with suppress(OSError):
            os.close(descriptor)
        raise
    return stream


def _read_source_snapshot(source: Path) -> _SourceSnapshot:
    admitted = source.lstat()
    stream = _open_source_stream(source)
    with stream:
        return _snapshot_open_source(stream, source, admitted)


def _source_snapshot(source: Path) -> _SourceSnapshot:
    """Read regular guest-C source bytes with no-follow descriptor admission.

    Returns:
        One stable input source snapshot.

    Raises:
        SourceAnalysisError: Source acquisition is not admitted.

    """
    try:
        return _read_source_snapshot(source)
    except SourceAnalysisError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _safe_error_detail(error)
        raise SourceAnalysisError(
            f"failed to read guest C source {source}: {detail}"
        ) from error


def _resolve_analysis_path(path: Path, *, context: str) -> Path:
    try:
        return path.resolve()
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _safe_error_detail(error)
        raise SourceAnalysisError(
            f"failed to resolve {context} {path}: {detail}"
        ) from error


def _require_source_utf8(source_bytes: bytes, resolved: Path) -> None:
    try:
        _ = source_bytes.decode("utf-8")
    except UnicodeDecodeError as error:
        raise SourceAnalysisError(
            f"invalid guest-C UTF-8 in {resolved}: {error}"
        ) from error


def _collect_ast_diagnostics(
    ast: JsonObject, resolved: Path, source_bytes: bytes
) -> tuple[AbiDiagnostic, ...]:
    diagnostics: list[AbiDiagnostic] = []
    context = _AnalysisContext(source=resolved, source_bytes=source_bytes)
    try:
        _walk_ast(
            ast,
            context,
            inherited=None,
            diagnostics=diagnostics,
        )
    except RecursionError as error:
        message = "guest ABI source AST nesting exceeds traversal limit"
        raise SourceAnalysisError(message) from error
    return _deduplicate(diagnostics)


def analyze_source(
    source: Path,
    *,
    clang: Path = PINNED_CLANG,
    projection: c_abi.CAbiProjection | None = None,
) -> tuple[AbiDiagnostic, ...]:
    """Analyze one explicit translation unit against ABI-only v1 exclusions.

    Returns:
        The stable source-located ABI diagnostics, if any.

    """
    resolved = _resolve_analysis_path(source, context="guest C source")
    active_projection = projection or c_abi.canonical_projection()
    snapshot = _source_snapshot(resolved)
    _require_source_utf8(snapshot.content, resolved)
    resolved_clang = _resolve_analysis_path(clang, context="Clang path")
    ast = _run_ast(resolved, resolved_clang, active_projection.clang_target)
    if snapshot != _source_snapshot(resolved):
        _fail(f"guest C source changed during AST analysis: {resolved}")
    return _collect_ast_diagnostics(ast, resolved, snapshot.content)


def validate_source(
    source: Path,
    *,
    clang: Path = PINNED_CLANG,
    projection: c_abi.CAbiProjection | None = None,
) -> bool:
    """Print ABI diagnostics for one source.

    Returns:
        Whether the source is admitted by the ABI-only preflight.

    """
    diagnostics = analyze_source(source, clang=clang, projection=projection)
    for diagnostic in diagnostics:
        _require_diagnostic(sys.stderr, f"{diagnostic.render()}\n")
    return not diagnostics


def main() -> int:
    """Validate explicitly named source files against ABI-only v1 rules.

    Returns:
        Zero for admitted input, one for ABI rejections, or two for tool errors.

    """
    try:
        arguments = _parse_arguments()
        projection = c_abi.canonical_projection()
        admitted = True
        for source in arguments.files:
            if not validate_source(
                source,
                clang=arguments.clang,
                projection=projection,
            ):
                admitted = False
    except (c_abi.CAbiValidationError, SourceAnalysisError) as error:
        _ = _write_record(sys.stderr, f"error: {_safe_error_detail(error)}\n")
        return 2
    return 0 if admitted else 1


if __name__ == "__main__":
    raise SystemExit(main())
