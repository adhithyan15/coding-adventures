"""Tests for `ci_queue_gate.py` (spec CI-S21).

Every collaborator is a fake passed as a parameter: a canned GitHub API, a
fixed clock, a list that collects output lines. Nothing is patched and nothing
touches the network.
"""

from __future__ import annotations

import json
import sys
import unittest
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import ci_queue_gate as gate

NOW = datetime(2030, 1, 2, 12, 0, tzinfo=timezone.utc).timestamp()


def run(minutes_old: float, branch: str | None = "main") -> dict:
    stamp = datetime.fromtimestamp(NOW - minutes_old * 60, timezone.utc)
    return {"created_at": stamp.strftime("%Y-%m-%dT%H:%M:%SZ"), "head_branch": branch}


class FakeApi:
    """Serves the runs of each status in pages, like GitHub, and logs paths."""

    def __init__(self, queued=(), in_progress=(), totals=None):
        self.runs = {"queued": list(queued), "in_progress": list(in_progress)}
        self.totals = totals or {}
        self.paths: list[str] = []

    def __call__(self, path: str) -> dict:
        self.paths.append(path)
        query = parse_qs(urlsplit(path).query)
        status = query["status"][0]
        size, page = int(query["per_page"][0]), int(query["page"][0])
        runs = self.runs[status]
        return {
            "total_count": self.totals.get(status, len(runs)),
            "workflow_runs": runs[(page - 1) * size : page * size],
        }


def busy(count: int = 8) -> list[dict]:
    return [run(5) for _ in range(count)]


def invoke(argv, api, remote="https://github.com/example/project.git"):
    lines: list[str] = []
    status = gate.main(
        argv, api=api, clock=lambda: NOW, remote_url=lambda: remote, out=lines.append
    )
    assert len(lines) == 1
    return status, lines[0]


def evaluate(api, **limits):
    return gate.evaluate(api, lambda: NOW, "example/project", gate.Limits(**limits))


class GateTest(unittest.TestCase):
    def test_open_below_the_limit(self):
        api = FakeApi([run(3, "claude/a"), run(4, "claude/a"), run(9, None)], busy())
        status, line = invoke([], api)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            line,
            "ghosts_gt24h=0 queued=3 in_progress=8 oldest_queued_age_min=9 "
            "our_branches_queued=1 backpressure=no GATE=open",
        )
        self.assertIn("repos/example/project/actions/runs?status=queued", api.paths[0])

    def test_the_limit_is_exclusive_and_configurable(self):
        self.assertEqual(evaluate(FakeApi(busy(49), busy())).gate, "open")
        self.assertEqual(evaluate(FakeApi(busy(50), busy())).gate, "closed")
        status, line = invoke(["--max-queued", "3"], FakeApi(busy(3), busy()))
        self.assertEqual(status, gate.CLOSED)
        self.assertIn("GATE=closed", line)

    def test_ghosts_are_excluded_even_on_later_pages(self):
        ghosts = [run(25 * 60, "claude/dead") for _ in range(60)]
        verdict = evaluate(FakeApi(busy(45) + ghosts, busy()))
        self.assertEqual((verdict.queued, verdict.ghosts_gt24h), (45, 60))
        self.assertEqual(verdict.oldest_queued_age_min, 5)
        self.assertEqual(verdict.our_branches_queued, 0)
        self.assertEqual(verdict.gate, "open")

    def test_ghost_in_progress_runs_do_not_hide_backpressure(self):
        api = FakeApi(busy(25), [run(48 * 60) for _ in range(5)])
        verdict = evaluate(api)
        self.assertEqual(verdict.in_progress, 0)
        self.assertTrue(verdict.backpressure)

    def test_backpressure_from_a_long_queue_closes_the_gate(self):
        status, line = invoke([], FakeApi(busy(20), busy(1)))
        self.assertEqual(status, gate.CLOSED)
        self.assertIn("backpressure=yes GATE=closed", line)

    def test_backpressure_from_a_stalled_short_queue(self):
        self.assertTrue(evaluate(FakeApi([run(30)])).backpressure)
        self.assertFalse(evaluate(FakeApi([run(29)])).backpressure)
        self.assertFalse(evaluate(FakeApi([run(300)], busy(2))).backpressure)

    def test_an_empty_queue_is_open(self):
        verdict = evaluate(FakeApi())
        self.assertEqual((verdict.gate, verdict.backpressure), ("open", False))

    def test_runs_beyond_the_page_cap_count_as_live(self):
        api = FakeApi(busy(1500), busy(), totals={"queued": 1500})
        verdict = evaluate(api)
        self.assertEqual((verdict.queued, verdict.gate), (1500, "closed"))
        queued_calls = [p for p in api.paths if "status=queued" in p]
        self.assertEqual(len(queued_calls), gate.MAX_PAGES)

    def test_a_rerun_is_aged_from_its_latest_start(self):
        rerun = run(48 * 60) | {"run_started_at": run(2)["created_at"]}
        self.assertEqual(evaluate(FakeApi([rerun], busy())).ghosts_gt24h, 0)

    def test_json_output(self):
        status, line = invoke(["--json", "--repo", "a/b"], FakeApi(busy(2), busy()))
        body = json.loads(line)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            (body["gate"], body["queued"], body["backpressure"]), ("open", 2, False)
        )


class FailClosedTest(unittest.TestCase):
    def assert_closed(self, argv, api, **kwargs):
        status, line = invoke(argv, api, **kwargs)
        self.assertEqual(status, gate.UNKNOWN)
        self.assertNotEqual(status, 0)
        self.assertIn("closed", line)
        self.assertNotIn("open", line)
        return line

    def test_an_api_error(self):
        def broken(path):
            raise gate.GateError("gh failed: CalledProcessError")

        self.assertIn("gh failed", self.assert_closed([], broken))
        body = json.loads(self.assert_closed(["--json"], broken))
        self.assertIsNone(body["backpressure"])

    def test_an_unexpected_exception_or_shape(self):
        def explode(path):
            raise OSError("network")

        self.assert_closed([], explode)
        self.assert_closed([], lambda path: {"message": "rate limited"})
        self.assert_closed([], lambda path: None)
        self.assert_closed([], lambda path: {"total_count": 1, "workflow_runs": [{}]})

    def test_wrong_shaped_listings(self):
        def listing(total, runs):
            return {"total_count": total, "workflow_runs": runs}

        good = run(1)
        for body in (
            listing(0, {}),
            listing(0, ""),
            listing(0, None),
            listing(-1, []),
            listing("0", []),
            listing(0.0, []),
            listing(False, []),
            {"workflow_runs": []},
            [],
            listing(1, ["run"]),
            listing(1, [good | {"created_at": 5}]),
            listing(1, [good | {"head_branch": ["claude/a"]}]),
            listing(1, [good | {"run_started_at": 0}]),
            listing(1, [good | {"created_at": "yesterday"}]),
        ):
            with self.subTest(body=body):
                self.assert_closed([], lambda path, body=body: body)

    def test_paging_stops_only_on_a_short_page(self):
        # A total that understates the listing must not hide later pages.
        api = FakeApi(busy(150), busy(), totals={"queued": 1})
        self.assertEqual(evaluate(api).queued, 150)

    def test_a_second_listing_that_fails(self):
        def half(path):
            if "in_progress" in path:
                raise gate.GateError("boom")
            return {"total_count": 0, "workflow_runs": []}

        self.assert_closed([], half)

    def test_a_bad_repository(self):
        api = FakeApi()
        for bad in ("a/b/c", "a/..", "a/b?x=1", "nope"):
            self.assert_closed(["--repo", bad], api)
        self.assert_closed([], api, remote="not a url")
        self.assertEqual(api.paths, [])


class RepositoryTest(unittest.TestCase):
    def test_remote_url_forms(self):
        for url in (
            "https://github.com/example/project\n",
            "https://github.com/example/project.git",
            "git@github.com:example/project.git",
            "ssh://git@github.com/example/project/",
            "http://user@127.0.0.1:8080/git/example/project",
        ):
            self.assertEqual(gate.parse_repository(url), "example/project", url)

    def test_refused_urls_are_not_echoed(self):
        with self.assertRaises(gate.GateError) as caught:
            gate.parse_repository("https://token-value@host/only$")
        self.assertNotIn("token-value", str(caught.exception))


class AdapterTest(unittest.TestCase):
    def setUp(self):
        self.calls = []

    def runner(self, stdout):
        def fake(argv, **options):
            self.calls.append((argv, options))
            if isinstance(stdout, Exception):
                raise stdout
            return SimpleNamespace(stdout=stdout)

        return fake

    def test_gh_api_is_a_get_with_an_argument_list(self):
        self.assertEqual(gate.gh_api(self.runner('{"a": 1}'))("repos/x/y"), {"a": 1})
        argv, options = self.calls[0]
        self.assertEqual(argv, ["gh", "api", "--method", "GET", "repos/x/y"])
        self.assertNotIn("shell", options)
        self.assertTrue(options["check"])

    def test_origin_url(self):
        self.assertEqual(gate.origin_url(self.runner("u\n"))(), "u\n")
        self.assertEqual(self.calls[0][0], ["git", "remote", "get-url", "origin"])

    def test_failures_become_gate_errors(self):
        with self.assertRaises(gate.GateError):
            gate.gh_api(self.runner(FileNotFoundError()))("p")
        with self.assertRaises(gate.GateError):
            gate.gh_api(self.runner("<html>"))("p")


if __name__ == "__main__":
    unittest.main()
