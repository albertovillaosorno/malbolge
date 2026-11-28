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
#   - Bounded host-C execution replay of canonical challenge oracles.
# - Must-Not:
#   - Certify a compiler candidate or claim host C equals Malbolge semantics.
# - Allows:
#   - Inputs: previously validated challenge identity and canonical digest.
#   - Outputs: source SHA-256 after native replay checks both compiler modes.
#   - Side effects: bounded native compiler/runner subprocesses and temp files.
# - Split-When:
#   - Candidate artifact execution receives a separate verifier contract.
# - Merge-When:
#   - The governed challenge oracle verifier owns host replay directly.
# - Summary:
#   - Cross-checks generator oracle against independent compiled C execution.
# - Description:
#   - Pinned Clang O0/O2 checks C entry against canonical four-byte oracle.
# - Usage:
#   - Opt-in arena evidence --require-host-c-challenge-oracle.
# - Defaults:
#   - Unavailable toolchain, timeout, mismatch, or over-limit case rejects.
#

"""Host-C check of the canonical challenge generator result."""

from __future__ import annotations

from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
from hashlib import sha256
import os
from pathlib import Path
import shutil
import stat
from struct import calcsize
import subprocess as sp  # ruff: ignore[suspicious-subprocess-import]
import sys
import tempfile
import time
from typing import Any
from typing import Never
from typing import TYPE_CHECKING

from benchmarks.challenges import generate

if TYPE_CHECKING:
    from collections.abc import Iterator

# Preserve a source-byte digest provider when public constructors are replaced.
_NATIVE_SHA256 = sha256
_NATIVE_TYPE = type
_NATIVE_STAT_RESULT = os.stat_result
_NATIVE_S_ISREG = stat.S_ISREG
_NATIVE_S_ISDIR = stat.S_ISDIR
# A replaced generator may otherwise certify fabricated C and oracle bytes.
_CANONICAL_GENERATE = generate.generate
_CANONICAL_IDENTITY = generate.ChallengeIdentity
_CANONICAL_RESULT = generate.GeneratedChallenge

MAX_REPLAY_CASES = 16
MAX_REPLAY_NODES = 512
# Keep the native reference/replay work cap despite public policy alias drift.
_SOURCE_MAX_REPLAY_NODES = MAX_REPLAY_NODES
ORACLE_BYTES = 4
SUBPROCESS_TIMEOUT_SECONDS = 15
CHILD_VIRTUAL_MEMORY_MIB = 1024
CHILD_CPU_SECONDS = 16
CHILD_FILE_BYTES = 8 * 1024 * 1024
MIB_BYTES = 1024 * 1024
GROUP_TERMINATION_SIGNAL = 9
LINUX_PLATFORM = "linux"
RESOURCE_LIMIT_TOOL = "prlimit"
RSS_MEASUREMENT_TOOL = "time"
RSS_REPORT_MAX_BYTES = 32
MAX_NATIVE_DESCRIPTOR = (1 << (8 * calcsize("@i") - 1)) - 1
RSS_TEMP_PREFIX = "host-c-stage-rss-"
RSS_TEMP_SUFFIX = ".txt"
SYSTEM_TOOL_SEARCH_PATH = os.defpath
KIB_BYTES = 1024
# Child duration, RSS receipts and descriptor safety must also be independent
# of mutable reporting aliases, like the other registered resource limits.
_SOURCE_SUBPROCESS_TIMEOUT_SECONDS = SUBPROCESS_TIMEOUT_SECONDS
_SOURCE_RSS_REPORT_MAX_BYTES = RSS_REPORT_MAX_BYTES
_SOURCE_MAX_NATIVE_DESCRIPTOR = MAX_NATIVE_DESCRIPTOR
_SOURCE_GROUP_TERMINATION_SIGNAL = GROUP_TERMINATION_SIGNAL
_SOURCE_LINUX_PLATFORM = LINUX_PLATFORM
_SOURCE_RESOURCE_LIMIT_TOOL = RESOURCE_LIMIT_TOOL
_SOURCE_RSS_MEASUREMENT_TOOL = RSS_MEASUREMENT_TOOL
_SOURCE_SYSTEM_TOOL_SEARCH_PATH = SYSTEM_TOOL_SEARCH_PATH
_SOURCE_CHILD_VIRTUAL_MEMORY_MIB = CHILD_VIRTUAL_MEMORY_MIB
_SOURCE_CHILD_CPU_SECONDS = CHILD_CPU_SECONDS
_SOURCE_CHILD_FILE_BYTES = CHILD_FILE_BYTES
_SOURCE_MIB_BYTES = MIB_BYTES
_SOURCE_KIB_BYTES = KIB_BYTES
OPTIMIZATION_MODES = ("-O0", "-O2")
# Retain both audited native compiler modes despite mutable reporting aliases.
_SOURCE_OPTIMIZATION_MODES = OPTIMIZATION_MODES
REQUIRED_CASE_FIELDS = frozenset({"family", "version", "seed", "difficulty"})
_ROOT = Path(__file__).resolve().parents[2]
_PINNED_CLANG = _ROOT / ".dependencies/llvm/22.1.8/jig-bin/clang.bin"
_TEMP = _ROOT / ".temp"


@dataclass(frozen=True, slots=True)
class ReferenceMeasurement:
    """One measured canonical host-C compile/link/oracle execution."""

    elapsed_ns: int
    executable: bytes
    peak_rss_bytes: int


class HostOracleError(ValueError):
    """Host-C execution failed to reproduce a canonical challenge oracle."""


# Preserve typed local replay rejection and safe cleanup detail even if the
# publicly exported class name is rebound by a consumer after import.
_SOURCE_HOST_ORACLE_ERROR = HostOracleError


def _fail(message: str) -> Never:
    raise _SOURCE_HOST_ORACLE_ERROR(message)


MAX_CLEANUP_DETAIL_CHARS = 256
_SOURCE_MAX_CLEANUP_DETAIL_CHARS = MAX_CLEANUP_DETAIL_CHARS


def _cleanup_error_detail(error: Exception) -> str:
    """Provide bounded native detail without formatting foreign arguments.

    Returns:
        Printable text held directly by a trusted exact error class, or its
        class name if the arguments cannot be admitted.

    """
    kind = type(error)
    if kind in (
        _SOURCE_HOST_ORACLE_ERROR,
        OSError,
        PermissionError,
        ValueError,
        TypeError,
        RuntimeError,
        AttributeError,
    ):
        arguments = error.args
        detail: str | None = None
        if len(arguments) == 1 and type(arguments[0]) is str:
            detail = arguments[0]
        elif (
            kind in (OSError, PermissionError)
            and len(arguments) == 2
            and type(arguments[0]) is int
            and 0 <= arguments[0] <= 65535
            and type(arguments[1]) is str
        ):
            detail = f"[Errno {arguments[0]}] {arguments[1]}"
        if detail:
            return "".join(
                character if " " <= character <= "~" else "?"
                for character in detail[:_SOURCE_MAX_CLEANUP_DETAIL_CHARS]
            )
    return kind.__name__


def _require_local_scratch_root() -> None:
    """Admit a physical .temp directory before creating native workspaces."""
    try:
        compiler_available = _PINNED_CLANG.is_file()
    except Exception as error:
        message = "pinned host-C compiler unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if _NATIVE_TYPE(compiler_available) is not bool:
        _fail("pinned host-C compiler returned invalid presence receipt")
    if not compiler_available:
        _fail("pinned host-C compiler or local temporary directory unavailable")
    try:
        details = _TEMP.lstat()
    except Exception as error:
        message = "host-C physical temporary directory unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if _NATIVE_TYPE(details) is not _NATIVE_STAT_RESULT:
        _fail("host-C physical temporary directory returned invalid metadata")
    # This is a static check, not a cross-process filesystem race guarantee.
    if not _NATIVE_S_ISDIR(details.st_mode):
        _fail("host-C physical temporary directory required")


def _harness(oracle: bytes) -> bytes:
    expected = int.from_bytes(oracle, "little")
    return (
        "#include <stdint.h>\n"
        "uint32_t malbolge_challenge(void);\n"
        "int main(void) {\n"
        "    return malbolge_challenge() == "
        f"UINT32_C({expected}) ? 0 : 1;\n"
        "}\n"
    ).encode("ascii")


def resource_controls_record() -> dict[str, str | int]:
    """Describe configured Linux child limits, not observed resource use.

    Returns:
        Stable version-one producer policy record for post-run audit.

    """
    return {
        "schema_version": 2,
        "platform": _SOURCE_LINUX_PLATFORM,
        "limiter": _SOURCE_RESOURCE_LIMIT_TOOL,
        "scope": "per-child-inherited-not-aggregate",
        "virtual_address_space_bytes": _SOURCE_CHILD_VIRTUAL_MEMORY_MIB
        * _SOURCE_MIB_BYTES,
        "cpu_seconds": _SOURCE_CHILD_CPU_SECONDS,
        "output_file_bytes": _SOURCE_CHILD_FILE_BYTES,
        "wall_timeout_seconds": _SOURCE_SUBPROCESS_TIMEOUT_SECONDS,
        "cleanup": "new-session-best-effort-original-process-group",
        "rss_measurement": "gnu-time-per-stage-max-ru_maxrss-kib",
        "rss_tool": _SOURCE_RSS_MEASUREMENT_TOOL,
    }


def _system_tool(name: str) -> str | None:
    """Admit a real executable selected outside the caller's PATH.

    A malformed resolver result must not turn resource-limited native replay
    into a child launch with an unverified limiter or RSS measurement utility.

    Returns:
        The admitted system executable path or None if unavailable.

    """
    try:
        resolved = shutil.which(name, path=_SOURCE_SYSTEM_TOOL_SEARCH_PATH)
    except Exception as error:
        message = f"host-C resource tool lookup failed: {name}"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if resolved is None:
        return None
    if (
        _NATIVE_TYPE(resolved) is not str
        or not resolved
        or "\0" in resolved
        or not Path(resolved).is_absolute()
    ):
        _fail(f"host-C resource tool has invalid executable path: {name}")
    try:
        _ = os.fsencode(resolved)
        details = Path(resolved).lstat()
        if _NATIVE_TYPE(details) is not _NATIVE_STAT_RESULT:
            _fail(f"host-C resource tool path inspection invalid: {name}")
        mode = details.st_mode
        executable = os.access(resolved, os.X_OK)
        if _NATIVE_TYPE(executable) is not bool:
            _fail(f"host-C resource tool access inspection invalid: {name}")
    except _SOURCE_HOST_ORACLE_ERROR:
        raise
    except Exception as error:
        message = f"host-C resource tool path inspection failed: {name}"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if not _NATIVE_S_ISREG(mode) or not executable:
        _fail(f"host-C resource tool is not a physical executable: {name}")
    return resolved


def _limited_command(command: list[str]) -> list[str]:
    if sys.platform != _SOURCE_LINUX_PLATFORM:
        _fail("host-C child resource controls require Linux")
    utility = _system_tool(_SOURCE_RESOURCE_LIMIT_TOOL)
    if utility is None:
        _fail("host-C child resource controls require util-linux prlimit")
    memory = _SOURCE_CHILD_VIRTUAL_MEMORY_MIB * _SOURCE_MIB_BYTES
    return [
        utility,
        f"--as={memory}:{memory}",
        f"--cpu={_SOURCE_CHILD_CPU_SECONDS}:{_SOURCE_CHILD_CPU_SECONDS}",
        f"--fsize={_SOURCE_CHILD_FILE_BYTES}:{_SOURCE_CHILD_FILE_BYTES}",
        "--",
        *command,
    ]


def require_child_resource_controls() -> None:
    """Refuse new studies unless the limiter and RSS measurer are present."""
    _ = _limited_command([])
    if _system_tool(_SOURCE_RSS_MEASUREMENT_TOOL) is None:
        _fail("host-C child RSS measurement requires GNU time")


def _kill_child_group(child: sp.Popen[bytes]) -> None:
    # Linux negative PID targets the child's separate session/process group.
    # A zero or negative PID would instead signal our own process group or a
    # foreign process. Reject it before any signal; _finish_child retains
    # its direct-child fallback and bounded reap on this typed failure.
    pid = child.pid
    if type(pid) is not int or pid <= 0:
        _fail(
            "host-C challenge oracle child PID was not a native positive "
            "integer"
        )
    # This is a Linux-only transport, but the cross-platform type-checking
    # profile does not expose os.getpgid. Require the host capability at
    # runtime.
    group_lookup = getattr(os, "getpgid", None)
    if not callable(group_lookup):
        _fail("host-C challenge oracle caller process group lookup unavailable")
    caller_group: object = group_lookup(0)
    if type(caller_group) is not int or caller_group <= 0:
        _fail("host-C challenge oracle caller group identity was not native")
    if pid == caller_group:
        _fail("host-C challenge oracle child PID targets caller process group")
    # Only a native ESRCH is evidence of an already-missing group. A foreign
    # subclass can falsely claim absence and must trigger direct-child fallback.
    try:
        receipt = os.kill(-pid, _SOURCE_GROUP_TERMINATION_SIGNAL)
    except ProcessLookupError as error:
        if type(error) is ProcessLookupError:
            return
        raise
    if receipt is not None:
        _fail("host-C challenge oracle group signal returned nonnative receipt")


def _ascii_digits(value: bytes) -> bool:
    return value.isascii() and value.isdigit()


def _read_stage_rss(path: Path) -> int:
    from benchmarks.arena import evidence  # ruff: ignore[import-outside-top-level]

    try:
        raw = evidence.read_bounded_regular(
            path.parent, path.name, limit=_SOURCE_RSS_REPORT_MAX_BYTES
        )
    except Exception as error:
        message = "host-C child RSS observation missing or unsafe"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if type(raw) is not bytes or len(raw) > _SOURCE_RSS_REPORT_MAX_BYTES:
        _fail("host-C child RSS observation returned invalid bytes")
    if not raw.endswith(b"\n") or not _ascii_digits(raw[:-1]):
        _fail("host-C child RSS observation missing or malformed")
    peak_kib = int(raw[:-1])
    maximum_peak_kib = (
        _SOURCE_CHILD_VIRTUAL_MEMORY_MIB
        * _SOURCE_MIB_BYTES
        // _SOURCE_KIB_BYTES
    )
    if not 0 < peak_kib <= maximum_peak_kib:
        _fail("host-C child RSS observation outside child limits")
    return peak_kib * _SOURCE_KIB_BYTES


def _finish_child(child: sp.Popen[bytes]) -> int:
    """Reap the direct child and require a consistent native wait receipt.

    Returns:
        The exact reaped process exit code, including unsuccessful statuses.

    """
    failures: list[Exception] = []
    reaped: object = None
    try:
        _kill_child_group(child)
    except Exception as error:
        failures.append(error)
        # A group-signal failure must not skip the direct-child fallback.
        # A foreign poll result cannot establish that the child has exited.
        try:
            polled = child.poll()
            if polled is not None and type(polled) is not int:
                failures.append(
                    _SOURCE_HOST_ORACLE_ERROR(
                        "host-C challenge oracle child poll was nonnative"
                    )
                )
            if polled is None or type(polled) is not int:
                direct_receipt = child.kill()
                if direct_receipt is not None:
                    _fail(
                        "host-C challenge oracle direct kill returned "
                        "nonnative receipt"
                    )
        except Exception as direct_error:
            failures.append(direct_error)
    try:
        reaped = child.wait(timeout=1)
    except sp.TimeoutExpired as error:
        # A foreign timeout subclass is not trusted evidence of ordinary
        # deadline exhaustion. Still attempt bounded direct kill and reap,
        # but never report a clean exit when the first wait was untrusted.
        if type(error) is not sp.TimeoutExpired:
            failures.append(error)
        # The original group may have become unavailable while its direct
        # child is still alive; retry one bounded direct kill and reap.
        try:
            direct_receipt = child.kill()
            # Attempt the bounded reap even after a forged kill acknowledgement.
            reaped = child.wait(timeout=1)
            if direct_receipt is not None:
                _fail(
                    "host-C challenge oracle direct kill returned "
                    "nonnative receipt"
                )
        except Exception as error:
            failures.append(error)
    except Exception as error:
        failures.append(error)
    if failures:
        message = "host-C challenge oracle child cleanup failed"
        failure = _SOURCE_HOST_ORACLE_ERROR(message)
        for _ in failures[1:]:
            failure.add_note("additional host-C child cleanup failure")
        raise failure from failures[0]
    if (
        type(reaped) is not int
        or type(child.returncode) is not int
        or reaped != child.returncode
    ):
        _fail("host-C challenge oracle child exit receipt disagrees with wait")
    return reaped


def _wait_child(child: sp.Popen[bytes], label: str) -> None:
    observed: object = None
    reaped: int | None = None
    try:
        try:
            _ = child.communicate(timeout=_SOURCE_SUBPROCESS_TIMEOUT_SECONDS)
            observed = child.returncode
        except sp.TimeoutExpired as error:
            message = f"host-C challenge oracle {label} timed out"
            raise _SOURCE_HOST_ORACLE_ERROR(message) from error
        except Exception as error:
            message = f"host-C challenge oracle {label} transport failed"
            raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    finally:
        original = sys.exception()
        try:
            reaped = _finish_child(child)
        except _SOURCE_HOST_ORACLE_ERROR as error:
            if original is None:
                raise
            # Keep the original exception even if it overrides add_note.
            BaseException.add_note(
                original,
                f"host-C cleanup also failed: {_cleanup_error_detail(error)}",
            )
    if type(observed) is not int or reaped is None or observed != reaped:
        _fail(
            f"host-C challenge oracle {label} inconsistent child exit receipt"
        )
    if reaped != 0:
        _fail(f"host-C challenge oracle {label} failed")


def _close_rss_temporary_descriptor(descriptor: int) -> None:
    try:
        receipt = os.close(descriptor)
    except Exception as error:
        message = "host-C challenge oracle RSS descriptor close failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if receipt is not None:
        _fail("host-C challenge oracle RSS descriptor close receipt invalid")


def _admit_rss_temporary_receipt(receipt: object, cwd: Path) -> tuple[int, str]:
    if _NATIVE_TYPE(receipt) is not tuple or len(receipt) != 2:
        _fail("host-C challenge oracle RSS temporary receipt invalid")
    descriptor, pathname = receipt
    if (
        _NATIVE_TYPE(descriptor) is not int
        or descriptor < 0
        or descriptor > _SOURCE_MAX_NATIVE_DESCRIPTOR
    ):
        _fail("host-C challenge oracle RSS temporary descriptor invalid")
    if (
        _NATIVE_TYPE(pathname) is not str
        or "\x00" in pathname
        or Path(pathname).parent != cwd
        or not Path(pathname).name.startswith(RSS_TEMP_PREFIX)
        or not Path(pathname).name.endswith(RSS_TEMP_SUFFIX)
    ):
        _close_rss_temporary_descriptor(descriptor)
        _fail("host-C challenge oracle RSS temporary pathname invalid")
    try:
        opened = os.fstat(descriptor)
        named = Path(pathname).lstat()
    except Exception as error:
        _close_rss_temporary_descriptor(descriptor)
        message = "host-C challenge oracle RSS temporary inode unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if (
        _NATIVE_TYPE(opened) is not _NATIVE_STAT_RESULT
        or _NATIVE_TYPE(named) is not _NATIVE_STAT_RESULT
        or not _NATIVE_S_ISREG(opened.st_mode)
        or not _NATIVE_S_ISREG(named.st_mode)
        or opened.st_dev != named.st_dev
        or opened.st_ino != named.st_ino
        or opened.st_nlink != 1
        or named.st_nlink != 1
    ):
        _close_rss_temporary_descriptor(descriptor)
        _fail("host-C challenge oracle RSS temporary inode mismatch")
    return descriptor, pathname


def _bounded_child(command: list[str], cwd: Path, label: str) -> int:
    limited = _limited_command(command)
    time_tool = _system_tool(_SOURCE_RSS_MEASUREMENT_TOOL)
    if time_tool is None:
        _fail("host-C child RSS measurement requires GNU time")
    try:
        temporary = tempfile.mkstemp(
            dir=cwd,
            prefix=RSS_TEMP_PREFIX,
            suffix=RSS_TEMP_SUFFIX,
        )
    except Exception as error:
        message = "host-C challenge oracle RSS temporary receipt unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    fd, output_path = _admit_rss_temporary_receipt(temporary, cwd)
    try:
        _close_rss_temporary_descriptor(fd)
        # Retain the exact prepared argv independently of a child transport
        # that can mutate its list before returning a success-looking handle.
        command_receipt = [
            time_tool,
            "--format=%M",
            "--output",
            output_path,
            "--",
            *limited,
        ]
        expected_command = command_receipt.copy()
        try:
            child = sp.Popen(  # ruff: ignore[subprocess-without-shell-equals-true]
                command_receipt,
                cwd=cwd,
                shell=False,
                stdin=sp.DEVNULL,
                stdout=sp.DEVNULL,
                stderr=sp.DEVNULL,
                start_new_session=True,
            )
        except Exception as error:
            message = f"host-C challenge oracle {label} could not start"
            raise _SOURCE_HOST_ORACLE_ERROR(message) from error
        _wait_child(child, label)
        # A successful child wait is not evidence that Popen represented the
        # stage we requested. Only the unmodified native argv object passed
        # to Popen may authorize its RSS receipt.
        try:
            launched_arguments = child.args
        except Exception as error:
            message = (
                "host-C challenge oracle child command receipt unavailable"
            )
            raise _SOURCE_HOST_ORACLE_ERROR(message) from error
        if (
            type(launched_arguments) is not list
            or launched_arguments is not command_receipt
            or len(launched_arguments) != len(expected_command)
            or any(
                type(argument) is not str or argument != expected
                for argument, expected in zip(
                    launched_arguments, expected_command, strict=True
                )
            )
        ):
            _fail("host-C challenge oracle child command receipt mismatch")
        return _read_stage_rss(Path(output_path))
    finally:
        primary = sys.exception()
        try:
            Path(output_path).unlink(missing_ok=True)
        except Exception as error:
            if primary is not None:
                # Cleanup cannot dispatch a foreign primary note method.
                BaseException.add_note(
                    primary,
                    "host-C RSS receipt cleanup also "
                    f"failed: {_cleanup_error_detail(error)}",
                )
            else:
                message = "host-C challenge oracle RSS receipt cleanup failed"
                raise _SOURCE_HOST_ORACLE_ERROR(message) from error


def _run(command: list[str], cwd: Path, label: str) -> int:
    """Execute one limited host stage and return its kernel peak RSS bytes.

    Returns:
        GNU time ru_maxrss converted from Linux KiB to bytes.

    """
    return _bounded_child(command, cwd, label)


def _replay_mode(directory: Path, mode: str) -> int:
    source = directory / "program.c"
    harness = directory / "oracle-harness.c"
    obj = directory / "challenge.o"
    binary = directory / "oracle-check"
    compile_rss = _run(
        [
            str(_PINNED_CLANG),
            "-std=c23",
            "-Wall",
            "-Wextra",
            "-Werror",
            mode,
            "-Dmain=malbolge_generated_main",
            "-c",
            str(source),
            "-o",
            str(obj),
        ],
        directory,
        f"{mode} compile",
    )
    link_rss = _run(
        [str(_PINNED_CLANG), str(obj), str(harness), "-o", str(binary)],
        directory,
        f"{mode} link",
    )
    execute_rss = _run([str(binary)], directory, f"{mode} execute")
    return max(compile_rss, link_rss, execute_rss)


def _bounded_nodes(nodes: object, *, limit: int, scope: str) -> None:
    if type(nodes) is not int or nodes < 1:
        _fail(f"host-C {scope} identity requires positive integer nodes")
    if nodes > limit:
        _fail(f"host-C {scope} exceeds {limit}-node limit")


def _generate_canonical(
    identity: generate.ChallengeIdentity,
    *,
    scope: str,
) -> generate.GeneratedChallenge:
    """Require native canonical generator bytes before any host-C execution.

    Returns:
        The admitted canonical generated challenge.

    """
    try:
        generated = generate.generate(identity)
    except generate.ChallengeError as error:
        message = f"host-C {scope} identity cannot regenerate"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    except Exception as error:
        message = f"host-C {scope} regeneration dependency failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if type(generated) is not _CANONICAL_RESULT:
        _fail("host-C canonical challenge generator returned invalid payload")
    try:
        payloads = (generated.source, generated.oracle, generated.manifest)
    except Exception as error:
        # Even an exact native dataclass may have unset slots; the missing
        # payload must not escape as an untyped host attribute error.
        message = (
            "host-C canonical challenge generator returned invalid payload"
        )
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if any(type(payload) is not bytes for payload in payloads):
        _fail("host-C canonical challenge generator returned invalid payload")
    # A native-shaped successful receipt from a replaced generator cannot
    # independently establish the very C/oracle source it advertises. Keep
    # dependency failures and malformed return types typed above.
    if generate.generate is not _CANONICAL_GENERATE:
        _fail("host-C canonical challenge generator provider changed")
    return generated


def _canonical_payload(
    case: dict[str, Any],
    profile: str,
    source_sha256: str,
) -> generate.GeneratedChallenge:
    if (
        type(case) is not dict
        or any(type(key) is not str for key in case)
        or not REQUIRED_CASE_FIELDS.issubset(case)
    ):
        _fail("host-C challenge oracle identity requires complete case fields")
    if type(case["family"]) is not str:
        _fail("host-C challenge oracle identity requires a string family")
    if type(case["version"]) is not int or type(case["seed"]) is not int:
        _fail(
            "host-C challenge oracle identity requires integer version and seed"
        )
    if (
        type(source_sha256) is not str
        or len(source_sha256) != 64
        or any(char not in "0123456789abcdef" for char in source_sha256)
    ):
        _fail("host-C challenge oracle source requires canonical SHA-256")
    _bounded_nodes(
        case["difficulty"],
        limit=_SOURCE_MAX_REPLAY_NODES,
        scope="challenge oracle",
    )
    generated = _generate_canonical(
        _CANONICAL_IDENTITY(
            family=case["family"],
            version=case["version"],
            seed=case["seed"],
            profile=profile,
            nodes=case["difficulty"],
        ),
        scope="challenge",
    )
    try:
        digest = sha256(generated.source).hexdigest()
        # The mutable hashlib.sha256 attribute may alias a forged provider.
        independent = hashlib.new("sha256", generated.source).hexdigest()
        source_bound = _NATIVE_SHA256(generated.source).hexdigest()
    except Exception as error:
        # Hashing is a dependency; its faults must remain typed replay
        # failures without invoking foreign exception formatting hooks.
        message = "host-C challenge source hash computation failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if (
        type(digest) is not str
        or type(independent) is not str
        or type(source_bound) is not str
        or len(digest) != 64
        or len(independent) != 64
        or len(source_bound) != 64
        or digest != source_bound
        or independent != source_bound
        or digest != source_sha256
        or len(generated.oracle) != ORACLE_BYTES
    ):
        _fail("host-C challenge oracle source or output identity differs")
    return generated


# The imported scanner provider must own workspace inventory. A native scan
# iterator redirected to another empty directory is not admission evidence.
_SYSTEM_SCANDIR = os.scandir


def _admit_native_workspace_receipt(receipt: object, *, prefix: str) -> Path:
    """Reject redirected temporary paths before writing or trusting cleanup.

    The return from a temporary context is only an observed filesystem path,
    not proof of race-free ownership. A rejected path must never reach
    TemporaryDirectory.__exit__, which could recursively remove it.

    Returns:
        The admitted physical temporary workspace.

    """
    if (
        _NATIVE_TYPE(receipt) is not str
        or not receipt
        or _NATIVE_TYPE(prefix) is not str
    ):
        _fail("host-C workspace context returned invalid path receipt")
    try:
        directory = Path(receipt)
        if (
            not directory.is_absolute()
            or str(directory) != receipt
            or directory.parent != _TEMP
            or not directory.name.startswith(prefix)
            or directory.name == prefix
        ):
            _fail("host-C workspace context returned foreign path")
        details = directory.lstat()
    except _SOURCE_HOST_ORACLE_ERROR:
        raise
    except Exception as error:
        message = "host-C workspace context path unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if _NATIVE_TYPE(details) is not _NATIVE_STAT_RESULT or not _NATIVE_S_ISDIR(
        details.st_mode
    ):
        _fail("host-C workspace context requires a physical directory")
    try:
        # The scanner's context hooks can redirect entry or suppress a failed
        # nonempty check. Inspect the iterator itself and close it explicitly.
        entries = os.scandir(directory)
        try:
            if os.scandir is not _SYSTEM_SCANDIR:
                _fail("host-C workspace context returned foreign scan provider")
            occupied = next(entries, None) is not None
        finally:
            if entries.close() is not None:
                _fail("host-C workspace context scan close receipt invalid")
        if occupied:
            _fail(
                "host-C workspace context requires an initially empty directory"
            )
    except _SOURCE_HOST_ORACLE_ERROR:
        raise
    except Exception as error:
        message = "host-C workspace context inventory unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    return directory


@contextmanager
def _native_workspace(prefix: str) -> Iterator[Path]:
    """Preserve an original replay failure if workspace cleanup also fails.

    Yields:
        The admitted temporary workspace directory.

    """
    workspace = tempfile.TemporaryDirectory(prefix=prefix, dir=_TEMP)
    temporary = workspace.__enter__()
    # Do not call __exit__ on a forged return: cleanup could delete a foreign
    # directory. Ordinary valid allocations retain their prior cleanup path.
    directory = _admit_native_workspace_receipt(temporary, prefix=prefix)
    # __exit__ removes the context's own name, not necessarily __enter__'s
    # returned path. Reject mismatched removal targets before guest work.
    try:
        cleanup_name = workspace.name
    except Exception as error:
        message = "host-C workspace context cleanup target unavailable"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if type(cleanup_name) is not str or cleanup_name != temporary:
        _fail("host-C workspace context cleanup target mismatches entry")
    try:
        yield directory
    except BaseException as primary:
        try:
            receipt: object = workspace.__exit__(
                type(primary), primary, primary.__traceback__
            )
        except Exception as cleanup:
            BaseException.add_note(
                primary,
                "host-C workspace cleanup also failed:"
                f" {_cleanup_error_detail(cleanup)}",
            )
        else:
            if receipt is not None:
                BaseException.add_note(
                    primary, "host-C workspace cleanup returned invalid receipt"
                )
        raise
    else:
        try:
            receipt = workspace.__exit__(None, None, None)
        except Exception as error:
            message = "host-C workspace cleanup failed"
            raise _SOURCE_HOST_ORACLE_ERROR(message) from error
        if receipt is not None:
            _fail("host-C workspace cleanup returned invalid receipt")


@contextmanager
def _checked_native_workspace(prefix: str) -> Iterator[Path]:
    """Retain replay failure despite a substituted context exit.

    Yields:
        The checked temporary workspace directory.

    """
    primary: BaseException | None = None
    try:
        with _native_workspace(prefix) as directory:
            try:
                yield directory
            except BaseException as error:
                primary = error
                raise
    except Exception as error:
        if primary is not None and error is not primary:
            BaseException.add_note(
                primary,
                "host-C workspace cleanup also failed: "
                + _cleanup_error_detail(error),
            )
            raise primary
        raise
    if primary is not None:
        raise primary


def replay_one(
    case: dict[str, Any],
    profile: str,
    source_sha256: str,
) -> str:
    """Replay generated C entry result against the generator oracle.

    The caller must first admit retained bundle bytes through the canonical
    challenge generator and ensure the supplied source digest was checked.
    Re-generating here prevents an unreviewed candidate source from executing.

    Returns:
        Canonical source hash checked by both native optimization modes.

    """
    _require_local_scratch_root()
    generated = _canonical_payload(case, profile, source_sha256)
    try:
        with _checked_native_workspace("arena-host-c-oracle-") as directory:
            _write_canonical_source(directory, generated)
            for mode in _SOURCE_OPTIMIZATION_MODES:
                _replay_mode(directory, mode)
    except Exception as error:
        if type(error) is _SOURCE_HOST_ORACLE_ERROR:
            raise
        message = "host-C oracle workspace creation, I/O, or cleanup failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    return source_sha256


def _reference_source(
    identity: generate.ChallengeIdentity,
    mode: str,
) -> generate.GeneratedChallenge:
    if type(mode) is not str or mode not in _SOURCE_OPTIMIZATION_MODES:
        _fail("unsupported host-C reference optimization mode")
    if type(identity) is not _CANONICAL_IDENTITY:
        _fail("host-C reference identity requires canonical challenge fields")
    if (
        type(identity.family) is not str
        or type(identity.version) is not int
        or type(identity.seed) is not int
        or type(identity.profile) is not str
    ):
        _fail("host-C reference identity requires native challenge fields")
    _bounded_nodes(
        identity.nodes, limit=_SOURCE_MAX_REPLAY_NODES, scope="reference"
    )
    _require_local_scratch_root()
    return _generate_canonical(identity, scope="reference")


def _write_canonical_source(
    directory: Path,
    generated: generate.GeneratedChallenge,
) -> None:
    """Require acknowledged complete source and oracle-harness byte writes."""
    for name, payload in (
        ("program.c", generated.source),
        ("oracle-harness.c", _harness(generated.oracle)),
    ):
        written = (directory / name).write_bytes(payload)
        if type(written) is not int or written != len(payload):
            _fail(
                "host-C canonical source write did not accept exact byte count"
            )


def _read_reference_executable(directory: Path) -> bytes:
    """Admit a bounded, stable physical executable from a completed host stage.

    Returns:
        Exact bytes of the independently checked compiler output.

    """
    from benchmarks.arena import evidence  # ruff: ignore[import-outside-top-level]

    try:
        raw = evidence.read_bounded_regular(
            directory, "oracle-check", limit=_SOURCE_CHILD_FILE_BYTES
        )
    except Exception as error:
        message = "host-C reference executable missing or unsafe"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    if type(raw) is not bytes or not raw or len(raw) > _SOURCE_CHILD_FILE_BYTES:
        _fail("host-C reference executable returned invalid bytes")
    return raw


def rebuild_reference(
    identity: generate.ChallengeIdentity,
    mode: str,
) -> bytes:
    """Independently build and execute the canonical host-C entry harness.

    No retained trial binary is executed, no old output path is read, and the
    original wall-clock cost cannot be reconstructed from a fresh compilation.

    Returns:
        The newly compiled native executable bytes for exact same-host review.

    """
    generated = _reference_source(identity, mode)
    try:
        with _checked_native_workspace("arena-host-c-rebuild-") as directory:
            _write_canonical_source(directory, generated)
            _replay_mode(directory, mode)
            return _read_reference_executable(directory)
    except Exception as error:
        if type(error) is _SOURCE_HOST_ORACLE_ERROR:
            raise
        message = "host-C reference workspace creation, I/O, or cleanup failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error


def measure_reference(
    identity: generate.ChallengeIdentity,
    mode: str,
) -> ReferenceMeasurement:
    """Measure canonical host-C reference compilation through oracle replay.

    This is a measured HOST-C reference stage, not a Malbolge artifact or
    a certified external optimizer result. Wall time includes native compile,
    link, process startup and the independent return-value harness execution.

    Returns:
        Exact observed elapsed nanoseconds and successful executable bytes.

    """
    generated = _reference_source(identity, mode)
    try:
        with _checked_native_workspace("arena-host-c-measure-") as directory:
            _write_canonical_source(directory, generated)
            started = time.perf_counter_ns()
            peak_rss = _replay_mode(directory, mode)
            elapsed = time.perf_counter_ns() - started
            artifact = _read_reference_executable(directory)
    except Exception as error:
        if type(error) is _SOURCE_HOST_ORACLE_ERROR:
            raise
        message = "host-C reference workspace creation, I/O, or cleanup failed"
        raise _SOURCE_HOST_ORACLE_ERROR(message) from error
    return ReferenceMeasurement(
        elapsed_ns=elapsed,
        executable=artifact,
        peak_rss_bytes=peak_rss,
    )
