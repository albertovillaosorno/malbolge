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
#   - Regression evidence for backend-neutral evaluated-search checkpoints.
# - Must-Not:
#   - Claim product resume integration or candidate acceptance authority.
# - Allows:
#   - Inputs: deterministic search requests, batches, and evidence prefixes.
#   - Outputs: exact round-trip and fail-closed compatibility assertions.
#   - Side effects: none.
# - Split-When:
#   - Split when algorithm-specific resume execution needs its own fixtures.
# - Merge-When:
#   - Merge when another suite owns the same search checkpoint codec contract.
# - Summary:
#   - Evaluated-search checkpoint codec regressions.
# - Description:
#   - Proves canonical state survives backend changes and rejects drift.
# - Usage:
#   - Runs with the optimizer Python validation suite.
# - Defaults:
#   - Mismatched, mutable, malformed, or noncanonical state is rejected.
#

"""Regression tests for backend-neutral evaluated-search checkpoints."""

from __future__ import annotations

from dataclasses import replace
import json
from typing import Never
from typing import cast
from typing import override

from accelerator import search_checkpoint as checkpoint_module
from accelerator.search_checkpoint import SEARCH_CHECKPOINT_CODEC_ID
from accelerator.search_checkpoint import SearchCheckpointError
from accelerator.search_checkpoint import decode_search_checkpoint
from accelerator.search_checkpoint import encode_search_checkpoint
from accelerator.search_checkpoint import search_checkpoint_codec_id
from accelerator.work_ports import CandidateEvaluationBatch
from accelerator.work_ports import CandidateEvidence
from accelerator.work_ports import CandidateWorkItem
from accelerator.work_ports import SearchRequest
from accelerator.work_ports import indexed_candidate_items_from_rotated_u32le
import pytest

ALGORITHM_ID = "checkpoint-test-search-v1"
BACKEND_FIELD = "backend"
DEVICE_FIELD = "device"
EVALUATOR_ID = "checkpoint-test-evaluator-v1"


def _request() -> SearchRequest:
    return SearchRequest(
        algorithm_id=ALGORITHM_ID,
        evaluation_budget=3,
        problem=b"problem-v1",
        seed=17,
    )


def _batch() -> CandidateEvaluationBatch:
    return CandidateEvaluationBatch(
        evaluator_id=EVALUATOR_ID,
        items=(
            CandidateWorkItem(logical_id="candidate-0", payload=b"alpha"),
            CandidateWorkItem(logical_id="candidate-1", payload=b"beta"),
            CandidateWorkItem(logical_id="candidate-2", payload=b"gamma"),
        ),
    )


def _evidence() -> tuple[CandidateEvidence, ...]:
    return (
        CandidateEvidence(logical_id="candidate-0", payload=b"evidence-a"),
        CandidateEvidence(logical_id="candidate-1", payload=b"evidence-b"),
    )


def test_search_checkpoint_round_trip_is_backend_neutral() -> None:
    """Exact evidence bytes restore without carrying backend identity."""
    request = _request()
    batch = _batch()
    evidence = _evidence()

    encoded = encode_search_checkpoint(request, batch, evidence)
    restored = decode_search_checkpoint(encoded, request, batch)
    document = cast("dict[str, object]", json.loads(encoded))

    assert search_checkpoint_codec_id() == SEARCH_CHECKPOINT_CODEC_ID
    assert restored.completed_evidence == evidence
    assert restored.completed_units == len(evidence)
    assert restored.total_units == len(batch.items)
    assert BACKEND_FIELD not in document
    assert DEVICE_FIELD not in document
    assert encode_search_checkpoint(request, batch, evidence) == encoded


def test_search_checkpoint_supports_packed_indexed_batches() -> None:
    """Packed candidate storage restores through the same portable codec."""
    request = _request()
    batch = CandidateEvaluationBatch(
        evaluator_id=EVALUATOR_ID,
        items=indexed_candidate_items_from_rotated_u32le(
            logical_id_prefix="candidate-",
            logical_indices_u32le=(
                (0).to_bytes(4, "little")
                + (1).to_bytes(4, "little")
                + (2).to_bytes(4, "little")
            ),
            payload_width=1,
            payloads=b"abc",
        ),
    )
    evidence = (CandidateEvidence(logical_id="candidate-0", payload=b"x"),)
    tuple_batch = CandidateEvaluationBatch(
        evaluator_id=EVALUATOR_ID,
        items=(
            CandidateWorkItem(logical_id="candidate-0", payload=b"a"),
            CandidateWorkItem(logical_id="candidate-1", payload=b"b"),
            CandidateWorkItem(logical_id="candidate-2", payload=b"c"),
        ),
    )

    encoded = encode_search_checkpoint(request, batch, evidence)
    restored = decode_search_checkpoint(encoded, request, batch)

    assert restored.completed_evidence == evidence
    assert restored.total_units == len(batch.items)
    assert encode_search_checkpoint(request, tuple_batch, evidence) == encoded


def test_search_checkpoint_accepts_empty_evidence_payload() -> None:
    """An exact completed candidate may have an empty evidence payload."""
    request = _request()
    batch = _batch()
    evidence = (CandidateEvidence(logical_id="candidate-0", payload=b""),)

    encoded = encode_search_checkpoint(request, batch, evidence)
    restored = decode_search_checkpoint(encoded, request, batch)

    assert restored.completed_evidence == evidence


def test_search_checkpoint_accepts_empty_completed_prefix() -> None:
    """A checkpoint before the first completed candidate is canonical."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, ())

    restored = decode_search_checkpoint(encoded, request, batch)

    assert restored.completed_evidence == ()
    assert restored.completed_units == 0
    assert restored.total_units == len(batch.items)


def test_search_checkpoint_rejects_request_and_batch_drift() -> None:
    """Source search identity and exact candidate bytes remain bound."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    changed_request = replace(request, problem=b"problem-v2")
    changed_batch = replace(
        batch,
        items=(
            batch.items[0],
            CandidateWorkItem(logical_id="candidate-1", payload=b"changed"),
            batch.items[2],
        ),
    )

    with pytest.raises(SearchCheckpointError, match="problem_sha256"):
        _ = decode_search_checkpoint(encoded, changed_request, batch)
    with pytest.raises(SearchCheckpointError, match="batch_fingerprint"):
        _ = decode_search_checkpoint(encoded, request, changed_batch)


def test_search_checkpoint_rejects_foreign_evidence_identity_type() -> None:
    """Direct evidence identity aliases cannot bypass exact string admission."""
    request = _request()
    batch = _batch()
    invalid = CandidateEvidence(
        logical_id=cast("str", cast("object", 0)),
        payload=b"evidence",
    )

    with pytest.raises(SearchCheckpointError, match="exact str type"):
        _ = encode_search_checkpoint(request, batch, (invalid,))


def test_search_checkpoint_rejects_excess_prefix_before_payload_decode(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Excess completed candidates never trigger their base64 decoder."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    evidence = cast("list[dict[str, object]]", document["completed_evidence"])
    evidence.extend([dict(evidence[0]), dict(evidence[0])])
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload from excess completed prefix")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="exceeds candidate batch"):
        _ = decode_search_checkpoint(payload, request, batch)


@pytest.mark.parametrize("declared", [0, True, -1])
def test_search_checkpoint_rejects_invalid_completed_units_before_decode(
    declared: object,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Invalid completion metadata cannot trigger opaque payload decoding."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    document["completed_units"] = declared
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload before completion count admission")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="completed_units"):
        _ = decode_search_checkpoint(payload, request, batch)


@pytest.mark.parametrize("field", ["seed", "evaluation_budget"])
def test_search_checkpoint_rejects_boolean_identity_before_decode(
    field: str,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """JSON bool/int equality cannot defer exact search-identity rejection."""
    request = replace(_request(), evaluation_budget=1, seed=1)
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    document[field] = True
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload before exact search identity admission")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match=field):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_boolean_total_before_payload_decode(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A total count disguised as bool cannot trigger opaque decoding."""
    request = _request()
    batch = CandidateEvaluationBatch(
        evaluator_id=EVALUATOR_ID,
        items=(_batch().items[0],),
    )
    evidence = (CandidateEvidence(logical_id="candidate-0", payload=b"a"),)
    encoded = encode_search_checkpoint(request, batch, evidence)
    document = cast("dict[str, object]", json.loads(encoded))
    document["total_units"] = True
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload before total count admission")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="total_units"):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_wrong_order_before_payload_decode(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign candidate identity fails before decoding the opaque payload."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    evidence = cast("list[dict[str, object]]", document["completed_evidence"])
    evidence[0]["logical_id"] = "foreign-candidate"
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload from nonprefix evidence")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="exact batch prefix"):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_later_identity_before_any_decoding(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Every prefix identity is admitted before decoding the first payload."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    evidence = cast("list[dict[str, object]]", document["completed_evidence"])
    evidence[-1]["logical_id"] = "out-of-order-candidate"
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded evidence before checking every candidate identity")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="exact batch prefix"):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_later_payload_type_before_any_decoding(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Every payload header has exact string type before base64 admission."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    evidence = cast("list[dict[str, object]]", document["completed_evidence"])
    evidence[-1]["payload_base64"] = True
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded evidence before checking every payload header")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    with pytest.raises(SearchCheckpointError, match="exact string type"):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_noncanonical_json_before_decoding(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Noncanonical JSON never grants authority to decode evidence bytes."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    variants = (
        encoded.removesuffix(b"\n"),
        encoded.replace(b'"schema":', b'"schema" :', 1),
    )

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded payload before canonical JSON admission")

    monkeypatch.setattr(checkpoint_module, "b64decode", prohibit_decode)
    for payload in variants:
        assert payload != encoded
        with pytest.raises(SearchCheckpointError, match="not canonical"):
            _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_nonprefix_and_mutable_evidence() -> None:
    """Only an immutable request-order evidence prefix can be persisted."""
    request = _request()
    batch = _batch()
    wrong_order = tuple(reversed(_evidence()))

    with pytest.raises(SearchCheckpointError, match="exact batch prefix"):
        _ = encode_search_checkpoint(request, batch, wrong_order)
    with pytest.raises(SearchCheckpointError, match="immutable tuple"):
        _ = encode_search_checkpoint(
            request,
            batch,
            cast(
                "tuple[CandidateEvidence, ...]",
                cast("object", list(_evidence())),
            ),
        )
    mutable = CandidateEvidence(
        logical_id="candidate-0",
        payload=cast("bytes", cast("object", bytearray(b"mutable"))),
    )
    with pytest.raises(SearchCheckpointError, match="immutable bytes"):
        _ = encode_search_checkpoint(request, batch, (mutable,))


def test_search_checkpoint_rejects_boolean_completed_count() -> None:
    """Boolean aliases cannot satisfy integer progress counters."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    document["completed_units"] = True
    payload = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    with pytest.raises(SearchCheckpointError, match="non-negative integer"):
        _ = decode_search_checkpoint(payload, request, batch)


def test_search_checkpoint_rejects_parser_stack_overflow() -> None:
    """A deeply nested JSON document cannot escape the codec error type."""
    nested = (b"[" * 100_000) + b"null" + (b"]" * 100_000)
    with pytest.raises(
        SearchCheckpointError, match="invalid search checkpoint JSON"
    ):
        _ = decode_search_checkpoint(nested, _request(), _batch())


def test_search_checkpoint_rejects_corrupt_and_noncanonical_json() -> None:
    """Malformed payloads and alternate JSON spellings fail closed."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    document = cast("dict[str, object]", json.loads(encoded))
    evidence = cast("list[dict[str, object]]", document["completed_evidence"])
    evidence[0]["payload_base64"] = "***"
    malformed = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()

    with pytest.raises(SearchCheckpointError, match="payload_base64"):
        _ = decode_search_checkpoint(malformed, request, batch)

    noncanonical = json.dumps(
        cast("dict[str, object]", json.loads(encoded)),
        sort_keys=True,
        indent=2,
    ).encode()
    with pytest.raises(SearchCheckpointError, match="not canonical"):
        _ = decode_search_checkpoint(noncanonical, request, batch)

    duplicate = encoded.replace(
        b'"seed":17,',
        b'"seed":17,"seed":17,',
        1,
    )
    with pytest.raises(SearchCheckpointError, match="duplicate"):
        _ = decode_search_checkpoint(duplicate, request, batch)

    with pytest.raises(SearchCheckpointError, match="exact immutable bytes"):
        _ = decode_search_checkpoint(
            cast("bytes", cast("object", bytearray(encoded))),
            request,
            batch,
        )


class _ForeignCheckpointMapping(dict[str, object]):  # ruff: ignore[subclass-builtin]
    """An injected JSON parser must not run foreign mapping hooks."""

    @override
    def items(self) -> Never:
        raise AssertionError


@pytest.mark.parametrize("nested", [False, True])
def test_search_checkpoint_rejects_foreign_parsed_mapping_before_traversal(
    monkeypatch: pytest.MonkeyPatch, *, nested: bool
) -> None:
    """Native top-level and evidence maps never dispatch foreign methods."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())
    parsed = cast("dict[str, object]", json.loads(encoded))
    foreign = _ForeignCheckpointMapping()
    parsed_result: object = foreign
    if nested:
        rows = cast("list[object]", parsed["completed_evidence"])
        rows[0] = foreign
        parsed_result = parsed

    def injected_parser(_text: str, *, object_pairs_hook: object) -> object:
        del _text, object_pairs_hook
        return parsed_result

    monkeypatch.setattr(json, "loads", injected_parser)
    with pytest.raises(SearchCheckpointError, match="must be an object"):
        _ = decode_search_checkpoint(encoded, request, batch)


class _ForeignCheckpointDecodeError(ValueError):
    """Foreign parser exceptions must not render through overridden methods."""

    @override
    def __str__(self) -> Never:
        raise AssertionError


def test_search_checkpoint_rejects_foreign_json_parser_error_safely(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """JSON parser failure must stay a typed checkpoint diagnostic."""
    encoded = encode_search_checkpoint(_request(), _batch(), _evidence())

    def fail_parser(_text: str, *, object_pairs_hook: object) -> Never:
        del _text, object_pairs_hook
        raise _ForeignCheckpointDecodeError

    monkeypatch.setattr(json, "loads", fail_parser)
    with pytest.raises(
        SearchCheckpointError, match="invalid search checkpoint JSON"
    ):
        _ = decode_search_checkpoint(encoded, _request(), _batch())


def test_search_checkpoint_rejects_foreign_base64_parser_error_safely(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Base64 dependency errors cannot escape through foreign formatters."""
    encoded = encode_search_checkpoint(_request(), _batch(), _evidence())

    def fail_base64(_payload: str, *, validate: bool) -> Never:
        del _payload, validate
        raise _ForeignCheckpointDecodeError

    monkeypatch.setattr(checkpoint_module, "b64decode", fail_base64)
    with pytest.raises(
        SearchCheckpointError, match="payload_base64 is invalid"
    ):
        _ = decode_search_checkpoint(encoded, _request(), _batch())


class _ForeignBase64Bytes(bytes):
    """Decode receipt shaped like bytes may override Python-facing methods."""

    @override
    def decode(self, *_args: object, **_kwargs: object) -> Never:
        raise AssertionError


@pytest.mark.parametrize(
    "foreign",
    [
        pytest.param(object(), id="object"),
        pytest.param(bytearray(b"evidence-a"), id="mutable"),
        pytest.param(_ForeignBase64Bytes(b"evidence-a"), id="subclass"),
    ],
)
def test_checkpoint_decoder_rejects_foreign_base64_decode_receipts(
    monkeypatch: pytest.MonkeyPatch, foreign: object
) -> None:
    """No non-native decoded receipt can enter re-encoding or evidence state."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())

    def fake_decode(_payload: str, *, validate: bool) -> object:
        del _payload, validate
        return foreign

    monkeypatch.setattr(checkpoint_module, "b64decode", fake_decode)
    with pytest.raises(
        SearchCheckpointError, match="decoded payload must use exact bytes"
    ):
        _ = decode_search_checkpoint(encoded, request, batch)


@pytest.mark.parametrize(
    "foreign",
    [
        pytest.param(object(), id="object"),
        pytest.param(_ForeignBase64Bytes(b"ZXZpZGVuY2UtYQ=="), id="subclass"),
    ],
)
def test_checkpoint_decoder_rejects_foreign_base64_encode_receipts(
    monkeypatch: pytest.MonkeyPatch, foreign: object
) -> None:
    """A forged canonicalization receipt cannot execute foreign decoders."""
    request = _request()
    batch = _batch()
    encoded = encode_search_checkpoint(request, batch, _evidence())

    def fake_encode(_payload: bytes) -> object:
        del _payload
        return foreign

    monkeypatch.setattr(checkpoint_module, "b64encode", fake_encode)
    with pytest.raises(
        SearchCheckpointError, match="encoded payload must use exact bytes"
    ):
        _ = decode_search_checkpoint(encoded, request, batch)


def test_search_checkpoint_rejects_joint_json_decoder_encoder_substitution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged parser and serializer cannot invent completed checkpoint work."""
    request = _request()
    batch = _batch()
    empty_checkpoint = encode_search_checkpoint(request, batch, ())
    fabricated = json.loads(
        encode_search_checkpoint(request, batch, _evidence())
    )
    empty_json = empty_checkpoint.decode("utf-8").removesuffix("\n")

    def invented_decoder(_text: str, *, object_pairs_hook: object) -> object:
        del object_pairs_hook
        return fabricated

    monkeypatch.setattr(json, "loads", invented_decoder)
    monkeypatch.setattr(json, "dumps", lambda *_args, **_kwargs: empty_json)

    with pytest.raises(SearchCheckpointError, match="serializer|not canonical"):
        _ = decode_search_checkpoint(empty_checkpoint, request, batch)


@pytest.mark.parametrize("providers", ("encoder-only", "encoder-and-dumps"))
def test_search_checkpoint_source_encoder_rejects_forged_completed_units(
    monkeypatch: pytest.MonkeyPatch, providers: str
) -> None:
    """Mutable JSONEncoder cannot invent canonical checkpoint progress."""
    request = _request()
    batch = _batch()
    source = encode_search_checkpoint(request, batch, _evidence())
    canonical = source.decode("utf-8").removesuffix("\n")
    forged = canonical.replace('"completed_units":2', '"completed_units":0', 1)
    assert forged != canonical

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
            SearchCheckpointError, match="JSON serializer disagrees with source"
        ):
            _ = encode_search_checkpoint(request, batch, _evidence())


def test_search_checkpoint_rejects_substituted_json_serializer(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An encoder cannot publish a checkpoint whose bytes do not fit its state."""
    monkeypatch.setattr(json, "dumps", lambda *_args, **_kwargs: "{}")

    with pytest.raises(SearchCheckpointError, match="serializer"):
        _ = encode_search_checkpoint(_request(), _batch(), _evidence())


def test_search_checkpoint_admits_equivalent_json_serializer(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A public serializer wrapper may agree with the source-bound reference."""
    original_dumps = json.dumps
    monkeypatch.setattr(
        json, "dumps", lambda *args, **kwargs: original_dumps(*args, **kwargs)
    )

    request = _request()
    batch = _batch()
    evidence = _evidence()
    encoded = encode_search_checkpoint(request, batch, evidence)
    assert (
        decode_search_checkpoint(encoded, request, batch).completed_evidence
        == evidence
    )


class _ForeignJsonText(str):
    """A serializer receipt may carry hostile equality behavior."""

    @override
    def __eq__(self, other: object) -> Never:
        del other
        raise AssertionError("foreign JSON text comparison invoked")

    __hash__ = str.__hash__


@pytest.mark.parametrize(
    "receipt",
    [
        pytest.param(None, id="absent"),
        pytest.param(b"{}", id="binary"),
        pytest.param(_ForeignJsonText("{}"), id="foreign-string"),
    ],
)
def test_search_checkpoint_rejects_foreign_json_serializer_receipt(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Only native canonical strings can influence checkpoint publication."""
    monkeypatch.setattr(json, "dumps", lambda *_args, **_kwargs: receipt)
    with pytest.raises(SearchCheckpointError, match="serializer"):
        _ = encode_search_checkpoint(_request(), _batch(), _evidence())


@pytest.mark.parametrize(
    "error_type", [RuntimeError, AttributeError, IndexError, OverflowError]
)
def test_search_checkpoint_contains_json_serializer_faults(
    monkeypatch: pytest.MonkeyPatch,
    error_type: type[Exception],
) -> None:
    """Unexpected serializer failures retain typed rejection and exact cause."""
    failure = error_type("injected serializer failure")

    def fail_serializer(*_args: object, **_kwargs: object) -> Never:
        raise failure

    monkeypatch.setattr(json, "dumps", fail_serializer)
    with pytest.raises(SearchCheckpointError, match="serializer") as caught:
        _ = encode_search_checkpoint(_request(), _batch(), _evidence())
    assert caught.value.__cause__ is failure


def test_search_checkpoint_rejects_serializer_mutating_document(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The public serializer cannot alter candidate evidence before admission."""
    original_dumps = json.dumps

    def change_document(document: dict[str, object], **kwargs: object) -> str:
        document["completed_evidence"] = []
        document["completed_units"] = 0
        return original_dumps(document, **kwargs)

    monkeypatch.setattr(json, "dumps", change_document)
    with pytest.raises(SearchCheckpointError, match="serializer"):
        _ = encode_search_checkpoint(_request(), _batch(), _evidence())
