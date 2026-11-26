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
#   - The repository behavior implemented by this source file.
# - Must-Not:
#   - Bypass the contracts or authority boundaries of its owning package.
# - Allows:
#   - Inputs: values admitted by the file's public or internal interface.
#   - Outputs: deterministic values or effects declared by that interface.
#   - Side effects: only those explicitly owned by the implementation.
# - Split-When:
#   - Split when one responsibility gains an independent lifecycle.
# - Merge-When:
#   - Merge when another file owns the exact same responsibility.
# - Summary:
#   - Validate the research algorithm semantic mirror and local-output contract.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Validate the research algorithm semantic mirror and local-output contract."""

from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
from stat import S_ISDIR
from stat import S_ISLNK
from stat import S_ISREG

# jig-ignore-next-line: indivisible reviewed identifier
import subprocess  # ruff: ignore[suspicious-subprocess-import] - fixed Git argv, never a shell command.
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import cast

from scripts.repository_root import repository_root
from scripts.research_layout import STATE_GRAPH_ID
from scripts.research_layout import research_algorithm_directories
from scripts.research_layout import research_algorithm_test_directory
from scripts.research_layout import research_id_alias_key
from scripts.research_layout import research_id_is_portable

if TYPE_CHECKING:
    from collections.abc import Callable
    from typing import TextIO

ROOT = repository_root(Path(__file__))
DOCUMENT_ROOT = ROOT / "docs" / "research" / "algorithms"
GIT = "git"
NON_RESEARCH_ALGORITHM_IDS = frozenset({"diff", "doom"})
PARENT_COMPONENT = ".."
LAYOUT_PAIR_LENGTH = 2
NATIVE_HOST_ERRORS = (OSError, ValueError, TypeError, RuntimeError)


class ResearchMirrorError(ValueError):
    """Deterministic research-mirror identity or artifact-layout failure."""


@dataclass(frozen=True, slots=True)
class MirrorEntry:
    """One stable research ID and its two repository mirror directories."""

    document: Path
    executable: Path
    research_id: str


def _fail(message: str) -> Never:
    raise ResearchMirrorError(message)


def _host_error_detail(error: Exception) -> str:
    """Keep native host error details without invoking caller-owned hooks.

    Returns:
        Built-in diagnostic text or an untrusted exception type label.

    """
    if type(error) in NATIVE_HOST_ERRORS:
        return str(error)
    return type(error).__name__


def _native_status(receipt: object, context: str) -> os.stat_result:
    """Accept exact native filesystem status before inspecting its fields.

    Returns:
        The validated native filesystem status.

    """
    if type(receipt) is not os.stat_result:
        _fail(f"{context} requires native stat receipt")
    if type(receipt.st_mode) is not int:
        _fail(f"{context} requires native stat mode")
    return receipt


def _redirected_status(
    path: Path, status: os.stat_result, context: str
) -> bool:
    """Reject foreign junction truthiness even for a native path status.

    Returns:
        Whether the component redirects traversal.

    """
    if S_ISLNK(status.st_mode):
        return True
    verdict = path.is_junction()
    if type(verdict) is not bool:
        _fail(f"{context} requires native junction receipt")
    return verdict


def _relative_physical_path(path: Path, context: str) -> Path:
    try:
        relative = path.relative_to(ROOT)
    except ValueError:
        _fail(f"{context} must be under the repository root: {path}")
    if PARENT_COMPONENT in relative.parts:
        _fail(f"{context} must not escape the repository root: {path}")
    return relative


def _inspect_component(path: Path, context: str) -> tuple[os.stat_result, bool]:
    try:
        status = _native_status(path.lstat(), context)
        redirected = _redirected_status(path, status, context)
    except ResearchMirrorError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise ResearchMirrorError(
            f"{context} status failed: {detail}"
        ) from error
    return status, redirected


def _physical_status(path: Path, context: str) -> os.stat_result:
    """Check every in-root path component without following a redirect.

    Returns:
        Native status for the final component.

    """
    relative = _relative_physical_path(path, context)
    current = ROOT
    status = None
    for index, component in enumerate(relative.parts):
        current /= component
        status, redirected = _inspect_component(current, context)
        if redirected:
            _fail(f"{context} must not redirect: {relative.as_posix()}")
        if index != len(relative.parts) - 1 and not S_ISDIR(status.st_mode):
            _fail(
                f"{context} ancestor must be a directory: {relative.as_posix()}"
            )
    if status is None:
        _fail(f"{context} cannot be the repository root")
    return status


def _directory_children(root: Path) -> tuple[Path, ...]:
    try:
        return tuple(root.iterdir())
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise ResearchMirrorError(
            f"research mirror scan failed: {detail}"
        ) from error


def _directory_entry_name(root: Path, path: Path, seen_names: set[str]) -> str:
    if type(path) is not type(root) or path.parent != root:
        _fail("research mirror scan requires native immediate directory entry")
    identifier = path.name
    if identifier in seen_names:
        _fail(f"research mirror scan duplicate directory entry: {identifier}")
    seen_names.add(identifier)
    return identifier


def _directory_ids(root: Path) -> frozenset[str]:
    _require_directory(root, "research mirror root")
    identifiers: set[str] = set()
    seen_names: set[str] = set()
    for path in _directory_children(root):
        identifier = _directory_entry_name(root, path, seen_names)
        if identifier.startswith("."):
            continue
        status, redirected = _inspect_component(path, "research mirror ID")
        if redirected:
            _fail(f"research mirror ID must not redirect: {identifier}")
        if S_ISDIR(status.st_mode):
            identifiers.add(identifier)
    return frozenset(identifiers)


def _native_research_id_set(value: object, context: str) -> frozenset[str]:
    """Admit exact immutable string sets before set comparisons or sorting.

    Returns:
        The native set of research identity strings.

    """
    if type(value) is not frozenset:
        _fail(f"{context} requires native immutable ID set")
    identifiers = cast("frozenset[object]", value)
    if any(type(identifier) is not str for identifier in identifiers):
        _fail(f"{context} contains non-native research ID")
    return cast("frozenset[str]", value)


def validate_id_sets(
    document_ids: frozenset[str],
    executable_ids: frozenset[str],
) -> tuple[str, ...]:
    """Return stable mirror IDs after exact two-sided identity validation.

    Returns:
        Sorted stable research IDs when both mirror roots contain the same set.

    """
    document_ids = _native_research_id_set(document_ids, "document mirror")
    executable_ids = _native_research_id_set(
        executable_ids, "executable mirror"
    )
    document_only = sorted(document_ids - executable_ids)
    executable_only = sorted(executable_ids - document_ids)
    if document_only or executable_only:
        message = (
            f"research mirror IDs differ: document_only={document_only}, "
            f"executable_only={executable_only}"
        )
        _fail(message)
    if not document_ids:
        _fail("research mirror contains no algorithm IDs")
    _validate_portable_ids(sorted(document_ids))
    return tuple(sorted(document_ids))


def _validate_portable_ids(identifiers: list[str]) -> None:
    casefolded: dict[str, str] = {}
    for identifier in identifiers:
        if not research_id_is_portable(identifier):
            _fail(f"research ID not portable across hosts: {identifier}")
        previous = casefolded.setdefault(
            research_id_alias_key(identifier), identifier
        )
        if previous != identifier:
            message = (
                f"case-insensitive research mirror ID collision: {previous}"
            )
            _fail(f"{message} and {identifier}")


def executable_research_ids(executable_ids: frozenset[str]) -> frozenset[str]:
    """Remove explicitly classified non-research algorithm-suite IDs.

    Returns:
        Executable IDs that remain subject to the academic mirror contract.

    """
    native_ids = _native_research_id_set(executable_ids, "executable research")
    return native_ids - NON_RESEARCH_ALGORITHM_IDS


def _layout_pair(pair: object) -> tuple[str, Path]:
    if type(pair) is not tuple:
        _fail("research mirror discovery requires native ID/path pair")
    members = cast("tuple[object, ...]", pair)
    if len(members) != LAYOUT_PAIR_LENGTH:
        _fail("research mirror discovery requires native ID/path pair")
    research_id, directory = members
    if type(research_id) is not str or type(directory) is not type(ROOT):
        _fail("research mirror discovery requires native ID/path members")
    return research_id, directory


def _expected_layout_path(research_id: str) -> Path:
    if research_id == STATE_GRAPH_ID:
        return ROOT / "src/research/algorithms/composition/state-graph"
    return ROOT / "src/research/algorithms/domain/algorithms" / research_id


def _index_layout(discovered: object) -> dict[str, Path]:
    if type(discovered) is not tuple:
        _fail("research mirror discovery requires native layout receipt")
    executable_by_id: dict[str, Path] = {}
    for pair in cast("tuple[object, ...]", discovered):
        research_id, directory = _layout_pair(pair)
        if directory != _expected_layout_path(research_id):
            context = "research mirror discovery has noncanonical path"
            _fail(f"{context}: {research_id}")
        if research_id in executable_by_id:
            _fail(f"research mirror discovery has duplicate ID: {research_id}")
        executable_by_id[research_id] = directory
    return executable_by_id


def _discover_layout() -> dict[str, Path]:
    try:
        return _index_layout(research_algorithm_directories(ROOT))
    except ResearchMirrorError:
        raise
    except (OSError, ValueError, TypeError, RuntimeError) as error:
        detail = _host_error_detail(error)
        raise ResearchMirrorError(
            f"research mirror discovery failed: {detail}"
        ) from error


def _entries() -> tuple[MirrorEntry, ...]:
    executable_by_id = _discover_layout()
    research_ids = validate_id_sets(
        _directory_ids(DOCUMENT_ROOT),
        executable_research_ids(frozenset(executable_by_id)),
    )
    return tuple(
        MirrorEntry(
            document=DOCUMENT_ROOT / research_id,
            executable=executable_by_id[research_id],
            research_id=research_id,
        )
        for research_id in research_ids
    )


def _require_directory(path: Path, context: str) -> None:
    status = _physical_status(path, context)
    if not S_ISDIR(status.st_mode):
        _fail(f"{context} directory not found: {path.relative_to(ROOT)}")


def _require_file(path: Path, context: str) -> None:
    status = _physical_status(path, context)
    if not S_ISREG(status.st_mode):
        _fail(f"{context} file not found: {path.relative_to(ROOT)}")


def _out_directory(entry: MirrorEntry) -> str:
    """Select the complete output directory, not a single probe filename.

    Returns:
        Repository-relative Git directory probe.

    """
    return (entry.executable / "out").relative_to(ROOT).as_posix() + "/"


def _out_is_ignored(entry: MirrorEntry) -> bool:
    command = [
        GIT,
        "check-ignore",
        "--quiet",
        "--no-index",
        "--",
        _out_directory(entry),
    ]
    # jig-ignore-next-line: indivisible reviewed identifier
    try:
        completed = subprocess.run(  # ruff: ignore[subprocess-without-shell-equals-true] - fixed Git argv, no shell.
            command.copy(),
            cwd=ROOT,
            check=False,
            shell=False,
            timeout=15,
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        subprocess.TimeoutExpired,
    ) as error:
        detail = _host_error_detail(error)
        raise ResearchMirrorError(
            f"Git ignore probe failed: {detail}"
        ) from error
    returncode = _git_ignore_returncode(completed, command)
    if returncode not in {0, 1}:
        message = (
            "git check-ignore failed for research output probe: "
            f"{entry.research_id} exit={returncode}"
        )
        _fail(message)
    return returncode == 0


def _git_ignore_returncode(completed: object, command: list[str]) -> int:
    if type(completed) is not subprocess.CompletedProcess:
        _fail("malformed Git ignore process receipt")
    native = cast("subprocess.CompletedProcess[object]", completed)
    argv = cast("object", native.args)
    if type(argv) is not list or type(native.returncode) is not int:
        _fail("malformed Git ignore process receipt")
    observed = cast("list[object]", argv)
    if (
        len(observed) != len(command)
        or any(type(argument) is not str for argument in observed)
        or observed != command
    ):
        _fail("malformed Git ignore process receipt")
    return native.returncode


def _validate_entry(
    entry: MirrorEntry,
    output_policy: Callable[[MirrorEntry], bool],
) -> None:
    _require_file(entry.document / "README.md", f"{entry.research_id} document")
    _require_file(
        entry.document / "research.md",
        f"{entry.research_id} research record",
    )
    _require_file(
        entry.executable / "README.md",
        f"{entry.research_id} executable",
    )
    _require_file(
        entry.executable / "experiment.toml",
        f"{entry.research_id} experiment configuration",
    )
    _require_file(
        entry.executable / "lifecycle.toml",
        f"{entry.research_id} lifecycle configuration",
    )
    _require_directory(
        research_algorithm_test_directory(ROOT, entry.research_id),
        f"{entry.research_id} executable tests",
    )
    ignored = output_policy(entry)
    if type(ignored) is not bool:
        _fail(
            f"{entry.research_id} output policy requires native boolean verdict"
        )
    if not ignored:
        message = (
            "research output is not Git ignored: "
            f"{(entry.executable / "out").relative_to(ROOT).as_posix()}/"
        )
        _fail(message)


def validate_repository(
    output_policy: Callable[[MirrorEntry], bool] | None = None,
) -> tuple[str, ...]:
    """Validate all mirrored research algorithm IDs and required artifacts.

    Args:
        output_policy: Optional deterministic output-ignore predicate. The CLI
            defaults to Git's real `check-ignore`; tests may inject a pure
            oracle.

    Returns:
        Stable sorted research IDs after all mirror invariants pass.

    """
    policy = _out_is_ignored if output_policy is None else output_policy
    entries = _entries()
    for entry in entries:
        _validate_entry(entry, policy)
    return tuple(entry.research_id for entry in entries)


def _write_cli_record(stream: TextIO, message: str) -> bool:
    """Require the exact native count and a completed text flush.

    Returns:
        Whether a complete CLI record was written and flushed.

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


def main() -> int:
    """Validate the repository research mirror and return process status.

    Returns:
        Zero for a valid mirror and one for deterministic policy failure.

    """
    try:
        research_ids = validate_repository()
        message = f"research mirror valid: {len(research_ids)} ids\n"
        if not _write_cli_record(sys.stdout, message):
            _fail("research mirror CLI output write or flush failed")
    except (OSError, ResearchMirrorError) as error:
        detail = (
            str(error)
            if type(error) is ResearchMirrorError
            else _host_error_detail(error)
        )
        _ = _write_cli_record(sys.stderr, f"error: {detail}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
