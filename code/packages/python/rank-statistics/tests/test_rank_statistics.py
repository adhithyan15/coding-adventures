import itertools
import json
import random
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from math import nextafter
from pathlib import Path
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from rank_statistics import median, median_interval

FIXTURE_PATH = Path(__file__).with_name("microbenchmark-pairs-v1.json")
if not FIXTURE_PATH.is_file():
    FIXTURE_PATH = (
        Path(__file__).resolve().parents[4]
        / "specs/fixtures/microbenchmark-pairs-v1.json"
    )
FIXTURE = json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))


class _Approx:
    """Minimal float/sequence tolerance matcher replacing ``pytest.approx``."""

    def __init__(
        self, expected: Any, rel: float = 1e-6, abs_tol: float = 1e-12
    ) -> None:
        self._expected = expected
        self._rel = rel
        self._abs = abs_tol

    def _close(self, actual: float | int, expected: float | int) -> bool:
        tol = max(self._rel * abs(expected), self._abs)
        return abs(float(actual) - float(expected)) <= tol

    def __eq__(self, other: object) -> bool:
        if isinstance(self._expected, (list, tuple)):
            if not isinstance(other, (list, tuple)) or len(other) != len(
                self._expected
            ):
                return False
            return all(
                isinstance(a, (int, float))
                and not isinstance(a, bool)
                and self._close(a, e)
                for a, e in zip(other, self._expected, strict=True)
            )
        if not isinstance(other, (int, float)) or isinstance(other, bool):
            return False
        return self._close(other, self._expected)


def _approx(expected: Any, rel: float = 1e-6, abs_tol: float = 1e-12) -> _Approx:
    return _Approx(expected, rel=rel, abs_tol=abs_tol)


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def oracle_rank(n, confidence):
    """Enumerate all fair-coin outcomes rather than using binomial coefficients."""
    valid = []
    for rank in range(1, n // 2 + 2):
        tail = sum(
            sum(outcome) <= 2 * (rank - 1) - n
            for outcome in itertools.product((-1, 1), repeat=n)
        )
        if 200 * tail <= (100 - confidence) * (1 << n):
            valid.append(rank)
    return max(valid, default=0)


def verdict(interval, factor):
    if interval is None:
        return "inconclusive"
    low, high = interval
    if high < 1 / factor:
        return "faster"
    if low > factor:
        return "slower"
    if low >= 1 / factor and high <= factor:
        return "equivalent"
    return "inconclusive"


def test_median_even_odd_and_nonmutation():
    values = [4.0, 1.0, 3.0, 2.0]
    assert median(values) == 2.5
    assert values == [4.0, 1.0, 3.0, 2.0]
    assert median([9, 2, 5]) == 5.0


def test_midpoint_handles_float_extremes_and_subnormals():
    smallest = nextafter(0.0, 1.0)
    largest = 1.7976931348623157e308
    assert median([-largest, largest]) == 0.0
    assert median([largest, largest]) == largest
    assert median([smallest, smallest]) == smallest
    assert median([smallest, 2 * smallest]) == 2 * smallest


def _check_median_rejects_empty_nonfinite_or_non_numeric_values(values):
    with _raises(ValueError):
        median(values)


def _check_interval_rejects_invalid_confidence(confidence):
    with _raises(ValueError, match="confidence"):
        median_interval([1, 2], confidence)


def test_interval_rejects_empty_and_nonfinite_inputs():
    with _raises(ValueError, match="empty"):
        median_interval([], 95)
    with _raises(ValueError, match="finite"):
        median_interval([1, float("nan")], 95)


def _check_small_sample_cutoffs_match_independent_coin_oracle(confidence):
    for n in range(1, 13):
        rank = oracle_rank(n, confidence)
        got = median_interval(list(range(n)), confidence)
        assert got == (rank - 1, n - rank) if rank else got is None


def test_three_observation_75_76_percent_boundary():
    assert median_interval([1, 2, 3], 75) == (1.0, 3.0)
    assert median_interval([1, 2, 3], 76) is None


def test_ties_permutations_and_endpoints_are_observations():
    values = [1, 1, 2, 2, 2, 9, 9, 10, 10]
    expected = median_interval(values, 75)
    assert expected == (2.0, 9.0)
    assert median_interval(list(reversed(values)), 75) == expected
    assert expected[0] in values and expected[1] in values


def test_seeded_property_fuzz():
    rng = random.Random(75123)
    for _ in range(500):
        values = [rng.randint(-8, 8) for _ in range(rng.randint(1, 18))]
        before = list(values)
        confidence = rng.randint(1, 99)
        interval = median_interval(values, confidence)
        assert values == before
        if len(values) <= 12:
            rank = oracle_rank(len(values), confidence)
            if rank:
                expected = (sorted(values)[rank - 1], sorted(values)[-rank])
                assert interval == expected
            else:
                assert interval is None
        elif interval is not None:
            ordered = sorted(values)
            assert interval[0] in values and interval[1] in values
            assert interval[0] <= interval[1]
            assert ordered[0] <= interval[0] <= interval[1] <= ordered[-1]


def _check_portable_fixture_replay_and_consumer_verdict(case):
    ratios = [candidate / case["baseline_ns"] for candidate in case["candidate_ns"]]
    estimate = median(ratios)
    interval = median_interval(ratios, FIXTURE["confidence_percent"])
    assert estimate == _approx(case["ratio"])
    if case["interval"] is None:
        assert interval is None
    else:
        assert interval == _approx(case["interval"])
    assert verdict(interval, FIXTURE["minimum_factor"]) == case["verdict"]


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all rank-statistics tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))

    invalid_median_cases = [
        ("empty", []),
        ("nan", [float("nan")]),
        ("pos_inf", [float("inf")]),
        ("neg_inf", [-float("inf")]),
        ("huge_int", [10**10000]),
        ("bool", [True]),
    ]
    for label, values in invalid_median_cases:
        suite.add(
            f"test_median_rejects_empty_nonfinite_or_non_numeric_values.{label}",
            _wrap(
                lambda v=values: (
                    _check_median_rejects_empty_nonfinite_or_non_numeric_values(v)
                )
            ),
        )

    for conf in [0, 100, -1, 75.0, True]:
        suite.add(
            f"test_interval_rejects_invalid_confidence.{conf}",
            _wrap(lambda c=conf: _check_interval_rejects_invalid_confidence(c)),
        )

    for conf in [50, 75, 90, 95, 99]:
        suite.add(
            f"test_small_sample_cutoffs_match_independent_coin_oracle.{conf}",
            _wrap(
                lambda c=conf: (
                    _check_small_sample_cutoffs_match_independent_coin_oracle(c)
                )
            ),
        )

    for case in FIXTURE["cases"]:
        safe_name = re.sub(r"[^A-Za-z0-9._/-]+", "_", case["name"])
        suite.add(
            f"test_portable_fixture_replay_and_consumer_verdict.{safe_name}",
            _wrap(
                lambda item=case: _check_portable_fixture_replay_and_consumer_verdict(
                    item
                )
            ),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
