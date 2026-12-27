"""Regression contract: task operations must be explicit public functions."""

from __future__ import annotations

import unittest

import sensor_gap_task
from coding_adventures_test_bootstrap.prng import SplitMix64
from csv_parser import parse_csv


class PublicApiRegression(unittest.TestCase):
    """Keep expected imports separate from package setup and optional tooling."""

    def test_manifest_builder_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "task_manifest", None)),
            "task_manifest must publish the versioned task contract",
        )

    def test_csv_parser_positive_oracle(self) -> None:
        """An independent dependency vector proves imports and setup work."""
        self.assertEqual(
            parse_csv("room,value\nT1,21.5"),
            [{"room": "T1", "value": "21.5"}],
        )

    def test_splitmix64_positive_oracle(self) -> None:
        """The repository PRNG's published seed-zero vector is stable."""
        self.assertEqual(SplitMix64(0).next_u64(), 0xE220_A839_7B1D_CDAF)

    def test_fixture_generator_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "generate_fixture", None)),
            "generate_fixture must publish deterministic synthetic rows",
        )

    def test_explicit_generator_config_is_public(self) -> None:
        self.assertTrue(
            isinstance(getattr(sensor_gap_task, "GeneratorConfig", None), type),
            "GeneratorConfig must require caller-supplied series identity and parameters",
        )

    def test_splitter_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "split_chronologically", None)),
            "split_chronologically must publish purged chronological groups",
        )

    def test_synthetic_splitter_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "split_synthetic_fixtures", None)),
            "split_synthetic_fixtures must validate explicit seed and building holdouts",
        )

    def test_masker_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "mask_gap", None)),
            "mask_gap must separate model inputs from evaluation targets",
        )

    def test_csv_boundary_is_public(self) -> None:
        self.assertTrue(
            callable(getattr(sensor_gap_task, "parse_fixture_csv", None)),
            "parse_fixture_csv must enforce the task schema after csv-parser",
        )


if __name__ == "__main__":
    unittest.main()
