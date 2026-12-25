"""Planted controls for code/scripts/check_source_list.py."""

from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_source_list as csl
import source_list_core as core

LISTED = ["src/index.ts", "src/a.ts"]


class SourceListTests(unittest.TestCase):
    """The whole program, against a real temporary repository."""

    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.scratch = Path(tmp.name)
        # The repository is one level down, so that "outside the repository"
        # is a place these tests can create and still clean up.
        self.repo = self.scratch / "repo"
        self.package = self.repo / "pkg"
        self.package.mkdir(parents=True)
        # Drop every inherited GIT_* variable (a GIT_DIR here would send these
        # commands into somebody's real repository) and ignore user config.
        clean = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        clean.update(GIT_CONFIG_GLOBAL=str(self.scratch / "gitconfig"), GIT_CONFIG_NOSYSTEM="1")
        patcher = mock.patch.dict(os.environ, clean, clear=True)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.git("init", "-q")
        for name in LISTED:
            self.write(name)
        self.config({"files": LISTED})
        self.stage()

    def git(self, *args: str) -> None:
        subprocess.run(["git", *args], cwd=self.repo, check=True)

    def write(self, name: str, text: str = "export {};\n") -> None:
        path = self.package / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, "utf-8")

    def link(self, name: str, target: Path) -> None:
        try:
            os.symlink(target, self.package / name, target_is_directory=target.is_dir())
        except (OSError, NotImplementedError) as error:
            self.skipTest(f"this host cannot create symlinks: {error}")

    def config(self, data: dict) -> None:
        (self.package / "tsconfig.json").write_text(json.dumps(data), "utf-8")

    def stage(self) -> None:
        self.git("add", "-A")

    def assert_refused(self, *expected: str) -> str:
        """Exit status 1, each fragment printed, and no traceback."""
        status, out = self.run_check()
        self.assertEqual(status, 1, out)
        for fragment in expected:
            self.assertIn(fragment, out)
        self.assertNotIn("Traceback", out)
        return out

    def run_check(self) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stderr(out), contextlib.redirect_stdout(out):
            status = csl.main([str(self.package)])
        return status, out.getvalue()

    def test_a_matching_list_passes(self) -> None:
        self.assertEqual(self.run_check()[0], 0)

    def test_an_orphan_fails_whether_or_not_it_is_tracked(self) -> None:
        self.write("src/orphan.ts")
        for _ in ("untracked", "tracked"):
            status, out = self.run_check()
            self.assertEqual(status, 1)
            self.assertIn("orphan (in src/ but not listed): 'src/orphan.ts'", out)
            self.stage()

    def test_an_orphan_in_a_subfolder_fails(self) -> None:
        self.write("src/sub/deeper/orphan.ts")
        self.stage()
        status, out = self.run_check()
        self.assertEqual(status, 1)
        self.assertIn("src/sub/deeper/orphan.ts", out)

    def test_a_listed_file_that_is_gone_fails(self) -> None:
        # Deleted from disk but still in git's index: missing all the same.
        (self.package / "src/a.ts").unlink()
        status, out = self.run_check()
        self.assertEqual(status, 1)
        self.assertIn("missing (listed but not in src/): 'src/a.ts'", out)

    def test_a_listed_file_that_never_existed_fails(self) -> None:
        self.config({"files": [*LISTED, "src/ghost.ts"]})
        status, out = self.run_check()
        self.assertEqual(status, 1)
        self.assertIn("src/ghost.ts", out)

    def test_globs_and_bad_lists_are_refused(self) -> None:
        for data in (
            {"include": ["src/**/*.ts"]},
            {"files": LISTED, "include": ["src/**/*.ts"]},
            {"files": LISTED, "exclude": []},
            {"files": []},
            {},
            {"files": [*LISTED, "src/a.ts"]},
            {"files": [*LISTED, "src/../outside.ts"]},
            {"files": [*LISTED, "tests/a.ts"]},
        ):
            with self.subTest(data=data):
                self.config(data)
                self.assertEqual(self.run_check()[0], 1)

    # Item 1: an ignore rule must not hide an orphan from the check.
    def test_an_ignored_orphan_fails_whichever_rule_ignores_it(self) -> None:
        excludes = self.scratch / "excludes"
        excludes.write_text("global.ts\n", "utf-8")
        self.git("config", "core.excludesFile", str(excludes))
        (self.repo / ".gitignore").write_text("build/\n", "utf-8")
        (self.repo / ".git" / "info").mkdir(exist_ok=True)
        (self.repo / ".git" / "info" / "exclude").write_text("local.ts\n", "utf-8")
        for name in ("src/build/o.ts", "src/local.ts", "src/global.ts"):
            with self.subTest(name=name):
                self.write(name)
                self.assert_refused(f"'{name}'")
                (self.package / name).unlink()

    def test_ignored_files_outside_src_and_empty_folders_pass(self) -> None:
        (self.repo / ".gitignore").write_text("dist/\n", "utf-8")
        self.write("dist/index.js")
        (self.package / "src" / "empty").mkdir()
        self.assertEqual(self.run_check()[0], 0)

    def test_git_is_not_needed_to_run_the_check(self) -> None:
        with mock.patch.dict(os.environ, {"PATH": str(self.scratch / "no-bin")}):
            status, out = self.run_check()
        self.assertEqual(status, 0, out)

    # Item 2: a file name is data, never a line of its own in the log.
    @unittest.skipIf(os.name == "nt", "Windows forbids newlines and colons in file names")
    def test_a_hostile_file_name_cannot_start_a_log_line(self) -> None:
        self.write("src/x\n::error::pwned\r##[error]y.ts")
        out = self.assert_refused("orphan")
        self.assertEqual(len(out.splitlines()), 1, out)
        self.assertNotIn("##[", out)

    # Item 3: symlinks.
    def test_a_listed_symlink_fails(self) -> None:
        outside = self.scratch / "outside.ts"
        outside.write_text("export {};\n", "utf-8")
        (self.package / "src/a.ts").unlink()
        self.link("src/a.ts", outside)
        self.assert_refused("symlink", "'src/a.ts'")

    def test_an_unlisted_symlinked_folder_fails(self) -> None:
        (self.scratch / "elsewhere").mkdir()
        self.link("src/sub", self.scratch / "elsewhere")
        self.assert_refused("symlink", "'src/sub'")

    def test_a_symlinked_src_fails(self) -> None:
        (self.package / "src").rename(self.package / "real")
        self.link("src", self.package / "real")
        self.assert_refused("symlink", "'src'")

    # Item 4: every unusable input is a message, not a traceback.
    def test_an_unusable_tsconfig_is_explained(self) -> None:
        config = self.package / "tsconfig.json"
        for raw, expected in (
            (b"{ // jsonc\n}", "cannot read"),
            (b"\xff\xfe", "cannot read"),
            (b"[" * 100_000, "cannot read"),
            (b"[]", "must be a JSON object"),
            (b"3", "must be a JSON object"),
            (b'"files"', "must be a JSON object"),
            (b"null", "must be a JSON object"),
        ):
            with self.subTest(raw=raw[:20]):
                config.write_bytes(raw)
                self.assert_refused(expected)
        config.unlink()
        self.assert_refused("cannot read")

    # Item 5: "extends".
    def base(self, name: str, data: dict) -> None:
        (self.repo / name).write_text(json.dumps(data), "utf-8")

    def extending(self, value: object) -> None:
        self.config({"extends": value, "files": LISTED})

    def test_a_harmless_extends_chain_passes(self) -> None:
        self.base("root.json", {"compilerOptions": {"strict": True}})
        self.base("base.json", {"extends": "./root.json"})
        for value in ("../base.json", ["../root.json", "../base.json"]):
            with self.subTest(value=value):
                self.extending(value)
                status, out = self.run_check()
                self.assertEqual(status, 0, out)

    def test_a_base_config_may_not_choose_sources(self) -> None:
        self.base("mid.json", {"extends": "./base.json"})
        for key in ("include", "exclude", "files"):
            for value in ("../base.json", "../mid.json", ["../base.json"]):
                with self.subTest(key=key, value=value):
                    self.base("base.json", {key: []})
                    self.extending(value)
                    self.assert_refused("base.json", f"must not set '{key}'")

    def test_extends_must_be_a_relative_json_path_inside_the_repository(self) -> None:
        (self.scratch / "outside.json").write_text("{}", "utf-8")
        self.base("base.json", {})
        for value in (
            "@tsconfig/node20/tsconfig.json",
            str(self.repo / "base.json"),
            "../base",
            "..\\base.json",
            3,
            None,
            [3],
        ):
            with self.subTest(value=value):
                self.extending(value)
                self.assert_refused("relative")
        self.extending("../../outside.json")
        self.assert_refused("outside the repository")
        self.extending("../nowhere.json")
        self.assert_refused("cannot read")

    def test_a_base_config_that_links_out_of_the_repository_is_refused(self) -> None:
        outside = self.scratch / "outside.json"
        outside.write_text("{}", "utf-8")
        self.link("../base.json", outside)
        self.extending("../base.json")
        self.assert_refused("outside the repository")

    def test_an_extends_cycle_is_refused(self) -> None:
        self.base("base.json", {"extends": "./base.json"})
        self.extending("../base.json")
        self.assert_refused("cycle")

    # A backslash is an ordinary character in a Linux file name and a path
    # separator to tsc, so the two would disagree about which file is listed.
    @unittest.skipIf(os.name == "nt", "a backslash is a separator on Windows")
    def test_a_listed_name_that_tsc_would_read_as_another_path_fails(self) -> None:
        name = "src/x\\..\\..\\evil.ts"
        self.write(name)
        self.config({"files": [*LISTED, name]})
        self.assert_refused("plain paths", "evil.ts")

    def test_a_symlinked_tsconfig_fails(self) -> None:
        config = self.package / "tsconfig.json"
        config.rename(self.package / "real.json")
        self.link("tsconfig.json", self.package / "real.json")
        self.assert_refused("tsconfig.json", "symlink")

    def test_a_tsconfig_outside_any_repository_fails(self) -> None:
        (self.repo / ".git").rename(self.scratch / "moved-git")
        self.assert_refused("outside the repository")


class FakeFiles:
    """``PackageFiles`` held in memory, so the rules run with no disk."""

    def __init__(self, configs: dict[str, object], entries: list[str],
                 links: tuple[str, ...] = (), unreadable: bool = False) -> None:
        self.configs, self.entries, self.links, self.unreadable = configs, entries, links, unreadable
        self.reads: list[str] = []

    def read_config(self, relative: str) -> str:
        self.reads.append(relative)
        if relative not in self.configs:
            raise FileNotFoundError(relative)
        return json.dumps(self.configs[relative])

    def source_entries(self) -> list[core.Entry]:
        if self.unreadable:
            raise PermissionError("src/locked\n::error::x")
        return [core.Entry(n, n in self.links) for n in self.entries]


class Recorder:
    def __init__(self) -> None:
        self.lines: list[str] = []

    def info(self, line: str) -> None:
        self.lines.append(line)

    def problem(self, line: str) -> None:
        self.lines.append(line)


class RuleTests(unittest.TestCase):
    """The core alone.  These run the same on every operating system."""

    def verdict(self, files: FakeFiles) -> tuple[int, str]:
        reporter = Recorder()
        status = core.check(files, reporter)
        for line in reporter.lines:
            self.assertNotIn("\n", line)
        return status, "\n".join(reporter.lines)

    def test_a_matching_list_passes(self) -> None:
        self.assertEqual(self.verdict(FakeFiles({"tsconfig.json": {"files": LISTED}}, LISTED))[0], 0)

    def test_orphans_links_and_missing_files_are_named_and_escaped(self) -> None:
        files = FakeFiles({"tsconfig.json": {"files": LISTED}},
                          ["src/a.ts", "src/b\n##[error].ts", "src/l"], links=("src/a.ts", "src/l"))
        status, out = self.verdict(files)
        self.assertEqual(status, 1)
        self.assertIn("symlink (not allowed under src/): 'src/a.ts'", out)
        self.assertIn("symlink (not allowed under src/): 'src/l'", out)
        self.assertIn(r"orphan (in src/ but not listed): 'src/b\n\x23\x23[error].ts'", out)
        self.assertIn("missing (listed but not in src/): 'src/index.ts'", out)

    def test_a_folder_that_cannot_be_listed_fails_closed(self) -> None:
        status, out = self.verdict(FakeFiles({"tsconfig.json": {"files": LISTED}}, LISTED, unreadable=True))
        self.assertEqual(status, 1)
        self.assertIn("cannot list src/", out)

    def test_a_very_long_extends_chain_is_refused(self) -> None:
        configs: dict[str, object] = {f"c{i}.json": {"extends": f"./c{i + 1}.json"} for i in range(40)}
        configs["tsconfig.json"] = {"extends": "./c0.json", "files": LISTED}
        status, out = self.verdict(FakeFiles(configs, LISTED))
        self.assertEqual(status, 1)
        self.assertIn("too long", out)

    def listing(self, *extra: str) -> FakeFiles:
        return FakeFiles({"tsconfig.json": {"files": [*LISTED, *extra]}}, [*LISTED, *extra])

    def test_only_plain_paths_may_be_listed(self) -> None:
        for name in ("src/x\\..\\..\\evil.ts", "src\\a.ts", "src/./b.ts", "src//b.ts",
                     "src/b.ts/", "src/", "src/c:b.ts"):
            with self.subTest(name=name):
                status, out = self.verdict(self.listing(name))
                self.assertEqual(status, 1)
                self.assertIn("plain paths", out)
        self.assertEqual(self.verdict(self.listing("src/.hidden/b..c.ts"))[0], 0)

    def test_a_fanned_out_extends_reads_each_config_once(self) -> None:
        # Without a memory of what was checked this is 3 to the tenth reads.
        configs: dict[str, object] = {f"c{i}.json": {"extends": [f"./c{i + 1}.json"] * 3}
                                      for i in range(10)}
        configs["c10.json"] = {}
        configs["tsconfig.json"] = {"extends": "./c0.json", "files": LISTED}
        files = FakeFiles(configs, LISTED)
        self.assertEqual(self.verdict(files)[0], 0)
        self.assertEqual(sorted(files.reads), sorted(configs))

    def test_the_number_of_configs_is_bounded(self) -> None:
        names = [f"./c{i}.json" for i in range(40)]
        configs: dict[str, object] = {name[2:]: {} for name in names}
        configs["tsconfig.json"] = {"extends": names, "files": LISTED}
        files = FakeFiles(configs, LISTED)
        status, out = self.verdict(files)
        self.assertEqual(status, 1)
        self.assertIn("more than 32 configs", out)
        self.assertEqual(len(files.reads), 32)

    def test_duplicates_are_counted_in_one_pass(self) -> None:
        class NoRescan(list):
            def count(self, value: object) -> int:
                raise AssertionError("list.count rescans the whole list per entry")

        data = {"files": NoRescan([*LISTED, "src/a.ts"])}
        with mock.patch.object(core.json, "loads", return_value=data):
            status, out = self.verdict(FakeFiles({"tsconfig.json": {}}, LISTED))
        self.assertEqual(status, 1)
        self.assertIn("lists a file twice: 'src/a.ts'", out)

    def test_an_echoed_value_is_bounded_and_still_escaped(self) -> None:
        for value in ("\n##[error]" * 10_000, [["x" * 10_000]]):
            with self.subTest(kind=type(value).__name__):
                files = FakeFiles({"tsconfig.json": {"extends": value, "files": LISTED}}, LISTED)
                status, out = self.verdict(files)
                self.assertEqual(status, 1)
                self.assertLess(len(out), 500)
                self.assertNotIn("##[", out)

    def test_extends_may_not_contain_a_colon(self) -> None:
        configs = {"tsconfig.json": {"extends": "./c:base.json", "files": LISTED}, "c:base.json": {}}
        status, out = self.verdict(FakeFiles(configs, LISTED))
        self.assertEqual(status, 1)
        self.assertIn("relative", out)


if __name__ == "__main__":
    unittest.main()
