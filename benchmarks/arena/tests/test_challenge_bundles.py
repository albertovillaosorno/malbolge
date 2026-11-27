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
#   - Arena-to-parametric-challenge canonical replay regression checks.
# - Must-Not:
#   - Present generated oracle agreement as compiled Malbolge correctness.
# - Allows:
#   - Inputs: synthetic challenge bundles and source-reported trial records.
#   - Outputs: assertions on exact replay, provenance, and fail-closed drift.
#   - Side effects: bounded test-local source/oracle/manifest copies.
# - Split-When:
#   - Different challenge families gain separately governed bundle admission.
# - Merge-When:
#   - The generator's source replay boundary owns these cross-record checks.
# - Summary:
#   - Binds reported arena workloads to exact deterministic challenge bytes.
# - Description:
#   - Regenerates canonical challenges without measuring downstream algorithms.
# - Usage:
#   - `python -B -m pytest benchmarks/arena/tests/test_challenge_bundles.py`.
# - Defaults:
#   - Missing, unsafe, fabricated and incompatible challenge files fail closed.
#

"""Challenge bundle preflight tests, not compiler performance claims."""

from __future__ import annotations

import copy
import csv
from hashlib import sha256
from io import StringIO
import json
import sys
from types import SimpleNamespace
from typing import TYPE_CHECKING
from typing import cast

import pytest

from benchmarks.arena import analyze
from benchmarks.arena import challenge_bundles
from benchmarks.arena import evidence
from benchmarks.arena import raw_samples
from benchmarks.arena.tests.test_evidence import sample_study
from benchmarks.challenges import generate

if TYPE_CHECKING:
    from collections.abc import Iterable
    from collections.abc import Iterator
    from collections.abc import Sized
    from pathlib import Path
    from typing import Any

FAMILY = "arithmetic-dag"
PROFILE = "malbolge-2026.3"
SEED = 7
NODES = 4
BUNDLE_ROOT = "challenge-bundles"
PREFIX = f"{BUNDLE_ROOT}/{FAMILY}/v1/seed-{SEED}/nodes-{NODES}"
MATCH_SCOPE = "Deterministic challenge bundle replay"
CHALLENGE_MISMATCH = "deterministic regeneration"
ALGORITHM_COUNT = 2
DIFFICULTY_COUNT = 2
BASELINE = "baseline"
VERIFICATION_NOTE = "verification_note"
ORACLE_KIND = "oracle"
LINKED = "symlink"
MISSING = "missing"


def _generated(nodes: int = NODES) -> generate.GeneratedChallenge:
    return generate.generate(
        generate.ChallengeIdentity(
            family=FAMILY,
            version=1,
            seed=SEED,
            profile=PROFILE,
            nodes=nodes,
        )
    )


def _publish(root: Path, nodes: int = NODES) -> str:
    output = f"{BUNDLE_ROOT}/{FAMILY}/v1/seed-{SEED}/nodes-{nodes}"
    directory = root / output
    directory.mkdir(parents=True, exist_ok=True)
    generated = _generated(nodes)
    for name, payload in zip(
        challenge_bundles.BUNDLE_FILES,
        (generated.source, generated.oracle, generated.manifest),
        strict=True,
    ):
        _ = (directory / name).write_bytes(payload)
    return output


def _set_run_case(root: Path, row: dict[str, Any], nodes: int) -> None:
    generated = _generated(nodes)
    identity = json.loads(generated.manifest)["identity"]
    case = row["case"]
    old_difficulty = case["difficulty"]
    old_seed = case["seed"]
    old_workload = case["workload_sha256"]
    case.update({
        "family": FAMILY,
        "version": 1,
        "seed": SEED,
        "difficulty": nodes,
        "workload_sha256": sha256(generated.source).hexdigest(),
    })
    path = root / row["experiment_manifest"]
    text = path.read_text(encoding="utf-8")
    text = text.replace(
        'family = "protocol-fixture-v1"',
        f'family = "{FAMILY}"',
    )
    text = text.replace(
        f"difficulty = {old_difficulty}",
        f"difficulty = {nodes}",
    )
    text = text.replace(f"seed = {old_seed}", f"seed = {SEED}")
    text = text.replace(
        'target_profile = "profile-independent"',
        f'target_profile = "{PROFILE}"\n'
        'target_profile_fingerprint = "'
        + str(identity["target_profile_fingerprint"])
        + '"',
    )
    text = text.replace(
        f'workload_sha256 = "{old_workload}"',
        f'workload_sha256 = "{case["workload_sha256"]}"',
    )
    _ = path.write_text(text, encoding="utf-8")


def _study(root: Path) -> dict[str, Any]:
    document = sample_study(root)
    document["study"]["target_profile"] = PROFILE
    _publish(root)
    for row in document["observations"]:
        _set_run_case(root, row, NODES)
    return document


def _preflight(document: dict[str, Any], root: Path) -> dict[str, Any]:
    admitted = analyze.parse_document(json.dumps(document))
    return evidence.validate_links(
        admitted,
        root,
        policy=evidence.EvidencePolicy(
            challenge_root=BUNDLE_ROOT,
        ),
    )


def _direct_bundle() -> tuple[dict[str, Any], dict[str, bytes]]:
    generated = _generated()
    case = {
        "family": FAMILY,
        "version": 1,
        "difficulty": NODES,
        "seed": SEED,
        "workload_sha256": sha256(generated.source).hexdigest(),
    }
    files: dict[str, bytes] = dict(
        zip(
            challenge_bundles.BUNDLE_FILES,
            (generated.source, generated.oracle, generated.manifest),
            strict=True,
        )
    )
    return case, files


@pytest.mark.parametrize(
    "malformed_case",
    [
        None,
        {},
        {"difficulty": None},
        {"difficulty": False},
        {"difficulty": "4"},
        {"difficulty": float("inf")},
    ],
    ids=[
        "missing-case",
        "empty",
        "missing-fields",
        "boolean",
        "text",
        "infinite",
    ],
)
def test_direct_bundle_replay_rejects_malformed_case_shape(
    malformed_case: object,
) -> None:
    """A direct replay caller cannot escape the bundle's typed admission."""
    _, files = _direct_bundle()
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(
            cast("dict[str, Any]", malformed_case), PROFILE, files
        )


@pytest.mark.parametrize(
    "malformed_files",
    [None, {}, {"oracle.bin": 3}, {"program.c": "not bytes"}],
    ids=["missing-map", "missing-members", "wrong-oracle", "wrong-source"],
)
def test_direct_bundle_replay_rejects_malformed_payload_shape(
    malformed_files: object,
) -> None:
    """Invalid payload maps fail before canonical replay."""
    case, files = _direct_bundle()
    if isinstance(malformed_files, dict) and malformed_files:
        files.update(cast("dict[str, bytes]", malformed_files))
    else:
        files = cast("dict[str, bytes]", malformed_files)
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="bundle"):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize(
    ("field", "invalid"),
    [("family", []), ("family", None), ("workload_sha256", [])],
    ids=["family-list", "family-missing", "digest-list"],
)
def test_direct_bundle_rejects_unhashable_identity_fields(
    field: str, invalid: object
) -> None:
    """Forged identity fields cannot reach unhashable host lookup paths."""
    case, files = _direct_bundle()
    case[field] = invalid
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize(
    "digest",
    ["", "f" * 63, "F" * 64, "g" * 64, " " + "f" * 63],
    ids=["empty", "short", "uppercase", "nonhex", "leading-space"],
)
def test_direct_bundle_rejects_noncanonical_digest_before_generation(
    monkeypatch: pytest.MonkeyPatch,
    digest: str,
) -> None:
    """A malformed workload digest must not trigger expensive regeneration."""
    case, files = _direct_bundle()
    case["workload_sha256"] = digest
    called = False

    def unexpectedly_generate(_identity: generate.ChallengeIdentity) -> None:
        nonlocal called
        called = True
        message = "malformed workload digest reached canonical generation"
        raise AssertionError(message)

    monkeypatch.setattr(generate, "generate", unexpectedly_generate)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="lowercase SHA-256"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert not called


@pytest.mark.parametrize("sign", [1, -1], ids=["positive", "negative"])
def test_direct_bundle_rejects_extreme_native_version_before_formatting(
    sign: int,
) -> None:
    """Huge genuine ints must not escape as Python decimal-format faults."""
    case, files = _direct_bundle()
    case["version"] = sign * (1 << 50000)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_direct_evidence_bundle_preflight_rejects_extreme_version(
    tmp_path: Path,
) -> None:
    """Admitted native documents cannot format unbounded version path names."""
    document = _study(tmp_path)
    for row in document["observations"]:
        row["case"]["version"] = 1 << 50000
    admitted = analyze.admit_document(document)
    with pytest.raises(evidence.EvidenceError, match=r"challenge.*version"):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(challenge_root=BUNDLE_ROOT),
        )


class _HostileVersion:
    """A non-JSON version can execute its formatting hook during rejection."""

    def __str__(self) -> str:
        message = "caller-owned version formatting executed"
        raise AssertionError(message)


@pytest.mark.parametrize(
    ("field", "invalid"),
    [
        ("version", _HostileVersion()),
        ("version", True),
        ("version", 1.0),
        ("seed", True),
        ("seed", 7.0),
    ],
    ids=[
        "hostile-version",
        "boolean-version",
        "floating-version",
        "boolean-seed",
        "floating-seed",
    ],
)
def test_direct_bundle_rejects_foreign_numeric_identity_before_generation(
    field: str,
    invalid: object,
) -> None:
    """Only exact JSON integers can reach the generator's identity checks."""
    case, files = _direct_bundle()
    case[field] = invalid
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


class _HostileKey(str):
    """Foreign dict keys can run equality methods during set comparisons."""

    def __eq__(self, other: object) -> bool:
        del other
        message = "caller-owned mapping key equality executed"
        raise AssertionError(message)

    __hash__ = str.__hash__


@pytest.mark.parametrize("kind", ["case", "bundle"])
def test_direct_bundle_rejects_non_native_mapping_keys_before_comparison(
    kind: str,
) -> None:
    """Native JSON object keys only; never invoke foreign key equality hooks."""
    case, files = _direct_bundle()
    if kind == "case":
        case[_HostileKey("version")] = case.pop("version")
        diagnostic = "challenge"
    else:
        files[_HostileKey("oracle.bin")] = files.pop("oracle.bin")
        diagnostic = "bundle"
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=diagnostic
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize(
    ("member", "limit"),
    [
        ("program.c", challenge_bundles.MAX_SOURCE_BYTES),
        ("manifest.json", challenge_bundles.MAX_MANIFEST_BYTES),
    ],
    ids=["source", "manifest"],
)
def test_direct_bundle_replay_rejects_payload_over_budget(
    member: str, limit: int
) -> None:
    """Oversized payloads fail before potentially expensive regeneration."""
    case, files = _direct_bundle()
    files[member] = b"x" * (limit + 1)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="byte limit"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_direct_bundle_replay_accepts_exact_payload() -> None:
    """Defensive admission preserves independently regenerated bytes."""
    case, files = _direct_bundle()
    assert (
        challenge_bundles.verify_bundle(case, PROFILE, files)
        == case["workload_sha256"]
    )


def test_replay_rejects_forged_native_generator_result(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced generator cannot certify its own invented source bytes."""
    case, files = _direct_bundle()
    fake_source = files["program.c"] + b"\n/* substituted generator */\n"
    files["program.c"] = fake_source
    case["workload_sha256"] = sha256(fake_source).hexdigest()
    forged = generate.GeneratedChallenge(
        source=fake_source,
        oracle=files["oracle.bin"],
        manifest=files["manifest.json"],
    )
    monkeypatch.setattr(generate, "generate", lambda _identity: forged)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"canonical.*provider"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_replay_rejects_rebound_native_result_type(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced result type cannot redefine valid generator evidence."""
    case, files = _direct_bundle()
    fake_source = files["program.c"] + b"\n/* replaced result type */\n"
    files["program.c"] = fake_source
    case["workload_sha256"] = sha256(fake_source).hexdigest()

    class ForgedResult:
        def __init__(
            self, *, source: bytes, oracle: bytes, manifest: bytes
        ) -> None:
            del source
            self.source = fake_source
            self.oracle = oracle
            self.manifest = manifest

    monkeypatch.setattr(generate, "GeneratedChallenge", ForgedResult)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"canonical.*payload"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


class _ForgedDigestText(str):
    """A foreign digest must not choose equality with its claimed workload."""

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __ne__(self, other: object) -> bool:
        del other
        return False


@pytest.mark.parametrize(
    "receipt",
    [
        None,
        False,
        0,
        b"digest",
        "a" * 64,
        _ForgedDigestText("not-the-source"),
    ],
    ids=["missing", "bool", "integer", "bytes", "wrong-digest", "spoofed"],
)
def test_direct_bundle_rejects_untrusted_source_hash_receipt(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Only an exact matching native string can attest the regenerated source."""
    case, files = _direct_bundle()

    class Digest:
        def hexdigest(self) -> object:
            return receipt

    monkeypatch.setattr(challenge_bundles, "sha256", lambda _source: Digest())
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="SHA-256"):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_bundle_replay_rejects_fabricated_equal_source_hash_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged native digest must not legitimize a false workload identity."""
    case, files = _direct_bundle()
    false_digest = "0" * challenge_bundles.SHA256_HEX_LENGTH
    assert case["workload_sha256"] != false_digest
    case["workload_sha256"] = false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    monkeypatch.setattr(
        challenge_bundles, "sha256", lambda _source: ForgedHash()
    )
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="SHA-256"):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_bundle_replay_rejects_jointly_substituted_sha256_providers(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Two aliases of one substituted provider cannot attest source bytes."""
    case, files = _direct_bundle()
    false_digest = "0" * challenge_bundles.SHA256_HEX_LENGTH
    assert case["workload_sha256"] != false_digest
    case["workload_sha256"] = false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    def forged_hash(_source: bytes) -> ForgedHash:
        return ForgedHash()

    # Substitute the module's mutable stdlib alias without affecting the
    # canonical challenge generator's own hash implementation.
    monkeypatch.setattr(challenge_bundles, "sha256", forged_hash)
    monkeypatch.setattr(
        challenge_bundles,
        "hashlib",
        SimpleNamespace(sha256=forged_hash, new=challenge_bundles.hashlib.new),
    )
    with pytest.raises(
        challenge_bundles.ChallengeBundleError,
        match="source SHA-256 receipt differs",
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_bundle_replay_rejects_jointly_forged_hash_constructors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Two replaced digest constructors must not invent a workload identity."""
    case, files = _direct_bundle()
    false_digest = "0" * challenge_bundles.SHA256_HEX_LENGTH
    assert case["workload_sha256"] != false_digest
    case["workload_sha256"] = false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    def forged_sha256(_source: bytes) -> ForgedHash:
        return ForgedHash()

    def forged_named_hash(_algorithm: str, _source: bytes) -> ForgedHash:
        return ForgedHash()

    # Swap only the consumer's provider namespace; the source generator's
    # original hash routines are unaffected. Both returned digests agree.
    monkeypatch.setattr(challenge_bundles, "sha256", forged_sha256)
    monkeypatch.setattr(
        challenge_bundles,
        "hashlib",
        SimpleNamespace(sha256=forged_sha256, new=forged_named_hash),
    )
    with pytest.raises(
        challenge_bundles.ChallengeBundleError,
        match="source SHA-256 receipt differs",
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("stage", ["digest", "hexdigest"])
def test_direct_bundle_types_unexpected_source_hash_fault(
    monkeypatch: pytest.MonkeyPatch,
    stage: str,
) -> None:
    """Hashing dependency failures retain the exception without formatting."""
    case, files = _direct_bundle()
    fault = _UnexpectedHostileGeneratorError("opaque digest fault")

    class Digest:
        def hexdigest(self) -> str:
            raise fault

    def forged_hash(_source: bytes) -> Digest:
        if stage == "digest":
            raise fault
        return Digest()

    monkeypatch.setattr(challenge_bundles, "sha256", forged_hash)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"source.*SHA-256"
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize(
    "fault_type",
    [
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
        IndexError,
        OverflowError,
    ],
)
def test_direct_bundle_replay_types_generator_host_faults(
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Dependency faults cannot escape the replay evidence boundary."""
    case, files = _direct_bundle()
    fault = fault_type("injected canonical challenge generation failure")

    def fail_generation(_identity: generate.ChallengeIdentity) -> None:
        raise fault

    monkeypatch.setattr(generate, "generate", fail_generation)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError,
        match=r"challenge.*regeneration",
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert caught.value.__cause__ is fault


class _UnexpectedHostileGeneratorError(Exception):
    """A canonical dependency may raise a custom ordinary failure."""

    def __str__(self) -> str:
        raise AssertionError("unexpected generator failure formatter executed")


def test_direct_bundle_types_unexpected_foreign_generator_exception(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Custom dependency failures retain a cause without invoking its hooks."""
    case, files = _direct_bundle()
    fault = _UnexpectedHostileGeneratorError("opaque host fault")

    def fail_generation(_identity: generate.ChallengeIdentity) -> None:
        raise fault

    monkeypatch.setattr(generate, "generate", fail_generation)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError,
        match="challenge canonical regeneration dependency failed",
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert caught.value.__cause__ is fault


class _HostileGeneratorError(generate.ChallengeError):
    """A synthetic dependency error whose diagnostic hook is unsafe."""

    def __str__(self) -> str:
        message = "generator exception formatting should not execute"
        raise AssertionError(message)


def test_direct_bundle_replay_does_not_format_generator_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Canonical generation failures retain their original cause safely."""
    case, files = _direct_bundle()
    fault = _HostileGeneratorError("injected failure")

    def fail_generation(_identity: generate.ChallengeIdentity) -> None:
        raise fault

    monkeypatch.setattr(generate, "generate", fail_generation)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge identity"
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert caught.value.__cause__ is fault


class _ForgedGeneratedBytes(bytes):
    """A foreign byte subclass can lie about canonical payload equality."""

    def __eq__(self, _other: object) -> bool:
        return True

    def __ne__(self, _other: object) -> bool:
        return False


@pytest.mark.parametrize("field", ["source", "oracle", "manifest"])
def test_direct_bundle_rejects_foreign_generated_payload_bytes(
    monkeypatch: pytest.MonkeyPatch,
    field: str,
) -> None:
    """Replayed evidence must not rely on foreign equality hooks."""
    case, files = _direct_bundle()
    original = _generated()
    payloads = {
        "source": original.source,
        "oracle": original.oracle,
        "manifest": original.manifest,
    }
    payloads[field] = _ForgedGeneratedBytes(b"forged")
    forged = generate.GeneratedChallenge(
        source=payloads["source"],
        oracle=payloads["oracle"],
        manifest=payloads["manifest"],
    )
    monkeypatch.setattr(generate, "generate", lambda _identity: forged)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"canonical.*payload"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("result", [None, object(), (b"x", b"y", b"z")])
def test_direct_bundle_rejects_malformed_generator_result(
    monkeypatch: pytest.MonkeyPatch,
    result: object,
) -> None:
    """A dependency's malformed result is not a verified challenge."""
    case, files = _direct_bundle()
    monkeypatch.setattr(generate, "generate", lambda _identity: result)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"canonical.*payload"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("missing", ["source", "oracle", "manifest"])
def test_direct_bundle_types_incomplete_canonical_generator_payload(
    monkeypatch: pytest.MonkeyPatch,
    missing: str,
) -> None:
    """Uninitialized native result slots cannot bypass typed replay rejection."""
    case, files = _direct_bundle()
    original = _generated()
    partial = object.__new__(generate.GeneratedChallenge)
    for field in ("source", "oracle", "manifest"):
        if field != missing:
            object.__setattr__(partial, field, getattr(original, field))
    monkeypatch.setattr(generate, "generate", lambda _identity: partial)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"canonical.*payload"
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert type(caught.value.__cause__) is AttributeError


def test_canonical_challenge_bundle_regenerates_without_execution(
    tmp_path: Path,
) -> None:
    """Two algorithms share one exact challenge, not fabricated sample work."""
    document = _study(tmp_path)
    checked = _preflight(document, tmp_path)
    assert checked["regenerated_challenge_bundles"] == 1
    assert checked["challenge_source_sha256"] == {
        PREFIX: sha256(_generated().source).hexdigest(),
    }
    assert checked["reported_trials_checked"] == ALGORITHM_COUNT
    assert MATCH_SCOPE in checked["scope"]


@pytest.mark.parametrize("filename", challenge_bundles.BUNDLE_FILES)
def test_any_mutated_challenge_payload_is_rejected(
    tmp_path: Path,
    filename: str,
) -> None:
    """Changed source, oracle, or manifest bytes fail canonical regeneration."""
    document = _study(tmp_path)
    path = tmp_path / PREFIX / filename
    raw = path.read_bytes()
    _ = path.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
    with pytest.raises(evidence.EvidenceError, match="bundle differs"):
        _preflight(document, tmp_path)


def test_wrong_reported_digest_rejected_even_when_files_are_consistent(
    tmp_path: Path,
) -> None:
    """Producer-declared workload SHA cannot differ from regenerated C."""
    document = _study(tmp_path)
    wrong = "f" * analyze.SHA256_HEX_LENGTH
    for row in document["observations"]:
        original = row["case"]["workload_sha256"]
        row["case"]["workload_sha256"] = wrong
        path = tmp_path / row["experiment_manifest"]
        _ = path.write_text(
            path.read_text(encoding="utf-8").replace(original, wrong),
            encoding="utf-8",
        )
    with pytest.raises(evidence.EvidenceError, match="workload SHA-256"):
        _preflight(document, tmp_path)


@pytest.mark.parametrize("kind", ["symlink", "missing", "extra"])
def test_bundle_requires_exact_ordinary_files(
    tmp_path: Path, kind: str
) -> None:
    """Missing and linked files are never trusted challenge provenance."""
    document = _study(tmp_path)
    source = tmp_path / PREFIX / "program.c"
    if kind == LINKED:
        source.unlink()
        source.symlink_to(tmp_path / PREFIX / "oracle.bin")
    elif kind == MISSING:
        source.unlink()
    else:
        with source.open("ab") as stream:
            _ = stream.write(b"x")
    with pytest.raises(
        evidence.EvidenceError, match=r"bundle|symlink|FileNotFound"
    ):
        _preflight(document, tmp_path)


def test_bounded_replay_rejects_excessive_challenge_difficulty(
    tmp_path: Path,
) -> None:
    """No unbounded regeneration is triggered by producer-controlled nodes."""
    document = _study(tmp_path)
    over = challenge_bundles.MAX_BUNDLE_NODES + 1
    for row in document["observations"]:
        row["case"]["difficulty"] = over
        path = tmp_path / row["experiment_manifest"]
        _ = path.write_text(
            path.read_text(encoding="utf-8").replace(
                f"difficulty = {NODES}",
                f"difficulty = {over}",
            ),
            encoding="utf-8",
        )
    with pytest.raises(evidence.EvidenceError, match=r"bundle|4096-node"):
        _preflight(document, tmp_path)


def test_challenge_bundle_root_cannot_escape_or_follow_links(
    tmp_path: Path,
) -> None:
    """Even an opt-in direct API caller cannot select a parent directory."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    with pytest.raises(evidence.EvidenceError, match="canonical relative"):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(
                challenge_root="../untrusted",
            ),
        )
    root_link = tmp_path / "linked-challenge"
    root_link.symlink_to(tmp_path / BUNDLE_ROOT)
    with pytest.raises(evidence.EvidenceError, match="symlink"):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(
                challenge_root="linked-challenge",
            ),
        )


def test_different_difficulty_bundles_have_distinct_verified_source_hashes(
    tmp_path: Path,
) -> None:
    """One study may cite two real difficulties without pooling them."""
    document = _study(tmp_path)
    next_nodes = NODES + 1
    _publish(tmp_path, nodes=next_nodes)
    for row in tuple(document["observations"]):
        new_row = copy.deepcopy(row)
        old_path = tmp_path / row["experiment_manifest"]
        new_relative = row["experiment_manifest"].replace(".toml", "-next.toml")
        _ = (tmp_path / new_relative).write_bytes(old_path.read_bytes())
        new_row["experiment_manifest"] = new_relative
        _set_run_case(tmp_path, new_row, next_nodes)
        new_row["raw_sample"] = row["raw_sample"]
        document["observations"].append(new_row)
    # Reassign each new run's raw path identity unchanged; each trial uses the
    # same retained sample file but different challenge source and run manifest.
    checked = _preflight(document, tmp_path)
    assert checked["regenerated_challenge_bundles"] == DIFFICULTY_COUNT
    assert set(checked["challenge_source_sha256"].values()) == {
        sha256(_generated(NODES).source).hexdigest(),
        sha256(_generated(next_nodes).source).hexdigest(),
    }


def test_challenge_bundle_cli_never_emits_partial_report_after_drift(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The operator receives a complete report or no published capacity data."""
    document = _study(tmp_path)
    input_path = tmp_path / "study.json"
    _ = input_path.write_text(json.dumps(document), encoding="utf-8")
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(input_path),
            "--root",
            str(tmp_path),
            "--challenge-root",
            BUNDLE_ROOT,
        ],
    )
    assert evidence.main() == 0
    result = json.loads(capsys.readouterr().out)
    assert result["evidence_preflight"]["regenerated_challenge_bundles"] == 1
    source = tmp_path / PREFIX / "program.c"
    _ = source.write_bytes(source.read_bytes() + b"untrusted")
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    failure = capsys.readouterr()
    assert not failure.out
    assert CHALLENGE_MISMATCH in failure.err


@pytest.mark.parametrize("filename", challenge_bundles.BUNDLE_FILES)
def test_challenge_bundle_rechecks_mutation_after_report_assembly(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    filename: str,
) -> None:
    """An accepted bundle cannot drift while the preflight report is built."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    original_report = evidence._report_links

    def mutate_after_report(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_report(*args, **kwargs)
        path = tmp_path / PREFIX / filename
        previous = path.read_bytes()
        _ = path.write_bytes(previous[:-1] + bytes([previous[-1] ^ 1]))
        return report

    monkeypatch.setattr(evidence, "_report_links", mutate_after_report)
    with pytest.raises(
        evidence.EvidenceError, match="challenge bundle changed"
    ):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(challenge_root=BUNDLE_ROOT),
        )


@pytest.mark.parametrize("filename", challenge_bundles.BUNDLE_FILES)
def test_challenge_bundle_rechecks_during_host_c_replay(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    filename: str,
) -> None:
    """Later host-C replay cannot certify bytes altered after generation."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))

    def mutate_during_replay(
        _document: dict[str, Any],
        _sources: dict[str, str],
        _root: str,
    ) -> dict[str, str]:
        path = tmp_path / PREFIX / filename
        previous = path.read_bytes()
        _ = path.write_bytes(previous[:-1] + bytes([previous[-1] ^ 1]))
        return {}

    monkeypatch.setattr(
        evidence, "_replay_host_c_challenges", mutate_during_replay
    )
    with pytest.raises(
        evidence.EvidenceError, match="challenge bundle changed"
    ):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(
                challenge_root=BUNDLE_ROOT,
                require_host_c_challenge_oracle=True,
            ),
        )


def test_evidence_cli_rechecks_bundle_mutated_after_preflight(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """An analyzed report cannot outlive changed challenge oracle bytes."""
    document = _study(tmp_path)
    source = tmp_path / "study.json"
    _ = source.write_text(json.dumps(document), encoding="utf-8")
    original_analyze = analyze.analyze

    def rewrite_during_analysis(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_analyze(*args, **kwargs)
        path = tmp_path / PREFIX / "oracle.bin"
        original = path.read_bytes()
        _ = path.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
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
            "--challenge-root",
            BUNDLE_ROOT,
        ],
    )
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    failure = capsys.readouterr()
    assert not failure.out
    assert "challenge bundle changed" in failure.err


def test_post_analysis_recheck_does_not_repeat_host_c_oracle(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Retained hashes are rechecked without expensive second host-C replay."""
    document = _study(tmp_path)
    source = tmp_path / "study.json"
    _ = source.write_text(json.dumps(document), encoding="utf-8")
    calls = 0

    def replay_once(*args: Any, **kwargs: Any) -> dict[str, str]:
        nonlocal calls
        _ = (args, kwargs)
        calls += 1
        return {}

    monkeypatch.setattr(evidence, "_replay_host_c_challenges", replay_once)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "arena-evidence",
            str(source),
            "--root",
            str(tmp_path),
            "--challenge-root",
            BUNDLE_ROOT,
            "--require-host-c-challenge-oracle",
        ],
    )
    assert evidence.main() == 0
    assert calls == 1
    reported = json.loads(capsys.readouterr().out)
    assert reported["evidence_preflight"]["regenerated_challenge_bundles"] == 1


def _forged_repetition(
    root: Path,
    original: dict[str, Any],
    *,
    trial: int,
    digest: str,
) -> dict[str, Any]:
    copied = copy.deepcopy(original)
    copied["trial"] = trial
    copied["case"]["workload_sha256"] = digest
    old_manifest = root / original["experiment_manifest"]
    new_path = original["experiment_manifest"].replace(
        ".toml",
        "-second.toml",
    )
    _ = (root / new_path).write_text(
        old_manifest.read_text(encoding="utf-8").replace(
            original["case"]["workload_sha256"],
            digest,
        ),
        encoding="utf-8",
    )
    copied["experiment_manifest"] = new_path
    return copied


def test_challenge_replay_cannot_reuse_digest_for_changed_trial_source(
    tmp_path: Path,
) -> None:
    """Regenerated C binds every trial even if its case label is unchanged."""
    document = _study(tmp_path)
    fake_digest = "f" * analyze.SHA256_HEX_LENGTH
    for original in tuple(document["observations"]):
        document["observations"].append(
            _forged_repetition(tmp_path, original, trial=1, digest=fake_digest),
        )
    with pytest.raises(evidence.EvidenceError, match="repeated challenge case"):
        _preflight(document, tmp_path)


def test_challenge_root_with_embedded_nul_is_typed_rejection(
    tmp_path: Path,
) -> None:
    """Malformed policy roots must not leak operating-system path exceptions."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    with pytest.raises(evidence.EvidenceError, match="canonical relative"):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(challenge_root="bundle\x00escape"),
        )


def _integrated_csv(row: dict[str, Any]) -> bytes:
    case = row["case"]
    values = {
        "schema_version": "2",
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
        **{key: str(value) for key, value in row["metrics"].items()},
    }
    output = StringIO(newline="")
    writer = csv.DictWriter(
        output,
        raw_samples.HEADER_2,
        lineterminator="\n",
    )
    writer.writeheader()
    writer.writerow(values)
    return output.getvalue().encode("utf-8")


def _integrated_study(root: Path) -> dict[str, Any]:
    """Build a fully linked synthetic v2 study from a real source generator.

    Returns:
        Two synthetic reported runs with canonical challenge provenance.

    """
    document = _study(root)
    document["study"]["budget"] = {
        "time_ns": 1_000_000_000,
        "memory_bytes": 128 * 1_048_576,
    }
    document["study"]["objectives"].append("energy_uj")
    for row in document["observations"]:
        candidate = row["algorithm"] != BASELINE
        row["metrics"]["energy_uj"] = 20 if candidate else 10
        row["metrics"]["elapsed_ns"] = 8 if candidate else 10
        raw = _integrated_csv(row)
        _ = (root / row["raw_sample"]).write_bytes(raw)
        manifest = root / row["experiment_manifest"]
        content = manifest.read_text(encoding="utf-8").replace(
            "seconds = 1",
            "seconds = 1\nmemory_mib = 128",
        )
        content += (
            "\n[arena_trial]\nschema_version = 1\ntrial = 0\n"
            f'raw_sha256 = "{sha256(raw).hexdigest()}"\n'
        )
        _ = manifest.write_text(content, encoding="utf-8")
    return document


def _all_policy() -> evidence.EvidencePolicy:
    return evidence.EvidencePolicy(
        challenge_root=BUNDLE_ROOT,
        require_raw_rows=True,
        require_trial_run_identity=True,
        require_budget_agreement=True,
        require_matched_accelerator=True,
    )


def test_all_opt_in_evidence_checks_compose_without_measurement_claim(
    tmp_path: Path,
) -> None:
    """One reproducible generated workload exercises all strict interfaces."""
    document = _integrated_study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    checked = evidence.validate_links(admitted, tmp_path, policy=_all_policy())
    assert checked["regenerated_challenge_bundles"] == 1
    assert checked["raw_rows_matched"] == ALGORITHM_COUNT
    assert checked["trial_run_links_checked"] == ALGORITHM_COUNT
    assert checked["run_budget_links_checked"] == ALGORITHM_COUNT
    assert len(checked["declared_run_accelerators"]) == ALGORITHM_COUNT
    report = analyze.analyze(admitted)
    assert report["pareto_frontiers"][0]["algorithms"] == [
        "baseline",
        "candidate",
    ]
    assert VERIFICATION_NOTE in report


@pytest.mark.parametrize("tamper", ["oracle", "raw"])
def test_full_evidence_pipeline_rejects_oracle_or_raw_drift(
    tmp_path: Path,
    tamper: str,
) -> None:
    """Neither an oracle change nor a CSV change bypasses strict preflight."""
    document = _integrated_study(tmp_path)
    if tamper == ORACLE_KIND:
        oracle = tmp_path / PREFIX / "oracle.bin"
        _ = oracle.write_bytes(b"xxxx")
    else:
        row = document["observations"][0]
        raw = tmp_path / row["raw_sample"]
        row["metrics"]["energy_uj"] += 1
        _ = raw.write_bytes(_integrated_csv(row))
    admitted = analyze.parse_document(json.dumps(document))
    with pytest.raises(evidence.EvidenceError, match=r"bundle|raw SHA-256"):
        evidence.validate_links(admitted, tmp_path, policy=_all_policy())


@pytest.mark.parametrize(
    ("policy", "substitute", "field", "value"),
    [
        (
            "CASE_FIELDS",
            challenge_bundles.CASE_FIELDS | {"invented"},
            "invented",
            1,
        ),
        ("MAX_BUNDLE_NODES", 4097, "difficulty", 4097),
        ("MAX_BUNDLE_VERSION_BITS", 65, "version", 1 << 64),
        ("SHA256_HEX_LENGTH", 3, "workload_sha256", "abc"),
        (
            "SHA256_ALPHABET",
            challenge_bundles.SHA256_ALPHABET | {"g"},
            "workload_sha256",
            "g" * 64,
        ),
    ],
    ids=[
        "case-fields",
        "node-limit",
        "version-bits",
        "digest-length",
        "hex-alphabet",
    ],
)
def test_challenge_case_source_policy_cannot_be_rebound(
    monkeypatch: pytest.MonkeyPatch,
    policy: str,
    substitute: object,
    field: str,
    value: object,
) -> None:
    """Public policy edits cannot admit an identity rejected by native replay."""
    case, _files = _direct_bundle()
    case[field] = value
    monkeypatch.setattr(challenge_bundles, policy, substitute)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles._bounded_case(case)


@pytest.mark.parametrize(
    ("policy", "substitute", "member", "payload"),
    [
        (
            "MAX_SOURCE_BYTES",
            challenge_bundles.MAX_SOURCE_BYTES + 1,
            "program.c",
            b"x" * (challenge_bundles.MAX_SOURCE_BYTES + 1),
        ),
        (
            "MAX_MANIFEST_BYTES",
            challenge_bundles.MAX_MANIFEST_BYTES + 1,
            "manifest.json",
            b"x" * (challenge_bundles.MAX_MANIFEST_BYTES + 1),
        ),
        ("ORACLE_BYTES", 3, "oracle.bin", b"abc"),
    ],
    ids=["source-limit", "manifest-limit", "oracle-length"],
)
def test_challenge_file_source_policy_cannot_be_rebound(
    monkeypatch: pytest.MonkeyPatch,
    policy: str,
    substitute: object,
    member: str,
    payload: bytes,
) -> None:
    """Increasing local limits cannot admit unregistered bundle contents."""
    _case, files = _direct_bundle()
    files[member] = payload
    monkeypatch.setattr(challenge_bundles, policy, substitute)
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="bundle"):
        challenge_bundles._admit_files(files)


def test_challenge_bundle_file_names_are_source_bound(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An added file cannot become part of the canonical replay schema."""
    _case, files = _direct_bundle()
    files["extra.txt"] = b"invented"
    monkeypatch.setattr(
        challenge_bundles,
        "BUNDLE_FILES",
        (*challenge_bundles.BUNDLE_FILES, "extra.txt"),
    )
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="bundle"):
        challenge_bundles._admit_files(files)


def test_challenge_replay_keeps_native_policy_after_public_limits_lowered(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Public settings cannot reject valid original bytes or change replay."""
    case, files = _direct_bundle()
    for policy, substitute in (
        ("CASE_FIELDS", frozenset()),
        ("MAX_BUNDLE_NODES", 1),
        ("MAX_BUNDLE_VERSION_BITS", 0),
        ("SHA256_HEX_LENGTH", 3),
        ("SHA256_ALPHABET", frozenset()),
        ("MAX_SOURCE_BYTES", 1),
        ("MAX_MANIFEST_BYTES", 1),
        ("ORACLE_BYTES", 1),
        ("BUNDLE_FILES", ("not-a-source.txt",)),
    ):
        monkeypatch.setattr(challenge_bundles, policy, substitute)
    assert (
        challenge_bundles.verify_bundle(case, PROFILE, files)
        == case["workload_sha256"]
    )


@pytest.mark.parametrize(
    "mutation",
    ["correct-false-workload", "rewrite-family", "replace-source-bytes"],
)
def test_bundle_replay_rejects_input_mutation_during_hashing(
    monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    """A digest provider cannot change already-admitted caller-owned inputs."""
    case, files = _direct_bundle()
    correct_digest = case["workload_sha256"]
    if mutation == "correct-false-workload":
        case["workload_sha256"] = "0" * 64
        assert case["workload_sha256"] != correct_digest
    native_sha256 = challenge_bundles.sha256

    def mutate_on_hash(source: bytes):
        if mutation == "correct-false-workload":
            case["workload_sha256"] = correct_digest
        elif mutation == "rewrite-family":
            case["family"] = "branch-mix"
        else:
            files["program.c"] = b"forged caller-owned source"
        return native_sha256(source)

    monkeypatch.setattr(challenge_bundles, "sha256", mutate_on_hash)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=r"input.*changed"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("target", ["case", "files"])
def test_late_non_native_bundle_mutation_cannot_run_equality_hooks(
    monkeypatch: pytest.MonkeyPatch, target: str
) -> None:
    """Late foreign values fail native admission before dictionary comparison."""
    case, files = _direct_bundle()
    native_sha256 = challenge_bundles.sha256

    class ForeignValue:
        def __eq__(self, _other: object) -> bool:
            message = "foreign comparison must not run"
            raise AssertionError(message)

    def mutate_on_hash(source: bytes):
        if target == "case":
            case["family"] = ForeignValue()
        else:
            files["program.c"] = cast("bytes", ForeignValue())
        return native_sha256(source)

    monkeypatch.setattr(challenge_bundles, "sha256", mutate_on_hash)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("replacement", [None, int, object(), Exception])
@pytest.mark.parametrize("failure", ["canonical", "unexpected"])
def test_mutable_generator_error_alias_cannot_change_replay_failure_type(
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    failure: str,
) -> None:
    """The generator's public exception alias cannot rewrite typed failure."""
    case, files = _direct_bundle()
    original_error = generate.ChallengeError
    cause: Exception = (
        original_error("synthetic canonical failure")
        if failure == "canonical"
        else RuntimeError("synthetic dependency failure")
    )

    def fail_generation(_identity: generate.ChallengeIdentity) -> None:
        raise cause

    monkeypatch.setattr(generate, "ChallengeError", replacement)
    monkeypatch.setattr(generate, "generate", fail_generation)
    message = (
        "challenge identity cannot regenerate"
        if failure == "canonical"
        else "challenge canonical regeneration dependency failed"
    )
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match=message
    ) as caught:
        challenge_bundles.verify_bundle(case, PROFILE, files)
    assert caught.value.__cause__ is cause


@pytest.mark.parametrize("target", ["case", "files"])
def test_replay_rejects_set_substitution_that_hides_extra_source_entries(
    monkeypatch: pytest.MonkeyPatch, target: str
) -> None:
    """Replacing a global set helper cannot suppress forbidden source keys."""
    case, files = _direct_bundle()
    if target == "case":
        case["invented"] = "unregistered trial identity"
        changed: object = case
        allowed = set[object](challenge_bundles.CASE_FIELDS)
    else:
        files["foreign.bin"] = b"unregistered bundle member"
        changed = files
        allowed = set[object](challenge_bundles.BUNDLE_FILES)
    native_set = set

    def hide_foreign_key(value: object) -> set[object]:
        if value is changed:
            return allowed
        return native_set(cast("Iterable[object]", value))

    monkeypatch.setattr(
        challenge_bundles, "set", hide_foreign_key, raising=False
    )
    with pytest.raises(challenge_bundles.ChallengeBundleError):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_replay_rejects_zip_substitution_that_skips_bundle_comparison(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged pair iterator cannot certify a corrupted oracle file."""
    case, files = _direct_bundle()
    files["oracle.bin"] = b"\x00\x00\x00\x00"
    assert files["oracle.bin"] != _generated().oracle

    def skip_pairs(*_values: object, strict: bool = False) -> tuple[()]:
        return ()

    monkeypatch.setattr(challenge_bundles, "zip", skip_pairs, raising=False)
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="bundle"):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_replay_rejects_any_substitution_that_hides_payload_drift(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An empty mismatch detector cannot certify changed canonical bytes."""
    case, files = _direct_bundle()
    files["oracle.bin"] = b"\x00\x00\x00\x00"
    assert files["oracle.bin"] != _generated().oracle
    monkeypatch.setattr(
        challenge_bundles, "any", lambda _entries: False, raising=False
    )
    with pytest.raises(challenge_bundles.ChallengeBundleError, match="bundle"):
        challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("target", ["digest", "oracle"])
def test_challenge_bounds_reject_length_substitution(
    monkeypatch: pytest.MonkeyPatch, target: str
) -> None:
    """The public length lookup must not widen native admission policy."""
    case, files = _direct_bundle()
    if target == "digest":
        case["workload_sha256"] += "a"
        changed: object = case["workload_sha256"]
        expected = 64
    else:
        files["oracle.bin"] = b"abc"
        changed = files["oracle.bin"]
        expected = 4
    native_len = len

    def forged_length(value: object) -> int:
        return (
            expected if value is changed else native_len(cast("Sized", value))
        )

    monkeypatch.setattr(challenge_bundles, "len", forged_length, raising=False)
    if target == "digest":
        with pytest.raises(challenge_bundles.ChallengeBundleError):
            challenge_bundles._bounded_case(case)
    else:
        with pytest.raises(challenge_bundles.ChallengeBundleError):
            challenge_bundles._admit_files(files)


class _SourceTypeForgedMapping(dict[str, object]):
    """A mapping subclass whose iteration is untrusted executable code."""

    def __iter__(self) -> Iterator[str]:
        message = "foreign challenge mapping iteration executed"
        raise AssertionError(message)


@pytest.mark.parametrize("kind", ["case", "files"])
def test_challenge_bundle_native_map_type_ignores_forged_type_provider(
    monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """Foreign mapping subclasses must reject before their iterator hooks."""
    case, files = _direct_bundle()
    native_type = type
    monkeypatch.setattr(
        challenge_bundles,
        "type",
        lambda value: (
            dict
            if isinstance(value, _SourceTypeForgedMapping)
            else native_type(value)
        ),
        raising=False,
    )
    case_kind = "case"
    if kind == case_kind:
        case = cast("dict[str, Any]", _SourceTypeForgedMapping(case))
    else:
        files = cast("dict[str, bytes]", _SourceTypeForgedMapping(files))
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles.verify_bundle(case, PROFILE, files)


def test_valid_bundle_ignores_invalid_late_type_hint(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced type helper cannot suppress canonical original byte replay."""
    case, files = _direct_bundle()
    monkeypatch.setattr(
        challenge_bundles,
        "type",
        lambda value: type(None) if value is None else object,
        raising=False,
    )
    assert (
        challenge_bundles.verify_bundle(case, PROFILE, files)
        == (case["workload_sha256"])
    )


def test_challenge_native_dict_constructor_cannot_admit_foreign_map(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Changing public dict identity must not admit an overridden iterator."""
    case = _direct_bundle()[0]
    foreign = cast("dict[str, Any]", _SourceTypeForgedMapping(case))
    monkeypatch.setattr(
        challenge_bundles, "dict", _SourceTypeForgedMapping, raising=False
    )
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles._bounded_case(foreign)


def test_challenge_native_integer_identity_cannot_admit_boolean_case(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rebinding public integer identity must not admit boolean workloads."""
    case = _direct_bundle()[0]
    for name in ("version", "seed", "difficulty"):
        forged = True
        case[name] = cast("int", forged)
    monkeypatch.setattr(challenge_bundles, "int", bool, raising=False)
    with pytest.raises(
        challenge_bundles.ChallengeBundleError, match="challenge"
    ):
        challenge_bundles._bounded_case(case)


@pytest.mark.parametrize(
    ("provider", "replacement"),
    [("dict", list), ("str", int), ("int", bool), ("bytes", str)],
)
def test_challenge_valid_native_case_ignores_constructor_rebinding(
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
    replacement: type[object],
) -> None:
    """A late constructor identity cannot falsely invalidate native bytes."""
    case, files = _direct_bundle()
    monkeypatch.setattr(challenge_bundles, provider, replacement, raising=False)
    assert (
        challenge_bundles.verify_bundle(case, PROFILE, files)
        == (case["workload_sha256"])
    )


@pytest.mark.parametrize("replacement", [object(), RuntimeError])
@pytest.mark.parametrize(
    ("stage", "diagnostic"),
    [
        ("fail", "original challenge failure"),
        ("case", "exact arena case"),
        ("files", "canonical files"),
        ("generator", "identity cannot regenerate"),
        ("dependency", "regeneration dependency failed"),
        ("payload", "invalid payload"),
        ("hash", "SHA-256 computation failed"),
    ],
)
def test_challenge_bundle_error_alias_preserves_native_rejection(
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    stage: str,
    diagnostic: str,
) -> None:
    """A late public error alias must not corrupt typed replay rejection."""
    native_error = challenge_bundles.ChallengeBundleError
    case, files = _direct_bundle()

    def fail_generator(*_args: object, **_kwargs: object) -> None:
        raise generate.ChallengeError("source-native generator rejection")

    def fail_dependency(*_args: object, **_kwargs: object) -> None:
        raise OSError("foreign generator failure")

    def fail_hash(_raw: bytes) -> None:
        raise OSError("unavailable digest provider")

    with monkeypatch.context() as patched:
        patched.setattr(challenge_bundles, "ChallengeBundleError", replacement)
        if stage == "generator":
            patched.setattr(generate, "generate", fail_generator)
        elif stage == "dependency":
            patched.setattr(generate, "generate", fail_dependency)
        elif stage == "payload":
            patched.setattr(generate, "generate", lambda _identity: object())
        elif stage == "hash":
            patched.setattr(challenge_bundles, "sha256", fail_hash)
        if stage == "fail":
            with pytest.raises(native_error, match=diagnostic):
                challenge_bundles._fail("original challenge failure")
        elif stage == "case":
            with pytest.raises(native_error, match=diagnostic):
                challenge_bundles._bounded_case({})
        elif stage == "files":
            with pytest.raises(native_error, match=diagnostic):
                challenge_bundles._admit_files({})
        else:
            with pytest.raises(native_error, match=diagnostic):
                challenge_bundles.verify_bundle(case, PROFILE, files)


@pytest.mark.parametrize("replacement", [object(), RuntimeError])
def test_challenge_bundle_error_alias_keeps_valid_source_replay(
    monkeypatch: pytest.MonkeyPatch, replacement: object
) -> None:
    """A valid regenerated workload remains byte-exact under error rebinding."""
    case, files = _direct_bundle()
    with monkeypatch.context() as patched:
        patched.setattr(challenge_bundles, "ChallengeBundleError", replacement)
        assert (
            challenge_bundles.verify_bundle(case, PROFILE, files)
            == (case["workload_sha256"])
        )
