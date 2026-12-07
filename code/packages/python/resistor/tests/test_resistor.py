from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from coding_adventures_resistor import (
    Resistor,
    parallel_equivalent,
    series_equivalent,
    voltage_divider,
)


class TestConstruction:
    def test_stores_nominal_properties(self) -> None:
        resistor = Resistor(
            1_000.0, tolerance=0.01, tempco_ppm_per_c=100.0, power_rating_watts=0.25
        )

        assert resistor.resistance_ohms == 1_000.0
        assert resistor.tolerance == 0.01
        assert resistor.tempco_ppm_per_c == 100.0
        assert resistor.power_rating_watts == 0.25

    def test_rejects_zero_resistance(self) -> None:
        with _raises(ValueError, match="Resistance must be > 0 ohms"):
            Resistor(0.0)

    def test_rejects_negative_tolerance(self) -> None:
        with _raises(ValueError, match="Tolerance must be >= 0"):
            Resistor(100.0, tolerance=-0.01)

    def test_rejects_non_positive_power_rating(self) -> None:
        with _raises(ValueError, match="Power rating must be > 0 watts"):
            Resistor(100.0, power_rating_watts=0.0)


class TestOhmsLaw:
    def test_conductance_is_inverse_of_resistance(self) -> None:
        resistor = Resistor(200.0)
        assert resistor.conductance() == _approx(0.005, abs=1e-12)

    def test_current_for_voltage(self) -> None:
        resistor = Resistor(1_000.0)
        assert resistor.current_for_voltage(5.0) == _approx(0.005, abs=1e-12)

    def test_voltage_for_current(self) -> None:
        resistor = Resistor(1_000.0)
        assert resistor.voltage_for_current(0.005) == _approx(5.0, abs=1e-12)

    def test_negative_voltage_produces_negative_current(self) -> None:
        resistor = Resistor(100.0)
        assert resistor.current_for_voltage(-2.0) == _approx(-0.02, abs=1e-12)


class TestPowerAndEnergy:
    def test_power_formulas_agree(self) -> None:
        resistor = Resistor(1_000.0)
        by_voltage = resistor.power_for_voltage(5.0)
        by_current = resistor.power_for_current(0.005)
        assert by_voltage == _approx(0.025, abs=1e-12)
        assert by_current == _approx(0.025, abs=1e-12)

    def test_energy_for_voltage(self) -> None:
        resistor = Resistor(100.0)
        assert resistor.energy_for_voltage(10.0, 2.0) == _approx(2.0, abs=1e-12)

    def test_energy_rejects_negative_duration(self) -> None:
        resistor = Resistor(100.0)
        with _raises(ValueError, match="Duration must be >= 0 seconds"):
            resistor.energy_for_current(0.1, -1.0)

    def test_power_rating_check_for_voltage(self) -> None:
        resistor = Resistor(100.0, power_rating_watts=0.25)
        assert resistor.is_within_power_rating_for_voltage(5.0)
        assert not resistor.is_within_power_rating_for_voltage(10.0)


class TestToleranceAndTemperature:
    def test_tolerance_bounds(self) -> None:
        resistor = Resistor(10_000.0, tolerance=0.01)
        assert resistor.min_resistance() == _approx(9_900.0, abs=1e-12)
        assert resistor.max_resistance() == _approx(10_100.0, abs=1e-12)

    def test_temperature_adjustment(self) -> None:
        resistor = Resistor(1_000.0, tempco_ppm_per_c=100.0)
        assert resistor.resistance_at_temperature(75.0) == _approx(
            1_005.0, abs=1e-12
        )

    def test_temperature_adjustment_below_reference(self) -> None:
        resistor = Resistor(1_000.0, tempco_ppm_per_c=100.0)
        assert resistor.resistance_at_temperature(-25.0) == _approx(
            995.0, abs=1e-12
        )


class TestNetworkHelpers:
    def test_series_equivalent(self) -> None:
        resistors = [Resistor(100.0), Resistor(200.0), Resistor(300.0)]
        assert series_equivalent(resistors) == _approx(600.0, abs=1e-12)

    def test_parallel_equivalent(self) -> None:
        resistors = [Resistor(1_000.0), Resistor(1_000.0)]
        assert parallel_equivalent(resistors) == _approx(500.0, abs=1e-12)

    def test_empty_series_rejected(self) -> None:
        with _raises(ValueError, match="At least one resistor is required"):
            series_equivalent([])

    def test_voltage_divider(self) -> None:
        top = Resistor(1_000.0)
        bottom = Resistor(1_000.0)
        assert voltage_divider(5.0, top, bottom) == _approx(2.5, abs=1e-12)


class _Approx:
    """Minimal float tolerance matcher replacing ``pytest.approx``."""

    def __init__(self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12) -> None:
        self._expected = expected
        self._rel = rel
        self._abs = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)) or isinstance(other, bool):
            return False
        tol = max(self._rel * abs(self._expected), self._abs)
        return abs(float(other) - self._expected) <= tol


def _approx(expected: float, rel: float = 1e-6, abs: float = 1e-12) -> _Approx:  # noqa: A002
    """Return a tolerance matcher for floating-point equality."""
    return _Approx(expected, rel=rel, abs_tol=abs)


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all coding-adventures-resistor tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if method_name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, m: str = method_name) -> None:
                        getattr(cls(), m)()

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
