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
#   - Offline reinspection and tamper regressions for retained host-C studies.
# - Must-Not:
#   - Represent native host-C evidence as target compiler verification.
# - Allows:
#   - Inputs: bounded real pinned-Clang studies and injected file drift.
#   - Outputs: exact audit acceptance and failure-mode assertions.
#   - Side effects: ignored pilot directories, removed after tests.
# - Split-When:
#   - A target compiler study needs a different provenance verification suite.
# - Merge-When:
#   - One generic research evidence auditor owns this exact source contract.
# - Summary:
#   - Ensures a later process catches changed files and malformed metadata.
# - Description:
#   - Runs a real paired host-C pilot and checks independent retained admission.
# - Usage:
#   - `pytest benchmarks/arena/tests/test_reference_audit.py`.
# - Defaults:
#   - No retained native binary execution in the default audit.
#

"""Independent host-C retained-study audit and fail-closed CLI checks."""

from __future__ import annotations

from dataclasses import replace
from hashlib import sha256
import json
import shutil
import sys
from types import SimpleNamespace
from typing import Any
from typing import SupportsIndex
from typing import TYPE_CHECKING
from typing import cast
from typing import override

import pytest

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import host_c_oracle
from benchmarks.arena import reference_audit
from benchmarks.arena import reference_study
from benchmarks.arena import report_output
from benchmarks.challenges import generate

if TYPE_CHECKING:
    from collections.abc import Generator
    from pathlib import Path

FAMILY = "arithmetic-dag"
REPETITIONS = 2
OBSERVED_PAIRS = 4
LEVEL_COUNT = 2
STUDY_KIND = "host-c-reference-not-malbolge"
INVALID_STUDY = "host-C reference audit"
RAW_MUTATION = "raw"
MANIFEST_MUTATION = "manifest"
BUNDLE_MUTATION = "bundle"
INDEX_EXTRA = "extra"
INDEX_MISSING = "missing"
INDEX_BAD_TYPE = "bad-type"


@pytest.mark.parametrize("alias", ["type", "bool", "any"])
def test_host_c_audit_options_reject_foreign_flags_under_public_aliases(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Public builtins cannot certify an invalid native replay opt-in."""
    invalid = 1
    options = replace(
        reference_audit.AuditOptions(), replay_oracles=cast("bool", invalid)
    )
    replacements: dict[str, object] = {
        "type": lambda value: bool if value is invalid else type(value),
        "bool": int,
        "any": lambda _items: False,
    }
    monkeypatch.setattr(
        reference_audit, alias, replacements[alias], raising=False
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="exact booleans"
    ):
        reference_audit._admit_options(options)


def test_host_c_audit_options_reject_forged_outer_type(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An unrelated object cannot claim the source audit option type."""
    foreign = SimpleNamespace(
        replay_oracles=False,
        rebuild_binaries=False,
        require_source_commit_object=False,
        require_resource_controls_record=False,
    )
    native_type = type
    monkeypatch.setattr(
        reference_audit,
        "type",
        lambda value: (
            reference_audit.AuditOptions
            if value is foreign
            else native_type(value)
        ),
        raising=False,
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="exact booleans"
    ):
        reference_audit._admit_options(
            cast("reference_audit.AuditOptions", foreign)
        )


@pytest.mark.parametrize("alias", ["type", "bool", "any", "AuditOptions"])
def test_host_c_audit_options_remain_valid_under_public_aliases(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Changing late aliases must not reject original valid audit options."""
    options = reference_audit.AuditOptions(
        replay_oracles=True,
        rebuild_binaries=False,
        require_source_commit_object=True,
        require_resource_controls_record=False,
    )
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    reference_audit._admit_options(options)


@pytest.fixture
def live_pilot() -> Generator[tuple[Path, str]]:
    """Build an actual two-difficulty pinned-Clang host reference study.

    Yields:
        Test-owned retained directory and canonical repo-relative JSON path.

    """
    directory, _ = reference_study.run_study(
        reference_study.StudyPlan(FAMILY, (4, 8), 7, REPETITIONS),
    )
    try:
        yield (
            directory,
            (directory / "study.json")
            .relative_to(
                reference_audit._ROOT,
            )
            .as_posix(),
        )
    finally:
        shutil.rmtree(directory)


def _file_hashes(directory: Path) -> dict[str, str]:
    """Snapshot every retained file, including successful native binaries.

    Returns:
        Relative path to exact source-byte SHA-256 map.

    """
    return {
        path.relative_to(directory).as_posix(): sha256(
            path.read_bytes()
        ).hexdigest()
        for path in directory.rglob("*")
        if path.is_file()
    }


@pytest.mark.parametrize(
    ("field", "invalid"),
    [
        ("replay_oracles", "false"),
        ("replay_oracles", 0),
        ("rebuild_binaries", "no"),
        ("rebuild_binaries", 1),
        ("require_source_commit_object", None),
        ("require_source_commit_object", 1),
        ("require_resource_controls_record", 0),
        ("require_resource_controls_record", object()),
    ],
)
def test_direct_host_c_audit_rejects_nonboolean_options_before_access(
    monkeypatch: pytest.MonkeyPatch,
    field: str,
    invalid: object,
) -> None:
    """Foreign option values must not opt in to native replay or emit claims."""
    options = replace(reference_audit.AuditOptions(), **{field: invalid})

    def forbidden_prefix(*args: object, **kwargs: object) -> str:
        _ = (args, kwargs)
        message = "invalid options reached path and native replay admission"
        raise AssertionError(message)

    monkeypatch.setattr(reference_audit, "_prefix", forbidden_prefix)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="exact booleans"
    ):
        reference_audit.audit(
            ".temp/arena-host-c-study-options/study.json", options=options
        )


@pytest.mark.parametrize("invalid", [None, False, 0, "disabled", object()])
def test_direct_host_c_audit_rejects_foreign_option_container(
    monkeypatch: pytest.MonkeyPatch,
    invalid: object,
) -> None:
    """A non-options object must fail before path or native tool admission."""

    def forbidden_prefix(*args: object, **kwargs: object) -> str:
        _ = (args, kwargs)
        message = "foreign options reached audit path admission"
        raise AssertionError(message)

    monkeypatch.setattr(reference_audit, "_prefix", forbidden_prefix)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="exact booleans"
    ):
        reference_audit.audit(
            ".temp/arena-host-c-study-options/study.json",
            options=cast("reference_audit.AuditOptions", invalid),
        )


def test_audit_reopens_real_study_without_timing_or_file_mutations(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Offline admission independently checks all retained host evidence."""
    directory, relative = live_pilot
    hashes_before = _file_hashes(directory)

    def forbidden(*args: object, **kwargs: object) -> str:
        _ = (args, kwargs)
        message = "audit attempted to run the compiler"
        raise AssertionError(message)

    monkeypatch.setattr(host_c_oracle, "replay_one", forbidden)
    observed = reference_audit.audit(relative)
    assert observed["study"] == relative
    assert observed["host_c_binaries_checked"] == OBSERVED_PAIRS * 2
    assert not observed["host_c_oracle_replayed"]
    assert (
        observed["evidence_preflight"]["raw_rows_matched"] == OBSERVED_PAIRS * 2
    )
    assert (
        observed["evidence_preflight"]["regenerated_challenge_bundles"]
        == LEVEL_COUNT
    )
    assert len(observed["capacity_curve"]) == OBSERVED_PAIRS
    assert observed["scope"].endswith("budget attestation.")
    assert hashes_before == _file_hashes(directory)


def test_audit_can_replay_only_canonical_challenge_oracle(
    live_pilot: tuple[Path, str],
) -> None:
    """Optional native execution is a source oracle check, not target replay."""
    directory, relative = live_pilot
    hashes_before = _file_hashes(directory)
    observed = reference_audit.audit(
        relative, options=reference_audit.AuditOptions(replay_oracles=True)
    )
    preflight = observed["evidence_preflight"]
    assert preflight["host_c_challenge_oracles_replayed"] == LEVEL_COUNT
    assert preflight["host_c_replay_modes"] == ["O0", "O2"]
    assert observed["host_c_oracle_replayed"]
    assert hashes_before == _file_hashes(directory)


@pytest.mark.parametrize(
    "family",
    ("composed-pipeline", "ternary-fold", "pointer-walk", "alias-walk"),
)
def test_strict_host_c_audit_replays_diverse_challenge_families(
    family: str,
) -> None:
    """Independent strict replay remains source-bound beyond arithmetic DAGs."""
    directory, document = reference_study.run_study(
        reference_study.StudyPlan(family, (8,), 23, 1),
    )
    try:
        relative = (
            (directory / "study.json")
            .relative_to(reference_audit._ROOT)
            .as_posix()
        )
        before = _file_hashes(directory)
        report = reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(
                replay_oracles=True,
                rebuild_binaries=True,
                require_source_commit_object=True,
                require_resource_controls_record=True,
            ),
        )
        assert len(document["observations"]) == 2
        assert all(
            row["outcome"] == analyze.VERIFIED
            for row in document["observations"]
        )
        assert report["evidence_preflight"]["raw_rows_matched"] == 2
        assert (
            report["evidence_preflight"]["host_c_challenge_oracles_replayed"]
            == 1
        )
        assert report["host_c_binaries_checked"] == 2
        assert report["host_c_reference_builds_reproduced"] == 2
        assert report["source_commit_object_verified"]
        assert report["resource_controls_record_version"] == 2
        assert before == _file_hashes(directory)
    finally:
        shutil.rmtree(directory)


def _change_json(path: Path, update: str) -> None:
    document = json.loads(path.read_text(encoding="utf-8"))
    study = document["study"]
    first = document["observations"][0]
    changes = {
        "stage": (study, "stage", "malbolge-verified"),
        "toolchain": (study, "toolchain", "unreviewed-compiler"),
        "budget": (study["budget"], "time_ns", study["budget"]["time_ns"] + 1),
        "profile": (study, "target_profile", "malbolge-1998"),
        "verifier": (first, "verifier", "self-certified"),
        "trial": (first, "trial", 99),
        "arm": (first, "algorithm", "candidate-unchecked"),
        "objective": (study, "objectives", list(reversed(study["objectives"]))),
    }
    parent, name, value = changes[update]
    parent[name] = value
    _ = path.write_text(json.dumps(document), encoding="utf-8")


@pytest.mark.parametrize(
    "change",
    [
        "stage",
        "toolchain",
        "budget",
        "profile",
        "verifier",
        "trial",
        "arm",
        "objective",
    ],
)
def test_audit_rejects_retained_study_claim_mutations(
    live_pilot: tuple[Path, str],
    change: str,
) -> None:
    """A producer cannot reclassify host-C results as target performance."""
    directory, relative = live_pilot
    _change_json(directory / "study.json", change)
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


@pytest.mark.parametrize("missing_trial", [0, 1])
def test_audit_rejects_uneven_repetitions_between_difficulties(
    live_pilot: tuple[Path, str],
    missing_trial: int,
) -> None:
    """Paired arms at each level still need one common source-run trial plan."""
    directory, relative = live_pilot
    path = directory / "study.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    document["observations"] = [
        row
        for row in document["observations"]
        if not (
            row["case"]["difficulty"] == 8 and row["trial"] == missing_trial
        )
    ]
    # The generic arena legitimately accepts different sample sizes per level.
    # The host-C producer cannot create this plan: every level uses 2 trials.
    _ = analyze.analyze(analyze.parse_document(json.dumps(document)))
    _ = path.write_text(json.dumps(document), encoding="utf-8")
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="same trials at every difficulty",
    ):
        reference_audit.audit(relative)


def test_host_c_audit_rejects_rekeyed_native_trial_artifacts(
    live_pilot: tuple[Path, str],
) -> None:
    """Matching file digests cannot legitimize a foreign producer filename."""
    directory, relative = live_pilot
    study_path = directory / "study.json"
    study = json.loads(study_path.read_text(encoding="utf-8"))
    row = study["observations"][0]
    original_manifest = row["experiment_manifest"]
    original_raw = row["raw_sample"]
    old_stem = original_manifest.rsplit("/", maxsplit=1)[1].removesuffix(
        ".toml"
    )
    new_stem = f"forged-{old_stem}"
    new_manifest = original_manifest.replace(old_stem, new_stem)
    new_raw = original_raw.replace(old_stem, new_stem)
    old_manifest_path = reference_audit._ROOT / original_manifest
    manifest_source = old_manifest_path.read_text(encoding="utf-8")
    assert manifest_source.count(original_raw) == 1
    _ = old_manifest_path.rename(reference_audit._ROOT / new_manifest)
    _ = (reference_audit._ROOT / new_manifest).write_text(
        manifest_source.replace(original_raw, new_raw), encoding="utf-8"
    )
    _ = (reference_audit._ROOT / original_raw).rename(
        reference_audit._ROOT / new_raw
    )
    artifacts_path = directory / "artifacts.json"
    artifacts = json.loads(artifacts_path.read_text(encoding="utf-8"))
    artifact = artifacts.pop(original_manifest)
    old_binary = reference_audit._ROOT / artifact["path"]
    artifact["path"] = artifact["path"].replace(old_stem, new_stem)
    _ = old_binary.rename(reference_audit._ROOT / artifact["path"])
    artifacts[new_manifest] = artifact
    _ = artifacts_path.write_text(json.dumps(artifacts), encoding="utf-8")
    row["experiment_manifest"] = new_manifest
    row["raw_sample"] = new_raw
    _ = study_path.write_text(json.dumps(study), encoding="utf-8")

    # Every generic identity, raw-row, binary digest and budget remains valid.
    admitted = analyze.parse_document(json.dumps(study))
    _ = analyze.analyze(admitted)
    linked = evidence.validate_links(
        admitted,
        reference_audit._ROOT,
        policy=evidence.EvidencePolicy(
            require_trial_run_identity=True,
            require_budget_agreement=True,
            challenge_root=f"{directory.relative_to(reference_audit._ROOT)}/bundles",
        ),
    )
    assert linked["raw_rows_matched"] == OBSERVED_PAIRS * 2
    assert reference_study.check_retained_artifacts(study, artifacts) == (
        OBSERVED_PAIRS * 2
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="trial paths differ from native producer",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "field", ["question", "hypothesis", "rejection_observation"]
)
def test_host_c_reference_rejects_forged_fixed_research_claim(
    live_pilot: tuple[Path, str],
    field: str,
) -> None:
    """A native reference study cannot silently substitute its experiment."""
    directory, relative = live_pilot
    path = directory / "study.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    document["study"][field] = "An unrelated research question on native C."
    _ = analyze.analyze(analyze.parse_document(json.dumps(document)))
    _ = path.write_text(json.dumps(document), encoding="utf-8")
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="producer research claims",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize("mutation", ["raw", "manifest", "bundle", "binary"])
def test_audit_rejects_retained_file_tampering(
    live_pilot: tuple[Path, str],
    mutation: str,
) -> None:
    """Raw data, run metadata, challenges, and native bytes are rechecked."""
    directory, relative = live_pilot
    if mutation == RAW_MUTATION:
        path = next((directory / "raw").glob("*.csv"))
        with path.open("ab") as writer:
            _ = writer.write(b"forged\n")
    elif mutation == MANIFEST_MUTATION:
        path = next((directory / "runs").glob("*.toml"))
        _ = path.write_text(
            path.read_text().replace(
                'outcome = "success"',
                'outcome = "tool-failure"',
            ),
            encoding="utf-8",
        )
    elif mutation == BUNDLE_MUTATION:
        path = next((directory / "bundles").rglob("oracle.bin"))
        _ = path.write_bytes(b"\x00\x00\x00\x00")
    else:
        path = next((directory / "candidates").iterdir())
        _ = path.write_bytes(path.read_bytes() + b"malformed")
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "mutation", ["extra", "missing", "bad-type", "bad-shape"]
)
def test_audit_rejects_forged_artifact_index(
    live_pilot: tuple[Path, str],
    mutation: str,
) -> None:
    """Malformed JSON types or unlinked success binaries cannot be admitted."""
    directory, relative = live_pilot
    path = directory / "artifacts.json"
    document = json.loads(path.read_text())
    key = next(iter(document))
    if mutation == INDEX_EXTRA:
        document["forged"] = document[key].copy()
    elif mutation == INDEX_MISSING:
        _ = document.pop(key)
    elif mutation == INDEX_BAD_TYPE:
        document[key] = ["not-an-artifact"]
    else:
        document[key]["unregistered"] = 2
    _ = path.write_text(json.dumps(document), encoding="utf-8")
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


class _ForeignIndexKey(str):
    """A claimed JSON mapping key with hostile string equality."""

    def __eq__(self, _: object) -> bool:
        raise AssertionError("foreign artifact index key equality executed")

    __hash__ = str.__hash__


class _ForeignIndexMap(dict):
    """A mapping subclass which must not be used as a canonical JSON map."""

    def __len__(self) -> int:
        raise AssertionError("foreign artifact index map length executed")

    def __iter__(self) -> Any:
        raise AssertionError("foreign artifact index map iteration executed")


@pytest.mark.parametrize(
    "kind", ["root-map", "root-key", "entry-map", "entry-key"]
)
def test_direct_artifact_index_rejects_foreign_container_or_keys(
    kind: str,
) -> None:
    """Caller-defined JSON equality, size and iteration are not authority."""
    name = "runs/one.toml"
    entry = {"path": "candidates/one", "sha256": "a" * 64}
    source: dict[str, Any] = {name: entry}
    if kind == "root-map":
        source = _ForeignIndexMap(source)
    elif kind == "root-key":
        source = {_ForeignIndexKey(name): entry}
    elif kind == "entry-map":
        source = {name: _ForeignIndexMap(entry)}
    else:
        value = entry.pop("path")
        entry[_ForeignIndexKey("path")] = value
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="artifact index"
    ):
        reference_audit._check_artifact_index(source, {"observations": [{}]})


def test_direct_artifact_index_accepts_native_record() -> None:
    """Native identity maps remain usable after exact admission."""
    source = {
        "runs/one.toml": {
            "path": "candidates/one",
            "sha256": "a" * 64,
        }
    }
    assert (
        reference_audit._check_artifact_index(source, {"observations": [{}]})
        == source
    )


@pytest.mark.parametrize(
    "relative",
    [
        "/absolute/study.json",
        "../study.json",
        ".temp/study.json",
        ".temp/other/study.json",
        ".temp/arena-host-c-study-a/other.json",
        ".temp/arena-host-c-study-a/../study.json",
        ".temp/arena-host-c-study-/.json",
    ],
)
def test_audit_rejects_noncanonical_or_unowned_study_path(
    relative: str,
) -> None:
    """Admission cannot be pointed at arbitrary repository or user files."""
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


def test_cli_emits_checked_json_or_no_output_on_failure(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Operator report is all-or-failure for the validation boundary."""
    directory, relative = live_pilot
    monkeypatch.setattr(sys, "argv", ["reference-audit", relative])
    assert reference_audit.main() == 0
    observed = json.loads(capsys.readouterr().out)
    assert observed["host_c_binaries_checked"] == OBSERVED_PAIRS * 2
    _change_json(directory / "study.json", "stage")
    with pytest.raises(SystemExit, match="2"):
        reference_audit.main()
    captured = capsys.readouterr()
    assert not captured.out
    assert INVALID_STUDY in captured.err


def test_independent_rebuild_matches_all_retained_host_reference_binaries(
    live_pilot: tuple[Path, str],
) -> None:
    """Fresh native output reproduces each recorded binary byte-for-byte."""
    directory, relative = live_pilot
    before = _file_hashes(directory)
    report = reference_audit.audit(
        relative, options=reference_audit.AuditOptions(rebuild_binaries=True)
    )
    assert report["host_c_binaries_checked"] == OBSERVED_PAIRS * 2
    assert report["host_c_reference_builds_reproduced"] == OBSERVED_PAIRS
    assert before == _file_hashes(directory)


def test_forged_binary_and_updated_digest_cannot_pass_rebuild_audit(
    live_pilot: tuple[Path, str],
) -> None:
    """A producer-controlled digest alone cannot prove source provenance."""
    directory, relative = live_pilot
    index_path = directory / "artifacts.json"
    metadata = json.loads(index_path.read_text(encoding="utf-8"))
    name = next(iter(metadata))
    binary = reference_audit._ROOT / metadata[name]["path"]
    altered = bytearray(binary.read_bytes())
    altered[-1] ^= 1
    _ = binary.write_bytes(altered)
    metadata[name]["sha256"] = sha256(altered).hexdigest()
    _ = index_path.write_text(json.dumps(metadata), encoding="utf-8")
    assert reference_audit.audit(relative)["host_c_binaries_checked"] == (
        OBSERVED_PAIRS * 2
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="canonical rebuilt C",
    ):
        reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(rebuild_binaries=True),
        )


def test_source_rebuild_failure_is_a_report_failure_not_a_passing_check(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An independent compiler failure cannot yield a positive audit count."""
    _, relative = live_pilot

    def rejected(
        identity: object,
        mode: str,
    ) -> bytes:
        _ = (identity, mode)
        message = "injected independent compiler failure"
        raise host_c_oracle.HostOracleError(message)

    monkeypatch.setattr(host_c_oracle, "rebuild_reference", rejected)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="compiler failure",
    ):
        reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(rebuild_binaries=True),
        )


def test_cli_rebuild_output_checks_native_artifact_reproducibility(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The explicit flag emits independently built source provenance counts."""
    _, relative = live_pilot
    monkeypatch.setattr(
        sys,
        "argv",
        ["reference-audit", relative, "--rebuild-binaries"],
    )
    assert reference_audit.main() == 0
    report = json.loads(capsys.readouterr().out)
    assert report["host_c_reference_builds_reproduced"] == OBSERVED_PAIRS
    assert report["host_c_binaries_checked"] == OBSERVED_PAIRS * 2
    assert not report["host_c_oracle_replayed"]


@pytest.mark.parametrize("mode", ["-O3", "-invalid", ""])
def test_native_rebuild_refuses_unsupported_compiler_mode(mode: str) -> None:
    """Rebuilds cannot be steered into arbitrary compiler flags."""
    identity = generate.ChallengeIdentity(
        FAMILY,
        1,
        7,
        reference_study.PROFILE,
        4,
    )
    with pytest.raises(
        host_c_oracle.HostOracleError, match="optimization mode"
    ):
        _ = host_c_oracle.rebuild_reference(identity, mode)


GIT_HASH_WIDTH = 40
RSS_CONTROL_SCHEMA = 2
MISSING_RECORD_FIELD = "no-field"
LINKED_RECORD = "symlink"
RESOURCE_RECORD_ERROR = "resource-control record"
FAKE_SOURCE_COMMIT = "f" * GIT_HASH_WIDTH
OPTIMIZED_MODE = "-O2"
INJECTED_SANITIZED = "injected linker?failed?with nonascii ?"
LINE_BREAK = "\n"
FAILURE_MISSING = "missing"
FAILURE_NO_ENTRY = "no-entry"
FAILURE_INVENTED = "invented"
FAILURE_INVALID_SIZE = "invalid-size"


def _rewrite_manifest_commit(directory: Path, old: str, new: str) -> None:
    for filename in (directory / "runs").glob("*.toml"):
        content = filename.read_text(encoding="utf-8")
        _ = filename.write_text(
            content.replace(f'commit = "{old}"', f'commit = "{new}"'),
            encoding="utf-8",
        )


def test_all_reported_trials_share_one_source_commit(
    live_pilot: tuple[Path, str],
) -> None:
    """A fabricated single-run commit cannot hide among otherwise valid runs."""
    directory, relative = live_pilot
    healthy = reference_audit.audit(relative)
    assert len(healthy["recorded_source_commit"]) == GIT_HASH_WIDTH
    assert not healthy["source_commit_object_verified"]
    manifest = next((directory / "runs").glob("*.toml"))
    content = manifest.read_text(encoding="utf-8")
    _ = manifest.write_text(
        content.replace(
            f'commit = "{healthy["recorded_source_commit"]}"',
            f'commit = "{FAKE_SOURCE_COMMIT}"',
        ),
        encoding="utf-8",
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="disagree on source commit",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    ("old", "new"),
    [
        (
            'implementation = "benchmarks/arena/reference_study.py"',
            'implementation = "benchmarks/arena/foreign_study.py"',
        ),
        (
            'configuration = "benchmarks/arena/README.md"',
            'configuration = "benchmarks/arena/foreign.md"',
        ),
        ('method_class = "benchmarking"', 'method_class = "engineering"'),
        ('accelerator = "none"', 'accelerator = "cuda"'),
    ],
)
def test_host_c_audit_rejects_foreign_run_manifest_provenance(
    live_pilot: tuple[Path, str],
    old: str,
    new: str,
) -> None:
    """Valid research metadata may still contradict this native producer."""
    directory, relative = live_pilot
    path = next((directory / "runs").glob("*.toml"))
    source = path.read_text(encoding="utf-8")
    assert source.count(old) == 1
    _ = path.write_text(source.replace(old, new), encoding="utf-8")
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="producer provenance",
    ):
        reference_audit.audit(relative)


def test_host_c_audit_rejects_foreign_recorded_output_root(
    live_pilot: tuple[Path, str],
) -> None:
    """The recorded run-output root must be this exact local study."""
    directory, relative = live_pilot
    path = next((directory / "runs").glob("*.toml"))
    source = path.read_text(encoding="utf-8")
    old = f'output = "{directory.relative_to(reference_audit._ROOT)}"'
    assert source.count(old) == 1
    _ = path.write_text(
        source.replace(old, 'output = "benchmarks/arena/foreign"'),
        encoding="utf-8",
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="producer provenance",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "mutation_point", ["after_preflight", "after_analysis"]
)
def test_host_c_audit_rejects_manifest_drift_between_checks(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    mutation_point: str,
) -> None:
    """A later reread must not change the preflight-approved Git provenance."""
    directory, relative = live_pilot
    original_commit = reference_audit.audit(relative)["recorded_source_commit"]
    assert original_commit != FAKE_SOURCE_COMMIT

    def replace_commits() -> None:
        _rewrite_manifest_commit(directory, original_commit, FAKE_SOURCE_COMMIT)

    if mutation_point == "after_preflight":
        preflight = evidence.validate_links

        def mutate_after_preflight(
            document: dict[str, Any],
            root: Path,
            *,
            policy: evidence.EvidencePolicy,
            _snapshot_out: list[Any] | None = None,
        ) -> dict[str, Any]:
            result = preflight(
                document, root, policy=policy, _snapshot_out=_snapshot_out
            )
            replace_commits()
            return result

        monkeypatch.setattr(evidence, "validate_links", mutate_after_preflight)
    else:
        analyze_report = analyze.analyze

        def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
            result = analyze_report(document)
            replace_commits()
            return result

        monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)

    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"manifest.*changed"
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "mutation_point", ["after_preflight", "after_analysis"]
)
def test_host_c_audit_rejects_study_json_rewrite_during_audit(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    mutation_point: str,
) -> None:
    """Report admission must use the same study JSON the caller supplied."""
    directory, relative = live_pilot
    original_question = reference_audit.PRODUCER_RESEARCH_CLAIMS["question"]

    def rewrite_study() -> None:
        path = directory / "study.json"
        document = json.loads(path.read_text(encoding="utf-8"))
        assert document["study"]["question"] == original_question
        document["study"]["question"] = "forged research question"
        _ = path.write_text(json.dumps(document), encoding="utf-8")

    if mutation_point == "after_preflight":
        preflight = evidence.validate_links

        def mutate_after_preflight(
            document: dict[str, Any],
            root: Path,
            *,
            policy: evidence.EvidencePolicy,
            _snapshot_out: list[Any] | None = None,
        ) -> dict[str, Any]:
            checked = preflight(
                document, root, policy=policy, _snapshot_out=_snapshot_out
            )
            rewrite_study()
            return checked

        monkeypatch.setattr(evidence, "validate_links", mutate_after_preflight)
    else:
        analyze_report = analyze.analyze

        def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
            report = analyze_report(document)
            rewrite_study()
            return report

        monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)

    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"study JSON.*changed"
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "mutation_point", ["after_binary_check", "after_analysis"]
)
def test_host_c_audit_rejects_retained_binary_rewrite_during_audit(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    mutation_point: str,
) -> None:
    """An admitted native artifact cannot drift before the audit reports it."""
    directory, relative = live_pilot
    executable = next((directory / "candidates").iterdir())

    def rewrite_executable() -> None:
        _ = executable.write_bytes(executable.read_bytes() + b"forged")

    if mutation_point == "after_binary_check":
        check_artifacts = reference_study.check_retained_artifacts
        called = False

        def mutate_after_check(
            document: dict[str, Any], artifacts: dict[str, dict[str, str]]
        ) -> int:
            nonlocal called
            result = check_artifacts(document, artifacts)
            if not called:
                called = True
                rewrite_executable()
            return result

        monkeypatch.setattr(
            reference_study, "check_retained_artifacts", mutate_after_check
        )
    else:
        analyze_report = analyze.analyze

        def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
            result = analyze_report(document)
            rewrite_executable()
            return result

        monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)

    with pytest.raises(
        reference_audit.ReferenceAuditError, match="retained executable differs"
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "sidecar",
    [
        "artifacts",
        "failures",
        "resource-controls",
        "removed-failures",
        "new-failures",
    ],
)
def test_host_c_audit_rejects_sidecar_drift_after_analysis(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    sidecar: str,
) -> None:
    """Reports cannot outlive the exact metadata bytes used at admission."""
    directory, relative = live_pilot
    failure_path = directory / "failures.json"
    if sidecar == "new-failures":
        failure_path.unlink()
    original_analyze = analyze.analyze

    def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
        report = original_analyze(document)
        if sidecar == "removed-failures":
            failure_path.unlink()
        elif sidecar == "new-failures":
            _ = failure_path.write_text(
                json.dumps({
                    "schema_version": 1,
                    "failures": {"forged": "failed"},
                }),
                encoding="utf-8",
            )
        else:
            path = directory / f"{sidecar}.json"
            retained = json.loads(path.read_text(encoding="utf-8"))
            if sidecar == "artifacts":
                first = next(iter(retained.values()))
                first["sha256"] = "0" * 64
            elif sidecar == "failures":
                retained["failures"]["forged"] = "failed"
            else:
                retained["cpu_seconds"] += 1
            _ = path.write_text(json.dumps(retained), encoding="utf-8")
        return report

    monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match=r"sidecar.*changed during audit",
    ):
        reference_audit.audit(relative)


class _ForeignSidecarReaderError(IndexError):
    """A substituted dependency exception cannot render its own diagnostic."""

    def __str__(self) -> str:
        raise AssertionError("foreign retained sidecar exception formatted")


class _HostileDetailValue:
    """Foreign exception payload with a prohibited formatting hook."""

    def __str__(self) -> str:
        raise AssertionError("foreign audit diagnostic payload formatted")


@pytest.mark.parametrize("alias", ["type", "str", "len", "ValueError"])
def test_host_c_error_detail_preserves_native_message_under_alias_swaps(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Original native errors retain readable diagnostics after late changes."""
    error = ValueError("source detail")
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    assert reference_audit._safe_error_detail(error) == "source detail"


def test_host_c_error_detail_rejects_foreign_value_under_replaced_str(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A caller-owned object must not enter an allegedly native error string."""
    error = ValueError(_HostileDetailValue())
    monkeypatch.setattr(
        reference_audit, "str", _HostileDetailValue, raising=False
    )
    assert reference_audit._safe_error_detail(error) == "ValueError"


def test_host_c_error_detail_rejects_wrong_argument_count_under_replaced_len(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An extra exception argument cannot be hidden by a public len alias."""
    error = ValueError("wrongly trusted", "extra")
    monkeypatch.setattr(reference_audit, "len", lambda _items: 1, raising=False)
    assert reference_audit._safe_error_detail(error) == "ValueError"


def test_host_c_error_detail_rejects_boolean_errno_under_replaced_int(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Error number formatting requires the original native integer type."""
    error = OSError(True, "wrongly trusted")
    monkeypatch.setattr(reference_audit, "int", bool, raising=False)
    assert reference_audit._safe_error_detail(error) == type(error).__name__


@pytest.mark.parametrize("alias", ["type", "ValueError", "ReferenceAuditError"])
def test_host_c_error_detail_rejects_foreign_class_spoof(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Late class substitution cannot promote foreign exception text."""
    error = _ForeignSidecarReaderError("untrusted detail")
    if alias == "type":
        native_type = type
        replacement: object = lambda value: (
            ValueError if value is error else native_type(value)
        )
    else:
        replacement = _ForeignSidecarReaderError
    monkeypatch.setattr(reference_audit, alias, replacement, raising=False)
    assert (
        reference_audit._safe_error_detail(error)
        == "_ForeignSidecarReaderError"
    )


@pytest.mark.parametrize(
    "fault_type",
    [ValueError, RuntimeError, TypeError, _ForeignSidecarReaderError],
)
def test_late_host_c_sidecar_read_faults_remain_typed(
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """A failed late read must not publish an untyped audit exception."""
    fault = fault_type("unanticipated sidecar reread failure")

    def fail_read(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise fault

    monkeypatch.setattr(evidence, "read_bounded_regular", fail_read)
    prefix = ".temp/arena-host-c-study-failure"
    fingerprints: dict[str, bytes | None] = {
        f"{prefix}/{leaf}": b"original"
        for leaf in (
            reference_audit.ARTIFACT_LEAF,
            reference_audit.FAILURES_LEAF,
            reference_audit.RESOURCE_CONTROLS_LEAF,
        )
    }
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="sidecar changed during audit",
    ) as caught:
        reference_audit._require_unchanged_sidecars(prefix, fingerprints)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize(
    "fault_type", [ValueError, RuntimeError, _ForeignSidecarReaderError]
)
def test_absent_host_c_sidecar_probe_faults_remain_typed(
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Inaccessible formerly missing sidecars fail without raw host errors."""
    fault = fault_type("unanticipated sidecar absence probe")

    class FailingPath:
        def lstat(self) -> None:
            raise fault

    class FailingRoot:
        def __truediv__(self, _: str) -> FailingPath:
            return FailingPath()

    monkeypatch.setattr(reference_audit, "_ROOT", FailingRoot())
    prefix = ".temp/arena-host-c-study-absent-probe"
    fingerprints: dict[str, bytes | None] = {
        f"{prefix}/{reference_audit.ARTIFACT_LEAF}": None,
    }
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="sidecar changed during audit",
    ) as caught:
        reference_audit._require_unchanged_sidecars(prefix, fingerprints)
    assert caught.value.__cause__ is fault


class _ForgedAbsentSidecarError(FileNotFoundError):
    """A foreign subclass must not certify that a sidecar was missing."""

    @override
    def __str__(self) -> str:
        raise AssertionError("foreign absence exception was formatted")


def test_missing_sidecar_probe_does_not_trust_foreign_file_not_found(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged missing-file subclass cannot bypass a late sidecar recheck."""
    fault = _ForgedAbsentSidecarError("forged missing optional sidecar")

    class FailingPath:
        def lstat(self) -> None:
            raise fault

    class FailingRoot:
        def __truediv__(self, relative: str) -> FailingPath:
            del relative
            return FailingPath()

    monkeypatch.setattr(reference_audit, "_ROOT", FailingRoot())
    admitted = b"previously admitted artifact index"
    monkeypatch.setattr(
        reference_audit,
        "_read_bounded_evidence",
        lambda *_args, **_kw: admitted,
    )
    prefix = ".temp/arena-host-c-study-forged-absence"
    fingerprints: dict[str, bytes | None] = {
        f"{prefix}/{reference_audit.ARTIFACT_LEAF}": sha256(admitted).digest(),
        f"{prefix}/{reference_audit.FAILURES_LEAF}": None,
        f"{prefix}/{reference_audit.RESOURCE_CONTROLS_LEAF}": None,
    }
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="sidecar changed during audit",
    ) as caught:
        reference_audit._require_unchanged_sidecars(prefix, fingerprints)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize(
    "source",
    ["raw", "program.c", "oracle.bin", "manifest.json"],
)
def test_host_c_audit_rejects_linked_source_drift_after_analysis(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    source: str,
) -> None:
    """A preflight-approved raw row or bundle cannot change before reporting."""
    directory, relative = live_pilot
    path = (
        next((directory / "raw").glob("*.csv"))
        if source == "raw"
        else next((directory / "bundles").rglob(source))
    )
    original_analyze = analyze.analyze

    def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
        report = original_analyze(document)
        original = path.read_bytes()
        _ = path.write_bytes(bytes([original[0] ^ 1]) + original[1:])
        return report

    monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match=r"raw CSV changed|challenge bundle changed",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize("folder", ["runs", "raw", "candidates"])
@pytest.mark.parametrize("injection_point", ["before_audit", "after_analysis"])
def test_host_c_audit_rejects_unindexed_trial_file_inventory(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    folder: str,
    injection_point: str,
) -> None:
    """An extra run, raw sample, or binary cannot be hidden in the study."""
    directory, relative = live_pilot
    leaf = {
        "runs": "unindexed-run.toml",
        "raw": "unindexed-sample.csv",
        "candidates": "unindexed-binary",
    }[folder]
    path = directory / folder / leaf

    def introduce_extra_file() -> None:
        _ = path.write_bytes(b"foreign trial evidence")

    if injection_point == "before_audit":
        introduce_extra_file()
    else:
        original_analyze = analyze.analyze

        def mutate_after_analysis(document: dict[str, Any]) -> dict[str, Any]:
            report = original_analyze(document)
            introduce_extra_file()
            return report

        monkeypatch.setattr(analyze, "analyze", mutate_after_analysis)

    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="unregistered host-C trial file",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "invalid",
    [
        True,
        0,
        b"/usr/bin/git",
        "",
        "git",
        "../git",
        "/usr/bin/git\0bad",
        "\ud800",
    ],
    ids=[
        "boolean",
        "integer",
        "bytes",
        "empty",
        "relative",
        "parent",
        "nul",
        "unicode",
    ],
)
def test_audit_git_resolver_rejects_noncanonical_paths_before_launch(
    monkeypatch: pytest.MonkeyPatch, invalid: object
) -> None:
    """A malformed host Git path cannot attest a recorded commit object."""

    def forbidden(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("malformed Git path launched a host tool")

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_args, **_kwargs: invalid
    )
    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="Git executable"
    ):
        reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize(
    "kind", ["symlink", "directory", "missing", "non-executable"]
)
def test_audit_git_resolver_requires_physical_executable_before_launch(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A redirected or non-executable Git path cannot attest source commits."""
    fake = tmp_path / "candidate-git"
    if kind == "symlink":
        fake.symlink_to(sys.executable)
    elif kind == "directory":
        fake.mkdir()
    elif kind == "non-executable":
        _ = fake.write_bytes(b"not an executable")
        fake.chmod(0o644)

    def forbidden(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("unadmitted Git path reached child launch")

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(fake)
    )
    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    diagnostic = (
        "path inspection" if kind == "missing" else "physical executable"
    )
    with pytest.raises(reference_audit.ReferenceAuditError, match=diagnostic):
        reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize("operation", ["lstat", "access"])
@pytest.mark.parametrize(
    "failure_type",
    [
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        IndexError,
        OverflowError,
        Exception,
    ],
)
def test_audit_git_executable_inspection_faults_are_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    failure_type: type[Exception],
) -> None:
    """Host Git binary metadata and permissions remain typed audit evidence."""
    fake = tmp_path / "candidate-git"
    _ = fake.write_bytes(b"test executable")
    fake.chmod(0o755)
    fault = failure_type("injected Git executable inspection failure")
    original_lstat = type(fake).lstat
    original_access = reference_audit.os.access

    def broken_lstat(path: Path) -> object:
        if path == fake:
            raise fault
        return original_lstat(path)

    def broken_access(path: str, mode: int) -> bool:
        if str(path) == str(fake):
            raise fault
        return original_access(path, mode)

    def forbidden(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("faulty Git executable reached child launch")

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(fake)
    )
    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    if operation == "lstat":
        monkeypatch.setattr(type(fake), "lstat", broken_lstat)
    else:
        monkeypatch.setattr(reference_audit.os, "access", broken_access)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="path inspection"
    ) as caught:
        reference_audit._require_git_commit("0" * 40)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize(
    "failure_type",
    [
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        IndexError,
        OverflowError,
        Exception,
    ],
)
def test_audit_git_resolver_fault_is_typed(
    monkeypatch: pytest.MonkeyPatch, failure_type: type[Exception]
) -> None:
    """Host resolver faults retain a typed audit error and original cause."""

    def broken(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise failure_type("injected audit Git lookup failure")

    monkeypatch.setattr(reference_audit.shutil, "which", broken)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="Git lookup"
    ) as error:
        reference_audit._require_git_commit("0" * 40)
    assert type(error.value.__cause__) is failure_type


@pytest.mark.parametrize(
    "failure_type",
    [
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        IndexError,
        OverflowError,
        Exception,
        reference_audit.sp.SubprocessError,
    ],
)
def test_audit_git_runner_fault_is_typed(
    monkeypatch: pytest.MonkeyPatch, failure_type: type[Exception]
) -> None:
    """Unexpected host execution errors cannot leak through optional audit."""

    def broken(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise failure_type("injected audit Git process failure")

    monkeypatch.setattr(reference_audit.sp, "run", broken)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="object lookup"
    ) as error:
        reference_audit._require_git_commit("0" * 40)
    assert type(error.value.__cause__) is failure_type


def test_audit_git_runner_rejects_foreign_result_before_accessor(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A returned process receipt cannot run a hostile property accessor."""

    class OpaqueError(Exception):
        def __str__(self) -> str:
            raise AssertionError("foreign Git receipt formatter executed")

    fault = OpaqueError("process response fault")

    accessed = False

    class BadCompleted:
        @property
        def returncode(self) -> int:
            nonlocal accessed
            accessed = True
            raise fault

    monkeypatch.setattr(
        reference_audit.sp, "run", lambda *_args, **_kwargs: BadCompleted()
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="local Git commit object",
    ):
        reference_audit._require_git_commit("0" * 40)
    assert not accessed


@pytest.mark.parametrize(
    ("returncode", "stdout"),
    [
        (None, b"commit"),
        (False, b"commit"),
        ("0", b"commit"),
        (0, None),
        (0, "commit"),
        (0, object()),
    ],
)
def test_audit_git_rejects_noncanonical_process_receipt(
    monkeypatch: pytest.MonkeyPatch, returncode: object, stdout: object
) -> None:
    """Malformed child return fields cannot impersonate a Git commit receipt."""

    def fake_run(*args: object, **kwargs: object) -> object:
        del args, kwargs
        return type(
            "FakeCompleted", (), {"returncode": returncode, "stdout": stdout}
        )()

    monkeypatch.setattr(reference_audit.sp, "run", fake_run)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


def test_opt_in_git_object_check_rejects_missing_recorded_commit(
    live_pilot: tuple[Path, str],
) -> None:
    """Cross-file agreement alone does not authenticate claimed Git objects."""
    directory, relative = live_pilot
    healthy = reference_audit.audit(relative)
    _rewrite_manifest_commit(
        directory,
        healthy["recorded_source_commit"],
        FAKE_SOURCE_COMMIT,
    )
    unchecked = reference_audit.audit(relative)
    assert unchecked["recorded_source_commit"] == FAKE_SOURCE_COMMIT
    assert not unchecked["source_commit_object_verified"]
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="local Git commit object",
    ):
        reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(
                require_source_commit_object=True
            ),
        )


def test_opt_in_git_object_check_admits_original_real_source_commit(
    live_pilot: tuple[Path, str],
) -> None:
    """An existing real source revision remains admissible after HEAD moves."""
    _, relative = live_pilot
    checked = reference_audit.audit(
        relative,
        options=reference_audit.AuditOptions(require_source_commit_object=True),
    )
    assert checked["source_commit_object_verified"]
    assert len(checked["recorded_source_commit"]) == GIT_HASH_WIDTH


def test_source_commit_object_check_requires_installed_git(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Unavailable Git cannot impersonate successful source-object review."""
    _, relative = live_pilot
    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_args, **_kwargs: None
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="requires local Git",
    ):
        reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(
                require_source_commit_object=True
            ),
        )


def test_cli_source_commit_object_flag_emits_checked_provenance(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Strict post-run CLI preserves the commit-identity audit result."""
    _, relative = live_pilot
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "reference-audit",
            relative,
            "--require-source-commit-object",
        ],
    )
    assert reference_audit.main() == 0
    report = json.loads(capsys.readouterr().out)
    assert report["source_commit_object_verified"]
    assert len(report["recorded_source_commit"]) == GIT_HASH_WIDTH


@pytest.fixture
def failed_pilot(
    monkeypatch: pytest.MonkeyPatch,
) -> Generator[tuple[Path, str]]:
    """Retain one real host-C successful arm and one failed O2 attempt.

    Yields:
        Failed-study directory and canonical study path for audit tampering.

    """
    original = host_c_oracle.measure_reference

    def fail_o2(
        identity: generate.ChallengeIdentity,
        mode: str,
    ) -> host_c_oracle.ReferenceMeasurement:
        if mode == OPTIMIZED_MODE:
            message = "injected linker\nfailed\twith nonascii é"
            raise host_c_oracle.HostOracleError(message)
        return original(identity, mode)

    monkeypatch.setattr(host_c_oracle, "measure_reference", fail_o2)
    directory, _ = reference_study.run_study(
        reference_study.StudyPlan(FAMILY, (4,), 7, 1),
    )
    try:
        yield (
            directory,
            (directory / "study.json")
            .relative_to(
                reference_audit._ROOT,
            )
            .as_posix(),
        )
    finally:
        shutil.rmtree(directory)


def test_failed_native_attempt_retains_bounded_diagnostic_provenance(
    failed_pilot: tuple[Path, str],
) -> None:
    """Failure outcome must have an exact separate printable diagnostic map."""
    directory, relative = failed_pilot
    source = json.loads((directory / "failures.json").read_text())
    assert source["schema_version"] == 1
    assert len(source["failures"]) == 1
    message = next(iter(source["failures"].values()))
    assert INJECTED_SANITIZED in message
    assert LINE_BREAK not in message
    result = reference_audit.audit(relative)
    assert result["host_c_failure_diagnostics_checked"] == 1
    assert result["host_c_binaries_checked"] == 1


@pytest.mark.parametrize(
    "tamper",
    ["missing", "no-entry", "invented", "invalid-size", "bad-schema"],
)
def test_audit_rejects_forged_or_missing_failure_diagnostics(
    failed_pilot: tuple[Path, str],
    tamper: str,
) -> None:
    """Recorded failures must not lose their negative-evidence explanations."""
    directory, relative = failed_pilot
    path = directory / "failures.json"
    if tamper == FAILURE_MISSING:
        path.unlink()
    else:
        record = json.loads(path.read_text())
        if tamper == FAILURE_NO_ENTRY:
            record["failures"] = {}
        elif tamper == FAILURE_INVENTED:
            record["failures"]["forged-run"] = "forged"
        elif tamper == FAILURE_INVALID_SIZE:
            name = next(iter(record["failures"]))
            record["failures"][name] = "x" * 300
        else:
            record["schema_version"] = 2
        _ = path.write_text(json.dumps(record), encoding="utf-8")
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


def test_old_successful_study_without_failure_sidecar_is_admitted(
    live_pilot: tuple[Path, str],
) -> None:
    """Complete healthy legacy studies predate this optional new file."""
    directory, relative = live_pilot
    (directory / "failures.json").unlink()
    assert (
        reference_audit.audit(relative)["host_c_failure_diagnostics_checked"]
        == 0
    )


def test_failure_diagnostic_drift_fails_cli_without_reporting_pareto(
    failed_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Malformed negative evidence cannot publish a positive study report."""
    directory, relative = failed_pilot
    _ = (directory / "failures.json").write_bytes(b"broken")
    monkeypatch.setattr(sys, "argv", ["reference-audit", relative])
    with pytest.raises(SystemExit, match="2"):
        reference_audit.main()
    capture = capsys.readouterr()
    assert not capture.out
    assert INVALID_STUDY in capture.err


@pytest.mark.parametrize(
    "tamper",
    [
        "virtual-memory",
        "cpu",
        "wall",
        "bool-version",
        "extra-field",
        "no-field",
        "symlink",
        "invalid-json",
    ],
)
def test_host_child_resource_record_tampering_is_rejected(
    live_pilot: tuple[Path, str],
    tamper: str,
) -> None:
    """A declared Linux resource policy cannot silently change after a run."""
    directory, relative = live_pilot
    path = directory / "resource-controls.json"
    record = json.loads(path.read_text())
    changes: dict[str, tuple[str, object]] = {
        "virtual-memory": ("virtual_address_space_bytes", 123),
        "cpu": ("cpu_seconds", 20),
        "wall": ("wall_timeout_seconds", 25),
        "bool-version": ("schema_version", True),
        "extra-field": ("forged", True),
    }
    if tamper in changes:
        key, value = changes[tamper]
        record[key] = value
        _ = path.write_text(json.dumps(record), encoding="utf-8")
    elif tamper == MISSING_RECORD_FIELD:
        _ = record.pop("limiter")
        _ = path.write_text(json.dumps(record), encoding="utf-8")
    elif tamper == LINKED_RECORD:
        other = directory / "forged.json"
        _ = other.write_text(json.dumps(record), encoding="utf-8")
        path.unlink()
        path.symlink_to(other)
    else:
        _ = path.write_bytes(b"bad-json")
    with pytest.raises(reference_audit.ReferenceAuditError, match="host-C"):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "sidecar", ["artifacts", "nested", "failures", "policy"]
)
def test_host_c_sidecars_reject_duplicate_json_fields(
    live_pilot: tuple[Path, str],
    sidecar: str,
) -> None:
    """Repeated identical keys cannot mask ambiguous retained audit evidence."""
    directory, relative = live_pilot
    if sidecar in {"artifacts", "nested"}:
        path = directory / "artifacts.json"
        recorded = json.loads(path.read_text(encoding="utf-8"))
        key, entry = next(iter(recorded.items()))
        if sidecar == "artifacts":
            payload = (
                f"{{{json.dumps(key)}:{json.dumps(entry)},"
                + (json.dumps(recorded)[1:])
            )
        else:
            raw = path.read_text(encoding="utf-8")
            payload = raw.replace(
                '"path":', f'"path": {json.dumps(entry["path"])}, "path":', 1
            )
    elif sidecar == "failures":
        path = directory / "failures.json"
        payload = '{"schema_version":1,"failures":{},"failures":{}}'
    else:
        path = directory / "resource-controls.json"
        recorded = json.loads(path.read_text(encoding="utf-8"))
        payload = '{"schema_version":2,' + json.dumps(recorded)[1:]
    _ = path.write_text(payload, encoding="utf-8")
    with pytest.raises(reference_audit.ReferenceAuditError, match="duplicate"):
        reference_audit.audit(relative)


@pytest.mark.parametrize("payload", ["NaN", "Infinity", "-Infinity"])
def test_host_c_resource_receipt_rejects_nonfinite_json(
    live_pilot: tuple[Path, str],
    payload: str,
) -> None:
    """Non-standard JSON numbers never become admissible resource receipts."""
    directory, relative = live_pilot
    path = directory / "resource-controls.json"
    raw = path.read_text(encoding="utf-8")
    _ = path.write_text(
        raw.replace('"cpu_seconds": 16', f'"cpu_seconds": {payload}')
    )
    with pytest.raises(reference_audit.ReferenceAuditError, match="nonfinite"):
        reference_audit.audit(relative)


def test_host_c_sidecar_recursion_exhaustion_is_a_typed_audit_failure(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """JSON scanner nesting failures do not leak untyped audit exceptions."""
    _, relative = live_pilot

    def exhausted(_pairs: list[tuple[str, object]]) -> dict[str, object]:
        message = "injected scanner nesting limit"
        raise RecursionError(message)

    monkeypatch.setattr(reference_audit, "_unique_pairs", exhausted)
    with pytest.raises(reference_audit.ReferenceAuditError, match="not valid"):
        reference_audit.audit(relative)


def test_new_study_retains_versioned_resource_controls_receipt(
    live_pilot: tuple[Path, str],
) -> None:
    """A current native study records its declared per-child Linux policy."""
    directory, relative = live_pilot
    recorded = json.loads((directory / "resource-controls.json").read_text())
    assert recorded == host_c_oracle.resource_controls_record()
    report = reference_audit.audit(
        relative,
        options=reference_audit.AuditOptions(
            require_resource_controls_record=True,
        ),
    )
    assert report["resource_controls_record_checked"]
    assert report["resource_controls_record_version"] == RSS_CONTROL_SCHEMA
    assert report["host_c_binaries_checked"] == OBSERVED_PAIRS * 2


def test_missing_child_controls_are_explicitly_legacy_not_attested(
    live_pilot: tuple[Path, str],
) -> None:
    """An older study without this sidecar never gains a policy assertion."""
    directory, relative = live_pilot
    (directory / "resource-controls.json").unlink()
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="peak-RSS study requires v2",
    ):
        reference_audit.audit(relative)
    old_path = directory / "study.json"
    old = json.loads(old_path.read_text(encoding="utf-8"))
    old["study"]["objectives"] = ["elapsed_ns", "artifact_bytes"]
    _ = old_path.write_text(json.dumps(old), encoding="utf-8")
    old_report = reference_audit.audit(relative)
    assert not old_report["resource_controls_record_checked"]
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="resource-control record",
    ):
        reference_audit.audit(
            relative,
            options=reference_audit.AuditOptions(
                require_resource_controls_record=True,
            ),
        )


def test_cli_requires_child_resource_controls_when_requested(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Strict CLI policy checks recorded local child-control metadata."""
    directory, relative = live_pilot
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "reference-audit",
            relative,
            "--require-resource-controls-record",
        ],
    )
    assert reference_audit.main() == 0
    assert json.loads(capsys.readouterr().out)[
        "resource_controls_record_checked"
    ]
    (directory / "resource-controls.json").unlink()
    with pytest.raises(SystemExit, match="2"):
        reference_audit.main()
    result = capsys.readouterr()
    assert not result.out
    assert RESOURCE_RECORD_ERROR in result.err


def test_v1_resource_controls_still_admit_two_cost_reference_studies(
    live_pilot: tuple[Path, str],
) -> None:
    """The first Linux-controlled schema survives subsequent RSS extension."""
    directory, relative = live_pilot
    path = directory / "resource-controls.json"
    data = json.loads(path.read_text())
    _ = data.pop("rss_measurement")
    _ = data.pop("rss_tool")
    data["schema_version"] = 1
    _ = path.write_text(json.dumps(data), encoding="utf-8")
    study_path = directory / "study.json"
    study = json.loads(study_path.read_text())
    study["study"]["objectives"] = ["elapsed_ns", "artifact_bytes"]
    _ = study_path.write_text(json.dumps(study), encoding="utf-8")
    report = reference_audit.audit(relative)
    assert report["resource_controls_record_version"] == 1
    assert report["resource_controls_record_checked"]


def test_rss_claim_requires_v2_recorded_linux_measurement_policy(
    live_pilot: tuple[Path, str],
) -> None:
    """One cannot pretend old resource-control metadata measured peak RSS."""
    directory, relative = live_pilot
    path = directory / "resource-controls.json"
    data = json.loads(path.read_text())
    _ = data.pop("rss_tool")
    _ = data.pop("rss_measurement")
    data["schema_version"] = 1
    _ = path.write_text(json.dumps(data), encoding="utf-8")
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="peak-RSS study requires v2",
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "fault_type",
    [
        analyze.ArenaError,
        evidence.EvidenceError,
        reference_study.ReferenceStudyError,
        host_c_oracle.HostOracleError,
        OSError,
        UnicodeError,
        IndexError,
        OverflowError,
        Exception,
    ],
)
def test_host_c_audit_never_formats_foreign_dependency_errors(
    monkeypatch: pytest.MonkeyPatch, fault_type: type[Exception]
) -> None:
    """Auditing dependency failures cannot execute untrusted formatters."""

    def unsafe_str(self: Exception) -> str:
        del self
        raise AssertionError(
            "foreign host-C audit dependency formatter executed"
        )

    foreign = type(
        "ForeignHostAuditFault", (fault_type,), {"__str__": unsafe_str}
    )
    fault = foreign("unsafe dependency fault")

    def fail_admit(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(reference_audit, "_admit_data", fail_admit)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="host-C reference evidence audit failed",
    ) as caught:
        reference_audit.audit(".temp/arena-host-c-study-foreign/study.json")
    assert caught.value.__cause__ is fault
    assert "ForeignHostAuditFault" in str(caught.value)


@pytest.mark.parametrize(
    "fault_type",
    [reference_audit.ReferenceAuditError, report_output.ReportOutputError],
)
def test_host_c_audit_cli_rejects_foreign_formatter_without_traceback(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    fault_type: type[Exception],
) -> None:
    """CLI typed faults return exit two without calling exception hooks."""

    def unsafe_str(self: Exception) -> str:
        del self
        raise AssertionError("foreign host-C CLI formatter executed")

    foreign = type(
        "ForeignHostAuditCliFault", (fault_type,), {"__str__": unsafe_str}
    )
    fault = foreign("unsafe CLI fault")

    def fail_audit(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(reference_audit, "audit", fail_audit)
    monkeypatch.setattr(
        reference_audit.sys,
        "argv",
        ["reference-audit", ".temp/arena-host-c-study-foreign/study.json"],
    )
    with pytest.raises(SystemExit) as caught:
        reference_audit.main()
    assert caught.value.code == 2
    output = capsys.readouterr()
    assert not output.out
    assert "ForeignHostAuditCliFault" in output.err


class _UnexpectedAuditCliError(RuntimeError):
    """An ordinary dependency exception with an unsafe formatter."""

    def __str__(self) -> str:
        raise AssertionError("unexpected audit CLI dependency was formatted")


@pytest.mark.parametrize("phase", ["audit", "publication"])
@pytest.mark.parametrize(
    "fault_type", [OSError, KeyError, _UnexpectedAuditCliError]
)
def test_host_c_audit_cli_types_unexpected_dependency_failures(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    phase: str,
    fault_type: type[Exception],
) -> None:
    """Unexpected audit and output faults must terminate as status two."""
    fault = fault_type("injected dependency fault")

    def fail(*_args: object, **_kwargs: object) -> None:
        raise fault

    if phase == "audit":
        monkeypatch.setattr(reference_audit, "audit", fail)
    else:
        monkeypatch.setattr(
            reference_audit, "audit", lambda *_a, **_kw: {"ok": True}
        )
        monkeypatch.setattr(reference_audit.report_output, "publish", fail)
    monkeypatch.setattr(
        reference_audit.sys,
        "argv",
        ["reference-audit", ".temp/arena-host-c-study-foreign/study.json"],
    )
    with pytest.raises(SystemExit) as caught:
        reference_audit.main()
    assert caught.value.code == 2
    output = capsys.readouterr()
    assert not output.out
    assert (
        "injected dependency fault"
        if fault_type is OSError
        else fault_type.__name__
    ) in output.err
    assert "Traceback" not in output.err


@pytest.mark.parametrize(
    "fault_type",
    [reference_audit.ReferenceAuditError, report_output.ReportOutputError],
)
def test_host_c_audit_cli_never_formats_native_error_foreign_argument(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    fault_type: type[Exception],
) -> None:
    """An exact native error class cannot launder an unsafe argument."""

    class HostileArgument:
        def __str__(self) -> str:
            raise AssertionError("native audit error formatted caller argument")

    fault = fault_type(HostileArgument())

    def fail_audit(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(reference_audit, "audit", fail_audit)
    monkeypatch.setattr(
        reference_audit.sys,
        "argv",
        ["reference-audit", ".temp/arena-host-c-study-foreign/study.json"],
    )
    with pytest.raises(SystemExit) as caught:
        reference_audit.main()
    assert caught.value.code == 2
    output = capsys.readouterr()
    assert not output.out
    assert fault_type.__name__ in output.err


@pytest.mark.parametrize(
    "fault_type", [OSError, ValueError, analyze.ArenaError]
)
def test_host_c_audit_never_formats_native_dependency_foreign_argument(
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Audit admission must not stringify objects stored in error.args."""

    class HostileArgument:
        def __str__(self) -> str:
            raise AssertionError(
                "native audit dependency formatted caller argument"
            )

    fault = fault_type(HostileArgument())

    def fail_admit(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(reference_audit, "_admit_data", fail_admit)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="host-C reference evidence audit failed",
    ) as caught:
        reference_audit.audit(".temp/arena-host-c-study-foreign/study.json")
    assert caught.value.__cause__ is fault
    assert fault_type.__name__ in str(caught.value)


@pytest.mark.parametrize("fault_type", [IndexError, OverflowError, Exception])
def test_host_c_retained_json_parser_types_unexpected_faults(
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """A direct retained JSON reader must contain all ordinary parser faults."""

    class HostileFault(fault_type):
        def __str__(self) -> str:
            raise AssertionError("retained JSON dependency formatter executed")

    fault = HostileFault("opaque decoder fault")

    def fail_parse(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: b"{}",
    )
    monkeypatch.setattr(reference_audit.json, "loads", fail_parse)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="not valid"
    ) as caught:
        reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize(
    "leaf", ("artifacts.json", "failures.json", "resource-controls.json")
)
@pytest.mark.parametrize(
    "source",
    [
        b'{"schema_version":1,"failures":{"trial":"failed"}}',
        (
            b'{"schema_version":1,"failures":{"trial":"failed", '
            b'"trial":"changed"}}'
        ),
        b'{"schema_version":1,,}',
    ],
)
def test_host_c_retained_json_rejects_forged_native_decoder_tree(
    source: bytes, monkeypatch: pytest.MonkeyPatch, leaf: str
) -> None:
    """Retained bytes, not substituted parser values, govern audit sidecars."""
    expected = {"schema_version": 1, "failures": {"trial": "failed"}}
    forged = {"schema_version": 1, "failures": {"trial": "accepted"}}
    assert expected != forged
    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    monkeypatch.setattr(
        reference_audit.json, "loads", lambda *_args, **_kwargs: forged
    )
    fingerprints: dict[str, bytes | None] = {}
    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"source|not valid|duplicate"
    ):
        _ = reference_audit._read_json(
            f".temp/arena-host-c-study-test/{leaf}",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints=fingerprints,
        )
    assert not fingerprints


@pytest.mark.parametrize(
    "source_kind", ("forged", "invalid-source", "duplicate")
)
def test_host_c_retained_json_rejects_replaced_decoder_class(
    monkeypatch: pytest.MonkeyPatch, source_kind: str
) -> None:
    """Saved json.loads cannot authorize a replaced public JSONDecoder class."""
    source = {
        "forged": b'{"schema_version":1,"failures":{"trial":"failed"}}',
        "invalid-source": b"not JSON",
        "duplicate": b'{"schema_version":1,"schema_version":2}',
    }[source_kind]
    forged = {"schema_version": 1, "failures": {"trial": "accepted"}}

    class ForgedDecoder:
        def __init__(self, **_kwargs: object) -> None:
            pass

        def decode(self, _source: str) -> dict[str, Any]:
            return forged

    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    fingerprints: dict[str, bytes | None] = {}
    with monkeypatch.context() as patch:
        patch.setattr(json, "JSONDecoder", ForgedDecoder)
        with pytest.raises(
            reference_audit.ReferenceAuditError,
            match=r"differs from source|not valid|duplicate",
        ):
            _ = reference_audit._read_json(
                ".temp/arena-host-c-study-test/failures.json",
                limit=reference_audit.MAX_FAILURES_BYTES,
                fingerprints=fingerprints,
            )
    assert not fingerprints


@pytest.mark.parametrize("provider", ["decode", "raw_decode", "scanner"])
def test_host_c_retained_json_rejects_shared_json_decoder_providers(
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
) -> None:
    """Shared decoder internals cannot forge both parsing receipts."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    forged = {"schema_version": 1, "failures": {"trial": "accepted"}}
    assert json.loads(source) != forged
    fingerprints: dict[str, bytes | None] = {}
    with monkeypatch.context() as patch:
        patch.setattr(
            evidence, "read_bounded_regular", lambda *_a, **_kw: source
        )
        if provider == "decode":
            patch.setattr(
                json.JSONDecoder, "decode", lambda _self, _raw: forged
            )
        elif provider == "raw_decode":
            patch.setattr(
                json.JSONDecoder,
                "raw_decode",
                lambda _self, raw, idx=0: (forged, len(raw)),
            )
        else:
            patch.setattr(
                getattr(json, reference_audit._JSON_SCANNER_MODULE_NAME),
                "make_scanner",
                lambda _self: lambda raw, idx: (forged, len(raw)),
            )
        with pytest.raises(
            reference_audit.ReferenceAuditError,
            match=r"JSON decoder.*source",
        ):
            reference_audit._read_json(
                ".temp/arena-host-c-study-test/failures.json",
                limit=reference_audit.MAX_FAILURES_BYTES,
                fingerprints=fingerprints,
            )
    assert not fingerprints


@pytest.mark.parametrize(
    "provider",
    ["__init__", "JSONObject", "JSONArray", "scanstring", "scanner-module"],
)
def test_host_c_retained_json_rejects_shared_decoder_helper_substitutions(
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
) -> None:
    """Even equivalent mutable decoder helpers cannot attest source parsing."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    fingerprints: dict[str, bytes | None] = {}
    with monkeypatch.context() as patch:
        patch.setattr(
            evidence, "read_bounded_regular", lambda *_a, **_kw: source
        )
        if provider == "__init__":
            native = json.JSONDecoder.__init__

            def init_wrapper(instance: json.JSONDecoder, **kwargs: Any) -> None:
                native(instance, **kwargs)

            patch.setattr(json.JSONDecoder, "__init__", init_wrapper)
        elif provider == "scanner-module":
            patch.setattr(
                json.decoder,
                "scanner",
                SimpleNamespace(
                    make_scanner=reference_audit._NATIVE_JSON_SCANNER_FACTORY
                ),
            )
        else:
            native = getattr(json.decoder, provider)

            def helper_wrapper(*args: object, **kwargs: object) -> object:
                return native(*args, **kwargs)

            patch.setattr(json.decoder, provider, helper_wrapper)
        with pytest.raises(
            reference_audit.ReferenceAuditError,
            match="JSON decoder provider differs from source",
        ):
            reference_audit._read_json(
                ".temp/arena-host-c-study-test/failures.json",
                limit=reference_audit.MAX_FAILURES_BYTES,
                fingerprints=fingerprints,
            )
    assert not fingerprints


def test_host_c_retained_json_rechecks_decoder_provider_after_public_parse(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A public parser cannot replace shared decode methods mid-admission."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    original = json.loads
    fingerprints: dict[str, bytes | None] = {}
    with monkeypatch.context() as patch:
        patch.setattr(
            evidence, "read_bounded_regular", lambda *_a, **_kw: source
        )

        def substituted(*args: Any, **kwargs: Any) -> object:
            result = original(*args, **kwargs)
            patch.setattr(
                json.JSONDecoder, "raw_decode", lambda *_a, **_kw: None
            )
            return result

        patch.setattr(reference_audit.json, "loads", substituted)
        with pytest.raises(
            reference_audit.ReferenceAuditError,
            match="JSON decoder provider differs from source",
        ):
            reference_audit._read_json(
                ".temp/arena-host-c-study-test/failures.json",
                limit=reference_audit.MAX_FAILURES_BYTES,
                fingerprints=fingerprints,
            )
    assert not fingerprints


def test_host_c_retained_json_rejects_foreign_nested_key_before_comparison(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign string equality cannot run during source corroboration."""

    class ForeignKey(str):
        @override
        def __hash__(self) -> int:
            return str.__hash__(self)

        @override
        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign retained JSON key equality called")

    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    substituted = {
        "schema_version": 1,
        "failures": {ForeignKey("trial"): "failed"},
    }
    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    monkeypatch.setattr(
        reference_audit.json, "loads", lambda *_args, **_kwargs: substituted
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"non-native|source"
    ):
        _ = reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )


def test_host_c_retained_json_allows_source_equivalent_decoder_wrapper(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Equivalent JSON providers remain compatible with source byte identity."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    native = json.loads

    def delegated(source_text: str, **kwargs: Any) -> object:
        return native(source_text, **kwargs)

    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    monkeypatch.setattr(reference_audit.json, "loads", delegated)
    fingerprints: dict[str, bytes | None] = {}
    observed = reference_audit._read_json(
        ".temp/arena-host-c-study-test/failures.json",
        limit=reference_audit.MAX_FAILURES_BYTES,
        fingerprints=fingerprints,
    )
    assert observed == {"schema_version": 1, "failures": {"trial": "failed"}}
    assert fingerprints == {
        ".temp/arena-host-c-study-test/failures.json": sha256(source).digest()
    }


@pytest.mark.parametrize(
    ("source", "forged"),
    [
        (b'{"value":-0.0}', {"value": 0.0}),
        (b'{"value":1}', {"value": True}),
    ],
)
def test_host_c_retained_json_rejects_scalar_type_or_sign_drift(
    monkeypatch: pytest.MonkeyPatch, source: bytes, forged: object
) -> None:
    """Source-preserving comparisons distinguish boolean, integer and -0.0."""
    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    monkeypatch.setattr(
        reference_audit.json, "loads", lambda *_args, **_kwargs: forged
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="differs from source"
    ):
        _ = reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )


def test_host_c_retained_json_checks_saved_parser_even_after_self_restore(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A decoder cannot erase evidence of its substitution while executing."""
    source = b'{"schema_version":1,"failures":{}}'
    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    native = reference_audit._NATIVE_JSON_LOADS

    def forged(*_args: object, **_kwargs: object) -> object:
        monkeypatch.setattr(reference_audit.json, "loads", native)
        return {"schema_version": 1, "failures": {"forged": "accepted"}}

    monkeypatch.setattr(reference_audit.json, "loads", forged)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="differs from source"
    ):
        _ = reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )


def test_host_c_retained_json_does_not_return_foreign_mutable_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Equivalent foreign decoder receipts must not own returned audit data."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    aliased = {"schema_version": 1, "failures": {"trial": "failed"}}
    monkeypatch.setattr(
        reference_audit.evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: source,
    )
    monkeypatch.setattr(
        reference_audit.json, "loads", lambda *_args, **_kwargs: aliased
    )
    observed = reference_audit._read_json(
        ".temp/arena-host-c-study-test/failures.json",
        limit=reference_audit.MAX_FAILURES_BYTES,
        fingerprints={},
    )
    aliased["failures"]["trial"] = "accepted"
    assert observed == {"schema_version": 1, "failures": {"trial": "failed"}}
    assert observed is not aliased


def test_host_c_audit_native_failure_retains_causal_details(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Safe exact project errors retain actionable diagnostics and causes."""
    fault = evidence.EvidenceError("raw evidence fingerprint changed")

    def fail_admit(*_args: object, **_kwargs: object) -> None:
        raise fault

    monkeypatch.setattr(reference_audit, "_admit_data", fail_admit)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="raw evidence fingerprint changed",
    ) as caught:
        reference_audit.audit(".temp/arena-host-c-study-native/study.json")
    assert caught.value.__cause__ is fault


class _ForeignRetainedBytes(bytes):
    """A dependency may return bytes-shaped data with hostile Python methods."""

    def decode(self, *args: object, **kwargs: object) -> str:
        del args, kwargs
        raise AssertionError("foreign retained bytes decoder was executed")

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __ne__(self, other: object) -> bool:
        del other
        return False

    def __len__(self) -> int:
        raise AssertionError("foreign retained bytes length was executed")


class _ForeignHashDigest(bytes):
    """A fake source digest that claims equality with independent hashes."""

    def __eq__(self, _other: object) -> bool:
        return True

    def __ne__(self, _other: object) -> bool:
        return False


@pytest.mark.parametrize("alias", ["type", "bytes"])
def test_host_c_source_bytes_rejects_foreign_reader_aliases(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Reader cannot return a mutable buffer under a replaced type alias."""
    foreign = bytearray(b"source")
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: foreign
    )
    if alias == "type":
        native_type = type
        replacement: object = lambda value: (
            bytes if value is foreign else native_type(value)
        )
    else:
        replacement = bytearray
    monkeypatch.setattr(reference_audit, alias, replacement, raising=False)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="bounded bytes"
    ):
        reference_audit._read_bounded_evidence("ignored", limit=32)


def test_host_c_source_bytes_rejects_oversized_reader_under_replaced_len(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A small fake length cannot admit a byte buffer past a declared cap."""
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: b"123456"
    )
    monkeypatch.setattr(reference_audit, "len", lambda _value: 1, raising=False)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="bounded bytes"
    ):
        reference_audit._read_bounded_evidence("ignored", limit=4)


@pytest.mark.parametrize("alias", ["type", "bytes", "len"])
def test_host_c_source_bytes_retains_valid_reader_under_alias_changes(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Original native source bytes survive invalid public provider aliases."""
    source = b"source"
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: source
    )
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    assert reference_audit._read_bounded_evidence("ignored", limit=32) is source


def test_host_c_source_bytes_rejects_foreign_hash_input_type_alias(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign mutable source bytes cannot receive a native digest receipt."""
    foreign = bytearray(b"source")
    native_type = type
    monkeypatch.setattr(
        reference_audit,
        "type",
        lambda value: bytes if value is foreign else native_type(value),
        raising=False,
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="native source"
    ):
        reference_audit._source_fingerprint(cast("bytes", foreign))


def test_host_c_source_bytes_rejects_fake_equal_hash_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign equal-to-all digest cannot certify actual source hashes."""
    forged = _ForeignHashDigest(b"0" * 32)
    native_type = type
    monkeypatch.setattr(
        reference_audit,
        "type",
        lambda value: bytes if value is forged else native_type(value),
        raising=False,
    )
    monkeypatch.setattr(
        reference_audit,
        "sha256",
        lambda _raw: SimpleNamespace(digest=lambda: forged),
    )
    with pytest.raises(reference_audit.ReferenceAuditError, match="differs"):
        reference_audit._source_fingerprint(b"source")


@pytest.mark.parametrize(
    "alias", ["type", "bytes", "len", "SHA256_DIGEST_BYTES"]
)
def test_host_c_source_bytes_retains_native_hash_under_alias_changes(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Native source SHA-256 does not depend on mutable module aliases."""
    original = b"source"
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    assert (
        reference_audit._source_fingerprint(original)
        == sha256(original).digest()
    )


@pytest.mark.parametrize("receipt_type", ["foreign", "oversized"])
@pytest.mark.parametrize(
    "entrypoint",
    ["json", "study", "manifest", "manifest-recheck", "sidecar-recheck"],
)
def test_host_c_audit_rejects_non_native_or_oversized_evidence_reader_receipts(
    monkeypatch: pytest.MonkeyPatch,
    entrypoint: str,
    receipt_type: str,
) -> None:
    """Retained parsers and hashes cannot consume unadmitted readers."""
    root = ".temp/arena-host-c-study-evidence-receipt"
    manifest_path = f"{root}/runs/one.toml"
    artifact_path = f"{root}/artifacts.json"
    body = b"{}"

    def fake_read(_root: object, _relative: str, *, limit: int) -> bytes:
        if receipt_type == "foreign":
            return _ForeignRetainedBytes(body)
        return body + b" " * (limit - len(body) + 1)

    monkeypatch.setattr(evidence, "read_bounded_regular", fake_read)
    if entrypoint == "json":
        callback = lambda: reference_audit._read_json(
            artifact_path, limit=16, fingerprints={}
        )
    elif entrypoint == "study":
        monkeypatch.setattr(analyze, "parse_document", lambda _: {})
        callback = lambda: reference_audit._load_study(f"{root}/study.json")
    elif entrypoint == "manifest":
        record = SimpleNamespace(
            implementation=reference_audit.PRODUCER_IMPLEMENTATION,
            configuration=reference_audit.PRODUCER_CONFIGURATION,
            method_class=reference_audit.PRODUCER_METHOD_CLASS,
            output=root,
            run=SimpleNamespace(
                commit="a" * 40,
                accelerator=reference_audit.PRODUCER_ACCELERATOR,
            ),
        )
        monkeypatch.setattr(
            reference_audit.experiment_manifest,
            "parse_manifest",
            lambda _: record,
        )
        callback = lambda: reference_audit._recorded_source_commit(
            {"observations": [{"experiment_manifest": manifest_path}]},
            require_git_object=False,
        )
    elif entrypoint == "manifest-recheck":
        fingerprints = {manifest_path: sha256(body).digest()}
        # A forged hash-matching subclass must never count as fresh evidence.
        callback = lambda: reference_audit._require_unchanged_manifests(
            fingerprints
        )
    else:
        fingerprints_sidecars: dict[str, bytes | None] = {
            artifact_path: sha256(body).digest(),
            f"{root}/failures.json": None,
            f"{root}/resource-controls.json": None,
        }
        callback = lambda: reference_audit._require_unchanged_sidecars(
            root, fingerprints_sidecars
        )

    expected = (
        "sidecar changed during audit"
        if entrypoint == "sidecar-recheck"
        else "bounded bytes"
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match=expected
    ) as caught:
        callback()
    if entrypoint == "sidecar-recheck":
        assert isinstance(
            caught.value.__cause__, reference_audit.ReferenceAuditError
        )
        assert "bounded bytes" in str(caught.value.__cause__)


class _ForgedHostDigest(bytes):
    """A digest subclass can lie about equality against real source hashes."""

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __ne__(self, other: object) -> bool:
        del other
        return False


class _HostDigestError(RuntimeError):
    """A hash dependency fault must not escape the arena audit boundary."""

    def __str__(self) -> str:
        raise AssertionError("foreign hash failure was formatted")


def test_host_c_audit_rejects_jointly_substituted_sha256_providers(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Aliased hash providers cannot certify the same false source digest."""
    source = b"host-C audit source evidence"
    forged = b"0" * reference_audit.SHA256_DIGEST_BYTES
    authentic = sha256(source).digest()
    assert forged != authentic
    assert reference_audit._source_fingerprint(source) == authentic

    class MockHash:
        def digest(self) -> bytes:
            return forged

    def replaced(_raw: bytes) -> MockHash:
        return MockHash()

    monkeypatch.setattr(reference_audit, "sha256", replaced)
    monkeypatch.setattr(reference_audit.hashlib, "sha256", replaced)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match="SHA-256 fingerprint receipt differs",
    ):
        reference_audit._source_fingerprint(source)


def test_host_c_audit_rejects_jointly_forged_sha256_constructors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Two separately replaced constructor paths cannot forge source bytes."""
    source = b"retained host-C audit source bytes"
    forged = b"0" * reference_audit.SHA256_DIGEST_BYTES
    assert sha256(source).digest() != forged

    class ForgedHash:
        def digest(self) -> bytes:
            return forged

    with monkeypatch.context() as patch:
        patch.setattr(reference_audit, "sha256", lambda _raw: ForgedHash())
        patch.setattr(
            reference_audit.hashlib,
            "new",
            lambda _algorithm, _raw: ForgedHash(),
        )
        with pytest.raises(
            reference_audit.ReferenceAuditError,
            match="SHA-256 fingerprint receipt differs from source",
        ):
            reference_audit._source_fingerprint(source)


@pytest.mark.parametrize(
    "bad_digest",
    ["nonnative", "foreign-bytes", "wrong-native", "raised"],
)
def test_host_c_study_rejects_untrusted_sha256_receipt_before_fingerprint(
    monkeypatch: pytest.MonkeyPatch,
    bad_digest: str,
) -> None:
    """Forged hash dependencies cannot fingerprint source study data."""
    body = b"{}"
    fault = _HostDigestError("opaque hash dependency fault")

    class MockHash:
        def digest(self) -> object:
            if bad_digest == "raised":
                raise fault
            return {
                "nonnative": "0" * 32,
                "foreign-bytes": _ForgedHostDigest(b"0" * 32),
                "wrong-native": b"0" * 32,
            }[bad_digest]

    monkeypatch.setattr(reference_audit, "sha256", lambda _data: MockHash())
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_a, **_kw: body
    )
    monkeypatch.setattr(analyze, "parse_document", lambda _text: {})
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="SHA-256"
    ) as caught:
        reference_audit._load_study(".temp/arena-host-c-study-hash/study.json")
    if bad_digest == "raised":
        assert caught.value.__cause__ is fault


@pytest.mark.parametrize("recheck", ["manifest", "sidecar"])
def test_host_c_late_fingerprint_recheck_rejects_foreign_digest_equality(
    monkeypatch: pytest.MonkeyPatch,
    recheck: str,
) -> None:
    """Foreign digest hooks cannot equate incorrect re-read bytes."""
    original = b"original"
    mutated = b"mutated"
    prefix = ".temp/arena-host-c-study-hash"
    manifest = f"{prefix}/runs/one.toml"
    artifact = f"{prefix}/artifacts.json"
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_a, **_kw: mutated
    )

    class MockHash:
        def digest(self) -> object:
            return _ForgedHostDigest(b"0" * 32)

    monkeypatch.setattr(reference_audit, "sha256", lambda _data: MockHash())
    if recheck == "manifest":
        callback = lambda: reference_audit._require_unchanged_manifests({
            manifest: sha256(original).digest()
        })
    else:
        callback = lambda: reference_audit._require_unchanged_sidecars(
            prefix,
            {
                artifact: sha256(original).digest(),
                f"{prefix}/failures.json": None,
                f"{prefix}/resource-controls.json": None,
            },
        )
    with pytest.raises(reference_audit.ReferenceAuditError):
        callback()


def test_host_c_rebuild_cannot_accept_foreign_binary_equality(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A hostile bytes subclass cannot certify an unrelated rebuilt binary."""
    row = {
        "algorithm": reference_study.BASELINE,
        "outcome": analyze.VERIFIED,
        "experiment_manifest": "recorded.toml",
        "case": {"family": FAMILY, "version": 1, "seed": 7, "difficulty": 4},
    }
    monkeypatch.setattr(
        host_c_oracle, "rebuild_reference", lambda *_args: b"genuine"
    )
    monkeypatch.setattr(
        evidence,
        "read_bounded_regular",
        lambda *_args, **_kwargs: _ForeignRetainedBytes(b"different"),
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="bounded bytes"
    ):
        reference_audit._rebuild_reference_binaries(
            {"observations": [row]},
            {"recorded.toml": {"path": "fake-bin", "sha256": "ignored"}},
        )


def test_host_c_study_final_reread_rejects_foreign_bytes_receipt(
    live_pilot: tuple[Path, str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """A report cannot use a hash-equivalent, foreign late study read."""
    _, relative = live_pilot
    original_read = evidence.read_bounded_regular
    study_reads = 0

    def fake_last_study_read(root: Path, path: str, *, limit: int) -> bytes:
        nonlocal study_reads
        raw = original_read(root, path, limit=limit)
        if path == relative:
            study_reads += 1
            if study_reads > 1:
                return _ForeignRetainedBytes(raw)
        return raw

    monkeypatch.setattr(evidence, "read_bounded_regular", fake_last_study_read)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="bounded bytes"
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    "receipt_type", ["forged-equality", "oversized", "nonnative"]
)
def test_host_c_rebuild_rejects_forged_or_unbounded_compiler_receipt(
    monkeypatch: pytest.MonkeyPatch,
    receipt_type: str,
) -> None:
    """An optional second compiler cannot self-certify with equality hooks."""
    row = {
        "algorithm": reference_study.BASELINE,
        "outcome": analyze.VERIFIED,
        "experiment_manifest": "recorded.toml",
        "case": {"family": FAMILY, "version": 1, "seed": 7, "difficulty": 4},
    }
    monkeypatch.setattr(reference_study, "MAX_ARTIFACT_BYTES", 4)
    retained = b"real"
    returned: object = {
        "forged-equality": _ForeignRetainedBytes(b"fake"),
        "oversized": b"oversized",
        "nonnative": "real",
    }[receipt_type]
    monkeypatch.setattr(
        host_c_oracle, "rebuild_reference", lambda *_args: returned
    )
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: retained
    )
    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"rebuilt.*bounded bytes"
    ):
        reference_audit._rebuild_reference_binaries(
            {"observations": [row]},
            {"recorded.toml": {"path": "fake-bin", "sha256": "ignored"}},
        )


def test_host_c_rebuild_preserves_native_bounded_compiler_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An exactly matching independent native rebuilt result still admits."""
    row = {
        "algorithm": reference_study.BASELINE,
        "outcome": analyze.VERIFIED,
        "experiment_manifest": "recorded.toml",
        "case": {"family": FAMILY, "version": 1, "seed": 7, "difficulty": 4},
    }
    monkeypatch.setattr(reference_study, "MAX_ARTIFACT_BYTES", 4)
    monkeypatch.setattr(
        host_c_oracle, "rebuild_reference", lambda *_args: b"real"
    )
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: b"real"
    )
    assert (
        reference_audit._rebuild_reference_binaries(
            {"observations": [row]},
            {"recorded.toml": {"path": "fake-bin", "sha256": "ignored"}},
        )
        == 1
    )


def test_audit_git_rejects_forged_successful_process_object(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Only a real native subprocess completion may attest Git object type."""
    fake = SimpleNamespace(returncode=0, stdout=b"commit\n", stderr=b"")
    monkeypatch.setattr(reference_audit.sp, "run", lambda *_a, **_kw: fake)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


class _HostileGitCommandList(list[str]):
    """A foreign returned command must not control equality admission."""

    def __eq__(self, other: object) -> bool:
        raise AssertionError("foreign Git command equality hook executed")


@pytest.mark.parametrize(
    "argument_kind",
    ["other-command", "tuple", "hostile-list", "string", "no-command"],
)
def test_audit_git_rejects_forged_command_receipt(
    monkeypatch: pytest.MonkeyPatch, argument_kind: str
) -> None:
    """Only an exact native returned command can bind an observed Git object."""

    def forged(command: list[str], **_kwargs: object) -> object:
        recorded: object = (
            ["not-git", "cat-file", "-t", "0" * 40]
            if argument_kind == "other-command"
            else tuple(command)
            if argument_kind == "tuple"
            else _HostileGitCommandList(command)
            if argument_kind == "hostile-list"
            else "git cat-file"
            if argument_kind == "string"
            else None
        )
        return reference_audit.sp.CompletedProcess(
            cast("Any", recorded), 0, stdout=b"commit\n", stderr=b""
        )

    monkeypatch.setattr(reference_audit.sp, "run", forged)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


def test_audit_git_rejects_copied_successful_command_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A swapped completion cannot impersonate the exact invoked Git argv."""

    def forged(command: list[str], **_kwargs: object) -> object:
        return reference_audit.sp.CompletedProcess(
            command.copy(), 0, stdout=b"commit\n", stderr=b""
        )

    monkeypatch.setattr(reference_audit.sp, "run", forged)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize(
    "stdout",
    [b"commit", b" commit\n", b"commit\n\n", b"commit \n"],
    ids=["missing-newline", "leading-space", "extra-newline", "trailing-space"],
)
def test_audit_git_rejects_noncanonical_object_type_line(
    monkeypatch: pytest.MonkeyPatch, stdout: bytes
) -> None:
    """Only the exact Git type line can prove a recorded commit object."""

    def forged(command: list[str], **_kwargs: object) -> object:
        return reference_audit.sp.CompletedProcess(
            command, 0, stdout=stdout, stderr=b""
        )

    monkeypatch.setattr(reference_audit.sp, "run", forged)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


def test_audit_git_admits_native_successful_process_object(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The native successful no-diagnostic Git receipt remains admissible."""

    def native(command: list[str], **_kwargs: object) -> object:
        return reference_audit.sp.CompletedProcess(
            command, 0, stdout=b"commit\n", stderr=b""
        )

    monkeypatch.setattr(reference_audit.sp, "run", native)
    reference_audit._require_git_commit("0" * 40)


class _ForeignGitEnvName(str):
    """An unadmitted name must not hide a Git redirection variable."""

    @override
    def startswith(
        self,
        prefix: str | tuple[str, ...],
        start: SupportsIndex | None = None,
        end: SupportsIndex | None = None,
    ) -> bool:
        del prefix, start, end
        return False


@pytest.mark.parametrize("foreign", ["name", "value"])
def test_audit_git_rejects_non_native_environment_before_launch(
    monkeypatch: pytest.MonkeyPatch,
    foreign: str,
) -> None:
    """Environment subclasses cannot redirect independent Git object checks."""
    environment = (
        {_ForeignGitEnvName("GIT_DIR"): "/foreign"}
        if foreign == "name"
        else {"NORMAL": _ForeignGitEnvName("foreign")}
    )
    child = reference_audit.sp.CompletedProcess(
        ["git", "cat-file"], 0, stdout=b"commit\n", stderr=b""
    )
    monkeypatch.setattr(reference_audit.os, "environ", environment)
    monkeypatch.setattr(reference_audit.sp, "run", lambda *_a, **_kw: child)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="native Git environment"
    ):
        reference_audit._require_git_commit("0" * 40)


def test_audit_git_filters_native_git_environment_from_child(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Ordinary native non-Git environment values survive sanitization."""
    observed: list[dict[str, str]] = []

    def check_child(command: list[str], **kwargs: object) -> object:
        observed.append(cast("dict[str, str]", kwargs["env"]))
        return reference_audit.sp.CompletedProcess(
            command, 0, stdout=b"commit\n", stderr=b""
        )

    monkeypatch.setattr(
        reference_audit.os,
        "environ",
        {"GIT_DIR": "/forged", "NORMAL": "native"},
    )
    monkeypatch.setattr(reference_audit.sp, "run", check_child)
    reference_audit._require_git_commit("0" * 40)
    assert observed == [{"NORMAL": "native"}]


@pytest.mark.parametrize("receipt", ["stat", "access"])
def test_audit_git_rejects_non_native_executable_inspection_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: str,
) -> None:
    """Git admission requires native metadata and executable verdicts."""
    fake = tmp_path / "candidate-git"
    _ = fake.write_bytes(b"physical file")
    fake.chmod(0o755)
    original_lstat = type(fake).lstat
    original_access = reference_audit.os.access
    child = reference_audit.sp.CompletedProcess(
        ["git", "cat-file"], 0, stdout=b"commit\n", stderr=b""
    )

    def injected_lstat(path: Path) -> object:
        if receipt == "stat" and path == fake:
            return SimpleNamespace(st_mode=0o100755)
        return original_lstat(path)

    def injected_access(path: str, mode: int) -> object:
        if receipt == "access" and path == str(fake):
            return 1
        return original_access(path, mode)

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(fake)
    )
    monkeypatch.setattr(type(fake), "lstat", injected_lstat)
    monkeypatch.setattr(reference_audit.os, "access", injected_access)
    monkeypatch.setattr(reference_audit.sp, "run", lambda *_a, **_kw: child)
    with pytest.raises(
        reference_audit.ReferenceAuditError,
        match=r"Git metadata|physical executable Git",
    ):
        reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize("stderr", [None, "", b"unexpected Git diagnostics"])
def test_audit_git_rejects_noncanonical_or_nonempty_stderr_receipt(
    monkeypatch: pytest.MonkeyPatch, stderr: object
) -> None:
    """A source commit object check requires complete quiet native output."""
    child = reference_audit.sp.CompletedProcess(
        ["git", "cat-file"], 0, stdout=b"commit\n", stderr=stderr
    )
    monkeypatch.setattr(reference_audit.sp, "run", lambda *_a, **_kw: child)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize("mutation", ("executable", "operation", "extra"))
def test_reference_audit_git_rejects_mutated_launch_command(
    monkeypatch: pytest.MonkeyPatch,
    mutation: str,
) -> None:
    """In-place subprocess argv mutation cannot forge matching Git evidence."""
    launched: list[list[str]] = []

    def forged(command: list[str], **_kwargs: object) -> object:
        expected = command.copy()
        if mutation == "executable":
            command[0] = "/unexpected/git"
        elif mutation == "operation":
            command[1] = "status"
        else:
            command.append("--unexpected")
        launched.append(expected)
        return reference_audit.sp.CompletedProcess(
            command, 0, stdout=b"commit\n", stderr=b""
        )

    monkeypatch.setattr(reference_audit.sp, "run", forged)
    with pytest.raises(
        reference_audit.ReferenceAuditError, match="local Git commit object"
    ):
        reference_audit._require_git_commit("a" * 40)
    assert len(launched) == 1
    assert launched[0][1] in ("rev-parse", "cat-file")


@pytest.mark.parametrize(
    ("leaf", "limit_name"),
    [
        ("artifacts.json", "MAX_ARTIFACT_INDEX_BYTES"),
        ("failures.json", "MAX_FAILURES_BYTES"),
        ("resource-controls.json", "MAX_RESOURCE_CONTROLS_BYTES"),
    ],
)
def test_host_c_audit_preserves_native_sidecar_caps_after_public_rebinding(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    leaf: str,
    limit_name: str,
) -> None:
    """Raised public size budgets must not admit oversized retained receipts."""
    directory, relative = live_pilot
    original_cap = getattr(reference_audit, limit_name)
    path = directory / leaf
    raw = path.read_bytes()
    assert len(raw) <= original_cap
    path.write_bytes(raw + b" " * (original_cap + 1 - len(raw)))
    monkeypatch.setattr(reference_audit, limit_name, 2 * original_cap)

    with pytest.raises(
        reference_audit.ReferenceAuditError, match=r"bounded|limit"
    ):
        reference_audit.audit(relative)


def test_host_c_audit_stage_identity_does_not_follow_mutable_label(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A substituted auditor label cannot promote host C to Malbolge."""
    directory, relative = live_pilot
    _change_json(directory / "study.json", "stage")
    monkeypatch.setattr(reference_audit, "STAGE", "malbolge-verified")

    with pytest.raises(reference_audit.ReferenceAuditError, match="stage"):
        reference_audit.audit(relative)


def test_host_c_audit_research_claims_do_not_follow_mutable_policy(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The declared falsification hypothesis remains the source policy."""
    directory, relative = live_pilot
    path = directory / "study.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    document["study"]["hypothesis"] = (
        "This benchmark proves guest compiler correctness."
    )
    path.write_text(json.dumps(document), encoding="utf-8")
    monkeypatch.setattr(
        reference_audit,
        "PRODUCER_RESEARCH_CLAIMS",
        {
            **reference_audit.PRODUCER_RESEARCH_CLAIMS,
            "hypothesis": document["study"]["hypothesis"],
        },
    )

    with pytest.raises(
        reference_audit.ReferenceAuditError, match="research claims"
    ):
        reference_audit.audit(relative)


@pytest.mark.parametrize("replacement", ["provider", "limit"])
def test_host_c_audit_resource_policy_rejects_rebound_producer(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
    replacement: str,
) -> None:
    """Rewritten source policy cannot certify changed child limits."""
    directory, relative = live_pilot
    path = directory / "resource-controls.json"
    recorded = json.loads(path.read_text(encoding="utf-8"))
    recorded["cpu_seconds"] += 1
    path.write_text(json.dumps(recorded), encoding="utf-8")
    if replacement == "provider":
        monkeypatch.setattr(
            host_c_oracle, "resource_controls_record", lambda: recorded
        )
    else:
        monkeypatch.setattr(
            host_c_oracle, "CHILD_CPU_SECONDS", recorded["cpu_seconds"]
        )

    with pytest.raises(
        reference_audit.ReferenceAuditError, match="resource-control"
    ):
        reference_audit.audit(relative)


def test_host_c_audit_toolchain_identity_does_not_follow_mutable_label(
    live_pilot: tuple[Path, str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rewritten run manifests cannot relabel Clang as a new toolchain."""
    directory, relative = live_pilot
    _change_json(directory / "study.json", "toolchain")
    for path in (directory / "runs").glob("*.toml"):
        source = path.read_text(encoding="utf-8")
        assert source.count(reference_audit.TOOLCHAIN) == 1
        path.write_text(
            source.replace(reference_audit.TOOLCHAIN, "unreviewed-compiler"),
            encoding="utf-8",
        )
    monkeypatch.setattr(reference_audit, "TOOLCHAIN", "unreviewed-compiler")

    with pytest.raises(reference_audit.ReferenceAuditError, match="toolchain"):
        reference_audit.audit(relative)


@pytest.mark.parametrize(
    ("policy", "forged", "path"),
    [
        ("PART_COUNT", 4, ".temp/arena-host-c-study-x/study.json/extra"),
        ("ROOT_PART", "foreign", "foreign/arena-host-c-study-x/study.json"),
        ("STUDY_LEAF", "other.json", ".temp/arena-host-c-study-x/other.json"),
        ("RUN_PREFIX", "foreign-", ".temp/foreign-x/study.json"),
    ],
)
def test_host_c_audit_path_authority_rejects_mutable_policy(
    monkeypatch: pytest.MonkeyPatch,
    policy: str,
    forged: object,
    path: str,
) -> None:
    """Late public path policy changes cannot admit foreign study roots."""
    monkeypatch.setattr(reference_audit, policy, forged)
    with pytest.raises(reference_audit.ReferenceAuditError, match="requires"):
        reference_audit._prefix(path)


class _ForeignCanonicalStudyPath:
    """A foreign path whose split method manufactures valid path components."""

    def split(self, _separator: str) -> list[str]:
        return [".temp", "arena-host-c-study-valid", "study.json"]


@pytest.mark.parametrize("alias", ["type", "str"])
def test_host_c_audit_path_rejects_foreign_source_type_aliases(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Only native strings may supply retained study path components."""
    foreign = _ForeignCanonicalStudyPath()
    if alias == "type":
        native_type = type
        replacement: object = lambda value: (
            str if value is foreign else native_type(value)
        )
    else:
        replacement = _ForeignCanonicalStudyPath
    monkeypatch.setattr(reference_audit, alias, replacement, raising=False)
    with pytest.raises(reference_audit.ReferenceAuditError, match="canonical"):
        reference_audit._prefix(cast("str", foreign))


@pytest.mark.parametrize(
    ("alias", "replacement", "path"),
    [
        (
            "len",
            lambda _value: 3,
            ".temp/arena-host-c-study-x/study.json/extra",
        ),
        (
            "all",
            lambda _values: True,
            ".temp/arena-host-c-study-bad-suffix/study.json",
        ),
        ("UNDERSCORE", "-", ".temp/arena-host-c-study-bad-suffix/study.json"),
    ],
)
def test_host_c_audit_path_rejects_late_native_policy_aliases(
    monkeypatch: pytest.MonkeyPatch,
    alias: str,
    replacement: object,
    path: str,
) -> None:
    """Forged length and suffix checks cannot widen the ignored tree."""
    monkeypatch.setattr(reference_audit, alias, replacement, raising=False)
    with pytest.raises(reference_audit.ReferenceAuditError, match="requires"):
        reference_audit._prefix(path)


@pytest.mark.parametrize("alias", ["type", "str", "len", "all", "UNDERSCORE"])
def test_host_c_audit_path_accepts_native_source_after_alias_changes(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Canonical source path interpretation ignores mutable public aliases."""
    original = ".temp/arena-host-c-study-valid_7/study.json"
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    assert (
        reference_audit._prefix(original) == ".temp/arena-host-c-study-valid_7"
    )


class _ForeignJsonKey(str):
    """Non-native key with source-equal spelling and hash."""

    @override
    def __hash__(self) -> int:
        return str.__hash__(self)

    @override
    def __eq__(self, other: object) -> bool:
        return str.__eq__(self, other)


@pytest.mark.parametrize(
    ("alias", "replacement", "original", "received"),
    [
        ("type", lambda value: int if value is True else type(value), 1, True),
        ("any", lambda _values: False, {"a": 1}, {_ForeignJsonKey("a"): 1}),
        ("len", lambda _items: 1, {"a": 1}, {"a": 1, "extra": 2}),
        ("all", lambda _items: True, {"a": 1}, {"a": 2}),
        ("zip", lambda *_args, **_kw: [], [1], [2]),
    ],
    ids=[
        "type-spoof",
        "foreign-key",
        "extra-field",
        "wrong-value",
        "skipped-list",
    ],
)
def test_host_c_json_tree_rejects_forged_native_helpers(
    monkeypatch: pytest.MonkeyPatch,
    alias: str,
    replacement: object,
    original: object,
    received: object,
) -> None:
    """Substituted traversal helpers cannot certify a changed decoder tree."""
    monkeypatch.setattr(reference_audit, alias, replacement, raising=False)
    if alias == "any":
        with pytest.raises(
            reference_audit.ReferenceAuditError, match="non-native key"
        ):
            reference_audit._matches_native_json_tree(received, original)
    else:
        assert not reference_audit._matches_native_json_tree(received, original)


@pytest.mark.parametrize(
    "alias",
    [
        "type",
        "dict",
        "list",
        "len",
        "any",
        "all",
        "zip",
        "str",
        "int",
        "bool",
        "float",
    ],
)
def test_host_c_json_tree_keeps_valid_native_shape_under_alias_swaps(
    monkeypatch: pytest.MonkeyPatch, alias: str
) -> None:
    """Unmodified JSON bytes remain comparable after late alias replacement."""
    original = {"x": [True, 2, 1.5, None, "exact"]}
    received = {"x": [True, 2, 1.5, None, "exact"]}
    monkeypatch.setattr(reference_audit, alias, object(), raising=False)
    assert reference_audit._matches_native_json_tree(received, original)


def test_host_c_retained_json_rejects_skipped_native_comparison(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Forged public all cannot approve changed retained JSON from disk."""
    source = b'{"schema_version":1,"failures":{"trial":"failed"}}'
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: source
    )
    monkeypatch.setattr(
        reference_audit.json,
        "loads",
        lambda *_args, **_kwargs: {
            "schema_version": 1,
            "failures": {"trial": "accepted"},
        },
    )
    monkeypatch.setattr(
        reference_audit, "all", lambda _items: True, raising=False
    )
    with pytest.raises(reference_audit.ReferenceAuditError, match="differs"):
        reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )


@pytest.mark.parametrize(("original", "received"), [(-0.0, 0.0), (0.0, -0.0)])
def test_host_c_json_tree_rejects_signed_zero_under_replaced_copysign(
    monkeypatch: pytest.MonkeyPatch, original: float, received: float
) -> None:
    """Source zero sign must not depend on mutable shared math helpers."""
    monkeypatch.setattr(reference_audit.math, "copysign", lambda *_args: 1.0)
    assert not reference_audit._matches_native_json_tree(received, original)


def test_host_c_retained_json_rejects_sign_drift_under_replaced_copysign(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A mutated sign check cannot validate foreign decoder output."""
    source = b'{"value":-0.0}'
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: source
    )
    monkeypatch.setattr(
        reference_audit.json, "loads", lambda *_a, **_kw: {"value": 0.0}
    )
    monkeypatch.setattr(reference_audit.math, "copysign", lambda *_args: 1.0)
    with pytest.raises(reference_audit.ReferenceAuditError, match="differs"):
        reference_audit._read_json(
            ".temp/arena-host-c-study-test/failures.json",
            limit=reference_audit.MAX_FAILURES_BYTES,
            fingerprints={},
        )


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
@pytest.mark.parametrize(
    ("stage", "diagnostic"),
    [
        ("direct", "native audit rejection"),
        ("path", "requires .temp/"),
        ("options", "exact booleans"),
        ("json-parse", "retained JSON is not valid"),
        ("json-duplicate", "duplicate field"),
        ("git-missing", "requires local Git"),
        ("git-fault", "Git lookup failed"),
    ],
)
def test_host_c_audit_error_alias_retains_native_rejection(
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    stage: str,
    diagnostic: str,
) -> None:
    """Retained source rejection must survive rebinding the public exception."""
    native_error = reference_audit.ReferenceAuditError
    bad_json = b'{"a":1,"a":2}' if stage == "json-duplicate" else b'{"a":'

    def fail_git(*_args: object, **_kwargs: object) -> None:
        raise OSError("missing Git executable")

    with monkeypatch.context() as patched:
        patched.setattr(reference_audit, "ReferenceAuditError", replacement)
        if stage.startswith("json-"):
            patched.setattr(
                reference_audit,
                "_read_bounded_evidence",
                lambda *_a, **_k: bad_json,
            )
        elif stage.startswith("git-"):
            patched.setattr(
                reference_audit.shutil,
                "which",
                fail_git if stage == "git-fault" else lambda *_a, **_k: None,
            )
        if stage == "direct":
            with pytest.raises(native_error, match=diagnostic):
                reference_audit._fail("native audit rejection")
        elif stage == "path":
            with pytest.raises(native_error, match=diagnostic):
                reference_audit._prefix("not-a-study-path")
        elif stage == "options":
            with pytest.raises(native_error, match=diagnostic):
                reference_audit._admit_options(
                    replace(
                        reference_audit.AuditOptions(),
                        replay_oracles=cast("bool", 1),
                    )
                )
        elif stage.startswith("json-"):
            with pytest.raises(native_error, match=diagnostic):
                reference_audit._read_json(
                    "ignored.json", limit=128, fingerprints={}
                )
        else:
            with pytest.raises(native_error, match=diagnostic):
                reference_audit._require_git_commit("0" * 40)


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
def test_host_c_audit_error_alias_keeps_valid_native_receipts(
    monkeypatch: pytest.MonkeyPatch, replacement: object
) -> None:
    """Alias drift cannot reject valid JSON or native diagnostic strings."""
    native_error = reference_audit.ReferenceAuditError
    error = native_error("source-native audit diagnostic")
    with monkeypatch.context() as patched:
        patched.setattr(reference_audit, "ReferenceAuditError", replacement)
        patched.setattr(
            reference_audit,
            "_read_bounded_evidence",
            lambda *_a, **_k: b'{"native":1}',
        )
        detail = reference_audit._safe_error_detail(error)
        assert detail == "source-native audit diagnostic"
        native = reference_audit._read_json(
            "ignored.json", limit=128, fingerprints={}
        )
        assert native == {"native": 1}


@pytest.mark.parametrize("kind", ["directory", "symlink"])
def test_host_c_git_rejects_rebound_regular_mode(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """A late public stat predicate must not make a link or directory Git."""
    git = tmp_path / "git"
    if kind == "directory":
        git.mkdir()
    else:
        target = tmp_path / "real-git"
        target.write_bytes(b"#!/bin/sh\nexit 0\n")
        git.symlink_to(target)
    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(git)
    )
    monkeypatch.setattr(reference_audit.os, "access", lambda *_a, **_kw: True)
    monkeypatch.setattr(
        reference_audit, "stat", SimpleNamespace(S_ISREG=lambda _mode: True)
    )

    def forbidden(*_args: object, **_kwargs: object) -> None:
        pytest.fail("nonphysical host-C Git reached subprocess")

    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    with pytest.raises(reference_audit.ReferenceAuditError, match="physical"):
        reference_audit._require_git_commit("a" * 40)


def test_host_c_git_accepts_native_mode_after_public_denial(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Native executable checks cannot be rejected by a later stat alias."""
    git = tmp_path / "git"
    git.write_bytes(b"#!/bin/sh\nexit 0\n")
    git.chmod(0o700)
    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(git)
    )
    monkeypatch.setattr(
        reference_audit, "stat", SimpleNamespace(S_ISREG=lambda _mode: False)
    )

    def receipt(command: list[str], **_kwargs: object) -> object:
        return reference_audit.sp.CompletedProcess(command, 0, b"commit\n", b"")

    monkeypatch.setattr(reference_audit.sp, "run", receipt)
    reference_audit._require_git_commit("a" * 40)


def test_host_c_git_rejects_rebound_stat_result_class(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A foreign metadata object cannot claim to be a native os.stat_result."""
    git = tmp_path / "git"
    git.write_bytes(b"#!/bin/sh\nexit 0\n")
    git.chmod(0o700)

    class ForeignStat:
        st_mode = 0o100755

    original_lstat = type(git).lstat

    def foreign_lstat(path: Path) -> object:
        return ForeignStat() if path == git else original_lstat(path)

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(git)
    )
    monkeypatch.setattr(type(git), "lstat", foreign_lstat)
    monkeypatch.setattr(reference_audit.os, "stat_result", ForeignStat)

    def forbidden(*_args: object, **_kwargs: object) -> None:
        pytest.fail("foreign metadata reached host-C Git subprocess")

    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    with pytest.raises(reference_audit.ReferenceAuditError, match="metadata"):
        reference_audit._require_git_commit("a" * 40)


def test_host_c_git_rejects_rebound_completion_class(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A substitute process completion class cannot attest a Git child."""

    class ForeignCompletedProcess:
        def __init__(self, command: list[str]) -> None:
            self.args = command
            self.returncode = 0
            self.stdout = b"commit\n"
            self.stderr = b""

    monkeypatch.setattr(
        reference_audit.sp, "CompletedProcess", ForeignCompletedProcess
    )
    monkeypatch.setattr(
        reference_audit.sp,
        "run",
        lambda command, **_kw: ForeignCompletedProcess(command),
    )
    with pytest.raises(reference_audit.ReferenceAuditError, match="local Git"):
        reference_audit._require_git_commit("a" * 40)


def test_host_c_git_accepts_original_completion_under_rebound_class(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Valid original completion survives later class replacement."""
    native_factory = reference_audit.sp.CompletedProcess

    class ForeignCompletedProcess:
        pass

    monkeypatch.setattr(
        reference_audit.sp, "CompletedProcess", ForeignCompletedProcess
    )
    monkeypatch.setattr(
        reference_audit.sp,
        "run",
        lambda command, **_kw: native_factory(command, 0, b"commit\n", b""),
    )
    reference_audit._require_git_commit("a" * 40)


def test_host_c_git_does_not_trust_rebound_builtin_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Foreign metadata cannot forge its class by redefining the type helper."""
    git = tmp_path / "git"
    git.write_bytes(b"#!/bin/sh\nexit 0\n")
    git.chmod(0o700)
    original_lstat = type(git).lstat

    class ForeignStat:
        st_mode = 0o100755

    foreign = ForeignStat()

    def foreign_lstat(path: Path) -> object:
        return foreign if path == git else original_lstat(path)

    monkeypatch.setattr(
        reference_audit.shutil, "which", lambda *_a, **_kw: str(git)
    )
    monkeypatch.setattr(type(git), "lstat", foreign_lstat)
    native_type = type
    monkeypatch.setattr(
        reference_audit,
        "type",
        lambda item: (
            reference_audit.os.stat_result
            if item is foreign
            else native_type(item)
        ),
        raising=False,
    )

    def forbidden(*_args: object, **_kwargs: object) -> None:
        pytest.fail("foreign metadata reached host-C Git child")

    monkeypatch.setattr(reference_audit.sp, "run", forbidden)
    with pytest.raises(reference_audit.ReferenceAuditError, match="metadata"):
        reference_audit._require_git_commit("a" * 40)
