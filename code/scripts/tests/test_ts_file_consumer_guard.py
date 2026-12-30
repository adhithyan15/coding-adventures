"""Real-Git controls for the directed-graph source-consumer metadata ratchet."""

from __future__ import annotations

import json
import random
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ts_file_consumer_guard as guard  # noqa: E402

ANCHOR = "code/packages/typescript/directed-graph"
MIDDLE = "code/packages/typescript/cli-builder"
ROOT = "code/programs/typescript/unix-tools"
LEAF_INSTALL = "npm ci --prefix ../../../packages/typescript/directed-graph"
MID_INSTALL = "npm ci --prefix ../../../packages/typescript/cli-builder"


def run(root: Path, *args: str) -> str:
    p = subprocess.run(
        ["git", *args], cwd=root, capture_output=True, text=True, check=False
    )
    if p.returncode:
        raise AssertionError(f"git {args}: {p.stderr}")
    return p.stdout.strip()


class Fixture:
    def __init__(self, root: Path) -> None:
        self.root = root
        run(root, "init", "-q")
        run(root, "config", "user.name", "Test")
        run(root, "config", "user.email", "test@example.invalid")
        self.write_json(
            ANCHOR + "/package.json", {"name": "directed-graph", "main": "src/index.ts"}
        )
        self.write_json(
            MIDDLE + "/package.json",
            {
                "name": "cli-builder",
                "main": "src/index.ts",
                "dependencies": {"directed-graph": "file:../directed-graph"},
            },
        )
        self.write_json(
            ROOT + "/package.json",
            {
                "name": "unix-tools",
                "dependencies": {
                    "cli-builder": "file:../../../packages/typescript/cli-builder"
                },
            },
        )
        self.write(ANCHOR + "/BUILD", "npm ci\n")
        self.write(MIDDLE + "/BUILD", "npm ci --prefix ../directed-graph\nnpm ci\n")
        self.write(ROOT + "/BUILD", LEAF_INSTALL + "\n" + MID_INSTALL + "\nnpm ci\n")
        self.base = self.commit("clean baseline")

    def write(self, path: str, value: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(value, encoding="utf-8")

    def write_json(self, path: str, value: dict) -> None:
        self.write(path, json.dumps(value, indent=2) + "\n")

    def commit(self, message: str) -> str:
        run(self.root, "add", "-A")
        run(self.root, "commit", "-q", "-m", message)
        return run(self.root, "rev-parse", "HEAD")

    def new(self) -> set[str]:
        return guard.check(self.root, self.base)[2]


class TestConsumerGuard(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.fixture = Fixture(Path(self.tmp.name))

    def assert_new(self, kind: str) -> None:
        found = self.fixture.new()
        self.assertTrue(any(item.endswith(kind) for item in found), sorted(found))

    def test_clean_transitive_install_and_windows_fallback(self) -> None:
        before, after, new = guard.check(self.fixture.root, self.fixture.base)
        self.assertEqual((len(before), len(after), new), (0, 0, set()))

    def test_missing_transitive_install(self) -> None:
        self.fixture.write(ROOT + "/BUILD", MID_INSTALL + "\nnpm ci\n")
        self.fixture.commit("omit leaf")
        self.assert_new("missing-install")

    def test_wrong_leaf_to_root_order(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD", MID_INSTALL + "\n" + LEAF_INSTALL + "\nnpm ci\n"
        )
        self.fixture.commit("reverse order")
        self.assert_new("wrong-order")

    def test_comment_and_echo_are_not_installs(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD",
            "# "
            + LEAF_INSTALL
            + "\necho "
            + LEAF_INSTALL
            + "\n"
            + MID_INSTALL
            + "\nnpm ci\n",
        )
        self.fixture.commit("fake install")
        self.assert_new("missing-install")

    def test_dist_only_entry_without_provider_build(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {"name": "directed-graph", "main": "dist/index.js"},
        )
        self.fixture.commit("dist-only entry")
        self.assert_new("dist-unbuilt")

    def test_source_export_overrides_unused_dist_main(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {
                "name": "directed-graph",
                "main": "dist/index.js",
                "exports": {
                    ".": {"import": "./src/index.ts", "default": "./dist/index.js"}
                },
            },
        )
        self.fixture.commit("source condition")
        self.assertEqual(self.fixture.new(), set())

    def test_dist_entry_with_provider_build_before_consumer(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {"name": "directed-graph", "main": "dist/index.js"},
        )
        self.fixture.write(
            MIDDLE + "/BUILD",
            "npm ci --prefix ../directed-graph\nnpm run build --prefix ../directed-graph\nnpm ci\n",
        )
        self.fixture.write(
            ROOT + "/BUILD",
            LEAF_INSTALL
            + "\nnpm run build --prefix ../../../packages/typescript/directed-graph\n"
            + MID_INSTALL
            + "\nnpm ci\n",
        )
        self.fixture.commit("build provider")
        self.assertEqual(self.fixture.new(), set())

    def test_windows_override_is_checked_independently(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD_windows", MID_INSTALL + "\n" + LEAF_INSTALL + "\nnpm ci\n"
        )
        self.fixture.commit("wrong Windows order")
        self.assertTrue(
            any(
                item.startswith("windows|") and item.endswith("wrong-order")
                for item in self.fixture.new()
            )
        )

    def test_new_downstream_consumer_joins_dynamic_closure(self) -> None:
        newcomer = "code/programs/typescript/new-tools"
        self.fixture.write_json(
            newcomer + "/package.json",
            {
                "name": "new-tools",
                "dependencies": {"unix-tools": "file:../unix-tools"},
            },
        )
        self.fixture.write(newcomer + "/BUILD", "npm ci\n")
        self.fixture.commit("new downstream consumer")
        self.assertTrue(
            any(
                newcomer in item and item.endswith("missing-install")
                for item in self.fixture.new()
            )
        )

    def test_new_downstream_consumer_without_build_fails_closed(self) -> None:
        newcomer = "code/programs/typescript/new-tools"
        self.fixture.write_json(
            newcomer + "/package.json",
            {
                "name": "new-tools",
                "dependencies": {"unix-tools": "file:../unix-tools"},
            },
        )
        self.fixture.commit("new consumer without BUILD")
        findings = self.fixture.new()
        self.assertIn(f"linux|{newcomer}|missing-front", findings)
        self.assertIn(f"windows|{newcomer}|missing-front", findings)

    def test_unchanged_legacy_violation_survives_comment_edit(self) -> None:
        self.fixture.write(ROOT + "/BUILD", MID_INSTALL + "\nnpm ci\n")
        self.fixture.base = self.fixture.commit("legacy omission")
        self.fixture.write(
            ROOT + "/BUILD", MID_INSTALL + "\nnpm ci\n# unrelated comment\n"
        )
        self.fixture.commit("comment only")
        self.assertEqual(self.fixture.new(), set())

    def test_baseline_repair_removes_violation(self) -> None:
        self.fixture.write(ROOT + "/BUILD", MID_INSTALL + "\nnpm ci\n")
        self.fixture.base = self.fixture.commit("legacy omission")
        self.fixture.write(
            ROOT + "/BUILD", LEAF_INSTALL + "\n" + MID_INSTALL + "\nnpm ci\n"
        )
        self.fixture.commit("repair")
        before, after, new = guard.check(self.fixture.root, self.fixture.base)
        self.assertGreater(len(before), len(after))
        self.assertEqual(new, set())

    def test_own_build_without_install_is_load_boundary(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD",
            "npm run build\n" + LEAF_INSTALL + "\n" + MID_INSTALL + "\n",
        )
        self.fixture.commit("build before prerequisites")
        self.assert_new("late-install")

    def test_unsupported_legacy_line_key_survives_comment_edit(self) -> None:
        source = LEAF_INSTALL + " && npm run build\n" + MID_INSTALL + "\nnpm ci\n"
        self.fixture.write(ROOT + "/BUILD", source)
        self.fixture.base = self.fixture.commit("unsupported baseline")
        self.fixture.write(ROOT + "/BUILD", source + "# unrelated comment\n")
        self.fixture.commit("comment only")
        self.assertEqual(self.fixture.new(), set())

    def test_unknown_executable_before_install_fails_closed(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD",
            "custom-loader ../directed-graph\n"
            + LEAF_INSTALL
            + "\n"
            + MID_INSTALL
            + "\nnpm ci\n",
        )
        self.fixture.commit("unknown loader")
        self.assertTrue(any("|unsupported|" in item for item in self.fixture.new()))

    def test_dist_build_after_intermediate_install_is_too_late(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {"name": "directed-graph", "main": "dist/index.js"},
        )
        self.fixture.write(
            MIDDLE + "/BUILD",
            "npm ci --prefix ../directed-graph\nnpm run build --prefix ../directed-graph\nnpm ci\n",
        )
        self.fixture.write(
            ROOT + "/BUILD",
            LEAF_INSTALL
            + "\n"
            + MID_INSTALL
            + "\nnpm run build --prefix ../../../packages/typescript/directed-graph\nnpm ci\n",
        )
        self.fixture.commit("late provider build")
        self.assert_new("dist-unbuilt-before-dependent")

    def test_node_condition_precedes_import_when_listed_first(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {
                "name": "directed-graph",
                "main": "src/index.ts",
                "exports": {
                    ".": {"node": "./dist/index.js", "import": "./src/index.ts"}
                },
            },
        )
        self.fixture.commit("node condition first")
        self.assert_new("dist-unbuilt")

    def test_missing_history_fails_closed(self) -> None:
        with self.assertRaises(guard.GuardError):
            guard.check(self.fixture.root, "refs/does-not-exist")

    def test_hosted_pr_uses_synthetic_merge_first_parent(self) -> None:
        self.fixture.write_json(
            ANCHOR + "/package.json",
            {"name": "directed-graph", "main": "dist/index.js"},
        )
        candidate = self.fixture.commit("candidate dist entry")
        tree = run(self.fixture.root, "rev-parse", candidate + "^{tree}")
        merge = run(
            self.fixture.root,
            "commit-tree",
            tree,
            "-p",
            self.fixture.base,
            "-p",
            candidate,
            "-m",
            "synthetic PR merge",
        )
        event = self.fixture.root / "event.json"
        event.write_text(
            json.dumps({"pull_request": {"base": {"sha": self.fixture.base}}})
        )
        env = {
            "GITHUB_ACTIONS": "true",
            "GITHUB_EVENT_NAME": "pull_request",
            "GITHUB_EVENT_PATH": str(event),
        }
        self.assertEqual(
            guard.hosted_base(self.fixture.root, merge, None, env), self.fixture.base
        )
        self.assertTrue(
            any(
                v.endswith("dist-unbuilt")
                for v in guard.check(self.fixture.root, self.fixture.base, merge)[2]
            )
        )
        event.write_text(json.dumps({"pull_request": {"base": {"sha": candidate}}}))
        with self.assertRaisesRegex(guard.GuardError, "first parent"):
            guard.hosted_base(self.fixture.root, merge, None, env)

    def test_hosted_push_and_schedule_bases(self) -> None:
        self.fixture.write(
            ROOT + "/BUILD",
            LEAF_INSTALL + "\n" + MID_INSTALL + "\nnpm ci\n# candidate\n",
        )
        candidate = self.fixture.commit("candidate")
        event = self.fixture.root / "event.json"
        event.write_text(json.dumps({"before": self.fixture.base}))
        env = {
            "GITHUB_ACTIONS": "true",
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_EVENT_PATH": str(event),
            "GITHUB_REF": "refs/heads/main",
        }
        self.assertEqual(
            guard.hosted_base(self.fixture.root, candidate, None, env),
            self.fixture.base,
        )
        event.write_text(json.dumps({"before": "0" * 40}))
        with self.assertRaisesRegex(guard.GuardError, "nonzero"):
            guard.hosted_base(self.fixture.root, candidate, None, env)
        env["GITHUB_EVENT_NAME"] = "schedule"
        self.assertEqual(
            guard.hosted_base(self.fixture.root, candidate, None, env),
            self.fixture.base,
        )
        env["GITHUB_EVENT_NAME"] = "workflow_dispatch"
        self.assertEqual(
            guard.hosted_base(self.fixture.root, candidate, None, env),
            self.fixture.base,
        )
        env["GITHUB_REF"] = "refs/heads/feature"
        with self.assertRaisesRegex(guard.GuardError, "only on main"):
            guard.hosted_base(self.fixture.root, candidate, None, env)

    def test_hosted_missing_event_and_explicit_base_fail(self) -> None:
        with self.assertRaisesRegex(guard.GuardError, "missing trusted"):
            guard.hosted_base(self.fixture.root, "HEAD", None, {})
        with self.assertRaisesRegex(guard.GuardError, "cannot choose"):
            guard.hosted_base(
                self.fixture.root, "HEAD", self.fixture.base, {"GITHUB_ACTIONS": "true"}
            )

    def test_seeded_small_dag_replay_against_independent_order(self) -> None:
        # The oracle is Kahn's ready-set algorithm, separate from the
        # production depth-first closure and BUILD event parser.  Seeds and
        # package count are fixed so every failure can be replayed.
        for seed in range(8):
            with self.subTest(seed=seed), tempfile.TemporaryDirectory() as directory:
                fixture = Fixture(Path(directory))
                rng = random.Random(24083 + seed)
                nodes = [f"code/packages/typescript/dag-{index}" for index in range(4)]
                deps = {}
                for index, node in enumerate(nodes):
                    choices = {ANCHOR}
                    if index:
                        choices.add(nodes[index - 1])
                    choices.update(older for older in nodes[:index] if rng.randrange(2))
                    deps[node] = choices
                    fixture.write_json(
                        node + "/package.json",
                        {
                            "name": f"dag-{index}",
                            "dependencies": {
                                name.rsplit("/", 1)[-1]: "file:../"
                                + name.rsplit("/", 1)[-1]
                                for name in sorted(choices)
                            },
                        },
                    )
                # Independent model: remove only nodes whose declared
                # prerequisites are already in the emitted prefix.
                for node in nodes:
                    reachable = {ANCHOR, *nodes[: nodes.index(node)]}
                    emitted = []
                    while reachable:
                        ready = sorted(
                            x for x in reachable if deps.get(x, set()) <= set(emitted)
                        )
                        self.assertTrue(ready)
                        selected = ready[0]
                        emitted.append(selected)
                        reachable.remove(selected)
                    fixture.write(
                        node + "/BUILD",
                        "".join(
                            "npm ci --prefix ../" + item.rsplit("/", 1)[-1] + "\n"
                            for item in emitted
                        )
                        + "npm ci\n",
                    )
                clean = fixture.commit(f"DAG seed {seed}")
                self.assertEqual(
                    guard.check(fixture.root, fixture.base, clean)[2], set()
                )
                target = nodes[-1]
                lines = (fixture.root / target / "BUILD").read_text().splitlines()
                anchor_at = next(
                    i for i, line in enumerate(lines) if "../directed-graph" in line
                )
                first_other = next(
                    i for i, line in enumerate(lines) if "../dag-0" in line
                )
                lines[anchor_at], lines[first_other] = (
                    lines[first_other],
                    lines[anchor_at],
                )
                fixture.write(target + "/BUILD", "\n".join(lines) + "\n")
                fixture.commit(f"bad DAG seed {seed}")
                self.assertTrue(
                    any(
                        v.endswith("wrong-order")
                        for v in guard.check(fixture.root, clean)[2]
                    )
                )


if __name__ == "__main__":
    unittest.main()
