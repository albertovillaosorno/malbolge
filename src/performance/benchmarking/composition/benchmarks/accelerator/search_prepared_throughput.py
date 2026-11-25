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
#   - Ordinary-versus-prepared CPU/CUDA bounded-search throughput samples.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Ordinary-versus-prepared CPU/CUDA bounded-search throughput samples."""

from __future__ import annotations

from dataclasses import asdict
from dataclasses import dataclass
from hashlib import sha256
import json
from statistics import median
from statistics import pstdev
import sys
from time import perf_counter_ns
from typing import Final
from typing import TYPE_CHECKING

from accelerator.cpu import CpuExactPrimitiveAdapter
from accelerator.cuda import CudaExactPrimitiveAdapter
from accelerator.exact_primitives import PrimitiveKind
from accelerator.primitive_candidates import packed_primitive_validation_id
from accelerator.primitive_candidates import prepared_primitive_validation_id
from optimizer.rotate_target import ROTATE_TARGET_ALGORITHM_ID
from optimizer.rotate_target import rotate_target_projected_evaluation_id
from optimizer.rotate_target import rotate_target_search_adapter

from benchmarks.accelerator.search_workload import CORPUS_SIZE
from benchmarks.accelerator.search_workload import CPU_BACKEND
from benchmarks.accelerator.search_workload import CUDA_BACKEND
from benchmarks.accelerator.search_workload import SEED
from benchmarks.accelerator.search_workload import TARGET
from benchmarks.accelerator.search_workload import WORKLOAD_ID
from benchmarks.accelerator.search_workload import (
    full_domain_rotate_target_workload,
)
from benchmarks.accelerator.search_workload import (
    validate_search_benchmark_result,
)

if TYPE_CHECKING:
    from collections.abc import Callable

    from accelerator.cpu import CpuPreparedPrimitiveStats
    from accelerator.cuda import CudaPreparedPrimitiveStats
    from accelerator.evaluated_search import EvaluatedSearchExecutionAdapter
    from accelerator.evaluated_search import PreparedEvaluatedSearch
    from accelerator.exact_primitives import AcceleratorCapability
    from accelerator.work_ports import SearchResult

    from benchmarks.accelerator.search_workload import SearchBenchmarkWorkload

SAMPLE_COUNT: Final = 15
WARMUP_COUNT: Final = 1
_SOURCE_JSON_ENCODER: Final = json.JSONEncoder
CPU_ORDINARY: Final = "cpu-ordinary"
CPU_PREPARED: Final = "cpu-prepared"
CUDA_ORDINARY: Final = "cuda-ordinary"
CUDA_PREPARED: Final = "cuda-prepared"


@dataclass(frozen=True, slots=True)
class SearchTiming:
    """Raw and summary timing for one repeated-search execution route."""

    max_ns: int
    median_ns: int
    min_ns: int
    pstdev_ns: float
    raw_ns: tuple[int, ...]
    route_id: str


@dataclass(frozen=True, slots=True)
class _MeasuredSearch:
    capability: AcceleratorCapability
    cpu_stats: CpuPreparedPrimitiveStats
    cuda_stats: CudaPreparedPrimitiveStats
    membership_count: int
    reference_word_count: int
    rows: tuple[SearchTiming, ...]
    selection_count: int


class PreparedThroughputReportError(ValueError):
    """Retained prepared-search evidence could not be published."""


def _render_report(payload: object) -> str:
    """Corroborate public prepared evidence against native source encoding.

    Returns:
        Exact pretty JSON source text with one terminating newline.

    Raises:
        PreparedThroughputReportError: If serialization fails or differs.

    """
    try:
        source = _SOURCE_JSON_ENCODER(indent=2, sort_keys=True).encode(payload)
        observed = json.dumps(payload, indent=2, sort_keys=True)
    except Exception as error:
        message = (
            f"prepared throughput JSON writer failed: {type(error).__name__}"
        )
        raise PreparedThroughputReportError(message) from error
    if (
        type(source) is not str
        or type(observed) is not str
        or observed != source
    ):
        message = "prepared throughput JSON writer differs from source"
        raise PreparedThroughputReportError(message)
    return source + "\n"


def _publish_report(record: str) -> None:
    """Require native exact stdout write and a successful void flush.

    Raises:
        PreparedThroughputReportError: If a write or flush receipt is invalid.

    """
    try:
        written = sys.stdout.write(record)
    except Exception as error:
        message = (
            f"prepared throughput stdout write failed: {type(error).__name__}"
        )
        raise PreparedThroughputReportError(message) from error
    if type(written) is not int or written != len(record):
        message = "prepared throughput stdout write incomplete"
        raise PreparedThroughputReportError(message)
    try:
        flushed = sys.stdout.flush()
    except Exception as error:
        message = (
            f"prepared throughput stdout flush failed: {type(error).__name__}"
        )
        raise PreparedThroughputReportError(message) from error
    if flushed is not None:
        message = "prepared throughput stdout flush incomplete"
        raise PreparedThroughputReportError(message)


def main() -> int:
    """Measure ordinary and prepared full-domain search on CPU and CUDA.

    Returns:
        Zero after emitting retained-sample-ready JSON to stdout.

    """
    workload = full_domain_rotate_target_workload()
    measured = _measure_search(workload)
    by_route = {row.route_id: row for row in measured.rows}
    payload = {
        "benchmark_id": "rotate-target-prepared-search-throughput-v3",
        "workload": {
            "algorithm_id": ROTATE_TARGET_ALGORITHM_ID,
            "corpus_size": CORPUS_SIZE,
            "evaluation_budget": CORPUS_SIZE,
            "identity": WORKLOAD_ID,
            "problem_sha256": sha256(workload.problem).hexdigest(),
            "seed": SEED,
            "target": TARGET,
        },
        "measurement": {
            "adapter_setup_timed": False,
            "ordering": (
                "fixed interleaved CPU ordinary, CPU prepared, "
                "CUDA ordinary, CUDA prepared"
            ),
            "preparation_timed": False,
            "sample_count": SAMPLE_COUNT,
            "warmup_count": WARMUP_COUNT,
        },
        "device": {
            "arch": measured.capability.device_arch,
            "backend": measured.capability.backend_id,
            "name": measured.capability.device_name,
        },
        "routes": {row.route_id: asdict(row) for row in measured.rows},
        "cpu_prepared_rotate": asdict(measured.cpu_stats),
        "cuda_prepared_session": asdict(measured.cuda_stats),
        "prepared_membership_count": measured.membership_count,
        "prepared_projection": _validated_projection_id(
            rotate_target_projected_evaluation_id()
        ),
        "prepared_selection_count": measured.selection_count,
        "ordinary_packed_validation": _validated_packed_validation_id(
            packed_primitive_validation_id()
        ),
        "prepared_primitive_validation": _validated_prepared_validation_id(
            prepared_primitive_validation_id()
        ),
        "prepared_reference_word_count": measured.reference_word_count,
        "speedups_at_median": {
            "cpu_prepared_over_ordinary": (
                by_route[CPU_ORDINARY].median_ns
                / by_route[CPU_PREPARED].median_ns
            ),
            "cuda_prepared_over_ordinary": (
                by_route[CUDA_ORDINARY].median_ns
                / by_route[CUDA_PREPARED].median_ns
            ),
            "cuda_prepared_over_cpu_prepared": (
                by_route[CPU_PREPARED].median_ns
                / by_route[CUDA_PREPARED].median_ns
            ),
        },
    }
    _publish_report(_render_report(payload))
    return 0


def _measure_search(workload: SearchBenchmarkWorkload) -> _MeasuredSearch:
    cpu_primitive = CpuExactPrimitiveAdapter()
    cpu = rotate_target_search_adapter(cpu_primitive)
    prepared = cpu.prepare(workload.request)
    with CudaExactPrimitiveAdapter() as primitive:
        cuda = rotate_target_search_adapter(primitive)
        rows = _measure_routes(
            cpu,
            cuda,
            prepared=prepared,
            workload=workload,
        )
        cpu_stats = cpu_primitive.prepared_stats()
        _validate_cpu_prepared_stats(cpu_stats)
        cuda_stats = primitive.prepared_stats()
        _validate_prepared_stats(cuda_stats)
        return _MeasuredSearch(
            capability=primitive.capability(),
            cpu_stats=cpu_stats,
            cuda_stats=cuda_stats,
            membership_count=_validated_membership_count(
                cpu.prepared_membership_count(prepared)
            ),
            reference_word_count=_validated_reference_count(
                cpu.prepared_candidate_state_count(prepared)
            ),
            rows=rows,
            selection_count=_validated_selection_count(
                cpu.prepared_selection_count(prepared)
            ),
        )


def _measure_routes(
    cpu: EvaluatedSearchExecutionAdapter,
    cuda: EvaluatedSearchExecutionAdapter,
    *,
    prepared: PreparedEvaluatedSearch,
    workload: SearchBenchmarkWorkload,
) -> tuple[SearchTiming, ...]:
    routes = (
        (
            CPU_ORDINARY,
            CPU_BACKEND,
            lambda: cpu.search(workload.request),
        ),
        (
            CPU_PREPARED,
            CPU_BACKEND,
            lambda: cpu.search_prepared(prepared),
        ),
        (
            CUDA_ORDINARY,
            CUDA_BACKEND,
            lambda: cuda.search(workload.request),
        ),
        (
            CUDA_PREPARED,
            CUDA_BACKEND,
            lambda: cuda.search_prepared(prepared),
        ),
    )
    for _ in range(WARMUP_COUNT):
        for _, backend_id, action in routes:
            validate_search_benchmark_result(
                action(),
                backend_id,
                workload.verifier,
            )
    raw: dict[str, list[int]] = {route_id: [] for route_id, _, _ in routes}
    for _ in range(SAMPLE_COUNT):
        for route_id, backend_id, action in routes:
            raw[route_id].append(
                _timed_search(
                    action,
                    backend_id,
                    workload,
                )
            )
    return tuple(_timing(route_id, raw[route_id]) for route_id in raw)


def _validate_cpu_prepared_stats(stats: CpuPreparedPrimitiveStats) -> None:
    evaluations = WARMUP_COUNT + SAMPLE_COUNT
    expected = (
        1,
        evaluations,
        1,
        PrimitiveKind.ROTATE,
        evaluations - 1,
        CORPUS_SIZE,
    )
    observed = (
        stats.builds,
        stats.evaluations,
        stats.resident_count,
        stats.resident_kind,
        stats.reuses,
        stats.rotate_table_entries,
    )
    if observed != expected:
        message = (
            "prepared CPU rotate did not build and reuse one decode session"
        )
        raise RuntimeError(message)


def _validated_packed_validation_id(identifier: str) -> str:
    expected = "u32le-broadword-domain-v1"
    if identifier != expected:
        message = "packed primitive validation identity drifted"
        raise RuntimeError(message)
    return identifier


def _validated_prepared_validation_id(identifier: str) -> str:
    expected = "cpu-scalar-packed-equality-v2"
    if identifier != expected:
        message = "prepared primitive validation identity drifted"
        raise RuntimeError(message)
    return identifier


def _validated_reference_count(count: int) -> int:
    if count != 1:
        message = "prepared reference does not cover exact projection"
        raise RuntimeError(message)
    return count


def _validated_membership_count(count: int) -> int:
    if count != CORPUS_SIZE:
        message = "prepared membership index does not cover full corpus"
        raise RuntimeError(message)
    return count


def _validated_projection_id(identifier: str) -> str:
    expected = "classic-rotate-preimage-position-subset-v2"
    if identifier != expected:
        message = "prepared rotate projection identity drifted"
        raise RuntimeError(message)
    return identifier


def _validated_selection_count(count: int) -> int:
    if count != 1:
        message = "prepared rotate selector must retain one exact position"
        raise RuntimeError(message)
    return count


def _validate_prepared_stats(stats: CudaPreparedPrimitiveStats) -> None:
    expected_evaluations = WARMUP_COUNT + SAMPLE_COUNT
    observed = (
        stats.builds,
        stats.evaluations,
        stats.packed_evaluations,
        stats.resident_count,
        stats.resident_kind,
        stats.reuses,
    )
    expected = (
        1,
        expected_evaluations,
        expected_evaluations,
        1,
        PrimitiveKind.ROTATE,
        expected_evaluations - 1,
    )
    if observed != expected:
        message = "prepared throughput did not use one resident CUDA session"
        raise RuntimeError(message)


def _timed_search(
    action: Callable[[], SearchResult],
    backend_id: str,
    workload: SearchBenchmarkWorkload,
) -> int:
    start = perf_counter_ns()
    result = action()
    elapsed = perf_counter_ns() - start
    validate_search_benchmark_result(
        result,
        backend_id,
        workload.verifier,
    )
    return elapsed


def _timing(route_id: str, samples: list[int]) -> SearchTiming:
    if len(samples) != SAMPLE_COUNT:
        message = "prepared search benchmark retained the wrong sample count"
        raise RuntimeError(message)
    return SearchTiming(
        max_ns=max(samples),
        median_ns=int(median(samples)),
        min_ns=min(samples),
        pstdev_ns=pstdev(samples),
        raw_ns=tuple(samples),
        route_id=route_id,
    )


if __name__ == "__main__":
    raise SystemExit(main())
