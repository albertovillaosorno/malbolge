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
#   - Command-line runner for reproducible hardware-neutral search execution.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Command-line runner for reproducible hardware-neutral search execution."""

from __future__ import annotations

import argparse
from contextlib import ExitStack
from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
from stat import S_ISREG
from struct import calcsize
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import final
from typing import override

from accelerator.cuda import CudaExactPrimitiveAdapter
from accelerator.exact_primitives import AcceleratorCapability
from accelerator.exact_primitives import AcceleratorError
from accelerator.resumable_search import ResumableEvaluatedSearchExecution
from accelerator.resumable_search import execute_resumed_search
from accelerator.resumable_search import resumable_evaluated_search_id
from accelerator.search_config import load_search_configuration
from accelerator.search_selection import CPU_REFERENCE_BACKEND
from accelerator.search_selection import SearchAdapterBinding
from accelerator.search_selection import SearchExecutionRecord
from accelerator.search_selection import SearchRunIdentity
from accelerator.search_selection import SearchSelectionError
from accelerator.search_selection import resolve_search_execution
from accelerator.work_ports import SearchExecutionAdapter
from accelerator.work_ports import SearchRequest

from optimizer.crazy_target import CRAZY_TARGET_ALGORITHM_ID
from optimizer.crazy_target import cpu_crazy_target_resume_execution
from optimizer.crazy_target import cpu_crazy_target_search_adapter
from optimizer.crazy_target import crazy_target_resume_execution
from optimizer.crazy_target import crazy_target_search_adapter
from optimizer.enumerative import ENUMERATIVE_ALGORITHM_ID
from optimizer.enumerative import cpu_enumerative_adapter
from optimizer.rotate_target import ROTATE_TARGET_ALGORITHM_ID
from optimizer.rotate_target import cpu_rotate_target_resume_execution
from optimizer.rotate_target import cpu_rotate_target_search_adapter
from optimizer.rotate_target import rotate_target_resume_execution
from optimizer.rotate_target import rotate_target_search_adapter

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Sequence
    from typing import BinaryIO

    from accelerator.search_config import SearchConfiguration
    from accelerator.search_selection import SearchSelection
    from accelerator.work_ports import SearchResult

_SOURCE_JSON_ENCODER = json.JSONEncoder

CUDA_BACKEND = "cuda"
CONFIGURATION_ERROR = 2
OUTPUT_SCHEMA_VERSION = 1
MAX_SEARCH_INPUT_BYTES = 64 * 1024 * 1024
_MAX_NATIVE_DESCRIPTOR = (1 << (8 * calcsize("@i") - 1)) - 1
PROPOSAL_TRUST = "untrusted"
_CUDA_SEARCH_ALGORITHMS = frozenset((
    CRAZY_TARGET_ALGORITHM_ID,
    ROTATE_TARGET_ALGORITHM_ID,
))

type CudaAdapterFactory = Callable[[], CudaExactPrimitiveAdapter]


class SearchCliError(ValueError):
    """Search runner input, configuration, or registry state is invalid."""


class _SearchArgumentParser(argparse.ArgumentParser):
    """Argument parser that reports invalid input through the CLI boundary."""

    @override
    def error(self, message: str) -> Never:
        """Raise one stable configuration error instead of exiting.

        Raises:
            SearchCliError: Always, with the parser diagnostic.

        """
        raise SearchCliError(message)


@dataclass(frozen=True, slots=True)
class SearchRunOptions:
    """Deterministic request values plus optional selection overrides."""

    evaluation_budget: int
    seed: int = 0
    algorithm_override: str | None = None
    backend_override: str | None = None
    resume_checkpoint: bytes | None = None


class _Arguments(argparse.Namespace):
    algorithm: str | None
    backend: str | None
    budget: int
    config: Path
    problem: Path
    resume_checkpoint: Path | None
    seed: int

    def __init__(self) -> None:
        """Initialize typed defaults before argparse mutates this namespace."""
        super().__init__()
        self.algorithm = None
        self.backend = None
        self.budget = 0
        self.config = Path()
        self.problem = Path()
        self.resume_checkpoint = None
        self.seed = 0


@final
class _UnavailableSearchAdapter(SearchExecutionAdapter):
    """Optional backend registration that triggers safe CPU fallback."""

    def __init__(self, backend_id: str, error: AcceleratorError) -> None:
        """Preserve requested backend identity and its setup failure."""
        self._capability = AcceleratorCapability(
            backend_id=backend_id,
            device_arch="unavailable",
            device_name="unavailable",
        )
        self._error = error

    @override
    def capability(self) -> AcceleratorCapability:
        """Return configured optional backend identity.

        Returns:
            Stable unavailable capability used only for registry resolution.

        """
        return self._capability

    @override
    def search(self, request: SearchRequest) -> SearchResult:
        """Raise retained setup failure after validating the search request."""
        _ = request.validated()
        raise self._error


def _parser() -> argparse.ArgumentParser:
    parser = _SearchArgumentParser(
        description=(
            "Run one versioned Malbolge search configuration and emit "
            "reproducible untrusted proposal evidence as JSON."
        )
    )
    _ = parser.add_argument(
        "--config",
        type=Path,
        required=True,
        help="Search Configuration v1 TOML file.",
    )
    _ = parser.add_argument(
        "--problem",
        type=Path,
        required=True,
        help="Canonical binary problem payload for the selected algorithm.",
    )
    _ = parser.add_argument(
        "--budget",
        type=int,
        required=True,
        help="Positive u64 candidate-evaluation budget.",
    )
    _ = parser.add_argument(
        "--seed",
        type=int,
        default=0,
        help="Deterministic u64 search seed (default: 0).",
    )
    _ = parser.add_argument(
        "--algorithm",
        help="Explicit search algorithm override.",
    )
    _ = parser.add_argument(
        "--backend",
        help="Explicit search backend override.",
    )
    _ = parser.add_argument(
        "--resume-checkpoint",
        type=Path,
        help=(
            "Canonical evaluated-search checkpoint payload to resume. "
            "Supported for rotate/crazy target search."
        ),
    )
    return parser


def _parse_arguments(argv: Sequence[str] | None) -> _Arguments:
    if argv is None:
        if type(sys.argv) is not list:
            message = (
                "search CLI arguments require a native list or tuple of strings"
            )
            raise SearchCliError(message)
        supplied = sys.argv[1:]
    else:
        supplied = argv
    if type(supplied) not in {list, tuple} or any(
        type(argument) is not str for argument in supplied
    ):
        message = (
            "search CLI arguments require a native list or tuple of strings"
        )
        raise SearchCliError(message)
    arguments = _Arguments()
    _ = _parser().parse_args(list(supplied), namespace=arguments)
    return arguments


def run_configured_search(
    configuration: SearchConfiguration,
    problem: bytes,
    options: SearchRunOptions,
    *,
    cuda_factory: CudaAdapterFactory = CudaExactPrimitiveAdapter,
) -> SearchExecutionRecord:
    """Run configured search through registered CPU/optional CUDA adapters.

    Returns:
        Search result plus configured-versus-actual execution identity.

    Raises:
        SearchCliError: If the selected algorithm/backend is unsupported.

    """
    selection = configuration.resolved(
        algorithm_override=options.algorithm_override,
        backend_override=options.backend_override,
    )
    request = SearchRequest(
        algorithm_id=selection.algorithm_id,
        evaluation_budget=options.evaluation_budget,
        problem=problem,
        seed=options.seed,
    ).validated()
    with ExitStack() as stack:
        if options.resume_checkpoint is not None:
            routes = _resume_routes(
                selection,
                stack,
                cuda_factory=cuda_factory,
            )
            return _run_resumed_search(
                selection,
                request,
                options.resume_checkpoint,
                routes=routes,
            )
        bindings = list(_cpu_bindings())
        _extend_optional_bindings(
            bindings,
            selection,
            stack,
            cuda_factory=cuda_factory,
        )
        try:
            plan = resolve_search_execution(bindings, selection)
        except SearchSelectionError as error:
            raise SearchCliError(str(error)) from error
        return plan.run(request)


def search_record_json(
    configuration: SearchConfiguration,
    problem: bytes,
    record: SearchExecutionRecord,
    *,
    resume_checkpoint: bytes | None = None,
) -> str:
    """Serialize one search record as deterministic JSON evidence.

    Returns:
        Stable JSON containing configuration, execution identity, and proposals.

    Raises:
        SearchCliError: Deterministic search record serialization fails.

    """
    identity = record.identity
    payload = {
        "schema_version": OUTPUT_SCHEMA_VERSION,
        "configuration_source": configuration.source,
        "problem_sha256": sha256(problem).hexdigest(),
        "proposal_trust": PROPOSAL_TRUST,
        "algorithm_id": identity.algorithm_id,
        "configured_backend_id": identity.configured_backend_id,
        "actual_backend_id": identity.actual_backend_id,
        "device_arch": identity.device_arch,
        "device_name": identity.device_name,
        "evaluation_budget": identity.evaluation_budget,
        "seed": identity.seed,
        "proposals": [
            {
                "logical_id": proposal.logical_id,
                "payload_hex": proposal.payload.hex(),
            }
            for proposal in record.result.proposals
        ],
    }
    if resume_checkpoint is not None:
        payload["resume_checkpoint_sha256"] = sha256(
            resume_checkpoint
        ).hexdigest()
        payload["resume_execution_id"] = resumable_evaluated_search_id()
    try:
        # Public json.dumps resolves mutable JSONEncoder at invocation time.
        source_text = _SOURCE_JSON_ENCODER(indent=2, sort_keys=True).encode(
            payload
        )
        observed = json.dumps(payload, indent=2, sort_keys=True)
    except Exception as error:
        message = f"search JSON writer failed: {type(error).__name__}"
        raise SearchCliError(message) from error
    if type(observed) is not str or observed != source_text:
        message = "search JSON writer disagrees with source"
        raise SearchCliError(message)
    return source_text


def _cpu_bindings() -> tuple[SearchAdapterBinding, ...]:
    return (
        SearchAdapterBinding(
            adapter=cpu_crazy_target_search_adapter(),
            algorithm_id=CRAZY_TARGET_ALGORITHM_ID,
        ),
        SearchAdapterBinding(
            adapter=cpu_enumerative_adapter(),
            algorithm_id=ENUMERATIVE_ALGORITHM_ID,
        ),
        SearchAdapterBinding(
            adapter=cpu_rotate_target_search_adapter(),
            algorithm_id=ROTATE_TARGET_ALGORITHM_ID,
        ),
    )


def _extend_optional_bindings(
    bindings: list[SearchAdapterBinding],
    selection: SearchSelection,
    stack: ExitStack,
    *,
    cuda_factory: CudaAdapterFactory,
) -> None:
    if selection.backend_id == CPU_REFERENCE_BACKEND:
        return
    if selection.backend_id != CUDA_BACKEND:
        return
    if selection.algorithm_id not in _CUDA_SEARCH_ALGORITHMS:
        return
    try:
        cuda = stack.enter_context(cuda_factory())
        adapter = _cuda_search_adapter(selection.algorithm_id, cuda)
    except AcceleratorError as error:
        adapter = _UnavailableSearchAdapter(CUDA_BACKEND, error)
    bindings.append(
        SearchAdapterBinding(
            adapter=adapter,
            algorithm_id=selection.algorithm_id,
        )
    )


def _cuda_search_adapter(
    algorithm_id: str,
    cuda: CudaExactPrimitiveAdapter,
) -> SearchExecutionAdapter:
    if algorithm_id == CRAZY_TARGET_ALGORITHM_ID:
        return crazy_target_search_adapter(cuda)
    if algorithm_id == ROTATE_TARGET_ALGORITHM_ID:
        return rotate_target_search_adapter(cuda)
    message = f"unsupported CUDA search algorithm: {algorithm_id}"
    raise SearchCliError(message)


type ResumeRoutes = tuple[
    ResumableEvaluatedSearchExecution,
    ResumableEvaluatedSearchExecution | None,
]


def _run_resumed_search(
    selection: SearchSelection,
    request: SearchRequest,
    checkpoint: bytes,
    *,
    routes: ResumeRoutes,
) -> SearchExecutionRecord:
    reference, preferred = routes
    result = execute_resumed_search(
        request,
        checkpoint,
        reference=reference,
        preferred=preferred,
    )
    capability = result.capability
    identity = SearchRunIdentity(
        actual_backend_id=capability.backend_id,
        algorithm_id=request.algorithm_id,
        configured_backend_id=selection.backend_id,
        device_arch=capability.device_arch,
        device_name=capability.device_name,
        evaluation_budget=request.evaluation_budget,
        seed=request.seed,
    )
    return SearchExecutionRecord(identity=identity, result=result)


def _resume_routes(
    selection: SearchSelection,
    stack: ExitStack,
    *,
    cuda_factory: CudaAdapterFactory,
) -> ResumeRoutes:
    reference = _cpu_resume_execution(selection.algorithm_id)
    preferred = _preferred_resume_execution(
        selection,
        stack,
        cuda_factory=cuda_factory,
    )
    return reference, preferred


def _cpu_resume_execution(
    algorithm_id: str,
) -> ResumableEvaluatedSearchExecution:
    if algorithm_id == CRAZY_TARGET_ALGORITHM_ID:
        return cpu_crazy_target_resume_execution()
    if algorithm_id == ROTATE_TARGET_ALGORITHM_ID:
        return cpu_rotate_target_resume_execution()
    message = f"unsupported resumable search algorithm: {algorithm_id}"
    raise SearchCliError(message)


def _preferred_resume_execution(
    selection: SearchSelection,
    stack: ExitStack,
    *,
    cuda_factory: CudaAdapterFactory,
) -> ResumableEvaluatedSearchExecution | None:
    if selection.backend_id == CPU_REFERENCE_BACKEND:
        return None
    if selection.backend_id != CUDA_BACKEND:
        message = (
            "unsupported resumable search algorithm/backend: "
            f"{selection.algorithm_id} / {selection.backend_id}"
        )
        raise SearchCliError(message)
    try:
        cuda = stack.enter_context(cuda_factory())
    except AcceleratorError:
        return None
    return _cuda_resume_execution(selection.algorithm_id, cuda)


def _cuda_resume_execution(
    algorithm_id: str,
    cuda: CudaExactPrimitiveAdapter,
) -> ResumableEvaluatedSearchExecution:
    if algorithm_id == CRAZY_TARGET_ALGORITHM_ID:
        return crazy_target_resume_execution(cuda)
    if algorithm_id == ROTATE_TARGET_ALGORITHM_ID:
        return rotate_target_resume_execution(cuda)
    message = f"unsupported CUDA resumable search algorithm: {algorithm_id}"
    raise SearchCliError(message)


def _write_error(error: object) -> None:
    """Preserve the already-rejected status even if stderr is unusable."""
    try:
        _ = sys.stderr.write(f"error: {error}\n")
        _ = sys.stderr.flush()
    except Exception:  # ruff: ignore[blind-except] - diagnostic delivery is best effort
        return


def _confirm_search_record(record: str) -> None:
    written = sys.stdout.write(record)
    if type(written) is not int or written != len(record):
        message = "search stdout wrote incomplete JSON evidence"
        raise SearchCliError(message)
    if sys.stdout.flush() is not None:
        message = "search stdout returned invalid flush receipt"
        raise SearchCliError(message)


def _write_search_record(rendered: str) -> None:
    """Confirm full JSON-line output before declaring a search successful.

    Raises:
        SearchCliError: Writing the complete JSON-line record fails.

    """
    record = f"{rendered}\n"
    try:
        _confirm_search_record(record)
    except SearchCliError:
        raise
    except Exception as error:  # all ordinary sink faults fail closed
        message = f"search stdout failed: {type(error).__name__}"
        raise SearchCliError(message) from error


def _cli_source_identity(status: os.stat_result, label: str) -> tuple[int, ...]:
    """Admit one regular CLI input with stable physical identity.

    Returns:
        The source device, inode, size and mutation timestamps.

    Raises:
        SearchCliError: CLI input is not a regular file.

    """
    if type(status) is not os.stat_result:
        message = f"{label} returned non-native file metadata"
        raise SearchCliError(message)
    if not S_ISREG(status.st_mode):
        message = f"{label} must be a regular file"
        raise SearchCliError(message)
    return (
        status.st_dev,
        status.st_ino,
        status.st_size,
        status.st_mtime_ns,
        status.st_ctime_ns,
    )


def _open_cli_stream(descriptor: int) -> BinaryIO:
    try:
        stream = os.fdopen(descriptor, "rb")
    except BaseException as failure:
        # Ownership remains with the caller until fdopen succeeds.
        try:
            os.close(descriptor)
        except Exception as cleanup_error:  # ruff: ignore[blind-except] - cleanup is secondary
            detail = type(cleanup_error).__name__
            BaseException.add_note(
                failure, f"binary source descriptor close also failed: {detail}"
            )
        raise
    return stream


def _require_cli_stream_descriptor(
    stream: BinaryIO, descriptor: int, label: str
) -> None:
    stream_descriptor = stream.fileno()
    if type(stream_descriptor) is not int or stream_descriptor != descriptor:
        message = f"{label} stream returned an invalid descriptor"
        raise SearchCliError(message)


def _read_cli_payload(stream: BinaryIO, size: int, label: str) -> bytes:
    payload = stream.read(MAX_SEARCH_INPUT_BYTES + 1)
    if type(payload) is not bytes:
        message = f"{label} stream returned non-native bytes"
        raise SearchCliError(message)
    if len(payload) != size:
        message = f"{label} changed during read or exceeds byte limit"
        raise SearchCliError(message)
    return payload


def _consume_cli_stream(
    stream: BinaryIO, descriptor: int, label: str, *, expected: tuple[int, ...]
) -> bytes:
    _require_cli_stream_descriptor(stream, descriptor, label)
    if _cli_source_identity(os.fstat(descriptor), label) != expected:
        message = f"{label} changed before read"
        raise SearchCliError(message)
    payload = _read_cli_payload(stream, expected[2], label)
    if _cli_source_identity(os.fstat(descriptor), label) != expected:
        message = f"{label} changed during read"
        raise SearchCliError(message)
    return payload


def _require_cli_path_identity(
    path: Path, label: str, expected: tuple[int, ...]
) -> None:
    if _cli_source_identity(path.stat(), label) != expected:
        message = f"{label} changed during read"
        raise SearchCliError(message)


def _read_cli_descriptor(
    path: Path,
    label: str,
    descriptor: int,
    *,
    expected: tuple[int, ...],
) -> bytes:
    """Read bounded binary input from a stable opened regular descriptor.

    Returns:
        The complete physical input bytes with unchanged path identity.

    Raises:
        SearchCliError: The selected input changes while being read.

    """
    owned_stream = _open_cli_stream(descriptor)
    try:
        with owned_stream as stream:
            payload = _consume_cli_stream(
                stream, descriptor, label, expected=expected
            )
            _require_cli_path_identity(path, label, expected)
            return payload
    except SearchCliError:
        raise
    except OSError as error:
        message = f"cannot read {label}: {_safe_os_error_detail(error)}"
        raise SearchCliError(message) from error
    except Exception as error:  # stream failure must be typed
        message = f"{label} stream I/O failed: {type(error).__name__}"
        raise SearchCliError(message) from error


def _read_cli_file(path: Path, label: str) -> bytes:
    """Open one named bounded regular input for search execution.

    Returns:
        The complete stable input bytes.

    Raises:
        SearchCliError: Input is nonregular, oversized, or changed.

    """
    admitted = path.stat()
    expected = _cli_source_identity(admitted, label)
    if admitted.st_size > MAX_SEARCH_INPUT_BYTES:
        message = f"{label} exceeds byte limit"
        raise SearchCliError(message)
    flags = (
        os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0)
    )
    descriptor = os.open(path, flags)
    if (
        type(descriptor) is not int
        or descriptor < 0
        or descriptor > _MAX_NATIVE_DESCRIPTOR
    ):
        message = f"{label} opened an invalid native descriptor"
        raise SearchCliError(message)
    return _read_cli_descriptor(path, label, descriptor, expected=expected)


def _safe_os_error_detail(error: OSError) -> str:
    """Format native OS errors without invoking foreign exception hooks.

    Returns:
        The native error message or exception type name.

    """
    if type(error) in {
        OSError,
        FileNotFoundError,
        PermissionError,
        IsADirectoryError,
        NotADirectoryError,
        FileExistsError,
        BlockingIOError,
        TimeoutError,
        InterruptedError,
    } and all(type(arg) in {str, int, bytes, type(None)} for arg in error.args):
        return str(error)
    return type(error).__name__


def _read_cli_source(path: Path, label: str) -> bytes:
    """Admit one caller-selected problem/checkpoint file without blocking.

    Returns:
        Bounded unchanged binary input bytes.

    Raises:
        SearchCliError: The selected input is invalid, oversized, or missing.

    """
    try:
        return _read_cli_file(path, label)
    except OSError as error:
        message = f"cannot read {label}: {_safe_os_error_detail(error)}"
        raise SearchCliError(message) from error


def _execute_arguments(arguments: _Arguments) -> str:
    configuration = load_search_configuration(arguments.config)
    problem = _read_cli_source(arguments.problem, "search problem")
    resume_checkpoint = (
        None
        if arguments.resume_checkpoint is None
        else _read_cli_source(
            arguments.resume_checkpoint, "search resume checkpoint"
        )
    )
    options = SearchRunOptions(
        algorithm_override=arguments.algorithm,
        backend_override=arguments.backend,
        evaluation_budget=arguments.budget,
        resume_checkpoint=resume_checkpoint,
        seed=arguments.seed,
    )
    record = run_configured_search(configuration, problem, options)
    return search_record_json(
        configuration,
        problem,
        record,
        resume_checkpoint=resume_checkpoint,
    )


def main(argv: Sequence[str] | None = None) -> int:
    """Run configured search and write deterministic JSON proposal evidence.

    Returns:
        Zero on successful search execution, otherwise a configuration error.

    """
    try:
        arguments = _parse_arguments(argv)
        rendered = _execute_arguments(arguments)
        _write_search_record(rendered)
    except (AcceleratorError, OSError, ValueError) as error:
        _write_error(error)
        return CONFIGURATION_ERROR
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
