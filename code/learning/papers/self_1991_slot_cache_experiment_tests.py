"""Independent finite checks for the Self slot-holder cache experiment."""

from __future__ import annotations

import hashlib
import json
import unittest

from self_1991_slot_cache_experiment import build_report, render_report
from self_experiment_adj import render_from

EXPECTED_PROBES = {
    "stable": {"uncached": 24, "conservative": 3, "selective": 3},
    "value-edits": {"uncached": 24, "conservative": 24, "selective": 3},
    "shadow-parent": {"uncached": 18, "conservative": 9, "selective": 9},
    "shadow-churn": {"uncached": 20, "conservative": 20, "selective": 20},
}
EXPECTED_MUTATIONS = {
    "stable": 0,
    "value-edits": 7,
    "shadow-parent": 3,
    "shadow-churn": 7,
}
EXPECTED_CACHE_COUNTS = {
    "stable": {
        "uncached": (0, 0, 0),
        "conservative": (7, 1, 1),
        "selective": (7, 1, 1),
    },
    "value-edits": {
        "uncached": (0, 0, 0),
        "conservative": (0, 8, 1),
        "selective": (7, 1, 1),
    },
    "shadow-parent": {
        "uncached": (0, 0, 0),
        "conservative": (4, 4, 1),
        "selective": (4, 4, 1),
    },
    "shadow-churn": {
        "uncached": (0, 0, 0),
        "conservative": (0, 8, 1),
        "selective": (0, 8, 1),
    },
}


class SlotCacheExperimentTests(unittest.TestCase):
    def test_complete_four_by_three_matrix_matches_independent_counts(self) -> None:
        report = build_report()
        self.assertEqual(report["case_count"], 12)
        self.assertEqual(report["observation_count"], 96)
        self.assertEqual(len(report["cases"]), 12)
        for schedule, probes in EXPECTED_PROBES.items():
            for policy, expected in probes.items():
                case = next(
                    row
                    for row in report["cases"]
                    if row["schedule"] == schedule and row["policy"] == policy
                )
                self.assertEqual(case["name_probes"], expected)
                self.assertEqual(case["value_reads"], 8)
                self.assertEqual(len(case["resolutions"]), 8)
                self.assertEqual(case["guard_checks"], 0 if policy == "uncached" else 8)
                self.assertEqual(case["mutation_count"], EXPECTED_MUTATIONS[schedule])
                self.assertEqual(
                    (
                        case["cache_hits"],
                        case["cache_misses"],
                        case["cache_entry_capacity"],
                    ),
                    EXPECTED_CACHE_COUNTS[schedule][policy],
                )
        churn = [row for row in report["cases"] if row["schedule"] == "shadow-churn"]
        self.assertEqual({row["name_probes"] for row in churn}, {20})
        self.assertEqual(
            next(
                row
                for row in report["cases"]
                if row["schedule"] == "value-edits" and row["policy"] == "conservative"
            )["weighted_cost"],
            270,
        )
        self.assertEqual(
            next(
                row
                for row in report["cases"]
                if row["schedule"] == "value-edits" and row["policy"] == "selective"
            )["weighted_cost"],
            46,
        )
        self.assertEqual(
            next(
                row
                for row in report["cases"]
                if row["schedule"] == "shadow-churn" and row["policy"] == "selective"
            )["weighted_cost"],
            230,
        )

    def test_adj_renderer_pins_two_exact_rows_and_separates_wrong_claim(self) -> None:
        report = render_report()
        dictionary, rulebook, query = render_from(report)
        self.assertIn("value_edit_probe_savings", dictionary)
        self.assertIn("selective_cache_always_saves", rulebook)
        self.assertIn("1991 revision", dictionary)
        self.assertIn("1991 revision", rulebook)
        self.assertIn("1991 revision", query)
        self.assertIn("observe churn_conservative_probes(20)", query)
        self.assertIn("? selective_cache_always_saves", query)
        self.assertIn("? shadow_churn_saves_zero", query)
        self.assertEqual(
            hashlib.sha256(report).hexdigest(),
            query.split('snapshot "')[1].split('"')[0],
        )

    def test_adj_renderer_rejects_mutated_or_duplicated_rows(self) -> None:
        document = json.loads(render_report())
        value_row = next(
            row
            for row in document["cases"]
            if row["schedule"] == "value-edits" and row["policy"] == "selective"
        )
        value_row["name_probes"] = 4
        with self.assertRaises(ValueError):
            render_from(
                (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()
            )

        with self.assertRaises(ValueError):
            render_from(
                render_report().replace(
                    b'"case_count": 12', b'"case_count": 12, "case_count": 12'
                )
            )

        document = json.loads(render_report())
        document["cases"].append(document["cases"][0])
        with self.assertRaises(ValueError):
            render_from(
                (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()
            )


if __name__ == "__main__":
    unittest.main()
