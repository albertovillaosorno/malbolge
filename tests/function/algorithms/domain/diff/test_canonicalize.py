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
#   - Tests for generic canonical identity helpers.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Tests for generic canonical identity helpers."""

from __future__ import annotations

import builtins
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from collections.abc import Callable

from algorithms.diff import canonicalize as canonicalize_module
from algorithms.diff.canonicalize import CanonicalIdentityError
from algorithms.diff.canonicalize import canonicalize_text_identity
from algorithms.diff.canonicalize import collapse_ascii_whitespace
from algorithms.diff.canonicalize import normalize_line_endings
import pytest

_NORMALIZED_LINES = b"alpha\nbeta\ngamma\n"
_PRESERVED_SPACING = b"alpha  beta\n"


def _expect(condition: object, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def test_line_endings_normalize_without_other_changes() -> None:
    """Treat CRLF, CR, and LF as the same textual line boundary."""
    observed = normalize_line_endings(b"alpha\r\nbeta\rgamma\n")
    _expect(observed == _NORMALIZED_LINES, "line endings differ")


def test_ascii_whitespace_collapse_is_deterministic() -> None:
    """Ignore formatting only when a consumer explicitly selects the helper."""
    source = b"  alpha\t beta\r\n gamma  "
    expected = b"alpha beta gamma"
    _expect(collapse_ascii_whitespace(source) == expected, "collapse mismatch")
    _expect(
        canonicalize_text_identity(source, ignore_formatting=True) == expected,
        "identity helper ignored its formatting policy",
    )


def test_formatting_preservation_mode_keeps_spacing() -> None:
    """Line-ending normalization alone must not silently collapse spacing."""
    source = b"alpha  beta\r\n"
    observed = canonicalize_text_identity(source, ignore_formatting=False)
    _expect(observed == _PRESERVED_SPACING, "formatting changed unexpectedly")


class _DiscardedCanonicalBuffer:
    """Simulate a consumer-controlled byte accumulator."""

    def append(self, value: int) -> None:
        _ = value

    def __bool__(self) -> bool:
        return False

    def __bytes__(self) -> bytes:
        return b""


def test_canonicalization_ignores_late_bytearray_collector_swap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late builtin mutation cannot erase canonical source identity."""
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bytearray", _DiscardedCanonicalBuffer)
        observed = collapse_ascii_whitespace(b"alpha   beta")
    _expect(observed == b"alpha beta", "forged collector erased identity")


def test_canonicalization_ignores_late_bool_space_swap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Late builtin mutation cannot remove meaningful token boundaries."""
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bool", lambda _: False)
        observed = collapse_ascii_whitespace(b"alpha  beta")
    _expect(observed == b"alpha beta", "forged bool removed token boundary")


def test_late_bool_substitution_cannot_reclassify_formatting_policy(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A non-boolean policy value cannot become a boolean by builtin swap."""
    with monkeypatch.context() as patched:
        patched.setattr(builtins, "bool", int)
        with pytest.raises(CanonicalIdentityError, match="exact bool"):
            _ = canonicalize_text_identity(
                b"alpha", ignore_formatting=cast("bool", cast("object", 1))
            )


@pytest.mark.parametrize(
    "identity_helper",
    [normalize_line_endings, collapse_ascii_whitespace],
)
def test_canonicalization_rejects_foreign_bytes(
    identity_helper: Callable[[bytes], bytes],
) -> None:
    """Canonical content must not coerce arbitrary text or mutable buffers."""
    for invalid in ("text", bytearray(b"text"), None):
        with pytest.raises(CanonicalIdentityError, match="exact bytes"):
            _ = identity_helper(cast("bytes", cast("object", invalid)))


@pytest.mark.parametrize("ignore_formatting", [1, 0, "false", None, object()])
def test_canonicalization_rejects_foreign_formatting_policy(
    ignore_formatting: object,
) -> None:
    """Foreign policy values must not silently select identity semantics."""
    with pytest.raises(CanonicalIdentityError, match="exact bool"):
        _ = canonicalize_text_identity(
            b"alpha  beta\n",
            ignore_formatting=cast("bool", ignore_formatting),
        )


def test_canonicalization_text_entry_requires_exact_bytes() -> None:
    """Text identity admission rejects input without implicit coercion."""
    with pytest.raises(CanonicalIdentityError, match="exact bytes"):
        _ = canonicalize_text_identity(
            cast("bytes", cast("object", "not-bytes")),
            ignore_formatting=False,
        )


@pytest.mark.parametrize(
    "identity_helper",
    [normalize_line_endings, collapse_ascii_whitespace],
)
def test_canonicalization_rejects_late_type_spoofed_buffer(
    monkeypatch: pytest.MonkeyPatch,
    identity_helper: Callable[[bytes], bytes],
) -> None:
    """A forged exact-type verdict cannot admit mutable source bytes."""
    foreign = bytearray(b"alpha  beta\r\n")
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return bytes if value is foreign else native_type(value)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "type", forged_type)
        try:
            _ = identity_helper(cast("bytes", cast("object", foreign)))
        except CanonicalIdentityError:
            rejected = True
    assert rejected, "late type hook admitted mutable source bytes"


def test_formatting_policy_rejects_late_type_spoof(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A non-bool policy cannot select canonical source identity mode."""
    foreign = 1
    native_type = type
    rejected = False

    def forged_type(value: object) -> type:
        return bool if value is foreign else native_type(value)

    with monkeypatch.context() as patched:
        patched.setattr(builtins, "type", forged_type)
        try:
            _ = canonicalize_text_identity(
                b"alpha  beta",
                ignore_formatting=cast("bool", cast("object", foreign)),
            )
        except CanonicalIdentityError:
            rejected = True
    assert rejected, "late type hook admitted an integer formatting policy"


@pytest.mark.parametrize(
    ("route", "helper"),
    [
        ("collapse", "normalize_line_endings"),
        ("preserve", "normalize_line_endings"),
        ("ignore", "collapse_ascii_whitespace"),
    ],
)
def test_canonical_identity_ignores_late_helper_alias(
    monkeypatch: pytest.MonkeyPatch, route: str, helper: str
) -> None:
    """Canonical source bytes cannot be rewritten by a late helper alias."""
    source = b"  alpha\r\n beta  "
    if route == "collapse":
        expected = collapse_ascii_whitespace(source)
    else:
        expected = canonicalize_text_identity(
            source, ignore_formatting=(route == "ignore")
        )
    calls = 0

    def forged_helper(_data: bytes) -> bytes:
        nonlocal calls
        calls += 1
        return b""

    with monkeypatch.context() as patch:
        patch.setattr(canonicalize_module, helper, forged_helper)
        if route == "collapse":
            observed = collapse_ascii_whitespace(source)
        else:
            observed = canonicalize_text_identity(
                source, ignore_formatting=(route == "ignore")
            )
    assert observed == expected
    assert calls == 0, "late callback rewrote canonical source identity"


@pytest.mark.parametrize("ignore_formatting", [False, True])
def test_canonical_entry_rejects_foreign_bytes_after_late_helper_alias(
    monkeypatch: pytest.MonkeyPatch, *, ignore_formatting: bool
) -> None:
    """An injected converter cannot certify non-byte source identity."""
    with monkeypatch.context() as patch:
        patch.setattr(
            canonicalize_module, "normalize_line_endings", lambda _: b""
        )
        patch.setattr(
            canonicalize_module, "collapse_ascii_whitespace", lambda _: b""
        )
        with pytest.raises(CanonicalIdentityError, match="exact bytes"):
            _ = canonicalize_text_identity(
                cast("bytes", cast("object", "not bytes")),
                ignore_formatting=ignore_formatting,
            )


def test_canonical_policy_ignores_late_validator_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late policy callback cannot admit non-boolean formatting metadata."""
    with monkeypatch.context() as patch:
        patch.setattr(
            canonicalize_module, "_require_formatting_policy", lambda _: True
        )
        with pytest.raises(CanonicalIdentityError, match="exact bool"):
            _ = canonicalize_text_identity(
                b"source", ignore_formatting=cast("bool", cast("object", 1))
            )


@pytest.mark.parametrize("alias", [object, RuntimeError])
@pytest.mark.parametrize(
    "route", ["lines", "collapse", "preserve", "ignore", "policy"]
)
def test_canonical_identity_keeps_native_error_after_export_rebinding(
    monkeypatch: pytest.MonkeyPatch, alias: type[object], route: str
) -> None:
    """Late public exception aliases cannot redefine identity rejection."""
    invalid = cast("bytes", cast("object", "foreign text"))
    with monkeypatch.context() as patched:
        patched.setattr(canonicalize_module, "CanonicalIdentityError", alias)
        if route == "lines":
            with pytest.raises(CanonicalIdentityError):
                _ = normalize_line_endings(invalid)
        elif route == "collapse":
            with pytest.raises(CanonicalIdentityError):
                _ = collapse_ascii_whitespace(invalid)
        elif route == "preserve":
            with pytest.raises(CanonicalIdentityError):
                _ = canonicalize_text_identity(invalid, ignore_formatting=False)
        elif route == "ignore":
            with pytest.raises(CanonicalIdentityError):
                _ = canonicalize_text_identity(invalid, ignore_formatting=True)
        else:
            with pytest.raises(CanonicalIdentityError):
                _ = canonicalize_text_identity(
                    b"source", ignore_formatting=cast("bool", cast("object", 1))
                )
