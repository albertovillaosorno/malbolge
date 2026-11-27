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
#   - Synthetic retained raw CSV admission regressions for arena studies.
# - Must-Not:
#   - Mistake synthetic CSV fixtures for independently verified performance.
# - Allows:
#   - Inputs: synthetic study records and test-local CSV files.
#   - Outputs: assertions about source-byte and trial/metric identity checks.
#   - Side effects: bounded test-local CSV files.
# - Split-When:
#   - A second versioned raw format requires an independent test suite.
# - Merge-When:
#   - The benchmark protocol validator owns arena raw evidence admission.
# - Summary:
#   - Rejects measurement drift and incomplete or extraneous raw CSV rows.
# - Description:
#   - Verifies byte-exact source identity, not semantic verifier outcomes.
# - Usage:
#   - `python -B -m pytest benchmarks/arena/tests/test_raw_samples.py`.
# - Defaults:
#   - Every declared record must match one and only one retained raw row.
#

"""Synthetic-only checks of canonical arena raw measurements."""

# Tests intentionally assert on failure behavior.

from __future__ import annotations

import copy
import csv
from hashlib import sha256
from io import StringIO
import json
import sys
from types import SimpleNamespace
from typing import Any
from typing import Self
from typing import TYPE_CHECKING
from typing import cast

import pytest

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import raw_samples
from benchmarks.arena import trial_runs
from benchmarks.arena.tests.test_evidence import sample_study

if TYPE_CHECKING:
    from collections.abc import Iterator
    from pathlib import Path

ROOT_LABEL = "evidence/baseline.csv"
RAW_HASH_FIELD = "raw_file_sha256"
NO_AUTHENTICATION = "no provenance authentication"
NO_RAW_DIGEST = "no content digest verification"
CSV_HEADER_ERROR = "CSV header"
NO_VERIFIER_REPLAY = "no verifier replay"
REPETITION_DIAGNOSTIC = "repetition"
INVALID_RAW_ROW = r"raw|evidence"
MISSING = "missing"
DUPLICATE = "duplicate"
EXTRA = "extra"
COLUMN = "column"
UTF8 = "utf8"
NUL = "nul"
QUOTE = "unterminated-quote"
EMPTY = "empty"
OVERSIZED = "oversized"
ALGORITHM_COUNT = 2
ROW_MISMATCH = "raw CSV trial/metric rows differ"
CSV_FIRST_EXCESS_ROW = 3
ENERGY_METRIC = "energy_uj"
BASELINE_NAME = "baseline"
MISSING_ENERGY = "missing"
WRONG_ENERGY = "wrong"
NEGATIVE_ENERGY = "negative"


def _render(records: list[dict[str, Any]]) -> bytes:
    """Build fixture CSV independently of the production row encoder.

    Returns:
        A canonical encoded version-one CSV for the supplied trial records.

    """
    output = StringIO(newline="")
    writer = csv.writer(output, lineterminator="\n")
    _ = writer.writerow(raw_samples.HEADER)
    for record in records:
        case = record["case"]
        fields = {
            "schema_version": "1",
            "algorithm": record["algorithm"],
            "family": case["family"],
            "version": str(case["version"]),
            "difficulty": str(case["difficulty"]),
            "seed": str(case["seed"]),
            "workload_sha256": case["workload_sha256"],
            "trial": str(record["trial"]),
            "outcome": record["outcome"],
            "verifier": record["verifier"],
            "verifier_verdict": record["verifier_verdict"],
            **{key: str(value) for key, value in record["metrics"].items()},
        }
        _ = writer.writerow([fields.get(key, "") for key in raw_samples.HEADER])
    return output.getvalue().encode("utf-8")


def _setup(root: Path) -> dict[str, Any]:
    doc = sample_study(root)
    for record in doc["observations"]:
        path = root / record["raw_sample"]
        _ = path.write_bytes(_render([record]))
    return doc


def _check(doc: dict[str, Any], root: Path) -> dict[str, Any]:
    admitted = analyze.parse_document(json.dumps(doc))
    return evidence.validate_links(
        admitted,
        root,
        policy=evidence.EvidencePolicy(require_raw_rows=True),
    )


def test_exact_raw_matches_with_durable_content_digests(tmp_path: Path) -> None:
    """Return the bytes inspected for every path, without semantic claims."""
    doc = _setup(tmp_path)
    preflight = _check(doc, tmp_path)
    assert preflight["raw_rows_matched"] == ALGORITHM_COUNT
    assert preflight["raw_file_sha256"] == {
        row["raw_sample"]: sha256(_render([row])).hexdigest()
        for row in doc["observations"]
    }
    assert NO_AUTHENTICATION in preflight["scope"]


class _ForeignRawHashText(str):
    """A custom hash string can forge comparisons against its native source."""

    def __eq__(self, other: object) -> bool:
        del other
        return True


class _UnsafeRawHashError(Exception):
    """Foreign hashing exceptions cannot control evidence error rendering."""

    def __str__(self) -> str:
        raise AssertionError("raw hashing dependency diagnostic hook invoked")


@pytest.mark.parametrize(
    "receipt",
    ["forged", "foreign-text", "nontext", "short", "uppercase", "raised"],
)
def test_exact_raw_rows_reject_unverified_hash_provider_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: str,
) -> None:
    """A matching CSV cannot publish a forged or untyped content fingerprint."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    expected = sha256(raw).hexdigest()
    fault = _UnsafeRawHashError("opaque raw hashing failure")

    class ForgedHash:
        def hexdigest(self) -> object:
            if receipt == "raised":
                raise fault
            return {
                "forged": "0" * 64,
                "foreign-text": _ForeignRawHashText(expected),
                "nontext": 0,
                "short": "1",
                "uppercase": expected.upper(),
            }[receipt]

    monkeypatch.setattr(raw_samples, "sha256", lambda _data: ForgedHash())
    with pytest.raises(raw_samples.RawSampleError, match="SHA-256") as caught:
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)
    if receipt == "raised":
        assert caught.value.__cause__ is fault


def test_raw_digest_rejects_jointly_substituted_sha256_providers(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Equal receipts from a substituted provider cannot attest bytes."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    forged = "0" * analyze.SHA256_HEX_LENGTH
    assert forged != sha256(raw).hexdigest()

    class ForgedHash:
        def hexdigest(self) -> str:
            return forged

    def replaced(_raw: bytes) -> ForgedHash:
        return ForgedHash()

    monkeypatch.setattr(raw_samples, "sha256", replaced)
    monkeypatch.setattr(raw_samples.hashlib, "sha256", replaced)
    with pytest.raises(
        raw_samples.RawSampleError, match="SHA-256 receipt differs"
    ):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_digest_rejects_jointly_forged_constructor_receipts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Two agreeing replaced constructors cannot publish a foreign raw hash."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    false_digest = "0" * analyze.SHA256_HEX_LENGTH
    assert false_digest != sha256(raw).hexdigest()

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    monkeypatch.setattr(raw_samples, "sha256", lambda _raw: ForgedHash())
    monkeypatch.setattr(
        raw_samples,
        "hashlib",
        SimpleNamespace(new=lambda _algorithm, _raw: ForgedHash()),
    )
    with pytest.raises(
        raw_samples.RawSampleError, match="SHA-256 receipt differs"
    ):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_admission_never_hashes_different_bytes_than_decoded_csv(
    tmp_path: Path,
) -> None:
    """Bytes subclasses cannot substitute rows and retain false digests."""
    observation = sample_study(tmp_path)["observations"][0]
    authentic_csv = _render([observation]).decode("utf-8")

    class SpoofedRawBytes(bytes):
        """Return authentic CSV text for unrelated raw bytes."""

        def decode(
            self, encoding: str = "utf-8", errors: str = "strict"
        ) -> str:
            del encoding, errors
            return authentic_csv

    forged = SpoofedRawBytes(b"not valid arena CSV")
    with pytest.raises(raw_samples.RawSampleError, match="exact bytes"):
        raw_samples.check_rows(forged, [observation], ROOT_LABEL)


@pytest.mark.parametrize(
    "foreign",
    ["header,row", bytearray(b"header,row"), memoryview(b"header,row"), None],
)
def test_raw_admission_rejects_foreign_input_as_typed_failure(
    foreign: object,
) -> None:
    """Direct reader cannot leak stream type errors on non-byte evidence."""
    with pytest.raises(raw_samples.RawSampleError, match="exact bytes"):
        raw_samples.check_rows(cast("bytes", foreign), [], ROOT_LABEL)


class _RawSpoofList(list[dict[str, Any]]):
    """Caller-controlled row-array length must not reach CSV parsing."""

    def __len__(self) -> int:
        """Reject if invoked before admission.

        Returns:
            No length: the caller-owned method must never run.

        """
        message = "caller-owned row-array size executed"
        raise AssertionError(message)


class _RawSpoofMap(dict[str, Any]):
    """Caller-controlled row accessor must not reach CSV matching."""

    def __getitem__(self, key: str) -> Any:
        """Reject if invoked before admission.

        Returns:
            No row data: the caller-owned method must never run.

        """
        del key
        message = "caller-owned raw row accessor executed"
        raise AssertionError(message)


@pytest.mark.parametrize(
    "kind",
    [
        "empty",
        "none",
        "tuple",
        "row_none",
        "row_map",
        "case_map",
        "metrics_map",
        "list_spoof",
    ],
)
def test_direct_raw_checker_rejects_non_native_or_empty_observation_rows(
    tmp_path: Path,
    kind: str,
) -> None:
    """A CSV header without admitted trials cannot receive a match hash."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([] if kind == "empty" else [record])
    rows: object = [record]
    if kind == "empty":
        rows = []
    elif kind == "none":
        rows = None
    elif kind == "tuple":
        rows = (record,)
    elif kind == "row_none":
        rows = [None]
    elif kind == "row_map":
        rows = [_RawSpoofMap(record)]
    elif kind == "case_map":
        rows = [{**record, "case": _RawSpoofMap(record["case"])}]
    elif kind == "metrics_map":
        rows = [{**record, "metrics": _RawSpoofMap(record["metrics"])}]
    elif kind == "list_spoof":
        rows = _RawSpoofList([record])
    with pytest.raises(
        raw_samples.RawSampleError, match="native nonempty observation"
    ):
        _ = raw_samples.check_rows(
            raw, cast("list[dict[str, Any]]", rows), ROOT_LABEL
        )


@pytest.mark.parametrize(
    "variant", ["identical", "conflicting-metrics", "conflicting-workload"]
)
def test_direct_raw_checker_rejects_duplicate_reported_trial_identities(
    tmp_path: Path,
    variant: str,
) -> None:
    """A duplicated consistent raw row is not an independent trial."""
    first = sample_study(tmp_path)["observations"][0]
    repeated = copy.deepcopy(first)
    if variant == "conflicting-metrics":
        repeated["metrics"]["elapsed_ns"] += 1
    elif variant == "conflicting-workload":
        repeated["case"]["workload_sha256"] = "a" * 64
    rows = [first, repeated]
    raw = _render(rows)
    with pytest.raises(
        raw_samples.RawSampleError, match="duplicate reported trial"
    ):
        raw_samples.check_rows(raw, rows, ROOT_LABEL)


@pytest.mark.parametrize(
    "variant",
    [
        "negative-elapsed",
        "zero-difficulty",
        "invalid-workload-digest",
        "contradictory-verdict",
        "self-verifier",
        "noncanonical-raw-path",
        "unknown-outcome",
    ],
)
def test_direct_raw_checker_rejects_self_consistent_invalid_trial_claims(
    tmp_path: Path,
    variant: str,
) -> None:
    """Matching bytes alone cannot certify a malformed reported trial."""
    row = sample_study(tmp_path)["observations"][0]
    if variant == "negative-elapsed":
        row["metrics"]["elapsed_ns"] = -1
    elif variant == "zero-difficulty":
        row["case"]["difficulty"] = 0
    elif variant == "invalid-workload-digest":
        row["case"]["workload_sha256"] = "not-a-digest"
    elif variant == "contradictory-verdict":
        row["verifier_verdict"] = analyze.REJECTED
    elif variant == "self-verifier":
        row["verifier"] = row["algorithm"]
    elif variant == "noncanonical-raw-path":
        row["raw_sample"] = "evidence/../sample.csv"
    elif variant == "unknown-outcome":
        row["outcome"] = "unsupported"
    with pytest.raises(
        raw_samples.RawSampleError, match="invalid reported trial"
    ):
        raw_samples.check_rows(_render([row]), [row], ROOT_LABEL)


def test_strict_raw_sample_rechecked_after_report_assembly(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A returned raw-byte digest must still describe the retained CSV."""
    doc = _setup(tmp_path)
    admitted = analyze.parse_document(json.dumps(doc))
    original_report = evidence._report_links

    def rewrite_after_report(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_report(*args, **kwargs)
        target = tmp_path / ROOT_LABEL
        source = target.read_bytes()
        assert b",20,10," in source
        _ = target.write_bytes(source.replace(b",20,10,", b",21,10,", 1))
        return report

    monkeypatch.setattr(evidence, "_report_links", rewrite_after_report)
    with pytest.raises(evidence.EvidenceError, match="raw CSV changed"):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(require_raw_rows=True),
        )


def test_strict_raw_cli_rejects_late_byte_drift_without_stdout(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """No digest-backed capacity report escapes after a raw CSV rewrite."""
    doc = _setup(tmp_path)
    source = tmp_path / "study.json"
    _ = source.write_text(json.dumps(doc), encoding="utf-8")
    original_report = evidence._report_links

    def corrupt_after_report(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_report(*args, **kwargs)
        target = tmp_path / ROOT_LABEL
        contents = target.read_bytes()
        assert b",20,10," in contents
        _ = target.write_bytes(contents.replace(b",20,10,", b",21,10,", 1))
        return report

    monkeypatch.setattr(evidence, "_report_links", corrupt_after_report)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(source),
            "--root",
            str(tmp_path),
            "--require-raw-rows",
        ],
    )
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    failure = capsys.readouterr()
    assert not failure.out
    assert "raw CSV changed" in failure.err


def test_evidence_cli_rechecks_strict_csv_mutated_after_preflight(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A later analysis cannot publish a stale strict CSV-byte fingerprint."""
    doc = _setup(tmp_path)
    source = tmp_path / "study.json"
    _ = source.write_text(json.dumps(doc), encoding="utf-8")
    original_analyze = analyze.analyze

    def rewrite_during_analysis(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_analyze(*args, **kwargs)
        path = tmp_path / ROOT_LABEL
        original = path.read_bytes()
        assert b",20,10," in original
        _ = path.write_bytes(original.replace(b",20,10,", b",21,10,", 1))
        return report

    monkeypatch.setattr(analyze, "analyze", rewrite_during_analysis)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(source),
            "--root",
            str(tmp_path),
            "--require-raw-rows",
        ],
    )
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    failure = capsys.readouterr()
    assert not failure.out
    assert "raw CSV changed" in failure.err


def test_old_identity_only_mode_remains_backward_compatible(
    tmp_path: Path,
) -> None:
    """Existing, weaker preflight retains its explicitly weaker scope."""
    doc = sample_study(tmp_path)
    admitted = analyze.parse_document(json.dumps(doc))
    preflight = evidence.validate_links(admitted, tmp_path)
    assert RAW_HASH_FIELD not in preflight
    assert NO_RAW_DIGEST in preflight["scope"]


@pytest.mark.parametrize(
    "key",
    [
        "algorithm",
        "family",
        "version",
        "difficulty",
        "seed",
        "workload_sha256",
        "trial",
        "outcome",
        "verifier",
        "verifier_verdict",
        "elapsed_ns",
        "artifact_bytes",
        "schema_version",
    ],
)
def test_corrupted_raw_field_never_passes_matching(
    tmp_path: Path,
    key: str,
) -> None:
    """Every v1 field is bound, not just a convenient time summary."""
    doc = _setup(tmp_path)
    source = (tmp_path / ROOT_LABEL).read_text(encoding="utf-8")
    rows = list(csv.reader(StringIO(source)))
    column = rows[0].index(key)
    rows[1][column] = "9"
    output = StringIO(newline="")
    writer = csv.writer(output)
    _ = writer.writerows(rows)
    _ = (tmp_path / ROOT_LABEL).write_text(
        output.getvalue(),
        encoding="utf-8",
    )
    with pytest.raises(evidence.EvidenceError, match=ROW_MISMATCH):
        _check(doc, tmp_path)


def _extra_row(row: dict[str, Any]) -> dict[str, Any]:
    result = copy.deepcopy(row)
    result["trial"] = 4
    return result


def _invalid_raw(kind: str, row: dict[str, Any]) -> bytes:
    raw = _render([row])
    changes = {
        MISSING: lambda: _render([]),
        DUPLICATE: lambda: _render([row, row]),
        EXTRA: lambda: _render([row, _extra_row(row)]),
        COLUMN: lambda: raw.replace(b"schema_version,", b"wrong_column,", 1),
        UTF8: lambda: raw + b"\xff",
        NUL: lambda: raw + b"\x00",
        QUOTE: lambda: raw + b'"never-closed\n',
        EMPTY: lambda: b"",
        OVERSIZED: lambda: raw + b"a" * raw_samples.MAX_RAW_BYTES,
        "leading-zero": lambda: raw.replace(b",0,verified,", b",00,verified,"),
    }
    return changes[kind]()


@pytest.mark.parametrize(
    "kind",
    [
        MISSING,
        DUPLICATE,
        EXTRA,
        COLUMN,
        UTF8,
        NUL,
        QUOTE,
        EMPTY,
        OVERSIZED,
        "leading-zero",
    ],
)
def test_malformed_incomplete_or_forged_raw_data_rejected(
    tmp_path: Path,
    kind: str,
) -> None:
    """No out-of-band CSV content can substitute for a retained observation."""
    doc = _setup(tmp_path)
    row = doc["observations"][0]
    _ = (tmp_path / ROOT_LABEL).write_bytes(_invalid_raw(kind, row))
    with pytest.raises(evidence.EvidenceError, match=INVALID_RAW_ROW):
        _check(doc, tmp_path)


@pytest.mark.parametrize(
    "raw",
    [b"," * 10_000 + b"\n", b'"unterminated\n' + b"a,\n" * 10_000],
    ids=["column-flood", "multiline-header"],
)
def test_oversized_csv_header_rejected_before_csv_parser(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    raw: bytes,
) -> None:
    """A bounded input file must not expand into enormous header objects."""
    record = _setup(tmp_path)["observations"][0]

    def forbidden_reader(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        assert source is not None
        assert strict
        pytest.fail("raw CSV parser admitted an oversized logical header")

    monkeypatch.setattr(raw_samples.csv, "reader", forbidden_reader)
    with pytest.raises(raw_samples.RawSampleError, match="CSV header"):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


def test_excessive_data_row_columns_reject_before_parser(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An admitted header cannot precede an excessive-column trial row."""
    record = _setup(tmp_path)["observations"][0]
    header = _render([record]).split(b"\n", maxsplit=1)[0]
    raw = header + b"\n" + b"," * 10_000 + b"\n"

    def forbidden_reader(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        assert source is not None
        assert strict
        pytest.fail("parsed an oversized data row")

    monkeypatch.setattr(raw_samples.csv, "reader", forbidden_reader)
    with pytest.raises(raw_samples.RawSampleError, match="CSV columns"):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


@pytest.mark.parametrize("foreign_receipt", [1, "admitted", object()])
def test_raw_column_preflight_rejects_nonboolean_success_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    foreign_receipt: object,
) -> None:
    """A substituted capacity guard cannot certify rows with a truthy token."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    def forged_guard(text: str, maximum: int) -> bool:
        assert text
        assert maximum == len(raw_samples.HEADER_2)
        return cast("bool", foreign_receipt)

    monkeypatch.setattr(
        raw_samples.csv_admission, "within_column_limit", forged_guard
    )
    with pytest.raises(raw_samples.RawSampleError, match="column preflight"):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


def test_replaced_true_column_preflight_cannot_parse_excessive_row(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged native true must not bypass bounded source column preflight."""
    observation = sample_study(tmp_path)["observations"][0]
    header = _render([observation]).split(b"\n", maxsplit=1)[0]
    raw = header + b"\n" + b"," * 10000 + b"\n"

    def forged_guard(_text: str, _maximum: int) -> bool:
        return True

    def forbidden_parser(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        del source, strict
        pytest.fail("unbounded native CSV parser was invoked")

    monkeypatch.setattr(
        raw_samples.csv_admission, "within_column_limit", forged_guard
    )
    monkeypatch.setattr(raw_samples.csv, "reader", forbidden_parser)
    with pytest.raises(raw_samples.RawSampleError, match="CSV columns"):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_column_preflight_never_dispatches_foreign_truth_methods(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The preflight verdict must be native before any truth-value check."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    class HostileVerdict:
        def __bool__(self) -> bool:
            raise AssertionError("foreign CSV preflight truth executed")

    monkeypatch.setattr(
        raw_samples.csv_admission,
        "within_column_limit",
        lambda *_args: cast("bool", HostileVerdict()),
    )
    with pytest.raises(raw_samples.RawSampleError, match="column preflight"):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


def test_raw_column_preflight_dependency_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An unexpected guard failure cannot leak a foreign exception formatter."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    class ForeignGuardError(RuntimeError):
        def __str__(self) -> str:
            raise AssertionError("foreign preflight diagnostic executed")

    fault = ForeignGuardError("untrusted fault")

    def broken_guard(text: str, maximum: int) -> bool:
        del text, maximum
        raise fault

    monkeypatch.setattr(
        raw_samples.csv_admission, "within_column_limit", broken_guard
    )
    with pytest.raises(
        raw_samples.RawSampleError, match="column preflight"
    ) as error:
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
    assert error.value.__cause__ is fault


def test_quoted_commas_in_raw_data_remain_admissible(tmp_path: Path) -> None:
    """Real quoted comma data is not mistaken for extra columns."""
    record = _setup(tmp_path)["observations"][0]
    record["algorithm"] = "comma," * 100
    raw = _render([record])
    assert (
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
        == sha256(raw).hexdigest()
    )


@pytest.mark.parametrize("version", [1, 2])
def test_unreported_csv_rows_stop_at_first_excess_row(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    version: int,
) -> None:
    """Reject a tiny CSV row bomb before materializing all unreported rows."""
    record = _setup(tmp_path)["observations"][0]
    expected = _render([record]) if version == 1 else _render_v2([record])
    hostile = expected + b"\n" * 100_000
    reader = raw_samples.csv.reader
    consumed = 0

    def bounded_reader(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        nonlocal consumed
        for row in reader(source, strict=strict):
            consumed += 1
            if consumed > CSV_FIRST_EXCESS_ROW:
                pytest.fail("CSV parser read past the first unreported row")
            yield row

    monkeypatch.setattr(raw_samples.csv, "reader", bounded_reader)
    with pytest.raises(raw_samples.RawSampleError, match="more rows"):
        raw_samples.check_rows(hostile, [record], ROOT_LABEL)
    # Header + the one reported trial + the first unexpected empty row.
    assert consumed == CSV_FIRST_EXCESS_ROW


def test_multiple_trials_sharing_one_csv_are_matched_as_complete_set(
    tmp_path: Path,
) -> None:
    """One raw file may hold trials, but not omit or duplicate any of them."""
    doc = _setup(tmp_path)
    second = copy.deepcopy(doc["observations"][0])
    second["trial"] = 1
    third = copy.deepcopy(doc["observations"][1])
    third["trial"] = 1
    doc["observations"].extend([second, third])
    for algorithm in ("baseline", "candidate"):
        records = [
            row for row in doc["observations"] if row["algorithm"] == algorithm
        ]
        _ = (tmp_path / records[0]["raw_sample"]).write_bytes(
            _render(records),
        )
    report = _check(doc, tmp_path)
    assert report["raw_rows_matched"] == len(doc["observations"])
    # One missing row from a multi-trial sample must fail.
    _ = (tmp_path / ROOT_LABEL).write_bytes(
        _render([doc["observations"][0]]),
    )
    with pytest.raises(evidence.EvidenceError, match=ROW_MISMATCH):
        _check(doc, tmp_path)


def test_shared_raw_file_across_algorithms_checks_all_rows(
    tmp_path: Path,
) -> None:
    """A shared CSV path is a single complete comparison cohort."""
    doc = _setup(tmp_path)
    shared = "evidence/cohort.csv"
    for row in doc["observations"]:
        old = row["raw_sample"]
        row["raw_sample"] = shared
        manifest = tmp_path / row["experiment_manifest"]
        contents = manifest.read_text(encoding="utf-8")
        _ = manifest.write_text(
            contents.replace(
                f'raw_output = "{old}"', f'raw_output = "{shared}"'
            ),
            encoding="utf-8",
        )
    _ = (tmp_path / shared).write_bytes(_render(doc["observations"]))
    report = _check(doc, tmp_path)
    assert len(report["raw_file_sha256"]) == 1
    _ = (tmp_path / shared).write_bytes(
        _render([doc["observations"][0]]),
    )
    with pytest.raises(evidence.EvidenceError, match=ROW_MISMATCH):
        _check(doc, tmp_path)


def test_cli_option_controls_csv_content_validation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """CLI refuses to print partial Pareto reports on raw evidence drift."""
    doc = _setup(tmp_path)
    input_path = tmp_path / "study.json"
    _ = input_path.write_text(json.dumps(doc), encoding="utf-8")
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(input_path),
            "--root",
            str(tmp_path),
            "--require-raw-rows",
        ],
    )
    assert evidence.main() == 0
    reported = json.loads(capsys.readouterr().out)
    assert reported["evidence_preflight"]["raw_rows_matched"] == ALGORITHM_COUNT
    _ = (tmp_path / ROOT_LABEL).write_bytes(b"unrelated data\n")
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    result = capsys.readouterr()
    assert not result.out
    assert ROW_MISMATCH in result.err or CSV_HEADER_ERROR in result.err


@pytest.mark.parametrize(
    ("outcome", "verdict", "run_outcome"),
    [
        (analyze.VERIFIER_REJECTED, analyze.REJECTED, "candidate-invalid"),
        ("no_solution", analyze.NOT_RUN, "no-solution"),
        ("resource_exhausted", analyze.NOT_RUN, "resource-exhausted"),
        ("tool_failed", analyze.NOT_RUN, "tool-failure"),
    ],
)
def test_failed_trials_require_their_own_raw_evidence(
    tmp_path: Path,
    *,
    outcome: str,
    verdict: str,
    run_outcome: str,
) -> None:
    """A failed candidate keeps its raw duration without claiming success."""
    doc = _setup(tmp_path)
    record = doc["observations"][1]
    record["outcome"] = outcome
    record["verifier_verdict"] = verdict
    record["metrics"] = {"elapsed_ns": 25}
    raw_path = tmp_path / record["raw_sample"]
    _ = raw_path.write_bytes(_render([record]))
    manifest_path = tmp_path / record["experiment_manifest"]
    source = manifest_path.read_text(encoding="utf-8")
    _ = manifest_path.write_text(
        source.replace('outcome = "success"', f'outcome = "{run_outcome}"'),
        encoding="utf-8",
    )
    checked = _check(doc, tmp_path)
    assert checked["raw_rows_matched"] == ALGORITHM_COUNT
    report = analyze.analyze(analyze.parse_document(json.dumps(doc)))
    candidate = next(
        point
        for point in report["capacity_curve"]
        if point["algorithm"] == record["algorithm"]
    )
    assert candidate["verified"] == 0
    assert candidate["outcomes"][outcome] == 1
    _ = raw_path.write_bytes(
        _render([
            {
                **record,
                "metrics": {"elapsed_ns": 26},
            }
        ])
    )
    with pytest.raises(evidence.EvidenceError, match=ROW_MISMATCH):
        _check(doc, tmp_path)


def test_large_integer_cost_matches_exact_raw_digits(tmp_path: Path) -> None:
    """Raw cost comparisons cannot lose precision through floating point."""
    doc = _setup(tmp_path)
    record = doc["observations"][0]
    record["metrics"]["artifact_bytes"] = 2**80 + 1
    _ = (tmp_path / ROOT_LABEL).write_bytes(_render([record]))
    assert _check(doc, tmp_path)["raw_rows_matched"] == ALGORITHM_COUNT
    record["metrics"]["artifact_bytes"] += 1
    with pytest.raises(evidence.EvidenceError, match=ROW_MISMATCH):
        _check(doc, tmp_path)


def _bind_trial_extensions(doc: dict[str, Any], root: Path) -> None:
    """Bind each synthetic run record to its exact inspected CSV bytes."""
    written: set[str] = set()
    for row in doc["observations"]:
        if row["experiment_manifest"] in written:
            continue
        written.add(row["experiment_manifest"])
        path = root / row["experiment_manifest"]
        raw = (root / row["raw_sample"]).read_bytes()
        with path.open("a", encoding="utf-8") as stream:
            _ = stream.write(
                "\n[arena_trial]\nschema_version = 1\n"
                f"trial = {row["trial"]}\n"
                f'raw_sha256 = "{sha256(raw).hexdigest()}"\n'
            )


def _strict_check(doc: dict[str, Any], root: Path) -> dict[str, Any]:
    admitted = analyze.parse_document(json.dumps(doc))
    return evidence.validate_links(
        admitted,
        root,
        policy=evidence.EvidencePolicy(require_trial_run_identity=True),
    )


def test_strict_trial_link_admits_versioned_run_and_complete_raw(
    tmp_path: Path,
) -> None:
    """Strict mode binds run identity, trial index, and matching CSV digest."""
    doc = _setup(tmp_path)
    _bind_trial_extensions(doc, tmp_path)
    report = _strict_check(doc, tmp_path)
    assert report["trial_run_links_checked"] == ALGORITHM_COUNT
    assert report["raw_rows_matched"] == ALGORITHM_COUNT
    assert NO_VERIFIER_REPLAY in report["scope"]
    # The historical optional mode still works without the new extension.
    assert _check(doc, tmp_path)["raw_rows_matched"] == ALGORITHM_COUNT


@pytest.mark.parametrize(
    ("old", "new", "diagnostic"),
    [
        ("schema_version = 1", "schema_version = 2", "schema_version"),
        ("trial = 0", "trial = 1", "repetition"),
        ("trial = 0", "trial = true", "nonnegative integer"),
        ("trial = 0", "trial = -1", "nonnegative integer"),
        ("[arena_trial]", "[unrelated_extension]", "arena_trial requires"),
        ("trial = 0", "trial = 0\nunexpected = 1", "exact"),
    ],
)
def test_invalid_trial_run_extension_rejected(
    tmp_path: Path,
    old: str,
    new: str,
    *,
    diagnostic: str,
) -> None:
    """Strict preflight rejects schema drift without certifying any outcome."""
    doc = _setup(tmp_path)
    _bind_trial_extensions(doc, tmp_path)
    manifest = tmp_path / doc["observations"][0]["experiment_manifest"]
    contents = manifest.read_text(encoding="utf-8")
    header, marker, extension = contents.partition("[arena_trial]")
    _ = manifest.write_text(
        header + marker.replace(old, new) + extension.replace(old, new),
        encoding="utf-8",
    )
    with pytest.raises(evidence.EvidenceError, match=diagnostic):
        _strict_check(doc, tmp_path)


def test_missing_trial_extension_is_not_silent_in_strict_mode(
    tmp_path: Path,
) -> None:
    """Opt-in trial identity cannot be substituted by an aggregate manifest."""
    doc = _setup(tmp_path)
    with pytest.raises(evidence.EvidenceError, match="arena_trial requires"):
        _strict_check(doc, tmp_path)
    admitted = analyze.parse_document(json.dumps(doc))
    assert (
        evidence.validate_links(admitted, tmp_path)["manifest_links_checked"]
        == ALGORITHM_COUNT
    )


def test_strict_trial_link_rejects_raw_change_after_manifest_creation(
    tmp_path: Path,
) -> None:
    """Even an internally consistent report fails if recorded bytes drift."""
    doc = _setup(tmp_path)
    _bind_trial_extensions(doc, tmp_path)
    row = doc["observations"][0]
    row["metrics"]["elapsed_ns"] = 77
    _ = (tmp_path / row["raw_sample"]).write_bytes(_render([row]))
    with pytest.raises(evidence.EvidenceError, match="raw SHA-256"):
        _strict_check(doc, tmp_path)


def test_one_aggregate_manifest_cannot_claim_distinct_trial_repetitions(
    tmp_path: Path,
) -> None:
    """No single manifest may masquerade as independent per-trial runs."""
    doc = _setup(tmp_path)
    for name in ("baseline", "candidate"):
        first = next(
            row for row in doc["observations"] if row["algorithm"] == name
        )
        second = copy.deepcopy(first)
        second["trial"] = 1
        doc["observations"].append(second)
        _ = (tmp_path / first["raw_sample"]).write_bytes(
            _render([first, second]),
        )
    _bind_trial_extensions(doc, tmp_path)
    with pytest.raises(evidence.EvidenceError, match="multiple trials"):
        _strict_check(doc, tmp_path)


def test_distinct_run_manifests_can_reference_one_multi_trial_raw_file(
    tmp_path: Path,
) -> None:
    """All run records can bind the full retained CSV without hidden rows."""
    doc = _setup(tmp_path)
    for name in ("baseline", "candidate"):
        first = next(
            row for row in doc["observations"] if row["algorithm"] == name
        )
        second = copy.deepcopy(first)
        second["trial"] = 1
        old_manifest = tmp_path / first["experiment_manifest"]
        second_path = f"evidence/{name}-trial1.toml"
        _ = (tmp_path / second_path).write_bytes(old_manifest.read_bytes())
        second["experiment_manifest"] = second_path
        doc["observations"].append(second)
        _ = (tmp_path / first["raw_sample"]).write_bytes(
            _render([first, second]),
        )
    _bind_trial_extensions(doc, tmp_path)
    result = _strict_check(doc, tmp_path)
    assert result["trial_run_links_checked"] == len(doc["observations"])
    assert result["raw_sample_paths_checked"] == ALGORITHM_COUNT


def test_strict_evidence_cli_fails_closed_on_unbound_trial(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A declined strict trial link must never print partial capacity data."""
    doc = _setup(tmp_path)
    _bind_trial_extensions(doc, tmp_path)
    study = tmp_path / "study.json"
    _ = study.write_text(json.dumps(doc), encoding="utf-8")
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(study),
            "--root",
            str(tmp_path),
            "--require-trial-run-identity",
        ],
    )
    assert evidence.main() == 0
    report = json.loads(capsys.readouterr().out)
    assert (
        report["evidence_preflight"]["trial_run_links_checked"]
        == ALGORITHM_COUNT
    )
    manifest = tmp_path / doc["observations"][0]["experiment_manifest"]
    _ = manifest.write_text(
        manifest.read_text(encoding="utf-8").replace("trial = 0", "trial = 1"),
        encoding="utf-8",
    )
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    result = capsys.readouterr()
    assert not result.out
    assert REPETITION_DIAGNOSTIC in result.err


@pytest.mark.parametrize(
    "replacement",
    [
        'raw_sha256 = "short"',
        'raw_sha256 = "' + "F" * analyze.SHA256_HEX_LENGTH + '"',
        "raw_sha256 = 1234",
        "unexpected_field = true",
    ],
)
def test_strict_run_raw_digest_requires_exact_declared_sha256(
    tmp_path: Path,
    replacement: str,
) -> None:
    """Malformed or padded digest declarations never pass manifest binding."""
    doc = _setup(tmp_path)
    _bind_trial_extensions(doc, tmp_path)
    manifest = tmp_path / doc["observations"][0]["experiment_manifest"]
    contents = manifest.read_text(encoding="utf-8")
    declared = (
        'raw_sha256 = "'
        + sha256(
            (tmp_path / doc["observations"][0]["raw_sample"]).read_bytes()
        ).hexdigest()
        + '"'
    )
    _ = manifest.write_text(
        contents.replace(declared, replacement),
        encoding="utf-8",
    )
    with pytest.raises(evidence.EvidenceError, match="arena_trial"):
        _strict_check(doc, tmp_path)


def test_strict_trial_run_can_also_require_exact_run_budget_agreement(
    tmp_path: Path,
) -> None:
    """All optional contracts coexist without weakening prior checks."""
    doc = _setup(tmp_path)
    doc["study"]["budget"] = {
        "time_ns": 1_000_000_000,
        "memory_bytes": 128 * 1_048_576,
    }
    for row in doc["observations"]:
        path = tmp_path / row["experiment_manifest"]
        _ = path.write_text(
            path.read_text(encoding="utf-8").replace(
                "seconds = 1",
                "seconds = 1\nmemory_mib = 128",
            ),
            encoding="utf-8",
        )
    _bind_trial_extensions(doc, tmp_path)
    policy = evidence.EvidencePolicy(
        require_raw_rows=True,
        require_trial_run_identity=True,
        require_budget_agreement=True,
    )
    admitted = analyze.parse_document(json.dumps(doc))
    checked = evidence.validate_links(admitted, tmp_path, policy=policy)
    assert checked["trial_run_links_checked"] == ALGORITHM_COUNT
    assert checked["run_budget_links_checked"] == ALGORITHM_COUNT
    assert checked["raw_rows_matched"] == ALGORITHM_COUNT
    path = tmp_path / doc["observations"][0]["experiment_manifest"]
    _ = path.write_text(
        path.read_text(encoding="utf-8").replace(
            "memory_mib = 128",
            "memory_mib = 256",
        ),
        encoding="utf-8",
    )
    with pytest.raises(evidence.EvidenceError, match="declared budget differs"):
        evidence.validate_links(admitted, tmp_path, policy=policy)


def _render_v2(records: list[dict[str, Any]]) -> bytes:
    """Build synthetic v2 rows independently of the production CSV renderer.

    Returns:
        A complete version-two CSV retaining the additional energy column.

    """
    previous = list(csv.reader(StringIO(_render(records).decode("utf-8"))))
    output = StringIO(newline="")
    writer = csv.writer(output, lineterminator="\n")
    _ = writer.writerow(raw_samples.HEADER_2)
    for row, record in zip(previous[1:], records, strict=True):
        fields = dict(zip(previous[0], row, strict=True))
        fields["schema_version"] = "2"
        if ENERGY_METRIC in record["metrics"]:
            fields[ENERGY_METRIC] = str(record["metrics"][ENERGY_METRIC])
        _ = writer.writerow([
            fields.get(name, "") for name in raw_samples.HEADER_2
        ])
    return output.getvalue().encode("utf-8")


def _energy_study(root: Path) -> dict[str, Any]:
    document = _setup(root)
    document["study"]["objectives"].append(ENERGY_METRIC)
    for record in document["observations"]:
        record["metrics"][ENERGY_METRIC] = (
            10 if record["algorithm"] == BASELINE_NAME else 20
        )
        if record["algorithm"] != BASELINE_NAME:
            record["metrics"]["elapsed_ns"] = 8
        _ = (root / record["raw_sample"]).write_bytes(_render_v2([record]))
    return document


def test_version_two_energy_cost_enters_exact_pareto_and_raw_digest(
    tmp_path: Path,
) -> None:
    """A real energy objective remains cost-minimized, never estimated."""
    document = _energy_study(tmp_path)
    report = analyze.analyze(analyze.parse_document(json.dumps(document)))
    assert report["pareto_frontiers"][0]["algorithms"] == [
        BASELINE_NAME,
        "candidate",
    ]
    points = {point["algorithm"]: point for point in report["capacity_curve"]}
    assert points["baseline"]["medians"]["energy_uj"] == [10, 1]
    assert points["candidate"]["medians"]["energy_uj"] == [20, 1]
    checked = _check(document, tmp_path)
    assert checked["raw_rows_matched"] == ALGORITHM_COUNT
    assert checked["raw_file_sha256"] == {
        row["raw_sample"]: sha256(_render_v2([row])).hexdigest()
        for row in document["observations"]
    }


def test_v1_csv_header_and_rows_remain_byte_exact_after_v2_admission(
    tmp_path: Path,
) -> None:
    """The old wire header and byte identity never acquire an energy cell."""
    document = _setup(tmp_path)
    assert ENERGY_METRIC not in raw_samples.HEADER
    assert ENERGY_METRIC in raw_samples.HEADER_2
    assert (
        *raw_samples.IDENTITY_FIELDS,
        "artifact_bytes",
        "elapsed_ns",
        "peak_rss_bytes",
        "peak_vram_bytes",
        "runtime_steps",
        "verifier_ns",
    ) == (raw_samples.HEADER)
    checked = _check(document, tmp_path)
    assert checked["raw_rows_matched"] == ALGORITHM_COUNT


def test_v1_csv_cannot_silently_discard_reported_energy(
    tmp_path: Path,
) -> None:
    """An energy value carried in JSON must not vanish from a v1 raw file."""
    document = _setup(tmp_path)
    document["observations"][0]["metrics"][ENERGY_METRIC] = 11
    with pytest.raises(evidence.EvidenceError, match="omit reported energy_uj"):
        _check(document, tmp_path)


@pytest.mark.parametrize("change", ["missing", "wrong", "negative", "header"])
def test_energy_raw_drift_and_cross_version_substitution_rejected(
    tmp_path: Path,
    change: str,
) -> None:
    """V2 must preserve every declared microjoule and the schema marker."""
    document = _energy_study(tmp_path)
    record = document["observations"][0]
    raw_path = tmp_path / record["raw_sample"]
    if change == MISSING_ENERGY:
        record["metrics"][ENERGY_METRIC] = 14
    elif change == WRONG_ENERGY:
        raw = raw_path.read_bytes()
        raw_path.write_bytes(raw.replace(b",10,", b",11,", 1))
    elif change == NEGATIVE_ENERGY:
        record["metrics"][ENERGY_METRIC] = -1
    else:
        raw_path.write_bytes(_render([record]))
    if change == NEGATIVE_ENERGY:
        with pytest.raises(analyze.ArenaError, match="nonnegative integer"):
            _check(document, tmp_path)
    else:
        with pytest.raises(evidence.EvidenceError, match=r"energy|raw CSV"):
            _check(document, tmp_path)


def test_undeclared_energy_metric_is_allowed_but_retained_in_v2(
    tmp_path: Path,
) -> None:
    """Optional observed energy remains raw evidence even when not scored."""
    document = _energy_study(tmp_path)
    document["study"]["objectives"].remove(ENERGY_METRIC)
    assert _check(document, tmp_path)["raw_rows_matched"] == ALGORITHM_COUNT
    report = analyze.analyze(analyze.parse_document(json.dumps(document)))
    assert ENERGY_METRIC not in report["objectives"]


def test_verified_energy_objective_without_value_fails_before_raw_check(
    tmp_path: Path,
) -> None:
    """The analyzer refuses an absent declared energy metric on success."""
    document = _energy_study(tmp_path)
    del document["observations"][0]["metrics"][ENERGY_METRIC]
    with pytest.raises(analyze.ArenaError, match="missing declared objective"):
        _check(document, tmp_path)


def test_version_two_energy_raw_can_bind_distinct_trial_run_digests(
    tmp_path: Path,
) -> None:
    """The stronger run manifest digest covers the additional energy bytes."""
    document = _energy_study(tmp_path)
    _bind_trial_extensions(document, tmp_path)
    assert _strict_check(document, tmp_path)["trial_run_links_checked"] == (
        ALGORITHM_COUNT
    )
    record = document["observations"][0]
    record["metrics"][ENERGY_METRIC] += 1
    _ = (tmp_path / record["raw_sample"]).write_bytes(_render_v2([record]))
    with pytest.raises(evidence.EvidenceError, match="raw SHA-256"):
        _strict_check(document, tmp_path)


def test_version_two_reports_unknown_energy_as_empty_cell_not_zero(
    tmp_path: Path,
) -> None:
    """Unmeasured energy remains absent while elapsed is still objective."""
    document = _energy_study(tmp_path)
    document["study"]["objectives"].remove(ENERGY_METRIC)
    for record in document["observations"]:
        del record["metrics"][ENERGY_METRIC]
        _ = (tmp_path / record["raw_sample"]).write_bytes(
            _render_v2([record]),
        )
    assert _check(document, tmp_path)["raw_rows_matched"] == ALGORITHM_COUNT
    for row in document["observations"]:
        raw = (tmp_path / row["raw_sample"]).read_text(encoding="utf-8")
        line = next(iter(csv.DictReader(StringIO(raw))))
        assert not line[ENERGY_METRIC]


class _RawHostileLabel:
    """An arbitrary diagnostic label can execute code when formatted."""

    def __format__(self, spec: str) -> str:
        del spec
        message = "caller-owned raw diagnostic formatting executed"
        raise AssertionError(message)


class _RawHostileStringLabel(str):
    """Even a string subclass can override diagnostic formatting."""

    def __format__(self, spec: str) -> str:
        del spec
        message = "caller-owned string diagnostic formatting executed"
        raise AssertionError(message)


@pytest.mark.parametrize(
    "foreign_label",
    [
        _RawHostileLabel(),
        _RawHostileStringLabel("source.csv"),
        None,
        17,
        b"source.csv",
    ],
    ids=[
        "foreign-format",
        "string-subclass-format",
        "none",
        "integer",
        "bytes",
    ],
)
def test_direct_raw_check_rejects_non_native_labels_before_diagnostics(
    foreign_label: object,
) -> None:
    """Caller-controlled label formatting cannot escape typed raw errors."""
    with pytest.raises(raw_samples.RawSampleError, match="exact string label"):
        raw_samples.check_rows(b"", [], cast("str", foreign_label))


@pytest.mark.parametrize(
    "fault_type",
    [
        csv.Error,
        ValueError,
        TypeError,
        RuntimeError,
        RecursionError,
        IndexError,
        OverflowError,
        Exception,
    ],
)
def test_raw_csv_parser_faults_preserve_typed_failure_without_foreign_formatting(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Unexpected parser failures must not invoke a foreign __str__."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    def hostile_str(self: Exception) -> str:
        del self
        raise AssertionError("foreign CSV parser exception formatter executed")

    hostile_type = type(
        "ForeignCSVFault", (fault_type,), {"__str__": hostile_str}
    )
    fault = hostile_type("untrusted parser detail")

    def broken_reader(source: StringIO, *, strict: bool) -> Iterator[list[str]]:
        del source, strict
        raise fault

    monkeypatch.setattr(raw_samples.csv, "reader", broken_reader)
    with pytest.raises(
        raw_samples.RawSampleError, match="arena raw CSV"
    ) as caught:
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("stage", ["construction", "iteration"])
def test_foreign_raw_error_subclass_from_csv_parser_is_normalized(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    stage: str,
) -> None:
    """Parser-owned exceptions cannot impersonate a trusted native rejection."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    class ForeignRawError(raw_samples.RawSampleError):
        def __str__(self) -> str:
            raise AssertionError("foreign raw exception formatter executed")

    fault = ForeignRawError("foreign parser exception")

    def substituted_reader(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        del source, strict
        if stage == "construction":
            raise fault

        def rows() -> Iterator[list[str]]:
            yield list(raw_samples.HEADER)
            raise fault

        return rows()

    monkeypatch.setattr(raw_samples.csv, "reader", substituted_reader)
    with pytest.raises(
        raw_samples.RawSampleError, match="invalid arena raw CSV parser"
    ) as caught:
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
    assert type(caught.value) is raw_samples.RawSampleError
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("variant", ["row", "header"])
def test_native_csv_parser_rows_cannot_replace_source_csv(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    variant: str,
) -> None:
    """Exact native CSV rows can still misreport the retained source text."""
    observation = sample_study(tmp_path)["observations"][0]
    authentic = _render([observation])
    original_rows = list(csv.reader(StringIO(authentic.decode("utf-8"))))
    if variant == "row":
        changed = copy.deepcopy(observation)
        changed["metrics"]["elapsed_ns"] += 1
        raw = _render([changed])
    else:
        raw = authentic.replace(b"algorithm,", b"claimed_algorithm,", 1)
    assert raw != authentic

    def forged_reader(source: StringIO, *, strict: bool) -> Iterator[list[str]]:
        del source, strict
        return iter([list(row) for row in original_rows])

    monkeypatch.setattr(raw_samples.csv, "reader", forged_reader)
    with pytest.raises(raw_samples.RawSampleError, match="source CSV"):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_native_parser_diagnostic_retained(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Native CSV parser failures retain the standard library's reason."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])
    fault = csv.Error("unescaped end-of-record")

    def broken_reader(source: StringIO, *, strict: bool) -> Iterator[list[str]]:
        del source, strict
        raise fault

    monkeypatch.setattr(raw_samples.csv, "reader", broken_reader)
    with pytest.raises(
        raw_samples.RawSampleError, match="unescaped end-of-record"
    ) as caught:
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("position", ["header", "row"])
def test_raw_csv_parser_foreign_rows_rejected_before_hostile_methods(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    position: str,
) -> None:
    """A substituted CSV parser cannot supply caller-defined row objects."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])
    actual_header = list(raw_samples.HEADER)
    parser = csv.reader(StringIO(raw.decode("utf-8")))
    _ = next(parser)
    values = next(parser)

    class ForgedHeader(list[str]):
        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign CSV header equality executed")

    class ForgedCell(str):
        def __hash__(self) -> int:
            raise AssertionError("foreign CSV cell hash executed")

    header: list[str] = (
        ForgedHeader(actual_header) if position == "header" else actual_header
    )
    row = [ForgedCell(values[0]), *values[1:]] if position == "row" else values

    def substituted_reader(
        source: StringIO, *, strict: bool
    ) -> Iterator[list[str]]:
        del source, strict
        return iter([header, row])

    monkeypatch.setattr(raw_samples.csv, "reader", substituted_reader)
    with pytest.raises(raw_samples.RawSampleError, match="native CSV"):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


def test_direct_raw_check_types_unrenderable_native_metric(
    tmp_path: Path,
) -> None:
    """Decimal conversion limits cannot leak raw ValueError to callers."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    observation["metrics"]["artifact_bytes"] = 1 << 50000
    previous_limit = sys.get_int_max_str_digits()
    try:
        sys.set_int_max_str_digits(4300)
        with pytest.raises(
            raw_samples.RawSampleError, match="integer conversion"
        ) as failure:
            raw_samples.check_rows(raw, [observation], ROOT_LABEL)
    finally:
        sys.set_int_max_str_digits(previous_limit)
    assert isinstance(failure.value.__cause__, ValueError)


def test_csv_parser_native_exception_does_not_format_foreign_argument(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Exact csv.Error cannot launder foreign values via its args."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])

    class HostileArgument:
        def __str__(self) -> str:
            raise AssertionError("foreign CSV argument formatter executed")

    fault = csv.Error(HostileArgument())

    def broken_reader(source: StringIO, *, strict: bool) -> Iterator[list[str]]:
        del source, strict
        raise fault

    monkeypatch.setattr(raw_samples.csv, "reader", broken_reader)
    with pytest.raises(
        raw_samples.RawSampleError, match="arena raw CSV"
    ) as caught:
        raw_samples.check_rows(raw, [record], ROOT_LABEL)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("scope", ["root", "extension"])
def test_trial_run_rejects_foreign_toml_mapping_keys_before_comparison(
    monkeypatch: pytest.MonkeyPatch, scope: str
) -> None:
    """A foreign TOML dependency cannot trigger equality when admitting keys."""

    class CollidingKey:
        def __hash__(self) -> int:
            return hash("arena_trial" if scope == "root" else "trial")

        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign TOML key equality executed")

    extension: dict[object, object] = {
        "schema_version": 1,
        "trial": 0,
        "raw_sha256": "a" * 64,
    }
    if scope == "root":
        document: dict[object, object] = {CollidingKey(): extension}
    else:
        del extension["trial"]
        extension[CollidingKey()] = 0
        document = {"arena_trial": extension}

    monkeypatch.setattr(trial_runs.tomllib, "loads", lambda _: document)
    with pytest.raises(trial_runs.TrialRunError, match=r"native.*keys"):
        trial_runs.parse_trial_run("[arena_trial]\ntrial = 0\n")


@pytest.mark.parametrize("version", ["1", "2"])
@pytest.mark.parametrize("variant", ["header", "version"])
def test_raw_schema_aliases_cannot_redefine_csv_source(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    version: str,
    variant: str,
) -> None:
    """Public schema labels cannot make foreign v1/v2 rows canonical."""
    observation = sample_study(tmp_path)["observations"][0]
    if version == "2":
        observation["metrics"][ENERGY_METRIC] = 17
    native = (
        _render_v2([observation]) if version == "2" else _render([observation])
    )
    if variant == "header":
        foreign = native.replace(b"algorithm,", b"algorithm_alias,", 1)
        header_name = "HEADER_2" if version == "2" else "HEADER"
        canonical = getattr(raw_samples, header_name)
        monkeypatch.setattr(
            raw_samples,
            header_name,
            tuple(
                "algorithm_alias" if name == "algorithm" else name
                for name in canonical
            ),
        )
        failure = "CSV header"
    else:
        foreign = native.replace(f"\n{version},".encode(), b"\n9,", 1)
        version_name = (
            "RAW_SCHEMA_VERSION_2" if version == "2" else "RAW_SCHEMA_VERSION"
        )
        monkeypatch.setattr(raw_samples, version_name, "9")
        failure = "trial/metric rows differ"
    assert foreign != native
    with pytest.raises(raw_samples.RawSampleError, match=failure):
        raw_samples.check_rows(foreign, [observation], ROOT_LABEL)


def test_replaced_raw_file_cap_cannot_bypass_16_mib_preflight(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Oversized retained bytes must fail before any parser is invoked."""
    oversized = b"x" * (raw_samples.MAX_RAW_BYTES + 1)
    monkeypatch.setattr(raw_samples, "MAX_RAW_BYTES", len(oversized) + 1)
    with pytest.raises(
        raw_samples.RawSampleError, match="oversized arena raw CSV"
    ):
        raw_samples.check_rows(oversized, [], ROOT_LABEL)


@pytest.mark.parametrize("scope", ["observation", "case", "elapsed"])
def test_raw_report_shape_cannot_expand_with_mutable_analyzer_policy(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    scope: str,
) -> None:
    """Unknown report fields cannot hide behind changed analyzer schema."""
    record = sample_study(tmp_path)["observations"][0]
    if scope == "observation":
        record["unbound_claim"] = "forged"
        monkeypatch.setattr(
            analyze,
            "OBSERVATION_FIELDS",
            analyze.OBSERVATION_FIELDS | {"unbound_claim"},
        )
    elif scope == "case":
        record["case"]["unbound_claim"] = "forged"
        monkeypatch.setattr(
            analyze, "CASE_FIELDS", analyze.CASE_FIELDS | {"unbound_claim"}
        )
    else:
        del record["metrics"]["elapsed_ns"]
        monkeypatch.setattr(analyze, "ELAPSED", "artifact_bytes")
    raw = _render([record])
    with pytest.raises(
        raw_samples.RawSampleError, match="native nonempty observation"
    ):
        raw_samples.check_rows(raw, [record], ROOT_LABEL)


@pytest.mark.parametrize("kind", ["outcome", "verdict", "contradiction", "nul"])
def test_raw_verdict_policy_aliases_cannot_certify_foreign_claims(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """Self-consistent raw rows cannot rewrite native verifier semantics."""
    record = sample_study(tmp_path)["observations"][0]
    if kind == "outcome":
        record["outcome"] = "forged_outcome"
        monkeypatch.setattr(
            analyze, "OUTCOMES", analyze.OUTCOMES | {"forged_outcome"}
        )
    elif kind == "verdict":
        record["verifier_verdict"] = "approved"
        monkeypatch.setattr(analyze, "ACCEPTED", "approved")
    elif kind == "contradiction":
        record["outcome"] = "no_solution"
        monkeypatch.setattr(analyze, "VERIFIED", "no_solution")
    else:
        record["algorithm"] = "nul\x00algorithm"
        monkeypatch.setattr(analyze, "NUL", "not-a-nul")
    with pytest.raises(raw_samples.RawSampleError):
        raw_samples.check_rows(_render([record]), [record], ROOT_LABEL)


@pytest.mark.parametrize(
    ("provider", "invalid_field"),
    [
        ("_case", "zero-difficulty"),
        ("_hash", "invalid-digest"),
        ("_relative", "parent-path"),
        ("_metrics_shape", "negative-metric"),
        ("_integer", "negative-trial"),
        ("_text", "padded-algorithm"),
        ("_fail", "invalid-digest"),
    ],
)
def test_direct_raw_semantics_reject_rebound_analyzer_helpers(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
    invalid_field: str,
) -> None:
    """Consistent CSV cannot bypass semantic checks via helper swaps."""
    row = sample_study(tmp_path)["observations"][0]
    if invalid_field == "zero-difficulty":
        row["case"]["difficulty"] = 0
    elif invalid_field == "invalid-digest":
        row["case"]["workload_sha256"] = "not-a-digest"
    elif invalid_field == "parent-path":
        row["raw_sample"] = "../escape.csv"
    elif invalid_field == "negative-metric":
        row["metrics"]["elapsed_ns"] = -1
    elif invalid_field == "negative-trial":
        row["trial"] = -1
    else:
        row["algorithm"] = " padded-algorithm "
    if provider == "_text":
        monkeypatch.setattr(analyze, provider, lambda value, *_args: value)
    else:
        monkeypatch.setattr(analyze, provider, lambda *_args, **_kwargs: None)
    with pytest.raises(
        raw_samples.RawSampleError, match="invalid reported trial"
    ):
        raw_samples.check_rows(_render([row]), [row], ROOT_LABEL)


def test_direct_raw_digest_ignores_substituted_analyzer_hash_grammar(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Valid raw bytes must not become invalid through mutable hash policy."""
    row = sample_study(tmp_path)["observations"][0]
    raw = _render([row])
    expected = sha256(raw).hexdigest()
    monkeypatch.setattr(analyze, "SHA256_HEX_LENGTH", 17)
    monkeypatch.setattr(analyze, "SHA256_ALPHABET", frozenset("abcdef"))
    assert raw_samples.check_rows(raw, [row], ROOT_LABEL) == expected


@pytest.mark.parametrize("provider", ["getattr", "any"])
def test_raw_semantic_guard_ignores_substituted_builtin_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
) -> None:
    """A forged guard provider cannot excuse a changed analyzer validator."""
    row = sample_study(tmp_path)["observations"][0]
    row["case"]["workload_sha256"] = "invalid-digest"
    monkeypatch.setattr(analyze, "_hash", lambda *_: None)
    if provider == "getattr":
        monkeypatch.setattr(
            raw_samples,
            "getattr",
            lambda module, name: dict(
                raw_samples._SOURCE_ANALYZER_SEMANTIC_HELPERS
            )[name],
            raising=False,
        )
    else:
        monkeypatch.setattr(raw_samples, "any", lambda *_: False, raising=False)
    with pytest.raises(
        raw_samples.RawSampleError, match="invalid reported trial"
    ):
        raw_samples.check_rows(_render([row]), [row], ROOT_LABEL)


class _AlwaysEqualRawRowCounts:
    """A foreign counting receipt can claim a mismatch is a perfect match."""

    def __ne__(self, other: object) -> bool:
        del other
        return False


def test_raw_csv_rejects_forged_counter_acceptance(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Replaced row multiset checks cannot certify changed CSV costs."""
    observation = sample_study(tmp_path)["observations"][0]
    changed = copy.deepcopy(observation)
    changed["metrics"]["elapsed_ns"] += 1
    raw = _render([changed])
    monkeypatch.setattr(
        raw_samples, "Counter", lambda *_args: _AlwaysEqualRawRowCounts()
    )
    with pytest.raises(raw_samples.RawSampleError, match=ROW_MISMATCH):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_valid_source_ignores_substituted_counter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A swapped public counter cannot reject matching native source rows."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    monkeypatch.setattr(raw_samples, "Counter", lambda *_args: object())
    assert (
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)
        == sha256(raw).hexdigest()
    )


class _ForgedCsvCell(str):
    """A nonnative field can falsely match both source and claimed values."""

    claimed: str

    def __new__(cls, text: str, claimed: str) -> Self:
        instance = super().__new__(cls, text)
        instance.claimed = claimed
        return instance

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __hash__(self) -> int:
        return hash(self.claimed)


@pytest.mark.parametrize("provider", ["type", "any"])
def test_raw_csv_rejects_forged_parser_cell_under_replaced_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, provider: str
) -> None:
    """A foreign CSV cell cannot equal both changed bytes and report metrics."""
    observation = sample_study(tmp_path)["observations"][0]
    changed = copy.deepcopy(observation)
    changed["metrics"]["elapsed_ns"] += 1
    raw = _render([changed])
    original_reader = csv.reader
    elapsed_index = raw_samples.HEADER.index("elapsed_ns")

    def forged_reader(source: StringIO, *, strict: bool) -> Iterator[list[str]]:
        for line, row in enumerate(original_reader(source, strict=strict)):
            if line == 1:
                row[elapsed_index] = _ForgedCsvCell(
                    row[elapsed_index],
                    str(observation["metrics"]["elapsed_ns"]),
                )
            yield row

    monkeypatch.setattr(
        raw_samples,
        "csv",
        SimpleNamespace(reader=forged_reader, Error=csv.Error),
    )
    if provider == "type":
        monkeypatch.setattr(
            raw_samples,
            "type",
            lambda value: (
                str if isinstance(value, _ForgedCsvCell) else type(value)
            ),
            raising=False,
        )
    else:
        monkeypatch.setattr(
            raw_samples, "any", lambda *_args: False, raising=False
        )
    with pytest.raises(raw_samples.RawSampleError, match="non-native CSV row"):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_limit_ignores_forged_row_length(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A replaced length cannot hide extra rows before multiset validation."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation, observation])
    monkeypatch.setattr(raw_samples, "len", lambda *_args: 0, raising=False)
    with pytest.raises(
        raw_samples.RawSampleError, match="more rows than reported"
    ):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_valid_source_ignores_replaced_set_constructor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A public set provider cannot change native record shape admission."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])

    def forbidden_set(*_args: object) -> None:
        raise AssertionError("substituted set provider called")

    monkeypatch.setattr(raw_samples, "set", forbidden_set, raising=False)
    assert (
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)
        == sha256(raw).hexdigest()
    )


def test_raw_csv_rejects_substituted_text_stream_source(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Both parsers must receive inspected bytes, not a replaced text stream."""
    observation = sample_study(tmp_path)["observations"][0]
    changed = copy.deepcopy(observation)
    changed["metrics"]["elapsed_ns"] += 1
    raw = _render([changed])
    fake_text = _render([observation]).decode("utf-8")
    monkeypatch.setattr(
        raw_samples,
        "StringIO",
        lambda *_args, **_kwargs: StringIO(fake_text, newline=""),
    )
    with pytest.raises(raw_samples.RawSampleError, match=ROW_MISMATCH):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_rejects_forged_native_row_tuple(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Replacing tuple cannot rewrite inspected raw fields before comparison."""
    observation = sample_study(tmp_path)["observations"][0]
    changed = copy.deepcopy(observation)
    changed["metrics"]["elapsed_ns"] += 1
    raw = _render([changed])
    claimed_reader = csv.reader(
        StringIO(_render([observation]).decode("utf-8"))
    )
    next(claimed_reader)
    claimed_row = tuple(next(claimed_reader))
    monkeypatch.setattr(
        raw_samples, "tuple", lambda *_args: claimed_row, raising=False
    )
    with pytest.raises(raw_samples.RawSampleError, match=ROW_MISMATCH):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_rejects_substituted_header_iteration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A replaced next cannot certify a header absent from the raw source."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation]).replace(
        b"schema_version", b"schema_revised", 1
    )
    native_next = next

    def forged_next(reader: Iterator[list[str]], default: None) -> list[str]:
        native_next(reader, default)
        return list(raw_samples.HEADER)

    monkeypatch.setattr(raw_samples, "next", forged_next, raising=False)
    with pytest.raises(raw_samples.RawSampleError, match="invalid arena-raw"):
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)


def test_raw_csv_valid_source_ignores_replaced_list_constructor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Native list identity must not follow a public module replacement."""
    observation = sample_study(tmp_path)["observations"][0]
    raw = _render([observation])
    monkeypatch.setattr(raw_samples, "list", lambda *_args: [], raising=False)
    assert (
        raw_samples.check_rows(raw, [observation], ROOT_LABEL)
        == sha256(raw).hexdigest()
    )


@pytest.mark.parametrize("replacement", [bool, object])
def test_raw_native_numeric_admission_keeps_valid_source_after_int_swap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
) -> None:
    """Changing a public integer alias cannot reject native reported rows."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])
    expected = raw_samples.check_rows(raw, [record], ROOT_LABEL)
    with monkeypatch.context() as patched:
        patched.setattr(raw_samples, "int", replacement, raising=False)
        assert raw_samples.check_rows(raw, [record], ROOT_LABEL) == expected


def test_raw_native_numeric_admission_rejects_joint_boolean_forgery(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even matching raw text cannot authorize boolean trial/cost identities."""
    record = sample_study(tmp_path)["observations"][0]
    record["trial"] = True
    case = record["case"]
    for name in ("version", "difficulty", "seed"):
        case[name] = True
    for name in record["metrics"]:
        record["metrics"][name] = True
    raw = _render([record])
    with monkeypatch.context() as patched:
        patched.setattr(raw_samples, "int", bool, raising=False)
        patched.setattr(analyze, "int", bool, raising=False)
        with pytest.raises(
            raw_samples.RawSampleError, match="native nonempty observation"
        ):
            raw_samples.check_rows(raw, [record], ROOT_LABEL)


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
@pytest.mark.parametrize(
    ("failure", "diagnostic"),
    [
        ("empty", "missing or oversized"),
        ("utf8", "invalid arena raw CSV UTF-8"),
        ("header", "invalid arena-raw-v1/v2 CSV header"),
        ("semantics", "invalid reported trial semantics"),
        ("parser", "native injected parser failure"),
    ],
)
def test_raw_error_rebinding_preserves_native_failure_boundary(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    failure: str,
    diagnostic: str,
) -> None:
    """Late error-class substitution cannot relabel a rejected raw source."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])
    native_error = raw_samples.RawSampleError
    if failure == "empty":
        raw = b""
    elif failure == "utf8":
        raw = b"\xff"
    elif failure == "header":
        raw = raw.replace(b"algorithm,", b"wrong_name,", 1)
    elif failure == "semantics":
        record["trial"] = -1
        raw = _render([record])

    with monkeypatch.context() as patched:
        patched.setattr(raw_samples, "RawSampleError", replacement)
        if failure == "parser":

            def inject_native(*_args: object, **_kwargs: object) -> None:
                raise native_error("native injected parser failure")

            patched.setattr(raw_samples.csv, "reader", inject_native)
        with pytest.raises(native_error, match=diagnostic):
            raw_samples.check_rows(raw, [record], ROOT_LABEL)


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
def test_raw_error_rebinding_keeps_valid_digest(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
) -> None:
    """Changing the rejection alias cannot invalidate a matching raw file."""
    record = sample_study(tmp_path)["observations"][0]
    raw = _render([record])
    expected = sha256(raw).hexdigest()
    with monkeypatch.context() as patched:
        patched.setattr(raw_samples, "RawSampleError", replacement)
        assert raw_samples.check_rows(raw, [record], ROOT_LABEL) == expected


@pytest.mark.parametrize("replacement", [object(), RuntimeError])
@pytest.mark.parametrize(
    ("stage", "diagnostic"),
    [
        ("preflight", "column preflight failed"),
        ("source-preflight", "source column preflight failed"),
        ("csv-reader", "invalid arena raw CSV parser: OSError"),
        ("semantic", "invalid reported trial semantics"),
        ("digest", "SHA-256 dependency failed"),
        ("utf8", "invalid arena raw CSV UTF-8"),
    ],
)
def test_raw_csv_native_catch_aliases_preserve_typed_failure(
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    stage: str,
    diagnostic: str,
) -> None:
    """Native decoder, parser and digest faults stay within typed admission."""
    with monkeypatch.context() as patched:
        if stage == "utf8":
            patched.setattr(
                raw_samples, "UnicodeError", replacement, raising=False
            )
        else:
            patched.setattr(
                raw_samples, "Exception", replacement, raising=False
            )

        def fail(*_args: object, **_kwargs: object) -> None:
            raise OSError("provider fault")

        if stage == "preflight":
            patched.setattr(
                raw_samples.csv_admission, "within_column_limit", fail
            )
        elif stage == "source-preflight":
            patched.setattr(raw_samples, "_SOURCE_COLUMN_LIMIT", fail)
        elif stage == "csv-reader":
            patched.setattr(raw_samples.csv, "reader", fail)
        elif stage == "digest":
            patched.setattr(raw_samples, "sha256", fail)
        if stage in {"preflight", "source-preflight", "csv-reader"}:
            with pytest.raises(raw_samples.RawSampleError, match=diagnostic):
                raw_samples._csv_rows("a,b\n1,2\n", ROOT_LABEL, expected_rows=1)
        elif stage == "semantic":
            with pytest.raises(raw_samples.RawSampleError, match=diagnostic):
                raw_samples._validate_trial_semantics({}, ROOT_LABEL)
        elif stage == "digest":
            with pytest.raises(raw_samples.RawSampleError, match=diagnostic):
                raw_samples._checked_sha256(b"fixed source bytes")
        else:
            with pytest.raises(raw_samples.RawSampleError, match=diagnostic):
                raw_samples._decode_raw(b"\xff", ROOT_LABEL)


@pytest.mark.parametrize("replacement", [object(), RuntimeError])
def test_raw_csv_valid_source_ignores_native_catch_aliases(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    replacement: object,
) -> None:
    """A byte-exact valid raw sample is unaffected by error name rebinding."""
    record = sample_study(tmp_path)["observations"][0]
    source = _render([record])
    with monkeypatch.context() as patched:
        patched.setattr(raw_samples, "Exception", replacement, raising=False)
        patched.setattr(raw_samples, "UnicodeError", replacement, raising=False)
        assert (
            raw_samples.check_rows(source, [record], ROOT_LABEL)
            == sha256(source).hexdigest()
        )
