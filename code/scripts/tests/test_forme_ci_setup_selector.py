"""Forme host setup follows the exact closure executed by each build worker."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from forme_ci_setup_selector import (  # noqa: E402
    PlanSelectionError,
    required_setups,
    worker_packages,
)


class FormeCiSetupSelectorTests(unittest.TestCase):
    def test_unsharded_linux_worker_uses_affected_package_closure(self) -> None:
        plan = {
            "affected_packages": ["rust/logic-gates", "typescript/forme-sandbox-linux"]
        }
        selected = required_setups(
            plan, platform="linux", shard_index=-1, pr_shard=False, full_shard=False
        )
        self.assertTrue(selected["linux_cgroup_required"])

    def test_logic_gates_only_plan_does_not_select_forme_setup(self) -> None:
        plan = {"affected_packages": ["rust/logic-gates"]}
        selected = required_setups(
            plan, platform="linux", shard_index=-1, pr_shard=False, full_shard=False
        )
        self.assertFalse(selected["linux_cgroup_required"])

    def test_linux_pr_worker_uses_only_its_pr_shard_closure(self) -> None:
        plan = {
            "pr_sharding_selected": True,
            "pr_shards": [
                {"index": 0, "package_names": ["rust/logic-gates"]},
                {
                    "index": 1,
                    "package_names": [
                        "typescript/forme-sandbox-core",
                        "typescript/consumer",
                    ],
                },
            ],
        }
        self.assertFalse(
            required_setups(
                plan, platform="linux", shard_index=0, pr_shard=True, full_shard=False
            )["linux_cgroup_required"]
        )
        self.assertTrue(
            required_setups(
                plan, platform="linux", shard_index=1, pr_shard=True, full_shard=False
            )["linux_cgroup_required"]
        )

    def test_windows_pr_worker_selects_msvc_for_forme_package(self) -> None:
        plan = {
            "windows_pr_sharding_selected": True,
            "windows_pr_shards": [
                {"index": 0, "package_names": ["rust/logic-gates"]},
                {
                    "index": 1,
                    "package_names": [
                        "typescript/forme-sandbox-windows",
                        "typescript/consumer",
                    ],
                },
            ],
        }
        self.assertFalse(
            required_setups(
                plan, platform="windows", shard_index=0, pr_shard=True, full_shard=False
            )["windows_msvc_required"]
        )
        self.assertTrue(
            required_setups(
                plan, platform="windows", shard_index=1, pr_shard=True, full_shard=False
            )["windows_msvc_required"]
        )

    def test_unsharded_windows_worker_uses_windows_platform_override(self) -> None:
        plan = {
            "platform_overrides": {
                "windows": {"affected_packages": ["typescript/forme-sandbox-windows"]}
            }
        }
        self.assertTrue(
            required_setups(
                plan,
                platform="windows",
                shard_index=-1,
                pr_shard=False,
                full_shard=False,
            )["windows_msvc_required"]
        )

    def test_unsharded_platform_overrides_take_precedence(self) -> None:
        plan = {
            "affected_packages": ["typescript/forme-sandbox-linux"],
            "platform_overrides": {
                "linux": {"affected_packages": ["rust/logic-gates"]},
                "windows": {
                    "affected_packages": ["typescript/forme-sandbox-windows"]
                },
            },
        }
        self.assertFalse(
            required_setups(
                plan, platform="linux", shard_index=-1,
                pr_shard=False, full_shard=False,
            )["linux_cgroup_required"]
        )
        self.assertTrue(
            required_setups(
                plan, platform="windows", shard_index=-1,
                pr_shard=False, full_shard=False,
            )["windows_msvc_required"]
        )

    def test_null_unsharded_platform_closure_means_all_packages(self) -> None:
        plan = {
            "packages": [
                {"name": "typescript/forme-sandbox-linux"},
                {"name": "typescript/forme-sandbox-windows"},
                {"name": "rust/logic-gates"},
            ],
            "affected_packages": ["rust/logic-gates"],
            "platform_overrides": {
                "linux": {"affected_packages": None},
                "windows": {"affected_packages": None},
            },
        }
        self.assertTrue(
            required_setups(
                plan, platform="linux", shard_index=-1,
                pr_shard=False, full_shard=False,
            )["linux_cgroup_required"]
        )
        self.assertTrue(
            required_setups(
                plan, platform="windows", shard_index=-1,
                pr_shard=False, full_shard=False,
            )["windows_msvc_required"]
        )

    def test_missing_unsharded_affected_packages_fails_closed(self) -> None:
        with self.assertRaises(PlanSelectionError):
            worker_packages(
                {}, platform="linux", shard_index=-1,
                pr_shard=False, full_shard=False,
            )

    def test_absent_platform_override_falls_back_to_affected_packages(self) -> None:
        plan = {
            "affected_packages": ["typescript/forme-sandbox-linux"],
            "platform_overrides": {"windows": {"affected_packages": []}},
        }
        self.assertTrue(
            required_setups(
                plan, platform="linux", shard_index=-1,
                pr_shard=False, full_shard=False,
            )["linux_cgroup_required"]
        )

    def test_malformed_platform_override_object_fails_closed(self) -> None:
        for plan in (
            {"affected_packages": [], "platform_overrides": None},
            {"affected_packages": [], "platform_overrides": []},
            {"affected_packages": [], "platform_overrides": {"linux": None}},
            {"affected_packages": [], "platform_overrides": {"linux": []}},
        ):
            with self.subTest(plan=plan), self.assertRaises(PlanSelectionError):
                worker_packages(
                    plan, platform="linux", shard_index=-1,
                    pr_shard=False, full_shard=False,
                )

    def test_full_build_worker_uses_its_full_shard_closure(self) -> None:
        plan = {
            "shards": [
                {"index": 0, "package_names": ["rust/logic-gates"]},
                {"index": 1, "package_names": ["typescript/forme-sandbox-linux"]},
            ]
        }
        self.assertTrue(
            required_setups(
                plan, platform="linux", shard_index=1, pr_shard=False, full_shard=True
            )["linux_cgroup_required"]
        )
        self.assertEqual(
            worker_packages(
                plan, platform="linux", shard_index=0, pr_shard=False, full_shard=True
            ),
            {"rust/logic-gates"},
        )

    def test_missing_or_malformed_selected_shard_fails_closed(self) -> None:
        malformed = {"pr_sharding_selected": True, "pr_shards": [{"index": 0}]}
        with self.assertRaises(PlanSelectionError):
            worker_packages(
                malformed,
                platform="linux",
                shard_index=0,
                pr_shard=True,
                full_shard=False,
            )
        with self.assertRaises(PlanSelectionError):
            worker_packages(
                {"pr_sharding_selected": True, "pr_shards": []},
                platform="linux",
                shard_index=0,
                pr_shard=True,
                full_shard=False,
            )

    def test_worker_and_plan_sharding_markers_must_agree(self) -> None:
        with self.assertRaises(PlanSelectionError):
            worker_packages(
                {"pr_sharding_selected": True, "pr_shards": []},
                platform="linux",
                shard_index=-1,
                pr_shard=False,
                full_shard=False,
            )


if __name__ == "__main__":
    unittest.main()
