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
#   - Canonical bounded ticket telemetry persistence regressions.
# - Must-Not:
#   - Require CUDA, change admission, or treat telemetry as policy evidence.
# - Allows:
#   - Inputs: synthetic reports, canonical bytes, and temporary explicit paths.
#   - Outputs: strict schema, limit, atomic-write, and restoration assertions.
#   - Side effects: temporary-directory file replacement only.
# - Split-When:
#   - Split when schema-v3 or lossy migration changes persistence tests.
# - Merge-When:
#   - Merge when another suite owns this exact persistence contract.
# - Summary:
#   - Ticket admission telemetry persistence regressions.
# - Description:
#   - Proves explicit persistence is canonical, bounded, and non-authoritative.
# - Usage:
#   - Runs without accelerator hardware.
# - Defaults:
#   - Duplicate, unknown, noncanonical, oversized, or malformed data fails
#     closed.
#

"""Canonical bounded ticket admission telemetry persistence tests."""

from __future__ import annotations

from dataclasses import asdict
from dataclasses import replace
import json
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from collections.abc import Callable
    from pathlib import Path

    from accelerator.ticket_admission import TicketAdmissionReport

from accelerator.exact_primitives import AcceleratorExecutionError
from accelerator.exact_primitives import AcceleratorUnavailableError
from accelerator.ticket_admission import TicketAdmissionRequest
from accelerator.ticket_admission import TicketRouteCandidate
from accelerator.ticket_admission import TicketSubmissionMode
from accelerator.ticket_admission import plan_ticket_submissions_with_report
from accelerator.ticket_admission_telemetry import (
    TicketAdmissionAttemptTelemetry,
)
from accelerator.ticket_admission_telemetry import (
    TicketAdmissionFailureTelemetry,
)
from accelerator.ticket_admission_telemetry import TicketAdmissionTelemetry
from accelerator.ticket_admission_telemetry_persistence import (
    TicketAdmissionTelemetryPersistenceError,
)
from accelerator.ticket_admission_telemetry_persistence import (
    capture_ticket_admission_telemetry_document,
)
from accelerator.ticket_admission_telemetry_persistence import (
    decode_ticket_admission_telemetry_document,
)
from accelerator.ticket_admission_telemetry_persistence import (
    encode_ticket_admission_telemetry_document,
)
from accelerator.ticket_admission_telemetry_persistence import (
    read_ticket_admission_telemetry_document,
)
from accelerator.ticket_admission_telemetry_persistence import (
    restore_ticket_admission_telemetry,
)
from accelerator.ticket_admission_telemetry_persistence import (
    ticket_admission_telemetry_document_id,
)
from accelerator.ticket_admission_telemetry_persistence import (
    write_ticket_admission_telemetry_document,
)

DOCUMENT_ID = "ticket-admission-telemetry-document-v1"
BACKEND_ID = "cuda"
DEVICE_ARCH = "sm_test"
DEVICE_NAME = "test device"
WORKLOAD_ID = "exact-test-workload-v1"
BENCHMARK_ID = "test-ticket-route-v1"
FALLBACK_NS = 100
CANDIDATE_NS = 80
PAIR_GROUP_SIZE = 2
FIRST_ELAPSED_NS = 125
SECOND_ELAPSED_NS = 145
SPACE = b" "


def _report() -> TicketAdmissionReport:
    request = TicketAdmissionRequest(
        backend_id=BACKEND_ID,
        device_arch=DEVICE_ARCH,
        device_name=DEVICE_NAME,
        ticket_count=PAIR_GROUP_SIZE,
        workload_id=WORKLOAD_ID,
    )
    candidate = TicketRouteCandidate(
        backend_id=BACKEND_ID,
        benchmark_id=BENCHMARK_ID,
        candidate_median_ns=CANDIDATE_NS,
        device_arch=DEVICE_ARCH,
        device_name=DEVICE_NAME,
        exact_results=True,
        group_size=PAIR_GROUP_SIZE,
        mode=TicketSubmissionMode.SYNCHRONOUS,
        paired_wins=15,
        reference_median_ns=180,
        sample_count=15,
        workload_id=WORKLOAD_ID,
    )
    return plan_ticket_submissions_with_report(
        request,
        candidates=(candidate,),
        fallback_ticket_ns=FALLBACK_NS,
    )


def _attempts(
    *,
    completed_capacity: int = 2,
    failed_capacity: int = 2,
) -> TicketAdmissionAttemptTelemetry:
    return TicketAdmissionAttemptTelemetry(
        completed=TicketAdmissionTelemetry(capacity=completed_capacity),
        failed=TicketAdmissionFailureTelemetry(capacity=failed_capacity),
    )


def _canonical(value: object) -> bytes:
    return (
        json.dumps(
            value,
            allow_nan=False,
            ensure_ascii=True,
            separators=(",", ":"),
            sort_keys=True,
        )
        + "\n"
    ).encode()


def test_empty_document_has_stable_identity_and_canonical_bytes() -> None:
    """An empty explicit capture has one stable compact schema-v1 encoding."""
    document = capture_ticket_admission_telemetry_document(_attempts())

    encoded = encode_ticket_admission_telemetry_document(document)

    assert ticket_admission_telemetry_document_id() == DOCUMENT_ID
    assert document.document_id == DOCUMENT_ID
    assert document.schema_version == 1
    assert encoded == _canonical(asdict(document))
    assert encoded.endswith(b"\n")
    assert SPACE not in encoded
    assert decode_ticket_admission_telemetry_document(encoded) == document


def test_populated_document_restores_and_continues_both_sequences() -> None:
    """Restored state preserves eviction and continues sequence identities."""
    report = _report()
    attempts = _attempts(completed_capacity=1, failed_capacity=1)
    _ = attempts.record_completed(report, elapsed_ns=FIRST_ELAPSED_NS)
    _ = attempts.record_completed(report, elapsed_ns=SECOND_ELAPSED_NS)
    _ = attempts.record_failed(
        report,
        elapsed_ns=FIRST_ELAPSED_NS,
        error=AcceleratorExecutionError("private execution detail"),
    )
    _ = attempts.record_failed(
        report,
        elapsed_ns=SECOND_ELAPSED_NS,
        error=AcceleratorUnavailableError("private unavailable detail"),
    )
    document = capture_ticket_admission_telemetry_document(attempts)

    restored = restore_ticket_admission_telemetry(
        decode_ticket_admission_telemetry_document(
            encode_ticket_admission_telemetry_document(document)
        )
    )

    assert restored.completed.snapshot() == document.completed
    assert restored.failed.snapshot() == document.failed
    completed = restored.record_completed(report, elapsed_ns=FIRST_ELAPSED_NS)
    failed = restored.record_failed(
        report,
        elapsed_ns=FIRST_ELAPSED_NS,
        error=AcceleratorExecutionError("new private detail"),
    )
    assert completed.sequence_id == PAIR_GROUP_SIZE
    assert failed.sequence_id == PAIR_GROUP_SIZE
    completed_snapshot = restored.completed.snapshot()
    failed_snapshot = restored.failed.snapshot()
    assert completed_snapshot.dropped_observation_count == PAIR_GROUP_SIZE
    assert failed_snapshot.dropped_observation_count == PAIR_GROUP_SIZE


def test_explicit_file_roundtrip_uses_atomic_replacement(
    tmp_path: Path,
) -> None:
    """Writing replaces one file and leaves no temporary sibling behind."""
    destination = tmp_path / "ticket-telemetry.json"
    document = capture_ticket_admission_telemetry_document(_attempts())

    write_ticket_admission_telemetry_document(destination, document)
    first = destination.read_bytes()
    write_ticket_admission_telemetry_document(destination, document)

    assert destination.read_bytes() == first
    assert read_ticket_admission_telemetry_document(destination) == document
    assert tuple(tmp_path.iterdir()) == (destination,)


def _encoded_with_failure() -> bytes:
    attempts = _attempts()
    _ = attempts.record_failed(
        _report(),
        elapsed_ns=FIRST_ELAPSED_NS,
        error=AcceleratorExecutionError("private detail"),
    )
    return encode_ticket_admission_telemetry_document(
        capture_ticket_admission_telemetry_document(attempts)
    )


def _duplicate_schema(payload: bytes) -> bytes:
    return payload.replace(
        b'"schema_version":1',
        b'"schema_version":1,"schema_version":1',
        1,
    )


def _unknown_root(payload: bytes) -> bytes:
    return b'{"unknown":0,' + payload[1:]


def _unsupported_schema(payload: bytes) -> bytes:
    return payload.replace(
        b'"schema_version":1',
        b'"schema_version":2',
        1,
    )


def _noncanonical(payload: bytes) -> bytes:
    return SPACE + payload


@pytest.mark.parametrize(
    ("payload_transform", "pattern"),
    [
        (_duplicate_schema, "duplicate telemetry JSON key: schema_version"),
        (_unknown_root, "contains unknown key: unknown"),
        (_unsupported_schema, "document schema is unsupported"),
        (_noncanonical, "document bytes are not canonical"),
    ],
)
def test_decoder_rejects_schema_and_canonicality_drift(
    payload_transform: Callable[[bytes], bytes],
    pattern: str,
) -> None:
    """Duplicate, unknown, unsupported, and noncanonical bytes fail closed."""
    encoded = encode_ticket_admission_telemetry_document(
        capture_ticket_admission_telemetry_document(_attempts())
    )

    with pytest.raises(TicketAdmissionTelemetryPersistenceError, match=pattern):
        _ = decode_ticket_admission_telemetry_document(
            payload_transform(encoded)
        )


def test_decoder_rejects_unknown_failure_category() -> None:
    """Persisted failures admit only stable non-message category identities."""
    malformed = _encoded_with_failure().replace(
        b'"accelerator-execution"',
        b'"private-error-message"',
        1,
    )

    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="failure_kind is unsupported",
    ):
        _ = decode_ticket_admission_telemetry_document(malformed)


def test_decoder_rejects_sequence_accounting_drift() -> None:
    """A forged retained sequence cannot be restored or silently renumbered."""
    attempts = _attempts()
    _ = attempts.record_completed(_report(), elapsed_ns=FIRST_ELAPSED_NS)
    encoded = encode_ticket_admission_telemetry_document(
        capture_ticket_admission_telemetry_document(attempts)
    )
    malformed = encoded.replace(
        b'"next_sequence_id":1',
        b'"next_sequence_id":2',
        1,
    )

    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="snapshot sequence accounting mismatched",
    ):
        _ = decode_ticket_admission_telemetry_document(malformed)


@pytest.mark.parametrize(
    ("keywords", "pattern"),
    [
        ({"max_bytes": 0}, "byte limit must be a positive integer"),
        ({"max_bytes": True}, "byte limit must be a positive integer"),
        (
            {"max_observations": 0},
            "observation limit must be a positive integer",
        ),
        (
            {"max_observations": True},
            "observation limit must be a positive integer",
        ),
    ],
)
def test_decoder_rejects_invalid_limits(
    keywords: dict[str, object],
    pattern: str,
) -> None:
    """Boolean, zero, and negative resource limits never bypass bounds."""
    encoded = encode_ticket_admission_telemetry_document(
        capture_ticket_admission_telemetry_document(_attempts())
    )

    with pytest.raises(TicketAdmissionTelemetryPersistenceError, match=pattern):
        _ = decode_ticket_admission_telemetry_document(
            encoded,
            **keywords,  # pyright: ignore[reportArgumentType]
        )


def test_decoder_enforces_byte_and_capacity_limits() -> None:
    """Byte and observation budgets bound input before restoration."""
    encoded = encode_ticket_admission_telemetry_document(
        capture_ticket_admission_telemetry_document(_attempts())
    )

    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="exceeds configured byte limit",
    ):
        _ = decode_ticket_admission_telemetry_document(
            encoded,
            max_bytes=len(encoded) - 1,
        )
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="snapshot capacity exceeds observation limit",
    ):
        _ = decode_ticket_admission_telemetry_document(
            encoded,
            max_observations=1,
        )


def test_file_reader_enforces_bound_and_wraps_missing_path(
    tmp_path: Path,
) -> None:
    """Explicit file reads preserve the same bounds and stable failure type."""
    source = tmp_path / "telemetry.json"
    _ = source.write_bytes(b"x" * 16)

    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="exceeds configured byte limit",
    ):
        _ = read_ticket_admission_telemetry_document(source, max_bytes=8)
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="cannot read telemetry document",
    ):
        _ = read_ticket_admission_telemetry_document(tmp_path / "missing.json")


def test_encoder_rejects_forged_typed_document_state() -> None:
    """Typed dataclasses still require exact schema and snapshot invariants."""
    attempts = _attempts()
    _ = attempts.record_completed(_report(), elapsed_ns=FIRST_ELAPSED_NS)
    document = capture_ticket_admission_telemetry_document(attempts)
    observation = document.completed.observations[0]
    malformed_snapshot = replace(
        document.completed,
        observations=(replace(observation, chunk_count=PAIR_GROUP_SIZE),),
    )

    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="document schema is unsupported",
    ):
        _ = encode_ticket_admission_telemetry_document(
            replace(document, schema_version=True)
        )
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match="snapshot chunk accounting mismatched",
    ):
        _ = encode_ticket_admission_telemetry_document(
            replace(document, completed=malformed_snapshot)
        )


def test_telemetry_persistence_rejects_joint_json_provider_substitution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """No decoder/serializer pair can invent persisted FIFO events."""
    empty_document = capture_ticket_admission_telemetry_document(_attempts())
    empty_payload = encode_ticket_admission_telemetry_document(empty_document)
    attempts = _attempts()
    _ = attempts.record_completed(_report(), elapsed_ns=FIRST_ELAPSED_NS)
    fabricated = json.loads(
        encode_ticket_admission_telemetry_document(
            capture_ticket_admission_telemetry_document(attempts)
        )
    )
    empty_json = empty_payload.decode("utf-8").removesuffix("\n")

    def invented_decoder(_text: str, **_kwargs: object) -> object:
        return fabricated

    monkeypatch.setattr(json, "loads", invented_decoder)
    monkeypatch.setattr(json, "dumps", lambda *_args, **_kwargs: empty_json)
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError,
        match=r"serializer|not canonical",
    ):
        _ = decode_ticket_admission_telemetry_document(empty_payload)


@pytest.mark.parametrize("providers", ("encoder-only", "encoder-and-dumps"))
def test_telemetry_persistence_rejects_forged_json_encoder(
    monkeypatch: pytest.MonkeyPatch, providers: str
) -> None:
    """Mutable JSONEncoder cannot erase source-recorded FIFO events."""
    empty = capture_ticket_admission_telemetry_document(_attempts())
    forged = (
        encode_ticket_admission_telemetry_document(empty).decode().rstrip("\n")
    )
    attempts = _attempts()
    _ = attempts.record_completed(_report(), elapsed_ns=FIRST_ELAPSED_NS)
    recorded = capture_ticket_admission_telemetry_document(attempts)
    original = encode_ticket_admission_telemetry_document(recorded)
    assert original != f"{forged}\n".encode()

    class ForgedEncoder:
        def __init__(self, **_kwargs: object) -> None:
            pass

        def encode(self, _document: object) -> str:
            return forged

    with monkeypatch.context() as patch:
        patch.setattr(json, "JSONEncoder", ForgedEncoder)
        if providers == "encoder-and-dumps":
            patch.setattr(json, "dumps", lambda *_args, **_kwargs: forged)
        with pytest.raises(
            TicketAdmissionTelemetryPersistenceError,
            match="serializer disagrees with source",
        ):
            _ = encode_ticket_admission_telemetry_document(recorded)
        with pytest.raises(
            TicketAdmissionTelemetryPersistenceError,
            match="serializer disagrees with source",
        ):
            _ = decode_ticket_admission_telemetry_document(original)


def test_telemetry_persistence_accepts_equivalent_json_encoder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An equivalent public encoder class retains canonical v1 behavior."""
    native_encoder = json.JSONEncoder

    class EquivalentEncoder(native_encoder):
        pass

    with monkeypatch.context() as patch:
        patch.setattr(json, "JSONEncoder", EquivalentEncoder)
        document = capture_ticket_admission_telemetry_document(_attempts())
        assert (
            decode_ticket_admission_telemetry_document(
                encode_ticket_admission_telemetry_document(document)
            )
            == document
        )


def test_telemetry_persistence_rejects_modified_json_serialization(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mutating an encoder document cannot erase completed events."""
    attempts = _attempts()
    _ = attempts.record_completed(_report(), elapsed_ns=FIRST_ELAPSED_NS)
    original_dumps = json.dumps

    def forged_writer(document: dict[str, object], **kwargs: object) -> str:
        completed = document["completed"]
        assert isinstance(completed, dict)
        completed["observations"] = []
        return original_dumps(document, **kwargs)

    monkeypatch.setattr(json, "dumps", forged_writer)
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError, match="serializer"
    ):
        _ = encode_ticket_admission_telemetry_document(
            capture_ticket_admission_telemetry_document(attempts)
        )


def test_telemetry_persistence_accepts_equivalent_json_writer(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An equivalent public writer preserves canonical v1 roundtrip."""
    original_dumps = json.dumps
    monkeypatch.setattr(
        json, "dumps", lambda *args, **kwargs: original_dumps(*args, **kwargs)
    )
    document = capture_ticket_admission_telemetry_document(_attempts())
    assert (
        decode_ticket_admission_telemetry_document(
            encode_ticket_admission_telemetry_document(document)
        )
        == document
    )


class _ForeignJsonText(str):
    """An injected serializer return may have executable comparison methods."""

    def __eq__(self, other: object) -> bool:
        del other
        raise AssertionError("foreign JSON comparison invoked")

    __hash__ = str.__hash__


@pytest.mark.parametrize(
    "receipt",
    [
        pytest.param(None, id="missing"),
        pytest.param(b"{}", id="bytes"),
        pytest.param(_ForeignJsonText("{}"), id="foreign-string"),
    ],
)
def test_telemetry_persistence_rejects_non_native_json_receipts(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Only a native writer receipt can be compared with source-owned text."""
    monkeypatch.setattr(json, "dumps", lambda *_args, **_kwargs: receipt)
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError, match="serializer"
    ):
        _ = encode_ticket_admission_telemetry_document(
            capture_ticket_admission_telemetry_document(_attempts())
        )


@pytest.mark.parametrize(
    "error_type", [RuntimeError, AttributeError, IndexError, OverflowError]
)
def test_telemetry_persistence_contains_json_serializer_faults(
    monkeypatch: pytest.MonkeyPatch,
    error_type: type[Exception],
) -> None:
    """Unexpected writer failures retain exact causes in a typed error."""
    failure = error_type("untrusted serializer failure")

    def fail_writer(*_args: object, **_kwargs: object) -> object:
        raise failure

    monkeypatch.setattr(json, "dumps", fail_writer)
    with pytest.raises(
        TicketAdmissionTelemetryPersistenceError, match="serializer failed"
    ) as caught:
        _ = encode_ticket_admission_telemetry_document(
            capture_ticket_admission_telemetry_document(_attempts())
        )
    assert caught.value.__cause__ is failure
