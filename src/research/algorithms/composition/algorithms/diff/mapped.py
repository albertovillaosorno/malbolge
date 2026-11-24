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
#   - Generic canonical units mapped back to raw source byte spans.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Generic canonical units mapped back to raw source byte spans."""

from __future__ import annotations

import builtins
from dataclasses import dataclass
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from collections.abc import Callable
    from types import MemberDescriptorType

_ZERO = 0
# Preserve exact-record admission after untrusted domain callback execution.
_NATIVE_ANY = builtins.any
_NATIVE_ATTRIBUTE_ERROR = builtins.AttributeError
_NATIVE_TYPE = builtins.type
_NATIVE_BYTES = builtins.bytes
_NATIVE_INT = builtins.int
_NATIVE_LEN = builtins.len
_NATIVE_TUPLE = builtins.tuple


class MappedViewError(ValueError):
    """Raised when canonical-to-raw mapping metadata is malformed."""


# Preserve the native rejection type after consumer module alias changes.
_NATIVE_MAPPED_VIEW_ERROR = MappedViewError


@dataclass(frozen=True, slots=True, init=False)
class MappedUnit:
    """One canonical identity unit and its half-open raw byte span."""

    canonical: bytes
    raw_start: int
    raw_end: int

    def __init__(self, canonical: bytes, raw_start: int, raw_end: int) -> None:
        """Construct and validate through the original stored-field checker."""
        _UNIT_CANONICAL_SLOT.__set__(self, canonical)
        _UNIT_START_SLOT.__set__(self, raw_start)
        _UNIT_END_SLOT.__set__(self, raw_end)
        _MAPPED_UNIT_VALIDATOR(self)

    def __post_init__(self) -> None:
        """Reject empty canonical units or invalid raw ranges.

        Raise ``MappedViewError`` for invalid bytes or raw coordinates.

        """
        canonical, start, end = _stored_mapped_unit(self)
        if _NATIVE_TYPE(canonical) is not _NATIVE_BYTES or not canonical:
            message = "mapped canonical unit must be non-empty exact bytes"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        if (
            _NATIVE_TYPE(start) is not _NATIVE_INT
            or _NATIVE_TYPE(end) is not _NATIVE_INT
        ):
            message = "mapped raw coordinates must use exact integers"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        if start < _ZERO or end < start:
            message = "mapped raw span is invalid"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)


# Keep exact record identities independent of later consumer module aliases.
_NATIVE_UNIT_TYPE = MappedUnit

# Dataclass-generated initializers look up ``__post_init__`` on the class.
# Pin the original validation method so later class hooks cannot skip it.
_MAPPED_UNIT_VALIDATOR = cast(
    "Callable[[MappedUnit], None]", MappedUnit.__dict__["__post_init__"]
)

# Slotted frozen records still expose mutable class descriptors to callbacks.
# Preserve the initial storage readers before domain code can replace them.
_UNIT_CANONICAL_SLOT = cast(
    "MemberDescriptorType", MappedUnit.__dict__["canonical"]
)
_UNIT_START_SLOT = cast(
    "MemberDescriptorType", MappedUnit.__dict__["raw_start"]
)
_UNIT_END_SLOT = cast("MemberDescriptorType", MappedUnit.__dict__["raw_end"])


def _stored_mapped_unit(unit: MappedUnit) -> tuple[bytes, int, int]:
    """Read raw original slots only inside an already validating boundary.

    Returns:
        Canonical bytes and raw span coordinates.

    """
    return (
        cast("bytes", _UNIT_CANONICAL_SLOT.__get__(unit, _NATIVE_UNIT_TYPE)),
        cast("int", _UNIT_START_SLOT.__get__(unit, _NATIVE_UNIT_TYPE)),
        cast("int", _UNIT_END_SLOT.__get__(unit, _NATIVE_UNIT_TYPE)),
    )


def read_mapped_unit(unit: MappedUnit) -> tuple[bytes, int, int]:
    """Validate native unit storage before exposing canonical span evidence.

    Returns:
        Validated canonical bytes and raw span coordinates.

    """
    if _NATIVE_TYPE(unit) is not _NATIVE_UNIT_TYPE:
        message = "mapped unit reader requires the exact MappedUnit type"
        raise _NATIVE_MAPPED_VIEW_ERROR(message)
    try:
        _MAPPED_UNIT_VALIDATOR(unit)
    except _NATIVE_ATTRIBUTE_ERROR as error:
        message = "mapped unit reader has incomplete native metadata"
        raise _NATIVE_MAPPED_VIEW_ERROR(message) from error
    return _stored_mapped_unit(unit)


def _validate_view_units(raw: bytes, units: tuple[MappedUnit, ...]) -> None:
    previous_end = _ZERO
    for unit in units:
        # Exact unit type does not prove its native constructor was invoked.
        try:
            _MAPPED_UNIT_VALIDATOR(unit)
        except _NATIVE_ATTRIBUTE_ERROR as error:
            message = "mapped view contains an incomplete native unit"
            raise _NATIVE_MAPPED_VIEW_ERROR(message) from error
        _, start, end = _stored_mapped_unit(unit)
        if end > _NATIVE_LEN(raw):
            message = "mapped unit escapes raw source bytes"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        if start < previous_end:
            message = "mapped units overlap or reorder raw source spans"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        previous_end = end


@dataclass(frozen=True, slots=True, init=False)
class MappedView:
    """Raw source bytes plus sorted non-overlapping canonical units."""

    raw: bytes
    units: tuple[MappedUnit, ...]

    def __init__(self, raw: bytes, units: tuple[MappedUnit, ...]) -> None:
        """Construct and validate through the original stored-field checker."""
        _VIEW_RAW_SLOT.__set__(self, raw)
        _VIEW_UNITS_SLOT.__set__(self, units)
        _MAPPED_VIEW_VALIDATOR(self)

    def __post_init__(self) -> None:
        """Require spans to stay inside raw bytes and remain ordered.

        Raise ``MappedViewError`` if a unit escapes or overlaps a prior unit.

        """
        raw, units = _stored_mapped_view(self)
        if _NATIVE_TYPE(raw) is not _NATIVE_BYTES:
            message = "mapped raw source must use exact bytes"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        if _NATIVE_TYPE(units) is not _NATIVE_TUPLE:
            message = "mapped units must use the exact immutable tuple type"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        if _NATIVE_ANY(
            _NATIVE_TYPE(unit) is not _NATIVE_UNIT_TYPE for unit in units
        ):
            message = "mapped view contains a foreign unit record"
            raise _NATIVE_MAPPED_VIEW_ERROR(message)
        _validate_view_units(raw, units)

    @property
    def canonical(self) -> bytes:
        """Concatenated canonical identity stream."""
        _revalidate_view(self)
        return b"".join(
            _stored_mapped_unit(unit)[0]
            for unit in _stored_mapped_view(self)[1]
        )

    @property
    def keys(self) -> tuple[bytes, ...]:
        """Canonical unit sequence for placement matching."""
        _revalidate_view(self)
        return _NATIVE_TUPLE(
            _stored_mapped_unit(unit)[0]
            for unit in _stored_mapped_view(self)[1]
        )


_NATIVE_VIEW_TYPE = MappedView

_MAPPED_VIEW_VALIDATOR = cast(
    "Callable[[MappedView], None]", MappedView.__dict__["__post_init__"]
)
_VIEW_RAW_SLOT = cast("MemberDescriptorType", MappedView.__dict__["raw"])
_VIEW_UNITS_SLOT = cast("MemberDescriptorType", MappedView.__dict__["units"])


def _revalidate_view(view: MappedView) -> None:
    """Verify exact native view storage before serving canonical identity."""
    if _NATIVE_TYPE(view) is not _NATIVE_VIEW_TYPE:
        message = "mapped view requires the exact MappedView type"
        raise _NATIVE_MAPPED_VIEW_ERROR(message)
    try:
        _MAPPED_VIEW_VALIDATOR(view)
    except _NATIVE_ATTRIBUTE_ERROR as error:
        message = "mapped view has incomplete native metadata"
        raise _NATIVE_MAPPED_VIEW_ERROR(message) from error


def _stored_mapped_view(
    view: MappedView,
) -> tuple[bytes, tuple[MappedUnit, ...]]:
    """Read original slots only inside a validating mapped-view boundary.

    Returns:
        Raw source bytes and canonical units.

    """
    return (
        cast("bytes", _VIEW_RAW_SLOT.__get__(view, _NATIVE_VIEW_TYPE)),
        cast(
            "tuple[MappedUnit, ...]",
            _VIEW_UNITS_SLOT.__get__(view, _NATIVE_VIEW_TYPE),
        ),
    )


def read_mapped_view(view: MappedView) -> tuple[bytes, tuple[MappedUnit, ...]]:
    """Validate a native view before exposing its source and canonical units.

    Returns:
        Validated source bytes and canonical units.

    """
    if _NATIVE_TYPE(view) is not _NATIVE_VIEW_TYPE:
        message = "mapped view reader requires the exact MappedView type"
        raise _NATIVE_MAPPED_VIEW_ERROR(message)
    _revalidate_view(view)
    return _stored_mapped_view(view)
