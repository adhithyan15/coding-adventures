"""The drain gate, against a fake GitHub client.  No network, no process."""

from __future__ import annotations

import contextlib
import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from deploy_queue_drained import (
    UNFINISHED,
    CannotTell,
    main,
    outstanding,
    writers,
)

REPOSITORY = "owner/name"


class FakeClient:
    def __init__(self, counts=None, answer=None):
        self.counts = counts or {}
        self.answer = answer
        self.paths: list[str] = []

    def __call__(self, path: str) -> object:
        self.paths.append(path)
        if self.answer is not None:
            return self.answer
        name = path.split("/workflows/")[1].split("/")[0]
        status = path.split("status=")[1].split("&")[0]
        return {"total_count": self.counts.get((name, status), 0)}


def run(client) -> tuple[int, str]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
        code = main([REPOSITORY], get=client)
    return code, out.getvalue()


class DrainGateTests(unittest.TestCase):
    def test_naming_the_group_marks_a_writer(self) -> None:
        self.assertEqual(
            writers({"b.yml": "      group: gh-pages-deployment", "c.yml": "group: mine",
                     "a.yml": "group: gh-pages-deployment"}),
            ["a.yml", "b.yml"])

    def test_no_unfinished_run_is_drained(self) -> None:
        client = FakeClient()
        code, output = run(client)
        self.assertEqual(code, 0, output)
        for name in ("deploy-code39.yml", "deploy-arm1-web.yml",
                     "deploy-root.yml", "retire-language-ladder.yml"):
            for status in UNFINISHED:
                self.assertIn(
                    f"repos/owner/name/actions/workflows/{name}/runs"
                    f"?status={status}&per_page=1", client.paths)

    def test_any_unfinished_state_blocks(self) -> None:
        for status in UNFINISHED:
            with self.subTest(status=status):
                code, output = run(FakeClient({("deploy-code39.yml", status): 3}))
                self.assertEqual(code, 1)
                self.assertIn(f"deploy-code39.yml: 3 {status}", output)

    def test_an_odd_answer_is_never_drained(self) -> None:
        for answer in ([], {}, {"total_count": "0"}, {"total_count": -1},
                       {"total_count": False}, {"message": "Not Found"}):
            with self.subTest(answer=answer):
                code, output = run(FakeClient(answer=answer))
                self.assertEqual(code, 2, output)

    def test_a_failing_client_is_never_drained(self) -> None:
        def broken(path):
            raise CannotTell("rate limited")

        self.assertEqual(run(broken)[0], 2)

    def test_bad_input_is_refused(self) -> None:
        for repository, files in (("../x", ["a.yml"]), ("o/..", ["a.yml"]), ("o/n?x", ["a.yml"]),
                                  (REPOSITORY, [])):
            with (
                self.subTest(repository=repository, files=files),
                self.assertRaises(CannotTell),
            ):
                outstanding(FakeClient(), repository, files)


if __name__ == "__main__":
    unittest.main()
