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
#   - Read-only adapter for retained paired classic verifier timing studies.
# - Must-Not:
#   - Re-measure historical runs or certify a source-reported verifier result.
# - Allows:
#   - Inputs: bounded, linked research benchmark, manifest and paired CSV.
#   - Outputs: arena comparison with source-byte hashes and evidence limits.
#   - Side effects: read repository-local historical evidence only.
# - Split-When:
#   - Other research measurement formats need distinct source adapters.
# - Merge-When:
#   - A governed generic source-backed experiment importer replaces it.
# - Summary:
#   - Replays retained paired timing evidence through the arena analyzer.
# - Description:
#   - Validates matching source identities and reported quality-map parity.
# - Usage:
#   - `python -B -m benchmarks.arena.historical_pairs SOURCE --root .`.
# - Defaults:
#   - Unsupported, malformed or inconsistent source evidence fails closed.
#

"""Import two retained classic paired timing formats as reported evidence."""

from __future__ import annotations

import argparse
import csv
from dataclasses import dataclass
from datetime import date
from datetime import datetime
from datetime import time
import hashlib
from hashlib import sha256
from io import StringIO
import json
from math import isnan
from pathlib import Path
import string
import sys
import tomllib
from typing import Any
from typing import Never
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from collections.abc import Iterator
    from collections.abc import Sequence

from benchmarks.arena import analyze
from benchmarks.arena import csv_admission
from benchmarks.arena import evidence
from benchmarks.arena import report_output
from scripts.validate import benchmark_protocol
from scripts.validate import experiment_manifest

# Keep import-bound source providers across public alias changes.
_NATIVE_SHA256 = sha256
_NATIVE_TYPE = type
_NATIVE_STR = str
_NATIVE_INT = int
_NATIVE_SET = set

# Preserve source parsing and report encoding despite mutable providers.
_SOURCE_TOML_LOADS = tomllib.loads
_SOURCE_JSON_ENCODER = json.JSONEncoder
# Even the original class shares mutable method and iterator providers with
# json.dumps. Their identities must stay source-bound through both encodes.
_SOURCE_JSON_ENCODE_METHOD = json.JSONEncoder.encode
_SOURCE_JSON_ITERENCODE_METHOD = json.JSONEncoder.iterencode
_SOURCE_JSON_ASCII_ESCAPER = json.encoder.encode_basestring_ascii
_SOURCE_C_FACTORY_NAME = "c_make_encoder"
_SOURCE_PY_FACTORY_NAME = "_make_iterencode"
_SOURCE_JSON_C_FACTORY = getattr(json.encoder, _SOURCE_C_FACTORY_NAME, None)
_SOURCE_JSON_PY_FACTORY = getattr(json.encoder, _SOURCE_PY_FACTORY_NAME)

MAX_SOURCE_BYTES = 4 * 1024 * 1024
_NATIVE_OS_ERRORS = (OSError, FileNotFoundError, PermissionError)
_OS_ERROR_ARG_COUNT = 2
_NATIVE_TOML_SCALARS = (str, int, float, bool, date, datetime, time)
MAX_CSV_HEADER_CHARS = 512
MAX_HISTORICAL_REPETITIONS = 4096
ASCII_DIGITS = frozenset(string.digits)
HEX_DIGITS = frozenset(string.hexdigits.lower())
ELAPSED_SOURCE_FIELD = "elapsed_nanoseconds"
DISCHARGED = "structurally_discharged_candidates"
RUN_SUCCEEDED = "success"
CLASSIC_PROFILE = "malbolge-1998"
DETERMINISTIC_KIND = "deterministic"
SECONDS_TO_NS = 1_000_000_000
MIB_TO_BYTES = 1_048_576
EXTENSION_CONFIG = {
    "prefix_decomposition_measurement": (
        "decomposed_strategy",
        "accepted_candidate_count",
        "candidate_count",
        "decomposed_verifier_calls",
    ),
    "verified_block_reuse_measurement": (
        "reuse_strategy",
        "accepted_request_count",
        "request_count",
        "reuse_verifier_calls",
    ),
}
# Public labels are compatibility surfaces, not an admission authority.
# Retain the registered values even when a caller rebinds their module names.
_SOURCE_MAX_SOURCE_BYTES = MAX_SOURCE_BYTES
_SOURCE_MAX_CSV_HEADER_CHARS = MAX_CSV_HEADER_CHARS
_SOURCE_MAX_HISTORICAL_REPETITIONS = MAX_HISTORICAL_REPETITIONS
_SOURCE_ASCII_DIGITS = ASCII_DIGITS
_SOURCE_HEX_DIGITS = HEX_DIGITS
_SOURCE_SECONDS_TO_NS = SECONDS_TO_NS
_SOURCE_MIB_TO_BYTES = MIB_TO_BYTES
_SOURCE_SHA256_LENGTH = analyze.SHA256_HEX_LENGTH
_SOURCE_SHA256_ALPHABET = analyze.SHA256_ALPHABET
_SOURCE_NUL = analyze.NUL
_SOURCE_CSV_READER = csv.reader
_SOURCE_STRING_IO = StringIO
_SOURCE_CSV_COLUMN_PREFLIGHT = csv_admission.within_column_limit
_SOURCE_RUN_SUCCEEDED = RUN_SUCCEEDED
_SOURCE_CLASSIC_PROFILE = CLASSIC_PROFILE
_SOURCE_DETERMINISTIC_KIND = DETERMINISTIC_KIND
_SOURCE_ELAPSED_SOURCE_FIELD = ELAPSED_SOURCE_FIELD
_SOURCE_VERIFIED = analyze.VERIFIED
_SOURCE_ACCEPTED = analyze.ACCEPTED
_SOURCE_EXTENSION_CONFIG = {
    name: tuple(fields) for name, fields in EXTENSION_CONFIG.items()
}

REGISTERED_RAW_COLUMNS = {
    "prefix_decomposition_measurement": frozenset({
        "repetition",
        "strategy_id",
        "candidate_count",
        "independent_verifier_calls",
        "full_candidate_verifications",
        "structurally_discharged_candidates",
        "accepted_candidate_count",
        "best_verified_quality",
        "quality_map_sha256",
        "elapsed_nanoseconds",
    }),
    "verified_block_reuse_measurement": frozenset({
        "repetition",
        "strategy_id",
        "request_count",
        "unique_candidate_count",
        "independent_verifier_calls",
        "reused_request_count",
        "accepted_request_count",
        "best_verified_quality",
        "quality_map_sha256",
        "elapsed_nanoseconds",
    }),
}
# A mutable public registration map cannot alter historical source schemas.
_SOURCE_REGISTERED_RAW_COLUMNS = {
    name: frozenset(fields) for name, fields in REGISTERED_RAW_COLUMNS.items()
}


class HistoricalEvidenceError(ValueError):
    """Retained paired research evidence has an incompatible identity."""


# Preserve the importer-owned typed failure and CLI diagnostic authority.
_SOURCE_HISTORICAL_EVIDENCE_ERROR = HistoricalEvidenceError


def _fail(message: str) -> Never:
    raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message)


def _native_error_detail(error: Exception, *trusted: type[Exception]) -> str:
    """Render only exact native errors carrying literal safe arguments.

    Returns:
        The admitted diagnostic or the exception type name.

    """
    if type(error) in trusted:
        arguments = error.args
        if len(arguments) == 1 and type(arguments[0]) is str:
            return (
                repr(arguments[0]) if type(error) is KeyError else arguments[0]
            )
        detail = _native_errno_detail(error, arguments)
        if detail is not None:
            return detail
    return type(error).__name__


def _native_errno_detail(
    error: Exception, arguments: tuple[object, ...]
) -> str | None:
    if type(error) not in _NATIVE_OS_ERRORS:
        return None
    if (
        len(arguments) == _OS_ERROR_ARG_COUNT
        and type(arguments[0]) is int
        and type(arguments[1]) is str
    ):
        number, detail = cast("tuple[int, str]", arguments)
        return f"{type(error).__name__}: [Errno {number}] {detail}"
    return None


def _source(root: Path, relative: str) -> tuple[str, str]:
    raw = evidence.read_bounded_regular(
        root,
        relative,
        limit=_SOURCE_MAX_SOURCE_BYTES,
    )
    # The bounded reader is a dependency, not proof about its own result.
    # Validate its exact receipt before decoding or hashing source evidence.
    if type(raw) is not bytes or not 0 < len(raw) <= _SOURCE_MAX_SOURCE_BYTES:
        _fail("historical source requires exact nonempty bounded bytes")
    try:
        digest = sha256(raw).hexdigest()
        # Cross-check against the separately accessed standard hash entrypoint.
        # A dependency-injected, valid-looking digest cannot bind other bytes.
        independent_digest = hashlib.new("sha256", raw).hexdigest()
        source_bound_digest = _NATIVE_SHA256(raw).hexdigest()
    except Exception as error:
        # Hash dependencies are not an authority for exception formatting.
        message = "historical source hash computation failed"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    if any(
        type(fingerprint) is not str
        or len(fingerprint) != _SOURCE_SHA256_LENGTH
        or not set(fingerprint) <= _SOURCE_SHA256_ALPHABET
        for fingerprint in (digest, independent_digest, source_bound_digest)
    ) or (
        digest != source_bound_digest
        or independent_digest != source_bound_digest
    ):
        _fail("historical source returned invalid SHA-256 fingerprint")
    return raw.decode("utf-8"), digest


def _recheck_source_fingerprints(
    root: Path, relative: str, fingerprints: dict[str, str]
) -> None:
    for name, original in fingerprints.items():
        _, current = _source(root, f"{relative}/{name}")
        if current != original:
            _fail(f"historical source changed before report: {name}")


def _integer(text: object, field: str) -> int:
    if _NATIVE_TYPE(text) is not _NATIVE_STR or not text:
        _fail(f"invalid historical numeric field: {field}")
    if not _NATIVE_SET(text) <= _SOURCE_ASCII_DIGITS:
        _fail(f"invalid historical numeric field: {field}")
    value = _NATIVE_INT(text)
    if _NATIVE_STR(value) != text:
        _fail(f"noncanonical historical numeric field: {field}")
    return value


def _csv_shape(
    fields: Sequence[str],
    records: list[dict[str, str]],
    *,
    registered_fields: frozenset[str],
) -> None:
    if set(fields) != registered_fields:
        _fail("historical raw CSV columns differ from registered format")
    if len(set(fields)) != len(fields):
        _fail("historical raw CSV header has duplicate columns")
    if not records or any(
        any(key is None for key in row)
        or any(value is None for value in row.values())
        for row in records
    ):
        _fail("historical raw CSV contains incomplete rows")


def _require_bounded_csv_header(text: str) -> None:
    # Preflight the first physical line before DictReader builds fieldnames.
    # An open quoted field may otherwise consume many newline-delimited rows.
    prefix = text[: _SOURCE_MAX_CSV_HEADER_CHARS + 1]
    first_line = prefix.split("\n", maxsplit=1)[0].split("\r", maxsplit=1)[0]
    if (
        len(first_line) > _SOURCE_MAX_CSV_HEADER_CHARS
        or first_line.count('"') % 2
    ):
        _fail("historical raw CSV header is invalid or exceeds its bound")


def _bounded_csv_rows(
    reader: Iterator[dict[str, str]], expected_rows: int
) -> list[dict[str, str]]:
    records: list[dict[str, str]] = []
    for row in reader:
        if len(records) >= expected_rows:
            _fail("historical raw CSV has more rows than registered trials")
        if type(row) is not dict or any(
            type(name) is not str
            or (type(value) is not str and value is not None)
            for name, value in row.items()
        ):
            _fail("historical raw CSV parser returned non-native CSV row")
        records.append(row)
    return records


def _admit_csv_text(text: str) -> None:
    """Bound direct CSV inputs to the original retained source byte limit."""
    if (
        type(text) is not str
        or not text
        or len(text) > _SOURCE_MAX_SOURCE_BYTES
    ):
        _fail("historical raw CSV requires exact bounded text")
    try:
        size = len(text.encode("utf-8"))
    except UnicodeError as error:
        message = "historical raw CSV requires strict UTF-8 text"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    if size > _SOURCE_MAX_SOURCE_BYTES:
        _fail("historical raw CSV requires exact bounded text")


def _csv_rows(
    text: str,
    *,
    registered_fields: frozenset[str],
    expected_rows: int,
) -> list[dict[str, str]]:
    _preflight_historical_csv(text, registered_fields)
    fields, records = _parse_historical_csv(text, expected_rows)
    _csv_shape(fields, records, registered_fields=registered_fields)
    _require_source_csv_rows(text, fields, records, expected_rows=expected_rows)
    return records


def _preflight_historical_csv(
    text: str, registered_fields: frozenset[str]
) -> None:
    _admit_csv_text(text)
    if _SOURCE_NUL in text:
        _fail("historical raw CSV cannot contain NUL")
    _require_bounded_csv_header(text)
    # The public preflight may be substituted with a plausible native True.
    # Run the original bounded scanner before allocating DictReader rows.
    if not _SOURCE_CSV_COLUMN_PREFLIGHT(text, len(registered_fields)):
        _fail("historical raw CSV columns exceed registered count")
    _require_public_column_preflight(text, registered_fields)


def _require_public_column_preflight(
    text: str, registered_fields: frozenset[str]
) -> None:
    try:
        column_receipt = csv_admission.within_column_limit(
            text, len(registered_fields)
        )
    except Exception as error:
        # Never trust the preflight dependency to supply or format a verdict.
        message = "historical raw CSV column preflight failed"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    if type(column_receipt) is not bool:
        _fail("historical raw CSV column preflight returned nonnative verdict")
    if not column_receipt:
        _fail("historical raw CSV columns exceed registered count")


def _parse_historical_csv(
    text: str, expected_rows: int
) -> tuple[list[str], list[dict[str, str]]]:
    try:
        return _read_historical_csv(text, expected_rows)
    except _SOURCE_HISTORICAL_EVIDENCE_ERROR:
        raise
    except csv.Error as error:
        detail = _native_error_detail(error, csv.Error)
        message = f"malformed historical raw CSV: {detail}"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    except Exception as error:
        # Any ordinary CSV dependency failure must remain a typed rejection.
        # The exception class is safe to report; its formatter is not.
        message = f"malformed historical raw CSV parser: {type(error).__name__}"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error


def _read_historical_csv(
    text: str, expected_rows: int
) -> tuple[list[str], list[dict[str, str]]]:
    reader = csv.DictReader(StringIO(text, newline=""), strict=True)
    fields = reader.fieldnames
    if fields is None:
        fields = []
    if type(fields) is not list or any(
        type(field) is not str for field in fields
    ):
        _fail("historical raw CSV parser returned non-native CSV header")
    records = _bounded_csv_rows(reader, expected_rows)
    return fields, records


def _require_source_csv_rows(
    text: str,
    fields: list[str],
    records: list[dict[str, str]],
    *,
    expected_rows: int,
) -> None:
    """Check parser receipts against a separately bound native CSV reader.

    The public DictReader may supply valid-looking but invented timing values;
    only the original CSV source text may determine admitted rows and columns.
    """
    try:
        source_fields, source_rows = _read_source_csv(text, expected_rows)
    except _SOURCE_HISTORICAL_EVIDENCE_ERROR:
        raise
    except Exception as error:
        message = "historical source CSV parser failed"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    if fields != source_fields or records != source_rows:
        _fail("historical raw CSV parser receipt differs from source")


def _read_source_csv(
    text: str, expected_rows: int
) -> tuple[list[str], list[dict[str, str]]]:
    reader = _SOURCE_CSV_READER(
        _SOURCE_STRING_IO(text, newline=""),
        delimiter=",",
        quotechar='"',
        strict=True,
    )
    source_fields = next(reader, None)
    if type(source_fields) is not list or any(
        type(field) is not str for field in source_fields
    ):
        _fail("historical source CSV header is not native")
    return source_fields, _source_csv_records(
        reader, source_fields, expected_rows
    )


def _source_csv_records(
    reader: Iterator[list[str]], source_fields: list[str], expected_rows: int
) -> list[dict[str, str]]:
    source_rows: list[dict[str, str]] = []
    for values in reader:
        _require_native_source_values(values)
        if not values:
            continue  # DictReader ignores completely empty physical lines.
        if len(source_rows) >= expected_rows:
            _fail("historical source CSV exceeds registered trial count")
        if len(values) != len(source_fields):
            _fail("historical source CSV has incomplete or excess columns")
        source_rows.append(dict(zip(source_fields, values, strict=True)))
    return source_rows


def _require_native_source_values(values: list[str]) -> None:
    if type(values) is not list or any(
        type(value) is not str for value in values
    ):
        _fail("historical source CSV row is not native")


def _extension(
    manifest: dict[str, Any],
) -> tuple[dict[str, Any], tuple[str, ...]]:
    if type(manifest) is not dict or any(
        type(key) is not str for key in manifest
    ):
        _fail("historical measurement manifest requires native string keys")
    available = [name for name in _SOURCE_EXTENSION_CONFIG if name in manifest]
    if len(available) != 1:
        _fail("unsupported historical paired measurement extension")
    section = manifest[available[0]]
    if type(section) is not dict or any(
        type(key) is not str for key in section
    ):
        _fail("historical measurement extension requires native string keys")
    return section, _SOURCE_EXTENSION_CONFIG[available[0]]


def _require(condition: object, message: str) -> None:
    # A foreign truthy comparison return is not an admitted evidence verdict.
    if condition is not True:
        _fail(message)


def _source_identity(
    manifest: experiment_manifest.ExperimentManifest,
    protocol: benchmark_protocol.BenchmarkProtocolRecord,
    relative: str,
    *,
    source_commit: str,
) -> None:
    run = manifest.run
    _require(run is not None, "historical paired comparison requires a run")
    if run is None:
        return
    _require(
        manifest.record_kind == experiment_manifest.RUN_RECORD_KIND,
        "historical evidence must be a run record",
    )
    _require(
        run.outcome == _SOURCE_RUN_SUCCEEDED,
        "historical paired run must report success",
    )
    _require(
        source_commit == run.commit + "\n",
        "historical retained source-commit pin differs from manifest run",
    )
    _require(
        run.accelerator == protocol.accelerator,
        "historical accelerator identity differs",
    )
    _require(run.host == protocol.host, "historical host identity differs")
    _require(
        run.raw_output == f"{relative}/raw.csv",
        "historical experiment raw path differs",
    )
    _require(
        protocol.raw_path == run.raw_output,
        "historical benchmark raw path differs",
    )
    _require(
        protocol.experiment_manifest == f"{relative}/experiment.toml",
        "historical protocol experiment path differs",
    )
    _require(
        protocol.workload_identity == manifest.challenge_family,
        "historical workload family differs",
    )
    _require(
        manifest.challenge_family.endswith("-v1"),
        "historical adapter only supports version-one challenge families",
    )
    _require(
        protocol.kind == _SOURCE_DETERMINISTIC_KIND,
        "historical paired study must be deterministic",
    )
    _require(
        manifest.target_profile == _SOURCE_CLASSIC_PROFILE,
        "historical paired study requires frozen classic profile",
    )
    _require(
        _SOURCE_ELAPSED_SOURCE_FIELD in protocol.metrics,
        "historical protocol did not preregister elapsed time",
    )


def _reported_row(
    source: dict[str, str],
    manifest: experiment_manifest.ExperimentManifest,
    *,
    relative: str,
) -> dict[str, Any]:
    run = manifest.run
    if run is None:
        _fail("historical experiment run identity missing")
    return {
        "algorithm": source["strategy_id"],
        "case": {
            "family": manifest.challenge_family,
            "version": 1,
            "difficulty": manifest.difficulty,
            "seed": manifest.seed,
            "workload_sha256": run.workload_sha256,
        },
        "trial": _integer(source["repetition"], "repetition"),
        "outcome": _SOURCE_VERIFIED,
        "verifier": manifest.oracle,
        "verifier_verdict": _SOURCE_ACCEPTED,
        "experiment_manifest": f"{relative}/experiment.toml",
        "raw_sample": f"{relative}/raw.csv",
        "metrics": {
            "elapsed_ns": _integer(
                source["elapsed_nanoseconds"],
                "elapsed_nanoseconds",
            )
        },
    }


def _paired_rows(
    records: list[dict[str, str]],
    baseline: str,
    candidate: str,
    *,
    repetitions: int,
) -> None:
    if len(records) != repetitions * 2 or baseline == candidate:
        _fail("historical paired study has wrong trial population")
    observed: set[tuple[str, int]] = set()
    for row in records:
        strategy = row["strategy_id"]
        repetition = _integer(row["repetition"], "repetition")
        if strategy not in {baseline, candidate} or repetition >= repetitions:
            _fail("historical strategy/repetition is outside the protocol")
        pair_key = (strategy, repetition)
        if pair_key in observed:
            _fail("historical trial is duplicated")
        observed.add(pair_key)


def _registered_count(section: dict[str, Any], name: str) -> int:
    value = section[name]
    if type(value) is not int or value < 0:
        _fail(f"historical registered counter must be nonnegative: {name}")
    return value


def _quality_digest(extension: dict[str, Any]) -> None:
    value = extension["quality_map_sha256"]
    if type(value) is not str or len(value) != _SOURCE_SHA256_LENGTH:
        _fail("historical quality-map fingerprint is not SHA-256")
    if not set(value) <= _SOURCE_HEX_DIGITS:
        _fail("historical quality-map fingerprint is not lowercase SHA-256")


def _quality_row(
    row: dict[str, str],
    extension: dict[str, Any],
    accepted_key: str,
    *,
    size_key: str,
) -> None:
    if row["quality_map_sha256"] != extension["quality_map_sha256"]:
        _fail("historical strategies disagree with registered quality map")
    for key in ("best_verified_quality", accepted_key, size_key):
        if _integer(row[key], key) != _registered_count(extension, key):
            _fail(f"historical registered structural identity drift: {key}")
    _ = _integer(row["independent_verifier_calls"], "verifier calls")
    _ = _integer(row["elapsed_nanoseconds"], "elapsed_nanoseconds")


def _check_structural_fields(
    row: dict[str, str],
    extension: dict[str, Any],
    baseline: str,
) -> None:
    is_baseline = row["strategy_id"] == baseline
    if DISCHARGED in extension:
        expected = (
            0
            if is_baseline
            else _registered_count(
                extension,
                "structurally_discharged_candidates",
            )
        )
        _require(
            _integer(row["structurally_discharged_candidates"], "discharged")
            == expected,
            "historical discharged-candidate accounting disagrees",
        )
        _require(
            _integer(row["full_candidate_verifications"], "full verifier")
            == _integer(row["independent_verifier_calls"], "verifier calls"),
            "historical full verifier accounting disagrees",
        )
    else:
        expected = (
            0
            if is_baseline
            else _registered_count(
                extension,
                "reused_request_count",
            )
        )
        _require(
            _integer(row["reused_request_count"], "reused requests")
            == expected,
            "historical reused-request accounting disagrees",
        )
        _require(
            _integer(row["unique_candidate_count"], "unique candidates")
            == _registered_count(extension, "unique_candidate_count"),
            "historical unique-candidate accounting disagrees",
        )


def _structural_counts(
    records: list[dict[str, str]],
    baseline: str,
    candidate: str,
) -> dict[str, list[int]]:
    return {
        strategy: sorted({
            _integer(row["independent_verifier_calls"], "verifier calls")
            for row in records
            if row["strategy_id"] == strategy
        })
        for strategy in (baseline, candidate)
    }


@dataclass(slots=True)
class _StudySources:
    manifest_data: dict[str, Any]
    benchmark_data: dict[str, Any]
    manifest: experiment_manifest.ExperimentManifest
    protocol: benchmark_protocol.BenchmarkProtocolRecord
    records: list[dict[str, str]]
    fingerprints: dict[str, str]
    source_commit: str


def _same_toml_mapping(actual: object, expected: object) -> bool:
    left = cast("dict[object, object]", actual)
    right = cast("dict[object, object]", expected)
    if len(left) != len(right) or any(type(key) is not str for key in left):
        return False
    return all(
        type(key) is str and key in left and _same_native_toml(left[key], value)
        for key, value in right.items()
    )


def _same_toml_value(actual: object, expected: object) -> bool:
    kind = type(expected)
    if kind is list:
        left = cast("list[object]", actual)
        right = cast("list[object]", expected)
        return len(left) == len(right) and all(
            map(_same_native_toml, left, right, strict=True)
        )
    if kind is float and isnan(cast("float", expected)):
        return isnan(cast("float", actual))
    return kind in _NATIVE_TOML_SCALARS and actual == expected


def _same_native_toml(actual: object, expected: object) -> bool:
    """Compare entire parsed TOML trees without foreign equality callbacks.

    Returns:
        Whether the source and admitted native values agree.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    if kind is dict:
        return _same_toml_mapping(actual, expected)
    return _same_toml_value(actual, expected)


def _require_source_toml(document: object, text: str) -> dict[str, Any]:
    """Corroborate TOML against the original decoder.

    Returns:
        The independently decoded source tree.

    """
    try:
        source = _SOURCE_TOML_LOADS(text)
        matches = _same_native_toml(document, source)
    except Exception as error:
        message = "historical source TOML validation failed"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    if not matches:
        _fail("historical decoded values differ from source TOML")
    # A substituted equivalent parser may hold a mutable alias to its receipt.
    # Retain only the independent parser's objects after full-tree comparison.
    return source


def _admit_benchmark_data(text: str) -> dict[str, Any]:
    """Admit only native benchmark maps after independent protocol parsing.

    Returns:
        The source-corroborated benchmark document.

    """
    document = tomllib.loads(text)
    if type(document) is not dict or any(
        type(key) is not str for key in document
    ):
        _fail("historical benchmark TOML requires native string keys")
    for name in ("study", "resources"):
        table = document.get(name)
        if type(table) is not dict or any(
            type(key) is not str for key in table
        ):
            _fail("historical benchmark TOML requires native string keys")
    return _require_source_toml(document, text)


def _load_source(root: Path, relative: str) -> _StudySources:
    names = (
        "experiment.toml",
        "benchmark.toml",
        "raw.csv",
        "source-commit.txt",
    )
    sources = {name: _source(root, f"{relative}/{name}") for name in names}
    manifest_text = sources["experiment.toml"][0]
    benchmark_text = sources["benchmark.toml"][0]
    manifest_data = tomllib.loads(manifest_text)
    _ = _extension(manifest_data)
    manifest_data = _require_source_toml(manifest_data, manifest_text)
    extension_name = next(
        name for name in _SOURCE_EXTENSION_CONFIG if name in manifest_data
    )
    protocol = benchmark_protocol.parse_protocol(benchmark_text)
    if protocol.repetitions > _SOURCE_MAX_HISTORICAL_REPETITIONS:
        _fail("historical registered repetitions exceed bounded study limit")
    return _StudySources(
        manifest_data=manifest_data,
        benchmark_data=_admit_benchmark_data(benchmark_text),
        manifest=experiment_manifest.parse_manifest(manifest_text),
        protocol=protocol,
        records=_csv_rows(
            sources["raw.csv"][0],
            registered_fields=_SOURCE_REGISTERED_RAW_COLUMNS[extension_name],
            expected_rows=2 * protocol.repetitions,
        ),
        fingerprints={name: sources[name][1] for name in names},
        source_commit=sources["source-commit.txt"][0],
    )


def _declared_strategies(sources: _StudySources) -> tuple[str, str]:
    (
        extension,
        (
            candidate_key,
            accepted_key,
            size_key,
            candidate_calls_key,
        ),
    ) = _extension(sources.manifest_data)
    baseline = sources.benchmark_data["study"]["baseline"]
    candidate = extension[candidate_key]
    _quality_digest(extension)
    _require(
        baseline == extension["baseline_strategy"],
        "historical baseline disagrees with measurement",
    )
    _require(
        baseline == sources.manifest_data["verification"]["baseline"],
        "historical verification baseline differs",
    )
    _require(
        sources.protocol.repetitions
        == _registered_count(
            extension,
            "repetitions",
        ),
        "historical repetitions differ from preregistration",
    )
    run = sources.manifest.run
    _require(run is not None, "missing historical run")
    if run is not None:
        _require(
            extension["workload_sha256"] == run.workload_sha256,
            "historical measurement workload digest differs from run",
        )
    _paired_rows(
        sources.records,
        baseline,
        candidate,
        repetitions=sources.protocol.repetitions,
    )
    for row in sources.records:
        _quality_row(row, extension, accepted_key, size_key=size_key)
        _check_structural_fields(row, extension, baseline)
        claimed_calls = (
            _registered_count(extension, "baseline_verifier_calls")
            if row["strategy_id"] == baseline
            else _registered_count(extension, candidate_calls_key)
        )
        _require(
            _integer(row["independent_verifier_calls"], "verifier calls")
            == claimed_calls,
            "historical verifier-call counts differ from registered strategy",
        )
    return baseline, candidate


def _admitted_document(
    sources: _StudySources,
    relative: str,
) -> dict[str, Any]:
    run = sources.manifest.run
    if run is None:
        _fail("missing historical run")
    budget = sources.manifest_data["budget"]["memory_mib"]
    seconds = sources.manifest_data["budget"]["seconds"]
    _require(
        budget == sources.benchmark_data["resources"]["memory_mib"],
        "historical memory budget differs from protocol",
    )
    _require(
        type(seconds) is int and seconds > 0,
        "historical run requires positive budget seconds",
    )
    study = sources.benchmark_data["study"]
    return {
        "schema_version": 1,
        "study": {
            "id": study["id"],
            "question": study["question"],
            "hypothesis": study["hypothesis"],
            "baseline": study["baseline"],
            "rejection_observation": study["rejection_observation"],
            "stage": "classic-verified-block-research-paired-strategies",
            "target_profile": sources.manifest.target_profile,
            "host": run.host,
            "toolchain": run.toolchain,
            "budget": {
                "time_ns": seconds * _SOURCE_SECONDS_TO_NS,
                "memory_bytes": budget * _SOURCE_MIB_TO_BYTES,
            },
            "objectives": ["elapsed_ns"],
        },
        "observations": [
            _reported_row(row, sources.manifest, relative=relative)
            for row in sources.records
        ],
    }


def _require_source_json_encoder() -> None:
    """Reject shared JSON substitutions before accepting report bytes."""
    source_providers = (
        _SOURCE_JSON_ENCODER.encode is _SOURCE_JSON_ENCODE_METHOD,
        _SOURCE_JSON_ENCODER.iterencode is _SOURCE_JSON_ITERENCODE_METHOD,
        json.encoder.encode_basestring_ascii is _SOURCE_JSON_ASCII_ESCAPER,
        getattr(json.encoder, _SOURCE_C_FACTORY_NAME, None)
        is _SOURCE_JSON_C_FACTORY,
        getattr(json.encoder, _SOURCE_PY_FACTORY_NAME)
        is _SOURCE_JSON_PY_FACTORY,
    )
    if not all(source_providers):
        _fail("historical paired JSON serializer disagrees with source")


def _admitted_report_json(document: dict[str, Any]) -> str:
    """Seal historical report bytes against original JSON source providers.

    Returns:
        Exact, source-correlated JSON text.

    Encoder or writer disagreement raises HistoricalEvidenceError.

    """
    # The same late-bound class methods and global iterator factories serve
    # both paths. Reattest after each invocation, before trusting agreement.
    _require_source_json_encoder()
    try:
        source = _SOURCE_JSON_ENCODER().encode(document)
    except Exception as error:
        message = (
            f"historical paired JSON serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    _require_source_json_encoder()
    try:
        observed = json.dumps(document)
    except Exception as error:
        message = (
            f"historical paired JSON serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error
    _require_source_json_encoder()
    if (
        type(source) is not str
        or type(observed) is not str
        or observed != source
    ):
        _fail("historical paired JSON serializer disagrees with source")
    return source


def _build_report(root: Path, relative: str) -> dict[str, Any]:
    sources = _load_source(root, relative)
    _source_identity(
        sources.manifest,
        sources.protocol,
        relative,
        source_commit=sources.source_commit,
    )
    baseline, candidate = _declared_strategies(sources)
    document = _admitted_document(sources, relative)
    report = analyze.analyze(
        analyze.parse_document(_admitted_report_json(document))
    )
    report["historical_evidence"] = {
        "source": relative,
        "evidence_status": "source-reported-not-reverified",
        "source_sha256": sources.fingerprints,
        "reported_verifier_calls": _structural_counts(
            sources.records,
            baseline,
            candidate,
        ),
        "scope": (
            "Retained source-reported host measurements and quality-map "
            "parity; no new execution or independent verifier replay."
        ),
    }
    _recheck_source_fingerprints(root, relative, sources.fingerprints)
    return report


def build_report(root: Path, relative: str) -> dict[str, Any]:
    """Regenerate source-backed comparisons without new measurements.

    Returns:
        Arena report with source fingerprints and reported verifier caveats.

    Source disagreement raises HistoricalEvidenceError.

    Raises:
        OSError: A source file could not be read.

    """
    _admit_report_request(root, relative)
    try:
        return _build_report(root, relative)
    except OSError:
        # Preserve distinct filesystem failures for operator I/O diagnostics.
        raise
    except Exception as error:
        # Foreign exception subtypes may run arbitrary code in __str__.
        # Preserve useful diagnostics for exact native parser errors only.
        native_parser_errors = (
            KeyError,
            TypeError,
            ValueError,
            RecursionError,
            csv.Error,
            tomllib.TOMLDecodeError,
            _SOURCE_HISTORICAL_EVIDENCE_ERROR,
            evidence.EvidenceError,
            analyze.ArenaError,
            experiment_manifest.ExperimentManifestError,
            benchmark_protocol.BenchmarkProtocolError,
        )
        diagnostic = _native_error_detail(error, *native_parser_errors)
        message = f"historical paired source inconsistent: {diagnostic}"
        raise _SOURCE_HISTORICAL_EVIDENCE_ERROR(message) from error


def _admit_report_request(root: Path, relative: str) -> None:
    if type(root) is not type(Path()):
        _fail("historical paired root requires an exact native Path")
    if type(relative) is not str:
        _fail("historical paired source requires an exact string")
    if not relative.startswith("benchmarks/research/evidence/"):
        _fail("historical paired source must be under research evidence")


def main() -> int:
    """Read a retained paired research study and print an arena report.

    Returns:
        Zero for a matched source, two for a rejected source.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source")
    parser.add_argument("--root", type=Path, default=Path(__file__).parents[2])
    args = parser.parse_args()
    try:
        report = build_report(args.root, args.source)
        report_output.publish(report, sys.stdout)
    except (
        _SOURCE_HISTORICAL_EVIDENCE_ERROR,
        experiment_manifest.ExperimentManifestError,
        benchmark_protocol.BenchmarkProtocolError,
        report_output.ReportOutputError,
        OSError,
        UnicodeError,
    ) as error:
        detail = _native_error_detail(
            error,
            _SOURCE_HISTORICAL_EVIDENCE_ERROR,
            experiment_manifest.ExperimentManifestError,
            benchmark_protocol.BenchmarkProtocolError,
            report_output.ReportOutputError,
            OSError,
            FileNotFoundError,
            PermissionError,
            IsADirectoryError,
            NotADirectoryError,
            UnicodeError,
            UnicodeDecodeError,
            UnicodeEncodeError,
        )
        parser.exit(2, f"arena historical evidence: {detail}\n")
    except Exception as error:  # ruff: ignore[blind-except]
        # A substituted importer or publisher may raise an unregistered
        # ordinary failure. Fail nonzero without formatting foreign hooks.
        parser.exit(2, f"arena historical evidence: {type(error).__name__}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
