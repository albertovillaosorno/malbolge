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
#   - Linux CMake/Ninja construction of the pinned Malbolge clang-tidy module.
# - Must-Not:
#   - Use Visual Studio, DIA, ambient LLVM headers, or download dependencies.
# - Allows:
#   - Inputs: reviewed repository-local LLVM runtime/development roots.
#   - Outputs: canonical ignored ELF clang-tidy plugin output.
#   - Side effects: CMake/Ninja compilation under repository-owned cache roots.
# - Split-When:
#   - Another POSIX host needs an independently versioned native build protocol.
# - Merge-When:
#   - The Windows and Linux native build protocols become identical.
# - Summary:
#   - Build the pinned Linux clang-tidy plugin from exact local LLVM inputs.
# - Description:
#   - Uses neutral Clang 22.1.8 plus exact local headers and shared libraries.
# - Usage:
#   - Dispatched by `scripts.validate.tidy_build` on Linux x86-64.
# - Defaults:
#   - Missing tools, platform drift, or failed native commands fail closed.
#

"""Build the Linux Malbolge clang-tidy module from exact local LLVM inputs."""

from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
import shutil
import stat
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
from typing import Final
from typing import Never
from typing import cast

from scripts.repository_root import repository_root
from scripts.validate import tidy_toolchain

ROOT: Final = repository_root(Path(__file__))
SOURCE_ROOT: Final = ROOT / "tools" / "tidy" / "composition"
BUILD_ROOT: Final = (
    ROOT
    / ".cache"
    / "tools-tidy"
    / tidy_toolchain.LLVM_VERSION
    / tidy_toolchain.LINUX_PLATFORM
    / "build"
)
CMAKE_NAME: Final = "cmake"
NINJA_NAME: Final = "ninja"


class LinuxBuildError(RuntimeError):
    """Linux native-analysis build prerequisites or commands are invalid."""


@dataclass(frozen=True, slots=True)
class LinuxBuildTools:
    """Resolved CMake and Ninja executables for the Linux build protocol."""

    cmake: Path
    ninja: Path


def _fail(message: str) -> Never:
    raise LinuxBuildError(message)


def native_build_error_detail(error: Exception) -> str:
    """Render only exact native Linux build exceptions, avoiding foreign hooks.

    Returns:
        Built-in host error detail or the foreign exception's type name.

    """
    if type(error) in {
        OSError,
        FileNotFoundError,
        PermissionError,
        FileExistsError,
        IsADirectoryError,
        NotADirectoryError,
        TimeoutError,
        LinuxBuildError,
    }:
        return str(error)
    return type(error).__name__


def _tool(name: str) -> Path:
    resolved = shutil.which(name)
    if resolved is None:
        _fail(f"Linux clang-tidy build tool is unavailable: {name}")
    path = Path(resolved)
    if not path.is_file():
        _fail(f"Linux clang-tidy build tool is not a file: {path}")
    return path


def linux_build_tools() -> LinuxBuildTools:
    """Resolve required platform build tools from the configured host PATH.

    Returns:
        CMake and Ninja executable paths for this Linux host.

    """
    return LinuxBuildTools(cmake=_tool(CMAKE_NAME), ninja=_tool(NINJA_NAME))


def configure_command(
    identity: tidy_toolchain.ToolchainIdentity,
    tools: LinuxBuildTools,
) -> list[str]:
    """Construct the deterministic Linux CMake configure argv.

    Returns:
        Explicit shell-free configure arguments using repository-local LLVM.

    """
    return [
        str(tools.cmake),
        "-S",
        str(SOURCE_ROOT),
        "-B",
        str(BUILD_ROOT),
        "-G",
        "Ninja",
        f"-DCMAKE_MAKE_PROGRAM={tools.ninja}",
        f"-DCMAKE_CXX_COMPILER={identity.clang}",
        "-DCMAKE_CXX_COMPILER_ARG1=--driver-mode=g++",
        "-DCMAKE_BUILD_TYPE=Release",
        f"-DMALBOLGE_LLVM_DEVELOPMENT_ROOT={identity.development_root}",
        f"-DMALBOLGE_LLVM_RUNTIME_ROOT={identity.runtime_root}",
        f"-DMALBOLGE_OUTPUT_DIR={identity.plugin_output_root}",
    ]


def _checked_run(command: list[str], label: str) -> None:
    try:
        # jig-ignore-next-line: Ruff suppression name is indivisible.
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = native_build_error_detail(error)
        message = f"failed to execute Linux {label}: {detail}"
        raise LinuxBuildError(message) from error
    _validate_process_receipt(completed, command, label)
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip()
        status = f"Linux {label} failed with status {completed.returncode}"
        _fail(f"{status}: {detail}")


def _validate_process_receipt(
    completed: sp.CompletedProcess[str], command: list[str], label: str
) -> None:
    message = f"Linux {label} returned malformed process receipt"
    if type(completed) is not sp.CompletedProcess:
        _fail(message)
    if type(completed.returncode) is not int:
        _fail(message)
    _validate_process_arguments(
        cast("object", completed.args), command, message
    )
    if type(completed.stdout) is not str or type(completed.stderr) is not str:
        _fail(message)


def _validate_process_arguments(
    arguments: object, command: list[str], message: str
) -> None:
    if type(arguments) is not list:
        _fail(message)
    native_argv = cast("list[object]", arguments)
    if len(native_argv) != len(command):
        _fail(message)
    if any(type(argument) is not str for argument in native_argv):
        _fail(message)
    if native_argv != command:
        _fail(message)


def _native_directory_status(value: object, label: str) -> bool:
    """Admit only exact native boolean path-status receipts.

    Returns:
        The native path-status boolean.

    """
    if type(value) is not bool:
        _fail(f"invalid Linux {label} status receipt")
    return value


def _directory_stat(component: Path, label: str) -> os.stat_result | None:
    try:
        physical = cast("object", component.lstat())
    except FileNotFoundError as error:
        if type(error) is not FileNotFoundError:
            message = "invalid Linux directory stat receipt"
            raise LinuxBuildError(message) from error
        return None
    except OSError as error:
        detail = native_build_error_detail(error)
        message = f"Linux {label} stat failed: {detail}"
        raise LinuxBuildError(message) from error
    if (
        type(physical) is not os.stat_result
        or type(physical.st_mode) is not int
    ):
        _fail(f"invalid Linux {label} stat receipt: {component}")
    return physical


def _require_directory_component(component: Path, label: str) -> None:
    physical = _directory_stat(component, label)
    symlink = _native_directory_status(component.is_symlink(), "redirect")
    junction = _native_directory_status(component.is_junction(), "redirect")
    exists = _native_directory_status(component.exists(), "existence")
    directory = _native_directory_status(component.is_dir(), "directory")
    linked_mode = physical is not None and stat.S_ISLNK(physical.st_mode)
    if symlink or junction or linked_mode:
        _fail(f"Linux {label} directory must not redirect: {component}")
    _require_directory_status(
        component, label, physical, status=(exists, directory)
    )


def _require_directory_status(
    component: Path,
    label: str,
    physical: os.stat_result | None,
    *,
    status: tuple[bool, bool],
) -> None:
    exists, directory = status
    if physical is None:
        if exists or directory:
            prefix = f"invalid Linux {label} missing-path status receipt"
            _fail(f"{prefix}: {component}")
        return
    if not (exists and directory and stat.S_ISDIR(physical.st_mode)):
        _fail(f"Linux {label} path must be a directory: {component}")


def _require_physical_build_directory(path: Path, label: str) -> None:
    """Reject non-native and redirected output directory evidence."""
    for component in (path, *path.parents):
        _require_directory_component(component, label)


def build(identity: tidy_toolchain.ToolchainIdentity) -> None:
    """Build the Linux plugin from exact local native-analysis inputs."""
    if identity.platform_id != tidy_toolchain.LINUX_PLATFORM:
        message = (
            f"Linux build received unsupported platform: {identity.platform_id}"
        )
        _fail(message)
    tidy_toolchain.validate_installation(identity)
    tools = linux_build_tools()
    output = identity.plugin_output_root
    _require_physical_build_directory(BUILD_ROOT, "build cache")
    _require_physical_build_directory(output, "plugin output")
    BUILD_ROOT.mkdir(parents=True, exist_ok=True)
    output.mkdir(parents=True, exist_ok=True)
    _require_physical_build_directory(BUILD_ROOT, "build cache")
    _require_physical_build_directory(output, "plugin output")
    _checked_run(configure_command(identity, tools), "CMake configure")
    _require_physical_build_directory(BUILD_ROOT, "build cache")
    _require_physical_build_directory(output, "plugin output")
    _checked_run(
        [str(tools.cmake), "--build", str(BUILD_ROOT), "--config", "Release"],
        "CMake build",
    )
