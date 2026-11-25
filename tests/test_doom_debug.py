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
#   - Windows DOOM debug log publication regressions.
# - Must-Not:
#   - Launch the native DOOM executable or require Windows runtime.
# - Allows:
#   - Inputs: temporary paths and mocked direct process output.
#   - Outputs: deterministic log safety and replay assertions.
#   - Side effects: temporary log files only.
# - Split-When:
#   - Split when independent native integration evidence is introduced.
# - Merge-When:
#   - Merge with an owning debug-runner test suite if one appears.
# - Summary:
#   - Guard physical sanitizer logs from redirects and unbounded echo.
# - Description:
#   - Test the direct Windows DOOM debugger without executing guest binaries.
# - Usage:
#   - Runs under the repository's Python test configuration.
# - Defaults:
#   - Unexpected file redirects and mutation fail closed.
#

"""Adversarial Windows DOOM direct-debug logging regressions."""

from __future__ import annotations

from pathlib import Path
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
import tempfile
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
from typing import final
from typing import override

import pytest
from scripts.debug import doom

if TYPE_CHECKING:
    from collections.abc import Callable
    from typing import BinaryIO

FIXED_TIMESTAMP = "20261030T214500Z"
OUTSIDE_BYTES = b"preserve this external file"
EXPECTED_OUTPUT = b"sanitizer result\n"
EXPECTED_EXIT = 7
EXPECTED_LOG_COUNT = 2
ECHO_PREFIX = "ABCD"
ECHO_OMITTED = "EFG"
ECHO_NOTICE = "truncated"
RUN_DIRECT = cast(
    "Callable[[doom.LaunchConfiguration], int]", vars(doom)["_run_direct"]
)
DEBUG_DIRECTORY = cast("Callable[[Path], Path]", vars(doom)["_debug_directory"])


def _configuration(tmp_path: Path) -> doom.LaunchConfiguration:
    source_root = tmp_path / "game"
    source_root.mkdir()
    source = source_root / "doom.c"
    _ = source.write_text("int main(void) { return 0; }", encoding="ascii")
    executable_root = source_root / ".debug"
    executable_root.mkdir()
    executable = executable_root / "doom-sanitize.exe"
    _ = executable.write_bytes(b"synthetic")
    return doom.LaunchConfiguration(
        arguments=("--probe",),
        environment={},
        executable=executable,
        source=source,
    )


def _write_process_output(
    command: tuple[str, ...],
    kwargs: dict[str, object],
    *,
    payload: bytes = EXPECTED_OUTPUT,
    status: int = EXPECTED_EXIT,
) -> sp.CompletedProcess[str]:
    output = cast("BinaryIO", kwargs["stdout"])
    _ = output.write(payload)
    output.flush()
    return sp.CompletedProcess(args=command, returncode=status)


def test_doom_debug_log_never_overwrites_predictable_symlink(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A preexisting second-resolution logfile link never truncates outside."""
    config = _configuration(tmp_path)
    logs = config.executable.parent / "logs"
    logs.mkdir()
    outside = tmp_path / "outside.txt"
    _ = outside.write_bytes(OUTSIDE_BYTES)
    chosen = logs / f"doom-sanitize-{FIXED_TIMESTAMP}.log"
    try:
        _ = chosen.symlink_to(outside)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"symlinks unavailable: {error}")
    monkeypatch.setattr(doom, "_timestamp", lambda: FIXED_TIMESTAMP)

    def run_process(
        *_args: object, **kwargs: object
    ) -> sp.CompletedProcess[str]:
        _ = _args
        return _write_process_output(cast("tuple[str, ...]", _args[0]), kwargs)

    monkeypatch.setattr(sp, "run", run_process)
    assert RUN_DIRECT(config) == EXPECTED_EXIT
    assert outside.read_bytes() == OUTSIDE_BYTES
    assert EXPECTED_OUTPUT.decode("ascii") in capsys.readouterr().out
    assert len(tuple(logs.glob("doom-sanitize-*"))) == EXPECTED_LOG_COUNT


@pytest.mark.parametrize(
    "forgery", ("outside-directory", "wrong-basename", "existing-stage")
)
def test_doom_debug_rejects_forged_named_temporary_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    forgery: str,
) -> None:
    """No guest process writes through an unadmitted temporary log receipt."""
    config = _configuration(tmp_path)
    logs = config.executable.parent / "logs"
    logs.mkdir()
    foreign = (
        tmp_path / "external-log.txt"
        if forgery == "outside-directory"
        else logs
        / (
            "unrelated.txt"
            if forgery == "wrong-basename"
            else f"doom-sanitize-{FIXED_TIMESTAMP}-abcdefgh.log"
        )
    )
    _ = foreign.write_bytes(OUTSIDE_BYTES)
    monkeypatch.setattr(doom, "_timestamp", lambda: FIXED_TIMESTAMP)

    def fake_temporary_file(
        *, mode: str, prefix: str, suffix: str, dir: Path, delete: bool
    ) -> BinaryIO:
        assert (mode, suffix, delete) == ("w+b", ".log", False)
        assert prefix == f"doom-sanitize-{FIXED_TIMESTAMP}-"
        assert dir == logs
        return foreign.open("r+b")

    def unexpected_process(*_args: object, **_kwargs: object) -> None:
        pytest.fail("unadmitted sanitizer log reached guest execution")

    monkeypatch.setattr(tempfile, "NamedTemporaryFile", fake_temporary_file)
    monkeypatch.setattr(sp, "run", unexpected_process)
    with pytest.raises(doom.DoomDebugError, match="sanitizer log.*stage"):
        _ = RUN_DIRECT(config)
    assert foreign.read_bytes() == OUTSIDE_BYTES


def test_doom_debug_rejects_hardlinked_named_temporary_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A stage with an external hard link is not an exclusive new log."""
    config = _configuration(tmp_path)
    logs = config.executable.parent / "logs"
    logs.mkdir()
    outside = tmp_path / "outside.log"
    _ = outside.write_bytes(b"")
    stage = logs / f"doom-sanitize-{FIXED_TIMESTAMP}-abcdefgh.log"
    try:
        stage.hardlink_to(outside)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"hard links unavailable: {error}")
    monkeypatch.setattr(doom, "_timestamp", lambda: FIXED_TIMESTAMP)

    def fake_temporary_file(
        *, mode: str, prefix: str, suffix: str, dir: Path, delete: bool
    ) -> BinaryIO:
        assert (mode, prefix, suffix, dir, delete) == (
            "w+b",
            f"doom-sanitize-{FIXED_TIMESTAMP}-",
            ".log",
            logs,
            False,
        )
        return stage.open("r+b")

    def unexpected_process(*_args: object, **_kwargs: object) -> None:
        pytest.fail("multiply linked sanitizer log reached guest execution")

    monkeypatch.setattr(tempfile, "NamedTemporaryFile", fake_temporary_file)
    monkeypatch.setattr(sp, "run", unexpected_process)
    with pytest.raises(doom.DoomDebugError, match="sanitizer log stage"):
        _ = RUN_DIRECT(config)
    assert outside.read_bytes() == b""
    assert stage.read_bytes() == b""


def test_doom_debug_log_directory_must_not_redirect(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A linked log parent cannot redirect sanitizer bytes elsewhere."""
    config = _configuration(tmp_path)
    outside = tmp_path / "elsewhere"
    outside.mkdir()
    logs = config.executable.parent / "logs"
    try:
        _ = logs.symlink_to(outside, target_is_directory=True)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"symlinks unavailable: {error}")

    def unexpected_run(*_args: object, **_kwargs: object) -> None:
        _ = (_args, _kwargs)
        pytest.fail("redirected log directory reached subprocess")

    monkeypatch.setattr(sp, "run", unexpected_run)
    with pytest.raises(doom.DoomDebugError, match="redirect"):
        _ = RUN_DIRECT(config)
    assert tuple(outside.iterdir()) == ()


def test_doom_debug_log_path_change_after_process_fails_closed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The output reader never opens a substituted pathname after execution."""
    config = _configuration(tmp_path)
    outside = tmp_path / "outside.txt"
    _ = outside.write_bytes(OUTSIDE_BYTES)

    def substitute_log(
        *_args: object, **kwargs: object
    ) -> sp.CompletedProcess[str]:
        _ = _args
        output = cast("BinaryIO", kwargs["stdout"])
        _ = output.write(EXPECTED_OUTPUT)
        output.flush()
        name = Path(output.name)
        name.unlink()
        _ = name.symlink_to(outside)
        return sp.CompletedProcess(args=("fake",), returncode=0, stdout="")

    monkeypatch.setattr(sp, "run", substitute_log)
    with pytest.raises(doom.DoomDebugError, match="changed"):
        _ = RUN_DIRECT(config)
    assert outside.read_bytes() == OUTSIDE_BYTES


def test_doom_debug_logs_use_unique_paths_per_same_second(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Repeated runs sharing one timestamp preserve both complete logs."""
    config = _configuration(tmp_path)
    monkeypatch.setattr(doom, "_timestamp", lambda: FIXED_TIMESTAMP)

    def run_process(
        *_args: object, **kwargs: object
    ) -> sp.CompletedProcess[str]:
        _ = _args
        return _write_process_output(
            cast("tuple[str, ...]", _args[0]), kwargs, status=0
        )

    monkeypatch.setattr(sp, "run", run_process)
    assert RUN_DIRECT(config) == 0
    assert RUN_DIRECT(config) == 0
    logged = tuple((config.executable.parent / "logs").glob("doom-sanitize-*"))
    assert len(logged) == EXPECTED_LOG_COUNT
    assert all(path.read_bytes() == EXPECTED_OUTPUT for path in logged)


def test_doom_debug_console_echo_is_bounded_but_log_is_complete(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Long diagnostics do not force the whole log into console memory."""
    config = _configuration(tmp_path)
    monkeypatch.setattr(doom, "MAX_LOG_ECHO_BYTES", 4, raising=False)
    payload = b"ABCDEFGHIJKLM"

    def run_process(
        *_args: object, **kwargs: object
    ) -> sp.CompletedProcess[str]:
        _ = _args
        return _write_process_output(
            cast("tuple[str, ...]", _args[0]), kwargs, payload=payload, status=0
        )

    monkeypatch.setattr(sp, "run", run_process)
    assert RUN_DIRECT(config) == 0
    console = capsys.readouterr().out
    assert ECHO_PREFIX in console
    assert ECHO_OMITTED not in console
    assert ECHO_NOTICE in console
    logs = tuple((config.executable.parent / "logs").glob("doom-sanitize-*"))
    assert len(logs) == 1
    assert logs[0].read_bytes() == payload


def test_doom_debug_refuses_redirected_executable_parent(
    tmp_path: Path,
) -> None:
    """A linked .debug parent never redirects the default logs directory."""
    config = _configuration(tmp_path)
    source_parent = config.executable.parent
    relocated = tmp_path / "real-debug"
    _ = source_parent.rename(relocated)
    try:
        _ = source_parent.symlink_to(relocated, target_is_directory=True)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"symlinks unavailable: {error}")
    with pytest.raises(doom.DoomDebugError, match="redirect"):
        _ = RUN_DIRECT(config)
    assert not (relocated / "logs").exists()


def test_doom_debug_detects_equal_content_inode_swap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Replacing the log with identical bytes does not retain file identity."""
    config = _configuration(tmp_path)

    def replace_log(
        *_args: object, **kwargs: object
    ) -> sp.CompletedProcess[str]:
        _ = _args
        output = cast("BinaryIO", kwargs["stdout"])
        _ = output.write(EXPECTED_OUTPUT)
        output.flush()
        path = Path(output.name)
        other = tmp_path / "other-log.txt"
        _ = other.write_bytes(EXPECTED_OUTPUT)
        try:
            _ = other.replace(path)
        except PermissionError as error:
            pytest.skip(f"cannot replace open log on this host: {error}")
        return sp.CompletedProcess(args=("fake",), returncode=0, stdout="")

    monkeypatch.setattr(sp, "run", replace_log)
    with pytest.raises(doom.DoomDebugError, match="changed"):
        _ = RUN_DIRECT(config)


def test_doom_debug_build_rejects_linked_build_directory(
    tmp_path: Path,
) -> None:
    """The Zig output directory must not redirect into another tree."""
    config = _configuration(tmp_path)
    debug_root = config.executable.parent
    relocated = tmp_path / "relocated-build"
    _ = debug_root.rename(relocated)
    try:
        _ = debug_root.symlink_to(relocated, target_is_directory=True)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"symlinks unavailable: {error}")
    with pytest.raises(doom.DoomDebugError, match="redirect"):
        _ = DEBUG_DIRECTORY(config.source)
    assert not (relocated / "logs").exists()


def test_doom_debug_build_rejects_linked_binary_output(
    tmp_path: Path,
) -> None:
    """A prior executable symlink cannot select another Zig output file."""
    config = _configuration(tmp_path)
    outside = tmp_path / "outside.exe"
    _ = outside.write_bytes(OUTSIDE_BYTES)
    config.executable.unlink()
    try:
        _ = config.executable.symlink_to(outside)
    except (OSError, NotImplementedError) as error:
        pytest.skip(f"symlinks unavailable: {error}")
    with pytest.raises(doom.DoomDebugError, match="redirect"):
        _ = DEBUG_DIRECTORY(config.source)
    assert outside.read_bytes() == OUTSIDE_BYTES


def test_doom_debug_build_rejects_nonregular_binary_output(
    tmp_path: Path,
) -> None:
    """A directory at the output name is never a build-ready executable."""
    config = _configuration(tmp_path)
    config.executable.unlink()
    config.executable.mkdir()
    with pytest.raises(doom.DoomDebugError, match="regular"):
        _ = DEBUG_DIRECTORY(config.source)


def test_doom_debug_build_accepts_physical_existing_or_missing_output(
    tmp_path: Path,
) -> None:
    """Build may replace a regular file or create an absent executable."""
    config = _configuration(tmp_path)
    debug_root = config.executable.parent
    assert DEBUG_DIRECTORY(config.source) == debug_root
    config.executable.unlink()
    assert DEBUG_DIRECTORY(config.source) == debug_root
    assert not config.executable.exists()


@pytest.mark.parametrize(
    "failure",
    [
        "short",
        "overlong",
        "boolean",
        "foreign-count",
        "missing-count",
        "write-error",
        "missing-flush",
        "foreign-flush",
        "flush-error",
    ],
)
def test_doom_console_requires_complete_native_delivery(
    monkeypatch: pytest.MonkeyPatch, failure: str
) -> None:
    """Native console receipts must prove a complete successful output record."""

    class ForeignCount(int):
        @override
        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign console count compared")

    @final
    class Sink:
        def __init__(self, kind: str) -> None:
            self.kind = kind
            self.messages: list[str] = []
            self.flushes = 0

        def write(self, value: str) -> object:
            self.messages.append(value)
            if self.kind == "write-error":
                raise OSError("synthetic stream failure")
            if self.kind == "short":
                return len(value) - 1
            if self.kind == "overlong":
                return len(value) + 1
            if self.kind == "boolean":
                return True
            if self.kind == "foreign-count":
                return ForeignCount(len(value))
            if self.kind == "missing-count":
                return None
            return len(value)

        def flush(self) -> object:
            self.flushes += 1
            if self.kind == "flush-error":
                raise OSError("synthetic flush failure")
            if self.kind == "foreign-flush":
                return False
            return None

    sink = Sink(failure)
    if failure == "missing-flush":
        monkeypatch.delattr(Sink, "flush")
    monkeypatch.setattr(sys, "stdout", sink)
    with pytest.raises(doom.DoomDebugError, match="console.*write or flush"):
        doom._write_standard_output("standalone Clang validation: PASS\n")  # pyright: ignore[reportPrivateUsage]
    assert sink.messages == ["standalone Clang validation: PASS\n"]


def test_doom_console_success_requires_completed_flush(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A native output stream still supports the normal console path."""

    @final
    class Sink:
        def __init__(self) -> None:
            self.messages: list[str] = []
            self.flushed = False

        def write(self, value: str) -> int:
            self.messages.append(value)
            return len(value)

        def flush(self) -> None:
            self.flushed = True

    sink = Sink()
    monkeypatch.setattr(sys, "stdout", sink)
    doom._write_standard_output("standalone Clang validation: PASS\n")  # pyright: ignore[reportPrivateUsage]
    assert sink.messages == ["standalone Clang validation: PASS\n"]
    assert sink.flushed


@pytest.mark.parametrize(
    "fault",
    [
        "foreign-process",
        "boolean-exit",
        "float-exit",
        "foreign-exit",
        "missing-exit",
        "wrong-executable",
        "wrong-source",
        "foreign-argv-container",
        "foreign-argv-member",
        "unexpected-stdout",
        "unexpected-stderr",
    ],
)
def test_doom_build_probe_requires_exact_native_process_receipt(
    monkeypatch: pytest.MonkeyPatch,
    fault: str,
) -> None:
    """A forged Clang/Zig process cannot certify successful source validation."""
    expected = ("clang", "-fsyntax-only", "guest.c")

    class ForeignZero(int):
        pass

    class ForeignStr(str):  # ruff: ignore[subclass-builtin]
        @override
        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign DOOM argv compared")

    @final
    class ForeignProcess:
        returncode = 0

    def forged_run(command: tuple[str, ...], **_kwargs: object) -> object:
        assert command == expected
        if fault == "foreign-process":
            return ForeignProcess()
        argv: object = command
        result: object = 0
        stdout: object = None
        stderr: object = None
        if fault == "boolean-exit":
            result = False
        elif fault == "float-exit":
            result = 0.0
        elif fault == "foreign-exit":
            result = ForeignZero(0)
        elif fault == "missing-exit":
            result = None
        elif fault == "wrong-executable":
            argv = ("fake-clang", *command[1:])
        elif fault == "wrong-source":
            argv = (*command[:-1], "foreign.c")
        elif fault == "foreign-argv-container":
            argv = list(command)
        elif fault == "foreign-argv-member":
            argv = (ForeignStr(command[0]), *command[1:])
        elif fault == "unexpected-stdout":
            stdout = b"synthetic stdout"
        elif fault == "unexpected-stderr":
            stderr = b"synthetic stderr"
        return sp.CompletedProcess(
            cast("tuple[str, ...]", argv),
            cast("int", result),
            stdout=stdout,
            stderr=stderr,
        )

    monkeypatch.setattr(sp, "run", forged_run)
    with pytest.raises(doom.DoomDebugError, match="invalid.*process receipt"):
        doom._run_checked(expected)  # pyright: ignore[reportPrivateUsage]


def test_doom_build_probe_accepts_complete_native_process_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Exact Clang argv and integer success still admit validation."""
    expected = ("clang", "-fsyntax-only", "guest.c")

    def native_run(
        command: tuple[str, ...], **_kwargs: object
    ) -> sp.CompletedProcess[str]:
        assert command == expected
        return sp.CompletedProcess(command, 0)

    monkeypatch.setattr(sp, "run", native_run)
    doom._run_checked(expected)  # pyright: ignore[reportPrivateUsage]


@pytest.mark.parametrize(
    "failure",
    [
        "oserror",
        "typeerror",
        "valueerror",
        "runtimeerror",
        "subprocesserror",
        "timeout",
        "foreign-oserror",
    ],
)
def test_doom_build_probe_host_failure_is_typed_with_original_cause(
    monkeypatch: pytest.MonkeyPatch,
    failure: str,
) -> None:
    """A host failure cannot escape the DOOM debug error contract."""

    class ForeignOSError(OSError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign DOOM error formatter invoked")

    faults: dict[str, Exception] = {
        "oserror": OSError("native Clang launch denied"),
        "typeerror": TypeError("native process error"),
        "valueerror": ValueError("native process error"),
        "runtimeerror": RuntimeError("native process error"),
        "subprocesserror": sp.SubprocessError("native process error"),
        "timeout": sp.TimeoutExpired(("clang", "--version"), 2),
        "foreign-oserror": ForeignOSError("untrusted host detail"),
    }
    fault = faults[failure]

    def broken_run(*_args: object, **_kwargs: object) -> Never:
        raise fault

    monkeypatch.setattr(sp, "run", broken_run)
    with pytest.raises(
        doom.DoomDebugError, match="DOOM debug command failed"
    ) as caught:
        doom._run_checked(("clang", "--version"))  # pyright: ignore[reportPrivateUsage]
    assert caught.value.__cause__ is fault
    if failure == "foreign-oserror":
        assert type(fault).__name__ in str(caught.value)
    elif failure == "oserror":
        assert "native Clang launch denied" in str(caught.value)


@pytest.mark.parametrize(
    "fault",
    [
        "foreign-completion",
        "boolean-exit",
        "foreign-exit",
        "wrong-command",
        "foreign-argv",
        "unexpected-stdout",
        "unexpected-stderr",
    ],
)
def test_doom_lldb_probe_rejects_malformed_host_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: str,
) -> None:
    """No forged LLDB status or launched argv can certify a debugger run."""
    config = _configuration(tmp_path)
    expected = (
        str(doom.LLDB),
        "-o",
        "run",
        "--",
        str(config.executable),
        "--probe",
    )

    class ForeignZero(int):
        pass

    @final
    class ForeignProcess:
        returncode = 0

    def forged_run(command: tuple[str, ...], **_kwargs: object) -> object:
        assert command == expected
        if fault == "foreign-completion":
            return ForeignProcess()
        status: object = 0
        argv: object = command
        stdout: object = None
        stderr: object = None
        if fault == "boolean-exit":
            status = False
        elif fault == "foreign-exit":
            status = ForeignZero(0)
        elif fault == "wrong-command":
            argv = (*command[:-1], "--wrong")
        elif fault == "foreign-argv":
            argv = list(command)
        elif fault == "unexpected-stdout":
            stdout = "unexpected stdout"
        elif fault == "unexpected-stderr":
            stderr = "unexpected stderr"
        return sp.CompletedProcess(
            cast("tuple[str, ...]", argv), cast("int", status), stdout, stderr
        )

    monkeypatch.setattr(sp, "run", forged_run)
    with pytest.raises(
        doom.DoomDebugError, match="invalid LLDB process receipt"
    ):
        _ = doom._run_lldb(config)  # pyright: ignore[reportPrivateUsage]


def test_doom_lldb_preserves_native_nonzero_exit(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A genuine debugger run forwards its exact native process status."""
    config = _configuration(tmp_path)

    def valid_run(
        command: tuple[str, ...], **_kwargs: object
    ) -> sp.CompletedProcess[str]:
        return sp.CompletedProcess(command, 13)

    monkeypatch.setattr(sp, "run", valid_run)
    assert doom._run_lldb(config) == 13  # pyright: ignore[reportPrivateUsage]


@pytest.mark.parametrize(
    "kind",
    (
        "foreign-process",
        "foreign-argv",
        "different-executable",
        "different-flag",
        "boolean-status",
        "float-status",
        "missing-status",
        "foreign-status",
        "unexpected-stdout",
        "unexpected-stderr",
    ),
)
def test_doom_direct_sanitizer_rejects_forged_process_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """Only native, exact-argv direct guest completions can report a status."""
    config = _configuration(tmp_path)

    class ForeignStatus(int):
        pass

    class ForeignCompletion:
        returncode: int = 0

    def forged(command: tuple[str, ...], **kwargs: object) -> object:
        stream = cast("BinaryIO", kwargs["stdout"])
        _ = stream.write(EXPECTED_OUTPUT)
        if kind == "foreign-process":
            return ForeignCompletion()
        argv: object = command
        status: object = 0
        stdout: object = None
        stderr: object = None
        if kind == "foreign-argv":
            argv = list(command)
        elif kind == "different-executable":
            argv = ("foreign.exe", *command[1:])
        elif kind == "different-flag":
            argv = (*command[:-1], "--foreign")
        elif kind == "boolean-status":
            status = False
        elif kind == "float-status":
            status = 0.0
        elif kind == "missing-status":
            status = None
        elif kind == "foreign-status":
            status = ForeignStatus(0)
        elif kind == "unexpected-stdout":
            stdout = b"forged"
        else:
            stderr = b"forged"
        return sp.CompletedProcess(
            cast("tuple[str, ...]", argv),
            cast("int", status),
            stdout=stdout,
            stderr=stderr,
        )

    monkeypatch.setattr(sp, "run", forged)
    with pytest.raises(doom.DoomDebugError, match="sanitizer process receipt"):
        _ = RUN_DIRECT(config)


@pytest.mark.parametrize(
    "failure", (OSError, ValueError, TypeError, RuntimeError)
)
def test_doom_direct_sanitizer_types_host_launch_faults(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure: type[Exception],
) -> None:
    """Host launch errors stay typed rather than leaking to the debug caller."""
    config = _configuration(tmp_path)
    error = failure("synthetic DOOM guest launch failure")

    def failed(_command: tuple[str, ...], **_kwargs: object) -> None:
        raise error

    monkeypatch.setattr(sp, "run", failed)
    with pytest.raises(
        doom.DoomDebugError, match="sanitizer process launch"
    ) as raised:
        _ = RUN_DIRECT(config)
    assert raised.value.__cause__ is error


@pytest.mark.parametrize(
    "kind",
    (
        "oserror",
        "typeerror",
        "valueerror",
        "runtimeerror",
        "subprocesserror",
        "timeout",
        "foreign-oserror",
    ),
)
def test_doom_lldb_launch_host_failures_remain_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """LLDB launch faults must retain their cause without formatting hooks."""
    config = _configuration(tmp_path)

    class ForeignOSError(OSError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign LLDB exception formatter invoked")

    faults: dict[str, Exception] = {
        "oserror": OSError("LLDB unavailable"),
        "typeerror": TypeError("bad LLDB argv"),
        "valueerror": ValueError("bad LLDB argv"),
        "runtimeerror": RuntimeError("bad LLDB process"),
        "subprocesserror": sp.SubprocessError("LLDB process error"),
        "timeout": sp.TimeoutExpired(("lldb", "-o", "run"), 2),
        "foreign-oserror": ForeignOSError("untrusted LLDB host message"),
    }
    failure = faults[kind]

    def broken_run(_command: tuple[str, ...], **_kwargs: object) -> Never:
        raise failure

    monkeypatch.setattr(sp, "run", broken_run)
    with pytest.raises(
        doom.DoomDebugError, match="LLDB process launch"
    ) as caught:
        _ = doom._run_lldb(config)  # pyright: ignore[reportPrivateUsage]
    assert caught.value.__cause__ is failure
