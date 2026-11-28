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
#   - Deterministic arena input descriptor-substitution regressions.
# - Must-Not:
#   - Claim atomic snapshots or authenticate study producer identity.
# - Allows:
#   - Inputs: temporary JSON files and injected POSIX pathname races.
#   - Outputs: stable byte checks and typed fail-closed CLI admission.
#   - Side effects: test-local ordinary, linked, and FIFO file replacement.
# - Split-When:
#   - A platform-specific study reader needs independent host conformance.
# - Merge-When:
#   - All arena input-file trust tests share one owner.
# - Summary:
#   - Proves descriptor identity and nonblocking FIFO substitution rejection.
# - Description:
#   - Covers pre-open, mid-read, post-read and truncated stream drift.
# - Usage:
#   - `pytest benchmarks/arena/tests/test_study_file.py`.
# - Defaults:
#   - Any detected race yields no admitted report.
#

"""Arena JSON input file read hardening fixtures, not performance evidence."""

from __future__ import annotations

from contextlib import contextmanager
import errno
import io
import json
from pathlib import Path
import sys
from typing import Any
from typing import Never
from typing import Self
from typing import TYPE_CHECKING
from typing import cast
from typing import override

import pytest

from benchmarks.arena import analyze
from benchmarks.arena import evidence
from benchmarks.arena import study_file
from benchmarks.arena.tests.test_evidence import sample_study

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterator
    import os
    from typing import BinaryIO


STABLE_INPUT = "source.json"
STUDY_SAMPLE = b"staged"
INVALID_UTF8 = b"invalid-\xff-utf8"
SUBSTITUTED = "other.json"
CHANGED_OPEN = "changed between path and open"
CHANGED_READ = "changed during read"
SHORT_READ = "ended before declared file size"
SECOND_FSTAT = 2


def _study(path: Path) -> str:
    document = json.dumps(sample_study(path.parent), sort_keys=True)
    _ = path.write_text(document, encoding="utf-8")
    return document


def test_unchanged_regular_study_retains_original_json_bytes(
    tmp_path: Path,
) -> None:
    """The new reader preserves successful legacy input byte-for-byte."""
    path = tmp_path / STABLE_INPUT
    original = _study(path)
    assert analyze.read_input(path) == original
    assert study_file.read_study_bytes(
        path,
        limit=analyze.MAX_INPUT_BYTES,
    ) == original.encode("utf-8")


@pytest.mark.parametrize(
    "invalid_limit",
    [
        0,
        -1,
        False,
        True,
        None,
        "16",
        float("nan"),
        float("inf"),
        16 * 1024 * 1024 + 1,
    ],
)
def test_invalid_direct_study_budget_rejects_before_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    invalid_limit: object,
) -> None:
    """Malformed budgets never bypass limits or reach filesystem I/O."""
    attempted_open = False

    def forbidden(*args: object, **kwargs: object) -> object:
        nonlocal attempted_open
        _ = (args, kwargs)
        attempted_open = True
        message = "invalid direct budget reached file admission"
        raise AssertionError(message)

    monkeypatch.setattr(study_file, "_admit_path", forbidden)
    with pytest.raises(study_file.StudyFileError, match="byte limit"):
        _ = study_file.read_study_bytes(
            tmp_path / "does-not-exist", limit=cast("int", invalid_limit)
        )
    assert not attempted_open


@pytest.mark.parametrize(
    "invalid_limit", [16 * 1024 * 1024 + 1, 32 * 1024 * 1024]
)
def test_study_reader_cannot_raise_source_cap_through_public_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    invalid_limit: int,
) -> None:
    """A replaced public budget must not admit over-16-MiB study reads."""
    monkeypatch.setattr(study_file, "MAX_STUDY_BYTES", 64 * 1024 * 1024)

    def forbidden_path(*args: object, **kwargs: object) -> object:
        _ = (args, kwargs)
        pytest.fail("oversized study cap reached filesystem admission")

    monkeypatch.setattr(study_file, "_admit_path", forbidden_path)
    with pytest.raises(study_file.StudyFileError, match="byte limit"):
        study_file.read_study_bytes(
            tmp_path / "irrelevant.json", limit=invalid_limit
        )


def test_study_reader_cannot_lower_source_cap_through_public_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Original bounded input stays valid after a public budget substitution."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    monkeypatch.setattr(study_file, "MAX_STUDY_BYTES", 1)
    assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


@pytest.mark.parametrize("forged_descriptor", [2**31, 2**40])
def test_study_reader_cannot_raise_native_descriptor_cap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    forged_descriptor: int,
) -> None:
    """Changing a public cap cannot authorize a non-C-int OS descriptor."""
    monkeypatch.setattr(study_file, "MAX_NATIVE_DESCRIPTOR", 2**63)
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    reached_procfs = False

    def forged_open(_path: Path, _flags: int) -> int:
        return forged_descriptor

    def forbidden_readlink(_path: str) -> str:
        nonlocal reached_procfs
        reached_procfs = True
        pytest.fail("oversized descriptor reached procfs")

    monkeypatch.setattr(study_file.os, "open", forged_open)
    monkeypatch.setattr(study_file.os, "readlink", forbidden_readlink)
    with pytest.raises(study_file.StudyFileError, match="raw descriptor"):
        study_file.read_study_bytes(path, limit=1024)
    assert not reached_procfs


def test_study_reader_cannot_lower_native_descriptor_cap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A valid native descriptor remains usable after public cap changes."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    monkeypatch.setattr(study_file, "MAX_NATIVE_DESCRIPTOR", 0)
    assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


def test_exact_declared_study_budget_still_reads_normal_file(
    tmp_path: Path,
) -> None:
    """Positive bounded limits admit exact ordinary byte lengths."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    assert (
        study_file.read_study_bytes(path, limit=len(STUDY_SAMPLE))
        == STUDY_SAMPLE
    )
    assert (
        study_file.read_study_bytes(path, limit=study_file.MAX_STUDY_BYTES)
        == STUDY_SAMPLE
    )
    with pytest.raises(study_file.StudyFileError, match="exceeds"):
        _ = study_file.read_study_bytes(path, limit=len(STUDY_SAMPLE) - 1)


@pytest.mark.parametrize("missing_parent", [False, True])
def test_direct_study_reader_and_analyzer_type_missing_paths(
    tmp_path: Path,
    *,
    missing_parent: bool,
) -> None:
    """Unavailable input cannot leak host path errors to a direct caller."""
    path = tmp_path / "missing"
    if missing_parent:
        path /= STABLE_INPUT
    with pytest.raises(study_file.StudyFileError, match="access") as reader:
        _ = study_file.read_study_bytes(path, limit=1024)
    assert isinstance(reader.value.__cause__, FileNotFoundError)
    with pytest.raises(analyze.ArenaError, match="access") as analyzer:
        _ = analyze.read_input(path)
    assert isinstance(analyzer.value.__cause__, study_file.StudyFileError)


def test_direct_reader_types_invalid_path_argument() -> None:
    """A foreign pathname is rejected before reaching filesystem operations."""
    with pytest.raises(study_file.StudyFileError, match="exact native Path"):
        _ = study_file.read_study_bytes(cast("Path", "not-a-path"), limit=1024)


def test_direct_reader_rejects_redirected_path_subclass_before_access(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged path cannot describe one file while reading another file."""
    claimed = tmp_path / "claimed.json"
    alternate = tmp_path / "alternate.json"
    _ = claimed.write_bytes(b"claimed")
    _ = alternate.write_bytes(b"alternate")

    class RedirectedPath(type(tmp_path)):
        def __fspath__(self) -> str:
            return str(alternate)

    forged = RedirectedPath(claimed)
    assert str(forged) == str(claimed)
    assert forged.__fspath__() == str(alternate)

    def forbidden_admission(*args: object, **kwargs: object) -> object:
        _ = (args, kwargs)
        message = "forged path reached filesystem access"
        raise AssertionError(message)

    monkeypatch.setattr(study_file, "_admit_path", forbidden_admission)
    with pytest.raises(study_file.StudyFileError, match="exact native Path"):
        _ = study_file.read_study_bytes(forged, limit=1024)


def test_direct_analyzer_types_invalid_utf8_input(tmp_path: Path) -> None:
    """Uninterpretable bytes cannot escape the arena input error type."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(INVALID_UTF8)
    assert study_file.read_study_bytes(path, limit=1024) == INVALID_UTF8
    with pytest.raises(analyze.ArenaError, match="UTF-8") as result:
        _ = analyze.read_input(path)
    assert isinstance(result.value.__cause__, UnicodeDecodeError)


def _same_length_study_rewrite(path: Path) -> None:
    contents = path.read_text(encoding="utf-8")
    document = json.loads(contents)
    old = document["study"]["id"]
    document["study"]["id"] = ("z" if old[0] != "z" else "y") + old[1:]
    changed = json.dumps(document, sort_keys=True)
    assert len(changed.encode("utf-8")) == len(contents.encode("utf-8"))
    _ = path.write_text(changed, encoding="utf-8")


@pytest.mark.parametrize("cli", ["analyze", "evidence"])
def test_cli_rechecks_study_after_analysis_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    cli: str,
) -> None:
    """Same-size study rewrites after completed analysis cannot publish."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_analyze = analyze.analyze

    def rewrite_after_analysis(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_analyze(*args, **kwargs)
        _same_length_study_rewrite(path)
        return report

    monkeypatch.setattr(analyze, "analyze", rewrite_after_analysis)
    entry = analyze.main if cli == "analyze" else evidence.main
    args = ["arena", str(path)]
    if cli == "evidence":
        args.extend(("--root", str(tmp_path)))
    monkeypatch.setattr(sys, "argv", args)
    with pytest.raises(SystemExit, match="2"):
        entry()
    output = capsys.readouterr()
    assert not output.out
    assert "study input changed" in output.err


def test_evidence_cli_rechecks_study_mutated_during_preflight(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Slow evidence validation cannot reattribute a replaced study."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_validate = evidence.validate_links

    def rewrite_after_preflight(*args: Any, **kwargs: Any) -> dict[str, Any]:
        result = original_validate(*args, **kwargs)
        _same_length_study_rewrite(path)
        return result

    monkeypatch.setattr(evidence, "validate_links", rewrite_after_preflight)
    monkeypatch.setattr(
        sys, "argv", ["arena-evidence", str(path), "--root", str(tmp_path)]
    )
    with pytest.raises(SystemExit, match="2"):
        evidence.main()
    output = capsys.readouterr()
    assert not output.out
    assert "study input changed" in output.err


@pytest.mark.parametrize("cli", ["analyze", "evidence"])
@pytest.mark.parametrize("tamper", ["missing", "symlink"])
def test_cli_rechecks_study_path_after_analysis(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    cli: str,
    tamper: str,
) -> None:
    """Late missing and linked study paths cannot publish a stale report."""
    path = tmp_path / STABLE_INPUT
    original_bytes = _study(path).encode("utf-8")
    original_analyze = analyze.analyze

    def tamper_after_analysis(*args: Any, **kwargs: Any) -> dict[str, Any]:
        report = original_analyze(*args, **kwargs)
        path.unlink()
        if tamper == "symlink":
            target = tmp_path / SUBSTITUTED
            _ = target.write_bytes(original_bytes)
            path.symlink_to(target)
        return report

    monkeypatch.setattr(analyze, "analyze", tamper_after_analysis)
    entry = analyze.main if cli == "analyze" else evidence.main
    args = ["arena", str(path)]
    if cli == "evidence":
        args.extend(("--root", str(tmp_path)))
    monkeypatch.setattr(sys, "argv", args)
    with pytest.raises(SystemExit, match="2"):
        entry()
    output = capsys.readouterr()
    assert not output.out
    assert "arena" in output.err


class _FragmentedStudyStream:
    def __init__(self, stream: BinaryIO, *, premature_eof: bool) -> None:
        self.stream = stream
        self.premature_eof = premature_eof
        self.read_calls = 0

    def fileno(self) -> int:
        return self.stream.fileno()

    def read(self, count: int) -> bytes:
        self.read_calls += 1
        if self.premature_eof and self.read_calls > 1:
            return b""
        return self.stream.read(min(count, 7))

    def close(self) -> None:
        self.stream.close()


@pytest.mark.parametrize("premature_eof", [False, True])
def test_fragmented_study_reads_are_complete_or_fail_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    premature_eof: bool,
) -> None:
    """An ordinary short read cannot become a silently truncated study."""
    path = tmp_path / STABLE_INPUT
    expected = _study(path)
    original_open = study_file._open_study

    @contextmanager
    def fragmented_open(target: Path) -> Iterator[_FragmentedStudyStream]:
        with original_open(target) as stream:
            yield _FragmentedStudyStream(stream, premature_eof=premature_eof)

    monkeypatch.setattr(study_file, "_open_study", fragmented_open)
    if premature_eof:
        with pytest.raises(analyze.ArenaError, match=SHORT_READ):
            analyze.read_input(path)
    else:
        assert analyze.read_input(path) == expected


class _FaultyStudyStream:
    def __init__(
        self,
        stream: BinaryIO,
        *,
        error: type[Exception] | None,
        invalid: str | None,
    ) -> None:
        self.stream = stream
        self.error = error
        self.invalid = invalid

    def fileno(self) -> int:
        return self.stream.fileno()

    def read(self, count: int) -> object:
        if self.error is not None:
            message = "injected stream fault"
            raise self.error(message)
        if self.invalid == NONBINARY_CHUNK:
            return "forged text bytes"
        return b"x" * (count + 1)


NONBINARY_CHUNK = "text"


@pytest.mark.parametrize(
    "fault",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_study_stream_read_fault_preserves_typed_failure_and_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """A broken descriptor stream cannot escape arena's typed input boundary."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    @contextmanager
    def faulty_open(target: Path) -> Iterator[_FaultyStudyStream]:
        with original_open(target) as stream:
            yield _FaultyStudyStream(stream, error=fault, invalid=None)

    monkeypatch.setattr(study_file, "_open_study", faulty_open)
    with pytest.raises(
        analyze.ArenaError, match="stream read failed"
    ) as result:
        analyze.read_input(path)
    assert isinstance(result.value.__cause__, study_file.StudyFileError)
    assert isinstance(result.value.__cause__.__cause__, fault)


@pytest.mark.parametrize("invalid", [NONBINARY_CHUNK, "oversized"])
def test_study_reader_rejects_nonbyte_or_overlong_chunks(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    invalid: str,
) -> None:
    """A malicious reader cannot exceed its requested count or forge bytes."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    @contextmanager
    def invalid_open(target: Path) -> Iterator[_FaultyStudyStream]:
        with original_open(target) as stream:
            yield _FaultyStudyStream(stream, error=None, invalid=invalid)

    monkeypatch.setattr(study_file, "_open_study", invalid_open)
    with pytest.raises(analyze.ArenaError, match="invalid bytes"):
        analyze.read_input(path)


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux opened-descriptor path provenance is required",
)
def test_study_reader_rejects_transient_symlink_parent_equal_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A restored parent symlink cannot authorize an outside hard-link open."""
    root = tmp_path / "root"
    directory = root / "study"
    directory.mkdir(parents=True)
    path = directory / STABLE_INPUT
    original = b'{"schema_version": 1}'
    _ = path.write_bytes(original)
    outside = tmp_path / "outside-root"
    outside.mkdir()
    _ = study_file.os.link(path, outside / STABLE_INPUT)
    parked = root / "parked-study"
    actual_open = study_file.os.open
    swapped = False

    def redirect_parent_on_open(target: Path, flags: int) -> int:
        nonlocal swapped
        if target != path:
            return actual_open(target, flags)
        swapped = True
        directory.rename(parked)
        directory.symlink_to(outside, target_is_directory=True)
        try:
            return actual_open(target, flags)
        finally:
            directory.unlink()
            parked.rename(directory)

    monkeypatch.setattr(study_file.os, "open", redirect_parent_on_open)
    with pytest.raises(study_file.StudyFileError, match="opened path changed"):
        study_file.read_study_bytes(path, limit=1024)
    assert swapped
    assert path.read_bytes() == original
    assert (outside / STABLE_INPUT).read_bytes() == original


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux opened-descriptor path provenance is required",
)
def test_study_reader_rejects_post_read_same_inode_parent_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Post-open parent redirection must not pass same-inode lstat checks."""
    directory = tmp_path / "original"
    directory.mkdir()
    source = directory / STABLE_INPUT
    original = b'{"schema_version": 1}'
    _ = source.write_bytes(original)
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    _ = study_file.os.link(source, foreign / STABLE_INPUT)
    parked = tmp_path / "parked"
    original_read = study_file._read_complete
    swapped = False

    def redirect_after_read(stream: BinaryIO, *, size: int) -> bytes:
        nonlocal swapped
        content = original_read(stream, size=size)
        directory.rename(parked)
        directory.symlink_to(foreign, target_is_directory=True)
        swapped = True
        return content

    monkeypatch.setattr(study_file, "_read_complete", redirect_after_read)
    try:
        with pytest.raises(
            study_file.StudyFileError, match="arena input parent path changed"
        ):
            study_file.read_study_bytes(source, limit=1024)
    finally:
        if swapped:
            directory.unlink()
            parked.rename(directory)
    assert swapped
    assert source.read_bytes() == original
    assert (foreign / STABLE_INPUT).read_bytes() == original


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux opened-descriptor path provenance is required",
)
def test_study_reader_rejects_parent_directory_swap_with_same_inode_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A replaced directory cannot authorize its previous file identity."""
    directory = tmp_path / "original"
    directory.mkdir()
    source = directory / STABLE_INPUT
    original = b'{"schema_version": 1}'
    _ = source.write_bytes(original)
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    _ = study_file.os.link(source, foreign / STABLE_INPUT)
    parked = tmp_path / "parked"
    original_read = study_file._read_complete
    swapped = False

    def redirect_after_read(stream: BinaryIO, *, size: int) -> bytes:
        nonlocal swapped
        content = original_read(stream, size=size)
        directory.rename(parked)
        foreign.rename(directory)
        swapped = True
        return content

    monkeypatch.setattr(study_file, "_read_complete", redirect_after_read)
    try:
        with pytest.raises(
            study_file.StudyFileError,
            match="arena input parent directory changed",
        ):
            study_file.read_study_bytes(source, limit=1024)
    finally:
        if swapped:
            directory.rename(foreign)
            parked.rename(directory)
    assert swapped
    assert source.read_bytes() == original
    assert (foreign / STABLE_INPUT).read_bytes() == original


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux descriptor path preflight is required",
)
def test_study_reader_preserves_stable_parent_symlink(
    tmp_path: Path,
) -> None:
    """A stable source reached through a symlinked parent remains readable."""
    directory = tmp_path / "actual"
    directory.mkdir()
    source = directory / STABLE_INPUT
    _ = source.write_bytes(b'{"schema_version":1}')
    parent = tmp_path / "alias"
    parent.symlink_to(directory, target_is_directory=True)
    assert study_file.read_study_bytes(parent / STABLE_INPUT, limit=1024) == (
        source.read_bytes()
    )


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Linux opened-descriptor path provenance is required",
)
def test_study_reader_rejects_missing_fd_path_without_descriptor_leak(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A missing procfs descriptor path must fail closed and release the fd."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(b'{"schema_version":1}')
    actual_open = study_file.os.open
    actual_readlink = study_file.os.readlink
    opened: list[int] = []

    def capture_open(target: Path, flags: int) -> int:
        descriptor = actual_open(target, flags)
        opened.append(descriptor)
        return descriptor

    def reject_descriptor_path(target: str) -> str:
        if target.startswith("/proc/self/fd/"):
            raise OSError("simulated unavailable procfs")
        return actual_readlink(target)

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "open", capture_open)
        context.setattr(study_file.os, "readlink", reject_descriptor_path)
        with pytest.raises(
            study_file.StudyFileError, match="stream construction failed"
        ) as failure:
            study_file.read_study_bytes(path, limit=1024)
    assert len(opened) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        _ = study_file.os.fstat(opened[0])
    assert isinstance(failure.value.__cause__, OSError)


def test_file_replaced_between_lstat_and_descriptor_open_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Ordinary same-length replacement cannot impersonate admitted inode."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    staged = tmp_path / SUBSTITUTED
    _ = staged.write_bytes(path.read_bytes())
    real_open = study_file._open_study

    def replace_before_open(target: Path) -> BinaryIO:
        if target == path:
            _ = staged.replace(path)
        return real_open(target)

    monkeypatch.setattr(study_file, "_open_study", replace_before_open)
    with pytest.raises(analyze.ArenaError, match=CHANGED_OPEN):
        analyze.read_input(path)


@pytest.mark.skipif(
    not hasattr(study_file.os, "mkfifo")
    or not getattr(study_file.os, "O_NONBLOCK", 0),
    reason="FIFO injection needs POSIX nonblocking file opens",
)
def test_raced_fifo_never_blocks_study_reader(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Substituted named pipes are rejected after nonblocking open."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    def substitute_fifo(target: Path) -> BinaryIO:
        if target == path:
            target.unlink()
            mkfifo = getattr(study_file.os, "mkfifo", None)
            assert callable(mkfifo)
            mkfifo(path)
        return original_open(target)

    monkeypatch.setattr(study_file, "_open_study", substitute_fifo)
    with pytest.raises(analyze.ArenaError, match=CHANGED_OPEN):
        analyze.read_input(path)


def test_raced_symlink_is_rejected_by_no_follow_descriptor_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A linked leaf cannot bypass the regular-file gate."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    link_target = tmp_path / SUBSTITUTED
    _ = link_target.write_bytes(path.read_bytes())
    original_open = study_file._open_study

    def substitute_link(target: Path) -> BinaryIO:
        if target == path:
            target.unlink()
            target.symlink_to(link_target)
        return original_open(target)

    monkeypatch.setattr(study_file, "_open_study", substitute_link)
    with pytest.raises(
        analyze.ArenaError, match="stream access failed"
    ) as error:
        analyze.read_input(path)
    assert isinstance(error.value.__cause__, study_file.StudyFileError)
    assert isinstance(error.value.__cause__.__cause__, OSError)


def test_in_place_rewrite_during_descriptor_read_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An observed file-length increase cannot become a trusted JSON prefix."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_fstat = study_file.os.fstat
    calls = 0

    def write_before_final_stat(fd: int) -> study_file.os.stat_result:
        nonlocal calls
        calls += 1
        if calls == SECOND_FSTAT:
            with path.open("ab") as stream:
                _ = stream.write(b" ")
        return original_fstat(fd)

    monkeypatch.setattr(study_file.os, "fstat", write_before_final_stat)
    with pytest.raises(analyze.ArenaError, match=CHANGED_READ):
        analyze.read_input(path)


def test_reader_rejects_short_bytes_even_if_stat_claims_stable_identity(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Short input streams cannot silently supply a valid JSON prefix."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    actual_read = study_file._read_descriptor

    def truncate_result(
        target: Path,
        before: study_file.os.stat_result,
        *,
        limit: int,
    ) -> tuple[bytes, study_file.os.stat_result]:
        contents, status = actual_read(target, before, limit=limit)
        return contents[:-1], status

    monkeypatch.setattr(study_file, "_read_descriptor", truncate_result)
    with pytest.raises(analyze.ArenaError, match=SHORT_READ):
        analyze.read_input(path)


def test_standalone_and_evidence_cli_reject_raced_file_without_stdout(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Both CLI entrypoints refuse a substituted read before reporting."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_text(json.dumps(sample_study(tmp_path)), encoding="utf-8")
    real_open = study_file._open_study
    attempts = 0

    def swap_before_open(target: Path) -> BinaryIO:
        nonlocal attempts
        if target == path:
            attempts += 1
            replacement = tmp_path / f"alternate-{attempts}.json"
            _ = replacement.write_bytes(path.read_bytes())
            _ = replacement.replace(path)
        return real_open(target)

    monkeypatch.setattr(study_file, "_open_study", swap_before_open)
    for arguments, entry in (
        (["arena", str(path)], analyze.main),
        (["arena-evidence", str(path), "--root", str(tmp_path)], evidence.main),
    ):
        monkeypatch.setattr(sys, "argv", arguments)
        with pytest.raises(SystemExit, match="2"):
            entry()
        output = capsys.readouterr()
        assert not output.out
        assert CHANGED_OPEN in output.err


class _ForeignStudyDescriptor(int):
    """An integer subclass is not a native OS descriptor receipt."""


@pytest.mark.parametrize(
    "receipt",
    [False, True, -1, -17, 1 << 80, 2.0, "3", None, _ForeignStudyDescriptor(3)],
)
def test_raw_study_descriptor_requires_native_nonnegative_os_integer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Forged os.open receipts cannot reach procfs or close a foreign fd."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    attempted: list[str] = []
    native_readlink = study_file.os.readlink

    def return_forged_fd(_path: Path, _flags: int) -> int:
        return cast("int", receipt)

    def guarded_readlink(target: str) -> str:
        if target.startswith("/proc/self/fd/"):
            attempted.append("readlink")
            raise AssertionError("foreign raw fd reached procfs")
        return native_readlink(target)

    def forbidden(*_args: object, **_kwargs: object) -> None:
        attempted.append("descriptor operation")
        raise AssertionError("foreign raw fd reached an OS operation")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "open", return_forged_fd)
        context.setattr(study_file.os, "readlink", guarded_readlink)
        context.setattr(study_file.os, "fdopen", forbidden)
        context.setattr(study_file.os, "close", forbidden)
        with pytest.raises(study_file.StudyFileError, match="raw descriptor"):
            study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert not attempted


@pytest.mark.parametrize(
    "receipt",
    [False, True, -1, -17, 1 << 80, 2.0, "3", None, _ForeignStudyDescriptor(3)],
)
def test_study_stream_fileno_requires_native_nonnegative_os_integer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Forged fileno receipts cannot make fstat target a foreign descriptor."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study
    native_fstat = study_file.os.fstat
    attempted: list[object] = []

    @contextmanager
    def forged_open(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as stream:

            class ForgedReader:
                def fileno(self) -> int:
                    return cast("int", receipt)

                def read(self, _count: int) -> bytes:
                    raise AssertionError("unadmitted stream was read")

                def close(self) -> None:
                    stream.close()

            yield cast("BinaryIO", ForgedReader())

    def guarded_fstat(descriptor: int) -> os.stat_result:
        if (
            type(descriptor) is not int
            or descriptor < 0
            or descriptor > 2**31 - 1
        ):
            attempted.append(descriptor)
            raise AssertionError("foreign fileno reached fstat")
        return native_fstat(descriptor)

    with monkeypatch.context() as context:
        context.setattr(study_file, "_open_study", forged_open)
        context.setattr(study_file.os, "fstat", guarded_fstat)
        with pytest.raises(
            study_file.StudyFileError, match="stream descriptor"
        ):
            study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert not attempted


def test_study_stream_descriptor_switch_rejects_same_inode_alias(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A second valid FD for the same bytes cannot replace the read FD."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study
    # Two real descriptors to the same inode have identical fstat identities.
    alternate = study_file.os.open(path, study_file.os.O_RDONLY)
    calls = 0

    @contextmanager
    def switched_open(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as stream:

            class SwitchedReader:
                def fileno(self) -> int:
                    nonlocal calls
                    calls += 1
                    return stream.fileno() if calls == 1 else alternate

                def read(self, count: int) -> bytes:
                    return stream.read(count)

                def close(self) -> None:
                    stream.close()

            yield cast("BinaryIO", SwitchedReader())

    try:
        monkeypatch.setattr(study_file, "_open_study", switched_open)
        with pytest.raises(
            study_file.StudyFileError, match="descriptor changed"
        ):
            study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    finally:
        study_file.os.close(alternate)
    assert calls == 2


@pytest.mark.parametrize(
    "fault", [OSError, ValueError, RuntimeError, TypeError, AttributeError]
)
def test_study_stream_construction_failure_closes_raw_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """An untrusted fdopen failure must be typed and release its raw fd."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    opened: list[int] = []
    actual_open = study_file.os.open

    def capture_open(target: Path, flags: int) -> int:
        fd = actual_open(target, flags)
        opened.append(fd)
        return fd

    def reject_stream(*args: object, **kwargs: object) -> BinaryIO:
        del args, kwargs
        raise fault("injected stream constructor fault")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "open", capture_open)
        context.setattr(study_file.os, "fdopen", reject_stream)
        with pytest.raises(
            analyze.ArenaError, match="arena input stream construction failed"
        ) as captured:
            _ = analyze.read_input(path)
    assert len(opened) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        _ = study_file.os.fstat(opened[0])
    assert isinstance(captured.value.__cause__, study_file.StudyFileError)
    assert type(captured.value.__cause__.__cause__) is fault


def test_study_stream_construction_preserves_primary_when_close_fails(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A failed raw-fd close adds evidence without masking a failed open."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    actual_close = study_file.os.close
    closed: list[int] = []

    def reject_stream(*args: object, **kwargs: object) -> BinaryIO:
        del args, kwargs
        raise RuntimeError("primary fdopen error")

    def fail_after_closing(descriptor: int) -> None:
        actual_close(descriptor)
        closed.append(descriptor)
        raise ValueError("secondary descriptor close error")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "fdopen", reject_stream)
        context.setattr(study_file.os, "close", fail_after_closing)
        with pytest.raises(
            analyze.ArenaError, match="arena input stream construction failed"
        ) as captured:
            _ = analyze.read_input(path)
    assert len(closed) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        _ = study_file.os.fstat(closed[0])
    admitted_error = captured.value.__cause__
    assert isinstance(admitted_error, study_file.StudyFileError)
    primary = admitted_error.__cause__
    assert isinstance(primary, RuntimeError)
    assert str(primary) == "primary fdopen error"
    assert primary.__notes__ == ["arena input descriptor cleanup also failed"]


def test_study_reader_rejects_suppressed_close_receipt_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign context exit cannot swallow a failed completed-read receipt."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    class ForgedCloseStream:
        def __init__(self, backing: BinaryIO) -> None:
            self.backing = backing

        def fileno(self) -> int:
            return self.backing.fileno()

        def read(self, count: int) -> bytes:
            return self.backing.read(count)

        def close(self) -> None:
            return cast("None", 1)

    @contextmanager
    def masking_open(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as backing:
            try:
                yield cast("BinaryIO", ForgedCloseStream(backing))
            except study_file.StudyFileError:
                # A substituted context manager tries to convert a failed
                # close receipt into a successful study-file admission.
                pass

    monkeypatch.setattr(study_file, "_open_study", masking_open)
    with pytest.raises(study_file.StudyFileError, match="close completion"):
        _ = study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)


def test_study_reader_rejects_suppressed_read_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A context that swallows an early read failure cannot publish bytes."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study
    rejected = study_file.StudyFileError("injected primary read failure")

    @contextmanager
    def masking_open(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as stream:
            try:
                yield stream
            except study_file.StudyFileError:
                pass

    def fail_read(_stream: BinaryIO, *, size: int) -> bytes:
        del size
        raise rejected

    monkeypatch.setattr(study_file, "_open_study", masking_open)
    monkeypatch.setattr(study_file, "_read_complete", fail_read)
    with pytest.raises(
        study_file.StudyFileError, match="primary read"
    ) as caught:
        _ = study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert caught.value is rejected


@pytest.mark.parametrize("receipt", [False, True, 0, 1, "closed", b"closed"])
def test_study_reader_requires_native_close_completion(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A false completion from read-stream close cannot admit source bytes."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study
    close_calls = 0

    class ForgedCloseStream:
        def __init__(self, stream: BinaryIO) -> None:
            self.stream = stream

        def fileno(self) -> int:
            return self.stream.fileno()

        def read(self, count: int) -> bytes:
            return self.stream.read(count)

        def close(self) -> None:
            nonlocal close_calls
            close_calls += 1
            return cast("None", receipt)

    @contextmanager
    def forged_close(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as backing:
            yield cast("BinaryIO", ForgedCloseStream(backing))

    monkeypatch.setattr(study_file, "_open_study", forged_close)
    with pytest.raises(study_file.StudyFileError, match="close completion"):
        _ = study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert close_calls == 1


@pytest.mark.parametrize(
    "fault", [OSError, ValueError, RuntimeError, TypeError, AttributeError]
)
def test_study_stream_close_failure_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: type[Exception],
) -> None:
    """Read-complete stream cleanup failures cannot escape typed admission."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    @contextmanager
    def fail_close(target: Path) -> Iterator[BinaryIO]:
        with original_open(target) as stream:
            yield stream
        raise fault("injected study stream close failure")

    monkeypatch.setattr(study_file, "_open_study", fail_close)
    with pytest.raises(
        study_file.StudyFileError, match="stream access failed"
    ) as error:
        study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert type(error.value.__cause__) is fault


def test_study_stream_close_does_not_hide_primary_read_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A simultaneous read and close fault must retain primary rejection."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    @contextmanager
    def fail_close(target: Path) -> Iterator[BinaryIO]:
        try:
            with original_open(target) as stream:
                yield stream
        finally:
            raise ValueError("secondary study stream close error")

    def fail_read(stream: BinaryIO, *, size: int) -> bytes:
        _ = stream, size
        raise study_file.StudyFileError("primary study read failure")

    monkeypatch.setattr(study_file, "_open_study", fail_close)
    monkeypatch.setattr(study_file, "_read_complete", fail_read)
    with pytest.raises(
        study_file.StudyFileError, match="primary study read failure"
    ) as error:
        study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert error.value.__notes__ == ["arena input stream cleanup also failed"]


class _UnsafeStudyCloseError(ValueError):
    """A foreign cleanup fault whose string conversion must never run."""

    def __str__(self) -> str:
        raise AssertionError("unsafe descriptor cleanup formatting invoked")


def test_study_descriptor_cleanup_avoids_foreign_error_formatters(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Descriptor close faults cannot mask the primary constructor error."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    real_close = study_file.os.close
    closed: list[int] = []

    def invalid_stream(*args: object, **kwargs: object) -> BinaryIO:
        del args, kwargs
        raise RuntimeError("primary stream constructor failed")

    def hostile_close(descriptor: int) -> None:
        real_close(descriptor)
        closed.append(descriptor)
        raise _UnsafeStudyCloseError("unsafe close formatter")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "fdopen", invalid_stream)
        context.setattr(study_file.os, "close", hostile_close)
        with pytest.raises(
            study_file.StudyFileError, match="stream construction"
        ) as caught:
            study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert len(closed) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        study_file.os.fstat(closed[0])
    primary = caught.value.__cause__
    assert isinstance(primary, RuntimeError)
    assert str(primary) == "primary stream constructor failed"
    assert primary.__notes__ == ["arena input descriptor cleanup also failed"]


def test_study_stream_cleanup_avoids_foreign_error_formatters(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A hostile stream close cannot replace a failed bounded input read."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file._open_study

    @contextmanager
    def hostile_close(target: Path) -> Iterator[BinaryIO]:
        try:
            with original_open(target) as stream:
                yield stream
        finally:
            raise _UnsafeStudyCloseError("unsafe stream close formatter")

    def broken_read(stream: BinaryIO, *, size: int) -> bytes:
        del stream, size
        raise study_file.StudyFileError("primary bounded input read failed")

    monkeypatch.setattr(study_file, "_open_study", hostile_close)
    monkeypatch.setattr(study_file, "_read_complete", broken_read)
    with pytest.raises(
        study_file.StudyFileError, match="primary bounded"
    ) as caught:
        study_file.read_study_bytes(path, limit=analyze.MAX_INPUT_BYTES)
    assert caught.value.__notes__ == ["arena input stream cleanup also failed"]


def test_descriptor_cleanup_preserves_foreign_primary_add_note_override(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A hostile stream constructor cannot hijack secondary-note attachment."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_close = study_file.os.close
    closed: list[int] = []

    class ForeignOpenError(RuntimeError):
        @override
        def add_note(self, note: str) -> None:
            del note
            raise AssertionError("foreign primary add_note executed")

    failure = ForeignOpenError("primary fdopen failure")

    def reject_stream(*_args: object, **_kwargs: object) -> BinaryIO:
        raise failure

    def close_with_failure(descriptor: int) -> None:
        original_close(descriptor)
        closed.append(descriptor)
        raise OSError("secondary raw descriptor close failure")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "fdopen", reject_stream)
        context.setattr(study_file.os, "close", close_with_failure)
        with pytest.raises(
            study_file.StudyFileError, match="stream construction failed"
        ) as caught:
            _ = study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is failure
    assert failure.__notes__ == ["arena input descriptor cleanup also failed"]
    assert len(closed) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        _ = study_file.os.fstat(closed[0])


def test_stream_cleanup_preserves_foreign_primary_add_note_override(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign primary read errors survive secondary stream-close failures."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    actual_open = study_file._open_study

    class ForeignReadError(study_file.StudyFileError):
        @override
        def add_note(self, note: str) -> None:
            del note
            raise AssertionError("foreign primary add_note executed")

    failure = ForeignReadError("primary bounded read rejected")

    @contextmanager
    def open_with_failed_close(target: Path) -> Iterator[BinaryIO]:
        try:
            with actual_open(target) as stream:
                yield stream
        finally:
            raise ValueError("secondary bounded stream close failed")

    def reject_read(_stream: BinaryIO, *, size: int) -> bytes:
        del size
        raise failure

    with monkeypatch.context() as context:
        context.setattr(study_file, "_open_study", open_with_failed_close)
        context.setattr(study_file, "_read_complete", reject_read)
        with pytest.raises(
            study_file.StudyFileError, match="primary bounded"
        ) as caught:
            _ = study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value is failure
    assert failure.__notes__ == ["arena input stream cleanup also failed"]


def test_study_stream_constructor_failure_rejects_both_cli_routes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Neither operator may publish a report after stream setup fails."""
    path = tmp_path / STABLE_INPUT
    _study(path)

    def reject_stream(*args: object, **kwargs: object) -> BinaryIO:
        del args, kwargs
        raise RuntimeError("injected stream constructor fault")

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "fdopen", reject_stream)
        for arguments, entry in (
            (["arena", str(path)], analyze.main),
            (
                ["arena-evidence", str(path), "--root", str(tmp_path)],
                evidence.main,
            ),
        ):
            context.setattr(sys, "argv", arguments)
            with pytest.raises(SystemExit, match="2"):
                entry()
            output = capsys.readouterr()
            assert not output.out
            assert "arena input stream construction failed" in output.err


class _UnexpectedStudyError(Exception):
    """Unexpected dependency exceptions must not require string formatting."""

    def __str__(self) -> str:
        raise AssertionError("unexpected study dependency exception formatted")


@pytest.mark.parametrize("fault_class", [IndexError, _UnexpectedStudyError])
def test_unexpected_stream_read_error_stays_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_class: type[Exception],
) -> None:
    """Ordinary read faults retain their native cause and typed error."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    actual_open = study_file._open_study
    fault = fault_class("unusual read failure")

    @contextmanager
    def faulty_open(target: Path) -> Iterator[BinaryIO]:
        with actual_open(target) as stream:

            class UnusualReader:
                def fileno(self) -> int:
                    return stream.fileno()

                def read(self, _count: int) -> bytes:
                    raise fault

            yield cast("BinaryIO", UnusualReader())

    monkeypatch.setattr(study_file, "_open_study", faulty_open)
    with pytest.raises(
        study_file.StudyFileError, match="stream read failed"
    ) as caught:
        study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is fault


@pytest.mark.parametrize("fault_class", [IndexError, _UnexpectedStudyError])
def test_unexpected_stream_construction_closes_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_class: type[Exception],
) -> None:
    """Unexpected fdopen errors cannot leak a raw file descriptor."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_open = study_file.os.open
    opened: list[int] = []
    fault = fault_class("unusual stream constructor failure")

    def track_open(target: Path, flags: int) -> int:
        descriptor = original_open(target, flags)
        opened.append(descriptor)
        return descriptor

    def broken_fdopen(*_args: object, **_kwargs: object) -> BinaryIO:
        raise fault

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "open", track_open)
        context.setattr(study_file.os, "fdopen", broken_fdopen)
        with pytest.raises(
            study_file.StudyFileError, match="stream construction failed"
        ) as caught:
            study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is fault
    assert len(opened) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        study_file.os.fstat(opened[0])


@pytest.mark.parametrize("fault_class", [IndexError, _UnexpectedStudyError])
def test_unexpected_close_preserves_primary_read_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_class: type[Exception],
) -> None:
    """Secondary cleanup faults cannot mask rejected study bytes."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    actual_open = study_file._open_study
    primary = study_file.StudyFileError("primary study read rejection")
    secondary = fault_class("secondary stream close failure")

    @contextmanager
    def broken_close(target: Path) -> Iterator[BinaryIO]:
        try:
            with actual_open(target) as stream:
                yield stream
        finally:
            raise secondary

    def broken_read(_stream: BinaryIO, *, size: int) -> bytes:
        del size
        raise primary

    monkeypatch.setattr(study_file, "_open_study", broken_close)
    monkeypatch.setattr(study_file, "_read_complete", broken_read)
    with pytest.raises(
        study_file.StudyFileError, match="primary study"
    ) as caught:
        study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value is primary
    assert primary.__notes__ == ["arena input stream cleanup also failed"]


@pytest.mark.parametrize("fault_class", [IndexError, _UnexpectedStudyError])
def test_unexpected_descriptor_close_preserves_constructor_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_class: type[Exception],
) -> None:
    """Raw descriptor close faults retain the primary fdopen cause."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    original_close = study_file.os.close
    opened: list[int] = []
    primary = RuntimeError("primary stream constructor error")
    secondary = fault_class("secondary raw descriptor close failure")

    def broken_fdopen(*_args: object, **_kwargs: object) -> BinaryIO:
        raise primary

    def broken_close(descriptor: int) -> None:
        original_close(descriptor)
        opened.append(descriptor)
        raise secondary

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "fdopen", broken_fdopen)
        context.setattr(study_file.os, "close", broken_close)
        with pytest.raises(
            study_file.StudyFileError, match="stream construction failed"
        ) as caught:
            study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is primary
    assert primary.__notes__ == ["arena input descriptor cleanup also failed"]
    assert len(opened) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        study_file.os.fstat(opened[0])


@pytest.mark.parametrize("fault_class", [IndexError, _UnexpectedStudyError])
def test_unexpected_path_stat_error_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_class: type[Exception],
) -> None:
    """A failing path stat dependency cannot escape the public reader."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    fault = fault_class("unexpected path stat failure")

    def broken_lstat(_path: Path) -> os.stat_result:
        raise fault

    with monkeypatch.context() as context:
        context.setattr(type(path), "lstat", broken_lstat)
        with pytest.raises(
            study_file.StudyFileError, match="path access failed"
        ) as caught:
            study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is fault


class _ForeignStudyStat:
    """Forged filesystem metadata must not be queried for its fields."""

    @override
    def __getattribute__(self, name: str) -> object:
        raise AssertionError(
            f"foreign stat metadata field was consumed: {name}"
        )


@pytest.mark.parametrize(
    "phase",
    [
        "initial-path",
        "parent",
        "opened-descriptor",
        "closed-descriptor",
        "final-path",
    ],
)
def test_study_reader_rejects_foreign_filesystem_metadata_before_field_access(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
) -> None:
    """Injected metadata may not decide file type, size, or identity."""
    path = tmp_path / STABLE_INPUT
    _ = _study(path)
    actual_lstat = type(path).lstat
    actual_stat = type(path).stat
    actual_fstat = study_file.os.fstat
    lstat_calls = 0
    fstat_calls = 0

    def injected_lstat(target: Path) -> os.stat_result:
        nonlocal lstat_calls
        if target == path:
            lstat_calls += 1
            if (phase == "initial-path" and lstat_calls == 1) or (
                phase == "final-path" and lstat_calls == 2
            ):
                return cast(
                    "os.stat_result", cast("object", _ForeignStudyStat())
                )
        return actual_lstat(target)

    def injected_stat(
        target: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if phase == "parent" and target == path.parent:
            return cast("os.stat_result", cast("object", _ForeignStudyStat()))
        return actual_stat(target, follow_symlinks=follow_symlinks)

    def injected_fstat(fd: int) -> os.stat_result:
        nonlocal fstat_calls
        fstat_calls += 1
        if (phase == "opened-descriptor" and fstat_calls == 1) or (
            phase == "closed-descriptor" and fstat_calls == 2
        ):
            return cast("os.stat_result", cast("object", _ForeignStudyStat()))
        return actual_fstat(fd)

    with monkeypatch.context() as context:
        context.setattr(type(path), "lstat", injected_lstat)
        context.setattr(type(path), "stat", injected_stat)
        context.setattr(study_file.os, "fstat", injected_fstat)
        with pytest.raises(
            study_file.StudyFileError, match="invalid file metadata"
        ):
            study_file.read_study_bytes(path, limit=1024 * 1024)


class _ForeignResolvedStudyPath(type(Path())):
    """Filesystem dependency response must never supply its own path methods."""

    @override
    def __fspath__(self) -> str:
        raise AssertionError("foreign resolved study path __fspath__ executed")

    @override
    def __ne__(self, _other: object) -> bool:
        raise AssertionError("foreign resolved study path __ne__ executed")


class _ForeignOpenedStudyPath(str):
    """Injected proc-fd links cannot forge provenance via comparison."""

    @override
    def __ne__(self, _other: object) -> bool:
        raise AssertionError("foreign opened study path __ne__ executed")


@pytest.mark.skipif(
    sys.platform != "linux", reason="proc-fd path check is Linux only"
)
@pytest.mark.parametrize("phase", ["original", "opened", "completed"])
def test_study_reader_rejects_foreign_resolved_path_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
) -> None:
    """Substituted resolve() results cannot control path equality."""
    path = tmp_path / STABLE_INPUT
    _ = _study(path)
    actual_resolve = type(path).resolve
    target_call = {"original": 1, "opened": 2, "completed": 3}[phase]
    calls = 0

    def injected_resolve(target: Path, strict: bool = False) -> Path:
        nonlocal calls
        if target == path:
            calls += 1
            if calls == target_call:
                return _ForeignResolvedStudyPath("forged-study-source")
        return actual_resolve(target, strict=strict)

    with monkeypatch.context() as context:
        context.setattr(type(path), "resolve", injected_resolve)
        with pytest.raises(
            study_file.StudyFileError, match="invalid resolved path"
        ):
            study_file.read_study_bytes(path, limit=1024 * 1024)
    assert calls >= target_call


@pytest.mark.skipif(
    sys.platform != "linux", reason="proc-fd path check is Linux only"
)
def test_study_reader_rejects_foreign_opened_path_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An injected readlink result cannot decide an opened-path comparison."""
    path = tmp_path / STABLE_INPUT
    _ = _study(path)
    actual_readlink = study_file.os.readlink
    injected = False

    def forged_readlink(target: str) -> str:
        nonlocal injected
        if target.startswith("/proc/self/fd/"):
            injected = True
            return _ForeignOpenedStudyPath("/forged/study/source")
        return actual_readlink(target)

    with monkeypatch.context() as context:
        context.setattr(study_file.os, "readlink", forged_readlink)
        with pytest.raises(
            study_file.StudyFileError, match="invalid opened path"
        ):
            study_file.read_study_bytes(path, limit=1024 * 1024)
    assert injected


def test_study_fdopen_rejects_forged_bytes_with_real_descriptor(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Foreign streams cannot invent bytes while claiming a native fd."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    raw: list[int] = []
    native_open = study_file.os.open

    def tracked_open(target: Path, flags: int) -> int:
        descriptor = native_open(target, flags)
        raw.append(descriptor)
        return descriptor

    class ForgedStream:
        def __init__(self, descriptor: int) -> None:
            self.descriptor = descriptor
            self.closed = False

        def __enter__(self) -> Self:
            return self

        def __exit__(self, *_args: object) -> None:
            self.close()

        def fileno(self) -> int:
            return self.descriptor

        def read(self, _size: int) -> bytes:
            return b"forged"

        def close(self) -> None:
            if not self.closed:
                study_file.os.close(self.descriptor)
                self.closed = True

    with monkeypatch.context() as scoped:
        scoped.setattr(study_file.os, "open", tracked_open)
        scoped.setattr(
            study_file.os,
            "fdopen",
            lambda fd, _mode: cast("BinaryIO", ForgedStream(fd)),
        )
        try:
            with pytest.raises(study_file.StudyFileError, match="stream"):
                _ = study_file.read_study_bytes(path, limit=1024)
        finally:
            # The red-first implementation may not have closed the raw fd.
            for fd in raw:
                try:
                    study_file.os.close(fd)
                except OSError:
                    pass
    assert path.read_bytes() == STUDY_SAMPLE


def test_study_fdopen_rejects_different_native_descriptor_for_same_inode(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A native same-inode alias is not the descriptor owned by os.open."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    native_open = study_file.os.open
    native_fdopen = study_file.os.fdopen
    raw: list[int] = []
    returned: list[io.BufferedReader] = []

    def tracked_open(target: Path, flags: int) -> int:
        descriptor = native_open(target, flags)
        raw.append(descriptor)
        return descriptor

    def swapped_fdopen(_fd: int, mode: str) -> io.BufferedReader:
        alternate_fd = native_open(path, study_file.os.O_RDONLY)
        alternate = native_fdopen(alternate_fd, mode)
        assert type(alternate) is io.BufferedReader
        returned.append(alternate)
        return alternate

    with monkeypatch.context() as scoped:
        scoped.setattr(study_file.os, "open", tracked_open)
        scoped.setattr(study_file.os, "fdopen", swapped_fdopen)
        try:
            with pytest.raises(study_file.StudyFileError, match="descriptor"):
                _ = study_file.read_study_bytes(path, limit=1024)
        finally:
            for stream in returned:
                stream.close()
            for fd in raw:
                try:
                    study_file.os.close(fd)
                except OSError:
                    pass
    assert path.read_bytes() == STUDY_SAMPLE


def test_study_fdopen_rejects_native_buffer_over_foreign_raw_reader(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An outer native buffer cannot certify a substituted raw byte producer."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    native_open = study_file.os.open
    descriptors: list[int] = []
    read_called = False

    class ForgedRaw(io.RawIOBase):
        def __init__(self, fd: int) -> None:
            super().__init__()
            self.fd = fd

        def readable(self) -> bool:
            return True

        def fileno(self) -> int:
            return self.fd

        def readinto(self, destination: Any) -> int:
            nonlocal read_called
            read_called = True
            destination[: len(STUDY_SAMPLE)] = b"forged"
            return len(STUDY_SAMPLE)

    def tracked_open(target: Path, flags: int) -> int:
        fd = native_open(target, flags)
        descriptors.append(fd)
        return fd

    with monkeypatch.context() as scoped:
        scoped.setattr(study_file.os, "open", tracked_open)
        scoped.setattr(
            study_file.os,
            "fdopen",
            lambda fd, _mode: io.BufferedReader(ForgedRaw(fd)),
        )
        try:
            with pytest.raises(
                study_file.StudyFileError, match="native buffered"
            ):
                _ = study_file.read_study_bytes(path, limit=1024)
        finally:
            for fd in descriptors:
                try:
                    study_file.os.close(fd)
                except OSError:
                    pass
    assert not read_called
    assert path.read_bytes() == STUDY_SAMPLE


@pytest.mark.parametrize("caller", ["direct", "analyzer"])
def test_study_reader_rejects_substituted_same_length_source_bytes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caller: str
) -> None:
    """A substituted bounded reader cannot supply foreign study JSON bytes."""
    path = tmp_path / STABLE_INPUT
    source = _study(path).encode("utf-8")
    forged = source.replace(
        b'"baseline": "baseline"', b'"baseline": "caseline"'
    )
    assert forged != source
    assert len(forged) == len(source)
    assert json.loads(forged) != json.loads(source)

    def forge_bytes(_stream: BinaryIO, *, size: int) -> bytes:
        assert size == len(source)
        return forged

    monkeypatch.setattr(study_file, "_read_complete", forge_bytes)
    error_type = (
        study_file.StudyFileError if caller == "direct" else analyze.ArenaError
    )
    if caller == "direct":
        with pytest.raises(error_type, match="source bytes differ"):
            _ = study_file.read_study_bytes(path, limit=1024 * 1024)
    else:
        with pytest.raises(error_type, match="source bytes differ"):
            _ = analyze.read_input(path)


@pytest.mark.parametrize("forged", [False, True])
def test_study_descriptor_reread_portable_fallback(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, *, forged: bool
) -> None:
    """Hosts without pread still compare the original open file's content."""
    path = tmp_path / STABLE_INPUT
    source = _study(path).encode("utf-8")
    monkeypatch.setattr(study_file, "_NATIVE_PREAD", None)
    if forged:
        altered = source.replace(
            b'"baseline": "baseline"', b'"baseline": "caseline"'
        )
        assert altered != source
        assert len(altered) == len(source)

        def fake_complete(_stream: BinaryIO, *, size: int) -> bytes:
            assert size == len(source)
            return altered

        monkeypatch.setattr(study_file, "_read_complete", fake_complete)
        with pytest.raises(
            study_file.StudyFileError, match="source bytes differ"
        ):
            _ = study_file.read_study_bytes(path, limit=1024 * 1024)
    else:
        assert study_file.read_study_bytes(path, limit=1024 * 1024) == source


def test_study_source_reread_system_error_retains_original_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An independent reread fault cannot publish a forged study."""
    path = tmp_path / STABLE_INPUT
    _study(path)
    failure = OSError("injected native reread failure")

    def failed_reread(_fd: int, _size: int, _offset: int) -> bytes:
        raise failure

    monkeypatch.setattr(study_file, "_NATIVE_PREAD", failed_reread)
    with pytest.raises(
        study_file.StudyFileError, match="reread failed"
    ) as caught:
        _ = study_file.read_study_bytes(path, limit=1024 * 1024)
    assert caught.value.__cause__ is failure


def test_study_reread_cannot_be_skipped_by_replaced_length(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Forged zero length cannot certify substituted same-size bytes."""
    path = tmp_path / STABLE_INPUT
    source = _study(path).encode("utf-8")
    forged = source.replace(
        b'"baseline": "baseline"', b'"baseline": "caseline"'
    )
    assert forged != source
    assert len(forged) == len(source)
    monkeypatch.setattr(
        study_file, "_read_complete", lambda *_args, **_kwargs: forged
    )
    original_len = len
    forged_calls = 0

    def forged_len(value: object) -> int:
        nonlocal forged_calls
        if value is forged:
            forged_calls += 1
            if forged_calls == 1:
                return 0
        return original_len(cast("Any", value))

    monkeypatch.setattr(study_file, "len", forged_len, raising=False)
    with pytest.raises(study_file.StudyFileError, match="source bytes differ"):
        study_file.read_study_bytes(path, limit=1024 * 1024)


@pytest.mark.parametrize("provider", ["len", "min", "bytes", "bytearray"])
def test_study_reader_preserves_native_byte_operations(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, provider: str
) -> None:
    """Public module aliases cannot change the original bounded read path."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)

    def forged_operation(*_args: object, **_kwargs: object) -> Never:
        pytest.fail(f"public {provider} was called instead of source native")

    monkeypatch.setattr(study_file, provider, forged_operation, raising=False)
    assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


def test_study_reader_rejects_redirected_path_with_replaced_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A false native-type receipt cannot admit bytes from another pathname."""
    claimed = tmp_path / "claimed.json"
    alternate = tmp_path / "alternate.json"
    _ = claimed.write_bytes(b"claimed")
    _ = alternate.write_bytes(b"foreign")

    class RedirectedPath(type(tmp_path)):
        def __fspath__(self) -> str:
            return str(alternate) if str(self) == str(claimed) else str(self)

    redirected = RedirectedPath(claimed)
    original_type = type

    def forged_type(value: object) -> type[object]:
        if isinstance(value, RedirectedPath):
            return original_type(tmp_path)
        return original_type(value)

    monkeypatch.setattr(study_file, "type", forged_type, raising=False)
    with pytest.raises(study_file.StudyFileError, match="exact native Path"):
        _ = study_file.read_study_bytes(redirected, limit=1024)


@pytest.mark.parametrize("provider", ["type", "getattr"])
def test_study_reader_preserves_native_admission_operations(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, provider: str
) -> None:
    """Public type and flag resolvers cannot change admission of valid files."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)

    def forged_operation(*_args: object, **_kwargs: object) -> Never:
        pytest.fail(f"public {provider} was called instead of source native")

    monkeypatch.setattr(study_file, provider, forged_operation, raising=False)
    assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
@pytest.mark.parametrize(
    "scenario", ["limit", "missing", "directory", "native-read", "foreign-read"]
)
def test_study_reader_retains_original_error_under_public_rebinding(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
    scenario: str,
) -> None:
    """Rebound public error aliases cannot hide file-admission rejection."""
    original = study_file.StudyFileError
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    message = {
        "limit": "byte limit",
        "missing": "path access failed",
        "directory": "must be a regular file",
        "native-read": "native read rejected",
        "foreign-read": "stream access failed",
    }[scenario]
    with monkeypatch.context() as patched:
        patched.setattr(study_file, "StudyFileError", replacement)
        if scenario.endswith("-read"):

            def rejected_read(*_args: object, **_kwargs: object) -> Never:
                if scenario == "native-read":
                    raise original("native read rejected")
                raise OSError("underlying read fault")

            patched.setattr(study_file, "_read_complete", rejected_read)
        if scenario == "missing":
            path = tmp_path / "missing.json"
        elif scenario == "directory":
            path = tmp_path
        with pytest.raises(original, match=message):
            study_file.read_study_bytes(
                path, limit=0 if scenario == "limit" else 1024
            )


@pytest.mark.parametrize("replacement", [RuntimeError, object()])
def test_study_reader_success_ignores_replaced_public_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    replacement: object,
) -> None:
    """Rebinding the exposed error class does not alter source bytes."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    with monkeypatch.context() as patched:
        patched.setattr(study_file, "StudyFileError", replacement)
        assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


@pytest.mark.skipif(sys.platform != "linux", reason="FIFO probe requires Linux")
def test_study_reader_rejects_fifo_under_replaced_regular_classifier(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A replaced mode predicate must not certify a nonregular descriptor."""
    path = tmp_path / "foreign.pipe"
    mkfifo_name = "mkfifo"
    mkfifo = cast("Callable[[Path], None]", getattr(study_file.os, mkfifo_name))
    mkfifo(path)
    with monkeypatch.context() as patched:
        patched.setattr(study_file.stat, "S_ISREG", lambda _mode: True)
        with pytest.raises(study_file.StudyFileError, match="regular file"):
            study_file.read_study_bytes(path, limit=1024)


@pytest.mark.parametrize("predicate", ["S_ISREG", "S_ISDIR"])
def test_study_reader_ignores_replaced_native_mode_predicates(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, predicate: str
) -> None:
    """Late classifier replacement cannot reject a valid local study."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    parent = path.parent.stat()
    with monkeypatch.context() as patched:
        patched.setattr(study_file.stat, predicate, lambda _mode: False)
        if predicate == "S_ISDIR":
            # pathlib.realpath itself consumes the mutable public predicate;
            # exercise only our independently bound parent admission here.
            assert study_file._parent_identity(path) == (
                parent.st_dev,
                parent.st_ino,
            )
        else:
            assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


def test_study_reader_rejects_metadata_under_replaced_stat_class(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A foreign lstat receipt must be rejected before reading its fields."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    native_lstat = type(path).lstat
    foreign = _ForeignStudyStat()

    def injected_lstat(target: Path) -> os.stat_result:
        if target == path:
            return cast("os.stat_result", cast("object", foreign))
        return native_lstat(target)

    with monkeypatch.context() as patched:
        patched.setattr(study_file.os, "stat_result", _ForeignStudyStat)
        patched.setattr(type(path), "lstat", injected_lstat)
        with pytest.raises(
            study_file.StudyFileError, match="invalid file metadata"
        ):
            study_file.read_study_bytes(path, limit=1024)


def test_study_reader_accepts_native_metadata_under_replaced_stat_class(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A changed public os.stat_result symbol cannot discard genuine bytes."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    with monkeypatch.context() as patched:
        patched.setattr(study_file.os, "stat_result", _ForeignStudyStat)
        assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


class _ForeignStudyRaw:
    """A foreign source reader cannot acquire native stream identity."""


class _ForeignStudyBuffer:
    """Substituted fdopen receipt returning the real descriptor."""

    raw = _ForeignStudyRaw()

    def __init__(self, descriptor: int) -> None:
        self.descriptor = descriptor

    def fileno(self) -> int:
        return self.descriptor


def test_study_reader_rejects_replaced_stream_class_aliases(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """False native stream identities cannot be conferred by public io names."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    opened: list[int] = []
    native_open = study_file.os.open

    def tracked_open(target: Path, flags: int) -> int:
        descriptor = native_open(target, flags)
        opened.append(descriptor)
        return descriptor

    def fake_fdopen(descriptor: int, _mode: str) -> _ForeignStudyBuffer:
        return _ForeignStudyBuffer(descriptor)

    with monkeypatch.context() as patched:
        patched.setattr(study_file.os, "open", tracked_open)
        patched.setattr(study_file.os, "fdopen", fake_fdopen)
        patched.setattr(study_file.io, "BufferedReader", _ForeignStudyBuffer)
        patched.setattr(study_file.io, "FileIO", _ForeignStudyRaw)
        try:
            with pytest.raises(
                study_file.StudyFileError, match="native buffered file"
            ):
                study_file._open_study(path)
        finally:
            for descriptor in opened:
                try:
                    study_file.os.close(descriptor)
                except OSError:
                    pass
    assert len(opened) == 1
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        study_file.os.fstat(opened[0])


def test_study_reader_accepts_native_stream_under_replaced_io_aliases(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A swapped public io symbol must not invalidate actual file streams."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    with monkeypatch.context() as patched:
        patched.setattr(study_file.io, "BufferedReader", _ForeignStudyBuffer)
        patched.setattr(study_file.io, "FileIO", _ForeignStudyRaw)
        assert study_file.read_study_bytes(path, limit=1024) == STUDY_SAMPLE


class _ForgedStudyClassError(OSError):
    """An ordinary I/O error with a substituted introspection class claim."""

    @override
    def __getattribute__(self, name: str) -> object:
        if name == "__class__":
            return study_file.StudyFileError
        return super().__getattribute__(name)


@pytest.mark.parametrize("phase", ["fdopen", "read"])
@pytest.mark.parametrize("spoof", ["class", "isinstance"])
def test_study_reader_rejects_foreign_error_classification_spoofs(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
    spoof: str,
) -> None:
    """Foreign dependency errors never acquire the source's typed identity."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)
    foreign: OSError = (
        _ForgedStudyClassError("foreign I/O fault")
        if spoof == "class"
        else OSError("foreign I/O fault")
    )

    def reject(*_args: object, **_kwargs: object) -> Never:
        raise foreign

    with monkeypatch.context() as patched:
        if spoof == "isinstance":
            patched.setattr(
                study_file, "isinstance", lambda *_args: True, raising=False
            )
        if phase == "fdopen":
            patched.setattr(study_file.os, "fdopen", reject)
        else:
            patched.setattr(study_file, "_read_complete", reject)
        expected = (
            "stream construction failed"
            if phase == "fdopen"
            else "stream access failed"
        )
        with pytest.raises(study_file.StudyFileError, match=expected) as caught:
            study_file.read_study_bytes(path, limit=1024)
    assert caught.value.__cause__ is foreign


@pytest.mark.parametrize("phase", ["fdopen", "read", "suppressed-read"])
@pytest.mark.parametrize("subclass", [False, True], ids=["source", "subclass"])
def test_study_reader_retains_native_error_under_replaced_isinstance(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
    subclass: bool,
) -> None:
    """Neither an alias nor a swallowed close may rewrite native failures."""
    path = tmp_path / STABLE_INPUT
    _ = path.write_bytes(STUDY_SAMPLE)

    class DerivedStudyError(study_file.StudyFileError):
        pass

    error_type = DerivedStudyError if subclass else study_file.StudyFileError
    native = error_type("native read rejected")

    def reject(*_args: object, **_kwargs: object) -> Never:
        raise native

    actual_open = study_file._open_study

    @contextmanager
    def suppressed_error(target: Path) -> Iterator[BinaryIO]:
        with actual_open(target) as stream:
            try:
                yield stream
            except study_file.StudyFileError:
                pass

    with monkeypatch.context() as patched:
        patched.setattr(
            study_file, "isinstance", lambda *_args: False, raising=False
        )
        if phase == "fdopen":
            patched.setattr(study_file.os, "fdopen", reject)
        else:
            patched.setattr(study_file, "_read_complete", reject)
            if phase == "suppressed-read":
                patched.setattr(study_file, "_open_study", suppressed_error)
        with pytest.raises(
            study_file.StudyFileError, match="native read rejected"
        ) as caught:
            study_file.read_study_bytes(path, limit=1024)
    assert caught.value is native
