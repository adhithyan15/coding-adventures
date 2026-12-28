"""Bounded negative controls and property checks for the public task surface."""

from __future__ import annotations

import unittest
from dataclasses import replace

from coding_adventures_test_bootstrap import for_all, gen_int

from sensor_gap_task import (
    DropoutEvent,
    GeneratorConfig,
    HeatPulse,
    SensorRow,
    generate_fixture,
    mask_gap,
    parse_fixture_csv,
    split_chronologically,
    split_synthetic_fixtures,
    task_manifest,
)
from sensor_gap_task.core import _pulse_schedule

HEADER = ",".join(task_manifest().header)


def _config(
    series_id: str = "negative-control",
    seed: int = 0,
    rows: int = 300,
    *,
    offsets: tuple[int, ...] = (0,) * 9,
    pulse_events: tuple[HeatPulse, ...] = (),
    dropouts: tuple[DropoutEvent, ...] = (),
    noise: int = 0,
    outage: int | None = None,
) -> GeneratorConfig:
    return GeneratorConfig(
        series_id,
        seed,
        rows,
        offsets,
        (0,) * 9,
        pulse_events,
        noise,
        dropouts,
        outage,
    )


def _rows(series_id: str, count: int = 300) -> tuple[SensorRow, ...]:
    return tuple(
        SensorRow(
            series_id,
            step,
            (20.0, 20.1, 20.2, 20.3, 20.4, 20.5, 20.6, 20.7, 20.8),
            (50.0, 50.1, 50.2, 50.3, 50.4, 50.5, 50.6, 50.7, 50.8),
        )
        for step in range(count)
    )


class PropertyAndNegativeControls(unittest.TestCase):
    """Exercise input caps, canonical manifests and split-bound properties."""

    def test_pbt_checks_every_valid_start_inside_purged_train_range(self) -> None:
        manifest = task_manifest()
        rows = _rows("property-series")
        assignment = split_chronologically(rows, manifest)[0]

        def valid_gap(start: int) -> bool:
            example = mask_gap(rows, start, 3, manifest, assignment)
            return (
                len(example.features) == 3
                and example.features[0].elapsed_steps == 1
                and example.features[-1].elapsed_steps == 3
            )

        result = for_all(valid_gap, gen_int(36, 177), count=64, seed=23777)
        self.assertTrue(result.passed)
        self.assertEqual(result.cases_run, 64)

    def test_generated_channel_cell_bound_is_derived_from_public_caps(self) -> None:
        limits = dict(task_manifest().limits)
        self.assertEqual(limits["max_generated_channel_cells"], 200_000)
        self.assertLessEqual(5 * 2_000 * 18, limits["max_generated_channel_cells"])
        self.assertLessEqual(10_000 * 18, limits["max_generated_channel_cells"])

    def test_property_runner_negative_control_exposes_bad_boundary(self) -> None:
        manifest = task_manifest()
        rows = _rows("property-boundary")
        assignment = split_chronologically(rows, manifest)[0]
        result = for_all(
            lambda start: _mask_is_valid(rows, start, manifest, assignment),
            gen_int(35, 35),
            count=1,
            seed=9,
        )
        self.assertFalse(result.passed)
        self.assertEqual(result.counterexample, (35,))

    def test_forged_manifest_cannot_widen_features_or_limits(self) -> None:
        canonical = task_manifest()
        wider_features = replace(
            canonical, feature_names=canonical.feature_names + ("T6",)
        )
        wider_limits = replace(
            canonical,
            limits=tuple(
                (name, value + 1) if name == "max_rows" else (name, value)
                for name, value in canonical.limits
            ),
        )
        for forged in (wider_features, wider_limits):
            with self.assertRaises(ValueError):
                parse_fixture_csv(HEADER + "\n", forged)
            with self.assertRaises(ValueError):
                split_chronologically(_rows("forged-profile"), forged)

    def test_bad_generator_fields_fail_before_generation(self) -> None:
        with self.assertRaises(ValueError):
            _config(seed=1 << 64)
        with self.assertRaises(ValueError):
            GeneratorConfig("bad id", 0, 10, (0,) * 9, (0,) * 9, (), 0, (), None)
        with self.assertRaises(ValueError):
            _config(rows=2_001)
        with self.assertRaises(ValueError):
            _config(offsets=(5_001,) + (0,) * 8)
        with self.assertRaises(ValueError):
            _config(noise=1_001)
        with self.assertRaises(ValueError):
            _config(outage=60_001)
        with self.assertRaises(ValueError):
            _config(offsets=[0] * 9)  # type: ignore[arg-type]

    def test_event_records_and_expansion_have_separate_bounds(self) -> None:
        pulse = HeatPulse(0, 0, 36, 100)
        with self.assertRaises(ValueError):
            _config(pulse_events=(pulse,) * 100_001)

        class IterationBomb(tuple):
            def __iter__(self) -> object:
                raise AssertionError("oversized tuple must fail before iteration")

        oversized_tuple = tuple.__new__(IterationBomb, (pulse,) * 100_001)
        with self.assertRaises(ValueError):
            GeneratorConfig(
                "oversized-events",
                0,
                10,
                (0,) * 9,
                (0,) * 9,
                oversized_tuple,
                0,
                (),
                None,
            )
        expanded_overflow = _config(pulse_events=(pulse,) * 2_778)
        with self.assertRaises(ValueError):
            generate_fixture(expanded_overflow)
        with self.assertRaises(ValueError):
            HeatPulse(9, 0, 1, 0)
        with self.assertRaises(ValueError):
            DropoutEvent("T0", 0, 1)
        with self.assertRaises(ValueError):
            DropoutEvent("T1", 0, 37)
        with self.assertRaises(ValueError):
            HeatPulse(0, 1 << 80, 1, 0)
        with self.assertRaises(ValueError):
            DropoutEvent("T1", 2_000, 1)
        self.assertEqual(HeatPulse(0, 1_999, 36, 0).start_step, 1_999)

    def test_event_scatter_applies_each_bounded_step_once(self) -> None:
        events = (HeatPulse(3, 0, 1, 7),) * 100_000
        schedule, applications = _pulse_schedule(events, 1)
        self.assertEqual(applications, 100_000)
        self.assertEqual(schedule[3][0], 700_000)
        self.assertEqual(sum(map(sum, schedule)), 700_000)

    def test_overlapping_pulses_sum_and_out_of_domain_aggregate_is_rejected(
        self,
    ) -> None:
        fixture = generate_fixture(
            _config(
                rows=2,
                pulse_events=(
                    HeatPulse(0, 0, 1, 2_000),
                    HeatPulse(0, 0, 1, -500),
                    HeatPulse(1, 0, 1, -1_000),
                ),
            )
        )
        self.assertEqual(fixture.truth_rows[0].temperatures_c[0], 21.5)
        self.assertEqual(fixture.truth_rows[0].temperatures_c[1], 19.0)
        too_hot = _config(
            rows=1,
            pulse_events=(HeatPulse(3, 0, 1, 10_000),) * 5,
        )
        with self.assertRaises(ValueError):
            generate_fixture(too_hot)

    def test_synthetic_split_enforces_combined_expanded_event_budget(self) -> None:
        manifest = task_manifest()
        pulses = (HeatPulse(0, 200, 36, 0),) * 2_777
        fixtures = tuple(
            generate_fixture(
                _config(
                    f"budget-{index}",
                    index,
                    40,
                    offsets=(index,) * 9,
                    pulse_events=pulses,
                )
            )
            for index in range(5)
        )
        with self.assertRaises(ValueError):
            split_synthetic_fixtures(fixtures, manifest)

    def test_dropout_and_temperature_outage_are_separate_observed_controls(
        self,
    ) -> None:
        pulse = HeatPulse(3, 1, 1, 2_000)
        fixture = generate_fixture(
            _config(
                rows=3,
                pulse_events=(pulse,),
                dropouts=(DropoutEvent("T1", 0, 1), DropoutEvent("RH_2", 0, 1)),
                outage=21_000,
            )
        )
        self.assertIsNone(fixture.rows[0].temperatures_c[0])
        self.assertIsNone(fixture.rows[0].humidities_percent[1])
        self.assertIsNotNone(fixture.rows[0].temperatures_c[3])
        self.assertIsNone(fixture.rows[1].temperatures_c[3])
        self.assertIsNone(fixture.rows[1].humidities_percent[3])
        self.assertIsNotNone(fixture.truth_rows[1].temperatures_c[3])
        self.assertIn((1, "RH_4"), fixture.missingness)

    def test_fixture_replay_and_content_identity_are_stable(self) -> None:
        config = _config(seed=77, rows=30, noise=10)
        first = generate_fixture(config)
        second = generate_fixture(config)
        self.assertEqual(first, second)
        self.assertEqual(first.source_id, second.source_id)
        self.assertIsNot(first.rows, second.rows)
        self.assertIsNot(first.truth_rows, second.truth_rows)

    def test_synthetic_split_rejects_duplicate_seeds_and_forged_source(self) -> None:
        fixtures = tuple(
            generate_fixture(
                _config(f"split-{index}", 50 + index, 40, offsets=(index,) * 9)
            )
            for index in range(5)
        )
        duplicate_seed = list(fixtures)
        duplicate_seed[-1] = generate_fixture(
            _config("split-z", 50, 40, offsets=(9,) * 9)
        )
        with self.assertRaises(ValueError):
            split_synthetic_fixtures(tuple(duplicate_seed), task_manifest())
        forged = replace(fixtures[0], source_id="synthetic-v1:sha256:" + "0" * 64)
        with self.assertRaises(ValueError):
            split_synthetic_fixtures((forged, *fixtures[1:]), task_manifest())

    def test_csv_rejects_byte_row_identity_step_numeric_and_range_violations(
        self,
    ) -> None:
        manifest = task_manifest()
        valid_values = ["20"] * 9 + ["50"] * 9
        good = HEADER + "\nvalid-id,0," + ",".join(valid_values)
        self.assertEqual(parse_fixture_csv(good, manifest)[0].step, 0)
        for bad in (
            HEADER + "\ninvalid id,0," + ",".join(valid_values),
            HEADER + "\nvalid-id,-1," + ",".join(valid_values),
            HEADER + "\nvalid-id,0," + ",".join(["NaN"] + valid_values[1:]),
            HEADER + "\nvalid-id,0," + ",".join(["60.01"] + valid_values[1:]),
            HEADER + "\nvalid-id,0," + ",".join(["n/a"] + valid_values[1:]),
        ):
            with self.assertRaises(ValueError):
                parse_fixture_csv(bad, manifest)
        with self.assertRaises(ValueError):
            parse_fixture_csv(good + "\n" * 10_001, manifest)
        with self.assertRaises(ValueError):
            parse_fixture_csv("x" * 2_097_153, manifest)

    def test_public_row_constructor_rejects_mutable_and_invalid_values(self) -> None:
        with self.assertRaises(ValueError):
            SensorRow("row-test", 0, (20.0,) * 8, (50.0,) * 9)
        with self.assertRaises(TypeError):
            SensorRow("row-test", 0, [20.0] * 9, (50.0,) * 9)  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            SensorRow("row-test", 0, (float("nan"),) + (20.0,) * 8, (50.0,) * 9)
        with self.assertRaises(ValueError):
            SensorRow("row-test", -1, (20.0,) * 9, (50.0,) * 9)


def _mask_is_valid(
    rows: tuple[SensorRow, ...],
    start: int,
    manifest: object,
    assignment: object,
) -> bool:
    try:
        mask_gap(rows, start, 3, manifest, assignment)  # type: ignore[arg-type]
    except ValueError:
        return False
    return True


if __name__ == "__main__":
    unittest.main()
