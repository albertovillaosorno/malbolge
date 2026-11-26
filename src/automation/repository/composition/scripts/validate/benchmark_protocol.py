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
#   - Validate benchmark and statistical evidence protocol records.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Validate benchmark and statistical evidence protocol records."""

from __future__ import annotations

from contextlib import suppress
from dataclasses import dataclass
from datetime import date
from datetime import datetime
from datetime import time
import io
from math import isnan
import ntpath
import os
from pathlib import Path
from pathlib import PureWindowsPath
from stat import S_ISDIR
from stat import S_ISLNK
from stat import S_ISREG
import sys
import tomllib
from typing import Never
from typing import TextIO
from typing import cast

from scripts.repository_root import repository_root
from scripts.validate import experiment_manifest

# The standard-library decoder selected at import is part of source admission.
_NATIVE_TOML_LOADS = tomllib.loads
ROOT = repository_root(Path(__file__))
EXAMPLES_ROOT = ROOT / "benchmarks" / "research" / "protocol" / "examples"
SCHEMA_VERSION = 1
PARENT_SEGMENT = ".."
NUL = "\x00"
BACKSLASH = "\\"
NATIVE_TOML_SCALARS = (bool, int, float, str, date, time, datetime)
MIN_REPETITIONS = 3
MAX_PROTOCOL_BYTES = 1_048_576
FILE_READ_CHUNK_BYTES = 65_536
MAX_NATIVE_DESCRIPTOR = (1 << 31) - 1
DETERMINISTIC_KIND = "deterministic"
STOCHASTIC_KIND = "stochastic"
STUDY_KINDS = frozenset({DETERMINISTIC_KIND, STOCHASTIC_KIND})
RETAIN_ALL = "retain-all"
PREREGISTERED_FILTER = "preregistered-filter"
NO_OUTLIER_RULE = "none"
OUTLIER_POLICIES = frozenset({PREREGISTERED_FILTER, RETAIN_ALL})
ORDERING_POLICIES = frozenset({"fixed", "seeded-random"})
CENTER_METHODS = frozenset({"mean", "median"})
DISPERSION_METHODS = frozenset({
    "bootstrap-ci",
    "iqr",
    "min-max",
    "standard-deviation",
    "trial-distribution",
})
UNCERTAINTY_METHODS = frozenset({
    "bootstrap-ci",
    "observed-range",
    "standard-error",
    "trial-distribution",
})
REQUIRED_TABLES = (
    "measurement",
    "objectives",
    "raw",
    "resources",
    "statistics",
    "stochastic",
    "study",
    "workload",
)


class BenchmarkProtocolError(ValueError):
    """Benchmark evidence record violates the statistical protocol."""


@dataclass(frozen=True, slots=True)
class BenchmarkProtocolRecord:
    """Validated benchmark protocol identity and statistical obligations."""

    accelerator: str
    experiment_manifest: str
    failed_trials: int
    host: str
    identifier: str
    kind: str
    metrics: tuple[str, ...]
    outlier_policy: str
    raw_path: str
    repetitions: int
    seeds: tuple[int, ...]
    trial_count: int
    workload_identity: str


@dataclass(frozen=True, slots=True)
class _Study:
    experiment_manifest: str
    identifier: str
    kind: str


@dataclass(frozen=True, slots=True)
class _Measurement:
    outlier_policy: str
    repetitions: int


@dataclass(frozen=True, slots=True)
class _Resources:
    accelerator: str
    host: str


@dataclass(frozen=True, slots=True)
class _Stochastic:
    failed_trials: int
    seeds: tuple[int, ...]
    trial_count: int


def _fail(message: str) -> Never:
    raise BenchmarkProtocolError(message)


NATIVE_HOST_ERRORS = (
    BenchmarkProtocolError,
    OSError,
    ValueError,
    TypeError,
    RuntimeError,
)


def _host_error_detail(error: Exception) -> str:
    """Describe native host errors without invoking foreign formatters.

    Returns:
        A trusted built-in diagnostic or the foreign exception type name.

    """
    if type(error) in NATIVE_HOST_ERRORS:
        return str(error)
    return type(error).__name__


def _mapping(value: object, context: str) -> dict[str, object]:
    if type(value) is not dict:
        _fail(f"{context} must be an exact native table")
    raw = cast("dict[object, object]", value)
    result: dict[str, object] = {}
    for key, item in raw.items():
        if type(key) is not str:
            _fail(f"{context} contains a non-native string key")
        result[key] = item
    return result


def _table(document: dict[str, object], name: str) -> dict[str, object]:
    if name not in document:
        _fail(f"benchmark.{name} table is required")
    return _mapping(document[name], f"benchmark.{name}")


def _string(table: dict[str, object], name: str, context: str) -> str:
    value = table.get(name)
    if type(value) is not str or not value:
        _fail(f"{context}.{name} must be a non-empty string")
    return value


def _integer(table: dict[str, object], name: str, context: str) -> int:
    value = table.get(name)
    if type(value) is not int:
        _fail(f"{context}.{name} must be an integer")
    return value


def _boolean(table: dict[str, object], name: str, context: str) -> bool:
    value = table.get(name)
    if type(value) is not bool:
        _fail(f"{context}.{name} must be a boolean")
    return value


def _array(table: dict[str, object], name: str, context: str) -> list[object]:
    value = table.get(name)
    if type(value) is not list:
        _fail(f"{context}.{name} must be an exact native array")
    return cast("list[object]", value)


def _string_array(
    table: dict[str, object],
    name: str,
    context: str,
) -> tuple[str, ...]:
    values = _array(table, name, context)
    result: list[str] = []
    for index, value in enumerate(values):
        if type(value) is not str or not value:
            _fail(f"{context}.{name}[{index}] must be a non-empty string")
        result.append(value)
    return tuple(result)


def _integer_array(
    table: dict[str, object],
    name: str,
    context: str,
) -> tuple[int, ...]:
    values = _array(table, name, context)
    result: list[int] = []
    for index, value in enumerate(values):
        if type(value) is not int or value < 0:
            _fail(f"{context}.{name}[{index}] must be a non-negative integer")
        result.append(value)
    return tuple(result)


def _enum(value: str, allowed: frozenset[str], context: str) -> str:
    if value not in allowed:
        _fail(f"unsupported {context}: {value}")
    return value


def _relative_path(value: str, context: str) -> str:
    if NUL in value:
        _fail(f"{context} must not contain NUL")
    path = Path(value)
    if not path.parts:
        _fail(f"{context} must name a path below repository root")
    _require_relative_path(path, value, context)
    if BACKSLASH in value:
        _fail(f"{context} must use forward slashes")
    if ntpath.isreserved(value):
        _fail(f"{context} contains a Windows-reserved path component")
    return path.as_posix()


def _require_relative_path(path: Path, value: str, context: str) -> None:
    windows_path = PureWindowsPath(value)
    native_relative = (
        not path.is_absolute() and PARENT_SEGMENT not in path.parts
    )
    windows_relative = (
        not windows_path.drive
        and not windows_path.root
        and PARENT_SEGMENT not in windows_path.parts
    )
    if not native_relative or not windows_relative:
        _fail(f"{context} must be repository-relative: {value}")


def _admit_source_text(text: str, *, byte_limit: int) -> None:
    """Require bounded exact UTF-8 text before the host TOML parser.

    Raises:
        BenchmarkProtocolError: Source admission failed.

    """
    if type(text) is not str:
        _fail("TOML source requires exact str text")
    if len(text) > byte_limit:
        _fail("TOML source exceeds byte limit")
    try:
        encoded_size = len(text.encode("utf-8"))
    except UnicodeEncodeError as error:
        message = "TOML source requires strict UTF-8 text"
        raise BenchmarkProtocolError(message) from error
    if encoded_size > byte_limit:
        _fail("TOML source exceeds byte limit")


def _same_native_mapping(
    actual: dict[object, object], expected: dict[object, object]
) -> bool:
    if len(actual) != len(expected):
        return False
    # Verify all keys before lookup to avoid foreign equality hooks.
    if any(type(key) is not str for key in actual):
        return False
    return all(
        type(key) is str
        and key in actual
        and _same_native_toml(actual[key], item)
        for key, item in expected.items()
    )


def _same_native_list(actual: list[object], expected: list[object]) -> bool:
    return len(actual) == len(expected) and all(
        map(_same_native_toml, actual, expected, strict=True)
    )


def _same_native_scalar(actual: object, expected: object) -> bool:
    kind = type(expected)
    if kind is float and isnan(cast("float", expected)):
        return isnan(cast("float", actual))
    return kind in NATIVE_TOML_SCALARS and actual == expected


def _same_native_toml(actual: object, expected: object) -> bool:
    """Compare complete TOML records without foreign equality hooks.

    Returns:
        Whether the native values have identical admitted content.

    """
    kind = type(expected)
    if type(actual) is not kind:
        return False
    if kind is dict:
        return _same_native_mapping(
            cast("dict[object, object]", actual),
            cast("dict[object, object]", expected),
        )
    return _same_native_nonmapping(actual, expected)


def _same_native_nonmapping(actual: object, expected: object) -> bool:
    if type(expected) is list:
        return _same_native_list(
            cast("list[object]", actual), cast("list[object]", expected)
        )
    return _same_native_scalar(actual, expected)


def _parse_document(text: str) -> dict[str, object]:
    _admit_source_text(text, byte_limit=MAX_PROTOCOL_BYTES)
    decoder = tomllib.loads
    try:
        parsed = cast("object", decoder(text))
    except tomllib.TOMLDecodeError as error:
        detail = (
            str(error)
            if type(error) is tomllib.TOMLDecodeError
            else type(error).__name__
        )
        raise BenchmarkProtocolError(f"invalid TOML: {detail}") from error
    except (ValueError, RecursionError) as error:
        message = "invalid TOML exceeds host parser capacity"
        raise BenchmarkProtocolError(message) from error
    except (TypeError, RuntimeError) as error:
        message = "invalid TOML host parser failure"
        raise BenchmarkProtocolError(message) from error
    document = _admit_protocol_document(parsed)
    if decoder is not _NATIVE_TOML_LOADS:
        return _verify_decoder_document(document, text)
    return document


def _admit_protocol_document(parsed: object) -> dict[str, object]:
    document = _mapping(parsed, "benchmark")
    version = document.get("schema_version")
    if type(version) is not int or version != SCHEMA_VERSION:
        _fail(f"unsupported benchmark protocol schema: {version}")
    for table_name in REQUIRED_TABLES:
        _ = _table(document, table_name)
    return document


def _verify_decoder_document(
    document: dict[str, object], text: str
) -> dict[str, object]:
    # Reparse independently and retain only the source-owned mapping.
    try:
        source = cast("object", _NATIVE_TOML_LOADS(text))
        equivalent = _same_native_toml(document, source)
    except (ValueError, TypeError, RecursionError) as error:
        message = "benchmark protocol TOML decoder provider differs from source"
        raise BenchmarkProtocolError(message) from error
    if not equivalent:
        _fail("benchmark protocol TOML decoder provider differs from source")
    return _mapping(source, "benchmark")


def _study(document: dict[str, object]) -> _Study:
    table = _table(document, "study")
    for field in (
        "baseline",
        "hypothesis",
        "question",
        "rejection_observation",
    ):
        _ = _string(table, field, "benchmark.study")
    kind = _enum(
        _string(table, "kind", "benchmark.study"),
        STUDY_KINDS,
        "study kind",
    )
    experiment_path = _relative_path(
        _string(table, "experiment_manifest", "benchmark.study"),
        "benchmark.study.experiment_manifest",
    )
    return _Study(
        experiment_manifest=experiment_path,
        identifier=_string(table, "id", "benchmark.study"),
        kind=kind,
    )


def _workload(document: dict[str, object]) -> str:
    table = _table(document, "workload")
    if not _boolean(table, "equivalent", "benchmark.workload"):
        _fail("benchmark comparisons require equivalent_workload = true")
    return _string(table, "identity", "benchmark.workload")


def _measurement(document: dict[str, object]) -> _Measurement:
    table = _table(document, "measurement")
    warmups = _integer(table, "warmup_iterations", "benchmark.measurement")
    repetitions = _integer(table, "repetitions", "benchmark.measurement")
    if warmups < 0:
        _fail("benchmark.measurement.warmup_iterations must be non-negative")
    if repetitions < MIN_REPETITIONS:
        _fail(f"benchmark.measurement.repetitions must be >= {MIN_REPETITIONS}")
    _ = _string(table, "warmup_policy", "benchmark.measurement")
    _ = _string(table, "stopping_rule", "benchmark.measurement")
    _ = _enum(
        _string(table, "ordering", "benchmark.measurement"),
        ORDERING_POLICIES,
        "measurement ordering",
    )
    policy = _enum(
        _string(table, "outlier_policy", "benchmark.measurement"),
        OUTLIER_POLICIES,
        "outlier policy",
    )
    _validate_outlier_rule(table, policy)
    return _Measurement(outlier_policy=policy, repetitions=repetitions)


def _validate_outlier_rule(table: dict[str, object], policy: str) -> None:
    rule = _string(table, "outlier_rule", "benchmark.measurement")
    if policy == RETAIN_ALL and rule != NO_OUTLIER_RULE:
        _fail("retain-all outlier policy requires outlier_rule = none")
    if policy == PREREGISTERED_FILTER and rule == NO_OUTLIER_RULE:
        _fail("preregistered-filter requires an explicit outlier rule")


def _statistics(document: dict[str, object]) -> None:
    table = _table(document, "statistics")
    _ = _enum(
        _string(table, "center", "benchmark.statistics"),
        CENTER_METHODS,
        "center statistic",
    )
    _ = _enum(
        _string(table, "dispersion", "benchmark.statistics"),
        DISPERSION_METHODS,
        "dispersion statistic",
    )
    _ = _enum(
        _string(table, "uncertainty", "benchmark.statistics"),
        UNCERTAINTY_METHODS,
        "uncertainty statistic",
    )


def _objectives(document: dict[str, object]) -> tuple[str, ...]:
    table = _table(document, "objectives")
    metrics = _string_array(table, "metrics", "benchmark.objectives")
    if not metrics:
        _fail("benchmark.objectives.metrics must not be empty")
    if len(metrics) != len(set(metrics)):
        _fail("benchmark.objectives.metrics must be unique")
    _ = _string(table, "tradeoff_policy", "benchmark.objectives")
    return metrics


def _resources(document: dict[str, object]) -> _Resources:
    table = _table(document, "resources")
    host = _string(table, "host", "benchmark.resources")
    accelerator = _string(table, "accelerator", "benchmark.resources")
    memory_mib = _integer(table, "memory_mib", "benchmark.resources")
    if memory_mib <= 0:
        _fail("benchmark.resources.memory_mib must be positive")
    return _Resources(accelerator=accelerator, host=host)


def _raw_path(document: dict[str, object]) -> str:
    table = _table(document, "raw")
    if not _boolean(table, "retained", "benchmark.raw"):
        _fail("benchmark.raw.retained must be true")
    return _relative_path(
        _string(table, "path", "benchmark.raw"),
        "benchmark.raw.path",
    )


def _stochastic(document: dict[str, object], kind: str) -> _Stochastic:
    table = _table(document, "stochastic")
    trial_count = _integer(table, "trial_count", "benchmark.stochastic")
    failed_trials = _integer(table, "failed_trials", "benchmark.stochastic")
    seeds = _integer_array(table, "seeds", "benchmark.stochastic")
    if kind == STOCHASTIC_KIND:
        _validate_stochastic_trials(trial_count, failed_trials, seeds)
    else:
        _validate_deterministic_trials(trial_count, failed_trials, seeds)
    return _Stochastic(
        failed_trials=failed_trials,
        seeds=seeds,
        trial_count=trial_count,
    )


def _validate_stochastic_trials(
    trial_count: int,
    failed_trials: int,
    seeds: tuple[int, ...],
) -> None:
    if trial_count <= 0:
        _fail("stochastic benchmark requires a positive trial_count")
    if failed_trials < 0 or failed_trials > trial_count:
        _fail("stochastic failed_trials must be within trial_count")
    if len(seeds) != trial_count or len(set(seeds)) != trial_count:
        _fail("stochastic benchmark requires one unique seed per trial")


def _validate_deterministic_trials(
    trial_count: int,
    failed_trials: int,
    seeds: tuple[int, ...],
) -> None:
    if trial_count != 0 or failed_trials != 0 or seeds:
        _fail("deterministic benchmark stochastic fields must be zero/empty")


def parse_protocol(text: str) -> BenchmarkProtocolRecord:
    """Parse and validate one benchmark statistical-protocol record.

    Returns:
        Immutable core obligations for one valid comparison record.

    """
    document = _parse_document(text)
    study = _study(document)
    workload_identity = _workload(document)
    measurement = _measurement(document)
    _statistics(document)
    metrics = _objectives(document)
    resources = _resources(document)
    raw_path = _raw_path(document)
    stochastic = _stochastic(document, study.kind)
    return BenchmarkProtocolRecord(
        accelerator=resources.accelerator,
        experiment_manifest=study.experiment_manifest,
        failed_trials=stochastic.failed_trials,
        host=resources.host,
        identifier=study.identifier,
        kind=study.kind,
        metrics=metrics,
        outlier_policy=measurement.outlier_policy,
        raw_path=raw_path,
        repetitions=measurement.repetitions,
        seeds=stochastic.seeds,
        trial_count=stochastic.trial_count,
        workload_identity=workload_identity,
    )


def _native_stat(status: object, context: str) -> os.stat_result:
    """Admit only exact OS stat metadata before inspecting any fields.

    Returns:
        Trusted native stat metadata.

    """
    if type(status) is not os.stat_result:
        _fail(f"{context} requires native stat receipt")
    identity_fields = (
        status.st_mode,
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )
    if (
        any(type(field) is not int for field in identity_fields)
        or status.st_size < 0
    ):
        _fail(f"{context} requires native stat fields")
    return status


def _native_junction_status(path: Path, context: str) -> bool:
    """Require an exact boolean before trusting a path's redirect status.

    Returns:
        Whether the named path is an OS junction.

    """
    receipt = path.is_junction()
    if type(receipt) is not bool:
        _fail(f"{context} requires native junction receipt")
    return receipt


def _matching_regular_status(
    expected: os.stat_result, observed: os.stat_result
) -> bool:
    expected = _native_stat(expected, "benchmark file identity")
    observed = _native_stat(observed, "benchmark file identity")
    return S_ISREG(observed.st_mode) and all(
        getattr(expected, field) == getattr(observed, field)
        for field in (
            "st_dev",
            "st_ino",
            "st_mode",
            "st_size",
            "st_mtime_ns",
            "st_ctime_ns",
        )
    )


def _check_physical_parents(path: Path, context: str) -> None:
    """Reject redirected or non-directory source ancestors.

    Raises:
        BenchmarkProtocolError: An ancestor status could not be admitted.

    """
    for parent in path.parents:
        try:
            status = _native_stat(parent.lstat(), f"{context} parent status")
            redirected = S_ISLNK(status.st_mode) or _native_junction_status(
                parent, f"{context} parent"
            )
        except (OSError, ValueError, TypeError, RuntimeError) as error:
            detail = _host_error_detail(error)
            raise BenchmarkProtocolError(
                f"{context} parent status failed: {detail}"
            ) from error
        if redirected:
            _fail(f"{context} parent must not redirect: {parent}")
        if not S_ISDIR(status.st_mode):
            _fail(f"{context} parent is not a directory: {parent}")


def _read_verified_bytes(
    descriptor: int,
    path: Path,
    context: str,
    *,
    admitted: os.stat_result,
) -> bytes:
    """Consume and recheck the complete admitted regular-file snapshot.

    Returns:
        The exact physical source bytes after post-read checks.

    """
    if not _matching_regular_status(admitted, os.fstat(descriptor)):
        _fail(f"{context} changed after file admission")
    parts = _read_complete_chunks(descriptor, admitted.st_size, context)
    if (
        not _matching_regular_status(admitted, os.fstat(descriptor))
        or not _matching_regular_status(admitted, path.lstat())
        or _native_junction_status(path, context)
    ):
        _fail(f"{context} changed during file read")
    _check_physical_parents(path, context)
    return b"".join(parts)


def _read_complete_chunks(
    descriptor: int, size: int, context: str
) -> list[bytes]:
    remaining = size
    parts: list[bytes] = []
    while remaining:
        chunk = os.read(descriptor, min(FILE_READ_CHUNK_BYTES, remaining))
        if type(chunk) is not bytes:
            _fail(f"{context} requires native read bytes")
        if not chunk or len(chunk) > remaining:
            _fail(f"{context} changed during file read")
        parts.append(chunk)
        remaining -= len(chunk)
    return parts


def _read_utf8(path: Path, context: str, admitted: os.stat_result) -> str:
    """Read one bounded regular input without redirected path components.

    Returns:
        Exact unchanged UTF-8 source text.

    Raises:
        BenchmarkProtocolError: The admitted source cannot be read.

    """
    _check_physical_parents(path, context)
    if admitted.st_size > MAX_PROTOCOL_BYTES:
        limit = MAX_PROTOCOL_BYTES
        _fail(f"{context} exceeds the {limit}-byte admission limit")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_CLOEXEC", 0)
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    try:
        raw = _read_opened_protocol(
            path, context, admitted=admitted, flags=flags
        )
    except BenchmarkProtocolError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise BenchmarkProtocolError(
            f"{context} read failed: {detail}"
        ) from error
    return _decode_protocol_utf8(raw, context)


def _decode_protocol_utf8(raw: bytes, context: str) -> str:
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError as error:
        detail = (
            str(error)
            if type(error) is UnicodeDecodeError
            else type(error).__name__
        )
        raise BenchmarkProtocolError(
            f"invalid {context} UTF-8: {detail}"
        ) from error


def _open_protocol_stream(descriptor: int, context: str) -> io.BufferedReader:
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException:
        # The descriptor remains ours if stream construction fails.
        with suppress(OSError):
            os.close(descriptor)
        raise
    if type(stream) is not io.BufferedReader:
        _reject_protocol_stream(descriptor, context)
    if not _protocol_stream_owns_descriptor(stream, descriptor):
        _reject_protocol_stream(descriptor, context)
    return stream


def _reject_protocol_stream(descriptor: int, context: str) -> Never:
    with suppress(OSError):
        os.close(descriptor)
    _fail(f"{context} requires native stream receipt")


def _protocol_stream_owns_descriptor(
    stream: io.BufferedReader, descriptor: int
) -> bool:
    raw = stream.raw
    if type(raw) is not io.FileIO:
        return False
    if type(raw.name) is not int or raw.name != descriptor:
        return False
    return raw.fileno() == descriptor and stream.fileno() == descriptor


def _read_opened_protocol(
    path: Path, context: str, *, admitted: os.stat_result, flags: int
) -> bytes:
    descriptor = os.open(path, flags)
    if (
        type(descriptor) is not int
        or not 0 <= descriptor <= MAX_NATIVE_DESCRIPTOR
    ):
        _fail(f"{context} open requires native descriptor")
    stream = _open_protocol_stream(descriptor, context)
    with stream:
        opened = stream.fileno()
        if type(opened) is not int or opened != descriptor:
            _fail(f"{context} stream descriptor does not match opened file")
        raw = _read_verified_bytes(opened, path, context, admitted=admitted)
        after = stream.fileno()
        if type(after) is not int or after != descriptor:
            _fail(f"{context} stream descriptor changed after read")
    return raw


def _regular_file_status(path: Path, context: str) -> os.stat_result | None:
    _check_physical_parents(path, context)
    try:
        status = path.lstat()
    except FileNotFoundError:
        return None
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise BenchmarkProtocolError(
            f"{context} status failed: {detail}"
        ) from error
    status = _require_unredirected_status(path, status, context)
    if not S_ISREG(status.st_mode):
        return None
    return status


def _require_unredirected_status(
    path: Path, status: os.stat_result, context: str
) -> os.stat_result:
    status = _native_stat(status, f"{context} status")
    try:
        redirected = S_ISLNK(status.st_mode) or _native_junction_status(
            path, context
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise BenchmarkProtocolError(
            f"{context} status failed: {detail}"
        ) from error
    if redirected:
        _fail(f"{context} must not redirect")
    return status


def validate_example(path: Path) -> BenchmarkProtocolRecord:
    """Validate one protocol example and its linked run/raw evidence.

    Returns:
        Parsed protocol after run-identity and raw-output checks.

    """
    admitted = _regular_file_status(path, "benchmark protocol example")
    if admitted is None:
        _fail(f"benchmark protocol example not found: {path}")
    record = parse_protocol(_read_utf8(path, "benchmark protocol", admitted))
    run = _linked_run(record)
    _validate_linked_identity(record, run)
    raw_path = ROOT / record.raw_path
    raw_status = _regular_file_status(raw_path, "benchmark raw samples")
    if raw_status is None or raw_status.st_size == 0:
        _fail(f"benchmark raw samples not retained: {record.raw_path}")
    return record


def _linked_run(
    record: BenchmarkProtocolRecord,
) -> experiment_manifest.RunIdentity:
    path = ROOT / record.experiment_manifest
    admitted = _regular_file_status(path, "benchmark experiment run")
    if admitted is None:
        _fail(
            f"benchmark experiment run not found: {record.experiment_manifest}"
        )
    manifest = experiment_manifest.parse_manifest(
        _read_utf8(path, "benchmark experiment manifest", admitted)
    )
    if manifest.record_kind != experiment_manifest.RUN_RECORD_KIND:
        _fail("benchmark protocol must reference record_kind = run")
    if manifest.run is None:
        _fail("benchmark protocol linked run identity is missing")
    return manifest.run


def _validate_linked_identity(
    record: BenchmarkProtocolRecord,
    run: experiment_manifest.RunIdentity,
) -> None:
    if run.host != record.host or run.accelerator != record.accelerator:
        _fail("benchmark resources do not match linked experiment run")
    if run.raw_output != record.raw_path:
        _fail("benchmark raw path does not match linked experiment run")


def validate_repository_examples() -> tuple[BenchmarkProtocolRecord, ...]:
    """Validate every checked-in deterministic/stochastic protocol fixture.

    Returns:
        Protocol examples in stable path order.

    """
    example_paths = _discover_example_paths()
    examples = tuple(validate_example(path) for path in example_paths)
    if not examples:
        _fail("repository contains no benchmark protocol examples")
    return examples


def _require_example_path(path: Path) -> None:
    if type(path) is not type(Path()):
        _fail("benchmark example discovery requires native paths")
    if path.parent != EXAMPLES_ROOT:
        _fail("benchmark example discovery escaped its root")


def _discover_example_paths() -> tuple[Path, ...]:
    candidate_paths: list[Path] = []
    names: set[str] = set()
    for path in EXAMPLES_ROOT.iterdir():
        _require_example_path(path)
        if not path.name.endswith(".benchmark.toml"):
            continue
        if path.name in names:
            _fail("benchmark example discovery contains duplicate entries")
        names.add(path.name)
        candidate_paths.append(path)
    return tuple(sorted(candidate_paths))


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Accept only a complete native text-write receipt and successful flush.

    Returns:
        Whether the full record was delivered.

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
    """Validate checked-in benchmark protocol fixtures and return status.

    Returns:
        Zero for valid fixtures and one for deterministic policy failure.

    """
    try:
        examples = validate_repository_examples()
        message = f"benchmark protocol examples valid: {len(examples)}\n"
        if not _write_cli_record(sys.stdout, message):
            _fail("benchmark protocol CLI output write or flush failed")
    except (BenchmarkProtocolError, OSError) as error:
        _ = _write_cli_record(
            sys.stderr, f"error: {_host_error_detail(error)}\n"
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
