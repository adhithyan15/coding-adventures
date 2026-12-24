"""Planted controls for code/scripts/check_source_list.py."""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_source_list as csl

LISTED = ["src/index.ts", "src/a.ts"]


class SourceListTests(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.package = Path(tmp.name)
        subprocess.run(["git", "-C", tmp.name, "init", "-q"], check=True)
        for name in LISTED:
            self.write(name)
        self.config({"files": LISTED})
        self.stage()

    def write(self, name: str) -> None:
        path = self.package / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("export {};\n", "utf-8")

    def config(self, data: dict) -> None:
        (self.package / "tsconfig.json").write_text(json.dumps(data), "utf-8")

    def stage(self) -> None:
        subprocess.run(["git", "-C", str(self.package), "add", "-A"], check=True)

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
            self.assertIn("orphan (in src/ but not listed): src/orphan.ts", out)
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
        self.assertIn("missing (listed but not in src/): src/a.ts", out)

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


if __name__ == "__main__":
    unittest.main()
