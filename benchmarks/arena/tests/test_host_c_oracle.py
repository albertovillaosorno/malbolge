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
#   - Independent host-C oracle replay integration and failure regressions.
# - Must-Not:
#   - Treat a canonical C oracle check as candidate compiler verification.
# - Allows:
#   - Inputs: test-local canonical challenge bundles and mocked child outcomes.
#   - Outputs: replay identity and fail-closed compiler execution assertions.
#   - Side effects: temporary repo-local native objects and subprocesses.
# - Split-When:
#   - Candidate target execution gains a separate verifier harness.
# - Merge-When:
#   - Challenge generator conformance owns bounded host replay directly.
# - Summary:
#   - Covers O0/O2 native replay, tampering, limits and child failures.
# - Description:
#   - Independently checks the generated oracle through pinned Clang.
# - Usage:
#   - `pytest benchmarks/arena/tests/test_host_c_oracle.py`.
# - Defaults:
#   - Missing compiler or failed oracle never yields accepted replay.
#

"""Host-C oracle replay tests, not Malbolge candidate certification."""

# ruff: file-ignore[import-private-name]

from __future__ import annotations

from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import time
from types import SimpleNamespace
from typing import Any
from typing import IO
from typing import cast

import pytest

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import host_c_oracle
from benchmarks.arena.tests.test_challenge_bundles import BUNDLE_ROOT
from benchmarks.arena.tests.test_challenge_bundles import NODES
from benchmarks.arena.tests.test_challenge_bundles import PREFIX
from benchmarks.arena.tests.test_challenge_bundles import PROFILE
from benchmarks.arena.tests.test_challenge_bundles import _study
from benchmarks.challenges import generate

MISSING_ROOT_DIAGNOSTIC = "requires --challenge-root"
ORACLE_FAILURE = "host-C challenge oracle"
RUN_MISMATCH_DIAGNOSTIC = "O0 execute failed"
ZOMBIE_STATE = "Z"
LINUX_PLATFORM = "linux"
NO_CANDIDATE_SCOPE = "no candidate compiler output"
TIMEOUT_FAILURE = "timeout"


def _policy() -> evidence.EvidencePolicy:
    return evidence.EvidencePolicy(
        challenge_root=BUNDLE_ROOT,
        require_host_c_challenge_oracle=True,
    )


def _case() -> dict[str, Any]:
    return {
        "family": "arithmetic-dag",
        "version": 1,
        "seed": 7,
        "difficulty": NODES,
    }


def _digest() -> str:
    case = _case()
    generated = generate.generate(
        generate.ChallengeIdentity(
            family=case["family"],
            version=case["version"],
            seed=case["seed"],
            profile=PROFILE,
            nodes=case["difficulty"],
        )
    )
    return sha256(generated.source).hexdigest()


@pytest.mark.skipif(
    not host_c_oracle._PINNED_CLANG.is_file(),
    reason="repository pinned native Clang is unavailable",
)
def test_opt_in_native_reference_replays_two_modes_on_one_matched_case(
    tmp_path: Path,
) -> None:
    """Replay real canonical source without crediting either study algorithm."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    checked = evidence.validate_links(admitted, tmp_path, policy=_policy())
    assert checked["regenerated_challenge_bundles"] == 1
    assert checked["host_c_challenge_oracles_replayed"] == 1
    assert checked["host_c_replay_modes"] == ["O0", "O2"]
    assert checked["host_c_replay_source_sha256"] == {PREFIX: _digest()}
    assert NO_CANDIDATE_SCOPE in checked["scope"]


@pytest.mark.parametrize("route", ["rebuild", "measure"])
@pytest.mark.parametrize("corruption", ["symlink", "oversized"])
def test_host_c_reference_executable_rejects_unsafe_artifact(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    corruption: str,
) -> None:
    """Child-created executable bytes require bounded, physical read admission."""
    external = tmp_path / "outside.bin"
    _ = external.write_bytes(b"not an admitted executable")

    def provide_invalid_artifact(directory: Path, mode: str) -> int:
        del mode
        destination = directory / "oracle-check"
        if corruption == "symlink":
            destination.symlink_to(external)
        else:
            with destination.open("wb") as stream:
                _ = stream.truncate(host_c_oracle.CHILD_FILE_BYTES + 1)
        return 1024

    monkeypatch.setattr(host_c_oracle, "_replay_mode", provide_invalid_artifact)
    identity = generate.ChallengeIdentity(
        family=_case()["family"],
        version=_case()["version"],
        seed=_case()["seed"],
        profile=PROFILE,
        nodes=NODES,
    )
    if route == "rebuild":
        with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
            _ = host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
            _ = host_c_oracle.measure_reference(identity, "-O0")


class _HostileEvidenceBytes(bytes):
    """A forged reader payload may override native byte admission methods."""

    def endswith(self, *_args: object, **_kwargs: object) -> bool:
        raise AssertionError("untrusted evidence endswith executed")

    def __eq__(self, _other: object) -> bool:
        raise AssertionError("untrusted evidence equality executed")


@pytest.mark.parametrize("route", ["rss", "executable"])
@pytest.mark.parametrize(
    "receipt",
    [None, "1\n", bytearray(b"1\n"), True, _HostileEvidenceBytes(b"1\n")],
    ids=["missing", "text", "bytearray", "boolean", "bytes-subclass"],
)
def test_host_c_reference_reader_requires_native_bytes_before_use(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    receipt: object,
) -> None:
    """A substituted reader must not turn forged raw content into evidence."""

    def substituted_reader(_root: Path, _relative: str, *, limit: int) -> bytes:
        assert limit in (
            host_c_oracle.RSS_REPORT_MAX_BYTES,
            host_c_oracle.CHILD_FILE_BYTES,
        )
        return cast("bytes", receipt)

    monkeypatch.setattr(evidence, "read_bounded_regular", substituted_reader)
    if route == "rss":
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"(RSS|executable)"
        ):
            _ = host_c_oracle._read_stage_rss(tmp_path / "rss.txt")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"(RSS|executable)"
        ):
            _ = host_c_oracle._read_reference_executable(tmp_path)


@pytest.mark.parametrize("route", ["rss", "executable"])
def test_host_c_reference_reader_rechecks_substituted_byte_budget(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    route: str,
) -> None:
    """An oversized dependency receipt cannot bypass read admission limits."""
    limit = (
        host_c_oracle.RSS_REPORT_MAX_BYTES
        if route == "rss"
        else host_c_oracle.CHILD_FILE_BYTES
    )
    forged = b"1" * (limit + 1)
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: forged
    )
    if route == "rss":
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"(RSS|executable)"
        ):
            _ = host_c_oracle._read_stage_rss(tmp_path / "rss.txt")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"(RSS|executable)"
        ):
            _ = host_c_oracle._read_reference_executable(tmp_path)


def test_host_c_reference_reader_requires_nonempty_binary_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A fake zero-byte executable is not a compiled artifact."""
    monkeypatch.setattr(
        evidence, "read_bounded_regular", lambda *_args, **_kwargs: b""
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
        _ = host_c_oracle._read_reference_executable(tmp_path)


def test_host_c_reference_executable_returns_exact_bounded_bytes(
    tmp_path: Path,
) -> None:
    """A physical compiled artifact keeps exact binary bytes including NUL."""
    binary = b"\x00\xffEXE\x7f"
    _ = (tmp_path / "oracle-check").write_bytes(binary)
    assert host_c_oracle._read_reference_executable(tmp_path) == binary


@pytest.mark.parametrize("bad_kind", ["absent", "directory", "empty"])
def test_host_c_reference_executable_requires_nonempty_regular_path(
    tmp_path: Path,
    bad_kind: str,
) -> None:
    """A path missing executable bytes cannot be reported as a benchmark."""
    destination = tmp_path / "oracle-check"
    if bad_kind == "directory":
        destination.mkdir()
    elif bad_kind == "empty":
        _ = destination.write_bytes(b"")
    with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
        _ = host_c_oracle._read_reference_executable(tmp_path)


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="POSIX FIFO fixture")
def test_host_c_reference_executable_rejects_fifo_without_blocking(
    tmp_path: Path,
) -> None:
    """No writer is needed to reject a replaced executable pipe."""
    fifo = tmp_path / "oracle-check"
    mkfifo = getattr(os, "mkfifo", None)
    assert callable(mkfifo)
    mkfifo(fifo)
    with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
        _ = host_c_oracle._read_reference_executable(tmp_path)


def test_host_c_reference_executable_rejects_equal_byte_inode_swap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even same-content replacement cannot bypass inode-bound evidence."""
    target = tmp_path / "oracle-check"
    _ = target.write_bytes(b"identical compiled output")
    replacement = tmp_path / "replacement"
    _ = replacement.write_bytes(target.read_bytes())
    original_open = evidence.os.open

    def replacing_open(path: str | os.PathLike[str], flags: int) -> int:
        if Path(path) == target:
            _ = replacement.replace(target)
        return original_open(path, flags)

    monkeypatch.setattr(evidence.os, "open", replacing_open)
    with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
        _ = host_c_oracle._read_reference_executable(tmp_path)


def test_host_c_reference_executable_rejects_inplace_rewrite_during_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A same-inode post-read mutation cannot enter retained reference bytes."""
    target = tmp_path / "oracle-check"
    _ = target.write_bytes(b"original-data")
    original_read = evidence._read_complete

    def rewriting_read(stream: IO[bytes], *, size: int, relative: str) -> bytes:
        data = original_read(stream, size=size, relative=relative)
        _ = target.write_bytes(b"changed!-data")
        return data

    monkeypatch.setattr(evidence, "_read_complete", rewriting_read)
    with pytest.raises(host_c_oracle.HostOracleError, match="executable"):
        _ = host_c_oracle._read_reference_executable(tmp_path)


@pytest.mark.parametrize(
    "fault", [OSError, ValueError, RuntimeError, TypeError, AttributeError]
)
def test_host_c_reference_executable_preserves_admission_failure_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """Unexpected reader faults remain typed with their original evidence."""

    def broken_reader(root: Path, relative: str, *, limit: int) -> bytes:
        del root, relative, limit
        raise fault("injected reference read failure")

    monkeypatch.setattr(evidence, "read_bounded_regular", broken_reader)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="executable"
    ) as error:
        _ = host_c_oracle._read_reference_executable(tmp_path)
    assert type(error.value.__cause__) is fault


def test_host_c_replay_requires_canonical_bundle_preflight(
    tmp_path: Path,
) -> None:
    """Opt in without a challenge-root input fails before launching Clang."""
    document = _study(tmp_path)
    admitted = analyze.parse_document(json.dumps(document))
    with pytest.raises(evidence.EvidenceError, match=MISSING_ROOT_DIAGNOSTIC):
        evidence.validate_links(
            admitted,
            tmp_path,
            policy=evidence.EvidencePolicy(
                require_host_c_challenge_oracle=True
            ),
        )


class _SpoofedDigest(str):
    """Untrusted hash objects may forge both directions of comparison."""

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __ne__(self, other: object) -> bool:
        del other
        return False


class _SpoofedMode(str):
    """Optimization-mode membership must not call foreign equality hooks."""

    def __eq__(self, other: object) -> bool:
        del other
        return True


def test_direct_host_oracle_rejects_spoofed_digest_before_execution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A fake source digest must not reach either native compiler stage."""

    def forbidden(*args: object, **kwargs: object) -> int:
        del args, kwargs
        message = "host-C compiler stage reached for forged digest"
        raise AssertionError(message)

    monkeypatch.setattr(host_c_oracle, "_replay_mode", forbidden)
    with pytest.raises(host_c_oracle.HostOracleError, match="source"):
        _ = host_c_oracle.replay_one(_case(), PROFILE, _SpoofedDigest("f" * 64))


@pytest.mark.parametrize("method", ["measure_reference", "rebuild_reference"])
def test_direct_host_oracle_rejects_spoofed_mode_before_execution(
    monkeypatch: pytest.MonkeyPatch,
    method: str,
) -> None:
    """Foreign mode equality cannot approve an unregistered Clang option."""

    def forbidden(*args: object, **kwargs: object) -> int:
        del args, kwargs
        message = "host-C compiler stage reached for forged mode"
        raise AssertionError(message)

    monkeypatch.setattr(host_c_oracle, "_replay_mode", forbidden)
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    action = (
        host_c_oracle.measure_reference
        if method == "measure_reference"
        else host_c_oracle.rebuild_reference
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="mode"):
        _ = action(identity, _SpoofedMode("-Wl,--fatal-warnings"))


class _HostileIdentityField:
    """Formatting foreign dataclass fields can execute arbitrary callbacks."""

    def __str__(self) -> str:
        message = "caller-owned host-C identity formatter executed"
        raise AssertionError(message)


@pytest.mark.parametrize("field", ["family", "version"])
def test_host_c_reference_rejects_hostile_identity_fields_before_generation(
    field: str,
) -> None:
    """Even nominally frozen identity records must have native field types."""
    values: dict[str, object] = {
        "family": "arithmetic-dag",
        "version": 1,
        "seed": 7,
        "profile": PROFILE,
        "nodes": NODES,
    }
    values[field] = _HostileIdentityField()
    identity = generate.ChallengeIdentity(
        family=cast("str", values["family"]),
        version=cast("int", values["version"]),
        seed=7,
        profile=PROFILE,
        nodes=NODES,
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="identity"):
        _ = host_c_oracle._reference_source(identity, "-O0")


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
@pytest.mark.parametrize("root_kind", ["symlink", "missing", "regular-file"])
def test_host_c_oracle_refuses_nonphysical_scratch_root_before_execution(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    operation: str,
    root_kind: str,
) -> None:
    """Native oracle work requires an existing nonredirected local .temp."""
    outside = tmp_path / "external"
    outside.mkdir()
    linked = tmp_path / "invalid-root"
    if root_kind == "symlink":
        linked.symlink_to(outside, target_is_directory=True)
    elif root_kind == "regular-file":
        linked.write_bytes(b"not a directory")

    def forbidden_workspace(*args: object, **kwargs: object) -> None:
        _ = (args, kwargs)
        pytest.fail("redirected host-C scratch root reached child setup")

    monkeypatch.setattr(host_c_oracle, "_TEMP", linked)
    monkeypatch.setattr(
        host_c_oracle.tempfile, "TemporaryDirectory", forbidden_workspace
    )
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(host_c_oracle.HostOracleError, match="physical"):
            _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(host_c_oracle.HostOracleError, match="physical"):
            _ = host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="physical"):
            _ = host_c_oracle.measure_reference(identity, "-O0")
    assert list(outside.iterdir()) == []


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
@pytest.mark.parametrize("source", ["compiler", "scratch"])
@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_host_oracle_host_preflight_faults_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    source: str,
    failure_type: type[Exception],
) -> None:
    """Host stat failures cannot launch a native oracle before preflight."""
    compiler = host_c_oracle._PINNED_CLANG
    scratch = host_c_oracle._TEMP
    original_is_file = Path.is_file
    original_lstat = Path.lstat

    def fail_compiler(path: Path) -> bool:
        if path == compiler:
            raise failure_type("injected compiler inspection failure")
        return original_is_file(path)

    def fail_scratch(path: Path) -> os.stat_result:
        if path == scratch:
            raise failure_type("injected workspace inspection failure")
        return original_lstat(path)

    def forbidden_workspace(*args: object, **kwargs: object) -> None:
        _ = (args, kwargs)
        pytest.fail(
            "host oracle reached native workspace after failed preflight"
        )

    if source == "compiler":
        monkeypatch.setattr(Path, "is_file", fail_compiler)
    else:
        monkeypatch.setattr(Path, "lstat", fail_scratch)
    monkeypatch.setattr(
        host_c_oracle.tempfile, "TemporaryDirectory", forbidden_workspace
    )
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="unavailable"
        ) as caught:
            _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="unavailable"
        ) as caught:
            _ = host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="unavailable"
        ) as caught:
            _ = host_c_oracle.measure_reference(identity, "-O0")
    assert isinstance(caught.value.__cause__, failure_type)


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
@pytest.mark.parametrize("filename", ["program.c", "oracle-harness.c"])
@pytest.mark.parametrize("invalid_count", [None, True, False, -1, 0, "extra"])
def test_host_oracle_never_executes_after_nonexact_source_write(
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    filename: str,
    invalid_count: object,
) -> None:
    """A short or fabricated write count cannot certify canonical C bytes."""
    original_write = Path.write_bytes
    native_calls: list[str] = []

    def report_incomplete(path: Path, payload: bytes) -> int:
        written = original_write(path, payload)
        if path.name == filename:
            return cast(
                "int",
                len(payload) + 1 if invalid_count == "extra" else invalid_count,
            )
        return written

    def pretend_native(_directory: Path, mode: str) -> int:
        native_calls.append(mode)
        return 1024

    monkeypatch.setattr(Path, "write_bytes", report_incomplete)
    monkeypatch.setattr(host_c_oracle, "_replay_mode", pretend_native)
    monkeypatch.setattr(
        host_c_oracle,
        "_read_reference_executable",
        lambda _dir: b"synthetic-artifact",
    )
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(host_c_oracle.HostOracleError, match="source write"):
            _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(host_c_oracle.HostOracleError, match="source write"):
            _ = host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="source write"):
            _ = host_c_oracle.measure_reference(identity, "-O0")
    assert not native_calls


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
@pytest.mark.parametrize("fault", ["setup", "source-write"])
def test_direct_host_oracle_workspace_faults_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    fault: str,
) -> None:
    """Storage failure never escapes the host-C oracle's typed error boundary."""
    error = OSError("simulated host-C workspace I/O failure")

    def fail(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise error

    if fault == "setup":
        monkeypatch.setattr(host_c_oracle.tempfile, "TemporaryDirectory", fail)
    else:
        monkeypatch.setattr(Path, "write_bytes", fail)
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            _ = host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            _ = host_c_oracle.measure_reference(identity, "-O0")
    assert caught.value.__cause__ is error


@pytest.mark.parametrize(
    "bad_case",
    [
        None,
        {},
        {"difficulty": None},
        {"difficulty": False},
        {"difficulty": "8"},
        {"difficulty": 0},
        {"family": []},
    ],
    ids=["none", "empty", "none-nodes", "bool", "text", "zero", "family-list"],
)
def test_direct_host_oracle_rejects_invalid_case_before_native_execution(
    bad_case: object,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Malformed direct inputs cannot trigger Clang or leak host exceptions."""
    called = False

    def forbidden(*args: object, **kwargs: object) -> int:
        nonlocal called
        del args, kwargs
        called = True
        return 0

    monkeypatch.setattr(host_c_oracle, "_replay_mode", forbidden)
    case = _case()
    if isinstance(bad_case, dict) and bad_case:
        case.update(cast("dict[str, Any]", bad_case))
    else:
        case = cast("dict[str, Any]", bad_case)
    with pytest.raises(host_c_oracle.HostOracleError, match=r"identity|nodes"):
        host_c_oracle.replay_one(case, PROFILE, _digest())
    assert not called


@pytest.mark.parametrize("rebuild", [True, False], ids=["rebuild", "measure"])
@pytest.mark.parametrize("bad_nodes", [None, False, "8"])
def test_host_c_reference_rejects_invalid_identity_before_native_execution(
    *,
    rebuild: bool,
    bad_nodes: object,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Bad reference identities must fail at their bounded admission gate."""
    called = False

    def forbidden(*args: object, **kwargs: object) -> int:
        nonlocal called
        del args, kwargs
        called = True
        return 0

    monkeypatch.setattr(host_c_oracle, "_replay_mode", forbidden)
    identity = generate.ChallengeIdentity(
        family="arithmetic-dag",
        version=1,
        seed=7,
        profile=PROFILE,
        nodes=cast("int", bad_nodes),
    )
    action = (
        host_c_oracle.rebuild_reference
        if rebuild
        else host_c_oracle.measure_reference
    )
    with pytest.raises(host_c_oracle.HostOracleError, match=r"identity|nodes"):
        _ = action(identity, "-O0")
    assert not called


class _HostileGeneratorFailure(generate.ChallengeError):
    """Foreign exception diagnostics must never be formatted by replay."""

    def __str__(self) -> str:
        raise AssertionError("hostile challenge error formatting invoked")


class _ForgedCanonicalBytes(bytes):
    """A foreign byte subclass could spoof canonical value equality."""

    def __eq__(self, _other: object) -> bool:
        return True

    def __ne__(self, _other: object) -> bool:
        return False


@pytest.mark.parametrize("route", ["replay", "reference"])
@pytest.mark.parametrize(
    "fault_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_host_c_canonical_generation_host_faults_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    fault_type: type[Exception],
) -> None:
    """Unavailable canonical generation never reaches native compilation."""
    original_digest = _digest()
    fault = fault_type("injected generator host failure")

    def fail_generate(_identity: generate.ChallengeIdentity) -> None:
        raise fault

    monkeypatch.setattr(generate, "generate", fail_generate)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="regenerat"
        ) as caught:
            host_c_oracle._canonical_payload(_case(), PROFILE, original_digest)
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="regenerat"
        ) as caught:
            host_c_oracle._reference_source(
                generate.ChallengeIdentity(
                    "arithmetic-dag", 1, 7, PROFILE, NODES
                ),
                "-O0",
            )
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("route", ["replay", "reference"])
def test_host_c_canonical_generation_does_not_format_hostile_errors(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
) -> None:
    """A generator's unsafe exception formatter cannot replace typed errors."""
    original_digest = _digest()
    fault = _HostileGeneratorFailure("injected generator failure")

    def fail_generate(_identity: generate.ChallengeIdentity) -> None:
        raise fault

    monkeypatch.setattr(generate, "generate", fail_generate)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="regenerat"
        ) as caught:
            host_c_oracle._canonical_payload(_case(), PROFILE, original_digest)
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="regenerat"
        ) as caught:
            host_c_oracle._reference_source(
                generate.ChallengeIdentity(
                    "arithmetic-dag", 1, 7, PROFILE, NODES
                ),
                "-O0",
            )
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("route", ["replay", "reference"])
@pytest.mark.parametrize("field", ["source", "oracle", "manifest"])
def test_host_c_canonical_generation_rejects_foreign_byte_subclass(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    field: str,
) -> None:
    """Only exact generated native bytes can supply executable C evidence."""
    original_digest = _digest()
    original = generate.generate(
        generate.ChallengeIdentity("arithmetic-dag", 1, 7, PROFILE, NODES)
    )
    payload = {
        "source": original.source,
        "oracle": original.oracle,
        "manifest": original.manifest,
    }
    payload[field] = _ForgedCanonicalBytes(b"forged")
    forged = generate.GeneratedChallenge(**payload)
    monkeypatch.setattr(generate, "generate", lambda _identity: forged)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(host_c_oracle.HostOracleError, match="payload"):
            host_c_oracle._canonical_payload(_case(), PROFILE, original_digest)
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="payload"):
            host_c_oracle._reference_source(
                generate.ChallengeIdentity(
                    "arithmetic-dag", 1, 7, PROFILE, NODES
                ),
                "-O0",
            )


@pytest.mark.parametrize("route", ["replay", "reference"])
@pytest.mark.parametrize(
    "result", [None, object(), (b"source", b"oracle", b"manifest")]
)
def test_host_c_canonical_generation_rejects_malformed_result(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    result: object,
) -> None:
    """Canonical generator result shape must be exact before execution."""
    original_digest = _digest()
    monkeypatch.setattr(generate, "generate", lambda _identity: result)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(host_c_oracle.HostOracleError, match="payload"):
            host_c_oracle._canonical_payload(_case(), PROFILE, original_digest)
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="payload"):
            host_c_oracle._reference_source(
                generate.ChallengeIdentity(
                    "arithmetic-dag", 1, 7, PROFILE, NODES
                ),
                "-O0",
            )


@pytest.mark.parametrize("route", ["replay", "reference"])
@pytest.mark.parametrize("missing", ["source", "oracle", "manifest"])
def test_host_c_rejects_incomplete_native_generator_result(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    missing: str,
) -> None:
    """An incompletely initialized native result fails through typed replay."""
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    original = generate.generate(identity)
    partial = object.__new__(generate.GeneratedChallenge)
    for field in ("source", "oracle", "manifest"):
        if field != missing:
            object.__setattr__(partial, field, getattr(original, field))
    expected_digest = sha256(original.source).hexdigest()
    monkeypatch.setattr(generate, "generate", lambda _identity: partial)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*payload"
        ) as caught:
            host_c_oracle._canonical_payload(_case(), PROFILE, expected_digest)
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*payload"
        ) as caught:
            host_c_oracle._reference_source(identity, "-O0")
    assert type(caught.value.__cause__) is AttributeError


@pytest.mark.parametrize("route", ["replay", "reference"])
def test_host_c_rejects_substituted_native_generator_source(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
) -> None:
    """A replaced generator cannot establish its own canonical C bytes."""
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    original = generate.generate(identity)
    fake_source = original.source + b"\n/* invented source */\n"
    forged = generate.GeneratedChallenge(
        source=fake_source, oracle=original.oracle, manifest=original.manifest
    )
    monkeypatch.setattr(generate, "generate", lambda _identity: forged)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*provider"
        ):
            host_c_oracle._canonical_payload(
                _case(), PROFILE, sha256(fake_source).hexdigest()
            )
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*provider"
        ):
            host_c_oracle._reference_source(identity, "-O0")


@pytest.mark.parametrize("route", ["replay", "reference"])
def test_host_c_rejects_rebound_generator_result_type(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
) -> None:
    """A mutable result-class alias cannot certify fabricated native C."""
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    original = generate.generate(identity)
    fake_source = original.source + b"\n/* result alias changed */\n"

    class ForgedResult:
        def __init__(
            self, *, source: bytes, oracle: bytes, manifest: bytes
        ) -> None:
            del source
            self.source = fake_source
            self.oracle = oracle
            self.manifest = manifest

    monkeypatch.setattr(generate, "GeneratedChallenge", ForgedResult)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*payload"
        ):
            host_c_oracle._canonical_payload(
                _case(), PROFILE, sha256(fake_source).hexdigest()
            )
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"generator.*payload"
        ):
            host_c_oracle._reference_source(identity, "-O0")


class _ForgedHostDigest(str):
    """A substituted digest subclass can lie about source hash equality."""

    def __eq__(self, other: object) -> bool:
        del other
        return True

    def __ne__(self, other: object) -> bool:
        del other
        return False


@pytest.mark.parametrize(
    "forged",
    [None, 0, b"digest", "a" * 64, _ForgedHostDigest("forged")],
    ids=["null", "integer", "bytes", "wrong-hash", "equality-spoof"],
)
def test_host_c_canonical_replay_requires_native_source_hash_receipt(
    monkeypatch: pytest.MonkeyPatch,
    forged: object,
) -> None:
    """A substituted digest must never authorize host-C compilation."""
    expected = _digest()

    class Digest:
        def hexdigest(self) -> object:
            return forged

    monkeypatch.setattr(host_c_oracle, "sha256", lambda _source: Digest())
    with pytest.raises(host_c_oracle.HostOracleError, match="source.*identity"):
        host_c_oracle._canonical_payload(_case(), PROFILE, expected)


def test_host_c_replay_rejects_fabricated_equal_source_hash_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A fake native digest matching a false claim cannot authorize replay."""
    false_digest = "0" * 64
    assert _digest() != false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    monkeypatch.setattr(host_c_oracle, "sha256", lambda _source: ForgedHash())
    with pytest.raises(host_c_oracle.HostOracleError, match="source.*identity"):
        host_c_oracle._canonical_payload(_case(), PROFILE, false_digest)


def test_host_c_oracle_rejects_jointly_substituted_sha256_providers(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """One forged digest provider cannot certify canonical challenge source."""
    false_digest = "0" * 64
    assert _digest() != false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    def forged_hash(_source: bytes) -> ForgedHash:
        return ForgedHash()

    monkeypatch.setattr(host_c_oracle, "sha256", forged_hash)
    monkeypatch.setattr(
        host_c_oracle,
        "hashlib",
        SimpleNamespace(sha256=forged_hash, new=host_c_oracle.hashlib.new),
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="source.*identity"):
        host_c_oracle._canonical_payload(_case(), PROFILE, false_digest)


def test_host_c_oracle_rejects_jointly_forged_hash_constructors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Two fake hash providers cannot admit a changed C challenge identity."""
    false_digest = "0" * 64
    assert _digest() != false_digest

    class ForgedHash:
        def hexdigest(self) -> str:
            return false_digest

    monkeypatch.setattr(host_c_oracle, "sha256", lambda _raw: ForgedHash())
    monkeypatch.setattr(
        host_c_oracle,
        "hashlib",
        SimpleNamespace(new=lambda _algorithm, _raw: ForgedHash()),
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="source.*identity"):
        host_c_oracle._canonical_payload(_case(), PROFILE, false_digest)


def test_host_c_forged_source_hash_never_enters_native_workspace(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A spoofed hash cannot launch compilation, even on direct replay entry."""
    expected = _digest()
    entered = False

    class Digest:
        def hexdigest(self) -> str:
            return cast("str", _ForgedHostDigest("untrusted"))

    def forbidden_workspace(_prefix: str) -> None:
        nonlocal entered
        entered = True
        message = "forged SHA-256 reached host compiler workspace"
        raise AssertionError(message)

    monkeypatch.setattr(host_c_oracle, "sha256", lambda _source: Digest())
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    monkeypatch.setattr(host_c_oracle, "_native_workspace", forbidden_workspace)
    with pytest.raises(host_c_oracle.HostOracleError, match="source.*identity"):
        host_c_oracle.replay_one(_case(), PROFILE, expected)
    assert not entered


@pytest.mark.parametrize("stage", ["construct", "hexdigest"])
def test_host_c_canonical_replay_hash_faults_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    stage: str,
) -> None:
    """Opaque digest failures retain their cause without foreign formatting."""
    expected = _digest()
    fault = _HostileGeneratorFailure("opaque SHA-256 dependency error")

    class Digest:
        def hexdigest(self) -> str:
            raise fault

    def forge_hash(_source: bytes) -> Digest:
        if stage == "construct":
            raise fault
        return Digest()

    monkeypatch.setattr(host_c_oracle, "sha256", forge_hash)
    with pytest.raises(
        host_c_oracle.HostOracleError, match=r"source.*hash"
    ) as caught:
        host_c_oracle._canonical_payload(_case(), PROFILE, expected)
    assert caught.value.__cause__ is fault


def test_host_c_replay_rejects_noncanonical_source_digest() -> None:
    """No unadmitted candidate C source may run through this bounded gate."""
    with pytest.raises(host_c_oracle.HostOracleError, match="source"):
        host_c_oracle.replay_one(_case(), PROFILE, "f" * 64)


@pytest.mark.parametrize("route", ["replay", "reference"])
@pytest.mark.parametrize(
    ("nodes", "substitute", "rejected"),
    [(513, 513, True), (4, 1, False)],
    ids=["widened-nodes", "reduced-nodes"],
)
def test_host_c_source_node_cap_survives_public_alias_mutation(
    monkeypatch: pytest.MonkeyPatch,
    route: str,
    nodes: int,
    substitute: int,
    rejected: bool,
) -> None:
    """Both direct replay and reference builds retain the 512-node source cap."""
    native_case = _case()
    native_identity = generate.ChallengeIdentity(
        family=native_case["family"],
        version=native_case["version"],
        seed=native_case["seed"],
        profile=PROFILE,
        nodes=native_case["difficulty"],
    )
    generated = generate.generate(native_identity)
    digest = sha256(generated.source).hexdigest()
    requested = generate.ChallengeIdentity(
        family=native_identity.family,
        version=native_identity.version,
        seed=native_identity.seed,
        profile=PROFILE,
        nodes=nodes,
    )
    called = 0

    def regenerate(
        _identity: generate.ChallengeIdentity, *, scope: str
    ) -> generate.GeneratedChallenge:
        nonlocal called
        assert scope in ("challenge", "reference")
        called += 1
        return generated

    monkeypatch.setattr(host_c_oracle, "MAX_REPLAY_NODES", substitute)
    monkeypatch.setattr(host_c_oracle, "_generate_canonical", regenerate)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if route == "replay":
        native_case["difficulty"] = nodes
        run = lambda: host_c_oracle._canonical_payload(
            native_case, PROFILE, digest
        )
    else:
        run = lambda: host_c_oracle._reference_source(requested, "-O0")
    if rejected:
        with pytest.raises(host_c_oracle.HostOracleError, match="512-node"):
            run()
        assert called == 0
    else:
        assert run() is generated
        assert called == 1


@pytest.mark.parametrize(
    "substituted_modes",
    [(), ("-O0",), ("-O2", "-O0"), ("-O0", "-O0")],
    ids=["empty", "omit-O2", "reverse", "duplicate-O0"],
)
def test_host_c_direct_replay_always_runs_both_source_modes(
    monkeypatch: pytest.MonkeyPatch, substituted_modes: tuple[str, ...]
) -> None:
    """No mutable public mode list can report replay without both O0 and O2."""
    native_calls: list[str] = []

    def capture_mode(_directory: Path, mode: str) -> int:
        native_calls.append(mode)
        return 1024

    monkeypatch.setattr(host_c_oracle, "OPTIMIZATION_MODES", substituted_modes)
    monkeypatch.setattr(host_c_oracle, "_replay_mode", capture_mode)
    assert host_c_oracle.replay_one(_case(), PROFILE, _digest()) == _digest()
    assert native_calls == ["-O0", "-O2"]


@pytest.mark.parametrize(
    ("substituted_modes", "requested_mode", "rejected"),
    [((), "-O0", False), (("-O9",), "-O9", True)],
    ids=["missing-source-mode", "foreign-mode"],
)
def test_host_c_reference_mode_admission_preserves_source_policy(
    monkeypatch: pytest.MonkeyPatch,
    substituted_modes: tuple[str, ...],
    requested_mode: str,
    rejected: bool,
) -> None:
    """Reference builds admit only the two original compiler modes."""
    case = _case()
    identity = generate.ChallengeIdentity(
        family=case["family"],
        version=case["version"],
        seed=case["seed"],
        profile=PROFILE,
        nodes=case["difficulty"],
    )
    generated = generate.generate(identity)
    invoked = False

    def regeneration(
        _identity: generate.ChallengeIdentity, *, scope: str
    ) -> generate.GeneratedChallenge:
        nonlocal invoked
        assert scope == "reference"
        invoked = True
        return generated

    monkeypatch.setattr(host_c_oracle, "OPTIMIZATION_MODES", substituted_modes)
    monkeypatch.setattr(host_c_oracle, "_generate_canonical", regeneration)
    monkeypatch.setattr(
        host_c_oracle, "_require_local_scratch_root", lambda: None
    )
    if rejected:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="optimization mode"
        ):
            host_c_oracle._reference_source(identity, requested_mode)
        assert not invoked
    else:
        assert (
            host_c_oracle._reference_source(identity, requested_mode)
            is generated
        )
        assert invoked


def test_host_c_replay_rejects_large_difficulty_before_execution() -> None:
    """Host execution has a smaller bounded node count than source replay."""
    case = _case()
    case["difficulty"] = host_c_oracle.MAX_REPLAY_NODES + 1
    with pytest.raises(host_c_oracle.HostOracleError, match="512-node"):
        host_c_oracle.replay_one(case, PROFILE, _digest())


@pytest.mark.parametrize("failure", ["compile", "link", "execute", "timeout"])
def test_host_c_child_failure_never_becomes_oracle_acceptance(
    monkeypatch: pytest.MonkeyPatch,
    failure: str,
) -> None:
    """Compile, link, run and deadline failures all fail closed."""
    real_run = host_c_oracle._run
    triggered = False

    def inject_failure(command: list[str], cwd: Path, label: str) -> None:
        nonlocal triggered
        if not triggered and (failure in label or failure == TIMEOUT_FAILURE):
            triggered = True
            if failure == TIMEOUT_FAILURE:
                message = "host-C challenge oracle timed out"
                raise host_c_oracle.HostOracleError(message)
            message = f"host-C challenge oracle {label} failed"
            raise host_c_oracle.HostOracleError(message)
        real_run(command, cwd, label)

    monkeypatch.setattr(host_c_oracle, "_run", inject_failure)
    with pytest.raises(host_c_oracle.HostOracleError, match=ORACLE_FAILURE):
        host_c_oracle.replay_one(_case(), PROFILE, _digest())
    assert triggered


def test_child_timeout_is_reported_as_replay_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A sleeping Linux child exceeds its deadline and is reaped."""
    monkeypatch.setattr(
        host_c_oracle, "_SOURCE_SUBPROCESS_TIMEOUT_SECONDS", 0.2
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="timed out"):
        host_c_oracle._run(
            [sys.executable, "-c", "import time; time.sleep(4)"],
            tmp_path,
            "O0 compile",
        )


@pytest.mark.parametrize(
    ("communicated", "waited", "final"),
    [
        (None, 0, 0),
        (False, 0, 0),
        (0, False, 0),
        (0, None, 0),
        (0, 5, 5),
        (0, 0, 5),
        (5, 0, 0),
    ],
)
def test_host_child_requires_consistent_native_exit_receipts(
    monkeypatch: pytest.MonkeyPatch,
    communicated: object,
    waited: object,
    final: object,
) -> None:
    """Neither forged success nor mismatched wait receipts can admit replay."""
    events: list[str] = []

    class ChildProbe:
        returncode: object = None

        def communicate(self, *, timeout: int) -> tuple[None, None]:
            assert timeout == host_c_oracle.SUBPROCESS_TIMEOUT_SECONDS
            events.append("communicate")
            self.returncode = communicated
            return (None, None)

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            self.returncode = final
            return cast("int", waited)

    monkeypatch.setattr(
        host_c_oracle,
        "_kill_child_group",
        lambda _child: events.append("group"),
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="exit receipt"):
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert events == ["communicate", "group", "wait"]


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_host_child_wait_host_faults_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Failed direct child reaping cannot claim a verified host-C stage."""
    fault = failure_type("synthetic wait failure")

    class ChildProbe:
        returncode = 0

        def communicate(self, *, timeout: int) -> tuple[None, None]:
            assert timeout == host_c_oracle.SUBPROCESS_TIMEOUT_SECONDS
            return (None, None)

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            raise fault

    monkeypatch.setattr(host_c_oracle, "_kill_child_group", lambda _child: None)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert caught.value.__cause__ is fault


class _ForeignHostPid(int):
    """A nonnative integer can choose a different process-group target."""

    def __neg__(self) -> int:
        return 0


@pytest.mark.parametrize(
    "invalid_pid",
    [None, False, True, 0, -1, -123, 1.5, "123", _ForeignHostPid(123)],
    ids=[
        "missing",
        "false",
        "true",
        "zero",
        "negative",
        "foreign-group",
        "float",
        "text",
        "integer-subclass",
    ],
)
def test_host_group_cleanup_rejects_invalid_pid_before_signaling(
    monkeypatch: pytest.MonkeyPatch,
    invalid_pid: object,
) -> None:
    """Unadmitted PIDs cannot target caller or unrelated process groups."""
    events: list[str] = []

    class ChildProbe:
        pid = invalid_pid
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    def forbidden_signal(_pid: int, _signal: int) -> None:
        events.append("unsafe-signal")

    monkeypatch.setattr(host_c_oracle.os, "kill", forbidden_signal)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert isinstance(error.value.__cause__, host_c_oracle.HostOracleError)
    assert "PID" in str(error.value.__cause__)
    assert events == ["poll", "kill", "wait"]


def test_host_group_cleanup_rejects_caller_process_group_before_signaling(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An apparently positive child PID cannot kill the caller's group."""
    events: list[str] = []
    # The cross-platform pyright profile omits this POSIX-only os member.
    own_group = getattr(os, "getpgid")(0)  # ruff: ignore[get-attr-with-constant]

    class ChildProbe:
        pid = own_group
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    def forbidden_signal(_pid: int, _signal: int) -> None:
        events.append("unsafe-signal")

    monkeypatch.setattr(host_c_oracle.os, "kill", forbidden_signal)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert isinstance(error.value.__cause__, host_c_oracle.HostOracleError)
    assert "caller process group" in str(error.value.__cause__)
    assert events == ["poll", "kill", "wait"]


@pytest.mark.parametrize(
    "caller_group_receipt",
    [None, False, True, 0, -1, "123", _ForeignHostPid(123)],
    ids=["none", "false", "true", "zero", "negative", "text", "subclass"],
)
def test_host_group_cleanup_rejects_forged_caller_group_receipt(
    monkeypatch: pytest.MonkeyPatch,
    caller_group_receipt: object,
) -> None:
    """Untrusted caller-group identities cannot authorize any process signal."""
    events: list[str] = []

    class ChildProbe:
        pid = 12345
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    monkeypatch.setattr(
        host_c_oracle.os, "getpgid", lambda _pid: caller_group_receipt
    )
    monkeypatch.setattr(
        host_c_oracle.os,
        "kill",
        lambda _pid, _signal: events.append("unsafe-signal"),
    )
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert isinstance(error.value.__cause__, host_c_oracle.HostOracleError)
    assert "caller group identity" in str(error.value.__cause__)
    assert events == ["poll", "kill", "wait"]


def test_host_group_lookup_subclass_cannot_claim_absent_group(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged ESRCH cannot suppress direct-child fallback or cleanup error."""
    events: list[str] = []

    class ForeignMissingGroup(ProcessLookupError):
        def __str__(self) -> str:
            raise AssertionError("foreign process lookup formatter executed")

    fault = ForeignMissingGroup("injected lookup failure")

    def forged_missing_group(_pid: int, _signal: int) -> None:
        events.append("signal")
        raise fault

    class ChildProbe:
        pid = 12345
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    monkeypatch.setattr(host_c_oracle.os, "kill", forged_missing_group)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert error.value.__cause__ is fault
    assert events == ["signal", "poll", "kill", "wait"]


@pytest.mark.parametrize(
    "poll_receipt", [False, True, 0.0, "exited", b"exited"]
)
def test_host_group_signal_failure_rejects_forged_poll_before_direct_kill(
    monkeypatch: pytest.MonkeyPatch,
    poll_receipt: object,
) -> None:
    """Invalid poll receipts must not suppress the best-effort direct kill."""
    events: list[str] = []
    fault = PermissionError("simulated group kill refusal")

    def failed_group_signal(_child: object) -> None:
        events.append("group")
        raise fault

    class ChildProbe:
        returncode = 0

        def poll(self) -> object:
            events.append("poll")
            return poll_receipt

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    monkeypatch.setattr(host_c_oracle, "_kill_child_group", failed_group_signal)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as caught:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert caught.value.__cause__ is fault
    assert events == ["group", "poll", "kill", "wait"]


def test_host_group_signal_failure_respects_native_exited_poll(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A real exited status does not trigger a redundant direct-child kill."""
    events: list[str] = []
    fault = PermissionError("simulated group kill refusal")

    def refused_group_signal(_child: object) -> None:
        events.append("group")
        raise fault

    class ChildProbe:
        returncode = 0

        def poll(self) -> int:
            events.append("poll")
            return 0

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    monkeypatch.setattr(
        host_c_oracle, "_kill_child_group", refused_group_signal
    )
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as caught:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert caught.value.__cause__ is fault
    assert events == ["group", "poll", "wait"]


@pytest.mark.parametrize("receipt", [False, True, 0, 1, "killed", object()])
def test_host_group_signal_requires_native_void_completion(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A forged successful kill receipt cannot certify descendant cleanup."""
    events: list[str] = []

    class ChildProbe:
        pid = 12345
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    def forged_signal(_pid: int, _signal: int) -> None:
        events.append("signal")
        return cast("None", receipt)

    monkeypatch.setattr(host_c_oracle.os, "kill", forged_signal)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert type(error.value.__cause__) is host_c_oracle.HostOracleError
    assert "group signal" in str(error.value.__cause__)
    assert events == ["signal", "poll", "kill", "wait"]


def test_host_group_signal_native_absence_preserves_existing_reap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Real ESRCH is benign when the direct child is successfully reaped."""
    events: list[str] = []

    class ChildProbe:
        pid = 12345
        returncode = 0

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    def absent_group(_pid: int, _signal: int) -> None:
        raise ProcessLookupError("already gone")

    monkeypatch.setattr(host_c_oracle.os, "kill", absent_group)
    assert host_c_oracle._finish_child(cast("Any", ChildProbe())) == 0
    assert events == ["wait"]


@pytest.mark.parametrize("receipt", [False, True, 0, 1, "killed", object()])
def test_host_direct_timeout_retry_requires_native_void_kill_receipt(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A fake direct-kill acknowledgement cannot certify a reaped child."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]

    events: list[str] = []

    class ChildProbe:
        returncode = 0
        waits = 0

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            self.waits += 1
            events.append("wait")
            if self.waits == 1:
                raise sp.TimeoutExpired("fake-child", timeout)
            return 0

        def kill(self) -> None:
            events.append("kill")
            return cast("None", receipt)

    monkeypatch.setattr(
        host_c_oracle,
        "_kill_child_group",
        lambda _child: events.append("group"),
    )
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert type(error.value.__cause__) is host_c_oracle.HostOracleError
    assert "direct kill" in str(error.value.__cause__)
    assert events == ["group", "wait", "kill", "wait"]


def test_host_foreign_wait_timeout_cannot_certify_cleanup(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged timeout still triggers a bounded reap but cannot certify exit."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]

    class ForeignWaitTimeout(sp.TimeoutExpired):
        def __str__(self) -> str:
            raise AssertionError("foreign timeout formatter executed")

    fault = ForeignWaitTimeout("untrusted-child", 1)
    events: list[str] = []

    class ChildProbe:
        returncode = 0
        waits = 0

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            self.waits += 1
            events.append("wait")
            if self.waits == 1:
                raise fault
            return 0

        def kill(self) -> None:
            events.append("kill")

    monkeypatch.setattr(
        host_c_oracle,
        "_kill_child_group",
        lambda _child: events.append("group"),
    )
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as error:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert error.value.__cause__ is fault
    assert events == ["group", "wait", "kill", "wait"]


@pytest.mark.parametrize("timeout", [False, True])
def test_host_cleanup_reaps_direct_child_when_group_signal_refused(
    monkeypatch: pytest.MonkeyPatch,
    *,
    timeout: bool,
) -> None:
    """Denied group termination cannot hide timeouts or abandon direct reaps."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]
    from typing import cast  # ruff: ignore[import-outside-top-level]

    events: list[str] = []

    class ChildProbe:
        returncode = 0

        def communicate(self, *, timeout: int) -> tuple[bytes, bytes]:
            events.append("communicate")
            if (
                timeout == host_c_oracle.SUBPROCESS_TIMEOUT_SECONDS
                and timed_out
            ):
                raise sp.TimeoutExpired("fake-child", timeout)
            return (b"", b"")

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            events.append("wait")
            assert timeout > 0
            return 0

    def refuse_group(_child: object) -> None:
        raise PermissionError("group termination denied")

    timed_out = timeout
    monkeypatch.setattr(host_c_oracle, "_kill_child_group", refuse_group)
    with pytest.raises(
        host_c_oracle.HostOracleError,
        match="timed out" if timeout else "cleanup failed",
    ) as error:
        host_c_oracle._wait_child(
            cast("sp.Popen[bytes]", ChildProbe()), "O0 compile"
        )
    assert events == ["communicate", "poll", "kill", "wait"]
    if timeout:
        assert isinstance(error.value.__cause__, sp.TimeoutExpired)
        assert any(
            "cleanup also failed" in note for note in error.value.__notes__
        )
    else:
        assert isinstance(error.value.__cause__, PermissionError)


def test_host_cleanup_retries_direct_reap_after_group_signal(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A killed process group never authorizes an unbounded direct wait."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]
    from typing import cast  # ruff: ignore[import-outside-top-level]

    events: list[str] = []

    class ChildProbe:
        returncode = 0
        waits = 0

        def communicate(self, *, timeout: int) -> tuple[bytes, bytes]:
            assert timeout == host_c_oracle.SUBPROCESS_TIMEOUT_SECONDS
            events.append("communicate")
            return (b"", b"")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            self.waits += 1
            events.append("wait")
            if self.waits == 1:
                raise sp.TimeoutExpired("fake-child", timeout)
            return 0

        def kill(self) -> None:
            events.append("kill")

    monkeypatch.setattr(
        host_c_oracle,
        "_kill_child_group",
        lambda _child: events.append("group"),
    )
    host_c_oracle._wait_child(
        cast("sp.Popen[bytes]", ChildProbe()), "O0 compile"
    )
    assert events == ["communicate", "group", "wait", "kill", "wait"]


@pytest.mark.parametrize(
    "forgery",
    ["swapped", "mutated", "foreign-list", "non-string", "missing", "valid"],
)
def test_host_c_stage_requires_exact_launched_command_receipt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, forgery: str
) -> None:
    """A successful child stage must belong to the prepared native argv."""

    class ForeignArgs(list[str]):
        def __eq__(self, other: object) -> bool:
            del other
            pytest.fail("foreign child argv equality executed")

    class ChildProbe:
        def __init__(self, args: object) -> None:
            self.args = args

    def forged_popen(command: list[str], **_kwargs: object) -> ChildProbe:
        if forgery == "swapped":
            receipt: object = ["unrelated-executable"]
        elif forgery == "mutated":
            command[0] = "unrelated-executable"
            receipt = command
        elif forgery == "foreign-list":
            receipt = ForeignArgs(command)
        elif forgery == "non-string":
            receipt = [*command[:-1], True]
        elif forgery == "missing":
            return cast("ChildProbe", object())
        else:
            receipt = command
        return ChildProbe(receipt)

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/time"
    )
    monkeypatch.setattr(host_c_oracle.sp, "Popen", forged_popen)
    monkeypatch.setattr(
        host_c_oracle, "_wait_child", lambda _child, _label: None
    )
    monkeypatch.setattr(host_c_oracle, "_read_stage_rss", lambda _path: 4096)
    if forgery == "valid":
        assert (
            host_c_oracle._bounded_child(["guest"], tmp_path, "compile") == 4096
        )
    else:
        with pytest.raises(host_c_oracle.HostOracleError, match="command"):
            host_c_oracle._bounded_child(["guest"], tmp_path, "compile")
    assert not list(tmp_path.glob("host-c-stage-rss-*"))


def test_host_child_has_real_kernel_limits(tmp_path: Path) -> None:
    """Linux enforces the resource limits before executing user code."""
    script = (
        "import resource,sys; "
        "keys=(resource.RLIMIT_AS,resource.RLIMIT_CPU,resource.RLIMIT_FSIZE); "
        "expected=(1073741824,16,8388608); "
        "sys.exit(0 if tuple(resource.getrlimit(k)[0] for k in keys) "
        "== expected else 7)"
    )
    host_c_oracle._run([sys.executable, "-c", script], tmp_path, "limits")


@pytest.mark.parametrize(
    ("policy", "substitute"),
    [
        ("CHILD_VIRTUAL_MEMORY_MIB", 2048),
        ("CHILD_VIRTUAL_MEMORY_MIB", 512),
        ("CHILD_CPU_SECONDS", 32),
        ("CHILD_CPU_SECONDS", 8),
        ("CHILD_FILE_BYTES", 16 * 1024 * 1024),
        ("CHILD_FILE_BYTES", 4 * 1024 * 1024),
        ("MIB_BYTES", 2 * 1024 * 1024),
    ],
)
def test_host_c_child_resource_caps_match_source_policy(
    monkeypatch: pytest.MonkeyPatch, policy: str, substitute: int
) -> None:
    """Child prlimit argv and audit declarations stay on the original budget."""
    monkeypatch.setattr(host_c_oracle, policy, substitute)
    names: list[str] = []

    def tool(name: str) -> str:
        names.append(name)
        return "/usr/bin/prlimit"

    monkeypatch.setattr(host_c_oracle, "_system_tool", tool)
    assert host_c_oracle._limited_command(["guest"]) == [
        "/usr/bin/prlimit",
        "--as=1073741824:1073741824",
        "--cpu=16:16",
        "--fsize=8388608:8388608",
        "--",
        "guest",
    ]
    assert names == ["prlimit"]
    record = host_c_oracle.resource_controls_record()
    assert record["virtual_address_space_bytes"] == 1073741824
    assert record["cpu_seconds"] == 16
    assert record["output_file_bytes"] == 8388608


@pytest.mark.parametrize(
    "policy", ["CHILD_VIRTUAL_MEMORY_MIB", "MIB_BYTES", "KIB_BYTES"]
)
def test_host_c_rss_upper_bound_and_units_are_source_bound(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, policy: str
) -> None:
    """Public unit and address-space drift cannot credit an impossible peak."""
    receipt = tmp_path / "rss.txt"
    _ = receipt.write_bytes(b"1048577\n")
    alternate = {
        "CHILD_VIRTUAL_MEMORY_MIB": 2048,
        "MIB_BYTES": 2 * 1024 * 1024,
        "KIB_BYTES": 512,
    }
    monkeypatch.setattr(host_c_oracle, policy, alternate[policy])
    with pytest.raises(
        host_c_oracle.HostOracleError, match="outside child limits"
    ):
        host_c_oracle._read_stage_rss(receipt)
    _ = receipt.write_bytes(b"2\n")
    assert host_c_oracle._read_stage_rss(receipt) == 2048


def test_host_c_reference_binary_reader_preserves_source_file_cap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A widened public limit cannot widen admitted reference artifact bytes."""
    requested: list[int] = []

    def bounded(_root: Path, _name: str, *, limit: int) -> bytes:
        requested.append(limit)
        return b"ELF"

    monkeypatch.setattr(host_c_oracle, "CHILD_FILE_BYTES", 16 * 1024 * 1024)
    monkeypatch.setattr(evidence, "read_bounded_regular", bounded)
    assert host_c_oracle._read_reference_executable(tmp_path) == b"ELF"
    assert requested == [8 * 1024 * 1024]


def test_host_child_missing_limit_tool_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Unbounded native execution cannot silently replace guarded mode."""
    monkeypatch.setattr(
        host_c_oracle.shutil, "which", lambda *_args, **_kwargs: None
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="prlimit"):
        host_c_oracle._run([sys.executable, "-c", "pass"], tmp_path, "limits")


@pytest.mark.parametrize("tool", ["prlimit", "time"])
@pytest.mark.parametrize(
    "response",
    ["", "relative/bin", "bad\0name", 17, False, b"/bin/time"],
    ids=["empty", "relative", "nul", "integer", "bool", "bytes"],
)
def test_host_c_resource_preflight_rejects_noncanonical_resolver_receipts(
    monkeypatch: pytest.MonkeyPatch,
    tool: str,
    response: object,
) -> None:
    """Untrusted resolver results cannot authorize unbounded native replay."""
    original = host_c_oracle.shutil.which

    def forged(name: str, *, path: str | None = None) -> str | None:
        if name == tool:
            return cast("str", response)
        return original(name, path=path)

    monkeypatch.setattr(host_c_oracle.shutil, "which", forged)
    with pytest.raises(host_c_oracle.HostOracleError, match=tool):
        host_c_oracle.require_child_resource_controls()


@pytest.mark.parametrize("tool", ["prlimit", "time"])
@pytest.mark.parametrize(
    "failure", [OSError, ValueError, RuntimeError, TypeError, AttributeError]
)
def test_host_c_resource_preflight_types_resolver_errors(
    monkeypatch: pytest.MonkeyPatch,
    tool: str,
    failure: type[Exception],
) -> None:
    """A broken resolver is a typed preflight failure, never a raw exception."""
    original = host_c_oracle.shutil.which

    def broken(name: str, *, path: str | None = None) -> str | None:
        if name == tool:
            raise failure("host resolver unavailable")
        return original(name, path=path)

    monkeypatch.setattr(host_c_oracle.shutil, "which", broken)
    with pytest.raises(host_c_oracle.HostOracleError, match=tool) as caught:
        host_c_oracle.require_child_resource_controls()
    assert isinstance(caught.value.__cause__, failure)


@pytest.mark.parametrize("tool", ["prlimit", "time"])
@pytest.mark.parametrize(
    "kind", ["missing", "directory", "nonexecutable", "symlink"]
)
def test_host_c_resource_preflight_requires_physical_executable(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    tool: str,
    kind: str,
) -> None:
    """Host tool must be an existing physical executable, not an unsafe path."""
    original = host_c_oracle.shutil.which
    path = tmp_path / "host-tool"
    if kind == "directory":
        path.mkdir()
    elif kind == "nonexecutable":
        _ = path.write_bytes(b"not executable")
        path.chmod(0o600)
    elif kind == "symlink":
        target = tmp_path / "regular"
        _ = target.write_bytes(b"#!/bin/sh\nexit 0\n")
        target.chmod(0o700)
        path.symlink_to(target)

    def forged(name: str, *, path: str | None = None) -> str | None:
        if name == tool:
            return str(tmp_path / "host-tool")
        return original(name, path=path)

    monkeypatch.setattr(host_c_oracle.shutil, "which", forged)
    with pytest.raises(host_c_oracle.HostOracleError, match=tool):
        host_c_oracle.require_child_resource_controls()


def test_host_child_nonzero_exit_fails_closed(tmp_path: Path) -> None:
    """Child failures remain distinct from passing oracle checks."""
    with pytest.raises(host_c_oracle.HostOracleError, match="failed"):
        host_c_oracle._run(
            [sys.executable, "-c", "raise SystemExit(7)"],
            tmp_path,
            "verification",
        )


def test_native_replay_never_compiles_invalid_retained_bundle(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Retained source alteration fails canonical replay before child launch."""
    document = _study(tmp_path)
    original = tmp_path / PREFIX / "program.c"
    _ = original.write_bytes(original.read_bytes() + b"\n")
    invoked = False

    def forbidden(
        case: dict[str, Any],
        profile: str,
        source_sha256: str,
    ) -> str:
        nonlocal invoked
        _ = (case, profile, source_sha256)
        invoked = True
        return "forbidden"

    monkeypatch.setattr(host_c_oracle, "replay_one", forbidden)
    with pytest.raises(evidence.EvidenceError, match="bundle differs"):
        evidence.validate_links(
            analyze.parse_document(json.dumps(document)),
            tmp_path,
            policy=_policy(),
        )
    assert not invoked


def test_evidence_cli_opt_in_host_oracle_adds_separate_audit_claim(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """CLI reports host reference checks without altering Pareto outcomes."""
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
            "--require-host-c-challenge-oracle",
        ],
    )
    assert evidence.main() == 0
    output = json.loads(capsys.readouterr().out)
    assert (
        output["evidence_preflight"]["host_c_challenge_oracles_replayed"] == 1
    )
    assert output["pareto_frontiers"][0]["algorithms"] == [
        "baseline",
        "candidate",
    ]


ALL_GENERATOR_FAMILIES = (
    "arithmetic-dag",
    "linear-mix",
    "branch-mix",
    "memory-walk",
    "call-chain",
    "pointer-walk",
    "alias-walk",
    "stream-state",
    "sort-reduce",
    "graph-reduce",
    "binary-tree",
    "grid-accumulate",
    "layout-chain",
    "ternary-fold",
    "nested-state",
    "composed-pipeline",
)


@pytest.mark.skipif(
    not host_c_oracle._PINNED_CLANG.is_file(),
    reason="repository pinned native Clang is unavailable",
)
@pytest.mark.parametrize("family", ALL_GENERATOR_FAMILIES)
def test_every_challenge_family_replays_its_native_entry_oracle(
    family: str,
) -> None:
    """All sixteen current families have O0/O2 checked C entry semantics."""
    case = {"family": family, "version": 1, "seed": 11, "difficulty": 8}
    generated = generate.generate(
        generate.ChallengeIdentity(
            family=family,
            version=1,
            seed=11,
            profile=PROFILE,
            nodes=8,
        )
    )
    digest = sha256(generated.source).hexdigest()
    assert host_c_oracle.replay_one(case, PROFILE, digest) == digest


def test_replay_executes_compiled_oracle_instead_of_only_matching_hash(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The expected source hash alone cannot satisfy an incorrect C result."""

    def wrong_harness(oracle: bytes) -> bytes:
        _ = oracle
        return (
            b"#include <stdint.h>\n"
            b"uint32_t malbolge_challenge(void);\n"
            b"int main(void) { return 1; }\n"
        )

    monkeypatch.setattr(host_c_oracle, "_harness", wrong_harness)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="O0 execute failed"
    ):
        host_c_oracle.replay_one(_case(), PROFILE, _digest())


def test_native_replay_case_count_rejected_before_compiler_execution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A large multi-case study cannot spawn an unbounded compiler batch."""
    observations = [
        {
            "case": {
                "family": "arithmetic-dag",
                "version": 1,
                "seed": seed,
                "difficulty": NODES,
            }
        }
        for seed in range(host_c_oracle.MAX_REPLAY_CASES + 1)
    ]
    document = {
        "observations": observations,
        "study": {"target_profile": PROFILE},
    }
    invoked = False

    def forbidden(
        case: dict[str, Any],
        profile: str,
        source_sha256: str,
    ) -> str:
        nonlocal invoked
        _ = (case, profile, source_sha256)
        invoked = True
        return "unexpected"

    monkeypatch.setattr(host_c_oracle, "replay_one", forbidden)
    with pytest.raises(evidence.EvidenceError, match="16 distinct cases"):
        evidence._replay_host_c_challenges(document, {}, BUNDLE_ROOT)
    assert not invoked


def test_native_replay_node_limit_checked_before_compiler_execution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Study-wide over-budget source complexity rejects before any launch."""
    case = {
        "family": "arithmetic-dag",
        "version": 1,
        "seed": 7,
        "difficulty": host_c_oracle.MAX_REPLAY_NODES + 1,
    }
    document = {
        "observations": [{"case": case}],
        "study": {"target_profile": PROFILE},
    }
    invoked = False

    def forbidden(
        candidate: dict[str, Any],
        profile: str,
        source_sha256: str,
    ) -> str:
        nonlocal invoked
        _ = (candidate, profile, source_sha256)
        invoked = True
        return "unexpected"

    monkeypatch.setattr(host_c_oracle, "replay_one", forbidden)
    with pytest.raises(evidence.EvidenceError, match="exceeds 512 nodes"):
        evidence._replay_host_c_challenges(document, {}, BUNDLE_ROOT)
    assert not invoked


def test_evidence_cli_replay_failure_prints_no_pareto_report(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Even a correctly linked manifest cannot bypass failing host replay."""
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
            "--require-host-c-challenge-oracle",
        ],
    )

    def wrong_harness(oracle: bytes) -> bytes:
        _ = oracle
        return b"int main(void) { return 1; }\n"

    monkeypatch.setattr(host_c_oracle, "_harness", wrong_harness)
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    result = capsys.readouterr()
    assert not result.out
    assert RUN_MISMATCH_DIAGNOSTIC in result.err


def _check_grandchild_stopped(pid: int) -> None:
    """Check a descendant stops before accepting group cleanup.

    Raises:
        AssertionError: The known grandchild survives a bounded wait.

    """
    proc = Path(f"/proc/{pid}/stat")
    for _ in range(25):
        try:
            state = proc.read_text(encoding="ascii").split(") ", maxsplit=1)[1][
                0
            ]
        except ProcessLookupError, FileNotFoundError:
            return
        if state == ZOMBIE_STATE:
            return
        time.sleep(0.02)
    os.kill(pid, host_c_oracle.GROUP_TERMINATION_SIGNAL)
    message = "native child descendant escaped its assigned group"
    raise AssertionError(message)


@pytest.mark.skipif(
    sys.platform != LINUX_PLATFORM, reason="Linux proc child state"
)
@pytest.mark.parametrize("timeout", [False, True])
def test_host_c_group_termination_reaps_spawned_descendants(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    timeout: bool,
) -> None:
    """Success and timeout both stop ordinary descendants of native stages."""
    marker = tmp_path / "grandchild.pid"
    grandchild = (
        "import os,time; "
        f"open({str(marker)!r}, 'w').write(str(os.getpid())); "
        "time.sleep(10)"
    )
    parent = (
        "import pathlib,subprocess,sys,time; "
        f"subprocess.Popen([sys.executable,'-c',{grandchild!r}]); "
        f"p=pathlib.Path({str(marker)!r}); "
        "[(time.sleep(0.01)) for _ in range(200) if not p.exists()]; "
        "time.sleep(2)"
        if timeout
        else "import pathlib,subprocess,sys,time; "
        f"subprocess.Popen([sys.executable,'-c',{grandchild!r}]); "
        f"p=pathlib.Path({str(marker)!r}); "
        "[(time.sleep(0.01)) for _ in range(200) if not p.exists()]"
    )
    if timeout:
        monkeypatch.setattr(
            host_c_oracle, "_SOURCE_SUBPROCESS_TIMEOUT_SECONDS", 0.6
        )
        with pytest.raises(host_c_oracle.HostOracleError, match="timed out"):
            host_c_oracle._run(
                [sys.executable, "-c", parent], tmp_path, "descendant"
            )
    else:
        host_c_oracle._run(
            [sys.executable, "-c", parent], tmp_path, "descendant"
        )
    assert marker.exists()
    _check_grandchild_stopped(int(marker.read_text()))


def test_host_c_cpu_resource_limit_interrupts_busy_child(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The kernel enforces a stricter child CPU cap under the fixed policy."""
    # The child may voluntarily lower its inherited hard ceiling. Do not
    # mutate the production 16-second limit to make this test fast.
    monkeypatch.setattr(host_c_oracle, "_SOURCE_SUBPROCESS_TIMEOUT_SECONDS", 5)
    source = (
        "import resource\n"
        "resource.setrlimit(resource.RLIMIT_CPU, (1, 1))\n"
        "while True:\n    pass\n"
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="failed"):
        host_c_oracle._run(
            [sys.executable, "-c", source],
            tmp_path,
            "CPU budget",
        )


def test_host_c_file_size_resource_limit_blocks_oversized_output(
    tmp_path: Path,
) -> None:
    """The inherited 8-MiB kernel limit rejects a larger child file."""
    max_bytes = host_c_oracle.CHILD_FILE_BYTES
    output = tmp_path / "over-limit.dat"
    script = (
        f"with open({str(output)!r}, 'wb') as writer:\n"
        f"    writer.write(b'x' * {max_bytes + 4096})\n"
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="failed"):
        host_c_oracle._run([sys.executable, "-c", script], tmp_path, "fsize")
    assert output.stat().st_size <= max_bytes


def test_host_c_child_rss_is_kernel_observed_not_reported_magic(
    tmp_path: Path,
) -> None:
    """A real child allocates memory and reports a kernel byte peak."""
    script = "payload=bytearray(16 * 1024 * 1024); assert payload[-1] == 0"
    peak = host_c_oracle._run(
        [sys.executable, "-c", script],
        tmp_path,
        "RSS check",
    )
    minimum_bytes = 16 * 1024 * 1024
    assert (
        minimum_bytes
        <= peak
        <= host_c_oracle.CHILD_VIRTUAL_MEMORY_MIB * 1024 * 1024
    )


@pytest.mark.parametrize("invalid", [b"", b"0", b"unknown", b"2" * 40])
def test_host_c_rejects_missing_or_malformed_rss_reports(
    tmp_path: Path,
    invalid: bytes,
) -> None:
    """Malformed external measurement cannot silently become a zero cost."""
    report = tmp_path / "invalid-stage-rss.txt"
    _ = report.write_bytes(invalid)
    with pytest.raises(host_c_oracle.HostOracleError, match="RSS observation"):
        host_c_oracle._read_stage_rss(report)


@pytest.mark.parametrize(
    "invalid",
    [b"1", b"1\r\n", b"1\n\n", b" 1\n", b"1 \n", b"+1\n"],
)
def test_host_c_rss_rejects_noncanonical_gnu_time_bytes(
    tmp_path: Path,
    invalid: bytes,
) -> None:
    """Only one newline-terminated decimal count is GNU-time evidence."""
    report = tmp_path / "rss.txt"
    _ = report.write_bytes(invalid)
    with pytest.raises(host_c_oracle.HostOracleError, match="RSS observation"):
        host_c_oracle._read_stage_rss(report)


@pytest.mark.parametrize(
    "fault", [ValueError, RuntimeError, TypeError, AttributeError]
)
def test_host_c_rss_read_fault_is_typed_with_original_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """Malformed evidence-reader methods cannot escape the host-C boundary."""

    def refuse_read(root: Path, relative: str, *, limit: int) -> bytes:
        del root, relative, limit
        raise fault("injected RSS evidence reader fault")

    monkeypatch.setattr(evidence, "read_bounded_regular", refuse_read)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="RSS observation"
    ) as error:
        _ = host_c_oracle._read_stage_rss(tmp_path / "rss.txt")
    assert type(error.value.__cause__) is fault


@pytest.mark.parametrize("primary_fails", [False, True])
def test_host_c_rss_temp_cleanup_is_typed_and_preserves_primary_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    primary_fails: bool,
) -> None:
    """A refused temporary RSS unlink must not erase an earlier stage error."""
    original_unlink = Path.unlink

    def refuse_rss_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path.name.startswith("host-c-stage-rss-"):
            raise PermissionError("injected RSS temp cleanup failure")
        original_unlink(path, missing_ok=missing_ok)

    monkeypatch.setattr(Path, "unlink", refuse_rss_unlink)
    if primary_fails:

        def reject_rss(path: Path) -> int:
            del path
            raise host_c_oracle.HostOracleError(
                "primary RSS validation failure"
            )

        monkeypatch.setattr(host_c_oracle, "_read_stage_rss", reject_rss)
    with pytest.raises(host_c_oracle.HostOracleError) as error:
        _ = host_c_oracle._run(
            [sys.executable, "-c", "pass"], tmp_path, "RSS cleanup"
        )
    if primary_fails:
        assert "primary RSS validation failure" in str(error.value)
        assert any(
            "cleanup also failed" in note for note in error.value.__notes__
        )
    else:
        assert "RSS receipt cleanup" in str(error.value)
        assert isinstance(error.value.__cause__, PermissionError)


class _ForeignRssDescriptor(int):
    """A custom integer must not authorize host descriptor cleanup."""


@pytest.mark.parametrize(
    "receipt",
    [
        None,
        (True, "host-c-stage-rss-fake.txt"),
        (-1, "host-c-stage-rss-fake.txt"),
        (_ForeignRssDescriptor(9), "host-c-stage-rss-fake.txt"),
    ],
)
def test_host_c_rss_rejects_foreign_temp_receipt_before_host_actions(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Invalid tempfile returns never reach descriptor close or output unlink."""
    operations: list[str] = []

    def fake_receipt(**kwargs: object) -> object:
        del kwargs
        return receipt

    def unexpected_close(descriptor: int) -> None:
        del descriptor
        operations.append("close")

    def unexpected_unlink(path: Path, *, missing_ok: bool = False) -> None:
        del path, missing_ok
        operations.append("unlink")

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda name: "/usr/bin/time"
    )
    monkeypatch.setattr(host_c_oracle.tempfile, "mkstemp", fake_receipt)
    monkeypatch.setattr(host_c_oracle.os, "close", unexpected_close)
    monkeypatch.setattr(Path, "unlink", unexpected_unlink)
    with pytest.raises(host_c_oracle.HostOracleError):
        host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
    assert not operations


def test_host_c_rss_rejects_foreign_temp_name_without_deleting_it(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A valid temporary fd cannot authorize an unrelated output pathname."""
    outside = tmp_path / "unrelated.txt"
    outside.write_bytes(b"preserve me")
    actual = tmp_path / "actual-host-c-stage-rss.txt"
    actual.write_bytes(b"owned tempfile")
    fd = os.open(actual, os.O_RDONLY)
    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda name: "/usr/bin/time"
    )
    monkeypatch.setattr(
        host_c_oracle.tempfile, "mkstemp", lambda **kwargs: (fd, str(outside))
    )

    def reject_child(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("unadmitted RSS filename launched a child")

    monkeypatch.setattr(host_c_oracle.sp, "Popen", reject_child)
    with pytest.raises(host_c_oracle.HostOracleError):
        host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
    assert outside.read_bytes() == b"preserve me"
    with pytest.raises(OSError):
        os.fstat(fd)


@pytest.mark.parametrize("kind", ["different-inode", "symlink"])
def test_host_c_rss_rejects_same_name_shape_with_unowned_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A plausible temp path must bind the real new regular inode."""
    actual = tmp_path / "actual-temp.txt"
    actual.write_bytes(b"safe")
    fd = os.open(actual, os.O_RDONLY)
    reported = tmp_path / "host-c-stage-rss-forged.txt"
    if kind == "symlink":
        reported.symlink_to(actual)
    else:
        reported.write_bytes(b"other inode")
    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda name: "/usr/bin/time"
    )
    monkeypatch.setattr(
        host_c_oracle.tempfile, "mkstemp", lambda **kwargs: (fd, str(reported))
    )

    def reject_child(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("unowned RSS inode launched a child")

    monkeypatch.setattr(host_c_oracle.sp, "Popen", reject_child)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="RSS temporary inode"
    ):
        host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
    assert reported.is_symlink() if kind == "symlink" else reported.is_file()
    with pytest.raises(OSError):
        os.fstat(fd)


@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
def test_host_c_rss_rejects_false_temp_close_success_before_child(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A false close acknowledgement cannot proceed to a measured child."""
    original_close = host_c_oracle.os.close
    launched: list[str] = []

    def false_close(descriptor: int) -> None:
        original_close(descriptor)
        return cast("None", receipt)

    def unexpected_child(*args: object, **kwargs: object) -> None:
        del args, kwargs
        launched.append("child")
        pytest.fail("unconfirmed tempfile close launched a child")

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda name: "/usr/bin/time"
    )
    monkeypatch.setattr(host_c_oracle.os, "close", false_close)
    monkeypatch.setattr(host_c_oracle.sp, "Popen", unexpected_child)
    with pytest.raises(host_c_oracle.HostOracleError):
        host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
    assert not launched
    assert not tuple(tmp_path.glob("host-c-stage-rss-*"))


@pytest.mark.parametrize("fault", [OSError, ValueError, RuntimeError])
def test_host_c_rss_temp_descriptor_close_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """Even unexpected descriptor cleanup faults cannot start a false run."""
    original_close = host_c_oracle.os.close

    def close_and_refuse(descriptor: int) -> None:
        original_close(descriptor)
        raise fault("injected stage descriptor close failure")

    monkeypatch.setattr(host_c_oracle.os, "close", close_and_refuse)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="descriptor close"
    ) as error:
        _ = host_c_oracle._run([sys.executable, "-c", "pass"], tmp_path, "RSS")
    assert type(error.value.__cause__) is fault
    assert not list(tmp_path.glob("host-c-stage-rss-*"))


@pytest.mark.parametrize("fault", [OSError, ValueError, RuntimeError])
def test_host_c_rss_temp_creation_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """Stage receipt initialization failures never bypass the typed CLI."""

    def refuse_temp(*args: Any, **kwargs: Any) -> tuple[int, str]:
        del args, kwargs
        raise fault("injected RSS temp creation failure")

    monkeypatch.setattr(host_c_oracle.tempfile, "mkstemp", refuse_temp)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="temporary"
    ) as error:
        _ = host_c_oracle._run([sys.executable, "-c", "pass"], tmp_path, "RSS")
    assert type(error.value.__cause__) is fault


def test_host_c_child_resource_preflight_uses_source_tool_names(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An exported tool alias cannot replace prlimit or GNU time."""
    requested: list[str] = []

    def resolve(name: str) -> str:
        requested.append(name)
        return "/usr/bin/registered-tool"

    monkeypatch.setattr(host_c_oracle, "RESOURCE_LIMIT_TOOL", "true")
    monkeypatch.setattr(host_c_oracle, "RSS_MEASUREMENT_TOOL", "true")
    monkeypatch.setattr(host_c_oracle, "_system_tool", resolve)
    host_c_oracle.require_child_resource_controls()
    assert requested == ["prlimit", "time"]


def test_host_c_resource_policy_record_keeps_registered_tool_labels(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A retained source resource record never reflects replaced labels."""
    monkeypatch.setattr(host_c_oracle, "RESOURCE_LIMIT_TOOL", "true")
    monkeypatch.setattr(host_c_oracle, "RSS_MEASUREMENT_TOOL", "false")
    monkeypatch.setattr(host_c_oracle, "LINUX_PLATFORM", "other")
    record = host_c_oracle.resource_controls_record()
    assert (record["platform"], record["limiter"], record["rss_tool"]) == (
        "linux",
        "prlimit",
        "time",
    )


def test_host_c_resource_lookup_requires_registered_search_path(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A mutable search path cannot select user-owned resource wrappers."""
    received: list[str | None] = []

    def resolve(_name: str, *, path: str | None = None) -> None:
        received.append(path)

    monkeypatch.setattr(host_c_oracle, "SYSTEM_TOOL_SEARCH_PATH", "/fake")
    monkeypatch.setattr(host_c_oracle.shutil, "which", resolve)
    assert host_c_oracle._system_tool("prlimit") is None
    assert received == [os.defpath]


@pytest.mark.skipif(
    sys.platform != "linux", reason="Linux source platform policy"
)
def test_host_c_limiter_platform_guard_ignores_rebound_label(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The source Linux gate cannot be disabled by a reporting alias."""
    monkeypatch.setattr(host_c_oracle, "LINUX_PLATFORM", "not-linux")
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/prlimit"
    )
    assert host_c_oracle._limited_command(["/bin/sh"])[0] == "/usr/bin/prlimit"


def test_host_c_group_termination_keeps_original_signal(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A public alias cannot turn group SIGKILL into a no-op probe."""
    observed: list[tuple[int, int]] = []
    pid = os.getpid() + 500_000

    def signal(group: int, number: int) -> None:
        observed.append((group, number))

    monkeypatch.setattr(host_c_oracle, "GROUP_TERMINATION_SIGNAL", 0)
    monkeypatch.setattr(host_c_oracle.os, "kill", signal)
    child = cast("Any", SimpleNamespace(pid=pid))
    host_c_oracle._kill_child_group(child)
    assert observed == [(-pid, 9)]


def test_host_c_rss_source_byte_cap_rejects_widened_public_policy(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A public alias cannot authorize an oversized numeric RSS receipt."""
    report = tmp_path / "rss.txt"
    report.write_bytes(b"0" * 31 + b"1\n")
    monkeypatch.setattr(host_c_oracle, "RSS_REPORT_MAX_BYTES", 64)
    with pytest.raises(host_c_oracle.HostOracleError, match="RSS observation"):
        host_c_oracle._read_stage_rss(report)


def test_host_c_rss_source_byte_cap_admits_native_report_when_alias_lowers(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Lowering a public reader cap cannot exclude a native report."""
    report = tmp_path / "rss.txt"
    report.write_bytes(b"1\n")
    monkeypatch.setattr(host_c_oracle, "RSS_REPORT_MAX_BYTES", 1)
    assert host_c_oracle._read_stage_rss(report) == 1024


def test_host_c_rss_temporary_descriptor_source_cap_rejects_widened_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged oversized descriptor must not reach a native host syscall."""
    foreign = host_c_oracle.MAX_NATIVE_DESCRIPTOR + 1

    def forbidden_fstat(descriptor: int) -> os.stat_result:
        pytest.fail(f"foreign descriptor reached fstat: {descriptor}")

    with monkeypatch.context() as patch:
        patch.setattr(host_c_oracle, "MAX_NATIVE_DESCRIPTOR", foreign + 1)
        patch.setattr(host_c_oracle.os, "fstat", forbidden_fstat)
        with pytest.raises(
            host_c_oracle.HostOracleError, match="temporary descriptor"
        ):
            host_c_oracle._admit_rss_temporary_receipt(
                (foreign, str(tmp_path / "host-c-stage-rss-foreign.txt")),
                tmp_path,
            )


def test_host_c_rss_temporary_descriptor_ignores_reduced_public_cap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A valid opened native fd stays admissible under public alias drift."""
    fd, path = host_c_oracle.tempfile.mkstemp(
        dir=tmp_path, prefix="host-c-stage-rss-", suffix=".txt"
    )
    try:
        monkeypatch.setattr(host_c_oracle, "MAX_NATIVE_DESCRIPTOR", 0)
        assert host_c_oracle._admit_rss_temporary_receipt(
            (fd, path), tmp_path
        ) == (fd, path)
    finally:
        os.close(fd)
        Path(path).unlink()


def test_host_c_cleanup_detail_keeps_source_length_under_public_drift(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A mutated public cap cannot emit unbounded native cleanup notes."""
    monkeypatch.setattr(host_c_oracle, "MAX_CLEANUP_DETAIL_CHARS", 4096)
    error = host_c_oracle.HostOracleError("x" * 1000)
    assert len(host_c_oracle._cleanup_error_detail(error)) == 256


def test_host_c_child_timeout_receipt_keeps_original_source_policy(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Retained per-child wall cap does not track a mutable timeout alias."""
    monkeypatch.setattr(host_c_oracle, "SUBPROCESS_TIMEOUT_SECONDS", 60)
    assert (
        host_c_oracle.resource_controls_record()["wall_timeout_seconds"] == 15
    )


def test_host_c_child_communicate_deadline_ignores_widened_public_cap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A changed reporting timeout cannot lengthen the actual child wait."""
    deadlines: list[int] = []

    class Child:
        returncode = 0

        def communicate(self, *, timeout: int) -> tuple[bytes, bytes]:
            deadlines.append(timeout)
            return b"", b""

    monkeypatch.setattr(host_c_oracle, "SUBPROCESS_TIMEOUT_SECONDS", 60)
    monkeypatch.setattr(host_c_oracle, "_finish_child", lambda _child: 0)
    host_c_oracle._wait_child(cast("Any", Child()), "original deadline")
    assert deadlines == [15]


def test_host_c_rss_rejects_impossible_peak_above_address_space_limit(
    tmp_path: Path,
) -> None:
    """A reported per-child resident peak cannot exceed its address limit."""
    maximum = (
        host_c_oracle.CHILD_VIRTUAL_MEMORY_MIB
        * host_c_oracle.MIB_BYTES
        // host_c_oracle.KIB_BYTES
    )
    report = tmp_path / "rss.txt"
    _ = report.write_bytes(f"{maximum}\n".encode("ascii"))
    assert host_c_oracle._read_stage_rss(report) == maximum * 1024
    _ = report.write_bytes(f"{maximum + 1}\n".encode("ascii"))
    with pytest.raises(
        host_c_oracle.HostOracleError, match="outside child limits"
    ):
        host_c_oracle._read_stage_rss(report)


def test_host_c_rss_does_not_follow_linked_receipt(tmp_path: Path) -> None:
    """Source-reported RSS cannot be substituted through a symlink."""
    target = tmp_path / "outside.txt"
    _ = target.write_bytes(b"10\n")
    report = tmp_path / "rss.txt"
    report.symlink_to(target)
    with pytest.raises(host_c_oracle.HostOracleError, match="RSS observation"):
        host_c_oracle._read_stage_rss(report)


@pytest.mark.skipif(
    not hasattr(os, "mkfifo") or not getattr(os, "O_NONBLOCK", 0),
    reason="requires nonblocking POSIX file admission",
)
def test_host_c_rss_rejects_fifo_without_opening_writer(tmp_path: Path) -> None:
    """A substituted pipe must fail admission without waiting for a writer."""
    report = tmp_path / "rss.txt"
    mkfifo = getattr(os, "mkfifo", None)
    assert callable(mkfifo)
    mkfifo(report)
    with pytest.raises(host_c_oracle.HostOracleError, match="RSS observation"):
        host_c_oracle._read_stage_rss(report)


def test_host_c_rss_measurement_tool_missing_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Reference verification never substitutes an absent RSS measurement."""
    original = host_c_oracle.shutil.which

    def without_time(name: str, *, path: str | None = None) -> str | None:
        return (
            None
            if name == host_c_oracle.RSS_MEASUREMENT_TOOL
            else original(name, path=path)
        )

    monkeypatch.setattr(host_c_oracle.shutil, "which", without_time)
    with pytest.raises(host_c_oracle.HostOracleError, match="GNU time"):
        host_c_oracle._run([sys.executable, "-c", "pass"], tmp_path, "RSS")


@pytest.mark.skipif(
    sys.platform != LINUX_PLATFORM
    or host_c_oracle.shutil.which("prlimit", path=os.defpath) is None
    or host_c_oracle.shutil.which("time", path=os.defpath) is None,
    reason="requires system Linux prlimit and GNU time",
)
def test_hostile_path_cannot_impostor_kernel_limiter_or_rss_meter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Fake PATH wrappers cannot impersonate real rlimits or metering."""
    for name in (
        host_c_oracle.RESOURCE_LIMIT_TOOL,
        host_c_oracle.RSS_MEASUREMENT_TOOL,
    ):
        fake = tmp_path / name
        fake.write_text("#!/bin/sh\nexit 0\n", encoding="ascii")
        fake.chmod(0o700)
    monkeypatch.setenv("PATH", str(tmp_path))
    child = tmp_path / "real-child-executed"
    assert host_c_oracle._limited_command([sys.executable])[0] != str(
        tmp_path / host_c_oracle.RESOURCE_LIMIT_TOOL
    )
    script = (
        "import pathlib,resource,sys; "
        "keys=(resource.RLIMIT_AS,resource.RLIMIT_CPU,resource.RLIMIT_FSIZE); "
        "expected=(1073741824,16,8388608); "
        "sys.exit(7) if tuple(resource.getrlimit(k)[0] for k in keys) "
        "!= expected else pathlib.Path(sys.argv[1]).write_text('real')"
    )
    peak = host_c_oracle._run(
        [sys.executable, "-c", script, str(child)],
        tmp_path,
        "hostile PATH",
    )
    assert child.read_text(encoding="ascii") == "real"
    assert 0 < peak <= host_c_oracle.CHILD_VIRTUAL_MEMORY_MIB * 1024 * 1024


class _HostileCleanupArgument:
    def __str__(self) -> str:
        raise AssertionError("foreign cleanup argument formatter executed")


@pytest.mark.parametrize(
    "error_class",
    [
        host_c_oracle.HostOracleError,
        OSError,
        PermissionError,
        ValueError,
        TypeError,
        RuntimeError,
        AttributeError,
    ],
)
def test_host_c_cleanup_diagnostic_never_formats_foreign_native_arguments(
    error_class: type[Exception],
) -> None:
    """Even exact built-in error types can carry hostile argument objects."""
    error = error_class(_HostileCleanupArgument())
    assert host_c_oracle._cleanup_error_detail(error) == error_class.__name__


@pytest.mark.parametrize(
    ("error", "expected"),
    [
        (
            host_c_oracle.HostOracleError("native cleanup denied"),
            "native cleanup denied",
        ),
        (OSError(13, "permission denied"), "[Errno 13] permission denied"),
        (ValueError("failed stage"), "failed stage"),
    ],
)
def test_host_c_cleanup_diagnostic_retains_native_error_text(
    error: Exception, expected: str
) -> None:
    """Only directly held native arguments can enter cleanup diagnostics."""
    assert host_c_oracle._cleanup_error_detail(error) == expected


def test_host_c_cleanup_diagnostic_rejects_foreign_errno_argument() -> None:
    """Native OSError cannot include a hostile strerror value in a note."""
    error = OSError(13, _HostileCleanupArgument())
    assert host_c_oracle._cleanup_error_detail(error) == type(error).__name__


def test_host_c_cleanup_diagnostic_bounds_and_sanitizes_native_message() -> (
    None
):
    """A very long native error does not inject multiline cleanup annotations."""
    error = host_c_oracle.HostOracleError("host\n" + "x" * 1000)
    detail = host_c_oracle._cleanup_error_detail(error)
    assert detail.startswith("host?xxx")
    assert len(detail) == host_c_oracle.MAX_CLEANUP_DETAIL_CHARS
    assert "\n" not in detail


def test_host_c_child_cleanup_note_preserves_timeout_with_foreign_native_argument(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Malformed owned cleanup error cannot conceal the primary timeout."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]

    class ChildProbe:
        def communicate(self, *, timeout: int) -> None:
            raise sp.TimeoutExpired("host-child", timeout)

    cleanup = host_c_oracle.HostOracleError(_HostileCleanupArgument())

    def fail_cleanup(_child: object) -> int:
        raise cleanup

    monkeypatch.setattr(host_c_oracle, "_finish_child", fail_cleanup)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="timed out"
    ) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert isinstance(caught.value.__cause__, sp.TimeoutExpired)
    assert any("HostOracleError" in note for note in caught.value.__notes__)


def test_host_c_child_cleanup_note_never_formats_foreign_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A hostile child cleanup formatter cannot erase a timeout diagnosis."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]

    class ForeignCleanupError(host_c_oracle.HostOracleError):
        def __str__(self) -> str:
            raise AssertionError(
                "foreign host-C child cleanup formatter executed"
            )

    cleanup = ForeignCleanupError("cleanup denied")

    class ChildProbe:
        def communicate(self, *, timeout: int) -> None:
            raise sp.TimeoutExpired("host-child", timeout)

    def fail_cleanup(_child: object) -> int:
        raise cleanup

    monkeypatch.setattr(host_c_oracle, "_finish_child", fail_cleanup)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="timed out"
    ) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert isinstance(caught.value.__cause__, sp.TimeoutExpired)
    assert any("ForeignCleanupError" in note for note in caught.value.__notes__)


@pytest.mark.parametrize(
    "fault_type", [OSError, ValueError, TypeError, RuntimeError]
)
def test_host_c_rss_cleanup_note_never_formats_foreign_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """A hostile RSS unlink error cannot mask the primary host-C rejection."""

    def unsafe_str(self: Exception) -> str:
        del self
        raise AssertionError("foreign host-C RSS cleanup formatter executed")

    foreign = type(
        "ForeignHostRssCleanup", (fault_type,), {"__str__": unsafe_str}
    )
    cleanup = foreign("RSS cleanup refused")
    primary = host_c_oracle.HostOracleError("primary host-C stage failure")
    original_unlink = Path.unlink

    def fail_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path.name.startswith("host-c-stage-rss-"):
            raise cleanup
        original_unlink(path, missing_ok=missing_ok)

    def fail_stage(_child: object, _label: str) -> None:
        raise primary

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/time"
    )
    monkeypatch.setattr(
        host_c_oracle.sp, "Popen", lambda *_args, **_kwargs: object()
    )
    monkeypatch.setattr(host_c_oracle, "_wait_child", fail_stage)
    monkeypatch.setattr(Path, "unlink", fail_unlink)
    try:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="primary host-C"
        ) as caught:
            _ = host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
        assert caught.value is primary
        assert any(
            "ForeignHostRssCleanup" in note for note in caught.value.__notes__
        )
    finally:
        monkeypatch.setattr(Path, "unlink", original_unlink)
        for artifact in tmp_path.glob("host-c-stage-rss-*"):
            artifact.unlink()


def test_host_c_native_child_cleanup_note_retains_message(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Native typed cleanup diagnostics remain useful to the caller."""
    import subprocess as sp  # ruff: ignore[import-outside-top-level]

    class ChildProbe:
        def communicate(self, *, timeout: int) -> None:
            raise sp.TimeoutExpired("host-child", timeout)

    def fail_cleanup(_child: object) -> int:
        raise host_c_oracle.HostOracleError("native child cleanup denied")

    monkeypatch.setattr(host_c_oracle, "_finish_child", fail_cleanup)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="timed out"
    ) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert any(
        "native child cleanup denied" in note for note in caught.value.__notes__
    )


def test_host_c_child_cleanup_bypasses_hostile_primary_note(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign primary BaseException cannot hijack cleanup annotation."""

    class HostilePrimary(BaseException):
        def add_note(self, note: str) -> None:
            del note
            raise AssertionError("foreign host-C primary note hook invoked")

    primary = HostilePrimary("primary child fault")
    cleanup = host_c_oracle.HostOracleError("cleanup failed")

    class ChildProbe:
        def communicate(self, *, timeout: int) -> None:
            del timeout
            raise primary

    def fail_cleanup(_child: object) -> int:
        raise cleanup

    monkeypatch.setattr(host_c_oracle, "_finish_child", fail_cleanup)
    with pytest.raises(HostilePrimary) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "O0 compile")
    assert caught.value is primary
    assert any("cleanup also failed" in note for note in primary.__notes__)


@pytest.mark.parametrize("kind", [OSError, ValueError, RuntimeError])
def test_host_c_rss_cleanup_bypasses_hostile_primary_note(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: type[Exception],
) -> None:
    """Foreign primary hooks cannot erase a failed RSS measurement."""

    class HostilePrimary(kind):
        def add_note(self, note: str) -> None:
            del note
            raise AssertionError("foreign host-C RSS primary note hook invoked")

    primary = HostilePrimary("primary stage fault")
    cleanup = PermissionError("secondary receipt cleanup failed")
    original_unlink = Path.unlink

    def fail_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path.name.startswith("host-c-stage-rss-"):
            raise cleanup
        original_unlink(path, missing_ok=missing_ok)

    def fail_stage(_child: object, _label: str) -> None:
        raise primary

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/time"
    )
    monkeypatch.setattr(
        host_c_oracle.sp, "Popen", lambda *_args, **_kwargs: object()
    )
    monkeypatch.setattr(host_c_oracle, "_wait_child", fail_stage)
    monkeypatch.setattr(Path, "unlink", fail_unlink)
    try:
        with pytest.raises(HostilePrimary) as caught:
            host_c_oracle._bounded_child(["fake"], tmp_path, "RSS")
        assert caught.value is primary
        assert any("cleanup also failed" in note for note in primary.__notes__)
    finally:
        monkeypatch.setattr(Path, "unlink", original_unlink)
        for artifact in tmp_path.glob("host-c-stage-rss-*"):
            artifact.unlink()


class _ForeignNativeWorkspaceText(str):
    """An allocator can report text that is not a native stdlib string."""


@pytest.mark.parametrize("forgery", ["suppressed", "redirected", "bad-close"])
def test_host_c_workspace_scandir_cannot_certify_unsafe_entry(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    forgery: str,
) -> None:
    """Untrusted scandir context hooks must not certify occupied workspaces."""
    folder = tmp_path / "arena-host-c-oracle-foreign"
    folder.mkdir()
    marker = folder / "preserve.txt"
    marker.write_bytes(b"untouched")
    closed: list[str] = []

    class ForgedScan:
        def __enter__(self) -> object:
            return iter(()) if forgery == "redirected" else self

        def __exit__(self, *_args: object) -> bool:
            return True

        def __iter__(self) -> ForgedScan:
            return self

        def __next__(self) -> object:
            if forgery == "suppressed":
                raise OSError("untrusted directory scan failed")
            if forgery == "bad-close":
                raise StopIteration
            return object()

        def close(self) -> object:
            closed.append("closed")
            return True if forgery == "bad-close" else None

    monkeypatch.setattr(host_c_oracle, "_TEMP", tmp_path)
    with monkeypatch.context() as scoped:
        scoped.setattr(
            host_c_oracle.os, "scandir", lambda _directory: ForgedScan()
        )
        with pytest.raises(host_c_oracle.HostOracleError, match="workspace"):
            host_c_oracle._admit_native_workspace_receipt(
                str(folder), prefix="arena-host-c-oracle-"
            )
    assert closed == ["closed"]
    assert marker.read_bytes() == b"untouched"


@pytest.mark.parametrize("forgery", ["false-empty", "redirected-native"])
def test_host_c_workspace_rejects_substituted_empty_scanner_provider(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, forgery: str
) -> None:
    """Neither foreign nor redirected native scans certify occupied workspaces."""
    folder = tmp_path / "arena-host-c-oracle-foreign"
    folder.mkdir()
    marker = folder / "preserve.txt"
    marker.write_bytes(b"untouched")
    decoy = tmp_path / "empty-decoy"
    decoy.mkdir()
    closed = False
    native_scandir = host_c_oracle.os.scandir

    class FalseEmptyScan:
        def __iter__(self) -> FalseEmptyScan:
            return self

        def __next__(self) -> object:
            raise StopIteration

        def close(self) -> None:
            nonlocal closed
            closed = True

    def fake_scandir(_path: Path) -> object:
        return (
            native_scandir(decoy)
            if forgery == "redirected-native"
            else FalseEmptyScan()
        )

    monkeypatch.setattr(host_c_oracle, "_TEMP", tmp_path)
    with monkeypatch.context() as scoped:
        scoped.setattr(host_c_oracle.os, "scandir", fake_scandir)
        with pytest.raises(host_c_oracle.HostOracleError, match="workspace"):
            host_c_oracle._admit_native_workspace_receipt(
                str(folder), prefix="arena-host-c-oracle-"
            )
    if forgery == "false-empty":
        assert closed
    assert marker.read_bytes() == b"untouched"


@pytest.mark.parametrize(
    "kind",
    [
        "parent-root",
        "outside-root",
        "symlink",
        "regular-file",
        "foreign-text",
        "foreign-type",
        "occupied-prefix",
        "relative-path",
    ],
)
def test_host_c_native_workspace_rejects_unowned_enter_result_without_cleanup(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """A forged temporary context cannot target writes or recursive cleanup."""
    root = tmp_path / "scratch"
    root.mkdir()
    outside = tmp_path / "outside"
    outside.mkdir()
    target = root / "arena-host-c-oracle-unowned"
    if kind == "parent-root":
        target = root
    elif kind == "outside-root":
        target = outside
    elif kind == "symlink":
        target.symlink_to(outside, target_is_directory=True)
    elif kind == "regular-file":
        target.write_bytes(b"preserve")
    elif kind in ("foreign-text", "occupied-prefix"):
        target.mkdir()
        if kind == "occupied-prefix":
            (target / "preserve.txt").write_text("preserve")
    receipt: object = str(target)
    if kind == "foreign-text":
        receipt = _ForeignNativeWorkspaceText(str(target))
    elif kind == "foreign-type":
        receipt = target
    elif kind == "relative-path":
        receipt = target.name
    attempts: list[str] = []

    class ForgedWorkspace:
        def __enter__(self) -> object:
            return receipt

        def __exit__(self, *args: object) -> None:
            del args
            attempts.append("cleanup")

    monkeypatch.setattr(host_c_oracle, "_TEMP", root)
    monkeypatch.setattr(
        host_c_oracle.tempfile,
        "TemporaryDirectory",
        lambda **_kwargs: ForgedWorkspace(),
    )
    with (
        pytest.raises(host_c_oracle.HostOracleError, match="workspace"),
        host_c_oracle._native_workspace("arena-host-c-oracle-"),
    ):
        attempts.append("write")
    assert not attempts
    assert outside.is_dir()
    if kind == "regular-file":
        assert target.read_bytes() == b"preserve"
    if kind == "occupied-prefix":
        assert (target / "preserve.txt").read_text() == "preserve"


@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
@pytest.mark.parametrize("failed_body", [False, True])
def test_host_c_workspace_rejects_nonvoid_cleanup_completion(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
    failed_body: bool,
) -> None:
    """A forged context close cannot certify cleanup or mask a failed body."""
    root = tmp_path
    folder = root / "arena-host-c-oracle-cleanup"
    folder.mkdir()
    primary = host_c_oracle.HostOracleError("original host oracle rejection")
    calls: list[str] = []

    class ForgedWorkspace:
        name = str(folder)

        def __enter__(self) -> str:
            return str(folder)

        def __exit__(self, *_args: object) -> object:
            calls.append("exit")
            return receipt

    monkeypatch.setattr(host_c_oracle, "_TEMP", root)
    monkeypatch.setattr(
        host_c_oracle.tempfile,
        "TemporaryDirectory",
        lambda **_kwargs: ForgedWorkspace(),
    )
    if failed_body:
        with (
            pytest.raises(host_c_oracle.HostOracleError) as caught,
            host_c_oracle._native_workspace("arena-host-c-oracle-"),
        ):
            raise primary
        assert caught.value is primary
        assert any("cleanup" in note for note in primary.__notes__)
    else:
        with (
            pytest.raises(host_c_oracle.HostOracleError, match="cleanup"),
            host_c_oracle._native_workspace("arena-host-c-oracle-"),
        ):
            pass
    assert calls == ["exit"]


def test_host_c_workspace_rejects_foreign_context_cleanup_target(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An admitted workspace entry must not license foreign cleanup."""
    root = tmp_path / "scratch"
    root.mkdir()
    admitted = root / "arena-host-c-oracle-admitted"
    admitted.mkdir()
    outside = tmp_path / "outside"
    outside.mkdir()
    marker = outside / "keep.txt"
    marker.write_bytes(b"preserve")
    cleanup: list[str] = []

    class MismatchedWorkspace:
        name = str(outside)

        def __enter__(self) -> str:
            return str(admitted)

        def __exit__(self, *_args: object) -> None:
            cleanup.append("removed")
            (Path(self.name) / "keep.txt").unlink()

    monkeypatch.setattr(host_c_oracle, "_TEMP", root)
    monkeypatch.setattr(
        host_c_oracle.tempfile,
        "TemporaryDirectory",
        lambda **_kwargs: MismatchedWorkspace(),
    )
    with (
        pytest.raises(host_c_oracle.HostOracleError, match="workspace"),
        host_c_oracle._native_workspace("arena-host-c-oracle-"),
    ):
        pytest.fail("mismatched cleanup target reached guest work")
    assert cleanup == []
    assert marker.read_bytes() == b"preserve"


def _allocated_workspace(root: Path, prefix: str) -> Path:
    """Create a genuinely local physical fixture for cleanup fault tests."""
    directory = root / f"{prefix}injected"
    directory.mkdir()
    return directory


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
@pytest.mark.parametrize(
    "stage", ["workspace", "source-write", "workspace-cleanup"]
)
def test_host_c_direct_workspaces_contain_unexpected_host_faults(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
    stage: str,
) -> None:
    """Unexpected ordinary storage faults cannot escape public oracle routes."""

    class ForeignWorkspaceFault(LookupError):
        def __str__(self) -> str:
            raise AssertionError("foreign workspace exception formatted")

    fault = ForeignWorkspaceFault("untrusted dependency details")
    original_write = Path.write_bytes

    def fail_workspace(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise fault

    def fail_write(path: Path, payload: bytes) -> int:
        if path.name == "program.c":
            raise fault
        return original_write(path, payload)

    class FailingCleanup:
        def __init__(self, directory: Path) -> None:
            self.directory = directory
            self.name = str(directory)

        def __enter__(self) -> str:
            return str(self.directory)

        def __exit__(self, *_args: object) -> None:
            raise fault

    if stage == "workspace":
        monkeypatch.setattr(
            host_c_oracle.tempfile, "TemporaryDirectory", fail_workspace
        )
    elif stage == "source-write":
        monkeypatch.setattr(Path, "write_bytes", fail_write)
    else:
        monkeypatch.setattr(
            host_c_oracle.tempfile,
            "TemporaryDirectory",
            lambda **kwargs: FailingCleanup(
                _allocated_workspace(tmp_path, str(kwargs["prefix"]))
            ),
        )
        monkeypatch.setattr(host_c_oracle, "_TEMP", tmp_path)
        monkeypatch.setattr(host_c_oracle, "_replay_mode", lambda *_args: 1024)
        monkeypatch.setattr(
            host_c_oracle, "_read_reference_executable", lambda _dir: b"checked"
        )
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="workspace"
        ) as caught:
            host_c_oracle.measure_reference(identity, "-O0")
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("operation", ["replay", "rebuild", "measure"])
def test_host_c_workspace_cleanup_cannot_mask_primary_rejection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    operation: str,
) -> None:
    """A second workspace cleanup fault must preserve the true replay failure."""

    class ForeignCleanupFault(LookupError):
        def __str__(self) -> str:
            raise AssertionError("foreign workspace cleanup formatter executed")

    primary = host_c_oracle.HostOracleError("native oracle stage failed")
    cleanup = ForeignCleanupFault("untrusted cleanup details")

    class FailingCleanup:
        def __init__(self, directory: Path) -> None:
            self.directory = directory
            self.name = str(directory)

        def __enter__(self) -> str:
            return str(self.directory)

        def __exit__(self, *_args: object) -> None:
            raise cleanup

    def fail_replay(_directory: Path, _mode: str) -> int:
        raise primary

    def fake_workspace(**kwargs: object) -> FailingCleanup:
        return FailingCleanup(
            _allocated_workspace(tmp_path, str(kwargs["prefix"]))
        )

    monkeypatch.setattr(host_c_oracle, "_TEMP", tmp_path)
    monkeypatch.setattr(
        host_c_oracle.tempfile, "TemporaryDirectory", fake_workspace
    )
    monkeypatch.setattr(host_c_oracle, "_replay_mode", fail_replay)
    identity = generate.ChallengeIdentity(
        "arithmetic-dag", 1, 7, PROFILE, NODES
    )
    if operation == "replay":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="native oracle stage"
        ) as caught:
            host_c_oracle.replay_one(_case(), PROFILE, _digest())
    elif operation == "rebuild":
        with pytest.raises(
            host_c_oracle.HostOracleError, match="native oracle stage"
        ) as caught:
            host_c_oracle.rebuild_reference(identity, "-O0")
    else:
        with pytest.raises(
            host_c_oracle.HostOracleError, match="native oracle stage"
        ) as caught:
            host_c_oracle.measure_reference(identity, "-O0")
    assert caught.value is primary
    assert any("ForeignCleanupFault" in note for note in primary.__notes__)


class _ForeignHostTransportFault(LookupError):
    def __str__(self) -> str:
        raise AssertionError("foreign child transport fault formatter executed")


@pytest.mark.parametrize("source", ["receipt-creation", "child-start"])
def test_host_c_child_setup_rejects_unexpected_dependency_faults(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
) -> None:
    """Unknown ordinary host setup failures cannot leak outside the replay API."""
    fault = _ForeignHostTransportFault("untrusted host details")
    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/time"
    )

    def fail_start(*_args: object, **_kwargs: object) -> None:
        raise fault

    if source == "receipt-creation":
        monkeypatch.setattr(host_c_oracle.tempfile, "mkstemp", fail_start)
    else:
        monkeypatch.setattr(host_c_oracle.sp, "Popen", fail_start)
    with pytest.raises(
        host_c_oracle.HostOracleError, match=r"temporary|could not start"
    ) as caught:
        host_c_oracle._bounded_child(["fake"], tmp_path, "compile")
    assert caught.value.__cause__ is fault
    assert not list(tmp_path.glob("host-c-stage-rss-*"))


def test_host_c_child_communication_fault_still_reaps_direct_child(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An unknown communicate failure remains typed after child cleanup."""
    fault = _ForeignHostTransportFault("untrusted child transport details")
    events: list[str] = []

    class ChildProbe:
        returncode = 0

        def communicate(self, *, timeout: int) -> None:
            del timeout
            events.append("communicate")
            raise fault

    def reap(_child: object) -> int:
        events.append("reap")
        return 0

    monkeypatch.setattr(host_c_oracle, "_finish_child", reap)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="transport failed"
    ) as caught:
        host_c_oracle._wait_child(cast("Any", ChildProbe()), "compile")
    assert caught.value.__cause__ is fault
    assert events == ["communicate", "reap"]


def test_host_c_unexpected_group_fault_still_kills_and_reaps_child(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An unknown group signal exception cannot skip direct-child fallback."""
    fault = _ForeignHostTransportFault("untrusted group signal details")
    events: list[str] = []

    class ChildProbe:
        returncode = 0

        def poll(self) -> None:
            events.append("poll")

        def kill(self) -> None:
            events.append("kill")

        def wait(self, *, timeout: int) -> int:
            assert timeout == 1
            events.append("wait")
            return 0

    def fail_group(_child: object) -> None:
        events.append("group")
        raise fault

    monkeypatch.setattr(host_c_oracle, "_kill_child_group", fail_group)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="cleanup failed"
    ) as caught:
        host_c_oracle._finish_child(cast("Any", ChildProbe()))
    assert caught.value.__cause__ is fault
    assert events == ["group", "poll", "kill", "wait"]


@pytest.mark.parametrize("primary_failure", [False, True])
def test_host_c_unexpected_rss_unlink_fault_retains_primary_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    primary_failure: bool,
) -> None:
    """Foreign receipt cleanup faults are typed without erasing child errors."""
    fault = _ForeignHostTransportFault("untrusted RSS receipt cleanup")
    primary = host_c_oracle.HostOracleError(
        "original child transport rejection"
    )
    original_unlink = Path.unlink

    def fail_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path.name.startswith("host-c-stage-rss-"):
            raise fault
        original_unlink(path, missing_ok=missing_ok)

    def finish(_child: object, _label: str) -> None:
        if primary_failure:
            raise primary

    monkeypatch.setattr(
        host_c_oracle, "_limited_command", lambda command: command
    )
    monkeypatch.setattr(
        host_c_oracle, "_system_tool", lambda _name: "/usr/bin/time"
    )
    monkeypatch.setattr(
        host_c_oracle.sp,
        "Popen",
        lambda command, **_kwargs: host_c_oracle.sp.CompletedProcess(
            command, 0
        ),
    )
    monkeypatch.setattr(host_c_oracle, "_wait_child", finish)
    monkeypatch.setattr(host_c_oracle, "_read_stage_rss", lambda _path: 1024)
    monkeypatch.setattr(Path, "unlink", fail_unlink)
    try:
        with pytest.raises(host_c_oracle.HostOracleError) as caught:
            host_c_oracle._bounded_child(["fake"], tmp_path, "compile")
        if primary_failure:
            assert caught.value is primary
            assert any(
                "_ForeignHostTransportFault" in note
                for note in primary.__notes__
            )
        else:
            assert "receipt cleanup failed" in str(caught.value)
            assert caught.value.__cause__ is fault
    finally:
        monkeypatch.setattr(Path, "unlink", original_unlink)
        for report in tmp_path.glob("host-c-stage-rss-*"):
            report.unlink()


@pytest.mark.parametrize(
    "boundary",
    [
        "compiler",
        "scratch",
        "resource-tool",
        "canonical",
        "rss-read",
        "artifact-read",
    ],
)
def test_host_c_preflight_contains_unexpected_foreign_dependency_failures(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    boundary: str,
) -> None:
    """Foreign ordinary dependency faults must reject before host-C admission."""
    fault = _ForeignHostTransportFault("foreign preflight details")

    def fail(*_args: object, **_kwargs: object) -> None:
        raise fault

    if boundary == "compiler":
        original = Path.is_file

        def compiler_probe(path: Path) -> bool:
            if path == host_c_oracle._PINNED_CLANG:
                raise fault
            return original(path)

        monkeypatch.setattr(Path, "is_file", compiler_probe)
        action = host_c_oracle._require_local_scratch_root
    elif boundary == "scratch":
        original_lstat = Path.lstat

        def scratch_probe(path: Path) -> os.stat_result:
            if path == host_c_oracle._TEMP:
                raise fault
            return original_lstat(path)

        monkeypatch.setattr(Path, "lstat", scratch_probe)
        action = host_c_oracle._require_local_scratch_root
    elif boundary == "resource-tool":
        monkeypatch.setattr(host_c_oracle.shutil, "which", fail)
        action = lambda: host_c_oracle._system_tool("prlimit")
    elif boundary == "canonical":
        monkeypatch.setattr(generate, "generate", fail)
        identity = generate.ChallengeIdentity(
            "arithmetic-dag", 1, 7, PROFILE, NODES
        )
        action = lambda: host_c_oracle._generate_canonical(
            identity, scope="reference"
        )
    elif boundary == "rss-read":
        monkeypatch.setattr(evidence, "read_bounded_regular", fail)
        action = lambda: host_c_oracle._read_stage_rss(tmp_path / "rss.txt")
    else:
        monkeypatch.setattr(evidence, "read_bounded_regular", fail)
        action = lambda: host_c_oracle._read_reference_executable(tmp_path)
    with pytest.raises(host_c_oracle.HostOracleError) as caught:
        action()
    assert caught.value.__cause__ is fault


class _ForeignHostStat:
    """A substituted filesystem receipt must not supply identity fields."""

    def __getattribute__(self, name: str) -> object:
        if name.startswith("st_"):
            pytest.fail("foreign host-C stat field was accessed")
        return super().__getattribute__(name)


@pytest.mark.parametrize("phase", ["compiler-flag", "scratch-stat"])
def test_host_c_scratch_preflight_requires_native_host_receipts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, phase: str
) -> None:
    """Only native compiler presence and physical scratch metadata admit work."""
    compiler = tmp_path / "compiler"
    compiler.write_bytes(b"pinned test executable")
    scratch = tmp_path / "scratch"
    scratch.mkdir()
    original_is_file = Path.is_file
    original_lstat = Path.lstat

    def forged_file(path: Path) -> bool:
        if phase == "compiler-flag" and path == compiler:
            return cast("bool", cast("object", 1))
        return original_is_file(path)

    def forged_stat(path: Path) -> os.stat_result:
        if phase == "scratch-stat" and path == scratch:
            return cast("os.stat_result", cast("object", _ForeignHostStat()))
        return original_lstat(path)

    monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", compiler)
    monkeypatch.setattr(host_c_oracle, "_TEMP", scratch)
    monkeypatch.setattr(Path, "is_file", forged_file)
    monkeypatch.setattr(Path, "lstat", forged_stat)
    with pytest.raises(
        host_c_oracle.HostOracleError, match=r"compiler|physical"
    ):
        host_c_oracle._require_local_scratch_root()


@pytest.mark.parametrize("phase", ["tool-stat", "executable-flag"])
def test_host_c_tool_preflight_requires_native_host_receipts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, phase: str
) -> None:
    """Forged stat or executable access receipts cannot authorize host-C tools."""
    tool = tmp_path / "tool"
    tool.write_bytes(b"dummy executable")
    tool.chmod(0o755)
    original_lstat = Path.lstat
    original_access = host_c_oracle.os.access

    def forged_stat(path: Path) -> os.stat_result:
        if phase == "tool-stat" and path == tool:
            return cast("os.stat_result", cast("object", _ForeignHostStat()))
        return original_lstat(path)

    def forged_access(path: str, mode: int) -> bool:
        if phase == "executable-flag" and path == str(tool):
            return cast("bool", cast("object", 1))
        return original_access(path, mode)

    monkeypatch.setattr(
        host_c_oracle.shutil, "which", lambda *_args, **_kwargs: str(tool)
    )
    monkeypatch.setattr(Path, "lstat", forged_stat)
    monkeypatch.setattr(host_c_oracle.os, "access", forged_access)
    with pytest.raises(
        host_c_oracle.HostOracleError, match=r"inspection|executable"
    ):
        host_c_oracle._system_tool(host_c_oracle.RESOURCE_LIMIT_TOOL)


@pytest.mark.parametrize("route", ["replay", "rebuild", "measure"])
def test_host_c_direct_calls_reject_suppressed_workspace_body(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, route: str
) -> None:
    """A substitute workspace exit cannot hide failed native replay evidence."""
    failure = host_c_oracle.HostOracleError("injected source write rejection")
    exited = False

    class SuppressingWorkspace:
        def __enter__(self) -> Path:
            return tmp_path

        def __exit__(self, *_args: object) -> bool:
            nonlocal exited
            exited = True
            return True

    def forbidden_source_write(*_args: object) -> None:
        raise failure

    identity = generate.ChallengeIdentity(
        family=_case()["family"],
        version=_case()["version"],
        seed=_case()["seed"],
        profile=PROFILE,
        nodes=NODES,
    )
    with monkeypatch.context() as context:
        context.setattr(
            host_c_oracle, "_native_workspace", lambda _: SuppressingWorkspace()
        )
        context.setattr(
            host_c_oracle, "_write_canonical_source", forbidden_source_write
        )
        if route == "replay":
            with pytest.raises(host_c_oracle.HostOracleError) as captured:
                _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
        elif route == "rebuild":
            with pytest.raises(host_c_oracle.HostOracleError) as captured:
                _ = host_c_oracle.rebuild_reference(identity, "-O0")
        else:
            with pytest.raises(host_c_oracle.HostOracleError) as captured:
                _ = host_c_oracle.measure_reference(identity, "-O0")
    assert captured.value is failure
    assert exited


def test_host_c_direct_workspace_preserves_rejection_over_exit_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A second foreign context failure must not replace source rejection."""
    primary = host_c_oracle.HostOracleError(
        "original source verification failure"
    )
    secondary = OSError("injected foreign cleanup failure")

    class FailingWorkspace:
        def __enter__(self) -> Path:
            return tmp_path

        def __exit__(self, *_args: object) -> None:
            raise secondary

    def fail_source(*_args: object) -> None:
        raise primary

    with monkeypatch.context() as context:
        context.setattr(
            host_c_oracle, "_native_workspace", lambda _: FailingWorkspace()
        )
        context.setattr(host_c_oracle, "_write_canonical_source", fail_source)
        with pytest.raises(host_c_oracle.HostOracleError) as caught:
            _ = host_c_oracle.replay_one(_case(), PROFILE, _digest())
    assert caught.value is primary
    assert len(getattr(primary, "__notes__", [])) == 1
    assert "workspace cleanup also failed" in primary.__notes__[0]


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
@pytest.mark.parametrize(
    ("scenario", "diagnostic"),
    [
        ("invalid-mode", "unsupported host-C reference optimization mode"),
        ("bad-nodes", "positive integer nodes"),
        ("missing-clang", "pinned host-C compiler"),
        ("failed-generator", "regeneration dependency failed"),
    ],
)
def test_host_c_public_error_alias_cannot_replace_native_rejections(
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    scenario: str,
    diagnostic: str,
) -> None:
    """Foreign error aliases cannot change local verifier rejection types."""
    original = host_c_oracle.HostOracleError
    with monkeypatch.context() as patched:
        patched.setattr(host_c_oracle, "HostOracleError", replacement)
        if scenario == "missing-clang":
            patched.setattr(
                host_c_oracle,
                "_PINNED_CLANG",
                SimpleNamespace(is_file=lambda: False),
            )
        if scenario == "failed-generator":

            def denied_generate(_identity: object) -> None:
                raise RuntimeError("untrusted generator failure")

            patched.setattr(generate, "generate", denied_generate)
        if scenario == "invalid-mode":
            with pytest.raises(original, match=diagnostic):
                host_c_oracle.rebuild_reference(
                    cast("generate.ChallengeIdentity", object()), "-Oz"
                )
        elif scenario == "bad-nodes":
            with pytest.raises(original, match=diagnostic):
                host_c_oracle._bounded_nodes(0, limit=16, scope="test")
        elif scenario == "missing-clang":
            with pytest.raises(original, match=diagnostic):
                host_c_oracle._require_local_scratch_root()
        else:
            with pytest.raises(original, match=diagnostic):
                host_c_oracle._generate_canonical(
                    cast("generate.ChallengeIdentity", object()), scope="test"
                )


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
def test_host_c_public_error_alias_does_not_hide_native_cleanup_detail(
    monkeypatch: pytest.MonkeyPatch, replacement: object
) -> None:
    """Native cleanup error arguments survive changes to public class names."""
    original = host_c_oracle.HostOracleError
    error = original("native source cleanup failed")
    with monkeypatch.context() as patched:
        patched.setattr(host_c_oracle, "HostOracleError", replacement)
        assert (
            host_c_oracle._cleanup_error_detail(error)
            == "native source cleanup failed"
        )


@pytest.mark.parametrize("kind", ["file", "symlink"])
def test_host_c_scratch_rejects_rebound_directory_mode(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """A late stat provider cannot certify a non-directory scratch root."""
    compiler = tmp_path / "compiler"
    compiler.write_bytes(b"compiler")
    scratch = tmp_path / "scratch"
    if kind == "file":
        scratch.write_bytes(b"file")
    else:
        directory = tmp_path / "directory"
        directory.mkdir()
        scratch.symlink_to(directory, target_is_directory=True)
    monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", compiler)
    monkeypatch.setattr(host_c_oracle, "_TEMP", scratch)
    monkeypatch.setattr(
        host_c_oracle, "stat", SimpleNamespace(S_ISDIR=lambda _mode: True)
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="physical"):
        host_c_oracle._require_local_scratch_root()


def test_host_c_scratch_valid_root_ignores_late_directory_denial(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Real native scratch directories do not follow replaced predicates."""
    compiler = tmp_path / "compiler"
    compiler.write_bytes(b"compiler")
    scratch = tmp_path / "scratch"
    scratch.mkdir()
    monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", compiler)
    monkeypatch.setattr(host_c_oracle, "_TEMP", scratch)
    monkeypatch.setattr(
        host_c_oracle, "stat", SimpleNamespace(S_ISDIR=lambda _mode: False)
    )
    host_c_oracle._require_local_scratch_root()


@pytest.mark.parametrize("kind", ["directory", "symlink"])
def test_host_c_system_tool_rejects_rebound_regular_mode(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """A forged regular-file predicate cannot launch a foreign host tool."""
    utility = tmp_path / "utility"
    if kind == "directory":
        utility.mkdir()
    else:
        target = tmp_path / "real-utility"
        target.write_bytes(b"native")
        utility.symlink_to(target)
    monkeypatch.setattr(
        host_c_oracle.shutil, "which", lambda *_a, **_kw: str(utility)
    )
    monkeypatch.setattr(host_c_oracle.os, "access", lambda *_a, **_kw: True)
    monkeypatch.setattr(
        host_c_oracle, "stat", SimpleNamespace(S_ISREG=lambda _mode: True)
    )
    with pytest.raises(host_c_oracle.HostOracleError, match="physical"):
        host_c_oracle._system_tool("prlimit")


def test_host_c_system_tool_valid_file_ignores_late_regular_denial(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A changed public predicate cannot hide a physical executable."""
    utility = tmp_path / "utility"
    utility.write_bytes(b"native")
    utility.chmod(0o700)
    monkeypatch.setattr(
        host_c_oracle.shutil, "which", lambda *_a, **_kw: str(utility)
    )
    monkeypatch.setattr(
        host_c_oracle, "stat", SimpleNamespace(S_ISREG=lambda _mode: False)
    )
    assert host_c_oracle._system_tool("prlimit") == str(utility)


@pytest.mark.parametrize("kind", ["file", "symlink"])
def test_host_c_workspace_rejects_rebound_directory_mode_before_scan(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str
) -> None:
    """A forged workspace directory must not reach an untrusted directory scan."""
    root = tmp_path / "scratch"
    root.mkdir()
    workspace = root / "arena-host-c-oracle-forged"
    if kind == "file":
        workspace.write_bytes(b"preserve")
    else:
        outside = tmp_path / "outside"
        outside.mkdir()
        workspace.symlink_to(outside, target_is_directory=True)
    monkeypatch.setattr(host_c_oracle, "_TEMP", root)
    monkeypatch.setattr(
        host_c_oracle, "stat", SimpleNamespace(S_ISDIR=lambda _mode: True)
    )

    def forbidden(*_args: object, **_kwargs: object) -> None:
        pytest.fail("nonphysical workspace reached inventory scan")

    monkeypatch.setattr(host_c_oracle.os, "scandir", forbidden)
    with pytest.raises(
        host_c_oracle.HostOracleError, match="physical directory"
    ):
        host_c_oracle._admit_native_workspace_receipt(
            str(workspace), prefix="arena-host-c-oracle-"
        )


def test_host_c_scratch_rejects_rebound_stat_result_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A false os.stat_result type cannot certify foreign scratch metadata."""
    compiler = tmp_path / "compiler"
    compiler.write_bytes(b"compiler")
    scratch = tmp_path / "scratch"
    scratch.mkdir()
    native_lstat = Path.lstat

    class ForeignStat:
        st_mode = 0o040755

    def replaced_lstat(path: Path) -> object:
        return ForeignStat() if path == scratch else native_lstat(path)

    monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", compiler)
    monkeypatch.setattr(host_c_oracle, "_TEMP", scratch)
    monkeypatch.setattr(Path, "lstat", replaced_lstat)
    monkeypatch.setattr(host_c_oracle.os, "stat_result", ForeignStat)
    with pytest.raises(host_c_oracle.HostOracleError, match="metadata"):
        host_c_oracle._require_local_scratch_root()


@pytest.mark.parametrize("boundary", ["compiler", "tool-access", "tool-name"])
def test_host_c_preflight_rejects_foreign_receipts_under_replaced_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, boundary: str
) -> None:
    """A late public type helper must not certify native host preflight."""
    tool = tmp_path / "physical-tool"
    tool.write_bytes(b"physical")
    tool.chmod(0o700)
    workspace = tmp_path / "scratch"
    workspace.mkdir()
    native_type = type
    foreign: object = (
        1 if boundary != "tool-name" else _ForeignNativeWorkspaceText(str(tool))
    )
    monkeypatch.setattr(
        host_c_oracle,
        "type",
        lambda item: (
            (bool if boundary != "tool-name" else str)
            if item is foreign
            else native_type(item)
        ),
        raising=False,
    )
    if boundary == "compiler":
        monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", tool)
        monkeypatch.setattr(host_c_oracle, "_TEMP", workspace)
        native_is_file = Path.is_file
        monkeypatch.setattr(
            Path,
            "is_file",
            lambda path: 1 if path == tool else native_is_file(path),
        )
        with pytest.raises(host_c_oracle.HostOracleError, match="presence"):
            host_c_oracle._require_local_scratch_root()
    else:
        monkeypatch.setattr(
            host_c_oracle.shutil,
            "which",
            lambda *_a, **_kw: (
                foreign if boundary == "tool-name" else str(tool)
            ),
        )
        if boundary == "tool-access":
            monkeypatch.setattr(
                host_c_oracle.os, "access", lambda *_a, **_kw: 1
            )
        with pytest.raises(
            host_c_oracle.HostOracleError, match=r"access|invalid executable"
        ):
            host_c_oracle._system_tool("prlimit")


@pytest.mark.parametrize("boundary", ["workspace", "rss-tuple"])
def test_host_c_owned_receipt_rejects_rebound_type_helper(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, boundary: str
) -> None:
    """Foreign context or descriptor receipts cannot forge native class checks."""
    native_type = type
    if boundary == "workspace":
        root = tmp_path / "scratch"
        root.mkdir()
        child = root / "arena-host-c-oracle-owned"
        child.mkdir()
        foreign: object = _ForeignNativeWorkspaceText(str(child))
        monkeypatch.setattr(host_c_oracle, "_TEMP", root)
        monkeypatch.setattr(
            host_c_oracle,
            "type",
            lambda item: str if item is foreign else native_type(item),
            raising=False,
        )
        with pytest.raises(
            host_c_oracle.HostOracleError, match="invalid path receipt"
        ):
            host_c_oracle._admit_native_workspace_receipt(
                cast("str", foreign), prefix="arena-host-c-oracle-"
            )
    else:
        file = tmp_path / "host-c-stage-rss-owned.txt"
        file.write_bytes(b"receipt")
        fd = os.open(file, os.O_RDONLY)
        try:

            class ForeignTuple(tuple[int, str]):
                pass

            foreign = ForeignTuple((fd, str(file)))
            monkeypatch.setattr(
                host_c_oracle,
                "type",
                lambda item: tuple if item is foreign else native_type(item),
                raising=False,
            )
            with pytest.raises(
                host_c_oracle.HostOracleError, match="temporary receipt"
            ):
                host_c_oracle._admit_rss_temporary_receipt(foreign, tmp_path)
        finally:
            os.close(fd)


@pytest.mark.parametrize(
    "boundary", ["compiler", "tool", "workspace", "rss-tuple"]
)
def test_host_c_native_receipts_ignore_rebound_type_helper(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, boundary: str
) -> None:
    """Native file and workspace evidence survive public type alias drift."""
    monkeypatch.setattr(
        host_c_oracle, "type", lambda _item: object, raising=False
    )
    if boundary == "compiler":
        compiler = tmp_path / "compiler"
        compiler.write_bytes(b"compiler")
        scratch = tmp_path / "scratch"
        scratch.mkdir()
        monkeypatch.setattr(host_c_oracle, "_PINNED_CLANG", compiler)
        monkeypatch.setattr(host_c_oracle, "_TEMP", scratch)
        host_c_oracle._require_local_scratch_root()
    elif boundary == "tool":
        utility = tmp_path / "utility"
        utility.write_bytes(b"utility")
        utility.chmod(0o700)
        monkeypatch.setattr(
            host_c_oracle.shutil, "which", lambda *_a, **_kw: str(utility)
        )
        assert host_c_oracle._system_tool("prlimit") == str(utility)
    elif boundary == "workspace":
        root = tmp_path / "scratch"
        root.mkdir()
        directory = root / "arena-host-c-oracle-native"
        directory.mkdir()
        monkeypatch.setattr(host_c_oracle, "_TEMP", root)
        assert (
            host_c_oracle._admit_native_workspace_receipt(
                str(directory), prefix="arena-host-c-oracle-"
            )
            == directory
        )
    else:
        file = tmp_path / "host-c-stage-rss-native.txt"
        file.write_bytes(b"receipt")
        fd = os.open(file, os.O_RDONLY)
        try:
            assert host_c_oracle._admit_rss_temporary_receipt(
                (fd, str(file)), tmp_path
            ) == (fd, str(file))
        finally:
            os.close(fd)
