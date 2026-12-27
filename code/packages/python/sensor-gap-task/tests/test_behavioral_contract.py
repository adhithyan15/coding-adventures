"""Behavioral regressions guarded so missing APIs fail as explicit REDs."""

from __future__ import annotations

import unittest
from collections.abc import Callable

from test_reference_oracles import _next_temperatures

import sensor_gap_task

FEATURE_NAMES = (
    "T1",
    "T2",
    "T3",
    "T5",
    "T7",
    "T8",
    "T9",
    "RH_1",
    "RH_2",
    "RH_3",
    "RH_5",
    "RH_7",
    "RH_8",
    "RH_9",
)
CSV_HEADER = (
    "series_id,step,T1,T2,T3,T4,T5,T6,T7,T8,T9,"
    "RH_1,RH_2,RH_3,RH_4,RH_5,RH_6,RH_7,RH_8,RH_9"
)


def _room_row(
    series_id: str,
    step: int,
    *,
    t4: float | None = 20.0,
    rh4: float | None = 50.0,
    neighbor_delta: float = 0.0,
) -> object:
    row_type = getattr(sensor_gap_task, "SensorRow", None)
    if not isinstance(row_type, type):
        raise AssertionError("SensorRow public record is missing")
    temperatures = tuple(20.0 + neighbor_delta + index / 10 for index in range(9))
    humidities = tuple(50.0 + index / 10 for index in range(9))
    temperatures = temperatures[:3] + (t4,) + temperatures[4:]
    humidities = humidities[:3] + (rh4,) + humidities[4:]
    return row_type(series_id, step, temperatures, humidities)


class BehavioralContractRegression(unittest.TestCase):
    """Check actual public operations against manual values and mutations."""

    def _callable(self, name: str) -> Callable[..., object]:
        value = getattr(sensor_gap_task, name, None)
        self.assertTrue(callable(value), f"missing public API: {name}")
        return value

    def _record_type(self, name: str) -> type[object]:
        value = getattr(sensor_gap_task, name, None)
        self.assertTrue(isinstance(value, type), f"missing public record: {name}")
        return value

    def _split_for(self, rows: tuple[object, ...], manifest: object) -> object:
        return self._callable("split_chronologically")(rows, manifest)[0]

    def _mask(
        self,
        rows: tuple[object, ...],
        start: int,
        steps: int,
        manifest: object,
        *,
        split: object | None = None,
        truth_rows: tuple[object, ...] | None = None,
    ) -> object:
        assignment = split if split is not None else self._split_for(rows, manifest)
        return self._callable("mask_gap")(
            rows, start, steps, manifest, assignment, truth_rows=truth_rows
        )

    def _config(
        self,
        *,
        series_id: str = "fixture-a",
        seed: int = 0,
        rows: int = 3,
        offsets: tuple[int, ...] = (0,) * 9,
        pulses: tuple[object, ...] = (),
        outage: int | None = None,
    ) -> object:
        config_type = self._record_type("GeneratorConfig")
        return config_type(
            series_id=series_id,
            seed=seed,
            rows_per_series=rows,
            temperature_offsets_millicelsius=offsets,
            humidity_offsets_millipercent=(0,) * 9,
            pulses=pulses,
            noise_millicelsius=0,
            dropout_events=(),
            t4_outage_threshold_millicelsius=outage,
        )

    def _temperatures_mc(self, row: object) -> tuple[int, ...]:
        return tuple(round(value * 1000) for value in row.temperatures_c)

    def test_public_manifest_pins_ordered_features_and_header(self) -> None:
        manifest = self._callable("task_manifest")()
        self.assertEqual(manifest.version, 1)
        self.assertEqual(manifest.feature_names, FEATURE_NAMES)
        self.assertEqual(manifest.header, tuple(CSV_HEADER.split(",")))
        self.assertEqual(manifest.gap_steps, (3, 12, 36))
        self.assertEqual(manifest.purge_steps, 36)

    def test_public_generator_matches_noiseless_reference(self) -> None:
        fixture = self._callable("generate_fixture")(self._config(rows=2))
        self.assertEqual(fixture.series_id, "fixture-a")
        self.assertEqual(len(fixture.rows), 2)
        expected_first = (20_000,) * 9
        expected_second = _next_temperatures(expected_first, 1)
        self.assertEqual(self._temperatures_mc(fixture.truth_rows[0]), expected_first)
        self.assertEqual(self._temperatures_mc(fixture.truth_rows[1]), expected_second)
        self.assertEqual(expected_second, (19_271,) * 9)

    def test_public_generator_matches_manual_coupled_pulse(self) -> None:
        pulse_type = self._record_type("HeatPulse")
        pulse = pulse_type(0, 0, 1, 8_000)
        fixture = self._callable("generate_fixture")(
            self._config(rows=2, pulses=(pulse,))
        )
        initial = (28_000,) + (20_000,) * 8
        expected_second = _next_temperatures(initial, 1)
        self.assertEqual(self._temperatures_mc(fixture.truth_rows[0]), initial)
        self.assertEqual(self._temperatures_mc(fixture.truth_rows[1]), expected_second)
        self.assertEqual(expected_second, (25_271,) + (19_271,) * 7 + (20_271,))

    def test_public_temporal_split_matches_literal_ranges(self) -> None:
        manifest = self._callable("task_manifest")()
        rows = tuple(_room_row("real-fixture", step) for step in range(300))
        assignments = self._callable("split_chronologically")(rows, manifest)
        self.assertEqual(
            tuple(
                (
                    part.group,
                    part.first_step,
                    part.stop_step,
                    part.valid_gap_start_min,
                    part.valid_gap_start_max,
                )
                for part in assignments
            ),
            (
                ("train", 0, 180, 36, 177),
                ("validation", 180, 240, 216, 237),
                ("test", 240, 300, 276, 297),
            ),
        )

    def test_public_synthetic_split_uses_explicit_whole_fixtures(self) -> None:
        generate = self._callable("generate_fixture")
        manifest = self._callable("task_manifest")()
        fixtures = tuple(
            generate(
                self._config(
                    series_id=name,
                    seed=100 + index,
                    rows=40 + index,
                    offsets=(index * 100,) * 9,
                )
            )
            for index, name in enumerate(("e", "d", "c", "b", "a"))
        )
        assignments = self._callable("split_synthetic_fixtures")(fixtures, manifest)
        self.assertEqual(
            tuple((item.series_id, item.group) for item in assignments),
            (
                ("a", "train"),
                ("b", "train"),
                ("c", "train"),
                ("d", "validation"),
                ("e", "test"),
            ),
        )

    def test_public_synthetic_split_rejects_relabelled_duplicate_building(self) -> None:
        generate = self._callable("generate_fixture")
        manifest = self._callable("task_manifest")()
        fixtures = [
            generate(
                self._config(
                    series_id=f"building-{index}",
                    seed=200 + index,
                    rows=40 + index,
                    offsets=(index * 100,) * 9,
                )
            )
            for index in range(5)
        ]
        duplicate_config = self._config(
            series_id="different-label-and-length",
            seed=999,
            rows=71,
            offsets=(0,) * 9,
            outage=25_000,
        )
        fixtures[-1] = generate(duplicate_config)
        with self.assertRaises(ValueError):
            self._callable("split_synthetic_fixtures")(tuple(fixtures), manifest)

    def test_public_mask_is_invariant_only_to_hidden_targets_and_future(self) -> None:
        manifest = self._callable("task_manifest")()
        masker = self._callable("mask_gap")
        rows = tuple(_room_row("mask-fixture", step) for step in range(300))
        split = self._split_for(rows, manifest)
        baseline = masker(rows, 100, 3, manifest, split)
        changed_hidden = tuple(
            _room_row(
                "mask-fixture",
                step,
                t4=44.0 if 100 <= step < 103 else 20.0,
                rh4=91.0 if 100 <= step < 103 else 50.0,
            )
            for step in range(300)
        )
        hidden_changed = masker(changed_hidden, 100, 3, manifest, split)
        self.assertEqual(baseline.features, hidden_changed.features)
        self.assertNotEqual(baseline.targets, hidden_changed.targets)
        self.assertEqual(baseline.masked_channels, ("T4", "RH_4"))
        future_changed = tuple(
            _room_row(
                "mask-fixture",
                step,
                t4=45.0 if step >= 103 else 20.0,
                rh4=92.0 if step >= 103 else 50.0,
            )
            for step in range(300)
        )
        self.assertEqual(
            baseline.features,
            masker(future_changed, 100, 3, manifest, split).features,
        )
        neighbor_changed = list(rows)
        neighbor_changed[100] = _room_row("mask-fixture", 100, neighbor_delta=1.0)
        self.assertNotEqual(
            baseline.features,
            masker(tuple(neighbor_changed), 100, 3, manifest, split).features,
        )
        prior_changed = list(rows)
        prior_changed[99] = _room_row("mask-fixture", 99, t4=24.0)
        self.assertNotEqual(
            baseline.features,
            masker(tuple(prior_changed), 100, 3, manifest, split).features,
        )

    def test_public_masks_share_actual_features_for_all_gap_lengths(self) -> None:
        manifest = self._callable("task_manifest")()
        masker = self._callable("mask_gap")
        rows = tuple(
            _room_row("prefix-fixture", step, neighbor_delta=step / 100)
            for step in range(300)
        )
        split = self._split_for(rows, manifest)
        short = masker(rows, 100, 3, manifest, split)
        medium = masker(rows, 100, 12, manifest, split)
        long = masker(rows, 100, 36, manifest, split)
        self.assertEqual(short.features, medium.features[:3])
        self.assertEqual(medium.features, long.features[:12])

    def test_public_mask_marks_missing_real_target_unscorable(self) -> None:
        manifest = self._callable("task_manifest")()
        rows = tuple(
            _room_row("missing-label", step, t4=None if step == 101 else 20.0)
            for step in range(300)
        )
        example = self._mask(rows, 100, 3, manifest)
        self.assertEqual(example.targets, (20.0, None, 20.0))
        self.assertEqual(example.label_available, (True, False, True))

    def test_public_fixture_keeps_latent_truth_separate_from_outage(self) -> None:
        pulse_type = self._record_type("HeatPulse")
        pulse = pulse_type(3, 100, 3, 10_000)
        generate = self._callable("generate_fixture")
        fixtures = tuple(
            generate(
                self._config(
                    series_id=f"truth-{index}",
                    seed=300 + index,
                    rows=300,
                    offsets=(index * 100,) * 9,
                    pulses=(pulse,) if index == 0 else (),
                    outage=25_000 if index == 0 else None,
                )
            )
            for index in range(5)
        )
        manifest = self._callable("task_manifest")()
        assignment = self._callable("split_synthetic_fixtures")(fixtures, manifest)[0]
        fixture = next(
            item for item in fixtures if item.series_id == assignment.series_id
        )
        for step in range(100, 103):
            self.assertIsNone(fixture.rows[step].temperatures_c[3])
            self.assertIsNone(fixture.rows[step].humidities_percent[3])
            self.assertIsNotNone(fixture.truth_rows[step].temperatures_c[3])
        example = self._callable("mask_gap")(
            fixture.rows,
            100,
            3,
            manifest,
            assignment,
            truth_rows=fixture.truth_rows,
        )
        self.assertEqual(example.label_available, (True, True, True))
        self.assertEqual(
            example.targets,
            tuple(row.temperatures_c[3] for row in fixture.truth_rows[100:103]),
        )

    def test_public_mask_rejects_purged_and_cross_group_starts(self) -> None:
        manifest = self._callable("task_manifest")()
        rows = tuple(_room_row("boundary", step) for step in range(300))
        split = self._split_for(rows, manifest)
        masker = self._callable("mask_gap")
        self.assertEqual(len(masker(rows, 36, 3, manifest, split).features), 3)
        with self.assertRaises(ValueError):
            masker(rows, 35, 3, manifest, split)
        self.assertEqual(len(masker(rows, 177, 3, manifest, split).features), 3)
        with self.assertRaises(ValueError):
            masker(rows, 178, 3, manifest, split)
        self.assertEqual(len(masker(rows, 144, 36, manifest, split).features), 36)
        with self.assertRaises(ValueError):
            masker(rows, 145, 36, manifest, split)

    def test_public_mask_rejects_rows_from_another_series(self) -> None:
        manifest = self._callable("task_manifest")()
        rows = tuple(_room_row("expected-series", step) for step in range(300))
        split = self._split_for(rows, manifest)
        foreign_rows = tuple(_room_row("foreign-series", step) for step in range(300))
        with self.assertRaises(ValueError):
            self._callable("mask_gap")(foreign_rows, 100, 3, manifest, split)

    def test_public_csv_boundary_validates_task_schema(self) -> None:
        manifest = self._callable("task_manifest")()
        text = CSV_HEADER + "\n" + "fixture-csv,0," + ",".join(["20"] * 9 + ["50"] * 9)
        parsed = self._callable("parse_fixture_csv")(text, manifest)
        self.assertEqual(len(parsed), 1)
        self.assertEqual(parsed[0].series_id, "fixture-csv")
        self.assertEqual(parsed[0].step, 0)
        self.assertEqual(parsed[0].temperatures_c[3], 20.0)
        short_row_text = (
            CSV_HEADER + "\nfixture-short,0,20,20,20,20,20,20,20,20,20,50,50"
        )
        short_row = self._callable("parse_fixture_csv")(short_row_text, manifest)[0]
        self.assertIsNone(short_row.humidities_percent[8])
        with self.assertRaises(ValueError):
            self._callable("parse_fixture_csv")("wrong,header\nx,y", manifest)


if __name__ == "__main__":
    unittest.main()
