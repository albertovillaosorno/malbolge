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
#   - Reproducible native-analysis construction for the selected host.
# - Must-Not:
#   - Download LLVM, mutate extracted packages, or use an ambient C++ compiler.
# - Allows:
#   - Inputs: reviewed LLVM roots and installed Visual Studio Build Tools.
#   - Outputs: ignored build files plus canonical ignored native binaries.
#   - Side effects: CMake/Ninja compilation inside repository runtime roots.
# - Split-When:
#   - Split when another platform needs a distinct native build protocol.
# - Merge-When:
#   - Merge when project bootstrap owns this pinned native build lifecycle.
# - Summary:
#   - Dispatch and verify the platform-native clang-tidy plugin build.
# - Description:
#   - Relinks LLVM 22.1.8 clang-tidy with one registry bridge for Windows DLLs.
# - Usage:
#   - Run as `python -m scripts.validate.tidy_build` from the repository.
# - Defaults:
#   - Missing build prerequisites or unverifiable outputs fail closed.
#

"""Build and verify the platform-native Malbolge clang-tidy plugin."""

from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
import shutil
import stat
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
from typing import Final
from typing import Never
from typing import TextIO
from typing import cast

if __package__ in {None, ""}:
    composition_root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(composition_root))

from scripts.repository_root import repository_root
from scripts.validate import tidy_build_linux
from scripts.validate import tidy_toolchain

ROOT: Final = repository_root(Path(__file__))
SOURCE_ROOT: Final = ROOT / "tools" / "tidy" / "composition"
BUILD_ROOT: Final = ROOT / ".cache" / "tools-tidy" / tidy_toolchain.LLVM_VERSION
VC_COMPONENT: Final = "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"


class BuildError(RuntimeError):
    """Pinned clang-tidy build prerequisites or outputs are invalid."""


@dataclass(frozen=True, slots=True)
class VisualStudioTools:
    """Resolved Visual Studio native build tools used by the Windows build."""

    cmake: Path
    dia_guids: Path
    installation: Path
    ninja: Path
    vcvars64: Path


def _fail(message: str) -> Never:
    raise BuildError(message)


def _require_file(path: Path, label: str) -> Path:
    _require_physical_directory(path.parent, f"{label} parent")
    physical = _native_lstat(path, label)
    if physical is None:
        _fail(f"{label} not found: {path}")
    file = path.is_file()
    symlink = path.is_symlink()
    junction = path.is_junction()
    if any(type(value) is not bool for value in (file, symlink, junction)):
        _fail(f"{label} has invalid status receipt: {path}")
    if symlink or junction or stat.S_ISLNK(physical.st_mode):
        _fail(f"{label} must not redirect: {path}")
    if not file or not stat.S_ISREG(physical.st_mode):
        _fail(f"{label} not found: {path}")
    return path


def _native_host_error_detail(error: Exception) -> str:
    """Return exact native host text, never formatting foreign subclasses.

    Returns:
        Built-in failure text or the foreign exception's class name.

    """
    if type(error) in {
        OSError,
        FileNotFoundError,
        FileExistsError,
        PermissionError,
        IsADirectoryError,
        NotADirectoryError,
        TimeoutError,
        ValueError,
        TypeError,
        RuntimeError,
    }:
        return str(error)
    return type(error).__name__


def _native_lstat(path: Path, label: str) -> os.stat_result | None:
    """Require a native physical stat, allowing only true missing paths.

    Returns:
        Exact stat data or None for an exact missing-path host exception.

    Raises:
        BuildError: The host stat operation fails.

    """
    try:
        physical = path.lstat()
    except FileNotFoundError as error:
        if type(error) is FileNotFoundError:
            return None
        detail = _native_host_error_detail(error)
        raise BuildError(f"{label} stat failed: {detail}") from error
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _native_host_error_detail(error)
        raise BuildError(f"{label} stat failed: {detail}") from error
    if (
        type(physical) is not os.stat_result
        or type(physical.st_mode) is not int
    ):
        _fail(f"{label} has invalid stat receipt: {path}")
    return physical


def _run(
    command: list[str],
    *,
    capture: bool = False,
) -> sp.CompletedProcess[str]:
    try:
        completed = sp.run(  # ruff: ignore[subprocess-without-shell-equals-true]
            command.copy(),
            cwd=ROOT,
            check=False,
            capture_output=capture,
            encoding="utf-8",
            errors="replace",
            shell=False,
        )
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _native_host_error_detail(error)
        raise BuildError(f"failed to execute {command[0]}: {detail}") from error
    _require_native_process_receipt(completed, command, capture=capture)
    return completed


def _require_native_process_receipt(
    completed: sp.CompletedProcess[str],
    command: list[str],
    *,
    capture: bool,
) -> None:
    message = "invalid clang-tidy native build process receipt"
    if type(completed) is not sp.CompletedProcess:
        _fail(message)
    args = cast("object", completed.args)
    if type(args) is not list:
        _fail(message)
    arguments = cast("list[object]", args)
    if (
        len(arguments) != len(command)
        or any(type(argument) is not str for argument in arguments)
        or arguments != command
    ):
        _fail(message)
    if type(completed.returncode) is not int:
        _fail(message)
    _require_native_process_output(completed, capture=capture)


def _require_native_process_output(
    completed: sp.CompletedProcess[str], *, capture: bool
) -> None:
    message = "invalid clang-tidy native build process receipt"
    if capture:
        if (
            type(completed.stdout) is not str
            or type(completed.stderr) is not str
        ):
            _fail(message)
    elif (
        cast("object", completed.stdout) is not None
        or cast("object", completed.stderr) is not None
    ):
        _fail(message)


def _checked_output(command: list[str], label: str) -> str:
    completed = _run(command, capture=True)
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip()
        _fail(f"{label} failed with status {completed.returncode}: {detail}")
    return completed.stdout + chr(10) + completed.stderr


def _program_files_x86() -> Path:
    value = os.environ.get("PROGRAMFILES(X86)")
    return Path(value) if value else Path("C:/Program Files (x86)")


def visual_studio_tools() -> VisualStudioTools:
    """Resolve one VC-enabled Visual Studio installation using vswhere.

    Returns:
        Paths for the selected Visual Studio and CMake/Ninja tools.

    """
    vswhere = _require_file(
        _program_files_x86()
        / "Microsoft Visual Studio"
        / "Installer"
        / "vswhere.exe",
        "Visual Studio installer locator",
    )
    output = _checked_output(
        [
            str(vswhere),
            "-latest",
            "-products",
            "*",
            "-requires",
            VC_COMPONENT,
            "-property",
            "installationPath",
        ],
        "Visual Studio discovery",
    )
    installation_text = next(
        (line.strip() for line in output.splitlines() if line.strip()),
        "",
    )
    if not installation_text:
        _fail("no Visual Studio installation provides the x64 VC toolchain")
    installation = Path(installation_text)
    cmake_root = (
        installation
        / "Common7"
        / "IDE"
        / "CommonExtensions"
        / "Microsoft"
        / "CMake"
    )
    return VisualStudioTools(
        cmake=_require_file(
            cmake_root / "CMake" / "bin" / "cmake.exe",
            "CMake",
        ),
        dia_guids=_require_file(
            installation / "DIA SDK" / "lib" / "amd64" / "diaguids.lib",
            "x64 DIA GUID library",
        ),
        installation=installation,
        ninja=_require_file(cmake_root / "Ninja" / "ninja.exe", "Ninja"),
        vcvars64=_require_file(
            installation / "VC" / "Auxiliary" / "Build" / "vcvars64.bat",
            "vcvars64",
        ),
    )


def _batch_path(path: Path) -> str:
    return str(path.resolve()).replace("/", "\\")


def _path_redirects(
    physical: os.stat_result | None, *, symlink: bool, junction: bool
) -> bool:
    if symlink or junction:
        return True
    return physical is not None and stat.S_ISLNK(physical.st_mode)


def _require_directory_component(component: Path, label: str) -> None:
    physical = _native_lstat(component, label)
    symlink = component.is_symlink()
    junction = component.is_junction()
    exists = component.exists()
    directory = component.is_dir()
    statuses = (symlink, junction, exists, directory)
    if any(type(value) is not bool for value in statuses):
        _fail(f"{label} has invalid status receipt: {component}")
    if _path_redirects(physical, symlink=symlink, junction=junction):
        _fail(f"{label} directory must not redirect: {component}")
    _require_directory_stat(
        component, label, physical, presence=(exists, directory)
    )


def _require_directory_stat(
    component: Path,
    label: str,
    physical: os.stat_result | None,
    *,
    presence: tuple[bool, bool],
) -> None:
    exists, directory = presence
    if physical is None:
        if exists or directory:
            prefix = f"{label} has invalid stat receipt for missing path:"
            _fail(f"{prefix} {component}")
        return
    if not (exists and directory and stat.S_ISDIR(physical.st_mode)):
        _fail(f"{label} path must be a directory: {component}")


def _require_physical_directory(path: Path, label: str) -> None:
    """Admit physical native directory evidence for every existing ancestor."""
    for component in (path, *path.parents):
        _require_directory_component(component, label)


def _require_unlinked_build_script(path: Path) -> None:
    """Require a native, private script or a physically absent path."""
    _require_physical_directory(path.parent, "build cache")
    physical = _native_lstat(path, "build cache script")
    symlink = path.is_symlink()
    junction = path.is_junction()
    exists = path.exists()
    file = path.is_file()
    if any(
        type(value) is not bool for value in (symlink, junction, exists, file)
    ):
        _fail(f"build cache script has invalid status receipt: {path}")
    if _path_redirects(physical, symlink=symlink, junction=junction):
        _fail(f"build cache script must not redirect: {path}")
    _require_private_script_stat(path, physical, exists=exists, file=file)


def _require_private_script_stat(
    path: Path, physical: os.stat_result | None, *, exists: bool, file: bool
) -> None:
    if physical is None:
        if exists or file:
            _fail(f"build cache script has invalid stat receipt: {path}")
        return
    if type(physical.st_nlink) is not int:
        _fail(f"build cache script has invalid stat receipt: {path}")
    regular = exists and file and stat.S_ISREG(physical.st_mode)
    if not regular or physical.st_nlink != 1:
        _fail(f"build cache script must be a private regular file: {path}")


def _write_build_script(
    tools: VisualStudioTools,
    identity: tidy_toolchain.ToolchainIdentity,
) -> Path:
    _require_physical_directory(BUILD_ROOT, "build cache")
    BUILD_ROOT.mkdir(parents=True, exist_ok=True)
    build_dir = BUILD_ROOT / "build"
    _require_physical_directory(build_dir, "build cache")
    build_dir.mkdir(parents=True, exist_ok=True)
    _require_physical_directory(build_dir, "build cache")
    script = BUILD_ROOT / "build.cmd"
    _require_unlinked_build_script(script)
    configure = (
        f'"{_batch_path(tools.cmake)}" '
        f'-S "{_batch_path(SOURCE_ROOT)}" '
        f'-B "{_batch_path(build_dir)}" '
        "-G Ninja "
        f'-DCMAKE_MAKE_PROGRAM="{_batch_path(tools.ninja)}" '
        f'-DCMAKE_CXX_COMPILER="{_batch_path(identity.clang_cl)}" '
        "-DCMAKE_BUILD_TYPE=Release "
        f'-DMALBOLGE_LLVM_ROOT="{_batch_path(identity.development_root)}" '
        f'-DMALBOLGE_DIA_GUIDS="{_batch_path(tools.dia_guids)}" '
        f'-DMALBOLGE_OUTPUT_DIR="{_batch_path(identity.plugin_output_root)}"'
    )
    compile_command = (
        f'"{_batch_path(tools.cmake)}" '
        f'--build "{_batch_path(build_dir)}" --config Release'
    )
    path_line = r'set "PATH=%SystemRoot%\System32;%SystemRoot%;'
    path_line += r'%SystemRoot%\System32\Wbem"'
    lines = [
        "@echo off",
        "setlocal",
        path_line,
        "set INCLUDE=",
        "set LIB=",
        "set LIBPATH=",
        f'call "{_batch_path(tools.vcvars64)}" >nul',
        "if errorlevel 1 exit /b %errorlevel%",
        configure,
        "if errorlevel 1 exit /b %errorlevel%",
        compile_command,
        "exit /b %errorlevel%",
    ]
    content = "\r\n".join(lines) + "\r\n"
    _require_physical_directory(BUILD_ROOT, "build cache")
    _require_unlinked_build_script(script)
    written = script.write_text(content, encoding="utf-8", newline="")
    if type(written) is not int or written != len(content):
        _fail("clang-tidy build script has invalid write count")
    return script


def build(identity: tidy_toolchain.ToolchainIdentity) -> None:
    """Build canonical native-analysis outputs for the selected platform."""
    tidy_toolchain.validate_installation(identity)
    if identity.platform_id == tidy_toolchain.LINUX_PLATFORM:
        tidy_build_linux.build(identity)
        return
    if identity.platform_id != tidy_toolchain.WINDOWS_PLATFORM:
        _fail(f"unsupported clang-tidy build platform: {identity.platform_id}")
    tools = visual_studio_tools()
    output = identity.plugin_output_root
    _require_physical_directory(output, "plugin output")
    output.mkdir(parents=True, exist_ok=True)
    _require_physical_directory(output, "plugin output")
    script = _write_build_script(tools, identity)
    windows = Path(os.environ.get("SYSTEMROOT", "C:/Windows"))
    command_shell = _require_file(windows / "System32" / "cmd.exe", "cmd.exe")
    _require_physical_directory(output, "plugin output")
    _require_physical_directory(BUILD_ROOT, "build cache")
    completed = _run([str(command_shell), "/d", "/c", str(script.resolve())])
    if completed.returncode != 0:
        _fail(
            "clang-tidy native build failed with status "
            + str(completed.returncode)
        )


def _require_clang_resource_members(source: Path) -> None:
    for member in source.rglob("*"):
        if member.is_symlink() or member.is_junction():
            _fail(f"Clang resource input must not redirect: {member}")
        if not (member.is_dir() or member.is_file()):
            _fail(f"Clang resource input must contain regular files: {member}")


def provision_clang_resources(
    identity: tidy_toolchain.ToolchainIdentity,
) -> None:
    """Copy Clang resources beside the generated Windows project host."""
    if identity.platform_id == tidy_toolchain.LINUX_PLATFORM:
        return
    resource_version = identity.llvm_version.split(".", maxsplit=1)[0]
    relative = Path("lib") / "clang" / resource_version
    source = identity.runtime_root / relative
    destination = identity.plugin_output_root / relative
    _require_physical_directory(source, "Clang resource input")
    _require_clang_resource_members(source)
    _ = _require_file(source / "include" / "limits.h", "Clang limits header")
    _require_physical_directory(destination.parent, "Clang resource output")
    if destination.is_symlink() or destination.is_junction():
        _fail(f"Clang resource output must not redirect: {destination}")
    if destination.exists():
        if not destination.is_dir():
            _fail(f"Clang resource output must be a directory: {destination}")
        shutil.rmtree(destination)
    _require_physical_directory(destination.parent, "Clang resource output")
    _ = shutil.copytree(source, destination)


def verify_outputs(identity: tidy_toolchain.ToolchainIdentity) -> None:
    """Require built host/plugin identity and reviewed plugin registration."""
    host = _require_file(identity.plugin_host, "Malbolge clang-tidy host")
    plugin = _require_file(
        identity.plugin_library,
        "Malbolge clang-tidy plugin",
    )
    version = _checked_output(
        [str(host), "--version"],
        "plugin host version query",
    )
    if f"LLVM version {identity.llvm_version}" not in version:
        _fail(f"plugin host must report LLVM version {identity.llvm_version}")

    if identity.platform_id == tidy_toolchain.WINDOWS_PLATFORM:
        exports = _checked_output(
            [str(identity.llvm_readobj), "--coff-exports", str(host)],
            "plugin host export inspection",
        )
        if f"Name: {identity.registry_bridge_export}" not in exports:
            message = (
                "plugin host does not export the reviewed Windows registry "
                "bridge"
            )
            _fail(message)

    checks = _checked_output(
        [
            str(host),
            f"--load={plugin}",
            "--checks=-*,malbolge-*",
            "--list-checks",
        ],
        "plugin check registration query",
    )
    observed = tuple(
        line.strip()
        for line in checks.splitlines()
        if line.strip().startswith("malbolge-")
    )
    if set(observed) != set(identity.plugin_checks):
        expected = ", ".join(sorted(identity.plugin_checks))
        actual = ", ".join(sorted(observed)) if observed else "none"
        prefix = "plugin registration mismatch: expected "
        _fail(f"{prefix}{expected}; observed {actual}")


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Write and flush an exact native CLI text record.

    Returns:
        Whether the write and flush both completed.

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


def _build_and_report() -> None:
    identity = tidy_toolchain.load_identity(
        platform_id=tidy_toolchain.host_platform_id()
    )
    build(identity)
    provision_clang_resources(identity)
    verify_outputs(identity)
    message = f"clang-tidy plugin ready: {identity.plugin_library}\n"
    if not _write_cli_record(sys.stdout, message):
        _fail("clang-tidy plugin CLI output write or flush failed")


def main() -> int:
    """Build and verify canonical clang-tidy plugin outputs.

    Returns:
        Process status for the deterministic native build and verification.

    """
    try:
        _build_and_report()
    except (
        BuildError,
        tidy_build_linux.LinuxBuildError,
        tidy_toolchain.ToolchainError,
    ) as error:
        detail = (
            str(error)
            if type(error)
            in {
                BuildError,
                tidy_build_linux.LinuxBuildError,
                tidy_toolchain.ToolchainError,
            }
            else type(error).__name__
        )
        _ = _write_cli_record(sys.stderr, f"error: {detail}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
