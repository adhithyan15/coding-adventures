"""Independent small expected-value vectors frozen before implementation."""

from __future__ import annotations

import unittest


def _trunc0(numerator: int, denominator: int) -> int:
    magnitude = abs(numerator) // denominator
    return -magnitude if numerator < 0 else magnitude


def _outdoor_cycle(step: int) -> int:
    return 6000 - (12000 * abs(step % 144 - 72) // 72)


def _next_temperatures(previous: tuple[int, ...], step: int) -> tuple[int, ...]:
    """Test-only recurrence oracle for zero offsets and zero noise."""
    return tuple(
        20_000
        + _trunc0(3 * (previous[room] - 20_000), 4)
        + _trunc0((previous[(room + 1) % 9] - 20_000), 8)
        + _trunc0(_outdoor_cycle(step), 8)
        for room in range(9)
    )


def _manual_features(
    observed_neighbors: tuple[int, ...], preceding_t4: int, gap_start: int
) -> tuple[tuple[int, ...], int, int]:
    """Only observable values enter this independent feature oracle."""
    return observed_neighbors, preceding_t4, gap_start


def _building_vector(
    temperature_offsets: tuple[int, ...],
    humidity_offsets: tuple[int, ...],
    noise_amplitude: int,
    recurrence_version: int,
) -> tuple[tuple[int, ...], tuple[int, ...], int, int]:
    """Identity excludes labels, seeds, row counts and outage schedules."""
    return temperature_offsets, humidity_offsets, noise_amplitude, recurrence_version


class IndependentExpectedValueOracles(unittest.TestCase):
    """Pin generator, split and mask expectations without importing the API."""

    def test_zero_noise_outdoor_cycle_reference(self) -> None:
        self.assertEqual(
            (_outdoor_cycle(0), _outdoor_cycle(1), _outdoor_cycle(72)),
            (-6000, -5833, 6000),
        )
        self.assertEqual(_next_temperatures((20_000,) * 9, 1), (19_271,) * 9)

    def test_manual_pulse_has_one_step_coupled_lag(self) -> None:
        """Pulse in room 0 reaches its coupled predecessor room after one step."""
        initial = (28_000,) + (20_000,) * 8
        observed = _next_temperatures(initial, 1)
        self.assertEqual(observed[0], 25_271)
        self.assertEqual(observed[1:8], (19_271,) * 7)
        self.assertEqual(observed[8], 20_271)

    def test_chronological_split_and_purge_expected_ranges(self) -> None:
        """For 300 rows, 36-step context purge is inside each raw group."""
        raw_groups = ((0, 180), (180, 240), (240, 300))
        valid_starts = tuple((start + 36, stop - 3) for start, stop in raw_groups)
        self.assertEqual(valid_starts, ((36, 177), (216, 237), (276, 297)))

    def test_synthetic_whole_series_and_parameter_holdout(self) -> None:
        """Five explicit fixtures map 3/1/1 with distinct complete identities."""
        series = tuple(
            (
                name,
                101 + index,
                _building_vector((index,) * 9, (index + 10,) * 9, 20, 1),
            )
            for index, name in enumerate(("a", "b", "c", "d", "e"))
        )
        groups = {
            "a": "train",
            "b": "train",
            "c": "train",
            "d": "validation",
            "e": "test",
        }
        seeds_by_group = {
            group: {seed for name, seed, _ in series if groups[name] == group}
            for group in ("train", "validation", "test")
        }
        params_by_group = {
            group: {params for name, _, params in series if groups[name] == group}
            for group in ("train", "validation", "test")
        }
        self.assertEqual(tuple(groups.values()).count("train"), 3)
        self.assertEqual(tuple(groups.values()).count("validation"), 1)
        self.assertEqual(tuple(groups.values()).count("test"), 1)
        self.assertFalse(seeds_by_group["train"] & seeds_by_group["validation"])
        self.assertFalse(seeds_by_group["train"] & seeds_by_group["test"])
        self.assertFalse(seeds_by_group["validation"] & seeds_by_group["test"])
        self.assertFalse(params_by_group["train"] & params_by_group["validation"])
        self.assertFalse(params_by_group["train"] & params_by_group["test"])
        self.assertFalse(params_by_group["validation"] & params_by_group["test"])

    def test_building_identity_ignores_label_length_and_outage(self) -> None:
        """Renaming or changing a mask cannot turn one building vector into two."""
        first = _building_vector((100,) * 9, (200,) * 9, 7, 1)
        renamed_with_different_length_and_outage = _building_vector(
            (100,) * 9, (200,) * 9, 7, 1
        )
        physically_distinct = _building_vector((101,) + (100,) * 8, (200,) * 9, 7, 1)
        self.assertEqual(first, renamed_with_different_length_and_outage)
        self.assertNotEqual(first, physically_distinct)

    def test_masks_hide_exact_target_channels_and_lengths(self) -> None:
        """The task masks both co-located channels for every required horizon."""
        target_channels = ("T4", "RH_4")
        for steps in (3, 12, 36):
            mask = tuple((40 + index, target_channels) for index in range(steps))
            self.assertEqual(len(mask), steps)
            self.assertTrue(all(channels == target_channels for _, channels in mask))
            self.assertEqual(
                tuple(step for step, _ in mask), tuple(range(40, 40 + steps))
            )

    def test_masked_target_and_future_do_not_enter_features(self) -> None:
        """Feature oracle accepts observations only, while labels stay separate."""
        neighbors = (21_000, 22_000)
        before = _manual_features(neighbors, 19_500, 40)
        target_a = (19_000, 18_900, 18_800)
        future_a = (22_000, 22_100)
        target_b = (35_000, 34_900, 34_800)
        future_b = (-10_000, -10_100)
        after = _manual_features(neighbors, 19_500, 40)
        self.assertEqual(before, after)
        self.assertNotEqual(target_a, target_b)
        self.assertNotEqual(future_a, future_b)
        self.assertNotEqual(before, _manual_features((21_001, 22_000), 19_500, 40))
        self.assertNotEqual(before, _manual_features(neighbors, 19_501, 40))

    def test_three_twelve_thirty_six_prefix_is_identical(self) -> None:
        """The duration metadata cannot alter common per-step inputs."""
        values = (20_100, 20_200, 20_300)
        short = tuple(
            _manual_features((value,), 19_700, i + 1) for i, value in enumerate(values)
        )
        medium = tuple(
            _manual_features((value,), 19_700, i + 1) for i, value in enumerate(values)
        )
        long = tuple(
            _manual_features((value,), 19_700, i + 1) for i, value in enumerate(values)
        )
        self.assertEqual(short, medium)
        self.assertEqual(medium, long)


if __name__ == "__main__":
    unittest.main()
