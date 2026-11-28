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
#   - Read-only producer-specific admission of retained classic target echoes.
# - Must-Not:
#   - Authenticate recorded timings or claim general guest correctness.
# - Allows:
#   - Inputs: canonical ignored echo-study path and optional VM replay.
#   - Outputs: independently decoded source identity and checked arena report.
#   - Side effects: read retained evidence; opt-in bounded VM subprocesses.
# - Split-When:
#   - A general target candidate verifier owns more than this fixed sublanguage.
# - Merge-When:
#   - One separately governed target audit subsumes this fixed classic oracle.
# - Summary:
#   - Checks observed source instructions, not merely reported sizes or hashes.
# - Description:
#   - Reopens the producer's study and exact per-trial artifact/run identities.
# - Usage:
#   - python3.14 -B -m benchmarks.arena.target_echo_audit STUDY.
# - Defaults:
#   - Offline read-only audit; opt-in executable VM replay, never remeasurement.
#

"""Strict post-run audit of the bounded classic Malbolge EOF echo study."""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
import hashlib
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import stat
from statistics import median
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
import tomllib
from typing import Any
from typing import Never

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import raw_samples
from benchmarks.arena import report_output
from benchmarks.arena import target_echo_reference as producer
from benchmarks.arena import target_process
from scripts.validate import experiment_manifest

# Keep source-native admission helpers independent of replaceable public
# built-in names; source evidence may not forge shape, length or full scans.
_NATIVE_TYPE = type
_NATIVE_LEN = len
_NATIVE_ANY = any
_NATIVE_ALL = all
_NATIVE_STR = str
_NATIVE_INT = int
_NATIVE_BOOL = bool
_NATIVE_BYTES = bytes
_NATIVE_LIST = list
_NATIVE_TUPLE = tuple
_NATIVE_DICT = dict
_NATIVE_COMPLETED_PROCESS = sp.CompletedProcess
_NATIVE_STAT_RESULT = os.stat_result
_NATIVE_S_ISREG = stat.S_ISREG

# Keep an original source-digest constructor alongside the public providers.
_NATIVE_SHA256 = sha256

# Keep original source decoders separate from mutable public parser entrypoints.
_SOURCE_PARSE_DOCUMENT = analyze.parse_document
_SOURCE_TOML_LOADS = tomllib.loads
_SOURCE_JSON_DECODER = json.JSONDecoder
_SOURCE_JSON_ENCODER = json.JSONEncoder

_ROOT = Path(__file__).resolve().parents[2]
MAX_STUDY_BYTES = 16 * 1024 * 1024
STUDY_LEAF = "study.json"
PATH_PART_COUNT = 3
UNDERSCORE = "_"
DIGEST_HEX_LENGTH = 64
PHASES = 94
METHOD_CLASS = "benchmarking"
ACCELERATOR = "none"
GIT_COMMIT_TYPE = b"commit"
GIT_TIMEOUT_SECONDS = 5
# os.open returns a signed C int; reject impossible injected descriptors.
MAX_NATIVE_DESCRIPTOR = (1 << 31) - 1
RUN_PREFIX = "arena-target-echo-"
ROOT_PART = ".temp"
DIRECTORY_NAMES = ("runs", "raw", "candidates")
PRODUCER_IMPLEMENTATION = "benchmarks/arena/target_echo_reference.py"
PRODUCER_CONFIGURATION = "benchmarks/arena/README.md"
SOURCE_INSTRUCTIONS = {
    "input": ord("/"),
    "output": ord("<"),
    "nop": ord("o"),
    "halt": ord("v"),
    "jump": ord("i"),
}
# Independently authored frozen classic XLAT1 mapping, not emitter output.
EOF_STUDY = "classic-eof-echo-geometry-v1"
PATTERNED_STUDY = "classic-patterned-byte-echo-geometry-v1"
EOF_STEPS_STUDY = "classic-eof-echo-steps-v2"
PATTERNED_STEPS_STUDY = "classic-patterned-byte-echo-steps-v2"
STEPS_REPORT_PREFIX = b"malbolge-steps-v1:"
RUNTIME_STEPS = "runtime_steps"
FORWARD_STUDY = "classic-patterned-forward-skip-steps-v1"
FORWARD_VERIFIER_COST_STUDY = "classic-patterned-forward-skip-verifier-cost-v2"
FORWARD_REPLAY_COST_STUDY = "classic-patterned-forward-skip-replay-cost-v3"
FORWARD_LIMITED_REPLAY_STUDY = (
    "classic-patterned-forward-skip-limited-replay-v4"
)
FORWARD_RSS_STUDY = "classic-patterned-forward-skip-limited-rss-v5"
FORWARD_RSS_RECEIPTS_STUDY = "classic-patterned-forward-skip-rss-receipts-v6"
FORWARD_RAW_RSS_STUDY = "classic-patterned-forward-skip-raw-rss-v7"
VERIFIER_NS = "verifier_ns"
FORWARD_FAMILY = "bounded-classic-patterned-forward-skip-echo"
FORWARD_VERIFIER = "classic-forward-jump-patterned-byte-and-steps-v1"
FORWARD_REPLAY_VERIFIER = "classic-forward-jump-patterned-second-vm-v1"
FORWARD_LIMITED_REPLAY_VERIFIER = "classic-forward-jump-limited-second-vm-v1"
FORWARD_RSS_VERIFIER = "classic-forward-jump-limited-rss-second-vm-v1"
FORWARD_RSS_RECEIPTS_VERIFIER = "classic-forward-jump-rss-receipts-second-vm-v1"
FORWARD_RAW_RSS_VERIFIER = "classic-forward-jump-raw-rss-second-vm-v1"
RSS_STAGE_NAMES = ("emitter", "primary_vm", "verifier_vm")
RSS_REPORT_LIMIT = 512
MIN_TIME_LINE_BYTES = 2
RSS_HASH_TABLE = "arena_rss"
RSS_RECEIPT_DIR = "rss"
PEAK_RSS = "peak_rss_bytes"
WALK = "walk-padding-echo"
SKIP = "jump-skip-padding-echo"
FORWARD_ALGORITHMS = (WALK, SKIP)
SKIPPED_NOOPS = 98
WALKED_NOOPS = SKIPPED_NOOPS + 1
FORWARD_JUMP_TARGET = SKIPPED_NOOPS + 1
PATTERNED_FAMILY = "bounded-classic-patterned-byte-echo"
PATTERNED_VERIFIER = "classic-malbolge-vm-exact-patterned-byte-v1"
# Independently fixed vector; do not defer to the producing algorithm.
PATTERN_BYTES = bytes((0x00, 0xFF, 0xA8, 0x5A, 0x80, 0x01, 0x7F, 0xFE))

CLASSIC_DECODE = (
    b'+b(29e*j1VMEKLyC})8&m#~W>qxdRp0wkrUo[D7,XTcA"lI'
    b".v%{gJh4G\\-=O@5`_3i<?Z';FNQuY]szf$!BS/|t:Pn6^Ha"
)

# This auditor is tied to the original fixed classic study, not to mutable
# producer exports or public constants that callers may replace after import.
_SOURCE_STUDY_BYTES = MAX_STUDY_BYTES
_SOURCE_STUDY_LEAF = STUDY_LEAF
_SOURCE_PATH_PART_COUNT = PATH_PART_COUNT
_SOURCE_RUN_PREFIX = RUN_PREFIX
_SOURCE_ROOT_PART = ROOT_PART
_SOURCE_UNDERSCORE = UNDERSCORE
_SOURCE_TARGET_BYTES = producer.MAX_TARGET_BYTES
_SOURCE_MAX_PAIRS = producer.MAX_PAIRS
_SOURCE_GRAPHICAL_LOW = producer.GRAPHICAL_LOW
_SOURCE_GRAPHICAL_HIGH = producer.GRAPHICAL_HIGH
_SOURCE_PHASES = PHASES
_SOURCE_CLASSIC_DECODE = CLASSIC_DECODE
_SOURCE_INSTRUCTIONS = SOURCE_INSTRUCTIONS.copy()

_SOURCE_MAX_LEVELS = producer.MAX_LEVELS
_SOURCE_MAX_TRIALS = producer.MAX_TRIALS
_SOURCE_BUDGET_MIB = producer.BUDGET_MIB
_SOURCE_BUDGET_SECONDS = producer.BUDGET_SECONDS
_SOURCE_TOOL_BYTES = producer.MAX_TOOL_BYTES
_SOURCE_TIMEOUT_SECONDS = producer.TIMEOUT_SECONDS
_SOURCE_CLASSIC_EOF_BYTE = producer.CLASSIC_EOF_BYTE
_SOURCE_PATTERN_BYTES = PATTERN_BYTES
_SOURCE_PROFILE = producer.PROFILE
_SOURCE_ALGORITHMS = producer.ALGORITHMS
_SOURCE_BASELINE = producer.BASELINE
_SOURCE_CANDIDATE = producer.CANDIDATE
_SOURCE_EOF_MODE = producer.EOF_MODE
_SOURCE_PATTERNED_MODE = producer.PATTERNED_MODE
_SOURCE_FAMILY = producer.FAMILY
_SOURCE_VERIFIER = producer.VERIFIER

_SOURCE_METHOD_CLASS = METHOD_CLASS
_SOURCE_ACCELERATOR = ACCELERATOR
_SOURCE_PRODUCER_IMPLEMENTATION = PRODUCER_IMPLEMENTATION
_SOURCE_PRODUCER_CONFIGURATION = PRODUCER_CONFIGURATION
_SOURCE_RUN_RECORD_KIND = experiment_manifest.RUN_RECORD_KIND
_SOURCE_MANIFEST_BYTES = evidence.MAX_MANIFEST_BYTES
_SOURCE_RAW_BYTES = raw_samples.MAX_RAW_BYTES
_SOURCE_RSS_REPORT_BYTES = RSS_REPORT_LIMIT
_SOURCE_TARGET_RSS_REPORT_BYTES = target_process.RSS_REPORT_LIMIT
_SOURCE_RSS_MEASURED_STAGES = producer.RSS_MEASURED_STAGES


class TargetEchoAuditError(ValueError):
    """Retained target echo evidence is inconsistent or unverifiable."""


class TargetReplayToolError(sp.SubprocessError):
    """The second VM run did not produce a valid tool-level step receipt."""


# Public exception names are an API, not mutable authority for source-native
# rejection classes or the diagnostic strings that an auditor may trust.
_SOURCE_TARGET_ECHO_AUDIT_ERROR = TargetEchoAuditError
_SOURCE_TARGET_REPLAY_TOOL_ERROR = TargetReplayToolError
_SOURCE_DIAGNOSTIC_ERRORS = (
    target_process.TargetProcessError,
    _SOURCE_TARGET_ECHO_AUDIT_ERROR,
    report_output.ReportOutputError,
    analyze.ArenaError,
    evidence.EvidenceError,
    experiment_manifest.ExperimentManifestError,
    producer.TargetEchoStudyError,
    OSError,
    PermissionError,
    FileNotFoundError,
    UnicodeError,
    UnicodeDecodeError,
    sp.SubprocessError,
    sp.TimeoutExpired,
)


@dataclass(frozen=True, slots=True)
class AuditOptions:
    """Explicit optional retained-study replay and provenance gates."""

    replay_candidates: bool = False
    require_source_commit_object: bool = False
    emitter: Path | None = None
    runner: Path | None = None
    stage_rss_breakdown: bool = False


_SOURCE_AUDIT_OPTIONS = AuditOptions
DEFAULT_AUDIT_OPTIONS = AuditOptions()


def _fail(message: str) -> Never:
    raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message)


def _source_sha256(data: bytes) -> str:
    """Bind every reported source fingerprint to exact native source bytes.

    The separately accessed standard SHA-256 entrypoint detects plausible but
    unrelated receipts returned by a substituted imported hash function.

    Returns:
        The corroborated native source digest string.

    """
    if _NATIVE_TYPE(data) is not _NATIVE_BYTES:
        _fail("target audit source hash requires native bytes")
    try:
        digest = sha256(data).hexdigest()
        independent = hashlib.new("sha256", data).hexdigest()
        source_bound = _NATIVE_SHA256(data).hexdigest()
    except Exception as error:
        message = "target audit source hash computation failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if (
        _NATIVE_ANY(
            _NATIVE_TYPE(value) is not _NATIVE_STR
            or _NATIVE_LEN(value) != DIGEST_HEX_LENGTH
            or not set(value) <= analyze.SHA256_ALPHABET
            for value in (digest, independent, source_bound)
        )
        or digest != source_bound
        or independent != source_bound
    ):
        _fail("target audit source returned invalid SHA-256 fingerprint")
    return digest


def _native_regular_bytes(root: Path, relative: str, *, limit: int) -> bytes:
    """Admit exact bounded file bytes before auditing dependent evidence.

    A substituted reader returning a foreign buffer or decoded text must not
    forge source bytes, invoke caller-defined hooks or certify a hash.

    Returns:
        The admitted bounded bytes of the regular file.

    """
    data = evidence.read_bounded_regular(root, relative, limit=limit)
    if _NATIVE_TYPE(data) is not _NATIVE_BYTES or _NATIVE_LEN(data) > limit:
        _fail("target audit evidence reader requires native bounded bytes")
    return data


def _safe_error_detail(error: Exception) -> str:
    """Preserve exact native diagnostics without foreign exception hooks.

    Returns:
        Trusted error text or the name of an untrusted exception type.

    """
    if _NATIVE_TYPE(error) in _SOURCE_DIAGNOSTIC_ERRORS:
        # The exception class is native, but caller-owned arguments are not.
        # Never invoke their __str__ or __repr__ while reporting rejection.
        arguments = error.args
        if (
            _NATIVE_LEN(arguments) == 1
            and _NATIVE_TYPE(arguments[0]) is _NATIVE_STR
        ):
            return arguments[0]
        if (
            _NATIVE_TYPE(error) in (OSError, PermissionError, FileNotFoundError)
            and _NATIVE_LEN(arguments) == 2
            and _NATIVE_TYPE(arguments[0]) is _NATIVE_INT
            and _NATIVE_TYPE(arguments[1]) is _NATIVE_STR
        ):
            return f"[Errno {arguments[0]}] {arguments[1]}"
    return _NATIVE_TYPE(error).__name__


def _admit_options(options: AuditOptions) -> None:
    """Require exact replay/provenance opt-ins before reading retained files."""
    if _NATIVE_TYPE(options) is not _SOURCE_AUDIT_OPTIONS or _NATIVE_ANY(
        _NATIVE_TYPE(value) is not _NATIVE_BOOL
        for value in (
            options.replay_candidates,
            options.require_source_commit_object,
            options.stage_rss_breakdown,
        )
    ):
        _fail("target echo audit options require exact booleans")
    native_path_type = _NATIVE_TYPE(Path())
    if _NATIVE_ANY(
        value is not None and _NATIVE_TYPE(value) is not native_path_type
        for value in (options.emitter, options.runner)
    ):
        _fail("target echo audit tool overrides require exact Paths")


def _prefix(relative: str) -> str:
    if _NATIVE_TYPE(relative) is not _NATIVE_STR:
        _fail("target audit requires a canonical study path")
    parts = relative.split("/")
    if (
        _NATIVE_LEN(parts) != _SOURCE_PATH_PART_COUNT
        or parts[0] != _SOURCE_ROOT_PART
        or parts[2] != _SOURCE_STUDY_LEAF
    ):
        _fail("target audit requires .temp/arena-target-echo-*/study.json")
    label = parts[1]
    suffix = label.removeprefix(_SOURCE_RUN_PREFIX)
    if not label.startswith(_SOURCE_RUN_PREFIX) or not suffix:
        _fail("target audit requires an arena-target-echo study directory")
    if not suffix.isascii() or not _NATIVE_ALL(
        character.isalnum() or character == _SOURCE_UNDERSCORE
        for character in suffix
    ):
        _fail("target audit requires a canonical generated directory")
    return "/".join(parts[:2])


def _document(relative: str) -> tuple[dict[str, Any], str]:
    data = _native_regular_bytes(
        _ROOT,
        relative,
        limit=_SOURCE_STUDY_BYTES,
    )
    return _SOURCE_PARSE_DOCUMENT(data.decode("utf-8")), _source_sha256(data)


def _mode(document: dict[str, Any]) -> str:
    study_id = document["study"]["id"]
    if study_id in {
        PATTERNED_STUDY,
        PATTERNED_STEPS_STUDY,
        FORWARD_STUDY,
        FORWARD_VERIFIER_COST_STUDY,
        FORWARD_REPLAY_COST_STUDY,
        FORWARD_LIMITED_REPLAY_STUDY,
        FORWARD_RSS_STUDY,
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }:
        return _SOURCE_PATTERNED_MODE
    if study_id in {EOF_STUDY, EOF_STEPS_STUDY}:
        return _SOURCE_EOF_MODE
    _fail("target audit has unrecognized classic echo study mode")


def _has_steps(document: dict[str, Any]) -> bool:
    return document["study"]["id"] in {
        EOF_STEPS_STUDY,
        PATTERNED_STEPS_STUDY,
        FORWARD_STUDY,
        FORWARD_VERIFIER_COST_STUDY,
        FORWARD_REPLAY_COST_STUDY,
        FORWARD_LIMITED_REPLAY_STUDY,
        FORWARD_RSS_STUDY,
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }


def _forward(document: dict[str, Any]) -> bool:
    return document["study"]["id"] in {
        FORWARD_STUDY,
        FORWARD_VERIFIER_COST_STUDY,
        FORWARD_REPLAY_COST_STUDY,
        FORWARD_LIMITED_REPLAY_STUDY,
        FORWARD_RSS_STUDY,
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }


def _has_verifier_cost(document: dict[str, Any]) -> bool:
    return document["study"]["id"] in {
        FORWARD_VERIFIER_COST_STUDY,
        FORWARD_REPLAY_COST_STUDY,
        FORWARD_LIMITED_REPLAY_STUDY,
        FORWARD_RSS_STUDY,
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }


def _algorithms(document: dict[str, Any]) -> tuple[str, str]:
    return FORWARD_ALGORITHMS if _forward(document) else _SOURCE_ALGORITHMS


def _pattern_bytes(pairs: int) -> bytes:
    return (
        _SOURCE_PATTERN_BYTES
        * (
            (pairs + _NATIVE_LEN(_SOURCE_PATTERN_BYTES) - 1)
            // _NATIVE_LEN(_SOURCE_PATTERN_BYTES)
        )
    )[:pairs]


def _producer_study(document: dict[str, Any]) -> None:
    study = document["study"]
    patterned = _mode(document) == _SOURCE_PATTERNED_MODE
    steps = _has_steps(document)
    forward = _forward(document)
    study_id = (
        (PATTERNED_STEPS_STUDY if patterned else EOF_STEPS_STUDY)
        if steps
        else (PATTERNED_STUDY if patterned else EOF_STUDY)
    )
    if forward:
        study_id = (
            FORWARD_RAW_RSS_STUDY
            if study["id"] == FORWARD_RAW_RSS_STUDY
            else FORWARD_RSS_RECEIPTS_STUDY
            if study["id"] == FORWARD_RSS_RECEIPTS_STUDY
            else FORWARD_RSS_STUDY
            if study["id"] == FORWARD_RSS_STUDY
            else FORWARD_LIMITED_REPLAY_STUDY
            if study["id"] == FORWARD_LIMITED_REPLAY_STUDY
            else FORWARD_REPLAY_COST_STUDY
            if study["id"] == FORWARD_REPLAY_COST_STUDY
            else FORWARD_VERIFIER_COST_STUDY
            if _has_verifier_cost(document)
            else FORWARD_STUDY
        )
    expected = {
        "id": study_id,
        "question": (
            "Can a forward jump skip otherwise executed graphical padding?"
            if forward
            else "Does padding worsen the classic patterned byte-echo frontier?"
            if patterned
            else "Does redundant no-op padding worsen the classic VM frontier?"
        ),
        "hypothesis": (
            "Equal-sized forward-jump code executes fewer guest steps."
            if forward
            else "Direct code is smaller than no-op padded code."
        ),
        "rejection_observation": (
            "Jump changes source size, fails output, or saves no VM work."
            if forward
            else (
                "Padded code is not larger or direct fails its patterned-byte "
                "oracle."
            )
            if patterned
            else "Padded code is not larger or direct fails its EOF oracle."
        ),
        "baseline": WALK if forward else _SOURCE_BASELINE,
        "stage": "measured-classic-malbolge-code-and-vm",
        "target_profile": _SOURCE_PROFILE,
        "budget": {
            "time_ns": _SOURCE_BUDGET_SECONDS * 1_000_000_000,
            "memory_bytes": _SOURCE_BUDGET_MIB * 1_048_576,
        },
        "objectives": (
            [
                "elapsed_ns",
                "artifact_bytes",
                RUNTIME_STEPS,
                VERIFIER_NS,
                PEAK_RSS,
            ]
            if study["id"]
            in {
                FORWARD_RSS_STUDY,
                FORWARD_RSS_RECEIPTS_STUDY,
                FORWARD_RAW_RSS_STUDY,
            }
            else ["elapsed_ns", "artifact_bytes", RUNTIME_STEPS, VERIFIER_NS]
            if _has_verifier_cost(document)
            else ["elapsed_ns", "artifact_bytes", RUNTIME_STEPS]
            if steps
            else ["elapsed_ns", "artifact_bytes"]
        ),
    }
    if _NATIVE_ANY(study[name] != value for name, value in expected.items()):
        _fail("target study differs from the classic echo producer policy")
    fingerprint = study["toolchain"].removeprefix("local-compiler-vm-sha256:")
    if (
        study["toolchain"] != f"local-compiler-vm-sha256:{fingerprint}"
        or _NATIVE_LEN(fingerprint) != DIGEST_HEX_LENGTH
        or _NATIVE_ANY(
            character not in analyze.SHA256_ALPHABET
            for character in fingerprint
        )
    ):
        _fail("target study has an invalid producer toolchain fingerprint")


def _expected_case(
    pairs: int, mode: str = _SOURCE_EOF_MODE, *, forward: bool = False
) -> dict[str, Any]:
    if forward:
        payload = _pattern_bytes(pairs)
        identity = (
            f"classic-forward-skip-byte-v1:pairs={pairs}:"
            f"input={payload.hex()}:eof-after"
        ).encode("ascii")
    elif mode == _SOURCE_EOF_MODE:
        identity = f"classic-eof-echo-v1:pairs={pairs}:empty-input".encode(
            "ascii"
        )
    else:
        payload = _pattern_bytes(pairs)
        identity = (
            f"classic-patterned-byte-echo-v1:pairs={pairs}:"
            f"input={payload.hex()}:eof-after"
        ).encode("ascii")
    return {
        "family": (
            FORWARD_FAMILY
            if forward
            else _SOURCE_FAMILY
            if mode == _SOURCE_EOF_MODE
            else PATTERNED_FAMILY
        ),
        "version": 1,
        "difficulty": pairs,
        "seed": 0,
        "workload_sha256": _source_sha256(identity),
    }


def _expected_operations(
    pairs: int,
    algorithm: str,
    mode: str = _SOURCE_EOF_MODE,
    *,
    forward: bool = False,
) -> list[str]:
    if forward:
        echo = ["input", "output"] * (pairs + 1) + ["halt"]
        return (
            ["nop"] * WALKED_NOOPS + echo
            if algorithm == WALK
            else ["jump", *["nop"] * SKIPPED_NOOPS, *echo]
        )
    chunk = ["input", "output"]
    if algorithm == _SOURCE_CANDIDATE:
        chunk = ["nop", *chunk]
    count = pairs + int(mode == _SOURCE_PATTERNED_MODE)
    return chunk * count + ["halt"]


def _row_stem(row: dict[str, Any]) -> str:
    case = row["case"]
    return f"{row["algorithm"]}-pairs-{case["difficulty"]}-trial-{row["trial"]}"


def _check_row(
    row: dict[str, Any],
    prefix: str,
    mode: str,
    *,
    protocol: tuple[bool, bool, bool, bool, bool, bool],
) -> str:
    forward, replay_cost, limited, rss, receipt, raw_rss = protocol
    case = row["case"]
    algorithm = row["algorithm"]
    if algorithm not in (FORWARD_ALGORITHMS if forward else _SOURCE_ALGORITHMS):
        _fail("target audit trial has a foreign algorithm")
    if case != _expected_case(case["difficulty"], mode, forward=forward):
        _fail("target audit trial differs from the fixed echo case")
    expected_verifier = (
        FORWARD_RAW_RSS_VERIFIER
        if raw_rss
        else FORWARD_RSS_RECEIPTS_VERIFIER
        if receipt
        else FORWARD_RSS_VERIFIER
        if rss
        else FORWARD_LIMITED_REPLAY_VERIFIER
        if limited
        else FORWARD_REPLAY_VERIFIER
        if replay_cost
        else FORWARD_VERIFIER
        if forward
        else _SOURCE_VERIFIER
        if mode == _SOURCE_EOF_MODE
        else PATTERNED_VERIFIER
    )
    if row["verifier"] != expected_verifier:
        _fail("target audit trial differs from the fixed echo oracle")
    stem = _row_stem(row)
    if (
        row["experiment_manifest"] != f"{prefix}/runs/{stem}.toml"
        or row["raw_sample"] != f"{prefix}/raw/{stem}.csv"
    ):
        _fail("target audit trial path differs from the producer stem")
    return stem


def _check_levels(rows: list[dict[str, Any]]) -> set[int]:
    levels = {row["case"]["difficulty"] for row in rows}
    if not 1 <= _NATIVE_LEN(levels) <= _SOURCE_MAX_LEVELS:
        _fail("target audit requires one to four difficulty levels")
    if _NATIVE_ANY(not 1 <= level <= _SOURCE_MAX_PAIRS for level in levels):
        _fail("target audit difficulty exceeds the producer's 64-pair bound")
    return levels


def _check_plan(
    rows: list[dict[str, Any]], *, algorithm_count: int = 2
) -> tuple[set[int], set[int]]:
    levels = _check_levels(rows)
    trials = {row["trial"] for row in rows}
    if not 1 <= _NATIVE_LEN(trials) <= _SOURCE_MAX_TRIALS:
        _fail("target audit requires one to three trial indices")
    if trials != set(range(_NATIVE_LEN(trials))):
        _fail("target audit requires consecutive repetition indices")
    if (
        _NATIVE_LEN(rows)
        != _NATIVE_LEN(levels) * _NATIVE_LEN(trials) * algorithm_count
    ):
        _fail("target audit requires complete matched echo repetitions")
    return levels, trials


def _check_one_step_claim(
    row: dict[str, Any], *, measured: bool, mode: str, forward: bool = False
) -> None:
    actual = row["metrics"].get(RUNTIME_STEPS)
    if not measured or row["outcome"] != analyze.VERIFIED:
        if actual is not None:
            _fail("unmeasured or failed target trial claims guest steps")
    else:
        expected = _NATIVE_LEN(
            _expected_operations(
                row["case"]["difficulty"],
                row["algorithm"],
                mode,
                forward=forward,
            )
        )
        if forward and row["algorithm"] == SKIP:
            expected -= SKIPPED_NOOPS
        if actual != expected:
            _fail("target runtime step claim differs from decoded source")


def _check_verifier_cost_claims(document: dict[str, Any]) -> None:
    timed = _has_verifier_cost(document)
    for row in document["observations"]:
        actual = row["metrics"].get(VERIFIER_NS)
        if timed and row["outcome"] == analyze.VERIFIED:
            if (
                _NATIVE_TYPE(actual) is not _NATIVE_INT
                or actual <= 0
                or actual > row["metrics"]["elapsed_ns"]
            ):
                _fail("target verifier timing is missing or invalid")
        elif actual is not None:
            _fail("untimed or unverified target trial claims verifier cost")


def _check_peak_rss_claims(document: dict[str, Any]) -> None:
    measured = document["study"]["id"] in {
        FORWARD_RSS_STUDY,
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }
    for row in document["observations"]:
        peak = row["metrics"].get(PEAK_RSS)
        if measured and row["outcome"] == analyze.VERIFIED:
            if (
                _NATIVE_TYPE(peak) is not _NATIVE_INT
                or not 0 < peak <= _SOURCE_BUDGET_MIB * 1024 * 1024
                or peak % target_process.KIB_BYTES != 0
            ):
                _fail("target peak RSS observation is missing or invalid")
        elif peak is not None:
            _fail("unmeasured or unsuccessful target claims peak RSS")


def _check_runtime_step_claims(document: dict[str, Any]) -> None:
    measured = _has_steps(document)
    mode = _mode(document)
    forward = _forward(document)
    for row in document["observations"]:
        _check_one_step_claim(
            row, measured=measured, mode=mode, forward=forward
        )


def _protocol(
    document: dict[str, Any],
) -> tuple[bool, bool, bool, bool, bool, bool]:
    study_id = document["study"]["id"]
    return (
        _forward(document),
        study_id
        in {
            FORWARD_REPLAY_COST_STUDY,
            FORWARD_LIMITED_REPLAY_STUDY,
            FORWARD_RSS_STUDY,
            FORWARD_RSS_RECEIPTS_STUDY,
            FORWARD_RAW_RSS_STUDY,
        },
        study_id
        in {
            FORWARD_LIMITED_REPLAY_STUDY,
            FORWARD_RSS_STUDY,
            FORWARD_RSS_RECEIPTS_STUDY,
            FORWARD_RAW_RSS_STUDY,
        },
        study_id
        in {
            FORWARD_RSS_STUDY,
            FORWARD_RSS_RECEIPTS_STUDY,
            FORWARD_RAW_RSS_STUDY,
        },
        study_id in {FORWARD_RSS_RECEIPTS_STUDY, FORWARD_RAW_RSS_STUDY},
        study_id == FORWARD_RAW_RSS_STUDY,
    )


def _producer_rows(document: dict[str, Any], prefix: str) -> set[str]:
    rows = document["observations"]
    algorithms = _algorithms(document)
    levels, trials = _check_plan(rows, algorithm_count=_NATIVE_LEN(algorithms))
    _check_runtime_step_claims(document)
    _check_verifier_cost_claims(document)
    _check_peak_rss_claims(document)
    mode = _mode(document)
    names = {
        _check_row(row, prefix, mode, protocol=_protocol(document))
        for row in rows
    }
    expected = {
        f"{algorithm}-pairs-{level}-trial-{trial}"
        for level in levels
        for trial in trials
        for algorithm in algorithms
    }
    if names != expected:
        _fail("target audit lacks a required paired trial")
    return names


def _check_directory(prefix: str, folder: str, expected: set[str]) -> None:
    parent = _ROOT / prefix / folder
    if parent.is_symlink() or not parent.is_dir():
        _fail(f"target audit requires ordinary {folder} directory")
    names: set[str] = set()
    for entry in parent.iterdir():
        if entry.name not in expected:
            _fail(f"target audit has missing or unexpected {folder} files")
        names.add(entry.name)
    if names != expected:
        _fail(f"target audit has missing or unexpected {folder} files")
    for name in names:
        relative = f"{prefix}/{folder}/{name}"
        _ = evidence.regular_path(_ROOT, relative, limit=_SOURCE_STUDY_BYTES)


def _check_provenance(document: dict[str, Any], prefix: str) -> str:
    commits: set[str] = set()
    for row in document["observations"]:
        relative = row["experiment_manifest"]
        raw = _native_regular_bytes(
            _ROOT,
            relative,
            limit=_SOURCE_MANIFEST_BYTES,
        )
        manifest = experiment_manifest.parse_manifest(raw.decode("utf-8"))
        run = manifest.run
        if run is None:
            _fail("target audit requires a recorded run manifest")
        expected = (
            _SOURCE_RUN_RECORD_KIND,
            _SOURCE_METHOD_CLASS,
            _SOURCE_PRODUCER_IMPLEMENTATION,
            _SOURCE_PRODUCER_CONFIGURATION,
            prefix,
            _SOURCE_ACCELERATOR,
        )
        observed = (
            manifest.record_kind,
            manifest.method_class,
            manifest.implementation,
            manifest.configuration,
            manifest.output,
            run.accelerator,
        )
        if observed != expected:
            _fail("target audit manifest has foreign producer provenance")
        commits.add(run.commit)
    if _NATIVE_LEN(commits) != 1:
        _fail("target audit run manifests disagree on source commit")
    return next(iter(commits))


def _require_git_commit(commit: str) -> None:
    # Ruff does not resolve the captured exception class alias.
    # ruff: ignore[docstring-extraneous-exception]
    """Check a local Git commit through an admitted physical executable.

    Raises:
        TargetEchoAuditError: Git is missing or cannot admit a commit object.

    """
    try:
        executable = shutil.which("git", path=os.defpath)
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = "target audit Git commit object resolver failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if executable is None:
        _fail("target audit source commit admission requires local Git")
    if (
        _NATIVE_TYPE(executable) is not _NATIVE_STR
        or not executable
        or "\0" in executable
        or not Path(executable).is_absolute()
    ):
        _fail("target audit Git commit object executable path invalid")
    try:
        _ = os.fsencode(executable)
        metadata = Path(executable).lstat()
        allowed = os.access(executable, os.X_OK)
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        UnicodeError,
    ) as error:
        message = "target audit Git commit object executable unavailable"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if _NATIVE_TYPE(metadata) is not _NATIVE_STAT_RESULT:
        _fail(
            "target audit Git commit object requires native executable metadata"
        )
    if not _NATIVE_S_ISREG(metadata.st_mode) or allowed is not True:
        _fail("target audit Git commit object requires physical executable")
    # Ambient Git object/database selectors cannot redirect local admission.
    # Reject foreign environment names before their startswith hooks can forge
    # the exclusion of GIT_* controls or inject foreign subprocess values.
    try:
        clean_env: dict[str, str] = {}
        for name, value in os.environ.items():
            if (
                _NATIVE_TYPE(name) is not _NATIVE_STR
                or _NATIVE_TYPE(value) is not _NATIVE_STR
            ):
                _fail("target audit Git environment requires native strings")
            if not name.startswith("GIT_"):
                clean_env[name] = value
    except _SOURCE_TARGET_ECHO_AUDIT_ERROR:
        raise
    except Exception as error:
        message = "target audit Git environment inspection failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    command = [executable, "cat-file", "-t", commit]
    # A copied success receipt does not identify the argv used by this child.
    prepared = command.copy()
    try:
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            prepared,
            cwd=_ROOT,
            stdin=sp.DEVNULL,
            check=False,
            capture_output=True,
            timeout=GIT_TIMEOUT_SECONDS,
            env=clean_env,
        )
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        sp.SubprocessError,
    ) as error:
        message = "target audit Git commit object lookup failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if (
        _NATIVE_TYPE(completed) is not _NATIVE_COMPLETED_PROCESS
        or _NATIVE_TYPE(completed.args) is not _NATIVE_LIST
        or completed.args is not prepared
        or _NATIVE_ANY(
            _NATIVE_TYPE(argument) is not _NATIVE_STR
            for argument in completed.args
        )
        or completed.args != command
        or _NATIVE_TYPE(completed.returncode) is not _NATIVE_INT
        or completed.returncode != 0
        or _NATIVE_TYPE(completed.stdout) is not _NATIVE_BYTES
        or completed.stdout != GIT_COMMIT_TYPE + b"\n"
        or _NATIVE_TYPE(completed.stderr) is not _NATIVE_BYTES
        or completed.stderr != b""
    ):
        _fail("target audit source revision is not a local Git commit object")


def _decoded_instruction(cell: int, position: int) -> int:
    if not _SOURCE_GRAPHICAL_LOW <= cell <= _SOURCE_GRAPHICAL_HIGH:
        _fail("target audit source contains nongraphical code")
    phase = (cell - _SOURCE_GRAPHICAL_LOW + position) % _SOURCE_PHASES
    return _SOURCE_CLASSIC_DECODE[phase]


def _check_forward_jump(source: bytes, row: dict[str, Any]) -> None:
    if row["algorithm"] != SKIP:
        return
    if not source or source[0] + 1 != FORWARD_JUMP_TARGET:
        _fail("target audit forward jump target differs from source operand")


def check_forward_candidate_source(
    source: bytes, *, pairs: int, algorithm: str
) -> None:
    # The delegated operation owns this documented failure boundary.
    # ruff: ignore[docstring-extraneous-exception]
    """Admit bounded native source and geometry before decoding instructions.

    Raises:
        TargetEchoAuditError: Invalid bytes, requested geometry, or algorithm.

    """
    if (
        _NATIVE_TYPE(source) is not _NATIVE_BYTES
        or not 0 < _NATIVE_LEN(source) <= _SOURCE_TARGET_BYTES
    ):
        _fail("target forward source requires bounded native bytes")
    if (
        _NATIVE_TYPE(pairs) is not _NATIVE_INT
        or not 1 <= pairs <= _SOURCE_MAX_PAIRS
    ):
        _fail("target forward source requires bounded integer pairs")
    if (
        _NATIVE_TYPE(algorithm) is not _NATIVE_STR
        or algorithm not in FORWARD_ALGORITHMS
    ):
        _fail("target forward source requires a canonical algorithm")
    row = {
        "algorithm": algorithm,
        "case": {"difficulty": pairs},
        "metrics": {"artifact_bytes": _NATIVE_LEN(source)},
    }
    _admit_source_bytes(source, row, _SOURCE_PATTERNED_MODE, forward=True)


def _admit_source_bytes(
    source: bytes,
    row: dict[str, Any],
    mode: str,
    *,
    forward: bool = False,
) -> None:
    operations = _expected_operations(
        row["case"]["difficulty"],
        row["algorithm"],
        mode,
        forward=forward,
    )
    if forward:
        _check_forward_jump(source, row)
    if _NATIVE_LEN(source) != _NATIVE_LEN(operations):
        _fail("target audit source length differs from echo layout")
    if _NATIVE_ANY(
        _decoded_instruction(cell, position) != _SOURCE_INSTRUCTIONS[token]
        for position, (cell, token) in enumerate(
            zip(source, operations, strict=True)
        )
    ):
        _fail("target audit source instruction differs from echo layout")
    if row["metrics"]["artifact_bytes"] != _NATIVE_LEN(source):
        _fail("target audit artifact size differs from source")


def _check_source(
    row: dict[str, Any],
    prefix: str,
    mode: str,
    *,
    forward: bool = False,
) -> tuple[str, str]:
    relative = f"{prefix}/candidates/{_row_stem(row)}.malbolge"
    source = _native_regular_bytes(
        _ROOT,
        relative,
        limit=_SOURCE_TARGET_BYTES,
    )
    _admit_source_bytes(source, row, mode, forward=forward)
    return relative, _source_sha256(source)


def _candidate_files(prefix: str, names: set[str]) -> None:
    directory = _ROOT / prefix / "candidates"
    if directory.is_symlink() or not directory.is_dir():
        _fail("target audit requires a real candidate directory")
    expected = {f"{stem}.malbolge" for stem in names}
    observed: set[str] = set()
    for path in directory.iterdir():
        if path.name not in expected:
            _fail("target audit has unexpected candidate source files")
        observed.add(path.name)
    for name in observed:
        _ = evidence.regular_path(
            _ROOT,
            f"{prefix}/candidates/{name}",
            limit=_SOURCE_TARGET_BYTES,
        )


def _source_checks(
    document: dict[str, Any],
    prefix: str,
    names: set[str],
) -> dict[str, str]:
    _candidate_files(prefix, names)
    fingerprints: dict[str, str] = {}
    mode = _mode(document)
    forward = _forward(document)
    for row in document["observations"]:
        if row["outcome"] == analyze.VERIFIED:
            relative, fingerprint = _check_source(
                row, prefix, mode, forward=forward
            )
            fingerprints[relative] = fingerprint
    return fingerprints


def _admit_tool(path: Path) -> Path:
    if not path.is_absolute():
        _fail("target audit requires absolute binary paths")
    details = path.lstat()
    if _NATIVE_TYPE(details) is not _NATIVE_STAT_RESULT:
        _fail("target audit requires regular native executable metadata")
    if not _NATIVE_S_ISREG(details.st_mode) or details.st_size <= 0:
        _fail("target audit requires regular nonempty executable files")
    if details.st_size > _SOURCE_TOOL_BYTES:
        _fail("target audit executable exceeds 128 MiB limit")
    return path


def _tool_file_identity(
    details: os.stat_result,
) -> tuple[int, int, int, int, int]:
    if _NATIVE_TYPE(details) is not _NATIVE_STAT_RESULT:
        _fail("target audit executable identity changed: invalid metadata")
    return (
        details.st_dev,
        details.st_ino,
        details.st_size,
        details.st_mtime_ns,
        details.st_ctime_ns,
    )


def _tool_identity(emitter: Path, runner: Path) -> str:
    # Hash admitted regular descriptors, not a newly followed pathname.
    # The same size framing preserves all prior toolchain digest values.
    try:
        digest = sha256()
        independent = hashlib.new("sha256")
        source_bound = _NATIVE_SHA256()
    except Exception as error:
        message = "target audit executable SHA-256 setup failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    for path in (emitter, runner):
        try:
            original = path.lstat()
            if _NATIVE_TYPE(original) is not _NATIVE_STAT_RESULT:
                _fail(
                    "target audit executable identity changed: invalid metadata"
                )
            if not _NATIVE_S_ISREG(original.st_mode) or original.st_size <= 0:
                _fail("target audit executable identity changed")
            if original.st_size > _SOURCE_TOOL_BYTES:
                _fail("target audit executable exceeds 128 MiB limit")
            flags = (
                os.O_RDONLY
                | getattr(os, "O_NONBLOCK", 0)
                | getattr(os, "O_NOFOLLOW", 0)
            )
            descriptor = os.open(path, flags)
            if (
                _NATIVE_TYPE(descriptor) is not _NATIVE_INT
                or not 0 <= descriptor <= MAX_NATIVE_DESCRIPTOR
            ):
                _fail(
                    "target audit executable identity changed: invalid "
                    "descriptor"
                )
            try:
                opened = os.fstat(descriptor)
                if _NATIVE_TYPE(opened) is not _NATIVE_STAT_RESULT:
                    _fail(
                        "target audit executable identity changed: invalid "
                        "metadata"
                    )
                if not _NATIVE_S_ISREG(opened.st_mode) or (
                    _tool_file_identity(opened) != _tool_file_identity(original)
                ):
                    _fail("target audit executable identity changed")
                length_prefix = opened.st_size.to_bytes(8, "big")
                digest.update(length_prefix)
                independent.update(length_prefix)
                source_bound.update(length_prefix)
                remaining = opened.st_size
                while remaining:
                    requested = min(remaining, 1024 * 1024)
                    chunk = os.read(descriptor, requested)
                    if (
                        _NATIVE_TYPE(chunk) is not _NATIVE_BYTES
                        or not 0 < _NATIVE_LEN(chunk) <= requested
                    ):
                        _fail("target audit executable identity changed")
                    digest.update(chunk)
                    independent.update(chunk)
                    source_bound.update(chunk)
                    remaining -= _NATIVE_LEN(chunk)
                trailer = os.read(descriptor, 1)
                if (
                    _NATIVE_TYPE(trailer) is not _NATIVE_BYTES
                    or trailer
                    or (
                        _tool_file_identity(os.fstat(descriptor))
                        != _tool_file_identity(opened)
                    )
                ):
                    _fail("target audit executable identity changed")
            finally:
                primary = sys.exception()
                try:
                    closed = os.close(descriptor)
                    if closed is not None:
                        _fail(
                            "target audit executable identity changed: "
                            "noncanonical descriptor close receipt"
                        )
                except (
                    OSError,
                    ValueError,
                    RuntimeError,
                    TypeError,
                    AttributeError,
                ) as cleanup_error:
                    if primary is None:
                        raise
                    BaseException.add_note(
                        primary,
                        "target audit executable descriptor cleanup failed: "
                        + _NATIVE_TYPE(cleanup_error).__name__,
                    )
            latest = path.lstat()
            if _NATIVE_TYPE(latest) is not _NATIVE_STAT_RESULT:
                _fail(
                    "target audit executable identity changed: invalid metadata"
                )
            if not _NATIVE_S_ISREG(latest.st_mode) or (
                _tool_file_identity(latest) != _tool_file_identity(original)
            ):
                _fail("target audit executable identity changed")
        except (
            OSError,
            ValueError,
            RuntimeError,
            TypeError,
            AttributeError,
        ) as error:
            if _NATIVE_TYPE(error) is _SOURCE_TARGET_ECHO_AUDIT_ERROR:
                raise
            message = "target audit executable identity changed"
            raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    try:
        reported = digest.hexdigest()
        verified = independent.hexdigest()
        source_bound_receipt = source_bound.hexdigest()
    except Exception as error:
        message = "target audit executable SHA-256 completion failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if (
        _NATIVE_TYPE(reported) is not _NATIVE_STR
        or _NATIVE_TYPE(verified) is not _NATIVE_STR
        or _NATIVE_TYPE(source_bound_receipt) is not _NATIVE_STR
        or _NATIVE_LEN(reported) != analyze.SHA256_HEX_LENGTH
        or _NATIVE_LEN(verified) != analyze.SHA256_HEX_LENGTH
        or _NATIVE_LEN(source_bound_receipt) != analyze.SHA256_HEX_LENGTH
        or not set(reported) <= analyze.SHA256_ALPHABET
        or not set(verified) <= analyze.SHA256_ALPHABET
        or not set(source_bound_receipt) <= analyze.SHA256_ALPHABET
        or reported != source_bound_receipt
        or verified != source_bound_receipt
    ):
        _fail("target audit executable SHA-256 receipt differs from tool bytes")
    return "local-compiler-vm-sha256:" + reported


def _invoke_runner_command(command: list[str]) -> sp.CompletedProcess[bytes]:
    return target_process.invoke(
        command, timeout_seconds=_SOURCE_TIMEOUT_SECONDS
    )


def _invoke_runner(runner: Path, source: Path) -> sp.CompletedProcess[bytes]:
    return _invoke_runner_command([str(runner), str(source)])


def _replay_execution(
    row: dict[str, Any], runner: Path, source: Path, *, limited: bool = False
) -> tuple[sp.CompletedProcess[bytes], bytes]:
    pairs = row["case"]["difficulty"]
    patterned = row["case"]["family"] in {PATTERNED_FAMILY, FORWARD_FAMILY}
    receipt = row["metrics"].get(RUNTIME_STEPS) is not None
    command = [str(runner), str(source)]
    if not patterned and not receipt:
        execution = _invoke_runner(runner, source)
        return (
            _admit_vm_replay_receipt(execution, command=tuple(command)),
            bytes([_SOURCE_CLASSIC_EOF_BYTE]) * pairs,
        )
    if patterned:
        command.append("--input-stdin")
    if receipt:
        command.append("--report-steps")
    expected_command = tuple(command)
    if not patterned:
        execution = _invoke_runner_command(command)
        return (
            _admit_vm_replay_receipt(execution, command=expected_command),
            bytes([_SOURCE_CLASSIC_EOF_BYTE]) * pairs,
        )
    payload = _pattern_bytes(pairs)
    execution = (
        target_process.invoke_with_input_limited
        if limited
        else target_process.invoke_with_input
    )(command, payload, timeout_seconds=_SOURCE_TIMEOUT_SECONDS)
    return (
        _admit_vm_replay_receipt(execution, command=expected_command),
        payload + bytes([_SOURCE_CLASSIC_EOF_BYTE]),
    )


def _admit_vm_replay_receipt(
    result: object,
    *,
    command: tuple[str, ...] | None = None,
    measured: bool = False,
) -> sp.CompletedProcess[bytes]:
    """Admit native child streams and, when supplied, the launched VM argv.

    Returns:
        The admitted completed process receipt.

    """
    if (
        _NATIVE_TYPE(result) is not _NATIVE_COMPLETED_PROCESS
        or _NATIVE_TYPE(result.args) is not _NATIVE_LIST
        or _NATIVE_ANY(
            _NATIVE_TYPE(argument) is not _NATIVE_STR
            for argument in result.args
        )
        or _NATIVE_TYPE(result.returncode) is not _NATIVE_INT
        or _NATIVE_TYPE(result.stdout) is not _NATIVE_BYTES
        or _NATIVE_TYPE(result.stderr) is not _NATIVE_BYTES
    ):
        _fail("target VM replay returned nonnative completed process receipt")
    if command is not None:
        actual = tuple(result.args)
        # GNU time wraps prlimit, which wraps the VM. The transport checks
        # the full measured command; here bind its final guest invocation.
        if measured:
            matching = (
                _NATIVE_LEN(actual) > _NATIVE_LEN(command)
                and actual[-_NATIVE_LEN(command) - 1] == "--"
                and actual[-_NATIVE_LEN(command) :] == command
            )
        else:
            matching = actual == command
        if not matching:
            _fail(
                "target VM replay child receipt differs from launched command"
            )
    return result


def _check_forward_replay_result(
    result: sp.CompletedProcess[bytes], payload: bytes, steps: int
) -> None:
    _admit_vm_replay_receipt(result)
    if result.returncode != 0:
        message = "target replay executable failed"
        raise _SOURCE_TARGET_REPLAY_TOOL_ERROR(message)
    receipt = STEPS_REPORT_PREFIX + str(steps).encode("ascii") + b"\n"
    if result.stderr != receipt:
        message = "target replay VM step receipt is invalid"
        raise _SOURCE_TARGET_REPLAY_TOOL_ERROR(message)
    if result.stdout != payload + bytes([_SOURCE_CLASSIC_EOF_BYTE]):
        _fail("target replay VM output differs from independent byte oracle")


def _run_forward_guest(
    command: list[str],
    payload: bytes,
    *,
    mode: tuple[bool, bool],
    raw_rss: list[bytes] | None = None,
) -> tuple[sp.CompletedProcess[bytes], int | None]:
    limited, measured = mode
    if measured and raw_rss is not None:
        result, peak, raw = (
            target_process.invoke_with_input_limited_measured_raw(
                command, payload, timeout_seconds=_SOURCE_TIMEOUT_SECONDS
            )
        )
        raw_rss.append(raw)
        return result, peak
    if measured:
        return target_process.invoke_with_input_limited_measured(
            command, payload, timeout_seconds=_SOURCE_TIMEOUT_SECONDS
        )
    method = (
        target_process.invoke_with_input_limited
        if limited
        else target_process.invoke_with_input
    )
    result = method(command, payload, timeout_seconds=_SOURCE_TIMEOUT_SECONDS)
    return result, None


def _replay_forward_result(
    paths: tuple[Path, Path],
    payload: bytes,
    *,
    steps: int,
    options: tuple[bool, bool, list[bytes] | None],
) -> int | None:
    runner, source = paths
    command = [str(runner), str(source), "--input-stdin", "--report-steps"]
    expected_command = tuple(command)
    result, peak = _run_forward_guest(
        command,
        payload,
        mode=options[:2],
        raw_rss=options[2],
    )
    _admit_vm_replay_receipt(
        result, command=expected_command, measured=options[1]
    )
    _check_forward_replay_result(result, payload, steps)
    return peak


def _assert_forward_source_stable(source: Path, original: bytes) -> None:
    relative = source.relative_to(_ROOT).as_posix()
    after = _native_regular_bytes(_ROOT, relative, limit=_SOURCE_TARGET_BYTES)
    if after != original:
        _fail("target replay changed candidate source after admission")


def check_forward_vm_replay(
    source: Path,
    runner: Path,
    *,
    case: tuple[int, str],
    replay_options: tuple[int | None, bool, bool, list[bytes] | None],
) -> int | None:
    # The delegated operation owns this documented failure boundary.
    # ruff: ignore[docstring-extraneous-exception]
    """Read/check the fixed source, then replay exact guest bytes and steps.

    The second VM uses the same normative executable, not another engine.
    Invalid output or source bytes reject the candidate; invalid tool status
    or step receipts reject the measurement as an instrumentation failure.

    Returns:
        Observed verifier VM RSS bytes only when explicitly measured.

    Raises:
        TargetEchoAuditError: The path, geometry, or replay policy is invalid.

    """
    native_path = _NATIVE_TYPE(Path())
    if (
        _NATIVE_TYPE(source) is not native_path
        or not source.is_absolute()
        or not source.is_relative_to(_ROOT)
        or _NATIVE_TYPE(runner) is not native_path
        or not runner.is_absolute()
    ):
        _fail("target replay requires native absolute source and runner paths")
    if _NATIVE_TYPE(case) is not _NATIVE_TUPLE or _NATIVE_LEN(case) != 2:
        _fail("target replay requires an exact bounded case pair")
    pairs, algorithm = case
    if (
        _NATIVE_TYPE(pairs) is not _NATIVE_INT
        or not 1 <= pairs <= _SOURCE_MAX_PAIRS
        or _NATIVE_TYPE(algorithm) is not _NATIVE_STR
        or algorithm not in FORWARD_ALGORITHMS
    ):
        _fail("target replay requires a canonical bounded case")
    if (
        _NATIVE_TYPE(replay_options) is not _NATIVE_TUPLE
        or _NATIVE_LEN(replay_options) != 4
    ):
        _fail("target replay requires an exact four-field replay policy")
    steps, limit_child_resources, measure_rss, raw_rss = replay_options
    expected_steps = 2 * pairs + (102 if algorithm == WALK else 4)
    if _NATIVE_TYPE(steps) is not _NATIVE_INT or steps != expected_steps:
        _fail("target replay requested inconsistent guest instruction count")
    if (
        _NATIVE_TYPE(limit_child_resources) is not _NATIVE_BOOL
        or _NATIVE_TYPE(measure_rss) is not _NATIVE_BOOL
        or (measure_rss and not limit_child_resources)
    ):
        _fail("target replay requires consistent exact resource booleans")
    if raw_rss is not None and (
        not measure_rss
        or _NATIVE_TYPE(raw_rss) is not _NATIVE_LIST
        or _NATIVE_LEN(raw_rss)
        > _SOURCE_MAX_LEVELS * _SOURCE_MAX_TRIALS * _SOURCE_RSS_MEASURED_STAGES
        or _NATIVE_ANY(
            _NATIVE_TYPE(entry) is not _NATIVE_BYTES for entry in raw_rss
        )
    ):
        _fail("target replay requires a bounded native raw RSS witness list")
    relative = source.relative_to(_ROOT).as_posix()
    original = _native_regular_bytes(
        _ROOT, relative, limit=_SOURCE_TARGET_BYTES
    )
    check_forward_candidate_source(original, pairs=pairs, algorithm=algorithm)
    payload = _pattern_bytes(pairs)
    peak = _replay_forward_result(
        (runner, source),
        payload,
        steps=steps,
        options=(limit_child_resources, measure_rss, raw_rss),
    )
    _assert_forward_source_stable(source, original)
    return peak


def _replay_one(
    row: dict[str, Any],
    relative: str,
    digest: str,
    *,
    replay_tool: tuple[Path, bool],
) -> None:
    runner, limited = replay_tool
    measured_steps = row["metrics"].get(RUNTIME_STEPS)
    execution, expected = (
        _replay_execution(row, runner, _ROOT / relative, limited=True)
        if limited
        else _replay_execution(row, runner, _ROOT / relative)
    )
    _admit_vm_replay_receipt(execution)
    if _NATIVE_TYPE(expected) is not _NATIVE_BYTES:
        _fail("target VM replay returned nonnative expected output receipt")
    if execution.returncode != 0 or execution.stdout != expected:
        _fail(f"target audit VM replay rejected retained source: {relative}")
    if measured_steps is not None:
        expected_stderr = (
            STEPS_REPORT_PREFIX + str(measured_steps).encode("ascii") + b"\n"
        )
        if execution.stderr != expected_stderr:
            _fail("target audit VM replay step receipt differs from count")
    current = _native_regular_bytes(
        _ROOT,
        relative,
        limit=_SOURCE_TARGET_BYTES,
    )
    if _source_sha256(current) != digest:
        _fail("target audit retained source changed during VM replay")


def _replay(
    document: dict[str, Any],
    source_hashes: dict[str, str],
    *,
    emitter: Path,
    runner: Path,
) -> int:
    emitter = _admit_tool(emitter)
    runner = _admit_tool(runner)
    claimed = document["study"]["toolchain"]
    if _tool_identity(emitter, runner) != claimed:
        _fail("target audit replay toolchain differs from recorded binaries")
    for relative, digest in source_hashes.items():
        name = relative.rsplit("/", maxsplit=1)[-1]
        row = next(
            record
            for record in document["observations"]
            if f"{_row_stem(record)}.malbolge" == name
        )
        _replay_one(
            row,
            relative,
            digest,
            replay_tool=(
                runner,
                document["study"]["id"]
                in {
                    FORWARD_LIMITED_REPLAY_STUDY,
                    FORWARD_RSS_STUDY,
                    FORWARD_RSS_RECEIPTS_STUDY,
                    FORWARD_RAW_RSS_STUDY,
                },
            ),
        )
    if _tool_identity(emitter, runner) != claimed:
        _fail("target audit replay executables changed during execution")
    return _NATIVE_LEN(source_hashes)


def _retained_rss_document(document: dict[str, Any]) -> bool:
    return document["study"]["id"] in {
        FORWARD_RSS_RECEIPTS_STUDY,
        FORWARD_RAW_RSS_STUDY,
    }


def _rss_receipt_paths(
    document: dict[str, Any],
    prefix: str,
) -> set[str]:
    if not _retained_rss_document(document):
        return set()
    return {
        f"{prefix}/{RSS_RECEIPT_DIR}/{_row_stem(row)}.json"
        for row in document["observations"]
        if row["outcome"] == analyze.VERIFIED
    }


def _check_rss_receipt_inventory(
    document: dict[str, Any],
    prefix: str,
    names: set[str],
) -> None:
    if not _retained_rss_document(document):
        return
    expected = {
        f"{stem}.json"
        for stem in names
        if _NATIVE_ANY(
            _row_stem(row) == stem and row["outcome"] == analyze.VERIFIED
            for row in document["observations"]
        )
    }
    _check_directory(prefix, RSS_RECEIPT_DIR, expected)


def _admit_rss_manifest_table(table: object, *, version: int) -> str:
    if (
        _NATIVE_TYPE(table) is not _NATIVE_DICT
        or _NATIVE_ANY(_NATIVE_TYPE(key) is not _NATIVE_STR for key in table)
        or set(table) != {"schema_version", "sha256"}
    ):
        _fail("v6 target run is missing exact RSS receipt link")
    if (
        _NATIVE_TYPE(table["schema_version"]) is not _NATIVE_INT
        or table["schema_version"] != version
    ):
        _fail("target RSS receipt manifest schema_version differs from study")
    digest = table["sha256"]
    if (
        _NATIVE_TYPE(digest) is not _NATIVE_STR
        or _NATIVE_LEN(digest) != DIGEST_HEX_LENGTH
    ):
        _fail("v6 RSS receipt manifest requires lowercase SHA-256")
    if not set(digest) <= analyze.SHA256_ALPHABET:
        _fail("v6 RSS receipt manifest digest is not lowercase SHA-256")
    return digest


def _rss_digest(
    record: dict[str, Any],
    *,
    version: int | None,
) -> str | None:
    manifest = _native_regular_bytes(
        _ROOT,
        record["experiment_manifest"],
        limit=_SOURCE_MANIFEST_BYTES,
    )
    try:
        text = manifest.decode("utf-8")
        decoded = tomllib.loads(text)
    except Exception as error:
        # A substituted decoder can fail outside stdlib's declared types;
        # never format its exception or let it escape the typed audit API.
        message = "target RSS run manifest is invalid TOML"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if _NATIVE_TYPE(decoded) is not _NATIVE_DICT:
        _fail("target RSS run manifest has invalid native TOML root")
    table = decoded.get(RSS_HASH_TABLE)
    # The retained source bytes, rather than a substituted decoder's native-
    # looking receipt, must authorize both present and absent RSS hash links.
    try:
        source = _SOURCE_TOML_LOADS(text)
    except Exception as error:
        message = "target RSS run manifest source is invalid TOML"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    source_table = source.get(RSS_HASH_TABLE)
    if version is None:
        if table is not None or source_table is not None:
            _fail(
                "unmeasured target run has unexpected"
                " RSS receipt link in source TOML"
            )
        return None
    digest = _admit_rss_manifest_table(table, version=version)
    source_digest = _admit_rss_manifest_table(source_table, version=version)
    if digest != source_digest:
        _fail("target RSS receipt digest differs from source TOML")
    return digest


def _rss_record(data: bytes, *, raw: bool) -> dict[str, Any]:
    try:
        observed = json.loads(data)
        source = _SOURCE_JSON_DECODER().decode(data.decode("utf-8"))
    except Exception as error:
        message = "v6 RSS stage receipt is not canonical JSON"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if (
        _NATIVE_TYPE(observed) is not _NATIVE_DICT
        or _NATIVE_TYPE(source) is not _NATIVE_DICT
    ):
        _fail("v6 RSS stage receipt source decoder returned a foreign root")
    try:
        same_document = observed == source
    except Exception as error:
        message = "v6 RSS receipt JSON decoder comparison failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if _NATIVE_TYPE(same_document) is not _NATIVE_BOOL or not same_document:
        _fail("v6 RSS receipt JSON decoder differs from source")
    record = source
    expected = {"schema_version", "identity", "stages"}
    if raw:
        expected.add("raw_kib")
    if _NATIVE_TYPE(record) is not _NATIVE_DICT or set(record) != expected:
        _fail("target RSS stage receipt must have exact fields")
    version = 2 if raw else 1
    if (
        _NATIVE_TYPE(record["schema_version"]) is not _NATIVE_INT
        or record["schema_version"] != version
    ):
        _fail("target RSS stage receipt schema version differs from study")
    return record


def _validate_rss_identity(
    identity: object,
    row: dict[str, Any],
) -> None:
    case = row["case"]
    expected = {
        "algorithm": row["algorithm"],
        "pairs": case["difficulty"],
        "trial": row["trial"],
        "workload_sha256": case["workload_sha256"],
    }
    if _NATIVE_TYPE(identity) is not _NATIVE_DICT or identity != expected:
        _fail("v6 RSS stage receipt differs from recorded trial identity")
    if (
        _NATIVE_TYPE(identity["pairs"]) is not _NATIVE_INT
        or _NATIVE_TYPE(identity["trial"]) is not _NATIVE_INT
    ):
        _fail("v6 RSS stage receipt trial/difficulty must be integers")
    if (
        _NATIVE_TYPE(identity["algorithm"]) is not _NATIVE_STR
        or _NATIVE_TYPE(identity["workload_sha256"]) is not _NATIVE_STR
    ):
        _fail("v6 RSS stage receipt algorithm/workload must be strings")


def _read_original_time_line(raw: object) -> int:
    if _NATIVE_TYPE(raw) is not _NATIVE_STR or not raw.isascii():
        _fail("v7 raw GNU time RSS must be ASCII text")
    encoded = raw.encode("ascii")
    if (
        not MIN_TIME_LINE_BYTES
        <= _NATIVE_LEN(encoded)
        <= _SOURCE_TARGET_RSS_REPORT_BYTES
        or not encoded.endswith(b"\n")
        or not encoded[:-1].isdigit()
    ):
        _fail("v7 raw GNU time RSS is not one exact integer line")
    kib = int(encoded[:-1])
    if (
        not 0
        < kib
        <= (
            target_process.CHILD_VIRTUAL_MEMORY_BYTES
            // target_process.KIB_BYTES
        )
    ):
        _fail("v7 raw GNU time RSS exceeds child resource limits")
    return kib * target_process.KIB_BYTES


def _validate_original_time_readings(
    raw_kib: object,
    stages: dict[str, int],
) -> None:
    if _NATIVE_TYPE(raw_kib) is not _NATIVE_DICT or set(raw_kib) != set(
        RSS_STAGE_NAMES
    ):
        _fail("v7 GNU time raw RSS receipt has foreign stage names")
    for stage in RSS_STAGE_NAMES:
        if _read_original_time_line(raw_kib[stage]) != stages[stage]:
            _fail("v7 raw GNU time RSS differs from reported per-stage bytes")


def _validate_rss_stage_bytes(
    data: bytes,
    row: dict[str, Any],
    *,
    raw: bool,
) -> None:
    record = _rss_record(data, raw=raw)
    _validate_rss_identity(record["identity"], row)
    stages = record["stages"]
    if _NATIVE_TYPE(stages) is not _NATIVE_DICT or set(stages) != set(
        RSS_STAGE_NAMES
    ):
        _fail("v6 RSS stage receipt has foreign stage names")
    if _NATIVE_ANY(
        _NATIVE_TYPE(value) is not _NATIVE_INT
        or not 0 < value <= target_process.CHILD_VIRTUAL_MEMORY_BYTES
        or value % target_process.KIB_BYTES != 0
        for value in stages.values()
    ):
        _fail("v6 RSS stage receipt has invalid measured bytes")
    if raw:
        _validate_original_time_readings(record["raw_kib"], stages)
    try:
        source_text = _SOURCE_JSON_ENCODER(
            sort_keys=True, separators=(",", ":")
        ).encode(record)
        observed_text = json.dumps(
            record, sort_keys=True, separators=(",", ":")
        )
    except Exception as error:
        message = "v6 RSS receipt JSON writer failed"
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    if (
        _NATIVE_TYPE(observed_text) is not _NATIVE_STR
        or observed_text != source_text
    ):
        _fail("v6 RSS receipt JSON writer differs from source")
    canonical = (source_text + "\n").encode("utf-8")
    if data != canonical or max(stages.values()) != row["metrics"][PEAK_RSS]:
        _fail("v6 RSS stage receipt differs from exact reported peak")


def _check_rss_receipts(document: dict[str, Any], prefix: str) -> None:
    raw = document["study"]["id"] == FORWARD_RAW_RSS_STUDY
    retained = _retained_rss_document(document)
    for row in document["observations"]:
        required = retained and row["outcome"] == analyze.VERIFIED
        version = (2 if raw else 1) if required else None
        digest = _rss_digest(row, version=version)
        if not required:
            continue
        relative = f"{prefix}/{RSS_RECEIPT_DIR}/{_row_stem(row)}.json"
        data = _native_regular_bytes(
            _ROOT, relative, limit=_SOURCE_RSS_REPORT_BYTES
        )
        if _source_sha256(data) != digest:
            _fail("v6 RSS receipt digest differs from linked run manifest")
        _validate_rss_stage_bytes(data, row, raw=raw)


def _snapshot_linked_inputs(
    document: dict[str, Any],
    relative_study: str,
    study_hash: str,
) -> dict[str, tuple[str, int]]:
    """Pin the inspected study and complete declared evidence byte sets.

    Returns:
        Original SHA-256 and read limit for each retained input path.

    """
    snapshots = {relative_study: (study_hash, _SOURCE_STUDY_BYTES)}
    linked = {
        (row["experiment_manifest"], _SOURCE_MANIFEST_BYTES)
        for row in document["observations"]
    }
    linked.update({
        (row["raw_sample"], _SOURCE_RAW_BYTES)
        for row in document["observations"]
    })
    linked.update({
        (relative, _SOURCE_RSS_REPORT_BYTES)
        for relative in _rss_receipt_paths(document, _prefix(relative_study))
    })
    for relative, limit in sorted(linked):
        data = _native_regular_bytes(_ROOT, relative, limit=limit)
        snapshots[relative] = (_source_sha256(data), limit)
    return snapshots


def _recheck_linked_inputs(
    snapshots: dict[str, tuple[str, int]],
) -> None:
    """Reject inspected study and linked-byte changes before publishing."""
    for relative, (original, limit) in snapshots.items():
        current = _native_regular_bytes(_ROOT, relative, limit=limit)
        if _source_sha256(current) != original:
            _fail(
                f"target audit linked input changed before report: {relative}"
            )


def _admit_study(
    relative_study: str,
    *,
    options: AuditOptions,
) -> tuple[
    dict[str, Any],
    dict[str, Any],
    dict[str, str],
    dict[str, tuple[str, int]],
    str,
    int,
]:
    prefix = _prefix(relative_study)
    document, study_hash = _document(relative_study)
    _producer_study(document)
    names = _producer_rows(document, prefix)
    # Diagnose missing, linked or unexpected RSS receipts as inventory
    # failures before the generic linked-byte snapshot attempts to read them.
    _check_rss_receipt_inventory(document, prefix, names)
    snapshots = _snapshot_linked_inputs(document, relative_study, study_hash)
    for folder, extension in (("runs", ".toml"), ("raw", ".csv")):
        _check_directory(
            prefix,
            folder,
            {f"{stem}{extension}" for stem in names},
        )
    _check_rss_receipts(document, prefix)
    checked = evidence.validate_links(
        document,
        _ROOT,
        policy=evidence.EvidencePolicy(
            require_raw_rows=True,
            require_trial_run_identity=True,
            require_budget_agreement=True,
        ),
    )
    commit = _check_provenance(document, prefix)
    if options.require_source_commit_object:
        _require_git_commit(commit)
    source_hashes = _source_checks(document, prefix, names)
    replayed = (
        _replay(
            document,
            source_hashes,
            emitter=options.emitter or producer.DEFAULT_EMITTER,
            runner=options.runner or producer.DEFAULT_RUNNER,
        )
        if options.replay_candidates
        else 0
    )
    return document, checked, source_hashes, snapshots, commit, replayed


def _recheck_sources(source_hashes: dict[str, str]) -> None:
    """Refuse observed retained-source drift before reporting an audit."""
    for relative, recorded in source_hashes.items():
        current = _native_regular_bytes(
            _ROOT,
            relative,
            limit=_SOURCE_TARGET_BYTES,
        )
        if _source_sha256(current) != recorded:
            _fail("target audit retained source changed before report")


def _recheck_inventory(document: dict[str, Any], relative_study: str) -> None:
    """Refuse late additions, removals, or linked file substitutions."""
    prefix = _prefix(relative_study)
    names = _producer_rows(document, prefix)
    for folder, extension in (("runs", ".toml"), ("raw", ".csv")):
        _check_directory(
            prefix,
            folder,
            {f"{stem}{extension}" for stem in names},
        )
    _check_rss_receipt_inventory(document, prefix, names)
    _candidate_files(prefix, names)


def _stage_rss_values(
    row: dict[str, Any],
    prefix: str,
    *,
    raw: bool,
) -> dict[str, int]:
    path = f"{prefix}/{RSS_RECEIPT_DIR}/{_row_stem(row)}.json"
    data = _native_regular_bytes(_ROOT, path, limit=_SOURCE_RSS_REPORT_BYTES)
    _validate_rss_stage_bytes(data, row, raw=raw)
    record = _rss_record(data, raw=raw)
    return {key: record["stages"][key] for key in RSS_STAGE_NAMES}


def _stage_rss_group(
    observations: list[dict[str, Any]],
    *,
    difficulty: int,
    algorithm: str,
) -> dict[str, Any]:
    results: dict[str, Any] = {
        "difficulty": difficulty,
        "algorithm": algorithm,
        "attempts": _NATIVE_LEN(observations),
        "verified": sum(entry["stages"] is not None for entry in observations),
        "not_verified": sum(entry["stages"] is None for entry in observations),
    }
    for stage in RSS_STAGE_NAMES:
        samples = [
            entry["stages"][stage]
            for entry in observations
            if entry["stages"] is not None
        ]
        if samples:
            results[stage] = {
                "median_bytes": int(median(samples)),
                "range_bytes": [min(samples), max(samples)],
            }
    return results


def _stage_rss_pairs(
    rows: dict[tuple[int, str], list[dict[str, Any]]],
) -> list[dict[str, Any]]:
    report = []
    for difficulty in sorted({key[0] for key in rows}):
        walk = {x["trial"]: x["stages"] for x in rows[difficulty, WALK]}
        skip = {x["trial"]: x["stages"] for x in rows[difficulty, SKIP]}
        both = [
            (walk[trial], skip[trial])
            for trial in sorted(set(walk) & set(skip))
            if walk[trial] is not None and skip[trial] is not None
        ]
        deltas = (
            {
                name: int(
                    median([
                        candidate[name] - baseline[name]
                        for baseline, candidate in both
                    ])
                )
                for name in RSS_STAGE_NAMES
            }
            if both
            else {}
        )
        report.append({
            "difficulty": difficulty,
            "both_verified": _NATIVE_LEN(both),
            "median_skip_minus_walk_bytes": deltas,
        })
    return report


def _stage_rss_breakdown(
    document: dict[str, Any],
    prefix: str,
) -> dict[str, Any]:
    if not _retained_rss_document(document):
        _fail("stage RSS breakdown requires version-six or seven receipts")
    rows: dict[tuple[int, str], list[dict[str, Any]]] = defaultdict(list)
    raw = document["study"]["id"] == FORWARD_RAW_RSS_STUDY
    for row in document["observations"]:
        stages = (
            _stage_rss_values(row, prefix, raw=raw)
            if row["outcome"] == analyze.VERIFIED
            else None
        )
        key = (row["case"]["difficulty"], row["algorithm"])
        rows[key].append({"trial": row["trial"], "stages": stages})
    return {
        "scope": (
            "Conditional on verified trials; independently checked source-"
            "reported child peak RSS, not whole-study memory or attestation."
        ),
        "groups": [
            _stage_rss_group(samples, difficulty=level, algorithm=name)
            for (level, name), samples in sorted(rows.items())
        ],
        "paired": _stage_rss_pairs(rows),
    }


def _checked_report(
    document: dict[str, Any],
    relative: str,
    options: AuditOptions,
) -> tuple[dict[str, Any], dict[str, Any] | None]:
    report = analyze.analyze(document)
    breakdown = (
        _stage_rss_breakdown(document, _prefix(relative))
        if options.stage_rss_breakdown
        else None
    )
    return report, breakdown


def audit(
    relative_study: str,
    *,
    options: AuditOptions = DEFAULT_AUDIT_OPTIONS,
) -> dict[str, Any]:
    # Ruff does not resolve the captured exception class alias.
    # ruff: ignore[docstring-extraneous-exception]
    """Read retained target evidence and optionally replay successful sources.

    Returns:
        Source admission, optional VM witness count and arena comparison.

    Raises:
        TargetEchoAuditError: The producer evidence fails any required gate.

    """
    _admit_options(options)
    try:
        (document, checked, source_hashes, snapshots, commit, replayed) = (
            _admit_study(relative_study, options=options)
        )
        report, stage_rss = _checked_report(document, relative_study, options)
        _recheck_sources(source_hashes)
        _recheck_linked_inputs(snapshots)
        _recheck_inventory(document, relative_study)
    except Exception as error:
        # Own native failures retain their exact diagnostic and identity;
        # foreign subclasses and unexpected ordinary host/parser failures
        # must not escape the typed boundary or execute __str__ hooks.
        if _NATIVE_TYPE(error) is _SOURCE_TARGET_ECHO_AUDIT_ERROR:
            raise
        message = (
            "target echo retained study audit "
            f"failed: {_safe_error_detail(error)}"
        )
        raise _SOURCE_TARGET_ECHO_AUDIT_ERROR(message) from error
    answer = {
        "schema_version": 1,
        "study": relative_study,
        "retained_study_sha256": snapshots[relative_study][0],
        "source_commit_reported": commit,
        "source_commit_object_verified": options.require_source_commit_object,
        "source_sha256": source_hashes,
        "verified_target_sources_checked": _NATIVE_LEN(source_hashes),
        "target_sources_replayed": replayed,
        "reported_failed_trials_not_replayed": (
            _NATIVE_LEN(document["observations"]) - _NATIVE_LEN(source_hashes)
        ),
        "evidence_preflight": checked,
        "capacity_curve": report["capacity_curve"],
        "pareto_frontiers": report["pareto_frontiers"],
        "scope": (
            "Producer-specific retained classic EOF echo source admission; "
            "timings and study-wide resource budgets are not authenticated. "
            "VM replay checks only recorded successful fixed byte echoes."
        ),
    }
    if stage_rss is not None:
        answer["stage_rss_breakdown"] = stage_rss
    return answer


def main() -> int:
    """Audit one retained local target echo study and publish checked JSON.

    Returns:
        Zero for a complete audit, two for any rejected input or output.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", help=".temp/arena-target-echo-*/study.json")
    parser.add_argument("--replay-candidates", action="store_true")
    parser.add_argument("--require-source-commit-object", action="store_true")
    parser.add_argument("--stage-rss-breakdown", action="store_true")
    args = parser.parse_args()
    try:
        result = audit(
            args.study,
            options=AuditOptions(
                replay_candidates=args.replay_candidates,
                require_source_commit_object=args.require_source_commit_object,
                stage_rss_breakdown=args.stage_rss_breakdown,
            ),
        )
        report_output.publish(result, sys.stdout)
    except Exception as error:  # ruff: ignore[blind-except] - untrusted audit dependencies
        # A failed audit or publisher dependency must never exit successfully
        # or leak a foreign exception formatter into the operator channel.
        parser.exit(2, f"target echo audit: {_safe_error_detail(error)}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
