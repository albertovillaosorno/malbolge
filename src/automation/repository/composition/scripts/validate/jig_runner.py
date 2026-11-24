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
#   - Repository-scoped Jig validation tool precedence.
# - Must-Not:
#   - Change Jig's validation policy or declared tool versions.
# - Allows:
#   - Inputs: Jig doctor, check, or validate command.
#   - Outputs: Jig process status and untouched diagnostics.
#   - Side effects: repository-local Jig validation state.
# - Split-When:
#   - Other hosts need independent tool-resolution logic.
# - Merge-When:
#   - Jig honors configured paths for all external tool probing.
# - Summary:
#   - Keep the pinned ChkTeX and LaTeXmk ahead of ambient host aliases.
# - Description:
#   - Invoke external Jig with repository-owned validation tool precedence.
# - Usage:
#   - python3.14 -B -m scripts.validate.jig_runner check
# - Defaults:
#   - Missing pinned tools fail closed.
#

"""Invoke Jig with repository-owned Linux validation tool precedence."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
from stat import S_ISREG
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
from typing import TextIO
from typing import cast
from typing import override

from scripts.repository_root import repository_root

ROOT = repository_root(Path(__file__))
COMMANDS = ("check", "doctor", "validate")
PINNED_TOOLS = ("chktex", "latexmk")
LINUX_PLATFORM = "linux"
MAX_NATIVE_FILE_MODE = 0xFFFFFFFF
PARENT_COMPONENT = ".."
EXTERNAL_TOOL_BIN_VARIABLE = "MALBOLGE_JIG_EXTERNAL_TOOL_BIN"


class JigRunnerError(RuntimeError):
    """One required validation tool cannot be used."""


def _unredirected_launcher(path: Path) -> bool:
    """Reject a launcher reached through any filesystem redirect.

    Returns:
        True only for a direct leaf with nonredirecting ancestor paths.

    """
    try:
        return all(
            _unredirected_component(component)
            for component in (path, *path.parents)
        )
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _unredirected_component(component: Path) -> bool:
    symlink = component.is_symlink()
    if type(symlink) is not bool or symlink:
        return False
    junction = component.is_junction()
    return type(junction) is bool and not junction


def _regular_executable(path: Path) -> bool:
    """Check direct regular-file and executable-mode admission.

    Returns:
        True only for a regular file executable by the current process.

    """
    try:
        return _regular_executable_receipt(path)
    except OSError, ValueError, TypeError, RuntimeError:
        return False


def _regular_executable_receipt(path: Path) -> bool:
    status = path.lstat()
    if type(status) is not os.stat_result:
        return False
    mode = status.st_mode
    if not _regular_mode(mode):
        return False
    executable = os.access(path, os.X_OK)
    return type(executable) is bool and executable


def _regular_mode(mode: object) -> bool:
    return (
        type(mode) is int
        and 0 <= mode <= MAX_NATIVE_FILE_MODE
        and S_ISREG(mode)
    )


def _external_tool_bin(root: Path, directory: str) -> Path:
    """Admit a single direct native-tool directory outside this repository.

    Returns:
        The already-installed external directory; its tools remain subject
        to Jig's own digest and version attestation.

    Raises:
        JigRunnerError: The opt-in directory or its ChkTeX is not a direct,
            physically executable external path.

    """
    message = "invalid external Jig validation tool directory"
    if type(directory) is not str:
        raise JigRunnerError(message)
    try:
        candidate = Path(directory)
        _require_external_candidate(candidate, directory, message)
        _require_external_physical(candidate, root, message)
        _require_external_executable(candidate, message)
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        raise JigRunnerError(message) from error
    return candidate


def _require_external_candidate(
    candidate: Path, directory: str, message: str
) -> None:
    if (
        not candidate.is_absolute()
        or os.pathsep in directory
        or PARENT_COMPONENT in candidate.parts
    ):
        raise JigRunnerError(message)
    if not _unredirected_launcher(candidate):
        raise JigRunnerError(message)
    directory_status = candidate.is_dir()
    if type(directory_status) is not bool or not directory_status:
        raise JigRunnerError(message)


def _require_external_physical(
    candidate: Path, root: Path, message: str
) -> None:
    physical = candidate.resolve()
    physical_root = root.resolve()
    if (
        type(physical) is not type(candidate)
        or type(physical_root) is not type(root)
        or physical.is_relative_to(physical_root)
    ):
        raise JigRunnerError(message)


def _require_external_executable(candidate: Path, message: str) -> None:
    executable = candidate / "chktex"
    if not _unredirected_launcher(executable) or not _regular_executable(
        executable
    ):
        raise JigRunnerError(message)


def jig_environment(root: Path, inherited: dict[str, str]) -> dict[str, str]:
    """Put pinned host tools before ambient executable aliases.

    Returns:
        Fresh environment containing repository-local cache paths.

    Raises:
        JigRunnerError: A pinned tool launcher is missing or non-executable.

    """
    if sys.platform != LINUX_PLATFORM:
        message = "repository Jig runner currently supports Linux only"
        raise JigRunnerError(message)
    pinned_bin = root / ".dependencies/bin"
    _require_pinned_tools(pinned_bin)
    environment = dict(inherited)
    # Jig attests external native ChkTeX outside this repository, even though
    # its generated launcher lives inside .dependencies/bin. Keep untrusted
    # ambient aliases out; allow only one explicitly selected external bin
    # before the ordinary system lookup. Jig owns the actual version proof.
    if EXTERNAL_TOOL_BIN_VARIABLE in inherited:
        external = inherited[EXTERNAL_TOOL_BIN_VARIABLE]
        approved = f"{_external_tool_bin(root, external)}{os.pathsep}"
    else:
        approved = ""
    environment["PATH"] = f"{pinned_bin}{os.pathsep}{approved}{os.defpath}"
    environment["PYTHONDONTWRITEBYTECODE"] = "1"
    environment["RUFF_CACHE_DIR"] = str(root / ".cache/ruff")
    return environment


def _require_pinned_tools(pinned_bin: Path) -> None:
    for tool in PINNED_TOOLS:
        launcher = pinned_bin / tool
        if not _unredirected_launcher(launcher):
            message = f"redirected Jig validation tool path: {launcher}"
            raise JigRunnerError(message)
        if not _regular_executable(launcher):
            message = f"missing executable Jig validation tool: {launcher}"
            raise JigRunnerError(message)


def run_jig(command: str, *, root: Path = ROOT) -> int:
    """Run the external validator without command interpolation.

    Returns:
        Jig's unmodified process exit code.

    """
    _require_jig_command(command)
    executable = _jig_executable()
    environment = jig_environment(root, dict(os.environ))
    arguments = [executable, command, "--root", str(root)]
    result = _invoke_jig(arguments, root, environment)
    return _jig_completion(result, arguments)


def _require_jig_command(command: str) -> None:
    if type(command) is not str:
        message = "unsupported Jig command: command must be an exact string"
        raise JigRunnerError(message)
    if command not in COMMANDS:
        message = f"unsupported Jig command: {command}"
        raise JigRunnerError(message)


def _jig_executable() -> str:
    try:
        executable = shutil.which("jig")
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = "external Jig executable discovery failed"
        raise JigRunnerError(message) from error
    if executable is None:
        message = "external Jig executable is unavailable"
        raise JigRunnerError(message)
    if type(executable) is not str:
        message = "external Jig returned invalid executable discovery receipt"
        raise JigRunnerError(message)
    return executable


def _invoke_jig(
    arguments: list[str], root: Path, environment: dict[str, str]
) -> sp.CompletedProcess[bytes]:
    try:
        return sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            arguments.copy(),
            check=False,
            cwd=root,
            env=environment,
            shell=False,
        )
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        AttributeError,
    ) as error:
        message = "external Jig execution failed"
        # Keep ordinary built-in OSError details but never call a foreign
        # exception subclass's potentially unsafe formatting hook.
        if type(error) is OSError:
            message = f"{message}: {error}"
        raise JigRunnerError(message) from error


def _jig_completion(
    result: sp.CompletedProcess[bytes], arguments: list[str]
) -> int:
    message = "external Jig returned invalid process completion"
    if type(result) is not sp.CompletedProcess:
        raise JigRunnerError(message)
    if type(result.returncode) is not int:
        raise JigRunnerError(message)
    _require_completion_arguments(
        cast("object", result.args), arguments, message
    )
    _require_uncaptured_output((result.stdout, result.stderr), message)
    return result.returncode


def _require_completion_arguments(
    received: object, arguments: list[str], message: str
) -> None:
    if type(received) is not list:
        raise JigRunnerError(message)
    native_argv = cast("list[object]", received)
    if len(native_argv) != len(arguments):
        raise JigRunnerError(message)
    if any(type(argument) is not str for argument in native_argv):
        raise JigRunnerError(message)
    if native_argv != arguments:
        raise JigRunnerError(message)


def _require_uncaptured_output(
    output: tuple[object, object], message: str
) -> None:
    stdout, stderr = output
    if stdout is not None or stderr is not None:
        raise JigRunnerError(message)


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Accept only an exact text-write count followed by a completed flush.

    Returns:
        Whether the full Jig runner record was successfully delivered.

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


class _JigArgumentParser(argparse.ArgumentParser):
    """Reject successful help exits without complete output delivery."""

    @override
    def _print_message(self, message: str, file: object = None) -> None:
        if not message:
            return
        stream = sys.stderr if file is None else file
        if not _write_cli_record(cast("TextIO", stream), message):
            detail = "Jig runner argument output write or flush failed"
            raise JigRunnerError(detail)


def main(argv: list[str] | None = None) -> int:
    """Parse one repository-local Jig command.

    Returns:
        Jig's status or one for unavailable prerequisites.

    """
    parser = _JigArgumentParser(description=__doc__)
    _ = parser.add_argument("command", choices=COMMANDS)
    try:
        arguments = parser.parse_args(argv)
        return run_jig(cast("str", arguments.command))
    except JigRunnerError as error:
        detail = (
            str(error)
            if type(error) is JigRunnerError
            else type(error).__name__
        )
        _ = _write_cli_record(sys.stderr, f"jig runner: {detail}\n")
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
