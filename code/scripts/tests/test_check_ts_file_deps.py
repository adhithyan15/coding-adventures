"""Tests for code/scripts/check_ts_file_deps.py (CI-S24).

Most tests hand the analysis a dictionary posing as a repository.  The rules
are shown with a tiny chain::

    app  -->  mid  -->  leaf        (each arrow is a `file:` dependency)

so the only correct install order is leaf, mid, app.  The last group drives the
git adapters and the command line against a throwaway repository.
"""

from __future__ import annotations

import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_ts_file_deps as gate

ROOT = "code/packages/typescript"
APP, MID, LEAF = f"{ROOT}/app", f"{ROOT}/mid", f"{ROOT}/leaf"

GOOD = """\
npm ci --prefix ../leaf --silent
(cd ../mid && npm ci --quiet)
npm ci --quiet
npm test
"""
GOOD_WINDOWS = """\
cd ..\\leaf && call npm ci --silent
cd ..\\mid && call npm ci --silent
call npm ci --silent && call npm test
"""


class FakeSnapshot:
    def __init__(self, contents: dict[str, str]) -> None:
        self.contents = contents

    def files(self) -> list[str]:
        return list(self.contents)

    def read(self, path: str) -> str:
        return self.contents[path]


def manifest(*deps: str, dev: tuple[str, ...] = (), **extra: object) -> str:
    data: dict[str, object] = {"main": "src/index.ts", **extra}
    data["dependencies"] = {f"@x/{d}": f"file:../{d}" for d in deps}
    data["devDependencies"] = {f"@x/{d}": f"file:../{d}" for d in dev}
    data["dependencies"]["registry"] = "^1.0.0"
    return json.dumps(data)


def chain(build: str = GOOD, **overrides: str) -> dict[str, str]:
    contents = {
        f"{APP}/package.json": manifest("mid"),
        f"{APP}/BUILD": build,
        f"{MID}/package.json": manifest("leaf"),
        f"{LEAF}/package.json": manifest(),
    }
    contents.update(overrides)
    return contents


def keys(contents: dict[str, str]) -> list[str]:
    """``kind BUILD-name subject`` with the common prefix removed."""
    return [
        v.key.replace(ROOT + "/", "")
        for v in gate.find_violations(FakeSnapshot(contents))
    ]


DIST = {"exports": {".": {"development": "./src/index.ts",
                          "import": "./dist/index.js"}}}


def dist_chain(build: str) -> dict[str, str]:
    return chain(build, **{f"{LEAF}/package.json": manifest(**DIST)})


class InstallRules(unittest.TestCase):
    def test_leaf_to_root_passes(self) -> None:
        self.assertEqual(keys(chain()), [])

    def test_missing_install_of_a_transitive_dependency(self) -> None:
        build = "cd ../mid && npm ci\nnpm ci\nnpm test\n"
        self.assertEqual(keys(chain(build)), ["missing-install BUILD leaf"])

    def test_a_mention_is_not_an_install(self) -> None:
        for line in (
            "# npm ci --prefix ../leaf",
            "echo npm ci --prefix ../leaf",
            "echo 'cd ../leaf && npm ci'",
            "python3 check.py ../leaf",
            "cd ../leaf && npm test",
            "npm ci -g npm@11.0.0 --prefix ../leaf",
            "npm install --no-save left-pad@1.0.0 --prefix ../leaf",
            "cd ../leaf && echo 'unbalanced",
        ):
            with self.subTest(line=line):
                build = f"{line}\nnpm ci --prefix ../mid\nnpm ci\n"
                self.assertEqual(keys(chain(build)), ["missing-install BUILD leaf"])

    def test_wrong_order(self) -> None:
        build = "npm ci --prefix=../mid\nnpm ci --prefix ../leaf\nnpm ci\nnpm test\n"
        self.assertEqual(keys(chain(build)), ["install-order BUILD mid>leaf"])

    def test_install_after_own_step_is_late(self) -> None:
        build = "npm ci --prefix ../leaf\nnpm ci\nnpm ci --prefix ../mid\nnpm test\n"
        self.assertEqual(keys(chain(build)), ["late-install BUILD mid"])

    def test_cd_back_and_pushd(self) -> None:
        for build in (
            "cd ../leaf && npm ci && cd - && cd ../mid && npm ci && cd - && npm ci\n",
            "pushd ../leaf && npm ci && popd && pushd ../mid && npm ci && popd && popd\nnpm ci\n",
        ):
            with self.subTest(build=build):
                self.assertEqual(keys(chain(build)), [])

    def test_a_cd_does_not_carry_to_the_next_line(self) -> None:
        build = "cd ../leaf\nnpm ci\nnpm ci --prefix ../mid\nnpm ci\n"
        self.assertIn("missing-install BUILD leaf", keys(chain(build)))

    def test_shell_wrappers_keywords_and_redirects(self) -> None:
        build = (
            'bash -c "cd ../leaf && npm ci"\n'
            "while ! mkdir /tmp/l 2>/dev/null; do sleep 1; done; "
            "(cd ../mid && CI=1 npm ci >/dev/null 2>&1); exit $?\n"
            "npm ci\n"
        )
        self.assertEqual(keys(chain(build)), [])

    def test_nesting_is_bounded(self) -> None:
        line = "npm ci"
        for _ in range(gate.MAX_SHELL_DEPTH + 2):
            line = "sh -c " + json.dumps(line)
        self.assertEqual(gate.line_events(line, APP, windows=False), [])

    def test_dev_dependencies_are_walked(self) -> None:
        contents = chain(**{f"{MID}/package.json": manifest("leaf", dev=("tool",)),
                            f"{ROOT}/tool/package.json": manifest()})
        self.assertEqual(keys(contents), ["missing-install BUILD tool"])

    def test_optional_and_peer_dependencies_are_walked(self) -> None:
        for section in ("optionalDependencies", "peerDependencies"):
            with self.subTest(section=section):
                mid = json.dumps({section: {"x": "file:../leaf"}})
                contents = chain(
                    "npm ci --prefix ../mid\nnpm ci\n",
                    **{f"{MID}/package.json": mid},
                )
                self.assertEqual(keys(contents), ["missing-install BUILD leaf"])

    def test_odd_scripts_and_very_deep_exports(self) -> None:
        leaf = manifest(scripts=7)
        self.assertEqual(keys(chain(**{f"{LEAF}/package.json": leaf})), [])
        exports: object = "./dist/i.js"
        for _ in range(100_000):
            exports = [exports]

        class Deep(gate.Manifests):
            def get(self, directory: str) -> dict:
                return {"exports": exports}

        manifests = Deep(FakeSnapshot({}))
        with self.assertRaises(gate.CheckError):
            manifests.built_entry(LEAF)

    def test_dependency_without_a_manifest(self) -> None:
        contents = chain()
        del contents[f"{LEAF}/package.json"]
        self.assertEqual(keys(contents), ["unresolved-dependency BUILD leaf"])

    def test_a_cycle_has_no_order(self) -> None:
        contents = chain(**{f"{LEAF}/package.json": manifest("mid")})
        self.assertEqual(keys(contents), [])

    def test_no_dependencies_no_opinion(self) -> None:
        contents = {f"{LEAF}/package.json": manifest(), f"{LEAF}/BUILD": "true\n"}
        self.assertEqual(keys(contents), [])

    def test_only_typescript_trees_with_a_manifest_are_consumers(self) -> None:
        contents = chain("npm ci\n")
        contents["code/packages/python/x/BUILD"] = "npm ci\n"
        contents[f"{ROOT}/bare/BUILD"] = "npm ci\n"
        builds = {v.build for v in gate.find_violations(FakeSnapshot(contents))}
        self.assertEqual(builds, {f"{APP}/BUILD"})

    def test_bad_manifest_is_an_error(self) -> None:
        for text in ("{", "[]"):
            with self.subTest(text=text), self.assertRaises(gate.CheckError):
                keys(chain(**{f"{LEAF}/package.json": text}))


class Windows(unittest.TestCase):
    def test_both_correct(self) -> None:
        self.assertEqual(keys(chain(**{f"{APP}/BUILD_windows": GOOD_WINDOWS})), [])

    def test_divergence_is_reported_against_the_windows_file(self) -> None:
        windows = "cd ..\\mid && call npm ci\ncall npm ci && call npm test\n"
        self.assertEqual(
            keys(chain(**{f"{APP}/BUILD_windows": windows})),
            ["missing-install BUILD_windows leaf"],
        )

    def test_cmd_parentheses_do_not_restore_the_directory(self) -> None:
        line = "(cd ../leaf && npm ci) && npm ci"
        sh = gate.line_events(line, APP, windows=False)
        cmd = gate.line_events(line, APP, windows=True)
        self.assertEqual([e.directory for e in sh], [LEAF, APP])
        self.assertEqual([e.directory for e in cmd], [LEAF, LEAF])

    def test_if_exist_guard_and_cd_d(self) -> None:
        line = "if not exist ..\\leaf\\dist\\index.js (cd /d ..\\leaf && call npx tsc)"
        events = gate.line_events(line, APP, windows=True)
        self.assertEqual(events, [gate.Event("build", LEAF)])


class Commands(unittest.TestCase):
    def events(self, line: str) -> list[tuple[str, str]]:
        return [(e.action, e.directory.removeprefix(ROOT + "/"))
                for e in gate.line_events(line, APP, windows=False)]

    def test_table(self) -> None:
        cases = {
            "npm ci": [("install", "app")],
            "npm i": [("install", "app")],
            "npm.cmd ci --prefix=../leaf": [("install", "leaf")],
            "npm run build --prefix ../leaf": [("build", "leaf")],
            "npm run build:lib": [("build", "app")],
            "npm run lint": [("run", "app")],
            "npm test": [("run", "app")],
            "npm exec --offline -- tsc": [("build", "app")],
            "npm exec --offline -- vitest run": [("run", "app")],
            "npm --version": [],
            "npm audit": [],
            "npx tsc": [("build", "app")],
            "npx tsc --noEmit": [("run", "app")],
            "npx tsc -p ../leaf/tsconfig.json": [("build", "leaf")],
            "npx tsc --project ../leaf": [("build", "leaf")],
            "npx tsc --project tsconfig.json": [("build", "app")],
            "npx --prefix . vite build": [("build", "app")],
            "npx vitest run": [("run", "app")],
            "npx --yes": [],
            "tsc -b": [("build", "app")],
            "vitest run": [("run", "app")],
            "node node_modules/typescript/bin/tsc": [("build", "app")],
            "node --test tests/a.js": [("run", "app")],
            "node -e \"1\"": [],
            "cargo build": [],
            "X=1": [],
            "cd": [],
            "": [],
        }
        for line, expected in cases.items():
            with self.subTest(line=line):
                self.assertEqual(self.events(line), expected)

    def test_starlark_installs_only_itself(self) -> None:
        build = '# c\nload("x.star", "ts_library")\nts_library(deps = ["typescript/leaf"])\n'
        self.assertEqual(
            keys(chain(build)),
            ["missing-install BUILD leaf", "missing-install BUILD mid"],
        )
        node = gate.build_events(build + 'ts_library(test_runner = "node")', APP, "BUILD")
        self.assertEqual([e.action for e in node], ["install", "build", "run"])


class BuiltEntry(unittest.TestCase):
    BASE = "npm ci --prefix ../leaf\nnpm ci --prefix ../mid\n"

    def test_dist_only_entry_with_a_consumer_that_never_builds(self) -> None:
        build = self.BASE + "npm ci\nnpm test\n"
        self.assertEqual(keys(dist_chain(build)), ["unbuilt-entry BUILD leaf"])

    def test_built_before_loading(self) -> None:
        for line in ("npm run build --prefix ../leaf", "cd ../leaf && npx tsc"):
            with self.subTest(line=line):
                build = self.BASE + f"{line}\nnpm ci\nnpm test\n"
                self.assertEqual(keys(dist_chain(build)), [])

    def test_built_after_own_install_but_before_own_load_is_fine(self) -> None:
        build = self.BASE + "npm ci\nnpm run build --prefix ../leaf\nnpm test\n"
        self.assertEqual(keys(dist_chain(build)), [])

    def test_built_after_the_tests_is_too_late(self) -> None:
        build = self.BASE + "npm ci\nnpm test\nnpm run build --prefix ../leaf\n"
        self.assertEqual(keys(dist_chain(build)), ["unbuilt-entry BUILD leaf"])

    def test_a_type_check_does_not_build(self) -> None:
        build = self.BASE + "cd ../leaf && npx tsc --noEmit\nnpm ci\nnpm test\n"
        self.assertEqual(keys(dist_chain(build)), ["unbuilt-entry BUILD leaf"])

    def test_prepare_script_builds_on_install(self) -> None:
        leaf = manifest(**DIST, scripts={"prepare": "tsc"})
        build = self.BASE + "npm ci\nnpm test\n"
        self.assertEqual(keys(chain(build, **{f"{LEAF}/package.json": leaf})), [])
        skipped = build.replace("../leaf", "../leaf --ignore-scripts")
        self.assertEqual(
            keys(chain(skipped, **{f"{LEAF}/package.json": leaf})),
            ["unbuilt-entry BUILD leaf"],
        )

    def test_a_tracked_output_file_needs_no_build(self) -> None:
        contents = dist_chain(GOOD)
        contents[f"{LEAF}/dist/index.js"] = ""
        self.assertEqual(keys(contents), [])

    def test_which_entries_are_build_output(self) -> None:
        output = [
            {"main": "dist/index.js"},
            {"main": "./lib/index.js"},
            {"main": "build/index.js"},
            {"main": "dist-electron/main.js"},
            {"exports": "./dist/index.js"},
            {"exports": {"import": "./dist/index.js"}},
            {"exports": {".": [{"default": "./out/i.js"}]}},
            {"exports": {".": {"node": {"import": "./dist/i.js"}}}},
        ]
        source = [
            {},
            {"main": "src/index.ts"},
            {"main": "index.js"},
            {"main": "../elsewhere.js"},
            # exports hides main; no "." means nothing to import
            {"main": "dist/i.js", "exports": {"./sub": "./dist/sub.js"}},
            # first matching key wins
            {"exports": {".": {"default": "./src/i.ts", "import": "./dist/i.js"}}},
            {"exports": {".": {"require": "./dist/i.cjs"}}},
            {"exports": {".": []}},
        ]
        for expected, group in ((True, output), (False, source)):
            for package in group:
                with self.subTest(package=package):
                    snapshot = FakeSnapshot(
                        {f"{LEAF}/package.json": json.dumps(package)}
                    )
                    self.assertIs(gate.Manifests(snapshot).built_entry(LEAF), expected)

    def test_a_missing_manifest_has_no_entry(self) -> None:
        self.assertFalse(gate.Manifests(FakeSnapshot({})).built_entry(LEAF))


class Ratchet(unittest.TestCase):
    VIOLATION = gate.Violation(f"{APP}/BUILD", "missing-install", LEAF)
    ENTRY = (APP, VIOLATION.key)

    def test_listed_passes_unlisted_fails(self) -> None:
        self.assertEqual(gate.ratchet([self.VIOLATION], {self.ENTRY}), [])
        [problem] = gate.ratchet([self.VIOLATION], set())
        self.assertTrue(problem.startswith("NEW "))

    def test_stale_entries_fail(self) -> None:
        [problem] = gate.ratchet([], {self.ENTRY})
        self.assertIn("STALE", problem)
        self.assertIn("packages--typescript--app.json", problem)

    def test_may_not_grow_against_the_base_ref(self) -> None:
        [problem] = gate.ratchet([self.VIOLATION], {self.ENTRY}, set())
        self.assertTrue(problem.startswith("GREW "))
        self.assertEqual(gate.ratchet([self.VIOLATION], {self.ENTRY}, {self.ENTRY}), [])
        # shrinking is free
        self.assertEqual(gate.ratchet([], set(), {self.ENTRY}), [])

    def shard(self, text: str, path: str | None = None) -> FakeSnapshot:
        return FakeSnapshot({path or gate.shard_path(APP): text, "README.md": ""})

    def test_shard_round_trip(self) -> None:
        snapshot = self.shard(gate.shard_text(APP, [self.VIOLATION.key]))
        self.assertEqual(gate.load_baseline(snapshot), {self.ENTRY})

    def test_shards_do_not_depend_on_input_order(self) -> None:
        self.assertEqual(
            gate.shard_text(APP, ["b", "a"]), gate.shard_text(APP, ["a", "b"])
        )
        contents = chain("npm ci\n")
        backwards = dict(reversed(list(contents.items())))
        self.assertEqual(
            gate.find_violations(FakeSnapshot(contents)),
            gate.find_violations(FakeSnapshot(backwards)),
        )

    def test_advice_names_the_command_only_where_it_helps(self) -> None:
        new = "\n".join(gate.advice(["NEW a: k"]))
        self.assertIn("Do not baseline", new)
        self.assertNotIn(gate.REGENERATE, new)
        stale = "\n".join(gate.advice(["STALE a: k"]))
        self.assertIn(gate.REGENERATE, stale)
        self.assertNotIn("after fixing", stale)
        both = "\n".join(gate.advice(["NEW a: k", "STALE a: k", "GREW a: k"]))
        self.assertIn("after fixing", both)

    def test_malformed_shards_are_errors(self) -> None:
        good = {"schema": 1, "consumer": APP, "violations": ["a"]}
        bad = [
            "{", "[]",
            json.dumps({**good, "schema": 2}),
            json.dumps({**good, "consumer": MID}),
            json.dumps({**good, "consumer": 3}),
            json.dumps({**good, "violations": []}),
            json.dumps({**good, "violations": ["b", "a"]}),
            json.dumps({**good, "violations": [1]}),
            json.dumps({"schema": 1}),
        ]
        for text in bad:
            with self.subTest(text=text), self.assertRaisesRegex(
                gate.CheckError, "--write-baseline"
            ):
                gate.load_baseline(self.shard(text))


class CommandLine(unittest.TestCase):
    """The adapters and ``main`` against a real, throwaway git repository."""

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q")
        for path, text in chain("npm ci --prefix ../mid\nnpm ci\nnpm test\n").items():
            self.write(path, text)
        self.commit()

    def git(self, *args: str) -> None:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"]
        subprocess.run(["git", *identity, *args], cwd=self.root, check=True,
                       capture_output=True)

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-qm", "x", "--allow-empty")

    def run_gate(self, *args: str) -> tuple[int, str]:
        out, err = io.StringIO(), io.StringIO()
        code = gate.main(["--root", str(self.root), *args], out, err)
        return code, out.getvalue() + err.getvalue()

    def test_report_write_check_and_shrink(self) -> None:
        code, text = self.run_gate("--report")
        self.assertEqual(code, 0)
        self.assertIn("missing-install 1", text)
        self.assertEqual(self.run_gate()[0], 1)

        self.assertEqual(self.run_gate("--write-baseline")[0], 0)
        self.git("add", "-A")
        # HEAD predates the gate: the bootstrap case, nothing to compare with.
        self.assertEqual(self.run_gate("--base-ref", "HEAD")[0], 0)
        self.write(gate.GATE_SCRIPT, "")  # from here on, the ref has the gate
        self.commit()
        self.assertEqual(self.run_gate()[0], 0)
        self.assertEqual(self.run_gate("--base-ref", "HEAD")[0], 0)

        # A second violation cannot be bought by editing the baseline.
        self.write(f"{APP}/BUILD", "npm ci\nnpm test\n")
        self.run_gate("--write-baseline")
        self.git("add", "-A")
        code, text = self.run_gate("--base-ref", "HEAD")
        self.assertEqual(code, 1)
        self.assertIn("GREW", text)

        # Fixing everything leaves a stale shard until it is deleted.
        self.write(f"{APP}/BUILD", GOOD)
        code, text = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("STALE", text)
        self.assertIn(gate.REGENERATE, text)
        self.run_gate("--write-baseline")
        self.git("add", "-A")
        self.assertEqual(self.run_gate("--base-ref", "HEAD")[0], 0)
        self.assertEqual(list((self.root / gate.BASELINE_DIR).glob("*.json")), [])

    def test_an_empty_baseline_at_the_base_still_ratchets(self) -> None:
        self.write(f"{APP}/BUILD", GOOD)
        self.write(gate.GATE_SCRIPT, "")
        self.commit()  # the gate exists and every violation is fixed
        self.write(f"{APP}/BUILD", "npm ci\nnpm test\n")
        self.assertEqual(self.run_gate("--write-baseline")[0], 0)
        self.git("add", "-A")
        code, text = self.run_gate("--base-ref", "HEAD")
        self.assertEqual(code, 1)
        self.assertIn("GREW", text)

    def test_no_gate_at_the_base_is_the_bootstrap_case(self) -> None:
        self.run_gate("--write-baseline")
        self.git("add", "-A")
        self.assertEqual(self.run_gate("--base-ref", "HEAD")[0], 0)

    def outside(self) -> Path:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        victim = Path(directory.name) / "victim.json"
        victim.write_text("precious", encoding="utf-8")
        return victim

    def assert_refused(self, victim: Path) -> None:
        code, text = self.run_gate("--write-baseline")
        self.assertEqual(code, 2, text)
        self.assertIn("nothing was written", text)
        self.assertEqual(victim.read_text("utf-8"), "precious")
        self.assertEqual(list(victim.parent.iterdir()), [victim])

    def test_a_symlinked_baseline_directory_or_parent_is_refused(self) -> None:
        parts = gate.BASELINE_DIR.split("/")
        for depth in range(1, len(parts) + 1):
            with self.subTest(link="/".join(parts[:depth])):
                self.setUp()
                victim = self.outside()
                link = self.root.joinpath(*parts[:depth])
                if depth == 1:  # `code` holds the fixture: move it aside
                    link.rename(self.root / "moved")
                link.parent.mkdir(parents=True, exist_ok=True)
                link.symlink_to(victim.parent, target_is_directory=True)
                with self.assertRaises(gate.CheckError):
                    gate.write_baseline(self.root, [])
                self.assertEqual(victim.read_text("utf-8"), "precious")
                self.assertEqual(list(victim.parent.iterdir()), [victim])

    def test_a_symlinked_shard_is_refused_before_anything_changes(self) -> None:
        victim = self.outside()
        stale = self.root / gate.BASELINE_DIR / "0-stale.json"
        self.write(f"{gate.BASELINE_DIR}/0-stale.json", "{}")
        for name in ("zz-other.json", Path(gate.shard_path(APP)).name):
            with self.subTest(name=name):
                link = self.root / gate.BASELINE_DIR / name
                link.symlink_to(victim)
                self.assert_refused(victim)
                self.assertTrue(stale.exists(), "nothing may be unlinked first")
                link.unlink()

    def test_non_regular_paths_are_refused(self) -> None:
        (self.root / gate.BASELINE_DIR / "d.json").mkdir(parents=True)
        self.assertEqual(self.run_gate("--write-baseline")[0], 2)
        (self.root / gate.BASELINE_DIR / "d.json").rmdir()
        (self.root / gate.BASELINE_DIR).rmdir()
        self.write(gate.BASELINE_DIR, "a file")
        self.assertEqual(self.run_gate("--write-baseline")[0], 2)

    def test_hostile_specifiers_cannot_start_a_log_command(self) -> None:
        hostile = "file:../x\n::error::pwned\r##[error]again"
        self.write(
            f"{APP}/package.json", json.dumps({"dependencies": {"x": hostile}})
        )
        self.git("add", "-A")
        for args in (("--report",), ()):
            with self.subTest(args=args):
                _, text = self.run_gate(*args)
                self.assertIn("\\n::error::pwned", text)
                self.assertNotIn("##[", text)
                self.assertNotIn("\r", text)
                self.assertFalse(
                    [x for x in text.splitlines() if x.lstrip().startswith("::")]
                )

    def test_unreadable_json_exits_two_with_a_message(self) -> None:
        deep = "[" * 100_000 + "]" * 100_000
        for text in (deep, "1" * 10_000, "{"):
            with self.subTest(start=text[:3]):
                self.write(f"{LEAF}/package.json", text)
                self.git("add", "-A")
                code, message = self.run_gate()
                self.assertEqual(code, 2)
                self.assertIn(f"{LEAF}/package.json", message)

    def test_bad_inputs_exit_two(self) -> None:
        self.assertEqual(self.run_gate("--base-ref", "no-such-ref")[0], 2)
        self.assertEqual(self.run_gate("--base-ref=--all")[0], 2)

    def test_unsafe_files_are_refused(self) -> None:
        (self.root / "link").symlink_to("/dev/null")
        tree = gate.GitTree(self.root)
        with self.assertRaises(gate.CheckError):
            tree.read("link")
        with (self.root / "big").open("wb") as handle:
            handle.truncate(gate.MAX_FILE_BYTES + 1)
        with self.assertRaises(gate.CheckError):
            tree.read("big")

    def test_a_deleted_unstaged_file_is_not_listed(self) -> None:
        (self.root / f"{APP}/BUILD").unlink()
        self.assertNotIn(f"{APP}/BUILD", gate.GitTree(self.root).files())


class Repository(unittest.TestCase):
    """The committed baseline is well formed."""

    def test_every_shard_loads(self) -> None:
        root = Path(__file__).resolve().parents[3]
        shards = list((root / gate.BASELINE_DIR).glob("*.json"))
        snapshot = FakeSnapshot(
            {f"{gate.BASELINE_DIR}/{p.name}": p.read_text("utf-8") for p in shards}
        )
        gate.load_baseline(snapshot)


if __name__ == "__main__":
    unittest.main()
