"""Deterministic protocol transcripts; no real network or producer execution."""

import copy
import json
import unittest
from unittest.mock import patch

from test_release_state import compact, state_fixture

from scalar_affine_vm_experiment.release_read import read_release_state_capsule, validate_relative_path
from scalar_affine_vm_experiment.release_read_http import anonymous_github_get

BASE = "/repos/adhithyan15/coding-adventures/"
SHA = "a" * 40
TAG = "nn59-affine-v1-" + SHA + "-fixture"
RELEASE = BASE + "releases/tags/" + TAG
REF = BASE + "git/ref/tags/" + TAG
ASSETS = BASE + "releases/7/assets?per_page=100&page="


def fixture():
    _, _, state = state_fixture()
    release = {"id": 7, **state["release"]}
    release["assets"] = []  # Embedded list is deliberately not authoritative.
    return {
        RELEASE: (200, compact(release)),
        REF: (200, compact({"object": {"type": "commit", "sha": SHA}})),
        ASSETS + "1": (200, compact(state["release"]["assets"])),
        ASSETS + "2": (200, b"[]"),
    }


class Transcript:
    def __init__(self, responses):
        self.responses = responses
        self.calls = []

    def get(self, path, *, max_bytes, timeout_seconds):
        assert max_bytes == 65536 and 0 < timeout_seconds <= 3
        self.calls.append(path)
        response = self.responses[path]
        return response() if callable(response) else response


class ReleaseReadTests(unittest.TestCase):
    def test_existing_transcript_is_complete_and_caller_state_unchanged(self):
        responses = fixture()
        before = copy.deepcopy(responses)
        transport = Transcript(responses)
        raw = read_release_state_capsule(TAG, get=transport.get, now=lambda: 0.0)
        _, _, expected = state_fixture()
        expected["release"]["assets"].sort(key=lambda row: row["name"])
        self.assertEqual(raw, compact(expected))
        self.assertEqual(transport.calls, [RELEASE, REF, ASSETS + "1", ASSETS + "2"] * 2)
        self.assertEqual(responses, before)

    def rejected(self, responses, marker, now=lambda: 0.0):
        t = Transcript(responses)
        with self.assertRaises(ValueError) as context:
            read_release_state_capsule(TAG, get=t.get, now=now)
        diagnostic = str(context.exception) + " " + str(context.exception.__cause__)
        self.assertIn(marker, diagnostic)
        return t.calls

    def test_qualified_absence_statuses_and_invalid_upstream_shapes(self):
        absent = {RELEASE: (404, b'{"message":"Not Found"}'), REF: (404, b'{"message":"Not Found"}')}
        self.assertIsNone(json.loads(read_release_state_capsule(TAG, get=Transcript(absent).get, now=lambda: 0))["release"])
        for status in (301, 401, 403, 429, 500, 503):
            responses = fixture()
            responses[RELEASE] = (status, b'{"message":"Not Found"}')
            self.assertEqual(self.rejected(responses, "HTTP error"), [RELEASE])
        for body, marker in ((b"null", "unqualified404"), (b'{"message":"Forbidden"}', "unqualified404"), (b"null", "upstream object")):
            responses = fixture()
            responses[RELEASE] = (200 if marker == "upstream object" else 404, body)
            self.rejected(responses, marker)
        responses = fixture()
        responses[RELEASE] = absent[RELEASE]
        self.rejected(responses, "orphan tag")
        responses = fixture()
        responses[ASSETS + "2"] = (404, b'{"message":"Not Found"}')
        self.rejected(responses, "HTTP error")
        for response, marker in (
            ([200, b"{}"], "response shape"),
            ((True, b"{}"), "status type"),
            ((200, bytearray(b"{}")), "body cap"),
            ((200, b"x" * 65537), "body cap"),
        ):
            responses = fixture()
            responses[RELEASE] = response
            self.rejected(responses, marker)

    def test_raw_parser_budget_and_named_error_paths(self):
        for body, marker in (
            (b"[" * 9 + b"]" * 9, "too deep"),
            (b'{"x":1,"x":2}', "duplicate"),
            (b'{"x":NaN}', "nonfinite"),
            (b'{"x":1e400}', "nonfinite"),
            (b'{"x":' + b"9" * 25 + b"}", "numeric token"),
            (b"}", "unbalanced"),
            (b'"oops', "unterminated"),
            (b"\xff", "invalid upstream"),
            (b"{oops}", "invalid upstream"),
        ):
            responses = fixture()
            responses[RELEASE] = (200, body)
            self.assertEqual(self.rejected(responses, marker), [RELEASE])
        responses = fixture()
        doc = json.loads(responses[RELEASE][1])
        doc["ignored"] = {"string": 'quotes " slash \\ delimiters []{}', "numbers": [1.5, -1, 1e3]}
        responses[RELEASE] = (200, compact(doc))
        self.assertIsInstance(read_release_state_capsule(TAG, get=Transcript(responses).get, now=lambda: 0), bytes)
        # Before/after-request deadline controls are independent from byte caps.
        for values, expected in (([0, 31], 0), ([0, 0, 31], 1), ([0, -1], 0), ([False], 0), ([float("nan")], 0)):
            iterator = iter(values)
            t = Transcript(fixture())
            with self.assertRaises(ValueError):
                read_release_state_capsule(TAG, get=t.get, now=lambda iterator=iterator: next(iterator))
            self.assertEqual(len(t.calls), expected)

    def test_field_page_and_tag_cycle_controls_reach_their_guards(self):
        for key, value, marker in (
            ("id", True, "release ID"),
            ("id", 2**53, "release ID"),
            ("tag_name", "wrong", "source/tag"),
            ("target_commitish", "main", "source/tag"),
            ("immutable", False, "flags"),
            ("draft", None, "flags"),
        ):
            responses = fixture()
            doc = json.loads(responses[RELEASE][1])
            doc[key] = value
            responses[RELEASE] = (200, compact(doc))
            self.rejected(responses, marker)
        for page1, page2 in (([], []), ([{}] * 12, []), (json.loads(fixture()[ASSETS + "1"][1]), [{}])):
            responses = fixture()
            responses[ASSETS + "1"] = (200, compact(page1))
            responses[ASSETS + "2"] = (200, compact(page2))
            calls = self.rejected(responses, "asset pages")
            self.assertEqual(calls[-2:], [ASSETS + "1", ASSETS + "2"])
        for key, value, marker in (
            ("state", "starter", "state/size"),
            ("digest", None, "digest"),
            ("size", True, "state/size"),
            ("name", "../other", "asset"),
            ("name", [], "asset"),
        ):
            responses = fixture()
            assets = json.loads(responses[ASSETS + "1"][1])
            assets[0][key] = value
            responses[ASSETS + "1"] = (200, compact(assets))
            self.rejected(responses, marker)
        responses = fixture()
        assets = json.loads(responses[ASSETS + "1"][1])
        assets[1] = assets[0]
        responses[ASSETS + "1"] = (200, compact(assets))
        self.rejected(responses, "duplicate asset")
        for count in (4, 5):
            responses = fixture()
            shas = [str(i) * 40 for i in range(1, count + 1)]
            responses[REF] = (200, compact({"object": {"type": "tag", "sha": shas[0]}}))
            for i, sha in enumerate(shas):
                responses[BASE + "git/tags/" + sha] = (
                    200,
                    compact({"object": {"type": "tag", "sha": shas[i + 1]} if i + 1 < count else {"type": "commit", "sha": SHA}}),
                )
            if count == 4:
                t = Transcript(responses)
                read_release_state_capsule(TAG, get=t.get, now=lambda: 0)
                self.assertEqual(len(t.calls), 16)
            else:
                self.rejected(responses, "peel limit")
        responses = fixture()
        sha = "1" * 40
        responses[REF] = (200, compact({"object": {"type": "tag", "sha": sha}}))
        responses[BASE + "git/tags/" + sha] = responses[REF]
        self.rejected(responses, "cycle")
        for obj, marker in (({"type": "blob", "sha": SHA}, "commit"), ({"type": "commit", "sha": "BAD"}, "SHA"), (None, "object")):
            responses = fixture()
            responses[REF] = (200, compact({"object": obj}))
            self.rejected(responses, marker)

    def test_drift_and_asset_order_properties(self):
        responses = fixture()
        real = responses[RELEASE]
        calls = 0

        def changing():
            nonlocal calls
            calls += 1
            doc = json.loads(real[1])
            doc["id"] = 7 if calls == 1 else 8
            return 200, compact(doc)

        responses[RELEASE] = changing
        responses[BASE + "releases/8/assets?per_page=100&page=1"] = responses[ASSETS + "1"]
        responses[BASE + "releases/8/assets?per_page=100&page=2"] = responses[ASSETS + "2"]
        self.rejected(responses, "drift")
        import random

        rng = random.Random(590062)
        expected = read_release_state_capsule(TAG, get=Transcript(fixture()).get, now=lambda: 0)
        for _ in range(32):
            responses = fixture()
            rows = json.loads(responses[ASSETS + "1"][1])
            rng.shuffle(rows)
            responses[ASSETS + "1"] = (200, compact(rows))
            self.assertEqual(read_release_state_capsule(TAG, get=Transcript(responses).get, now=lambda: 0), expected)
            corrupted = bytearray(responses[ASSETS + "1"][1])
            corrupted[rng.randrange(len(corrupted))] = 255
            responses[ASSETS + "1"] = (200, bytes(corrupted))
            self.assertEqual(self.rejected(responses, "invalid upstream JSON")[-1], ASSETS + "1")
        for tag in (None, True, "x" * 100, TAG + "?x", TAG.replace("fixture", "../x")):
            t = Transcript(fixture())
            with self.assertRaises(ValueError):
                read_release_state_capsule(tag, get=t.get, now=lambda: 0)
            self.assertFalse(t.calls)

    def test_fixed_https_binding_without_network(self):
        class Response:
            code = 200

            def __init__(self, body=b"{}"):
                self.headers = {}
                self.body = body
                self.read_bound = None

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

            def read(self, bound):
                self.read_bound = bound
                return self.body

        response = Response()

        class Opener:
            def open(self, request, timeout):
                self.request = request
                self.timeout = timeout
                return response

        opener = Opener()
        with patch("scalar_affine_vm_experiment.release_read_http.build_opener", return_value=opener) as factory:
            self.assertEqual(anonymous_github_get(RELEASE, max_bytes=16, timeout_seconds=1), (200, b"{}"))
            self.assertEqual(opener.request.full_url, "https://api.github.com" + RELEASE)
            self.assertEqual(opener.request.get_method(), "GET")
            self.assertIsNone(opener.request.data)
            self.assertNotIn("authorization", {k.lower(): v for k, v in opener.request.header_items()})
            self.assertEqual(response.read_bound, 17)
            self.assertEqual(factory.call_args.args[0].proxies, {})
            for length in ("17", "-1", "x", True):
                response.headers = {"Content-Length": length}
                with self.assertRaises(ValueError):
                    anonymous_github_get(RELEASE, max_bytes=16, timeout_seconds=1)
            response.headers = {"Content-Length": "2"}
            response.body = b"x" * 17
            with self.assertRaises(ValueError):
                anonymous_github_get(RELEASE, max_bytes=16, timeout_seconds=1)
            response.body = b"{}"
            response.code = 302
            with self.assertRaises(ValueError):
                anonymous_github_get(RELEASE, max_bytes=16, timeout_seconds=1)
        for path in (
            "https://evil/x",
            BASE + "settings",
            BASE + "releases/0/assets?per_page=100&page=1",
            BASE + "releases/9007199254740992/assets?per_page=100&page=1",
            BASE + "git/tags/BAD",
        ):
            with self.assertRaises(ValueError):
                validate_relative_path(path)
        for cap, timeout in ((True, 1), (65537, 1), (1, True), (1, 0), (1, float("inf"))):
            with self.assertRaises(ValueError):
                anonymous_github_get(RELEASE, max_bytes=cap, timeout_seconds=timeout)
        from scalar_affine_vm_experiment.release_read_http import _NoRedirect

        with self.assertRaises(ValueError):
            _NoRedirect().redirect_request(None, None, 302, None, None, "https://evil")

    def test_http_error_body_is_not_silently_absence(self):
        from io import BytesIO
        from urllib.error import HTTPError

        error = HTTPError("https://api.github.com" + RELEASE, 404, "Not Found", {}, BytesIO(b'{"message":"Not Found"}'))
        with patch("scalar_affine_vm_experiment.release_read_http.build_opener") as factory:
            factory.return_value.open.side_effect = error
            self.assertEqual(anonymous_github_get(RELEASE, max_bytes=100, timeout_seconds=1), (404, b'{"message":"Not Found"}'))

        def stalled(*args, **kwargs):
            raise TimeoutError("stalled transport")

        with self.assertRaises(TimeoutError):
            read_release_state_capsule(TAG, get=stalled, now=lambda: 0)
