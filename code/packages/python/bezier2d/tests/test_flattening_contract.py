"""Dynamic conformance tests for the G2D02 safe-flattening fixture."""

from __future__ import annotations

import json
import math
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

from bezier2d import CubicBezier, QuadraticBezier
from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from point2d import Point

FIXTURE_PATH = (
    Path(__file__).resolve().parents[4]
    / "specs"
    / "fixtures"
    / "bezier2d-flattening-v1"
    / "cases.json"
)
FIXTURE = json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))
CASES = FIXTURE["cases"]


@contextmanager
def _raises(exc_type: type[BaseException], *, match: str | None = None) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        return
    raise AssertionError(f"expected {exc_type.__name__} to be raised")


def test_fixture_metadata_matches_implementation_limits() -> None:
    assert FIXTURE["version"] == 1
    assert FIXTURE["max_depth"] == 32
    assert FIXTURE["max_subdivisions"] == 65_535


def _curve(case: dict[str, Any]) -> QuadraticBezier | CubicBezier:
    points = [Point(*coordinates) for coordinates in case["control_points"]]
    if case["degree"] == 2:
        return QuadraticBezier(*points)
    return CubicBezier(*points)


def check_neutral_flattening_case(case: dict[str, Any]) -> None:
    curve = _curve(case)
    disposition = case["expected_disposition"]
    if disposition == "invalid-tolerance":
        with _raises(ValueError, match="tolerance"):
            curve.to_polyline(case["tolerance"])
        return
    if case.get("expected_termination") == "budget-error":
        with _raises(RuntimeError, match="budget"):
            curve.to_polyline(case["tolerance"])
        return

    points = curve.to_polyline(case["tolerance"])
    assert points[0] == curve.p0
    assert points[-1] == (curve.p2 if case["degree"] == 2 else curve.p3)
    assert all(math.isfinite(point.x) and math.isfinite(point.y) for point in points)
    assert len(points) == 2 if disposition == "chord" else len(points) > 2


def check_tolerance_must_be_finite_and_positive(tolerance: float) -> None:
    curve = QuadraticBezier(Point(0, 0), Point(0.5, 0), Point(1, 0))
    with _raises(ValueError, match="tolerance"):
        curve.to_polyline(tolerance)


def check_control_points_must_be_finite(coordinate: float) -> None:
    curve = CubicBezier(Point(0, 0), Point(coordinate, 1), Point(0, -1), Point(0, 0))
    with _raises(ValueError, match="control"):
        curve.to_polyline(0.1)


def test_nonfinite_derived_geometry_fails_without_a_result() -> None:
    curve = QuadraticBezier(Point(1e308, 0), Point(0, 1), Point(-1e308, 0))
    result = None
    with _raises(RuntimeError, match="finite"):
        result = curve.to_polyline(0.1)
    assert result is None


def test_subnormal_geometry_cannot_underflow_into_a_chord() -> None:
    curve = QuadraticBezier(Point(0, 0), Point(0, 1e-200), Point(1e-200, 0))
    with _raises(RuntimeError, match="budget"):
        curve.to_polyline(5e-324)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def _slug_float(value: float) -> str:
    return repr(value).replace("-", "neg").replace("+", "pos")


def register(suite: Suite) -> None:
    """Register all G2D02 flattening contract tests on ``suite``."""
    suite.add(
        "flattening/test_fixture_metadata_matches_implementation_limits",
        _wrap(test_fixture_metadata_matches_implementation_limits),
    )
    for case in CASES:

        def _case_fn(c: dict[str, Any] = case) -> None:
            check_neutral_flattening_case(c)

        suite.add(f"flattening/case/{case['id']}", _wrap(_case_fn))

    for idx, tol in enumerate((0.0, -1.0, math.inf, -math.inf, math.nan)):

        def _tol_fn(t: float = tol) -> None:
            check_tolerance_must_be_finite_and_positive(t)

        suite.add(f"flattening/tolerance-{idx}-{_slug_float(tol)}", _wrap(_tol_fn))

    for idx, coord in enumerate((math.inf, -math.inf, math.nan)):

        def _coord_fn(v: float = coord) -> None:
            check_control_points_must_be_finite(v)

        suite.add(f"flattening/coordinate-{idx}-{_slug_float(coord)}", _wrap(_coord_fn))

    suite.add(
        "flattening/test_nonfinite_derived_geometry_fails_without_a_result",
        _wrap(test_nonfinite_derived_geometry_fails_without_a_result),
    )
    suite.add(
        "flattening/test_subnormal_geometry_cannot_underflow_into_a_chord",
        _wrap(test_subnormal_geometry_cannot_underflow_into_a_chord),
    )


if __name__ == "__main__":
    s = Suite()
    register(s)
    raise SystemExit(run_main(s))
