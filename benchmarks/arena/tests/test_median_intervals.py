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
#   - Independent finite-sample order-statistic interval regressions.
# - Must-Not:
#   - Treat synthetic, dependent, or unverified trials as real evidence.
# - Allows:
#   - Inputs: deterministic adversarial integers and binomial reference cases.
#   - Outputs: exact endpoint and rational coverage assertions.
#   - Side effects: none.
# - Split-When:
#   - Another interval family gains its own statistical validity contract.
# - Merge-When:
#   - The governing arena test suite owns the same reference checks.
# - Summary:
#   - Verifies exact median intervals independently of the recurrence.
# - Description:
#   - Covers insufficient data, ties, boundaries, huge costs and rank choices.
# - Usage:
#   - `pytest benchmarks/arena/tests/test_median_intervals.py`.
# - Defaults:
#   - No interval implies no inferential claim.
#

"""Independent combinatorial checks of opt-in median uncertainty bounds."""

# ruff: file-ignore[assert]

from __future__ import annotations

from fractions import Fraction
from math import comb
from typing import Never, cast

import pytest

from benchmarks.arena import median_intervals

TARGET = Fraction(19, 20)
TIED_SAMPLE = 7


def _reference(values: list[int]) -> tuple[int, int, Fraction] | None:
    """Compute all candidate tail probabilities independently via comb().

    Returns:
        Tightest symmetric observed ranks meeting the requested coverage.

    """
    size = len(values)
    if size < median_intervals.MIN_SAMPLES:
        return None
    for rank in range(size // 2, 0, -1):
        tail = sum(comb(size, k) for k in range(rank))
        confidence = Fraction((1 << size) - 2 * tail, 1 << size)
        if confidence >= TARGET:
            sorted_values = sorted(values)
            return sorted_values[rank - 1], sorted_values[-rank], confidence
    return None


@pytest.mark.parametrize("sample_count", [0, 1, 2, 3, 4, 5])
def test_fewer_than_six_observations_cannot_prove_95_percent(
    sample_count: int,
) -> None:
    """Even the full observed min-max interval undercovers at n <= 5."""
    assert (
        median_intervals.median_interval_95(list(range(sample_count))) is None
    )


@pytest.mark.parametrize("sample_count", [6, 7, 8, 9, 10, 11, 20, 99, 100])
def test_rank_interval_agrees_with_independent_binomial_reference(
    sample_count: int,
) -> None:
    """Exact binomial coverage and rank choice agree without floats."""
    values = list(range(sample_count))
    expected = _reference(values)
    assert expected is not None
    observed = median_intervals.median_interval_95(values)
    assert observed is not None
    assert (observed["lower"], observed["upper"]) == expected[:2]
    assert Fraction(*observed["coverage"]) == expected[2]
    assert observed["sample_count"] == sample_count
    assert Fraction(*observed["coverage"]) >= TARGET


def test_95_percent_interval_is_not_achievable_for_five_samples() -> None:
    """Reference probability confirms why n=5 cannot publish an interval."""
    size = 5
    assert Fraction((1 << size) - 2, 1 << size) < TARGET
    assert _reference(list(range(size))) is None


def test_six_sample_interval_is_min_max_with_exact_31_over_32() -> None:
    """Prevent one-tail rather than two-tail confidence miscalculation."""
    observed = median_intervals.median_interval_95([1, 2, 3, 4, 5, 6])
    assert observed == {
        "lower": 1,
        "upper": 6,
        "coverage": [31, 32],
        "sample_count": 6,
    }


def test_ten_sample_interval_moves_inside_observed_extremes() -> None:
    """Reject arbitrarily wide intervals once narrower ranks are available."""
    observed = median_intervals.median_interval_95(list(range(10)))
    assert observed == {
        "lower": 1,
        "upper": 8,
        "coverage": [501, 512],
        "sample_count": 10,
    }


def test_tied_measurements_do_not_invent_uncertainty() -> None:
    """An atomic observed distribution can have identical endpoints."""
    observed = median_intervals.median_interval_95([TIED_SAMPLE] * 10)
    assert observed is not None
    assert observed["lower"] == observed["upper"] == TIED_SAMPLE
    assert Fraction(*observed["coverage"]) >= TARGET


def test_signed_large_sample_costs_remain_exact_and_order_invariant() -> None:
    """Paired differences can be negative and arbitrarily wider than f64."""
    huge = 2**90
    values = [huge + k for k in range(10)]
    values[0] = -huge
    expected = median_intervals.median_interval_95(values)
    assert expected is not None
    assert expected["lower"] == huge + 1
    assert expected["upper"] == huge + 8
    values.reverse()
    assert median_intervals.median_interval_95(values) == expected


def test_bounded_maximum_and_one_above_limit() -> None:
    """Huge repetitions do not force unbounded binomial arithmetic."""
    within = list(range(median_intervals.MAX_SAMPLES))
    observed = median_intervals.median_interval_95(within)
    assert observed is not None
    assert Fraction(*observed["coverage"]) >= TARGET
    within.append(median_intervals.MAX_SAMPLES)
    assert median_intervals.median_interval_95(within) is None


@pytest.mark.parametrize("sample_count", [256, 1024, 4096])
def test_large_median_rank_has_exact_independent_95_percent_boundary(
    sample_count: int,
) -> None:
    """Independently verify coverage and the first failing adjacent rank."""
    observed = median_intervals.median_interval_95(list(range(sample_count)))
    assert observed is not None
    rank = observed["lower"] + 1
    assert 0 < rank < sample_count // 2
    assert observed["upper"] == sample_count - rank
    assert observed["sample_count"] == sample_count

    # Independently compute exact binomial coefficients with math.comb, not
    # the production recurrence. The next inward rank must already under-cover.
    denominator = 1 << sample_count
    tail = sum(comb(sample_count, j) for j in range(rank))
    coverage = Fraction(denominator - 2 * tail, denominator)
    next_tail = tail + comb(sample_count, rank)
    next_coverage = Fraction(denominator - 2 * next_tail, denominator)
    assert Fraction(*observed["coverage"]) == coverage
    assert coverage >= TARGET
    assert next_coverage < TARGET


@pytest.mark.parametrize(
    "invalid",
    [True, 6.0, float("nan"), float("inf"), "6", None, Fraction(6)],
)
def test_noninteger_costs_never_produce_inferential_interval(
    invalid: object,
) -> None:
    """Malformed reported costs cannot become numeric median evidence."""
    values = cast("list[int]", [1, 2, 3, 4, 5, invalid])
    assert median_intervals.median_interval_95(values) is None


def test_median_interval_rejects_non_list_collection() -> None:
    """A malformed direct call cannot leak untyped collection errors."""
    values = cast("list[int]", (1, 2, 3, 4, 5, 6))
    assert median_intervals.median_interval_95(values) is None


@pytest.mark.parametrize("substituted", [Fraction(1, 2), Fraction(99, 100)])
def test_median_source_policy_ignores_mutable_confidence_alias(
    monkeypatch: pytest.MonkeyPatch, substituted: Fraction
) -> None:
    """A renamed confidence target cannot publish a non-95% rank interval."""
    expected = median_intervals.median_interval_95(list(range(10)))
    assert expected is not None
    monkeypatch.setattr(median_intervals, "REQUESTED_CONFIDENCE", substituted)
    assert median_intervals.median_interval_95(list(range(10))) == expected


def test_median_source_policy_preserves_finite_sample_ceiling(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Changing a public alias cannot grant inference past the source cap."""
    monkeypatch.setattr(median_intervals, "MAX_SAMPLES", 10000)
    assert median_intervals.median_interval_95(list(range(4097))) is None


@pytest.mark.parametrize("provider", ["fraction", "report"])
def test_median_interval_ignores_substituted_inference_providers(
    monkeypatch: pytest.MonkeyPatch, provider: str
) -> None:
    """Confidence coverage cannot change through mutable output providers."""
    expected = median_intervals.median_interval_95(list(range(10)))
    assert expected is not None
    with monkeypatch.context() as patched:
        if provider == "fraction":
            patched.setattr(
                median_intervals, "Fraction", lambda *args: Fraction(0)
            )
        else:
            patched.setattr(
                median_intervals,
                "MedianInterval",
                lambda **record: {**record, "coverage": [0, 1]},
            )
        assert median_intervals.median_interval_95(list(range(10))) == expected


def test_median_interval_rejects_forged_sample_count_provider(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A substituted length cannot turn five samples into ten observations."""
    values = list(range(5))
    monkeypatch.setattr(
        median_intervals, "len", lambda *_args: 10, raising=False
    )
    assert median_intervals.median_interval_95(values) is None


def test_median_interval_rejects_forged_integer_sample_validator(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A substituted predicate cannot admit boolean costs as integer trials."""
    values = cast("list[int]", [1, 2, 3, 4, 5, True])
    monkeypatch.setattr(
        median_intervals, "any", lambda *_args: False, raising=False
    )
    assert median_intervals.median_interval_95(values) is None


def test_median_interval_ignores_forged_order_statistics_provider(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Source costs, not a substituted sort, determine reported endpoints."""
    values = list(range(10))
    expected = median_intervals.median_interval_95(values)
    assert expected is not None
    monkeypatch.setattr(
        median_intervals, "sorted", lambda *_args: [99] * 10, raising=False
    )
    assert median_intervals.median_interval_95(values) == expected


def test_median_rejects_boolean_cost_under_replaced_type(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged integer type receipt cannot turn True into a cost sample."""
    samples = cast("list[int]", [0, 1, 2, 3, 4, True])
    native_type = type
    monkeypatch.setattr(
        median_intervals,
        "type",
        lambda value: int if value is True else native_type(value),
        raising=False,
    )
    assert median_intervals.median_interval_95(samples) is None


def test_median_rejects_tuple_under_replaced_type(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign collection must not obtain the native list admission receipt."""
    samples = cast("list[int]", tuple(range(10)))
    native_type = type
    monkeypatch.setattr(
        median_intervals,
        "type",
        lambda value: list if value is samples else native_type(value),
        raising=False,
    )
    assert median_intervals.median_interval_95(samples) is None


def test_median_rank_rejects_replaced_binomial_iteration(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rank and exact coverage must not depend on a module-level range alias."""
    samples = list(range(20))
    expected = median_intervals.median_interval_95(samples)
    assert expected is not None
    monkeypatch.setattr(
        median_intervals, "range", lambda size: [0] * size, raising=False
    )
    assert median_intervals.median_interval_95(samples) == expected


@pytest.mark.parametrize("provider", ["type", "list", "int", "range"])
def test_median_native_admission_operations_are_source_bound(
    monkeypatch: pytest.MonkeyPatch, provider: str
) -> None:
    """Public builtin aliases cannot alter ordinary interval computation."""
    samples = list(range(10))
    expected = median_intervals.median_interval_95(samples)
    assert expected is not None

    def forbidden(*_args: object, **_kwargs: object) -> Never:
        pytest.fail(f"public {provider} called instead of source native")

    monkeypatch.setattr(median_intervals, provider, forbidden, raising=False)
    assert median_intervals.median_interval_95(samples) == expected
