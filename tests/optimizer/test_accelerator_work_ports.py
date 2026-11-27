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
#   - Contract tests for candidate/search/verification accelerator ports.
# - Description:
#   - Implements the responsibility summarized by this module.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Contract tests for candidate/search/verification accelerator ports."""

from __future__ import annotations

from dataclasses import replace
import sys
from typing import Never
from typing import TYPE_CHECKING
from typing import cast
from typing import final
from typing import override

from accelerator.cpu import CpuCandidateEvaluationAdapter
from accelerator.cpu import CpuSearchExecutionAdapter
from accelerator.cpu.work_ports import CPU_WORK_CAPABILITY
from accelerator.exact_primitives import AcceleratorCapability
from accelerator.exact_primitives import AcceleratorExecutionError
from accelerator.work_ports import CandidateEvaluationAdapter
from accelerator.work_ports import CandidateEvaluationBatch
from accelerator.work_ports import CandidateEvaluationResult
from accelerator.work_ports import CandidateEvidence
from accelerator.work_ports import CandidateProposal
from accelerator.work_ports import CandidateWorkItem
from accelerator.work_ports import IndexedCandidateWorkItems
from accelerator.work_ports import InvalidAcceleratorResultError
from accelerator.work_ports import InvalidAcceleratorWorkError
from accelerator.work_ports import PackedCandidateEvidence
from accelerator.work_ports import PreparedCandidateSubset
from accelerator.work_ports import SearchExecutionAdapter
from accelerator.work_ports import SearchRequest
from accelerator.work_ports import SearchResult
from accelerator.work_ports import TrustedCandidateVerifier
from accelerator.work_ports import VerificationAssistAdapter
from accelerator.work_ports import VerificationAssistBatch
from accelerator.work_ports import VerificationAssistResult
from accelerator.work_ports import VerificationHint
from accelerator.work_ports import admit_search_result
from accelerator.work_ports import evaluate_candidates
from accelerator.work_ports import execute_search
from accelerator.work_ports import indexed_candidate_items_from_rotated_u32le
from accelerator.work_ports import indexed_candidate_items_id
from accelerator.work_ports import prepare_candidate_subset
from accelerator.work_ports import prepared_candidate_subset_id
from accelerator.work_ports import request_verification_hints

if TYPE_CHECKING:
    from collections.abc import Callable

    from accelerator.cpu.work_ports import CandidateEvaluationHandler
    from accelerator.cpu.work_ports import SearchHandler

INDEXED_FIRST_LOGICAL_INDEX = 7
EXPECTED_INDEXED_CANDIDATE_ITEMS_ID = (
    "u32-index-fixed-width-payloads-rotation-v1"
)
INDEXED_ITEM_COUNT = 2
EXPECTED_CANDIDATE_SUBSET_ID = "request-order-position-subset-v1"

TEST_CAPABILITY = AcceleratorCapability(
    backend_id="test-optional",
    device_arch="test",
    device_name="test-device",
)


def _reverse(payload: bytes) -> bytes:
    return bytes(reversed(payload))


def _search(request: SearchRequest) -> tuple[CandidateProposal, ...]:
    count = min(request.evaluation_budget, 2)
    return tuple(
        CandidateProposal(
            logical_id=f"candidate-{index}",
            payload=request.problem + bytes((index,)),
        )
        for index in range(count)
    )


def _expect_error(
    exception: type[Exception],
    message: str,
    action: Callable[[], object],
) -> None:
    try:
        _ = action()
    except exception as error:
        if message not in str(error):
            raise AssertionError from error
        return
    raise AssertionError


@final
class _FailingCandidateBackend(CandidateEvaluationAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def evaluate(
        self, batch: CandidateEvaluationBatch
    ) -> CandidateEvaluationResult:
        _ = batch.validated()
        message = "optional candidate backend failed"
        raise AcceleratorExecutionError(message)


@final
class _MalformedCandidateBackend(CandidateEvaluationAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def evaluate(
        self, batch: CandidateEvaluationBatch
    ) -> CandidateEvaluationResult:
        return CandidateEvaluationResult(
            capability=TEST_CAPABILITY,
            evaluator_id=batch.evaluator_id,
            items=(CandidateEvidence(logical_id="wrong", payload=b"bad"),),
        )


@final
class _FailingSearchBackend(SearchExecutionAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def search(self, request: SearchRequest) -> SearchResult:
        _ = request.validated()
        message = "optional search backend failed"
        raise AcceleratorExecutionError(message)


@final
class _HintBackend(VerificationAssistAdapter):
    def __init__(self, *, malformed: bool = False) -> None:
        self._malformed = malformed

    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def assist(
        self, batch: VerificationAssistBatch
    ) -> VerificationAssistResult:
        hints = tuple(
            VerificationHint(
                logical_id=("wrong" if self._malformed else item.logical_id),
                payload=item.payload[::-1],
            )
            for item in batch.items
        )
        return VerificationAssistResult(
            capability=TEST_CAPABILITY,
            hints=hints,
            verifier_id=batch.verifier_id,
        )


@final
class _TrustedVerifier(TrustedCandidateVerifier):
    @override
    def accepts(
        self,
        candidate: CandidateProposal,
        hint: VerificationHint | None,
    ) -> bool:
        expected_hint = candidate.payload[::-1]
        return hint is not None and hint.payload == expected_hint


def test_indexed_candidate_items_have_stable_identity() -> None:
    """Benchmark provenance names the exact candidate storage algorithm."""
    assert indexed_candidate_items_id() == EXPECTED_INDEXED_CANDIDATE_ITEMS_ID


def test_indexed_candidate_items_preserve_request_order_and_identity() -> None:
    """Packed indexes and payloads materialize the exact candidate surface."""
    items = IndexedCandidateWorkItems(
        logical_id_prefix="corpus-",
        logical_indices_u32le=(7).to_bytes(4, "little")
        + (2).to_bytes(4, "little"),
        payload_width=2,
        payloads=b"AABB",
    )

    assert items.validated() is items
    assert len(items) == INDEXED_ITEM_COUNT
    assert tuple(items) == (
        CandidateWorkItem(logical_id="corpus-7", payload=b"AA"),
        CandidateWorkItem(logical_id="corpus-2", payload=b"BB"),
    )
    assert items[-1] == CandidateWorkItem(
        logical_id="corpus-2",
        payload=b"BB",
    )
    assert items[:1] == (
        CandidateWorkItem(logical_id="corpus-7", payload=b"AA"),
    )
    assert items.parse_logical_id("corpus-7") == INDEXED_FIRST_LOGICAL_INDEX
    assert items.parse_logical_id("corpus-07") is None
    assert items.parse_logical_id("other-7") is None
    assert items.payload_matches(1, b"BB")
    assert not items.payload_matches(1, b"B")


def test_rotated_u32le_factory_retains_exact_packed_rotation() -> None:
    """Packed factory proves one strict rotation without tuple conversion."""
    indexes = b"".join(value.to_bytes(4, "little") for value in (7, 9, 1, 3))

    items = indexed_candidate_items_from_rotated_u32le(
        logical_id_prefix="corpus-",
        logical_indices_u32le=indexes,
        payload_width=1,
        payloads=b"ABCD",
    )

    assert items.logical_indices_u32le is indexes
    assert items.logical_rotation_pivot == INDEXED_ITEM_COUNT
    assert tuple(items.logical_index_at(index) for index in range(4)) == (
        7,
        9,
        1,
        3,
    )


def test_rotated_u32le_factory_rejects_non_strict_orders() -> None:
    """Duplicate, overlapping, and multi-descent indexes fail closed."""
    cases = (
        ((1, 1), "duplicate candidate logical ID"),
        ((3, 5, 4, 6), "must form one strict rotation"),
        ((7, 1, 5, 2), "must form one strict rotation"),
    )
    for values, message in cases:
        indexes = b"".join(value.to_bytes(4, "little") for value in values)
        payloads = b"A" * len(values)
        _expect_error(
            InvalidAcceleratorWorkError,
            message,
            lambda indexes=indexes, payloads=payloads: (
                indexed_candidate_items_from_rotated_u32le(
                    logical_id_prefix="corpus-",
                    logical_indices_u32le=indexes,
                    payload_width=1,
                    payloads=payloads,
                )
            ),
        )


def test_rotated_u32le_factory_rejects_incomplete_indexes() -> None:
    """Packed construction rejects partial u32 logical identities."""
    _expect_error(
        InvalidAcceleratorWorkError,
        "logical indexes must contain complete u32s",
        lambda: indexed_candidate_items_from_rotated_u32le(
            logical_id_prefix="corpus-",
            logical_indices_u32le=b"bad",
            payload_width=1,
            payloads=b"",
        ),
    )


def test_indexed_candidate_items_reject_malformed_storage() -> None:
    """Indexed item shape and logical uniqueness fail closed."""
    cases = (
        (
            IndexedCandidateWorkItems(
                logical_id_prefix="",
                logical_indices_u32le=b"",
                payload_width=1,
                payloads=b"",
            ),
            "candidate logical ID prefix must not be empty",
        ),
        (
            IndexedCandidateWorkItems(
                logical_id_prefix="candidate-",
                logical_indices_u32le=b"bad",
                payload_width=1,
                payloads=b"",
            ),
            "logical indexes must contain complete u32s",
        ),
        (
            IndexedCandidateWorkItems(
                logical_id_prefix="candidate-",
                logical_indices_u32le=(1).to_bytes(4, "little"),
                payload_width=2,
                payloads=b"A",
            ),
            "payload size does not match logical indexes",
        ),
        (
            IndexedCandidateWorkItems(
                logical_id_prefix="candidate-",
                logical_indices_u32le=(1).to_bytes(4, "little") * 2,
                payload_width=1,
                payloads=b"AB",
            ),
            "duplicate candidate logical ID",
        ),
        (
            IndexedCandidateWorkItems(
                logical_id_prefix="candidate-",
                logical_indices_u32le=(1).to_bytes(4, "little")
                + (2).to_bytes(4, "little"),
                payload_width=1,
                payloads=b"AB",
                logical_rotation_pivot=1,
            ),
            "rotation pivot does not match logical order",
        ),
    )
    for items, message in cases:
        _expect_error(
            InvalidAcceleratorWorkError,
            message,
            items.validated,
        )


def test_candidate_evaluation_falls_back_to_cpu_reference() -> None:
    """Optional backend failure cannot remove the CPU candidate baseline."""
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(
            CandidateWorkItem(logical_id="a", payload=b"abc"),
            CandidateWorkItem(logical_id="b", payload=b"xyz"),
        ),
    )
    reference = CpuCandidateEvaluationAdapter("reverse-bytes-v1", _reverse)

    result = evaluate_candidates(batch, reference, _FailingCandidateBackend())

    assert tuple(item.payload for item in result.items) == (b"cba", b"zyx")
    assert result.capability == CPU_WORK_CAPABILITY


def test_malformed_candidate_backend_shape_falls_back() -> None:
    """Malformed optional evidence never changes the reference path."""
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    reference = CpuCandidateEvaluationAdapter("reverse-bytes-v1", _reverse)

    result = evaluate_candidates(batch, reference, _MalformedCandidateBackend())

    assert result.items == (CandidateEvidence(logical_id="a", payload=b"cba"),)


def test_packed_candidate_evidence_restores_request_identities() -> None:
    """Packed payloads inherit exact logical identity from validated order."""
    batch = CandidateEvaluationBatch(
        evaluator_id="packed-v1",
        items=(
            CandidateWorkItem(logical_id="a", payload=b"input-a"),
            CandidateWorkItem(logical_id="b", payload=b"input-b"),
        ),
    )
    result = CandidateEvaluationResult(
        capability=TEST_CAPABILITY,
        evaluator_id=batch.evaluator_id,
        packed=PackedCandidateEvidence(
            payload_width=2,
            payloads=b"AABB",
        ),
    )

    items = result.materialized_items_against(batch, TEST_CAPABILITY)

    assert items == (
        CandidateEvidence(logical_id="a", payload=b"AA"),
        CandidateEvidence(logical_id="b", payload=b"BB"),
    )


def test_packed_candidate_evidence_rejects_malformed_shapes() -> None:
    """Packed results fail closed on width, size, storage, or mixed forms."""
    batch = CandidateEvaluationBatch(
        evaluator_id="packed-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"input"),),
    )
    cases = (
        (
            PackedCandidateEvidence(payload_width=0, payloads=b""),
            (),
            "width must be positive",
        ),
        (
            PackedCandidateEvidence(payload_width=2, payloads=b"A"),
            (),
            "size does not match request",
        ),
        (
            PackedCandidateEvidence(payload_width=1, payloads=b"A"),
            (CandidateEvidence(logical_id="a", payload=b"A"),),
            "cannot mix packed and item forms",
        ),
    )
    for packed, items, message in cases:
        result = CandidateEvaluationResult(
            capability=TEST_CAPABILITY,
            evaluator_id=batch.evaluator_id,
            items=items,
            packed=packed,
        )
        _expect_error(
            InvalidAcceleratorResultError,
            message,
            lambda result=result: result.validated_against(
                batch,
                TEST_CAPABILITY,
            ),
        )


def test_candidate_request_rejects_duplicate_identity_before_execution() -> (
    None
):
    """Duplicate logical IDs fail before either backend receives work."""
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(
            CandidateWorkItem(logical_id="same", payload=b"a"),
            CandidateWorkItem(logical_id="same", payload=b"b"),
        ),
    )
    reference = CpuCandidateEvaluationAdapter("reverse-bytes-v1", _reverse)

    _expect_error(
        InvalidAcceleratorWorkError,
        "duplicate candidate logical ID",
        lambda: evaluate_candidates(batch, reference),
    )


def test_search_request_rejects_boolean_u64_fields() -> None:
    """Boolean values never masquerade as exact search identity integers."""
    for field_name, value, message in (
        ("evaluation_budget", True, "positive u64"),
        ("seed", False, "outside unsigned 64-bit domain"),
    ):
        request = SearchRequest(
            algorithm_id="deterministic-enumeration-v1",
            evaluation_budget=1,
            problem=b"problem",
            seed=0,
        )
        _expect_error(
            InvalidAcceleratorWorkError,
            message,
            lambda request=request, field_name=field_name, value=value: replace(
                request,
                **{field_name: value},
            ).validated(),
        )


def test_search_fallback_preserves_algorithm_seed_and_budget() -> None:
    """Search hardware failure changes capacity rather than search identity."""
    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=2,
        problem=b"problem",
        seed=17,
    )
    reference = CpuSearchExecutionAdapter(
        "deterministic-enumeration-v1",
        _search,
    )

    result = execute_search(request, reference, _FailingSearchBackend())

    assert result.algorithm_id == request.algorithm_id
    assert result.seed == request.seed
    assert tuple(item.logical_id for item in result.proposals) == (
        "candidate-0",
        "candidate-1",
    )


def test_search_result_cannot_exceed_declared_budget() -> None:
    """An adapter cannot smuggle extra proposals beyond the work budget."""
    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=1,
        problem=b"problem",
        seed=17,
    )
    result = SearchResult(
        algorithm_id=request.algorithm_id,
        capability=TEST_CAPABILITY,
        proposals=(
            CandidateProposal(logical_id="a", payload=b"a"),
            CandidateProposal(logical_id="b", payload=b"b"),
        ),
        seed=request.seed,
    )

    _expect_error(
        InvalidAcceleratorResultError,
        "search result exceeds declared evaluation budget",
        lambda: result.validated_against(request, TEST_CAPABILITY),
    )


def test_verification_assist_failure_is_equivalent_to_no_hints() -> None:
    """Verification assistance is optional and cannot become authority."""
    batch = VerificationAssistBatch(
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
        verifier_id="trusted-check-v1",
    )
    malformed = _HintBackend(malformed=True)

    assert request_verification_hints(batch) == ()
    assert request_verification_hints(batch, malformed) == ()


def test_only_trusted_verifier_admits_search_proposals() -> None:
    """Accelerator search and hints cannot mark their own proposals accepted."""
    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=2,
        problem=b"problem",
        seed=17,
    )
    reference = CpuSearchExecutionAdapter(
        "deterministic-enumeration-v1",
        _search,
    )
    result = execute_search(request, reference)
    assist_batch = VerificationAssistBatch(
        items=tuple(
            CandidateWorkItem(
                logical_id=proposal.logical_id,
                payload=proposal.payload,
            )
            for proposal in result.proposals
        ),
        verifier_id="trusted-check-v1",
    )
    hints = request_verification_hints(assist_batch, _HintBackend())

    accepted = admit_search_result(result, _TrustedVerifier(), hints)

    assert accepted == result.proposals
    bad_hint = replace(hints[0], payload=b"wrong")
    accepted_bad = admit_search_result(
        result,
        _TrustedVerifier(),
        (bad_hint, *hints[1:]),
    )
    assert accepted_bad == result.proposals[1:]


@final
class _ForeignVerdictVerifier(TrustedCandidateVerifier):
    @override
    def accepts(
        self,
        candidate: CandidateProposal,
        hint: VerificationHint | None,
    ) -> bool:
        del candidate, hint
        foreign: object = 1
        return cast("bool", cast("object", foreign))


def test_admission_requires_exact_search_result_record() -> None:
    """Foreign result objects cannot reach trusted acceptance authority."""
    foreign: object = object()

    _expect_error(
        InvalidAcceleratorResultError,
        "search backend result has wrong type",
        lambda: admit_search_result(
            cast("SearchResult", foreign),
            _TrustedVerifier(),
        ),
    )


def test_admission_requires_exact_trusted_verifier_verdict() -> None:
    """Only an exact boolean from a callable verifier can admit proposals."""
    result = SearchResult(
        algorithm_id="verified-search-v1",
        capability=TEST_CAPABILITY,
        proposals=(CandidateProposal(logical_id="a", payload=b"A"),),
        seed=0,
    )
    foreign: object = object()

    _expect_error(
        InvalidAcceleratorResultError,
        "trusted candidate verifier has wrong type",
        lambda: admit_search_result(
            result,
            cast("TrustedCandidateVerifier", foreign),
        ),
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "trusted candidate verifier returned non-boolean verdict",
        lambda: admit_search_result(result, _ForeignVerdictVerifier()),
    )


def test_admission_rejects_duplicate_proposal_identity() -> None:
    """Trusted admission rejects malformed search identity."""
    result = SearchResult(
        algorithm_id="deterministic-enumeration-v1",
        capability=TEST_CAPABILITY,
        proposals=(
            CandidateProposal(logical_id="same", payload=b"a"),
            CandidateProposal(logical_id="same", payload=b"b"),
        ),
        seed=17,
    )

    _expect_error(
        InvalidAcceleratorResultError,
        "duplicate search candidate logical ID",
        lambda: admit_search_result(result, _TrustedVerifier()),
    )


def test_candidate_subset_preserves_request_order_positions() -> None:
    """Zero, one, and multi-item subsets retain exact full-batch identity."""
    full = CandidateEvaluationBatch(
        evaluator_id="subset-v1",
        items=(
            CandidateWorkItem(logical_id="a", payload=b"A"),
            CandidateWorkItem(logical_id="b", payload=b"B"),
            CandidateWorkItem(logical_id="c", payload=b"C"),
            CandidateWorkItem(logical_id="d", payload=b"D"),
        ),
    ).validated()
    assert prepared_candidate_subset_id() == EXPECTED_CANDIDATE_SUBSET_ID
    for positions in ((), (1,), (0, 2, 3)):
        subset = prepare_candidate_subset(full, positions)
        projected, observed = subset.for_batch(full)
        assert observed == positions
        assert projected.items == tuple(
            full.items[index] for index in positions
        )


def test_candidate_subset_rejects_invalid_positions() -> None:
    """Mutable, duplicate, reordered, and out-of-range positions fail closed."""
    full = CandidateEvaluationBatch(
        evaluator_id="subset-v1",
        items=(
            CandidateWorkItem(logical_id="a", payload=b"A"),
            CandidateWorkItem(logical_id="b", payload=b"B"),
        ),
    ).validated()
    cases = (
        (cast("tuple[int, ...]", cast("object", [0])), "immutable tuple"),
        ((0, 0), "strictly increasing"),
        ((1, 0), "strictly increasing"),
        ((2,), "outside candidate batch"),
    )
    for positions, message in cases:
        _expect_error(
            InvalidAcceleratorWorkError,
            message,
            lambda positions=positions: prepare_candidate_subset(
                full, positions
            ),
        )


def test_candidate_subset_rejects_forged_and_cross_batch_state() -> None:
    """Subset proof cannot be fabricated or rebound to an equal batch."""
    full = CandidateEvaluationBatch(
        evaluator_id="subset-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"A"),),
    ).validated()
    replacement = CandidateEvaluationBatch(
        evaluator_id=full.evaluator_id,
        items=full.items,
    ).validated()
    valid = prepare_candidate_subset(full, (0,))
    forged = PreparedCandidateSubset(
        full_batch=full,
        batch=valid.batch,
        positions=(0,),
        _proof=object(),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "subset is forged",
        lambda: forged.for_batch(full),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "changed full candidate batch",
        lambda: valid.for_batch(replacement),
    )


def test_work_requests_require_exact_immutable_runtime_types() -> None:
    """Neutral request objects reject mutable storage and foreign members."""
    mutable_payload: object = bytearray(b"payload")
    mutable_items: object = [CandidateWorkItem("a", b"payload")]
    foreign_item: object = object()
    foreign_identity: object = 1

    _expect_error(
        InvalidAcceleratorWorkError,
        "search problem must use immutable bytes",
        lambda: SearchRequest(
            algorithm_id="algorithm",
            evaluation_budget=1,
            problem=cast("bytes", cast("object", mutable_payload)),
            seed=0,
        ).validated(),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "candidate payload must use immutable bytes",
        lambda: CandidateWorkItem(
            logical_id="a",
            payload=cast("bytes", cast("object", mutable_payload)),
        ).validated(),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "candidate items must use an immutable tuple",
        lambda: CandidateEvaluationBatch(
            evaluator_id="evaluator",
            items=cast(
                "tuple[CandidateWorkItem, ...]",
                cast("object", mutable_items),
            ),
        ).validated(),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "candidate item has wrong type",
        lambda: CandidateEvaluationBatch(
            evaluator_id="evaluator",
            items=(cast("CandidateWorkItem", foreign_item),),
        ).validated(),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "candidate logical ID must use the exact string type",
        lambda: CandidateWorkItem(
            logical_id=cast("str", cast("object", foreign_identity)),
            payload=b"payload",
        ).validated(),
    )


def test_candidate_results_require_exact_immutable_runtime_types() -> None:
    """Candidate evidence rejects lists, duck items, and mutable payloads."""
    batch = CandidateEvaluationBatch(
        evaluator_id="evaluator",
        items=(CandidateWorkItem("a", b"input"),),
    )
    mutable_items: object = [CandidateEvidence("a", b"output")]
    mutable_payload: object = bytearray(b"output")
    foreign_item: object = object()

    cases = (
        (
            CandidateEvaluationResult(
                capability=TEST_CAPABILITY,
                evaluator_id="evaluator",
                items=cast(
                    "tuple[CandidateEvidence, ...]",
                    cast("object", mutable_items),
                ),
            ),
            "candidate evidence items must use an immutable tuple",
        ),
        (
            CandidateEvaluationResult(
                capability=TEST_CAPABILITY,
                evaluator_id="evaluator",
                items=(
                    CandidateEvidence(
                        logical_id="a",
                        payload=cast("bytes", cast("object", mutable_payload)),
                    ),
                ),
            ),
            "candidate evidence payload must use immutable bytes",
        ),
        (
            CandidateEvaluationResult(
                capability=TEST_CAPABILITY,
                evaluator_id="evaluator",
                items=(cast("CandidateEvidence", foreign_item),),
            ),
            "candidate evidence item has wrong type",
        ),
    )
    for result, message in cases:
        _expect_error(
            InvalidAcceleratorResultError,
            message,
            lambda result=result: result.validated_against(
                batch,
                TEST_CAPABILITY,
            ),
        )


def test_search_and_hint_results_require_exact_runtime_types() -> None:
    """Search proposals, hints, seeds, and capabilities fail closed by type."""
    request = SearchRequest("algorithm", 1, b"problem", 0)
    assist = VerificationAssistBatch(
        items=(CandidateWorkItem("a", b"input"),),
        verifier_id="verifier",
    )
    mutable_proposals: object = [CandidateProposal("a", b"payload")]
    mutable_hints: object = [VerificationHint("a", b"hint")]
    mutable_payload: object = bytearray(b"payload")
    foreign_identity: object = 1
    foreign_seed: object = False
    malformed_capability = AcceleratorCapability(
        backend_id=cast("str", cast("object", foreign_identity)),
        device_arch="arch",
        device_name="device",
    )

    search_cases = (
        (
            SearchResult(
                "algorithm",
                TEST_CAPABILITY,
                cast(
                    "tuple[CandidateProposal, ...]",
                    cast("object", mutable_proposals),
                ),
                0,
            ),
            "search proposals must use an immutable tuple",
        ),
        (
            SearchResult(
                "algorithm",
                TEST_CAPABILITY,
                (
                    CandidateProposal(
                        "a",
                        cast("bytes", cast("object", mutable_payload)),
                    ),
                ),
                0,
            ),
            "search proposal payload must use immutable bytes",
        ),
        (
            SearchResult(
                "algorithm",
                TEST_CAPABILITY,
                (
                    CandidateProposal(
                        cast("str", cast("object", foreign_identity)),
                        b"x",
                    ),
                ),
                0,
            ),
            "search candidate logical ID must use the exact string type",
        ),
        (
            SearchResult(
                "algorithm",
                TEST_CAPABILITY,
                (),
                cast("int", foreign_seed),
            ),
            "search seed outside unsigned 64-bit domain",
        ),
        (
            SearchResult("algorithm", malformed_capability, (), 0),
            "accelerator result capability backend ID must use",
        ),
    )
    for result, message in search_cases:
        _expect_error(
            InvalidAcceleratorResultError,
            message,
            lambda result=result: result.validated_against(
                request,
                TEST_CAPABILITY,
            ),
        )

    _expect_error(
        InvalidAcceleratorResultError,
        "verification hints must use an immutable tuple",
        lambda: VerificationAssistResult(
            capability=TEST_CAPABILITY,
            hints=cast(
                "tuple[VerificationHint, ...]",
                cast("object", mutable_hints),
            ),
            verifier_id="verifier",
        ).validated_against(assist, TEST_CAPABILITY),
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "verification hint payload must use immutable bytes",
        lambda: VerificationAssistResult(
            capability=TEST_CAPABILITY,
            hints=(
                VerificationHint(
                    logical_id="a",
                    payload=cast("bytes", cast("object", mutable_payload)),
                ),
            ),
            verifier_id="verifier",
        ).validated_against(assist, TEST_CAPABILITY),
    )


def test_cpu_candidate_handler_output_is_validated_before_return() -> None:
    """Direct CPU evaluation cannot publish mutable or foreign payloads."""
    batch = CandidateEvaluationBatch(
        evaluator_id="candidate-handler-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"input"),),
    )
    mutable_payload: object = bytearray(b"output")
    foreign_payload: object = "output"

    for payload in (mutable_payload, foreign_payload):

        def malformed_handler(
            value: bytes,
            payload: object = payload,
        ) -> bytes:
            del value
            return cast("bytes", payload)

        _expect_error(
            InvalidAcceleratorResultError,
            "candidate evidence payload must use immutable bytes",
            lambda: CpuCandidateEvaluationAdapter(
                "candidate-handler-v1",
                malformed_handler,
            ).evaluate(batch),
        )


def test_cpu_adapter_handlers_must_be_callable() -> None:
    """Foreign callback objects fail during CPU adapter construction."""
    foreign: object = object()

    _expect_error(
        InvalidAcceleratorWorkError,
        "candidate evaluation handler must be callable",
        lambda: CpuCandidateEvaluationAdapter(
            "reverse-bytes-v1",
            cast("CandidateEvaluationHandler", foreign),
        ),
    )
    _expect_error(
        InvalidAcceleratorWorkError,
        "search handler must be callable",
        lambda: CpuSearchExecutionAdapter(
            "deterministic-enumeration-v1",
            cast("SearchHandler", foreign),
        ),
    )


def test_cpu_adapter_identities_require_exact_strings() -> None:
    """CPU callback adapters reject truthy foreign identity values."""
    for foreign_identity in (1, True):
        identity: object = foreign_identity
        _expect_error(
            InvalidAcceleratorWorkError,
            "candidate evaluator ID must use the exact string type",
            lambda identity=identity: CpuCandidateEvaluationAdapter(
                cast("str", cast("object", identity)),
                _reverse,
            ),
        )
        _expect_error(
            InvalidAcceleratorWorkError,
            "search algorithm ID must use the exact string type",
            lambda identity=identity: CpuSearchExecutionAdapter(
                cast("str", cast("object", identity)),
                _search,
            ),
        )


@final
class _MalformedCapabilityCandidateBackend(CandidateEvaluationAdapter):
    def __init__(self) -> None:
        self.calls = 0

    @override
    def capability(self) -> AcceleratorCapability:
        malformed: object = object()
        return cast("AcceleratorCapability", malformed)

    @override
    def evaluate(
        self,
        batch: CandidateEvaluationBatch,
    ) -> CandidateEvaluationResult:
        _ = batch
        self.calls += 1
        message = "malformed candidate backend executed"
        raise AssertionError(message)


@final
class _MalformedCapabilitySearchBackend(SearchExecutionAdapter):
    def __init__(self) -> None:
        self.calls = 0

    @override
    def capability(self) -> AcceleratorCapability:
        malformed: object = object()
        return cast("AcceleratorCapability", malformed)

    @override
    def search(self, request: SearchRequest) -> SearchResult:
        _ = request
        self.calls += 1
        message = "malformed search backend executed"
        raise AssertionError(message)


@final
class _MalformedCapabilityHintBackend(VerificationAssistAdapter):
    def __init__(self) -> None:
        self.calls = 0

    @override
    def capability(self) -> AcceleratorCapability:
        malformed: object = object()
        return cast("AcceleratorCapability", malformed)

    @override
    def assist(
        self,
        batch: VerificationAssistBatch,
    ) -> VerificationAssistResult:
        _ = batch
        self.calls += 1
        message = "malformed hint backend executed"
        raise AssertionError(message)


def test_synchronous_preferred_capabilities_fail_before_backend_work() -> None:
    """Malformed optional metadata cannot execute backend work."""
    expected_payload = b"cba"
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    candidate = _MalformedCapabilityCandidateBackend()
    candidate_result = evaluate_candidates(
        batch,
        CpuCandidateEvaluationAdapter("reverse-bytes-v1", _reverse),
        candidate,
    )
    assert candidate_result.items[0].payload == expected_payload
    assert candidate.calls == 0

    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=2,
        problem=b"problem",
        seed=17,
    )
    search = _MalformedCapabilitySearchBackend()
    search_result = execute_search(
        request,
        CpuSearchExecutionAdapter(
            "deterministic-enumeration-v1",
            _search,
        ),
        search,
    )
    assert search_result.proposals
    assert search.calls == 0

    hints = _MalformedCapabilityHintBackend()
    assist_batch = VerificationAssistBatch(
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
        verifier_id="verification-v1",
    )
    assert request_verification_hints(assist_batch, hints) == ()
    assert hints.calls == 0


def test_synchronous_reference_capabilities_fail_before_backend_work() -> None:
    """Malformed mandatory metadata raises before candidate or search work."""
    candidate = _MalformedCapabilityCandidateBackend()
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "candidate accelerator capability has wrong type",
        lambda: evaluate_candidates(batch, candidate),
    )
    assert candidate.calls == 0

    search = _MalformedCapabilitySearchBackend()
    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=2,
        problem=b"problem",
        seed=17,
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "search accelerator capability has wrong type",
        lambda: execute_search(request, search),
    )
    assert search.calls == 0


@final
class _ForeignCandidateResultBackend(CandidateEvaluationAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def evaluate(
        self,
        batch: CandidateEvaluationBatch,
    ) -> CandidateEvaluationResult:
        _ = batch
        foreign: object = object()
        return cast("CandidateEvaluationResult", foreign)


@final
class _ForeignSearchResultBackend(SearchExecutionAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def search(self, request: SearchRequest) -> SearchResult:
        _ = request
        foreign: object = object()
        return cast("SearchResult", foreign)


@final
class _ForeignVerificationResultBackend(VerificationAssistAdapter):
    @override
    def capability(self) -> AcceleratorCapability:
        return TEST_CAPABILITY

    @override
    def assist(
        self,
        batch: VerificationAssistBatch,
    ) -> VerificationAssistResult:
        _ = batch
        foreign: object = object()
        return cast("VerificationAssistResult", foreign)


def test_synchronous_backends_require_exact_result_records() -> None:
    """Foreign result objects fallback or fail through stable typed errors."""
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    reference = CpuCandidateEvaluationAdapter("reverse-bytes-v1", _reverse)
    assert (
        evaluate_candidates(
            batch,
            reference,
            _ForeignCandidateResultBackend(),
        ).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "candidate backend result has wrong type",
        lambda: evaluate_candidates(batch, _ForeignCandidateResultBackend()),
    )

    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=1,
        problem=b"problem",
        seed=0,
    )
    search_reference = CpuSearchExecutionAdapter(
        "deterministic-enumeration-v1",
        _search,
    )
    assert (
        execute_search(
            request,
            search_reference,
            _ForeignSearchResultBackend(),
        ).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "search backend result has wrong type",
        lambda: execute_search(request, _ForeignSearchResultBackend()),
    )

    assist = VerificationAssistBatch(
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
        verifier_id="verification-v1",
    )
    assert (
        request_verification_hints(
            assist,
            _ForeignVerificationResultBackend(),
        )
        == ()
    )


def test_synchronous_adapter_protocol_surfaces_fail_closed() -> None:
    """Foreign adapters fallback or fail before protocol attribute access."""
    foreign: object = object()
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    candidate_reference = CpuCandidateEvaluationAdapter(
        "reverse-bytes-v1",
        _reverse,
    )
    assert (
        evaluate_candidates(
            batch,
            candidate_reference,
            cast("CandidateEvaluationAdapter", foreign),
        ).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "candidate evaluation adapter has wrong type",
        lambda: evaluate_candidates(
            batch,
            cast("CandidateEvaluationAdapter", foreign),
        ),
    )

    request = SearchRequest(
        algorithm_id="deterministic-enumeration-v1",
        evaluation_budget=1,
        problem=b"problem",
        seed=0,
    )
    search_reference = CpuSearchExecutionAdapter(
        "deterministic-enumeration-v1",
        _search,
    )
    assert (
        execute_search(
            request,
            search_reference,
            cast("SearchExecutionAdapter", foreign),
        ).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "search execution adapter has wrong type",
        lambda: execute_search(
            request,
            cast("SearchExecutionAdapter", foreign),
        ),
    )

    assist = VerificationAssistBatch(
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
        verifier_id="verification-v1",
    )
    assert (
        request_verification_hints(
            assist,
            cast("VerificationAssistAdapter", foreign),
        )
        == ()
    )


@final
class _ForeignSeedFormatter:
    """An invalid search identity must not render injected methods."""

    @override
    def __str__(self) -> Never:
        raise AssertionError

    @override
    def __repr__(self) -> Never:
        raise AssertionError


def test_search_port_invalid_seed_never_formats_foreign_objects() -> None:
    """Both caller and backend seed admission remain typed under sabotage."""
    request = SearchRequest("algorithm", 1, b"problem", 0)
    foreign = cast("int", cast("object", _ForeignSeedFormatter()))
    _expect_error(
        InvalidAcceleratorWorkError,
        "search seed outside unsigned 64-bit domain",
        lambda: replace(request, seed=foreign).validated(),
    )
    result = SearchResult("algorithm", TEST_CAPABILITY, (), foreign)
    _expect_error(
        InvalidAcceleratorResultError,
        "search seed outside unsigned 64-bit domain",
        lambda: result.validated_against(request, TEST_CAPABILITY),
    )


def test_search_port_invalid_huge_seed_bypasses_decimal_digit_limit() -> None:
    """Out-of-range integers reject without host decimal serialization."""
    old_limit = sys.get_int_max_str_digits()
    try:
        sys.set_int_max_str_digits(640)
        huge = 10**1000
        request = SearchRequest("algorithm", 1, b"problem", 0)
        _expect_error(
            InvalidAcceleratorWorkError,
            "search seed outside unsigned 64-bit domain",
            lambda: replace(request, seed=huge).validated(),
        )
        result = SearchResult("algorithm", TEST_CAPABILITY, (), huge)
        _expect_error(
            InvalidAcceleratorResultError,
            "search seed outside unsigned 64-bit domain",
            lambda: result.validated_against(request, TEST_CAPABILITY),
        )
    finally:
        sys.set_int_max_str_digits(old_limit)


@final
class _HostileProtocolProperty:
    """A forged protocol instance can raise during structural introspection."""

    @override
    def __getattribute__(self, name: str) -> object:
        if name in {"capability", "accepts"}:
            raise ValueError
        return super().__getattribute__(name)


def test_hostile_protocol_property_lookup_falls_back_and_rejects() -> None:
    """Adapter and verifier validation cannot leak hostile property faults."""
    hostile: object = _HostileProtocolProperty()
    batch = CandidateEvaluationBatch(
        evaluator_id="reverse-bytes-v1",
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
    )
    candidate_reference = CpuCandidateEvaluationAdapter(
        "reverse-bytes-v1", _reverse
    )
    bad_candidate = cast("CandidateEvaluationAdapter", cast("object", hostile))
    assert (
        evaluate_candidates(
            batch, candidate_reference, bad_candidate
        ).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "candidate evaluation adapter has wrong type",
        lambda: evaluate_candidates(batch, bad_candidate),
    )

    request = SearchRequest("deterministic-enumeration-v1", 1, b"problem", 0)
    search_reference = CpuSearchExecutionAdapter(
        "deterministic-enumeration-v1", _search
    )
    bad_search = cast("SearchExecutionAdapter", cast("object", hostile))
    assert (
        execute_search(request, search_reference, bad_search).capability
        == CPU_WORK_CAPABILITY
    )
    _expect_error(
        InvalidAcceleratorResultError,
        "search execution adapter has wrong type",
        lambda: execute_search(request, bad_search),
    )

    assist = VerificationAssistBatch(
        items=(CandidateWorkItem(logical_id="a", payload=b"abc"),),
        verifier_id="verification-v1",
    )
    assert (
        request_verification_hints(
            assist, cast("VerificationAssistAdapter", cast("object", hostile))
        )
        == ()
    )
    result = execute_search(request, search_reference)
    _expect_error(
        InvalidAcceleratorResultError,
        "trusted candidate verifier has wrong type",
        lambda: admit_search_result(
            result, cast("TrustedCandidateVerifier", cast("object", hostile))
        ),
    )
