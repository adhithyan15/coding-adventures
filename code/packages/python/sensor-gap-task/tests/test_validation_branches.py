"""Negative controls for public records and every task boundary family."""

from __future__ import annotations

import unittest
from dataclasses import replace

from csv_parser import UnclosedQuoteError

from sensor_gap_task import (
    GeneratorConfig,
    HeatPulse,
    MaskedExample,
    ModelFeatures,
    SensorRow,
    SplitAssignment,
    generate_fixture,
    mask_gap,
    parse_fixture_csv,
    split_chronologically,
    split_synthetic_fixtures,
    task_manifest,
)
from sensor_gap_task.core import _source_id


def _row(series_id: str, step: int) -> SensorRow:
    return SensorRow(series_id, step, (20.0,) * 9, (50.0,) * 9)


def _config(
    series_id: str = "validation",
    seed: int = 0,
    rows: int = 50,
    offset: int = 0,
) -> GeneratorConfig:
    return GeneratorConfig(
        series_id,
        seed,
        rows,
        (offset,) * 9,
        (offset,) * 9,
        (),
        0,
        (),
        None,
    )


class ValidationBranches(unittest.TestCase):
    """Check narrow failures stay explicit instead of failing incidentally."""

    def test_wrong_top_level_input_types(self) -> None:
        with self.assertRaises(TypeError):
            generate_fixture(object())  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            parse_fixture_csv(1, task_manifest())  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            split_chronologically([], task_manifest())  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            split_synthetic_fixtures([], task_manifest())  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            mask_gap((_row("mask", 0),), 1, 3, task_manifest(), object())  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            parse_fixture_csv("", object())  # type: ignore[arg-type]

    def test_row_collection_type_count_member_identity_and_order(self) -> None:
        with self.assertRaises(ValueError):
            split_chronologically((), task_manifest())
        with self.assertRaises(TypeError):
            split_chronologically((object(),), task_manifest())  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            split_chronologically((_row("a", 0), _row("b", 1)), task_manifest())
        with self.assertRaises(ValueError):
            split_chronologically((_row("a", 1),), task_manifest())

    def test_fixture_validation_rejects_identity_and_shape_tampering(self) -> None:
        fixture = generate_fixture(_config("stable", 5))
        invalid = (
            replace(fixture, series_id="other"),
            replace(fixture, generator_version=2),
            replace(fixture, rows=fixture.rows[:-1]),
            replace(fixture, parameters=()),
            replace(fixture, parameters=((0,),) * 7),
            replace(fixture, building_parameters=((1,),)),
            replace(fixture, missingness=(("bad", "T4"),)),  # type: ignore[arg-type]
            replace(fixture, missingness=((0,),)),  # type: ignore[arg-type]
            replace(fixture, missingness=((1, "T4"), (0, "T4"))),
            replace(fixture, source_id="wrong-format"),
            replace(fixture, source_id="synthetic-v1:sha256:" + "a" * 10_000),
            replace(fixture, missingness=((0, "T4"),) * 36_001),
            replace(fixture, seed=1 << 64),
            replace(
                fixture, parameters=(*fixture.parameters[:3], ((3, 0),), (), None, 50)
            ),
        )
        for candidate in invalid:
            with (
                self.subTest(candidate=candidate),
                self.assertRaises((TypeError, ValueError)),
            ):
                split_synthetic_fixtures(
                    (
                        candidate,
                        *(
                            generate_fixture(_config(f"fill-{i}", 100 + i, 50, i + 1))
                            for i in range(4)
                        ),
                    ),
                    task_manifest(),
                )

    def test_fixture_validation_rejects_nonmatching_observed_measurements(self) -> None:
        fixture = generate_fixture(_config("truth-check", 19))
        changed_row = replace(
            fixture.rows[0],
            temperatures_c=(21.0,) + fixture.rows[0].temperatures_c[1:],
        )
        changed_rows = (changed_row,) + fixture.rows[1:]
        expected_id = _source_id(
            fixture.series_id,
            fixture.seed,
            fixture.parameters,
            fixture.truth_rows,
            fixture.missingness,
        )
        candidate = replace(fixture, rows=changed_rows, source_id=expected_id)
        fillers = tuple(
            generate_fixture(_config(f"truth-fill-{i}", 120 + i, 50, i + 1))
            for i in range(4)
        )
        with self.assertRaises(ValueError):
            split_synthetic_fixtures((candidate, *fillers), task_manifest())

    def test_synthetic_split_rederives_truth_from_claimed_seed_and_building(
        self,
    ) -> None:
        original = generate_fixture(_config("forged", 1, 50, 0))
        forged_id = "claimed-building"
        forged_seed = 900
        claimed_offsets = (1_000,) * 9
        claimed_parameters = (
            claimed_offsets,
            original.parameters[1],
            original.parameters[2],
            original.parameters[3],
            original.parameters[4],
            original.parameters[5],
            original.parameters[6],
        )
        forged_rows = tuple(replace(row, series_id=forged_id) for row in original.rows)
        forged_truth = tuple(
            replace(row, series_id=forged_id) for row in original.truth_rows
        )
        forged = replace(
            original,
            rows=forged_rows,
            truth_rows=forged_truth,
            series_id=forged_id,
            seed=forged_seed,
            building_parameters=(claimed_offsets, (0,) * 9, 0, 1),
            parameters=claimed_parameters,
            source_id=_source_id(
                forged_id,
                forged_seed,
                claimed_parameters,
                forged_truth,
                original.missingness,
            ),
        )
        fillers = tuple(
            generate_fixture(
                _config(f"auth-fill-{index}", 100 + index, 50, (index + 2) * 1_000)
            )
            for index in range(4)
        )
        with self.assertRaises(ValueError):
            split_synthetic_fixtures((forged, *fillers), task_manifest())

    def test_synthetic_split_rejects_bad_count_type_duplicate_id_and_parameters(
        self,
    ) -> None:
        manifest = task_manifest()
        fixtures = tuple(
            generate_fixture(_config(f"split-case-{index}", 30 + index, 50, index))
            for index in range(5)
        )
        with self.assertRaises(ValueError):
            split_synthetic_fixtures(fixtures[:4], manifest)
        duplicate_id = list(fixtures)
        duplicate_id[-1] = generate_fixture(_config("split-case-0", 99, 50, 9))
        with self.assertRaises(ValueError):
            split_synthetic_fixtures(tuple(duplicate_id), manifest)
        duplicate_parameters = list(fixtures)
        duplicate_parameters[-1] = generate_fixture(_config("split-new", 99, 49, 0))
        with self.assertRaises(ValueError):
            split_synthetic_fixtures(tuple(duplicate_parameters), manifest)

    def test_assignment_rejects_forged_purge_and_shortest_gap_bound(self) -> None:
        rows = tuple(_row("assigned", step) for step in range(300))
        assignment = split_chronologically(rows, task_manifest())[0]
        with self.assertRaises(ValueError):
            mask_gap(
                rows,
                100,
                3,
                task_manifest(),
                replace(assignment, valid_gap_start_min=35),
            )
        with self.assertRaises(ValueError):
            mask_gap(
                rows,
                100,
                3,
                task_manifest(),
                replace(assignment, valid_gap_start_max=178),
            )
        with self.assertRaises(ValueError):
            mask_gap(rows, 100, 3, task_manifest(), replace(assignment, stop_step=301))

    def test_mask_rejects_invalid_horizon_fixture_type_mismatch_and_steps(
        self,
    ) -> None:
        rows = tuple(_row("mask-invalid", step) for step in range(300))
        manifest = task_manifest()
        assignment = split_chronologically(rows, manifest)[0]
        with self.assertRaises(TypeError):
            mask_gap(rows, True, 3, manifest, assignment)
        with self.assertRaises(TypeError):
            mask_gap(rows, 100, True, manifest, assignment)
        with self.assertRaises(ValueError):
            mask_gap(rows, 100, 4, manifest, assignment)
        with self.assertRaises(TypeError):
            mask_gap(rows, 100, 3, manifest, assignment, fixture=object())  # type: ignore[arg-type]
        fixture = generate_fixture(_config("mask-invalid", 33, 300))
        with self.assertRaises(ValueError):
            mask_gap(
                rows,
                100,
                3,
                manifest,
                assignment,
                fixture=replace(fixture, rows=rows[:-1]),
            )
        with self.assertRaises(ValueError):
            mask_gap(rows, 100, 3, manifest, assignment, fixture=fixture)
        other_series_fixture = generate_fixture(_config("other", 34, 300))
        with self.assertRaises(ValueError):
            mask_gap(rows, 100, 3, manifest, assignment, fixture=other_series_fixture)
        skipped_step = (_row("mask-invalid", 1),) + rows[1:]
        with self.assertRaises(ValueError):
            mask_gap(
                rows,
                100,
                3,
                manifest,
                assignment,
                fixture=replace(fixture, rows=skipped_step),
            )

    def test_public_records_reject_invalid_event_and_result_shapes(self) -> None:
        with self.assertRaises(TypeError):
            GeneratorConfig("event-list", 0, 10, (0,) * 9, (0,) * 9, [], 0, (), None)  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            GeneratorConfig("dropout-list", 0, 10, (0,) * 9, (0,) * 9, (), 0, [], None)  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            GeneratorConfig(
                "bad-pulse", 0, 10, (0,) * 9, (0,) * 9, (object(),), 0, (), None
            )  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            GeneratorConfig(
                "bad-dropout", 0, 10, (0,) * 9, (0,) * 9, (), 0, (object(),), None
            )  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            SensorRow("bad-humidity-width", 0, (20.0,) * 9, (50.0,) * 8)
        with self.assertRaises(TypeError):
            SensorRow("bad-cell-type", 0, (True,) + (20.0,) * 8, (50.0,) * 9)  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            replace(generate_fixture(_config()), rows=[])  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            replace(generate_fixture(_config()), building_parameters=[])  # type: ignore[arg-type]
        with self.assertRaises(TypeError):
            replace(generate_fixture(_config()), missingness=[])  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            ModelFeatures((20.0,) * 14, None, 0)
        with self.assertRaises(ValueError):
            MaskedExample((), (), (), ("T4",), "train", 0)
        with self.assertRaises(ValueError):
            MaskedExample((), (), (True,), ("T4", "RH_4"), "train", 0)

    def test_absent_pre_gap_target_is_explicitly_missing_from_features(self) -> None:
        rows = tuple(
            SensorRow(
                "no-history",
                step,
                (
                    20.0,
                    20.0,
                    20.0,
                    None if step < 100 else 20.0,
                    20.0,
                    20.0,
                    20.0,
                    20.0,
                    20.0,
                ),
                (50.0,) * 9,
            )
            for step in range(300)
        )
        assignment = split_chronologically(rows, task_manifest())[0]
        example = mask_gap(rows, 100, 3, task_manifest(), assignment)
        self.assertIsNone(example.features[0].preceding_t4_c)
        self.assertIsNone(example.features[0].elapsed_steps)

    def test_csv_empty_unicode_and_parser_errors_are_bounded(self) -> None:
        manifest = task_manifest()
        with self.assertRaises(ValueError):
            parse_fixture_csv("", manifest)
        with self.assertRaises(ValueError):
            parse_fixture_csv(",".join(manifest.header), manifest)
        with self.assertRaises(ValueError):
            parse_fixture_csv("\ud800", manifest)
        with self.assertRaises(UnclosedQuoteError):
            parse_fixture_csv(",".join(manifest.header) + '\n"unfinished', manifest)
        reordered = ",".join(reversed(manifest.header)) + "\n" + ",".join(["x"] * 20)
        with self.assertRaises(ValueError):
            parse_fixture_csv(reordered, manifest)

    def test_decimal_empty_is_none_and_step_whitespace_is_rejected(self) -> None:
        manifest = task_manifest()
        header = ",".join(manifest.header)
        values = ["20"] * 9 + ["50"] * 9
        values[3] = ""
        parsed = parse_fixture_csv(
            header + "\nblank-target,0," + ",".join(values), manifest
        )
        self.assertIsNone(parsed[0].temperatures_c[3])
        with self.assertRaises(ValueError):
            parse_fixture_csv(
                header + "\nblank-target, 0," + ",".join(values), manifest
            )

    def test_public_model_record_guards_immutable_shape_and_label_consistency(
        self,
    ) -> None:
        with self.assertRaises(ValueError):
            HeatPulse(0, -1, 1, 0)
        with self.assertRaises(ValueError):
            HeatPulse(0, 0, 1, 10_001)
        with self.assertRaises(TypeError):
            HeatPulse(True, 0, 1, 0)
        with self.assertRaises(ValueError):
            SplitAssignment("x", "unknown", 0, 3, 36, 0)
        with self.assertRaises(ValueError):
            SplitAssignment("x", "train", 2, 1, 36, -2)
        with self.assertRaises(ValueError):
            ModelFeatures((20.0,) * 13, 19.0, 1)
        with self.assertRaises(ValueError):
            ModelFeatures((20.0,) * 14, 19.0, 0)
        ModelFeatures((20.0,) * 14, None, None)
        with self.assertRaises(TypeError):
            MaskedExample([], (), (), ("T4", "RH_4"), "train", 3)  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            MaskedExample((), (), (), ("T4", "RH_4"), "train", 3)
        features = (ModelFeatures((20.0,) * 14, 19.0, 1),) * 3
        with self.assertRaises(ValueError):
            MaskedExample(
                features,
                (20.0, None, 20.0),
                (True, True, True),
                ("T4", "RH_4"),
                "train",
                3,
            )


if __name__ == "__main__":
    unittest.main()
