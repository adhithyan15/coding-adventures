"""Tests for `ci_queue_gate.py` (CI-S19, "The gate").

Every collaborator is a fake passed as a parameter: a canned GitHub API, a
fixed clock, a list that collects output lines. Nothing is patched and nothing
touches the network.
"""

from __future__ import annotations

import contextlib
import io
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


def run(minutes_old: float) -> dict:
    stamp = datetime.fromtimestamp(NOW - minutes_old * 60, timezone.utc)
    return {"created_at": stamp.strftime("%Y-%m-%dT%H:%M:%SZ")}


def pull(number: int, author: str = "someone", sha: str | None = None) -> dict:
    return {
        "number": number,
        "user": {"login": author},
        "head": {"sha": sha or f"{number:040x}"},
    }


class FakeApi:
    """Serves runs, pull requests and checks in pages, like GitHub."""

    def __init__(
        self, queued=(), in_progress=None, pulls=(), totals=None, runs=None, checks=None
    ):
        self.by_status = {
            "queued": list(queued),
            "in_progress": busy(1) if in_progress is None else list(in_progress),
        }
        self.pulls = list(pulls)
        self.totals = totals or {}
        self.runs_of = runs or {}  # sha -> workflow runs
        self.checks_of = checks or {}  # sha -> check runs
        self.paths: list[str] = []

    def __call__(self, path: str):
        self.paths.append(path)
        parts = urlsplit(path)
        query = parse_qs(parts.query)
        size, page = int(query["per_page"][0]), int(query["page"][0])

        def cut(items):
            return items[(page - 1) * size : page * size]

        def listing(key, items, total=None):
            return {
                "total_count": len(items) if total is None else total,
                key: cut(items),
            }

        if parts.path.endswith("/pulls"):
            return cut(self.pulls)
        if parts.path.endswith("/check-runs"):
            sha = parts.path.split("/")[-2]
            return listing("check_runs", self.checks_of.get(sha, []))
        if "head_sha" in query:
            return listing("workflow_runs", self.runs_of.get(query["head_sha"][0], []))
        status = query["status"][0]
        return listing("workflow_runs", self.by_status[status], self.totals.get(status))


def busy(count: int = 8) -> list[dict]:
    return [run(5) for _ in range(count)]


def invoke(argv, api, remote="https://github.com/example/project.git"):
    lines: list[str] = []
    status = gate.main(
        argv, api=api, clock=lambda: NOW, remote_url=lambda: remote, out=lines.append
    )
    assert len(lines) == 1
    return status, lines[0]


def evaluate(api, **who):
    return gate.evaluate(api, lambda: NOW, "example/project", **who)


NONE = ["--prs", ""]
SHA = f"{7:040x}"


class GateTest(unittest.TestCase):
    def test_open_when_every_condition_holds(self):
        api = FakeApi([run(3), run(9)], busy(), [pull(7)])
        status, line = invoke(NONE, api)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            line,
            "ghosts_gt24h=0 queued=2 in_progress=8 oldest_queued_age_min=9 "
            "open_prs=1 own_prs_queued=none GATE=open",
        )
        self.assertIn("repos/example/project/actions/runs?status=queued", api.paths[0])

    def test_the_queue_limit_is_exclusive(self):
        self.assertEqual(evaluate(FakeApi(busy(49))).gate, "open")
        status, line = invoke(NONE, FakeApi(busy(50)))
        self.assertEqual(status, gate.CLOSED)
        self.assertIn("GATE=closed", line)

    def test_something_must_be_in_progress(self):
        self.assertEqual(evaluate(FakeApi(in_progress=[])).gate, "closed")
        self.assertEqual(evaluate(FakeApi(in_progress=busy(1))).gate, "open")

    def test_a_ghost_in_progress_run_is_not_in_progress(self):
        verdict = evaluate(FakeApi(in_progress=[run(48 * 60)]))
        self.assertEqual((verdict.in_progress, verdict.gate), (0, "closed"))

    def test_an_in_progress_total_without_runs_does_not_open(self):
        api = FakeApi(in_progress=[], totals={"in_progress": 5})
        self.assertEqual(evaluate(api).gate, "closed")

    def test_ghosts_are_excluded_even_on_later_pages(self):
        ghosts = [run(25 * 60) for _ in range(60)]
        verdict = evaluate(FakeApi(busy(45) + ghosts))
        self.assertEqual((verdict.queued, verdict.ghosts_gt24h), (45, 60))
        self.assertEqual(verdict.oldest_queued_age_min, 5)
        self.assertEqual(verdict.gate, "open")

    def test_exactly_24_hours_is_not_yet_a_ghost(self):
        verdict = evaluate(FakeApi([run(24 * 60)]))
        self.assertEqual((verdict.queued, verdict.ghosts_gt24h), (1, 0))

    def test_the_open_pull_request_limit_is_exclusive(self):
        few = [pull(n) for n in range(1, 50)]
        self.assertEqual(evaluate(FakeApi(pulls=few)).gate, "open")
        verdict = evaluate(FakeApi(pulls=[*few, pull(50)]))
        self.assertEqual((verdict.open_prs, verdict.gate), (50, "closed"))

    def test_pull_requests_are_read_past_the_first_page(self):
        api = FakeApi(pulls=[pull(n) for n in range(1, 151)])
        self.assertEqual(evaluate(api).open_prs, 150)

    def test_queued_checks_on_our_pull_requests_close(self):
        waiting = [{"status": "completed"}, {"status": "queued"}]
        for source in ("runs", "checks"):
            for who in (["--prs", "7"], ["--pr-author", "Me"]):
                with self.subTest(source=source, who=who):
                    api = FakeApi(pulls=[pull(7, "me")], **{source: {SHA: waiting}})
                    status, line = invoke(who, api)
                    self.assertEqual(status, gate.CLOSED)
                    self.assertIn("own_prs_queued=7 GATE=closed", line)

    def test_every_not_started_state_counts(self):
        for state in sorted(gate.WAITING):
            api = FakeApi(pulls=[pull(7)], checks={SHA: [{"status": state}]})
            self.assertEqual(evaluate(api, numbers=[7]).gate, "closed", state)

    def test_queued_checks_on_the_second_page_are_seen(self):
        checks = [{"status": "completed"}] * 100 + [{"status": "queued"}]
        api = FakeApi(pulls=[pull(7)], checks={SHA: checks})
        self.assertEqual(evaluate(api, numbers=[7]).own_prs_queued, (7,))

    def test_running_checks_and_other_peoples_queues_do_not_close(self):
        api = FakeApi(
            pulls=[pull(7, "me"), pull(8, "other")],
            runs={SHA: [{"status": "in_progress"}]},
            checks={f"{8:040x}": [{"status": "queued"}]},
        )
        verdict = evaluate(api, authors=["me"], numbers=[999])
        self.assertEqual((verdict.own_prs_queued, verdict.gate), ((), "open"))
        self.assertFalse(any(f"{8:040x}" in p for p in api.paths))

    def test_runs_beyond_the_page_cap_count_as_live(self):
        api = FakeApi(busy(1500), totals={"queued": 1500})
        verdict = evaluate(api)
        self.assertEqual((verdict.queued, verdict.gate), (1500, "closed"))
        queued_calls = [p for p in api.paths if "status=queued" in p]
        self.assertEqual(len(queued_calls), gate.MAX_PAGES)

    def test_a_rerun_is_aged_from_its_latest_start(self):
        rerun = run(48 * 60) | {"run_started_at": run(2)["created_at"]}
        self.assertEqual(evaluate(FakeApi([rerun])).ghosts_gt24h, 0)

    def test_json_output(self):
        status, line = invoke(["--json", "--repo", "a/b", *NONE], FakeApi(busy(2)))
        body = json.loads(line)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            (body["gate"], body["queued"], body["own_prs_queued"]), ("open", 2, [])
        )


class FailClosedTest(unittest.TestCase):
    def assert_closed(self, argv, api, **kwargs):
        status, line = invoke(argv, api, **kwargs)
        self.assertEqual(status, gate.UNKNOWN)
        self.assertIn("closed", line)
        self.assertNotIn("GATE=open", line)
        return line

    def test_an_api_error(self):
        def broken(path):
            raise gate.GateError("gh failed: CalledProcessError")

        self.assertIn("gh failed", self.assert_closed(NONE, broken))
        body = json.loads(self.assert_closed(["--json", *NONE], broken))
        self.assertEqual(body["gate"], "closed")

    def test_an_unexpected_exception(self):
        def explode(path):
            raise OSError("network")

        self.assert_closed(NONE, explode)

    def test_an_error_in_any_one_request(self):
        for marker in ("status=in_progress", "/pulls?", "head_sha=", "check-runs"):

            def partial(path, marker=marker):
                if marker in path:
                    raise OSError("boom")
                return FakeApi(pulls=[pull(7)])(path)

            with self.subTest(marker):
                self.assert_closed(["--prs", "7"], partial)

    def test_wrong_shaped_run_listings(self):
        def listing(total, runs):
            return {"total_count": total, "workflow_runs": runs}

        good = run(1)
        for body in (
            None,
            [],
            {"message": "rate limited"},
            listing(0, {}),
            listing(0, None),
            listing(-1, []),
            listing("0", []),
            listing(False, []),
            {"workflow_runs": []},
            listing(1, ["run"]),
            listing(1, [{}]),
            listing(1, [good | {"created_at": 5}]),
            listing(1, [good | {"run_started_at": 0}]),
            listing(1, [good | {"created_at": "yesterday"}]),
            listing(1, [good | {"created_at": "2030-01-02T11:00:00"}]),
        ):
            with self.subTest(body=body):
                self.assert_closed(NONE, lambda path, body=body: body)

    def test_wrong_shaped_pull_requests(self):
        good = pull(7)
        for body in (
            None,
            {"message": "Not Found"},
            ["pr"],
            [good | {"number": "7"}],
            [good | {"user": None}],
            [good | {"head": None}],
            [good | {"head": {"sha": "../x"}}],
        ):

            def api(path, body=body):
                return body if "/pulls?" in path else FakeApi()(path)

            with self.subTest(body=body):
                self.assert_closed(NONE, api)

    def test_wrong_shaped_checks(self):
        for entry in ("x", {}, {"status": None}):
            with self.subTest(entry=entry):
                api = FakeApi(pulls=[pull(7)], checks={SHA: [entry]})
                self.assert_closed(["--prs", "7"], api)

    def test_listings_that_never_end(self):
        done = [{"status": "completed"}] * (100 * gate.MAX_PAGES)
        api = FakeApi(pulls=[pull(7)], checks={SHA: done})
        self.assertIn("too many", self.assert_closed(["--prs", "7"], api))
        many = [pull(n) for n in range(1, 100 * gate.MAX_PAGES + 1)]
        self.assertIn("too many", self.assert_closed(NONE, FakeApi(pulls=many)))

    def test_our_pull_requests_must_be_named(self):
        api = FakeApi()
        self.assertIn("--pr-author", self.assert_closed([], api))
        self.assert_closed(["--pr-author", ""], api)
        self.assertEqual(api.paths, [])

    def test_bad_numbers_are_a_usage_error(self):
        quiet = contextlib.redirect_stderr(io.StringIO())
        with quiet, self.assertRaises(SystemExit) as caught:
            invoke(["--prs", "seven"], FakeApi())
        self.assertEqual(caught.exception.code, 2)

    def test_paging_stops_only_on_a_short_page(self):
        # A total that understates the listing must not hide later pages.
        api = FakeApi(busy(150), totals={"queued": 1})
        self.assertEqual(evaluate(api).queued, 150)

    def test_a_bad_repository(self):
        api = FakeApi()
        for bad in ("a/b/c", "a/..", "a/b?x=1", "nope"):
            self.assert_closed(["--repo", bad, *NONE], api)
        self.assert_closed(NONE, api, remote="not a url")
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
