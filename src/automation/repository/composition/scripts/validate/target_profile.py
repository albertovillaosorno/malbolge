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
#   - Validate the closed repository-owned Malbolge target-profile document.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Validate the closed repository-owned Malbolge target-profile document."""

from __future__ import annotations

from contextlib import suppress
from dataclasses import dataclass
import hashlib
import io
import json
from math import isnan
import os
from pathlib import Path
from stat import S_ISREG
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from typing import TextIO

if __package__ in {None, ""}:
    composition_root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(composition_root))

from scripts.repository_root import repository_root

ROOT = repository_root(Path(__file__))
DEFAULT_PROFILE = ROOT / "malbolge.json"
RUST_PROJECTION = (
    ROOT / "src/runtime/virtual-machine/domain" / "profile_generated.rs"
)
RUST_SEMANTIC_WIDTH_PROJECTION = (
    ROOT
    / "src/runtime/virtual-machine/contract"
    / "semantic_width_generated.rs"
)
FINGERPRINT_MANIFEST = (
    ROOT
    / "src/interoperability/profile-compatibility/contract"
    / "profile-fingerprints.json"
)
HISTORICAL_PROFILE = "malbolge-1998"
CURRENT_PROFILE_ID = "malbolge-2026"
CURRENT_VERSION = "2026"
SCHEMA_VERSION = 2
MAX_DOCUMENT_BYTES = 1024 * 1024
_NATIVE_JSON_DECODER = json.JSONDecoder
_NATIVE_JSON_ENCODER = json.JSONEncoder
_NATIVE_JSON_SCALAR_TYPES = (bool, int, float, str, type(None))
_NATIVE_HOST_ERRORS = (OSError, ValueError, TypeError, RuntimeError)
_JSON_PAIR_LENGTH = 2
CURRENT_KIND = "current"
HISTORICAL_KIND = "historical-conformance"
VERSIONED_KIND = "versioned"
MEMORY_MODEL = "single-word-modular"
GUEST_ORDER = "sequential"
INPUT_INSTRUCTION = "/"
OUTPUT_INSTRUCTION = "<"
IO_INSTRUCTIONS = frozenset({INPUT_INSTRUCTION, OUTPUT_INSTRUCTION})
OUTPUT_MODULUS = 256
HISTORICAL_WORDS = 59_049
HISTORICAL_EOF = 59_048
TERNARY_RADIX = 3
HISTORICAL_VERSION = "1998"
PROFILE_CANONICALIZATION = "malbolge-profile-v1"
PROFILE_FINGERPRINT_PREFIX = f"{PROFILE_CANONICALIZATION}:sha256:"
# Frozen from the originally published v2 manifest. Never consult the generated
# manifest at validation time: it must not become a mutable identity authority.
PUBLISHED_VERSIONED_FINGERPRINTS = {
    "malbolge-2026.1": (
        "malbolge-profile-v1:sha256:"
        "e72da529edefea13c4855b83decf61593d3ad64e5231c4911a2391cbd7567204"
    ),
    "malbolge-2026.2": (
        "malbolge-profile-v1:sha256:"
        "e33e1488162dffdc8bad9102df8eed3f8aac294d057b4f7ad7a389906963fc50"
    ),
    "malbolge-2026.3": (
        "malbolge-profile-v1:sha256:"
        "14de1b012b349930ca3e8c01b37b126c4e7f274c1bbcacd31b4b82523e0f4230"
    ),
}
CUSTOM_PROFILE_SCHEMA_VERSION = 1
ASCII_SPACE = 0x20
ASCII_TILDE = 0x7E
BACKSLASH = "\\"
DOUBLE_QUOTE = '"'

TOP_LEVEL_KEYS = frozenset({
    "current_profile",
    "profiles",
    "schema_version",
    "semantic_width_model",
})
PROFILE_KEYS = frozenset({"kind", "memory", "semantics", "version", "word"})
PROFILE_DEFINITION_KEYS = frozenset({"memory", "semantics", "version", "word"})
CUSTOM_PROFILE_KEYS = frozenset({
    "profile",
    "profile_id",
    "schema_version",
    "target_schema_version",
})
WORD_KEYS = frozenset({"modulus", "radix", "trits"})
MEMORY_KEYS = frozenset({"model", "words"})
SEMANTIC_KEYS = frozenset({
    "crazy_operation",
    "deterministic",
    "eof_word",
    "guest_order",
    "input_instruction",
    "output_instruction",
    "output_modulus",
    "post_instruction_encryption",
    "rotate",
    "self_modification",
})
SEMANTIC_CORE_KEYS = SEMANTIC_KEYS - {
    "eof_word",
    "input_instruction",
    "output_instruction",
}
SEMANTIC_WIDTH_MODEL_KEYS = frozenset({
    "chunk_trits",
    "maximum_trits",
    "minimum_trits",
    "partial_chunk_padding",
    "radix",
    "result_projection",
})
ZERO_HIGH_TRITS = "zero-high-trits"
MOD_SEMANTIC_WIDTH = "mod-semantic-width"

type JsonScalar = bool | int | float | str | None
type JsonValue = JsonScalar | list[JsonValue] | dict[str, JsonValue]
type JsonObject = dict[str, JsonValue]


@dataclass(frozen=True, slots=True)
class SemanticWidthModel:
    """Repository-wide parametric semantic-width arithmetic contract."""

    chunk_trits: int
    maximum_trits: int | None
    minimum_trits: int
    partial_chunk_padding: str
    radix: int
    result_projection: str

    def admits(self, word_trits: int) -> bool:
        """Return whether one semantic width belongs to the model.

        Returns:
            True exactly for widths inside the repository semantic domain.

        """
        if type(word_trits) is not int or word_trits < self.minimum_trits:
            return False
        return self.maximum_trits is None or word_trits <= self.maximum_trits

    def chunk_count(self, word_trits: int) -> int:
        """Return the number of fixed-width arithmetic chunks.

        Returns:
            `ceil(word_trits / chunk_trits)` for an admitted semantic width.

        """
        if not self.admits(word_trits):
            _fail(f"semantic width {word_trits} is outside the width model")
        return (word_trits + self.chunk_trits - 1) // self.chunk_trits

    def padded_trits(self, word_trits: int) -> int:
        """Return the physical width after final-chunk zero-padding.

        Returns:
            Smallest chunk-width multiple not below the semantic width.

        """
        return self.chunk_count(word_trits) * self.chunk_trits

    def chunk_widths(self, word_trits: int) -> tuple[int, ...]:
        """Return native semantic trits carried by each physical chunk.

        Returns:
            Complete chunk widths plus the final native residual width.

        """
        count = self.chunk_count(word_trits)
        residual = word_trits - ((count - 1) * self.chunk_trits)
        return ((self.chunk_trits,) * (count - 1)) + (residual,)


@dataclass(frozen=True, slots=True)
class TargetProfileGeometry:
    """Canonical execution geometry for one target-profile identity."""

    eof_word: int
    input_instruction: str
    memory_words: int
    output_instruction: str
    profile_id: str
    word_modulus: int
    word_trits: int


class ProfileValidationError(ValueError):
    """Deterministic target-profile schema or invariant failure."""


class ProfileFingerprintMismatchError(ProfileValidationError):
    """External profile fingerprint disagrees with artifact identity."""

    def __init__(self, profile_id: str, expected: str, observed: str) -> None:
        """Build one stable mismatch diagnostic."""
        message = " ".join((
            "MALBOLGE-PROFILE-ID-001",
            f"profile={profile_id}",
            f"expected={expected}",
            f"observed={observed}",
        ))
        super().__init__(message)


def _fail(message: str) -> Never:
    raise ProfileValidationError(message)


def _source_bound_json_text(document: JsonObject, *, pretty: bool) -> str:
    """Require canonical JSON from an import-bound encoder, not public hooks.

    Returns:
        The independently verified JSON text.

    Raises:
        ProfileValidationError: Encoding or receipt comparison failed.

    """
    try:
        source, observed = _encode_profile_json(document, pretty=pretty)
    except ProfileValidationError:
        raise
    except Exception as error:
        raise ProfileValidationError(
            f"profile JSON writer failed: {type(error).__name__}"
        ) from error
    if (
        type(source) is not str
        or type(observed) is not str
        or source != observed
    ):
        _fail("profile JSON writer differs from source")
    return source


def _encode_profile_json(
    document: JsonObject, *, pretty: bool
) -> tuple[str, str]:
    if pretty:
        source = _NATIVE_JSON_ENCODER(indent=2, sort_keys=True).encode(document)
        observed = json.dumps(document, indent=2, sort_keys=True)
    else:
        source = _NATIVE_JSON_ENCODER(
            allow_nan=False,
            ensure_ascii=True,
            separators=(",", ":"),
            sort_keys=True,
        ).encode(document)
        observed = json.dumps(
            document,
            allow_nan=False,
            ensure_ascii=True,
            separators=(",", ":"),
            sort_keys=True,
        )
    return source, observed


def _expect_exact_keys(
    value: JsonObject,
    expected: frozenset[str],
    context: str,
) -> None:
    observed = frozenset(value)
    if observed != expected:
        missing = sorted(expected - observed)
        unknown = sorted(observed - expected)
        _fail(f"{context} keys differ: missing={missing}, unknown={unknown}")


def _expect_int(value: JsonValue, context: str) -> int:
    if type(value) is not int:
        _fail(f"{context} must be an integer")
    return value


def _expect_mapping(value: object, context: str) -> JsonObject:
    if type(value) is not dict:
        _fail(f"{context} must be an object (exact native dict required)")
    raw = cast("dict[object, object]", value)
    result: JsonObject = {}
    for key, item in raw.items():
        if type(key) is not str:
            _fail(f"{context} contains a non-native string key")
        result[key] = cast("JsonValue", item)
    return result


def _expect_string(value: JsonValue, context: str) -> str:
    if type(value) is not str or not value:
        _fail(f"{context} must be a non-empty string")
    return value


def _reject_duplicate_pairs(pairs: list[tuple[str, object]]) -> JsonObject:
    if type(pairs) is not list:
        _fail("JSON object pairs must be a native list")
    result: JsonObject = {}
    for pair in pairs:
        key, value = _native_json_pair(pair)
        if key in result:
            _fail(f"duplicate JSON key: {key}")
        result[key] = cast("JsonValue", value)
    return result


def _native_json_pair(pair: object) -> tuple[str, object]:
    if type(pair) is not tuple:
        _fail("JSON object entry must be a native key-value pair")
    members = cast("tuple[object, ...]", pair)
    if len(members) != _JSON_PAIR_LENGTH:
        _fail("JSON object entry must be a native key-value pair")
    key, value = members
    if type(key) is not str:
        _fail("JSON object key must be a native string")
    return key, value


def _same_native_mapping(actual: object, expected: object) -> bool:
    native_actual = cast("dict[object, object]", actual)
    native_expected = cast("dict[object, object]", expected)
    # Reject non-native key types before probing any dictionary key.
    if any(type(key) is not str for key in native_actual):
        _fail("target profile document contains a non-native string key")
    return len(native_actual) == len(native_expected) and all(
        key in native_actual and _same_native_json(native_actual[key], item)
        for key, item in native_expected.items()
    )


def _same_native_value(actual: object, expected: object) -> bool:
    kind = type(expected)
    if kind is list:
        native_actual = cast("list[object]", actual)
        native_expected = cast("list[object]", expected)
        return len(native_actual) == len(native_expected) and all(
            map(_same_native_json, native_actual, native_expected, strict=True)
        )
    if kind is float and isnan(cast("float", expected)):
        return isnan(cast("float", actual))
    return kind in _NATIVE_JSON_SCALAR_TYPES and actual == expected


def _same_native_json(actual: object, expected: object) -> bool:
    """Compare source-derived JSON values without invoking foreign hooks.

    Returns:
        Whether the exact native values agree recursively.

    """
    kind = type(expected)
    if type(actual) is not kind:
        if kind is dict and isinstance(actual, dict):
            message = "target profile nested value must be an object"
            _fail(f"{message} (exact native dict required)")
        return False
    if kind is dict:
        return _same_native_mapping(actual, expected)
    return _same_native_value(actual, expected)


def _decode_public_json(text: str) -> JsonObject:
    decoder = json.loads
    try:
        parsed = cast(
            "object",
            decoder(text, object_pairs_hook=_reject_duplicate_pairs),
        )
    except ProfileValidationError:
        # Preserve the duplicate-key diagnostic raised by our object hook.
        raise
    except json.JSONDecodeError as error:
        detail = (
            str(error)
            if type(error) is json.JSONDecodeError
            else type(error).__name__
        )
        raise ProfileValidationError(f"invalid JSON: {detail}") from error
    except (ValueError, RecursionError) as error:
        message = "invalid JSON exceeds host parser capacity"
        raise ProfileValidationError(message) from error
    except (TypeError, RuntimeError) as error:
        message = "invalid JSON host parser failure"
        raise ProfileValidationError(message) from error
    return _expect_mapping(parsed, "target profile document")


def _corroborate_profile_json(text: str, document: JsonObject) -> JsonObject:
    # A bound json.loads still resolves the public JSONDecoder class at call
    # time. Decode the original bytes through the import-bound class too: a
    # jointly replaced or self-restoring provider cannot forge agreement.
    try:
        source = cast(
            "object",
            _NATIVE_JSON_DECODER(
                object_pairs_hook=_reject_duplicate_pairs
            ).decode(text),
        )
        equivalent = _same_native_json(document, source)
    except ProfileValidationError:
        raise
    except json.JSONDecodeError as error:
        detail = (
            str(error)
            if type(error) is json.JSONDecodeError
            else type(error).__name__
        )
        raise ProfileValidationError(f"invalid JSON: {detail}") from error
    except (TypeError, ValueError, RecursionError, RuntimeError) as error:
        message = "target profile JSON decoder provider differs from source"
        raise ProfileValidationError(message) from error
    if not equivalent:
        _fail("target profile JSON decoder provider differs from source")
    # Never return an untrusted decoder's mutable alias, even if equivalent.
    return _expect_mapping(source, "target profile document")


def loads_document(text: str) -> JsonObject:
    """Parse one profile document while rejecting duplicate object keys.

    Returns:
        The parsed top-level target-profile object.

    """
    if type(text) is not str:
        _fail("target-profile JSON text must use the exact string type")
    return _corroborate_profile_json(text, _decode_public_json(text))


def _validated_profile_path(value: object) -> Path:
    if not isinstance(value, Path):
        _fail("target-profile path must use pathlib Path")
    return value


def _profile_identity(status: object) -> tuple[int, int, int, int, int]:
    """Require regular input and retain mutation/replacement evidence.

    Returns:
        Device, inode, size, mtime, and ctime for one regular input.

    """
    if type(status) is not os.stat_result:
        _fail("target-profile document requires native stat receipt")
    if not S_ISREG(status.st_mode):
        _fail("target-profile document must be a regular file")
    if status.st_size > MAX_DOCUMENT_BYTES:
        _fail("target-profile document exceeds byte limit")
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _require_profile_unredirected(path: Path) -> None:
    """Require exact host booleans before deciding whether a path redirects."""
    symlink = path.is_symlink()
    if type(symlink) is not bool:
        _fail("target-profile document requires native redirect receipt")
    if symlink:
        _fail("target-profile document path must not redirect")
    junction = path.is_junction()
    if type(junction) is not bool:
        _fail("target-profile document requires native redirect receipt")
    if junction:
        _fail("target-profile document path must not redirect")


def _check_profile_parents(path: Path) -> None:
    """Do not admit profile document paths through redirected directories."""
    for parent in path.parents:
        _require_profile_unredirected(parent)


def _profile_descriptor(value: object) -> int:
    """Reject forged or unbound descriptors before native file operations.

    Returns:
        The admitted native descriptor.

    """
    if type(value) is not int or value < 0:
        _fail("target-profile document requires native descriptor")
    return value


def _read_profile_bytes(path: Path) -> bytes:
    """Read one bounded no-follow profile snapshot and recheck its identity.

    Returns:
        Exact stable regular-file bytes.

    """
    _check_profile_parents(path)
    admitted = path.lstat()
    expected = _profile_identity(admitted)
    _require_profile_unredirected(path)
    descriptor = _open_profile_descriptor(path)
    stream = _open_profile_stream(descriptor)
    with stream:
        data = _read_admitted_profile(stream, path, expected)
    _check_profile_parents(path)
    return data


def _open_profile_descriptor(path: Path) -> int:
    flags = (
        os.O_RDONLY
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
        | getattr(os, "O_BINARY", 0)
    )
    return _profile_descriptor(os.open(path, flags))


def _open_profile_stream(descriptor: int) -> io.BufferedReader:
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        # Wrapping failure leaves the private descriptor owned by this reader.
        with suppress(OSError):
            os.close(descriptor)
        raise
    if type(stream) is not io.BufferedReader:
        _reject_profile_stream(descriptor)
    if not _profile_stream_owns_descriptor(stream, descriptor):
        _reject_profile_stream(descriptor)
    return stream


def _reject_profile_stream(descriptor: int) -> Never:
    # A foreign wrapper may own a different raw fd: close ours only.
    with suppress(OSError):
        os.close(descriptor)
    _fail("target-profile document requires native stream receipt")


def _profile_stream_owns_descriptor(
    stream: io.BufferedReader, descriptor: int
) -> bool:
    raw = stream.raw
    if type(raw) is not io.FileIO:
        return False
    if type(raw.name) is not int or raw.name != descriptor:
        return False
    return raw.fileno() == descriptor and stream.fileno() == descriptor


def _read_admitted_profile(
    stream: io.BufferedReader,
    path: Path,
    expected: tuple[int, int, int, int, int],
) -> bytes:
    if (
        _profile_identity(os.fstat(_profile_descriptor(stream.fileno())))
        != expected
    ):
        _fail("target-profile document changed before read")
    data = stream.read(MAX_DOCUMENT_BYTES + 1)
    if type(data) is not bytes:
        _fail("target-profile document requires native byte receipt")
    if (
        len(data) != expected[2]
        or _profile_identity(os.fstat(_profile_descriptor(stream.fileno())))
        != expected
        or _profile_identity(path.lstat()) != expected
    ):
        _fail("target-profile document changed during read")
    return data


def load_document(path: Path) -> JsonObject:
    """Load one stable regular UTF-8 target-profile document from disk.

    Returns:
        The parsed top-level target-profile object.

    Raises:
        ProfileValidationError: The document could not be read or decoded.

    """
    admitted_path = _validated_profile_path(path)
    try:
        text = _read_profile_bytes(admitted_path).decode("utf-8-sig")
    except ProfileValidationError:
        raise
    except UnicodeDecodeError as error:
        detail = (
            str(error)
            if type(error) is UnicodeDecodeError
            else "foreign Unicode decoder failure"
        )
        raise ProfileValidationError(
            f"invalid target-profile UTF-8: {detail}"
        ) from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        # Only exact native exceptions can supply trusted diagnostic text.
        detail = (
            str(error)
            if type(error) in _NATIVE_HOST_ERRORS
            else type(error).__name__
        )
        raise ProfileValidationError(
            f"failed to read target-profile document {path}: {detail}"
        ) from error
    return loads_document(text)


def _validate_memory(value: JsonValue, context: str) -> int:
    memory = _expect_mapping(value, context)
    _expect_exact_keys(memory, MEMORY_KEYS, context)
    model = _expect_string(memory["model"], f"{context}.model")
    if model != MEMORY_MODEL:
        _fail(f"{context}.model is unsupported by schema v{SCHEMA_VERSION}")
    words = _expect_int(memory["words"], f"{context}.words")
    if words <= 0:
        _fail(f"{context}.words must be positive")
    return words


def _validate_semantic_flags(semantics: JsonObject, context: str) -> None:
    if semantics["guest_order"] != GUEST_ORDER:
        _fail(f"{context}.guest_order must be {GUEST_ORDER}")
    required_true = (
        "crazy_operation",
        "deterministic",
        "post_instruction_encryption",
        "rotate",
        "self_modification",
    )
    for key in required_true:
        if semantics[key] is not True:
            _fail(f"{context}.{key} must be true")


def _validate_semantic_io(semantics: JsonObject, context: str) -> None:
    input_instruction = _expect_string(
        semantics["input_instruction"],
        f"{context}.input_instruction",
    )
    output_instruction = _expect_string(
        semantics["output_instruction"],
        f"{context}.output_instruction",
    )
    if frozenset((input_instruction, output_instruction)) != IO_INSTRUCTIONS:
        _fail(
            f"{context} I/O instructions must assign '<' and '/' exactly once"
        )
    eof_word = _expect_int(semantics["eof_word"], f"{context}.eof_word")
    if eof_word < 0:
        _fail(f"{context}.eof_word must be non-negative")
    output_modulus = _expect_int(
        semantics["output_modulus"],
        f"{context}.output_modulus",
    )
    if output_modulus != OUTPUT_MODULUS:
        _fail(f"{context}.output_modulus must be {OUTPUT_MODULUS}")


def _validate_semantics(value: JsonValue, context: str) -> JsonObject:
    semantics = _expect_mapping(value, context)
    _expect_exact_keys(semantics, SEMANTIC_KEYS, context)
    _validate_semantic_flags(semantics, context)
    _validate_semantic_io(semantics, context)
    return semantics


def _optional_maximum_trits(
    model: JsonObject,
    context: str,
) -> int | None:
    value = model["maximum_trits"]
    if value is None:
        return None
    return _expect_int(value, f"{context}.maximum_trits")


def _validate_width_model_bounds(
    model: SemanticWidthModel,
    context: str,
) -> None:
    if model.radix != TERNARY_RADIX:
        _fail(f"{context}.radix must be ternary")
    if model.minimum_trits <= 0:
        _fail(f"{context}.minimum_trits must be positive")
    if model.chunk_trits <= 0:
        _fail(f"{context}.chunk_trits must be positive")
    if (
        model.maximum_trits is not None
        and model.maximum_trits < model.minimum_trits
    ):
        _fail(f"{context}.maximum_trits must be null or >= minimum_trits")


def _validate_width_model_modes(
    model: SemanticWidthModel,
    context: str,
) -> None:
    if model.partial_chunk_padding != ZERO_HIGH_TRITS:
        _fail(f"{context}.partial_chunk_padding must be {ZERO_HIGH_TRITS}")
    if model.result_projection != MOD_SEMANTIC_WIDTH:
        _fail(f"{context}.result_projection must be {MOD_SEMANTIC_WIDTH}")


def _validate_semantic_width_model(value: JsonValue) -> SemanticWidthModel:
    context = "semantic_width_model"
    model = _expect_mapping(value, context)
    _expect_exact_keys(model, SEMANTIC_WIDTH_MODEL_KEYS, context)
    radix = _expect_int(model["radix"], f"{context}.radix")
    minimum_trits = _expect_int(
        model["minimum_trits"], f"{context}.minimum_trits"
    )
    chunk_trits = _expect_int(model["chunk_trits"], f"{context}.chunk_trits")
    maximum_trits = _optional_maximum_trits(model, context)
    padding = _expect_string(
        model["partial_chunk_padding"],
        f"{context}.partial_chunk_padding",
    )
    projection = _expect_string(
        model["result_projection"],
        f"{context}.result_projection",
    )
    admitted = SemanticWidthModel(
        chunk_trits=chunk_trits,
        maximum_trits=maximum_trits,
        minimum_trits=minimum_trits,
        partial_chunk_padding=padding,
        radix=radix,
        result_projection=projection,
    )
    _validate_width_model_bounds(admitted, context)
    _validate_width_model_modes(admitted, context)
    return admitted


def semantic_width_model(
    document: JsonObject | None = None,
) -> SemanticWidthModel:
    """Return the validated repository semantic-width arithmetic model.

    Returns:
        Closed, validated chunking and semantic-width policy.

    """
    canonical = load_document(DEFAULT_PROFILE) if document is None else document
    admitted = _expect_mapping(canonical, "target profile document")
    validate_document(admitted)
    return _validate_semantic_width_model(admitted["semantic_width_model"])


def _validate_word(value: JsonValue, context: str) -> int:
    word = _expect_mapping(value, context)
    _expect_exact_keys(word, WORD_KEYS, context)
    radix = _expect_int(word["radix"], f"{context}.radix")
    trits = _expect_int(word["trits"], f"{context}.trits")
    modulus = _expect_int(word["modulus"], f"{context}.modulus")
    if radix != TERNARY_RADIX:
        _fail(f"{context}.radix must be ternary")
    if trits <= 0:
        _fail(f"{context}.trits must be positive")
    # Every positive 3**trits needs more than `trits` binary digits.
    # Reject impossible geometry before evaluating an attacker-sized power.
    if modulus <= 0 or trits >= modulus.bit_length():
        _fail(f"{context}.modulus must equal radix**trits")
    if modulus != radix**trits:
        _fail(f"{context}.modulus must equal radix**trits")
    return modulus


def _validate_profile(profile_id: str, value: JsonValue) -> JsonObject:
    context = f"profiles.{profile_id}"
    profile = _expect_mapping(value, context)
    _expect_exact_keys(profile, PROFILE_KEYS, context)
    _ = _expect_string(profile["version"], f"{context}.version")
    kind = _expect_string(profile["kind"], f"{context}.kind")
    admitted_kinds = {CURRENT_KIND, HISTORICAL_KIND, VERSIONED_KIND}
    if kind not in admitted_kinds:
        _fail(f"{context}.kind is not admitted")
    modulus = _validate_word(profile["word"], f"{context}.word")
    words = _validate_memory(profile["memory"], f"{context}.memory")
    if words != modulus:
        _fail(f"{context}.memory.words must equal word modulus")
    semantics = _validate_semantics(
        profile["semantics"],
        f"{context}.semantics",
    )
    eof_word = _expect_int(
        semantics["eof_word"],
        f"{context}.semantics.eof_word",
    )
    if eof_word != modulus - 1:
        _fail(f"{context}.semantics.eof_word must equal word maximum")
    return profile


def _validate_historical_storage(profile: JsonObject) -> None:
    historical_word: JsonObject = {
        "modulus": HISTORICAL_WORDS,
        "radix": TERNARY_RADIX,
        "trits": 10,
    }
    if profile["word"] != historical_word:
        _fail(f"{HISTORICAL_PROFILE} word model changed")
    historical_memory: JsonObject = {
        "model": MEMORY_MODEL,
        "words": HISTORICAL_WORDS,
    }
    if profile["memory"] != historical_memory:
        _fail(f"{HISTORICAL_PROFILE} memory model changed")


def _validate_historical_semantics(profile: JsonObject) -> None:
    semantics = _expect_mapping(profile["semantics"], "historical semantics")
    if semantics["eof_word"] != HISTORICAL_EOF:
        _fail(f"{HISTORICAL_PROFILE} EOF word changed")
    if semantics["input_instruction"] != INPUT_INSTRUCTION:
        _fail(f"{HISTORICAL_PROFILE} input instruction changed")
    if semantics["output_instruction"] != OUTPUT_INSTRUCTION:
        _fail(f"{HISTORICAL_PROFILE} output instruction changed")


def _validate_historical(profile: JsonObject) -> None:
    if profile["kind"] != HISTORICAL_KIND:
        _fail(f"{HISTORICAL_PROFILE} must be {HISTORICAL_KIND}")
    if profile["version"] != HISTORICAL_VERSION:
        _fail(f"{HISTORICAL_PROFILE} version must be {HISTORICAL_VERSION}")
    _validate_historical_storage(profile)
    _validate_historical_semantics(profile)


def _semantic_core(profile: JsonObject) -> JsonObject:
    semantics = _expect_mapping(profile["semantics"], "profile semantics")
    return {key: semantics[key] for key in SEMANTIC_CORE_KEYS}


def _current_profile_ids(
    validated: dict[str, JsonObject],
) -> list[str]:
    return sorted(
        profile_id
        for profile_id, profile in validated.items()
        if profile["kind"] == CURRENT_KIND
    )


def _validate_semantic_cores(
    validated: dict[str, JsonObject],
    historical: JsonObject,
) -> None:
    historical_core = _semantic_core(historical)
    for profile_id, profile in validated.items():
        if (
            profile_id != HISTORICAL_PROFILE
            and _semantic_core(profile) != historical_core
        ):
            _fail(f"schema v2 profile {profile_id} changed semantic core")


def _validate_current_profile(
    current_profile: str,
    current: JsonObject,
) -> None:
    if current_profile != CURRENT_PROFILE_ID:
        _fail(f"current_profile must be {CURRENT_PROFILE_ID}")
    if current["kind"] != CURRENT_KIND:
        _fail(f"current_profile must have kind={CURRENT_KIND}")
    if current["version"] != CURRENT_VERSION:
        _fail(f"{CURRENT_PROFILE_ID} version must be {CURRENT_VERSION}")


def _validate_published_profiles(validated: dict[str, JsonObject]) -> None:
    """Keep released versioned identities present and exact in schema v2."""
    for profile_id, expected in PUBLISHED_VERSIONED_FINGERPRINTS.items():
        profile = validated.get(profile_id)
        if profile is None:
            _fail(f"published profile missing: {profile_id}")
        if profile["kind"] != VERSIONED_KIND:
            _fail(f"published profile kind changed: {profile_id}")
        observed = _fingerprint_identity(profile_id, profile, SCHEMA_VERSION)
        if observed != expected:
            _fail(f"published profile identity changed: {profile_id}")


def _validate_profile_identities(
    current_profile: str,
    validated: dict[str, JsonObject],
) -> None:
    historical = validated[HISTORICAL_PROFILE]
    _validate_historical(historical)
    _validate_current_profile(current_profile, validated[current_profile])
    if current_profile == HISTORICAL_PROFILE:
        _fail(f"current profile identity must differ from {HISTORICAL_PROFILE}")
    if _current_profile_ids(validated) != [current_profile]:
        _fail("exactly current_profile must have kind=current")
    _validate_semantic_cores(validated, historical)
    _validate_published_profiles(validated)


def validate_document(document: JsonObject) -> None:
    """Validate the closed schema and cross-profile governance invariants."""
    admitted = _expect_mapping(document, "target profile document")
    _expect_exact_keys(admitted, TOP_LEVEL_KEYS, "target profile document")
    schema_version = _expect_int(admitted["schema_version"], "schema_version")
    if schema_version != SCHEMA_VERSION:
        _fail(f"unsupported schema_version: {schema_version}")
    _ = _validate_semantic_width_model(admitted["semantic_width_model"])
    current_profile = _expect_string(
        admitted["current_profile"],
        "current_profile",
    )
    profiles = _expect_mapping(admitted["profiles"], "profiles")
    if HISTORICAL_PROFILE not in profiles:
        _fail(f"{HISTORICAL_PROFILE} profile is required")
    if current_profile not in profiles:
        _fail("current_profile does not exist")

    validated: dict[str, JsonObject] = {}
    for profile_id, profile_value in profiles.items():
        validated[profile_id] = _validate_profile(profile_id, profile_value)

    _validate_profile_identities(current_profile, validated)


def _validated_profile_id(value: object) -> str:
    if type(value) is not str or not value:
        _fail("profile identity must be a non-empty string")
    return value


def profile_geometry(
    document: JsonObject,
    profile_id: str,
) -> TargetProfileGeometry:
    """Return validated canonical geometry for one named profile.

    Returns:
        Exact word, memory, EOF, and I/O geometry owned by the profile.

    """
    validate_document(document)
    admitted_id = _validated_profile_id(profile_id)
    profiles = _expect_mapping(document["profiles"], "profiles")
    profile = _expect_mapping(
        profiles.get(admitted_id),
        f"profiles.{admitted_id}",
    )
    word = _expect_mapping(profile["word"], f"profiles.{profile_id}.word")
    memory = _expect_mapping(
        profile["memory"],
        f"profiles.{profile_id}.memory",
    )
    semantics = _expect_mapping(
        profile["semantics"],
        f"profiles.{profile_id}.semantics",
    )
    return TargetProfileGeometry(
        eof_word=_expect_int(
            semantics["eof_word"],
            f"profiles.{profile_id}.semantics.eof_word",
        ),
        input_instruction=_expect_string(
            semantics["input_instruction"],
            f"profiles.{profile_id}.semantics.input_instruction",
        ),
        memory_words=_expect_int(
            memory["words"],
            f"profiles.{profile_id}.memory.words",
        ),
        output_instruction=_expect_string(
            semantics["output_instruction"],
            f"profiles.{profile_id}.semantics.output_instruction",
        ),
        profile_id=admitted_id,
        word_modulus=_expect_int(
            word["modulus"],
            f"profiles.{profile_id}.word.modulus",
        ),
        word_trits=_expect_int(
            word["trits"],
            f"profiles.{profile_id}.word.trits",
        ),
    )


def current_profile_geometry(
    document: JsonObject | None = None,
) -> TargetProfileGeometry:
    """Return geometry for the selected annual profile.

    Returns:
        Exact canonical geometry selected by `current_profile`.

    """
    canonical = load_document(DEFAULT_PROFILE) if document is None else document
    admitted = _expect_mapping(canonical, "target profile document")
    current_profile = _expect_string(
        admitted["current_profile"],
        "current_profile",
    )
    return profile_geometry(admitted, current_profile)


def _profile_definition(profile: JsonObject, context: str) -> JsonObject:
    return {
        "memory": _expect_mapping(profile["memory"], f"{context}.memory"),
        "semantics": _expect_mapping(
            profile["semantics"],
            f"{context}.semantics",
        ),
        "version": _expect_string(profile["version"], f"{context}.version"),
        "word": _expect_mapping(profile["word"], f"{context}.word"),
    }


def _profile_identity_material(
    profile_id: str,
    profile: JsonObject,
    target_schema_version: int,
) -> JsonObject:
    return {
        "canonicalization": PROFILE_CANONICALIZATION,
        "profile": _profile_definition(profile, f"profiles.{profile_id}"),
        "profile_id": profile_id,
        "target_schema_version": target_schema_version,
    }


def _canonical_identity_bytes(
    profile_id: str,
    profile: JsonObject,
    target_schema_version: int,
) -> bytes:
    material = _profile_identity_material(
        profile_id,
        profile,
        target_schema_version,
    )
    encoded = _source_bound_json_text(material, pretty=False)
    return encoded.encode("ascii")


def _fingerprint_identity(
    profile_id: str,
    profile: JsonObject,
    target_schema_version: int,
) -> str:
    digest = hashlib.sha256(
        _canonical_identity_bytes(
            profile_id,
            profile,
            target_schema_version,
        ),
        usedforsecurity=True,
    ).hexdigest()
    return PROFILE_FINGERPRINT_PREFIX + digest


def _validate_profile_definition(
    profile_id: str,
    value: JsonValue,
) -> JsonObject:
    context = f"profile {profile_id}"
    profile = _expect_mapping(value, context)
    _expect_exact_keys(profile, PROFILE_DEFINITION_KEYS, context)
    _ = _expect_string(profile["version"], f"{context}.version")
    modulus = _validate_word(profile["word"], f"{context}.word")
    words = _validate_memory(profile["memory"], f"{context}.memory")
    if words != modulus:
        _fail(f"{context}.memory.words must equal word modulus")
    semantics = _validate_semantics(
        profile["semantics"],
        f"{context}.semantics",
    )
    eof_word = _expect_int(
        semantics["eof_word"],
        f"{context}.semantics.eof_word",
    )
    if eof_word != modulus - 1:
        _fail(f"{context}.semantics.eof_word must equal word maximum")
    return profile


def _validate_custom_target_schema(
    document: JsonObject,
    canonical_document: JsonObject,
) -> None:
    schema_version = _expect_int(document["schema_version"], "schema_version")
    if schema_version != CUSTOM_PROFILE_SCHEMA_VERSION:
        _fail(f"unsupported custom profile schema_version: {schema_version}")
    target_schema = _expect_int(
        document["target_schema_version"],
        "target_schema_version",
    )
    canonical_schema = _expect_int(
        canonical_document["schema_version"],
        "canonical schema_version",
    )
    if target_schema != canonical_schema:
        _fail("custom profile target_schema_version does not match authority")


def _validate_custom_against_canonical(
    profile_id: str,
    profile: JsonObject,
    canonical_profiles: JsonObject,
) -> None:
    historical = _expect_mapping(
        canonical_profiles[HISTORICAL_PROFILE],
        f"profiles.{HISTORICAL_PROFILE}",
    )
    if _semantic_core(profile) != _semantic_core(historical):
        _fail("custom profile changed the defining Malbolge semantic core")
    if profile_id not in canonical_profiles:
        return
    canonical_profile = _expect_mapping(
        canonical_profiles[profile_id],
        f"profiles.{profile_id}",
    )
    canonical_definition = _profile_definition(
        canonical_profile,
        f"profiles.{profile_id}",
    )
    if profile != canonical_definition:
        _fail(f"canonical profile identity redefined: {profile_id}")


def validate_custom_profile_document(
    document: JsonObject,
    canonical_document: JsonObject,
) -> tuple[str, JsonObject]:
    """Validate one external custom-profile identity document.

    Returns:
        The exact profile ID and validated profile definition.

    """
    validate_document(canonical_document)
    admitted = _expect_mapping(document, "custom profile document")
    _expect_exact_keys(admitted, CUSTOM_PROFILE_KEYS, "custom profile document")
    _validate_custom_target_schema(admitted, canonical_document)
    profile_id = _expect_string(admitted["profile_id"], "profile_id")
    profile = _validate_profile_definition(profile_id, admitted["profile"])
    canonical_profiles = _expect_mapping(
        canonical_document["profiles"],
        "canonical profiles",
    )
    _validate_custom_against_canonical(
        profile_id,
        profile,
        canonical_profiles,
    )
    return profile_id, profile


def custom_profile_fingerprint(
    document: JsonObject,
    canonical_document: JsonObject,
) -> str:
    """Return one validated external profile's canonical fingerprint.

    Returns:
        The same fingerprint a canonical registry entry would receive.

    """
    admitted = _expect_mapping(document, "custom profile document")
    profile_id, profile = validate_custom_profile_document(
        admitted,
        canonical_document,
    )
    target_schema = _expect_int(
        admitted["target_schema_version"],
        "target_schema_version",
    )
    return _fingerprint_identity(profile_id, profile, target_schema)


def verify_custom_profile_fingerprint(
    document: JsonObject,
    canonical_document: JsonObject,
    expected: str,
) -> str:
    """Verify external profile identity against an artifact fingerprint.

    Returns:
        The observed canonical fingerprint when it matches `expected`.

    Raises:
        ProfileFingerprintMismatchError: When canonical identity differs.

    """
    profile_id, _ = validate_custom_profile_document(
        document,
        canonical_document,
    )
    observed = custom_profile_fingerprint(document, canonical_document)
    if observed != expected:
        raise ProfileFingerprintMismatchError(profile_id, expected, observed)
    return observed


def canonical_profile_bytes(document: JsonObject, profile_id: str) -> bytes:
    """Return canonical identity bytes for one validated registry profile.

    Registry lifecycle metadata such as `kind` is intentionally excluded so a
    published profile fingerprint remains stable when `current` later becomes
    `versioned`.

    Returns:
        Compact sorted ASCII JSON bytes for the immutable profile identity.

    """
    validate_document(document)
    admitted_id = _validated_profile_id(profile_id)
    profiles = _expect_mapping(document["profiles"], "profiles")
    if admitted_id not in profiles:
        _fail(f"unknown profile identity: {admitted_id}")
    profile = _expect_mapping(profiles[admitted_id], f"profiles.{admitted_id}")
    schema_version = _expect_int(document["schema_version"], "schema_version")
    return _canonical_identity_bytes(admitted_id, profile, schema_version)


def profile_fingerprint(document: JsonObject, profile_id: str) -> str:
    """Return the self-describing SHA-256 fingerprint for one profile.

    Returns:
        `malbolge-profile-v1:sha256:<hex>` over canonical profile bytes.

    """
    validate_document(document)
    admitted_id = _validated_profile_id(profile_id)
    profiles = _expect_mapping(document["profiles"], "profiles")
    if admitted_id not in profiles:
        _fail(f"unknown profile identity: {admitted_id}")
    profile = _expect_mapping(profiles[admitted_id], f"profiles.{admitted_id}")
    schema_version = _expect_int(document["schema_version"], "schema_version")
    return _fingerprint_identity(admitted_id, profile, schema_version)


def render_profile_fingerprint_manifest(document: JsonObject) -> str:
    """Render the checked-in canonical-profile fingerprint manifest.

    Returns:
        Deterministic pretty JSON with one fingerprint per canonical profile.

    """
    validate_document(document)
    profiles = _expect_mapping(document["profiles"], "profiles")
    fingerprints: JsonObject = {}
    for profile_id in sorted(profiles):
        fingerprints[profile_id] = profile_fingerprint(document, profile_id)
    payload: JsonObject = {
        "canonicalization": PROFILE_CANONICALIZATION,
        "profiles": fingerprints,
        "schema_version": 1,
        "target_schema_version": SCHEMA_VERSION,
    }
    return _source_bound_json_text(payload, pretty=True) + "\n"


def _rust_string(value: str, context: str) -> str:
    escaped: list[str] = []
    for character in value:
        codepoint = ord(character)
        if character == BACKSLASH:
            escaped.append("\\\\")
        elif character == DOUBLE_QUOTE:
            escaped.append('\\"')
        elif ASCII_SPACE <= codepoint <= ASCII_TILDE:
            escaped.append(character)
        else:
            _fail(f"{context} must use printable ASCII for Rust projection")
    return '"' + "".join(escaped) + '"'


def _rust_integer(value: JsonValue, context: str) -> str:
    return f"{_expect_int(value, context):_}"


def _rust_byte(value: JsonValue, context: str) -> str:
    instruction = _expect_string(value, context)
    if instruction not in IO_INSTRUCTIONS:
        _fail(f"{context} is not a supported I/O instruction")
    return f"b'{instruction}'"


def _rust_profile_kind(kind: str) -> str:
    variants = {
        CURRENT_KIND: "ProfileKind::Current",
        HISTORICAL_KIND: "ProfileKind::HistoricalConformance",
        VERSIONED_KIND: "ProfileKind::Versioned",
    }
    return variants[kind]


def _rust_fingerprint_lines(fingerprint: str) -> list[str]:
    if not fingerprint.startswith(PROFILE_FINGERPRINT_PREFIX):
        _fail("profile fingerprint uses unexpected canonicalization")
    digest = fingerprint.removeprefix(PROFILE_FINGERPRINT_PREFIX)
    prefix_literal = _rust_string(
        PROFILE_FINGERPRINT_PREFIX,
        "fingerprint prefix",
    )
    digest_literal = _rust_string(digest, "fingerprint digest")
    return [
        "    fingerprint: concat!(",
        f"        {prefix_literal},",
        f"        {digest_literal},",
        "    ),",
    ]


def _profile_projection_lines(
    index: int,
    profile_id: str,
    profile: JsonObject,
    *,
    fingerprint: str,
) -> list[str]:
    word = _expect_mapping(profile["word"], f"profiles.{profile_id}.word")
    memory = _expect_mapping(
        profile["memory"],
        f"profiles.{profile_id}.memory",
    )
    semantics = _expect_mapping(
        profile["semantics"],
        f"profiles.{profile_id}.semantics",
    )
    kind = _expect_string(profile["kind"], f"profiles.{profile_id}.kind")
    version = _expect_string(
        profile["version"],
        f"profiles.{profile_id}.version",
    )
    prefix = f"pub(super) const PROFILE_{index}: ProfileDescriptor"
    declaration = f"{prefix} = ProfileDescriptor {{"
    input_instruction = _rust_byte(
        semantics["input_instruction"],
        "input instruction",
    )
    output_instruction = _rust_byte(
        semantics["output_instruction"],
        "output instruction",
    )
    return [
        declaration,
        f"    eof_word: {_rust_integer(semantics["eof_word"], "eof_word")},",
        *_rust_fingerprint_lines(fingerprint),
        f"    id: {_rust_string(profile_id, "profile id")},",
        f"    input_instruction: {input_instruction},",
        f"    kind: {_rust_profile_kind(kind)},",
        f"    memory_words: {_rust_integer(memory["words"], "memory.words")},",
        f"    output_instruction: {output_instruction},",
        f"    version: {_rust_string(version, "profile version")},",
        f"    word_modulus: {_rust_integer(word["modulus"], "word.modulus")},",
        f"    word_trits: {_rust_integer(word["trits"], "word.trits")},",
        "};",
    ]


def _semantic_width_cardinality(model: SemanticWidthModel) -> int:
    value = 1
    for _ in range(model.chunk_trits):
        value *= model.radix
    return value


def _rust_optional_usize(value: int | None) -> str:
    if value is None:
        return "None"
    return f"Some({value:_})"


def render_rust_semantic_width_projection(document: JsonObject) -> str:
    """Render checked-in Rust constants for the semantic-width model.

    Returns:
        Deterministic Rust source derived only from validated `malbolge.json`.

    """
    validate_document(document)
    model = _validate_semantic_width_model(document["semantic_width_model"])
    cardinality = _semantic_width_cardinality(model)
    maximum = _rust_optional_usize(model.maximum_trits)
    lines = [
        "// Copyright:",
        "//   - Copyright © 2026 Alberto Villa Osorno.",
        "// SPDX-License-Identifier:",
        "//   - Apache-2.0",
        "// Confidential:",
        "//   - false",
        "// License-File:",
        "//   - LICENSE",
        "//",
        "// Boundary-Contract:",
        "// - Owns:",
        "//   - Generated Rust projection of semantic-width arithmetic.",
        "// - Must-Not:",
        "//   - Become independent authority or contain hand edits.",
        "// - Allows:",
        "//   - Inputs: validated repository-root `malbolge.json` only.",
        "//   - Outputs: immutable semantic-width constants for Rust.",
        "//   - Side effects: none after deterministic generation.",
        "// - Split-When:",
        "//   - Split when another encoding needs independent constants.",
        "// - Merge-When:",
        "//   - Merge when runtime consumes canonical JSON directly.",
        "// - Summary:",
        "//   - Generated canonical semantic-width constants for Rust.",
        "// - Description:",
        "//   - Keeps chunk arithmetic synchronized with `malbolge.json`.",
        "// - Usage:",
        "//   - Regenerate through the target-profile validator helpers.",
        "// - Defaults:",
        "//   - Any renderer drift fails the test suite.",
        "//",
        "",
        "//! Generated canonical semantic-width constants for Rust.",
        "",
        (f"pub(super) const CHUNK_CARDINALITY: u16 = {cardinality:_};"),
        f"pub(super) const CHUNK_TRITS: usize = {model.chunk_trits:_};",
        f"pub(super) const MAXIMUM_TRITS: Option<usize> = {maximum};",
        f"pub(super) const MINIMUM_TRITS: usize = {model.minimum_trits:_};",
        f"pub(super) const RADIX: u8 = {model.radix:_};",
        "",
    ]
    return "\n".join(lines)


def render_rust_projection(document: JsonObject) -> str:
    """Render the checked-in Rust projection of canonical target profiles.

    Returns:
        Deterministic Rust source derived only from validated `malbolge.json`.

    """
    validate_document(document)
    current_profile = _expect_string(
        document["current_profile"],
        "current_profile",
    )
    profiles = _expect_mapping(document["profiles"], "profiles")
    profile_ids = sorted(profiles)
    current_index = profile_ids.index(current_profile)
    historical_index = profile_ids.index(HISTORICAL_PROFILE)
    lines = [
        "// Copyright:",
        "//   - Copyright © 2026 Alberto Villa Osorno.",
        "// SPDX-License-Identifier:",
        "//   - Apache-2.0",
        "// Confidential:",
        "//   - false",
        "// License-File:",
        "//   - LICENSE",
        "//",
        "// Boundary-Contract:",
        "// - Owns:",
        "//   - Generated Rust projection of canonical Malbolge profiles.",
        "// - Must-Not:",
        "//   - Become an independent profile authority or contain hand edits.",
        "// - Allows:",
        "//   - Inputs: validated repository-root `malbolge.json` only.",
        "//   - Outputs: immutable descriptors for the safe Rust runtime.",
        "//   - Side effects: none after deterministic generation.",
        "// - Split-When:",
        "//   - Split when another language needs an independent projection.",
        "// - Merge-When:",
        "//   - Merge when runtime consumes canonical JSON directly.",
        "// - Summary:",
        "//   - Generated canonical target-profile descriptors for Rust.",
        "// - Description:",
        "//   - Keeps runtime identity synchronized with `malbolge.json`.",
        "// - Usage:",
        "//   - Regenerate through the target-profile validator helpers.",
        "// - Defaults:",
        "//   - Any renderer drift fails the test suite.",
        "//",
        "",
        "//! Generated canonical target-profile descriptors for Rust.",
        "",
        "use super::{ProfileDescriptor, ProfileKind};",
        "",
    ]
    lines.extend([
        (
            "pub(super) const CURRENT_PROFILE: &ProfileDescriptor = "
            f"&PROFILE_{current_index};"
        ),
        (
            "pub(super) const HISTORICAL_PROFILE: &ProfileDescriptor = "
            f"&PROFILE_{historical_index};"
        ),
        "",
    ])
    for index, profile_id in enumerate(profile_ids):
        profile = _expect_mapping(
            profiles[profile_id], f"profiles.{profile_id}"
        )
        lines.extend(
            _profile_projection_lines(
                index,
                profile_id,
                profile,
                fingerprint=profile_fingerprint(document, profile_id),
            )
        )
        lines.append("")
    references = ", ".join(
        f"&PROFILE_{index}" for index in range(len(profile_ids))
    )
    descriptor_type = (
        f"pub(super) const PROFILE_DESCRIPTORS: "
        f"[&ProfileDescriptor; {len(profile_ids)}] ="
    )
    lines.extend([
        descriptor_type,
        f"    [{references}];",
        "",
    ])
    return "\n".join(lines)


def validate_text(text: str) -> None:
    """Parse and validate one in-memory target-profile document."""
    validate_document(loads_document(text))


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Require a complete native text write and successfully flushed record.

    Returns:
        Whether the record was fully delivered to the host text stream.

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


def _write_cli_success(message: str) -> None:
    if not _write_cli_record(sys.stdout, message):
        _fail("target-profile CLI output write or flush failed")


def _profile_argument(arguments: list[str]) -> Path:
    if type(arguments) is not list or any(
        type(argument) is not str for argument in arguments
    ):
        _fail("target-profile CLI requires native CLI arguments")
    if not arguments:
        return DEFAULT_PROFILE
    if arguments in (["-h"], ["--help"]):
        _write_cli_success("usage: target_profile.py [PROFILE.json]\n")
        raise SystemExit(0)
    if len(arguments) != 1:
        _fail("expected zero or one target-profile path")
    return Path(arguments[0])


def main() -> int:
    """Validate one profile path and return a process exit status.

    Returns:
        Zero for a valid profile and one for a deterministic validation failure.

    """
    try:
        profile = _profile_argument(sys.argv[1:])
        validate_document(load_document(profile))
        _write_cli_success(f"target profile valid: {profile}\n")
    except (OSError, ProfileValidationError) as error:
        detail = (
            str(error)
            if type(error) is OSError or type(error) is ProfileValidationError
            else type(error).__name__
        )
        _ = _write_cli_record(sys.stderr, f"error: {detail}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
