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
#   - Checked one-record JSON publication through operator stdout.
# - Must-Not:
#   - Assert rollback of already-emitted output or authenticate measurements.
# - Allows:
#   - Inputs: complete report object and explicit text-record output stream.
#   - Outputs: one newline-terminated JSON record or typed output failure.
#   - Side effects: one text write followed by mandatory text flush.
# - Split-When:
#   - A persistent streaming transport needs framing and atomicity semantics.
# - Merge-When:
#   - The top-level CLI owns complete output publication contracts.
# - Summary:
#   - Rejects short or fabricated write counts and flush failures.
# - Description:
#   - Makes operator command success depend on observed output completion.
# - Usage:
#   - Called by both arena CLIs after complete preflight and analysis.
# - Defaults:
#   - No stdout completion is claimed when the stream fails.
#

"""Checked arena JSON report stdout publication, without rollback claims."""

from __future__ import annotations

import json
from typing import Any
from typing import Never
from typing import Protocol

# Publication receipts must use native length and Unicode scanner semantics.
_NATIVE_TYPE = type
_NATIVE_GETATTR = getattr
_NATIVE_LEN = len
_NATIVE_ANY = any
_NATIVE_SET = set
_NATIVE_ID = id
_NATIVE_ORD = ord
# Bind JSON shape and failure identities before late module-level rebinding.
_NATIVE_DICT = dict
_NATIVE_LIST = list
_NATIVE_TUPLE = tuple
_NATIVE_STR = str
_NATIVE_INT = int
_NATIVE_FLOAT = float
_NATIVE_BOOL = bool
_NATIVE_TYPE_ERROR = TypeError
_NATIVE_VALUE_ERROR = ValueError
_NATIVE_EXCEPTION = Exception
_SURROGATE_FIRST = 0xD800
_SURROGATE_LAST = 0xDFFF

# Retain a bound stdlib iterator before a runtime provider can replace the
# public JSONEncoder class or either encoding method. The reported record
# must agree byte-for-byte with this independently invoked canonical path.
_CANONICAL_JSON_CHUNKS = json.JSONEncoder(
    sort_keys=True, indent=2, allow_nan=False
).iterencode
# Both JSONEncoder's C and Python iterators consult the same module-global
# ASCII string escaper. Preserve its native provider to prevent a shared
# runtime substitution from making three agreeing but forged JSON records.
_CANONICAL_ASCII_ESCAPER = json.encoder.encode_basestring_ascii
# The private runtime factories are not exported by stdlib typing stubs.
_C_FACTORY_NAME = "c_make_encoder"
_PY_FACTORY_NAME = "_make_iterencode"
# Each iterencode path also resolves its own mutable module factory. A joint
# factory substitution can otherwise make both encoder paths forge the same
# value without replacing the string escaper.
_CANONICAL_C_ENCODER_FACTORY = _NATIVE_GETATTR(json.encoder, _C_FACTORY_NAME)
_CANONICAL_PY_ITERATOR_FACTORY = _NATIVE_GETATTR(json.encoder, _PY_FACTORY_NAME)


class TextReportStream(Protocol):
    """Minimal text-stream contract accepted by the arena operator."""

    def write(self, record: str, /) -> int:
        """Write text and return the exact number of accepted characters."""
        ...

    def flush(self) -> None:
        """Flush the text record or fail."""
        ...


class ReportOutputError(ValueError):
    """Operator output did not confirm a complete flushed JSON record."""


_SOURCE_REPORT_OUTPUT_ERROR = ReportOutputError


def _fail(message: str) -> Never:
    raise _SOURCE_REPORT_OUTPUT_ERROR(message)


def _flush_complete(stream: TextReportStream) -> None:
    """Require successful, canonical text-stream flush completion.

    A raised flush or non-void result produces the source-bound
    ReportOutputError.

    """
    try:
        flushed = stream.flush()
    except _NATIVE_EXCEPTION as error:
        # A stream can raise any ordinary exception; do not format its hooks.
        message = "arena report stdout flush failed"
        raise _SOURCE_REPORT_OUTPUT_ERROR(message) from error
    if flushed is not None:
        _fail("arena report stdout flush returned noncanonical completion")


def _native_scalar_text(value: object) -> bool:
    """Accept native Unicode strings without unpaired UTF-16 surrogates.

    Returns:
        Whether this is a complete Unicode scalar-value sequence.

    """
    return _NATIVE_TYPE(value) is _NATIVE_STR and not _NATIVE_ANY(
        _SURROGATE_FIRST <= _NATIVE_ORD(character) <= _SURROGATE_LAST
        for character in value
    )


def _admit_native_json(report: object) -> None:
    """Require a native report object and reject caller-owned JSON subclasses.

    Exact native containers avoid user-overridden iteration and comparison.
    Already visited objects are skipped to terminate cyclic-graph preflight;
    json.dumps still detects and rejects actual cycles.

    A nonnative value or key raises the source-bound TypeError.

    """
    if _NATIVE_TYPE(report) is not _NATIVE_DICT:
        message = "arena report requires an exact native JSON object root"
        raise _NATIVE_TYPE_ERROR(message)
    pending: list[object] = [report]
    seen: set[int] = _NATIVE_SET()
    while pending:
        value = pending.pop()
        kind = _NATIVE_TYPE(value)
        if _seen_container(value, kind, seen):
            continue
        _admit_json_value(value, kind, pending)


def _seen_container(value: object, kind: type, seen: set[int]) -> bool:
    # Type identity cannot dispatch caller-owned metaclass equality.
    if kind is _NATIVE_DICT or kind is _NATIVE_LIST or kind is _NATIVE_TUPLE:
        identity = _NATIVE_ID(value)
        if identity in seen:
            return True
        seen.add(identity)
    return False


def _admit_json_mapping(value: dict, pending: list[object]) -> None:
    for key, child in value.items():
        if not _native_scalar_text(key):
            message = "arena report requires native Unicode JSON keys"
            raise _NATIVE_TYPE_ERROR(message)
        pending.append(child)


def _admit_json_value(value: object, kind: type, pending: list[object]) -> None:
    if _NATIVE_TYPE(value) is _NATIVE_DICT:
        _admit_json_mapping(value, pending)
    elif (
        _NATIVE_TYPE(value) is _NATIVE_LIST
        or _NATIVE_TYPE(value) is _NATIVE_TUPLE
    ):
        pending.extend(value)
    else:
        _admit_json_scalar(value, kind)


def _admit_json_scalar(value: object, kind: type) -> None:
    if kind is _NATIVE_STR:
        if not _native_scalar_text(value):
            message = "arena report requires Unicode scalar string values"
            raise _NATIVE_TYPE_ERROR(message)
    elif value is not None and not _native_numeric_or_bool(kind):
        message = "arena report requires native JSON values and containers"
        raise _NATIVE_TYPE_ERROR(message)


def _native_numeric_or_bool(kind: type) -> bool:
    return kind is _NATIVE_INT or kind is _NATIVE_FLOAT or kind is _NATIVE_BOOL


def _require_source_json_providers() -> None:
    """Reject any replaced JSON encoding primitive before report publication.

    A canonical provider mismatch raises the source-bound ValueError.

    """
    if (
        json.encoder.encode_basestring_ascii is not _CANONICAL_ASCII_ESCAPER
        or _NATIVE_GETATTR(json.encoder, _C_FACTORY_NAME)
        is not _CANONICAL_C_ENCODER_FACTORY
        or _NATIVE_GETATTR(json.encoder, _PY_FACTORY_NAME)
        is not _CANONICAL_PY_ITERATOR_FACTORY
    ):
        message = "arena report JSON source encoder provider changed"
        raise _NATIVE_VALUE_ERROR(message)


def _serialize_canonical_report(report: dict[str, Any]) -> str:
    """Corroborate canonical JSON and providers throughout serialization.

    Returns:
        Exact report text; no trailing record delimiter.

    """
    # Fully render strict JSON before touching stdout: even nested nonfinite
    # costs must not produce an invalid but apparently successful report.
    _admit_native_json(report)
    _require_source_json_providers()
    # Capture the report before invoking the replaceable public serializer.
    # It could mutate an otherwise native dict/list graph in place; if we
    # rendered source JSON afterward, all encoders could agree on the forged
    # post-mutation contents instead of the caller's original report.
    independent = "".join(_CANONICAL_JSON_CHUNKS(report))
    _require_source_json_providers()
    serialized = json.dumps(report, sort_keys=True, indent=2, allow_nan=False)
    # The replaceable writer can swap shared native iterator factories
    # or the ASCII escaper *during* its own call. Reattest before asking
    # later encoders to corroborate its result.
    _require_source_json_providers()
    if _NATIVE_TYPE(serialized) is not _NATIVE_STR:
        message = "arena report JSON encoder returned nonnative text"
        raise _NATIVE_TYPE_ERROR(message)
    # An exact string alone is not evidence that a serializer returned
    # this report: independently invoke the canonical encoder contract
    # before publishing even one byte to the output stream.
    canonical = json.JSONEncoder(
        sort_keys=True, indent=2, allow_nan=False
    ).encode(report)
    _require_source_json_providers()
    if _NATIVE_TYPE(canonical) is not _NATIVE_STR or serialized != canonical:
        message = "arena report JSON encoder returned a noncanonical record"
        raise _NATIVE_VALUE_ERROR(message)
    # json.dumps and json.JSONEncoder normally share a single replaceable
    # class. Agreement between both is not independent when that class is
    # substituted or its encoder methods are modified after module import.
    if (
        _NATIVE_TYPE(independent) is not _NATIVE_STR
        or serialized != independent
    ):
        message = "arena report JSON differs from canonical source encoding"
        raise _NATIVE_VALUE_ERROR(message)
    return serialized


def publish(report: dict[str, Any], stream: TextReportStream) -> None:
    """Write one complete JSON record with strict stream admission.

    An incomplete write or flush raises the source-bound ReportOutputError.

    """
    try:
        record = _serialize_canonical_report(report) + "\n"
    except _NATIVE_EXCEPTION as error:
        # A serializer dependency may fail unexpectedly; never format hooks
        # on a foreign failure or accept forged text before touching stdout.
        message = "arena report JSON serialization failed"
        raise _SOURCE_REPORT_OUTPUT_ERROR(message) from error
    try:
        written = stream.write(record)
    except _NATIVE_EXCEPTION as error:
        # Preserve the original exception without invoking its __str__ hook.
        message = "arena report stdout write failed"
        raise _SOURCE_REPORT_OUTPUT_ERROR(message) from error
    if _NATIVE_TYPE(written) is not _NATIVE_INT or written != _NATIVE_LEN(
        record
    ):
        _fail("arena report stdout write did not accept exact text length")
    _flush_complete(stream)
