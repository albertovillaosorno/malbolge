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
#   - Real host-C reference measurements for bounded parametric C challenges.
# - Must-Not:
#   - Misrepresent reference C binaries as Malbolge compiler output.
# - Allows:
#   - Inputs: explicit canonical family, node levels, seed and trial count.
#   - Outputs: governed arena JSON, run TOML, raw CSV and exact artifacts.
#   - Side effects: ignored local data and bounded Clang subprocesses.
# - Split-When:
#   - A target compiler runner gains its own executable and verifier contract.
# - Merge-When:
#   - One governed measurement harness owns all host reference comparisons.
# - Summary:
#   - Retains actual stage times, output sizes, failures and source identities.
# - Description:
#   - Runs pinned Clang O0/O2 on matching challenge cases and seed/trial pairs.
# - Usage:
#   - `python -B -m benchmarks.arena.reference_study arithmetic-dag`.
# - Defaults:
#   - Only bounded canonical host C; outputs are ignored, never published.
#

"""Retain real host-C reference measurements in ignored local files."""

from __future__ import annotations

import argparse
import csv
from dataclasses import dataclass
from dataclasses import field
import hashlib
from hashlib import sha256
from io import StringIO
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
import tempfile
import time
from typing import Any
from typing import Never

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import host_c_oracle
from benchmarks.arena import raw_samples
from benchmarks.arena import report_output
from benchmarks.challenges import generate
from scripts.validate import experiment_manifest
from scripts.validate import target_profile

# Preserve source-native admission primitives across public alias substitutions.
_NATIVE_SHA256 = sha256
_NATIVE_TYPE = type
_NATIVE_INT = int
_NATIVE_MIN = min
_NATIVE_TUPLE = tuple
_NATIVE_ANY = any
_NATIVE_LEN = len
_NATIVE_SET = set

# Bind source JSON classes before mutable public decoder/writer replacement.
_SOURCE_JSON_DECODER = json.JSONDecoder
_SOURCE_JSON_ENCODER = json.JSONEncoder
# Source class identity alone cannot protect mutable decoder methods.
_SOURCE_JSON_DECODE_METHOD = json.JSONDecoder.decode
_SOURCE_JSON_RAW_DECODE_METHOD = json.JSONDecoder.raw_decode
_SOURCE_SCAN_MODULE_NAME = "scanner"
_SOURCE_JSON_SCANNER = getattr(json, _SOURCE_SCAN_MODULE_NAME)
_SOURCE_JSON_SCAN_FACTORY = _SOURCE_JSON_SCANNER.make_scanner
# Source class methods and their module-global factories remain mutable even
# when the public JSONEncoder alias itself has been replaced.
_SOURCE_JSON_ENCODE_METHOD = json.JSONEncoder.encode
_SOURCE_JSON_ITERENCODE_METHOD = json.JSONEncoder.iterencode
_SOURCE_JSON_ASCII_ESCAPER = json.encoder.encode_basestring_ascii
_SOURCE_C_FACTORY_NAME = "c_make_encoder"
_SOURCE_PY_FACTORY_NAME = "_make_iterencode"
_SOURCE_JSON_C_FACTORY = getattr(json.encoder, _SOURCE_C_FACTORY_NAME, None)
_SOURCE_JSON_PY_FACTORY = getattr(json.encoder, _SOURCE_PY_FACTORY_NAME)

_ROOT = Path(__file__).resolve().parents[2]
_LOCAL = _ROOT / ".temp"
PROFILE = "malbolge-2026.3"
BASELINE = "host-clang-O0"
CANDIDATE = "host-clang-O2"
ALGORITHMS = ((BASELINE, "-O0"), (CANDIDATE, "-O2"))
VERIFIER = "generated-challenge-native-C-entry-oracle-v1"
# Each paired host-C comparison is a stable algorithm, mode, verifier, and
# target-profile contract. Runtime aliases cannot silently relabel the arms.
_SOURCE_PROFILE = PROFILE
_SOURCE_BASELINE = BASELINE
_SOURCE_ALGORITHMS = ALGORITHMS
_SOURCE_VERIFIER = VERIFIER
BUDGET_SECONDS = 60
BUDGET_MEMORY_MIB = 1024
MAX_DIFFICULTIES = 4
MAX_TRIALS = 5
# Public configuration aliases cannot widen the original host-C study budget.
_SOURCE_BUDGET_SECONDS = BUDGET_SECONDS
_SOURCE_BUDGET_MEMORY_MIB = BUDGET_MEMORY_MIB
_SOURCE_MAX_DIFFICULTIES = MAX_DIFFICULTIES
_SOURCE_MAX_TRIALS = MAX_TRIALS
FAILED_OUTCOME = "tool_failed"
ASCII_LOW = " "
ASCII_HIGH = "~"
GIT_HASH_WIDTH = 40
# Failure classification, printable text and Git revision identity are policy,
# not runtime knobs that may be expanded when publishing retained evidence.
_SOURCE_FAILED_OUTCOME = FAILED_OUTCOME
_SOURCE_ASCII_LOW = ASCII_LOW
_SOURCE_ASCII_HIGH = ASCII_HIGH
_SOURCE_GIT_HASH_WIDTH = GIT_HASH_WIDTH


class ReferenceStudyError(ValueError):
    """Host-C reference measurements cannot be published as valid evidence."""


# Retain the original error identity across late public alias changes.
_SOURCE_REFERENCE_STUDY_ERROR = ReferenceStudyError


def _fail(message: str) -> Never:
    raise _SOURCE_REFERENCE_STUDY_ERROR(message)


def _source_cap(public: object, registered: int) -> int:
    """Allow narrower public limits, never a substituted larger one.

    Returns:
        The smaller of the public and registered source limits.

    """
    if _NATIVE_TYPE(public) is not _NATIVE_INT or public < 1:
        _fail(
            "host-C reference resource cap requires a positive native integer"
        )
    return _NATIVE_MIN(public, registered)


def _require_source_json_decoder() -> None:
    """Reject forged shared decoder methods and scan providers."""
    original_providers = (
        _SOURCE_JSON_DECODER.decode is _SOURCE_JSON_DECODE_METHOD,
        _SOURCE_JSON_DECODER.raw_decode is _SOURCE_JSON_RAW_DECODE_METHOD,
        getattr(json, _SOURCE_SCAN_MODULE_NAME) is _SOURCE_JSON_SCANNER,
        _SOURCE_JSON_SCANNER.make_scanner is _SOURCE_JSON_SCAN_FACTORY,
    )
    if not all(original_providers):
        _fail("host-C bundle fingerprint differs from source JSON decoder")


def _require_source_json_encoder(message: str) -> None:
    """Reject a replaced shared JSON encoder provider before publication."""
    providers_unchanged = (
        _SOURCE_JSON_ENCODER.encode is _SOURCE_JSON_ENCODE_METHOD,
        _SOURCE_JSON_ENCODER.iterencode is _SOURCE_JSON_ITERENCODE_METHOD,
        json.encoder.encode_basestring_ascii is _SOURCE_JSON_ASCII_ESCAPER,
        getattr(json.encoder, _SOURCE_C_FACTORY_NAME, None)
        is _SOURCE_JSON_C_FACTORY,
        getattr(json.encoder, _SOURCE_PY_FACTORY_NAME)
        is _SOURCE_JSON_PY_FACTORY,
    )
    if not all(providers_unchanged):
        _fail(message)


def _quote(text: str) -> str:
    message = "host-C JSON quote serializer disagrees with source"
    _require_source_json_encoder(message)
    try:
        # The public dumps function consults mutable JSONEncoder globals.
        # Compare against source-owned canonical text before TOML publication.
        source = _SOURCE_JSON_ENCODER(ensure_ascii=True).encode(text)
    except Exception as error:
        diagnostic = (
            f"host-C JSON quote serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(diagnostic) from error
    _require_source_json_encoder(message)
    try:
        observed = json.dumps(text, ensure_ascii=True)
    except Exception as error:
        diagnostic = (
            f"host-C JSON quote serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(diagnostic) from error
    _require_source_json_encoder(message)
    if (
        type(source) is not str
        or type(observed) is not str
        or observed != source
    ):
        _fail(message)
    return source


def _retained_json_text(payload: object) -> str:
    """Bind published JSON sidecars to the original native report values.

    Returns:
        The independently corroborated JSON text with a final newline.

    """
    message = "host-C retained JSON serializer disagrees with source"
    _require_source_json_encoder(message)
    try:
        encoder = _SOURCE_JSON_ENCODER(indent=2, sort_keys=True)
        source = encoder.encode(payload)
    except Exception as error:
        diagnostic = (
            f"host-C retained JSON serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(diagnostic) from error
    _require_source_json_encoder(message)
    try:
        observed = json.dumps(payload, indent=2, sort_keys=True)
    except Exception as error:
        diagnostic = (
            f"host-C retained JSON serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(diagnostic) from error
    _require_source_json_encoder(message)
    try:
        after = encoder.encode(payload)
    except Exception as error:
        diagnostic = (
            f"host-C retained JSON serializer failed: {type(error).__name__}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(diagnostic) from error
    _require_source_json_encoder(message)
    if (
        type(source) is not str
        or type(observed) is not str
        or type(after) is not str
        or observed != source
        or after != source
    ):
        _fail(message)
    return source + "\n"


def _commit() -> str:
    try:
        executable = shutil.which("git", path=os.defpath)
    except Exception as error:
        # Tool resolution is a host dependency; keep ordinary faults typed.
        message = "host-C reference study Git lookup failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if executable is None:
        _fail("host-C reference study requires Git")
    if (
        type(executable) is not str
        or not executable
        or "\0" in executable
        or not Path(executable).is_absolute()
    ):
        _fail("host-C reference study requires absolute Git executable")
    try:
        _ = os.fsencode(executable)
        metadata = Path(executable).lstat()
        executable_access = os.access(executable, os.X_OK)
    except Exception as error:
        message = "host-C reference study Git executable unavailable"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if (
        type(metadata) is not os.stat_result
        or not stat.S_ISREG(metadata.st_mode)
        or executable_access is not True
    ):
        _fail("host-C reference study Git executable is not an ordinary file")
    # Caller Git selectors cannot redirect a source provenance lookup.
    # Admit native keys before calling methods on externally supplied names.
    try:
        clean_env: dict[str, str] = {}
        for name, value in os.environ.items():
            if type(name) is not str or type(value) is not str:
                _fail(
                    "host-C reference study Git environment requires "
                    "native strings"
                )
            if not name.startswith("GIT_"):
                clean_env[name] = value
    except _SOURCE_REFERENCE_STUDY_ERROR:
        raise
    except Exception as error:
        message = "host-C reference study Git environment unavailable"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    command = [executable, "rev-parse", "HEAD"]
    # Bind the completed process to the exact list passed to the Git child.
    # Equivalent copied argv cannot authenticate which invocation returned.
    prepared = command.copy()
    try:
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            prepared,
            cwd=_ROOT,
            stdin=sp.DEVNULL,
            env=clean_env,
            shell=False,
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except Exception as error:
        message = "host reference study cannot identify source commit"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if (
        type(completed) is not sp.CompletedProcess
        or type(completed.returncode) is not int
        or completed.returncode != 0
    ):
        _fail("host reference study has invalid source commit exit status")
    if (
        type(completed.args) is not list
        or completed.args is not prepared
        or any(type(argument) is not str for argument in completed.args)
        or completed.args != command
        or type(completed.stderr) is not str
        or completed.stderr != ""
    ):
        _fail("host reference study has invalid Git completion receipt")
    output = completed.stdout
    if type(output) is not str:
        _fail("host reference study has invalid source commit output")
    if (
        len(output) != _SOURCE_GIT_HASH_WIDTH + 1
        or not output.endswith("\n")
        or not set(output[:-1]) <= analyze.SHA256_ALPHABET
    ):
        _fail("host reference study has invalid source commit")
    return output[:-1]


def _raw_csv(observation: dict[str, Any]) -> bytes:
    row = observation
    case = row["case"]
    values: dict[str, str] = {
        "schema_version": "1",
        "algorithm": row["algorithm"],
        "family": case["family"],
        "version": str(case["version"]),
        "difficulty": str(case["difficulty"]),
        "seed": str(case["seed"]),
        "workload_sha256": case["workload_sha256"],
        "trial": str(row["trial"]),
        "outcome": row["outcome"],
        "verifier": row["verifier"],
        "verifier_verdict": row["verifier_verdict"],
    }
    values.update({key: str(value) for key, value in row["metrics"].items()})
    output = StringIO(newline="")
    writer = csv.writer(output, lineterminator="\n")
    _ = writer.writerow(raw_samples.HEADER)
    _ = writer.writerow([values.get(key, "") for key in raw_samples.HEADER])
    raw = output.getvalue().encode("utf-8")
    _ = raw_samples.check_rows(raw, [observation], "new host-C raw sample")
    return raw


@dataclass(frozen=True, slots=True)
class StudyPlan:
    """Bounded host reference study inputs."""

    family: str
    difficulties: tuple[int, ...]
    seed: int
    trials: int


_SOURCE_STUDY_PLAN_TYPE = StudyPlan


@dataclass(frozen=True, slots=True)
class _Env:
    root: Path
    plan: StudyPlan
    commit: str
    host: str
    toolchain: str
    prefix: str
    failures: dict[str, str] = field(default_factory=dict)


@dataclass(frozen=True, slots=True)
class _ManifestMeta:
    env: _Env
    fingerprint: str
    raw_sha256: str


def _manifest(row: dict[str, Any], meta: _ManifestMeta) -> str:
    commit = meta.env.commit
    host = meta.env.host
    profile_fingerprint = meta.fingerprint
    raw_sha256 = meta.raw_sha256
    output_root = meta.env.prefix
    case = row["case"]
    outcome = evidence.RUN_OUTCOMES[row["outcome"]]
    lines = [
        "schema_version = 1",
        "",
        "[experiment]",
        f"id = {_quote(row["algorithm"])}",
        'record_kind = "run"',
        'method_class = "benchmarking"',
        f"seed = {case["seed"]}",
        "",
        "[challenge]",
        f"family = {_quote(case["family"])}",
        f"difficulty = {case["difficulty"]}",
        f"target_profile = {_quote(_SOURCE_PROFILE)}",
        f"target_profile_fingerprint = {_quote(profile_fingerprint)}",
        "",
        "[budget]",
        f"seconds = {_SOURCE_BUDGET_SECONDS}",
        f"memory_mib = {_SOURCE_BUDGET_MEMORY_MIB}",
        "",
        "[verification]",
        "required = true",
        f"oracle = {_quote(_SOURCE_VERIFIER)}",
        "",
        "[provenance]",
        'implementation = "benchmarks/arena/reference_study.py"',
        'configuration = "benchmarks/arena/README.md"',
        f"output = {_quote(output_root)}",
        "",
        "[run]",
        f"commit = {_quote(commit)}",
        f"workload_sha256 = {_quote(case["workload_sha256"])}",
        f"host = {_quote(host)}",
        'accelerator = "none"',
        f"toolchain = {_quote(meta.env.toolchain)}",
        f"outcome = {_quote(outcome)}",
        f"raw_output = {_quote(row["raw_sample"])}",
        "",
        "[arena_trial]",
        "schema_version = 1",
        f"trial = {row["trial"]}",
        f"raw_sha256 = {_quote(raw_sha256)}",
        "",
    ]
    text = "\n".join(lines)
    _ = experiment_manifest.parse_manifest(text)
    return text


def _read_source_bundle_json(manifest: bytes) -> tuple[object, object]:
    # Ruff does not resolve the captured exception class alias.
    # ruff: ignore[docstring-extraneous-exception]
    """Compare native JSON decode providers before returning either receipt.

    Returns:
        Public and source parser receipts for later identity comparison.

    Raises:
        ReferenceStudyError: The JSON source decoder cannot be corroborated.

    """
    _require_source_json_decoder()
    try:
        reported = json.loads(manifest)
    except Exception as error:
        message = "host-C bundle manifest source JSON is invalid"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    _require_source_json_decoder()
    try:
        source = _SOURCE_JSON_DECODER().decode(manifest.decode("utf-8"))
    except Exception as error:
        message = "host-C bundle manifest source JSON is invalid"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    _require_source_json_decoder()
    return reported, source


def _bundle_profile_fingerprint(document: object) -> str:
    """Admit only a canonical native profile digest from parsed JSON.

    Returns:
        Canonical profile fingerprint.

    """
    if type(document) is not dict or any(
        type(key) is not str for key in document
    ):
        _fail("host-C bundle manifest has nonnative identity fields")
    identity = document.get("identity")
    if type(identity) is not dict or any(
        type(key) is not str for key in identity
    ):
        _fail("host-C bundle manifest has nonnative identity fields")
    value = identity.get("target_profile_fingerprint")
    prefix = target_profile.PROFILE_FINGERPRINT_PREFIX
    if (
        type(value) is not str
        or not value.startswith(prefix)
        or len(value) != len(prefix) + analyze.SHA256_HEX_LENGTH
        or not set(value[len(prefix) :]) <= analyze.SHA256_ALPHABET
    ):
        _fail("host-C bundle manifest has invalid profile fingerprint")
    return value


def _profile_fingerprint_from_bundle_manifest(manifest: object) -> str:
    """Admit one native digest that matches the generated manifest's bytes.

    Returns:
        The corroborated native profile digest string.

    """
    if type(manifest) is not bytes:
        _fail("host-C bundle manifest must contain native JSON bytes")
    reported, source = _read_source_bundle_json(manifest)

    reported_value = _bundle_profile_fingerprint(reported)
    if reported_value != _bundle_profile_fingerprint(source):
        _fail("host-C bundle fingerprint differs from source JSON")
    return reported_value


def _generate_bundle(
    root: Path,
    family: str,
    nodes: int,
    *,
    seed: int,
) -> tuple[dict[str, Any], str]:
    identity = generate.ChallengeIdentity(
        family=family,
        version=1,
        seed=seed,
        profile=_SOURCE_PROFILE,
        nodes=nodes,
    )
    generated = generate.generate(identity)
    fingerprint = _profile_fingerprint_from_bundle_manifest(generated.manifest)
    directory = f"bundles/{family}/v1/seed-{seed}/nodes-{nodes}"
    output = root / directory
    output.mkdir(parents=True)
    _write_retained_bytes(output / "program.c", generated.source)
    _write_retained_bytes(output / "oracle.bin", generated.oracle)
    _write_retained_bytes(output / "manifest.json", generated.manifest)
    case = {
        "family": family,
        "version": 1,
        "difficulty": nodes,
        "seed": seed,
        "workload_sha256": _checked_sha256(generated.source),
    }
    return case, fingerprint


def _successful(
    root: Path,
    identity: generate.ChallengeIdentity,
    name: str,
    *,
    mode: str,
) -> tuple[dict[str, int], dict[str, str]]:
    cap = _source_cap(MAX_ARTIFACT_BYTES, _SOURCE_MAX_ARTIFACT_BYTES)
    measured = host_c_oracle.measure_reference(identity, mode)
    if type(measured) is not host_c_oracle.ReferenceMeasurement:
        _fail("host-C measurement receipt requires native result")
    if (
        type(measured.elapsed_ns) is not int
        or not 0 < measured.elapsed_ns <= _SOURCE_BUDGET_SECONDS * 1_000_000_000
        or type(measured.peak_rss_bytes) is not int
        or not 0
        < measured.peak_rss_bytes
        <= _SOURCE_BUDGET_MEMORY_MIB * 1_048_576
        or type(measured.executable) is not bytes
        or not 0 < len(measured.executable) <= cap
    ):
        _fail("host-C measurement receipt requires bounded native values")
    path = f"candidates/{name}"
    _write_retained_bytes(root / path, measured.executable)
    return (
        {
            "elapsed_ns": measured.elapsed_ns,
            "artifact_bytes": len(measured.executable),
            "peak_rss_bytes": measured.peak_rss_bytes,
        },
        {
            "path": f"{root.relative_to(_ROOT).as_posix()}/{path}",
            "sha256": _checked_sha256(measured.executable),
        },
    )


def _failure_diagnostic(error: host_c_oracle.HostOracleError) -> str:
    # Even an exact native exception may wrap a hostile argument, while a
    # subclass can override __str__ and hide a failed trial entirely.
    raw = ""
    if type(error) is host_c_oracle.HostOracleError:
        arguments = error.args
        if len(arguments) == 1 and type(arguments[0]) is str:
            raw = arguments[0]
    ascii_message = "".join(
        character
        if _SOURCE_ASCII_LOW <= character <= _SOURCE_ASCII_HIGH
        else "?"
        for character in raw
    )[:_SOURCE_MAX_FAILURE_DIAGNOSTIC_BYTES]
    return ascii_message or "host-C reference failed without diagnostic"


def _measure(
    root: Path,
    case: dict[str, Any],
    *,
    trial: int,
    arm: tuple[str, str],
) -> tuple[dict[str, Any], dict[str, str], str | None]:
    algorithm, mode = arm
    name = f"{algorithm}-nodes-{case["difficulty"]}-trial-{trial}"
    identity = generate.ChallengeIdentity(
        case["family"],
        case["version"],
        case["seed"],
        _SOURCE_PROFILE,
        case["difficulty"],
    )
    started = time.perf_counter_ns()
    diagnostic: str | None = None
    try:
        metrics, artifact = _successful(root, identity, name, mode=mode)
    except host_c_oracle.HostOracleError as error:
        diagnostic = _failure_diagnostic(error)
        outcome = _SOURCE_FAILED_OUTCOME
        metrics, artifact = (
            {"elapsed_ns": time.perf_counter_ns() - started},
            {},
        )
    else:
        outcome = analyze.VERIFIED
    prefix = root.relative_to(_ROOT).as_posix()
    return (
        {
            "algorithm": algorithm,
            "case": case.copy(),
            "trial": trial,
            "outcome": outcome,
            "verifier": _SOURCE_VERIFIER,
            "verifier_verdict": (
                analyze.ACCEPTED
                if outcome == analyze.VERIFIED
                else analyze.NOT_RUN
            ),
            "experiment_manifest": f"{prefix}/runs/{name}.toml",
            "raw_sample": f"{prefix}/raw/{name}.csv",
            "metrics": metrics,
        },
        artifact,
        diagnostic,
    )


def _write_attempt(
    environment: _Env,
    bundle: tuple[dict[str, Any], str],
    *,
    trial: int,
    arm: tuple[str, str],
) -> tuple[dict[str, Any], dict[str, str]]:
    case, fingerprint = bundle
    row, artifact, diagnostic = _measure(
        environment.root,
        case,
        trial=trial,
        arm=arm,
    )
    if diagnostic is not None:
        environment.failures[row["experiment_manifest"]] = diagnostic
    raw = _raw_csv(row)
    _write_retained_bytes(_ROOT / row["raw_sample"], raw)
    metadata = _ManifestMeta(environment, fingerprint, _checked_sha256(raw))
    _write_retained_text(
        _ROOT / row["experiment_manifest"], _manifest(row, metadata)
    )
    return row, artifact


def _write_case(
    environment: _Env,
    nodes: int,
) -> tuple[list[dict[str, Any]], dict[str, dict[str, str]]]:
    case, fingerprint = _generate_bundle(
        environment.root,
        environment.plan.family,
        nodes,
        seed=environment.plan.seed,
    )
    rows: list[dict[str, Any]] = []
    artifacts: dict[str, dict[str, str]] = {}
    for trial in range(environment.plan.trials):
        for arm in _SOURCE_ALGORITHMS:
            row, artifact = _write_attempt(
                environment,
                (case, fingerprint),
                trial=trial,
                arm=arm,
            )
            rows.append(row)
            if artifact:
                artifacts[row["experiment_manifest"]] = artifact
    return rows, artifacts


def _document(
    environment: _Env,
    observations: list[dict[str, Any]],
) -> dict[str, Any]:
    plan = environment.plan
    return {
        "schema_version": 1,
        "study": {
            "id": f"host-C-reference-{plan.family}-seed-{plan.seed}",
            "question": "Does Clang O2 reduce time or code size vs O0?",
            "hypothesis": "O2 improves verified time/size frontier on C.",
            "baseline": _SOURCE_BASELINE,
            "rejection_observation": (
                "O2 is dominated by O0 at all difficulties."
            ),
            "stage": "host-c-reference-not-malbolge",
            "target_profile": _SOURCE_PROFILE,
            "host": environment.host,
            "toolchain": environment.toolchain,
            "budget": {
                "time_ns": _SOURCE_BUDGET_SECONDS * 1_000_000_000,
                "memory_bytes": _SOURCE_BUDGET_MEMORY_MIB * 1_048_576,
            },
            "objectives": ["elapsed_ns", "artifact_bytes", "peak_rss_bytes"],
        },
        "observations": observations,
    }


def _verify_report(environment: _Env, document: dict[str, Any]) -> None:
    admitted = analyze.parse_document(_retained_json_text(document))
    _ = analyze.analyze(admitted)
    _ = evidence.validate_links(
        admitted,
        _ROOT,
        policy=evidence.EvidencePolicy(
            require_trial_run_identity=True,
            require_budget_agreement=True,
            challenge_root=f"{environment.prefix}/bundles",
        ),
    )


MAX_ARTIFACT_BYTES = 8 * 1024 * 1024
_SOURCE_MAX_ARTIFACT_BYTES = MAX_ARTIFACT_BYTES


def _check_artifact_metadata(
    row: dict[str, Any],
    entry: dict[str, str],
) -> None:
    manifest = row["experiment_manifest"]
    if "/runs/" not in manifest:
        _fail("host-C artifact requires a run manifest path")
    prefix, filename = manifest.rsplit("/runs/", maxsplit=1)
    expected = f"{prefix}/candidates/{filename.removesuffix(".toml")}"
    if entry.get("path") != expected:
        _fail("host-C artifact path differs from its originating trial")
    if not isinstance(entry.get("sha256"), str):
        _fail("host-C artifact missing SHA-256 identity")
    if not set(entry["sha256"]) <= analyze.SHA256_ALPHABET:
        _fail("host-C artifact has noncanonical digest")
    if len(entry["sha256"]) != analyze.SHA256_HEX_LENGTH:
        _fail("host-C artifact has noncanonical digest")


def _native_error_detail(error: Exception) -> str | None:
    """Return only a directly held native error string, never custom __str__.

    Returns:
        Plain native diagnostic text or None for untrusted error payloads.

    """
    if type(error) in (
        _SOURCE_REFERENCE_STUDY_ERROR,
        generate.ChallengeError,
        analyze.ArenaError,
        evidence.EvidenceError,
        OSError,
        report_output.ReportOutputError,
    ):
        arguments = error.args
        if len(arguments) == 1 and type(arguments[0]) is str:
            return arguments[0]
    return None


def _checked_sha256(raw: bytes) -> str:
    """Verify source, executable, and raw hashes against native byte inputs.

    The source hash provider alone cannot attest identity via an equal-looking
    string or a forged constant result. This verifies its native completion
    against a separate stdlib entrypoint, not the provenance of the bytes.

    Returns:
        The native digest string corroborated against the input bytes.

    """
    if type(raw) is not bytes:
        _fail("host-C reference SHA-256 requires exact native binary bytes")
    try:
        reported = sha256(raw).hexdigest()
        # A replaced hashlib.sha256 may alias the first provider exactly.
        reference = hashlib.new("sha256", raw).hexdigest()
        source_bound = _NATIVE_SHA256(raw).hexdigest()
    except Exception as error:
        message = "host-C reference SHA-256 dependency failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if (
        type(reported) is not str
        or type(reference) is not str
        or type(source_bound) is not str
        or len(reported) != analyze.SHA256_HEX_LENGTH
        or len(reference) != analyze.SHA256_HEX_LENGTH
        or len(source_bound) != analyze.SHA256_HEX_LENGTH
        or reported != source_bound
        or reference != source_bound
    ):
        _fail("host-C reference SHA-256 receipt differs from source bytes")
    return reported


def _checked_artifact(
    row: dict[str, Any],
    entry: dict[str, str],
) -> None:
    _check_artifact_metadata(row, entry)
    cap = _source_cap(MAX_ARTIFACT_BYTES, _SOURCE_MAX_ARTIFACT_BYTES)
    try:
        actual = evidence.read_bounded_regular(
            _ROOT,
            entry["path"],
            limit=cap,
        )
    except Exception as error:
        # The bounded evidence reader is a dependency; unexpected ordinary
        # faults must remain typed and must not format custom exceptions.
        message = "host-C retained artifact cannot be admitted"
        if (detail := _native_error_detail(error)) is not None:
            message += f": {detail}"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if type(actual) is not bytes or len(actual) > cap:
        _fail("host-C retained artifact requires exact bounded bytes")
    if _checked_sha256(actual) != entry["sha256"]:
        _fail("host-C retained executable differs from its SHA-256 claim")
    if len(actual) != row["metrics"]["artifact_bytes"]:
        _fail("host-C retained executable size differs from study metric")


def _retained_trial_rows(document: object) -> list[dict[str, Any]]:
    """Admit exact row shapes before any retained evidence selection.

    Returns:
        Trial records with native outcome and manifest identity fields.

    """
    if type(document) is not dict or any(
        type(key) is not str for key in document
    ):
        _fail("host-C retained checks require a native study map")
    rows = document.get("observations")
    if type(rows) is not list:
        _fail("host-C retained checks require a trial observation list")
    for row in rows:
        if type(row) is not dict or any(type(key) is not str for key in row):
            _fail("host-C retained checks require native trial rows")
        outcome = row.get("outcome")
        if type(outcome) is not str or outcome not in {
            analyze.VERIFIED,
            _SOURCE_FAILED_OUTCOME,
        }:
            _fail("host-C reference contains a non-runner outcome")
        manifest = row.get("experiment_manifest")
        if type(manifest) is not str or not manifest:
            _fail("host-C retained checks require a trial manifest identity")
    return rows


def _admit_retained_sidecars(sidecars: object, *, kind: str) -> None:
    """Reject foreign metadata containers before key-set comparisons."""
    if type(sidecars) is not dict or any(
        type(key) is not str for key in sidecars
    ):
        _fail(f"host-C retained {kind} requires a native metadata map")


def check_retained_artifacts(
    document: dict[str, Any],
    artifacts: dict[str, dict[str, str]],
) -> int:
    """Check successful binaries against reported size, path and SHA-256.

    Returns:
        Number of verified native host-C reference binaries checked.

    """
    rows = _retained_trial_rows(document)
    _admit_retained_sidecars(artifacts, kind="artifacts")
    if any(
        type(entry) is not dict
        or any(type(key) is not str for key in entry)
        or any(type(value) is not str for value in entry.values())
        for entry in artifacts.values()
    ):
        _fail("host-C retained artifacts require native metadata entries")
    verified: dict[str, dict[str, Any]] = {}
    for row in rows:
        if row["outcome"] != analyze.VERIFIED:
            continue
        manifest = row["experiment_manifest"]
        if manifest in verified:
            _fail("host-C duplicate verified experiment manifest")
        verified[manifest] = row
    if set(artifacts) != set(verified):
        _fail("host-C artifact map must match exactly the successful trials")
    for row in verified.values():
        metrics = row.get("metrics")
        if (
            type(metrics) is not dict
            or any(type(key) is not str for key in metrics)
            or type(metrics.get("artifact_bytes")) is not int
            or metrics["artifact_bytes"] < 1
        ):
            _fail("host-C verified artifacts require native size metrics")
    for manifest, row in sorted(verified.items()):
        _checked_artifact(row, artifacts[manifest])
    return len(verified)


MAX_FAILURE_DIAGNOSTIC_BYTES = 256
_SOURCE_MAX_FAILURE_DIAGNOSTIC_BYTES = MAX_FAILURE_DIAGNOSTIC_BYTES


def check_retained_failures(
    document: dict[str, Any],
    failures: dict[str, str],
) -> int:
    """Bind bounded diagnostics to every real host-C failed trial.

    Returns:
        Number of failed trial diagnostics checked.

    """
    rows = _retained_trial_rows(document)
    _admit_retained_sidecars(failures, kind="failures")
    expected: set[str] = set()
    for row in rows:
        if row["outcome"] != _SOURCE_FAILED_OUTCOME:
            continue
        manifest = row["experiment_manifest"]
        if manifest in expected:
            _fail("host-C duplicate failed experiment manifest")
        expected.add(manifest)
    if set(failures) != expected:
        _fail("host-C failure diagnostics must match failed trial identities")
    cap = _source_cap(
        MAX_FAILURE_DIAGNOSTIC_BYTES, _SOURCE_MAX_FAILURE_DIAGNOSTIC_BYTES
    )
    if any(
        type(message) is not str
        or not 1 <= len(message) <= cap
        or any(
            not _SOURCE_ASCII_LOW <= character <= _SOURCE_ASCII_HIGH
            for character in message
        )
        for message in failures.values()
    ):
        _fail("host-C failure diagnostics must be bounded printable ASCII")
    return len(failures)


def _retained_write_failure(path: Path, error: Exception) -> Never:
    """Preserve failed host writes without foreign exception formatting."""
    message = f"host-C retained {path.name} write failed"
    if (detail := _native_error_detail(error)) is not None:
        safe = "".join(
            char if _SOURCE_ASCII_LOW <= char <= _SOURCE_ASCII_HIGH else "?"
            for char in detail[:_SOURCE_MAX_FAILURE_DIAGNOSTIC_BYTES]
        )
        if safe:
            message += f": {safe}"
    raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error


def _confirm_retained_bytes(path: Path, expected: bytes) -> None:
    """Read back the exact physical bytes before crediting a retained write.

    A native full-length write count only acknowledges the host writer. It
    cannot prove that the named file exists or contains the claimed payload.
    This is a bounded local observation, not a durable fsync or atomic-snapshot
    guarantee.
    """
    if (
        type(expected) is not bytes
        or not 0 < len(expected) <= evidence.MAX_EVIDENCE_BYTES
    ):
        _fail(f"host-C retained {path.name} requires bounded exact bytes")
    try:
        actual = evidence.read_bounded_regular(
            path.parent, path.name, limit=evidence.MAX_EVIDENCE_BYTES
        )
    except Exception as error:
        message = f"host-C retained {path.name} cannot confirm written bytes"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if type(actual) is not bytes or actual != expected:
        _fail(f"host-C retained {path.name} written bytes differ from claim")


def _write_retained_bytes(path: Path, content: bytes) -> None:
    """Admit bounded native bytes before any retained filesystem write."""
    if (
        type(content) is not bytes
        or not 0 < len(content) <= evidence.MAX_EVIDENCE_BYTES
    ):
        _fail(f"host-C retained {path.name} requires bounded exact bytes")
    try:
        written = path.write_bytes(content)
    except Exception as error:
        _retained_write_failure(path, error)
    if type(written) is not int or written != len(content):
        _fail(f"host-C retained {path.name} has invalid write count")
    _confirm_retained_bytes(path, content)


def _write_retained_text(path: Path, content: str) -> None:
    """Admit bounded strict UTF-8 before complete retained text writes."""
    if (
        type(content) is not str
        or not content
        or len(content) > evidence.MAX_EVIDENCE_BYTES
    ):
        _fail(f"host-C retained {path.name} requires bounded UTF-8 text")
    try:
        encoded = content.encode("utf-8", errors="strict")
    except UnicodeError as error:
        message = f"host-C retained {path.name} requires strict UTF-8 text"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if len(encoded) > evidence.MAX_EVIDENCE_BYTES:
        _fail(f"host-C retained {path.name} requires bounded UTF-8 text")
    try:
        written = path.write_text(content, encoding="utf-8")
    except Exception as error:
        _retained_write_failure(path, error)
    if type(written) is not int or written != len(content):
        _fail(f"host-C retained {path.name} has invalid write count")
    _confirm_retained_bytes(path, encoded)


MAX_HOST_COMPONENT_LENGTH = 256
_SOURCE_MAX_HOST_COMPONENT_LENGTH = MAX_HOST_COMPONENT_LENGTH


def _host_identity() -> str:
    """Admit bounded native host labels before recording study provenance.

    Returns:
        The admitted host identity components joined by hyphens.

    """
    try:
        components = (platform.system(), platform.machine(), platform.node())
    except Exception as error:
        message = "host-C reference host identity lookup failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    cap = _source_cap(
        MAX_HOST_COMPONENT_LENGTH, _SOURCE_MAX_HOST_COMPONENT_LENGTH
    )
    if any(
        type(component) is not str
        or not 1 <= len(component) <= cap
        or component.strip() != component
        or any(
            not _SOURCE_ASCII_LOW <= char <= _SOURCE_ASCII_HIGH
            for char in component
        )
        for component in components
    ):
        _fail(
            "host-C reference host identity requires bounded printable "
            "components"
        )
    return "-".join(components)


def _run_study(root: Path, plan: StudyPlan, *, commit: str) -> dict[str, Any]:
    environment = _Env(
        root=root,
        plan=plan,
        commit=commit,
        host=_host_identity(),
        toolchain="repo-pinned-clang-22.1.8",
        prefix=root.relative_to(_ROOT).as_posix(),
    )
    observations: list[dict[str, Any]] = []
    artifacts: dict[str, dict[str, str]] = {}
    for nodes in plan.difficulties:
        rows, binaries = _write_case(environment, nodes)
        observations.extend(rows)
        artifacts.update(binaries)
    document = _document(environment, observations)
    _verify_report(environment, document)
    _ = check_retained_artifacts(document, artifacts)
    _ = check_retained_failures(document, environment.failures)
    _write_retained_text(
        root / "failures.json",
        _retained_json_text({
            "schema_version": 1,
            "failures": environment.failures,
        }),
    )
    _write_retained_text(
        root / "resource-controls.json",
        _retained_json_text(host_c_oracle.resource_controls_record()),
    )
    _write_retained_text(
        root / "artifacts.json", _retained_json_text(artifacts)
    )
    _write_retained_text(root / "study.json", _retained_json_text(document))
    return document


def _validate_plan_shape(plan: StudyPlan) -> None:
    if _NATIVE_TYPE(plan) is not _SOURCE_STUDY_PLAN_TYPE:
        _fail("host-C reference requires an exact StudyPlan")
    if _NATIVE_TYPE(plan.difficulties) is not _NATIVE_TUPLE or _NATIVE_ANY(
        _NATIVE_TYPE(nodes) is not _NATIVE_INT for nodes in plan.difficulties
    ):
        _fail(
            "host-C reference difficulty levels require an exact integer tuple"
        )
    if not plan.difficulties or _NATIVE_LEN(plan.difficulties) > _source_cap(
        MAX_DIFFICULTIES, _SOURCE_MAX_DIFFICULTIES
    ):
        _fail("host-C reference requires one to four difficulty levels")
    if _NATIVE_LEN(_NATIVE_SET(plan.difficulties)) != _NATIVE_LEN(
        plan.difficulties
    ):
        _fail("host-C reference difficulty levels must be distinct")
    if _NATIVE_TYPE(
        plan.trials
    ) is not _NATIVE_INT or not 1 <= plan.trials <= _source_cap(
        MAX_TRIALS, _SOURCE_MAX_TRIALS
    ):
        _fail("host-C reference trial count must be an integer between 1 and 5")


def _validate_plan(plan: StudyPlan) -> None:
    _validate_plan_shape(plan)
    for nodes in plan.difficulties:
        _ = generate.ChallengeIdentity(
            plan.family,
            1,
            plan.seed,
            _SOURCE_PROFILE,
            nodes,
        ).validate()
        if nodes > host_c_oracle.MAX_REPLAY_NODES:
            _fail("host-C reference exceeds 512-node limit")
    try:
        host_c_oracle.require_child_resource_controls()
    except host_c_oracle.HostOracleError as error:
        message = (
            "host-C reference requires enforced child limits: "
            f"{_failure_diagnostic(error)}"
        )
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    except Exception as error:
        message = "host-C reference child limits preflight failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error


_STUDY_WORKSPACE_PREFIX = "arena-host-c-study-"
# Preserve the native scan provider identity: even a real OS iterator could
# be redirected to a different empty directory by a substituted provider.
_SYSTEM_SCANDIR = os.scandir


def _admit_study_workspace(receipt: object) -> Path:
    """Reject redirected temporary roots before writing or recursive cleanup.

    The allocator is expected to create a new physical directory inside the
    admitted local root. This checks the observed path, not race-free ownership.

    Returns:
        The admitted physical study workspace path.

    """
    if type(receipt) is not str or not receipt:
        _fail("host-C reference workspace allocator returned invalid path")
    try:
        directory = Path(receipt)
        if (
            not directory.is_absolute()
            or str(directory) != receipt
            or directory.parent != _LOCAL
            or not directory.name.startswith(_STUDY_WORKSPACE_PREFIX)
            or directory.name == _STUDY_WORKSPACE_PREFIX
        ):
            _fail("host-C reference workspace allocator returned foreign path")
        metadata = directory.lstat()
    except _SOURCE_REFERENCE_STUDY_ERROR:
        raise
    except Exception as error:
        message = "host-C reference workspace allocation path unavailable"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if type(metadata) is not os.stat_result or not stat.S_ISDIR(
        metadata.st_mode
    ):
        _fail("host-C reference workspace must be a physical directory")
    try:
        # A real mkdtemp creates an empty directory. Refuse an occupied
        # same-prefix path before writing into it or treating it as ours.
        # Do not let a substituted scanner context redirect entry or swallow
        # an occupied-directory/iterator failure before writing evidence.
        entries = os.scandir(directory)
        try:
            if os.scandir is not _SYSTEM_SCANDIR:
                _fail(
                    "host-C reference workspace returned foreign scan provider"
                )
            occupied = next(entries, None) is not None
        finally:
            if entries.close() is not None:
                _fail("host-C reference workspace scan close receipt invalid")
        if occupied:
            _fail("host-C reference workspace was not newly empty")
    except _SOURCE_REFERENCE_STUDY_ERROR:
        raise
    except Exception as error:
        message = "host-C reference workspace contents unavailable"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    return directory


def run_study(plan: StudyPlan) -> tuple[Path, dict[str, Any]]:
    """Measure host-C reference behavior into ignored local evidence.

    Returns:
        Local study directory and governed, independently linked report.

    """
    _validate_plan(plan)
    # Fail the Git provenance preflight before allocating retained evidence.
    commit = _commit()
    # Only an existing physical .temp directory may contain new host-C trials.
    # This is static admission, not a cross-process filesystem race guarantee.
    try:
        local_metadata = _LOCAL.lstat()
    except Exception as error:
        message = "host-C reference workspace root is unavailable"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    if type(local_metadata) is not os.stat_result:
        _fail(
            "host-C reference workspace root returned invalid native metadata"
        )
    if not stat.S_ISDIR(local_metadata.st_mode):
        _fail("host-C reference workspace requires a physical output directory")
    try:
        directory = _admit_study_workspace(
            tempfile.mkdtemp(prefix=_STUDY_WORKSPACE_PREFIX, dir=_LOCAL)
        )
    except Exception as error:
        message = "host-C reference workspace allocation failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    try:
        for child in ("raw", "runs", "candidates"):
            (directory / child).mkdir()
    except Exception as error:
        # Only remove our newly allocated, not-yet-measured study directory.
        # Preserve the original failure if cleanup also fails.
        try:
            shutil.rmtree(directory)
        except Exception as cleanup_error:
            note = "host-C workspace cleanup also failed"
            if type(cleanup_error) in (OSError, ValueError, RuntimeError):
                arguments = cleanup_error.args
                if len(arguments) == 1 and type(arguments[0]) is str:
                    note += f": {arguments[0]}"
            # Bypass foreign primary-exception add_note overrides.
            BaseException.add_note(error, note)
        message = "host-C reference workspace setup failed"
        raise _SOURCE_REFERENCE_STUDY_ERROR(message) from error
    return directory, _run_study(directory, plan, commit=commit)


def main() -> int:
    """Capture host-C measurements without asserting Malbolge performance.

    Returns:
        Zero after validated local evidence or two on failure.

    """
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("family")
    parser.add_argument("--difficulties", type=int, nargs="+", default=[8, 32])
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--trials", type=int, default=2)
    args = parser.parse_args()
    try:
        path, document = run_study(
            StudyPlan(
                args.family,
                tuple(args.difficulties),
                args.seed,
                args.trials,
            )
        )
    except Exception as error:
        # A dependency may raise an unexpected ordinary exception. Never
        # leak its traceback or invoke a foreign formatter at this CLI gate.
        detail = _native_error_detail(error) or "error details unavailable"
        parser.exit(2, f"host-C reference study: {detail}\n")
    try:
        report_output.publish(
            {
                "study": (path / "study.json").relative_to(_ROOT).as_posix(),
                "observations": len(document["observations"]),
                "scope": (
                    "real host-C reference only; not Malbolge compiler results"
                ),
            },
            sys.stdout,
        )
    except Exception as error:
        # The publisher is a dependency and can fail beyond its declared type.
        # Partial stdout cannot be rolled back, but success must not be claimed.
        detail = _native_error_detail(error) or "error details unavailable"
        parser.exit(2, f"host-C reference study: {detail}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
