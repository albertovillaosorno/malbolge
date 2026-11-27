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
#   - Deterministic multi-objective summaries of retained trial records.
# - Must-Not:
#   - Execute guest programs, certify candidates, or invent measurements.
# - Allows:
#   - Inputs: versioned JSON study and per-trial observation records.
#   - Outputs: capacity and Pareto JSON on standard output.
#   - Side effects: read one caller-supplied input file.
# - Split-When:
#   - Independent experiment/benchmark manifest admission is implemented.
# - Merge-When:
#   - A repository-owned arena aggregator replaces this boundary.
# - Summary:
#   - Keeps failed trials and fair comparison cohorts visible.
# - Description:
#   - Summarizes reported verifier outcomes; never certifies them.
# - Usage:
#   - python3.14 -B benchmarks/arena/analyze.py records.json
# - Defaults:
#   - Unknown metrics, missing trials and mismatched workloads fail closed.
#

"""Deterministic capacity and Pareto analysis of reported benchmark trials."""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
from fractions import Fraction
import json
from math import comb
import ntpath
from operator import itemgetter
from pathlib import Path
import sys
from typing import Any
from typing import Never
from typing import cast

from benchmarks.arena import median_intervals
from benchmarks.arena import multiplicity
from benchmarks.arena import paired_exact_tests
from benchmarks.arena import report_output
from benchmarks.arena import study_file
from benchmarks.arena import success_intervals

# Holm admission must not share rebindable ranking/arithmetic helpers with
# the correction producer: both could otherwise agree on forged p-values.
_SOURCE_HOLM_SORTED = sorted
_SOURCE_HOLM_ENUMERATE = enumerate
_SOURCE_HOLM_MIN = min
_SOURCE_HOLM_MAX = max
_SOURCE_HOLM_RANK_KEY = itemgetter(1, 0)

# Inferential receipts must not use the same mutable public policy aliases
# as a substituted producer; fixed geometry is part of the 95% contract.
_SOURCE_MEDIAN_MIN_SAMPLES = median_intervals.MIN_SAMPLES
_SOURCE_MEDIAN_MAX_SAMPLES = median_intervals.MAX_SAMPLES
_SOURCE_MEDIAN_CONFIDENCE = median_intervals.REQUESTED_CONFIDENCE
_SOURCE_PAIRED_MAX_DISCORDANT_PAIRS = paired_exact_tests.MAX_DISCORDANT_PAIRS
_SOURCE_SUCCESS_MAX_ATTEMPTS = success_intervals.MAX_ATTEMPTS
_SOURCE_SUCCESS_GRID_DENOMINATOR = success_intervals.GRID_DENOMINATOR
_SOURCE_SUCCESS_TAIL_DENOMINATOR = success_intervals.TWO_SIDED_TAIL_DENOMINATOR

# Preserve the source decoder class, not just json.loads (which consults the
# mutable public JSONDecoder factory for custom object-pair hooks).
_SOURCE_JSON_DECODER = json.JSONDecoder
_SOURCE_DECODER_INIT = json.JSONDecoder.__init__
_SOURCE_DECODER_DECODE = json.JSONDecoder.decode
_SOURCE_DECODER_RAW = json.JSONDecoder.raw_decode
_SOURCE_OBJECT_PARSER_NAME = "JSONObject"
_SOURCE_ARRAY_PARSER_NAME = "JSONArray"
_SOURCE_STRING_PARSER_NAME = "scanstring"
_SOURCE_SCANNER_NAME = "scanner"
_SOURCE_SCANNER_FACTORY_NAME = "make_scanner"
_SOURCE_OBJECT_PARSER = getattr(json.decoder, _SOURCE_OBJECT_PARSER_NAME)
_SOURCE_ARRAY_PARSER = getattr(json.decoder, _SOURCE_ARRAY_PARSER_NAME)
_SOURCE_STRING_PARSER = getattr(json.decoder, _SOURCE_STRING_PARSER_NAME)
_SOURCE_SCANNER_MODULE = getattr(json.decoder, _SOURCE_SCANNER_NAME)
_SOURCE_SCANNER_FACTORY = getattr(
    getattr(json, _SOURCE_SCANNER_NAME), _SOURCE_SCANNER_FACTORY_NAME
)


_NATIVE_OS_ERRORS = (OSError, FileNotFoundError, PermissionError)
_RATIONAL_COMPONENTS = 2
_DIAGNOSTIC_INTEGER_BITS = 64
SCHEMA_VERSION = 1
SHA256_HEX_LENGTH = 64
SHA256_ALPHABET = frozenset("0123456789abcdef")
NUL = "\x00"
FIRST_SURROGATE = "\ud800"
LAST_SURROGATE = "\udfff"
BACKSLASH = "\\"
COLON = ":"
CURRENT_DIR = "."
PARENT_DIR = ".."
VERIFIED = "verified"
ACCEPTED = "accepted"
REJECTED = "rejected"
VERIFIER_REJECTED = "verifier_rejected"
NOT_RUN = "not_run"
ELAPSED = "elapsed_ns"
COST_METRICS = frozenset({
    ELAPSED,
    "artifact_bytes",
    "energy_uj",
    "runtime_steps",
    "peak_rss_bytes",
    "peak_vram_bytes",
    "verifier_ns",
})
OUTCOMES = frozenset({
    VERIFIED,
    VERIFIER_REJECTED,
    "no_solution",
    "resource_exhausted",
    "tool_failed",
})
MAX_INPUT_BYTES = 16 * 1024 * 1024
MIN_COMPARISON_ALGORITHMS = 2
PEAK_RSS = "peak_rss_bytes"
STUDY_FIELDS = {
    "id",
    "question",
    "hypothesis",
    "baseline",
    "rejection_observation",
    "stage",
    "target_profile",
    "host",
    "toolchain",
    "budget",
    "objectives",
}
OBSERVATION_FIELDS = {
    "algorithm",
    "case",
    "trial",
    "outcome",
    "verifier",
    "verifier_verdict",
    "experiment_manifest",
    "raw_sample",
    "metrics",
}
CASE_FIELDS = {"family", "version", "difficulty", "seed", "workload_sha256"}

# Native analyzer policy remains stable if public reporting aliases are changed.
_SOURCE_SCHEMA_VERSION = SCHEMA_VERSION
_SOURCE_SHA256_HEX_LENGTH = SHA256_HEX_LENGTH
_SOURCE_SHA256_ALPHABET = SHA256_ALPHABET
_SOURCE_NUL = NUL
_SOURCE_FIRST_SURROGATE = FIRST_SURROGATE
_SOURCE_LAST_SURROGATE = LAST_SURROGATE
_SOURCE_BACKSLASH = BACKSLASH
_SOURCE_COLON = COLON
_SOURCE_CURRENT_DIR = CURRENT_DIR
_SOURCE_PARENT_DIR = PARENT_DIR
_SOURCE_VERIFIED = VERIFIED
_SOURCE_ACCEPTED = ACCEPTED
_SOURCE_REJECTED = REJECTED
_SOURCE_VERIFIER_REJECTED = VERIFIER_REJECTED
_SOURCE_NOT_RUN = NOT_RUN
_SOURCE_ELAPSED = ELAPSED
_SOURCE_COST_METRICS = COST_METRICS
_SOURCE_OUTCOMES = OUTCOMES
_SOURCE_MAX_INPUT_BYTES = MAX_INPUT_BYTES
_SOURCE_MIN_COMPARISON_ALGORITHMS = MIN_COMPARISON_ALGORITHMS
_SOURCE_PEAK_RSS = PEAK_RSS
_SOURCE_STUDY_FIELDS = frozenset(STUDY_FIELDS)
_SOURCE_OBSERVATION_FIELDS = frozenset(OBSERVATION_FIELDS)
_SOURCE_CASE_FIELDS = frozenset(CASE_FIELDS)


class ArenaError(ValueError):
    """Invalid or incomparable arena evidence."""


# Retain the native typed rejection across source parsing and CLI diagnostics,
# even if a caller rebinds the public exception class after import.
_SOURCE_ARENA_ERROR = ArenaError


def _fail(message: str) -> Never:
    raise _SOURCE_ARENA_ERROR(message)


def _native_error_detail(
    error: Exception, *trusted: type[Exception]
) -> str | None:
    """Retain native diagnostics without formatting foreign arguments.

    Returns:
        Exact admitted diagnostic text, or no native detail.

    """
    if type(error) not in trusted:
        return None
    arguments = error.args
    if len(arguments) == 1 and type(arguments[0]) is str:
        return arguments[0]
    return _native_errno_detail(error, arguments)


def _native_errno_detail(
    error: Exception, arguments: tuple[object, ...]
) -> str | None:
    if type(error) not in _NATIVE_OS_ERRORS:
        return None
    if (
        len(arguments) == _RATIONAL_COMPONENTS
        and type(arguments[0]) is int
        and type(arguments[1]) is str
    ):
        number, message = cast("tuple[int, str]", arguments)
        return f"{type(error).__name__}: [Errno {number}] {message}"
    return None


def _mapping(
    value: object, keys: set[str] | frozenset[str], where: str
) -> dict[str, Any]:
    if (
        type(value) is not dict
        or any(type(name) is not str for name in value)
        or set(value) != keys
    ):
        _fail(f"{where}: expected fields {sorted(keys)}")
    return value


def _text(value: object, where: str) -> str:
    if type(value) is not str or not value or value.strip() != value:
        _fail(f"{where}: expected nonempty, unpadded text")
    if _SOURCE_NUL in value:
        _fail(f"{where}: NUL not allowed")
    # JSON can encode lone UTF-16 surrogates as ASCII escapes. Once decoded,
    # those are not Unicode scalar values and cannot form stable UTF-8-backed
    # study identities, verifier names, or physical artifact paths.
    if any(
        _SOURCE_FIRST_SURROGATE <= scalar <= _SOURCE_LAST_SURROGATE
        for scalar in value
    ):
        _fail(f"{where}: unpaired Unicode surrogate not allowed")
    return value


def _integer(value: object, where: str, *, positive: bool = False) -> int:
    if type(value) is not int or value < int(positive):
        kind = "positive" if positive else "nonnegative"
        _fail(f"{where}: expected {kind} integer")
    return value


def _hash(value: object, where: str) -> str:
    text = _text(value, where)
    if (
        len(text) != _SOURCE_SHA256_HEX_LENGTH
        or not set(text) <= _SOURCE_SHA256_ALPHABET
    ):
        _fail(f"{where}: expected lowercase SHA-256 hex")
    return text


def _relative(value: object, where: str) -> str:
    path = _text(value, where)
    if path.startswith(("/", _SOURCE_BACKSLASH)) or _SOURCE_BACKSLASH in path:
        _fail(f"{where}: expected repository-relative path")
    segments = path.split("/")
    if _SOURCE_COLON in path or set(segments) & {
        "",
        _SOURCE_CURRENT_DIR,
        _SOURCE_PARENT_DIR,
    }:
        _fail(f"{where}: expected canonical repository-relative path")
    # Evidence names are portable identifiers, not merely POSIX paths. Do
    # not let a Linux-accepted name alias a Windows device, stream, wildcard,
    # trailing-dot/space segment, or control-character pathname.
    if any(ntpath.isreserved(segment) for segment in segments):
        _fail(f"{where}: reserved Windows pathname segment")
    return path


def _pairs(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            _fail(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def _reject_constant(value: str) -> Never:
    _fail(f"nonfinite JSON number: {value}")


def _objectives(value: object) -> list[str]:
    if type(value) is not list or not value:
        _fail("study.objectives: expected nonempty list")
    if any(
        type(item) is not str or item not in _SOURCE_COST_METRICS
        for item in value
    ):
        _fail("study.objectives: unknown cost metric")
    if len(set(value)) != len(value):
        _fail("study.objectives: duplicate cost metric")
    return value


def _study(value: object) -> dict[str, Any]:
    study = _mapping(value, _SOURCE_STUDY_FIELDS, "study")
    text_fields = _SOURCE_STUDY_FIELDS - {"budget", "objectives"}
    for name in sorted(text_fields):
        _text(study[name], f"study.{name}")
    budget = _mapping(study["budget"], {"time_ns", "memory_bytes"}, "budget")
    for name, quantity in budget.items():
        _integer(quantity, f"budget.{name}", positive=True)
    _objectives(study["objectives"])
    return study


def _case(value: object, where: str) -> dict[str, Any]:
    case = _mapping(value, _SOURCE_CASE_FIELDS, f"{where}.case")
    _text(case["family"], f"{where}.case.family")
    for key in ("version", "difficulty"):
        _integer(case[key], f"{where}.case.{key}", positive=True)
    _integer(case["seed"], f"{where}.case.seed")
    _hash(case["workload_sha256"], f"{where}.case.workload_sha256")
    return case


def _verdict(row: dict[str, Any], where: str) -> None:
    outcome = row["outcome"]
    if type(outcome) is not str or outcome not in _SOURCE_OUTCOMES:
        _fail(f"{where}.outcome: unknown outcome")
    verifier = _text(row["verifier"], f"{where}.verifier")
    verdict = row["verifier_verdict"]
    if type(verdict) is not str or verdict not in {
        _SOURCE_ACCEPTED,
        _SOURCE_REJECTED,
        _SOURCE_NOT_RUN,
    }:
        _fail(f"{where}.verifier_verdict: unknown verdict")
    accepted = (outcome == _SOURCE_VERIFIED) == (verdict == _SOURCE_ACCEPTED)
    rejected = (outcome == _SOURCE_VERIFIER_REJECTED) == (
        verdict == _SOURCE_REJECTED
    )
    separate = outcome != _SOURCE_VERIFIED or verifier != row["algorithm"]
    if not (accepted and rejected and separate):
        _fail(f"{where}: inconsistent independent verifier evidence")


def _metrics_shape(value: object, where: str) -> dict[str, int]:
    if (
        type(value) is not dict
        or any(type(name) is not str for name in value)
        or not set(value) <= _SOURCE_COST_METRICS
    ):
        _fail(f"{where}.metrics: unknown metric")
    if _SOURCE_ELAPSED not in value:
        _fail(f"{where}.metrics: elapsed_ns required even on failure")
    for name, quantity in value.items():
        _integer(quantity, f"{where}.metrics.{name}")
    return value


def _metrics(
    row: dict[str, Any],
    objectives: list[str],
    where: str,
    *,
    budget: dict[str, int],
) -> None:
    metrics = _metrics_shape(row["metrics"], where)
    if row["outcome"] != _SOURCE_VERIFIED:
        return
    if not set(objectives) <= set(metrics):
        _fail(f"{where}: verified trial missing declared objective")
    _within_budget(metrics, budget, where)


def _within_budget(
    metrics: dict[str, int],
    budget: dict[str, int],
    where: str,
) -> None:
    if metrics[_SOURCE_ELAPSED] > budget["time_ns"]:
        _fail(f"{where}: verified elapsed time exceeds study budget")
    if (
        _SOURCE_PEAK_RSS in metrics
        and metrics[_SOURCE_PEAK_RSS] > budget["memory_bytes"]
    ):
        _fail(f"{where}: verified resident memory exceeds study budget")


def _observation(
    value: object,
    objectives: list[str],
    index: int,
    *,
    budget: dict[str, int],
) -> dict[str, Any]:
    where = f"observations[{index}]"
    row = _mapping(value, _SOURCE_OBSERVATION_FIELDS, where)
    _text(row["algorithm"], f"{where}.algorithm")
    _case(row["case"], where)
    _integer(row["trial"], f"{where}.trial")
    _verdict(row, where)
    _relative(row["experiment_manifest"], f"{where}.experiment_manifest")
    _relative(row["raw_sample"], f"{where}.raw_sample")
    _metrics(row, objectives, where, budget=budget)
    return row


def _trial_key(row: dict[str, Any]) -> tuple[Any, ...]:
    case = row["case"]
    return (
        row["algorithm"],
        case["family"],
        case["version"],
        case["difficulty"],
        case["seed"],
        row["trial"],
    )


def _admit_json_text(text: str) -> None:
    if type(text) is not str:
        _fail("arena JSON requires exact string input")
    if len(text) > _SOURCE_MAX_INPUT_BYTES:
        _fail("arena JSON exceeds 16 MiB limit")
    try:
        byte_length = len(text.encode("utf-8"))
    except UnicodeError as error:
        message = "arena JSON input cannot be encoded as UTF-8"
        raise _SOURCE_ARENA_ERROR(message) from error
    if byte_length > _SOURCE_MAX_INPUT_BYTES:
        _fail("arena JSON exceeds 16 MiB limit")


def _decode_document(text: str) -> object:
    _admit_json_text(text)
    try:
        return json.loads(
            text,
            object_pairs_hook=_pairs,
            parse_constant=_reject_constant,
        )
    except _SOURCE_ARENA_ERROR as error:
        # Preserve exact local hook rejections, never foreign subclasses.
        if _native_error_detail(error, _SOURCE_ARENA_ERROR) is not None:
            raise
        message = f"invalid arena JSON: {type(error).__name__}"
        raise _SOURCE_ARENA_ERROR(message) from error
    except Exception as error:
        # An unexpected ordinary decoder fault must remain an arena rejection;
        # foreign exception subclasses can execute code in __str__.
        native_errors = (
            json.JSONDecodeError,
            ValueError,
            TypeError,
            RecursionError,
        )
        detail = (
            _native_error_detail(error, *native_errors) or type(error).__name__
        )
        message = f"invalid arena JSON: {detail}"
        raise _SOURCE_ARENA_ERROR(message) from error


def admit_document(document: object) -> dict[str, Any]:
    """Admit exact native JSON shape and reported trial identities.

    Returns:
        The structurally checked input mapping, not authenticated evidence.

    Invalid fields or trial identities raise ArenaError.

    """
    root = _mapping(
        document,
        {"schema_version", "study", "observations"},
        "root",
    )
    version = root["schema_version"]
    if type(version) is not int or version != _SOURCE_SCHEMA_VERSION:
        _fail("unsupported arena schema version")
    study = _study(root["study"])
    observations = root["observations"]
    if type(observations) is not list or not observations:
        _fail("observations: expected nonempty array")
    seen: set[tuple[Any, ...]] = set()
    for index, item in enumerate(observations):
        row = _observation(
            item,
            study["objectives"],
            index,
            budget=study["budget"],
        )
        key = _trial_key(row)
        if key in seen:
            _fail(f"observations[{index}]: duplicate algorithm/case/trial")
        seen.add(key)
    return root


def _require_original_json_decoder() -> None:
    """Reject shared decoder substitutions before accepting reported trials."""
    if (
        _SOURCE_JSON_DECODER.__init__ is not _SOURCE_DECODER_INIT
        or _SOURCE_JSON_DECODER.decode is not _SOURCE_DECODER_DECODE
        or _SOURCE_JSON_DECODER.raw_decode is not _SOURCE_DECODER_RAW
    ):
        _fail("invalid arena source JSON decoder provider changed")
    if (
        getattr(json.decoder, _SOURCE_OBJECT_PARSER_NAME)
        is not _SOURCE_OBJECT_PARSER
        or getattr(json.decoder, _SOURCE_ARRAY_PARSER_NAME)
        is not _SOURCE_ARRAY_PARSER
        or getattr(json.decoder, _SOURCE_STRING_PARSER_NAME)
        is not _SOURCE_STRING_PARSER
    ):
        _fail("invalid arena source JSON decoder provider changed")
    if (
        getattr(json.decoder, _SOURCE_SCANNER_NAME)
        is not _SOURCE_SCANNER_MODULE
        or getattr(
            getattr(json, _SOURCE_SCANNER_NAME), _SOURCE_SCANNER_FACTORY_NAME
        )
        is not _SOURCE_SCANNER_FACTORY
    ):
        _fail("invalid arena source JSON decoder provider changed")


def parse_document(text: str) -> dict[str, Any]:
    """Admit exact version-one input and all reported outcomes.

    Returns:
        A structurally admitted study; references are not authenticated.

    """
    _require_original_json_decoder()
    admitted = admit_document(_decode_document(text))
    _require_original_json_decoder()
    # A substituted public decoder can return an exact native study whose
    # claimed trials and metrics were never present in the supplied JSON.
    # After complete native-shape admission, independent source comparison
    # uses only JSON primitives, so no foreign equality hooks are invoked.
    try:
        source = _SOURCE_JSON_DECODER(
            object_pairs_hook=_pairs,
            parse_constant=_reject_constant,
        ).decode(text)
        _require_original_json_decoder()
    except _SOURCE_ARENA_ERROR as error:
        if type(error) is _SOURCE_ARENA_ERROR:
            raise
        message = "invalid arena source JSON"
        raise _SOURCE_ARENA_ERROR(message) from error
    except Exception as error:
        message = "invalid arena source JSON"
        raise _SOURCE_ARENA_ERROR(message) from error
    # Raw JSON equality alone would treat true == 1 and 1.0 == 1; the
    # independent source also needs exact schema and primitive-type checks.
    source_admitted = admit_document(source)
    if admitted != source_admitted:
        _fail("arena document differs from source JSON")
    # An equivalent public adapter may retain and mutate its returned dict.
    # Admit only independent source-decoder objects after corroboration.
    return source_admitted


def _case_key(row: dict[str, Any]) -> tuple[Any, ...]:
    case = row["case"]
    return (case["family"], case["version"], case["difficulty"])


def _median_fraction(values: list[Fraction]) -> Fraction:
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[middle]
    return (ordered[middle - 1] + ordered[middle]) / 2


def _exact_pair(value: Fraction) -> list[int]:
    return [value.numerator, value.denominator]


def _exact_median(values: list[int]) -> list[int]:
    return _exact_pair(_median_fraction([Fraction(value) for value in values]))


def _exact_mad(values: list[int]) -> list[int]:
    values_as_fractions = [Fraction(value) for value in values]
    center = _median_fraction(values_as_fractions)
    deviations = [abs(value - center) for value in values_as_fractions]
    return _exact_pair(_median_fraction(deviations))


def _dominates(
    a: dict[str, Any], b: dict[str, Any], objectives: list[str]
) -> bool:
    # More verified trials is better; every declared cost is minimized.
    if a["verified"] < b["verified"]:
        return False
    cost_pairs = [
        (Fraction(*a["medians"][name]), Fraction(*b["medians"][name]))
        for name in objectives
    ]
    if any(left > right for left, right in cost_pairs):
        return False
    return a["verified"] > b["verified"] or any(
        left < right for left, right in cost_pairs
    )


def _workload_key(row: dict[str, Any]) -> tuple[Any, ...]:
    return (row["case"]["seed"], row["case"]["workload_sha256"], row["trial"])


def _cohort(rows: list[dict[str, Any]]) -> set[tuple[Any, ...]]:
    return {_workload_key(row) for row in rows}


def _verifier_cohort(rows: list[dict[str, Any]]) -> set[tuple[Any, ...]]:
    return {
        (
            row["case"]["seed"],
            row["case"]["workload_sha256"],
            row["trial"],
            row["verifier"],
        )
        for row in rows
    }


def _paired_outcomes(
    pairs: list[tuple[dict[str, Any], dict[str, Any]]],
) -> dict[str, int]:
    names = {
        (True, True): "both_verified",
        (True, False): "baseline_only_verified",
        (False, True): "candidate_only_verified",
        (False, False): "neither_verified",
    }
    counts = dict.fromkeys(names.values(), 0)
    for baseline, candidate in pairs:
        state = (
            baseline["outcome"] == _SOURCE_VERIFIED,
            candidate["outcome"] == _SOURCE_VERIFIED,
        )
        counts[names[state]] += 1
    return counts


def _binomial_prefix_reverse(size: int, through: int) -> int:
    """Sum binomial coefficients from an independent high-rank anchor.

    Returns:
        Exact integer sum through the selected rank.

    """
    coefficient = comb(size, through)
    total = 0
    for index in range(through, -1, -1):
        total += coefficient
        if index:
            coefficient = coefficient * index // (size - index + 1)
    return total


def _exact_median_rank_reference(size: int) -> tuple[int, Fraction]:
    """Find the largest eligible symmetric median rank independently.

    Returns:
        The selected order-statistic rank and exact confidence fraction.

    """
    denominator = 1 << size
    confidence = _SOURCE_MEDIAN_CONFIDENCE
    lower_rank = 0
    upper_rank = size // 2 + 1
    while upper_rank - lower_rank > 1:
        rank = (lower_rank + upper_rank) // 2
        excluded_tail = _binomial_prefix_reverse(size, rank - 1)
        remainder = denominator - 2 * excluded_tail
        if (
            remainder * confidence.denominator
            >= confidence.numerator * denominator
        ):
            lower_rank = rank
        else:
            upper_rank = rank
    if lower_rank == 0:
        _fail("median interval receipt has no eligible exact confidence rank")
    tail = _binomial_prefix_reverse(size, lower_rank - 1)
    return lower_rank, Fraction(denominator - 2 * tail, denominator)


def _median_interval_receipt(values: list[int]) -> dict[str, Any] | None:
    """Accept only native, bounded and owned median inference metadata.

    Returns:
        Canonical copied endpoints/coverage, or no eligible interval.

    """
    try:
        # Preserve the original admitted trial costs for receipt validation.
        # The inferential helper only receives an isolated, mutable copy.
        receipt: object = median_intervals.median_interval_95(values.copy())
    except Exception as error:
        message = "median interval computation failed"
        raise _SOURCE_ARENA_ERROR(message) from error
    count = len(values)
    if count < _SOURCE_MEDIAN_MIN_SAMPLES or count > _SOURCE_MEDIAN_MAX_SAMPLES:
        if receipt is not None:
            _fail("median interval receipt has unsupported sample count")
        return None
    admitted = _admit_median_shape(receipt, count)
    lower, upper = admitted["lower"], admitted["upper"]
    ordered = sorted(values)
    _require_median_endpoints(lower, upper, ordered, count=count)
    rational = _median_coverage(admitted["coverage"], count)
    _require_median_rank((lower, upper), rational, ordered, count=count)
    # Never publish the dependency's mutable mapping or fraction list.
    return {
        "lower": lower,
        "upper": upper,
        "coverage": [rational.numerator, rational.denominator],
        "sample_count": count,
    }


def _admit_median_shape(receipt: object, count: int) -> dict[str, Any]:
    fields = {"lower", "upper", "coverage", "sample_count"}
    if (
        type(receipt) is not dict
        or any(type(name) is not str for name in receipt)
        or set(receipt) != fields
    ):
        _fail("median interval receipt has invalid native source identity")
    if (
        type(receipt["sample_count"]) is not int
        or receipt["sample_count"] != count
        or type(receipt["lower"]) is not int
    ):
        _fail("median interval receipt has invalid native source identity")
    if type(receipt["upper"]) is not int:
        _fail("median interval receipt has invalid native source identity")
    return receipt


def _require_median_endpoints(
    lower: int, upper: int, ordered: list[int], *, count: int
) -> None:
    message = "median interval receipt does not bound observed sample median"
    if lower > upper or lower not in ordered or upper not in ordered:
        _fail(message)
    if (
        not lower <= ordered[(count - 1) // 2]
        or not ordered[count // 2] <= upper
    ):
        _fail(message)


def _median_coverage(coverage: object, count: int) -> Fraction:
    if (
        type(coverage) is not list
        or len(coverage) != _RATIONAL_COMPONENTS
        or any(type(number) is not int for number in coverage)
    ):
        _fail("median interval receipt requires exact native coverage")
    numerator, denominator = coverage
    message = "median interval receipt has invalid rational coverage"
    if (
        denominator < 1
        or denominator > (1 << count)
        or denominator & (denominator - 1) != 0
    ):
        _fail(message)
    if not 0 <= numerator <= denominator:
        _fail(message)
    rational = Fraction(numerator, denominator)
    if (
        rational < _SOURCE_MEDIAN_CONFIDENCE
        or [rational.numerator, rational.denominator] != coverage
    ):
        _fail("median interval receipt has unsupported confidence coverage")
    return rational


def _require_median_rank(
    endpoints: tuple[int, int],
    rational: Fraction,
    ordered: list[int],
    *,
    count: int,
) -> None:
    lower, upper = endpoints
    rank, expected_coverage = _exact_median_rank_reference(count)
    if (
        lower != ordered[rank - 1]
        or upper != ordered[-rank]
        or rational != expected_coverage
    ):
        message = (
            "median interval receipt differs from exact "
            "order-statistic interval"
        )
        _fail(message)


def _paired_sign_reference(left: int, right: int) -> Fraction:
    """Independently reconstruct a two-sided exact null probability.

    Anchor at Python's integer binomial coefficient for the smaller side,
    then sum downward using the inverse ratio. The candidate helper instead
    builds upward from the zero-discordance coefficient, so this is an
    independent integer-arithmetic receipt check, not a statistical claim.

    Returns:
        The exact bounded two-sided probability.

    """
    count = left + right
    smaller = min(left, right)
    coefficient = comb(count, smaller)
    tail = 0
    for rank in range(smaller, -1, -1):
        tail += coefficient
        if rank:
            coefficient = coefficient * rank // (count - rank + 1)
    return min(Fraction(1), Fraction(2 * tail, 1 << count))


def _paired_sign_receipt(left: int, right: int) -> dict[str, Any] | None:
    """Admit and own bounded exact paired-sign helper metadata.

    Returns:
        Canonical native probability or unavailable for no eligible pairs.

    """
    try:
        receipt: object = paired_exact_tests.two_sided_sign_test(left, right)
    except Exception as error:
        message = "paired exact computation failed"
        raise _SOURCE_ARENA_ERROR(message) from error
    count = left + right
    if count == 0 or count > _SOURCE_PAIRED_MAX_DISCORDANT_PAIRS:
        if receipt is not None:
            _fail("paired exact receipt fabricates ineligible discordance")
        return None
    rational = _admit_paired_probability(receipt, count)
    if rational != _paired_sign_reference(left, right):
        _fail("paired exact receipt differs from exact binomial probability")
    # A dependency's retained list must not be able to rewrite published p.
    return {
        "discordant_pairs": count,
        "p_two_sided": [rational.numerator, rational.denominator],
    }


def _admit_paired_probability(receipt: object, count: int) -> Fraction:
    message = "paired exact receipt has invalid source count identity"
    if (
        type(receipt) is not dict
        or any(type(key) is not str for key in receipt)
        or set(receipt) != {"discordant_pairs", "p_two_sided"}
    ):
        _fail(message)
    if (
        type(receipt["discordant_pairs"]) is not int
        or receipt["discordant_pairs"] != count
    ):
        _fail(message)
    return _paired_probability(receipt["p_two_sided"], count)


def _paired_probability(pair: object, count: int) -> Fraction:
    if (
        type(pair) is not list
        or len(pair) != _RATIONAL_COMPONENTS
        or any(type(value) is not int for value in pair)
    ):
        _fail("paired exact receipt requires native rational probability")
    numerator, denominator = pair
    message = "paired exact receipt has invalid rational probability"
    if (
        denominator < 1
        or denominator > (1 << count)
        or denominator & (denominator - 1) != 0
    ):
        _fail(message)
    if not 1 <= numerator <= denominator:
        _fail(message)
    rational = Fraction(numerator, denominator)
    if [rational.numerator, rational.denominator] != pair:
        _fail("paired exact receipt has noncanonical rational probability")
    return rational


def _paired_cost(
    pairs: list[tuple[dict[str, Any], dict[str, Any]]],
    name: str,
    *,
    median_intervals_95: bool = False,
    paired_exact_tests_enabled: bool = False,
) -> dict[str, Any]:
    differences = [
        candidate["metrics"][name] - baseline["metrics"][name]
        for baseline, candidate in pairs
        if baseline["outcome"] == _SOURCE_VERIFIED
        and candidate["outcome"] == _SOURCE_VERIFIED
    ]
    result = {
        "candidate_lower": sum(diff < 0 for diff in differences),
        "candidate_equal": sum(diff == 0 for diff in differences),
        "candidate_higher": sum(diff > 0 for diff in differences),
        "median_candidate_minus_baseline": (
            _exact_median(differences) if differences else None
        ),
    }
    if median_intervals_95:
        result["median_confidence_interval_95"] = _median_interval_receipt(
            differences
        )
    if paired_exact_tests_enabled:
        result["paired_sign_test"] = _paired_sign_receipt(
            result["candidate_lower"],
            result["candidate_higher"],
        )
    return result


@dataclass(frozen=True, slots=True)
class _AnalysisPolicy:
    objectives: list[str]
    median_intervals_95: bool
    paired_exact_tests: bool


def _paired_per_cohort(
    key: tuple[Any, ...],
    algorithms: dict[str, list[dict[str, Any]]],
    baseline: str,
    *,
    policy: _AnalysisPolicy,
) -> list[dict[str, Any]]:
    baseline_rows = sorted(algorithms[baseline], key=_workload_key)
    result = []
    for algorithm, candidate in sorted(algorithms.items()):
        if algorithm == baseline:
            continue
        paired = list(
            zip(
                baseline_rows,
                sorted(candidate, key=_workload_key),
                strict=True,
            )
        )
        outcomes = _paired_outcomes(paired)
        paired_report = {
            "family": key[0],
            "version": key[1],
            "difficulty": key[2],
            "baseline": baseline,
            "algorithm": algorithm,
            "paired_trials": len(paired),
            "outcomes": outcomes,
            "cost_differences": {
                name: _paired_cost(
                    paired,
                    name,
                    median_intervals_95=policy.median_intervals_95,
                    paired_exact_tests_enabled=policy.paired_exact_tests,
                )
                for name in policy.objectives
            },
        }
        if policy.paired_exact_tests:
            paired_report["verification_asymmetry_test"] = _paired_sign_receipt(
                outcomes["baseline_only_verified"],
                outcomes["candidate_only_verified"],
            )
        result.append(paired_report)
    return result


def _point(
    algorithm: str,
    key: tuple[Any, ...],
    rows: list[dict[str, Any]],
    *,
    policy: _AnalysisPolicy,
) -> dict[str, Any]:
    successes = [row for row in rows if row["outcome"] == _SOURCE_VERIFIED]
    success_values = {
        name: [row["metrics"][name] for row in successes]
        for name in policy.objectives
    }
    all_elapsed = [row["metrics"][_SOURCE_ELAPSED] for row in rows]
    point = {
        "algorithm": algorithm,
        "family": key[0],
        "version": key[1],
        "difficulty": key[2],
        "attempts": len(rows),
        "verified": len(successes),
        "success_fraction": [len(successes), len(rows)],
        "outcomes": {
            kind: sum(row["outcome"] == kind for row in rows)
            for kind in sorted(_SOURCE_OUTCOMES)
        },
        "medians": {
            name: _exact_median(values) if values else None
            for name, values in success_values.items()
        },
        "median_absolute_deviation": {
            name: _exact_mad(values) if values else None
            for name, values in success_values.items()
        },
        "successful_range": {
            name: [min(values), max(values)] if values else None
            for name, values in success_values.items()
        },
        "all_attempt_elapsed_ns": {
            "median": _exact_median(all_elapsed),
            "median_absolute_deviation": _exact_mad(all_elapsed),
            "range": [min(all_elapsed), max(all_elapsed)],
        },
    }
    if policy.median_intervals_95:
        point["median_confidence_intervals_95"] = {
            name: _median_interval_receipt(values)
            for name, values in success_values.items()
        }
        point["all_attempt_elapsed_ns"]["median_confidence_interval_95"] = (
            _median_interval_receipt(all_elapsed)
        )
    return point


def _frontier(
    key: tuple[Any, ...],
    points: list[dict[str, Any]],
    objectives: list[str],
) -> dict[str, Any]:
    successful = [point for point in points if point["verified"] > 0]
    winners = sorted(
        point["algorithm"]
        for point in successful
        if not any(
            _dominates(other, point, objectives)
            for other in successful
            if other is not point
        )
    )
    return {
        "family": key[0],
        "version": key[1],
        "difficulty": key[2],
        "algorithms": winners,
        "excluded_without_verified_solution": sorted(
            point["algorithm"] for point in points if point["verified"] == 0
        ),
    }


def _capacities(curve: list[dict[str, Any]]) -> list[dict[str, Any]]:
    groups: dict[tuple[str, str, int], list[int]] = defaultdict(list)
    for point in curve:
        key = (point["algorithm"], point["family"], point["version"])
        if point["verified"] > 0:
            groups[key].append(point["difficulty"])
        else:
            _ = groups[key]
    return [
        {
            "algorithm": key[0],
            "family": key[1],
            "version": key[2],
            "highest_observed_verified_difficulty": max(values, default=None),
        }
        for key, values in sorted(groups.items())
    ]


def _validate_comparison(
    key: tuple[Any, ...],
    algorithms: dict[str, list[dict[str, Any]]],
    baseline: str,
) -> None:
    # Preserve exact numeric identities in the report, but never ask Python
    # to format a caller-supplied integer beyond its decimal safety limit.
    diagnostic_key = tuple(
        "<integer over 64 bits>"
        if type(part) is int and part.bit_length() > _DIAGNOSTIC_INTEGER_BITS
        else part
        for part in key
    )
    first = _cohort(next(iter(algorithms.values())))
    if any(_cohort(rows) != first for rows in algorithms.values()):
        _fail(f"unmatched trial/workload cohort for {diagnostic_key}")
    verifier_reference = _verifier_cohort(next(iter(algorithms.values())))
    if any(
        _verifier_cohort(rows) != verifier_reference
        for rows in algorithms.values()
    ):
        _fail(f"unmatched verifier cohort for {diagnostic_key}")
    if baseline not in algorithms:
        _fail(f"missing declared baseline for {diagnostic_key}")
    if len(algorithms) < _SOURCE_MIN_COMPARISON_ALGORITHMS:
        _fail(
            f"no comparison algorithm for declared baseline in {diagnostic_key}"
        )


def _paired_test_records(
    comparisons: list[dict[str, Any]],
    objectives: list[str],
) -> list[dict[str, Any]]:
    records = []
    for comparison in comparisons:
        outcome = comparison["verification_asymmetry_test"]
        if outcome is not None:
            records.append(outcome)
        for name in objectives:
            cost = comparison["cost_differences"][name]["paired_sign_test"]
            if cost is not None:
                records.append(cost)
    return records


def _admit_holm_receipt(
    raw: list[Fraction],
    receipt: object,
) -> list[Fraction]:
    """Require one exact native Holm adjustment before report mutation.

    Returns:
        An owned list of the admitted rational adjustments.

    """
    if (
        type(receipt) is not list
        or len(receipt) != len(raw)
        or any(type(value) is not Fraction for value in receipt)
    ):
        _fail("Holm receipt has invalid native family shape")
    if any(not 0 <= value <= 1 for value in receipt):
        _fail("Holm receipt has invalid rational probability")

    # The helper computes candidates; this small exact order-statistic check
    # independently admits the whole returned family, including tied ranks.
    # Verify all entries before publishing even the first adjusted value.
    required = Fraction(0)
    for rank, (index, probability) in _SOURCE_HOLM_ENUMERATE(
        _SOURCE_HOLM_SORTED(
            _SOURCE_HOLM_ENUMERATE(raw), key=_SOURCE_HOLM_RANK_KEY
        )
    ):
        required = _SOURCE_HOLM_MAX(
            required,
            _SOURCE_HOLM_MIN(Fraction(1), (len(raw) - rank) * probability),
        )
        if receipt[index] != required:
            _fail("Holm receipt differs from exact family correction")
    return list(receipt)


def _adjust_paired_tests(
    comparisons: list[dict[str, Any]],
    objectives: list[str],
) -> int:
    records = _paired_test_records(comparisons, objectives)
    raw = [Fraction(*record["p_two_sided"]) for record in records]
    try:
        # The helper must not gain ownership of the independently admitted
        # family used to verify its own result.
        untrusted: object = multiplicity.holm_adjusted(raw.copy())
    except Exception as error:
        message = "Holm adjustment computation failed"
        raise _SOURCE_ARENA_ERROR(message) from error
    adjusted = _admit_holm_receipt(raw, untrusted)
    for record, probability in zip(records, adjusted, strict=True):
        record["p_holm_adjusted"] = _exact_pair(probability)
    return len(records)


def _statistical_report_policy(
    report: dict[str, Any],
    policy: _AnalysisPolicy,
    *,
    adjust_paired_tests: bool,
) -> None:
    if adjust_paired_tests and not policy.paired_exact_tests:
        _fail("Holm adjustment requires --paired-exact-tests")
    if policy.median_intervals_95:
        report["median_interval_policy"] = {
            "method": "exact-symmetric-binomial-order-statistics",
            "requested_confidence": [19, 20],
            "minimum_samples": _SOURCE_MEDIAN_MIN_SAMPLES,
            "maximum_samples": _SOURCE_MEDIAN_MAX_SAMPLES,
            "assumptions": (
                "Independent identically distributed trials; bounds are "
                "conservative under ties. Conditional success-only and "
                "both-success paired intervals do not generalize to failures. "
                "Sample independence and physical measurements are not "
                "established by this analyzer."
            ),
            "pareto_uses_intervals": False,
        }
    if policy.paired_exact_tests:
        report["paired_exact_test_policy"] = {
            "method": "two-sided-exact-conditional-binomial",
            "maximum_discordant_pairs": _SOURCE_PAIRED_MAX_DISCORDANT_PAIRS,
            "multiple_testing_adjustment": "none",
            "assumptions": (
                "Independent matched pairs, symmetric discordant signs under "
                "the null. Outcome asymmetry conditions on one verified arm, "
                "while cost signs condition on both verified and exclude ties. "
                "Source-reported verification, sampling independence and "
                "physical measurements are not authenticated. Unadjusted "
                "p-values do not establish statistical significance after "
                "multiple comparisons."
            ),
            "pareto_uses_tests": False,
        }
    if adjust_paired_tests:
        tested = _adjust_paired_tests(
            report["paired_baseline_comparisons"],
            policy.objectives,
        )
        report["paired_exact_test_policy"].update({
            "multiple_testing_adjustment": "Holm-Bonferroni",
            "adjustment_family": (
                "all paired outcome and cost tests in this study"
            ),
            "adjustment_family_size": tested,
            "adjusted_p_values_are_significance_decisions": False,
        })


def analyze(
    document: dict[str, Any],
    *,
    median_intervals_95: bool = False,
    paired_exact_tests_enabled: bool = False,
    adjust_paired_tests: bool = False,
) -> dict[str, Any]:
    """Summarize exact trial counts and matched Pareto sets.

    Returns:
        Deterministically ordered capacity and conditional Pareto evidence.

    """
    if any(
        type(value) is not bool
        for value in (
            median_intervals_95,
            paired_exact_tests_enabled,
            adjust_paired_tests,
        )
    ):
        _fail("arena inference options require exact booleans")
    _ = admit_document(document)
    study = document["study"]
    objectives: list[str] = study["objectives"]
    policy = _AnalysisPolicy(
        objectives,
        median_intervals_95,
        paired_exact_tests_enabled,
    )
    grouped: dict[tuple[Any, ...], dict[str, list[dict[str, Any]]]] = (
        defaultdict(lambda: defaultdict(list))
    )
    for row in document["observations"]:
        grouped[_case_key(row)][row["algorithm"]].append(row)
    capacity = []
    frontiers = []
    paired_comparisons = []
    for key, algorithms in sorted(grouped.items()):
        _validate_comparison(key, algorithms, study["baseline"])
        points = [
            _point(
                name,
                key,
                rows,
                policy=policy,
            )
            for name, rows in sorted(algorithms.items())
        ]
        capacity.extend(points)
        frontiers.append(_frontier(key, points, objectives))
        paired_comparisons.extend(
            _paired_per_cohort(
                key,
                algorithms,
                study["baseline"],
                policy=policy,
            )
        )
    report = {
        "schema_version": _SOURCE_SCHEMA_VERSION,
        "study_id": study["id"],
        "stage": study["stage"],
        "objectives": objectives,
        "capacity_curve": capacity,
        "highest_observed_verified_difficulty": _capacities(capacity),
        "pareto_frontiers": frontiers,
        "paired_baseline_comparisons": paired_comparisons,
        "verification_note": (
            "Outcomes are reported, not independently certified by this "
            "analyzer. Pareto costs are exact rational medians conditional "
            "on verified success. Descriptive dispersion is not a "
            "confidence interval."
        ),
    }
    _statistical_report_policy(
        report,
        policy,
        adjust_paired_tests=adjust_paired_tests,
    )
    return report


def _exact_grid_binomial_tail(
    attempts: int,
    successes: int,
    grid_index: int,
    *,
    at_least: bool,
) -> int:
    """Evaluate a bounded exact binomial tail directly at one grid point.

    Returns:
        Exact numerator on the registered grid denominator.

    """
    grid = _SOURCE_SUCCESS_GRID_DENOMINATOR
    failures = grid - grid_index
    first = successes if at_least else 0
    after_last = attempts + 1 if at_least else successes + 1
    return sum(
        comb(attempts, count)
        * grid_index**count
        * failures ** (attempts - count)
        for count in range(first, after_last)
    )


def _require_exact_success_grid(
    verified: int,
    attempts: int,
    lower: Fraction,
    *,
    upper: Fraction,
) -> None:
    """Check exact outward-grid roots independently of the interval helper."""
    grid = _SOURCE_SUCCESS_GRID_DENOMINATOR
    threshold = grid**attempts
    lower_index = int(lower * grid)
    upper_index = int(upper * grid)
    _require_lower_success_grid(
        verified, attempts, lower_index, threshold=threshold
    )
    _require_upper_success_grid(
        verified, attempts, upper_index, threshold=threshold
    )


def _require_lower_success_grid(
    verified: int, attempts: int, lower_index: int, *, threshold: int
) -> None:
    grid = _SOURCE_SUCCESS_GRID_DENOMINATOR
    tail_factor = _SOURCE_SUCCESS_TAIL_DENOMINATOR
    if verified == 0:
        if lower_index != 0:
            _fail("success interval receipt has wrong zero-success lower bound")
    elif (
        lower_index >= grid
        or tail_factor
        * _exact_grid_binomial_tail(
            attempts, verified, lower_index, at_least=True
        )
        > threshold
        or tail_factor
        * _exact_grid_binomial_tail(
            attempts, verified, lower_index + 1, at_least=True
        )
        <= threshold
    ):
        _fail("success interval receipt has wrong exact lower grid bound")


def _require_upper_success_grid(
    verified: int, attempts: int, upper_index: int, *, threshold: int
) -> None:
    grid = _SOURCE_SUCCESS_GRID_DENOMINATOR
    tail_factor = _SOURCE_SUCCESS_TAIL_DENOMINATOR
    if verified == attempts:
        if upper_index != grid:
            _fail("success interval receipt has wrong all-success upper bound")
    elif (
        upper_index <= 0
        or tail_factor
        * _exact_grid_binomial_tail(
            attempts, verified, upper_index, at_least=False
        )
        > threshold
        or tail_factor
        * _exact_grid_binomial_tail(
            attempts, verified, upper_index - 1, at_least=False
        )
        <= threshold
    ):
        _fail("success interval receipt has wrong exact upper grid bound")


def _admit_success_interval_receipt(
    receipt: object, verified: int, attempts: int
) -> dict[str, Any] | None:
    """Validate bounded, canonical inferential metadata before publication.

    Returns:
        An owned canonical interval record, or unavailable beyond the cap.

    """
    if attempts > _SOURCE_SUCCESS_MAX_ATTEMPTS:
        if receipt is not None:
            _fail("success interval receipt exceeds supported attempts")
        return None
    admitted = _admit_success_shape(receipt, verified, attempts)
    endpoints = [
        _success_endpoint(admitted[name]) for name in ("lower", "upper")
    ]
    if not endpoints[0] <= Fraction(verified, attempts) <= endpoints[1]:
        _fail("success interval receipt excludes observed success fraction")
    _require_exact_success_grid(
        verified, attempts, endpoints[0], upper=endpoints[1]
    )
    # Do not retain borrowed mutable dictionaries or endpoint lists. The
    # supplier may still hold references after annotation has succeeded.
    return {
        "lower": [endpoints[0].numerator, endpoints[0].denominator],
        "upper": [endpoints[1].numerator, endpoints[1].denominator],
        "sample_count": attempts,
        "verified": verified,
    }


def _admit_success_shape(
    receipt: object, verified: int, attempts: int
) -> dict[str, Any]:
    fields = {"lower", "upper", "sample_count", "verified"}
    message = "success interval receipt has invalid native count identity"
    if (
        type(receipt) is not dict
        or any(type(name) is not str for name in receipt)
        or set(receipt) != fields
    ):
        _fail(message)
    if (
        type(receipt["sample_count"]) is not int
        or receipt["sample_count"] != attempts
        or type(receipt["verified"]) is not int
    ):
        _fail(message)
    if receipt["verified"] != verified:
        _fail(message)
    return receipt


def _success_endpoint(pair: object) -> Fraction:
    if (
        type(pair) is not list
        or len(pair) != _RATIONAL_COMPONENTS
        or any(type(number) is not int for number in pair)
    ):
        _fail("success interval receipt requires native rational endpoints")
    numerator, denominator = pair
    if (
        not 0 <= numerator <= denominator <= _SOURCE_SUCCESS_GRID_DENOMINATOR
        or denominator == 0
        or _SOURCE_SUCCESS_GRID_DENOMINATOR % denominator != 0
    ):
        _fail("success interval receipt has invalid rational endpoint")
    normalized = Fraction(numerator, denominator)
    if [normalized.numerator, normalized.denominator] != pair:
        _fail("success interval receipt has noncanonical rational endpoint")
    return normalized


def annotate_success_intervals(report: dict[str, Any]) -> None:
    """Add optional confidence bounds only after all points pass admission.

    Direct callers must provide native report containers and consistent count
    pairs. Invalid late points cannot leave an earlier point annotated, and
    caller-defined container methods must never execute during annotation.

    Invalid shapes or verification counts raise ArenaError.

    """
    if type(report) is not dict or any(type(key) is not str for key in report):
        _fail("success interval annotation requires a native report mapping")
    points = report.get("capacity_curve")
    if type(points) is not list or not points:
        _fail(
            "success interval annotation requires a nonempty "
            "native capacity list"
        )
    counts = [_capacity_point_counts(point) for point in points]
    intervals = _compute_success_intervals(counts)
    for point, interval in zip(points, intervals, strict=True):
        point["verification_success_probability_interval_95"] = interval
    report["verification_success_interval_policy"] = {
        "method": "conservative-grid-Clopper-Pearson-exact-binomial",
        "requested_confidence": [19, 20],
        "grid_denominator": _SOURCE_SUCCESS_GRID_DENOMINATOR,
        "maximum_attempts": _SOURCE_SUCCESS_MAX_ATTEMPTS,
        "assumptions": (
            "Independent identically distributed Bernoulli attempts. "
            "Exact binomial tails are inverted and endpoints rounded "
            "outward to a rational grid, guaranteeing at least nominal "
            "Clopper-Pearson coverage when the assumptions hold. "
            "Reported verification outcomes, randomization and physical "
            "execution are not independently authenticated."
        ),
        "pareto_uses_intervals": False,
    }


def _compute_success_intervals(
    counts: list[tuple[int, int]],
) -> list[dict[str, Any] | None]:
    intervals: list[dict[str, Any] | None] = []
    for verified, attempts in counts:
        try:
            raw_interval = success_intervals.success_interval_95(
                verified, attempts
            )
        except Exception as error:
            # Dependency failures cannot escape into operator output or use
            # an untrusted exception's diagnostic formatting hooks.
            message = "success interval computation failed"
            raise _SOURCE_ARENA_ERROR(message) from error
        intervals.append(
            _admit_success_interval_receipt(raw_interval, verified, attempts)
        )
    return intervals


def _capacity_point_counts(point: object) -> tuple[int, int]:
    if type(point) is not dict or any(type(key) is not str for key in point):
        _fail("success interval annotation requires native capacity points")
    verified = point.get("verified")
    attempts = point.get("attempts")
    message = "success interval annotation requires consistent integer counts"
    if type(verified) is not int or type(attempts) is not int:
        _fail(message)
    if attempts < 1 or not 0 <= verified <= attempts:
        _fail(message)
    _require_outcome_totals(point, verified, attempts)
    return verified, attempts


def _require_outcome_totals(
    point: dict[str, Any], verified: int, attempts: int
) -> None:
    fraction = point.get("success_fraction")
    outcomes = point.get("outcomes")
    message = "success interval annotation requires consistent outcome totals"
    if (
        type(fraction) is not list
        or len(fraction) != _RATIONAL_COMPONENTS
        or any(type(value) is not int for value in fraction)
    ):
        _fail(message)
    if (
        fraction != [verified, attempts]
        or type(outcomes) is not dict
        or any(type(name) is not str for name in outcomes)
    ):
        _fail(message)
    if (
        set(outcomes) != _SOURCE_OUTCOMES
        or any(
            type(value) is not int or value < 0 for value in outcomes.values()
        )
        or outcomes[_SOURCE_VERIFIED] != verified
    ):
        _fail(message)
    if sum(outcomes.values()) != attempts:
        _fail(message)


def read_input(path: Path) -> str:
    """Read only a bounded ordinary source file under strict UTF-8.

    Returns:
        A UTF-8 study document bounded to the declared input limit.

    Replacement or input-limit failures raise ArenaError.

    """
    try:
        data = study_file.read_study_bytes(path, limit=_SOURCE_MAX_INPUT_BYTES)
    except Exception as error:
        # A foreign dependency fault or subclass may execute code in its
        # formatter.
        detail = (
            _native_error_detail(error, study_file.StudyFileError)
            or "arena study input rejected"
        )
        raise _SOURCE_ARENA_ERROR(detail) from error
    # The lower-level reader guarantees exact bytes and a bounded length,
    # but its public receipt must be checked before calling .decode(): a
    # substituted dependency can otherwise forge text or run foreign hooks.
    if type(data) is not bytes:
        _fail("arena study reader returned nonnative bytes")
    if len(data) > _SOURCE_MAX_INPUT_BYTES:
        _fail("arena study input exceeds 16 MiB limit")
    try:
        return data.decode("utf-8")
    except UnicodeError as error:
        message = "arena study input is not valid UTF-8"
        raise _SOURCE_ARENA_ERROR(message) from error


def require_unchanged_study_input(path: Path, original: str) -> None:
    """Reject an input rewritten since the first bounded admission.

    A changed retained path raises ArenaError.

    """
    if type(original) is not str:
        _fail("arena late recheck requires exact native source text")
    if read_input(path) != original:
        _fail("arena study input changed after initial admission")


def _analyze_cli_input(args: argparse.Namespace) -> dict[str, Any]:
    source = read_input(args.input)
    document = parse_document(source)
    report = analyze(
        document,
        median_intervals_95=args.median_intervals_95,
        paired_exact_tests_enabled=args.paired_exact_tests,
        adjust_paired_tests=args.adjust_paired_tests,
    )
    if args.success_intervals_95:
        annotate_success_intervals(report)
    require_unchanged_study_input(args.input, source)
    return report


def main() -> int:
    """Read one bounded study input and write deterministic JSON to stdout.

    Returns:
        Zero on successful analysis; invalid input exits with status two.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--median-intervals-95", action="store_true")
    parser.add_argument("--paired-exact-tests", action="store_true")
    parser.add_argument("--adjust-paired-tests", action="store_true")
    parser.add_argument("--success-intervals-95", action="store_true")
    args = parser.parse_args()
    try:
        report = _analyze_cli_input(args)
    except Exception as error:
        # Keep useful native diagnostics; never execute a foreign formatter.
        # Unexpected ordinary host faults must not escape operator status two.
        native_errors = (
            _SOURCE_ARENA_ERROR,
            OSError,
            FileNotFoundError,
            PermissionError,
            IsADirectoryError,
            NotADirectoryError,
            UnicodeError,
            UnicodeDecodeError,
            UnicodeEncodeError,
        )
        detail = _native_error_detail(error, *native_errors) or (
            "arena input processing failed"
        )
        parser.exit(2, f"arena: {detail}\n")
    try:
        report_output.publish(report, sys.stdout)
    except Exception as error:
        # A publisher dependency can fail outside its declared error class.
        detail = (
            _native_error_detail(error, report_output.ReportOutputError)
            or "arena report output failed"
        )
        parser.exit(2, f"arena: {detail}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
