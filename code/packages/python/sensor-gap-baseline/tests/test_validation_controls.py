"""Negative controls for malformed records at the public baseline boundary."""

from __future__ import annotations

import math
import unittest

from coding_adventures_test_bootstrap import (
    FuzzOptions,
    for_all,
    fuzz_function,
    gen_int,
)
from sensor_gap_task import ModelFeatures, SensorRow, SplitAssignment
from test_public_contract import _anchor, _assignment, _example

import sensor_gap_baseline
from sensor_gap_baseline.core import _paired_difference, _predict, _summarize_method

_UNSET = object()


def _call(
    example: object = _UNSET,
    *,
    series_id: object = "office-a",
    gap_start_step: object = 100,
    assignment: object = _UNSET,
    anchor: object = _UNSET,
) -> object:
    """Call the export with overridable boundary values for negative cases."""
    if example is _UNSET:
        example = _example()
    if assignment is _UNSET:
        assignment = _assignment()
    if anchor is _UNSET:
        anchor = _anchor()
    return sensor_gap_baseline.compare_baselines(
        example,  # type: ignore[arg-type]
        series_id=series_id,  # type: ignore[arg-type]
        gap_start_step=gap_start_step,  # type: ignore[arg-type]
        assignment=assignment,  # type: ignore[arg-type]
        anchor=anchor,  # type: ignore[arg-type]
    )


class PublicValidationNegativeControls(unittest.TestCase):
    """Malformed, forged, and unit-invalid values fail at this API boundary."""

    def test_public_argument_types_and_bounded_identity(self) -> None:
        for call in (
            lambda: _call(example=None),
            lambda: _call(series_id=""),
            lambda: _call(series_id="office-a/other"),
            lambda: _call(gap_start_step=True),
            lambda: _call(gap_start_step=-1),
        ):
            with self.assertRaises((TypeError, ValueError)):
                call()

    def test_assignment_type_group_integer_and_range(self) -> None:
        with self.assertRaises(TypeError):
            _call(assignment=None)

        bad_group = _assignment()
        object.__setattr__(bad_group, "group", "unknown")
        with self.assertRaises(ValueError):
            _call(assignment=bad_group)

        bad_index = _assignment()
        object.__setattr__(bad_index, "stop_step", True)
        with self.assertRaises(TypeError):
            _call(assignment=bad_index)

        too_large = SplitAssignment("office-a", "train", 0, 10_001, 36, 9_998)
        with self.assertRaises(ValueError):
            _call(assignment=too_large)

        no_eligible_starts = SplitAssignment(
            "office-a", "train", 9_970, 10_000, 10_006, 9_997
        )
        with self.assertRaises(ValueError):
            _call(assignment=no_eligible_starts)

    def test_assignment_forgery_checks_minimum_and_maximum(self) -> None:
        bad_minimum = _assignment()
        object.__setattr__(bad_minimum, "valid_gap_start_min", 35)
        with self.assertRaises(ValueError):
            _call(assignment=bad_minimum)

        bad_maximum = _assignment()
        object.__setattr__(bad_maximum, "valid_gap_start_max", 198)
        with self.assertRaises(ValueError):
            _call(assignment=bad_maximum)

    def test_example_gap_mask_split_and_shape_validation(self) -> None:
        with self.assertRaises(TypeError):
            _call(example=object())

        wrong_gap = _example(length=4)
        with self.assertRaises(ValueError):
            _call(example=wrong_gap)

        wrong_mask = _example()
        object.__setattr__(wrong_mask, "masked_channels", ("T4",))
        with self.assertRaises(ValueError):
            _call(example=wrong_mask)

        wrong_split_type = _example()
        object.__setattr__(wrong_split_type, "split", 17)
        with self.assertRaises(TypeError):
            _call(example=wrong_split_type)

        mismatched_split = _example(split="validation")
        with self.assertRaises(ValueError):
            _call(example=mismatched_split)

        wrong_length = _example()
        object.__setattr__(wrong_length, "targets", (21.0,))
        with self.assertRaises(ValueError):
            _call(example=wrong_length)

    def test_feature_record_shape_and_context_pair_validation(self) -> None:
        wrong_feature = _example()
        object.__setattr__(
            wrong_feature, "features", (object(),) + wrong_feature.features[1:]
        )
        with self.assertRaises(TypeError):
            _call(example=wrong_feature)

        bad_shape = ModelFeatures((None,) * 14, 20.0, 3)
        object.__setattr__(bad_shape, "neighbors", (None,) * 13)
        malformed = _example()
        object.__setattr__(malformed, "features", (bad_shape,) + malformed.features[1:])
        with self.assertRaises(ValueError):
            _call(example=malformed)

        half_context = _example()
        half_features = list(half_context.features)
        half_features[0] = ModelFeatures((None,) * 14, None, 3)
        object.__setattr__(half_context, "features", tuple(half_features))
        with self.assertRaises(ValueError):
            _call(example=half_context)

        bad_elapsed = _example()
        elapsed_features = list(bad_elapsed.features)
        object.__setattr__(elapsed_features[0], "elapsed_steps", 0)
        object.__setattr__(bad_elapsed, "features", tuple(elapsed_features))
        with self.assertRaises(ValueError):
            _call(example=bad_elapsed)

        bool_elapsed = _example()
        elapsed_features = list(bool_elapsed.features)
        object.__setattr__(elapsed_features[0], "elapsed_steps", True)
        object.__setattr__(bool_elapsed, "features", tuple(elapsed_features))
        with self.assertRaises(TypeError):
            _call(example=bool_elapsed)

    def test_feature_units_numeric_types_and_label_flags(self) -> None:
        for value in (True, object(), 101.0, float("nan"), 10**10_000):
            malformed = _example()
            features = list(malformed.features)
            neighbors = list(features[0].neighbors)
            neighbors[7] = value
            features[0] = ModelFeatures(tuple(neighbors), 20.0, 3)
            object.__setattr__(malformed, "features", tuple(features))
            with self.assertRaises((TypeError, ValueError)):
                _call(example=malformed)

        bad_preceding = _example()
        features = list(bad_preceding.features)
        features[0] = ModelFeatures(features[0].neighbors, float("nan"), 3)
        object.__setattr__(bad_preceding, "features", tuple(features))
        with self.assertRaises(ValueError):
            _call(example=bad_preceding)

        bool_flag = _example()
        object.__setattr__(bool_flag, "label_available", (1, True, True))
        with self.assertRaises(TypeError):
            _call(example=bool_flag)

        mismatched_flag = _example()
        object.__setattr__(mismatched_flag, "label_available", (False, True, True))
        with self.assertRaises(ValueError):
            _call(example=mismatched_flag)

        bad_target = _example()
        object.__setattr__(bad_target, "targets", (61.0, 21.0, 21.0))
        with self.assertRaises(ValueError):
            _call(example=bad_target)

    def test_context_value_and_anchor_index_must_be_consistent(self) -> None:
        different_value = _example()
        features = list(different_value.features)
        features[1] = ModelFeatures(features[1].neighbors, 21.0, 4)
        object.__setattr__(different_value, "features", tuple(features))
        with self.assertRaises(ValueError):
            _call(example=different_value, anchor=None)

        different_index = _example()
        features = list(different_index.features)
        features[1] = ModelFeatures(features[1].neighbors, 20.0, 5)
        object.__setattr__(different_index, "features", tuple(features))
        with self.assertRaises(ValueError):
            _call(example=different_index, anchor=None)

        context_without_row = _example(context=True)
        _call(example=context_without_row, anchor=None)

        context_without_context_row = _example(context=False)
        with self.assertRaises(ValueError):
            _call(example=context_without_context_row, anchor=_anchor())

    def test_anchor_record_types_shape_units_and_t4_binding(self) -> None:
        with self.assertRaises(TypeError):
            _call(anchor=object())

        wrong_type = _anchor()
        object.__setattr__(wrong_type, "step", 97.0)
        with self.assertRaises(TypeError):
            _call(anchor=wrong_type)

        wrong_shape = _anchor()
        object.__setattr__(wrong_shape, "temperatures_c", (20.0,))
        with self.assertRaises(ValueError):
            _call(anchor=wrong_shape)

        bad_neighbor = _anchor()
        values = list(bad_neighbor.temperatures_c)
        values[0] = 61.0
        object.__setattr__(bad_neighbor, "temperatures_c", tuple(values))
        with self.assertRaises(ValueError):
            _call(anchor=bad_neighbor)

        bad_t4 = _anchor(t4=21.0)
        with self.assertRaises(ValueError):
            _call(anchor=bad_t4)

        wrong_series = _anchor(series_id="office-b")
        with self.assertRaises(ValueError):
            _call(anchor=wrong_series)

    def test_anchor_humidity_tuple_shape_is_validated(self) -> None:
        bad_humidity_shape = _anchor()
        object.__setattr__(bad_humidity_shape, "humidities_percent", (None,))
        with self.assertRaises(ValueError):
            _call(anchor=bad_humidity_shape)

    def test_anchor_humidity_cell_range_is_validated(self) -> None:
        bad_humidity_range = _anchor()
        humidity = [None] * 9
        humidity[8] = 101.0
        object.__setattr__(bad_humidity_range, "humidities_percent", tuple(humidity))
        with self.assertRaises(ValueError):
            _call(anchor=bad_humidity_range)

    def test_anchor_humidity_cell_type_is_validated(self) -> None:
        bad_humidity_type = _anchor()
        humidity = [None] * 9
        humidity[0] = "not-a-number"
        object.__setattr__(bad_humidity_type, "humidities_percent", tuple(humidity))
        with self.assertRaises(TypeError):
            _call(anchor=bad_humidity_type)

    def test_unused_temperature_cell_is_still_validated(self) -> None:
        bad_unused_temperature = _anchor()
        temperature = list(bad_unused_temperature.temperatures_c)
        temperature[5] = float("nan")
        object.__setattr__(bad_unused_temperature, "temperatures_c", tuple(temperature))
        with self.assertRaises(ValueError):
            _call(anchor=bad_unused_temperature)

    def test_valid_unused_channel_changes_do_not_change_predictions(self) -> None:
        ordinary = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        changed_unused_values = SensorRow(
            "office-a",
            97,
            (10.0, 20.0, 30.0, 20.0, 40.0, 59.0, 30.0, 35.0, 40.0),
            (100.0,) * 9,
        )
        changed = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=changed_unused_values,
        )
        self.assertEqual(ordinary.estimates, changed.estimates)

    def test_start_after_eligible_range_and_index_limit(self) -> None:
        with self.assertRaises(ValueError):
            _call(
                example=_example(gap_start_step=198, anchor_step=195),
                gap_start_step=198,
                anchor=_anchor(step=195),
            )

        at_limit_assignment = SplitAssignment(
            "office-a", "train", 9_900, 10_000, 9_936, 9_997
        )
        with self.assertRaises(ValueError):
            _call(
                example=_example(gap_start_step=10_000, anchor_step=9_997),
                gap_start_step=10_000,
                assignment=at_limit_assignment,
                anchor=_anchor(step=9_997),
            )

        with self.assertRaises(ValueError):
            _call(gap_start_step=10_001)


class InternalFiniteResultControls(unittest.TestCase):
    """Defensive numeric guards reject impossible non-finite intermediate data."""

    def test_predictor_rejects_nonfinite_derived_estimate(self) -> None:
        feature = ModelFeatures((20.0,) + (None,) * 13, 20.0, 1)
        with self.assertRaises(ValueError):
            _predict((feature,), math.inf, (10.0,) + (None,) * 6)

    def test_scoring_helpers_reject_nonfinite_errors(self) -> None:
        with self.assertRaises(ValueError):
            _summarize_method((math.inf,), (0.0,), (False,))
        with self.assertRaises(ValueError):
            _paired_difference((1.7e308,), (0.0,), (-1.7e308,))


class DeterministicPropertyAndFuzzControls(unittest.TestCase):
    """Exercise target independence and bounded malformed-index handling."""

    def test_property_target_changes_never_change_predictions(self) -> None:
        def unchanged_predictions(delta: int) -> bool:
            common = {
                "series_id": "office-a",
                "gap_start_step": 100,
                "assignment": _assignment(),
                "anchor": _anchor(),
            }
            first = sensor_gap_baseline.compare_baselines(
                _example(deltas=(float(delta),) * 7, targets=(21.0,) * 3),
                **common,
            )
            second = sensor_gap_baseline.compare_baselines(
                _example(deltas=(float(delta),) * 7, targets=(22.0,) * 3),
                **common,
            )
            return (
                first.estimates == second.estimates
                and first.estimates[0].neighbor_change_prediction == 20.0 + delta
                and first.carry_forward.mae != second.carry_forward.mae
            )

        result = for_all(unchanged_predictions, gen_int(-10, 10), count=24, seed=23787)
        self.assertTrue(result.passed, result.error)
        self.assertEqual(result.cases_run, 24)

    def test_fuzzer_mutations_are_handled_as_documented_rejections(self) -> None:
        def bounded_public_call(raw: bytes) -> None:
            start = int.from_bytes(raw[:2], "little")
            try:
                example = _example(gap_start_step=start, anchor_step=start - 3)
                observed_anchor = _anchor(step=start - 3)
                _call(
                    example=example,
                    gap_start_step=start,
                    anchor=observed_anchor,
                )
            except (TypeError, ValueError):
                return

        report = fuzz_function(
            bounded_public_call,
            initial_corpus=[b"d\x00"],
            options=FuzzOptions(
                max_iterations=48,
                seed=23787,
                max_input_len=8,
                base_energy=1,
                minimize_budget=0,
            ),
        )
        self.assertTrue(report.is_clean)
        self.assertGreater(report.iterations, 0)


if __name__ == "__main__":
    unittest.main()
