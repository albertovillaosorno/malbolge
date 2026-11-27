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
#   - Run-record rendering evidence for the superoptimization pilot.
# - Must-Not:
#   - Claim a run occurred or replace shared experiment-manifest validation.
# - Allows:
#   - Inputs: the checked-in plan, synthetic bounded results, fake provenance.
#   - Outputs: deterministic rendering, shared-validation, and drift assertions.
#   - Side effects: dynamic import and repository-local plan reads only.
# - Split-When:
#   - Recorded raw output gains independently governed persistence tests.
# - Merge-When:
#   - Shared experiment tooling owns this exact extension rendering contract.
# - Summary:
#   - Prove bounded results can become provenance-bound candidate run records.
# - Description:
#   - Uses shared schema-v1 validation without fabricating measured evidence.
# - Usage:
#   - Collected by the research algorithm Python test surface.
# - Defaults:
#   - Synthetic fixtures are never retained as research results.
#

"""Run-record rendering evidence for the superoptimization pilot."""

from __future__ import annotations

from dataclasses import dataclass
from dataclasses import replace
import importlib.util
import json
from pathlib import Path
import sys
import tomllib
from typing import Protocol
from typing import TYPE_CHECKING
from typing import cast

if TYPE_CHECKING:
    from collections.abc import Callable

import pytest

from scripts.validate import experiment_manifest as manifest_validator

_ROOT = Path(__file__).resolve().parents[5]
_RUN_RECORD = _ROOT / (
    "src/research/algorithms/composition/algorithms/"
    "superoptimization/run_record.py"
)
_PLAN = _ROOT / (
    "src/research/algorithms/domain/algorithms/"
    "superoptimization-research-program/experiment.toml"
)
_EXPERIMENT_ID = "superoptimization-research-program"
_COMPARISON_ID = "finite-verifier-gated-dual-bound-comparison-v1"
_FORMAT_ID = "superoptimization-run-record-v1"
_MEASUREMENT_FORMAT_ID = "superoptimization-measurement-run-record-v1"
_SERIES_FORMAT_ID = "superoptimization-five-repetition-measurement-v1"
_REPETITIONS = 5
_EVALUATIONS = 10_000
_WALL_NANOSECONDS = 60_000_000_000
_CANDIDATE_COUNT = 8_836
_COMMIT = "a" * 40
_WORKLOAD = "eb739238b375fde435e3948896f385e6be9ab5002078b242c2826153ce1810fc"
_OTHER_WORKLOAD = "b" * 64
_RAW_OUTPUT = "algorithms/superoptimization-research-program/out/run.json"
_ENUMERATION_ID = "deterministic-enumeration-v1"
_SEEDED_ID = "splitmix64-sparse-partial-fisher-yates-v1"
_STOP_EVALUATION = "evaluation-budget"
_FOUND = "verified-candidate-found"
_NOT_FOUND = "no-verified-candidate"
_FIRST_EVALUATION = 7
_FIRST_CANDIDATE = 42
_BEST_QUALITY = 3
_FIRST_ELAPSED = 5
_ENUM_ELAPSED = 12
_SEEDED_ELAPSED = 13
_RECORD_KIND_RUN = "run"
_FIRST_CANDIDATE_KEY = "first_verified_candidate"
_BEST_QUALITY_KEY = "best_quality"


@dataclass(frozen=True, slots=True)
class _ScheduleResult:
    schedule_id: str
    evaluations: int
    verified_count: int
    first_verified_evaluation: int | None
    first_verified_candidate: int | None
    best_candidate: int | None
    best_quality: int | None
    outcome: str


@dataclass(frozen=True, slots=True)
class _BoundedRun:
    result: _ScheduleResult
    elapsed_nanoseconds: int
    first_verified_elapsed_nanoseconds: int | None
    stop_reason: str


@dataclass(frozen=True, slots=True)
class _Comparison:
    comparison_id: str
    candidate_count: int
    evaluation_budget: int
    wall_clock_budget_nanoseconds: int
    seed: int
    enumeration: _BoundedRun
    seeded: _BoundedRun


@dataclass(frozen=True, slots=True)
class _Series:
    format_id: str
    repetitions: tuple[_Comparison, ...]


class _Provenance(Protocol):
    commit: str
    workload_sha256: str
    host: str
    accelerator: str
    toolchain: str
    outcome: str
    raw_output: str


class _RunRecordModule(Protocol):
    RunProvenance: object
    RunRecordError: type[ValueError]
    RUN_RECORD_FORMAT_ID: str
    MEASUREMENT_RUN_RECORD_FORMAT_ID: str

    def render_run_manifest(
        self,
        plan_text: str,
        provenance: _Provenance,
        result: _Comparison,
    ) -> str:
        """Render one candidate run manifest."""
        ...

    def render_measurement_run_manifest(
        self,
        plan_text: str,
        provenance: _Provenance,
        series: _Series,
    ) -> str:
        """Render one retained-measurement run manifest."""
        ...


def _load_run_record() -> _RunRecordModule:
    spec = importlib.util.spec_from_file_location(
        "superoptimization_run_record_test",
        _RUN_RECORD,
    )
    if spec is None or spec.loader is None:
        message = "superoptimization run-record module cannot be loaded"
        raise RuntimeError(message)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return cast("_RunRecordModule", cast("object", module))


_RUN_RECORD_MODULE = _load_run_record()


def _result() -> _Comparison:
    enumeration = _ScheduleResult(
        _ENUMERATION_ID,
        _EVALUATIONS,
        1,
        _FIRST_EVALUATION,
        _FIRST_CANDIDATE,
        _FIRST_CANDIDATE,
        _BEST_QUALITY,
        _FOUND,
    )
    seeded = _ScheduleResult(
        _SEEDED_ID,
        _EVALUATIONS,
        0,
        None,
        None,
        None,
        None,
        _NOT_FOUND,
    )
    return _Comparison(
        _COMPARISON_ID,
        _CANDIDATE_COUNT,
        _EVALUATIONS,
        _WALL_NANOSECONDS,
        0,
        _BoundedRun(
            enumeration,
            _ENUM_ELAPSED,
            _FIRST_ELAPSED,
            _STOP_EVALUATION,
        ),
        _BoundedRun(seeded, _SEEDED_ELAPSED, None, _STOP_EVALUATION),
    )


def _series() -> _Series:
    return _Series(_SERIES_FORMAT_ID, (_result(),) * _REPETITIONS)


def _provenance(
    *,
    commit: str = _COMMIT,
    workload_sha256: str = _WORKLOAD,
) -> _Provenance:
    factory = cast(
        "Callable[..., _Provenance]",
        _RUN_RECORD_MODULE.RunProvenance,
    )
    return factory(
        commit=commit,
        workload_sha256=workload_sha256,
        host="windows-x86_64-test",
        accelerator="none",
        toolchain="python-3.14.6",
        outcome="no-solution",
        raw_output=_RAW_OUTPUT,
    )


def _render(result: _Comparison | None = None) -> str:
    return _RUN_RECORD_MODULE.render_run_manifest(
        _PLAN.read_text(encoding="utf-8"),
        _provenance(),
        _result() if result is None else result,
    )


def test_rendered_run_uses_shared_manifest_authority() -> None:
    """Candidate run text satisfies the shared schema-v1 core contract."""
    first = _render()
    second = _render()
    assert first == second
    manifest = manifest_validator.parse_manifest(first)
    assert manifest.identifier == _EXPERIMENT_ID
    assert manifest.record_kind == _RECORD_KIND_RUN
    assert manifest.run is not None
    assert manifest.run.commit == _COMMIT
    assert manifest.run.workload_sha256 == _WORKLOAD
    assert manifest.run.raw_output == _RAW_OUTPUT


def test_run_extension_retains_verified_and_null_schedule_metrics() -> None:
    """Algorithm extension keeps positive and null outcomes distinguishable."""
    document = tomllib.loads(_render())
    extension = cast("dict[str, object]", document["superoptimization"])
    enumeration = cast("dict[str, object]", extension["enumeration"])
    seeded = cast("dict[str, object]", extension["seeded"])
    assert extension["format_id"] == _FORMAT_ID
    assert extension["comparison_id"] == _COMPARISON_ID
    assert enumeration["first_verified_candidate"] == _FIRST_CANDIDATE
    assert enumeration["best_quality"] == _BEST_QUALITY
    assert enumeration["first_verified_elapsed_nanoseconds"] == _FIRST_ELAPSED
    assert seeded["outcome"] == _NOT_FOUND
    assert _FIRST_CANDIDATE_KEY not in seeded
    assert _BEST_QUALITY_KEY not in seeded


def test_run_renderer_rejects_preregistered_bound_drift() -> None:
    """A result cannot silently change frozen evaluation or wall-time bounds."""
    drifted = replace(_result(), evaluation_budget=_EVALUATIONS - 1)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError,
        match="evaluation budget differs from plan",
    ):
        _ = _render(drifted)


def test_run_renderer_rejects_candidate_corpus_drift() -> None:
    """A result cannot replace the preregistered finite candidate corpus."""
    drifted = replace(_result(), candidate_count=_CANDIDATE_COUNT - 1)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError,
        match="candidate count differs from plan",
    ):
        _ = _render(drifted)


def test_run_renderer_rejects_workload_hash_drift() -> None:
    """Run provenance must bind the exact preregistered challenge workload."""
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError,
        match="workload hash differs from plan",
    ):
        _ = _RUN_RECORD_MODULE.render_run_manifest(
            _PLAN.read_text(encoding="utf-8"),
            _provenance(workload_sha256=_OTHER_WORKLOAD),
            _result(),
        )


def test_shared_validator_still_owns_commit_shape() -> None:
    """Renderer quoting never replaces the shared run-identity authority."""
    text = _RUN_RECORD_MODULE.render_run_manifest(
        _PLAN.read_text(encoding="utf-8"),
        _provenance(commit="short"),
        _result(),
    )
    with pytest.raises(
        manifest_validator.ExperimentManifestError,
        match="lowercase 40-hex Git commit",
    ):
        _ = manifest_validator.parse_manifest(text)


def test_measurement_run_manifest_binds_all_retained_repetitions() -> None:
    """Multi-repetition record keeps the full series identity in one run."""
    text = _RUN_RECORD_MODULE.render_measurement_run_manifest(
        _PLAN.read_text(encoding="utf-8"),
        _provenance(),
        _series(),
    )
    manifest = manifest_validator.parse_manifest(text)
    document = tomllib.loads(text)
    extension = cast(
        "dict[str, object]",
        document["superoptimization_measurement"],
    )
    assert manifest.record_kind == _RECORD_KIND_RUN
    assert extension["format_id"] == _MEASUREMENT_FORMAT_ID
    assert extension["measurement_series_id"] == _SERIES_FORMAT_ID
    assert extension["repetitions"] == _REPETITIONS


def test_measurement_run_manifest_rejects_one_repetition_bound_drift() -> None:
    """One drifted retained repetition invalidates the complete run record."""
    results = list(_series().repetitions)
    results[-1] = replace(results[-1], candidate_count=_CANDIDATE_COUNT - 1)
    series = _Series(_SERIES_FORMAT_ID, tuple(results))
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError,
        match="candidate count differs from plan",
    ):
        _ = _RUN_RECORD_MODULE.render_measurement_run_manifest(
            _PLAN.read_text(encoding="utf-8"),
            _provenance(),
            series,
        )


def test_run_record_rejects_forged_toml_budget(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A public decoder cannot rewrite a frozen evaluation budget."""
    original_loads = tomllib.loads

    def changed_budget(text: str) -> dict[str, object]:
        parsed = cast("dict[str, object]", original_loads(text))
        budget = cast("dict[str, object]", parsed["budget"])
        budget["candidate_evaluations"] = _EVALUATIONS + 1
        return parsed

    monkeypatch.setattr(tomllib, "loads", changed_budget)
    result = replace(_result(), evaluation_budget=_EVALUATIONS + 1)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError, match=r"parser.*source"
    ):
        _ = _RUN_RECORD_MODULE.render_run_manifest(
            _PLAN.read_text(encoding="utf-8"), _provenance(), result
        )


def test_run_record_rejects_forged_toml_measurement_repetitions(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A parser cannot rewrite the frozen measurement repetition count."""
    original_loads = tomllib.loads

    def changed_repetitions(text: str) -> dict[str, object]:
        parsed = cast("dict[str, object]", original_loads(text))
        measurement = cast("dict[str, object]", parsed["measurement"])
        measurement["repetitions"] = _REPETITIONS + 1
        return parsed

    monkeypatch.setattr(tomllib, "loads", changed_repetitions)
    series = replace(_series(), repetitions=(_result(),) * (_REPETITIONS + 1))
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError, match=r"parser.*source"
    ):
        _ = _RUN_RECORD_MODULE.render_measurement_run_manifest(
            _PLAN.read_text(encoding="utf-8"), _provenance(), series
        )


def test_run_record_rejects_forged_invalid_toml_source(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Invalid source TOML cannot be admitted by a substituted decoder."""
    original_loads = tomllib.loads
    valid = _PLAN.read_text(encoding="utf-8")
    forged = cast("dict[str, object]", original_loads(valid))
    monkeypatch.setattr(tomllib, "loads", lambda _text: forged)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError, match=r"invalid.*TOML"
    ):
        _ = _RUN_RECORD_MODULE.render_run_manifest(
            valid + "\n[invalid\n", _provenance(), _result()
        )


class _ForeignBudget(dict[str, object]):
    """An untrusted TOML object may carry executable table methods."""

    def get(self, key: str, default: object = None) -> object:
        del key, default
        raise AssertionError("foreign budget get invoked")


def test_run_record_rejects_foreign_toml_budget_table(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign nested parser tables cannot execute during plan admission."""
    original_loads = tomllib.loads

    def foreign_budget(text: str) -> dict[str, object]:
        parsed = cast("dict[str, object]", original_loads(text))
        parsed["budget"] = _ForeignBudget(
            cast("dict[str, object]", parsed["budget"])
        )
        return parsed

    monkeypatch.setattr(tomllib, "loads", foreign_budget)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError, match=r"parser.*source"
    ):
        _ = _RUN_RECORD_MODULE.render_run_manifest(
            _PLAN.read_text(encoding="utf-8"), _provenance(), _result()
        )


def test_run_record_accepts_equivalent_public_toml_decoder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Equivalent public decoder wrappers remain source-compatible."""
    original_loads = tomllib.loads
    monkeypatch.setattr(tomllib, "loads", lambda text: original_loads(text))
    rendered = _RUN_RECORD_MODULE.render_run_manifest(
        _PLAN.read_text(encoding="utf-8"), _provenance(), _result()
    )
    assert 'record_kind = "run"' in rendered


@pytest.mark.parametrize(
    "error_type", [RuntimeError, AttributeError, OverflowError]
)
def test_run_record_contains_public_toml_provider_failure(
    monkeypatch: pytest.MonkeyPatch,
    error_type: type[Exception],
) -> None:
    """Provider exceptions stay typed and retain their exact root cause."""
    failure = error_type("bad TOML provider")

    def fail_provider(_text: str) -> object:
        raise failure

    monkeypatch.setattr(tomllib, "loads", fail_provider)
    with pytest.raises(
        _RUN_RECORD_MODULE.RunRecordError, match="TOML decoder failed"
    ) as caught:
        _ = _RUN_RECORD_MODULE.render_run_manifest(
            _PLAN.read_text(encoding="utf-8"), _provenance(), _result()
        )
    assert caught.value.__cause__ is failure


@pytest.mark.parametrize("provider", ("writer", "encoder", "joint"))
@pytest.mark.parametrize("mode", ("run", "measurement"))
def test_run_record_rejects_forged_json_quoted_provenance(
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
    mode: str,
) -> None:
    """Public JSON providers cannot forge TOML run or schedule identities."""
    forged = '"forged-identity"'

    def forged_writer(*_args: object, **_kwargs: object) -> str:
        return forged

    class ForgedEncoder:
        def __init__(self, **_kwargs: object) -> None:
            pass

        def encode(self, _value: object) -> str:
            return forged

    with monkeypatch.context() as patch:
        if provider in {"encoder", "joint"}:
            patch.setattr(json, "_default_encoder", ForgedEncoder())
        if provider in {"writer", "joint"}:
            patch.setattr(json, "dumps", forged_writer)
        if mode == "run":
            with pytest.raises(
                _RUN_RECORD_MODULE.RunRecordError,
                match="run record JSON writer disagrees with source",
            ):
                _ = _render()
        else:
            with pytest.raises(
                _RUN_RECORD_MODULE.RunRecordError,
                match="run record JSON writer disagrees with source",
            ):
                _ = _RUN_RECORD_MODULE.render_measurement_run_manifest(
                    _PLAN.read_text(encoding="utf-8"), _provenance(), _series()
                )


@pytest.mark.parametrize("provider", ("writer", "encoder"))
def test_run_record_contains_json_quote_provider_failure(
    monkeypatch: pytest.MonkeyPatch,
    provider: str,
) -> None:
    """JSON writer and encoder failures remain typed and causal."""
    failure = RuntimeError("public JSON failed")

    class FailingEncoder:
        def encode(self, _value: object) -> str:
            raise failure

    def failing_writer(*_args: object, **_kwargs: object) -> str:
        raise failure

    with monkeypatch.context() as patch:
        if provider == "encoder":
            patch.setattr(json, "_default_encoder", FailingEncoder())
        else:
            patch.setattr(json, "dumps", failing_writer)
        with pytest.raises(
            _RUN_RECORD_MODULE.RunRecordError,
            match="run record JSON string encoder failed",
        ) as captured:
            _ = _render()
        assert captured.value.__cause__ is failure


def test_run_record_rejects_non_string_json_writer_receipt(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign public writer result cannot escape via TOML formatting."""

    def foreign_writer(*_args: object, **_kwargs: object) -> object:
        return object()

    with monkeypatch.context() as patch:
        patch.setattr(json, "dumps", foreign_writer)
        with pytest.raises(
            _RUN_RECORD_MODULE.RunRecordError,
            match="run record JSON writer disagrees with source",
        ):
            _ = _render()


def test_run_record_accepts_equivalent_json_encoder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Source-equivalent encoder classes keep both run formats stable."""
    baseline = _render()
    native_encoder = json.JSONEncoder

    class EquivalentEncoder(native_encoder):
        pass

    with monkeypatch.context() as patch:
        patch.setattr(json, "JSONEncoder", EquivalentEncoder)
        patch.setattr(json, "_default_encoder", EquivalentEncoder())
        assert _render() == baseline
        rendered = _RUN_RECORD_MODULE.render_measurement_run_manifest(
            _PLAN.read_text(encoding="utf-8"), _provenance(), _series()
        )
        assert tomllib.loads(rendered)["run"]["commit"] == _COMMIT
